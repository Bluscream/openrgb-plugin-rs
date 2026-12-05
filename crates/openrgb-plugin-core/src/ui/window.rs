//! Top-level windows, file choosers, the tray menu and canvas images.

use super::{Form, MenuEntry};
use crate::Color;
use serde::Serialize;

/// A separate, non-blocking window holding a form. Its inputs report events like the tab's
/// (ids must not clash with the tab's); closing it reports `{"id": <window id>,
/// "event": "closed"}`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Window {
    /// Id, also used by [`crate::Host::close_window`]
    pub id: String,
    /// Title bar text
    pub title: String,
    /// Block input to the rest of OpenRGB while open
    pub modal: bool,
    /// Initial width in pixels (0 for automatic)
    pub width: u32,
    /// Initial height in pixels (0 for automatic)
    pub height: u32,
    /// Contents
    pub form: Form,
}

/// A modal file chooser, see [`crate::Host::pick_file`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct FileDialog {
    /// Title bar text
    pub title: String,
    /// Qt name filter, e.g. `"Images (*.png *.gif)"`
    pub filter: String,
    /// Starting directory (empty for the default)
    pub directory: String,
    /// Choose a file to save instead of an existing one
    pub save: bool,
}

/// The plugin's entry in OpenRGB's tray menu. Clicking an entry reports `{"id": <entry id>,
/// "event": "clicked"}` to [`crate::Plugin::on_ui_event`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct TrayMenu {
    /// Submenu title
    pub title: String,
    /// Entries
    pub entries: Vec<MenuEntry>,
}

/// An RGBA8 image for [`crate::Host::show_image`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels
    pub width: u32,
    /// Height in pixels
    pub height: u32,
    /// `width * height * 4` bytes, row by row
    pub rgba: Vec<u8>,
}

impl Image {
    /// An opaque image from one colour per pixel, row by row. Missing pixels are black.
    #[must_use]
    pub fn from_colors(width: u32, height: u32, colors: &[Color]) -> Self {
        let pixels = width as usize * height as usize;
        let mut rgba = Vec::with_capacity(pixels * 4);
        for i in 0..pixels {
            let c = colors.get(i).copied().unwrap_or(Color::BLACK);
            rgba.extend_from_slice(&[c.r, c.g, c.b, 255]);
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// Whether the buffer matches the size and the image is not empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.rgba.len() == self.width as usize * self.height as usize * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_from_colors_pad_with_black() {
        let img = Image::from_colors(2, 1, &[Color::new(1, 2, 3)]);
        assert!(img.is_valid());
        assert_eq!(img.rgba, vec![1, 2, 3, 255, 0, 0, 0, 255]);
        assert!(!Image::default().is_valid());
    }

    #[test]
    fn windows_serialize_their_form() {
        let json = serde_json::to_value(Window {
            id: "w".into(),
            title: "T".into(),
            ..Window::default()
        })
        .unwrap();
        assert_eq!(json["form"]["items"], serde_json::json!([]));
        assert_eq!(json["modal"], false);
    }
}
