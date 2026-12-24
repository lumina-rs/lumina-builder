//! Studio Theme — the visual identity of Lumina Builder.
//!
//! Warm stone neutrals with an amber accent. Designed for sustained focus
//! during long design sessions — dense enough for a professional tool,
//! warm enough to feel crafted rather than clinical.
//!
//! Four variants: **Studio Light**, **Studio Dark**, **True Black** (OLED),
//! and **High Contrast** — each independently designed. True Black uses pure
//! black (#000000) canvas for OLED energy savings. High Contrast maximizes
//! legibility with pure white text on near-black, strong borders, and
//! color-blind safe semantics (blue for success instead of green).
//!
//! Four size presets: **Compact**, **Default**, **Large**, **Extra Large** —
//! scaling text and interactive targets for accessibility without changing
//! the design language.

use lumina::Color;
use std::time::Duration;

use lumina_ui::theme::{
    BadgeTheme, BreadcrumbTheme, ButtonTheme, CheckboxTheme, CodeEditorTheme, ControlPlacement,
    ControlShape, DialogTheme, DragTheme, FocusIndicatorStyle, FocusRingTheme, IconButtonMetrics,
    InteractionStates, LabelTheme, ListTheme, MenuBarTheme, MenuTheme, PanelTheme, ProgressTheme,
    RadioTheme, RadiusScale, ScrollViewTheme, SelectTheme, ShadowLevel, ShadowPreset,
    ShortcutTheme, SliderTheme, SpacingScale, SplitViewTheme, StatusBarTheme, TableTheme,
    TabsTheme, TextInputTheme, TextTier, Theme, ThemeColors, ThemeTiming, ThumbMaterial,
    ThumbVisuals, ToastTheme, ToggleTheme, ToolbarTheme, TooltipTheme, TypeRamp, TypeScale,
    accessible_ink, composite_over, contrast_ratio, derive_focus_ring, tinted_surface,
};

// =============================================================================
// Accessible Chrome Color Helpers
// =============================================================================

/// Returns an opaque ink color derived from `accent` that meets WCAG AA
/// (`>= 4.5:1`) over `surface`.
///
/// Leaves accents that already clear `4.5:1` untouched (e.g. Studio Dark amber
/// on dark surfaces) and minimally nudges lightness via OKLCH when a bright
/// fill accent (such as Studio Light's `#E2BA5A`) would otherwise be unreadable
/// as foreground text or iconography.
pub fn accent_ink(accent: Color, surface: Color) -> Color {
    accessible_ink(accent, surface, 4.5)
}

/// Returns `(background, foreground)` for a tinted accent badge/pill over
/// `surface`, ensuring both a perceptible tint step and WCAG AA (`>= 4.5:1`)
/// foreground ink contrast across light, dark, and high-contrast themes.
pub fn accent_pill(accent: Color, surface: Color, base_alpha: f32) -> (Color, Color) {
    let opaque_surface = Color::linear(
        surface.linear_r().clamp(0.0, 1.0),
        surface.linear_g().clamp(0.0, 1.0),
        surface.linear_b().clamp(0.0, 1.0),
        1.0,
    );
    let mut alpha = base_alpha.clamp(0.0, 1.0);
    // Bright accents on light surfaces wash out at low linear alpha (e.g.
    // #E2BA5A@0.12 over #FEFDFC is only 1.06:1). Boost tint opacity until the
    // pill separates visibly from the surrounding surface.
    if contrast_ratio(accent.with_alpha(alpha), opaque_surface) < 1.16 {
        alpha = (alpha * 2.6).clamp(0.32, 0.48);
    }
    let tint = tinted_surface(accent, opaque_surface, alpha, 0.0);
    (tint.background, tint.ink)
}

/// Returns `(background, foreground, indicator)` for an active sidebar/list
/// row (Screens list, Preferences categories, search results), respecting the
/// active theme's `list.selected_background` / `list.selected_text` while
/// guaranteeing a WCAG 1.4.11 (`>= 3.0:1`) accent bar and readable label ink.
pub fn selected_row_colors(theme: &dyn Theme) -> (Color, Color, Color) {
    let tc = theme.colors();
    let list = theme.list();
    let bg = list.selected_background.unwrap_or(tc.selection);
    let eff_bg = composite_over(bg, tc.surface);
    let raw_fg = list.selected_text.unwrap_or(tc.text);
    let fg = if contrast_ratio(raw_fg, eff_bg) >= 4.5 {
        raw_fg
    } else {
        accessible_ink(raw_fg, eff_bg, 4.5)
    };
    let bar = accessible_ink(tc.primary, eff_bg, 3.0);
    (bg, fg, bar)
}

// =============================================================================
// Studio Light Palette
// =============================================================================

/// Studio Light color palette — warm stone neutrals with amber accent.
#[allow(missing_docs, dead_code)]
pub mod light {
    use lumina::Color;

    // Canvas
    pub const CANVAS: Color = Color::WHITE;

    // Chrome surfaces (warm off-white, stone undertone)
    pub const SURFACE_0: Color = Color::hex(0xF7F6F5); // #F7F6F5 — page bg, subtle warm white
    pub const SURFACE_1: Color = Color::hex(0xFEFDFC); // #FEFDFC — panels, nearly white, lifted
    pub const SURFACE_2: Color = Color::hex(0xF0EEEA); // #F0EEEA — input wells
    pub const SURFACE_3: Color = Color::hex(0xE8E6E1); // #E8E6E1 — hover

    // Borders
    pub const BORDER: Color = Color::hex(0xD8D5CF); // #D8D5CF — decorative panel hairlines
    pub const BORDER_SUBTLE: Color = Color::hex(0xE8E6E1); // #E8E6E1
    pub const CONTROL_BORDER: Color = Color::hex(0x8A867E); // #8A867E — >= 3.1:1 interactive control rims

    // Text
    pub const TEXT_PRIMARY: Color = Color::hex(0x1C1B19); // #1C1B19
    pub const TEXT_SECONDARY: Color = Color::hex(0x63605A); // #63605A — >= 5.0:1 even on SURFACE_3 hover
    pub const TEXT_TERTIARY: Color = Color::hex(0x76726C); // #76726C — >= 4.1:1 on SURFACE_2

    // Accent (amber / golden light)
    pub const ACCENT: Color = Color::hex(0xE2BA5A); // #E2BA5A — warm golden amber fill
    pub const ACCENT_HOVER: Color = Color::hex(0xD4AD4F); // #D4AD4F
    pub const ACCENT_PRESSED: Color = Color::hex(0xC59F45); // #C59F45
    pub const ACCENT_SUBTLE: Color = Color::hex(0xF3E2B5); // #F3E2B5 — distinct warm selection tint
    pub const ACCENT_TEXT: Color = Color::hex(0x1C1B19); // #1C1B19 — dark text for AA contrast on amber
    pub const ACCENT_SHORTCUT: Color = Color::hex(0x3B3219); // #3B3219 — >= 6.8:1 shortcut ink on amber
    pub const ACCENT_UI: Color = Color::hex(0x9C7100); // #9C7100 — >= 3.5:1 non-text UI amber on light surfaces

    // Semantic (all >= 4.5:1 on light surfaces and CVD-safe)
    pub const DANGER: Color = Color::hex(0xB93B25); // #B93B25
    pub const DANGER_SUBTLE: Color = Color::hex(0xFEF8F7); // #FEF8F7
    pub const SUCCESS: Color = Color::hex(0x3D7C3F); // #3D7C3F
    pub const SUCCESS_SUBTLE: Color = Color::hex(0xF7FBF7); // #F7FBF7
    pub const WARNING: Color = Color::hex(0x8E6400); // #8E6400 — >= 5.1:1 on light & warning tint
    pub const WARNING_SUBTLE: Color = Color::hex(0xFEFBF3); // #FEFBF3

    // Focus (>= 3.6:1 on SURFACE_2, >= 4.1:1 on SURFACE_1)
    pub const FOCUS_RING: Color = Color::hex(0x835D00).with_alpha(0.90);

    // Selection (distinct warm highlight on SURFACE_2 with 12.4:1 primary text contrast)
    pub const SELECTION: Color = Color::hex(0xE2BA5A).with_alpha(0.45);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::hex(0x000000).with_alpha(0.04);
    pub const PRESS_OVERLAY: Color = Color::hex(0x000000).with_alpha(0.08);

    // Disabled
    pub const DISABLED_BG: Color = Color::hex(0xF0EEEA); // #F0EEEA
    pub const DISABLED_TEXT: Color = Color::hex(0xB5B1AA); // #B5B1AA
    pub const TOGGLE_OFF: Color = Color::hex(0x8A867E); // #8A867E — >= 3.6:1 against white knob
}

// =============================================================================
// Studio Dark Palette
// =============================================================================

/// Studio Dark color palette — deep warm charcoal with bright amber accent.
///
/// Surfaces sit in the #2A–#48 range for a proper dark mode feel while
/// preserving the warm stone undertone (R > G > B bias throughout).
#[allow(missing_docs, dead_code)]
pub mod dark {
    use lumina::Color;

    // Canvas (slightly warmer/lighter than chrome — "work surface vs workbench")
    pub const CANVAS: Color = Color::hex(0x302E2A); // #302E2A

    // Chrome surfaces (deep warm charcoal)
    pub const SURFACE_0: Color = Color::hex(0x2A2825); // #2A2825 — darkest chrome
    pub const SURFACE_1: Color = Color::hex(0x33312D); // #33312D — panels
    pub const SURFACE_2: Color = Color::hex(0x3D3B36); // #3D3B36 — input wells
    pub const SURFACE_3: Color = Color::hex(0x48453F); // #48453F — hover

    // Borders
    pub const BORDER: Color = Color::hex(0x504D47); // #504D47
    pub const BORDER_SUBTLE: Color = Color::hex(0x3D3B36); // #3D3B36
    pub const CONTROL_BORDER: Color = Color::hex(0x8A867E); // #8A867E — >= 3.1:1 interactive control rims

    // Text (warm off-white, pulled back from pure white for comfort)
    pub const TEXT_PRIMARY: Color = Color::hex(0xEDECE9); // #EDECE9
    pub const TEXT_SECONDARY: Color = Color::hex(0xB8B6B0); // #B8B6B0 — >= 4.7:1 even on SURFACE_3 hover
    pub const TEXT_TERTIARY: Color = Color::hex(0x8C8881); // #8C8881 — >= 3.1:1 on SURFACE_2

    // Accent (warmer/brighter amber for dark backgrounds)
    pub const ACCENT: Color = Color::hex(0xF1CF88); // #F1CF88
    pub const ACCENT_HOVER: Color = Color::hex(0xF6DBA0); // #F6DBA0
    pub const ACCENT_PRESSED: Color = Color::hex(0xE5C47A); // #E5C47A
    pub const ACCENT_SUBTLE: Color = Color::hex(0x4F452B); // #4F452B — distinct amber-tinted dark surface
    pub const ACCENT_TEXT: Color = Color::hex(0x171613); // #171613 — dark for contrast on light amber
    pub const ACCENT_SHORTCUT: Color = Color::hex(0x2E2714); // #2E2714 — >= 9.5:1 shortcut ink on amber
    pub const ACCENT_UI: Color = Color::hex(0xF1CF88); // #F1CF88 — >= 5.6:1 on dark surfaces

    // Semantic
    pub const DANGER: Color = Color::hex(0xF1A18C); // #F1A18C
    pub const DANGER_SUBTLE: Color = Color::hex(0x382824); // #382824 — red-tinted dark surface
    pub const SUCCESS: Color = Color::hex(0xA2CFA4); // #A2CFA4
    pub const SUCCESS_SUBTLE: Color = Color::hex(0x263228); // #263228 — green-tinted dark surface
    pub const WARNING: Color = Color::hex(0xEBCF55); // #EBCF55
    pub const WARNING_SUBTLE: Color = Color::hex(0x383020); // #383020 — warm gold-tinted dark surface

    // Focus
    pub const FOCUS_RING: Color = Color::hex(0xF1CF88).with_alpha(0.5);

    // Selection (keeps TEXT_PRIMARY >= 4.9:1 on composited SURFACE_2)
    pub const SELECTION: Color = Color::hex(0xF1CF88).with_alpha(0.14);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.07);
    pub const PRESS_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.12);

    // Disabled
    pub const DISABLED_BG: Color = Color::hex(0x353330); // #353330
    pub const DISABLED_TEXT: Color = Color::hex(0x6B6862); // #6B6862
    pub const TOGGLE_OFF: Color = Color::hex(0x504D47); // #504D47 — >= 8.4:1 against white knob
}

// =============================================================================
// Studio True Black Palette (OLED)
// =============================================================================

/// Studio True Black color palette — pure black canvas for OLED energy savings.
///
/// Constraints vs Dark mode:
/// - Canvas and Surface-0 are pure black (#000000) — OLED pixels fully off
/// - Borders are brighter (primary separation mechanism, shadows are invisible)
/// - Text is slightly dimmer to reduce harsh contrast on black
/// - Shadows are zero or minimal (invisible against black)
/// - Accent is the same amber, slightly pulled back in intensity
#[allow(missing_docs, dead_code)]
pub mod trueblack {
    use lumina::Color;

    // Canvas — pure black, OLED pixels off
    pub const CANVAS: Color = Color::hex(0x000000); // #000000

    // Chrome surfaces — deep OLED steps above pure black
    pub const SURFACE_0: Color = Color::hex(0x000000); // #000000 — same as canvas
    pub const SURFACE_1: Color = Color::hex(0x161513); // #161513 — panels
    pub const SURFACE_2: Color = Color::hex(0x22201D); // #22201D — input wells
    pub const SURFACE_3: Color = Color::hex(0x2E2C28); // #2E2C28 — hover

    // Borders — visible separation on OLED where shadows are disabled
    pub const BORDER: Color = Color::hex(0x6E6C66); // #6E6C66 — >= 3.0:1 on SURFACE_2
    pub const BORDER_SUBTLE: Color = Color::hex(0x3E3C37); // #3E3C37
    pub const CONTROL_BORDER: Color = Color::hex(0x6E6C66); // #6E6C66

    // Text — dimmer than dark mode to reduce harsh contrast on pure black
    pub const TEXT_PRIMARY: Color = Color::hex(0xECEBEA); // #ECEBEA
    pub const TEXT_SECONDARY: Color = Color::hex(0xC1BFBB); // #C1BFBB
    pub const TEXT_TERTIARY: Color = Color::hex(0x9A9894); // #9A9894

    // Accent — same amber family, slightly less saturated for OLED
    pub const ACCENT: Color = Color::hex(0xECCB88); // #ECCB88
    pub const ACCENT_HOVER: Color = Color::hex(0xF1D69C); // #F1D69C
    pub const ACCENT_PRESSED: Color = Color::hex(0xDFC07A); // #DFC07A
    pub const ACCENT_SUBTLE: Color = Color::hex(0x3D3520); // #3D3520
    pub const ACCENT_TEXT: Color = Color::hex(0x000000); // #000000
    pub const ACCENT_SHORTCUT: Color = Color::hex(0x292210); // #292210
    pub const ACCENT_UI: Color = Color::hex(0xECCB88); // #ECCB88

    // Semantic
    pub const DANGER: Color = Color::hex(0xEC9E89); // #EC9E89
    pub const DANGER_SUBTLE: Color = Color::hex(0x38211C); // #38211C
    pub const SUCCESS: Color = Color::hex(0x9ECB9F); // #9ECB9F
    pub const SUCCESS_SUBTLE: Color = Color::hex(0x1D331E); // #1D331E
    pub const WARNING: Color = Color::hex(0xE6CB53); // #E6CB53
    pub const WARNING_SUBTLE: Color = Color::hex(0x382E14); // #382E14

    // Focus
    pub const FOCUS_RING: Color = Color::hex(0xECCB88).with_alpha(0.75);

    // Selection (keeps TEXT_PRIMARY >= 5.8:1 on composited SURFACE_2)
    pub const SELECTION: Color = Color::hex(0xECCB88).with_alpha(0.14);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.05);
    pub const PRESS_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.08);

    // Disabled
    pub const DISABLED_BG: Color = Color::hex(0x1E1D1A); // #1E1D1A
    pub const DISABLED_TEXT: Color = Color::hex(0x7A7873); // #7A7873
    pub const TOGGLE_OFF: Color = Color::hex(0x4A4842); // #4A4842 — >= 9.1:1 against white knob
}

// =============================================================================
// Studio High Contrast Palette
// =============================================================================

/// Studio High Contrast color palette — maximum legibility, color-blind safe.
///
/// Design philosophy:
/// - Dark background (#272727) with pure white text for strong contrast
/// - All text levels meet WCAG AAA (7:1+) on all surfaces
/// - **Blue replaces green for success** — safe for red-green color blindness
/// - Neutral gray surfaces (no warm tint) for clearest possible color distinction
/// - Bright borders (#C1C1C1) for strong visual separation
/// - Focus rings always visible (not keyboard-only), higher opacity
/// - Zero shadows (same as True Black — borders carry structure)
#[allow(missing_docs, dead_code)]
pub mod highcontrast {
    use lumina::Color;

    // Canvas — pure black for maximum AAA legibility
    pub const CANVAS: Color = Color::hex(0x000000); // #000000

    // Surfaces — true near-black neutral steps so every text level clears AAA (7:1+)
    pub const SURFACE_0: Color = Color::hex(0x000000); // #000000
    pub const SURFACE_1: Color = Color::hex(0x141414); // #141414
    pub const SURFACE_2: Color = Color::hex(0x222222); // #222222
    pub const SURFACE_3: Color = Color::hex(0x303030); // #303030

    // Borders — bright, strong visual separation (>= 8.8:1 on SURFACE_2)
    pub const BORDER: Color = Color::hex(0xC1C1C1); // #C1C1C1
    pub const BORDER_SUBTLE: Color = Color::hex(0x9E9E9E); // #9E9E9E
    pub const CONTROL_BORDER: Color = Color::hex(0xC1C1C1); // #C1C1C1

    // Text — maximum contrast, pure white primary
    pub const TEXT_PRIMARY: Color = Color::WHITE; // #FFFFFF
    pub const TEXT_SECONDARY: Color = Color::hex(0xE7E7E7); // #E7E7E7
    pub const TEXT_TERTIARY: Color = Color::hex(0xD5D5D5); // #D5D5D5

    // Accent — vivid amber
    pub const ACCENT: Color = Color::hex(0xFFD863); // #FFD863
    pub const ACCENT_HOVER: Color = Color::hex(0xFFE189); // #FFE189
    pub const ACCENT_PRESSED: Color = Color::hex(0xF1C647); // #F1C647
    pub const ACCENT_SUBTLE: Color = Color::hex(0x3B321A); // #3B321A — >= 12.2:1 with white text
    pub const ACCENT_TEXT: Color = Color::hex(0x000000); // #000000
    pub const ACCENT_SHORTCUT: Color = Color::hex(0x000000); // #000000 — 15.25:1 on amber
    pub const ACCENT_UI: Color = Color::hex(0xFFD863); // #FFD863

    // Semantic — color-blind safe: blue replaces green for success (all >= 9.2:1 on SURFACE_1)
    pub const DANGER: Color = Color::hex(0xFF9C9C); // #FF9C9C
    pub const DANGER_SUBTLE: Color = Color::hex(0x421818); // #421818
    pub const SUCCESS: Color = Color::hex(0x8DD5FF); // #8DD5FF — blue, safe for color blindness
    pub const SUCCESS_SUBTLE: Color = Color::hex(0x142B42); // #142B42
    pub const WARNING: Color = Color::hex(0xFFED00); // #FFED00
    pub const WARNING_SUBTLE: Color = Color::hex(0x3D3600); // #3D3600

    // Focus — full opacity for maximum AAA visibility (>= 11.5:1 on SURFACE_2)
    pub const FOCUS_RING: Color = Color::hex(0xFFD863);

    // Selection — solid high-contrast amber-tinted dark fill (12.2:1 with white text)
    pub const SELECTION: Color = Color::hex(0x3B321A);

    // Overlays — more pronounced
    pub const HOVER_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.10);
    pub const PRESS_OVERLAY: Color = Color::hex(0xFFFFFF).with_alpha(0.15);

    // Disabled — still readable
    pub const DISABLED_BG: Color = Color::hex(0x222222); // #222222
    pub const DISABLED_TEXT: Color = Color::hex(0xA8A8A8); // #A8A8A8
    pub const TOGGLE_OFF: Color = Color::hex(0x3A3A3A); // #3A3A3A — >= 11.3:1 against white knob
}

// =============================================================================
// Size Presets
// =============================================================================

/// Color scheme variant for the Studio theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Scheme {
    /// Light mode — warm stone neutrals on white.
    Light,
    /// Dark mode — warm charcoal with bright amber.
    Dark,
    /// True Black — pure black canvas for OLED energy savings.
    TrueBlack,
    /// High Contrast — maximum legibility, color-blind safe.
    HighContrast,
}

impl Scheme {
    /// Returns true for dark-background schemes.
    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark | Self::TrueBlack | Self::HighContrast)
    }

    /// Human-readable name for display.
    #[cfg(test)]
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Studio Light",
            Self::Dark => "Studio Dark",
            Self::TrueBlack => "True Black",
            Self::HighContrast => "High Contrast",
        }
    }

    /// Cycles to the next scheme (Light → Dark → TrueBlack → HighContrast → Light).
    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::TrueBlack,
            Self::TrueBlack => Self::HighContrast,
            Self::HighContrast => Self::Light,
        }
    }
}

/// Size preset for the Studio theme.
///
/// Controls text size and interactive target dimensions for accessibility.
/// All presets maintain the Studio design language proportions.
///
/// | Preset | Body | Buttons | List Items | Use case |
/// |--------|------|---------|------------|----------|
/// | Compact | 12px | 32px | 28px | Dense builder default |
/// | Default | 14px | 36px | 32px | Standard accessibility |
/// | Large | 16px | 40px | 36px | Low vision, touch-friendly |
/// | ExtraLarge | 18px | 44px | 40px | High accessibility need |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum SizePreset {
    /// 12px body — dense builder default for power users.
    #[default]
    Compact,
    /// 14px body — standard accessibility baseline.
    Default,
    /// 16px body — low vision and touch-friendly.
    Large,
    /// 18px body — high accessibility need.
    ExtraLarge,
}

impl SizePreset {
    /// Human-readable name for display.
    #[cfg(test)]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Default => "Default",
            Self::Large => "Large",
            Self::ExtraLarge => "Extra Large",
        }
    }

    /// Next larger preset (saturates at ExtraLarge).
    pub fn next(&self) -> Self {
        match self {
            Self::Compact => Self::Default,
            Self::Default => Self::Large,
            Self::Large => Self::ExtraLarge,
            Self::ExtraLarge => Self::ExtraLarge,
        }
    }

    /// Next smaller preset (saturates at Compact).
    pub fn prev(&self) -> Self {
        match self {
            Self::Compact => Self::Compact,
            Self::Default => Self::Compact,
            Self::Large => Self::Default,
            Self::ExtraLarge => Self::Large,
        }
    }

    /// Index for a select widget (0=Compact, 1=Default, 2=Large, 3=ExtraLarge).
    pub fn to_index(self) -> usize {
        match self {
            Self::Compact => 0,
            Self::Default => 1,
            Self::Large => 2,
            Self::ExtraLarge => 3,
        }
    }

    /// Reconstruct from a select widget index.
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::Default,
            2 => Self::Large,
            3 => Self::ExtraLarge,
            _ => Self::Compact,
        }
    }

    /// Scale factor applied to non-Studio themes' density, type ramp, and
    /// fixed chrome metrics, matching `StudioTheme`'s `12 / 14 / 16 / 18 px`
    /// body progression around the `14 px` `Default` baseline.
    pub const fn theme_scale(self) -> f32 {
        match self {
            Self::Compact => 12.0 / 14.0,
            Self::Default => 1.0,
            Self::Large => 16.0 / 14.0,
            Self::ExtraLarge => 18.0 / 14.0,
        }
    }

    /// Applies this size preset to any serializable [`lumina_ui::ThemeConfig`]
    /// so built-in `lumina-ui` themes and custom TOML/JSON themes respond to
    /// Preferences UI Size and `Cmd++` / `Cmd+-`.
    pub fn apply_to_config(self, cfg: &mut lumina_ui::ThemeConfig) {
        let k = self.theme_scale();
        if (k - 1.0).abs() < f32::EPSILON {
            return;
        }
        cfg.density.scale *= k;
        cfg.density.min_target_size *= k;
        cfg.type_scale.ramp = cfg.type_scale.ramp.scaled(k);

        // Scale chrome bars, list/menu rows, icon buttons, and scrollbars that
        // read their own metrics directly rather than multiplying by `density.scale`.
        cfg.menu_bar.height *= k;
        cfg.menu_bar.title_padding_horizontal *= k;
        cfg.menu_bar.icon_size *= k;
        cfg.toolbar.height *= k;
        cfg.toolbar.icon_size *= k;
        cfg.toolbar.item_padding *= k;
        cfg.status_bar.height *= k;
        cfg.list.item_height *= k;
        cfg.list.item_padding *= k;
        cfg.menu.item_height *= k;
        cfg.menu.item_padding *= k;
        cfg.icon_button.visual_size *= k;
        cfg.icon_button.corner_radius *= k;
        cfg.scroll_view.scrollbar_width *= k;
        cfg.scroll_view.min_thumb_height *= k;
    }
}

// =============================================================================
// Size Metrics (internal)
// =============================================================================

/// All dimension values for a given size preset.
/// Colors and fixed values (radii, borders, shadows) are handled separately.
struct SizeMetrics {
    // Typography
    body: f32,
    heading: f32,
    subheading: f32,
    small: f32,
    // Controls (buttons, inputs)
    control_height: f32,
    control_padding_h: f32,
    control_padding_v: f32,
    input_padding_h: f32,
    // Checkbox
    checkbox_size: f32,
    checkbox_radius: f32,
    checkbox_border: f32,
    checkbox_gap: f32,
    // Slider
    thumb_size: f32,
    thumb_pressed: f32,
    track_height: f32,
    // List
    item_height: f32,
    item_padding: f32,
    // Tabs
    tab_height: f32,
    tab_padding_h: f32,
    tab_indicator: f32,
    // Toast
    toast_height: f32,
    toast_padding_h: f32,
    toast_padding_v: f32,
    toast_max_width: f32,
    // Panel
    panel_padding: f32,
    panel_gap: f32,
    // Icon button
    icon_visual: f32,
    icon_glyph: f32,
    // Scrollbar
    scrollbar_width: f32,
    scroll_min_thumb: f32,
    // Select menu
    menu_padding: f32,
    menu_min_width: f32,
    // Focus ring
    focus_width: f32,
    focus_offset: f32,
}

impl SizeMetrics {
    fn from_preset(preset: SizePreset) -> Self {
        match preset {
            //                     body head  sub  small ctrl  cph  cpv  iph  cb   cbr  cbb  cbg  th   thp  trk  ih   ip   tabh tabp tabi tsth tsph tspv tsmw ppd  pgp  iv   ig   sw   smt  mp   mmw  fw   fo
            SizePreset::Compact => Self::new(
                12.0, 18.0, 13.0, 11.0, 32.0, 14.0, 6.0, 10.0, 16.0, 3.0, 1.5, 8.0, 16.0, 20.0,
                3.0, 28.0, 8.0, 36.0, 14.0, 2.0, 36.0, 12.0, 8.0, 320.0, 12.0, 10.0, 24.0, 11.0,
                6.0, 28.0, 4.0, 140.0, 2.0, 1.0,
            ),
            SizePreset::Default => Self::new(
                14.0, 20.0, 15.0, 12.0, 36.0, 16.0, 8.0, 12.0, 18.0, 3.5, 1.5, 10.0, 18.0, 22.0,
                4.0, 32.0, 10.0, 40.0, 16.0, 2.0, 40.0, 14.0, 10.0, 360.0, 14.0, 12.0, 28.0, 13.0,
                7.0, 32.0, 5.0, 160.0, 2.0, 1.0,
            ),
            SizePreset::Large => Self::new(
                16.0, 24.0, 17.0, 14.0, 40.0, 18.0, 10.0, 14.0, 22.0, 4.0, 2.0, 12.0, 22.0, 26.0,
                5.0, 36.0, 12.0, 44.0, 18.0, 3.0, 44.0, 16.0, 12.0, 400.0, 16.0, 14.0, 32.0, 15.0,
                8.0, 36.0, 6.0, 180.0, 3.0, 2.0,
            ),
            SizePreset::ExtraLarge => Self::new(
                18.0, 28.0, 19.0, 16.0, 44.0, 20.0, 12.0, 16.0, 26.0, 4.5, 2.0, 14.0, 26.0, 30.0,
                6.0, 40.0, 14.0, 48.0, 20.0, 3.0, 48.0, 18.0, 14.0, 440.0, 18.0, 16.0, 36.0, 17.0,
                9.0, 40.0, 7.0, 200.0, 3.0, 2.0,
            ),
        }
    }

    /// The preset's type ramp.
    ///
    /// The four tabulated sizes anchor the ramp — `heading` is the dialog
    /// and sheet title, `subheading` the emphasized row title, `body` the
    /// reading and control size, `small` the caption — and the remaining
    /// tiers sit at fixed offsets from them so every preset keeps the same
    /// rhythm: display and title above the subtitle, a section heading one
    /// step over the subheading, chrome one step over the caption, and the
    /// footnote one step under it.
    fn ramp(&self) -> TypeRamp {
        TypeRamp::neutral()
            .with_size(TextTier::Display, self.heading + 8.0)
            .with_size(TextTier::Title, self.heading + 2.0)
            .with_size(TextTier::Subtitle, self.heading)
            .with_size(TextTier::Heading, self.subheading + 1.0)
            .with_size(TextTier::Subheading, self.subheading)
            .with_size(TextTier::Body, self.body)
            .with_size(TextTier::Control, self.body)
            .with_size(TextTier::Callout, self.small + 1.0)
            .with_size(TextTier::Caption, self.small)
            .with_size(TextTier::Footnote, self.small - 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        body: f32,
        heading: f32,
        subheading: f32,
        small: f32,
        control_height: f32,
        control_padding_h: f32,
        control_padding_v: f32,
        input_padding_h: f32,
        checkbox_size: f32,
        checkbox_radius: f32,
        checkbox_border: f32,
        checkbox_gap: f32,
        thumb_size: f32,
        thumb_pressed: f32,
        track_height: f32,
        item_height: f32,
        item_padding: f32,
        tab_height: f32,
        tab_padding_h: f32,
        tab_indicator: f32,
        toast_height: f32,
        toast_padding_h: f32,
        toast_padding_v: f32,
        toast_max_width: f32,
        panel_padding: f32,
        panel_gap: f32,
        icon_visual: f32,
        icon_glyph: f32,
        scrollbar_width: f32,
        scroll_min_thumb: f32,
        menu_padding: f32,
        menu_min_width: f32,
        focus_width: f32,
        focus_offset: f32,
    ) -> Self {
        Self {
            body,
            heading,
            subheading,
            small,
            control_height,
            control_padding_h,
            control_padding_v,
            input_padding_h,
            checkbox_size,
            checkbox_radius,
            checkbox_border,
            checkbox_gap,
            thumb_size,
            thumb_pressed,
            track_height,
            item_height,
            item_padding,
            tab_height,
            tab_padding_h,
            tab_indicator,
            toast_height,
            toast_padding_h,
            toast_padding_v,
            toast_max_width,
            panel_padding,
            panel_gap,
            icon_visual,
            icon_glyph,
            scrollbar_width,
            scroll_min_thumb,
            menu_padding,
            menu_min_width,
            focus_width,
            focus_offset,
        }
    }
}

// =============================================================================
// Studio Theme Implementation
// =============================================================================

/// The Studio theme — Lumina Builder's visual identity.
///
/// Warm stone neutrals with an amber accent. Available in Light, Dark, and
/// True Black (OLED) variants. Supports four size presets for accessibility.
///
/// # Example
///
/// ```ignore
/// use lumina_builder::theme::{StudioTheme, SizePreset, Scheme};
///
/// let light = StudioTheme::light();
/// let dark = StudioTheme::dark();
/// let oled = StudioTheme::trueblack();
///
/// // Accessible sizing
/// let large_light = StudioTheme::light_with_size(SizePreset::Large);
///
/// // From scheme
/// let theme = StudioTheme::from_scheme(Scheme::TrueBlack, SizePreset::Compact);
/// ```
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct StudioTheme {
    scheme: Scheme,
    size: SizePreset,
    colors: ThemeColors,
    spacing: SpacingScale,
    radii: RadiusScale,
    timing: ThemeTiming,
    focus_ring: FocusRingTheme,
    button: ButtonTheme,
    text_input: TextInputTheme,
    checkbox: CheckboxTheme,
    slider: SliderTheme,
    label: LabelTheme,
    panel: PanelTheme,
    list: ListTheme,
    select: SelectTheme,
    scroll_view: ScrollViewTheme,
    tabs: TabsTheme,
    toast: ToastTheme,
    menu: MenuTheme,
    menu_bar: MenuBarTheme,
    toggle: ToggleTheme,
    radio: RadioTheme,
    progress: ProgressTheme,
    split_view: SplitViewTheme,
    table: TableTheme,
    icon_button: IconButtonMetrics,
    badge: BadgeTheme,
    toolbar: ToolbarTheme,
    breadcrumb: BreadcrumbTheme,
    status_bar: StatusBarTheme,
    tooltip: TooltipTheme,
    shortcut: ShortcutTheme,
    drag: DragTheme,
    dialog: DialogTheme,
    widget_icons: Option<lumina_ui::icons::WidgetIcons>,
}

#[allow(dead_code)]
impl StudioTheme {
    /// Creates Studio Light at Compact size.
    pub fn light() -> Self {
        Self::build(SizePreset::Compact, Scheme::Light, None)
    }

    /// Sets loaded widget icons (disclosure arrows, chevrons, etc.).
    pub fn set_icons(&mut self, icons: lumina_ui::icons::WidgetIcons) {
        self.widget_icons = Some(icons);
    }

    /// Creates Studio Dark at Compact size.
    pub fn dark() -> Self {
        Self::build(SizePreset::Compact, Scheme::Dark, None)
    }

    /// Creates Studio True Black (OLED) at Compact size.
    pub fn trueblack() -> Self {
        Self::build(SizePreset::Compact, Scheme::TrueBlack, None)
    }

    /// Creates Studio Light at the given size preset.
    pub fn light_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::Light, None)
    }

    /// Creates Studio Dark at the given size preset.
    pub fn dark_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::Dark, None)
    }

    /// Creates Studio True Black (OLED) at the given size preset.
    pub fn trueblack_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::TrueBlack, None)
    }

    /// Creates Studio High Contrast at Compact size.
    pub fn highcontrast() -> Self {
        Self::build(SizePreset::Compact, Scheme::HighContrast, None)
    }

    /// Creates Studio High Contrast at the given size preset.
    pub fn highcontrast_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::HighContrast, None)
    }

    /// Creates a theme from a scheme and size preset.
    pub fn from_scheme(scheme: Scheme, size: SizePreset) -> Self {
        Self::build(size, scheme, None)
    }

    /// Creates a theme from a scheme, size preset, and optional custom accent color.
    pub fn from_scheme_with_accent(
        scheme: Scheme,
        size: SizePreset,
        custom_accent: Option<Color>,
    ) -> Self {
        Self::build(size, scheme, custom_accent)
    }

    /// Overrides the tooltip hover delay on this theme instance.
    pub fn with_tooltip_delay(mut self, delay: Duration) -> Self {
        self.timing.tooltip_delay = delay;
        self
    }

    /// Returns the canvas background color for this theme variant.
    pub fn canvas_color(&self) -> Color {
        match self.scheme {
            Scheme::Light => light::CANVAS,
            Scheme::Dark => dark::CANVAS,
            Scheme::TrueBlack => trueblack::CANVAS,
            Scheme::HighContrast => highcontrast::CANVAS,
        }
    }

    /// Returns the chrome background color (surface-0).
    pub fn chrome_color(&self) -> Color {
        self.colors.background
    }

    /// Returns the size preset this theme was built with.
    pub fn size_preset(&self) -> SizePreset {
        self.size
    }

    /// Returns the color scheme of this theme.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// Returns true if this is a dark theme variant (Dark or TrueBlack).
    pub fn is_dark(&self) -> bool {
        self.scheme.is_dark()
    }

    // ── Private builder ──────────────────────────────────────────────────

    fn build(size: SizePreset, scheme: Scheme, custom_accent: Option<Color>) -> Self {
        let m = SizeMetrics::from_preset(size);
        let is_dark = scheme.is_dark();

        // Palette selector — picks light, dark, or trueblack constant by name.
        macro_rules! pal {
            ($name:ident) => {
                match scheme {
                    Scheme::Light => light::$name,
                    Scheme::Dark => dark::$name,
                    Scheme::TrueBlack => trueblack::$name,
                    Scheme::HighContrast => highcontrast::$name,
                }
            };
        }

        // Derive accent palette: theme defaults when None, or computed variants
        // with contrast-safe foreground text when a custom accent is set.
        let (
            accent,
            accent_hover,
            accent_pressed,
            accent_subtle,
            accent_text,
            accent_shortcut,
            accent_ui,
            focus_ring,
            selection,
        ) = if let Some(c) = custom_accent {
            let mix = |a: Color, b: Color, t: f32| -> Color {
                Color::linear(
                    a.linear_r() + (b.linear_r() - a.linear_r()) * t,
                    a.linear_g() + (b.linear_g() - a.linear_g()) * t,
                    a.linear_b() + (b.linear_b() - a.linear_b()) * t,
                    1.0,
                )
            };
            let hover = if is_dark {
                mix(c, Color::WHITE, 0.14)
            } else {
                mix(c, Color::BLACK, 0.10)
            };
            let pressed = mix(c, Color::BLACK, 0.16);
            let surface = pal!(SURFACE_1);
            let surface_2 = pal!(SURFACE_2);
            let subtle = mix(surface, c, if is_dark { 0.22 } else { 0.26 });
            let dark_ink = Color::hex(0x171613);
            let text = if contrast_ratio(dark_ink, c) >= 4.5
                && contrast_ratio(dark_ink, c) >= contrast_ratio(Color::WHITE, c)
            {
                dark_ink
            } else if contrast_ratio(Color::WHITE, c) >= 4.5 {
                Color::WHITE
            } else {
                // Pure black guarantees >= sqrt(21) ≈ 4.58:1 whenever white < 4.5:1.
                Color::BLACK
            };
            let shortcut_ink = accessible_ink(
                text,
                c,
                if scheme == Scheme::HighContrast {
                    7.0
                } else {
                    4.5
                },
            );
            let ui_target = if scheme == Scheme::HighContrast {
                4.5
            } else {
                3.0
            };
            let ui_accent = accessible_ink(c, surface_2, ui_target);
            let ring = if scheme == Scheme::HighContrast {
                ui_accent
            } else {
                derive_focus_ring(c, surface_2)
            };
            let sel = if scheme == Scheme::HighContrast {
                mix(surface_2, c, 0.12)
            } else if is_dark {
                c.with_alpha(0.14)
            } else {
                c.with_alpha(0.35)
            };
            (
                c,
                hover,
                pressed,
                subtle,
                text,
                shortcut_ink,
                ui_accent,
                ring,
                sel,
            )
        } else {
            (
                pal!(ACCENT),
                pal!(ACCENT_HOVER),
                pal!(ACCENT_PRESSED),
                pal!(ACCENT_SUBTLE),
                pal!(ACCENT_TEXT),
                pal!(ACCENT_SHORTCUT),
                pal!(ACCENT_UI),
                pal!(FOCUS_RING),
                pal!(SELECTION),
            )
        };

        // Shadow presets are resolved through shadow_preset(level) so that
        // changing the ladder propagates everywhere. We snapshot the levels
        // we need here since shadow_preset() requires &self.
        //
        // Mapping (from DESIGN_SYSTEM.md):
        //   Panels, toolbar      → Sm  (base chrome)
        //   Tooltips, toasts     → Md  (floating notifications)
        //   Menus, selects       → Lg  (popovers)
        //   Dialogs              → Xl  (modals)
        let no_shadows = matches!(scheme, Scheme::TrueBlack | Scheme::HighContrast);
        let alpha_scale = if scheme == Scheme::Dark { 2.0 } else { 1.0 };

        let shadow_sm = if no_shadows {
            ShadowPreset::NONE
        } else {
            ShadowPreset {
                softness: 6.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.08 * alpha_scale),
                offset: [0.0, 2.0],
            }
        };
        let shadow_md = if no_shadows {
            ShadowPreset::NONE
        } else {
            ShadowPreset {
                softness: 8.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.10 * alpha_scale),
                offset: [0.0, 2.0],
            }
        };
        let shadow_lg = if no_shadows {
            ShadowPreset::NONE
        } else {
            ShadowPreset {
                softness: 16.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.12 * alpha_scale),
                offset: [0.0, 4.0],
            }
        };
        let shadow_xl = if no_shadows {
            ShadowPreset::NONE
        } else {
            ShadowPreset {
                softness: 24.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.18 * alpha_scale),
                offset: [0.0, 6.0],
            }
        };

        Self {
            scheme,
            size,

            colors: ThemeColors {
                primary: accent,
                secondary: pal!(TEXT_SECONDARY),
                background: pal!(SURFACE_0),
                surface: pal!(SURFACE_1),
                surface_elevated: match scheme {
                    Scheme::Light => light::CANVAS,
                    Scheme::Dark => dark::SURFACE_1,
                    Scheme::TrueBlack => trueblack::SURFACE_1,
                    Scheme::HighContrast => highcontrast::SURFACE_1,
                },
                text: pal!(TEXT_PRIMARY),
                text_secondary: pal!(TEXT_SECONDARY),
                text_tertiary: pal!(TEXT_TERTIARY),
                disabled: pal!(DISABLED_BG),
                error: pal!(DANGER),
                success: pal!(SUCCESS),
                warning: pal!(WARNING),
                border: pal!(BORDER),
                divider: pal!(BORDER),
                focus_ring,
                selection,
                hover_overlay: pal!(HOVER_OVERLAY),
                press_overlay: pal!(PRESS_OVERLAY),
                row_stripe: pal!(SURFACE_2),
            },

            // Aligned with DESIGN_SYSTEM.md's 4px base grid (4 / 8 / 12 / 16 / 24 / 32)
            // so DisclosureGroup, field labels, and sibling rows have distinct visual rhythm.
            spacing: SpacingScale {
                xs: 4.0,
                sm: 8.0,
                md: 12.0,
                lg: 16.0,
                xl: 24.0,
                xxl: 32.0,
            },

            radii: RadiusScale {
                none: 0.0,
                sm: 4.0,
                md: 6.0,
                lg: 8.0,
                xl: 12.0,
                full: 9999.0,
            },

            timing: ThemeTiming {
                fast: Duration::from_millis(80),
                normal: Duration::from_millis(120),
                slow: Duration::from_millis(180),
                tooltip_delay: Duration::from_millis(500),
            },

            focus_ring: FocusRingTheme {
                style: FocusIndicatorStyle::Ring,
                width: m.focus_width,
                offset: m.focus_offset,
                color: focus_ring,
                danger_color: pal!(DANGER).with_alpha(if scheme == Scheme::HighContrast {
                    0.6
                } else {
                    0.4
                }),
                keyboard_only: scheme != Scheme::HighContrast,
            },

            button: ButtonTheme {
                height: m.control_height,
                padding_horizontal: m.control_padding_h,
                padding_vertical: m.control_padding_v,
                corner_radius: 4.0,
                border_width: 1.0,
                primary_background: Some(accent),
                primary_hover: Some(accent_hover),
                primary_pressed: Some(accent_pressed),
                primary_text: Some(accent_text),
                secondary_background: Some(pal!(SURFACE_2)),
                secondary_hover: Some(pal!(SURFACE_3)),
                secondary_pressed: Some(pal!(SURFACE_1)),
                secondary_text: Some(pal!(TEXT_PRIMARY)),
                secondary_border: Some((1.0, pal!(BORDER))),
                ghost_text_color: Some(pal!(TEXT_SECONDARY)),
                ghost_hover_background: Some(pal!(SURFACE_3)),
                ghost_border_color: None,
                disabled_background: Some(pal!(DISABLED_BG)),
                disabled_text: Some(pal!(DISABLED_TEXT)),
                text: TextTier::Control,
                gradient_strength: 0.0,
                primary_surface: None,
                secondary_surface: None,
                danger_surface: None,
                ..Default::default()
            },

            text_input: TextInputTheme {
                height: m.control_height,
                padding_horizontal: m.input_padding_h,
                padding_vertical: m.control_padding_v,
                corner_radius: 4.0,
                border_width: 1.0,
                background: Some(pal!(SURFACE_2)),
                border_color: Some(pal!(CONTROL_BORDER)),
                focus_border_color: Some(accent_ui),
                text_color: Some(pal!(TEXT_PRIMARY)),
                placeholder_color: Some(pal!(TEXT_TERTIARY)),
                selection_color: Some(selection),
                cursor_color: Some(accent_ui),
                cursor_width: 1.5,
                cursor_blink_ms: 530,
                text: TextTier::Control,
                line_height_multiplier: None,
                stepper_width: 32.0,
                field_gloss: None,
                ..Default::default()
            },

            checkbox: CheckboxTheme {
                size: m.checkbox_size,
                corner_radius: m.checkbox_radius,
                border_width: m.checkbox_border,
                label_gap: m.checkbox_gap,
                unchecked_background: Some(pal!(SURFACE_2)),
                unchecked_border: Some(pal!(CONTROL_BORDER)),
                checked_background: Some(accent),
                check_color: Some(accent_text),
                hover_background: Some(pal!(HOVER_OVERLAY)),
                unchecked_gloss: None,
                checked_gloss: None,
                text: TextTier::Control,
            },

            slider: SliderTheme {
                track_height: m.track_height,
                track_radius: m.track_height / 2.0,
                track_background: Some(pal!(BORDER)),
                track_fill: Some(accent_ui),
                thumb: InteractionStates {
                    idle: ThumbVisuals {
                        size: m.thumb_size,
                        color: match scheme {
                            Scheme::Light => Color::WHITE,
                            Scheme::Dark => dark::TEXT_PRIMARY,
                            Scheme::TrueBlack => trueblack::TEXT_PRIMARY,
                            Scheme::HighContrast => highcontrast::TEXT_PRIMARY,
                        },
                        border_width: if is_dark { 0.0 } else { 1.5 },
                        border_color: if is_dark {
                            Color::TRANSPARENT
                        } else {
                            light::CONTROL_BORDER
                        },
                        shadow_softness: if matches!(
                            scheme,
                            Scheme::TrueBlack | Scheme::HighContrast
                        ) {
                            0.0
                        } else {
                            3.0
                        },
                        shadow_color: Color::linear(
                            0.0,
                            0.0,
                            0.0,
                            match scheme {
                                Scheme::Light => 0.12,
                                Scheme::Dark => 0.3,
                                Scheme::TrueBlack | Scheme::HighContrast => 0.0,
                            },
                        ),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    },
                    hover: None,
                    pressed: Some(ThumbVisuals {
                        size: m.thumb_pressed,
                        color: accent,
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                        shadow_softness: if no_shadows { 0.0 } else { 4.0 },
                        shadow_color: if no_shadows {
                            Color::TRANSPARENT
                        } else {
                            accent.with_alpha(0.3)
                        },
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    }),
                    disabled: Some(ThumbVisuals {
                        size: m.thumb_size,
                        color: pal!(DISABLED_BG),
                        border_width: 0.5,
                        border_color: pal!(BORDER),
                        shadow_softness: 1.0,
                        shadow_color: Color::linear(
                            0.0,
                            0.0,
                            0.0,
                            match scheme {
                                Scheme::Light => 0.06,
                                Scheme::Dark => 0.15,
                                Scheme::TrueBlack | Scheme::HighContrast => 0.0,
                            },
                        ),
                        shadow_offset: [0.0, 0.5],
                        material: ThumbMaterial::Solid,
                    }),
                    focused: None,
                },
                ..Default::default()
            },

            label: LabelTheme {
                color: Some(pal!(TEXT_PRIMARY)),
                secondary_color: Some(pal!(TEXT_SECONDARY)),
            },

            panel: PanelTheme {
                padding: m.panel_padding,
                gap: m.panel_gap,
                corner_radius: 6.0,
                border_width: 1.0,
                background: Some(pal!(SURFACE_1)),
                border_color: Some(pal!(BORDER)),
                shadow: shadow_sm.softness,
                shadow_color: Some(shadow_sm.color),
                glass_blur: 0.0,
                material: None,
                clear_material: None,
                elevated_material: None,
                content_background: None,
                content_border_width: None,
            },

            list: ListTheme {
                item_height: m.item_height,
                item_padding: m.item_padding,
                gap: 0.0,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(pal!(SURFACE_3)),
                selected_background: Some(accent_subtle),
                selected_text: Some(pal!(TEXT_PRIMARY)),
                selected_gloss: None,
                striped: false,
                stripe_color: None,
            },

            // The builder's metrics model has one dropdown width; it sizes
            // the menu (above) and the field trigger.
            select: SelectTheme {
                trigger_min_width: m.menu_min_width,
                ..Default::default()
            },

            scroll_view: ScrollViewTheme {
                scrollbar_width: m.scrollbar_width,
                min_thumb_height: m.scroll_min_thumb,
                scrollbar_radius: m.scrollbar_width / 2.0,
                track_color: Some(Color::TRANSPARENT),
                thumb_color: Some(match scheme {
                    Scheme::Light => Color::hex(0x000000).with_alpha(0.72),
                    Scheme::Dark | Scheme::TrueBlack => Color::hex(0xFFFFFF).with_alpha(0.20),
                    Scheme::HighContrast => Color::hex(0xFFFFFF).with_alpha(0.35),
                }),
                thumb_hover_color: Some(match scheme {
                    Scheme::Light => Color::hex(0x000000).with_alpha(0.84),
                    Scheme::Dark | Scheme::TrueBlack => Color::hex(0xFFFFFF).with_alpha(0.35),
                    Scheme::HighContrast => Color::hex(0xFFFFFF).with_alpha(0.55),
                }),
                track_gloss: None,
                thumb_gloss: None,
                thumb_hover_gloss: None,
                auto_hide: true,
                fade_duration: 0.12,
            },

            tabs: TabsTheme {
                height: m.tab_height,
                padding_horizontal: m.tab_padding_h,
                gap: 0.0,
                indicator_height: m.tab_indicator,
                indicator_color: Some(accent_ui),
                active_text: Some(pal!(TEXT_PRIMARY)),
                inactive_text: Some(pal!(TEXT_SECONDARY)),
                hover_background: Some(pal!(SURFACE_3)),
                // Single rule beneath the tab bar — matches the upstream
                // migration to per-edge borders (lumina-ui 05cf805).
                border_top: None,
                border_right: None,
                border_bottom: Some((1.0, pal!(BORDER))),
                border_left: None,
                indicator_radius: 1.0,
                active_gloss: None,
                active_border: None,
                tab_corner_radii: [0.0; 4],
                text: TextTier::Control,
                ..Default::default()
            },

            toast: ToastTheme {
                min_height: m.toast_height,
                padding_horizontal: m.toast_padding_h,
                padding_vertical: m.toast_padding_v,
                corner_radius: 6.0,
                background: Some(pal!(SURFACE_1)),
                text_color: Some(pal!(TEXT_PRIMARY)),
                shadow: shadow_md.softness,
                shadow_color: Some(shadow_md.color),
                text: TextTier::Body,
                max_width: m.toast_max_width,
                dismiss_placement: ControlPlacement::Inline,
                dismiss_inset: 6.0,
                info_background: Some(accent_subtle),
                success_background: Some(match scheme {
                    Scheme::Light => Color::hex(0xE0F2E0),        // #E0F2E0
                    Scheme::Dark => Color::hex(0x223522),         // #223522
                    Scheme::TrueBlack => Color::hex(0x0F1C0F),    // #0F1C0F
                    Scheme::HighContrast => Color::hex(0x112244), // #112244 (blue tint)
                }),
                warning_background: Some(match scheme {
                    Scheme::Light => Color::hex(0xFEEED1),        // #FEED1
                    Scheme::Dark => Color::hex(0x352E1A),         // #352E1A
                    Scheme::TrueBlack => Color::hex(0x1C180A),    // #1C180A
                    Scheme::HighContrast => Color::hex(0x443B11), // #443B11
                }),
                error_background: Some(match scheme {
                    Scheme::Light => Color::hex(0xF9D6CE),        // #F9D6CE
                    Scheme::Dark => Color::hex(0x3B221D),         // #3B221D
                    Scheme::TrueBlack => Color::hex(0x22100C),    // #22100C
                    Scheme::HighContrast => Color::hex(0x441A1A), // #441A1A
                }),
                border_width: 1.0,
                material: None,
            },

            menu: MenuTheme {
                corner_radius: 6.0,
                border_width: 1.0,
                padding: m.menu_padding,
                min_width: m.menu_min_width,
                shadow: shadow_lg.softness,
                shadow_color: shadow_lg.color,
                background: Some(match scheme {
                    Scheme::Light => light::CANVAS,
                    Scheme::Dark => dark::SURFACE_1,
                    Scheme::TrueBlack => trueblack::SURFACE_1,
                    Scheme::HighContrast => highcontrast::SURFACE_1,
                }),
                background_gradient: None,
                border_color: Some(pal!(BORDER)),
                glass_blur: 0.0,
                material: None,

                item_height: m.item_height,
                item_padding: m.item_padding,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(pal!(SURFACE_3)),
                hover_text: Some(pal!(TEXT_PRIMARY)),
                selected_background: Some(accent),
                selected_text: Some(accent_text),

                shortcut_color: Some(pal!(TEXT_TERTIARY)),
                hover_shortcut_color: Some(pal!(TEXT_SECONDARY)),
                selected_shortcut_color: Some(accent_shortcut),

                chevron_color: Some(pal!(TEXT_TERTIARY)),
                hover_chevron_color: Some(pal!(TEXT_SECONDARY)),
                selected_chevron_color: Some(accent_text),

                separator_height: 1.0,
                separator_color: Some(pal!(BORDER)),
                separator_inset: 12.0,
                separator_padding: 4.0,

                item_text: TextTier::Control,
                section_text: TextTier::Footnote,
                section_color: Some(pal!(TEXT_SECONDARY)),
                section_padding_top: 8.0,

                checkmark_glyph: '\u{2713}',
            },

            menu_bar: MenuBarTheme {
                height: m.body + 16.0, // compact menu bar, not tab-sized
                background: Some(pal!(SURFACE_1)),
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                title_padding_horizontal: m.tab_padding_h,
                title_text: TextTier::Callout,
                title_color: Some(pal!(TEXT_PRIMARY)),
                active_background: Some(pal!(SURFACE_3)),
                active_text: Some(pal!(TEXT_PRIMARY)),
                hover_background: Some(pal!(HOVER_OVERLAY)),
                gap: 0.0,
                ..Default::default()
            },

            toggle: ToggleTheme {
                on_color: Some(accent),
                on_hover_color: Some(accent_hover),
                off_color: Some(pal!(TOGGLE_OFF)),
                knob_color: Some(Color::WHITE),
                on_knob_color: Some(accent_text),
                ..ToggleTheme::default()
            },

            radio: RadioTheme {
                unchecked_border: Some(pal!(CONTROL_BORDER)),
                checked_border: Some(accent_ui),
                dot_color: Some(accent_ui),
                hover_color: Some(pal!(HOVER_OVERLAY)),
                text: TextTier::Control,
                ..RadioTheme::default()
            },

            progress: ProgressTheme {
                track_color: Some(pal!(SURFACE_3)),
                fill_color: Some(accent_ui),
                spinner_color: Some(accent_ui),
                ..ProgressTheme::default()
            },

            split_view: SplitViewTheme {
                divider_width: 1.0,
                divider_color: Some(pal!(BORDER)),
                divider_hover_color: Some(accent_ui.with_alpha(0.55)),
                divider_drag_color: Some(accent_ui),
                show_handle: false,
                handle_color: Some(pal!(TEXT_TERTIARY)),
                ..SplitViewTheme::default()
            },

            table: TableTheme {
                header_background: Some(pal!(SURFACE_1)),
                header_text_color: Some(pal!(TEXT_SECONDARY)),
                border_color: Some(pal!(BORDER)),
                resize_handle_color: Some(pal!(BORDER)),
                sort_indicator_color: Some(pal!(TEXT_TERTIARY)),
                ..TableTheme::default()
            },

            icon_button: IconButtonMetrics {
                visual_size: m.icon_visual,
                corner_radius: 4.0,
                hover_opacity: if is_dark { 0.08 } else { 0.06 },
            },

            badge: BadgeTheme {
                height: m.control_height * 0.55,
                padding_horizontal: m.control_padding_h * 0.5,
                corner_radius: None, // pill
                text: TextTier::Footnote,
                border_width: 1.0,
                chip_height: m.control_height * 0.7,
                chip_padding_horizontal: m.control_padding_h * 0.6,
                chip_corner_radius: None, // pill
                chip_text: TextTier::Callout,
                chip_border_width: 1.0,
            },

            toolbar: ToolbarTheme {
                height: m.tab_height,
                background: Some(pal!(SURFACE_1)),
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                item_gap: 2.0,
                padding_horizontal: m.control_padding_h * 0.5,
                separator_color: Some(pal!(BORDER_SUBTLE)),
                separator_width: 1.0,
                separator_margin: 6.0,
                icon_size: m.icon_glyph,
                text: TextTier::Callout,
                item_padding: m.control_padding_h * 0.5,
                item_radius: 4.0,
                active_background: None,
                active_text: None,
                material: None,
            },

            breadcrumb: BreadcrumbTheme {
                text: TextTier::Callout,
                separator: "\u{203A}".to_string(), // ›
                gap: 4.0,
            },

            status_bar: StatusBarTheme {
                height: m.item_height,
                background: Some(pal!(SURFACE_1)),
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                text_color: Some(pal!(TEXT_SECONDARY)),
                padding_horizontal: m.item_padding,
                text: TextTier::Caption,
                item_gap: m.item_padding,
                material: None,
            },

            tooltip: TooltipTheme {
                background: Some(match scheme {
                    Scheme::Light => light::SURFACE_0,
                    Scheme::Dark => dark::SURFACE_0,
                    Scheme::TrueBlack => trueblack::SURFACE_0,
                    Scheme::HighContrast => highcontrast::SURFACE_0,
                }),
                text_color: Some(pal!(TEXT_PRIMARY)),
                text: TextTier::Caption,
                padding_horizontal: 8.0,
                padding_vertical: 4.0,
                corner_radius: 4.0,
                shadow_level: match scheme {
                    Scheme::TrueBlack | Scheme::HighContrast => ShadowLevel::None,
                    _ => ShadowLevel::Md,
                },
                arrow_size: 6.0,
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                arrow_width: None,
                material: None,
            },

            shortcut: ShortcutTheme {
                text: TextTier::Caption,
                overlay_title: TextTier::Subtitle,
                text_color: Some(pal!(TEXT_TERTIARY)),
                overlay_width: 360.0,
                overlay_padding: 24.0,
                overlay_row_height: m.item_height,
                overlay_row_gap: 2.0,
            },

            drag: DragTheme {
                preview_opacity: 0.75,
                drop_highlight_color: Some(accent),
                drop_highlight_border_width: 2.0,
                drop_highlight_background_alpha: 0.12,
                drop_highlight_glow: if matches!(scheme, Scheme::TrueBlack | Scheme::HighContrast) {
                    0.0
                } else {
                    8.0
                },
                invalid_indicator_color: Some(pal!(DANGER)),
                source_drag_scale: 0.97,
                source_drag_opacity: 0.6,
            },

            dialog: DialogTheme {
                width: 400.0,
                padding: m.panel_padding + 4.0,
                title_text: TextTier::Subtitle,
                body_text: TextTier::Body,
                corner_radius: 8.0,
                button_gap: 8.0,
                section_gap: 16.0,
                shadow: shadow_xl.softness,
                background: Some(match scheme {
                    Scheme::Light => light::CANVAS,
                    Scheme::Dark => dark::SURFACE_1,
                    Scheme::TrueBlack => trueblack::SURFACE_1,
                    Scheme::HighContrast => highcontrast::SURFACE_1,
                }),
                title_color: Some(pal!(TEXT_PRIMARY)),
                body_color: Some(pal!(TEXT_SECONDARY)),
                border_color: Some(pal!(BORDER)),
                border_width: 1.0,
                material: None,
            },
            widget_icons: None,
        }
    }
}

// =============================================================================
// Theme Trait Implementation
// =============================================================================

impl Theme for StudioTheme {
    fn colors(&self) -> &ThemeColors {
        &self.colors
    }
    fn spacing(&self) -> &SpacingScale {
        &self.spacing
    }
    fn radii(&self) -> &RadiusScale {
        &self.radii
    }
    fn timing(&self) -> &ThemeTiming {
        &self.timing
    }
    fn focus_ring(&self) -> &FocusRingTheme {
        &self.focus_ring
    }
    fn button(&self) -> &ButtonTheme {
        &self.button
    }
    fn text_input(&self) -> &TextInputTheme {
        &self.text_input
    }
    fn checkbox(&self) -> &CheckboxTheme {
        &self.checkbox
    }
    fn slider(&self) -> &SliderTheme {
        &self.slider
    }
    fn label(&self) -> &LabelTheme {
        &self.label
    }
    fn panel(&self) -> &PanelTheme {
        &self.panel
    }
    fn list(&self) -> &ListTheme {
        &self.list
    }
    fn select(&self) -> &SelectTheme {
        &self.select
    }
    fn scroll_view(&self) -> &ScrollViewTheme {
        &self.scroll_view
    }
    fn tabs(&self) -> &TabsTheme {
        &self.tabs
    }
    fn toast(&self) -> &ToastTheme {
        &self.toast
    }
    fn menu(&self) -> &MenuTheme {
        &self.menu
    }
    fn menu_bar(&self) -> &MenuBarTheme {
        &self.menu_bar
    }
    fn toggle(&self) -> &ToggleTheme {
        &self.toggle
    }
    fn radio(&self) -> &RadioTheme {
        &self.radio
    }
    fn progress(&self) -> &ProgressTheme {
        &self.progress
    }
    fn split_view(&self) -> &SplitViewTheme {
        &self.split_view
    }
    fn table(&self) -> &TableTheme {
        &self.table
    }
    fn icon_button(&self) -> &IconButtonMetrics {
        &self.icon_button
    }
    fn badge(&self) -> BadgeTheme {
        self.badge.clone()
    }
    fn toolbar(&self) -> ToolbarTheme {
        self.toolbar.clone()
    }
    fn breadcrumb(&self) -> BreadcrumbTheme {
        self.breadcrumb.clone()
    }
    fn status_bar(&self) -> StatusBarTheme {
        self.status_bar.clone()
    }
    fn tooltip_theme(&self) -> TooltipTheme {
        self.tooltip.clone()
    }
    fn shortcut(&self) -> ShortcutTheme {
        self.shortcut.clone()
    }
    fn drag(&self) -> DragTheme {
        self.drag.clone()
    }
    fn dialog(&self) -> DialogTheme {
        self.dialog.clone()
    }
    fn code_editor(&self) -> CodeEditorTheme {
        let mut cfg = CodeEditorTheme::default();
        cfg.background = Some(self.colors.background);
        cfg.gutter_background = Some(self.colors.background);
        cfg.gutter_border = Some(self.colors.border.with_alpha(0.55));
        cfg.border_color = Some(self.colors.border);
        cfg.focus_border_color = Some(
            self.text_input
                .focus_border_color
                .unwrap_or(self.colors.primary),
        );
        cfg.corner_radius = Some(self.radii.md);
        cfg.content_padding_h = 12.0;
        cfg.content_padding_v = 10.0;
        cfg.gutter_padding_h = 10.0;
        cfg
    }
    fn widget_icons(&self) -> Option<lumina_ui::icons::WidgetIcons> {
        self.widget_icons
    }
    fn set_widget_icons(&mut self, icons: lumina_ui::icons::WidgetIcons) {
        self.widget_icons = Some(icons);
    }
    fn shadow_preset(&self, level: ShadowLevel) -> ShadowPreset {
        // True Black and High Contrast: zero shadows — borders carry structure
        if matches!(self.scheme, Scheme::TrueBlack | Scheme::HighContrast) {
            return ShadowPreset::NONE;
        }
        let alpha_scale = if self.scheme == Scheme::Dark {
            2.0
        } else {
            1.0
        };
        // Aligned with DESIGN_SYSTEM.md shadow spec:
        //   Sm  = base chrome (panels)       — 6px blur, 2px y-offset
        //   Md  = tooltips, toasts           — 8px blur, 2px y-offset
        //   Lg  = popovers (menus, selects)  — 16px blur, 4px y-offset
        //   Xl  = modals (dialogs)           — 24px blur, 6px y-offset
        match level {
            ShadowLevel::None => ShadowPreset::NONE,
            ShadowLevel::Xs => ShadowPreset {
                softness: 2.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.06 * alpha_scale),
                offset: [0.0, 0.5],
            },
            ShadowLevel::Sm => ShadowPreset {
                softness: 6.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.08 * alpha_scale),
                offset: [0.0, 2.0],
            },
            ShadowLevel::Md => ShadowPreset {
                softness: 8.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.10 * alpha_scale),
                offset: [0.0, 2.0],
            },
            ShadowLevel::Lg => ShadowPreset {
                softness: 16.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.12 * alpha_scale),
                offset: [0.0, 4.0],
            },
            ShadowLevel::Xl => ShadowPreset {
                softness: 24.0,
                color: Color::linear(0.0, 0.0, 0.0, 0.18 * alpha_scale),
                offset: [0.0, 6.0],
            },
            _ => ShadowPreset::NONE,
        }
    }

    fn control_shape(&self) -> ControlShape {
        ControlShape::Rounded {
            radius: self.radii.sm,
        }
    }

    fn type_scale(&self) -> TypeScale {
        TypeScale {
            body_weight: 400,
            heading_weight: 600,
            label_weight: 500,
            ramp: SizeMetrics::from_preset(self.size).ramp(),
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use lumina_ui::theme::Theme;

    // ── Helpers ──────────────────────────────────────────────────────────

    const ALL_SCHEMES: [Scheme; 4] = [
        Scheme::Light,
        Scheme::Dark,
        Scheme::TrueBlack,
        Scheme::HighContrast,
    ];

    const ALL_SIZES: [SizePreset; 4] = [
        SizePreset::Compact,
        SizePreset::Default,
        SizePreset::Large,
        SizePreset::ExtraLarge,
    ];

    fn all_themes() -> Vec<StudioTheme> {
        let mut v = Vec::new();
        for &scheme in &ALL_SCHEMES {
            for &size in &ALL_SIZES {
                v.push(StudioTheme::from_scheme(scheme, size));
            }
        }
        v
    }

    // ── 1. Scheme enum ──────────────────────────────────────────────────

    #[test]
    fn scheme_is_dark() {
        assert!(!Scheme::Light.is_dark());
        assert!(Scheme::Dark.is_dark());
        assert!(Scheme::TrueBlack.is_dark());
        assert!(Scheme::HighContrast.is_dark());
    }

    #[test]
    fn scheme_name() {
        assert_eq!(Scheme::Light.name(), "Studio Light");
        assert_eq!(Scheme::Dark.name(), "Studio Dark");
        assert_eq!(Scheme::TrueBlack.name(), "True Black");
        assert_eq!(Scheme::HighContrast.name(), "High Contrast");
    }

    #[test]
    fn scheme_next_cycles() {
        let start = Scheme::Light;
        let mut s = start;
        let mut visited = Vec::new();
        for _ in 0..4 {
            s = s.next();
            visited.push(s);
        }
        // Full cycle returns to start
        assert_eq!(s, start);
        // Visited all four in order
        assert_eq!(
            visited,
            vec![
                Scheme::Dark,
                Scheme::TrueBlack,
                Scheme::HighContrast,
                Scheme::Light
            ]
        );
    }

    // ── 2. SizePreset enum ──────────────────────────────────────────────

    #[test]
    fn size_preset_name() {
        assert_eq!(SizePreset::Compact.name(), "Compact");
        assert_eq!(SizePreset::Default.name(), "Default");
        assert_eq!(SizePreset::Large.name(), "Large");
        assert_eq!(SizePreset::ExtraLarge.name(), "Extra Large");
    }

    #[test]
    fn size_preset_next_saturates() {
        assert_eq!(SizePreset::Compact.next(), SizePreset::Default);
        assert_eq!(SizePreset::Default.next(), SizePreset::Large);
        assert_eq!(SizePreset::Large.next(), SizePreset::ExtraLarge);
        assert_eq!(SizePreset::ExtraLarge.next(), SizePreset::ExtraLarge);
    }

    #[test]
    fn size_preset_prev_saturates() {
        assert_eq!(SizePreset::Compact.prev(), SizePreset::Compact);
        assert_eq!(SizePreset::Default.prev(), SizePreset::Compact);
        assert_eq!(SizePreset::Large.prev(), SizePreset::Default);
        assert_eq!(SizePreset::ExtraLarge.prev(), SizePreset::Large);
    }

    // ── 3. StudioTheme builder methods ──────────────────────────────────

    #[test]
    fn convenience_constructors_use_compact() {
        assert_eq!(StudioTheme::light().size_preset(), SizePreset::Compact);
        assert_eq!(StudioTheme::dark().size_preset(), SizePreset::Compact);
        assert_eq!(StudioTheme::trueblack().size_preset(), SizePreset::Compact);
        assert_eq!(
            StudioTheme::highcontrast().size_preset(),
            SizePreset::Compact
        );
    }

    #[test]
    fn convenience_constructors_store_correct_scheme() {
        assert_eq!(StudioTheme::light().scheme(), Scheme::Light);
        assert_eq!(StudioTheme::dark().scheme(), Scheme::Dark);
        assert_eq!(StudioTheme::trueblack().scheme(), Scheme::TrueBlack);
        assert_eq!(StudioTheme::highcontrast().scheme(), Scheme::HighContrast);
    }

    #[test]
    fn with_size_constructors_preserve_size() {
        for &size in &ALL_SIZES {
            assert_eq!(StudioTheme::light_with_size(size).size_preset(), size);
            assert_eq!(StudioTheme::dark_with_size(size).size_preset(), size);
            assert_eq!(StudioTheme::trueblack_with_size(size).size_preset(), size);
            assert_eq!(
                StudioTheme::highcontrast_with_size(size).size_preset(),
                size
            );
        }
    }

    #[test]
    fn from_scheme_roundtrips() {
        for &scheme in &ALL_SCHEMES {
            for &size in &ALL_SIZES {
                let t = StudioTheme::from_scheme(scheme, size);
                assert_eq!(
                    t.scheme(),
                    scheme,
                    "scheme mismatch for {scheme:?}/{size:?}"
                );
                assert_eq!(
                    t.size_preset(),
                    size,
                    "size mismatch for {scheme:?}/{size:?}"
                );
            }
        }
    }

    #[test]
    fn canvas_color_matches_palette() {
        assert_eq!(StudioTheme::light().canvas_color(), light::CANVAS);
        assert_eq!(StudioTheme::dark().canvas_color(), dark::CANVAS);
        assert_eq!(StudioTheme::trueblack().canvas_color(), trueblack::CANVAS);
        assert_eq!(
            StudioTheme::highcontrast().canvas_color(),
            highcontrast::CANVAS
        );
    }

    #[test]
    fn chrome_color_matches_surface_0() {
        assert_eq!(StudioTheme::light().chrome_color(), light::SURFACE_0);
        assert_eq!(StudioTheme::dark().chrome_color(), dark::SURFACE_0);
        assert_eq!(
            StudioTheme::trueblack().chrome_color(),
            trueblack::SURFACE_0
        );
        assert_eq!(
            StudioTheme::highcontrast().chrome_color(),
            highcontrast::SURFACE_0
        );
    }

    #[test]
    fn is_dark_delegates_to_scheme() {
        assert!(!StudioTheme::light().is_dark());
        assert!(StudioTheme::dark().is_dark());
        assert!(StudioTheme::trueblack().is_dark());
        assert!(StudioTheme::highcontrast().is_dark());
    }

    // ── 4. Color derivation properties ──────────────────────────────────

    #[test]
    fn text_colors_are_opaque() {
        for t in all_themes() {
            let tc = t.colors();
            assert_eq!(
                tc.text.alpha(),
                1.0,
                "text alpha for {:?}/{:?}",
                t.scheme(),
                t.size_preset()
            );
            assert_eq!(
                tc.text_secondary.alpha(),
                1.0,
                "text_secondary alpha for {:?}/{:?}",
                t.scheme(),
                t.size_preset()
            );
            assert_eq!(
                tc.text_tertiary.alpha(),
                1.0,
                "text_tertiary alpha for {:?}/{:?}",
                t.scheme(),
                t.size_preset()
            );
        }
    }

    #[test]
    fn accent_differs_from_background() {
        for t in all_themes() {
            let tc = t.colors();
            assert_ne!(
                tc.primary,
                tc.background,
                "accent == background for {:?}/{:?}",
                t.scheme(),
                t.size_preset()
            );
        }
    }

    #[test]
    fn trueblack_canvas_is_pure_black() {
        let c = StudioTheme::trueblack().canvas_color();
        assert_eq!(c.linear_r(), 0.0);
        assert_eq!(c.linear_g(), 0.0);
        assert_eq!(c.linear_b(), 0.0);
        assert_eq!(c.alpha(), 1.0);
    }

    #[test]
    fn trueblack_and_highcontrast_have_zero_shadows() {
        for &scheme in &[Scheme::TrueBlack, Scheme::HighContrast] {
            let t = StudioTheme::from_scheme(scheme, SizePreset::Compact);
            assert_eq!(t.panel().shadow, 0.0, "panel shadow for {scheme:?}");
            assert_eq!(t.toast().shadow, 0.0, "toast shadow for {scheme:?}");
            assert_eq!(t.menu().shadow, 0.0, "menu shadow for {scheme:?}");

            // shadow_preset returns NONE for all levels
            for level in [
                ShadowLevel::Xs,
                ShadowLevel::Sm,
                ShadowLevel::Md,
                ShadowLevel::Lg,
                ShadowLevel::Xl,
            ] {
                let sp = t.shadow_preset(level);
                assert_eq!(
                    sp.softness, 0.0,
                    "shadow_preset({level:?}) softness for {scheme:?}"
                );
            }
        }
    }

    #[test]
    fn highcontrast_focus_ring_has_higher_alpha() {
        let hc = StudioTheme::highcontrast();
        let normal = StudioTheme::light();
        assert!(
            hc.focus_ring().color.alpha() > normal.focus_ring().color.alpha(),
            "high contrast focus ring alpha ({}) should exceed light ({})",
            hc.focus_ring().color.alpha(),
            normal.focus_ring().color.alpha(),
        );
    }

    #[test]
    fn light_and_dark_have_nonzero_shadows() {
        for &scheme in &[Scheme::Light, Scheme::Dark] {
            let t = StudioTheme::from_scheme(scheme, SizePreset::Compact);
            assert!(t.panel().shadow > 0.0, "panel shadow for {scheme:?}");
            assert!(t.toast().shadow > 0.0, "toast shadow for {scheme:?}");
            assert!(t.menu().shadow > 0.0, "menu shadow for {scheme:?}");
        }
    }

    // ── 5. Size metric monotonicity ─────────────────────────────────────

    #[test]
    fn larger_presets_have_larger_font_sizes() {
        for &scheme in &ALL_SCHEMES {
            let sizes: Vec<SizePreset> = ALL_SIZES.to_vec();
            for pair in sizes.windows(2) {
                let smaller = StudioTheme::from_scheme(scheme, pair[0]);
                let larger = StudioTheme::from_scheme(scheme, pair[1]);
                for tier in TextTier::ALL {
                    let (lo, hi) = (smaller.text_style(tier).size, larger.text_style(tier).size);
                    assert!(
                        hi > lo,
                        "{tier:?}: {:?} ({lo}) should be < {:?} ({hi}) for {scheme:?}",
                        pair[0],
                        pair[1],
                    );
                }
            }
        }
    }

    #[test]
    fn control_heights_exceed_body_font() {
        for t in all_themes() {
            let body = t.text_style(TextTier::Body).size;
            assert!(
                t.button().height >= body,
                "button height ({}) < body ({}) for {:?}/{:?}",
                t.button().height,
                body,
                t.scheme(),
                t.size_preset(),
            );
            assert!(
                t.text_input().height >= body,
                "input height ({}) < body ({}) for {:?}/{:?}",
                t.text_input().height,
                body,
                t.scheme(),
                t.size_preset(),
            );
            assert!(
                t.tabs().height >= body,
                "tab height ({}) < body ({}) for {:?}/{:?}",
                t.tabs().height,
                body,
                t.scheme(),
                t.size_preset(),
            );
        }
    }

    #[test]
    fn all_metrics_are_positive() {
        for t in all_themes() {
            let desc = format!("{:?}/{:?}", t.scheme(), t.size_preset());
            for tier in TextTier::ALL {
                assert!(t.text_style(tier).size >= 10.0, "{tier:?} for {desc}");
            }
            assert!(t.button().height > 0.0, "button.height for {desc}");
            assert!(t.text_input().height > 0.0, "text_input.height for {desc}");
            assert!(t.checkbox().size > 0.0, "checkbox.size for {desc}");
            assert!(
                t.slider().track_height > 0.0,
                "slider.track_height for {desc}"
            );
            assert!(t.panel().padding > 0.0, "panel.padding for {desc}");
            assert!(t.tabs().height > 0.0, "tabs.height for {desc}");
            assert!(t.toast().min_height > 0.0, "toast.min_height for {desc}");
            assert!(
                t.scroll_view().scrollbar_width > 0.0,
                "scrollbar_width for {desc}"
            );
        }
    }

    // ── 6. Theme trait compliance ───────────────────────────────────────

    #[test]
    fn all_trait_accessors_return_valid_values() {
        for t in all_themes() {
            let desc = format!("{:?}/{:?}", t.scheme(), t.size_preset());

            // Colors — primary fields are non-zero (not all black)
            let tc = t.colors();
            assert!(
                tc.text.linear_r() > 0.0 || tc.text.linear_g() > 0.0 || tc.text.linear_b() > 0.0,
                "text black for {desc}"
            );
            assert!(tc.primary.alpha() > 0.0, "primary transparent for {desc}");

            // Spacing
            let sp = t.spacing();
            assert!(sp.xs > 0.0, "spacing.xs for {desc}");
            assert!(sp.xl > sp.xs, "spacing not monotonic for {desc}");

            // Radii
            let r = t.radii();
            assert_eq!(r.none, 0.0, "radii.none for {desc}");
            assert!(r.full > r.xl, "radii.full for {desc}");

            // Timing
            let ti = t.timing();
            assert!(ti.fast > Duration::ZERO, "timing.fast for {desc}");
            assert!(ti.slow > ti.fast, "timing order for {desc}");

            // Widget themes — just access them to ensure no panic
            let _ = t.focus_ring();
            let _ = t.button();
            let _ = t.text_input();
            let _ = t.checkbox();
            let _ = t.slider();
            let _ = t.label();
            let _ = t.panel();
            let _ = t.list();
            let _ = t.select();
            let _ = t.scroll_view();
            let _ = t.tabs();
            let _ = t.toast();
            let _ = t.menu();
            let _ = t.menu_bar();
            let _ = t.toggle();
            let _ = t.radio();
            let _ = t.progress();
            let _ = t.split_view();
            let _ = t.table();
            let _ = t.icon_button();
            let _ = t.badge();
            let _ = t.toolbar();
            let _ = t.breadcrumb();
            let _ = t.status_bar();
            let _ = t.tooltip_theme();
            let _ = t.shortcut();
            let _ = t.drag();
            let _ = t.dialog();
            let _ = t.shadow_preset(ShadowLevel::None);
            let _ = t.shadow_preset(ShadowLevel::Md);
        }
    }

    #[test]
    fn studio_theme_uses_1px_split_dividers_with_ergonomic_hit_zone() {
        use lumina::{PointerEvent, PointerEventKind, Signal, Style, View, ViewTree};
        use lumina_ui::widgets::split_view;

        for theme in [StudioTheme::light(), StudioTheme::dark()] {
            let sv = theme.split_view();
            assert!((sv.divider_width - 1.0).abs() < 0.01);
            assert!(!sv.show_handle);

            let width = Signal::new(220.0);
            let divider_key = format!("__split_divider_px_{:?}", width.id());
            let root = View::new()
                .style(Style::new().width(800.0).height(400.0))
                .child(
                    split_view(
                        View::new().style(Style::new().width_percent(100.0).height_percent(100.0)),
                        View::new().style(Style::new().width_percent(100.0).height_percent(100.0)),
                    )
                    .first_size(&width)
                    .theme(&theme)
                    .build(),
                );
            let mut tree = ViewTree::new(root).expect("tree");
            tree.compute_layout(800.0, 400.0).expect("layout");

            let div_id = tree.find_view_by_key(&divider_key).expect("divider");
            let bounds = tree.get_bounds(div_id).expect("bounds");
            assert!((bounds.width - 1.0).abs() < 0.01);

            // Grabbing 3px left of the 1px divider still hits and drags smoothly.
            let mut ctx = lumina::InteractionContext::new();
            let mut down = PointerEvent::new(bounds.x - 3.0, 200.0);
            down.buttons_down = 1;
            tree.handle_pointer_event(&mut ctx, down, PointerEventKind::Down);
            let mut drag = PointerEvent::new(bounds.x + 27.0, 200.0);
            drag.buttons_down = 1;
            tree.handle_pointer_event(&mut ctx, drag, PointerEventKind::Move);
            tree.handle_pointer_event(
                &mut ctx,
                PointerEvent::new(bounds.x + 27.0, 200.0),
                PointerEventKind::Up,
            );
            assert!(
                (width.get() - 250.0).abs() < 0.5,
                "expected +30px drag to resize 220 -> 250, got {}",
                width.get()
            );
        }
    }

    #[test]
    fn size_preset_scales_theme_config_monotonically() {
        let base = lumina_ui::ThemeConfig::from_builtin("obsidian").expect("obsidian exists");
        let mut at_default = base.clone();
        SizePreset::Default.apply_to_config(&mut at_default);
        assert_eq!(at_default.density.scale, base.density.scale);
        assert_eq!(at_default.type_scale.ramp, base.type_scale.ramp);
        assert_eq!(at_default.toolbar.height, base.toolbar.height);

        let presets = [
            SizePreset::Compact,
            SizePreset::Default,
            SizePreset::Large,
            SizePreset::ExtraLarge,
        ];
        let configs: Vec<_> = presets
            .iter()
            .map(|&p| {
                let mut c = base.clone();
                p.apply_to_config(&mut c);
                c
            })
            .collect();
        for pair in configs.windows(2) {
            assert!(pair[0].density.scale < pair[1].density.scale);
            assert!(
                pair[0].type_scale.ramp[TextTier::Body].size
                    < pair[1].type_scale.ramp[TextTier::Body].size
            );
            assert!(pair[0].toolbar.height < pair[1].toolbar.height);
            assert!(pair[0].menu_bar.height < pair[1].menu_bar.height);
            assert!(pair[0].list.item_height < pair[1].list.item_height);
        }
    }

    #[test]
    fn menu_hover_uses_primary_text_not_accent_ink() {
        for &scheme in &ALL_SCHEMES {
            let t = StudioTheme::from_scheme(scheme, SizePreset::Compact);
            let menu = t.menu();
            assert_eq!(
                menu.hover_text,
                Some(t.colors().text),
                "menu hover text must match primary text on SURFACE_3 for {scheme:?}"
            );
            assert_eq!(
                menu.hover_shortcut_color,
                Some(t.colors().text_secondary),
                "menu hover shortcut must stay legible on SURFACE_3 for {scheme:?}"
            );
            assert_eq!(
                menu.hover_chevron_color,
                Some(t.colors().text_secondary),
                "menu hover chevron must stay legible on SURFACE_3 for {scheme:?}"
            );
            if scheme.is_dark() {
                assert_ne!(
                    menu.hover_text, menu.selected_text,
                    "dark schemes pair light text on SURFACE_3 with dark ink on amber accent ({scheme:?})"
                );
                let hover_bg = menu.hover_background.expect("hover_background");
                let hover_fg = menu.hover_text.expect("hover_text");
                assert!(
                    lumina_ui::theme::color_math::contrast_ratio(hover_fg, hover_bg) >= 3.5,
                    "dark menu hover text must have readable contrast for {scheme:?}"
                );
            }
        }
    }

    #[test]
    fn studio_dark_menu_hover_paints_light_text_on_surface_3() {
        use lumina::{
            InteractionContext, PointerEvent, PointerEventKind, Role, Shortcut, ViewTree,
        };
        use lumina_ui::widgets::{menu, menu_item};

        struct FixedMeasurer;
        impl lumina::TextMeasurer for FixedMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _: Option<f32>,
                _: Option<u16>,
                _: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.55, line_height)
            }
        }

        // Flush any cached highlight signals from earlier tests on this thread.
        lumina_ui::reset_build_ids();
        lumina_ui::reset_build_ids();

        let theme = StudioTheme::dark();
        let build_menu = || {
            lumina_ui::reset_build_ids();
            let view = menu(vec![
                menu_item("Cut").shortcut(Shortcut::cut()).into(),
                menu_item("Copy").shortcut(Shortcut::copy()).into(),
            ])
            .theme(&theme)
            .build();
            let mut tree = ViewTree::new(view).expect("menu tree");
            tree.compute_layout_with_text(400.0, 300.0, &mut FixedMeasurer)
                .expect("menu layout");
            tree
        };

        let mut tree = build_menu();
        let mut cut_bounds = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::MenuItem && v.a11y().label.as_deref() == Some("Cut") {
                cut_bounds = tree.get_bounds(v.id());
            }
        });
        let rect = cut_bounds.expect("Cut menu item bounds");
        let mut ctx = InteractionContext::new();
        tree.handle_pointer_event(
            &mut ctx,
            PointerEvent::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0),
            PointerEventKind::Move,
        );

        let hovered_tree = build_menu();
        let shortcut_str = Shortcut::cut().display();
        let mut row_bg = None;
        let mut row_text = None;
        let mut label_color = None;
        let mut shortcut_color = None;
        hovered_tree.for_each_view(|v| {
            if v.a11y().role == Role::MenuItem && v.a11y().label.as_deref() == Some("Cut") {
                let s = hovered_tree.get_style(v.id()).expect("row style");
                row_bg = Some(s.background);
                row_text = s.text_color;
            }
            if let Some(tc) = v.text_content() {
                if tc.text == "Cut" {
                    label_color = v.get_style().text_color;
                } else if tc.text == shortcut_str {
                    shortcut_color = v.get_style().text_color;
                }
            }
        });

        assert_eq!(row_bg, Some(dark::SURFACE_3));
        assert_eq!(row_text, Some(dark::TEXT_PRIMARY));
        assert_eq!(label_color, Some(dark::TEXT_PRIMARY));
        assert_eq!(shortcut_color, Some(dark::TEXT_SECONDARY));
    }

    #[test]
    fn studio_button_hierarchy_and_control_shape_match_design_system() {
        for &scheme in &ALL_SCHEMES {
            let t = StudioTheme::from_scheme(scheme, SizePreset::Compact);
            assert_eq!(
                t.control_shape(),
                ControlShape::Rounded { radius: 4.0 },
                "Studio controls use radius-sm (4px) for {scheme:?}"
            );
            let sp = t.spacing();
            assert_eq!((sp.xs, sp.sm, sp.md, sp.lg), (4.0, 8.0, 12.0, 16.0));
            let btn = t.button();
            assert_eq!(
                btn.secondary_border,
                Some((1.0, t.colors().border)),
                "Secondary button uses neutral border, not accent, for {scheme:?}"
            );
            assert_eq!(
                btn.secondary_text,
                Some(t.colors().text),
                "Secondary button text uses primary ink for {scheme:?}"
            );
            assert_eq!(
                btn.ghost_text_color,
                Some(t.colors().text_secondary),
                "Ghost button text uses secondary ink for {scheme:?}"
            );
        }
    }

    #[test]
    fn studio_schemes_meet_wcag_contrast_audit() {
        for &scheme in &ALL_SCHEMES {
            let t = StudioTheme::from_scheme(scheme, SizePreset::Compact);
            let tc = t.colors();
            let is_hc = scheme == Scheme::HighContrast;
            let text_min = if is_hc { 7.0 } else { 4.5 };
            let ui_min = if is_hc { 4.5 } else { 3.0 };
            let tertiary_min = if is_hc { 7.0 } else { 3.0 };

            let s0 = tc.background;
            let s1 = tc.surface;
            let s2 = t.text_input().background.expect("input bg");
            let s3 = t.list().hover_background.expect("hover bg");

            // Text on every chrome surface (including hover).
            for (label, bg) in [("S0", s0), ("S1", s1), ("S2", s2), ("S3", s3)] {
                let r1 = contrast_ratio(tc.text, bg);
                assert!(
                    r1 >= text_min,
                    "{scheme:?}: text on {label} = {r1:.2} < {text_min}"
                );
                let r2 = contrast_ratio(tc.text_secondary, bg);
                assert!(
                    r2 >= text_min,
                    "{scheme:?}: text_secondary on {label} = {r2:.2} < {text_min}"
                );
            }
            for (label, bg) in [("S1", s1), ("S2", s2)] {
                let r3 = contrast_ratio(tc.text_tertiary, bg);
                assert!(
                    r3 >= tertiary_min,
                    "{scheme:?}: text_tertiary on {label} = {r3:.2} < {tertiary_min}"
                );
            }

            // Semantic text on panel surface.
            for (label, fg) in [
                ("error", tc.error),
                ("success", tc.success),
                ("warning", tc.warning),
            ] {
                let r = contrast_ratio(fg, s1);
                assert!(
                    r >= text_min,
                    "{scheme:?}: {label} on S1 = {r:.2} < {text_min}"
                );
            }

            // Primary button, menu selection, and selected shortcut ink.
            let btn_bg = t.button().primary_background.expect("primary_bg");
            let btn_fg = t.button().primary_text.expect("primary_text");
            assert!(
                contrast_ratio(btn_fg, btn_bg) >= text_min,
                "{scheme:?}: button ink"
            );
            let menu_sel_bg = t.menu().selected_background.expect("menu sel bg");
            let menu_sel_sc = t.menu().selected_shortcut_color.expect("menu sel sc");
            assert!(
                contrast_ratio(menu_sel_sc, menu_sel_bg) >= text_min,
                "{scheme:?}: menu selected shortcut"
            );

            // List selection: both readable text AND visible separation from panel surface.
            let list_sel_bg = t.list().selected_background.expect("list sel bg");
            let list_sel_fg = t.list().selected_text.expect("list sel fg");
            assert!(
                contrast_ratio(list_sel_fg, list_sel_bg) >= text_min,
                "{scheme:?}: list selected text"
            );
            assert!(
                contrast_ratio(list_sel_bg, s1) >= 1.20,
                "{scheme:?}: list selected bg vs S1 = {:.2} < 1.20",
                contrast_ratio(list_sel_bg, s1)
            );

            // Text input selection keeps primary text readable and visible.
            let input_sel = composite_over(tc.selection, s2);
            assert!(
                contrast_ratio(tc.text, input_sel) >= text_min,
                "{scheme:?}: text on input selection = {:.2}",
                contrast_ratio(tc.text, input_sel)
            );

            // Focus ring & interactive control rims (WCAG 1.4.11).
            for (label, bg) in [("S0", s0), ("S1", s1), ("S2", s2)] {
                let r = contrast_ratio(t.focus_ring().color, bg);
                assert!(
                    r >= ui_min,
                    "{scheme:?}: focus_ring on {label} = {r:.2} < {ui_min}"
                );
            }
            let input_border = t.text_input().border_color.expect("input border");
            assert!(
                contrast_ratio(input_border, s2) >= ui_min,
                "{scheme:?}: input border on S2 = {:.2}",
                contrast_ratio(input_border, s2)
            );

            // Toggle knob contrast in BOTH off and on states.
            let tg = t.toggle();
            let off_bg = tg.off_color.expect("toggle off");
            let off_knob = tg.knob_color.expect("toggle knob");
            let on_bg = tg.on_color.expect("toggle on");
            let on_knob = tg.on_knob_color.unwrap_or(off_knob);
            assert!(
                contrast_ratio(off_knob, off_bg) >= ui_min,
                "{scheme:?}: toggle off knob = {:.2}",
                contrast_ratio(off_knob, off_bg)
            );
            assert!(
                contrast_ratio(on_knob, on_bg) >= ui_min,
                "{scheme:?}: toggle on knob = {:.2}",
                contrast_ratio(on_knob, on_bg)
            );

            // Accent chrome helpers guarantee AA across all schemes.
            let (pill_bg, pill_fg) = accent_pill(tc.primary, s1, 0.14);
            let pill_eff = composite_over(pill_bg, s1);
            assert!(
                contrast_ratio(pill_fg, pill_eff) >= 4.49,
                "{scheme:?}: accent_pill text = {:.2}",
                contrast_ratio(pill_fg, pill_eff)
            );
            assert!(
                contrast_ratio(pill_eff, s1) >= 1.15,
                "{scheme:?}: accent_pill visibility = {:.2}",
                contrast_ratio(pill_eff, s1)
            );
            let (row_bg, row_fg, row_bar) = selected_row_colors(&t);
            let row_eff = composite_over(row_bg, s1);
            assert!(
                contrast_ratio(row_fg, row_eff) >= 4.49,
                "{scheme:?}: selected_row fg"
            );
            assert!(
                contrast_ratio(row_bar, row_eff) >= 2.99,
                "{scheme:?}: selected_row bar"
            );
        }
    }

    #[test]
    fn custom_accent_derivation_maintains_button_and_focus_contrast() {
        for &scheme in &ALL_SCHEMES {
            for &hex in &[0x0A84FF_u32, 0x22C55E, 0xE2BA5A, 0xEC4899, 0x6366F1] {
                let t = StudioTheme::from_scheme_with_accent(
                    scheme,
                    SizePreset::Compact,
                    Some(Color::hex(hex)),
                );
                let btn_bg = t.button().primary_background.expect("primary_bg");
                let btn_fg = t.button().primary_text.expect("primary_text");
                assert!(
                    contrast_ratio(btn_fg, btn_bg) >= 4.5,
                    "{scheme:?} custom #{hex:06X}: button ink {:.2} < 4.5",
                    contrast_ratio(btn_fg, btn_bg)
                );
                let s2 = t.text_input().background.expect("input bg");
                let ring = t.focus_ring().color;
                assert!(
                    contrast_ratio(ring, s2) >= 3.0,
                    "{scheme:?} custom #{hex:06X}: focus ring on S2 {:.2} < 3.0",
                    contrast_ratio(ring, s2)
                );
            }
        }
    }
}
