//! Tree Panel ("Layers") — hierarchical view of the active screen's widget tree.
//!
//! Shows the full widget tree with expand/collapse, click-to-select (synced with
//! the canvas selection), per-node visibility/lock toggles, right-click context
//! menu for edit operations, and inline rename via double-click or the context
//! menu.
//!
//! Built on top of lumina-ui's `tree_view` widget with `trailing_actions` for
//! the visibility and lock toggles, and `on_context_menu` for the layer actions.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use lumina::{Color, CursorStyle, EventResult, Role, Signal, TextureId, View};
use lumina_ui::ScrollState;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::label;
use lumina_ui::overlay::{Alignment, ContextMenuRegistration, OverlayRegistration};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{
    MenuEntry, TextFieldState, TreeNode, menu, menu_item, menu_separator, panel, scroll_view,
    text_input, tree_view,
};

use crate::canvas::CanvasState;
use crate::description::{Widget, WidgetNode};
use crate::icons::TreeIcons;

// =============================================================================
// Constants
// =============================================================================

/// Size of action icons (eye, lock) in tree rows.
const ACTION_ICON_SIZE: f32 = 14.0;

// =============================================================================
// Node Data
// =============================================================================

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
    /// Whether this node is hidden.
    hidden: bool,
    /// Whether this node is locked.
    locked: bool,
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

    /// Scroll state for the tree content.
    pub scroll: Signal<ScrollState>,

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
}

impl TreePanelState {
    pub fn new(canvas: CanvasState) -> Self {
        Self {
            canvas,
            expanded: Signal::new(HashSet::new()),
            scroll: Signal::new(ScrollState::new()),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
            rename_target: Signal::new(None),
            rename_buffer: TextFieldState::new(""),
        }
    }

    /// Starts an inline rename for the given node. Seeds the rename buffer
    /// with the node's current display name so the user can edit in place.
    pub fn begin_rename(&self, node_id: &str) {
        let proj = self.canvas.project.get_untracked();
        let idx = self.canvas.active_screen.get_untracked();
        let name = proj
            .screens
            .get(idx)
            .and_then(|s| s.root.find_node(node_id))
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

    /// Builds the tree panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();
        let body = theme.font_size();
        let small = theme.small_size();

        let proj = self.canvas.project.get();
        let idx = self.canvas.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return panel()
                .corner_radius(0.0)
                .build(vec![
                    label("No screen")
                        .font_size(small)
                        .color(tc.text_secondary)
                        .build(),
                ])
                .with_style(|s| s.width_percent(100.0));
        };

        // Convert WidgetNode tree → TreeNode<NodeData> tree.
        let mut id_map: HashMap<u64, String> = HashMap::new();
        let tree_nodes = vec![convert_node(&screen.root, &mut id_map)];

        // Auto-expand the root node on first render.
        let root_hash = hash_id(&screen.root.id.0);
        if !self.expanded.get_untracked().contains(&root_hash) {
            self.expanded.update(|set| {
                set.insert(root_hash);
            });
        }

        // Map canvas string selection → tree_view u64 selection.
        let canvas_sel = self.canvas.selection.get();
        let selected_hash = canvas_sel.iter().next().map(|s| hash_id(s));

        // Resolve icon sets from ambient state.
        let widget_icons = WidgetIcons::current();
        let tree_icons = TreeIcons::current();

        // Header
        let header = label("Layers")
            .font_size(body)
            .color(tc.text)
            .build()
            .role(Role::Heading { level: 2 });

        // Snapshot the current rename target so the row renderer below can
        // check membership without re-reading the signal per row.
        let rename_target = self.rename_target.get();
        let rename_buffer = self.rename_buffer.clone();
        let panel_for_row = self.clone();

        // Build the tree_view.
        let mut tv = tree_view(&tree_nodes, move |data: &NodeData, _depth, is_selected| {
            // If this row is the rename target, swap the label for an inline
            // text_input. The wrapping view intercepts Escape to cancel.
            if rename_target.as_deref() == Some(data.node_id.as_str()) {
                let panel = panel_for_row.clone();
                let input = text_input(&rename_buffer)
                    .request_focus()
                    .on_submit({
                        let panel = panel.clone();
                        move |_text: &str| panel.commit_rename()
                    })
                    .on_blur({
                        let panel = panel.clone();
                        move || panel.commit_rename()
                    })
                    .build()
                    .with_style(|s| s.width_percent(100.0).flex_grow(1.0));
                return input;
            }

            let color = if data.hidden {
                tc.text_secondary.with_alpha(0.5)
            } else if is_selected {
                Color::WHITE
            } else {
                tc.text
            };
            label(&data.display_name)
                .font_size(small)
                .color(color)
                .build()
        })
        .expanded_signal(self.expanded.clone())
        .on_select({
            let selection = self.canvas.selection.clone();
            let panel = self.clone();
            let id_map = id_map.clone();
            move |hash_id: u64| {
                // A click on a different row while a rename is in progress
                // commits the rename (Finder-style) rather than dropping it.
                panel.commit_rename();
                if let Some(string_id) = id_map.get(&hash_id) {
                    selection.set(HashSet::from([string_id.clone()]));
                }
            }
        })
        .on_context_menu({
            let panel = self.clone();
            let id_map = id_map.clone();
            move |hash_id: u64, event| {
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
            }
        })
        .trailing_actions({
            let canvas = self.canvas.clone();
            move |data: &NodeData, _depth, _is_selected| {
                let eye_icon = build_action_icon(
                    widget_icons.as_ref(),
                    if data.hidden {
                        ActionIcon::EyeOff
                    } else {
                        ActionIcon::Eye
                    },
                    if data.hidden {
                        tc.text_secondary.with_alpha(0.35)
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
                        tc.text_secondary.with_alpha(0.35)
                    },
                );

                let node_id = data.node_id.clone();
                let eye_btn = eye_icon
                    .with_style(|s| s.cursor(CursorStyle::Pointer))
                    .on_click_event({
                        let canvas = canvas.clone();
                        let id = node_id.clone();
                        move |_| {
                            canvas.toggle_hide(&id);
                            EventResult::Consume
                        }
                    })
                    .role(Role::Button)
                    .label(if data.hidden { "Show" } else { "Hide" });

                let lock_btn = lock_icon
                    .with_style(|s| s.cursor(CursorStyle::Pointer))
                    .on_click_event({
                        let canvas = canvas.clone();
                        let id = data.node_id.clone();
                        move |_| {
                            canvas.toggle_lock(&id);
                            EventResult::Consume
                        }
                    })
                    .role(Role::Button)
                    .label(if data.locked { "Unlock" } else { "Lock" });

                vec![eye_btn, lock_btn]
            }
        })
        .a11y_label(|data: &NodeData| data.display_name.clone());

        // Wire type icons via node_icon callback.
        if let Some(ref ti) = tree_icons {
            let ti = ti.clone();
            tv = tv.node_icon(move |data: &NodeData, _has_children| {
                ti.for_widget_type(data.type_name)
            });
        }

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
            .scroll(&self.scroll)
            .key_prefix("layers")
            .external_bounds()
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));

        // ── Shared context menu (single registration for the whole panel) ──
        let ctx_registration = self.build_context_menu_registration();

        panel()
            .corner_radius(0.0)
            .build(vec![header, scrollable])
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(60.0))
            .user_data(ctx_registration)
            .role(Role::Navigation)
            .label("Layers")
    }

    /// Builds the ContextMenuRegistration for the layers panel. The content
    /// closure rebuilds the menu each time it opens so labels stay in sync
    /// with the current node state (lock/hide) and available screens.
    fn build_context_menu_registration(&self) -> OverlayRegistration {
        #[allow(clippy::arc_with_non_send_sync)]
        let content: Arc<dyn Fn() -> View> = {
            let panel = self.clone();
            Arc::new(move || panel.build_context_menu_content())
        };

        OverlayRegistration::ContextMenu(ContextMenuRegistration {
            visible: self.ctx_visible.clone(),
            position: self.ctx_position.clone(),
            content,
            placement: Alignment::BottomStart,
            offset: 0.0,
            flip: true,
            dismiss_on_outside: true,
        })
    }

    /// Builds the context menu items for the currently targeted node.
    /// Mirrors the canvas context menu so the two panels offer the same
    /// operations, with an extra Rename action and a Move to Screen submenu.
    fn build_context_menu_content(&self) -> View {
        let canvas = self.canvas.clone();
        let target = self.ctx_target.get_untracked();
        let has_clipboard = !canvas.clipboard.get_untracked().nodes.is_empty();
        let close_signal = self.ctx_visible.clone();

        let items: Vec<MenuEntry> = if let Some(ref nid) = target {
            let proj = canvas.project.get_untracked();
            let idx = canvas.active_screen.get_untracked();
            let (is_container, is_locked, is_hidden) = proj
                .screens
                .get(idx)
                .and_then(|s| s.root.find_node(nid))
                .map(|n| (n.widget.is_container(), n.locked, n.hidden))
                .unwrap_or((false, false, false));
            let lock_label = if is_locked { "Unlock" } else { "Lock" };
            let hide_label = if is_hidden { "Show" } else { "Hide" };

            // Move-to-Screen submenu: one entry per other screen, disabled
            // if the target is the screen root (root can't be moved).
            let is_root = proj
                .screens
                .get(idx)
                .map(|s| s.root.id.0 == *nid)
                .unwrap_or(false);
            let screen_entries: Vec<MenuEntry> = proj
                .screens
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != idx)
                .map(|(target_idx, screen)| {
                    let c = canvas.clone();
                    let id = nid.clone();
                    menu_item(&screen.name)
                        .action(move || c.move_node_to_screen(&id, target_idx))
                        .into()
                })
                .collect();
            let has_other_screens = !screen_entries.is_empty();

            let nid_owned = nid.clone();

            let mut entries: Vec<MenuEntry> = vec![
                menu_item("Cut")
                    .shortcut("\u{2318}X")
                    .action({
                        let c = canvas.clone();
                        move || c.cut_selected()
                    })
                    .into(),
                menu_item("Copy")
                    .shortcut("\u{2318}C")
                    .action({
                        let c = canvas.clone();
                        move || c.copy_selected()
                    })
                    .into(),
                menu_item("Paste")
                    .shortcut("\u{2318}V")
                    .disabled(!has_clipboard)
                    .action({
                        let c = canvas.clone();
                        move || c.paste()
                    })
                    .into(),
                menu_item("Duplicate")
                    .shortcut("\u{2318}D")
                    .action({
                        let c = canvas.clone();
                        move || c.duplicate_selected()
                    })
                    .into(),
                menu_item("Delete")
                    .shortcut("\u{232B}")
                    .action({
                        let c = canvas.clone();
                        move || c.delete_selected()
                    })
                    .into(),
                menu_separator(),
                menu_item("Rename\u{2026}")
                    .disabled(is_root)
                    .action({
                        let panel = self.clone();
                        let id = nid_owned.clone();
                        move || panel.begin_rename(&id)
                    })
                    .into(),
            ];

            // Move to Screen submenu — only shown when there's somewhere to
            // move to and the target isn't the screen root.
            if has_other_screens && !is_root {
                entries.push(menu_item("Move to Screen").submenu(screen_entries).into());
            }

            entries.push(menu_separator());
            entries.extend([
                menu_item("Wrap in VStack")
                    .shortcut("\u{2318}G")
                    .action({
                        let c = canvas.clone();
                        move || c.wrap_selected_in(Widget::VStack { gap: Some(8.0) })
                    })
                    .into(),
                menu_item("Wrap in HStack")
                    .action({
                        let c = canvas.clone();
                        move || c.wrap_selected_in(Widget::HStack { gap: Some(8.0) })
                    })
                    .into(),
                menu_item("Wrap in ZStack")
                    .action({
                        let c = canvas.clone();
                        move || c.wrap_selected_in(Widget::ZStack)
                    })
                    .into(),
                menu_item("Wrap in Panel")
                    .action({
                        let c = canvas.clone();
                        move || c.wrap_selected_in(Widget::Panel { glass: None })
                    })
                    .into(),
                menu_item("Unwrap")
                    .shortcut("\u{21E7}\u{2318}G")
                    .disabled(!is_container)
                    .action({
                        let c = canvas.clone();
                        move || c.unwrap_selected()
                    })
                    .into(),
                menu_separator(),
                menu_item(lock_label)
                    .action({
                        let c = canvas.clone();
                        let id = nid_owned.clone();
                        move || c.toggle_lock(&id)
                    })
                    .into(),
                menu_item(hide_label)
                    .action({
                        let c = canvas.clone();
                        let id = nid_owned;
                        move || c.toggle_hide(&id)
                    })
                    .into(),
            ]);
            entries
        } else {
            // Nothing targeted — just paste (mirrors the canvas fallback).
            vec![
                menu_item("Paste")
                    .shortcut("\u{2318}V")
                    .disabled(!has_clipboard)
                    .action({
                        let c = canvas.clone();
                        move || c.paste()
                    })
                    .into(),
            ]
        };

        menu(items).close_signal(&close_signal).build()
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

/// Recursively converts a `WidgetNode` tree to a `TreeNode<NodeData>` tree.
fn convert_node(node: &WidgetNode, id_map: &mut HashMap<u64, String>) -> TreeNode<NodeData> {
    let hash = hash_id(&node.id.0);
    id_map.insert(hash, node.id.0.clone());

    let data = NodeData {
        node_id: node.id.0.clone(),
        display_name: node.display_name().to_string(),
        type_name: node.widget.type_name(),
        hidden: node.hidden,
        locked: node.locked,
    };

    let children: Vec<TreeNode<NodeData>> = node
        .children
        .iter()
        .map(|child| convert_node(child, id_map))
        .collect();

    if children.is_empty() {
        TreeNode::leaf(hash, data)
    } else {
        TreeNode::new(hash, data).children(children)
    }
}

/// Which action icon to render.
enum ActionIcon {
    Eye,
    EyeOff,
    Lock,
    Unlock,
}

/// Builds an action icon view from WidgetIcons texture or a minimal fallback.
fn build_action_icon(widget_icons: Option<&WidgetIcons>, which: ActionIcon, color: Color) -> View {
    let texture: Option<TextureId> = widget_icons.map(|icons| match which {
        ActionIcon::Eye => icons.eye,
        ActionIcon::EyeOff => icons.eye_off,
        ActionIcon::Lock => icons.lock,
        ActionIcon::Unlock => icons.unlock,
    });

    if let Some(tex) = texture {
        View::new().image_template(tex).with_style(move |s| {
            s.background(color)
                .width(ACTION_ICON_SIZE)
                .height(ACTION_ICON_SIZE)
        })
    } else {
        // Minimal fallback dot.
        View::new().with_style(move |s| {
            s.background(color.with_alpha(0.5))
                .width(ACTION_ICON_SIZE * 0.5)
                .height(ACTION_ICON_SIZE * 0.5)
                .corner_radius(ACTION_ICON_SIZE * 0.25)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{Project, Widget, WidgetNode};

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
            }));

        let mut id_map = HashMap::new();
        let tree = convert_node(&root, &mut id_map);

        assert_eq!(tree.children.len(), 2);
        assert_eq!(id_map.len(), 3);
        assert_eq!(tree.data.type_name, "VStack");
        assert_eq!(tree.children[0].data.type_name, "Label");
        assert_eq!(tree.children[1].data.type_name, "Button");
    }

    fn test_panel() -> TreePanelState {
        use std::cell::RefCell;
        use std::rc::Rc;
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(crate::undo::UndoStack::new()));
        let canvas = CanvasState::new(project, active_screen, undo);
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
}
