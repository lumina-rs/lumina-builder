//! Artboard composition, overlay artboard previews, and interactive artboard resize handles.

use std::collections::HashSet;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    AlignItems, Color, ColorScheme, CursorStyle, EventResult, FontWeight, Overflow, Role, Style,
    StyleOverride, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::label;
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, StyledText, TextTier, Theme, ThemeContext};

use crate::description::{
    Artboard, DrawerEdgeKind, Project, ResponsiveSizeClass, Screen, ScreenPresentation, SheetDetent,
};

#[cfg(feature = "profiler")]
use super::RENDER_NODE_COUNT;
use super::render::{RenderContext, render_screen_with_theme_at_class};
use super::viewport::resolve_pasteboard_color;
use super::widgets::render_shell_frame_around;
use super::{
    ArtboardMoveDrag, ArtboardResizeDrag, ArtboardResizeKind, CanvasState, OverlayResizeDrag,
    OverlayResizeKind, SELECTION_COLOR, compute_artboard_layout,
};

impl CanvasState {
    /// Builds the canvas view for the active screen or active reusable component master.
    pub fn build_active(&self) -> View {
        let proj = self.project.get();
        let active_comp_id = self.active_component.get();
        let preview_dark = self.preview_pole.get() == crate::theme_editor::ThemePole::Dark;
        let sim = self.a11y_simulation.get();
        let app_theme = crate::a11y_audit::resolve_simulated_theme(&proj, preview_dark, &sim);
        let theme_transition = if sim.reduced_motion {
            lumina::Transition::INSTANT
        } else {
            app_theme.motion_profile().transition()
        };
        let active_pole = if preview_dark {
            crate::theme_editor::ThemePole::Dark
        } else {
            crate::theme_editor::ThemePole::Light
        };
        let resolved_tokens =
            crate::tokens::ResolvedTokens::from_project_with_theme(&proj, &*app_theme, active_pole);
        let scheme = if proj.is_adaptive() {
            if preview_dark {
                ColorScheme::Dark
            } else {
                ColorScheme::Light
            }
        } else {
            proj.active_color_scheme()
        };

        // Master component editing context: single artboard sized to `comp.width × comp.height`.
        if let Some(ref cid) = active_comp_id
            && let Some(comp) = proj.component_by_id(cid)
        {
            let artboard_bg = app_theme.colors().background;
            let pasteboard = resolve_pasteboard_color(artboard_bg, &self.canvas_background.get());
            let size_class = proj.breakpoints.classify(comp.width);
            #[cfg(feature = "profiler")]
            RENDER_NODE_COUNT.set(0);
            #[cfg(feature = "profiler")]
            let tree_start = Instant::now();

            let content = self.render_subtree_for_artboard(
                &comp.root,
                &*app_theme,
                true,
                size_class,
                0,
                true,
            );

            #[cfg(feature = "profiler")]
            lumina_ui::record_build_phase("canvas:render_tree", tree_start.elapsed());

            let mut artboard = build_artboard(content, comp.width, comp.height, artboard_bg)
                .with_style(|s| {
                    s.outline(2.0, crate::widget_render::COMPONENT_ACCENT.with_alpha(0.6))
                        .outline_offset(1.0)
                });
            if let Some(chain) = self.a11y_simulation.get().color_vision.to_filter_chain() {
                artboard = artboard.with_style(move |s| s.filter(chain.clone()));
            }
            return self.compose_viewport_units(
                vec![artboard],
                comp.width,
                comp.height,
                pasteboard,
            );
        }

        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return View::new();
        };

        if screen.is_overlay() {
            let artboard_bg = app_theme.colors().background;
            let pasteboard = resolve_pasteboard_color(artboard_bg, &self.canvas_background.get());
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
        let pasteboard = resolve_pasteboard_color(artboard_bg, &self.canvas_background.get());
        let multi = artboards.len() > 1;
        let layout = compute_artboard_layout(&artboards, proj.artboard_gap);
        let positions = layout.origins;
        let total_w = layout.bounds.width;
        let total_h = layout.bounds.height;

        #[cfg(feature = "profiler")]
        RENDER_NODE_COUNT.set(0);
        #[cfg(feature = "profiler")]
        let tree_start = Instant::now();

        let wrap_shell: Option<(usize, &Screen)> = if !screen.is_shell
            && !screen.is_overlay()
            && !screen.is_window()
            && screen.use_shell
        {
            proj.shell_screen_index().and_then(|si| {
                proj.screens
                    .get(si)
                    .filter(|sh| sh.has_route_outlet())
                    .map(|sh| (si, sh))
            })
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();

        let active_chrome = if let Some(win_chrome) = screen.presentation.window_chrome() {
            *win_chrome
        } else {
            proj.window_chrome
        };
        let traffic_light_inset = active_chrome
            .unified_titlebar
            .then(|| active_chrome.effective_traffic_light_inset());
        let is_transparent =
            proj.is_primary_window_transparent() || screen.presentation.is_transparent_window();

        let mut units = Vec::with_capacity(artboards.len());
        for (i, ab) in artboards.iter().enumerate() {
            let size_class = proj.breakpoints.classify(ab.width);
            let is_active = i == ab_idx;
            let raw_content = self.render_subtree_for_artboard(
                &screen.root,
                &*app_theme,
                true,
                size_class,
                i,
                is_active,
            );
            let content = if let Some((_, shell)) = wrap_shell {
                let shell_ctx = RenderContext {
                    artboard_idx: 1000 + i,
                    theme: &*app_theme,
                    tokens: &resolved_tokens,
                    theme_transition,
                    materials: &proj.materials,
                    components: &proj.components,
                    component_props: None,
                    keyboard_shortcuts: &proj.keyboard_shortcuts,
                    active_route_name: Some(screen.name.as_str()),
                    elevated_overlay_root: false,
                    scheme,
                    size_class,
                    font_scale: sim.font_scale(),
                    pseudolocalize: sim.pseudolocalize,
                    error_preview: None,
                    assets: &self.assets,
                    custom_widgets: Some(&self.custom_widgets),
                    #[cfg(not(target_arch = "wasm32"))]
                    project_dir: proj_dir.as_deref(),
                };
                render_shell_frame_around(&shell.root, raw_content, &shell_ctx)
            } else {
                raw_content
            };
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
                is_transparent,
                scheme == lumina::ColorScheme::Dark,
                pasteboard,
                theme_transition,
                wrap_shell.map(|(si, s)| (si, s.name.as_str())),
                screen.is_window(),
                traffic_light_inset,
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
        transparent_window: bool,
        dark_checker: bool,
        pasteboard: Color,
        theme_transition: lumina::Transition,
        shell_target: Option<(usize, &str)>,
        is_window_screen: bool,
        traffic_light_inset: Option<[f32; 2]>,
    ) -> View {
        let studio = ThemeContext::current_theme();
        let stc = studio.colors();
        let small = studio.text_style(TextTier::Caption);

        let raw_badge_color = match size_class {
            ResponsiveSizeClass::Compact => stc.warning,
            ResponsiveSizeClass::Regular => stc.primary,
            ResponsiveSizeClass::Expanded => stc.secondary,
        };
        let (badge_bg, badge_fg) = crate::theme::accent_pill(raw_badge_color, pasteboard, 0.16);
        let secondary_ink = lumina_ui::theme::accessible_ink(stc.text_secondary, pasteboard, 4.5);

        let header_text_color = if is_active && multi {
            crate::theme::accent_ink(stc.primary, pasteboard)
        } else {
            secondary_ink
        };

        let dim_text = format!(
            "{} \u{00D7} {}",
            ab.width.round() as i32,
            ab.height.round() as i32
        );
        let size_tip = format!(
            "Responsive size class: {} ({} px wide)",
            size_class.label(),
            ab.width.round() as i32
        );
        let size_badge = Tooltip::new(size_tip)
            .trigger(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(5.0))
                            .corner_radius(Radius::Px(3.0))
                            .background(badge_bg),
                    )
                    .child(
                        label(size_class.label())
                            .font_size((small.size - 1.0).max(9.0))
                            .color(badge_fg)
                            .weight(FontWeight::SemiBold)
                            .build(),
                    ),
            )
            .build()
            .no_shrink();

        let mut header_children = vec![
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
                .color(secondary_ink)
                .build(),
            size_badge,
        ];
        if is_window_screen {
            let (win_bg, win_fg) = crate::theme::accent_pill(stc.secondary, pasteboard, 0.16);
            header_children.push(
                Tooltip::new("Secondary desktop window screen")
                    .key(format!("artboard-window-badge-{ab_idx}"))
                    .trigger(
                        View::new()
                            .style(
                                Style::new()
                                    .padding_vh(Space::Px(1.0), Space::Px(5.0))
                                    .corner_radius(Radius::Px(3.0))
                                    .background(win_bg),
                            )
                            .child(
                                label("Window")
                                    .font_size((small.size - 1.0).max(9.0))
                                    .color(win_fg)
                                    .weight(FontWeight::SemiBold)
                                    .build(),
                            ),
                    )
                    .build()
                    .no_shrink(),
            );
        }
        if let Some((shell_idx, sh_name)) = shell_target {
            let (shell_bg, shell_fg) = crate::theme::accent_pill(stc.secondary, pasteboard, 0.16);
            let (shell_hover_bg, _) = crate::theme::accent_pill(stc.secondary, pasteboard, 0.28);
            header_children.push(
                Tooltip::new(format!(
                    "Wrapped in shared shell \u{201C}{sh_name}\u{201D} — click to edit shell"
                ))
                .key(format!("artboard-shell-badge-{ab_idx}"))
                .trigger(
                    View::new()
                        .key(format!("artboard-shell-badge-{ab_idx}"))
                        .role(Role::Button)
                        .label(format!("Edit shell screen {sh_name}"))
                        .style(
                            Style::new()
                                .padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .corner_radius(Radius::Px(3.0))
                                .background(shell_bg)
                                .cursor(CursorStyle::Pointer),
                        )
                        .hover_style(StyleOverride::new().background(shell_hover_bg))
                        .child(
                            label(format!("Shell: {sh_name}"))
                                .font_size((small.size - 1.0).max(9.0))
                                .color(shell_fg)
                                .weight(FontWeight::SemiBold)
                                .build(),
                        )
                        // Consume pointer-down so clicking the badge never initiates an artboard move drag.
                        .on_pointer_down(|_| EventResult::Consume)
                        .on_click_event(clone!(
                            [self.active_screen => active_screen_sig, self.selection => badge_sel],
                            move |_| {
                                active_screen_sig.set(shell_idx);
                                badge_sel.set(HashSet::new());
                                EventResult::Consume
                            }
                        )),
                )
                .build()
                .no_shrink(),
            );
        }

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
            .children(header_children)
            .on_pointer_down(clone!(
                [self.active_artboard => header_active_ab, self.selection => header_sel, self.artboard_move => header_move_down],
                move |e| {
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
                }
            ))
            .on_pointer_move(clone!(
                [self.artboard_move => header_move_move, self.zoom => header_zoom, self.project => header_project, self.undo => header_undo],
                move |e| {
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
                }
            ))
            .on_pointer_up(clone!([self.artboard_move => header_move_up], move |_| {
                if header_move_up.borrow_mut().take().is_some() {
                    EventResult::Consume
                } else {
                    EventResult::Propagate
                }
            }));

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

        let mut ab_style = Style::new()
            .width(ab.width)
            .height(ab.height)
            .background(if transparent_window {
                Color::TRANSPARENT
            } else {
                artboard_bg
            })
            .corner_radius(Radius::Px(if ab.show_bezel { 24.0 } else { 12.0 }))
            .border(border_width, border_color)
            .overflow(Overflow::Hidden)
            .column();
        if let Some(chain) = self.a11y_simulation.get().color_vision.to_filter_chain() {
            ab_style = ab_style.filter(chain);
        }
        let mut ab_children = Vec::with_capacity(
            1 + usize::from(transparent_window) + usize::from(traffic_light_inset.is_some()),
        );
        if transparent_window {
            ab_children.push(build_transparent_checkerboard(
                ab.width,
                ab.height,
                dark_checker,
            ));
        }
        ab_children.push(content);
        if let Some(inset) = traffic_light_inset {
            ab_children.push(build_traffic_light_clearance_guide(
                inset,
                dark_checker,
                is_active,
                ab_idx,
            ));
        }
        let artboard_frame = View::new()
            .key(artboard_key)
            .style(ab_style)
            .style_transition(theme_transition)
            .children(ab_children);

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

        View::new()
            .key(key)
            .style(style)
            .hover_style(StyleOverride::new().background(SELECTION_COLOR.with_alpha(0.28)))
            .on_pointer_down(clone!(
                [self.active_artboard => active_ab_down, self.artboard_resize => drag_down],
                move |e| {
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
                }
            ))
            .on_pointer_move(clone!(
                [
                    self.artboard_resize => drag_move,
                    self.project => project_move,
                    self.zoom => zoom_move,
                    self.undo => undo_move,
                    self.snap_guide_label => snap_move,
                    self.snap_artboard_resize => snap_enabled,
                ],
                move |e| {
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

                    let do_snap = snap_enabled.get_untracked();
                    let (new_w, new_h, guide_text) = {
                        let proj = project_move.get_untracked();
                        let (sw, w_snap) = if do_snap
                            && matches!(
                                drag.kind,
                                ArtboardResizeKind::Right | ArtboardResizeKind::Corner
                            ) {
                            proj.snap_artboard_width(raw_w, SNAP_THRESHOLD)
                        } else {
                            (raw_w, None)
                        };
                        let (sh, h_snap) = if do_snap
                            && matches!(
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
                }
            ))
            .on_pointer_up(clone!(
                [self.snap_guide_label => snap_up, self.artboard_resize => drag_up],
                move |_| {
                    snap_up.set(None);
                    if drag_up.borrow_mut().take().is_some() {
                        EventResult::Consume
                    } else {
                        EventResult::Propagate
                    }
                }
            ))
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
        let border_col = app_theme.colors().border;
        let root_owns_surface = crate::widget_render::node_supplies_own_surface(&screen.root);
        let root_owns_drawer_surface =
            crate::widget_render::node_supplies_full_height_surface(&screen.root);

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
                .on_click_event(clone!([self.selection => selection_for_scrim], move |_| {
                    selection_for_scrim.update(|s| s.clear());
                    EventResult::Consume
                })),
        );

        // 3. Editable overlay chrome positioned according to ScreenPresentation.
        let chrome = match &screen.presentation {
            ScreenPresentation::Modal {
                max_width,
                max_height,
            } => {
                // Mirror `lumina_ui::StandardResolver::resolve_presentation`:
                // optional caps clamp to the artboard; `None` gives the root
                // the full artboard bounds rather than inventing a hidden cap.
                let root_style = screen.root.effective_style(proj.breakpoints.classify(sw));
                let avail_w = max_width.map(|w| w.clamp(120.0, sw)).unwrap_or(sw);
                let avail_h = max_height.map(|h| h.clamp(80.0, sh)).unwrap_or(sh);
                let start_w = max_width.map(|w| w.clamp(120.0, sw)).unwrap_or_else(|| {
                    match root_style.width {
                        Some(lumina::Dimension::Px(px)) => px.clamp(120.0, sw),
                        _ => sw,
                    }
                });
                let card_h = max_height.map(|h| h.clamp(80.0, sh));
                let start_h = card_h.unwrap_or_else(|| (sh * 0.55).clamp(120.0, sh));

                let mut card_style = Style::new().column().max_width(avail_w).max_height(avail_h);
                if matches!(root_style.width, Some(lumina::Dimension::Percent(_))) {
                    card_style = card_style.width(avail_w);
                }
                if !root_owns_surface {
                    card_style = crate::widget_render::apply_overlay_surface(
                        card_style,
                        app_theme,
                        Some(12.0),
                    )
                    .overflow(Overflow::Hidden);
                }
                if let Some(h) = card_h {
                    card_style = card_style.height(h);
                } else if matches!(root_style.height, Some(lumina::Dimension::Percent(_))) {
                    card_style = card_style.height(avail_h);
                }

                let w_handle = self.build_overlay_resize_handle(
                    "overlay-resize-modal-w",
                    OverlayResizeKind::ModalWidth,
                    screen_idx,
                    start_w,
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

                let sheet_style = crate::widget_render::apply_overlay_surface(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top((sh - sheet_h).max(0.0))
                        .width(sw)
                        .height(sheet_h)
                        .z_index(OVERLAY_CHROME_Z)
                        .column()
                        .corner_radii([
                            Radius::Px(14.0),
                            Radius::Px(14.0),
                            Radius::None,
                            Radius::None,
                        ])
                        .overflow(Overflow::Hidden),
                    app_theme,
                    None,
                );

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
                let mut drawer_style = Style::new()
                    .absolute()
                    .left(x)
                    .top(y)
                    .width(w)
                    .height(h)
                    .z_index(OVERLAY_CHROME_Z)
                    .column()
                    .overflow(Overflow::Hidden);
                if !root_owns_drawer_surface {
                    drawer_style =
                        crate::widget_render::apply_overlay_surface(drawer_style, app_theme, None);
                }
                View::new()
                    .key("overlay-chrome")
                    .style(drawer_style)
                    .children(vec![overlay_content, handle])
            }

            ScreenPresentation::Fullscreen
            | ScreenPresentation::Replace
            | ScreenPresentation::Window { .. } => View::new()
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

        View::new()
            .key(key)
            .style(handle_style)
            .hover_style(StyleOverride::new().background(SELECTION_COLOR.with_alpha(0.18)))
            .child(indicator)
            .on_pointer_down(clone!([self.overlay_resize => drag_state], move |e| {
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
            }))
            .on_pointer_move(clone!(
                [self.overlay_resize => drag_move, self.project => project_move, self.zoom => zoom_move, self.undo => undo_move],
                move |e| {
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
                }
            ))
            .on_pointer_up(clone!([self.overlay_resize => drag_up], move |_| {
                if drag_up.borrow_mut().take().is_some() {
                    EventResult::Consume
                } else {
                    EventResult::Propagate
                }
            }))
    }
}

// =============================================================================
// Canvas Chrome Helpers
// =============================================================================

/// Subtle bounded-node checkerboard rendered behind artboard content when
/// `Project::transparent_window` is enabled so translucent fills and glass
/// surfaces read visually on Canvas and Live Preview.
#[inline(never)]
pub(crate) fn build_transparent_checkerboard(width: f32, height: f32, dark: bool) -> View {
    let w = width.max(1.0);
    let h = height.max(1.0);
    let cell = (w.max(h) / 32.0).clamp(16.0, 32.0);
    let cols = (w / cell).ceil().clamp(1.0, 36.0) as usize;
    let rows = (h / cell).ceil().clamp(1.0, 36.0) as usize;
    let (base, alt) = if dark {
        (Color::hex(0x262830), Color::hex(0x1C1E24))
    } else {
        (Color::hex(0xFFFFFF), Color::hex(0xE5E7EC))
    };
    let mut tiles = Vec::with_capacity(cols * rows / 2 + 1);
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                tiles.push(
                    View::new().style(
                        Style::new()
                            .absolute()
                            .left(c as f32 * cell)
                            .top(r as f32 * cell)
                            .width(cell)
                            .height(cell)
                            .background(alt)
                            .pointer_events_none(),
                    ),
                );
            }
        }
    }
    View::new()
        .key("transparent-checkerboard")
        .style(
            Style::new()
                .absolute()
                .left(0.0)
                .top(0.0)
                .width(w)
                .height(h)
                .background(base)
                .overflow(Overflow::Hidden)
                .pointer_events_none(),
        )
        .children(tiles)
}

/// Subtle, non-interactive clearance guide rendered on the top-left of an
/// artboard when `WindowChrome::unified_titlebar` is active so designers can
/// spot toolbar or header overlap with native desktop window controls.
#[inline(never)]
pub(crate) fn build_traffic_light_clearance_guide(
    inset: [f32; 2],
    dark: bool,
    is_active: bool,
    ab_idx: usize,
) -> View {
    const DOT_SIZE: f32 = 12.0;
    const DOT_GAP: f32 = 8.0;
    const PAD: f32 = 4.0;
    let x = inset[0].max(0.0);
    let y = inset[1].max(0.0);
    let box_x = (x - PAD).max(0.0);
    let box_y = (y - PAD).max(0.0);
    let pad_left = x - box_x;
    let pad_top = y - box_y;
    let dots_w = DOT_SIZE * 3.0 + DOT_GAP * 2.0;
    let box_w = pad_left + dots_w + PAD;
    let box_h = pad_top + DOT_SIZE + PAD;

    let (outline_bg, outline_border, dot_border) = if dark {
        (
            Color::hex(0xFFFFFF).with_alpha(0.06),
            Color::hex(0xFFFFFF).with_alpha(0.24),
            Color::hex(0x000000).with_alpha(0.28),
        )
    } else {
        (
            Color::hex(0x000000).with_alpha(0.04),
            Color::hex(0x000000).with_alpha(0.18),
            Color::hex(0x000000).with_alpha(0.14),
        )
    };
    let dot_colors = [
        Color::hex(0xFF5F56).with_alpha(0.62),
        Color::hex(0xFFBD2E).with_alpha(0.62),
        Color::hex(0x27C93F).with_alpha(0.62),
    ];
    let dots: Vec<View> = dot_colors
        .into_iter()
        .map(|fill| {
            View::new().style(
                Style::new()
                    .size(DOT_SIZE, DOT_SIZE)
                    .corner_radius(Radius::Full)
                    .background(fill)
                    .border(1.0, dot_border)
                    .flex_shrink(0.0)
                    .pointer_events_none(),
            )
        })
        .collect();

    let key = if is_active {
        "traffic-light-clearance-guide".to_string()
    } else {
        format!("traffic-light-clearance-guide-{ab_idx}")
    };
    View::new()
        .key(key)
        .style(
            Style::new()
                .absolute()
                .left(box_x)
                .top(box_y)
                .width(box_w)
                .height(box_h)
                .padding_edges(
                    Space::Px(pad_top),
                    Space::Px(PAD),
                    Space::Px(PAD),
                    Space::Px(pad_left),
                )
                .row()
                .align(AlignItems::Center)
                .gap(Space::Px(DOT_GAP))
                .corner_radius(Radius::Px(8.0))
                .background(outline_bg)
                .border(1.0, outline_border)
                .z_index(10.0)
                .pointer_events_none(),
        )
        .children(dots)
}

#[inline(never)]
pub(super) fn build_artboard(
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
                .column(),
        )
        .child(content)
}

#[inline(never)]
pub(super) fn build_canvas_surface_units(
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
