//! ABI 3 host functions against a recording fake backend: per-LED writes, modes, profiles,
//! windows, images and file dialogs.
// The fake backend's helpers are test code too; a poisoned mutex there should fail the test.
#![allow(clippy::unwrap_used)]

use openrgb_plugin_core::ui::{FileDialog, Form, Image, Window};
use openrgb_plugin_core::{Backend, Color, Host, LogLevel};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<String>>,
    leds: Mutex<Vec<(u64, u32, Vec<u32>)>>,
    image: Mutex<Option<(String, u32, u32, usize)>>,
}

struct Shared(Arc<Fake>);

impl Shared {
    fn record(&self, call: String) {
        self.0.calls.lock().unwrap().push(call);
    }
}

impl Backend for Shared {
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
    fn controller_set_leds(&self, id: u64, start: u32, colors: &[u32]) {
        self.0
            .leds
            .lock()
            .unwrap()
            .push((id, start, colors.to_vec()));
    }
    fn controller_update(&self, id: u64) {
        self.record(format!("update {id}"));
    }
    fn controller_set_mode(&self, id: u64, name: &str) -> bool {
        self.record(format!("mode {id} {name}"));
        name == "Direct"
    }
    fn controller_colors(&self, _: u64) -> Vec<u32> {
        vec![0x0003_0201]
    }
    fn config_dir(&self) -> String {
        "C:/cfg".into()
    }
    fn settings_key(&self, key: &str) -> String {
        if key == "UserInterface" {
            r#"{"language":"de_DE"}"#.into()
        } else {
            "{}".into()
        }
    }
    fn profile_list(&self) -> String {
        r#"["a","b"]"#.into()
    }
    fn save_profile(&self, name: &str, plugin_json: &str) -> bool {
        self.record(format!("save {name} {plugin_json}"));
        true
    }
    fn ui_image(&self, id: &str, width: u32, height: u32, rgba: &[u8]) {
        *self.0.image.lock().unwrap() = Some((id.to_owned(), width, height, rgba.len()));
    }
    fn window_open(&self, json: &str) {
        self.record(format!("open {json}"));
    }
    fn window_close(&self, id: &str) {
        self.record(format!("close {id}"));
    }
    fn open_url(&self, url: &str) {
        self.record(format!("url {url}"));
    }
    fn clipboard_set(&self, text: &str) {
        self.record(format!("clip {text}"));
    }
    fn file_dialog(&self, json: &str) -> Option<String> {
        json.contains("\"save\":true")
            .then(|| "C:/out.json".to_owned())
    }
}

fn host(fake: &Arc<Fake>) -> Host {
    Host::new(Box::new(Shared(Arc::clone(fake))))
}

#[test]
fn led_writes_use_openrgb_packing_and_offsets() {
    let fake = Arc::new(Fake::default());
    let h = host(&fake);
    h.set_controller_leds(7, 3, &[Color::new(1, 2, 3)]);
    h.update_controller(7);
    assert_eq!(*fake.leds.lock().unwrap(), vec![(7, 3, vec![0x0003_0201])]);
    assert!(h.set_controller_mode(7, "Direct"));
    assert!(!h.set_controller_mode(7, "Static"));
    assert_eq!(h.controller_colors(7), vec![Color::new(1, 2, 3)]);
    assert_eq!(
        *fake.calls.lock().unwrap(),
        vec!["update 7", "mode 7 Direct", "mode 7 Static"]
    );
}

#[test]
fn settings_profiles_and_paths() {
    let fake = Arc::new(Fake::default());
    let h = host(&fake);
    assert_eq!(h.config_dir(), Some(PathBuf::from("C:/cfg")));
    assert_eq!(h.settings_key("UserInterface")["language"], "de_DE");
    assert_eq!(h.profiles(), vec!["a", "b"]);
    assert!(h.save_profile("p", &serde_json::json!({"version": 2})));
    assert_eq!(*fake.calls.lock().unwrap(), vec![r#"save p {"version":2}"#]);
}

#[test]
fn images_must_match_their_size() {
    let fake = Arc::new(Fake::default());
    let h = host(&fake);
    h.show_image(
        "c",
        &Image {
            width: 2,
            height: 2,
            rgba: vec![0; 3],
        },
    );
    assert!(fake.image.lock().unwrap().is_none(), "short buffer dropped");
    h.show_image("c", &Image::from_colors(2, 2, &[]));
    assert_eq!(*fake.image.lock().unwrap(), Some(("c".into(), 2, 2, 16)));
}

#[test]
fn windows_urls_clipboard_and_file_dialogs() {
    let fake = Arc::new(Fake::default());
    let h = host(&fake);
    h.open_window(&Window {
        id: "w".into(),
        title: "T".into(),
        form: Form::default(),
        ..Window::default()
    });
    h.close_window("w");
    h.open_url("https://example.org");
    h.set_clipboard("x");
    let calls = fake.calls.lock().unwrap().clone();
    assert!(calls[0].starts_with(r#"open {"id":"w","title":"T""#));
    assert_eq!(calls[1..], ["close w", "url https://example.org", "clip x"]);
    assert_eq!(h.pick_file(&FileDialog::default()), None);
    let save = FileDialog {
        save: true,
        ..FileDialog::default()
    };
    assert_eq!(h.pick_file(&save), Some(PathBuf::from("C:/out.json")));
}
