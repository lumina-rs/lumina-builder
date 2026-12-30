//! Phase 4 Accessibility Auditing engine (§4.1–§4.4).
//!
//! Provides:
//! - Linear-RGB Color Vision Deficiency (CVD) simulation (`Deuteranopia`,
//!   `Protanopia`, `Tritanopia`) for both WCAG contrast math and live GPU
//!   `lumina::Filter::ColorMatrix` previewing.
//! - Screen reader announcement synthesis matching Lumina's AccessKit / ARIA
//!   semantics across all widget variants, tooltips, validation rules, and
//!   explicit `AccessibilityConfig` overrides.
//! - Shared `AccessibilitySimulation` configuration for Live Preview & Canvas
//!   (Screen Reader, Reduced Motion, High Contrast, 200% Large Text, CVD).
//! - Full per-widget WCAG AA/AAA audit reports with concrete remediation steps,
//!   baseline regression comparison for CI, and zero-dependency Text, JSON,
//!   self-contained HTML5, and pure-Rust vector PDF 1.7 exporters.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use lumina::{Color, ColorMatrix, Filter, FilterChain};
use lumina_ui::theme::{
    Theme, ThemeConfig, ThemePolarity, best_ink, contrast_ratio, derive_focus_ring, retint_hue,
};

use crate::description::{
    AccessibleRole, NodeStyle, Project, ResponsiveSizeClass, Screen, ScreenPresentation,
    ValidationType, Widget, WidgetNode,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::design_lint::evaluate_project_with_screen_bounds;
use crate::design_lint::{
    LayoutGeometry, LintIssue, LintRuleId, LintSeverity, LintTarget, evaluate_node_contrast,
    evaluate_project,
};
use crate::focus_overlay::{
    FocusStopKind, analyze_screen_focus_with_direction, is_reading_order_backtrack,
};

// =============================================================================
// Color Vision Deficiency Simulation (Linear RGB)
// =============================================================================

/// Color vision simulation mode for both WCAG contrast auditing and live
/// GPU-filtered canvas/preview rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorVisionMode {
    #[default]
    Normal,
    /// M-cone deficiency (green-blind, ~1% of males).
    Deuteranopia,
    /// L-cone deficiency (red-blind, ~1% of males).
    Protanopia,
    /// S-cone deficiency (blue-yellow blind, rare).
    Tritanopia,
}

impl ColorVisionMode {
    pub const ALL: [Self; 4] = [
        Self::Normal,
        Self::Deuteranopia,
        Self::Protanopia,
        Self::Tritanopia,
    ];

    pub const DEFICIENCIES: [Self; 3] = [Self::Deuteranopia, Self::Protanopia, Self::Tritanopia];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal Vision",
            Self::Deuteranopia => "Deuteranopia (red-green)",
            Self::Protanopia => "Protanopia (red-green)",
            Self::Tritanopia => "Tritanopia (blue-yellow)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Deuteranopia => "Deutan",
            Self::Protanopia => "Protan",
            Self::Tritanopia => "Tritan",
        }
    }

    /// Advances to the next color vision profile, wrapping back to [`Self::Normal`].
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Deuteranopia,
            Self::Deuteranopia => Self::Protanopia,
            Self::Protanopia => Self::Tritanopia,
            Self::Tritanopia => Self::Normal,
        }
    }

    /// Linear-RGB 3×3 dichromacy simulation matrix (Viénot 1999 / Machado 2009).
    ///
    /// Both `lumina::Color` and `lumina::ColorMatrix` operate in linear light,
    /// so these coefficients apply directly without double gamma conversion.
    pub const fn linear_rgb_matrix(self) -> [[f32; 3]; 3] {
        match self {
            Self::Normal => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            Self::Deuteranopia => [
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ],
            Self::Protanopia => [
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ],
            Self::Tritanopia => [
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ],
        }
    }

    /// Transforms a linear-RGB [`Color`] as perceived under this vision mode.
    pub fn simulate_color(self, color: Color) -> Color {
        if self == Self::Normal {
            return color;
        }
        let m = self.linear_rgb_matrix();
        let r =
            (m[0][0] * color.linear_r() + m[0][1] * color.linear_g() + m[0][2] * color.linear_b())
                .clamp(0.0, 1.0);
        let g =
            (m[1][0] * color.linear_r() + m[1][1] * color.linear_g() + m[1][2] * color.linear_b())
                .clamp(0.0, 1.0);
        let b =
            (m[2][0] * color.linear_r() + m[2][1] * color.linear_g() + m[2][2] * color.linear_b())
                .clamp(0.0, 1.0);
        Color::linear(r, g, b, color.alpha())
    }

    /// Computes the WCAG relative-luminance contrast ratio of `(fg, bg)` after
    /// simulating this color vision deficiency (compositing translucent `fg`
    /// over `bg` before simulation, just as pixels appear on screen).
    pub fn simulated_contrast_ratio(self, fg: Color, bg: Color) -> f32 {
        let bg_opaque = Color::linear(
            bg.linear_r().clamp(0.0, 1.0),
            bg.linear_g().clamp(0.0, 1.0),
            bg.linear_b().clamp(0.0, 1.0),
            1.0,
        );
        let eff_fg = if fg.alpha() < 0.9999 {
            let a = fg.alpha().clamp(0.0, 1.0);
            Color::linear(
                (fg.linear_r() * a + bg_opaque.linear_r() * (1.0 - a)).clamp(0.0, 1.0),
                (fg.linear_g() * a + bg_opaque.linear_g() * (1.0 - a)).clamp(0.0, 1.0),
                (fg.linear_b() * a + bg_opaque.linear_b() * (1.0 - a)).clamp(0.0, 1.0),
                1.0,
            )
        } else {
            Color::linear(
                fg.linear_r().clamp(0.0, 1.0),
                fg.linear_g().clamp(0.0, 1.0),
                fg.linear_b().clamp(0.0, 1.0),
                1.0,
            )
        };
        contrast_ratio(self.simulate_color(eff_fg), self.simulate_color(bg_opaque))
    }

    /// Converts this mode into a single-pass GPU [`FilterChain`] for `Style::filter`,
    /// returning `None` for [`ColorVisionMode::Normal`].
    pub fn to_filter_chain(self) -> Option<FilterChain> {
        if self == Self::Normal {
            return None;
        }
        let m = self.linear_rgb_matrix();
        let cm = ColorMatrix {
            matrix: [
                [m[0][0], m[0][1], m[0][2], 0.0],
                [m[1][0], m[1][1], m[1][2], 0.0],
                [m[2][0], m[2][1], m[2][2], 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            offset: [0.0; 4],
        };
        Some(FilterChain::from(Filter::ColorMatrix(cm)))
    }
}

// =============================================================================
// Accessibility Simulation Modes (§4.3)
// =============================================================================

/// Preset text-scale multipliers for live OS text-scaling simulation
/// (`0.4.0` `SystemPreferences::text_scale` / `TypeScale::scaled`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextScalePreset {
    Scale85,
    #[default]
    Scale100,
    Scale125,
    Scale150,
    Scale200,
}

impl TextScalePreset {
    /// All selectable text-scale presets in ascending order.
    pub const ALL: [Self; 5] = [
        Self::Scale85,
        Self::Scale100,
        Self::Scale125,
        Self::Scale150,
        Self::Scale200,
    ];

    /// Scale multiplier passed to `TypeScale::scaled`.
    pub const fn factor(self) -> f32 {
        match self {
            Self::Scale85 => 0.85,
            Self::Scale100 => 1.0,
            Self::Scale125 => 1.25,
            Self::Scale150 => 1.5,
            Self::Scale200 => 2.0,
        }
    }

    /// Plain-language percentage label shown in the Accessibility popover and toolbar.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Scale85 => "85%",
            Self::Scale100 => "100%",
            Self::Scale125 => "125%",
            Self::Scale150 => "150%",
            Self::Scale200 => "200%",
        }
    }

    /// Returns `true` when at the default `100%` scale.
    pub const fn is_default(self) -> bool {
        matches!(self, Self::Scale100)
    }

    /// Index into [`ALL`](Self::ALL).
    pub const fn index(self) -> usize {
        match self {
            Self::Scale85 => 0,
            Self::Scale100 => 1,
            Self::Scale125 => 2,
            Self::Scale150 => 3,
            Self::Scale200 => 4,
        }
    }
}

/// Preset operating-system accent colors for live accent preview simulation
/// (`0.4.0` `SystemPreferences::accent_color` / `ThemeContext::follow_system_accent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemAccentPreset {
    #[default]
    ThemeDefault,
    Blue,
    Purple,
    Pink,
    Orange,
    Green,
    Graphite,
}

impl SystemAccentPreset {
    /// All selectable system accent preview presets in UI order.
    pub const ALL: [Self; 7] = [
        Self::ThemeDefault,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Orange,
        Self::Green,
        Self::Graphite,
    ];

    /// Plain-language label shown in selectors and tooltips.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ThemeDefault => "Theme Default",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Orange => "Orange",
            Self::Green => "Green",
            Self::Graphite => "Graphite",
        }
    }

    /// Compact label for toolbar summaries and pills.
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::ThemeDefault => "Default",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Pink => "Pink",
            Self::Orange => "Orange",
            Self::Green => "Green",
            Self::Graphite => "Graphite",
        }
    }

    /// Preview accent color (`None` keeps the theme's own designed accent).
    pub const fn color(self) -> Option<Color> {
        match self {
            Self::ThemeDefault => None,
            Self::Blue => Some(Color::hex(0x007AFF)),
            Self::Purple => Some(Color::hex(0x953D96)),
            Self::Pink => Some(Color::hex(0xE83E8C)),
            Self::Orange => Some(Color::hex(0xF7821B)),
            Self::Green => Some(Color::hex(0x28CD41)),
            Self::Graphite => Some(Color::hex(0x8E8E93)),
        }
    }

    /// Returns `true` when set to [`Self::ThemeDefault`].
    pub const fn is_default(self) -> bool {
        matches!(self, Self::ThemeDefault)
    }

    /// Index into [`ALL`](Self::ALL).
    pub const fn index(self) -> usize {
        match self {
            Self::ThemeDefault => 0,
            Self::Blue => 1,
            Self::Purple => 2,
            Self::Pink => 3,
            Self::Orange => 4,
            Self::Green => 5,
            Self::Graphite => 6,
        }
    }
}

/// Live accessibility simulation settings shared across Live Preview and Canvas.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccessibilitySimulation {
    /// Keyboard-only navigation + spoken screen reader announcement simulation.
    pub screen_reader: bool,
    /// Opt-in desktop OS text-to-speech playback while `screen_reader` is active.
    pub screen_reader_audio: bool,
    /// Disables transitions, overlay entrance/exit motion, and spinner animation.
    pub reduced_motion: bool,
    /// Applies system high contrast (`HighContrastTheme` light/dark) to the design.
    pub high_contrast: bool,
    /// Scales design typography to 200% (`WCAG 1.4.4 Resize Text`) inside the artboard.
    /// Kept synchronized with `text_scale == TextScalePreset::Scale200` for backwards compatibility.
    pub large_text: bool,
    /// Live OS text-scale simulation preset (`85%`–`200%`).
    pub text_scale: TextScalePreset,
    /// Live OS accent-color preview preset (`Theme Default`, `Blue`, `Purple`, etc.).
    pub system_accent: SystemAccentPreset,
    /// Live GPU color vision deficiency simulation filter.
    pub color_vision: ColorVisionMode,
    /// Simulates Right-to-Left (RTL) layout and text direction on the live canvas & preview.
    pub rtl_preview: bool,
    /// Optional BCP-47 locale override for live canvas & preview formatting,
    /// non-Gregorian calendars, Fluent catalogs, and automatic RTL direction.
    pub preview_locale: Option<String>,
    /// Wraps previewed translations in `PseudoCatalog` (+35% accented expansion)
    /// to expose clipping, truncation, and hardcoded strings visually.
    pub pseudolocalize: bool,
}

impl AccessibilitySimulation {
    /// Effective text-scale preset, treating legacy `large_text: true` as `200%`
    /// when `text_scale` is still at its default `100%`.
    pub const fn effective_text_scale(&self) -> TextScalePreset {
        match self.text_scale {
            TextScalePreset::Scale100 if self.large_text => TextScalePreset::Scale200,
            preset => preset,
        }
    }

    /// Sets the active text-scale preset and keeps [`large_text`](Self::large_text) in sync.
    pub fn set_text_scale(&mut self, preset: TextScalePreset) {
        self.text_scale = preset;
        self.large_text = preset == TextScalePreset::Scale200;
    }

    /// Toggles between `100%` and `200%` text scaling.
    pub fn toggle_large_text(&mut self) {
        if self.effective_text_scale() == TextScalePreset::Scale200 {
            self.set_text_scale(TextScalePreset::Scale100);
        } else {
            self.set_text_scale(TextScalePreset::Scale200);
        }
    }

    /// Returns `true` when any simulation mode is currently enabled.
    pub fn is_any_active(&self) -> bool {
        self.screen_reader
            || self.reduced_motion
            || self.high_contrast
            || !self.effective_text_scale().is_default()
            || !self.system_accent.is_default()
            || self.color_vision != ColorVisionMode::Normal
            || self.rtl_preview
            || self.preview_locale.is_some()
            || self.pseudolocalize
    }

    /// Returns `true` when any canvas-applicable visual simulation is enabled.
    pub fn is_canvas_simulation_active(&self) -> bool {
        self.high_contrast
            || !self.effective_text_scale().is_default()
            || !self.system_accent.is_default()
            || self.color_vision != ColorVisionMode::Normal
            || self.rtl_preview
            || self.preview_locale.is_some()
            || self.pseudolocalize
    }

    /// Effective text scale factor (`0.85`, `1.0`, `1.25`, `1.5`, or `2.0`).
    pub const fn font_scale(&self) -> f32 {
        self.effective_text_scale().factor()
    }

    /// Short human-readable summary of active simulation modes for status badges.
    pub fn active_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.screen_reader {
            parts.push("Screen Reader".into());
        }
        if self.reduced_motion {
            parts.push("Reduced Motion".into());
        }
        if self.high_contrast {
            parts.push("High Contrast".into());
        }
        let scale = self.effective_text_scale();
        if !scale.is_default() {
            parts.push(format!("{} Text", scale.label()));
        }
        if !self.system_accent.is_default() {
            parts.push(format!("{} Accent", self.system_accent.short_label()));
        }
        if self.color_vision != ColorVisionMode::Normal {
            parts.push(self.color_vision.short_label().into());
        }
        if self.rtl_preview {
            parts.push("RTL".into());
        }
        if let Some(ref loc) = self.preview_locale {
            let short = loc.split("-u-").next().unwrap_or(loc);
            parts.push(short.to_string());
        }
        if self.pseudolocalize {
            parts.push("Pseudo".into());
        }
        parts.join(" \u{00B7} ")
    }
}

/// Applies a simulated OS accent color to a [`ThemeConfig`] snapshot, matching
/// `lumina-ui`'s accent cascade while preserving the theme's polarity and
/// surface language.
fn apply_preview_accent_to_config(cfg: &mut ThemeConfig, base: &dyn Theme, accent: Color) {
    let is_dark = ThemePolarity::from_background(base.colors().background) == ThemePolarity::Dark;
    let on_accent = best_ink(accent);
    let hover = if is_dark {
        accent.lighten(0.08)
    } else {
        accent.darken(0.08)
    };
    let pressed = if is_dark {
        accent.darken(0.08)
    } else {
        accent.darken(0.15)
    };

    cfg.colors.primary = accent;
    cfg.colors.selection = accent.with_alpha(base.colors().selection.alpha());
    cfg.colors.focus_ring = derive_focus_ring(accent, cfg.colors.surface);
    cfg.focus_ring.color = accent.with_alpha(base.focus_ring().color.alpha());

    if cfg.button.primary_surface.is_some() && cfg.button.primary_background.is_none() {
        if let Some(ref mut surf) = cfg.button.primary_surface {
            for (c, _) in &mut surf.fill {
                *c = retint_hue(*c, accent);
            }
            if let Some(ref mut hf) = surf.hover_fill {
                for (c, _) in hf {
                    *c = retint_hue(*c, hover);
                }
            }
            if let Some(ref mut pf) = surf.pressed_fill {
                for (c, _) in pf {
                    *c = retint_hue(*c, pressed);
                }
            }
        }
    } else {
        cfg.button.primary_background = Some(accent);
        cfg.button.primary_hover = Some(hover);
        cfg.button.primary_pressed = Some(pressed);
        cfg.button.primary_text = Some(on_accent);
    }
    cfg.button.secondary_text = Some(accent);

    cfg.text_input.focus_border_color = Some(accent);
    cfg.text_input.cursor_color = Some(accent);
    cfg.text_input.selection_color = Some(cfg.colors.selection);

    cfg.checkbox.checked_background = Some(accent);
    cfg.checkbox.check_color = Some(on_accent);
    cfg.slider.track_fill = Some(accent);

    cfg.list.selected_background = Some(accent);
    cfg.list.selected_text = Some(on_accent);
    cfg.tabs.indicator_color = Some(accent);
    cfg.tabs.active_text = Some(accent);
    cfg.menu.hover_background = Some(accent);
    cfg.menu.selected_background = Some(accent);
    cfg.menu.selected_text = Some(on_accent);
    cfg.menu.selected_shortcut_color = Some(on_accent.with_alpha(0.75));
    cfg.menu.selected_chevron_color = Some(on_accent);

    cfg.toggle.on_color = Some(accent);
    cfg.toggle.on_hover_color = Some(hover);
    cfg.toggle.on_knob_color = Some(on_accent);
    cfg.radio.checked_border = Some(accent);
    cfg.radio.dot_color = Some(accent);
    cfg.progress.fill_color = Some(accent);
    cfg.progress.spinner_color = Some(accent);

    cfg.split_view.divider_hover_color = Some(accent.with_alpha(0.30));
    cfg.split_view.divider_drag_color = Some(accent);
    cfg.table.resize_handle_color = Some(accent.with_alpha(0.40));
}

/// Resolves the rendered app theme for `project` with active accessibility
/// simulation modes (`high_contrast`, `system_accent`, and `text_scale`) applied.
/// Color-vision deficiency simulation is applied at the compositor level via
/// whole-artboard GPU [`Filter::ColorMatrix`] (`ColorVisionMode::to_filter_chain`).
pub fn resolve_simulated_theme(
    project: &Project,
    dark: bool,
    sim: &AccessibilitySimulation,
) -> Rc<dyn Theme> {
    let preview_accent = if sim.high_contrast {
        None
    } else {
        sim.system_accent.color()
    };

    let (base, accent_applied): (Rc<dyn Theme>, bool) = if sim.high_contrast {
        (
            crate::canvas::resolve_project_high_contrast_theme(project, dark),
            true,
        )
    } else if let Some(accent) = preview_accent {
        match crate::canvas::resolve_project_theme_with_accent(project, dark, accent) {
            Some(tinted) => (tinted, true),
            None => (
                crate::canvas::resolve_project_theme_for_pole(project, dark),
                false,
            ),
        }
    } else {
        (
            crate::canvas::resolve_project_theme_for_pole(project, dark),
            true,
        )
    };

    let k = sim.font_scale();
    let needs_scale = (k - 1.0).abs() > f32::EPSILON;
    let needs_accent_fallback = preview_accent.is_some() && !accent_applied;

    if !needs_scale && !needs_accent_fallback {
        return base;
    }

    let mut cfg = ThemeConfig::from_theme(base.as_ref());
    if let Some(accent) = preview_accent.filter(|_| needs_accent_fallback) {
        apply_preview_accent_to_config(&mut cfg, base.as_ref(), accent);
    }
    if needs_scale {
        cfg.type_scale.ramp = cfg.type_scale.ramp.scaled(k);
        if k > 1.0 {
            // Keep control rows comfortably legible while preserving layout stress so
            // designers immediately spot fixed-height clipping at larger text scales.
            let row_mul = 1.0 + (k - 1.0) * 0.45;
            cfg.list.item_height *= row_mul;
            cfg.menu.item_height *= row_mul;
        }
    }
    Rc::new(cfg.into_theme())
}

// =============================================================================
// Screen Reader Announcement Synthesis (§4.1 & §4.3)
// =============================================================================

/// Synthesized screen reader announcement for one widget node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenReaderAnnouncement {
    /// Complete phrase as spoken by VoiceOver / NVDA / Orca.
    pub spoken: String,
    /// Semantic role announced by assistive technology.
    pub role: String,
    /// Resolved accessible name, if any.
    pub label: Option<String>,
    /// Active states (e.g. `"checked"`, `"disabled"`, `"required"`, `"50%"`).
    pub states: Vec<String>,
    /// Extended description (from `accessibility.description` or `tooltip.text`).
    pub description: Option<String>,
    /// Keyboard shortcut hint, if bound.
    pub shortcut: Option<String>,
    /// Whether this widget requires an accessible label but has none.
    pub missing_label: bool,
    /// Whether this clickable non-semantic widget lacks an interactive role.
    pub missing_role: bool,
    /// Whether this widget is explicitly hidden from the accessibility tree.
    pub hidden_from_a11y: bool,
}

/// Returns `true` when `node` binds a pointer-triggered event (`on_click`, etc.).
pub fn node_has_pointer_event(node: &WidgetNode) -> bool {
    node.events.keys().any(|ev| {
        matches!(
            ev.as_str(),
            "on_click" | "on_press" | "on_double_click" | "on_pointer_down" | "on_tap"
        )
    })
}

/// Returns `true` when `widget` is naturally focusable by keyboard in `lumina-ui`.
pub fn widget_is_natively_focusable(widget: &Widget) -> bool {
    widget.natural_focus_kind().is_some()
}

/// Returns `true` when `node` is reachable via keyboard Tab traversal (either
/// natively focusable or explicitly opted in via `accessibility.focusable` or
/// an interactive `accessibility.role`).
pub fn node_is_keyboard_focusable(node: &WidgetNode, widget: &Widget) -> bool {
    widget_is_natively_focusable(widget)
        || node.accessibility.focusable
        || node
            .accessibility
            .role
            .is_some_and(AccessibleRole::is_interactive)
}

/// Finds a likely preceding `Label` sibling in `parent_children` for an input
/// control at `child_idx` (e.g. a stacked form label above a `TextInput`).
pub fn infer_adjacent_label(parent_children: &[WidgetNode], child_idx: usize) -> Option<String> {
    if child_idx == 0 {
        return None;
    }
    let prev = &parent_children[child_idx - 1];
    match &prev.widget {
        Widget::Label { text } | Widget::RichLabel { text } => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        _ => None,
    }
}

/// Synthesizes the screen reader announcement for `node` matching Lumina's
/// AccessKit / ARIA mapping.
pub fn synthesize_announcement(
    node: &WidgetNode,
    widget: &Widget,
    style: &NodeStyle,
    shortcut_hint: Option<&str>,
    focus_pos: Option<(usize, usize)>,
    adjacent_label: Option<&str>,
) -> ScreenReaderAnnouncement {
    if node.accessibility.hidden {
        return ScreenReaderAnnouncement {
            spoken: "Hidden from screen readers (decorative)".to_string(),
            role: "decorative".to_string(),
            label: None,
            states: vec!["hidden".to_string()],
            description: None,
            shortcut: None,
            missing_label: false,
            missing_role: false,
            hidden_from_a11y: true,
        };
    }

    let explicit_label = node.accessibility.effective_label().map(str::to_string);
    let explicit_role = node.accessibility.role;
    let tooltip_desc = node
        .tooltip
        .as_ref()
        .filter(|t| t.is_active())
        .map(|t| t.text.trim().to_string());
    let description = node
        .accessibility
        .effective_description()
        .map(str::to_string)
        .or(tooltip_desc);

    let mut states: Vec<String> = Vec::new();
    let disabled = matches!(style.disabled, Some(true));
    let required = node
        .validation
        .iter()
        .any(|r| matches!(r.rule, ValidationType::Required));

    let default_role = widget.default_a11y_role(style.text_tier);
    let needs_label = widget.requires_a11y_label()
        || (matches!(widget, Widget::Custom { .. }) && node_has_pointer_event(node));
    let inferred_label = match widget {
        Widget::Button { text, .. } => non_empty(text),
        Widget::IconButton { label, .. } => non_empty(label),
        Widget::Checkbox { label, checked } => {
            states.push(if *checked { "checked" } else { "unchecked" }.to_string());
            non_empty(label)
        }
        Widget::Toggle { label, on } => {
            states.push(if *on { "on" } else { "off" }.to_string());
            non_empty(label)
        }
        Widget::RadioGroup { options, selected } => {
            if let Some(opt) = options.get(*selected) {
                states.push(format!("{opt} selected"));
            }
            if !options.is_empty() {
                states.push(format!("{} options", options.len()));
            }
            adjacent_label.map(str::to_string)
        }
        Widget::SegmentedControl {
            options,
            selected,
            label,
            ..
        } => {
            if let Some(opt) = options.get(*selected) {
                states.push(format!("{opt} selected"));
            }
            if !options.is_empty() {
                states.push(format!("{} options", options.len()));
            }
            label
                .as_deref()
                .and_then(non_empty)
                .or_else(|| adjacent_label.map(str::to_string))
        }
        Widget::Slider {
            min, max, value, ..
        } => {
            let pct = if (max - min).abs() > f32::EPSILON {
                (((value - min) / (max - min)).clamp(0.0, 1.0) * 100.0).round() as i32
            } else {
                0
            };
            states.push(format!("{pct}% ({value:.0} of {min:.0}..{max:.0})"));
            adjacent_label.map(str::to_string)
        }
        Widget::TextInput {
            placeholder,
            value,
            password,
            ..
        } => {
            if *password {
                states.push("password".to_string());
            } else if !value.trim().is_empty() {
                states.push(format!("value \"{}\"", value.trim()));
            }
            adjacent_label
                .map(str::to_string)
                .or_else(|| non_empty(placeholder))
        }
        Widget::TextArea {
            placeholder, value, ..
        } => {
            if !value.trim().is_empty() {
                states.push("has text".to_string());
            }
            adjacent_label
                .map(str::to_string)
                .or_else(|| non_empty(placeholder))
        }
        Widget::NumberInput { value, .. } => {
            states.push(format!("value {value}"));
            adjacent_label.map(str::to_string)
        }
        Widget::Select {
            options,
            selected,
            placeholder,
        } => {
            if let Some(sel) = selected.and_then(|i| options.get(i)) {
                states.push(format!("selected \"{sel}\""));
            }
            states.push("has popup".to_string());
            adjacent_label
                .map(str::to_string)
                .or_else(|| non_empty(placeholder))
        }
        Widget::Combobox {
            options,
            selected,
            placeholder,
            multiple,
            selected_indices,
            ..
        } => {
            if *multiple {
                let labels: Vec<&str> = selected_indices
                    .iter()
                    .filter_map(|&i| options.get(i).map(String::as_str))
                    .collect();
                if !labels.is_empty() {
                    states.push(format!("selected \"{}\"", labels.join(", ")));
                }
                states.push("multi-select".to_string());
            } else if let Some(sel) = selected.and_then(|i| options.get(i)) {
                states.push(format!("selected \"{sel}\""));
            }
            states.push("has popup".to_string());
            adjacent_label
                .map(str::to_string)
                .or_else(|| non_empty(placeholder))
        }
        Widget::ColorPicker => adjacent_label.map(str::to_string),
        Widget::DatePicker {
            value, placeholder, ..
        } => {
            if let Some(v) = value.as_deref().and_then(non_empty) {
                states.push(format!("date \"{v}\""));
            }
            states.push("has popup".to_string());
            adjacent_label
                .map(str::to_string)
                .or_else(|| non_empty(placeholder))
        }
        Widget::Calendar {
            value,
            range_mode,
            range_end,
            ..
        } => {
            if *range_mode {
                if let (Some(s), Some(e)) = (
                    value.as_deref().and_then(non_empty),
                    range_end.as_deref().and_then(non_empty),
                ) {
                    states.push(format!("range \"{s}\" to \"{e}\""));
                } else if let Some(s) = value.as_deref().and_then(non_empty) {
                    states.push(format!("range start \"{s}\""));
                }
            } else if let Some(v) = value.as_deref().and_then(non_empty) {
                states.push(format!("selected \"{v}\""));
            }
            adjacent_label.map(str::to_string)
        }
        Widget::Label { text } | Widget::RichLabel { text } => non_empty(text),
        Widget::Image { alt, .. } => non_empty(alt),
        Widget::Icon { name, .. } => non_empty(name),
        Widget::Tabs { labels, active } => {
            if let Some(cur) = labels.get(*active) {
                states.push(format!("\"{cur}\" selected"));
            }
            if !labels.is_empty() {
                states.push(format!("{} tabs", labels.len()));
            }
            None
        }
        Widget::ProgressBar {
            value,
            label,
            indeterminate,
        } => {
            if *indeterminate {
                states.push("busy".to_string());
            } else {
                let pct = (value.clamp(0.0, 1.0) * 100.0).round() as i32;
                states.push(format!("{pct}%"));
            }
            label
                .as_deref()
                .and_then(non_empty)
                .or_else(|| adjacent_label.map(str::to_string))
        }
        Widget::Badge { text, .. } => non_empty(text),
        Widget::Chip { text, selected } => {
            if *selected {
                states.push("selected".to_string());
            }
            non_empty(text)
        }
        Widget::Table {
            columns, row_count, ..
        } => {
            states.push(format!("{} columns, {row_count} rows", columns.len()));
            node.name.as_deref().and_then(non_empty)
        }
        Widget::TreeView { items, .. } => {
            states.push(format!("{} items", items.len()));
            node.name.as_deref().and_then(non_empty)
        }
        Widget::ListView { items } => {
            states.push(format!("{} items", items.len()));
            node.name.as_deref().and_then(non_empty)
        }
        Widget::Breadcrumb { segments, .. } => {
            if !segments.is_empty() {
                states.push(segments.join(" / "));
            }
            Some("Breadcrumb".to_string())
        }
        Widget::MenuBar { labels } => {
            states.push(format!("{} menus", labels.len()));
            None
        }
        Widget::Menu { items, .. } => {
            states.push(format!("{} items", items.len()));
            None
        }
        Widget::Spinner { label, .. } => {
            states.push("busy".to_string());
            label
                .as_deref()
                .and_then(non_empty)
                .or_else(|| Some("Loading".to_string()))
        }
        Widget::Alert {
            title,
            message,
            variant,
        } => {
            states.push(variant.label().to_lowercase());
            title
                .as_deref()
                .and_then(non_empty)
                .or_else(|| non_empty(message))
        }
        Widget::EmptyState { title, .. } | Widget::ErrorState { title, .. } => non_empty(title),
        Widget::Skeleton { .. } => {
            states.push("loading".to_string());
            None
        }
        Widget::Toolbar
        | Widget::StatusBar
        | Widget::ScrollView
        | Widget::Panel { .. }
        | Widget::VStack { .. }
        | Widget::HStack { .. }
        | Widget::ZStack
        | Widget::SplitView { .. } => node.name.as_deref().and_then(non_empty),
        Widget::Divider { .. }
        | Widget::Spacer { .. }
        | Widget::RouteOutlet
        | Widget::ComponentSlot => None,
        Widget::Custom { type_name, .. } => non_empty(type_name),
        Widget::ComponentInstance { .. } => node.name.as_deref().and_then(non_empty),
    };

    if required {
        states.push("required".to_string());
    }
    if disabled {
        states.push("disabled".to_string());
    }
    if node.repeater.is_some() {
        states.push("repeating list".to_string());
    }

    let role = explicit_role
        .map(AccessibleRole::spoken_name)
        .unwrap_or(default_role)
        .to_string();

    let label = explicit_label.or(inferred_label);
    let clickable_non_semantic =
        !widget_is_natively_focusable(widget) && node_has_pointer_event(node);
    let missing_role = clickable_non_semantic && explicit_role.is_none();
    let missing_label = (needs_label || clickable_non_semantic) && label.is_none();

    let mut segments: Vec<String> = Vec::new();
    match &label {
        Some(lbl) => segments.push(format!("{lbl}, {role}")),
        None if missing_label => segments.push(format!("Unlabeled {role}")),
        None => segments.push(role.clone()),
    }
    if !states.is_empty() {
        segments.push(states.join(", "));
    }
    if let Some(desc) = &description {
        segments.push(desc.clone());
    }
    if let Some(sc) = shortcut_hint.filter(|s| !s.trim().is_empty()) {
        segments.push(format!("shortcut {}", sc.trim()));
    }
    if let Some((idx, total)) = focus_pos {
        segments.push(format!("{idx} of {total}"));
    }

    ScreenReaderAnnouncement {
        spoken: segments.join(" \u{00B7} "),
        role,
        label,
        states,
        description,
        shortcut: shortcut_hint.map(|s| s.trim().to_string()),
        missing_label,
        missing_role,
        hidden_from_a11y: false,
    }
}

fn non_empty(s: &str) -> Option<String> {
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

// =============================================================================
// Desktop Optional TTS Playback (for Screen Reader Simulation §4.3)
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
mod tts {
    use std::cell::RefCell;
    use std::process::{Child, Command, Stdio};

    thread_local! {
        static ACTIVE_SPEECH: RefCell<Option<Child>> = const { RefCell::new(None) };
    }

    /// Cancels any active speech utterance process.
    pub fn stop() {
        ACTIVE_SPEECH.with(|cell| {
            if let Some(mut child) = cell.borrow_mut().take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        });
    }

    /// Speaks `text` asynchronously using the platform's built-in speech engine
    /// (`say` on macOS, `spd-say` on Linux, PowerShell SAPI on Windows). Fails
    /// silently when no speech binary is available so headless/CI environments
    /// never error.
    pub fn speak(text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        stop();

        #[cfg(target_os = "macos")]
        let child = Command::new("say")
            .arg(trimmed)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();

        #[cfg(target_os = "linux")]
        let child = Command::new("spd-say")
            .arg(trimmed)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();

        #[cfg(target_os = "windows")]
        let child = {
            let escaped = trimmed.replace('\'', "''");
            let script = format!(
                "Add-Type -AssemblyName System.Speech; \
                 (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('{escaped}')"
            );
            Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        };

        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        let child: Option<Child> = None;

        if let Some(c) = child {
            ACTIVE_SPEECH.with(|cell| {
                *cell.borrow_mut() = Some(c);
            });
        }
    }
}

/// Speaks a screen reader announcement aloud on desktop when audio mode is on.
pub fn speak_announcement(text: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    tts::speak(text);
    #[cfg(target_arch = "wasm32")]
    let _ = text;
}

/// Stops any active screen reader audio playback.
pub fn stop_speech() {
    #[cfg(not(target_arch = "wasm32"))]
    tts::stop();
}

// =============================================================================
// Audit Report Data Model (§4.4)
// =============================================================================

/// Target WCAG conformance level for accessibility auditing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum WcagLevel {
    #[default]
    Aa,
    Aaa,
}

impl WcagLevel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Aa => "WCAG AA",
            Self::Aaa => "WCAG AAA",
        }
    }
}

/// Pass / Warning / Fail status of a widget or report item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditStatus {
    Fail,
    Warning,
    Pass,
}

impl AuditStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fail => "Fail",
            Self::Warning => "Warning",
            Self::Pass => "Pass",
        }
    }
}

/// Threshold at which CI headless audits exit non-zero.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditFailThreshold {
    #[default]
    Fail,
    Warning,
}

/// Options controlling report evaluation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuditReportOptions {
    pub level: WcagLevel,
    pub check_color_blindness: bool,
}

impl Default for AuditReportOptions {
    fn default() -> Self {
        Self {
            level: WcagLevel::Aa,
            check_color_blindness: true,
        }
    }
}

/// Contrast measurements across normal vision and all 3 CVD simulation modes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastAuditSummary {
    pub normal_ratio: f32,
    pub is_large_text: bool,
    pub passes_aa: bool,
    pub passes_aaa: bool,
    pub deuteranopia_ratio: f32,
    pub protanopia_ratio: f32,
    pub tritanopia_ratio: f32,
}

/// One accessibility finding attached to a widget, screen, theme, or event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditFinding {
    pub id: String,
    pub rule: String,
    pub wcag_criterion: String,
    pub status: AuditStatus,
    pub summary: String,
    pub detail: String,
    pub remediation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// Per-widget accessibility audit row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetAuditEntry {
    pub screen_idx: usize,
    pub screen_name: String,
    pub node_id: String,
    pub node_name: String,
    pub widget_type: String,
    pub status: AuditStatus,
    pub focus_order: Option<usize>,
    pub focus_kind: Option<String>,
    pub keyboard_reachable: bool,
    pub semantic_role: String,
    pub accessible_label: Option<String>,
    pub announcement: String,
    pub contrast: Option<ContrastAuditSummary>,
    pub findings: Vec<AuditFinding>,
}

/// Per-screen accessibility overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenAuditSummary {
    pub screen_idx: usize,
    pub screen_name: String,
    pub presentation: String,
    pub viewport: String,
    pub widget_count: usize,
    pub focus_stop_count: usize,
    pub disabled_skip_count: usize,
    pub backtrack_count: usize,
    pub trap_hint: Option<String>,
    pub fail_count: usize,
    pub warning_count: usize,
    pub pass_count: usize,
}

/// Complete accessibility audit report for a [`Project`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccessibilityAuditReport {
    pub project_name: String,
    pub theme_name: String,
    pub wcag_level: WcagLevel,
    pub score_percent: u8,
    pub total_widgets: usize,
    pub pass_widgets: usize,
    pub warning_widgets: usize,
    pub fail_widgets: usize,
    pub total_failures: usize,
    pub total_warnings: usize,
    pub focusable_widgets: usize,
    pub mouse_only_widgets: usize,
    pub screens: Vec<ScreenAuditSummary>,
    pub widgets: Vec<WidgetAuditEntry>,
    pub global_findings: Vec<AuditFinding>,
}

#[cfg(not(target_arch = "wasm32"))]
impl AccessibilityAuditReport {
    /// Returns `true` when the report fails the requested CI threshold.
    pub fn fails_threshold(&self, threshold: AuditFailThreshold) -> bool {
        match threshold {
            AuditFailThreshold::Fail => self.total_failures > 0,
            AuditFailThreshold::Warning => self.total_failures > 0 || self.total_warnings > 0,
        }
    }

    /// Collects all unique finding IDs paired with their severity for regression diffing.
    pub fn finding_fingerprints(&self) -> BTreeMap<String, AuditStatus> {
        let mut map = BTreeMap::new();
        for w in &self.widgets {
            for f in &w.findings {
                map.insert(f.id.clone(), f.status);
            }
        }
        for f in &self.global_findings {
            map.insert(f.id.clone(), f.status);
        }
        map
    }
}

/// Regression diff between a current audit report and a checked-in baseline JSON.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineComparison {
    pub new_failures: Vec<String>,
    pub new_warnings: Vec<String>,
    pub resolved_count: usize,
    pub score_delta: i16,
}

#[cfg(not(target_arch = "wasm32"))]
impl BaselineComparison {
    pub fn has_regressions(&self, threshold: AuditFailThreshold) -> bool {
        match threshold {
            AuditFailThreshold::Fail => !self.new_failures.is_empty(),
            AuditFailThreshold::Warning => {
                !self.new_failures.is_empty() || !self.new_warnings.is_empty()
            }
        }
    }
}

/// Compares `current` against a saved `baseline` report to detect newly
/// introduced accessibility regressions in CI.
#[cfg(not(target_arch = "wasm32"))]
pub fn compare_with_baseline(
    current: &AccessibilityAuditReport,
    baseline: &AccessibilityAuditReport,
) -> BaselineComparison {
    let cur_fp = current.finding_fingerprints();
    let base_fp = baseline.finding_fingerprints();

    let mut new_failures = Vec::new();
    let mut new_warnings = Vec::new();

    for (id, status) in &cur_fp {
        let prev = base_fp.get(id).copied();
        let regressed = match prev {
            None => true,
            Some(prev_s) => *status < prev_s, // Fail < Warning < Pass
        };
        if regressed {
            match status {
                AuditStatus::Fail => new_failures.push(id.clone()),
                AuditStatus::Warning => new_warnings.push(id.clone()),
                AuditStatus::Pass => {}
            }
        }
    }

    let resolved_count = base_fp
        .keys()
        .filter(|id| !cur_fp.contains_key(*id))
        .count();

    BaselineComparison {
        new_failures,
        new_warnings,
        resolved_count,
        score_delta: current.score_percent as i16 - baseline.score_percent as i16,
    }
}

// =============================================================================
// Audit Report Generator
// =============================================================================

/// Maps a [`LintRuleId`] to its WCAG 2.2 criterion and actionable remediation text.
pub fn rule_wcag_and_remediation(rule: LintRuleId, detail: &str) -> (&'static str, String) {
    match rule {
        LintRuleId::TextContrast | LintRuleId::ThemeContrast | LintRuleId::TooltipContrast | LintRuleId::ValidationErrorContrast => (
            "1.4.3 Contrast (Minimum)",
            "Increase foreground/background luminance contrast to at least 4.5:1 (3.0:1 for large text >= 18pt or 14pt bold), or use the theme default ink.".to_string(),
        ),
        LintRuleId::TextContrastAaa => (
            "1.4.6 Contrast (Enhanced)",
            "Raise foreground/background contrast to at least 7.0:1 for body text (4.5:1 for large text) to meet WCAG AAA.".to_string(),
        ),
        LintRuleId::ColorBlindContrast => (
            "1.4.1 Use of Color / 1.4.3 Contrast",
            format!("Adjust luminance separation (not just hue) so foreground and background keep >= 4.5:1 contrast under deuteranopia, protanopia, and tritanopia. {detail}"),
        ),
        LintRuleId::TouchTargetTooSmall => (
            "2.5.5 Target Size (Enhanced) / 2.5.8 Target Size (Minimum)",
            "Increase widget width and height (or padding or minimum size) to at least 44x44pt on touch artboards (24x24px minimum on desktop).".to_string(),
        ),
        LintRuleId::MissingAccessibleLabel => (
            "1.1.1 Non-text Content / 4.1.2 Name, Role, Value",
            "Set an accessible label in the Inspector's Accessibility section (or populate alt text / visible label, or mark decorative images as Hidden from Screen Readers).".to_string(),
        ),
        LintRuleId::MissingAccessibleRole => (
            "4.1.2 Name, Role, Value",
            "Assign an interactive semantic role (e.g. Button or Link) in the Inspector's Accessibility section, or replace the clickable container with a Button widget.".to_string(),
        ),
        LintRuleId::MouseOnlyInteraction => (
            "2.1.1 Keyboard",
            "Enable Keyboard Focusable in the Inspector's Accessibility section (with an interactive role) or replace the clickable container with a focusable Button/IconButton.".to_string(),
        ),
        LintRuleId::FocusOrderBacktrack => (
            "2.4.3 Focus Order",
            "Reorder sibling nodes in the Layers panel so Tab traversal flows top-to-bottom along the active reading direction matching visual reading order.".to_string(),
        ),
        LintRuleId::IconButtonMissingTooltip => (
            "1.3.1 Info and Relationships / 3.3.2 Labels or Instructions",
            "Add a descriptive Tooltip in the Inspector so sighted pointer users and screen readers receive the button's purpose.".to_string(),
        ),
        LintRuleId::UnvalidatedRequiredInput => (
            "3.3.2 Labels or Instructions / 3.3.1 Error Identification",
            "Add a Required validation rule in the Inspector's Validation section so assistive tech announces required state and validation errors.".to_string(),
        ),
        LintRuleId::OverlayNoDismissPath => (
            "2.1.2 No Keyboard Trap",
            "Enable Backdrop Dismiss on the overlay screen or add a visible Dismiss Overlay button so keyboard users can always escape via Esc or activation.".to_string(),
        ),
        LintRuleId::TextClipped | LintRuleId::ValidationErrorClipped => (
            "1.4.4 Resize Text / 1.4.10 Reflow",
            "Remove restrictive fixed width/height constraints or increase padding so text remains legible without clipping at larger font sizes.".to_string(),
        ),
        LintRuleId::OverlappingWidgets => (
            "1.4.10 Reflow",
            "Use VStack/HStack spacing and auto sizing instead of overlapping bounds so elements never obscure one another.".to_string(),
        ),
        LintRuleId::BodyFontSizeRange => (
            "1.4.4 Resize Text",
            "Use body text >= 12px (ideally 14-16px via a Theme text tier) so body copy remains readable without zoom.".to_string(),
        ),
        LintRuleId::LineLengthTooLong => (
            "1.4.8 Visual Presentation",
            "Constrain long text paragraphs to ~60-80 characters (maximum width around 540-680 px) for comfortable reading.".to_string(),
        ),
        LintRuleId::CrampedTextPadding => (
            "1.4.12 Text Spacing",
            "Add inner padding (>= 8px) around text inside bordered or filled containers.".to_string(),
        ),
        LintRuleId::DuplicateShortcut | LintRuleId::PlatformShortcutConflict => (
            "2.1.4 Character Key Shortcuts",
            "Assign a unique, non-conflicting modifier+key shortcut in Project Settings.".to_string(),
        ),
        _ => (
            "Best Practice",
            "Review this design lint finding in the Design Lint panel and apply the suggested fix.".to_string(),
        ),
    }
}

/// Returns `true` if a [`LintRuleId`] belongs to the accessibility audit report.
pub fn is_accessibility_audit_rule(rule: LintRuleId) -> bool {
    matches!(
        rule,
        LintRuleId::TextContrast
            | LintRuleId::TextContrastAaa
            | LintRuleId::ColorBlindContrast
            | LintRuleId::TooltipContrast
            | LintRuleId::ValidationErrorContrast
            | LintRuleId::ThemeContrast
            | LintRuleId::TouchTargetTooSmall
            | LintRuleId::MissingAccessibleLabel
            | LintRuleId::MissingAccessibleRole
            | LintRuleId::MouseOnlyInteraction
            | LintRuleId::FocusOrderBacktrack
            | LintRuleId::IconButtonMissingTooltip
            | LintRuleId::UnvalidatedRequiredInput
            | LintRuleId::OverlayNoDismissPath
            | LintRuleId::TextClipped
            | LintRuleId::ValidationErrorClipped
            | LintRuleId::BodyFontSizeRange
            | LintRuleId::DuplicateShortcut
            | LintRuleId::PlatformShortcutConflict
    )
}

fn lint_issue_to_finding(issue: &LintIssue, level: WcagLevel) -> AuditFinding {
    let (wcag, remediation) = rule_wcag_and_remediation(issue.rule, &issue.detail);
    let status = match issue.severity {
        LintSeverity::Error => AuditStatus::Fail,
        LintSeverity::Warning => match issue.rule {
            LintRuleId::MissingAccessibleLabel
            | LintRuleId::MissingAccessibleRole
            | LintRuleId::MouseOnlyInteraction
            | LintRuleId::OverlayNoDismissPath
            | LintRuleId::TextContrast => AuditStatus::Fail,
            _ => AuditStatus::Warning,
        },
        LintSeverity::Info => {
            if level == WcagLevel::Aaa && issue.rule == LintRuleId::TextContrastAaa {
                AuditStatus::Fail
            } else {
                AuditStatus::Warning
            }
        }
    };
    AuditFinding {
        id: issue.id.clone(),
        rule: issue.rule.as_str().to_string(),
        wcag_criterion: wcag.to_string(),
        status,
        summary: issue.summary.clone(),
        detail: issue.detail.clone(),
        remediation,
        location: Some(issue.target.display_location()),
    }
}

/// Evaluates `project` headlessly across all screens by computing layout bounds
/// with `ViewTree::compute_layout` (no window or GPU required — for CI audits §4.4).
#[cfg(not(target_arch = "wasm32"))]
pub fn generate_audit_report_headless(
    project: &Project,
    options: AuditReportOptions,
) -> AccessibilityAuditReport {
    let mut bounds_by_screen = std::collections::HashMap::with_capacity(project.screens.len());
    for screen_idx in 0..project.screens.len() {
        let b = crate::canvas::measure_screen_bounds_headless(project, screen_idx);
        bounds_by_screen.insert(screen_idx, b);
    }
    let lint_report = evaluate_project_with_screen_bounds(project, &bounds_by_screen);
    build_audit_report_from_lint(
        project,
        &lint_report,
        |idx| bounds_by_screen.get(&idx),
        |_| false,
        options,
    )
}

/// Evaluates `project` and produces a comprehensive per-widget
/// [`AccessibilityAuditReport`].
pub fn generate_audit_report(
    project: &Project,
    geometry: Option<LayoutGeometry<'_>>,
    options: AuditReportOptions,
) -> AccessibilityAuditReport {
    let lint_report = evaluate_project(
        project,
        geometry.as_ref().map(|g| LayoutGeometry {
            active_screen: g.active_screen,
            design_bounds: g.design_bounds,
            rtl_preview: g.rtl_preview,
        }),
    );
    build_audit_report_from_lint(
        project,
        &lint_report,
        |idx| {
            geometry
                .as_ref()
                .filter(|g| g.active_screen == idx)
                .map(|g| g.design_bounds)
        },
        |idx| {
            geometry
                .as_ref()
                .is_some_and(|g| g.active_screen == idx && g.rtl_preview)
        },
        options,
    )
}

fn build_audit_report_from_lint<'a>(
    project: &Project,
    lint_report: &crate::design_lint::LintReport,
    bounds_for_screen: impl Fn(usize) -> Option<&'a std::collections::HashMap<String, lumina::Rect>>,
    rtl_preview_for_screen: impl Fn(usize) -> bool,
    options: AuditReportOptions,
) -> AccessibilityAuditReport {
    let active_states = BTreeMap::new();

    // Index accessibility-relevant active lint findings by `(screen_idx, node_id)`.
    let mut node_findings: BTreeMap<(usize, String), Vec<AuditFinding>> = BTreeMap::new();
    let mut global_findings: Vec<AuditFinding> = Vec::new();

    for issue in lint_report.active_issues() {
        if !is_accessibility_audit_rule(issue.rule) {
            continue;
        }
        if !options.check_color_blindness && issue.rule == LintRuleId::ColorBlindContrast {
            continue;
        }
        if options.level == WcagLevel::Aa && issue.rule == LintRuleId::TextContrastAaa {
            continue;
        }
        let finding = lint_issue_to_finding(issue, options.level);
        match &issue.target {
            LintTarget::Node {
                screen_idx,
                node_id,
                ..
            } => {
                node_findings
                    .entry((*screen_idx, node_id.clone()))
                    .or_default()
                    .push(finding);
            }
            _ => global_findings.push(finding),
        }
    }

    let mut screens_summary = Vec::with_capacity(project.screens.len());
    let mut widgets = Vec::new();
    let mut focusable_widgets = 0usize;
    let mut mouse_only_widgets = 0usize;

    for (screen_idx, screen) in project.screens.iter().enumerate() {
        let size_class = project.breakpoints.classify(screen.width);
        let base_dir = project.resolved_direction(rtl_preview_for_screen(screen_idx));
        let focus_map = analyze_screen_focus_with_direction(
            project,
            screen,
            size_class,
            &active_states,
            base_dir,
        );
        let total_stops = focus_map.stops.len();
        let stop_by_id: BTreeMap<&str, (usize, FocusStopKind)> = focus_map
            .stops
            .iter()
            .map(|s| (s.node_id.as_str(), (s.order, s.kind)))
            .collect();

        // Compute reading-order backtracks if layout bounds are available for this screen.
        let mut backtrack_count = 0usize;
        if let Some(bounds) = bounds_for_screen(screen_idx) {
            let rects: Vec<(&crate::focus_overlay::FocusStop, lumina::Rect)> = focus_map
                .stops
                .iter()
                .filter_map(|s| bounds.get(&s.node_id).map(|r| (s, *r)))
                .collect();
            for pair in rects.windows(2) {
                if is_reading_order_backtrack(pair[0].1, pair[1].1, pair[1].0.reading_direction) {
                    backtrack_count += 1;
                }
            }
        }

        let start_len = widgets.len();
        collect_widget_audit_rows(
            project,
            screen_idx,
            screen,
            &screen.root,
            size_class,
            None,
            &stop_by_id,
            total_stops,
            &mut node_findings,
            options,
            &mut widgets,
        );

        let mut s_fail = 0usize;
        let mut s_warn = 0usize;
        let mut s_pass = 0usize;
        for entry in &widgets[start_len..] {
            if entry.focus_order.is_some() {
                focusable_widgets += 1;
            }
            if !entry.keyboard_reachable {
                mouse_only_widgets += 1;
            }
            match entry.status {
                AuditStatus::Fail => s_fail += 1,
                AuditStatus::Warning => s_warn += 1,
                AuditStatus::Pass => s_pass += 1,
            }
        }

        let pres_label = match &screen.presentation {
            ScreenPresentation::Replace => "Screen",
            ScreenPresentation::Modal { .. } => "Modal",
            ScreenPresentation::Sheet { .. } => "Sheet",
            ScreenPresentation::Drawer { .. } => "Drawer",
            ScreenPresentation::Fullscreen => "Fullscreen",
            ScreenPresentation::Window { .. } => "Window",
        };

        screens_summary.push(ScreenAuditSummary {
            screen_idx,
            screen_name: screen.name.clone(),
            presentation: pres_label.to_string(),
            viewport: format!(
                "{}\u{00D7}{}",
                screen.width.round() as i32,
                screen.height.round() as i32
            ),
            widget_count: widgets.len() - start_len,
            focus_stop_count: total_stops,
            disabled_skip_count: focus_map.skipped_disabled.len(),
            backtrack_count,
            trap_hint: focus_map.trap_hint,
            fail_count: s_fail,
            warning_count: s_warn,
            pass_count: s_pass,
        });
    }

    // Any remaining node findings (e.g. from named state variants not in default tree)
    for ((_screen_idx, _node_id), rem) in node_findings {
        global_findings.extend(rem);
    }

    let total_widgets = widgets.len();
    let fail_widgets = widgets
        .iter()
        .filter(|w| w.status == AuditStatus::Fail)
        .count();
    let warning_widgets = widgets
        .iter()
        .filter(|w| w.status == AuditStatus::Warning)
        .count();
    let pass_widgets = widgets
        .iter()
        .filter(|w| w.status == AuditStatus::Pass)
        .count();

    let total_failures = widgets
        .iter()
        .flat_map(|w| w.findings.iter())
        .chain(global_findings.iter())
        .filter(|f| f.status == AuditStatus::Fail)
        .count();
    let total_warnings = widgets
        .iter()
        .flat_map(|w| w.findings.iter())
        .chain(global_findings.iter())
        .filter(|f| f.status == AuditStatus::Warning)
        .count();

    let score_percent = if total_widgets == 0 && global_findings.is_empty() {
        100
    } else {
        let weighted_penalties = (total_failures as f32 * 10.0) + (total_warnings as f32 * 3.0);
        let denom = (total_widgets.max(1) as f32 * 10.0).max(100.0);
        let raw = (100.0 - (weighted_penalties / denom) * 100.0).clamp(0.0, 100.0);
        raw.round() as u8
    };

    // Surface actionable failures first, then warnings, then passing rows.
    widgets.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| a.screen_idx.cmp(&b.screen_idx))
    });

    AccessibilityAuditReport {
        project_name: project.metadata.name.clone(),
        theme_name: project.app_theme.name().to_string(),
        wcag_level: options.level,
        score_percent,
        total_widgets,
        pass_widgets,
        warning_widgets,
        fail_widgets,
        total_failures,
        total_warnings,
        focusable_widgets,
        mouse_only_widgets,
        screens: screens_summary,
        widgets,
        global_findings,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_widget_audit_rows(
    project: &Project,
    screen_idx: usize,
    screen: &Screen,
    node: &WidgetNode,
    size_class: ResponsiveSizeClass,
    adjacent_label: Option<&str>,
    stop_by_id: &BTreeMap<&str, (usize, FocusStopKind)>,
    total_stops: usize,
    node_findings: &mut BTreeMap<(usize, String), Vec<AuditFinding>>,
    options: AuditReportOptions,
    out: &mut Vec<WidgetAuditEntry>,
) {
    if node.is_hidden_at(size_class) {
        return;
    }

    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        if let Some(expanded) =
            crate::description::expand_component_instance_scoped(project, node, &node.id.0, None)
        {
            collect_widget_audit_rows(
                project,
                screen_idx,
                screen,
                &expanded,
                size_class,
                adjacent_label,
                stop_by_id,
                total_stops,
                node_findings,
                options,
                out,
            );
        }
        return;
    }

    let eff_widget = node.effective_widget(size_class);
    let eff_style = node.effective_style(size_class);
    let stop_info = stop_by_id.get(node.id.0.as_str()).copied();
    let shortcut = project.auto_shortcut_hint_for_node(node);
    let announcement = synthesize_announcement(
        node,
        &eff_widget,
        &eff_style,
        shortcut.as_deref(),
        stop_info.map(|(ord, _)| (ord, total_stops)),
        adjacent_label,
    );

    let mut findings = node_findings
        .remove(&(screen_idx, node.id.0.clone()))
        .unwrap_or_default();

    let renders_text = matches!(
        eff_widget.as_ref(),
        Widget::Label { .. }
            | Widget::RichLabel { .. }
            | Widget::Button { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
    );
    let contrast = if renders_text {
        if project.is_adaptive() {
            // In Adaptive mode a widget is rendered on both Light and Dark themes;
            // report the lower-contrast pole so failures on either pole are surfaced.
            let light = evaluate_node_contrast(
                project,
                screen_idx,
                &node.id.0,
                crate::theme_editor::ThemePole::Light,
            );
            let dark = evaluate_node_contrast(
                project,
                screen_idx,
                &node.id.0,
                crate::theme_editor::ThemePole::Dark,
            );
            match (light, dark) {
                (Some(l), Some(d)) => Some(if d.ratio < l.ratio { d } else { l }),
                (Some(c), None) | (None, Some(c)) => Some(c),
                (None, None) => None,
            }
        } else {
            let audit_pole = if project.active_color_scheme() == lumina::ColorScheme::Dark {
                crate::theme_editor::ThemePole::Dark
            } else {
                crate::theme_editor::ThemePole::Light
            };
            evaluate_node_contrast(project, screen_idx, &node.id.0, audit_pole)
        }
    } else {
        None
    }
    .map(|c| {
        let is_large = c.target_aa <= 3.0;
        let aa_min = if is_large { 3.0 } else { 4.5 };
        let aaa_min = if is_large { 4.5 } else { 7.0 };
        ContrastAuditSummary {
            normal_ratio: c.ratio,
            is_large_text: is_large,
            passes_aa: c.ratio + 0.01 >= aa_min,
            passes_aaa: c.ratio + 0.01 >= aaa_min,
            deuteranopia_ratio: ColorVisionMode::Deuteranopia.simulated_contrast_ratio(c.fg, c.bg),
            protanopia_ratio: ColorVisionMode::Protanopia.simulated_contrast_ratio(c.fg, c.bg),
            tritanopia_ratio: ColorVisionMode::Tritanopia.simulated_contrast_ratio(c.fg, c.bg),
        }
    });

    if let Some(ref c) = contrast {
        let min_aa = if c.is_large_text { 3.0 } else { 4.5 };
        if !c.passes_aa
            && !findings
                .iter()
                .any(|f| f.status == AuditStatus::Fail && f.wcag_criterion.starts_with("1.4.3"))
        {
            let (_, remediation) = rule_wcag_and_remediation(LintRuleId::TextContrast, "");
            findings.push(AuditFinding {
                id: format!("audit-contrast-{}-{}", screen_idx, node.id.0),
                rule: LintRuleId::TextContrast.as_str().to_string(),
                wcag_criterion: "1.4.3 Contrast (Minimum)".to_string(),
                status: AuditStatus::Fail,
                summary: format!(
                    "Text contrast is {:.2}:1 (below WCAG AA minimum {:.1}:1)",
                    c.normal_ratio, min_aa
                ),
                detail: format!(
                    "{} text on its effective background measures {:.2}:1.",
                    if c.is_large_text { "Large" } else { "Normal" },
                    c.normal_ratio
                ),
                remediation,
                location: Some(format!("{} › {}", screen.name, node.display_name())),
            });
        } else if options.level == WcagLevel::Aaa
            && !c.passes_aaa
            && !findings
                .iter()
                .any(|f| f.status == AuditStatus::Fail && f.wcag_criterion.starts_with("1.4.6"))
        {
            let min_aaa = if c.is_large_text { 4.5 } else { 7.0 };
            let (_, remediation) = rule_wcag_and_remediation(LintRuleId::TextContrastAaa, "");
            findings.push(AuditFinding {
                id: format!("audit-contrast-aaa-{}-{}", screen_idx, node.id.0),
                rule: LintRuleId::TextContrastAaa.as_str().to_string(),
                wcag_criterion: "1.4.6 Contrast (Enhanced)".to_string(),
                status: AuditStatus::Fail,
                summary: format!(
                    "Text contrast is {:.2}:1 (below WCAG AAA target {:.1}:1)",
                    c.normal_ratio, min_aaa
                ),
                detail: format!(
                    "{} text on its effective background measures {:.2}:1.",
                    if c.is_large_text { "Large" } else { "Normal" },
                    c.normal_ratio
                ),
                remediation,
                location: Some(format!("{} › {}", screen.name, node.display_name())),
            });
        }
    }

    let contrast_fails = contrast
        .as_ref()
        .is_some_and(|c| !c.passes_aa || (options.level == WcagLevel::Aaa && !c.passes_aaa));
    let status = if contrast_fails || findings.iter().any(|f| f.status == AuditStatus::Fail) {
        AuditStatus::Fail
    } else if findings.iter().any(|f| f.status == AuditStatus::Warning) {
        AuditStatus::Warning
    } else {
        AuditStatus::Pass
    };

    let keyboard_reachable = !node_has_pointer_event(node)
        || node_is_keyboard_focusable(node, &eff_widget)
        || matches!(eff_style.disabled, Some(true));

    out.push(WidgetAuditEntry {
        screen_idx,
        screen_name: screen.name.clone(),
        node_id: node.id.0.clone(),
        node_name: node.display_name().to_string(),
        widget_type: eff_widget.type_name().to_string(),
        status,
        focus_order: stop_info.map(|(ord, _)| ord),
        focus_kind: stop_info.map(|(_, kind)| kind.hud_hint().to_string()),
        keyboard_reachable,
        semantic_role: announcement.role,
        accessible_label: announcement.label,
        announcement: announcement.spoken,
        contrast,
        findings,
    });

    for (idx, child) in node.children.iter().enumerate() {
        let adj = infer_adjacent_label(&node.children, idx);
        collect_widget_audit_rows(
            project,
            screen_idx,
            screen,
            child,
            size_class,
            adj.as_deref(),
            stop_by_id,
            total_stops,
            node_findings,
            options,
            out,
        );
    }
}

// =============================================================================
// Text & JSON Exporters (CI & Clipboard)
// =============================================================================

/// Formats a concise human-readable CLI audit report.
#[cfg(not(target_arch = "wasm32"))]
pub fn render_text_report(
    report: &AccessibilityAuditReport,
    baseline: Option<&BaselineComparison>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "Lumina Accessibility Audit — {} ({}, {})",
        report.project_name,
        report.theme_name,
        report.wcag_level.label()
    );
    let _ = writeln!(
        out,
        "Score: {}% | Widgets: {} ({} pass, {} warning, {} fail) | Failures: {}, Warnings: {}",
        report.score_percent,
        report.total_widgets,
        report.pass_widgets,
        report.warning_widgets,
        report.fail_widgets,
        report.total_failures,
        report.total_warnings
    );
    let _ = writeln!(
        out,
        "Keyboard: {} Tab stops, {} mouse-only interactive widget(s)",
        report.focusable_widgets, report.mouse_only_widgets
    );

    if let Some(cmp) = baseline {
        let _ = writeln!(
            out,
            "Baseline diff: +{} new fail(s), +{} new warning(s), {} resolved, score {:+}",
            cmp.new_failures.len(),
            cmp.new_warnings.len(),
            cmp.resolved_count,
            cmp.score_delta
        );
    }

    if !report.global_findings.is_empty() {
        out.push_str("\nProject / Screen / Theme Findings:\n");
        for f in &report.global_findings {
            let loc = f.location.as_deref().unwrap_or("Project");
            let _ = writeln!(
                out,
                "  [{}] {} ({}) — {}: {}",
                f.status.label().to_uppercase(),
                f.summary,
                f.wcag_criterion,
                loc,
                f.remediation
            );
        }
    }

    for screen in &report.screens {
        let _ = writeln!(
            out,
            "\nScreen: {} [{} · {} · {} Tab stops · {} backtracks]",
            screen.screen_name,
            screen.presentation,
            screen.viewport,
            screen.focus_stop_count,
            screen.backtrack_count
        );
        let mut any_issue = false;
        for w in report
            .widgets
            .iter()
            .filter(|w| w.screen_idx == screen.screen_idx && !w.findings.is_empty())
        {
            any_issue = true;
            let _ = writeln!(
                out,
                "  [{}] {} ({}) — SR: \"{}\"",
                w.status.label().to_uppercase(),
                w.node_name,
                w.widget_type,
                w.announcement
            );
            for f in &w.findings {
                let _ = writeln!(
                    out,
                    "      - [{}] {} ({})",
                    f.status.label().to_uppercase(),
                    f.summary,
                    f.wcag_criterion
                );
                let _ = writeln!(out, "        Fix: {}", f.remediation);
            }
        }
        if !any_issue {
            out.push_str("  All widgets passed.\n");
        }
    }

    out
}

/// Serializes the audit report as pretty-printed JSON.
pub fn render_json_report(report: &AccessibilityAuditReport) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}

// =============================================================================
// Self-Contained HTML5 Exporter (§4.4)
// =============================================================================

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Renders a standalone, print-ready HTML5 accessibility audit report suitable
/// for stakeholder review and CI artifact archiving.
pub fn render_html_report(report: &AccessibilityAuditReport) -> String {
    let mut html = String::with_capacity(8192);
    let title = format!("Accessibility Audit — {}", report.project_name);

    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(html, "<title>{}</title>", escape_html(&title));
    html.push_str(
        "<style>\n\
:root { --bg:#faf9f7; --card:#ffffff; --border:#dedbd4; --text:#1c1b19; --muted:#615e58; \
--pass:#1f6f3b; --pass-bg:#edf7f0; --warn:#9a6700; --warn-bg:#fef8e6; --fail:#b42318; --fail-bg:#fef2f2; --accent:#b58118; }\n\
* { box-sizing:border-box; }\n\
body { margin:0; padding:32px; font:14px/1.5 -apple-system,BlinkMacSystemFont,'Inter','Segoe UI',sans-serif; background:var(--bg); color:var(--text); }\n\
main { max-width:1080px; margin:0 auto; }\n\
header { display:flex; justify-content:space-between; align-items:flex-end; border-bottom:2px solid var(--border); padding-bottom:16px; margin-bottom:24px; gap:16px; flex-wrap:wrap; }\n\
h1 { margin:0; font-size:24px; letter-spacing:-0.02em; }\n\
.meta { color:var(--muted); font-size:13px; margin-top:4px; }\n\
.kpis { display:grid; grid-template-columns:repeat(auto-fit,minmax(160px,1fr)); gap:12px; margin-bottom:28px; }\n\
.kpi { background:var(--card); border:1px solid var(--border); border-radius:8px; padding:14px 16px; }\n\
.kpi-label { font-size:11px; text-transform:uppercase; letter-spacing:0.06em; color:var(--muted); }\n\
.kpi-val { font-size:26px; font-weight:700; margin-top:2px; }\n\
.kpi-pass { color:var(--pass); } .kpi-warn { color:var(--warn); } .kpi-fail { color:var(--fail); }\n\
section { background:var(--card); border:1px solid var(--border); border-radius:8px; margin-bottom:22px; overflow:hidden; }\n\
.sec-head { padding:12px 16px; background:#f4f2ee; border-bottom:1px solid var(--border); display:flex; justify-content:space-between; align-items:center; flex-wrap:wrap; gap:8px; }\n\
.sec-head h2 { margin:0; font-size:15px; }\n\
.sec-meta { font-size:12px; color:var(--muted); }\n\
table { width:100%; border-collapse:collapse; font-size:13px; }\n\
th { text-align:left; font-size:11px; text-transform:uppercase; letter-spacing:0.05em; color:var(--muted); padding:9px 12px; border-bottom:1px solid var(--border); background:#fbfaf8; }\n\
td { padding:10px 12px; border-bottom:1px solid #efede8; vertical-align:top; }\n\
tr:last-child td { border-bottom:none; }\n\
.badge { display:inline-block; padding:2px 8px; border-radius:999px; font-size:11px; font-weight:600; text-transform:uppercase; letter-spacing:0.04em; }\n\
.badge-pass { background:var(--pass-bg); color:var(--pass); }\n\
.badge-warning { background:var(--warn-bg); color:var(--warn); }\n\
.badge-fail { background:var(--fail-bg); color:var(--fail); }\n\
.sr { font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; color:#3b3935; background:#f5f3ef; padding:3px 6px; border-radius:4px; display:inline-block; }\n\
.cvd { font-size:11px; color:var(--muted); margin-top:4px; }\n\
.finding { margin-top:6px; padding:6px 8px; border-left:3px solid var(--border); background:#faf9f6; border-radius:0 4px 4px 0; }\n\
.finding-fail { border-left-color:var(--fail); background:#fff8f8; }\n\
.finding-warning { border-left-color:var(--warn); background:#fffdf5; }\n\
.wcag { font-size:11px; font-weight:600; color:var(--muted); }\n\
.fix { font-size:12px; margin-top:2px; }\n\
@media print { body { background:#fff; padding:0; } section { break-inside:avoid; } }\n\
</style>\n</head>\n<body>\n<main>\n",
    );

    let _ = writeln!(
        html,
        "<header><div><h1>{}</h1><div class=\"meta\">Theme: {} &middot; Target: {} &middot; Generated by Lumina Builder</div></div>\
         <div class=\"badge {}\">Score: {}%</div></header>",
        escape_html(&title),
        escape_html(&report.theme_name),
        escape_html(report.wcag_level.label()),
        if report.fail_widgets > 0 {
            "badge-fail"
        } else if report.warning_widgets > 0 {
            "badge-warning"
        } else {
            "badge-pass"
        },
        report.score_percent
    );

    let _ = writeln!(
        html,
        "<div class=\"kpis\">\
         <div class=\"kpi\"><div class=\"kpi-label\">Overall Score</div><div class=\"kpi-val\">{}%</div></div>\
         <div class=\"kpi\"><div class=\"kpi-label\">Passed Widgets</div><div class=\"kpi-val kpi-pass\">{} / {}</div></div>\
         <div class=\"kpi\"><div class=\"kpi-label\">Warnings</div><div class=\"kpi-val kpi-warn\">{}</div></div>\
         <div class=\"kpi\"><div class=\"kpi-label\">Failures</div><div class=\"kpi-val kpi-fail\">{}</div></div>\
         <div class=\"kpi\"><div class=\"kpi-label\">Tab Stops</div><div class=\"kpi-val\">{}</div></div>\
         </div>",
        report.score_percent,
        report.pass_widgets,
        report.total_widgets,
        report.total_warnings,
        report.total_failures,
        report.focusable_widgets,
    );

    if !report.global_findings.is_empty() {
        html.push_str(
            "<section><div class=\"sec-head\"><h2>Project, Theme &amp; Screen Findings</h2></div>\
             <div style=\"padding:12px 16px\">",
        );
        for f in &report.global_findings {
            let cls = if f.status == AuditStatus::Fail {
                "finding finding-fail"
            } else {
                "finding finding-warning"
            };
            let _ = writeln!(
                html,
                "<div class=\"{cls}\"><div><strong>{}</strong> <span class=\"wcag\">({})</span></div>\
                 <div class=\"meta\">{}</div>\
                 <div class=\"fix\"><strong>Remediation:</strong> {}</div></div>",
                escape_html(&f.summary),
                escape_html(&f.wcag_criterion),
                escape_html(f.location.as_deref().unwrap_or("Project")),
                escape_html(&f.remediation)
            );
        }
        html.push_str("</div></section>\n");
    }

    for screen in &report.screens {
        let _ = writeln!(
            html,
            "<section><div class=\"sec-head\"><h2>{}</h2><div class=\"sec-meta\">{} &middot; {} &middot; {} Tab stops &middot; {} backtracks &middot; {} pass / {} warn / {} fail</div></div>",
            escape_html(&screen.screen_name),
            escape_html(&screen.presentation),
            escape_html(&screen.viewport),
            screen.focus_stop_count,
            screen.backtrack_count,
            screen.pass_count,
            screen.warning_count,
            screen.fail_count,
        );
        html.push_str(
            "<table><thead><tr><th>Status</th><th>Widget</th><th>Focus</th>\
             <th>Screen Reader Announcement</th><th>Findings &amp; Remediation</th></tr></thead><tbody>\n",
        );
        for w in report
            .widgets
            .iter()
            .filter(|w| w.screen_idx == screen.screen_idx)
        {
            let badge_cls = match w.status {
                AuditStatus::Pass => "badge badge-pass",
                AuditStatus::Warning => "badge badge-warning",
                AuditStatus::Fail => "badge badge-fail",
            };
            let focus_cell = match w.focus_order {
                Some(ord) => format!("#{ord}"),
                None if !w.keyboard_reachable => "Mouse-only".to_string(),
                None => "\u{2014}".to_string(),
            };
            let contrast_html = match &w.contrast {
                Some(c) => format!(
                    "<div class=\"cvd\">Contrast {:.2}:1 (Deutan {:.2}:1 &middot; Protan {:.2}:1 &middot; Tritan {:.2}:1)</div>",
                    c.normal_ratio, c.deuteranopia_ratio, c.protanopia_ratio, c.tritanopia_ratio
                ),
                None => String::new(),
            };
            let mut findings_html = String::new();
            if w.findings.is_empty() {
                findings_html.push_str("<span class=\"meta\">No issues</span>");
            } else {
                for f in &w.findings {
                    let cls = if f.status == AuditStatus::Fail {
                        "finding finding-fail"
                    } else {
                        "finding finding-warning"
                    };
                    let _ = write!(
                        findings_html,
                        "<div class=\"{cls}\"><div><strong>{}</strong> <span class=\"wcag\">({})</span></div>\
                         <div class=\"fix\"><strong>Fix:</strong> {}</div></div>",
                        escape_html(&f.summary),
                        escape_html(&f.wcag_criterion),
                        escape_html(&f.remediation)
                    );
                }
            }

            let _ = writeln!(
                html,
                "<tr><td><span class=\"{badge_cls}\">{}</span></td>\
                 <td><strong>{}</strong><div class=\"meta\">{} &middot; role: {}</div>{}</td>\
                 <td>{}</td>\
                 <td><span class=\"sr\">{}</span></td>\
                 <td>{}</td></tr>",
                w.status.label(),
                escape_html(&w.node_name),
                escape_html(&w.widget_type),
                escape_html(&w.semantic_role),
                contrast_html,
                escape_html(&focus_cell),
                escape_html(&w.announcement),
                findings_html,
            );
        }
        html.push_str("</tbody></table></section>\n");
    }

    html.push_str("</main>\n</body>\n</html>\n");
    html
}

// =============================================================================
// Pure-Rust Vector PDF 1.7 Accessibility Report Exporter (§4.4)
// =============================================================================

/// Renders a multi-page compressed vector PDF 1.7 accessibility audit report
/// via [`lumina::pdf::PdfDocument::add_paginated_view_tree`] (full Unicode,
/// searchable text layer, works on desktop, headless CI, and WebAssembly).
pub fn render_pdf_report(report: &AccessibilityAuditReport) -> Vec<u8> {
    use lumina::pdf::{PdfDocument, PdfExportOptions, PdfMargins, PdfMetadata, PdfPageSize};
    use lumina::{
        AlignItems, FontFeatures, FontWeight, JustifyContent, Space, Style, View, ViewTree,
    };

    const CONTENT_W: f32 = 720.0;

    let ink = Color::rgb(28, 28, 26);
    let muted = Color::rgb(97, 94, 89);
    let banner_bg = Color::rgb(245, 242, 237);
    let card_bg = Color::rgb(250, 250, 247);
    let border_c = Color::rgb(224, 220, 214);
    let screen_hdr_bg = Color::rgb(240, 237, 232);
    let pass_c = Color::rgb(31, 112, 59);
    let warn_c = Color::rgb(153, 102, 0);
    let fail_c = Color::rgb(178, 36, 26);
    let tnum = FontFeatures::new().tabular_figures();

    let mut sections: Vec<View> = Vec::new();

    // Header banner
    sections.push(
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding_vh(Space::Px(14.0), Space::Px(16.0))
                    .corner_radius(lumina::Radius::Px(6.0))
                    .background(banner_bg)
                    .border(1.0, border_c)
                    .column()
                    .gap(Space::Px(4.0)),
            )
            .child(
                View::new()
                    .text(format!(
                        "Accessibility Audit Report: {}",
                        report.project_name
                    ))
                    .font_size(18.0)
                    .style(Style::new().font_weight(FontWeight::Bold))
                    .text_color(ink),
            )
            .child(
                View::new()
                    .text(format!(
                        "Theme: {}  \u{00B7}  Target: {}  \u{00B7}  Score: {}%",
                        report.theme_name,
                        report.wcag_level.label(),
                        report.score_percent
                    ))
                    .font_size(11.0)
                    .font_features(tnum.clone())
                    .text_color(muted),
            ),
    );

    // KPI Summary Strip
    let kpis = [
        ("SCORE", format!("{}%", report.score_percent), ink),
        (
            "PASSED",
            format!("{}/{}", report.pass_widgets, report.total_widgets),
            pass_c,
        ),
        ("WARNINGS", report.total_warnings.to_string(), warn_c),
        ("FAILURES", report.total_failures.to_string(), fail_c),
        ("TAB STOPS", report.focusable_widgets.to_string(), ink),
    ];
    let kpi_cards: Vec<View> = kpis
        .into_iter()
        .map(|(lbl, val, col)| {
            View::new()
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .padding_vh(Space::Px(8.0), Space::Px(10.0))
                        .corner_radius(lumina::Radius::Px(5.0))
                        .background(card_bg)
                        .border(1.0, border_c)
                        .column()
                        .gap(Space::Px(3.0)),
                )
                .child(
                    View::new()
                        .text(lbl)
                        .font_size(9.0)
                        .style(Style::new().font_weight(FontWeight::SemiBold))
                        .text_color(muted),
                )
                .child(
                    View::new()
                        .text(val)
                        .font_size(16.0)
                        .style(Style::new().font_weight(FontWeight::Bold))
                        .font_features(tnum.clone())
                        .text_color(col),
                )
        })
        .collect();
    sections.push(
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .row()
                    .gap(Space::Px(8.0))
                    .align(AlignItems::Stretch),
            )
            .children(kpi_cards),
    );

    // Global Findings
    if !report.global_findings.is_empty() {
        let mut global_rows = vec![
            View::new()
                .text("Project, Theme & Screen Findings")
                .font_size(14.0)
                .style(Style::new().font_weight(FontWeight::Bold))
                .text_color(ink),
        ];
        for f in &report.global_findings {
            let col = if f.status == AuditStatus::Fail {
                fail_c
            } else {
                warn_c
            };
            global_rows.push(
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_vh(Space::Px(6.0), Space::Px(10.0))
                            .corner_radius(lumina::Radius::Px(4.0))
                            .background(card_bg)
                            .border(1.0, border_c)
                            .column()
                            .gap(Space::Px(2.0)),
                    )
                    .child(
                        View::new()
                            .text(format!(
                                "[{}] {} ({})",
                                f.status.label().to_uppercase(),
                                f.summary,
                                f.wcag_criterion
                            ))
                            .font_size(11.0)
                            .style(Style::new().font_weight(FontWeight::SemiBold))
                            .text_color(col),
                    )
                    .child(
                        View::new()
                            .text(format!("Fix: {}", f.remediation))
                            .font_size(10.0)
                            .text_color(muted),
                    ),
            );
        }
        sections.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Px(6.0)),
                )
                .children(global_rows),
        );
    }

    // Per-screen widget sections
    for screen in &report.screens {
        let mut screen_rows: Vec<View> = Vec::new();
        screen_rows.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .padding_vh(Space::Px(6.0), Space::Px(10.0))
                        .corner_radius(lumina::Radius::Px(4.0))
                        .background(screen_hdr_bg)
                        .row()
                        .justify(JustifyContent::SpaceBetween)
                        .align(AlignItems::Center),
                )
                .child(
                    View::new()
                        .text(format!(
                            "Screen: {} ({}, {})",
                            screen.screen_name, screen.presentation, screen.viewport
                        ))
                        .font_size(12.0)
                        .style(Style::new().font_weight(FontWeight::Bold))
                        .text_color(ink),
                )
                .child(
                    View::new()
                        .text(format!(
                            "{} Tab stops  \u{00B7}  {} pass / {} warn / {} fail",
                            screen.focus_stop_count,
                            screen.pass_count,
                            screen.warning_count,
                            screen.fail_count
                        ))
                        .font_size(10.0)
                        .font_features(tnum.clone())
                        .text_color(muted),
                ),
        );

        for w in report
            .widgets
            .iter()
            .filter(|w| w.screen_idx == screen.screen_idx)
        {
            let status_col = match w.status {
                AuditStatus::Pass => pass_c,
                AuditStatus::Warning => warn_c,
                AuditStatus::Fail => fail_c,
            };
            let focus_tag = match w.focus_order {
                Some(ord) => format!("Tab #{ord}"),
                None if !w.keyboard_reachable => "Mouse-only".to_string(),
                None => "Non-focusable".to_string(),
            };
            let mut widget_lines = vec![
                View::new()
                    .text(format!(
                        "[{}] {} ({}) \u{2014} role: {} \u{2014} {}",
                        w.status.label().to_uppercase(),
                        w.node_name,
                        w.widget_type,
                        w.semantic_role,
                        focus_tag
                    ))
                    .font_size(10.5)
                    .style(Style::new().font_weight(FontWeight::SemiBold))
                    .text_color(status_col),
                View::new()
                    .text(format!("Screen reader: \"{}\"", w.announcement))
                    .font_size(9.5)
                    .text_color(muted),
            ];
            if let Some(c) = &w.contrast {
                widget_lines.push(
                    View::new()
                        .text(format!(
                            "Contrast: {:.2}:1 (Deutan {:.2}:1, Protan {:.2}:1, Tritan {:.2}:1)",
                            c.normal_ratio,
                            c.deuteranopia_ratio,
                            c.protanopia_ratio,
                            c.tritanopia_ratio
                        ))
                        .font_size(9.5)
                        .font_features(tnum.clone())
                        .text_color(muted),
                );
            }
            for f in &w.findings {
                let fcol = if f.status == AuditStatus::Fail {
                    fail_c
                } else {
                    warn_c
                };
                widget_lines.push(
                    View::new()
                        .text(format!("\u{2022} {} ({})", f.summary, f.wcag_criterion))
                        .font_size(9.5)
                        .style(Style::new().font_weight(FontWeight::SemiBold))
                        .text_color(fcol),
                );
                widget_lines.push(
                    View::new()
                        .text(format!("Remediation: {}", f.remediation))
                        .font_size(9.5)
                        .text_color(ink),
                );
            }
            screen_rows.push(
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_vh(Space::Px(4.0), Space::Px(8.0))
                            .column()
                            .gap(Space::Px(2.0)),
                    )
                    .children(widget_lines),
            );
        }

        sections.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Px(4.0)),
                )
                .children(screen_rows),
        );
    }

    let root = View::new()
        .style(
            Style::new()
                .width(CONTENT_W)
                .column()
                .gap(Space::Px(14.0))
                .background(Color::WHITE),
        )
        .children(sections);

    let opts = PdfExportOptions::build(|o| {
        o.page_size = PdfPageSize::Letter;
        o.margins = PdfMargins::uniform(36.0);
        o.background = Some(Color::WHITE);
        o.compress = true;
        o.searchable_text = true;
        o.metadata = PdfMetadata::build(|m| {
            m.title = Some(format!(
                "Accessibility Audit Report: {}",
                report.project_name
            ));
            m.creator = Some("Lumina Builder".to_string());
        });
    });

    let Ok(mut tree) = ViewTree::new(root) else {
        return Vec::new();
    };
    if tree.compute_layout(CONTENT_W, 100_000.0).is_err() {
        return Vec::new();
    }
    let mut doc = PdfDocument::new(opts);
    if doc
        .add_paginated_view_tree(&tree, PdfPageSize::Letter, PdfMargins::uniform(36.0))
        .is_err()
    {
        return Vec::new();
    }
    doc.finish().unwrap_or_default()
}

/// Unique set of all node IDs in `report` that have at least one finding.
#[allow(dead_code)]
pub fn failing_node_ids(report: &AccessibilityAuditReport) -> BTreeSet<String> {
    report
        .widgets
        .iter()
        .filter(|w| w.status != AuditStatus::Pass)
        .map(|w| w.node_id.clone())
        .collect()
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{ColorValue, NodeStyle, TooltipConfig};

    #[test]
    fn cvd_matrices_preserve_neutral_white_and_black() {
        let white = Color::linear(1.0, 1.0, 1.0, 1.0);
        let black = Color::linear(0.0, 0.0, 0.0, 1.0);
        for mode in ColorVisionMode::ALL {
            let sw = mode.simulate_color(white);
            let sb = mode.simulate_color(black);
            assert!(
                (sw.linear_r() - 1.0).abs() < 0.01
                    && (sw.linear_g() - 1.0).abs() < 0.01
                    && (sw.linear_b() - 1.0).abs() < 0.01,
                "{mode:?} should map white -> white, got {sw:?}"
            );
            assert!(
                sb.linear_r().abs() < 0.01
                    && sb.linear_g().abs() < 0.01
                    && sb.linear_b().abs() < 0.01,
                "{mode:?} should map black -> black, got {sb:?}"
            );
            assert!(
                mode.simulated_contrast_ratio(black, white) > 20.0,
                "{mode:?} should keep black/white at 21:1"
            );
        }
    }

    #[test]
    fn cvd_deuteranopia_collapses_isoluminant_red_green_contrast() {
        // Red and green that look distinct to normal trichromats collapse under deuteranopia.
        let red = Color::hex(0xD63031);
        let green = Color::hex(0x2E8B57);
        let sim_red = ColorVisionMode::Deuteranopia.simulate_color(red);
        let sim_green = ColorVisionMode::Deuteranopia.simulate_color(green);
        // Under deuteranopia, the red-green channel difference shrinks dramatically.
        let orig_rg_diff =
            (red.linear_r() - red.linear_g()).abs() + (green.linear_r() - green.linear_g()).abs();
        let sim_rg_diff = (sim_red.linear_r() - sim_red.linear_g()).abs()
            + (sim_green.linear_r() - sim_green.linear_g()).abs();
        assert!(
            sim_rg_diff < orig_rg_diff * 0.4,
            "Expected deuteranopia to reduce R-G separation: orig={orig_rg_diff:.3}, sim={sim_rg_diff:.3}"
        );
        assert!(ColorVisionMode::Normal.to_filter_chain().is_none());
        assert!(ColorVisionMode::Deuteranopia.to_filter_chain().is_some());
        assert!(ColorVisionMode::Protanopia.to_filter_chain().is_some());
        assert!(ColorVisionMode::Tritanopia.to_filter_chain().is_some());
    }

    #[test]
    fn screen_reader_announcement_includes_role_label_state_tooltip_and_shortcut() {
        let mut node = WidgetNode::new(Widget::Checkbox {
            label: "Enable alerts".into(),
            checked: true,
        })
        .with_tooltip(TooltipConfig {
            text: "Sends daily digest emails".into(),
            shortcut: None,
            placement: crate::description::TooltipPlacement::Above,
        });
        node.style.disabled = Some(false);

        let ann = synthesize_announcement(
            &node,
            &node.widget,
            &node.style,
            Some("Cmd+A"),
            Some((2, 5)),
            None,
        );
        assert_eq!(ann.role, "checkbox");
        assert_eq!(ann.label.as_deref(), Some("Enable alerts"));
        assert!(!ann.missing_label);
        assert!(ann.spoken.contains("Enable alerts, checkbox"));
        assert!(ann.spoken.contains("checked"));
        assert!(ann.spoken.contains("Sends daily digest emails"));
        assert!(ann.spoken.contains("shortcut Cmd+A"));
        assert!(ann.spoken.contains("2 of 5"));
    }

    #[test]
    fn screen_reader_flags_unlabeled_icon_button_and_clickable_container() {
        let icon_btn = WidgetNode::new(Widget::IconButton {
            icon: "trash".into(),
            label: String::new(),
            size: None,
        });
        let ann = synthesize_announcement(
            &icon_btn,
            &icon_btn.widget,
            &icon_btn.style,
            None,
            None,
            None,
        );
        assert!(ann.missing_label);
        assert!(ann.spoken.contains("Unlabeled button"));

        let clickable_panel =
            WidgetNode::new(Widget::Panel { glass: None }).with_event("on_click", "OpenCard");
        let ann_panel = synthesize_announcement(
            &clickable_panel,
            &clickable_panel.widget,
            &clickable_panel.style,
            None,
            None,
            None,
        );
        assert!(ann_panel.missing_role);
        assert!(ann_panel.missing_label);
    }

    #[test]
    fn html_and_pdf_reports_are_well_formed_and_include_remediation() {
        let mut proj = Project::new("Audit Demo <Beta>");
        let mut bad_btn = WidgetNode::new(Widget::IconButton {
            icon: "settings".into(),
            label: String::new(),
            size: None,
        });
        bad_btn.name = Some("GearBtn".into());
        let mut bad_lbl = WidgetNode::new(Widget::Label {
            text: "Faint hint".into(),
        });
        bad_lbl.style = NodeStyle {
            text_color: Some(ColorValue::hex("#CCCCCC")),
            background: Some(ColorValue::hex("#FFFFFF")),
            ..Default::default()
        };
        proj.screens[0].root.children.push(bad_btn);
        proj.screens[0].root.children.push(bad_lbl);

        let report = generate_audit_report(&proj, None, AuditReportOptions::default());
        assert!(report.total_failures > 0 || report.total_warnings > 0);
        assert_eq!(report.screens.len(), 1);

        let html = render_html_report(&report);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("Audit Demo &lt;Beta&gt;"));
        assert!(html.contains("Remediation") || html.contains("Fix:"));

        let pdf = render_pdf_report(&report);
        let pdf_str = String::from_utf8_lossy(&pdf);
        assert!(pdf_str.starts_with("%PDF-1.7\n"));
        assert!(pdf_str.contains("xref\n"));
        assert!(pdf_str.contains("%%EOF\n"));
        assert!(pdf_str.contains("/FlateDecode"));
        assert!(pdf_str.contains("/Title (Accessibility Audit Report: Audit Demo <Beta>)"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn baseline_comparison_detects_new_regressions_and_resolutions() {
        let mut base_proj = Project::new("Baseline");
        base_proj.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Button {
                text: "Save".into(),
                variant: crate::description::ButtonVariant::Primary,
                icon: None,
            }));
        let base_report = generate_audit_report(&base_proj, None, AuditReportOptions::default());

        let mut regressed = base_proj.clone();
        regressed.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Panel { glass: None }).with_event("on_click", "TapCard"));
        let cur_report = generate_audit_report(&regressed, None, AuditReportOptions::default());

        let cmp = compare_with_baseline(&cur_report, &base_report);
        assert!(
            cmp.has_regressions(AuditFailThreshold::Fail)
                || cmp.has_regressions(AuditFailThreshold::Warning),
            "Expected adding mouse-only clickable panel to register as a regression: {cmp:?}"
        );
    }

    #[test]
    fn simulated_theme_scales_typography_for_large_text() {
        let proj = Project::new("LargeTextTheme");
        let normal = resolve_simulated_theme(&proj, false, &AccessibilitySimulation::default());
        let large = resolve_simulated_theme(
            &proj,
            false,
            &AccessibilitySimulation {
                large_text: true,
                ..Default::default()
            },
        );
        let normal_body = normal.text_style(lumina_ui::TextTier::Body).size;
        let large_body = large.text_style(lumina_ui::TextTier::Body).size;
        assert!(
            (large_body - normal_body * 2.0).abs() < 0.01,
            "200% text scale mismatch: expected {}, got {}",
            normal_body * 2.0,
            large_body
        );
    }

    #[test]
    fn contrast_aa_failure_never_reports_pass_status() {
        let mut proj = Project::new("ContrastConsistency");
        let mut low_btn = WidgetNode::new(Widget::Button {
            text: "New Task".into(),
            variant: crate::description::ButtonVariant::Primary,
            icon: None,
        })
        .with_name("Sidebar New Task");
        low_btn.style = NodeStyle {
            text_color: Some(ColorValue::hex("#8A8A8A")),
            background: Some(ColorValue::hex("#FFFFFF")),
            ..Default::default()
        };
        let btn_id = low_btn.id.0.clone();
        proj.screens[0].root.children.push(low_btn);

        let report = generate_audit_report(&proj, None, AuditReportOptions::default());
        let entry = report
            .widgets
            .iter()
            .find(|w| w.node_id == btn_id)
            .expect("audit entry for Sidebar New Task");
        let contrast = entry.contrast.as_ref().expect("contrast summary");
        assert!(!contrast.passes_aa, "expected contrast AA failure");
        assert_eq!(
            entry.status,
            AuditStatus::Fail,
            "AA contrast failure must never report AuditStatus::Pass"
        );
        assert!(
            entry.findings.iter().any(|f| f.status == AuditStatus::Fail),
            "AA contrast failure must emit a Fail finding"
        );
    }
}
