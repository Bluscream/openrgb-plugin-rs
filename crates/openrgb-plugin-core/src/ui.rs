//! Declarative settings tab. The plugin describes a [`Form`]; the C++ shim renders it with
//! Qt widgets and reports user input as [`Event`]s. Change it later with [`Update`]s.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

/// Change to one item, addressed by id.
#[derive(Debug, Clone, Serialize)]
pub struct Update {
    /// Item id
    pub id: String,
    /// New label text
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// New input value (string, integer or bool, matching the item)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// New table rows
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Row>>,
    /// Enable or disable the item
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl Update {
    /// Sets a label's text.
    #[must_use]
    pub fn text(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: Some(text.into()),
            value: None,
            rows: None,
            enabled: None,
        }
    }

    /// Replaces a table's rows.
    #[must_use]
    pub fn rows(id: impl Into<String>, rows: Vec<Row>) -> Self {
        Self {
            id: id.into(),
            text: None,
            value: None,
            rows: Some(rows),
            enabled: None,
        }
    }
}

/// User input from the tab.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Event {
    /// Id of the item the user used.
    pub id: String,
    /// "clicked" or "toggled".
    pub event: String,
    /// Row key for "toggled".
    #[serde(default)]
    pub key: Option<String>,
    /// New checkbox state for "toggled".
    #[serde(default)]
    pub checked: Option<bool>,
    /// Current value of every input, by id.
    #[serde(default)]
    pub values: Map<String, Value>,
}

impl Event {
    /// A text/password input's current value.
    #[must_use]
    pub fn text(&self, id: &str) -> Option<&str> {
        self.values.get(id).and_then(Value::as_str)
    }

    /// An int input's current value.
    #[must_use]
    pub fn int(&self, id: &str) -> Option<i64> {
        self.values.get(id).and_then(Value::as_i64)
    }

    /// A checkbox's current value.
    #[must_use]
    pub fn check(&self, id: &str) -> Option<bool> {
        self.values.get(id).and_then(Value::as_bool)
    }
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

    #[test]
    fn events_parse_values() {
        let e: Event = serde_json::from_str(
            r#"{"id":"lights","event":"toggled","key":"light.a","checked":false,
                "values":{"url":"http://x","interval":500,"sync":true}}"#,
        )
        .unwrap();
        assert_eq!(e.key.as_deref(), Some("light.a"));
        assert_eq!(e.checked, Some(false));
        assert_eq!(e.text("url"), Some("http://x"));
        assert_eq!(e.int("interval"), Some(500));
        assert_eq!(e.check("sync"), Some(true));
        assert_eq!(e.text("missing"), None);
    }
}
