//! Studio Theme — the visual identity of Lumina Builder.
//!
//! Warm stone neutrals with an amber accent. Designed for sustained focus
//! during long design sessions — dense enough for a professional tool,
//! warm enough to feel crafted rather than clinical.
//!
//! Two variants: **Studio Light** and **Studio Dark**, independently designed
//! (dark is not an inversion of light).

use lumina::Color;

use lumina_ui::theme::{
    ButtonTheme, CheckboxTheme, ControlPlacement, FocusIndicatorStyle, FocusRingTheme,
    IconButtonMetrics, InteractionStates, LabelTheme, ListTheme, PanelTheme, ScrollViewTheme,
    SelectTheme, SliderTheme, TabsTheme, TextInputTheme, Theme, ThemeAnimation, ThemeColors,
    ThemeRadii, ThemeSpacing, ThumbMaterial, ThumbVisuals, ToastTheme,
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
    pub const SURFACE_0: Color = Color::from_rgb(0.933, 0.925, 0.910); // #EEE9E8 — page bg, noticeably darker
    pub const SURFACE_1: Color = Color::from_rgb(0.988, 0.984, 0.976); // #FCFBF9 — panels, nearly white, lifted
    pub const SURFACE_2: Color = Color::from_rgb(0.925, 0.918, 0.898); // #ECE9E5 — input wells
    pub const SURFACE_3: Color = Color::from_rgb(0.878, 0.871, 0.847); // #E0DED8 — hover

    // Borders
    pub const BORDER: Color = Color::from_rgb(0.792, 0.784, 0.757); // #CAC8C1
    pub const BORDER_SUBTLE: Color = Color::from_rgb(0.878, 0.871, 0.847); // #E0DED8

    // Text — darkened for legibility at small sizes
    pub const TEXT_PRIMARY: Color = Color::from_rgb(0.110, 0.106, 0.098); // #1C1B19
    pub const TEXT_SECONDARY: Color = Color::from_rgb(0.333, 0.322, 0.302); // #55524D — 7:1 on surface-1
    pub const TEXT_TERTIARY: Color = Color::from_rgb(0.478, 0.463, 0.439); // #7A7670 — 4.6:1 on surface-1

    // Accent (amber / golden light)
    pub const ACCENT: Color = Color::from_rgb(0.761, 0.490, 0.102); // #C27D1A
    pub const ACCENT_HOVER: Color = Color::from_rgb(0.659, 0.416, 0.078); // #A86A14
    pub const ACCENT_PRESSED: Color = Color::from_rgb(0.557, 0.345, 0.059); // #8E580F
    pub const ACCENT_SUBTLE: Color = Color::from_rgb(0.992, 0.961, 0.910); // #FDF5E8
    pub const ACCENT_TEXT: Color = Color::WHITE;

    // Semantic
    pub const DANGER: Color = Color::from_rgb(0.769, 0.267, 0.176); // #C4442D
    pub const DANGER_SUBTLE: Color = Color::from_rgb(0.992, 0.941, 0.933); // #FDF0EE
    pub const SUCCESS: Color = Color::from_rgb(0.239, 0.486, 0.247); // #3D7C3F
    pub const SUCCESS_SUBTLE: Color = Color::from_rgb(0.933, 0.965, 0.933); // #EEF6EE
    pub const WARNING: Color = Color::from_rgb(0.722, 0.525, 0.043); // #B8860B
    pub const WARNING_SUBTLE: Color = Color::from_rgb(0.992, 0.961, 0.898); // #FDF5E5

    // Focus
    pub const FOCUS_RING: Color = Color::from_rgba(0.761, 0.490, 0.102, 0.5);

    // Selection
    pub const SELECTION: Color = Color::from_rgba(0.761, 0.490, 0.102, 0.2);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.04);
    pub const PRESS_OVERLAY: Color = Color::from_rgba(0.0, 0.0, 0.0, 0.08);

    // Disabled
    pub const DISABLED_BG: Color = Color::from_rgb(0.925, 0.918, 0.898); // #ECE9E5
    pub const DISABLED_TEXT: Color = Color::from_rgb(0.557, 0.541, 0.514); // #8E8A83
}

// =============================================================================
// Studio Dark Palette
// =============================================================================

/// Studio Dark color palette — warm charcoal with brighter amber accent.
#[allow(missing_docs)]
pub mod dark {
    use lumina::Color;

    // Canvas (slightly warmer/lighter than chrome)
    pub const CANVAS: Color = Color::from_rgb(0.118, 0.114, 0.106); // #1E1D1B

    // Chrome surfaces (deep warm charcoal)
    pub const SURFACE_0: Color = Color::from_rgb(0.090, 0.086, 0.075); // #171613
    pub const SURFACE_1: Color = Color::from_rgb(0.133, 0.129, 0.125); // #222120
    pub const SURFACE_2: Color = Color::from_rgb(0.173, 0.169, 0.157); // #2C2B28
    pub const SURFACE_3: Color = Color::from_rgb(0.220, 0.212, 0.184); // #38362F

    // Borders
    pub const BORDER: Color = Color::from_rgb(0.239, 0.231, 0.208); // #3D3B35
    pub const BORDER_SUBTLE: Color = Color::from_rgb(0.173, 0.169, 0.157); // #2C2B28

    // Text (not pure white — slightly warm for comfort)
    pub const TEXT_PRIMARY: Color = Color::from_rgb(0.929, 0.925, 0.918); // #EDECEA
    pub const TEXT_SECONDARY: Color = Color::from_rgb(0.612, 0.596, 0.569); // #9C9891
    pub const TEXT_TERTIARY: Color = Color::from_rgb(0.420, 0.408, 0.384); // #6B6862

    // Accent (warmer/brighter amber for dark backgrounds)
    pub const ACCENT: Color = Color::from_rgb(0.878, 0.627, 0.247); // #E0A03F
    pub const ACCENT_HOVER: Color = Color::from_rgb(0.922, 0.706, 0.353); // #EBB45A
    pub const ACCENT_PRESSED: Color = Color::from_rgb(0.780, 0.553, 0.196); // #C78D32
    pub const ACCENT_SUBTLE: Color = Color::from_rgb(0.173, 0.145, 0.090); // #2C2517
    pub const ACCENT_TEXT: Color = Color::from_rgb(0.090, 0.086, 0.075); // #171613

    // Semantic
    pub const DANGER: Color = Color::from_rgb(0.878, 0.357, 0.263); // #E05B43
    pub const DANGER_SUBTLE: Color = Color::from_rgb(0.173, 0.114, 0.102); // #2C1D1A
    pub const SUCCESS: Color = Color::from_rgb(0.361, 0.627, 0.369); // #5CA05E
    pub const SUCCESS_SUBTLE: Color = Color::from_rgb(0.102, 0.173, 0.102); // #1A2C1A
    pub const WARNING: Color = Color::from_rgb(0.831, 0.627, 0.090); // #D4A017
    pub const WARNING_SUBTLE: Color = Color::from_rgb(0.173, 0.145, 0.082); // #2C2515

    // Focus
    pub const FOCUS_RING: Color = Color::from_rgba(0.878, 0.627, 0.247, 0.5);

    // Selection
    pub const SELECTION: Color = Color::from_rgba(0.878, 0.627, 0.247, 0.2);

    // Overlays
    pub const HOVER_OVERLAY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.06);
    pub const PRESS_OVERLAY: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.10);

    // Disabled
    pub const DISABLED_BG: Color = Color::from_rgb(0.153, 0.149, 0.137); // #272623
    pub const DISABLED_TEXT: Color = Color::from_rgb(0.420, 0.408, 0.384); // #6B6862
}

// =============================================================================
// Studio Theme Implementation
// =============================================================================

/// The Studio theme — Lumina Builder's visual identity.
///
/// Warm stone neutrals with an amber accent. Available in Light and Dark variants,
/// each independently designed (dark is not an inversion of light).
///
/// # Example
///
/// ```ignore
/// use lumina_builder::theme::StudioTheme;
///
/// let light = StudioTheme::light();
/// let dark = StudioTheme::dark();
/// ```
#[derive(Debug, Clone)]
pub struct StudioTheme {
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
    icon_button: IconButtonMetrics,
}

impl StudioTheme {
    /// Creates Studio Light — warm off-white chrome, amber accent.
    pub fn light() -> Self {
        use light::*;

        Self {
            colors: ThemeColors {
                primary: ACCENT,
                secondary: TEXT_SECONDARY,
                background: SURFACE_0,
                surface: SURFACE_1,
                text: TEXT_PRIMARY,
                text_secondary: TEXT_SECONDARY,
                disabled: DISABLED_BG,
                error: DANGER,
                success: SUCCESS,
                warning: WARNING,
                border: BORDER,
                focus_ring: FOCUS_RING,
                hover_overlay: HOVER_OVERLAY,
                press_overlay: PRESS_OVERLAY,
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
                width: 2.0,
                offset: 1.0,
                color: FOCUS_RING,
                corner_radius_offset: 2.0,
                danger_color: DANGER.with_alpha(0.4),
                keyboard_only: true,
            },
            button: ButtonTheme {
                height: 32.0,
                padding_horizontal: 14.0,
                padding_vertical: 6.0,
                corner_radius: 6.0,
                border_width: 1.0,
                primary_background: Some(ACCENT),
                primary_hover: Some(ACCENT_HOVER),
                primary_pressed: Some(ACCENT_PRESSED),
                primary_text: Some(ACCENT_TEXT),
                secondary_background: Some(Color::TRANSPARENT),
                secondary_text: Some(TEXT_SECONDARY),
                ghost_hover_background: Some(SURFACE_3),
                disabled_background: Some(DISABLED_BG),
                disabled_text: Some(DISABLED_TEXT),
                font_size: 12.0,
                gradient_strength: 0.0,
            },
            text_input: TextInputTheme {
                height: 32.0,
                padding_horizontal: 10.0,
                padding_vertical: 6.0,
                corner_radius: 4.0,
                border_width: 1.0,
                background: Some(SURFACE_2),
                border_color: Some(BORDER),
                focus_border_color: Some(ACCENT),
                text_color: Some(TEXT_PRIMARY),
                placeholder_color: Some(TEXT_TERTIARY),
                selection_color: Some(SELECTION),
                cursor_color: Some(ACCENT),
                cursor_width: 1.5,
                cursor_blink_ms: 530,
                font_size: 12.0,
            },
            checkbox: CheckboxTheme {
                size: 16.0,
                corner_radius: 3.0,
                border_width: 1.5,
                label_gap: 8.0,
                unchecked_background: Some(SURFACE_2),
                unchecked_border: Some(BORDER),
                checked_background: Some(ACCENT),
                check_color: Some(ACCENT_TEXT),
                hover_background: Some(HOVER_OVERLAY),
                font_size: 12.0,
            },
            slider: SliderTheme {
                track_height: 3.0,
                track_radius: 1.5,
                track_background: Some(SURFACE_3),
                track_fill: Some(ACCENT),
                thumb: InteractionStates {
                    idle: ThumbVisuals {
                        size: 16.0,
                        color: Color::WHITE,
                        border_width: 0.5,
                        border_color: BORDER,
                        shadow_softness: 3.0,
                        shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    },
                    hover: None,
                    pressed: Some(ThumbVisuals {
                        size: 20.0,
                        color: ACCENT,
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                        shadow_softness: 4.0,
                        shadow_color: ACCENT.with_alpha(0.3),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    }),
                    disabled: Some(ThumbVisuals {
                        size: 16.0,
                        color: DISABLED_BG,
                        border_width: 0.5,
                        border_color: BORDER,
                        shadow_softness: 1.0,
                        shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.06),
                        shadow_offset: [0.0, 0.5],
                        material: ThumbMaterial::Solid,
                    }),
                    focused: None,
                },
                show_tooltip: true,
            },
            label: LabelTheme {
                font_size: 12.0,
                heading_size: 18.0,
                subheading_size: 13.0,
                small_size: 11.0,
                color: Some(TEXT_PRIMARY),
                secondary_color: Some(TEXT_SECONDARY),
                line_height: 1.5,
            },
            panel: PanelTheme {
                padding: 12.0,
                gap: 10.0,
                corner_radius: 6.0,
                border_width: 1.0,
                background: Some(SURFACE_1),
                border_color: Some(BORDER),
                shadow: 6.0,
                shadow_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.08)),
                glass_blur: 0.0,
            },
            list: ListTheme {
                item_height: 28.0, // Dense for builder UI
                item_padding: 8.0,
                gap: 0.0,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(SURFACE_3),
                selected_background: Some(ACCENT_SUBTLE),
                selected_text: Some(TEXT_PRIMARY),
                striped: false,
                stripe_color: None,
            },
            select: SelectTheme {
                menu_corner_radius: 6.0,
                menu_border_width: 1.0,
                menu_padding: 4.0,
                menu_min_width: 140.0,
                menu_shadow: 16.0,
                menu_shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.12),
                menu_background: Some(CANVAS),
                menu_border_color: Some(BORDER),
            },
            scroll_view: ScrollViewTheme {
                scrollbar_width: 6.0,
                min_thumb_height: 28.0,
                scrollbar_radius: 3.0,
                track_color: Some(Color::TRANSPARENT),
                thumb_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.2)),
                thumb_hover_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.35)),
                auto_hide: true,
                fade_duration: 0.12,
            },
            tabs: TabsTheme {
                height: 36.0,
                padding_horizontal: 14.0,
                gap: 0.0,
                indicator_height: 2.0,
                indicator_color: Some(ACCENT),
                active_text: Some(TEXT_PRIMARY),
                inactive_text: Some(TEXT_SECONDARY),
                hover_background: Some(SURFACE_3),
                border_width: 1.0,
                border_color: Some(BORDER),
                indicator_radius: 1.0,
                font_size: 12.0,
            },
            toast: ToastTheme {
                min_height: 36.0,
                padding_horizontal: 12.0,
                padding_vertical: 8.0,
                corner_radius: 6.0,
                background: Some(SURFACE_1),
                text_color: Some(TEXT_PRIMARY),
                shadow: 12.0,
                shadow_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.08)),
                font_size: 12.0,
                max_width: 320.0,
                dismiss_placement: ControlPlacement::Inline,
                dismiss_inset: 6.0,
                // Toast backgrounds: stronger tints than -subtle tokens
                // (small elements need more saturation to read clearly)
                info_background: Some(ACCENT_SUBTLE),
                success_background: Some(Color::from_rgb(0.878, 0.949, 0.878)), // #E0F2E0
                warning_background: Some(Color::from_rgb(0.996, 0.933, 0.820)), // #FEED1
                error_background: Some(Color::from_rgb(0.976, 0.839, 0.808)),   // #F9D6CE
            },
            icon_button: IconButtonMetrics {
                visual_size: 24.0,
                corner_radius: 4.0, // Rounded square, not circular
                glyph_size: 11.0,
                hover_opacity: 0.06,
            },
        }
    }

    /// Creates Studio Dark — warm charcoal chrome, brighter amber accent.
    pub fn dark() -> Self {
        use dark::*;

        Self {
            colors: ThemeColors {
                primary: ACCENT,
                secondary: TEXT_SECONDARY,
                background: SURFACE_0,
                surface: SURFACE_1,
                text: TEXT_PRIMARY,
                text_secondary: TEXT_SECONDARY,
                disabled: DISABLED_BG,
                error: DANGER,
                success: SUCCESS,
                warning: WARNING,
                border: BORDER,
                focus_ring: FOCUS_RING,
                hover_overlay: HOVER_OVERLAY,
                press_overlay: PRESS_OVERLAY,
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
                width: 2.0,
                offset: 1.0,
                color: FOCUS_RING,
                corner_radius_offset: 2.0,
                danger_color: DANGER.with_alpha(0.4),
                keyboard_only: true,
            },
            button: ButtonTheme {
                height: 32.0,
                padding_horizontal: 14.0,
                padding_vertical: 6.0,
                corner_radius: 6.0,
                border_width: 1.0,
                primary_background: Some(ACCENT),
                primary_hover: Some(ACCENT_HOVER),
                primary_pressed: Some(ACCENT_PRESSED),
                primary_text: Some(ACCENT_TEXT),
                secondary_background: Some(Color::TRANSPARENT),
                secondary_text: Some(TEXT_SECONDARY),
                ghost_hover_background: Some(SURFACE_3),
                disabled_background: Some(DISABLED_BG),
                disabled_text: Some(DISABLED_TEXT),
                font_size: 12.0,
                gradient_strength: 0.0,
            },
            text_input: TextInputTheme {
                height: 32.0,
                padding_horizontal: 10.0,
                padding_vertical: 6.0,
                corner_radius: 4.0,
                border_width: 1.0,
                background: Some(SURFACE_2),
                border_color: Some(BORDER),
                focus_border_color: Some(ACCENT),
                text_color: Some(TEXT_PRIMARY),
                placeholder_color: Some(TEXT_TERTIARY),
                selection_color: Some(SELECTION),
                cursor_color: Some(ACCENT),
                cursor_width: 1.5,
                cursor_blink_ms: 530,
                font_size: 12.0,
            },
            checkbox: CheckboxTheme {
                size: 16.0,
                corner_radius: 3.0,
                border_width: 1.5,
                label_gap: 8.0,
                unchecked_background: Some(SURFACE_2),
                unchecked_border: Some(BORDER),
                checked_background: Some(ACCENT),
                check_color: Some(ACCENT_TEXT),
                hover_background: Some(HOVER_OVERLAY),
                font_size: 12.0,
            },
            slider: SliderTheme {
                track_height: 3.0,
                track_radius: 1.5,
                track_background: Some(SURFACE_3),
                track_fill: Some(ACCENT),
                thumb: InteractionStates {
                    idle: ThumbVisuals {
                        size: 16.0,
                        color: TEXT_PRIMARY,
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                        shadow_softness: 3.0,
                        shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    },
                    hover: None,
                    pressed: Some(ThumbVisuals {
                        size: 20.0,
                        color: ACCENT,
                        border_width: 0.0,
                        border_color: Color::TRANSPARENT,
                        shadow_softness: 4.0,
                        shadow_color: ACCENT.with_alpha(0.3),
                        shadow_offset: [0.0, 1.0],
                        material: ThumbMaterial::Solid,
                    }),
                    disabled: Some(ThumbVisuals {
                        size: 16.0,
                        color: DISABLED_BG,
                        border_width: 0.5,
                        border_color: BORDER,
                        shadow_softness: 1.0,
                        shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.15),
                        shadow_offset: [0.0, 0.5],
                        material: ThumbMaterial::Solid,
                    }),
                    focused: None,
                },
                show_tooltip: true,
            },
            label: LabelTheme {
                font_size: 12.0,
                heading_size: 18.0,
                subheading_size: 13.0,
                small_size: 11.0,
                color: Some(TEXT_PRIMARY),
                secondary_color: Some(TEXT_SECONDARY),
                line_height: 1.5,
            },
            panel: PanelTheme {
                padding: 12.0,
                gap: 10.0,
                corner_radius: 6.0,
                border_width: 1.0,
                background: Some(SURFACE_1),
                border_color: Some(BORDER),
                shadow: 8.0,
                shadow_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.25)),
                glass_blur: 0.0,
            },
            list: ListTheme {
                item_height: 28.0,
                item_padding: 8.0,
                gap: 0.0,
                item_radius: 4.0,
                highlight_inset: 4.0,
                hover_background: Some(SURFACE_3),
                selected_background: Some(ACCENT_SUBTLE),
                selected_text: Some(TEXT_PRIMARY),
                striped: false,
                stripe_color: None,
            },
            select: SelectTheme {
                menu_corner_radius: 6.0,
                menu_border_width: 1.0,
                menu_padding: 4.0,
                menu_min_width: 140.0,
                menu_shadow: 16.0,
                menu_shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
                menu_background: Some(SURFACE_1),
                menu_border_color: Some(BORDER),
            },
            scroll_view: ScrollViewTheme {
                scrollbar_width: 6.0,
                min_thumb_height: 28.0,
                scrollbar_radius: 3.0,
                track_color: Some(Color::TRANSPARENT),
                thumb_color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.15)),
                thumb_hover_color: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.25)),
                auto_hide: true,
                fade_duration: 0.12,
            },
            tabs: TabsTheme {
                height: 36.0,
                padding_horizontal: 14.0,
                gap: 0.0,
                indicator_height: 2.0,
                indicator_color: Some(ACCENT),
                active_text: Some(TEXT_PRIMARY),
                inactive_text: Some(TEXT_SECONDARY),
                hover_background: Some(SURFACE_3),
                border_width: 1.0,
                border_color: Some(BORDER),
                indicator_radius: 1.0,
                font_size: 12.0,
            },
            toast: ToastTheme {
                min_height: 36.0,
                padding_horizontal: 12.0,
                padding_vertical: 8.0,
                corner_radius: 6.0,
                background: Some(SURFACE_1),
                text_color: Some(TEXT_PRIMARY),
                shadow: 12.0,
                shadow_color: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.25)),
                font_size: 12.0,
                max_width: 320.0,
                dismiss_placement: ControlPlacement::Inline,
                dismiss_inset: 6.0,
                info_background: Some(ACCENT_SUBTLE),
                success_background: Some(Color::from_rgb(0.133, 0.208, 0.133)), // #223522
                warning_background: Some(Color::from_rgb(0.208, 0.180, 0.102)), // #352E1A
                error_background: Some(Color::from_rgb(0.231, 0.133, 0.114)),   // #3B221D
            },
            icon_button: IconButtonMetrics {
                visual_size: 24.0,
                corner_radius: 4.0,
                glyph_size: 11.0,
                hover_opacity: 0.08,
            },
        }
    }

    /// Returns the canvas background color for this theme variant.
    pub fn canvas_color(&self) -> Color {
        // Light uses white canvas, dark uses warm near-black
        // Distinguishable from chrome surface by being intentionally different
        if self.colors.text.r > 0.5 {
            // Dark mode (light text = dark theme)
            dark::CANVAS
        } else {
            light::CANVAS
        }
    }

    /// Returns the chrome background color (surface-0).
    pub fn chrome_color(&self) -> Color {
        self.colors.background
    }
}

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

    fn icon_button(&self) -> &IconButtonMetrics {
        &self.icon_button
    }

    fn font_size(&self) -> f32 {
        12.0 // Compact for dense builder UI
    }

    fn heading_size(&self) -> f32 {
        18.0
    }

    fn small_size(&self) -> f32 {
        11.0
    }
}
