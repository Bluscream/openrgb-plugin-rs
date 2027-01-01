//! The plugin's handle to OpenRGB: logging, settings, devices and the settings tab.

use crate::color::Color;
use crate::controller::Controller;
use crate::device::{Device, DeviceHandler, DeviceSpec};
use crate::notification::{Gate, Notification, NotifyError, Verdict};
use crate::ui::{FileDialog, Image, Update, Window};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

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
    /// The active mode (0 is "Direct").
    fn device_mode(&self, _device: u64) -> usize {
        0
    }
    /// Selects a mode, notifying the plugin like a choice made in OpenRGB.
    fn device_set_mode(&self, _device: u64, _mode: usize) {}
    /// Partial update of the settings tab.
    fn ui_update(&self, json: &str);
    /// Every device in OpenRGB as a JSON array (see [`Controller`]).
    fn controllers(&self) -> String {
        "[]".to_owned()
    }
    /// Puts a device in its direct mode and shows `colors` (one per LED).
    fn controller_set_colors(&self, _id: u64, _colors: &[u32]) {}
    /// Sets LEDs `start..start + colors.len()` without sending them to the device.
    fn controller_set_leds(&self, _id: u64, _start: u32, _colors: &[u32]) {}
    /// Sends the device's colours to the hardware.
    fn controller_update(&self, _id: u64) {}
    /// Activates the first mode called `name`; `false` when there is none.
    fn controller_set_mode(&self, _id: u64, _name: &str) -> bool {
        false
    }
    /// The device's current colours.
    fn controller_colors(&self, _id: u64) -> Vec<u32> {
        Vec::new()
    }
    /// OpenRGB's configuration directory (empty if unknown).
    fn config_dir(&self) -> String {
        String::new()
    }
    /// Any key of OpenRGB's settings as JSON (`{}` when unset).
    fn settings_key(&self, _key: &str) -> String {
        "{}".to_owned()
    }
    /// Names of OpenRGB's profiles as a JSON array.
    fn profile_list(&self) -> String {
        "[]".to_owned()
    }
    /// Saves a profile containing this plugin's data; `false` on failure.
    fn save_profile(&self, _name: &str, _plugin_json: &str) -> bool {
        false
    }
    /// Shows an RGBA8 image in a canvas item.
    fn ui_image(&self, _id: &str, _width: u32, _height: u32, _rgba: &[u8]) {}
    /// Opens a window (JSON, see [`crate::ui::Window`]).
    fn window_open(&self, _json: &str) {}
    /// Closes a window.
    fn window_close(&self, _id: &str) {}
    /// Opens a URL or local path with the desktop's default handler.
    fn open_url(&self, _url: &str) {}
    /// Puts text on the clipboard.
    fn clipboard_set(&self, _text: &str) {}
    /// Runs a modal file chooser (JSON, see [`crate::ui::FileDialog`]); `None` when cancelled.
    fn file_dialog(&self, _json: &str) -> Option<String> {
        None
    }
    /// Queues a desktop notification (JSON, see [`Notification`]) without blocking; `false`
    /// when there is no graphical interface.
    fn notify(&self, _json: &str) -> bool {
        false
    }
    /// The schema of a device's own settings as JSON (`null` when there is none).
    fn controller_configuration_schema(&self, _id: u64) -> String {
        "null".to_owned()
    }
    /// Reads a plugin library's metadata without loading it.
    ///
    /// # Errors
    /// Why OpenRGB would refuse it.
    fn check_plugin_file(&self, _path: &str) -> Result<(), String> {
        Err("cannot be checked".to_owned())
    }
    /// Settings keys of the loaded Rust plugins as a JSON array.
    fn plugins(&self) -> String {
        "[]".to_owned()
    }
    /// Queues a message for another plugin; `false` when it is not loaded.
    fn send_message(&self, _to: &str, _topic: &str, _json: &str) -> bool {
        false
    }
}

type Handlers = HashMap<u64, (u64, Weak<dyn DeviceHandler>)>;

struct Inner {
    backend: Box<dyn Backend>,
    // rust_id -> (host_id, handler). Weak: the Device owns the handler.
    handlers: Mutex<Handlers>,
    next_id: AtomicU64,
    notifications: Mutex<Gate>,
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
                notifications: Mutex::new(Gate::new(String::new())),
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

    /// Sets LEDs `start..start + colors.len()` of any OpenRGB device (device-wide indices)
    /// without changing its mode or writing to the hardware; follow with
    /// [`Host::update_controller`]. Stale ids are ignored.
    pub fn set_controller_leds(&self, id: u64, start: u32, colors: &[Color]) {
        let raw: Vec<u32> = colors.iter().map(|c| c.to_openrgb()).collect();
        self.inner.backend.controller_set_leds(id, start, &raw);
    }

    /// Sends a device's current colours to the hardware (`UpdateLEDs`).
    pub fn update_controller(&self, id: u64) {
        self.inner.backend.controller_update(id);
    }

    /// Activates the first mode called `name` (e.g. `"Direct"`); `false` when there is none.
    #[must_use]
    pub fn set_controller_mode(&self, id: u64, name: &str) -> bool {
        self.inner.backend.controller_set_mode(id, name)
    }

    /// A device's current colours, one per LED (empty for stale ids).
    #[must_use]
    pub fn controller_colors(&self, id: u64) -> Vec<Color> {
        self.inner
            .backend
            .controller_colors(id)
            .into_iter()
            .map(Color::from_openrgb)
            .collect()
    }

    /// What a device's driver says about the settings only this device has (OpenRGB's "Edit
    /// Device" dialog is built from it). Read-only, computed by the driver on each call;
    /// `Value::Null` for devices without any and for stale ids.
    #[must_use]
    pub fn controller_configuration_schema(&self, id: u64) -> serde_json::Value {
        serde_json::from_str(&self.inner.backend.controller_configuration_schema(id))
            .unwrap_or_default()
    }

    /// OpenRGB's configuration directory, e.g. `%APPDATA%\OpenRGB`.
    #[must_use]
    pub fn config_dir(&self) -> Option<PathBuf> {
        let dir = self.inner.backend.config_dir();
        (!dir.is_empty()).then(|| PathBuf::from(dir))
    }

    /// Reads any key of OpenRGB's settings (e.g. `"UserInterface"`); `Value::Null` if unset.
    #[must_use]
    pub fn settings_key(&self, key: &str) -> serde_json::Value {
        serde_json::from_str(&self.inner.backend.settings_key(key)).unwrap_or_default()
    }

    /// Names of OpenRGB's saved profiles.
    #[must_use]
    pub fn profiles(&self) -> Vec<String> {
        serde_json::from_str(&self.inner.backend.profile_list()).unwrap_or_default()
    }

    /// Saves an OpenRGB profile whose data for this plugin is `plugin_data`; `false` on failure.
    #[must_use]
    pub fn save_profile(&self, name: &str, plugin_data: &serde_json::Value) -> bool {
        self.inner
            .backend
            .save_profile(name, &plugin_data.to_string())
    }

    /// Shows an image in a [`crate::ui::Item::Canvas`] (any thread).
    pub fn show_image(&self, canvas_id: &str, image: &Image) {
        if image.is_valid() {
            self.inner
                .backend
                .ui_image(canvas_id, image.width, image.height, &image.rgba);
        }
    }

    /// Opens a window; reopening an open id replaces its contents.
    pub fn open_window(&self, window: &Window) {
        if let Ok(json) = serde_json::to_string(window) {
            self.inner.backend.window_open(&json);
        }
    }

    /// Closes a window (reports its "closed" event).
    pub fn close_window(&self, id: &str) {
        self.inner.backend.window_close(id);
    }

    /// Opens a URL, or a local file or folder, with the desktop's default handler.
    pub fn open_url(&self, url: &str) {
        self.inner.backend.open_url(url);
    }

    /// Puts text on the clipboard.
    pub fn set_clipboard(&self, text: &str) {
        self.inner.backend.clipboard_set(text);
    }

    /// Runs a modal file chooser; `None` when cancelled. Blocks until the user decides, so call
    /// it from [`crate::Plugin::on_ui_event`] (the GUI thread) or a thread that may wait.
    #[must_use]
    pub fn pick_file(&self, dialog: &FileDialog) -> Option<PathBuf> {
        let json = serde_json::to_string(dialog).ok()?;
        self.inner.backend.file_dialog(&json).map(PathBuf::from)
    }

    /// Shows a desktop notification (Windows toast, Linux desktop notification) through the
    /// tray icon OpenRGB already has. Any thread; returns at once.
    ///
    /// `Ok` means it was handed to the GUI thread, not that the user saw it: if OpenRGB has no
    /// visible tray icon, that is written to OpenRGB's log, and the desktop may hide it ("do
    /// not disturb").
    ///
    /// At most three are sent at once, then one every 20 seconds; more are dropped, with one
    /// log line per series. Clicking a notification is not reported to the plugin.
    ///
    /// ```
    /// # fn example(host: &openrgb_plugin_core::Host) {
    /// use openrgb_plugin_core::{LogLevel, Notification};
    ///
    /// let message = Notification::warning("My plugin", "The bridge is not reachable.");
    /// if let Err(why) = host.notify(&message) {
    ///     host.log(LogLevel::Info, format!("[My plugin] Not notified: {why}"));
    /// }
    /// # }
    /// ```
    ///
    /// # Errors
    /// When it was not sent, see [`NotifyError`]. Often there is nothing to do about it:
    /// `let _ = host.notify(…);`.
    pub fn notify(&self, notification: &Notification) -> Result<(), NotifyError> {
        let clean = notification.cleaned().ok_or(NotifyError::Empty)?;
        let json = serde_json::to_string(&clean).map_err(|_| NotifyError::Unavailable)?;
        let (verdict, plugin) = {
            // Held during the call, so that close_notifications() waits for one in progress.
            let mut gate = self.notifications();
            let verdict = gate.check(Instant::now()).ok_or(NotifyError::Unloading)?;
            if verdict == Verdict::Send && !self.inner.backend.notify(&json) {
                return Err(NotifyError::Unavailable);
            }
            (verdict, gate.plugin.clone())
        };
        match verdict {
            Verdict::Send => Ok(()),
            Verdict::Drop { first } => {
                if first {
                    let what = if clean.title.is_empty() {
                        &clean.text
                    } else {
                        &clean.title
                    };
                    self.log(
                        LogLevel::Warning,
                        format!("[{plugin}] Too many notifications, dropped \"{what}\""),
                    );
                }
                Err(NotifyError::TooMany)
            }
        }
    }

    /// Whether the library at `path` is an OpenRGB plugin that fits this OpenRGB (plugin
    /// interface, API version, Qt version, processor). Reads the file without loading it.
    ///
    /// # Errors
    /// Why it does not fit, as a phrase for the user.
    pub fn check_plugin_file(&self, path: &std::path::Path) -> Result<(), String> {
        let path = path.to_str().ok_or("its path is not valid Unicode")?;
        self.inner.backend.check_plugin_file(path)
    }

    /// Settings keys ([`crate::PluginInfo::settings_key`]) of the Rust plugins that are loaded
    /// and enabled now, this one included. Plugins built with an SDK older than 0.5 are missing.
    ///
    /// Empty during [`crate::Plugin::load`]; [`crate::Plugin::on_plugins_changed`] follows.
    #[must_use]
    pub fn plugins(&self) -> Vec<String> {
        serde_json::from_str(&self.inner.backend.plugins()).unwrap_or_default()
    }

    /// Sends `data` to another Rust plugin, whose [`crate::Plugin::on_message`] gets it on the
    /// GUI thread. Any thread; returns at once, `false` when that plugin is not loaded.
    ///
    /// `true` does not mean that the other plugin knows the topic. If that matters, have it
    /// answer with a message of its own.
    #[must_use]
    pub fn send_message(&self, to: &str, topic: &str, data: &serde_json::Value) -> bool {
        self.inner
            .backend
            .send_message(to, topic, &data.to_string())
    }

    /// Allows notifications (again), with a fresh limit; `plugin` names it in the log. Used by the C ABI glue when the plugin
    /// is loaded; not meant for plugins.
    #[doc(hidden)]
    pub fn open_notifications(&self, plugin: &str) {
        *self.notifications() = Gate::new(plugin.to_owned());
    }

    /// Resets the limit, for the SDK's own tests.
    #[doc(hidden)]
    pub fn refill_notifications(&self) {
        self.notifications().refill();
    }

    /// Refuses notifications from now on. When it returns, no call into OpenRGB is in progress.
    #[doc(hidden)]
    pub fn close_notifications(&self) {
        self.notifications().close();
    }

    fn notifications(&self) -> MutexGuard<'_, Gate> {
        self.inner
            .notifications
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Pushes a change to the settings tab or an open window (any thread).
    pub fn update_ui(&self, update: &Update) {
        if let Ok(json) = serde_json::to_string(update) {
            self.inner.backend.ui_update(&json);
        }
    }

    /// Routes OpenRGB's "colours changed" callback to the device's handler. Used by the C ABI
    /// glue in `openrgb-plugin`; not meant for plugins.
    #[doc(hidden)]
    pub fn device_changed(&self, rust_id: u64) {
        if let Some((host_id, handler)) = self.live_handler(rust_id)
            && self.inner.backend.device_mode(host_id) == 0
        {
            handler.on_colors(&self.device_colors(host_id));
        }
    }

    /// Routes OpenRGB's "mode changed" callback, as [`Host::device_changed`] does for colours.
    #[doc(hidden)]
    pub fn device_mode_changed(&self, rust_id: u64) {
        if let Some((host_id, handler)) = self.live_handler(rust_id) {
            let mode = self.inner.backend.device_mode(host_id);
            handler.on_mode(mode, &self.device_colors(host_id));
        }
    }

    fn live_handler(&self, rust_id: u64) -> Option<(u64, Arc<dyn DeviceHandler>)> {
        let handlers = self.handlers();
        let (host_id, handler) = handlers.get(&rust_id)?;
        Some((*host_id, handler.upgrade()?))
    }

    pub(crate) fn device_set_mode(&self, host_id: u64, mode: usize) {
        self.inner.backend.device_set_mode(host_id, mode);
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

    #[derive(Default)]
    struct Fixed {
        mode: std::sync::atomic::AtomicUsize,
    }
    impl Backend for Fixed {
        fn device_mode(&self, _: u64) -> usize {
            self.mode.load(Ordering::Relaxed)
        }
        fn device_set_mode(&self, _: u64, mode: usize) {
            self.mode.store(mode, Ordering::Relaxed);
        }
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
        let host = Host::new(Box::new(Fixed::default()));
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

    #[test]
    fn colours_only_arrive_in_direct_mode() {
        #[derive(Default)]
        struct Modes(Seen, Mutex<Vec<usize>>);
        impl DeviceHandler for Modes {
            fn on_colors(&self, colors: &[Color]) {
                self.0.on_colors(colors);
            }
            fn on_mode(&self, mode: usize, _: &[Color]) {
                self.1.lock().unwrap().push(mode);
            }
        }
        let host = Host::new(Box::new(Fixed::default()));
        let modes = Arc::new(Modes::default());
        let plain = Arc::new(Seen::default());
        let spec = DeviceSpec {
            modes: vec!["Rainbow".into()],
            ..DeviceSpec::default()
        };
        let device = host.create_device(&spec, modes.clone()).unwrap();
        let other = host.create_device(&spec, plain.clone()).unwrap();

        device.set_mode(1);
        for id in [device.rust_id, other.rust_id] {
            host.device_mode_changed(id);
            host.device_changed(id);
        }
        assert_eq!(*modes.1.lock().unwrap(), [1]);
        assert!(modes.0.0.lock().unwrap().is_empty(), "not in Direct");
        assert!(plain.0.lock().unwrap().is_empty());

        device.set_mode(0);
        for id in [device.rust_id, other.rust_id] {
            host.device_mode_changed(id);
        }
        assert_eq!(*modes.1.lock().unwrap(), [1, 0]);
        assert_eq!(
            plain.0.lock().unwrap().len(),
            1,
            "default: show the colours"
        );
    }
}
