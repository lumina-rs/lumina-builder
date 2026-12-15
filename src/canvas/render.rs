//! Design tree rendering, interactive node wrappers, drag-and-drop zones, and headless screen measurement.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    ColorScheme, Dimension, DragData, EventResult, Overflow, Signal, Style, StyleOverride, View,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{Rect, ViewTree};
use lumina_ui::theme::Theme;
use lumina_ui::widgets::{self, drop_zone};

use crate::description::{
    KeyboardShortcut, MaterialDef, NodeStyle, Project, ResponsiveSizeClass, Widget, WidgetNode,
};
use crate::edit;

#[cfg(feature = "profiler")]
use super::RENDER_NODE_COUNT;
use super::overlays::canvas_node_key;
use super::widgets::{
    build_empty_container_placeholder, hidden_node_view, preview_copy_view, render_preview_subtree,
    render_widget_with_validation, wrapper_layout_style,
};
use super::{
    CanvasDragPayload, CanvasState, PaletteDragPayload, SELECTION_COLOR, resolve_project_theme,
};

impl CanvasState {
    /// Renders a WidgetNode with selection, drag, and drop wrappers.
    ///
    /// Renders the design tree root iteratively (post-order) so stack depth
    /// stays O(1) regardless of tree nesting up to `validation::MAX_TREE_DEPTH`.
    pub(super) fn render_root(&self, node: &WidgetNode, app_theme: &dyn Theme) -> View {
        let class = self.active_size_class();
        self.render_subtree_for_artboard(node, app_theme, true, class, 0, true)
    }

    pub(super) fn render_node(&self, node: &WidgetNode, app_theme: &dyn Theme) -> View {
        let class = self.active_size_class();
        self.render_subtree_for_artboard(node, app_theme, false, class, 0, true)
    }

    /// Iterative post-order render of `root` and its descendants resolved at `size_class`
    /// for artboard `artboard_idx` (§1.10).
    pub(super) fn render_subtree_for_artboard(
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
        let active_pole = self.preview_pole.get_untracked();
        let preview_dark = active_pole == crate::theme_editor::ThemePole::Dark;
        let sim = self.a11y_simulation.get_untracked();
        let theme_transition = if sim.reduced_motion {
            lumina::Transition::INSTANT
        } else {
            app_theme.motion_profile().transition()
        };
        let resolved_tokens = crate::tokens::ResolvedTokens::from_project_with_theme(
            &project_snapshot,
            app_theme,
            active_pole,
        );
        let active_screen_idx = self.active_screen.get_untracked();
        let highlighted_nodes: Option<HashSet<String>> = self.highlighted_token.get().map(|tok| {
            let usages = crate::tokens::scan_token_usages(&project_snapshot);
            usages.matching_nodes_on_screen(&tok, active_screen_idx)
        });
        let error_preview_nodes = self.error_preview_nodes.get();
        let active_states = self.active_states.get();
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        #[cfg(not(target_arch = "wasm32"))]
        self.assets
            .borrow_mut()
            .sync_project(&project_snapshot, proj_dir.as_deref());
        let active_route_name = project_snapshot
            .screens
            .get(active_screen_idx)
            .and_then(|s| {
                if s.is_shell {
                    project_snapshot.start_screen().map(|st| st.name.as_str())
                } else {
                    Some(s.name.as_str())
                }
            });
        let ctx = RenderContext {
            artboard_idx,
            theme: app_theme,
            tokens: &resolved_tokens,
            theme_transition,
            materials: &project_snapshot.materials,
            keyboard_shortcuts: &project_snapshot.keyboard_shortcuts,
            active_route_name,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class,
            font_scale: sim.font_scale(),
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
            control_size: lumina_ui::ControlSize,
        }

        if root.is_hidden_at(size_class) {
            return hidden_node_view();
        }
        let effective_root = root.resolve_active(&active_states);
        let root_control_size = effective_root
            .effective_style(size_class)
            .control_size
            .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());
        let mut current = Frame {
            node: effective_root,
            is_root: root_is_root,
            next_child: 0,
            child_views: Vec::with_capacity(effective_root.children.len()),
            repeater_ctx: None,
            control_size: root_control_size,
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
                let child_control_size = child
                    .effective_style(size_class)
                    .control_size
                    .map_or(current.control_size, |c| c.to_ui());
                let next = Frame {
                    node: child,
                    is_root: false,
                    next_child: 0,
                    child_views: Vec::with_capacity(child.children.len()),
                    repeater_ctx: child_repeater_ctx,
                    control_size: child_control_size,
                };
                parents.push(std::mem::replace(&mut current, next));
                continue;
            }

            let control_size = current.control_size;
            if current.node.repeater.is_some() {
                lumina_ui::with_control_size(control_size, || {
                    append_repeater_previews(
                        current.node,
                        &mut current.child_views,
                        &ctx,
                        Some(&self.selection),
                    );
                });
            }
            let is_token_highlighted = highlighted_nodes
                .as_ref()
                .is_some_and(|set| set.contains(&current.node.id.0));
            let view = lumina_ui::with_control_size(control_size, || {
                self.node_view_for_artboard(
                    current.node,
                    current.child_views,
                    &ctx,
                    current.is_root,
                    artboard_idx,
                    is_active_artboard,
                    is_token_highlighted,
                    current.repeater_ctx,
                )
            });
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
    pub(super) fn render_children(&self, node: &WidgetNode, app_theme: &dyn Theme) -> Vec<View> {
        let project_snapshot = self.project.get_untracked();
        let active_pole = self.preview_pole.get_untracked();
        let preview_dark = active_pole == crate::theme_editor::ThemePole::Dark;
        let resolved_tokens = crate::tokens::ResolvedTokens::from_project_with_theme(
            &project_snapshot,
            app_theme,
            active_pole,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        let ctx = RenderContext {
            artboard_idx: 0,
            theme: app_theme,
            tokens: &resolved_tokens,
            theme_transition: lumina::Transition::INSTANT,
            materials: &project_snapshot.materials,
            keyboard_shortcuts: &project_snapshot.keyboard_shortcuts,
            active_route_name: None,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class: self.active_size_class(),
            font_scale: self.a11y_simulation.get_untracked().font_scale(),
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
    pub(super) fn node_view_for_artboard(
        &self,
        node: &WidgetNode,
        child_views: Vec<View>,
        ctx: &RenderContext<'_>,
        is_root: bool,
        artboard_idx: usize,
        is_active_artboard: bool,
        is_token_highlighted: bool,
        repeater_ctx: Option<RepeaterSampleCtx<'_>>,
    ) -> View {
        let mut widget_view = build_node_widget(node, child_views, ctx, is_root, repeater_ctx);
        if widget_view.get_key().is_none() {
            widget_view = widget_view.key(format!("cvw-{artboard_idx}-{}", node.id.0));
        }
        widget_view = widget_view.style_transition(ctx.theme_transition);
        self.wrap_node_view_for_artboard(
            node,
            widget_view,
            ctx.tokens,
            ctx.size_class,
            is_root,
            artboard_idx,
            is_active_artboard,
            is_token_highlighted,
        )
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn wrap_node_view_for_artboard(
        &self,
        node: &WidgetNode,
        widget_view: View,
        tokens: &crate::tokens::ResolvedTokens,
        size_class: ResponsiveSizeClass,
        is_root: bool,
        artboard_idx: usize,
        is_active_artboard: bool,
        is_token_highlighted: bool,
    ) -> View {
        let id = node.id.0.clone();
        let eff_widget = node.effective_widget(size_class);
        let eff_style = node.effective_style(size_class);
        let is_container = eff_widget.is_container();
        let is_locked = node.locked;

        let mut wrapper_style = wrapper_layout_style(&eff_widget, &eff_style, is_root, tokens);
        if is_token_highlighted {
            wrapper_style = wrapper_style
                .outline(2.0, lumina::Color::hex(0xF59E0B))
                .outline_offset(1.0);
        }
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

/// Shared project context needed while rendering canvas widgets.
pub(super) struct RenderContext<'a> {
    pub(super) artboard_idx: usize,
    pub(super) theme: &'a dyn Theme,
    pub(super) tokens: &'a crate::tokens::ResolvedTokens,
    pub(super) theme_transition: lumina::Transition,
    pub(super) materials: &'a BTreeMap<String, MaterialDef>,
    pub(super) keyboard_shortcuts: &'a [KeyboardShortcut],
    pub(super) active_route_name: Option<&'a str>,
    pub(super) scheme: ColorScheme,
    pub(super) size_class: ResponsiveSizeClass,
    pub(super) font_scale: f32,
    pub(super) error_preview: Option<&'a HashSet<String>>,
    pub(super) assets: &'a RefCell<crate::assets::AssetStore>,
    pub(super) custom_widgets: Option<&'a RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) project_dir: Option<&'a std::path::Path>,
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

pub(super) fn render_screen_with_theme_at_class(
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
    let pole = if scheme == ColorScheme::Dark {
        crate::theme_editor::ThemePole::Dark
    } else {
        crate::theme_editor::ThemePole::Light
    };
    let resolved_tokens =
        crate::tokens::ResolvedTokens::from_project_with_theme(project, theme, pole);
    let ctx = RenderContext {
        artboard_idx: 0,
        theme,
        tokens: &resolved_tokens,
        theme_transition: lumina::Transition::INSTANT,
        materials: &project.materials,
        keyboard_shortcuts: &project.keyboard_shortcuts,
        active_route_name: screen.map(|s| s.name.as_str()),
        scheme,
        size_class,
        font_scale: 1.0,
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
                .column(),
        )
        .child(content)
}

/// Measures logical-pixel layout bounds for every visible widget on `screen_idx`
/// without initializing a window or GPU surface (used by headless CLI audits §4.4).
#[cfg(not(target_arch = "wasm32"))]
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
pub(super) struct RepeaterSampleCtx<'a> {
    pub(super) item_var: &'a str,
    pub(super) sample: Option<&'a serde_json::Value>,
    pub(super) copy_index: usize,
}

#[inline(never)]
pub(super) fn build_node_widget(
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

    let inline_shortcut = if node.show_shortcut_hint {
        node.events.values().find_map(|action| {
            let crate::description::EventAction::Handler { name, .. } = action else {
                return None;
            };
            ctx.keyboard_shortcuts
                .iter()
                .find(|sc| sc.event == *name)
                .and_then(KeyboardShortcut::to_lumina_shortcut)
        })
    } else {
        None
    };

    let is_active_route = node
        .active_route_target()
        .is_some_and(|target| ctx.active_route_name == Some(target));

    // Render the widget visual (pointer-events disabled), themed with the app theme.
    // Empty containers get a placeholder instead of the invisible zero-sized widget.
    let mut widget_view = if eff_widget.is_container() && node.children.is_empty() {
        build_empty_container_placeholder(eff_widget.type_name(), is_root, ctx.theme)
    } else {
        let scroll_key_prefix =
            matches!(eff_widget, Widget::ScrollView).then(|| match repeater_ctx {
                Some(rctx) => format!(
                    "canvas-sv-{}-{}-r{}",
                    ctx.artboard_idx, node.id.0, rctx.copy_index
                ),
                None => format!("canvas-sv-{}-{}", ctx.artboard_idx, node.id.0),
            });
        render_widget_with_validation(
            eff_widget,
            &eff_style,
            child_views,
            ctx,
            preview_validation,
            inline_shortcut,
            is_active_route,
            scroll_key_prefix.as_deref(),
        )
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
pub(super) fn append_repeater_previews(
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
