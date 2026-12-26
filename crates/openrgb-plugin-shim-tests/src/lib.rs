//! The plugin the shim tests load: two virtual devices, created on load.
//!
//! The C++ harness (`cpp/harness.cpp`) steers it through two exported functions:
//! [`shim_test_drop_one_device`] removes a device while the plugin runs, and
//! [`shim_test_set_keep_devices`] makes [`Plugin::unload`] leave the devices to the shim
//! instead of dropping them, which exercises the shim's own clean-up of leftover devices.

use openrgb_plugin::{
    Color, Device, DeviceHandler, DeviceSpec, DeviceType, Host, LogLevel, Plugin, PluginInfo,
    ZoneSpec, export_plugin,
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

struct ShimTest;

impl Plugin for ShimTest {
    fn info(&self) -> PluginInfo {
        PluginInfo::new("ShimTestPlugin", "Shim test")
    }

    fn load(&self, host: Host) {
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
