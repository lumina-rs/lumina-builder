//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

use lumina::{EventResult, Signal, Style, View};
use lumina_ui::layout::{label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{
    self, menu_bar, menu_bar_item, menu_item, menu_separator, panel, scroll_view, split_view,
    status_bar,
};

use crate::canvas::CanvasState;
use crate::description::{AppTheme, ButtonVariant, Project, Screen, Widget, WidgetNode};
use crate::inspector::InspectorState;
use crate::palette::PaletteState;

// =============================================================================
// Sample Design
// =============================================================================

/// Creates a sample project for initial content.
pub fn sample_project() -> Project {
    let mut project = Project::new("My App");
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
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
        );
    project
}

// =============================================================================
// Workspace
// =============================================================================

/// Workspace state — owns the canvas, palette, inspector, and project.
#[derive(Clone)]
pub struct Workspace {
    /// The project being edited.
    pub project: Signal<Project>,

    /// Index of the active screen.
    pub active_screen: Signal<usize>,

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

    /// App theme selection index (persistent signal for the select widget).
    app_theme_idx: Signal<Option<usize>>,

    /// App theme dropdown open state.
    app_theme_open: Signal<bool>,
}

impl Workspace {
    /// Creates a new workspace with the given project.
    pub fn new(project: Project) -> Self {
        let project = Signal::new(project);
        let active_screen = Signal::new(0);
        let canvas = CanvasState::new(project.clone(), active_screen.clone());
        let palette = PaletteState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
        );
        let inspector = InspectorState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
        );
        let app_theme_idx = Signal::new(Some(project.get_untracked().app_theme.index()));
        Self {
            project,
            active_screen,
            canvas,
            palette,
            inspector,
            outer_ratio: Signal::new(0.15),
            inner_ratio: Signal::new(0.75),
            app_theme_idx,
            app_theme_open: Signal::new(false),
        }
    }

    /// Builds the full workspace view.
    pub fn build(&self) -> View {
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
                    menu_item("Zoom to Fit").shortcut("\u{2318}0").into(),
                    menu_item("Zoom to Selection").shortcut("\u{2318}1").into(),
                ],
            ),
        ])
        .build();

        // ── Screen list (above palette) ─────────────────────────────────
        let screen_list = self.build_screen_list();

        // ── Palette (left sidebar) ──────────────────────────────────────
        let palette_panel = self.palette.build();

        // ── Left sidebar: screen list + palette ─────────────────────────
        let left_sidebar = vstack(vec![screen_list, palette_panel])
            .build()
            .with_style(|s| s.width_percent(100.0).height_percent(100.0));

        // ── Canvas (center) ─────────────────────────────────────────────
        let canvas_view = self.canvas.build_active();

        // ── Inspector (right sidebar) ───────────────────────────────────
        let inspector_panel = self.inspector.build();

        // ── Status bar ──────────────────────────────────────────────────
        let zoom_pct = (self.canvas.zoom.get() * 100.0) as u32;
        let sel_count = self.canvas.selection.get().len();
        let proj = self.project.get();
        let screen_name = proj
            .screens
            .get(self.active_screen.get())
            .map(|s| s.name.as_str())
            .unwrap_or("—");
        let status_left = if sel_count > 0 {
            format!("{sel_count} selected")
        } else {
            "No selection".to_string()
        };
        let small = theme.small_size();

        // App theme picker (select in status bar right section).
        // Signal lives on Workspace so the select's open/closed state survives rebuilds.
        let theme_names: Vec<&str> = AppTheme::ALL.iter().map(|t| t.name()).collect();
        let theme_select = widgets::select(&theme_names, &self.app_theme_idx)
            .open_signal(&self.app_theme_open)
            .on_change({
                let project = self.project.clone();
                let idx_sig = self.app_theme_idx.clone();
                move |idx: usize| {
                    idx_sig.set(Some(idx));
                    project.update(|p| p.app_theme = AppTheme::from_index(idx));
                }
            })
            .build();

        let sb = status_bar()
            .left(vec![label(&status_left).font_size(small).build()])
            .center(vec![label(screen_name).font_size(small).build()])
            .right(vec![
                theme_select,
                label(format!("{zoom_pct}%")).font_size(small).build(),
            ])
            .build();

        // ── Layout: [palette | canvas | inspector] | status ─────────────
        let inner_split = split_view(canvas_view, inspector_panel)
            .ratio(&self.inner_ratio)
            .collapsible(true)
            .min_size(200.0)
            .build();

        let outer_split = split_view(left_sidebar, inner_split)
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

    /// Builds the screen list panel.
    fn build_screen_list(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.font_size();
        let proj = self.project.get();
        let active_idx = self.active_screen.get();

        let mut items: Vec<View> = vec![label("Screens").font_size(body).color(tc.text).build()];

        for (i, screen) in proj.screens.iter().enumerate() {
            let is_active = i == active_idx;
            let screen_label = if screen.is_start {
                format!("* {}", screen.name)
            } else {
                screen.name.clone()
            };

            let text_color = if is_active { tc.primary } else { tc.text };

            let mut row = label(&screen_label)
                .font_size(body)
                .color(text_color)
                .build();

            if is_active {
                row =
                    row.with_style(|s| s.background(tc.primary.with_alpha(0.1)).corner_radius(4.0));
            }

            row = row.on_pointer_down({
                let active_screen = self.active_screen.clone();
                let selection = self.canvas.selection.clone();
                move |_| {
                    active_screen.set(i);
                    selection.update(|s| s.clear());
                    EventResult::Consume
                }
            });

            items.push(row);
        }

        // Add screen button
        items.push(
            widgets::button("+ Screen")
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_pointer_down({
                    let project = self.project.clone();
                    let active_screen = self.active_screen.clone();
                    move |_| {
                        let new_idx;
                        {
                            let proj = project.get();
                            new_idx = proj.screens.len();
                        }
                        project.update(|proj| {
                            let name = format!("Screen {}", proj.screens.len() + 1);
                            proj.screens.push(Screen::new(&name));
                        });
                        active_screen.set_unchecked(new_idx);
                        EventResult::Consume
                    }
                }),
        );

        let content = vstack(items).gap(4.0).build();
        let scrollable = scroll_view(content)
            .build()
            .with_style(|s| s.width_percent(100.0).height(200.0));

        panel()
            .corner_radius(0.0)
            .build(vec![scrollable])
            .with_style(|s| s.width_percent(100.0))
    }
}
