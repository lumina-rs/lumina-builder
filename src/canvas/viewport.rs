//! Canvas viewport assembly, pan/zoom/marquee pointer handling, HUD overlays, and context menu.

use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, GesturePhase, JustifyContent,
    Overflow, Rect, Signal, Style, StyleOverride, View,
};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label};
use lumina_ui::overlay::{Alignment, ContextMenuRegistration, OverlayRegistration};
use lumina_ui::theme::{Space, StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{self, MenuEntry, menu, menu_item, menu_separator};

use crate::description::{Widget, WidgetNode};
use crate::keybindings;
use crate::preferences::{CanvasBackground, parse_hex_color};

#[cfg(feature = "profiler")]
use super::RENDER_NODE_COUNT;
use super::artboard::{build_artboard, build_canvas_surface_units};
use super::overlays::collect_selectable_ids;
use super::{CanvasState, MarqueeState, SELECTION_COLOR, ToolMode, apply_zoom_at, clamp_pan};

impl CanvasState {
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
    pub(super) fn compose_viewport(
        &self,
        content: View,
        screen_width: f32,
        screen_height: f32,
        artboard_bg: Color,
        pasteboard: Color,
    ) -> View {
        let mut artboard = build_artboard(content, screen_width, screen_height, artboard_bg);
        if let Some(chain) = self.a11y_simulation.get().color_vision.to_filter_chain() {
            artboard = artboard.with_style(move |s| s.filter(chain.clone()));
        }
        self.compose_viewport_units(vec![artboard], screen_width, screen_height, pasteboard)
    }

    #[inline(never)]
    pub(super) fn compose_viewport_units(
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
                    .color(crate::theme::accent_ink(tc.primary, tc.surface))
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
                    .color(crate::theme::accent_ink(tc.primary, tc.surface))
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
}
