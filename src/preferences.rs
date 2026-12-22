//! User preferences — persistent settings across sessions.
//!
//! Stores appearance, project, and editor settings. Each section has its own
//! struct with `#[serde(default)]` on every field so old config files load
//! cleanly when new fields are added.

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use lumina::{Color, ColorScheme, Signal};
use lumina_ui::CustomTheme;
use serde::{Deserialize, Serialize};

use crate::description::{
    AppTheme, AppearanceMode, ColorValue, HighContrastMode, Project, ThemeFileFormat,
};
use crate::materials_view::WorkspaceMode;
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

    /// Persisted window geometry and workspace split-pane ratios.
    #[serde(default)]
    pub layout: LayoutSettings,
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
            layout: LayoutSettings::default(),
        }
    }
}

/// Persisted window geometry and split-pane layout ratios across sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutSettings {
    /// Whether the main window starts maximized on desktop.
    #[serde(default = "default_true")]
    pub window_maximized: bool,
    /// Last non-maximized window width in logical pixels.
    #[serde(default = "default_window_width")]
    pub window_width: u32,
    /// Last non-maximized window height in logical pixels.
    #[serde(default = "default_window_height")]
    pub window_height: u32,
    /// Screens mode: left sidebar vs main area ratio.
    #[serde(default = "default_outer_ratio")]
    pub outer_ratio: f32,
    /// Screens mode: canvas vs right inspector ratio.
    #[serde(default = "default_inner_ratio")]
    pub inner_ratio: f32,
    /// Screens mode: top Screens list height (px).
    #[serde(default = "default_left_screens_height")]
    pub left_screens_height: f32,
    /// Screens mode: Layers vs Palette split ratio.
    #[serde(default = "default_left_layers_ratio")]
    pub left_layers_ratio: f32,
    /// Design Lint drawer height (px).
    #[serde(default = "default_lint_drawer_height")]
    pub lint_drawer_height: f32,
    /// Theme workspace left pane width (px).
    #[serde(default = "default_theme_left_width")]
    pub theme_left_width: f32,
    /// Theme workspace right pane width (px).
    #[serde(default = "default_theme_right_width")]
    pub theme_right_width: f32,
    /// Materials workspace left sidebar split ratio.
    #[serde(default = "default_materials_outer_ratio")]
    pub materials_outer_ratio: f32,
    /// Materials workspace stage vs inspector split ratio.
    #[serde(default = "default_materials_inner_ratio")]
    pub materials_inner_ratio: f32,
    /// Live Connect left tree pane width (px).
    #[serde(default = "default_live_connect_left_width")]
    pub live_connect_left_width: f32,
    /// Live Connect right inspector pane width (px).
    #[serde(default = "default_live_connect_right_width")]
    pub live_connect_right_width: f32,
}

fn default_window_width() -> u32 {
    1400
}
fn default_window_height() -> u32 {
    900
}
fn default_outer_ratio() -> f32 {
    0.18
}
fn default_inner_ratio() -> f32 {
    0.75
}
fn default_left_screens_height() -> f32 {
    168.0
}
fn default_left_layers_ratio() -> f32 {
    0.42
}
fn default_lint_drawer_height() -> f32 {
    220.0
}
fn default_theme_left_width() -> f32 {
    230.0
}
fn default_theme_right_width() -> f32 {
    340.0
}
fn default_materials_outer_ratio() -> f32 {
    0.21
}
fn default_materials_inner_ratio() -> f32 {
    0.64
}
fn default_live_connect_left_width() -> f32 {
    280.0
}
fn default_live_connect_right_width() -> f32 {
    320.0
}

impl Default for LayoutSettings {
    fn default() -> Self {
        Self {
            window_maximized: true,
            window_width: default_window_width(),
            window_height: default_window_height(),
            outer_ratio: default_outer_ratio(),
            inner_ratio: default_inner_ratio(),
            left_screens_height: default_left_screens_height(),
            left_layers_ratio: default_left_layers_ratio(),
            lint_drawer_height: default_lint_drawer_height(),
            theme_left_width: default_theme_left_width(),
            theme_right_width: default_theme_right_width(),
            materials_outer_ratio: default_materials_outer_ratio(),
            materials_inner_ratio: default_materials_inner_ratio(),
            live_connect_left_width: default_live_connect_left_width(),
            live_connect_right_width: default_live_connect_right_width(),
        }
    }
}

impl LayoutSettings {
    /// Clamps persisted layout geometry so corrupted values never collapse
    /// panes or create tiny off-screen windows.
    pub fn clamped(&self) -> Self {
        Self {
            window_maximized: self.window_maximized,
            window_width: self.window_width.clamp(800, 7680),
            window_height: self.window_height.clamp(500, 4320),
            outer_ratio: self.outer_ratio.clamp(0.10, 0.40),
            inner_ratio: self.inner_ratio.clamp(0.45, 0.90),
            left_screens_height: self.left_screens_height.clamp(96.0, 420.0),
            left_layers_ratio: self.left_layers_ratio.clamp(0.15, 0.85),
            lint_drawer_height: self.lint_drawer_height.clamp(120.0, 520.0),
            theme_left_width: self.theme_left_width.clamp(180.0, 420.0),
            theme_right_width: self.theme_right_width.clamp(260.0, 560.0),
            materials_outer_ratio: self.materials_outer_ratio.clamp(0.12, 0.40),
            materials_inner_ratio: self.materials_inner_ratio.clamp(0.40, 0.85),
            live_connect_left_width: self.live_connect_left_width.clamp(180.0, 520.0),
            live_connect_right_width: self.live_connect_right_width.clamp(240.0, 560.0),
        }
    }
}

// =============================================================================
// Appearance
// =============================================================================

/// Which theme styles the builder's own chrome (menus, panels, inspector).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuilderTheme {
    /// Built-in Studio theme (respects Color Scheme, UI Size, and Custom Accent).
    #[default]
    Studio,
    /// One of `lumina-ui`'s built-in themes by canonical name (e.g. `"obsidian"`).
    Builtin(String),
    /// External `.theme.toml` or `.theme.json` file on disk (hot-reloaded on save).
    File(String),
}

impl BuilderTheme {
    /// Built-in `lumina-ui` theme entries offered in the Builder Theme selector:
    /// `(canonical_name, display_label)`.
    pub const BUILTINS: &'static [(&'static str, &'static str)] = &[
        ("frosted", "Frosted"),
        ("obsidian", "Obsidian"),
        ("glass_light", "Glass Light"),
        ("glass_dark", "Glass Dark"),
        ("default", "Default"),
        ("ember", "Ember"),
        ("solstice", "Solstice"),
        ("aqua", "Aqua"),
        ("aqua_graphite", "Aqua Graphite"),
        ("vista", "Vista"),
        ("vista_graphite", "Vista Graphite"),
        ("win11_light", "Windows 11 Light"),
        ("win11_dark", "Windows 11 Dark"),
        ("breeze_light", "Breeze Light"),
        ("breeze_dark", "Breeze Dark"),
        ("adwaita_light", "Adwaita Light"),
        ("adwaita_dark", "Adwaita Dark"),
        ("high_contrast", "High Contrast"),
        ("high_contrast_dark", "High Contrast Dark"),
    ];

    /// Index of the "Custom File" entry in the Builder Theme selector.
    pub const CUSTOM_FILE_INDEX: usize = Self::BUILTINS.len() + 1;

    /// Labels for the Builder Theme select dropdown.
    pub fn selector_labels() -> Vec<&'static str> {
        let mut out = Vec::with_capacity(Self::BUILTINS.len() + 2);
        out.push("Studio (Default)");
        for &(_, label) in Self::BUILTINS {
            out.push(label);
        }
        out.push("Custom File (TOML / JSON)");
        out
    }

    /// Index into [`selector_labels()`](Self::selector_labels).
    pub fn to_index(&self) -> usize {
        match self {
            Self::Studio => 0,
            Self::Builtin(name) => Self::BUILTINS
                .iter()
                .position(|&(id, _)| id.eq_ignore_ascii_case(name))
                .map_or(0, |i| i + 1),
            Self::File(_) => Self::CUSTOM_FILE_INDEX,
        }
    }

    /// Reconstruct from a selector index and the current custom-file path text.
    pub fn from_index(idx: usize, file_path: &str) -> Self {
        if idx == 0 {
            Self::Studio
        } else if idx == Self::CUSTOM_FILE_INDEX {
            Self::File(file_path.to_string())
        } else if let Some(&(id, _)) = Self::BUILTINS.get(idx - 1) {
            Self::Builtin(id.to_string())
        } else {
            Self::Studio
        }
    }
}

/// Appearance-related settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppearanceSettings {
    /// Builder chrome theme: Studio, a built-in `lumina-ui` theme, or a file.
    #[serde(default)]
    pub builder_theme: BuilderTheme,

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

    /// Hover delay before tooltips appear, in milliseconds (`100..=1500`).
    #[serde(default = "default_tooltip_delay_ms")]
    pub tooltip_delay_ms: u32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            builder_theme: BuilderTheme::default(),
            scheme: SchemePreference::default(),
            size_preset: SizePreset::default(),
            accent_color: None,
            canvas_background: CanvasBackground::default(),
            tooltip_delay_ms: DEFAULT_TOOLTIP_DELAY_MS,
        }
    }
}

impl AppearanceSettings {
    /// Returns the tooltip hover delay clamped to `[100, 1500]` ms.
    pub fn effective_tooltip_delay_ms(&self) -> u32 {
        self.tooltip_delay_ms
            .clamp(MIN_TOOLTIP_DELAY_MS, MAX_TOOLTIP_DELAY_MS)
    }
}

fn default_tooltip_delay_ms() -> u32 {
    DEFAULT_TOOLTIP_DELAY_MS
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

    /// Resolve to a concrete scheme plus whether it's a manual override
    /// (`false` means the scheme follows the OS light/dark setting).
    pub fn resolve(&self, system_dark: bool) -> (Scheme, bool) {
        match self {
            Self::System => {
                let s = if system_dark {
                    Scheme::Dark
                } else {
                    Scheme::Light
                };
                (s, false)
            }
            Self::Fixed(s) => (*s, true),
        }
    }
}

// =============================================================================
// Live Appearance
// =============================================================================

/// A loaded custom chrome theme paired with a monotonic revision so
/// `Signal<Option<LoadedChromeTheme>>` always notifies on reload.
#[derive(Clone)]
pub struct LoadedChromeTheme {
    rev: u64,
    pub theme: CustomTheme,
}

impl PartialEq for LoadedChromeTheme {
    fn eq(&self, other: &Self) -> bool {
        self.rev == other.rev
    }
}

/// Live appearance state — the signals the currently applied studio theme is
/// built from.
///
/// The app shell reads these reactively in its build closure, so writing to
/// them restyles the running UI immediately. [`AppearanceSettings`] is the
/// persisted counterpart: theme shortcuts and the preferences dialog write
/// here first, then save to disk.
#[derive(Clone)]
pub struct LiveAppearance {
    /// Active builder chrome theme selection (Studio, Built-in, or File).
    pub builder_theme: Signal<BuilderTheme>,
    /// Loaded custom chrome theme when `builder_theme` is `BuilderTheme::File`.
    pub custom_chrome_theme: Signal<Option<LoadedChromeTheme>>,
    /// Transient in-memory chrome theme preview from the Theme Editor
    /// (`WorkspaceMode::Theme`). Never persisted to `Settings`.
    pub preview_chrome_theme: Signal<Option<LoadedChromeTheme>>,
    /// Parse or I/O error from the last custom chrome theme file load.
    pub chrome_theme_error: Signal<Option<String>>,
    /// The color scheme currently applied.
    pub scheme: Signal<Scheme>,
    /// Whether the scheme is a manual choice (`true`) or follows the OS.
    pub manual_override: Signal<bool>,
    /// The size preset currently applied.
    pub size_preset: Signal<SizePreset>,
    /// Optional custom accent color override (`None` = theme default amber).
    pub accent_color: Signal<Option<Color>>,
    /// Live canvas pasteboard background preference.
    pub canvas_background: Signal<CanvasBackground>,
    /// Default canvas zoom factor (1.0 = 100%).
    pub default_zoom: Signal<f32>,
    /// Whether the canvas pasteboard grid is visible.
    pub grid_visible: Signal<bool>,
    /// Base pasteboard grid spacing in logical pixels (`8..=64`).
    pub grid_spacing: Signal<f32>,
    /// Whether plain scroll wheel zooms the canvas without holding `Cmd`/`Ctrl`.
    pub scroll_wheel_zooms: Signal<bool>,
    /// Whether artboard resize handles snap to presets and project breakpoints.
    pub snap_artboard_resize: Signal<bool>,
    /// Whether on-canvas Design Lint badges are shown over flagged widgets.
    pub lint_badges_visible: Signal<bool>,
    /// Tooltip hover delay in milliseconds (`100..=1500`).
    pub tooltip_delay_ms: Signal<u32>,
    /// Whether Live Preview shows fallback `"Event fired: …"` toasts for unbound events.
    pub preview_fallback_toasts: Signal<bool>,
}

impl LiveAppearance {
    /// Initialize from persisted settings, consulting the OS for `System`.
    pub fn from_settings(settings: &Settings) -> Self {
        let system_dark = ColorScheme::detect().is_dark();
        let (scheme, manual) = settings.appearance.scheme.resolve(system_dark);
        let accent = settings
            .appearance
            .accent_color
            .as_deref()
            .and_then(parse_hex_color);
        let live = Self {
            builder_theme: Signal::new(settings.appearance.builder_theme.clone()),
            custom_chrome_theme: Signal::new(None),
            preview_chrome_theme: Signal::new(None),
            chrome_theme_error: Signal::new(None),
            scheme: Signal::new(scheme),
            manual_override: Signal::new(manual),
            size_preset: Signal::new(settings.appearance.size_preset),
            accent_color: Signal::new(accent),
            canvas_background: Signal::new(settings.appearance.canvas_background.clone()),
            default_zoom: Signal::new(
                settings
                    .editor
                    .default_zoom
                    .clamp(crate::canvas::MIN_ZOOM, crate::canvas::MAX_ZOOM),
            ),
            grid_visible: Signal::new(settings.editor.grid_visible),
            grid_spacing: Signal::new(settings.editor.effective_grid_spacing()),
            scroll_wheel_zooms: Signal::new(settings.editor.scroll_wheel_zooms),
            snap_artboard_resize: Signal::new(settings.editor.snap_artboard_resize),
            lint_badges_visible: Signal::new(settings.editor.lint_badges_visible),
            tooltip_delay_ms: Signal::new(settings.appearance.effective_tooltip_delay_ms()),
            preview_fallback_toasts: Signal::new(settings.editor.preview_fallback_toasts),
        };
        if let BuilderTheme::File(ref path) = settings.appearance.builder_theme
            && !path.trim().is_empty()
        {
            let _ = live.load_chrome_theme_file(path);
        }
        live
    }

    /// Apply a builder chrome theme choice. When `BuilderTheme::File` has a
    /// non-empty path on desktop, loads and parses the theme immediately.
    pub fn set_builder_theme(&self, theme: BuilderTheme) {
        match &theme {
            BuilderTheme::File(path) if !path.trim().is_empty() => {
                let _ = self.load_chrome_theme_file(path);
            }
            _ => {
                self.chrome_theme_error.set(None);
            }
        }
        self.builder_theme.set(theme);
    }

    /// Loads a `.theme.toml` or `.theme.json` file from disk into the live
    /// chrome theme signal. Keeps the previous valid custom theme active if the
    /// file currently fails to parse.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_chrome_theme_file(&self, path: &str) -> Result<String, String> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            self.chrome_theme_error.set(None);
            return Err("No theme file path set".to_string());
        }
        match CustomTheme::from_file(trimmed) {
            Ok(theme) => {
                let label = theme
                    .name()
                    .map(str::to_string)
                    .or_else(|| {
                        std::path::Path::new(trimmed)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| trimmed.to_string());
                let next_rev = self
                    .custom_chrome_theme
                    .get_untracked()
                    .map_or(1, |prev| prev.rev.wrapping_add(1));
                self.custom_chrome_theme.set(Some(LoadedChromeTheme {
                    rev: next_rev,
                    theme,
                }));
                self.chrome_theme_error.set(None);
                Ok(label)
            }
            Err(e) => {
                let msg = e.to_string();
                self.chrome_theme_error.set(Some(msg.clone()));
                Err(msg)
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn load_chrome_theme_file(&self, _path: &str) -> Result<String, String> {
        Err("Loading local theme files is only supported on desktop".to_string())
    }

    /// Sets or clears a transient builder-chrome theme preview without altering
    /// persisted preferences.
    pub fn set_preview_chrome_theme(&self, theme: Option<CustomTheme>) {
        match theme {
            Some(t) => {
                let next_rev = self
                    .preview_chrome_theme
                    .get_untracked()
                    .map_or(1, |prev| prev.rev.wrapping_add(1));
                self.preview_chrome_theme.set(Some(LoadedChromeTheme {
                    rev: next_rev,
                    theme: t,
                }));
            }
            None => {
                if self.preview_chrome_theme.get_untracked().is_some() {
                    self.preview_chrome_theme.set(None);
                }
            }
        }
    }

    /// Parses and applies an in-memory TOML or JSON theme string directly to
    /// the live builder chrome.
    #[allow(dead_code)]
    pub fn load_chrome_theme_str(
        &self,
        content: &str,
        path_hint: Option<&str>,
    ) -> Result<(), String> {
        match CustomTheme::from_str_auto(content, path_hint) {
            Ok(theme) => {
                let next_rev = self
                    .custom_chrome_theme
                    .get_untracked()
                    .map_or(1, |prev| prev.rev.wrapping_add(1));
                self.custom_chrome_theme.set(Some(LoadedChromeTheme {
                    rev: next_rev,
                    theme,
                }));
                self.chrome_theme_error.set(None);
                Ok(())
            }
            Err(e) => {
                let msg = e.to_string();
                self.chrome_theme_error.set(Some(msg.clone()));
                Err(msg)
            }
        }
    }

    /// Apply a scheme preference, resolving `System` against the OS setting.
    pub fn set_scheme(&self, pref: &SchemePreference) {
        let system_dark = ColorScheme::detect().is_dark();
        let (scheme, manual) = pref.resolve(system_dark);
        self.manual_override.set(manual);
        self.scheme.set(scheme);
    }

    /// Apply a size preset.
    pub fn set_size(&self, preset: SizePreset) {
        self.size_preset.set(preset);
    }

    /// Apply an optional custom accent color.
    pub fn set_accent_color(&self, color: Option<Color>) {
        self.accent_color.set(color);
    }

    /// Apply a canvas background preference.
    pub fn set_canvas_background(&self, bg: CanvasBackground) {
        self.canvas_background.set(bg);
    }

    /// Apply a default zoom factor (clamped to the canvas zoom range).
    pub fn set_default_zoom(&self, zoom: f32) {
        self.default_zoom
            .set(zoom.clamp(crate::canvas::MIN_ZOOM, crate::canvas::MAX_ZOOM));
    }

    /// Show or hide the canvas pasteboard grid.
    pub fn set_grid_visible(&self, visible: bool) {
        self.grid_visible.set(visible);
    }

    /// Set the pasteboard grid spacing in logical pixels (`8..=64`).
    pub fn set_grid_spacing(&self, spacing: f32) {
        self.grid_spacing
            .set(spacing.clamp(MIN_GRID_SPACING, MAX_GRID_SPACING));
    }

    /// Toggle whether plain scroll wheel zooms the canvas.
    pub fn set_scroll_wheel_zooms(&self, zooms: bool) {
        self.scroll_wheel_zooms.set(zooms);
    }

    /// Toggle whether artboard resize handles snap to presets and breakpoints.
    pub fn set_snap_artboard_resize(&self, snap: bool) {
        self.snap_artboard_resize.set(snap);
    }

    /// Show or hide on-canvas Design Lint badges.
    pub fn set_lint_badges_visible(&self, visible: bool) {
        self.lint_badges_visible.set(visible);
    }

    /// Set the tooltip hover delay in milliseconds (`100..=1500`).
    pub fn set_tooltip_delay_ms(&self, delay_ms: u32) {
        self.tooltip_delay_ms
            .set(delay_ms.clamp(MIN_TOOLTIP_DELAY_MS, MAX_TOOLTIP_DELAY_MS));
    }

    /// Toggle whether Live Preview shows fallback `"Event fired: …"` toasts.
    pub fn set_preview_fallback_toasts(&self, show: bool) {
        self.preview_fallback_toasts.set(show);
    }

    /// The scheme preference this live state represents, for persisting.
    pub fn to_preference(&self) -> SchemePreference {
        if self.manual_override.get_untracked() {
            SchemePreference::Fixed(self.scheme.get_untracked())
        } else {
            SchemePreference::System
        }
    }
}

/// Parses a `#RRGGBB` or `#RRGGBBAA` hex string into a [`Color`].
pub fn parse_hex_color(hex: &str) -> Option<Color> {
    ColorValue::hex(hex.trim()).to_color()
}

/// Formats a [`Color`] as an uppercase `#RRGGBB` (opaque) or `#RRGGBBAA`
/// (translucent) hex string.
pub fn format_hex_color(color: Color) -> String {
    ColorValue::from_color(color).0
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

/// Default maximum autosave interval (seconds) during continuous editing.
pub const DEFAULT_AUTOSAVE_INTERVAL_SECS: u32 = 60;

/// Minimum allowed autosave interval (seconds).
pub const MIN_AUTOSAVE_INTERVAL_SECS: u32 = 10;

/// Maximum allowed autosave interval (seconds).
pub const MAX_AUTOSAVE_INTERVAL_SECS: u32 = 600;

/// Maximum number of recent projects to remember.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_RECENT_PROJECTS: usize = 10;

/// Minimum allowed version history snapshot retention cap.
pub const MIN_HISTORY_SNAPSHOTS: usize = 5;

/// Default version history snapshot retention cap.
pub const DEFAULT_HISTORY_SNAPSHOTS: usize = 50;

/// Maximum allowed version history snapshot retention cap.
pub const MAX_HISTORY_SNAPSHOTS: usize = 200;

/// Default reverse-DNS bundle identifier prefix for Distribute.
pub const DEFAULT_BUNDLE_ID_PREFIX: &str = "com.example";

/// Default Live Connect target address (`host:port`).
pub const DEFAULT_LIVE_CONNECT_ADDRESS: &str = "localhost:9229";

/// Minimum allowed pasteboard grid spacing in logical pixels.
pub const MIN_GRID_SPACING: f32 = 8.0;

/// Default pasteboard grid spacing in logical pixels.
pub const DEFAULT_GRID_SPACING: f32 = 24.0;

/// Maximum allowed pasteboard grid spacing in logical pixels.
pub const MAX_GRID_SPACING: f32 = 64.0;

/// Minimum allowed tooltip hover delay in milliseconds.
pub const MIN_TOOLTIP_DELAY_MS: u32 = 100;

/// Default tooltip hover delay in milliseconds.
pub const DEFAULT_TOOLTIP_DELAY_MS: u32 = 500;

/// Maximum allowed tooltip hover delay in milliseconds.
pub const MAX_TOOLTIP_DELAY_MS: u32 = 1500;

/// Default age limit (days) for pruning unrecovered crash drafts (`0` = keep forever).
pub const DEFAULT_RECOVERY_RETENTION_DAYS: u32 = 14;

/// Maximum configurable age limit (days) for crash-recovery drafts.
pub const MAX_RECOVERY_RETENTION_DAYS: u32 = 365;

/// Remembered starter theme and canvas dimensions for `File > New Project` (§1.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectTemplateDefaults {
    /// Built-in app theme (Light slot when `appearance_mode == Adaptive`).
    #[serde(default)]
    pub app_theme: AppTheme,

    /// Single vs. Follow-OS Adaptive appearance mode.
    #[serde(default)]
    pub appearance_mode: AppearanceMode,

    /// Paired built-in dark-mode theme when `appearance_mode == Adaptive`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_app_theme: Option<AppTheme>,

    /// High-contrast policy (`BuiltIn` or `Off`; project-specific `Custom` maps to `BuiltIn`).
    #[serde(default, skip_serializing_if = "HighContrastMode::is_default")]
    pub high_contrast_mode: HighContrastMode,

    /// Default initial screen width in logical pixels.
    pub canvas_width: f32,

    /// Default initial screen height in logical pixels.
    pub canvas_height: f32,
}

impl ProjectTemplateDefaults {
    /// Captures the built-in theme and active screen dimensions from `project`.
    pub fn from_project(project: &Project, active_screen: usize) -> Self {
        let screen = project
            .screens
            .get(active_screen)
            .or_else(|| project.screens.first());
        let width = screen
            .map_or(480.0, |s| s.width)
            .clamp(160.0, 4096.0)
            .round();
        let height = screen
            .map_or(720.0, |s| s.height)
            .clamp(160.0, 4096.0)
            .round();
        let app_theme = if project.app_theme == AppTheme::Custom {
            AppTheme::Frosted
        } else {
            project.app_theme.clone()
        };
        let dark_app_theme = project
            .dark_app_theme
            .clone()
            .filter(|t| *t != AppTheme::Custom);
        let high_contrast_mode = match project.high_contrast_mode {
            HighContrastMode::Off => HighContrastMode::Off,
            HighContrastMode::BuiltIn | HighContrastMode::Custom => HighContrastMode::BuiltIn,
        };
        Self {
            app_theme,
            appearance_mode: project.appearance_mode,
            dark_app_theme,
            high_contrast_mode,
            canvas_width: width,
            canvas_height: height,
        }
    }

    /// Applies the remembered theme and canvas dimensions to a fresh project.
    pub fn apply_to(&self, project: &mut Project) {
        if self.app_theme != AppTheme::Custom {
            project.app_theme = self.app_theme.clone();
        }
        project.appearance_mode = self.appearance_mode;
        project.dark_app_theme = match self.appearance_mode {
            AppearanceMode::Adaptive => self
                .dark_app_theme
                .clone()
                .filter(|t| *t != AppTheme::Custom)
                .or(Some(AppTheme::Obsidian)),
            AppearanceMode::Single => None,
        };
        project.high_contrast_mode = match self.high_contrast_mode {
            HighContrastMode::Off => HighContrastMode::Off,
            HighContrastMode::BuiltIn | HighContrastMode::Custom => HighContrastMode::BuiltIn,
        };
        let w = self.canvas_width.clamp(160.0, 4096.0).round();
        let h = self.canvas_height.clamp(160.0, 4096.0).round();
        if let Some(screen) = project.screens.first_mut() {
            screen.width = w;
            screen.height = h;
        }
    }

    /// Short human-readable summary shown in Preferences (e.g. `"Obsidian · 1280×800"`).
    pub fn summary(&self) -> String {
        let theme_part = match self.appearance_mode {
            AppearanceMode::Adaptive => {
                let dark = self
                    .dark_app_theme
                    .as_ref()
                    .map_or(AppTheme::Obsidian.name(), AppTheme::name);
                format!("{} / {dark}", self.app_theme.name())
            }
            AppearanceMode::Single => self.app_theme.name().to_string(),
        };
        format!(
            "{theme_part} \u{00B7} {}\u{00D7}{}",
            self.canvas_width.round() as i32,
            self.canvas_height.round() as i32
        )
    }
}

/// Project-related settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSettings {
    /// Default directory for new projects.
    #[serde(default = "default_save_dir")]
    pub default_save_dir: String,

    /// Optional default parent directory for exported Rust crates. Empty means
    /// derive from the current project directory (or `default_save_dir`).
    #[serde(default)]
    pub default_export_dir: String,

    /// Whether to show the Welcome screen when the builder launches.
    #[serde(default = "default_true")]
    pub show_welcome_on_startup: bool,

    /// Whether to automatically reopen the most recent project on desktop launch
    /// (skipped when a CLI path is passed or crash-recovery drafts exist).
    #[serde(default)]
    pub reopen_last_project: bool,

    /// Whether `New Project` inherits the last-used built-in theme and canvas size (§1.7).
    #[serde(default = "default_true")]
    pub remember_project_template: bool,

    /// Last-used built-in theme and screen dimensions applied to new projects (§1.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_project_template: Option<ProjectTemplateDefaults>,

    /// Whether the Export Crate dialog defaults to co-locating `<slug>.lumina`
    /// inside the exported Cargo crate when exporting an unsaved project.
    #[serde(default = "default_true")]
    pub save_project_in_crate_default: bool,

    /// Whether saving a `.lumina` file automatically writes a Version History snapshot.
    #[serde(default = "default_true")]
    pub version_history_enabled: bool,

    /// Maximum Version History snapshots retained per project (`5..=200`).
    #[serde(default = "default_max_history_snapshots")]
    pub max_history_snapshots: usize,

    /// Default reverse-DNS organization prefix used for Distribute bundle IDs
    /// (e.g. `"com.example"` → `"com.example.my-app"`).
    #[serde(default = "default_bundle_id_prefix")]
    pub default_bundle_id_prefix: String,

    /// Default author name(s) seeded in Distribute for new projects.
    #[serde(default)]
    pub default_author: String,

    /// Default macOS code-signing identity (e.g. `"Developer ID Application: …"`).
    #[serde(default)]
    pub default_macos_signing_identity: String,

    /// Default Apple ID email used for macOS notarization.
    #[serde(default)]
    pub default_macos_apple_id: String,

    /// Default Apple Developer Team ID used for macOS notarization.
    #[serde(default)]
    pub default_macos_team_id: String,

    /// Default App Store Connect API Key ID used for macOS notarization.
    #[serde(default)]
    pub default_macos_api_key_id: String,

    /// Default App Store Connect API Issuer UUID used for macOS notarization.
    #[serde(default)]
    pub default_macos_api_issuer: String,

    /// Default Authenticode timestamp server URL for Windows signing.
    #[serde(default)]
    pub default_windows_timestamp_url: String,

    /// Default WebSocket address (`host:port`) seeded in Live Connect.
    #[serde(default = "default_live_connect_address")]
    pub default_live_connect_address: String,

    /// Default file format (`TOML` or `JSON`) for newly customized project themes.
    #[serde(default)]
    pub default_theme_format: ThemeFileFormat,

    /// Age limit (in days) after which unrecovered crash drafts are pruned on
    /// startup (`0` disables automatic pruning).
    #[serde(default = "default_recovery_retention_days")]
    pub recovery_retention_days: u32,

    /// Recently opened projects, most-recent first. Capped at
    /// [`MAX_RECENT_PROJECTS`]; older entries are dropped on insert.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_projects: Vec<RecentProject>,

    /// Whether background crash-recovery drafts are written automatically.
    #[serde(default = "default_true")]
    pub autosave_enabled: bool,

    /// Maximum interval (seconds) between autosave drafts during continuous
    /// editing. Drafts also flush ~5 seconds after edits settle.
    #[serde(default = "default_autosave_interval_secs")]
    pub autosave_interval_secs: u32,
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
    #[cfg(not(target_arch = "wasm32"))]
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
    #[cfg(not(target_arch = "wasm32"))]
    pub fn forget_recent(&mut self, path: &str) {
        self.recent_projects.retain(|r| r.path != path);
    }

    /// Clears all recent project entries.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn clear_recent(&mut self) {
        self.recent_projects.clear();
    }

    /// Returns the autosave interval clamped to the supported `[10, 600]` s range.
    pub fn effective_autosave_interval_secs(&self) -> u32 {
        self.autosave_interval_secs
            .clamp(MIN_AUTOSAVE_INTERVAL_SECS, MAX_AUTOSAVE_INTERVAL_SECS)
    }

    /// Returns the snapshot retention cap clamped to `[5, 200]`.
    pub fn effective_max_history_snapshots(&self) -> usize {
        self.max_history_snapshots
            .clamp(MIN_HISTORY_SNAPSHOTS, MAX_HISTORY_SNAPSHOTS)
    }

    /// Returns the recovery draft retention cap in days (`0` = keep forever).
    pub fn effective_recovery_retention_days(&self) -> u32 {
        self.recovery_retention_days
            .min(MAX_RECOVERY_RETENTION_DAYS)
    }

    /// Returns the cleaned reverse-DNS bundle ID prefix, falling back to `com.example`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn effective_bundle_id_prefix(&self) -> &str {
        let trimmed = self.default_bundle_id_prefix.trim().trim_matches('.');
        if trimmed.is_empty() {
            DEFAULT_BUNDLE_ID_PREFIX
        } else {
            trimmed
        }
    }

    /// Returns the trimmed default Live Connect address, falling back to `localhost:9229`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn effective_live_connect_address(&self) -> &str {
        let trimmed = self.default_live_connect_address.trim();
        if trimmed.is_empty() {
            DEFAULT_LIVE_CONNECT_ADDRESS
        } else {
            trimmed
        }
    }

    /// Records `project`'s built-in theme and active screen dimensions as the
    /// starter template for future new projects when `remember_project_template`
    /// is enabled. Returns `true` if the stored template changed.
    pub fn record_project_template(&mut self, project: &Project, active_screen: usize) -> bool {
        if !self.remember_project_template {
            return false;
        }
        let next = Some(ProjectTemplateDefaults::from_project(
            project,
            active_screen,
        ));
        if self.last_project_template == next {
            return false;
        }
        self.last_project_template = next;
        true
    }

    /// Clears any remembered new-project template defaults.
    pub fn clear_project_template(&mut self) {
        self.last_project_template = None;
    }
}

fn default_autosave_interval_secs() -> u32 {
    DEFAULT_AUTOSAVE_INTERVAL_SECS
}

fn default_max_history_snapshots() -> usize {
    DEFAULT_HISTORY_SNAPSHOTS
}

fn default_bundle_id_prefix() -> String {
    DEFAULT_BUNDLE_ID_PREFIX.to_string()
}

fn default_live_connect_address() -> String {
    DEFAULT_LIVE_CONNECT_ADDRESS.to_string()
}

fn default_recovery_retention_days() -> u32 {
    DEFAULT_RECOVERY_RETENTION_DAYS
}

/// Returns the current Unix timestamp in seconds, or `0` on systems where
/// the clock is somehow before 1970 (only possible on misconfigured devices).
#[cfg(not(target_arch = "wasm32"))]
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
        path.to_string_lossy().into_owned()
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
            default_export_dir: String::new(),
            show_welcome_on_startup: true,
            reopen_last_project: false,
            remember_project_template: true,
            last_project_template: None,
            save_project_in_crate_default: true,
            version_history_enabled: true,
            max_history_snapshots: default_max_history_snapshots(),
            default_bundle_id_prefix: default_bundle_id_prefix(),
            default_author: String::new(),
            default_macos_signing_identity: String::new(),
            default_macos_apple_id: String::new(),
            default_macos_team_id: String::new(),
            default_macos_api_key_id: String::new(),
            default_macos_api_issuer: String::new(),
            default_windows_timestamp_url: String::new(),
            default_live_connect_address: default_live_connect_address(),
            default_theme_format: ThemeFileFormat::Toml,
            recovery_retention_days: default_recovery_retention_days(),
            recent_projects: Vec::new(),
            autosave_enabled: true,
            autosave_interval_secs: default_autosave_interval_secs(),
        }
    }
}

// =============================================================================
// Editor
// =============================================================================

/// Editor / canvas settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSettings {
    /// Whether the pasteboard grid is visible on the canvas.
    #[serde(default = "default_true")]
    pub grid_visible: bool,

    /// Base pasteboard grid spacing in logical pixels (`8..=64`).
    #[serde(default = "default_grid_spacing")]
    pub grid_spacing: f32,

    /// Whether plain scroll wheel zooms the canvas without holding `Cmd`/`Ctrl`.
    #[serde(default)]
    pub scroll_wheel_zooms: bool,

    /// Whether artboard resize handles snap to device presets and project breakpoints.
    #[serde(default = "default_true")]
    pub snap_artboard_resize: bool,

    /// Default zoom level (1.0 = 100%).
    #[serde(default = "default_zoom")]
    pub default_zoom: f32,

    /// Whether on-canvas Design Lint warning/error badges are overlaid on
    /// flagged widgets. Disabling hides only the canvas overlay — the Design
    /// Lint drawer, status-bar pill, Inspector contrast readout, and Export
    /// Gate stay active.
    #[serde(default = "default_true")]
    pub lint_badges_visible: bool,

    /// Default WCAG conformance level (`AA` or `AAA`) for Accessibility Audit reports.
    #[serde(default)]
    pub default_wcag_level: crate::a11y_audit::WcagLevel,

    /// Whether Live Preview shows fallback `"Event fired: …"` toasts for named
    /// events that have no explicit toast reaction.
    #[serde(default = "default_true")]
    pub preview_fallback_toasts: bool,

    /// Workspace views whose on-demand guide popover has been opened at least
    /// once (canonical keys from [`WorkspaceMode::key`]). Empty by default so
    /// the toolbar `Guide` button shows an unread indicator dot until each
    /// view's guide has been visited.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_view_guides: Vec<String>,
}

impl EditorSettings {
    /// Returns the pasteboard grid spacing clamped to `[8, 64]` logical px.
    pub fn effective_grid_spacing(&self) -> f32 {
        self.grid_spacing.clamp(MIN_GRID_SPACING, MAX_GRID_SPACING)
    }
    /// Returns `true` when the user has already opened the guide for `mode`.
    pub fn is_view_guide_seen(&self, mode: WorkspaceMode) -> bool {
        let key = mode.key();
        self.seen_view_guides.iter().any(|k| k == key)
    }

    /// Marks the guide for `mode` as seen. Returns `true` if it was newly added.
    pub fn mark_view_guide_seen(&mut self, mode: WorkspaceMode) -> bool {
        let key = mode.key();
        if self.seen_view_guides.iter().any(|k| k == key) {
            return false;
        }
        self.seen_view_guides.push(key.to_string());
        true
    }

    /// Clears all seen view-guide markers so unread indicators reappear.
    pub fn reset_seen_view_guides(&mut self) {
        self.seen_view_guides.clear();
    }

    /// Number of workspace view guides the user has opened at least once (`0..=5`).
    pub fn seen_view_guide_count(&self) -> usize {
        WorkspaceMode::ALL
            .iter()
            .filter(|&&m| self.is_view_guide_seen(m))
            .count()
    }
}

fn default_true() -> bool {
    true
}

fn default_grid_spacing() -> f32 {
    DEFAULT_GRID_SPACING
}

fn default_zoom() -> f32 {
    1.0
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            grid_visible: true,
            grid_spacing: DEFAULT_GRID_SPACING,
            scroll_wheel_zooms: false,
            snap_artboard_resize: true,
            default_zoom: 1.0,
            lint_badges_visible: true,
            default_wcag_level: crate::a11y_audit::WcagLevel::Aa,
            preview_fallback_toasts: true,
            seen_view_guides: Vec::new(),
        }
    }
}

// =============================================================================
// Load / Save
// =============================================================================

impl Settings {
    /// Load settings from disk (desktop) or browser `localStorage` (web).
    /// Returns defaults on any error (missing storage, parse error, permissions).
    pub fn load() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let Some(window) = web_sys::window() else {
                return Self::default();
            };
            let Ok(Some(storage)) = window.local_storage() else {
                return Self::default();
            };
            let Ok(Some(json)) = storage.get_item(WEB_SETTINGS_KEY) else {
                return Self::default();
            };
            serde_json::from_str(&json).unwrap_or_default()
        }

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

    /// Save settings to disk (desktop) or browser `localStorage` (web).
    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(target_arch = "wasm32")]
        {
            let Some(window) = web_sys::window() else {
                return Ok(());
            };
            let Ok(Some(storage)) = window.local_storage() else {
                return Ok(());
            };
            let json = serde_json::to_string(self)?;
            storage
                .set_item(WEB_SETTINGS_KEY, &json)
                .map_err(|e| format!("failed to persist settings to localStorage: {e:?}"))?;
            Ok(())
        }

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

/// Key used to persist [`Settings`] in browser `localStorage` on `wasm32`.
#[cfg(target_arch = "wasm32")]
const WEB_SETTINGS_KEY: &str = "lumina_builder.settings.v1";

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static TEST_CONFIG_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Overrides [`config_dir`] for the current test thread so tests that exercise
/// settings or recent-project persistence never touch the user's real config.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn set_test_config_dir(dir: Option<PathBuf>) -> Option<PathBuf> {
    TEST_CONFIG_DIR.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), dir))
}

/// Returns the platform config directory for Lumina Builder (`settings.json`, `keybindings.json`).
#[cfg(not(target_arch = "wasm32"))]
pub fn config_dir() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_CONFIG_DIR.with(|slot| slot.borrow().clone()) {
            return dir;
        }
        std::env::temp_dir().join(format!("lumina-builder-test-config-{}", std::process::id()))
    }
    #[cfg(not(test))]
    {
        let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        path.push("lumina-builder");
        path
    }
}

/// Returns the path to `settings.json` inside the platform config directory.
#[cfg(not(target_arch = "wasm32"))]
fn config_path() -> PathBuf {
    config_dir().join("settings.json")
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
        assert!((s.editor.grid_spacing - DEFAULT_GRID_SPACING).abs() < f32::EPSILON);
        assert!(!s.editor.scroll_wheel_zooms);
        assert!(s.editor.snap_artboard_resize);
        assert!((s.editor.default_zoom - 1.0).abs() < f32::EPSILON);
        assert_eq!(
            s.editor.default_wcag_level,
            crate::a11y_audit::WcagLevel::Aa
        );
        assert!(s.project.autosave_enabled);
        assert_eq!(s.project.autosave_interval_secs, 60);
        assert_eq!(s.project.effective_autosave_interval_secs(), 60);
        assert!(s.project.version_history_enabled);
        assert_eq!(s.project.effective_max_history_snapshots(), 50);
        assert_eq!(s.project.effective_bundle_id_prefix(), "com.example");
        assert_eq!(s.project.effective_live_connect_address(), "localhost:9229");
    }

    #[test]
    fn legacy_settings_json_defaults_autosave_fields() {
        let json = r#"{"version":1,"project":{"show_welcome_on_startup":false}}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(!s.project.show_welcome_on_startup);
        assert!(s.project.autosave_enabled);
        assert_eq!(s.project.autosave_interval_secs, 60);
    }

    #[test]
    fn scheme_preference_default_is_system() {
        assert!(matches!(
            SchemePreference::default(),
            SchemePreference::System
        ));
    }

    #[test]
    fn resolve_system_follows_os() {
        assert_eq!(
            SchemePreference::System.resolve(true),
            (Scheme::Dark, false)
        );
        assert_eq!(
            SchemePreference::System.resolve(false),
            (Scheme::Light, false)
        );
    }

    #[test]
    fn resolve_fixed_is_manual() {
        for scheme in [
            Scheme::Light,
            Scheme::Dark,
            Scheme::TrueBlack,
            Scheme::HighContrast,
        ] {
            assert_eq!(
                SchemePreference::Fixed(scheme).resolve(true),
                (scheme, true)
            );
            assert_eq!(
                SchemePreference::Fixed(scheme).resolve(false),
                (scheme, true)
            );
        }
    }

    #[test]
    fn live_appearance_to_preference() {
        let mut settings = Settings::default();
        settings.appearance.scheme = SchemePreference::Fixed(Scheme::TrueBlack);
        settings.appearance.size_preset = SizePreset::Default;
        let live = LiveAppearance::from_settings(&settings);
        assert_eq!(
            live.to_preference(),
            SchemePreference::Fixed(Scheme::TrueBlack)
        );

        live.manual_override.set(false);
        assert_eq!(live.to_preference(), SchemePreference::System);
    }

    #[test]
    fn live_appearance_set_scheme_fixed() {
        let live = LiveAppearance::from_settings(&Settings::default());
        live.set_scheme(&SchemePreference::Fixed(Scheme::HighContrast));
        assert_eq!(live.scheme.get_untracked(), Scheme::HighContrast);
        assert!(live.manual_override.get_untracked());

        live.set_size(SizePreset::Large);
        assert_eq!(live.size_preset.get_untracked(), SizePreset::Large);

        live.set_accent_color(parse_hex_color("#3B82F6"));
        assert!(live.accent_color.get_untracked().is_some());
        live.set_accent_color(None);
        assert!(live.accent_color.get_untracked().is_none());

        live.set_canvas_background(CanvasBackground::SystemWindow);
        assert_eq!(
            live.canvas_background.get_untracked(),
            CanvasBackground::SystemWindow
        );

        live.set_default_zoom(1.5);
        assert!((live.default_zoom.get_untracked() - 1.5).abs() < f32::EPSILON);

        assert!(live.lint_badges_visible.get_untracked());
        live.set_lint_badges_visible(false);
        assert!(!live.lint_badges_visible.get_untracked());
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
        assert!(s.editor.snap_artboard_resize);
        // Legacy removed fields (`snap_to_grid`, `rulers_visible`, `pan_inertia`)
        // are ignored gracefully on deserialize.
        let legacy_json = r#"{"version":1,"editor":{"snap_to_grid":false,"rulers_visible":false,"pan_inertia":false}}"#;
        let legacy: Settings = serde_json::from_str(legacy_json).unwrap();
        assert!(legacy.editor.grid_visible);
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
                scroll_wheel_zooms: true,
                snap_artboard_resize: false,
                default_zoom: 1.5,
                lint_badges_visible: false,
                default_wcag_level: crate::a11y_audit::WcagLevel::Aaa,
                preview_fallback_toasts: false,
                seen_view_guides: vec!["theme".to_string()],
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&original).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(!restored.editor.grid_visible);
        assert!((restored.editor.grid_spacing - 16.0).abs() < f32::EPSILON);
        assert!(restored.editor.scroll_wheel_zooms);
        assert!(!restored.editor.snap_artboard_resize);
        assert!((restored.editor.default_zoom - 1.5).abs() < f32::EPSILON);
        assert!(!restored.editor.lint_badges_visible);
        assert_eq!(
            restored.editor.default_wcag_level,
            crate::a11y_audit::WcagLevel::Aaa
        );
        assert!(!restored.editor.preview_fallback_toasts);
    }

    #[test]
    fn layout_settings_roundtrip_and_clamp() {
        let mut s = Settings::default();
        s.layout.window_maximized = false;
        s.layout.window_width = 1600;
        s.layout.window_height = 960;
        s.layout.outer_ratio = 0.25;
        s.layout.inner_ratio = 0.70;
        s.layout.lint_drawer_height = 280.0;
        let json = serde_json::to_string(&s).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(!restored.layout.window_maximized);
        assert_eq!(restored.layout.window_width, 1600);
        assert_eq!(restored.layout.window_height, 960);
        assert!((restored.layout.outer_ratio - 0.25).abs() < f32::EPSILON);

        let extreme = LayoutSettings {
            window_width: 10,
            window_height: 10,
            outer_ratio: 0.99,
            inner_ratio: 0.01,
            ..Default::default()
        }
        .clamped();
        assert_eq!(extreme.window_width, 800);
        assert_eq!(extreme.window_height, 500);
        assert!((extreme.outer_ratio - 0.40).abs() < f32::EPSILON);
        assert!((extreme.inner_ratio - 0.45).abs() < f32::EPSILON);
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

    /// The recent-projects list is maintained only on desktop — the web build
    /// has no path to reopen — so `touch_recent` and friends carry that cfg,
    /// and their tests carry it too.
    #[cfg(not(target_arch = "wasm32"))]
    mod recent_projects {
        use crate::preferences::{MAX_RECENT_PROJECTS, ProjectSettings, Settings};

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

    #[test]
    fn builder_theme_selector_and_serde_roundtrip() {
        let labels = BuilderTheme::selector_labels();
        assert_eq!(labels.len(), BuilderTheme::BUILTINS.len() + 2);
        assert_eq!(BuilderTheme::Studio.to_index(), 0);
        assert_eq!(BuilderTheme::from_index(0, ""), BuilderTheme::Studio);

        for (i, &(id, _)) in BuilderTheme::BUILTINS.iter().enumerate() {
            let bt = BuilderTheme::Builtin(id.to_string());
            assert_eq!(bt.to_index(), i + 1);
            assert_eq!(BuilderTheme::from_index(i + 1, ""), bt);
        }

        let file_bt = BuilderTheme::File("/tmp/my.theme.toml".to_string());
        assert_eq!(file_bt.to_index(), BuilderTheme::CUSTOM_FILE_INDEX);
        assert_eq!(
            BuilderTheme::from_index(BuilderTheme::CUSTOM_FILE_INDEX, "/tmp/my.theme.toml"),
            file_bt
        );

        let s = Settings {
            appearance: AppearanceSettings {
                builder_theme: file_bt.clone(),
                ..Default::default()
            },
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.appearance.builder_theme, file_bt);
    }

    #[test]
    fn live_chrome_theme_str_preserves_last_valid_on_parse_error() {
        let live = LiveAppearance::from_settings(&Settings::default());
        let valid = r##"
name = "Amber Studio"
base = "obsidian"
[colors]
primary = "#F1CF88"
"##;
        assert!(
            live.load_chrome_theme_str(valid, Some("amber.toml"))
                .is_ok()
        );
        assert_eq!(
            live.custom_chrome_theme
                .get_untracked()
                .and_then(|t| t.theme.name().map(str::to_string)),
            Some("Amber Studio".to_string())
        );
        assert!(live.chrome_theme_error.get_untracked().is_none());

        assert!(live.load_chrome_theme_str("{{{ broken toml", None).is_err());
        assert!(live.chrome_theme_error.get_untracked().is_some());
        // Previous valid theme stays active so the running UI never breaks mid-edit.
        assert_eq!(
            live.custom_chrome_theme
                .get_untracked()
                .and_then(|t| t.theme.name().map(str::to_string)),
            Some("Amber Studio".to_string())
        );
    }

    #[test]
    fn view_guide_settings_seen_and_roundtrip() {
        let mut s = Settings::default();
        assert_eq!(s.editor.seen_view_guide_count(), 0);
        for mode in WorkspaceMode::ALL {
            assert!(!s.editor.is_view_guide_seen(mode));
        }

        assert!(s.editor.mark_view_guide_seen(WorkspaceMode::Theme));
        assert!(!s.editor.mark_view_guide_seen(WorkspaceMode::Theme));
        assert!(s.editor.is_view_guide_seen(WorkspaceMode::Theme));
        assert_eq!(s.editor.seen_view_guides.len(), 1);
        assert_eq!(s.editor.seen_view_guide_count(), 1);

        let json = serde_json::to_string(&s).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(restored.editor.is_view_guide_seen(WorkspaceMode::Theme));
        assert!(!restored.editor.is_view_guide_seen(WorkspaceMode::Screens));

        s.editor.reset_seen_view_guides();
        assert_eq!(s.editor.seen_view_guide_count(), 0);

        // Legacy settings JSON without `seen_view_guides` (or with old
        // `hidden_view_guides`) deserializes cleanly with none seen.
        let legacy: Settings =
            serde_json::from_str(r#"{"version":1,"editor":{"hidden_view_guides":["screens"]}}"#)
                .unwrap();
        assert_eq!(legacy.editor.seen_view_guide_count(), 0);
    }
}
