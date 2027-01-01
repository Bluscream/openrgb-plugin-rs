//! Runs the C++ harness (`cpp/harness.cpp`): the test plugin, loaded through `QPluginLoader`,
//! against a fake OpenRGB that reports any device page outliving its controller.
//!
//! A custom `main` (`harness = false`) because Qt wants its application object on the main
//! thread.

use std::ffi::{CStr, CString, c_char, c_int};

#[allow(unsafe_code)] // the harness's C entry point; see `run` for the contract
unsafe extern "C" {
    fn shim_harness_run(
        plugin_path: *const c_char,
        scenario: c_int,
        expected_devices: usize,
        out: *mut c_char,
        out_len: usize,
    ) -> c_int;
}

const SCENARIOS: [(c_int, &str); 12] = [
    (0, "quit: the plugin drops its devices in unload"),
    (
        1,
        "quit: the plugin keeps its devices, the shim removes them",
    ),
    (2, "disabled while OpenRGB runs"),
    (3, "device removed while the plugin runs, then quit"),
    (4, "modes: chosen in OpenRGB and by the plugin, then quit"),
    (5, "notifications: no tray icon, hidden, unsupported"),
    (6, "notifications: shown through OpenRGB's tray icon"),
    (7, "notifications: a loop is limited"),
    (8, "notifications: queued, then quit before they are shown"),
    (9, "notifications: threads still sending during the unload"),
    (
        11,
        "messages between plugins, one still queued at the unload",
    ),
    // Last: it unloads the plugin's library.
    (
        10,
        "notifications: queued, then the plugin object is deleted",
    ),
];

fn run(plugin: &CStr, scenario: c_int) -> Result<(), String> {
    let mut out = vec![0u8; 4096];
    // SAFETY: `plugin` is a NUL-terminated path and `out` a writable buffer of `out.len()`
    // bytes; the harness writes at most that many bytes, NUL included, and keeps neither.
    #[allow(unsafe_code)]
    let failed = unsafe {
        shim_harness_run(
            plugin.as_ptr(),
            scenario,
            openrgb_shim_test_plugin::DEVICES,
            out.as_mut_ptr().cast(),
            out.len(),
        )
    };
    if failed == 0 {
        return Ok(());
    }
    let text = CStr::from_bytes_until_nul(&out).map_or_else(
        |_| "(no report)".to_owned(),
        |s| s.to_string_lossy().trim_end().to_owned(),
    );
    Err(text)
}

fn main() {
    let path = openrgb_shim_test_plugin::find_cdylib()
        .expect("test plugin cdylib not found next to the test (run `cargo test -p openrgb-plugin-shim-tests`)");
    let plugin = CString::new(path.to_string_lossy().into_owned()).expect("path without NUL");

    let mut failures = 0;
    for (scenario, name) in SCENARIOS {
        match run(&plugin, scenario) {
            Ok(()) => println!("test shim::{scenario} {name} ... ok"),
            Err(report) => {
                failures += 1;
                println!("test shim::{scenario} {name} ... FAILED\n{report}");
            }
        }
    }
    println!(
        "\ntest result: {}. {} passed; {failures} failed",
        if failures == 0 { "ok" } else { "FAILED" },
        SCENARIOS.len() - failures
    );
    if failures > 0 {
        std::process::exit(1);
    }
}
