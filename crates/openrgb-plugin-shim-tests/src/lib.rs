//! The plugin the shim tests load: two virtual devices, created on load.
//!
//! The C++ harness (`cpp/harness.cpp`) steers it through two exported functions:
//! [`shim_test_drop_one_device`] removes a device while the plugin runs, and
//! [`shim_test_set_keep_devices`] makes [`Plugin::unload`] leave the devices to the shim
//! instead of dropping them, which exercises the shim's own clean-up of leftover devices.

use openrgb_plugin::{
    Color, Device, DeviceHandler, DeviceSpec, DeviceType, Host, LogLevel, Notification,
    NotifyError, Plugin, PluginInfo, Severity, ZoneSpec, export_plugin,
};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// How many devices the plugin creates on load.
pub const DEVICES: usize = 2;

static KEEP_DEVICES: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<Vec<Device>> = Mutex::new(Vec::new());

fn live() -> std::sync::MutexGuard<'static, Vec<Device>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Kept after unload on purpose, as a plugin that forgot to stop a thread would.
static HOST: Mutex<Option<Host>> = Mutex::new(None);

/// How often the plugin heard that the loaded plugins changed while itself was listed.
static PLUGIN_CHANGES: AtomicI32 = AtomicI32::new(0);
/// Messages that arrived as sent.
static MESSAGES: AtomicI32 = AtomicI32::new(0);

static LAST_MODE: AtomicI32 = AtomicI32::new(-1);
static COLOR_CALLS: AtomicI32 = AtomicI32::new(0);

struct Record;
impl DeviceHandler for Record {
    fn on_colors(&self, _colors: &[Color]) {
        COLOR_CALLS.fetch_add(1, Ordering::SeqCst);
    }
    fn on_mode(&self, mode: usize, _colors: &[Color]) {
        LAST_MODE.store(i32::try_from(mode).unwrap_or(-1), Ordering::SeqCst);
    }
}

const KEY: &str = "ShimTestPlugin";

fn test_message() -> serde_json::Value {
    serde_json::json!({"level": 42, "name": "Mäuse \"1\""})
}

struct ShimTest;

impl Plugin for ShimTest {
    fn info(&self) -> PluginInfo {
        let mut info = PluginInfo::new(KEY, "Shim test");
        info.icon_png = include_bytes!("../../../docs/icon.png").to_vec();
        info
    }

    fn load(&self, host: Host) {
        MESSAGES.store(0, Ordering::SeqCst);
        PLUGIN_CHANGES.store(0, Ordering::SeqCst);
        *HOST.lock().unwrap_or_else(PoisonError::into_inner) = Some(host.clone());
        let mut devices = live();
        for n in 0..DEVICES {
            let spec = DeviceSpec {
                name: format!("Shim test device {n}"),
                serial: format!("shim-test-{n}"),
                device_type: DeviceType::Ledstrip,
                zones: vec![ZoneSpec::linear("Strip", 4)],
                modes: vec!["Rainbow".into()],
                ..DeviceSpec::default()
            };
            match host.create_device(&spec, Arc::new(Record)) {
                Ok(device) => devices.push(device),
                Err(e) => host.log(LogLevel::Error, format!("[Shim test] {e}")),
            }
        }
    }

    fn on_plugins_changed(&self) {
        let host = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if host.is_some_and(|h| h.plugins().iter().any(|p| p == KEY)) {
            PLUGIN_CHANGES.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn on_message(&self, from: &str, topic: &str, data: serde_json::Value) {
        if from == KEY && topic == "tést" && data == test_message() {
            MESSAGES.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn unload(&self) {
        let devices = std::mem::take(&mut *live());
        if KEEP_DEVICES.load(Ordering::SeqCst) {
            // Not dropped, so never removed by Rust: the shim must clean them up itself.
            std::mem::forget(devices);
        }
    }
}

export_plugin!(ShimTest);

/// Makes the next unloads keep (leak) the devices instead of dropping them.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_set_keep_devices(keep: bool) {
    KEEP_DEVICES.store(keep, Ordering::SeqCst);
}

/// Finds this plugin's cdylib for the tests, which link the rlib but must load the cdylib.
///
/// Searched from the test executable upwards: next to it and in its ancestors (the `deps/`
/// layout of older Cargo), and in the `*/out/` directories beside them (the build directory
/// of newer Cargo, where the library of a `cargo test` run stays). The newest match wins.
#[must_use]
pub fn find_cdylib() -> Option<std::path::PathBuf> {
    let file = format!(
        "{}openrgb_shim_test_plugin{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let exe = std::env::current_exe().ok()?;
    let modified = |p: &std::path::Path| p.metadata().and_then(|m| m.modified()).ok();
    exe.ancestors().skip(1).find_map(|dir| {
        let mut found: Vec<std::path::PathBuf> = std::iter::once(dir.join(&file))
            .chain(
                std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path().join("out").join(&file)),
            )
            .filter(|p| p.is_file())
            .collect();
        found.sort_by_key(|p| modified(p));
        found.pop()
    })
}

/// Drops one device while the plugin runs; false when there was none.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_drop_one_device() -> bool {
    live().pop().is_some()
}

/// The mode the plugin last heard of, -1 for none.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_last_mode() -> i32 {
    LAST_MODE.load(Ordering::SeqCst)
}

/// Sends a notification; `severity` 0 info, 1 warning, 2 error. Returns 0 when it was sent, else
/// 1 too many, 2 unloading, 3 unavailable, 4 empty, 5 never loaded.
///
/// # Safety
/// `title` and `text` must be NUL-terminated strings.
#[allow(unsafe_code)] // called by the harness with C strings
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shim_test_notify(
    severity: i32,
    title: *const std::ffi::c_char,
    text: *const std::ffi::c_char,
) -> i32 {
    // SAFETY: guaranteed by the caller.
    let (title, text) = unsafe {
        (
            std::ffi::CStr::from_ptr(title).to_string_lossy(),
            std::ffi::CStr::from_ptr(text).to_string_lossy(),
        )
    };
    let severity = match severity {
        2 => Severity::Error,
        1 => Severity::Warning,
        _ => Severity::Info,
    };
    let host = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    match host.map(|h| h.notify(&Notification::new(severity, title, text))) {
        Some(Ok(())) => 0,
        Some(Err(NotifyError::TooMany)) => 1,
        Some(Err(NotifyError::Unloading)) => 2,
        Some(Err(NotifyError::Empty)) => 4,
        Some(Err(_)) => 3,
        None => 5,
    }
}

/// Resets the notification limit, so that the harness can keep calls reaching the shim.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_refill_notifications() {
    if let Some(host) = &*HOST.lock().unwrap_or_else(PoisonError::into_inner) {
        host.refill_notifications();
    }
}

/// Sends a message to this plugin itself, or to one that is not loaded.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_send_message(to_self: bool) -> bool {
    let host = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let to = if to_self { KEY } else { "NotLoaded" };
    host.is_some_and(|h| h.send_message(to, "tést", &test_message()))
}

/// Whether OpenRGB would accept the plugin library at `path`.
///
/// # Safety
/// `path` must be a NUL-terminated string.
#[allow(unsafe_code)] // called by the harness with a C string
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shim_test_plugin_fits(path: *const std::ffi::c_char) -> bool {
    // SAFETY: guaranteed by the caller.
    let path = unsafe { std::ffi::CStr::from_ptr(path) }.to_string_lossy();
    let host = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    host.is_some_and(|h| {
        h.check_plugin_file(std::path::Path::new(path.as_ref()))
            .is_ok()
    })
}

/// Whether the first device's configuration schema arrives, and none for a stale id.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_reads_schema() -> bool {
    let host = HOST.lock().unwrap_or_else(PoisonError::into_inner).clone();
    host.is_some_and(|h| {
        let id = h.controllers().first().map_or(0, |c| c.id);
        let schema = h.controller_configuration_schema(id);
        schema["sleep"]["battery_percent"] == 42
            && schema["sleep"]["title"] == "bad \u{FFFD}"
            && h.controller_configuration_schema(1).is_null()
    })
}

/// Resets the counters behind it and returns messages received * 100 + changes of the plugin list.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_take_messages() -> i32 {
    MESSAGES.swap(0, Ordering::SeqCst) * 100 + PLUGIN_CHANGES.swap(0, Ordering::SeqCst)
}

/// How often the plugin was sent colours.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_color_calls() -> i32 {
    COLOR_CALLS.load(Ordering::SeqCst)
}

/// Selects a mode of the first device, as a plugin mirroring its light does.
#[allow(unsafe_code)] // only the symbol name, looked up by the harness; no unsafe code runs
#[unsafe(no_mangle)]
pub extern "C" fn shim_test_set_mode(mode: u32) {
    if let Some(device) = live().first() {
        device.set_mode(mode as usize);
    }
}
