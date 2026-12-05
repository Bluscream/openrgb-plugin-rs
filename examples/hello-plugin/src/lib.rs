//! Example plugin: adds an 8-LED virtual strip, logs colour changes made in OpenRGB, counts
//! them in its settings tab, and has a button that paints a rainbow onto the strip.

use openrgb_plugin::ui::{Event, Form, Item, Update};
use openrgb_plugin::{
    Color, Device, DeviceHandler, DeviceSpec, DeviceType, Host, LogLevel, Plugin, PluginInfo,
    ZoneSpec, export_plugin,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

const LEDS: u32 = 8;

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    loads: u64,
}

struct Counter {
    host: Host,
    changes: AtomicU64,
}

impl DeviceHandler for Counter {
    fn on_colors(&self, colors: &[Color]) {
        let n = self.changes.fetch_add(1, Ordering::Relaxed) + 1;
        let first = colors.first().copied().unwrap_or_default();
        self.host.log(
            LogLevel::Debug,
            format!("[Hello Rust] change #{n}, LED 1 = {first:?}"),
        );
        self.host.update_ui(&Update::text(
            "changes",
            format!("Colour changes from OpenRGB: {n}"),
        ));
    }
}

#[derive(Default)]
struct Hello {
    state: Mutex<Option<(Host, Device)>>,
}

impl Hello {
    fn spec() -> DeviceSpec {
        DeviceSpec {
            name: "Rust Hello Strip".into(),
            vendor: "openrgb-plugin-rs".into(),
            description: "Virtual strip from the Rust example plugin".into(),
            serial: "hello-rust-strip".into(),
            location: "Rust plugin".into(),
            device_type: DeviceType::Ledstrip,
            zones: vec![ZoneSpec::linear("Strip", LEDS)],
            ..DeviceSpec::default()
        }
    }

    fn rainbow() -> Vec<Color> {
        (0..LEDS)
            .map(|i| match i * 6 / LEDS {
                0 => Color::new(255, 0, 0),
                1 => Color::new(255, 160, 0),
                2 => Color::new(255, 255, 0),
                3 => Color::new(0, 255, 0),
                4 => Color::new(0, 80, 255),
                _ => Color::new(160, 0, 255),
            })
            .collect()
    }
}

impl Plugin for Hello {
    fn info(&self) -> PluginInfo {
        PluginInfo {
            description: "Example plugin written in Rust with openrgb-plugin".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            url: "https://github.com/Bluscream/openrgb-plugin-rs".into(),
            ..PluginInfo::new("HelloRustPlugin", "Hello (Rust)")
        }
    }

    fn load(&self, host: Host) {
        let mut settings: Settings = host.settings().unwrap_or_default();
        settings.loads += 1;
        if let Err(e) = host.save_settings(&settings) {
            host.log(
                LogLevel::Warning,
                format!("[Hello Rust] saving settings: {e}"),
            );
        }
        host.log(
            LogLevel::Info,
            format!("[Hello Rust] loaded ({} times so far)", settings.loads),
        );

        let counter = Arc::new(Counter {
            host: host.clone(),
            changes: AtomicU64::new(0),
        });
        match host.create_device(&Self::spec(), counter) {
            Ok(device) => {
                *self.state.lock().unwrap_or_else(PoisonError::into_inner) = Some((host, device));
            }
            Err(e) => host.log(LogLevel::Error, format!("[Hello Rust] {e}")),
        }
    }

    fn unload(&self) {
        // Dropping the device removes it from OpenRGB.
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }

    fn ui(&self) -> Option<Form> {
        Some(Form {
            items: vec![
                Item::Label {
                    id: String::new(),
                    text: "This tab is described in Rust and drawn by the C++ shim.".into(),
                },
                Item::Label {
                    id: "changes".into(),
                    text: "Colour changes from OpenRGB: 0".into(),
                },
                Item::Button {
                    id: "rainbow".into(),
                    label: "Paint rainbow".into(),
                },
            ],
        })
    }

    fn on_ui_event(&self, event: Event) {
        if event.id == "rainbow"
            && let Some((_, device)) = self
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_ref()
        {
            device.set_colors(&Self::rainbow());
        }
    }
}

export_plugin!(Hello::default());
