//! The plugins that can be installed, and whether they are.

use openrgb_plugin_core::Host;
use serde_json::Value;
use std::path::PathBuf;

/// A plugin this crate can install: those with public releases. A closed list on purpose: nothing a caller, a setting or a
/// message says can point the installer anywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum KnownPlugin {
    /// openrgb-hass-plugin-rs
    HomeAssistant,
    /// openrgb-esphome-plugin-rs
    Esphome,
    /// openrgb-mass-plugin-rs
    MusicAssistant,
    /// openrgb-effects-plugin-rs
    Effects,
    /// openrgb-artnet-plugin-rs
    Artnet,
}

impl KnownPlugin {
    /// All of them.
    pub const ALL: [Self; 5] = [
        Self::HomeAssistant,
        Self::Esphome,
        Self::MusicAssistant,
        Self::Effects,
        Self::Artnet,
    ];

    /// The part of its names that differs.
    const fn slug(self) -> &'static str {
        match self {
            Self::HomeAssistant => "hass",
            Self::Esphome => "esphome",
            Self::MusicAssistant => "mass",
            Self::Effects => "effects",
            Self::Artnet => "artnet",
        }
    }

    /// Its name in OpenRGB's plugin list (`PluginInfo::name`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::HomeAssistant => "Home Assistant Rust Plugin",
            Self::Esphome => "ESPHome Rust Plugin",
            Self::MusicAssistant => "Music Assistant Rust Plugin",
            Self::Effects => "OpenRGB Effects Rust Plugin",
            Self::Artnet => "Art-Net Rust Plugin",
        }
    }

    /// Its settings key, which is also its address for [`Host::send_message`].
    #[must_use]
    pub const fn settings_key(self) -> &'static str {
        match self {
            Self::HomeAssistant => "HassPlugin",
            Self::Esphome => "EsphomePlugin",
            Self::MusicAssistant => "MusicAssistantPlugin",
            Self::Effects => "EffectsPluginRs",
            Self::Artnet => "ArtnetPlugin",
        }
    }

    pub(crate) fn repository(self) -> String {
        format!(
            "https://github.com/Bluscream/openrgb-{}-plugin-rs",
            self.slug()
        )
    }

    /// Its release page, for installing by hand.
    #[must_use]
    pub fn release_page(self) -> String {
        format!("{}/releases/latest", self.repository())
    }

    /// Name of the library without extension, as in the release archive.
    pub(crate) fn stem(self) -> String {
        format!("openrgb_{}_plugin", self.slug())
    }
}

/// Whether a plugin is there and running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Loaded and reachable with [`Host::send_message`].
    Running,
    /// Installed, but switched off in OpenRGB's Settings > Plugins.
    Disabled,
    /// Installed but not reachable: OpenRGB has to be restarted first, or the plugin is too old
    /// to receive messages (built with an SDK before 0.5).
    Inactive,
    /// Not in OpenRGB's plugins folder.
    Missing,
}

pub(crate) fn plugins_dir(host: &Host) -> Option<PathBuf> {
    Some(host.config_dir()?.join("plugins"))
}

/// Looks up a plugin. Cheap; call it again after [`openrgb_plugin_core::Plugin::on_plugins_changed`].
#[must_use]
pub fn state(host: &Host, plugin: KnownPlugin) -> State {
    if host.plugins().iter().any(|k| k == plugin.settings_key()) {
        return State::Running;
    }
    let file = format!(
        "{}{}{}",
        std::env::consts::DLL_PREFIX,
        plugin.stem(),
        std::env::consts::DLL_SUFFIX
    );
    if !plugins_dir(host).is_some_and(|dir| dir.join(file).is_file()) {
        return State::Missing;
    }
    match enabled_in_list(&host.settings_key("Plugins"), plugin.name()) {
        Some(false) => State::Disabled,
        _ => State::Inactive,
    }
}

fn entries(list: &Value) -> impl DoubleEndedIterator<Item = &Value> {
    list["plugins"].as_array().into_iter().flatten()
}

/// The checkbox in Settings > Plugins; `None` when OpenRGB has not seen the plugin yet.
fn enabled_in_list(list: &Value, name: &str) -> Option<bool> {
    entries(list)
        .find(|p| p["name"] == name)
        .map(|p| p["enabled"].as_bool().unwrap_or(true))
}

/// Whether OpenRGB will load the plugin at its next start. OpenRGB 1.1 gives a plugin it has not
/// seen before the state of the last one in its list.
pub(crate) fn will_be_enabled(list: &Value, name: &str) -> bool {
    enabled_in_list(list, name)
        .or_else(|| entries(list).rev().find_map(|p| p["enabled"].as_bool()))
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_new_plugin_inherits_the_last_state() {
        let list = json!({"plugins": [
            {"name": "A", "enabled": false}, {"name": "B", "enabled": true}
        ]});
        assert!(!will_be_enabled(&list, "A"));
        assert!(will_be_enabled(&list, "B"));
        assert!(will_be_enabled(&list, "new"));
        let off =
            json!({"plugins": [{"name": "B", "enabled": true}, {"name": "A", "enabled": false}]});
        assert!(!will_be_enabled(&off, "new"));
        assert!(will_be_enabled(&json!({}), "new"));
    }
}
