//! Tree Panel ("Layers") — hierarchical view of the active screen's widget tree.
//!
//! Shows the full widget tree with expand/collapse, click-to-select (synced with
//! the canvas selection), and per-node visibility/lock toggles.
//!
//! Built on top of lumina-ui's `tree_view` widget with `trailing_actions` for
//! the visibility and lock toggles.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use lumina::{Color, CursorStyle, EventResult, Role, Signal, TextureId, View};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::label;
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{panel, scroll_view, tree_view, IconSource, TreeNode};
use lumina_ui::ScrollState;

use crate::description::{Project, WidgetNode};
use crate::icons::TreeIcons;
use crate::undo::UndoStack;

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
#[derive(Clone)]
pub struct TreePanelState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,

    /// Expanded node IDs (hashed u64 keys, matching tree_view's ID space).
    expanded: Signal<HashSet<u64>>,

    /// Scroll state for the tree content.
    pub scroll: Signal<ScrollState>,
}

impl TreePanelState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
    ) -> Self {
        Self {
            project,
            active_screen,
            selection,
            undo,
            expanded: Signal::new(HashSet::new()),
            scroll: Signal::new(ScrollState::new()),
        }
    }

    /// Builds the tree panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();
        let body = theme.font_size();
        let small = theme.small_size();

        let proj = self.project.get();
        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return panel()
                .corner_radius(0.0)
                .build(vec![label("No screen")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build()])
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
        let canvas_sel = self.selection.get();
        let selected_hash = canvas_sel
            .iter()
            .next()
            .map(|s| hash_id(s));

        // Resolve icon sets from ambient state.
        let widget_icons = WidgetIcons::current();
        let tree_icons = TreeIcons::current();

        // Header
        let header = label("Layers")
            .font_size(body)
            .color(tc.text)
            .build()
            .role(Role::Heading { level: 2 });

        // Build the tree_view.
        let mut tv = tree_view(&tree_nodes, move |data: &NodeData, _depth, is_selected| {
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
            let selection = self.selection.clone();
            let id_map = id_map.clone();
            move |hash_id: u64| {
                if let Some(string_id) = id_map.get(&hash_id) {
                    selection.set(HashSet::from([string_id.clone()]));
                }
            }
        })
        .trailing_actions({
            let project = self.project.clone();
            let active_screen = self.active_screen.clone();
            let undo = self.undo.clone();
            move |data: &NodeData, _depth, _is_selected| {
                let eye_icon = build_action_icon(
                    widget_icons.as_ref(),
                    if data.hidden { ActionIcon::EyeOff } else { ActionIcon::Eye },
                    if data.hidden { tc.text_secondary.with_alpha(0.35) } else { tc.text_secondary },
                );
                let lock_icon = build_action_icon(
                    widget_icons.as_ref(),
                    if data.locked { ActionIcon::Lock } else { ActionIcon::Unlock },
                    if data.locked { tc.text_secondary } else { tc.text_secondary.with_alpha(0.35) },
                );

                let node_id = data.node_id.clone();
                let eye_btn = eye_icon
                    .with_style(|s| s.cursor(CursorStyle::Pointer))
                    .on_click_event({
                        let project = project.clone();
                        let active_screen = active_screen.clone();
                        let undo = undo.clone();
                        let id = node_id.clone();
                        move |_| {
                            undo.borrow_mut().push(project.get_untracked());
                            let idx = active_screen.get_untracked();
                            let id = id.clone();
                            project.update(move |proj| {
                                if let Some(screen) = proj.screens.get_mut(idx) {
                                    if let Some(node) = screen.root.find_node_mut(&id) {
                                        node.hidden = !node.hidden;
                                    }
                                }
                            });
                            EventResult::Consume
                        }
                    })
                    .role(Role::Button)
                    .label(if data.hidden { "Show" } else { "Hide" });

                let lock_btn = lock_icon
                    .with_style(|s| s.cursor(CursorStyle::Pointer))
                    .on_click_event({
                        let project = project.clone();
                        let active_screen = active_screen.clone();
                        let undo = undo.clone();
                        let id = data.node_id.clone();
                        move |_| {
                            undo.borrow_mut().push(project.get_untracked());
                            let idx = active_screen.get_untracked();
                            let id = id.clone();
                            project.update(move |proj| {
                                if let Some(screen) = proj.screens.get_mut(idx) {
                                    if let Some(node) = screen.root.find_node_mut(&id) {
                                        node.locked = !node.locked;
                                    }
                                }
                            });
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

        panel()
            .corner_radius(0.0)
            .build(vec![header, scrollable])
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(60.0))
            .role(Role::Navigation)
            .label("Layers")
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
fn build_action_icon(
    widget_icons: Option<&WidgetIcons>,
    which: ActionIcon,
    color: Color,
) -> View {
    let texture: Option<TextureId> = widget_icons.map(|icons| match which {
        ActionIcon::Eye => icons.eye,
        ActionIcon::EyeOff => icons.eye_off,
        ActionIcon::Lock => icons.lock,
        ActionIcon::Unlock => icons.unlock,
    });

    if let Some(tex) = texture {
        View::new()
            .image_template(tex)
            .with_style(move |s| {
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

    #[test]
    fn tree_panel_state_starts_with_empty_expanded() {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));

        let state = TreePanelState::new(project, active_screen, selection, undo);
        assert!(state.expanded.get().is_empty());
    }
}
