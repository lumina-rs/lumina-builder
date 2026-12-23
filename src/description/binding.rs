//! Repeater data binding configuration and runtime expression resolution.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{ColorValue, Widget, WidgetNode};

// =============================================================================
// Repeater Binding
// =============================================================================

/// Marks a container as iterating over a named collection at runtime.
///
/// Children of a repeater container become a **template** — designed once,
/// stamped out once per item in the collection at export time. At design
/// time the canvas previews the template repeated `sample_count` times.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepeaterBinding {
    /// Path on AppState to the collection (e.g., `state.parameters`).
    pub collection: String,

    /// Loop variable name (e.g., `item`). Used in bound property paths
    /// and generated code: `collection.iter().map(|item_var| { ... })`.
    #[serde(default = "default_item_var")]
    pub item_var: String,

    /// Optional unique identity field for efficient diffing (e.g., `id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,

    /// Optional design-time preview items (§1.13). When present and non-empty,
    /// its length drives the preview count and each item resolves bound
    /// properties on template descendants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_data: Option<Vec<serde_json::Value>>,

    /// How many template copies to show on the canvas when no sample data
    /// is provided.
    #[serde(default = "default_sample_count")]
    pub sample_count: usize,
}

impl RepeaterBinding {
    /// Number of instances to render in canvas/preview, governed by
    /// `sample_count` (clamped to at least 1). When `sample_data` is present,
    /// each copy `i` reads `sample_item(i)` and falls back to numbered
    /// placeholders if `sample_count` exceeds `sample_data.len()`.
    pub fn preview_len(&self) -> usize {
        self.sample_count.max(1)
    }

    /// Returns the sample JSON value for instance `index`, if `sample_data` is
    /// populated and contains an entry at `index`.
    pub fn sample_item(&self, index: usize) -> Option<&serde_json::Value> {
        self.sample_data.as_ref().and_then(|items| items.get(index))
    }

    /// Sorted, deduplicated top-level field names observed across object
    /// entries in `sample_data` (plus `key` if configured).
    pub fn sample_field_names(&self) -> Vec<String> {
        let mut keys = BTreeSet::new();
        if let Some(k) = self.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            keys.insert(k.to_string());
        }
        if let Some(items) = &self.sample_data {
            for item in items {
                if let Some(obj) = item.as_object() {
                    for k in obj.keys() {
                        keys.insert(k.clone());
                    }
                }
            }
        }
        keys.into_iter().collect()
    }
}

fn default_item_var() -> String {
    "item".to_string()
}

fn default_sample_count() -> usize {
    3
}

impl Default for RepeaterBinding {
    fn default() -> Self {
        Self {
            collection: String::new(),
            item_var: default_item_var(),
            key: None,
            sample_data: None,
            sample_count: default_sample_count(),
        }
    }
}

/// Resolves a binding expression (e.g. `"item.name"`, `"item.meta.count"`,
/// or bare `"name"`) against one sample JSON item for a repeater whose loop
/// variable is `item_var`.
pub fn resolve_binding_value<'a>(
    expr: &str,
    item_var: &str,
    sample: &'a serde_json::Value,
) -> Option<&'a serde_json::Value> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let var = item_var.trim();
    if !var.is_empty() && trimmed == var {
        return Some(sample);
    }
    let rel = if !var.is_empty() {
        trimmed
            .strip_prefix(var)
            .and_then(|rest| rest.strip_prefix('.'))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let mut cur = sample;
    for seg in rel.split('.') {
        let seg = seg.trim();
        if seg.is_empty() {
            return None;
        }
        cur = match cur {
            serde_json::Value::Object(map) => map.get(seg)?,
            serde_json::Value::Array(arr) => arr.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Formats a resolved JSON sample value for display in a text-bearing widget
/// or preview event log.
pub fn json_value_to_display_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// Generates a design-time placeholder string for a bound text property when
/// no `sample_data` entry resolves it (e.g. `"Item 1"`, `"Subtitle 2"`).
fn binding_placeholder_string(expr: &str, copy_index: usize) -> String {
    let leaf = expr.trim().rsplit('.').next().unwrap_or("").trim();
    let n = copy_index + 1;
    if leaf.is_empty() || matches!(leaf, "name" | "title" | "label" | "text" | "item") {
        format!("Item {n}")
    } else {
        let mut chars = leaf.chars();
        let prefix = match chars.next() {
            Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
            None => "Item".to_string(),
        };
        format!("{prefix} {n}")
    }
}

/// Produces a [`Widget`] with any `node.bindings` resolved against `sample`
/// (or numbered placeholders when `sample` is `None`). Returns `None` when the
/// node has no bindings so callers can borrow `&node.widget` with zero clones.
pub fn resolve_bound_widget(
    node: &WidgetNode,
    item_var: &str,
    sample: Option<&serde_json::Value>,
    copy_index: usize,
) -> Option<Widget> {
    if node.bindings.is_empty() {
        return None;
    }
    let mut widget = node.widget.clone();
    let resolve_str = |key: &str| -> Option<String> {
        let expr = node.bindings.get(key)?.trim();
        if expr.is_empty() {
            return None;
        }
        if let Some(item) = sample
            && let Some(v) = resolve_binding_value(expr, item_var, item)
            && let Some(s) = json_value_to_display_string(v)
        {
            return Some(s);
        }
        Some(binding_placeholder_string(expr, copy_index))
    };
    let resolve_f32 = |key: &str| -> Option<f32> {
        let expr = node.bindings.get(key)?.trim();
        let item = sample?;
        let val = resolve_binding_value(expr, item_var, item)?.as_f64()? as f32;
        val.is_finite().then_some(val)
    };
    let resolve_bool = |key: &str| -> Option<bool> {
        let expr = node.bindings.get(key)?.trim();
        let item = sample?;
        resolve_binding_value(expr, item_var, item)?.as_bool()
    };

    match &mut widget {
        Widget::Label { text } | Widget::RichLabel { text } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
        }
        Widget::Button { text, icon, .. } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
            if let Some(s) = resolve_str("icon") {
                *icon = Some(s);
            }
        }
        Widget::Checkbox { label, checked } => {
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(b) = resolve_bool("checked") {
                *checked = b;
            }
        }
        Widget::Toggle { label, on } => {
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(b) = resolve_bool("on") {
                *on = b;
            }
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            if let Some(v) = resolve_f32("min") {
                *min = v;
            }
            if let Some(v) = resolve_f32("max") {
                *max = v;
            }
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(v) = resolve_f32("step") {
                *step = Some(v);
            }
        }
        Widget::TextInput { placeholder, value }
        | Widget::TextArea {
            placeholder, value, ..
        } => {
            if let Some(s) = resolve_str("value") {
                *value = s;
            }
            if let Some(s) = resolve_str("placeholder") {
                *placeholder = s;
            }
        }
        Widget::NumberInput {
            value,
            min,
            max,
            step,
            ..
        } => {
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(v) = resolve_f32("min") {
                *min = Some(v);
            }
            if let Some(v) = resolve_f32("max") {
                *max = Some(v);
            }
            if let Some(v) = resolve_f32("step") {
                *step = Some(v);
            }
        }
        Widget::Select { placeholder, .. } | Widget::Combobox { placeholder, .. } => {
            if let Some(s) = resolve_str("placeholder") {
                *placeholder = s;
            }
        }
        Widget::ProgressBar { value, label } => {
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(s) = resolve_str("label") {
                *label = Some(s);
            }
        }
        Widget::Badge { text, .. } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
        }
        Widget::Chip { text, selected } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
            if let Some(b) = resolve_bool("selected") {
                *selected = b;
            }
        }
        Widget::Icon { name, size, color } => {
            if let Some(s) = resolve_str("name") {
                *name = s;
            }
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
            if let Some(s) = resolve_str("color") {
                *color = Some(ColorValue(s));
            }
        }
        Widget::IconButton { icon, label, size } => {
            if let Some(s) = resolve_str("icon") {
                *icon = s;
            }
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
        }
        Widget::Image {
            source,
            alt,
            playing,
            ..
        } => {
            if let Some(s) = resolve_str("source") {
                *source = s;
            }
            if let Some(s) = resolve_str("alt") {
                *alt = s;
            }
            if let Some(b) = resolve_bool("playing") {
                *playing = b;
            }
        }
        Widget::Spinner { size, label } => {
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
            if let Some(s) = resolve_str("label") {
                *label = Some(s);
            }
        }
        Widget::Custom { properties, .. } => {
            for (prop_key, expr) in &node.bindings {
                let expr = expr.trim();
                if expr.is_empty() {
                    continue;
                }
                if let Some(item) = sample
                    && let Some(val) = resolve_binding_value(expr, item_var, item)
                {
                    properties.insert(prop_key.clone(), val.clone());
                } else {
                    properties.insert(
                        prop_key.clone(),
                        serde_json::Value::String(binding_placeholder_string(expr, copy_index)),
                    );
                }
            }
        }
        _ => {}
    }

    Some(widget)
}
