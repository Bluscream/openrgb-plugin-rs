//! The safe, testable half of [`openrgb-plugin`](https://docs.rs/openrgb-plugin): the
//! [`Plugin`] trait, [`Host`], devices and the declarative settings tab.
//!
//! Plugins depend on `openrgb-plugin`, which re-exports everything here and adds the C ABI
//! glue; this crate exists so the API can be built and tested without that glue.

mod color;
mod device;
mod host;
pub mod ui;

pub use color::Color;
pub use device::{Device, DeviceHandler, DeviceSpec, DeviceType, Matrix, ZoneKind, ZoneSpec};
pub use host::{Backend, Controller, Error, Host, LogLevel};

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
        }
    }
}

/// An OpenRGB plugin. One instance lives for the whole OpenRGB session.
pub trait Plugin: Send + Sync + 'static {
    /// Metadata; called before [`Plugin::load`].
    fn info(&self) -> PluginInfo;

    /// OpenRGB finished loading the plugin. Keep `host` to talk to OpenRGB.
    fn load(&self, host: Host);

    /// OpenRGB is shutting down or the plugin was disabled. Stop threads, drop devices.
    fn unload(&self) {}

    /// The settings tab, or `None` for no tab. Called once, after [`Plugin::load`].
    fn ui(&self) -> Option<ui::Form> {
        None
    }

    /// The user interacted with the settings tab. Called on the GUI thread.
    fn on_ui_event(&self, _event: ui::Event) {}
}
