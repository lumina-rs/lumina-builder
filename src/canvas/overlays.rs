//! Post-layout canvas overlays: selection frames, design lint badges, focus order, and marquee helpers.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, JustifyContent, Overflow,
    OverlayFocus, OverlayLayer, Rect, Signal, Style, Transition, View, ViewTransition, ViewTree,
    clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, ThemeContext};
use lumina_ui::widgets;

use crate::description::{RepeaterBinding, ResponsiveSizeClass, WidgetNode};

use super::{
    CachedLintBadges, CanvasState, DesignBoundsSyncKey, LINT_OVERLAY_KEY, LINT_OVERLAY_Z,
    LintBadgeItem, LintOverlaySnapshot, NodeBoundsPoseKey, SELECTION_BORDER_WIDTH, SELECTION_COLOR,
    SELECTION_OVERLAY_KEY, SELECTION_OVERLAY_Z, SELECTION_PADDING, SelectionFrameItem,
    SelectionOverlaySnapshot,
};

impl CanvasState {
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
        let active_component_version = self.active_component.version();
        let active_states_version = self.active_states.version();
        let zoom = self.zoom.get_untracked().max(0.05);
        let pan_x = self.pan_x.get_untracked();
        let pan_y = self.pan_y.get_untracked();

        // Apply pan/zoom as a render-time delta NodeTransform relative to the
        // actual laid-out origin and scale of `"canvas-surface"` so hit-testing,
        // rendered bounds, and rendering track pan/zoom exactly without Taffy
        // sub-pixel rounding drift or rebuilding the canvas subtree.
        let surface_id = tree.find_view_by_key("canvas-surface");
        let (baked_pan_x, baked_pan_y, base_zoom) = self.baked_surface_pose.get();
        let base_zoom = base_zoom.max(0.05);
        let (base_pan_x, base_pan_y) = match (
            tree.get_bounds(vp_id),
            surface_id.and_then(|id| tree.get_bounds(id)),
        ) {
            (Some(vp_layout), Some(surf_layout)) => {
                (surf_layout.x - vp_layout.x, surf_layout.y - vp_layout.y)
            }
            _ => (baked_pan_x, baked_pan_y),
        };
        let surface_transform = lumina::NodeTransform {
            offset: (pan_x - base_pan_x, pan_y - base_pan_y),
            scale: zoom / base_zoom,
            opacity: 1.0,
        };
        if surface_transform.is_identity() {
            tree.clear_node_transform_by_key("canvas-surface");
        } else {
            tree.set_node_transform_by_key("canvas-surface", surface_transform);
        }
        if self.grid_visible.get_untracked() {
            let step = super::adaptive_grid_step(self.grid_spacing.get_untracked(), zoom);
            let ox = pan_x.rem_euclid(step);
            let oy = pan_y.rem_euclid(step);
            let grid_transform = lumina::NodeTransform {
                offset: (ox, oy),
                scale: 1.0,
                opacity: 1.0,
            };
            if grid_transform.is_identity() {
                tree.clear_node_transform_by_key("canvas-grid-lines");
            } else {
                tree.set_node_transform_by_key("canvas-grid-lines", grid_transform);
            }
        }
        let viewport_bits = [
            viewport.x.to_bits(),
            viewport.y.to_bits(),
            viewport.width.to_bits(),
            viewport.height.to_bits(),
        ];
        let design_sync_key = DesignBoundsSyncKey {
            project_version,
            screen_idx,
            active_component_version,
            active_states_version,
            surface_build_epoch: self.surface_build_epoch.get(),
            surface_view_id: surface_id,
            viewport_bits,
        };
        let pose_sync_key = NodeBoundsPoseKey {
            viewport_bits,
            zoom_bits: zoom.to_bits(),
            pan_x_bits: pan_x.to_bits(),
            pan_y_bits: pan_y.to_bits(),
        };

        // Re-walk the ViewTree for logical design bounds only when true design
        // or viewport-layout inputs changed — never on pure pan or zoom frames.
        if self.design_bounds_sync_key.get() != Some(design_sync_key) {
            let mut map = self.last_node_bounds.borrow_mut();
            let mut design_map = self.last_design_bounds.borrow_mut();
            let mut quantized = std::collections::HashMap::new();
            map.clear();
            design_map.clear();
            self.project.with_untracked(|proj| {
                if let Some(root) = self.active_root(proj) {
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
                                x: (local.x - pan_x) / zoom,
                                y: (local.y - pan_y) / zoom,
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
            self.design_bounds_sync_key.set(Some(design_sync_key));
            self.node_bounds_pose_key.set(Some(pose_sync_key));
            let mut prev_q = self.last_design_bounds_quantized.borrow_mut();
            if *prev_q != quantized {
                *prev_q = quantized;
                drop(prev_q);
                self.layout_bounds_revision
                    .update(|r| *r = r.wrapping_add(1));
            }
        } else if self.node_bounds_pose_key.get() != Some(pose_sync_key) {
            let design_map = self.last_design_bounds.borrow();
            let mut map = self.last_node_bounds.borrow_mut();
            if map.len() != design_map.len() {
                map.retain(|k, _| design_map.contains_key(k));
            }
            for (id, d) in design_map.iter() {
                let local = Rect {
                    x: d.x * zoom + pan_x,
                    y: d.y * zoom + pan_y,
                    width: d.width * zoom,
                    height: d.height * zoom,
                };
                if let Some(slot) = map.get_mut(id) {
                    *slot = local;
                } else {
                    map.insert(id.clone(), local);
                }
            }
            drop(map);
            drop(design_map);
            self.node_bounds_pose_key.set(Some(pose_sync_key));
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

        let size_class = self.active_size_class();
        let mut items = Vec::with_capacity(ids.len());
        self.project.with_untracked(|proj| {
            let active_root = self.active_root(proj);
            for id in &ids {
                let key = canvas_node_key(id);
                if let Some(view_id) = tree.find_view_by_key(&key)
                    && let Some(bounds) = tree.get_rendered_bounds(view_id)
                    && (bounds.width > 0.0 || bounds.height > 0.0)
                {
                    let node = active_root.and_then(|r| r.find_node(id));
                    let is_state_root =
                        active_root.is_some_and(|r| r.find_state_root_owner(id).is_some());
                    let is_component_instance = node.is_some_and(|n| {
                        matches!(
                            n.widget,
                            crate::description::Widget::ComponentInstance { .. }
                        )
                    });
                    let has_3d =
                        node.is_some_and(|n| n.effective_style(size_class).has_active_3d_badge());
                    items.push(SelectionFrameItem {
                        rect: bounds,
                        has_tooltip: node.is_some_and(WidgetNode::has_tooltip),
                        has_validation: node.is_some_and(WidgetNode::has_validation),
                        has_states: is_state_root || node.is_some_and(WidgetNode::has_states),
                        is_component_instance,
                        repeater_count: node
                            .and_then(|n| n.repeater.as_ref())
                            .map(RepeaterBinding::preview_len),
                        has_3d,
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

        let layer = OverlayLayer::new(SELECTION_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(ViewTransition::identity())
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
        let rtl_preview = self.a11y_simulation.get_untracked().rtl_preview;
        let lint_cache_key = (
            self.project.version(),
            screen_idx,
            self.layout_bounds_revision.get_untracked(),
            rtl_preview,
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
                        rtl_preview,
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

        let layer = OverlayLayer::new(LINT_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(ViewTransition::identity())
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
        let base_dir = proj.resolved_direction(self.a11y_simulation.get_untracked().rtl_preview);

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
            let map = crate::focus_overlay::analyze_screen_focus_with_direction(
                &proj,
                screen,
                size_class,
                &active_states,
                base_dir,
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
                        reading_direction: stop.reading_direction,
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

        let layer = OverlayLayer::new(crate::focus_overlay::FOCUS_OVERLAY_KEY, overlay_tree)
            .blocks_pointer(false)
            .hit_test_content(true)
            .focus(OverlayFocus::Unreachable)
            .layout_size(vw, vh)
            .entry(ViewTransition::identity())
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
}

// =============================================================================
// Marquee Helpers
// =============================================================================

/// Collects IDs of all visible, non-locked leaf and container nodes (excluding
/// the root itself) for marquee selection, resolving active node states.
pub(super) fn collect_selectable_ids(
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

pub(super) fn canvas_node_key(id: &str) -> String {
    format!("canvas-node-{id}")
}

/// Builds the viewport-clipped overlay tree containing padded selection frames
/// and tooltip/validation/state badges for all selected canvas nodes.
pub(super) fn build_selection_overlay(viewport: Rect, items: &[SelectionFrameItem]) -> View {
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
        children.push(build_selection_frame_colored(
            key,
            rx,
            ry,
            rect.width,
            rect.height,
            if item.is_component_instance {
                crate::widget_render::COMPONENT_ACCENT
            } else {
                SELECTION_COLOR
            },
        ));
        if item.has_tooltip
            || item.has_validation
            || item.has_states
            || item.is_component_instance
            || item.repeater_count.is_some()
            || item.has_3d
        {
            children.push(build_selection_badges(
                i,
                rx,
                ry,
                rect.width,
                item.has_tooltip,
                item.has_validation,
                item.has_states,
                item.is_component_instance,
                item.repeater_count,
                item.has_3d,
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
pub(super) fn build_lint_overlay(
    window_size: (f32, f32),
    viewport: Rect,
    items: &[LintBadgeItem],
    theme: &dyn lumina_ui::theme::Theme,
    selection: Signal<HashSet<String>>,
    on_click_cb: Option<Rc<dyn Fn(String)>>,
) -> View {
    let tc = theme.colors();
    let mut children = Vec::with_capacity(items.len());

    for item in items {
        let rx = item.rect.x - viewport.x;
        let ry = item.rect.y - viewport.y;
        let is_err = item.severity == crate::design_lint::LintSeverity::Error;
        let bg = if is_err { tc.error } else { tc.warning };
        let ink = lumina_ui::theme::best_ink(bg);
        let icon_view = widgets::icon(item.severity.icon_source())
            .size(11.0)
            .color(ink)
            .build()
            .with_style(|s| s.pointer_events(false));
        let badge_content = if item.count > 1 {
            hstack(vec![
                icon_view,
                label(item.count.to_string())
                    .caption()
                    .color(ink)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
            ])
            .gap(Space::Px(2.0))
            .build()
            .with_style(|s| s.pointer_events(false).align(AlignItems::Center))
        } else {
            icon_view
        };
        let pill_w = if item.count > 1 { 30.0 } else { 18.0 };
        let pill_h = 18.0;
        let left = (rx + item.rect.width - pill_w * 0.6).max(2.0);
        let top = (ry - pill_h * 0.45).max(2.0);

        let noun = match (is_err, item.count) {
            (true, 1) => "error",
            (true, _) => "errors",
            (false, 1) => "warning",
            (false, _) => "warnings",
        };
        let a11y_label = format!(
            "{} design lint {noun} \u{2014} click to inspect",
            item.count
        );

        let badge = View::new()
            .key(format!("lint-badge-{}", item.node_id))
            .role(lumina::Role::Button)
            .label(&a11y_label)
            .style(
                Style::new()
                    .min_width(pill_w)
                    .height(pill_h)
                    .padding_vh(Space::Px(0.0), Space::Px(4.0))
                    .background(bg)
                    .border(1.0, tc.background.with_alpha(0.85))
                    .corner_radius(Radius::Full)
                    .row()
                    .justify(JustifyContent::Center)
                    .align(AlignItems::Center)
                    .cursor(CursorStyle::Pointer)
                    .pointer_events(true),
            )
            .child(badge_content)
            .on_click_event(clone!(
                [item.node_id => nid, selection => sel, on_click_cb => cb],
                move |_| {
                    sel.update(|s| {
                        s.clear();
                        s.insert(nid.clone());
                    });
                    if let Some(ref f) = cb {
                        f(nid.clone());
                    }
                    EventResult::Consume
                }
            ));

        children.push(
            Tooltip::new(&a11y_label)
                .key(format!("lint-badge-{}", item.node_id))
                .trigger(badge)
                .build()
                .with_style(move |s| s.absolute().left(left).top(top)),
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
pub(super) fn build_selection_frame(key: String, x: f32, y: f32, width: f32, height: f32) -> View {
    build_selection_frame_colored(key, x, y, width, height, SELECTION_COLOR)
}

fn build_selection_frame_colored(
    key: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
) -> View {
    let outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    View::new().key(key).style(
        Style::new()
            .absolute()
            .left(x - outset)
            .top(y - outset)
            .width(width + outset * 2.0)
            .height(height + outset * 2.0)
            .border(SELECTION_BORDER_WIDTH, color)
            .pointer_events_none(),
    )
}

/// Compact indicator pills anchored just above the top-right corner of a
/// selected widget's frame when it is a component instance or carries a
/// repeater (§1.13), states (§1.16), a tooltip (§1.20), or validation rules (§1.21).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_selection_badges(
    frame_idx: usize,
    x: f32,
    y: f32,
    width: f32,
    has_tooltip: bool,
    has_validation: bool,
    has_states: bool,
    is_component_instance: bool,
    repeater_count: Option<usize>,
    has_3d: bool,
) -> View {
    const BADGE_SIZE: f32 = 18.0;
    const BADGE_GAP: f32 = 3.0;
    let outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    let icon_count = usize::from(is_component_instance)
        + usize::from(has_states)
        + usize::from(has_tooltip)
        + usize::from(has_validation);
    let total_pills = icon_count + usize::from(repeater_count.is_some()) + usize::from(has_3d);
    let strip_left = x - outset;
    let strip_w = (width + outset * 2.0).max(BADGE_SIZE);
    let top = (y - outset - BADGE_SIZE - 4.0).max(2.0);

    let pill_colored = |key: String, source: widgets::IconSource, bg: Color| {
        View::new()
            .key(key)
            .style(
                Style::new()
                    .size(BADGE_SIZE, BADGE_SIZE)
                    .background(bg)
                    .corner_radius(Radius::Px(4.0))
                    .row()
                    .align(lumina::AlignItems::Center)
                    .justify(lumina::JustifyContent::Center)
                    .pointer_events_none(),
            )
            .child(widgets::icon(source).size(11.0).color(Color::WHITE).build())
    };
    let pill =
        |key: String, source: widgets::IconSource| pill_colored(key, source, SELECTION_COLOR);

    let mut pills = Vec::with_capacity(total_pills);
    if is_component_instance {
        let key = if frame_idx == 0 {
            "selection-badge-component".to_string()
        } else {
            format!("selection-badge-component-{frame_idx}")
        };
        pills.push(pill_colored(
            key,
            crate::icons::COMPONENT_ICON,
            crate::widget_render::COMPONENT_ACCENT,
        ));
    }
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
    if has_3d {
        let key = if frame_idx == 0 {
            "selection-badge-3d".to_string()
        } else {
            format!("selection-badge-3d-{frame_idx}")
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
                    label("3D")
                        .font_size(10.0)
                        .weight(FontWeight::SemiBold)
                        .color(Color::WHITE)
                        .build()
                        .key(label_key),
                ),
        );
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
