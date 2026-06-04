//! User preferences — persistent settings across sessions.
//!
//! Stores appearance, project, and editor settings. Each section has its own
//! struct with `#[serde(default)]` on every field so old config files load
//! cleanly when new fields are added.

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::{Scheme, SizePreset};

// =============================================================================
// Settings
// =============================================================================

/// Top-level settings structure, serialized to `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Schema version for forward compatibility.
    #[serde(default = "default_version")]
    pub version: u32,

    /// Appearance settings (scheme, size preset, accent, canvas bg).
    #[serde(default)]
    pub appearance: AppearanceSettings,

    /// Project-related settings.
    #[serde(default)]
    pub project: ProjectSettings,

    /// Editor / canvas settings.
    #[serde(default)]
    pub editor: EditorSettings,
}

fn default_version() -> u32 {
    1
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            appearance: AppearanceSettings::default(),
            project: ProjectSettings::default(),
            editor: EditorSettings::default(),
        }
    }
}

// =============================================================================
// Appearance
// =============================================================================

/// Appearance-related settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    /// Whether to follow the system color scheme or use a fixed scheme.
    #[serde(default)]
    pub scheme: SchemePreference,

    /// UI density / size preset.
    #[serde(default)]
    pub size_preset: SizePreset,

    /// Optional accent color override as a hex string (e.g. "#E2BA5A").
    /// `None` means use the theme default (amber).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent_color: Option<String>,

    /// Canvas background preference.
    #[serde(default)]
    pub canvas_background: CanvasBackground,
}

/// Whether the user wants to follow the OS color scheme or use a fixed one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum SchemePreference {
    /// Follow the operating system's light/dark setting.
    #[default]
    System,
    /// Use a specific scheme regardless of OS setting.
    Fixed(Scheme),
}

impl SchemePreference {
    /// Index for a select widget (0=System, 1=Light, 2=Dark, 3=TrueBlack, 4=HighContrast).
    pub fn to_index(&self) -> usize {
        match self {
            Self::System => 0,
            Self::Fixed(Scheme::Light) => 1,
            Self::Fixed(Scheme::Dark) => 2,
            Self::Fixed(Scheme::TrueBlack) => 3,
            Self::Fixed(Scheme::HighContrast) => 4,
        }
    }

    /// Reconstruct from a select widget index.
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Fixed(Scheme::Light),
            2 => Self::Fixed(Scheme::Dark),
            3 => Self::Fixed(Scheme::TrueBlack),
            4 => Self::Fixed(Scheme::HighContrast),
            _ => Self::System,
        }
    }
}

/// Canvas background style.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasBackground {
    /// Use the theme's default canvas color.
    #[default]
    ThemeDefault,
    /// Match the OS window background.
    SystemWindow,
    /// A user-chosen custom hex color.
    Custom(String),
}

impl CanvasBackground {
    /// All named variants for display in the preferences UI.
    pub const NAMED: &'static [(&'static str, Self)] = &[
        ("Theme Default", Self::ThemeDefault),
        ("System Window", Self::SystemWindow),
    ];

    /// Human-readable label.
    pub fn label(&self) -> &str {
        match self {
            Self::ThemeDefault => "Theme Default",
            Self::SystemWindow => "System Window",
            Self::Custom(_) => "Custom",
        }
    }

    /// Index for a select widget (0 = ThemeDefault, 1 = SystemWindow, 2 = Custom).
    pub fn index(&self) -> usize {
        match self {
            Self::ThemeDefault => 0,
            Self::SystemWindow => 1,
            Self::Custom(_) => 2,
        }
    }
}

// =============================================================================
// Project
// =============================================================================

/// Maximum number of recent projects to remember.
pub const MAX_RECENT_PROJECTS: usize = 10;

/// Project-related settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    /// Default directory for new projects.
    #[serde(default = "default_save_dir")]
    pub default_save_dir: String,

    /// Recently opened projects, most-recent first. Capped at
    /// [`MAX_RECENT_PROJECTS`]; older entries are dropped on insert.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_projects: Vec<RecentProject>,
}

/// A reference to a previously-opened project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentProject {
    /// Absolute path to the project file.
    pub path: String,
    /// Unix timestamp (seconds) of the last open or save.
    pub last_opened: u64,
}

impl ProjectSettings {
    /// Inserts or promotes a path to the front of the recent list.
    ///
    /// Existing entries with the same path are removed before insertion so a
    /// recently-touched project always lands at position 0 with no duplicate
    /// stale entry trailing behind it. The list is then trimmed to
    /// [`MAX_RECENT_PROJECTS`].
    pub fn touch_recent(&mut self, path: impl Into<String>) {
        let path = path.into();
        self.recent_projects.retain(|r| r.path != path);
        self.recent_projects.insert(
            0,
            RecentProject {
                path,
                last_opened: now_unix_seconds(),
            },
        );
        if self.recent_projects.len() > MAX_RECENT_PROJECTS {
            self.recent_projects.truncate(MAX_RECENT_PROJECTS);
        }
    }

    /// Removes any recent project entry matching `path`. Used when a recent
    /// entry is found to no longer exist on disk.
    pub fn forget_recent(&mut self, path: &str) {
        self.recent_projects.retain(|r| r.path != path);
    }
}

/// Returns the current Unix timestamp in seconds, or `0` on systems where
/// the clock is somehow before 1970 (only possible on misconfigured devices).
fn now_unix_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn default_save_dir() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut path = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        path.push("Lumina Projects");
        return path.to_string_lossy().into_owned();
    }
    #[cfg(target_arch = "wasm32")]
    {
        "~/Lumina Projects".to_string()
    }
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            default_save_dir: default_save_dir(),
            recent_projects: Vec::new(),
        }
    }
}

// =============================================================================
// Editor
// =============================================================================

/// Editor / canvas settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    /// Whether the grid is visible on the canvas.
    #[serde(default = "default_true")]
    pub grid_visible: bool,

    /// Grid spacing in logical pixels.
    #[serde(default = "default_grid_spacing")]
    pub grid_spacing: f32,

    /// Whether widgets snap to the grid when dragged.
    #[serde(default = "default_true")]
    pub snap_to_grid: bool,

    /// Whether rulers are visible along the edges.
    #[serde(default = "default_true")]
    pub rulers_visible: bool,

    /// Default zoom level (1.0 = 100%).
    #[serde(default = "default_zoom")]
    pub default_zoom: f32,

    /// Whether pan has inertia (momentum on trackpad release).
    #[serde(default = "default_true")]
    pub pan_inertia: bool,
}

fn default_true() -> bool {
    true
}

fn default_grid_spacing() -> f32 {
    8.0
}

fn default_zoom() -> f32 {
    1.0
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            grid_visible: true,
            grid_spacing: 8.0,
            snap_to_grid: true,
            rulers_visible: true,
            default_zoom: 1.0,
            pan_inertia: true,
        }
    }
}

// =============================================================================
// Load / Save
// =============================================================================

impl Settings {
    /// Load settings from disk. Returns defaults on any error (missing file,
    /// parse error, permissions). On web, always returns defaults.
    pub fn load() -> Self {
        #[cfg(target_arch = "wasm32")]
        return Self::default();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = config_path();
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(_) => return Self::default(),
            };
            serde_json::from_slice(&bytes).unwrap_or_default()
        }
    }

    /// Save settings to disk. Creates the config directory if needed.
    /// On web, this is a no-op.
    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(target_arch = "wasm32")]
        return Ok(());

        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = config_path();
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let json = serde_json::to_string_pretty(self)?;
            std::fs::write(&path, json)?;
            Ok(())
        }
    }
}

/// Returns the path to `settings.json` inside the platform config directory.
#[cfg(not(target_arch = "wasm32"))]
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
        assert!(s.appearance.accent_color.is_none());
        assert_eq!(
            s.appearance.canvas_background,
            CanvasBackground::ThemeDefault
        );
        assert!(s.editor.grid_visible);
        assert!((s.editor.grid_spacing - 8.0).abs() < f32::EPSILON);
        assert!(s.editor.snap_to_grid);
        assert!(s.editor.rulers_visible);
        assert!((s.editor.default_zoom - 1.0).abs() < f32::EPSILON);
        assert!(s.editor.pan_inertia);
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
                ..Default::default()
            },
            ..Default::default()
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
                    ..Default::default()
                },
                ..Default::default()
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
        // New sections default cleanly
        assert!(s.editor.grid_visible);
        assert!(s.editor.snap_to_grid);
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
                    ..Default::default()
                },
                ..Default::default()
            };
            let json = serde_json::to_string(&original).unwrap();
            let restored: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.appearance.size_preset, size);
        }
    }

    #[test]
    fn editor_settings_roundtrip() {
        let original = Settings {
            editor: EditorSettings {
                grid_visible: false,
                grid_spacing: 16.0,
                snap_to_grid: false,
                rulers_visible: false,
                default_zoom: 1.5,
                pan_inertia: false,
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(!restored.editor.grid_visible);
        assert!((restored.editor.grid_spacing - 16.0).abs() < f32::EPSILON);
        assert!(!restored.editor.snap_to_grid);
        assert!(!restored.editor.rulers_visible);
        assert!((restored.editor.default_zoom - 1.5).abs() < f32::EPSILON);
        assert!(!restored.editor.pan_inertia);
    }

    #[test]
    fn canvas_background_roundtrip() {
        for bg in [
            CanvasBackground::ThemeDefault,
            CanvasBackground::SystemWindow,
            CanvasBackground::Custom("#FF0000".to_string()),
        ] {
            let original = Settings {
                appearance: AppearanceSettings {
                    canvas_background: bg.clone(),
                    ..Default::default()
                },
                ..Default::default()
            };
            let json = serde_json::to_string(&original).unwrap();
            let restored: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.appearance.canvas_background, bg);
        }
    }

    #[test]
    fn accent_color_roundtrip() {
        let original = Settings {
            appearance: AppearanceSettings {
                accent_color: Some("#FF5500".to_string()),
                ..Default::default()
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(
            restored.appearance.accent_color,
            Some("#FF5500".to_string())
        );
    }

    // ── Recent Projects ────────────────────────────────────────────────

    #[test]
    fn touch_recent_inserts_at_front() {
        let mut p = ProjectSettings::default();
        p.touch_recent("/a.lumina");
        p.touch_recent("/b.lumina");
        assert_eq!(p.recent_projects.len(), 2);
        assert_eq!(p.recent_projects[0].path, "/b.lumina");
        assert_eq!(p.recent_projects[1].path, "/a.lumina");
    }

    #[test]
    fn touch_recent_promotes_existing_entry() {
        let mut p = ProjectSettings::default();
        p.touch_recent("/a.lumina");
        p.touch_recent("/b.lumina");
        p.touch_recent("/a.lumina"); // promote
        assert_eq!(p.recent_projects.len(), 2);
        assert_eq!(p.recent_projects[0].path, "/a.lumina");
        assert_eq!(p.recent_projects[1].path, "/b.lumina");
    }

    #[test]
    fn touch_recent_caps_at_max() {
        let mut p = ProjectSettings::default();
        for i in 0..(MAX_RECENT_PROJECTS + 5) {
            p.touch_recent(format!("/p{i}.lumina"));
        }
        assert_eq!(p.recent_projects.len(), MAX_RECENT_PROJECTS);
        // The most recently touched should be at the front.
        assert_eq!(
            p.recent_projects[0].path,
            format!("/p{}.lumina", MAX_RECENT_PROJECTS + 4)
        );
        // The oldest survivor is the (MAX+5 - MAX = 5)th from the start.
        assert_eq!(
            p.recent_projects[MAX_RECENT_PROJECTS - 1].path,
            "/p5.lumina"
        );
    }

    #[test]
    fn forget_recent_removes_matching_entry() {
        let mut p = ProjectSettings::default();
        p.touch_recent("/a.lumina");
        p.touch_recent("/b.lumina");
        p.forget_recent("/a.lumina");
        assert_eq!(p.recent_projects.len(), 1);
        assert_eq!(p.recent_projects[0].path, "/b.lumina");
    }

    #[test]
    fn recent_projects_roundtrip() {
        let mut p = ProjectSettings::default();
        p.touch_recent("/a.lumina");
        p.touch_recent("/b.lumina");
        let s = Settings {
            project: p,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.project.recent_projects.len(), 2);
        assert_eq!(restored.project.recent_projects[0].path, "/b.lumina");
    }
}
