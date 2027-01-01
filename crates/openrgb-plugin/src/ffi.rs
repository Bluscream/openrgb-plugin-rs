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
    controller_set_leds: extern "C" fn(*mut c_void, u64, u32, *const u32, u32),
    controller_update: extern "C" fn(*mut c_void, u64),
    controller_set_mode: extern "C" fn(*mut c_void, u64, *const c_char) -> i32,
    controller_get_colors: extern "C" fn(*mut c_void, u64, *mut u32, u32) -> u32,
    config_dir: extern "C" fn(*mut c_void) -> *mut c_char,
    get_settings_key: extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    profile_list: extern "C" fn(*mut c_void) -> *mut c_char,
    save_profile: extern "C" fn(*mut c_void, *const c_char, *const c_char) -> i32,
    ui_image: extern "C" fn(*mut c_void, *const c_char, u32, u32, *const u8),
    window_open: extern "C" fn(*mut c_void, *const c_char),
    window_close: extern "C" fn(*mut c_void, *const c_char),
    open_url: extern "C" fn(*mut c_void, *const c_char),
    clipboard_set: extern "C" fn(*mut c_void, *const c_char),
    file_dialog: extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    device_get_mode: extern "C" fn(*mut c_void, u64) -> u32,
    device_set_mode: extern "C" fn(*mut c_void, u64, u32),
    notify: extern "C" fn(*mut c_void, *const c_char) -> i32,
    plugins: extern "C" fn(*mut c_void) -> *mut c_char,
    send_message: extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char) -> i32,
    check_plugin_file: extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
    controller_configuration_schema: extern "C" fn(*mut c_void, u64) -> *mut c_char,
}

const ABI_VERSION: u32 = 6;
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
    fn device_mode(&self, device: u64) -> usize {
        (self.device_get_mode)(self.ctx, device) as usize
    }

    fn device_set_mode(&self, device: u64, mode: usize) {
        if let Ok(mode) = u32::try_from(mode) {
            (self.device_set_mode)(self.ctx, device, mode);
        }
    }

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

    fn controller_set_leds(&self, id: u64, start: u32, colors: &[u32]) {
        let count = u32::try_from(colors.len()).unwrap_or(u32::MAX);
        (self.controller_set_leds)(self.ctx, id, start, colors.as_ptr(), count);
    }

    fn controller_update(&self, id: u64) {
        (self.controller_update)(self.ctx, id);
    }

    fn controller_set_mode(&self, id: u64, name: &str) -> bool {
        (self.controller_set_mode)(self.ctx, id, c_string(name).as_ptr()) != 0
    }

    fn controller_colors(&self, id: u64) -> Vec<u32> {
        let mut buf = vec![0u32; MAX_LEDS];
        let capacity = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let count = (self.controller_get_colors)(self.ctx, id, buf.as_mut_ptr(), capacity);
        buf.truncate((count as usize).min(MAX_LEDS));
        buf
    }

    fn config_dir(&self) -> String {
        self.take_string((self.config_dir)(self.ctx), "")
    }

    fn settings_key(&self, key: &str) -> String {
        self.take_string(
            (self.get_settings_key)(self.ctx, c_string(key).as_ptr()),
            "{}",
        )
    }

    fn profile_list(&self) -> String {
        self.take_string((self.profile_list)(self.ctx), "[]")
    }

    fn save_profile(&self, name: &str, plugin_json: &str) -> bool {
        let (name, json) = (c_string(name), c_string(plugin_json));
        (self.save_profile)(self.ctx, name.as_ptr(), json.as_ptr()) != 0
    }

    fn ui_image(&self, id: &str, width: u32, height: u32, rgba: &[u8]) {
        // The shim reads exactly width * height * 4 bytes; Host::show_image checks the size.
        if rgba.len() == width as usize * height as usize * 4 {
            (self.ui_image)(
                self.ctx,
                c_string(id).as_ptr(),
                width,
                height,
                rgba.as_ptr(),
            );
        }
    }

    fn window_open(&self, json: &str) {
        (self.window_open)(self.ctx, c_string(json).as_ptr());
    }

    fn window_close(&self, id: &str) {
        (self.window_close)(self.ctx, c_string(id).as_ptr());
    }

    fn open_url(&self, url: &str) {
        (self.open_url)(self.ctx, c_string(url).as_ptr());
    }

    fn clipboard_set(&self, text: &str) {
        (self.clipboard_set)(self.ctx, c_string(text).as_ptr());
    }

    fn file_dialog(&self, json: &str) -> Option<String> {
        let raw = (self.file_dialog)(self.ctx, c_string(json).as_ptr());
        (!raw.is_null()).then(|| self.take_string(raw, ""))
    }

    fn notify(&self, json: &str) -> bool {
        (self.notify)(self.ctx, c_string(json).as_ptr()) != 0
    }

    fn controller_configuration_schema(&self, id: u64) -> String {
        self.take_string((self.controller_configuration_schema)(self.ctx, id), "null")
    }

    fn check_plugin_file(&self, path: &str) -> Result<(), String> {
        let problem = self.take_string(
            (self.check_plugin_file)(self.ctx, c_string(path).as_ptr()),
            "cannot be checked",
        );
        if problem.is_empty() {
            Ok(())
        } else {
            Err(problem)
        }
    }

    fn plugins(&self) -> String {
        self.take_string((self.plugins)(self.ctx), "[]")
    }

    fn send_message(&self, to: &str, topic: &str, json: &str) -> bool {
        let (to, topic, json) = (c_string(to), c_string(topic), c_string(json));
        (self.send_message)(self.ctx, to.as_ptr(), topic.as_ptr(), json.as_ptr()) != 0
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
    let name = guarded(Some(inst), "info", String::new(), || {
        inst.plugin.info().name
    });
    host.open_notifications(&name);
    guarded(Some(inst), "load", (), || inst.plugin.load(host));
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_unload(plugin: *mut c_void) {
    if plugin.is_null() {
        return;
    }
    // SAFETY: see module docs.
    let inst = unsafe { instance(plugin) };
    // From here on notifications are refused, also from threads the plugin forgot to stop.
    if let Some(host) = inst.host.get() {
        host.close_notifications();
    }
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

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_device_mode_changed(plugin: *mut c_void, rust_id: u64) {
    with_instance(plugin, (), |inst| {
        if let Some(host) = inst.host.get() {
            guarded(Some(inst), "DeviceHandler::on_mode", (), || {
                host.device_mode_changed(rust_id);
            });
        }
    });
}

/// Runs `f` with the plugin instance unless the pointer is null.
fn with_instance<T>(plugin: *mut c_void, fallback: T, f: impl FnOnce(&Instance) -> T) -> T {
    if plugin.is_null() {
        return fallback;
    }
    // SAFETY: see module docs.
    f(unsafe { instance(plugin) })
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_controllers_changed(plugin: *mut c_void) {
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_controllers_changed", (), || {
            inst.plugin.on_controllers_changed();
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_profile_about_to_load(plugin: *mut c_void) {
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_profile_about_to_load", (), || {
            inst.plugin.on_profile_about_to_load();
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_profile_load(plugin: *mut c_void, json: *const c_char) {
    // SAFETY: the shim passes a valid string or null (module docs).
    let json = unsafe { str_arg(json) };
    let data = serde_json::from_str(&json).unwrap_or_default();
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_profile_load", (), || {
            inst.plugin.on_profile_load(data);
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_profile_save(plugin: *mut c_void) -> *mut c_char {
    let json = with_instance(plugin, "null".to_owned(), |inst| {
        guarded(Some(inst), "on_profile_save", "null".to_owned(), || {
            inst.plugin.on_profile_save().to_string()
        })
    });
    into_c(&json)
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_sdk_command(
    plugin: *mut c_void,
    packet_id: u32,
    data: *const u8,
    size: u32,
    out_size: *mut u32,
) -> *mut u8 {
    let input: &[u8] = if data.is_null() || size == 0 {
        &[]
    } else {
        // SAFETY: the shim passes OpenRGB's packet buffer of `size` bytes, valid for the call.
        unsafe { std::slice::from_raw_parts(data, size as usize) }
    };
    let reply = with_instance(plugin, None, |inst| {
        guarded(Some(inst), "on_sdk_command", None, || {
            inst.plugin.on_sdk_command(packet_id, input)
        })
    });
    let Some(reply) = reply.filter(|r| u32::try_from(r.len()).is_ok()) else {
        return std::ptr::null_mut();
    };
    if !out_size.is_null() {
        // SAFETY: out_size points to the shim's u32; the length fits (filtered above).
        unsafe { *out_size = u32::try_from(reply.len()).unwrap_or(0) };
    }
    Box::into_raw(reply.into_boxed_slice()).cast::<u8>()
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_free_bytes(data: *mut u8, size: u32) {
    if !data.is_null() {
        let slice = std::ptr::slice_from_raw_parts_mut(data, size as usize);
        // SAFETY: created by Box::into_raw of a boxed slice of `size` bytes in
        // orgb_rs_sdk_command and freed exactly once by the shim.
        drop(unsafe { Box::from_raw(slice) });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_tray_menu(plugin: *mut c_void) -> *mut c_char {
    let menu = with_instance(plugin, None, |inst| {
        guarded(Some(inst), "tray_menu", None, || inst.plugin.tray_menu())
    });
    match menu.and_then(|m| serde_json::to_string(&m).ok()) {
        Some(json) => into_c(&json),
        None => std::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_settings_changed(plugin: *mut c_void) {
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_settings_changed", (), || {
            inst.plugin.on_settings_changed();
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_plugins_changed(plugin: *mut c_void) {
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_plugins_changed", (), || {
            inst.plugin.on_plugins_changed();
        });
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn orgb_rs_message(
    plugin: *mut c_void,
    from: *const c_char,
    topic: *const c_char,
    json: *const c_char,
) {
    // SAFETY: the shim passes valid strings or null (module docs).
    let (from, topic, json) = unsafe { (str_arg(from), str_arg(topic), str_arg(json)) };
    let Ok(data) = serde_json::from_str(&json) else {
        return;
    };
    with_instance(plugin, (), |inst| {
        guarded(Some(inst), "on_message", (), || {
            inst.plugin.on_message(&from, &topic, data);
        });
    });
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
