//! Canvas keyboard navigation overlay — visualizes the Tab traversal order,
//! composite arrow-key groups, reading-order backtracks, overlay focus traps,
//! and screen shortcuts directly over the live canvas artboards.
//!
//! Because canvas preview widgets are deliberately rendered inert so pointer
//! and Tab focus never leak out of the builder chrome, stop ordering is derived
//! from the description tree using the same visibility, state-variant, and
//! disabled/inert rules as Live Preview and Rust codegen. A parity test guards
//! that classification against `lumina::ViewTree::focus_next`.

use std::collections::BTreeMap;

use lumina::{
    AlignItems, CapStyle, Color, CursorStyle, Dimension, EventResult, FontWeight, JustifyContent,
    Overflow, Rect, ResolvedDirection, Role, Shape, StrokePattern, Style, StyleOverride, View,
};
use lumina_ui::layout::{hstack, label};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::{Space, StyledText, TextTier, Theme};
use lumina_ui::widgets::{self, IconSource};
use lumina_ui::{Radius, WidgetIcons};

use crate::a11y_audit::{ScreenReaderAnnouncement, infer_adjacent_label, synthesize_announcement};
use crate::description::{
    AccessibleRole, EventAction, NodeStyle, Project, ResponsiveSizeClass, Screen,
    ScreenPresentation, Widget, WidgetFocusKind, WidgetNode,
};

/// Key for the canvas keyboard navigation overlay layer.
pub(crate) const FOCUS_OVERLAY_KEY: &str = "canvas-focus-order";

/// Renders above the canvas tree and selection chrome (`SELECTION_OVERLAY_Z = -10`)
/// so numbered focus badges are never sliced by the selection border, while
/// staying below menus, popovers, and modals (`z_index >= 0`).
pub(crate) const FOCUS_OVERLAY_Z: i32 = -8;

const BADGE_HEIGHT: f32 = 20.0;
const BADGE_OFFSET_X: f32 = 8.0;
const BADGE_OFFSET_Y: f32 = 10.0;
const SR_CALLOUT_HEIGHT: f32 = 24.0;
const SR_CALLOUT_MIN_WIDTH: f32 = 140.0;
const SR_CALLOUT_MAX_WIDTH: f32 = 420.0;
const SR_CALLOUT_Z: f32 = 10.0;
const SR_BADGE_CLEARANCE: f32 = 4.0;

// =============================================================================
// Focus Analysis Model
// =============================================================================

/// How keyboard navigation interacts with a focus stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusStopKind {
    /// Standard single Tab stop (`Button`, `TextInput`, `Checkbox`, `Toggle`, etc.).
    Control,
    /// Composite widget navigating internal items horizontally (`Tabs`, `MenuBar`, `Breadcrumb`).
    CompositeHorizontal,
    /// Composite widget navigating internal items vertically (`Table`, `TreeView`, `ListView`, `Menu`, `RadioGroup`).
    CompositeVertical,
}

impl FocusStopKind {
    /// Compact directional glyph appended to the stop badge for composite controls.
    pub const fn badge_suffix(self) -> &'static str {
        match self {
            Self::Control => "",
            Self::CompositeHorizontal => " \u{2194}",
            Self::CompositeVertical => " \u{2195}",
        }
    }

    /// Short description shown in the step-through HUD.
    pub const fn hud_hint(self) -> &'static str {
        match self {
            Self::Control => "Tab stop",
            Self::CompositeHorizontal => "Tab stop · \u{2190}\u{2192} inside",
            Self::CompositeVertical => "Tab stop · \u{2191}\u{2193} inside",
        }
    }
}

/// One stop in the Tab traversal order of a screen at a given size class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusStop {
    /// 1-based sequence number in the Tab ring.
    pub order: usize,
    /// Description node ID.
    pub node_id: String,
    /// Display name for the HUD (user name or widget text/type fallback).
    pub display_name: String,
    /// Short widget type name.
    pub widget_type: &'static str,
    /// Single control vs composite arrow-key group.
    pub kind: FocusStopKind,
    /// Whether this stop lives inside a repeater template (stamps out per item at runtime).
    pub in_repeater: bool,
    /// Resolved layout direction governing visual reading order into this stop
    /// (lowest common ancestor container's direction with the previous stop, or
    /// the parent container's direction for the first stop).
    pub reading_direction: ResolvedDirection,
    /// Synthesized screen reader announcement for this stop (§4.1).
    pub announcement: ScreenReaderAnnouncement,
}

/// An interactive widget skipped from Tab order because it (or an ancestor) is disabled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedFocusNode {
    pub node_id: String,
    pub display_name: String,
}

/// App-level keyboard shortcut relevant to the active screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenShortcutChip {
    pub keys: String,
    pub event: String,
}

/// Computed keyboard navigation model for one screen at one responsive size class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusMap {
    pub stops: Vec<FocusStop>,
    pub skipped_disabled: Vec<SkippedFocusNode>,
    pub is_focus_trapped: bool,
    pub trap_hint: Option<String>,
    pub screen_shortcuts: Vec<ScreenShortcutChip>,
}

enum FocusClassification {
    Stop(FocusStopKind),
    SkippedDisabled,
    NotFocusable,
}

/// Classifies one widget node's runtime keyboard focusability in `lumina` / `lumina-ui`.
fn classify_widget(
    node: &WidgetNode,
    widget: &Widget,
    style: &NodeStyle,
    ancestor_disabled: bool,
) -> FocusClassification {
    let disabled = ancestor_disabled || matches!(style.disabled, Some(true));

    let natural_kind = match widget.natural_focus_kind() {
        Some(WidgetFocusKind::Control) => Some(FocusStopKind::Control),
        Some(WidgetFocusKind::CompositeHorizontal) => Some(FocusStopKind::CompositeHorizontal),
        Some(WidgetFocusKind::CompositeVertical) => Some(FocusStopKind::CompositeVertical),
        None if node.accessibility.focusable
            || node
                .accessibility
                .role
                .is_some_and(AccessibleRole::is_interactive) =>
        {
            Some(FocusStopKind::Control)
        }
        None => None,
    };

    match natural_kind {
        Some(_) if disabled => FocusClassification::SkippedDisabled,
        Some(kind) => FocusClassification::Stop(kind),
        None => FocusClassification::NotFocusable,
    }
}

/// Computes the Tab traversal order, disabled skips, overlay trap status, and
/// relevant shortcuts for `screen` at `size_class` using the project's
/// configured root direction.
pub fn analyze_screen_focus(
    project: &Project,
    screen: &Screen,
    size_class: ResponsiveSizeClass,
    active_states: &BTreeMap<String, String>,
) -> FocusMap {
    analyze_screen_focus_with_direction(
        project,
        screen,
        size_class,
        active_states,
        project.resolved_direction(false),
    )
}

/// Computes the Tab traversal order, disabled skips, overlay trap status, and
/// relevant shortcuts for `screen` at `size_class` with an explicit root layout
/// direction (e.g. when live RTL simulation is active on the canvas).
pub fn analyze_screen_focus_with_direction(
    project: &Project,
    screen: &Screen,
    size_class: ResponsiveSizeClass,
    active_states: &BTreeMap<String, String>,
    base_direction: ResolvedDirection,
) -> FocusMap {
    let mut stops = Vec::new();
    let mut skipped_disabled = Vec::new();
    let mut dir_state = FocusDirState {
        next_visit_id: 0,
        ancestors: Vec::new(),
        last_stop_ancestors: Vec::new(),
    };

    collect_focus_recursive(
        project,
        &screen.root,
        size_class,
        active_states,
        false,
        false,
        None,
        base_direction,
        &mut dir_state,
        &mut stops,
        &mut skipped_disabled,
    );

    let total_stops = stops.len();
    for stop in &mut stops {
        if !stop.announcement.spoken.is_empty() && !stop.announcement.hidden_from_a11y {
            stop.announcement
                .spoken
                .push_str(&format!(" \u{00B7} {} of {total_stops}", stop.order));
        }
    }

    let is_focus_trapped = screen.is_overlay();
    let trap_hint = if is_focus_trapped {
        let kind_label = match &screen.presentation {
            ScreenPresentation::Modal { .. } => "Modal",
            ScreenPresentation::Sheet { .. } => "Sheet",
            ScreenPresentation::Drawer { .. } => "Drawer",
            ScreenPresentation::Fullscreen => "Fullscreen",
            ScreenPresentation::Replace | ScreenPresentation::Window { .. } => "",
        };
        let has_explicit_dismiss =
            subtree_has_dismiss_overlay(project, &screen.root, size_class, active_states);
        let backdrop_dismiss = screen.dismiss_on_backdrop.unwrap_or(!matches!(
            screen.presentation,
            ScreenPresentation::Fullscreen
        ));
        if backdrop_dismiss && has_explicit_dismiss {
            Some(format!("{kind_label} traps focus · Esc / button dismisses"))
        } else if backdrop_dismiss {
            Some(format!(
                "{kind_label} traps focus · Esc / backdrop dismisses"
            ))
        } else if has_explicit_dismiss {
            Some(format!("{kind_label} traps focus · button dismisses"))
        } else {
            Some(format!("{kind_label} traps focus · no dismiss path"))
        }
    } else {
        None
    };

    // Project keyboard shortcuts are registered app-wide in exported code, so
    // any non-empty binding is active while this screen is displayed.
    let screen_shortcuts: Vec<ScreenShortcutChip> = project
        .keyboard_shortcuts
        .iter()
        .filter(|sc| !sc.key.trim().is_empty() && !sc.event.trim().is_empty())
        .map(|sc| ScreenShortcutChip {
            keys: sc.display_string(),
            event: sc.event.clone(),
        })
        .collect();

    FocusMap {
        stops,
        skipped_disabled,
        is_focus_trapped,
        trap_hint,
        screen_shortcuts,
    }
}

struct FocusDirState {
    next_visit_id: u32,
    ancestors: Vec<(u32, ResolvedDirection)>,
    last_stop_ancestors: Vec<(u32, ResolvedDirection)>,
}

impl FocusDirState {
    fn lca_reading_direction(&self, fallback: ResolvedDirection) -> ResolvedDirection {
        if self.last_stop_ancestors.is_empty() {
            return self
                .ancestors
                .len()
                .checked_sub(2)
                .and_then(|i| self.ancestors.get(i))
                .map_or(fallback, |&(_, dir)| dir);
        }
        self.last_stop_ancestors
            .iter()
            .zip(self.ancestors.iter())
            .take_while(|(a, b)| a.0 == b.0)
            .last()
            .map_or(fallback, |(&(_, dir), _)| dir)
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_focus_recursive(
    project: &Project,
    node: &WidgetNode,
    size_class: ResponsiveSizeClass,
    active_states: &BTreeMap<String, String>,
    ancestor_disabled: bool,
    in_repeater: bool,
    adjacent_label: Option<&str>,
    parent_direction: ResolvedDirection,
    dir_state: &mut FocusDirState,
    stops: &mut Vec<FocusStop>,
    skipped_disabled: &mut Vec<SkippedFocusNode>,
) {
    if node.is_hidden_at(size_class) {
        return;
    }

    // Active named state replaces the base subtree at runtime (§1.16).
    let active_node = active_states
        .get(&node.id.0)
        .and_then(|state_name| node.states.get(state_name))
        .unwrap_or(node);
    if active_node.is_hidden_at(size_class) {
        return;
    }

    if matches!(active_node.widget, Widget::ComponentInstance { .. }) {
        if let Some(expanded) = crate::description::expand_component_instance_scoped(
            project,
            active_node,
            &active_node.id.0,
            None,
        ) {
            collect_focus_recursive(
                project,
                &expanded,
                size_class,
                active_states,
                ancestor_disabled,
                in_repeater,
                adjacent_label,
                parent_direction,
                dir_state,
                stops,
                skipped_disabled,
            );
        }
        return;
    }

    let eff_widget = active_node.effective_widget(size_class);
    let eff_style = active_node.effective_style(size_class);
    let node_disabled = ancestor_disabled || matches!(eff_style.disabled, Some(true));
    let node_direction = eff_style
        .direction
        .map_or(parent_direction, |d| d.resolve_with(parent_direction));
    let visit_id = dir_state.next_visit_id;
    dir_state.next_visit_id = dir_state.next_visit_id.wrapping_add(1);
    dir_state.ancestors.push((visit_id, node_direction));

    match classify_widget(active_node, &eff_widget, &eff_style, ancestor_disabled) {
        FocusClassification::Stop(kind) => {
            let order = stops.len() + 1;
            let reading_direction = dir_state.lca_reading_direction(parent_direction);
            dir_state.last_stop_ancestors.clear();
            dir_state
                .last_stop_ancestors
                .extend_from_slice(&dir_state.ancestors);
            let shortcut = project.auto_shortcut_hint_for_node(active_node);
            let announcement = synthesize_announcement(
                active_node,
                &eff_widget,
                &eff_style,
                shortcut.as_deref(),
                None,
                adjacent_label,
            );
            stops.push(FocusStop {
                order,
                node_id: active_node.id.0.clone(),
                display_name: focus_display_label(active_node, &eff_widget),
                widget_type: eff_widget.type_name(),
                kind,
                in_repeater,
                reading_direction,
                announcement,
            });
        }
        FocusClassification::SkippedDisabled => {
            skipped_disabled.push(SkippedFocusNode {
                node_id: active_node.id.0.clone(),
                display_name: focus_display_label(active_node, &eff_widget),
            });
        }
        FocusClassification::NotFocusable => {}
    }

    let child_in_repeater = in_repeater || active_node.repeater.is_some();
    for (ci, child) in active_node.children.iter().enumerate() {
        let adj = infer_adjacent_label(&active_node.children, ci);
        collect_focus_recursive(
            project,
            child,
            size_class,
            active_states,
            node_disabled,
            child_in_repeater,
            adj.as_deref(),
            node_direction,
            dir_state,
            stops,
            skipped_disabled,
        );
    }

    dir_state.ancestors.pop();
}

fn subtree_has_dismiss_overlay(
    project: &Project,
    node: &WidgetNode,
    size_class: ResponsiveSizeClass,
    active_states: &BTreeMap<String, String>,
) -> bool {
    if node.is_hidden_at(size_class) {
        return false;
    }
    let active = active_states
        .get(&node.id.0)
        .and_then(|s| node.states.get(s))
        .unwrap_or(node);
    if matches!(active.widget, Widget::ComponentInstance { .. }) {
        return crate::description::expand_component_instance_scoped(
            project,
            active,
            &active.id.0,
            None,
        )
        .is_some_and(|exp| subtree_has_dismiss_overlay(project, &exp, size_class, active_states));
    }
    if active
        .events
        .values()
        .any(|ev| matches!(ev, EventAction::DismissOverlay))
    {
        return true;
    }
    active
        .children
        .iter()
        .any(|c| subtree_has_dismiss_overlay(project, c, size_class, active_states))
}

fn focus_display_label(node: &WidgetNode, widget: &Widget) -> String {
    if let Some(ref custom_name) = node.name
        && !custom_name.trim().is_empty()
    {
        return custom_name.trim().to_string();
    }
    let detail = match widget {
        Widget::Button { text, .. } if !text.trim().is_empty() => Some(text.trim()),
        Widget::IconButton { label, .. } if !label.trim().is_empty() => Some(label.trim()),
        Widget::Checkbox { label, .. } if !label.trim().is_empty() => Some(label.trim()),
        Widget::Toggle { label, .. } if !label.trim().is_empty() => Some(label.trim()),
        Widget::TextInput { placeholder, .. } if !placeholder.trim().is_empty() => {
            Some(placeholder.trim())
        }
        Widget::TextArea { placeholder, .. } if !placeholder.trim().is_empty() => {
            Some(placeholder.trim())
        }
        Widget::Select { placeholder, .. } | Widget::Combobox { placeholder, .. }
            if !placeholder.trim().is_empty() =>
        {
            Some(placeholder.trim())
        }
        Widget::Chip { text, .. } if !text.trim().is_empty() => Some(text.trim()),
        _ => None,
    };
    match detail {
        Some(text) => format!("{}: {}", widget.type_name(), text),
        None => widget.type_name().to_string(),
    }
}

// =============================================================================
// Reading-Order Backtrack Detection
// =============================================================================

/// Returns `true` when advancing focus from `from` to `to` jumps noticeably
/// against top-to-bottom reading order in the active inline `direction`
/// (left-to-right for `Ltr`, right-to-left for `Rtl`).
///
/// Row tolerance scales with widget height so vertically centered controls on
/// the same toolbar or form row (e.g. a tall button beside a compact checkbox)
/// do not trigger false backtrack warnings.
pub fn is_reading_order_backtrack(from: Rect, to: Rect, direction: ResolvedDirection) -> bool {
    let fx = from.x + from.width * 0.5;
    let fy = from.y + from.height * 0.5;
    let tx = to.x + to.width * 0.5;
    let ty = to.y + to.height * 0.5;

    let row_tol = (from.height.max(to.height) * 0.5).max(16.0);
    // Noticeable jump upward to an earlier visual row.
    if ty + row_tol < fy {
        return true;
    }
    // On roughly the same visual row, jumping noticeably against inline reading direction.
    if (ty - fy).abs() <= row_tol {
        return match direction {
            ResolvedDirection::Ltr => tx + 24.0 < fx,
            ResolvedDirection::Rtl => tx > fx + 24.0,
        };
    }
    false
}

// =============================================================================
// Overlay Snapshot & Rendering
// =============================================================================

/// Resolved viewport-space geometry for one focus stop.
#[derive(Clone, PartialEq)]
pub struct FocusStopGeometry {
    pub order: usize,
    pub node_id: String,
    pub kind: FocusStopKind,
    pub in_repeater: bool,
    pub reading_direction: ResolvedDirection,
    pub rect: Rect,
    pub selected: bool,
    /// Synthesized spoken screen reader announcement shown in the selected callout (§4.1).
    pub announcement: String,
    /// True when the stop is missing an accessible label or semantic role.
    pub needs_attention: bool,
}

/// Resolved viewport-space geometry for a disabled node when selected.
#[derive(Clone, PartialEq)]
pub struct SkippedStopGeometry {
    pub node_id: String,
    pub rect: Rect,
}

/// Resolved focus geometry for one visible artboard on the canvas.
#[derive(Clone, PartialEq)]
pub struct ArtboardFocusGeometry {
    pub artboard_idx: usize,
    pub is_active: bool,
    pub stops: Vec<FocusStopGeometry>,
    pub selected_skipped: Vec<SkippedStopGeometry>,
    pub trap_banner: Option<(Rect, String)>,
}

impl ArtboardFocusGeometry {
    /// Counts reading-order backtracks among the resolved stops on this artboard.
    pub fn backtrack_count(&self) -> usize {
        self.stops
            .windows(2)
            .filter(|pair| {
                is_reading_order_backtrack(pair[0].rect, pair[1].rect, pair[1].reading_direction)
            })
            .count()
    }
}

/// Cached geometry of the last emitted canvas focus overlay so idle frames skip
/// rebuilding the overlay tree.
#[derive(Clone, PartialEq)]
pub struct FocusOverlaySnapshot {
    pub window_size: (f32, f32),
    pub viewport: Rect,
    pub palette: FocusOverlayPalette,
    pub artboards: Vec<ArtboardFocusGeometry>,
}

/// Palette subset used to style the focus overlay from the active builder theme.
#[derive(Clone, Copy, PartialEq)]
pub struct FocusOverlayPalette {
    pub accent: Color,
    pub accent_text: Color,
    pub surface: Color,
    pub text: Color,
    pub warning: Color,
    pub border: Color,
    pub muted: Color,
}

impl FocusOverlayPalette {
    pub fn from_theme(theme: &dyn Theme) -> Self {
        let tc = theme.colors();
        // Relative luminance chooses crisp dark ink on warm/light accents (e.g. Studio amber)
        // and white ink on deep accents so active badge digits always hit high contrast.
        let lum = 0.2126 * tc.primary.linear_r()
            + 0.7152 * tc.primary.linear_g()
            + 0.0722 * tc.primary.linear_b();
        let accent_text = if lum > 0.42 {
            Color::srgb(0.08, 0.08, 0.09)
        } else {
            Color::WHITE
        };
        Self {
            accent: tc.primary,
            accent_text,
            surface: tc.surface_elevated,
            text: tc.text,
            warning: tc.warning,
            border: tc.border,
            muted: tc.text_secondary,
        }
    }
}

/// Builds the viewport-clipped overlay `View` containing stop frames,
/// sequential path connectors, backtrack warnings, numbered badges, and any
/// overlay focus-trap badge.
pub fn build_focus_overlay(snapshot: &FocusOverlaySnapshot, theme: &dyn Theme) -> View {
    let pal = snapshot.palette;
    let viewport = snapshot.viewport;
    let caption_size = theme.text_style(TextTier::Caption).size;
    let mut children: Vec<View> = Vec::new();
    let mut deferred_callout: Option<(usize, &FocusStopGeometry)> = None;
    let all_stops: Vec<&FocusStopGeometry> = snapshot
        .artboards
        .iter()
        .flat_map(|ab| ab.stops.iter())
        .collect();

    for ab in &snapshot.artboards {
        let alpha_scale = if ab.is_active { 1.0 } else { 0.55 };

        // 1. Subtle outlines around each focusable widget (below lines & badges).
        for stop in &ab.stops {
            let rx = stop.rect.x - viewport.x;
            let ry = stop.rect.y - viewport.y;
            let (border_w, border_col, fill_col) = if stop.selected {
                (
                    2.0,
                    pal.accent.with_alpha(0.95 * alpha_scale),
                    pal.accent.with_alpha(0.10 * alpha_scale),
                )
            } else {
                (
                    1.0,
                    pal.accent.with_alpha(0.42 * alpha_scale),
                    Color::TRANSPARENT,
                )
            };
            children.push(
                View::new()
                    .key(format!(
                        "focus-stop-frame-{}-{}",
                        ab.artboard_idx, stop.order
                    ))
                    .style(
                        Style::new()
                            .absolute()
                            .left(rx - 1.0)
                            .top(ry - 1.0)
                            .width(stop.rect.width + 2.0)
                            .height(stop.rect.height + 2.0)
                            .border(border_w, border_col)
                            .background(fill_col)
                            .corner_radius(Radius::Px(4.0))
                            .pointer_events_none(),
                    ),
            );
        }

        // Disabled nodes are only outlined when explicitly selected so the canvas stays calm.
        for skipped in &ab.selected_skipped {
            let rx = skipped.rect.x - viewport.x;
            let ry = skipped.rect.y - viewport.y;
            children.push(
                View::new()
                    .key(format!("focus-skipped-{}", skipped.node_id))
                    .style(
                        Style::new()
                            .absolute()
                            .left(rx - 1.0)
                            .top(ry - 1.0)
                            .width(skipped.rect.width + 2.0)
                            .height(skipped.rect.height + 2.0)
                            .border(1.5, pal.muted.with_alpha(0.8))
                            .stroke_pattern(StrokePattern::dashed(4.0, 3.0))
                            .corner_radius(Radius::Px(4.0))
                            .pointer_events_none(),
                    ),
            );
            children.push(build_skipped_badge(&skipped.node_id, rx, ry, pal, theme));
        }

        // 2. Connecting path segments between consecutive stops.
        let badge_centers: Vec<(f32, f32)> = ab
            .stops
            .iter()
            .map(|stop| badge_anchor_center(stop, viewport, caption_size))
            .collect();

        for idx in 0..ab.stops.len().saturating_sub(1) {
            let from = &ab.stops[idx];
            let to = &ab.stops[idx + 1];
            let p0 = badge_centers[idx];
            let p1 = badge_centers[idx + 1];
            let is_adjacent = from.selected || to.selected;
            let backtrack = is_reading_order_backtrack(from.rect, to.rect, to.reading_direction);

            let (color, thickness, dashed, draw_arrow) = if backtrack {
                let a = if is_adjacent { 0.95 } else { 0.68 } * alpha_scale;
                (
                    pal.warning.with_alpha(a),
                    if is_adjacent { 2.25 } else { 1.6 },
                    true,
                    true,
                )
            } else if is_adjacent {
                (pal.accent.with_alpha(0.92 * alpha_scale), 2.25, false, true)
            } else {
                (
                    pal.accent.with_alpha(0.28 * alpha_scale),
                    1.25,
                    false,
                    false,
                )
            };

            children.push(line_segment_view(p0, p1, thickness, color, dashed));
            if draw_arrow {
                let arrow_tip = shorten_segment_end(p0, p1, 11.0);
                children.push(arrowhead_view(p0, arrow_tip, color));
            }
        }

        // 3. Numbered pill badges on top of lines so digits are always legible.
        for stop in &ab.stops {
            children.push(build_stop_badge(
                ab.artboard_idx,
                stop,
                viewport,
                alpha_scale,
                pal,
                theme,
            ));
            // Defer the selected stop's Screen Reader callout until after all
            // badges and trap banners so it never paints beneath another badge.
            if ab.is_active && stop.selected && !stop.announcement.is_empty() {
                deferred_callout = Some((ab.artboard_idx, stop));
            }
        }

        // 4. Focus-trap banner for overlay screens.
        if let Some((artboard_rect, ref text)) = ab.trap_banner {
            let bx = (artboard_rect.x - viewport.x + 8.0).max(4.0);
            let by = (artboard_rect.y - viewport.y + 8.0).max(4.0);
            let is_missing_dismiss = text.contains("no dismiss path");
            let (bg, border_col, text_col) = if is_missing_dismiss {
                (
                    pal.warning.with_alpha(0.18),
                    pal.warning.with_alpha(0.85),
                    pal.warning,
                )
            } else {
                (
                    pal.surface.with_alpha(0.94),
                    pal.accent.with_alpha(0.75),
                    pal.text,
                )
            };
            children.push(
                View::new()
                    .key(format!("focus-trap-banner-{}", ab.artboard_idx))
                    .style(
                        Style::new()
                            .absolute()
                            .left(bx)
                            .top(by)
                            .height(22.0)
                            .padding_vh(Space::Px(0.0), Space::Px(8.0))
                            .row()
                            .align(AlignItems::Center)
                            .gap(Space::Xs)
                            .background(bg)
                            .border(1.0, border_col)
                            .corner_radius(Radius::Px(6.0))
                            .pointer_events_none(),
                    )
                    .child(
                        label(text)
                            .typography(theme.text_style(TextTier::Caption))
                            .color(text_col)
                            .weight(FontWeight::SemiBold)
                            .build()
                            .with_style(|s| s.pointer_events_none()),
                    ),
            );
        }
    }

    // 5. Selected stop's live Screen Reader Announcement callout (§4.1), placed
    //    to avoid numbered badges and rendered on top of all focus-order chrome.
    if let Some((artboard_idx, stop)) = deferred_callout {
        children.push(build_announcement_callout(
            artboard_idx,
            stop,
            &all_stops,
            viewport,
            pal,
            theme,
        ));
    }

    let clip = View::new()
        .key("canvas-focus-clip")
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
        .key("canvas-focus-root")
        .style(
            Style::new()
                .width_percent(100.0)
                .height_percent(100.0)
                .pointer_events_none(),
        )
        .child(clip)
}

fn badge_text_for(stop: &FocusStopGeometry) -> String {
    let mut text = stop.order.to_string();
    let suffix = stop.kind.badge_suffix();
    if !suffix.is_empty() {
        text.push_str(suffix);
    }
    if stop.in_repeater {
        text.push_str(" \u{21BB}");
    }
    text
}

fn badge_width_for(text: &str, caption_size: f32) -> f32 {
    let chars = text.chars().count() as f32;
    let char_w = (caption_size * 0.65).max(7.2);
    (chars * char_w + 12.0).max(BADGE_HEIGHT)
}

fn badge_origin(stop: &FocusStopGeometry, viewport: Rect) -> (f32, f32) {
    let left = (stop.rect.x - viewport.x - BADGE_OFFSET_X).max(2.0);
    let top = (stop.rect.y - viewport.y - BADGE_OFFSET_Y).max(2.0);
    (left, top)
}

fn badge_rect(stop: &FocusStopGeometry, viewport: Rect, caption_size: f32) -> Rect {
    let text = badge_text_for(stop);
    let w = badge_width_for(&text, caption_size);
    let (left, top) = badge_origin(stop, viewport);
    Rect {
        x: left,
        y: top,
        width: w,
        height: BADGE_HEIGHT,
    }
}

fn badge_anchor_center(stop: &FocusStopGeometry, viewport: Rect, caption_size: f32) -> (f32, f32) {
    let r = badge_rect(stop, viewport, caption_size);
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn estimated_callout_width(announcement: &str, caption_size: f32, viewport_width: f32) -> f32 {
    let avail = (viewport_width - 12.0).max(80.0);
    let char_w = (caption_size * 0.60).max(6.5);
    // "SR" pill (~28 px) + padding/gap (~28 px) + surrounding quotes + message text.
    let raw = 56.0 + (announcement.chars().count() as f32 + 2.0) * char_w;
    let lo = SR_CALLOUT_MIN_WIDTH.min(avail);
    let hi = SR_CALLOUT_MAX_WIDTH.min(avail).max(lo);
    raw.clamp(lo, hi)
}

fn rect_overlap_area(a: Rect, b: Rect) -> f32 {
    let ox = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let oy = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    ox.max(0.0) * oy.max(0.0)
}

fn expand_rect(r: Rect, pad: f32) -> Rect {
    Rect {
        x: r.x - pad,
        y: r.y - pad,
        width: r.width + pad * 2.0,
        height: r.height + pad * 2.0,
    }
}

/// Computes `(left, top, max_width)` in viewport-local coordinates for the
/// selected stop's SR announcement callout, choosing the candidate around
/// `stop` with minimal (ideally zero) overlap against numbered focus badges
/// and the selected widget itself.
fn place_announcement_callout(
    stop: &FocusStopGeometry,
    all_stops: &[&FocusStopGeometry],
    viewport: Rect,
    caption_size: f32,
) -> (f32, f32, f32) {
    let sx = stop.rect.x - viewport.x;
    let sy = stop.rect.y - viewport.y;
    let sw = stop.rect.width;
    let sh = stop.rect.height;

    let est_w = estimated_callout_width(&stop.announcement, caption_size, viewport.width);
    let max_x = (viewport.width - est_w - 6.0).max(6.0);
    let max_y = (viewport.height - SR_CALLOUT_HEIGHT - 64.0).max(6.0);

    let badge_rects: Vec<Rect> = all_stops
        .iter()
        .map(|s| expand_rect(badge_rect(s, viewport, caption_size), SR_BADGE_CLEARANCE))
        .collect();
    let self_rect = Rect {
        x: sx,
        y: sy,
        width: sw,
        height: sh,
    };
    let other_rects: Vec<Rect> = all_stops
        .iter()
        .filter(|s| s.node_id != stop.node_id)
        .map(|s| Rect {
            x: s.rect.x - viewport.x,
            y: s.rect.y - viewport.y,
            width: s.rect.width,
            height: s.rect.height,
        })
        .collect();

    let below_y = sy + sh + 8.0;
    let above_y = sy - SR_CALLOUT_HEIGHT - 14.0;
    let center_y = sy + (sh - SR_CALLOUT_HEIGHT) * 0.5;
    let left_of_x = sx - est_w - 14.0;
    let right_of_x = sx + sw + 10.0;
    let right_aligned_x = sx + sw - est_w;
    let center_x = sx + (sw - est_w) * 0.5;

    let raw_candidates = [
        (sx, below_y),
        (sx, above_y),
        (right_aligned_x, below_y),
        (right_aligned_x, above_y),
        (left_of_x, center_y),
        (right_of_x, center_y),
        (center_x, below_y),
        (center_x, above_y),
        (left_of_x, sy - SR_CALLOUT_HEIGHT - 6.0),
        (left_of_x, below_y),
    ];

    let stop_cx = sx + sw * 0.5;
    let stop_cy = sy + sh * 0.5;

    let mut best = (sx.clamp(6.0, max_x), below_y.clamp(6.0, max_y));
    let mut best_score = f32::INFINITY;

    for (idx, (rx, ry)) in raw_candidates.into_iter().enumerate() {
        let cx = rx.clamp(6.0, max_x);
        let cy = ry.clamp(6.0, max_y);
        let cand = Rect {
            x: cx,
            y: cy,
            width: est_w,
            height: SR_CALLOUT_HEIGHT,
        };

        let badge_overlap: f32 = badge_rects
            .iter()
            .map(|&br| rect_overlap_area(cand, br))
            .sum();
        let self_overlap = rect_overlap_area(cand, self_rect);
        let other_overlap: f32 = other_rects
            .iter()
            .map(|&or| rect_overlap_area(cand, or))
            .sum();
        let dist = ((cx + est_w * 0.5 - stop_cx).abs()
            + (cy + SR_CALLOUT_HEIGHT * 0.5 - stop_cy).abs())
            * 0.001;
        let clamp_drift = ((cx - rx).abs() + (cy - ry).abs()) * 0.05;
        let score = badge_overlap * 1000.0
            + self_overlap * 50.0
            + other_overlap
            + clamp_drift
            + dist
            + idx as f32 * 0.01;

        if score < best_score {
            best_score = score;
            best = (cx, cy);
        }
    }

    let max_width =
        (viewport.width - best.0 - 8.0).clamp(SR_CALLOUT_MIN_WIDTH, SR_CALLOUT_MAX_WIDTH);
    (best.0, best.1, max_width)
}

fn build_stop_badge(
    artboard_idx: usize,
    stop: &FocusStopGeometry,
    viewport: Rect,
    alpha_scale: f32,
    pal: FocusOverlayPalette,
    theme: &dyn Theme,
) -> View {
    let text = badge_text_for(stop);
    let caption = theme.text_style(TextTier::Caption);
    let w = badge_width_for(&text, caption.size);
    let (left, top) = badge_origin(stop, viewport);

    let (bg, border, fg) = if stop.selected {
        (
            pal.accent.with_alpha(alpha_scale),
            pal.surface.with_alpha(0.95 * alpha_scale),
            pal.accent_text,
        )
    } else {
        (
            pal.surface.with_alpha(0.95 * alpha_scale),
            pal.accent.with_alpha(0.85 * alpha_scale),
            pal.text.with_alpha(alpha_scale),
        )
    };

    View::new()
        .key(format!("focus-badge-{artboard_idx}-{}", stop.order))
        .style(
            Style::new()
                .absolute()
                .left(left)
                .top(top)
                .width(w)
                .height(BADGE_HEIGHT)
                .background(bg)
                .border(1.5, border)
                .corner_radius(Radius::Px(BADGE_HEIGHT * 0.5))
                .row()
                .align(AlignItems::Center)
                .justify(JustifyContent::Center)
                .pointer_events_none(),
        )
        .child(
            label(text)
                .typography(theme.text_style(TextTier::Caption))
                .color(fg)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| s.pointer_events_none()),
        )
}

fn build_announcement_callout(
    artboard_idx: usize,
    stop: &FocusStopGeometry,
    all_stops: &[&FocusStopGeometry],
    viewport: Rect,
    pal: FocusOverlayPalette,
    theme: &dyn Theme,
) -> View {
    let caption = theme.text_style(TextTier::Caption);
    let (rx, top, max_w) = place_announcement_callout(stop, all_stops, viewport, caption.size);
    let border_col = if stop.needs_attention {
        pal.warning.with_alpha(0.85)
    } else {
        pal.accent.with_alpha(0.75)
    };
    let badge_bg = if stop.needs_attention {
        pal.warning
    } else {
        pal.accent
    };
    let mut style = Style::new()
        .absolute()
        .left(rx)
        .top(top)
        .height(SR_CALLOUT_HEIGHT)
        .z_index(SR_CALLOUT_Z)
        .padding_vh(Space::Px(0.0), Space::Px(8.0))
        .row()
        .align(AlignItems::Center)
        .gap(Space::Xs)
        .background(pal.surface.with_alpha(0.96))
        .border(1.0, border_col)
        .corner_radius(Radius::Px(6.0))
        .pointer_events_none();
    style.max_width = Dimension::Px(max_w);

    View::new()
        .key(format!("focus-sr-callout-{artboard_idx}-{}", stop.order))
        .style(style)
        .children(vec![
            View::new()
                .style(
                    Style::new()
                        .height(16.0)
                        .padding_vh(Space::Px(0.0), Space::Px(5.0))
                        .background(badge_bg)
                        .corner_radius(Radius::Px(3.0))
                        .center()
                        .flex_shrink(0.0)
                        .pointer_events_none(),
                )
                .child(
                    label("SR")
                        .typography(caption)
                        .color(pal.accent_text)
                        .weight(FontWeight::Bold)
                        .build()
                        .with_style(|s| s.pointer_events_none()),
                ),
            label(format!("\"{}\"", stop.announcement))
                .typography(caption)
                .color(pal.text)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0).pointer_events_none()),
        ])
}

fn build_skipped_badge(
    node_id: &str,
    rx: f32,
    ry: f32,
    pal: FocusOverlayPalette,
    theme: &dyn Theme,
) -> View {
    let left = (rx - BADGE_OFFSET_X).max(2.0);
    let top = (ry - BADGE_OFFSET_Y).max(2.0);
    View::new()
        .key(format!("focus-badge-skipped-{node_id}"))
        .style(
            Style::new()
                .absolute()
                .left(left)
                .top(top)
                .height(BADGE_HEIGHT)
                .padding_vh(Space::Px(0.0), Space::Px(6.0))
                .background(pal.surface.with_alpha(0.94))
                .border(1.0, pal.muted.with_alpha(0.8))
                .corner_radius(Radius::Px(BADGE_HEIGHT * 0.5))
                .row()
                .align(AlignItems::Center)
                .justify(JustifyContent::Center)
                .pointer_events_none(),
        )
        .child(
            label("Disabled · skipped")
                .typography(theme.text_style(TextTier::Caption))
                .color(pal.muted)
                .weight(FontWeight::Medium)
                .build()
                .with_style(|s| s.pointer_events_none()),
        )
}

fn shorten_segment_end(p0: (f32, f32), p1: (f32, f32), trim: f32) -> (f32, f32) {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len = dx.hypot(dy);
    if len <= trim + 4.0 {
        return ((p0.0 + p1.0) * 0.5, (p0.1 + p1.1) * 0.5);
    }
    let t = (len - trim) / len;
    (p0.0 + dx * t, p0.1 + dy * t)
}

/// Renders one GPU-SDF line segment between two viewport-local points.
fn line_segment_view(
    p0: (f32, f32),
    p1: (f32, f32),
    thickness: f32,
    color: Color,
    dashed: bool,
) -> View {
    const PAD: f32 = 8.0;
    let min_x = p0.0.min(p1.0) - PAD;
    let min_y = p0.1.min(p1.1) - PAD;
    let max_x = p0.0.max(p1.0) + PAD;
    let max_y = p0.1.max(p1.1) + PAD;
    let w = (max_x - min_x).max(PAD * 2.0);
    let h = (max_y - min_y).max(PAD * 2.0);
    let start = ((p0.0 - min_x) / w, (p0.1 - min_y) / h);
    let end = ((p1.0 - min_x) / w, (p1.1 - min_y) / h);

    let mut style = Style::new()
        .absolute()
        .left(min_x)
        .top(min_y)
        .width(w)
        .height(h)
        .shape(Shape::Line {
            start,
            end,
            cap: CapStyle::Round,
            thickness,
        })
        .background(color)
        .pointer_events_none();
    if dashed {
        style = style.stroke_pattern(StrokePattern::dashed(5.0, 4.0));
    }
    View::new().style(style)
}

/// Renders a filled triangle arrowhead pointing along `p0 -> p1` at `p1`.
fn arrowhead_view(p0: (f32, f32), p1: (f32, f32), color: Color) -> View {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len = dx.hypot(dy);
    if len < 1.0 {
        return View::new().style(Style::new().pointer_events_none());
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;

    const ARROW_LEN: f32 = 8.0;
    const ARROW_HALF_W: f32 = 4.0;
    const BOX: f32 = 20.0;
    let half = BOX * 0.5;
    let tip = (p1.0, p1.1);
    let left_base = (
        p1.0 - ux * ARROW_LEN + px * ARROW_HALF_W,
        p1.1 - uy * ARROW_LEN + py * ARROW_HALF_W,
    );
    let right_base = (
        p1.0 - ux * ARROW_LEN - px * ARROW_HALF_W,
        p1.1 - uy * ARROW_LEN - py * ARROW_HALF_W,
    );

    let ox = tip.0 - half;
    let oy = tip.1 - half;
    let norm = |(x, y): (f32, f32)| ((x - ox) / BOX, (y - oy) / BOX);
    let verts = [norm(tip), norm(left_base), norm(right_base)];
    let Ok(shape) = Shape::polygon(&verts) else {
        return View::new().style(Style::new().pointer_events_none());
    };

    View::new().style(
        Style::new()
            .absolute()
            .left(ox)
            .top(oy)
            .width(BOX)
            .height(BOX)
            .shape(shape)
            .background(color)
            .pointer_events_none(),
    )
}

// =============================================================================
// Floating Step-Through HUD
// =============================================================================

/// Inputs for the floating bottom-center Focus Order HUD bar on the canvas.
pub struct FocusHudProps<'a> {
    pub map: &'a FocusMap,
    pub selected_node_id: Option<&'a str>,
    pub selected_announcement: Option<ScreenReaderAnnouncement>,
    pub backtrack_count: usize,
    pub on_prev: Box<dyn Fn() + 'static>,
    pub on_next: Box<dyn Fn() + 'static>,
    pub on_jump_backtrack: Option<Box<dyn Fn() + 'static>>,
    pub on_open_audit_report: Option<Box<dyn Fn() + 'static>>,
    pub on_close: Box<dyn Fn() + 'static>,
}

/// Builds the floating step-through HUD anchored at the bottom-center of the
/// canvas viewport while the keyboard navigation overlay is active.
pub fn build_focus_hud(props: FocusHudProps<'_>, theme: &dyn Theme) -> View {
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let total = props.map.stops.len();

    let active_stop = props
        .selected_node_id
        .and_then(|id| props.map.stops.iter().find(|s| s.node_id == id));
    let selected_skipped = props
        .selected_node_id
        .and_then(|id| props.map.skipped_disabled.iter().find(|s| s.node_id == id));

    let status_text = if let Some(stop) = active_stop {
        let mut s = format!(
            "#{}/{total} · {} · {}",
            stop.order,
            stop.display_name,
            stop.kind.hud_hint()
        );
        if stop.in_repeater {
            s.push_str(" · repeats");
        }
        s
    } else if let Some(skipped) = selected_skipped {
        format!(
            "{} · Disabled (skipped from Tab order)",
            skipped.display_name
        )
    } else if total == 0 {
        if props.map.skipped_disabled.is_empty() {
            "No focusable widgets on this screen".to_string()
        } else {
            format!(
                "0 Tab stops ({} disabled)",
                props.map.skipped_disabled.len()
            )
        }
    } else {
        let mut s = format!("{total} Tab {}", if total == 1 { "stop" } else { "stops" });
        if !props.map.skipped_disabled.is_empty() {
            s.push_str(&format!(", {} disabled", props.map.skipped_disabled.len()));
        }
        s.push_str(" · [ / ] to step");
        s
    };

    let mut pill_children: Vec<View> = Vec::new();

    pill_children.push(
        hstack(vec![
            widgets::icon(crate::icons::FOCUS_ORDER_ICON)
                .size(13.0)
                .color(crate::theme::accent_ink(tc.primary, tc.surface))
                .build(),
            label("Focus Order")
                .typography(caption)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
        ])
        .gap(Space::Xs)
        .build()
        .no_shrink(),
    );

    pill_children.push(hud_divider(tc.border));

    pill_children.push(
        label(status_text)
            .typography(caption)
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
    );

    if props.backtrack_count > 0 {
        let warn_text = format!(
            "{} order {}",
            props.backtrack_count,
            if props.backtrack_count == 1 {
                "jump"
            } else {
                "jumps"
            }
        );
        let focus = theme.focus_ring();
        let mut badge_style = Style::new()
            .height(20.0)
            .padding_vh(Space::Px(0.0), Space::Px(6.0))
            .background(tc.warning.with_alpha(0.16))
            .border(1.0, tc.warning.with_alpha(0.55))
            .corner_radius(Radius::Px(4.0))
            .row()
            .align(AlignItems::Center)
            .flex_shrink(0.0);
        if props.on_jump_backtrack.is_some() {
            badge_style = badge_style.cursor(CursorStyle::Pointer);
        }
        let mut badge = View::new()
            .key("focus-hud-backtrack-badge")
            .style(badge_style)
            .child(
                label(warn_text)
                    .typography(caption)
                    .color(tc.warning)
                    .weight(FontWeight::SemiBold)
                    .build(),
            );
        if let Some(on_jump) = props.on_jump_backtrack {
            badge = badge
                .role(Role::Button)
                .label("Jump to next reading-order backtrack")
                .hover_style(StyleOverride::new().background(tc.warning.with_alpha(0.28)))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .on_click(on_jump);
        }
        pill_children.push(
            Tooltip::new("Jump to next reading-order backtrack")
                .key("focus-hud-backtrack-tip")
                .trigger(badge)
                .placement(OverlayAlignment::Top)
                .build(),
        );
    }

    if !props.map.screen_shortcuts.is_empty() {
        let count = props.map.screen_shortcuts.len();
        let sc_text = if count == 1 {
            format!(
                "{} {}",
                props.map.screen_shortcuts[0].keys, props.map.screen_shortcuts[0].event
            )
        } else {
            format!("{count} shortcuts")
        };
        let sc_tooltip = props
            .map
            .screen_shortcuts
            .iter()
            .map(|sc| format!("{} {}", sc.keys, sc.event))
            .collect::<Vec<_>>()
            .join(" \u{00B7} ");
        let sc_badge = View::new()
            .key("focus-hud-shortcuts-badge")
            .style(
                Style::new()
                    .height(20.0)
                    .padding_vh(Space::Px(0.0), Space::Px(6.0))
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Px(4.0))
                    .row()
                    .align(AlignItems::Center)
                    .flex_shrink(0.0),
            )
            .child(
                label(sc_text)
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
            );
        pill_children.push(
            Tooltip::new(sc_tooltip)
                .key("focus-hud-shortcuts-tip")
                .trigger(sc_badge)
                .placement(OverlayAlignment::Top)
                .build(),
        );
    }

    let icons = WidgetIcons::builtin();
    if total > 0 {
        pill_children.push(hud_divider(tc.border));
        pill_children.push(hud_step_button(
            "focus-hud-prev",
            icons.chevron_left,
            "Previous focus stop ([)",
            props.on_prev,
            theme,
        ));
        pill_children.push(hud_step_button(
            "focus-hud-next",
            icons.chevron_right,
            "Next focus stop (])",
            props.on_next,
            theme,
        ));
    }

    if let Some(on_report) = props.on_open_audit_report {
        pill_children.push(hud_divider(tc.border));
        let focus = theme.focus_ring();
        let report_btn = View::new()
            .role(Role::Button)
            .label("Open Accessibility Audit Report")
            .style(
                Style::new()
                    .height(20.0)
                    .padding_vh(Space::Px(0.0), Space::Px(7.0))
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Px(4.0))
                    .row()
                    .align(AlignItems::Center)
                    .cursor(CursorStyle::Pointer)
                    .flex_shrink(0.0),
            )
            .hover_style(StyleOverride::new().background(tc.hover_on(tc.surface)))
            .focused_style(
                StyleOverride::new()
                    .outline(focus.width, tc.focus_ring)
                    .outline_offset(focus.offset),
            )
            .child(
                label("Audit Report")
                    .typography(caption)
                    .color(tc.text)
                    .weight(FontWeight::Medium)
                    .build()
                    .with_style(|s| s.pointer_events_none()),
            )
            .on_click(on_report);
        #[cfg(not(target_arch = "wasm32"))]
        let audit_report_tip = "Open full Accessibility Audit Report (HTML / PDF / JSON)";
        #[cfg(target_arch = "wasm32")]
        let audit_report_tip = "Open full Accessibility Audit Report (HTML / JSON)";
        pill_children.push(
            Tooltip::new(audit_report_tip)
                .key("focus-hud-audit-report")
                .placement(OverlayAlignment::Bottom)
                .trigger(report_btn)
                .build()
                .no_shrink(),
        );
    }

    pill_children.push(hud_divider(tc.border));
    pill_children.push(hud_step_button(
        "focus-hud-close",
        icons.close,
        "Close Focus Order Overlay (Esc)",
        props.on_close,
        theme,
    ));

    let top_row = View::new()
        .key("canvas-focus-hud-row")
        .style(
            Style::new()
                .row()
                .align(AlignItems::Center)
                .gap(Space::Sm)
                .width_percent(100.0),
        )
        .children(pill_children);

    let active_sr = props
        .selected_announcement
        .or_else(|| active_stop.map(|s| s.announcement.clone()));

    let mut container_children = vec![top_row];
    if let Some(sr) = active_sr {
        let warn = sr.missing_label || sr.missing_role;
        let (badge_bg, badge_fg) = if warn {
            crate::theme::accent_pill(tc.warning, tc.surface, 0.20)
        } else {
            crate::theme::accent_pill(tc.primary, tc.surface, 0.16)
        };
        let sr_tip = match (sr.missing_label, sr.missing_role) {
            (true, true) => {
                "Screen reader warning: widget is missing both an accessible label and semantic role"
            }
            (true, false) => "Screen reader warning: widget has no accessible label",
            (false, true) => "Screen reader warning: widget has no semantic accessibility role",
            (false, false) => "Synthesized screen reader announcement for the focused widget",
        };
        let badge_content = if warn {
            hstack(vec![
                widgets::icon(icons.warning)
                    .size(10.0)
                    .color(badge_fg)
                    .build(),
                label("Screen Reader")
                    .typography(caption)
                    .color(badge_fg)
                    .weight(FontWeight::SemiBold)
                    .build(),
            ])
            .gap(Space::Px(3.0))
            .build()
        } else {
            label("Screen Reader")
                .typography(caption)
                .color(badge_fg)
                .weight(FontWeight::SemiBold)
                .build()
        };
        let sr_badge = Tooltip::new(sr_tip)
            .placement(OverlayAlignment::Bottom)
            .trigger(
                View::new()
                    .style(
                        Style::new()
                            .height(16.0)
                            .padding_vh(Space::Px(0.0), Space::Px(5.0))
                            .background(badge_bg)
                            .corner_radius(Radius::Px(3.0))
                            .row()
                            .justify(JustifyContent::Center)
                            .align(AlignItems::Center)
                            .flex_shrink(0.0),
                    )
                    .child(badge_content),
            )
            .build()
            .no_shrink();
        let sr_row = View::new()
            .key("canvas-focus-hud-sr")
            .style(
                Style::new()
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Xs)
                    .padding_top(Space::Px(4.0))
                    .border_top(1.0, tc.border.with_alpha(0.55))
                    .width_percent(100.0),
            )
            .children(vec![
                sr_badge,
                label(format!("\"{}\"", sr.spoken))
                    .typography(caption)
                    .color(if warn { tc.warning } else { tc.text })
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
            ]);
        container_children.push(sr_row);
    }

    let mut pill_style = Style::new()
        .column()
        .gap(Space::Px(4.0))
        .padding_vh(Space::Px(6.0), Space::Px(10.0))
        .background(tc.surface_elevated)
        .border(1.0, tc.primary.with_alpha(0.65))
        .corner_radius(Radius::Lg)
        .pointer_events(true);
    pill_style.max_width = Dimension::Percent(100.0);

    let pill = View::new()
        .key("canvas-focus-hud")
        .role(Role::Group)
        .label("Focus Order Overlay controls")
        .style(pill_style)
        .on_pointer_down(|_| EventResult::Consume)
        .children(container_children);

    View::new()
        .key("canvas-focus-hud-wrap")
        .style(
            Style::new()
                .absolute()
                .left(0.0)
                .bottom(16.0)
                .width_percent(100.0)
                .padding_vh(Space::Px(0.0), Space::Md)
                .row()
                .justify(JustifyContent::Center)
                .pointer_events_none()
                .z_index(110.0),
        )
        .child(pill)
}

fn hud_divider(color: Color) -> View {
    View::new().style(
        Style::new()
            .width(1.0)
            .height(14.0)
            .background(color)
            .flex_shrink(0.0),
    )
}

fn hud_step_button(
    key: &'static str,
    icon_src: IconSource,
    accessible_label: &'static str,
    on_click: Box<dyn Fn() + 'static>,
    theme: &dyn Theme,
) -> View {
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let btn = View::new()
        .role(Role::Button)
        .label(accessible_label)
        .style(
            Style::new()
                .size(22.0, 22.0)
                .center()
                .corner_radius(Radius::Px(4.0))
                .background(Color::TRANSPARENT)
                .cursor(CursorStyle::Pointer)
                .flex_shrink(0.0),
        )
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .focused_style(
            StyleOverride::new()
                .outline(focus.width, tc.focus_ring)
                .outline_offset(focus.offset),
        )
        .child(widgets::icon(icon_src).size(12.0).color(tc.text).build())
        .on_click(on_click);
    Tooltip::new(accessible_label)
        .key(key)
        .trigger(btn)
        .placement(OverlayAlignment::Top)
        .build()
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{
        ButtonVariant, KeyboardShortcut, RepeaterBinding, ResponsiveOverride, ScreenPresentation,
        ShortcutModifier, TableColumnDef,
    };
    use lumina::{InteractionContext, ViewTree};
    use lumina_ui::theme::FrostedTheme;

    fn make_project_with_root(root: WidgetNode) -> Project {
        let mut proj = Project::new("Focus Test");
        proj.screens[0].root = root;
        proj
    }

    #[test]
    fn analyzes_depth_first_order_composite_kinds_and_disabled_subtrees() {
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });

        let heading = WidgetNode::new(Widget::Label {
            text: "Title".into(),
        });
        let input = WidgetNode::new(Widget::TextInput {
            placeholder: "Email".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        });
        let input_id = input.id.0.clone();

        let tabs = WidgetNode::new(Widget::Tabs {
            labels: vec!["General".into(), "Security".into()],
            active: 0,
        });
        let tabs_id = tabs.id.0.clone();

        let table = WidgetNode::new(Widget::Table {
            columns: vec![TableColumnDef::new("Name", 120.0)],
            row_count: 3,
            striped: false,
        });
        let table_id = table.id.0.clone();

        let mut disabled_btn = WidgetNode::new(Widget::Button {
            text: "Unavailable".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        disabled_btn.style.disabled = Some(true);
        let disabled_btn_id = disabled_btn.id.0.clone();

        // Disabled container makes its entire subtree inert at runtime.
        let mut inert_panel = WidgetNode::new(Widget::Panel { glass: None });
        inert_panel.style.disabled = Some(true);
        let child_inside_inert = WidgetNode::new(Widget::Checkbox {
            label: "Hidden stop".into(),
            checked: false,
        });
        let inert_child_id = child_inside_inert.id.0.clone();
        inert_panel.children.push(child_inside_inert);

        let save = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let save_id = save.id.0.clone();

        root.children = vec![heading, input, tabs, table, disabled_btn, inert_panel, save];
        let proj = make_project_with_root(root);

        let map = analyze_screen_focus(
            &proj,
            &proj.screens[0],
            ResponsiveSizeClass::Regular,
            &BTreeMap::new(),
        );

        let ids: Vec<&str> = map.stops.iter().map(|s| s.node_id.as_str()).collect();
        assert_eq!(ids, vec![input_id, tabs_id, table_id, save_id]);
        assert_eq!(map.stops[0].order, 1);
        assert_eq!(map.stops[0].kind, FocusStopKind::Control);
        assert_eq!(map.stops[1].kind, FocusStopKind::CompositeHorizontal);
        assert_eq!(map.stops[2].kind, FocusStopKind::CompositeVertical);
        assert_eq!(map.stops[3].order, 4);

        let skipped_ids: Vec<&str> = map
            .skipped_disabled
            .iter()
            .map(|s| s.node_id.as_str())
            .collect();
        assert_eq!(skipped_ids, vec![disabled_btn_id, inert_child_id]);
        assert!(!map.is_focus_trapped);
    }

    #[test]
    fn respects_responsive_visibility_state_variants_repeaters_and_overlay_trap() {
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });

        let mut desktop_only = WidgetNode::new(Widget::Button {
            text: "Export".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        desktop_only.responsive.insert(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                hidden: Some(true),
                ..Default::default()
            },
        );
        let desktop_only_id = desktop_only.id.0.clone();

        // Stateful container whose alternate state contains a retry button.
        let mut stateful = WidgetNode::new(Widget::Panel { glass: None });
        let default_btn = WidgetNode::new(Widget::Button {
            text: "Continue".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let default_btn_id = default_btn.id.0.clone();
        stateful.children.push(default_btn);

        let mut error_variant = WidgetNode::new(Widget::Panel { glass: None });
        let retry_btn = WidgetNode::new(Widget::Button {
            text: "Retry".into(),
            variant: ButtonVariant::Danger,
            icon: None,
        });
        let retry_btn_id = retry_btn.id.0.clone();
        error_variant.children.push(retry_btn);
        let stateful_id = stateful.id.0.clone();
        stateful.states.insert("error".into(), error_variant);

        // Repeater container stamps out a focusable toggle per row.
        let mut list = WidgetNode::new(Widget::VStack { gap: Some(4.0) });
        list.repeater = Some(RepeaterBinding {
            collection: "state.items".into(),
            item_var: "item".into(),
            key: None,
            sample_data: None,
            sample_count: 3,
        });
        let row_toggle = WidgetNode::new(Widget::Toggle {
            label: "Active".into(),
            on: true,
        });
        let row_toggle_id = row_toggle.id.0.clone();
        list.children.push(row_toggle);

        root.children = vec![desktop_only, stateful, list];
        let mut proj = make_project_with_root(root);
        proj.screens[0].presentation = ScreenPresentation::modal();
        proj.keyboard_shortcuts.push(KeyboardShortcut::new(
            "s",
            vec![ShortcutModifier::Cmd],
            "Save",
        ));

        // Regular + default state sees desktop_only, default_btn, row_toggle.
        let regular_default = analyze_screen_focus(
            &proj,
            &proj.screens[0],
            ResponsiveSizeClass::Regular,
            &BTreeMap::new(),
        );
        assert_eq!(
            regular_default
                .stops
                .iter()
                .map(|s| s.node_id.as_str())
                .collect::<Vec<_>>(),
            vec![
                desktop_only_id.as_str(),
                default_btn_id.as_str(),
                row_toggle_id.as_str()
            ]
        );
        assert!(regular_default.stops[2].in_repeater);
        assert!(regular_default.is_focus_trapped);
        assert!(
            regular_default
                .trap_hint
                .as_deref()
                .is_some_and(|h| h.contains("Modal") && h.contains("Esc"))
        );
        assert_eq!(regular_default.screen_shortcuts.len(), 1);

        // Compact + error state hides desktop_only and swaps default_btn -> retry_btn.
        let mut states = BTreeMap::new();
        states.insert(stateful_id, "error".into());
        let compact_error = analyze_screen_focus(
            &proj,
            &proj.screens[0],
            ResponsiveSizeClass::Compact,
            &states,
        );
        assert_eq!(
            compact_error
                .stops
                .iter()
                .map(|s| s.node_id.as_str())
                .collect::<Vec<_>>(),
            vec![retry_btn_id.as_str(), row_toggle_id.as_str()]
        );
    }

    #[test]
    fn backtrack_detector_respects_ltr_and_rtl_reading_order() {
        let a = Rect::new(20.0, 20.0, 100.0, 32.0);
        let b = Rect::new(140.0, 20.0, 100.0, 32.0);
        let c = Rect::new(20.0, 72.0, 100.0, 32.0);
        let d = Rect::new(140.0, 72.0, 100.0, 32.0);

        // LTR: left-to-right on same row and wrap down to next row pass;
        // right-to-left on same row and upward jumps flag as backtracks.
        assert!(!is_reading_order_backtrack(a, b, ResolvedDirection::Ltr));
        assert!(!is_reading_order_backtrack(b, c, ResolvedDirection::Ltr));
        assert!(!is_reading_order_backtrack(a, c, ResolvedDirection::Ltr));
        assert!(is_reading_order_backtrack(b, a, ResolvedDirection::Ltr));
        assert!(is_reading_order_backtrack(c, a, ResolvedDirection::Ltr));
        assert!(is_reading_order_backtrack(c, b, ResolvedDirection::Ltr));

        // RTL: right-to-left on same row and wrap down to next row pass;
        // left-to-right on same row and upward jumps flag as backtracks.
        assert!(!is_reading_order_backtrack(b, a, ResolvedDirection::Rtl));
        assert!(!is_reading_order_backtrack(a, d, ResolvedDirection::Rtl));
        assert!(!is_reading_order_backtrack(b, d, ResolvedDirection::Rtl));
        assert!(is_reading_order_backtrack(a, b, ResolvedDirection::Rtl));
        assert!(is_reading_order_backtrack(d, b, ResolvedDirection::Rtl));
        assert!(is_reading_order_backtrack(c, a, ResolvedDirection::Rtl));
    }

    /// Parity guard: build a screen with real interactive `lumina-ui` widgets
    /// into a live `ViewTree`, walk `ViewTree::focus_next()` until wrap-around,
    /// and verify our `analyze_screen_focus` produces the exact same stop count
    /// and widget order.
    #[test]
    fn focus_analysis_matches_live_lumina_view_tree_tab_ring() {
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });

        let lbl = WidgetNode::new(Widget::Label {
            text: "Form".into(),
        });
        let btn1 = WidgetNode::new(Widget::Button {
            text: "First".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let ti = WidgetNode::new(Widget::TextInput {
            placeholder: "Name".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        });
        let cb = WidgetNode::new(Widget::Checkbox {
            label: "Accept".into(),
            checked: false,
        });
        let tog = WidgetNode::new(Widget::Toggle {
            label: "Notify".into(),
            on: false,
        });
        let slider = WidgetNode::new(Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: None,
        });
        let tabs = WidgetNode::new(Widget::Tabs {
            labels: vec!["One".into(), "Two".into(), "Three".into()],
            active: 0,
        });
        let mut disabled_btn = WidgetNode::new(Widget::Button {
            text: "Disabled".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        disabled_btn.style.disabled = Some(true);
        let btn2 = WidgetNode::new(Widget::Button {
            text: "Submit".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });

        let expected_ids = vec![
            btn1.id.0.clone(),
            ti.id.0.clone(),
            cb.id.0.clone(),
            tog.id.0.clone(),
            slider.id.0.clone(),
            tabs.id.0.clone(),
            btn2.id.0.clone(),
        ];

        root.children = vec![lbl, btn1, ti, cb, tog, slider, tabs, disabled_btn, btn2];
        let proj = make_project_with_root(root);

        let map = analyze_screen_focus(
            &proj,
            &proj.screens[0],
            ResponsiveSizeClass::Regular,
            &BTreeMap::new(),
        );
        let analyzed_ids: Vec<String> = map.stops.iter().map(|s| s.node_id.clone()).collect();
        assert_eq!(analyzed_ids, expected_ids);

        // Build the exact same widgets via lumina-ui into a live ViewTree.
        let theme = FrostedTheme::new();
        let text_state = widgets::TextFieldState::new("");
        let tog_sig = lumina::Signal::new(false);
        let slider_sig = lumina::Signal::new(50.0_f32);
        let tab_sig = lumina::Signal::new(0usize);

        let live_view = lumina_ui::layout::vstack(vec![
            label("Form").build(),
            widgets::button("First").theme(&theme).build().key("stop-0"),
            widgets::text_input(&text_state)
                .placeholder("Name")
                .theme(&theme)
                .build()
                .key("stop-1"),
            widgets::checkbox(false, "Accept")
                .theme(&theme)
                .build()
                .key("stop-2"),
            widgets::toggle(&tog_sig, "Notify")
                .theme(&theme)
                .build()
                .key("stop-3"),
            widgets::slider(&slider_sig)
                .range(0.0, 100.0)
                .theme(&theme)
                .build()
                .key("stop-4"),
            widgets::tabs(&["One", "Two", "Three"], &tab_sig)
                .theme(&theme)
                .build()
                .key("stop-5"),
            widgets::button("Disabled")
                .disabled(true)
                .theme(&theme)
                .build()
                .key("disabled-btn"),
            widgets::button("Submit")
                .theme(&theme)
                .build()
                .key("stop-6"),
        ])
        .gap(Space::Sm)
        .build();

        let mut tree = ViewTree::new(live_view).expect("live view tree");
        tree.compute_layout(600.0, 800.0).expect("layout");

        let mut ctx = InteractionContext::new();
        let mut live_stops = Vec::new();
        for _ in 0..32 {
            let Some(next_id) = tree.focus_next(&ctx, false) else {
                break;
            };
            let key = tree
                .view_at(next_id)
                .and_then(|v| v.get_key())
                .expect("focusable stop has key")
                .to_string();
            if live_stops.first().is_some_and(|first| first == &key) {
                break;
            }
            live_stops.push(key.clone());
            ctx.set_focused(Some(key));
        }

        // Every stop in our FocusMap corresponds 1-to-1 with a live Tab stop
        // in lumina's ViewTree::focus_next() (including Tabs contributing a
        // single roving stop and disabled Button contributing zero).
        assert_eq!(
            live_stops.len(),
            map.stops.len(),
            "analyzed stop count must match ViewTree::focus_next() ring: live={live_stops:?}"
        );
    }

    #[test]
    fn focus_overlay_and_hud_lay_out_cleanly() {
        let theme = FrostedTheme::new();
        let snapshot = FocusOverlaySnapshot {
            window_size: (1200.0, 800.0),
            viewport: Rect::new(200.0, 60.0, 760.0, 700.0),
            palette: FocusOverlayPalette::from_theme(&theme),
            artboards: vec![ArtboardFocusGeometry {
                artboard_idx: 0,
                is_active: true,
                stops: vec![
                    FocusStopGeometry {
                        order: 1,
                        node_id: "n1".into(),
                        kind: FocusStopKind::Control,
                        in_repeater: false,
                        reading_direction: ResolvedDirection::Ltr,
                        rect: Rect::new(240.0, 120.0, 160.0, 36.0),
                        selected: true,
                        announcement: "Save, button · 1 of 2".into(),
                        needs_attention: false,
                    },
                    FocusStopGeometry {
                        order: 2,
                        node_id: "n2".into(),
                        kind: FocusStopKind::CompositeHorizontal,
                        in_repeater: false,
                        reading_direction: ResolvedDirection::Ltr,
                        rect: Rect::new(240.0, 180.0, 220.0, 36.0),
                        selected: false,
                        announcement: "tab list · 2 of 2".into(),
                        needs_attention: false,
                    },
                ],
                selected_skipped: Vec::new(),
                trap_banner: Some((
                    Rect::new(220.0, 90.0, 400.0, 500.0),
                    "Modal traps focus · Esc dismisses".into(),
                )),
            }],
        };

        let overlay = build_focus_overlay(&snapshot, &theme);
        let mut tree = ViewTree::new(overlay).expect("overlay tree");
        tree.compute_layout(1200.0, 800.0).expect("overlay layout");

        let b1 = tree
            .get_rendered_bounds(tree.find_view_by_key("focus-badge-0-1").expect("badge 1"))
            .expect("badge 1 bounds");
        let b2 = tree
            .get_rendered_bounds(tree.find_view_by_key("focus-badge-0-2").expect("badge 2"))
            .expect("badge 2 bounds");
        assert!(b1.width >= BADGE_HEIGHT && b1.height >= BADGE_HEIGHT);
        assert!(
            b2.width > b1.width,
            "composite badge should widen for arrow glyph"
        );
        assert!(
            tree.find_view_by_key("focus-trap-banner-0").is_some(),
            "trap banner should render for overlay screens"
        );
        assert!(
            tree.find_view_by_key("focus-sr-callout-0-1").is_some(),
            "selected focus stop should show Screen Reader announcement callout"
        );

        let map = FocusMap {
            stops: vec![FocusStop {
                order: 1,
                node_id: "n1".into(),
                display_name: "Button: Save".into(),
                widget_type: "Button",
                kind: FocusStopKind::Control,
                in_repeater: false,
                reading_direction: ResolvedDirection::Ltr,
                announcement: ScreenReaderAnnouncement {
                    spoken: "Save, button · 1 of 1".into(),
                    role: "button".into(),
                    label: Some("Save".into()),
                    states: Vec::new(),
                    description: None,
                    shortcut: Some("⌘S".into()),
                    missing_label: false,
                    missing_role: false,
                    hidden_from_a11y: false,
                },
            }],
            skipped_disabled: Vec::new(),
            is_focus_trapped: false,
            trap_hint: None,
            screen_shortcuts: vec![ScreenShortcutChip {
                keys: "⌘S".into(),
                event: "Save".into(),
            }],
        };
        let hud = build_focus_hud(
            FocusHudProps {
                map: &map,
                selected_node_id: Some("n1"),
                selected_announcement: None,
                backtrack_count: 1,
                on_prev: Box::new(|| {}),
                on_next: Box::new(|| {}),
                on_jump_backtrack: Some(Box::new(|| {})),
                on_open_audit_report: Some(Box::new(|| {})),
                on_close: Box::new(|| {}),
            },
            &theme,
        );
        let mut hud_tree = ViewTree::new(hud).expect("hud tree");
        hud_tree.compute_layout(800.0, 600.0).expect("hud layout");

        let pill = hud_tree
            .get_rendered_bounds(hud_tree.find_view_by_key("canvas-focus-hud").expect("hud"))
            .expect("hud bounds");
        let prev = hud_tree
            .get_rendered_bounds(hud_tree.find_view_by_key("focus-hud-prev").expect("prev"))
            .expect("prev bounds");
        let next = hud_tree
            .get_rendered_bounds(hud_tree.find_view_by_key("focus-hud-next").expect("next"))
            .expect("next bounds");
        assert!(pill.width > 120.0 && pill.height >= 28.0);
        assert!(
            prev.x + prev.width <= next.x + 0.5,
            "prev and next buttons must not overlap"
        );
    }

    #[test]
    fn sr_callout_avoids_overlapping_adjacent_focus_badges() {
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: 900.0,
            height: 620.0,
        };
        let caption_size = 11.0;

        // Mirrors Taskflow's "View All" (stop 2) sitting right above "Design" (stop 4)
        // and "Backend" (stop 6) along the right edge of the artboard.
        let stop2 = FocusStopGeometry {
            order: 2,
            node_id: "view-all".into(),
            kind: FocusStopKind::Control,
            in_repeater: false,
            reading_direction: ResolvedDirection::Ltr,
            rect: Rect {
                x: 720.0,
                y: 230.0,
                width: 110.0,
                height: 36.0,
            },
            selected: true,
            announcement: "View All, button \u{00B7} 2 of 11".into(),
            needs_attention: false,
        };
        let stop4 = FocusStopGeometry {
            order: 4,
            node_id: "design".into(),
            kind: FocusStopKind::Control,
            in_repeater: false,
            reading_direction: ResolvedDirection::Ltr,
            rect: Rect {
                x: 745.0,
                y: 286.0,
                width: 72.0,
                height: 32.0,
            },
            selected: false,
            announcement: "Design, button \u{00B7} 4 of 11".into(),
            needs_attention: false,
        };
        let stop6 = FocusStopGeometry {
            order: 6,
            node_id: "backend".into(),
            kind: FocusStopKind::Control,
            in_repeater: false,
            reading_direction: ResolvedDirection::Ltr,
            rect: Rect {
                x: 745.0,
                y: 328.0,
                width: 72.0,
                height: 32.0,
            },
            selected: false,
            announcement: "Backend, button \u{00B7} 6 of 11".into(),
            needs_attention: false,
        };

        let all = [&stop2, &stop4, &stop6];
        let (x, y, _max_w) = place_announcement_callout(&stop2, &all, viewport, caption_size);
        let est_w = estimated_callout_width(&stop2.announcement, caption_size, viewport.width);
        let callout = Rect {
            x,
            y,
            width: est_w,
            height: SR_CALLOUT_HEIGHT,
        };

        for s in all {
            let br = badge_rect(s, viewport, caption_size);
            assert_eq!(
                rect_overlap_area(callout, br),
                0.0,
                "SR callout {callout:?} must not overlap badge {} ({br:?})",
                s.order
            );
        }
        assert_eq!(
            rect_overlap_area(callout, stop2.rect),
            0.0,
            "SR callout {callout:?} must not cover the selected widget {:?}",
            stop2.rect
        );
    }

    #[test]
    fn sr_callout_renders_above_all_numbered_badges_in_overlay_tree() {
        let theme = lumina_ui::theme::DefaultTheme::new();
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let snapshot = FocusOverlaySnapshot {
            window_size: (800.0, 600.0),
            viewport,
            palette: FocusOverlayPalette::from_theme(&theme),
            artboards: vec![ArtboardFocusGeometry {
                artboard_idx: 0,
                is_active: true,
                stops: vec![
                    FocusStopGeometry {
                        order: 1,
                        node_id: "n1".into(),
                        kind: FocusStopKind::Control,
                        in_repeater: false,
                        reading_direction: ResolvedDirection::Ltr,
                        rect: Rect {
                            x: 100.0,
                            y: 100.0,
                            width: 100.0,
                            height: 36.0,
                        },
                        selected: true,
                        announcement: "First, button \u{00B7} 1 of 2".into(),
                        needs_attention: false,
                    },
                    FocusStopGeometry {
                        order: 2,
                        node_id: "n2".into(),
                        kind: FocusStopKind::Control,
                        in_repeater: false,
                        reading_direction: ResolvedDirection::Ltr,
                        rect: Rect {
                            x: 100.0,
                            y: 150.0,
                            width: 100.0,
                            height: 36.0,
                        },
                        selected: false,
                        announcement: "Second, button \u{00B7} 2 of 2".into(),
                        needs_attention: false,
                    },
                ],
                selected_skipped: Vec::new(),
                trap_banner: None,
            }],
        };

        let root = build_focus_overlay(&snapshot, &theme);
        let clip = &root.child_views()[0];
        let badge2_idx = clip
            .child_views()
            .iter()
            .position(|v| v.get_key() == Some("focus-badge-0-2"))
            .expect("badge 2");
        let callout_idx = clip
            .child_views()
            .iter()
            .position(|v| v.get_key() == Some("focus-sr-callout-0-1"))
            .expect("sr callout");
        assert!(
            callout_idx > badge2_idx,
            "SR callout must be emitted after all numbered badges"
        );

        let mut tree = ViewTree::new(root).expect("overlay tree");
        tree.compute_layout(800.0, 600.0).expect("overlay layout");
        let scene = tree.generate_clipped_scene(&lumina::InteractionContext::new(), 1.0);
        let badge2_text = scene
            .text
            .iter()
            .find(|t| t.text == "2")
            .expect("badge 2 text");
        let sr_text = scene
            .text
            .iter()
            .find(|t| t.text.contains("First, button"))
            .expect("sr callout text");
        assert!(
            sr_text.z_index > badge2_text.z_index,
            "SR callout z ({}) must exceed badge 2 z ({})",
            sr_text.z_index,
            badge2_text.z_index
        );
    }
}
