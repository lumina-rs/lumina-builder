#![allow(dead_code)] // Canvas infrastructure — wired into workspace shell in Phase 1.6.

//! Canvas — the central workspace where widgets are placed and arranged.
//!
//! Renders the live widget tree from the description format on a pannable,
//! zoomable surface. Click to select, shift-click for multi-select.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use lumina::{Color, Rect, Signal, Style, View, ViewTree};
use lumina_ui::theme::Theme;
use lumina_ui::widgets::ToastHost;

use crate::description::{
    AppTheme, Artboard, ComponentDef, ComponentId, DrawerEdgeKind, HighContrastMode, NodeStyle,
    Project, QUICK_SCREEN_PRESETS, RepeaterBinding, ResponsiveSizeClass, Screen, Widget,
    WidgetNode, state_variant_name, validate_state_name,
};
use crate::edit;
use crate::preferences::{CanvasBackground, LiveAppearance};
use crate::undo::UndoStack;

mod actions;
mod artboard;
mod overlays;
mod render;
#[cfg(test)]
mod tests;
mod viewport;
mod widgets;

pub(crate) use artboard::build_transparent_checkerboard;
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) use render::measure_screen_bounds_headless;
pub use render::render_screen_backdrop;
pub(crate) use render::render_screen_for_export;
pub(crate) use render::render_screen_with_theme;
pub(crate) use widgets::apply_node_style;

use render::RenderContext;
use widgets::render_preview_subtree;

// =============================================================================
// Profiler Counters
// =============================================================================

#[cfg(feature = "profiler")]
use std::cell::Cell;

#[cfg(feature = "profiler")]
thread_local! {
    /// Number of `render_node()` calls in the current build pass.
    static RENDER_NODE_COUNT: Cell<u32> = const { Cell::new(0) };
    /// Maximum recursion depth reached in `render_node()`.
    static RENDER_NODE_MAX_DEPTH: Cell<u32> = const { Cell::new(0) };
}

// =============================================================================
// Canvas State
// =============================================================================

/// Selection highlight color (blue-500, #3B82F6).
const SELECTION_COLOR: Color = Color::hex(0x3B82F6);

/// Key for the canvas selection overlay layer.
pub(crate) const SELECTION_OVERLAY_KEY: &str = "canvas-selection";

/// Key for the canvas design lint badge overlay layer (§1.8).
pub(crate) const LINT_OVERLAY_KEY: &str = "canvas-design-lint";

/// Renders above the main tree so padded selection frames are never clipped by
/// the artboard or scroll containers, and below standard overlays (`z_index = 0`:
/// menus, popovers, modals) so chrome always paints above canvas selection.
const SELECTION_OVERLAY_Z: i32 = -10;

/// Renders just above selection frames and beneath the focus order overlay.
const LINT_OVERLAY_Z: i32 = -9;

/// Clear gap in logical pixels between a selected widget's bounds and the inner
/// edge of the selection border.
pub(crate) const SELECTION_PADDING: f32 = 4.0;

/// Stroke thickness of the selection rectangle in logical pixels.
pub(crate) const SELECTION_BORDER_WIDTH: f32 = 2.0;

/// Canvas background fallback (neutral gray — overridden by theme in build).
#[allow(dead_code)]
const CANVAS_BG_FALLBACK: Color = Color::hex(0xEBEBEB);

/// Resolves an `AppTheme` enum to a concrete theme instance — the theme the
/// canvas renders the design in, and the one the exporter reads the spacing
/// scale and type ramp from so generated code names the same steps.
pub(crate) fn resolve_app_theme(app_theme: &AppTheme) -> Rc<dyn Theme> {
    match app_theme {
        AppTheme::Frosted | AppTheme::Custom => Rc::new(lumina_ui::theme::FrostedTheme::new()),
        AppTheme::Obsidian => Rc::new(lumina_ui::theme::ObsidianTheme::new()),
        AppTheme::GlassLight => Rc::new(lumina_ui::theme::GlassTheme::light()),
        AppTheme::GlassDark => Rc::new(lumina_ui::theme::GlassTheme::dark()),
        AppTheme::Default => Rc::new(lumina_ui::theme::DefaultTheme::new()),
        AppTheme::Ember => Rc::new(lumina_ui::theme::EmberTheme::new()),
        AppTheme::Solstice => Rc::new(lumina_ui::theme::SolsticeTheme::new()),
        AppTheme::Aqua => Rc::new(lumina_ui::theme::AquaTheme::new()),
        AppTheme::AquaGraphite => Rc::new(lumina_ui::theme::AquaTheme::graphite()),
        AppTheme::Vista => Rc::new(lumina_ui::theme::VistaTheme::new()),
        AppTheme::VistaGraphite => Rc::new(lumina_ui::theme::VistaTheme::graphite()),
        AppTheme::Win11Light => Rc::new(lumina_ui::theme::Win11Theme::new()),
        AppTheme::Win11Dark => Rc::new(lumina_ui::theme::Win11Theme::dark()),
        AppTheme::BreezeLight => Rc::new(lumina_ui::theme::BreezeTheme::new()),
        AppTheme::BreezeDark => Rc::new(lumina_ui::theme::BreezeTheme::dark()),
        AppTheme::AdwaitaLight => Rc::new(lumina_ui::theme::AdwaitaTheme::new()),
        AppTheme::AdwaitaDark => Rc::new(lumina_ui::theme::AdwaitaTheme::dark()),
        AppTheme::HighContrast => Rc::new(lumina_ui::theme::HighContrastTheme::new()),
        AppTheme::HighContrastDark => Rc::new(lumina_ui::theme::HighContrastTheme::dark()),
    }
}

/// Resolves the active canvas theme for `project`, loading
/// [`Project::custom_theme`] when [`AppTheme::Custom`] is selected.
pub(crate) fn resolve_project_theme(project: &Project) -> Rc<dyn Theme> {
    resolve_project_theme_for_pole(project, false)
}

/// Resolves the canvas theme for `project` in either the primary/Light pole
/// (`dark == false`) or Dark pole (`dark == true`, when `project.is_adaptive()`).
pub(crate) fn resolve_project_theme_for_pole(project: &Project, dark: bool) -> Rc<dyn Theme> {
    let use_dark = project.is_adaptive() && dark;
    if project.app_theme == AppTheme::Custom
        && let Some(ref ct) = project.custom_theme
    {
        let src = if use_dark {
            ct.dark_source.as_deref().unwrap_or(&ct.source)
        } else {
            &ct.source
        };
        if let Ok(theme) = lumina_ui::CustomTheme::from_str_auto(src, Some(ct.format.ext())) {
            return Rc::new(theme);
        }
    }
    if use_dark && project.app_theme != AppTheme::Custom {
        return resolve_app_theme(&project.effective_dark_app_theme());
    }
    resolve_app_theme(&project.app_theme)
}

/// Resolves `project`'s active theme using native `with_accent` constructors
/// when available (`Frosted`, `Obsidian`, `Glass`, `Default`, `Ember`,
/// `Solstice`), returning `None` for custom or non-accented built-in themes so
/// callers can fall back to `ThemeConfig` accent cascading.
pub(crate) fn resolve_project_theme_with_accent(
    project: &Project,
    dark: bool,
    accent: Color,
) -> Option<Rc<dyn Theme>> {
    if project.app_theme == AppTheme::Custom {
        return None;
    }
    let use_dark = project.is_adaptive() && dark;
    let effective = if use_dark {
        project.effective_dark_app_theme()
    } else {
        project.app_theme.clone()
    };
    let theme: Rc<dyn Theme> = match effective {
        AppTheme::Frosted => Rc::new(lumina_ui::theme::FrostedTheme::with_accent(accent)),
        AppTheme::Obsidian => Rc::new(lumina_ui::theme::ObsidianTheme::with_accent(accent)),
        AppTheme::GlassLight => Rc::new(lumina_ui::theme::GlassTheme::with_accent(accent)),
        AppTheme::GlassDark => Rc::new(lumina_ui::theme::GlassTheme::dark_with_accent(accent)),
        AppTheme::Default => Rc::new(lumina_ui::theme::DefaultTheme::with_accent(accent)),
        AppTheme::Ember => Rc::new(lumina_ui::theme::EmberTheme::with_accent(accent)),
        AppTheme::Solstice => Rc::new(lumina_ui::theme::SolsticeTheme::with_accent(accent)),
        _ => return None,
    };
    Some(theme)
}

/// Resolves the active theme for `project` when OS Increased / High Contrast is
/// active, honoring [`Project::high_contrast_mode`]:
/// - [`HighContrastMode::Off`]: keeps the regular theme.
/// - [`HighContrastMode::Custom`]: loads `Project::high_contrast_theme` (respecting
///   Light/Dark poles when adaptive), falling back to built-in `HighContrastTheme`.
/// - [`HighContrastMode::BuiltIn`]: uses `lumina_ui::theme::HighContrastTheme`
///   matching the effective Light/Dark polarity.
pub(crate) fn resolve_project_high_contrast_theme(project: &Project, dark: bool) -> Rc<dyn Theme> {
    match project.high_contrast_mode {
        HighContrastMode::Off => resolve_project_theme_for_pole(project, dark),
        HighContrastMode::Custom => {
            if let Some(ref hc) = project.high_contrast_theme {
                let use_dark = project.is_adaptive() && dark;
                let src = if use_dark {
                    hc.dark_source.as_deref().unwrap_or(&hc.source)
                } else {
                    &hc.source
                };
                if let Ok(theme) = lumina_ui::CustomTheme::from_str_auto(src, Some(hc.format.ext()))
                {
                    return Rc::new(theme);
                }
            }
            resolve_builtin_high_contrast(project, dark)
        }
        HighContrastMode::BuiltIn => resolve_builtin_high_contrast(project, dark),
    }
}

fn resolve_builtin_high_contrast(project: &Project, dark: bool) -> Rc<dyn Theme> {
    let use_dark = if project.is_adaptive() {
        dark
    } else {
        project.active_color_scheme() == lumina::ColorScheme::Dark
    };
    if use_dark {
        Rc::new(lumina_ui::theme::HighContrastTheme::dark())
    } else {
        Rc::new(lumina_ui::theme::HighContrastTheme::new())
    }
}

/// Active tool mode for the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolMode {
    /// Default: click to select, drag for marquee selection.
    Select,
    /// Persistent pan mode: click-drag pans the canvas.
    Pan,
}

/// An alignment or distribution action requested by the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignAction {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
    DistributeH,
    DistributeV,
}

/// Which CSS-like property an alignment resolves to.
enum AlignProperty {
    AlignItems,
    JustifyContent,
}

/// Resolved value for alignment.
enum AlignValue {
    Start,
    Center,
    End,
    SpaceEvenly,
}

impl AlignValue {
    fn into_align_items(self) -> lumina::AlignItems {
        match self {
            AlignValue::Start => lumina::AlignItems::Start,
            AlignValue::Center => lumina::AlignItems::Center,
            AlignValue::End => lumina::AlignItems::End,
            // SpaceEvenly has no AlignItems equivalent — use Center as fallback.
            AlignValue::SpaceEvenly => lumina::AlignItems::Center,
        }
    }

    fn into_justify_content(self) -> lumina::JustifyContent {
        match self {
            AlignValue::Start => lumina::JustifyContent::Start,
            AlignValue::Center => lumina::JustifyContent::Center,
            AlignValue::End => lumina::JustifyContent::End,
            AlignValue::SpaceEvenly => lumina::JustifyContent::SpaceEvenly,
        }
    }
}

impl AlignAction {
    /// Resolves this alignment action to a property and value, given the parent's axis.
    ///
    /// In an HStack (row): horizontal = main axis (justify), vertical = cross axis (align).
    /// In a VStack (column): vertical = main axis (justify), horizontal = cross axis (align).
    fn resolve(self, is_row: bool) -> (AlignProperty, AlignValue) {
        match self {
            // Horizontal alignment
            AlignAction::Left => {
                if is_row {
                    (AlignProperty::JustifyContent, AlignValue::Start)
                } else {
                    (AlignProperty::AlignItems, AlignValue::Start)
                }
            }
            AlignAction::CenterH => {
                if is_row {
                    (AlignProperty::JustifyContent, AlignValue::Center)
                } else {
                    (AlignProperty::AlignItems, AlignValue::Center)
                }
            }
            AlignAction::Right => {
                if is_row {
                    (AlignProperty::JustifyContent, AlignValue::End)
                } else {
                    (AlignProperty::AlignItems, AlignValue::End)
                }
            }
            // Vertical alignment
            AlignAction::Top => {
                if is_row {
                    (AlignProperty::AlignItems, AlignValue::Start)
                } else {
                    (AlignProperty::JustifyContent, AlignValue::Start)
                }
            }
            AlignAction::CenterV => {
                if is_row {
                    (AlignProperty::AlignItems, AlignValue::Center)
                } else {
                    (AlignProperty::JustifyContent, AlignValue::Center)
                }
            }
            AlignAction::Bottom => {
                if is_row {
                    (AlignProperty::AlignItems, AlignValue::End)
                } else {
                    (AlignProperty::JustifyContent, AlignValue::End)
                }
            }
            // Distribution
            AlignAction::DistributeH => {
                if is_row {
                    (AlignProperty::JustifyContent, AlignValue::SpaceEvenly)
                } else {
                    // Cross-axis distribution — no direct equivalent; center as best effort.
                    (AlignProperty::AlignItems, AlignValue::Center)
                }
            }
            AlignAction::DistributeV => {
                if is_row {
                    (AlignProperty::AlignItems, AlignValue::Center)
                } else {
                    (AlignProperty::JustifyContent, AlignValue::SpaceEvenly)
                }
            }
        }
    }
}

/// Minimum zoom level.
///
/// 25% is enough to see the full artboard structure without being so small
/// that it becomes a useless speck. Combined with bounded panning, the user
/// can always see meaningful content.
pub(crate) const MIN_ZOOM: f32 = 0.25;

/// Maximum zoom level.
pub(crate) const MAX_ZOOM: f32 = 5.0;

/// Round zoom levels that attract discrete scroll steps.
const SNAP_LEVELS: &[f32] = &[0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0];

/// Threshold for snapping (in zoom factor units, ~2%).
const SNAP_THRESHOLD: f32 = 0.02;

/// Snap zoom to a nearby round level if within threshold.
fn snap_zoom(zoom: f32) -> f32 {
    for &level in SNAP_LEVELS {
        if (zoom - level).abs() < SNAP_THRESHOLD {
            return level;
        }
    }
    zoom
}

/// Applies a zoom factor anchored at the given cursor position (viewport-local).
///
/// Adjusts pan so that the canvas point under the cursor stays fixed.
pub(crate) fn apply_zoom_at(
    zoom: &Signal<f32>,
    pan_x: &Signal<f32>,
    pan_y: &Signal<f32>,
    cursor_x: f32,
    cursor_y: f32,
    factor: f32,
    snap: bool,
) {
    let old_zoom = zoom.get_untracked();
    let mut new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    if snap {
        new_zoom = snap_zoom(new_zoom);
    }
    let ratio = new_zoom / old_zoom;

    // Keep the canvas point under the cursor fixed:
    // new_pan = cursor * (1 - ratio) + pan * ratio
    pan_x.update(|px| *px = cursor_x * (1.0 - ratio) + *px * ratio);
    pan_y.update(|py| *py = cursor_y * (1.0 - ratio) + *py * ratio);
    zoom.set(new_zoom);
}

/// Clamps pan so the artboard stays visible within the viewport.
///
/// Allows the artboard edge to reach the viewport center (50% margin),
/// preventing the user from panning into unbounded void.
///
/// The artboard's size is a screen's, which a project holds only positive and
/// finite (`validation::SCREEN_SIZE`): `clamp` panics on a range whose ends
/// are reversed, as a negative size would make them.
fn clamp_pan(
    pan_x: &Signal<f32>,
    pan_y: &Signal<f32>,
    artboard_w: f32,
    artboard_h: f32,
    zoom: f32,
    viewport_w: f32,
    viewport_h: f32,
) {
    let scaled_w = artboard_w * zoom;
    let scaled_h = artboard_h * zoom;

    // Allow artboard edge to reach viewport center
    let margin_x = viewport_w * 0.5;
    let margin_y = viewport_h * 0.5;

    // Pan range: from (right edge of artboard at left margin) to (left edge at right margin)
    let min_x = -(scaled_w - margin_x);
    let max_x = viewport_w - margin_x;
    let min_y = -(scaled_h - margin_y);
    let max_y = viewport_h - margin_y;

    pan_x.update(|px| *px = px.clamp(min_x, max_x));
    pan_y.update(|py| *py = py.clamp(min_y, max_y));
}

// =============================================================================
// Drag Payloads
// =============================================================================

/// Drag payload for moving a widget on the canvas (reorder or reparent).
#[derive(Debug, Clone)]
pub struct CanvasDragPayload {
    /// The node ID being dragged.
    pub node_id: String,
}

/// Drag payload for adding a new widget from the palette.
#[derive(Debug, Clone)]
pub struct PaletteDragPayload {
    /// The widget to instantiate on drop.
    pub widget: Widget,
    /// Optional preset name for compound palette entries (e.g., `"Repeater"`).
    pub name: Option<String>,
    /// Optional repeater binding attached when dropped.
    pub repeater: Option<RepeaterBinding>,
}

impl PaletteDragPayload {
    /// Instantiates a fresh [`WidgetNode`] from this palette entry.
    pub fn to_node(&self) -> WidgetNode {
        let mut node = WidgetNode::new(self.widget.clone());
        if let Some(ref name) = self.name {
            node = node.with_name(name);
        }
        if let Some(ref repeater) = self.repeater {
            node = node.with_repeater(repeater.clone()).with_style(NodeStyle {
                width: Some(crate::description::Dimension::Percent(100.0)),
                ..Default::default()
            });
        }
        node
    }
}

/// Clipboard contents for copy/paste within the builder.
#[derive(Clone, Default, PartialEq)]
pub struct BuilderClipboard {
    pub nodes: Vec<WidgetNode>,
}

/// Marquee drag state for rectangle selection.
#[derive(Clone, Default, PartialEq)]
pub struct MarqueeState {
    /// Whether a marquee drag is in progress.
    pub active: bool,
    /// Start point in canvas-viewport coordinates.
    pub start: [f32; 2],
    /// Current point in canvas-viewport coordinates.
    pub current: [f32; 2],
    /// Whether shift was held at drag start (additive selection).
    pub additive: bool,
}

impl MarqueeState {
    /// Returns the normalized rectangle [x, y, width, height].
    pub fn rect(&self) -> [f32; 4] {
        let x0 = self.start[0].min(self.current[0]);
        let y0 = self.start[1].min(self.current[1]);
        let x1 = self.start[0].max(self.current[0]);
        let y1 = self.start[1].max(self.current[1]);
        [x0, y0, x1 - x0, y1 - y0]
    }
}

/// Cached geometry of the last emitted canvas selection overlay so frames with
/// unchanged viewport and selected-node bounds skip rebuilding the overlay tree.
#[derive(Clone, Copy, PartialEq)]
struct SelectionFrameItem {
    rect: Rect,
    has_tooltip: bool,
    has_validation: bool,
    has_states: bool,
    is_component_instance: bool,
    repeater_count: Option<usize>,
    has_3d: bool,
}

#[derive(Clone, PartialEq)]
struct SelectionOverlaySnapshot {
    window_size: (f32, f32),
    viewport: Rect,
    items: Vec<SelectionFrameItem>,
}

#[derive(Clone, PartialEq)]
struct LintBadgeItem {
    node_id: String,
    rect: Rect,
    severity: crate::design_lint::LintSeverity,
    count: usize,
}

#[derive(Clone, PartialEq)]
struct LintOverlaySnapshot {
    window_size: (f32, f32),
    viewport: Rect,
    items: Vec<LintBadgeItem>,
}

#[derive(Clone, Copy, Debug)]
enum OverlayResizeKind {
    ModalWidth,
    ModalHeight,
    SheetHeight,
    DrawerSize(DrawerEdgeKind),
}

#[derive(Clone, Copy, Debug)]
struct OverlayResizeDrag {
    kind: OverlayResizeKind,
    screen_idx: usize,
    start_x: f32,
    start_y: f32,
    start_value: f32,
    screen_w: f32,
    screen_h: f32,
    undo_pushed: bool,
}

/// Which edge or corner of an artboard is being drag-resized (§1.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArtboardResizeKind {
    Right,
    Bottom,
    Corner,
}

#[derive(Clone, Copy, Debug)]
struct ArtboardResizeDrag {
    kind: ArtboardResizeKind,
    artboard_idx: usize,
    screen_idx: usize,
    start_x: f32,
    start_y: f32,
    start_w: f32,
    start_h: f32,
    undo_pushed: bool,
}

#[derive(Clone, Copy, Debug)]
struct ArtboardMoveDrag {
    artboard_idx: usize,
    screen_idx: usize,
    start_x: f32,
    start_y: f32,
    origin_x: f32,
    origin_y: f32,
    undo_pushed: bool,
}

/// Computed world-space artboard origins and combined bounding box (§1.10).
pub(crate) struct ArtboardLayout {
    pub(crate) origins: Vec<(f32, f32)>,
    pub(crate) bounds: Rect,
}

/// Computes per-artboard origins and combined bounding box in world space (§1.10).
///
/// Auto-arranged artboards (`position: None`) line up in a horizontal row from
/// `(0, 0)` separated by `gap`; manually positioned artboards stay at their
/// stored `[x, y]`. For a single unpositioned artboard this reduces exactly to
/// `origins = [(0, 0)]`, `bounds = Rect(0, 0, w, h)`.
pub(crate) fn compute_artboard_layout(artboards: &[Artboard], gap: f32) -> ArtboardLayout {
    if artboards.is_empty() {
        return ArtboardLayout {
            origins: Vec::new(),
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
        };
    }
    let mut origins = Vec::with_capacity(artboards.len());
    let mut cursor_x = 0.0_f32;
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for ab in artboards {
        let (x, y) = match ab.position {
            Some([px, py]) => (px, py),
            None => {
                let x = cursor_x;
                cursor_x += ab.width + gap.max(0.0);
                (x, 0.0)
            }
        };
        origins.push((x, y));
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + ab.width);
        max_y = max_y.max(y + ab.height);
    }

    let total_w = (max_x - min_x).max(0.0);
    let total_h = (max_y - min_y).max(0.0);
    ArtboardLayout {
        origins,
        bounds: Rect::new(min_x, min_y, total_w, total_h),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DesignBoundsSyncKey {
    project_version: u64,
    screen_idx: usize,
    active_component_version: u64,
    active_states_version: u64,
    surface_build_epoch: u64,
    surface_view_id: Option<lumina::ViewId>,
    viewport_bits: [u32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NodeBoundsPoseKey {
    viewport_bits: [u32; 4],
    zoom_bits: u32,
    pan_x_bits: u32,
    pan_y_bits: u32,
}

struct CachedLintBadges {
    key: (u64, usize, u64, bool),
    badges: std::collections::HashMap<String, (crate::design_lint::LintSeverity, usize)>,
}

/// State for the canvas workspace.
#[derive(Clone)]
pub struct CanvasState {
    /// Project signal (shared with workspace).
    pub project: Signal<Project>,

    /// Active screen index (shared with workspace).
    pub active_screen: Signal<usize>,

    /// When `Some`, the Design workspace is editing this reusable component's master tree
    /// instead of `active_screen` (shared with workspace, inspector, and palette).
    pub active_component: Signal<Option<ComponentId>>,

    /// Tracks the last pointer-down on a `ComponentInstance` for double-click-to-edit-master.
    last_instance_click: Rc<RefCell<Option<(String, web_time::Instant)>>>,

    /// Set of selected node IDs.
    pub selection: Signal<HashSet<String>>,

    /// Canvas pan offset (pixels).
    pub pan_x: Signal<f32>,
    pub pan_y: Signal<f32>,

    /// Canvas zoom level (1.0 = 100%).
    pub zoom: Signal<f32>,

    /// Internal clipboard for copy/paste.
    pub clipboard: Signal<BuilderClipboard>,

    /// Marquee (rectangle) selection state.
    pub marquee: Signal<MarqueeState>,

    /// Last known cursor position in viewport-local coordinates.
    /// Used to anchor zoom toward the pointer.
    cursor_local: Signal<[f32; 2]>,

    /// Last known viewport (canvas area) dimensions.
    /// Tracked from pointer events for centering on zoom-to-fit.
    pub(crate) viewport_size: Signal<[f32; 2]>,

    /// Active tool mode (Select or Pan). Set by toolbar buttons or V/H keys.
    pub tool_mode: Signal<ToolMode>,

    /// Whether the Space key is currently held (set by global key event callback).
    /// Temporarily activates pan mode regardless of tool_mode.
    pub space_held: Signal<bool>,

    /// Whether a Space+drag pan is in progress.
    pub pan_dragging: Signal<bool>,

    /// Pointer position at last pan-drag update (viewport-local coords).
    pan_drag_last: Signal<[f32; 2]>,

    /// Shared context menu state — single menu for the entire canvas.
    /// Target node ID (None = background right-click).
    ctx_target: Signal<Option<String>>,
    /// Context menu visibility.
    ctx_visible: Signal<bool>,
    /// Context menu position in window coordinates.
    ctx_position: Signal<(f32, f32)>,

    /// Undo stack (shared with workspace — not reactive, internal bookkeeping).
    pub undo: Rc<RefCell<UndoStack>>,

    /// Where the reason for a refused edit is shown (shared with workspace).
    pub toasts: ToastHost,

    /// Live canvas pasteboard background preference.
    pub canvas_background: Signal<CanvasBackground>,

    /// Default canvas zoom factor (applied on startup and Zoom to Fit).
    pub default_zoom: Signal<f32>,

    /// Whether the pasteboard grid is visible behind artboards.
    pub grid_visible: Signal<bool>,

    /// Base pasteboard grid spacing in logical pixels (`8..=64`).
    pub grid_spacing: Signal<f32>,

    /// Whether plain scroll wheel zooms the canvas without holding `Cmd`/`Ctrl`.
    pub scroll_wheel_zooms: Signal<bool>,

    /// Whether artboard resize handles snap to device presets and breakpoints.
    pub snap_artboard_resize: Signal<bool>,

    /// Preview pole (Light or Dark) when `project.is_adaptive()` is true.
    /// Shared with `ThemeViewState::active_pole` so switching poles in either
    /// workspace keeps the Design canvas and Theme workspace in sync.
    pub preview_pole: Signal<crate::theme_editor::ThemePole>,

    /// Node IDs currently toggled into design-time validation error preview (§1.21).
    pub error_preview_nodes: Signal<HashSet<String>>,

    /// Active named state per stateful node (`owner_node_id -> state_name`).
    /// Absence means the node's implicit `Default` state is active (§1.16).
    pub active_states: Signal<BTreeMap<String, String>>,

    /// Last rendered selection overlay geometry for skipping redundant rebuilds.
    selection_overlay_cache: Rc<RefCell<Option<SelectionOverlaySnapshot>>>,

    /// In-flight overlay bounds resize handle drag (§1.14).
    overlay_resize: Rc<RefCell<Option<OverlayResizeDrag>>>,

    /// Shared asset store (image byte cache + Lucide/Material/user icon sets).
    pub assets: Rc<RefCell<crate::assets::AssetStore>>,

    /// Bumped when assets or user icon dirs change so canvas re-renders.
    pub assets_revision: Signal<u64>,

    /// Shared project file handle for resolving project-relative image paths.
    project_file: Option<Rc<RefCell<crate::project_file::ProjectFile>>>,

    /// Active OS file drop hover indicator (filename being dragged over window).
    pub file_drop_hover: Signal<Option<String>>,

    /// Active artboard index into `project.effective_artboards(active_screen)` (§1.10).
    pub active_artboard: Signal<usize>,

    /// In-flight artboard edge/corner resize drag (§1.10).
    artboard_resize: Rc<RefCell<Option<ArtboardResizeDrag>>>,

    /// In-flight artboard header free-position drag (§1.10).
    artboard_move: Rc<RefCell<Option<ArtboardMoveDrag>>>,

    /// Transient pill readout shown while drag-resizing an artboard (§1.10).
    pub snap_guide_label: Signal<Option<String>>,

    /// Shared custom widget manifest registry (§1.12).
    pub custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,

    /// Revision signal bumped when custom widget manifests reload.
    pub custom_widgets_revision: Signal<u64>,

    /// Shared live action registry for user-customizable shortcut display.
    pub actions: lumina_ui::ActionRegistry,

    /// Whether the keyboard navigation / Tab-order canvas overlay is active.
    pub focus_overlay: Signal<bool>,

    /// Reading-order backtrack count resolved by `sync_focus_overlay` for the
    /// active artboard so the floating HUD displays live jump warnings.
    focus_backtracks: Signal<usize>,

    /// Last rendered focus overlay geometry for skipping redundant rebuilds.
    focus_overlay_cache: Rc<RefCell<Option<crate::focus_overlay::FocusOverlaySnapshot>>>,

    /// Viewport-local rendered bounds of laid-out nodes on the active screen,
    /// refreshed in `sync_selection_overlay` for true marquee intersection and
    /// `zoom_to_selection`.
    last_node_bounds: Rc<RefCell<std::collections::HashMap<String, Rect>>>,

    /// Unzoomed logical-pixel bounds of laid-out nodes on the active screen,
    /// refreshed in `sync_selection_overlay` for Design Lint geometry rules (§1.8).
    pub last_design_bounds: Rc<RefCell<std::collections::HashMap<String, Rect>>>,

    /// Quantized snapshot of `last_design_bounds` so `layout_bounds_revision`
    /// only bumps when laid-out geometry actually changes.
    last_design_bounds_quantized: Rc<RefCell<std::collections::HashMap<String, [i32; 4]>>>,

    /// Revision bumped whenever laid-out design bounds change meaningfully.
    pub layout_bounds_revision: Signal<u64>,

    /// Whether on-canvas Design Lint badges are visible over flagged widgets.
    pub lint_badges_visible: Signal<bool>,

    /// Last rendered design lint badge overlay snapshot.
    lint_overlay_cache: Rc<RefCell<Option<LintOverlaySnapshot>>>,

    /// Cache key for skipping `last_design_bounds` tree walks when true layout
    /// inputs (project, active screen, widget states, tree rebuild, viewport)
    /// are unchanged.
    design_bounds_sync_key: Rc<std::cell::Cell<Option<DesignBoundsSyncKey>>>,

    /// Last viewport/pan/zoom pose applied to `last_node_bounds`.
    node_bounds_pose_key: Rc<std::cell::Cell<Option<NodeBoundsPoseKey>>>,

    /// `(pan_x, pan_y, zoom)` baked into `"canvas-surface"` during the last
    /// canvas build so subsequent pan/zoom updates apply as a delta
    /// `NodeTransform` without rebuilding the artboard tree.
    baked_surface_pose: Rc<std::cell::Cell<(f32, f32, f32)>>,

    /// Monotonic counter bumped each time `"canvas-surface"` is rebuilt so
    /// unrelated partial updates (e.g. `"canvas_grid"`, `"sb_zoom_readout"`,
    /// `"marquee-rect"`) that bump `tree.rebuild_counter()` never invalidate
    /// `design_bounds_sync_key`.
    surface_build_epoch: Rc<std::cell::Cell<u64>>,

    /// Cached per-screen Design Lint badge map keyed by
    /// `(project_version, active_screen, layout_bounds_revision)` so
    /// `sync_lint_overlay` does not re-run `evaluate_project` every frame.
    lint_badges_cache: Rc<RefCell<Option<CachedLintBadges>>>,

    /// Optional callback invoked when the user clicks a canvas lint badge (`node_id`).
    on_lint_badge_click: Option<Rc<dyn Fn(String)>>,

    /// Active visual accessibility simulation modes on the canvas (§4.3: High Contrast,
    /// 200% Large Text, Color Vision Deficiency filter).
    pub a11y_simulation: Signal<crate::a11y_audit::AccessibilitySimulation>,

    /// Optional callback invoked when the user clicks "Audit Report" in the
    /// floating Accessibility Overlay HUD (§4.1 / §4.4).
    on_open_audit_report: Option<Rc<dyn Fn()>>,

    /// Token currently highlighted in the Token Inspector; when `Some`, every
    /// consuming node on the active screen shows a live propagation outline (§3.1).
    pub highlighted_token: Signal<Option<crate::tokens::TokenRef>>,
}

/// Computes an adaptive screen-space pasteboard grid step (in logical pixels)
/// from the user's base spacing and current canvas zoom, doubling or halving
/// by powers of 2 so grid lines stay comfortable and moiré-free across 25%–500% zoom.
pub(crate) fn adaptive_grid_step(base_spacing: f32, zoom: f32) -> f32 {
    let base = base_spacing.clamp(
        crate::preferences::MIN_GRID_SPACING,
        crate::preferences::MAX_GRID_SPACING,
    );
    let mut step = base * zoom.max(0.05);
    while step < 12.0 {
        step *= 2.0;
    }
    while step > 64.0 {
        step *= 0.5;
    }
    step
}

impl CanvasState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        Self {
            project,
            active_screen,
            active_component: Signal::new(None),
            last_instance_click: Rc::new(RefCell::new(None)),
            selection: Signal::new(HashSet::new()),
            pan_x: Signal::new(0.0),
            pan_y: Signal::new(0.0),
            zoom: Signal::new(1.0),
            clipboard: Signal::new(BuilderClipboard::default()),
            marquee: Signal::new(MarqueeState::default()),
            cursor_local: Signal::new([0.0, 0.0]),
            viewport_size: Signal::new([0.0, 0.0]),
            tool_mode: Signal::new(ToolMode::Select),
            space_held: Signal::new(false),
            pan_dragging: Signal::new(false),
            pan_drag_last: Signal::new([0.0, 0.0]),
            ctx_target: Signal::new(None),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            undo,
            toasts,
            canvas_background: Signal::new(CanvasBackground::ThemeDefault),
            default_zoom: Signal::new(1.0),
            grid_visible: Signal::new(true),
            grid_spacing: Signal::new(crate::preferences::DEFAULT_GRID_SPACING),
            scroll_wheel_zooms: Signal::new(false),
            snap_artboard_resize: Signal::new(true),
            preview_pole: Signal::new(crate::theme_editor::ThemePole::Light),
            error_preview_nodes: Signal::new(HashSet::new()),
            active_states: Signal::new(BTreeMap::new()),
            selection_overlay_cache: Rc::new(RefCell::new(None)),
            overlay_resize: Rc::new(RefCell::new(None)),
            assets: Rc::new(RefCell::new(crate::assets::AssetStore::new())),
            assets_revision: Signal::new(0),
            project_file: None,
            file_drop_hover: Signal::new(None),
            active_artboard: Signal::new(0),
            artboard_resize: Rc::new(RefCell::new(None)),
            artboard_move: Rc::new(RefCell::new(None)),
            snap_guide_label: Signal::new(None),
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
            custom_widgets_revision: Signal::new(0),
            actions: crate::keybindings::default_registry(),
            focus_overlay: Signal::new(false),
            focus_backtracks: Signal::new(0),
            focus_overlay_cache: Rc::new(RefCell::new(None)),
            last_node_bounds: Rc::new(RefCell::new(std::collections::HashMap::new())),
            last_design_bounds: Rc::new(RefCell::new(std::collections::HashMap::new())),
            last_design_bounds_quantized: Rc::new(RefCell::new(std::collections::HashMap::new())),
            layout_bounds_revision: Signal::new(0),
            lint_badges_visible: Signal::new(true),
            lint_overlay_cache: Rc::new(RefCell::new(None)),
            design_bounds_sync_key: Rc::new(std::cell::Cell::new(None)),
            node_bounds_pose_key: Rc::new(std::cell::Cell::new(None)),
            baked_surface_pose: Rc::new(std::cell::Cell::new((0.0, 0.0, 1.0))),
            surface_build_epoch: Rc::new(std::cell::Cell::new(0)),
            lint_badges_cache: Rc::new(RefCell::new(None)),
            on_lint_badge_click: None,
            a11y_simulation: Signal::new(crate::a11y_audit::AccessibilitySimulation::default()),
            on_open_audit_report: None,
            highlighted_token: Signal::new(None),
        }
    }

    /// Connects the canvas to the workspace's shared active-component editing context.
    pub fn with_active_component(mut self, active_component: Signal<Option<ComponentId>>) -> Self {
        self.active_component = active_component;
        self
    }

    /// Opens `id` for master-component editing in the canvas.
    pub fn edit_component(&self, id: ComponentId) {
        self.active_component.set(Some(id));
        self.selection.update(|s| s.clear());
        self.zoom_to_fit();
    }

    /// Exits master-component editing and returns to the active screen.
    pub fn exit_component_edit(&self) {
        if self.active_component.get_untracked().is_some() {
            self.active_component.set(None);
            self.selection.update(|s| s.clear());
            self.zoom_to_fit();
        }
    }

    /// Returns the active root [`WidgetNode`] — either the active component's master root
    /// or the active screen's root.
    pub fn active_root<'a>(&self, proj: &'a Project) -> Option<&'a WidgetNode> {
        if let Some(cid) = self.active_component.get_untracked()
            && let Some(comp) = proj.component_by_id(&cid)
        {
            return Some(&comp.root);
        }
        proj.screens
            .get(self.active_screen.get_untracked())
            .map(|s| &s.root)
    }

    /// Returns the active root [`WidgetNode`] mutably.
    pub fn active_root_mut<'a>(&self, proj: &'a mut Project) -> Option<&'a mut WidgetNode> {
        if let Some(cid) = self.active_component.get_untracked()
            && let Some(pos) = proj.components.iter().position(|c| c.id == cid)
        {
            return Some(&mut proj.components[pos].root);
        }
        proj.screens
            .get_mut(self.active_screen.get_untracked())
            .map(|s| &mut s.root)
    }

    /// Returns the active [`ComponentDef`] if currently editing a component master.
    pub fn active_component_def<'a>(&self, proj: &'a Project) -> Option<&'a ComponentDef> {
        let cid = self.active_component.get_untracked()?;
        proj.component_by_id(&cid)
    }

    /// Connects the canvas to the shared token-highlight signal from [`ReactiveTokenStore`].
    pub fn with_highlighted_token(
        mut self,
        highlighted_token: Signal<Option<crate::tokens::TokenRef>>,
    ) -> Self {
        self.highlighted_token = highlighted_token;
        self
    }

    /// Connects canvas lint badge clicks (`node_id`) to the workspace Design Lint panel (§1.8).
    pub fn with_on_lint_badge_click(mut self, f: impl Fn(String) + 'static) -> Self {
        self.on_lint_badge_click = Some(Rc::new(f));
        self
    }

    /// Connects the Accessibility Overlay HUD's "Audit Report" button to the workspace modal.
    pub fn with_on_open_audit_report(mut self, f: impl Fn() + 'static) -> Self {
        self.on_open_audit_report = Some(Rc::new(f));
        self
    }

    /// Connects the canvas to the workspace's live action registry.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
    }

    /// Connects the canvas to the workspace's shared custom widget registry (§1.12).
    pub fn with_custom_widgets(
        mut self,
        custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
        custom_widgets_revision: Signal<u64>,
    ) -> Self {
        self.custom_widgets = custom_widgets;
        self.custom_widgets_revision = custom_widgets_revision;
        self
    }

    /// Connects the canvas to the workspace's shared asset store and project file
    /// so images, custom icon directories, and file-drop overlays stay live.
    pub fn with_assets(
        mut self,
        assets: Rc<RefCell<crate::assets::AssetStore>>,
        assets_revision: Signal<u64>,
        project_file: Rc<RefCell<crate::project_file::ProjectFile>>,
    ) -> Self {
        self.assets = assets;
        self.assets_revision = assets_revision;
        self.project_file = Some(project_file);
        self
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn project_dir(&self) -> Option<std::path::PathBuf> {
        self.project_file.as_ref().and_then(|f| {
            f.borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
        })
    }

    /// Shares the Light/Dark preview pole signal with the Theme workspace.
    pub fn with_preview_pole(mut self, pole: Signal<crate::theme_editor::ThemePole>) -> Self {
        self.preview_pole = pole;
        self
    }

    /// Connects the canvas to live appearance and editor preferences (pasteboard
    /// background, default zoom, pasteboard grid, scroll-wheel zoom, artboard snap,
    /// and lint badges) and applies the initial default zoom.
    pub fn with_live_appearance(mut self, live: &LiveAppearance) -> Self {
        self.canvas_background = live.canvas_background.clone();
        self.default_zoom = live.default_zoom.clone();
        self.grid_visible = live.grid_visible.clone();
        self.grid_spacing = live.grid_spacing.clone();
        self.scroll_wheel_zooms = live.scroll_wheel_zooms.clone();
        self.snap_artboard_resize = live.snap_artboard_resize.clone();
        self.lint_badges_visible = live.lint_badges_visible.clone();
        self.zoom
            .set(live.default_zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM));
        self
    }

    /// Centers the artboard(s) in the given viewport dimensions at the current zoom.
    pub fn center_in_viewport(&self, viewport_w: f32, viewport_h: f32) {
        self.viewport_size.set([viewport_w, viewport_h]);
        let proj = self.project.get_untracked();
        let zoom = self.zoom.get_untracked();
        let artboards = if let Some(comp) = self.active_component_def(&proj) {
            vec![Artboard {
                id: format!("component-{}", comp.id.0),
                name: comp.name.clone(),
                width: comp.width,
                height: comp.height,
                show_bezel: false,
                position: None,
            }]
        } else {
            let idx = self.active_screen.get_untracked();
            proj.effective_artboards(idx)
        };
        if artboards.is_empty() {
            return;
        }
        let layout = compute_artboard_layout(&artboards, proj.artboard_gap);
        let b = layout.bounds;
        self.pan_x
            .set((viewport_w - b.width * zoom) / 2.0 - b.x * zoom);
        self.pan_y
            .set((viewport_h - b.height * zoom) / 2.0 - b.y * zoom);
        if b.x.abs() < f32::EPSILON && b.y.abs() < f32::EPSILON {
            clamp_pan(
                &self.pan_x,
                &self.pan_y,
                b.width,
                b.height,
                zoom,
                viewport_w,
                viewport_h,
            );
        }
    }

    /// Returns `(clamped_index, active_artboard, active_size_class)` for the current screen or component (§1.10).
    pub fn active_artboard_info(&self) -> Option<(usize, Artboard, ResponsiveSizeClass)> {
        let proj = self.project.get_untracked();
        if let Some(comp) = self.active_component_def(&proj) {
            let ab = Artboard {
                id: format!("component-{}", comp.id.0),
                name: comp.name.clone(),
                width: comp.width,
                height: comp.height,
                show_bezel: false,
                position: None,
            };
            let class = proj.breakpoints.classify(ab.width);
            return Some((0, ab, class));
        }
        let idx = self.active_screen.get_untracked();
        let artboards = proj.effective_artboards(idx);
        if artboards.is_empty() {
            return None;
        }
        let ab_idx = self
            .active_artboard
            .get_untracked()
            .min(artboards.len().saturating_sub(1));
        let ab = artboards[ab_idx].clone();
        let class = proj.breakpoints.classify(ab.width);
        Some((ab_idx, ab, class))
    }

    /// Returns the [`ResponsiveSizeClass`] of the active artboard (§1.10).
    pub fn active_size_class(&self) -> ResponsiveSizeClass {
        self.active_artboard_info()
            .map(|(_, _, c)| c)
            .unwrap_or(ResponsiveSizeClass::Regular)
    }

    /// Updates artboard `ab_idx`'s dimensions (and syncs `screen.width`/`height`
    /// when editing single-artboard mode or artboard 0) (§1.10).
    pub fn set_artboard_size(&self, ab_idx: usize, width: f32, height: f32) {
        let w = width.clamp(
            crate::validation::SCREEN_SIZE.min,
            crate::validation::SCREEN_SIZE.max,
        );
        let h = height.clamp(
            crate::validation::SCREEN_SIZE.min,
            crate::validation::SCREEN_SIZE.max,
        );
        if let Some(cid) = self.active_component.get_untracked() {
            edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
                if let Some(comp) = proj.component_by_id_mut(&cid) {
                    comp.width = w;
                    comp.height = h;
                }
            });
            self.zoom_to_fit();
            return;
        }
        let screen_idx = self.active_screen.get_untracked();
        let needs_change = {
            let proj = self.project.get_untracked();
            if proj.artboards.is_empty() {
                proj.screens.get(screen_idx).is_some_and(|s| {
                    (s.width - w).abs() > f32::EPSILON || (s.height - h).abs() > f32::EPSILON
                })
            } else {
                proj.artboards.get(ab_idx).is_some_and(|a| {
                    (a.width - w).abs() > f32::EPSILON || (a.height - h).abs() > f32::EPSILON
                })
            }
        };
        if needs_change {
            edit::commit(&self.project, &self.undo, &self.toasts, |proj| {
                if proj.artboards.is_empty() {
                    if let Some(s) = proj.screens.get_mut(screen_idx) {
                        s.width = w;
                        s.height = h;
                    }
                } else {
                    if let Some(ab) = proj.artboards.get_mut(ab_idx) {
                        ab.width = w;
                        ab.height = h;
                    }
                    if ab_idx == 0
                        && let Some(s) = proj.screens.get_mut(screen_idx)
                    {
                        s.width = w;
                        s.height = h;
                    }
                }
            });
        }
        self.zoom_to_fit();
    }

    /// Flips the active artboard between portrait and landscape (swaps width ↔ height) (§1.10).
    pub fn flip_active_artboard_orientation(&self) {
        let Some((ab_idx, ab, _)) = self.active_artboard_info() else {
            return;
        };
        self.set_artboard_size(ab_idx, ab.height, ab.width);
    }

    /// Cycles the active artboard through the quick presets (`Desktop` → `Wide` → `Mobile`) (§1.10).
    pub fn cycle_preset(&self) {
        let Some((ab_idx, ab, _)) = self.active_artboard_info() else {
            return;
        };
        let cur = QUICK_SCREEN_PRESETS
            .iter()
            .position(|p| (ab.width - p.width).abs() < 1.0 && (ab.height - p.height).abs() < 1.0);
        let next_idx = match cur {
            Some(i) => (i + 1) % QUICK_SCREEN_PRESETS.len(),
            None => 0,
        };
        let next = QUICK_SCREEN_PRESETS[next_idx];
        self.set_artboard_size(ab_idx, next.width, next.height);
    }

    /// Shrink-wraps or expands the active artboard's height to match the active
    /// screen's laid-out natural content height at the current artboard width (§1.10).
    pub fn fit_active_artboard_to_content(&self) {
        let proj = self.project.get_untracked();
        let screen_idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(screen_idx) else {
            return;
        };
        let Some((ab_idx, ab, size_class)) = self.active_artboard_info() else {
            return;
        };
        let active_pole = self.preview_pole.get_untracked();
        let preview_dark = active_pole == crate::theme_editor::ThemePole::Dark;
        let app_theme = resolve_project_theme_for_pole(&proj, preview_dark);
        let resolved_tokens =
            crate::tokens::ResolvedTokens::from_project_with_theme(&proj, &*app_theme, active_pole);
        let scheme = proj.color_scheme_for_preview(preview_dark);
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        let ctx = RenderContext {
            artboard_idx: 0,
            theme: &*app_theme,
            tokens: &resolved_tokens,
            theme_transition: lumina::Transition::INSTANT,
            materials: &proj.materials,
            components: &proj.components,
            component_props: None,
            keyboard_shortcuts: &proj.keyboard_shortcuts,
            active_route_name: None,
            elevated_overlay_root: false,
            scheme,
            size_class,
            font_scale: 1.0,
            pseudolocalize: false,
            error_preview: None,
            assets: &self.assets,
            custom_widgets: Some(&self.custom_widgets),
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: proj_dir.as_deref(),
        };
        let probe = View::new()
            .key("fit-probe-root")
            .style(Style::new().width(ab.width).column())
            .child(render_preview_subtree(&screen.root, &ctx, None));
        let Ok(mut tree) = ViewTree::new(probe) else {
            return;
        };
        // Lay out with generous vertical room so intrinsic content height is measured.
        if tree.compute_layout(ab.width, 16_000.0).is_err() {
            return;
        }
        let measured_h = tree
            .find_view_by_key("fit-probe-root")
            .and_then(|id| tree.get_bounds(id))
            .map(|b| b.height)
            .unwrap_or(ab.height);
        let fitted_h = measured_h
            .ceil()
            .clamp(120.0, crate::validation::SCREEN_SIZE.max);
        self.set_artboard_size(ab_idx, ab.width, fitted_h);
    }

    /// Re-centers the active screen artboard in the last known canvas viewport
    /// at the current zoom. No-ops until a viewport size has been recorded.
    pub fn recenter(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        if vw > 0.0 && vh > 0.0 {
            self.center_in_viewport(vw, vh);
        }
    }

    /// Switches the active visual state of a stateful node (`None` = Default,
    /// `Some(name)` = named state variant) and moves canvas selection to that
    /// state's root node so the Inspector immediately edits it (§1.16).
    pub fn set_node_state(&self, owner_id: &str, state_name: Option<&str>) {
        let target_sel = {
            let proj = self.project.get_untracked();
            let idx = self.active_screen.get_untracked();
            let Some(owner) = proj
                .screens
                .get(idx)
                .and_then(|s| s.root.find_node(owner_id))
            else {
                return;
            };
            match state_name {
                None => Some(owner.id.0.clone()),
                Some(name) => owner.states.get(name).map(|v| v.id.0.clone()),
            }
        };
        let Some(sel_id) = target_sel else {
            return;
        };
        self.active_states.update(|map| match state_name {
            None => {
                map.remove(owner_id);
            }
            Some(name) => {
                map.insert(owner_id.to_string(), name.to_string());
            }
        });
        self.selection.update(|s| {
            s.clear();
            s.insert(sel_id);
        });
    }

    /// Activates every enclosing state boundary needed so `node_id` is visible
    /// on the canvas (e.g. when jumping to a Search hit inside a state variant).
    pub fn activate_states_for_node(&self, screen: &Screen, node_id: &str) {
        let ancestry = screen.root.state_ancestry(node_id);
        if ancestry.is_empty() {
            return;
        }
        self.active_states.update(|map| {
            for (owner, state_name) in ancestry {
                map.insert(owner.id.0.clone(), state_name.to_string());
            }
        });
    }

    /// Removes stale entries from `active_states` whose owner node or state name
    /// no longer exists in the project (called after undo/redo/restore/delete).
    pub fn prune_active_states(&self) {
        let proj = self.project.get_untracked();
        self.active_states.update(|map| {
            map.retain(|owner_id, state_name| {
                proj.find_node(owner_id)
                    .is_some_and(|n| n.states.contains_key(state_name))
            });
        });
    }

    /// Creates a new named state on `owner_id` initialized from a deep clone of
    /// its default subtree, then switches the canvas and selection to it (§1.16).
    pub fn add_node_state(&self, owner_id: &str, raw_name: &str) -> Result<(), String> {
        let name = raw_name.trim();
        validate_state_name(name).map_err(str::to_string)?;
        let new_variant = state_variant_name(name);

        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(owner) = proj
            .screens
            .get(idx)
            .and_then(|s| s.root.find_node(owner_id))
        else {
            return Err("Selected widget not found".to_string());
        };
        if owner.states.contains_key(name) {
            return Err(format!("State `{name}` already exists"));
        }
        if owner
            .states
            .keys()
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "State `{name}` collides with existing enum variant `{new_variant}`"
            ));
        }

        let variant_subtree = owner.clone_as_state_variant();
        let variant_root_id = variant_subtree.id.0.clone();
        let owner_owned = owner_id.to_string();
        let name_owned = name.to_string();

        let committed = self.edit_active_root(move |root| {
            if let Some(target) = root.find_node_mut(&owner_owned) {
                target.states.insert(name_owned, variant_subtree);
            }
        });
        if !committed {
            return Err("Could not add state (project validation failed)".to_string());
        }
        self.active_states.update(|map| {
            map.insert(owner_id.to_string(), name.to_string());
        });
        self.selection.update(|s| {
            s.clear();
            s.insert(variant_root_id);
        });
        Ok(())
    }

    /// Removes a named state from `owner_id` and falls back to the default state
    /// if that state was active (§1.16).
    pub fn remove_node_state(&self, owner_id: &str, name: &str) {
        let owner_owned = owner_id.to_string();
        let name_owned = name.to_string();
        let was_active = self
            .active_states
            .get_untracked()
            .get(owner_id)
            .is_some_and(|s| s == name);

        let removed = self.edit_active_root(move |root| {
            if let Some(owner) = root.find_node_mut(&owner_owned) {
                owner.states.remove(&name_owned);
            }
        });
        if !removed {
            return;
        }
        if was_active {
            self.active_states.update(|map| {
                map.remove(owner_id);
            });
            self.selection.update(|s| {
                s.clear();
                s.insert(owner_id.to_string());
            });
        }
        self.prune_active_states();
    }

    /// Renames a named state on `owner_id`, updating `active_states` if active (§1.16).
    pub fn rename_node_state(
        &self,
        owner_id: &str,
        old_name: &str,
        raw_new_name: &str,
    ) -> Result<(), String> {
        let new_name = raw_new_name.trim();
        if new_name == old_name {
            return Ok(());
        }
        validate_state_name(new_name).map_err(str::to_string)?;
        let new_variant = state_variant_name(new_name);

        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(owner) = proj
            .screens
            .get(idx)
            .and_then(|s| s.root.find_node(owner_id))
        else {
            return Err("Selected widget not found".to_string());
        };
        if !owner.states.contains_key(old_name) {
            return Err(format!("State `{old_name}` not found"));
        }
        if owner.states.contains_key(new_name) {
            return Err(format!("State `{new_name}` already exists"));
        }
        if owner
            .states
            .keys()
            .filter(|k| k.as_str() != old_name)
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "State `{new_name}` collides with existing enum variant `{new_variant}`"
            ));
        }

        let owner_owned = owner_id.to_string();
        let old_owned = old_name.to_string();
        let new_owned = new_name.to_string();
        let committed = self.edit_active_root(move |root| {
            if let Some(target) = root.find_node_mut(&owner_owned)
                && let Some(subtree) = target.states.remove(&old_owned)
            {
                target.states.insert(new_owned, subtree);
            }
        });
        if !committed {
            return Err("Could not rename state".to_string());
        }
        self.active_states.update(|map| {
            if map.get(owner_id).is_some_and(|s| s == old_name) {
                map.insert(owner_id.to_string(), new_name.to_string());
            }
        });
        Ok(())
    }
}
