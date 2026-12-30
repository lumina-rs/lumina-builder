//! Widget enum variants, table columns, tooltips, form validation, and accessibility metadata.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    BadgeVariant, ButtonVariant, ColorValue, ComponentId, ComponentPropValue, ImageFit,
    ImageLoopMode, TextTier, is_false,
};

/// Calendar system selectable on [`Widget::DatePicker`] and [`Widget::Calendar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuilderCalendarSystem {
    /// Proleptic Gregorian calendar (`gregory`).
    Gregorian,
    /// ISO 8601 calendar (`iso8601`).
    Iso,
    /// Japanese imperial era calendar (`japanese`).
    Japanese,
    /// Thai Buddhist era calendar (`buddhist`).
    Buddhist,
    /// Traditional Hebrew calendar (`hebrew`, 12 or 13 months).
    Hebrew,
    /// Saudi Umm al-Qura Hijri calendar (`islamic-umalqura`).
    HijriUmmAlQura,
    /// Tabular arithmetic Hijri calendar (`islamic-tbla`).
    HijriTabular,
    /// Persian / Solar Hijri calendar (`persian`).
    Persian,
    /// Traditional Chinese lunisolar calendar (`chinese`).
    Chinese,
    /// Traditional Korean Dangi lunisolar calendar (`dangi`).
    Dangi,
    /// Coptic calendar (`coptic`, 13 months).
    Coptic,
    /// Ethiopian calendar (`ethiopic`, 13 months).
    Ethiopian,
    /// Indian National civil calendar (`indian`).
    Indian,
    /// Republic of China / Minguo calendar (`roc`).
    Roc,
    /// Julian calendar (`julian`).
    Julian,
}

impl BuilderCalendarSystem {
    /// All calendar systems in inspector dropdown order.
    pub const ALL: &'static [Self] = &[
        Self::Gregorian,
        Self::Iso,
        Self::Japanese,
        Self::Buddhist,
        Self::Hebrew,
        Self::HijriUmmAlQura,
        Self::HijriTabular,
        Self::Persian,
        Self::Chinese,
        Self::Dangi,
        Self::Coptic,
        Self::Ethiopian,
        Self::Indian,
        Self::Roc,
        Self::Julian,
    ];

    /// Human-readable label shown in the Inspector dropdown.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Gregorian => "Gregorian",
            Self::Iso => "ISO 8601",
            Self::Japanese => "Japanese (Reiwa)",
            Self::Buddhist => "Thai Buddhist (BE)",
            Self::Hebrew => "Hebrew (12/13 mo)",
            Self::HijriUmmAlQura => "Hijri (Umm al-Qura)",
            Self::HijriTabular => "Hijri (Tabular)",
            Self::Persian => "Persian (Solar Hijri)",
            Self::Chinese => "Chinese",
            Self::Dangi => "Korean (Dangi)",
            Self::Coptic => "Coptic (13 mo)",
            Self::Ethiopian => "Ethiopian (13 mo)",
            Self::Indian => "Indian National",
            Self::Roc => "ROC (Minguo)",
            Self::Julian => "Julian",
        }
    }

    /// Converts to `lumina_ui::i18n::CalendarSystem`.
    pub const fn to_ui(self) -> lumina_ui::i18n::CalendarSystem {
        use lumina_ui::i18n::CalendarSystem;
        match self {
            Self::Gregorian => CalendarSystem::Gregorian,
            Self::Iso => CalendarSystem::Iso,
            Self::Japanese => CalendarSystem::Japanese,
            Self::Buddhist => CalendarSystem::Buddhist,
            Self::Hebrew => CalendarSystem::Hebrew,
            Self::HijriUmmAlQura => CalendarSystem::HijriUmmAlQura,
            Self::HijriTabular => CalendarSystem::HijriTabular,
            Self::Persian => CalendarSystem::Persian,
            Self::Chinese => CalendarSystem::Chinese,
            Self::Dangi => CalendarSystem::Dangi,
            Self::Coptic => CalendarSystem::Coptic,
            Self::Ethiopian => CalendarSystem::Ethiopian,
            Self::Indian => CalendarSystem::Indian,
            Self::Roc => CalendarSystem::Roc,
            Self::Julian => CalendarSystem::Julian,
        }
    }

    /// Rust expression emitted in generated `ui.rs`.
    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::Gregorian => "lumina_ui::i18n::CalendarSystem::Gregorian",
            Self::Iso => "lumina_ui::i18n::CalendarSystem::Iso",
            Self::Japanese => "lumina_ui::i18n::CalendarSystem::Japanese",
            Self::Buddhist => "lumina_ui::i18n::CalendarSystem::Buddhist",
            Self::Hebrew => "lumina_ui::i18n::CalendarSystem::Hebrew",
            Self::HijriUmmAlQura => "lumina_ui::i18n::CalendarSystem::HijriUmmAlQura",
            Self::HijriTabular => "lumina_ui::i18n::CalendarSystem::HijriTabular",
            Self::Persian => "lumina_ui::i18n::CalendarSystem::Persian",
            Self::Chinese => "lumina_ui::i18n::CalendarSystem::Chinese",
            Self::Dangi => "lumina_ui::i18n::CalendarSystem::Dangi",
            Self::Coptic => "lumina_ui::i18n::CalendarSystem::Coptic",
            Self::Ethiopian => "lumina_ui::i18n::CalendarSystem::Ethiopian",
            Self::Indian => "lumina_ui::i18n::CalendarSystem::Indian",
            Self::Roc => "lumina_ui::i18n::CalendarSystem::Roc",
            Self::Julian => "lumina_ui::i18n::CalendarSystem::Julian",
        }
    }
}

/// Semantic severity variant for [`Widget::Alert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertVariant {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl AlertVariant {
    pub const ALL: &'static [Self] = &[Self::Info, Self::Success, Self::Warning, Self::Error];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Success => "Success",
            Self::Warning => "Warning",
            Self::Error => "Error",
        }
    }

    pub const fn to_ui(self) -> lumina_ui::widgets::AlertVariant {
        match self {
            Self::Info => lumina_ui::widgets::AlertVariant::Info,
            Self::Success => lumina_ui::widgets::AlertVariant::Success,
            Self::Warning => lumina_ui::widgets::AlertVariant::Warning,
            Self::Error => lumina_ui::widgets::AlertVariant::Error,
        }
    }

    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::Info => "AlertVariant::Info",
            Self::Success => "AlertVariant::Success",
            Self::Warning => "AlertVariant::Warning",
            Self::Error => "AlertVariant::Error",
        }
    }
}

/// Visual shape preset for [`Widget::Skeleton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkeletonShape {
    #[default]
    Lines,
    Block,
    Circle,
}

impl SkeletonShape {
    pub const ALL: &'static [Self] = &[Self::Lines, Self::Block, Self::Circle];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lines => "Text Lines",
            Self::Block => "Block",
            Self::Circle => "Circle",
        }
    }
}

// =============================================================================
// Widget Enum
// =============================================================================

/// Widget type with type-specific properties.
///
/// Each variant stores only the content/behavior properties unique to that
/// widget type. Visual/layout overrides go in [`NodeStyle`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Widget {
    // ── Layout (5) ──────────────────────────────────────────────────────
    /// Vertical stack layout.
    VStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
    },
    /// Horizontal stack layout.
    HStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
    },
    /// Z-axis stack (layers children on top of each other).
    ZStack,
    /// Flexible spacer that fills available space.
    Spacer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_size: Option<f32>,
    },
    /// Horizontal or vertical divider line.
    Divider {
        #[serde(default)]
        vertical: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thickness: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<ColorValue>,
    },
    /// Content slot inside a shared layout shell screen where the active routed
    /// screen mounts (§1.1).
    RouteOutlet,

    // ── Containers (3) ──────────────────────────────────────────────────
    /// Scrollable container.
    ScrollView,
    /// Resizable split pane.
    SplitView {
        /// Split ratio (0.0–1.0), default 0.5.
        #[serde(default = "default_split_ratio")]
        ratio: f32,
        /// If true, split vertically (top/bottom) instead of horizontally.
        #[serde(default)]
        vertical: bool,
    },
    /// Styled container panel.
    Panel {
        /// Glassmorphism blur amount (0.0 = none).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        glass: Option<f32>,
    },

    // ── Input (10) ──────────────────────────────────────────────────────
    /// Clickable button.
    Button {
        text: String,
        #[serde(default)]
        variant: ButtonVariant,
        /// Optional leading icon name from a registered icon set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
    },
    /// Checkbox with label.
    Checkbox {
        label: String,
        #[serde(default)]
        checked: bool,
    },
    /// On/off toggle switch.
    Toggle {
        label: String,
        #[serde(default)]
        on: bool,
    },
    /// Group of radio buttons.
    RadioGroup {
        options: Vec<String>,
        #[serde(default)]
        selected: usize,
    },
    /// Compact horizontal track of mutually exclusive options.
    SegmentedControl {
        options: Vec<String>,
        #[serde(default)]
        selected: usize,
        #[serde(default, skip_serializing_if = "is_false")]
        full_width: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Optional per-option icon names parallel to `options`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        option_icons: Vec<Option<String>>,
        /// Hides visible option labels when icons are set (keeps labels for a11y + tooltips).
        #[serde(default, skip_serializing_if = "is_false")]
        icon_only: bool,
    },
    /// Range slider.
    Slider {
        #[serde(default)]
        min: f32,
        #[serde(default = "default_slider_max")]
        max: f32,
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
    },
    /// Single-line text input.
    TextInput {
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        value: String,
        /// Enables native OS spell checking and right-click suggestions.
        #[serde(default, skip_serializing_if = "is_false")]
        spellcheck: bool,
        /// Masks entered characters as a password field.
        #[serde(default, skip_serializing_if = "is_false")]
        password: bool,
        /// Adds a show/hide eye toggle button when `password` is enabled.
        #[serde(default, skip_serializing_if = "is_false")]
        reveal_toggle: bool,
        /// Shows an inline clear button when non-empty.
        #[serde(default, skip_serializing_if = "is_false")]
        clearable: bool,
        /// Optional leading icon name from a registered icon set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leading_icon: Option<String>,
    },
    /// Multi-line text area.
    TextArea {
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<usize>,
        /// Enables native OS spell checking and right-click suggestions.
        #[serde(default, skip_serializing_if = "is_false")]
        spellcheck: bool,
    },
    /// Numeric input with stepper.
    NumberInput {
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        precision: Option<usize>,
    },
    /// Color selection widget.
    ColorPicker,
    /// Compact date picker combining direct text entry (or button trigger) with
    /// an anchored calendar popover.
    DatePicker {
        /// Optional initial ISO date (`YYYY-MM-DD`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default)]
        placeholder: String,
        #[serde(default = "default_true")]
        editable: bool,
        #[serde(default)]
        clearable: bool,
        #[serde(default = "default_true")]
        show_today: bool,
        #[serde(default)]
        monday_first: bool,
        /// Optional non-Gregorian or explicit calendar system (`i18n` feature).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calendar_system: Option<BuilderCalendarSystem>,
        /// Optional earliest selectable ISO date (`YYYY-MM-DD`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_date: Option<String>,
        /// Optional latest selectable ISO date (`YYYY-MM-DD`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_date: Option<String>,
    },
    /// Inline calendar grid supporting single-date and date-range selection.
    Calendar {
        /// Optional initial ISO date (`YYYY-MM-DD`), or range start in range mode.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        /// Enables start–end date-range selection mode.
        #[serde(default)]
        range_mode: bool,
        /// Optional initial range-end ISO date (`YYYY-MM-DD`) in range mode.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range_end: Option<String>,
        #[serde(default)]
        show_today: bool,
        #[serde(default)]
        show_clear: bool,
        #[serde(default)]
        monday_first: bool,
        /// Optional non-Gregorian or explicit calendar system (`i18n` feature).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        calendar_system: Option<BuilderCalendarSystem>,
        /// Optional earliest selectable ISO date (`YYYY-MM-DD`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_date: Option<String>,
        /// Optional latest selectable ISO date (`YYYY-MM-DD`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_date: Option<String>,
    },
    /// Dropdown selector.
    Select {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<usize>,
        #[serde(default)]
        placeholder: String,
    },
    /// Searchable dropdown combining live text filtering with an anchored
    /// option list, optional custom value entry, and optional multi-select
    /// token/chip mode.
    Combobox {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<usize>,
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        allow_custom: bool,
        #[serde(default)]
        clearable: bool,
        #[serde(default)]
        multiple: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selected_indices: Vec<usize>,
        #[serde(default)]
        chip_wrap: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_visible_chips: Option<usize>,
    },

    // ── Display (7) ─────────────────────────────────────────────────────
    /// Text label.
    Label { text: String },
    /// Image display.
    Image {
        /// Asset path relative to the project.
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit: Option<ImageFit>,
        #[serde(default)]
        alt: String,
        /// Optional tint color applied to the image.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<ColorValue>,
        /// Optional corner radius (px) for rounded image display.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radius: Option<f32>,
        /// Whether animated images (GIF, APNG, animated WebP) play or stay paused.
        #[serde(default = "default_true", skip_serializing_if = "super::is_true")]
        playing: bool,
        /// Optional repeat mode override for animated images; `None` honors the file's loop count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        loop_mode: Option<ImageLoopMode>,
    },
    /// Icon from an icon set.
    Icon {
        /// Icon name (e.g., `"chevron-down"`, `"save"`).
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<ColorValue>,
    },
    /// Tab bar.
    Tabs {
        labels: Vec<String>,
        #[serde(default)]
        active: usize,
    },
    /// Progress indicator.
    ProgressBar {
        /// Progress value (0.0–1.0).
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Animated indeterminate progress sweep when total duration is unknown.
        #[serde(default, skip_serializing_if = "is_false")]
        indeterminate: bool,
    },
    /// Status badge.
    Badge {
        text: String,
        #[serde(default)]
        variant: BadgeVariant,
    },
    /// Selectable chip/tag.
    Chip {
        text: String,
        #[serde(default)]
        selected: bool,
    },

    // ── Data (3) ────────────────────────────────────────────────────────
    /// Data table with typed columns.
    Table {
        /// Column definitions (header + width + sort/resize flags).
        columns: Vec<TableColumnDef>,
        /// Number of placeholder rows to show on canvas.
        #[serde(default = "default_table_rows")]
        row_count: usize,
        /// Alternates subtle row background tinting for wide data grids.
        #[serde(default, skip_serializing_if = "is_false")]
        striped: bool,
    },
    /// Hierarchical collapsible tree.
    TreeView {
        /// Placeholder item labels for canvas preview.
        items: Vec<String>,
        /// Optional per-item icon names parallel to `items`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        item_icons: Vec<Option<String>>,
    },
    /// Scrollable list with selection.
    ListView {
        /// Placeholder item labels for canvas preview.
        items: Vec<String>,
    },

    // ── Navigation (2) ─────────────────────────────────────────────────
    /// Navigation breadcrumb trail.
    Breadcrumb {
        /// Path segments.
        segments: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        separator: Option<String>,
    },
    /// Horizontal menu bar with dropdown menus.
    MenuBar {
        /// Top-level menu labels.
        labels: Vec<String>,
    },

    // ── Feedback (5) ────────────────────────────────────────────────────
    /// Animated loading spinner.
    Spinner {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Inline status alert banner.
    Alert {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        variant: AlertVariant,
    },
    /// Centered empty-state placeholder with optional icon and primary action.
    EmptyState {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_label: Option<String>,
    },
    /// Recoverable error-state placeholder with optional retry action.
    ErrorState {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_label: Option<String>,
    },
    /// Animated loading placeholder shape (text lines, block, or circle).
    Skeleton {
        #[serde(default = "default_skeleton_lines")]
        lines: usize,
        #[serde(default)]
        shape: SkeletonShape,
    },
    // ── Compound (3) ────────────────────────────────────────────────────
    /// Styled text with inline formatting spans.
    RichLabel {
        /// Plain text content (spans are a design-time concept; stored as plain text).
        text: String,
    },
    /// Icon-only button.
    IconButton {
        /// Icon name.
        icon: String,
        /// Accessible label (not displayed, used for tooltips and screen readers).
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
    },
    /// Popup menu with items.
    Menu {
        /// Menu item labels.
        items: Vec<String>,
        /// Optional per-item icon names parallel to `items`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        item_icons: Vec<Option<String>>,
    },

    // ── Chrome (2) ──────────────────────────────────────────────────────
    /// Top toolbar container.
    Toolbar,
    /// Bottom status bar container.
    StatusBar,

    // ── Custom & Reusable Components ───────────────────────────────────
    /// A user-defined custom widget type.
    Custom {
        /// The custom widget's type name.
        type_name: String,
        /// Arbitrary properties as key-value pairs.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        properties: BTreeMap<String, serde_json::Value>,
    },
    /// An instance of a project-level reusable [`ComponentDef`](super::ComponentDef).
    ComponentInstance {
        /// Stable UUID referencing [`ComponentDef::id`](super::ComponentDef::id).
        component_id: ComponentId,
        /// Per-instance prop overrides keyed by [`ComponentPropDef::name`](super::ComponentPropDef::name).
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        overrides: BTreeMap<String, ComponentPropValue>,
    },
    /// Content slot inside a [`ComponentDef`](super::ComponentDef) where an
    /// instance's child widgets mount (analogous to [`Widget::RouteOutlet`]).
    ComponentSlot,
}

/// A column definition for the Table widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableColumnDef {
    pub header: String,
    #[serde(default = "default_column_width")]
    pub width: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub sortable: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub resizable: bool,
}

impl TableColumnDef {
    pub fn new(header: &str, width: f32) -> Self {
        Self {
            header: header.to_string(),
            width,
            sortable: false,
            resizable: false,
        }
    }
}

fn default_skeleton_lines() -> usize {
    3
}

fn default_column_width() -> f32 {
    120.0
}

fn default_table_rows() -> usize {
    3
}

fn default_split_ratio() -> f32 {
    0.5
}

fn default_slider_max() -> f32 {
    100.0
}

fn default_true() -> bool {
    true
}

/// Natural keyboard focus interaction model of a [`Widget`] in `lumina-ui`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetFocusKind {
    /// Standard single Tab stop (`Button`, `TextInput`, `Checkbox`, `Toggle`, etc.).
    Control,
    /// Composite widget navigating internal items horizontally (`Tabs`, `MenuBar`, `Breadcrumb`).
    CompositeHorizontal,
    /// Composite widget navigating internal items vertically (`Table`, `TreeView`, `ListView`, `Menu`, `RadioGroup`).
    CompositeVertical,
}

/// How a widget's text foreground and backing surface are paired for contrast auditing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetTextContrastModel {
    Button(ButtonVariant),
    Badge(BadgeVariant),
    Chip { selected: bool },
    InputWell,
    SurfaceText,
    None,
}

impl Widget {
    /// Returns `true` if this widget type can contain children.
    pub fn is_container(&self) -> bool {
        match self {
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Toolbar
            | Widget::StatusBar => true,
            Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::ColorPicker
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Menu { .. }
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Returns true if this widget is a form input that supports validation
    /// rules (§1.21): `TextInput`, `TextArea`, `NumberInput`, `DatePicker`, or `Select`.
    pub fn supports_validation(&self) -> bool {
        match self {
            Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. } => true,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::ColorPicker
            | Widget::Calendar { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Menu { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Returns `true` if this widget can display an inline keyboard shortcut
    /// hint when bound to an event with a project shortcut (§1.19).
    pub fn supports_shortcut_hint(&self) -> bool {
        match self {
            Widget::Button { .. } | Widget::Menu { .. } => true,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::ColorPicker
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Returns `true` if this widget renders text that responds to Text style overrides.
    pub fn uses_text(&self) -> bool {
        match self {
            Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Label { .. }
            | Widget::Tabs { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Menu { .. }
            | Widget::Custom { .. } => true,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::ColorPicker
            | Widget::ProgressBar { .. }
            | Widget::Slider { .. }
            | Widget::Skeleton { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Returns `true` when this widget intrinsically stretches to `width: 100%`
    /// unless overridden by an explicit `NodeStyle::width`.
    pub fn fills_width_by_default(&self) -> bool {
        match self {
            Widget::Divider { vertical, .. } => !*vertical,
            Widget::ProgressBar { .. }
            | Widget::Slider { .. }
            | Widget::Table { .. }
            | Widget::ColorPicker
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::Toolbar
            | Widget::StatusBar => true,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::RouteOutlet
            | Widget::Panel { .. }
            | Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Menu { .. }
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Returns `true` for standalone interactive controls checked for minimum
    /// pointer/touch target sizing.
    pub fn is_interactive_control(&self) -> bool {
        match self {
            Widget::Button { .. }
            | Widget::IconButton { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::ColorPicker
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Chip { .. } => true,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::RichLabel { .. }
            | Widget::Menu { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Natural keyboard focus kind in `lumina-ui` before explicit accessibility opt-ins.
    pub fn natural_focus_kind(&self) -> Option<WidgetFocusKind> {
        match self {
            Widget::Button { .. }
            | Widget::IconButton { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::Chip { .. }
            | Widget::ColorPicker => Some(WidgetFocusKind::Control),

            Widget::Calendar { .. } => Some(WidgetFocusKind::CompositeHorizontal),

            Widget::Tabs { labels, .. } | Widget::MenuBar { labels } => {
                (!labels.is_empty()).then_some(WidgetFocusKind::CompositeHorizontal)
            }
            Widget::SegmentedControl { options, .. } => {
                (!options.is_empty()).then_some(WidgetFocusKind::CompositeHorizontal)
            }
            // The final breadcrumb segment is a static label; only preceding segments are links.
            Widget::Breadcrumb { segments, .. } => {
                (segments.len() > 1).then_some(WidgetFocusKind::CompositeHorizontal)
            }

            Widget::RadioGroup { options, .. } => {
                (!options.is_empty()).then_some(WidgetFocusKind::CompositeVertical)
            }
            Widget::Table { .. } => Some(WidgetFocusKind::CompositeVertical),
            Widget::TreeView { items, .. }
            | Widget::ListView { items }
            | Widget::Menu { items, .. } => {
                (!items.is_empty()).then_some(WidgetFocusKind::CompositeVertical)
            }

            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Label { .. }
            | Widget::RichLabel { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::Skeleton { .. }
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => None,
            Widget::EmptyState { action_label, .. } => action_label
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
                .then_some(WidgetFocusKind::Control),
            Widget::ErrorState { retry_label, .. } => retry_label
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
                .then_some(WidgetFocusKind::Control),
        }
    }

    /// Default spoken accessibility role name when no explicit `accessibility.role` is set.
    pub fn default_a11y_role(&self, text_tier: Option<TextTier>) -> &'static str {
        match self {
            Widget::Button { .. } | Widget::IconButton { .. } | Widget::Chip { .. } => "button",
            Widget::Checkbox { .. } => "checkbox",
            Widget::Toggle { .. } => "switch",
            Widget::RadioGroup { .. } | Widget::SegmentedControl { .. } => "radio group",
            Widget::Slider { .. } => "slider",
            Widget::TextInput { .. } => "text field",
            Widget::TextArea { .. } => "multiline text field",
            Widget::NumberInput { .. } => "spin button",
            Widget::Select { .. } | Widget::Combobox { .. } => "combo box",
            Widget::ColorPicker => "color well",
            Widget::DatePicker { .. } => "date picker",
            Widget::Calendar { .. } => "calendar",
            Widget::Label { .. } | Widget::RichLabel { .. } => match text_tier {
                Some(TextTier::Title) => "heading level 1",
                Some(TextTier::Heading) => "heading level 2",
                Some(TextTier::Subheading) => "heading level 3",
                _ => "static text",
            },
            Widget::Image { .. } | Widget::Icon { .. } => "image",
            Widget::Tabs { .. } => "tab list",
            Widget::ProgressBar { .. } => "progress bar",
            Widget::Badge { .. } | Widget::Spinner { .. } | Widget::StatusBar => "status",
            Widget::Alert { .. } => "alert",
            Widget::EmptyState { .. } | Widget::ErrorState { .. } => "region",
            Widget::Skeleton { .. } => "loading placeholder",
            Widget::Table { .. } => "table",
            Widget::TreeView { .. } => "tree",
            Widget::ListView { .. } => "list",
            Widget::Breadcrumb { .. } => "navigation",
            Widget::MenuBar { .. } => "menu bar",
            Widget::Menu { .. } => "menu",
            Widget::Toolbar => "toolbar",
            Widget::ScrollView => "scroll view",
            Widget::Panel { .. } => "group",
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::SplitView { .. } => "container",
            Widget::Divider { .. } => "separator",
            Widget::Spacer { .. } => "spacer",
            Widget::RouteOutlet => "route outlet",
            Widget::Custom { .. } => "custom widget",
            Widget::ComponentInstance { .. } => "component instance",
            Widget::ComponentSlot => "component slot",
        }
    }

    /// Returns `true` when this widget intrinsically requires an accessible name.
    pub fn requires_a11y_label(&self) -> bool {
        match self {
            Widget::Button { .. }
            | Widget::IconButton { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::Slider { .. }
            | Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::ColorPicker
            | Widget::DatePicker { .. }
            | Widget::Image { .. }
            | Widget::Chip { .. } => true,
            Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Calendar { .. }
            | Widget::Label { .. }
            | Widget::RichLabel { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Menu { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::ScrollView
            | Widget::Panel { .. }
            | Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::SplitView { .. }
            | Widget::Divider { .. }
            | Widget::Spacer { .. }
            | Widget::RouteOutlet
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => false,
        }
    }

    /// Estimated baseline control height (px) used by validation-error clipping checks.
    pub fn validation_control_height(&self) -> f32 {
        match self {
            Widget::TextArea { rows, .. } => (rows.unwrap_or(3) as f32) * 20.0 + 16.0,
            Widget::TextInput { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Button { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Slider { .. }
            | Widget::ColorPicker
            | Widget::Calendar { .. }
            | Widget::Label { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::Tabs { .. }
            | Widget::ProgressBar { .. }
            | Widget::Badge { .. }
            | Widget::Chip { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. }
            | Widget::Skeleton { .. }
            | Widget::RichLabel { .. }
            | Widget::IconButton { .. }
            | Widget::Menu { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => 34.0,
        }
    }

    /// Categorizes how this widget's text foreground and backing surface are
    /// resolved for contrast linting.
    pub fn text_contrast_model(&self) -> WidgetTextContrastModel {
        match self {
            Widget::Button { variant, .. } => WidgetTextContrastModel::Button(*variant),
            Widget::Badge { variant, .. } => WidgetTextContrastModel::Badge(*variant),
            Widget::Chip { selected, .. } => WidgetTextContrastModel::Chip {
                selected: *selected,
            },
            Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::DatePicker { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. } => WidgetTextContrastModel::InputWell,
            Widget::Label { .. }
            | Widget::Calendar { .. }
            | Widget::RichLabel { .. }
            | Widget::Checkbox { .. }
            | Widget::Toggle { .. }
            | Widget::RadioGroup { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Tabs { .. }
            | Widget::Breadcrumb { .. }
            | Widget::MenuBar { .. }
            | Widget::Menu { .. }
            | Widget::Table { .. }
            | Widget::TreeView { .. }
            | Widget::ListView { .. }
            | Widget::ProgressBar { .. }
            | Widget::Spinner { .. }
            | Widget::Alert { .. }
            | Widget::EmptyState { .. }
            | Widget::ErrorState { .. } => WidgetTextContrastModel::SurfaceText,
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Slider { .. }
            | Widget::ColorPicker
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::IconButton { .. }
            | Widget::Skeleton { .. }
            | Widget::Toolbar
            | Widget::StatusBar
            | Widget::Custom { .. }
            | Widget::ComponentInstance { .. }
            | Widget::ComponentSlot => WidgetTextContrastModel::None,
        }
    }

    /// Creates a default widget instance for the given type name.
    pub fn default_for_type(type_name: &str) -> Option<Widget> {
        Some(match type_name {
            "VStack" => Widget::VStack { gap: Some(8.0) },
            "HStack" => Widget::HStack { gap: Some(8.0) },
            "ZStack" => Widget::ZStack,
            "Spacer" => Widget::Spacer { min_size: None },
            "Divider" => Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            },
            "RouteOutlet" => Widget::RouteOutlet,
            "ComponentSlot" => Widget::ComponentSlot,
            "ScrollView" => Widget::ScrollView,
            "SplitView" => Widget::SplitView {
                ratio: 0.5,
                vertical: false,
            },
            "Panel" => Widget::Panel { glass: None },
            "Button" => Widget::Button {
                text: "Button".to_string(),
                variant: ButtonVariant::Primary,
                icon: None,
            },
            "Checkbox" => Widget::Checkbox {
                label: "Checkbox".to_string(),
                checked: false,
            },
            "Toggle" => Widget::Toggle {
                label: "Toggle".to_string(),
                on: false,
            },
            "RadioGroup" => Widget::RadioGroup {
                options: vec!["Option 1".into(), "Option 2".into()],
                selected: 0,
            },
            "SegmentedControl" => Widget::SegmentedControl {
                options: vec!["Option 1".into(), "Option 2".into(), "Option 3".into()],
                selected: 0,
                full_width: false,
                label: None,
                option_icons: Vec::new(),
                icon_only: false,
            },
            "Slider" => Widget::Slider {
                min: 0.0,
                max: 100.0,
                value: 50.0,
                step: None,
            },
            "TextInput" => Widget::TextInput {
                placeholder: "Enter text\u{2026}".to_string(),
                value: String::new(),
                spellcheck: false,
                password: false,
                reveal_toggle: false,
                clearable: false,
                leading_icon: None,
            },
            "TextArea" => Widget::TextArea {
                placeholder: "Enter text\u{2026}".to_string(),
                value: String::new(),
                rows: Some(3),
                spellcheck: false,
            },
            "NumberInput" => Widget::NumberInput {
                value: 0.0,
                min: None,
                max: None,
                step: None,
                precision: None,
            },
            "ColorPicker" => Widget::ColorPicker,
            "DatePicker" => Widget::DatePicker {
                value: None,
                placeholder: "YYYY-MM-DD".into(),
                editable: true,
                clearable: false,
                show_today: true,
                monday_first: false,
                calendar_system: None,
                min_date: None,
                max_date: None,
            },
            "Calendar" => Widget::Calendar {
                value: None,
                range_mode: false,
                range_end: None,
                show_today: true,
                show_clear: false,
                monday_first: false,
                calendar_system: None,
                min_date: None,
                max_date: None,
            },
            "Select" => Widget::Select {
                options: vec!["Option 1".into(), "Option 2".into()],
                selected: None,
                placeholder: "Select\u{2026}".into(),
            },
            "Combobox" => Widget::Combobox {
                options: vec!["Option 1".into(), "Option 2".into(), "Option 3".into()],
                selected: None,
                placeholder: "Search\u{2026}".into(),
                allow_custom: false,
                clearable: true,
                multiple: false,
                selected_indices: Vec::new(),
                chip_wrap: false,
                max_visible_chips: None,
            },
            "Label" => Widget::Label {
                text: "Label".to_string(),
            },
            "Image" => Widget::Image {
                source: String::new(),
                fit: None,
                alt: "Image".to_string(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            },
            "Icon" => Widget::Icon {
                name: "star".to_string(),
                size: None,
                color: None,
            },
            "Tabs" => Widget::Tabs {
                labels: vec!["Tab 1".into(), "Tab 2".into()],
                active: 0,
            },
            "ProgressBar" => Widget::ProgressBar {
                value: 0.5,
                label: None,
                indeterminate: false,
            },
            "Badge" => Widget::Badge {
                text: "Badge".to_string(),
                variant: BadgeVariant::Default,
            },
            "Chip" => Widget::Chip {
                text: "Chip".to_string(),
                selected: false,
            },
            "Table" => Widget::Table {
                columns: vec![
                    TableColumnDef::new("Name", 120.0),
                    TableColumnDef::new("Value", 120.0),
                ],
                row_count: 3,
                striped: false,
            },
            "TreeView" => Widget::TreeView {
                items: vec!["Root".into(), "  Child 1".into(), "  Child 2".into()],
                item_icons: Vec::new(),
            },
            "ListView" => Widget::ListView {
                items: vec!["Item 1".into(), "Item 2".into(), "Item 3".into()],
            },
            "Breadcrumb" => Widget::Breadcrumb {
                segments: vec!["Home".into(), "Section".into(), "Page".into()],
                separator: None,
            },
            "MenuBar" => Widget::MenuBar {
                labels: vec!["File".into(), "Edit".into(), "View".into()],
            },
            "Spinner" => Widget::Spinner {
                size: None,
                label: None,
            },
            "Alert" => Widget::Alert {
                message: "Your changes have been saved.".to_string(),
                title: None,
                variant: AlertVariant::Info,
            },
            "EmptyState" => Widget::EmptyState {
                title: "Nothing here yet".to_string(),
                description: Some("Create your first item to get started.".to_string()),
                icon: None,
                action_label: Some("New Item".to_string()),
            },
            "ErrorState" => Widget::ErrorState {
                title: "Something went wrong".to_string(),
                description: Some("Check your connection and try again.".to_string()),
                retry_label: Some("Try Again".to_string()),
            },
            "Skeleton" => Widget::Skeleton {
                lines: 3,
                shape: SkeletonShape::Lines,
            },
            "RichLabel" => Widget::RichLabel {
                text: "Rich text".to_string(),
            },
            "IconButton" => Widget::IconButton {
                icon: "plus".to_string(),
                label: "Add".to_string(),
                size: None,
            },
            "Menu" => Widget::Menu {
                items: vec!["Action 1".into(), "Action 2".into()],
                item_icons: Vec::new(),
            },
            "Toolbar" => Widget::Toolbar,
            "StatusBar" => Widget::StatusBar,
            "Custom" => Widget::Custom {
                type_name: "Custom".to_string(),
                properties: BTreeMap::new(),
            },
            _ => return None,
        })
    }

    /// Returns the human-readable type name for this widget.
    pub fn type_name(&self) -> &'static str {
        match self {
            Widget::VStack { .. } => "VStack",
            Widget::HStack { .. } => "HStack",
            Widget::ZStack => "ZStack",
            Widget::Spacer { .. } => "Spacer",
            Widget::Divider { .. } => "Divider",
            Widget::RouteOutlet => "RouteOutlet",
            Widget::ScrollView => "ScrollView",
            Widget::SplitView { .. } => "SplitView",
            Widget::Panel { .. } => "Panel",
            Widget::Button { .. } => "Button",
            Widget::Checkbox { .. } => "Checkbox",
            Widget::Toggle { .. } => "Toggle",
            Widget::RadioGroup { .. } => "RadioGroup",
            Widget::SegmentedControl { .. } => "SegmentedControl",
            Widget::Slider { .. } => "Slider",
            Widget::TextInput { .. } => "TextInput",
            Widget::TextArea { .. } => "TextArea",
            Widget::NumberInput { .. } => "NumberInput",
            Widget::ColorPicker => "ColorPicker",
            Widget::DatePicker { .. } => "DatePicker",
            Widget::Calendar { .. } => "Calendar",
            Widget::Select { .. } => "Select",
            Widget::Combobox { .. } => "Combobox",
            Widget::Label { .. } => "Label",
            Widget::Image { .. } => "Image",
            Widget::Icon { .. } => "Icon",
            Widget::Tabs { .. } => "Tabs",
            Widget::ProgressBar { .. } => "ProgressBar",
            Widget::Badge { .. } => "Badge",
            Widget::Chip { .. } => "Chip",
            Widget::Table { .. } => "Table",
            Widget::TreeView { .. } => "TreeView",
            Widget::ListView { .. } => "ListView",
            Widget::Breadcrumb { .. } => "Breadcrumb",
            Widget::MenuBar { .. } => "MenuBar",
            Widget::Spinner { .. } => "Spinner",
            Widget::Alert { .. } => "Alert",
            Widget::EmptyState { .. } => "EmptyState",
            Widget::ErrorState { .. } => "ErrorState",
            Widget::Skeleton { .. } => "Skeleton",
            Widget::RichLabel { .. } => "RichLabel",
            Widget::IconButton { .. } => "IconButton",
            Widget::Menu { .. } => "Menu",
            Widget::Toolbar => "Toolbar",
            Widget::StatusBar => "StatusBar",
            Widget::Custom { .. } => "Custom",
            Widget::ComponentInstance { .. } => "ComponentInstance",
            Widget::ComponentSlot => "ComponentSlot",
        }
    }

    /// Returns any user-visible text embedded in this widget's properties,
    /// joined with spaces. Used by project-wide search to match against
    /// the content a user would see on screen. Returns an empty string for
    /// container widgets and widgets without any text props.
    ///
    /// The output is stable enough for substring matching; it isn't
    /// intended to be rendered directly. Callers should lowercase it
    /// themselves if doing a case-insensitive compare.
    pub fn searchable_text(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        match self {
            Widget::Button { text, .. } => parts.push(text),
            Widget::Checkbox { label, .. } => parts.push(label),
            Widget::Toggle { label, .. } => parts.push(label),
            Widget::RadioGroup { options, .. } => {
                for o in options {
                    parts.push(o);
                }
            }
            Widget::SegmentedControl { options, label, .. } => {
                if let Some(lbl) = label {
                    parts.push(lbl);
                }
                for o in options {
                    parts.push(o);
                }
            }
            Widget::TextInput {
                placeholder, value, ..
            } => {
                parts.push(placeholder);
                parts.push(value);
            }
            Widget::TextArea {
                placeholder, value, ..
            } => {
                parts.push(placeholder);
                parts.push(value);
            }
            Widget::DatePicker {
                placeholder, value, ..
            } => {
                parts.push(placeholder);
                if let Some(v) = value {
                    parts.push(v);
                }
            }
            Widget::Calendar {
                value, range_end, ..
            } => {
                if let Some(v) = value {
                    parts.push(v);
                }
                if let Some(e) = range_end {
                    parts.push(e);
                }
            }
            Widget::Select {
                options,
                placeholder,
                ..
            }
            | Widget::Combobox {
                options,
                placeholder,
                ..
            } => {
                parts.push(placeholder);
                for o in options {
                    parts.push(o);
                }
            }
            Widget::Label { text } => parts.push(text),
            Widget::Image { alt, .. } => parts.push(alt),
            Widget::Icon { name, .. } => parts.push(name),
            Widget::Tabs { labels, .. } => {
                for l in labels {
                    parts.push(l);
                }
            }
            Widget::ProgressBar { label, .. } => {
                if let Some(l) = label {
                    parts.push(l);
                }
            }
            Widget::Badge { text, .. } => parts.push(text),
            Widget::Chip { text, .. } => parts.push(text),
            Widget::TreeView { items, .. } | Widget::ListView { items } => {
                for i in items {
                    parts.push(i);
                }
            }
            Widget::Breadcrumb { segments, .. } => {
                for s in segments {
                    parts.push(s);
                }
            }
            Widget::MenuBar { labels } => {
                for l in labels {
                    parts.push(l);
                }
            }
            Widget::Spinner { label, .. } => {
                if let Some(l) = label {
                    parts.push(l);
                }
            }
            Widget::Alert { title, message, .. } => {
                if let Some(t) = title {
                    parts.push(t);
                }
                parts.push(message);
            }
            Widget::EmptyState {
                title,
                description,
                action_label,
                ..
            } => {
                parts.push(title);
                if let Some(d) = description {
                    parts.push(d);
                }
                if let Some(a) = action_label {
                    parts.push(a);
                }
            }
            Widget::ErrorState {
                title,
                description,
                retry_label,
            } => {
                parts.push(title);
                if let Some(d) = description {
                    parts.push(d);
                }
                if let Some(r) = retry_label {
                    parts.push(r);
                }
            }
            Widget::RichLabel { text } => parts.push(text),
            Widget::IconButton { icon, label, .. } => {
                parts.push(icon);
                parts.push(label);
            }
            Widget::Menu { items, .. } => {
                for i in items {
                    parts.push(i);
                }
            }
            Widget::Custom { type_name, .. } => parts.push(type_name),
            Widget::ComponentInstance { overrides, .. } => {
                for val in overrides.values() {
                    if let Some(s) = val.as_str() {
                        parts.push(s);
                    }
                }
            }
            // Structural widgets with no user-facing text.
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::RouteOutlet
            | Widget::ComponentSlot
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Slider { .. }
            | Widget::NumberInput { .. }
            | Widget::ColorPicker
            | Widget::Table { .. }
            | Widget::Skeleton { .. }
            | Widget::Toolbar
            | Widget::StatusBar => {}
        }
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// =============================================================================
// Tooltips (§1.20) & Form Validation (§1.21)
// =============================================================================

/// Preferred position of a widget's hover tooltip relative to the widget (§1.20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TooltipPlacement {
    #[default]
    Above,
    Below,
    Left,
    Right,
}

impl TooltipPlacement {
    /// All placements in UI picker order.
    pub const ALL: &'static [TooltipPlacement] = &[
        TooltipPlacement::Above,
        TooltipPlacement::Below,
        TooltipPlacement::Left,
        TooltipPlacement::Right,
    ];

    /// Human-readable label shown in the inspector picker.
    pub fn label(self) -> &'static str {
        match self {
            Self::Above => "Above",
            Self::Below => "Below",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// Maps to `lumina_ui::overlay::Alignment` for Live Preview.
    pub fn to_alignment(self) -> lumina_ui::overlay::Alignment {
        match self {
            Self::Above => lumina_ui::overlay::Alignment::Top,
            Self::Below => lumina_ui::overlay::Alignment::Bottom,
            Self::Left => lumina_ui::overlay::Alignment::Start,
            Self::Right => lumina_ui::overlay::Alignment::End,
        }
    }

    /// Rust expression emitted in exported code.
    pub fn alignment_expr(self) -> &'static str {
        match self {
            Self::Above => "Alignment::Top",
            Self::Below => "Alignment::Bottom",
            Self::Left => "Alignment::Start",
            Self::Right => "Alignment::End",
        }
    }
}

fn is_default_tooltip_placement(p: &TooltipPlacement) -> bool {
    *p == TooltipPlacement::Above
}

/// Hover tooltip configuration attached to any widget node (§1.20).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TooltipConfig {
    /// Tooltip message text.
    pub text: String,
    /// Optional keyboard shortcut hint (e.g., `"⌘S"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// Preferred placement relative to the widget.
    #[serde(default, skip_serializing_if = "is_default_tooltip_placement")]
    pub placement: TooltipPlacement,
}

impl TooltipConfig {
    /// Creates a tooltip with default `Above` placement and no shortcut hint.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
            placement: TooltipPlacement::Above,
        }
    }

    /// Returns `true` when the tooltip carries non-blank message text.
    pub fn is_active(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

/// When an input widget runs its validation rules (§1.21).
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationTrigger {
    OnChange,
    #[default]
    OnBlur,
    OnSubmit,
}

impl ValidationTrigger {
    /// All triggers in inspector picker order.
    pub const ALL: &'static [ValidationTrigger] = &[
        ValidationTrigger::OnChange,
        ValidationTrigger::OnBlur,
        ValidationTrigger::OnSubmit,
    ];

    /// Human-readable label shown in the inspector picker.
    pub fn label(self) -> &'static str {
        match self {
            Self::OnChange => "On Change",
            Self::OnBlur => "On Blur",
            Self::OnSubmit => "On Submit",
        }
    }

    /// Maps to `lumina_ui::ValidationTrigger` for Live Preview.
    pub fn to_ui(self) -> lumina_ui::ValidationTrigger {
        match self {
            Self::OnChange => lumina_ui::ValidationTrigger::OnChange,
            Self::OnBlur => lumina_ui::ValidationTrigger::OnBlur,
            Self::OnSubmit => lumina_ui::ValidationTrigger::OnSubmit,
        }
    }

    /// Rust expression emitted in exported code.
    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::OnChange => "ValidationTrigger::OnChange",
            Self::OnBlur => "ValidationTrigger::OnBlur",
            Self::OnSubmit => "ValidationTrigger::OnSubmit",
        }
    }
}

pub(super) fn is_default_validation_trigger(t: &ValidationTrigger) -> bool {
    *t == ValidationTrigger::OnBlur
}

/// Condition evaluated by a [`ValidationRule`] (§1.21).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ValidationType {
    /// Field must not be empty.
    Required,
    /// Minimum character count.
    MinLength { min: usize },
    /// Maximum character count.
    MaxLength { max: usize },
    /// Regular expression pattern (validated via `regex-lite`).
    Pattern { pattern: String },
    /// Built-in email format check.
    Email,
    /// Built-in HTTP/HTTPS URL format check.
    Url,
    /// Inclusive numeric range (typically for `NumberInput`).
    Range { min: f64, max: f64 },
}

impl ValidationType {
    /// Picker labels in display order (matches [`Self::from_picker_index`]).
    pub const PICKER_LABELS: &'static [&'static str] = &[
        "Required",
        "Min Length",
        "Max Length",
        "Pattern (Regex)",
        "Email",
        "URL",
        "Range",
    ];

    /// Index into [`Self::PICKER_LABELS`].
    pub fn picker_index(&self) -> usize {
        match self {
            Self::Required => 0,
            Self::MinLength { .. } => 1,
            Self::MaxLength { .. } => 2,
            Self::Pattern { .. } => 3,
            Self::Email => 4,
            Self::Url => 5,
            Self::Range { .. } => 6,
        }
    }

    /// Constructs a default variant for the given picker index.
    pub fn from_picker_index(idx: usize) -> Self {
        match idx {
            0 => Self::Required,
            1 => Self::MinLength { min: 3 },
            2 => Self::MaxLength { max: 100 },
            3 => Self::Pattern {
                pattern: String::new(),
            },
            4 => Self::Email,
            5 => Self::Url,
            6 => Self::Range {
                min: 0.0,
                max: 100.0,
            },
            _ => Self::Required,
        }
    }

    /// Sensible default error message when a designer adds a new rule of this kind.
    pub fn default_message(&self) -> String {
        match self {
            Self::Required => "This field is required".to_string(),
            Self::MinLength { min } => format!(
                "Must be at least {min} character{}",
                if *min == 1 { "" } else { "s" }
            ),
            Self::MaxLength { max } => format!(
                "Must be at most {max} character{}",
                if *max == 1 { "" } else { "s" }
            ),
            Self::Pattern { .. } => "Does not match required format".to_string(),
            Self::Email => "Please enter a valid email address".to_string(),
            Self::Url => "Please enter a valid URL".to_string(),
            Self::Range { min, max } => format!("Must be between {min} and {max}"),
        }
    }
}

/// A single form validation rule attached to an input widget (§1.21).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationRule {
    pub rule: ValidationType,
    pub message: String,
}

impl ValidationRule {
    /// Creates a rule with the given condition and custom error message.
    pub fn new(rule: ValidationType, message: impl Into<String>) -> Self {
        Self {
            rule,
            message: message.into(),
        }
    }

    /// Creates a rule with the condition's default error message.
    pub fn with_default_message(rule: ValidationType) -> Self {
        let message = rule.default_message();
        Self { rule, message }
    }

    /// Converts into `lumina_ui::FieldRule` for live evaluation.
    pub fn to_field_rule(&self) -> lumina_ui::FieldRule {
        match &self.rule {
            ValidationType::Required => lumina_ui::FieldRule::required(&self.message),
            ValidationType::MinLength { min } => {
                lumina_ui::FieldRule::min_length(*min, &self.message)
            }
            ValidationType::MaxLength { max } => {
                lumina_ui::FieldRule::max_length(*max, &self.message)
            }
            ValidationType::Pattern { pattern } => {
                lumina_ui::FieldRule::pattern(pattern, &self.message)
            }
            ValidationType::Email => lumina_ui::FieldRule::email(&self.message),
            ValidationType::Url => lumina_ui::FieldRule::url(&self.message),
            ValidationType::Range { min, max } => {
                lumina_ui::FieldRule::range(*min, *max, &self.message)
            }
        }
    }
}

// =============================================================================
// Accessibility Metadata (Phase 4)
// =============================================================================

/// Explicit semantic accessibility role override authored on a widget node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibleRole {
    Button,
    Link,
    Heading1,
    Heading2,
    Heading3,
    Group,
    Navigation,
    Main,
    Search,
    Alert,
    Status,
    Image,
    List,
    Dialog,
}

impl AccessibleRole {
    pub const ALL: [Self; 14] = [
        Self::Button,
        Self::Link,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Group,
        Self::Navigation,
        Self::Main,
        Self::Search,
        Self::Alert,
        Self::Status,
        Self::Image,
        Self::List,
        Self::Dialog,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Link => "Link",
            Self::Heading1 => "Heading (H1)",
            Self::Heading2 => "Heading (H2)",
            Self::Heading3 => "Heading (H3)",
            Self::Group => "Group / Region",
            Self::Navigation => "Navigation",
            Self::Main => "Main",
            Self::Search => "Search",
            Self::Alert => "Alert",
            Self::Status => "Status",
            Self::Image => "Image",
            Self::List => "List",
            Self::Dialog => "Dialog",
        }
    }

    pub const fn spoken_name(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Link => "link",
            Self::Heading1 => "heading level 1",
            Self::Heading2 => "heading level 2",
            Self::Heading3 => "heading level 3",
            Self::Group => "group",
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Search => "search",
            Self::Alert => "alert",
            Self::Status => "status",
            Self::Image => "image",
            Self::List => "list",
            Self::Dialog => "dialog",
        }
    }

    pub const fn to_lumina_role(self) -> lumina::Role {
        match self {
            Self::Button => lumina::Role::Button,
            Self::Link => lumina::Role::Link,
            Self::Heading1 => lumina::Role::Heading { level: 1 },
            Self::Heading2 => lumina::Role::Heading { level: 2 },
            Self::Heading3 => lumina::Role::Heading { level: 3 },
            Self::Group => lumina::Role::Group,
            Self::Navigation => lumina::Role::Navigation,
            Self::Main => lumina::Role::Main,
            Self::Search => lumina::Role::Search,
            Self::Alert => lumina::Role::Alert,
            Self::Status => lumina::Role::Status,
            Self::Image => lumina::Role::Image,
            Self::List => lumina::Role::List,
            Self::Dialog => lumina::Role::Dialog,
        }
    }

    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::Button => "lumina::Role::Button",
            Self::Link => "lumina::Role::Link",
            Self::Heading1 => "lumina::Role::Heading { level: 1 }",
            Self::Heading2 => "lumina::Role::Heading { level: 2 }",
            Self::Heading3 => "lumina::Role::Heading { level: 3 }",
            Self::Group => "lumina::Role::Group",
            Self::Navigation => "lumina::Role::Navigation",
            Self::Main => "lumina::Role::Main",
            Self::Search => "lumina::Role::Search",
            Self::Alert => "lumina::Role::Alert",
            Self::Status => "lumina::Role::Status",
            Self::Image => "lumina::Role::Image",
            Self::List => "lumina::Role::List",
            Self::Dialog => "lumina::Role::Dialog",
        }
    }

    /// Whether this role represents an interactive control that should be reachable by keyboard.
    pub const fn is_interactive(self) -> bool {
        matches!(self, Self::Button | Self::Link)
    }
}

/// Optional accessibility attributes authored on a [`WidgetNode`].
///
/// Serialized sparsely (`skip_serializing_if = "AccessibilityConfig::is_empty"`)
/// so untouched widgets add zero bytes to `.lumina` files and zero tokens to
/// generated Rust code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityConfig {
    /// Accessible name read by screen readers (overrides inferred label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Extended description read after the role and state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Explicit semantic role override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AccessibleRole>,
    /// Hide decorative elements from the accessibility tree.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Opt a non-natively-focusable element (e.g. a clickable card) into Tab order.
    #[serde(default, skip_serializing_if = "is_false")]
    pub focusable: bool,
}

impl AccessibilityConfig {
    pub fn is_empty(&self) -> bool {
        self.label.as_deref().is_none_or(|s| s.trim().is_empty())
            && self
                .description
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
            && self.role.is_none()
            && !self.hidden
            && !self.focusable
    }

    pub fn effective_label(&self) -> Option<&str> {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn effective_description(&self) -> Option<&str> {
        self.description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}
