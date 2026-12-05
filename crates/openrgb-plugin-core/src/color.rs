//! LED colours.

/// An 8-bit RGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Color {
    /// Red
    pub r: u8,
    /// Green
    pub g: u8,
    /// Blue
    pub b: u8,
}

impl Color {
    /// Black (all channels off).
    pub const BLACK: Self = Self::new(0, 0, 0);

    /// A colour from its channels.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Converts OpenRGB's packed `RGBColor` (`0x00BBGGRR`).
    #[must_use]
    pub const fn from_openrgb(raw: u32) -> Self {
        let [r, g, b, _] = raw.to_le_bytes();
        Self { r, g, b }
    }

    /// Packs into OpenRGB's `RGBColor` (`0x00BBGGRR`).
    #[must_use]
    pub const fn to_openrgb(self) -> u32 {
        u32::from_le_bytes([self.r, self.g, self.b, 0])
    }

    /// The brightest channel.
    #[must_use]
    pub fn max_channel(self) -> u8 {
        self.r.max(self.g).max(self.b)
    }

    /// True when every channel is zero.
    #[must_use]
    pub const fn is_black(self) -> bool {
        self.r == 0 && self.g == 0 && self.b == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openrgb_packing_round_trips() {
        let c = Color::new(0x12, 0x34, 0x56);
        assert_eq!(c.to_openrgb(), 0x0056_3412);
        assert_eq!(Color::from_openrgb(0x0056_3412), c);
        assert_eq!(
            Color::from_openrgb(0xFF56_3412),
            c,
            "the unused top byte is ignored"
        );
    }

    #[test]
    fn helpers() {
        assert!(Color::BLACK.is_black());
        assert_eq!(Color::new(3, 200, 7).max_channel(), 200);
    }
}
