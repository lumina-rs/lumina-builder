//! Responsive breakpoints, per-size-class overrides, device presets, and artboards.

use serde::{Deserialize, Serialize};

use super::{NodeStyle, is_false};

// =============================================================================
// Responsive Breakpoints, Overrides & Artboards (§1.10)
// =============================================================================

/// Horizontal viewport size class aligned with `lumina_ui::SizeClass` (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResponsiveSizeClass {
    /// Narrow viewport (phone portrait, narrow window). Below `compact` px.
    Compact,
    /// Medium viewport (tablet, half-screen, standard desktop). `compact..expanded`.
    Regular,
    /// Wide viewport (full desktop). At or above `expanded` px.
    Expanded,
}

impl ResponsiveSizeClass {
    /// All three size classes in ascending width order.
    pub const ALL: [Self; 3] = [Self::Compact, Self::Regular, Self::Expanded];

    /// Human-readable label shown in the Inspector, Canvas, and Preview.
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Regular => "Regular",
            Self::Expanded => "Expanded",
        }
    }

    /// Short compact badge label for narrow pills and layers badges.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Regular => "Regular",
            Self::Expanded => "Expanded",
        }
    }

    /// Rust `lumina_ui::SizeClass` variant path emitted by codegen.
    pub fn rust_variant(self) -> &'static str {
        match self {
            Self::Compact => "SizeClass::Compact",
            Self::Regular => "SizeClass::Regular",
            Self::Expanded => "SizeClass::Expanded",
        }
    }

    /// Converts to `lumina_ui::SizeClass`.
    pub fn to_lumina_size_class(self) -> lumina_ui::SizeClass {
        match self {
            Self::Compact => lumina_ui::SizeClass::Compact,
            Self::Regular => lumina_ui::SizeClass::Regular,
            Self::Expanded => lumina_ui::SizeClass::Expanded,
        }
    }
}

/// Project-level responsive breakpoint thresholds in logical pixels (§1.10).
///
/// Mirrors `lumina_ui::Breakpoints` (`compact: 600.0`, `expanded: 1024.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProjectBreakpoints {
    /// Width strictly below which layout is [`ResponsiveSizeClass::Compact`].
    #[serde(default = "default_compact_breakpoint")]
    pub compact: f32,
    /// Width at or above which layout is [`ResponsiveSizeClass::Expanded`].
    #[serde(default = "default_expanded_breakpoint")]
    pub expanded: f32,
}

fn default_compact_breakpoint() -> f32 {
    ProjectBreakpoints::DEFAULT_COMPACT
}

fn default_expanded_breakpoint() -> f32 {
    ProjectBreakpoints::DEFAULT_EXPANDED
}

impl Default for ProjectBreakpoints {
    fn default() -> Self {
        Self {
            compact: Self::DEFAULT_COMPACT,
            expanded: Self::DEFAULT_EXPANDED,
        }
    }
}

impl ProjectBreakpoints {
    /// Default `Compact` upper threshold (matches `lumina_ui::Breakpoints::default()`).
    pub const DEFAULT_COMPACT: f32 = 600.0;
    /// Default `Expanded` lower threshold (matches `lumina_ui::Breakpoints::default()`).
    pub const DEFAULT_EXPANDED: f32 = 1024.0;

    /// Returns `true` when thresholds equal `lumina-ui`'s built-in defaults (600 / 1024).
    pub fn is_default(&self) -> bool {
        (self.compact - Self::DEFAULT_COMPACT).abs() <= f32::EPSILON
            && (self.expanded - Self::DEFAULT_EXPANDED).abs() <= f32::EPSILON
    }

    /// Classifies a logical viewport width into its [`ResponsiveSizeClass`].
    pub fn classify(&self, width: f32) -> ResponsiveSizeClass {
        if width < self.compact {
            ResponsiveSizeClass::Compact
        } else if width >= self.expanded {
            ResponsiveSizeClass::Expanded
        } else {
            ResponsiveSizeClass::Regular
        }
    }

    /// Human-readable pixel range label for `class` (e.g. `"< 600px"`).
    pub fn range_label(&self, class: ResponsiveSizeClass) -> String {
        let c = self.compact.round() as i32;
        let e = self.expanded.round() as i32;
        match class {
            ResponsiveSizeClass::Compact => format!("< {c}px"),
            ResponsiveSizeClass::Regular => format!("{c}\u{2013}{}px", e.saturating_sub(1)),
            ResponsiveSizeClass::Expanded => format!("\u{2265} {e}px"),
        }
    }
}

/// Stack / container orientation override for responsive layouts (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StackDirection {
    Vertical,
    Horizontal,
}

impl StackDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vertical => "Vertical",
            Self::Horizontal => "Horizontal",
        }
    }
}

/// Sparse per-size-class overrides applied on top of a [`WidgetNode`]'s base properties (§1.10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponsiveOverride {
    /// Override visibility at this size class (`Some(true)` hides, `Some(false)` forces visible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Override layout axis (`VStack` ↔ `HStack`, or `vertical` on `SplitView` / `Divider`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<StackDirection>,
    /// Override stack gap (`VStack` / `HStack`) in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    /// Override `SplitView` split ratio (0.0–1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_ratio: Option<f32>,
    /// Sparse `NodeStyle` fields overriding the base style at this size class.
    #[serde(default, skip_serializing_if = "NodeStyle::is_empty")]
    pub style: NodeStyle,
}

impl ResponsiveOverride {
    /// Returns `true` when no field in this override is set.
    pub fn is_empty(&self) -> bool {
        self.hidden.is_none()
            && self.direction.is_none()
            && self.gap.is_none()
            && self.split_ratio.is_none()
            && self.style.is_empty()
    }

    /// Returns `true` when any structural layout property (`direction`, `gap`, `split_ratio`) is overridden.
    pub fn has_layout_override(&self) -> bool {
        self.direction.is_some() || self.gap.is_some() || self.split_ratio.is_some()
    }
}

/// Category for built-in and custom device artboard presets (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceCategory {
    Phone,
    Tablet,
    Desktop,
    Custom,
}

impl DeviceCategory {
    pub const BUILTIN: [Self; 3] = [Self::Phone, Self::Tablet, Self::Desktop];

    pub fn label(self) -> &'static str {
        match self {
            Self::Phone => "Phone",
            Self::Tablet => "Tablet",
            Self::Desktop => "Desktop",
            Self::Custom => "Custom",
        }
    }
}

/// A built-in device viewport preset in logical points (§1.10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DevicePreset {
    pub name: &'static str,
    pub category: DeviceCategory,
    pub width: f32,
    pub height: f32,
}

/// The three quick-access artboard size presets shown directly in the Inspector.
pub const QUICK_SCREEN_PRESETS: &[DevicePreset] = &[
    DevicePreset {
        name: "Desktop",
        category: DeviceCategory::Desktop,
        width: 880.0,
        height: 620.0,
    },
    DevicePreset {
        name: "Wide",
        category: DeviceCategory::Desktop,
        width: 1280.0,
        height: 800.0,
    },
    DevicePreset {
        name: "Mobile",
        category: DeviceCategory::Phone,
        width: 390.0,
        height: 844.0,
    },
];

/// Full catalog of built-in device presets organized by category (§1.10).
pub const DEVICE_PRESETS: &[DevicePreset] = &[
    // Phone
    DevicePreset {
        name: "Mobile",
        category: DeviceCategory::Phone,
        width: 390.0,
        height: 844.0,
    },
    DevicePreset {
        name: "iPhone 16",
        category: DeviceCategory::Phone,
        width: 393.0,
        height: 852.0,
    },
    DevicePreset {
        name: "iPhone 16 Pro Max",
        category: DeviceCategory::Phone,
        width: 440.0,
        height: 956.0,
    },
    DevicePreset {
        name: "Pixel 9",
        category: DeviceCategory::Phone,
        width: 412.0,
        height: 924.0,
    },
    DevicePreset {
        name: "Galaxy S25",
        category: DeviceCategory::Phone,
        width: 360.0,
        height: 780.0,
    },
    // Tablet
    DevicePreset {
        name: "Pixel Tablet",
        category: DeviceCategory::Tablet,
        width: 800.0,
        height: 1280.0,
    },
    DevicePreset {
        name: "iPad",
        category: DeviceCategory::Tablet,
        width: 820.0,
        height: 1180.0,
    },
    DevicePreset {
        name: "iPad Pro 13\"",
        category: DeviceCategory::Tablet,
        width: 1032.0,
        height: 1376.0,
    },
    // Desktop
    DevicePreset {
        name: "Desktop",
        category: DeviceCategory::Desktop,
        width: 880.0,
        height: 620.0,
    },
    DevicePreset {
        name: "Wide",
        category: DeviceCategory::Desktop,
        width: 1280.0,
        height: 800.0,
    },
    DevicePreset {
        name: "1366\u{00D7}768",
        category: DeviceCategory::Desktop,
        width: 1366.0,
        height: 768.0,
    },
    DevicePreset {
        name: "MacBook Air 13\"",
        category: DeviceCategory::Desktop,
        width: 1470.0,
        height: 956.0,
    },
    DevicePreset {
        name: "1920\u{00D7}1080",
        category: DeviceCategory::Desktop,
        width: 1920.0,
        height: 1080.0,
    },
    DevicePreset {
        name: "2560\u{00D7}1440",
        category: DeviceCategory::Desktop,
        width: 2560.0,
        height: 1440.0,
    },
];

/// User-defined custom device preset persisted per project (§1.10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomPreset {
    pub name: String,
    pub width: f32,
    pub height: f32,
}

/// A named viewport artboard rendered on the Design canvas (§1.10).
///
/// Multiple artboards render the same active screen simultaneously at different
/// dimensions, each resolving its own [`ResponsiveSizeClass`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artboard {
    /// Stable unique identifier for this artboard.
    pub id: String,
    /// Display name shown above the artboard frame (e.g. `"iPhone 16"`, `"Desktop"`).
    pub name: String,
    /// Viewport width in logical points.
    pub width: f32,
    /// Viewport height in logical points.
    pub height: f32,
    /// Optional subtle device bezel chrome around the artboard frame.
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_bezel: bool,
    /// Optional manually dragged `[x, y]` world position on the canvas.
    /// `None` uses horizontal row auto-arrangement with `Project::artboard_gap`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
}

impl Artboard {
    /// Creates a new artboard with a fresh unique ID.
    pub fn new(name: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            width,
            height,
            show_bezel: false,
            position: None,
        }
    }

    /// Creates an artboard from a built-in [`DevicePreset`].
    pub fn from_preset(preset: &DevicePreset) -> Self {
        let mut ab = Self::new(preset.name, preset.width, preset.height);
        ab.show_bezel = preset.category == DeviceCategory::Phone;
        ab
    }

    /// Swaps width and height (portrait ↔ landscape).
    pub fn flip_orientation(&mut self) {
        std::mem::swap(&mut self.width, &mut self.height);
    }

    /// Returns `true` when width exceeds height.
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
}

/// Default horizontal gap between side-by-side artboards on the canvas (logical px).
pub const DEFAULT_ARTBOARD_GAP: f32 = 64.0;

pub(super) fn default_artboard_gap() -> f32 {
    DEFAULT_ARTBOARD_GAP
}

pub(super) fn is_default_artboard_gap(v: &f32) -> bool {
    (*v - DEFAULT_ARTBOARD_GAP).abs() <= f32::EPSILON
}
