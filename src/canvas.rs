#![allow(dead_code)] // Canvas infrastructure — wired into workspace shell in Phase 1.6.

//! Canvas — the central workspace where widgets are placed and arranged.
//!
//! Renders the live widget tree from the description format on a pannable,
//! zoomable surface. Click to select, shift-click for multi-select.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    AlignItems, Color, ColorScheme, CursorStyle, Dimension, DragData, EventResult, FontWeight,
    GesturePhase, JustifyContent, Overflow, OverlayFocus, OverlayLayer, Rect, Signal,
    StrokePattern, Style, StyleOverride, Transition, View, ViewTransition, ViewTree,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack, zstack};
use lumina_ui::overlay::{Alignment, ContextMenuRegistration, OverlayRegistration};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, MenuEntry, NumberInputState, TextFieldState, ToastHost,
    drop_zone, menu, menu_item, menu_separator,
};

use crate::description::{
    AppTheme, Artboard, BadgeVariant, ButtonVariant, DrawerEdgeKind, FontWeight as DescFontWeight,
    MaterialDef, NodeStyle, Project, QUICK_SCREEN_PRESETS, RepeaterBinding, ResponsiveSizeClass,
    Screen, ScreenPresentation, SheetDetent, Widget, WidgetNode, state_variant_name,
    validate_state_name,
};
use crate::edit;
use crate::keybindings;
use crate::preferences::{CanvasBackground, LiveAppearance, parse_hex_color};
use crate::undo::UndoStack;

// =============================================================================
// Profiler Counters
// =============================================================================

use lumina_ui::Radius;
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
        AppTheme::Glass => Rc::new(lumina_ui::theme::GlassTheme::new()),
        AppTheme::Default => Rc::new(lumina_ui::theme::DefaultTheme::new()),
        AppTheme::Ember => Rc::new(lumina_ui::theme::EmberTheme::new()),
        AppTheme::Solstice => Rc::new(lumina_ui::theme::SolsticeTheme::new()),
        AppTheme::Aqua => Rc::new(lumina_ui::theme::AquaTheme::new()),
        AppTheme::AquaGraphite => Rc::new(lumina_ui::theme::AquaTheme::graphite()),
        AppTheme::Vista => Rc::new(lumina_ui::theme::VistaTheme::new()),
        AppTheme::VistaGraphite => Rc::new(lumina_ui::theme::VistaTheme::graphite()),
        AppTheme::BreezeLight => Rc::new(lumina_ui::theme::BreezeTheme::new()),
        AppTheme::BreezeDark => Rc::new(lumina_ui::theme::BreezeTheme::dark()),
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
    repeater_count: Option<usize>,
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
struct BoundsSyncKey {
    project_version: u64,
    screen_idx: usize,
    active_states_version: u64,
    rebuild_counter: u64,
    viewport_bits: [u32; 4],
    zoom_bits: u32,
    pan_x_bits: u32,
    pan_y_bits: u32,
}

struct CachedLintBadges {
    key: (u64, usize, u64),
    badges: std::collections::HashMap<String, (crate::design_lint::LintSeverity, usize)>,
}

/// State for the canvas workspace.
#[derive(Clone)]
pub struct CanvasState {
    /// Project signal (shared with workspace).
    pub project: Signal<Project>,

    /// Active screen index (shared with workspace).
    pub active_screen: Signal<usize>,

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

    /// Cache key for skipping redundant per-frame `last_node_bounds` /
    /// `last_design_bounds` tree walks when canvas geometry and project state
    /// are unchanged.
    bounds_sync_key: Rc<RefCell<Option<BoundsSyncKey>>>,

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
            bounds_sync_key: Rc::new(RefCell::new(None)),
            lint_badges_cache: Rc::new(RefCell::new(None)),
            on_lint_badge_click: None,
            a11y_simulation: Signal::new(crate::a11y_audit::AccessibilitySimulation::default()),
            on_open_audit_report: None,
        }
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

    /// Connects the canvas to live appearance preferences (pasteboard background
    /// and default zoom) and applies the initial default zoom.
    pub fn with_live_appearance(mut self, live: &LiveAppearance) -> Self {
        self.canvas_background = live.canvas_background.clone();
        self.default_zoom = live.default_zoom.clone();
        self.lint_badges_visible = live.lint_badges_visible.clone();
        self.zoom
            .set(live.default_zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM));
        self
    }

    /// Centers the artboard(s) in the given viewport dimensions at the current zoom.
    pub fn center_in_viewport(&self, viewport_w: f32, viewport_h: f32) {
        self.viewport_size.set([viewport_w, viewport_h]);
        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let zoom = self.zoom.get_untracked();
        let artboards = proj.effective_artboards(idx);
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

    /// Returns `(clamped_index, active_artboard, active_size_class)` for the current screen (§1.10).
    pub fn active_artboard_info(&self) -> Option<(usize, Artboard, ResponsiveSizeClass)> {
        let proj = self.project.get_untracked();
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
        let screen_idx = self.active_screen.get_untracked();
        let w = width.clamp(
            crate::validation::SCREEN_SIZE.min,
            crate::validation::SCREEN_SIZE.max,
        );
        let h = height.clamp(
            crate::validation::SCREEN_SIZE.min,
            crate::validation::SCREEN_SIZE.max,
        );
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
        let preview_dark =
            self.preview_pole.get_untracked() == crate::theme_editor::ThemePole::Dark;
        let app_theme = resolve_project_theme_for_pole(&proj, preview_dark);
        let scheme = proj.color_scheme_for_preview(preview_dark);
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        let ctx = RenderContext {
            theme: &*app_theme,
            materials: &proj.materials,
            scheme,
            size_class,
            font_scale: 1.0,
            color_vision: crate::a11y_audit::ColorVisionMode::Normal,
            error_preview: None,
            assets: &self.assets,
            custom_widgets: Some(&self.custom_widgets),
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: proj_dir.as_deref(),
        };
        let probe = View::new()
            .key("fit-probe-root")
            .style(Style::new().width(ab.width).column().gap(Space::Px(0.0)))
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

    /// Builds the canvas view for the active screen.
    pub fn build_active(&self) -> View {
        let proj = self.project.get();
        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return View::new();
        };
        let preview_dark = self.preview_pole.get() == crate::theme_editor::ThemePole::Dark;
        let sim = self.a11y_simulation.get();
        let app_theme = crate::a11y_audit::resolve_simulated_theme(&proj, preview_dark, &sim);
        let scheme = if proj.is_adaptive() {
            if preview_dark {
                ColorScheme::Dark
            } else {
                ColorScheme::Light
            }
        } else {
            proj.active_color_scheme()
        };

        if screen.is_overlay() {
            let artboard_bg = app_theme.colors().background;
            let default_pasteboard = Color::srgb(
                artboard_bg.r * 0.65,
                artboard_bg.g * 0.65,
                artboard_bg.b * 0.65,
            );
            let pasteboard = match self.canvas_background.get() {
                CanvasBackground::ThemeDefault => default_pasteboard,
                CanvasBackground::SystemWindow => ThemeContext::current_theme().colors().background,
                CanvasBackground::Custom(hex) => {
                    parse_hex_color(&hex).unwrap_or(default_pasteboard)
                }
            };
            let size_class = proj.breakpoints.classify(screen.width);
            let overlay_content = self.render_subtree_for_artboard(
                &screen.root,
                &*app_theme,
                true,
                size_class,
                0,
                true,
            );
            let composited = self.compose_overlay_artboard_content(
                &proj,
                idx,
                screen,
                overlay_content,
                &*app_theme,
                scheme,
            );
            return self.compose_viewport(
                composited,
                screen.width,
                screen.height,
                artboard_bg,
                pasteboard,
            );
        }

        let artboards = proj.effective_artboards(idx);
        if artboards.is_empty() {
            return View::new();
        }
        let ab_idx = self
            .active_artboard
            .get()
            .min(artboards.len().saturating_sub(1));
        let artboard_bg = app_theme.colors().background;
        let default_pasteboard = Color::srgb(
            artboard_bg.r * 0.65,
            artboard_bg.g * 0.65,
            artboard_bg.b * 0.65,
        );
        let pasteboard = match self.canvas_background.get() {
            CanvasBackground::ThemeDefault => default_pasteboard,
            CanvasBackground::SystemWindow => ThemeContext::current_theme().colors().background,
            CanvasBackground::Custom(hex) => parse_hex_color(&hex).unwrap_or(default_pasteboard),
        };
        let multi = artboards.len() > 1;
        let layout = compute_artboard_layout(&artboards, proj.artboard_gap);
        let positions = layout.origins;
        let total_w = layout.bounds.width;
        let total_h = layout.bounds.height;

        #[cfg(feature = "profiler")]
        RENDER_NODE_COUNT.set(0);
        #[cfg(feature = "profiler")]
        let tree_start = Instant::now();

        let mut units = Vec::with_capacity(artboards.len());
        for (i, ab) in artboards.iter().enumerate() {
            let size_class = proj.breakpoints.classify(ab.width);
            let is_active = i == ab_idx;
            let content = self.render_subtree_for_artboard(
                &screen.root,
                &*app_theme,
                true,
                size_class,
                i,
                is_active,
            );
            let (px, py) = positions.get(i).copied().unwrap_or((0.0, 0.0));
            units.push(self.build_artboard_unit(
                idx,
                i,
                ab,
                size_class,
                is_active,
                multi,
                px,
                py,
                content,
                artboard_bg,
            ));
        }

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("canvas:render_tree", tree_start.elapsed());

        self.compose_viewport_units(units, total_w, total_h, pasteboard)
    }

    /// Builds one artboard on the canvas surface: floating header (name, dimensions,
    /// active SizeClass badge), optional device bezel chrome, bounded `"artboard"`
    /// frame, and edge/corner drag-resize handles (§1.10).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn build_artboard_unit(
        &self,
        screen_idx: usize,
        ab_idx: usize,
        ab: &Artboard,
        size_class: ResponsiveSizeClass,
        is_active: bool,
        multi: bool,
        pos_x: f32,
        pos_y: f32,
        content: View,
        artboard_bg: Color,
    ) -> View {
        let studio = ThemeContext::current_theme();
        let stc = studio.colors();
        let small = studio.text_style(TextTier::Caption);

        let badge_color = match size_class {
            ResponsiveSizeClass::Compact => stc.warning,
            ResponsiveSizeClass::Regular => stc.primary,
            ResponsiveSizeClass::Expanded => stc.secondary,
        };

        let header_text_color = if is_active && multi {
            stc.primary
        } else {
            stc.text_secondary
        };

        let dim_text = format!(
            "{} \u{00D7} {}",
            ab.width.round() as i32,
            ab.height.round() as i32
        );
        let size_badge = View::new()
            .style(
                Style::new()
                    .padding_vh(Space::Px(1.0), Space::Px(5.0))
                    .corner_radius(Radius::Px(3.0))
                    .background(badge_color.with_alpha(0.16)),
            )
            .child(
                label(size_class.label())
                    .font_size((small.size - 1.0).max(9.0))
                    .color(badge_color)
                    .weight(FontWeight::SemiBold)
                    .build(),
            );

        let header_move_down = Rc::clone(&self.artboard_move);
        let header_move_move = Rc::clone(&self.artboard_move);
        let header_move_up = Rc::clone(&self.artboard_move);
        let header_project = self.project.clone();
        let header_zoom = self.zoom.clone();
        let header_undo = Rc::clone(&self.undo);
        let header_active_ab = self.active_artboard.clone();
        let header_sel = self.selection.clone();

        let header = View::new()
            .key(format!("artboard-header-{ab_idx}"))
            .style(
                Style::new()
                    .absolute()
                    .left(0.0)
                    .top(-26.0)
                    .height(22.0)
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Xs)
                    .cursor(if multi {
                        CursorStyle::Grab
                    } else {
                        CursorStyle::Pointer
                    })
                    .z_index(14.0),
            )
            .children(vec![
                label(ab.name.clone())
                    .typography(small)
                    .color(header_text_color)
                    .weight(if is_active && multi {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Medium
                    })
                    .build(),
                label(dim_text)
                    .typography(small)
                    .color(stc.text_secondary)
                    .build(),
                size_badge,
            ])
            .on_pointer_down(move |e| {
                header_active_ab.set(ab_idx);
                header_sel.set(HashSet::new());
                if multi {
                    *header_move_down.borrow_mut() = Some(ArtboardMoveDrag {
                        artboard_idx: ab_idx,
                        screen_idx,
                        start_x: e.x,
                        start_y: e.y,
                        origin_x: pos_x,
                        origin_y: pos_y,
                        undo_pushed: false,
                    });
                    EventResult::ConsumeAndCapture
                } else {
                    EventResult::Consume
                }
            })
            .on_pointer_move(move |e| {
                let mut guard = header_move_move.borrow_mut();
                let Some(ref mut drag) = *guard else {
                    return EventResult::Propagate;
                };
                let zoom = header_zoom.get_untracked().max(0.1);
                let dx = (e.x - drag.start_x) / zoom;
                let dy = (e.y - drag.start_y) / zoom;
                if dx.abs() < 2.0 && dy.abs() < 2.0 && !drag.undo_pushed {
                    return EventResult::Consume;
                }
                if !drag.undo_pushed {
                    let snap = header_project.get_untracked();
                    header_undo.borrow_mut().push(snap);
                    drag.undo_pushed = true;
                }
                let new_x = (drag.origin_x + dx).round().clamp(-100_000.0, 100_000.0);
                let new_y = (drag.origin_y + dy).round().clamp(-100_000.0, 100_000.0);
                let ab_i = drag.artboard_idx;
                let sc_i = drag.screen_idx;
                header_project.update(|proj| {
                    proj.materialize_artboards(sc_i);
                    if let Some(a) = proj.artboards.get_mut(ab_i) {
                        a.position = Some([new_x, new_y]);
                    }
                });
                EventResult::Consume
            })
            .on_pointer_up(move |_| {
                if header_move_up.borrow_mut().take().is_some() {
                    EventResult::Consume
                } else {
                    EventResult::Propagate
                }
            });

        let border_color = if is_active && multi {
            SELECTION_COLOR.with_alpha(0.75)
        } else {
            Color::hex(0x808080).with_alpha(0.2)
        };
        let border_width = if is_active && multi { 1.5 } else { 1.0 };

        let artboard_key = if is_active {
            "artboard".to_string()
        } else {
            format!("artboard-{ab_idx}")
        };

        let ab_style = Style::new()
            .width(ab.width)
            .height(ab.height)
            .background(artboard_bg)
            .corner_radius(Radius::Px(if ab.show_bezel { 24.0 } else { 12.0 }))
            .border(border_width, border_color)
            .overflow(Overflow::Hidden)
            .column()
            .gap(Space::Px(0.0));
        let artboard_frame = View::new().key(artboard_key).style(ab_style).child(content);

        let mut layers = Vec::with_capacity(6);
        if ab.show_bezel {
            let bezel_pad = 10.0;
            let mut bezel_children = Vec::new();
            if ab.width < 520.0 && ab.height > ab.width {
                // Subtle phone dynamic-island pill along top edge of bezel
                bezel_children.push(
                    View::new().style(
                        Style::new()
                            .absolute()
                            .left((ab.width + bezel_pad * 2.0 - 76.0) / 2.0)
                            .top(16.0)
                            .width(76.0)
                            .height(14.0)
                            .corner_radius(Radius::Px(7.0))
                            .background(Color::hex(0x111317).with_alpha(0.85))
                            .pointer_events_none(),
                    ),
                );
            }
            layers.push(
                View::new()
                    .key(format!("artboard-bezel-{ab_idx}"))
                    .style(
                        Style::new()
                            .absolute()
                            .left(-bezel_pad)
                            .top(-bezel_pad)
                            .width(ab.width + bezel_pad * 2.0)
                            .height(ab.height + bezel_pad * 2.0)
                            .corner_radius(Radius::Px(32.0))
                            .background(Color::hex(0x1B1D22))
                            .border(2.0, Color::hex(0x3A3F4B))
                            .pointer_events_none(),
                    )
                    .children(bezel_children),
            );
        }

        layers.push(artboard_frame);
        layers.push(header);
        layers.push(self.build_artboard_resize_handle(
            screen_idx,
            ab_idx,
            ab.width,
            ab.height,
            ArtboardResizeKind::Right,
        ));
        layers.push(self.build_artboard_resize_handle(
            screen_idx,
            ab_idx,
            ab.width,
            ab.height,
            ArtboardResizeKind::Bottom,
        ));
        layers.push(self.build_artboard_resize_handle(
            screen_idx,
            ab_idx,
            ab.width,
            ab.height,
            ArtboardResizeKind::Corner,
        ));

        let mut unit_style = Style::new().width(ab.width).height(ab.height);
        if multi || pos_x.abs() > f32::EPSILON || pos_y.abs() > f32::EPSILON {
            unit_style = unit_style.absolute().left(pos_x).top(pos_y);
        }
        View::new()
            .key(format!("artboard-unit-{ab_idx}"))
            .style(unit_style)
            .children(layers)
    }

    /// Builds a draggable edge or corner resize handle for an artboard (§1.10).
    /// Snaps within 8px to device presets and project breakpoint thresholds.
    #[inline(never)]
    fn build_artboard_resize_handle(
        &self,
        screen_idx: usize,
        ab_idx: usize,
        ab_w: f32,
        ab_h: f32,
        kind: ArtboardResizeKind,
    ) -> View {
        let (key, style) = match kind {
            ArtboardResizeKind::Right => (
                format!("artboard-resize-r-{ab_idx}"),
                Style::new()
                    .absolute()
                    .left(ab_w - 2.0)
                    .top(0.0)
                    .width(8.0)
                    .height(ab_h)
                    .cursor(CursorStyle::EwResize)
                    .z_index(12.0),
            ),
            ArtboardResizeKind::Bottom => (
                format!("artboard-resize-b-{ab_idx}"),
                Style::new()
                    .absolute()
                    .left(0.0)
                    .top(ab_h - 2.0)
                    .width(ab_w)
                    .height(8.0)
                    .cursor(CursorStyle::NsResize)
                    .z_index(12.0),
            ),
            ArtboardResizeKind::Corner => (
                format!("artboard-resize-br-{ab_idx}"),
                Style::new()
                    .absolute()
                    .left(ab_w - 4.0)
                    .top(ab_h - 4.0)
                    .width(12.0)
                    .height(12.0)
                    .corner_radius(Radius::Px(3.0))
                    .cursor(CursorStyle::NwseResize)
                    .z_index(13.0),
            ),
        };

        let drag_down = Rc::clone(&self.artboard_resize);
        let drag_move = Rc::clone(&self.artboard_resize);
        let drag_up = Rc::clone(&self.artboard_resize);
        let project_move = self.project.clone();
        let zoom_move = self.zoom.clone();
        let undo_move = Rc::clone(&self.undo);
        let active_ab_down = self.active_artboard.clone();
        let snap_move = self.snap_guide_label.clone();
        let snap_up = self.snap_guide_label.clone();

        View::new()
            .key(key)
            .style(style)
            .hover_style(StyleOverride::new().background(SELECTION_COLOR.with_alpha(0.28)))
            .on_pointer_down(move |e| {
                active_ab_down.set(ab_idx);
                *drag_down.borrow_mut() = Some(ArtboardResizeDrag {
                    kind,
                    artboard_idx: ab_idx,
                    screen_idx,
                    start_x: e.x,
                    start_y: e.y,
                    start_w: ab_w,
                    start_h: ab_h,
                    undo_pushed: false,
                });
                EventResult::ConsumeAndCapture
            })
            .on_pointer_move(move |e| {
                let mut guard = drag_move.borrow_mut();
                let Some(ref mut drag) = *guard else {
                    return EventResult::Propagate;
                };
                let zoom = zoom_move.get_untracked().max(0.1);
                let dx = (e.x - drag.start_x) / zoom;
                let dy = (e.y - drag.start_y) / zoom;
                if dx.abs() < 0.5 && dy.abs() < 0.5 && !drag.undo_pushed {
                    return EventResult::Consume;
                }
                if !drag.undo_pushed {
                    let snapshot = project_move.get_untracked();
                    undo_move.borrow_mut().push(snapshot);
                    drag.undo_pushed = true;
                }
                const SNAP_THRESHOLD: f32 = 8.0;
                const MIN_DRAG_DIM: f32 = 160.0;
                let max_dim = crate::validation::SCREEN_SIZE.max;

                let (raw_w, raw_h) = match drag.kind {
                    ArtboardResizeKind::Right => (
                        (drag.start_w + dx).clamp(MIN_DRAG_DIM, max_dim),
                        drag.start_h,
                    ),
                    ArtboardResizeKind::Bottom => (
                        drag.start_w,
                        (drag.start_h + dy).clamp(MIN_DRAG_DIM, max_dim),
                    ),
                    ArtboardResizeKind::Corner => (
                        (drag.start_w + dx).clamp(MIN_DRAG_DIM, max_dim),
                        (drag.start_h + dy).clamp(MIN_DRAG_DIM, max_dim),
                    ),
                };

                let (new_w, new_h, guide_text) = {
                    let proj = project_move.get_untracked();
                    let (sw, w_snap) = if matches!(
                        drag.kind,
                        ArtboardResizeKind::Right | ArtboardResizeKind::Corner
                    ) {
                        proj.snap_artboard_width(raw_w, SNAP_THRESHOLD)
                    } else {
                        (raw_w, None)
                    };
                    let (sh, h_snap) = if matches!(
                        drag.kind,
                        ArtboardResizeKind::Bottom | ArtboardResizeKind::Corner
                    ) {
                        proj.snap_artboard_height(raw_h, SNAP_THRESHOLD)
                    } else {
                        (raw_h, None)
                    };
                    let sw = sw.clamp(MIN_DRAG_DIM, max_dim);
                    let sh = sh.clamp(MIN_DRAG_DIM, max_dim);
                    let cls = proj.breakpoints.classify(sw);
                    let snap_part = w_snap.or(h_snap);
                    let text = match snap_part {
                        Some(lbl) => format!(
                            "{} \u{00D7} {} \u{00B7} {} \u{00B7} Snap: {lbl}",
                            sw.round() as i32,
                            sh.round() as i32,
                            cls.label()
                        ),
                        None => format!(
                            "{} \u{00D7} {} \u{00B7} {}",
                            sw.round() as i32,
                            sh.round() as i32,
                            cls.label()
                        ),
                    };
                    (sw, sh, text)
                };

                snap_move.set(Some(guide_text));
                let ab_i = drag.artboard_idx;
                let sc_i = drag.screen_idx;
                project_move.update(|proj| {
                    if proj.artboards.is_empty() {
                        if let Some(s) = proj.screens.get_mut(sc_i) {
                            s.width = new_w;
                            s.height = new_h;
                        }
                    } else {
                        if let Some(a) = proj.artboards.get_mut(ab_i) {
                            a.width = new_w;
                            a.height = new_h;
                        }
                        if ab_i == 0
                            && let Some(s) = proj.screens.get_mut(sc_i)
                        {
                            s.width = new_w;
                            s.height = new_h;
                        }
                    }
                });
                EventResult::Consume
            })
            .on_pointer_up(move |_| {
                snap_up.set(None);
                if drag_up.borrow_mut().take().is_some() {
                    EventResult::Consume
                } else {
                    EventResult::Propagate
                }
            })
    }

    /// Composites an overlay screen's editable content over a dimmed, read-only
    /// rendering of the underlying screen plus presentation chrome and
    /// draggable bounds resize handles (§1.14).
    fn compose_overlay_artboard_content(
        &self,
        proj: &Project,
        screen_idx: usize,
        screen: &Screen,
        overlay_content: View,
        app_theme: &dyn Theme,
        scheme: ColorScheme,
    ) -> View {
        let sw = screen.width;
        let sh = screen.height;
        let surface_bg = app_theme.colors().surface;
        let border_col = app_theme.colors().border;

        // Layer z-indices within the artboard stage. Built-in widgets in the
        // underlying screen can use z up to 10.0 (scrollbars at 10, table
        // headers at 5, gel shines at 2), and the z-banded compositor paints
        // same-z text after same-z quads — so scrim and chrome must sit
        // strictly above 10.0 to occlude underlying screen text and widgets.
        const OVERLAY_SCRIM_Z: f32 = 20.0;
        const OVERLAY_CHROME_Z: f32 = 30.0;

        let mut layers: Vec<View> = Vec::with_capacity(4);

        // 1. Dimmed, read-only underlying screen for visual context.
        // Classify against the overlay artboard width `sw` so responsive
        // overrides on the underlying screen match the stage it renders inside.
        let underneath_view = if let Some(u_idx) = proj.resolve_preview_underneath(screen_idx) {
            render_screen_with_theme_at_class(
                proj,
                u_idx,
                app_theme,
                scheme,
                proj.breakpoints.classify(sw),
            )
        } else {
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .background(app_theme.colors().background),
            )
        };
        let mut underneath_style = Style::new()
            .absolute()
            .left(0.0)
            .top(0.0)
            .width(sw)
            .height(sh)
            .subtree_opacity(0.45)
            .overflow(Overflow::Hidden);
        underneath_style.inert = true;
        layers.push(
            View::new()
                .key("overlay-underneath")
                .style(underneath_style)
                .child(underneath_view),
        );

        // 2. Backdrop scrim — clicking outside the overlay card clears widget
        // selection so the Inspector shows the overlay Screen's Presentation settings.
        let scrim_alpha = screen.presentation.backdrop_scrim_alpha();
        let selection_for_scrim = self.selection.clone();
        layers.push(
            View::new()
                .key("overlay-scrim")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width(sw)
                        .height(sh)
                        .z_index(OVERLAY_SCRIM_Z)
                        .background(Color::BLACK.with_alpha(scrim_alpha)),
                )
                .on_click_event(move |_| {
                    selection_for_scrim.update(|s| s.clear());
                    EventResult::Consume
                }),
        );

        // 3. Editable overlay chrome positioned according to ScreenPresentation.
        let chrome = match &screen.presentation {
            ScreenPresentation::Modal {
                max_width,
                max_height,
            } => {
                let card_w = max_width
                    .map(|w| w.clamp(120.0, sw))
                    .unwrap_or_else(|| (sw - 48.0).clamp(160.0, 420.0).min(sw));
                let card_h = max_height.map(|h| h.clamp(80.0, sh));
                let start_h = card_h.unwrap_or_else(|| (sh * 0.55).clamp(120.0, sh));

                let mut card_style = Style::new()
                    .column()
                    .width(card_w)
                    .max_width(sw)
                    .max_height(card_h.unwrap_or((sh - 48.0).max(80.0)))
                    .background(surface_bg)
                    .corner_radius(Radius::Px(12.0))
                    .border(1.0, border_col)
                    .overflow(Overflow::Hidden);
                if let Some(h) = card_h {
                    card_style = card_style.height(h);
                }

                let w_handle = self.build_overlay_resize_handle(
                    "overlay-resize-modal-w",
                    OverlayResizeKind::ModalWidth,
                    screen_idx,
                    card_w,
                    sw,
                    sh,
                    true,
                );
                let h_handle = self.build_overlay_resize_handle(
                    "overlay-resize-modal-h",
                    OverlayResizeKind::ModalHeight,
                    screen_idx,
                    start_h,
                    sw,
                    sh,
                    false,
                );

                let card = View::new()
                    .key("overlay-chrome")
                    .style(card_style)
                    .children(vec![overlay_content, w_handle, h_handle]);

                View::new()
                    .key("overlay-modal-host")
                    .style(
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .width(sw)
                            .height(sh)
                            .z_index(OVERLAY_CHROME_Z)
                            .center()
                            .pointer_events_none(),
                    )
                    .child(card.with_style(|s| s.pointer_events(true)))
            }

            ScreenPresentation::Sheet { detent, grabber } => {
                let sheet_h = detent
                    .map(|d| d.resolve(sh))
                    .unwrap_or(0.5 * sh)
                    .clamp(80.0, sh);
                let top_handle = self.build_overlay_resize_handle(
                    "overlay-resize-sheet-h",
                    OverlayResizeKind::SheetHeight,
                    screen_idx,
                    sheet_h,
                    sw,
                    sh,
                    false,
                );

                let mut sheet_children = Vec::with_capacity(3);
                if *grabber {
                    let pill = View::new().style(
                        Style::new()
                            .width(36.0)
                            .height(4.0)
                            .corner_radius(Radius::Px(2.0))
                            .background(border_col),
                    );
                    let grabber_bar = View::new()
                        .key("overlay-sheet-grabber")
                        .style(
                            Style::new()
                                .width_percent(100.0)
                                .height(20.0)
                                .flex_shrink(0.0)
                                .center()
                                .pointer_events_none(),
                        )
                        .child(pill);
                    sheet_children.push(grabber_bar);
                }
                sheet_children.push(
                    View::new()
                        .style(
                            Style::new()
                                .column()
                                .width_percent(100.0)
                                .flex_grow(1.0)
                                .min_height(0.0),
                        )
                        .child(overlay_content),
                );
                sheet_children.push(top_handle);

                let sheet_style = Style::new()
                    .absolute()
                    .left(0.0)
                    .top((sh - sheet_h).max(0.0))
                    .width(sw)
                    .height(sheet_h)
                    .z_index(OVERLAY_CHROME_Z)
                    .column()
                    .background(surface_bg)
                    .corner_radii([
                        Radius::Px(14.0),
                        Radius::Px(14.0),
                        Radius::None,
                        Radius::None,
                    ])
                    .border(1.0, border_col)
                    .overflow(Overflow::Hidden);

                View::new()
                    .key("overlay-chrome")
                    .style(sheet_style)
                    .children(sheet_children)
            }

            ScreenPresentation::Drawer { edge, size } => {
                let axis_len = if edge.is_horizontal() { sw } else { sh };
                let clamped = size.clamp(120.0, axis_len);
                let (x, y, w, h) = match edge {
                    DrawerEdgeKind::Leading => (0.0, 0.0, clamped, sh),
                    DrawerEdgeKind::Trailing => ((sw - clamped).max(0.0), 0.0, clamped, sh),
                    DrawerEdgeKind::Top => (0.0, 0.0, sw, clamped),
                    DrawerEdgeKind::Bottom => (0.0, (sh - clamped).max(0.0), sw, clamped),
                };
                let handle = self.build_overlay_resize_handle(
                    "overlay-resize-drawer-size",
                    OverlayResizeKind::DrawerSize(*edge),
                    screen_idx,
                    clamped,
                    sw,
                    sh,
                    edge.is_horizontal(),
                );
                View::new()
                    .key("overlay-chrome")
                    .style(
                        Style::new()
                            .absolute()
                            .left(x)
                            .top(y)
                            .width(w)
                            .height(h)
                            .z_index(OVERLAY_CHROME_Z)
                            .column()
                            .background(surface_bg)
                            .border(1.0, border_col)
                            .overflow(Overflow::Hidden),
                    )
                    .children(vec![overlay_content, handle])
            }

            ScreenPresentation::Fullscreen | ScreenPresentation::Replace => View::new()
                .key("overlay-chrome")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width(sw)
                        .height(sh)
                        .z_index(OVERLAY_CHROME_Z)
                        .column()
                        .overflow(Overflow::Hidden),
                )
                .child(overlay_content),
        };
        layers.push(chrome);

        View::new()
            .key("overlay-artboard-stage")
            .style(Style::new().width(sw).height(sh).overflow(Overflow::Hidden))
            .children(layers)
    }

    /// Builds a draggable edge resize handle for Modal, Sheet, or Drawer bounds (§1.14).
    #[allow(clippy::too_many_arguments)]
    fn build_overlay_resize_handle(
        &self,
        key: &'static str,
        kind: OverlayResizeKind,
        screen_idx: usize,
        start_value: f32,
        screen_w: f32,
        screen_h: f32,
        vertical_bar: bool,
    ) -> View {
        let cursor = if vertical_bar {
            CursorStyle::EwResize
        } else {
            CursorStyle::NsResize
        };
        let handle_style = match kind {
            OverlayResizeKind::ModalWidth
            | OverlayResizeKind::DrawerSize(DrawerEdgeKind::Leading) => Style::new()
                .absolute()
                .right(0.0)
                .top(0.0)
                .width(8.0)
                .height_percent(100.0)
                .center()
                .cursor(cursor),
            OverlayResizeKind::DrawerSize(DrawerEdgeKind::Trailing) => Style::new()
                .absolute()
                .left(0.0)
                .top(0.0)
                .width(8.0)
                .height_percent(100.0)
                .center()
                .cursor(cursor),
            OverlayResizeKind::ModalHeight | OverlayResizeKind::DrawerSize(DrawerEdgeKind::Top) => {
                Style::new()
                    .absolute()
                    .left(0.0)
                    .bottom(0.0)
                    .width_percent(100.0)
                    .height(8.0)
                    .center()
                    .cursor(cursor)
            }
            OverlayResizeKind::SheetHeight
            | OverlayResizeKind::DrawerSize(DrawerEdgeKind::Bottom) => Style::new()
                .absolute()
                .left(0.0)
                .top(0.0)
                .width_percent(100.0)
                .height(8.0)
                .center()
                .cursor(cursor),
        }
        .z_index(15.0);

        let indicator = View::new().style(if vertical_bar {
            Style::new()
                .width(3.0)
                .height(28.0)
                .corner_radius(Radius::Px(1.5))
                .background(SELECTION_COLOR.with_alpha(0.55))
                .pointer_events_none()
        } else {
            Style::new()
                .width(28.0)
                .height(3.0)
                .corner_radius(Radius::Px(1.5))
                .background(SELECTION_COLOR.with_alpha(0.55))
                .pointer_events_none()
        });

        let drag_state = Rc::clone(&self.overlay_resize);
        let drag_move = Rc::clone(&self.overlay_resize);
        let drag_up = Rc::clone(&self.overlay_resize);
        let project_move = self.project.clone();
        let zoom_move = self.zoom.clone();
        let undo_move = Rc::clone(&self.undo);

        View::new()
            .key(key)
            .style(handle_style)
            .hover_style(StyleOverride::new().background(SELECTION_COLOR.with_alpha(0.18)))
            .child(indicator)
            .on_pointer_down(move |e| {
                *drag_state.borrow_mut() = Some(OverlayResizeDrag {
                    kind,
                    screen_idx,
                    start_x: e.x,
                    start_y: e.y,
                    start_value,
                    screen_w,
                    screen_h,
                    undo_pushed: false,
                });
                EventResult::ConsumeAndCapture
            })
            .on_pointer_move(move |e| {
                let mut guard = drag_move.borrow_mut();
                let Some(ref mut drag) = *guard else {
                    return EventResult::Propagate;
                };
                let zoom = zoom_move.get_untracked().max(0.1);
                let dx = (e.x - drag.start_x) / zoom;
                let dy = (e.y - drag.start_y) / zoom;
                if dx.abs() < 0.5 && dy.abs() < 0.5 {
                    return EventResult::Consume;
                }
                if !drag.undo_pushed {
                    let snapshot = project_move.get_untracked();
                    undo_move.borrow_mut().push(snapshot);
                    drag.undo_pushed = true;
                }
                let s_idx = drag.screen_idx;
                let sw = drag.screen_w;
                let sh = drag.screen_h;
                let start_val = drag.start_value;
                let drag_kind = drag.kind;
                project_move.update(|proj| {
                    let Some(s) = proj.screens.get_mut(s_idx) else {
                        return;
                    };
                    match (&mut s.presentation, drag_kind) {
                        (
                            ScreenPresentation::Modal { max_width, .. },
                            OverlayResizeKind::ModalWidth,
                        ) => {
                            let new_w = (start_val + dx * 2.0).round().clamp(120.0, sw);
                            *max_width = Some(new_w);
                        }
                        (
                            ScreenPresentation::Modal { max_height, .. },
                            OverlayResizeKind::ModalHeight,
                        ) => {
                            let new_h = (start_val + dy * 2.0).round().clamp(80.0, sh);
                            *max_height = Some(new_h);
                        }
                        (
                            ScreenPresentation::Sheet { detent, .. },
                            OverlayResizeKind::SheetHeight,
                        ) => {
                            let new_h = (start_val - dy).round().clamp(80.0, sh);
                            *detent = match *detent {
                                Some(SheetDetent::Height(_)) => Some(SheetDetent::Height(new_h)),
                                _ => {
                                    let frac = ((new_h / sh.max(1.0)) * 100.0).round() / 100.0;
                                    Some(SheetDetent::Fraction(frac.clamp(0.1, 0.98)))
                                }
                            };
                        }
                        (
                            ScreenPresentation::Drawer { size, .. },
                            OverlayResizeKind::DrawerSize(edge),
                        ) => {
                            let delta = match edge {
                                DrawerEdgeKind::Leading => dx,
                                DrawerEdgeKind::Trailing => -dx,
                                DrawerEdgeKind::Top => dy,
                                DrawerEdgeKind::Bottom => -dy,
                            };
                            let max_axis = if edge.is_horizontal() { sw } else { sh };
                            *size = (start_val + delta).round().clamp(120.0, max_axis);
                        }
                        _ => {}
                    }
                });
                EventResult::Consume
            })
            .on_pointer_up(move |_| {
                if drag_up.borrow_mut().take().is_some() {
                    EventResult::Consume
                } else {
                    EventResult::Propagate
                }
            })
    }

    /// Builds the canvas view for the given design root inside a bounded artboard.
    pub fn build(
        &self,
        root: &WidgetNode,
        screen_width: f32,
        screen_height: f32,
        app_theme: &dyn Theme,
    ) -> View {
        let artboard_bg = app_theme.colors().background;

        // Pasteboard: follows the user's Canvas Background preference, falling back
        // to a darkened variant of the artboard background so the screen stands out.
        let default_pasteboard = Color::srgb(
            artboard_bg.r * 0.65,
            artboard_bg.g * 0.65,
            artboard_bg.b * 0.65,
        );
        let pasteboard = match self.canvas_background.get() {
            CanvasBackground::ThemeDefault => default_pasteboard,
            CanvasBackground::SystemWindow => ThemeContext::current_theme().colors().background,
            CanvasBackground::Custom(hex) => parse_hex_color(&hex).unwrap_or(default_pasteboard),
        };

        // Render the design tree with selection wrappers, using the app theme.
        // Kept out of `compose_viewport` so the viewport/context-menu frame is
        // not live on the stack while widgets are built.
        #[cfg(feature = "profiler")]
        RENDER_NODE_COUNT.set(0);
        #[cfg(feature = "profiler")]
        let tree_start = Instant::now();

        let content = self.render_subtree_for_artboard(
            root,
            app_theme,
            true,
            self.project
                .get_untracked()
                .breakpoints
                .classify(screen_width),
            0,
            true,
        );

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("canvas:render_tree", tree_start.elapsed());

        self.compose_viewport(
            content,
            screen_width,
            screen_height,
            artboard_bg,
            pasteboard,
        )
    }

    #[inline(never)]
    fn compose_viewport(
        &self,
        content: View,
        screen_width: f32,
        screen_height: f32,
        artboard_bg: Color,
        pasteboard: Color,
    ) -> View {
        let artboard = build_artboard(content, screen_width, screen_height, artboard_bg);
        self.compose_viewport_units(vec![artboard], screen_width, screen_height, pasteboard)
    }

    #[inline(never)]
    fn compose_viewport_units(
        &self,
        units: Vec<View>,
        bounds_width: f32,
        bounds_height: f32,
        pasteboard: Color,
    ) -> View {
        let zoom = self.zoom.get();
        let pan_x = self.pan_x.get();
        let pan_y = self.pan_y.get();

        // Compose: artboard(s), marquee, zoom transform, scroll/pan, context menu
        #[cfg(feature = "profiler")]
        let compose_start = Instant::now();

        let marquee_overlay = self.build_marquee_overlay();

        // Canvas surface (panned + zoomed)
        // Use absolute positioning for pan so hit testing moves with the content.
        // When panning (Space held or Pan tool active), disable hit testing on the
        // entire surface so pointer events fall through to the viewport handler
        // instead of being consumed by individual widget click handlers.
        let space_held = self.space_held.get();
        let pan_tool = self.tool_mode.get() == ToolMode::Pan;
        let panning = space_held || pan_tool;
        let surface = build_canvas_surface_units(units, pan_x, pan_y, zoom, panning);
        let ctx_registration = self.build_context_menu_registration();

        // Canvas viewport (clips to bounds, handles pan/zoom + marquee events)
        let viewport_cursor = if self.pan_dragging.get() {
            CursorStyle::Grabbing
        } else if panning {
            CursorStyle::Grab
        } else {
            CursorStyle::Default
        };

        let mut vp_children = vec![surface, marquee_overlay];
        if let Some(switcher) = self.build_state_switcher_bar() {
            vp_children.push(switcher);
        }
        if let Some(guide) = self.build_snap_guide_overlay() {
            vp_children.push(guide);
        } else if let Some(focus_hud) = self.build_focus_hud_overlay() {
            vp_children.push(focus_hud);
        }
        if let Some(drop_overlay) = self.build_file_drop_overlay() {
            vp_children.push(drop_overlay);
        }

        let composed = View::new()
            .key("canvas-viewport")
            .user_data(ctx_registration)
            .style(
                Style::new()
                    .width_fill()
                    .flex_grow(1.0)
                    .overflow(Overflow::Hidden)
                    .background(pasteboard)
                    .cursor(viewport_cursor),
            )
            .children(vp_children);
        let composed = self.attach_viewport_handlers(composed, bounds_width, bounds_height);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("canvas:compose", compose_start.elapsed());

        composed
    }

    /// Floating step-through HUD anchored at bottom-center while the keyboard
    /// navigation overlay is active.
    #[inline(never)]
    fn build_focus_hud_overlay(&self) -> Option<View> {
        if !self.focus_overlay.get() {
            return None;
        }
        let proj = self.project.get();
        let screen_idx = self.active_screen.get();
        let screen = proj.screens.get(screen_idx)?;
        let size_class = if screen.is_overlay() {
            proj.breakpoints.classify(screen.width)
        } else {
            let artboards = proj.effective_artboards(screen_idx);
            let ab_idx = self
                .active_artboard
                .get()
                .min(artboards.len().saturating_sub(1));
            let w = artboards.get(ab_idx).map_or(screen.width, |a| a.width);
            proj.breakpoints.classify(w)
        };
        let active_states = self.active_states.get();
        let map =
            crate::focus_overlay::analyze_screen_focus(&proj, screen, size_class, &active_states);
        let sel = self.selection.get();
        let selected_node_id = if sel.len() == 1 {
            sel.iter().next().cloned()
        } else {
            None
        };
        let backtrack_count = self.focus_backtracks.get();
        let theme = ThemeContext::current_theme();

        let selected_announcement = selected_node_id.as_deref().and_then(|nid| {
            if let Some(stop) = map.stops.iter().find(|s| s.node_id == nid) {
                return Some(stop.announcement.clone());
            }
            let node = screen.root.find_node(nid)?;
            let eff_widget = node.effective_widget(size_class);
            let eff_style = node.effective_style(size_class);
            let adj = screen.root.find_parent_of(nid).and_then(|(parent, ci)| {
                crate::a11y_audit::infer_adjacent_label(&parent.children, ci)
            });
            let shortcut = proj.auto_shortcut_hint_for_node(node);
            Some(crate::a11y_audit::synthesize_announcement(
                node,
                &eff_widget,
                &eff_style,
                shortcut.as_deref(),
                None,
                adj.as_deref(),
            ))
        });

        let prev_canvas = self.clone();
        let next_canvas = self.clone();
        let bt_canvas = self.clone();
        let close_canvas = self.clone();
        let on_report = self.on_open_audit_report.clone().map(|cb| {
            let b: Box<dyn Fn() + 'static> = Box::new(move || cb());
            b
        });
        Some(crate::focus_overlay::build_focus_hud(
            crate::focus_overlay::FocusHudProps {
                map: &map,
                selected_node_id: selected_node_id.as_deref(),
                selected_announcement,
                backtrack_count,
                on_prev: Box::new(move || prev_canvas.step_focus_stop(true)),
                on_next: Box::new(move || next_canvas.step_focus_stop(false)),
                on_jump_backtrack: Some(Box::new(move || bt_canvas.jump_to_next_backtrack())),
                on_open_audit_report: on_report,
                on_close: Box::new(move || close_canvas.set_focus_overlay(false)),
            },
            &*theme,
        ))
    }

    /// Toggles the canvas keyboard navigation / Tab-order overlay.
    pub fn toggle_focus_overlay(&self) {
        let next = !self.focus_overlay.get_untracked();
        self.set_focus_overlay(next);
    }

    /// Sets whether the canvas keyboard navigation overlay is active.
    pub fn set_focus_overlay(&self, enabled: bool) {
        if self.focus_overlay.get_untracked() != enabled {
            self.focus_overlay.set(enabled);
        }
        if !enabled && self.focus_backtracks.get_untracked() != 0 {
            self.focus_backtracks.set(0);
        }
    }

    /// Steps selection forward (`reverse == false`) or backward (`reverse == true`)
    /// along the active screen's Tab order while wrapping at the ends.
    pub fn step_focus_stop(&self, reverse: bool) {
        let proj = self.project.get_untracked();
        let screen_idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(screen_idx) else {
            return;
        };
        let size_class = if screen.is_overlay() {
            proj.breakpoints.classify(screen.width)
        } else {
            let artboards = proj.effective_artboards(screen_idx);
            let ab_idx = self
                .active_artboard
                .get_untracked()
                .min(artboards.len().saturating_sub(1));
            let w = artboards.get(ab_idx).map_or(screen.width, |a| a.width);
            proj.breakpoints.classify(w)
        };
        let active_states = self.active_states.get_untracked();
        let map =
            crate::focus_overlay::analyze_screen_focus(&proj, screen, size_class, &active_states);
        if map.stops.is_empty() {
            return;
        }
        let sel = self.selection.get_untracked();
        let current_idx = if sel.len() == 1 {
            sel.iter()
                .next()
                .and_then(|id| map.stops.iter().position(|s| s.node_id == *id))
        } else {
            None
        };
        let len = map.stops.len();
        let next_idx = match (current_idx, reverse) {
            (None, false) => 0,
            (None, true) => len - 1,
            (Some(i), false) => (i + 1) % len,
            (Some(i), true) => (i + len - 1) % len,
        };
        let target_id = map.stops[next_idx].node_id.clone();
        self.selection.update(|s| {
            s.clear();
            s.insert(target_id.clone());
        });
        self.ensure_node_in_view(&target_id);
    }

    /// Selects and scrolls into view the next reading-order backtrack stop on
    /// the active artboard, cycling through all detected backtracks.
    pub fn jump_to_next_backtrack(&self) {
        let backtrack_targets: Vec<String> = {
            let cache = self.focus_overlay_cache.borrow();
            let Some(snapshot) = cache.as_ref() else {
                return;
            };
            let Some(active_ab) = snapshot.artboards.iter().find(|ab| ab.is_active) else {
                return;
            };
            active_ab
                .stops
                .windows(2)
                .filter(|pair| {
                    crate::focus_overlay::is_reading_order_backtrack(pair[0].rect, pair[1].rect)
                })
                .map(|pair| pair[1].node_id.clone())
                .collect()
        };
        if backtrack_targets.is_empty() {
            return;
        }
        let sel = self.selection.get_untracked();
        let current = if sel.len() == 1 {
            sel.iter()
                .next()
                .and_then(|id| backtrack_targets.iter().position(|t| t == id))
        } else {
            None
        };
        let next = match current {
            Some(i) => (i + 1) % backtrack_targets.len(),
            None => 0,
        };
        let target_id = backtrack_targets[next].clone();
        self.selection.update(|s| {
            s.clear();
            s.insert(target_id.clone());
        });
        self.ensure_node_in_view(&target_id);
    }

    /// Pans the canvas viewport if `node_id`'s cached viewport-local bounds sit
    /// outside the comfortable visible region (leaving room for the bottom HUD).
    fn ensure_node_in_view(&self, node_id: &str) {
        let Some(rect) = self.last_node_bounds.borrow().get(node_id).copied() else {
            return;
        };
        let [vw, vh] = self.viewport_size.get_untracked();
        if vw <= 1.0 || vh <= 1.0 {
            return;
        }
        let margin_x = 32.0_f32.min(vw * 0.15);
        let margin_top = 32.0_f32.min(vh * 0.15);
        let margin_bottom = 72.0_f32.min(vh * 0.25);
        let in_x = rect.x >= margin_x && rect.x + rect.width <= vw - margin_x;
        let in_y = rect.y >= margin_top && rect.y + rect.height <= vh - margin_bottom;
        if in_x && in_y {
            return;
        }
        let cx = rect.x + rect.width * 0.5;
        let cy = rect.y + rect.height * 0.5;
        let target_cx = vw * 0.5;
        let target_cy = (vh - margin_bottom + margin_top) * 0.5;
        if !in_x {
            let px = self.pan_x.get_untracked();
            self.pan_x.set(px + (target_cx - cx));
        }
        if !in_y {
            let py = self.pan_y.get_untracked();
            self.pan_y.set(py + (target_cy - cy));
        }
    }

    /// Floating pill shown at bottom-center while drag-resizing an artboard (§1.10).
    #[inline(never)]
    fn build_snap_guide_overlay(&self) -> Option<View> {
        let text = self.snap_guide_label.get()?;
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        Some(
            View::new()
                .key("canvas-snap-guide")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .bottom(16.0)
                        .width_percent(100.0)
                        .row()
                        .justify(JustifyContent::Center)
                        .pointer_events_none()
                        .z_index(115.0),
                )
                .child(
                    View::new()
                        .style(
                            Style::new()
                                .background(tc.surface_elevated)
                                .border(1.0, tc.primary)
                                .corner_radius(Radius::Md)
                                .padding_vh(Space::Px(5.0), Space::Px(12.0)),
                        )
                        .child(
                            label(text)
                                .typography(theme.text_style(TextTier::Caption))
                                .color(tc.text)
                                .weight(FontWeight::SemiBold)
                                .build(),
                        ),
                ),
        )
    }

    /// Floating translucent banner shown over the canvas while the user drags
    /// an image file from the OS file manager onto the window (§2.1).
    #[inline(never)]
    fn build_file_drop_overlay(&self) -> Option<View> {
        let filename = self.file_drop_hover.get()?;
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let pill = View::new()
            .style(
                Style::new()
                    .background(tc.surface_elevated)
                    .border(2.0, tc.primary)
                    .corner_radius(Radius::Lg)
                    .padding_vh(Space::Px(14.0), Space::Px(22.0))
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .pointer_events(false),
            )
            .children(vec![
                widgets::icon(widgets::IconSource::Svg(lumina_ui::icons::UPLOAD_SVG))
                    .size(20.0)
                    .color(tc.primary)
                    .build(),
                label(format!("Drop image to add to canvas: {filename}"))
                    .typography(theme.text_style(TextTier::Subheading))
                    .color(tc.text)
                    .build(),
            ]);

        Some(
            View::new()
                .key("canvas-file-drop-overlay")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width_percent(100.0)
                        .height_percent(100.0)
                        .background(tc.primary.with_alpha(0.08))
                        .border(2.0, tc.primary.with_alpha(0.75))
                        .justify(JustifyContent::Center)
                        .align(AlignItems::Center)
                        .z_index(120.0)
                        .pointer_events(false),
                )
                .child(pill),
        )
    }

    /// Floating segmented state switcher pill anchored at top-center of the
    /// canvas viewport whenever the selected widget has named states or lives
    /// inside an active state variant (§1.16).
    #[inline(never)]
    fn build_state_switcher_bar(&self) -> Option<View> {
        let sel = self.selection.get();
        if sel.len() != 1 {
            return None;
        }
        let selected_id = sel.iter().next()?;
        let proj = self.project.get();
        let idx = self.active_screen.get();
        let screen = proj.screens.get(idx)?;
        let active_states = self.active_states.get();

        let (owner, active_name): (&WidgetNode, Option<String>) = if let Some(node) =
            screen.root.find_node(selected_id)
            && node.has_states()
        {
            (node, active_states.get(&node.id.0).cloned())
        } else if let Some((owner, state_name)) = screen.root.find_state_owner(selected_id) {
            (owner, Some(state_name.to_string()))
        } else {
            return None;
        };

        if !owner.has_states() {
            return None;
        }

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let owner_id = owner.id.0.clone();
        let owner_label = owner.display_name().to_string();

        let mut segments: Vec<View> = Vec::with_capacity(owner.states.len() + 3);
        segments.push(
            hstack(vec![
                widgets::icon(crate::icons::STATES_BADGE_ICON)
                    .size(12.0)
                    .color(tc.primary)
                    .build(),
                label(&owner_label)
                    .typography(theme.text_style(TextTier::Caption))
                    .color(tc.text_secondary)
                    .weight(FontWeight::Medium)
                    .build(),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.padding_vh(Space::Px(0.0), Space::Xs).flex_shrink(0.0)),
        );

        let make_seg =
            |key: String, text: String, is_active: bool, target_state: Option<String>| {
                let canvas = self.clone();
                let owner_id = owner_id.clone();
                let bg = if is_active {
                    tc.primary
                } else {
                    Color::TRANSPARENT
                };
                let fg = if is_active {
                    theme.button().primary_text.unwrap_or(Color::WHITE)
                } else {
                    tc.text
                };
                let hover_bg = if is_active {
                    tc.primary
                } else {
                    tc.hover_overlay
                };
                View::new()
                    .key(key)
                    .role(lumina::Role::Tab)
                    .label(format!("State {text}"))
                    .style(
                        Style::new()
                            .row()
                            .align(lumina::AlignItems::Center)
                            .min_height(24.0)
                            .padding_vh(Space::Px(4.0), Space::Px(10.0))
                            .corner_radius(Radius::Md)
                            .background(bg)
                            .cursor(CursorStyle::Pointer)
                            .flex_shrink(0.0),
                    )
                    .hover_style(StyleOverride::new().background(hover_bg))
                    .child(
                        label(&text)
                            .typography(theme.text_style(TextTier::Caption))
                            .color(fg)
                            .weight(if is_active {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Normal
                            })
                            .build(),
                    )
                    .on_click(move || {
                        canvas.set_node_state(&owner_id, target_state.as_deref());
                    })
            };

        segments.push(make_seg(
            "canvas-state-pill-default".to_string(),
            "Default".to_string(),
            active_name.is_none(),
            None,
        ));
        for state_name in owner.states.keys() {
            let is_active = active_name.as_deref() == Some(state_name.as_str());
            segments.push(make_seg(
                format!("canvas-state-pill-{state_name}"),
                state_name.clone(),
                is_active,
                Some(state_name.clone()),
            ));
        }

        let pill = View::new()
            .key("canvas-state-switcher")
            .role(lumina::Role::TabList)
            .label(format!("{owner_label} states"))
            .style(
                Style::new()
                    .row()
                    .align(lumina::AlignItems::Center)
                    .gap(Space::Px(2.0))
                    .padding(Space::Xs)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Lg)
                    .pointer_events(true),
            )
            .on_pointer_down(|_| EventResult::Consume)
            .children(segments);

        Some(
            View::new()
                .key("canvas-state-switcher-host")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(10.0)
                        .width_percent(100.0)
                        .row()
                        .justify(lumina::JustifyContent::Center)
                        .pointer_events_none(),
                )
                .child(pill),
        )
    }

    #[inline(never)]
    fn build_marquee_overlay(&self) -> View {
        let marquee_state = self.marquee.get();
        if marquee_state.active {
            let [mx, my, mw, mh] = marquee_state.rect();
            View::new().key("marquee-rect").style(
                Style::new()
                    .absolute()
                    .left(mx)
                    .top(my)
                    .width(mw)
                    .height(mh)
                    .border(1.5, SELECTION_COLOR.with_alpha(0.6))
                    .pointer_events_none(),
            )
        } else {
            View::new()
                .key("marquee-rect")
                .style(Style::new().size(0.0, 0.0))
        }
    }

    #[inline(never)]
    fn build_context_menu_registration(&self) -> OverlayRegistration {
        // ── Shared context menu (single registration for entire canvas) ──
        // Stable IDs created once per build — survive overlay content rebuilds
        // so hover_style keys and keyboard navigation state persist each frame.
        let stable_menu_id = format!("canvas-ctx-menu-{}", self.ctx_visible.get_untracked() as u8);
        let stable_highlighted: Signal<Option<usize>> = Signal::new(None);

        let ctx_content: Rc<dyn Fn() -> View> = {
            let canvas = self.clone();
            let close_signal = self.ctx_visible.clone();
            let stable_id = stable_menu_id;
            let stable_hl = stable_highlighted;
            Rc::new(move || {
                let target = canvas.ctx_target.get_untracked();
                let has_clipboard = !canvas.clipboard.get_untracked().nodes.is_empty();
                let c = canvas.clone();

                let items: Vec<MenuEntry> = if let Some(ref nid) = target {
                    // Right-clicked on a node — full context menu
                    let proj = canvas.project.get_untracked();
                    let idx = canvas.active_screen.get_untracked();
                    let (is_container, is_repeater, is_locked, is_hidden) = proj
                        .screens
                        .get(idx)
                        .and_then(|s| s.root.find_node(nid))
                        .map(|n| {
                            (
                                n.widget.is_container(),
                                n.repeater.is_some(),
                                n.locked,
                                n.hidden,
                            )
                        })
                        .unwrap_or((false, false, false, false));
                    let repeater_label = if is_repeater {
                        "Disable Repeater"
                    } else {
                        "Enable Repeater"
                    };
                    let lock_label = if is_locked { "Unlock" } else { "Lock" };
                    let hide_label = if is_hidden { "Show" } else { "Hide" };
                    let nid = nid.clone();

                    let _ = c.actions.revision().get();
                    vec![
                        menu_item("Cut")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_CUT))
                            .action({
                                let c = c.clone();
                                move || c.cut_selected()
                            })
                            .into(),
                        menu_item("Copy")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_COPY))
                            .action({
                                let c = c.clone();
                                move || c.copy_selected()
                            })
                            .into(),
                        menu_item("Paste")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_PASTE))
                            .disabled(!has_clipboard)
                            .action({
                                let c = c.clone();
                                move || c.paste()
                            })
                            .into(),
                        menu_item("Duplicate")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_DUPLICATE))
                            .action({
                                let c = c.clone();
                                move || c.duplicate_selected()
                            })
                            .into(),
                        menu_item("Delete")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_DELETE))
                            .action({
                                let c = c.clone();
                                move || c.delete_selected()
                            })
                            .into(),
                        menu_separator(),
                        menu_item("Wrap in VStack")
                            .shortcut_opt(c.actions.shortcut(keybindings::CANVAS_WRAP))
                            .action({
                                let c = c.clone();
                                move || c.wrap_selected_in(Widget::VStack { gap: Some(8.0) })
                            })
                            .into(),
                        menu_item("Wrap in HStack")
                            .action({
                                let c = c.clone();
                                move || c.wrap_selected_in(Widget::HStack { gap: Some(8.0) })
                            })
                            .into(),
                        menu_item("Wrap in ZStack")
                            .action({
                                let c = c.clone();
                                move || c.wrap_selected_in(Widget::ZStack)
                            })
                            .into(),
                        menu_item("Wrap in Panel")
                            .action({
                                let c = c.clone();
                                move || c.wrap_selected_in(Widget::Panel { glass: None })
                            })
                            .into(),
                        menu_item("Unwrap")
                            .shortcut_opt(c.actions.shortcut(keybindings::CANVAS_UNWRAP))
                            .disabled(!is_container)
                            .action({
                                let c = c.clone();
                                move || c.unwrap_selected()
                            })
                            .into(),
                        menu_item(repeater_label)
                            .disabled(!is_container)
                            .action({
                                let c = c.clone();
                                let nid = nid.clone();
                                move || c.toggle_repeater(&nid)
                            })
                            .into(),
                        menu_separator(),
                        menu_item(lock_label)
                            .action({
                                let c = c.clone();
                                let nid = nid.clone();
                                move || c.toggle_lock(&nid)
                            })
                            .into(),
                        menu_item(hide_label)
                            .action({
                                let c = c.clone();
                                let nid = nid.clone();
                                move || c.toggle_hide(&nid)
                            })
                            .into(),
                    ]
                } else {
                    // Right-clicked on empty canvas — paste only
                    let _ = c.actions.revision().get();
                    vec![
                        menu_item("Paste")
                            .shortcut_opt(c.actions.shortcut(keybindings::EDIT_PASTE))
                            .disabled(!has_clipboard)
                            .action({
                                let c = c.clone();
                                move || c.paste()
                            })
                            .into(),
                    ]
                };

                menu(items)
                    .stable_id(stable_id.clone())
                    .stable_highlighted(stable_hl.clone())
                    .close_signal(&close_signal)
                    .build()
            })
        };

        OverlayRegistration::ContextMenu(ContextMenuRegistration {
            visible: self.ctx_visible.clone(),
            position: self.ctx_position.clone(),
            content: ctx_content,
            placement: Alignment::BottomStart,
            offset: 0.0,
            flip: true,
            dismiss_on_outside: true,
        })
    }

    #[inline(never)]
    fn attach_viewport_handlers(
        &self,
        viewport: View,
        screen_width: f32,
        screen_height: f32,
    ) -> View {
        viewport
            .on_scroll({
                let zoom_sig = self.zoom.clone();
                let pan_x = self.pan_x.clone();
                let pan_y = self.pan_y.clone();
                let cursor = self.cursor_local.clone();
                let viewport = self.viewport_size.clone();
                move |event| {
                    if event.modifiers.meta || event.modifiers.ctrl {
                        let [cx, cy] = cursor.get_untracked();
                        if event.precise {
                            // Trackpad: proportional zoom scaled by delta magnitude
                            let factor = 1.0 + event.delta_y * 0.004;
                            apply_zoom_at(&zoom_sig, &pan_x, &pan_y, cx, cy, factor, false);
                        } else {
                            // Mouse wheel: discrete 5% steps with snap
                            let factor = if event.delta_y > 0.0 { 1.05 } else { 0.95 };
                            apply_zoom_at(&zoom_sig, &pan_x, &pan_y, cx, cy, factor, true);
                        }
                    } else {
                        pan_x.update(|x| *x += event.delta_x);
                        pan_y.update(|y| *y += event.delta_y);
                    }
                    let [vw, vh] = viewport.get_untracked();
                    if vw > 0.0 && vh > 0.0 {
                        clamp_pan(
                            &pan_x,
                            &pan_y,
                            screen_width,
                            screen_height,
                            zoom_sig.get_untracked(),
                            vw,
                            vh,
                        );
                    }
                    EventResult::Consume
                }
            })
            .on_magnify({
                let zoom_sig = self.zoom.clone();
                let pan_x = self.pan_x.clone();
                let pan_y = self.pan_y.clone();
                let cursor = self.cursor_local.clone();
                let viewport = self.viewport_size.clone();
                move |event| {
                    let [cx, cy] = cursor.get_untracked();
                    let factor = 1.0 + event.delta;
                    let snap = matches!(event.phase, GesturePhase::Ended);
                    apply_zoom_at(&zoom_sig, &pan_x, &pan_y, cx, cy, factor, snap);
                    let [vw, vh] = viewport.get_untracked();
                    if vw > 0.0 && vh > 0.0 {
                        clamp_pan(
                            &pan_x,
                            &pan_y,
                            screen_width,
                            screen_height,
                            zoom_sig.get_untracked(),
                            vw,
                            vh,
                        );
                    }
                    EventResult::Consume
                }
            })
            .on_pointer_down({
                let selection = self.selection.clone();
                let marquee = self.marquee.clone();
                let space_held = self.space_held.clone();
                let tool_mode = self.tool_mode.clone();
                let pan_dragging = self.pan_dragging.clone();
                let pan_drag_last = self.pan_drag_last.clone();
                move |event| {
                    // Pan mode (Space held or Pan tool): start pan-drag
                    if space_held.get_untracked() || tool_mode.get_untracked() == ToolMode::Pan {
                        pan_dragging.set(true);
                        pan_drag_last.set([event.local_x, event.local_y]);
                        return EventResult::ConsumeAndCapture;
                    }

                    // Start marquee drag on empty canvas.
                    // ConsumeAndCapture ensures pointer_move events stay on
                    // the viewport for the entire drag, even when the cursor
                    // passes over child widgets.
                    marquee.set(MarqueeState {
                        active: true,
                        start: [event.local_x, event.local_y],
                        current: [event.local_x, event.local_y],
                        additive: event.modifiers.shift,
                    });
                    if !event.modifiers.shift {
                        selection.update(|s| s.clear());
                    }
                    // Capture ensures pointer_move stays on the viewport
                    // for the entire marquee drag, even over child widgets.
                    // Safe: this handler only fires on empty-canvas clicks
                    // (widget clicks are consumed by widget wrappers first).
                    EventResult::ConsumeAndCapture
                }
            })
            .on_pointer_move({
                let marquee = self.marquee.clone();
                let cursor = self.cursor_local.clone();
                let viewport_size = self.viewport_size.clone();
                let pan_dragging = self.pan_dragging.clone();
                let pan_drag_last = self.pan_drag_last.clone();
                let pan_x = self.pan_x.clone();
                let pan_y = self.pan_y.clone();
                let zoom_sig = self.zoom.clone();
                move |event| {
                    // Track cursor for zoom-toward-pointer
                    cursor.set([event.local_x, event.local_y]);
                    // Track viewport dimensions for centering
                    viewport_size.set([event.view_width, event.view_height]);

                    // Pan-drag: update pan offsets by pointer delta
                    if pan_dragging.get_untracked() && event.buttons_down & 1 != 0 {
                        let [lx, ly] = pan_drag_last.get_untracked();
                        let dx = event.local_x - lx;
                        let dy = event.local_y - ly;
                        pan_x.update(|x| *x += dx);
                        pan_y.update(|y| *y += dy);
                        pan_drag_last.set([event.local_x, event.local_y]);
                        let [vw, vh] = viewport_size.get_untracked();
                        if vw > 0.0 && vh > 0.0 {
                            clamp_pan(
                                &pan_x,
                                &pan_y,
                                screen_width,
                                screen_height,
                                zoom_sig.get_untracked(),
                                vw,
                                vh,
                            );
                        }
                        return EventResult::Consume;
                    }

                    // Update marquee rect while primary button held
                    if event.buttons_down & 1 != 0 {
                        marquee.update(|m| {
                            if m.active {
                                m.current = [event.local_x, event.local_y];
                            }
                        });
                    }
                    EventResult::Propagate
                }
            })
            .on_pointer_up({
                let marquee = self.marquee.clone();
                let selection = self.selection.clone();
                let project = self.project.clone();
                let active_screen = self.active_screen.clone();
                let active_states = self.active_states.clone();
                let pan_dragging = self.pan_dragging.clone();
                let last_node_bounds = self.last_node_bounds.clone();
                move |_event| {
                    // End pan-drag if active
                    if pan_dragging.get_untracked() {
                        pan_dragging.set(false);
                        return EventResult::Consume;
                    }

                    let m = marquee.get_untracked();
                    marquee.update(|m| m.active = false);

                    // Only trigger selection if the marquee rect is large enough
                    // (avoids accidental micro-drags acting as select-all).
                    let [mx, my, mw, mh] = m.rect();
                    if mw < 5.0 || mh < 5.0 {
                        return EventResult::Propagate;
                    }
                    let marquee_rect = Rect {
                        x: mx,
                        y: my,
                        width: mw,
                        height: mh,
                    };

                    let proj = project.get_untracked();
                    let idx = active_screen.get_untracked();
                    let active_states = active_states.get_untracked();
                    let bounds_map = last_node_bounds.borrow();
                    if let Some(screen) = proj.screens.get(idx) {
                        let current_sel = selection.get_untracked();
                        let scope_root = current_sel
                            .iter()
                            .next()
                            .and_then(|id| screen.root.find_state_owner(id))
                            .and_then(|(owner, name)| owner.states.get(name))
                            .unwrap_or(&screen.root);
                        let mut ids = Vec::new();
                        collect_selectable_ids(scope_root, &active_states, &mut ids);
                        let hits: Vec<String> = ids
                            .into_iter()
                            .filter(|id| {
                                bounds_map.get(id).is_some_and(|r| {
                                    r.x < marquee_rect.x + marquee_rect.width
                                        && r.x + r.width > marquee_rect.x
                                        && r.y < marquee_rect.y + marquee_rect.height
                                        && r.y + r.height > marquee_rect.y
                                })
                            })
                            .collect();
                        selection.update(|s| {
                            if !m.additive {
                                s.clear();
                            }
                            for id in hits {
                                s.insert(id);
                            }
                        });
                    }
                    EventResult::Propagate
                }
            })
            .on_context_menu({
                let selection = self.selection.clone();
                let ctx_target = self.ctx_target.clone();
                let ctx_visible = self.ctx_visible.clone();
                let ctx_position = self.ctx_position.clone();
                move |e| {
                    selection.update(|s| s.clear());
                    ctx_target.set(None);
                    ctx_position.set((e.x, e.y));
                    ctx_visible.set(true);
                    EventResult::Consume
                }
            })
    }

    // ── Zoom Operations ────────────────────────────────────────────────

    /// Zoom in one discrete step around the center of the canvas viewport.
    pub fn zoom_in(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        apply_zoom_at(
            &self.zoom,
            &self.pan_x,
            &self.pan_y,
            vw / 2.0,
            vh / 2.0,
            1.15,
            true,
        );
    }

    /// Zoom out one discrete step around the center of the canvas viewport.
    pub fn zoom_out(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        apply_zoom_at(
            &self.zoom,
            &self.pan_x,
            &self.pan_y,
            vw / 2.0,
            vh / 2.0,
            1.0 / 1.15,
            true,
        );
    }

    /// Zoom to fit: fits all artboards for the active screen inside the viewport
    /// (capped at the user's configured default zoom, 100% by default) and centers them.
    pub fn zoom_to_fit(&self) {
        let default_zoom = self.default_zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM);
        let [vw, vh] = self.viewport_size.get_untracked();
        if vw > 0.0 && vh > 0.0 {
            let proj = self.project.get_untracked();
            let idx = self.active_screen.get_untracked();
            let artboards = proj.effective_artboards(idx);
            let layout = compute_artboard_layout(&artboards, proj.artboard_gap);
            let total_w = layout.bounds.width;
            let total_h = layout.bounds.height;
            let target_zoom = if total_w > 0.0 && total_h > 0.0 {
                let pad = 64.0;
                let fit_w = (vw - pad).max(1.0) / total_w;
                let fit_h = (vh - pad).max(1.0) / total_h;
                fit_w.min(fit_h).min(default_zoom).clamp(MIN_ZOOM, MAX_ZOOM)
            } else {
                default_zoom
            };
            self.zoom.set(target_zoom);
            self.center_in_viewport(vw, vh);
        } else {
            // No viewport dimensions known yet — reset to default zoom at origin
            self.zoom.set(default_zoom);
            self.pan_x.set(0.0);
            self.pan_y.set(0.0);
        }
    }

    /// Zoom to selection: frames the selected node(s)' rendered bounds in the
    /// viewport (or resets to 100% centered if bounds haven't been measured yet).
    pub fn zoom_to_selection(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let [vw, vh] = self.viewport_size.get_untracked();
        let bounds_map = self.last_node_bounds.borrow();
        let mut union: Option<(f32, f32, f32, f32)> = None;
        for id in &sel {
            if let Some(r) = bounds_map.get(id)
                && (r.width > 0.0 || r.height > 0.0)
            {
                union = Some(match union {
                    None => (r.x, r.y, r.x + r.width, r.y + r.height),
                    Some((x0, y0, x1, y1)) => (
                        x0.min(r.x),
                        y0.min(r.y),
                        x1.max(r.x + r.width),
                        y1.max(r.y + r.height),
                    ),
                });
            }
        }
        drop(bounds_map);

        if let Some((vx0, vy0, vx1, vy1)) = union
            && vw > 80.0
            && vh > 80.0
        {
            let cur_zoom = self.zoom.get_untracked().max(0.05);
            let cur_pan_x = self.pan_x.get_untracked();
            let cur_pan_y = self.pan_y.get_untracked();
            // Convert viewport-local selection box back into unzoomed world space.
            let wx = (vx0 - cur_pan_x) / cur_zoom;
            let wy = (vy0 - cur_pan_y) / cur_zoom;
            let ww = ((vx1 - vx0) / cur_zoom).max(16.0);
            let wh = ((vy1 - vy0) / cur_zoom).max(16.0);

            let pad = 64.0;
            let fit_z = ((vw - pad * 2.0) / ww)
                .min((vh - pad * 2.0) / wh)
                .clamp(0.25, 2.0);
            let target_pan_x = vw * 0.5 - (wx + ww * 0.5) * fit_z;
            let target_pan_y = vh * 0.5 - (wy + wh * 0.5) * fit_z;
            self.zoom.set(fit_z);
            self.pan_x.set(target_pan_x);
            self.pan_y.set(target_pan_y);
            return;
        }

        self.zoom.set(1.0);
        self.recenter();
    }

    // ── Alignment Operations ──────────────────────────────────────────

    /// Returns whether alignment tools should be enabled:
    /// at least one node selected, and its parent is a flow container.
    pub fn can_align(&self) -> bool {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return false;
        }
        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return false;
        };
        let first_id = sel.iter().next().cloned();
        let Some(first_id) = first_id else {
            return false;
        };
        // Check if parent is a flow container (HStack or VStack).
        screen
            .root
            .find_parent_of(&first_id)
            .is_some_and(|(parent, _)| {
                matches!(parent.widget, Widget::VStack { .. } | Widget::HStack { .. })
            })
    }

    /// Applies an alignment action to the parent container of the selected nodes.
    ///
    /// Alignment sets the parent's `align_items` or `justify_content` based on:
    /// - The requested direction (horizontal or vertical)
    /// - The parent's axis (HStack = row, VStack = column)
    pub fn align_selected(&self, align: AlignAction) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let first_id = match sel.iter().next() {
            Some(id) => id.clone(),
            None => return,
        };

        // Find parent and determine its axis. Alignment only makes sense on
        // flow containers (HStack / VStack); other parents (ZStack, Panel,
        // etc.) don't have a main axis to align along, so this is a no-op
        // rather than pushing a misleading undo snapshot.
        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return;
        };
        let Some((parent, _)) = screen.root.find_parent_of(&first_id) else {
            return;
        };

        let is_row = match parent.widget {
            Widget::HStack { .. } => true,
            Widget::VStack { .. } => false,
            _ => return,
        };

        // Determine which property to set.
        let (property, value) = align.resolve(is_row);

        // Apply to the parent node's style.
        let parent_id = parent.id.0.clone();
        self.edit_active_root(|root| {
            let Some(parent_node) = root.find_node_mut(&parent_id) else {
                return;
            };
            match property {
                AlignProperty::AlignItems => {
                    parent_node.style.align_items = Some(value.into_align_items());
                }
                AlignProperty::JustifyContent => {
                    parent_node.style.justify_content = Some(value.into_justify_content());
                }
            }
        });
    }

    // ── Canvas Operations ──────────────────────────────────────────────

    /// Applies an edit to the project as one undoable step. Returns `false`,
    /// having told the user why, if the project it would leave is invalid.
    fn edit(&self, f: impl FnOnce(&mut Project)) -> bool {
        edit::commit(&self.project, &self.undo, &self.toasts, f)
    }

    /// [`edit`](Self::edit), on the active screen's tree.
    fn edit_active_root(&self, f: impl FnOnce(&mut WidgetNode)) -> bool {
        let idx = self.active_screen.get_untracked();
        self.edit(move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx) {
                f(&mut screen.root);
            }
        })
    }

    /// Delete all selected nodes (skipping locked ones). Clears selection.
    pub fn delete_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }

        // Collect IDs to delete (skip locked)
        let proj = self.project.get();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return;
        };
        let ids_to_delete: Vec<String> = sel
            .iter()
            .filter(|id| {
                screen.root.find_state_root_owner(id).is_none()
                    && screen
                        .root
                        .find_node(id)
                        .map(|n| !n.locked)
                        .unwrap_or(false)
            })
            .cloned()
            .collect();

        if ids_to_delete.is_empty()
            && sel
                .iter()
                .any(|id| screen.root.find_state_root_owner(id).is_some())
        {
            self.toasts.show(
                widgets::toast("Remove a state variant from the Inspector's States section")
                    .variant(widgets::ToastVariant::Info),
                std::time::Duration::from_secs(3),
            );
            return;
        }

        if !ids_to_delete.is_empty() {
            self.edit_active_root(|root| {
                for id in &ids_to_delete {
                    root.remove_node(id);
                }
            });
            self.prune_active_states();
        }
        self.selection.update(|s| s.clear());
    }

    /// Copy selected nodes to the internal clipboard.
    pub fn copy_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let proj = self.project.get();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return;
        };
        let nodes: Vec<WidgetNode> = sel
            .iter()
            .filter_map(|id| screen.root.find_node(id).cloned())
            .collect();
        self.clipboard.set(BuilderClipboard { nodes });
    }

    /// Paste from clipboard into the selected container (or root), selecting the pasted nodes.
    pub fn paste(&self) {
        let cb = self.clipboard.get();
        if cb.nodes.is_empty() {
            return;
        }
        let sel = self.selection.get_untracked();
        let target_id = sel.iter().next().cloned();
        let pasted_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let pasted_ids_mut = pasted_ids.clone();

        let committed = self.edit_active_root(|root| {
            let cloned: Vec<WidgetNode> = cb.nodes.iter().map(|n| n.deep_clone()).collect();
            let new_ids: Vec<String> = cloned.iter().map(|n| n.id.0.clone()).collect();
            // Try to paste into selected container
            if let Some(ref tid) = target_id {
                if let Some(node) = root.find_node_mut(tid)
                    && node.widget.is_container()
                {
                    node.children.extend(cloned);
                    *pasted_ids_mut.borrow_mut() = new_ids;
                    return;
                }
                // State isolation: if the selection lives inside a state variant,
                // fall back to that variant's root container rather than escaping
                // to the screen root.
                if let Some((owner, state_name)) = root.find_state_owner(tid) {
                    let owner_id = owner.id.0.clone();
                    let state_name = state_name.to_string();
                    if let Some(owner_mut) = root.find_node_mut(&owner_id)
                        && let Some(variant) = owner_mut.states.get_mut(&state_name)
                        && variant.widget.is_container()
                    {
                        variant.children.extend(cloned);
                        *pasted_ids_mut.borrow_mut() = new_ids;
                        return;
                    }
                    return;
                }
            }
            // Fallback: paste into root
            root.children.extend(cloned);
            *pasted_ids_mut.borrow_mut() = new_ids;
        });
        let ids = pasted_ids.borrow();
        if committed && !ids.is_empty() {
            self.selection.update(|s| {
                s.clear();
                for id in ids.iter() {
                    s.insert(id.clone());
                }
            });
        }
    }

    /// Duplicate selected nodes (copy + paste as siblings), selecting the new copies.
    pub fn duplicate_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let dup_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let dup_ids_mut = dup_ids.clone();

        let committed = self.edit_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();
            for id in &ids {
                if let Some((children, idx)) = root.find_parent_of_mut(id) {
                    let cloned = children[idx].deep_clone();
                    dup_ids_mut.borrow_mut().push(cloned.id.0.clone());
                    children.insert(idx + 1, cloned);
                }
            }
        });
        let ids = dup_ids.borrow();
        if committed && !ids.is_empty() {
            self.selection.update(|s| {
                s.clear();
                for id in ids.iter() {
                    s.insert(id.clone());
                }
            });
        }
    }

    /// Cut selected nodes (copy + delete).
    pub fn cut_selected(&self) {
        self.copy_selected();
        self.delete_selected();
    }

    /// Toggle locked state on a specific node.
    pub fn toggle_lock(&self, node_id: &str) {
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.locked = !node.locked;
            }
        });
    }

    /// Toggle hidden state on a specific node.
    pub fn toggle_hide(&self, node_id: &str) {
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.hidden = !node.hidden;
            }
        });
    }

    /// Toggle repeater binding on a container node (no-op on non-containers).
    pub fn toggle_repeater(&self, node_id: &str) {
        let is_container = {
            let proj = self.project.get_untracked();
            let idx = self.active_screen.get_untracked();
            proj.screens
                .get(idx)
                .and_then(|s| s.root.find_node(node_id))
                .is_some_and(|n| n.widget.is_container())
        };
        if !is_container {
            return;
        }
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.repeater = if node.repeater.is_some() {
                    None
                } else {
                    Some(RepeaterBinding::default())
                };
            }
        });
    }

    /// Rename a node. Empty or whitespace-only names clear the custom name
    /// (the node falls back to its widget type name in the layers tree and
    /// inspector). Trims surrounding whitespace.
    pub fn rename_node(&self, node_id: &str, new_name: &str) {
        let trimmed = new_name.trim();
        let id = node_id.to_string();
        // Read current name first to skip no-op renames — avoids polluting
        // undo history with dozens of identical snapshots when the user
        // opens and cancels an inline rename without typing.
        let current = {
            let proj = self.project.get_untracked();
            let screen_idx = self.active_screen.get_untracked();
            proj.screens
                .get(screen_idx)
                .and_then(|s| s.root.find_node(&id))
                .and_then(|n| n.name.clone())
        };
        let next: Option<String> = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        if current == next {
            return;
        }
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.name = next;
            }
        });
    }

    /// Move a node to the end of another screen's root. Undoable. No-op if
    /// either the target screen doesn't exist or the node can't be found.
    /// The moved node becomes the new selection and the target screen
    /// becomes active, mirroring Finder "Move to Folder" behavior.
    pub fn move_node_to_screen(&self, node_id: &str, target_screen_idx: usize) {
        let id = node_id.to_string();
        let source_idx = self.active_screen.get_untracked();
        if source_idx == target_screen_idx {
            return;
        }

        // Pre-flight: both screens exist, and the node is reachable from the
        // source screen's root. Avoids pushing undo for a no-op.
        {
            let proj = self.project.get_untracked();
            if proj.screens.get(target_screen_idx).is_none() {
                return;
            }
            let Some(source) = proj.screens.get(source_idx) else {
                return;
            };
            if source.root.find_node(&id).is_none() {
                return;
            }
        }

        let moved = self.edit(|proj| {
            // Remove from source, then push into target. The two indices are
            // read fresh here so the update closure doesn't capture stale
            // references.
            let removed = proj
                .screens
                .get_mut(source_idx)
                .and_then(|s| s.root.remove_node(&id));
            if let Some(node) = removed
                && let Some(target) = proj.screens.get_mut(target_screen_idx)
            {
                target.root.children.push(node);
            }
        });
        if !moved {
            return;
        }
        self.active_screen.set(target_screen_idx);
        self.selection.update(|s| {
            s.clear();
            s.insert(id);
        });
    }

    /// Wrap selected nodes in a specific container widget and select the new wrapper.
    pub fn wrap_selected_in(&self, container: Widget) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let wrapper_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let wrapper_id_mut = wrapper_id.clone();

        let wrapped = self.edit_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();

            let Some(first_id) = ids.first() else {
                return;
            };
            let Some((parent_children, first_idx)) = root.find_parent_of_mut(first_id) else {
                return;
            };

            let mut indices: Vec<usize> = Vec::new();
            for (i, child) in parent_children.iter().enumerate() {
                if ids.contains(&child.id.0) {
                    indices.push(i);
                }
            }
            indices.sort();

            let mut removed: Vec<WidgetNode> = Vec::new();
            for &i in indices.iter().rev() {
                removed.push(parent_children.remove(i));
            }
            removed.reverse();

            let wrapper = WidgetNode::new(container.clone()).with_children(removed);
            *wrapper_id_mut.borrow_mut() = Some(wrapper.id.0.clone());
            let insert_at = first_idx.min(parent_children.len());
            parent_children.insert(insert_at, wrapper);
        });

        if wrapped {
            let next_id = wrapper_id.borrow().clone();
            self.selection.update(|s| {
                s.clear();
                if let Some(id) = next_id {
                    s.insert(id);
                }
            });
        }
    }

    /// Wrap selected nodes in a VStack container.
    pub fn wrap_selected(&self) {
        self.wrap_selected_in(Widget::VStack { gap: Some(8.0) });
    }

    /// Unwrap selected container — replace it with its children and select them.
    pub fn unwrap_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.len() != 1 {
            return;
        }
        let id = sel.iter().next().cloned();
        let Some(id) = id else { return };
        let child_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let child_ids_mut = child_ids.clone();

        let committed = self.edit_active_root(|root| {
            // Check if the node is a container with children
            let is_container_with_children = root
                .find_node(&id)
                .map(|n| n.widget.is_container() && !n.children.is_empty())
                .unwrap_or(false);

            if !is_container_with_children {
                return;
            }

            let Some((parent_children, idx)) = root.find_parent_of_mut(&id) else {
                return;
            };

            let removed = parent_children.remove(idx);
            let mut promoted = Vec::with_capacity(removed.children.len());
            // Insert removed node's children at the same position
            for (i, child) in removed.children.into_iter().enumerate() {
                promoted.push(child.id.0.clone());
                parent_children.insert(idx + i, child);
            }
            *child_ids_mut.borrow_mut() = promoted;
        });

        if committed {
            let promoted = child_ids.borrow();
            self.selection.update(|s| {
                s.clear();
                for cid in promoted.iter() {
                    s.insert(cid.clone());
                }
            });
        }
    }

    /// Renders a WidgetNode with selection, drag, and drop wrappers.
    ///
    /// Renders the design tree root iteratively (post-order) so stack depth
    /// stays O(1) regardless of tree nesting up to `validation::MAX_TREE_DEPTH`.
    fn render_root(&self, node: &WidgetNode, app_theme: &dyn Theme) -> View {
        let class = self.active_size_class();
        self.render_subtree_for_artboard(node, app_theme, true, class, 0, true)
    }

    fn render_node(&self, node: &WidgetNode, app_theme: &dyn Theme) -> View {
        let class = self.active_size_class();
        self.render_subtree_for_artboard(node, app_theme, false, class, 0, true)
    }

    /// Iterative post-order render of `root` and its descendants resolved at `size_class`
    /// for artboard `artboard_idx` (§1.10).
    fn render_subtree_for_artboard(
        &self,
        root: &WidgetNode,
        app_theme: &dyn Theme,
        root_is_root: bool,
        size_class: ResponsiveSizeClass,
        artboard_idx: usize,
        is_active_artboard: bool,
    ) -> View {
        let project_snapshot = self.project.get_untracked();
        let _ = self.assets_revision.get();
        let _ = self.custom_widgets_revision.get();
        let preview_dark =
            self.preview_pole.get_untracked() == crate::theme_editor::ThemePole::Dark;
        let error_preview_nodes = self.error_preview_nodes.get();
        let active_states = self.active_states.get();
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        #[cfg(not(target_arch = "wasm32"))]
        self.assets
            .borrow_mut()
            .sync_project(&project_snapshot, proj_dir.as_deref());
        let ctx = RenderContext {
            theme: app_theme,
            materials: &project_snapshot.materials,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class,
            font_scale: self.a11y_simulation.get_untracked().font_scale(),
            color_vision: self.a11y_simulation.get_untracked().color_vision,
            error_preview: Some(&error_preview_nodes),
            assets: &self.assets,
            custom_widgets: Some(&self.custom_widgets),
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: proj_dir.as_deref(),
        };

        struct Frame<'a> {
            node: &'a WidgetNode,
            is_root: bool,
            next_child: usize,
            child_views: Vec<View>,
            repeater_ctx: Option<RepeaterSampleCtx<'a>>,
        }

        if root.is_hidden_at(size_class) {
            return hidden_node_view();
        }
        let effective_root = root.resolve_active(&active_states);
        let mut current = Frame {
            node: effective_root,
            is_root: root_is_root,
            next_child: 0,
            child_views: Vec::with_capacity(effective_root.children.len()),
            repeater_ctx: None,
        };
        let mut parents: Vec<Frame<'_>> = Vec::new();

        loop {
            if current.next_child == 0 {
                #[cfg(feature = "profiler")]
                RENDER_NODE_COUNT.set(RENDER_NODE_COUNT.get() + 1);

                if current.node.is_hidden_at(size_class) {
                    let view = hidden_node_view();
                    if let Some(mut parent) = parents.pop() {
                        parent.child_views.push(view);
                        current = parent;
                        continue;
                    }
                    return view;
                }
            }

            if current.next_child < current.node.children.len() {
                let raw_child = &current.node.children[current.next_child];
                current.next_child += 1;
                if raw_child.is_hidden_at(size_class) {
                    current.child_views.push(hidden_node_view());
                    continue;
                }
                let child = raw_child.resolve_active(&active_states);
                let child_repeater_ctx = if let Some(rep) = &current.node.repeater {
                    Some(RepeaterSampleCtx {
                        item_var: &rep.item_var,
                        sample: rep.sample_item(0),
                        copy_index: 0,
                    })
                } else {
                    current.repeater_ctx
                };
                let next = Frame {
                    node: child,
                    is_root: false,
                    next_child: 0,
                    child_views: Vec::with_capacity(child.children.len()),
                    repeater_ctx: child_repeater_ctx,
                };
                parents.push(std::mem::replace(&mut current, next));
                continue;
            }

            if current.node.repeater.is_some() {
                append_repeater_previews(
                    current.node,
                    &mut current.child_views,
                    &ctx,
                    Some(&self.selection),
                );
            }
            let view = self.node_view_for_artboard(
                current.node,
                current.child_views,
                &ctx,
                current.is_root,
                artboard_idx,
                is_active_artboard,
                current.repeater_ctx,
            );
            if let Some(mut parent) = parents.pop() {
                parent.child_views.push(view);
                current = parent;
            } else {
                return view;
            }
        }
    }

    /// Renders a node's children, followed for a repeater by the faded copies
    /// of them it previews.
    #[cfg(test)]
    fn render_children(&self, node: &WidgetNode, app_theme: &dyn Theme) -> Vec<View> {
        let project_snapshot = self.project.get_untracked();
        let preview_dark =
            self.preview_pole.get_untracked() == crate::theme_editor::ThemePole::Dark;
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        let ctx = RenderContext {
            theme: app_theme,
            materials: &project_snapshot.materials,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class: self.active_size_class(),
            font_scale: self.a11y_simulation.get_untracked().font_scale(),
            color_vision: self.a11y_simulation.get_untracked().color_vision,
            error_preview: None,
            assets: &self.assets,
            custom_widgets: Some(&self.custom_widgets),
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: proj_dir.as_deref(),
        };
        let mut views: Vec<View> = node
            .children
            .iter()
            .map(|c| self.render_node(c, app_theme))
            .collect();
        if node.repeater.is_some() {
            append_repeater_previews(node, &mut views, &ctx, Some(&self.selection));
        }
        views
    }

    /// Builds a node's own view around its rendered children: the widget,
    /// and the wrapper that selects, drags, and takes drops for it.
    ///
    /// Building the widget view and wrapping it live in separate out-of-line
    /// calls so the wrapper's stack frame is never live while `render_widget`
    /// runs.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn node_view_for_artboard(
        &self,
        node: &WidgetNode,
        child_views: Vec<View>,
        ctx: &RenderContext<'_>,
        is_root: bool,
        artboard_idx: usize,
        is_active_artboard: bool,
        repeater_ctx: Option<RepeaterSampleCtx<'_>>,
    ) -> View {
        let widget_view = build_node_widget(node, child_views, ctx, is_root, repeater_ctx);
        self.wrap_node_view_for_artboard(
            node,
            widget_view,
            ctx.size_class,
            is_root,
            artboard_idx,
            is_active_artboard,
        )
    }

    /// Synchronizes the canvas selection overlay with the current laid-out bounds
    /// of selected widgets.
    ///
    /// Called from the app's `after_layout` hook so the selection rectangle renders
    /// outside the artboard and scroll-container clips (keeping full outward padding
    /// around text areas and edge-flush widgets) while staying clipped to
    /// `canvas-viewport` and ordered beneath menus, popovers, and modals.
    pub fn sync_selection_overlay(&self, tree: &mut ViewTree) {
        // Callers like `workspace.rs` wrap `canvas.build()` in `component("canvas", ...)`,
        // which overwrites the root view's `"canvas-viewport"` key. Fall back to the
        // parent of the inner `"canvas-surface"` child so we always find the viewport.
        let Some(vp_id) = tree.find_view_by_key("canvas-viewport").or_else(|| {
            tree.find_view_by_key("canvas-surface")
                .and_then(|surface| tree.find_parent(surface))
        }) else {
            self.clear_selection_overlay(tree);
            return;
        };
        let Some(viewport) = tree.get_rendered_bounds(vp_id) else {
            self.clear_selection_overlay(tree);
            return;
        };

        if viewport.width > 0.0 && viewport.height > 0.0 {
            let [cur_w, cur_h] = self.viewport_size.get_untracked();
            if (cur_w - viewport.width).abs() > 0.5 || (cur_h - viewport.height).abs() > 0.5 {
                self.viewport_size.set([viewport.width, viewport.height]);
            }
        }

        let project_version = self.project.version();
        let screen_idx = self.active_screen.get_untracked();
        let active_states_version = self.active_states.version();
        let zoom = self.zoom.get_untracked().max(0.05);
        let pan_x = self.pan_x.get_untracked();
        let pan_y = self.pan_y.get_untracked();
        let sync_key = BoundsSyncKey {
            project_version,
            screen_idx,
            active_states_version,
            rebuild_counter: tree.rebuild_counter(),
            viewport_bits: [
                viewport.x.to_bits(),
                viewport.y.to_bits(),
                viewport.width.to_bits(),
                viewport.height.to_bits(),
            ],
            zoom_bits: zoom.to_bits(),
            pan_x_bits: pan_x.to_bits(),
            pan_y_bits: pan_y.to_bits(),
        };

        // Cache viewport-local rendered bounds and unzoomed logical design bounds
        // for all visible nodes on the active screen only when inputs changed.
        if *self.bounds_sync_key.borrow() != Some(sync_key) {
            let mut map = self.last_node_bounds.borrow_mut();
            let mut design_map = self.last_design_bounds.borrow_mut();
            let mut quantized = std::collections::HashMap::new();
            map.clear();
            design_map.clear();
            self.project.with_untracked(|proj| {
                if let Some(root) = proj.screens.get(screen_idx).map(|s| &s.root) {
                    let mut all_ids = vec![root.id.0.clone()];
                    self.active_states.with_untracked(|active_states| {
                        collect_selectable_ids(root, active_states, &mut all_ids);
                    });
                    for id in all_ids {
                        let key = canvas_node_key(&id);
                        if let Some(view_id) = tree.find_view_by_key(&key)
                            && let Some(b) = tree.get_rendered_bounds(view_id)
                            && (b.width > 0.0 || b.height > 0.0)
                        {
                            let local = Rect {
                                x: b.x - viewport.x,
                                y: b.y - viewport.y,
                                width: b.width,
                                height: b.height,
                            };
                            let logical = Rect {
                                x: local.x / zoom,
                                y: local.y / zoom,
                                width: local.width / zoom,
                                height: local.height / zoom,
                            };
                            quantized.insert(
                                id.clone(),
                                [
                                    logical.x.round() as i32,
                                    logical.y.round() as i32,
                                    logical.width.round() as i32,
                                    logical.height.round() as i32,
                                ],
                            );
                            map.insert(id.clone(), local);
                            design_map.insert(id, logical);
                        }
                    }
                }
            });
            drop(map);
            drop(design_map);
            *self.bounds_sync_key.borrow_mut() = Some(sync_key);
            let mut prev_q = self.last_design_bounds_quantized.borrow_mut();
            if *prev_q != quantized {
                *prev_q = quantized;
                drop(prev_q);
                self.layout_bounds_revision
                    .update(|r| *r = r.wrapping_add(1));
            }
        }

        let ids: Vec<String> = self.selection.with_untracked(|sel| {
            let mut ids: Vec<String> = sel.iter().cloned().collect();
            ids.sort_unstable();
            ids
        });
        if ids.is_empty() {
            self.clear_selection_overlay(tree);
            return;
        }

        let mut items = Vec::with_capacity(ids.len());
        self.project.with_untracked(|proj| {
            let screen_root = proj.screens.get(screen_idx).map(|s| &s.root);
            for id in &ids {
                let key = canvas_node_key(id);
                if let Some(view_id) = tree.find_view_by_key(&key)
                    && let Some(bounds) = tree.get_rendered_bounds(view_id)
                    && (bounds.width > 0.0 || bounds.height > 0.0)
                {
                    let node = screen_root.and_then(|r| r.find_node(id));
                    let is_state_root =
                        screen_root.is_some_and(|r| r.find_state_root_owner(id).is_some());
                    items.push(SelectionFrameItem {
                        rect: bounds,
                        has_tooltip: node.is_some_and(WidgetNode::has_tooltip),
                        has_validation: node.is_some_and(WidgetNode::has_validation),
                        has_states: is_state_root || node.is_some_and(WidgetNode::has_states),
                        repeater_count: node
                            .and_then(|n| n.repeater.as_ref())
                            .map(RepeaterBinding::preview_len),
                    });
                }
            }
        });

        if items.is_empty() {
            self.clear_selection_overlay(tree);
            return;
        }

        let (vw, vh) = tree
            .cached_bounds()
            .map(|b| (b.width, b.height))
            .unwrap_or((viewport.x + viewport.width, viewport.y + viewport.height));

        let snapshot = SelectionOverlaySnapshot {
            window_size: (vw, vh),
            viewport,
            items,
        };

        if tree.overlay(SELECTION_OVERLAY_KEY).is_some()
            && self.selection_overlay_cache.borrow().as_ref() == Some(&snapshot)
        {
            return;
        }

        let overlay_view = build_selection_overlay(snapshot.viewport, &snapshot.items);
        let Ok(mut overlay_tree) = ViewTree::new(overlay_view) else {
            return;
        };
        if overlay_tree.compute_layout(vw, vh).is_err() {
            return;
        }

        let identity = ViewTransition {
            opacity: 1.0,
            scale: 1.0,
            scale_anchor: [0.5, 0.5],
            offset: [0.0, 0.0],
        };
        let layer = OverlayLayer::new(SELECTION_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(identity)
            .spring(Transition::INSTANT)
            .initial_progress(1.0)
            .z_index(SELECTION_OVERLAY_Z);

        tree.set_overlay(layer);
        *self.selection_overlay_cache.borrow_mut() = Some(snapshot);
    }

    fn clear_selection_overlay(&self, tree: &mut ViewTree) {
        if tree.overlay(SELECTION_OVERLAY_KEY).is_some() {
            tree.remove_overlay(SELECTION_OVERLAY_KEY);
        }
        self.selection_overlay_cache.borrow_mut().take();
    }

    /// Synchronizes unobtrusive canvas warning/error badges on widgets with
    /// active Design Lint findings (§1.8). Clicking a badge selects the widget
    /// and opens the Design Lint panel focused on it.
    pub fn sync_lint_overlay(&self, tree: &mut ViewTree) {
        if !self.lint_badges_visible.get_untracked() {
            self.clear_lint_overlay(tree);
            return;
        }
        let Some(vp_id) = tree.find_view_by_key("canvas-viewport").or_else(|| {
            tree.find_view_by_key("canvas-surface")
                .and_then(|surface| tree.find_parent(surface))
        }) else {
            self.clear_lint_overlay(tree);
            return;
        };
        let Some(viewport) = tree.get_rendered_bounds(vp_id) else {
            self.clear_lint_overlay(tree);
            return;
        };
        if viewport.width <= 0.0 || viewport.height <= 0.0 {
            self.clear_lint_overlay(tree);
            return;
        }

        let screen_idx = self.active_screen.get_untracked();
        let lint_cache_key = (
            self.project.version(),
            screen_idx,
            self.layout_bounds_revision.get_untracked(),
        );
        let needs_eval = self
            .lint_badges_cache
            .borrow()
            .as_ref()
            .is_none_or(|c| c.key != lint_cache_key);
        if needs_eval {
            let badges = self.project.with_untracked(|proj| {
                let design_bounds = self.last_design_bounds.borrow();
                let report = crate::design_lint::evaluate_project(
                    proj,
                    Some(crate::design_lint::LayoutGeometry {
                        active_screen: screen_idx,
                        design_bounds: &design_bounds,
                    }),
                );
                report.canvas_badges_for_screen(screen_idx)
            });
            *self.lint_badges_cache.borrow_mut() = Some(CachedLintBadges {
                key: lint_cache_key,
                badges,
            });
        }

        let cached_borrow = self.lint_badges_cache.borrow();
        let Some(cached) = cached_borrow.as_ref() else {
            self.clear_lint_overlay(tree);
            return;
        };
        let badges = &cached.badges;
        if badges.is_empty() {
            drop(cached_borrow);
            self.clear_lint_overlay(tree);
            return;
        }

        let mut node_ids: Vec<&String> = badges.keys().collect();
        node_ids.sort_unstable();

        let mut items = Vec::with_capacity(node_ids.len());
        for node_id in node_ids {
            let Some(&(severity, count)) = badges.get(node_id) else {
                continue;
            };
            let key = canvas_node_key(node_id);
            if let Some(view_id) = tree.find_view_by_key(&key)
                && let Some(rect) = tree.get_rendered_bounds(view_id)
                && (rect.width > 0.0 || rect.height > 0.0)
            {
                items.push(LintBadgeItem {
                    node_id: node_id.clone(),
                    rect,
                    severity,
                    count,
                });
            }
        }
        drop(cached_borrow);

        if items.is_empty() {
            self.clear_lint_overlay(tree);
            return;
        }

        let (vw, vh) = tree
            .cached_bounds()
            .map(|b| (b.width, b.height))
            .unwrap_or((viewport.x + viewport.width, viewport.y + viewport.height));

        let snapshot = LintOverlaySnapshot {
            window_size: (vw, vh),
            viewport,
            items,
        };

        if tree.overlay(LINT_OVERLAY_KEY).is_some()
            && self.lint_overlay_cache.borrow().as_ref() == Some(&snapshot)
        {
            return;
        }

        let theme = ThemeContext::current_theme();
        let overlay_view = build_lint_overlay(
            snapshot.window_size,
            snapshot.viewport,
            &snapshot.items,
            &*theme,
            self.selection.clone(),
            self.on_lint_badge_click.clone(),
        );
        let Ok(mut overlay_tree) = ViewTree::new(overlay_view) else {
            return;
        };
        if overlay_tree.compute_layout(vw, vh).is_err() {
            return;
        }

        let identity = ViewTransition {
            opacity: 1.0,
            scale: 1.0,
            scale_anchor: [0.5, 0.5],
            offset: [0.0, 0.0],
        };
        let layer = OverlayLayer::new(LINT_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(identity)
            .spring(Transition::INSTANT)
            .initial_progress(1.0)
            .z_index(LINT_OVERLAY_Z);

        tree.set_overlay(layer);
        *self.lint_overlay_cache.borrow_mut() = Some(snapshot);
    }

    fn clear_lint_overlay(&self, tree: &mut ViewTree) {
        if tree.overlay(LINT_OVERLAY_KEY).is_some() {
            tree.remove_overlay(LINT_OVERLAY_KEY);
        }
        self.lint_overlay_cache.borrow_mut().take();
    }

    /// Synchronizes the canvas keyboard navigation overlay layer against the
    /// current laid-out widget bounds (called from `after_layout` alongside
    /// [`Self::sync_selection_overlay`]).
    pub fn sync_focus_overlay(&self, tree: &mut ViewTree) {
        if !self.focus_overlay.get_untracked() {
            self.clear_focus_overlay(tree);
            return;
        }
        let Some(vp_id) = tree.find_view_by_key("canvas-viewport").or_else(|| {
            tree.find_view_by_key("canvas-surface")
                .and_then(|surface| tree.find_parent(surface))
        }) else {
            self.clear_focus_overlay(tree);
            return;
        };
        let Some(viewport) = tree.get_rendered_bounds(vp_id) else {
            self.clear_focus_overlay(tree);
            return;
        };

        let proj = self.project.get_untracked();
        let screen_idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(screen_idx) else {
            self.clear_focus_overlay(tree);
            return;
        };

        let active_states = self.active_states.get_untracked();
        let sel = self.selection.get_untracked();

        // Build per-artboard focus geometry so multi-artboard responsive views
        // show each breakpoint's live Tab order side-by-side.
        let artboard_specs: Vec<(usize, ResponsiveSizeClass, bool)> = if screen.is_overlay() {
            vec![(0, proj.breakpoints.classify(screen.width), true)]
        } else {
            let artboards = proj.effective_artboards(screen_idx);
            let active_ab = self
                .active_artboard
                .get_untracked()
                .min(artboards.len().saturating_sub(1));
            artboards
                .iter()
                .enumerate()
                .map(|(i, ab)| (i, proj.breakpoints.classify(ab.width), i == active_ab))
                .collect()
        };

        let mut artboards_geom = Vec::with_capacity(artboard_specs.len());
        let mut active_backtracks = 0usize;

        for (ab_idx, size_class, is_active) in artboard_specs {
            let map = crate::focus_overlay::analyze_screen_focus(
                &proj,
                screen,
                size_class,
                &active_states,
            );
            let node_key_for = |id: &str| {
                if is_active {
                    canvas_node_key(id)
                } else {
                    format!("canvas-ab-{ab_idx}-node-{id}")
                }
            };

            let mut stops_geom = Vec::with_capacity(map.stops.len());
            for stop in &map.stops {
                let key = node_key_for(&stop.node_id);
                if let Some(view_id) = tree.find_view_by_key(&key)
                    && let Some(rect) = tree.get_rendered_bounds(view_id)
                    && (rect.width > 0.0 || rect.height > 0.0)
                {
                    stops_geom.push(crate::focus_overlay::FocusStopGeometry {
                        order: stop.order,
                        node_id: stop.node_id.clone(),
                        kind: stop.kind,
                        in_repeater: stop.in_repeater,
                        rect,
                        selected: sel.contains(&stop.node_id),
                        announcement: stop.announcement.spoken.clone(),
                        needs_attention: stop.announcement.missing_label
                            || stop.announcement.missing_role,
                    });
                }
            }

            let mut selected_skipped = Vec::new();
            for skipped in &map.skipped_disabled {
                if !sel.contains(&skipped.node_id) {
                    continue;
                }
                let key = node_key_for(&skipped.node_id);
                if let Some(view_id) = tree.find_view_by_key(&key)
                    && let Some(rect) = tree.get_rendered_bounds(view_id)
                    && (rect.width > 0.0 || rect.height > 0.0)
                {
                    selected_skipped.push(crate::focus_overlay::SkippedStopGeometry {
                        node_id: skipped.node_id.clone(),
                        rect,
                    });
                }
            }

            let trap_banner = map.trap_hint.and_then(|hint| {
                tree.find_view_by_key("artboard")
                    .and_then(|id| tree.get_rendered_bounds(id))
                    .map(|rect| (rect, hint))
            });

            let ab_geom = crate::focus_overlay::ArtboardFocusGeometry {
                artboard_idx: ab_idx,
                is_active,
                stops: stops_geom,
                selected_skipped,
                trap_banner,
            };
            if is_active {
                active_backtracks = ab_geom.backtrack_count();
            }
            artboards_geom.push(ab_geom);
        }

        if self.focus_backtracks.get_untracked() != active_backtracks {
            self.focus_backtracks.set(active_backtracks);
        }

        let (vw, vh) = tree
            .cached_bounds()
            .map(|b| (b.width, b.height))
            .unwrap_or((viewport.x + viewport.width, viewport.y + viewport.height));

        let theme = ThemeContext::current_theme();
        let snapshot = crate::focus_overlay::FocusOverlaySnapshot {
            window_size: (vw, vh),
            viewport,
            palette: crate::focus_overlay::FocusOverlayPalette::from_theme(&*theme),
            artboards: artboards_geom,
        };

        if tree
            .overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .is_some()
            && self.focus_overlay_cache.borrow().as_ref() == Some(&snapshot)
        {
            return;
        }

        let overlay_view = crate::focus_overlay::build_focus_overlay(&snapshot, &*theme);
        let Ok(mut overlay_tree) = ViewTree::new(overlay_view) else {
            return;
        };
        if overlay_tree.compute_layout(vw, vh).is_err() {
            return;
        }

        let identity = ViewTransition {
            opacity: 1.0,
            scale: 1.0,
            scale_anchor: [0.5, 0.5],
            offset: [0.0, 0.0],
        };
        let layer = OverlayLayer::new(crate::focus_overlay::FOCUS_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(identity)
            .spring(Transition::INSTANT)
            .initial_progress(1.0)
            .z_index(crate::focus_overlay::FOCUS_OVERLAY_Z);

        tree.set_overlay(layer);
        *self.focus_overlay_cache.borrow_mut() = Some(snapshot);
    }

    fn clear_focus_overlay(&self, tree: &mut ViewTree) {
        if tree
            .overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .is_some()
        {
            tree.remove_overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY);
        }
        self.focus_overlay_cache.borrow_mut().take();
    }

    #[inline(never)]
    fn wrap_node_view_for_artboard(
        &self,
        node: &WidgetNode,
        widget_view: View,
        size_class: ResponsiveSizeClass,
        is_root: bool,
        artboard_idx: usize,
        is_active_artboard: bool,
    ) -> View {
        let id = node.id.0.clone();
        let eff_widget = node.effective_widget(size_class);
        let eff_style = node.effective_style(size_class);
        let is_container = eff_widget.is_container();
        let is_locked = node.locked;

        let mut wrapper_style = wrapper_layout_style(&eff_widget, &eff_style, is_root);
        // Keep an unsized `Widget::Image` wrapper matched to the image's own
        // intrinsic width so a default `Stretch` `VStack` does not pull the
        // selection box wider than the image.
        if let Widget::Image { source, .. } = eff_widget.as_ref()
            && eff_style.width.is_none()
            && !eff_style.flex_grow.is_some_and(|g| g > 0.0)
        {
            #[cfg(not(target_arch = "wasm32"))]
            let status = {
                let dir = self.project_dir();
                self.assets.borrow_mut().load_image(source, dir.as_deref())
            };
            #[cfg(target_arch = "wasm32")]
            let status = self.assets.borrow_mut().load_image(source);
            let sizing = crate::assets::ImageBoxSizing::for_canvas_node(&eff_style, &status);
            if matches!(sizing.width, Dimension::Px(_)) {
                wrapper_style.width = sizing.width;
            }
        }

        let node_key = if is_active_artboard {
            canvas_node_key(&id)
        } else {
            format!("canvas-ab-{artboard_idx}-node-{id}")
        };

        let mut wrapper = View::new()
            .key(node_key)
            .style(wrapper_style)
            .child(widget_view)
            .on_pointer_down({
                let selection = self.selection.clone();
                let active_artboard = self.active_artboard.clone();
                let id = id.clone();
                move |event| {
                    active_artboard.set(artboard_idx);
                    selection.update(|s| {
                        if event.modifiers.shift {
                            if s.contains(&id) {
                                s.remove(&id);
                            } else {
                                s.insert(id.clone());
                            }
                        } else {
                            s.clear();
                            s.insert(id.clone());
                        }
                    });
                    EventResult::Consume
                }
            });
        if !is_root {
            wrapper = wrapper
                .hover_style(StyleOverride::new().outline(1.0, SELECTION_COLOR.with_alpha(0.45)));
        }

        if is_container {
            wrapper = self.attach_drop_zone(wrapper, id.clone());
        } else if crate::assets::widget_accepts_icon_slot(&eff_widget) {
            wrapper = self.attach_icon_slot_drop_zone(wrapper, id.clone());
        } else if matches!(eff_widget.as_ref(), Widget::Image { .. }) {
            wrapper = self.attach_image_drop_zone(wrapper, id.clone());
        }

        // Make non-locked nodes draggable for reorder/reparent.
        // Uses the low-level View::draggable() (no hover animations).
        // Clicks still work: lumina's drag system fires on_pointer_down during
        // pending phase and dispatches on_click if the threshold isn't crossed.
        if !is_locked {
            let drag_data = DragData::new(CanvasDragPayload {
                node_id: id.clone(),
            });
            wrapper = wrapper.draggable(drag_data);
        }

        self.attach_context_menu(wrapper, id)
    }

    #[inline(never)]
    fn attach_drop_zone(&self, wrapper: View, id: String) -> View {
        let drop_highlight = StyleOverride::new()
            .border(2.0, SELECTION_COLOR.with_alpha(0.6))
            .background(SELECTION_COLOR.with_alpha(0.08));

        drop_zone(wrapper)
            .accepts_fn(|data| {
                data.get::<CanvasDragPayload>().is_some()
                    || data.get::<PaletteDragPayload>().is_some()
                    || data.get::<crate::assets::IconDragPayload>().is_some()
                    || data.get::<crate::assets::ImageDragPayload>().is_some()
            })
            .on_drop({
                let project = self.project.clone();
                let active_screen = self.active_screen.clone();
                let selection = self.selection.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let assets = self.assets.clone();
                #[cfg(not(target_arch = "wasm32"))]
                let project_file = self.project_file.clone();
                let container_id = id;
                move |data, _x, _y| {
                    if let Some(payload) = data.get::<CanvasDragPayload>() {
                        let dragged_id = payload.node_id.clone();
                        if dragged_id == container_id {
                            return EventResult::Propagate;
                        }
                        let idx = active_screen.get_untracked();
                        let target_id = container_id.clone();
                        let sel_id = dragged_id.clone();
                        let moved = edit::commit(&project, &undo, &toasts, move |proj| {
                            let Some(screen) = proj.screens.get_mut(idx) else {
                                return;
                            };
                            // State isolation: forbid dragging a state variant root out
                            // of its owner or dragging widgets across state boundaries.
                            if screen.root.find_state_root_owner(&dragged_id).is_some() {
                                return;
                            }
                            let dragged_scope: Vec<(String, String)> = screen
                                .root
                                .state_ancestry(&dragged_id)
                                .into_iter()
                                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                                .collect();
                            let target_scope: Vec<(String, String)> = screen
                                .root
                                .state_ancestry(&target_id)
                                .into_iter()
                                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                                .collect();
                            if dragged_scope != target_scope {
                                return;
                            }
                            if screen
                                .root
                                .find_node(&dragged_id)
                                .is_some_and(|d| d.is_ancestor_of(&target_id))
                            {
                                return;
                            };
                            let Some(removed) = screen.root.remove_node(&dragged_id) else {
                                return;
                            };
                            if let Some(target) = screen.root.find_node_mut(&target_id) {
                                target.children.push(removed);
                            }
                        });
                        if moved {
                            selection.update(|s| {
                                s.clear();
                                s.insert(sel_id);
                            });
                        }
                    } else if let Some(payload) = data.get::<PaletteDragPayload>() {
                        let new_node = payload.to_node();
                        let new_id = new_node.id.0.clone();
                        let idx = active_screen.get_untracked();
                        let target_id = container_id.clone();
                        if edit::commit(&project, &undo, &toasts, move |proj| {
                            if let Some(screen) = proj.screens.get_mut(idx)
                                && let Some(target) = screen.root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }) {
                            selection.update(|s| {
                                s.clear();
                                s.insert(new_id);
                            });
                        }
                    } else if let Some(payload) = data.get::<crate::assets::IconDragPayload>() {
                        let new_node = WidgetNode::new(Widget::Icon {
                            name: payload.icon_name.clone(),
                            size: Some(24.0),
                            color: None,
                        });
                        let new_id = new_node.id.0.clone();
                        let idx = active_screen.get_untracked();
                        let target_id = container_id.clone();
                        if edit::commit(&project, &undo, &toasts, move |proj| {
                            if let Some(screen) = proj.screens.get_mut(idx)
                                && let Some(target) = screen.root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }) {
                            selection.update(|s| {
                                s.clear();
                                s.insert(new_id);
                            });
                        }
                    } else if let Some(payload) = data.get::<crate::assets::ImageDragPayload>() {
                        let alt = payload
                            .source
                            .rsplit(['/', '\\'])
                            .next()
                            .unwrap_or("Image")
                            .split('.')
                            .next()
                            .unwrap_or("Image")
                            .to_string();
                        let idx = active_screen.get_untracked();
                        let max_extent = project
                            .get_untracked()
                            .screens
                            .get(idx)
                            .map(|s| {
                                (
                                    (s.width - 48.0).clamp(120.0, 360.0),
                                    (s.height - 48.0).clamp(120.0, 360.0),
                                )
                            })
                            .unwrap_or((360.0, 360.0));
                        #[cfg(not(target_arch = "wasm32"))]
                        let img_dims = {
                            let dir = project_file.as_ref().and_then(|pf| {
                                pf.borrow()
                                    .path
                                    .as_deref()
                                    .and_then(|p| p.parent())
                                    .map(|p| p.to_path_buf())
                            });
                            match assets
                                .borrow_mut()
                                .load_image(&payload.source, dir.as_deref())
                            {
                                crate::assets::ImageAssetStatus::Loaded(l) => l.dimensions,
                                _ => None,
                            }
                        };
                        #[cfg(target_arch = "wasm32")]
                        let img_dims = {
                            let _ = &assets;
                            None
                        };
                        let (init_w, init_h) =
                            crate::assets::image_initial_dimensions(img_dims, max_extent);
                        let new_node = WidgetNode::new(Widget::Image {
                            source: payload.source.clone(),
                            fit: Some(crate::description::ImageFit::Contain),
                            alt,
                            tint: None,
                            corner_radius: None,
                        })
                        .with_style(NodeStyle {
                            width: Some(crate::description::Dimension::Px(init_w)),
                            height: Some(crate::description::Dimension::Px(init_h)),
                            ..Default::default()
                        });
                        let new_id = new_node.id.0.clone();
                        let target_id = container_id.clone();
                        if edit::commit(&project, &undo, &toasts, move |proj| {
                            if let Some(screen) = proj.screens.get_mut(idx)
                                && let Some(target) = screen.root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }) {
                            selection.update(|s| {
                                s.clear();
                                s.insert(new_id);
                            });
                        }
                    }
                    EventResult::Consume
                }
            })
            .highlight_style(drop_highlight)
            .build()
    }

    #[inline(never)]
    fn attach_icon_slot_drop_zone(&self, wrapper: View, id: String) -> View {
        let drop_highlight = StyleOverride::new()
            .border(2.0, SELECTION_COLOR.with_alpha(0.75))
            .background(SELECTION_COLOR.with_alpha(0.12));

        drop_zone(wrapper)
            .accepts_fn(|data| data.get::<crate::assets::IconDragPayload>().is_some())
            .on_drop({
                let project = self.project.clone();
                let active_screen = self.active_screen.clone();
                let selection = self.selection.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let target_id = id;
                move |data, _x, _y| {
                    let Some(payload) = data.get::<crate::assets::IconDragPayload>() else {
                        return EventResult::Propagate;
                    };
                    let icon_name = payload.icon_name.clone();
                    let idx = active_screen.get_untracked();
                    let tid = target_id.clone();
                    let assigned = edit::commit(&project, &undo, &toasts, move |proj| {
                        if let Some(screen) = proj.screens.get_mut(idx)
                            && let Some(node) = screen.root.find_node_mut(&tid)
                        {
                            crate::assets::assign_icon_to_widget(&mut node.widget, &icon_name);
                        }
                    });
                    if assigned {
                        selection.update(|s| {
                            s.clear();
                            s.insert(target_id.clone());
                        });
                        toasts.show(
                            widgets::toast(format!("Assigned icon \"{}\"", payload.icon_name))
                                .variant(widgets::ToastVariant::Success),
                            std::time::Duration::from_secs(2),
                        );
                    }
                    EventResult::Consume
                }
            })
            .highlight_style(drop_highlight)
            .build()
    }

    #[inline(never)]
    fn attach_image_drop_zone(&self, wrapper: View, id: String) -> View {
        let drop_highlight = StyleOverride::new()
            .border(2.0, SELECTION_COLOR.with_alpha(0.75))
            .background(SELECTION_COLOR.with_alpha(0.12));

        drop_zone(wrapper)
            .accepts_fn(|data| data.get::<crate::assets::ImageDragPayload>().is_some())
            .on_drop({
                let project = self.project.clone();
                let active_screen = self.active_screen.clone();
                let selection = self.selection.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let target_id = id;
                move |data, _x, _y| {
                    let Some(payload) = data.get::<crate::assets::ImageDragPayload>() else {
                        return EventResult::Propagate;
                    };
                    let new_source = payload.source.clone();
                    let idx = active_screen.get_untracked();
                    let tid = target_id.clone();
                    let updated = edit::commit(&project, &undo, &toasts, move |proj| {
                        if let Some(screen) = proj.screens.get_mut(idx)
                            && let Some(node) = screen.root.find_node_mut(&tid)
                            && let Widget::Image { source, .. } = &mut node.widget
                        {
                            *source = new_source;
                        }
                    });
                    if updated {
                        selection.update(|s| {
                            s.clear();
                            s.insert(target_id.clone());
                        });
                    }
                    EventResult::Consume
                }
            })
            .highlight_style(drop_highlight)
            .build()
    }

    #[inline(never)]
    fn attach_context_menu(&self, wrapper: View, id: String) -> View {
        // ── Context menu (right-click) ──────────────────────────────────
        // Each node writes to the shared context menu signals. The single
        // ContextMenuRegistration on the viewport builds items dynamically.
        wrapper.on_context_menu({
            let selection = self.selection.clone();
            let ctx_target = self.ctx_target.clone();
            let ctx_visible = self.ctx_visible.clone();
            let ctx_position = self.ctx_position.clone();
            move |e| {
                // Select this node if not already in the selection
                selection.update(|s| {
                    if !s.contains(&id) {
                        s.clear();
                        s.insert(id.clone());
                    }
                });
                ctx_target.set(Some(id.clone()));
                ctx_position.set((e.x, e.y));
                ctx_visible.set(true);
                EventResult::Consume
            }
        })
    }
}

// =============================================================================
// Canvas Chrome Helpers
// =============================================================================

#[inline(never)]
fn build_artboard(
    content: View,
    screen_width: f32,
    screen_height: f32,
    artboard_bg: Color,
) -> View {
    // Artboard — the bounded app viewport showing screen dimensions.
    // No extra padding here: the screen's own root node owns its insets so
    // the canvas matches the exported window 1:1.
    View::new()
        .key("artboard")
        .style(
            Style::new()
                .width(screen_width)
                .height(screen_height)
                .background(artboard_bg)
                .corner_radius(Radius::Px(12.0))
                .border(1.0, Color::hex(0x808080).with_alpha(0.2))
                .overflow(Overflow::Hidden)
                .column()
                .gap(Space::Px(0.0)),
        )
        .child(content)
}

#[inline(never)]
fn build_canvas_surface_units(
    units: Vec<View>,
    pan_x: f32,
    pan_y: f32,
    zoom: f32,
    panning: bool,
) -> View {
    let mut surface_style = Style::new()
        .absolute()
        .left(pan_x)
        .top(pan_y)
        .subtree_scale(zoom);
    if panning {
        surface_style.inert = true;
    }
    View::new()
        .key("canvas-surface")
        .style(surface_style)
        .children(units)
}

/// Shared project context needed while rendering canvas widgets.
struct RenderContext<'a> {
    theme: &'a dyn Theme,
    materials: &'a BTreeMap<String, MaterialDef>,
    scheme: ColorScheme,
    size_class: ResponsiveSizeClass,
    font_scale: f32,
    color_vision: crate::a11y_audit::ColorVisionMode,
    error_preview: Option<&'a HashSet<String>>,
    assets: &'a RefCell<crate::assets::AssetStore>,
    custom_widgets: Option<&'a RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))]
    project_dir: Option<&'a std::path::Path>,
}

/// Renders the active screen of `project` as a non-interactive preview surface
/// for use as a backdrop behind the Materials view's interactive stage card.
pub fn render_screen_backdrop(project: &Project, screen_idx: usize) -> View {
    let app_theme = resolve_project_theme(project);
    render_screen_with_theme(
        project,
        screen_idx,
        app_theme.as_ref(),
        project.active_color_scheme(),
    )
}

/// Renders the active screen of `project` using an explicit `theme` and
/// `scheme` (used by the Theme Editor's Current Screen stage to preview either
/// Light or Dark poles live).
pub(crate) fn render_screen_with_theme(
    project: &Project,
    screen_idx: usize,
    theme: &dyn Theme,
    scheme: ColorScheme,
) -> View {
    let size_class = project
        .screens
        .get(screen_idx)
        .or_else(|| project.screens.first())
        .map(|s| project.breakpoints.classify(s.width))
        .unwrap_or(ResponsiveSizeClass::Regular);
    render_screen_with_theme_at_class(project, screen_idx, theme, scheme, size_class)
}

fn render_screen_with_theme_at_class(
    project: &Project,
    screen_idx: usize,
    theme: &dyn Theme,
    scheme: ColorScheme,
    size_class: ResponsiveSizeClass,
) -> View {
    let bg = theme.colors().background;
    let assets = RefCell::new(crate::assets::AssetStore::new());
    let screen = project
        .screens
        .get(screen_idx)
        .or_else(|| project.screens.first());
    let ctx = RenderContext {
        theme,
        materials: &project.materials,
        scheme,
        size_class,
        font_scale: 1.0,
        color_vision: crate::a11y_audit::ColorVisionMode::Normal,
        error_preview: None,
        assets: &assets,
        custom_widgets: None,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: None,
    };
    let content = match screen {
        Some(s) => render_preview_subtree(&s.root, &ctx, None),
        None => View::new(),
    };
    View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .height_percent(100.0)
                .background(bg)
                .overflow(Overflow::Hidden)
                .column()
                .gap(Space::Px(0.0)),
        )
        .child(content)
}

/// Measures logical-pixel layout bounds for every visible widget on `screen_idx`
/// without initializing a window or GPU surface (used by headless CLI audits §4.4).
pub(crate) fn measure_screen_bounds_headless(
    project: &Project,
    screen_idx: usize,
) -> std::collections::HashMap<String, Rect> {
    let mut bounds = std::collections::HashMap::new();
    let Some(screen) = project.screens.get(screen_idx) else {
        return bounds;
    };
    let theme = resolve_project_theme(project);
    let scheme = project.active_color_scheme();
    let size_class = project.breakpoints.classify(screen.width);
    let view = render_screen_with_theme_at_class(project, screen_idx, &*theme, scheme, size_class);
    let Ok(mut tree) = ViewTree::new(view) else {
        return bounds;
    };
    if tree
        .compute_layout(screen.width.max(1.0), screen.height.max(1.0))
        .is_err()
    {
        return bounds;
    }
    for id in screen.root.all_ids() {
        let key = format!("preview-node-{id}");
        if let Some(view_id) = tree.find_view_by_key(&key)
            && let Some(rect) = tree.get_bounds(view_id)
        {
            bounds.insert(id, rect);
        }
    }
    bounds
}

/// Active repeater item context while rendering a template instance on canvas.
#[derive(Clone, Copy)]
struct RepeaterSampleCtx<'a> {
    item_var: &'a str,
    sample: Option<&'a serde_json::Value>,
    copy_index: usize,
}

#[inline(never)]
fn build_node_widget(
    node: &WidgetNode,
    child_views: Vec<View>,
    ctx: &RenderContext<'_>,
    is_root: bool,
    repeater_ctx: Option<RepeaterSampleCtx<'_>>,
) -> View {
    let preview_validation = if ctx
        .error_preview
        .is_some_and(|set| set.contains(&node.id.0))
        && node.has_validation()
    {
        node.validation.first().map(|r| {
            let msg = if r.message.is_empty() {
                r.rule.default_message()
            } else {
                r.message.clone()
            };
            lumina_ui::ValidationResult::Error(msg)
        })
    } else {
        None
    };

    let resp_widget = node.effective_widget(ctx.size_class);
    let bound_widget = repeater_ctx.and_then(|rctx| {
        crate::description::resolve_bound_widget(node, rctx.item_var, rctx.sample, rctx.copy_index)
    });
    let eff_widget: &Widget = bound_widget.as_ref().unwrap_or(resp_widget.as_ref());
    let mut eff_style = node.effective_style(ctx.size_class);
    if (ctx.font_scale - 1.0).abs() > 0.001
        && let Some(sz) = eff_style.font_size
    {
        eff_style.to_mut().font_size = Some(sz * ctx.font_scale);
    }
    if ctx.color_vision != crate::a11y_audit::ColorVisionMode::Normal {
        crate::a11y_audit::simulate_node_style_colors(eff_style.to_mut(), ctx.color_vision);
    }

    // Render the widget visual (pointer-events disabled), themed with the app theme.
    // Empty containers get a placeholder instead of the invisible zero-sized widget.
    let mut widget_view = if eff_widget.is_container() && node.children.is_empty() {
        build_empty_container_placeholder(eff_widget.type_name(), is_root, ctx.theme)
    } else {
        render_widget_with_validation(eff_widget, &eff_style, child_views, ctx, preview_validation)
    };

    // Containers stretch to fill their wrapper's height when the wrapper is
    // height-constrained (root artboard, explicit height, or vertical grow).
    if is_root
        || eff_style.height.is_some()
        || (eff_style.flex_grow.is_some() && eff_widget.is_container())
    {
        let explicit_min_h = eff_style.min_height;
        let clamp_min_h = is_root || matches!(eff_widget, Widget::ScrollView);
        widget_view = widget_view.with_style(move |mut s| {
            s.flex_grow = 1.0;
            if let Some(mh) = explicit_min_h {
                s.min_height = mh;
            } else if clamp_min_h {
                s.min_height = Dimension::Px(0.0);
            }
            s
        });
    }
    widget_view
}

#[inline(never)]
fn append_repeater_previews(
    node: &WidgetNode,
    views: &mut Vec<View>,
    ctx: &RenderContext<'_>,
    selection: Option<&Signal<HashSet<String>>>,
) {
    let Some(repeater) = &node.repeater else {
        return;
    };

    #[cfg(feature = "profiler")]
    let repeater_start = Instant::now();

    let count = repeater.preview_len();
    for i in 1..count {
        let rctx = RepeaterSampleCtx {
            item_var: &repeater.item_var,
            sample: repeater.sample_item(i),
            copy_index: i,
        };
        for child in &node.children {
            if child.is_hidden_at(ctx.size_class) {
                continue;
            }
            views.push(preview_copy_view(child, i, ctx, rctx, selection));
        }
    }

    #[cfg(feature = "profiler")]
    {
        let dur = repeater_start.elapsed();
        // Only record if the repeater actually expanded copies (avoid noise)
        if dur.as_micros() > 5 {
            lumina_ui::record_build_phase("canvas:repeater_expand", dur);
        }
    }
}

// =============================================================================
// Widget Rendering
// =============================================================================

/// What a hidden node draws: nothing, in no space.
#[inline(never)]
fn hidden_node_view() -> View {
    View::new().style(Style::new().size(0.0, 0.0))
}

/// Renders a non-interactive preview subtree for repeater copies without
/// selection wrappers, outlines, handles, or pointer handlers.
///
/// Iterative post-order so a repeater wrapping a maximally deep subtree keeps
/// O(1) stack usage.
fn render_preview_subtree(
    root: &WidgetNode,
    ctx: &RenderContext<'_>,
    repeater_ctx: Option<RepeaterSampleCtx<'_>>,
) -> View {
    struct Frame<'a> {
        node: &'a WidgetNode,
        next_child: usize,
        child_views: Vec<View>,
        repeater_ctx: Option<RepeaterSampleCtx<'a>>,
    }

    let mut current = Frame {
        node: root,
        next_child: 0,
        child_views: Vec::with_capacity(root.children.len()),
        repeater_ctx,
    };
    let mut parents: Vec<Frame<'_>> = Vec::new();

    loop {
        if current.next_child == 0 && current.node.is_hidden_at(ctx.size_class) {
            let view = hidden_node_view();
            if let Some(mut parent) = parents.pop() {
                parent.child_views.push(view);
                current = parent;
                continue;
            }
            return view;
        }

        if current.next_child < current.node.children.len() {
            let child = &current.node.children[current.next_child];
            current.next_child += 1;
            let child_rctx = if let Some(rep) = &current.node.repeater {
                Some(RepeaterSampleCtx {
                    item_var: &rep.item_var,
                    sample: rep.sample_item(0),
                    copy_index: 0,
                })
            } else {
                current.repeater_ctx
            };
            let next = Frame {
                node: child,
                next_child: 0,
                child_views: Vec::with_capacity(child.children.len()),
                repeater_ctx: child_rctx,
            };
            parents.push(std::mem::replace(&mut current, next));
            continue;
        }

        let view = build_preview_node(current.node, current.child_views, ctx, current.repeater_ctx);
        if let Some(mut parent) = parents.pop() {
            parent.child_views.push(view);
            current = parent;
        } else {
            return view;
        }
    }
}

#[inline(never)]
fn build_preview_node(
    node: &WidgetNode,
    child_views: Vec<View>,
    ctx: &RenderContext<'_>,
    repeater_ctx: Option<RepeaterSampleCtx<'_>>,
) -> View {
    let widget_view = build_node_widget(node, child_views, ctx, false, repeater_ctx);
    let wrapped = wrap_preview_node(node, widget_view, ctx.size_class);
    if repeater_ctx.is_none() {
        wrapped.key(format!("preview-node-{}", node.id.0))
    } else {
        wrapped
    }
}

#[inline(never)]
fn wrap_preview_node(
    node: &WidgetNode,
    widget_view: View,
    size_class: ResponsiveSizeClass,
) -> View {
    let eff_widget = node.effective_widget(size_class);
    let eff_style = node.effective_style(size_class);
    let mut style = wrapper_layout_style(&eff_widget, &eff_style, false);
    style.inert = true;
    View::new().style(style).child(widget_view)
}

/// One faded copy of a repeater's template child, the `copy`th after the
/// template itself. Clicking any preview copy selects the template node (§1.13).
#[inline(never)]
fn preview_copy_view(
    child: &WidgetNode,
    copy: usize,
    ctx: &RenderContext<'_>,
    repeater_ctx: RepeaterSampleCtx<'_>,
    selection: Option<&Signal<HashSet<String>>>,
) -> View {
    let mut view = render_preview_subtree(child, ctx, Some(repeater_ctx))
        .key(format!("rep-{}-{}", copy - 1, child.id.0))
        .with_style(|mut s| {
            // Use `subtree_opacity` (not `opacity`) so the entire preview copy
            // subtree — text, badges, borders, controls — dims uniformly.
            s.subtree_opacity = 0.6;
            if selection.is_some() {
                s.inert = false;
            }
            s
        });
    if let Some(sel) = selection {
        let sel = sel.clone();
        let template_id = child.id.0.clone();
        view = view.on_click_event(move |_| {
            sel.set(HashSet::from([template_id.clone()]));
            EventResult::Consume
        });
    }
    view
}

/// Computes the outer layout/flex style for a canvas selection wrapper so the
/// node participates in its parent container identically to the exported app.
///
/// Without forwarding outer sizing (`width`, `height`, `flex_grow`, `margin`,
/// and intrinsic fill rules for `Spacer`/`Divider`/`Slider`/`ProgressBar`),
/// a bare `View::new()` wrapper breaks `Spacer`, `width: 100%`, and `flex_grow`.
#[inline(never)]
fn wrapper_layout_style(widget: &Widget, style: &NodeStyle, is_root: bool) -> Style {
    let mut s = Style::new().gap(Space::Px(0.0));
    s.flex_direction = lumina::FlexDirection::Column;
    s.align_items = lumina::AlignItems::Stretch;

    if is_root {
        s.width = Dimension::Percent(100.0);
        s.height = Dimension::Percent(100.0);
    }

    match widget {
        Widget::Spacer { min_size } => {
            s.flex_grow = 1.0;
            if let Some(min) = min_size {
                s.min_width = Dimension::Px(*min);
                s.min_height = Dimension::Px(*min);
            }
        }
        Widget::Divider { vertical, .. } => {
            if *vertical {
                s.height = Dimension::Percent(100.0);
            } else {
                s.width = Dimension::Percent(100.0);
            }
            s.flex_shrink = 0.0;
        }
        Widget::ProgressBar { .. } | Widget::Slider { .. } | Widget::Table { .. } => {
            s.width = Dimension::Percent(100.0);
        }
        Widget::ScrollView => {
            s.min_height = Dimension::Px(0.0);
            s.overflow = Overflow::Hidden;
        }
        _ => {}
    }

    if let Some(w) = style.width {
        s.width = w;
    }
    if let Some(h) = style.height {
        s.height = h;
    }
    if let Some(mw) = style.min_width {
        s.min_width = mw;
    }
    if let Some(mh) = style.min_height {
        s.min_height = mh;
    }
    if let Some(mw) = style.max_width {
        s.max_width = mw;
    }
    if let Some(mh) = style.max_height {
        s.max_height = mh;
    }
    if let Some(ref m) = style.margin {
        let [top, right, bottom, left] = m.to_array();
        s = s.margin_edges(top, right, bottom, left);
    }
    if let Some(fg) = style.flex_grow {
        s.flex_grow = fg;
    }
    if let Some(fs) = style.flex_shrink {
        s.flex_shrink = fs;
    }

    s
}

/// Renders a Widget to a View, with children provided for containers.
///
/// All rendered widgets have pointer events disabled so clicks pass through
/// to the canvas selection layer. Widgets are themed with the project's app
/// theme so they look as they will at runtime, not like Studio chrome.
///
/// Dispatches to small out-of-line helpers per widget category so an
/// unoptimized build does not reserve stack slots for every widget arm at once.
#[inline(never)]
fn render_widget(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
) -> View {
    render_widget_with_validation(widget, style, children, ctx, None)
}

#[inline(never)]
fn render_widget_with_validation(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
) -> View {
    let theme = ctx.theme;
    let resolved_material = style
        .material
        .as_ref()
        .and_then(|r| r.resolve(ctx.materials, ctx.scheme));
    let view = match widget {
        Widget::VStack { .. }
        | Widget::HStack { .. }
        | Widget::ZStack
        | Widget::Spacer { .. }
        | Widget::Divider { .. }
        | Widget::ScrollView
        | Widget::SplitView { .. }
        | Widget::Panel { .. }
        | Widget::Toolbar
        | Widget::StatusBar => {
            render_layout_widget(widget, children, theme, resolved_material.as_ref())
        }

        Widget::Button { .. }
        | Widget::Checkbox { .. }
        | Widget::Toggle { .. }
        | Widget::RadioGroup { .. }
        | Widget::Slider { .. }
        | Widget::TextInput { .. }
        | Widget::TextArea { .. }
        | Widget::NumberInput { .. }
        | Widget::ColorPicker
        | Widget::Select { .. } => render_input_widget(widget, style, ctx, validation),

        Widget::Label { .. }
        | Widget::Image { .. }
        | Widget::Icon { .. }
        | Widget::Tabs { .. }
        | Widget::ProgressBar { .. }
        | Widget::Badge { .. }
        | Widget::Chip { .. }
        | Widget::Spinner { .. }
        | Widget::RichLabel { .. }
        | Widget::IconButton { .. }
        | Widget::Menu { .. }
        | Widget::Breadcrumb { .. }
        | Widget::MenuBar { .. }
        | Widget::Custom { .. } => render_display_and_chrome_widget(widget, style, ctx),

        Widget::Table { columns, row_count } => render_table_widget(columns, *row_count, theme),
        Widget::TreeView {
            items, item_icons, ..
        } => render_tree_view_widget(items, item_icons, ctx),
        Widget::ListView { items } => render_list_view_widget(items, theme),
    };

    // Panel already received `resolved_material` via `Panel::material(..)`.
    let apply_material = if matches!(widget, Widget::Panel { .. }) {
        None
    } else {
        resolved_material
    };
    let view = apply_node_style(view, style, apply_material);

    // Container chrome disables only its own pointer hit-testing so user child
    // selection wrappers stay clickable. Leaf widgets hold no user children —
    // every descendant is internal widget chrome (radio options, checkbox boxes,
    // tabs, steppers, slider thumbs, resize grips) and must be inert so hover,
    // click, cursor, and Tab focus never leak into canvas previews.
    let is_container = widget.is_container();
    view.with_style(|mut s| {
        if is_container {
            s.pointer_events = false;
        } else {
            s.inert = true;
        }
        s
    })
}

#[inline(never)]
fn render_layout_widget(
    widget: &Widget,
    children: Vec<View>,
    theme: &dyn Theme,
    material: Option<&lumina::Material>,
) -> View {
    match widget {
        Widget::VStack { gap } => {
            let mut s = vstack(children);
            if let Some(g) = gap {
                s = s.gap(Space::Px(*g));
            }
            s.build()
        }
        Widget::HStack { gap } => {
            let mut s = hstack(children);
            if let Some(g) = gap {
                s = s.gap(Space::Px(*g));
            }
            s.build()
        }
        Widget::ZStack => zstack(children).build(),
        Widget::Spacer { min_size } => match min_size {
            Some(min) => spacer().min(*min).into(),
            None => spacer().into(),
        },
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => {
            let mut d = if *vertical {
                lumina_ui::layout::Divider::vertical()
            } else {
                divider()
            };
            if let Some(t) = thickness {
                d = d.thickness(*t);
            }
            if let Some(c) = color.as_ref().and_then(|cv| cv.to_color()) {
                d = d.color(c);
            }
            d.build()
        }
        Widget::ScrollView => {
            // Render as a clipped vstack (full scroll_view needs runtime state)
            vstack(children)
                .build()
                .role(lumina::Role::ScrollView)
                .with_style(|mut s| {
                    s.overflow = Overflow::Hidden;
                    s.min_height = Dimension::Px(0.0);
                    s
                })
        }
        Widget::SplitView { ratio: _, vertical } => {
            // Simplified: layout children side-by-side or stacked
            if *vertical {
                vstack(children).build()
            } else {
                hstack(children).build()
            }
        }
        Widget::Panel { glass } => {
            let mut p = widgets::panel().theme(theme);
            if let Some(mat) = material {
                p = p.material(mat.clone());
            } else if let Some(blur) = glass {
                p = p.glass(*blur);
            }
            p.build(children)
        }
        Widget::Toolbar => hstack(children).gap(Space::Sm).build(),
        Widget::StatusBar => hstack(children).gap(Space::Md).build(),
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_input_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
) -> View {
    let theme = ctx.theme;
    match widget {
        Widget::Button {
            text,
            variant,
            icon: icon_name,
        } => {
            let ui_variant = match variant {
                ButtonVariant::Primary => UiButtonVariant::Primary,
                ButtonVariant::Secondary => UiButtonVariant::Secondary,
                ButtonVariant::Ghost => UiButtonVariant::Ghost,
                ButtonVariant::Danger => UiButtonVariant::Danger,
            };
            let resolved_icon = icon_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .and_then(|name| ctx.assets.borrow().icons.resolve(name));
            let mut b = widgets::button(text).variant(ui_variant).theme(theme);
            if let Some(ref res) = resolved_icon
                && let Some(src) = res.as_icon_source()
            {
                b = b.icon(src);
            } else if let Some(name) = icon_name.as_deref().filter(|s| !s.trim().is_empty())
                && resolved_icon.is_none()
            {
                b = b.icon(widgets::IconSource::glyph(
                    name.chars().next().unwrap_or('\u{2022}'),
                ));
            }
            if let Some(ts) = resolved_text(style, theme) {
                b = b.font_size(ts.size).font_weight(ts.weight);
            } else if let Some(size) = style.font_size {
                b = b.font_size(size);
            }
            if let Some(DescFontWeight::Bold) = style.font_weight {
                b = b.font_weight(FontWeight::Bold);
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(ref res) = resolved_icon
                && res.as_icon_source().is_none()
            {
                let tc = theme.colors();
                let (bg, fg, border_col) = match variant {
                    ButtonVariant::Primary => (tc.primary, Color::WHITE, tc.primary),
                    ButtonVariant::Danger => (tc.error, Color::WHITE, tc.error),
                    ButtonVariant::Secondary => (tc.surface_elevated, tc.text, tc.border),
                    ButtonVariant::Ghost => (Color::TRANSPARENT, tc.text, Color::TRANSPARENT),
                };
                let fsize = style
                    .font_size
                    .or_else(|| resolved_text(style, theme).map(|t| t.size))
                    .unwrap_or(13.0);
                return View::new()
                    .style(
                        Style::new()
                            .row()
                            .align(AlignItems::Center)
                            .justify(JustifyContent::Center)
                            .padding_vh(Space::Px(6.0), Space::Px(12.0))
                            .background(bg)
                            .border(1.0, border_col)
                            .corner_radius(Radius::Md),
                    )
                    .child(crate::assets::render_button_with_dynamic_icon(
                        text, res, fg, fsize,
                    ));
            }
            b.build()
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => widgets::checkbox(*checked, lbl).theme(theme).build(),
        Widget::Toggle { label: lbl, on } => {
            let sig = Signal::new(*on);
            widgets::toggle(&sig, lbl).theme(theme).build()
        }
        Widget::RadioGroup { options, selected } => {
            let sig = Signal::new(*selected);
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            widgets::radio_group(&option_refs, &sig)
                .theme(theme)
                .build()
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            let sig = Signal::new(*value);
            let mut s = widgets::slider(&sig).range(*min, *max).theme(theme);
            if let Some(st) = step {
                s = s.step(*st);
            }
            s.build()
        }
        Widget::TextInput { placeholder, value } => {
            let state = TextFieldState::new(value);
            let mut ti = widgets::text_input(&state).theme(theme);
            if !placeholder.is_empty() {
                ti = ti.placeholder(placeholder);
            }
            if let Some(v) = validation {
                ti = ti.validation(v);
            }
            ti.build()
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            let state = TextFieldState::new(value);
            let mut ta = widgets::text_area(&state).theme(theme);
            if !placeholder.is_empty() {
                ta = ta.placeholder(placeholder);
            }
            if let Some(r) = rows {
                ta = ta.rows(*r);
            }
            if let Some(v) = validation {
                ta = ta.validation(v);
            }
            ta.build()
        }
        Widget::NumberInput {
            value,
            min: _,
            max: _,
            step,
            precision,
        } => {
            let state = NumberInputState::new(*value);
            let mut ni = widgets::number_input(&state).theme(theme);
            if let Some(st) = step {
                ni = ni.step(*st);
            }
            if let Some(p) = precision {
                ni = ni.precision(*p);
            }
            if let Some(v) = validation {
                ni = ni.validation(v);
            }
            ni.build()
        }
        Widget::ColorPicker => {
            // Simplified: show a color swatch placeholder
            View::new().style(
                Style::new()
                    .size(32.0, 32.0)
                    .background(Color::hex(0xFF6600))
                    .corner_radius(Radius::Px(4.0)),
            )
        }
        Widget::Select {
            options,
            selected,
            placeholder: _,
        } => {
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            let mut sel = widgets::select_static(&option_refs, *selected).theme(theme);
            if let Some(v) = validation {
                sel = sel.validation(v);
            }
            sel.build()
        }
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_display_and_chrome_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
) -> View {
    let theme = ctx.theme;
    match widget {
        Widget::Label { text } => {
            let mut l = label(text);
            if let Some(ts) = resolved_text(style, theme) {
                l = l.typography(ts);
            } else if let Some(size) = style.font_size {
                l = l.font_size(size);
            }
            if let Some(DescFontWeight::Bold) = style.font_weight {
                l = l.weight(FontWeight::Bold);
            }
            let color = style
                .text_color
                .as_ref()
                .and_then(|c| c.to_color())
                .unwrap_or(theme.colors().text);
            l = l.color(color);
            l.build()
        }
        Widget::Image {
            source,
            fit,
            alt,
            tint,
            corner_radius,
        } => {
            #[cfg(not(target_arch = "wasm32"))]
            let status = ctx.assets.borrow_mut().load_image(source, ctx.project_dir);
            #[cfg(target_arch = "wasm32")]
            let status = ctx.assets.borrow_mut().load_image(source);
            let sizing = crate::assets::ImageBoxSizing::for_canvas_node(style, &status);
            crate::assets::render_image_view(
                &status,
                source,
                alt,
                *fit,
                tint.as_ref(),
                *corner_radius,
                sizing,
                theme,
            )
        }
        Widget::Icon { name, size, color } => {
            let sz = size.unwrap_or(24.0);
            let tint = color
                .as_ref()
                .and_then(|c| c.to_color())
                .unwrap_or(theme.colors().text);
            let store = ctx.assets.borrow();
            crate::assets::render_icon_by_name(&store.icons, name, sz, tint)
        }
        Widget::Tabs { labels, active } => {
            let sig = Signal::new(*active);
            let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            widgets::tabs(&label_refs, &sig).theme(theme).build()
        }
        Widget::ProgressBar { value, label: lbl } => {
            let mut pb = widgets::progress_bar(*value).theme(theme);
            if let Some(l) = lbl {
                pb = pb.label(l);
            }
            pb.build()
        }
        Widget::Badge { text, variant } => {
            let ui_variant = match variant {
                BadgeVariant::Default => widgets::BadgeVariant::Default,
                BadgeVariant::Success => widgets::BadgeVariant::Success,
                BadgeVariant::Warning => widgets::BadgeVariant::Warning,
                BadgeVariant::Error => widgets::BadgeVariant::Error,
            };
            let mut b = widgets::badge(text).variant(ui_variant).theme(theme);
            if let Some(ts) = resolved_text(style, theme) {
                b = b.font_size(ts.size).font_weight(ts.weight);
            } else if let Some(size) = style.font_size {
                b = b.font_size(size);
            }
            if let Some(DescFontWeight::Bold) = style.font_weight {
                b = b.font_weight(FontWeight::Bold);
            }
            b.build()
        }
        Widget::Chip { text, selected } => {
            let mut c = widgets::chip(text).selected(*selected).theme(theme);
            if let Some(ts) = resolved_text(style, theme) {
                c = c.font_size(ts.size).font_weight(ts.weight);
            } else if let Some(size) = style.font_size {
                c = c.font_size(size);
            }
            if let Some(DescFontWeight::Bold) = style.font_weight {
                c = c.font_weight(FontWeight::Bold);
            }
            c.build()
        }
        Widget::Breadcrumb { segments, .. } => {
            let seg_refs: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
            widgets::breadcrumb(&seg_refs).theme(theme).build()
        }
        Widget::MenuBar { labels } => {
            let bar_items: Vec<widgets::MenuBarItem> = labels
                .iter()
                .map(|l| widgets::menu_bar_item(l, vec![]))
                .collect();
            widgets::menu_bar(bar_items).theme(theme).build()
        }
        Widget::Spinner { size, label: lbl } => {
            let mut s = widgets::spinner().theme(theme);
            if let Some(sz) = size {
                s = s.size(*sz);
            }
            if let Some(l) = lbl {
                s = s.label(l);
            }
            s.build()
        }
        Widget::RichLabel { text } => {
            let rt = lumina::RichText::new().text(text);
            widgets::rich_label(rt).theme(theme).build()
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => {
            let sz = size.unwrap_or(20.0);
            let resolved = ctx.assets.borrow().icons.resolve(icon_name);
            if let Some(ref res) = resolved {
                if let Some(src) = res.as_icon_source() {
                    widgets::icon_button(src, lbl).size(sz).theme(theme).build()
                } else {
                    let pad = (sz * 0.25).max(4.0);
                    let total = sz + pad * 2.0;
                    View::new()
                        .style(
                            Style::new()
                                .size(total, total)
                                .corner_radius(Radius::Px(total * 0.25))
                                .justify(JustifyContent::Center)
                                .align(AlignItems::Center),
                        )
                        .child(crate::assets::render_resolved_icon(
                            res,
                            sz,
                            theme.colors().text,
                        ))
                }
            } else {
                let source =
                    widgets::IconSource::glyph(icon_name.chars().next().unwrap_or('\u{2022}'));
                widgets::icon_button(source, lbl)
                    .size(sz)
                    .theme(theme)
                    .build()
            }
        }
        Widget::Menu { items, item_icons } => {
            let store = ctx.assets.borrow();
            let entries: Vec<MenuEntry> = items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    let mut entry = menu_item(item);
                    if let Some(icon_name) = item_icons
                        .get(i)
                        .and_then(|o| o.as_deref())
                        .filter(|s| !s.trim().is_empty())
                        && let Some(src) = store
                            .icons
                            .resolve(icon_name)
                            .and_then(|r| r.as_icon_source())
                    {
                        entry = entry.icon(src);
                    }
                    entry.into()
                })
                .collect();
            menu(entries).theme(theme).build()
        }
        Widget::Custom { type_name, .. } => {
            let manifest_info = ctx.custom_widgets.and_then(|reg| {
                let reg = reg.borrow();
                reg.get(type_name).map(|m| (true, m.preview.clone()))
            });
            let (is_manifested, preview_path) = match manifest_info {
                Some((m, p)) => (m, p),
                None => (false, None),
            };
            if let Some(rel_path) = preview_path.as_deref().filter(|s| !s.trim().is_empty()) {
                #[cfg(not(target_arch = "wasm32"))]
                let status = ctx
                    .assets
                    .borrow_mut()
                    .load_image(rel_path, ctx.project_dir);
                #[cfg(target_arch = "wasm32")]
                let status = ctx.assets.borrow_mut().load_image(rel_path);
                if matches!(status, crate::assets::ImageAssetStatus::Loaded(_)) {
                    let sizing = crate::assets::ImageBoxSizing::for_canvas_node(style, &status);
                    return crate::assets::render_image_view(
                        &status,
                        rel_path,
                        type_name,
                        Some(crate::description::ImageFit::Contain),
                        None,
                        None,
                        sizing,
                        theme,
                    );
                }
            }
            let subtitle = if is_manifested {
                "Custom Widget"
            } else {
                "Slot"
            };
            View::new()
                .style(
                    Style::new()
                        .min_width(120.0)
                        .min_height(48.0)
                        .padding_vh(Space::Px(8.0), Space::Px(12.0))
                        .background(theme.colors().surface)
                        .border(1.0, theme.colors().border)
                        .corner_radius(Radius::Px(6.0))
                        .column()
                        .align(AlignItems::Center)
                        .justify(JustifyContent::Center)
                        .gap(Space::Px(2.0)),
                )
                .children(vec![
                    label(type_name)
                        .font_size(12.0)
                        .weight(FontWeight::SemiBold)
                        .color(theme.colors().text)
                        .build(),
                    label(subtitle)
                        .font_size(10.0)
                        .color(theme.colors().text_tertiary)
                        .build(),
                ])
        }
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_table_widget(
    columns: &[crate::description::TableColumnDef],
    row_count: usize,
    theme: &dyn Theme,
) -> View {
    let col_defs: Vec<widgets::TableColumn> = columns
        .iter()
        .map(|c| widgets::TableColumn::new(&c.header, c.width))
        .collect();
    let rows: Vec<usize> = (0..row_count).collect();
    let tc = theme.colors();
    widgets::table(&col_defs, &rows, move |_row, _col, _selected| {
        label("\u{2014}")
            .font_size(11.0)
            .color(tc.text_secondary)
            .build()
    })
    .theme(theme)
    .build()
}

#[inline(never)]
fn render_tree_view_widget(
    items: &[String],
    item_icons: &[Option<String>],
    ctx: &RenderContext<'_>,
) -> View {
    let theme = ctx.theme;
    let store = ctx.assets.borrow();
    let nodes: Vec<widgets::TreeNode<(String, Option<crate::assets::ResolvedIcon>)>> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let icon = item_icons
                .get(i)
                .and_then(|o| o.as_deref())
                .filter(|s| !s.trim().is_empty())
                .and_then(|name| store.icons.resolve(name));
            widgets::TreeNode::leaf(i as u64, (item.clone(), icon))
        })
        .collect();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    widgets::tree_view(&nodes, move |data, _depth, _selected| {
        let lbl = label(data.0.as_str())
            .typography(body)
            .color(tc.text)
            .truncate()
            .build();
        if let Some(ref resolved) = data.1 {
            hstack(vec![
                crate::assets::render_resolved_icon(resolved, 14.0, tc.text_secondary),
                lbl,
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        } else {
            lbl
        }
    })
    .theme(theme)
    .build()
}

#[inline(never)]
fn render_list_view_widget(items: &[String], theme: &dyn Theme) -> View {
    let text_color = theme.colors().text;
    let body = theme.text_style(TextTier::Body);
    let list_items: Vec<widgets::ListItem<String>> = items
        .iter()
        .enumerate()
        .map(|(i, item)| widgets::ListItem::new(i as u64, item.clone()))
        .collect();
    widgets::list_view(
        &widgets::ListState::new(),
        list_items,
        move |data, _selected| {
            label(data.as_str())
                .typography(body)
                .color(text_color)
                .build()
        },
    )
    .viewport_height(120.0)
    .theme(theme)
    .build()
}

/// Minimum editor size for empty container placeholders.
const PLACEHOLDER_MIN_SIZE: f32 = 44.0;

/// Placeholder border color — subdued, editor-chrome appearance.
const PLACEHOLDER_BORDER_COLOR: Color = Color::hex(0x888888);

/// Builds a placeholder view for an empty container on the canvas.
///
/// Renders as a dashed-border box with the container type label centered inside.
/// This is purely a design-time affordance — it doesn't exist in the description
/// format and won't appear in exported code.
/// The node's text style when it names a ramp tier: the tier resolved
/// through the designed app's theme, rescaled to an explicit `font_size` if
/// one is set so the override keeps the tier's leading ratio.
pub(crate) fn resolved_text(style: &NodeStyle, theme: &dyn Theme) -> Option<TextMetrics> {
    let tier = style.text_tier?;
    let ts = theme.text_style(tier.into());
    Some(style.font_size.map_or(ts, |size| ts.with_size(size)))
}

#[inline(never)]
fn build_empty_container_placeholder(type_name: &str, is_root: bool, theme: &dyn Theme) -> View {
    let tc = theme.colors();

    let content = if is_root {
        vstack(vec![
            label("Empty screen")
                .typography(theme.text_style(TextTier::Body))
                .color(tc.text_secondary.with_alpha(0.85))
                .weight(FontWeight::Medium)
                .build(),
            label("Click or drag a widget from the Palette")
                .typography(theme.text_style(TextTier::Caption))
                .color(tc.text_tertiary.with_alpha(0.85))
                .build(),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
    } else {
        label(type_name)
            .font_size(11.0)
            .color(tc.text_secondary.with_alpha(0.6))
            .build()
    };

    View::new()
        .style(
            Style::new()
                .min_width(PLACEHOLDER_MIN_SIZE)
                .min_height(PLACEHOLDER_MIN_SIZE)
                .width_fill()
                .border(1.0, PLACEHOLDER_BORDER_COLOR.with_alpha(0.5))
                .stroke_pattern(StrokePattern::dashed(6.0, 4.0))
                .corner_radius(Radius::Px(6.0))
                .center()
                .padding(Space::Px(8.0))
                .inert(),
        )
        .child(content)
}

/// Applies NodeStyle overrides to a rendered widget view.
///
/// Applies all NodeStyle overrides to a rendered view via `with_style`.
///
/// Covers dimensions, spacing, flex, visual, alignment, and text_color.
/// Font size and font weight are text-level properties applied per-widget
/// in `render_widget`, not here.
/// Applies inner visual and content-box NodeStyle overrides to a rendered
/// widget view. Outer layout/flex properties (`width`, `height`, `min_*`,
/// `max_*`, `flex_grow`, `flex_shrink`, `margin`) live on the selection wrapper
/// via [`wrapper_layout_style`] so widgets participate in flex containers
/// identically to exported apps without double margins or nested percentages.
#[inline(never)]
pub(crate) fn apply_node_style(
    view: View,
    style: &NodeStyle,
    material: Option<lumina::Material>,
) -> View {
    if style.is_empty() && material.is_none() {
        return view;
    }

    // Pre-resolve color values outside the closure (ColorValue isn't Copy).
    let opacity = style.opacity;
    let corner_radius = style.corner_radius;
    let border_widths = style.border_width.as_ref().map(|e| e.to_array());
    let default_border = Color::hex(0x888888);
    let border_colors: [Color; 4] = match &style.border_color {
        Some(bc) => bc
            .to_array()
            .map(|c| c.and_then(|v| v.to_color()).unwrap_or(default_border)),
        None => [default_border; 4],
    };
    let background = style.background.as_ref().and_then(|c| c.to_color());
    let text_color = style.text_color.as_ref().and_then(|c| c.to_color());

    // Spacing: [top, right, bottom, left] or None.
    let padding = style.padding.as_ref().map(|e| e.to_array());

    // Alignment — lumina's types used directly.
    let align_items = style.align_items;
    let justify_content = style.justify_content;

    let disabled = matches!(style.disabled, Some(true));

    view.with_style(move |mut s| {
        // Spacing
        if let Some([top, right, bottom, left]) = padding {
            s = s.padding_edges(
                Space::Px(top),
                Space::Px(right),
                Space::Px(bottom),
                Space::Px(left),
            );
        }
        // Visual
        if let Some(o) = opacity {
            s.subtree_opacity = o;
        }
        if let Some(r) = corner_radius {
            s = s.corner_radius(Radius::Px(r));
        }
        let apply_mat_border = |mut mat: lumina::Material, widths: [f32; 4]| {
            let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                && border_colors.iter().all(|&c| c == border_colors[0]);
            if uniform {
                return mat.border(widths[0], border_colors[0]);
            }
            if widths.iter().any(|&w| w <= 0.0) {
                mat = mat.border(0.0, Color::TRANSPARENT);
            }
            if widths[0] > 0.0 {
                mat = mat.border_top(widths[0], border_colors[0]);
            }
            if widths[1] > 0.0 {
                mat = mat.border_right(widths[1], border_colors[1]);
            }
            if widths[2] > 0.0 {
                mat = mat.border_bottom(widths[2], border_colors[2]);
            }
            if widths[3] > 0.0 {
                mat = mat.border_left(widths[3], border_colors[3]);
            }
            mat
        };
        if let Some(mut mat) = material {
            // `Style::with_material` suppresses style-synthesized borders, so
            // compose any explicit `border_width` directly onto the material.
            if let Some(widths) = border_widths {
                mat = apply_mat_border(mat, widths);
            }
            if mat.quad().backdrop_blur_enabled != 0 && background.is_none() {
                s.background = Color::TRANSPARENT;
            }
            s = s.with_material(mat);
        } else if let Some(widths) = border_widths {
            if let Some(existing) = s.inline_material.take() {
                s = s.with_material(apply_mat_border(*existing, widths));
            } else {
                let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                    && border_colors.iter().all(|&c| c == border_colors[0]);
                if uniform {
                    s = s.border(widths[0], border_colors[0]);
                } else {
                    if widths.iter().any(|&w| w <= 0.0) {
                        s = s.border(0.0, Color::TRANSPARENT);
                    }
                    if widths[0] > 0.0 {
                        s = s.border_top(widths[0], border_colors[0]);
                    }
                    if widths[1] > 0.0 {
                        s = s.border_right(widths[1], border_colors[1]);
                    }
                    if widths[2] > 0.0 {
                        s = s.border_bottom(widths[2], border_colors[2]);
                    }
                    if widths[3] > 0.0 {
                        s = s.border_left(widths[3], border_colors[3]);
                    }
                }
            }
        }
        if let Some(bg) = background {
            s.background = bg;
        }
        if let Some(tc) = text_color {
            s.text_color = Some(tc);
        }
        // Alignment
        if let Some(ai) = align_items {
            s.align_items = ai;
        }
        if let Some(jc) = justify_content {
            s.justify_content = jc;
        }
        // Disabled
        if disabled {
            s.subtree_opacity *= 0.5;
        }
        s
    })
}

// =============================================================================
// Marquee Helpers
// =============================================================================

/// Collects IDs of all visible, non-locked leaf and container nodes (excluding
/// the root itself) for marquee selection, resolving active node states.
fn collect_selectable_ids(
    node: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    ids: &mut Vec<String>,
) {
    for raw_child in &node.children {
        if raw_child.hidden {
            continue;
        }
        let child = raw_child.resolve_active(active_states);
        if !child.hidden && !child.locked {
            ids.push(child.id.0.clone());
        }
        collect_selectable_ids(child, active_states, ids);
    }
}

// =============================================================================
// Selection Overlay
// =============================================================================

fn canvas_node_key(id: &str) -> String {
    format!("canvas-node-{id}")
}

/// Builds the viewport-clipped overlay tree containing padded selection frames
/// and tooltip/validation/state badges for all selected canvas nodes.
fn build_selection_overlay(viewport: Rect, items: &[SelectionFrameItem]) -> View {
    let mut children = Vec::with_capacity(items.len() * 2);

    for (i, item) in items.iter().enumerate() {
        let rect = item.rect;
        let rx = rect.x - viewport.x;
        let ry = rect.y - viewport.y;
        let key = if i == 0 {
            "selection-frame".to_string()
        } else {
            format!("selection-frame-{i}")
        };
        children.push(build_selection_frame(key, rx, ry, rect.width, rect.height));
        if item.has_tooltip
            || item.has_validation
            || item.has_states
            || item.repeater_count.is_some()
        {
            children.push(build_selection_badges(
                i,
                rx,
                ry,
                rect.width,
                item.has_tooltip,
                item.has_validation,
                item.has_states,
                item.repeater_count,
            ));
        }
    }

    let clip = View::new()
        .key("canvas-selection-clip")
        .style(
            Style::new()
                .absolute()
                .left(viewport.x)
                .top(viewport.y)
                .width(viewport.width)
                .height(viewport.height)
                .overflow(Overflow::Hidden)
                .pointer_events_none(),
        )
        .children(children);

    View::new()
        .key("canvas-selection-root")
        .style(
            Style::new()
                .width_percent(100.0)
                .height_percent(100.0)
                .pointer_events_none(),
        )
        .child(clip)
}

/// Builds the viewport-clipped overlay tree containing unobtrusive clickable
/// warning/error triangle badges on widgets with Design Lint issues (§1.8).
fn build_lint_overlay(
    window_size: (f32, f32),
    viewport: Rect,
    items: &[LintBadgeItem],
    theme: &dyn lumina_ui::theme::Theme,
    selection: Signal<HashSet<String>>,
    on_click_cb: Option<Rc<dyn Fn(String)>>,
) -> View {
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let mut children = Vec::with_capacity(items.len());

    for item in items {
        let rx = item.rect.x - viewport.x;
        let ry = item.rect.y - viewport.y;
        let is_err = item.severity == crate::design_lint::LintSeverity::Error;
        let bg = if is_err { tc.error } else { tc.warning };
        let ink = lumina_ui::theme::best_ink(bg);
        let text = if item.count > 1 {
            format!("{} {}", item.severity.icon_glyph(), item.count)
        } else {
            item.severity.icon_glyph().to_string()
        };
        let pill_w = if item.count > 1 { 30.0 } else { 18.0 };
        let pill_h = 18.0;
        let left = (rx + item.rect.width - pill_w * 0.6).max(2.0);
        let top = (ry - pill_h * 0.45).max(2.0);

        let nid = item.node_id.clone();
        let sel = selection.clone();
        let cb = on_click_cb.clone();
        let a11y_label = format!(
            "{} design lint {} — click to inspect",
            item.count,
            if is_err { "error" } else { "warning" }
        );

        children.push(
            View::new()
                .key(format!("lint-badge-{}", item.node_id))
                .role(lumina::Role::Button)
                .label(&a11y_label)
                .style(
                    Style::new()
                        .absolute()
                        .left(left)
                        .top(top)
                        .min_width(pill_w)
                        .height(pill_h)
                        .padding_vh(Space::Px(0.0), Space::Px(4.0))
                        .background(bg)
                        .border(1.0, tc.background.with_alpha(0.85))
                        .corner_radius(Radius::Full)
                        .justify(JustifyContent::Center)
                        .align(AlignItems::Center)
                        .cursor(CursorStyle::Pointer)
                        .pointer_events(true),
                )
                .child(
                    label(&text)
                        .typography(caption)
                        .color(ink)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click_event(move |_| {
                    sel.update(|s| {
                        s.clear();
                        s.insert(nid.clone());
                    });
                    if let Some(ref f) = cb {
                        f(nid.clone());
                    }
                    EventResult::Consume
                }),
        );
    }

    let clip = View::new()
        .key("canvas-lint-clip")
        .style(
            Style::new()
                .absolute()
                .left(viewport.x)
                .top(viewport.y)
                .width(viewport.width)
                .height(viewport.height)
                .overflow(Overflow::Hidden)
                .pointer_events_none(),
        )
        .children(children);

    View::new()
        .key("canvas-lint-root")
        .style(
            Style::new()
                .width(window_size.0)
                .height(window_size.1)
                .pointer_events_none(),
        )
        .child(clip)
}

/// Selection rectangle expanded outward by `SELECTION_PADDING + SELECTION_BORDER_WIDTH`
/// so the inward-drawn border leaves a uniform `SELECTION_PADDING` gap around the content.
fn build_selection_frame(key: String, x: f32, y: f32, width: f32, height: f32) -> View {
    let outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    View::new().key(key).style(
        Style::new()
            .absolute()
            .left(x - outset)
            .top(y - outset)
            .width(width + outset * 2.0)
            .height(height + outset * 2.0)
            .border(SELECTION_BORDER_WIDTH, SELECTION_COLOR)
            .pointer_events_none(),
    )
}

/// Compact indicator pills anchored just above the top-right corner of a
/// selected widget's frame when it carries a repeater (§1.13), states (§1.16),
/// a tooltip (§1.20), or validation rules (§1.21).
#[allow(clippy::too_many_arguments)]
fn build_selection_badges(
    frame_idx: usize,
    x: f32,
    y: f32,
    width: f32,
    has_tooltip: bool,
    has_validation: bool,
    has_states: bool,
    repeater_count: Option<usize>,
) -> View {
    const BADGE_SIZE: f32 = 18.0;
    const BADGE_GAP: f32 = 3.0;
    let outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    let icon_count =
        usize::from(has_states) + usize::from(has_tooltip) + usize::from(has_validation);
    let total_pills = icon_count + usize::from(repeater_count.is_some());
    let strip_left = x - outset;
    let strip_w = (width + outset * 2.0).max(BADGE_SIZE);
    let top = (y - outset - BADGE_SIZE - 4.0).max(2.0);

    let pill = |key: String, source: widgets::IconSource| {
        View::new()
            .key(key)
            .style(
                Style::new()
                    .size(BADGE_SIZE, BADGE_SIZE)
                    .background(SELECTION_COLOR)
                    .corner_radius(Radius::Px(4.0))
                    .row()
                    .align(lumina::AlignItems::Center)
                    .justify(lumina::JustifyContent::Center)
                    .pointer_events_none(),
            )
            .child(widgets::icon(source).size(11.0).color(Color::WHITE).build())
    };

    let mut pills = Vec::with_capacity(total_pills);
    if let Some(count) = repeater_count {
        let key = if frame_idx == 0 {
            "selection-badge-repeater".to_string()
        } else {
            format!("selection-badge-repeater-{frame_idx}")
        };
        let label_key = format!("{key}-label");
        pills.push(
            View::new()
                .key(key)
                .style(
                    Style::new()
                        .height(BADGE_SIZE)
                        .min_width(BADGE_SIZE)
                        .padding_vh(Space::Px(0.0), Space::Px(5.0))
                        .background(SELECTION_COLOR)
                        .corner_radius(Radius::Px(4.0))
                        .center()
                        .pointer_events_none(),
                )
                .child(
                    label(format!("\u{00D7}{count}"))
                        .font_size(10.0)
                        .weight(FontWeight::SemiBold)
                        .color(Color::WHITE)
                        .build()
                        .key(label_key),
                ),
        );
    }
    if has_states {
        let key = if frame_idx == 0 {
            "selection-badge-states".to_string()
        } else {
            format!("selection-badge-states-{frame_idx}")
        };
        pills.push(pill(key, crate::icons::STATES_BADGE_ICON));
    }
    if has_tooltip {
        let key = if frame_idx == 0 {
            "selection-badge-tooltip".to_string()
        } else {
            format!("selection-badge-tooltip-{frame_idx}")
        };
        pills.push(pill(key, crate::icons::TOOLTIP_BADGE_ICON));
    }
    if has_validation {
        let key = if frame_idx == 0 {
            "selection-badge-validation".to_string()
        } else {
            format!("selection-badge-validation-{frame_idx}")
        };
        pills.push(pill(key, crate::icons::VALIDATION_BADGE_ICON));
    }

    View::new()
        .style(
            Style::new()
                .absolute()
                .left(strip_left)
                .top(top)
                .width(strip_w)
                .row()
                .justify(JustifyContent::End)
                .gap(Space::Px(BADGE_GAP))
                .pointer_events_none(),
        )
        .children(pills)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{Project, Screen, Widget, WidgetNode};
    use lumina::{AlignItems, JustifyContent};

    fn test_canvas() -> CanvasState {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        CanvasState::new(project, active_screen, undo, ToastHost::new())
    }

    fn test_theme() -> lumina_ui::theme::FrostedTheme {
        lumina_ui::theme::FrostedTheme::new()
    }

    #[test]
    fn canvas_state_new() {
        let canvas = test_canvas();
        assert!(canvas.selection.get_untracked().is_empty());
        assert_eq!(canvas.zoom.get_untracked(), 1.0);
        assert_eq!(canvas.pan_x.get_untracked(), 0.0);
        assert_eq!(canvas.pan_y.get_untracked(), 0.0);
    }

    #[test]
    fn marquee_rect_normalizes() {
        let m = MarqueeState {
            active: true,
            start: [100.0, 200.0],
            current: [50.0, 300.0],
            additive: false,
        };
        let [x, y, w, h] = m.rect();
        assert_eq!(x, 50.0);
        assert_eq!(y, 200.0);
        assert_eq!(w, 50.0);
        assert_eq!(h, 100.0);
    }

    #[test]
    fn marquee_default_inactive() {
        let m = MarqueeState::default();
        assert!(!m.active);
    }

    #[test]
    fn selection_single_click() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
        });
        assert!(canvas.selection.get_untracked().contains("node-1"));
        assert_eq!(canvas.selection.get_untracked().len(), 1);
    }

    #[test]
    fn selection_shift_click_adds() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
            s.insert("node-2".to_string());
        });
        assert_eq!(canvas.selection.get_untracked().len(), 2);
    }

    #[test]
    fn selection_clear() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
            s.insert("node-2".to_string());
        });
        canvas.selection.update(|s| s.clear());
        assert!(canvas.selection.get_untracked().is_empty());
    }

    #[test]
    fn zoom_clamp() {
        let canvas = test_canvas();
        canvas.zoom.set(0.01);
        let z = canvas.zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM);
        assert!(z >= MIN_ZOOM);
    }

    #[test]
    fn snap_zoom_hits_100() {
        assert_eq!(snap_zoom(0.99), 1.0);
        assert_eq!(snap_zoom(1.01), 1.0);
        assert_eq!(snap_zoom(1.0), 1.0);
    }

    #[test]
    fn snap_zoom_misses_when_far() {
        let z = 0.85;
        assert_eq!(snap_zoom(z), z);
    }

    #[test]
    fn snap_zoom_hits_all_levels() {
        for &level in SNAP_LEVELS {
            assert_eq!(snap_zoom(level + 0.01), level);
            assert_eq!(snap_zoom(level - 0.01), level);
        }
    }

    #[test]
    fn apply_zoom_at_center_preserves_pan() {
        let canvas = test_canvas();
        // Zoom at origin with pan at origin — pan should stay at 0
        apply_zoom_at(
            &canvas.zoom,
            &canvas.pan_x,
            &canvas.pan_y,
            0.0,
            0.0,
            1.5,
            false,
        );
        assert_eq!(canvas.pan_x.get_untracked(), 0.0);
        assert_eq!(canvas.pan_y.get_untracked(), 0.0);
        assert!((canvas.zoom.get_untracked() - 1.5).abs() < 0.001);
    }

    #[test]
    fn apply_zoom_at_cursor_adjusts_pan() {
        let canvas = test_canvas();
        // Zoom 2x at cursor (400, 300) — pan should shift toward cursor
        apply_zoom_at(
            &canvas.zoom,
            &canvas.pan_x,
            &canvas.pan_y,
            400.0,
            300.0,
            2.0,
            false,
        );
        // new_pan = cursor * (1 - ratio) + 0 * ratio = 400 * (1 - 2) = -400
        assert!((canvas.pan_x.get_untracked() - (-400.0)).abs() < 0.01);
        assert!((canvas.pan_y.get_untracked() - (-300.0)).abs() < 0.01);
    }

    #[test]
    fn apply_zoom_at_clamps_max() {
        let canvas = test_canvas();
        // Try to zoom way beyond max
        apply_zoom_at(
            &canvas.zoom,
            &canvas.pan_x,
            &canvas.pan_y,
            0.0,
            0.0,
            100.0,
            false,
        );
        assert_eq!(canvas.zoom.get_untracked(), MAX_ZOOM);
    }

    #[test]
    fn apply_zoom_at_clamps_min() {
        let canvas = test_canvas();
        // Try to zoom way below min
        apply_zoom_at(
            &canvas.zoom,
            &canvas.pan_x,
            &canvas.pan_y,
            0.0,
            0.0,
            0.01,
            false,
        );
        assert_eq!(canvas.zoom.get_untracked(), MIN_ZOOM);
    }

    #[test]
    fn apply_zoom_at_snaps_when_enabled() {
        let canvas = test_canvas();
        canvas.zoom.set(0.49);
        // Factor that would land at ~0.5 (0.49 * 1.02 ≈ 0.4998)
        apply_zoom_at(
            &canvas.zoom,
            &canvas.pan_x,
            &canvas.pan_y,
            0.0,
            0.0,
            1.02,
            true,
        );
        assert_eq!(canvas.zoom.get_untracked(), 0.5);
    }

    #[test]
    fn zoom_to_fit_resets() {
        let canvas = test_canvas();
        canvas.zoom.set(2.5);
        canvas.pan_x.set(100.0);
        canvas.pan_y.set(-50.0);
        canvas.zoom_to_fit();
        assert_eq!(canvas.zoom.get_untracked(), 1.0);
        assert_eq!(canvas.pan_x.get_untracked(), 0.0);
        assert_eq!(canvas.pan_y.get_untracked(), 0.0);
    }

    #[test]
    fn zoom_to_selection_resets_zoom() {
        let canvas = test_canvas();
        canvas.zoom.set(3.0);
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
        });
        canvas.zoom_to_selection();
        assert_eq!(canvas.zoom.get_untracked(), 1.0);
    }

    #[test]
    fn zoom_to_selection_noop_when_empty() {
        let canvas = test_canvas();
        canvas.zoom.set(2.0);
        canvas.zoom_to_selection();
        // Zoom unchanged when no selection
        assert_eq!(canvas.zoom.get_untracked(), 2.0);
    }

    #[test]
    fn recenter_uses_last_viewport_and_preserves_zoom() {
        let canvas = test_canvas();
        // No-op until a viewport size has been recorded.
        canvas.pan_x.set(42.0);
        canvas.pan_y.set(-18.0);
        canvas.recenter();
        assert_eq!(canvas.pan_x.get_untracked(), 42.0);
        assert_eq!(canvas.pan_y.get_untracked(), -18.0);

        // Once a viewport size is recorded, recenter centers at the current zoom.
        canvas.viewport_size.set([1000.0, 800.0]);
        canvas.zoom.set(0.5);
        canvas.project.update(|p| {
            p.screens[0].width = 390.0;
            p.screens[0].height = 844.0;
        });
        canvas.recenter();
        assert_eq!(canvas.zoom.get_untracked(), 0.5);
        assert!((canvas.pan_x.get_untracked() - (1000.0 - 390.0 * 0.5) / 2.0).abs() < 0.01);
        assert!((canvas.pan_y.get_untracked() - (800.0 - 844.0 * 0.5) / 2.0).abs() < 0.01);
    }

    #[test]
    fn sync_selection_overlay_records_viewport_size_without_selection() {
        lumina_ui::reset_build_ids();
        let canvas = test_canvas();
        assert_eq!(canvas.viewport_size.get_untracked(), [0.0, 0.0]);

        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        let theme = test_theme();
        let sidebar = View::new().style(
            Style::new()
                .width(200.0)
                .height_percent(100.0)
                .flex_shrink(0.0),
        );
        let canvas_view = canvas.build(&root, 880.0, 620.0, &theme).key("canvas");
        let wrapped = View::new()
            .style(Style::new().row().width(1000.0).height(700.0))
            .child(sidebar)
            .child(canvas_view);
        let mut tree = ViewTree::new(wrapped).expect("workspace tree");
        tree.compute_layout(1000.0, 700.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);

        let vp_bounds = tree
            .get_rendered_bounds(tree.find_view_by_key("canvas").expect("viewport"))
            .expect("viewport bounds");
        let [vw, vh] = canvas.viewport_size.get_untracked();
        assert!(vw > 0.0 && vh > 0.0);
        assert!(
            (vw - vp_bounds.width).abs() < 0.01,
            "expected viewport width {}, got {vw}",
            vp_bounds.width
        );
        assert!(
            (vh - vp_bounds.height).abs() < 0.01,
            "expected viewport height {}, got {vh}",
            vp_bounds.height
        );
    }

    #[test]
    fn render_widget_label() {
        let theme = test_theme();
        let mats = BTreeMap::new();
        let assets = RefCell::new(crate::assets::AssetStore::new());
        let ctx = RenderContext {
            theme: &theme,
            materials: &mats,
            scheme: ColorScheme::Light,
            size_class: ResponsiveSizeClass::Regular,
            font_scale: 1.0,
            color_vision: crate::a11y_audit::ColorVisionMode::Normal,
            error_preview: None,
            assets: &assets,
            custom_widgets: None,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: None,
        };
        let style = NodeStyle::default();
        let view = render_widget(
            &Widget::Label {
                text: "Hello".to_string(),
            },
            &style,
            vec![],
            &ctx,
        );
        // View was created (no panic)
        let _ = view;
    }

    #[test]
    fn render_widget_vstack_with_children() {
        let theme = test_theme();
        let mats = BTreeMap::new();
        let assets = RefCell::new(crate::assets::AssetStore::new());
        let ctx = RenderContext {
            theme: &theme,
            materials: &mats,
            scheme: ColorScheme::Light,
            size_class: ResponsiveSizeClass::Regular,
            font_scale: 1.0,
            color_vision: crate::a11y_audit::ColorVisionMode::Normal,
            error_preview: None,
            assets: &assets,
            custom_widgets: None,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: None,
        };
        let style = NodeStyle::default();
        let child1 = render_widget(
            &Widget::Label {
                text: "A".to_string(),
            },
            &NodeStyle::default(),
            vec![],
            &ctx,
        );
        let child2 = render_widget(
            &Widget::Label {
                text: "B".to_string(),
            },
            &NodeStyle::default(),
            vec![],
            &ctx,
        );
        let view = render_widget(
            &Widget::VStack { gap: Some(8.0) },
            &style,
            vec![child1, child2],
            &ctx,
        );
        let _ = view;
    }

    #[test]
    fn resolved_text_follows_the_tier_and_rescales_for_an_override() {
        use crate::description::TextTier as DescTextTier;
        let theme = test_theme();
        let title = theme.text_style(TextTier::Title);

        let mut style = NodeStyle::default();
        assert!(resolved_text(&style, &theme).is_none());

        style.text_tier = Some(DescTextTier::Title);
        let ts = resolved_text(&style, &theme).expect("tier resolves");
        assert_eq!(ts.size, title.size);
        assert_eq!(ts.weight, title.weight);
        assert_eq!(ts.line_height, title.line_height);

        style.font_size = Some(40.0);
        let ts = resolved_text(&style, &theme).expect("override resolves");
        assert_eq!(ts.size, 40.0);
        assert!((ts.line_height / ts.size - title.line_height / title.size).abs() < 1e-4);
    }

    /// A chain of `depth` widgets, each the only child of the one above.
    fn nested(depth: usize) -> WidgetNode {
        let mut node = WidgetNode::new(Widget::Label {
            text: "leaf".to_string(),
        });
        for _ in 1..depth {
            node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(node);
        }
        node
    }

    /// Builds and lays out a screen nested `depth` deep on a thread with
    /// `stack_kib` of stack.
    fn draws_within(depth: usize, stack_kib: usize) -> bool {
        std::thread::Builder::new()
            .stack_size(stack_kib * 1024)
            .spawn(move || {
                let canvas = test_canvas();
                canvas.project.update(|p| p.screens[0].root = nested(depth));
                let mut tree = lumina::ViewTree::new(canvas.build_active()).expect("canvas view");
                tree.compute_layout(1200.0, 800.0).expect("layout");
            })
            .expect("the thread starts")
            .join()
            .is_ok()
    }

    /// The deepest tree a project holds builds and lays out inside Windows'
    /// 1 MiB main-thread stack even in an unoptimized build: tree rendering is
    /// iterative (O(1) stack in tree depth) and the canvas viewport / widget
    /// builders live in out-of-line frames (~222 KiB for canvas build alone,
    /// Apple M4, 2026-12-08). Failing, the thread overflows its stack and the
    /// test process aborts.
    #[test]
    fn the_deepest_tree_a_project_holds_draws_on_a_one_mebibyte_stack() {
        assert!(draws_within(crate::validation::MAX_TREE_DEPTH, 1024));
    }

    #[test]
    fn a_repeater_wrapping_the_deepest_tree_builds_on_a_one_mebibyte_stack() {
        let depth = crate::validation::MAX_TREE_DEPTH;
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || {
                let mut root = nested(depth);
                root.repeater = Some(crate::description::RepeaterBinding {
                    sample_count: 2,
                    ..Default::default()
                });
                let canvas = test_canvas();
                canvas.project.update(|p| p.screens[0].root = root);
                let _view = canvas.build_active();
            })
            .expect("the thread starts")
            .join()
            .expect("repeater preview at max depth fits in 1 MiB stack");
    }

    #[test]
    fn a_table_at_the_deepest_level_builds_on_a_one_mebibyte_stack() {
        let depth = crate::validation::MAX_TREE_DEPTH;
        std::thread::Builder::new()
            .stack_size(1024 * 1024)
            .spawn(move || {
                let mut node = WidgetNode::new(Widget::Table {
                    columns: vec![crate::description::TableColumnDef {
                        header: "A".into(),
                        width: 100.0,
                    }],
                    row_count: 3,
                });
                for _ in 1..depth {
                    node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(node);
                }
                let canvas = test_canvas();
                canvas.project.update(|p| p.screens[0].root = node);
                let _view = canvas.build_active();
            })
            .expect("the thread starts")
            .join()
            .expect("table leaf at max depth fits in 1 MiB stack");
    }

    #[test]
    fn a_repeater_previews_one_copy_of_its_children_per_count() {
        let canvas = test_canvas();
        let theme = test_theme();
        let label = || WidgetNode::new(Widget::Label { text: "row".into() });
        let mut node = WidgetNode::new(Widget::VStack { gap: None })
            .with_child(label())
            .with_child(label());
        assert_eq!(canvas.render_children(&node, &theme).len(), 2);

        for (sample_count, views) in [(0, 2), (1, 2), (3, 6)] {
            node.repeater = Some(crate::description::RepeaterBinding {
                sample_count,
                ..Default::default()
            });
            assert_eq!(
                canvas.render_children(&node, &theme).len(),
                views,
                "sample_count {sample_count}"
            );
        }
    }

    #[test]
    fn wrapping_a_widget_nests_it_one_level_deeper() {
        let canvas = test_canvas();
        let root = nested(3);
        let leaf = root.children[0].children[0].id.0.clone();
        canvas.project.update(|p| p.screens[0].root = root);
        canvas.selection.update(|s| {
            s.insert(leaf.clone());
        });

        canvas.wrap_selected();

        let root = canvas.project.get_untracked().screens[0].root.clone();
        let wrapper = &root.children[0].children[0];
        assert!(matches!(wrapper.widget, Widget::VStack { .. }));
        assert_eq!(wrapper.children[0].id.0, leaf);
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([wrapper.id.0.clone()])
        );
        assert_eq!(canvas.undo.borrow().undo_depth(), 1);
    }

    #[test]
    fn wrapping_at_the_deepest_level_is_refused_and_says_why() {
        use crate::validation::MAX_TREE_DEPTH;

        let canvas = test_canvas();
        let root = nested(MAX_TREE_DEPTH);
        let mut leaf = &root;
        while let Some(child) = leaf.children.first() {
            leaf = child;
        }
        let leaf = leaf.id.0.clone();
        canvas.project.update(|p| p.screens[0].root = root.clone());
        canvas.selection.update(|s| {
            s.insert(leaf.clone());
        });

        canvas.wrap_selected();

        assert_eq!(canvas.project.get_untracked().screens[0].root, root);
        assert!(canvas.selection.get_untracked().contains(&leaf));
        assert_eq!(canvas.undo.borrow().undo_depth(), 0);
        assert_eq!(canvas.toasts.visible_count(), 1);
    }

    #[test]
    fn render_node_creates_wrapper() {
        let canvas = test_canvas();
        let theme = test_theme();
        let node = WidgetNode::new(Widget::Button {
            text: "Click".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let view = canvas.render_node(&node, &theme);
        let _ = view;
    }

    #[test]
    fn render_node_tree() {
        let canvas = test_canvas();
        let theme = test_theme();
        let tree = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Hello".to_string(),
            }))
            .with_child(WidgetNode::new(Widget::Button {
                text: "OK".to_string(),
                variant: ButtonVariant::Primary,
                icon: None,
            }));
        let view = canvas.render_node(&tree, &theme);
        let _ = view;
    }

    #[test]
    fn app_theme_default_is_frosted() {
        assert_eq!(AppTheme::default(), AppTheme::Frosted);
    }

    #[test]
    fn canvas_drag_payload_roundtrip() {
        let payload = CanvasDragPayload {
            node_id: "test-123".to_string(),
        };
        let data = DragData::new(payload);
        let recovered = data.get::<CanvasDragPayload>();
        assert!(recovered.is_some());
        assert_eq!(recovered.map(|p| p.node_id.as_str()), Some("test-123"));
    }

    #[test]
    fn palette_drag_payload_roundtrip() {
        let payload = PaletteDragPayload {
            widget: Widget::Button {
                text: "OK".to_string(),
                variant: ButtonVariant::Primary,
                icon: None,
            },
            name: None,
            repeater: None,
        };
        let data = DragData::new(payload);
        assert!(data.get::<PaletteDragPayload>().is_some());
        assert!(data.get::<CanvasDragPayload>().is_none());
    }

    #[test]
    fn app_theme_roundtrip_index() {
        for (i, theme) in AppTheme::ALL.iter().enumerate() {
            assert_eq!(theme.index(), i);
            assert_eq!(AppTheme::from_index(i), *theme);
        }
        assert_eq!(
            AppTheme::from_index(AppTheme::ALL.len() + 5),
            AppTheme::default()
        );
    }

    #[test]
    fn all_app_themes_resolve_and_match_color_scheme() {
        for theme in AppTheme::ALL {
            let resolved = resolve_app_theme(theme);
            let bg = resolved.colors().background;
            let lum = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
            match theme.color_scheme() {
                lumina::ColorScheme::Dark => {
                    assert!(
                        lum < 0.25,
                        "{} reported Dark but resolved background luminance is {lum:.3}",
                        theme.name()
                    );
                }
                lumina::ColorScheme::Light => {
                    assert!(
                        lum > 0.25,
                        "{} reported Light but resolved background luminance is {lum:.3}",
                        theme.name()
                    );
                }
            }
            let json = serde_json::to_string(theme).unwrap();
            let roundtripped: AppTheme = serde_json::from_str(&json).unwrap();
            assert_eq!(&roundtripped, theme);
        }
    }

    #[test]
    fn custom_project_theme_and_studio_roundtrip_resolve_cleanly() {
        use crate::description::{ProjectCustomTheme, ThemeFileFormat};

        let studio = crate::theme::StudioTheme::dark();
        let toml = lumina_ui::ThemeConfig::from_theme(&studio)
            .to_toml()
            .expect("StudioTheme serializes to TOML");

        let mut project = Project::new("CustomThemeApp");
        project.app_theme = AppTheme::Custom;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Studio Dark Export".to_string(),
            format: ThemeFileFormat::Toml,
            source: toml,
            dark_source: None,
        });

        let resolved = resolve_project_theme(&project);
        assert_eq!(project.active_color_scheme(), lumina::ColorScheme::Dark);
        let bg = resolved.colors().background;
        assert!((bg.r - studio.colors().background.r).abs() < 0.01);
        assert!((bg.g - studio.colors().background.g).abs() < 0.01);
        assert!((bg.b - studio.colors().background.b).abs() < 0.01);
    }

    #[test]
    fn resolve_project_theme_for_pole_respects_appearance_mode() {
        use crate::description::AppearanceMode;

        // Default new project is Adaptive (Frosted + Obsidian).
        let mut project = Project::new("AdaptiveCanvas");
        assert!(project.is_adaptive());
        let light = resolve_project_theme_for_pole(&project, false);
        let dark = resolve_project_theme_for_pole(&project, true);
        let lum = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        assert!(lum(light.colors().background) > 0.25);
        assert!(lum(dark.colors().background) < 0.25);
        assert_eq!(
            project.color_scheme_for_preview(false),
            lumina::ColorScheme::Light
        );
        assert_eq!(
            project.color_scheme_for_preview(true),
            lumina::ColorScheme::Dark
        );

        // In Single mode, preview_dark is ignored and always resolves the primary theme.
        project.appearance_mode = AppearanceMode::Single;
        let locked = resolve_project_theme_for_pole(&project, true);
        assert!(lum(locked.colors().background) > 0.25);
        assert_eq!(
            project.color_scheme_for_preview(true),
            lumina::ColorScheme::Light
        );
    }

    // ======================================================================
    // Zoom bounds
    // ======================================================================

    #[test]
    fn zoom_bounds_are_reasonable() {
        assert_eq!(MIN_ZOOM, 0.25);
        assert_eq!(MAX_ZOOM, 5.0);
        // Snap levels should all be within bounds
        for &level in SNAP_LEVELS {
            assert!(level >= MIN_ZOOM);
            assert!(level <= MAX_ZOOM);
        }
    }

    // ======================================================================
    // clamp_pan — bounded canvas
    // ======================================================================

    #[test]
    fn clamp_pan_allows_centered_artboard() {
        // Artboard 400x300 at zoom 1.0 in an 800x600 viewport
        // Centered pan = (800-400)/2=200, (600-300)/2=150
        let pan_x = Signal::new(200.0);
        let pan_y = Signal::new(150.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
        assert!((pan_x.get_untracked() - 200.0).abs() < 0.1);
        assert!((pan_y.get_untracked() - 150.0).abs() < 0.1);
    }

    #[test]
    fn clamp_pan_prevents_panning_into_void() {
        // Try to pan artboard way off screen to the right
        let pan_x = Signal::new(5000.0);
        let pan_y = Signal::new(5000.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
        // max_x = viewport_w - margin = 800 - 400 = 400
        assert!(pan_x.get_untracked() <= 400.0);
        // max_y = viewport_h - margin = 600 - 300 = 300
        assert!(pan_y.get_untracked() <= 300.0);
    }

    #[test]
    fn clamp_pan_prevents_panning_past_left() {
        // Try to pan artboard way off to the left
        let pan_x = Signal::new(-5000.0);
        let pan_y = Signal::new(-5000.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
        // min_x = -(scaled_w - margin) = -(400 - 400) = 0
        assert!(pan_x.get_untracked() >= 0.0);
        // min_y = -(scaled_h - margin) = -(300 - 300) = 0
        assert!(pan_y.get_untracked() >= 0.0);
    }

    #[test]
    fn clamp_pan_respects_zoom() {
        // At zoom 2x, artboard takes 800x600 — in an 800x600 viewport
        // margin = 400x300
        // min_x = -(800 - 400) = -400, max_x = 800 - 400 = 400
        let pan_x = Signal::new(-500.0);
        let pan_y = Signal::new(0.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 2.0, 800.0, 600.0);
        assert!((pan_x.get_untracked() - (-400.0)).abs() < 0.1);
    }

    #[test]
    fn clamp_pan_artboard_edge_reaches_center() {
        // Key property: artboard edge can reach viewport center
        // At zoom 1.0, artboard 400x300, viewport 800x600
        // max_x = 800 - 400 = 400 (artboard left edge at viewport center)
        let pan_x = Signal::new(400.0);
        let pan_y = Signal::new(300.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
        assert!((pan_x.get_untracked() - 400.0).abs() < 0.1);
        assert!((pan_y.get_untracked() - 300.0).abs() < 0.1);
    }

    #[test]
    fn clamp_pan_small_artboard_large_viewport() {
        // Tiny artboard (100x100) in large viewport (1000x1000) at zoom 1.0
        // margin = 500x500
        // min_x = -(100 - 500) = 400, max_x = 1000 - 500 = 500
        // The artboard can be positioned anywhere from 400..500 on x
        let pan_x = Signal::new(450.0);
        let pan_y = Signal::new(450.0);
        clamp_pan(&pan_x, &pan_y, 100.0, 100.0, 1.0, 1000.0, 1000.0);
        assert!((pan_x.get_untracked() - 450.0).abs() < 0.1);
        assert!((pan_y.get_untracked() - 450.0).abs() < 0.1);
    }

    #[test]
    fn clamp_pan_zoomed_out_artboard() {
        // At zoom 0.5, artboard 400x300 → scaled 200x150, viewport 800x600
        // margin = 400x300
        // min_x = -(200 - 400) = 200, max_x = 800 - 400 = 400
        let pan_x = Signal::new(100.0); // below min
        let pan_y = Signal::new(100.0);
        clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 0.5, 800.0, 600.0);
        assert!(pan_x.get_untracked() >= 200.0);
    }

    // ======================================================================
    // Empty container placeholders
    // ======================================================================

    #[test]
    fn empty_container_renders_placeholder() {
        let canvas = test_canvas();
        let theme = test_theme();
        // Empty VStack should produce a placeholder (not a zero-sized widget)
        let node = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        assert!(node.children.is_empty());
        let view = canvas.render_node(&node, &theme);
        // Should succeed without panic
        let _ = view;
    }

    #[test]
    fn nonempty_container_renders_children() {
        let canvas = test_canvas();
        let theme = test_theme();
        // VStack with a child should render normally (not placeholder)
        let node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(WidgetNode::new(
            Widget::Label {
                text: "Hello".to_string(),
            },
        ));
        assert!(!node.children.is_empty());
        let view = canvas.render_node(&node, &theme);
        let _ = view;
    }

    #[test]
    fn all_container_types_get_placeholder() {
        let canvas = test_canvas();
        let theme = test_theme();
        let containers = vec![
            Widget::VStack { gap: None },
            Widget::HStack { gap: None },
            Widget::ZStack,
            Widget::ScrollView,
            Widget::SplitView {
                ratio: 0.5,
                vertical: false,
            },
            Widget::Panel { glass: None },
            Widget::Toolbar,
            Widget::StatusBar,
        ];
        for widget in containers {
            assert!(
                widget.is_container(),
                "{} should be a container",
                widget.type_name()
            );
            let node = WidgetNode::new(widget);
            // Should render placeholder without panic for all container types
            let view = canvas.render_node(&node, &theme);
            let _ = view;
        }
    }

    #[test]
    fn non_container_does_not_get_placeholder() {
        let canvas = test_canvas();
        let theme = test_theme();
        // A label (non-container) with no children should still render the widget, not a placeholder
        let node = WidgetNode::new(Widget::Label {
            text: "".to_string(),
        });
        assert!(!node.widget.is_container());
        let view = canvas.render_node(&node, &theme);
        let _ = view;
    }

    #[test]
    // Deliberate compile-time-constant guard: trips if the placeholder size
    // constant is ever edited outside the sane range.
    #[allow(clippy::assertions_on_constants)]
    fn placeholder_constants_are_reasonable() {
        assert!(
            PLACEHOLDER_MIN_SIZE >= 32.0,
            "placeholder should be at least 32pt"
        );
        assert!(
            PLACEHOLDER_MIN_SIZE <= 64.0,
            "placeholder should not be huge"
        );
    }

    // ── Alignment tests ──────────────────────────────────────────────

    #[test]
    fn align_resolve_vstack_left() {
        let (prop, val) = AlignAction::Left.resolve(false);
        assert!(matches!(prop, AlignProperty::AlignItems));
        assert!(matches!(val, AlignValue::Start));
    }

    #[test]
    fn align_resolve_hstack_left() {
        let (prop, val) = AlignAction::Left.resolve(true);
        assert!(matches!(prop, AlignProperty::JustifyContent));
        assert!(matches!(val, AlignValue::Start));
    }

    #[test]
    fn align_resolve_vstack_bottom() {
        let (prop, val) = AlignAction::Bottom.resolve(false);
        assert!(matches!(prop, AlignProperty::JustifyContent));
        assert!(matches!(val, AlignValue::End));
    }

    #[test]
    fn align_resolve_hstack_top() {
        let (prop, val) = AlignAction::Top.resolve(true);
        assert!(matches!(prop, AlignProperty::AlignItems));
        assert!(matches!(val, AlignValue::Start));
    }

    #[test]
    fn align_resolve_distribute_h_in_hstack() {
        let (prop, val) = AlignAction::DistributeH.resolve(true);
        assert!(matches!(prop, AlignProperty::JustifyContent));
        assert!(matches!(val, AlignValue::SpaceEvenly));
    }

    #[test]
    fn align_resolve_distribute_v_in_vstack() {
        let (prop, val) = AlignAction::DistributeV.resolve(false);
        assert!(matches!(prop, AlignProperty::JustifyContent));
        assert!(matches!(val, AlignValue::SpaceEvenly));
    }

    #[test]
    fn can_align_empty_selection() {
        let canvas = test_canvas();
        assert!(!canvas.can_align());
    }

    #[test]
    fn can_align_with_selection_in_vstack() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });
        assert!(canvas.can_align());
    }

    #[test]
    fn can_align_false_for_non_flow_parent() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::ZStack).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });
        assert!(!canvas.can_align());
    }

    #[test]
    fn align_selected_noop_on_non_flow_parent() {
        // A ZStack has no main axis, so align_selected must refuse to touch
        // the parent — otherwise a keyboard shortcut would silently push an
        // undo snapshot with an irrelevant style mutation.
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let zstack = WidgetNode::new(Widget::ZStack).with_child(child);
        let zstack_id = zstack.id.0.clone();
        canvas.project.update(|p| p.screens[0].root = zstack);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });

        canvas.align_selected(AlignAction::CenterH);

        let proj = canvas.project.get_untracked();
        let parent = proj.screens[0].root.find_node(&zstack_id);
        assert_eq!(parent.map(|n| n.style.align_items), Some(None));
        assert_eq!(parent.map(|n| n.style.justify_content), Some(None));
        assert!(!canvas.undo.borrow().can_undo(), "no-op must not push undo");
    }

    #[test]
    fn align_selected_sets_parent_align_items() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let vstack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        let vstack_id = vstack.id.0.clone();
        canvas.project.update(|p| p.screens[0].root = vstack);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });

        canvas.align_selected(AlignAction::Right);

        let proj = canvas.project.get_untracked();
        let parent = proj.screens[0].root.find_node(&vstack_id);
        assert_eq!(
            parent.map(|n| n.style.align_items),
            Some(Some(AlignItems::End))
        );
    }

    #[test]
    fn align_selected_sets_parent_justify_content() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let hstack = WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_child(child);
        let hstack_id = hstack.id.0.clone();
        canvas.project.update(|p| p.screens[0].root = hstack);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });

        canvas.align_selected(AlignAction::Left);

        let proj = canvas.project.get_untracked();
        let parent = proj.screens[0].root.find_node(&hstack_id);
        assert_eq!(
            parent.map(|n| n.style.justify_content),
            Some(Some(JustifyContent::Start))
        );
    }

    #[test]
    fn align_selected_is_undoable() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let vstack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        let vstack_id = vstack.id.0.clone();
        canvas.project.update(|p| p.screens[0].root = vstack);
        canvas.selection.update(|s| {
            s.insert(child_id);
        });

        canvas.align_selected(AlignAction::CenterH);

        // Parent should now have align_items: Center
        let proj = canvas.project.get_untracked();
        assert_eq!(
            proj.screens[0]
                .root
                .find_node(&vstack_id)
                .map(|n| n.style.align_items),
            Some(Some(AlignItems::Center))
        );

        // Undo should restore to None
        assert!(canvas.undo.borrow().can_undo());
        let current = canvas.project.get_untracked();
        let restored = canvas.undo.borrow_mut().undo(current);
        assert!(restored.is_some());
        let restored = restored.unwrap();
        assert_eq!(
            restored.screens[0]
                .root
                .find_node(&vstack_id)
                .map(|n| n.style.align_items),
            Some(None)
        );
    }

    #[test]
    fn rename_node_sets_name() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.rename_node(&child_id, "Greeting");

        let proj = canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Greeting"));
    }

    #[test]
    fn rename_node_trims_whitespace() {
        let canvas = test_canvas();
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.rename_node(&child_id, "  Hero Label  ");

        let proj = canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Hero Label"));
    }

    #[test]
    fn rename_node_empty_clears_custom_name() {
        let canvas = test_canvas();
        let mut child = WidgetNode::new(Widget::Label { text: "hi".into() });
        child.name = Some("Old Name".into());
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.rename_node(&child_id, "   ");

        let proj = canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        assert_eq!(node.and_then(|n| n.name.clone()), None);
    }

    #[test]
    fn rename_node_noop_skips_undo() {
        let canvas = test_canvas();
        let mut child = WidgetNode::new(Widget::Label { text: "hi".into() });
        child.name = Some("Hero".into());
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.rename_node(&child_id, "Hero");

        assert!(
            !canvas.undo.borrow().can_undo(),
            "no-op rename must not push undo"
        );
    }

    #[test]
    fn move_node_to_screen_transfers_subtree() {
        let canvas = test_canvas();
        // Add a second screen.
        canvas
            .project
            .update(|p| p.screens.push(Screen::new("Two")));
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.move_node_to_screen(&child_id, 1);

        let proj = canvas.project.get_untracked();
        assert!(
            proj.screens[0].root.find_node(&child_id).is_none(),
            "source screen must no longer contain the node"
        );
        assert!(
            proj.screens[1].root.find_node(&child_id).is_some(),
            "target screen must now contain the node"
        );
        assert_eq!(
            canvas.active_screen.get_untracked(),
            1,
            "active screen follows the move"
        );
        assert!(
            canvas.selection.get_untracked().contains(&child_id),
            "moved node becomes the new selection"
        );
    }

    #[test]
    fn move_node_to_same_screen_is_noop() {
        let canvas = test_canvas();
        canvas
            .project
            .update(|p| p.screens.push(Screen::new("Two")));
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.move_node_to_screen(&child_id, 0);

        assert!(
            !canvas.undo.borrow().can_undo(),
            "same-screen move must not push undo"
        );
    }

    #[test]
    fn move_node_to_screen_is_undoable() {
        let canvas = test_canvas();
        canvas
            .project
            .update(|p| p.screens.push(Screen::new("Two")));
        let child = WidgetNode::new(Widget::Label { text: "hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        canvas.project.update(|p| p.screens[0].root = root);

        canvas.move_node_to_screen(&child_id, 1);
        assert!(canvas.undo.borrow().can_undo());

        let current = canvas.project.get_untracked();
        let restored = canvas
            .undo
            .borrow_mut()
            .undo(current)
            .expect("undo returns state");
        assert!(
            restored.screens[0].root.find_node(&child_id).is_some(),
            "undo puts the node back in screen 0"
        );
        assert!(
            restored.screens[1].root.find_node(&child_id).is_none(),
            "undo removes the node from screen 1"
        );
    }

    #[test]
    fn canvas_wrapper_forwards_spacer_percent_width_and_flex_grow() {
        use crate::description::{Dimension, Edges};
        use lumina::{Role, TextMeasurer, ViewTree};
        use lumina_ui::theme::ObsidianTheme;

        struct CharMeasurer;
        impl TextMeasurer for CharMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                _font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.chars().count() as f32 * 8.0, line_height)
            }
        }

        let root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_style(NodeStyle {
                padding: Some(Edges::Uniform(16.0)),
                ..Default::default()
            })
            .with_child(
                WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        ..Default::default()
                    })
                    .with_child(WidgetNode::new(Widget::Label {
                        text: "Left".into(),
                    }))
                    .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                    .with_child(WidgetNode::new(Widget::Button {
                        text: "Right".into(),
                        variant: ButtonVariant::Primary,
                        icon: None,
                    })),
            )
            .with_child(
                WidgetNode::new(Widget::Panel { glass: None })
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        ..Default::default()
                    })
                    .with_child(
                        WidgetNode::new(Widget::TextInput {
                            placeholder: String::new(),
                            value: "Hi".into(),
                        })
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        }),
                    ),
            )
            .with_child(WidgetNode::new(Widget::Slider {
                min: 0.0,
                max: 100.0,
                value: 50.0,
                step: None,
            }));

        let canvas = test_canvas();
        let theme = ObsidianTheme::new();
        let view = canvas.build(&root, 800.0, 600.0, &theme);
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout_with_text(1000.0, 800.0, &mut CharMeasurer)
            .expect("layout");

        let artboard_id = tree.find_view_by_key("artboard").expect("artboard");
        let ab = tree.get_bounds(artboard_id).expect("artboard bounds");
        assert!((ab.width - 800.0).abs() < 1.0);

        let mut right_btn = None;
        let mut input_rect = None;
        let mut slider_rect = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Right") {
                right_btn = tree.get_bounds(v.id());
            } else if v.a11y().role == Role::TextField {
                input_rect = tree.get_bounds(v.id());
            } else if v.a11y().role == Role::Slider {
                slider_rect = tree.get_bounds(v.id());
            }
        });

        let btn = right_btn.expect("Right button");
        assert!(
            btn.x > ab.x + 600.0,
            "Spacer must push Right button near artboard right edge, got x={} (artboard {}..{})",
            btn.x,
            ab.x,
            ab.x + ab.width
        );

        let inp = input_rect.expect("TextInput");
        assert!(
            inp.width > 700.0,
            "100% TextInput inside 100% Panel should span artboard, got width={}",
            inp.width
        );

        let sld = slider_rect.expect("Slider");
        assert!(
            sld.width > 700.0,
            "Slider should span artboard inner width, got width={}",
            sld.width
        );
    }

    #[test]
    fn repeater_preview_copies_do_not_duplicate_selection_frame() {
        use lumina::ViewTree;
        use lumina_ui::theme::ObsidianTheme;

        let checkbox = WidgetNode::new(Widget::Checkbox {
            label: "Item".into(),
            checked: false,
        });
        let checkbox_id = checkbox.id.0.clone();
        let row = WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_child(checkbox);
        let repeater = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.items".into(),
                sample_count: 4,
                ..Default::default()
            })
            .with_child(row);
        let root = WidgetNode::new(Widget::ScrollView).with_child(repeater);

        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert(checkbox_id.clone());
        });
        let theme = ObsidianTheme::new();
        let view = canvas.build(&root, 400.0, 300.0, &theme);
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(600.0, 400.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);

        let layer = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("selection overlay layer");
        assert!(
            layer.z_index < 0,
            "selection overlay must stay beneath standard overlays (menus/modals)"
        );
        assert!(!layer.blocks_pointer);
        assert!(layer.hit_test_content);

        let mut frame_count = 0usize;
        let mut handle_count = 0usize;
        layer.tree.for_each_view(|v| {
            if let Some(k) = v.get_key() {
                if k == "selection-frame" || k.starts_with("selection-frame-") {
                    frame_count += 1;
                } else if k.starts_with("handle-") {
                    handle_count += 1;
                }
            }
        });
        assert_eq!(
            frame_count, 1,
            "only the editable template row should render a selection frame, not preview copies"
        );
        assert_eq!(
            handle_count, 0,
            "non-interactive corner resize handles must not be rendered"
        );

        let node_id = tree
            .find_view_by_key(&canvas_node_key(&checkbox_id))
            .expect("selected node");
        let nb = tree
            .get_rendered_bounds(node_id)
            .expect("selected node bounds");
        let frame_id = layer
            .tree
            .find_view_by_key("selection-frame")
            .expect("selection-frame");
        let fb = layer.tree.get_bounds(frame_id).expect("frame bounds");
        let expected_outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
        assert!(
            (fb.x - (nb.x - expected_outset)).abs() < 0.01
                && (fb.y - (nb.y - expected_outset)).abs() < 0.01,
            "selection overlay frame must sit outset around edge-flush node without artboard/ScrollView clipping: frame={fb:?}, node={nb:?}"
        );
    }

    #[test]
    fn selection_frame_adds_uniform_padding_around_text_area_and_handles_clear_content() {
        use lumina::ViewTree;
        use lumina_ui::theme::ObsidianTheme;

        let text_area = WidgetNode::new(Widget::TextArea {
            placeholder: "Notes".into(),
            value: "Hello world".into(),
            rows: Some(3),
        });
        let ta_id = text_area.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_style(NodeStyle {
                padding: Some(crate::description::Edges::Uniform(16.0)),
                ..Default::default()
            })
            .with_child(text_area);

        let canvas = test_canvas();
        canvas.pan_x.set(50.0);
        canvas.pan_y.set(40.0);
        canvas.selection.update(|s| {
            s.insert(ta_id.clone());
        });

        let theme = ObsidianTheme::new();
        let view = canvas.build(&root, 400.0, 300.0, &theme);
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(600.0, 400.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);

        let node_bounds = tree
            .get_rendered_bounds(
                tree.find_view_by_key(&canvas_node_key(&ta_id))
                    .expect("text area wrapper"),
            )
            .expect("text area bounds");
        let layer = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("selection overlay");
        let frame_bounds = layer
            .tree
            .get_bounds(
                layer
                    .tree
                    .find_view_by_key("selection-frame")
                    .expect("selection-frame"),
            )
            .expect("frame bounds");

        // Inner edge of the 2px border must be SELECTION_PADDING clear of every edge.
        let inner_left = frame_bounds.x + SELECTION_BORDER_WIDTH;
        let inner_top = frame_bounds.y + SELECTION_BORDER_WIDTH;
        let inner_right = frame_bounds.x + frame_bounds.width - SELECTION_BORDER_WIDTH;
        let inner_bottom = frame_bounds.y + frame_bounds.height - SELECTION_BORDER_WIDTH;
        assert!((node_bounds.x - inner_left - SELECTION_PADDING).abs() < 0.01);
        assert!((node_bounds.y - inner_top - SELECTION_PADDING).abs() < 0.01);
        assert!(
            (inner_right - (node_bounds.x + node_bounds.width) - SELECTION_PADDING).abs() < 0.01
        );
        assert!(
            (inner_bottom - (node_bounds.y + node_bounds.height) - SELECTION_PADDING).abs() < 0.01
        );

        // Non-interactive corner resize handles must not be drawn until widget
        // drag-resizing exists (no false affordances).
        assert!(layer.tree.find_view_by_key("handle-nw").is_none());
        assert!(layer.tree.find_view_by_key("handle-se").is_none());
    }

    #[test]
    fn selection_overlay_tracks_zoom_viewport_clip_multi_select_and_clear() {
        use lumina::ViewTree;
        use lumina_ui::theme::ObsidianTheme;

        let a = WidgetNode::new(Widget::Label { text: "A".into() });
        let b = WidgetNode::new(Widget::Label { text: "B".into() });
        let a_id = a.id.0.clone();
        let b_id = b.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(a)
            .with_child(b);

        let canvas = test_canvas();
        canvas.zoom.set(2.0);
        canvas.pan_x.set(30.0);
        canvas.pan_y.set(20.0);
        canvas.selection.update(|s| {
            s.insert(a_id.clone());
        });

        let theme = ObsidianTheme::new();
        let sidebar = View::new().style(Style::new().width(180.0).height_percent(100.0));
        // Overwrite the canvas root key to `"canvas"`, mirroring `workspace.rs`'s
        // `component("canvas", ...)` wrapper so viewport fallback lookup is covered.
        let canvas_view = canvas.build(&root, 300.0, 200.0, &theme).key("canvas");
        let wrapped = View::new()
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .height_percent(100.0),
            )
            .child(sidebar)
            .child(canvas_view);
        let mut tree = ViewTree::new(wrapped).expect("workspace tree");
        tree.compute_layout(800.0, 500.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);

        let vp_bounds = tree
            .get_rendered_bounds(tree.find_view_by_key("canvas").expect("viewport"))
            .expect("viewport bounds");
        let a_bounds = tree
            .get_rendered_bounds(tree.find_view_by_key(&canvas_node_key(&a_id)).expect("a"))
            .expect("a bounds");

        let layer = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("selection overlay");
        let clip_bounds = layer
            .tree
            .get_bounds(
                layer
                    .tree
                    .find_view_by_key("canvas-selection-clip")
                    .expect("clip"),
            )
            .expect("clip bounds");
        assert!(
            (clip_bounds.x - vp_bounds.x).abs() < 0.01
                && (clip_bounds.width - vp_bounds.width).abs() < 0.01,
            "selection clip container must match canvas-viewport: clip={clip_bounds:?}, vp={vp_bounds:?}"
        );

        let frame_bounds = layer
            .tree
            .get_bounds(
                layer
                    .tree
                    .find_view_by_key("selection-frame")
                    .expect("frame"),
            )
            .expect("frame bounds");
        let expected_outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
        assert!(
            (frame_bounds.x - (a_bounds.x - expected_outset)).abs() < 0.01
                && (frame_bounds.width - (a_bounds.width + expected_outset * 2.0)).abs() < 0.01,
            "selection padding stays constant in logical pixels under 2x zoom: frame={frame_bounds:?}, node={a_bounds:?}"
        );

        // Multi-select renders two frames and omits corner handles.
        canvas.selection.update(|s| {
            s.insert(b_id.clone());
        });
        canvas.sync_selection_overlay(&mut tree);
        let layer = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("multi-select overlay");
        let mut frames = 0usize;
        let mut handles = 0usize;
        layer.tree.for_each_view(|v| {
            if let Some(k) = v.get_key() {
                if k == "selection-frame" || k.starts_with("selection-frame-") {
                    frames += 1;
                } else if k.starts_with("handle-") {
                    handles += 1;
                }
            }
        });
        assert_eq!(frames, 2);
        assert_eq!(handles, 0);

        // Clearing selection removes the overlay layer.
        canvas.selection.update(|s| s.clear());
        canvas.sync_selection_overlay(&mut tree);
        assert!(tree.overlay(SELECTION_OVERLAY_KEY).is_none());
    }

    #[test]
    fn toggle_repeater_enables_and_disables_on_containers_only() {
        let canvas = test_canvas();
        let leaf = WidgetNode::new(Widget::Label { text: "Hi".into() });
        let leaf_id = leaf.id.0.clone();
        let stack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(leaf);
        let stack_id = stack.id.0.clone();
        canvas.project.update(|p| {
            p.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(stack);
        });

        // Non-container is a no-op
        canvas.toggle_repeater(&leaf_id);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&leaf_id)
                .unwrap()
                .repeater
                .is_none()
        );

        // Container toggles on then off
        canvas.toggle_repeater(&stack_id);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&stack_id)
                .unwrap()
                .repeater
                .is_some()
        );
        canvas.toggle_repeater(&stack_id);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&stack_id)
                .unwrap()
                .repeater
                .is_none()
        );
    }

    #[test]
    fn canvas_leaf_widgets_are_inert_so_internal_children_never_intercept_hit_tests() {
        use lumina::ViewTree;
        use lumina_ui::theme::ObsidianTheme;

        let leaf_nodes = vec![
            WidgetNode::new(Widget::RadioGroup {
                options: vec!["Obsidian".into(), "Frosted".into(), "High Contrast".into()],
                selected: 0,
            }),
            WidgetNode::new(Widget::Checkbox {
                label: "Design system tokens".into(),
                checked: true,
            }),
            WidgetNode::new(Widget::Toggle {
                label: "Notifications".into(),
                on: true,
            }),
            WidgetNode::new(Widget::Tabs {
                labels: vec!["General".into(), "Advanced".into()],
                active: 0,
            }),
            WidgetNode::new(Widget::Slider {
                min: 0.0,
                max: 100.0,
                value: 50.0,
                step: Some(1.0),
            }),
            WidgetNode::new(Widget::NumberInput {
                value: 42.0,
                min: Some(0.0),
                max: Some(100.0),
                step: Some(1.0),
                precision: Some(0),
            }),
            WidgetNode::new(Widget::TextArea {
                placeholder: "Notes".into(),
                value: "Hello".into(),
                rows: Some(2),
            }),
            WidgetNode::new(Widget::Select {
                options: vec!["One".into(), "Two".into()],
                selected: Some(0),
                placeholder: String::new(),
            }),
            WidgetNode::new(Widget::Button {
                text: "Save".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            }),
            WidgetNode::new(Widget::Chip {
                text: "Design".into(),
                selected: false,
            }),
        ];

        let ids: Vec<(String, &'static str)> = leaf_nodes
            .iter()
            .map(|n| (n.id.0.clone(), n.widget.type_name()))
            .collect();

        // Nest inside a Panel + VStack to confirm containers stay transparent
        // for hit-testing while leaf subtrees are completely inert.
        let mut inner = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        for node in leaf_nodes {
            inner = inner.with_child(node);
        }
        let panel = WidgetNode::new(Widget::Panel { glass: None }).with_child(inner);
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(panel);

        let canvas = test_canvas();
        let theme = ObsidianTheme::new();
        let view = View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .height_percent(100.0),
            )
            .child(canvas.build(&root, 400.0, 900.0, &theme));
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(600.0, 1000.0).expect("layout");

        for (id, type_name) in ids {
            let wrapper_id = tree
                .find_view_by_key(&canvas_node_key(&id))
                .expect("leaf wrapper");
            let bounds = tree
                .get_rendered_bounds(wrapper_id)
                .expect("leaf wrapper bounds");
            assert!(
                bounds.width > 0.0 && bounds.height > 0.0,
                "{type_name} should lay out with positive size: {bounds:?}"
            );

            // Sample interior points (including near left/top where radio circles,
            // checkbox boxes, and tabs sit, and near bottom-right where steppers
            // and textarea resize grips sit).
            for &(fx, fy) in &[
                (0.1, 0.2),
                (0.5, 0.5),
                (0.9, 0.8),
                (0.15, 0.5),
                (0.15, 0.85),
            ] {
                let px = bounds.x + bounds.width * fx;
                let py = bounds.y + bounds.height * fy;
                let hit = tree.node_at(px, py);
                assert_eq!(
                    hit,
                    Some(wrapper_id),
                    "{type_name} at ({px:.1}, {py:.1}) hit internal child {hit:?} instead of canvas wrapper {wrapper_id:?}"
                );
            }
        }
    }

    #[test]
    fn selection_overlay_shows_tooltip_and_validation_badges_and_error_preview() {
        use crate::description::{TooltipConfig, ValidationRule, ValidationType};

        let input = WidgetNode::new(Widget::TextInput {
            placeholder: "Email".into(),
            value: String::new(),
        })
        .with_tooltip(TooltipConfig::new("Enter email"))
        .with_validation(vec![ValidationRule::new(
            ValidationType::Required,
            "Email is required",
        )]);
        let input_id = input.id.0.clone();

        let mut project = Project::new("BadgeTest");
        project.screens[0].root =
            WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(input);

        let proj_sig = Signal::new(project.clone());
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(proj_sig, active_screen, undo, ToastHost::new());
        canvas.selection.update(|s| {
            s.insert(input_id.clone());
        });

        let theme = test_theme();
        let view = View::new()
            .style(Style::new().column().width(600.0).height(500.0))
            .child(canvas.build(&project.screens[0].root, 400.0, 300.0, &theme));
        let mut tree = ViewTree::new(view).expect("tree");
        tree.compute_layout(600.0, 500.0).expect("layout");

        // Design mode must NOT attach hover Tooltip overlays on the canvas.
        let tooltip_regs = tree
            .query_user_data::<lumina_ui::overlay::OverlayRegistration>()
            .filter(|(_, _, r, _)| matches!(r, lumina_ui::overlay::OverlayRegistration::Tooltip(_)))
            .count();
        assert_eq!(
            tooltip_regs, 0,
            "design canvas must not render hover tooltips"
        );

        // Selection overlay must display both tooltip and validation indicator badges.
        canvas.sync_selection_overlay(&mut tree);
        let overlay = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("selection overlay");
        assert!(
            overlay
                .tree
                .find_view_by_key("selection-badge-tooltip")
                .is_some(),
            "tooltip badge should appear on selection frame"
        );
        assert!(
            overlay
                .tree
                .find_view_by_key("selection-badge-validation")
                .is_some(),
            "validation badge should appear on selection frame"
        );

        // Enabling design-time error preview renders the error message text on the canvas.
        canvas.error_preview_nodes.update(|s| {
            s.insert(input_id.clone());
        });
        let err_view = canvas.build(&project.screens[0].root, 400.0, 300.0, &theme);
        let err_tree = ViewTree::new(err_view).expect("err tree");
        let mut saw_error_msg = false;
        err_tree.for_each_view(|v| {
            if v.text_content()
                .is_some_and(|t| t.text == "Email is required")
            {
                saw_error_msg = true;
            }
        });
        assert!(
            saw_error_msg,
            "error-state preview toggle should show validation error text on canvas"
        );
    }

    #[test]
    fn overlay_screen_canvas_composites_underneath_scrim_and_chrome() {
        let mut project = Project::new("OverlayCanvas");
        project.screens[0].width = 400.0;
        project.screens[0].height = 600.0;

        // Modal overlay screen with explicit max_width
        let mut modal = Screen::new_overlay(
            "SettingsModal",
            ScreenPresentation::Modal {
                max_width: Some(300.0),
                max_height: Some(240.0),
            },
        );
        modal.width = 400.0;
        modal.height = 600.0;

        // Sheet overlay screen with fixed 260px height + grabber
        let mut sheet = Screen::new_overlay(
            "FilterSheet",
            ScreenPresentation::Sheet {
                detent: Some(SheetDetent::Height(260.0)),
                grabber: true,
            },
        );
        sheet.width = 400.0;
        sheet.height = 600.0;

        // Drawer overlay screen on trailing edge, 220px wide
        let mut drawer = Screen::new_overlay(
            "NavDrawer",
            ScreenPresentation::Drawer {
                edge: DrawerEdgeKind::Trailing,
                size: 220.0,
            },
        );
        drawer.width = 400.0;
        drawer.height = 600.0;

        project.screens.extend([modal, sheet, drawer]);
        let proj_sig = Signal::new(project);
        let active_screen = Signal::new(1);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(proj_sig, active_screen.clone(), undo, ToastHost::new());

        // 1. Modal composites dimmed underneath + scrim + centered 300x240 chrome + resize handles.
        let mut tree = ViewTree::new(canvas.build_active()).expect("modal tree");
        tree.compute_layout(800.0, 800.0).expect("modal layout");
        assert!(tree.find_view_by_key("overlay-underneath").is_some());
        assert!(tree.find_view_by_key("overlay-scrim").is_some());
        assert!(tree.find_view_by_key("overlay-resize-modal-w").is_some());
        assert!(tree.find_view_by_key("overlay-resize-modal-h").is_some());
        let chrome_id = tree
            .find_view_by_key("overlay-chrome")
            .expect("modal chrome");
        let cb = tree.get_bounds(chrome_id).expect("modal chrome bounds");
        assert!((cb.width - 300.0).abs() < 1.0, "modal width={}", cb.width);
        assert!(
            (cb.height - 240.0).abs() < 1.0,
            "modal height={}",
            cb.height
        );

        // 2. Sheet anchors at bottom of 600px artboard with height 260px and grabber.
        active_screen.set(2);
        let mut tree = ViewTree::new(canvas.build_active()).expect("sheet tree");
        tree.compute_layout(800.0, 800.0).expect("sheet layout");
        assert!(tree.find_view_by_key("overlay-sheet-grabber").is_some());
        assert!(tree.find_view_by_key("overlay-resize-sheet-h").is_some());
        let chrome_id = tree
            .find_view_by_key("overlay-chrome")
            .expect("sheet chrome");
        let sb = tree.get_bounds(chrome_id).expect("sheet bounds");
        assert!((sb.width - 400.0).abs() < 1.0, "sheet width={}", sb.width);
        assert!(
            (sb.height - 260.0).abs() < 1.0,
            "sheet height={}",
            sb.height
        );

        // 3. Trailing drawer anchors at right edge with width 220px.
        active_screen.set(3);
        let mut tree = ViewTree::new(canvas.build_active()).expect("drawer tree");
        tree.compute_layout(800.0, 800.0).expect("drawer layout");
        assert!(
            tree.find_view_by_key("overlay-resize-drawer-size")
                .is_some()
        );
        let chrome_id = tree
            .find_view_by_key("overlay-chrome")
            .expect("drawer chrome");
        let db = tree.get_bounds(chrome_id).expect("drawer bounds");
        assert!((db.width - 220.0).abs() < 1.0, "drawer width={}", db.width);
        assert!(
            (db.height - 600.0).abs() < 1.0,
            "drawer height={}",
            db.height
        );
    }

    #[test]
    fn overlay_modal_chrome_and_scrim_lift_above_underneath_screen_text() {
        let mut project = crate::workspace::sample_project();
        let mut modal = Screen::new_overlay(
            "BigModal",
            ScreenPresentation::Modal {
                max_width: Some(600.0),
                max_height: Some(580.0),
            },
        );
        modal.width = project.screens[0].width;
        modal.height = project.screens[0].height;
        let modal_idx = project.screens.len();
        project.screens.push(modal);

        let proj_sig = Signal::new(project);
        let active_screen = Signal::new(modal_idx);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(proj_sig, active_screen, undo, ToastHost::new());

        struct StubTextMeasurer;
        impl lumina::TextMeasurer for StubTextMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }

        let root = View::new()
            .style(Style::new().column().size(1200.0, 900.0))
            .child(canvas.build_active());
        let mut tree = ViewTree::new(root).expect("modal tree");
        tree.compute_layout_with_text(1200.0, 900.0, &mut StubTextMeasurer)
            .expect("modal layout");

        let underneath_style = tree
            .find_view_by_key("overlay-underneath")
            .and_then(|id| tree.get_style(id))
            .expect("overlay-underneath");
        assert!(
            underneath_style.subtree_opacity < 1.0,
            "underlying screen must use subtree_opacity so its children dim"
        );

        let scrim_z = tree
            .find_view_by_key("overlay-scrim")
            .and_then(|id| tree.get_style(id))
            .expect("overlay-scrim")
            .z_index;
        let host_z = tree
            .find_view_by_key("overlay-modal-host")
            .and_then(|id| tree.get_style(id))
            .expect("overlay-modal-host")
            .z_index;
        assert!(
            scrim_z > 10.0,
            "scrim must lift above underlying screen text and widgets: {scrim_z}"
        );
        assert!(
            host_z > scrim_z,
            "modal chrome must lift above scrim: host={host_z} scrim={scrim_z}"
        );

        // Verify in the generated clipped scene that underlying Taskflow labels
        // sit strictly below the modal card's quad z-index.
        let interaction = lumina::InteractionContext::new();
        let scene = tree.generate_clipped_scene_uncached(&interaction, 0.0);
        let kpi_texts: Vec<_> = scene
            .text
            .iter()
            .filter(|t| {
                matches!(
                    t.text.as_str(),
                    "Tasks Completed" | "Sprint Progress" | "On Track" | "73%"
                )
            })
            .collect();
        assert!(
            !kpi_texts.is_empty(),
            "expected underlying KPI labels in scene"
        );
        for item in &kpi_texts {
            assert!(
                item.z_index < scrim_z,
                "underlying text {:?} at z={} must stay below scrim z={scrim_z}",
                item.text,
                item.z_index
            );
            assert!(
                item.z_index < host_z,
                "underlying text {:?} at z={} must stay below modal z={host_z}",
                item.text,
                item.z_index
            );
        }
    }

    #[test]
    fn canvas_node_states_switch_isolate_and_layout_switcher() {
        let mut proj = Project::new("CanvasStates");
        let card = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_name("Task Card")
            .with_child(WidgetNode::new(Widget::Label {
                text: "Default body".into(),
            }));
        let card_id = card.id.0.clone();
        proj.screens[0].root.children.push(card);

        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(project.clone(), active_screen, undo, ToastHost::new());

        // Add "loading" state — clones default, activates "loading", selects variant root.
        assert!(canvas.add_node_state(&card_id, "loading").is_ok());
        assert_eq!(
            canvas
                .active_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("loading")
        );
        let loading_root_id = project.get_untracked().screens[0]
            .root
            .find_node(&card_id)
            .unwrap()
            .states["loading"]
            .id
            .0
            .clone();
        assert!(canvas.selection.get_untracked().contains(&loading_root_id));

        // Build canvas & verify switcher pill + active variant root render and lay out cleanly.
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
        tree.compute_layout(900.0, 700.0).expect("canvas layout");
        assert!(tree.find_view_by_key("canvas-state-switcher").is_some());
        assert!(tree.find_view_by_key("canvas-state-pill-default").is_some());
        assert!(tree.find_view_by_key("canvas-state-pill-loading").is_some());
        assert!(
            tree.find_view_by_key(&canvas_node_key(&loading_root_id))
                .is_some(),
            "active loading variant must render in place of default"
        );
        let sw_bounds = tree
            .get_bounds(tree.find_view_by_key("canvas-state-switcher").unwrap())
            .expect("switcher bounds");
        assert!(
            sw_bounds.width > 40.0 && sw_bounds.height >= 24.0,
            "unexpected switcher bounds: {sw_bounds:?}"
        );

        // State isolation: Delete on state variant root is refused (does not remove state).
        canvas.delete_selected();
        assert!(
            project.get_untracked().screens[0]
                .root
                .find_node(&loading_root_id)
                .is_some()
        );

        // Rename state updates active_states map; invalid name rejected.
        assert!(
            canvas
                .rename_node_state(&card_id, "loading", "123bad")
                .is_err()
        );
        assert!(
            canvas
                .rename_node_state(&card_id, "loading", "fetching")
                .is_ok()
        );
        assert_eq!(
            canvas
                .active_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("fetching")
        );

        // Switching to Default restores card_id selection.
        canvas.set_node_state(&card_id, None);
        assert!(!canvas.active_states.get_untracked().contains_key(&card_id));
        assert!(canvas.selection.get_untracked().contains(&card_id));

        // Removing state cleans up states map.
        canvas.remove_node_state(&card_id, "fetching");
        assert!(
            !project.get_untracked().screens[0]
                .root
                .find_node(&card_id)
                .unwrap()
                .has_states()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn image_widget_matches_intrinsic_bounds_and_resizes_inner_view_when_style_changes() {
        let tmp = std::env::temp_dir().join(format!(
            "lumina-builder-canvas-img-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&tmp).unwrap();
        let img_path = tmp.join("wide.svg");
        std::fs::write(
            &img_path,
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 240 120\"><rect width=\"240\" height=\"120\" fill=\"#3b82f6\"/></svg>",
        )
        .unwrap();

        let mut proj = Project::new("ImageBounds");
        let img_node = WidgetNode::new(Widget::Image {
            source: img_path.to_string_lossy().into_owned(),
            fit: Some(crate::description::ImageFit::Contain),
            alt: "Wide".into(),
            tint: None,
            corner_radius: None,
        });
        let img_id = img_node.id.0.clone();
        proj.screens[0].root.children.push(img_node);

        let project = Signal::new(proj);
        let active_screen = Signal::new(0usize);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let canvas = CanvasState::new(project.clone(), active_screen, undo, toasts);
        let node_key = canvas_node_key(&img_id);

        fn find_first_child_id(view: &View, target: lumina::ViewId) -> Option<lumina::ViewId> {
            if view.id() == target {
                return view.child_views().first().map(View::id);
            }
            for child in view.child_views() {
                if let Some(found) = find_first_child_id(child, target) {
                    return Some(found);
                }
            }
            None
        }

        // 1. Unsized image matches its intrinsic 240x120 dimensions on BOTH wrapper and inner image.
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
        tree.compute_layout(900.0, 700.0).expect("canvas layout");
        let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
        let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
        let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
        let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
        assert!(
            (wrapper_bounds.width - 240.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!(
            (wrapper_bounds.height - 120.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!((inner_bounds.width - 240.0).abs() < 0.5, "{inner_bounds:?}");
        assert!(
            (inner_bounds.height - 120.0).abs() < 0.5,
            "{inner_bounds:?}"
        );

        // 2. Shrinking width to 80px (with height 120px) resizes the inner image to 80x120 with Contain.
        project.update(|p| {
            let n = p.screens[0].root.find_node_mut(&img_id).unwrap();
            n.style.width = Some(Dimension::Px(80.0));
            n.style.height = Some(Dimension::Px(120.0));
        });
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree resized");
        tree.compute_layout(900.0, 700.0)
            .expect("canvas layout resized");
        let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
        let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
        let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
        let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
        assert!(
            (wrapper_bounds.width - 80.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!(
            (wrapper_bounds.height - 120.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!((inner_bounds.width - 80.0).abs() < 0.5, "{inner_bounds:?}");
        assert!(
            (inner_bounds.height - 120.0).abs() < 0.5,
            "{inner_bounds:?}"
        );
        assert_eq!(
            tree.get_style(inner_id).expect("inner style").image_fit,
            lumina::ImageFit::Contain
        );

        // 3. Setting only width=100px (height=None) scales height proportionally to 50px (2:1 aspect).
        project.update(|p| {
            let n = p.screens[0].root.find_node_mut(&img_id).unwrap();
            n.style.width = Some(Dimension::Px(100.0));
            n.style.height = None;
        });
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree aspect");
        tree.compute_layout(900.0, 700.0)
            .expect("canvas layout aspect");
        let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
        let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
        let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
        let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
        assert!(
            (wrapper_bounds.width - 100.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!(
            (wrapper_bounds.height - 50.0).abs() < 0.5,
            "{wrapper_bounds:?}"
        );
        assert!((inner_bounds.width - 100.0).abs() < 0.5, "{inner_bounds:?}");
        assert!((inner_bounds.height - 50.0).abs() < 0.5, "{inner_bounds:?}");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn multi_artboard_renders_each_size_class_independently() {
        let mut proj = Project::new("MultiArtboard");
        proj.artboards = vec![
            Artboard::new("Desktop", 880.0, 620.0),
            Artboard::new("Mobile", 390.0, 844.0),
        ];

        // Row on Regular/Expanded, Column on Compact, with a sidebar hidden on Compact.
        let mut sidebar = WidgetNode::new(Widget::Panel { glass: None });
        sidebar.style.width = Some(Dimension::Px(200.0));
        sidebar.style.height = Some(Dimension::Px(100.0));
        sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.hidden = Some(true);
        });
        let sidebar_id = sidebar.id.0.clone();

        let mut card = WidgetNode::new(Widget::Panel { glass: None });
        card.style.width = Some(Dimension::Px(120.0));
        card.style.height = Some(Dimension::Px(60.0));
        let card_id = card.id.0.clone();

        let mut row = WidgetNode::new(Widget::HStack { gap: Some(12.0) })
            .with_child(sidebar)
            .with_child(card);
        row.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.direction = Some(crate::description::StackDirection::Vertical);
        });
        proj.screens[0].root = row;

        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let canvas = CanvasState::new(project, active_screen, undo, toasts);

        // Active artboard = 0 (Desktop, Regular): sidebar is visible, row is horizontal.
        let mut tree = ViewTree::new(canvas.build_active()).expect("multi-artboard tree");
        tree.compute_layout(1600.0, 1000.0)
            .expect("multi-artboard layout");

        let desktop_ab = tree.find_view_by_key("artboard").expect("active artboard");
        let mobile_ab = tree
            .find_view_by_key("artboard-1")
            .expect("second artboard");
        let db = tree.get_bounds(desktop_ab).expect("desktop bounds");
        let mb = tree.get_bounds(mobile_ab).expect("mobile bounds");
        assert!((db.width - 880.0).abs() < 1.0, "{db:?}");
        assert!((mb.width - 390.0).abs() < 1.0, "{mb:?}");
        assert!(
            mb.x >= db.x + db.width + 60.0,
            "mobile artboard should sit to the right of desktop with gap: desktop={db:?} mobile={mb:?}"
        );

        // Sidebar is rendered on Desktop (active artboard 0) with width 200
        let sb_desktop = tree
            .find_view_by_key(&canvas_node_key(&sidebar_id))
            .expect("sidebar on desktop");
        let sb_bounds = tree.get_bounds(sb_desktop).expect("sidebar bounds");
        assert!((sb_bounds.width - 200.0).abs() < 1.0, "{sb_bounds:?}");

        // Sidebar is hidden on Mobile (inactive artboard 1): no wrapper key for it on artboard 1
        assert!(
            tree.find_view_by_key(&format!("canvas-ab-1-node-{sidebar_id}"))
                .is_none(),
            "Compact-hidden sidebar must not render on Mobile artboard"
        );
        // Card still renders on Mobile artboard
        assert!(
            tree.find_view_by_key(&format!("canvas-ab-1-node-{card_id}"))
                .is_some(),
            "Card should render on Mobile artboard"
        );

        // Flip orientation swaps active artboard dimensions
        canvas.flip_active_artboard_orientation();
        let (_, ab_after, _) = canvas.active_artboard_info().expect("active ab");
        assert!((ab_after.width - 620.0).abs() < 0.5);
        assert!((ab_after.height - 880.0).abs() < 0.5);
    }

    #[test]
    fn repeater_selection_badge_and_sample_data_preview_count() {
        let lbl = WidgetNode::new(Widget::Label {
            text: "Static".into(),
        })
        .with_binding("text", "row.title");
        let lbl_id = lbl.id.0.clone();
        let rep = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.rows".into(),
                item_var: "row".into(),
                key: Some("id".into()),
                sample_data: Some(vec![
                    serde_json::json!({ "id": 1, "title": "Alpha" }),
                    serde_json::json!({ "id": 2, "title": "Beta" }),
                    serde_json::json!({ "id": 3, "title": "Gamma" }),
                ]),
                sample_count: 3,
            })
            .with_child(lbl);
        let rep_id = rep.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(rep.clone());

        let canvas = test_canvas();
        canvas.project.update(|p| p.screens[0].root = root.clone());
        let theme = test_theme();
        assert_eq!(canvas.render_children(&rep, &theme).len(), 3);

        // Dialing sample_count down from 3 -> 2 updates the canvas copy count immediately.
        let mut rep_two = rep.clone();
        rep_two.repeater.as_mut().unwrap().sample_count = 2;
        assert_eq!(canvas.render_children(&rep_two, &theme).len(), 2);

        canvas.selection.update(|s| {
            s.insert(rep_id);
        });
        let view = canvas.build(&root, 400.0, 300.0, &theme);
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(600.0, 400.0).expect("layout");
        // Preview copies (rep-0-*, rep-1-*) must use subtree_opacity 0.6 so children dim.
        let copy1_style = tree
            .find_view_by_key(&format!("rep-0-{lbl_id}"))
            .and_then(|id| tree.get_style(id))
            .expect("first preview copy");
        assert!(
            (copy1_style.subtree_opacity - 0.6).abs() < 1e-4,
            "expected preview copy subtree_opacity 0.6, got {}",
            copy1_style.subtree_opacity
        );
        canvas.sync_selection_overlay(&mut tree);
        struct StubMeasurer;
        impl lumina::TextMeasurer for StubMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.chars().count() as f32 * font_size * 0.6, line_height)
            }
        }
        assert!(
            tree.layout_pending_overlays_with_text(600.0, 400.0, &mut StubMeasurer)
                .expect("overlay text layout"),
            "sync_selection_overlay must mark overlay pending text layout"
        );
        let layer = tree
            .overlay(SELECTION_OVERLAY_KEY)
            .expect("selection overlay");
        let (_, badge_bounds) = layer
            .tree
            .view_by_key("selection-badge-repeater")
            .expect("selecting a repeater container must render its ×N badge");
        let (_, text_bounds) = layer
            .tree
            .view_by_key("selection-badge-repeater-label")
            .expect("repeater badge label");
        let pill_center = badge_bounds.x + badge_bounds.width * 0.5;
        let text_center = text_bounds.x + text_bounds.width * 0.5;
        assert!(
            (pill_center - text_center).abs() < 0.5,
            "×N label must be centered inside pill: pill={badge_bounds:?}, text={text_bounds:?}"
        );
    }

    #[test]
    fn apply_node_style_supports_per_edge_borders_on_style_and_material() {
        use crate::description::{BorderColors, ColorValue, Edges};

        let left_only = NodeStyle {
            border_width: Some(Edges::Individual {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 5.0,
            }),
            border_color: Some(BorderColors::Individual {
                top: None,
                right: None,
                bottom: None,
                left: Some(ColorValue::hex("#3B82F6")),
            }),
            ..NodeStyle::default()
        };

        // On a view that starts with a 1px theme border, left-only clears T/R/B.
        let base = View::new()
            .key("per-edge-style")
            .style(Style::new().border(1.0, Color::WHITE));
        let styled = apply_node_style(base, &left_only, None);
        let tree = ViewTree::new(styled).expect("styled tree");
        let vid = tree.find_view_by_key("per-edge-style").expect("view");
        let st = tree.get_style(vid).expect("style");
        assert_eq!(st.border_widths(), [0.0, 0.0, 0.0, 5.0]);
        assert_eq!(st.border_edges()[3], Some((5.0, Color::hex(0x3B82F6))));

        // On a material that starts with a 1px uniform border, left-only clears T/R/B too.
        let mat = lumina::Material::new().border(1.0, Color::WHITE);
        let styled_mat = apply_node_style(View::new().key("per-edge-mat"), &left_only, Some(mat));
        let mat_tree = ViewTree::new(styled_mat).expect("mat tree");
        let mvid = mat_tree.find_view_by_key("per-edge-mat").expect("view");
        let mst = mat_tree.get_style(mvid).expect("style");
        assert_eq!(mst.border_widths(), [0.0, 0.0, 0.0, 5.0]);
    }

    #[test]
    fn focus_overlay_syncs_badges_steps_selection_and_clears_when_toggled_off() {
        let mut proj = Project::new("Focus Overlay Test");
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        let heading = WidgetNode::new(Widget::Label {
            text: "Header".into(),
        });
        let first_btn = WidgetNode::new(Widget::Button {
            text: "First".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let first_id = first_btn.id.0.clone();
        let input = WidgetNode::new(Widget::TextInput {
            placeholder: "Search".into(),
            value: String::new(),
        });
        let input_id = input.id.0.clone();
        let second_btn = WidgetNode::new(Widget::Button {
            text: "Done".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        let second_id = second_btn.id.0.clone();
        root.children = vec![heading, first_btn, input, second_btn];
        proj.screens[0].root = root;

        let canvas = CanvasState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );

        // Off by default: neither HUD nor overlay layer is mounted.
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
        tree.compute_layout(800.0, 600.0).expect("layout");
        canvas.sync_focus_overlay(&mut tree);
        assert!(
            tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
                .is_none()
        );
        assert!(tree.find_view_by_key("canvas-focus-hud").is_none());

        // Turn on: HUD renders inside viewport and overlay layer shows 3 badges.
        canvas.toggle_focus_overlay();
        assert!(canvas.focus_overlay.get_untracked());
        let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree on");
        tree.compute_layout(800.0, 600.0).expect("layout on");
        canvas.sync_focus_overlay(&mut tree);
        assert!(tree.find_view_by_key("canvas-focus-hud").is_some());
        let layer = tree
            .overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .expect("focus overlay layer mounted");
        assert!(layer.tree.find_view_by_key("focus-badge-0-1").is_some());
        assert!(layer.tree.find_view_by_key("focus-badge-0-2").is_some());
        assert!(layer.tree.find_view_by_key("focus-badge-0-3").is_some());
        assert!(layer.tree.find_view_by_key("focus-badge-0-4").is_none());

        // Stepping forward wraps 1 -> 2 -> 3 -> 1, backward wraps 1 -> 3.
        canvas.step_focus_stop(false);
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([first_id.clone()])
        );
        canvas.step_focus_stop(false);
        assert_eq!(canvas.selection.get_untracked(), HashSet::from([input_id]));
        canvas.step_focus_stop(false);
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([second_id.clone()])
        );
        canvas.step_focus_stop(false);
        assert_eq!(canvas.selection.get_untracked(), HashSet::from([first_id]));
        canvas.step_focus_stop(true);
        assert_eq!(canvas.selection.get_untracked(), HashSet::from([second_id]));

        // Turn off: overlay layer is removed cleanly.
        canvas.set_focus_overlay(false);
        canvas.sync_focus_overlay(&mut tree);
        assert!(
            tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
                .is_none()
        );
    }

    #[test]
    fn focus_overlay_passes_pointer_events_to_hud_buttons_and_canvas_widgets() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind};

        let mut proj = Project::new("Focus Clicks");
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        let btn1 = WidgetNode::new(Widget::Button {
            text: "First".into(),
            variant: crate::description::ButtonVariant::Primary,
            icon: None,
        });
        let btn1_id = btn1.id.0.clone();
        let btn2 = WidgetNode::new(Widget::Button {
            text: "Second".into(),
            variant: crate::description::ButtonVariant::Secondary,
            icon: None,
        });
        let btn2_id = btn2.id.0.clone();
        root.children = vec![btn1, btn2];
        proj.screens[0].root = root;

        let canvas = CanvasState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );
        canvas.set_focus_overlay(true);

        let root_view = View::new()
            .style(Style::new().size(800.0, 600.0).column())
            .child(canvas.build_active());
        let mut tree = ViewTree::new(root_view).expect("canvas tree");
        tree.compute_layout(800.0, 600.0).expect("layout");
        canvas.sync_focus_overlay(&mut tree);
        assert!(
            tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
                .is_some()
        );

        let mut ctx = InteractionContext::new();
        let click_key = |tree: &mut ViewTree, ctx: &mut InteractionContext, key: &str| {
            let vid = tree.find_view_by_key(key).expect(key);
            let b = tree.get_rendered_bounds(vid).expect("bounds");
            let ev = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
            tree.handle_pointer_event(ctx, ev, PointerEventKind::Down);
            tree.handle_pointer_event(ctx, ev, PointerEventKind::Up);
        };

        // 1. Clicking a canvas widget passes through the focus overlay layer.
        click_key(&mut tree, &mut ctx, &canvas_node_key(&btn2_id));
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([btn2_id.clone()]),
            "clicking canvas widget must work while focus overlay is active"
        );

        // 2. Clicking the HUD Next button steps focus order (btn2 -> wraps to btn1).
        click_key(&mut tree, &mut ctx, "focus-hud-next");
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([btn1_id.clone()]),
            "clicking focus-hud-next must step selection"
        );

        // 3. Clicking the HUD Prev button steps focus order back (btn1 -> btn2).
        click_key(&mut tree, &mut ctx, "focus-hud-prev");
        assert_eq!(
            canvas.selection.get_untracked(),
            HashSet::from([btn2_id]),
            "clicking focus-hud-prev must step selection backward"
        );

        // 4. Clicking the HUD Close button dismisses the focus overlay mode.
        click_key(&mut tree, &mut ctx, "focus-hud-close");
        assert!(
            !canvas.focus_overlay.get_untracked(),
            "clicking focus-hud-close must exit focus overlay mode"
        );
    }

    #[test]
    fn lint_overlay_renders_clickable_badge_and_clears_after_fix() {
        use crate::description::ColorValue;
        use lumina::{InteractionContext, PointerEvent, PointerEventKind};
        let mut proj = Project::new("Lint Overlay Test");
        proj.appearance_mode = crate::description::AppearanceMode::Single;
        let bad = WidgetNode::new(Widget::Label {
            text: "Faint".into(),
        })
        .with_name("Faint Label")
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#F2F2F2".into())),
            background: Some(ColorValue("#FFFFFF".into())),
            ..Default::default()
        });
        let bad_id = bad.id.0.clone();
        proj.screens[0].root.children.push(bad);

        let clicked = Rc::new(RefCell::new(None::<String>));
        let clicked_cb = clicked.clone();
        let project = Signal::new(proj);
        let canvas = CanvasState::new(
            project.clone(),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        )
        .with_on_lint_badge_click(move |id| *clicked_cb.borrow_mut() = Some(id));

        let view = View::new()
            .style(Style::new().width(900.0).height(640.0).column())
            .child(canvas.build_active());
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(900.0, 640.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);
        canvas.sync_lint_overlay(&mut tree);

        let overlay = tree
            .overlay(LINT_OVERLAY_KEY)
            .expect("lint overlay layer should exist for contrast error");
        let badge_key = format!("lint-badge-{bad_id}");
        let badge_vid = overlay
            .tree
            .find_view_by_key(&badge_key)
            .expect("badge should exist for flagged node");
        let b = overlay
            .tree
            .get_rendered_bounds(badge_vid)
            .expect("badge bounds");
        assert!(
            b.width >= 16.0 && b.height >= 16.0,
            "badge collapsed: {b:?}"
        );
        let hit_in_overlay = overlay
            .tree
            .node_at(b.x + b.width * 0.5, b.y + b.height * 0.5);
        assert_eq!(
            hit_in_overlay,
            Some(badge_vid),
            "badge not hit in overlay! b={b:?}, cached={:?}, clip={:?}",
            overlay.tree.cached_bounds(),
            overlay
                .tree
                .find_view_by_key("canvas-lint-clip")
                .and_then(|id| overlay.tree.get_rendered_bounds(id))
        );

        let mut ctx = InteractionContext::new();
        let ev = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
        tree.handle_pointer_event(&mut ctx, ev, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, ev, PointerEventKind::Up);
        assert_eq!(clicked.borrow().as_deref(), Some(bad_id.as_str()));
        assert!(canvas.selection.get_untracked().contains(&bad_id));

        // Fix the contrast and re-sync: overlay must clear.
        project.update(|p| {
            if let Some(n) = p.screens[0].root.find_node_mut(&bad_id) {
                n.style.text_color = Some(ColorValue("#111111".into()));
            }
        });
        canvas.sync_lint_overlay(&mut tree);
        assert!(
            tree.overlay(LINT_OVERLAY_KEY).is_none(),
            "lint overlay should clear once all issues are fixed"
        );
    }

    #[test]
    fn lint_overlay_hides_when_lint_badges_visible_is_disabled() {
        use crate::description::ColorValue;
        let mut proj = Project::new("Lint Overlay Pref Test");
        proj.appearance_mode = crate::description::AppearanceMode::Single;
        let bad = WidgetNode::new(Widget::Label {
            text: "Faint".into(),
        })
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#F2F2F2".into())),
            background: Some(ColorValue("#FFFFFF".into())),
            ..Default::default()
        });
        proj.screens[0].root.children.push(bad);

        let project = Signal::new(proj);
        let canvas = CanvasState::new(
            project,
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );

        let view = View::new()
            .style(Style::new().width(900.0).height(640.0).column())
            .child(canvas.build_active());
        let mut tree = ViewTree::new(view).expect("canvas tree");
        tree.compute_layout(900.0, 640.0).expect("layout");
        canvas.sync_selection_overlay(&mut tree);
        canvas.sync_lint_overlay(&mut tree);
        assert!(tree.overlay(LINT_OVERLAY_KEY).is_some());

        canvas.lint_badges_visible.set(false);
        canvas.sync_lint_overlay(&mut tree);
        assert!(
            tree.overlay(LINT_OVERLAY_KEY).is_none(),
            "lint overlay must clear when lint_badges_visible is false"
        );

        canvas.lint_badges_visible.set(true);
        canvas.sync_lint_overlay(&mut tree);
        assert!(
            tree.overlay(LINT_OVERLAY_KEY).is_some(),
            "lint overlay must restore when lint_badges_visible is re-enabled"
        );
    }
}
