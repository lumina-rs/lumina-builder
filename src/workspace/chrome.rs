//! Workspace chrome: menu bar, toolbar, left sidebar, main area split, status bar, and modals.

use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{AlignItems, CursorStyle, Role, StandardCommand, Style, StyleOverride, View, clone};
use lumina_ui::Radius;
use lumina_ui::component;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Popover, Tooltip};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, IconSource, MenuBarItem, MenuEntry, ToolbarItem, icon, interactive_surface,
    menu_bar_item, menu_item, menu_separator, split_view, status_bar, toolbar,
};

use crate::canvas::{AlignAction, ToolMode};
#[cfg(not(target_arch = "wasm32"))]
use crate::description::Project;
use crate::description::{AppTheme, HighContrastMode};
use crate::icons::ToolbarIcons;
use crate::keybindings;
use crate::materials_view::WorkspaceMode;

use super::{LeftBottomTab, Workspace};

impl Workspace {
    /// Builds the crash recovery modal overlay.
    pub(super) fn build_recovery_modal(&self) -> View {
        use crate::recovery_dialog::{RecoveryDialogActions, build_recovery_dialog};

        let actions = RecoveryDialogActions {
            recover: Rc::new(clone!([self => ws], move |entry| ws.recover_entry(entry))),
            discard_entry: Rc::new(clone!([self => ws], move |entry| {
                ws.discard_recovery_entry(entry)
            })),
            discard_all: Rc::new(clone!([self => ws], move || ws.discard_all_recovery())),
            on_dismiss: Rc::new(clone!([self => ws], move || {
                if ws.recovery_dialog.take_open_welcome_on_close() {
                    ws.welcome.visible.set(true);
                }
            })),
        };
        build_recovery_dialog(&self.recovery_dialog, &actions)
    }

    /// Builds the version history modal, reading snapshots dynamically on open
    /// from the workspace's active project file path.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn build_version_history_modal(&self) -> View {
        use crate::version_history_dialog::{VersionHistoryActions, build_version_history};

        let actions = VersionHistoryActions {
            restore: Rc::new(clone!([self => ws], move |project: Project| {
                ws.restore_snapshot(project)
            })),
            list_snapshots: Rc::new(clone!([self.file => file], move || {
                match file.borrow().path.as_ref() {
                    Some(p) => crate::version_history::list_snapshots(p),
                    None => Vec::new(),
                }
            })),
        };

        build_version_history(&self.version_history, &actions)
    }

    /// Builds the welcome screen modal. Pulls the current recent-projects
    /// list reactively from shared settings and wires action callbacks back
    /// into workspace methods (`new_project`, `open_project`, `open_path`,
    /// `forget_recent`, `open_sample`, `set_show_welcome_on_startup`).
    pub(super) fn build_welcome_modal(&self) -> View {
        use crate::welcome::{self, WelcomeActions};

        let actions = WelcomeActions {
            new_project: Rc::new(clone!([self => ws], move || ws.new_project())),
            #[cfg(not(target_arch = "wasm32"))]
            open_project: Rc::new(clone!([self => ws], move || ws.open_project())),
            #[cfg(not(target_arch = "wasm32"))]
            open_path: Rc::new(clone!([self => ws], move |p: std::path::PathBuf| {
                ws.open_path(&p)
            })),
            #[cfg(not(target_arch = "wasm32"))]
            forget_recent: Rc::new(clone!([self => ws], move |p: std::path::PathBuf| {
                ws.forget_recent(&p)
            })),
            open_sample: Rc::new(clone!([self => ws], move || ws.open_sample())),
            open_template: Rc::new(clone!([self => ws], move |id: &'static str| {
                ws.open_template(id)
            })),
            recent_projects: Rc::new(clone!([self.settings => settings], move || {
                settings.borrow().project.recent_projects.clone()
            })),
            show_on_startup: Rc::new(clone!([self.settings => settings], move || {
                settings.borrow().project.show_welcome_on_startup
            })),
            set_show_on_startup: Rc::new(clone!([self => ws], move |show| {
                ws.set_show_welcome_on_startup(show);
            })),
            settings_revision: self.settings_revision.clone(),
        };

        welcome::build_welcome(&self.welcome, &actions)
    }

    /// Builds the keyboard shortcut directory modal.
    pub(super) fn build_keyboard_directory_modal(&self) -> View {
        crate::keyboard_directory::build_keyboard_directory(&self.keyboard_directory)
    }

    /// Builds the Export Crate modal overlay.
    pub(super) fn build_export_modal(&self) -> View {
        crate::export_dialog::build_export_dialog(
            &self.export_dialog,
            Rc::new(clone!([self.project => proj], move || proj.get_untracked())),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(clone!([self.file => file], move || {
                file.borrow()
                    .path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            })),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(clone!([self => ws], move |dir, save_in_dir| {
                ws.complete_export(dir, save_in_dir)
            })),
            #[cfg(target_arch = "wasm32")]
            Rc::new(|_dir| {}),
            Rc::new(clone!([self.lint_panel => lp], move |errors_only| {
                if errors_only {
                    lp.open_errors();
                } else {
                    lp.open_all();
                }
            })),
        )
    }

    /// Builds the Export Vector PDF Deck modal overlay.
    pub(super) fn build_pdf_export_modal(&self) -> View {
        crate::pdf_export_dialog::build_pdf_export_dialog(
            &self.pdf_export_dialog,
            self.project.clone(),
            self.active_screen.clone(),
            self.canvas.assets.clone(),
            self.canvas.custom_widgets.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(clone!([self.file => file], move || {
                file.borrow()
                    .path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            })),
            self.toasts.clone(),
        )
    }

    /// Builds the reactive top-level menus (File, Edit, View, Help) handed to
    /// [`lumina_ui::AppBuilder::menu_bar`].
    ///
    /// On macOS these install into the native screen-top menu bar (merged with
    /// the standard App and Window menus and updated via targeted `muda` diffs);
    /// on Windows, Linux, and web the app runner renders them as a drawn bar
    /// above the workspace.
    pub fn menu_bar_items(&self) -> Vec<MenuBarItem> {
        #[cfg(feature = "profiler")]
        let menu_start = Instant::now();

        // Subscribe to project, selection, file, settings, and shortcut-capture
        // state so menu labels, checkmarks, Open Recent, and live accelerators
        // stay synchronized.
        let _ = self.project.get();
        let has_selection = !self.canvas.selection.get().is_empty();
        let _ = self.file_revision.get();
        let _ = self.settings_revision.get();
        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let recoverable_count = self.recoverable_count.get();

        // Temporarily clear menu accelerators while recording a keybinding so
        // macOS `NSMenu` passes every `⌘` chord through to the recorder.
        let capturing_shortcut = (self.keyboard_directory.visible.get()
            && self.keyboard_directory.capturing.get().is_some())
            || self.inspector.recording_shortcut.get().is_some();
        let sc = |id: lumina_ui::ActionId| {
            if capturing_shortcut {
                None
            } else {
                actions.shortcut(id)
            }
        };

        let items = vec![
            menu_bar_item("File", {
                let recent_entries: Vec<MenuEntry> = {
                    let recent = self.settings.borrow().project.recent_projects.clone();
                    if recent.is_empty() {
                        vec![
                            menu_item("(no recent projects)")
                                .key("recent-empty")
                                .disabled(true)
                                .into(),
                        ]
                    } else {
                        recent
                            .iter()
                            .map(|entry| {
                                let label = std::path::Path::new(&entry.path)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&entry.path)
                                    .to_string();
                                menu_item(&label)
                                    .key(&entry.path)
                                    .action(clone!([self => ws, entry.path => path], move || {
                                        #[cfg(not(target_arch = "wasm32"))]
                                        {
                                            let from_welcome = ws.is_only_welcome_modal_open();
                                            if (!ws.has_open_modal() || from_welcome)
                                                && ws.open_path(std::path::Path::new(&path))
                                                && from_welcome
                                            {
                                                ws.welcome.visible.set(false);
                                            }
                                        }
                                        #[cfg(target_arch = "wasm32")]
                                        let _ = (&ws, &path);
                                    }))
                                    .into()
                            })
                            .collect()
                    }
                };

                let recover_label = if recoverable_count > 0 {
                    format!("Recover Unsaved Work ({recoverable_count})\u{2026}")
                } else {
                    "Recover Unsaved Work\u{2026}".to_string()
                };

                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut file_entries = vec![
                    menu_item("New")
                        .shortcut_opt(sc(keybindings::FILE_NEW))
                        .action(clone!([self => ws], move || {
                            let from_welcome = ws.is_only_welcome_modal_open();
                            if (!ws.has_open_modal() || from_welcome)
                                && ws.new_project()
                                && from_welcome
                            {
                                ws.welcome.visible.set(false);
                            }
                        }))
                        .into(),
                    menu_item("New from Template")
                        .submenu(
                            crate::templates::TEMPLATES
                                .iter()
                                .map(|tpl| {
                                    let id = tpl.id;
                                    menu_item(tpl.name)
                                        .key(format!("template-{id}"))
                                        .action(clone!([self => ws], move || {
                                            let from_welcome = ws.is_only_welcome_modal_open();
                                            if (!ws.has_open_modal() || from_welcome)
                                                && ws.open_template(id)
                                                && from_welcome
                                            {
                                                ws.welcome.visible.set(false);
                                            }
                                        }))
                                        .into()
                                })
                                .collect(),
                        )
                        .into(),
                    menu_item("Open\u{2026}")
                        .shortcut_opt(sc(keybindings::FILE_OPEN))
                        .action(clone!([self => ws], move || {
                            let from_welcome = ws.is_only_welcome_modal_open();
                            if (!ws.has_open_modal() || from_welcome)
                                && ws.open_project()
                                && from_welcome
                            {
                                ws.welcome.visible.set(false);
                            }
                        }))
                        .into(),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                file_entries.push(
                    menu_item("Open Folder\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.open_folder();
                            }
                        }))
                        .into(),
                );
                file_entries.extend([
                    menu_item("Open Recent").submenu(recent_entries).into(),
                    menu_separator(),
                    menu_item("Save")
                        .shortcut_opt(sc(keybindings::FILE_SAVE))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.save();
                            }
                        }))
                        .into(),
                    menu_item("Save As\u{2026}")
                        .shortcut_opt(sc(keybindings::FILE_SAVE_AS))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.save_as();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Version History\u{2026}")
                        .shortcut_opt(sc(keybindings::FILE_VERSION_HISTORY))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws.show_version_history();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws;
                            }
                        }))
                        .into(),
                    menu_item(&recover_label)
                        .disabled(recoverable_count == 0)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() || ws.is_only_welcome_modal_open() {
                                ws.welcome.visible.set(false);
                                ws.show_recovery_dialog();
                            }
                        }))
                        .into(),
                    menu_item("Welcome\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.welcome.visible.set(true);
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Import App Theme\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws.import_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws;
                            }
                        }))
                        .into(),
                    menu_item("Export App Theme\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws.export_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws;
                            }
                        }))
                        .into(),
                    menu_item("Localization & Translations\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                let proj = ws.project.get_untracked();
                                ws.i18n_dialog.open_for(&proj, None);
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Export\u{2026}")
                        .shortcut_opt(sc(keybindings::FILE_EXPORT))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.open_export();
                            }
                        }))
                        .into(),
                    menu_item("Export Vector PDF\u{2026}")
                        .shortcut_opt(sc(keybindings::FILE_EXPORT_PDF))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.open_pdf_export();
                            }
                        }))
                        .into(),
                ]);
                file_entries
            }),
            menu_bar_item("Edit", {
                // Standard editing commands dispatch through the responder chain
                // (`dispatch_command`) and stay enabled so focused text fields
                // in the Inspector, Search, Preferences, or Welcome dialogs
                // receive ⌘Z/⇧⌘Z/⌘X/⌘C/⌘V/⌘A before falling back to canvas
                // operations via `AppBuilder::on_command`.
                vec![
                    menu_item("Undo")
                        .shortcut_opt(sc(keybindings::EDIT_UNDO))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::Undo))
                        .into(),
                    menu_item("Redo")
                        .shortcut_opt(sc(keybindings::EDIT_REDO))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::Redo))
                        .into(),
                    menu_separator(),
                    menu_item("Cut")
                        .shortcut_opt(sc(keybindings::EDIT_CUT))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::Cut))
                        .into(),
                    menu_item("Copy")
                        .shortcut_opt(sc(keybindings::EDIT_COPY))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::Copy))
                        .into(),
                    menu_item("Paste")
                        .shortcut_opt(sc(keybindings::EDIT_PASTE))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::Paste))
                        .into(),
                    menu_item("Duplicate")
                        .shortcut_opt(sc(keybindings::EDIT_DUPLICATE))
                        .disabled(!has_selection && self.mode.get() == WorkspaceMode::Screens)
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.duplicate_selected(),
                                WorkspaceMode::Flow => {
                                    if let crate::flow_view::FlowSelection::Screen(idx) =
                                        ws.flow_view.selection.get_untracked()
                                    {
                                        ws.duplicate_screen(idx);
                                    }
                                }
                                WorkspaceMode::Materials => {
                                    ws.materials_view.duplicate_selected()
                                }
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_item("Delete")
                        .shortcut_opt(sc(keybindings::EDIT_DELETE))
                        .disabled(!has_selection && self.mode.get() == WorkspaceMode::Screens)
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.delete_selected(),
                                WorkspaceMode::Flow => {
                                    if !ws.flow_view.delete_selected_edge()
                                        && let crate::flow_view::FlowSelection::Screen(idx) =
                                            ws.flow_view.selection.get_untracked()
                                    {
                                        ws.delete_screen(idx);
                                        ws.flow_view
                                            .selection
                                            .set(crate::flow_view::FlowSelection::None);
                                    }
                                }
                                WorkspaceMode::Materials => ws.materials_view.delete_selected(),
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_item("Select All")
                        .shortcut_opt(sc(keybindings::EDIT_SELECT_ALL))
                        .action(|| lumina_ui::dispatch_command(StandardCommand::SelectAll))
                        .into(),
                    menu_separator(),
                    menu_item("Lock / Unlock")
                        .shortcut_opt(sc(keybindings::EDIT_TOGGLE_LOCK))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.toggle_lock_selected();
                            }
                        }))
                        .into(),
                    menu_item("Hide / Show")
                        .shortcut_opt(sc(keybindings::EDIT_TOGGLE_HIDE))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.toggle_hide_selected();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Wrap in VStack")
                        .shortcut_opt(sc(keybindings::CANVAS_WRAP))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.wrap_selected();
                            }
                        }))
                        .into(),
                    menu_item("Unwrap")
                        .shortcut_opt(sc(keybindings::CANVAS_UNWRAP))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.unwrap_selected();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Create Component")
                        .shortcut_opt(sc(keybindings::CANVAS_CREATE_COMPONENT))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.create_component_from_selection();
                            }
                        }))
                        .into(),
                    menu_item("Detach Instance")
                        .shortcut_opt(sc(keybindings::CANVAS_DETACH_INSTANCE))
                        .disabled(!has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.detach_selected_instances();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Find\u{2026}")
                        .shortcut_opt(sc(keybindings::CANVAS_SEARCH))
                        .action(clone!([self => ws], move || {
                            if ws.search_visible.get_untracked() || !ws.has_open_modal() {
                                ws.toggle_search();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Preferences\u{2026}")
                        .shortcut_opt(sc(keybindings::APP_PREFERENCES))
                        .action(clone!([self => ws], move || {
                            if ws.prefs.visible.get_untracked() {
                                ws.prefs.cancel();
                            } else if !ws.has_open_modal() {
                                ws.prefs.visible.set(true);
                            }
                        }))
                        .into(),
                ]
            }),
            menu_bar_item("View", {
                let focus_on = self.canvas.focus_overlay.get();
                let focus_menu_label = if focus_on {
                    "Hide Focus Order Overlay"
                } else {
                    "Show Focus Order Overlay"
                };
                let active_mode = self.mode.get();
                #[cfg(not(target_arch = "wasm32"))]
                let live_active = self.live_connect.view_active.get();
                #[cfg(target_arch = "wasm32")]
                let live_active = false;
                let not_screens = live_active || active_mode != WorkspaceMode::Screens;
                let sim = self.canvas.a11y_simulation.get();
                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut view_items = vec![
                    menu_item("Command Palette\u{2026}")
                        .shortcut_opt(sc(keybindings::APP_COMMAND_PALETTE))
                        .action(clone!([self => ws], move || {
                            if ws.command_palette_visible.get_untracked() {
                                ws.toggle_command_palette();
                            } else if !ws.has_open_modal() || ws.is_only_welcome_modal_open() {
                                ws.welcome.visible.set(false);
                                ws.toggle_command_palette();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Screens Workspace")
                        .shortcut_opt(sc(keybindings::WORKSPACE_SCREENS))
                        .checked(!live_active && active_mode == WorkspaceMode::Screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.switch_mode(WorkspaceMode::Screens);
                            }
                        }))
                        .into(),
                    menu_item("Flow Workspace")
                        .shortcut_opt(sc(keybindings::WORKSPACE_FLOW))
                        .checked(!live_active && active_mode == WorkspaceMode::Flow)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.switch_mode(WorkspaceMode::Flow);
                            }
                        }))
                        .into(),
                    menu_item("Theme Workspace")
                        .shortcut_opt(sc(keybindings::WORKSPACE_THEME))
                        .checked(!live_active && active_mode == WorkspaceMode::Theme)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.switch_mode(WorkspaceMode::Theme);
                            }
                        }))
                        .into(),
                    menu_item("Materials Workspace")
                        .shortcut_opt(sc(keybindings::WORKSPACE_MATERIALS))
                        .checked(!live_active && active_mode == WorkspaceMode::Materials)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.switch_mode(WorkspaceMode::Materials);
                            }
                        }))
                        .into(),
                    menu_item("Distribute Workspace")
                        .shortcut_opt(sc(keybindings::WORKSPACE_DISTRIBUTE))
                        .checked(!live_active && active_mode == WorkspaceMode::Distribute)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.switch_mode(WorkspaceMode::Distribute);
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Live Preview")
                        .shortcut_opt(sc(keybindings::CANVAS_PREVIEW))
                        .checked(self.preview.active.get())
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.toggle_preview();
                            }
                        }))
                        .into(),
                    menu_item(focus_menu_label)
                        .shortcut_opt(sc(keybindings::VIEW_FOCUS_OVERLAY))
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal()
                                && ws.is_screens_canvas_active()
                                && !ws.preview.active.get_untracked()
                            {
                                ws.canvas.toggle_focus_overlay();
                            }
                        }))
                        .into(),
                    menu_item(if self.lint_panel.open.get() {
                        "Hide Design Lint"
                    } else {
                        "Design Lint"
                    })
                    .shortcut_opt(sc(keybindings::VIEW_DESIGN_LINT))
                    .action(clone!([self => ws], move || {
                        if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                            ws.lint_panel.toggle();
                        }
                    }))
                    .into(),
                    menu_item(if self.canvas.lint_badges_visible.get() {
                        "Hide Canvas Lint Badges"
                    } else {
                        "Show Canvas Lint Badges"
                    })
                    .shortcut_opt(sc(keybindings::VIEW_LINT_BADGES))
                    .disabled(not_screens)
                    .action(clone!([self => ws], move || {
                        if !ws.has_open_modal()
                            && ws.is_screens_canvas_active()
                            && !ws.preview.active.get_untracked()
                        {
                            ws.toggle_lint_badges();
                        }
                    }))
                    .into(),
                    menu_item(if self.canvas.grid_visible.get() {
                        "Hide Canvas Grid"
                    } else {
                        "Show Canvas Grid"
                    })
                    .shortcut_opt(sc(keybindings::VIEW_CANVAS_GRID))
                    .disabled(not_screens)
                    .action(clone!([self => ws], move || {
                        if !ws.has_open_modal()
                            && ws.is_screens_canvas_active()
                            && !ws.preview.active.get_untracked()
                        {
                            ws.toggle_canvas_grid();
                        }
                    }))
                    .into(),
                    menu_item("Accessibility Audit Report\u{2026}")
                        .shortcut_opt(sc(keybindings::VIEW_A11Y_REPORT))
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                                ws.open_a11y_report();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Simulate High Contrast")
                        .checked(sim.high_contrast)
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.a11y_simulation.update(|s| s.high_contrast = !s.high_contrast);
                            }
                        }))
                        .into(),
                    menu_item("Simulate Large Text (200%)")
                        .checked(
                            sim.effective_text_scale()
                                == crate::a11y_audit::TextScalePreset::Scale200,
                        )
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.a11y_simulation.update(|s| s.toggle_large_text());
                            }
                        }))
                        .into(),
                    menu_item("Simulate RTL Layout")
                        .checked(sim.rtl_preview)
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.a11y_simulation.update(|s| s.rtl_preview = !s.rtl_preview);
                            }
                        }))
                        .into(),
                    menu_item("Cycle Color Vision")
                        .shortcut_opt(sc(keybindings::VIEW_CYCLE_COLOR_VISION))
                        .disabled(not_screens && !self.preview.active.get())
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal()
                                && (ws.preview.active.get_untracked()
                                    || ws.is_screens_canvas_active())
                            {
                                ws.cycle_color_vision();
                            }
                        }))
                        .into(),
                    menu_item(format!("Color Vision ({})", sim.color_vision.short_label()))
                        .disabled(not_screens)
                        .submenu(
                            crate::a11y_audit::ColorVisionMode::ALL
                                .iter()
                                .map(|&mode| {
                                    menu_item(mode.label())
                                        .checked(sim.color_vision == mode)
                                        .action(clone!(
                                            [self => ws],
                                            move || {
                                                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                                    ws.canvas.a11y_simulation.update(|s| s.color_vision = mode);
                                                }
                                            }
                                        ))
                                        .into()
                                })
                                .collect(),
                        )
                        .into(),
                    menu_separator(),
                    menu_item("Zoom In")
                        .shortcut_opt(sc(keybindings::VIEW_ZOOM_IN))
                        .disabled(
                            live_active
                                || !matches!(
                                    active_mode,
                                    WorkspaceMode::Screens | WorkspaceMode::Flow
                                ),
                        )
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.zoom_in(),
                                WorkspaceMode::Flow => ws.flow_view.zoom_in(),
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_item("Zoom Out")
                        .shortcut_opt(sc(keybindings::VIEW_ZOOM_OUT))
                        .disabled(
                            live_active
                                || !matches!(
                                    active_mode,
                                    WorkspaceMode::Screens | WorkspaceMode::Flow
                                ),
                        )
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.zoom_out(),
                                WorkspaceMode::Flow => ws.flow_view.zoom_out(),
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Zoom to Fit")
                        .shortcut_opt(sc(keybindings::VIEW_ZOOM_FIT))
                        .disabled(
                            live_active
                                || !matches!(
                                    active_mode,
                                    WorkspaceMode::Screens | WorkspaceMode::Flow
                                ),
                        )
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.zoom_to_fit(),
                                WorkspaceMode::Flow => ws.flow_view.fit_view(),
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_item("Zoom to Selection")
                        .shortcut_opt(sc(keybindings::VIEW_ZOOM_SELECTION))
                        .disabled(not_screens || !has_selection)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.zoom_to_selection();
                            }
                        }))
                        .into(),
                    menu_item("Zoom to 100%")
                        .shortcut_opt(sc(keybindings::VIEW_ZOOM_100))
                        .disabled(
                            live_active
                                || !matches!(
                                    active_mode,
                                    WorkspaceMode::Screens | WorkspaceMode::Flow
                                ),
                        )
                        .action(clone!([self => ws], move || {
                            if ws.has_open_modal() || ws.is_live_connect_active() {
                                return;
                            }
                            match ws.mode.get_untracked() {
                                WorkspaceMode::Screens => ws.canvas.zoom_to_100(),
                                WorkspaceMode::Flow => ws.flow_view.zoom_to_100(),
                                _ => {}
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Cycle Artboard Size Preset")
                        .shortcut_opt(sc(keybindings::VIEW_CYCLE_ARTBOARD_PRESET))
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.cycle_preset();
                            }
                        }))
                        .into(),
                    menu_item("Flip Artboard Orientation")
                        .shortcut_opt(sc(keybindings::VIEW_FLIP_ARTBOARD_ORIENTATION))
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.flip_active_artboard_orientation();
                            }
                        }))
                        .into(),
                    menu_item("Fit Artboard to Content")
                        .disabled(not_screens)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                                ws.canvas.fit_active_artboard_to_content();
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Reset Panel Layout")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.reset_panel_layout();
                            }
                        }))
                        .into(),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let lc_label = if self.live_connect.is_connected() {
                        "Live Connect (Connected)\u{2026}"
                    } else {
                        "Live Connect\u{2026}"
                    };
                    view_items.push(menu_separator());
                    view_items.push(
                        menu_item(lc_label)
                            .action(clone!([self => ws], move || {
                                if !ws.has_open_modal() {
                                    ws.live_connect.open_dialog();
                                }
                            }))
                            .into(),
                    );
                }
                view_items
            }),
            menu_bar_item("Help", {
                let active_mode = self.mode.get();
                let guide_open = self.view_guide.is_open();
                let toggle_label = if guide_open {
                    format!("Hide {} Guide", active_mode.label())
                } else {
                    format!("Show {} Guide", active_mode.label())
                };
                let mode_manual_label = format!("Open {} Manual\u{2026}", active_mode.label());
                vec![
                    menu_item(&toggle_label)
                        .shortcut_opt(sc(keybindings::APP_VIEW_GUIDE))
                        .action(clone!([self => ws], move || {
                            if !ws.keyboard_directory.is_capturing() && !ws.has_open_modal() {
                                ws.toggle_active_view_guide();
                            }
                        }))
                        .into(),
                    menu_item(&mode_manual_label)
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.open_manual_for(Some(active_mode));
                            }
                        }))
                        .into(),
                    menu_item("Builder Manual\u{2026}")
                        .action(clone!([self => ws], move || {
                            if !ws.has_open_modal() {
                                ws.open_manual_for(None);
                            }
                        }))
                        .into(),
                    menu_separator(),
                    menu_item("Keyboard Shortcuts\u{2026}")
                        .shortcut_opt(sc(keybindings::APP_KEYBOARD_DIRECTORY))
                        .action(clone!([self => ws], move || {
                            if ws.keyboard_directory.is_capturing() {
                                return;
                            }
                            if ws.keyboard_directory.visible.get_untracked() {
                                ws.keyboard_directory.close();
                            } else if !ws.has_open_modal() {
                                ws.keyboard_directory.open();
                            }
                        }))
                        .into(),
                ]
            }),
        ];

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:menu_bar", menu_start.elapsed());

        items
    }

    #[inline(never)]
    pub(super) fn build_left_sidebar(&self) -> View {
        let screen_list = component(
            "screen_list",
            clone!([self => ws], move || {
                #[cfg(feature = "profiler")]
                let start = Instant::now();
                let v = ws.build_screen_list();
                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("workspace:screen_list", start.elapsed());
                v
            }),
        );
        let layers = component(
            "layers",
            clone!([self.tree_panel => tree_panel], move || tree_panel.build()),
        );
        let bottom_panel = self.build_left_bottom_panel();

        let layers_palette_split = split_view(layers, bottom_panel)
            .vertical()
            .ratio(&self.left_layers_ratio)
            .min_first(96.0)
            .min_second(160.0)
            .build()
            .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0));

        split_view(screen_list, layers_palette_split)
            .vertical()
            .first_size(&self.left_screens_height)
            .min_first(84.0)
            .max_first(360.0)
            .min_second(260.0)
            .build()
            .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0))
    }

    #[inline(never)]
    fn build_left_bottom_panel(&self) -> View {
        // Switch the active lower-sidebar tab directly in the root build
        // (matching `self.mode.get()` in `build`) so any child `component(...)`
        // inside a tab — notably `list_view`'s `virtual_list` component in the
        // Icons tab — is registered at root-build time and marked installed by
        // `sync_components`.
        let active_tab = self.left_bottom_tab.get();

        let tab_bar = component(
            "left_bottom_tabs",
            clone!([self => ws], move || ws.build_left_bottom_tabs()),
        );

        let body = match active_tab {
            LeftBottomTab::Widgets => component(
                "palette_widgets",
                clone!([self.palette => palette], move || palette.build()),
            ),
            LeftBottomTab::Icons => self.icon_browser.build(),
            LeftBottomTab::Assets => component(
                "asset_sidebar",
                clone!([self.asset_sidebar => asset_sidebar], move || {
                    asset_sidebar.build()
                }),
            ),
            LeftBottomTab::Tokens => component(
                "token_inspector",
                clone!([self.token_inspector => token_inspector], move || {
                    token_inspector.build()
                }),
            ),
        };

        vstack(vec![tab_bar, divider().build(), body])
            .gap(Space::None)
            .build()
            .key("palette")
            .with_style(|s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(lumina::Overflow::Hidden)
            })
    }

    #[inline(never)]
    fn build_left_bottom_tabs(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let active_tab = self.left_bottom_tab.get();

        // Track project + asset revision so the broken-asset count indicator stays live.
        let proj = self.project.get();
        let _ = self.assets_revision.get();
        let broken_count = {
            #[cfg(not(target_arch = "wasm32"))]
            let dir = self
                .file
                .borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            let mut store = self.assets.borrow_mut();
            #[cfg(not(target_arch = "wasm32"))]
            let report = crate::assets::scan_project_assets(&proj, &mut store, dir.as_deref());
            #[cfg(target_arch = "wasm32")]
            let report = crate::assets::scan_project_assets(&proj, &mut store);
            report.broken_image_count()
        };

        let focus = theme.focus_ring();
        let make_tab = |tab: LeftBottomTab, text: String, tip: String, warn: bool| -> View {
            let is_active = active_tab == tab;
            let text_col = if is_active {
                tc.text
            } else if warn {
                tc.error
            } else {
                tc.text_secondary
            };
            let bg = if is_active {
                crate::theme::accent_pill(tc.primary, tc.surface, 0.14).0
            } else {
                lumina::Color::TRANSPARENT
            };
            let key = match tab {
                LeftBottomTab::Widgets => "left-bottom-tab-widgets",
                LeftBottomTab::Icons => "left-bottom-tab-icons",
                LeftBottomTab::Assets => "left-bottom-tab-assets",
                LeftBottomTab::Tokens => "left-bottom-tab-tokens",
            };
            let tab_view = View::new()
                .key(key)
                .role(Role::Tab)
                .label(&text)
                .a11y_selected(is_active)
                .focusable(true)
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .padding_vh(Space::Px(5.0), Space::Px(4.0))
                        .background(bg)
                        .corner_radius(Radius::Sm)
                        .justify(lumina::JustifyContent::Center)
                        .align(AlignItems::Center)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(&text)
                        .caption()
                        .color(text_col)
                        .truncate()
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(clone!(
                    [
                        self.left_bottom_tab => sig,
                        self.token_inspector.store.highlighted_token => clear_hl,
                    ],
                    move || {
                        sig.set(tab);
                        if tab != LeftBottomTab::Tokens {
                            clear_hl.set(None);
                        }
                    }
                ));
            Tooltip::new(tip)
                .key(format!("{key}-tip"))
                .placement(OverlayAlignment::Top)
                .trigger(tab_view)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        };

        let (assets_label, assets_tip) = if broken_count > 0 {
            (
                format!("Assets ({broken_count}!)"),
                format!(
                    "Project images and icons ({broken_count} missing or broken image reference{})",
                    if broken_count == 1 { "" } else { "s" }
                ),
            )
        } else {
            (
                "Assets".to_string(),
                "Project images, icons, and broken-link checker".to_string(),
            )
        };

        lumina_ui::layout::hstack(vec![
            make_tab(
                LeftBottomTab::Widgets,
                "Widgets".to_string(),
                "Searchable widget catalog — drag onto the canvas or press Enter".to_string(),
                false,
            ),
            make_tab(
                LeftBottomTab::Icons,
                "Icons".to_string(),
                "Search Lucide, Material, and custom SVG icon libraries".to_string(),
                false,
            ),
            make_tab(
                LeftBottomTab::Assets,
                assets_label,
                assets_tip,
                broken_count > 0,
            ),
            make_tab(
                LeftBottomTab::Tokens,
                "Tokens".to_string(),
                "Inspect design tokens, usage counts, and batch adjustments".to_string(),
                false,
            ),
        ])
        .gap(Space::Px(2.0))
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .padding_vh(Space::Px(4.0), Space::Px(6.0))
                .background(tc.surface)
        })
    }

    #[inline(never)]
    pub(super) fn build_main_area(&self) -> View {
        let left_sidebar = self.build_left_sidebar();
        let canvas_view = component(
            "canvas",
            clone!([self.canvas => canvas], move || {
                // Track selection so the canvas rebuilds with updated
                // highlights when nodes are selected from the tree panel.
                // render_node reads selection via get_untracked, so without
                // this explicit read the canvas Effect wouldn't subscribe.
                let _ = canvas.selection.get();
                canvas.build_active()
            }),
        );
        let inspector_panel = component(
            "inspector",
            clone!([self.inspector => inspector], move || inspector.build()),
        );

        let inner_split = split_view(canvas_view, inspector_panel)
            .ratio(&self.inner_ratio)
            .min_first(200.0)
            .min_second(220.0)
            .max_second(380.0)
            .build();

        let outer_split = split_view(left_sidebar, inner_split)
            .ratio(&self.outer_ratio)
            .min_first(180.0)
            .max_first(440.0)
            .min_second(400.0)
            .build();

        // Main area fills all remaining vertical space
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .child(outer_split)
    }

    /// Builds the toolbar: tool-mode toggles + zoom controls.
    pub(super) fn build_toolbar(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let active_mode = self.canvas.tool_mode.get();
        let widget_icons = WidgetIcons::current();
        let toolbar_icons = ToolbarIcons::builtin();

        // Active tool highlight color.
        let (active_bg, active_accent_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.15);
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

            let btn = interactive_surface(icon_view)
                .active(is_active)
                .corner_radius(Radius::Px(btn_radius))
                .background(bg)
                .label(lbl)
                .on_click(clone!([self.canvas.tool_mode => tool_mode], move || {
                    tool_mode.set(mode)
                }))
                .build()
                .with_style(|s| s.width(btn_size).height(btn_size).center());

            let wrapped = Tooltip::new(tip)
                .key(format!("tb-{lbl}"))
                .trigger(btn)
                .placement(OverlayAlignment::Bottom)
                .build();

            ToolbarItem::custom(wrapped)
        };

        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();

        let cursor_source = toolbar_icons.cursor;
        let hand_source = toolbar_icons.hand;

        let select_tip = keybindings::tooltip_with_shortcut(
            "Selection tool",
            actions,
            keybindings::TOOLS_SELECT,
        );
        let hand_tip =
            keybindings::tooltip_with_shortcut("Hand tool", actions, keybindings::TOOLS_HAND);

        let select_btn = tool_btn(
            cursor_source,
            "Selection tool",
            &select_tip,
            active_mode == ToolMode::Select,
            ToolMode::Select,
        );
        let pan_btn = tool_btn(
            hand_source,
            "Hand tool",
            &hand_tip,
            active_mode == ToolMode::Pan,
            ToolMode::Pan,
        );

        let active_ws_mode = self.mode.get();
        #[cfg(not(target_arch = "wasm32"))]
        let live_active = self.live_connect.view_active.get();
        #[cfg(target_arch = "wasm32")]
        let live_active = false;
        let mode_pill = |lbl: &str, tip: &str, target: WorkspaceMode| -> View {
            let is_on = !live_active && active_ws_mode == target;
            let bg = if is_on {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };
            let fg = if is_on { tc.text } else { tc.text_secondary };
            let slug = target.label().to_lowercase();
            let pill = interactive_surface(
                label(lbl)
                    .typography(theme.text_style(TextTier::Caption))
                    .color(fg)
                    .weight(if is_on {
                        lumina::FontWeight::SemiBold
                    } else {
                        lumina::FontWeight::Normal
                    })
                    .build(),
            )
            .key(format!("tb-mode-{slug}"))
            .active(is_on)
            .padding_vh(Space::Px(0.0), Space::Sm)
            .corner_radius(Radius::Px(btn_radius))
            .background(bg)
            .label(format!("{lbl} workspace"))
            .on_click(clone!([self => ws], move || ws.switch_mode(target)))
            .build()
            .with_style(|s| s.height(btn_size).center());
            let action_id = match target {
                WorkspaceMode::Screens => keybindings::WORKSPACE_SCREENS,
                WorkspaceMode::Flow => keybindings::WORKSPACE_FLOW,
                WorkspaceMode::Theme => keybindings::WORKSPACE_THEME,
                WorkspaceMode::Materials => keybindings::WORKSPACE_MATERIALS,
                WorkspaceMode::Distribute => keybindings::WORKSPACE_DISTRIBUTE,
            };
            let full_tip = keybindings::tooltip_with_shortcut(tip, actions, action_id);
            Tooltip::new(full_tip)
                .key(format!("tb-mode-tip-{slug}"))
                .trigger(pill)
                .placement(OverlayAlignment::Bottom)
                .build()
        };

        let mode_switcher = ToolbarItem::custom(
            lumina_ui::layout::hstack([
                mode_pill(
                    "Screens",
                    "Visual canvas, layers, and inspector",
                    WorkspaceMode::Screens,
                ),
                mode_pill(
                    "Flow",
                    "Screen navigation graph and transitions",
                    WorkspaceMode::Flow,
                ),
                mode_pill(
                    "Theme",
                    "Colors, typography, and contrast audit",
                    WorkspaceMode::Theme,
                ),
                mode_pill(
                    "Materials",
                    "Reusable surfaces, borders, and elevation",
                    WorkspaceMode::Materials,
                ),
                mode_pill(
                    "Distribute",
                    "Package and export standalone builds",
                    WorkspaceMode::Distribute,
                ),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );

        let guide_btn = ToolbarItem::custom(crate::view_guide::build_guide_toolbar_button(
            &self.view_guide,
            self.mode.clone(),
            crate::view_guide::GuideButtonStyle {
                height: btn_size,
                radius: btn_radius,
                active_bg,
            },
            crate::view_guide::GuideActions {
                switch_mode: Rc::new(clone!([self => ws], move |next| ws.switch_mode(next))),
                open_shortcuts: Rc::new(clone!([self.keyboard_directory => kbd], move || {
                    kbd.open()
                })),
                open_docs: Rc::new(clone!([self => ws], move |mode| {
                    ws.open_manual_for(Some(mode))
                })),
            },
        ));

        let preview_detached = self.preview.is_detached();
        let preview_tip = if preview_detached {
            "Focus detached Live Preview window".to_string()
        } else {
            keybindings::tooltip_with_shortcut(
                "Toggle live preview",
                actions,
                keybindings::CANVAS_PREVIEW,
            )
        };
        let play_icon = WidgetIcons::builtin().play;
        let preview_btn = ToolbarItem::custom(
            Tooltip::new(&preview_tip)
                .key("tb-preview")
                .trigger(
                    widgets::button("Preview")
                        .icon(play_icon)
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .active(preview_detached)
                        .on_click(clone!([self => ws], move || ws.toggle_preview()))
                        .build()
                        .with_style(move |s| s.height(btn_size)),
                )
                .placement(OverlayAlignment::Bottom)
                .build(),
        );

        #[cfg(not(target_arch = "wasm32"))]
        let live_btn =
            self.build_live_connect_toolbar_button(btn_size, btn_radius, active_bg, &*theme);

        #[cfg(not(target_arch = "wasm32"))]
        if live_active {
            return toolbar(vec![mode_switcher, ToolbarItem::Spacer, live_btn]).build();
        }

        if active_ws_mode != WorkspaceMode::Screens {
            #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
            let mut items = vec![
                mode_switcher,
                ToolbarItem::Spacer,
                guide_btn,
                ToolbarItem::Separator,
                preview_btn,
            ];
            #[cfg(not(target_arch = "wasm32"))]
            {
                items.push(ToolbarItem::Separator);
                items.push(live_btn);
            }
            return toolbar(items).build();
        }

        // ── Zoom controls ───────────────────────────────────────────────
        let mut items = vec![
            mode_switcher,
            ToolbarItem::Separator,
            select_btn,
            pan_btn,
            ToolbarItem::Separator,
        ];

        if let Some(wi) = widget_icons {
            items.push(
                ToolbarItem::icon(
                    wi.zoom_in,
                    "Zoom in",
                    clone!([self.canvas => canvas], move || canvas.zoom_in()),
                )
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom in",
                    actions,
                    keybindings::VIEW_ZOOM_IN,
                )),
            );
            items.push(
                ToolbarItem::icon(
                    wi.zoom_out,
                    "Zoom out",
                    clone!([self.canvas => canvas], move || canvas.zoom_out()),
                )
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom out",
                    actions,
                    keybindings::VIEW_ZOOM_OUT,
                )),
            );
            items.push(
                ToolbarItem::icon(
                    wi.fullscreen,
                    "Zoom to fit",
                    clone!([self.canvas => canvas], move || canvas.zoom_to_fit()),
                )
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom to fit",
                    actions,
                    keybindings::VIEW_ZOOM_FIT,
                )),
            );
            let has_selection = !self.canvas.selection.get().is_empty();
            let zoom_sel_tip = keybindings::tooltip_with_shortcut(
                "Zoom to selection",
                actions,
                keybindings::VIEW_ZOOM_SELECTION,
            );
            items.push(if has_selection {
                ToolbarItem::icon(
                    wi.fullscreen_exit,
                    "Zoom to selection",
                    clone!([self.canvas => canvas], move || canvas.zoom_to_selection()),
                )
                .with_tooltip(zoom_sel_tip)
            } else {
                ToolbarItem::icon_disabled(wi.fullscreen_exit, "Zoom to selection")
                    .with_tooltip("Select a widget on the canvas to zoom to selection")
            });
        }

        // ── Alignment & distribution (contextual when selection is alignable) ──
        if self.canvas.can_align() {
            let ti = toolbar_icons;

            items.push(ToolbarItem::Separator);

            let align_btn =
                |source: IconSource, lbl: &str, tip: &str, action: AlignAction| -> ToolbarItem {
                    ToolbarItem::icon(
                        source,
                        lbl,
                        clone!([self.canvas => canvas], move || {
                            canvas.align_selected(action)
                        }),
                    )
                    .with_tooltip(tip)
                };

            items.push(align_btn(
                ti.align_left,
                "Align left",
                &keybindings::tooltip_with_shortcut("Align left", actions, keybindings::ALIGN_LEFT),
                AlignAction::Left,
            ));
            items.push(align_btn(
                ti.align_center_h,
                "Align center horizontal",
                &keybindings::tooltip_with_shortcut(
                    "Align center",
                    actions,
                    keybindings::ALIGN_CENTER_H,
                ),
                AlignAction::CenterH,
            ));
            items.push(align_btn(
                ti.align_right,
                "Align right",
                &keybindings::tooltip_with_shortcut(
                    "Align right",
                    actions,
                    keybindings::ALIGN_RIGHT,
                ),
                AlignAction::Right,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                ti.align_top,
                "Align top",
                &keybindings::tooltip_with_shortcut("Align top", actions, keybindings::ALIGN_TOP),
                AlignAction::Top,
            ));
            items.push(align_btn(
                ti.align_center_v,
                "Align center vertical",
                &keybindings::tooltip_with_shortcut(
                    "Align middle",
                    actions,
                    keybindings::ALIGN_CENTER_V,
                ),
                AlignAction::CenterV,
            ));
            items.push(align_btn(
                ti.align_bottom,
                "Align bottom",
                &keybindings::tooltip_with_shortcut(
                    "Align bottom",
                    actions,
                    keybindings::ALIGN_BOTTOM,
                ),
                AlignAction::Bottom,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                ti.distribute_h,
                "Distribute horizontal",
                "Distribute horizontally",
                AlignAction::DistributeH,
            ));
            items.push(align_btn(
                ti.distribute_v,
                "Distribute vertical",
                "Distribute vertically",
                AlignAction::DistributeV,
            ));
        }

        let focus_on = self.canvas.focus_overlay.get();
        let focus_tip = keybindings::tooltip_with_shortcut(
            "Focus Order Overlay",
            actions,
            keybindings::VIEW_FOCUS_OVERLAY,
        );
        let focus_overlay_btn = {
            let color = if focus_on { active_accent_fg } else { tc.text };
            let bg = if focus_on {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };
            let icon_view = icon(crate::icons::FOCUS_ORDER_ICON)
                .size(icon_size)
                .color(color)
                .build();
            let btn = interactive_surface(icon_view)
                .key("tb-focus-overlay-btn")
                .active(focus_on)
                .corner_radius(Radius::Px(btn_radius))
                .background(bg)
                .label("Focus Order Overlay")
                .on_click(clone!([self.canvas => canvas], move || {
                    canvas.toggle_focus_overlay()
                }))
                .build()
                .with_style(|s| s.width(btn_size).height(btn_size).center());
            ToolbarItem::custom(
                Tooltip::new(&focus_tip)
                    .key("tb-focus-overlay")
                    .trigger(btn)
                    .placement(OverlayAlignment::Bottom)
                    .build(),
            )
        };

        let a11y_sim_btn = self.build_a11y_sim_toolbar_button(
            actions, btn_size, icon_size, btn_radius, active_bg, &*theme,
        );

        items.push(ToolbarItem::Spacer);
        items.push(a11y_sim_btn);
        items.push(focus_overlay_btn);
        items.push(ToolbarItem::Separator);
        items.push(guide_btn);
        items.push(ToolbarItem::Separator);
        items.push(preview_btn);
        #[cfg(not(target_arch = "wasm32"))]
        {
            items.push(ToolbarItem::Separator);
            items.push(live_btn);
        }

        toolbar(items).build()
    }

    /// Builds the toolbar Live Connect trigger / connected status pill.
    #[cfg(not(target_arch = "wasm32"))]
    fn build_live_connect_toolbar_button(
        &self,
        btn_size: f32,
        btn_radius: f32,
        active_bg: lumina::Color,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> ToolbarItem {
        use crate::live_connect::ConnectionStatus;

        let tc = theme.colors();
        let status = self.live_connect.status.get();
        let live_active = self.live_connect.view_active.get();
        let live_detached = self.live_connect.detached.get();

        match status {
            ConnectionStatus::Connected { .. } => {
                let pill_text = format!("Live \u{00B7} {}", status.pill_label());
                let bg = if live_active {
                    active_bg
                } else {
                    tc.success.with_alpha(0.14)
                };
                let dot = View::new().style(
                    Style::new()
                        .width(7.0)
                        .height(7.0)
                        .corner_radius(Radius::Full)
                        .background(tc.success)
                        .flex_shrink(0.0),
                );
                let text = label(&pill_text)
                    .caption()
                    .color(if live_active { tc.text } else { tc.success })
                    .weight(lumina::FontWeight::SemiBold)
                    .build();
                let pill = interactive_surface(
                    lumina_ui::layout::hstack([dot, text])
                        .gap(Space::Xs)
                        .build(),
                )
                .key("tb-live-connect-pill")
                .active(live_active || live_detached)
                .padding_vh(Space::Px(0.0), Space::Sm)
                .corner_radius(Radius::Px(btn_radius))
                .background(bg)
                .label(if live_active {
                    "Live Connect settings"
                } else if live_detached {
                    "Focus detached Live Connect window"
                } else {
                    "Open Live Connect view"
                })
                .on_click(clone!([self => ws], move || {
                    if live_active {
                        ws.live_connect.open_dialog();
                    } else {
                        ws.open_or_focus_live_connect();
                    }
                }))
                .build()
                .with_style(|s| s.height(btn_size).center());
                let tip = if live_active {
                    "Connected — click to reconnect or disconnect"
                } else if live_detached {
                    "Focus detached Live Connect window"
                } else {
                    "Return to Live Connect inspector"
                };
                ToolbarItem::custom(
                    Tooltip::new(tip)
                        .key("tb-live-connect-tip")
                        .trigger(pill)
                        .placement(OverlayAlignment::Bottom)
                        .build(),
                )
            }
            ConnectionStatus::Listening { .. } => {
                let pill_text = format!("Listening \u{00B7} {}", status.pill_label());
                let (tint_bg, tint_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
                let bg = if live_active { active_bg } else { tint_bg };
                let dot = View::new().style(
                    Style::new()
                        .width(7.0)
                        .height(7.0)
                        .corner_radius(Radius::Full)
                        .background(tint_fg)
                        .flex_shrink(0.0),
                );
                let text = label(&pill_text)
                    .caption()
                    .color(if live_active { tc.text } else { tint_fg })
                    .weight(lumina::FontWeight::SemiBold)
                    .build();
                let pill = interactive_surface(
                    lumina_ui::layout::hstack([dot, text])
                        .gap(Space::Xs)
                        .build(),
                )
                .key("tb-live-connect-pill")
                .active(live_active)
                .padding_vh(Space::Px(0.0), Space::Sm)
                .corner_radius(Radius::Px(btn_radius))
                .background(bg)
                .label("Live Connect listener settings")
                .on_click(clone!([self.live_connect => lc], move || {
                    lc.mode.set(crate::live_connect::ConnectMode::Listen);
                    lc.open_dialog();
                }))
                .build()
                .with_style(|s| s.height(btn_size).center());
                ToolbarItem::custom(
                    Tooltip::new("Listening for a browser Lumina app — click to configure or stop")
                        .key("tb-live-connect-tip")
                        .trigger(pill)
                        .placement(OverlayAlignment::Bottom)
                        .build(),
                )
            }
            ConnectionStatus::Connecting { .. } => ToolbarItem::custom(
                Tooltip::new("Connecting to running Lumina app — click to view status or cancel")
                    .key("tb-live-connect-tip")
                    .trigger(
                        widgets::button("Connecting\u{2026}")
                            .variant(widgets::ButtonVariant::Secondary)
                            .size(widgets::ControlSize::Small)
                            .build()
                            .key("tb-live-connect-btn")
                            .on_click(clone!([self.live_connect => lc], move || lc.open_dialog())),
                    )
                    .placement(OverlayAlignment::Bottom)
                    .build(),
            ),
            ConnectionStatus::Disconnected | ConnectionStatus::Error { .. } => ToolbarItem::custom(
                Tooltip::new("Inspect a running Lumina app over WebSocket")
                    .key("tb-live-connect-tip")
                    .trigger(
                        widgets::button("Connect")
                            .variant(widgets::ButtonVariant::Secondary)
                            .size(widgets::ControlSize::Small)
                            .build()
                            .key("tb-live-connect-btn")
                            .on_click(clone!([self.live_connect => lc], move || lc.open_dialog())),
                    )
                    .placement(OverlayAlignment::Bottom)
                    .build(),
            ),
        }
    }

    /// Builds the toolbar Accessibility & Color Vision simulation popover button.
    fn build_a11y_sim_toolbar_button(
        &self,
        actions: &lumina_ui::ActionRegistry,
        btn_size: f32,
        icon_size: f32,
        btn_radius: f32,
        active_bg: lumina::Color,
        theme: &dyn lumina_ui::theme::Theme,
    ) -> ToolbarItem {
        use crate::a11y_audit::{
            AccessibilitySimulation, ColorVisionMode, SystemAccentPreset, TextScalePreset,
        };

        let tc = theme.colors();
        let sim = self.canvas.a11y_simulation.get();
        let popover_open = self.a11y_sim_popover_open.get();
        let sim_active = sim.is_canvas_simulation_active();
        let highlighted = sim_active || popover_open;

        let fg = if highlighted { tc.primary } else { tc.text };
        let bg = if highlighted {
            active_bg
        } else {
            lumina::Color::TRANSPARENT
        };

        let mut trigger_children = vec![
            icon(crate::icons::COLOR_VISION_ICON)
                .size(icon_size)
                .color(fg)
                .build(),
        ];
        if sim_active {
            trigger_children.push(
                label(sim.active_summary())
                    .caption()
                    .color(tc.primary)
                    .weight(lumina::FontWeight::SemiBold)
                    .build(),
            );
        }

        let trigger_inner = if sim_active {
            lumina_ui::layout::hstack(trigger_children)
                .gap(Space::Xs)
                .build()
        } else {
            trigger_children
                .into_iter()
                .next()
                .unwrap_or_else(View::new)
        };
        let trigger = interactive_surface(trigger_inner)
            .key("tb-a11y-sim-btn")
            .active(sim_active)
            .corner_radius(Radius::Px(btn_radius))
            .background(bg)
            .label(if sim_active {
                format!("Accessibility simulation: {}", sim.active_summary())
            } else {
                "Accessibility & color vision simulation".to_string()
            })
            .build()
            .with_style(move |s| {
                if sim_active {
                    s.height(btn_size)
                        .padding_vh(Space::Px(0.0), Space::Sm)
                        .center()
                } else {
                    s.width(btn_size).height(btn_size).center()
                }
            });

        let popover = Popover::new(&self.a11y_sim_popover_open)
            .placement(OverlayAlignment::BottomEnd)
            .offset(6.0)
            .trap_focus(true)
            .trigger(trigger)
            .content(clone!(
                [
                    self.canvas.a11y_simulation => sim_sig,
                    self.preview.simulation => preview_sim_sig,
                    self.preview => preview_state,
                    self.project => proj_sig,
                    actions => actions_for_pop,
                ],
                move || {
                    let theme = ThemeContext::current_theme();
                    let tc = theme.colors();
                    let density = theme.density().scale;
                    let cur = sim_sig.get();
                    let proj_snap = proj_sig.get();
                    let hc_mode = proj_snap.high_contrast_mode;
                    let _ = actions_for_pop.revision().get();

                    let mut header_items = vec![
                        label("Accessibility Simulation")
                            .body()
                            .weight(lumina::FontWeight::SemiBold)
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                    ];
                    if cur.is_canvas_simulation_active() {
                        header_items.push(
                            widgets::button("Reset")
                                .variant(widgets::ButtonVariant::Ghost)
                                .size(widgets::ControlSize::Small)
                                .build()
                                .key("a11y-sim-popover-reset")
                                .on_click(clone!(
                                    [sim_sig, preview_sim_sig, preview_state],
                                    move || {
                                        sim_sig.set(AccessibilitySimulation::default());
                                        if preview_state.is_detached() {
                                            preview_sim_sig.set(AccessibilitySimulation::default());
                                        }
                                    }
                                )),
                        );
                    }
                    let header = lumina_ui::layout::hstack(header_items)
                        .gap(Space::Sm)
                        .build()
                        .fill_width();

                    let cvd_labels: Vec<&str> = ColorVisionMode::ALL
                        .iter()
                        .map(|m| m.short_label())
                        .collect();
                    let cvd_idx = ColorVisionMode::ALL
                        .iter()
                        .position(|m| *m == cur.color_vision)
                        .unwrap_or(0);
                    let cvd_picker = widgets::segmented_control_controlled(
                        &cvd_labels,
                        Some(cvd_idx),
                        clone!([sim_sig], move |idx| {
                            let mode = ColorVisionMode::ALL
                                .get(idx)
                                .copied()
                                .unwrap_or(ColorVisionMode::Normal);
                            sim_sig.update(|s| s.color_vision = mode);
                        }),
                    )
                    .key("a11y-sim-popover-cvd")
                    .label("Color vision simulation")
                    .size(widgets::ControlSize::Small)
                    .full_width(true)
                    .build()
                    .key("a11y-sim-popover-cvd");

                    let sc_hint = actions_for_pop
                        .shortcut(keybindings::VIEW_CYCLE_COLOR_VISION)
                        .map(|sc| sc.display());
                    let mut cvd_header_items = vec![
                        label("Color Vision")
                            .caption()
                            .weight(lumina::FontWeight::SemiBold)
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                    ];
                    if let Some(ref sc) = sc_hint {
                        cvd_header_items
                            .push(label(format!("{sc} to cycle")).caption().tertiary().build());
                    }
                    let cvd_header = lumina_ui::layout::hstack(cvd_header_items)
                        .gap(Space::Sm)
                        .build()
                        .fill_width();

                    let hc_off = hc_mode == HighContrastMode::Off;
                    let hc_label = match hc_mode {
                        HighContrastMode::BuiltIn => "High Contrast",
                        HighContrastMode::Custom => "High Contrast (Custom)",
                        HighContrastMode::Off => "High Contrast (Off in Theme)",
                    };
                    let hc_cb = widgets::checkbox(cur.high_contrast && !hc_off, hc_label)
                        .disabled(hc_off)
                        .build()
                        .key("a11y-sim-popover-hc");
                    let hc_cb = if hc_off {
                        hc_cb
                    } else {
                        hc_cb.on_click(clone!([sim_sig], move || {
                            sim_sig.update(|s| s.high_contrast = !s.high_contrast)
                        }))
                    };
                    let hc_toggle = Tooltip::new(if hc_off {
                        "Set High Contrast to Built-in or Custom in Theme workspace to simulate"
                    } else {
                        "Simulate OS High Contrast theme on the canvas"
                    })
                    .key("a11y-sim-popover-hc")
                    .placement(OverlayAlignment::Start)
                    .trigger(hc_cb)
                    .build();

                    let scale_preset = cur.effective_text_scale();
                    let scale_labels: Vec<&str> =
                        TextScalePreset::ALL.iter().map(|p| p.label()).collect();
                    let scale_picker = widgets::segmented_control_controlled(
                        &scale_labels,
                        Some(scale_preset.index()),
                        clone!([sim_sig, preview_sim_sig, preview_state], move |idx| {
                            if let Some(&preset) = TextScalePreset::ALL.get(idx) {
                                sim_sig.update(|s| s.set_text_scale(preset));
                                if preview_state.is_detached() {
                                    preview_sim_sig.update(|s| s.set_text_scale(preset));
                                }
                            }
                        }),
                    )
                    .key("a11y-sim-popover-text-scale")
                    .label("Text scale simulation")
                    .size(widgets::ControlSize::Small)
                    .full_width(true)
                    .build()
                    .key("a11y-sim-popover-text-scale");
                    let mut text_scale_rows = vec![
                        lumina_ui::layout::hstack(vec![
                            label("Text Scale")
                                .caption()
                                .weight(lumina::FontWeight::SemiBold)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            label(scale_preset.label()).caption().tertiary().build(),
                        ])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                        scale_picker,
                    ];
                    if !scale_preset.is_default() && !proj_snap.follow_system_text_scale {
                        text_scale_rows.push(
                            label("Follow System Text Scale is off in Theme settings.")
                                .caption()
                                .tertiary()
                                .wrap()
                                .build(),
                        );
                    }
                    let lt_toggle = vstack(text_scale_rows)
                        .gap(Space::Xs)
                        .build()
                        .key("a11y-sim-popover-lt")
                        .fill_width();

                    let accent_header = lumina_ui::layout::hstack(vec![
                        label("System Accent")
                            .caption()
                            .weight(lumina::FontWeight::SemiBold)
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                        label(cur.system_accent.label())
                            .caption()
                            .tertiary()
                            .build(),
                    ])
                    .gap(Space::Sm)
                    .build()
                    .fill_width();
                    let mut accent_pills: Vec<View> =
                        Vec::with_capacity(SystemAccentPreset::ALL.len());
                    for &preset in &SystemAccentPreset::ALL {
                        let is_selected = cur.system_accent == preset;
                        let key_suffix = preset.short_label().to_ascii_lowercase();
                        let on_pick = clone!(
                            [sim_sig, preview_sim_sig, preview_state],
                            move || {
                                sim_sig.update(|s| s.system_accent = preset);
                                if preview_state.is_detached() {
                                    preview_sim_sig.update(|s| s.system_accent = preset);
                                }
                            }
                        );
                        let pill = if let Some(swatch) = preset.color() {
                            let border_col = if is_selected {
                                tc.text
                            } else {
                                tc.border
                            };
                            Tooltip::new(preset.label())
                                .key(format!("a11y-sim-popover-accent-tip-{key_suffix}"))
                                .placement(OverlayAlignment::Bottom)
                                .trigger(
                                    interactive_surface(
                                        View::new().style(
                                            Style::new()
                                                .size(14.0, 14.0)
                                                .corner_radius(Radius::Full)
                                                .background(swatch),
                                        ),
                                    )
                                    .key(format!("a11y-sim-popover-accent-{key_suffix}"))
                                    .active(is_selected)
                                    .corner_radius(Radius::Full)
                                    .background(if is_selected {
                                        tc.selection
                                    } else {
                                        lumina::Color::TRANSPARENT
                                    })
                                    .border(if is_selected { 2.0 } else { 1.0 }, border_col)
                                    .label(format!("System accent: {}", preset.label()))
                                    .on_click(on_pick)
                                    .build()
                                    .with_style(|s| s.size(22.0, 22.0).center().flex_shrink(0.0)),
                                )
                                .build()
                        } else {
                            interactive_surface(
                                label("Default")
                                    .caption()
                                    .color(if is_selected {
                                        tc.primary
                                    } else {
                                        tc.text_secondary
                                    })
                                    .weight(if is_selected {
                                        lumina::FontWeight::SemiBold
                                    } else {
                                        lumina::FontWeight::Normal
                                    })
                                    .build(),
                            )
                            .key("a11y-sim-popover-accent-default")
                            .active(is_selected)
                            .padding_vh(Space::Px(2.0), Space::Px(7.0))
                            .corner_radius(Radius::Full)
                            .background(if is_selected {
                                tc.selection
                            } else {
                                tc.surface_elevated
                            })
                            .border(
                                1.0,
                                if is_selected { tc.primary } else { tc.border },
                            )
                            .label("System accent: Theme Default")
                            .on_click(on_pick)
                            .build()
                            .no_shrink()
                        };
                        accent_pills.push(pill);
                    }
                    let mut accent_rows = vec![
                        accent_header,
                        lumina_ui::layout::hstack(accent_pills)
                            .gap(Space::Px(6.0))
                            .build()
                            .fill_width(),
                    ];
                    if !cur.system_accent.is_default() {
                        if cur.high_contrast {
                            accent_rows.push(
                                label("High Contrast preserves its own palette.")
                                    .caption()
                                    .tertiary()
                                    .wrap()
                                    .build(),
                            );
                        } else if !proj_snap.follow_system_accent {
                            accent_rows.push(
                                label("Enable Follow System Accent in Theme settings to export.")
                                    .caption()
                                    .tertiary()
                                    .wrap()
                                    .build(),
                            );
                        }
                    }
                    let accent_section = vstack(accent_rows)
                        .gap(Space::Xs)
                        .build()
                        .key("a11y-sim-popover-accent")
                        .fill_width();

                    let rtl_toggle = widgets::checkbox(cur.rtl_preview, "RTL Layout")
                        .build()
                        .key("a11y-sim-popover-rtl")
                        .on_click(clone!([sim_sig], move || {
                            sim_sig.update(|s| s.rtl_preview = !s.rtl_preview)
                        }));

                    let pseudo_cb =
                        widgets::checkbox(cur.pseudolocalize, "Pseudolocalize (+35%)")
                            .build()
                            .key("a11y-sim-popover-pseudo")
                            .on_click(clone!([sim_sig], move || {
                                sim_sig.update(|s| s.pseudolocalize = !s.pseudolocalize)
                            }));
                    let pseudo_toggle = Tooltip::new(
                        "Expand and accent translated text by ~35% to spot clipping, truncation, and unlocalized strings",
                    )
                    .key("a11y-sim-popover-pseudo-tip")
                    .placement(OverlayAlignment::Start)
                    .trigger(pseudo_cb)
                    .build();

                    const ROW1_LOCALES: &[(Option<&str>, &str, &str)] = &[
                        (None, "Auto", "Project Default"),
                        (Some("en-US"), "English", "English \u{00B7} LTR"),
                        (Some("de-DE"), "German", "Deutsch \u{00B7} LTR"),
                        (Some("ja-JP-u-ca-japanese"), "Japanese", "Reiwa \u{00B7} LTR"),
                    ];
                    const ROW2_LOCALES: &[(&str, &str, &str)] = &[
                        ("ar-SA-u-ca-islamic-umalqura", "Arabic", "Hijri \u{00B7} RTL"),
                        ("he-IL-u-ca-hebrew", "Hebrew", "Hebrew \u{00B7} RTL"),
                        ("fa-IR-u-ca-persian", "Persian", "Persian \u{00B7} RTL"),
                        ("th-TH-u-ca-buddhist", "Thai", "Buddhist \u{00B7} LTR"),
                    ];
                    let extra_project_locales: Vec<String> = proj_snap
                        .i18n
                        .locales
                        .keys()
                        .filter(|tag| {
                            let base = tag.split("-u-").next().unwrap_or(tag.as_str());
                            let in_row1 = ROW1_LOCALES.iter().any(|(t, _, _)| {
                                *t == Some(tag.as_str())
                                    || t.and_then(|s| s.split("-u-").next())
                                        .is_some_and(|b| b.eq_ignore_ascii_case(base))
                            });
                            let in_row2 = ROW2_LOCALES.iter().any(|(t, _, _)| {
                                *t == tag.as_str()
                                    || t.split("-u-")
                                        .next()
                                        .is_some_and(|b| b.eq_ignore_ascii_case(base))
                            });
                            !in_row1 && !in_row2
                        })
                        .cloned()
                        .collect();
                    let row1_idx = ROW1_LOCALES
                        .iter()
                        .position(|(tag, _, _)| *tag == cur.preview_locale.as_deref());
                    let row2_idx = cur.preview_locale.as_deref().and_then(|active| {
                        ROW2_LOCALES
                            .iter()
                            .position(|(tag, _, _)| *tag == active)
                    });
                    let active_locale_meta: String = row1_idx
                        .map(|i| ROW1_LOCALES[i].2.to_string())
                        .or_else(|| row2_idx.map(|i| ROW2_LOCALES[i].2.to_string()))
                        .or_else(|| {
                            cur.preview_locale.as_deref().map(|tag| {
                                let dir = lumina_ui::i18n::LocaleTag::parse(tag)
                                    .map(|l| if l.is_rtl() { "RTL" } else { "LTR" })
                                    .unwrap_or("LTR");
                                format!("Project \u{00B7} {dir}")
                            })
                        })
                        .unwrap_or_else(|| "Project Default".to_string());

                    let row1_labels: Vec<&str> = ROW1_LOCALES.iter().map(|(_, s, _)| *s).collect();
                    let row2_labels: Vec<&str> = ROW2_LOCALES.iter().map(|(_, s, _)| *s).collect();
                    let locale_row1 = widgets::segmented_control_controlled(
                        &row1_labels,
                        row1_idx,
                        clone!([sim_sig], move |idx| {
                            if let Some((tag, _, _)) = ROW1_LOCALES.get(idx) {
                                sim_sig.update(|s| {
                                    s.preview_locale = tag.map(str::to_string);
                                });
                            }
                        }),
                    )
                    .key("a11y-sim-popover-locale-row1")
                    .label("Preview language (left-to-right)")
                    .size(widgets::ControlSize::Small)
                    .full_width(true)
                    .build();
                    let locale_row2 = widgets::segmented_control_controlled(
                        &row2_labels,
                        row2_idx,
                        clone!([sim_sig], move |idx| {
                            if let Some((tag, _, _)) = ROW2_LOCALES.get(idx) {
                                sim_sig.update(|s| {
                                    s.preview_locale = Some((*tag).to_string());
                                });
                            }
                        }),
                    )
                    .key("a11y-sim-popover-locale-row2")
                    .label("Preview language (right-to-left and regional)")
                    .size(widgets::ControlSize::Small)
                    .full_width(true)
                    .build();
                    let locale_header = lumina_ui::layout::hstack(vec![
                        label("Preview Language")
                            .caption()
                            .weight(lumina::FontWeight::SemiBold)
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                        label(active_locale_meta).caption().tertiary().build(),
                    ])
                    .gap(Space::Sm)
                    .build()
                    .fill_width();
                    let mut locale_picker_rows = vec![locale_header, locale_row1, locale_row2];
                    if !extra_project_locales.is_empty() {
                        for (chunk_idx, chunk) in extra_project_locales.chunks(4).enumerate() {
                            let extra_labels: Vec<String> = chunk
                                .iter()
                                .map(|tag| match tag.split('-').next().unwrap_or(tag).to_ascii_lowercase().as_str() {
                                    "fr" => "French".to_string(),
                                    "es" => "Spanish".to_string(),
                                    "it" => "Italian".to_string(),
                                    "pt" => "Portuguese".to_string(),
                                    "zh" => "Chinese".to_string(),
                                    "ko" => "Korean".to_string(),
                                    "nl" => "Dutch".to_string(),
                                    "ru" => "Russian".to_string(),
                                    _ => tag.clone(),
                                })
                                .collect();
                            let extra_refs: Vec<&str> =
                                extra_labels.iter().map(String::as_str).collect();
                            let chunk_owned: Vec<String> = chunk.to_vec();
                            let chunk_sel = cur.preview_locale.as_deref().and_then(|active| {
                                chunk.iter().position(|tag| tag == active)
                            });
                            let locale_extra_row = widgets::segmented_control_controlled(
                                &extra_refs,
                                chunk_sel,
                                clone!([sim_sig], move |idx| {
                                    if let Some(tag) = chunk_owned.get(idx) {
                                        sim_sig.update(|s| {
                                            s.preview_locale = Some(tag.clone());
                                        });
                                    }
                                }),
                            )
                            .key(format!("a11y-sim-popover-locale-extra-{chunk_idx}"))
                            .label("Project languages")
                            .size(widgets::ControlSize::Small)
                            .full_width(chunk.len() >= 4)
                            .build();
                            locale_picker_rows.push(locale_extra_row);
                        }
                    }
                    let locale_picker = vstack(locale_picker_rows)
                        .gap(Space::Xs)
                        .build()
                        .fill_width();

                    vstack(vec![
                        header,
                        cvd_header,
                        cvd_picker,
                        divider().build(),
                        hc_toggle,
                        rtl_toggle,
                        pseudo_toggle,
                        divider().build(),
                        lt_toggle,
                        accent_section,
                        divider().build(),
                        locale_picker,
                    ])
                    .gap(Space::Sm)
                    .build()
                    .with_style(move |s| s.width((284.0 * density).round()).padding(Space::Md))
                }
            ))
            .build();

        let base_tip = if sim_active {
            format!("Accessibility simulation: {}", sim.active_summary())
        } else {
            "Accessibility & color vision simulation".to_string()
        };
        let tip = keybindings::tooltip_with_shortcut(
            &base_tip,
            actions,
            keybindings::VIEW_CYCLE_COLOR_VISION,
        );
        ToolbarItem::custom(
            Tooltip::new(tip)
                .key("tb-a11y-sim-tip")
                .trigger(popover)
                .placement(OverlayAlignment::Bottom)
                .build(),
        )
    }

    /// Builds the status bar: file state, selection count, screen name,
    /// zoom level, and the app theme picker.
    pub(super) fn build_status_bar(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        #[cfg(not(target_arch = "wasm32"))]
        if self.live_connect.view_active.get() {
            return self.build_live_connect_status_bar(tc);
        }

        let sel_count = self.canvas.selection.get().len();
        let proj = self.project.get();
        let active_comp = self
            .active_component
            .get()
            .and_then(|cid| proj.component_by_id(&cid));
        let screen_badge: View = if let Some(comp) = active_comp {
            lumina_ui::layout::hstack(vec![
                icon(crate::icons::COMPONENT_ICON)
                    .size(11.0)
                    .color(tc.text_secondary)
                    .build()
                    .no_shrink(),
                label(&comp.name).tier(TextTier::Caption).truncate().build(),
            ])
            .gap(Space::Xs)
            .build()
        } else {
            let name = proj
                .screens
                .get(self.active_screen.get())
                .map(|s| s.name.as_str())
                .unwrap_or("\u{2014}");
            label(name).tier(TextTier::Caption).truncate().build()
        };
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

        // App theme picker (select in status bar right section).
        // Signal lives on Workspace so the select's open/closed state survives rebuilds.
        let custom_label = proj
            .custom_theme
            .as_ref()
            .map(|ct| format!("Custom: {}", ct.name));
        let has_custom = custom_label.is_some();
        let mut theme_names: Vec<&str> = AppTheme::ALL.iter().map(|t| t.name()).collect();
        if let Some(ref lbl) = custom_label {
            theme_names.push(lbl.as_str());
        }
        let active_pole = self.theme_view.active_pole.get();
        let displayed_theme_idx = proj
            .active_app_theme_for_pole(active_pole == crate::theme_editor::ThemePole::Dark)
            .index();
        self.app_theme.sync(Some(displayed_theme_idx));
        let theme_select_tip = if proj.is_adaptive() {
            format!(
                "App theme (Follow OS: Light = {}, Dark = {}). Picking a paired family updates both modes.",
                proj.app_theme.name(),
                proj.effective_dark_app_theme().name(),
            )
        } else {
            "App theme applied to the design canvas and exported app".to_string()
        };
        let theme_select = Tooltip::new(theme_select_tip)
            .key("sb-theme-select-tip")
            .placement(OverlayAlignment::Top)
            .trigger(
                widgets::select_with_state(&theme_names, &self.app_theme)
                    .label("App theme")
                    .in_status_bar()
                    .on_change(clone!([self => ws], move |idx: usize, _label: &str| {
                        ws.select_status_bar_theme(idx, has_custom);
                    }))
                    .build(),
            )
            .build();

        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let zoom_readout = component(
            "sb_zoom_readout",
            clone!(
                [
                    self.canvas => canvas,
                    self.keyboard_directory.actions => actions,
                ],
                move || {
                    let zoom_pct = (canvas.zoom.get() * 100.0) as u32;
                    let _ = actions.revision().get();
                    let zoom_tip = keybindings::tooltip_with_shortcut(
                        "Zoom to fit",
                        &actions,
                        keybindings::VIEW_ZOOM_FIT,
                    );
                    Tooltip::new(&zoom_tip)
                        .key("sb-zoom-tip")
                        .trigger(
                            interactive_surface(label(format!("{zoom_pct}%")).caption().build())
                                .padding_vh(Space::Px(1.0), Space::Px(4.0))
                                .corner_radius(Radius::Px(3.0))
                                .label(format!("Zoom {zoom_pct}% — click to fit"))
                                .on_click(clone!([canvas], move || canvas.zoom_to_fit()))
                                .build(),
                        )
                        .placement(OverlayAlignment::Top)
                        .build()
                }
            ),
        );

        // File label uses accessible accent ink when dirty so the bullet glyph
        // reads as a state indicator with AA contrast on every theme.
        let file_color = if dirty {
            crate::theme::accent_ink(tc.primary, tc.surface)
        } else {
            tc.text_secondary
        };

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut center_items = vec![screen_badge];

        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.build_runner.state.get() {
                crate::ship::BuildState::Running { stage, .. } => {
                    let (build_bg, build_fg) =
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
                    let status_pill = interactive_surface(
                        label(format!("Building: {stage}\u{2026}"))
                            .caption()
                            .color(build_fg)
                            .weight(lumina::FontWeight::SemiBold)
                            .build(),
                    )
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .background(build_bg)
                    .corner_radius(Radius::Px(4.0))
                    .label("Open Distribute build progress")
                    .on_click(clone!([self => ws], move || {
                        ws.switch_mode(WorkspaceMode::Distribute)
                    }))
                    .build();

                    let cancel_pill =
                        interactive_surface(label("Cancel").caption().color(tc.error).build())
                            .padding_vh(Space::Px(1.0), Space::Px(5.0))
                            .background(tc.error.with_alpha(0.12))
                            .corner_radius(Radius::Px(4.0))
                            .label("Cancel active build")
                            .on_click(clone!([self.build_runner => runner], move || {
                                runner.cancel()
                            }))
                            .build();

                    center_items.push(
                        lumina_ui::layout::hstack([status_pill, cancel_pill])
                            .gap(Space::Px(4.0))
                            .build(),
                    );
                }
                crate::ship::BuildState::Cancelling { .. } => {
                    center_items.push(
                        label("Cancelling build\u{2026}")
                            .caption()
                            .color(tc.warning)
                            .build(),
                    );
                }
                _ => {}
            }

            let lc_status = self.live_connect.status.get();
            match &lc_status {
                crate::live_connect::ConnectionStatus::Connected { .. } => {
                    let dot = View::new().style(
                        Style::new()
                            .width(6.0)
                            .height(6.0)
                            .corner_radius(Radius::Full)
                            .background(tc.success)
                            .flex_shrink(0.0),
                    );
                    let live_pill = interactive_surface(
                        lumina_ui::layout::hstack([
                            dot,
                            label(format!("Live \u{00B7} {}", lc_status.pill_label()))
                                .caption()
                                .color(tc.success)
                                .weight(lumina::FontWeight::SemiBold)
                                .build(),
                        ])
                        .gap(Space::Xs)
                        .build(),
                    )
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .background(tc.success.with_alpha(0.14))
                    .corner_radius(Radius::Px(4.0))
                    .label("Return to Live Connect")
                    .on_click(clone!([self => ws], move || {
                        ws.open_or_focus_live_connect()
                    }))
                    .build();
                    center_items.push(live_pill);
                }
                crate::live_connect::ConnectionStatus::Listening { .. } => {
                    let (pill_bg, pill_fg) =
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
                    let dot = View::new().style(
                        Style::new()
                            .width(6.0)
                            .height(6.0)
                            .corner_radius(Radius::Full)
                            .background(pill_fg)
                            .flex_shrink(0.0),
                    );
                    let listen_pill = interactive_surface(
                        lumina_ui::layout::hstack([
                            dot,
                            label(format!("Listening \u{00B7} {}", lc_status.pill_label()))
                                .caption()
                                .color(pill_fg)
                                .weight(lumina::FontWeight::SemiBold)
                                .build(),
                        ])
                        .gap(Space::Xs)
                        .build(),
                    )
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .background(pill_bg)
                    .corner_radius(Radius::Px(4.0))
                    .label("Open Live Connect listener settings")
                    .on_click(clone!([self.live_connect => lc], move || {
                        lc.mode.set(crate::live_connect::ConnectMode::Listen);
                        lc.open_dialog();
                    }))
                    .build();
                    center_items.push(listen_pill);
                }
                _ => {}
            }
        }

        let mut right_items: Vec<View> = Vec::new();
        {
            let sim = self.canvas.a11y_simulation.get();
            if sim.is_canvas_simulation_active() {
                let summary = sim.active_summary();
                let (sim_bg, sim_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
                let close_icon = WidgetIcons::builtin().close;
                right_items.push(
                    Tooltip::new("Canvas accessibility simulation active — click to reset")
                        .key("sb-a11y-sim-tip")
                        .trigger(
                            interactive_surface(
                                lumina_ui::layout::hstack([
                                    label(format!("Accessibility: {summary}"))
                                        .caption()
                                        .color(sim_fg)
                                        .weight(lumina::FontWeight::SemiBold)
                                        .build(),
                                    icon(close_icon)
                                        .size(10.0)
                                        .color(sim_fg)
                                        .build()
                                        .no_shrink(),
                                ])
                                .gap(Space::Xs)
                                .build(),
                            )
                            .key("sb-a11y-sim-pill")
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .background(sim_bg)
                            .corner_radius(Radius::Px(4.0))
                            .label("Reset canvas accessibility simulation")
                            .on_click(clone!([self.canvas.a11y_simulation => sim_sig], move || {
                                sim_sig.set(crate::a11y_audit::AccessibilitySimulation::default());
                            }))
                            .build(),
                        )
                        .build(),
                );
            }
        }
        {
            let lint_report = self.lint_panel.evaluate_live();
            let errs = lint_report.error_count();
            let warns = lint_report.warning_count();
            let infos = lint_report.info_count();
            let lint_open = self.lint_panel.open.get();
            let wi = WidgetIcons::builtin();
            let (pill_content, pill_bg): (View, lumina::Color) = if errs > 0 {
                let mut parts = vec![
                    icon(wi.error)
                        .size(11.0)
                        .color(tc.error)
                        .build()
                        .no_shrink(),
                    label(if warns > 0 {
                        format!("{errs}")
                    } else {
                        format!("{errs} lint")
                    })
                    .caption()
                    .color(tc.error)
                    .weight(lumina::FontWeight::SemiBold)
                    .build(),
                ];
                if warns > 0 {
                    parts.push(
                        icon(wi.warning)
                            .size(11.0)
                            .color(tc.warning)
                            .build()
                            .no_shrink(),
                    );
                    parts.push(
                        label(format!("{warns}"))
                            .caption()
                            .color(tc.warning)
                            .weight(lumina::FontWeight::SemiBold)
                            .build(),
                    );
                }
                (
                    lumina_ui::layout::hstack(parts).gap(Space::Xs).build(),
                    tc.error.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if warns > 0 {
                (
                    lumina_ui::layout::hstack([
                        icon(wi.warning)
                            .size(11.0)
                            .color(tc.warning)
                            .build()
                            .no_shrink(),
                        label(format!("{warns} lint"))
                            .caption()
                            .color(tc.warning)
                            .weight(lumina::FontWeight::SemiBold)
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                    tc.warning.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if infos > 0 {
                (
                    label(format!("Lint \u{00B7} {infos}"))
                        .caption()
                        .color(tc.text_secondary)
                        .build(),
                    if lint_open {
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.16).0
                    } else {
                        lumina::Color::TRANSPARENT
                    },
                )
            } else {
                (
                    lumina_ui::layout::hstack([
                        icon(wi.checkmark)
                            .size(11.0)
                            .color(tc.success)
                            .build()
                            .no_shrink(),
                        label("Lint").caption().color(tc.success).build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                    if lint_open {
                        tc.success.with_alpha(0.18)
                    } else {
                        lumina::Color::TRANSPARENT
                    },
                )
            };
            let lint_tip = keybindings::tooltip_with_shortcut(
                "Toggle Design Lint panel",
                &self.keyboard_directory.actions,
                keybindings::VIEW_DESIGN_LINT,
            );
            right_items.push(
                Tooltip::new(&lint_tip)
                    .key("sb-lint-tip")
                    .trigger(
                        interactive_surface(pill_content)
                            .key("sb-lint-pill")
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .background(pill_bg)
                            .corner_radius(Radius::Px(4.0))
                            .label("Toggle Design Lint panel")
                            .on_click(clone!([self.lint_panel => lp], move || lp.toggle()))
                            .build(),
                    )
                    .placement(OverlayAlignment::Top)
                    .build(),
            );
        }
        // Appearance mode badge + Design canvas Light/Dark preview toggle.
        let appearance_pill = if proj.is_adaptive() {
            let is_dark = active_pole == crate::theme_editor::ThemePole::Dark;
            let pill_text = if is_dark {
                "Follow OS: Dark"
            } else {
                "Follow OS: Light"
            };
            let next_pole = if is_dark {
                crate::theme_editor::ThemePole::Light
            } else {
                crate::theme_editor::ThemePole::Dark
            };
            let tip_text = if is_dark {
                format!(
                    "Follow OS pair: Light ({}) / Dark ({}) \u{2014} click to preview Light mode",
                    proj.app_theme.name(),
                    proj.effective_dark_app_theme().name(),
                )
            } else {
                format!(
                    "Follow OS pair: Light ({}) / Dark ({}) \u{2014} click to preview Dark mode",
                    proj.app_theme.name(),
                    proj.effective_dark_app_theme().name(),
                )
            };
            let (app_bg, app_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
            Tooltip::new(&tip_text)
                .key("sb-appearance-tip")
                .trigger(
                    interactive_surface(
                        label(pill_text)
                            .caption()
                            .color(app_fg)
                            .weight(lumina::FontWeight::Medium)
                            .build(),
                    )
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .background(app_bg)
                    .corner_radius(Radius::Px(4.0))
                    .label(&tip_text)
                    .on_click(clone!([self => ws], move || {
                        ws.theme_view.active_pole.set(next_pole);
                        ws.sync_app_theme_picker();
                        ws.theme_view.refresh_chrome_preview();
                    }))
                    .build(),
                )
                .placement(OverlayAlignment::Top)
                .build()
        } else {
            let pill_text = match proj.active_color_scheme() {
                lumina::ColorScheme::Dark => "Dark only",
                lumina::ColorScheme::Light => "Light only",
            };
            Tooltip::new("Open Theme workspace to configure app appearance")
                .key("sb-appearance-tip")
                .trigger(
                    interactive_surface(label(pill_text).caption().build())
                        .padding_vh(Space::Px(1.0), Space::Px(6.0))
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Px(4.0))
                        .label("Open Theme workspace to configure app appearance")
                        .on_click(clone!([self => ws], move || {
                            ws.switch_mode(WorkspaceMode::Theme)
                        }))
                        .build(),
                )
                .placement(OverlayAlignment::Top)
                .build()
        };
        if let Some(comp) = active_comp {
            let cls = proj.breakpoints.classify(comp.width);
            let ab_text = format!(
                "{}\u{00D7}{} \u{00B7} {}",
                comp.width.round() as i32,
                comp.height.round() as i32,
                cls.label()
            );
            let ab_readout = Tooltip::new("Component master preview dimensions")
                .key("sb-artboard-tip")
                .trigger(
                    interactive_surface(label(ab_text).caption().build())
                        .padding_vh(Space::Px(1.0), Space::Px(5.0))
                        .corner_radius(Radius::Px(3.0))
                        .label("Component preview dimensions and size class")
                        .build(),
                )
                .placement(OverlayAlignment::Top)
                .build();
            right_items.push(ab_readout);
        } else {
            let active_screen_idx = self.active_screen.get();
            let artboards = proj.effective_artboards(active_screen_idx);
            let active_ab_idx = self
                .canvas
                .active_artboard
                .get()
                .min(artboards.len().saturating_sub(1));
            if let Some(ab) = artboards.get(active_ab_idx) {
                let cls = proj.breakpoints.classify(ab.width);
                let ab_text = if artboards.len() > 1 {
                    format!(
                        "{} \u{00B7} {}\u{00D7}{} \u{00B7} {} ({}/{})",
                        ab.name,
                        ab.width.round() as i32,
                        ab.height.round() as i32,
                        cls.label(),
                        active_ab_idx + 1,
                        artboards.len()
                    )
                } else {
                    format!(
                        "{}\u{00D7}{} \u{00B7} {}",
                        ab.width.round() as i32,
                        ab.height.round() as i32,
                        cls.label()
                    )
                };
                let ab_tip = keybindings::tooltip_with_shortcut(
                    "Cycle artboard size preset",
                    actions,
                    keybindings::VIEW_CYCLE_ARTBOARD_PRESET,
                );
                let ab_readout = Tooltip::new(&ab_tip)
                    .key("sb-artboard-tip")
                    .trigger(
                        interactive_surface(label(ab_text).caption().build())
                            .padding_vh(Space::Px(1.0), Space::Px(5.0))
                            .corner_radius(Radius::Px(3.0))
                            .label(
                                "Artboard dimensions and size class — click to cycle size preset",
                            )
                            .on_click(
                                clone!([self.canvas => canvas], move || canvas.cycle_preset()),
                            )
                            .build(),
                    )
                    .placement(OverlayAlignment::Top)
                    .build();
                right_items.push(ab_readout);
            }
        }
        right_items.push(appearance_pill);
        right_items.push(theme_select);
        right_items.push(zoom_readout);

        let full_file_tip = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.file
                    .borrow()
                    .path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "Unsaved project".to_string())
            }
            #[cfg(target_arch = "wasm32")]
            {
                file_text.clone()
            }
        };
        let file_pill = Tooltip::new(full_file_tip)
            .key("sb-file-tip")
            .placement(OverlayAlignment::Top)
            .trigger(
                label(&file_text)
                    .caption()
                    .color(file_color)
                    .truncate()
                    .build()
                    .with_style(|s| s.min_width(0.0).max_width(240.0)),
            )
            .build();
        let mut left_items = vec![file_pill];
        if dirty && self.autosave_saved_at.get().is_some() {
            left_items.push(
                Tooltip::new(
                    "Crash-recovery draft saved automatically (your project file is unchanged until you Save)",
                )
                .key("sb-draft-saved-tip")
                .placement(OverlayAlignment::Top)
                .trigger(label("Draft saved").caption().tertiary().build())
                .build(),
            );
        }
        left_items.push(label(&sel_text).tier(TextTier::Caption).build());

        status_bar()
            .left(left_items)
            .center(center_items)
            .right(right_items)
            .build()
    }

    /// Status bar rendered while the 3-pane Live Connect inspector is active.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn build_live_connect_status_bar(&self, tc: &lumina_ui::theme::ThemeColors) -> View {
        let status = self.live_connect.status.get();
        let snapshot = self.live_connect.snapshot.get();
        let selected_id = self.live_connect.selected_id.get();
        let override_count = self.live_connect.total_override_count.get();

        let addr = status.short_address().unwrap_or("Disconnected").to_string();
        let is_listening = matches!(
            status,
            crate::live_connect::ConnectionStatus::Listening { .. }
        );

        let (_, listening_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
        let dot_color = if is_listening {
            listening_fg
        } else {
            tc.success
        };
        let left_items = vec![
            lumina_ui::layout::hstack([
                View::new().style(
                    Style::new()
                        .width(6.0)
                        .height(6.0)
                        .corner_radius(Radius::Full)
                        .background(dot_color)
                        .flex_shrink(0.0),
                ),
                label(if is_listening {
                    format!("Listening: {addr}")
                } else {
                    format!("Live: {addr}")
                })
                .caption()
                .color(dot_color)
                .weight(lumina::FontWeight::SemiBold)
                .build(),
            ])
            .gap(Space::Xs)
            .build(),
        ];

        let center_text = match snapshot.as_ref() {
            Some(root) => format!(
                "{} widgets \u{00B7} {:.0}\u{00D7}{:.0}",
                crate::live_connect::count_nodes(root),
                root.bounds[2],
                root.bounds[3]
            ),
            None if is_listening => "Waiting for browser app\u{2026}".to_string(),
            None => "Waiting for snapshot\u{2026}".to_string(),
        };
        let center_items = vec![label(center_text).caption().build()];

        let mut right_items = Vec::new();
        if override_count > 0 {
            let noun = if override_count == 1 { "edit" } else { "edits" };
            right_items.push(
                label(format!("{override_count} live {noun}"))
                    .caption()
                    .color(tc.primary)
                    .weight(lumina::FontWeight::SemiBold)
                    .build()
                    .with_style(|s| {
                        s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .background(tc.primary.with_alpha(0.14))
                            .corner_radius(Radius::Px(4.0))
                    }),
            );
        }
        if let Some(id) = selected_id {
            right_items.push(label(format!("Selected #{id}")).caption().build());
        }
        right_items.push(
            interactive_surface(
                label(if is_listening {
                    "Stop Listening"
                } else {
                    "Disconnect"
                })
                .caption()
                .color(tc.error)
                .weight(lumina::FontWeight::SemiBold)
                .build(),
            )
            .padding_vh(Space::Px(1.0), Space::Px(6.0))
            .background(tc.error.with_alpha(0.12))
            .corner_radius(Radius::Px(4.0))
            .label(if is_listening {
                "Stop Live Connect listener"
            } else {
                "Disconnect Live Connect"
            })
            .on_click(clone!([self.live_connect => lc], move || lc.disconnect()))
            .build(),
        );

        status_bar()
            .left(left_items)
            .center(center_items)
            .right(right_items)
            .build()
    }
}
