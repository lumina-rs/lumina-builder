//! Top-level project document, app themes, export/ship settings, and cross-screen queries.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::{
    Artboard, ComponentDef, ComponentId, ConfirmationGuard, CustomPreset, DEFAULT_ARTBOARD_GAP,
    DEVICE_PRESETS, EventAction, KeyboardShortcut, MaterialDef, NavMode, NavTransitionKind,
    ProjectBreakpoints, ReactionLint, ReactionLintSeverity, Screen, ScreenPresentation,
    ShortcutModifier, ToastReaction, Widget, WidgetNode, default_artboard_gap, default_true,
    is_default_artboard_gap, is_destructive_event_name, is_false, is_true,
    materialize_component_instance,
};

// =============================================================================
// App Theme
// =============================================================================

/// The theme used to render canvas content (the user's app, not the builder chrome).
///
/// Controls how widgets on the canvas look — a button renders in the project's
/// chosen `lumina-ui` theme, not the builder's Studio theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    /// Frosted — light mode with glassmorphism effects.
    #[default]
    Frosted,
    /// Obsidian — dark mode with vibrancy and depth.
    Obsidian,
    /// Glass Light — light mode with measured backdrop-blurred glass surfaces.
    GlassLight,
    /// Glass Dark — dark mode with measured backdrop-blurred glass surfaces.
    GlassDark,
    /// Default — clean, neutral light baseline theme.
    Default,
    /// Ember — warm dark mode with tonal depth and amber accent.
    Ember,
    /// Solstice — deep indigo dark mode with sharp geometric borders.
    Solstice,
    /// Aqua — glossy blue gel controls over pinstriped light gray.
    Aqua,
    /// Aqua Graphite — desaturated graphite variant of Aqua.
    AquaGraphite,
    /// Vista — Aero glass chrome over two-tone glossy light controls.
    Vista,
    /// Vista Graphite — slate-tinted graphite variant of Vista.
    VistaGraphite,
    /// Windows 11 Light — Fluent 2 / WinUI 3 light control language.
    Win11Light,
    /// Windows 11 Dark — Fluent 2 / WinUI 3 dark control language.
    Win11Dark,
    /// Breeze Light — KDE Plasma's flat light control language.
    BreezeLight,
    /// Breeze Dark — KDE Plasma's flat dark control language.
    BreezeDark,
    /// Adwaita Light — GNOME / libadwaita's tonal light control language.
    AdwaitaLight,
    /// Adwaita Dark — GNOME / libadwaita's tonal dark control language.
    AdwaitaDark,
    /// High Contrast — light WCAG AAA (7:1+) accessible theme.
    HighContrast,
    /// High Contrast Dark — dark WCAG AAA (7:1+) accessible theme.
    HighContrastDark,
    /// Custom theme loaded from a `.theme.toml` or `.theme.json` file stored on
    /// [`Project::custom_theme`].
    Custom,
}

/// How the exported app responds to OS light/dark appearance preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    /// Fixed to a single theme (ignores OS light/dark preference and pins the
    /// renderer's `ColorScheme` override to match).
    #[default]
    Single,
    /// Follows OS light/dark preference using paired Light and Dark themes
    /// (`ThemeContext::new(light, dark)`).
    Adaptive,
}

/// How the exported app responds when the user enables OS Increased / High Contrast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighContrastMode {
    /// Automatically switches to `lumina_ui`'s built-in WCAG AAA
    /// `HighContrastTheme` (light/dark matching the app's appearance mode) via
    /// `ThemeContext::with_high_contrast`.
    #[default]
    BuiltIn,
    /// Uses custom authored high-contrast theme(s) stored on
    /// [`Project::high_contrast_theme`] via `ThemeContext::with_high_contrast`.
    Custom,
    /// Keeps the app's regular theme under OS Increased Contrast (emits bare
    /// `ThemeContext::new(...)` without a high-contrast override).
    Off,
}

impl HighContrastMode {
    /// Returns `true` when set to the default ([`Self::BuiltIn`]) so clean
    /// project files omit `high_contrast_mode`.
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::BuiltIn)
    }
}

/// Serialization format of a custom theme file embedded in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeFileFormat {
    /// TOML document (`.theme.toml` / `.toml`).
    #[default]
    Toml,
    /// JSON document (`.theme.json` / `.json`).
    Json,
}

impl ThemeFileFormat {
    /// File extension without leading dot (`"toml"` or `"json"`).
    pub const fn ext(self) -> &'static str {
        match self {
            Self::Toml => "toml",
            Self::Json => "json",
        }
    }

    /// Relative path written inside an exported Cargo crate (`src/theme.*`).
    pub const fn export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme.toml",
            Self::Json => "src/theme.json",
        }
    }

    /// Relative path for a paired dark companion theme (`src/theme_dark.*`).
    pub const fn dark_export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme_dark.toml",
            Self::Json => "src/theme_dark.json",
        }
    }

    /// File name included from `src/main.rs` via `include_str!(...)`.
    pub const fn include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme.toml",
            Self::Json => "theme.json",
        }
    }

    /// Companion dark file name included from `src/main.rs` via `include_str!(...)`.
    pub const fn dark_include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme_dark.toml",
            Self::Json => "theme_dark.json",
        }
    }

    /// Relative path for a custom high-contrast theme (`src/theme_hc.*`).
    pub const fn hc_export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme_hc.toml",
            Self::Json => "src/theme_hc.json",
        }
    }

    /// Relative path for a paired dark high-contrast companion (`src/theme_hc_dark.*`).
    pub const fn hc_dark_export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme_hc_dark.toml",
            Self::Json => "src/theme_hc_dark.json",
        }
    }

    /// High-contrast file name included from `src/main.rs` via `include_str!(...)`.
    pub const fn hc_include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme_hc.toml",
            Self::Json => "theme_hc.json",
        }
    }

    /// Paired dark high-contrast file name included from `src/main.rs` via `include_str!(...)`.
    pub const fn hc_dark_include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme_hc_dark.toml",
            Self::Json => "theme_hc_dark.json",
        }
    }

    /// Infers format from a path extension or content prefix.
    pub fn detect(content: &str, path_hint: Option<&str>) -> Self {
        let is_json = path_hint
            .and_then(|p| p.rsplit('.').next())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            || content.trim_start().starts_with('{');
        if is_json { Self::Json } else { Self::Toml }
    }
}

/// A custom `.theme.toml` or `.theme.json` theme stored inside a project file.
///
/// Storing the authored source text preserves sparse `base = "..."` inheritance,
/// `$palette`/`$material` references, comments, and `Project: PartialEq` while
/// exporting cleanly as `src/theme.toml` or `src/theme.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCustomTheme {
    /// Display name shown in the status bar picker.
    pub name: String,
    /// Whether [`source`](Self::source) is TOML or JSON.
    #[serde(default)]
    pub format: ThemeFileFormat,
    /// Raw TOML or JSON theme document (primary theme, or Light pole when paired).
    pub source: String,
    /// Optional paired dark-mode TOML or JSON document. When present, exported
    /// crates bundle both `src/theme.*` and `src/theme_dark.*` and wire them
    /// into `ThemeContext::new(light, dark)` so the app follows the OS scheme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_source: Option<String>,
}

impl AppTheme {
    /// All built-in app themes, in display order.
    pub const ALL: &'static [AppTheme] = &[
        AppTheme::Frosted,
        AppTheme::Obsidian,
        AppTheme::GlassLight,
        AppTheme::GlassDark,
        AppTheme::Default,
        AppTheme::Ember,
        AppTheme::Solstice,
        AppTheme::Aqua,
        AppTheme::AquaGraphite,
        AppTheme::Vista,
        AppTheme::VistaGraphite,
        AppTheme::Win11Light,
        AppTheme::Win11Dark,
        AppTheme::BreezeLight,
        AppTheme::BreezeDark,
        AppTheme::AdwaitaLight,
        AppTheme::AdwaitaDark,
        AppTheme::HighContrast,
        AppTheme::HighContrastDark,
    ];

    /// Human-readable name for display.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Obsidian => "Obsidian",
            Self::GlassLight => "Glass Light",
            Self::GlassDark => "Glass Dark",
            Self::Default => "Default",
            Self::Ember => "Ember",
            Self::Solstice => "Solstice",
            Self::Aqua => "Aqua",
            Self::AquaGraphite => "Aqua Graphite",
            Self::Vista => "Vista",
            Self::VistaGraphite => "Vista Graphite",
            Self::Win11Light => "Windows 11 Light",
            Self::Win11Dark => "Windows 11 Dark",
            Self::BreezeLight => "Breeze Light",
            Self::BreezeDark => "Breeze Dark",
            Self::AdwaitaLight => "Adwaita Light",
            Self::AdwaitaDark => "Adwaita Dark",
            Self::HighContrast => "High Contrast",
            Self::HighContrastDark => "High Contrast Dark",
            Self::Custom => "Custom Theme",
        }
    }

    /// Index into [`ALL`] (or `ALL.len()` for [`Custom`](Self::Custom)).
    pub fn index(&self) -> usize {
        match self {
            Self::Custom => Self::ALL.len(),
            other => Self::ALL.iter().position(|t| t == other).unwrap_or(0),
        }
    }

    /// The light/dark color scheme corresponding to this app theme.
    pub const fn color_scheme(&self) -> lumina::ColorScheme {
        match self {
            Self::Obsidian
            | Self::GlassDark
            | Self::Ember
            | Self::Solstice
            | Self::Win11Dark
            | Self::BreezeDark
            | Self::AdwaitaDark
            | Self::HighContrastDark => lumina::ColorScheme::Dark,
            Self::Frosted
            | Self::GlassLight
            | Self::Default
            | Self::Aqua
            | Self::AquaGraphite
            | Self::Vista
            | Self::VistaGraphite
            | Self::Win11Light
            | Self::BreezeLight
            | Self::AdwaitaLight
            | Self::HighContrast
            | Self::Custom => lumina::ColorScheme::Light,
        }
    }

    /// Creates an `AppTheme` from an index into [`ALL`].
    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).cloned().unwrap_or_default()
    }

    /// Creates an `AppTheme` from a status-bar picker index, accepting index
    /// `ALL.len()` as [`AppTheme::Custom`] when `has_custom` is true.
    pub fn from_picker_index(i: usize, has_custom: bool) -> Self {
        if has_custom && i == Self::ALL.len() {
            Self::Custom
        } else {
            Self::from_index(i)
        }
    }

    /// Natural dark-mode built-in companion for this theme.
    pub fn default_dark_companion(&self) -> Self {
        match self {
            Self::GlassLight => Self::GlassDark,
            Self::Win11Light => Self::Win11Dark,
            Self::BreezeLight => Self::BreezeDark,
            Self::AdwaitaLight => Self::AdwaitaDark,
            Self::HighContrast => Self::HighContrastDark,
            Self::Obsidian
            | Self::GlassDark
            | Self::Ember
            | Self::Solstice
            | Self::Win11Dark
            | Self::BreezeDark
            | Self::AdwaitaDark
            | Self::HighContrastDark => self.clone(),
            _ => Self::Obsidian,
        }
    }

    /// Natural light-mode built-in companion for this theme.
    pub fn default_light_companion(&self) -> Self {
        match self {
            Self::GlassDark => Self::GlassLight,
            Self::Win11Dark => Self::Win11Light,
            Self::BreezeDark => Self::BreezeLight,
            Self::AdwaitaDark => Self::AdwaitaLight,
            Self::HighContrastDark => Self::HighContrast,
            Self::Frosted
            | Self::GlassLight
            | Self::Default
            | Self::Aqua
            | Self::AquaGraphite
            | Self::Vista
            | Self::VistaGraphite
            | Self::Win11Light
            | Self::BreezeLight
            | Self::AdwaitaLight
            | Self::HighContrast => self.clone(),
            _ => Self::Frosted,
        }
    }
}

// =============================================================================
// Project
// =============================================================================

/// Controls when closing a window exits the exported desktop application.
///
/// Maps 1:1 to `lumina_ui::ClosePolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectClosePolicy {
    /// Closing the main window exits the app (default).
    #[default]
    ExitOnPrimaryClose,
    /// Closing any window closes only that window; the app exits once the last
    /// open window closes.
    ExitWhenAllClosed,
}

/// Behind-window system backdrop material for desktop windows.
///
/// Uses cross-platform semantic names that map onto macOS native vibrancy
/// today and future Windows Mica/Acrylic surfaces without a schema change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowBackdrop {
    /// Standard opaque or explicitly transparent window surface (default).
    #[default]
    None,
    /// Translucent behind-window material suited to full window backgrounds.
    UnderWindow,
    /// Translucent sidebar material suited to navigation rails.
    Sidebar,
    /// Translucent heads-up display material suited to floating overlays and utilities.
    Hud,
}

impl WindowBackdrop {
    /// All selectable backdrop materials in Inspector order.
    pub const ALL: &'static [Self] = &[Self::None, Self::UnderWindow, Self::Sidebar, Self::Hud];

    /// Returns `true` when set to [`Self::None`].
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Plain-language label shown in the Inspector.
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::UnderWindow => "Under Window",
            Self::Sidebar => "Sidebar",
            Self::Hud => "HUD",
        }
    }

    /// Index into [`ALL`](Self::ALL).
    pub const fn index(self) -> usize {
        match self {
            Self::None => 0,
            Self::UnderWindow => 1,
            Self::Sidebar => 2,
            Self::Hud => 3,
        }
    }

    /// Maps this cross-platform backdrop to a `lumina::MacosVibrancyMaterial`.
    pub const fn to_macos_vibrancy_material(self) -> Option<lumina::MacosVibrancyMaterial> {
        match self {
            Self::None => None,
            Self::UnderWindow => Some(lumina::MacosVibrancyMaterial::UnderWindowBackground),
            Self::Sidebar => Some(lumina::MacosVibrancyMaterial::Sidebar),
            Self::Hud => Some(lumina::MacosVibrancyMaterial::HudWindow),
        }
    }

    /// Rust source expression emitted for the corresponding vibrancy material.
    pub const fn macos_material_rust_expr(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::UnderWindow => Some("MacosVibrancyMaterial::UnderWindowBackground"),
            Self::Sidebar => Some("MacosVibrancyMaterial::Sidebar"),
            Self::Hud => Some("MacosVibrancyMaterial::HudWindow"),
        }
    }
}

/// Default `[x, y]` logical-point inset for top-left window controls when
/// [`WindowChrome::unified_titlebar`] is enabled and no custom inset is set.
pub const DEFAULT_TRAFFIC_LIGHT_INSET: [f32; 2] = [14.0, 14.0];

/// Cross-platform window chrome configuration for primary and secondary
/// desktop windows (unified titlebar, control clearance inset, behind-window
/// backdrop, and floating utility window behavior).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct WindowChrome {
    /// Extends content underneath a transparent titlebar with the native
    /// window title hidden.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unified_titlebar: bool,
    /// Optional `[x, y]` logical-point inset from the top-left corner for
    /// standard window controls when [`unified_titlebar`](Self::unified_titlebar)
    /// is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_light_inset: Option<[f32; 2]>,
    /// Optional behind-window translucent backdrop material.
    #[serde(default, skip_serializing_if = "WindowBackdrop::is_none")]
    pub backdrop: WindowBackdrop,
    /// Keeps the window floating above standard application windows as a
    /// utility panel (primarily for secondary desktop windows).
    #[serde(default, skip_serializing_if = "is_false")]
    pub floating_utility: bool,
}

impl WindowChrome {
    /// Returns `true` when every field is at its default value so clean
    /// `.lumina` files omit `window_chrome` / `chrome`.
    pub fn is_default(&self) -> bool {
        !self.unified_titlebar
            && self.traffic_light_inset.is_none()
            && self.backdrop.is_none()
            && !self.floating_utility
    }

    /// Returns `true` when this chrome requires a transparent window surface
    /// (whenever a behind-window backdrop material is active).
    pub const fn requires_transparency(&self) -> bool {
        !self.backdrop.is_none()
    }

    /// Effective `[x, y]` logical-point inset used for the canvas clearance
    /// guide and titlebar layout when `unified_titlebar` is enabled.
    pub fn effective_traffic_light_inset(&self) -> [f32; 2] {
        self.traffic_light_inset
            .unwrap_or(DEFAULT_TRAFFIC_LIGHT_INSET)
    }

    /// Converts this cross-platform chrome configuration into a
    /// [`lumina::MacosWindowChrome`], returning `None` when no macOS chrome
    /// options are active.
    pub fn to_macos_chrome(self) -> Option<lumina::MacosWindowChrome> {
        let vibrancy_mat = self.backdrop.to_macos_vibrancy_material();
        if !self.unified_titlebar && vibrancy_mat.is_none() && !self.floating_utility {
            return None;
        }
        let mut chrome = lumina::MacosWindowChrome::new();
        if self.unified_titlebar {
            let mut tb = lumina::MacosTitlebarStyle::unified();
            if let Some([x, y]) = self.traffic_light_inset {
                tb = tb.with_traffic_light_inset(f64::from(x), f64::from(y));
            }
            chrome = chrome.with_titlebar(tb);
        }
        if let Some(mat) = vibrancy_mat {
            chrome = chrome.with_vibrancy(lumina::MacosVibrancy::new(mat));
        }
        if self.floating_utility {
            chrome = chrome.with_utility(lumina::MacosUtilityWindow::floating());
        }
        Some(chrome)
    }
}

impl ProjectClosePolicy {
    /// All selectable close policies in UI order.
    pub const ALL: &'static [Self] = &[Self::ExitOnPrimaryClose, Self::ExitWhenAllClosed];

    /// Returns `true` when set to the default ([`Self::ExitOnPrimaryClose`]).
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::ExitOnPrimaryClose)
    }

    /// Plain-language label shown in the Screen Inspector.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExitOnPrimaryClose => "Closing main window quits app",
            Self::ExitWhenAllClosed => "Quit when last window closes",
        }
    }

    /// Index into [`ALL`](Self::ALL).
    pub const fn index(self) -> usize {
        match self {
            Self::ExitOnPrimaryClose => 0,
            Self::ExitWhenAllClosed => 1,
        }
    }

    /// Rust source expression emitted by export codegen.
    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::ExitOnPrimaryClose => "ClosePolicy::ExitOnPrimaryClose",
            Self::ExitWhenAllClosed => "ClosePolicy::ExitWhenAllClosed",
        }
    }
}

/// Schema version for the current description format.
pub const SCHEMA_VERSION: u32 = 2;

/// A complete project file containing the UI design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Schema version for migration support.
    #[serde(default = "default_version")]
    pub version: u32,

    /// Project metadata.
    pub metadata: ProjectMetadata,

    /// The screens that make up this project.
    pub screens: Vec<Screen>,

    /// Reusable component definitions instantiated across screens and other components.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentDef>,

    /// The theme used to render canvas widgets (not the builder chrome).
    /// When [`appearance_mode`](Self::appearance_mode) is
    /// [`AppearanceMode::Adaptive`] and this is a built-in theme, this is the
    /// Light slot; [`dark_app_theme`](Self::dark_app_theme) holds the Dark slot.
    #[serde(default)]
    pub app_theme: AppTheme,

    /// How the exported app responds to OS light/dark appearance.
    ///
    /// New projects start as [`AppearanceMode::Adaptive`] (`Frosted` +
    /// `Obsidian`). Legacy `.lumina` files omitting this key deserialize as
    /// [`AppearanceMode::Single`] (and `read_project` promotes legacy paired
    /// custom themes with `dark_source: Some(...)` to `Adaptive`).
    #[serde(default)]
    pub appearance_mode: AppearanceMode,

    /// Optional dark-mode built-in theme paired with [`app_theme`](Self::app_theme)
    /// when [`appearance_mode`](Self::appearance_mode) is
    /// [`AppearanceMode::Adaptive`] and `app_theme != AppTheme::Custom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_app_theme: Option<AppTheme>,

    /// Optional custom `.theme.toml` / `.theme.json` theme bundled with the
    /// project. Active when [`app_theme`](Self::app_theme) is [`AppTheme::Custom`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_theme: Option<ProjectCustomTheme>,

    /// How the exported app responds when the user enables OS Increased / High Contrast.
    ///
    /// Defaults to [`HighContrastMode::BuiltIn`], wiring `lumina_ui`'s built-in
    /// WCAG AAA `HighContrastTheme` via `ThemeContext::with_high_contrast`.
    #[serde(default, skip_serializing_if = "HighContrastMode::is_default")]
    pub high_contrast_mode: HighContrastMode,

    /// Optional custom high-contrast `.theme.toml` / `.theme.json` theme pair
    /// bundled when [`high_contrast_mode`](Self::high_contrast_mode) is
    /// [`HighContrastMode::Custom`]. Works independently of whether the primary
    /// theme is built-in or custom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_contrast_theme: Option<ProjectCustomTheme>,

    /// Optional project-wide layout and text direction (`Ltr` / `Rtl` / `Auto`).
    /// `None` leaves the app at the default left-to-right direction.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<super::LayoutDirection>,

    /// Optional project-level ICU4X locale and Fluent `.ftl` localization settings.
    #[serde(default, skip_serializing_if = "ProjectI18n::is_empty")]
    pub i18n: ProjectI18n,

    /// When `true`, configure the exported app for transparent window
    /// compositing (`AppBuilder::transparent(true)` and transparent `index.html`
    /// backdrop) and render artboards over a transparency checkerboard in Canvas
    /// and Live Preview.
    #[serde(default, skip_serializing_if = "is_false")]
    pub transparent_window: bool,

    /// Cross-platform window chrome configuration for the primary desktop
    /// window (unified titlebar, control clearance inset, behind-window backdrop).
    #[serde(default, skip_serializing_if = "WindowChrome::is_default")]
    pub window_chrome: WindowChrome,

    /// When `true`, the exported app adopts the operating system's accent color
    /// via `ThemeContext::follow_system_accent(true)` (preserving high-contrast
    /// palettes under OS Increased Contrast). Default `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub follow_system_accent: bool,

    /// When `true` (default), the exported app scales typography with OS text
    /// size preferences (`SystemPreferences::text_scale`). Set to `false` to
    /// emit `ThemeContext::follow_system_text_scale(false)`.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub follow_system_text_scale: bool,

    /// Controls when closing a window exits the exported desktop application
    /// (`ExitOnPrimaryClose` by default, or `ExitWhenAllClosed`).
    #[serde(default, skip_serializing_if = "ProjectClosePolicy::is_default")]
    pub close_policy: ProjectClosePolicy,

    /// Remembered export settings (output crate directory).
    #[serde(default, skip_serializing_if = "ExportSettings::is_empty")]
    pub export: ExportSettings,

    /// Persisted Build & Distribute settings (bundle ID, formats, non-secret signing metadata).
    #[serde(default, skip_serializing_if = "ShipSettings::is_empty")]
    pub ship: ShipSettings,

    /// Reusable named materials authored in the Materials view.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, MaterialDef>,

    /// Custom project design tokens (spacing, radii, and opacity vocabulary, §3.1).
    #[serde(default, skip_serializing_if = "super::ProjectTokens::is_empty")]
    pub tokens: super::ProjectTokens,

    /// Default screen-to-screen transition animation for the app's
    /// `NavigationStack`. Per-binding `NavigateTo::transition` overrides take
    /// precedence.
    #[serde(default, skip_serializing_if = "NavTransitionKind::is_default")]
    pub default_transition: NavTransitionKind,

    /// Project-level toast notifications keyed by named event (§1.17).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toast_reactions: BTreeMap<String, ToastReaction>,

    /// Project-level confirmation / alert guards keyed by named event (§1.18).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub confirmation_guards: BTreeMap<String, ConfirmationGuard>,

    /// Project-level keyboard shortcuts firing named events (§1.19).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyboard_shortcuts: Vec<KeyboardShortcut>,

    /// User-provided SVG icon directories (Phase 2.2), stored relative to the
    /// project directory when under it or absolute otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icon_dirs: Vec<String>,

    /// Project-level responsive breakpoint thresholds (§1.10).
    /// Defaults to `lumina-ui`'s 600 / 1024 logical px (`Compact` / `Regular` / `Expanded`).
    #[serde(default, skip_serializing_if = "ProjectBreakpoints::is_default")]
    pub breakpoints: ProjectBreakpoints,

    /// Named canvas artboards rendered side-by-side for the active screen (§1.10).
    /// Empty means single-artboard mode driven by each screen's own `width`/`height`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artboards: Vec<Artboard>,

    /// Horizontal gap between auto-arranged artboards on the canvas (logical px, §1.10).
    #[serde(
        default = "default_artboard_gap",
        skip_serializing_if = "is_default_artboard_gap"
    )]
    pub artboard_gap: f32,

    /// Project-saved custom device presets (§1.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_presets: Vec<CustomPreset>,

    /// Optional minimum window size `[width, height]` emitted via `.min_size(w, h)` on export (§1.10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_window_size: Option<[f32; 2]>,

    /// Suppressed design lint issue IDs (§1.8), persisted per project.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub suppressed_lints: BTreeSet<String>,
}

/// Project-level internationalization and Project Fluent localization settings.
///
/// Stored on [`Project::i18n`]; omitted from serialized `.lumina` files when
/// empty so existing projects stay byte-identical.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectI18n {
    /// Default BCP-47 locale tag for the exported app (for example `"en-US"`,
    /// `"de-DE"`, `"ar-SA-u-ca-islamic-umalqura"`), or `"system"` to follow the
    /// user's OS / browser locale via `AppBuilder::system_locale()`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_locale: Option<String>,
    /// When `true`, export scaffolds a `FluentCatalog` with `locales/<tag>.ftl`
    /// files and enables the `fluent` feature on `lumina-ui`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub fluent_enabled: bool,
    /// Per-locale Fluent `.ftl` resource sources keyed by BCP-47 tag.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locales: BTreeMap<String, String>,
}

impl ProjectI18n {
    /// Returns `true` when no i18n or Fluent settings are configured.
    pub fn is_empty(&self) -> bool {
        self.default_locale.is_none() && !self.fluent_enabled && self.locales.is_empty()
    }

    /// Resolves `default_locale` to a validated [`LocaleTag`](lumina_ui::i18n::LocaleTag)
    /// for live Canvas/Preview rendering (`"system"` resolves via `LocaleTag::system()`).
    pub fn resolved_locale(&self) -> Option<lumina_ui::i18n::LocaleTag> {
        let raw = self.default_locale.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        if raw.eq_ignore_ascii_case("system") {
            Some(lumina_ui::i18n::LocaleTag::system())
        } else {
            lumina_ui::i18n::LocaleTag::parse(raw).ok()
        }
    }

    /// Builds a live [`FluentCatalog`](lumina_ui::i18n::FluentCatalog) from
    /// [`Self::locales`] for Canvas and Live Preview rendering.
    pub fn build_preview_catalog(
        &self,
    ) -> Option<std::sync::Arc<dyn lumina_ui::i18n::MessageCatalog>> {
        self.build_fluent_catalog()
            .map(|c| c.into_arc() as std::sync::Arc<dyn lumina_ui::i18n::MessageCatalog>)
    }

    /// Builds a concrete [`FluentCatalog`](lumina_ui::i18n::FluentCatalog)
    /// from [`Self::locales`] (skipping locales with invalid tags or syntax).
    pub fn build_fluent_catalog(&self) -> Option<lumina_ui::i18n::FluentCatalog> {
        if self.locales.is_empty() {
            return None;
        }
        let mut cat = lumina_ui::i18n::FluentCatalog::new();
        if let Some(def) = self.resolved_locale() {
            cat = cat.with_default_locale(def);
        } else if let Some(first_tag) = self.locales.keys().next()
            && let Ok(parsed) = lumina_ui::i18n::LocaleTag::parse(first_tag)
        {
            cat = cat.with_default_locale(parsed);
        }
        for (tag, ftl) in &self.locales {
            if let Ok(loc) = lumina_ui::i18n::LocaleTag::parse(tag) {
                let _ = cat.add_ftl(loc, ftl);
            }
        }
        Some(cat)
    }

    /// Returns the primary source locale key used as reference for auditing and
    /// extracting new `.ftl` strings (matches `default_locale` if present in
    /// `locales`, else `"en-US"` if present, else the first entry, else `"en-US"`).
    pub fn primary_locale_tag(&self) -> String {
        if let Some(raw) = self
            .default_locale
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("system"))
        {
            if self.locales.contains_key(raw) {
                return raw.to_string();
            }
            if let Some(base) = raw.split("-u-").next()
                && self.locales.contains_key(base)
            {
                return base.to_string();
            }
        }
        if self.locales.contains_key("en-US") {
            return "en-US".to_string();
        }
        self.locales
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| "en-US".to_string())
    }

    /// Returns every valid Fluent message ID across all bundled locales, sorted
    /// and deduplicated.
    pub fn all_message_keys(&self) -> Vec<String> {
        use lumina_ui::i18n::MessageCatalog;

        let mut keys = BTreeSet::new();
        if let Some(cat) = self.build_fluent_catalog() {
            for loc in cat.available_locales() {
                keys.extend(cat.message_ids(&loc));
            }
        }
        // Fallback line scan so partially edited files still contribute known keys.
        for src in self.locales.values() {
            for (k, _) in Self::parse_ftl_entries(src) {
                keys.insert(k);
            }
        }
        keys.into_iter().collect()
    }

    /// Parses top-level `key = value` single- and multi-line message entries from
    /// an `.ftl` source string, preserving order.
    pub fn parse_ftl_entries(src: &str) -> Vec<(String, String)> {
        let mut entries = Vec::new();
        let mut cur_key: Option<String> = None;
        let mut cur_val = String::new();

        for line in src.lines() {
            let trimmed_start = line.trim_start();
            let is_indented = line.len() != trimmed_start.len();
            if !is_indented {
                if let Some(k) = cur_key.take() {
                    entries.push((k, cur_val.trim_end().to_string()));
                    cur_val.clear();
                }
                if trimmed_start.is_empty()
                    || trimmed_start.starts_with('#')
                    || trimmed_start.starts_with('-')
                {
                    continue;
                }
                if let Some((lhs, rhs)) = line.split_once('=') {
                    let key = lhs.trim();
                    if Self::is_valid_ftl_identifier(key) {
                        cur_key = Some(key.to_string());
                        cur_val.push_str(rhs.trim_start());
                    }
                }
            } else if cur_key.is_some() {
                if !cur_val.is_empty() {
                    cur_val.push('\n');
                }
                cur_val.push_str(line);
            }
        }
        if let Some(k) = cur_key {
            entries.push((k, cur_val.trim_end().to_string()));
        }
        entries
    }

    /// Returns `true` when `key` is a valid Fluent message identifier
    /// (`[A-Za-z][A-Za-z0-9_-]*`).
    pub fn is_valid_ftl_identifier(key: &str) -> bool {
        let mut chars = key.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        first.is_ascii_alphabetic()
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }

    /// Converts arbitrary UI text or widget names into a clean kebab-case Fluent
    /// message identifier (e.g. `"Save Changes"` -> `"save-changes"`).
    pub fn sanitize_ftl_key(raw: &str) -> String {
        let mut out = String::new();
        let mut prev_dash = true;
        for ch in raw.chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch.to_ascii_lowercase());
                prev_dash = false;
            } else if !prev_dash && !out.is_empty() {
                out.push('-');
                prev_dash = true;
            }
            if out.len() >= 36 {
                break;
            }
        }
        let trimmed = out.trim_matches('-').to_string();
        if trimmed.is_empty()
            || !trimmed
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            format!("msg-{}", if trimmed.is_empty() { "text" } else { &trimmed })
        } else {
            trimmed
        }
    }

    /// Formats a key/value pair as a valid single- or multi-line `.ftl` entry.
    pub fn format_ftl_entry(key: &str, value: &str) -> String {
        let clean = value.replace('\r', "");
        if clean.contains('\n') {
            let mut out = format!("{key} =\n");
            for line in clean.lines() {
                out.push_str("    ");
                out.push_str(line);
                out.push('\n');
            }
            out
        } else {
            format!("{key} = {clean}\n")
        }
    }

    /// Extracts `text` into the primary locale's `.ftl` resource, reusing an
    /// existing key if one already maps to `text`, or creating a unique
    /// kebab-case key derived from `preferred_name` / `text`. Returns the key.
    pub fn extract_or_reuse_key(&mut self, preferred_name: &str, text: &str) -> String {
        let primary = self.primary_locale_tag();
        let src = self.locales.entry(primary).or_default();
        let existing = Self::parse_ftl_entries(src);
        let trimmed = text.trim();
        if !trimmed.is_empty()
            && let Some((existing_key, _)) = existing.iter().find(|(_, v)| v.trim() == trimmed)
        {
            return existing_key.clone();
        }
        let seed = if !preferred_name.trim().is_empty() {
            preferred_name
        } else {
            trimmed
        };
        let base = Self::sanitize_ftl_key(seed);
        let used: HashSet<&str> = existing.iter().map(|(k, _)| k.as_str()).collect();
        let mut candidate = base.clone();
        let mut idx = 2usize;
        while used.contains(candidate.as_str()) {
            candidate = format!("{base}-{idx}");
            idx += 1;
        }
        if !src.is_empty() && !src.ends_with('\n') {
            src.push('\n');
        }
        let value = if trimmed.is_empty() {
            candidate.as_str()
        } else {
            trimmed
        };
        src.push_str(&Self::format_ftl_entry(&candidate, value));
        candidate
    }

    /// Appends any keys present in the primary locale that are missing from
    /// `target_locale`, returning the number of keys added.
    pub fn seed_missing_keys_from_primary(&mut self, target_locale: &str) -> usize {
        let primary = self.primary_locale_tag();
        if primary == target_locale {
            return 0;
        }
        let Some(primary_src) = self.locales.get(&primary).cloned() else {
            return 0;
        };
        let primary_entries = Self::parse_ftl_entries(&primary_src);
        let target_src = self.locales.entry(target_locale.to_string()).or_default();
        let existing_keys: HashSet<String> = Self::parse_ftl_entries(target_src)
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        let mut added = 0usize;
        for (key, val) in primary_entries {
            if !existing_keys.contains(&key) {
                if !target_src.is_empty() && !target_src.ends_with('\n') {
                    target_src.push('\n');
                }
                target_src.push_str(&Self::format_ftl_entry(&key, &val));
                added += 1;
            }
        }
        added
    }

    /// Validates every locale tag and `.ftl` source in [`Self::locales`],
    /// returning `(locale_tag, diagnostics)` for every entry with errors.
    pub fn validate_locales(&self) -> Vec<(String, Vec<String>)> {
        let mut errors = Vec::new();
        for (tag, src) in &self.locales {
            match lumina_ui::i18n::LocaleTag::parse(tag) {
                Err(e) => errors.push((tag.clone(), vec![e.to_string()])),
                Ok(loc) => {
                    let mut cat = lumina_ui::i18n::FluentCatalog::new();
                    if let Err(err) = cat.add_ftl(loc, src) {
                        match err {
                            lumina_ui::i18n::I18nError::FluentParse { diagnostics, .. } => {
                                errors.push((tag.clone(), diagnostics));
                            }
                            other => errors.push((tag.clone(), vec![other.to_string()])),
                        }
                    }
                }
            }
        }
        errors
    }

    /// Runs [`lumina_ui::i18n::audit_catalog`] comparing every bundled locale
    /// against [`Self::primary_locale_tag`].
    pub fn audit_missing_translations(&self) -> Option<lumina_ui::i18n::CatalogAudit> {
        let cat = self.build_fluent_catalog()?;
        let primary = self.primary_locale_tag();
        let ref_loc = lumina_ui::i18n::LocaleTag::parse(&primary).ok()?;
        Some(lumina_ui::i18n::audit_catalog(&cat, &ref_loc))
    }

    /// Resolves a single Fluent message key against the primary (or specified)
    /// locale for live Inspector previews.
    pub fn preview_message(&self, key: &str, locale_tag: Option<&str>) -> Option<String> {
        use lumina_ui::i18n::MessageCatalog;

        let cat = self.build_fluent_catalog()?;
        let tag = locale_tag
            .map(str::to_string)
            .unwrap_or_else(|| self.primary_locale_tag());
        let loc = lumina_ui::i18n::LocaleTag::parse(&tag).ok()?;
        cat.format_message(&loc, key, None)
    }

    /// Writes every locale bundle in [`Self::locales`] to `dir/<tag>.ftl`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn export_locales_to_dir(&self, dir: &std::path::Path) -> Result<usize, String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
        let mut written = 0usize;
        for (tag, src) in &self.locales {
            if lumina_ui::i18n::LocaleTag::parse(tag).is_err() {
                continue;
            }
            let path = dir.join(format!("{tag}.ftl"));
            std::fs::write(&path, src)
                .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
            written += 1;
        }
        Ok(written)
    }

    /// Imports every valid `<bcp47>.ftl` file found in `dir`, updating or
    /// adding entries in [`Self::locales`]. Returns `(imported_count, skipped)`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_locales_from_dir(
        &mut self,
        dir: &std::path::Path,
    ) -> Result<(usize, Vec<String>), String> {
        let entries =
            std::fs::read_dir(dir).map_err(|e| format!("Could not read {}: {e}", dir.display()))?;
        let mut paths: Vec<std::path::PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| format!("Directory entry error: {e}"))?;
            let path = entry.path();
            if path.is_file()
                && path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ftl"))
            {
                paths.push(path);
            }
        }
        paths.sort();

        let mut imported = 0usize;
        let mut skipped = Vec::new();
        for path in paths {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if lumina_ui::i18n::LocaleTag::parse(stem).is_err() {
                if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                    skipped.push(name.to_string());
                }
                continue;
            }
            let content = std::fs::read_to_string(&path)
                .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            self.locales.insert(stem.to_string(), content);
            imported += 1;
        }
        if imported > 0 {
            self.fluent_enabled = true;
        }
        Ok((imported, skipped))
    }
}

/// Persisted Build & Distribute configuration stored on a `.lumina` project file.
///
/// Holds only non-secret packaging metadata (identifiers, formats, signing
/// identities/thumbprints). Passwords and certificates stay in `SHIP_*`
/// environment variables and are never serialized to project files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipSettings {
    /// Reverse-DNS bundle identifier (e.g. `"com.example.order-history"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,

    /// Source PNG path for the application icon (1024x1024 square PNG recommended).
    /// Stored relative to the `.lumina` file's parent directory when underneath it,
    /// or absolute otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,

    /// Selected output formats keyed by platform (`"macos"`, `"linux"`, `"windows"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub formats: BTreeMap<String, Vec<String>>,

    /// Build a macOS universal binary (`arm64` + `x86_64` via `lipo`).
    /// Defaults to `false` so single-arch macOS hosts without the secondary
    /// target installed are immediately ready to ship.
    #[serde(default, skip_serializing_if = "is_false")]
    pub universal_binary: bool,

    /// Freedesktop / macOS category for Linux desktop entries (e.g. `"Utility"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_category: Option<String>,

    /// Generate a `.desktop` menu entry on Linux.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub linux_desktop_entry: bool,

    /// Non-secret macOS code-signing identity name (or `"-"` for ad-hoc).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_signing_identity: Option<String>,

    /// Non-secret Apple ID email for notarization (password stays in `SHIP_APPLE_PASSWORD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_apple_id: Option<String>,

    /// Non-secret Apple Developer Team ID for notarization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_team_id: Option<String>,

    /// Non-secret App Store Connect API Key ID for macOS notarization
    /// (the `.p8` private key path stays in `SHIP_APPLE_API_KEY_PATH`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_api_key_id: Option<String>,

    /// Non-secret App Store Connect API Issuer UUID for macOS notarization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_api_issuer: Option<String>,

    /// Mark the macOS bundle as a background/agent app (`LSUIElement = true`,
    /// hidden from the Dock and Force Quit window).
    #[serde(default, skip_serializing_if = "is_false")]
    pub macos_background_app: bool,

    /// Non-secret Windows signing certificate thumbprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_certificate_thumbprint: Option<String>,

    /// Non-secret Windows RFC 3161 timestamp server URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_timestamp_url: Option<String>,

    /// Optimize WebAssembly output with `wasm-opt -Oz` when available.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub web_optimize: bool,

    /// Generate a cache-first offline service worker (`sw.js`) for Web builds.
    #[serde(default, skip_serializing_if = "is_false")]
    pub web_service_worker: bool,

    /// PWA `display` mode in `manifest.json` (defaults to `"standalone"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_display_mode: Option<String>,
}

impl Default for ShipSettings {
    fn default() -> Self {
        Self {
            identifier: None,
            icon: None,
            formats: BTreeMap::new(),
            universal_binary: false,
            linux_category: None,
            linux_desktop_entry: true,
            macos_signing_identity: None,
            macos_apple_id: None,
            macos_team_id: None,
            macos_api_key_id: None,
            macos_api_issuer: None,
            macos_background_app: false,
            windows_certificate_thumbprint: None,
            windows_timestamp_url: None,
            web_optimize: true,
            web_service_worker: false,
            web_display_mode: None,
        }
    }
}

impl ShipSettings {
    /// Returns `true` when every field matches its default so clean project
    /// files omit the `ship` key entirely.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Persisted export configuration stored on a `.lumina` project file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// Last exported Cargo crate directory. Stored as `"."` when co-located
    /// with the `.lumina` file, relative when underneath its parent directory,
    /// or absolute otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// When `true`, emit RTL-aware logical inline edge setters
    /// (`padding_inline_start`/`end`, `margin_inline_start`/`end`,
    /// `border_inline_start`/`end`) instead of physical left/right setters.
    #[serde(default, skip_serializing_if = "is_false")]
    pub logical_edges: bool,
}

impl ExportSettings {
    /// Returns `true` when no export settings have been persisted yet.
    pub fn is_empty(&self) -> bool {
        self.directory.is_none() && !self.logical_edges
    }
}

/// Project metadata (name, description, authors, version).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMetadata {
    /// Project name (used as the exported crate/binary name).
    pub name: String,

    /// Short description of the project.
    #[serde(default)]
    pub description: String,

    /// Project authors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,

    /// Application version string.
    #[serde(default = "default_app_version")]
    pub app_version: String,
}

fn default_version() -> u32 {
    2
}

fn default_app_version() -> String {
    "0.1.0".to_string()
}

impl Project {
    /// Creates a new project with a single start screen.
    ///
    /// Starts in [`AppearanceMode::Adaptive`] (`Frosted` light + `Obsidian`
    /// dark), matching `lumina_ui::ThemeContext::system()`.
    pub fn new(name: &str) -> Self {
        Self {
            version: SCHEMA_VERSION,
            metadata: ProjectMetadata {
                name: name.to_string(),
                description: String::new(),
                authors: Vec::new(),
                app_version: default_app_version(),
            },
            screens: vec![Screen::start("Main")],
            components: Vec::new(),
            app_theme: AppTheme::Frosted,
            appearance_mode: AppearanceMode::Adaptive,
            dark_app_theme: Some(AppTheme::Obsidian),
            custom_theme: None,
            high_contrast_mode: HighContrastMode::BuiltIn,
            high_contrast_theme: None,
            direction: None,
            i18n: ProjectI18n::default(),
            transparent_window: false,
            window_chrome: WindowChrome::default(),
            follow_system_accent: false,
            follow_system_text_scale: true,
            close_policy: ProjectClosePolicy::default(),
            export: ExportSettings::default(),
            ship: ShipSettings::default(),
            materials: BTreeMap::new(),
            tokens: super::ProjectTokens::default(),
            default_transition: NavTransitionKind::SlidePush,
            toast_reactions: BTreeMap::new(),
            confirmation_guards: BTreeMap::new(),
            keyboard_shortcuts: Vec::new(),
            icon_dirs: Vec::new(),
            breakpoints: ProjectBreakpoints::default(),
            artboards: Vec::new(),
            artboard_gap: DEFAULT_ARTBOARD_GAP,
            custom_presets: Vec::new(),
            min_window_size: None,
            suppressed_lints: BTreeSet::new(),
        }
    }

    /// Returns `true` when the primary window requires a transparent surface
    /// (either explicit [`transparent_window`](Self::transparent_window) or an
    /// active behind-window [`WindowChrome::backdrop`]).
    pub const fn is_primary_window_transparent(&self) -> bool {
        self.transparent_window || self.window_chrome.requires_transparency()
    }

    /// Resolves the effective root layout direction for this project,
    /// honoring an active canvas/preview RTL simulation override.
    pub fn resolved_direction(&self, rtl_preview: bool) -> lumina::ResolvedDirection {
        self.resolved_direction_for_locale(rtl_preview, None)
    }

    /// Resolves effective layout direction considering live `rtl_preview`,
    /// explicit `project.direction`, optional `preview_locale` override, and
    /// `project.i18n.default_locale` CLDR script directionality.
    pub fn resolved_direction_for_locale(
        &self,
        rtl_preview: bool,
        preview_locale: Option<&str>,
    ) -> lumina::ResolvedDirection {
        if rtl_preview {
            return lumina::ResolvedDirection::Rtl;
        }
        if let Some(dir) = self.direction {
            return dir.resolve_with(lumina::ResolvedDirection::Ltr);
        }
        if let Some(loc) = self.effective_preview_locale(preview_locale) {
            return loc.direction();
        }
        lumina::ResolvedDirection::Ltr
    }

    /// Resolves the active preview [`LocaleTag`](lumina_ui::i18n::LocaleTag)
    /// from an optional toolbar simulation override or [`Project::i18n`].
    pub fn effective_preview_locale(
        &self,
        preview_locale: Option<&str>,
    ) -> Option<lumina_ui::i18n::LocaleTag> {
        if let Some(tag) = preview_locale
            && let Ok(parsed) = lumina_ui::i18n::LocaleTag::parse(tag)
        {
            return Some(parsed);
        }
        self.i18n.resolved_locale()
    }

    /// Returns `true` when any screen or component contains a `DatePicker` or
    /// `Calendar` with an explicit `calendar_system`, or any node with an
    /// `i18n:` binding.
    pub fn uses_calendar_system(&self) -> bool {
        fn check_node(node: &WidgetNode) -> bool {
            let self_uses = matches!(
                node.widget,
                Widget::DatePicker {
                    calendar_system: Some(_),
                    ..
                } | Widget::Calendar {
                    calendar_system: Some(_),
                    ..
                }
            );
            self_uses || node.children.iter().any(check_node)
        }
        self.screens.iter().any(|s| check_node(&s.root))
            || self.components.iter().any(|c| check_node(&c.root))
    }

    /// Returns `true` when any node binds a property via `"i18n:<key>"`.
    pub fn uses_i18n_bindings(&self) -> bool {
        fn check_node(node: &WidgetNode) -> bool {
            let self_uses = node
                .bindings
                .values()
                .any(|v| super::parse_i18n_binding(v).is_some());
            self_uses || node.children.iter().any(check_node)
        }
        self.screens.iter().any(|s| check_node(&s.root))
            || self.components.iter().any(|c| check_node(&c.root))
    }

    /// Returns `true` when any screen or component (or state variant) contains responsive overrides (§1.10).
    pub fn has_responsive_overrides(&self) -> bool {
        self.screens
            .iter()
            .any(|s| s.root.subtree_has_responsive_overrides())
            || self
                .components
                .iter()
                .any(|c| c.root.subtree_has_responsive_overrides())
    }

    /// Matches `(width, height)` against built-in [`DEVICE_PRESETS`] and `custom_presets`
    /// (including rotated landscape orientation), returning the matching preset label.
    pub fn match_preset_name(&self, width: f32, height: f32) -> Option<String> {
        let eq = |a: f32, b: f32| (a - b).abs() < 1.0;
        for preset in DEVICE_PRESETS {
            if eq(width, preset.width) && eq(height, preset.height) {
                return Some(preset.name.to_string());
            }
        }
        for cp in &self.custom_presets {
            if eq(width, cp.width) && eq(height, cp.height) {
                return Some(cp.name.clone());
            }
        }
        for preset in DEVICE_PRESETS {
            if eq(width, preset.height)
                && eq(height, preset.width)
                && !eq(preset.width, preset.height)
            {
                return Some(format!("{} (Landscape)", preset.name));
            }
        }
        for cp in &self.custom_presets {
            if eq(width, cp.height) && eq(height, cp.width) && !eq(cp.width, cp.height) {
                return Some(format!("{} (Landscape)", cp.name));
            }
        }
        None
    }

    /// Returns the effective list of artboards to display on the canvas for `screen_idx`.
    /// When `self.artboards` is empty, synthesizes a single primary artboard from the
    /// screen's `width` and `height`.
    pub fn effective_artboards(&self, screen_idx: usize) -> Vec<Artboard> {
        if !self.artboards.is_empty() {
            return self.artboards.clone();
        }
        let Some(screen) = self.screens.get(screen_idx) else {
            return Vec::new();
        };
        let name = self
            .match_preset_name(screen.width, screen.height)
            .unwrap_or_else(|| screen.name.clone());
        vec![Artboard {
            id: "primary".to_string(),
            name,
            width: screen.width,
            height: screen.height,
            show_bezel: false,
            position: None,
        }]
    }

    /// Ensures `self.artboards` contains at least the primary artboard seeded from
    /// `screen_idx`, before adding/duplicating/mutating multi-artboard entries.
    pub fn materialize_artboards(&mut self, screen_idx: usize) {
        if !self.artboards.is_empty() {
            return;
        }
        if let Some(screen) = self.screens.get(screen_idx) {
            let name = self
                .match_preset_name(screen.width, screen.height)
                .unwrap_or_else(|| screen.name.clone());
            self.artboards
                .push(Artboard::new(name, screen.width, screen.height));
        }
    }

    /// Snaps a dragged artboard width to the nearest preset or breakpoint threshold
    /// within `threshold` logical pixels, returning `(snapped_width, snap_label)`.
    pub fn snap_artboard_width(&self, raw_w: f32, threshold: f32) -> (f32, Option<String>) {
        let mut best: Option<(f32, f32, String)> = None;
        let mut consider = |target: f32, label: String| {
            let dist = (raw_w - target).abs();
            if dist <= threshold && best.as_ref().is_none_or(|b| dist < b.0) {
                best = Some((dist, target, label));
            }
        };
        consider(
            self.breakpoints.compact,
            format!("Compact ({}px)", self.breakpoints.compact.round() as i32),
        );
        consider(
            self.breakpoints.expanded,
            format!("Expanded ({}px)", self.breakpoints.expanded.round() as i32),
        );
        for p in DEVICE_PRESETS {
            consider(p.width, p.name.to_string());
            consider(p.height, format!("{} (Landscape)", p.name));
        }
        for cp in &self.custom_presets {
            consider(cp.width, cp.name.clone());
            consider(cp.height, format!("{} (Landscape)", cp.name));
        }
        match best {
            Some((_, w, lbl)) => (w, Some(lbl)),
            None => (raw_w.round(), None),
        }
    }

    /// Snaps a dragged artboard height to the nearest preset height within `threshold`
    /// logical pixels, returning `(snapped_height, snap_label)`.
    pub fn snap_artboard_height(&self, raw_h: f32, threshold: f32) -> (f32, Option<String>) {
        let mut best: Option<(f32, f32, String)> = None;
        let mut consider = |target: f32, label: String| {
            let dist = (raw_h - target).abs();
            if dist <= threshold && best.as_ref().is_none_or(|b| dist < b.0) {
                best = Some((dist, target, label));
            }
        };
        for p in DEVICE_PRESETS {
            consider(p.height, p.name.to_string());
            consider(p.width, format!("{} (Landscape)", p.name));
        }
        for cp in &self.custom_presets {
            consider(cp.height, cp.name.clone());
            consider(cp.width, format!("{} (Landscape)", cp.name));
        }
        match best {
            Some((_, h, lbl)) => (h, Some(lbl)),
            None => (raw_h.round(), None),
        }
    }

    /// Returns `true` when the exported app adapts to OS light/dark appearance.
    pub fn is_adaptive(&self) -> bool {
        self.appearance_mode == AppearanceMode::Adaptive
    }

    /// Returns `true` when the primary theme is already the built-in WCAG AAA
    /// high-contrast theme for every active pole, making a redundant
    /// `.with_high_contrast(HighContrastTheme::...)` call unnecessary.
    pub fn is_primary_builtin_high_contrast(&self) -> bool {
        if self.is_adaptive() {
            self.app_theme == AppTheme::HighContrast
                && self.effective_dark_app_theme() == AppTheme::HighContrastDark
        } else {
            matches!(
                self.app_theme,
                AppTheme::HighContrast | AppTheme::HighContrastDark
            )
        }
    }

    /// Returns the effective built-in dark theme for [`AppearanceMode::Adaptive`]
    /// when `app_theme != AppTheme::Custom` (never returns [`AppTheme::Custom`]).
    pub fn effective_dark_app_theme(&self) -> AppTheme {
        match &self.dark_app_theme {
            Some(t) if *t != AppTheme::Custom => t.clone(),
            _ => self.app_theme.default_dark_companion(),
        }
    }

    /// Updates the matching Light or Dark built-in slot in [`AppearanceMode::Adaptive`]
    /// mode. When `chosen` belongs to a paired light/dark family (e.g. Glass,
    /// Win11, Breeze, High Contrast, Frosted/Obsidian) and the opposite slot
    /// still holds the previous theme's default companion (or `None` / `Custom`),
    /// advances the opposite slot to `chosen`'s family companion while preserving
    /// standalone themes and explicit cross-family pairings.
    pub fn set_adaptive_builtin_theme(&mut self, chosen: AppTheme) {
        if chosen.color_scheme() == lumina::ColorScheme::Dark {
            let prev_dark = self.effective_dark_app_theme();
            let light_companion = chosen.default_light_companion();
            let has_paired_family = light_companion.default_dark_companion() == chosen;
            let light_was_default_pair = self.app_theme == AppTheme::Custom
                || (has_paired_family && self.app_theme == prev_dark.default_light_companion());
            self.dark_app_theme = Some(chosen);
            if light_was_default_pair {
                self.app_theme = light_companion;
            }
        } else {
            let prev_light = self.app_theme.clone();
            let dark_companion = chosen.default_dark_companion();
            let has_paired_family = dark_companion.default_light_companion() == chosen;
            let dark_was_default_pair = self.dark_app_theme.is_none()
                || (has_paired_family
                    && self.dark_app_theme.as_ref() == Some(&prev_light.default_dark_companion()));
            self.app_theme = chosen;
            if dark_was_default_pair {
                self.dark_app_theme = Some(dark_companion);
            }
        }
    }

    /// Returns the [`AppTheme`] displayed for `dark_pole`: in
    /// [`AppearanceMode::Adaptive`] when `dark_pole` is true and the project
    /// uses a built-in theme, returns [`effective_dark_app_theme`](Self::effective_dark_app_theme);
    /// otherwise returns [`app_theme`](Self::app_theme).
    pub fn active_app_theme_for_pole(&self, dark_pole: bool) -> AppTheme {
        if self.is_adaptive() && dark_pole && self.app_theme != AppTheme::Custom {
            self.effective_dark_app_theme()
        } else {
            self.app_theme.clone()
        }
    }

    /// Classifies a custom theme source string's background luminance as
    /// Light or Dark.
    pub fn classify_custom_source_scheme(
        source: &str,
        format: ThemeFileFormat,
    ) -> lumina::ColorScheme {
        if let Ok(theme) = lumina_ui::CustomTheme::from_str_auto(source, Some(format.ext())) {
            use lumina_ui::theme::Theme as _;
            let bg = theme.colors().background;
            let lum = 0.2126 * bg.linear_r() + 0.7152 * bg.linear_g() + 0.0722 * bg.linear_b();
            return if lum < 0.25 {
                lumina::ColorScheme::Dark
            } else {
                lumina::ColorScheme::Light
            };
        }
        lumina::ColorScheme::Light
    }

    /// Effective light/dark color scheme for this project's active canvas theme
    /// (primary / light pole).
    ///
    /// For [`AppTheme::Custom`], parses the embedded custom theme and classifies
    /// its background luminance so scheme-aware materials adapt automatically.
    pub fn active_color_scheme(&self) -> lumina::ColorScheme {
        self.color_scheme_for_preview(false)
    }

    /// Effective light/dark color scheme when previewing either the Light pole
    /// (`preview_dark == false`) or Dark pole (`preview_dark == true`).
    ///
    /// In [`AppearanceMode::Single`], `preview_dark` is ignored and the single
    /// active theme's scheme is always returned.
    pub fn color_scheme_for_preview(&self, preview_dark: bool) -> lumina::ColorScheme {
        let dark_pole = self.is_adaptive() && preview_dark;
        if self.app_theme == AppTheme::Custom
            && let Some(ref ct) = self.custom_theme
        {
            let src = if dark_pole {
                ct.dark_source.as_deref().unwrap_or(&ct.source)
            } else {
                &ct.source
            };
            return Self::classify_custom_source_scheme(src, ct.format);
        }
        if dark_pole {
            return self.effective_dark_app_theme().color_scheme();
        }
        self.app_theme.color_scheme()
    }

    /// Concise human-readable appearance summary for status bars and dialogs
    /// (e.g. `"Follows OS (Frosted / Obsidian)"`, `"Light only"`, `"Dark only"`).
    pub fn appearance_summary(&self) -> String {
        if self.is_adaptive() {
            if self.app_theme == AppTheme::Custom {
                let name = self
                    .custom_theme
                    .as_ref()
                    .map(|ct| ct.name.as_str())
                    .unwrap_or("Custom");
                format!("Follows OS ({name} · Light + Dark)")
            } else {
                format!(
                    "Follows OS ({} / {})",
                    self.app_theme.name(),
                    self.effective_dark_app_theme().name()
                )
            }
        } else {
            let polarity = match self.active_color_scheme() {
                lumina::ColorScheme::Light => "Light only",
                lumina::ColorScheme::Dark => "Dark only",
            };
            let name = if self.app_theme == AppTheme::Custom {
                self.custom_theme
                    .as_ref()
                    .map(|ct| ct.name.as_str())
                    .unwrap_or("Custom")
            } else {
                self.app_theme.name()
            };
            format!("{name} ({polarity})")
        }
    }

    /// Returns the start screen (or the first non-shell screen as fallback).
    pub fn start_screen(&self) -> Option<&Screen> {
        self.screens
            .iter()
            .find(|s| s.is_start && !s.is_shell)
            .or_else(|| self.screens.iter().find(|s| !s.is_shell))
            .or(self.screens.first())
    }

    /// Returns the start screen mutably.
    pub fn start_screen_mut(&mut self) -> Option<&mut Screen> {
        let idx = self
            .screens
            .iter()
            .position(|s| s.is_start && !s.is_shell)
            .or_else(|| self.screens.iter().position(|s| !s.is_shell))
            .unwrap_or(0);
        self.screens.get_mut(idx)
    }

    /// Returns the project's designated shared layout shell screen, if any (§1.1).
    pub fn shell_screen(&self) -> Option<&Screen> {
        self.screens.iter().find(|s| s.is_shell)
    }

    /// Returns the index of the project's shared layout shell screen, if any (§1.1).
    pub fn shell_screen_index(&self) -> Option<usize> {
        self.screens.iter().position(|s| s.is_shell)
    }

    /// Designates `index` as the project's single shared layout shell screen (§1.1).
    ///
    /// Clears `is_shell` on every other screen, resets the shell to `Replace`
    /// presentation, and promotes another non-shell screen to `is_start` if
    /// needed. Returns `false` if `index` is out of bounds or no other route
    /// screen exists to remain the start route.
    pub fn set_shell_screen(&mut self, index: usize) -> bool {
        if index >= self.screens.len() || self.screens.len() < 2 {
            return false;
        }
        let fallback_start = self
            .screens
            .iter()
            .enumerate()
            .find(|(i, s)| *i != index && !s.is_overlay() && !s.is_window())
            .or_else(|| {
                self.screens
                    .iter()
                    .enumerate()
                    .find(|(i, s)| *i != index && !s.is_window())
            })
            .or_else(|| self.screens.iter().enumerate().find(|(i, _)| *i != index))
            .map(|(i, _)| i);
        let Some(fallback_start) = fallback_start else {
            return false;
        };
        let was_start = self.screens[index].is_start;
        for (i, s) in self.screens.iter_mut().enumerate() {
            s.is_shell = i == index;
            if i == index {
                s.is_start = false;
                s.use_shell = false;
                s.presentation = ScreenPresentation::Replace;
            }
        }
        if was_start && !self.screens.iter().any(|s| s.is_start && !s.is_shell) {
            self.screens[fallback_start].is_start = true;
        }
        true
    }

    /// Converts a shell screen back into a normal full-page screen (§1.1).
    pub fn unset_shell_screen(&mut self, index: usize) {
        if let Some(s) = self.screens.get_mut(index) {
            s.is_shell = false;
            s.use_shell = true;
        }
    }

    /// Finds a screen by name.
    pub fn screen(&self, name: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.name == name)
    }

    // ── Reusable Components ────────────────────────────────────────────

    /// Looks up a component definition by its stable [`ComponentId`].
    pub fn component_by_id(&self, id: &ComponentId) -> Option<&ComponentDef> {
        self.components.iter().find(|c| &c.id == id)
    }

    /// Looks up a component definition mutably by its stable [`ComponentId`].
    pub fn component_by_id_mut(&mut self, id: &ComponentId) -> Option<&mut ComponentDef> {
        self.components.iter_mut().find(|c| &c.id == id)
    }

    /// Looks up a component definition by display name.
    pub fn component_by_name(&self, name: &str) -> Option<&ComponentDef> {
        self.components.iter().find(|c| c.name == name)
    }

    /// Returns `true` when `node` can accept child widgets — either because its widget type
    /// is a built-in container, or because it is a [`Widget::ComponentInstance`] whose
    /// definition contains a [`Widget::ComponentSlot`].
    pub fn node_accepts_children(&self, node: &WidgetNode) -> bool {
        if node.widget.is_container() {
            return true;
        }
        if let Widget::ComponentInstance { component_id, .. } = &node.widget {
            return self
                .component_by_id(component_id)
                .is_some_and(ComponentDef::has_slot);
        }
        false
    }

    /// Counts how many [`Widget::ComponentInstance`] nodes reference `id` across all screens
    /// and component definitions (including inside state variants).
    pub fn component_instance_count(&self, id: &ComponentId) -> usize {
        fn count_in(node: &WidgetNode, id: &ComponentId) -> usize {
            let mut n = usize::from(matches!(
                &node.widget,
                Widget::ComponentInstance { component_id, .. } if component_id == id
            ));
            for child in &node.children {
                n += count_in(child, id);
            }
            for variant in node.states.values() {
                n += count_in(variant, id);
            }
            n
        }
        let in_screens: usize = self.screens.iter().map(|s| count_in(&s.root, id)).sum();
        let in_comps: usize = self.components.iter().map(|c| count_in(&c.root, id)).sum();
        in_screens + in_comps
    }

    /// Generates a unique component display name derived from `base` (e.g. `"Card"`, `"Card 2"`).
    pub fn unique_component_name(&self, base: &str) -> String {
        let trimmed = base.trim();
        let base = if trimmed.is_empty() {
            "Component"
        } else {
            trimmed
        };
        let taken: HashSet<&str> = self.components.iter().map(|c| c.name.as_str()).collect();
        if !taken.contains(base) {
            return base.to_string();
        }
        let mut n = 2_usize;
        loop {
            let candidate = format!("{base} {n}");
            if !taken.contains(candidate.as_str()) {
                return candidate;
            }
            n += 1;
        }
    }

    /// Deletes the component with `id`, optionally detaching all instances in-place into
    /// regular widgets before removing the definition.
    pub fn delete_component(&mut self, id: &ComponentId, detach_instances: bool) -> bool {
        let Some(pos) = self.components.iter().position(|c| &c.id == id) else {
            return false;
        };
        if detach_instances {
            let snapshot = self.clone();
            fn detach_in(node: &mut WidgetNode, id: &ComponentId, snapshot: &Project) {
                if let Widget::ComponentInstance { component_id, .. } = &node.widget
                    && component_id == id
                    && let Some(mat) = materialize_component_instance(snapshot, node)
                {
                    *node = mat;
                    return;
                }
                for child in &mut node.children {
                    detach_in(child, id, snapshot);
                }
                for variant in node.states.values_mut() {
                    detach_in(variant, id, snapshot);
                }
            }
            for screen in &mut self.screens {
                detach_in(&mut screen.root, id, &snapshot);
            }
            for comp in &mut self.components {
                if &comp.id != id {
                    detach_in(&mut comp.root, id, &snapshot);
                }
            }
        }
        self.components.remove(pos);
        true
    }

    /// Finds a node by ID across all screens, components, and state subtrees.
    pub fn find_node(&self, id: &str) -> Option<&WidgetNode> {
        self.screens
            .iter()
            .find_map(|s| s.root.find_node(id))
            .or_else(|| self.components.iter().find_map(|c| c.root.find_node(id)))
    }

    /// Finds a node by ID mutably across all screens, components, and state subtrees.
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        if let Some(found) = self
            .screens
            .iter_mut()
            .find_map(|s| s.root.find_node_mut(id))
        {
            return Some(found);
        }
        self.components
            .iter_mut()
            .find_map(|c| c.root.find_node_mut(id))
    }

    /// Counts all unbound, non-empty localizable string properties across every
    /// screen and reusable component definition.
    pub fn count_extractable_strings(&self) -> usize {
        fn count_in(node: &WidgetNode) -> usize {
            let own = localizable_widget_fields(&node.widget)
                .into_iter()
                .filter(|(prop, val)| !val.trim().is_empty() && !node.bindings.contains_key(*prop))
                .count();
            own + node.children.iter().map(count_in).sum::<usize>()
        }

        let screen_total: usize = self.screens.iter().map(|s| count_in(&s.root)).sum();
        let comp_total: usize = self.components.iter().map(|c| count_in(&c.root)).sum();
        screen_total + comp_total
    }

    /// Extracts every unbound, non-empty localizable string across all screens
    /// and reusable components into the primary locale's `.ftl` bundle and binds
    /// each widget property to `i18n:<key>`. Returns the number of properties bound.
    pub fn extract_all_localizable_strings(&mut self) -> usize {
        fn extract_in(node: &mut WidgetNode, i18n: &mut ProjectI18n) -> usize {
            let mut bound = 0usize;
            let preferred = node
                .name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_default();
            let fields: Vec<(&'static str, String)> = localizable_widget_fields(&node.widget)
                .into_iter()
                .filter(|(prop, val)| !val.trim().is_empty() && !node.bindings.contains_key(*prop))
                .map(|(prop, val)| (prop, val.to_string()))
                .collect();
            for (prop, val) in fields {
                let key = i18n.extract_or_reuse_key(&preferred, &val);
                node.bindings
                    .insert(prop.to_string(), super::format_i18n_binding(&key));
                bound += 1;
            }
            for child in &mut node.children {
                bound += extract_in(child, i18n);
            }
            bound
        }

        if self.count_extractable_strings() == 0 {
            return 0;
        }
        self.i18n.fluent_enabled = true;
        let primary = self.i18n.primary_locale_tag();
        self.i18n.locales.entry(primary).or_default();

        let mut total = 0usize;
        for screen in &mut self.screens {
            total += extract_in(&mut screen.root, &mut self.i18n);
        }
        for comp in &mut self.components {
            total += extract_in(&mut comp.root, &mut self.i18n);
        }
        total
    }

    /// Renames a screen and updates all `NavigateTo`, `PresentOverlay`, and
    /// `preview_underneath` references across the project.
    /// Returns `false` if the old name wasn't found.
    pub fn rename_screen(&mut self, old_name: &str, new_name: &str) -> bool {
        let found = self.screens.iter_mut().any(|s| {
            if s.name == old_name {
                s.name = new_name.to_string();
                true
            } else {
                false
            }
        });
        if !found {
            return false;
        }
        // Update all NavigateTo / PresentOverlay / preview_underneath references
        for screen in &mut self.screens {
            if screen.preview_underneath.as_deref() == Some(old_name) {
                screen.preview_underneath = Some(new_name.to_string());
            }
            update_nav_refs(&mut screen.root, old_name, new_name);
        }
        for comp in &mut self.components {
            update_nav_refs(&mut comp.root, old_name, new_name);
        }
        true
    }

    /// Returns all navigation references (`NavigateTo`) that point to non-existent screens.
    pub fn broken_nav_refs(&self) -> Vec<BrokenNavRef> {
        let screen_names: HashSet<&str> = self.screens.iter().map(|s| s.name.as_str()).collect();
        let mut broken = Vec::new();
        for screen in &self.screens {
            collect_broken_refs(&screen.name, &screen.root, &screen_names, &mut broken);
        }
        for comp in &self.components {
            let label = format!("Component \u{201C}{}\u{201D}", comp.name);
            collect_broken_refs(&label, &comp.root, &screen_names, &mut broken);
        }
        broken
    }

    /// Returns all `EventAction::PresentOverlay` references across the project
    /// in deterministic tree order, analogous to [`nav_edges`](Self::nav_edges)
    /// and [`broken_nav_refs`](Self::broken_nav_refs).
    pub fn overlay_refs(&self) -> Vec<OverlayRef> {
        let mut refs = Vec::new();
        let mut visited = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_overlay_refs(
                screen_idx,
                &screen.name,
                &screen.root,
                None,
                &self.screens,
                &self.components,
                &mut visited,
                &mut refs,
            );
        }
        refs
    }

    /// Returns all `PresentOverlay` references that target a non-existent screen.
    pub fn broken_overlay_refs(&self) -> Vec<BrokenNavRef> {
        self.overlay_refs()
            .into_iter()
            .filter(|r| r.target_screen_idx.is_none())
            .map(|r| BrokenNavRef {
                source_screen: r.source_screen_name,
                node_id: r.source_node_id,
                event_name: r.event_name,
                target_screen: r.target_screen_name,
            })
            .collect()
    }

    /// Design lint (§1.8 / §1.14): returns names of overlay screens that have
    /// no dismiss path (`effective_dismiss_on_backdrop() == false` and no
    /// visible `EventAction::DismissOverlay` wired inside them).
    pub fn overlay_screens_without_dismiss(&self) -> Vec<String> {
        self.screens
            .iter()
            .filter(|s| {
                s.is_overlay()
                    && !s.effective_dismiss_on_backdrop()
                    && !subtree_has_visible_dismiss(&s.root, &self.components, &mut Vec::new())
            })
            .map(|s| s.name.clone())
            .collect()
    }

    /// Resolves which screen index should render dimmed underneath the overlay
    /// screen at `screen_idx` on the canvas (or as the base page when launching
    /// Live Preview directly on an overlay screen).
    ///
    /// Order: explicit `preview_underneath` (if present and != `screen_idx`) →
    /// project's start screen (if != `screen_idx`) → first non-overlay screen
    /// != `screen_idx` → first other screen != `screen_idx`.
    pub fn resolve_preview_underneath(&self, screen_idx: usize) -> Option<usize> {
        let screen = self.screens.get(screen_idx)?;
        if let Some(ref name) = screen.preview_underneath
            && let Some(idx) = self.screens.iter().position(|s| s.name == *name)
            && idx != screen_idx
        {
            return Some(idx);
        }
        if let Some(start_idx) = self.screens.iter().position(|s| s.is_start)
            && start_idx != screen_idx
        {
            return Some(start_idx);
        }
        if let Some(page_idx) = self
            .screens
            .iter()
            .enumerate()
            .find(|&(i, s)| i != screen_idx && !s.is_overlay() && !s.is_window())
            .map(|(i, _)| i)
        {
            return Some(page_idx);
        }
        self.screens
            .iter()
            .enumerate()
            .find(|&(i, _)| i != screen_idx)
            .map(|(i, _)| i)
    }

    /// Returns `(screen_name, node_name, event_name)` for any widget carrying
    /// [`EventAction::ToggleColorScheme`] while the project is in
    /// [`AppearanceMode::Single`] (where toggling has no effect).
    pub fn inactive_color_scheme_toggles(&self) -> Vec<(String, String, String)> {
        if self.is_adaptive() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for screen in &self.screens {
            collect_color_scheme_toggles(&screen.name, &screen.root, &mut out);
        }
        for comp in &self.components {
            let label = format!("Component \u{201C}{}\u{201D}", comp.name);
            collect_color_scheme_toggles(&label, &comp.root, &mut out);
        }
        out
    }

    /// Performs a case-insensitive substring search across every widget
    /// in every screen. Matches against the widget's display name (custom
    /// `name` or fallback type name), its type, and any embedded text
    /// content returned by [`Widget::searchable_text`].
    ///
    /// Returns results in tree order, screen by screen. An empty query
    /// returns an empty vector — search is opt-in, not "show everything".
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let needle = trimmed.to_lowercase();
        let mut hits = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_hits(
                &needle,
                screen_idx,
                None,
                &screen.name,
                &screen.root,
                &self.components,
                &mut hits,
            );
        }
        for comp in &self.components {
            let label = format!("Component: {}", comp.name);
            collect_hits(
                &needle,
                0,
                Some(&comp.id),
                &label,
                &comp.root,
                &self.components,
                &mut hits,
            );
        }
        hits
    }

    /// Collects every `EventAction::NavigateTo` binding across all screens in
    /// deterministic tree order. Shared by the Inspector, Flow view, Live
    /// Preview, and export codegen.
    pub fn nav_edges(&self) -> Vec<NavEdge> {
        let mut edges = Vec::new();
        let mut visited = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_nav_edges(
                screen_idx,
                &screen.name,
                &screen.root,
                None,
                &self.screens,
                &self.components,
                self.default_transition,
                &mut visited,
                &mut edges,
            );
        }
        edges
    }

    /// Every distinct `EventAction::Handler` name wired on visible widgets
    /// across all screens.
    pub fn widget_fired_events(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for screen in &self.screens {
            collect_visible_handler_events(&screen.root, &mut out);
        }
        for comp in &self.components {
            collect_visible_handler_events(&comp.root, &mut out);
        }
        out
    }

    /// Every distinct named event triggered by any visible widget, keyboard
    /// shortcut, toast action button, or confirmation guard cancel event.
    pub fn triggered_events(&self) -> BTreeSet<String> {
        let mut out = self.widget_fired_events();
        for sc in &self.keyboard_shortcuts {
            if !sc.event.trim().is_empty() {
                out.insert(sc.event.clone());
            }
        }
        for toast in self.toast_reactions.values() {
            if let Some(ref action) = toast.action
                && !action.event.trim().is_empty()
            {
                out.insert(action.event.clone());
            }
        }
        for guard in self.confirmation_guards.values() {
            if let Some(ref cancel_event) = guard.cancel_event
                && !cancel_event.trim().is_empty()
            {
                out.insert(cancel_event.clone());
            }
        }
        out
    }

    /// Returns `(screen_name, widget_display_name)` for every visible widget
    /// that fires the named event `event`.
    pub fn widgets_firing_event(&self, event: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for screen in &self.screens {
            collect_widgets_firing_event(&screen.name, &screen.root, event, &mut out);
        }
        for comp in &self.components {
            let label = format!("Component: {}", comp.name);
            collect_widgets_firing_event(&label, &comp.root, event, &mut out);
        }
        out
    }

    /// Returns the first configured app shortcut bound to `event`, if any.
    pub fn shortcut_for_event(&self, event: &str) -> Option<&KeyboardShortcut> {
        self.keyboard_shortcuts.iter().find(|sc| sc.event == event)
    }

    /// Returns the first configured app shortcut matching any `Handler` event
    /// wired on `node`, if any (§1.19).
    pub fn shortcut_for_node(&self, node: &WidgetNode) -> Option<&KeyboardShortcut> {
        for action in node.events.values() {
            if let EventAction::Handler { name, .. } = action
                && let Some(sc) = self.shortcut_for_event(name)
            {
                return Some(sc);
            }
        }
        None
    }

    /// Returns the first configured app shortcut for any `Handler` event on
    /// `node`, formatted for display (used to auto-populate §1.20 tooltips).
    pub fn auto_shortcut_hint_for_node(&self, node: &WidgetNode) -> Option<String> {
        self.shortcut_for_node(node)
            .map(KeyboardShortcut::display_string)
    }

    /// Returns all design lints across toast reactions, confirmation guards,
    /// and keyboard shortcuts (§1.17–§1.19).
    pub fn reaction_lints(&self) -> Vec<ReactionLint> {
        let mut lints = Vec::new();
        let widget_events = self.widget_fired_events();
        let triggered = self.triggered_events();

        // Duplicate keyboard shortcuts (Error) & platform conflicts (Warning) &
        // orphaned shortcuts (Warning).
        let mut seen_combos: BTreeMap<(Vec<ShortcutModifier>, String), Vec<String>> =
            BTreeMap::new();
        for sc in &self.keyboard_shortcuts {
            seen_combos
                .entry(sc.canonical_combo())
                .or_default()
                .push(sc.event.clone());
            if let Some(reason) = sc.platform_conflict_warning() {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: sc.event.clone(),
                    message: format!("{}: {reason}", sc.display_string()),
                });
            }
            if !sc.event.trim().is_empty() && !widget_events.contains(&sc.event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: sc.event.clone(),
                    message: format!(
                        "Shortcut {} fires `{}` which no widget triggers",
                        sc.display_string(),
                        sc.event
                    ),
                });
            }
        }
        for ((mods, key), events) in seen_combos {
            if events.len() > 1 {
                let sample = KeyboardShortcut::new(key, mods, "");
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Error,
                    event: events[0].clone(),
                    message: format!(
                        "Duplicate shortcut {} bound to {}",
                        sample.display_string(),
                        events.join(", ")
                    ),
                });
            }
        }

        // Orphaned toast reactions & confirmation guards.
        for event in self.toast_reactions.keys() {
            if !triggered.contains(event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: event.clone(),
                    message: format!("Toast reaction for `{event}` has no trigger"),
                });
            }
        }
        for event in self.confirmation_guards.keys() {
            if !triggered.contains(event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: event.clone(),
                    message: format!("Confirmation guard for `{event}` has no trigger"),
                });
            }
        }

        // Unguarded destructive events & destructive events without undo toast.
        for event in &widget_events {
            if is_destructive_event_name(event) {
                if !self.confirmation_guards.contains_key(event) {
                    lints.push(ReactionLint {
                        severity: ReactionLintSeverity::Info,
                        event: event.clone(),
                        message: format!("Destructive event `{event}` has no confirmation guard"),
                    });
                }
                let has_undo_toast = self
                    .toast_reactions
                    .get(event)
                    .is_some_and(|t| t.action.is_some());
                if !has_undo_toast {
                    lints.push(ReactionLint {
                        severity: ReactionLintSeverity::Info,
                        event: event.clone(),
                        message: format!(
                            "Destructive event `{event}` has no toast with an undo action"
                        ),
                    });
                }
            }
        }

        lints
    }
}

fn collect_visible_handler_events(node: &WidgetNode, out: &mut BTreeSet<String>) {
    if node.hidden {
        return;
    }
    for action in node.events.values() {
        if let EventAction::Handler { name, .. } = action
            && !name.trim().is_empty()
        {
            out.insert(name.clone());
        }
    }
    for child in &node.children {
        collect_visible_handler_events(child, out);
    }
    for variant in node.states.values() {
        collect_visible_handler_events(variant, out);
    }
}

fn collect_widgets_firing_event(
    screen_name: &str,
    node: &WidgetNode,
    event: &str,
    out: &mut Vec<(String, String)>,
) {
    if node.hidden {
        return;
    }
    if node
        .events
        .values()
        .any(|a| matches!(a, EventAction::Handler { name, .. } if name == event))
    {
        out.push((screen_name.to_string(), node.display_name().to_string()));
    }
    for child in &node.children {
        collect_widgets_firing_event(screen_name, child, event, out);
    }
    for variant in node.states.values() {
        collect_widgets_firing_event(screen_name, variant, event, out);
    }
}

/// One `EventAction::NavigateTo` binding projected as a directed screen edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavEdge {
    pub source_screen_idx: usize,
    pub source_screen_name: String,
    pub source_node_id: String,
    pub source_widget_label: String,
    pub event_name: String,
    pub target_screen_name: String,
    pub target_screen_idx: Option<usize>,
    pub mode: NavMode,
    pub transition_override: Option<NavTransitionKind>,
    pub effective_transition: NavTransitionKind,
}

#[allow(clippy::too_many_arguments)]
fn collect_nav_edges(
    source_screen_idx: usize,
    source_screen_name: &str,
    node: &WidgetNode,
    anchor_node_id: Option<&str>,
    screens: &[Screen],
    components: &[ComponentDef],
    default_transition: NavTransitionKind,
    visited: &mut Vec<ComponentId>,
    out: &mut Vec<NavEdge>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::NavigateTo {
            screen,
            mode,
            transition,
        } = action
        {
            let target_screen_idx = screens.iter().position(|s| s.name == *screen);
            let searchable = node.widget.searchable_text();
            let widget_label = node
                .name
                .clone()
                .or_else(|| {
                    let t = searchable.trim();
                    (!t.is_empty()).then(|| t.to_string())
                })
                .unwrap_or_else(|| node.widget.type_name().to_string());
            out.push(NavEdge {
                source_screen_idx,
                source_screen_name: source_screen_name.to_string(),
                source_node_id: anchor_node_id.unwrap_or(&node.id.0).to_string(),
                source_widget_label: widget_label,
                event_name: event_name.clone(),
                target_screen_name: screen.clone(),
                target_screen_idx,
                mode: *mode,
                transition_override: *transition,
                effective_transition: transition.unwrap_or(default_transition),
            });
        }
    }
    if let Widget::ComponentInstance { component_id, .. } = &node.widget
        && !visited.iter().any(|id| id == component_id)
        && let Some(def) = components.iter().find(|c| c.id == *component_id)
    {
        visited.push(component_id.clone());
        collect_nav_edges(
            source_screen_idx,
            source_screen_name,
            &def.root,
            Some(anchor_node_id.unwrap_or(&node.id.0)),
            screens,
            components,
            default_transition,
            visited,
            out,
        );
        visited.pop();
    }
    for child in &node.children {
        collect_nav_edges(
            source_screen_idx,
            source_screen_name,
            child,
            anchor_node_id,
            screens,
            components,
            default_transition,
            visited,
            out,
        );
    }
    for variant in node.states.values() {
        collect_nav_edges(
            source_screen_idx,
            source_screen_name,
            variant,
            anchor_node_id,
            screens,
            components,
            default_transition,
            visited,
            out,
        );
    }
}

/// A single match returned by [`Project::search`].
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// Index of the screen that contains the match (unused when `component_id` is `Some`).
    pub screen_idx: usize,
    /// When `Some`, this match lives inside a reusable [`ComponentDef`] master tree.
    pub component_id: Option<ComponentId>,
    /// Name of the screen or component (for display in result rows).
    pub screen_name: String,
    /// The matching node's ID — navigation target.
    pub node_id: String,
    /// The node's display name (custom name or widget type fallback).
    pub display_name: String,
    /// The widget type name (e.g., "Button").
    pub type_name: &'static str,
    /// A short excerpt of the matched text content, if it was the text
    /// (not the display name or type) that matched. `None` if the match
    /// came from the display name or type alone.
    pub snippet: Option<String>,
}

/// Walks a widget subtree collecting search hits. `needle` must already
/// be lowercased by the caller.
fn collect_hits(
    needle: &str,
    screen_idx: usize,
    component_id: Option<&ComponentId>,
    screen_name: &str,
    node: &WidgetNode,
    components: &[ComponentDef],
    hits: &mut Vec<SearchHit>,
) {
    let display = if let Some(name) = node.name.as_deref() {
        name.to_string()
    } else if let Widget::ComponentInstance {
        component_id: cid, ..
    } = &node.widget
    {
        components
            .iter()
            .find(|c| &c.id == cid)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Missing Component".to_string())
    } else {
        node.display_name().to_string()
    };
    let type_name = node.widget.type_name();
    let searchable = node.widget.searchable_text();

    let name_match = display.to_lowercase().contains(needle);
    let type_match = type_name.to_lowercase().contains(needle);
    let text_match = !searchable.is_empty() && searchable.to_lowercase().contains(needle);

    if name_match || type_match || text_match {
        let snippet = if text_match && !name_match {
            Some(excerpt_around(&searchable, needle, 40))
        } else {
            None
        };
        hits.push(SearchHit {
            screen_idx,
            component_id: component_id.cloned(),
            screen_name: screen_name.to_string(),
            node_id: node.id.0.clone(),
            display_name: display,
            type_name,
            snippet,
        });
    }

    for child in &node.children {
        collect_hits(
            needle,
            screen_idx,
            component_id,
            screen_name,
            child,
            components,
            hits,
        );
    }
    for variant in node.states.values() {
        collect_hits(
            needle,
            screen_idx,
            component_id,
            screen_name,
            variant,
            components,
            hits,
        );
    }
}

/// Extracts a short window of text around the first occurrence of `needle`
/// (case-insensitive) in `haystack`, so the result row can show context
/// without wrapping. Falls back to the trimmed full string if `needle`
/// doesn't occur (should only happen in boundary / unicode edge cases).
fn excerpt_around(haystack: &str, needle: &str, max_len: usize) -> String {
    let lower = haystack.to_lowercase();
    let Some(pos) = lower.find(needle) else {
        return haystack.chars().take(max_len).collect();
    };
    // Convert byte positions to char boundaries. Widget text is typically
    // short enough that this quick pass is fine.
    let chars: Vec<(usize, char)> = haystack.char_indices().collect();
    let start_char = chars.iter().rposition(|(i, _)| *i <= pos).unwrap_or(0);
    let half = max_len / 2;
    let from = start_char.saturating_sub(half);
    let to = (start_char + half).min(chars.len());
    let mut out: String = chars[from..to].iter().map(|(_, c)| *c).collect();
    if from > 0 {
        out.insert(0, '\u{2026}');
    }
    if to < chars.len() {
        out.push('\u{2026}');
    }
    out
}

/// A navigation reference that points to a screen that doesn't exist.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenNavRef {
    /// The screen containing the broken reference.
    pub source_screen: String,
    /// The node ID with the broken event binding.
    pub node_id: String,
    /// The event name (e.g., "on_click").
    pub event_name: String,
    /// The target screen name that doesn't exist.
    pub target_screen: String,
}

/// One `EventAction::PresentOverlay` binding projected as a directed reference.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayRef {
    pub source_screen_idx: usize,
    pub source_screen_name: String,
    pub source_node_id: String,
    pub source_widget_label: String,
    pub event_name: String,
    pub target_screen_name: String,
    pub target_screen_idx: Option<usize>,
    pub presentation_override: Option<ScreenPresentation>,
    pub effective_presentation: ScreenPresentation,
}

#[allow(clippy::too_many_arguments)]
fn collect_overlay_refs(
    source_screen_idx: usize,
    source_screen_name: &str,
    node: &WidgetNode,
    anchor_node_id: Option<&str>,
    screens: &[Screen],
    components: &[ComponentDef],
    visited: &mut Vec<ComponentId>,
    out: &mut Vec<OverlayRef>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::PresentOverlay {
            screen,
            presentation,
        } = action
        {
            let target_screen_idx = screens.iter().position(|s| s.name == *screen);
            let target_pres = target_screen_idx
                .and_then(|i| screens.get(i))
                .map(|s| s.presentation.clone())
                .filter(ScreenPresentation::is_overlay)
                .unwrap_or_else(ScreenPresentation::modal);
            let effective_presentation = presentation
                .clone()
                .filter(ScreenPresentation::is_overlay)
                .unwrap_or(target_pres);
            let searchable = node.widget.searchable_text();
            let widget_label = node
                .name
                .clone()
                .or_else(|| {
                    let t = searchable.trim();
                    (!t.is_empty()).then(|| t.to_string())
                })
                .unwrap_or_else(|| node.widget.type_name().to_string());
            out.push(OverlayRef {
                source_screen_idx,
                source_screen_name: source_screen_name.to_string(),
                source_node_id: anchor_node_id.unwrap_or(&node.id.0).to_string(),
                source_widget_label: widget_label,
                event_name: event_name.clone(),
                target_screen_name: screen.clone(),
                target_screen_idx,
                presentation_override: presentation.clone(),
                effective_presentation,
            });
        }
    }
    if let Widget::ComponentInstance { component_id, .. } = &node.widget
        && !visited.iter().any(|id| id == component_id)
        && let Some(def) = components.iter().find(|c| c.id == *component_id)
    {
        visited.push(component_id.clone());
        collect_overlay_refs(
            source_screen_idx,
            source_screen_name,
            &def.root,
            Some(anchor_node_id.unwrap_or(&node.id.0)),
            screens,
            components,
            visited,
            out,
        );
        visited.pop();
    }
    for child in &node.children {
        collect_overlay_refs(
            source_screen_idx,
            source_screen_name,
            child,
            anchor_node_id,
            screens,
            components,
            visited,
            out,
        );
    }
    for variant in node.states.values() {
        collect_overlay_refs(
            source_screen_idx,
            source_screen_name,
            variant,
            anchor_node_id,
            screens,
            components,
            visited,
            out,
        );
    }
}

fn subtree_has_visible_dismiss(
    node: &WidgetNode,
    components: &[ComponentDef],
    visited: &mut Vec<ComponentId>,
) -> bool {
    if node.hidden {
        return false;
    }
    if node
        .events
        .values()
        .any(|a| matches!(a, EventAction::DismissOverlay))
    {
        return true;
    }
    if let Widget::ComponentInstance { component_id, .. } = &node.widget
        && !visited.iter().any(|id| id == component_id)
        && let Some(def) = components.iter().find(|c| c.id == *component_id)
    {
        visited.push(component_id.clone());
        let found = subtree_has_visible_dismiss(&def.root, components, visited);
        visited.pop();
        if found {
            return true;
        }
    }
    node.children
        .iter()
        .any(|c| subtree_has_visible_dismiss(c, components, visited))
}

/// Recursively updates `NavigateTo` and `PresentOverlay` references in a widget tree.
fn update_nav_refs(node: &mut WidgetNode, old_name: &str, new_name: &str) {
    for action in node.events.values_mut() {
        match action {
            EventAction::NavigateTo { screen, .. } | EventAction::PresentOverlay { screen, .. }
                if screen == old_name =>
            {
                *screen = new_name.to_string();
            }
            _ => {}
        }
    }
    for child in &mut node.children {
        update_nav_refs(child, old_name, new_name);
    }
    for variant in node.states.values_mut() {
        update_nav_refs(variant, old_name, new_name);
    }
}

/// Recursively collects broken navigation references.
fn collect_broken_refs(
    source_screen: &str,
    node: &WidgetNode,
    valid_screens: &HashSet<&str>,
    broken: &mut Vec<BrokenNavRef>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::NavigateTo { screen, .. } = action
            && !valid_screens.contains(screen.as_str())
        {
            broken.push(BrokenNavRef {
                source_screen: source_screen.to_string(),
                node_id: node.id.0.clone(),
                event_name: event_name.clone(),
                target_screen: screen.clone(),
            });
        }
    }
    for child in &node.children {
        collect_broken_refs(source_screen, child, valid_screens, broken);
    }
    for variant in node.states.values() {
        collect_broken_refs(source_screen, variant, valid_screens, broken);
    }
}

/// Returns the localizable `(prop_key, value)` string fields for a widget.
fn localizable_widget_fields(widget: &Widget) -> Vec<(&'static str, &str)> {
    match widget {
        Widget::Label { text } | Widget::RichLabel { text } => vec![("text", text.as_str())],
        Widget::Button { text, .. } => vec![("text", text.as_str())],
        Widget::Checkbox { label, .. } | Widget::Toggle { label, .. } => {
            vec![("label", label.as_str())]
        }
        Widget::TextInput { placeholder, .. }
        | Widget::TextArea { placeholder, .. }
        | Widget::Select { placeholder, .. }
        | Widget::Combobox { placeholder, .. }
        | Widget::DatePicker { placeholder, .. } => vec![("placeholder", placeholder.as_str())],
        Widget::ProgressBar { label, .. } | Widget::Spinner { label, .. } => label
            .as_deref()
            .map(|l| vec![("label", l)])
            .unwrap_or_default(),
        Widget::Badge { text, .. } | Widget::Chip { text, .. } => vec![("text", text.as_str())],
        Widget::IconButton { label, .. } => vec![("label", label.as_str())],
        _ => Vec::new(),
    }
}

/// Recursively collects widgets carrying [`EventAction::ToggleColorScheme`].
fn collect_color_scheme_toggles(
    source_screen: &str,
    node: &WidgetNode,
    out: &mut Vec<(String, String, String)>,
) {
    for (event_name, action) in &node.events {
        if matches!(action, EventAction::ToggleColorScheme) {
            out.push((
                source_screen.to_string(),
                node.display_name().to_string(),
                event_name.clone(),
            ));
        }
    }
    for child in &node.children {
        collect_color_scheme_toggles(source_screen, child, out);
    }
    for variant in node.states.values() {
        collect_color_scheme_toggles(source_screen, variant, out);
    }
}
