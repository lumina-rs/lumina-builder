//! Tree Panel ("Layers") — hierarchical view of the active screen's widget tree.
//!
//! Shows the full widget tree with expand/collapse, click-to-select (synced with
//! the canvas selection), per-node visibility/lock toggles, right-click context
//! menu for edit operations, and inline rename via double-click or the context
//! menu.
//!
//! Built on top of lumina-ui's `tree_view` widget with `trailing_actions` for
//! the visibility and lock toggles, and `on_context_menu` for the layer actions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, DragData, EventResult, Key, KeyEvent, Role, Signal, Style,
    StyleOverride, View, clone,
};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::label;
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    MenuEntry, ScrollAxis, TextFieldState, TreeNode, drop_zone, icon, menu, menu_item,
    menu_separator, panel, scroll_view, text_input, tree_view,
};
use lumina_ui::{Radius, ScrollController};

use crate::canvas::{CanvasState, PaletteDragPayload};
use crate::description::{ResponsiveSizeClass, Widget, WidgetNode};
use crate::icons::TreeIcons;
use crate::keybindings;

// =============================================================================
// Constants
// =============================================================================

/// Visual size of action icons (eye, lock) in tree rows.
const ACTION_ICON_SIZE: f32 = 14.0;
/// Hit target size for row action buttons (WCAG 2.2 SC 2.5.8 24×24 minimum).
const ACTION_HIT_SIZE: f32 = 24.0;

// =============================================================================
// Node Data
// =============================================================================

/// Drag payload for reordering or reparenting layers in the Layers panel.
#[derive(Clone, Debug)]
struct LayerDragPayload {
    node_id: String,
}

/// Data carried by each tree node — extracted from `WidgetNode` for the
/// `tree_view` widget's generic `T` parameter.
#[derive(Clone)]
struct NodeData {
    /// Original string node ID (for selection sync and mutations).
    node_id: String,
    /// Display name (user-assigned name or widget type name).
    display_name: String,
    /// Widget type name (for icon lookup).
    type_name: &'static str,
    /// Whether this node is the screen/component root (cannot be dragged).
    is_root: bool,
    /// Whether this node accepts children when dropped onto (container or slotted instance).
    accepts_children: bool,
    /// Whether this node is a reusable `Widget::ComponentInstance`.
    is_component_instance: bool,
    /// Whether this node is hidden.
    hidden: bool,
    /// Whether this node is locked.
    locked: bool,
    /// If this container is a repeater, its preview copy count (shown as `×N`).
    repeater_count: Option<usize>,
    /// Compact state indicator for stateful nodes: active state name or state count (§1.16).
    state_badge: Option<String>,
    /// Compact responsive override badge (e.g. `C`, `C/E`, §1.10).
    responsive_badge: Option<String>,
    /// First size class with an override on this node, used when clicking the badge.
    first_responsive_class: Option<ResponsiveSizeClass>,
}

// =============================================================================
// Tree Panel State
// =============================================================================

/// State for the layers tree panel.
///
/// Holds a clone of [`CanvasState`] so edit operations invoked from the
/// context menu (cut, paste, wrap, rename, move-to-screen, etc.) share the
/// same project/selection/clipboard/undo-stack as the canvas. This keeps
/// both panels in lockstep: right-click-delete in the layers tree moves the
/// same node that canvas delete removes, and both paths land in one undo
/// history.
#[derive(Clone)]
pub struct TreePanelState {
    canvas: CanvasState,

    /// Expanded node IDs (hashed u64 keys, matching tree_view's ID space).
    expanded: Signal<HashSet<u64>>,

    /// Root hashes that have already been auto-expanded once, so manually
    /// collapsing the screen root stays collapsed across rebuilds.
    auto_expanded_roots: std::rc::Rc<std::cell::RefCell<HashSet<u64>>>,

    /// Scroll state for the tree content.
    pub scroll: ScrollController,

    /// The single-node selection most recently revealed in the tree. Reveal
    /// (auto-expand ancestors + scroll into view) is gated on this changing,
    /// so it fires once when the canvas selection moves to a new node — never
    /// on unrelated rebuilds (hide/lock toggles, renames, hovers).
    last_revealed: Signal<Option<String>>,

    // ── Context menu state ──────────────────────────────────────────────
    /// Whether the context menu overlay is visible.
    ctx_visible: Signal<bool>,
    /// Window-space position for the context menu anchor.
    ctx_position: Signal<(f32, f32)>,
    /// The node ID the context menu was opened for.
    ctx_target: Signal<Option<String>>,

    // ── Inline rename state ─────────────────────────────────────────────
    /// ID of the node currently being renamed (None = no rename in progress).
    pub rename_target: Signal<Option<String>>,
    /// Editable buffer backing the rename text input. Seeded from the node's
    /// current display name when rename starts, committed on Enter/blur.
    rename_buffer: TextFieldState,
    /// Optional callback invoked when the user clicks a layer's responsive
    /// override badge (`C`, `R`, `E`) to open that breakpoint in the Inspector.
    on_inspect_responsive: Option<Rc<dyn Fn(ResponsiveSizeClass)>>,
}

impl TreePanelState {
    pub fn new(canvas: CanvasState) -> Self {
        Self {
            canvas,
            expanded: Signal::new(HashSet::new()),
            auto_expanded_roots: std::rc::Rc::new(std::cell::RefCell::new(HashSet::new())),
            scroll: ScrollController::both(0.0, 0.0, 0.0, 0.0).key_prefix("layers"),
            last_revealed: Signal::new(None),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
            rename_target: Signal::new(None),
            rename_buffer: TextFieldState::new(""),
            on_inspect_responsive: None,
        }
    }

    /// Registers a callback invoked when the user clicks a layer's responsive
    /// override badge (`C` / `R` / `E`).
    pub fn with_on_inspect_responsive(mut self, f: impl Fn(ResponsiveSizeClass) + 'static) -> Self {
        self.on_inspect_responsive = Some(Rc::new(f));
        self
    }

    /// Starts an inline rename for the given node. Seeds the rename buffer
    /// with the node's current display name so the user can edit in place.
    pub fn begin_rename(&self, node_id: &str) {
        let proj = self.canvas.project.get_untracked();
        let name = self
            .canvas
            .active_root(&proj)
            .and_then(|r| r.find_node(node_id))
            .map(|n| n.display_name().to_string())
            .unwrap_or_default();
        self.rename_buffer.set(&name);
        self.rename_target.set(Some(node_id.to_string()));
    }

    /// Commits the pending inline rename (if any) and clears the rename state.
    pub fn commit_rename(&self) {
        if let Some(id) = self.rename_target.get_untracked() {
            let value = self.rename_buffer.get();
            self.canvas.rename_node(&id, &value);
            self.rename_target.set(None);
        }
    }

    /// Cancels any pending inline rename without committing.
    pub fn cancel_rename(&self) {
        self.rename_target.set(None);
    }

    /// Brings the canvas selection into view in the layers tree.
    ///
    /// When exactly one node is selected and the selection changed since the
    /// last reveal, this expands any collapsed ancestors (so the row is
    /// actually rendered) and scrolls the row into view. It is gated on the
    /// selection *identity* so it fires once per selection change rather than
    /// on every rebuild — toggling a node's visibility or renaming a sibling
    /// must not yank the tree back to the selection.
    ///
    /// Multi-selection has no single focus, so it only resets the reveal latch.
    /// The scroll is a no-op when the row is already visible, which also means
    /// selecting *via* the tree never scrolls the panel out from under the
    /// click — no need to track where the selection originated.
    ///
    /// `item_height` is the tree's per-row height (`theme.list().item_height`),
    /// passed in so the row→offset math stays consistent with the renderer and
    /// the helper is testable without a theme context. The viewport height is
    /// read from the scroll controller, which the app runner measures after
    /// every layout; reveal scrolls only once a real viewport has been measured.
    fn reveal_selection(
        &self,
        root: &WidgetNode,
        active_states: &BTreeMap<String, String>,
        selection: &HashSet<String>,
        item_height: f32,
    ) {
        let single = if selection.len() == 1 {
            selection.iter().next().cloned()
        } else {
            None
        };

        // Fire once per selection change, not on every rebuild.
        if single == self.last_revealed.get_untracked() {
            return;
        }
        self.last_revealed.set_quiet(single.clone());

        let Some(id) = single else { return };

        // Expand collapsed ancestors so the target row exists in the flattened
        // tree. Skipped when the node is already visible (no ancestors to open).
        let ancestors = ancestor_hashes(root, active_states, &id);
        if !ancestors.is_empty() {
            self.expanded.update(|set| set.extend(ancestors));
        }

        // Scroll the row into view. Needs a measured viewport; until layout has
        // run once it is zero, so skip rather than scroll against a null window.
        let signal = self.scroll.scroll_signal();
        let viewport_height = signal.get_untracked().viewport_height();
        if viewport_height <= 0.0 {
            return;
        }
        if let Some(index) =
            visible_row_index(root, active_states, &self.expanded.get_untracked(), &id)
        {
            let mut scroll = signal.get_untracked();
            scroll.scroll_to_item_ex(index, item_height, viewport_height, true);
            signal.set_quiet(scroll);
        }
    }

    /// Builds the tree panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();

        let proj = self.canvas.project.get();
        let active_comp_id = self.canvas.active_component.get();
        let idx = self.canvas.active_screen.get();
        let (active_root, active_size_class) = if let Some(ref cid) = active_comp_id
            && let Some(comp) = proj.component_by_id(cid)
        {
            (&comp.root, proj.breakpoints.classify(comp.width))
        } else if let Some(screen) = proj.screens.get(idx) {
            let active_ab_idx = self.canvas.active_artboard.get();
            let abs = proj.effective_artboards(idx);
            let cls = abs
                .get(active_ab_idx.min(abs.len().saturating_sub(1)))
                .map(|a| proj.breakpoints.classify(a.width))
                .unwrap_or(ResponsiveSizeClass::Regular);
            (&screen.root, cls)
        } else {
            return panel()
                .corner_radius(Radius::None)
                .build(vec![label("No screen").caption().build()])
                .fill_width();
        };

        let active_states = self.canvas.active_states.get();

        // Convert WidgetNode tree → TreeNode<NodeData> tree (resolving active states).
        let mut id_map: HashMap<u64, String> = HashMap::new();
        let tree_nodes = vec![convert_node(
            active_root,
            true,
            &proj,
            &active_states,
            active_size_class,
            &mut id_map,
        )];

        // Auto-expand each screen/component root once on first render so collapsing it sticks.
        let effective_root = active_root.resolve_active(&active_states);
        let root_hash = hash_id(&effective_root.id.0);
        if self.auto_expanded_roots.borrow_mut().insert(root_hash) {
            self.expanded.update(|set| {
                set.insert(root_hash);
            });
        }

        // Map canvas string selection → tree_view u64 selection.
        let canvas_sel = self.canvas.selection.get();
        let selected_hash = canvas_sel.iter().next().map(|s| hash_id(s));

        // Keep the tree in sync with the canvas: reveal a freshly selected node
        // (expand its ancestors + scroll it into view). Runs before the tree is
        // assembled below so any ancestor expansion is reflected this build.
        self.reveal_selection(
            active_root,
            &active_states,
            &canvas_sel,
            theme.list().item_height,
        );

        // Resolve icon sets from ambient state.
        let widget_icons = WidgetIcons::current();

        // Header
        let header = label("Layers")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .build()
            .with_style(|s| {
                s.flex_shrink(0.0).padding_edges(
                    Space::Md,
                    Space::Px(12.0),
                    Space::Sm,
                    Space::Px(12.0),
                )
            })
            .role(Role::Heading { level: 2 });

        // Snapshot the current rename target so the row renderer below can
        // check membership without re-reading the signal per row.
        let rename_target = self.rename_target.get();
        let selected_text = theme.list().selected_text.unwrap_or(Color::WHITE);
        let item_radius = theme.list().item_radius;

        // Build the tree_view.
        let mut tv = tree_view(
            &tree_nodes,
            clone!(
                [self.rename_buffer => rename_buffer, self => panel_for_row],
                move |data: &NodeData, _depth, is_selected| {
                    // If this row is the rename target, swap the label for an inline
                    // text_input. The field lets Escape through, and the wrapping view
                    // takes it to cancel the rename.
                    if rename_target.as_deref() == Some(data.node_id.as_str()) {
                        let input = text_input(&rename_buffer)
                            .request_focus()
                            .on_submit(clone!([panel_for_row => panel], move |_text: &str| {
                                panel.commit_rename()
                            }))
                            .on_blur(clone!([panel_for_row => panel], move || {
                                panel.commit_rename()
                            }))
                            .build()
                            .fill_width();
                        return View::new()
                            .style(Style::new().width_percent(100.0).flex_grow(1.0))
                            .child(input)
                            .focusable(false)
                            .on_key_down(clone!(
                                [panel_for_row => panel],
                                move |e: &KeyEvent| match e {
                                    KeyEvent::Down {
                                        key: Key::Escape, ..
                                    } => {
                                        panel.cancel_rename();
                                        EventResult::Consume
                                    }
                                    _ => EventResult::Propagate,
                                }
                            ));
                    }

                    let color = if data.hidden {
                        tc.text_tertiary
                    } else if is_selected {
                        selected_text
                    } else if data.is_component_instance {
                        crate::theme::accent_ink(
                            crate::widget_render::COMPONENT_ACCENT,
                            tc.surface,
                        )
                    } else {
                        tc.text
                    };
                    let name_view = label(&data.display_name)
                        .caption()
                        .color(color)
                        .build()
                        .on_double_click(clone!(
                            [panel_for_row => panel, data.node_id => nid],
                            move |_| {
                                panel.begin_rename(&nid);
                                EventResult::Consume
                            }
                        ));
                    if data.repeater_count.is_some()
                        || data.state_badge.is_some()
                        || data.responsive_badge.is_some()
                    {
                        let (badge_bg, badge_fg) = if is_selected {
                            (selected_text.with_alpha(0.14), selected_text)
                        } else {
                            crate::theme::accent_pill(tc.primary, tc.surface, 0.18)
                        };
                        let make_badge = |text: String| {
                            View::new()
                                .style(
                                    Style::new()
                                        .padding_left(Space::Px(5.0))
                                        .padding_right(Space::Px(5.0))
                                        .padding_top(Space::Px(1.0))
                                        .padding_bottom(Space::Px(1.0))
                                        .corner_radius(Radius::Px(4.0))
                                        .background(badge_bg)
                                        .flex_shrink(0.0),
                                )
                                .child(
                                    label(text)
                                        .tier(TextTier::Footnote)
                                        .color(badge_fg)
                                        .build(),
                                )
                        };
                        let mut row_items = vec![name_view];
                        if let Some(ref st_label) = data.state_badge {
                            let state_tip = format!(
                                "Interactive states ({st_label}) — switch states in the Inspector or artboard header"
                            );
                            row_items.push(
                                Tooltip::new(state_tip)
                                    .trigger(make_badge(st_label.clone()))
                                    .build()
                                    .no_shrink(),
                            );
                        }
                        if let Some(ref resp_label) = data.responsive_badge {
                            let mut badge = make_badge(resp_label.clone());
                            let resp_tip = if let Some(class) = data.first_responsive_class {
                                badge = badge
                                    .key(format!("layer-resp-badge-{}", data.node_id))
                                    .role(Role::Button)
                                    .label(format!(
                                        "Inspect {} responsive override on {}",
                                        class.label(),
                                        data.display_name
                                    ))
                                    .with_style(|s| s.cursor(CursorStyle::Pointer))
                                    .on_click_event(clone!(
                                        [panel_for_row => panel, data.node_id => nid],
                                        move |_| {
                                            panel.commit_rename();
                                            panel
                                                .canvas
                                                .selection
                                                .set(HashSet::from([nid.clone()]));
                                            if let Some(cb) = &panel.on_inspect_responsive {
                                                cb(class);
                                            }
                                            EventResult::Consume
                                        }
                                    ));
                                format!(
                                    "Responsive overrides ({resp_label}) — click to inspect {} breakpoint",
                                    class.label()
                                )
                            } else {
                                format!("Responsive overrides ({resp_label})")
                            };
                            row_items.push(
                                crate::editor_ui::tipped(badge, resp_tip).no_shrink(),
                            );
                        }
                        if let Some(count) = data.repeater_count {
                            let rep_tip = format!(
                                "Repeater: previews {count} {} on canvas",
                                if count == 1 { "copy" } else { "copies" }
                            );
                            row_items.push(
                                Tooltip::new(rep_tip)
                                    .trigger(make_badge(format!("\u{00D7}{count}")))
                                    .build()
                                    .no_shrink(),
                            );
                        }
                        View::new()
                            .style(
                                Style::new()
                                    .row()
                                    .align(AlignItems::Center)
                                    .gap(Space::Px(6.0)),
                            )
                            .children(row_items)
                    } else {
                        name_view
                    }
                }
            ),
        )
        .indent_width(12.0)
        .horizontal_overflow(true)
        .expanded_signal(self.expanded.clone())
        .on_select(clone!(
            [self.canvas.selection => selection, self => panel, id_map],
            move |hash_id: u64| {
                // A click on a different row while a rename is in progress
                // commits the rename (Finder-style) rather than dropping it.
                panel.commit_rename();
                if let Some(string_id) = id_map.get(&hash_id) {
                    selection.set(HashSet::from([string_id.clone()]));
                }
            }
        ))
        .on_context_menu(clone!([self => panel, id_map], move |hash_id: u64, event| {
            let Some(string_id) = id_map.get(&hash_id).cloned() else {
                return EventResult::Propagate;
            };
            // Select the right-clicked row if it isn't already selected,
            // matching canvas/Finder behavior.
            panel.canvas.selection.update(|s| {
                if !s.contains(&string_id) {
                    s.clear();
                    s.insert(string_id.clone());
                }
            });
            panel.ctx_target.set(Some(string_id));
            panel.ctx_position.set((event.x, event.y));
            panel.ctx_visible.set(true);
            EventResult::Consume
        }))
        .trailing_actions(clone!(
            [self.canvas => canvas],
            move |data: &NodeData, _depth, _is_selected| {
                let eye_icon = build_action_icon(
                    widget_icons.as_ref(),
                    if data.hidden {
                        ActionIcon::EyeOff
                    } else {
                        ActionIcon::Eye
                    },
                    if data.hidden {
                        tc.text_tertiary
                    } else {
                        tc.text_secondary
                    },
                );
                let lock_icon = build_action_icon(
                    widget_icons.as_ref(),
                    if data.locked {
                        ActionIcon::Lock
                    } else {
                        ActionIcon::Unlock
                    },
                    if data.locked {
                        tc.text_secondary
                    } else {
                        tc.text_tertiary
                    },
                );

                let focus_ring_border = tc.focus_ring;
                let wrap_action = |key: String, glyph: View| {
                    View::new()
                        .key(key)
                        .style(
                            Style::new()
                                .width(ACTION_HIT_SIZE)
                                .height(ACTION_HIT_SIZE)
                                .corner_radius(Radius::Px(item_radius))
                                .center()
                                .flex_shrink(0.0)
                                .cursor(CursorStyle::Pointer),
                        )
                        .hover_style(StyleOverride::new().background(tc.hover_overlay))
                        .pressed_style(StyleOverride::new().background(tc.press_overlay))
                        .focused_style(StyleOverride::new().border(1.0, focus_ring_border))
                        .focusable(true)
                        .animate_style_changes()
                        .child(glyph.with_style(|s| s.pointer_events(false)))
                };

                let eye_label = if data.hidden {
                    "Show layer"
                } else {
                    "Hide layer"
                };
                let eye_btn = crate::editor_ui::tipped(
                    wrap_action(format!("layer-eye-{}", data.node_id), eye_icon)
                        .on_click_event(clone!([canvas, data.node_id => id], move |_| {
                            canvas.toggle_hide(&id);
                            EventResult::Consume
                        }))
                        .role(Role::Button)
                        .label(if data.hidden { "Show" } else { "Hide" }),
                    eye_label,
                )
                .no_shrink();

                let lock_label = if data.locked {
                    "Unlock layer"
                } else {
                    "Lock layer"
                };
                let lock_btn = crate::editor_ui::tipped(
                    wrap_action(format!("layer-lock-{}", data.node_id), lock_icon)
                        .on_click_event(clone!([canvas, data.node_id => id], move |_| {
                            canvas.toggle_lock(&id);
                            EventResult::Consume
                        }))
                        .role(Role::Button)
                        .label(if data.locked { "Unlock" } else { "Lock" }),
                    lock_label,
                )
                .no_shrink();

                vec![eye_btn, lock_btn]
            }
        ))
        .a11y_label(|data: &NodeData| data.display_name.clone())
        .decorate_row(clone!(
            [self.canvas => canvas, self.expanded => expanded, self.rename_target => rename_sig],
            move |data: &NodeData, _depth, _is_selected, row_view| {
                let target_id = data.node_id.clone();
                let target_accepts_children = data.accepts_children;
                let target_hash = hash_id(&target_id);
                let drop_highlight = StyleOverride::new()
                    .border(1.5, tc.primary.with_alpha(0.75))
                    .background(tc.primary.with_alpha(0.10));

                // Wrap drop_zone BEFORE draggable so drops resolve before drag start.
                let mut decorated = drop_zone(row_view)
                    .accepts_fn(|drag| {
                        drag.get::<LayerDragPayload>().is_some()
                            || drag.get::<PaletteDragPayload>().is_some()
                    })
                    .highlight_style(drop_highlight)
                    .on_drop(clone!(
                        [canvas, expanded, target_id],
                        move |drag, _x, _y| {
                            if let Some(payload) = drag.get::<LayerDragPayload>() {
                                if canvas.move_node_in_tree(&payload.node_id, &target_id) {
                                    if target_accepts_children {
                                        expanded.update(|set| {
                                            set.insert(target_hash);
                                        });
                                    }
                                    return EventResult::Consume;
                                }
                                return EventResult::Propagate;
                            }
                            if let Some(payload) = drag.get::<PaletteDragPayload>() {
                                if canvas.insert_palette_widget_at_node(&target_id, payload) {
                                    if target_accepts_children {
                                        expanded.update(|set| {
                                            set.insert(target_hash);
                                        });
                                    }
                                    return EventResult::Consume;
                                }
                                return EventResult::Propagate;
                            }
                            EventResult::Propagate
                        }
                    ))
                    .build();

                // Make non-root, unlocked rows draggable (unless actively renaming).
                let is_renaming =
                    rename_sig.get_untracked().as_deref() == Some(data.node_id.as_str());
                if !data.is_root && !data.locked && !is_renaming {
                    decorated = decorated.draggable(DragData::new(LayerDragPayload {
                        node_id: data.node_id.clone(),
                    }));
                }

                decorated
            }
        ));

        // Wire type icons via node_icon callback.
        tv = tv.node_icon(move |data: &NodeData, _has_children| {
            TreeIcons.for_widget_type(data.type_name)
        });

        // Wire selection highlight.
        if let Some(sel) = selected_hash {
            tv = tv.selected(sel);
        }

        // Wire pre-loaded widget icons for disclosure chevrons.
        if let Some(icons) = widget_icons {
            tv = tv.icons(icons);
        }

        let tree = tv.build();

        let scrollable = scroll_view(tree)
            .axis(ScrollAxis::Both)
            .controller(&self.scroll)
            .build();

        // ── Shared context menu (single registration for the whole panel) ──
        let ctx_registration = self.build_context_menu_registration();

        panel()
            .corner_radius(Radius::None)
            .flush()
            .build(vec![header, scrollable])
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(60.0))
            .user_data(ctx_registration)
            .role(Role::Navigation)
            .label("Layers")
            .on_key_down(clone!([self => panel], move |e: &KeyEvent| {
                if let KeyEvent::Down {
                    key: Key::F2,
                    modifiers,
                } = e
                    && modifiers.is_empty()
                    && panel.rename_target.get_untracked().is_none()
                {
                    let sel = panel.canvas.selection.get_untracked();
                    if sel.len() == 1
                        && let Some(nid) = sel.iter().next()
                    {
                        panel.begin_rename(nid);
                        return EventResult::Consume;
                    }
                }
                EventResult::Propagate
            }))
    }

    /// Builds the ContextMenuRegistration for the layers panel. The content
    /// closure rebuilds the menu each time it opens so labels stay in sync
    /// with the current node state (lock/hide) and available screens.
    fn build_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> =
            Rc::new(clone!([self => panel], move || panel.build_context_menu_content()));

        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.ctx_visible.clone(),
            self.ctx_position.clone(),
            content,
        ))
    }

    /// Builds the context menu items for the currently targeted node.
    /// Mirrors the canvas context menu so the two panels offer the same
    /// operations, with an extra Rename action and a Move to Screen submenu.
    fn build_context_menu_content(&self) -> View {
        let canvas = &self.canvas;
        let target = self.ctx_target.get_untracked();
        let has_clipboard = !canvas.clipboard.get_untracked().nodes.is_empty();

        let items: Vec<MenuEntry> = if let Some(ref nid) = target {
            let proj = canvas.project.get_untracked();
            let active_comp = canvas.active_component.get_untracked();
            let idx = canvas.active_screen.get_untracked();
            let active_root = canvas.active_root(&proj);
            let (
                is_container,
                has_children,
                is_repeater,
                is_locked,
                is_hidden,
                instance_comp_id,
                has_overrides,
            ) = active_root
                .and_then(|r| r.find_node(nid))
                .map(|n| {
                    let (inst_cid, has_ov) = match &n.widget {
                        Widget::ComponentInstance {
                            component_id,
                            overrides,
                        } => (Some(component_id.clone()), !overrides.is_empty()),
                        _ => (None, false),
                    };
                    (
                        n.widget.is_container(),
                        !n.children.is_empty(),
                        n.repeater.is_some(),
                        n.locked,
                        n.hidden,
                        inst_cid,
                        has_ov,
                    )
                })
                .unwrap_or((false, false, false, false, false, None, false));
            let repeater_label = if is_repeater {
                "Disable Repeater"
            } else {
                "Enable Repeater"
            };
            let lock_label = if is_locked { "Unlock" } else { "Lock" };
            let hide_label = if is_hidden { "Show" } else { "Hide" };

            // Move-to-Screen submenu: one entry per other screen, disabled
            // if the target is the root or we are editing a component master.
            let is_root = active_root.is_some_and(|r| r.id.0 == *nid);
            let screen_entries: Vec<MenuEntry> = if active_comp.is_some() {
                Vec::new()
            } else {
                proj.screens
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != idx)
                    .map(|(target_idx, screen)| {
                        menu_item(&screen.name)
                            .action(clone!([canvas => c, nid => id], move || {
                                c.move_node_to_screen(&id, target_idx)
                            }))
                            .into()
                    })
                    .collect()
            };
            let has_other_screens = !screen_entries.is_empty();

            let _ = canvas.actions.revision().get();
            let mut entries: Vec<MenuEntry> = vec![
                menu_item("Cut")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_CUT))
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || c.cut_selected()))
                    .into(),
                menu_item("Copy")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_COPY))
                    .action(clone!([canvas => c], move || c.copy_selected()))
                    .into(),
                menu_item("Paste")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_PASTE))
                    .disabled(!has_clipboard)
                    .action(clone!([canvas => c], move || c.paste()))
                    .into(),
                menu_item("Duplicate")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_DUPLICATE))
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || c.duplicate_selected()))
                    .into(),
                menu_item("Delete")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_DELETE))
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || c.delete_selected()))
                    .into(),
                menu_separator(),
                menu_item("Rename\u{2026}")
                    .disabled(is_root)
                    .action(clone!([self => panel, nid => id], move || {
                        panel.begin_rename(&id)
                    }))
                    .into(),
            ];

            if let Some(cid) = instance_comp_id {
                entries.push(menu_separator());
                entries.push(
                    menu_item("Edit Master Component")
                        .action(clone!([canvas => c, cid], move || c.edit_component(cid.clone())))
                        .into(),
                );
                entries.push(
                    menu_item("Detach Instance")
                        .shortcut_opt(canvas.actions.shortcut(keybindings::CANVAS_DETACH_INSTANCE))
                        .disabled(is_locked)
                        .action(clone!([canvas => c, nid => id], move || {
                            c.detach_instance(&id)
                        }))
                        .into(),
                );
                entries.push(
                    menu_item("Reset Overrides")
                        .disabled(!has_overrides || is_locked)
                        .action(clone!([canvas => c, nid => id], move || {
                            c.reset_instance_overrides(&id)
                        }))
                        .into(),
                );
            } else if !is_root {
                entries.push(
                    menu_item("Create Component")
                        .shortcut_opt(
                            canvas
                                .actions
                                .shortcut(keybindings::CANVAS_CREATE_COMPONENT),
                        )
                        .disabled(is_locked)
                        .action(clone!([canvas => c], move || {
                            c.create_component_from_selection()
                        }))
                        .into(),
                );
            }

            // Move to Screen submenu — only shown when there's somewhere to
            // move to and the target isn't the screen root.
            if has_other_screens && !is_root {
                entries.push(menu_item("Move to Screen").submenu(screen_entries).into());
            }

            entries.push(menu_separator());
            entries.extend([
                menu_item("Wrap in VStack")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::CANVAS_WRAP))
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || {
                        c.wrap_selected_in(Widget::VStack { gap: Some(8.0) })
                    }))
                    .into(),
                menu_item("Wrap in HStack")
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || {
                        c.wrap_selected_in(Widget::HStack { gap: Some(8.0) })
                    }))
                    .into(),
                menu_item("Wrap in ZStack")
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || {
                        c.wrap_selected_in(Widget::ZStack)
                    }))
                    .into(),
                menu_item("Wrap in Panel")
                    .disabled(is_root)
                    .action(clone!([canvas => c], move || {
                        c.wrap_selected_in(Widget::Panel { glass: None })
                    }))
                    .into(),
                menu_item("Unwrap")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::CANVAS_UNWRAP))
                    .disabled(!is_container || is_root || !has_children)
                    .action(clone!([canvas => c], move || c.unwrap_selected()))
                    .into(),
                menu_item(repeater_label)
                    .disabled(!is_container)
                    .action(clone!([canvas => c, nid => id], move || {
                        c.toggle_repeater(&id)
                    }))
                    .into(),
                menu_separator(),
                menu_item(lock_label)
                    .action(clone!([canvas => c, nid => id], move || c.toggle_lock(&id)))
                    .into(),
                menu_item(hide_label)
                    .action(clone!([canvas => c, nid => id], move || c.toggle_hide(&id)))
                    .into(),
            ]);
            entries
        } else {
            // Nothing targeted — just paste (mirrors the canvas fallback).
            let _ = canvas.actions.revision().get();
            vec![
                menu_item("Paste")
                    .shortcut_opt(canvas.actions.shortcut(keybindings::EDIT_PASTE))
                    .disabled(!has_clipboard)
                    .action(clone!([canvas => c], move || c.paste()))
                    .into(),
            ]
        };

        menu(items).close_signal(&self.ctx_visible).build()
    }
}

// =============================================================================
// Helpers
// =============================================================================

/// Hashes a string node ID to a u64 for tree_view compatibility.
fn hash_id(s: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    s.hash(&mut hasher);
    hasher.finish()
}

fn format_responsive_badge(node: &WidgetNode) -> Option<String> {
    if !node.has_responsive_overrides() {
        return None;
    }
    let tags: Vec<&str> = ResponsiveSizeClass::ALL
        .iter()
        .filter(|&&c| node.has_override_for(c))
        .map(|c| match c {
            ResponsiveSizeClass::Compact => "C",
            ResponsiveSizeClass::Regular => "R",
            ResponsiveSizeClass::Expanded => "E",
        })
        .collect();
    if tags.is_empty() {
        None
    } else {
        Some(tags.join("/"))
    }
}

fn first_responsive_class(node: &WidgetNode) -> Option<ResponsiveSizeClass> {
    if !node.has_responsive_overrides() {
        return None;
    }
    ResponsiveSizeClass::ALL
        .iter()
        .copied()
        .find(|&c| node.has_override_for(c))
}

/// Recursively converts a `WidgetNode` tree to a `TreeNode<NodeData>` tree,
/// resolving active node states so the Layers panel stays in lockstep with the canvas.
fn convert_node(
    raw_node: &WidgetNode,
    is_root: bool,
    project: &crate::description::Project,
    active_states: &BTreeMap<String, String>,
    active_size_class: ResponsiveSizeClass,
    id_map: &mut HashMap<u64, String>,
) -> TreeNode<NodeData> {
    let active_state_name = active_states
        .get(&raw_node.id.0)
        .filter(|name| raw_node.states.contains_key(name.as_str()));
    let node = raw_node.resolve_active(active_states);
    let state_badge = if let Some(name) = active_state_name {
        Some(name.clone())
    } else if raw_node.has_states() {
        Some(format!("+{}", raw_node.states.len()))
    } else {
        None
    };

    let hash = hash_id(&node.id.0);
    id_map.insert(hash, node.id.0.clone());

    let (display_name, is_component_instance) = match &node.widget {
        Widget::ComponentInstance { component_id, .. } => {
            let label = node.name.clone().unwrap_or_else(|| {
                project
                    .components
                    .iter()
                    .find(|c| &c.id == component_id)
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "Missing Component".to_string())
            });
            (label, true)
        }
        _ => (node.display_name().to_string(), false),
    };

    let data = NodeData {
        node_id: node.id.0.clone(),
        display_name,
        type_name: node.widget.type_name(),
        is_root,
        accepts_children: project.node_accepts_children(node),
        is_component_instance,
        hidden: node.is_hidden_at(active_size_class),
        locked: node.locked,
        repeater_count: node.repeater.as_ref().map(|r| r.sample_count),
        state_badge,
        responsive_badge: format_responsive_badge(node),
        first_responsive_class: first_responsive_class(node),
    };

    let children: Vec<TreeNode<NodeData>> = node
        .children
        .iter()
        .map(|child| {
            convert_node(
                child,
                false,
                project,
                active_states,
                active_size_class,
                id_map,
            )
        })
        .collect();

    if children.is_empty() {
        TreeNode::leaf(hash, data)
    } else {
        TreeNode::new(hash, data).children(children)
    }
}

/// Collects the hashed IDs of every ancestor of `target` (excluding the target
/// itself), walking from the node up to the root. Returns an empty vec when the
/// target is the root or isn't present. Used to expand collapsed branches so a
/// canvas-selected node's row is rendered.
fn ancestor_hashes(
    root: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    target: &str,
) -> Vec<u64> {
    let mut acc = Vec::new();
    collect_ancestors(root, active_states, target, &mut acc);
    acc
}

/// Pushes `node`'s hash onto `acc` when `node` is an ancestor of `target`.
/// Returns whether `target` lies within `node`'s subtree. Ancestors accumulate
/// nearest-first; order is irrelevant since the caller unions them into a set.
fn collect_ancestors(
    raw_node: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    target: &str,
    acc: &mut Vec<u64>,
) -> bool {
    let node = raw_node.resolve_active(active_states);
    if node.id.0 == target {
        return true;
    }
    for child in &node.children {
        if collect_ancestors(child, active_states, target, acc) {
            acc.push(hash_id(&node.id.0));
            return true;
        }
    }
    false
}

/// Returns the visible row index of `target`, honoring the `expanded` set, or
/// `None` if it sits under a collapsed ancestor (callers expand first). The
/// pre-order walk mirrors how `tree_view` flattens rows, so the index lines up
/// with the rendered row positions that drive `scroll_to_item`.
fn visible_row_index(
    root: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    expanded: &HashSet<u64>,
    target: &str,
) -> Option<usize> {
    let mut row = 0usize;
    find_visible_row(root, active_states, expanded, target, &mut row)
}

/// Pre-order walk where each node occupies one row and a node's children are
/// only visited when it is expanded. `row` carries the running row count;
/// returns the target's row index once reached.
fn find_visible_row(
    raw_node: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    expanded: &HashSet<u64>,
    target: &str,
    row: &mut usize,
) -> Option<usize> {
    let node = raw_node.resolve_active(active_states);
    if node.id.0 == target {
        return Some(*row);
    }
    *row += 1;
    if expanded.contains(&hash_id(&node.id.0)) {
        for child in &node.children {
            if let Some(found) = find_visible_row(child, active_states, expanded, target, row) {
                return Some(found);
            }
        }
    }
    None
}

/// Which action icon to render.
enum ActionIcon {
    Eye,
    EyeOff,
    Lock,
    Unlock,
}

/// Builds an action icon view from a WidgetIcons source or a minimal fallback.
fn build_action_icon(widget_icons: Option<&WidgetIcons>, which: ActionIcon, color: Color) -> View {
    let source = widget_icons.map(|icons| match which {
        ActionIcon::Eye => icons.eye,
        ActionIcon::EyeOff => icons.eye_off,
        ActionIcon::Lock => icons.lock,
        ActionIcon::Unlock => icons.unlock,
    });

    if let Some(source) = source {
        icon(source).size(ACTION_ICON_SIZE).color(color).build()
    } else {
        // Minimal fallback dot.
        View::new().with_style(move |s| {
            s.background(color.with_alpha(0.5))
                .width(ACTION_ICON_SIZE * 0.5)
                .height(ACTION_ICON_SIZE * 0.5)
                .corner_radius(Radius::Px(ACTION_ICON_SIZE * 0.25))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{Project, Widget, WidgetNode};
    use lumina_ui::ScrollState;

    #[test]
    fn hash_id_is_deterministic() {
        let a = hash_id("abc-123");
        let b = hash_id("abc-123");
        assert_eq!(a, b);
    }

    #[test]
    fn hash_id_differs_for_different_inputs() {
        let a = hash_id("node-1");
        let b = hash_id("node-2");
        assert_ne!(a, b);
    }

    #[test]
    fn convert_node_builds_correct_tree() {
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Hello".into(),
            }))
            .with_child(WidgetNode::new(Widget::Button {
                text: "Click".into(),
                variant: crate::description::ButtonVariant::Primary,
                icon: None,
            }));

        let mut id_map = HashMap::new();
        let active_states = BTreeMap::new();
        let proj = Project::new("Test");
        let tree = convert_node(
            &root,
            true,
            &proj,
            &active_states,
            ResponsiveSizeClass::Regular,
            &mut id_map,
        );

        assert_eq!(tree.children.len(), 2);
        assert_eq!(id_map.len(), 3);
        assert!(tree.data.is_root);
        assert!(tree.data.accepts_children);
        assert!(!tree.children[0].data.is_root);
        assert!(!tree.children[0].data.accepts_children);
        assert_eq!(tree.data.type_name, "VStack");
        assert_eq!(tree.children[0].data.type_name, "Label");
        assert_eq!(tree.children[1].data.type_name, "Button");
    }

    fn test_panel() -> TreePanelState {
        use std::cell::RefCell;
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(crate::undo::UndoStack::new()));
        let canvas = CanvasState::new(
            project,
            active_screen,
            undo,
            lumina_ui::widgets::ToastHost::new(),
        );
        TreePanelState::new(canvas)
    }

    #[test]
    fn tree_panel_state_starts_with_empty_expanded() {
        let state = test_panel();
        assert!(state.expanded.get().is_empty());
        assert!(state.rename_target.get().is_none());
        assert!(!state.ctx_visible.get());
    }

    #[test]
    fn begin_rename_seeds_buffer_with_display_name() {
        let state = test_panel();
        // Build a screen with a named label child.
        let mut child = WidgetNode::new(Widget::Label { text: "Hi".into() });
        let child_id = child.id.0.clone();
        child.name = Some("Greeting".into());
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        state.canvas.project.update(|p| p.screens[0].root = root);

        state.begin_rename(&child_id);

        assert_eq!(state.rename_target.get(), Some(child_id));
        assert_eq!(state.rename_buffer.get(), "Greeting");
    }

    #[test]
    fn commit_rename_persists_and_clears() {
        let state = test_panel();
        let child = WidgetNode::new(Widget::Label { text: "Hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        state.canvas.project.update(|p| p.screens[0].root = root);

        state.begin_rename(&child_id);
        state.rename_buffer.set("Hero");
        state.commit_rename();

        assert!(state.rename_target.get().is_none());
        let proj = state.canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Hero"));
    }

    /// A tree panel renaming a child named "Greeting", laid out, with the
    /// press that places the caret in the rename field already made. Returns
    /// the panel, the child's id, the tree and the context holding focus.
    fn pressed_rename_field() -> (
        TreePanelState,
        String,
        lumina::ViewTree,
        lumina::InteractionContext,
    ) {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, ViewTree};

        struct FlatMeasurer;
        impl lumina::TextMeasurer for FlatMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _: Option<f32>,
                _: Option<u16>,
                _: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }

        lumina_ui::reset_build_ids();
        let state = test_panel();
        let mut child = WidgetNode::new(Widget::Label { text: "Hi".into() });
        child.name = Some("Greeting".into());
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        state.canvas.project.update(|p| p.screens[0].root = root);
        state.begin_rename(&child_id);

        let view = View::new()
            .style(Style::new().width(320.0).height(600.0))
            .child(state.build());
        let mut tree = ViewTree::new(view).expect("tree panel");
        tree.compute_layout_with_text(320.0, 600.0, &mut FlatMeasurer)
            .expect("layout");

        let mut field = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField {
                field = Some(v.id());
            }
        });
        let field = field.expect("the rename field");
        let bounds = tree.get_bounds(field).expect("field bounds");
        let (x, y) = (
            bounds.x + bounds.width / 2.0,
            bounds.y + bounds.height / 2.0,
        );

        let mut ctx = InteractionContext::new();
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Up);
        (state, child_id, tree, ctx)
    }

    /// The rename field sits inside a tree row whose click commits a pending
    /// rename. Placing the caret in the field presses the field, not the row,
    /// so the rename must stay open.
    #[test]
    fn a_click_in_the_rename_field_keeps_the_rename_open() {
        let (state, child_id, _, _) = pressed_rename_field();

        assert_eq!(state.rename_target.get_untracked(), Some(child_id));
    }

    /// Escape in the rename field cancels the rename and keeps the old name.
    #[test]
    fn escape_in_the_rename_field_cancels_the_rename() {
        use lumina::{Key, KeyEvent, Modifiers};

        let (state, child_id, mut tree, mut ctx) = pressed_rename_field();
        state.rename_buffer.set("Junk");

        let escape = KeyEvent::down(Key::Escape, Modifiers::default());
        assert!(tree.handle_key_event(&mut ctx, escape));

        assert!(state.rename_target.get_untracked().is_none());
        let proj = state.canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Greeting"));
    }

    #[test]
    fn cancel_rename_discards_buffer() {
        let state = test_panel();
        let child = WidgetNode::new(Widget::Label { text: "Hi".into() });
        let child_id = child.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
        state.canvas.project.update(|p| p.screens[0].root = root);

        state.begin_rename(&child_id);
        state.rename_buffer.set("Junk");
        state.cancel_rename();

        assert!(state.rename_target.get().is_none());
        let proj = state.canvas.project.get_untracked();
        let node = proj.screens[0].root.find_node(&child_id);
        // Node should not have been renamed since we cancelled.
        assert_eq!(node.and_then(|n| n.name.clone()), None);
    }

    // ── Reveal: ancestor expansion + visible-row indexing ────────────────

    /// Builds a known tree and returns it with the ids
    /// `[root, a, a1, a2, b]`:
    ///
    /// ```text
    /// root (VStack)
    /// ├─ a (HStack)
    /// │  ├─ a1 (Label)
    /// │  └─ a2 (Label)
    /// └─ b (Label)
    /// ```
    fn sample_tree() -> (WidgetNode, [String; 5]) {
        let a1 = WidgetNode::new(Widget::Label { text: "a1".into() });
        let a1_id = a1.id.0.clone();
        let a2 = WidgetNode::new(Widget::Label { text: "a2".into() });
        let a2_id = a2.id.0.clone();
        let a = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_child(a1)
            .with_child(a2);
        let a_id = a.id.0.clone();
        let b = WidgetNode::new(Widget::Label { text: "b".into() });
        let b_id = b.id.0.clone();
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(a)
            .with_child(b);
        let root_id = root.id.0.clone();
        (root, [root_id, a_id, a1_id, a2_id, b_id])
    }

    #[test]
    fn ancestor_hashes_root_has_none() {
        let (root, [root_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        assert!(ancestor_hashes(&root, &states, &root_id).is_empty());
    }

    #[test]
    fn ancestor_hashes_direct_child_is_root() {
        let (root, [root_id, a_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        assert_eq!(
            ancestor_hashes(&root, &states, &a_id),
            vec![hash_id(&root_id)]
        );
    }

    #[test]
    fn ancestor_hashes_nested_collects_full_path() {
        let (root, [root_id, a_id, a1_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        let got: HashSet<u64> = ancestor_hashes(&root, &states, &a1_id)
            .into_iter()
            .collect();
        let want: HashSet<u64> = [hash_id(&a_id), hash_id(&root_id)].into_iter().collect();
        assert_eq!(got, want);
    }

    #[test]
    fn ancestor_hashes_missing_node_is_empty() {
        let (root, _) = sample_tree();
        let states = BTreeMap::new();
        assert!(ancestor_hashes(&root, &states, "does-not-exist").is_empty());
    }

    #[test]
    fn visible_row_index_all_expanded_is_preorder() {
        let (root, [root_id, a_id, a1_id, a2_id, b_id]) = sample_tree();
        let states = BTreeMap::new();
        let expanded: HashSet<u64> = [hash_id(&root_id), hash_id(&a_id)].into_iter().collect();
        assert_eq!(
            visible_row_index(&root, &states, &expanded, &root_id),
            Some(0)
        );
        assert_eq!(visible_row_index(&root, &states, &expanded, &a_id), Some(1));
        assert_eq!(
            visible_row_index(&root, &states, &expanded, &a1_id),
            Some(2)
        );
        assert_eq!(
            visible_row_index(&root, &states, &expanded, &a2_id),
            Some(3)
        );
        assert_eq!(visible_row_index(&root, &states, &expanded, &b_id), Some(4));
    }

    #[test]
    fn visible_row_index_skips_collapsed_subtree() {
        // root expanded, `a` collapsed → rows: root(0), a(1), b(2); a's
        // children are not rendered and have no index.
        let (root, [root_id, a_id, a1_id, _a2_id, b_id]) = sample_tree();
        let states = BTreeMap::new();
        let expanded: HashSet<u64> = [hash_id(&root_id)].into_iter().collect();
        assert_eq!(visible_row_index(&root, &states, &expanded, &a_id), Some(1));
        assert_eq!(visible_row_index(&root, &states, &expanded, &b_id), Some(2));
        assert_eq!(visible_row_index(&root, &states, &expanded, &a1_id), None);
    }

    #[test]
    fn visible_row_index_collapsed_root_hides_descendants() {
        let (root, [root_id, a_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        let expanded: HashSet<u64> = HashSet::new();
        assert_eq!(
            visible_row_index(&root, &states, &expanded, &root_id),
            Some(0)
        );
        assert_eq!(visible_row_index(&root, &states, &expanded, &a_id), None);
    }

    #[test]
    fn reveal_selection_expands_ancestors() {
        let panel = test_panel();
        let (root, [root_id, a_id, a1_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        assert!(panel.expanded.get_untracked().is_empty());

        let sel: HashSet<String> = [a1_id.clone()].into_iter().collect();
        panel.reveal_selection(&root, &states, &sel, 28.0);

        let expanded = panel.expanded.get_untracked();
        assert!(
            expanded.contains(&hash_id(&a_id)),
            "parent must be expanded"
        );
        assert!(
            expanded.contains(&hash_id(&root_id)),
            "root must be expanded"
        );
        // The selected node itself isn't force-expanded — only its ancestors.
        assert!(!expanded.contains(&hash_id(&a1_id)));
    }

    #[test]
    fn reveal_selection_latches_per_selection() {
        let panel = test_panel();
        let (root, [_root_id, a_id, ..]) = sample_tree();
        let states = BTreeMap::new();
        let sel: HashSet<String> = [a_id.clone()].into_iter().collect();

        panel.reveal_selection(&root, &states, &sel, 28.0);
        assert_eq!(panel.last_revealed.get_untracked(), Some(a_id));

        // Re-revealing the same selection must be a no-op: collapse everything,
        // reveal again, and confirm nothing re-expands.
        panel.expanded.update(|s| s.clear());
        panel.reveal_selection(&root, &states, &sel, 28.0);
        assert!(
            panel.expanded.get_untracked().is_empty(),
            "an unchanged selection must not re-trigger reveal"
        );
    }

    #[test]
    fn reveal_selection_ignores_multiselect() {
        let panel = test_panel();
        let (root, [_root_id, a_id, _a1, _a2, b_id]) = sample_tree();
        let states = BTreeMap::new();
        let sel: HashSet<String> = [a_id, b_id].into_iter().collect();

        panel.reveal_selection(&root, &states, &sel, 28.0);

        assert!(
            panel.expanded.get_untracked().is_empty(),
            "multi-selection has no single focus to reveal"
        );
        assert_eq!(panel.last_revealed.get_untracked(), None);
    }

    #[test]
    fn reveal_selection_scrolls_offscreen_row_into_view() {
        let panel = test_panel();
        let (root, [_root_id, _a_id, _a1_id, _a2_id, b_id]) = sample_tree();
        let states = BTreeMap::new();

        // A one-row viewport over five rows of content, so the bottom row starts
        // off-screen. A manual clock makes the reveal's animated scroll advance
        // deterministically. `b` is a direct child of root, so revealing it
        // expands only root and lands `b` at visible row 2 (root=0, collapsed
        // `a`=1, b=2) — comfortably below the viewport.
        let mut scroll = ScrollState::new().with_manual_clock();
        scroll.set_vertical_bounds(5.0 * 28.0, 28.0);
        panel.scroll.scroll_signal().set(scroll);

        let sel: HashSet<String> = [b_id].into_iter().collect();
        panel.reveal_selection(&root, &states, &sel, 28.0);

        // Advance the scroll physics; the offset must move down from 0 to bring
        // the off-screen row into view. (Guards the scroll wiring itself, which
        // the viewport-less helper tests above can't exercise.)
        let mut scroll = panel.scroll.scroll_signal().get_untracked();
        for _ in 0..60 {
            scroll.advance_time(0.05);
            scroll.tick(0.05);
        }
        assert!(
            scroll.offset() > 0.0,
            "revealing an off-screen row must scroll it into view, got offset {}",
            scroll.offset()
        );
    }

    #[test]
    fn long_layer_names_scroll_horizontally_without_overlapping_rows() {
        use lumina::{Role, TextMeasurer, ViewTree};

        struct FixedCharMeasurer;
        impl TextMeasurer for FixedCharMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                _font_size: f32,
                line_height: f32,
                max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                let w = text.chars().count() as f32 * 8.0;
                match max_width {
                    Some(max_w) if w > max_w => (max_w, line_height * (w / max_w).ceil()),
                    _ => (w, line_height),
                }
            }
        }

        let state = test_panel();
        let mut row_a = WidgetNode::new(Widget::HStack { gap: Some(8.0) });
        row_a.name = Some("Design system tokens".into());
        let mut row_b = WidgetNode::new(Widget::HStack { gap: Some(8.0) });
        row_b.name = Some("API authentication flow".into());
        let mut tasks = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(row_a)
            .with_child(row_b);
        tasks.name = Some("Tasks".into());
        let tasks_hash = hash_id(&tasks.id.0);
        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(tasks);
        let root_hash = hash_id(&root.id.0);

        state.canvas.project.update(|p| p.screens[0].root = root);
        state
            .expanded
            .set([root_hash, tasks_hash].into_iter().collect());

        let view = View::new()
            .style(Style::new().width(200.0).height(400.0))
            .child(state.build());
        let mut tree = ViewTree::new(view).expect("tree panel");
        tree.compute_layout_with_text(200.0, 400.0, &mut FixedCharMeasurer)
            .expect("layout");

        let mut checked = 0usize;
        tree.for_each_view(|v| {
            if let Some(tc) = v.text_content()
                && (tc.text == "Design system tokens" || tc.text == "API authentication flow")
            {
                let bounds = tree.get_bounds(v.id()).expect("label bounds");
                assert!(
                    bounds.height <= 28.0,
                    "layer label '{}' wrapped to {}px tall",
                    tc.text,
                    bounds.height
                );
                let expected_w = tc.text.chars().count() as f32 * 8.0;
                assert!(
                    bounds.width >= expected_w - 1.0,
                    "layer label '{}' should keep its full readable width (~{}px) inside horizontal scroll, got {}px",
                    tc.text,
                    expected_w,
                    bounds.width
                );
                checked += 1;
            }
        });
        assert_eq!(checked, 2);

        let (content_w, _) = tree
            .content_size_by_key("layers-scroll-viewport")
            .expect("layers scroll viewport content size");
        assert!(
            content_w > 200.0,
            "wide layer names must expand horizontal scroll extent beyond 200px, got {content_w}"
        );

        // Tree items must stay strictly stacked without vertical overlap.
        let mut row_tops: Vec<(f32, f32)> = Vec::new();
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TreeItem
                && let Some(b) = tree.get_bounds(v.id())
            {
                row_tops.push((b.y, b.y + b.height));
            }
        });
        assert!(row_tops.len() >= 4);
        for pair in row_tops.windows(2) {
            assert!(
                pair[0].1 <= pair[1].0 + 0.5,
                "tree rows overlapped: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn clicking_open_parent_layer_selects_without_closing_it() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, ViewTree};

        struct FlatMeasurer;
        impl lumina::TextMeasurer for FlatMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _: Option<f32>,
                _: Option<u16>,
                _: Option<&str>,
            ) -> (f32, f32) {
                (text.chars().count() as f32 * font_size * 0.6, line_height)
            }
        }

        let state = test_panel();
        let mut child = WidgetNode::new(Widget::Label {
            text: "Title".into(),
        });
        child.name = Some("Title".into());
        let child_id = child.id.0.clone();

        let mut card = WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_child(child);
        card.name = Some("Card".into());
        let card_id = card.id.0.clone();
        let card_hash = hash_id(&card_id);

        let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(card);
        let root_hash = hash_id(&root.id.0);

        state.canvas.project.update(|p| p.screens[0].root = root);
        state
            .expanded
            .set([root_hash, card_hash].into_iter().collect());
        state.canvas.selection.set(HashSet::from([child_id]));

        let view = View::new()
            .style(Style::new().width(280.0).height(400.0))
            .child(state.build());
        let mut tree = ViewTree::new(view).expect("tree panel");
        tree.compute_layout_with_text(280.0, 400.0, &mut FlatMeasurer)
            .expect("layout");

        let mut card_row = None;
        let mut card_toggle = None;
        let mut action_buttons = Vec::new();
        tree.for_each_view(|v| {
            let a11y = v.a11y();
            if a11y.role == Role::TreeItem && a11y.label.as_deref() == Some("Card") {
                card_row = Some(v.id());
            } else if a11y.role == Role::Button && a11y.label.as_deref() == Some("Collapse Card") {
                card_toggle = Some(v.id());
            } else if a11y.role == Role::Button
                && matches!(
                    a11y.label.as_deref(),
                    Some("Hide" | "Show" | "Lock" | "Unlock")
                )
            {
                action_buttons.push((a11y.label.clone().unwrap_or_default(), v.id()));
            }
        });

        let card_toggle_id = card_toggle.expect("Collapse Card chevron");
        let toggle_bounds = tree.get_bounds(card_toggle_id).expect("chevron bounds");
        assert!(
            toggle_bounds.width >= 24.0 && toggle_bounds.height >= 24.0,
            "disclosure chevron must be at least 24x24px, got {}x{}",
            toggle_bounds.width,
            toggle_bounds.height
        );
        assert!(
            !action_buttons.is_empty(),
            "expected Hide/Lock action buttons on layer rows"
        );
        for (lbl, id) in action_buttons {
            let b = tree.get_bounds(id).expect("action button bounds");
            assert!(
                b.width >= 24.0 && b.height >= 24.0,
                "layer action button '{lbl}' must be at least 24x24px, got {}x{}",
                b.width,
                b.height
            );
        }

        let click = |tree: &mut ViewTree, id: lumina::ViewId| {
            let b = tree.get_bounds(id).expect("view bounds");
            let (x, y) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
            let mut ctx = InteractionContext::new();
            tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Up);
        };

        // Clicking the open parent row selects it and keeps it open.
        click(&mut tree, card_row.expect("Card row"));
        assert_eq!(
            state.canvas.selection.get_untracked(),
            HashSet::from([card_id.clone()]),
            "clicking the parent row must select it"
        );
        assert!(
            state.expanded.get_untracked().contains(&card_hash),
            "selecting an open parent layer must not close it"
        );

        // Clicking its disclosure chevron closes it while preserving selection.
        click(&mut tree, card_toggle_id);
        assert!(
            !state.expanded.get_untracked().contains(&card_hash),
            "clicking the disclosure chevron must close the parent layer"
        );
        assert_eq!(
            state.canvas.selection.get_untracked(),
            HashSet::from([card_id]),
            "clicking the disclosure chevron must keep the current selection"
        );
    }
}
