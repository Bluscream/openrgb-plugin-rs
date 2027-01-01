//! The safe, testable half of [`openrgb-plugin`](https://docs.rs/openrgb-plugin): the
//! [`Plugin`] trait, [`Host`], devices and the declarative settings tab.
//!
//! Plugins depend on `openrgb-plugin`, which re-exports everything here and adds the C ABI
//! glue; this crate exists so the API can be built and tested without that glue.

mod color;
mod controller;
mod device;
mod host;
mod notification;
pub mod ui;

pub use color::Color;
pub use controller::{Controller, ControllerZone, MatrixMap, ZoneSegment, ZoneType};
pub use device::{Device, DeviceHandler, DeviceSpec, DeviceType, Matrix, ZoneKind, ZoneSpec};
pub use host::{Backend, Error, Host, LogLevel};
pub use notification::{Notification, NotifyError, Severity};

use serde::Serialize;

/// Plugin metadata shown in OpenRGB's plugin list.
#[derive(Debug, Clone, Serialize)]
pub struct PluginInfo {
    /// Display name
    pub name: String,
    /// One-line description
    pub description: String,
    /// Version, e.g. `env!("CARGO_PKG_VERSION")`
    pub version: String,
    /// Commit id, optional
    pub commit: String,
    /// Project URL
    pub url: String,
    /// Label of the settings tab
    pub tab_label: String,
    /// Key under which settings are stored in `OpenRGB.json`
    pub settings_key: String,
    /// Icon shown in OpenRGB's plugin list (PNG bytes, e.g. `include_bytes!`), optional
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub icon_png: Vec<u8>,
    /// Plugin SDK protocol version reported to OpenRGB's network clients
    pub protocol_version: u32,
    /// Also report `event == "changed"` for the original input kinds (text, password, int,
    /// check) whenever they change; the newer kinds always do
    pub live_events: bool,
}

impl PluginInfo {
    /// Info with the settings key `settings_key` and the tab labelled `name`.
    #[must_use]
    pub fn new(settings_key: &str, name: &str) -> Self {
        Self {
            name: name.to_owned(),
            description: String::new(),
            version: String::new(),
            commit: String::new(),
            url: String::new(),
            tab_label: name.to_owned(),
            settings_key: settings_key.to_owned(),
            icon_png: Vec::new(),
            protocol_version: 0,
            live_events: false,
        }
    }
}

/// An OpenRGB plugin. One instance lives for the whole OpenRGB session.
///
/// OpenRGB calls `load`, `ui`, `on_ui_event` and the profile hooks on its GUI thread; the other
/// hooks may come from any thread.
pub trait Plugin: Send + Sync + 'static {
    /// Metadata; called before [`Plugin::load`].
    fn info(&self) -> PluginInfo;

    /// OpenRGB finished loading the plugin. Keep `host` to talk to OpenRGB.
    fn load(&self, host: Host);

    /// OpenRGB is shutting down or the plugin was disabled. Stop threads, drop devices.
    fn unload(&self) {}

    /// The settings tab, or `None` for no settings. Called once, after [`Plugin::load`].
    ///
    /// OpenRGB gives every plugin a tab, so with `None` the tab only says that the plugin has
    /// no settings.
    fn ui(&self) -> Option<ui::Form> {
        None
    }

    /// The user interacted with the settings tab, a window or the tray menu. Called on the GUI
    /// thread.
    fn on_ui_event(&self, _event: ui::Event) {}

    /// OpenRGB's device list changed, or a device was hidden, shown or redescribed. Controller
    /// ids from before may be stale; read [`Host::controllers`] again.
    fn on_controllers_changed(&self) {}

    /// A profile is about to be loaded.
    fn on_profile_about_to_load(&self) {}

    /// A profile was loaded; `data` is what [`Plugin::on_profile_save`] stored in it
    /// (`Value::Null` if nothing).
    fn on_profile_load(&self, _data: serde_json::Value) {}

    /// A profile is being saved; the returned value is stored in it for this plugin.
    fn on_profile_save(&self) -> serde_json::Value {
        serde_json::Value::Null
    }

    /// An OpenRGB SDK client sent this plugin a packet; the reply bytes, if any, go back to it.
    fn on_sdk_command(&self, _packet_id: u32, _data: &[u8]) -> Option<Vec<u8>> {
        None
    }

    /// The plugin's submenu in OpenRGB's tray menu, or `None`. Called once, after `load`.
    fn tray_menu(&self) -> Option<ui::TrayMenu> {
        None
    }

    /// Another Rust plugin was loaded or unloaded, see [`Host::plugins`]. Called on the GUI
    /// thread, also once after this plugin was loaded.
    fn on_plugins_changed(&self) {}

    /// A message from another Rust plugin ([`Host::send_message`]); `from` is its settings key.
    /// Called on the GUI thread. Check `data`: the other plugin may be another version.
    fn on_message(&self, _from: &str, _topic: &str, _data: serde_json::Value) {}

    /// OpenRGB saved its settings (e.g. the language changed).
    fn on_settings_changed(&self) {}
}
