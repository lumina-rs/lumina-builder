//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

use lumina::{Signal, Style, View};
use lumina_ui::layout::label;
use lumina_ui::widgets::{ToolbarItem, panel, split_view, status_bar, toolbar};

use crate::canvas::CanvasState;
use crate::description::{ButtonVariant, Widget, WidgetNode};

// =============================================================================
// Sample Design
// =============================================================================

/// Creates a sample design tree for initial canvas content.
pub fn sample_design() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Welcome to My App".to_string(),
        }))
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_child(WidgetNode::new(Widget::Label {
                    text: "Username".to_string(),
                }))
                .with_child(WidgetNode::new(Widget::TextInput {
                    placeholder: "Enter your name".to_string(),
                    value: String::new(),
                })),
        )
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_child(WidgetNode::new(Widget::Label {
                    text: "Theme".to_string(),
                }))
                .with_child(WidgetNode::new(Widget::Select {
                    options: vec!["Light".into(), "Dark".into(), "System".into()],
                    selected: Some(0),
                    placeholder: "Choose...".into(),
                })),
        )
        .with_child(WidgetNode::new(Widget::Checkbox {
            label: "Remember me".to_string(),
            checked: true,
        }))
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Cancel".to_string(),
                    variant: ButtonVariant::Ghost,
                }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Sign In".to_string(),
                    variant: ButtonVariant::Primary,
                })),
        )
}

// =============================================================================
// Workspace
// =============================================================================

/// Workspace state — owns the canvas and design document.
#[derive(Clone)]
pub struct Workspace {
    /// The design being edited.
    pub document: Signal<WidgetNode>,

    /// Canvas state (pan, zoom, selection).
    pub canvas: CanvasState,
}

impl Workspace {
    /// Creates a new workspace with the given design root.
    pub fn new(root: WidgetNode) -> Self {
        Self {
            document: Signal::new(root),
            canvas: CanvasState::new(),
        }
    }

    /// Builds the full workspace view.
    pub fn build(&self) -> View {
        let doc = self.document.get();

        // ── Toolbar ─────────────────────────────────────────────────────
        let tb = toolbar(vec![
            ToolbarItem::text_disabled("File"),
            ToolbarItem::text_disabled("Edit"),
            ToolbarItem::text_disabled("View"),
        ])
        .build();

        // ── Palette (left sidebar) ──────────────────────────────────────
        let palette_panel = build_palette_stub();

        // ── Canvas (center) ─────────────────────────────────────────────
        let canvas_view = self.canvas.build(&doc);

        // ── Inspector (right sidebar) ───────────────────────────────────
        let inspector_panel = build_inspector_stub(&self.canvas.selection);

        // ── Status bar ──────────────────────────────────────────────────
        let zoom_pct = (self.canvas.zoom.get() * 100.0) as u32;
        let sel_count = self.canvas.selection.get().len();
        let status_left = if sel_count > 0 {
            format!("{sel_count} selected")
        } else {
            "No selection".to_string()
        };
        let sb = status_bar()
            .left(vec![label(&status_left).font_size(11.0).build()])
            .center(vec![])
            .right(vec![label(format!("{zoom_pct}%")).font_size(11.0).build()])
            .build();

        // ── Layout: toolbar | [palette | canvas | inspector] | status ──
        let inner_split = split_view(canvas_view, inspector_panel)
            .initial_ratio(0.75)
            .collapsible(true)
            .min_size(200.0)
            .build();

        let outer_split = split_view(palette_panel, inner_split)
            .initial_ratio(0.18)
            .collapsible(true)
            .min_size(140.0)
            .build();

        // Main area fills all remaining vertical space
        let main_area = View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .child(outer_split);

        // Root container fills the entire window
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .column(),
            )
            .children(vec![tb, main_area, sb])
    }
}

// =============================================================================
// Stub Panels (replaced by real implementations in Phase 1.3 / 1.4)
// =============================================================================

/// Placeholder palette sidebar — lists widget categories.
fn build_palette_stub() -> View {
    let header = label("Palette")
        .font_size(12.0)
        .weight(lumina::FontWeight::Bold)
        .build();

    let categories = ["Layout", "Containers", "Input", "Display", "Chrome"];
    let mut items: Vec<View> = vec![header];
    for cat in &categories {
        items.push(label(*cat).font_size(11.0).build());
    }

    panel().build(items)
}

/// Placeholder inspector sidebar — shows selection info.
fn build_inspector_stub(selection: &Signal<std::collections::HashSet<String>>) -> View {
    let header = label("Inspector")
        .font_size(12.0)
        .weight(lumina::FontWeight::Bold)
        .build();

    let sel = selection.get_untracked();
    let info = if sel.is_empty() {
        label("Select a widget to inspect its properties.")
            .font_size(11.0)
            .build()
    } else {
        let count = sel.len();
        label(format!("{count} widget(s) selected"))
            .font_size(11.0)
            .build()
    };

    panel().build(vec![header, info])
}
