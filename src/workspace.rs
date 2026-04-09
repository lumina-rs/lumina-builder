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
    status_bar, toolbar, IconSource, MenuEntry, ToolbarItem,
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
use crate::project_file::ProjectFile;
#[cfg(not(target_arch = "wasm32"))]
use crate::project_file::{self, FILE_EXTENSION, FILE_FILTER};
use crate::tree_panel::TreePanelState;
use crate::undo::UndoStack;

#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};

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
// Filename Sanitization
// =============================================================================

/// Replaces characters that are invalid or awkward in filenames on common
/// filesystems with `_`. Conservative — strips anything outside the safe
/// ASCII set rather than trying to enumerate every disallowed character.
#[cfg(not(target_arch = "wasm32"))]
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed
    }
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

    /// On-disk identity (path) and dirty-tracking baseline for the project.
    ///
    /// Lives in a `RefCell` because it's mutated from menu/shortcut callbacks
    /// without going through the project signal — the file state changes when
    /// the user saves or opens, which doesn't (and shouldn't) modify the
    /// project tree itself.
    pub file: Rc<RefCell<ProjectFile>>,

    /// Monotonic counter bumped on save/open/new so the workspace rebuild
    /// reacts to file-state changes the same way it reacts to project changes.
    /// Without this, the dirty indicator would only refresh when the project
    /// tree changes — saving a clean baseline would not trigger a redraw.
    pub file_revision: Signal<u64>,

    /// User settings — held as a shared mutable cell because both the
    /// preferences dialog and the workspace's file operations (recent
    /// projects bookkeeping) need to read and write the same on-disk file.
    pub settings: Rc<RefCell<crate::preferences::Settings>>,

    /// Welcome screen state. Visible on launch; dismissed when the user
    /// picks a starting action.
    pub welcome: crate::welcome::WelcomeState,

    /// Version history dialog state. Browsing snapshots stored alongside
    /// the project file.
    #[cfg(not(target_arch = "wasm32"))]
    pub version_history: crate::version_history_dialog::VersionHistoryState,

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
    /// Creates a new workspace with the given project and user settings.
    pub fn new(
        project: Project,
        prefs: PreferencesState,
        settings: crate::preferences::Settings,
    ) -> Self {
        let file = Rc::new(RefCell::new(ProjectFile::untitled(&project)));
        let settings = Rc::new(RefCell::new(settings));
        let welcome = crate::welcome::WelcomeState::new();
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
            file,
            file_revision: Signal::new(0),
            settings,
            welcome,
            #[cfg(not(target_arch = "wasm32"))]
            version_history: crate::version_history_dialog::VersionHistoryState::new(),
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

    // ── File operations ────────────────────────────────────────────────────

    /// Returns `true` if the project differs from the last saved/opened state.
    pub fn is_dirty(&self) -> bool {
        // Subscribe to both signals so build() rebuilds whenever either changes.
        let _ = self.file_revision.get();
        let project = self.project.get();
        self.file.borrow().is_dirty(&project)
    }

    /// Returns the title that should appear in the window title bar:
    /// `"Project Name • Lumina Builder"` (with `•` prefix when dirty).
    pub fn window_title(&self) -> String {
        let dirty = self.is_dirty();
        let project = self.project.get();
        let name = self.file.borrow().display_name(&project);
        if dirty {
            format!("\u{2022} {name} \u{2014} Lumina Builder")
        } else {
            format!("{name} \u{2014} Lumina Builder")
        }
    }

    /// Replaces the current project entirely. Clears undo history, selection,
    /// and resets the active screen — used by both new-project and open-project
    /// flows so they leave the workspace in a consistent baseline state.
    ///
    /// Resets canvas zoom/pan via [`CanvasState::zoom_to_fit`] so the new
    /// design lands centered at 100% instead of inheriting whatever frame
    /// the previous project happened to be viewed at.
    fn replace_project(&self, new_project: Project, new_file: ProjectFile) {
        // Sync the app theme picker to whatever the new project specifies.
        let theme_idx = new_project.app_theme.index();
        self.project.set(new_project);
        self.app_theme_idx.set(Some(theme_idx));
        self.active_screen.set(0);
        self.canvas.selection.update(|s| s.clear());
        self.canvas.zoom_to_fit();
        self.undo.borrow_mut().clear();
        *self.file.borrow_mut() = new_file;
        self.file_revision.update(|r| *r += 1);
    }

    /// Creates a new untitled project, replacing the current one.
    /// Prompts to discard unsaved changes if the current project is dirty.
    pub fn new_project(&self) {
        if !self.confirm_discard_unsaved("New Project") {
            return;
        }
        let project = Project::new("Untitled");
        let file = ProjectFile::untitled(&project);
        self.replace_project(project, file);
    }

    /// Opens a project from disk via a native file picker.
    /// Prompts to discard unsaved changes if the current project is dirty.
    /// On error, surfaces a message dialog and leaves the workspace untouched.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_project(&self) {
        if !self.confirm_discard_unsaved("Open Project") {
            return;
        }
        let mut config = FileDialogConfig::new()
            .title("Open Lumina Project")
            .filter(FILE_FILTER);
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let Some(path) = FileDialog::open_file(config) else {
            return; // user cancelled
        };
        self.open_path(&path);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open_project(&self) {
        // No filesystem access on web — open is a no-op until we add a
        // file-input fallback in the welcome screen.
    }

    /// Opens a project at the given path. Used by both the open dialog and
    /// the welcome screen's recent-projects list.
    ///
    /// On read failure, surfaces an error dialog. If the file is missing,
    /// also forgets the entry from recent-projects so the welcome list
    /// self-heals after broken entries are clicked.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path(&self, path: &std::path::Path) {
        match project_file::read_project(path) {
            Ok(project) => {
                let file = ProjectFile::loaded(path.to_path_buf(), &project);
                self.replace_project(project, file);
                self.touch_recent(path);
            }
            Err(e) => {
                // If the file is missing on disk, drop it from the recent
                // list so the welcome screen self-heals on the next open.
                if let project_file::ProjectFileError::Io(io) = &e {
                    if io.kind() == std::io::ErrorKind::NotFound {
                        self.forget_recent(path);
                    }
                }
                FileDialog::error("Failed to Open Project", &e.to_string());
            }
        }
    }

    /// Loads the bundled sample design — used by the welcome screen's
    /// "Try the Sample" button.
    pub fn open_sample(&self) {
        if !self.confirm_discard_unsaved("Open Sample") {
            return;
        }
        let project = sample_project();
        let file = ProjectFile::untitled(&project);
        self.replace_project(project, file);
    }

    /// Saves to the current path, or falls through to [`save_as`] if the
    /// project has never been saved before. Returns `true` on success.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self) -> bool {
        let path = self.file.borrow().path.clone();
        match path {
            Some(path) => self.write_to(&path),
            None => self.save_as(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save(&self) -> bool {
        false
    }

    /// Prompts for a destination via a native save dialog and writes the
    /// project there. Returns `true` on success, `false` on cancel or error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_as(&self) -> bool {
        let project = self.project.get_untracked();
        let default_name = format!("{}.{FILE_EXTENSION}", sanitize_filename(&project.metadata.name));

        let mut config = FileDialogConfig::new()
            .title("Save Lumina Project")
            .default_name(default_name)
            .filter(FILE_FILTER);
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let Some(mut path) = FileDialog::save_file(config) else {
            return false;
        };
        // Ensure the path ends with our extension — some platforms (and some
        // users) don't append it automatically when typing a filename.
        if path.extension().and_then(|e| e.to_str()) != Some(FILE_EXTENSION) {
            path.set_extension(FILE_EXTENSION);
        }
        self.write_to(&path)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save_as(&self) -> bool {
        false
    }

    /// Writes the current project to `path` and updates the file state on
    /// success. Surfaces a message dialog on failure.
    ///
    /// On success, also writes a snapshot to the project's version history
    /// directory. Snapshot failures are non-fatal — the primary save has
    /// already succeeded; failing to remember a history entry is logged
    /// but not surfaced as an error.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_to(&self, path: &std::path::Path) -> bool {
        let project = self.project.get_untracked();
        match project_file::write_project(path, &project) {
            Ok(()) => {
                // If this is a "Save As" to a new path, copy the existing
                // history directory along so the timeline survives the move.
                let prev_path = self.file.borrow().path.clone();
                if let Some(prev) = prev_path.as_ref() {
                    if prev != path {
                        let _ = crate::version_history::copy_history_dir(prev, path);
                    }
                }

                let mut file = self.file.borrow_mut();
                file.path = Some(path.to_path_buf());
                file.mark_clean(&project);
                drop(file);
                self.file_revision.update(|r| *r += 1);
                self.touch_recent(path);

                // Snapshot the just-saved state into version history.
                if let Err(e) = crate::version_history::write_snapshot(path, &project) {
                    eprintln!("Failed to write history snapshot: {e}");
                }

                true
            }
            Err(e) => {
                FileDialog::error("Failed to Save Project", &e.to_string());
                false
            }
        }
    }

    /// Promotes `path` to the front of the recent-projects list and persists
    /// settings. Errors are logged but do not block the user — failing to
    /// remember a recent project should not break the operation that just
    /// succeeded.
    #[cfg(not(target_arch = "wasm32"))]
    fn touch_recent(&self, path: &std::path::Path) {
        let path_str = path.to_string_lossy().into_owned();
        self.settings.borrow_mut().project.touch_recent(path_str);
        self.persist_settings();
    }

    /// Removes `path` from the recent-projects list and persists settings.
    #[cfg(not(target_arch = "wasm32"))]
    fn forget_recent(&self, path: &std::path::Path) {
        let path_str = path.to_string_lossy().into_owned();
        self.settings.borrow_mut().project.forget_recent(&path_str);
        self.persist_settings();
    }

    /// Writes the current settings to disk. Failure is logged but
    /// non-fatal — losing one recent-project bookkeeping write shouldn't
    /// surface as an error to the user.
    #[cfg(not(target_arch = "wasm32"))]
    fn persist_settings(&self) {
        if let Err(e) = self.settings.borrow().save() {
            eprintln!("Failed to persist settings: {e}");
        }
    }

    /// Returns the directory to seed file dialogs with: the parent of the
    /// current file path if the project has been saved, otherwise `None`
    /// (let the OS pick its default — typically the last-used directory).
    #[cfg(not(target_arch = "wasm32"))]
    fn last_used_directory(&self) -> Option<std::path::PathBuf> {
        self.file
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    }

    /// If the project has unsaved changes, asks the user whether to discard
    /// them. Returns `true` if it's safe to proceed (clean, or user said yes).
    #[cfg(not(target_arch = "wasm32"))]
    fn confirm_discard_unsaved(&self, action: &str) -> bool {
        if !self.is_dirty() {
            return true;
        }
        FileDialog::yes_no(
            action,
            "You have unsaved changes that will be lost.\n\nDiscard them?",
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn confirm_discard_unsaved(&self, _action: &str) -> bool {
        // Without a real confirm dialog on wasm yet, err on the side of
        // never discarding silently.
        !self.is_dirty()
    }

    /// Restores a project state previously loaded from a version-history
    /// snapshot. Confirms discard of unsaved changes first.
    ///
    /// Keeps the current file path so the restored state writes back to
    /// the same on-disk project — restoring is "go back to this version of
    /// THIS file", not "open a new file".
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_snapshot(&self, project: Project) {
        if !self.confirm_discard_unsaved("Restore Snapshot") {
            return;
        }
        let current_path = self.file.borrow().path.clone();
        let file = match current_path {
            Some(p) => ProjectFile::loaded(p, &project),
            None => ProjectFile::untitled(&project),
        };
        self.replace_project(project, file);
    }

    /// Opens the version history dialog. No-op if the project hasn't been
    /// saved yet (no path → no history dir).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_version_history(&self) {
        if self.file.borrow().path.is_none() {
            FileDialog::message(
                "Version History",
                "Save the project first to start a history.",
            );
            return;
        }
        self.version_history.open();
    }

    /// Builds the version history modal, reading the current snapshot list
    /// from disk based on the project's saved path. If the project hasn't
    /// been saved, the modal still builds but shows an empty state.
    #[cfg(not(target_arch = "wasm32"))]
    fn build_version_history_modal(&self) -> View {
        use crate::version_history_dialog::{
            build_version_history, VersionHistoryActions,
        };

        let snapshots = match self.file.borrow().path.as_ref() {
            Some(p) => crate::version_history::list_snapshots(p),
            None => Vec::new(),
        };

        let restore_ws = self.clone();
        let actions = VersionHistoryActions {
            restore: Rc::new(move |project: Project| {
                restore_ws.restore_snapshot(project);
            }),
        };

        build_version_history(&self.version_history, &actions, &snapshots)
    }

    /// Builds the welcome screen modal. Pulls the current recent-projects
    /// list from settings and wires action callbacks back into workspace
    /// methods (`new_project`, `open_project`, `open_path`, `open_sample`).
    fn build_welcome_modal(&self) -> View {
        use crate::welcome::{self, WelcomeActions};

        let new_ws = self.clone();
        let sample_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let open_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let path_ws = self.clone();

        let actions = WelcomeActions {
            new_project: Rc::new(move || new_ws.new_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_project: Rc::new(move || open_ws.open_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_path: Rc::new(move |p: std::path::PathBuf| path_ws.open_path(&p)),
            open_sample: Rc::new(move || sample_ws.open_sample()),
        };

        let recent: Vec<crate::preferences::RecentProject> =
            self.settings.borrow().project.recent_projects.clone();

        welcome::build_welcome(&self.welcome, &actions, &recent)
    }

    /// Builds the full workspace view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();

        // ── Menu bar ─────────────────────────────────────────────────────
        #[cfg(feature = "profiler")]
        let menu_start = Instant::now();

        let mb = menu_bar(vec![
            menu_bar_item("File", {
                let ws_new = self.clone();
                let ws_open = self.clone();
                let ws_save = self.clone();
                let ws_save_as = self.clone();
                let welcome_visible = self.welcome.visible.clone();

                // Build the Open Recent submenu from settings.
                let recent_entries: Vec<MenuEntry> = {
                    let recent = self.settings.borrow().project.recent_projects.clone();
                    if recent.is_empty() {
                        vec![menu_item("(no recent projects)").disabled(true).into()]
                    } else {
                        recent
                            .iter()
                            .map(|entry| {
                                let path = entry.path.clone();
                                let label = std::path::Path::new(&path)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&path)
                                    .to_string();
                                let ws = self.clone();
                                menu_item(&label)
                                    .action(move || {
                                        #[cfg(not(target_arch = "wasm32"))]
                                        ws.open_path(std::path::Path::new(&path));
                                        #[cfg(target_arch = "wasm32")]
                                        let _ = (&ws, &path);
                                    })
                                    .into()
                            })
                            .collect()
                    }
                };

                vec![
                    menu_item("New")
                        .shortcut("\u{2318}N")
                        .action(move || ws_new.new_project())
                        .into(),
                    menu_item("Open\u{2026}")
                        .shortcut("\u{2318}O")
                        .action(move || ws_open.open_project())
                        .into(),
                    menu_item("Open Recent").submenu(recent_entries).into(),
                    menu_separator(),
                    menu_item("Save")
                        .shortcut("\u{2318}S")
                        .action(move || {
                            ws_save.save();
                        })
                        .into(),
                    menu_item("Save As\u{2026}")
                        .shortcut("\u{21E7}\u{2318}S")
                        .action(move || {
                            ws_save_as.save_as();
                        })
                        .into(),
                    menu_separator(),
                    {
                        let ws_history = self.clone();
                        menu_item("Version History\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_history.show_version_history();
                                // Suppress unused warning on wasm.
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_history;
                            })
                            .into()
                    },
                    menu_item("Welcome\u{2026}")
                        .action(move || welcome_visible.set(true))
                        .into(),
                    menu_separator(),
                    menu_item("Export\u{2026}")
                        .shortcut("\u{21E7}\u{2318}E")
                        .disabled(true)
                        .into(),
                ]
            }),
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
        let sel_text = if sel_count > 0 {
            format!("{sel_count} selected")
        } else {
            "No selection".to_string()
        };
        // File indicator: leading "• " marks unsaved changes (matches the
        // standard TextEdit / Xcode / VS Code dirty-document convention).
        // Reading both signals here (via is_dirty) keeps the status bar in
        // lockstep with file_revision and project changes.
        let dirty = self.is_dirty();
        let file_label = self.file.borrow().display_name(&proj);
        let file_text = if dirty {
            format!("\u{2022} {file_label}")
        } else {
            file_label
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

        // File label uses primary color when dirty so the bullet glyph reads
        // as a state indicator, not just punctuation.
        let tc = theme.colors();
        let file_color = if dirty { tc.primary } else { tc.text_secondary };
        let sb = status_bar()
            .left(vec![
                label(&file_text).font_size(small).color(file_color).build(),
                label(&sel_text).font_size(small).build(),
            ])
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

        // Welcome modal (visible on launch, dismissed on action)
        let welcome_modal = self.build_welcome_modal();

        // Version history modal (hidden until opened from File menu)
        #[cfg(not(target_arch = "wasm32"))]
        let history_modal = self.build_version_history_modal();
        #[cfg(target_arch = "wasm32")]
        let history_modal = View::new();

        // Root container fills the entire window
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .column(),
            )
            .children(vec![
                mb,
                tb,
                main_area,
                sb,
                prefs_modal,
                welcome_modal,
                history_modal,
            ])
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
