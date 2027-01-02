//! Changes pushed to the tab ([`Update`]) and input coming back from it ([`Event`]).

use super::{Item, Page, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A table cell whose text is shown in red, as something that needs attention.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alert {
    /// [`Row::key`]
    pub key: String,
    /// Index into [`Row::cells`]
    pub cell: usize,
}

/// Change to one item, addressed by id. Unset fields stay as they are.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Update {
    /// Item id
    pub id: String,
    /// New label text
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// New input value (matching the item: string, integer, float, bool, index, `"#rrggbb"`,
    /// list of colours, `[low, high]`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// New table rows
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<Row>>,
    /// Cells of a table to show in red; all others are shown normally. New `rows` start without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alerts: Option<Vec<Alert>>,
    /// Enable or disable the item
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Show or hide the item
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    /// New caption of a button, toggle, checkbox or menu
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// New tooltip
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// New children of a panel or scroll area
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<Item>>,
    /// New pages of a tab widget. Pages whose key already exists keep their widgets (only
    /// title, header and position are refreshed); `items` of such pages are ignored, update
    /// those through their own ids.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<Vec<Page>>,
    /// Page key to show in a tab widget
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// New entries of a combo box or list
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<Value>>,
}

impl Update {
    /// Sets a label's text.
    #[must_use]
    pub fn text(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: Some(text.into()),
            ..Self::default()
        }
    }

    /// Replaces a table's rows.
    #[must_use]
    pub fn rows(id: impl Into<String>, rows: Vec<Row>) -> Self {
        Self {
            id: id.into(),
            rows: Some(rows),
            ..Self::default()
        }
    }

    /// Sets an input's value (without reporting a "changed" event).
    #[must_use]
    pub fn value(id: impl Into<String>, value: impl Into<Value>) -> Self {
        Self {
            id: id.into(),
            value: Some(value.into()),
            ..Self::default()
        }
    }

    /// Replaces the children of a panel or scroll area.
    #[must_use]
    pub fn items(id: impl Into<String>, items: Vec<Item>) -> Self {
        Self {
            id: id.into(),
            items: Some(items),
            ..Self::default()
        }
    }

    /// Enables or disables an item.
    #[must_use]
    pub fn enabled(id: impl Into<String>, enabled: bool) -> Self {
        Self {
            id: id.into(),
            enabled: Some(enabled),
            ..Self::default()
        }
    }

    /// Shows or hides an item.
    #[must_use]
    pub fn visible(id: impl Into<String>, visible: bool) -> Self {
        Self {
            id: id.into(),
            visible: Some(visible),
            ..Self::default()
        }
    }

    /// Changes the caption of a button, toggle, checkbox or menu.
    #[must_use]
    pub fn label(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: Some(label.into()),
            ..Self::default()
        }
    }
}

/// User input from the tab or a window.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Event {
    /// Id of the item the user used (a window's id for "closed").
    pub id: String,
    /// "clicked", "toggled", "changed", "current", "mouse" or "closed".
    pub event: String,
    /// Row key for "toggled" and for "clicked" on a table, menu entry for "clicked" on a
    /// menu, page key for "current",
    /// phase for "mouse".
    #[serde(default)]
    pub key: Option<String>,
    /// New checkbox state for "toggled".
    #[serde(default)]
    pub checked: Option<bool>,
    /// New value for "changed"; position for "mouse".
    #[serde(default)]
    pub value: Option<Value>,
    /// Current value of every input of the same tab or window, by id.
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

    /// The new value of a "changed" event as an integer.
    #[must_use]
    pub fn value_int(&self) -> Option<i64> {
        self.value.as_ref().and_then(Value::as_i64)
    }

    /// The new value of a "changed" event as a float (integers convert).
    #[must_use]
    pub fn value_f64(&self) -> Option<f64> {
        self.value.as_ref().and_then(Value::as_f64)
    }

    /// The new value of a "changed" event as a bool.
    #[must_use]
    pub fn value_bool(&self) -> Option<bool> {
        self.value.as_ref().and_then(Value::as_bool)
    }

    /// The new value of a "changed" event as a string.
    #[must_use]
    pub fn value_str(&self) -> Option<&str> {
        self.value.as_ref().and_then(Value::as_str)
    }

    /// The pane sizes of a "resized" event from the [`super::Split`] `id`, when it reports
    /// exactly `panes` of them. Store them in the plugin's settings and hand them back to
    /// [`super::Split::panes`] to restore the layout.
    #[must_use]
    pub fn resized(&self, id: &str, panes: usize) -> Option<Vec<u32>> {
        if self.id != id || self.event != "resized" {
            return None;
        }
        let sizes: Vec<u32> = self
            .value
            .as_ref()?
            .as_array()?
            .iter()
            .filter_map(|v| v.as_u64().and_then(|s| u32::try_from(s).ok()))
            .collect();
        (sizes.len() == panes).then_some(sizes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resized_sizes_need_the_id_and_one_per_pane() {
        let e: Event = serde_json::from_str(
            r#"{"id":"columns","event":"resized","value":[300,700],"values":{}}"#,
        )
        .unwrap();
        assert_eq!(e.resized("columns", 2), Some(vec![300, 700]));
        assert_eq!(e.resized("rows", 2), None);
        assert_eq!(e.resized("columns", 3), None);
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
        assert_eq!(e.value, None);
    }

    #[test]
    fn changed_events_carry_the_value() {
        let e: Event =
            serde_json::from_str(r#"{"id":"speed","event":"changed","value":7}"#).unwrap();
        assert_eq!(e.value_int(), Some(7));
        assert_eq!(e.value_f64(), Some(7.0));
        assert_eq!(e.value_str(), None);
    }

    #[test]
    fn updates_omit_unset_fields() {
        let json = serde_json::to_value(Update::visible("x", false)).unwrap();
        assert_eq!(json, serde_json::json!({"id": "x", "visible": false}));
        let json = serde_json::to_value(Update::value("c", "#ff0000")).unwrap();
        assert_eq!(json, serde_json::json!({"id": "c", "value": "#ff0000"}));
    }
}
