//! User preferences — persistent settings across sessions.
//!
//! Currently stores appearance settings (scheme preference and size preset).
//! Structured for incremental expansion to editor, project, and shortcut
//! settings later — new fields use `#[serde(default)]` so old files load cleanly.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::{Scheme, SizePreset};

// =============================================================================
// Settings
// =============================================================================

/// Top-level settings structure, serialized to `settings.json`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Schema version for forward compatibility.
    #[serde(default = "default_version")]
    pub version: u32,

    /// Appearance settings (scheme, size preset).
    #[serde(default)]
    pub appearance: AppearanceSettings,
}

fn default_version() -> u32 {
    1
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            appearance: AppearanceSettings::default(),
        }
    }
}

/// Appearance-related settings.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct AppearanceSettings {
    /// Whether to follow the system color scheme or use a fixed scheme.
    #[serde(default)]
    pub scheme: SchemePreference,

    /// UI density / size preset.
    #[serde(default)]
    pub size_preset: SizePreset,
}

/// Whether the user wants to follow the OS color scheme or use a fixed one.
#[derive(Debug, Default, Serialize, Deserialize)]
pub enum SchemePreference {
    /// Follow the operating system's light/dark setting.
    #[default]
    System,
    /// Use a specific scheme regardless of OS setting.
    Fixed(Scheme),
}

// =============================================================================
// Load / Save
// =============================================================================

impl Settings {
    /// Load settings from disk. Returns defaults on any error (missing file,
    /// parse error, permissions).
    pub fn load() -> Self {
        let path = config_path();
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => return Self::default(),
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    /// Save settings to disk. Creates the config directory if needed.
    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, json)?;
        Ok(())
    }
}

/// Returns the path to `settings.json` inside the platform config directory.
fn config_path() -> PathBuf {
    let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push("lumina-builder");
    path.push("settings.json");
    path
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::theme::{Scheme, SizePreset};

    #[test]
    fn default_settings() {
        let s = Settings::default();
        assert_eq!(s.version, 1);
        assert!(matches!(s.appearance.scheme, SchemePreference::System));
        assert_eq!(s.appearance.size_preset, SizePreset::Compact);
    }

    #[test]
    fn scheme_preference_default_is_system() {
        assert!(matches!(
            SchemePreference::default(),
            SchemePreference::System
        ));
    }

    #[test]
    fn json_roundtrip_system_scheme() {
        let original = Settings {
            version: 1,
            appearance: AppearanceSettings {
                scheme: SchemePreference::System,
                size_preset: SizePreset::Large,
            },
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.version, 1);
        assert!(matches!(
            restored.appearance.scheme,
            SchemePreference::System
        ));
        assert_eq!(restored.appearance.size_preset, SizePreset::Large);
    }

    #[test]
    fn json_roundtrip_fixed_scheme() {
        for scheme in [
            Scheme::Light,
            Scheme::Dark,
            Scheme::TrueBlack,
            Scheme::HighContrast,
        ] {
            let original = Settings {
                version: 1,
                appearance: AppearanceSettings {
                    scheme: SchemePreference::Fixed(scheme),
                    size_preset: SizePreset::Default,
                },
            };
            let json = serde_json::to_string(&original).unwrap();
            let restored: Settings = serde_json::from_str(&json).unwrap();
            match restored.appearance.scheme {
                SchemePreference::Fixed(s) => assert_eq!(s, scheme),
                SchemePreference::System => panic!("expected Fixed({scheme:?}), got System"),
            }
        }
    }

    #[test]
    fn missing_fields_deserialize_to_defaults() {
        // Minimal JSON — only version
        let json = r#"{"version": 1}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(matches!(s.appearance.scheme, SchemePreference::System));
        assert_eq!(s.appearance.size_preset, SizePreset::Compact);
    }

    #[test]
    fn empty_json_deserializes_to_defaults() {
        let json = "{}";
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.version, 1);
        assert!(matches!(s.appearance.scheme, SchemePreference::System));
        assert_eq!(s.appearance.size_preset, SizePreset::Compact);
    }

    #[test]
    fn all_size_presets_roundtrip() {
        for size in [
            SizePreset::Compact,
            SizePreset::Default,
            SizePreset::Large,
            SizePreset::ExtraLarge,
        ] {
            let original = Settings {
                version: 1,
                appearance: AppearanceSettings {
                    scheme: SchemePreference::System,
                    size_preset: size,
                },
            };
            let json = serde_json::to_string(&original).unwrap();
            let restored: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.appearance.size_preset, size);
        }
    }
}
