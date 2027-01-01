//! Sparse theme document model, perceptual contrast auditing, and
//! serialization helpers for the dedicated Theme Editor (`WorkspaceMode::Theme`).
//!
//! Editing operates on a sparse [`ThemeDocument`] (base theme + optional
//! `[seed]` + explicit token/widget overrides) rather than flattening all 400+
//! `ThemeConfig` fields, keeping saved `.theme.toml` / `.theme.json` files
//! concise, readable, and lossless peers to hand-authored themes.

use std::collections::BTreeMap;

use lumina::{Color, MaterialConfig};
use lumina_ui::{
    BUILTIN_THEME_NAMES, ContrastGrade, SegmentedControlStyle, ThemeColorRole, ThemeConfig,
    ThemeError, ThemePolarity, ThemeSeed, best_ink, composite_over, contrast_ratio,
    nudge_for_contrast, resolve_builtin_theme,
};

use crate::description::{
    AppTheme, HighContrastMode, MaterialDef, Project, ProjectCustomTheme, ThemeFileFormat,
};
use crate::validation::{Bounds, NON_NEGATIVE, UNIT};

// =============================================================================
// Built-in Theme Mapping Helpers
// =============================================================================

/// Maps an [`AppTheme`] variant to its canonical `lumina_ui` built-in slug.
pub fn app_theme_to_base_name(theme: &AppTheme) -> &'static str {
    match theme {
        AppTheme::Frosted | AppTheme::Custom => "frosted",
        AppTheme::Obsidian => "obsidian",
        AppTheme::GlassLight => "glass_light",
        AppTheme::GlassDark => "glass_dark",
        AppTheme::Default => "default",
        AppTheme::Ember => "ember",
        AppTheme::Solstice => "solstice",
        AppTheme::Aqua => "aqua",
        AppTheme::AquaGraphite => "aqua_graphite",
        AppTheme::Vista => "vista",
        AppTheme::VistaGraphite => "vista_graphite",
        AppTheme::Win11Light => "win11_light",
        AppTheme::Win11Dark => "win11_dark",
        AppTheme::BreezeLight => "breeze_light",
        AppTheme::BreezeDark => "breeze_dark",
        AppTheme::AdwaitaLight => "adwaita_light",
        AppTheme::AdwaitaDark => "adwaita_dark",
        AppTheme::HighContrast => "high_contrast",
        AppTheme::HighContrastDark => "high_contrast_dark",
    }
}

/// Maps a canonical built-in theme slug back to its [`AppTheme`] variant.
pub fn base_name_to_app_theme(slug: &str) -> Option<AppTheme> {
    match slug {
        "frosted" => Some(AppTheme::Frosted),
        "obsidian" => Some(AppTheme::Obsidian),
        "glass_light" | "glass" => Some(AppTheme::GlassLight),
        "glass_dark" => Some(AppTheme::GlassDark),
        "default" => Some(AppTheme::Default),
        "ember" => Some(AppTheme::Ember),
        "solstice" => Some(AppTheme::Solstice),
        "aqua" => Some(AppTheme::Aqua),
        "aqua_graphite" => Some(AppTheme::AquaGraphite),
        "vista" => Some(AppTheme::Vista),
        "vista_graphite" => Some(AppTheme::VistaGraphite),
        "win11_light" | "win11" => Some(AppTheme::Win11Light),
        "win11_dark" => Some(AppTheme::Win11Dark),
        "breeze_light" | "breeze" => Some(AppTheme::BreezeLight),
        "breeze_dark" => Some(AppTheme::BreezeDark),
        "adwaita_light" | "adwaita" => Some(AppTheme::AdwaitaLight),
        "adwaita_dark" => Some(AppTheme::AdwaitaDark),
        "high_contrast" | "high_contrast_light" => Some(AppTheme::HighContrast),
        "high_contrast_dark" => Some(AppTheme::HighContrastDark),
        _ => None,
    }
}

/// Human-readable display label for a canonical `BUILTIN_THEME_NAMES` slug.
pub fn builtin_display_name(slug: &str) -> &'static str {
    base_name_to_app_theme(slug)
        .map(|t| t.name())
        .unwrap_or("Frosted")
}

/// Four representative preview swatches (`[background, surface, primary, text]`)
/// for a built-in theme slug.
pub fn builtin_preview_swatches(slug: &str) -> [Color; 4] {
    if let Some(t) = resolve_builtin_theme(slug) {
        let c = t.colors();
        [c.background, c.surface, c.primary, c.text]
    } else {
        [
            Color::WHITE,
            Color::WHITE,
            Color::hex(0x0070E8),
            Color::BLACK,
        ]
    }
}

/// Formats `color` as `#RRGGBB` (opaque) or `#RRGGBBAA` (translucent) in sRGB.
pub fn format_color_hex(color: Color) -> String {
    let s = color.to_srgba();
    let r = (s[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (s[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (s[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (s[3].clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

// =============================================================================
// Sparse ThemeDocument
// =============================================================================

/// Sparse authored representation of a project's custom theme.
///
/// Parses a comma- or whitespace-separated OpenType tag list such as
/// `"cv11, ss01, -cv05, salt=2"` into [`lumina::FontFeatures`].
///
/// Malformed or partial tokens are skipped so live text-input edits never fail
/// mid-keystroke.
pub fn parse_font_feature_tags(input: &str) -> lumina::FontFeatures {
    let mut out = lumina::FontFeatures::new();
    for raw in input.split(|c: char| c == ',' || c.is_whitespace()) {
        let tok = raw.trim();
        if tok.is_empty() {
            continue;
        }
        let (tag_str, value) = if let Some(rest) = tok.strip_prefix('-') {
            (rest, 0u32)
        } else if let Some(rest) = tok.strip_prefix('+') {
            (rest, 1u32)
        } else if let Some((lhs, rhs)) = tok.split_once('=') {
            let v = match rhs.trim().to_ascii_lowercase().as_str() {
                "true" | "on" => 1,
                "false" | "off" => 0,
                other => match other.parse::<u32>() {
                    Ok(n) => n,
                    Err(_) => continue,
                },
            };
            (lhs.trim(), v)
        } else {
            (tok, 1u32)
        };
        let bytes = tag_str.as_bytes();
        if bytes.len() == 4 && bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            out = out.set(&[bytes[0], bytes[1], bytes[2], bytes[3]], value);
        }
    }
    out
}

/// Formats OpenType features (excluding `zero` and `liga`, which have dedicated
/// switches) into a compact comma-separated string (`"cv11, -cv05, salt=2"`).
pub fn format_extra_font_features(features: &lumina::FontFeatures) -> String {
    let mut dedup: BTreeMap<[u8; 4], u32> = BTreeMap::new();
    for f in features.as_slice() {
        if &f.tag != b"zero" && &f.tag != b"liga" {
            dedup.insert(f.tag, f.value);
        }
    }
    dedup
        .into_iter()
        .map(|(tag, val)| {
            let s = String::from_utf8_lossy(&tag);
            match val {
                0 => format!("-{s}"),
                1 => s.into_owned(),
                n => format!("{s}={n}"),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Only explicitly modified fields live in [`overrides`](Self::overrides),
/// while [`base`](Self::base) and optional [`seed`](Self::seed) drive every
/// inherited and derived token through `lumina_ui::ThemeConfig::from_overlay_value`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeDocument {
    /// Human-readable display name.
    pub name: String,
    /// Canonical `lumina_ui` built-in base theme slug (e.g. `"obsidian"`).
    pub base: String,
    /// Preferred serialization format (TOML by default).
    pub format: ThemeFileFormat,
    /// Optional parametric DNA seed (`[seed]`).
    pub seed: Option<ThemeSeed>,
    /// Optional explicit font family (`None` inherits base/system).
    pub font_family: Option<String>,
    /// Optional explicit monospace font family (`None` inherits base/system).
    pub monospace_font_family: Option<String>,
    /// Optional theme-wide default OpenType font features (`None` uses font-family defaults).
    pub font_features: Option<lumina::FontFeatures>,
    /// Named `$palette` color swatches.
    pub palette: BTreeMap<String, Color>,
    /// Named `$materials` optical definitions linked from project materials
    /// (`panel.material`, `menu.material`, `tooltip.material`).
    pub materials: BTreeMap<String, MaterialConfig>,
    /// Explicit sparse overrides mirroring `ThemeConfig` keys (`colors`,
    /// `radii`, `spacing`, `shadows`, `timing`, `focus_ring`, platform enums,
    /// and widget sub-themes).
    pub overrides: serde_json::Map<String, serde_json::Value>,
}

/// Which pole of a Light/Dark custom theme pair is currently being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePole {
    /// Primary (or Light) theme document (`ProjectCustomTheme::source`).
    #[default]
    Light,
    /// Companion Dark theme document (`ProjectCustomTheme::dark_source`).
    Dark,
}

/// Which contrast layer of a project's theme is currently targeted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeLayer {
    /// Primary app theme (built-in or `Project::custom_theme`).
    #[default]
    Standard,
    /// High-contrast companion theme (`Project::high_contrast_theme` or built-in `HighContrastTheme`).
    HighContrast,
}

/// Maps a light built-in base slug to its natural dark companion slug.
pub fn companion_dark_base(slug: &str) -> &'static str {
    match slug {
        "glass_light" | "glass" => "glass_dark",
        "win11_light" | "win11" => "win11_dark",
        "breeze_light" | "breeze" => "breeze_dark",
        "adwaita_light" | "adwaita" => "adwaita_dark",
        "high_contrast" | "high_contrast_light" => "high_contrast_dark",
        "obsidian" | "glass_dark" | "ember" | "solstice" | "win11_dark" | "breeze_dark"
        | "adwaita_dark" | "high_contrast_dark" => {
            // Already dark; preserve canonical slug or fall back to obsidian.
            match slug {
                "glass_dark" => "glass_dark",
                "ember" => "ember",
                "solstice" => "solstice",
                "win11_dark" => "win11_dark",
                "breeze_dark" => "breeze_dark",
                "adwaita_dark" => "adwaita_dark",
                "high_contrast_dark" => "high_contrast_dark",
                _ => "obsidian",
            }
        }
        _ => "obsidian",
    }
}

/// Maps a dark built-in base slug to its natural light companion slug.
pub fn companion_light_base(slug: &str) -> &'static str {
    match slug {
        "glass_dark" => "glass_light",
        "win11_dark" => "win11_light",
        "breeze_dark" => "breeze_light",
        "adwaita_dark" => "adwaita_light",
        "high_contrast_dark" => "high_contrast",
        "frosted" | "glass" | "glass_light" | "default" | "aqua" | "aqua_graphite" | "vista"
        | "vista_graphite" | "win11_light" | "breeze_light" | "adwaita_light" | "high_contrast" => {
            match slug {
                "glass" | "glass_light" => "glass_light",
                "default" => "default",
                "aqua" => "aqua",
                "aqua_graphite" => "aqua_graphite",
                "vista" => "vista",
                "vista_graphite" => "vista_graphite",
                "win11_light" => "win11_light",
                "breeze_light" => "breeze_light",
                "adwaita_light" => "adwaita_light",
                "high_contrast" => "high_contrast",
                _ => "frosted",
            }
        }
        _ => "frosted",
    }
}

/// Evaluates the active project theme (its paired dark companion when present,
/// and any custom high-contrast themes when [`HighContrastMode::Custom`] is
/// active) and returns the total number of failing WCAG contrast checks.
#[cfg(test)]
pub fn project_contrast_warnings(project: &Project) -> usize {
    let mut warnings = 0usize;
    let (light_doc, is_custom, is_paired) =
        ThemeDocument::from_project_pole(project, ThemePole::Light);
    if is_custom {
        if let Ok(cfg) = light_doc.resolve() {
            let audit = ContrastAudit::evaluate(&cfg);
            warnings += audit.total_count().saturating_sub(audit.passing_count());
        }
        if is_paired {
            let (dark_doc, _, _) = ThemeDocument::from_project_pole(project, ThemePole::Dark);
            if let Ok(cfg) = dark_doc.resolve() {
                let audit = ContrastAudit::evaluate(&cfg);
                warnings += audit.total_count().saturating_sub(audit.passing_count());
            }
        }
    }
    if project.high_contrast_mode == HighContrastMode::Custom
        && project.high_contrast_theme.is_some()
    {
        let (hc_light, _, hc_paired) =
            ThemeDocument::from_project_slot(project, ThemePole::Light, ThemeLayer::HighContrast);
        if let Ok(cfg) = hc_light.resolve() {
            let audit = ContrastAudit::evaluate_high_contrast(&cfg);
            warnings += audit.total_count().saturating_sub(audit.passing_count());
        }
        if hc_paired {
            let (hc_dark, _, _) = ThemeDocument::from_project_slot(
                project,
                ThemePole::Dark,
                ThemeLayer::HighContrast,
            );
            if let Ok(cfg) = hc_dark.resolve() {
                let audit = ContrastAudit::evaluate_high_contrast(&cfg);
                warnings += audit.total_count().saturating_sub(audit.passing_count());
            }
        }
    }
    warnings
}

impl ThemeDocument {
    /// Starts a clean sparse document inheriting from a built-in base slug.
    pub fn from_builtin(base_slug: &str) -> Self {
        let canonical = if BUILTIN_THEME_NAMES.contains(&base_slug) {
            base_slug
        } else {
            "frosted"
        };
        Self {
            name: format!("Custom {}", builtin_display_name(canonical)),
            base: canonical.to_string(),
            format: ThemeFileFormat::Toml,
            seed: None,
            font_family: None,
            monospace_font_family: None,
            font_features: None,
            palette: BTreeMap::new(),
            materials: BTreeMap::new(),
            overrides: serde_json::Map::new(),
        }
    }

    /// Loads the active standard theme document from `project` for `pole`.
    pub fn from_project_pole(project: &Project, pole: ThemePole) -> (Self, bool, bool) {
        Self::from_project_slot(project, pole, ThemeLayer::Standard)
    }

    /// Loads the active theme document from `project` for `(pole, layer)`.
    ///
    /// Returns `(doc, is_custom, is_adaptive)`.
    /// - For [`ThemeLayer::Standard`]: loads `custom_theme` (when `AppTheme::Custom`)
    ///   or the active built-in light/dark slot.
    /// - For [`ThemeLayer::HighContrast`]: loads `high_contrast_theme` (when
    ///   [`HighContrastMode::Custom`]) or the built-in `high_contrast` /
    ///   `high_contrast_dark` base matching the effective polarity.
    pub fn from_project_slot(
        project: &Project,
        pole: ThemePole,
        layer: ThemeLayer,
    ) -> (Self, bool, bool) {
        let is_adaptive = project.is_adaptive();
        match layer {
            ThemeLayer::Standard => {
                if project.app_theme == AppTheme::Custom
                    && let Some(ref ct) = project.custom_theme
                {
                    let raw_src = match (is_adaptive, pole) {
                        (true, ThemePole::Dark) => ct.dark_source.as_deref().unwrap_or(&ct.source),
                        _ => &ct.source,
                    };
                    if let Ok(doc) = Self::from_source(&ct.name, ct.format, raw_src) {
                        return (doc, true, is_adaptive);
                    }
                    let mut doc = Self::from_builtin(if is_adaptive && pole == ThemePole::Dark {
                        "obsidian"
                    } else {
                        "frosted"
                    });
                    doc.name = ct.name.clone();
                    doc.format = ct.format;
                    return (doc, true, is_adaptive);
                }
                let app_theme = if is_adaptive && pole == ThemePole::Dark {
                    project.effective_dark_app_theme()
                } else {
                    project.app_theme.clone()
                };
                let slug = app_theme_to_base_name(&app_theme);
                let mut doc = Self::from_builtin(slug);
                doc.name = builtin_display_name(slug).to_string();
                (doc, false, is_adaptive)
            }
            ThemeLayer::HighContrast => {
                if project.high_contrast_mode == HighContrastMode::Custom
                    && let Some(ref hc) = project.high_contrast_theme
                {
                    let raw_src = match (is_adaptive, pole) {
                        (true, ThemePole::Dark) => hc.dark_source.as_deref().unwrap_or(&hc.source),
                        _ => &hc.source,
                    };
                    if let Ok(doc) = Self::from_source(&hc.name, hc.format, raw_src) {
                        return (doc, true, is_adaptive);
                    }
                    let fallback_slug = if is_adaptive && pole == ThemePole::Dark {
                        "high_contrast_dark"
                    } else {
                        "high_contrast"
                    };
                    let mut doc = Self::from_builtin(fallback_slug);
                    doc.name = hc.name.clone();
                    doc.format = hc.format;
                    return (doc, true, is_adaptive);
                }
                let use_dark = if is_adaptive {
                    pole == ThemePole::Dark
                } else {
                    project.active_color_scheme() == lumina::ColorScheme::Dark
                };
                let slug = if use_dark {
                    "high_contrast_dark"
                } else {
                    "high_contrast"
                };
                let mut doc = Self::from_builtin(slug);
                doc.name = builtin_display_name(slug).to_string();
                (doc, false, is_adaptive)
            }
        }
    }

    /// Creates a clean sparse WCAG AAA high-contrast starter [`ThemeDocument`]
    /// inheriting from `"high_contrast"` (light) or `"high_contrast_dark"` (dark),
    /// preserving any project font family and serialization format.
    pub fn starter_high_contrast(
        name: &str,
        format: ThemeFileFormat,
        font_family: Option<String>,
        dark: bool,
    ) -> Self {
        let base = if dark {
            "high_contrast_dark"
        } else {
            "high_contrast"
        };
        let mut doc = Self::from_builtin(base);
        doc.name = name.to_string();
        doc.format = format;
        doc.font_family = font_family;
        doc
    }

    /// Synthesizes a harmonious Dark companion [`ThemeDocument`] from `self`,
    /// preserving accent, neutral warmth, geometry/spacing scales, and font
    /// family while flipping polarity to [`ThemePolarity::Dark`].
    pub fn synthesize_dark_companion(&self, resolved: &ThemeConfig) -> Self {
        let mut seed = self
            .seed
            .clone()
            .unwrap_or_else(|| ThemeSeed::from_theme(&resolved.to_theme()));
        seed.polarity = ThemePolarity::Dark;
        Self {
            name: self.name.clone(),
            base: companion_dark_base(&self.base).to_string(),
            format: self.format,
            seed: Some(seed),
            font_family: self.font_family.clone(),
            monospace_font_family: self.monospace_font_family.clone(),
            font_features: self.font_features.clone(),
            palette: self.palette.clone(),
            materials: self.materials.clone(),
            overrides: serde_json::Map::new(),
        }
    }

    /// Synthesizes a harmonious Light companion [`ThemeDocument`] from `self`,
    /// preserving accent, neutral warmth, geometry/spacing scales, and font
    /// family while flipping polarity to [`ThemePolarity::Light`].
    pub fn synthesize_light_companion(&self, resolved: &ThemeConfig) -> Self {
        let mut seed = self
            .seed
            .clone()
            .unwrap_or_else(|| ThemeSeed::from_theme(&resolved.to_theme()));
        seed.polarity = ThemePolarity::Light;
        Self {
            name: self.name.clone(),
            base: companion_light_base(&self.base).to_string(),
            format: self.format,
            seed: Some(seed),
            font_family: self.font_family.clone(),
            monospace_font_family: self.monospace_font_family.clone(),
            font_features: self.font_features.clone(),
            palette: self.palette.clone(),
            materials: self.materials.clone(),
            overrides: serde_json::Map::new(),
        }
    }

    /// Parses a TOML or JSON theme document back into a sparse [`ThemeDocument`].
    pub fn from_source(
        fallback_name: &str,
        format: ThemeFileFormat,
        source: &str,
    ) -> Result<Self, String> {
        let raw: serde_json::Value = match format {
            ThemeFileFormat::Toml => {
                toml::from_str(source).map_err(|e| format!("TOML parse error: {e}"))?
            }
            ThemeFileFormat::Json => {
                serde_json::from_str(source).map_err(|e| format!("JSON parse error: {e}"))?
            }
        };
        let serde_json::Value::Object(mut map) = raw else {
            return Err("Theme document must be a TOML table or JSON object".to_string());
        };

        // Validate through ThemeConfig so unknown bases/refs fail early.
        ThemeConfig::from_overlay_value(serde_json::Value::Object(map.clone()))
            .map_err(|e| e.to_string())?;

        let name = map
            .remove("name")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| fallback_name.to_string());

        let base = map
            .remove("base")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|b| resolve_builtin_theme(b).is_some())
            .unwrap_or_else(|| "default".to_string());

        let seed: Option<ThemeSeed> = match map.remove("seed") {
            Some(v) => Some(
                serde_json::from_value(v).map_err(|e| format!("Invalid [seed] section: {e}"))?,
            ),
            None => None,
        };

        let font_family = map
            .remove("font_family")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty());

        let monospace_font_family = map
            .remove("monospace_font_family")
            .and_then(|v| v.as_str().map(str::to_string))
            .filter(|s| !s.trim().is_empty());

        let font_features = match map.remove("font_features") {
            Some(v) => Some(
                serde_json::from_value::<lumina::FontFeatures>(v)
                    .map_err(|e| format!("Invalid [font_features] section: {e}"))?,
            )
            .filter(|f| !f.is_empty()),
            None => None,
        };

        let mut palette = BTreeMap::new();
        if let Some(serde_json::Value::Object(pal_map)) = map.remove("palette") {
            // Re-parse palette entries via ThemeConfig's color serde by wrapping in a minimal doc.
            let mut probe = serde_json::Map::new();
            probe.insert("palette".to_string(), serde_json::Value::Object(pal_map));
            if let Ok(cfg) = ThemeConfig::from_overlay_value(serde_json::Value::Object(probe)) {
                palette = cfg.palette;
            }
        }

        let mut materials = BTreeMap::new();
        if let Some(mat_val) = map.remove("materials")
            && let Ok(parsed) = serde_json::from_value::<BTreeMap<String, MaterialConfig>>(mat_val)
        {
            materials = parsed;
        }

        Ok(Self {
            name,
            base,
            format,
            seed,
            font_family,
            monospace_font_family,
            font_features,
            palette,
            materials,
            overrides: map,
        })
    }

    /// Builds the sparse JSON overlay passed to [`ThemeConfig::from_overlay_value`].
    pub fn to_overlay_value(&self) -> serde_json::Value {
        let mut root = serde_json::Map::new();
        if !self.name.trim().is_empty() {
            root.insert(
                "name".to_string(),
                serde_json::Value::String(self.name.clone()),
            );
        }
        root.insert(
            "base".to_string(),
            serde_json::Value::String(self.base.clone()),
        );
        if let Some(ref family) = self.font_family
            && !family.trim().is_empty()
        {
            root.insert(
                "font_family".to_string(),
                serde_json::Value::String(family.clone()),
            );
        }
        if let Some(ref mono) = self.monospace_font_family
            && !mono.trim().is_empty()
        {
            root.insert(
                "monospace_font_family".to_string(),
                serde_json::Value::String(mono.clone()),
            );
        }
        if let Some(ref features) = self.font_features
            && !features.is_empty()
            && let Ok(val) = serde_json::to_value(features)
        {
            root.insert("font_features".to_string(), val);
        }
        if let Some(ref seed) = self.seed
            && let Ok(seed_val) = serde_json::to_value(seed)
        {
            root.insert("seed".to_string(), seed_val);
        }
        if !self.palette.is_empty() {
            let mut pal = serde_json::Map::new();
            for (k, &c) in &self.palette {
                pal.insert(k.clone(), serde_json::Value::String(format_color_hex(c)));
            }
            root.insert("palette".to_string(), serde_json::Value::Object(pal));
        }
        if !self.materials.is_empty()
            && let Ok(mat_val) = serde_json::to_value(&self.materials)
        {
            root.insert("materials".to_string(), mat_val);
        }
        for (k, v) in &self.overrides {
            root.insert(k.clone(), v.clone());
        }
        serde_json::Value::Object(root)
    }

    /// Resolves this sparse document into a full [`ThemeConfig`].
    pub fn resolve(&self) -> Result<ThemeConfig, ThemeError> {
        ThemeConfig::from_overlay_value(self.to_overlay_value())
    }

    /// Builds a live [`lumina_ui::CustomTheme`] from a resolved [`ThemeConfig`]
    /// with this document's monospace family and OpenType font features applied.
    pub fn to_custom_theme(&self, resolved: &ThemeConfig) -> lumina_ui::CustomTheme {
        let mut theme = resolved.to_theme();
        if let Some(ref mono) = self.monospace_font_family
            && !mono.trim().is_empty()
        {
            theme = theme.with_monospace_font_family(mono.trim());
        }
        if let Some(ref features) = self.font_features
            && !features.is_empty()
        {
            theme = theme.with_font_features(features.clone());
        }
        theme
    }

    /// Serializes this sparse document cleanly to TOML or JSON.
    pub fn to_source(&self) -> Result<String, String> {
        let val = self.to_overlay_value();
        match self.format {
            ThemeFileFormat::Toml => {
                toml::to_string_pretty(&val).map_err(|e| format!("TOML serialize error: {e}"))
            }
            ThemeFileFormat::Json => {
                serde_json::to_string_pretty(&val).map_err(|e| format!("JSON serialize error: {e}"))
            }
        }
    }

    /// Converts this document into a [`ProjectCustomTheme`] preserving an
    /// optional paired dark companion source.
    pub fn to_project_custom_theme_with_dark(
        &self,
        dark_source: Option<String>,
    ) -> Result<ProjectCustomTheme, String> {
        let source = self.to_source()?;
        Ok(ProjectCustomTheme {
            name: self.name.clone(),
            format: self.format,
            source,
            dark_source,
        })
    }

    /// Ensures `[seed]` is initialized (seeding from `resolved` on first touch)
    /// and returns a mutable reference to it.
    pub fn ensure_seed(&mut self, resolved: &ThemeConfig) -> &mut ThemeSeed {
        if self.seed.is_none() {
            let theme = resolved.to_theme();
            self.seed = Some(ThemeSeed::from_theme(&theme));
        }
        // `seed` was guaranteed `Some` above; `get_or_insert_with` avoids `unwrap`.
        self.seed.get_or_insert_with(ThemeSeed::default)
    }

    /// Sets an explicit `[colors.<role>]` override.
    pub fn set_color_override(&mut self, role: ThemeColorRole, color: Color) {
        self.set_nested_field(
            "colors",
            role.key(),
            serde_json::Value::String(format_color_hex(color)),
        );
    }

    /// Removes an explicit `[colors.<role>]` override so it inherits from seed/base.
    pub fn clear_color_override(&mut self, role: ThemeColorRole) {
        self.clear_nested_field("colors", role.key());
    }

    /// Returns `true` if `[colors.<role>]` has an explicit override.
    pub fn has_color_override(&self, role: ThemeColorRole) -> bool {
        self.has_nested_field("colors", role.key())
    }

    /// Sets a top-level override key (e.g. `"control_shape"`, `"elevation_style"`).
    pub fn set_top_field(&mut self, key: &str, value: serde_json::Value) {
        self.overrides.insert(key.to_string(), value);
    }

    /// Sets a nested `[section].field` override.
    pub fn set_nested_field(&mut self, section: &str, field: &str, value: serde_json::Value) {
        let entry = self
            .overrides
            .entry(section.to_string())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if !entry.is_object() {
            *entry = serde_json::Value::Object(serde_json::Map::new());
        }
        if let Some(map) = entry.as_object_mut() {
            map.insert(field.to_string(), value);
        }
    }

    /// Clears a nested `[section].field` override, pruning empty tables.
    pub fn clear_nested_field(&mut self, section: &str, field: &str) {
        let remove_section = if let Some(map) = self
            .overrides
            .get_mut(section)
            .and_then(|v| v.as_object_mut())
        {
            map.remove(field);
            map.is_empty()
        } else {
            false
        };
        if remove_section {
            self.overrides.remove(section);
        }
    }

    /// Returns `true` if `[section].field` is explicitly overridden.
    pub fn has_nested_field(&self, section: &str, field: &str) -> bool {
        self.overrides
            .get(section)
            .and_then(|v| v.as_object())
            .is_some_and(|m| m.contains_key(field))
    }

    /// Clears all authored seed, font, palette, material, and field overrides
    /// while keeping `name`, `base`, and `format`.
    pub fn reset_all_overrides(&mut self) {
        self.seed = None;
        self.font_family = None;
        self.monospace_font_family = None;
        self.font_features = None;
        self.palette.clear();
        self.materials.clear();
        self.overrides.clear();
    }

    /// Counts authored override items (leaf override keys + optional seed/font).
    pub fn override_count(&self) -> usize {
        fn count_leaves(v: &serde_json::Value) -> usize {
            match v {
                serde_json::Value::Object(m) => m.values().map(count_leaves).sum(),
                _ => 1,
            }
        }
        let mut count: usize = self.overrides.values().map(count_leaves).sum();
        if self.seed.is_some() {
            count += 1;
        }
        if self.font_family.is_some() {
            count += 1;
        }
        if self.monospace_font_family.is_some() {
            count += 1;
        }
        if self.font_features.as_ref().is_some_and(|f| !f.is_empty()) {
            count += 1;
        }
        count
    }

    // ── Named Palette ($palette) Helpers ────────────────────────────────────

    /// Adds or updates a named `$palette` entry (sanitizing the key to
    /// lowercase ASCII identifiers). Returns the normalized key if valid.
    pub fn set_palette_entry(&mut self, raw_name: &str, color: Color) -> Option<String> {
        let key: String = raw_name
            .trim()
            .trim_start_matches('$')
            .to_ascii_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let key = key.trim_matches('_').to_string();
        if key.is_empty() {
            return None;
        }
        self.palette.insert(key.clone(), color);
        Some(key)
    }

    /// Removes a `$palette` entry and replaces any `"$name"` references in
    /// `overrides` with the entry's last resolved hex color so the theme never
    /// becomes invalid on delete.
    pub fn remove_palette_entry(&mut self, name: &str) {
        let Some(fallback) = self.palette.remove(name) else {
            return;
        };
        let needle = format!("${name}");
        let replacement = format_color_hex(fallback);
        fn replace_refs(val: &mut serde_json::Value, needle: &str, replacement: &str) {
            match val {
                serde_json::Value::String(s) if s == needle => {
                    *s = replacement.to_string();
                }
                serde_json::Value::Object(m) => {
                    for v in m.values_mut() {
                        replace_refs(v, needle, replacement);
                    }
                }
                serde_json::Value::Array(arr) => {
                    for v in arr {
                        replace_refs(v, needle, replacement);
                    }
                }
                _ => {}
            }
        }
        for v in self.overrides.values_mut() {
            replace_refs(v, &needle, &replacement);
        }
    }

    /// Binds a semantic `[colors.<role>]` field to a `"$palette_name"` ref.
    pub fn set_color_palette_ref(&mut self, role: ThemeColorRole, palette_name: &str) {
        if self.palette.contains_key(palette_name) {
            self.set_nested_field(
                "colors",
                role.key(),
                serde_json::Value::String(format!("${palette_name}")),
            );
        }
    }

    /// Returns the `$palette` name referenced by `[colors.<role>]`, if any.
    pub fn color_palette_ref(&self, role: ThemeColorRole) -> Option<&str> {
        self.overrides
            .get("colors")
            .and_then(|v| v.as_object())
            .and_then(|m| m.get(role.key()))
            .and_then(|v| v.as_str())
            .and_then(|s| s.strip_prefix('$'))
    }

    // ── Widget Sub-Theme & Material Binding Helpers ─────────────────────────

    /// Sets an explicit color override on a widget sub-theme field.
    pub fn set_widget_color(&mut self, section: WidgetSection, field: &str, color: Color) {
        self.set_nested_field(
            section.key(),
            field,
            serde_json::Value::String(format_color_hex(color)),
        );
    }

    /// Sets an explicit numeric override on a widget sub-theme field.
    pub fn set_widget_f32(&mut self, section: WidgetSection, field: &str, value: f32) {
        self.set_nested_field(section.key(), field, serde_json::json!(value));
    }

    /// Sets an explicit string-serialized enum override on a widget sub-theme field.
    pub fn set_widget_str(&mut self, section: WidgetSection, field: &str, value: &str) {
        self.set_nested_field(
            section.key(),
            field,
            serde_json::Value::String(value.to_string()),
        );
    }

    /// Clears a single override field on a widget sub-theme.
    pub fn clear_widget_field(&mut self, section: WidgetSection, field: &str) {
        self.clear_nested_field(section.key(), field);
    }

    /// Returns `true` if `field` on `section` has an explicit override.
    pub fn has_widget_field(&self, section: WidgetSection, field: &str) -> bool {
        self.has_nested_field(section.key(), field)
    }

    /// Number of explicitly overridden fields on `section`.
    pub fn section_override_count(&self, section: WidgetSection) -> usize {
        self.overrides
            .get(section.key())
            .and_then(|v| v.as_object())
            .map_or(0, serde_json::Map::len)
    }

    /// Clears every explicit override on `section` (pruning unused `$materials`).
    pub fn clear_section_overrides(&mut self, section: WidgetSection) {
        self.overrides.remove(section.key());
        self.prune_unused_materials();
    }

    /// Binds `section.material` (`panel`, `menu`, or `tooltip`) to a named
    /// project material via `"$<name>"`, or clears it when `material_name` is
    /// `None`. Copies the material's `MaterialConfig` into `[materials.<name>]`
    /// so the exported `.theme.toml` is self-contained.
    pub fn bind_widget_material(
        &mut self,
        section: WidgetSection,
        material_name: Option<&str>,
        project_materials: &BTreeMap<String, MaterialDef>,
    ) {
        if !section.supports_material() {
            return;
        }
        match material_name {
            Some(name) => {
                if let Some(def) = project_materials.get(name) {
                    self.materials.insert(name.to_string(), def.config.clone());
                    self.set_nested_field(
                        section.key(),
                        "material",
                        serde_json::Value::String(format!("${name}")),
                    );
                }
            }
            None => {
                self.clear_nested_field(section.key(), "material");
            }
        }
        self.prune_unused_materials();
    }

    /// Returns the named `$material` currently bound to `section`, if any.
    pub fn bound_widget_material(&self, section: WidgetSection) -> Option<&str> {
        if !section.supports_material() {
            return None;
        }
        self.overrides
            .get(section.key())
            .and_then(|v| v.as_object())
            .and_then(|m| m.get("material"))
            .and_then(|v| v.as_str())
            .and_then(|s| s.strip_prefix('$'))
    }

    /// Refreshes any linked `[materials.<name>]` entries from `project_materials`
    /// so edits made in `WorkspaceMode::Materials` stay live in the theme.
    pub fn sync_project_materials(&mut self, project_materials: &BTreeMap<String, MaterialDef>) {
        for (name, cfg) in &mut self.materials {
            if let Some(def) = project_materials.get(name) {
                *cfg = def.config.clone();
            }
        }
    }

    fn prune_unused_materials(&mut self) {
        let mut referenced = std::collections::HashSet::new();
        for section in [
            WidgetSection::Panel,
            WidgetSection::Menu,
            WidgetSection::Tooltip,
        ] {
            if let Some(name) = self.bound_widget_material(section) {
                referenced.insert(name.to_string());
            }
        }
        self.materials.retain(|k, _| referenced.contains(k));
    }

    /// Resolves a reference [`ThemeConfig`] for the Split Diff stage mode.
    pub fn resolve_diff_reference(
        &self,
        target: &DiffTarget,
        resolved: &ThemeConfig,
        paired_companion: Option<&ThemeConfig>,
        active_pole: ThemePole,
    ) -> (String, ThemeConfig) {
        match target {
            DiffTarget::Base => {
                let cfg = ThemeConfig::from_builtin(&self.base).unwrap_or_default();
                (format!("Base: {}", builtin_display_name(&self.base)), cfg)
            }
            DiffTarget::PairedPole => {
                if let Some(comp) = paired_companion {
                    let lbl = match active_pole {
                        ThemePole::Light => "Paired Dark Mode".to_string(),
                        ThemePole::Dark => "Paired Light Mode".to_string(),
                    };
                    return (lbl, comp.clone());
                }
                self.resolve_diff_reference(
                    &DiffTarget::InvertedPolarity,
                    resolved,
                    None,
                    active_pole,
                )
            }
            DiffTarget::InvertedPolarity => {
                let mut seed = self
                    .seed
                    .clone()
                    .unwrap_or_else(|| ThemeSeed::from_theme(&resolved.to_theme()));
                seed.polarity = if seed.polarity.is_dark() {
                    ThemePolarity::Light
                } else {
                    ThemePolarity::Dark
                };
                let label = if seed.polarity.is_dark() {
                    "Dark Appearance".to_string()
                } else {
                    "Light Appearance".to_string()
                };
                let cfg = ThemeConfig::from_seed(Some(&self.base), seed).unwrap_or_default();
                (label, cfg)
            }
            DiffTarget::Builtin(slug) => {
                let cfg = ThemeConfig::from_builtin(slug).unwrap_or_default();
                (builtin_display_name(slug).to_string(), cfg)
            }
        }
    }
}

// =============================================================================
// Split Diff Targets & Widget Section Descriptors
// =============================================================================

/// Reference theme compared against the active theme in Split Diff stage mode.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DiffTarget {
    /// The active theme's own `base = "..."` built-in theme.
    #[default]
    Base,
    /// The authored Light/Dark companion pole when paired (falls back to
    /// [`Self::InvertedPolarity`] when single-theme).
    PairedPole,
    /// The active theme synthesized in the opposite Light/Dark polarity.
    InvertedPolarity,
    /// A specific built-in reference theme slug (e.g. `"frosted"`, `"obsidian"`).
    Builtin(String),
}

impl DiffTarget {
    /// Dropdown labels in display order.
    pub const LABELS: &'static [&'static str] = &[
        "Base Theme",
        "Light / Dark Pair",
        "Opposite Appearance",
        "Frosted (Light)",
        "Obsidian (Dark)",
        "High Contrast",
        "High Contrast Dark",
    ];

    /// Converts a dropdown index into a [`DiffTarget`].
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::PairedPole,
            2 => Self::InvertedPolarity,
            3 => Self::Builtin("frosted".to_string()),
            4 => Self::Builtin("obsidian".to_string()),
            5 => Self::Builtin("high_contrast".to_string()),
            6 => Self::Builtin("high_contrast_dark".to_string()),
            _ => Self::Base,
        }
    }

    /// Converts a [`DiffTarget`] back to its dropdown index, when represented.
    pub fn to_index(&self) -> Option<usize> {
        match self {
            Self::Base => Some(0),
            Self::PairedPole => Some(1),
            Self::InvertedPolarity => Some(2),
            Self::Builtin(slug) => match slug.as_str() {
                "frosted" => Some(3),
                "obsidian" => Some(4),
                "high_contrast" => Some(5),
                "high_contrast_dark" => Some(6),
                _ => None,
            },
        }
    }
}

/// Grouping category for widget sub-theme sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetCategory {
    Actions,
    Inputs,
    Containers,
    Navigation,
    Overlays,
    Data,
    Feedback,
}

impl WidgetCategory {
    /// Display label for the category badge.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Actions => "Actions",
            Self::Inputs => "Inputs",
            Self::Containers => "Containers",
            Self::Navigation => "Navigation",
            Self::Overlays => "Overlays",
            Self::Data => "Data",
            Self::Feedback => "Feedback",
        }
    }
}

/// Editable widget sub-theme sections in the Theme Editor's `Widgets` tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetSection {
    #[default]
    Button,
    TextInput,
    Checkbox,
    Toggle,
    SegmentedControl,
    Slider,
    Panel,
    List,
    Menu,
    Tabs,
    Toast,
    Table,
    Dialog,
    Tooltip,
    Progress,
    Toolbar,
}

impl WidgetSection {
    /// All editable widget sub-theme sections in display order.
    pub const ALL: &'static [Self] = &[
        Self::Button,
        Self::TextInput,
        Self::Checkbox,
        Self::Toggle,
        Self::SegmentedControl,
        Self::Slider,
        Self::Panel,
        Self::List,
        Self::Menu,
        Self::Tabs,
        Self::Toast,
        Self::Table,
        Self::Dialog,
        Self::Tooltip,
        Self::Progress,
        Self::Toolbar,
    ];

    /// Exact TOML/JSON table key in [`ThemeConfig`].
    pub const fn key(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::TextInput => "text_input",
            Self::Checkbox => "checkbox",
            Self::Toggle => "toggle",
            Self::SegmentedControl => "segmented_control",
            Self::Slider => "slider",
            Self::Panel => "panel",
            Self::List => "list",
            Self::Menu => "menu",
            Self::Tabs => "tabs",
            Self::Toast => "toast",
            Self::Table => "table",
            Self::Dialog => "dialog",
            Self::Tooltip => "tooltip",
            Self::Progress => "progress",
            Self::Toolbar => "toolbar",
        }
    }

    /// Human-readable widget section name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::TextInput => "Text Input",
            Self::Checkbox => "Checkbox",
            Self::Toggle => "Toggle",
            Self::SegmentedControl => "Segmented Control",
            Self::Slider => "Slider",
            Self::Panel => "Panel",
            Self::List => "List",
            Self::Menu => "Menu",
            Self::Tabs => "Tabs",
            Self::Toast => "Toast",
            Self::Table => "Table",
            Self::Dialog => "Dialog",
            Self::Tooltip => "Tooltip",
            Self::Progress => "Progress",
            Self::Toolbar => "Toolbar",
        }
    }

    /// Category for badge display.
    pub const fn category(self) -> WidgetCategory {
        match self {
            Self::Button | Self::Toolbar => WidgetCategory::Actions,
            Self::TextInput
            | Self::Checkbox
            | Self::Toggle
            | Self::SegmentedControl
            | Self::Slider => WidgetCategory::Inputs,
            Self::Panel | Self::Dialog => WidgetCategory::Containers,
            Self::Tabs => WidgetCategory::Navigation,
            Self::Menu | Self::Tooltip => WidgetCategory::Overlays,
            Self::List | Self::Table => WidgetCategory::Data,
            Self::Toast | Self::Progress => WidgetCategory::Feedback,
        }
    }

    /// Returns `true` for the three widget sections that accept an optical
    /// `material: Option<Material>` slot (`panel`, `menu`, `tooltip`).
    pub const fn supports_material(self) -> bool {
        matches!(self, Self::Panel | Self::Menu | Self::Tooltip)
    }

    /// Index inside [`Self::ALL`].
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(0)
    }

    /// Lookup from dropdown index.
    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Button)
    }
}

/// Typed value descriptor for an editable field on a widget sub-theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WidgetFieldKind {
    /// Editable color slot.
    Color(Color),
    /// Editable numeric metric with soft slider track bounds and hard input bounds.
    Number {
        value: f32,
        min: f32,
        max: f32,
        bounds: Bounds,
        step: f32,
        precision: usize,
    },
    /// Editable string-serialized enum choice (`(serialized_value, display_label)`).
    Choice {
        selected: usize,
        options: &'static [(&'static str, &'static str)],
    },
}

/// Single editable field descriptor returned by [`widget_section_specs`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetFieldSpec {
    /// Exact TOML/JSON field key within the widget's table.
    pub field: &'static str,
    /// Human-readable control label.
    pub label: &'static str,
    /// Current resolved value and editor type.
    pub kind: WidgetFieldKind,
}

/// Returns the editable color and geometry fields for `section` populated from
/// `resolved`.
pub fn widget_section_specs(
    section: WidgetSection,
    resolved: &ThemeConfig,
) -> Vec<WidgetFieldSpec> {
    let c = &resolved.colors;
    let col = |field: &'static str, label: &'static str, color: Color| WidgetFieldSpec {
        field,
        label,
        kind: WidgetFieldKind::Color(color),
    };
    let positive = NON_NEGATIVE.at_least(1.0);
    let num = |field: &'static str,
               label: &'static str,
               value: f32,
               min: f32,
               max: f32,
               bounds: Bounds,
               step: f32,
               precision: usize| WidgetFieldSpec {
        field,
        label,
        kind: WidgetFieldKind::Number {
            value,
            min,
            max,
            bounds,
            step,
            precision,
        },
    };

    match section {
        WidgetSection::Button => {
            let b = &resolved.button;
            let pbg = b.primary_background.unwrap_or(c.primary);
            vec![
                col("primary_background", "Primary Fill", pbg),
                col(
                    "primary_hover",
                    "Primary Hover",
                    b.primary_hover.unwrap_or(pbg),
                ),
                col(
                    "primary_pressed",
                    "Primary Pressed",
                    b.primary_pressed.unwrap_or(pbg),
                ),
                col(
                    "primary_text",
                    "Primary Ink",
                    b.primary_text.unwrap_or_else(|| best_ink(pbg)),
                ),
                col(
                    "secondary_background",
                    "Secondary Fill",
                    b.secondary_background.unwrap_or(Color::TRANSPARENT),
                ),
                col(
                    "secondary_text",
                    "Secondary Ink",
                    b.secondary_text.unwrap_or(c.primary),
                ),
                col(
                    "danger_background",
                    "Danger Fill",
                    b.danger_background.unwrap_or(c.error),
                ),
                col(
                    "disabled_background",
                    "Disabled Fill",
                    b.disabled_background.unwrap_or(c.disabled),
                ),
                col(
                    "disabled_text",
                    "Disabled Ink",
                    b.disabled_text.unwrap_or(c.text_tertiary),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    b.corner_radius,
                    0.0,
                    32.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num("height", "Height", b.height, 22.0, 52.0, positive, 1.0, 0),
                num(
                    "border_width",
                    "Border Width",
                    b.border_width,
                    0.0,
                    4.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "gradient_strength",
                    "Gradient Strength",
                    b.gradient_strength,
                    0.0,
                    0.25,
                    UNIT,
                    0.01,
                    2,
                ),
            ]
        }
        WidgetSection::TextInput => {
            let t = &resolved.text_input;
            vec![
                col(
                    "background",
                    "Background",
                    t.background.unwrap_or(c.surface),
                ),
                col("border_color", "Border", t.border_color.unwrap_or(c.border)),
                col(
                    "focus_border_color",
                    "Focus Border",
                    t.focus_border_color.unwrap_or(c.primary),
                ),
                col("text_color", "Text Ink", t.text_color.unwrap_or(c.text)),
                col(
                    "placeholder_color",
                    "Placeholder",
                    t.placeholder_color.unwrap_or(c.text_tertiary),
                ),
                col(
                    "selection_color",
                    "Selection Wash",
                    t.selection_color.unwrap_or(c.selection),
                ),
                col(
                    "cursor_color",
                    "Caret Color",
                    t.cursor_color.unwrap_or(c.primary),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    t.corner_radius,
                    0.0,
                    26.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num("height", "Height", t.height, 24.0, 52.0, positive, 1.0, 0),
                num(
                    "border_width",
                    "Border Width",
                    t.border_width,
                    0.0,
                    4.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Checkbox => {
            let ch = &resolved.checkbox;
            let chk = ch.checked_background.unwrap_or(c.primary);
            vec![
                col(
                    "unchecked_background",
                    "Unchecked Fill",
                    ch.unchecked_background.unwrap_or(c.surface),
                ),
                col(
                    "unchecked_border",
                    "Unchecked Border",
                    ch.unchecked_border.unwrap_or(c.text_secondary),
                ),
                col("checked_background", "Checked Fill", chk),
                col(
                    "check_color",
                    "Checkmark Ink",
                    ch.check_color.unwrap_or_else(|| best_ink(chk)),
                ),
                num("size", "Box Size", ch.size, 14.0, 28.0, positive, 1.0, 0),
                num(
                    "corner_radius",
                    "Corner Radius",
                    ch.corner_radius,
                    0.0,
                    14.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Toggle => {
            let tg = &resolved.toggle;
            vec![
                col("on_color", "Track On", tg.on_color.unwrap_or(c.primary)),
                col("off_color", "Track Off", tg.off_color.unwrap_or(c.disabled)),
                col(
                    "knob_color",
                    "Knob Color",
                    tg.knob_color.unwrap_or(Color::WHITE),
                ),
                col(
                    "off_border_color",
                    "Off Border",
                    tg.off_border_color.unwrap_or(c.border),
                ),
                num(
                    "track_width",
                    "Track Width",
                    tg.track_width,
                    28.0,
                    64.0,
                    positive,
                    1.0,
                    0,
                ),
                num(
                    "track_height",
                    "Track Height",
                    tg.track_height,
                    16.0,
                    36.0,
                    positive,
                    1.0,
                    0,
                ),
            ]
        }
        WidgetSection::SegmentedControl => {
            const STYLE_OPTIONS: &[(&str, &str)] = &[
                ("track", "Track (Sliding Pill)"),
                ("joined", "Joined (Flush Capsule)"),
            ];
            let sc = &resolved.segmented_control;
            let is_joined = sc.style == SegmentedControlStyle::Joined;
            let default_border_w = if is_joined {
                1.0
            } else {
                resolved.button.border_width
            };
            let default_track_pad = sc.track_padding.unwrap_or(2.0);
            vec![
                WidgetFieldSpec {
                    field: "style",
                    label: "Layout Style",
                    kind: WidgetFieldKind::Choice {
                        selected: usize::from(is_joined),
                        options: STYLE_OPTIONS,
                    },
                },
                col(
                    "track_background",
                    "Track Fill",
                    sc.track_background.unwrap_or(c.background),
                ),
                col(
                    "track_border",
                    "Track Border",
                    sc.track_border.unwrap_or(c.border),
                ),
                col(
                    "active_background",
                    "Active Fill",
                    sc.active_background.unwrap_or(c.selection),
                ),
                col(
                    "active_border",
                    "Active Border",
                    sc.active_border
                        .unwrap_or_else(|| c.primary.with_alpha(0.55)),
                ),
                col(
                    "active_text",
                    "Active Ink",
                    sc.active_text.unwrap_or(c.text),
                ),
                col(
                    "inactive_text",
                    "Inactive Ink",
                    sc.inactive_text.unwrap_or(c.text_secondary),
                ),
                num(
                    "padding_horizontal",
                    "Segment Padding",
                    sc.padding_horizontal
                        .unwrap_or(resolved.button.padding_horizontal),
                    4.0,
                    28.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
                num(
                    "border_width",
                    "Border Width",
                    sc.border_width.unwrap_or(default_border_w),
                    0.0,
                    4.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "track_padding",
                    "Track Inset",
                    default_track_pad,
                    0.0,
                    8.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "segment_gap",
                    "Segment Gap",
                    sc.segment_gap.unwrap_or(default_track_pad),
                    0.0,
                    12.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Slider => {
            let sl = &resolved.slider;
            vec![
                col(
                    "track_background",
                    "Track Background",
                    sl.track_background.unwrap_or(c.disabled),
                ),
                col(
                    "track_fill",
                    "Active Track Fill",
                    sl.track_fill.unwrap_or(c.primary),
                ),
                num(
                    "track_height",
                    "Track Height",
                    sl.track_height,
                    2.0,
                    12.0,
                    positive,
                    0.5,
                    1,
                ),
                num(
                    "track_radius",
                    "Track Radius",
                    sl.track_radius,
                    0.0,
                    8.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Panel => {
            let p = &resolved.panel;
            vec![
                col(
                    "background",
                    "Background",
                    p.background.unwrap_or(c.surface),
                ),
                col("border_color", "Border", p.border_color.unwrap_or(c.border)),
                col(
                    "shadow_color",
                    "Shadow Color",
                    p.shadow_color.unwrap_or(Color::BLACK.with_alpha(0.25)),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    p.corner_radius,
                    0.0,
                    32.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
                num(
                    "border_width",
                    "Border Width",
                    p.border_width,
                    0.0,
                    4.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "padding",
                    "Padding",
                    p.padding,
                    0.0,
                    32.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
                num(
                    "glass_blur",
                    "Glass Blur",
                    p.glass_blur,
                    0.0,
                    40.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
                num(
                    "shadow",
                    "Shadow Blur",
                    p.shadow,
                    0.0,
                    36.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
            ]
        }
        WidgetSection::List => {
            let l = &resolved.list;
            let sbg = l.selected_background.unwrap_or(c.primary);
            vec![
                col(
                    "hover_background",
                    "Hover Fill",
                    l.hover_background.unwrap_or(c.hover_overlay),
                ),
                col("selected_background", "Selected Fill", sbg),
                col(
                    "selected_text",
                    "Selected Ink",
                    l.selected_text.unwrap_or_else(|| best_ink(sbg)),
                ),
                col(
                    "stripe_color",
                    "Row Stripe",
                    l.stripe_color.unwrap_or(c.row_stripe),
                ),
                num(
                    "item_height",
                    "Item Height",
                    l.item_height,
                    22.0,
                    56.0,
                    positive,
                    1.0,
                    0,
                ),
                num(
                    "item_radius",
                    "Item Radius",
                    l.item_radius,
                    0.0,
                    16.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "highlight_inset",
                    "Highlight Inset",
                    l.highlight_inset,
                    0.0,
                    12.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Menu => {
            let m = &resolved.menu;
            let sbg = m.selected_background.unwrap_or(c.primary);
            vec![
                col(
                    "background",
                    "Background",
                    m.background.unwrap_or(c.surface_elevated),
                ),
                col("border_color", "Border", m.border_color.unwrap_or(c.border)),
                col(
                    "hover_background",
                    "Hover Fill",
                    m.hover_background.unwrap_or(sbg),
                ),
                col("selected_background", "Selected Fill", sbg),
                col(
                    "selected_text",
                    "Selected Ink",
                    m.selected_text.unwrap_or_else(|| best_ink(sbg)),
                ),
                col(
                    "separator_color",
                    "Separator",
                    m.separator_color.unwrap_or(c.divider),
                ),
                col(
                    "shortcut_color",
                    "Shortcut Ink",
                    m.shortcut_color.unwrap_or(c.text_secondary),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    m.corner_radius,
                    0.0,
                    20.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "item_radius",
                    "Item Radius",
                    m.item_radius,
                    0.0,
                    12.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "glass_blur",
                    "Glass Blur",
                    m.glass_blur,
                    0.0,
                    40.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
            ]
        }
        WidgetSection::Tabs => {
            let tb = &resolved.tabs;
            vec![
                col(
                    "indicator_color",
                    "Indicator",
                    tb.indicator_color.unwrap_or(c.primary),
                ),
                col(
                    "active_text",
                    "Active Ink",
                    tb.active_text.unwrap_or(c.primary),
                ),
                col(
                    "inactive_text",
                    "Inactive Ink",
                    tb.inactive_text.unwrap_or(c.text_secondary),
                ),
                col(
                    "hover_background",
                    "Hover Fill",
                    tb.hover_background.unwrap_or(c.hover_overlay),
                ),
                num("height", "Height", tb.height, 26.0, 52.0, positive, 1.0, 0),
                num(
                    "indicator_height",
                    "Indicator Thickness",
                    tb.indicator_height,
                    1.0,
                    6.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Toast => {
            let ts = &resolved.toast;
            vec![
                col(
                    "background",
                    "Background",
                    ts.background.unwrap_or(c.surface_elevated),
                ),
                col("text_color", "Text Ink", ts.text_color.unwrap_or(c.text)),
                col(
                    "info_background",
                    "Info Fill",
                    ts.info_background.unwrap_or(c.primary),
                ),
                col(
                    "success_background",
                    "Success Fill",
                    ts.success_background.unwrap_or(c.success),
                ),
                col(
                    "warning_background",
                    "Warning Fill",
                    ts.warning_background.unwrap_or(c.warning),
                ),
                col(
                    "error_background",
                    "Error Fill",
                    ts.error_background.unwrap_or(c.error),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    ts.corner_radius,
                    0.0,
                    24.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Table => {
            let tbl = &resolved.table;
            vec![
                col(
                    "header_background",
                    "Header Fill",
                    tbl.header_background.unwrap_or(c.surface),
                ),
                col(
                    "header_text_color",
                    "Header Ink",
                    tbl.header_text_color.unwrap_or(c.text_secondary),
                ),
                col(
                    "border_color",
                    "Border",
                    tbl.border_color.unwrap_or(c.divider),
                ),
                col(
                    "stripe_color",
                    "Stripe Fill",
                    tbl.stripe_color.unwrap_or(c.row_stripe),
                ),
                col(
                    "resize_handle_color",
                    "Resize Handle",
                    tbl.resize_handle_color.unwrap_or(c.primary),
                ),
                num(
                    "header_height",
                    "Header Height",
                    tbl.header_height,
                    24.0,
                    52.0,
                    positive,
                    1.0,
                    0,
                ),
                num(
                    "row_height",
                    "Row Height",
                    tbl.row_height,
                    22.0,
                    52.0,
                    positive,
                    1.0,
                    0,
                ),
            ]
        }
        WidgetSection::Dialog => {
            let d = &resolved.dialog;
            vec![
                col(
                    "background",
                    "Background",
                    d.background.unwrap_or(c.surface_elevated),
                ),
                col("border_color", "Border", d.border_color.unwrap_or(c.border)),
                col("title_color", "Title Ink", d.title_color.unwrap_or(c.text)),
                col(
                    "body_color",
                    "Body Ink",
                    d.body_color.unwrap_or(c.text_secondary),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    d.corner_radius,
                    0.0,
                    28.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
                num(
                    "padding",
                    "Padding",
                    d.padding,
                    0.0,
                    40.0,
                    NON_NEGATIVE,
                    1.0,
                    0,
                ),
            ]
        }
        WidgetSection::Tooltip => {
            let tt = &resolved.tooltip;
            vec![
                col(
                    "background",
                    "Background",
                    tt.background.unwrap_or(c.surface_elevated),
                ),
                col("text_color", "Text Ink", tt.text_color.unwrap_or(c.text)),
                col(
                    "border_color",
                    "Border",
                    tt.border_color.unwrap_or(c.border),
                ),
                num(
                    "corner_radius",
                    "Corner Radius",
                    tt.corner_radius,
                    0.0,
                    16.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
                num(
                    "border_width",
                    "Border Width",
                    tt.border_width,
                    0.0,
                    3.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Progress => {
            let pr = &resolved.progress;
            vec![
                col(
                    "track_color",
                    "Track Fill",
                    pr.track_color.unwrap_or(c.disabled),
                ),
                col("fill_color", "Bar Fill", pr.fill_color.unwrap_or(c.primary)),
                col(
                    "spinner_color",
                    "Spinner Color",
                    pr.spinner_color.unwrap_or(c.primary),
                ),
                num(
                    "bar_height",
                    "Bar Height",
                    pr.bar_height,
                    2.0,
                    16.0,
                    positive,
                    0.5,
                    1,
                ),
                num(
                    "bar_radius",
                    "Bar Radius",
                    pr.bar_radius,
                    0.0,
                    8.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
        WidgetSection::Toolbar => {
            let tb = &resolved.toolbar;
            vec![
                col(
                    "background",
                    "Background",
                    tb.background.unwrap_or(c.surface),
                ),
                col(
                    "border_color",
                    "Border",
                    tb.border_color.unwrap_or(c.border),
                ),
                col(
                    "separator_color",
                    "Separator",
                    tb.separator_color.unwrap_or(c.divider),
                ),
                col(
                    "active_background",
                    "Active Pill Fill",
                    tb.active_background.unwrap_or(c.selection),
                ),
                col(
                    "active_text",
                    "Active Ink",
                    tb.active_text.unwrap_or(c.primary),
                ),
                num("height", "Height", tb.height, 28.0, 56.0, positive, 1.0, 0),
                num(
                    "item_radius",
                    "Item Radius",
                    tb.item_radius,
                    0.0,
                    14.0,
                    NON_NEGATIVE,
                    0.5,
                    1,
                ),
            ]
        }
    }
}

// =============================================================================
// 8-Pair WCAG Contrast Audit
// =============================================================================

/// How [`ContrastAudit::auto_fix`] remediates a failing [`ContrastCheck`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContrastFixTarget {
    /// Adjust a semantic `[colors]` foreground role (raising alpha first if translucent).
    ForegroundRole(ThemeColorRole),
    /// Adjust the primary accent background (or explicit widget background override).
    AccentBackground {
        section: &'static str,
        bg_field: &'static str,
    },
    /// Adjust a widget text color over a multi-stop `ButtonSurface` gradient.
    WidgetText {
        section: &'static str,
        text_field: &'static str,
    },
}

/// Returns `true` when two colors are effectively identical in linear RGBA.
fn colors_match(a: Color, b: Color) -> bool {
    (a.linear_r() - b.linear_r()).abs() < 1e-3
        && (a.linear_g() - b.linear_g()).abs() < 1e-3
        && (a.linear_b() - b.linear_b()).abs() < 1e-3
        && (a.alpha() - b.alpha()).abs() < 1e-3
}

/// Human-readable token label for [`ThemeColorRole`] in Fix button tooltips.
fn color_role_display_name(role: ThemeColorRole) -> &'static str {
    match role {
        ThemeColorRole::Primary => "Primary accent",
        ThemeColorRole::Secondary => "Secondary color",
        ThemeColorRole::Background => "Background",
        ThemeColorRole::Surface => "Surface",
        ThemeColorRole::SurfaceElevated => "Elevated surface",
        ThemeColorRole::Text => "Primary text",
        ThemeColorRole::TextSecondary => "Secondary text",
        ThemeColorRole::TextTertiary => "Tertiary text",
        ThemeColorRole::Disabled => "Disabled fill",
        ThemeColorRole::Error => "Error color",
        ThemeColorRole::Success => "Success color",
        ThemeColorRole::Warning => "Warning color",
        ThemeColorRole::Border => "Border",
        ThemeColorRole::Divider => "Divider",
        ThemeColorRole::FocusRing => "Focus Ring",
        ThemeColorRole::Selection => "Selection",
        ThemeColorRole::HoverOverlay => "Hover overlay",
        ThemeColorRole::PressOverlay => "Press overlay",
        ThemeColorRole::RowStripe => "Row stripe",
        _ => "Color",
    }
}

/// Samples a `ButtonSurface::fill` gradient at its vertical midpoint (`t = 0.5`)
/// and composites translucent stops over `backdrop`.
fn surface_mid_fill(stops: &[(Color, f32)], backdrop: Color) -> Option<Color> {
    if stops.is_empty() {
        return None;
    }
    let mid = 0.5_f32;
    let at_mid: Vec<Color> = stops
        .iter()
        .filter(|(_, p)| (*p - mid).abs() <= 1e-4)
        .map(|(c, _)| *c)
        .collect();
    let raw = if !at_mid.is_empty() {
        let n = at_mid.len() as f32;
        let (r, g, b, a) = at_mid.iter().fold((0.0, 0.0, 0.0, 0.0), |acc, c| {
            (
                acc.0 + c.linear_r(),
                acc.1 + c.linear_g(),
                acc.2 + c.linear_b(),
                acc.3 + c.alpha(),
            )
        });
        Color::linear(r / n, g / n, b / n, a / n)
    } else {
        let lower = stops
            .iter()
            .filter(|(_, p)| *p <= mid)
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let upper = stops
            .iter()
            .filter(|(_, p)| *p >= mid)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match (lower, upper) {
            (Some(&(c0, p0)), Some(&(c1, p1))) if (p1 - p0).abs() > 1e-6 => {
                let t = ((mid - p0) / (p1 - p0)).clamp(0.0, 1.0);
                Color::linear(
                    c0.linear_r() + (c1.linear_r() - c0.linear_r()) * t,
                    c0.linear_g() + (c1.linear_g() - c0.linear_g()) * t,
                    c0.linear_b() + (c1.linear_b() - c0.linear_b()) * t,
                    c0.alpha() + (c1.alpha() - c0.alpha()) * t,
                )
            }
            (Some(&(c, _)), _) | (_, Some(&(c, _))) => c,
            (None, None) => stops[0].0,
        }
    };
    if raw.alpha() < 0.9999 {
        Some(composite_over(raw, backdrop.with_alpha(1.0)))
    } else {
        Some(raw)
    }
}

/// Single foreground-on-background contrast check.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContrastCheck {
    /// Human-readable check name (e.g. `"Text / Surface"`).
    pub label: &'static str,
    /// Primary semantic color role that owns the foreground, if directly editable.
    pub fg_role: Option<ThemeColorRole>,
    /// Evaluated foreground color.
    pub fg: Color,
    /// Evaluated background color.
    pub bg: Color,
    /// WCAG 2.1 contrast ratio (`1.0..=21.0`, alpha-composited).
    pub ratio: f32,
    /// Minimum target ratio for this pair to pass.
    pub target: f32,
    /// Conformance grade (`Fail`, `AaLarge`, `Aa`, `Aaa`).
    pub grade: ContrastGrade,
    /// `true` when `ratio >= target`.
    pub passes: bool,
    fix_target: ContrastFixTarget,
}

impl ContrastCheck {
    /// Target-aware status badge text (`"AAA"`, `"AA"`, `"AA UI"`, `"OK"`, or `"Fail"`).
    ///
    /// Unlike [`ContrastGrade::label`], this respects each check's actual target
    /// so passing non-text UI or hairline border checks never display `"Fail"`.
    pub fn status_label(&self) -> &'static str {
        if !self.passes {
            return "Fail";
        }
        if self.target >= 4.5 {
            if self.ratio >= 7.0 { "AAA" } else { "AA" }
        } else if self.target >= 3.0 {
            if self.ratio >= 7.0 {
                "AAA"
            } else if self.ratio >= 4.5 {
                "AA"
            } else {
                "AA UI"
            }
        } else {
            "OK"
        }
    }

    /// Plain-language explanation of which token [`ContrastAudit::auto_fix`]
    /// will modify for this check (shown as the `Fix` button tooltip).
    pub fn fix_summary(&self) -> String {
        match self.fix_target {
            ContrastFixTarget::ForegroundRole(role) => {
                let name = color_role_display_name(role);
                if self.fg.alpha() < 0.9999
                    && contrast_ratio(self.fg.with_alpha(1.0), self.bg) >= self.target
                {
                    format!("Raises {name} opacity to reach {:.1}:1", self.target)
                } else {
                    format!("Adjusts {name} lightness to reach {:.1}:1", self.target)
                }
            }
            ContrastFixTarget::AccentBackground { .. } => format!(
                "Adjusts Primary accent to reach {:.1}:1 (updates accent-backed controls)",
                self.target
            ),
            ContrastFixTarget::WidgetText {
                section: "button", ..
            } => format!("Adjusts Button primary text to reach {:.1}:1", self.target),
            ContrastFixTarget::WidgetText {
                section: "list", ..
            } => format!("Adjusts Selected list text to reach {:.1}:1", self.target),
            ContrastFixTarget::WidgetText { .. } => {
                format!("Adjusts control text to reach {:.1}:1", self.target)
            }
        }
    }
}

/// Complete 8-pair contrast health report for a resolved [`ThemeConfig`].
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastAudit {
    /// Ordered list of load-bearing UI foreground/background checks.
    pub checks: Vec<ContrastCheck>,
}

impl ContrastAudit {
    /// Evaluates the 8 canonical UI contrast pairs on `cfg` using standard WCAG AA targets.
    pub fn evaluate(cfg: &ThemeConfig) -> Self {
        Self::evaluate_with_targets(cfg, 4.5, 3.0, 1.12, 3.0)
    }

    /// Evaluates the 8 canonical UI contrast pairs on `cfg` using stricter WCAG AAA
    /// high-contrast targets (7:1 for body/secondary/control ink, 4.5:1 for tertiary
    /// text and focus rings, 3:1 for borders).
    pub fn evaluate_high_contrast(cfg: &ThemeConfig) -> Self {
        Self::evaluate_with_targets(cfg, 7.0, 4.5, 3.0, 4.5)
    }

    /// Evaluates the 8 canonical UI contrast pairs for the given [`ThemeLayer`].
    pub fn evaluate_for_layer(cfg: &ThemeConfig, layer: ThemeLayer) -> Self {
        match layer {
            ThemeLayer::Standard => Self::evaluate(cfg),
            ThemeLayer::HighContrast => Self::evaluate_high_contrast(cfg),
        }
    }

    fn evaluate_with_targets(
        cfg: &ThemeConfig,
        text_target: f32,
        tertiary_target: f32,
        border_target: f32,
        focus_target: f32,
    ) -> Self {
        let c = &cfg.colors;
        let btn_surface_bg = if cfg.button.primary_background.is_none() {
            cfg.button
                .primary_surface
                .as_ref()
                .and_then(|surf| surface_mid_fill(&surf.fill, c.surface))
        } else {
            None
        };
        let btn_bg = cfg
            .button
            .primary_background
            .or(btn_surface_bg)
            .unwrap_or(c.primary);
        let btn_fg = cfg.button.primary_text.unwrap_or_else(|| best_ink(btn_bg));
        // Only target the global `colors.primary` token when the button fill
        // actually matches `colors.primary`. Non-solid faces (e.g. Breeze's
        // lightly tinted default button or Aqua/Vista gradient surfaces) keep
        // their fill and adjust `button.primary_text` instead.
        let btn_fix = if btn_surface_bg.is_none() && colors_match(btn_bg, c.primary) {
            ContrastFixTarget::AccentBackground {
                section: "button",
                bg_field: "primary_background",
            }
        } else {
            ContrastFixTarget::WidgetText {
                section: "button",
                text_field: "primary_text",
            }
        };
        let sel_bg = cfg.list.selected_background.unwrap_or(c.primary);
        let sel_fg = cfg.list.selected_text.unwrap_or_else(|| best_ink(sel_bg));
        let sel_fix = if colors_match(sel_bg, c.primary) {
            ContrastFixTarget::AccentBackground {
                section: "list",
                bg_field: "selected_background",
            }
        } else {
            ContrastFixTarget::WidgetText {
                section: "list",
                text_field: "selected_text",
            }
        };

        let make = |label: &'static str,
                    fg_role: Option<ThemeColorRole>,
                    fg: Color,
                    bg: Color,
                    target: f32,
                    fix_target: ContrastFixTarget|
         -> ContrastCheck {
            let ratio = contrast_ratio(fg, bg);
            ContrastCheck {
                label,
                fg_role,
                fg,
                bg,
                ratio,
                target,
                grade: ContrastGrade::from_ratio(ratio),
                passes: ratio + 0.01 >= target,
                fix_target,
            }
        };

        Self {
            checks: vec![
                make(
                    "Text / Background",
                    Some(ThemeColorRole::Text),
                    c.text,
                    c.background,
                    text_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::Text),
                ),
                make(
                    "Text / Surface",
                    Some(ThemeColorRole::Text),
                    c.text,
                    c.surface,
                    text_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::Text),
                ),
                make(
                    "Secondary / Surface",
                    Some(ThemeColorRole::TextSecondary),
                    c.text_secondary,
                    c.surface,
                    text_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::TextSecondary),
                ),
                make(
                    "Tertiary / Surface",
                    Some(ThemeColorRole::TextTertiary),
                    c.text_tertiary,
                    c.surface,
                    tertiary_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::TextTertiary),
                ),
                make(
                    "Primary Button Ink",
                    None,
                    btn_fg,
                    btn_bg,
                    text_target,
                    btn_fix,
                ),
                make(
                    "Selected List Ink",
                    None,
                    sel_fg,
                    sel_bg,
                    text_target,
                    sel_fix,
                ),
                // Decorative card/panel hairlines are exempt from WCAG 1.4.11's
                // 3:1 control-boundary rule, and light-mode hairlines in linear
                // blending naturally sit around 1.13–1.25:1; 1.12:1 catches
                // invisible borders without falsely failing standard light themes.
                make(
                    "Border / Surface",
                    Some(ThemeColorRole::Border),
                    c.border,
                    c.surface,
                    border_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::Border),
                ),
                make(
                    "Focus Ring / Surface",
                    Some(ThemeColorRole::FocusRing),
                    cfg.focus_ring.color,
                    c.surface,
                    focus_target,
                    ContrastFixTarget::ForegroundRole(ThemeColorRole::FocusRing),
                ),
            ],
        }
    }

    /// Number of checks passing their target ratio.
    pub fn passing_count(&self) -> usize {
        self.checks.iter().filter(|c| c.passes).count()
    }

    /// Total number of evaluated checks.
    pub fn total_count(&self) -> usize {
        self.checks.len()
    }

    /// Returns `true` when every check passes.
    pub fn all_pass(&self) -> bool {
        self.checks.iter().all(|c| c.passes)
    }

    /// Minimally adjusts alpha (for translucent tokens) or lightness in `doc`
    /// to make check `idx` pass its target contrast ratio. Returns `true` if
    /// `doc` was modified.
    pub fn auto_fix(&self, doc: &mut ThemeDocument, idx: usize) -> bool {
        let Some(check) = self.checks.get(idx) else {
            return false;
        };
        if check.passes {
            return false;
        }
        // Small headroom so 8-bit `#RRGGBB`/`#RRGGBBAA` quantization never
        // rounds a fixed color back just below `check.target`.
        let target = check.target + 0.05;
        match check.fix_target {
            ContrastFixTarget::ForegroundRole(role) => {
                let fixed = nudge_for_contrast(check.fg, check.bg, target);
                doc.set_color_override(role, fixed);
                true
            }
            ContrastFixTarget::AccentBackground { section, bg_field } => {
                let fixed_bg = nudge_for_contrast(check.bg, check.fg, target);
                if doc.has_nested_field(section, bg_field) {
                    doc.set_nested_field(
                        section,
                        bg_field,
                        serde_json::Value::String(format_color_hex(fixed_bg)),
                    );
                } else {
                    doc.set_color_override(ThemeColorRole::Primary, fixed_bg);
                }
                true
            }
            ContrastFixTarget::WidgetText {
                section,
                text_field,
            } => {
                let fixed_fg = nudge_for_contrast(check.fg, check.bg, target);
                doc.set_nested_field(
                    section,
                    text_field,
                    serde_json::Value::String(format_color_hex(fixed_fg)),
                );
                true
            }
        }
    }
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_ui::ThemePolarity;

    #[test]
    fn sparse_document_roundtrips_through_toml_and_json() {
        let mut doc = ThemeDocument::from_builtin("obsidian");
        doc.name = "Midnight Amber".to_string();
        doc.seed = Some(ThemeSeed::build(|s| {
            s.polarity = ThemePolarity::Dark;
            s.neutral_hue = 235.0;
            s.neutral_chroma = 0.015;
            s.surface_contrast = 1.15;
            s.accent = Color::hex(0xF1CF88);
            s.success = None;
            s.warning = None;
            s.error = None;
            s.radius_scale = 1.25;
            s.spacing_scale = 1.0;
            s.type_scale_factor = 1.0;
        }));
        doc.set_color_override(ThemeColorRole::Surface, Color::hex(0x212026));
        doc.set_nested_field("radii", "md", serde_json::json!(8.0));

        for format in [ThemeFileFormat::Toml, ThemeFileFormat::Json] {
            doc.format = format;
            let src = doc.to_source().expect("serializes");
            assert!(
                src.lines().count() < 50,
                "sparse output should stay concise, got {} lines",
                src.lines().count()
            );

            let parsed = ThemeDocument::from_source("Fallback", format, &src).expect("parses");
            assert_eq!(parsed.name, "Midnight Amber");
            assert_eq!(parsed.base, "obsidian");
            assert!(parsed.seed.is_some());
            assert!(parsed.has_color_override(ThemeColorRole::Surface));
            assert!(parsed.has_nested_field("radii", "md"));

            let resolved = parsed.resolve().expect("resolves");
            assert_eq!(
                format_color_hex(resolved.colors.surface),
                "#212026",
                "explicit surface override survived round-trip"
            );
            assert_eq!(
                format_color_hex(resolved.toggle.on_color.unwrap()),
                "#F1CF88",
                "seed accent cascaded to toggle"
            );
        }
    }

    #[test]
    fn contrast_audit_detects_low_contrast_and_auto_fix_remediates() {
        let mut doc = ThemeDocument::from_builtin("obsidian");
        // Deliberately unreadable secondary text on dark surface
        doc.set_color_override(ThemeColorRole::TextSecondary, Color::hex(0x2A2A2E));

        let resolved = doc.resolve().expect("resolves");
        let audit = ContrastAudit::evaluate(&resolved);
        let sec_idx = audit
            .checks
            .iter()
            .position(|c| c.fg_role == Some(ThemeColorRole::TextSecondary))
            .expect("secondary check");
        assert!(!audit.checks[sec_idx].passes);

        assert!(audit.auto_fix(&mut doc, sec_idx));
        let fixed_cfg = doc.resolve().expect("resolves after fix");
        let fixed_audit = ContrastAudit::evaluate(&fixed_cfg);
        assert!(
            fixed_audit.checks[sec_idx].passes,
            "auto_fix should bring secondary text up to >= 4.5:1, got {:.2}",
            fixed_audit.checks[sec_idx].ratio
        );
    }

    #[test]
    fn reset_all_overrides_clears_seed_and_fields() {
        let mut doc = ThemeDocument::from_builtin("frosted");
        doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x7C3AED));
        doc.font_family = Some("IBM Plex Sans".to_string());
        assert_eq!(doc.override_count(), 2);

        doc.reset_all_overrides();
        assert_eq!(doc.override_count(), 0);
        assert_eq!(doc.base, "frosted");
    }

    #[test]
    fn palette_refs_and_material_bindings_roundtrip_and_prune() {
        let mut doc = ThemeDocument::from_builtin("obsidian");
        let key = doc
            .set_palette_entry("Brand Gold", Color::hex(0xF1CF88))
            .expect("normalized key");
        assert_eq!(key, "brand_gold");
        doc.set_color_palette_ref(ThemeColorRole::Primary, &key);
        assert_eq!(
            doc.color_palette_ref(ThemeColorRole::Primary),
            Some("brand_gold")
        );

        let mut mats = BTreeMap::new();
        let mut def = MaterialDef::default();
        def.config.corner_smoothing = 0.65;
        mats.insert("Panel Glass".to_string(), def);
        doc.bind_widget_material(WidgetSection::Panel, Some("Panel Glass"), &mats);
        assert_eq!(
            doc.bound_widget_material(WidgetSection::Panel),
            Some("Panel Glass")
        );

        let toml_src = doc.to_source().expect("serializes");
        let reparsed =
            ThemeDocument::from_source("Test", ThemeFileFormat::Toml, &toml_src).expect("parses");
        let resolved = reparsed.resolve().expect("resolves");
        assert_eq!(format_color_hex(resolved.colors.primary), "#F1CF88");
        assert!(resolved.panel.material.is_some());

        // Deleting palette entry replaces $ref with concrete hex so theme stays valid.
        let mut doc2 = reparsed;
        doc2.remove_palette_entry("brand_gold");
        assert_eq!(doc2.color_palette_ref(ThemeColorRole::Primary), None);
        assert_eq!(
            format_color_hex(doc2.resolve().expect("still valid").colors.primary),
            "#F1CF88"
        );

        // Unbinding material prunes unused [materials] entry.
        doc2.bind_widget_material(WidgetSection::Panel, None, &mats);
        assert!(doc2.materials.is_empty());
    }

    #[test]
    fn diff_target_inverted_polarity_flips_light_dark() {
        let doc = ThemeDocument::from_builtin("obsidian");
        let resolved = doc.resolve().expect("resolves");
        let (lbl, inverted) = doc.resolve_diff_reference(
            &DiffTarget::InvertedPolarity,
            &resolved,
            None,
            ThemePole::Light,
        );
        assert_eq!(lbl, "Light Appearance");
        assert!(inverted.colors.background.luminance() > 0.5);
    }

    #[test]
    fn paired_dark_companion_synthesis_and_contrast_warning_count() {
        let mut light_doc = ThemeDocument::from_builtin("frosted");
        light_doc.name = "Dual Theme".to_string();
        light_doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x6366F1));
        let light_cfg = light_doc.resolve().expect("light resolves");

        let dark_doc = light_doc.synthesize_dark_companion(&light_cfg);
        assert_eq!(dark_doc.base, "obsidian");
        let dark_cfg = dark_doc.resolve().expect("dark resolves");
        assert!(dark_cfg.colors.background.luminance() < 0.18);

        let mut project = Project::new("DualApp");
        project.app_theme = AppTheme::Custom;
        // Inject a failing dark secondary text to verify project_contrast_warnings catches dark pole too.
        let mut bad_dark = dark_doc.clone();
        bad_dark.set_color_override(ThemeColorRole::TextSecondary, Color::hex(0x28282C));
        project.custom_theme = Some(
            light_doc
                .to_project_custom_theme_with_dark(Some(bad_dark.to_source().expect("dark toml")))
                .expect("paired custom theme"),
        );

        let warnings = project_contrast_warnings(&project);
        assert!(
            warnings >= 1,
            "expected paired dark pole contrast warning to surface, got {warnings}"
        );
    }

    #[test]
    fn widget_section_specs_and_overrides_work() {
        let mut doc = ThemeDocument::from_builtin("obsidian");
        doc.set_widget_f32(WidgetSection::Button, "corner_radius", 14.0);
        doc.set_widget_color(
            WidgetSection::Button,
            "primary_background",
            Color::hex(0x22AA88),
        );
        assert_eq!(doc.section_override_count(WidgetSection::Button), 2);
        let resolved = doc.resolve().expect("resolves");
        assert_eq!(resolved.button.corner_radius, 14.0);
        let specs = widget_section_specs(WidgetSection::Button, &resolved);
        assert!(specs.len() >= 10);

        doc.clear_section_overrides(WidgetSection::Button);
        assert_eq!(doc.section_override_count(WidgetSection::Button), 0);
    }

    #[test]
    fn widget_section_number_specs_decouple_slider_and_hard_bounds() {
        let doc = ThemeDocument::from_builtin("obsidian");
        let resolved = doc.resolve().expect("resolves");
        for &section in WidgetSection::ALL {
            for spec in widget_section_specs(section, &resolved) {
                if let WidgetFieldKind::Number {
                    min, max, bounds, ..
                } = spec.kind
                {
                    assert!(
                        bounds.min <= min && bounds.max >= max,
                        "{section:?}.{} slider ({min}..={max}) must lie within hard bounds {:?}",
                        spec.field,
                        bounds
                    );
                    if spec.field.contains("radius") {
                        assert_eq!(
                            bounds,
                            crate::validation::NON_NEGATIVE,
                            "{section:?}.{} radius must allow large pill/circle radii",
                            spec.field
                        );
                    }
                }
            }
        }
        // Button and Checkbox slider soft tracks reach half their max control height/size.
        let btn_specs = widget_section_specs(WidgetSection::Button, &resolved);
        let btn_radius_max = btn_specs
            .iter()
            .find_map(|s| match s.kind {
                WidgetFieldKind::Number { max, .. } if s.field == "corner_radius" => Some(max),
                _ => None,
            })
            .expect("button corner_radius");
        assert!(btn_radius_max >= 26.0);

        let chk_specs = widget_section_specs(WidgetSection::Checkbox, &resolved);
        let chk_radius_max = chk_specs
            .iter()
            .find_map(|s| match s.kind {
                WidgetFieldKind::Number { max, .. } if s.field == "corner_radius" => Some(max),
                _ => None,
            })
            .expect("checkbox corner_radius");
        assert!(chk_radius_max >= 14.0);

        // Dialog padding allows 0 for full-bleed headers.
        let dlg_specs = widget_section_specs(WidgetSection::Dialog, &resolved);
        let dlg_pad_min = dlg_specs
            .iter()
            .find_map(|s| match s.kind {
                WidgetFieldKind::Number { bounds, .. } if s.field == "padding" => Some(bounds.min),
                _ => None,
            })
            .expect("dialog padding");
        assert_eq!(dlg_pad_min, 0.0);
    }

    #[test]
    fn frosted_and_obsidian_pass_all_contrast_checks_by_default() {
        for base in ["frosted", "obsidian"] {
            let doc = ThemeDocument::from_builtin(base);
            let resolved = doc.resolve().expect("resolves");
            let audit = ContrastAudit::evaluate(&resolved);
            let failures: Vec<_> = audit
                .checks
                .iter()
                .filter(|c| !c.passes)
                .map(|c| format!("{}: {:.2}:1 (target {:.2}:1)", c.label, c.ratio, c.target))
                .collect();
            assert!(
                audit.all_pass(),
                "{base} should pass all 8 contrast checks by default, failures: {failures:?}"
            );
        }
    }

    #[test]
    fn vista_primary_button_evaluates_against_aero_surface_gradient() {
        let doc = ThemeDocument::from_builtin("vista");
        let resolved = doc.resolve().expect("resolves");
        let audit = ContrastAudit::evaluate(&resolved);
        let btn = audit
            .checks
            .iter()
            .find(|c| c.label == "Primary Button Ink")
            .expect("primary button check");
        assert!(
            btn.passes && btn.ratio >= 10.0,
            "Vista dark text on light silver Aero button should clear 10:1, got {:.2}:1",
            btn.ratio
        );
    }

    #[test]
    fn auto_fix_raises_alpha_for_translucent_focus_ring_and_border_preserving_hue() {
        let mut doc = ThemeDocument::from_builtin("frosted");
        let faint_ring = Color::hex(0x0070E8).with_alpha(0.45);
        doc.set_color_override(ThemeColorRole::FocusRing, faint_ring);
        let faint_border = Color::BLACK.with_alpha(0.04);
        doc.set_color_override(ThemeColorRole::Border, faint_border);

        let before = ContrastAudit::evaluate(&doc.resolve().expect("resolves"));
        let ring_idx = before
            .checks
            .iter()
            .position(|c| c.fg_role == Some(ThemeColorRole::FocusRing))
            .expect("focus ring check");
        let border_idx = before
            .checks
            .iter()
            .position(|c| c.fg_role == Some(ThemeColorRole::Border))
            .expect("border check");
        assert!(!before.checks[ring_idx].passes);
        assert!(!before.checks[border_idx].passes);

        assert!(before.auto_fix(&mut doc, ring_idx));
        assert!(before.auto_fix(&mut doc, border_idx));

        let resolved_after = doc.resolve().expect("resolves after fix");
        let after = ContrastAudit::evaluate(&resolved_after);
        assert!(
            after.checks[ring_idx].passes,
            "focus ring fix should pass >= 3.0:1, got {:.2}:1",
            after.checks[ring_idx].ratio
        );
        assert!(
            after.checks[border_idx].passes,
            "border fix should pass >= 1.12:1, got {:.2}:1",
            after.checks[border_idx].ratio
        );
        // Focus ring kept its blue accent hue rather than collapsing to gray/black.
        let fixed_ring = resolved_after.focus_ring.color;
        assert!(
            fixed_ring.linear_b() > fixed_ring.linear_r() + 0.5,
            "fixed focus ring should remain blue, got {fixed_ring:?}"
        );
    }

    #[test]
    fn border_status_label_never_prints_fail_when_passing() {
        let doc = ThemeDocument::from_builtin("frosted");
        let audit = ContrastAudit::evaluate(&doc.resolve().expect("resolves"));
        for check in &audit.checks {
            assert!(check.passes);
            assert_ne!(
                check.status_label(),
                "Fail",
                "passing check {} must not print Fail",
                check.label
            );
        }
        let border = audit
            .checks
            .iter()
            .find(|c| c.fg_role == Some(ThemeColorRole::Border))
            .expect("border check");
        assert_eq!(border.status_label(), "OK");
    }

    #[test]
    fn obsidian_primary_auto_fix_does_not_regress_focus_ring_contrast() {
        let mut doc = ThemeDocument::from_builtin("obsidian");
        // Set an overly bright blue accent that fails 4.5:1 with white button text.
        doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x0A84FF));

        let before = ContrastAudit::evaluate(&doc.resolve().expect("resolves"));
        let btn_idx = before
            .checks
            .iter()
            .position(|c| c.label == "Primary Button Ink")
            .expect("primary button check");
        assert!(!before.checks[btn_idx].passes);

        assert!(before.auto_fix(&mut doc, btn_idx));
        let after = ContrastAudit::evaluate(&doc.resolve().expect("resolves after fix"));
        assert!(
            after.all_pass(),
            "fixing primary button ink on obsidian must keep all checks passing (including focus ring), got: {:?}",
            after
                .checks
                .iter()
                .filter(|c| !c.passes)
                .map(|c| (c.label, c.ratio, c.target))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn breeze_light_primary_button_fix_adjusts_button_text_without_corrupting_primary() {
        let mut doc = ThemeDocument::from_builtin("breeze_light");
        let base_cfg = doc.resolve().expect("resolves");
        let before = ContrastAudit::evaluate(&base_cfg);
        let btn_idx = before
            .checks
            .iter()
            .position(|c| c.label == "Primary Button Ink")
            .expect("primary button check");
        let sel_idx = before
            .checks
            .iter()
            .position(|c| c.label == "Selected List Ink")
            .expect("selected list check");
        assert!(!before.checks[btn_idx].passes);
        assert!(!before.checks[sel_idx].passes);
        assert!(
            before.checks[btn_idx]
                .fix_summary()
                .contains("Button primary text"),
            "unexpected tooltip: {}",
            before.checks[btn_idx].fix_summary()
        );
        assert!(
            before.checks[sel_idx]
                .fix_summary()
                .contains("Primary accent"),
            "unexpected tooltip: {}",
            before.checks[sel_idx].fix_summary()
        );

        // Fixing Primary Button Ink adjusts `button.primary_text` only — leaving
        // Breeze's pale tinted button face and `colors.primary` intact.
        assert!(before.auto_fix(&mut doc, btn_idx));
        let after_btn_cfg = doc.resolve().expect("resolves after button fix");
        let after_btn = ContrastAudit::evaluate(&after_btn_cfg);
        assert!(
            after_btn.checks[btn_idx].passes,
            "button ink should pass after fix, got {:.2}:1",
            after_btn.checks[btn_idx].ratio
        );
        assert!(
            after_btn_cfg.button.primary_background.unwrap().luminance() > 0.65,
            "Breeze tinted primary button fill must stay light"
        );
        assert!(
            colors_match(after_btn_cfg.colors.primary, base_cfg.colors.primary),
            "fixing tinted button ink must not rewrite global colors.primary"
        );
        assert!(
            !after_btn.checks[sel_idx].passes,
            "Selected List Ink remains independent until fixed"
        );

        // Independently, fixing Selected List Ink darkens `colors.primary` while
        // preserving Breeze's pale tinted button face (no solid-block clobber).
        let mut doc2 = ThemeDocument::from_builtin("breeze_light");
        assert!(before.auto_fix(&mut doc2, sel_idx));
        let after_sel_cfg = doc2.resolve().expect("resolves after list fix");
        let after_sel = ContrastAudit::evaluate(&after_sel_cfg);
        assert!(
            after_sel.checks[sel_idx].passes,
            "selected list ink should pass after fix, got {:.2}:1",
            after_sel.checks[sel_idx].ratio
        );
        assert!(
            after_sel_cfg.button.primary_background.unwrap().luminance() > 0.65,
            "fixing Primary accent must not clobber Breeze's light tinted button face"
        );
    }

    /// Every built-in theme published by `lumina-ui` must map 1:1 with
    /// `AppTheme::ALL`, `BuilderTheme::BUILTINS`, and `base_name_to_app_theme`
    /// with distinct display labels so adding a theme upstream cannot silently
    /// fall back to `"Frosted"` in the Theme Studio list.
    #[test]
    fn builtin_theme_tables_stay_in_lockstep_with_lumina_ui() {
        use std::collections::HashSet;

        use crate::preferences::BuilderTheme;

        let app_slugs: Vec<&str> = AppTheme::ALL.iter().map(app_theme_to_base_name).collect();
        assert_eq!(
            app_slugs, BUILTIN_THEME_NAMES,
            "AppTheme::ALL must match lumina_ui::BUILTIN_THEME_NAMES in order"
        );

        let builder_pairs: Vec<(&str, &str)> = BuilderTheme::BUILTINS.to_vec();
        let expected_pairs: Vec<(&str, &str)> = AppTheme::ALL
            .iter()
            .map(|t| (app_theme_to_base_name(t), t.name()))
            .collect();
        assert_eq!(
            builder_pairs, expected_pairs,
            "BuilderTheme::BUILTINS must match AppTheme::ALL"
        );

        let mut seen_names = HashSet::new();
        for &slug in BUILTIN_THEME_NAMES {
            let app_theme = base_name_to_app_theme(slug)
                .unwrap_or_else(|| panic!("base_name_to_app_theme missing {slug}"));
            assert_eq!(app_theme_to_base_name(&app_theme), slug);
            assert!(
                seen_names.insert(builtin_display_name(slug)),
                "duplicate display name for {slug}: {}",
                builtin_display_name(slug)
            );
        }

        // Bare `"glass"` defaults to light, and Glass Light / Dark pair with each other.
        assert_eq!(base_name_to_app_theme("glass"), Some(AppTheme::GlassLight));
        assert_eq!(
            AppTheme::GlassLight.default_dark_companion(),
            AppTheme::GlassDark
        );
        assert_eq!(
            AppTheme::GlassDark.default_light_companion(),
            AppTheme::GlassLight
        );
        assert_eq!(companion_dark_base("glass_light"), "glass_dark");
        assert_eq!(companion_dark_base("glass"), "glass_dark");
        assert_eq!(companion_light_base("glass_dark"), "glass_light");
    }

    #[test]
    fn font_feature_tag_parsing_formatting_and_theme_document_roundtrip() {
        let parsed = parse_font_feature_tags("cv11, -cv05, salt=2, bad, ss01=1, liga=0");
        assert_eq!(
            parsed,
            lumina::FontFeatures::new()
                .set(b"cv11", 1)
                .set(b"cv05", 0)
                .set(b"salt", 2)
                .set(b"ss01", 1)
                .set(b"liga", 0)
        );
        // `format_extra_font_features` omits `zero` and `liga` (handled by dedicated switches).
        let with_zero = parsed.merged_with(&lumina::FontFeatures::new().set(b"zero", 1));
        assert_eq!(
            format_extra_font_features(&with_zero),
            "-cv05, cv11, salt=2, ss01"
        );

        let mut doc = ThemeDocument::from_builtin("frosted");
        assert_eq!(doc.override_count(), 0);
        doc.monospace_font_family = Some("JetBrains Mono".into());
        doc.font_features = Some(
            lumina::FontFeatures::new()
                .set(b"cv11", 1)
                .set(b"liga", 0)
                .set(b"zero", 1),
        );
        assert_eq!(doc.override_count(), 2);

        let toml_src = doc.to_source().expect("serialize toml");
        assert!(toml_src.contains("monospace_font_family = \"JetBrains Mono\""));
        assert!(toml_src.contains("[font_features]"));
        assert!(toml_src.contains("cv11 = true"));
        assert!(toml_src.contains("liga = false"));

        let decoded = ThemeDocument::from_source("test", ThemeFileFormat::Toml, &toml_src)
            .expect("parse toml");
        assert_eq!(
            decoded.monospace_font_family.as_deref(),
            Some("JetBrains Mono")
        );
        assert_eq!(decoded.font_features, doc.font_features);

        use lumina_ui::theme::Theme as _;
        let resolved = decoded.resolve().expect("resolve config");
        let preview = decoded.to_custom_theme(&resolved);
        assert_eq!(preview.monospace_font_family(), "JetBrains Mono");
        assert_eq!(preview.font_features(), doc.font_features);

        let dark = doc.synthesize_dark_companion(&resolved);
        assert_eq!(
            dark.monospace_font_family.as_deref(),
            Some("JetBrains Mono")
        );
        assert_eq!(dark.font_features, doc.font_features);

        doc.reset_all_overrides();
        assert_eq!(doc.monospace_font_family, None);
        assert_eq!(doc.font_features, None);
        assert_eq!(doc.override_count(), 0);
    }

    #[test]
    fn segmented_control_section_round_trips_joined_style_and_tokens() {
        assert!(WidgetSection::ALL.contains(&WidgetSection::SegmentedControl));
        assert_eq!(WidgetSection::SegmentedControl.key(), "segmented_control");

        let mut doc = ThemeDocument::from_builtin("frosted");
        let base_cfg = doc.resolve().expect("base resolves");
        let base_specs = widget_section_specs(WidgetSection::SegmentedControl, &base_cfg);
        let style_spec = base_specs
            .iter()
            .find(|s| s.field == "style")
            .expect("style field spec");
        assert!(
            matches!(
                style_spec.kind,
                WidgetFieldKind::Choice { selected: 0, options }
                    if options.len() == 2 && options[0].0 == "track" && options[1].0 == "joined"
            ),
            "expected Track/Joined Choice spec, got {:?}",
            style_spec.kind
        );

        doc.set_widget_str(WidgetSection::SegmentedControl, "style", "joined");
        doc.set_widget_f32(WidgetSection::SegmentedControl, "padding_horizontal", 14.0);
        doc.set_widget_color(
            WidgetSection::SegmentedControl,
            "active_border",
            Color::hex(0x114488),
        );
        assert_eq!(
            doc.section_override_count(WidgetSection::SegmentedControl),
            3
        );

        let toml_src = doc.to_source().expect("serialize toml");
        assert!(toml_src.contains("[segmented_control]"));
        assert!(toml_src.contains("style = \"joined\""));

        let decoded = ThemeDocument::from_source("JoinedTest", ThemeFileFormat::Toml, &toml_src)
            .expect("parse toml");
        let resolved = decoded.resolve().expect("resolve config");
        assert_eq!(
            resolved.segmented_control.style,
            SegmentedControlStyle::Joined
        );
        assert_eq!(resolved.segmented_control.padding_horizontal, Some(14.0));
        assert_eq!(
            resolved
                .segmented_control
                .active_border
                .map(format_color_hex),
            Some("#114488".to_string())
        );

        let joined_specs = widget_section_specs(WidgetSection::SegmentedControl, &resolved);
        let joined_style = joined_specs
            .iter()
            .find(|s| s.field == "style")
            .expect("style spec");
        assert!(matches!(
            joined_style.kind,
            WidgetFieldKind::Choice { selected: 1, .. }
        ));

        doc.clear_section_overrides(WidgetSection::SegmentedControl);
        assert_eq!(
            doc.section_override_count(WidgetSection::SegmentedControl),
            0
        );
    }
}
