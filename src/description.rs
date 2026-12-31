#![allow(dead_code)] // Infrastructure for Phase 1.2+ — used by canvas, inspector, export.

//! Description Format — the serializable UI tree at the heart of every design.
//!
//! This module defines [`WidgetNode`], the tree structure that is the source
//! of truth for all designs in Lumina Builder. Every node is a widget with
//! type-specific properties, common style overrides, named event bindings,
//! and ordered children.
//!
//! The format supports lossless JSON round-tripping with schema versioning
//! for forward compatibility.

use serde::{Deserialize, Serialize};

mod binding;
mod component;
mod events;
mod node;
mod project;
mod reactions;
mod responsive;
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
mod widget;

pub use crate::materials::{MaterialDef, MaterialPreset, MaterialPresetCategory, MaterialRef};
pub use crate::tokens::{ProjectTokens, ShadowToken, TokenBindings};

#[allow(unused_imports)]
pub use binding::{
    I18N_BINDING_PREFIX, RepeaterBinding, format_i18n_binding, json_value_to_display_string,
    parse_i18n_binding, resolve_binding_value, resolve_bound_widget,
    resolve_widget_i18n_and_pseudo,
};
#[allow(unused_imports)]
pub use component::{
    ComponentDef, ComponentEventDef, ComponentId, ComponentPropDef, ComponentPropKind,
    ComponentPropValue, DEFAULT_COMPONENT_HEIGHT, DEFAULT_COMPONENT_WIDTH,
    MAX_COMPONENT_NESTING_DEPTH, PROP_BINDING_PREFIX, apply_prop_bindings, collect_component_refs,
    component_contains_slot, component_expanded_widget_counts, count_component_slots,
    detect_component_cycle, expand_component_instance_scoped, format_prop_binding,
    materialize_component_instance, parse_prop_binding, resolve_instance_props,
    sanitize_component_ident, validate_component_ident,
};
pub use events::{
    DEFAULT_DRAWER_SIZE, DEFAULT_MODAL_MAX_WIDTH, DrawerEdgeKind, EventAction, NavMode,
    NavTransitionKind, ScreenPresentation, SheetDetent,
};
pub use node::{Screen, WidgetNode, state_variant_name, validate_state_name};
#[allow(unused_imports)]
pub use project::{
    AppTheme, AppearanceMode, BrokenNavRef, DEFAULT_TRAFFIC_LIGHT_INSET, ExportSettings,
    HighContrastMode, NavEdge, OverlayRef, Project, ProjectClosePolicy, ProjectCustomTheme,
    ProjectI18n, ProjectMetadata, SCHEMA_VERSION, SearchHit, ShipSettings, ThemeFileFormat,
    WindowBackdrop, WindowChrome,
};
#[allow(unused_imports)]
pub use reactions::{
    ConfirmationGuard, GuardVariant, KeyboardShortcut, ReactionLint, ReactionLintSeverity,
    ShortcutModifier, ToastActionConfig, ToastReaction, canonical_key_name, default_toast_duration,
    is_destructive_event_name, parse_shortcut_key,
};
#[allow(unused_imports)]
pub use responsive::{
    Artboard, CustomPreset, DEFAULT_ARTBOARD_GAP, DEVICE_PRESETS, DeviceCategory, DevicePreset,
    ProjectBreakpoints, QUICK_SCREEN_PRESETS, ResponsiveOverride, ResponsiveSizeClass,
    StackDirection,
};
pub use widget::{
    AccessibilityConfig, AccessibleRole, AlertVariant, BuilderCalendarSystem, SkeletonShape,
    TableColumnDef, TooltipConfig, TooltipPlacement, ValidationRule, ValidationTrigger,
    ValidationType, Widget, WidgetFocusKind, WidgetTextContrastModel,
};

use responsive::{default_artboard_gap, is_default_artboard_gap};
use widget::is_default_validation_trigger;

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

fn is_zero_offset(v: &[f32; 2]) -> bool {
    v[0] == 0.0 && v[1] == 0.0
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

// =============================================================================
// Node Identity
// =============================================================================

/// Unique identifier for a widget node, generated as a UUID v4.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeId(pub String);

impl NodeId {
    /// Generates a new unique node ID.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }
}

// =============================================================================
// Color Values
// =============================================================================

/// A color value — either a hex string (`#RRGGBB` / `#RRGGBBAA`) or a
/// design token name (resolved in Phase 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorValue(pub String);

impl ColorValue {
    /// Creates a hex color value (e.g., `"#FF5500"`).
    pub fn hex(hex: &str) -> Self {
        Self(hex.to_string())
    }

    /// Creates a design token reference (e.g., `"primary"`).
    pub fn token(name: &str) -> Self {
        Self(name.to_string())
    }

    /// Creates a hex color value from a `Color` (`#RRGGBB` when opaque,
    /// `#RRGGBBAA` when translucent, in sRGB).
    pub fn from_color(color: lumina::Color) -> Self {
        let [r, g, b, a] = color.to_rgba8();
        if a == 255 {
            Self(format!("#{r:02X}{g:02X}{b:02X}"))
        } else {
            Self(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
        }
    }

    /// Returns `true` if this is a hex color (starts with `#`).
    pub fn is_hex(&self) -> bool {
        self.0.starts_with('#')
    }

    /// Returns `true` if this is a design-token reference (non-empty and not hex).
    pub fn is_token(&self) -> bool {
        !self.0.trim().is_empty() && !self.is_hex()
    }

    /// Resolves this color value against `tokens` — handling both `#RRGGBB` /
    /// `#RRGGBBAA` hex literals and named theme / `$palette` color tokens.
    pub fn resolve(&self, tokens: &crate::tokens::ResolvedTokens) -> Option<lumina::Color> {
        tokens.resolve_color(self)
    }

    /// Attempts to parse this value as an RGBA color.
    ///
    /// Returns `None` for token references (resolved at theme level)
    /// or malformed hex strings.
    pub fn to_color(&self) -> Option<lumina::Color> {
        // No `#`: a design token, resolved by the theme.
        let digits = self.0.strip_prefix('#')?;
        // `from_str_radix` alone would take a leading `+`.
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(lumina::Color::hex(value)),
            8 => {
                let alpha = (value & 0xFF) as f32 / 255.0;
                Some(lumina::Color::hex(value >> 8).with_alpha(alpha))
            }
            _ => None,
        }
    }
}

// =============================================================================
// Supporting Enums
// =============================================================================

/// Button visual variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Badge visual variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BadgeVariant {
    #[default]
    Default,
    Success,
    Warning,
    Error,
}

/// Toast / notification variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToastVariant {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl ToastVariant {
    pub const ALL: &'static [ToastVariant] = &[
        ToastVariant::Info,
        ToastVariant::Success,
        ToastVariant::Warning,
        ToastVariant::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ToastVariant::Info => "Info",
            ToastVariant::Success => "Success",
            ToastVariant::Warning => "Warning",
            ToastVariant::Error => "Error",
        }
    }

    pub fn to_ui(self) -> lumina_ui::widgets::ToastVariant {
        match self {
            ToastVariant::Info => lumina_ui::widgets::ToastVariant::Info,
            ToastVariant::Success => lumina_ui::widgets::ToastVariant::Success,
            ToastVariant::Warning => lumina_ui::widgets::ToastVariant::Warning,
            ToastVariant::Error => lumina_ui::widgets::ToastVariant::Error,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            ToastVariant::Info => "ToastVariant::Info",
            ToastVariant::Success => "ToastVariant::Success",
            ToastVariant::Warning => "ToastVariant::Warning",
            ToastVariant::Error => "ToastVariant::Error",
        }
    }
}

/// Interactive control size tier (`Small` / `Regular` / `Large`), mirroring
/// `lumina_ui::ControlSize`. Applies to both individual controls and container
/// subtrees (via `with_control_size`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlSize {
    Small,
    #[default]
    Regular,
    Large,
}

impl ControlSize {
    pub const ALL: &'static [ControlSize] =
        &[ControlSize::Small, ControlSize::Regular, ControlSize::Large];

    pub fn label(self) -> &'static str {
        match self {
            ControlSize::Small => "Small",
            ControlSize::Regular => "Regular",
            ControlSize::Large => "Large",
        }
    }

    pub fn to_ui(self) -> lumina_ui::ControlSize {
        match self {
            ControlSize::Small => lumina_ui::ControlSize::Small,
            ControlSize::Regular => lumina_ui::ControlSize::Regular,
            ControlSize::Large => lumina_ui::ControlSize::Large,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            ControlSize::Small => "ControlSize::Small",
            ControlSize::Regular => "ControlSize::Regular",
            ControlSize::Large => "ControlSize::Large",
        }
    }
}

/// Layout and text direction (`Ltr` / `Rtl` / `Auto`), mirroring
/// `lumina::Direction`. Omitted (`None`) on a node or project means "inherit
/// from parent" (defaulting to LTR at the root).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDirection {
    #[default]
    Ltr,
    Rtl,
    Auto,
}

impl LayoutDirection {
    pub const ALL: &'static [LayoutDirection] = &[
        LayoutDirection::Ltr,
        LayoutDirection::Rtl,
        LayoutDirection::Auto,
    ];

    pub fn label(self) -> &'static str {
        match self {
            LayoutDirection::Ltr => "LTR",
            LayoutDirection::Rtl => "RTL",
            LayoutDirection::Auto => "Auto",
        }
    }

    pub fn to_lumina(self) -> lumina::Direction {
        match self {
            LayoutDirection::Ltr => lumina::Direction::Ltr,
            LayoutDirection::Rtl => lumina::Direction::Rtl,
            LayoutDirection::Auto => lumina::Direction::Auto,
        }
    }

    pub fn resolve_with(self, inherited: lumina::ResolvedDirection) -> lumina::ResolvedDirection {
        match self {
            LayoutDirection::Ltr => lumina::ResolvedDirection::Ltr,
            LayoutDirection::Rtl => lumina::ResolvedDirection::Rtl,
            LayoutDirection::Auto => inherited,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            LayoutDirection::Ltr => "Direction::Ltr",
            LayoutDirection::Rtl => "Direction::Rtl",
            LayoutDirection::Auto => "Direction::Auto",
        }
    }
}

/// Image object-fit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageFit {
    #[default]
    Contain,
    Cover,
    Fill,
    ScaleDown,
}

/// Repeat behavior override for animated images (GIF, APNG, animated WebP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageLoopMode {
    /// Loop indefinitely from first frame to last.
    Loop,
    /// Play forward, then backward, repeating indefinitely.
    PingPong,
    /// Play once from first frame to last, then reset to frame 0 and stop.
    Once,
    /// Play once from first frame to last, then hold the final frame.
    OnceAndHold,
    /// Play a fixed number of full loops, then hold the final frame (`0` loops forever).
    Repeat(u32),
}

/// Font weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FontWeight {
    #[default]
    Normal,
    Bold,
}

/// A role in the app theme's type ramp; the text takes that tier's size,
/// weight, leading, and tracking. Mirrors `lumina_ui::theme::TextTier` so
/// a design file names the role rather than a size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TextTier {
    Display,
    Title,
    Subtitle,
    Heading,
    Subheading,
    Body,
    Control,
    Callout,
    Caption,
    Footnote,
}

impl TextTier {
    /// Every tier, largest first — the order the inspector lists them.
    pub const ALL: &'static [TextTier] = &[
        TextTier::Display,
        TextTier::Title,
        TextTier::Subtitle,
        TextTier::Heading,
        TextTier::Subheading,
        TextTier::Body,
        TextTier::Control,
        TextTier::Callout,
        TextTier::Caption,
        TextTier::Footnote,
    ];

    /// The tier's display name.
    pub fn label(self) -> &'static str {
        match self {
            TextTier::Display => "Display",
            TextTier::Title => "Title",
            TextTier::Subtitle => "Subtitle",
            TextTier::Heading => "Heading",
            TextTier::Subheading => "Subheading",
            TextTier::Body => "Body",
            TextTier::Control => "Control",
            TextTier::Callout => "Callout",
            TextTier::Caption => "Caption",
            TextTier::Footnote => "Footnote",
        }
    }
}

impl From<TextTier> for lumina_ui::theme::TextTier {
    fn from(tier: TextTier) -> Self {
        match tier {
            TextTier::Display => Self::Display,
            TextTier::Title => Self::Title,
            TextTier::Subtitle => Self::Subtitle,
            TextTier::Heading => Self::Heading,
            TextTier::Subheading => Self::Subheading,
            TextTier::Body => Self::Body,
            TextTier::Control => Self::Control,
            TextTier::Callout => Self::Callout,
            TextTier::Caption => Self::Caption,
            TextTier::Footnote => Self::Footnote,
        }
    }
}

// AlignItems and JustifyContent are re-exported from lumina (with serde
// derives behind the "serde" feature gate).
pub use lumina::{AlignItems, FlexWrap, JustifyContent};

// =============================================================================
// Dimension & Edges
// =============================================================================

// Dimension is re-exported from lumina (with serde derives behind the
// "serde" feature gate).
pub use lumina::Dimension;

/// Edge insets (padding or margin). Either uniform or per-side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Edges {
    /// Same value on all four sides.
    Uniform(f32),
    /// Individual values for each side.
    Individual {
        top: f32,
        right: f32,
        bottom: f32,
        left: f32,
    },
}

impl Edges {
    /// Returns `[top, right, bottom, left]`.
    pub fn to_array(&self) -> [f32; 4] {
        match self {
            Edges::Uniform(v) => [*v, *v, *v, *v],
            Edges::Individual {
                top,
                right,
                bottom,
                left,
            } => [*top, *right, *bottom, *left],
        }
    }

    /// Returns the widest edge value (useful when collapsing per-edge borders to uniform).
    pub fn prominent_value(&self) -> f32 {
        match self {
            Edges::Uniform(v) => *v,
            Edges::Individual {
                top,
                right,
                bottom,
                left,
            } => [*top, *right, *bottom, *left]
                .into_iter()
                .fold(0.0_f32, f32::max),
        }
    }

    /// Returns the index (`0=top, 1=right, 2=bottom, 3=left`) of the widest edge.
    pub fn prominent_index(&self) -> usize {
        let arr = self.to_array();
        let mut best_idx = 0;
        let mut best = arr[0];
        for (i, &v) in arr.iter().enumerate().skip(1) {
            if v > best {
                best = v;
                best_idx = i;
            }
        }
        best_idx
    }
}

/// Border color override — either uniform across all four edges or per-side.
///
/// Serializes identically to [`ColorValue`] when uniform (`"#RRGGBB"`), so
/// existing project files deserialize without migration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BorderColors {
    /// Same color on all four edges.
    Uniform(ColorValue),
    /// Individual colors per edge (`None` falls back to the default border color).
    Individual {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        right: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<ColorValue>,
    },
}

impl From<ColorValue> for BorderColors {
    fn from(value: ColorValue) -> Self {
        Self::Uniform(value)
    }
}

impl BorderColors {
    /// Returns `[top, right, bottom, left]`.
    pub fn to_array(&self) -> [Option<&ColorValue>; 4] {
        match self {
            Self::Uniform(c) => [Some(c), Some(c), Some(c), Some(c)],
            Self::Individual {
                top,
                right,
                bottom,
                left,
            } => [top.as_ref(), right.as_ref(), bottom.as_ref(), left.as_ref()],
        }
    }

    /// Returns the color for a single edge (`0=top, 1=right, 2=bottom, 3=left`).
    pub fn edge(&self, idx: usize) -> Option<&ColorValue> {
        self.to_array().get(idx).copied().flatten()
    }

    /// Returns the first set color in clockwise order.
    pub fn first_color(&self) -> Option<&ColorValue> {
        self.to_array().into_iter().flatten().next()
    }

    /// Returns a copy with `idx` (`0=top, 1=right, 2=bottom, 3=left`) updated,
    /// switching to `Individual` form.
    pub fn with_edge(
        existing: Option<&Self>,
        idx: usize,
        color: Option<ColorValue>,
    ) -> Option<Self> {
        let mut slots: [Option<ColorValue>; 4] = match existing {
            Some(Self::Uniform(c)) => [
                Some(c.clone()),
                Some(c.clone()),
                Some(c.clone()),
                Some(c.clone()),
            ],
            Some(Self::Individual {
                top,
                right,
                bottom,
                left,
            }) => [top.clone(), right.clone(), bottom.clone(), left.clone()],
            None => [None, None, None, None],
        };
        if let Some(slot) = slots.get_mut(idx) {
            *slot = color;
        }
        if slots.iter().all(Option::is_none) {
            return None;
        }
        let [top, right, bottom, left] = slots;
        Some(Self::Individual {
            top,
            right,
            bottom,
            left,
        })
    }
}

// =============================================================================
// Texture Mask (NodeStyle)
// =============================================================================

/// How a [`TextureMaskStyle`] image fits within the masked element's layout box,
/// mirroring `lumina::MaskFit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureMaskFit {
    /// Stretch the mask texture to fill the element's bounds exactly.
    #[default]
    Fill,
    /// Scale uniformly to cover the element, cropping excess while preserving
    /// aspect ratio.
    Cover,
    /// Scale uniformly to fit inside the element, preserving aspect ratio.
    Contain,
    /// Place the mask at natural 1:1 size from top-left plus `offset`.
    None,
}

impl TextureMaskFit {
    /// All fit modes in inspector display order.
    pub const ALL: &'static [TextureMaskFit] = &[
        TextureMaskFit::Fill,
        TextureMaskFit::Cover,
        TextureMaskFit::Contain,
        TextureMaskFit::None,
    ];

    /// Human-readable label shown in the Inspector.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "Fill",
            Self::Cover => "Cover",
            Self::Contain => "Contain",
            Self::None => "None (1:1)",
        }
    }

    /// Returns `true` when `self` is the default fit mode (`Fill`).
    pub fn is_default(&self) -> bool {
        matches!(self, Self::Fill)
    }

    /// Converts to `lumina::MaskFit`.
    pub fn to_lumina(self) -> lumina::MaskFit {
        match self {
            Self::Fill => lumina::MaskFit::Fill,
            Self::Cover => lumina::MaskFit::Cover,
            Self::Contain => lumina::MaskFit::Contain,
            Self::None => lumina::MaskFit::None,
        }
    }

    /// Rust expression emitted by codegen.
    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::Fill => "MaskFit::Fill",
            Self::Cover => "MaskFit::Cover",
            Self::Contain => "MaskFit::Contain",
            Self::None => "MaskFit::None",
        }
    }
}

/// Which channel(s) of a [`TextureMaskStyle`] image determine element visibility,
/// mirroring `lumina::MaskMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureMaskMode {
    /// Use the mask texture's alpha channel (`sample.a`).
    #[default]
    Alpha,
    /// Use CSS Masking Level 1 Rec. 709 luminance weighted by alpha.
    Luminance,
}

impl TextureMaskMode {
    /// All mask modes in inspector display order.
    pub const ALL: &'static [TextureMaskMode] =
        &[TextureMaskMode::Alpha, TextureMaskMode::Luminance];

    /// Human-readable label shown in the Inspector.
    pub fn label(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Luminance => "Luminance",
        }
    }

    /// Returns `true` when `self` is the default mode (`Alpha`).
    pub fn is_default(&self) -> bool {
        matches!(self, Self::Alpha)
    }

    /// Converts to `lumina::MaskMode`.
    pub fn to_lumina(self) -> lumina::MaskMode {
        match self {
            Self::Alpha => lumina::MaskMode::Alpha,
            Self::Luminance => lumina::MaskMode::Luminance,
        }
    }

    /// Rust expression emitted by codegen.
    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::Alpha => "MaskMode::Alpha",
            Self::Luminance => "MaskMode::Luminance",
        }
    }
}

/// Raster texture mask applied to a node and its entire descendant subtree.
///
/// Mirrors [`lumina::TextureMaskConfig`]: where the evaluated mask is `1.0`
/// content is visible; where it is `0.0` content is hidden.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TextureMaskStyle {
    /// Relative or absolute path to a raster image asset (PNG, WebP, GIF, JPEG, etc.).
    pub source: String,
    /// How the mask texture maps onto the element's bounds (default: `Fill`).
    #[serde(default, skip_serializing_if = "TextureMaskFit::is_default")]
    pub fit: TextureMaskFit,
    /// Channel evaluation mode: `Alpha` (default) or `Luminance`.
    #[serde(default, skip_serializing_if = "TextureMaskMode::is_default")]
    pub mode: TextureMaskMode,
    /// Offset from the element's top-left corner in logical pixels.
    #[serde(default, skip_serializing_if = "is_zero_offset")]
    pub offset: [f32; 2],
    /// Invert the evaluated mask (`1.0 - mask`), punching a cutout where the mask is opaque.
    #[serde(default, skip_serializing_if = "is_false")]
    pub invert: bool,
    /// Gaussian blur radius in logical pixels (`0.0` = sharp, max `64.0`).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub blur_radius: f32,
}

impl TextureMaskStyle {
    /// Creates a new texture mask referencing `source` with default settings.
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            ..Self::default()
        }
    }

    /// Returns `true` when all mask options are at their default values
    /// (`Fill`, `Alpha`, `[0.0, 0.0]`, not inverted, zero blur).
    pub fn is_default_config(&self) -> bool {
        self.fit.is_default()
            && self.mode.is_default()
            && self.offset[0].abs() < 1e-4
            && self.offset[1].abs() < 1e-4
            && !self.invert
            && self.blur_radius.abs() < 1e-4
    }

    /// Builds the corresponding [`lumina::TextureMaskConfig`] (with placeholder
    /// `TextureId::NONE`, populated by [`lumina::View::texture_mask_image_config`]).
    pub fn to_lumina_config(&self) -> lumina::TextureMaskConfig {
        let mut cfg = lumina::TextureMaskConfig::default()
            .fit(self.fit.to_lumina())
            .mode(self.mode.to_lumina())
            .offset(self.offset[0], self.offset[1])
            .inverted(self.invert);
        if self.blur_radius > 0.0 {
            cfg = cfg.blur(self.blur_radius);
        }
        cfg
    }
}

// =============================================================================
// 3D & Perspective (NodeStyle)
// =============================================================================

/// Controls whether a container's children share its 3D rendering space or
/// flatten onto its 2D plane, mirroring `lumina::TransformStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformStyleKind {
    /// Flatten children onto this view's 2D plane (default).
    #[default]
    Flat,
    /// Keep children in shared 3D depth space so nested transforms compose
    /// and depth-sort back-to-front.
    Preserve3d,
}

impl TransformStyleKind {
    /// Returns `true` when `self` is the default transform style (`Flat`).
    pub fn is_default(&self) -> bool {
        matches!(self, Self::Flat)
    }

    /// Converts to `lumina::TransformStyle`.
    pub fn to_lumina(self) -> lumina::TransformStyle {
        match self {
            Self::Flat => lumina::TransformStyle::Flat,
            Self::Preserve3d => lumina::TransformStyle::Preserve3d,
        }
    }
}

/// Controls whether a layer's back face stays visible when rotated more than
/// 90 degrees away from the viewer, mirroring `lumina::BackfaceVisibility`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackfaceVisibilityKind {
    /// Keep the back face visible when turned away (default).
    #[default]
    Visible,
    /// Hide the layer when rotated more than 90 degrees away from the viewer.
    Hidden,
}

impl BackfaceVisibilityKind {
    /// Returns `true` when `self` is the default visibility (`Visible`).
    pub fn is_default(&self) -> bool {
        matches!(self, Self::Visible)
    }

    /// Converts to `lumina::BackfaceVisibility`.
    pub fn to_lumina(self) -> lumina::BackfaceVisibility {
        match self {
            Self::Visible => lumina::BackfaceVisibility::Visible,
            Self::Hidden => lumina::BackfaceVisibility::Hidden,
        }
    }
}

// =============================================================================
// Node Style (common overrides)
// =============================================================================

/// Common visual and layout properties that any widget node can override.
///
/// All fields are optional — `None` means "use the widget's default" or
/// "use the theme's default". This keeps the serialized JSON minimal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeStyle {
    // ── Dimensions ──────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<Dimension>,

    // ── Spacing ─────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Edges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<Edges>,

    // ── Flex ────────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_grow: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_shrink: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_basis: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_wrap: Option<FlexWrap>,

    // ── Visual ──────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ColorValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<Edges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<BorderColors>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// Composable optical material reference (named project material, built-in
    /// engine preset, or one-off inline definition).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<MaterialRef>,
    /// Elevation shadow token resolved via `theme.shadow_preset(level)` (§3.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<ShadowToken>,
    /// Raster texture mask applied to this node and its entire descendant subtree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_mask: Option<TextureMaskStyle>,
    /// Named design-token bindings for padding, margin, gap, corner radius,
    /// and opacity (§3.1). Resolved through the active theme and [`ProjectTokens`].
    #[serde(default, skip_serializing_if = "TokenBindings::is_empty")]
    pub tokens: TokenBindings,

    // ── Text ────────────────────────────────────────────────────────────
    /// Ramp tier the text is set in. `font_size` overrides the tier's size
    /// and keeps its leading ratio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_tier: Option<TextTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<ColorValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<FontWeight>,
    /// Optional letter spacing (tracking) override in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    /// Use the theme's `monospace_font_family` (`Label`, `RichLabel`, `TextInput`, `TextArea`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monospace: Option<bool>,
    /// Enable tabular numerals (`tnum`) on display text (`Label`, `RichLabel`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tabular_nums: Option<bool>,
    /// OpenType variable font axis settings (4-byte ASCII tag → design-space value)
    /// applied to `Label`, `RichLabel`, `TextInput`, and `TextArea`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_variations: Option<std::collections::BTreeMap<String, f32>>,

    // ── Container alignment ─────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_items: Option<AlignItems>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify_content: Option<JustifyContent>,

    // ── Interaction ─────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
    /// Control size tier override (`Small` / `Regular` / `Large`). On a
    /// container, cascades to descendant controls via `with_control_size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_size: Option<ControlSize>,
    /// Layout and text direction override (`Ltr` / `Rtl` / `Auto`).
    /// `None` inherits from the nearest ancestor (or project default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<LayoutDirection>,

    // ── 3D & Perspective ────────────────────────────────────────────────
    /// Perspective camera distance in logical pixels (`>= 1.0`) for descendants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective: Option<f32>,
    /// Normalized vanishing point `[x, y]` in `0.0..=1.0` (default `[0.5, 0.5]`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective_origin: Option<[f32; 2]>,
    /// Whether child layers share this container's 3D depth space or flatten to 2D.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transform_style: Option<TransformStyleKind>,
    /// 3D pitch rotation around the X axis in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_x_deg: Option<f32>,
    /// 3D yaw rotation around the Y axis in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_y_deg: Option<f32>,
    /// 3D roll rotation around the Z axis in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation_z_deg: Option<f32>,
    /// Z-axis depth translation in logical pixels (positive moves toward viewer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_z: Option<f32>,
    /// Whether the back face is hidden when rotated away from the viewer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backface_visibility: Option<BackfaceVisibilityKind>,
}

impl NodeStyle {
    /// Returns `true` if all fields are `None` (no overrides).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Returns a copy of `self` with every `Some(...)` field from `override_style`
    /// layered on top.
    pub fn merged_with(&self, override_style: &NodeStyle) -> NodeStyle {
        NodeStyle {
            width: override_style.width.or(self.width),
            height: override_style.height.or(self.height),
            min_width: override_style.min_width.or(self.min_width),
            min_height: override_style.min_height.or(self.min_height),
            max_width: override_style.max_width.or(self.max_width),
            max_height: override_style.max_height.or(self.max_height),
            padding: override_style
                .padding
                .clone()
                .or_else(|| self.padding.clone()),
            margin: override_style
                .margin
                .clone()
                .or_else(|| self.margin.clone()),
            flex_grow: override_style.flex_grow.or(self.flex_grow),
            flex_shrink: override_style.flex_shrink.or(self.flex_shrink),
            flex_basis: override_style.flex_basis.or(self.flex_basis),
            flex_wrap: override_style.flex_wrap.or(self.flex_wrap),
            background: override_style
                .background
                .clone()
                .or_else(|| self.background.clone()),
            corner_radius: override_style.corner_radius.or(self.corner_radius),
            border_width: override_style
                .border_width
                .clone()
                .or_else(|| self.border_width.clone()),
            border_color: override_style
                .border_color
                .clone()
                .or_else(|| self.border_color.clone()),
            opacity: override_style.opacity.or(self.opacity),
            material: override_style
                .material
                .clone()
                .or_else(|| self.material.clone()),
            shadow: override_style.shadow.or(self.shadow),
            texture_mask: override_style
                .texture_mask
                .clone()
                .or_else(|| self.texture_mask.clone()),
            tokens: self.tokens.merged_with(&override_style.tokens),
            text_tier: override_style.text_tier.or(self.text_tier),
            font_size: override_style.font_size.or(self.font_size),
            text_color: override_style
                .text_color
                .clone()
                .or_else(|| self.text_color.clone()),
            font_weight: override_style.font_weight.or(self.font_weight),
            letter_spacing: override_style.letter_spacing.or(self.letter_spacing),
            monospace: override_style.monospace.or(self.monospace),
            tabular_nums: override_style.tabular_nums.or(self.tabular_nums),
            font_variations: match (&self.font_variations, &override_style.font_variations) {
                (None, None) => None,
                (Some(base), None) => Some(base.clone()),
                (None, Some(ov)) => Some(ov.clone()),
                (Some(base), Some(ov)) => {
                    let mut merged = base.clone();
                    for (k, &v) in ov {
                        merged.insert(k.clone(), v);
                    }
                    Some(merged)
                }
            },
            align_items: override_style.align_items.or(self.align_items),
            justify_content: override_style.justify_content.or(self.justify_content),
            disabled: override_style.disabled.or(self.disabled),
            control_size: override_style.control_size.or(self.control_size),
            direction: override_style.direction.or(self.direction),
            perspective: override_style.perspective.or(self.perspective),
            perspective_origin: override_style
                .perspective_origin
                .or(self.perspective_origin),
            transform_style: override_style.transform_style.or(self.transform_style),
            rotation_x_deg: override_style.rotation_x_deg.or(self.rotation_x_deg),
            rotation_y_deg: override_style.rotation_y_deg.or(self.rotation_y_deg),
            rotation_z_deg: override_style.rotation_z_deg.or(self.rotation_z_deg),
            translate_z: override_style.translate_z.or(self.translate_z),
            backface_visibility: override_style
                .backface_visibility
                .or(self.backface_visibility),
        }
    }

    /// Builds a [`lumina::FontVariations`] from valid 4-byte ASCII axis entries
    /// in `self.font_variations`, returning `None` when empty.
    pub fn resolved_font_variations(&self) -> Option<lumina::FontVariations> {
        let map = self.font_variations.as_ref()?;
        let mut vars = lumina::FontVariations::new();
        for (tag, &val) in map {
            if let Ok(bytes) = <[u8; 4]>::try_from(tag.as_bytes())
                && val.is_finite()
            {
                vars = vars.set(&bytes, val);
            }
        }
        (!vars.is_empty()).then_some(vars)
    }

    /// Returns `true` when any 3D Euler rotation angle is non-zero.
    pub fn has_3d_rotation(&self) -> bool {
        [
            self.rotation_x_deg,
            self.rotation_y_deg,
            self.rotation_z_deg,
        ]
        .into_iter()
        .flatten()
        .any(|deg| deg.abs() > 1e-4)
    }

    /// Returns `true` when this style applies a non-zero 3D rotation or Z depth offset.
    pub fn has_3d_transform(&self) -> bool {
        self.has_3d_rotation() || self.translate_z.is_some_and(|z| z.abs() > 1e-4)
    }

    /// Returns `true` when this style applies out-of-plane 3D rotation (X/Y) or
    /// Z depth offset that requires an ancestor perspective camera to foreshorten.
    pub fn has_foreshortened_3d(&self) -> bool {
        [self.rotation_x_deg, self.rotation_y_deg, self.translate_z]
            .into_iter()
            .flatten()
            .any(|v| v.abs() > 1e-4)
    }

    /// Returns `true` when any 3D or perspective field is explicitly set.
    pub fn has_any_3d(&self) -> bool {
        self.perspective.is_some()
            || self.perspective_origin.is_some()
            || self.transform_style.is_some()
            || self.rotation_x_deg.is_some()
            || self.rotation_y_deg.is_some()
            || self.rotation_z_deg.is_some()
            || self.translate_z.is_some()
            || self.backface_visibility.is_some()
    }

    /// Returns `true` when this node carries an active 3D tilt, depth, perspective,
    /// or `preserve-3d` setting worth indicating on the canvas selection badge.
    pub fn has_active_3d_badge(&self) -> bool {
        self.has_3d_transform()
            || self.perspective.is_some()
            || self.transform_style == Some(TransformStyleKind::Preserve3d)
            || self.backface_visibility == Some(BackfaceVisibilityKind::Hidden)
    }

    /// Clears all 3D and perspective overrides back to `None`.
    pub fn clear_3d(&mut self) {
        self.perspective = None;
        self.perspective_origin = None;
        self.transform_style = None;
        self.rotation_x_deg = None;
        self.rotation_y_deg = None;
        self.rotation_z_deg = None;
        self.translate_z = None;
        self.backface_visibility = None;
    }

    // Dimension setters — used by the inspector's dimension editor loop.
    pub fn set_width(&mut self, v: Option<Dimension>) {
        self.width = v;
    }
    pub fn set_height(&mut self, v: Option<Dimension>) {
        self.height = v;
    }
    pub fn set_min_width(&mut self, v: Option<Dimension>) {
        self.min_width = v;
    }
    pub fn set_min_height(&mut self, v: Option<Dimension>) {
        self.min_height = v;
    }
    pub fn set_max_width(&mut self, v: Option<Dimension>) {
        self.max_width = v;
    }
    pub fn set_max_height(&mut self, v: Option<Dimension>) {
        self.max_height = v;
    }
    pub fn set_flex_basis(&mut self, v: Option<Dimension>) {
        self.flex_basis = v;
    }
}
