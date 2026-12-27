//! Visual Screen Flow View (`WorkspaceMode::Flow`).
//!
//! Projects the project's screens and `EventAction::NavigateTo` bindings onto a
//! pannable, zoomable directed graph alongside a focused Flow Inspector so users
//! can see every screen-to-screen transition at once, rearrange cards, edit
//! target/mode/transition settings, jump straight to trigger widgets, or launch
//! Live Preview on a screen or specific transition edge.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;

use lumina::{
    AlignItems, CapStyle, Color, CursorStyle, EventResult, FontWeight, JustifyContent, Overflow,
    PointerEvent, Role, Shape, Signal, StrokePattern, Style, StyleOverride, View, clone,
};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, MenuEntry, SelectOption, icon, icon_button, menu, menu_item,
    menu_separator, scroll_view, select_items_with_state, select_option, with_control_size,
};
use lumina_ui::{Radius, ScrollController, ScrollState, StateStore};

use crate::description::{
    EventAction, NavEdge, NavMode, NavTransitionKind, Project, Screen, WidgetNode,
};
use crate::undo::UndoStack;

// =============================================================================
// Geometry Constants
// =============================================================================

const CARD_W: f32 = 220.0;
const CARD_H: f32 = 148.0;
const COL_GAP: f32 = 150.0;
const ROW_GAP: f32 = 56.0;
const ORIGIN_X: f32 = 64.0;
const ORIGIN_Y: f32 = 64.0;
const INSPECTOR_W: f32 = 288.0;
const TOOLBAR_H: f32 = 40.0;
const MIN_ZOOM: f32 = 0.35;
const MAX_ZOOM: f32 = 2.0;
const PARALLEL_FAN_STEP: f32 = 28.0;
const DRAG_COMMIT_THRESHOLD: f32 = 3.0;

// =============================================================================
// Selection & Actions
// =============================================================================

/// Currently selected item in the Flow graph view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FlowSelection {
    #[default]
    None,
    Screen(usize),
    Edge {
        source_screen_idx: usize,
        source_node_id: String,
        event_name: String,
    },
}

/// Target element for the Flow workspace context menu.
#[derive(Debug, Clone, PartialEq)]
enum FlowCtxTarget {
    /// Empty flow canvas — stores world coordinates for "Add Screen Here".
    Canvas([f32; 2]),
    /// Screen card at index.
    Screen(usize),
    /// Directed navigation edge (from midpoint pill or inspector edge list).
    Edge {
        source_screen_idx: usize,
        source_node_id: String,
        event_name: String,
    },
}

/// Workspace-owned callbacks invoked by Flow View controls.
#[derive(Clone)]
pub struct FlowActions {
    /// Switch to `WorkspaceMode::Screens` focused on the given screen index.
    pub edit_screen: Rc<dyn Fn(usize)>,
    /// Switch to `WorkspaceMode::Screens`, activate screen, and select node.
    pub jump_to_widget: Rc<dyn Fn(usize, String)>,
    /// Append a new screen to the project (undoable).
    pub add_screen: Rc<dyn Fn()>,
    /// Append a new screen placed at the given world position in Flow view.
    pub add_screen_at: Rc<dyn Fn([f32; 2])>,
    /// Duplicate the screen at the given index (undoable).
    pub duplicate_screen: Rc<dyn Fn(usize)>,
    /// Delete the screen at the given index (undoable; refused if last screen).
    pub delete_screen: Rc<dyn Fn(usize)>,
    /// Mark the screen at the given index as the project's start screen.
    pub set_start_screen: Rc<dyn Fn(usize)>,
    /// Launch Live Preview starting at the given screen index.
    pub preview_screen: Rc<dyn Fn(usize)>,
    /// Launch Live Preview at `source_idx` and play the transition to `target_idx`.
    pub preview_edge: Rc<dyn Fn(usize, usize, NavMode, NavTransitionKind)>,
}

// =============================================================================
// Internal Drag & Dropdown Cache State
// =============================================================================

#[derive(Clone, Copy)]
struct CardDrag {
    screen_idx: usize,
    start_pointer: (f32, f32),
    start_world: [f32; 2],
    current_world: [f32; 2],
    moved: bool,
}

#[derive(Clone, Copy)]
struct PanDrag {
    start_pointer: (f32, f32),
    start_pan: (f32, f32),
}

// =============================================================================
// FlowViewState
// =============================================================================

/// Reactive state for the visual Screen Flow workspace view.
#[derive(Clone)]
pub struct FlowViewState {
    pub project: Signal<Project>,
    pub active_screen: Signal<usize>,
    pub undo: Rc<RefCell<UndoStack>>,
    pub selection: Signal<FlowSelection>,
    pub pan: Signal<(f32, f32)>,
    pub zoom: Signal<f32>,
    /// Live preview override while dragging a card (avoids flooding UndoStack).
    drag_preview: Signal<Option<(usize, [f32; 2])>>,
    dragging_card: Rc<RefCell<Option<CardDrag>>>,
    panning: Rc<RefCell<Option<PanDrag>>>,
    last_click: Rc<RefCell<Option<(usize, web_time::Instant)>>>,
    inspector_scroll: ScrollController,
    cache: StateStore,
    ctx_visible: Signal<bool>,
    ctx_position: Signal<(f32, f32)>,
    ctx_target: Signal<Option<FlowCtxTarget>>,
}

impl FlowViewState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        undo: Rc<RefCell<UndoStack>>,
    ) -> Self {
        Self {
            project,
            active_screen,
            undo,
            selection: Signal::new(FlowSelection::None),
            pan: Signal::new((24.0, 24.0)),
            zoom: Signal::new(1.0),
            drag_preview: Signal::new(None),
            dragging_card: Rc::new(RefCell::new(None)),
            panning: Rc::new(RefCell::new(None)),
            last_click: Rc::new(RefCell::new(None)),
            inspector_scroll: ScrollController::new(0.0, 0.0).key_prefix("flow-inspector"),
            cache: StateStore::new(),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
        }
    }

    /// Dismisses any open Flow workspace context menu.
    pub fn dismiss_context_menu(&self) {
        self.ctx_visible.set(false);
    }

    pub fn reset_for_project(&self) {
        self.selection.set(FlowSelection::None);
        self.pan.set((24.0, 24.0));
        self.zoom.set(1.0);
        self.drag_preview.set(None);
        self.ctx_visible.set(false);
        self.ctx_target.set(None);
        *self.dragging_card.borrow_mut() = None;
        *self.panning.borrow_mut() = None;
        self.inspector_scroll
            .scroll_signal()
            .set(ScrollState::new());
    }

    fn update_project<F: FnOnce(&mut Project)>(&self, f: F) {
        let before = self.project.get_untracked();
        self.undo.borrow_mut().push(before);
        self.project.update(f);
    }

    pub fn zoom_in(&self) {
        let z = (self.zoom.get_untracked() * 1.15).clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom.set(z);
    }

    pub fn zoom_out(&self) {
        let z = (self.zoom.get_untracked() / 1.15).clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom.set(z);
    }

    pub fn zoom_to_100(&self) {
        self.zoom.set(1.0);
    }

    pub fn handle_escape(&self) {
        if self.ctx_visible.get_untracked() {
            self.ctx_visible.set(false);
        } else if self.selection.get_untracked() != FlowSelection::None {
            self.selection.set(FlowSelection::None);
        }
    }

    /// Removes the currently selected navigation edge binding, if any.
    pub fn delete_selected_edge(&self) -> bool {
        let FlowSelection::Edge {
            source_screen_idx,
            source_node_id,
            event_name,
        } = self.selection.get_untracked()
        else {
            return false;
        };
        self.update_project(move |p| {
            if let Some(scr) = p.screens.get_mut(source_screen_idx)
                && let Some(node) = scr.root.find_node_mut(&source_node_id)
            {
                node.events.remove(&event_name);
            }
        });
        self.selection.set(FlowSelection::None);
        true
    }

    pub fn fit_view(&self) {
        let proj = self.project.get_untracked();
        let edges = proj.nav_edges();
        let positions = compute_card_positions(&proj, &edges);
        if positions.is_empty() {
            self.zoom.set(1.0);
            self.pan.set((24.0, 24.0));
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for pos in &positions {
            min_x = min_x.min(pos[0]);
            min_y = min_y.min(pos[1]);
            max_x = max_x.max(pos[0] + CARD_W);
            max_y = max_y.max(pos[1] + CARD_H);
        }
        let content_w = (max_x - min_x).max(CARD_W);
        let content_h = (max_y - min_y).max(CARD_H);
        // Fit comfortably inside a typical desktop flow canvas area with margin.
        let target_w = 780.0;
        let target_h = 520.0;
        let pad = 32.0;
        let zx = (target_w - pad * 2.0) / content_w;
        let zy = (target_h - pad * 2.0) / content_h;
        let zoom = zx.min(zy).clamp(MIN_ZOOM, 1.0);
        let pan_x = (pad - min_x * zoom).max(pad);
        let pan_y = (pad - min_y * zoom).max(pad);
        self.zoom.set(zoom);
        self.pan.set((pan_x, pan_y));
    }

    fn reset_layout(&self) {
        let has_manual = self
            .project
            .get_untracked()
            .screens
            .iter()
            .any(|s| s.flow_position.is_some());
        if has_manual {
            self.update_project(|proj| {
                for s in &mut proj.screens {
                    s.flow_position = None;
                }
            });
        }
        self.fit_view();
    }

    /// Builds the full-width Flow View: sub-toolbar + (pannable graph | 1px divider | Flow Inspector).
    pub fn build(&self, actions: &FlowActions) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let proj = self.project.get();
        let selection = self.selection.get();
        let pan = self.pan.get();
        let zoom = self.zoom.get();
        let drag_preview = self.drag_preview.get();

        let edges = proj.nav_edges();
        let mut positions = compute_card_positions(&proj, &edges);
        if let Some((drag_idx, pos)) = drag_preview
            && let Some(slot) = positions.get_mut(drag_idx)
        {
            *slot = pos;
        }

        let top_bar = self.build_top_bar(&proj, &edges, zoom, actions, &*theme);
        let canvas = self.build_graph_canvas(
            &proj, &edges, &positions, &selection, pan, zoom, actions, &*theme,
        );
        let inspector = self.build_flow_inspector(&proj, &edges, &selection, actions, &*theme);

        let body = View::new()
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(tc.background),
            )
            .children(vec![
                canvas,
                View::new().key("flow-v-sep").style(
                    Style::new()
                        .width(1.0)
                        .height_percent(100.0)
                        .flex_shrink(0.0)
                        .background(tc.border),
                ),
                inspector,
            ]);

        let ctx_registration = self.build_context_menu_registration(actions.clone());

        View::new()
            .key("flow-view-root")
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(tc.background),
            )
            .user_data(ctx_registration)
            .children(vec![
                top_bar,
                View::new().key("flow-h-sep").style(
                    Style::new()
                        .width_percent(100.0)
                        .height(1.0)
                        .flex_shrink(0.0)
                        .background(tc.border),
                ),
                body,
            ])
    }

    fn build_context_menu_registration(&self, actions: FlowActions) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = Rc::new(clone!([self => st], move || {
            st.build_context_menu_content(&actions)
        }));
        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.ctx_visible.clone(),
            self.ctx_position.clone(),
            content,
        ))
    }

    fn build_context_menu_content(&self, actions: &FlowActions) -> View {
        let close_signal = self.ctx_visible.clone();
        let target = self.ctx_target.get_untracked();
        let proj = self.project.get_untracked();

        let items: Vec<MenuEntry> = match target {
            Some(FlowCtxTarget::Screen(idx)) => {
                if let Some(screen) = proj.screens.get(idx) {
                    let is_start = screen.is_start;
                    let is_overlay = screen.is_overlay();
                    let is_window = screen.is_window();
                    let has_manual_pos = screen.flow_position.is_some();
                    let is_only = proj.screens.len() <= 1;

                    vec![
                        menu_item("Edit Screen")
                            .action(clone!([actions.edit_screen => edit], move || edit(idx)))
                            .into(),
                        menu_item("Preview Here")
                            .action(clone!([actions.preview_screen => preview], move || {
                                preview(idx)
                            }))
                            .into(),
                        menu_separator(),
                        menu_item("Set as Start Screen")
                            .disabled(is_start || is_overlay || is_window)
                            .action(clone!([actions.set_start_screen => set_start], move || {
                                set_start(idx)
                            }))
                            .into(),
                        menu_item("Duplicate")
                            .action(clone!([actions.duplicate_screen => dup], move || dup(idx)))
                            .into(),
                        menu_item("Reset Card Position")
                            .disabled(!has_manual_pos)
                            .action(clone!([self => st], move || {
                                st.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(idx) {
                                        s.flow_position = None;
                                    }
                                });
                            }))
                            .into(),
                        menu_separator(),
                        menu_item("Delete")
                            .disabled(is_only)
                            .action(clone!([actions.delete_screen => del, self => st], move || {
                                del(idx);
                                st.selection.set(FlowSelection::None);
                            }))
                            .into(),
                    ]
                } else {
                    self.build_canvas_context_menu_items(None, actions)
                }
            }
            Some(FlowCtxTarget::Edge {
                source_screen_idx,
                source_node_id,
                event_name,
            }) => {
                let edges = proj.nav_edges();
                if let Some(edge) = edges.iter().find(|e| {
                    e.source_screen_idx == source_screen_idx
                        && e.source_node_id == source_node_id
                        && e.event_name == event_name
                }) {
                    let src_idx = edge.source_screen_idx;
                    let node_id = edge.source_node_id.clone();
                    let ev_name = edge.event_name.clone();
                    let current_target = edge.target_screen_name.clone();
                    let current_mode = edge.mode;
                    let current_tr = edge.transition_override;

                    let preview_item = if let Some(target_idx) = edge.target_screen_idx {
                        let eff_tr = edge.effective_transition;
                        menu_item("Preview Transition")
                            .action(clone!([actions.preview_edge => preview_edge], move || {
                                preview_edge(src_idx, target_idx, current_mode, eff_tr)
                            }))
                            .into()
                    } else {
                        menu_item("Preview Transition").disabled(true).into()
                    };

                    // Mode submenu
                    let make_mode_item = |lbl: &str, nav_mode: NavMode| -> MenuEntry {
                        menu_item(lbl)
                            .checked(current_mode == nav_mode)
                            .action(clone!(
                                [
                                    self => st,
                                    current_target => target_name,
                                    node_id => id,
                                    ev_name => ev,
                                ],
                                move || {
                                    st.update_project(clone!(
                                        [target_name, id, ev],
                                        move |p| {
                                            if let Some(scr) = p.screens.get_mut(src_idx)
                                                && let Some(node) = scr.root.find_node_mut(&id)
                                            {
                                                node.events.insert(
                                                    ev,
                                                    EventAction::navigate_to_configured(
                                                        &target_name,
                                                        nav_mode,
                                                        current_tr,
                                                    ),
                                                );
                                            }
                                        }
                                    ));
                                }
                            ))
                            .into()
                    };
                    let mode_entries = vec![
                        make_mode_item("Push (keep history)", NavMode::Push),
                        make_mode_item("Replace (swap)", NavMode::Replace),
                        make_mode_item("Reset (clear history)", NavMode::Reset),
                    ];

                    // Transition submenu
                    let make_tr_item =
                        |lbl: String, tr_ov: Option<NavTransitionKind>| -> MenuEntry {
                            menu_item(lbl)
                                .checked(current_tr == tr_ov)
                                .action(clone!(
                                    [
                                        self => st,
                                        current_target => target_name,
                                        node_id => id,
                                        ev_name => ev,
                                    ],
                                    move || {
                                        st.update_project(clone!(
                                            [target_name, id, ev],
                                            move |p| {
                                                if let Some(scr) = p.screens.get_mut(src_idx)
                                                    && let Some(node) = scr.root.find_node_mut(&id)
                                                {
                                                    node.events.insert(
                                                        ev,
                                                        EventAction::navigate_to_configured(
                                                            &target_name,
                                                            current_mode,
                                                            tr_ov,
                                                        ),
                                                    );
                                                }
                                            }
                                        ));
                                    }
                                ))
                                .into()
                        };
                    let tr_entries = vec![
                        make_tr_item(
                            format!(
                                "Project default ({})",
                                proj.default_transition.short_label()
                            ),
                            None,
                        ),
                        make_tr_item(
                            NavTransitionKind::SlidePush.label().to_string(),
                            Some(NavTransitionKind::SlidePush),
                        ),
                        make_tr_item(
                            NavTransitionKind::Fade.label().to_string(),
                            Some(NavTransitionKind::Fade),
                        ),
                        make_tr_item(
                            NavTransitionKind::None.label().to_string(),
                            Some(NavTransitionKind::None),
                        ),
                    ];

                    // Retarget Screen submenu
                    let retarget_entries: Vec<MenuEntry> = proj
                        .screens
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            menu_item(&s.name)
                                .checked(edge.target_screen_idx == Some(i))
                                .action(clone!(
                                    [self => st, s.name => new_target, node_id => id, ev_name => ev],
                                    move || {
                                        st.update_project(clone!(
                                            [new_target, id, ev],
                                            move |p| {
                                                if let Some(scr) = p.screens.get_mut(src_idx)
                                                    && let Some(node) = scr.root.find_node_mut(&id)
                                                {
                                                    node.events.insert(
                                                        ev,
                                                        EventAction::navigate_to_configured(
                                                            &new_target,
                                                            current_mode,
                                                            current_tr,
                                                        ),
                                                    );
                                                }
                                            }
                                        ));
                                    }
                                ))
                                .into()
                        })
                        .collect();

                    vec![
                        preview_item,
                        menu_item("Jump to Trigger Widget")
                            .action(clone!(
                                [actions.jump_to_widget => jump, node_id => jump_id],
                                move || jump(src_idx, jump_id.clone())
                            ))
                            .into(),
                        menu_separator(),
                        menu_item("Mode").submenu(mode_entries).into(),
                        menu_item("Transition").submenu(tr_entries).into(),
                        menu_item("Retarget Screen")
                            .submenu(retarget_entries)
                            .into(),
                        menu_separator(),
                        menu_item("Remove Binding")
                            .action(clone!([self => st], move || {
                                st.update_project(clone!([node_id => id, ev_name => ev], move |p| {
                                    if let Some(scr) = p.screens.get_mut(src_idx)
                                        && let Some(node) = scr.root.find_node_mut(&id)
                                    {
                                        node.events.remove(&ev);
                                    }
                                }));
                                st.selection.set(FlowSelection::None);
                            }))
                            .into(),
                    ]
                } else {
                    self.build_canvas_context_menu_items(None, actions)
                }
            }
            Some(FlowCtxTarget::Canvas(world_pos)) => {
                self.build_canvas_context_menu_items(Some(world_pos), actions)
            }
            None => self.build_canvas_context_menu_items(None, actions),
        };

        menu(items).close_signal(&close_signal).build()
    }

    fn build_canvas_context_menu_items(
        &self,
        world_pos: Option<[f32; 2]>,
        actions: &FlowActions,
    ) -> Vec<MenuEntry> {
        let add_item = if let Some(pos) = world_pos {
            menu_item("Add Screen Here")
                .action(clone!([actions.add_screen_at => add_at], move || {
                    add_at(pos)
                }))
                .into()
        } else {
            menu_item("Add Screen")
                .action(clone!([actions.add_screen => add], move || add()))
                .into()
        };
        vec![
            add_item,
            menu_separator(),
            menu_item("Fit View")
                .action(clone!([self => st], move || st.fit_view()))
                .into(),
            menu_item("Reset Layout")
                .action(clone!([self => st], move || st.reset_layout()))
                .into(),
        ]
    }

    fn build_top_bar(
        &self,
        proj: &Project,
        edges: &[NavEdge],
        zoom: f32,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_top_bar_inner(proj, edges, zoom, actions, theme)
        })
    }

    fn build_top_bar_inner(
        &self,
        proj: &Project,
        edges: &[NavEdge],
        zoom: f32,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        let tc = theme.colors();
        let broken = edges
            .iter()
            .filter(|e| e.target_screen_idx.is_none())
            .count();

        let summary_text = if broken > 0 {
            format!(
                "{} screen{} \u{00B7} {} transition{} \u{00B7} {} broken",
                proj.screens.len(),
                if proj.screens.len() == 1 { "" } else { "s" },
                edges.len(),
                if edges.len() == 1 { "" } else { "s" },
                broken
            )
        } else {
            format!(
                "{} screen{} \u{00B7} {} transition{} \u{00B7} Transition: {}",
                proj.screens.len(),
                if proj.screens.len() == 1 { "" } else { "s" },
                edges.len(),
                if edges.len() == 1 { "" } else { "s" },
                proj.default_transition.short_label(),
            )
        };

        let wi = WidgetIcons::builtin();
        let bar_items: Vec<View> = vec![
            label("Screen Flow")
                .typography(theme.text_style(TextTier::Body))
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
            label(summary_text)
                .caption()
                .color(if broken > 0 {
                    tc.error
                } else {
                    tc.text_secondary
                })
                .build(),
            spacer().into(),
            Tooltip::new("Zoom out flow graph")
                .trigger(
                    icon_button(wi.minus, "Zoom out flow graph")
                        .size(14.0)
                        .color(tc.text_secondary)
                        .on_click(clone!([self => st], move || st.zoom_out()))
                        .build(),
                )
                .build()
                .no_shrink(),
            Tooltip::new("Current flow graph zoom level")
                .trigger(
                    label(format!("{}%", (zoom * 100.0).round() as i32))
                        .caption()
                        .build(),
                )
                .build()
                .no_shrink(),
            Tooltip::new("Zoom in flow graph")
                .trigger(
                    icon_button(wi.plus, "Zoom in flow graph")
                        .size(14.0)
                        .color(tc.text_secondary)
                        .on_click(clone!([self => st], move || st.zoom_in()))
                        .build(),
                )
                .build()
                .no_shrink(),
            Tooltip::new("Fit all screens in view")
                .trigger(
                    widgets::button("Fit")
                        .variant(ButtonVariant::Ghost)
                        .on_click(clone!([self => st], move || st.fit_view()))
                        .build(),
                )
                .build()
                .no_shrink(),
            Tooltip::new("Clear manual card positions and auto-arrange graph")
                .trigger(
                    widgets::button("Reset Layout")
                        .variant(ButtonVariant::Ghost)
                        .on_click(clone!([self => st], move || st.reset_layout()))
                        .build(),
                )
                .build()
                .no_shrink(),
            Tooltip::new("Add a new screen to the project")
                .trigger(
                    widgets::button("Screen")
                        .icon(wi.plus)
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!([actions.add_screen => add], move || add()))
                        .build(),
                )
                .build()
                .no_shrink(),
        ];

        View::new()
            .key("flow-top-bar")
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .height(TOOLBAR_H)
                    .flex_shrink(0.0)
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_vh(Space::Px(0.0), Space::Px(12.0))
                    .background(tc.surface),
            )
            .children(bar_items)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_graph_canvas(
        &self,
        proj: &Project,
        edges: &[NavEdge],
        positions: &[[f32; 2]],
        selection: &FlowSelection,
        pan: (f32, f32),
        zoom: f32,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        let tc = theme.colors();
        let mut world_children: Vec<View> = Vec::new();

        // Count parallel edges per unordered screen pair so forward and reverse
        // connectors between the same two screens fan apart without overlapping.
        let pair_key = |src: usize, dst: Option<usize>| match dst {
            Some(t) => (src.min(t), Some(src.max(t))),
            None => (src, None),
        };
        let mut pair_totals: HashMap<(usize, Option<usize>), usize> = HashMap::new();
        for edge in edges {
            *pair_totals
                .entry(pair_key(edge.source_screen_idx, edge.target_screen_idx))
                .or_insert(0) += 1;
        }
        let mut pair_seen: HashMap<(usize, Option<usize>), usize> = HashMap::new();

        // Track placed edge pill rects `(cx, cy, w, h)` to avoid route pill collisions.
        let mut placed_pills: Vec<(f32, f32, f32, f32)> = Vec::with_capacity(edges.len() + 4);

        // 1. Edges layer (lines, arrowheads, clickable midpoint pills).
        for edge in edges {
            let key = pair_key(edge.source_screen_idx, edge.target_screen_idx);
            let total = pair_totals.get(&key).copied().unwrap_or(1);
            let slot = pair_seen.entry(key).or_insert(0);
            let index_in_pair = *slot;
            *slot += 1;

            let is_selected = matches!(
                selection,
                FlowSelection::Edge {
                    source_screen_idx,
                    source_node_id,
                    event_name,
                } if *source_screen_idx == edge.source_screen_idx
                    && *source_node_id == edge.source_node_id
                    && *event_name == edge.event_name
            );

            let Some(&src_pos) = positions.get(edge.source_screen_idx) else {
                continue;
            };
            let target_pos = edge
                .target_screen_idx
                .and_then(|idx| positions.get(idx).copied());
            let target_is_window = edge
                .target_screen_idx
                .and_then(|idx| proj.screens.get(idx))
                .is_some_and(Screen::is_window);

            let edge_views = self.build_edge_views(
                edge,
                src_pos,
                target_pos,
                target_is_window,
                index_in_pair,
                total,
                pan,
                zoom,
                is_selected,
                &mut placed_pills,
                theme,
            );
            world_children.extend(edge_views);
        }

        // 1b. PresentOverlay edges (dashed accent connectors).
        let overlay_refs = proj.overlay_refs();
        for oref in &overlay_refs {
            let Some(&src_pos) = positions.get(oref.source_screen_idx) else {
                continue;
            };
            let target_pos = oref
                .target_screen_idx
                .and_then(|idx| positions.get(idx).copied());
            let is_broken = target_pos.is_none();
            let line_color = if is_broken {
                tc.error
            } else {
                tc.secondary.with_alpha(0.75)
            };
            let (p0, p1, raw_mid) = if let Some(dst_pos) = target_pos {
                let (s0, s1) = screen_edge_anchors(src_pos, dst_pos, 18.0, pan, zoom);
                (s0, s1, ((s0.0 + s1.0) * 0.5, (s0.1 + s1.1) * 0.5))
            } else {
                let card_w = (CARD_W * zoom).max(120.0);
                let card_h = (CARD_H * zoom).max(88.0);
                let s0 = (
                    src_pos[0] * zoom + pan.0 + card_w,
                    src_pos[1] * zoom + pan.1 + card_h * 0.5 + 18.0 * zoom,
                );
                let s1 = (s0.0 + 96.0 * zoom, s0.1);
                (s0, s1, s1)
            };
            world_children.push(line_segment_view(p0, p1, 1.75, line_color, true));
            world_children.push(arrowhead_view(p0, p1, line_color));
            let pill_text = if is_broken {
                format!("Missing: {}", oref.target_screen_name)
            } else {
                oref.effective_presentation
                    .short_badge()
                    .unwrap_or("Overlay")
                    .to_string()
            };
            let mid = resolve_pill_collision(raw_mid, &pill_text, &mut placed_pills);
            let pill_badge = View::new()
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(6.0))
                        .corner_radius(Radius::Px(8.0))
                        .background(if is_broken {
                            tc.error.with_alpha(0.18)
                        } else {
                            tc.secondary.with_alpha(0.14)
                        })
                        .border(1.0, line_color),
                )
                .child(
                    label(pill_text)
                        .tier(TextTier::Footnote)
                        .color(if is_broken { tc.error } else { tc.secondary })
                        .build(),
                );
            world_children.push(
                View::new()
                    .style(
                        Style::new()
                            .absolute()
                            .left(mid.0 - 160.0)
                            .top(mid.1 - 11.0)
                            .width(320.0)
                            .row()
                            .justify(JustifyContent::Center)
                            .pointer_events_none(),
                    )
                    .child(pill_badge),
            );
        }

        // 2. Screen cards layer (on top of lines so connectors terminate cleanly at card edges).
        for (idx, screen) in proj.screens.iter().enumerate() {
            let Some(&pos) = positions.get(idx) else {
                continue;
            };
            let is_selected = matches!(selection, FlowSelection::Screen(i) if *i == idx);
            let outgoing = edges.iter().filter(|e| e.source_screen_idx == idx).count()
                + overlay_refs
                    .iter()
                    .filter(|r| r.source_screen_idx == idx)
                    .count();
            let incoming = edges
                .iter()
                .filter(|e| e.target_screen_idx == Some(idx))
                .count()
                + overlay_refs
                    .iter()
                    .filter(|r| r.target_screen_idx == Some(idx))
                    .count();
            world_children.push(self.build_screen_card(
                idx,
                screen,
                pos,
                outgoing,
                incoming,
                pan,
                zoom,
                is_selected,
                actions,
                theme,
            ));
        }

        // Empty-canvas hint if no navigation or overlay edges exist yet.
        if edges.is_empty() && overlay_refs.is_empty() {
            world_children.push(
                View::new()
                    .style(
                        Style::new()
                            .absolute()
                            .left(24.0)
                            .bottom(20.0)
                            .padding_vh(Space::Px(8.0), Space::Px(12.0))
                            .corner_radius(Radius::Px(6.0))
                            .background(tc.surface.with_alpha(0.92))
                            .border(1.0, tc.border)
                            .pointer_events_none(),
                    )
                    .child(
                        label(
                            "No screen transitions yet \u{2014} select a widget in Screens mode and add a Navigate to Screen or Present Overlay event.",
                        )
                        .typography(theme.text_style(TextTier::Caption))
                        .color(tc.text_secondary)
                        .build(),
                    ),
            );
        }

        View::new()
            .key("flow-canvas")
            .style(
                Style::new()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .height_percent(100.0)
                    .overflow(Overflow::Hidden)
                    .background(tc.background)
                    .cursor(CursorStyle::Grab),
            )
            .role(Role::Group)
            .label("Screen flow canvas")
            .on_pointer_down(clone!([self => st], move |e: &PointerEvent| {
                if e.button != 0 {
                    return EventResult::Propagate;
                }
                st.selection.set(FlowSelection::None);
                let start_pan = st.pan.get_untracked();
                *st.panning.borrow_mut() = Some(PanDrag {
                    start_pointer: (e.x, e.y),
                    start_pan,
                });
                EventResult::ConsumeAndCapture
            }))
            .on_pointer_move(clone!([self => st], move |e: &PointerEvent| {
                if let Some(drag) = *st.panning.borrow() {
                    let dx = e.x - drag.start_pointer.0;
                    let dy = e.y - drag.start_pointer.1;
                    st.pan.set((drag.start_pan.0 + dx, drag.start_pan.1 + dy));
                    return EventResult::Consume;
                }
                EventResult::Propagate
            }))
            .on_pointer_up(clone!([self => st], move |_e: &PointerEvent| {
                if st.panning.borrow_mut().take().is_some() {
                    return EventResult::Release;
                }
                EventResult::Propagate
            }))
            .on_context_menu(clone!([self => st], move |e: &PointerEvent| {
                let cur_pan = st.pan.get_untracked();
                let cur_zoom = st.zoom.get_untracked().max(MIN_ZOOM);
                let wx = (e.local_x - cur_pan.0) / cur_zoom - CARD_W * 0.5;
                let wy = (e.local_y - cur_pan.1) / cur_zoom - CARD_H * 0.5;
                st.ctx_target.set(Some(FlowCtxTarget::Canvas([wx, wy])));
                st.ctx_position.set((e.x, e.y));
                st.ctx_visible.set(true);
                EventResult::Consume
            }))
            .on_scroll(clone!([self => st], move |e| {
                if e.modifiers.meta || e.modifiers.ctrl {
                    let old_z = st.zoom.get_untracked().max(MIN_ZOOM);
                    let factor = if e.delta_y > 0.0 { 1.08 } else { 1.0 / 1.08 };
                    let next_z = (old_z * factor).clamp(MIN_ZOOM, MAX_ZOOM);
                    let (px, py) = st.pan.get_untracked();
                    // Zoom around cursor position (matching Design canvas).
                    let wx = (e.x - px) / old_z;
                    let wy = (e.y - py) / old_z;
                    st.zoom.set(next_z);
                    st.pan.set((e.x - wx * next_z, e.y - wy * next_z));
                } else {
                    let (px, py) = st.pan.get_untracked();
                    st.pan.set((px + e.delta_x, py + e.delta_y));
                }
                EventResult::Consume
            }))
            .children(world_children)
    }

    #[allow(clippy::too_many_arguments)]
    fn build_edge_views(
        &self,
        edge: &NavEdge,
        src_pos: [f32; 2],
        target_pos: Option<[f32; 2]>,
        target_is_window: bool,
        index_in_pair: usize,
        total_in_pair: usize,
        pan: (f32, f32),
        zoom: f32,
        is_selected: bool,
        placed_pills: &mut Vec<(f32, f32, f32, f32)>,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> Vec<View> {
        let tc = theme.colors();
        let is_broken = target_pos.is_none();
        let is_self_loop = edge.target_screen_idx == Some(edge.source_screen_idx);

        let line_color = if is_selected {
            tc.primary
        } else if is_broken {
            tc.error
        } else if target_is_window {
            tc.secondary.with_alpha(0.8)
        } else {
            tc.text_secondary.with_alpha(0.7)
        };
        let thickness = if is_selected { 2.5 } else { 1.75 };
        let dashed = target_is_window || !matches!(edge.mode, NavMode::Push) || is_broken;

        let fan_offset = (index_in_pair as f32 - (total_in_pair.saturating_sub(1) as f32) * 0.5)
            * PARALLEL_FAN_STEP;

        let card_w = (CARD_W * zoom).max(120.0);
        let card_h = (CARD_H * zoom).max(88.0);
        let (p0, p1, raw_label_pos) = if is_self_loop {
            let sx = src_pos[0] * zoom + pan.0;
            let sy = src_pos[1] * zoom + pan.1;
            let s0 = (sx + card_w * 0.35, sy);
            let s1 = (sx + card_w * 0.65, sy);
            let mid = (
                sx + card_w * 0.5,
                sy - (36.0 + index_in_pair as f32 * 26.0) * zoom,
            );
            (s0, s1, mid)
        } else if let Some(dst_pos) = target_pos {
            let (s0, s1) = screen_edge_anchors(src_pos, dst_pos, fan_offset, pan, zoom);
            // Stagger parallel/bidirectional edge pills along the segment so
            // opposing routes between two screens stay legible.
            let t = if total_in_pair > 1 {
                (0.5 + (index_in_pair as f32 - (total_in_pair as f32 - 1.0) * 0.5) * 0.16)
                    .clamp(0.28, 0.72)
            } else {
                0.5
            };
            let mid = (s0.0 + (s1.0 - s0.0) * t, s0.1 + (s1.1 - s0.1) * t);
            (s0, s1, mid)
        } else {
            // Broken target stub extending to the right of the source card.
            let s0 = (
                src_pos[0] * zoom + pan.0 + card_w,
                src_pos[1] * zoom + pan.1 + card_h * 0.5 + fan_offset * zoom,
            );
            let s1 = (s0.0 + 96.0 * zoom, s0.1);
            (s0, s1, s1)
        };

        let mut views = Vec::with_capacity(4);
        if is_self_loop {
            // Three-segment loop above the card.
            let c0 = (p0.0, raw_label_pos.1);
            let c1 = (p1.0, raw_label_pos.1);
            views.push(line_segment_view(p0, c0, thickness, line_color, dashed));
            views.push(line_segment_view(c0, c1, thickness, line_color, dashed));
            views.push(line_segment_view(c1, p1, thickness, line_color, dashed));
            views.push(arrowhead_view(c1, p1, line_color));
        } else {
            views.push(line_segment_view(p0, p1, thickness, line_color, dashed));
            views.push(arrowhead_view(p0, p1, line_color));
        }

        // Clickable midpoint pill badge.
        let pill_text = if is_broken {
            format!("Missing: {}", edge.target_screen_name)
        } else if target_is_window {
            "Opens window".to_string()
        } else {
            match edge.mode {
                NavMode::Push => edge.effective_transition.short_label().to_string(),
                NavMode::Replace => format!(
                    "Replace \u{00B7} {}",
                    edge.effective_transition.short_label()
                ),
                NavMode::Reset => {
                    format!("Reset \u{00B7} {}", edge.effective_transition.short_label())
                }
            }
        };

        let pill_bg = if is_selected {
            tc.primary
        } else if is_broken {
            tc.error.with_alpha(0.18)
        } else {
            tc.surface
        };
        let primary_lum = 0.2126 * tc.primary.linear_r()
            + 0.7152 * tc.primary.linear_g()
            + 0.0722 * tc.primary.linear_b();
        let selected_fg = if primary_lum > 0.42 {
            Color::srgb(0.08, 0.08, 0.09)
        } else {
            Color::WHITE
        };
        let pill_fg = if is_selected {
            selected_fg
        } else if is_broken {
            tc.error
        } else {
            tc.text
        };
        let pill_border = if is_selected {
            tc.primary
        } else if is_broken {
            tc.error
        } else {
            tc.border
        };

        let label_pos = resolve_pill_collision(raw_label_pos, &pill_text, placed_pills);
        let src_idx = edge.source_screen_idx;
        let pill = Tooltip::new("Click to inspect transition \u{00B7} Right-click for options")
            .trigger(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(3.0), Space::Px(8.0))
                            .corner_radius(Radius::Full)
                            .background(pill_bg)
                            .border(1.0, pill_border)
                            .cursor(CursorStyle::Pointer)
                            .pointer_events(true),
                    )
                    .role(Role::Button)
                    .label(format!(
                        "{} to {} ({})",
                        edge.source_screen_name, edge.target_screen_name, pill_text
                    ))
                    .on_click_event(clone!(
                        [
                            self.selection => sel_sig,
                            edge.source_node_id => node_id,
                            edge.event_name => ev_name,
                        ],
                        move |_| {
                            sel_sig.set(FlowSelection::Edge {
                                source_screen_idx: src_idx,
                                source_node_id: node_id.clone(),
                                event_name: ev_name.clone(),
                            });
                            EventResult::Consume
                        }
                    ))
                    .on_context_menu(clone!(
                        [
                            self => st,
                            edge.source_node_id => node_id,
                            edge.event_name => ev_name,
                        ],
                        move |e: &PointerEvent| {
                            st.selection.set(FlowSelection::Edge {
                                source_screen_idx: src_idx,
                                source_node_id: node_id.clone(),
                                event_name: ev_name.clone(),
                            });
                            st.ctx_target.set(Some(FlowCtxTarget::Edge {
                                source_screen_idx: src_idx,
                                source_node_id: node_id.clone(),
                                event_name: ev_name.clone(),
                            }));
                            st.ctx_position.set((e.x, e.y));
                            st.ctx_visible.set(true);
                            EventResult::Consume
                        }
                    ))
                    .child(
                        label(pill_text)
                            .tier(TextTier::Footnote)
                            .color(pill_fg)
                            .weight(if is_selected {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Medium
                            })
                            .build(),
                    ),
            )
            .build();
        let pill_host = View::new()
            .style(
                Style::new()
                    .absolute()
                    .left(label_pos.0 - 160.0)
                    .top(label_pos.1 - 12.0)
                    .width(320.0)
                    .row()
                    .justify(JustifyContent::Center)
                    .pointer_events_none(),
            )
            .child(pill);
        views.push(pill_host);
        views
    }

    #[allow(clippy::too_many_arguments)]
    fn build_screen_card(
        &self,
        idx: usize,
        screen: &Screen,
        pos: [f32; 2],
        outgoing: usize,
        incoming: usize,
        pan: (f32, f32),
        zoom: f32,
        is_selected: bool,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        let tc = theme.colors();

        let sx = pos[0] * zoom + pan.0;
        let sy = pos[1] * zoom + pan.1;
        let w = (CARD_W * zoom).max(120.0);
        let h = (CARD_H * zoom).max(88.0);

        let border_color = if is_selected {
            tc.primary
        } else if screen.is_start {
            tc.primary.with_alpha(0.55)
        } else if screen.is_window() {
            tc.secondary.with_alpha(0.65)
        } else if screen.is_overlay() {
            tc.secondary.with_alpha(0.55)
        } else {
            tc.border
        };
        let border_w = if is_selected { 2.0 } else { 1.0 };

        let mut header_children: Vec<View> = vec![
            label(&screen.name)
                .body()
                .weight(FontWeight::SemiBold)
                .truncate()
                .build()
                .flex_fill(),
        ];
        if screen.is_start {
            let (start_bg, start_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
            header_children.push(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .corner_radius(Radius::Px(4.0))
                            .background(start_bg)
                            .flex_shrink(0.0),
                    )
                    .child(
                        label("Start")
                            .tier(TextTier::Footnote)
                            .color(start_fg)
                            .weight(FontWeight::SemiBold)
                            .build(),
                    ),
            );
        }
        if let Some(badge) = screen.presentation.short_badge() {
            let badge_content: View = if screen.is_window() {
                hstack(vec![
                    icon(crate::icons::WINDOW_ICON)
                        .size(11.0)
                        .color(tc.secondary)
                        .build(),
                    label(badge)
                        .tier(TextTier::Footnote)
                        .color(tc.secondary)
                        .weight(FontWeight::SemiBold)
                        .build(),
                ])
                .gap(Space::Px(3.0))
                .align(AlignItems::Center)
                .build()
            } else {
                label(badge)
                    .tier(TextTier::Footnote)
                    .color(tc.secondary)
                    .weight(FontWeight::SemiBold)
                    .build()
            };
            header_children.push(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .corner_radius(Radius::Px(4.0))
                            .background(tc.secondary.with_alpha(0.18))
                            .flex_shrink(0.0),
                    )
                    .child(badge_content),
            );
        }

        let header = hstack(header_children).gap(Space::Xs).build().fill_width();

        // Miniature wireframe preview of the screen's top-level children.
        let mut preview_bars: Vec<View> = Vec::new();
        for child in screen.root.children.iter().take(3) {
            let child_label = child.display_name();
            preview_bars.push(
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_vh(Space::Px(2.0), Space::Px(6.0))
                            .corner_radius(Radius::Px(3.0))
                            .background(tc.background.with_alpha(0.75)),
                    )
                    .child(
                        label(child_label)
                            .tier(TextTier::Footnote)
                            .color(tc.text_secondary)
                            .truncate()
                            .build(),
                    ),
            );
        }
        if preview_bars.is_empty() {
            preview_bars.push(
                label("Empty screen")
                    .tier(TextTier::Footnote)
                    .color(tc.text_secondary.with_alpha(0.6))
                    .build(),
            );
        }
        let wireframe = View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .gap(Space::Px(3.0))
                    .padding(Space::Px(6.0))
                    .corner_radius(Radius::Px(5.0))
                    .background(tc.background.with_alpha(0.5))
                    .overflow(Overflow::Hidden),
            )
            .children(preview_bars);

        let footer = hstack(vec![
            label(format!(
                "{}\u{00D7}{}",
                screen.width.round() as i32,
                screen.height.round() as i32
            ))
            .tier(TextTier::Footnote)
            .color(tc.text_secondary)
            .build(),
            spacer().into(),
            label(format!("{outgoing} out \u{00B7} {incoming} in"))
                .tier(TextTier::Footnote)
                .color(tc.text_secondary)
                .build(),
        ])
        .build()
        .fill_width();

        let card = View::new()
            .style(
                Style::new()
                    .absolute()
                    .left(sx)
                    .top(sy)
                    .width(w)
                    .height(h)
                    .column()
                    .gap(Space::Px(6.0))
                    .padding(Space::Px(10.0))
                    .corner_radius(Radius::Px(10.0))
                    .background(tc.surface)
                    .border(border_w, border_color)
                    .overflow(Overflow::Hidden)
                    .cursor(CursorStyle::Pointer),
            )
            .role(Role::Button)
            .label(format!("Screen {}", screen.name))
            .on_pointer_down(clone!([self => st], move |e: &PointerEvent| {
                if e.button != 0 {
                    return EventResult::Propagate;
                }
                st.selection.set(FlowSelection::Screen(idx));
                st.active_screen.set(idx);
                *st.dragging_card.borrow_mut() = Some(CardDrag {
                    screen_idx: idx,
                    start_pointer: (e.x, e.y),
                    start_world: pos,
                    current_world: pos,
                    moved: false,
                });
                EventResult::ConsumeAndCapture
            }))
            .on_pointer_move(clone!([self => st], move |e: &PointerEvent| {
                let mut guard = st.dragging_card.borrow_mut();
                if let Some(drag) = guard.as_mut()
                    && drag.screen_idx == idx
                {
                    let z = st.zoom.get_untracked().max(MIN_ZOOM);
                    let dx = (e.x - drag.start_pointer.0) / z;
                    let dy = (e.y - drag.start_pointer.1) / z;
                    if dx.hypot(dy) >= DRAG_COMMIT_THRESHOLD {
                        drag.moved = true;
                    }
                    if drag.moved {
                        let next = [drag.start_world[0] + dx, drag.start_world[1] + dy];
                        drag.current_world = next;
                        st.drag_preview.set(Some((idx, next)));
                    }
                    return EventResult::Consume;
                }
                EventResult::Propagate
            }))
            .on_pointer_up(clone!(
                [self => st, actions.edit_screen => edit_screen],
                move |_e: &PointerEvent| {
                    let finished = st.dragging_card.borrow_mut().take();
                    st.drag_preview.set(None);
                    if let Some(drag) = finished {
                        if drag.moved {
                            let final_pos = drag.current_world;
                            st.update_project(move |proj| {
                                if let Some(s) = proj.screens.get_mut(drag.screen_idx) {
                                    s.flow_position = Some(final_pos);
                                }
                            });
                        } else {
                            // Double-click detection: opens the screen in Screens mode.
                            let now = web_time::Instant::now();
                            let mut last = st.last_click.borrow_mut();
                            let is_double = matches!(
                                *last,
                                Some((prev_idx, prev_t))
                                    if prev_idx == idx
                                        && now.duration_since(prev_t).as_millis() <= 400
                            );
                            if is_double {
                                *last = None;
                                edit_screen(idx);
                            } else {
                                *last = Some((idx, now));
                            }
                        }
                        return EventResult::Release;
                    }
                    EventResult::Propagate
                }
            ))
            .on_context_menu(clone!([self => st], move |e: &PointerEvent| {
                st.selection.set(FlowSelection::Screen(idx));
                st.active_screen.set(idx);
                st.ctx_target.set(Some(FlowCtxTarget::Screen(idx)));
                st.ctx_position.set((e.x, e.y));
                st.ctx_visible.set(true);
                EventResult::Consume
            }))
            .children(vec![header, wireframe, footer]);

        Tooltip::new(
            "Click to inspect \u{00B7} Double-click to edit in Screens \u{00B7} Drag to arrange",
        )
        .trigger(card)
        .build()
    }

    fn build_flow_inspector(
        &self,
        proj: &Project,
        edges: &[NavEdge],
        selection: &FlowSelection,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        let tc = theme.colors();
        let heading = theme.text_style(TextTier::Subheading);
        let body = theme.text_style(TextTier::Body);

        let cache_key = match selection {
            FlowSelection::None => "none".to_string(),
            FlowSelection::Screen(i) => format!("screen:{i}"),
            FlowSelection::Edge {
                source_screen_idx,
                source_node_id,
                event_name,
            } => format!("edge:{source_screen_idx}:{source_node_id}:{event_name}"),
        };
        self.cache.scope(&cache_key);

        let mut items: Vec<View> = Vec::new();

        match selection {
            FlowSelection::Edge {
                source_screen_idx,
                source_node_id,
                event_name,
            } => {
                if let Some(edge) = edges.iter().find(|e| {
                    e.source_screen_idx == *source_screen_idx
                        && e.source_node_id == *source_node_id
                        && e.event_name == *event_name
                }) {
                    items.extend(self.build_edge_inspector(proj, edge, actions, theme));
                } else {
                    items.push(label("Transition no longer exists.").caption().build());
                }
            }
            FlowSelection::Screen(idx) => {
                if let Some(screen) = proj.screens.get(*idx) {
                    items.extend(
                        self.build_screen_flow_inspector(proj, *idx, screen, edges, actions, theme),
                    );
                }
            }
            FlowSelection::None => {
                items.extend(self.build_project_flow_inspector(proj, edges, theme));
            }
        }

        let header = View::new()
            .key("flow-inspector-header")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding_vh(Space::Px(10.0), Space::Px(12.0))
                    .flex_shrink(0.0),
            )
            .child(
                label("Flow Inspector")
                    .typography(heading)
                    .color(tc.text)
                    .weight(FontWeight::SemiBold)
                    .build(),
            );

        let content = vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0).padding(Space::Px(12.0)));

        let body_scroll = scroll_view(content)
            .controller(&self.inspector_scroll)
            .build()
            .fill_pane();

        // Suppress unused `body` warning if any branch doesn't read it.
        let _ = body;

        View::new()
            .key("flow-inspector")
            .style(
                Style::new()
                    .column()
                    .width(INSPECTOR_W)
                    .flex_shrink(0.0)
                    .height_percent(100.0)
                    .background(tc.surface),
            )
            .role(Role::Group)
            .label("Flow inspector")
            .children(vec![
                header,
                View::new().key("flow-inspector-h-sep").style(
                    Style::new()
                        .width_percent(100.0)
                        .height(1.0)
                        .flex_shrink(0.0)
                        .background(tc.border),
                ),
                body_scroll,
            ])
    }

    fn build_default_transition_picker(
        &self,
        proj: &Project,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> View {
        let sel_state = self
            .cache
            .select_index("proj_default_tr", proj.default_transition.index());
        let options: Vec<SelectOption> = NavTransitionKind::ALL
            .iter()
            .copied()
            .map(|kind| {
                select_option(kind.label()).on_select(clone!([self => st], move || {
                    st.update_project(move |p| p.default_transition = kind);
                }))
            })
            .collect();

        vstack(vec![
            label("Default Transition").caption().build(),
            select_items_with_state(&options, &sel_state)
                .theme(theme)
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(4.0))
        .build()
    }

    fn build_project_flow_inspector(
        &self,
        proj: &Project,
        edges: &[NavEdge],
        theme: &dyn lumina_ui::theme::Theme,
    ) -> Vec<View> {
        let mut items = vec![
            self.build_default_transition_picker(proj, theme),
            divider().build(),
        ];

        items.push(
            label(format!("Transitions ({})", edges.len()))
                .caption()
                .weight(FontWeight::SemiBold)
                .build(),
        );
        if edges.is_empty() {
            items.push(label("No navigation bindings yet.").caption().build());
        } else {
            let mut rows = Vec::new();
            for edge in edges {
                rows.push(self.edge_list_row(edge, theme));
            }
            items.push(vstack(rows).gap(Space::Xs).build());
        }

        items
    }

    fn build_screen_flow_inspector(
        &self,
        proj: &Project,
        screen_idx: usize,
        screen: &Screen,
        edges: &[NavEdge],
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> Vec<View> {
        let mut items = Vec::new();
        items.push(
            vstack(vec![
                label(&screen.name).body().weight(FontWeight::Bold).build(),
                label(format!(
                    "{}\u{00D7}{} {}",
                    screen.width.round() as i32,
                    screen.height.round() as i32,
                    if screen.is_start {
                        "\u{00B7} Start screen"
                    } else {
                        ""
                    }
                ))
                .caption()
                .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );

        items.push(
            hstack(vec![
                widgets::button("Edit Screen")
                    .variant(ButtonVariant::Secondary)
                    .on_click(clone!([actions.edit_screen => edit], move || {
                        edit(screen_idx)
                    }))
                    .build(),
                widgets::button("Preview Here")
                    .icon(WidgetIcons::builtin().play)
                    .variant(ButtonVariant::Primary)
                    .on_click(clone!([actions.preview_screen => preview], move || {
                        preview(screen_idx)
                    }))
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        items.push(divider().build());

        let overlay_refs = proj.overlay_refs();
        let outgoing_overlays: Vec<_> = overlay_refs
            .iter()
            .filter(|r| r.source_screen_idx == screen_idx)
            .collect();
        let outgoing: Vec<&NavEdge> = edges
            .iter()
            .filter(|e| e.source_screen_idx == screen_idx)
            .collect();
        items.push(
            label(format!(
                "Outgoing ({})",
                outgoing.len() + outgoing_overlays.len()
            ))
            .caption()
            .weight(FontWeight::SemiBold)
            .build(),
        );
        if outgoing.is_empty() && outgoing_overlays.is_empty() {
            items.push(label("None").caption().build());
        } else {
            let mut rows: Vec<View> = outgoing
                .into_iter()
                .map(|e| self.edge_list_row(e, theme))
                .collect();
            let tc = theme.colors();
            for oref in outgoing_overlays {
                let badge = oref
                    .effective_presentation
                    .short_badge()
                    .unwrap_or("Overlay");
                let text = format!(
                    "{} ({badge}) to {}",
                    oref.event_name, oref.target_screen_name
                );
                let color = if oref.target_screen_idx.is_none() {
                    tc.error
                } else {
                    tc.text_secondary
                };
                rows.push(
                    label(text)
                        .caption()
                        .color(color)
                        .truncate()
                        .build()
                        .with_style(|s| s.padding_vh(Space::Px(4.0), Space::Px(6.0))),
                );
            }
            items.push(vstack(rows).gap(Space::Xs).build());
        }

        let incoming_overlays: Vec<_> = overlay_refs
            .iter()
            .filter(|r| r.target_screen_idx == Some(screen_idx))
            .collect();
        let incoming: Vec<&NavEdge> = edges
            .iter()
            .filter(|e| e.target_screen_idx == Some(screen_idx))
            .collect();
        items.push(
            label(format!(
                "Incoming ({})",
                incoming.len() + incoming_overlays.len()
            ))
            .caption()
            .weight(FontWeight::SemiBold)
            .build(),
        );
        if incoming.is_empty() && incoming_overlays.is_empty() {
            items.push(label("None").caption().build());
        } else {
            let mut rows: Vec<View> = incoming
                .into_iter()
                .map(|e| self.edge_list_row(e, theme))
                .collect();
            let tc = theme.colors();
            for oref in incoming_overlays {
                let src_name = proj
                    .screens
                    .get(oref.source_screen_idx)
                    .map(|s| s.name.as_str())
                    .unwrap_or("Screen");
                let badge = oref
                    .effective_presentation
                    .short_badge()
                    .unwrap_or("Overlay");
                rows.push(
                    label(format!("{src_name} to {} ({badge})", oref.event_name))
                        .caption()
                        .color(tc.text_secondary)
                        .truncate()
                        .build()
                        .with_style(|s| s.padding_vh(Space::Px(4.0), Space::Px(6.0))),
                );
            }
            items.push(vstack(rows).gap(Space::Xs).build());
        }

        items.push(divider().build());
        items.push(self.build_default_transition_picker(proj, theme));
        items
    }

    fn build_edge_inspector(
        &self,
        proj: &Project,
        edge: &NavEdge,
        actions: &FlowActions,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> Vec<View> {
        let tc = theme.colors();

        let src_idx = edge.source_screen_idx;
        let node_id = edge.source_node_id.clone();
        let ev_name = edge.event_name.clone();
        let current_target = edge.target_screen_name.clone();
        let current_mode = edge.mode;
        let current_tr = edge.transition_override;

        let mut items = Vec::new();
        items.push(
            vstack(vec![
                hstack(vec![
                    label(&edge.source_screen_name)
                        .body()
                        .color(if edge.target_screen_idx.is_none() {
                            tc.error
                        } else {
                            tc.text
                        })
                        .weight(FontWeight::Bold)
                        .build(),
                    icon(WidgetIcons::builtin().arrow_right)
                        .size(12.0)
                        .color(if edge.target_screen_idx.is_none() {
                            tc.error
                        } else {
                            tc.text_secondary
                        })
                        .build()
                        .no_shrink(),
                    label(&edge.target_screen_name)
                        .body()
                        .color(if edge.target_screen_idx.is_none() {
                            tc.error
                        } else {
                            tc.text
                        })
                        .weight(FontWeight::Bold)
                        .build(),
                ])
                .gap(Space::Xs)
                .build(),
                label(format!(
                    "{} \u{00B7} {}",
                    edge.source_widget_label, edge.event_name
                ))
                .caption()
                .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );

        let mut action_btns: Vec<View> = vec![
            widgets::button("Jump to Widget")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!(
                    [actions.jump_to_widget => jump, node_id => id],
                    move || jump(src_idx, id.clone())
                ))
                .build(),
        ];
        if let Some(target_idx) = edge.target_screen_idx {
            let mode = edge.mode;
            let eff_tr = edge.effective_transition;
            action_btns.push(
                widgets::button("Preview")
                    .icon(WidgetIcons::builtin().play)
                    .variant(ButtonVariant::Primary)
                    .on_click(clone!([actions.preview_edge => preview_edge], move || {
                        preview_edge(src_idx, target_idx, mode, eff_tr)
                    }))
                    .build(),
            );
        }
        items.push(hstack(action_btns).gap(Space::Xs).build());
        items.push(divider().build());

        // Target Screen picker
        let target_state = self.cache.select("edge_target", edge.target_screen_idx);
        let target_options: Vec<SelectOption> = proj
            .screens
            .iter()
            .map(|s| {
                select_option(&s.name).on_select(clone!(
                    [self => st, s.name => new_target, node_id => id, ev_name => ev],
                    move || {
                        st.update_project(clone!([new_target => target, id, ev], move |p| {
                            if let Some(scr) = p.screens.get_mut(src_idx)
                                && let Some(node) = scr.root.find_node_mut(&id)
                            {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        current_mode,
                                        current_tr,
                                    ),
                                );
                            }
                        }));
                    }
                ))
            })
            .collect();
        items.push(
            vstack(vec![
                label("Target Screen").caption().build(),
                select_items_with_state(&target_options, &target_state)
                    .placeholder(format!("Missing: {}", edge.target_screen_name))
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Px(4.0))
            .build(),
        );

        // Mode picker
        let mode_idx = match current_mode {
            NavMode::Push => 0,
            NavMode::Replace => 1,
            NavMode::Reset => 2,
        };
        let mode_state = self.cache.select_index("edge_mode", mode_idx);
        let make_mode = |lbl: &str, nav_mode: NavMode| -> SelectOption {
            select_option(lbl).on_select(clone!(
                [self => st, current_target => target, node_id => id, ev_name => ev],
                move || {
                    st.update_project(clone!([target, id, ev], move |p| {
                        if let Some(scr) = p.screens.get_mut(src_idx)
                            && let Some(node) = scr.root.find_node_mut(&id)
                        {
                            node.events.insert(
                                ev,
                                EventAction::navigate_to_configured(&target, nav_mode, current_tr),
                            );
                        }
                    }));
                }
            ))
        };
        let mode_options = vec![
            make_mode("Push (keep back)", NavMode::Push),
            make_mode("Replace (swap)", NavMode::Replace),
            make_mode("Reset (clear history)", NavMode::Reset),
        ];
        items.push(
            vstack(vec![
                label("Mode").caption().build(),
                select_items_with_state(&mode_options, &mode_state)
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Px(4.0))
            .build(),
        );

        // Transition picker
        let tr_idx = match current_tr {
            None => 0,
            Some(NavTransitionKind::SlidePush) => 1,
            Some(NavTransitionKind::Fade) => 2,
            Some(NavTransitionKind::None) => 3,
        };
        let tr_state = self.cache.select_index("edge_tr", tr_idx);
        let make_tr = |lbl: String, tr_ov: Option<NavTransitionKind>| -> SelectOption {
            select_option(lbl).on_select(clone!(
                [self => st, current_target => target, node_id => id, ev_name => ev],
                move || {
                    st.update_project(clone!([target, id, ev], move |p| {
                        if let Some(scr) = p.screens.get_mut(src_idx)
                            && let Some(node) = scr.root.find_node_mut(&id)
                        {
                            node.events.insert(
                                ev,
                                EventAction::navigate_to_configured(&target, current_mode, tr_ov),
                            );
                        }
                    }));
                }
            ))
        };
        let tr_options = vec![
            make_tr(
                format!(
                    "Project default ({})",
                    proj.default_transition.short_label()
                ),
                None,
            ),
            make_tr(
                NavTransitionKind::SlidePush.label().to_string(),
                Some(NavTransitionKind::SlidePush),
            ),
            make_tr(
                NavTransitionKind::Fade.label().to_string(),
                Some(NavTransitionKind::Fade),
            ),
            make_tr(
                NavTransitionKind::None.label().to_string(),
                Some(NavTransitionKind::None),
            ),
        ];
        items.push(
            vstack(vec![
                label("Transition").caption().build(),
                select_items_with_state(&tr_options, &tr_state)
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Px(4.0))
            .build(),
        );

        items.push(divider().build());
        items.push(
            widgets::button("Remove Binding")
                .variant(ButtonVariant::Danger)
                .on_click(clone!([self => st], move || {
                    st.update_project(clone!([node_id => id, ev_name => ev], move |p| {
                        if let Some(scr) = p.screens.get_mut(src_idx)
                            && let Some(node) = scr.root.find_node_mut(&id)
                        {
                            node.events.remove(&ev);
                        }
                    }));
                    st.selection.set(FlowSelection::None);
                }))
                .build(),
        );

        items
    }

    fn edge_list_row(&self, edge: &NavEdge, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let focus = theme.focus_ring();
        let is_broken = edge.target_screen_idx.is_none();

        let src_idx = edge.source_screen_idx;
        let row_fg = if is_broken { tc.error } else { tc.text };

        View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .gap(Space::Px(2.0))
                    .padding(Space::Px(8.0))
                    .corner_radius(Radius::Px(6.0))
                    .background(tc.background)
                    .border(1.0, if is_broken { tc.error } else { tc.border })
                    .cursor(CursorStyle::Pointer),
            )
            .hover_style(StyleOverride::new().border(1.0, tc.primary))
            .focused_style(
                StyleOverride::new()
                    .outline(focus.width, tc.focus_ring)
                    .outline_offset(focus.offset),
            )
            .focusable(true)
            .role(Role::Button)
            .label(format!(
                "{} to {} ({} on {})",
                edge.source_screen_name,
                edge.target_screen_name,
                edge.event_name,
                edge.source_widget_label
            ))
            .on_click_event(clone!(
                [
                    self.selection => sel,
                    edge.source_node_id => node_id,
                    edge.event_name => ev_name,
                ],
                move |_| {
                    sel.set(FlowSelection::Edge {
                        source_screen_idx: src_idx,
                        source_node_id: node_id.clone(),
                        event_name: ev_name.clone(),
                    });
                    EventResult::Consume
                }
            ))
            .on_context_menu(clone!(
                [
                    self => st,
                    edge.source_node_id => node_id,
                    edge.event_name => ev_name,
                ],
                move |e: &PointerEvent| {
                    st.selection.set(FlowSelection::Edge {
                        source_screen_idx: src_idx,
                        source_node_id: node_id.clone(),
                        event_name: ev_name.clone(),
                    });
                    st.ctx_target.set(Some(FlowCtxTarget::Edge {
                        source_screen_idx: src_idx,
                        source_node_id: node_id.clone(),
                        event_name: ev_name.clone(),
                    }));
                    st.ctx_position.set((e.x, e.y));
                    st.ctx_visible.set(true);
                    EventResult::Consume
                }
            ))
            .children(vec![
                hstack(vec![
                    hstack(vec![
                        label(&edge.source_screen_name)
                            .caption()
                            .color(row_fg)
                            .weight(FontWeight::Medium)
                            .truncate()
                            .build(),
                        icon(WidgetIcons::builtin().arrow_right)
                            .size(10.0)
                            .color(if is_broken {
                                tc.error
                            } else {
                                tc.text_secondary
                            })
                            .build()
                            .no_shrink(),
                        label(&edge.target_screen_name)
                            .caption()
                            .color(row_fg)
                            .weight(FontWeight::Medium)
                            .truncate()
                            .build(),
                    ])
                    .gap(Space::Px(3.0))
                    .build()
                    .flex_fill(),
                    label(edge.effective_transition.short_label())
                        .tier(TextTier::Footnote)
                        .color(crate::theme::accent_ink(tc.primary, tc.surface))
                        .build(),
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
                label(format!(
                    "{} \u{00B7} {}",
                    edge.source_widget_label, edge.event_name
                ))
                .tier(TextTier::Footnote)
                .color(tc.text_secondary)
                .truncate()
                .build(),
            ])
    }
}

/// Nudges an edge label midpoint vertically if it overlaps any previously
/// placed midpoint pill rect `(cx, cy, w, h)`.
fn resolve_pill_collision(
    raw: (f32, f32),
    pill_text: &str,
    placed: &mut Vec<(f32, f32, f32, f32)>,
) -> (f32, f32) {
    let w = (pill_text.len() as f32 * 6.5 + 22.0).max(58.0);
    let h = 24.0;
    let overlaps = |cx: f32, cy: f32, placed: &[(f32, f32, f32, f32)]| -> bool {
        placed.iter().any(|&(ox, oy, ow, oh)| {
            (cx - ox).abs() < (w + ow) * 0.5 + 4.0 && (cy - oy).abs() < (h + oh) * 0.5 + 4.0
        })
    };
    let mut best = raw;
    if overlaps(best.0, best.1, placed) {
        for step in 1..=6 {
            let dy = step as f32 * 26.0;
            if !overlaps(raw.0, raw.1 - dy, placed) {
                best = (raw.0, raw.1 - dy);
                break;
            }
            if !overlaps(raw.0, raw.1 + dy, placed) {
                best = (raw.0, raw.1 + dy);
                break;
            }
        }
    }
    placed.push((best.0, best.1, w, h));
    best
}

// =============================================================================
// Pure Layout & Geometry Helpers
// =============================================================================

/// Computes Flow canvas world positions `[x, y]` for every screen.
///
/// Screens with an explicit `Screen::flow_position` keep that position; all
/// other screens are arranged deterministically in BFS hop columns starting
/// from the project's Start screen.
pub fn compute_card_positions(project: &Project, edges: &[NavEdge]) -> Vec<[f32; 2]> {
    let n = project.screens.len();
    if n == 0 {
        return Vec::new();
    }

    let start_idx = project.screens.iter().position(|s| s.is_start).unwrap_or(0);

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for edge in edges {
        if let Some(target) = edge.target_screen_idx
            && edge.source_screen_idx < n
            && target < n
            && target != edge.source_screen_idx
            && !adj[edge.source_screen_idx].contains(&target)
        {
            adj[edge.source_screen_idx].push(target);
        }
    }

    let mut depth: Vec<Option<usize>> = vec![None; n];
    let mut queue = VecDeque::new();
    depth[start_idx] = Some(0);
    queue.push_back(start_idx);
    while let Some(u) = queue.pop_front() {
        let d = depth[u].unwrap_or(0);
        for &v in &adj[u] {
            if depth[v].is_none() {
                depth[v] = Some(d + 1);
                queue.push_back(v);
            }
        }
    }

    let max_depth = depth.iter().flatten().copied().max().unwrap_or(0);
    let mut columns: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, d) in depth.iter().enumerate() {
        let col = d.unwrap_or(max_depth + 1);
        columns.entry(col).or_default().push(idx);
    }

    let mut out = vec![[ORIGIN_X, ORIGIN_Y]; n];
    for (col_idx, members) in columns {
        let x = ORIGIN_X + col_idx as f32 * (CARD_W + COL_GAP);
        for (row_idx, screen_idx) in members.into_iter().enumerate() {
            let y = ORIGIN_Y + row_idx as f32 * (CARD_H + ROW_GAP);
            out[screen_idx] = project
                .screens
                .get(screen_idx)
                .and_then(|s| s.flow_position)
                .unwrap_or([x, y]);
        }
    }
    out
}

/// Computes screen-space source and target anchor points on the rendered facing
/// card edges (accounting for the minimum rendered card clamp so arrowheads
/// never poke inside cards below 55% zoom).
fn screen_edge_anchors(
    src: [f32; 2],
    dst: [f32; 2],
    fan_offset: f32,
    pan: (f32, f32),
    zoom: f32,
) -> ((f32, f32), (f32, f32)) {
    let w = (CARD_W * zoom).max(120.0);
    let h = (CARD_H * zoom).max(88.0);
    let sx = src[0] * zoom + pan.0;
    let sy = src[1] * zoom + pan.1;
    let dx_pos = dst[0] * zoom + pan.0;
    let dy_pos = dst[1] * zoom + pan.1;
    let scx = sx + w * 0.5;
    let scy = sy + h * 0.5;
    let dcx = dx_pos + w * 0.5;
    let dcy = dy_pos + h * 0.5;
    let dx = dcx - scx;
    let dy = dcy - scy;
    let fan = fan_offset * zoom;
    let clamp_v = fan.clamp(-h * 0.35, h * 0.35);
    let clamp_h = fan.clamp(-w * 0.35, w * 0.35);

    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            ((sx + w, scy + clamp_v), (dx_pos, dcy + clamp_v))
        } else {
            ((sx, scy + clamp_v), (dx_pos + w, dcy + clamp_v))
        }
    } else if dy >= 0.0 {
        ((scx + clamp_h, sy + h), (dcx + clamp_h, dy_pos))
    } else {
        ((scx + clamp_h, sy), (dcx + clamp_h, dy_pos + h))
    }
}

/// Renders one GPU-SDF line segment between two viewport-space points.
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
        style = style.stroke_pattern(StrokePattern::dashed(6.0, 4.0));
    }
    View::new().style(style)
}

/// Renders a crisp filled triangle arrowhead pointing along `p0 -> p1` at `p1`.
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

    const ARROW_LEN: f32 = 10.0;
    const ARROW_HALF_W: f32 = 5.0;
    const BOX: f32 = 24.0;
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

// Keep WidgetNode import used in future extensions / tests without dead warnings.
const _: fn(&WidgetNode) = |_| {};

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::Widget;
    use lumina::ViewTree;

    fn test_actions() -> FlowActions {
        FlowActions {
            edit_screen: Rc::new(|_| {}),
            jump_to_widget: Rc::new(|_, _| {}),
            add_screen: Rc::new(|| {}),
            add_screen_at: Rc::new(|_| {}),
            duplicate_screen: Rc::new(|_| {}),
            delete_screen: Rc::new(|_| {}),
            set_start_screen: Rc::new(|_| {}),
            preview_screen: Rc::new(|_| {}),
            preview_edge: Rc::new(|_, _, _, _| {}),
        }
    }

    #[test]
    fn bfs_auto_layout_places_screens_by_hop_distance_and_honors_manual_positions() {
        let mut proj = Project::new("App");
        let mut home = Screen::start("Home");
        home.root.children.push(
            WidgetNode::new(Widget::Button {
                text: "Go".into(),
                variant: crate::description::ButtonVariant::Primary,
                icon: None,
            })
            .with_navigation("on_click", "List"),
        );
        let mut list = Screen::new("List");
        list.root.children.push(
            WidgetNode::new(Widget::Button {
                text: "Open".into(),
                variant: crate::description::ButtonVariant::Primary,
                icon: None,
            })
            .with_navigation("on_click", "Detail"),
        );
        let mut detail = Screen::new("Detail");
        detail.flow_position = Some([900.0, 250.0]);
        let orphan = Screen::new("About");

        proj.screens = vec![home, list, detail, orphan];
        let edges = proj.nav_edges();
        let pos = compute_card_positions(&proj, &edges);

        assert_eq!(pos.len(), 4);
        assert!(pos[0][0] < pos[1][0], "List sits to the right of Home");
        assert_eq!(pos[2], [900.0, 250.0], "manual flow_position is preserved");
        assert!(
            pos[3][0] > pos[1][0],
            "unreachable screen sits in last column"
        );
    }

    #[test]
    fn flow_view_layout_has_non_overlapping_regions_and_1px_separators() {
        let proj = crate::workspace::sample_project();
        let state = FlowViewState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
        );
        let root = state.build(&test_actions());
        let mut tree = ViewTree::new(root).expect("flow view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let bar_id = tree.find_view_by_key("flow-top-bar").expect("bar");
        let hsep_id = tree.find_view_by_key("flow-h-sep").expect("hsep");
        let canvas_id = tree.find_view_by_key("flow-canvas").expect("canvas");
        let vsep_id = tree.find_view_by_key("flow-v-sep").expect("vsep");
        let insp_id = tree.find_view_by_key("flow-inspector").expect("inspector");
        let insp_hdr_id = tree
            .find_view_by_key("flow-inspector-header")
            .expect("inspector header");
        let insp_hsep_id = tree
            .find_view_by_key("flow-inspector-h-sep")
            .expect("inspector hsep");
        let insp_scroll_id = tree
            .find_view_by_key("flow-inspector-scroll-viewport")
            .expect("inspector scroll viewport");

        let bar_b = tree.get_bounds(bar_id).expect("bar bounds");
        let hsep_b = tree.get_bounds(hsep_id).expect("hsep bounds");
        let canvas_b = tree.get_bounds(canvas_id).expect("canvas bounds");
        let vsep_b = tree.get_bounds(vsep_id).expect("vsep bounds");
        let insp_b = tree.get_bounds(insp_id).expect("inspector bounds");
        let insp_hdr_b = tree
            .get_bounds(insp_hdr_id)
            .expect("inspector header bounds");
        let insp_hsep_b = tree
            .get_bounds(insp_hsep_id)
            .expect("inspector hsep bounds");
        let insp_scroll_b = tree
            .get_bounds(insp_scroll_id)
            .expect("inspector scroll bounds");

        assert!((bar_b.height - TOOLBAR_H).abs() < 1.0);
        assert!(
            (hsep_b.height - 1.0).abs() < 0.1,
            "horizontal 1px separator"
        );
        assert!(
            (hsep_b.y - bar_b.bottom()).abs() < 0.5,
            "top bar must sit flush against horizontal separator (gap = {})",
            hsep_b.y - bar_b.bottom()
        );
        assert!(
            (canvas_b.y - hsep_b.bottom()).abs() < 0.5,
            "canvas must sit flush below horizontal separator (gap = {})",
            canvas_b.y - hsep_b.bottom()
        );
        assert!(
            (vsep_b.y - hsep_b.bottom()).abs() < 0.5,
            "vertical separator must meet horizontal separator flush (gap = {})",
            vsep_b.y - hsep_b.bottom()
        );
        assert!(
            (insp_b.y - hsep_b.bottom()).abs() < 0.5,
            "inspector must sit flush below horizontal separator (gap = {})",
            insp_b.y - hsep_b.bottom()
        );

        assert!((vsep_b.width - 1.0).abs() < 0.1, "vertical 1px separator");
        assert!((insp_b.width - INSPECTOR_W).abs() < 1.0);
        assert!(canvas_b.width > 500.0);
        assert!(
            (vsep_b.x - canvas_b.right()).abs() < 0.5,
            "canvas must sit flush against vertical separator (gap = {})",
            vsep_b.x - canvas_b.right()
        );
        assert!(
            (insp_b.x - vsep_b.right()).abs() < 0.5,
            "inspector must sit flush against vertical separator (gap = {})",
            insp_b.x - vsep_b.right()
        );
        assert!(
            (insp_b.right() - 1280.0).abs() < 0.5,
            "inspector must reach the right edge flush"
        );

        assert!(
            (insp_hsep_b.height - 1.0).abs() < 0.1,
            "inspector header 1px separator"
        );
        assert!(
            (insp_hsep_b.y - insp_hdr_b.bottom()).abs() < 0.5,
            "inspector header must sit flush against its separator (gap = {})",
            insp_hsep_b.y - insp_hdr_b.bottom()
        );
        assert!(
            (insp_scroll_b.y - insp_hsep_b.bottom()).abs() < 0.5,
            "inspector scroll viewport must sit flush below its separator (gap = {})",
            insp_scroll_b.y - insp_hsep_b.bottom()
        );
    }

    #[test]
    fn flow_context_menu_registers_overlay_and_handles_right_click_without_dragging() {
        use lumina::{InteractionContext, PointerEventKind};

        let proj = crate::workspace::sample_project();
        let state = FlowViewState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
        );
        let actions = test_actions();
        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(state.build(&actions));
        let mut tree = ViewTree::new(root).expect("flow view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        // Verify keyed ContextMenu overlay registration is discoverable.
        let has_ctx = tree
            .query_user_data::<OverlayRegistration>()
            .into_iter()
            .any(|(_, key, reg, _)| {
                key == Some("flow-view-root") && matches!(reg, OverlayRegistration::ContextMenu(_))
            });
        assert!(
            has_ctx,
            "flow-view-root must register a ContextMenu overlay"
        );

        // Right-click on empty flow canvas must NOT start pan and MUST open Canvas menu.
        let canvas_id = tree.find_view_by_key("flow-canvas").expect("canvas");
        let canvas_b = tree.get_bounds(canvas_id).expect("canvas bounds");
        assert!(
            canvas_b.height > 500.0,
            "flow-canvas should fill viewport height"
        );
        let click_x = canvas_b.right() - 24.0;
        let click_y = canvas_b.bottom() - 24.0;
        let mut ictx = InteractionContext::new();
        let mut right_click = PointerEvent::new(click_x, click_y);
        right_click.button = 1;
        tree.handle_pointer_event(&mut ictx, right_click, PointerEventKind::Down);
        assert!(
            state.panning.borrow().is_none(),
            "right-click must not initiate canvas pan"
        );
        tree.handle_pointer_event(&mut ictx, right_click, PointerEventKind::Up);
        assert!(state.ctx_visible.get_untracked());
        assert!(matches!(
            state.ctx_target.get_untracked(),
            Some(FlowCtxTarget::Canvas(_))
        ));

        // Right-click on screen card 0 must NOT start card drag and MUST open Screen(0) menu.
        state.dismiss_context_menu();
        let card_x = canvas_b.x + 24.0 + ORIGIN_X + CARD_W * 0.5;
        let card_y = canvas_b.y + 24.0 + ORIGIN_Y + CARD_H * 0.5;
        let mut card_right_click = PointerEvent::new(card_x, card_y);
        card_right_click.button = 1;
        tree.handle_pointer_event(&mut ictx, card_right_click, PointerEventKind::Down);
        assert!(
            state.dragging_card.borrow().is_none(),
            "right-click must not initiate card drag"
        );
        tree.handle_pointer_event(&mut ictx, card_right_click, PointerEventKind::Up);
        assert!(state.ctx_visible.get_untracked());
        assert_eq!(
            state.ctx_target.get_untracked(),
            Some(FlowCtxTarget::Screen(0))
        );

        // Verify Screen and Edge menu variants build cleanly.
        state.ctx_target.set(Some(FlowCtxTarget::Screen(0)));
        let screen_menu = state.build_context_menu_content(&actions);
        let mut screen_tree = ViewTree::new(screen_menu).expect("screen menu tree");
        screen_tree.compute_layout(400.0, 400.0).expect("layout");

        if let Some(edge) = state.project.get_untracked().nav_edges().into_iter().next() {
            state.ctx_target.set(Some(FlowCtxTarget::Edge {
                source_screen_idx: edge.source_screen_idx,
                source_node_id: edge.source_node_id,
                event_name: edge.event_name,
            }));
            let edge_menu = state.build_context_menu_content(&actions);
            let mut edge_tree = ViewTree::new(edge_menu).expect("edge menu tree");
            edge_tree.compute_layout(400.0, 400.0).expect("layout");
        }

        state.dismiss_context_menu();
        assert!(!state.ctx_visible.get_untracked());
    }
}
