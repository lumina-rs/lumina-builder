//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

use lumina::{Signal, Style, View};
use lumina_ui::layout::label;
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{
    menu_bar, menu_bar_item, menu_item, menu_separator, split_view, status_bar,
};

use crate::canvas::CanvasState;
use crate::description::{ButtonVariant, Widget, WidgetNode};
use crate::inspector::InspectorState;
use crate::palette::PaletteState;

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

/// Workspace state — owns the canvas, palette, inspector, and design document.
#[derive(Clone)]
pub struct Workspace {
    /// The design being edited.
    pub document: Signal<WidgetNode>,

    /// Canvas state (pan, zoom, selection).
    pub canvas: CanvasState,

    /// Palette sidebar state.
    pub palette: PaletteState,

    /// Inspector sidebar state.
    pub inspector: InspectorState,

    /// Split ratio for palette (left) vs content (right).
    outer_ratio: Signal<f32>,

    /// Split ratio for canvas (left) vs inspector (right).
    inner_ratio: Signal<f32>,
}

impl Workspace {
    /// Creates a new workspace with the given design root.
    pub fn new(root: WidgetNode) -> Self {
        let document = Signal::new(root);
        let canvas = CanvasState::new();
        let palette = PaletteState::new(document.clone(), canvas.selection.clone());
        let inspector = InspectorState::new(document.clone(), canvas.selection.clone());
        Self {
            document,
            canvas,
            palette,
            inspector,
            outer_ratio: Signal::new(0.15),
            inner_ratio: Signal::new(0.75),
        }
    }

    /// Builds the full workspace view.
    pub fn build(&self) -> View {
        let doc = self.document.get();
        let theme = ThemeContext::current_theme();

        // ── Menu bar ─────────────────────────────────────────────────────
        let mb = menu_bar(vec![
            menu_bar_item(
                "File",
                vec![
                    menu_item("New").shortcut("\u{2318}N").disabled(true).into(),
                    menu_item("Open\u{2026}")
                        .shortcut("\u{2318}O")
                        .disabled(true)
                        .into(),
                    menu_separator(),
                    menu_item("Save")
                        .shortcut("\u{2318}S")
                        .disabled(true)
                        .into(),
                    menu_item("Save As\u{2026}")
                        .shortcut("\u{21E7}\u{2318}S")
                        .disabled(true)
                        .into(),
                    menu_separator(),
                    menu_item("Export\u{2026}")
                        .shortcut("\u{21E7}\u{2318}E")
                        .disabled(true)
                        .into(),
                ],
            ),
            menu_bar_item(
                "Edit",
                vec![
                    menu_item("Undo")
                        .shortcut("\u{2318}Z")
                        .disabled(true)
                        .into(),
                    menu_item("Redo")
                        .shortcut("\u{21E7}\u{2318}Z")
                        .disabled(true)
                        .into(),
                ],
            ),
            menu_bar_item(
                "View",
                vec![
                    menu_item("Zoom In")
                        .shortcut("\u{2318}+")
                        .disabled(true)
                        .into(),
                    menu_item("Zoom Out")
                        .shortcut("\u{2318}\u{2212}")
                        .disabled(true)
                        .into(),
                    menu_item("Zoom to Fit")
                        .shortcut("\u{2318}0")
                        .disabled(true)
                        .into(),
                ],
            ),
        ])
        .build();

        // ── Palette (left sidebar) ──────────────────────────────────────
        let palette_panel = self.palette.build();

        // ── Canvas (center) ─────────────────────────────────────────────
        let canvas_view = self.canvas.build(&doc);

        // ── Inspector (right sidebar) ───────────────────────────────────
        let inspector_panel = self.inspector.build();

        // ── Status bar ──────────────────────────────────────────────────
        let zoom_pct = (self.canvas.zoom.get() * 100.0) as u32;
        let sel_count = self.canvas.selection.get().len();
        let status_left = if sel_count > 0 {
            format!("{sel_count} selected")
        } else {
            "No selection".to_string()
        };
        let small = theme.small_size();
        let sb = status_bar()
            .left(vec![label(&status_left).font_size(small).build()])
            .center(vec![])
            .right(vec![label(format!("{zoom_pct}%")).font_size(small).build()])
            .build();

        // ── Layout: [palette | canvas | inspector] | status ─────────────
        let inner_split = split_view(canvas_view, inspector_panel)
            .ratio(&self.inner_ratio)
            .collapsible(true)
            .min_size(200.0)
            .build();

        let outer_split = split_view(palette_panel, inner_split)
            .ratio(&self.outer_ratio)
            .collapsible(true)
            .min_size(120.0)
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
            .children(vec![mb, main_area, sb])
    }
}
