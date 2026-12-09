//! Payloads of the newer [`super::Item`] kinds. All inputs among them report
//! `event == "changed"` with the new `value` whenever the user changes them.

use super::Item;
use serde::Serialize;

/// Container whose children can be replaced with [`super::Update::items`].
#[derive(Debug, Clone, Default, Serialize)]
// Independent layout switches of a serialized description, not a state machine.
#[allow(clippy::struct_excessive_bools)]
pub struct Panel {
    /// Id for updates (may be empty)
    pub id: String,
    /// Frame title; empty for no frame
    pub title: String,
    /// Lay children out left to right instead of top to bottom
    pub horizontal: bool,
    /// Label/field rows (ignored when `horizontal`)
    pub form: bool,
    /// Grow in the parent's direction
    pub stretch: bool,
    /// In a row of columns: take the full height even without `stretch`
    pub fill: bool,
    /// Row label when the panel sits in a form (label/field) layout
    pub label: String,
    /// Children
    pub items: Vec<Item>,
    /// Draw a plain frame around the children (no title; `title` gives a titled box instead)
    pub frame: bool,
    /// Grid-like rows, as in Qt Designer grid layouts: inputs, buttons and menus fill the
    /// width they get, and in a form layout items without a row label span both columns
    pub fill_fields: bool,
    /// Tooltip over the whole panel (e.g. the full text of an elided label inside it)
    pub tooltip: String,
    /// Fixed width in pixels (0: sized by its contents and the layout), e.g. a side column
    /// that must not shrink when the window does
    pub width: u32,
    /// Labels directly inside stay on one line and are cut with "…" to the width they get
    /// (plain text; put the full text in `tooltip`)
    pub elide: bool,
    /// Clicking the panel (outside its buttons and inputs) reports `event == "clicked"`; an
    /// [`super::Update::value`] of `true` / `false` marks it selected (list rows)
    pub clickable: bool,
    /// Initially selected (with `clickable`)
    pub selected: bool,
}

/// Children side by side with draggable handles between them (`QSplitter`). Dragging
/// reports `event == "resized"` with `value` = the pixel sizes of all children, once the
/// handle has rested for a moment (not on every pixel).
#[derive(Debug, Clone, Default, Serialize)]
pub struct Split {
    /// Id
    pub id: String,
    /// Children, left to right (top to bottom with `vertical`)
    pub items: Vec<Item>,
    /// Initial sizes in pixels, one per child (empty or 0: let Qt decide); children with
    /// `stretch` share the window growth
    pub sizes: Vec<u32>,
    /// Minimum sizes in pixels, one per child (missing or 0: the child's own minimum)
    pub min_sizes: Vec<u32>,
    /// Stack the children vertically
    pub vertical: bool,
    /// Grow in the parent's direction
    pub stretch: bool,
}

impl Split {
    /// A draggable divider between `first` and `second` (side by side, or stacked with
    /// `vertical`), growing with the parent. `saved` are the sizes last reported by
    /// [`super::Event::resized`] (kept in the plugin's settings, empty at first): when there
    /// is one non-zero size per pane they are restored, raised to `min_sizes`; otherwise Qt
    /// sizes the panes from their contents. A helper only: set the fields directly for
    /// anything else.
    #[must_use]
    pub fn panes(
        id: impl Into<String>,
        first: Item,
        second: Item,
        vertical: bool,
        saved: &[u32],
        min_sizes: [u32; 2],
    ) -> Self {
        Self {
            id: id.into(),
            items: vec![first, second],
            sizes: restored_sizes(saved, &min_sizes),
            min_sizes: min_sizes.to_vec(),
            vertical,
            stretch: true,
        }
    }
}

/// `saved` raised to `min_sizes` when it has one non-zero size per pane, else empty.
fn restored_sizes(saved: &[u32], min_sizes: &[u32]) -> Vec<u32> {
    if saved.len() == min_sizes.len() && saved.iter().all(|s| *s > 0) {
        saved
            .iter()
            .zip(min_sizes)
            .map(|(s, m)| (*s).max(*m))
            .collect()
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod split_tests {
    use super::*;

    fn label() -> Item {
        Item::Label {
            id: String::new(),
            text: String::new(),
        }
    }

    #[test]
    fn panes_restore_complete_saved_sizes_above_the_minimum() {
        let s = Split::panes("c", label(), label(), true, &[10, 900], [260, 360]);
        assert_eq!(s.sizes, [260, 900]);
        assert_eq!(s.min_sizes, [260, 360]);
        assert!(s.vertical && s.stretch);
        let none: [u32; 0] = [];
        assert_eq!(
            Split::panes("c", label(), label(), false, &[], [1, 1]).sizes,
            none
        );
        assert_eq!(
            Split::panes("c", label(), label(), false, &[5, 0], [1, 1]).sizes,
            none
        );
    }
}

/// Scrollable vertical container whose children can be replaced with
/// [`super::Update::items`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct Scroll {
    /// Id for updates (may be empty)
    pub id: String,
    /// Grow in the parent's direction
    pub stretch: bool,
    /// Children
    pub items: Vec<Item>,
}

/// Integer slider; the tooltip shows the value while dragging.
#[derive(Debug, Clone, Serialize)]
pub struct Slider {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Initial value
    pub value: i64,
    /// Minimum
    pub min: i64,
    /// Maximum
    pub max: i64,
    /// Step of the arrow keys
    pub step: i64,
    /// Vertical instead of horizontal
    pub vertical: bool,
    /// Tooltip
    pub tooltip: String,
}

impl Default for Slider {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            value: 0,
            min: 0,
            max: 100,
            step: 1,
            vertical: false,
            tooltip: String::new(),
        }
    }
}

/// Floating-point spin box.
#[derive(Debug, Clone, Serialize)]
pub struct Float {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Initial value
    pub value: f64,
    /// Minimum
    pub min: f64,
    /// Maximum
    pub max: f64,
    /// Step
    pub step: f64,
    /// Decimals shown
    pub decimals: u32,
    /// Unit suffix
    pub suffix: String,
    /// Tooltip
    pub tooltip: String,
}

impl Default for Float {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            value: 0.0,
            min: 0.0,
            max: 99.99,
            step: 0.01,
            decimals: 2,
            suffix: String::new(),
            tooltip: String::new(),
        }
    }
}

/// Drop-down list; the value is the selected index.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Combo {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Entries
    pub options: Vec<String>,
    /// Selected index
    pub value: i64,
    /// Tooltip
    pub tooltip: String,
}

/// Colour button; the value is `"#rrggbb"`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ColorPick {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Colour as `"#rrggbb"`
    pub value: String,
    /// Tooltip
    pub tooltip: String,
}

/// A row of colour buttons; with `min < max` a spin box edits how many there are.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ColorList {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Colours as `"#rrggbb"`
    pub value: Vec<String>,
    /// Fewest colours
    pub min: u32,
    /// Most colours
    pub max: u32,
    /// Tooltip
    pub tooltip: String,
}

/// A highlighting rule of a [`TextArea`]: every match of `pattern` (a Qt regular expression)
/// is drawn in `color`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Highlight {
    /// Regular expression
    pub pattern: String,
    /// Colour as `"#rrggbb"`
    pub color: String,
    /// Bold
    pub bold: bool,
}

/// Multi-line text input.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TextArea {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Text
    pub value: String,
    /// Placeholder
    pub placeholder: String,
    /// Fixed-width font, no wrapping, tab stops of four spaces
    pub monospace: bool,
    /// Not editable
    pub read_only: bool,
    /// Grow vertically
    pub stretch: bool,
    /// Syntax highlighting rules, applied in order
    pub highlight: Vec<Highlight>,
}

/// One page of [`Tabs`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct Page {
    /// Identifies the page in events and updates
    pub key: String,
    /// Tab text
    pub title: String,
    /// Widgets drawn inside the tab itself, right of the title (e.g. close buttons)
    pub header: Vec<Item>,
    /// Page contents
    pub items: Vec<Item>,
    /// Not selectable (e.g. a placeholder page)
    pub disabled: bool,
}

/// Tab widget. Switching tabs reports `event == "current"` with the page `key`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Tabs {
    /// Id
    pub id: String,
    /// Pages
    pub pages: Vec<Page>,
    /// Key of the page to show
    pub current: String,
    /// Grow vertically
    pub stretch: bool,
    /// Where the tabs sit: `"north"` (default, empty), `"south"`, `"west"` or `"east"`
    pub position: String,
    /// Minimum width of the page headers in pixels (0: their natural width). With `"west"`
    /// tabs and empty titles the headers read as a list of equally wide rows.
    pub header_width: u32,
    /// Hide the tab bar: pages are switched only through [`super::Update`] `current` (e.g.
    /// from a separate list in another column)
    pub hide_bar: bool,
}

/// A menu entry; entries with children are submenus, entries with an empty label separators.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MenuEntry {
    /// Reported as the event `key` when clicked
    pub id: String,
    /// Text
    pub label: String,
    /// Submenu entries
    pub entries: Vec<MenuEntry>,
}

/// Button with a drop-down menu; clicking an entry reports `event == "clicked"` with the entry
/// id as `key`. `searchable` puts a filter field on top that lists matching leaf entries.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Menu {
    /// Id
    pub id: String,
    /// Button text
    pub label: String,
    /// Entries
    pub entries: Vec<MenuEntry>,
    /// Filter field
    pub searchable: bool,
    /// Tooltip
    pub tooltip: String,
    /// Take the spare width of a row
    pub stretch: bool,
}

/// Image area. With `interactive`, mouse input reports `event == "mouse"`, `key` `"press"`,
/// `"move"` or `"release"` and `value` `{"x": .., "y": ..}` in image pixels.
#[derive(Debug, Clone, Default, Serialize)]
// Independent switches of a serialized description, not a state machine.
#[allow(clippy::struct_excessive_bools)]
pub struct Canvas {
    /// Id
    pub id: String,
    /// Minimum width in pixels
    pub width: u32,
    /// Minimum height in pixels
    pub height: u32,
    /// Grow in the parent's direction
    pub stretch: bool,
    /// Scale the image to the area, keeping its aspect ratio (else draw it 1:1)
    pub scale: bool,
    /// Report mouse input
    pub interactive: bool,
    /// Tooltip
    pub tooltip: String,
    /// With `scale`: stretch the image over the whole area, ignoring its aspect ratio (like a
    /// `QLabel` with scaled contents)
    pub fill: bool,
}

/// A row of a [`ListView`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ListRow {
    /// Reported as the value when selected
    pub key: String,
    /// Text
    pub text: String,
}

/// Single-selection list; selecting reports `event == "changed"` with the row key as value.
#[derive(Debug, Clone, Default, Serialize)]
pub struct ListView {
    /// Id
    pub id: String,
    /// Rows
    pub rows: Vec<ListRow>,
    /// Key of the selected row (empty for none)
    pub value: String,
    /// Grow vertically
    pub stretch: bool,
}

/// Checkable tool button.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Toggle {
    /// Id
    pub id: String,
    /// Text
    pub label: String,
    /// Checked
    pub value: bool,
    /// Tooltip
    pub tooltip: String,
    /// Name of a [`FontFile`] to draw the text with (icon fonts); empty for the default font
    pub font: String,
    /// Take the spare width of a row
    pub stretch: bool,
}

/// Compact tool button; clicking reports `event == "clicked"`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Tool {
    /// Id
    pub id: String,
    /// Text (often a single symbol)
    pub label: String,
    /// Tooltip
    pub tooltip: String,
    /// Name of a [`FontFile`] to draw the text with (icon fonts); empty for the default font
    pub font: String,
}

/// An application font (e.g. an icon font) for items that name it in their `font` field.
/// Registered once per process when the first form or window holding it is built; later
/// forms may name it without carrying the data again. Renders nothing.
#[derive(Debug, Clone, Default)]
pub struct FontFile {
    /// Name items refer to
    pub name: String,
    /// Point size items drawn with this font use (0: the default size)
    pub size: u32,
    /// The TrueType / OpenType file
    pub data: Vec<u8>,
}

impl Serialize for FontFile {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("FontFile", 3)?;
        s.serialize_field("name", &self.name)?;
        s.serialize_field("size", &self.size)?;
        s.serialize_field("data", &base64(&self.data))?;
        s.end()
    }
}

/// Standard base64 with padding (the shim decodes it with `QByteArray::fromBase64`).
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Range between `min` and `max`; the value is `[low, high]`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Range {
    /// Id
    pub id: String,
    /// Field label
    pub label: String,
    /// Minimum
    pub min: i64,
    /// Maximum
    pub max: i64,
    /// Lower handle
    pub low: i64,
    /// Upper handle
    pub high: i64,
    /// Tooltip
    pub tooltip: String,
}
