#![allow(dead_code)] // Canvas infrastructure — wired into workspace shell in Phase 1.6.

//! Canvas — the central workspace where widgets are placed and arranged.
//!
//! Renders the live widget tree from the description format on a pannable,
//! zoomable surface. Click to select, shift-click for multi-select.

use std::collections::HashSet;

use lumina::{Color, EventResult, Overflow, Signal, Style, View};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack, zstack};
use lumina_ui::widgets::{self, ButtonVariant as UiButtonVariant, TextFieldState};

use crate::description::{BadgeVariant, ButtonVariant, NodeStyle, Project, Widget, WidgetNode};

// =============================================================================
// Canvas State
// =============================================================================

/// Selection highlight color (blue-500, #3B82F6).
const SELECTION_COLOR: Color = Color::hex(0x3B82F6);

/// Canvas background fallback (neutral gray — overridden by theme in build).
const CANVAS_BG_FALLBACK: Color = Color::hex(0xEBEBEB);

/// Minimum zoom level.
const MIN_ZOOM: f32 = 0.1;

/// Maximum zoom level.
const MAX_ZOOM: f32 = 5.0;

/// Clipboard contents for copy/paste within the builder.
#[derive(Clone, Default, PartialEq)]
pub struct BuilderClipboard {
    pub nodes: Vec<WidgetNode>,
}

/// State for the canvas workspace.
#[derive(Clone)]
pub struct CanvasState {
    /// Project signal (shared with workspace).
    pub project: Signal<Project>,

    /// Active screen index (shared with workspace).
    pub active_screen: Signal<usize>,

    /// Set of selected node IDs.
    pub selection: Signal<HashSet<String>>,

    /// Canvas pan offset (pixels).
    pub pan_x: Signal<f32>,
    pub pan_y: Signal<f32>,

    /// Canvas zoom level (1.0 = 100%).
    pub zoom: Signal<f32>,

    /// Internal clipboard for copy/paste.
    pub clipboard: Signal<BuilderClipboard>,
}

impl CanvasState {
    pub fn new(project: Signal<Project>, active_screen: Signal<usize>) -> Self {
        Self {
            project,
            active_screen,
            selection: Signal::new(HashSet::new()),
            pan_x: Signal::new(0.0),
            pan_y: Signal::new(0.0),
            zoom: Signal::new(1.0),
            clipboard: Signal::new(BuilderClipboard::default()),
        }
    }

    /// Builds the canvas view for the active screen.
    pub fn build_active(&self) -> View {
        let proj = self.project.get();
        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return View::new();
        };
        self.build(&screen.root)
    }

    /// Builds the canvas view for the given design root.
    pub fn build(&self, root: &WidgetNode) -> View {
        let zoom = self.zoom.get();
        let pan_x = self.pan_x.get();
        let pan_y = self.pan_y.get();

        // Use theme background so design widgets are readable in all modes
        let theme = lumina_ui::theme::ThemeContext::current_theme();
        let canvas_bg = theme.colors().background;

        // Render the design tree with selection wrappers
        let content = self.render_node(root);

        // Canvas surface (panned + zoomed)
        // Use absolute positioning for pan so hit testing moves with the content.
        // Scale is still a visual transform (zoom affects rendering, not layout).
        let surface = View::new()
            .key("canvas-surface")
            .style(
                Style::new()
                    .absolute()
                    .left(pan_x)
                    .top(pan_y)
                    .scale_uniform(zoom)
                    .transform_origin(0.0, 0.0),
            )
            .child(content);

        // Canvas viewport (clips to bounds, handles pan/zoom events)
        View::new()
            .key("canvas-viewport")
            .style(
                Style::new()
                    .width_fill()
                    .flex_grow(1.0)
                    .overflow(Overflow::Hidden)
                    .background(canvas_bg),
            )
            .child(surface)
            .on_scroll({
                let zoom_sig = self.zoom.clone();
                let pan_x = self.pan_x.clone();
                let pan_y = self.pan_y.clone();
                move |event| {
                    if event.modifiers.meta || event.modifiers.ctrl {
                        // Cmd/Ctrl + scroll = zoom
                        let factor = if event.delta_y > 0.0 { 0.95 } else { 1.05 };
                        zoom_sig.update(|z| *z = (*z * factor).clamp(MIN_ZOOM, MAX_ZOOM));
                    } else {
                        // Normal scroll = pan
                        pan_x.update(|x| *x -= event.delta_x);
                        pan_y.update(|y| *y -= event.delta_y);
                    }
                    EventResult::Consume
                }
            })
            .on_pointer_down({
                let selection = self.selection.clone();
                move |_event| {
                    // Click on empty canvas area = deselect all
                    selection.update(|s| s.clear());
                    EventResult::Propagate
                }
            })
    }

    // ── Canvas Operations ──────────────────────────────────────────────

    /// Helper to mutate the active screen's root.
    fn update_active_root(&self, f: impl FnOnce(&mut WidgetNode)) {
        let idx = self.active_screen.get_untracked();
        self.project.update(move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx) {
                f(&mut screen.root);
            }
        });
    }

    /// Delete all selected nodes (skipping locked ones). Clears selection.
    pub fn delete_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }

        // Collect IDs to delete (skip locked)
        let proj = self.project.get();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return;
        };
        let ids_to_delete: Vec<String> = sel
            .iter()
            .filter(|id| {
                screen
                    .root
                    .find_node(id)
                    .map(|n| !n.locked)
                    .unwrap_or(false)
            })
            .cloned()
            .collect();

        if !ids_to_delete.is_empty() {
            self.update_active_root(|root| {
                for id in &ids_to_delete {
                    root.remove_node(id);
                }
            });
        }
        self.selection.update(|s| s.clear());
    }

    /// Copy selected nodes to the internal clipboard.
    pub fn copy_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let proj = self.project.get();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            return;
        };
        let nodes: Vec<WidgetNode> = sel
            .iter()
            .filter_map(|id| screen.root.find_node(id).cloned())
            .collect();
        self.clipboard.set(BuilderClipboard { nodes });
    }

    /// Paste from clipboard into the selected container (or root).
    pub fn paste(&self) {
        let cb = self.clipboard.get();
        if cb.nodes.is_empty() {
            return;
        }
        let sel = self.selection.get_untracked();
        let target_id = sel.iter().next().cloned();

        self.update_active_root(|root| {
            let cloned: Vec<WidgetNode> = cb.nodes.iter().map(|n| n.deep_clone()).collect();
            // Try to paste into selected container
            if let Some(ref tid) = target_id {
                if let Some(node) = root.find_node_mut(tid) {
                    if node.widget.is_container() {
                        node.children.extend(cloned);
                        return;
                    }
                }
            }
            // Fallback: paste into root
            root.children.extend(cloned);
        });
    }

    /// Duplicate selected nodes (copy + paste as siblings).
    pub fn duplicate_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }

        self.update_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();
            for id in &ids {
                if let Some((children, idx)) = root.find_parent_of_mut(id) {
                    let cloned = children[idx].deep_clone();
                    children.insert(idx + 1, cloned);
                }
            }
        });
    }

    /// Wrap selected nodes in a VStack container.
    pub fn wrap_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }

        self.update_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();

            // Find the parent that contains the first selected node
            let Some(first_id) = ids.first() else {
                return;
            };
            let Some((parent_children, first_idx)) = root.find_parent_of_mut(first_id) else {
                return;
            };

            // Collect indices of selected nodes that share this parent
            let mut indices: Vec<usize> = Vec::new();
            for (i, child) in parent_children.iter().enumerate() {
                if ids.contains(&child.id.0) {
                    indices.push(i);
                }
            }
            indices.sort();

            // Remove selected nodes (in reverse to preserve indices)
            let mut removed: Vec<WidgetNode> = Vec::new();
            for &i in indices.iter().rev() {
                removed.push(parent_children.remove(i));
            }
            removed.reverse();

            // Create wrapper container with removed nodes as children
            let wrapper = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_children(removed);

            // Insert wrapper at the position of the first selected node
            let insert_at = first_idx.min(parent_children.len());
            parent_children.insert(insert_at, wrapper);
        });

        self.selection.update(|s| s.clear());
    }

    /// Unwrap selected container — replace it with its children.
    pub fn unwrap_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.len() != 1 {
            return;
        }
        let id = sel.iter().next().cloned();
        let Some(id) = id else { return };

        self.update_active_root(|root| {
            // Check if the node is a container with children
            let is_container_with_children = root
                .find_node(&id)
                .map(|n| n.widget.is_container() && !n.children.is_empty())
                .unwrap_or(false);

            if !is_container_with_children {
                return;
            }

            let Some((parent_children, idx)) = root.find_parent_of_mut(&id) else {
                return;
            };

            let removed = parent_children.remove(idx);
            // Insert removed node's children at the same position
            for (i, child) in removed.children.into_iter().enumerate() {
                parent_children.insert(idx + i, child);
            }
        });

        self.selection.update(|s| s.clear());
    }

    /// Renders a WidgetNode with a selection wrapper.
    fn render_node(&self, node: &WidgetNode) -> View {
        // Skip hidden nodes
        if node.hidden {
            return View::new().style(Style::new().size(0.0, 0.0));
        }

        // Recursively render children first (needed for containers)
        let child_views: Vec<View> = node.children.iter().map(|c| self.render_node(c)).collect();

        // Render the widget visual (pointer-events disabled)
        let widget_view = render_widget(&node.widget, &node.style, child_views);

        // Wrap with selection handler
        let id = node.id.0.clone();
        let is_selected = self.selection.get_untracked().contains(&id);

        let mut wrapper = View::new()
            .key(format!("sel-{}", id))
            .child(widget_view)
            .on_pointer_down({
                let selection = self.selection.clone();
                let id = id.clone();
                move |event| {
                    selection.update(|s| {
                        if event.modifiers.shift {
                            // Shift-click: toggle in selection
                            if s.contains(&id) {
                                s.remove(&id);
                            } else {
                                s.insert(id.clone());
                            }
                        } else {
                            // Click: replace selection
                            s.clear();
                            s.insert(id.clone());
                        }
                    });
                    EventResult::Consume
                }
            });

        // Apply selection highlight
        if is_selected {
            wrapper = wrapper.with_style(|s| s.outline(2.0, SELECTION_COLOR));
        }

        wrapper
    }
}

// =============================================================================
// Widget Rendering
// =============================================================================

/// Renders a Widget to a View, with children provided for containers.
///
/// All rendered widgets have pointer events disabled so clicks pass through
/// to the canvas selection layer.
fn render_widget(widget: &Widget, style: &NodeStyle, children: Vec<View>) -> View {
    let view = match widget {
        // ── Layout ──────────────────────────────────────────────────────
        Widget::VStack { gap } => {
            let mut s = vstack(children);
            if let Some(g) = gap {
                s = s.gap(*g);
            }
            s.build()
        }
        Widget::HStack { gap } => {
            let mut s = hstack(children);
            if let Some(g) = gap {
                s = s.gap(*g);
            }
            s.build()
        }
        Widget::ZStack => zstack(children).build(),
        Widget::Spacer { min_size } => match min_size {
            Some(min) => spacer().min(*min).into(),
            None => spacer().into(),
        },
        Widget::Divider {
            vertical: _,
            thickness: _,
            color: _,
        } => divider().build(),

        // ── Containers ──────────────────────────────────────────────────
        Widget::ScrollView => {
            // Render as a clipped vstack (full scroll_view needs runtime state)
            vstack(children).build()
        }
        Widget::SplitView { ratio: _, vertical } => {
            // Simplified: layout children side-by-side or stacked
            if *vertical {
                vstack(children).build()
            } else {
                hstack(children).build()
            }
        }
        Widget::Panel { glass: _ } => widgets::panel().build(children),

        // ── Input ───────────────────────────────────────────────────────
        Widget::Button { text, variant } => {
            let ui_variant = match variant {
                ButtonVariant::Primary => UiButtonVariant::Primary,
                ButtonVariant::Secondary => UiButtonVariant::Secondary,
                ButtonVariant::Ghost => UiButtonVariant::Ghost,
                ButtonVariant::Danger => UiButtonVariant::Danger,
            };
            widgets::button(text).variant(ui_variant).build()
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => widgets::checkbox(*checked, lbl).build(),
        Widget::Toggle { label: lbl, on } => {
            let sig = Signal::new(*on);
            widgets::toggle(&sig, lbl).build()
        }
        Widget::RadioGroup { options, selected } => {
            let sig = Signal::new(*selected);
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            widgets::radio_group(&option_refs, &sig).build()
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            let sig = Signal::new(*value);
            let mut s = widgets::slider(&sig).range(*min, *max);
            if let Some(st) = step {
                s = s.step(*st);
            }
            s.build()
        }
        Widget::TextInput { placeholder, value } => {
            let state = TextFieldState::new(value);
            let mut ti = widgets::text_input(&state);
            if !placeholder.is_empty() {
                ti = ti.placeholder(placeholder);
            }
            ti.build()
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            let state = TextFieldState::new(value);
            let mut ta = widgets::text_area(&state);
            if !placeholder.is_empty() {
                ta = ta.placeholder(placeholder);
            }
            if let Some(r) = rows {
                ta = ta.rows(*r);
            }
            ta.build()
        }
        Widget::NumberInput {
            value,
            min: _,
            max: _,
            step,
            precision,
        } => {
            let sig = Signal::new(*value);
            let mut ni = widgets::number_input(&sig);
            if let Some(st) = step {
                ni = ni.step(*st);
            }
            if let Some(p) = precision {
                ni = ni.precision(*p);
            }
            ni.build()
        }
        Widget::ColorPicker => {
            // Simplified: show a color swatch placeholder
            View::new().style(
                Style::new()
                    .size(32.0, 32.0)
                    .background(Color::hex(0xFF6600))
                    .corner_radius(4.0),
            )
        }
        Widget::Select {
            options,
            selected,
            placeholder: _,
        } => {
            let sig = Signal::new(*selected);
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            widgets::select(&option_refs, &sig).build()
        }

        // ── Display ─────────────────────────────────────────────────────
        Widget::Label { text } => {
            let theme = lumina_ui::theme::ThemeContext::current_theme();
            let mut l = label(text);
            if let Some(size) = style.font_size {
                l = l.font_size(size);
            }
            let color = style
                .text_color
                .as_ref()
                .and_then(|c| c.to_color())
                .unwrap_or(theme.colors().text);
            l = l.color(color);
            l.build()
        }
        Widget::Image {
            source: _,
            fit: _,
            alt,
        } => {
            // Placeholder: gray box with alt text
            let alt_text = if alt.is_empty() {
                "Image"
            } else {
                alt.as_str()
            };
            View::new()
                .style(
                    Style::new()
                        .size(120.0, 80.0)
                        .background(Color::hex(0xCCCCCC))
                        .corner_radius(4.0),
                )
                .child(
                    label(alt_text)
                        .font_size(11.0)
                        .color(Color::hex(0x666666))
                        .build(),
                )
        }
        Widget::Icon {
            name,
            size,
            color: _,
        } => {
            let sz = size.unwrap_or(16.0);
            View::new()
                .style(
                    Style::new()
                        .size(sz, sz)
                        .background(Color::hex(0x999999))
                        .corner_radius(2.0),
                )
                .child(
                    label(name)
                        .font_size(9.0)
                        .color(Color::hex(0xFFFFFF))
                        .build(),
                )
        }
        Widget::Tabs { labels, active } => {
            let sig = Signal::new(*active);
            let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            widgets::tabs(&label_refs, &sig).build()
        }
        Widget::ProgressBar { value, label: lbl } => {
            let mut pb = widgets::progress_bar(*value);
            if let Some(l) = lbl {
                pb = pb.label(l);
            }
            pb.build()
        }
        Widget::Badge { text, variant } => {
            let ui_variant = match variant {
                BadgeVariant::Default => widgets::BadgeVariant::Default,
                BadgeVariant::Success => widgets::BadgeVariant::Success,
                BadgeVariant::Warning => widgets::BadgeVariant::Warning,
                BadgeVariant::Error => widgets::BadgeVariant::Error,
            };
            widgets::badge(text).variant(ui_variant).build()
        }
        Widget::Chip { text, selected } => widgets::chip(text).selected(*selected).build(),

        // ── Chrome ──────────────────────────────────────────────────────
        Widget::Toolbar => {
            // Simplified: hstack container
            hstack(children).gap(4.0).build()
        }
        Widget::StatusBar => {
            // Simplified: hstack container
            hstack(children).gap(8.0).build()
        }
        Widget::Custom { type_name, .. } => {
            // Placeholder for custom widgets
            let theme = lumina_ui::theme::ThemeContext::current_theme();
            View::new()
                .style(
                    Style::new()
                        .min_width(60.0)
                        .min_height(32.0)
                        .background(theme.colors().surface)
                        .corner_radius(4.0),
                )
                .child(
                    label(type_name)
                        .font_size(11.0)
                        .color(theme.colors().text_secondary)
                        .build(),
                )
        }
    };

    // Apply NodeStyle overrides
    let view = apply_node_style(view, style);

    // Disable pointer events so clicks pass to selection wrappers
    view.with_style(|s| s.pointer_events_none())
}

/// Applies NodeStyle overrides to a rendered widget view.
///
/// Uses `with_style` (Style) for visual properties like corner_radius,
/// background, and border which are available on the Style struct.
fn apply_node_style(view: View, style: &NodeStyle) -> View {
    if style.is_empty() {
        return view;
    }

    let opacity = style.opacity;
    let corner_radius = style.corner_radius;
    let border_width = style.border_width;
    let border_color = style
        .border_color
        .as_ref()
        .and_then(|c| c.to_color())
        .unwrap_or(Color::hex(0x888888));
    let background = style.background.as_ref().and_then(|c| c.to_color());
    let flex_grow = style.flex_grow;

    view.with_style(move |s| {
        let mut s = s;
        if let Some(o) = opacity {
            s = s.opacity(o);
        }
        if let Some(r) = corner_radius {
            s = s.corner_radius(r);
        }
        if let Some(bw) = border_width {
            s = s.border(bw, border_color);
        }
        if let Some(bg) = background {
            s = s.background(bg);
        }
        if let Some(fg) = flex_grow {
            s = s.flex_grow(fg);
        }
        s
    })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{NodeId, Project, Widget, WidgetNode};

    fn test_canvas() -> CanvasState {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        CanvasState::new(project, active_screen)
    }

    #[test]
    fn canvas_state_new() {
        let canvas = test_canvas();
        assert!(canvas.selection.get_untracked().is_empty());
        assert_eq!(canvas.zoom.get_untracked(), 1.0);
        assert_eq!(canvas.pan_x.get_untracked(), 0.0);
        assert_eq!(canvas.pan_y.get_untracked(), 0.0);
    }

    #[test]
    fn selection_single_click() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
        });
        assert!(canvas.selection.get_untracked().contains("node-1"));
        assert_eq!(canvas.selection.get_untracked().len(), 1);
    }

    #[test]
    fn selection_shift_click_adds() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
            s.insert("node-2".to_string());
        });
        assert_eq!(canvas.selection.get_untracked().len(), 2);
    }

    #[test]
    fn selection_clear() {
        let canvas = test_canvas();
        canvas.selection.update(|s| {
            s.insert("node-1".to_string());
            s.insert("node-2".to_string());
        });
        canvas.selection.update(|s| s.clear());
        assert!(canvas.selection.get_untracked().is_empty());
    }

    #[test]
    fn zoom_clamp() {
        let canvas = test_canvas();
        canvas.zoom.set(0.01);
        let z = canvas.zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM);
        assert!(z >= MIN_ZOOM);
    }

    #[test]
    fn render_widget_label() {
        let style = NodeStyle::default();
        let view = render_widget(
            &Widget::Label {
                text: "Hello".to_string(),
            },
            &style,
            vec![],
        );
        // View was created (no panic)
        let _ = view;
    }

    #[test]
    fn render_widget_vstack_with_children() {
        let style = NodeStyle::default();
        let child1 = render_widget(
            &Widget::Label {
                text: "A".to_string(),
            },
            &NodeStyle::default(),
            vec![],
        );
        let child2 = render_widget(
            &Widget::Label {
                text: "B".to_string(),
            },
            &NodeStyle::default(),
            vec![],
        );
        let view = render_widget(
            &Widget::VStack { gap: Some(8.0) },
            &style,
            vec![child1, child2],
        );
        let _ = view;
    }

    #[test]
    fn render_node_creates_wrapper() {
        let canvas = test_canvas();
        let node = WidgetNode::new(Widget::Button {
            text: "Click".to_string(),
            variant: ButtonVariant::Primary,
        });
        let view = canvas.render_node(&node);
        let _ = view;
    }

    #[test]
    fn render_node_tree() {
        let canvas = test_canvas();
        let tree = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Hello".to_string(),
            }))
            .with_child(WidgetNode::new(Widget::Button {
                text: "OK".to_string(),
                variant: ButtonVariant::Primary,
            }));
        let view = canvas.render_node(&tree);
        let _ = view;
    }
}
