//! Sparse theme document model, perceptual contrast auditing, and
//! serialization helpers for the dedicated Theme Editor (`WorkspaceMode::Theme`).
//!
//! Editing operates on a sparse [`ThemeDocument`] (base theme + optional
//! `[seed]` + explicit token/widget overrides) rather than flattening all 400+
//! `ThemeConfig` fields, keeping saved `.theme.toml` / `.theme.json` files
//! concise, readable, and lossless peers to hand-authored themes.

use std::collections::BTreeMap;

use lumina::Color;
use lumina_ui::{
    BUILTIN_THEME_NAMES, ContrastGrade, ThemeColorRole, ThemeConfig, ThemeError, ThemeSeed,
    best_ink, contrast_ratio, nudge_lightness_for_contrast, resolve_builtin_theme,
};

use crate::description::{AppTheme, Project, ProjectCustomTheme, ThemeFileFormat};

// =============================================================================
// Built-in Theme Mapping Helpers
// =============================================================================

/// Maps an [`AppTheme`] variant to its canonical `lumina_ui` built-in slug.
pub fn app_theme_to_base_name(theme: &AppTheme) -> &'static str {
    match theme {
        AppTheme::Frosted | AppTheme::Custom => "frosted",
        AppTheme::Obsidian => "obsidian",
        AppTheme::Glass => "glass",
        AppTheme::Default => "default",
        AppTheme::Ember => "ember",
        AppTheme::Solstice => "solstice",
        AppTheme::Aqua => "aqua",
        AppTheme::AquaGraphite => "aqua_graphite",
        AppTheme::Vista => "vista",
        AppTheme::VistaGraphite => "vista_graphite",
        AppTheme::BreezeLight => "breeze_light",
        AppTheme::BreezeDark => "breeze_dark",
        AppTheme::HighContrast => "high_contrast",
        AppTheme::HighContrastDark => "high_contrast_dark",
    }
}

/// Maps a canonical built-in theme slug back to its [`AppTheme`] variant.
pub fn base_name_to_app_theme(slug: &str) -> Option<AppTheme> {
    match slug {
        "frosted" => Some(AppTheme::Frosted),
        "obsidian" => Some(AppTheme::Obsidian),
        "glass" => Some(AppTheme::Glass),
        "default" => Some(AppTheme::Default),
        "ember" => Some(AppTheme::Ember),
        "solstice" => Some(AppTheme::Solstice),
        "aqua" => Some(AppTheme::Aqua),
        "aqua_graphite" => Some(AppTheme::AquaGraphite),
        "vista" => Some(AppTheme::Vista),
        "vista_graphite" => Some(AppTheme::VistaGraphite),
        "breeze_light" | "breeze" => Some(AppTheme::BreezeLight),
        "breeze_dark" => Some(AppTheme::BreezeDark),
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
            Color::hex(0x007AFF),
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
    /// Named `$palette` color swatches.
    pub palette: BTreeMap<String, Color>,
    /// Explicit sparse overrides mirroring `ThemeConfig` keys (`colors`,
    /// `radii`, `spacing`, `shadows`, `timing`, `focus_ring`, platform enums,
    /// and widget sub-themes).
    pub overrides: serde_json::Map<String, serde_json::Value>,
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
            palette: BTreeMap::new(),
            overrides: serde_json::Map::new(),
        }
    }

    /// Loads the active theme document from `project`.
    ///
    /// Returns `(doc, is_custom)`: when `project.app_theme == AppTheme::Custom`
    /// and `project.custom_theme` is present, parses its sparse source;
    /// otherwise returns a clean read-only document anchored on the active
    /// built-in theme (`is_custom == false`).
    pub fn from_project(project: &Project) -> (Self, bool) {
        if project.app_theme == AppTheme::Custom
            && let Some(ref ct) = project.custom_theme
        {
            if let Ok(doc) = Self::from_source(&ct.name, ct.format, &ct.source) {
                return (doc, true);
            }
            // Fallback: keep name/format if source had a parse issue.
            let mut doc = Self::from_builtin("obsidian");
            doc.name = ct.name.clone();
            doc.format = ct.format;
            return (doc, true);
        }
        let slug = app_theme_to_base_name(&project.app_theme);
        let mut doc = Self::from_builtin(slug);
        doc.name = builtin_display_name(slug).to_string();
        (doc, false)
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

        let mut palette = BTreeMap::new();
        if let Some(serde_json::Value::Object(pal_map)) = map.remove("palette") {
            // Re-parse palette entries via ThemeConfig's color serde by wrapping in a minimal doc.
            let mut probe = serde_json::Map::new();
            probe.insert("palette".to_string(), serde_json::Value::Object(pal_map));
            if let Ok(cfg) = ThemeConfig::from_overlay_value(serde_json::Value::Object(probe)) {
                palette = cfg.palette;
            }
        }

        Ok(Self {
            name,
            base,
            format,
            seed,
            font_family,
            palette,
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
        for (k, v) in &self.overrides {
            root.insert(k.clone(), v.clone());
        }
        serde_json::Value::Object(root)
    }

    /// Resolves this sparse document into a full [`ThemeConfig`].
    pub fn resolve(&self) -> Result<ThemeConfig, ThemeError> {
        ThemeConfig::from_overlay_value(self.to_overlay_value())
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

    /// Converts this document into a [`ProjectCustomTheme`] ready to store on `Project`.
    pub fn to_project_custom_theme(&self) -> Result<ProjectCustomTheme, String> {
        let source = self.to_source()?;
        Ok(ProjectCustomTheme {
            name: self.name.clone(),
            format: self.format,
            source,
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

    /// Clears all authored seed, font, palette, and field overrides while
    /// keeping `name`, `base`, and `format`.
    pub fn reset_all_overrides(&mut self) {
        self.seed = None;
        self.font_family = None;
        self.palette.clear();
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
        count
    }
}

// =============================================================================
// 8-Pair WCAG Contrast Audit
// =============================================================================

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
}

/// Complete 8-pair contrast health report for a resolved [`ThemeConfig`].
#[derive(Debug, Clone, PartialEq)]
pub struct ContrastAudit {
    /// Ordered list of load-bearing UI foreground/background checks.
    pub checks: Vec<ContrastCheck>,
}

impl ContrastAudit {
    /// Evaluates the 8 canonical UI contrast pairs on `cfg`.
    pub fn evaluate(cfg: &ThemeConfig) -> Self {
        let c = &cfg.colors;
        let btn_bg = cfg.button.primary_background.unwrap_or(c.primary);
        let btn_fg = cfg.button.primary_text.unwrap_or_else(|| best_ink(btn_bg));
        let sel_bg = cfg.list.selected_background.unwrap_or(c.primary);
        let sel_fg = cfg.list.selected_text.unwrap_or_else(|| best_ink(sel_bg));

        let make = |label: &'static str,
                    fg_role: Option<ThemeColorRole>,
                    fg: Color,
                    bg: Color,
                    target: f32|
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
            }
        };

        Self {
            checks: vec![
                make(
                    "Text / Background",
                    Some(ThemeColorRole::Text),
                    c.text,
                    c.background,
                    4.5,
                ),
                make(
                    "Text / Surface",
                    Some(ThemeColorRole::Text),
                    c.text,
                    c.surface,
                    4.5,
                ),
                make(
                    "Secondary / Surface",
                    Some(ThemeColorRole::TextSecondary),
                    c.text_secondary,
                    c.surface,
                    4.5,
                ),
                make(
                    "Tertiary / Surface",
                    Some(ThemeColorRole::TextTertiary),
                    c.text_tertiary,
                    c.surface,
                    3.0,
                ),
                make("Primary Button Ink", None, btn_fg, btn_bg, 4.5),
                make("Selected List Ink", None, sel_fg, sel_bg, 4.5),
                make(
                    "Border / Surface",
                    Some(ThemeColorRole::Border),
                    c.border,
                    c.surface,
                    1.5,
                ),
                make(
                    "Focus Ring / Surface",
                    Some(ThemeColorRole::FocusRing),
                    cfg.focus_ring.color,
                    c.surface,
                    3.0,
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

    /// Minimally adjusts lightness in `doc` to make check `idx` pass its target
    /// contrast ratio. Returns `true` if `doc` was modified.
    pub fn auto_fix(&self, doc: &mut ThemeDocument, idx: usize) -> bool {
        let Some(check) = self.checks.get(idx) else {
            return false;
        };
        if check.passes {
            return false;
        }
        if let Some(role) = check.fg_role {
            let fixed = nudge_lightness_for_contrast(check.fg, check.bg, check.target);
            doc.set_color_override(role, fixed);
            true
        } else {
            // Primary Button / Selected List ink: nudge primary accent background
            // away from its ink color so white or dark ink hits 4.5:1.
            let fixed_bg = nudge_lightness_for_contrast(check.bg, check.fg, check.target);
            doc.set_color_override(ThemeColorRole::Primary, fixed_bg);
            true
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
        doc.seed = Some(ThemeSeed {
            polarity: ThemePolarity::Dark,
            neutral_hue: 235.0,
            neutral_chroma: 0.015,
            surface_contrast: 1.15,
            accent: Color::hex(0xF1CF88),
            success: None,
            warning: None,
            error: None,
            radius_scale: 1.25,
            spacing_scale: 1.0,
            type_scale_factor: 1.0,
        });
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
}
