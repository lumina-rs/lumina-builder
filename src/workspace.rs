//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{CursorStyle, EventResult, Key, KeyEvent, Role, Signal, Style, StyleOverride, View};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{
    self, icon, menu_bar, menu_bar_item, menu_item, menu_separator, panel, scroll_view, split_view,
    status_bar, toolbar, IconSource, ToolbarItem,
};
use lumina_ui::ScrollState;

use crate::canvas::{AlignAction, CanvasState, ToolMode, apply_zoom_at};
use crate::description::{
    AppTheme, BadgeVariant, ButtonVariant, ColorValue, NodeStyle, Project, Screen, Widget,
    WidgetNode,
};
use crate::icons::ToolbarIcons;
use crate::inspector::InspectorState;
use crate::palette::PaletteState;
use crate::preferences_dialog::PreferencesState;
use crate::tree_panel::TreePanelState;
use crate::undo::UndoStack;

// =============================================================================
// Sample Design
// =============================================================================

/// Creates a sample project — a realistic two-screen task management app.
pub fn sample_project() -> Project {
    let mut project = Project::new("Taskflow");
    project.app_theme = AppTheme::Obsidian;
    project.screens[0].root = dashboard_screen();

    let mut settings = Screen::new("Settings");
    settings.root = settings_screen();
    project.screens.push(settings);

    project
}

// ── Sample screen builders ──────────────────────────────────────────────

fn heading(text: &str, size: f32) -> WidgetNode {
    WidgetNode::new(Widget::Label {
        text: text.to_string(),
    })
    .with_style(NodeStyle {
        font_size: Some(size),
        ..Default::default()
    })
}

fn caption(text: &str) -> WidgetNode {
    WidgetNode::new(Widget::Label {
        text: text.to_string(),
    })
    .with_style(NodeStyle {
        font_size: Some(11.0),
        text_color: Some(ColorValue::hex("#999999")),
        ..Default::default()
    })
}

fn form_label(text: &str) -> WidgetNode {
    WidgetNode::new(Widget::Label {
        text: text.to_string(),
    })
    .with_style(NodeStyle {
        font_size: Some(12.0),
        text_color: Some(ColorValue::hex("#888888")),
        ..Default::default()
    })
}

fn form_row(lbl: &str, field: WidgetNode) -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(4.0) })
        .with_child(form_label(lbl))
        .with_child(field)
}

fn stat_card(title: &str, value: &str, progress: f32) -> WidgetNode {
    WidgetNode::new(Widget::Panel { glass: None })
        .with_name(title)
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(6.0) })
                .with_child(caption(title))
                .with_child(heading(value, 20.0))
                .with_child(WidgetNode::new(Widget::ProgressBar {
                    value: progress,
                    label: None,
                })),
        )
}

fn task_row(
    name: &str,
    status: &str,
    variant: BadgeVariant,
    tag: &str,
    done: bool,
) -> WidgetNode {
    WidgetNode::new(Widget::HStack { gap: Some(12.0) })
        .with_name(name)
        .with_child(WidgetNode::new(Widget::Checkbox {
            label: name.to_string(),
            checked: done,
        }))
        .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
        .with_child(WidgetNode::new(Widget::Badge {
            text: status.to_string(),
            variant,
        }))
        .with_child(WidgetNode::new(Widget::Chip {
            text: tag.to_string(),
            selected: false,
        }))
}

fn dashboard_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(20.0) })
        // ── Header ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Header")
                .with_child(heading("Taskflow", 22.0))
                .with_child(WidgetNode::new(Widget::Badge {
                    text: "Pro".to_string(),
                    variant: BadgeVariant::Success,
                }))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(caption("Alex Chen")),
        )
        // ── Navigation tabs ─────────────────────────────────────
        .with_child(WidgetNode::new(Widget::Tabs {
            labels: vec!["Overview".into(), "Projects".into(), "Team".into()],
            active: 0,
        }))
        // ── Stats row ───────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Stats")
                .with_child(stat_card("Tasks Completed", "12 / 18", 0.67))
                .with_child(stat_card("Sprint Progress", "73%", 0.73))
                .with_child(stat_card("Storage Used", "2.4 GB", 0.48)),
        )
        // ── Divider ─────────────────────────────────────────────
        .with_child(WidgetNode::new(Widget::Divider {
            vertical: false,
            thickness: None,
            color: None,
        }))
        // ── Recent tasks ────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(8.0) })
                .with_name("Tasks")
                .with_child(heading("Recent Tasks", 15.0))
                .with_child(task_row(
                    "Design system tokens",
                    "In Progress",
                    BadgeVariant::Warning,
                    "Design",
                    false,
                ))
                .with_child(task_row(
                    "API authentication flow",
                    "Done",
                    BadgeVariant::Success,
                    "Backend",
                    true,
                ))
                .with_child(task_row(
                    "Dashboard analytics",
                    "Review",
                    BadgeVariant::Default,
                    "Frontend",
                    false,
                ))
                .with_child(task_row(
                    "Database migration",
                    "Blocked",
                    BadgeVariant::Error,
                    "Infra",
                    false,
                ))
                .with_child(task_row(
                    "User onboarding",
                    "In Progress",
                    BadgeVariant::Warning,
                    "Product",
                    false,
                )),
        )
        // ── Action bar ──────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_child(WidgetNode::new(Widget::Button {
                    text: "+ New Task".to_string(),
                    variant: ButtonVariant::Primary,
                }))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "View All".to_string(),
                    variant: ButtonVariant::Ghost,
                })),
        )
}

fn settings_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(20.0) })
        // ── Header ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Header")
                .with_child(heading("Settings", 22.0))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(WidgetNode::new(Widget::Badge {
                    text: "Unsaved".to_string(),
                    variant: BadgeVariant::Warning,
                })),
        )
        // ── Section tabs ────────────────────────────────────────
        .with_child(WidgetNode::new(Widget::Tabs {
            labels: vec![
                "Profile".into(),
                "Preferences".into(),
                "Notifications".into(),
            ],
            active: 0,
        }))
        // ── Profile panel ───────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Profile")
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                        .with_child(heading("Profile", 15.0))
                        .with_child(form_row(
                            "Display Name",
                            WidgetNode::new(Widget::TextInput {
                                placeholder: String::new(),
                                value: "Alex Chen".to_string(),
                            }),
                        ))
                        .with_child(form_row(
                            "Email",
                            WidgetNode::new(Widget::TextInput {
                                placeholder: String::new(),
                                value: "alex@taskflow.io".to_string(),
                            }),
                        ))
                        .with_child(form_row(
                            "Bio",
                            WidgetNode::new(Widget::TextArea {
                                placeholder: "Tell us about yourself\u{2026}".to_string(),
                                value: String::new(),
                                rows: Some(3),
                            }),
                        ))
                        .with_child(form_row(
                            "Role",
                            WidgetNode::new(Widget::Select {
                                options: vec!["Admin".into(), "Editor".into(), "Viewer".into()],
                                selected: Some(0),
                                placeholder: String::new(),
                            }),
                        )),
                ),
        )
        // ── Preferences panel ───────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Preferences")
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                        .with_child(heading("Preferences", 15.0))
                        .with_child(
                            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                                .with_child(WidgetNode::new(Widget::Label {
                                    text: "Theme".to_string(),
                                }))
                                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                                .with_child(WidgetNode::new(Widget::RadioGroup {
                                    options: vec![
                                        "Light".into(),
                                        "Dark".into(),
                                        "System".into(),
                                    ],
                                    selected: 2,
                                })),
                        )
                        .with_child(form_row(
                            "Font Size",
                            WidgetNode::new(Widget::Slider {
                                min: 10.0,
                                max: 24.0,
                                value: 14.0,
                                step: Some(1.0),
                            }),
                        ))
                        .with_child(WidgetNode::new(Widget::Toggle {
                            label: "Compact mode".to_string(),
                            on: false,
                        }))
                        .with_child(WidgetNode::new(Widget::Toggle {
                            label: "Show line numbers".to_string(),
                            on: true,
                        })),
                ),
        )
        // ── Notifications panel ─────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Notifications")
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                        .with_child(heading("Notifications", 15.0))
                        .with_child(WidgetNode::new(Widget::Toggle {
                            label: "Email notifications".to_string(),
                            on: true,
                        }))
                        .with_child(WidgetNode::new(Widget::Toggle {
                            label: "Push notifications".to_string(),
                            on: true,
                        }))
                        .with_child(WidgetNode::new(Widget::Toggle {
                            label: "Sound alerts".to_string(),
                            on: false,
                        })),
                ),
        )
        // ── Action bar ──────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Cancel".to_string(),
                    variant: ButtonVariant::Ghost,
                }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Save Changes".to_string(),
                    variant: ButtonVariant::Primary,
                })),
        )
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

    /// Layers tree panel state.
    pub tree_panel: TreePanelState,

    /// Split ratio for palette (left) vs content (right).
    outer_ratio: Signal<f32>,

    /// Split ratio for canvas (left) vs inspector (right).
    inner_ratio: Signal<f32>,

    /// App theme selection index (persistent signal for the select widget).
    app_theme_idx: Signal<Option<usize>>,

    /// App theme dropdown open state.
    app_theme_open: Signal<bool>,

    /// Preferences dialog state.
    pub prefs: PreferencesState,

    /// Undo/redo history stack (not reactive — internal bookkeeping).
    pub undo: Rc<RefCell<UndoStack>>,

    /// Scroll state for the screen list.
    pub screen_list_scroll: Signal<ScrollState>,


    // Layout-derived scroll bounds (Rc<Cell> to avoid reactive rebuild loops).
    pub palette_content_h: Rc<Cell<f32>>,
    pub palette_viewport_h: Rc<Cell<f32>>,
    pub inspector_content_h: Rc<Cell<f32>>,
    pub inspector_viewport_h: Rc<Cell<f32>>,
    pub screen_content_h: Rc<Cell<f32>>,
    pub screen_viewport_h: Rc<Cell<f32>>,
    pub prefs_content_h: Rc<Cell<f32>>,
    pub prefs_viewport_h: Rc<Cell<f32>>,
    pub layers_content_h: Rc<Cell<f32>>,
    pub layers_viewport_h: Rc<Cell<f32>>,
}

impl Workspace {
    /// Creates a new workspace with the given project.
    pub fn new(project: Project, prefs: PreferencesState) -> Self {
        let project = Signal::new(project);
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(project.clone(), active_screen.clone(), undo.clone());
        let palette = PaletteState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
        );
        let inspector = InspectorState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
        );
        let tree_panel = TreePanelState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
        );
        let app_theme_idx = Signal::new(Some(project.get_untracked().app_theme.index()));
        Self {
            project,
            active_screen,
            canvas,
            palette,
            inspector,
            tree_panel,
            outer_ratio: Signal::new(0.15),
            inner_ratio: Signal::new(0.75),
            app_theme_idx,
            app_theme_open: Signal::new(false),
            prefs,
            undo,
            screen_list_scroll: Signal::new(ScrollState::new()),
            palette_content_h: Rc::new(Cell::new(0.0)),
            palette_viewport_h: Rc::new(Cell::new(0.0)),
            inspector_content_h: Rc::new(Cell::new(0.0)),
            inspector_viewport_h: Rc::new(Cell::new(0.0)),
            screen_content_h: Rc::new(Cell::new(0.0)),
            screen_viewport_h: Rc::new(Cell::new(0.0)),
            prefs_content_h: Rc::new(Cell::new(0.0)),
            prefs_viewport_h: Rc::new(Cell::new(0.0)),
            layers_content_h: Rc::new(Cell::new(0.0)),
            layers_viewport_h: Rc::new(Cell::new(0.0)),
        }
    }

    /// Snapshots the current project and applies a mutation (undoable).
    ///
    /// Use this for mutations that originate outside the canvas (palette clicks,
    /// screen management, inspector edits) to ensure they're captured in the
    /// undo history.
    pub fn do_action(&self, f: impl FnOnce(&mut Project)) {
        let current = self.project.get_untracked();
        self.undo.borrow_mut().push(current);
        self.project.update(f);
    }

    /// Undoes the last action, restoring the previous project state.
    pub fn undo(&self) {
        let current = self.project.get_untracked();
        // Borrow must be dropped before project.set() triggers a rebuild.
        let restored = self.undo.borrow_mut().undo(current);
        if let Some(restored) = restored {
            self.project.set(restored);
            self.validate_selection();
        }
    }

    /// Redoes the last undone action.
    pub fn redo(&self) {
        let current = self.project.get_untracked();
        let restored = self.undo.borrow_mut().redo(current);
        if let Some(restored) = restored {
            self.project.set(restored);
            self.validate_selection();
        }
    }

    /// Removes selected node IDs that no longer exist in the project.
    fn validate_selection(&self) {
        let proj = self.project.get();
        let idx = self.active_screen.get_untracked();
        let Some(screen) = proj.screens.get(idx) else {
            self.canvas.selection.update(|s| s.clear());
            return;
        };
        self.canvas.selection.update(|sel| {
            sel.retain(|id| screen.root.find_node(id).is_some());
        });
        // Clamp active screen index if screens were removed.
        if idx >= proj.screens.len() && !proj.screens.is_empty() {
            self.active_screen.set(proj.screens.len() - 1);
        }
    }

    /// Builds the full workspace view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();

        // ── Menu bar ─────────────────────────────────────────────────────
        #[cfg(feature = "profiler")]
        let menu_start = Instant::now();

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
                {
                    let can_undo = self.undo.borrow().can_undo();
                    let can_redo = self.undo.borrow().can_redo();
                    vec![
                        menu_item("Undo")
                            .shortcut("\u{2318}Z")
                            .disabled(!can_undo)
                            .action({
                                let undo = self.undo.clone();
                                let project = self.project.clone();
                                let selection = self.canvas.selection.clone();
                                let active_screen = self.active_screen.clone();
                                move || {
                                    let current = project.get_untracked();
                                    let restored = undo.borrow_mut().undo(current);
                                    if let Some(restored) = restored {
                                        project.set(restored.clone());
                                        let idx = active_screen.get_untracked();
                                        if let Some(screen) = restored.screens.get(idx) {
                                            selection.update(|sel| {
                                                sel.retain(|id| {
                                                    screen.root.find_node(id).is_some()
                                                });
                                            });
                                        }
                                    }
                                }
                            })
                            .into(),
                        menu_item("Redo")
                            .shortcut("\u{21E7}\u{2318}Z")
                            .disabled(!can_redo)
                            .action({
                                let undo = self.undo.clone();
                                let project = self.project.clone();
                                let selection = self.canvas.selection.clone();
                                let active_screen = self.active_screen.clone();
                                move || {
                                    let current = project.get_untracked();
                                    let restored = undo.borrow_mut().redo(current);
                                    if let Some(restored) = restored {
                                        project.set(restored.clone());
                                        let idx = active_screen.get_untracked();
                                        if let Some(screen) = restored.screens.get(idx) {
                                            selection.update(|sel| {
                                                sel.retain(|id| {
                                                    screen.root.find_node(id).is_some()
                                                });
                                            });
                                        }
                                    }
                                }
                            })
                            .into(),
                        menu_separator(),
                        menu_item("Preferences\u{2026}")
                            .shortcut("\u{2318},")
                            .action({
                                let visible = self.prefs.visible.clone();
                                move || visible.set(true)
                            })
                            .into(),
                    ]
                },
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

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:menu_bar", menu_start.elapsed());

        // ── Toolbar ──────────────────────────────────────────────────────
        let tb = self.build_toolbar();

        // ── Screen list (above palette) ────────────────────────��────────
        #[cfg(feature = "profiler")]
        let screen_list_start = Instant::now();

        let screen_list = self.build_screen_list();

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:screen_list", screen_list_start.elapsed());

        // ── Layers tree panel ───────────────────────────────────────────
        let layers_panel = self.tree_panel.build();

        // ── Palette (left sidebar) ──────────────────────────────────────
        let palette_panel = self.palette.build();

        // ── Left sidebar: screen list | layers | palette ─────────────────
        let left_sidebar = vstack(vec![
            screen_list,
            divider().build(),
            layers_panel,
            divider().build(),
            palette_panel,
        ])
        .build()
        .with_style(|s| s.width_percent(100.0).height_percent(100.0));

        // ── Canvas (center) ─────────────────────────────────────────────
        let canvas_view = self.canvas.build_active();

        // ── Inspector (right sidebar) ───────────────────────────────────
        let inspector_panel = self.inspector.build();

        // ── Status bar ──────────────────────────────────────────────────
        #[cfg(feature = "profiler")]
        let status_start = Instant::now();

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
                let undo = self.undo.clone();
                move |idx: usize, _label: &str| {
                    idx_sig.set(Some(idx));
                    undo.borrow_mut().push(project.get_untracked());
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

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:status_bar", status_start.elapsed());

        // ── Layout: [palette | canvas | inspector] | status ─────────���───
        let inner_split = split_view(canvas_view, inspector_panel)
            .ratio(&self.inner_ratio)
            .min_first(200.0)
            .min_second(220.0)
            .max_second(300.0)
            .build();

        let outer_split = split_view(left_sidebar, inner_split)
            .ratio(&self.outer_ratio)
            .min_first(80.0)
            .max_first(260.0)
            .min_second(400.0)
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

        // Preferences modal (headless — controlled by signal)
        let prefs_modal = self.prefs.build();

        // Root container fills the entire window
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .column(),
            )
            .children(vec![mb, tb, main_area, sb, prefs_modal])
    }

    /// Builds the toolbar: tool-mode toggles + zoom controls.
    fn build_toolbar(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let active_mode = self.canvas.tool_mode.get();
        let widget_icons = WidgetIcons::current();
        let toolbar_icons = ToolbarIcons::current();

        // Active tool highlight color.
        let active_bg = tc.primary.with_alpha(0.15);
        let icon_size = theme.toolbar().icon_size;
        let btn_size = theme.toolbar().height - 8.0;
        let btn_radius = theme.toolbar().item_radius;

        // ── Tool-mode toggle buttons (custom views for active state) ────
        let tool_btn = |source: IconSource,
                        lbl: &str,
                        tip: &str,
                        is_active: bool,
                        mode: ToolMode|
         -> ToolbarItem {
            let color = tc.text;
            let icon_view = icon(source).size(icon_size).color(color).build();

            let bg = if is_active {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };

            let btn = View::new()
                .style(
                    Style::new()
                        .width(btn_size)
                        .height(btn_size)
                        .center()
                        .corner_radius(btn_radius)
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .child(icon_view)
                .role(Role::Button)
                .label(lbl)
                .on_click({
                    let tool_mode = self.canvas.tool_mode.clone();
                    move || tool_mode.set(mode)
                });

            let wrapped = Tooltip::new(tip)
                .key(format!("tb-{lbl}"))
                .trigger(btn)
                .placement(OverlayAlignment::Bottom)
                .build();

            ToolbarItem::custom(wrapped)
        };

        // Cursor and hand icons from toolbar icon set, with fallback to
        // arrow icons from WidgetIcons.
        let cursor_source = toolbar_icons
            .map(|ti| IconSource::Texture(ti.cursor))
            .or_else(|| widget_icons.map(|wi| IconSource::Texture(wi.arrow_up)))
            .unwrap_or(IconSource::Texture(lumina::TextureId(0)));

        let hand_source = toolbar_icons
            .map(|ti| IconSource::Texture(ti.hand))
            .or_else(|| widget_icons.map(|wi| IconSource::Texture(wi.drag_handle)))
            .unwrap_or(IconSource::Texture(lumina::TextureId(0)));

        let select_btn = tool_btn(
            cursor_source,
            "Selection tool",
            "Selection tool (V)",
            active_mode == ToolMode::Select,
            ToolMode::Select,
        );
        let pan_btn = tool_btn(
            hand_source,
            "Hand tool",
            "Hand tool (H)",
            active_mode == ToolMode::Pan,
            ToolMode::Pan,
        );

        // ── Zoom controls ───────────────────────────────────────────────
        let mut items = vec![select_btn, pan_btn, ToolbarItem::Separator];

        if let Some(wi) = widget_icons {
            items.push(ToolbarItem::icon(
                IconSource::Texture(wi.zoom_in),
                "Zoom in",
                {
                    let zoom = self.canvas.zoom.clone();
                    let pan_x = self.canvas.pan_x.clone();
                    let pan_y = self.canvas.pan_y.clone();
                    let viewport = self.canvas.viewport_size.clone();
                    move || {
                        let [vw, vh] = viewport.get_untracked();
                        let cx = vw / 2.0;
                        let cy = vh / 2.0;
                        apply_zoom_at(&zoom, &pan_x, &pan_y, cx, cy, 1.15, true);
                    }
                },
            ).with_tooltip("Zoom in"));
            items.push(ToolbarItem::icon(
                IconSource::Texture(wi.zoom_out),
                "Zoom out",
                {
                    let zoom = self.canvas.zoom.clone();
                    let pan_x = self.canvas.pan_x.clone();
                    let pan_y = self.canvas.pan_y.clone();
                    let viewport = self.canvas.viewport_size.clone();
                    move || {
                        let [vw, vh] = viewport.get_untracked();
                        let cx = vw / 2.0;
                        let cy = vh / 2.0;
                        apply_zoom_at(&zoom, &pan_x, &pan_y, cx, cy, 1.0 / 1.15, true);
                    }
                },
            ).with_tooltip("Zoom out"));
            items.push(ToolbarItem::icon(
                IconSource::Texture(wi.fullscreen),
                "Zoom to fit",
                {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_fit()
                },
            ).with_tooltip("Zoom to fit (\u{2318}0)"));
            items.push(ToolbarItem::icon(
                IconSource::Texture(wi.fullscreen_exit),
                "Zoom to selection",
                {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_selection()
                },
            ).with_tooltip("Zoom to selection (\u{2318}1)"));
        }

        // ── Alignment & distribution ─────────────────────────────────────
        if let Some(ti) = toolbar_icons {
            let can_align = self.canvas.can_align();

            items.push(ToolbarItem::Separator);

            let align_btn =
                |source: IconSource,
                 lbl: &str,
                 tip: &str,
                 action: AlignAction|
                 -> ToolbarItem {
                    if can_align {
                        ToolbarItem::icon(source, lbl, {
                            let canvas = self.canvas.clone();
                            move || canvas.align_selected(action)
                        })
                        .with_tooltip(tip)
                    } else {
                        ToolbarItem::icon_disabled(source, lbl).with_tooltip(tip)
                    }
                };

            items.push(align_btn(
                IconSource::Texture(ti.align_left),
                "Align left",
                "Align left",
                AlignAction::Left,
            ));
            items.push(align_btn(
                IconSource::Texture(ti.align_center_h),
                "Align center horizontal",
                "Align center",
                AlignAction::CenterH,
            ));
            items.push(align_btn(
                IconSource::Texture(ti.align_right),
                "Align right",
                "Align right",
                AlignAction::Right,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                IconSource::Texture(ti.align_top),
                "Align top",
                "Align top",
                AlignAction::Top,
            ));
            items.push(align_btn(
                IconSource::Texture(ti.align_center_v),
                "Align center vertical",
                "Align middle",
                AlignAction::CenterV,
            ));
            items.push(align_btn(
                IconSource::Texture(ti.align_bottom),
                "Align bottom",
                "Align bottom",
                AlignAction::Bottom,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                IconSource::Texture(ti.distribute_h),
                "Distribute horizontal",
                "Distribute horizontally",
                AlignAction::DistributeH,
            ));
            items.push(align_btn(
                IconSource::Texture(ti.distribute_v),
                "Distribute vertical",
                "Distribute vertically",
                AlignAction::DistributeV,
            ));
        }

        toolbar(items).build()
    }

    /// Builds the screen list panel.
    fn build_screen_list(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.font_size();
        let proj = self.project.get();
        let active_idx = self.active_screen.get();

        let mut items: Vec<View> = vec![
            label("Screens")
                .font_size(body)
                .color(tc.text)
                .build()
                .role(Role::Heading { level: 2 }),
        ];

        for (i, screen) in proj.screens.iter().enumerate() {
            let is_active = i == active_idx;
            let screen_label = if screen.is_start {
                format!("* {}", screen.name)
            } else {
                screen.name.clone()
            };

            let text_color = if is_active { tc.primary } else { tc.text };
            let bg = if is_active {
                tc.primary.with_alpha(0.1)
            } else {
                lumina::Color::TRANSPARENT
            };

            let mut row = label(&screen_label)
                .font_size(body)
                .color(text_color)
                .build()
                .with_style(move |s| {
                    s.padding_vh(4.0, 8.0)
                        .width_percent(100.0)
                        .background(bg)
                        .corner_radius(4.0)
                        .cursor(CursorStyle::Pointer)
                })
                .hover_style(
                    StyleOverride::new().background(tc.text.with_alpha(0.06)),
                );

            row = row
                .role(Role::ListItem)
                .label(&screen.name)
                .on_click_event({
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
                .on_click_event({
                    let project = self.project.clone();
                    let active_screen = self.active_screen.clone();
                    let undo = self.undo.clone();
                    move |_| {
                        let new_idx;
                        {
                            let proj = project.get();
                            new_idx = proj.screens.len();
                        }
                        undo.borrow_mut().push(project.get_untracked());
                        project.update(|proj| {
                            let name = format!("Screen {}", proj.screens.len() + 1);
                            proj.screens.push(Screen::new(&name));
                        });
                        active_screen.set_unchecked(new_idx);
                        EventResult::Consume
                    }
                }),
        );

        let screen_count = proj.screens.len();
        let content = vstack(items)
            .gap(4.0)
            .build()
            .role(Role::List)
            .label("Screens");
        let scrollable = scroll_view(content)
            .scroll(&self.screen_list_scroll)
            .key_prefix("screens")
            .external_bounds()
            .build()
            .with_style(|s| s.width_percent(100.0).height(200.0 * theme.density().scale))
            .on_key_down({
                let active = self.active_screen.clone();
                let selection = self.canvas.selection.clone();
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    let current = active.get();
                    match key {
                        Key::Down => {
                            if current + 1 < screen_count {
                                active.set(current + 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        Key::Up => {
                            if current > 0 {
                                active.set(current - 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            });

        panel()
            .corner_radius(0.0)
            .build(vec![scrollable])
            .with_style(|s| s.width_percent(100.0))
            .role(Role::Navigation)
            .label("Screen list")
    }
}
