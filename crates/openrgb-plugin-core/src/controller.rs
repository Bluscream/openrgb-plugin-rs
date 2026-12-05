//! Devices known to OpenRGB, as [`crate::Host::controllers`] describes them.

use serde::Deserialize;

/// A device known to OpenRGB (hardware, other plugins' or this plugin's own).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct Controller {
    /// Handle for the `Host::*controller*` functions; only valid until OpenRGB's device list
    /// changes (see [`crate::Plugin::on_controllers_changed`]).
    pub id: u64,
    /// Name
    pub name: String,
    /// Vendor
    #[serde(default)]
    pub vendor: String,
    /// Description
    #[serde(default)]
    pub description: String,
    /// Version
    #[serde(default)]
    pub version: String,
    /// Location, e.g. `"HID: \\?\hid#..."` or `"I2C: /dev/i2c-1, address 0x58"`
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
    /// Hidden by the user in OpenRGB
    #[serde(default)]
    pub hidden: bool,
    /// Mode names, in OpenRGB's order
    #[serde(default)]
    pub modes: Vec<String>,
    /// Index of the active mode (-1 if unknown)
    #[serde(default)]
    pub active_mode: i32,
    /// Zones, in OpenRGB's order
    #[serde(default)]
    pub zones: Vec<ControllerZone>,
    /// LED names (`"Key: A"`, ...), one per LED
    #[serde(default)]
    pub led_names: Vec<String>,
}

impl Controller {
    /// Identity that survives OpenRGB restarts: name, location and serial.
    #[must_use]
    pub fn stable_key(&self) -> String {
        format!("{}|{}|{}", self.name, self.location, self.serial)
    }

    /// Whether the device has a mode called `name` (e.g. `"Direct"`).
    #[must_use]
    pub fn has_mode(&self, name: &str) -> bool {
        self.modes.iter().any(|m| m == name)
    }
}

/// OpenRGB's zone types (`ZONE_TYPE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)] // the variant names are the documentation
pub enum ZoneType {
    #[default]
    Single,
    Linear,
    Matrix,
    LinearLoop,
    MatrixLoopX,
    MatrixLoopY,
    Segmented,
}

impl ZoneType {
    /// Matrix and its looping variants.
    #[must_use]
    pub fn is_matrix(self) -> bool {
        matches!(self, Self::Matrix | Self::MatrixLoopX | Self::MatrixLoopY)
    }
}

/// A matrix map: `map[y * width + x]` is the LED index within the zone, or `0xFFFF_FFFF` for
/// no LED.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct MatrixMap {
    /// Columns
    pub width: u32,
    /// Rows
    pub height: u32,
    /// Row-major LED indices
    pub map: Vec<u32>,
}

impl MatrixMap {
    /// Marker for a matrix cell without an LED.
    pub const NO_LED: u32 = 0xFFFF_FFFF;
}

/// A zone of a [`Controller`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct ControllerZone {
    /// Name
    pub name: String,
    /// Type
    #[serde(rename = "type", default)]
    pub zone_type: ZoneType,
    /// Index of the zone's first LED in the device
    #[serde(default)]
    pub start: u32,
    /// Number of LEDs
    #[serde(default)]
    pub leds: u32,
    /// Matrix map, for matrix zones
    #[serde(default)]
    pub matrix: Option<MatrixMap>,
    /// Segments (parts of the zone with their own name and type)
    #[serde(default)]
    pub segments: Vec<ZoneSegment>,
}

/// A segment of a [`ControllerZone`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
pub struct ZoneSegment {
    /// Name
    pub name: String,
    /// Type
    #[serde(rename = "type", default)]
    pub zone_type: ZoneType,
    /// Index of the segment's first LED within its zone
    #[serde(default)]
    pub start: u32,
    /// Number of LEDs
    #[serde(default)]
    pub leds: u32,
    /// Matrix map, for matrix segments
    #[serde(default)]
    pub matrix: Option<MatrixMap>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi2_json_still_parses() {
        let c: Vec<Controller> = serde_json::from_str(
            r#"[{"id":7,"name":"Strip","vendor":"v","location":"l","serial":"s",
                 "type":"ledstrip","leds":3,"own":false}]"#,
        )
        .unwrap();
        assert_eq!(c[0].leds, 3);
        assert_eq!(c[0].zones, []);
        assert!(!c[0].has_mode("Direct"));
    }

    #[test]
    fn zones_segments_and_matrix_parse() {
        let c: Controller = serde_json::from_str(
            r#"{"id":1,"name":"Kbd","leds":4,"hidden":true,"modes":["Direct","Static"],
                "active_mode":1,"led_names":["Key: A","Key: B","Key: C","Logo"],
                "zones":[{"name":"Keys","type":"matrix","start":0,"leds":3,
                          "matrix":{"width":2,"height":2,"map":[0,1,2,4294967295]}},
                         {"name":"Logo","type":"segmented","start":3,"leds":1,
                          "segments":[{"name":"S","type":"linear","start":0,"leds":1}]}]}"#,
        )
        .unwrap();
        assert!(c.hidden);
        assert!(c.has_mode("Direct"));
        assert_eq!(c.active_mode, 1);
        let keys = &c.zones[0];
        assert!(keys.zone_type.is_matrix());
        let matrix = keys.matrix.as_ref().unwrap();
        assert_eq!(matrix.map[3], MatrixMap::NO_LED);
        assert_eq!(c.zones[1].zone_type, ZoneType::Segmented);
        assert_eq!(c.zones[1].segments[0].zone_type, ZoneType::Linear);
        assert_eq!(c.led_names[3], "Logo");
    }
}
