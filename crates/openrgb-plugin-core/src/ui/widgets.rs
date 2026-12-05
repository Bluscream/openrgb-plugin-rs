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
}

/// Image area. With `interactive`, mouse input reports `event == "mouse"`, `key` `"press"`,
/// `"move"` or `"release"` and `value` `{"x": .., "y": ..}` in image pixels.
#[derive(Debug, Clone, Default, Serialize)]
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
