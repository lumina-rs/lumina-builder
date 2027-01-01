//! Design tree rendering, interactive node wrappers, drag-and-drop zones, and headless screen measurement.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    ColorScheme, Dimension, DragData, EventResult, Overflow, Signal, Style, StyleOverride, View,
    clone,
};
#[cfg(any(not(target_arch = "wasm32"), test))]
use lumina::{Rect, ViewTree};
use lumina_ui::theme::Theme;
use lumina_ui::widgets::drop_zone;

use crate::description::{
    ComponentDef, ComponentPropValue, KeyboardShortcut, MAX_COMPONENT_NESTING_DEPTH, MaterialDef,
    NodeStyle, Project, ResponsiveSizeClass, TransformStyleKind, Widget, WidgetNode,
    apply_prop_bindings, resolve_instance_props,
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
        let elevated_overlay_root = project_snapshot
            .screens
            .get(active_screen_idx)
            .is_some_and(|s| s.presentation.uses_elevated_panel());
        let active_comp_props: Option<BTreeMap<String, ComponentPropValue>> =
            self.active_component_def(&project_snapshot).map(|comp| {
                comp.props
                    .iter()
                    .map(|p| (p.name.clone(), p.kind.default_value()))
                    .collect()
            });
        let ctx = RenderContext {
            artboard_idx,
            theme: app_theme,
            tokens: &resolved_tokens,
            theme_transition,
            materials: &project_snapshot.materials,
            components: &project_snapshot.components,
            component_props: active_comp_props.as_ref(),
            keyboard_shortcuts: &project_snapshot.keyboard_shortcuts,
            active_route_name,
            elevated_overlay_root,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class,
            font_scale: sim.font_scale(),
            pseudolocalize: sim.pseudolocalize,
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
            direction: lumina::ResolvedDirection,
            parent_preserve_3d: bool,
            self_preserve_3d: bool,
        }

        if root.is_hidden_at(size_class) {
            return hidden_node_view();
        }
        let effective_root = root.resolve_active(&active_states);
        let preview_locale =
            project_snapshot.effective_preview_locale(sim.preview_locale.as_deref());
        let preview_catalog = project_snapshot.i18n.build_preview_catalog().map(|cat| {
            if sim.pseudolocalize {
                std::sync::Arc::new(lumina_ui::i18n::PseudoCatalog::new(cat))
                    as std::sync::Arc<dyn lumina_ui::i18n::MessageCatalog>
            } else {
                cat
            }
        });
        let base_dir = project_snapshot
            .resolved_direction_for_locale(sim.rtl_preview, sim.preview_locale.as_deref());
        let root_eff_style = effective_root.effective_style(size_class);
        let root_control_size = root_eff_style
            .control_size
            .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());
        let root_direction = root_eff_style
            .direction
            .map_or(base_dir, |d| d.resolve_with(base_dir));
        let root_explicit_dir = root_eff_style.direction;
        let root_preserve_3d =
            root_eff_style.transform_style == Some(TransformStyleKind::Preserve3d);
        let mut current = Frame {
            node: effective_root,
            is_root: root_is_root,
            next_child: 0,
            child_views: Vec::with_capacity(effective_root.children.len()),
            repeater_ctx: None,
            control_size: root_control_size,
            direction: root_direction,
            parent_preserve_3d: false,
            self_preserve_3d: root_preserve_3d,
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
                let child_eff_style = child.effective_style(size_class);
                let child_control_size = child_eff_style
                    .control_size
                    .map_or(current.control_size, |c| c.to_ui());
                let child_direction = child_eff_style
                    .direction
                    .map_or(current.direction, |d| d.resolve_with(current.direction));
                let child_preserve_3d =
                    child_eff_style.transform_style == Some(TransformStyleKind::Preserve3d);
                let next = Frame {
                    node: child,
                    is_root: false,
                    next_child: 0,
                    child_views: Vec::with_capacity(child.children.len()),
                    repeater_ctx: child_repeater_ctx,
                    control_size: child_control_size,
                    direction: child_direction,
                    parent_preserve_3d: current.self_preserve_3d,
                    self_preserve_3d: child_preserve_3d,
                };
                parents.push(std::mem::replace(&mut current, next));
                continue;
            }

            let control_size = current.control_size;
            let direction = current.direction;
            if current.node.repeater.is_some() {
                lumina_ui::with_resolved_direction(direction, || {
                    lumina_ui::with_control_size(control_size, || {
                        append_repeater_previews(
                            current.node,
                            &mut current.child_views,
                            &ctx,
                            Some(&self.selection),
                        );
                    });
                });
            }
            let is_token_highlighted = highlighted_nodes
                .as_ref()
                .is_some_and(|set| set.contains(&current.node.id.0));
            let build_node = || {
                lumina_ui::with_resolved_direction(direction, || {
                    lumina_ui::with_control_size(control_size, || {
                        self.node_view_for_artboard(
                            current.node,
                            current.child_views,
                            &ctx,
                            current.is_root,
                            artboard_idx,
                            is_active_artboard,
                            is_token_highlighted,
                            current.repeater_ctx,
                            current.parent_preserve_3d,
                        )
                    })
                })
            };
            let build_with_catalog = || {
                if let Some(ref cat) = preview_catalog {
                    lumina_ui::i18n::with_catalog(std::sync::Arc::clone(cat), build_node)
                } else {
                    build_node()
                }
            };
            let view = if let Some(ref loc) = preview_locale {
                lumina_ui::i18n::with_locale_scope(loc.clone(), build_with_catalog)
            } else {
                build_with_catalog()
            };
            if let Some(mut parent) = parents.pop() {
                parent.child_views.push(view);
                current = parent;
            } else {
                // Propagate live RTL preview, project direction, or RTL locale
                // onto the root artboard view unless the root node overrides direction.
                let fallback_dir = if sim.rtl_preview {
                    Some(lumina::Direction::Rtl)
                } else if let Some(d) = project_snapshot.direction {
                    Some(d.to_lumina())
                } else if base_dir.is_rtl() {
                    Some(lumina::Direction::Rtl)
                } else {
                    None
                };
                if root_explicit_dir.is_none()
                    && let Some(dir) = fallback_dir
                {
                    return view.with_style(|s| {
                        if s.direction.is_none() {
                            s.direction(dir)
                        } else {
                            s
                        }
                    });
                }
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
            components: &project_snapshot.components,
            component_props: None,
            keyboard_shortcuts: &project_snapshot.keyboard_shortcuts,
            active_route_name: None,
            elevated_overlay_root: false,
            scheme: project_snapshot.color_scheme_for_preview(preview_dark),
            size_class: self.active_size_class(),
            font_scale: self.a11y_simulation.get_untracked().font_scale(),
            pseudolocalize: self.a11y_simulation.get_untracked().pseudolocalize,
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
        parent_preserve_3d: bool,
    ) -> View {
        let mut widget_view = build_node_widget(node, child_views, ctx, is_root, repeater_ctx);
        if widget_view.get_key().is_none() {
            widget_view = widget_view.key(format!("cvw-{artboard_idx}-{}", node.id.0));
        }
        widget_view = widget_view.style_transition(ctx.theme_transition);
        let accepts_children = node.widget.is_container()
            || matches!(
                &node.widget,
                Widget::ComponentInstance { component_id, .. }
                    if ctx
                        .components
                        .iter()
                        .any(|c| &c.id == component_id && c.has_slot())
            );
        self.wrap_node_view_for_artboard(
            node,
            widget_view,
            ctx.tokens,
            ctx.size_class,
            is_root,
            accepts_children,
            artboard_idx,
            is_active_artboard,
            is_token_highlighted,
            parent_preserve_3d,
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
        accepts_children: bool,
        artboard_idx: usize,
        is_active_artboard: bool,
        is_token_highlighted: bool,
        parent_preserve_3d: bool,
    ) -> View {
        let id = node.id.0.clone();
        let eff_widget = node.effective_widget(size_class);
        let eff_style = node.effective_style(size_class);
        let is_locked = node.locked;
        let instance_comp_id = match eff_widget.as_ref() {
            Widget::ComponentInstance { component_id, .. } => Some(component_id.clone()),
            _ => None,
        };

        let mut wrapper_style = wrapper_layout_style(&eff_widget, &eff_style, is_root, tokens);
        // Editor selection wrappers sit between a Preserve3d parent and its child
        // widget; pass preserve-3d through so the wrapper never flattens nested 3D.
        if parent_preserve_3d {
            wrapper_style = wrapper_style.preserve_3d();
        }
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

        let hover_outline = if instance_comp_id.is_some() {
            crate::widget_render::COMPONENT_ACCENT.with_alpha(0.55)
        } else {
            SELECTION_COLOR.with_alpha(0.45)
        };
        let mut wrapper = View::new()
            .key(node_key)
            .style(wrapper_style)
            .child(widget_view)
            .on_pointer_down(clone!(
                [
                    self => canvas,
                    self.selection => selection,
                    self.active_artboard => active_artboard,
                    self.last_instance_click => last_click,
                    id,
                    instance_comp_id
                ],
                move |event| {
                    active_artboard.set(artboard_idx);
                    if !event.modifiers.shift
                        && let Some(ref cid) = instance_comp_id
                    {
                        let now = web_time::Instant::now();
                        let is_double = {
                            let mut prev = last_click.borrow_mut();
                            let hit = prev.as_ref().is_some_and(|(prev_id, prev_t)| {
                                prev_id == &id && now.duration_since(*prev_t).as_millis() <= 400
                            });
                            if hit {
                                *prev = None;
                            } else {
                                *prev = Some((id.clone(), now));
                            }
                            hit
                        };
                        if is_double {
                            canvas.edit_component(cid.clone());
                            return EventResult::Consume;
                        }
                    }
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
            ));
        if !is_root {
            wrapper = wrapper.hover_style(StyleOverride::new().outline(1.0, hover_outline));
        }

        if accepts_children {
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
            .on_drop(clone!([self => canvas], move |data, _x, _y| {
                let container_id = &id;
                if let Some(payload) = data.get::<CanvasDragPayload>() {
                    let dragged_id = payload.node_id.clone();
                    if dragged_id == *container_id {
                        return EventResult::Propagate;
                    }
                    let comp_id = canvas.active_component.get_untracked();
                    let idx = canvas.active_screen.get_untracked();
                    let moved = edit::commit(
                        &canvas.project,
                        &canvas.undo,
                        &canvas.toasts,
                        clone!([dragged_id, container_id => target_id], move |proj| {
                            let root = if let Some(ref cid) = comp_id {
                                proj.component_by_id_mut(cid).map(|c| &mut c.root)
                            } else {
                                proj.screens.get_mut(idx).map(|s| &mut s.root)
                            };
                            let Some(root) = root else {
                                return;
                            };
                            // State isolation: forbid dragging a state variant root out
                            // of its owner or dragging widgets across state boundaries.
                            if root.find_state_root_owner(&dragged_id).is_some() {
                                return;
                            }
                            let dragged_scope: Vec<(String, String)> = root
                                .state_ancestry(&dragged_id)
                                .into_iter()
                                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                                .collect();
                            let target_scope: Vec<(String, String)> = root
                                .state_ancestry(&target_id)
                                .into_iter()
                                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                                .collect();
                            if dragged_scope != target_scope {
                                return;
                            }
                            if root
                                .find_node(&dragged_id)
                                .is_some_and(|d| d.is_ancestor_of(&target_id))
                            {
                                return;
                            };
                            let Some(removed) = root.remove_node(&dragged_id) else {
                                return;
                            };
                            if let Some(target) = root.find_node_mut(&target_id) {
                                target.children.push(removed);
                            }
                        }),
                    );
                    if moved {
                        canvas.selection.update(|s| {
                            s.clear();
                            s.insert(dragged_id);
                        });
                    }
                } else if let Some(payload) = data.get::<PaletteDragPayload>() {
                    let new_node = payload.to_node();
                    let new_id = new_node.id.0.clone();
                    let comp_id = canvas.active_component.get_untracked();
                    let idx = canvas.active_screen.get_untracked();
                    if edit::commit(
                        &canvas.project,
                        &canvas.undo,
                        &canvas.toasts,
                        clone!([container_id => target_id], move |proj| {
                            let root = if let Some(ref cid) = comp_id {
                                proj.component_by_id_mut(cid).map(|c| &mut c.root)
                            } else {
                                proj.screens.get_mut(idx).map(|s| &mut s.root)
                            };
                            if let Some(root) = root
                                && let Some(target) = root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }),
                    ) {
                        canvas.selection.update(|s| {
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
                    let comp_id = canvas.active_component.get_untracked();
                    let idx = canvas.active_screen.get_untracked();
                    if edit::commit(
                        &canvas.project,
                        &canvas.undo,
                        &canvas.toasts,
                        clone!([container_id => target_id], move |proj| {
                            let root = if let Some(ref cid) = comp_id {
                                proj.component_by_id_mut(cid).map(|c| &mut c.root)
                            } else {
                                proj.screens.get_mut(idx).map(|s| &mut s.root)
                            };
                            if let Some(root) = root
                                && let Some(target) = root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }),
                    ) {
                        canvas.selection.update(|s| {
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
                    let comp_id = canvas.active_component.get_untracked();
                    let idx = canvas.active_screen.get_untracked();
                    let max_extent = canvas
                        .project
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
                        let dir = canvas.project_dir();
                        match canvas
                            .assets
                            .borrow_mut()
                            .load_image(&payload.source, dir.as_deref())
                        {
                            crate::assets::ImageAssetStatus::Loaded(l) => l.dimensions,
                            _ => None,
                        }
                    };
                    #[cfg(target_arch = "wasm32")]
                    let img_dims = None;
                    let (init_w, init_h) =
                        crate::assets::image_initial_dimensions(img_dims, max_extent);
                    let new_node = WidgetNode::new(Widget::Image {
                        source: payload.source.clone(),
                        fit: Some(crate::description::ImageFit::Contain),
                        alt,
                        tint: None,
                        corner_radius: None,
                        playing: true,
                        loop_mode: None,
                    })
                    .with_style(NodeStyle {
                        width: Some(crate::description::Dimension::Px(init_w)),
                        height: Some(crate::description::Dimension::Px(init_h)),
                        ..Default::default()
                    });
                    let new_id = new_node.id.0.clone();
                    if edit::commit(
                        &canvas.project,
                        &canvas.undo,
                        &canvas.toasts,
                        clone!([container_id => target_id], move |proj| {
                            let root = if let Some(ref cid) = comp_id {
                                proj.component_by_id_mut(cid).map(|c| &mut c.root)
                            } else {
                                proj.screens.get_mut(idx).map(|s| &mut s.root)
                            };
                            if let Some(root) = root
                                && let Some(target) = root.find_node_mut(&target_id)
                            {
                                target.children.push(new_node);
                            }
                        }),
                    ) {
                        canvas.selection.update(|s| {
                            s.clear();
                            s.insert(new_id);
                        });
                    }
                }
                EventResult::Consume
            }))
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
            .on_drop(clone!([self => canvas], move |data, _x, _y| {
                let Some(payload) = data.get::<crate::assets::IconDragPayload>() else {
                    return EventResult::Propagate;
                };
                let comp_id = canvas.active_component.get_untracked();
                let idx = canvas.active_screen.get_untracked();
                let assigned = edit::commit(
                    &canvas.project,
                    &canvas.undo,
                    &canvas.toasts,
                    clone!([payload.icon_name => icon_name, id => tid], move |proj| {
                        let root = if let Some(ref cid) = comp_id {
                            proj.component_by_id_mut(cid).map(|c| &mut c.root)
                        } else {
                            proj.screens.get_mut(idx).map(|s| &mut s.root)
                        };
                        if let Some(root) = root
                            && let Some(node) = root.find_node_mut(&tid)
                        {
                            crate::assets::assign_icon_to_widget(&mut node.widget, &icon_name);
                        }
                    }),
                );
                if assigned {
                    canvas.selection.update(|s| {
                        s.clear();
                        s.insert(id.clone());
                    });
                    canvas
                        .toasts
                        .success(format!("Assigned icon \"{}\"", payload.icon_name));
                }
                EventResult::Consume
            }))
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
            .on_drop(clone!([self => canvas], move |data, _x, _y| {
                let Some(payload) = data.get::<crate::assets::ImageDragPayload>() else {
                    return EventResult::Propagate;
                };
                let comp_id = canvas.active_component.get_untracked();
                let idx = canvas.active_screen.get_untracked();
                let updated = edit::commit(
                    &canvas.project,
                    &canvas.undo,
                    &canvas.toasts,
                    clone!([payload.source => new_source, id => tid], move |proj| {
                        let root = if let Some(ref cid) = comp_id {
                            proj.component_by_id_mut(cid).map(|c| &mut c.root)
                        } else {
                            proj.screens.get_mut(idx).map(|s| &mut s.root)
                        };
                        if let Some(root) = root
                            && let Some(node) = root.find_node_mut(&tid)
                            && let Widget::Image { source, .. } = &mut node.widget
                        {
                            *source = new_source;
                        }
                    }),
                );
                if updated {
                    canvas.selection.update(|s| {
                        s.clear();
                        s.insert(id.clone());
                    });
                }
                EventResult::Consume
            }))
            .highlight_style(drop_highlight)
            .build()
    }

    #[inline(never)]
    fn attach_context_menu(&self, wrapper: View, id: String) -> View {
        // ── Context menu (right-click) ──────────────────────────────────
        // Each node writes to the shared context menu signals. The single
        // ContextMenuRegistration on the viewport builds items dynamically.
        wrapper.on_context_menu(clone!(
            [self.selection => selection, self.ctx_target => ctx_target, self.ctx_visible => ctx_visible, self.ctx_position => ctx_position],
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
        ))
    }
}

/// Shared project context needed while rendering canvas widgets.
pub(super) struct RenderContext<'a> {
    pub(super) artboard_idx: usize,
    pub(super) theme: &'a dyn Theme,
    pub(super) tokens: &'a crate::tokens::ResolvedTokens,
    pub(super) theme_transition: lumina::Transition,
    pub(super) materials: &'a BTreeMap<String, MaterialDef>,
    pub(super) components: &'a [ComponentDef],
    pub(super) component_props: Option<&'a BTreeMap<String, ComponentPropValue>>,
    pub(super) keyboard_shortcuts: &'a [KeyboardShortcut],
    pub(super) active_route_name: Option<&'a str>,
    pub(super) elevated_overlay_root: bool,
    pub(super) scheme: ColorScheme,
    pub(super) size_class: ResponsiveSizeClass,
    pub(super) font_scale: f32,
    pub(super) pseudolocalize: bool,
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
        components: &project.components,
        component_props: None,
        keyboard_shortcuts: &project.keyboard_shortcuts,
        active_route_name: screen.map(|s| s.name.as_str()),
        elevated_overlay_root: false,
        scheme,
        size_class,
        font_scale: 1.0,
        pseudolocalize: false,
        error_preview: None,
        assets: &assets,
        custom_widgets: None,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: None,
    };
    let base_dir = project.resolved_direction(false);
    let content = match screen {
        Some(s) => lumina_ui::with_resolved_direction(base_dir, || {
            render_preview_subtree(&s.root, &ctx, None)
        }),
        None => View::new(),
    };
    let mut root_style = Style::new()
        .width_percent(100.0)
        .height_percent(100.0)
        .background(bg)
        .overflow(Overflow::Hidden)
        .column();
    if let Some(dir) = project.direction.map(|d| d.to_lumina()) {
        root_style = root_style.direction(dir);
    }
    View::new().style(root_style).child(content)
}

/// Renders a single project screen as a self-contained, themed, non-interactive
/// [`View`] for vector PDF export using the project's active `assets`, optional
/// `custom_widgets`, and `project_dir` (so raster images and SVGs resolve).
pub(crate) fn render_screen_for_export(
    project: &Project,
    screen_idx: usize,
    theme: std::rc::Rc<dyn Theme>,
    scheme: ColorScheme,
    assets: &RefCell<crate::assets::AssetStore>,
    custom_widgets: Option<&RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
) -> View {
    let screen = project
        .screens
        .get(screen_idx)
        .or_else(|| project.screens.first());
    let size_class = screen
        .map(|s| project.breakpoints.classify(s.width))
        .unwrap_or(ResponsiveSizeClass::Regular);
    let pole = if scheme == ColorScheme::Dark {
        crate::theme_editor::ThemePole::Dark
    } else {
        crate::theme_editor::ThemePole::Light
    };
    let resolved_tokens =
        crate::tokens::ResolvedTokens::from_project_with_theme(project, theme.as_ref(), pole);
    let bg = theme.colors().background;
    let base_dir = project.resolved_direction(false);

    lumina_ui::theme::with_theme(theme.clone(), || {
        let ctx = RenderContext {
            artboard_idx: 0,
            theme: theme.as_ref(),
            tokens: &resolved_tokens,
            theme_transition: lumina::Transition::INSTANT,
            materials: &project.materials,
            components: &project.components,
            component_props: None,
            keyboard_shortcuts: &project.keyboard_shortcuts,
            active_route_name: screen.map(|s| s.name.as_str()),
            elevated_overlay_root: screen.is_some_and(|s| s.presentation.uses_elevated_panel()),
            scheme,
            size_class,
            font_scale: 1.0,
            pseudolocalize: false,
            error_preview: None,
            assets,
            custom_widgets,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir,
        };
        let content = match screen {
            Some(s) => lumina_ui::with_resolved_direction(base_dir, || {
                render_preview_subtree(&s.root, &ctx, None)
            }),
            None => View::new(),
        };
        let mut root_style = Style::new()
            .width_percent(100.0)
            .height_percent(100.0)
            .background(bg)
            .overflow(Overflow::Hidden)
            .column();
        if let Some(dir) = project.direction.map(|d| d.to_lumina()) {
            root_style = root_style.direction(dir);
        }
        View::new().style(root_style).child(content)
    })
}

/// Measures logical-pixel layout bounds for every visible widget on `screen_idx`
/// without initializing a window or GPU surface (used by headless CLI audits §4.4).
#[cfg(any(not(target_arch = "wasm32"), test))]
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

    // Resolve component prop bindings when rendering inside a component master or instance.
    let (prop_visible, prop_widget, prop_style) = match ctx.component_props {
        Some(props) => apply_prop_bindings(node, props),
        None => (true, None, None),
    };
    if !prop_visible {
        return hidden_node_view();
    }

    let resp_widget = node.effective_widget(ctx.size_class);
    let bound_widget = repeater_ctx.and_then(|rctx| {
        crate::description::resolve_bound_widget(node, rctx.item_var, rctx.sample, rctx.copy_index)
    });
    let base_widget: &Widget = prop_widget
        .as_ref()
        .or(bound_widget.as_ref())
        .unwrap_or(resp_widget.as_ref());
    let i18n_widget =
        crate::description::resolve_widget_i18n_and_pseudo(node, base_widget, ctx.pseudolocalize);
    let eff_widget: &Widget = i18n_widget.as_ref().unwrap_or(base_widget);
    let mut eff_style = match prop_style {
        Some(s) => std::borrow::Cow::Owned(s),
        None => node.effective_style(ctx.size_class),
    };
    if (ctx.font_scale - 1.0).abs() > 0.001
        && let Some(sz) = eff_style.font_size
    {
        eff_style.to_mut().font_size = Some(sz * ctx.font_scale);
    }

    // Live rendering of reusable ComponentInstance nodes on canvas / preview subtrees.
    if let Widget::ComponentInstance { component_id, .. } = eff_widget
        && let Some(def) = ctx.components.iter().find(|c| &c.id == component_id)
    {
        let rctx_tuple = repeater_ctx.map(|r| (r.item_var, r.sample, r.copy_index));
        let resolved_props = resolve_instance_props(def, node, ctx.component_props, rctx_tuple);
        let mut slot_views = Some(child_views);
        let mut visited = vec![component_id.clone()];
        let rendered = render_component_master_node(
            &def.root,
            &resolved_props,
            &mut slot_views,
            ctx,
            &mut visited,
            0,
        );
        let resolved_mat = eff_style
            .material
            .as_ref()
            .and_then(|r| r.resolve(ctx.materials, ctx.scheme));
        let styled =
            super::widgets::apply_node_style(rendered, &eff_style, resolved_mat, true, ctx.tokens);
        return crate::assets::apply_node_texture_mask(
            styled,
            &eff_style,
            ctx.assets,
            #[cfg(not(target_arch = "wasm32"))]
            ctx.project_dir,
        );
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
        render_widget_with_validation(
            eff_widget,
            &eff_style,
            child_views,
            ctx,
            preview_validation,
            node.accessibility.effective_label(),
            inline_shortcut,
            is_active_route,
            ctx.elevated_overlay_root && is_root,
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

/// Recursively renders a [`ComponentDef`] master subtree inside a canvas [`Widget::ComponentInstance`],
/// resolving `props.*` bindings, splicing live `slot_views` into any [`Widget::ComponentSlot`],
/// and guarding against cyclic or overly deep component nesting.
fn render_component_master_node(
    node: &WidgetNode,
    props: &BTreeMap<String, ComponentPropValue>,
    slot_views: &mut Option<Vec<View>>,
    ctx: &RenderContext<'_>,
    visited: &mut Vec<crate::description::ComponentId>,
    depth: usize,
) -> View {
    if depth >= MAX_COMPONENT_NESTING_DEPTH || node.is_hidden_at(ctx.size_class) {
        return hidden_node_view();
    }

    let (prop_visible, prop_widget, prop_style) = apply_prop_bindings(node, props);
    if !prop_visible {
        return hidden_node_view();
    }

    let resp_widget = node.effective_widget(ctx.size_class);
    let base_widget: &Widget = prop_widget.as_ref().unwrap_or(resp_widget.as_ref());
    let i18n_widget =
        crate::description::resolve_widget_i18n_and_pseudo(node, base_widget, ctx.pseudolocalize);
    let eff_widget: &Widget = i18n_widget.as_ref().unwrap_or(base_widget);
    let eff_style = match prop_style {
        Some(s) => std::borrow::Cow::Owned(s),
        None => node.effective_style(ctx.size_class),
    };

    // Nested component instance inside a component master.
    if let Widget::ComponentInstance { component_id, .. } = eff_widget {
        if visited.iter().any(|id| id == component_id) {
            return crate::widget_render::render_missing_component_placeholder(ctx.theme, "cycle");
        }
        let Some(def) = ctx.components.iter().find(|c| &c.id == component_id) else {
            return crate::widget_render::render_missing_component_placeholder(
                ctx.theme,
                &component_id.0,
            );
        };
        let nested_props = resolve_instance_props(def, node, Some(props), None);
        let mut nested_slot_views: Vec<View> = Vec::with_capacity(node.children.len());
        for child in &node.children {
            if matches!(child.widget, Widget::ComponentSlot) {
                if let Some(sv) = slot_views.take() {
                    nested_slot_views.extend(sv);
                }
            } else {
                nested_slot_views.push(render_component_master_node(
                    child,
                    props,
                    slot_views,
                    ctx,
                    visited,
                    depth + 1,
                ));
            }
        }
        let mut nested_slot_holder = Some(nested_slot_views);
        visited.push(component_id.clone());
        let inner = render_component_master_node(
            &def.root,
            &nested_props,
            &mut nested_slot_holder,
            ctx,
            visited,
            depth + 1,
        );
        visited.pop();
        let resolved_mat = eff_style
            .material
            .as_ref()
            .and_then(|r| r.resolve(ctx.materials, ctx.scheme));
        let styled =
            super::widgets::apply_node_style(inner, &eff_style, resolved_mat, true, ctx.tokens);
        let styled = crate::assets::apply_node_texture_mask(
            styled,
            &eff_style,
            ctx.assets,
            #[cfg(not(target_arch = "wasm32"))]
            ctx.project_dir,
        );
        let wrapper_style = wrapper_layout_style(eff_widget, &eff_style, false, ctx.tokens);
        return View::new().style(wrapper_style).child(styled);
    }

    // If the master root itself is a ComponentSlot, render slot children in a VStack.
    if matches!(eff_widget, Widget::ComponentSlot) {
        let kids = slot_views.take().unwrap_or_default();
        if kids.is_empty() {
            return crate::widget_render::render_component_slot_placeholder(ctx.theme);
        }
        return lumina_ui::layout::vstack(kids)
            .gap(lumina_ui::theme::Space::Xs)
            .build();
    }

    let mut rendered_children: Vec<View> = Vec::with_capacity(node.children.len());
    for child in &node.children {
        if matches!(child.widget, Widget::ComponentSlot) {
            let kids = slot_views.take().unwrap_or_default();
            if kids.is_empty() {
                rendered_children.push(crate::widget_render::render_component_slot_placeholder(
                    ctx.theme,
                ));
            } else {
                rendered_children.extend(kids);
            }
        } else {
            rendered_children.push(render_component_master_node(
                child,
                props,
                slot_views,
                ctx,
                visited,
                depth + 1,
            ));
        }
    }

    let inner_ctx = RenderContext {
        component_props: Some(props),
        ..*ctx
    };

    let widget_view = render_widget_with_validation(
        eff_widget,
        &eff_style,
        rendered_children,
        &inner_ctx,
        None,
        node.accessibility.effective_label(),
        None,
        false,
        false,
    );

    if depth == 0 {
        widget_view
    } else {
        let wrapper_style = wrapper_layout_style(eff_widget, &eff_style, false, ctx.tokens);
        View::new().style(wrapper_style).child(widget_view)
    }
}
