//! Project file I/O, app theme import/export, crash recovery, version history, and export actions.

#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};

use crate::description::Project;
#[cfg(not(target_arch = "wasm32"))]
use crate::description::{AppTheme, ProjectCustomTheme, ThemeFileFormat};
use crate::project_file::ProjectFile;
#[cfg(not(target_arch = "wasm32"))]
use crate::project_file::{self, FILE_EXTENSION, FILE_FILTER};

#[cfg(not(target_arch = "wasm32"))]
use super::sanitize_filename;
use super::{Workspace, sample_project};

impl Workspace {
    /// Returns the disk path of the currently watched custom app theme file, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn app_theme_source_path(&self) -> Option<std::path::PathBuf> {
        self.app_theme_file.borrow().clone()
    }

    /// Imports a `.theme.toml` or `.theme.json` file as the active canvas theme
    /// for the current project, and starts watching it for live reload.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_app_theme(&self) {
        let cfg =
            FileDialogConfig::new()
                .title("Import App Theme")
                .filter(lumina::FileFilter::new(
                    "Lumina Theme (TOML / JSON)",
                    &["toml", "json"],
                ));
        let ws = self.clone();
        FileDialog::present_open_file(cfg, move |path| {
            if let Some(path) = path {
                ws.load_app_theme_from_path(&path, true);
            }
        });
    }

    /// Reloads an already-imported custom app theme file when modified on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload_app_theme_from_path(&self, path: &std::path::Path) {
        self.load_app_theme_from_path(path, false);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_app_theme_from_path(&self, path: &std::path::Path, record_undo: bool) {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                self.show_error_toast(&format!("Failed to read theme file: {e}"));
                return;
            }
        };
        let hint = path.to_str();
        let parsed = match lumina_ui::CustomTheme::from_str_auto(&content, hint) {
            Ok(t) => t,
            Err(e) => {
                self.show_error_toast(&format!("Invalid theme file: {e}"));
                return;
            }
        };
        let name = parsed
            .name()
            .map(str::to_string)
            .or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.strip_suffix(".theme").unwrap_or(s).to_string())
            })
            .unwrap_or_else(|| "Custom".to_string());
        let format = ThemeFileFormat::detect(&content, hint);
        let custom = ProjectCustomTheme {
            name: name.clone(),
            format,
            source: content,
            dark_source: None,
        };
        *self.app_theme_file.borrow_mut() = Some(path.to_path_buf());
        if record_undo {
            self.do_action(|p| {
                p.custom_theme = Some(custom);
                p.app_theme = AppTheme::Custom;
            });
            self.app_theme.set(Some(AppTheme::Custom.index()));
            self.toasts.success(format!("Loaded app theme \"{name}\""));
        } else {
            self.project.update(|p| {
                p.custom_theme = Some(custom);
                p.app_theme = AppTheme::Custom;
            });
            self.app_theme.set(Some(AppTheme::Custom.index()));
            self.show_info_toast(&format!("Reloaded app theme \"{name}\""));
        }
    }

    /// Exports the project's currently active canvas theme to a `.theme.toml`
    /// or `.theme.json` file on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn export_app_theme(&self) {
        let proj = self.project.get_untracked();
        let slug = match &proj.app_theme {
            AppTheme::Custom => proj
                .custom_theme
                .as_ref()
                .map_or("custom", |ct| ct.name.as_str()),
            other => other.name(),
        }
        .to_ascii_lowercase()
        .replace(' ', "-");
        let cfg = FileDialogConfig::new()
            .title("Export App Theme")
            .default_name(format!("{slug}.theme.toml"))
            .filter(lumina::FileFilter::new("TOML Theme", &["toml"]))
            .filter(lumina::FileFilter::new("JSON Theme", &["json"]));
        let ws = self.clone();
        FileDialog::present_save_file(cfg, move |path| {
            let Some(path) = path else {
                return;
            };
            let is_json = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
            let theme = crate::canvas::resolve_project_theme(&proj);
            let mut theme_cfg = lumina_ui::ThemeConfig::from_theme(theme.as_ref());
            if theme_cfg.name.is_none() {
                theme_cfg.name = Some(proj.app_theme.name().to_string());
            }
            let serialized = if is_json {
                theme_cfg.to_json()
            } else {
                theme_cfg.to_toml()
            };
            match serialized {
                Ok(text) => match std::fs::write(&path, text) {
                    Ok(()) => {
                        ws.toasts
                            .success(format!("Exported theme to {}", path.display()));
                    }
                    Err(e) => ws.show_error_toast(&format!("Failed to write theme: {e}")),
                },
                Err(e) => ws.show_error_toast(&format!("Failed to serialize theme: {e}")),
            }
        });
    }

    /// Replaces the current project entirely. Clears undo history, selection,
    /// and resets the active screen — used by both new-project and open-project
    /// flows so they leave the workspace in a consistent baseline state.
    ///
    /// Resets canvas zoom/pan via [`CanvasState::zoom_to_fit`] so the new
    /// design lands centered at 100% instead of inheriting whatever frame
    /// the previous project happened to be viewed at.
    pub(super) fn replace_project(&self, new_project: Project, new_file: ProjectFile) {
        self.project.set(new_project);
        self.theme_view
            .active_pole
            .set(crate::theme_editor::ThemePole::Light);
        self.sync_app_theme_picker();
        self.active_screen.set(0);
        self.active_component.set(None);
        self.left_top_tab.set(super::LeftTopTab::Screens);
        self.canvas.selection.update(|s| s.clear());
        self.canvas.zoom_to_fit();
        self.undo.borrow_mut().clear();
        self.export_dialog.reset_for_project();
        self.flow_view.reset_for_project();
        self.close_preview();
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.app_theme_file.borrow_mut() = None;
        }
        self.autosave.borrow_mut().clear_current_draft();
        self.autosave_saved_at.set(None);
        *self.file.borrow_mut() = new_file;
        let resolved_export = self.resolve_export_directory_string();
        self.distribute_view
            .reset_for_project(resolved_export.as_deref());
        // Dismiss Welcome / Recovery / Version History once a new, opened, or
        // restored project is in place (covers both sync and async paths).
        self.welcome.visible.set(false);
        let _ = self.recovery_dialog.take_open_welcome_on_close();
        self.recovery_dialog.visible.set(false);
        #[cfg(not(target_arch = "wasm32"))]
        self.version_history.visible.set(false);
        self.file_revision.update(|r| *r += 1);
    }

    /// Creates a new untitled project, replacing the current one.
    /// Prompts to discard unsaved changes if the current project is dirty.
    /// Returns `true` if a new project was created synchronously, `false` if
    /// cancelled or awaiting non-blocking confirmation.
    pub fn new_project(&self) -> bool {
        if !self.is_dirty() {
            self.new_project_confirmed();
            return true;
        }
        let ws = self.clone();
        self.confirm_discard_unsaved_then("New Project", move || {
            ws.new_project_confirmed();
        });
        false
    }

    fn new_project_confirmed(&self) {
        // If the user customized the current project (saved or dirty), capture
        // its theme and canvas size before resetting to a blank project.
        #[cfg(not(target_arch = "wasm32"))]
        let has_saved_file = self.file.borrow().path.is_some();
        #[cfg(target_arch = "wasm32")]
        let has_saved_file = false;
        if has_saved_file || self.is_dirty() {
            let current = self.project.get_untracked();
            self.record_project_template(&current, self.active_screen.get_untracked());
        }
        let mut project = Project::new("Untitled");
        {
            let settings = self.settings.borrow();
            if settings.project.remember_project_template
                && let Some(ref tpl) = settings.project.last_project_template
            {
                tpl.apply_to(&mut project);
            }
        }
        let file = ProjectFile::untitled(&project);
        self.replace_project(project, file);
    }

    /// Opens a project from disk via a non-blocking native file picker.
    /// Prompts to discard unsaved changes first if the current project is dirty.
    /// Returns `false` because completion is delivered asynchronously.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_project(&self) -> bool {
        let ws = self.clone();
        self.confirm_discard_unsaved_then("Open Project", move || {
            let mut config = FileDialogConfig::new()
                .title("Open Lumina Project")
                .filter(FILE_FILTER);
            if let Some(dir) = ws.last_used_directory() {
                config = config.directory(dir);
            }
            let ws_open = ws.clone();
            FileDialog::present_open_file(config, move |path| {
                if let Some(path) = path {
                    ws_open.open_path_confirmed(&path);
                }
            });
        });
        false
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open_project(&self) -> bool {
        // No filesystem access on web — open is a no-op until we add a
        // file-input fallback in the welcome screen.
        false
    }

    /// Opens a `.lumina` project by selecting a folder (for example, an exported
    /// Cargo crate directory containing `<name>.lumina`). If the folder holds
    /// exactly one `.lumina` file it opens directly; if it holds several, opens
    /// a file picker in that folder; if it holds none, reports an error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_folder(&self) -> bool {
        let ws = self.clone();
        self.confirm_discard_unsaved_then("Open Project Folder", move || {
            let mut config = FileDialogConfig::new().title("Open Project Folder");
            if let Some(dir) = ws.last_used_directory() {
                config = config.directory(dir);
            }
            let ws_open = ws.clone();
            FileDialog::present_open_directory(config, move |dir| {
                if let Some(dir) = dir {
                    ws_open.open_folder_confirmed(&dir);
                }
            });
        });
        false
    }

    /// Opens either a `.lumina` file or a directory containing one (used by CLI
    /// startup arguments). Confirms discarding unsaved changes first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path_or_folder(&self, path: &std::path::Path) -> bool {
        if path.is_dir() {
            if !self.is_dirty() {
                return self.open_folder_confirmed(path);
            }
            let ws = self.clone();
            let dir = path.to_path_buf();
            self.confirm_discard_unsaved_then("Open Project Folder", move || {
                ws.open_folder_confirmed(&dir);
            });
            false
        } else {
            self.open_path(path)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_folder_confirmed(&self, dir: &std::path::Path) -> bool {
        match project_file::find_projects_in_dir(dir) {
            Ok(mut files) if files.len() == 1 => self.open_path_confirmed(&files.remove(0)),
            Ok(files) if files.len() > 1 => {
                let config = FileDialogConfig::new()
                    .title("Choose Lumina Project")
                    .directory(dir.to_path_buf())
                    .filter(FILE_FILTER);
                let ws = self.clone();
                FileDialog::present_open_file(config, move |chosen| {
                    if let Some(chosen) = chosen {
                        ws.open_path_confirmed(&chosen);
                    }
                });
                false
            }
            Ok(_) => {
                FileDialog::present_error(
                    "No Lumina Project Found",
                    &format!(
                        "\"{}\" does not contain a .lumina project file.\n\n\
                         Lumina Builder opens .lumina design files (exported crates cannot be \
                         reverse-engineered from Rust source alone).",
                        dir.display()
                    ),
                );
                false
            }
            Err(e) => {
                FileDialog::present_error("Failed to Open Folder", &e.to_string());
                false
            }
        }
    }

    /// Opens a project at the given path. Used by both the welcome screen's
    /// recent-projects list and File > Open Recent. Confirms discarding
    /// unsaved changes first.
    ///
    /// On read failure, surfaces an error dialog. If the file is missing,
    /// also forgets the entry from recent-projects so the welcome list
    /// self-heals after broken entries are clicked.
    /// Returns `true` if the project loaded synchronously, `false` on error or
    /// when awaiting non-blocking confirmation.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path(&self, path: &std::path::Path) -> bool {
        if !self.is_dirty() {
            return self.open_path_confirmed(path);
        }
        let ws = self.clone();
        let path_owned = path.to_path_buf();
        self.confirm_discard_unsaved_then("Open Project", move || {
            ws.open_path_confirmed(&path_owned);
        });
        false
    }

    /// Opens `path` after any unsaved-changes confirmation has already passed.
    /// If an unrecovered crash draft targets `path`, offers to recover it
    /// instead of loading the older on-disk file.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_path_confirmed(&self, path: &std::path::Path) -> bool {
        let matching_draft = self
            .autosave
            .borrow()
            .store()
            .find_recoverable_for_path(path);
        if let Some(draft) = matching_draft {
            let when = crate::welcome::format_relative_time(draft.saved_at);
            let when_clause = if when.is_empty() {
                String::new()
            } else {
                format!(" ({when})")
            };
            let ws = self.clone();
            let path_owned = path.to_path_buf();
            let message = format!(
                "An autosaved crash-recovery draft was found for \"{}\"{when_clause}.\n\nRecover the unsaved draft instead of opening the last saved file?",
                draft.project_name
            );
            FileDialog::present_yes_no("Recover Unsaved Changes?", &message, move |recover| {
                if recover {
                    ws.recover_entry_confirmed(draft);
                } else {
                    ws.load_project_from_disk(&path_owned);
                }
            });
            return false;
        }

        self.load_project_from_disk(path)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_project_from_disk(&self, path: &std::path::Path) -> bool {
        match project_file::read_project(path) {
            Ok(project) => {
                let file = ProjectFile::loaded(path.to_path_buf(), &project);
                self.replace_project(project, file);
                self.touch_recent(path);
                true
            }
            Err(e) => {
                // If the file is missing on disk, drop it from the recent
                // list so the welcome screen self-heals on the next open.
                if let project_file::ProjectFileError::Io(io) = &e
                    && io.kind() == std::io::ErrorKind::NotFound
                {
                    self.forget_recent(path);
                }
                FileDialog::present_error("Failed to Open Project", &e.to_string());
                false
            }
        }
    }

    /// Loads the bundled sample design — used by the welcome screen's
    /// "Try Taskflow Sample" action. Returns `true` if loaded synchronously,
    /// `false` if awaiting non-blocking confirmation.
    pub fn open_sample(&self) -> bool {
        if !self.is_dirty() {
            let project = sample_project();
            let file = ProjectFile::untitled(&project);
            self.replace_project(project, file);
            return true;
        }
        let ws = self.clone();
        self.confirm_discard_unsaved_then("Open Sample", move || {
            let project = sample_project();
            let file = ProjectFile::untitled(&project);
            ws.replace_project(project, file);
        });
        false
    }

    /// Creates a new untitled project seeded from a built-in starter template
    /// (`crate::templates::TEMPLATES`). Returns `true` if loaded synchronously,
    /// `false` if awaiting unsaved-changes confirmation or unknown ID.
    pub fn open_template(&self, template_id: &str) -> bool {
        let Some(project) = crate::templates::build_template(template_id) else {
            return false;
        };
        if !self.is_dirty() {
            let file = ProjectFile::untitled(&project);
            self.replace_project(project, file);
            return true;
        }
        let ws = self.clone();
        let tid = template_id.to_string();
        self.confirm_discard_unsaved_then("New from Template", move || {
            if let Some(proj) = crate::templates::build_template(&tid) {
                let file = ProjectFile::untitled(&proj);
                ws.replace_project(proj, file);
            }
        });
        false
    }

    /// Saves to the current path, or falls through to [`save_as`] if the
    /// project has never been saved before. Returns `true` on synchronous save.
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

    /// Prompts for a destination via a non-blocking native save dialog and
    /// writes the project there. Returns `false` because completion is
    /// delivered asynchronously.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_as(&self) -> bool {
        let project = self.project.get_untracked();
        let default_name = format!(
            "{}.{FILE_EXTENSION}",
            sanitize_filename(&project.metadata.name)
        );

        let mut config = FileDialogConfig::new()
            .title("Save Lumina Project")
            .default_name(default_name)
            .filter(FILE_FILTER);
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let ws = self.clone();
        FileDialog::present_save_file(config, move |path| {
            let Some(mut path) = path else {
                return;
            };
            // Ensure the path ends with our extension — some platforms (and some
            // users) don't append it automatically when typing a filename.
            if path.extension().and_then(|e| e.to_str()) != Some(FILE_EXTENSION) {
                path.set_extension(FILE_EXTENSION);
            }
            ws.write_to(&path);
        });
        false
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
    pub(super) fn write_to(&self, path: &std::path::Path) -> bool {
        let project = self.project.get_untracked();
        match project_file::write_project(path, &project) {
            Ok(()) => {
                // If this is a "Save As" to a new path, copy the existing
                // history directory along so the timeline survives the move.
                let prev_path = self.file.borrow().path.clone();
                if let Some(prev) = prev_path.as_ref()
                    && prev != path
                {
                    let _ = crate::version_history::copy_history_dir(prev, path);
                }

                let mut file = self.file.borrow_mut();
                file.path = Some(path.to_path_buf());
                file.mark_clean(&project);
                drop(file);
                self.autosave.borrow_mut().clear_current_draft();
                self.autosave_saved_at.set(None);
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
                self.touch_recent(path);
                self.record_project_template(&project, self.active_screen.get_untracked());

                // Snapshot the just-saved state into version history when enabled.
                let (history_enabled, max_snapshots) = {
                    let s = self.settings.borrow();
                    (
                        s.project.version_history_enabled,
                        s.project.effective_max_history_snapshots(),
                    )
                };
                if history_enabled
                    && let Err(e) = crate::version_history::write_snapshot_with_limit(
                        path,
                        &project,
                        max_snapshots,
                    )
                {
                    eprintln!("Failed to write history snapshot: {e}");
                }

                true
            }
            Err(e) => {
                FileDialog::present_error("Failed to Save Project", &e.to_string());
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
        self.settings_revision.update(|r| *r += 1);
    }

    /// Removes `path` from the recent-projects list and persists settings.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn forget_recent(&self, path: &std::path::Path) {
        let path_str = path.to_string_lossy().into_owned();
        self.settings.borrow_mut().project.forget_recent(&path_str);
        self.persist_settings();
        self.settings_revision.update(|r| *r += 1);
    }

    /// Updates the `show_welcome_on_startup` preference and persists settings.
    pub(super) fn set_show_welcome_on_startup(&self, show: bool) {
        self.settings.borrow_mut().project.show_welcome_on_startup = show;
        self.persist_settings();
        self.settings_revision.update(|r| *r += 1);
    }

    /// Remembers `project`'s built-in theme and active screen dimensions as the
    /// starter template for future new projects (§1.7) and persists settings.
    pub(super) fn record_project_template(&self, project: &Project, active_screen: usize) {
        let changed = self
            .settings
            .borrow_mut()
            .project
            .record_project_template(project, active_screen);
        if changed {
            self.persist_settings();
            self.settings_revision.update(|r| *r = r.wrapping_add(1));
        }
    }

    /// Writes the current settings to disk (desktop) or `localStorage` (web).
    /// Failure is logged but non-fatal.
    fn persist_settings(&self) {
        #[cfg(not(test))]
        if let Err(e) = self.settings.borrow().save() {
            eprintln!("Failed to persist settings: {e}");
        }
    }

    /// Returns the directory to seed file dialogs with: the parent of the
    /// current file path if the project has been saved, otherwise the user's
    /// configured `default_save_dir` (or its existing parent) if valid.
    #[cfg(not(target_arch = "wasm32"))]
    fn last_used_directory(&self) -> Option<std::path::PathBuf> {
        if let Some(parent) = self
            .file
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        {
            return Some(parent);
        }
        let configured = self.settings.borrow().project.default_save_dir.clone();
        let trimmed = configured.trim();
        if trimmed.is_empty() {
            return None;
        }
        let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
            dirs::home_dir()
                .map(|h| h.join(rest))
                .unwrap_or_else(|| std::path::PathBuf::from(trimmed))
        } else if trimmed == "~" {
            dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from(trimmed))
        } else {
            std::path::PathBuf::from(trimmed)
        };
        if expanded.is_dir() {
            Some(expanded)
        } else {
            expanded
                .parent()
                .filter(|p| p.is_dir())
                .map(std::path::Path::to_path_buf)
        }
    }

    /// If the project has unsaved changes, asks the user (non-blockingly on
    /// desktop, `window.confirm` on web) whether to discard them before running
    /// `on_confirmed`. Runs `on_confirmed` immediately when clean.
    pub(super) fn confirm_discard_unsaved_then(
        &self,
        action: &str,
        on_confirmed: impl FnOnce() + 'static,
    ) {
        if !self.is_dirty() {
            on_confirmed();
            return;
        }
        let message = "You have unsaved changes that will be lost.\n\nDiscard them?";
        #[cfg(not(target_arch = "wasm32"))]
        {
            FileDialog::present_yes_no(action, message, move |ok| {
                if ok {
                    on_confirmed();
                }
            });
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = action;
            let ok = web_sys::window()
                .and_then(|w| w.confirm_with_message(message).ok())
                .unwrap_or(false);
            if ok {
                on_confirmed();
            }
        }
    }

    /// Resolve the current project's remembered export directory (or default
    /// sibling folder) as a display path string.
    pub(super) fn resolve_export_directory_string(&self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let project = self.project.get_untracked();
            if let Some(stored) = project.export.directory.as_deref() {
                let stored_path = std::path::Path::new(stored);
                let resolved = if stored_path.is_relative() {
                    self.file
                        .borrow()
                        .path
                        .as_ref()
                        .and_then(|p| p.parent())
                        .map(|parent| {
                            if stored_path == std::path::Path::new(".") {
                                parent.to_path_buf()
                            } else {
                                parent.join(stored_path)
                            }
                        })
                        .unwrap_or_else(|| stored_path.to_path_buf())
                } else {
                    stored_path.to_path_buf()
                };
                Some(resolved.to_string_lossy().into_owned())
            } else {
                let slug = crate::export::crate_slug(&project.metadata.name);
                let configured_export = self
                    .settings
                    .borrow()
                    .project
                    .default_export_dir
                    .trim()
                    .to_string();
                let base_dir = if !configured_export.is_empty() {
                    let expanded = if let Some(rest) = configured_export.strip_prefix("~/") {
                        dirs::home_dir()
                            .map(|h| h.join(rest))
                            .unwrap_or_else(|| std::path::PathBuf::from(&configured_export))
                    } else if configured_export == "~" {
                        dirs::home_dir()
                            .unwrap_or_else(|| std::path::PathBuf::from(&configured_export))
                    } else {
                        std::path::PathBuf::from(&configured_export)
                    };
                    Some(expanded)
                } else {
                    self.last_used_directory()
                };
                base_dir.map(|base| base.join(&slug).to_string_lossy().into_owned())
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Re-scans the recovery store and updates reactive recovery state.
    pub(super) fn refresh_recoverable(&self) -> Vec<crate::autosave::RecoveryEntry> {
        let entries = self.autosave.borrow().store().list_recoverable();
        self.recoverable_count.set(entries.len());
        self.recovery_dialog.set_entries(entries.clone());
        entries
    }

    /// Opens the crash recovery dialog populated with any available drafts.
    pub fn show_recovery_dialog(&self) {
        let entries = self.refresh_recoverable();
        if entries.is_empty() {
            self.show_info_toast("No unsaved recovery drafts found.");
            return;
        }
        self.recovery_dialog.open_with(entries, false);
    }

    /// Recovers a crashed session draft into the workspace, prompting first if
    /// the current workspace has unsaved edits.
    pub fn recover_entry(&self, entry: crate::autosave::RecoveryEntry) -> bool {
        if !self.is_dirty() {
            return self.recover_entry_confirmed(entry);
        }
        let ws = self.clone();
        self.confirm_discard_unsaved_then("Recover Unsaved Work", move || {
            ws.recover_entry_confirmed(entry);
        });
        false
    }

    /// Loads `entry` into the workspace after any discard confirmation has
    /// passed, immediately re-protects it under the current session, and only
    /// then removes the old crashed draft.
    pub(crate) fn recover_entry_confirmed(&self, entry: crate::autosave::RecoveryEntry) -> bool {
        let loaded = self.autosave.borrow().store().load_entry(&entry);
        let envelope = match loaded {
            Ok(env) => env,
            Err(e) => {
                #[cfg(not(target_arch = "wasm32"))]
                FileDialog::present_error("Failed to Recover Draft", &e.to_string());
                #[cfg(target_arch = "wasm32")]
                self.show_error_toast(&format!("Failed to recover draft: {e}"));
                return false;
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        let file = {
            let on_disk_baseline = envelope
                .original_path
                .as_deref()
                .and_then(|p| project_file::read_project(p).ok());
            ProjectFile::recovered(
                envelope.original_path.clone(),
                on_disk_baseline,
                &envelope.project,
            )
        };
        #[cfg(target_arch = "wasm32")]
        let file = ProjectFile::recovered(None, &envelope.project);

        self.replace_project(envelope.project.clone(), file);

        // Immediately write the recovered project under the active session so
        // a second crash/reload cannot lose the recovered work. Only unlink
        // the old crashed draft once the active session copy succeeds.
        let reprotect = self
            .autosave
            .borrow_mut()
            .write_immediate(&envelope.project, envelope.original_path.as_deref());
        match reprotect {
            Ok(saved_at) => {
                self.autosave_saved_at.set(Some(saved_at));
                self.autosave.borrow().store().discard_entry(&entry);
                let _ = self.refresh_recoverable();
            }
            Err(e) => {
                self.show_error_toast(&format!("Could not re-protect recovered draft: {e}"));
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(orig) = envelope.original_path.as_deref()
            && orig.exists()
        {
            self.touch_recent(orig);
        }

        self.show_info_toast(&format!(
            "Recovered unsaved work for \"{}\"",
            entry.project_name
        ));
        true
    }

    /// Permanently discards a single crashed draft (after in-app confirmation
    /// in [`crate::recovery_dialog`]) and refreshes the modal.
    pub(super) fn discard_recovery_entry(&self, entry: crate::autosave::RecoveryEntry) {
        self.autosave.borrow().store().discard_entry(&entry);
        let remaining = self.refresh_recoverable();
        if remaining.is_empty() {
            self.recovery_dialog.visible.set(false);
            if self.recovery_dialog.take_open_welcome_on_close() {
                self.welcome.visible.set(true);
            }
        }
    }

    /// Permanently discards all crashed drafts (after in-app confirmation in
    /// [`crate::recovery_dialog`]).
    pub(super) fn discard_all_recovery(&self) {
        let entries = self.recovery_dialog.entries.get_untracked();
        if entries.is_empty() {
            return;
        }
        self.autosave.borrow().store().discard_all(&entries);
        let _ = self.refresh_recoverable();
        self.recovery_dialog.visible.set(false);
        if self.recovery_dialog.take_open_welcome_on_close() {
            self.welcome.visible.set(true);
        }
    }

    /// Restores a project state previously loaded from a version-history
    /// snapshot. Confirms discard of unsaved changes first.
    ///
    /// Keeps the current file path AND its on-disk clean baseline so the
    /// restored older snapshot registers as dirty until the user explicitly
    /// saves it over the newer file on disk. Returns `true` if restored
    /// synchronously, `false` if awaiting non-blocking confirmation.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_snapshot(&self, project: Project) -> bool {
        if !self.is_dirty() {
            let file = self.file.borrow().clone();
            self.replace_project(project, file);
            return true;
        }
        let ws = self.clone();
        self.confirm_discard_unsaved_then("Restore Snapshot", move || {
            let file = ws.file.borrow().clone();
            ws.replace_project(project, file);
        });
        false
    }

    /// Opens the version history dialog, or informs the user via an in-app
    /// toast if the project hasn't been saved yet (no path -> no history dir).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_version_history(&self) {
        if self.file.borrow().path.is_none() {
            self.show_info_toast("Save the project first to start a version history.");
            return;
        }
        self.version_history.open();
    }

    /// Opens the Export Crate dialog, seeding the output folder from the
    /// project's remembered `export.directory` if set, otherwise from the
    /// project's directory (or configured default save directory) plus the
    /// crate slug.
    pub fn open_export(&self) {
        let default_dir = self.resolve_export_directory_string();
        let save_in_crate = self.settings.borrow().project.save_project_in_crate_default;
        self.export_dialog
            .open_with_save_default(default_dir.as_deref(), save_in_crate);
    }

    /// Opens the Export Vector PDF Deck modal seeded with the canvas's active
    /// Light/Dark preview pole.
    pub fn open_pdf_export(&self) {
        let preview_dark =
            self.canvas.preview_pole.get_untracked() == crate::theme_editor::ThemePole::Dark;
        self.pdf_export_dialog.open(preview_dark);
    }

    /// Persists the last exported crate directory on the project (`"."` when
    /// co-located with the `.lumina` file, relative when underneath its parent,
    /// absolute otherwise).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn remember_export_directory(&self, exported_dir: &str) {
        let exported_path = std::path::Path::new(exported_dir);
        let stored = self
            .file
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .and_then(|parent| exported_path.strip_prefix(parent).ok())
            .map(|rel| {
                if rel.as_os_str().is_empty() {
                    ".".to_string()
                } else {
                    rel.to_string_lossy().into_owned()
                }
            })
            .unwrap_or_else(|| exported_dir.to_string());

        let unchanged =
            self.project.get_untracked().export.directory.as_deref() == Some(stored.as_str());
        if !unchanged {
            self.project.update(|p| {
                p.export.directory = Some(stored);
            });
            self.file_revision.update(|r| *r += 1);
            self.bump_assets();
        }
    }

    /// Finalizes a crate export into `exported_dir`. When `save_project_in_dir`
    /// is true and the project has never been saved, writes `<crate-slug>.lumina`
    /// into `exported_dir` with `export.directory = "."` so the exported repo is
    /// self-contained and immediately reopenable in Builder.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn complete_export(
        &self,
        exported_dir: &str,
        save_project_in_dir: bool,
    ) -> Option<std::path::PathBuf> {
        if save_project_in_dir && self.file.borrow().path.is_none() {
            let slug = crate::export::crate_slug(&self.project.get_untracked().metadata.name);
            let lumina_path =
                std::path::Path::new(exported_dir).join(format!("{slug}.{FILE_EXTENSION}"));
            self.project.update(|p| {
                p.export.directory = Some(".".to_string());
            });
            if self.write_to(&lumina_path) {
                return Some(lumina_path);
            }
        }
        self.remember_export_directory(exported_dir);
        None
    }
}
