//! Composable material definitions, built-in engine presets, project queries,
//! and Rust code emission for Lumina Builder.
//!
//! Named materials live in [`Project::materials`] and are referenced by widgets
//! through [`NodeStyle::material`] (`MaterialRef`). Every material wraps
//! lumina's canonical [`MaterialConfig`] so there is no duplicate schema to
//! keep in sync with the engine.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use lumina::{
    BackdropConfig, BlendSpace, BlurAlgorithm, BlurRamp, Color, ColorScheme, DisplacementShape,
    GlassVariant, LightingMode, Material, MaterialBorder, MaterialConfig, Shadow, ShadowMode,
    SurfaceEffect, VibrancyBlendMode,
};
use serde::{Deserialize, Serialize};

use crate::description::{NodeId, Project, WidgetNode};

// =============================================================================
// Built-In Presets
// =============================================================================

/// Grouping for built-in engine material presets in the Materials browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialPresetCategory {
    /// Frosted, measured, and refractive glass surfaces.
    Glass,
    /// Stylized metallic, holographic, and emissive surfaces.
    Specialty,
    /// Task-specific surfaces for modals, touch controls, and live indicators.
    Functional,
}

impl MaterialPresetCategory {
    /// All preset categories in display order.
    pub const ALL: &'static [Self] = &[Self::Glass, Self::Specialty, Self::Functional];

    /// Display heading for this category.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Glass => "Glass",
            Self::Specialty => "Specialty",
            Self::Functional => "Functional",
        }
    }
}

/// Built-in material presets provided by the Lumina engine.
///
/// Presets are read-only starting points. Scheme-aware presets (`Glass*`)
/// follow the project's [`AppTheme`](crate::description::AppTheme) light/dark
/// color scheme automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPreset {
    // ── Glass ───────────────────────────────────────────────────────────
    /// Measured heavy frosted glass (panels, sidebars, cards).
    GlassRegular,
    /// Measured light clear glass (toolbars, tab bars).
    GlassClear,
    /// Measured menu/popover glass with interior rim.
    GlassMenu,
    /// Measured tooltip glass with rim and soft halo.
    GlassTooltip,
    /// Apple-style light frosted glass backdrop.
    FrostedGlass,
    /// Dark vibrant translucent backdrop.
    VibrantDark,
    /// Subtle ultra-thin backdrop.
    UltraThin,
    /// Heavy, more opaque backdrop.
    Thick,
    /// Refractive convex-lens liquid glass with cursor lighting and caustic shadow.
    LiquidGlass,
    /// Optical glass with stronger convex lens refraction.
    LiquidGlassLens,
    /// Minimal frosted glass with subtle bevel for compact controls.
    LiquidGlassSubtle,

    // ── Specialty ───────────────────────────────────────────────────────
    /// Sci-fi holographic shimmer with animated rim lighting.
    Holographic,
    /// Brushed aluminum with tight specular highlight and cursor response.
    MachinedMetal,
    /// Polished metallic title bar with subtle backdrop blur.
    ChromeBar,
    /// Animated pulsing force-field glow.
    EnergyField,
    /// Sunken recessed display behind protective glass.
    RecessedDisplay,

    // ── Functional ──────────────────────────────────────────────────────
    /// Strong backdrop blur and depth bevel for modal dialogs.
    ModalPanel,
    /// Cursor-responsive tactile surface for interactive controls.
    TouchSurface,
    /// Subtle animated highlight for live streaming indicators.
    LiveData,
}

impl MaterialPreset {
    /// All built-in presets in display order.
    pub const ALL: &'static [Self] = &[
        Self::GlassRegular,
        Self::GlassClear,
        Self::GlassMenu,
        Self::GlassTooltip,
        Self::FrostedGlass,
        Self::VibrantDark,
        Self::UltraThin,
        Self::Thick,
        Self::LiquidGlass,
        Self::LiquidGlassLens,
        Self::LiquidGlassSubtle,
        Self::Holographic,
        Self::MachinedMetal,
        Self::ChromeBar,
        Self::EnergyField,
        Self::RecessedDisplay,
        Self::ModalPanel,
        Self::TouchSurface,
        Self::LiveData,
    ];

    /// Human-readable display name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::GlassRegular => "Glass Regular",
            Self::GlassClear => "Glass Clear",
            Self::GlassMenu => "Glass Menu",
            Self::GlassTooltip => "Glass Tooltip",
            Self::FrostedGlass => "Frosted Glass",
            Self::VibrantDark => "Vibrant Dark",
            Self::UltraThin => "Ultra Thin",
            Self::Thick => "Thick Glass",
            Self::LiquidGlass => "Liquid Glass",
            Self::LiquidGlassLens => "Liquid Glass Lens",
            Self::LiquidGlassSubtle => "Liquid Glass Subtle",
            Self::Holographic => "Holographic",
            Self::MachinedMetal => "Machined Metal",
            Self::ChromeBar => "Chrome Bar",
            Self::EnergyField => "Energy Field",
            Self::RecessedDisplay => "Recessed Display",
            Self::ModalPanel => "Modal Panel",
            Self::TouchSurface => "Touch Surface",
            Self::LiveData => "Live Data Indicator",
        }
    }

    /// Preset category for grouped browsing.
    pub const fn category(self) -> MaterialPresetCategory {
        match self {
            Self::GlassRegular
            | Self::GlassClear
            | Self::GlassMenu
            | Self::GlassTooltip
            | Self::FrostedGlass
            | Self::VibrantDark
            | Self::UltraThin
            | Self::Thick
            | Self::LiquidGlass
            | Self::LiquidGlassLens
            | Self::LiquidGlassSubtle => MaterialPresetCategory::Glass,
            Self::Holographic
            | Self::MachinedMetal
            | Self::ChromeBar
            | Self::EnergyField
            | Self::RecessedDisplay => MaterialPresetCategory::Specialty,
            Self::ModalPanel | Self::TouchSurface | Self::LiveData => {
                MaterialPresetCategory::Functional
            }
        }
    }

    /// Short description shown in tooltips or browser subtitles.
    pub const fn description(self) -> &'static str {
        match self {
            Self::GlassRegular => "Heavy frosted glass for panels, sidebars, and cards",
            Self::GlassClear => "Light frosting for toolbars and tab bars",
            Self::GlassMenu => "Menu and popover glass with bright inner rim",
            Self::GlassTooltip => "Translucent tooltip surface with soft halo",
            Self::FrostedGlass => "Bright vibrant frosted backdrop",
            Self::VibrantDark => "Dark translucent backdrop with high contrast",
            Self::UltraThin => "Subtle high-transparency frosted layer",
            Self::Thick => "Strong 40px blur for dense floating chrome",
            Self::LiquidGlass => "Refractive convex lens with cursor specular and caustic shadow",
            Self::LiquidGlassLens => "Pronounced optical lens magnification",
            Self::LiquidGlassSubtle => "Minimal glass with light bevel for compact controls",
            Self::Holographic => "Iridescent animated shimmer and cyan edge rim",
            Self::MachinedMetal => "Opaque brushed metal with tight specular highlight",
            Self::ChromeBar => "Polished header bar with subtle blur and top sheen",
            Self::EnergyField => "Pulsing animated energy border and rim glow",
            Self::RecessedDisplay => "Deep beveled recessed instrument panel",
            Self::ModalPanel => "Deep 40px blurred surface for dialogs and sheets",
            Self::TouchSurface => "Cursor-responsive tactile surface",
            Self::LiveData => "Animated specular sweep for live status indicators",
        }
    }

    /// Builds the live engine [`Material`] for this preset.
    pub fn to_material(self, scheme: ColorScheme) -> Material {
        match self {
            Self::GlassRegular => Material::glass(GlassVariant::Regular, scheme),
            Self::GlassClear => Material::glass(GlassVariant::Clear, scheme),
            Self::GlassMenu => Material::glass(GlassVariant::Menu, scheme),
            Self::GlassTooltip => Material::glass(GlassVariant::Tooltip, scheme),
            Self::FrostedGlass => Material::new().backdrop_blur(BackdropConfig::frosted_glass()),
            Self::VibrantDark => Material::new().backdrop_blur(BackdropConfig::vibrant_dark()),
            Self::UltraThin => Material::new().backdrop_blur(BackdropConfig::ultra_thin()),
            Self::Thick => Material::new().backdrop_blur(BackdropConfig::thick()),
            Self::LiquidGlass => Material::liquid_glass_v2(),
            Self::LiquidGlassLens => Material::liquid_glass_lens(),
            Self::LiquidGlassSubtle => Material::liquid_glass_subtle(),
            Self::Holographic => Material::holographic(),
            Self::MachinedMetal => Material::machined_metal(),
            Self::ChromeBar => Material::chrome_bar(),
            Self::EnergyField => Material::energy_field(),
            Self::RecessedDisplay => Material::recessed_display(),
            Self::ModalPanel => Material::modal_panel(),
            Self::TouchSurface => Material::touch_surface(),
            Self::LiveData => Material::live_data(),
        }
    }

    /// Converts this preset into its canonical [`MaterialConfig`].
    pub fn to_config(self, scheme: ColorScheme) -> MaterialConfig {
        self.to_material(scheme).to_config()
    }

    /// Creates a customizable [`MaterialDef`] seeded from this preset.
    pub fn to_def(self, scheme: ColorScheme) -> MaterialDef {
        MaterialDef {
            config: self.to_config(scheme),
            base_preset: Some(self),
        }
    }

    /// Idiomatic Rust constructor expression for this preset (used by codegen
    /// and "Copy Rust" when previewing an unedited preset).
    pub fn rust_expr(self, scheme: ColorScheme) -> String {
        let scheme_ident = match scheme {
            ColorScheme::Light => "ColorScheme::Light",
            ColorScheme::Dark => "ColorScheme::Dark",
        };
        match self {
            Self::GlassRegular => {
                format!("Material::glass(GlassVariant::Regular, {scheme_ident})")
            }
            Self::GlassClear => format!("Material::glass(GlassVariant::Clear, {scheme_ident})"),
            Self::GlassMenu => format!("Material::glass(GlassVariant::Menu, {scheme_ident})"),
            Self::GlassTooltip => {
                format!("Material::glass(GlassVariant::Tooltip, {scheme_ident})")
            }
            Self::FrostedGlass => {
                "Material::new().backdrop_blur(BackdropConfig::frosted_glass())".to_string()
            }
            Self::VibrantDark => {
                "Material::new().backdrop_blur(BackdropConfig::vibrant_dark())".to_string()
            }
            Self::UltraThin => {
                "Material::new().backdrop_blur(BackdropConfig::ultra_thin())".to_string()
            }
            Self::Thick => "Material::new().backdrop_blur(BackdropConfig::thick())".to_string(),
            Self::LiquidGlass => "Material::liquid_glass_v2()".to_string(),
            Self::LiquidGlassLens => "Material::liquid_glass_lens()".to_string(),
            Self::LiquidGlassSubtle => "Material::liquid_glass_subtle()".to_string(),
            Self::Holographic => "Material::holographic()".to_string(),
            Self::MachinedMetal => "Material::machined_metal()".to_string(),
            Self::ChromeBar => "Material::chrome_bar()".to_string(),
            Self::EnergyField => "Material::energy_field()".to_string(),
            Self::RecessedDisplay => "Material::recessed_display()".to_string(),
            Self::ModalPanel => "Material::modal_panel()".to_string(),
            Self::TouchSurface => "Material::touch_surface()".to_string(),
            Self::LiveData => "Material::live_data()".to_string(),
        }
    }
}

// =============================================================================
// Serializable Material Definition & Reference
// =============================================================================

/// A named or inline material stored in a `.lumina` project file.
///
/// Wraps lumina's canonical [`MaterialConfig`] and optionally records which
/// built-in preset the material was forked from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialDef {
    /// Canonical serializable material configuration from `lumina`.
    #[serde(default)]
    pub config: MaterialConfig,

    /// Built-in engine preset this material started from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_preset: Option<MaterialPreset>,
}

impl MaterialDef {
    /// Builds the live engine [`Material`].
    pub fn to_material(&self) -> Material {
        self.config.to_material()
    }
}

/// How a widget's [`NodeStyle`](crate::description::NodeStyle) binds to a material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum MaterialRef {
    /// References a reusable named material in `Project::materials`.
    Named(String),
    /// References a read-only built-in engine preset.
    Preset(MaterialPreset),
    /// Owns a one-off inline material directly on this widget.
    Inline(Box<MaterialDef>),
}

impl MaterialRef {
    /// Resolves this reference to a live engine [`Material`].
    ///
    /// Returns `None` only when `Named(name)` points to a material that no
    /// longer exists in `materials`.
    pub fn resolve(
        &self,
        materials: &BTreeMap<String, MaterialDef>,
        scheme: ColorScheme,
    ) -> Option<Material> {
        match self {
            Self::Named(name) => materials.get(name).map(MaterialDef::to_material),
            Self::Preset(preset) => Some(preset.to_material(scheme)),
            Self::Inline(def) => Some(def.to_material()),
        }
    }

    /// Resolves this reference to its [`MaterialConfig`].
    pub fn resolve_config(
        &self,
        materials: &BTreeMap<String, MaterialDef>,
        scheme: ColorScheme,
    ) -> Option<MaterialConfig> {
        match self {
            Self::Named(name) => materials.get(name).map(|def| def.config.clone()),
            Self::Preset(preset) => Some(preset.to_config(scheme)),
            Self::Inline(def) => Some(def.config.clone()),
        }
    }
}

// =============================================================================
// Project Helpers
// =============================================================================

/// One widget reference to a named project material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialUsage {
    /// Index of the screen containing the widget.
    pub screen_idx: usize,
    /// Display name of that screen.
    pub screen_name: String,
    /// Node ID of the widget using the material.
    pub node_id: NodeId,
    /// Display name of that widget.
    pub node_name: String,
}

/// Generates a unique material name in `existing` derived from `base`.
///
/// Returns `base` verbatim if unused, otherwise `"{base} 2"`, `"{base} 3"`, …
pub fn unique_material_name(existing: &BTreeMap<String, MaterialDef>, base: &str) -> String {
    let trimmed = base.trim();
    let stem = if trimmed.is_empty() {
        "Material"
    } else {
        trimmed
    };
    if !existing.contains_key(stem) {
        return stem.to_string();
    }
    let mut n = 2_u32;
    loop {
        let candidate = format!("{stem} {n}");
        if !existing.contains_key(&candidate) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

/// Finds every widget across all screens referencing the named material `name`.
pub fn material_usages(project: &Project, name: &str) -> Vec<MaterialUsage> {
    fn walk(
        node: &WidgetNode,
        screen_idx: usize,
        screen_name: &str,
        target: &str,
        out: &mut Vec<MaterialUsage>,
    ) {
        if let Some(MaterialRef::Named(n)) = &node.style.material
            && n == target
        {
            out.push(MaterialUsage {
                screen_idx,
                screen_name: screen_name.to_string(),
                node_id: node.id.clone(),
                node_name: node.display_name().to_string(),
            });
        }
        for child in &node.children {
            walk(child, screen_idx, screen_name, target, out);
        }
    }

    let mut out = Vec::new();
    for (idx, screen) in project.screens.iter().enumerate() {
        walk(&screen.root, idx, &screen.name, name, &mut out);
    }
    out
}

/// Renames a material in `project.materials` and rewrites every
/// `MaterialRef::Named(old_name)` across all screens to `new_name`.
///
/// Returns `false` if `old_name` does not exist, `new_name` is empty/whitespace,
/// or `new_name` already exists (other than a no-op rename to itself).
pub fn rename_material(project: &mut Project, old_name: &str, new_name: &str) -> bool {
    let new_name = new_name.trim();
    if new_name.is_empty() || old_name == new_name {
        return false;
    }
    if !project.materials.contains_key(old_name) || project.materials.contains_key(new_name) {
        return false;
    }
    let Some(def) = project.materials.remove(old_name) else {
        return false;
    };
    project.materials.insert(new_name.to_string(), def);

    fn rewrite(node: &mut WidgetNode, old_name: &str, new_name: &str) {
        if let Some(MaterialRef::Named(ref mut n)) = node.style.material
            && n == old_name
        {
            *n = new_name.to_string();
        }
        for child in &mut node.children {
            rewrite(child, old_name, new_name);
        }
    }

    for screen in &mut project.screens {
        rewrite(&mut screen.root, old_name, new_name);
    }
    true
}

/// Removes a named material from `project.materials` and clears any widget
/// references to it so no dangling `MaterialRef::Named` survives.
///
/// Returns the number of widget references cleared.
pub fn delete_material(project: &mut Project, name: &str) -> usize {
    if project.materials.remove(name).is_none() {
        return 0;
    }

    fn clear_refs(node: &mut WidgetNode, target: &str) -> usize {
        let mut count = 0;
        if let Some(MaterialRef::Named(n)) = &node.style.material
            && n == target
        {
            node.style.material = None;
            count += 1;
        }
        for child in &mut node.children {
            count += clear_refs(child, target);
        }
        count
    }

    project
        .screens
        .iter_mut()
        .map(|s| clear_refs(&mut s.root, name))
        .sum()
}

// =============================================================================
// Rust Snippet / Codegen Emitter
// =============================================================================

/// Formats a floating-point literal cleanly for Rust output (always includes a
/// decimal point, trims trailing zeros without leaving `"1."`).
pub fn fmt_f32(v: f32) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    let rounded = (f64::from(v) * 1000.0).round() / 1000.0;
    let s = format!("{rounded:.3}");
    let trimmed = s.trim_end_matches('0');
    if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    }
}

/// Formats a [`Color`] as a readable Rust expression (`Color::TRANSPARENT`,
/// `Color::WHITE`, `Color::BLACK`, `Color::srgba(...)` when in SDR gamut, or
/// `Color::linear(...)` when HDR).
pub fn fmt_color(color: Color) -> String {
    if color.a == 0.0 && color.r == 0.0 && color.g == 0.0 && color.b == 0.0 {
        return "Color::TRANSPARENT".to_string();
    }
    if color.r == 1.0 && color.g == 1.0 && color.b == 1.0 && color.a == 1.0 {
        return "Color::WHITE".to_string();
    }
    if color.r == 0.0 && color.g == 0.0 && color.b == 0.0 && color.a == 1.0 {
        return "Color::BLACK".to_string();
    }
    let is_sdr = (0.0..=1.0).contains(&color.r)
        && (0.0..=1.0).contains(&color.g)
        && (0.0..=1.0).contains(&color.b);
    if is_sdr {
        let [sr, sg, sb, sa] = color.to_srgba();
        if (sr - 1.0).abs() < 0.001 && (sg - 1.0).abs() < 0.001 && (sb - 1.0).abs() < 0.001 {
            return format!("Color::WHITE.with_alpha({})", fmt_f32(sa));
        }
        if sr.abs() < 0.001 && sg.abs() < 0.001 && sb.abs() < 0.001 {
            return format!("Color::BLACK.with_alpha({})", fmt_f32(sa));
        }
        if (sa - 1.0).abs() < 0.001 {
            format!(
                "Color::srgb({}, {}, {})",
                fmt_f32(sr),
                fmt_f32(sg),
                fmt_f32(sb)
            )
        } else {
            format!(
                "Color::srgba({}, {}, {}, {})",
                fmt_f32(sr),
                fmt_f32(sg),
                fmt_f32(sb),
                fmt_f32(sa)
            )
        }
    } else {
        format!(
            "Color::linear({}, {}, {}, {})",
            fmt_f32(color.r),
            fmt_f32(color.g),
            fmt_f32(color.b),
            fmt_f32(color.a)
        )
    }
}

/// Emits a standalone Rust expression constructing a [`Material`] matching
/// `config`.
///
/// Used both by the Materials view's **"Copy Rust"** action and by `ui.rs`
/// code generation so the two outputs never diverge.
pub fn emit_material_expr(config: &MaterialConfig) -> String {
    let default = MaterialConfig::default();
    let mut lines: Vec<String> = Vec::new();

    if let Some(bc) = config.backdrop {
        let bc_code = emit_backdrop_block(&bc);
        lines.push(format!(".backdrop_blur({bc_code})"));
    }

    if (config.corner_smoothing - default.corner_smoothing).abs() > 1e-4 {
        // Put corner_smoothing first so lens displacement gets smooth normals
        // without triggering the runtime warning.
        lines.insert(
            0,
            format!(".corner_smoothing({})", fmt_f32(config.corner_smoothing)),
        );
    }

    if config.specular_intensity > 1e-4 {
        lines.push(format!(
            ".specular({}, {})",
            fmt_f32(config.specular_intensity),
            fmt_f32(config.specular_power)
        ));
    }
    if config.fresnel_intensity > 1e-4 {
        lines.push(format!(".fresnel({})", fmt_f32(config.fresnel_intensity)));
    }
    if (config.light_position[0] - default.light_position[0]).abs() > 1e-4
        || (config.light_position[1] - default.light_position[1]).abs() > 1e-4
    {
        lines.push(format!(
            ".light_position({}, {})",
            fmt_f32(config.light_position[0]),
            fmt_f32(config.light_position[1])
        ));
    }
    if config.lighting_mode != LightingMode::Static || config.lighting_strength > 1e-4 {
        let mode = match config.lighting_mode {
            LightingMode::Static => "LightingMode::Static",
            LightingMode::Cursor => "LightingMode::Cursor",
            LightingMode::Animated => "LightingMode::Animated",
        };
        lines.push(format!(
            ".dynamic_lighting({mode}, {})",
            fmt_f32(config.lighting_strength)
        ));
    }

    if config.surface_effect_intensity > 1e-4 {
        let effect = match config.surface_effect {
            SurfaceEffect::Static => "SurfaceEffect::Static",
            SurfaceEffect::Shimmer => "SurfaceEffect::Shimmer",
            SurfaceEffect::Pulse => "SurfaceEffect::Pulse",
            SurfaceEffect::Ripple => "SurfaceEffect::Ripple",
        };
        lines.push(format!(
            ".surface_effect({effect}, {})",
            fmt_f32(config.surface_effect_intensity)
        ));
        if (config.surface_effect_chromatic - default.surface_effect_chromatic).abs() > 1e-4 {
            lines.push(format!(
                ".surface_effect_chromatic({})",
                fmt_f32(config.surface_effect_chromatic)
            ));
        }
        if (config.surface_effect_speed - default.surface_effect_speed).abs() > 1e-4 {
            lines.push(format!(
                ".surface_effect_speed({})",
                fmt_f32(config.surface_effect_speed)
            ));
        }
    }

    if config.bevel_intensity > 1e-4 {
        lines.push(format!(
            ".bevel({}, {})",
            fmt_f32(config.bevel_intensity),
            fmt_f32(config.bevel_spread)
        ));
        if config.bevel_color != default.bevel_color {
            lines.push(format!(".bevel_color({})", fmt_color(config.bevel_color)));
        }
    }

    if let Some(border) = config.border
        && !border.is_empty()
    {
        emit_border_calls(&border, &mut lines);
    }

    if !config.shadows.is_empty() {
        emit_shadow_calls(&config.shadows, &mut lines);
    }
    if let ShadowMode::Caustic {
        saturation_boost,
        brightness_boost,
    } = config.shadow_mode
    {
        lines.push(format!(
            ".shadow_mode(ShadowMode::Caustic {{ saturation_boost: {}, brightness_boost: {} }})",
            fmt_f32(saturation_boost),
            fmt_f32(brightness_boost)
        ));
    }

    if lines.is_empty() {
        return "Material::new()".to_string();
    }

    let mut out = String::from("Material::new()");
    for call in lines {
        let _ = write!(out, "\n    {call}");
    }
    out
}

fn emit_backdrop_block(bc: &BackdropConfig) -> String {
    let def = BackdropConfig::default();
    let mut chain = String::from("BackdropConfig::default()");
    let mut assignments: Vec<String> = Vec::new();

    if (bc.blur_radius - def.blur_radius).abs() > 1e-4 {
        let _ = write!(chain, ".blur_radius({})", fmt_f32(bc.blur_radius));
    }
    if bc.algorithm != def.algorithm {
        let alg = match bc.algorithm {
            BlurAlgorithm::Gaussian => "BlurAlgorithm::Gaussian",
            BlurAlgorithm::Kawase => "BlurAlgorithm::Kawase",
            BlurAlgorithm::DualFilter => "BlurAlgorithm::DualFilter",
        };
        let _ = write!(chain, ".algorithm({alg})");
    }
    if (bc.vibrancy - def.vibrancy).abs() > 1e-4 {
        let _ = write!(chain, ".vibrancy({})", fmt_f32(bc.vibrancy));
    }
    if (bc.brightness - def.brightness).abs() > 1e-4 {
        let _ = write!(chain, ".brightness({})", fmt_f32(bc.brightness));
    }
    if (bc.noise_intensity - def.noise_intensity).abs() > 1e-4 {
        let _ = write!(chain, ".noise_intensity({})", fmt_f32(bc.noise_intensity));
    }
    if bc.blue_noise {
        chain.push_str(".with_blue_noise(true)");
    }
    if bc.filter_space != def.filter_space {
        let fs = match bc.filter_space {
            BlendSpace::Linear => "BlendSpace::Linear",
            BlendSpace::Srgb => "BlendSpace::Srgb",
        };
        let _ = write!(chain, ".filter_space({fs})");
    }
    if let Some(ramp) = bc.ramp {
        match ramp {
            BlurRamp::Linear { from, to } => {
                let _ = write!(
                    chain,
                    ".ramp(BlurRamp::linear([{}, {}], [{}, {}]))",
                    fmt_f32(from[0]),
                    fmt_f32(from[1]),
                    fmt_f32(to[0]),
                    fmt_f32(to[1])
                );
            }
            BlurRamp::Radial {
                center,
                inner,
                outer,
            } => {
                let _ = write!(
                    chain,
                    ".ramp(BlurRamp::radial([{}, {}], {}, {}))",
                    fmt_f32(center[0]),
                    fmt_f32(center[1]),
                    fmt_f32(inner),
                    fmt_f32(outer)
                );
            }
        }
    }
    if let Some(color) = bc.solid_fallback_color {
        let _ = write!(chain, ".with_solid_fallback({})", fmt_color(color));
    }
    if bc.rim_width > 1e-4 {
        let _ = write!(
            chain,
            ".rim({}, {}, {})",
            fmt_f32(bc.rim_width),
            fmt_color(bc.rim_fill_color),
            fmt_f32(bc.rim_brightness)
        );
    }

    let shape = DisplacementShape::from_u32(bc.displacement_shape);
    if shape == DisplacementShape::EdgeBand
        && (bc.displacement_edge_pull > 1e-4 || bc.displacement_edge_width > 1e-4)
    {
        let _ = write!(
            chain,
            ".edge_band({}, {})",
            fmt_f32(bc.displacement_edge_pull),
            fmt_f32(bc.displacement_edge_width)
        );
    } else if shape != DisplacementShape::None {
        let shape_name = match shape {
            DisplacementShape::None => "DisplacementShape::None",
            DisplacementShape::ConvexLens => "DisplacementShape::ConvexLens",
            DisplacementShape::ConcaveLens => "DisplacementShape::ConcaveLens",
            DisplacementShape::Ripple => "DisplacementShape::Ripple",
            DisplacementShape::HeatHaze => "DisplacementShape::HeatHaze",
            DisplacementShape::Swirl => "DisplacementShape::Swirl",
            DisplacementShape::EdgeBand => "DisplacementShape::EdgeBand",
        };
        assignments.push(format!("b.displacement_shape = {shape_name} as u32;"));
        if bc.displacement_strength.abs() > 1e-4 {
            assignments.push(format!(
                "b.displacement_strength = {};",
                fmt_f32(bc.displacement_strength)
            ));
        }
        if bc.displacement_edge_strength.abs() > 1e-4 {
            assignments.push(format!(
                "b.displacement_edge_strength = {};",
                fmt_f32(bc.displacement_edge_strength)
            ));
        }
        if (bc.displacement_ior - def.displacement_ior).abs() > 1e-4 {
            assignments.push(format!(
                "b.displacement_ior = {};",
                fmt_f32(bc.displacement_ior)
            ));
        }
    }

    if (bc.effect_strength - def.effect_strength).abs() > 1e-4 {
        assignments.push(format!(
            "b.effect_strength = {};",
            fmt_f32(bc.effect_strength)
        ));
    }
    if !bc.noise_stable {
        assignments.push("b.noise_stable = false;".to_string());
    }
    if bc.layer != 0 {
        assignments.push(format!("b.layer = {};", bc.layer));
    }
    if bc.reduced_transparency {
        assignments.push("b.reduced_transparency = true;".to_string());
    }
    if (bc.capture_scale - def.capture_scale).abs() > 1e-4 && bc.ramp.is_none() {
        assignments.push(format!("b.capture_scale = {};", fmt_f32(bc.capture_scale)));
    }
    if bc.glass_fill_color != def.glass_fill_color {
        assignments.push(format!(
            "b.glass_fill_color = {};",
            fmt_color(bc.glass_fill_color)
        ));
    }
    if bc.tint != def.tint {
        assignments.push(format!("b.tint = {};", fmt_color(bc.tint)));
    }
    if let Some(adaptive) = bc.adaptive {
        let mode = match adaptive.blend_mode {
            VibrancyBlendMode::Auto => "VibrancyBlendMode::Auto",
            VibrancyBlendMode::Lighten => "VibrancyBlendMode::Lighten",
            VibrancyBlendMode::Darken => "VibrancyBlendMode::Darken",
            VibrancyBlendMode::Overlay => "VibrancyBlendMode::Overlay",
            VibrancyBlendMode::SoftLight => "VibrancyBlendMode::SoftLight",
        };
        assignments.push(format!(
            "b.adaptive = Some(AdaptiveVibrancyConfig {{ sample_radius: {}, vibrancy_boost: {}, border_blend: {}, temporal_blend: {}, blend_mode: {mode} }});",
            fmt_f32(adaptive.sample_radius),
            fmt_f32(adaptive.vibrancy_boost),
            fmt_f32(adaptive.border_blend),
            fmt_f32(adaptive.temporal_blend),
        ));
    }

    if assignments.is_empty() {
        chain
    } else {
        let mut block = format!("{{\n        let mut b = {chain};\n");
        for line in assignments {
            let _ = writeln!(block, "        {line}");
        }
        block.push_str("        b\n    }");
        block
    }
}

fn emit_border_calls(border: &MaterialBorder, out: &mut Vec<String>) {
    let uniform_w = border
        .widths
        .iter()
        .all(|&w| (w - border.widths[0]).abs() < 1e-4);
    let uniform_c = border.colors.iter().all(|&c| c == border.colors[0]);
    if uniform_w && uniform_c {
        out.push(format!(
            ".border({}, {})",
            fmt_f32(border.widths[0]),
            fmt_color(border.colors[0])
        ));
        return;
    }
    let edges = [
        ("border_top", border.widths[0], border.colors[0]),
        ("border_right", border.widths[1], border.colors[1]),
        ("border_bottom", border.widths[2], border.colors[2]),
        ("border_left", border.widths[3], border.colors[3]),
    ];
    for (method, w, c) in edges {
        if w > 0.0 {
            out.push(format!(".{method}({}, {})", fmt_f32(w), fmt_color(c)));
        }
    }
}

fn emit_shadow_calls(shadows: &[Shadow], out: &mut Vec<String>) {
    if shadows.len() == 1 && !shadows[0].inset && shadows[0].spread.abs() < 1e-4 {
        let s = shadows[0];
        out.push(format!(
            ".shadow({}, {}, [{}, {}])",
            fmt_f32(s.blur),
            fmt_color(s.color),
            fmt_f32(s.offset[0]),
            fmt_f32(s.offset[1])
        ));
        return;
    }
    let items: Vec<String> = shadows
        .iter()
        .map(|s| {
            format!(
                "Shadow {{ offset: [{}, {}], blur: {}, spread: {}, color: {}, inset: {} }}",
                fmt_f32(s.offset[0]),
                fmt_f32(s.offset[1]),
                fmt_f32(s.blur),
                fmt_f32(s.spread),
                fmt_color(s.color),
                s.inset
            )
        })
        .collect();
    out.push(format!(".box_shadow(vec![{}])", items.join(", ")));
}

/// Emits a standalone Rust snippet for the Materials view's "Copy Rust" button.
///
/// Includes a brief comment naming the material (or preset) and the exact
/// `Material` builder expression.
pub fn emit_copy_rust_snippet(
    title: &str,
    config: &MaterialConfig,
    preset: Option<MaterialPreset>,
    scheme: ColorScheme,
) -> String {
    let body = match preset {
        Some(p) if p.to_config(scheme) == *config => p.rust_expr(scheme),
        _ => emit_material_expr(config),
    };
    format!("// {title}\n{body}\n")
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{NodeStyle, Screen, Widget};

    #[test]
    fn all_presets_roundtrip_config_and_emit_rust() {
        for &preset in MaterialPreset::ALL {
            for scheme in [ColorScheme::Light, ColorScheme::Dark] {
                let mat = preset.to_material(scheme);
                let cfg = preset.to_config(scheme);
                assert_eq!(Material::from_config(&cfg), mat, "preset {:?}", preset);
                let expr = emit_material_expr(&cfg);
                assert!(
                    expr.starts_with("Material::new()"),
                    "unexpected expr for {:?}: {expr}",
                    preset
                );
                let preset_expr = preset.rust_expr(scheme);
                assert!(preset_expr.starts_with("Material::"));
            }
        }
    }

    #[test]
    fn material_def_and_ref_roundtrip_json() {
        let def = MaterialPreset::LiquidGlass.to_def(ColorScheme::Dark);
        let json = serde_json::to_string(&def).unwrap();
        let back: MaterialDef = serde_json::from_str(&json).unwrap();
        assert_eq!(back, def);

        let refs = [
            MaterialRef::Named("Frosted Sidebar".to_string()),
            MaterialRef::Preset(MaterialPreset::GlassRegular),
            MaterialRef::Inline(Box::new(def)),
        ];
        for r in refs {
            let s = serde_json::to_string(&r).unwrap();
            let decoded: MaterialRef = serde_json::from_str(&s).unwrap();
            assert_eq!(decoded, r);
        }
    }

    #[test]
    fn unique_material_name_increments_cleanly() {
        let mut map = BTreeMap::new();
        assert_eq!(unique_material_name(&map, "Sidebar Glass"), "Sidebar Glass");
        map.insert("Sidebar Glass".to_string(), MaterialDef::default());
        assert_eq!(
            unique_material_name(&map, "Sidebar Glass"),
            "Sidebar Glass 2"
        );
        map.insert("Sidebar Glass 2".to_string(), MaterialDef::default());
        assert_eq!(
            unique_material_name(&map, "Sidebar Glass"),
            "Sidebar Glass 3"
        );
    }

    #[test]
    fn rename_and_delete_update_all_screen_references() {
        let mut project = Project::new("Test");
        project.materials.insert(
            "Card Glass".to_string(),
            MaterialPreset::FrostedGlass.to_def(ColorScheme::Light),
        );
        let mut card = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Hero Card")
            .with_style(NodeStyle {
                material: Some(MaterialRef::Named("Card Glass".to_string())),
                ..Default::default()
            });
        card.children.push(
            WidgetNode::new(Widget::Label {
                text: "Hi".to_string(),
            })
            .with_style(NodeStyle {
                material: Some(MaterialRef::Named("Card Glass".to_string())),
                ..Default::default()
            }),
        );
        project.screens[0].root.children.push(card);
        project.screens.push(Screen::new("Settings"));

        assert_eq!(material_usages(&project, "Card Glass").len(), 2);

        assert!(rename_material(&mut project, "Card Glass", "Hero Surface"));
        assert!(project.materials.contains_key("Hero Surface"));
        assert!(!project.materials.contains_key("Card Glass"));
        assert_eq!(material_usages(&project, "Hero Surface").len(), 2);

        let cleared = delete_material(&mut project, "Hero Surface");
        assert_eq!(cleared, 2);
        assert!(project.materials.is_empty());
        assert!(material_usages(&project, "Hero Surface").is_empty());
    }
}
