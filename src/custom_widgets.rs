//! Custom widget manifests and registry (§1.12).
//!
//! Projects can declare custom Rust widgets via JSON manifests stored under
//! `<project_dir>/widgets/*.json`. Manifested widgets appear in the Palette's
//! "Custom" category, receive typed property editors in the Inspector (with
//! repeater data-binding support), display their preview image on the canvas,
//! and export as builder-pattern calls.
//!
//! Custom widgets without a matching manifest act as **slots** — opaque named
//! placeholders that export as `crate::slots::<snake_name>(state)` calls into
//! a user-owned `src/slots.rs` file.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// Subdirectory inside a project directory scanned for custom widget manifests.
#[cfg(not(target_arch = "wasm32"))]
pub const WIDGETS_DIR_NAME: &str = "widgets";

/// A single typed property declared in a custom widget manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CustomPropDef {
    /// Floating-point property (`"f32"` or `"number"`) → `number_input`.
    #[serde(rename = "f32", alias = "number")]
    F32 {
        #[serde(default)]
        default: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
    },
    /// Boolean property (`"bool"`) → `checkbox`.
    #[serde(rename = "bool")]
    Bool {
        #[serde(default)]
        default: bool,
    },
    /// Enumerated string options (`"enum"`) → `select`.
    ///
    /// When `rust_type` is provided (e.g. `"ChartTheme"`), export emits
    /// `ChartTheme::Dark` (PascalCase variant). Otherwise export emits the
    /// option as a string literal (`"dark"`).
    #[serde(rename = "enum")]
    Enum {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rust_type: Option<String>,
    },
    /// String property (`"String"` or `"string"`) → `text_input`.
    #[serde(rename = "String", alias = "string")]
    String {
        #[serde(default)]
        default: String,
    },
}

impl CustomPropDef {
    /// Default JSON value used when instantiating this property on a new node
    /// or when a node omits it.
    pub fn default_json(&self) -> serde_json::Value {
        match self {
            Self::F32 { default, .. } => serde_json::json!(*default),
            Self::Bool { default } => serde_json::Value::Bool(*default),
            Self::Enum {
                options, default, ..
            } => {
                let val = default
                    .as_deref()
                    .filter(|d| options.is_empty() || options.iter().any(|o| o == d))
                    .or_else(|| options.first().map(String::as_str))
                    .unwrap_or("");
                serde_json::Value::String(val.to_string())
            }
            Self::String { default } => serde_json::Value::String(default.clone()),
        }
    }

    /// Reads this property's effective `f32` value from a node's property map.
    pub fn f32_value(&self, stored: Option<&serde_json::Value>) -> f32 {
        if let Some(v) = stored.and_then(|v| v.as_f64()).map(|n| n as f32)
            && v.is_finite()
        {
            return v;
        }
        match self {
            Self::F32 { default, .. } => *default,
            _ => 0.0,
        }
    }

    /// Reads this property's effective `bool` value from a node's property map.
    pub fn bool_value(&self, stored: Option<&serde_json::Value>) -> bool {
        if let Some(b) = stored.and_then(|v| v.as_bool()) {
            return b;
        }
        match self {
            Self::Bool { default } => *default,
            _ => false,
        }
    }

    /// Reads this property's effective string value from a node's property map.
    pub fn string_value(&self, stored: Option<&serde_json::Value>) -> String {
        if let Some(s) = stored.and_then(|v| v.as_str()) {
            return s.to_string();
        }
        match self {
            Self::String { default } => default.clone(),
            Self::Enum {
                options, default, ..
            } => default
                .clone()
                .or_else(|| options.first().cloned())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }
}

/// Deserialized custom widget manifest (`widgets/<Name>.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomWidgetManifest {
    /// Display and type name matched against `Widget::Custom { type_name, .. }`.
    pub name: String,
    /// Typed properties exposed in the Inspector and emitted as builder methods.
    #[serde(default)]
    pub properties: BTreeMap<String, CustomPropDef>,
    /// Optional preview image path (relative to the project directory).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    /// Rust constructor path called on export (e.g. `"my_chart_lib::candlestick"`).
    pub constructor: String,
    /// Optional raw Rust argument expressions passed to `constructor(...)`
    /// (e.g. `["&state.prices"]`). Empty by default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constructor_args: Vec<String>,
}

impl CustomWidgetManifest {
    /// Builds the initial `properties` map seeded with every declared default.
    pub fn default_properties(&self) -> BTreeMap<String, serde_json::Value> {
        self.properties
            .iter()
            .map(|(k, def)| (k.clone(), def.default_json()))
            .collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
type FileStamp = (Option<SystemTime>, u64);

/// Registry of manifested custom widgets loaded from `<project_dir>/widgets/`.
#[derive(Debug, Default, Clone)]
pub struct CustomWidgetRegistry {
    manifests: BTreeMap<String, CustomWidgetManifest>,
    /// `(filename, error_message)` pairs for malformed manifests skipped on load.
    #[cfg(not(target_arch = "wasm32"))]
    load_errors: Vec<(String, String)>,
    #[cfg(not(target_arch = "wasm32"))]
    synced_dir: Option<PathBuf>,
    #[cfg(not(target_arch = "wasm32"))]
    file_stamps: BTreeMap<PathBuf, FileStamp>,
}

impl CustomWidgetRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads manifests once from `<project_dir>/widgets/*.json`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_project_dir(project_dir: &Path) -> Self {
        let mut reg = Self::new();
        reg.sync_project_dir(Some(project_dir));
        reg
    }

    /// Inserts a manifest directly (used in tests).
    #[cfg(test)]
    pub fn insert(&mut self, manifest: CustomWidgetManifest) {
        self.manifests.insert(manifest.name.clone(), manifest);
    }

    /// Looks up a manifest by `Widget::Custom::type_name`.
    pub fn get(&self, type_name: &str) -> Option<&CustomWidgetManifest> {
        self.manifests.get(type_name)
    }

    /// Iterates over all loaded manifests in deterministic name order.
    pub fn iter(&self) -> impl Iterator<Item = &CustomWidgetManifest> {
        self.manifests.values()
    }

    /// Returns any parse errors encountered during the most recent reload.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_errors(&self) -> &[(String, String)] {
        &self.load_errors
    }

    /// Checks `<project_dir>/widgets/` for added, edited, or removed `.json`
    /// manifests and reloads if anything changed. Returns `true` when the
    /// registry contents changed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_project_dir(&mut self, project_dir: Option<&Path>) -> bool {
        let target_dir = project_dir.map(|d| d.join(WIDGETS_DIR_NAME));
        let new_stamps = target_dir
            .as_deref()
            .map(scan_manifest_stamps)
            .unwrap_or_default();

        if self.synced_dir == target_dir && self.file_stamps == new_stamps {
            return false;
        }

        self.synced_dir = target_dir;
        self.file_stamps = new_stamps;
        self.manifests.clear();
        self.load_errors.clear();

        let paths: Vec<PathBuf> = self.file_stamps.keys().cloned().collect();
        for path in paths {
            let file_label = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("manifest.json")
                .to_string();
            match std::fs::read_to_string(&path) {
                Ok(raw) => match serde_json::from_str::<CustomWidgetManifest>(&raw) {
                    Ok(manifest) => {
                        if manifest.name.trim().is_empty() {
                            self.load_errors
                                .push((file_label, "manifest `name` cannot be empty".to_string()));
                        } else if manifest.constructor.trim().is_empty() {
                            self.load_errors.push((
                                file_label,
                                "manifest `constructor` cannot be empty".to_string(),
                            ));
                        } else {
                            self.manifests.insert(manifest.name.clone(), manifest);
                        }
                    }
                    Err(e) => {
                        self.load_errors.push((file_label, e.to_string()));
                    }
                },
                Err(e) => {
                    self.load_errors.push((file_label, e.to_string()));
                }
            }
        }
        true
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn scan_manifest_stamps(widgets_dir: &Path) -> BTreeMap<PathBuf, FileStamp> {
    let mut stamps = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(widgets_dir) else {
        return stamps;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        if !is_json || !path.is_file() {
            continue;
        }
        if let Ok(meta) = std::fs::metadata(&path) {
            stamps.insert(path, (meta.modified().ok(), meta.len()));
        }
    }
    stamps
}

/// Converts a raw option string (e.g. `"dark"`, `"line_chart"`, `"2d-grid"`)
/// into a PascalCase Rust enum variant name (`"Dark"`, `"LineChart"`, `"_2dGrid"`).
pub fn enum_variant_ident(raw: &str) -> String {
    let mut out = String::new();
    let mut cap_next = true;
    let mut prev_lower = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if cap_next || (prev_lower && ch.is_ascii_uppercase()) {
                out.push(ch.to_ascii_uppercase());
                cap_next = false;
            } else {
                out.push(ch.to_ascii_lowercase());
            }
            prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else {
            cap_next = true;
            prev_lower = false;
        }
    }
    if out.is_empty() {
        return "Default".to_string();
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn manifest_json_parses_all_property_types_and_defaults() {
        let raw = r#"{
            "name": "CandlestickChart",
            "properties": {
                "height": { "type": "f32", "default": 300.0, "min": 100.0, "max": 800.0 },
                "theme": { "type": "enum", "options": ["light", "dark"], "default": "dark", "rust_type": "ChartTheme" },
                "show_volume": { "type": "bool", "default": true },
                "symbol": { "type": "String", "default": "BTC-USD" }
            },
            "preview": "assets/chart_preview.png",
            "constructor": "my_chart_lib::candlestick",
            "constructor_args": ["&state.prices"]
        }"#;

        let manifest: CustomWidgetManifest = serde_json::from_str(raw).unwrap();
        assert_eq!(manifest.name, "CandlestickChart");
        assert_eq!(manifest.constructor, "my_chart_lib::candlestick");
        assert_eq!(manifest.constructor_args, vec!["&state.prices"]);
        assert_eq!(
            manifest.preview.as_deref(),
            Some("assets/chart_preview.png")
        );

        let defaults = manifest.default_properties();
        assert_eq!(defaults["height"], serde_json::json!(300.0));
        assert_eq!(defaults["theme"], serde_json::json!("dark"));
        assert_eq!(defaults["show_volume"], serde_json::json!(true));
        assert_eq!(defaults["symbol"], serde_json::json!("BTC-USD"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn registry_scans_and_reloads_widgets_dir_and_records_parse_errors() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-custom-widgets-{}",
            uuid::Uuid::new_v4()
        ));
        let widgets_dir = dir.join(WIDGETS_DIR_NAME);
        std::fs::create_dir_all(&widgets_dir).unwrap();

        std::fs::write(
            widgets_dir.join("Sparkline.json"),
            r#"{"name":"Sparkline","properties":{"stroke":{"type":"f32","default":2.0}},"constructor":"charts::sparkline"}"#,
        )
        .unwrap();
        std::fs::write(widgets_dir.join("Broken.json"), "{ not json").unwrap();

        let mut reg = CustomWidgetRegistry::new();
        assert!(reg.sync_project_dir(Some(&dir)));
        assert!(reg.get("Sparkline").is_some());
        assert_eq!(reg.load_errors().len(), 1);
        assert_eq!(reg.load_errors()[0].0, "Broken.json");

        // Second sync with unchanged files is a no-op.
        assert!(!reg.sync_project_dir(Some(&dir)));

        // Adding a new manifest triggers reload.
        std::fs::write(
            widgets_dir.join("Gauge.json"),
            r#"{"name":"Gauge","constructor":"charts::gauge"}"#,
        )
        .unwrap();
        assert!(reg.sync_project_dir(Some(&dir)));
        assert!(reg.get("Gauge").is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn enum_variant_ident_handles_separators_and_digits() {
        assert_eq!(enum_variant_ident("dark"), "Dark");
        assert_eq!(enum_variant_ident("line_chart"), "LineChart");
        assert_eq!(enum_variant_ident("2d-grid"), "_2dGrid");
    }
}
