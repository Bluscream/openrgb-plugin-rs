//! The plugin's handle to OpenRGB: logging, settings, devices and the settings tab.

use crate::color::Color;
use crate::device::{Device, DeviceHandler, DeviceSpec};
use crate::ui::Update;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// OpenRGB log levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
#[allow(missing_docs)] // the variant names are the documentation
pub enum LogLevel {
    Fatal = 0,
    Error = 1,
    Warning = 2,
    Info = 3,
    Verbose = 4,
    Debug = 5,
    Trace = 6,
}

/// Errors from host operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// OpenRGB refused to create the device.
    #[error("OpenRGB could not create device '{0}'")]
    DeviceCreate(String),
    /// Settings JSON did not match the requested type.
    #[error("invalid settings: {0}")]
    Settings(#[from] serde_json::Error),
}

/// What the host must provide. Implemented over the C ABI in the real plugin and by fakes
/// in tests. Every method may be called from any thread.
pub trait Backend: Send + Sync {
    /// Writes a line to OpenRGB's log.
    fn log(&self, level: LogLevel, message: &str);
    /// The plugin's settings object as JSON (`{}` when nothing is stored).
    fn settings(&self) -> String;
    /// Replaces and saves the plugin's settings.
    fn set_settings(&self, json: &str);
    /// Creates and registers a device; returns its host id, or `None` on failure.
    fn device_create(&self, spec_json: &str, rust_id: u64) -> Option<u64>;
    /// Replaces a device's description.
    fn device_update(&self, device: u64, spec_json: &str);
    /// Unregisters and frees a device.
    fn device_remove(&self, device: u64);
    /// Current colours (OpenRGB `RGBColor` values).
    fn device_colors(&self, device: u64) -> Vec<u32>;
    /// Sets colours without notifying the plugin.
    fn device_set_colors(&self, device: u64, colors: &[u32]);
    /// Partial update of the settings tab.
    fn ui_update(&self, json: &str);
    /// Every device in OpenRGB as a JSON array (see [`Controller`]).
    fn controllers(&self) -> String {
        "[]".to_owned()
    }
    /// Puts a device in its direct mode and shows `colors` (one per LED).
    fn controller_set_colors(&self, _id: u64, _colors: &[u32]) {}
}

/// A device known to OpenRGB (hardware, other plugins' or this plugin's own).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Controller {
    /// Handle for [`Host::paint_controller`]; only valid until OpenRGB's device list changes.
    pub id: u64,
    /// Name
    pub name: String,
    /// Vendor
    #[serde(default)]
    pub vendor: String,
    /// Location
    #[serde(default)]
    pub location: String,
    /// Serial
    #[serde(default)]
    pub serial: String,
    /// Device type, e.g. `"keyboard"` (see [`crate::DeviceType`])
    #[serde(rename = "type", default)]
    pub device_type: String,
    /// Number of LEDs
    pub leds: u32,
    /// Created by this plugin
    #[serde(default)]
    pub own: bool,
}

impl Controller {
    /// Identity that survives OpenRGB restarts: name, location and serial.
    #[must_use]
    pub fn stable_key(&self) -> String {
        format!("{}|{}|{}", self.name, self.location, self.serial)
    }
}

type Handlers = HashMap<u64, (u64, Weak<dyn DeviceHandler>)>;

struct Inner {
    backend: Box<dyn Backend>,
    // rust_id -> (host_id, handler). Weak: the Device owns the handler.
    handlers: Mutex<Handlers>,
    next_id: AtomicU64,
}

/// Cheap to clone; share it with your threads.
#[derive(Clone)]
pub struct Host {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host").finish_non_exhaustive()
    }
}

impl Host {
    /// Wraps a backend. Plugins get their `Host` from [`crate::Plugin::load`]; this is for tests.
    #[must_use]
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self {
            inner: Arc::new(Inner {
                backend,
                handlers: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
            }),
        }
    }

    /// Writes to OpenRGB's log.
    pub fn log(&self, level: LogLevel, message: impl AsRef<str>) {
        self.inner.backend.log(level, message.as_ref());
    }

    /// Loads the plugin's settings; `T::default()` when nothing is stored yet.
    ///
    /// # Errors
    /// When the stored JSON does not deserialize into `T`.
    pub fn settings<T: DeserializeOwned + Default>(&self) -> Result<T, Error> {
        let json = self.inner.backend.settings();
        let value: serde_json::Value = serde_json::from_str(&json)?;
        if value.as_object().is_none_or(serde_json::Map::is_empty) {
            return Ok(T::default());
        }
        Ok(serde_json::from_value(value)?)
    }

    /// Stores and saves the plugin's settings.
    ///
    /// # Errors
    /// When `settings` does not serialize to a JSON object.
    pub fn save_settings<T: Serialize>(&self, settings: &T) -> Result<(), Error> {
        self.inner
            .backend
            .set_settings(&serde_json::to_string(settings)?);
        Ok(())
    }

    /// Adds a device to OpenRGB. `handler` hears about colour changes until the returned
    /// [`Device`] is dropped, which also removes the device from OpenRGB.
    ///
    /// # Errors
    /// When OpenRGB rejects the device.
    pub fn create_device(
        &self,
        spec: &DeviceSpec,
        handler: Arc<dyn DeviceHandler>,
    ) -> Result<Device, Error> {
        let rust_id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let json = serde_json::to_string(spec)?;
        let host_id = self
            .inner
            .backend
            .device_create(&json, rust_id)
            .ok_or_else(|| Error::DeviceCreate(spec.name.clone()))?;
        self.handlers()
            .insert(rust_id, (host_id, Arc::downgrade(&handler)));
        Ok(Device {
            host: self.clone(),
            host_id,
            rust_id,
            _handler: handler,
        })
    }

    /// Every device currently in OpenRGB. Empty if the list cannot be read.
    #[must_use]
    pub fn controllers(&self) -> Vec<Controller> {
        serde_json::from_str(&self.inner.backend.controllers()).unwrap_or_default()
    }

    /// Shows `colors` on any OpenRGB device (switching it to its direct mode). Fewer colours
    /// than LEDs repeat the last colour. Stale ids are ignored.
    pub fn paint_controller(&self, id: u64, colors: &[Color]) {
        let raw: Vec<u32> = colors.iter().map(|c| c.to_openrgb()).collect();
        self.inner.backend.controller_set_colors(id, &raw);
    }

    /// Pushes a change to the settings tab (any thread).
    pub fn update_ui(&self, update: &Update) {
        if let Ok(json) = serde_json::to_string(update) {
            self.inner.backend.ui_update(&json);
        }
    }

    /// Routes OpenRGB's "colours changed" callback to the device's handler. Used by the C ABI
    /// glue in `openrgb-plugin`; not meant for plugins.
    #[doc(hidden)]
    pub fn device_changed(&self, rust_id: u64) {
        let entry = self
            .handlers()
            .get(&rust_id)
            .map(|(host_id, h)| (*host_id, h.upgrade()));
        if let Some((host_id, Some(handler))) = entry {
            let colors: Vec<Color> = self
                .inner
                .backend
                .device_colors(host_id)
                .into_iter()
                .map(Color::from_openrgb)
                .collect();
            handler.on_colors(&colors);
        }
    }

    pub(crate) fn device_update(&self, host_id: u64, spec: &DeviceSpec) {
        if let Ok(json) = serde_json::to_string(spec) {
            self.inner.backend.device_update(host_id, &json);
        }
    }

    pub(crate) fn device_set_colors(&self, host_id: u64, colors: &[Color]) {
        let raw: Vec<u32> = colors.iter().map(|c| c.to_openrgb()).collect();
        self.inner.backend.device_set_colors(host_id, &raw);
    }

    pub(crate) fn device_colors(&self, host_id: u64) -> Vec<Color> {
        self.inner
            .backend
            .device_colors(host_id)
            .into_iter()
            .map(Color::from_openrgb)
            .collect()
    }

    pub(crate) fn device_drop(&self, host_id: u64, rust_id: u64) {
        self.handlers().remove(&rust_id);
        self.inner.backend.device_remove(host_id);
    }

    fn handlers(&self) -> std::sync::MutexGuard<'_, Handlers> {
        // A panicking handler must not take the device table down with it.
        self.inner
            .handlers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::ZoneSpec;

    struct Fixed;
    impl Backend for Fixed {
        fn log(&self, _: LogLevel, _: &str) {}
        fn settings(&self) -> String {
            "{}".into()
        }
        fn set_settings(&self, _: &str) {}
        fn device_create(&self, _: &str, rust_id: u64) -> Option<u64> {
            Some(rust_id + 10)
        }
        fn device_update(&self, _: u64, _: &str) {}
        fn device_remove(&self, _: u64) {}
        fn device_colors(&self, _: u64) -> Vec<u32> {
            vec![0x0000_00FF, 0x00FF_0000]
        }
        fn device_set_colors(&self, _: u64, _: &[u32]) {}
        fn ui_update(&self, _: &str) {}
    }

    #[derive(Default)]
    struct Seen(Mutex<Vec<Vec<Color>>>);
    impl DeviceHandler for Seen {
        fn on_colors(&self, colors: &[Color]) {
            self.0.lock().unwrap().push(colors.to_vec());
        }
    }

    #[test]
    fn device_changed_reaches_only_live_handlers() {
        let host = Host::new(Box::new(Fixed));
        let seen = Arc::new(Seen::default());
        let spec = DeviceSpec {
            zones: vec![ZoneSpec::linear("z", 2)],
            ..DeviceSpec::default()
        };
        let device = host.create_device(&spec, seen.clone()).unwrap();
        let rust_id = device.rust_id;

        host.device_changed(rust_id);
        assert_eq!(
            *seen.0.lock().unwrap(),
            vec![vec![Color::new(255, 0, 0), Color::new(0, 0, 255)]]
        );

        host.device_changed(rust_id + 999); // unknown id: ignored
        drop(device);
        host.device_changed(rust_id); // removed device: ignored
        assert_eq!(seen.0.lock().unwrap().len(), 1);
    }
}
