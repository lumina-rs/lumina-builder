//! Design Token Vocabulary, Resolution, Reactive Propagation, and Batch Edits (§3.1 & §3.3).
//!
//! Unifies all six design token domains — **colors** (theme semantic roles +
//! `$palette`), **spacing**, **radii**, **typography**, **shadows**, and
//! **opacity** — alongside named project **materials** (§1.15).
//!
//! Built-in semantic tokens resolve directly from the project's active
//! `lumina_ui::Theme` (so switching Light/Dark poles or editing the Theme
//! Editor updates every consumer automatically). Custom named tokens
//! (`surface-radius`, `card-padding`, `scrim`, …) live in [`ProjectTokens`] on
//! [`Project`] and export as clean Rust constants in `src/ui.rs`.

use std::collections::{BTreeMap, HashSet};

use lumina::{Color, Signal};
use lumina_ui::theme::{ShadowLevel, ShadowPreset, TextMetrics, Theme};
use lumina_ui::{ThemeColorRole, ThemeConfig};
use serde::{Deserialize, Serialize};

use crate::description::{
    AppTheme, BorderColors, ColorValue, Edges, MaterialRef, NodeStyle, Project, TextTier, Widget,
    WidgetNode,
};
use crate::theme_editor::{ThemeDocument, ThemePole, builtin_display_name};

// =============================================================================
// Token Vocabulary Enums
// =============================================================================

/// The seven top-level groups shown in the Token Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TokenCategory {
    Colors,
    Spacing,
    Radii,
    Typography,
    Shadows,
    Opacity,
    Materials,
}

impl TokenCategory {
    /// Display heading for the Token Inspector tree.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Colors => "Colors",
            Self::Spacing => "Spacing",
            Self::Radii => "Radii",
            Self::Typography => "Typography",
            Self::Shadows => "Shadows",
            Self::Opacity => "Opacity",
            Self::Materials => "Materials",
        }
    }

    /// Stable numeric ID for the category folder node in `TreeView`.
    pub const fn tree_node_id(self) -> u64 {
        match self {
            Self::Colors => 101,
            Self::Spacing => 102,
            Self::Radii => 103,
            Self::Typography => 104,
            Self::Shadows => 105,
            Self::Opacity => 106,
            Self::Materials => 107,
        }
    }
}

/// Canonical identifier for any token across all categories (used for consumer
/// indexing, canvas live-propagation highlighting, and inspector links).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TokenRef {
    pub category: TokenCategory,
    /// Canonical token name (e.g. `"primary"`, `"$brand"`, `"md"`, `"surface-radius"`,
    /// `"body-text"`, `"shadow-md"`, `"muted"`, or a project material name).
    pub name: String,
}

impl TokenRef {
    pub fn new(category: TokenCategory, name: impl Into<String>) -> Self {
        Self {
            category,
            name: name.into(),
        }
    }
}

/// Elevation shadow token on [`NodeStyle`], resolved through the active theme's
/// `ShadowScale` (`theme.shadow_preset(level)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShadowToken {
    None,
    Xs,
    Sm,
    Md,
    Lg,
    Xl,
}

impl ShadowToken {
    /// All six shadow elevation tokens in ascending order.
    pub const ALL: &'static [ShadowToken] =
        &[Self::None, Self::Xs, Self::Sm, Self::Md, Self::Lg, Self::Xl];

    /// Short key matching `ThemeConfig::shadows` fields (`"none"`, `"xs"`, …).
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Xs => "xs",
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
            Self::Xl => "xl",
        }
    }

    /// Canonical token display name (`"shadow-none"`, `"shadow-md"`, …).
    pub const fn token_name(self) -> &'static str {
        match self {
            Self::None => "shadow-none",
            Self::Xs => "shadow-xs",
            Self::Sm => "shadow-sm",
            Self::Md => "shadow-md",
            Self::Lg => "shadow-lg",
            Self::Xl => "shadow-xl",
        }
    }

    /// Compact label for dropdowns and badges.
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Xs => "XS",
            Self::Sm => "SM",
            Self::Md => "MD",
            Self::Lg => "LG",
            Self::Xl => "XL",
        }
    }

    /// Converts to `lumina_ui::ShadowLevel`.
    pub const fn to_shadow_level(self) -> ShadowLevel {
        match self {
            Self::None => ShadowLevel::None,
            Self::Xs => ShadowLevel::Xs,
            Self::Sm => ShadowLevel::Sm,
            Self::Md => ShadowLevel::Md,
            Self::Lg => ShadowLevel::Lg,
            Self::Xl => ShadowLevel::Xl,
        }
    }

    /// Rust expression emitted in exported `src/ui.rs`.
    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::None => "ShadowLevel::None",
            Self::Xs => "ShadowLevel::Xs",
            Self::Sm => "ShadowLevel::Sm",
            Self::Md => "ShadowLevel::Md",
            Self::Lg => "ShadowLevel::Lg",
            Self::Xl => "ShadowLevel::Xl",
        }
    }

    /// Parses `"md"`, `"shadow-md"`, or `"shadow_md"` (case-insensitive).
    pub fn parse(raw: &str) -> Option<Self> {
        let norm = normalize_token_lookup(raw);
        let trimmed = norm.strip_prefix("shadow-").unwrap_or(&norm);
        match trimmed {
            "none" => Some(Self::None),
            "xs" => Some(Self::Xs),
            "sm" => Some(Self::Sm),
            "md" => Some(Self::Md),
            "lg" => Some(Self::Lg),
            "xl" => Some(Self::Xl),
            _ => None,
        }
    }
}

/// Built-in spacing scale tokens resolved from `theme.spacing()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SpacingTokenSlot {
    Xs,
    Sm,
    Md,
    Lg,
    Xl,
    Xxl,
}

impl SpacingTokenSlot {
    pub const ALL: &'static [SpacingTokenSlot] =
        &[Self::Xs, Self::Sm, Self::Md, Self::Lg, Self::Xl, Self::Xxl];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Xs => "xs",
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
            Self::Xl => "xl",
            Self::Xxl => "xxl",
        }
    }

    pub const fn space_expr(self) -> &'static str {
        match self {
            Self::Xs => "Space::Xs",
            Self::Sm => "Space::Sm",
            Self::Md => "Space::Md",
            Self::Lg => "Space::Lg",
            Self::Xl => "Space::Xl",
            Self::Xxl => "Space::Xxl",
        }
    }

    pub const fn theme_field(self) -> &'static str {
        self.name()
    }

    pub fn resolve_in(self, theme: &dyn Theme) -> f32 {
        let sp = theme.spacing();
        match self {
            Self::Xs => sp.xs,
            Self::Sm => sp.sm,
            Self::Md => sp.md,
            Self::Lg => sp.lg,
            Self::Xl => sp.xl,
            Self::Xxl => sp.xxl,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let norm = normalize_token_lookup(raw);
        let trimmed = norm.strip_prefix("space-").unwrap_or(&norm);
        match trimmed {
            "xs" => Some(Self::Xs),
            "sm" => Some(Self::Sm),
            "md" => Some(Self::Md),
            "lg" => Some(Self::Lg),
            "xl" => Some(Self::Xl),
            "xxl" => Some(Self::Xxl),
            _ => None,
        }
    }
}

/// Built-in corner-radius scale tokens resolved from `theme.radii()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RadiusTokenSlot {
    None,
    Sm,
    Md,
    Lg,
    Xl,
    Full,
}

impl RadiusTokenSlot {
    pub const ALL: &'static [RadiusTokenSlot] = &[
        Self::None,
        Self::Sm,
        Self::Md,
        Self::Lg,
        Self::Xl,
        Self::Full,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
            Self::Xl => "xl",
            Self::Full => "full",
        }
    }

    pub const fn radius_expr(self) -> &'static str {
        match self {
            Self::None => "Radius::None",
            Self::Sm => "Radius::Sm",
            Self::Md => "Radius::Md",
            Self::Lg => "Radius::Lg",
            Self::Xl => "Radius::Xl",
            Self::Full => "Radius::Full",
        }
    }

    pub fn resolve_in(self, theme: &dyn Theme) -> f32 {
        let r = theme.radii();
        match self {
            Self::None => r.none,
            Self::Sm => r.sm,
            Self::Md => r.md,
            Self::Lg => r.lg,
            Self::Xl => r.xl,
            Self::Full => r.full,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let norm = normalize_token_lookup(raw);
        let trimmed = norm.strip_prefix("radius-").unwrap_or(&norm);
        match trimmed {
            "none" => Some(Self::None),
            "sm" => Some(Self::Sm),
            "md" => Some(Self::Md),
            "lg" => Some(Self::Lg),
            "xl" => Some(Self::Xl),
            "full" => Some(Self::Full),
            _ => None,
        }
    }
}

/// Built-in semantic opacity tokens (overridable in [`ProjectTokens::opacity`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OpacityTokenSlot {
    Opaque,
    Subtle,
    Muted,
    Scrim,
    Disabled,
    Ghost,
}

impl OpacityTokenSlot {
    pub const ALL: &'static [OpacityTokenSlot] = &[
        Self::Opaque,
        Self::Subtle,
        Self::Muted,
        Self::Scrim,
        Self::Disabled,
        Self::Ghost,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Subtle => "subtle",
            Self::Muted => "muted",
            Self::Scrim => "scrim",
            Self::Disabled => "disabled",
            Self::Ghost => "ghost",
        }
    }

    pub const fn default_value(self) -> f32 {
        match self {
            Self::Opaque => 1.0,
            Self::Subtle => 0.85,
            Self::Muted => 0.65,
            Self::Scrim => 0.55,
            Self::Disabled => 0.50,
            Self::Ghost => 0.35,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let norm = normalize_token_lookup(raw);
        let trimmed = norm.strip_prefix("opacity-").unwrap_or(&norm);
        match trimmed {
            "opaque" => Some(Self::Opaque),
            "subtle" => Some(Self::Subtle),
            "muted" => Some(Self::Muted),
            "scrim" => Some(Self::Scrim),
            "disabled" => Some(Self::Disabled),
            "ghost" => Some(Self::Ghost),
            _ => None,
        }
    }
}

// =============================================================================
// Color & Typography Token Name Helpers
// =============================================================================

/// Normalizes a token lookup string to lowercase kebab-case (`"surface_elevated"` -> `"surface-elevated"`).
pub fn normalize_token_lookup(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '_' | ' ' => '-',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

/// Sanitizes a user-typed custom token name into lowercase kebab-case ASCII.
pub fn sanitize_token_name(raw: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if (ch == '-' || ch == '_' || ch == ' ') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Converts a token name (e.g. `"surface-radius"` or `"$brand_gold"`) into a
/// valid Rust `SCREAMING_SNAKE_CASE` constant identifier.
pub fn token_const_ident(prefix: &str, name: &str) -> String {
    let mut out = String::from(prefix);
    let mut last_us = out.ends_with('_');
    for ch in name.trim_start_matches('$').chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
            last_us = false;
        } else if !last_us {
            out.push('_');
            last_us = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out == prefix.trim_end_matches('_') {
        out.push_str("_TOKEN");
    }
    out
}

/// Canonical kebab-case token name for a [`ThemeColorRole`] (e.g. `"surface-elevated"`).
pub const fn color_token_name(role: ThemeColorRole) -> &'static str {
    match role {
        ThemeColorRole::Primary => "primary",
        ThemeColorRole::Secondary => "secondary",
        ThemeColorRole::Background => "background",
        ThemeColorRole::Surface => "surface",
        ThemeColorRole::SurfaceElevated => "surface-elevated",
        ThemeColorRole::Text => "text",
        ThemeColorRole::TextSecondary => "text-secondary",
        ThemeColorRole::TextTertiary => "text-tertiary",
        ThemeColorRole::Disabled => "disabled",
        ThemeColorRole::Error => "error",
        ThemeColorRole::Success => "success",
        ThemeColorRole::Warning => "warning",
        ThemeColorRole::Border => "border",
        ThemeColorRole::Divider => "divider",
        ThemeColorRole::FocusRing => "focus-ring",
        ThemeColorRole::Selection => "selection",
        ThemeColorRole::HoverOverlay => "hover-overlay",
        ThemeColorRole::PressOverlay => "press-overlay",
        ThemeColorRole::RowStripe => "row-stripe",
        _ => "color",
    }
}

/// Maps a semantic color token name (kebab-case or snake_case, with optional
/// `"colors."` prefix) to its [`ThemeColorRole`].
pub fn color_role_from_token_name(raw: &str) -> Option<ThemeColorRole> {
    let norm = normalize_token_lookup(raw);
    let stripped = norm
        .strip_prefix("colors.")
        .or_else(|| norm.strip_prefix("color-"))
        .unwrap_or(&norm);
    match stripped {
        "primary" | "accent" => Some(ThemeColorRole::Primary),
        "secondary" => Some(ThemeColorRole::Secondary),
        "background" | "bg" => Some(ThemeColorRole::Background),
        "surface" => Some(ThemeColorRole::Surface),
        "surface-elevated" | "elevated" => Some(ThemeColorRole::SurfaceElevated),
        "text" | "foreground" => Some(ThemeColorRole::Text),
        "text-secondary" => Some(ThemeColorRole::TextSecondary),
        "text-tertiary" => Some(ThemeColorRole::TextTertiary),
        "disabled" => Some(ThemeColorRole::Disabled),
        "error" | "danger" => Some(ThemeColorRole::Error),
        "success" => Some(ThemeColorRole::Success),
        "warning" => Some(ThemeColorRole::Warning),
        "border" | "surface-border" => Some(ThemeColorRole::Border),
        "divider" => Some(ThemeColorRole::Divider),
        "focus-ring" => Some(ThemeColorRole::FocusRing),
        "selection" => Some(ThemeColorRole::Selection),
        "hover-overlay" => Some(ThemeColorRole::HoverOverlay),
        "press-overlay" => Some(ThemeColorRole::PressOverlay),
        "row-stripe" => Some(ThemeColorRole::RowStripe),
        _ => None,
    }
}

/// Rust field name on `lumina_ui::ThemeColors` for a [`ThemeColorRole`].
pub const fn color_role_rust_field(role: ThemeColorRole) -> &'static str {
    role.key()
}

/// Canonical kebab-case token name for a [`TextTier`] (e.g. `"body-text"`).
pub const fn typography_token_name(tier: TextTier) -> &'static str {
    match tier {
        TextTier::Display => "display-text",
        TextTier::Title => "title-text",
        TextTier::Subtitle => "subtitle-text",
        TextTier::Heading => "heading-text",
        TextTier::Subheading => "subheading-text",
        TextTier::Body => "body-text",
        TextTier::Control => "control-text",
        TextTier::Callout => "callout-text",
        TextTier::Caption => "caption-text",
        TextTier::Footnote => "footnote-text",
    }
}

/// Field key in `ThemeConfig::type_scale.ramp` for a [`TextTier`].
pub const fn typography_ramp_key(tier: TextTier) -> &'static str {
    match tier {
        TextTier::Display => "display",
        TextTier::Title => "title",
        TextTier::Subtitle => "subtitle",
        TextTier::Heading => "heading",
        TextTier::Subheading => "subheading",
        TextTier::Body => "body",
        TextTier::Control => "control",
        TextTier::Callout => "callout",
        TextTier::Caption => "caption",
        TextTier::Footnote => "footnote",
    }
}

// =============================================================================
// NodeStyle TokenBindings & ProjectTokens (Serialized Data Model)
// =============================================================================

/// Named design-token bindings on a [`WidgetNode`]'s [`NodeStyle`].
///
/// Colors bind directly via [`ColorValue::token`], typography binds via
/// [`NodeStyle::text_tier`], shadows bind via [`NodeStyle::shadow`], and
/// optical materials bind via [`NodeStyle::material`]. This struct holds the
/// remaining scalar/edge token bindings so existing raw numeric/edge fields
/// stay 100% backward-compatible with older `.lumina` files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenBindings {
    /// Named spacing token for uniform padding (e.g. `"md"`, `"card-pad"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<String>,
    /// Named spacing token for uniform margin (e.g. `"sm"`, `"section-gap"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<String>,
    /// Named spacing token for `VStack`/`HStack` gap (e.g. `"sm"`, `"md"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<String>,
    /// Named radius token for corner radius (e.g. `"md"`, `"surface-radius"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<String>,
    /// Named opacity token for subtree opacity (e.g. `"muted"`, `"scrim"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<String>,
}

impl TokenBindings {
    /// Returns `true` when no token bindings are active.
    pub fn is_empty(&self) -> bool {
        self.padding.is_none()
            && self.margin.is_none()
            && self.gap.is_none()
            && self.corner_radius.is_none()
            && self.opacity.is_none()
    }

    /// Layers `other`'s present token bindings on top of `self`.
    pub fn merged_with(&self, other: &Self) -> Self {
        Self {
            padding: other.padding.clone().or_else(|| self.padding.clone()),
            margin: other.margin.clone().or_else(|| self.margin.clone()),
            gap: other.gap.clone().or_else(|| self.gap.clone()),
            corner_radius: other
                .corner_radius
                .clone()
                .or_else(|| self.corner_radius.clone()),
            opacity: other.opacity.clone().or_else(|| self.opacity.clone()),
        }
    }
}

/// Project-defined custom design tokens stored on [`Project`].
///
/// Built-in semantic tokens (colors, `$palette`, `spacing.xs..xxl`,
/// `radii.none..full`, `type_scale.ramp.*`, `shadows.none..xl`) live in the
/// active theme / `Project::custom_theme`. `ProjectTokens` extends that
/// vocabulary with arbitrary named spacing, radius, and opacity tokens (and
/// overrides for the built-in semantic opacity vocabulary).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectTokens {
    /// Custom named spacing tokens in logical pixels (e.g. `"card-pad": 16.0`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub spacing: BTreeMap<String, f32>,
    /// Custom named corner-radius tokens in logical pixels (e.g. `"surface-radius": 10.0`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub radii: BTreeMap<String, f32>,
    /// Semantic opacity token overrides & custom opacity tokens (`0.0..=1.0`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub opacity: BTreeMap<String, f32>,
}

impl ProjectTokens {
    pub fn is_empty(&self) -> bool {
        self.spacing.is_empty() && self.radii.is_empty() && self.opacity.is_empty()
    }

    /// Adds or updates a custom spacing token. Returns the sanitized key if valid.
    pub fn set_spacing(&mut self, raw_name: &str, px: f32) -> Option<String> {
        let key = sanitize_token_name(raw_name);
        if key.is_empty() || SpacingTokenSlot::parse(&key).is_some() {
            return None;
        }
        self.spacing.insert(key.clone(), px.max(0.0));
        Some(key)
    }

    /// Adds or updates a custom radius token. Returns the sanitized key if valid.
    pub fn set_radius(&mut self, raw_name: &str, px: f32) -> Option<String> {
        let key = sanitize_token_name(raw_name);
        if key.is_empty() || RadiusTokenSlot::parse(&key).is_some() {
            return None;
        }
        self.radii.insert(key.clone(), px.max(0.0));
        Some(key)
    }

    /// Sets an opacity token (either overriding a built-in semantic slot or
    /// defining a custom token). Returns the sanitized key if valid.
    pub fn set_opacity(&mut self, raw_name: &str, value: f32) -> Option<String> {
        let key = sanitize_token_name(raw_name);
        if key.is_empty() {
            return None;
        }
        self.opacity.insert(key.clone(), value.clamp(0.0, 1.0));
        Some(key)
    }
}

// =============================================================================
// Resolved Tokens Snapshot & Reactive Signal Store (§3.3)
// =============================================================================

/// Concrete resolved snapshot of every design token for the active project,
/// theme, and Light/Dark pole.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTokens {
    /// Semantic colors (`"primary"`, `"surface-elevated"`, …) + `"$palette"` entries.
    pub colors: BTreeMap<String, Color>,
    /// Theme spacing (`"xs"`..`"xxl"`) + custom [`ProjectTokens::spacing`].
    pub spacing: BTreeMap<String, f32>,
    /// Theme radii (`"none"`..`"full"`) + custom [`ProjectTokens::radii`].
    pub radii: BTreeMap<String, f32>,
    /// Built-in semantic opacity + [`ProjectTokens::opacity`] overrides/customs.
    pub opacity: BTreeMap<String, f32>,
    /// Theme shadow elevation presets (`None`..`Xl`).
    pub shadows: BTreeMap<ShadowToken, ShadowPreset>,
    /// Theme typography scale metrics (`Display`..`Footnote`).
    pub typography: BTreeMap<TextTier, TextMetrics>,
    /// Named `$palette` keys (without leading `$`) currently defined on the active theme.
    pub palette_names: Vec<String>,
}

impl Default for ResolvedTokens {
    fn default() -> Self {
        let theme = lumina_ui::theme::FrostedTheme::new();
        Self::from_theme_and_project(&theme, &ProjectTokens::default(), &BTreeMap::new())
    }
}

impl ResolvedTokens {
    /// Builds a resolved token snapshot from an active `Theme`, project custom
    /// tokens, and active theme `$palette` map.
    pub fn from_theme_and_project(
        theme: &dyn Theme,
        project_tokens: &ProjectTokens,
        palette: &BTreeMap<String, Color>,
    ) -> Self {
        let tc = theme.colors();
        let mut colors = BTreeMap::new();
        for &role in ThemeColorRole::ALL {
            colors.insert(color_token_name(role).to_string(), role.get(tc));
        }
        let mut palette_names = Vec::with_capacity(palette.len());
        for (name, &col) in palette {
            colors.insert(format!("${name}"), col);
            palette_names.push(name.clone());
        }

        let mut spacing = BTreeMap::new();
        for &slot in SpacingTokenSlot::ALL {
            spacing.insert(slot.name().to_string(), slot.resolve_in(theme));
        }
        for (name, &px) in &project_tokens.spacing {
            spacing.insert(name.clone(), px.max(0.0));
        }

        let mut radii = BTreeMap::new();
        for &slot in RadiusTokenSlot::ALL {
            radii.insert(slot.name().to_string(), slot.resolve_in(theme));
        }
        for (name, &px) in &project_tokens.radii {
            radii.insert(name.clone(), px.max(0.0));
        }

        let mut opacity = BTreeMap::new();
        for &slot in OpacityTokenSlot::ALL {
            opacity.insert(slot.name().to_string(), slot.default_value());
        }
        for (name, &val) in &project_tokens.opacity {
            opacity.insert(name.clone(), val.clamp(0.0, 1.0));
        }

        let mut shadows = BTreeMap::new();
        for &lvl in ShadowToken::ALL {
            shadows.insert(lvl, theme.shadow_preset(lvl.to_shadow_level()));
        }

        let mut typography = BTreeMap::new();
        for &tier in TextTier::ALL {
            typography.insert(tier, theme.text_style(tier.into()));
        }

        Self {
            colors,
            spacing,
            radii,
            opacity,
            shadows,
            typography,
            palette_names,
        }
    }

    /// Resolves tokens for `project` at `pole`, pulling `$palette` entries from
    /// `Project::custom_theme` when active.
    pub fn from_project(project: &Project, pole: ThemePole) -> Self {
        let dark = pole == ThemePole::Dark;
        let theme = crate::canvas::resolve_project_theme_for_pole(project, dark);
        let (doc, _, _) = ThemeDocument::from_project_pole(project, pole);
        Self::from_theme_and_project(&*theme, &project.tokens, &doc.palette)
    }

    /// Resolves tokens for `project` using an already-resolved `theme` (for
    /// example under an accessibility simulation mode) and `pole`'s palette.
    pub fn from_project_with_theme(project: &Project, theme: &dyn Theme, pole: ThemePole) -> Self {
        let (doc, _, _) = ThemeDocument::from_project_pole(project, pole);
        Self::from_theme_and_project(theme, &project.tokens, &doc.palette)
    }

    /// Resolves a [`ColorValue`] — either literal hex (`#RRGGBB`/`#RRGGBBAA`),
    /// a `$palette` reference, or a semantic theme color token (`primary`,
    /// `surface-elevated`, `text_secondary`, …).
    pub fn resolve_color(&self, value: &ColorValue) -> Option<Color> {
        if value.is_hex() {
            return value.to_color();
        }
        let raw = value.0.trim();
        if raw.is_empty() {
            return None;
        }
        // Direct lookup (handles `$palette` entries verbatim).
        if let Some(&c) = self.colors.get(raw) {
            return Some(c);
        }
        if let Some(stripped) = raw.strip_prefix('$') {
            if let Some(&c) = self.colors.get(&format!("${stripped}")) {
                return Some(c);
            }
            if let Some(role) = color_role_from_token_name(stripped) {
                return self.colors.get(color_token_name(role)).copied();
            }
            return None;
        }
        if let Some(role) = color_role_from_token_name(raw) {
            return self.colors.get(color_token_name(role)).copied();
        }
        // Fallback: allow bare palette name without leading `$`.
        self.colors.get(&format!("${raw}")).copied()
    }

    /// Resolves a named spacing token (`"xs"`..`"xxl"` or custom).
    pub fn resolve_spacing(&self, name: &str) -> Option<f32> {
        if let Some(slot) = SpacingTokenSlot::parse(name) {
            return self.spacing.get(slot.name()).copied();
        }
        let norm = normalize_token_lookup(name);
        self.spacing
            .get(&norm)
            .or_else(|| self.spacing.get(name))
            .copied()
    }

    /// Resolves a named corner-radius token (`"none"`..`"full"` or custom).
    pub fn resolve_radius(&self, name: &str) -> Option<f32> {
        if let Some(slot) = RadiusTokenSlot::parse(name) {
            return self.radii.get(slot.name()).copied();
        }
        let norm = normalize_token_lookup(name);
        self.radii
            .get(&norm)
            .or_else(|| self.radii.get(name))
            .copied()
    }

    /// Resolves a named opacity token (`"opaque"`..`"ghost"` or custom).
    pub fn resolve_opacity(&self, name: &str) -> Option<f32> {
        if let Some(slot) = OpacityTokenSlot::parse(name) {
            return self.opacity.get(slot.name()).copied();
        }
        let norm = normalize_token_lookup(name);
        self.opacity
            .get(&norm)
            .or_else(|| self.opacity.get(name))
            .copied()
    }

    /// Resolves a [`ShadowToken`] elevation preset.
    pub fn resolve_shadow(&self, token: ShadowToken) -> ShadowPreset {
        self.shadows
            .get(&token)
            .copied()
            .unwrap_or(ShadowPreset::NONE)
    }

    /// Resolves a [`TextTier`] typography token.
    pub fn resolve_typography(&self, tier: TextTier) -> TextMetrics {
        self.typography.get(&tier).copied().unwrap_or_else(|| {
            lumina::TypeScale::default()
                .resolve(lumina::TextTier::Body, &lumina::Density::default())
                .with(|m| {
                    m.size = 14.0;
                    m.weight = lumina::FontWeight::Normal;
                    m.line_height = 20.0;
                    m.letter_spacing = 0.0;
                })
        })
    }

    /// Resolves the effective padding edges for `style`, preferring
    /// `style.tokens.padding` over raw `style.padding`.
    pub fn effective_padding(&self, style: &NodeStyle) -> Option<[f32; 4]> {
        if let Some(ref tok) = style.tokens.padding
            && let Some(px) = self.resolve_spacing(tok)
        {
            return Some([px, px, px, px]);
        }
        style.padding.as_ref().map(Edges::to_array)
    }

    /// Resolves the effective margin edges for `style`, preferring
    /// `style.tokens.margin` over raw `style.margin`.
    pub fn effective_margin(&self, style: &NodeStyle) -> Option<[f32; 4]> {
        if let Some(ref tok) = style.tokens.margin
            && let Some(px) = self.resolve_spacing(tok)
        {
            return Some([px, px, px, px]);
        }
        style.margin.as_ref().map(Edges::to_array)
    }

    /// Resolves the effective stack gap for `style`, preferring
    /// `style.tokens.gap` over raw `widget_gap`.
    pub fn effective_gap(&self, style: &NodeStyle, widget_gap: Option<f32>) -> Option<f32> {
        if let Some(ref tok) = style.tokens.gap
            && let Some(px) = self.resolve_spacing(tok)
        {
            return Some(px);
        }
        widget_gap
    }

    /// Resolves the effective corner radius for `style`, preferring
    /// `style.tokens.corner_radius` over raw `style.corner_radius`.
    pub fn effective_corner_radius(&self, style: &NodeStyle) -> Option<f32> {
        if let Some(ref tok) = style.tokens.corner_radius
            && let Some(px) = self.resolve_radius(tok)
        {
            return Some(px);
        }
        style.corner_radius
    }

    /// Resolves the effective opacity for `style`, preferring
    /// `style.tokens.opacity` over raw `style.opacity`.
    pub fn effective_opacity(&self, style: &NodeStyle) -> Option<f32> {
        if let Some(ref tok) = style.tokens.opacity
            && let Some(o) = self.resolve_opacity(tok)
        {
            return Some(o);
        }
        style.opacity
    }

    /// All available spacing token names (built-in order first, then custom sorted).
    pub fn spacing_names(&self) -> Vec<String> {
        let mut out: Vec<String> = SpacingTokenSlot::ALL
            .iter()
            .map(|s| s.name().to_string())
            .collect();
        for k in self.spacing.keys() {
            if SpacingTokenSlot::parse(k).is_none() {
                out.push(k.clone());
            }
        }
        out
    }

    /// All available radius token names (built-in order first, then custom sorted).
    pub fn radius_names(&self) -> Vec<String> {
        let mut out: Vec<String> = RadiusTokenSlot::ALL
            .iter()
            .map(|s| s.name().to_string())
            .collect();
        for k in self.radii.keys() {
            if RadiusTokenSlot::parse(k).is_none() {
                out.push(k.clone());
            }
        }
        out
    }

    /// All available opacity token names (built-in order first, then custom sorted).
    pub fn opacity_names(&self) -> Vec<String> {
        let mut out: Vec<String> = OpacityTokenSlot::ALL
            .iter()
            .map(|s| s.name().to_string())
            .collect();
        for k in self.opacity.keys() {
            if OpacityTokenSlot::parse(k).is_none() {
                out.push(k.clone());
            }
        }
        out
    }
}

/// Signal-backed reactive design token registry (§3.3).
///
/// Every token domain is backed by a `Signal<T>` so live token edits propagate
/// instantaneously across the canvas, Token Inspector, Inspector, and Live
/// Preview without rebuilding unrelated categories.
#[derive(Clone)]
pub struct ReactiveTokenStore {
    /// Complete resolved token snapshot.
    pub snapshot: Signal<ResolvedTokens>,
    /// Per-category reactive signals (only notified when their domain changes).
    pub colors: Signal<BTreeMap<String, Color>>,
    pub spacing: Signal<BTreeMap<String, f32>>,
    pub radii: Signal<BTreeMap<String, f32>>,
    pub opacity: Signal<BTreeMap<String, f32>>,
    pub shadows: Signal<BTreeMap<ShadowToken, ShadowPreset>>,
    pub typography: Signal<BTreeMap<TextTier, TextMetrics>>,
    /// Monotonic revision bumped whenever any token value changes.
    pub revision: Signal<u64>,
    /// Token currently hovered or selected in the Token Inspector; when `Some`,
    /// the canvas outlines every consuming widget for live propagation preview.
    pub highlighted_token: Signal<Option<TokenRef>>,
}

impl ReactiveTokenStore {
    /// Creates a reactive token store seeded from `project` at `pole`.
    pub fn new(project: &Project, pole: ThemePole) -> Self {
        let initial = ResolvedTokens::from_project(project, pole);
        Self {
            colors: Signal::new(initial.colors.clone()),
            spacing: Signal::new(initial.spacing.clone()),
            radii: Signal::new(initial.radii.clone()),
            opacity: Signal::new(initial.opacity.clone()),
            shadows: Signal::new(initial.shadows.clone()),
            typography: Signal::new(initial.typography.clone()),
            snapshot: Signal::new(initial),
            revision: Signal::new(0),
            highlighted_token: Signal::new(None),
        }
    }

    /// Recomputes resolved tokens from `project` at `pole`, updating only the
    /// category signals whose values actually changed.
    pub fn sync(&self, project: &Project, pole: ThemePole) -> bool {
        let next = ResolvedTokens::from_project(project, pole);
        let mut changed = false;
        if self.colors.get_untracked() != next.colors {
            self.colors.set(next.colors.clone());
            changed = true;
        }
        if self.spacing.get_untracked() != next.spacing {
            self.spacing.set(next.spacing.clone());
            changed = true;
        }
        if self.radii.get_untracked() != next.radii {
            self.radii.set(next.radii.clone());
            changed = true;
        }
        if self.opacity.get_untracked() != next.opacity {
            self.opacity.set(next.opacity.clone());
            changed = true;
        }
        if self.shadows.get_untracked() != next.shadows {
            self.shadows.set(next.shadows.clone());
            changed = true;
        }
        if self.typography.get_untracked() != next.typography {
            self.typography.set(next.typography.clone());
            changed = true;
        }
        if changed || self.snapshot.get_untracked() != next {
            self.snapshot.set(next);
            self.revision.update(|r| *r = r.wrapping_add(1));
            true
        } else {
            false
        }
    }
}

// =============================================================================
// Shared ThemeDocument Mutation Helper (auto-forking built-in themes)
// =============================================================================

/// Applies `mutate` to `project`'s active theme document for `pole`,
/// auto-forking built-in themes into `Project::custom_theme` (and preserving
/// paired Light/Dark poles when `project.is_adaptive()`).
pub fn mutate_project_theme_doc(
    project: &mut Project,
    pole: ThemePole,
    mutate: impl FnOnce(&mut ThemeDocument, &ThemeConfig),
) -> Result<(), String> {
    let (mut doc, is_custom, is_paired) = ThemeDocument::from_project_pole(project, pole);
    doc.sync_project_materials(&project.materials);
    let resolved = doc.resolve().unwrap_or_default();
    if !is_custom {
        doc.name = format!("Custom {}", builtin_display_name(&doc.base));
    }
    mutate(&mut doc, &resolved);

    let custom = if is_paired && pole == ThemePole::Dark {
        let (mut light_doc, _, _) = ThemeDocument::from_project_pole(project, ThemePole::Light);
        light_doc.sync_project_materials(&project.materials);
        light_doc.name = doc.name.clone();
        light_doc.format = doc.format;
        let dark_src = doc.to_source()?;
        light_doc.to_project_custom_theme_with_dark(Some(dark_src))?
    } else if is_paired && !is_custom {
        let (mut dark_doc, _, _) = ThemeDocument::from_project_pole(project, ThemePole::Dark);
        dark_doc.sync_project_materials(&project.materials);
        dark_doc.name = doc.name.clone();
        dark_doc.format = doc.format;
        let dark_src = dark_doc.to_source()?;
        doc.to_project_custom_theme_with_dark(Some(dark_src))?
    } else {
        let existing_dark = project
            .custom_theme
            .as_ref()
            .and_then(|ct| ct.dark_source.clone());
        doc.to_project_custom_theme_with_dark(existing_dark)?
    };

    project.custom_theme = Some(custom);
    project.app_theme = AppTheme::Custom;
    Ok(())
}

fn update_doc_type_tier(
    doc: &mut ThemeDocument,
    resolved: &ThemeConfig,
    tier: TextTier,
    mutate: impl FnOnce(&mut lumina::TextTierStyle),
) {
    let mut updated = resolved.type_scale.ramp[tier.into()];
    mutate(&mut updated);

    let ts_entry = doc
        .overrides
        .entry("type_scale".to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if !ts_entry.is_object() {
        *ts_entry = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(ts_map) = ts_entry.as_object_mut() {
        let ramp_entry = ts_map
            .entry("ramp".to_string())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if !ramp_entry.is_object() {
            *ramp_entry = serde_json::Value::Object(serde_json::Map::new());
        }
        if let Some(ramp_map) = ramp_entry.as_object_mut()
            && let Ok(val) = serde_json::to_value(updated)
        {
            ramp_map.insert(typography_ramp_key(tier).to_string(), val);
        }
    }
}

/// Writes a typography tier's font size (keeping its leading ratio intact)
/// into `doc.overrides["type_scale"]["ramp"][tier_key]`.
pub fn set_doc_type_tier_size(
    doc: &mut ThemeDocument,
    resolved: &ThemeConfig,
    tier: TextTier,
    new_size: f32,
) {
    update_doc_type_tier(doc, resolved, tier, |t| t.size = new_size.clamp(8.0, 96.0));
}

/// Writes a typography tier's line-height multiplier into
/// `doc.overrides["type_scale"]["ramp"][tier_key]`.
pub fn set_doc_type_tier_line_height(
    doc: &mut ThemeDocument,
    resolved: &ThemeConfig,
    tier: TextTier,
    new_line_height: f32,
) {
    update_doc_type_tier(doc, resolved, tier, |t| {
        t.line_height = new_line_height.clamp(0.8, 2.5);
    });
}

/// Writes a typography tier's letter spacing (tracking, logical px) into
/// `doc.overrides["type_scale"]["ramp"][tier_key]`.
pub fn set_doc_type_tier_letter_spacing(
    doc: &mut ThemeDocument,
    resolved: &ThemeConfig,
    tier: TextTier,
    new_letter_spacing: f32,
) {
    update_doc_type_tier(doc, resolved, tier, |t| {
        t.letter_spacing = new_letter_spacing.clamp(-4.0, 16.0);
    });
}

/// Writes a [`ShadowPreset`] override into `doc.overrides["shadows"][level_key]`.
pub fn set_doc_shadow_preset(doc: &mut ThemeDocument, level: ShadowToken, preset: ShadowPreset) {
    if let Ok(val) = serde_json::to_value(preset) {
        doc.set_nested_field("shadows", level.key(), val);
    }
}

// =============================================================================
// Token Usage Scanner (Consumer Tracking & Live Canvas Highlighting)
// =============================================================================

/// One widget property reference to a design token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenUsage {
    pub screen_idx: usize,
    pub screen_name: String,
    pub node_id: String,
    pub node_name: String,
    pub property: &'static str,
}

/// Index mapping every referenced [`TokenRef`] to its consuming widgets.
#[derive(Debug, Clone, Default)]
pub struct TokenUsageIndex {
    pub by_token: BTreeMap<TokenRef, Vec<TokenUsage>>,
}

impl TokenUsageIndex {
    /// Returns all usages of `token`, or an empty slice.
    pub fn usages(&self, token: &TokenRef) -> &[TokenUsage] {
        self.by_token.get(token).map_or(&[], Vec::as_slice)
    }

    /// Returns the number of distinct property bindings referencing `token`.
    pub fn count(&self, token: &TokenRef) -> usize {
        self.usages(token).len()
    }

    /// Returns the set of node IDs on `screen_idx` that consume `token`.
    pub fn matching_nodes_on_screen(&self, token: &TokenRef, screen_idx: usize) -> HashSet<String> {
        self.usages(token)
            .iter()
            .filter(|u| u.screen_idx == screen_idx)
            .map(|u| u.node_id.clone())
            .collect()
    }

    fn record(
        &mut self,
        category: TokenCategory,
        name: String,
        screen_idx: usize,
        screen_name: &str,
        node: &WidgetNode,
        property: &'static str,
    ) {
        self.by_token
            .entry(TokenRef::new(category, name))
            .or_default()
            .push(TokenUsage {
                screen_idx,
                screen_name: screen_name.to_string(),
                node_id: node.id.0.clone(),
                node_name: node.display_name().to_string(),
                property,
            });
    }
}

/// Canonicalizes a color token reference string for indexing (`"primary"`, `"$brand"`, …).
fn canonical_color_token_key(cv: &ColorValue) -> Option<String> {
    if cv.is_hex() {
        return None;
    }
    let raw = cv.0.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(stripped) = raw.strip_prefix('$') {
        if let Some(role) = color_role_from_token_name(stripped) {
            return Some(color_token_name(role).to_string());
        }
        return Some(format!("${stripped}"));
    }
    if let Some(role) = color_role_from_token_name(raw) {
        return Some(color_token_name(role).to_string());
    }
    Some(normalize_token_lookup(raw))
}

fn scan_style_tokens(
    style: &NodeStyle,
    screen_idx: usize,
    screen_name: &str,
    node: &WidgetNode,
    out: &mut TokenUsageIndex,
) {
    if let Some(ref bg) = style.background
        && let Some(key) = canonical_color_token_key(bg)
    {
        out.record(
            TokenCategory::Colors,
            key,
            screen_idx,
            screen_name,
            node,
            "Background",
        );
    }
    if let Some(ref tc) = style.text_color
        && let Some(key) = canonical_color_token_key(tc)
    {
        out.record(
            TokenCategory::Colors,
            key,
            screen_idx,
            screen_name,
            node,
            "Text Color",
        );
    }
    if let Some(ref bc) = style.border_color {
        match bc {
            BorderColors::Uniform(c) => {
                if let Some(key) = canonical_color_token_key(c) {
                    out.record(
                        TokenCategory::Colors,
                        key,
                        screen_idx,
                        screen_name,
                        node,
                        "Border",
                    );
                }
            }
            BorderColors::Individual {
                top,
                right,
                bottom,
                left,
            } => {
                for (prop, col) in [
                    ("Border Top", top),
                    ("Border Right", right),
                    ("Border Bottom", bottom),
                    ("Border Left", left),
                ] {
                    if let Some(c) = col
                        && let Some(key) = canonical_color_token_key(c)
                    {
                        out.record(
                            TokenCategory::Colors,
                            key,
                            screen_idx,
                            screen_name,
                            node,
                            prop,
                        );
                    }
                }
            }
        }
    }
    if let Some(ref tok) = style.tokens.padding {
        let key = SpacingTokenSlot::parse(tok)
            .map(|s| s.name().to_string())
            .unwrap_or_else(|| normalize_token_lookup(tok));
        out.record(
            TokenCategory::Spacing,
            key,
            screen_idx,
            screen_name,
            node,
            "Padding",
        );
    }
    if let Some(ref tok) = style.tokens.margin {
        let key = SpacingTokenSlot::parse(tok)
            .map(|s| s.name().to_string())
            .unwrap_or_else(|| normalize_token_lookup(tok));
        out.record(
            TokenCategory::Spacing,
            key,
            screen_idx,
            screen_name,
            node,
            "Margin",
        );
    }
    if let Some(ref tok) = style.tokens.gap {
        let key = SpacingTokenSlot::parse(tok)
            .map(|s| s.name().to_string())
            .unwrap_or_else(|| normalize_token_lookup(tok));
        out.record(
            TokenCategory::Spacing,
            key,
            screen_idx,
            screen_name,
            node,
            "Gap",
        );
    }
    if let Some(ref tok) = style.tokens.corner_radius {
        let key = RadiusTokenSlot::parse(tok)
            .map(|s| s.name().to_string())
            .unwrap_or_else(|| normalize_token_lookup(tok));
        out.record(
            TokenCategory::Radii,
            key,
            screen_idx,
            screen_name,
            node,
            "Corner Radius",
        );
    }
    if let Some(ref tok) = style.tokens.opacity {
        let key = OpacityTokenSlot::parse(tok)
            .map(|s| s.name().to_string())
            .unwrap_or_else(|| normalize_token_lookup(tok));
        out.record(
            TokenCategory::Opacity,
            key,
            screen_idx,
            screen_name,
            node,
            "Opacity",
        );
    }
    if let Some(tier) = style.text_tier {
        out.record(
            TokenCategory::Typography,
            typography_token_name(tier).to_string(),
            screen_idx,
            screen_name,
            node,
            "Typography",
        );
    }
    if let Some(shadow) = style.shadow {
        out.record(
            TokenCategory::Shadows,
            shadow.token_name().to_string(),
            screen_idx,
            screen_name,
            node,
            "Shadow",
        );
    }
    if let Some(MaterialRef::Named(name)) = &style.material {
        out.record(
            TokenCategory::Materials,
            name.clone(),
            screen_idx,
            screen_name,
            node,
            "Material",
        );
    }
}

fn scan_node_tokens(
    node: &WidgetNode,
    screen_idx: usize,
    screen_name: &str,
    out: &mut TokenUsageIndex,
) {
    scan_style_tokens(&node.style, screen_idx, screen_name, node, out);

    // Widget-level ColorValue slots (Icon.color, Image.tint, Divider.color)
    match &node.widget {
        Widget::Icon {
            color: Some(cv), ..
        } => {
            if let Some(key) = canonical_color_token_key(cv) {
                out.record(
                    TokenCategory::Colors,
                    key,
                    screen_idx,
                    screen_name,
                    node,
                    "Icon Color",
                );
            }
        }
        Widget::Image { tint: Some(cv), .. } => {
            if let Some(key) = canonical_color_token_key(cv) {
                out.record(
                    TokenCategory::Colors,
                    key,
                    screen_idx,
                    screen_name,
                    node,
                    "Image Tint",
                );
            }
        }
        Widget::Divider {
            color: Some(cv), ..
        } => {
            if let Some(key) = canonical_color_token_key(cv) {
                out.record(
                    TokenCategory::Colors,
                    key,
                    screen_idx,
                    screen_name,
                    node,
                    "Divider Color",
                );
            }
        }
        _ => {}
    }

    for ov in node.responsive.values() {
        scan_style_tokens(&ov.style, screen_idx, screen_name, node, out);
    }
    for child in &node.children {
        scan_node_tokens(child, screen_idx, screen_name, out);
    }
    for variant in node.states.values() {
        scan_node_tokens(variant, screen_idx, screen_name, out);
    }
}

/// Scans every screen in `project` to build a live consumer index for all tokens.
pub fn scan_token_usages(project: &Project) -> TokenUsageIndex {
    let mut out = TokenUsageIndex::default();
    for (idx, screen) in project.screens.iter().enumerate() {
        scan_node_tokens(&screen.root, idx, &screen.name, &mut out);
    }
    out
}

// =============================================================================
// Batch Token Edits (§3.3)
// =============================================================================

/// Single-operation undoable batch edit across tokens or node styles (§3.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BatchEditOp {
    /// Adjust every explicit node `border_width` across all screens by `delta_px`
    /// (e.g. `-1.0` = "make all borders 1px thinner"). Uniform borders clamped to
    /// `0.0` are cleared cleanly to `None`.
    AdjustAllBorders { delta_px: f32 },
    /// Shift all variable corner-radius tokens (`sm..xl` + custom radii) by `delta_px`.
    AdjustAllRadii { delta_px: f32 },
    /// Multiply all spacing tokens (`xs..xxl` + custom spacing) by `factor`.
    ScaleAllSpacing { factor: f32 },
    /// Shift all 10 typography scale tiers by `delta_px`.
    AdjustAllTypeSizes { delta_px: f32 },
    /// Shift all non-opaque opacity tokens by `delta`.
    AdjustAllOpacities { delta: f32 },
    /// Convert raw hex colors, raw uniform padding/margin/gap, raw corner radii,
    /// and raw opacities that match active tokens into live token bindings.
    TokenizeRawValues,
}

/// Summary of how many targets a [`BatchEditOp`] will affect (or affected).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatchEditSummary {
    pub affected_count: usize,
    pub screen_count: usize,
}

impl BatchEditOp {
    /// Concise human-readable toast description after applying this batch edit.
    pub fn toast_message(self, summary: BatchEditSummary) -> String {
        if summary.affected_count == 0 {
            return "No matching properties or tokens to update".to_string();
        }
        match self {
            Self::AdjustAllBorders { delta_px } => {
                let sign = if delta_px >= 0.0 { "+" } else { "" };
                format!(
                    "Adjusted {} border{} by {sign}{delta_px:.1} px across {} screen{}",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" },
                    summary.screen_count,
                    if summary.screen_count == 1 { "" } else { "s" }
                )
            }
            Self::AdjustAllRadii { delta_px } => {
                let sign = if delta_px >= 0.0 { "+" } else { "" };
                format!(
                    "Shifted {} radius token{} by {sign}{delta_px:.1} px",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" }
                )
            }
            Self::ScaleAllSpacing { factor } => {
                format!(
                    "Scaled {} spacing token{} by \u{00D7}{factor:.2}",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" }
                )
            }
            Self::AdjustAllTypeSizes { delta_px } => {
                let sign = if delta_px >= 0.0 { "+" } else { "" };
                format!(
                    "Shifted {} typography tier{} by {sign}{delta_px:.1} px",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" }
                )
            }
            Self::AdjustAllOpacities { delta } => {
                let pct = (delta * 100.0).round() as i32;
                let sign = if pct >= 0 { "+" } else { "" };
                format!(
                    "Shifted {} opacity token{} by {sign}{pct}%",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" }
                )
            }
            Self::TokenizeRawValues => {
                format!(
                    "Bound {} raw value{} to matching tokens across {} screen{}",
                    summary.affected_count,
                    if summary.affected_count == 1 { "" } else { "s" },
                    summary.screen_count,
                    if summary.screen_count == 1 { "" } else { "s" }
                )
            }
        }
    }
}

fn adjust_border_edges(edges: &mut Option<Edges>, delta_px: f32) -> bool {
    let Some(e) = edges.as_mut() else {
        return false;
    };
    match e {
        Edges::Uniform(w) => {
            let next = (*w + delta_px).max(0.0);
            let diff = (next - *w).abs() > 1e-4;
            *w = next;
            if next <= 1e-4 {
                *edges = None;
            }
            diff
        }
        Edges::Individual {
            top,
            right,
            bottom,
            left,
        } => {
            let mut any = false;
            for side in [&mut *top, &mut *right, &mut *bottom, &mut *left] {
                if *side > 0.0 || delta_px > 0.0 {
                    let next = (*side + delta_px).max(0.0);
                    if (next - *side).abs() > 1e-4 {
                        *side = next;
                        any = true;
                    }
                }
            }
            if *top <= 1e-4 && *right <= 1e-4 && *bottom <= 1e-4 && *left <= 1e-4 {
                *edges = None;
            }
            any
        }
    }
}

fn walk_adjust_borders(node: &mut WidgetNode, delta_px: f32) -> usize {
    let mut count = usize::from(adjust_border_edges(&mut node.style.border_width, delta_px));
    for ov in node.responsive.values_mut() {
        count += usize::from(adjust_border_edges(&mut ov.style.border_width, delta_px));
    }
    for child in &mut node.children {
        count += walk_adjust_borders(child, delta_px);
    }
    for variant in node.states.values_mut() {
        count += walk_adjust_borders(variant, delta_px);
    }
    count
}

fn match_color_token(color: Color, tokens: &ResolvedTokens) -> Option<String> {
    let target = color.to_rgba8();
    // Prefer semantic roles in canonical order before custom `$palette` entries.
    for &role in ThemeColorRole::ALL {
        let key = color_token_name(role);
        if let Some(&c) = tokens.colors.get(key) {
            let cand = c.to_rgba8();
            if target
                .iter()
                .zip(cand.iter())
                .all(|(a, b)| a.abs_diff(*b) <= 3)
            {
                return Some(key.to_string());
            }
        }
    }
    for name in &tokens.palette_names {
        let key = format!("${name}");
        if let Some(&c) = tokens.colors.get(&key) {
            let cand = c.to_rgba8();
            if target
                .iter()
                .zip(cand.iter())
                .all(|(a, b)| a.abs_diff(*b) <= 3)
            {
                return Some(key);
            }
        }
    }
    None
}

fn match_spacing_token(px: f32, tokens: &ResolvedTokens) -> Option<String> {
    for name in tokens.spacing_names() {
        if let Some(&val) = tokens.spacing.get(&name)
            && (val - px).abs() <= 0.5
        {
            return Some(name);
        }
    }
    None
}

fn match_radius_token(px: f32, tokens: &ResolvedTokens) -> Option<String> {
    for name in tokens.radius_names() {
        if let Some(&val) = tokens.radii.get(&name)
            && (val - px).abs() <= 0.5
        {
            return Some(name);
        }
    }
    None
}

fn match_opacity_token(opacity: f32, tokens: &ResolvedTokens) -> Option<String> {
    for name in tokens.opacity_names() {
        if let Some(&val) = tokens.opacity.get(&name)
            && (val - opacity).abs() <= 0.02
        {
            return Some(name);
        }
    }
    None
}

fn tokenize_style(style: &mut NodeStyle, tokens: &ResolvedTokens) -> usize {
    let mut count = 0usize;

    if let Some(ref mut bg) = style.background
        && bg.is_hex()
        && let Some(c) = bg.to_color()
        && let Some(tok) = match_color_token(c, tokens)
    {
        *bg = ColorValue::token(&tok);
        count += 1;
    }

    if let Some(ref mut tc) = style.text_color
        && tc.is_hex()
        && let Some(c) = tc.to_color()
        && let Some(tok) = match_color_token(c, tokens)
    {
        *tc = ColorValue::token(&tok);
        count += 1;
    }

    if let Some(ref mut bc) = style.border_color {
        match bc {
            BorderColors::Uniform(cv) => {
                if cv.is_hex()
                    && let Some(c) = cv.to_color()
                    && let Some(tok) = match_color_token(c, tokens)
                {
                    *cv = ColorValue::token(&tok);
                    count += 1;
                }
            }
            BorderColors::Individual {
                top,
                right,
                bottom,
                left,
            } => {
                for slot in [top, right, bottom, left] {
                    if let Some(cv) = slot
                        && cv.is_hex()
                        && let Some(c) = cv.to_color()
                        && let Some(tok) = match_color_token(c, tokens)
                    {
                        *cv = ColorValue::token(&tok);
                        count += 1;
                    }
                }
            }
        }
    }

    if style.tokens.padding.is_none()
        && let Some(Edges::Uniform(px)) = style.padding
        && let Some(tok) = match_spacing_token(px, tokens)
    {
        style.tokens.padding = Some(tok);
        style.padding = None;
        count += 1;
    }

    if style.tokens.margin.is_none()
        && let Some(Edges::Uniform(px)) = style.margin
        && let Some(tok) = match_spacing_token(px, tokens)
    {
        style.tokens.margin = Some(tok);
        style.margin = None;
        count += 1;
    }

    if style.tokens.corner_radius.is_none()
        && let Some(r) = style.corner_radius
        && let Some(tok) = match_radius_token(r, tokens)
    {
        style.tokens.corner_radius = Some(tok);
        style.corner_radius = None;
        count += 1;
    }

    if style.tokens.opacity.is_none()
        && let Some(o) = style.opacity
        && let Some(tok) = match_opacity_token(o, tokens)
    {
        style.tokens.opacity = Some(tok);
        style.opacity = None;
        count += 1;
    }

    count
}

fn walk_tokenize(node: &mut WidgetNode, tokens: &ResolvedTokens) -> usize {
    let mut count = tokenize_style(&mut node.style, tokens);

    // Also tokenize stack gap if raw gap matches a spacing token.
    if node.style.tokens.gap.is_none() {
        let raw_gap = match &mut node.widget {
            Widget::VStack { gap } | Widget::HStack { gap } => gap.as_mut(),
            _ => None,
        };
        if let Some(g) = raw_gap
            && let Some(tok) = match_spacing_token(*g, tokens)
        {
            node.style.tokens.gap = Some(tok);
            match &mut node.widget {
                Widget::VStack { gap } | Widget::HStack { gap } => *gap = None,
                _ => {}
            }
            count += 1;
        }
    }

    // Also tokenize Icon/Image/Divider raw hex colors.
    match &mut node.widget {
        Widget::Icon {
            color: Some(cv), ..
        }
        | Widget::Image { tint: Some(cv), .. }
        | Widget::Divider {
            color: Some(cv), ..
        } => {
            if cv.is_hex()
                && let Some(c) = cv.to_color()
                && let Some(tok) = match_color_token(c, tokens)
            {
                *cv = ColorValue::token(&tok);
                count += 1;
            }
        }
        _ => {}
    }

    for ov in node.responsive.values_mut() {
        count += tokenize_style(&mut ov.style, tokens);
    }
    for child in &mut node.children {
        count += walk_tokenize(child, tokens);
    }
    for variant in node.states.values_mut() {
        count += walk_tokenize(variant, tokens);
    }
    count
}

/// Computes the exact impact of `op` without mutating `project`.
pub fn preview_batch_edit(project: &Project, pole: ThemePole, op: BatchEditOp) -> BatchEditSummary {
    let mut probe = project.clone();
    apply_batch_edit(&mut probe, pole, op)
}

/// Applies `op` in-place on `project` (intended to run inside a single
/// `edit::commit` transaction for one-step undo) and returns the change summary.
pub fn apply_batch_edit(
    project: &mut Project,
    pole: ThemePole,
    op: BatchEditOp,
) -> BatchEditSummary {
    match op {
        BatchEditOp::AdjustAllBorders { delta_px } => {
            let mut affected = 0usize;
            let mut screens = 0usize;
            for screen in &mut project.screens {
                let n = walk_adjust_borders(&mut screen.root, delta_px);
                if n > 0 {
                    affected += n;
                    screens += 1;
                }
            }
            for comp in &mut project.components {
                affected += walk_adjust_borders(&mut comp.root, delta_px);
            }
            BatchEditSummary {
                affected_count: affected,
                screen_count: screens,
            }
        }
        BatchEditOp::AdjustAllRadii { delta_px } => {
            let mut count = 0usize;
            let _ = mutate_project_theme_doc(project, pole, |doc, res| {
                for (key, cur) in [
                    ("sm", res.radii.sm),
                    ("md", res.radii.md),
                    ("lg", res.radii.lg),
                    ("xl", res.radii.xl),
                ] {
                    let next = ((cur + delta_px).max(0.0) * 2.0).round() / 2.0;
                    if (next - cur).abs() > 1e-4 {
                        doc.set_nested_field("radii", key, serde_json::json!(next));
                        count += 1;
                    }
                }
            });
            for val in project.tokens.radii.values_mut() {
                let next = ((*val + delta_px).max(0.0) * 2.0).round() / 2.0;
                if (next - *val).abs() > 1e-4 {
                    *val = next;
                    count += 1;
                }
            }
            BatchEditSummary {
                affected_count: count,
                screen_count: project.screens.len(),
            }
        }
        BatchEditOp::ScaleAllSpacing { factor } => {
            let factor = factor.clamp(0.25, 4.0);
            let mut count = 0usize;
            let _ = mutate_project_theme_doc(project, pole, |doc, res| {
                for (key, cur) in [
                    ("xs", res.spacing.xs),
                    ("sm", res.spacing.sm),
                    ("md", res.spacing.md),
                    ("lg", res.spacing.lg),
                    ("xl", res.spacing.xl),
                    ("xxl", res.spacing.xxl),
                ] {
                    let next = ((cur * factor).max(0.0) * 2.0).round() / 2.0;
                    if (next - cur).abs() > 1e-4 {
                        doc.set_nested_field("spacing", key, serde_json::json!(next));
                        count += 1;
                    }
                }
            });
            for val in project.tokens.spacing.values_mut() {
                let next = ((*val * factor).max(0.0) * 2.0).round() / 2.0;
                if (next - *val).abs() > 1e-4 {
                    *val = next;
                    count += 1;
                }
            }
            BatchEditSummary {
                affected_count: count,
                screen_count: project.screens.len(),
            }
        }
        BatchEditOp::AdjustAllTypeSizes { delta_px } => {
            let mut count = 0usize;
            let _ = mutate_project_theme_doc(project, pole, |doc, res| {
                for &tier in TextTier::ALL {
                    let cur = res.type_scale.ramp[tier.into()].size;
                    let next = (cur + delta_px).clamp(8.0, 96.0);
                    if (next - cur).abs() > 1e-4 {
                        set_doc_type_tier_size(doc, res, tier, next);
                        count += 1;
                    }
                }
            });
            BatchEditSummary {
                affected_count: count,
                screen_count: project.screens.len(),
            }
        }
        BatchEditOp::AdjustAllOpacities { delta } => {
            let mut count = 0usize;
            let keys: Vec<String> = {
                let resolved = ResolvedTokens::from_project(project, pole);
                resolved
                    .opacity_names()
                    .into_iter()
                    .filter(|k| k != "opaque")
                    .collect()
            };
            let current_map = ResolvedTokens::from_project(project, pole).opacity;
            for key in keys {
                if let Some(&cur) = current_map.get(&key) {
                    let next = ((cur + delta).clamp(0.05, 1.0) * 100.0).round() / 100.0;
                    if (next - cur).abs() > 1e-4 {
                        project.tokens.opacity.insert(key, next);
                        count += 1;
                    }
                }
            }
            BatchEditSummary {
                affected_count: count,
                screen_count: project.screens.len(),
            }
        }
        BatchEditOp::TokenizeRawValues => {
            let resolved = ResolvedTokens::from_project(project, pole);
            let mut affected = 0usize;
            let mut screens = 0usize;
            for screen in &mut project.screens {
                let n = walk_tokenize(&mut screen.root, &resolved);
                if n > 0 {
                    affected += n;
                    screens += 1;
                }
            }
            for comp in &mut project.components {
                affected += walk_tokenize(&mut comp.root, &resolved);
            }
            BatchEditSummary {
                affected_count: affected,
                screen_count: screens,
            }
        }
    }
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::Screen;

    #[test]
    fn resolve_builtin_and_custom_tokens_across_all_categories() {
        let mut proj = Project::new("Token Demo");
        proj.tokens.set_spacing("Card Pad", 20.0);
        proj.tokens.set_radius("Surface Radius", 14.0);
        proj.tokens.set_opacity("scrim", 0.42);
        proj.tokens.set_opacity("veil", 0.25);

        let resolved = ResolvedTokens::from_project(&proj, ThemePole::Light);

        // Colors: semantic kebab-case & snake_case & hex all resolve.
        assert!(
            resolved
                .resolve_color(&ColorValue::token("primary"))
                .is_some()
        );
        assert_eq!(
            resolved.resolve_color(&ColorValue::token("surface-elevated")),
            resolved.resolve_color(&ColorValue::token("surface_elevated")),
        );
        assert_eq!(
            resolved.resolve_color(&ColorValue::hex("#FF5500")),
            Some(Color::hex(0xFF5500)),
        );

        // Spacing: built-in + custom.
        assert!(resolved.resolve_spacing("md").unwrap() > 0.0);
        assert_eq!(resolved.resolve_spacing("card-pad"), Some(20.0));

        // Radii: built-in + custom.
        assert_eq!(resolved.resolve_radius("none"), Some(0.0));
        assert_eq!(resolved.resolve_radius("surface-radius"), Some(14.0));

        // Opacity: built-in default + override + custom.
        assert_eq!(resolved.resolve_opacity("opaque"), Some(1.0));
        assert_eq!(resolved.resolve_opacity("scrim"), Some(0.42));
        assert_eq!(resolved.resolve_opacity("veil"), Some(0.25));

        // Typography & Shadows.
        assert!(resolved.resolve_typography(TextTier::Body).size > 0.0);
        assert!(resolved.resolve_shadow(ShadowToken::Md).softness >= 0.0);
    }

    #[test]
    fn reactive_token_store_updates_signals_on_change() {
        let mut proj = Project::new("Reactive");
        let store = ReactiveTokenStore::new(&proj, ThemePole::Light);
        let initial_rev = store.revision.get_untracked();

        // No-op sync does not bump revision.
        assert!(!store.sync(&proj, ThemePole::Light));
        assert_eq!(store.revision.get_untracked(), initial_rev);

        // Changing a custom radius updates the radii signal and bumps revision.
        proj.tokens.set_radius("surface-radius", 18.0);
        assert!(store.sync(&proj, ThemePole::Light));
        assert_eq!(store.revision.get_untracked(), initial_rev + 1);
        assert_eq!(
            store.radii.get_untracked().get("surface-radius"),
            Some(&18.0)
        );
    }

    #[test]
    fn scan_token_usages_finds_consumers_across_screens_and_states() {
        let mut proj = Project::new("Usages");
        let mut card = WidgetNode::new(Widget::Panel { glass: None });
        card.style.background = Some(ColorValue::token("surface"));
        card.style.tokens.corner_radius = Some("md".into());
        card.style.tokens.padding = Some("lg".into());
        card.style.shadow = Some(ShadowToken::Sm);
        card.style.tokens.opacity = Some("subtle".into());

        let mut heading = WidgetNode::new(Widget::Label {
            text: "Title".into(),
        });
        heading.style.text_tier = Some(TextTier::Title);
        heading.style.text_color = Some(ColorValue::token("primary"));
        card.children.push(heading);

        proj.screens[0].root.children.push(card);

        let index = scan_token_usages(&proj);
        assert_eq!(
            index.count(&TokenRef::new(TokenCategory::Colors, "surface")),
            1
        );
        assert_eq!(
            index.count(&TokenRef::new(TokenCategory::Colors, "primary")),
            1
        );
        assert_eq!(index.count(&TokenRef::new(TokenCategory::Radii, "md")), 1);
        assert_eq!(index.count(&TokenRef::new(TokenCategory::Spacing, "lg")), 1);
        assert_eq!(
            index.count(&TokenRef::new(TokenCategory::Shadows, "shadow-sm")),
            1
        );
        assert_eq!(
            index.count(&TokenRef::new(TokenCategory::Opacity, "subtle")),
            1
        );
        assert_eq!(
            index.count(&TokenRef::new(TokenCategory::Typography, "title-text")),
            1
        );
    }

    #[test]
    fn batch_edit_make_all_borders_1px_thinner_and_adjust_radii() {
        let mut proj = Project::new("Batch");
        let mut a = WidgetNode::new(Widget::Panel { glass: None });
        a.style.border_width = Some(Edges::Uniform(2.0));
        let mut b = WidgetNode::new(Widget::Panel { glass: None });
        b.style.border_width = Some(Edges::Uniform(1.0));
        let mut c = WidgetNode::new(Widget::Panel { glass: None });
        c.style.border_width = Some(Edges::Individual {
            top: 2.0,
            right: 0.0,
            bottom: 1.0,
            left: 0.0,
        });
        proj.screens[0].root.children.extend([a, b, c]);

        let summary = apply_batch_edit(
            &mut proj,
            ThemePole::Light,
            BatchEditOp::AdjustAllBorders { delta_px: -1.0 },
        );
        assert_eq!(summary.affected_count, 3);
        assert_eq!(summary.screen_count, 1);

        let kids = &proj.screens[0].root.children;
        assert_eq!(kids[0].style.border_width, Some(Edges::Uniform(1.0)));
        assert_eq!(kids[1].style.border_width, None);
        assert_eq!(
            kids[2].style.border_width,
            Some(Edges::Individual {
                top: 1.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
        );

        // Batch radii adjustment auto-forks the theme and updates custom radii too.
        proj.tokens.set_radius("surface-radius", 10.0);
        let before = ResolvedTokens::from_project(&proj, ThemePole::Light);
        let r_summary = apply_batch_edit(
            &mut proj,
            ThemePole::Light,
            BatchEditOp::AdjustAllRadii { delta_px: 2.0 },
        );
        assert!(r_summary.affected_count >= 5);
        assert_eq!(proj.app_theme, AppTheme::Custom);
        let after = ResolvedTokens::from_project(&proj, ThemePole::Light);
        assert!(
            (after.resolve_radius("md").unwrap() - (before.resolve_radius("md").unwrap() + 2.0))
                .abs()
                < 0.01
        );
        assert_eq!(after.resolve_radius("surface-radius"), Some(12.0));
    }

    #[test]
    fn batch_tokenize_raw_values_converts_matching_styles() {
        let mut proj = Project::new("Tokenize");
        let resolved = ResolvedTokens::from_project(&proj, ThemePole::Light);
        let primary_hex = ColorValue::from_color(
            resolved
                .resolve_color(&ColorValue::token("primary"))
                .unwrap(),
        );
        let md_pad = resolved.resolve_spacing("md").unwrap();
        let lg_rad = resolved.resolve_radius("lg").unwrap();

        let mut panel = WidgetNode::new(Widget::Panel { glass: None });
        panel.style.background = Some(primary_hex);
        panel.style.padding = Some(Edges::Uniform(md_pad));
        panel.style.corner_radius = Some(lg_rad);
        panel.style.opacity = Some(0.65);
        proj.screens[0].root.children.push(panel);

        let mut second = Screen::new("Detail");
        let mut stack = WidgetNode::new(Widget::VStack {
            gap: Some(resolved.resolve_spacing("sm").unwrap()),
        });
        stack.style.margin = Some(Edges::Uniform(md_pad));
        second.root.children.push(stack);
        proj.screens.push(second);

        let summary = apply_batch_edit(&mut proj, ThemePole::Light, BatchEditOp::TokenizeRawValues);
        // 6 explicit widget overrides + 2 default Screen root VStack `gap: Some(8.0)` slots.
        assert_eq!(summary.affected_count, 8);
        assert_eq!(summary.screen_count, 2);

        let p = &proj.screens[0].root.children[0];
        assert_eq!(p.style.background, Some(ColorValue::token("primary")));
        assert_eq!(p.style.tokens.padding.as_deref(), Some("md"));
        assert_eq!(p.style.padding, None);
        assert_eq!(p.style.tokens.corner_radius.as_deref(), Some("lg"));
        assert_eq!(p.style.corner_radius, None);
        assert_eq!(p.style.tokens.opacity.as_deref(), Some("muted"));
        assert_eq!(p.style.opacity, None);

        let st = &proj.screens[1].root.children[0];
        assert_eq!(st.style.tokens.gap.as_deref(), Some("sm"));
        assert_eq!(st.style.tokens.margin.as_deref(), Some("md"));
    }

    #[test]
    fn type_tier_line_height_and_letter_spacing_edit_and_clamp() {
        let mut doc = crate::theme_editor::ThemeDocument::from_builtin("frosted");
        let base_cfg = doc.resolve().expect("resolve base");
        let base_body = base_cfg.type_scale.ramp[TextTier::Body.into()];

        set_doc_type_tier_line_height(&mut doc, &base_cfg, TextTier::Body, 1.75);
        let mid_cfg = doc.resolve().expect("resolve mid");
        set_doc_type_tier_letter_spacing(&mut doc, &mid_cfg, TextTier::Body, 1.25);
        let edited_cfg = doc.resolve().expect("resolve edited");
        let edited = edited_cfg.type_scale.ramp[TextTier::Body.into()];
        assert!((edited.size - base_body.size).abs() < 0.01);
        assert!(
            (edited.line_height - 1.75).abs() < 0.001,
            "expected line_height 1.75, got {}",
            edited.line_height
        );
        assert!((edited.letter_spacing - 1.25).abs() < 0.001);

        // Extreme values clamp cleanly.
        set_doc_type_tier_line_height(&mut doc, &edited_cfg, TextTier::Title, 9.0);
        let mid2_cfg = doc.resolve().expect("resolve mid2");
        set_doc_type_tier_letter_spacing(&mut doc, &mid2_cfg, TextTier::Title, 99.0);
        let clamped_cfg = doc.resolve().expect("resolve clamped");
        let clamped = clamped_cfg.type_scale.ramp[TextTier::Title.into()];
        assert!((clamped.line_height - 2.5).abs() < 0.001);
        assert!((clamped.letter_spacing - 16.0).abs() < 0.001);
    }
}
