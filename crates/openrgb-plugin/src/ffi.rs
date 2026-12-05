//! The C ABI between the C++ shim (`openrgb-plugin-build/cpp/openrgb_rs.h`) and Rust.
//!
//! This is the only module with `unsafe`. Invariants the shim guarantees:
//! - `plugin` pointers come from `orgb_rs_new` and are not used after `orgb_rs_free`;
//! - the `OrgbHost` passed to `orgb_rs_load` and its `ctx` stay valid until `orgb_rs_free`,
//!   and every host function is safe to call from any thread;
//! - strings passed in are valid, NUL-terminated UTF-8 for the duration of the call;
//! - strings returned by host functions are freed with `OrgbHost::free_string`.
#![allow(unsafe_code)]
// Internal ABI; documented in openrgb_rs.h, not part of the public API.
#![allow(missing_docs)]
// These are the C entry points called by the shim; they must be `pub extern "C"` with raw
// pointer parameters, and the shim upholds the invariants listed above.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use openrgb_plugin_core::{Backend, Host, LogLevel, Plugin, ui};
use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

/// Runs plugin code; a panic is logged instead of unwinding into C++ (which would abort
/// OpenRGB). `inst` may be None before the host is known.
fn guarded<T>(inst: Option<&Instance>, what: &str, fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        if let Some(host) = inst.and_then(|i| i.host.get()) {
            host.log(LogLevel::Error, format!("plugin panicked in {what}"));
        }
        fallback
    })
}

/// Mirror of `OrgbHost` in `openrgb_rs.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct OrgbHost {
    abi_version: u32,
    ctx: *mut c_void,
    log: extern "C" fn(*mut c_void, u32, *const c_char),
    free_string: extern "C" fn(*mut c_char),
    get_settings: extern "C" fn(*mut c_void) -> *mut c_char,
    set_settings: extern "C" fn(*mut c_void, *const c_char),
    device_create: extern "C" fn(*mut c_void, *const c_char, u64) -> u64,
    device_update: extern "C" fn(*mut c_void, u64, *const c_char),
    device_remove: extern "C" fn(*mut c_void, u64),
    device_get_colors: extern "C" fn(*mut c_void, u64, *mut u32, u32) -> u32,
    device_set_colors: extern "C" fn(*mut c_void, u64, *const u32, u32),
    ui_update: extern "C" fn(*mut c_void, *const c_char),
    controllers: extern "C" fn(*mut c_void) -> *mut c_char,
    controller_set_colors: extern "C" fn(*mut c_void, u64, *const u32, u32),
}

const ABI_VERSION: u32 = 2;
const MAX_LEDS: usize = 4096;

// SAFETY: the shim documents every host function as callable from any thread, and `ctx`
// (the C++ plugin object) outlives all Rust code that holds this struct.
unsafe impl Send for OrgbHost {}
// SAFETY: as above; the struct itself is immutable after construction.
unsafe impl Sync for OrgbHost {}

fn c_string(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

impl Backend for OrgbHost {
    fn log(&self, level: LogLevel, message: &str) {
        (self.log)(self.ctx, level as u32, c_string(message).as_ptr());
    }

    fn settings(&self) -> String {
        self.take_string((self.get_settings)(self.ctx), "{}")
    }

    fn set_settings(&self, json: &str) {
        (self.set_settings)(self.ctx, c_string(json).as_ptr());
    }

    fn device_create(&self, spec_json: &str, rust_id: u64) -> Option<u64> {
        match (self.device_create)(self.ctx, c_string(spec_json).as_ptr(), rust_id) {
            0 => None,
            id => Some(id),
        }
    }

    fn device_update(&self, device: u64, spec_json: &str) {
        (self.device_update)(self.ctx, device, c_string(spec_json).as_ptr());
    }

    fn device_remove(&self, device: u64) {
        (self.device_remove)(self.ctx, device);
    }

    fn device_colors(&self, device: u64) -> Vec<u32> {
        let mut buf = vec![0u32; MAX_LEDS];
        let capacity = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let count = (self.device_get_colors)(self.ctx, device, buf.as_mut_ptr(), capacity);
        buf.truncate((count as usize).min(MAX_LEDS));
        buf
    }

    fn device_set_colors(&self, device: u64, colors: &[u32]) {
        let count = u32::try_from(colors.len()).unwrap_or(u32::MAX);
        (self.device_set_colors)(self.ctx, device, colors.as_ptr(), count);
    }

    fn ui_update(&self, json: &str) {
        (self.ui_update)(self.ctx, c_string(json).as_ptr());
    }

    fn controllers(&self) -> String {
        self.take_string((self.controllers)(self.ctx), "[]")
    }

    fn controller_set_colors(&self, id: u64, colors: &[u32]) {
        let count = u32::try_from(colors.len()).unwrap_or(u32::MAX);
        (self.controller_set_colors)(self.ctx, id, colors.as_ptr(), count);
    }
}

impl OrgbHost {
    /// Copies and frees a string returned by the host.
    fn take_string(&self, raw: *mut c_char, fallback: &str) -> String {
        if raw.is_null() {
            return fallback.to_owned();
        }
        // SAFETY: non-null strings from the host are NUL-terminated and owned by us until freed.
        let s = unsafe { CStr::from_ptr(raw) }
            .to_string_lossy()
            .into_owned();
        (self.free_string)(raw);
        s
    }
}

unsafe extern "Rust" {
    // Defined by `export_plugin!` in the plugin crate.
    safe fn __openrgb_plugin_create() -> Box<dyn Plugin>;
}

struct Instance {
    plugin: Box<dyn Plugin>,
    host: OnceLock<Host>,
}

/// # Safety: `plugin` must come from `orgb_rs_new` and not be freed yet.
unsafe fn instance<'a>(plugin: *mut c_void) -> &'a Instance {
    // SAFETY: guaranteed by the caller (see module docs).
    unsafe { &*plugin.cast::<Instance>() }
}

/// # Safety: `s` must be null or a valid NUL-terminated string.
unsafe fn str_arg(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: guaranteed by the caller.
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

fn into_c(s: &str) -> *mut c_char {
    c_string(s).into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_new() -> *mut c_void {
    match catch_unwind(__openrgb_plugin_create) {
        Ok(plugin) => Box::into_raw(Box::new(Instance {
            plugin,
            host: OnceLock::new(),
        }))
        .cast(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_free(plugin: *mut c_void) {
    if !plugin.is_null() {
        // SAFETY: created by Box::into_raw in orgb_rs_new and freed exactly once by the shim.
        drop(unsafe { Box::from_raw(plugin.cast::<Instance>()) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_free_string(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: every string we hand out comes from CString::into_raw.
        drop(unsafe { CString::from_raw(s) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_info(plugin: *mut c_void) -> *mut c_char {
    if plugin.is_null() {
        return into_c("{}");
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    let json = guarded(Some(inst), "info", "{}".to_owned(), || {
        serde_json::to_string(&inst.plugin.info()).unwrap_or_else(|_| "{}".to_owned())
    });
    into_c(&json)
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_load(plugin: *mut c_void, host: *const OrgbHost) {
    if plugin.is_null() || host.is_null() {
        return;
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    // SAFETY: non-null and valid until orgb_rs_free (module docs); copied, not borrowed.
    let host = unsafe { *host };
    if host.abi_version != ABI_VERSION {
        host.log(
            LogLevel::Error,
            "openrgb-plugin: C++ shim ABI version mismatch, plugin not loaded",
        );
        return;
    }
    let host = inst.host.get_or_init(|| Host::new(Box::new(host))).clone();
    guarded(Some(inst), "load", (), || inst.plugin.load(host));
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_unload(plugin: *mut c_void) {
    if plugin.is_null() {
        return;
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    guarded(Some(inst), "unload", (), || inst.plugin.unload());
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_ui(plugin: *mut c_void) -> *mut c_char {
    if plugin.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    match guarded(Some(inst), "ui", None, || inst.plugin.ui()) {
        Some(form) => into_c(&serde_json::to_string(&form).unwrap_or_else(|_| "{}".to_owned())),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_ui_event(plugin: *mut c_void, event_json: *const c_char) {
    if plugin.is_null() {
        return;
    }
    // SAFETY: see module docs.
    let (inst, json) = unsafe { (instance(plugin), str_arg(event_json)) };
    if let Ok(event) = serde_json::from_str::<ui::Event>(&json) {
        guarded(Some(inst), "on_ui_event", (), || {
            inst.plugin.on_ui_event(event);
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_device_changed(plugin: *mut c_void, rust_id: u64) {
    if plugin.is_null() {
        return;
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    if let Some(host) = inst.host.get() {
        guarded(Some(inst), "DeviceHandler::on_colors", (), || {
            host.device_changed(rust_id);
        });
    }
}

// Qt plugin entry points. The shim's moc output defines them under orgb_ names (renamed by
// openrgb-plugin-build) because a Rust cdylib only exports Rust symbols on Linux; these
// forwarders export them under the names QPluginLoader looks for.

/// Mirror of Qt's `QPluginMetaData`.
#[repr(C)]
pub struct QPluginMetaData {
    data: *const u8,
    size: usize,
}

unsafe extern "C" {
    fn orgb_qt_plugin_instance() -> *mut c_void;
    fn orgb_qt_plugin_query_metadata_v2() -> QPluginMetaData;
}

#[unsafe(no_mangle)]
pub extern "C" fn qt_plugin_instance() -> *mut c_void {
    // SAFETY: plain call into the moc-generated function; no arguments, no preconditions.
    unsafe { orgb_qt_plugin_instance() }
}

#[unsafe(no_mangle)]
pub extern "C" fn qt_plugin_query_metadata_v2() -> QPluginMetaData {
    // SAFETY: as above; returns a pointer to static data inside this library.
    unsafe { orgb_qt_plugin_query_metadata_v2() }
}
