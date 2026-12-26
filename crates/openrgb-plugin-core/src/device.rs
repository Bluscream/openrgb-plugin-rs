//! Virtual devices a plugin adds to OpenRGB.

use crate::color::Color;
use crate::host::Host;
use serde::Serialize;
use std::sync::Arc;

/// OpenRGB device category (shown as the device icon).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // the variant names are the documentation
pub enum DeviceType {
    Motherboard,
    Dram,
    Gpu,
    Cooler,
    Ledstrip,
    Keyboard,
    Mouse,
    Mousemat,
    Headset,
    HeadsetStand,
    Gamepad,
    Light,
    Speaker,
    #[default]
    Virtual,
    Storage,
    Case,
    Microphone,
    Accessory,
    Keypad,
    Laptop,
    Monitor,
}

/// How a zone's LEDs are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    /// One LED (or LEDs that always share a colour).
    #[default]
    Single,
    /// A strip.
    Linear,
    /// A 2D grid; see [`Matrix`].
    Matrix,
}

/// Grid layout of a matrix zone: `map[row * width + column]` is a zone LED index, or
/// `u32::MAX` for an empty cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Matrix {
    /// Rows
    pub height: u32,
    /// Columns
    pub width: u32,
    /// Row-major LED indices
    pub map: Vec<u32>,
}

/// One zone of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ZoneSpec {
    /// Zone name shown in OpenRGB.
    pub name: String,
    /// LED arrangement.
    pub kind: ZoneKind,
    /// Number of LEDs.
    pub leds: u32,
    /// Optional LED names; missing ones become `"<zone> LED <n>"`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub led_names: Vec<String>,
    /// Grid for [`ZoneKind::Matrix`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matrix: Option<Matrix>,
}

impl ZoneSpec {
    /// A zone with a single LED.
    #[must_use]
    pub fn single(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            led_names: vec![name.clone()],
            name,
            kind: ZoneKind::Single,
            leds: 1,
            matrix: None,
        }
    }

    /// A strip of `leds` LEDs.
    #[must_use]
    pub fn linear(name: impl Into<String>, leds: u32) -> Self {
        Self {
            name: name.into(),
            kind: ZoneKind::Linear,
            leds,
            led_names: Vec::new(),
            matrix: None,
        }
    }
}

/// Description of a virtual device. Every device gets a "Direct" mode with per-LED colours,
/// followed by the ones in [`modes`](Self::modes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct DeviceSpec {
    /// Device name
    pub name: String,
    /// Vendor
    pub vendor: String,
    /// Free-text description
    pub description: String,
    /// Version string
    pub version: String,
    /// Serial; should be stable so OpenRGB profiles find the device again.
    pub serial: String,
    /// Location string (e.g. an address or entity id)
    pub location: String,
    /// Category
    pub device_type: DeviceType,
    /// Zones; the device's LEDs are the zones' LEDs in order.
    pub zones: Vec<ZoneSpec>,
    /// Names of further modes, e.g. effects the device runs on its own. They have no colours or
    /// other parameters. Mode 0 is always "Direct", so `modes[0]` is mode 1.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
    /// The mode selected at first (0 is "Direct").
    pub active_mode: usize,
}

impl DeviceSpec {
    /// Total LED count over all zones.
    #[must_use]
    pub fn led_count(&self) -> usize {
        self.zones.iter().map(|z| z.leds as usize).sum()
    }
}

/// Receives colour changes made in OpenRGB (colour picker, profiles, effects, SDK clients).
///
/// Called from whatever thread changed the colours, possibly many times per second; keep it
/// cheap and hand slow work to your own thread.
pub trait DeviceHandler: Send + Sync + 'static {
    /// The device's LEDs now show `colors` (one per LED, zones in order).
    ///
    /// Only called while the device is in "Direct" mode.
    fn on_colors(&self, colors: &[Color]);

    /// A mode was chosen (0 is "Direct", then [`DeviceSpec::modes`] in order), possibly the one
    /// already active, and also after [`Device::set_mode`]. `colors` is what the LEDs hold.
    ///
    /// By default "Direct" shows `colors` and other modes are ignored.
    fn on_mode(&self, mode: usize, colors: &[Color]) {
        if mode == 0 {
            self.on_colors(colors);
        }
    }
}

/// A device registered in OpenRGB. Removed from OpenRGB when dropped.
pub struct Device {
    pub(crate) host: Host,
    pub(crate) host_id: u64,
    pub(crate) rust_id: u64,
    pub(crate) _handler: Arc<dyn DeviceHandler>,
}

impl Device {
    /// Replaces the description (name, zones, ...). Colours are reset by OpenRGB.
    pub fn update(&self, spec: &DeviceSpec) {
        self.host.device_update(self.host_id, spec);
    }

    /// Shows `colors` in OpenRGB without calling the handler (e.g. to mirror external state).
    pub fn set_colors(&self, colors: &[Color]) {
        self.host.device_set_colors(self.host_id, colors);
    }

    /// Selects a mode in OpenRGB (e.g. to mirror external state); out of range is ignored.
    /// If that changes the mode, [`DeviceHandler::on_mode`] is called, from another thread.
    pub fn set_mode(&self, mode: usize) {
        self.host.device_set_mode(self.host_id, mode);
    }

    /// The colours OpenRGB currently holds for this device.
    #[must_use]
    pub fn colors(&self) -> Vec<Color> {
        self.host.device_colors(self.host_id)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.host.device_drop(self.host_id, self.rust_id);
    }
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Device")
            .field("host_id", &self.host_id)
            .field("rust_id", &self.rust_id)
            .finish_non_exhaustive()
    }
}
