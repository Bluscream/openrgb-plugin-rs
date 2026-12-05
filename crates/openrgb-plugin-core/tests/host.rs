//! Host behaviour against a fake backend: settings, device lifecycle and colour routing.
// The fake backend's helpers are test code too; a poisoned mutex there should fail the test.
#![allow(clippy::unwrap_used)]

use openrgb_plugin_core::{Backend, Color, DeviceHandler, DeviceSpec, Host, LogLevel, ZoneSpec};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    settings: Mutex<String>,
    created: Mutex<Vec<(u64, String)>>,
    removed: Mutex<Vec<u64>>,
    colors: Mutex<Vec<u32>>,
    ui: Mutex<Vec<String>>,
    fail_create: bool,
}

/// The test keeps one handle to inspect, the Host owns the other.
struct Shared(Arc<Fake>);

impl std::ops::Deref for Shared {
    type Target = Fake;
    fn deref(&self) -> &Fake {
        &self.0
    }
}

impl Backend for Shared {
    fn log(&self, _: LogLevel, _: &str) {}
    fn settings(&self) -> String {
        self.settings.lock().unwrap().clone()
    }
    fn set_settings(&self, json: &str) {
        json.clone_into(&mut self.settings.lock().unwrap());
    }
    fn device_create(&self, spec_json: &str, rust_id: u64) -> Option<u64> {
        if self.fail_create {
            return None;
        }
        self.created
            .lock()
            .unwrap()
            .push((rust_id, spec_json.to_owned()));
        Some(100 + rust_id)
    }
    fn device_update(&self, _: u64, _: &str) {}
    fn device_remove(&self, device: u64) {
        self.removed.lock().unwrap().push(device);
    }
    fn device_colors(&self, _: u64) -> Vec<u32> {
        self.colors.lock().unwrap().clone()
    }
    fn device_set_colors(&self, _: u64, colors: &[u32]) {
        *self.colors.lock().unwrap() = colors.to_vec();
    }
    fn ui_update(&self, json: &str) {
        self.ui.lock().unwrap().push(json.to_owned());
    }
}

fn host(fake: &Arc<Fake>) -> Host {
    Host::new(Box::new(Shared(Arc::clone(fake))))
}

#[derive(Default)]
struct Recorder(Mutex<Vec<Vec<Color>>>);
impl DeviceHandler for Recorder {
    fn on_colors(&self, colors: &[Color]) {
        self.0.lock().unwrap().push(colors.to_vec());
    }
}

fn spec() -> DeviceSpec {
    DeviceSpec {
        name: "Test".into(),
        zones: vec![ZoneSpec::linear("Strip", 2)],
        ..DeviceSpec::default()
    }
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct Cfg {
    url: String,
    n: u32,
}

#[test]
fn settings_default_when_empty_and_round_trip() {
    let fake = Arc::new(Fake::default());
    *fake.settings.lock().unwrap() = "{}".into();
    let h = host(&fake);
    assert_eq!(h.settings::<Cfg>().unwrap(), Cfg::default());

    let cfg = Cfg {
        url: "http://x".into(),
        n: 3,
    };
    h.save_settings(&cfg).unwrap();
    assert_eq!(h.settings::<Cfg>().unwrap(), cfg);
}

#[test]
fn bad_settings_are_an_error_not_a_panic() {
    let fake = Arc::new(Fake::default());
    *fake.settings.lock().unwrap() = r#"{"url": 5}"#.into();
    assert!(host(&fake).settings::<Cfg>().is_err());
}

#[test]
fn device_spec_reaches_the_host_as_json() {
    let fake = Arc::new(Fake::default());
    let _device = host(&fake)
        .create_device(&spec(), Arc::new(Recorder::default()))
        .unwrap();
    let (_, json) = fake.created.lock().unwrap()[0].clone();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["name"], "Test");
    assert_eq!(v["device_type"], "virtual");
    assert_eq!(v["zones"][0]["kind"], "linear");
    assert_eq!(v["zones"][0]["leds"], 2);
}

#[test]
fn failed_create_is_an_error() {
    let fake = Arc::new(Fake {
        fail_create: true,
        ..Fake::default()
    });
    assert!(
        host(&fake)
            .create_device(&spec(), Arc::new(Recorder::default()))
            .is_err()
    );
}

#[test]
fn dropping_the_device_removes_it() {
    let fake = Arc::new(Fake::default());
    let device = host(&fake)
        .create_device(&spec(), Arc::new(Recorder::default()))
        .unwrap();
    assert!(fake.removed.lock().unwrap().is_empty());
    drop(device);
    assert_eq!(fake.removed.lock().unwrap().len(), 1);
}

#[test]
fn set_colors_uses_openrgb_packing() {
    let fake = Arc::new(Fake::default());
    let device = host(&fake)
        .create_device(&spec(), Arc::new(Recorder::default()))
        .unwrap();
    device.set_colors(&[Color::new(1, 2, 3)]);
    assert_eq!(*fake.colors.lock().unwrap(), vec![0x0003_0201]);
    assert_eq!(device.colors(), vec![Color::new(1, 2, 3)]);
}

#[test]
fn controllers_parse_and_paint_uses_openrgb_packing() {
    type Painted = Arc<Mutex<Vec<(u64, Vec<u32>)>>>;
    struct Ctl(Painted);
    impl Backend for Ctl {
        fn log(&self, _: LogLevel, _: &str) {}
        fn settings(&self) -> String {
            "{}".into()
        }
        fn set_settings(&self, _: &str) {}
        fn device_create(&self, _: &str, _: u64) -> Option<u64> {
            None
        }
        fn device_update(&self, _: u64, _: &str) {}
        fn device_remove(&self, _: u64) {}
        fn device_colors(&self, _: u64) -> Vec<u32> {
            Vec::new()
        }
        fn device_set_colors(&self, _: u64, _: &[u32]) {}
        fn ui_update(&self, _: &str) {}
        fn controllers(&self) -> String {
            r#"[{"id":42,"name":"KB","vendor":"V","location":"L","serial":"S","type":"keyboard","leds":104,"own":false}]"#
                .into()
        }
        fn controller_set_colors(&self, id: u64, colors: &[u32]) {
            self.0.lock().unwrap().push((id, colors.to_vec()));
        }
    }
    let painted: Painted = Arc::default();
    let host = Host::new(Box::new(Ctl(Arc::clone(&painted))));
    let list = host.controllers();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "KB");
    assert_eq!(list[0].device_type, "keyboard");
    assert_eq!(list[0].leds, 104);
    assert_eq!(list[0].stable_key(), "KB|L|S");
    host.paint_controller(42, &[Color::new(1, 2, 3)]);
    assert_eq!(*painted.lock().unwrap(), vec![(42, vec![0x0003_0201])]);
}

#[test]
fn ui_updates_are_serialized() {
    let fake = Arc::new(Fake::default());
    host(&fake).update_ui(&openrgb_plugin_core::ui::Update::text("status", "ok"));
    assert_eq!(fake.ui.lock().unwrap()[0], r#"{"id":"status","text":"ok"}"#);
}
