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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// How many devices the plugin creates on load.
pub const DEVICES: usize = 2;

static KEEP_DEVICES: AtomicBool = AtomicBool::new(false);
static LIVE: Mutex<Vec<Device>> = Mutex::new(Vec::new());

fn live() -> std::sync::MutexGuard<'static, Vec<Device>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Ignore;
impl DeviceHandler for Ignore {
    fn on_colors(&self, _colors: &[Color]) {}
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
                ..DeviceSpec::default()
            };
            match host.create_device(&spec, Arc::new(Ignore)) {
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
