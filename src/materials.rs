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
    GlassVariant, LightingMode, Material, MaterialBorder, MaterialConfig, MaterialGradient,
    MaterialGradientKind, Shadow, ShadowMode, SurfaceEffect, VibrancyBlendMode,
};
use serde::{Deserialize, Serialize};

use crate::description::{NodeId, Project, WidgetNode};

// =============================================================================
// Built-In Presets
// =============================================================================

/// Grouping for built-in material presets in the Materials browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MaterialPresetCategory {
    /// Measured, refractive, progressive, and smoked translucent glass.
    Glass,
    /// Everyday opaque UI surfaces, cards, paper, and accent callouts.
    Surfaces,
    /// Physical metallic, anodized, recessed, and embossed hardware finishes.
    Hardware,
    /// Glowing, iridescent, and animated creative/gaming materials.
    Luminous,
    /// Non-convex optical refraction and animated liquid displacement.
    Optical,
}

impl MaterialPresetCategory {
    /// All preset categories in display order.
    pub const ALL: &'static [Self] = &[
        Self::Glass,
        Self::Surfaces,
        Self::Hardware,
        Self::Luminous,
        Self::Optical,
    ];

    /// Display heading for this category.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Glass => "Glass",
            Self::Surfaces => "Surfaces & Cards",
            Self::Hardware => "Metals & Tactile",
            Self::Luminous => "Luminous & Creative",
            Self::Optical => "Optical & Motion",
        }
    }
}

/// Built-in material presets provided in Lumina Builder's Materials gallery.
///
/// Presets are read-only starting points spanning five distinct material
/// families. Scheme-aware presets follow the project's
/// [`AppTheme`](crate::description::AppTheme) light/dark color scheme
/// automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialPreset {
    // ── Glass ───────────────────────────────────────────────────────────
    /// Measured heavy frosted glass (panels, sidebars, cards).
    GlassRegular,
    /// Measured light clear glass (toolbars, tab bars).
    GlassClear,
    /// Thick convex-lens refractive glass with cursor specular and caustic shadow.
    RefractiveLens,
    /// Linear progressive blur fade from frosted top edge to clear bottom.
    ProgressiveFrost,
    /// Deep smoked dark glass with blue-noise frost grain and grounded shadow.
    SmokedGlass,

    // ── Surfaces & Cards ────────────────────────────────────────────────
    /// Everyday elevated UI card with subtle sheen and two-layer elevation shadow.
    ElevatedCard,
    /// Warm tactile editorial matte surface with zero gloss and weighted bottom edge.
    MattePaper,
    /// Tinted callout panel with a prominent left accent border.
    AccentCallout,

    // ── Metals & Tactile ────────────────────────────────────────────────
    /// Diagonal brushed aluminum sheen with top-lit machined bezel and cursor light.
    BrushedMetal,
    /// Satin space-black anodized aluminum with razor top highlight.
    AnodizedDark,
    /// Sunken instrument well with deep inset shadow and glass cover reflection.
    RecessedDisplay,
    /// Soft embossed tactile surface with dual opposing light/dark shadows.
    SoftEmbossed,

    // ── Luminous & Creative ─────────────────────────────────────────────
    /// Dark cyberpunk surface with vivid neon cyan border and outer/inner glow.
    NeonGlow,
    /// Iridescent animated shimmer foil with diagonal sheen and Fresnel rim.
    HolographicFoil,
    /// Translucent electric energy field with radial pulse and glowing rim.
    EnergyShield,

    // ── Optical & Motion ────────────────────────────────────────────────
    /// Animated water refraction with concentric ripples and caustic overlay.
    LiquidRipple,
    /// Concave wide-angle optical lens with center minification and recessed rim.
    ConcaveLens,
}

impl MaterialPreset {
    /// All built-in presets in display order.
    pub const ALL: &'static [Self] = &[
        Self::GlassRegular,
        Self::GlassClear,
        Self::RefractiveLens,
        Self::ProgressiveFrost,
        Self::SmokedGlass,
        Self::ElevatedCard,
        Self::MattePaper,
        Self::AccentCallout,
        Self::BrushedMetal,
        Self::AnodizedDark,
        Self::RecessedDisplay,
        Self::SoftEmbossed,
        Self::NeonGlow,
        Self::HolographicFoil,
        Self::EnergyShield,
        Self::LiquidRipple,
        Self::ConcaveLens,
    ];

    /// Human-readable display name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::GlassRegular => "Glass Regular",
            Self::GlassClear => "Glass Clear",
            Self::RefractiveLens => "Refractive Lens",
            Self::ProgressiveFrost => "Progressive Frost",
            Self::SmokedGlass => "Smoked Glass",
            Self::ElevatedCard => "Elevated Card",
            Self::MattePaper => "Matte Paper",
            Self::AccentCallout => "Accent Callout",
            Self::BrushedMetal => "Brushed Metal",
            Self::AnodizedDark => "Anodized Dark",
            Self::RecessedDisplay => "Recessed Display",
            Self::SoftEmbossed => "Soft Embossed",
            Self::NeonGlow => "Neon Glow",
            Self::HolographicFoil => "Holographic Foil",
            Self::EnergyShield => "Energy Shield",
            Self::LiquidRipple => "Liquid Ripple",
            Self::ConcaveLens => "Concave Lens",
        }
    }

    /// Preset category for grouped browsing.
    pub const fn category(self) -> MaterialPresetCategory {
        match self {
            Self::GlassRegular
            | Self::GlassClear
            | Self::RefractiveLens
            | Self::ProgressiveFrost
            | Self::SmokedGlass => MaterialPresetCategory::Glass,
            Self::ElevatedCard | Self::MattePaper | Self::AccentCallout => {
                MaterialPresetCategory::Surfaces
            }
            Self::BrushedMetal
            | Self::AnodizedDark
            | Self::RecessedDisplay
            | Self::SoftEmbossed => MaterialPresetCategory::Hardware,
            Self::NeonGlow | Self::HolographicFoil | Self::EnergyShield => {
                MaterialPresetCategory::Luminous
            }
            Self::LiquidRipple | Self::ConcaveLens => MaterialPresetCategory::Optical,
        }
    }

    /// Short description shown in tooltips and preview subtitles.
    pub const fn description(self) -> &'static str {
        match self {
            Self::GlassRegular => "Measured heavy frosted glass for panels, sidebars, and cards",
            Self::GlassClear => "Measured light frosting for toolbars and floating bars",
            Self::RefractiveLens => "Convex optical lens with cursor specular and caustic shadow",
            Self::ProgressiveFrost => "Smooth top-to-bottom blur fade for overlays and headers",
            Self::SmokedGlass => "Deep tinted dark glass with blue-noise frost grain",
            Self::ElevatedCard => "Clean UI card with subtle sheen and layered elevation shadow",
            Self::MattePaper => "Warm matte surface with weighted bottom edge and zero gloss",
            Self::AccentCallout => "Tinted notice panel with 5px left accent border",
            Self::BrushedMetal => "Diagonal brushed aluminum sheen with top-lit machined bezel",
            Self::AnodizedDark => "Satin anodized charcoal metal with razor top edge highlight",
            Self::RecessedDisplay => {
                "Sunken instrument well with deep inset shadow and glass glint"
            }
            Self::SoftEmbossed => "Tactile raised squircle with dual light and dark cast shadows",
            Self::NeonGlow => "Midnight panel with vivid cyan rim and outer/inner neon bloom",
            Self::HolographicFoil => "Iridescent animated shimmer foil with violet-cyan sheen",
            Self::EnergyShield => "Pulsing translucent force field with high-Fresnel cyan edge",
            Self::LiquidRipple => "Animated water-ripple refraction with caustic surface shimmer",
            Self::ConcaveLens => "Wide-angle concave lens minification with cursor-lit rim",
        }
    }

    /// Builds the live engine [`Material`] for this preset.
    pub fn to_material(self, scheme: ColorScheme) -> Material {
        let dark = matches!(scheme, ColorScheme::Dark);
        match self {
            Self::GlassRegular => Material::glass(GlassVariant::Regular, scheme),
            Self::GlassClear => Material::glass(GlassVariant::Clear, scheme),
            Self::RefractiveLens => Material::refractive_glass(),
            Self::ProgressiveFrost => {
                let (top_tint, brightness, border) = if dark {
                    (
                        Color::srgba(0.06, 0.08, 0.14, 0.48),
                        -0.18,
                        Color::WHITE.with_alpha(0.16),
                    )
                } else {
                    (
                        Color::srgba(0.96, 0.98, 1.0, 0.42),
                        0.06,
                        Color::WHITE.with_alpha(0.45),
                    )
                };
                let backdrop = BackdropConfig::default()
                    .blur_radius(28.0)
                    .vibrancy(1.4)
                    .brightness(brightness)
                    .ramp(BlurRamp::linear([0.0, 1.0], [0.0, 0.0]));
                Material::new()
                    .backdrop_blur(backdrop)
                    .gradient(top_tint, Color::TRANSPARENT, 90.0)
                    .border_top(1.0, border)
            }
            Self::SmokedGlass => {
                let mut backdrop = BackdropConfig::default()
                    .blur_radius(32.0)
                    .vibrancy(1.45)
                    .brightness(-0.22)
                    .noise_intensity(0.035)
                    .with_blue_noise(true);
                backdrop.effect_strength = 0.92;
                backdrop.tint = Color::srgba(0.05, 0.08, 0.15, 0.56);
                Material::new()
                    .backdrop_blur(backdrop)
                    .specular(0.18, 20.0)
                    .light_position(0.5, 0.0)
                    .border(1.0, Color::WHITE.with_alpha(0.14))
                    .shadow(28.0, Color::BLACK.with_alpha(0.42), [0.0, 14.0])
            }
            Self::ElevatedCard => {
                if dark {
                    Material::new()
                        .gradient(
                            Color::srgb(0.175, 0.188, 0.218),
                            Color::srgb(0.125, 0.135, 0.160),
                            90.0,
                        )
                        .border(1.0, Color::WHITE.with_alpha(0.10))
                        .box_shadow(vec![
                            Shadow {
                                offset: [0.0, 1.0],
                                blur: 3.0,
                                spread: 0.0,
                                color: Color::BLACK.with_alpha(0.38),
                                inset: false,
                            },
                            Shadow {
                                offset: [0.0, 12.0],
                                blur: 28.0,
                                spread: 0.0,
                                color: Color::BLACK.with_alpha(0.45),
                                inset: false,
                            },
                        ])
                } else {
                    Material::new()
                        .gradient(
                            Color::srgb(1.0, 1.0, 1.0),
                            Color::srgb(0.962, 0.970, 0.986),
                            90.0,
                        )
                        .border(1.0, Color::BLACK.with_alpha(0.08))
                        .box_shadow(vec![
                            Shadow {
                                offset: [0.0, 1.0],
                                blur: 3.0,
                                spread: 0.0,
                                color: Color::BLACK.with_alpha(0.10),
                                inset: false,
                            },
                            Shadow {
                                offset: [0.0, 10.0],
                                blur: 24.0,
                                spread: 0.0,
                                color: Color::BLACK.with_alpha(0.12),
                                inset: false,
                            },
                        ])
                }
            }
            Self::MattePaper => {
                if dark {
                    Material::new()
                        .gradient(
                            Color::srgb(0.205, 0.194, 0.178),
                            Color::srgb(0.158, 0.149, 0.136),
                            135.0,
                        )
                        .border_top(1.0, Color::srgba(0.92, 0.88, 0.80, 0.12))
                        .border_right(1.0, Color::srgba(0.92, 0.88, 0.80, 0.10))
                        .border_bottom(2.0, Color::BLACK.with_alpha(0.55))
                        .border_left(1.0, Color::srgba(0.92, 0.88, 0.80, 0.10))
                        .shadow(10.0, Color::BLACK.with_alpha(0.32), [0.0, 4.0])
                } else {
                    Material::new()
                        .gradient(
                            Color::srgb(0.978, 0.962, 0.932),
                            Color::srgb(0.944, 0.922, 0.882),
                            135.0,
                        )
                        .border_top(1.0, Color::srgba(0.26, 0.21, 0.16, 0.14))
                        .border_right(1.0, Color::srgba(0.26, 0.21, 0.16, 0.16))
                        .border_bottom(2.0, Color::srgba(0.24, 0.19, 0.14, 0.24))
                        .border_left(1.0, Color::srgba(0.26, 0.21, 0.16, 0.16))
                        .shadow(8.0, Color::srgba(0.18, 0.14, 0.10, 0.14), [0.0, 3.0])
                }
            }
            Self::AccentCallout => {
                if dark {
                    Material::new()
                        .gradient(
                            Color::srgb(0.105, 0.135, 0.245),
                            Color::srgb(0.078, 0.102, 0.190),
                            90.0,
                        )
                        .border_top(1.0, Color::srgba(0.42, 0.56, 1.0, 0.24))
                        .border_right(1.0, Color::srgba(0.42, 0.56, 1.0, 0.24))
                        .border_bottom(1.0, Color::srgba(0.42, 0.56, 1.0, 0.24))
                        .border_left(5.0, Color::srgb(0.42, 0.56, 1.0))
                        .shadow(14.0, Color::BLACK.with_alpha(0.32), [0.0, 6.0])
                } else {
                    Material::new()
                        .gradient(
                            Color::srgb(0.946, 0.956, 1.0),
                            Color::srgb(0.910, 0.928, 0.992),
                            90.0,
                        )
                        .border_top(1.0, Color::srgba(0.26, 0.34, 0.96, 0.20))
                        .border_right(1.0, Color::srgba(0.26, 0.34, 0.96, 0.20))
                        .border_bottom(1.0, Color::srgba(0.26, 0.34, 0.96, 0.20))
                        .border_left(5.0, Color::srgb(0.26, 0.34, 0.96))
                        .shadow(12.0, Color::srgba(0.12, 0.16, 0.48, 0.12), [0.0, 4.0])
                }
            }
            Self::BrushedMetal => Material::new()
                .gradient(
                    Color::srgb(0.84, 0.865, 0.905),
                    Color::srgb(0.55, 0.585, 0.645),
                    135.0,
                )
                .specular(0.38, 36.0)
                .light_position(0.25, 0.1)
                .dynamic_lighting(LightingMode::Cursor, 0.25)
                .bevel(0.28, 8.0)
                .border_top(1.0, Color::WHITE.with_alpha(0.68))
                .border_left(1.0, Color::WHITE.with_alpha(0.38))
                .border_right(1.0, Color::BLACK.with_alpha(0.25))
                .border_bottom(1.0, Color::BLACK.with_alpha(0.42))
                .shadow(14.0, Color::BLACK.with_alpha(0.28), [0.0, 6.0]),
            Self::AnodizedDark => Material::new()
                .gradient(
                    Color::srgb(0.185, 0.195, 0.225),
                    Color::srgb(0.082, 0.088, 0.108),
                    160.0,
                )
                .specular(0.24, 24.0)
                .light_position(0.35, 0.08)
                .dynamic_lighting(LightingMode::Cursor, 0.35)
                .bevel(0.20, 8.0)
                .border_top(1.0, Color::WHITE.with_alpha(0.22))
                .border_right(1.0, Color::WHITE.with_alpha(0.07))
                .border_left(1.0, Color::WHITE.with_alpha(0.07))
                .border_bottom(1.0, Color::BLACK.with_alpha(0.65))
                .shadow(22.0, Color::BLACK.with_alpha(0.48), [0.0, 10.0]),
            Self::RecessedDisplay => Material::new()
                .gradient(
                    Color::srgb(0.055, 0.078, 0.102),
                    Color::srgb(0.092, 0.125, 0.160),
                    180.0,
                )
                .specular(0.18, 28.0)
                .light_position(0.35, 0.05)
                .bevel(0.32, 10.0)
                .bevel_color(Color::BLACK.with_alpha(0.70))
                .border(1.5, Color::srgb(0.22, 0.26, 0.32))
                .box_shadow(vec![
                    Shadow {
                        offset: [0.0, 4.0],
                        blur: 14.0,
                        spread: 2.0,
                        color: Color::BLACK.with_alpha(0.78),
                        inset: true,
                    },
                    Shadow {
                        offset: [0.0, -1.0],
                        blur: 2.0,
                        spread: 0.0,
                        color: Color::srgba(0.55, 0.80, 0.98, 0.24),
                        inset: true,
                    },
                ]),
            Self::SoftEmbossed => {
                if dark {
                    Material::new()
                        .corner_smoothing(0.6)
                        .gradient(
                            Color::srgb(0.21, 0.225, 0.26),
                            Color::srgb(0.155, 0.168, 0.198),
                            135.0,
                        )
                        .bevel(0.16, 12.0)
                        .box_shadow(vec![
                            Shadow {
                                offset: [-5.0, -5.0],
                                blur: 12.0,
                                spread: 0.0,
                                color: Color::srgba(0.38, 0.42, 0.52, 0.28),
                                inset: false,
                            },
                            Shadow {
                                offset: [7.0, 7.0],
                                blur: 18.0,
                                spread: 0.0,
                                color: Color::BLACK.with_alpha(0.62),
                                inset: false,
                            },
                            Shadow {
                                offset: [0.0, 1.0],
                                blur: 2.0,
                                spread: 0.0,
                                color: Color::WHITE.with_alpha(0.14),
                                inset: true,
                            },
                        ])
                } else {
                    Material::new()
                        .corner_smoothing(0.6)
                        .gradient(
                            Color::srgb(0.935, 0.948, 0.972),
                            Color::srgb(0.862, 0.882, 0.922),
                            135.0,
                        )
                        .bevel(0.18, 12.0)
                        .box_shadow(vec![
                            Shadow {
                                offset: [-6.0, -6.0],
                                blur: 14.0,
                                spread: 0.0,
                                color: Color::WHITE.with_alpha(0.82),
                                inset: false,
                            },
                            Shadow {
                                offset: [7.0, 7.0],
                                blur: 16.0,
                                spread: 0.0,
                                color: Color::srgba(0.42, 0.48, 0.62, 0.36),
                                inset: false,
                            },
                            Shadow {
                                offset: [0.0, 1.0],
                                blur: 2.0,
                                spread: 0.0,
                                color: Color::WHITE.with_alpha(0.55),
                                inset: true,
                            },
                        ])
                }
            }
            Self::NeonGlow => Material::new()
                .gradient(
                    Color::srgb(0.038, 0.058, 0.112),
                    Color::srgb(0.078, 0.032, 0.138),
                    135.0,
                )
                .specular(0.24, 16.0)
                .fresnel(0.85)
                .light_position(0.5, 0.15)
                .border(2.0, Color::srgb(0.0, 0.92, 1.0))
                .box_shadow(vec![
                    Shadow {
                        offset: [0.0, 0.0],
                        blur: 24.0,
                        spread: 1.0,
                        color: Color::srgba(0.0, 0.88, 1.0, 0.55),
                        inset: false,
                    },
                    Shadow {
                        offset: [0.0, 0.0],
                        blur: 14.0,
                        spread: 0.0,
                        color: Color::srgba(0.0, 0.88, 1.0, 0.35),
                        inset: true,
                    },
                ]),
            Self::HolographicFoil => Material::new()
                .gradient(
                    Color::srgba(0.30, 0.18, 0.58, 0.94),
                    Color::srgba(0.09, 0.45, 0.60, 0.94),
                    135.0,
                )
                .specular(0.45, 14.0)
                .fresnel(0.75)
                .light_position(0.4, 0.1)
                .dynamic_lighting(LightingMode::Animated, 0.55)
                .surface_effect(SurfaceEffect::Shimmer, 0.32)
                .surface_effect_chromatic(1.85)
                .surface_effect_speed(1.6)
                .border(1.5, Color::srgba(0.65, 0.86, 1.0, 0.68))
                .shadow(22.0, Color::srgba(0.44, 0.24, 0.96, 0.35), [0.0, 8.0]),
            Self::EnergyShield => {
                let mut backdrop = BackdropConfig::default()
                    .blur_radius(4.0)
                    .vibrancy(1.25)
                    .brightness(0.04);
                backdrop.tint = Color::srgba(0.04, 0.18, 0.34, 0.42);
                Material::new()
                    .backdrop_blur(backdrop)
                    .specular(0.45, 10.0)
                    .fresnel(0.9)
                    .light_position(0.5, 0.5)
                    .dynamic_lighting(LightingMode::Animated, 0.6)
                    .surface_effect(SurfaceEffect::Pulse, 0.30)
                    .surface_effect_chromatic(1.6)
                    .surface_effect_speed(1.2)
                    .border(2.0, Color::srgba(0.24, 0.82, 1.0, 0.88))
                    .box_shadow(vec![
                        Shadow {
                            offset: [0.0, 0.0],
                            blur: 20.0,
                            spread: 0.0,
                            color: Color::srgba(0.16, 0.74, 1.0, 0.48),
                            inset: false,
                        },
                        Shadow {
                            offset: [0.0, 0.0],
                            blur: 16.0,
                            spread: 0.0,
                            color: Color::srgba(0.20, 0.78, 1.0, 0.32),
                            inset: true,
                        },
                    ])
            }
            Self::LiquidRipple => {
                let mut backdrop = BackdropConfig::default()
                    .blur_radius(3.0)
                    .vibrancy(1.18)
                    .brightness(0.02);
                backdrop.displacement_shape = DisplacementShape::Ripple as u32;
                backdrop.displacement_strength = 0.08;
                backdrop.displacement_ior = 1.6;
                backdrop.tint = Color::srgba(0.10, 0.50, 0.72, 0.16);
                Material::new()
                    .backdrop_blur(backdrop)
                    .specular(0.35, 22.0)
                    .fresnel(0.45)
                    .light_position(0.45, 0.1)
                    .surface_effect(SurfaceEffect::Ripple, 0.24)
                    .surface_effect_chromatic(1.35)
                    .surface_effect_speed(1.0)
                    .border(1.0, Color::srgba(0.65, 0.92, 1.0, 0.45))
            }
            Self::ConcaveLens => {
                let mut backdrop = BackdropConfig::default()
                    .blur_radius(8.0)
                    .vibrancy(1.1)
                    .brightness(-0.04);
                backdrop.displacement_shape = DisplacementShape::ConcaveLens as u32;
                backdrop.displacement_strength = 0.35;
                backdrop.displacement_edge_strength = 0.22;
                backdrop.displacement_ior = 1.55;
                Material::new()
                    .corner_smoothing(0.6)
                    .backdrop_blur(backdrop)
                    .specular(0.35, 18.0)
                    .fresnel(0.4)
                    .light_position(0.5, 0.0)
                    .dynamic_lighting(LightingMode::Cursor, 0.4)
                    .bevel(0.24, 14.0)
                    .border(1.0, Color::WHITE.with_alpha(0.26))
                    .shadow(18.0, Color::BLACK.with_alpha(0.30), [0.0, 8.0])
            }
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
            Self::RefractiveLens => "Material::refractive_glass()".to_string(),
            _ => emit_material_expr(&self.to_config(scheme)),
        }
    }

    /// Whether this preset produces different visuals in Light vs Dark mode.
    pub fn is_scheme_adaptive(self) -> bool {
        matches!(self, Self::GlassRegular | Self::GlassClear)
            || self.to_config(ColorScheme::Light) != self.to_config(ColorScheme::Dark)
    }

    /// Deterministic helper function base name emitted by adaptive codegen for
    /// multi-line scheme-aware presets.
    pub const fn helper_fn_name(self) -> &'static str {
        match self {
            Self::GlassRegular => "preset_glass_regular_material",
            Self::GlassClear => "preset_glass_clear_material",
            Self::RefractiveLens => "preset_refractive_lens_material",
            Self::ProgressiveFrost => "preset_progressive_frost_material",
            Self::SmokedGlass => "preset_smoked_glass_material",
            Self::ElevatedCard => "preset_elevated_card_material",
            Self::MattePaper => "preset_matte_paper_material",
            Self::AccentCallout => "preset_accent_callout_material",
            Self::BrushedMetal => "preset_brushed_metal_material",
            Self::AnodizedDark => "preset_anodized_dark_material",
            Self::RecessedDisplay => "preset_recessed_display_material",
            Self::SoftEmbossed => "preset_soft_embossed_material",
            Self::NeonGlow => "preset_neon_glow_material",
            Self::HolographicFoil => "preset_holographic_foil_material",
            Self::EnergyShield => "preset_energy_shield_material",
            Self::LiquidRipple => "preset_liquid_ripple_material",
            Self::ConcaveLens => "preset_concave_lens_material",
        }
    }

    /// Function body for an adaptive preset helper that resolves Light vs Dark
    /// at runtime via `preferences().color_scheme`.
    pub fn adaptive_rust_body(self) -> String {
        let dark = emit_material_expr(&self.to_config(ColorScheme::Dark));
        let light = emit_material_expr(&self.to_config(ColorScheme::Light));
        let mut out = String::from("if preferences().color_scheme.is_dark() {\n");
        for line in dark.lines() {
            let _ = writeln!(out, "    {line}");
        }
        out.push_str("} else {\n");
        for line in light.lines() {
            let _ = writeln!(out, "    {line}");
        }
        out.push('}');
        out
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
    for comp in &mut project.components {
        rewrite(&mut comp.root, old_name, new_name);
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

    let screen_count: usize = project
        .screens
        .iter_mut()
        .map(|s| clear_refs(&mut s.root, name))
        .sum();
    let comp_count: usize = project
        .components
        .iter_mut()
        .map(|c| clear_refs(&mut c.root, name))
        .sum();
    screen_count + comp_count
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
    if color.alpha() == 0.0
        && color.linear_r() == 0.0
        && color.linear_g() == 0.0
        && color.linear_b() == 0.0
    {
        return "Color::TRANSPARENT".to_string();
    }
    if color.linear_r() == 1.0
        && color.linear_g() == 1.0
        && color.linear_b() == 1.0
        && color.alpha() == 1.0
    {
        return "Color::WHITE".to_string();
    }
    if color.linear_r() == 0.0
        && color.linear_g() == 0.0
        && color.linear_b() == 0.0
        && color.alpha() == 1.0
    {
        return "Color::BLACK".to_string();
    }
    let is_sdr = (0.0..=1.0).contains(&color.linear_r())
        && (0.0..=1.0).contains(&color.linear_g())
        && (0.0..=1.0).contains(&color.linear_b());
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
            fmt_f32(color.linear_r()),
            fmt_f32(color.linear_g()),
            fmt_f32(color.linear_b()),
            fmt_f32(color.alpha())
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

    if let Some(grad) = config.fill_gradient
        && !grad.is_empty()
    {
        lines.push(emit_gradient_call(&grad));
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
            _ => "LightingMode::Static",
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
            _ => "SurfaceEffect::Static",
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
            _ => "BlurAlgorithm::Kawase",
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
            _ => {}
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
            _ => "DisplacementShape::None",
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
            _ => "VibrancyBlendMode::Auto",
        };
        assignments.push(format!(
            "b.adaptive = Some(AdaptiveVibrancyConfig::build(|a| {{ a.sample_radius = {}; a.vibrancy_boost = {}; a.border_blend = {}; a.temporal_blend = {}; a.blend_mode = {mode}; }}));",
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

fn emit_gradient_call(grad: &MaterialGradient) -> String {
    let method = match grad.kind {
        MaterialGradientKind::Linear => "gradient",
        MaterialGradientKind::Conic => "conic_gradient",
        _ => "gradient",
    };
    format!(
        ".{method}({}, {}, {})",
        fmt_color(grad.start),
        fmt_color(grad.end),
        fmt_f32(grad.angle_degrees)
    )
}

/// Returns `true` when `border` has identical width and color on all four edges
/// (or has zero width on every edge).
pub(crate) fn border_is_uniform(border: &MaterialBorder) -> bool {
    if border.is_empty() {
        return true;
    }
    let uniform_w = border
        .widths
        .iter()
        .all(|&w| (w - border.widths[0]).abs() < 1e-4);
    let uniform_c = border.colors.iter().all(|&c| c == border.colors[0]);
    uniform_w && uniform_c
}

/// Returns the index (`0=top, 1=right, 2=bottom, 3=left`) of the widest edge in
/// `border`, breaking ties in clockwise order.
pub(crate) fn prominent_border_edge(border: &MaterialBorder) -> usize {
    let mut best_idx = 0;
    let mut best_w = border.widths[0];
    for (i, &w) in border.widths.iter().enumerate().skip(1) {
        if w > best_w {
            best_w = w;
            best_idx = i;
        }
    }
    best_idx
}

fn emit_border_calls(border: &MaterialBorder, out: &mut Vec<String>) {
    if border_is_uniform(border) {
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
        let def = MaterialPreset::RefractiveLens.to_def(ColorScheme::Dark);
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
            MaterialPreset::GlassRegular.to_def(ColorScheme::Light),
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

    #[test]
    fn all_presets_are_distinct_and_pass_project_validation() {
        for scheme in [ColorScheme::Light, ColorScheme::Dark] {
            let mut project = Project::new("PresetAudit");
            let mut configs = Vec::with_capacity(MaterialPreset::ALL.len());
            for &preset in MaterialPreset::ALL {
                let cfg = preset.to_config(scheme);
                assert!(
                    !configs.contains(&cfg),
                    "duplicate config for preset {:?} in {:?}",
                    preset,
                    scheme
                );
                configs.push(cfg);
                project
                    .materials
                    .insert(preset.label().to_string(), preset.to_def(scheme));
            }
            let res = crate::validation::validate(&project);
            assert!(
                res.is_ok(),
                "preset validation failed in {:?}: {:?}",
                scheme,
                res.err()
            );
        }

        for &cat in MaterialPresetCategory::ALL {
            let count = MaterialPreset::ALL
                .iter()
                .filter(|p| p.category() == cat)
                .count();
            assert!(
                count >= 2,
                "category {:?} should have at least 2 presets (got {count})",
                cat
            );
        }
    }

    #[test]
    fn emit_material_expr_uses_adaptive_vibrancy_builder() {
        let mut cfg = MaterialPreset::GlassRegular.to_config(ColorScheme::Dark);
        let mut bc = cfg.backdrop.unwrap_or_default();
        bc.adaptive = Some(lumina::AdaptiveVibrancyConfig::build(|a| {
            a.sample_radius = 2.0;
            a.vibrancy_boost = 0.35;
            a.border_blend = 0.25;
            a.temporal_blend = 0.15;
            a.blend_mode = VibrancyBlendMode::Overlay;
        }));
        cfg.backdrop = Some(bc);

        let expr = emit_material_expr(&cfg);
        assert!(
            expr.contains("AdaptiveVibrancyConfig::build(|a| {"),
            "expected AdaptiveVibrancyConfig::build in emitted material expr, got:\n{expr}"
        );
        assert!(
            !expr.contains("AdaptiveVibrancyConfig {"),
            "emitted material expr must not use non-exhaustive struct literal:\n{expr}"
        );
    }
}
