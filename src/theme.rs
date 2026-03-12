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

use lumina_ui::theme::{
    ButtonTheme, CheckboxTheme, ControlPlacement, FocusIndicatorStyle, FocusRingTheme,
    IconButtonMetrics, InteractionStates, LabelTheme, ListTheme, MenuBarTheme, MenuTheme,
    PanelTheme, ScrollViewTheme, SelectTheme, SliderTheme, TabsTheme, TextInputTheme, Theme,
    ThemeAnimation, ThemeColors, ThemeRadii, ThemeSpacing, ThumbMaterial, ThumbVisuals, ToastTheme,
};

// =============================================================================
// Studio Light Palette
// =============================================================================

/// Studio Light color palette — warm stone neutrals with amber accent.
#[allow(missing_docs)]
pub mod light {
    use lumina::Color;

    // Canvas
    pub const CANVAS: Color = Color::WHITE;

    // Chrome surfaces (warm off-white, stone undertone)
    pub const SURFACE_0: Color = Color::from_linear_rgb(0.933, 0.925, 0.910); // #EEE9E8 — page bg, noticeably darker
    pub const SURFACE_1: Color = Color::from_linear_rgb(0.988, 0.984, 0.976); // #FCFBF9 — panels, nearly white, lifted
    pub const SURFACE_2: Color = Color::from_linear_rgb(0.925, 0.918, 0.898); // #ECE9E5 — input wells
    pub const SURFACE_3: Color = Color::from_linear_rgb(0.878, 0.871, 0.847); // #E0DED8 — hover

    // Borders
    pub const BORDER: Color = Color::from_linear_rgb(0.792, 0.784, 0.757); // #CAC8C1
    pub const BORDER_SUBTLE: Color = Color::from_linear_rgb(0.878, 0.871, 0.847); // #E0DED8

    // Text — darkened for legibility at small sizes
    pub const TEXT_PRIMARY: Color = Color::from_linear_rgb(0.110, 0.106, 0.098); // #1C1B19
    pub const TEXT_SECONDARY: Color = Color::from_linear_rgb(0.333, 0.322, 0.302); // #55524D — 7:1 on surface-1
    pub const TEXT_TERTIARY: Color = Color::from_linear_rgb(0.478, 0.463, 0.439); // #7A7670 — 4.6:1 on surface-1

    // Accent (amber / golden light)
    pub const ACCENT: Color = Color::from_linear_rgb(0.761, 0.490, 0.102); // #C27D1A
    pub const ACCENT_HOVER: Color = Color::from_linear_rgb(0.659, 0.416, 0.078); // #A86A14
    pub const ACCENT_PRESSED: Color = Color::from_linear_rgb(0.557, 0.345, 0.059); // #8E580F
    pub const ACCENT_SUBTLE: Color = Color::from_linear_rgb(0.992, 0.961, 0.910); // #FDF5E8
    pub const ACCENT_TEXT: Color = Color::from_linear_rgb(0.110, 0.106, 0.098); // #1C1B19 — dark text for AA contrast on amber

    // Semantic
    pub const DANGER: Color = Color::from_linear_rgb(0.769, 0.267, 0.176); // #C4442D
    pub const DANGER_SUBTLE: Color = Color::from_linear_rgb(0.992, 0.941, 0.933); // #FDF0EE
    pub const SUCCESS: Color = Color::from_linear_rgb(0.239, 0.486, 0.247); // #3D7C3F
    pub const SUCCESS_SUBTLE: Color = Color::from_linear_rgb(0.933, 0.965, 0.933); // #EEF6EE
    pub const WARNING: Color = Color::from_linear_rgb(0.722, 0.525, 0.043); // #B8860B
    pub const WARNING_SUBTLE: Color = Color::from_linear_rgb(0.992, 0.961, 0.898); // #FDF5E5

    // Focus
    pub const FOCUS_RING: Color = Color::from_linear_rgba(0.761, 0.490, 0.102, 0.5);

    // Selection
    pub const SELECTION: Color = Color::from_linear_rgba(0.761, 0.490, 0.102, 0.2);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::from_linear_rgba(0.0, 0.0, 0.0, 0.04);
    pub const PRESS_OVERLAY: Color = Color::from_linear_rgba(0.0, 0.0, 0.0, 0.08);

    // Disabled
    pub const DISABLED_BG: Color = Color::from_linear_rgb(0.925, 0.918, 0.898); // #ECE9E5
    pub const DISABLED_TEXT: Color = Color::from_linear_rgb(0.557, 0.541, 0.514); // #8E8A83
}

// =============================================================================
// Studio Dark Palette
// =============================================================================

/// Studio Dark color palette — warm charcoal with brighter amber accent.
#[allow(missing_docs)]
pub mod dark {
    use lumina::Color;

    // Canvas (slightly warmer/lighter than chrome)
    pub const CANVAS: Color = Color::from_linear_rgb(0.118, 0.114, 0.106); // #1E1D1B

    // Chrome surfaces (deep warm charcoal)
    pub const SURFACE_0: Color = Color::from_linear_rgb(0.090, 0.086, 0.075); // #171613
    pub const SURFACE_1: Color = Color::from_linear_rgb(0.133, 0.129, 0.125); // #222120
    pub const SURFACE_2: Color = Color::from_linear_rgb(0.173, 0.169, 0.157); // #2C2B28
    pub const SURFACE_3: Color = Color::from_linear_rgb(0.220, 0.212, 0.184); // #38362F

    // Borders
    pub const BORDER: Color = Color::from_linear_rgb(0.239, 0.231, 0.208); // #3D3B35
    pub const BORDER_SUBTLE: Color = Color::from_linear_rgb(0.173, 0.169, 0.157); // #2C2B28

    // Text (not pure white — slightly warm for comfort)
    pub const TEXT_PRIMARY: Color = Color::from_linear_rgb(0.929, 0.925, 0.918); // #EDECEA
    pub const TEXT_SECONDARY: Color = Color::from_linear_rgb(0.612, 0.596, 0.569); // #9C9891
    pub const TEXT_TERTIARY: Color = Color::from_linear_rgb(0.420, 0.408, 0.384); // #6B6862

    // Accent (warmer/brighter amber for dark backgrounds)
    pub const ACCENT: Color = Color::from_linear_rgb(0.878, 0.627, 0.247); // #E0A03F
    pub const ACCENT_HOVER: Color = Color::from_linear_rgb(0.922, 0.706, 0.353); // #EBB45A
    pub const ACCENT_PRESSED: Color = Color::from_linear_rgb(0.780, 0.553, 0.196); // #C78D32
    pub const ACCENT_SUBTLE: Color = Color::from_linear_rgb(0.173, 0.145, 0.090); // #2C2517
    pub const ACCENT_TEXT: Color = Color::from_linear_rgb(0.090, 0.086, 0.075); // #171613

    // Semantic
    pub const DANGER: Color = Color::from_linear_rgb(0.878, 0.357, 0.263); // #E05B43
    pub const DANGER_SUBTLE: Color = Color::from_linear_rgb(0.173, 0.114, 0.102); // #2C1D1A
    pub const SUCCESS: Color = Color::from_linear_rgb(0.361, 0.627, 0.369); // #5CA05E
    pub const SUCCESS_SUBTLE: Color = Color::from_linear_rgb(0.102, 0.173, 0.102); // #1A2C1A
    pub const WARNING: Color = Color::from_linear_rgb(0.831, 0.627, 0.090); // #D4A017
    pub const WARNING_SUBTLE: Color = Color::from_linear_rgb(0.173, 0.145, 0.082); // #2C2515

    // Focus
    pub const FOCUS_RING: Color = Color::from_linear_rgba(0.878, 0.627, 0.247, 0.5);

    // Selection
    pub const SELECTION: Color = Color::from_linear_rgba(0.878, 0.627, 0.247, 0.2);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.06);
    pub const PRESS_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.10);

    // Disabled
    pub const DISABLED_BG: Color = Color::from_linear_rgb(0.153, 0.149, 0.137); // #272623
    pub const DISABLED_TEXT: Color = Color::from_linear_rgb(0.420, 0.408, 0.384); // #6B6862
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
#[allow(missing_docs)]
pub mod trueblack {
    use lumina::Color;

    // Canvas — pure black, OLED pixels off
    pub const CANVAS: Color = Color::from_linear_rgb(0.0, 0.0, 0.0); // #000000

    // Chrome surfaces — barely-above-black warm grays
    pub const SURFACE_0: Color = Color::from_linear_rgb(0.0, 0.0, 0.0); // #000000 — same as canvas
    pub const SURFACE_1: Color = Color::from_linear_rgb(0.078, 0.075, 0.063); // #141310 — panels
    pub const SURFACE_2: Color = Color::from_linear_rgb(0.110, 0.106, 0.094); // #1C1B18 — input wells
    pub const SURFACE_3: Color = Color::from_linear_rgb(0.145, 0.141, 0.125); // #252420 — hover

    // Borders — brighter than dark mode (primary separation on black)
    pub const BORDER: Color = Color::from_linear_rgb(0.278, 0.267, 0.239); // #474439 — stronger
    pub const BORDER_SUBTLE: Color = Color::from_linear_rgb(0.196, 0.188, 0.169); // #32302B

    // Text — dimmer than dark mode to reduce harsh contrast on pure black
    pub const TEXT_PRIMARY: Color = Color::from_linear_rgb(0.835, 0.831, 0.820); // #D5D4D1
    pub const TEXT_SECONDARY: Color = Color::from_linear_rgb(0.533, 0.518, 0.494); // #88847E
    pub const TEXT_TERTIARY: Color = Color::from_linear_rgb(0.373, 0.361, 0.341); // #5F5C57

    // Accent — same amber family, slightly less saturated for OLED
    pub const ACCENT: Color = Color::from_linear_rgb(0.835, 0.600, 0.247); // #D5993F
    pub const ACCENT_HOVER: Color = Color::from_linear_rgb(0.878, 0.675, 0.333); // #E0AC55
    pub const ACCENT_PRESSED: Color = Color::from_linear_rgb(0.741, 0.529, 0.188); // #BD8730
    pub const ACCENT_SUBTLE: Color = Color::from_linear_rgb(0.114, 0.098, 0.055); // #1D190E
    pub const ACCENT_TEXT: Color = Color::from_linear_rgb(0.0, 0.0, 0.0); // #000000

    // Semantic
    pub const DANGER: Color = Color::from_linear_rgb(0.835, 0.341, 0.251); // #D55740
    pub const DANGER_SUBTLE: Color = Color::from_linear_rgb(0.133, 0.082, 0.067); // #221511
    pub const SUCCESS: Color = Color::from_linear_rgb(0.341, 0.600, 0.349); // #579959
    pub const SUCCESS_SUBTLE: Color = Color::from_linear_rgb(0.071, 0.133, 0.071); // #122212
    pub const WARNING: Color = Color::from_linear_rgb(0.788, 0.600, 0.086); // #C99916
    pub const WARNING_SUBTLE: Color = Color::from_linear_rgb(0.114, 0.098, 0.047); // #1D190C

    // Focus
    pub const FOCUS_RING: Color = Color::from_linear_rgba(0.835, 0.600, 0.247, 0.5);

    // Selection
    pub const SELECTION: Color = Color::from_linear_rgba(0.835, 0.600, 0.247, 0.2);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.05);
    pub const PRESS_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.08);

    // Disabled
    pub const DISABLED_BG: Color = Color::from_linear_rgb(0.094, 0.090, 0.078); // #181714
    pub const DISABLED_TEXT: Color = Color::from_linear_rgb(0.373, 0.361, 0.341); // #5F5C57
}

// =============================================================================
// Studio High Contrast Palette
// =============================================================================

/// Studio High Contrast color palette — maximum legibility, color-blind safe.
///
/// Design philosophy:
/// - Near-black background (#050505) with pure white text for maximum contrast
/// - All text levels meet WCAG AAA (7:1+) on all surfaces
/// - **Blue replaces green for success** — safe for red-green color blindness
/// - Neutral gray surfaces (no warm tint) for clearest possible color distinction
/// - Bright, saturated borders (#888) for strong visual separation
/// - Focus rings always visible (not keyboard-only), higher opacity
/// - Zero shadows (same as True Black — borders carry structure)
#[allow(missing_docs)]
pub mod highcontrast {
    use lumina::Color;

    // Canvas — near-black
    pub const CANVAS: Color = Color::from_linear_rgb(0.020, 0.020, 0.020); // #050505

    // Surfaces — clear dark steps, neutral gray
    pub const SURFACE_0: Color = Color::from_linear_rgb(0.020, 0.020, 0.020); // #050505
    pub const SURFACE_1: Color = Color::from_linear_rgb(0.102, 0.102, 0.102); // #1A1A1A
    pub const SURFACE_2: Color = Color::from_linear_rgb(0.165, 0.165, 0.165); // #2A2A2A
    pub const SURFACE_3: Color = Color::from_linear_rgb(0.227, 0.227, 0.227); // #3A3A3A

    // Borders — bright, strong visual separation
    pub const BORDER: Color = Color::from_linear_rgb(0.533, 0.533, 0.533); // #888888
    pub const BORDER_SUBTLE: Color = Color::from_linear_rgb(0.400, 0.400, 0.400); // #666666

    // Text — maximum contrast, pure white primary
    pub const TEXT_PRIMARY: Color = Color::WHITE; // #FFFFFF
    pub const TEXT_SECONDARY: Color = Color::from_linear_rgb(0.800, 0.800, 0.800); // #CCCCCC — 11:1 on surface-1
    pub const TEXT_TERTIARY: Color = Color::from_linear_rgb(0.667, 0.667, 0.667); // #AAAAAA — 7.7:1 on surface-1 (AAA)

    // Accent — vivid amber
    pub const ACCENT: Color = Color::from_linear_rgb(1.0, 0.690, 0.125); // #FFB020
    pub const ACCENT_HOVER: Color = Color::from_linear_rgb(1.0, 0.753, 0.251); // #FFC040
    pub const ACCENT_PRESSED: Color = Color::from_linear_rgb(0.878, 0.565, 0.063); // #E09010
    pub const ACCENT_SUBTLE: Color = Color::from_linear_rgb(0.165, 0.125, 0.063); // #2A2010
    pub const ACCENT_TEXT: Color = Color::from_linear_rgb(0.0, 0.0, 0.0); // #000000

    // Semantic — color-blind safe: blue replaces green for success
    pub const DANGER: Color = Color::from_linear_rgb(1.0, 0.333, 0.333); // #FF5555
    pub const DANGER_SUBTLE: Color = Color::from_linear_rgb(0.200, 0.067, 0.067); // #331111
    pub const SUCCESS: Color = Color::from_linear_rgb(0.267, 0.667, 1.0); // #44AAFF — blue, safe for color blindness
    pub const SUCCESS_SUBTLE: Color = Color::from_linear_rgb(0.039, 0.102, 0.200); // #0A1A33
    pub const WARNING: Color = Color::from_linear_rgb(1.0, 0.843, 0.0); // #FFD700
    pub const WARNING_SUBTLE: Color = Color::from_linear_rgb(0.200, 0.176, 0.0); // #332D00

    // Focus — high opacity for maximum visibility
    pub const FOCUS_RING: Color = Color::from_linear_rgba(1.0, 0.690, 0.125, 0.7);

    // Selection
    pub const SELECTION: Color = Color::from_linear_rgba(1.0, 0.690, 0.125, 0.3);

    // Overlays — more pronounced
    pub const HOVER_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.10);
    pub const PRESS_OVERLAY: Color = Color::from_linear_rgba(1.0, 1.0, 1.0, 0.15);

    // Disabled — still readable
    pub const DISABLED_BG: Color = Color::from_linear_rgb(0.102, 0.102, 0.102); // #1A1A1A
    pub const DISABLED_TEXT: Color = Color::from_linear_rgb(0.400, 0.400, 0.400); // #666666
}

// =============================================================================
// Size Presets
// =============================================================================

/// Color scheme variant for the Studio theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
pub struct StudioTheme {
    scheme: Scheme,
    size: SizePreset,
    colors: ThemeColors,
    spacing: ThemeSpacing,
    radii: ThemeRadii,
    animation: ThemeAnimation,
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
    icon_button: IconButtonMetrics,
}

impl StudioTheme {
    /// Creates Studio Light at Compact size.
    pub fn light() -> Self {
        Self::build(SizePreset::Compact, Scheme::Light)
    }

    /// Creates Studio Dark at Compact size.
    pub fn dark() -> Self {
        Self::build(SizePreset::Compact, Scheme::Dark)
    }

    /// Creates Studio True Black (OLED) at Compact size.
    pub fn trueblack() -> Self {
        Self::build(SizePreset::Compact, Scheme::TrueBlack)
    }

    /// Creates Studio Light at the given size preset.
    pub fn light_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::Light)
    }

    /// Creates Studio Dark at the given size preset.
    pub fn dark_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::Dark)
    }

    /// Creates Studio True Black (OLED) at the given size preset.
    pub fn trueblack_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::TrueBlack)
    }

    /// Creates Studio High Contrast at Compact size.
    pub fn highcontrast() -> Self {
        Self::build(SizePreset::Compact, Scheme::HighContrast)
    }

    /// Creates Studio High Contrast at the given size preset.
    pub fn highcontrast_with_size(size: SizePreset) -> Self {
        Self::build(size, Scheme::HighContrast)
    }

    /// Creates a theme from a scheme and size preset.
    pub fn from_scheme(scheme: Scheme, size: SizePreset) -> Self {
        Self::build(size, scheme)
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

    fn build(size: SizePreset, scheme: Scheme) -> Self {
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

        // True black / High contrast: zero shadows, borders carry structure
        let panel_shadow = match scheme {
            Scheme::Light => 6.0,
            Scheme::Dark => 8.0,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };
        let panel_shadow_alpha = match scheme {
            Scheme::Light => 0.08,
            Scheme::Dark => 0.25,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };
        let toast_shadow = match scheme {
            Scheme::Light => 12.0,
            Scheme::Dark => 12.0,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };
        let toast_shadow_alpha = match scheme {
            Scheme::Light => 0.08,
            Scheme::Dark => 0.25,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };
        let select_shadow = match scheme {
            Scheme::Light => 16.0,
            Scheme::Dark => 16.0,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };
        let select_shadow_alpha = match scheme {
            Scheme::Light => 0.12,
            Scheme::Dark => 0.25,
            Scheme::TrueBlack | Scheme::HighContrast => 0.0,
        };

        Self {
            scheme,
            size,

            colors: ThemeColors {
                primary: pal!(ACCENT),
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
                divider: pal!(BORDER_SUBTLE),
                focus_ring: pal!(FOCUS_RING),
                selection: pal!(SELECTION),
                hover_overlay: pal!(HOVER_OVERLAY),
                press_overlay: pal!(PRESS_OVERLAY),
            },

            spacing: ThemeSpacing {
                xs: 2.0,
                sm: 4.0,
                md: 8.0,
                lg: 16.0,
                xl: 24.0,
                xxl: 32.0,
            },

            radii: ThemeRadii {
                none: 0.0,
                sm: 4.0,
                md: 6.0,
                lg: 8.0,
                xl: 12.0,
                full: 9999.0,
            },

            animation: ThemeAnimation {
                fast: 0.08,
                normal: 0.12,
                slow: 0.18,
                spring_stiffness: 350.0,
                spring_damping: 1.0,
            },

            focus_ring: FocusRingTheme {
                style: FocusIndicatorStyle::Ring,
                width: m.focus_width,
                offset: m.focus_offset,
                color: pal!(FOCUS_RING),
                corner_radius_offset: 2.0,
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
                corner_radius: 6.0,
                border_width: 1.0,
                primary_background: Some(pal!(ACCENT)),
                primary_hover: Some(pal!(ACCENT_HOVER)),
                primary_pressed: Some(pal!(ACCENT_PRESSED)),
                primary_text: Some(pal!(ACCENT_TEXT)),
                secondary_background: Some(Color::TRANSPARENT),
                secondary_text: Some(pal!(TEXT_SECONDARY)),
                ghost_hover_background: Some(pal!(SURFACE_3)),
                disabled_background: Some(pal!(DISABLED_BG)),
                disabled_text: Some(pal!(DISABLED_TEXT)),
                font_size: m.body,
                gradient_strength: 0.0,
            },

            text_input: TextInputTheme {
                height: m.control_height,
                padding_horizontal: m.input_padding_h,
                padding_vertical: m.control_padding_v,
                corner_radius: 4.0,
                border_width: 1.0,
                background: Some(pal!(SURFACE_2)),
                border_color: Some(pal!(BORDER)),
                focus_border_color: Some(pal!(ACCENT)),
                text_color: Some(pal!(TEXT_PRIMARY)),
                placeholder_color: Some(pal!(TEXT_TERTIARY)),
                selection_color: Some(pal!(SELECTION)),
                cursor_color: Some(pal!(ACCENT)),
                cursor_width: 1.5,
                cursor_blink_ms: 530,
                font_size: m.body,
            },

            checkbox: CheckboxTheme {
                size: m.checkbox_size,
                corner_radius: m.checkbox_radius,
                border_width: m.checkbox_border,
                label_gap: m.checkbox_gap,
                unchecked_background: Some(pal!(SURFACE_2)),
                unchecked_border: Some(pal!(BORDER)),
                checked_background: Some(pal!(ACCENT)),
                check_color: Some(pal!(ACCENT_TEXT)),
                hover_background: Some(pal!(HOVER_OVERLAY)),
                font_size: m.body,
            },

            slider: SliderTheme {
                track_height: m.track_height,
                track_radius: m.track_height / 2.0,
                track_background: Some(pal!(SURFACE_3)),
                track_fill: Some(pal!(ACCENT)),
                thumb: InteractionStates {
                    idle: ThumbVisuals {
                        size: m.thumb_size,
                        color: match scheme {
                            Scheme::Light => Color::WHITE,
                            Scheme::Dark => dark::TEXT_PRIMARY,
                            Scheme::TrueBlack => trueblack::TEXT_PRIMARY,
                            Scheme::HighContrast => highcontrast::TEXT_PRIMARY,
                        },
                        border_width: if is_dark { 0.0 } else { 0.5 },
                        border_color: if is_dark {
                            Color::TRANSPARENT
                        } else {
                            light::BORDER
                        },
                        shadow_softness: if matches!(
                            scheme,
                            Scheme::TrueBlack | Scheme::HighContrast
                        ) {
                            0.0
                        } else {
                            3.0
                        },
                        shadow_color: Color::from_linear_rgba(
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
                        color: pal!(ACCENT),
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                        shadow_softness: 4.0,
                        shadow_color: pal!(ACCENT).with_alpha(0.3),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    }),
                    disabled: Some(ThumbVisuals {
                        size: m.thumb_size,
                        color: pal!(DISABLED_BG),
                        border_width: 0.5,
                        border_color: pal!(BORDER),
                        shadow_softness: 1.0,
                        shadow_color: Color::from_linear_rgba(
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
                show_tooltip: true,
            },

            label: LabelTheme {
                font_size: m.body,
                heading_size: m.heading,
                subheading_size: m.subheading,
                small_size: m.small,
                color: Some(pal!(TEXT_PRIMARY)),
                secondary_color: Some(pal!(TEXT_SECONDARY)),
                line_height: 1.5,
            },

            panel: PanelTheme {
                padding: m.panel_padding,
                gap: m.panel_gap,
                corner_radius: 6.0,
                border_width: 1.0,
                background: Some(pal!(SURFACE_1)),
                border_color: Some(pal!(BORDER)),
                shadow: panel_shadow,
                shadow_color: Some(Color::from_linear_rgba(0.0, 0.0, 0.0, panel_shadow_alpha)),
                glass_blur: 0.0,
            },

            list: ListTheme {
                item_height: m.item_height,
                item_padding: m.item_padding,
                gap: 0.0,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(pal!(SURFACE_3)),
                selected_background: Some(pal!(ACCENT_SUBTLE)),
                selected_text: Some(pal!(TEXT_PRIMARY)),
                striped: false,
                stripe_color: None,
            },

            select: SelectTheme {
                menu_corner_radius: 6.0,
                menu_border_width: 1.0,
                menu_padding: m.menu_padding,
                menu_min_width: m.menu_min_width,
                menu_shadow: select_shadow,
                menu_shadow_color: Color::from_linear_rgba(0.0, 0.0, 0.0, select_shadow_alpha),
                menu_background: Some(match scheme {
                    Scheme::Light => light::CANVAS,
                    Scheme::Dark => dark::SURFACE_1,
                    Scheme::TrueBlack => trueblack::SURFACE_1,
                    Scheme::HighContrast => highcontrast::SURFACE_1,
                }),
                menu_border_color: Some(pal!(BORDER)),
            },

            scroll_view: ScrollViewTheme {
                scrollbar_width: m.scrollbar_width,
                min_thumb_height: m.scroll_min_thumb,
                scrollbar_radius: m.scrollbar_width / 2.0,
                track_color: Some(Color::TRANSPARENT),
                thumb_color: Some(if is_dark {
                    Color::from_linear_rgba(1.0, 1.0, 1.0, 0.15)
                } else {
                    Color::from_linear_rgba(0.0, 0.0, 0.0, 0.2)
                }),
                thumb_hover_color: Some(if is_dark {
                    Color::from_linear_rgba(1.0, 1.0, 1.0, 0.25)
                } else {
                    Color::from_linear_rgba(0.0, 0.0, 0.0, 0.35)
                }),
                auto_hide: true,
                fade_duration: 0.12,
            },

            tabs: TabsTheme {
                height: m.tab_height,
                padding_horizontal: m.tab_padding_h,
                gap: 0.0,
                indicator_height: m.tab_indicator,
                indicator_color: Some(pal!(ACCENT)),
                active_text: Some(pal!(TEXT_PRIMARY)),
                inactive_text: Some(pal!(TEXT_SECONDARY)),
                hover_background: Some(pal!(SURFACE_3)),
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                indicator_radius: 1.0,
                font_size: m.body,
            },

            toast: ToastTheme {
                min_height: m.toast_height,
                padding_horizontal: m.toast_padding_h,
                padding_vertical: m.toast_padding_v,
                corner_radius: 6.0,
                background: Some(pal!(SURFACE_1)),
                text_color: Some(pal!(TEXT_PRIMARY)),
                shadow: toast_shadow,
                shadow_color: Some(Color::from_linear_rgba(0.0, 0.0, 0.0, toast_shadow_alpha)),
                font_size: m.body,
                max_width: m.toast_max_width,
                dismiss_placement: ControlPlacement::Inline,
                dismiss_inset: 6.0,
                info_background: Some(pal!(ACCENT_SUBTLE)),
                success_background: Some(match scheme {
                    Scheme::Light => Color::from_linear_rgb(0.878, 0.949, 0.878), // #E0F2E0
                    Scheme::Dark => Color::from_linear_rgb(0.133, 0.208, 0.133),  // #223522
                    Scheme::TrueBlack => Color::from_linear_rgb(0.059, 0.110, 0.059), // #0F1C0F
                    Scheme::HighContrast => Color::from_linear_rgb(0.067, 0.133, 0.267), // #112244 (blue tint)
                }),
                warning_background: Some(match scheme {
                    Scheme::Light => Color::from_linear_rgb(0.996, 0.933, 0.820), // #FEED1
                    Scheme::Dark => Color::from_linear_rgb(0.208, 0.180, 0.102),  // #352E1A
                    Scheme::TrueBlack => Color::from_linear_rgb(0.110, 0.094, 0.039), // #1C180A
                    Scheme::HighContrast => Color::from_linear_rgb(0.267, 0.233, 0.067), // #443B11
                }),
                error_background: Some(match scheme {
                    Scheme::Light => Color::from_linear_rgb(0.976, 0.839, 0.808), // #F9D6CE
                    Scheme::Dark => Color::from_linear_rgb(0.231, 0.133, 0.114),  // #3B221D
                    Scheme::TrueBlack => Color::from_linear_rgb(0.133, 0.063, 0.047), // #221008
                    Scheme::HighContrast => Color::from_linear_rgb(0.267, 0.100, 0.100), // #441A1A
                }),
            },

            menu: MenuTheme {
                corner_radius: 6.0,
                border_width: 1.0,
                padding: m.menu_padding,
                min_width: m.menu_min_width,
                shadow: select_shadow,
                shadow_color: Color::from_linear_rgba(0.0, 0.0, 0.0, select_shadow_alpha),
                background: Some(match scheme {
                    Scheme::Light => light::CANVAS,
                    Scheme::Dark => dark::SURFACE_1,
                    Scheme::TrueBlack => trueblack::SURFACE_1,
                    Scheme::HighContrast => highcontrast::SURFACE_1,
                }),
                border_color: Some(pal!(BORDER)),

                item_height: m.item_height,
                item_padding: m.item_padding,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(pal!(SURFACE_3)),
                selected_background: Some(pal!(ACCENT)),
                selected_text: Some(pal!(ACCENT_TEXT)),

                shortcut_color: Some(pal!(TEXT_TERTIARY)),
                selected_shortcut_color: Some(pal!(ACCENT_TEXT).with_alpha(0.7)),

                chevron_color: Some(pal!(TEXT_TERTIARY)),
                selected_chevron_color: Some(pal!(ACCENT_TEXT)),

                separator_height: 1.0,
                separator_color: Some(pal!(BORDER)),
                separator_inset: 12.0,
                separator_padding: 4.0,

                section_font_size: m.small,
                section_color: Some(pal!(TEXT_SECONDARY)),
                section_padding_top: 8.0,

                checkmark_glyph: '\u{2713}',
            },

            menu_bar: MenuBarTheme {
                height: m.tab_height,
                background: Some(pal!(SURFACE_1)),
                border_width: 1.0,
                border_color: Some(pal!(BORDER)),
                title_padding_horizontal: m.tab_padding_h,
                title_font_size: m.body,
                title_color: Some(pal!(TEXT_PRIMARY)),
                active_background: Some(pal!(SURFACE_3)),
                active_text: Some(pal!(TEXT_PRIMARY)),
                hover_background: Some(pal!(HOVER_OVERLAY)),
                gap: 0.0,
            },

            icon_button: IconButtonMetrics {
                visual_size: m.icon_visual,
                corner_radius: 4.0,
                glyph_size: m.icon_glyph,
                hover_opacity: if is_dark { 0.08 } else { 0.06 },
            },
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
    fn spacing(&self) -> &ThemeSpacing {
        &self.spacing
    }
    fn radii(&self) -> &ThemeRadii {
        &self.radii
    }
    fn animation(&self) -> &ThemeAnimation {
        &self.animation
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
    fn icon_button(&self) -> &IconButtonMetrics {
        &self.icon_button
    }

    fn font_size(&self) -> f32 {
        self.label.font_size
    }
    fn heading_size(&self) -> f32 {
        self.label.heading_size
    }
    fn small_size(&self) -> f32 {
        self.label.small_size
    }
}
