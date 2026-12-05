//! Declarative settings tab. The plugin describes a [`Form`]; the C++ shim renders it with
//! Qt widgets and reports user input as [`Event`]s. Change it later with [`Update`]s.
//!
//! The first item kinds (`Group` .. `Table`) are struct variants; the later ones wrap a struct
//! with `Default`, so `Item::Slider(Slider { id: "x".into(), max: 10, ..Slider::default() })`
//! only names what differs.

mod update;
mod widgets;
mod window;

pub use update::{Event, Update};
pub use widgets::{
    Canvas, ColorList, ColorPick, Combo, Float, Highlight, ListRow, ListView, Menu, MenuEntry,
    Page, Panel, Range, Scroll, Slider, Tabs, TextArea, Toggle, Tool,
};
pub use window::{FileDialog, Image, TrayMenu, Window};

use serde::Serialize;

/// The whole tab: items stacked vertically.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Form {
    /// Top-level items.
    pub items: Vec<Item>,
}

/// One element of the tab. Items with an `id` can be updated and appear in [`Event::values`].
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Item {
    /// Titled box. `form: true` lays children out as label/field rows.
    Group {
        /// Box title
        title: String,
        /// Label/field rows instead of a plain stack
        form: bool,
        /// Grow vertically
        stretch: bool,
        /// Children
        items: Vec<Item>,
    },
    /// Children side by side, left to right. Children with `stretch: true` share the spare
    /// width; the others keep their natural width and sit at the top. Typical use: settings on
    /// the left, a table on the right.
    Columns {
        /// Grow vertically
        stretch: bool,
        /// Children
        items: Vec<Item>,
    },
    /// Children stacked vertically without a frame, e.g. two tables in one column of
    /// [`Item::Columns`].
    Stack {
        /// Grow (vertically in a stack, horizontally in columns)
        stretch: bool,
        /// Children
        items: Vec<Item>,
    },
    /// Read-only text.
    Label {
        /// Id for updates (may be empty)
        id: String,
        /// Text
        text: String,
    },
    /// Single-line text input.
    Text {
        /// Id
        id: String,
        /// Field label
        label: String,
        /// Initial value
        value: String,
        /// Placeholder
        placeholder: String,
        /// Tooltip
        tooltip: String,
    },
    /// Masked text input.
    Password {
        /// Id
        id: String,
        /// Field label
        label: String,
        /// Initial value
        value: String,
        /// Placeholder
        placeholder: String,
        /// Tooltip
        tooltip: String,
    },
    /// Integer spin box.
    Int {
        /// Id
        id: String,
        /// Field label
        label: String,
        /// Initial value
        value: i64,
        /// Minimum
        min: i64,
        /// Maximum
        max: i64,
        /// Step
        step: i64,
        /// Unit suffix, e.g. " ms"
        suffix: String,
        /// Tooltip
        tooltip: String,
    },
    /// Checkbox.
    Check {
        /// Id
        id: String,
        /// Text next to the box
        label: String,
        /// Initial state
        value: bool,
        /// Tooltip
        tooltip: String,
    },
    /// Push button; clicking sends [`Event`] with `event == "clicked"`.
    Button {
        /// Id
        id: String,
        /// Caption
        label: String,
    },
    /// Table; rows with `checked` get a checkbox in the first column, toggling sends
    /// [`Event`] with `event == "toggled"`, `key` and `checked`.
    Table {
        /// Id
        id: String,
        /// Column headers (the checkbox column included)
        columns: Vec<String>,
        /// Rows
        rows: Vec<Row>,
        /// Grow vertically
        stretch: bool,
    },
    /// Container whose children can be replaced with [`Update::items`].
    Panel(Panel),
    /// Scrollable container whose children can be replaced with [`Update::items`].
    Scroll(Scroll),
    /// Integer slider with a value tooltip.
    Slider(Slider),
    /// Floating-point spin box.
    Float(Float),
    /// Drop-down list; the value is the selected index.
    Combo(Combo),
    /// Colour button opening a colour chooser; the value is `"#rrggbb"`.
    Color(ColorPick),
    /// A row of colour buttons with an editable count; the value is a list of `"#rrggbb"`.
    Colors(ColorList),
    /// Multi-line text, optionally monospaced with regex highlighting (code editors).
    TextArea(TextArea),
    /// Tab widget; pages can carry header widgets drawn in their tab.
    Tabs(Tabs),
    /// Button with a drop-down menu (optionally searchable).
    Menu(Menu),
    /// Image area filled with [`crate::Host::show_image`]; optionally reports mouse input.
    Canvas(Canvas),
    /// Single-selection list.
    List(ListView),
    /// Checkable tool button.
    Toggle(Toggle),
    /// Compact tool button (icon-like text) with a tooltip; clicking reports `"clicked"`.
    Tool(Tool),
    /// Two-handle range (shown as two linked sliders).
    Range(Range),
}

/// A table row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// Identifies the row in toggle events.
    pub key: String,
    /// Checkbox state, or `None` for no checkbox.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    /// Remaining cells.
    pub cells: Vec<String>,
    /// Tooltip of the checkbox.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_serialize_with_kind_tag() {
        let json = serde_json::to_value(Item::Button {
            id: "save".into(),
            label: "Save".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind": "button", "id": "save", "label": "Save"})
        );
    }

    #[test]
    fn layout_items_nest() {
        let json = serde_json::to_value(Item::Columns {
            stretch: true,
            items: vec![Item::Stack {
                stretch: false,
                items: vec![],
            }],
        })
        .unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind": "columns", "stretch": true,
                               "items": [{"kind": "stack", "stretch": false, "items": []}]})
        );
    }

    #[test]
    fn struct_variants_flatten_into_the_tag() {
        let json = serde_json::to_value(Item::Slider(Slider {
            id: "speed".into(),
            min: 1,
            max: 20,
            value: 5,
            ..Slider::default()
        }))
        .unwrap();
        assert_eq!(json["kind"], "slider");
        assert_eq!(json["id"], "speed");
        assert_eq!(json["max"], 20);
        assert_eq!(json["step"], 1);
        assert_eq!(json["vertical"], false);
    }

    #[test]
    fn rows_omit_missing_checkbox() {
        let row = Row {
            key: "k".into(),
            checked: None,
            cells: vec!["a".into()],
            tooltip: String::new(),
        };
        assert_eq!(
            serde_json::to_value(row).unwrap(),
            serde_json::json!({"key": "k", "cells": ["a"]})
        );
    }
}
