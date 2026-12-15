//! Workspace chrome: menu bar, toolbar, left sidebar, main area split, status bar, and modals.

use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{AlignItems, CursorStyle, Role, Style, StyleOverride, View};
use lumina_ui::Radius;
use lumina_ui::component;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Popover, Tooltip};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, IconSource, MenuEntry, ToolbarItem, icon, menu_bar, menu_bar_item, menu_item,
    menu_separator, split_view, status_bar, toolbar,
};

use crate::canvas::{AlignAction, ToolMode};
use crate::description::AppTheme;
#[cfg(not(target_arch = "wasm32"))]
use crate::description::Project;
use crate::edit;
use crate::icons::ToolbarIcons;
use crate::keybindings;
use crate::materials_view::WorkspaceMode;

use super::{LeftBottomTab, Workspace};

impl Workspace {
    /// Builds the crash recovery modal overlay.
    pub(super) fn build_recovery_modal(&self) -> View {
        use crate::recovery_dialog::{RecoveryDialogActions, build_recovery_dialog};

        let ws_recover = self.clone();
        let ws_discard = self.clone();
        let ws_discard_all = self.clone();
        let ws_dismiss = self.clone();
        let actions = RecoveryDialogActions {
            recover: Rc::new(move |entry| ws_recover.recover_entry(entry)),
            discard_entry: Rc::new(move |entry| ws_discard.discard_recovery_entry(entry)),
            discard_all: Rc::new(move || ws_discard_all.discard_all_recovery()),
            on_dismiss: Rc::new(move || {
                if ws_dismiss.recovery_dialog.take_open_welcome_on_close() {
                    ws_dismiss.welcome.visible.set(true);
                }
            }),
        };
        build_recovery_dialog(&self.recovery_dialog, &actions)
    }

    /// Builds the version history modal, reading snapshots dynamically on open
    /// from the workspace's active project file path.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn build_version_history_modal(&self) -> View {
        use crate::version_history_dialog::{VersionHistoryActions, build_version_history};

        let restore_ws = self.clone();
        let list_file = self.file.clone();
        let actions = VersionHistoryActions {
            restore: Rc::new(move |project: Project| restore_ws.restore_snapshot(project)),
            list_snapshots: Rc::new(move || match list_file.borrow().path.as_ref() {
                Some(p) => crate::version_history::list_snapshots(p),
                None => Vec::new(),
            }),
        };

        build_version_history(&self.version_history, &actions)
    }

    /// Builds the welcome screen modal. Pulls the current recent-projects
    /// list reactively from shared settings and wires action callbacks back
    /// into workspace methods (`new_project`, `open_project`, `open_path`,
    /// `forget_recent`, `open_sample`, `set_show_welcome_on_startup`).
    pub(super) fn build_welcome_modal(&self) -> View {
        use crate::welcome::{self, WelcomeActions};

        let new_ws = self.clone();
        let sample_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let open_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let path_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let forget_ws = self.clone();
        let recent_settings = self.settings.clone();
        let startup_settings = self.settings.clone();
        let set_startup_ws = self.clone();

        let actions = WelcomeActions {
            new_project: Rc::new(move || new_ws.new_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_project: Rc::new(move || open_ws.open_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_path: Rc::new(move |p: std::path::PathBuf| path_ws.open_path(&p)),
            #[cfg(not(target_arch = "wasm32"))]
            forget_recent: Rc::new(move |p: std::path::PathBuf| forget_ws.forget_recent(&p)),
            open_sample: Rc::new(move || sample_ws.open_sample()),
            recent_projects: Rc::new(move || {
                recent_settings.borrow().project.recent_projects.clone()
            }),
            show_on_startup: Rc::new(move || {
                startup_settings.borrow().project.show_welcome_on_startup
            }),
            set_show_on_startup: Rc::new(move |show| {
                set_startup_ws.set_show_welcome_on_startup(show);
            }),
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
        let proj = self.project.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let file = self.file.clone();
        let ws = self.clone();
        let lp = self.lint_panel.clone();
        crate::export_dialog::build_export_dialog(
            &self.export_dialog,
            Rc::new(move || proj.get_untracked()),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(move || {
                file.borrow()
                    .path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            }),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(move |dir, save_in_dir| ws.complete_export(dir, save_in_dir)),
            #[cfg(target_arch = "wasm32")]
            Rc::new(move |dir| {
                let _ = (&ws, dir);
            }),
            Rc::new(move |errors_only| {
                if errors_only {
                    lp.open_errors();
                } else {
                    lp.open_all();
                }
            }),
        )
    }

    /// Builds the reactive menu bar (File, Edit, View, Help).
    pub(super) fn build_menu_bar(&self) -> View {
        #[cfg(feature = "profiler")]
        let menu_start = Instant::now();

        // Subscribe to project, selection, clipboard, file, and settings
        // revisions so Edit > Undo/Redo/Cut/Copy/Paste/Delete and Open Recent
        // stay live-updated.
        let _ = self.project.get();
        let has_selection = !self.canvas.selection.get().is_empty();
        let has_clipboard = !self.canvas.clipboard.get().nodes.is_empty();
        let _ = self.file_revision.get();
        let _ = self.settings_revision.get();
        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let recoverable_count = self.recoverable_count.get();

        let mb = menu_bar(vec![
            menu_bar_item("File", {
                let ws_new = self.clone();
                let ws_open = self.clone();
                #[cfg(not(target_arch = "wasm32"))]
                let ws_open_folder = self.clone();
                let ws_save = self.clone();
                let ws_save_as = self.clone();
                let ws_export = self.clone();
                let welcome_visible = self.welcome.visible.clone();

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
                                        {
                                            ws.open_path(std::path::Path::new(&path));
                                        }
                                        #[cfg(target_arch = "wasm32")]
                                        let _ = (&ws, &path);
                                    })
                                    .into()
                            })
                            .collect()
                    }
                };

                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut file_entries = vec![
                    menu_item("New")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_NEW))
                        .action(move || {
                            ws_new.new_project();
                        })
                        .into(),
                    menu_item("Open\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_OPEN))
                        .action(move || {
                            ws_open.open_project();
                        })
                        .into(),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                file_entries.push(
                    menu_item("Open Folder\u{2026}")
                        .action(move || {
                            ws_open_folder.open_folder();
                        })
                        .into(),
                );
                file_entries.extend([
                    menu_item("Open Recent").submenu(recent_entries).into(),
                    menu_separator(),
                    menu_item("Save")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_SAVE))
                        .action(move || {
                            ws_save.save();
                        })
                        .into(),
                    menu_item("Save As\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_SAVE_AS))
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
                    {
                        let ws_recover = self.clone();
                        let recover_label = if recoverable_count > 0 {
                            format!("Recover Unsaved Work ({recoverable_count})\u{2026}")
                        } else {
                            "Recover Unsaved Work\u{2026}".to_string()
                        };
                        menu_item(&recover_label)
                            .disabled(recoverable_count == 0)
                            .action(move || ws_recover.show_recovery_dialog())
                            .into()
                    },
                    menu_item("Welcome\u{2026}")
                        .action(move || welcome_visible.set(true))
                        .into(),
                    menu_separator(),
                    {
                        let ws_import_theme = self.clone();
                        menu_item("Import App Theme\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_import_theme.import_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_import_theme;
                            })
                            .into()
                    },
                    {
                        let ws_export_theme = self.clone();
                        menu_item("Export App Theme\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_export_theme.export_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_export_theme;
                            })
                            .into()
                    },
                    menu_separator(),
                    menu_item("Export\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_EXPORT))
                        .action(move || ws_export.open_export())
                        .into(),
                ]);
                file_entries
            }),
            menu_bar_item("Edit", {
                let can_undo = self.undo.borrow().can_undo();
                let can_redo = self.undo.borrow().can_redo();
                let ws_undo = self.clone();
                let ws_redo = self.clone();
                let ws_find = self.clone();
                let canvas_cut = self.canvas.clone();
                let canvas_copy = self.canvas.clone();
                let canvas_paste = self.canvas.clone();
                let canvas_dup = self.canvas.clone();
                let canvas_del = self.canvas.clone();
                let canvas_wrap = self.canvas.clone();
                let canvas_unwrap = self.canvas.clone();
                vec![
                    menu_item("Undo")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_UNDO))
                        .disabled(!can_undo)
                        .action(move || ws_undo.undo())
                        .into(),
                    menu_item("Redo")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_REDO))
                        .disabled(!can_redo)
                        .action(move || ws_redo.redo())
                        .into(),
                    menu_separator(),
                    menu_item("Cut")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_CUT))
                        .disabled(!has_selection)
                        .action(move || canvas_cut.cut_selected())
                        .into(),
                    menu_item("Copy")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_COPY))
                        .disabled(!has_selection)
                        .action(move || canvas_copy.copy_selected())
                        .into(),
                    menu_item("Paste")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_PASTE))
                        .disabled(!has_clipboard)
                        .action(move || canvas_paste.paste())
                        .into(),
                    menu_item("Duplicate")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_DUPLICATE))
                        .disabled(!has_selection)
                        .action(move || canvas_dup.duplicate_selected())
                        .into(),
                    menu_item("Delete")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_DELETE))
                        .disabled(!has_selection)
                        .action(move || canvas_del.delete_selected())
                        .into(),
                    menu_separator(),
                    menu_item("Wrap in VStack")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_WRAP))
                        .disabled(!has_selection)
                        .action(move || canvas_wrap.wrap_selected())
                        .into(),
                    menu_item("Unwrap")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_UNWRAP))
                        .disabled(!has_selection)
                        .action(move || canvas_unwrap.unwrap_selected())
                        .into(),
                    menu_separator(),
                    menu_item("Find\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_SEARCH))
                        .action(move || ws_find.open_search())
                        .into(),
                    menu_separator(),
                    menu_item("Preferences\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::APP_PREFERENCES))
                        .action({
                            let visible = self.prefs.visible.clone();
                            move || visible.set(true)
                        })
                        .into(),
                ]
            }),
            menu_bar_item("View", {
                let c_in = self.canvas.clone();
                let c_out = self.canvas.clone();
                let c_fit = self.canvas.clone();
                let c_sel = self.canvas.clone();
                let c_focus = self.canvas.clone();
                let focus_on = self.canvas.focus_overlay.get();
                let focus_menu_label = if focus_on {
                    "Hide Keyboard Navigation Overlay"
                } else {
                    "Show Keyboard Navigation Overlay"
                };
                let ws_screens = self.clone();
                let ws_flow = self.clone();
                let ws_theme = self.clone();
                let ws_materials = self.clone();
                let ws_distribute = self.clone();
                let ws_preview = self.clone();
                let active_mode = self.mode.get();
                #[cfg(not(target_arch = "wasm32"))]
                let live_active = self.live_connect.view_active.get();
                #[cfg(target_arch = "wasm32")]
                let live_active = false;
                let not_screens = live_active || active_mode != WorkspaceMode::Screens;
                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut view_items = vec![
                    menu_item("Screens Workspace")
                        .disabled(!live_active && active_mode == WorkspaceMode::Screens)
                        .action(move || ws_screens.switch_mode(WorkspaceMode::Screens))
                        .into(),
                    menu_item("Flow Workspace")
                        .disabled(!live_active && active_mode == WorkspaceMode::Flow)
                        .action(move || ws_flow.switch_mode(WorkspaceMode::Flow))
                        .into(),
                    menu_item("Theme Workspace")
                        .disabled(!live_active && active_mode == WorkspaceMode::Theme)
                        .action(move || ws_theme.switch_mode(WorkspaceMode::Theme))
                        .into(),
                    menu_item("Materials Workspace")
                        .disabled(!live_active && active_mode == WorkspaceMode::Materials)
                        .action(move || ws_materials.switch_mode(WorkspaceMode::Materials))
                        .into(),
                    menu_item("Distribute Workspace")
                        .disabled(!live_active && active_mode == WorkspaceMode::Distribute)
                        .action(move || ws_distribute.switch_mode(WorkspaceMode::Distribute))
                        .into(),
                    menu_separator(),
                    menu_item("Live Preview")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_PREVIEW))
                        .action(move || ws_preview.toggle_preview())
                        .into(),
                    menu_item(focus_menu_label)
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_FOCUS_OVERLAY))
                        .disabled(not_screens)
                        .action(move || c_focus.toggle_focus_overlay())
                        .into(),
                    menu_item(if self.lint_panel.open.get() {
                        "Hide Design Lint"
                    } else {
                        "Design Lint"
                    })
                    .shortcut_opt(actions.shortcut(keybindings::VIEW_DESIGN_LINT))
                    .action({
                        let lp = self.lint_panel.clone();
                        move || lp.toggle()
                    })
                    .into(),
                    menu_item(if self.canvas.lint_badges_visible.get() {
                        "Hide Canvas Lint Badges"
                    } else {
                        "Show Canvas Lint Badges"
                    })
                    .shortcut_opt(actions.shortcut(keybindings::VIEW_LINT_BADGES))
                    .disabled(not_screens)
                    .action({
                        let ws_badges = self.clone();
                        move || ws_badges.toggle_lint_badges()
                    })
                    .into(),
                    menu_item("Accessibility Audit Report\u{2026}")
                        .action({
                            let dlg = self.a11y_report_dialog.clone();
                            move || dlg.open()
                        })
                        .into(),
                    menu_separator(),
                    menu_item(if self.canvas.a11y_simulation.get().high_contrast {
                        "\u{2713} Simulate High Contrast"
                    } else {
                        "Simulate High Contrast"
                    })
                    .disabled(not_screens)
                    .action({
                        let sim_sig = self.canvas.a11y_simulation.clone();
                        move || {
                            sim_sig.update(|s| s.high_contrast = !s.high_contrast);
                        }
                    })
                    .into(),
                    menu_item(if self.canvas.a11y_simulation.get().large_text {
                        "\u{2713} Simulate Large Text (200%)"
                    } else {
                        "Simulate Large Text (200%)"
                    })
                    .disabled(not_screens)
                    .action({
                        let sim_sig = self.canvas.a11y_simulation.clone();
                        move || {
                            sim_sig.update(|s| s.large_text = !s.large_text);
                        }
                    })
                    .into(),
                    menu_item("Cycle Color Vision")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_CYCLE_COLOR_VISION))
                        .disabled(not_screens)
                        .action({
                            let ws_cvd = self.clone();
                            move || ws_cvd.cycle_color_vision()
                        })
                        .into(),
                    menu_item({
                        let cvd = self.canvas.a11y_simulation.get().color_vision;
                        format!("Color Vision ({})", cvd.short_label())
                    })
                    .disabled(not_screens)
                    .submenu(
                        crate::a11y_audit::ColorVisionMode::ALL
                            .iter()
                            .map(|&mode| {
                                let active = self.canvas.a11y_simulation.get().color_vision == mode;
                                let text = if active {
                                    format!("\u{2713} {}", mode.label())
                                } else {
                                    mode.label().to_string()
                                };
                                let sim_sig = self.canvas.a11y_simulation.clone();
                                menu_item(text)
                                    .action(move || {
                                        sim_sig.update(|s| s.color_vision = mode);
                                    })
                                    .into()
                            })
                            .collect(),
                    )
                    .into(),
                    menu_separator(),
                    menu_item("Zoom In")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_IN))
                        .disabled(not_screens)
                        .action(move || c_in.zoom_in())
                        .into(),
                    menu_item("Zoom Out")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_OUT))
                        .disabled(not_screens)
                        .action(move || c_out.zoom_out())
                        .into(),
                    menu_separator(),
                    menu_item("Zoom to Fit")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_FIT))
                        .disabled(not_screens)
                        .action(move || c_fit.zoom_to_fit())
                        .into(),
                    menu_item("Zoom to Selection")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_SELECTION))
                        .disabled(not_screens || !has_selection)
                        .action(move || c_sel.zoom_to_selection())
                        .into(),
                    menu_separator(),
                    menu_item("Cycle Artboard Size Preset")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_CYCLE_ARTBOARD_PRESET))
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.cycle_preset()
                        })
                        .into(),
                    menu_item("Flip Artboard Orientation")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_FLIP_ARTBOARD_ORIENTATION))
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.flip_active_artboard_orientation()
                        })
                        .into(),
                    menu_item("Fit Artboard to Content")
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.fit_active_artboard_to_content()
                        })
                        .into(),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let lc = self.live_connect.clone();
                    let lc_label = if lc.is_connected() {
                        "Live Connect (Connected)\u{2026}"
                    } else {
                        "Live Connect\u{2026}"
                    };
                    view_items.push(menu_separator());
                    view_items.push(menu_item(lc_label).action(move || lc.open_dialog()).into());
                }
                view_items
            }),
            menu_bar_item("Help", {
                let kbd = self.keyboard_directory.clone();
                let active_mode = self.mode.get();
                let guide_open = self.view_guide.is_open();
                let vg_toggle = self.view_guide.clone();
                let ws_mode_docs = self.clone();
                let ws_home_docs = self.clone();
                let toggle_label = if guide_open {
                    format!("Hide {} Guide", active_mode.label())
                } else {
                    format!("Show {} Guide", active_mode.label())
                };
                let mode_manual_label = format!("Open {} Manual\u{2026}", active_mode.label());
                vec![
                    menu_item(&toggle_label)
                        .shortcut_opt(actions.shortcut(keybindings::APP_VIEW_GUIDE))
                        .action(move || vg_toggle.toggle(active_mode))
                        .into(),
                    menu_item(&mode_manual_label)
                        .action(move || ws_mode_docs.open_manual_for(Some(active_mode)))
                        .into(),
                    menu_item("Builder Manual\u{2026}")
                        .action(move || ws_home_docs.open_manual_for(None))
                        .into(),
                    menu_separator(),
                    menu_item("Keyboard Shortcuts\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::APP_KEYBOARD_DIRECTORY))
                        .action(move || kbd.open())
                        .into(),
                ]
            }),
        ])
        .build();

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:menu_bar", menu_start.elapsed());

        mb
    }

    #[inline(never)]
    pub(super) fn build_left_sidebar(&self) -> View {
        let screen_list = component("screen_list", {
            let ws = self.clone();
            move || {
                #[cfg(feature = "profiler")]
                let start = Instant::now();
                let v = ws.build_screen_list();
                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("workspace:screen_list", start.elapsed());
                v
            }
        });
        let layers = component("layers", {
            let tree_panel = self.tree_panel.clone();
            move || tree_panel.build()
        });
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

        let tab_bar = component("left_bottom_tabs", {
            let ws = self.clone();
            move || ws.build_left_bottom_tabs()
        });

        let body = match active_tab {
            LeftBottomTab::Widgets => component("palette_widgets", {
                let palette = self.palette.clone();
                move || palette.build()
            }),
            LeftBottomTab::Icons => self.icon_browser.build(),
            LeftBottomTab::Assets => component("asset_sidebar", {
                let asset_sidebar = self.asset_sidebar.clone();
                move || asset_sidebar.build()
            }),
            LeftBottomTab::Tokens => component("token_inspector", {
                let token_inspector = self.token_inspector.clone();
                move || token_inspector.build()
            }),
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
        let caption = theme.text_style(TextTier::Caption);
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

        let make_tab = |tab: LeftBottomTab, text: String, warn: bool| -> View {
            let is_active = active_tab == tab;
            let sig = self.left_bottom_tab.clone();
            let clear_hl = self.token_inspector.store.highlighted_token.clone();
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
            View::new()
                .key(key)
                .role(Role::Tab)
                .label(&text)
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
                        .typography(caption)
                        .color(text_col)
                        .truncate()
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(move || {
                    sig.set(tab);
                    if tab != LeftBottomTab::Tokens {
                        clear_hl.set(None);
                    }
                })
        };

        let assets_label = if broken_count > 0 {
            format!("Assets ({broken_count}!)")
        } else {
            "Assets".to_string()
        };

        lumina_ui::layout::hstack(vec![
            make_tab(LeftBottomTab::Widgets, "Widgets".to_string(), false),
            make_tab(LeftBottomTab::Icons, "Icons".to_string(), false),
            make_tab(LeftBottomTab::Assets, assets_label, broken_count > 0),
            make_tab(LeftBottomTab::Tokens, "Tokens".to_string(), false),
        ])
        .gap(Space::Px(2.0))
        .align(AlignItems::Center)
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
        let canvas_view = component("canvas", {
            let canvas = self.canvas.clone();
            move || {
                // Track selection so the canvas rebuilds with updated
                // highlights when nodes are selected from the tree panel.
                // render_node reads selection via get_untracked, so without
                // this explicit read the canvas Effect wouldn't subscribe.
                let _ = canvas.selection.get();
                canvas.build_active()
            }
        });
        let inspector_panel = component("inspector", {
            let inspector = self.inspector.clone();
            move || inspector.build()
        });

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
        let focus = theme.focus_ring();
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
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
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
            let ws_switch = self.clone();
            let slug = target.label().to_lowercase();
            let pill = View::new()
                .key(format!("tb-mode-{slug}"))
                .style(
                    Style::new()
                        .height(btn_size)
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                        .center()
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_on {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .child(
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
                .role(Role::Button)
                .label(format!("{lbl} workspace"))
                .on_click(move || ws_switch.switch_mode(target));
            Tooltip::new(tip)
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
            .align(AlignItems::Center)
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
                switch_mode: {
                    let ws_switch = self.clone();
                    Rc::new(move |next| ws_switch.switch_mode(next))
                },
                open_shortcuts: {
                    let kbd = self.keyboard_directory.clone();
                    Rc::new(move || kbd.open())
                },
                open_docs: {
                    let ws_docs = self.clone();
                    Rc::new(move |mode| ws_docs.open_manual_for(Some(mode)))
                },
            },
        ));

        let preview_tip = keybindings::tooltip_with_shortcut(
            "Toggle live preview",
            actions,
            keybindings::CANVAS_PREVIEW,
        );
        let preview_btn = ToolbarItem::custom(
            Tooltip::new(&preview_tip)
                .key("tb-preview")
                .trigger(
                    widgets::button("\u{25B6} Preview")
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .build()
                        .on_click({
                            let ws = self.clone();
                            move || ws.toggle_preview()
                        }),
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
                ToolbarItem::icon(wi.zoom_in, "Zoom in", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_in()
                })
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom in",
                    actions,
                    keybindings::VIEW_ZOOM_IN,
                )),
            );
            items.push(
                ToolbarItem::icon(wi.zoom_out, "Zoom out", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_out()
                })
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom out",
                    actions,
                    keybindings::VIEW_ZOOM_OUT,
                )),
            );
            items.push(
                ToolbarItem::icon(wi.fullscreen, "Zoom to fit", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_fit()
                })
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
                ToolbarItem::icon(wi.fullscreen_exit, "Zoom to selection", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_selection()
                })
                .with_tooltip(zoom_sel_tip)
            } else {
                ToolbarItem::icon_disabled(wi.fullscreen_exit, "Zoom to selection")
                    .with_tooltip(zoom_sel_tip)
            });
        }

        // ── Alignment & distribution (contextual when selection is alignable) ──
        if self.canvas.can_align() {
            let ti = toolbar_icons;

            items.push(ToolbarItem::Separator);

            let align_btn =
                |source: IconSource, lbl: &str, tip: &str, action: AlignAction| -> ToolbarItem {
                    ToolbarItem::icon(source, lbl, {
                        let canvas = self.canvas.clone();
                        move || canvas.align_selected(action)
                    })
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
            "Keyboard navigation overlay",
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
            let canvas = self.canvas.clone();
            let btn = View::new()
                .key("tb-focus-overlay-btn")
                .style(
                    Style::new()
                        .width(btn_size)
                        .height(btn_size)
                        .center()
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if focus_on {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .child(icon_view)
                .role(Role::Button)
                .label("Keyboard navigation overlay")
                .a11y_checked(focus_on)
                .on_click(move || canvas.toggle_focus_overlay());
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
        let focus = theme.focus_ring();
        let caption = theme.text_style(TextTier::Caption);
        let status = self.live_connect.status.get();
        let live_active = self.live_connect.view_active.get();

        match status {
            ConnectionStatus::Connected { .. } => {
                let pill_text = format!("Live \u{00B7} {}", status.pill_label());
                let bg = if live_active {
                    active_bg
                } else {
                    tc.success.with_alpha(0.14)
                };
                let hover_bg = if live_active {
                    active_bg
                } else {
                    tc.success.with_alpha(0.22)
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
                    .typography(caption)
                    .color(if live_active { tc.text } else { tc.success })
                    .weight(lumina::FontWeight::SemiBold)
                    .build();
                let lc = self.live_connect.clone();
                let pill = View::new()
                    .key("tb-live-connect-pill")
                    .style(
                        Style::new()
                            .height(btn_size)
                            .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                            .row()
                            .align(AlignItems::Center)
                            .gap(Space::Xs)
                            .corner_radius(Radius::Px(btn_radius))
                            .background(bg)
                            .cursor(CursorStyle::Pointer),
                    )
                    .hover_style(StyleOverride::new().background(hover_bg))
                    .focused_style(
                        StyleOverride::new()
                            .outline(focus.width, tc.focus_ring)
                            .outline_offset(focus.offset),
                    )
                    .children(vec![dot, text])
                    .role(Role::Button)
                    .label(if live_active {
                        "Live Connect settings"
                    } else {
                        "Open Live Connect view"
                    })
                    .on_click(move || {
                        if live_active {
                            lc.open_dialog();
                        } else {
                            lc.view_active.set(true);
                        }
                    });
                let tip = if live_active {
                    "Connected — click to reconnect or disconnect"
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
            ConnectionStatus::Connecting { .. } => {
                let lc = self.live_connect.clone();
                ToolbarItem::custom(
                    widgets::button("Connecting\u{2026}")
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .build()
                        .key("tb-live-connect-btn")
                        .on_click(move || lc.open_dialog()),
                )
            }
            ConnectionStatus::Disconnected | ConnectionStatus::Error { .. } => {
                let lc = self.live_connect.clone();
                ToolbarItem::custom(
                    Tooltip::new("Inspect a running Lumina app over WebSocket")
                        .key("tb-live-connect-tip")
                        .trigger(
                            widgets::button("Connect")
                                .variant(widgets::ButtonVariant::Secondary)
                                .size(widgets::ControlSize::Small)
                                .build()
                                .key("tb-live-connect-btn")
                                .on_click(move || lc.open_dialog()),
                        )
                        .placement(OverlayAlignment::Bottom)
                        .build(),
                )
            }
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
        use crate::a11y_audit::{AccessibilitySimulation, ColorVisionMode};

        let tc = theme.colors();
        let focus = theme.focus_ring();
        let small = theme.text_style(TextTier::Caption);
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
                    .typography(small)
                    .color(tc.primary)
                    .weight(lumina::FontWeight::SemiBold)
                    .build(),
            );
        }

        let trigger = View::new()
            .key("tb-a11y-sim-btn")
            .style(if sim_active {
                Style::new()
                    .row()
                    .height(btn_size)
                    .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                    .align(AlignItems::Center)
                    .gap(Space::Xs)
                    .corner_radius(Radius::Px(btn_radius))
                    .background(bg)
                    .cursor(CursorStyle::Pointer)
            } else {
                Style::new()
                    .width(btn_size)
                    .height(btn_size)
                    .center()
                    .corner_radius(Radius::Px(btn_radius))
                    .background(bg)
                    .cursor(CursorStyle::Pointer)
            })
            .hover_style(StyleOverride::new().background(if highlighted {
                active_bg
            } else {
                tc.hover_overlay
            }))
            .focused_style(
                StyleOverride::new()
                    .outline(focus.width, tc.focus_ring)
                    .outline_offset(focus.offset),
            )
            .children(trigger_children)
            .role(Role::Button)
            .label(if sim_active {
                format!("Accessibility simulation: {}", sim.active_summary())
            } else {
                "Accessibility & color vision simulation".to_string()
            })
            .a11y_checked(sim_active);

        let sim_sig = self.canvas.a11y_simulation.clone();
        let actions_for_pop = actions.clone();
        let popover = Popover::new(&self.a11y_sim_popover_open)
            .key("tb-a11y-sim-popover")
            .placement(OverlayAlignment::BottomEnd)
            .offset(6.0)
            .trap_focus(true)
            .trigger(trigger)
            .content(move || {
                let theme = ThemeContext::current_theme();
                let tc = theme.colors();
                let density = theme.density().scale;
                let body = theme.text_style(TextTier::Body);
                let caption = theme.text_style(TextTier::Caption);
                let cur = sim_sig.get();
                let _ = actions_for_pop.revision().get();

                let mut header_items = vec![
                    label("Accessibility Simulation")
                        .typography(body)
                        .color(tc.text)
                        .weight(lumina::FontWeight::SemiBold)
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                ];
                if cur.is_canvas_simulation_active() {
                    let s_reset = sim_sig.clone();
                    header_items.push(
                        widgets::button("Reset")
                            .variant(widgets::ButtonVariant::Ghost)
                            .size(widgets::ControlSize::Small)
                            .build()
                            .key("a11y-sim-popover-reset")
                            .on_click(move || s_reset.set(AccessibilitySimulation::default())),
                    );
                }
                let header = lumina_ui::layout::hstack(header_items)
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0));

                let cvd_labels: Vec<&str> = ColorVisionMode::ALL
                    .iter()
                    .map(|m| m.short_label())
                    .collect();
                let cvd_idx = ColorVisionMode::ALL
                    .iter()
                    .position(|m| *m == cur.color_vision)
                    .unwrap_or(0);
                let s_cvd = sim_sig.clone();
                let cvd_picker =
                    widgets::segmented_control_controlled(&cvd_labels, Some(cvd_idx), move |idx| {
                        let mode = ColorVisionMode::ALL
                            .get(idx)
                            .copied()
                            .unwrap_or(ColorVisionMode::Normal);
                        s_cvd.update(|s| s.color_vision = mode);
                    })
                    .key("a11y-sim-popover-cvd")
                    .size(widgets::ControlSize::Small)
                    .full_width(true)
                    .build()
                    .key("a11y-sim-popover-cvd");

                let sc_hint = actions_for_pop
                    .shortcut(keybindings::VIEW_CYCLE_COLOR_VISION)
                    .map(|sc| sc.display());
                let mut cvd_header_items = vec![
                    label("Color Vision")
                        .typography(caption)
                        .color(tc.text_secondary)
                        .weight(lumina::FontWeight::SemiBold)
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                ];
                if let Some(ref sc) = sc_hint {
                    cvd_header_items.push(
                        label(format!("{sc} to cycle"))
                            .typography(caption)
                            .color(tc.text_tertiary)
                            .build(),
                    );
                }
                let cvd_header = lumina_ui::layout::hstack(cvd_header_items)
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0));

                let s_hc = sim_sig.clone();
                let hc_toggle = widgets::checkbox(cur.high_contrast, "High Contrast")
                    .build()
                    .key("a11y-sim-popover-hc")
                    .on_click(move || s_hc.update(|s| s.high_contrast = !s.high_contrast));

                let s_lt = sim_sig.clone();
                let lt_toggle = widgets::checkbox(cur.large_text, "Large Text (200%)")
                    .build()
                    .key("a11y-sim-popover-lt")
                    .on_click(move || s_lt.update(|s| s.large_text = !s.large_text));

                vstack(vec![
                    header,
                    cvd_header,
                    cvd_picker,
                    divider().build(),
                    hc_toggle,
                    lt_toggle,
                ])
                .gap(Space::Sm)
                .build()
                .with_style(move |s| s.width((284.0 * density).round()).padding(Space::Md))
            })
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
        let small = theme.text_style(TextTier::Caption);

        #[cfg(not(target_arch = "wasm32"))]
        if self.live_connect.view_active.get() {
            return self.build_live_connect_status_bar(tc, small);
        }

        let zoom_pct = (self.canvas.zoom.get() * 100.0) as u32;
        let sel_count = self.canvas.selection.get().len();
        let proj = self.project.get();
        let screen_name = proj
            .screens
            .get(self.active_screen.get())
            .map(|s| s.name.as_str())
            .unwrap_or("\u{2014}");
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
        let theme_select = widgets::select(&theme_names, &self.app_theme_idx, &self.app_theme_open)
            .in_status_bar()
            .on_change({
                let project = self.project.clone();
                let idx_sig = self.app_theme_idx.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let ws_tpl = self.clone();
                move |idx: usize, _label: &str| {
                    idx_sig.set(Some(idx));
                    edit::commit(&project, &undo, &toasts, |p| {
                        p.app_theme = AppTheme::from_picker_index(idx, has_custom);
                    });
                    let updated = project.get_untracked();
                    ws_tpl.record_project_template(&updated, ws_tpl.active_screen.get_untracked());
                }
            })
            .build();

        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let zoom_tip =
            keybindings::tooltip_with_shortcut("Zoom to fit", actions, keybindings::VIEW_ZOOM_FIT);
        let zoom_readout = Tooltip::new(&zoom_tip)
            .key("sb-zoom-tip")
            .trigger(
                label(format!("{zoom_pct}%"))
                    .typography(small)
                    .color(tc.text_secondary)
                    .build()
                    .with_style(|s| {
                        s.padding_vh(Space::Px(1.0), Space::Px(4.0))
                            .corner_radius(Radius::Px(3.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(tc.hover_overlay))
                    .role(Role::Button)
                    .label(format!("Zoom {zoom_pct}% — click to fit"))
                    .on_click({
                        let canvas = self.canvas.clone();
                        move || canvas.zoom_to_fit()
                    }),
            )
            .placement(OverlayAlignment::Top)
            .build();

        // File label uses accessible accent ink when dirty so the bullet glyph
        // reads as a state indicator with AA contrast on every theme.
        let file_color = if dirty {
            crate::theme::accent_ink(tc.primary, tc.surface)
        } else {
            tc.text_secondary
        };

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut center_items = vec![label(screen_name).typography(small).build()];

        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.build_runner.state.get() {
                crate::ship::BuildState::Running { stage, .. } => {
                    let ws_open = self.clone();
                    let (build_bg, build_fg) =
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
                    let (build_hover_bg, _) =
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.20);
                    let status_pill = label(format!("Building: {stage}\u{2026}"))
                        .typography(small)
                        .color(build_fg)
                        .weight(lumina::FontWeight::SemiBold)
                        .build()
                        .with_style(move |s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(build_bg)
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(build_hover_bg))
                        .role(Role::Button)
                        .label("Open Distribute build progress")
                        .on_click(move || ws_open.switch_mode(WorkspaceMode::Distribute));

                    let runner_cancel = self.build_runner.clone();
                    let cancel_pill = label("Cancel")
                        .typography(small)
                        .color(tc.error)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .background(tc.error.with_alpha(0.12))
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.error.with_alpha(0.20)))
                        .role(Role::Button)
                        .label("Cancel active build")
                        .on_click(move || runner_cancel.cancel());

                    center_items.push(
                        lumina_ui::layout::hstack([status_pill, cancel_pill])
                            .gap(Space::Px(4.0))
                            .align(AlignItems::Center)
                            .build(),
                    );
                }
                crate::ship::BuildState::Cancelling { .. } => {
                    center_items.push(
                        label("Cancelling build\u{2026}")
                            .typography(small)
                            .color(tc.warning)
                            .build(),
                    );
                }
                _ => {}
            }

            let lc_status = self.live_connect.status.get();
            if matches!(
                lc_status,
                crate::live_connect::ConnectionStatus::Connected { .. }
            ) {
                let lc = self.live_connect.clone();
                let live_pill = label(format!("\u{25CF} Live \u{00B7} {}", lc_status.pill_label()))
                    .typography(small)
                    .color(tc.success)
                    .weight(lumina::FontWeight::SemiBold)
                    .build()
                    .with_style(|s| {
                        s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .background(tc.success.with_alpha(0.14))
                            .corner_radius(Radius::Px(4.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(tc.success.with_alpha(0.22)))
                    .role(Role::Button)
                    .label("Return to Live Connect")
                    .on_click(move || lc.view_active.set(true));
                center_items.push(live_pill);
            }
        }

        let mut right_items: Vec<View> = Vec::new();
        {
            let sim = self.canvas.a11y_simulation.get();
            if sim.is_canvas_simulation_active() {
                let sim_sig = self.canvas.a11y_simulation.clone();
                let summary = sim.active_summary();
                let (sim_bg, sim_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
                let (sim_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.24);
                right_items.push(
                    Tooltip::new("Canvas accessibility simulation active — click to reset")
                        .key("sb-a11y-sim-tip")
                        .trigger(
                            label(format!("A11y Sim: {summary} \u{00D7}"))
                                .typography(small)
                                .color(sim_fg)
                                .weight(lumina::FontWeight::SemiBold)
                                .build()
                                .key("sb-a11y-sim-pill")
                                .with_style(move |s| {
                                    s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                        .background(sim_bg)
                                        .corner_radius(Radius::Px(4.0))
                                        .cursor(CursorStyle::Pointer)
                                })
                                .hover_style(StyleOverride::new().background(sim_hover_bg))
                                .on_click(move || {
                                    sim_sig
                                        .set(crate::a11y_audit::AccessibilitySimulation::default());
                                }),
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
            let (pill_text, pill_color, pill_bg) = if errs > 0 {
                (
                    if warns > 0 {
                        format!("\u{2715} {errs} \u{00B7} \u{26A0} {warns}")
                    } else {
                        format!("\u{2715} {errs} lint")
                    },
                    tc.error,
                    tc.error.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if warns > 0 {
                (
                    format!("\u{26A0} {warns} lint"),
                    tc.warning,
                    tc.warning.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if infos > 0 {
                (
                    format!("Lint \u{00B7} {infos}"),
                    tc.text_secondary,
                    if lint_open {
                        crate::theme::accent_pill(tc.primary, tc.surface, 0.16).0
                    } else {
                        lumina::Color::TRANSPARENT
                    },
                )
            } else {
                (
                    "\u{2713} Lint".to_string(),
                    tc.success,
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
            let lp_toggle = self.lint_panel.clone();
            right_items.push(
                Tooltip::new(&lint_tip)
                    .key("sb-lint-tip")
                    .trigger(
                        label(&pill_text)
                            .typography(small)
                            .color(pill_color)
                            .weight(if errs > 0 || warns > 0 {
                                lumina::FontWeight::SemiBold
                            } else {
                                lumina::FontWeight::Normal
                            })
                            .build()
                            .key("sb-lint-pill")
                            .with_style(|s| {
                                s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                    .background(pill_bg)
                                    .corner_radius(Radius::Px(4.0))
                                    .cursor(CursorStyle::Pointer)
                            })
                            .hover_style(StyleOverride::new().background(if errs > 0 {
                                tc.error.with_alpha(0.24)
                            } else if warns > 0 {
                                tc.warning.with_alpha(0.24)
                            } else {
                                tc.hover_overlay
                            }))
                            .role(Role::Button)
                            .label("Toggle Design Lint panel")
                            .on_click(move || lp_toggle.toggle()),
                    )
                    .placement(OverlayAlignment::Top)
                    .build(),
            );
        }
        // Appearance mode badge + Design canvas Light/Dark preview toggle.
        let appearance_pill = if proj.is_adaptive() {
            let pole = self.theme_view.active_pole.get();
            let is_dark = pole == crate::theme_editor::ThemePole::Dark;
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
                "Preview Light mode on canvas"
            } else {
                "Preview Dark mode on canvas"
            };
            let pole_sig = self.theme_view.active_pole.clone();
            let (app_bg, app_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
            let (app_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.20);
            Tooltip::new(tip_text)
                .key("sb-appearance-tip")
                .trigger(
                    label(pill_text)
                        .typography(small)
                        .color(app_fg)
                        .weight(lumina::FontWeight::Medium)
                        .build()
                        .with_style(move |s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(app_bg)
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(app_hover_bg))
                        .role(Role::Button)
                        .label(tip_text)
                        .on_click(move || pole_sig.set(next_pole)),
                )
                .placement(OverlayAlignment::Top)
                .build()
        } else {
            let pill_text = match proj.active_color_scheme() {
                lumina::ColorScheme::Dark => "Dark only",
                lumina::ColorScheme::Light => "Light only",
            };
            let ws_theme = self.clone();
            Tooltip::new("Open Theme workspace to configure app appearance")
                .key("sb-appearance-tip")
                .trigger(
                    label(pill_text)
                        .typography(small)
                        .color(tc.text_secondary)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(tc.surface_elevated)
                                .border(0.75, tc.border)
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(
                            StyleOverride::new().background(tc.hover_on(tc.surface_elevated)),
                        )
                        .role(Role::Button)
                        .label("Open Theme workspace to configure app appearance")
                        .on_click(move || ws_theme.switch_mode(WorkspaceMode::Theme)),
                )
                .placement(OverlayAlignment::Top)
                .build()
        };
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
                    label(ab_text)
                        .typography(small)
                        .color(tc.text_secondary)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .corner_radius(Radius::Px(3.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.hover_overlay))
                        .role(Role::Button)
                        .label("Artboard dimensions and size class — click to cycle size preset")
                        .on_click({
                            let canvas = self.canvas.clone();
                            move || canvas.cycle_preset()
                        }),
                )
                .placement(OverlayAlignment::Top)
                .build();
            right_items.push(ab_readout);
        }
        right_items.push(appearance_pill);
        right_items.push(theme_select);
        right_items.push(zoom_readout);

        let mut left_items = vec![
            label(&file_text)
                .typography(small)
                .color(file_color)
                .build(),
        ];
        if dirty && self.autosave_saved_at.get().is_some() {
            left_items.push(
                label("Draft saved")
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
            );
        }
        left_items.push(label(&sel_text).typography(small).build());

        status_bar()
            .left(left_items)
            .center(center_items)
            .right(right_items)
            .build()
    }

    /// Status bar rendered while the 3-pane Live Connect inspector is active.
    #[cfg(not(target_arch = "wasm32"))]
    fn build_live_connect_status_bar(
        &self,
        tc: &lumina_ui::theme::ThemeColors,
        small: lumina_ui::theme::TextMetrics,
    ) -> View {
        let status = self.live_connect.status.get();
        let snapshot = self.live_connect.snapshot.get();
        let selected_id = self.live_connect.selected_id.get();
        let override_count = self.live_connect.total_override_count.get();

        let addr = status.short_address().unwrap_or("Disconnected").to_string();

        let left_items = vec![
            label(format!("\u{25CF} Live: {addr}"))
                .typography(small)
                .color(tc.success)
                .weight(lumina::FontWeight::SemiBold)
                .build(),
        ];

        let center_text = match snapshot.as_ref() {
            Some(root) => format!(
                "{} widgets \u{00B7} {:.0}\u{00D7}{:.0}",
                crate::live_connect::count_nodes(root),
                root.bounds[2],
                root.bounds[3]
            ),
            None => "Waiting for snapshot\u{2026}".to_string(),
        };
        let center_items = vec![
            label(center_text)
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        ];

        let mut right_items = Vec::new();
        if override_count > 0 {
            let noun = if override_count == 1 { "edit" } else { "edits" };
            right_items.push(
                label(format!("{override_count} live {noun}"))
                    .typography(small)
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
            right_items.push(
                label(format!("Selected #{id}"))
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }
        let lc_disconnect = self.live_connect.clone();
        right_items.push(
            label("Disconnect")
                .typography(small)
                .color(tc.error)
                .weight(lumina::FontWeight::SemiBold)
                .build()
                .with_style(|s| {
                    s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                        .background(tc.error.with_alpha(0.12))
                        .corner_radius(Radius::Px(4.0))
                        .cursor(CursorStyle::Pointer)
                })
                .hover_style(StyleOverride::new().background(tc.error.with_alpha(0.20)))
                .role(Role::Button)
                .label("Disconnect Live Connect")
                .on_click(move || lc_disconnect.disconnect()),
        );

        status_bar()
            .left(left_items)
            .center(center_items)
            .right(right_items)
            .build()
    }
}
