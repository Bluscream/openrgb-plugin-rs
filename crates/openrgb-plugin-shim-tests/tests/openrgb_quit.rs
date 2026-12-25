//! End-to-end: the test plugin in a real OpenRGB, which must quit cleanly while the plugin has
//! devices (the crash fixed in 0.2.5).
//!
//! Opt-in, because it needs an OpenRGB 1.1 binary built with the same Qt as the plugin:
//!
//! ```sh
//! OPENRGB_BIN=/path/to/OpenRGB.AppImage cargo test -p openrgb-plugin-shim-tests --test openrgb_quit -- --ignored
//! ```
//!
//! It runs OpenRGB with a temporary configuration, no hardware detection and its own SDK port,
//! so it does not touch a running OpenRGB or any device. OpenRGB needs a display: use the
//! desktop session or `xvfb-run` (an `AppImage` without FUSE also needs
//! `APPIMAGE_EXTRACT_AND_RUN=1`). Unix only: it quits OpenRGB with SIGTERM, which OpenRGB
//! handles like its Exit menu entry (`aboutToQuit`, then the plugins are unloaded).
#![cfg(unix)]

use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DEVICES: usize = openrgb_shim_test_plugin::DEVICES;
const SDK_PORT: &str = "16799";

fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    done()
}

/// The OpenRGB process in process group `group`: the started process itself, or for an
/// `AppImage` the OpenRGB it runs. Only that one is signalled; signalling the `AppImage` runtime
/// as well unmounts OpenRGB's files while it is still shutting down.
fn openrgb_pid(group: u32) -> u32 {
    let in_group = |pid: &str| -> Option<String> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // pid (comm) state ppid pgrp ...; comm may contain spaces, so split after ')'.
        let pgrp = stat.rsplit_once(')')?.1.split_whitespace().nth(2)?;
        (pgrp == group.to_string())
            .then(|| std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default())
    };
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .find_map(|entry| {
            let pid = entry.file_name().to_string_lossy().into_owned();
            let comm = in_group(&pid)?;
            comm.trim()
                .eq_ignore_ascii_case("openrgb")
                .then(|| pid.parse().ok())?
        })
        .unwrap_or(group)
}

#[test]
#[ignore = "needs an OpenRGB 1.1 binary in OPENRGB_BIN; run with --ignored"]
fn openrgb_quits_cleanly_with_plugin_devices() {
    let openrgb = std::env::var_os("OPENRGB_BIN")
        .expect("set OPENRGB_BIN to an OpenRGB 1.1 binary built with the plugin's Qt");

    let config = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("openrgb-quit-{}", std::process::id()));
    let plugins = config.join("plugins");
    let _ = std::fs::remove_dir_all(&config);
    std::fs::create_dir_all(&plugins).expect("temporary config directory");
    let plugin = openrgb_shim_test_plugin::find_cdylib()
        .expect("test plugin cdylib not found next to the test");
    std::fs::copy(
        &plugin,
        plugins.join(plugin.file_name().expect("file name")),
    )
    .expect("copying the test plugin");

    let log_path = config.join("stdout.log");
    let log = std::fs::File::create(&log_path).expect("log file");
    let mut child = Command::new(&openrgb)
        .arg("--config")
        .arg(&config)
        .args([
            "--nodetect",
            "--noautoconnect",
            "--server-port",
            SDK_PORT,
            "--gui",
            "-vv",
        ])
        .stdout(log.try_clone().expect("log handle"))
        .stderr(log)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("starting OpenRGB");
    let read_log = || std::fs::read_to_string(&log_path).unwrap_or_default();

    let registered = wait_until(Duration::from_secs(30), || {
        read_log()
            .matches("Registering RGB controller Shim test device")
            .count()
            == DEVICES
    });
    if !registered {
        let _ = child.kill();
        panic!(
            "the plugin's devices never appeared in OpenRGB; log:\n{}",
            read_log()
        );
    }

    let target = openrgb_pid(child.id());
    let status = Command::new("kill")
        .args(["-TERM", &target.to_string()])
        .status()
        .expect("running kill");
    assert!(status.success(), "kill -TERM {target} failed");

    let mut exit = None;
    let quit = wait_until(Duration::from_secs(20), || {
        exit = child.try_wait().expect("waiting for OpenRGB");
        exit.is_some()
    });
    if !quit {
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{}", child.id())])
            .status();
        panic!("OpenRGB did not quit within 20 s; log:\n{}", read_log());
    }
    let exit = exit.expect("exit status");
    let log = read_log();
    assert!(
        exit.success(),
        "OpenRGB exited with {exit} (crash on quit?); log:\n{log}"
    );
    assert!(
        log.contains("finishing with exit code 0"),
        "OpenRGB did not finish normally; log:\n{log}"
    );
    let _ = std::fs::remove_dir_all(&config);
}
