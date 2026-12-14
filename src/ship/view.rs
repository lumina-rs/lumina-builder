//! Dedicated Build & Distribute workspace view (`WorkspaceMode::Distribute`).
//!
//! Full-width two-column layout alongside `Screens` and `Materials`:
//! - **Left column:** crate export directory, host-checked target selector,
//!   format toggles, editable app identity, and non-secret signing metadata.
//! - **Right column:** Ship / Cancel action bar, `dry_run` pipeline preview,
//!   live stage progress, bounded streaming build log, and artifact results
//!   with Copy Path + Reveal in File Manager (`lumina::reveal_in_file_manager`).

use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use lumina::{AlignItems, FontWeight, Signal, Style, View};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{
    CursorStyle, EventResult, FileDialog, FileDialogConfig, FileFilter, ImageFit as LuminaImageFit,
    JustifyContent, Overflow, PointerEvent, Role, StyleOverride,
};
use lumina_ui::Radius;
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::icons as ui_icons;
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::layout::{divider, hstack};
use lumina_ui::layout::{label, vstack};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::theme::ThemeColors;
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, ToastHost};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::widgets::{
    ControlSize, IconSource, MenuEntry, ScrollState, TextFieldState, ToastVariant, icon,
    image_bytes, menu, menu_item, scroll_view, split_view, toast,
};

use crate::description::Project;
use crate::undo::UndoStack;

#[cfg(not(target_arch = "wasm32"))]
use cargo_ship::config::Platform;
#[cfg(not(target_arch = "wasm32"))]
use cargo_ship::pipeline::{PreflightReport, ShipPipeline, Stage, preflight_all};

#[cfg(not(target_arch = "wasm32"))]
use crate::assets::{
    AssetStore, ImageAssetStatus, import_image_into_project, parse_png_dimensions,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::edit;
#[cfg(not(target_arch = "wasm32"))]
use crate::export::{
    append_missing_handler_stubs, crate_slug, ensure_custom_theme_serde_feature,
    generate_with_assets, needs_overwrite_confirmation, repair_broken_sibling_paths, write_to_dir,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::ship::config::{
    AppIconStatus, LINUX_CATEGORIES, available_formats_for, build_ship_config, default_identifier,
    expand_tilde_path, icon_output_summary, inspect_app_icon, read_exported_crate_meta,
    resolve_icon_path, selected_formats, validate_identifier,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::ship::runner::{BuildRunner, BuildState, LogKind, format_bytes, format_elapsed};

// =============================================================================
// Actions Bridge
// =============================================================================

/// Callbacks connecting [`DistributeViewState`] back to [`crate::workspace::Workspace`].
#[derive(Clone)]
pub struct DistributeActions {
    /// Persist the chosen/exported crate directory on the project.
    #[cfg(not(target_arch = "wasm32"))]
    pub remember_export_dir: Rc<dyn Fn(&str)>,
    /// Resolve the default export directory for the current project.
    #[cfg(not(target_arch = "wasm32"))]
    pub resolve_export_dir: Rc<dyn Fn() -> Option<String>>,
    /// Resolve the active `.lumina` project's parent directory for asset bundling.
    #[cfg(not(target_arch = "wasm32"))]
    pub project_dir: Rc<dyn Fn() -> Option<PathBuf>>,
    /// Open the Export Crate modal (used on `wasm32` as the code-preview path).
    #[cfg(target_arch = "wasm32")]
    pub open_export: Rc<dyn Fn()>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
enum DistributeCtxTarget {
    AppIcon {
        stored: String,
        resolved: Option<PathBuf>,
    },
    Artifact(PathBuf),
    FailedError(String),
    LogLine(String),
}

// =============================================================================
// State
// =============================================================================

/// Reactive UI state for the Build & Distribute workspace view.
#[derive(Clone)]
pub struct DistributeViewState {
    #[cfg(not(target_arch = "wasm32"))]
    project: Signal<Project>,
    #[cfg(not(target_arch = "wasm32"))]
    undo: Rc<std::cell::RefCell<UndoStack>>,
    #[cfg(not(target_arch = "wasm32"))]
    toasts: ToastHost,
    #[cfg(not(target_arch = "wasm32"))]
    runner: BuildRunner,
    #[cfg(not(target_arch = "wasm32"))]
    assets: Rc<RefCell<AssetStore>>,
    #[cfg(not(target_arch = "wasm32"))]
    assets_revision: Signal<u64>,
    #[cfg(not(target_arch = "wasm32"))]
    icon_drop_hover: Signal<Option<String>>,
    #[cfg(not(target_arch = "wasm32"))]
    selected_platform: Signal<Platform>,
    #[cfg(not(target_arch = "wasm32"))]
    preflight: Signal<Vec<PreflightReport>>,
    #[cfg(not(target_arch = "wasm32"))]
    preflight_loaded: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    split_ratio: Signal<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    left_scroll: Signal<ScrollState>,
    #[cfg(not(target_arch = "wasm32"))]
    right_scroll: Signal<ScrollState>,
    #[cfg(not(target_arch = "wasm32"))]
    log_scroll: Signal<ScrollState>,
    #[cfg(not(target_arch = "wasm32"))]
    log_expanded: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    export_dir: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    app_name: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    app_version: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    bundle_id: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    app_description: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    app_authors: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    macos_signing_identity: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    macos_apple_id: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    macos_team_id: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    windows_thumbprint: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    windows_timestamp_url: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    universal_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    linux_desktop_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    linux_cat_idx: Signal<Option<usize>>,
    #[cfg(not(target_arch = "wasm32"))]
    linux_cat_open: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    web_optimize_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    web_sw_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    ctx_visible: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    ctx_position: Signal<(f32, f32)>,
    #[cfg(not(target_arch = "wasm32"))]
    ctx_target: Signal<Option<DistributeCtxTarget>>,
    #[cfg(target_arch = "wasm32")]
    _wasm: (),
}

impl DistributeViewState {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(
        project: Signal<Project>,
        undo: Rc<std::cell::RefCell<UndoStack>>,
        toasts: ToastHost,
        runner: BuildRunner,
        assets: Rc<RefCell<AssetStore>>,
        assets_revision: Signal<u64>,
    ) -> Self {
        let state = Self {
            project,
            undo,
            toasts,
            runner,
            assets,
            assets_revision,
            icon_drop_hover: Signal::new(None),
            selected_platform: Signal::new(Platform::host()),
            preflight: Signal::new(Vec::new()),
            preflight_loaded: Signal::new(false),
            split_ratio: Signal::new(0.44),
            left_scroll: Signal::new(ScrollState::new()),
            right_scroll: Signal::new(ScrollState::new()),
            log_scroll: Signal::new(ScrollState::new()),
            log_expanded: Signal::new(true),
            export_dir: TextFieldState::new(""),
            app_name: TextFieldState::new(""),
            app_version: TextFieldState::new(""),
            bundle_id: TextFieldState::new(""),
            app_description: TextFieldState::new(""),
            app_authors: TextFieldState::new(""),
            macos_signing_identity: TextFieldState::new(""),
            macos_apple_id: TextFieldState::new(""),
            macos_team_id: TextFieldState::new(""),
            windows_thumbprint: TextFieldState::new(""),
            windows_timestamp_url: TextFieldState::new(""),
            universal_toggle: Signal::new(false),
            linux_desktop_toggle: Signal::new(true),
            linux_cat_idx: Signal::new(Some(0)),
            linux_cat_open: Signal::new(false),
            web_optimize_toggle: Signal::new(true),
            web_sw_toggle: Signal::new(false),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
        };
        state.sync_fields_from_project(None);
        state
    }

    #[cfg(target_arch = "wasm32")]
    pub fn new(
        _project: Signal<Project>,
        _undo: Rc<std::cell::RefCell<UndoStack>>,
        _toasts: ToastHost,
    ) -> Self {
        Self { _wasm: () }
    }

    /// Synchronize editable form fields from the current project and run host
    /// capability preflight if it has not been queried yet.
    pub fn on_enter(
        &self,
        #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] resolved_dir: Option<&str>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.sync_fields_from_project(resolved_dir);
            if !self.preflight_loaded.get_untracked() {
                self.refresh_preflight();
            }
        }
    }

    /// Updates the visual drop-hover highlight for the App Icon card when the
    /// user drags an image file over the Distribute workspace.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_file_drop_hover(&self, filename: Option<String>) {
        self.icon_drop_hover.set(filename);
    }

    /// Validates that `path` is a readable PNG, imports it into the project's
    /// `assets/` folder when saved, and stores the path in `project.ship.icon`
    /// as an undoable edit.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_app_icon_from_path(&self, path: &Path, project_dir: Option<&Path>) -> bool {
        let raw = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                self.toasts.show(
                    toast(format!("Could not read icon file: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
                return false;
            }
        };
        if parse_png_dimensions(&raw).is_none() {
            self.toasts.show(
                toast(
                    "App icon must be a valid PNG file (1024\u{00D7}1024 square PNG recommended).",
                )
                .variant(ToastVariant::Error),
                Duration::from_secs(5),
            );
            return false;
        }
        let stored = match import_image_into_project(path, project_dir) {
            Ok(rel) => rel,
            Err(err) => {
                self.toasts.show(
                    toast(err).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
                return false;
            }
        };
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("app-icon.png")
            .to_string();
        if edit::commit(&self.project, &self.undo, &self.toasts, move |p| {
            p.ship.icon = Some(stored);
        }) {
            self.assets_revision.update(|r| *r = r.wrapping_add(1));
            self.refresh_preflight();
            self.toasts.show(
                toast(format!("Set app icon to {filename}")).variant(ToastVariant::Success),
                Duration::from_secs(3),
            );
            true
        } else {
            false
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn clear_app_icon(&self) {
        if edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.ship.icon = None;
        }) {
            self.assets_revision.update(|r| *r = r.wrapping_add(1));
            self.refresh_preflight();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn browse_app_icon(&self, project_dir: Option<&Path>) {
        let mut cfg = FileDialogConfig::new()
            .title("Choose App Icon (PNG)")
            .filter(FileFilter::new("PNG Image", &["png"]));

        let initial_dir = self
            .project
            .get_untracked()
            .ship
            .icon
            .as_deref()
            .and_then(|raw| resolve_icon_path(raw, project_dir))
            .and_then(|p| existing_dir_or_parent(&p))
            .or_else(|| {
                project_dir.and_then(|dir| {
                    let assets_dir = dir.join("assets");
                    if assets_dir.is_dir() {
                        Some(assets_dir)
                    } else if dir.is_dir() {
                        Some(dir.to_path_buf())
                    } else {
                        None
                    }
                })
            });
        if let Some(dir) = initial_dir {
            cfg = cfg.directory(dir);
        }

        if let Some(picked) = FileDialog::open_file(cfg) {
            self.set_app_icon_from_path(&picked, project_dir);
        }
    }

    /// Dismisses any open Distribute workspace context menu.
    pub fn dismiss_context_menu(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.ctx_visible.set(false);
    }

    /// Reset project-specific fields when switching to another `.lumina` project.
    pub fn reset_for_project(
        &self,
        #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] resolved_dir: Option<&str>,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.runner.reset_if_idle();
            self.ctx_visible.set(false);
            self.ctx_target.set(None);
            self.icon_drop_hover.set(None);
            self.export_dir.set("");
            self.sync_fields_from_project(resolved_dir);
            self.left_scroll.set(ScrollState::new());
            self.right_scroll.set(ScrollState::new());
            self.log_scroll.set(ScrollState::new());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn refresh_preflight(&self) {
        let project = self.project.get_untracked();
        let cfg = build_ship_config(&project, None, Platform::host(), None);
        let reports = preflight_all(Some(&cfg));
        self.preflight.set(reports);
        self.preflight_loaded.set(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sync_fields_from_project(&self, resolved_dir: Option<&str>) {
        let proj = self.project.get_untracked();
        if let Some(dir) = resolved_dir {
            self.export_dir.set(dir);
        } else if self.export_dir.get_untracked().trim().is_empty()
            && let Some(ref stored) = proj.export.directory
        {
            self.export_dir.set(stored);
        }

        self.app_name.set(&proj.metadata.name);
        self.app_version.set(&proj.metadata.app_version);
        let slug = crate_slug(&proj.metadata.name);
        let id = proj
            .ship
            .identifier
            .clone()
            .unwrap_or_else(|| default_identifier(&slug));
        self.bundle_id.set(&id);
        self.app_description.set(&proj.metadata.description);
        self.app_authors.set(&proj.metadata.authors.join(", "));
        self.macos_signing_identity
            .set(proj.ship.macos_signing_identity.as_deref().unwrap_or(""));
        self.macos_apple_id
            .set(proj.ship.macos_apple_id.as_deref().unwrap_or(""));
        self.macos_team_id
            .set(proj.ship.macos_team_id.as_deref().unwrap_or(""));
        self.windows_thumbprint.set(
            proj.ship
                .windows_certificate_thumbprint
                .as_deref()
                .unwrap_or(""),
        );
        self.windows_timestamp_url
            .set(proj.ship.windows_timestamp_url.as_deref().unwrap_or(""));
        self.universal_toggle.set(proj.ship.universal_binary);
        self.linux_desktop_toggle.set(proj.ship.linux_desktop_entry);
        self.web_optimize_toggle.set(proj.ship.web_optimize);
        self.web_sw_toggle.set(proj.ship.web_service_worker);

        let cat_name = proj.ship.linux_category.as_deref().unwrap_or("Utility");
        let cat_pos = LINUX_CATEGORIES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(cat_name))
            .unwrap_or(0);
        self.linux_cat_idx.set(Some(cat_pos));
    }

    /// Build the full-width Distribute workspace view.
    #[cfg(target_arch = "wasm32")]
    pub fn build(&self, actions: &DistributeActions) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let title = theme.text_style(TextTier::Heading);
        let body = theme.text_style(TextTier::Body);
        let open_export = Rc::clone(&actions.open_export);

        let card = vstack(vec![
            label("Build & Distribute")
                .typography(title)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
            label(
                "Compiling and packaging native applications runs in the desktop build of Lumina Builder. You can still inspect and copy the generated Rust crate here.",
            )
            .typography(body)
            .color(tc.text_secondary)
            .build(),
            widgets::button("Preview Exported Crate")
                .variant(ButtonVariant::Primary)
                .build()
                .on_click(move || open_export()),
        ])
        .gap(Space::Md)
        .align(AlignItems::Start)
        .build()
        .with_style(|s| {
            s.max_width(480.0)
                .padding(Space::Lg)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(10.0))
        });

        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .background(tc.background),
            )
            .child(card)
    }

    /// Build the full-width two-column Distribute workspace view (desktop).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build(&self, actions: &DistributeActions) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let proj = self.project.get();
        let platform = self.selected_platform.get();
        let build_state = self.runner.state.get();
        let _log_rev = self.runner.log_revision.get();
        let _assets_rev = self.assets_revision.get();
        let drop_hover = self.icon_drop_hover.get();
        let reports = self.preflight.get();

        let proj_dir = (actions.project_dir)();
        let loaded_icon = match proj
            .ship
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let expanded = expand_tilde_path(raw);
                let lookup = expanded.to_string_lossy();
                self.assets
                    .borrow_mut()
                    .load_image(&lookup, proj_dir.as_deref())
            }
            None => ImageAssetStatus::Empty,
        };
        let icon_status = inspect_app_icon(&proj, platform, &loaded_icon);

        let left_pane = self.build_left_pane(
            &proj,
            platform,
            &reports,
            &loaded_icon,
            &icon_status,
            drop_hover.as_deref(),
            proj_dir.as_deref(),
            actions,
            tc,
        );
        let right_pane = self.build_right_pane(
            &proj,
            platform,
            &reports,
            &icon_status,
            proj_dir.as_deref(),
            &build_state,
            actions,
            tc,
        );

        let split = split_view(left_pane, right_pane)
            .ratio(&self.split_ratio)
            .min_first(340.0)
            .max_first(560.0)
            .min_second(420.0)
            .build();

        let ctx_registration = self.build_context_menu_registration();

        View::new()
            .key("distribute-workspace")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(tc.background),
            )
            .user_data(ctx_registration)
            .child(split)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl DistributeViewState {
    fn build_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = {
            let st = self.clone();
            Rc::new(move || st.build_context_menu_content())
        };
        OverlayRegistration::ContextMenu(ContextMenuRegistration {
            visible: self.ctx_visible.clone(),
            position: self.ctx_position.clone(),
            content,
            placement: OverlayAlignment::BottomStart,
            offset: 0.0,
            flip: true,
            dismiss_on_outside: true,
        })
    }

    fn copy_text_with_toast(&self, text: &str, success_msg: &str) {
        match lumina::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
            Ok(()) => {
                self.toasts.show(
                    toast(success_msg).variant(ToastVariant::Success),
                    Duration::from_secs(3),
                );
            }
            Err(e) => {
                self.toasts.show(
                    toast(format!("Clipboard error: {e}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    }

    fn build_context_menu_content(&self) -> View {
        let close_signal = self.ctx_visible.clone();
        let target = self.ctx_target.get_untracked();

        let items: Vec<MenuEntry> = match target {
            Some(DistributeCtxTarget::AppIcon { stored, resolved }) => {
                let exists = resolved.as_deref().is_some_and(Path::exists);
                let reveal_path = resolved.clone();
                let reveal_toasts = self.toasts.clone();
                let copy_path = resolved
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or(stored);
                let st_copy = self.clone();
                let st_clear = self.clone();
                vec![
                    menu_item("Reveal in File Manager")
                        .disabled(!exists)
                        .action(move || {
                            if let Some(ref p) = reveal_path
                                && let Err(e) = lumina::reveal_in_file_manager(p)
                            {
                                reveal_toasts.show(
                                    toast(format!("Could not reveal icon: {e}"))
                                        .variant(ToastVariant::Error),
                                    Duration::from_secs(5),
                                );
                            }
                        })
                        .into(),
                    menu_item("Copy Path")
                        .action(move || {
                            st_copy.copy_text_with_toast(&copy_path, "Copied app icon path");
                        })
                        .into(),
                    menu_item("Clear App Icon")
                        .action(move || {
                            st_clear.clear_app_icon();
                        })
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::Artifact(path)) => {
                let reveal_path = path.clone();
                let reveal_toasts = self.toasts.clone();
                let copy_path = path.to_string_lossy().into_owned();
                let st_copy = self.clone();
                vec![
                    menu_item("Reveal in File Manager")
                        .action(move || {
                            if let Err(e) = lumina::reveal_in_file_manager(&reveal_path) {
                                reveal_toasts.show(
                                    toast(format!("Could not reveal artifact: {e}"))
                                        .variant(ToastVariant::Error),
                                    Duration::from_secs(5),
                                );
                            }
                        })
                        .into(),
                    menu_item("Copy Path")
                        .action(move || {
                            st_copy.copy_text_with_toast(&copy_path, "Copied artifact path");
                        })
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::FailedError(err)) => {
                let st_err = self.clone();
                let st_log = self.clone();
                let has_log = !self.runner.log_snapshot().is_empty();
                vec![
                    menu_item("Copy Error")
                        .action(move || {
                            st_err.copy_text_with_toast(&err, "Copied build error");
                        })
                        .into(),
                    menu_item("Copy Full Log")
                        .disabled(!has_log)
                        .action(move || {
                            let full = st_log.runner.log_as_text();
                            st_log.copy_text_with_toast(&full, "Copied build log");
                        })
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::LogLine(line)) => {
                let st_line = self.clone();
                let st_log = self.clone();
                vec![
                    menu_item("Copy Line")
                        .action(move || {
                            st_line.copy_text_with_toast(&line, "Copied log line");
                        })
                        .into(),
                    menu_item("Copy Full Log")
                        .action(move || {
                            let full = st_log.runner.log_as_text();
                            st_log.copy_text_with_toast(&full, "Copied build log");
                        })
                        .into(),
                ]
            }
            None => vec![menu_item("No Actions").disabled(true).into()],
        };

        menu(items).close_signal(&close_signal).build()
    }
}

// =============================================================================
// Desktop Two-Column Implementation
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
impl DistributeViewState {
    #[allow(clippy::too_many_arguments)]
    fn build_left_pane(
        &self,
        proj: &Project,
        platform: Platform,
        reports: &[PreflightReport],
        loaded_icon: &ImageAssetStatus,
        icon_status: &AppIconStatus,
        drop_hover: Option<&str>,
        proj_dir: Option<&Path>,
        actions: &DistributeActions,
        tc: &ThemeColors,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let heading = theme.text_style(TextTier::Subheading);
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        let mut sections: Vec<View> = Vec::new();

        // ── Crate Directory ─────────────────────────────────────────────
        let dir_input = widgets::text_input(&self.export_dir)
            .key("distribute-export-dir")
            .placeholder("/path/to/exported-crate")
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let browse_btn = widgets::button("Browse\u{2026}")
            .variant(ButtonVariant::Secondary)
            .build()
            .on_click({
                let export_dir = self.export_dir.clone();
                let remember = Rc::clone(&actions.remember_export_dir);
                move || {
                    let mut cfg = FileDialogConfig::new().title("Choose Export Crate Directory");
                    let cur = expand_tilde_path(&export_dir.get_untracked());
                    if let Some(dir) = existing_dir_or_parent(&cur) {
                        cfg = cfg.directory(dir);
                    }
                    if let Some(chosen) = FileDialog::open_directory(cfg) {
                        let text = chosen.to_string_lossy().into_owned();
                        export_dir.set(&text);
                        remember(&text);
                    }
                }
            });

        sections.push(section_card(
            "Export Crate",
            vec![
                hstack(vec![dir_input, browse_btn])
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                label(
                    "Clicking Ship refreshes src/ui.rs and src/main.rs here while preserving Cargo.toml and src/app.rs.",
                )
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
            ],
            heading,
            tc,
        ));

        // ── Target Platform ─────────────────────────────────────────────
        let recheck_btn = widgets::button("Re-check")
            .variant(ButtonVariant::Ghost)
            .build()
            .on_click({
                let state = self.clone();
                move || state.refresh_preflight()
            });

        let target_header = hstack(vec![
            label("Target Platform")
                .typography(heading)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            recheck_btn,
        ])
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

        let mut target_rows: Vec<View> = vec![target_header];
        for target in [
            Platform::Macos,
            Platform::Linux,
            Platform::Windows,
            Platform::Web,
        ] {
            let report = reports.iter().find(|r| r.platform == target);
            let buildable = report.is_some_and(|r| r.buildable);
            let reason = if let Some(rep) = report {
                rep.summary_reason()
            } else {
                Some("Checking host toolchain\u{2026}".to_string())
            };

            let selected = platform == target;
            let name_lbl = platform_display_name(target);
            let badge_text = if buildable {
                if target == Platform::host() {
                    "Host \u{00B7} Ready"
                } else {
                    "Ready"
                }
            } else {
                "Unavailable"
            };
            let badge_color = if buildable {
                tc.success
            } else {
                tc.text_tertiary
            };

            let mut row_lines = vec![
                hstack(vec![
                    label(name_lbl)
                        .typography(body)
                        .color(if buildable { tc.text } else { tc.text_tertiary })
                        .weight(if selected {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Medium
                        })
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                    label(badge_text)
                        .typography(small)
                        .color(badge_color)
                        .build(),
                ])
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
            ];
            if let Some(reason_text) = reason {
                row_lines.push(
                    label(reason_text)
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build(),
                );
            }

            let (sel_bg, sel_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
            let (sel_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
            let bg = if selected { sel_bg } else { tc.background };
            let border_color = if selected { sel_fg } else { tc.border };

            let sel_sig = self.selected_platform.clone();
            let row = vstack(row_lines)
                .gap(Space::Px(2.0))
                .build()
                .key(format!("dist-target-{}", target.as_str()))
                .with_style(move |s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(8.0), Space::Px(10.0))
                        .background(bg)
                        .border(1.0, border_color)
                        .corner_radius(Radius::Px(6.0))
                        .cursor(CursorStyle::Pointer)
                })
                .hover_style(StyleOverride::new().background(if selected {
                    sel_hover_bg
                } else {
                    tc.hover_overlay
                }))
                .role(Role::RadioButton)
                .label(format!("{name_lbl} target ({badge_text})"))
                .on_click(move || sel_sig.set(target));
            target_rows.push(row);
        }

        sections.push(vstack(target_rows).gap(Space::Xs).build().with_style(|s| {
            s.width_percent(100.0)
                .padding(Space::Md)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(8.0))
        }));

        // ── Formats & Platform Options ──────────────────────────────────
        let available_formats = available_formats_for(platform);
        if !available_formats.is_empty() {
            let active_formats = selected_formats(proj, platform);
            let mut chips: Vec<View> = Vec::new();
            let (chip_on_bg, chip_on_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.15);
            for fmt in available_formats {
                let is_on = active_formats.iter().any(|f| f.eq_ignore_ascii_case(fmt));
                let bg = if is_on { chip_on_bg } else { tc.background };
                let fg = if is_on { chip_on_fg } else { tc.text_secondary };
                let border = if is_on { chip_on_fg } else { tc.border };
                let fmt_str = (*fmt).to_string();
                let key_str = platform.as_str().to_string();
                let project_sig = self.project.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let state_for_preflight = self.clone();

                let chip = label(format_display_label(fmt))
                    .typography(small)
                    .color(fg)
                    .weight(if is_on {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .build()
                    .with_style(move |s| {
                        s.padding_vh(Space::Px(5.0), Space::Px(10.0))
                            .background(bg)
                            .border(1.0, border)
                            .corner_radius(Radius::Px(6.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(tc.hover_overlay))
                    .role(Role::Checkbox)
                    .label(format!("Format {}", format_display_label(fmt)))
                    .on_click(move || {
                        let unchanged = {
                            let proj = project_sig.get_untracked();
                            let current = selected_formats(&proj, platform);
                            current.len() == 1 && current[0].eq_ignore_ascii_case(&fmt_str)
                        };
                        if unchanged {
                            return;
                        }
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            let mut current = selected_formats(p, platform);
                            if let Some(pos) = current
                                .iter()
                                .position(|f| f.eq_ignore_ascii_case(&fmt_str))
                            {
                                // Always keep at least one format selected.
                                if current.len() > 1 {
                                    current.remove(pos);
                                }
                            } else {
                                current.push(fmt_str.clone());
                            }
                            p.ship.formats.insert(key_str.clone(), current);
                        });
                        state_for_preflight.refresh_preflight();
                    });
                chips.push(chip);
            }

            let mut fmt_items = vec![
                hstack(chips)
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build(),
            ];

            if platform == Platform::Macos {
                let project_sig = self.project.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                let state_for_preflight = self.clone();
                fmt_items.push(
                    widgets::toggle(&self.universal_toggle, "Universal binary (arm64 + x86_64)")
                        .on_change(move |enabled| {
                            edit::commit(&project_sig, &undo, &toasts, |p| {
                                p.ship.universal_binary = enabled;
                            });
                            state_for_preflight.refresh_preflight();
                        })
                        .build(),
                );
            }

            if platform == Platform::Linux {
                let project_sig = self.project.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                fmt_items.push(
                    widgets::toggle(&self.linux_desktop_toggle, "Generate .desktop menu entry")
                        .on_change(move |enabled| {
                            edit::commit(&project_sig, &undo, &toasts, |p| {
                                p.ship.linux_desktop_entry = enabled;
                            });
                        })
                        .build(),
                );

                let cat_select =
                    widgets::select(LINUX_CATEGORIES, &self.linux_cat_idx, &self.linux_cat_open)
                        .on_change({
                            let project_sig = self.project.clone();
                            let undo = self.undo.clone();
                            let toasts = self.toasts.clone();
                            let idx_sig = self.linux_cat_idx.clone();
                            move |idx, lbl| {
                                idx_sig.set(Some(idx));
                                let cat = lbl.to_string();
                                edit::commit(&project_sig, &undo, &toasts, |p| {
                                    p.ship.linux_category = Some(cat.clone());
                                });
                            }
                        })
                        .build();

                fmt_items.push(
                    hstack(vec![
                        label("Menu category")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                        cat_select,
                    ])
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                );
            }

            sections.push(section_card("Package Formats", fmt_items, heading, tc));
        } else if platform == Platform::Web {
            let opt_project = self.project.clone();
            let opt_undo = self.undo.clone();
            let opt_toasts = self.toasts.clone();
            let sw_project = self.project.clone();
            let sw_undo = self.undo.clone();
            let sw_toasts = self.toasts.clone();
            sections.push(section_card(
                "Web / PWA Options",
                vec![
                    widgets::toggle(&self.web_optimize_toggle, "Optimize WASM with wasm-opt -Oz")
                        .on_change(move |enabled| {
                            edit::commit(&opt_project, &opt_undo, &opt_toasts, |p| {
                                p.ship.web_optimize = enabled;
                            });
                        })
                        .build(),
                    widgets::toggle(
                        &self.web_sw_toggle,
                        "Generate offline service worker (sw.js)",
                    )
                    .on_change(move |enabled| {
                        edit::commit(&sw_project, &sw_undo, &sw_toasts, |p| {
                            p.ship.web_service_worker = enabled;
                        });
                    })
                    .build(),
                    label(
                        "Uses exported index.html (Trunk auto-detected) and writes manifest.json + WASM assets into target/ship/web.",
                    )
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
                ],
                heading,
                tc,
            ));
        }

        // ── App Icon ────────────────────────────────────────────────────
        sections.push(self.build_app_icon_section(
            proj,
            platform,
            loaded_icon,
            icon_status,
            drop_hover,
            proj_dir,
            heading,
            body,
            small,
            tc,
        ));

        // ── Identity ────────────────────────────────────────────────────
        let id_value = self.bundle_id.get();
        let id_validation = validate_identifier(&id_value);

        let name_field = labeled_input(
            "App Name",
            widgets::text_input(&self.app_name)
                .key("dist-app-name")
                .placeholder("My App")
                .on_change({
                    let project_sig = self.project.clone();
                    let undo = self.undo.clone();
                    let toasts = self.toasts.clone();
                    move |val| {
                        let next = val.to_string();
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            p.metadata.name = next.clone();
                        });
                    }
                })
                .build(),
            small,
            tc,
        );

        let version_field = labeled_input(
            "Version",
            widgets::text_input(&self.app_version)
                .key("dist-app-version")
                .placeholder("0.1.0")
                .on_change({
                    let project_sig = self.project.clone();
                    let undo = self.undo.clone();
                    let toasts = self.toasts.clone();
                    move |val| {
                        let next = val.to_string();
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            p.metadata.app_version = next.clone();
                        });
                    }
                })
                .build(),
            small,
            tc,
        );

        let mut id_children = vec![labeled_input(
            "Bundle Identifier",
            widgets::text_input(&self.bundle_id)
                .key("dist-bundle-id")
                .placeholder("com.example.my-app")
                .on_change({
                    let project_sig = self.project.clone();
                    let undo = self.undo.clone();
                    let toasts = self.toasts.clone();
                    move |val| {
                        let trimmed = val.trim().to_string();
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            p.ship.identifier = (!trimmed.is_empty()).then(|| trimmed.clone());
                        });
                    }
                })
                .build(),
            small,
            tc,
        )];
        if let Err(msg) = id_validation {
            id_children.push(label(msg).typography(small).color(tc.error).build());
        }

        let desc_field = labeled_input(
            "Description",
            widgets::text_input(&self.app_description)
                .key("dist-description")
                .placeholder("Short description for installers and metadata")
                .on_change({
                    let project_sig = self.project.clone();
                    let undo = self.undo.clone();
                    let toasts = self.toasts.clone();
                    move |val| {
                        let next = val.to_string();
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            p.metadata.description = next.clone();
                        });
                    }
                })
                .build(),
            small,
            tc,
        );

        let authors_field = labeled_input(
            "Authors (comma-separated)",
            widgets::text_input(&self.app_authors)
                .key("dist-authors")
                .placeholder("Jane Doe, Acme Studio")
                .on_change({
                    let project_sig = self.project.clone();
                    let undo = self.undo.clone();
                    let toasts = self.toasts.clone();
                    move |val| {
                        let parsed: Vec<String> = val
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect();
                        edit::commit(&project_sig, &undo, &toasts, |p| {
                            p.metadata.authors = parsed.clone();
                        });
                    }
                })
                .build(),
            small,
            tc,
        );

        let mut identity_items = vec![
            hstack(vec![
                name_field.with_style(|s| s.flex_grow(2.0).min_width(0.0)),
                version_field.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        ];
        identity_items.extend(id_children);
        identity_items.push(desc_field);
        identity_items.push(authors_field);

        sections.push(section_card("Identity", identity_items, heading, tc));

        // ── Signing (macOS / Windows only; secrets stay in env vars) ────
        if platform == Platform::Macos {
            sections.push(section_card(
                "Signing & Notarization (macOS)",
                vec![
                    labeled_input(
                        "Signing Identity (optional, \"-\" for ad-hoc)",
                        widgets::text_input(&self.macos_signing_identity)
                            .key("dist-macos-sign-id")
                            .placeholder("Developer ID Application: Name (TEAMID)")
                            .on_change({
                                let project_sig = self.project.clone();
                                let undo = self.undo.clone();
                                let toasts = self.toasts.clone();
                                move |val| {
                                    let trimmed = val.trim().to_string();
                                    edit::commit(&project_sig, &undo, &toasts, |p| {
                                        p.ship.macos_signing_identity =
                                            (!trimmed.is_empty()).then(|| trimmed.clone());
                                    });
                                }
                            })
                            .build(),
                        small,
                        tc,
                    ),
                    hstack(vec![
                        labeled_input(
                            "Apple ID",
                            widgets::text_input(&self.macos_apple_id)
                                .key("dist-macos-apple-id")
                                .placeholder("you@example.com")
                                .on_change({
                                    let project_sig = self.project.clone();
                                    let undo = self.undo.clone();
                                    let toasts = self.toasts.clone();
                                    move |val| {
                                        let trimmed = val.trim().to_string();
                                        edit::commit(&project_sig, &undo, &toasts, |p| {
                                            p.ship.macos_apple_id =
                                                (!trimmed.is_empty()).then(|| trimmed.clone());
                                        });
                                    }
                                })
                                .build(),
                            small,
                            tc,
                        )
                        .with_style(|s| s.flex_grow(1.5).min_width(0.0)),
                        labeled_input(
                            "Team ID",
                            widgets::text_input(&self.macos_team_id)
                                .key("dist-macos-team-id")
                                .placeholder("TEAMID")
                                .on_change({
                                    let project_sig = self.project.clone();
                                    let undo = self.undo.clone();
                                    let toasts = self.toasts.clone();
                                    move |val| {
                                        let trimmed = val.trim().to_string();
                                        edit::commit(&project_sig, &undo, &toasts, |p| {
                                            p.ship.macos_team_id =
                                                (!trimmed.is_empty()).then(|| trimmed.clone());
                                        });
                                    }
                                })
                                .build(),
                            small,
                            tc,
                        )
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    ])
                    .gap(Space::Sm)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                    label(
                        "Secrets are never saved to .lumina files. Set SHIP_APPLE_PASSWORD (and optionally SHIP_MACOS_SIGNING_IDENTITY, SHIP_APPLE_ID, SHIP_APPLE_TEAM_ID) in your environment.",
                    )
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
                ],
                heading,
                tc,
            ));
        } else if platform == Platform::Windows {
            sections.push(section_card(
                "Code Signing (Windows)",
                vec![
                    labeled_input(
                        "Certificate Thumbprint",
                        widgets::text_input(&self.windows_thumbprint)
                            .key("dist-win-thumbprint")
                            .placeholder("SHA-1 / SHA-256 thumbprint")
                            .on_change({
                                let project_sig = self.project.clone();
                                let undo = self.undo.clone();
                                let toasts = self.toasts.clone();
                                move |val| {
                                    let trimmed = val.trim().to_string();
                                    edit::commit(&project_sig, &undo, &toasts, |p| {
                                        p.ship.windows_certificate_thumbprint =
                                            (!trimmed.is_empty()).then(|| trimmed.clone());
                                    });
                                }
                            })
                            .build(),
                        small,
                        tc,
                    ),
                    labeled_input(
                        "Timestamp Server URL",
                        widgets::text_input(&self.windows_timestamp_url)
                            .key("dist-win-timestamp")
                            .placeholder("http://timestamp.digicert.com")
                            .on_change({
                                let project_sig = self.project.clone();
                                let undo = self.undo.clone();
                                let toasts = self.toasts.clone();
                                move |val| {
                                    let trimmed = val.trim().to_string();
                                    edit::commit(&project_sig, &undo, &toasts, |p| {
                                        p.ship.windows_timestamp_url =
                                            (!trimmed.is_empty()).then(|| trimmed.clone());
                                    });
                                }
                            })
                            .build(),
                        small,
                        tc,
                    ),
                    label("Certificates and passwords stay outside .lumina project files.")
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build(),
                ],
                heading,
                tc,
            ));
        }

        let content = vstack(sections)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0).padding(Space::Md));

        scroll_view(content)
            .scroll(&self.left_scroll)
            .key_prefix("distribute-left")
            .build()
    }

    #[allow(clippy::too_many_arguments)]
    fn build_app_icon_section(
        &self,
        proj: &Project,
        platform: Platform,
        loaded_icon: &ImageAssetStatus,
        icon_status: &AppIconStatus,
        drop_hover: Option<&str>,
        proj_dir: Option<&Path>,
        heading: lumina_ui::theme::TextMetrics,
        body: lumina_ui::theme::TextMetrics,
        small: lumina_ui::theme::TextMetrics,
        tc: &ThemeColors,
    ) -> View {
        let stored_path = proj
            .ship
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let icon_filename = stored_path.map(|s| s.rsplit(['/', '\\']).next().unwrap_or(s));
        let is_dropping = drop_hover.is_some();

        let preview_radius = if platform == Platform::Macos {
            Radius::Px(14.0)
        } else {
            Radius::Px(10.0)
        };
        let (drop_bg, drop_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.10);
        let (frame_bg, frame_border) = if is_dropping {
            (drop_bg, drop_fg)
        } else if icon_status.is_blocker() {
            (tc.error.with_alpha(0.08), tc.error.with_alpha(0.55))
        } else {
            (tc.background, tc.border)
        };

        let preview_inner: View = match (icon_status, loaded_icon) {
            (AppIconStatus::Ready { .. }, ImageAssetStatus::Loaded(img)) => {
                image_bytes(img.bytes.clone())
                    .fit(LuminaImageFit::Contain)
                    .build()
                    .with_style(|s| s.size(64.0, 64.0))
            }
            (
                AppIconStatus::Missing { .. }
                | AppIconStatus::InvalidFormat { .. }
                | AppIconStatus::UnsetRequired { .. },
                _,
            ) => icon(IconSource::Svg(ui_icons::WARNING_SVG))
                .size(22.0)
                .color(tc.error)
                .build(),
            _ => icon(IconSource::Svg(ui_icons::DOCUMENT_SVG))
                .size(22.0)
                .color(if is_dropping {
                    drop_fg
                } else {
                    tc.text_tertiary
                })
                .build(),
        };

        let browse_state_preview = self.clone();
        let browse_dir_preview = proj_dir.map(Path::to_path_buf);
        let mut preview_well = View::new()
            .key("dist-app-icon-preview")
            .style(
                Style::new()
                    .size(64.0, 64.0)
                    .flex_shrink(0.0)
                    .column()
                    .justify(JustifyContent::Center)
                    .align(AlignItems::Center)
                    .overflow(Overflow::Hidden)
                    .background(frame_bg)
                    .border(1.0, frame_border)
                    .corner_radius(preview_radius)
                    .cursor(CursorStyle::Pointer),
            )
            .hover_style(StyleOverride::new().border(1.0, tc.primary))
            .role(Role::Button)
            .label(if stored_path.is_some() {
                "Replace app icon PNG"
            } else {
                "Choose app icon PNG"
            })
            .on_click(move || {
                browse_state_preview.browse_app_icon(browse_dir_preview.as_deref());
            })
            .child(preview_inner);

        if let Some(stored) = stored_path {
            let stored_owned = stored.to_string();
            let resolved = resolve_icon_path(stored, proj_dir);
            let st_ctx = self.clone();
            preview_well = preview_well.on_context_menu(move |e: &PointerEvent| {
                st_ctx.ctx_target.set(Some(DistributeCtxTarget::AppIcon {
                    stored: stored_owned.clone(),
                    resolved: resolved.clone(),
                }));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            });
        }

        let title_text = match icon_status {
            AppIconStatus::UnsetOptional => "No app icon".to_string(),
            AppIconStatus::UnsetRequired { .. } => "App icon required".to_string(),
            AppIconStatus::Missing { .. }
            | AppIconStatus::InvalidFormat { .. }
            | AppIconStatus::Ready { .. } => icon_filename.unwrap_or("app-icon.png").to_string(),
        };
        let title_color = if icon_status.is_blocker() {
            tc.error
        } else if stored_path.is_some() {
            tc.text
        } else {
            tc.text_secondary
        };

        let mut header_row: Vec<View> = vec![
            label(title_text)
                .typography(body)
                .color(title_color)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| s.min_width(0.0).overflow(Overflow::Hidden)),
        ];
        if let AppIconStatus::Ready {
            width,
            height,
            byte_len,
            warning,
        } = icon_status
        {
            header_row.push(
                label(format!(
                    "{width}\u{00D7}{height} \u{00B7} {}",
                    format_bytes(*byte_len as u64)
                ))
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.flex_shrink(0.0)),
            );
            if warning.is_none() {
                header_row.push(
                    label("Ready")
                        .typography(small)
                        .color(tc.success)
                        .weight(FontWeight::Medium)
                        .build()
                        .with_style(|s| s.flex_shrink(0.0)),
                );
            }
        }

        let (sub_text, sub_color) = if let Some(drop_name) = drop_hover {
            (
                format!("Drop \"{drop_name}\" to set as app icon"),
                tc.primary,
            )
        } else if let Some(stored) = stored_path {
            (stored.to_string(), tc.text_tertiary)
        } else {
            (
                "1024\u{00D7}1024 square PNG recommended \u{2014} or drop a PNG here.".to_string(),
                tc.text_tertiary,
            )
        };

        let choose_label = match icon_status {
            AppIconStatus::UnsetOptional | AppIconStatus::UnsetRequired { .. } => {
                "Choose PNG\u{2026}"
            }
            AppIconStatus::Missing { .. } | AppIconStatus::InvalidFormat { .. } => {
                "Re-link\u{2026}"
            }
            AppIconStatus::Ready { .. } => "Replace\u{2026}",
        };
        let browse_state = self.clone();
        let browse_dir = proj_dir.map(Path::to_path_buf);
        let mut btn_row: Vec<View> = vec![
            widgets::button(choose_label)
                .key("dist-app-icon-choose")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(move || {
                    browse_state.browse_app_icon(browse_dir.as_deref());
                }),
        ];
        if stored_path.is_some() {
            let clear_state = self.clone();
            btn_row.push(
                widgets::button("Clear")
                    .key("dist-app-icon-clear")
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || clear_state.clear_app_icon()),
            );
        }

        let details = vstack(vec![
            hstack(header_row)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
            label(sub_text)
                .typography(small)
                .color(sub_color)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .min_width(0.0)
                        .overflow(Overflow::Hidden)
                }),
            hstack(btn_row)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let top_row = hstack(vec![preview_well, details])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0));

        let (footer_text, footer_color) = match icon_status {
            AppIconStatus::UnsetRequired { reason } | AppIconStatus::InvalidFormat { reason } => {
                ((*reason).to_string(), tc.error)
            }
            AppIconStatus::Missing { reason } => (reason.clone(), tc.error),
            AppIconStatus::Ready {
                warning: Some(warn),
                ..
            } => (warn.clone(), tc.warning),
            AppIconStatus::Ready { warning: None, .. } => {
                (icon_output_summary(platform).to_string(), tc.text_tertiary)
            }
            AppIconStatus::UnsetOptional => (
                format!(
                    "Optional \u{2014} bundles without an icon. {}",
                    icon_output_summary(platform)
                ),
                tc.text_tertiary,
            ),
        };

        section_card(
            "App Icon",
            vec![
                top_row,
                label(footer_text)
                    .typography(small)
                    .color(footer_color)
                    .build(),
            ],
            heading,
            tc,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn build_right_pane(
        &self,
        proj: &Project,
        platform: Platform,
        reports: &[PreflightReport],
        icon_status: &AppIconStatus,
        proj_dir: Option<&Path>,
        build_state: &BuildState,
        actions: &DistributeActions,
        tc: &ThemeColors,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let title = theme.text_style(TextTier::Heading);
        let heading = theme.text_style(TextTier::Subheading);
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        let is_buildable = reports
            .iter()
            .find(|r| r.platform == platform)
            .is_some_and(|r| r.buildable);
        let raw_dir = self.export_dir.get();
        let id_valid = validate_identifier(&self.bundle_id.get()).is_ok();
        let is_active = matches!(
            build_state,
            BuildState::Running { .. } | BuildState::Cancelling { .. }
        );

        let can_ship = is_buildable && id_valid && !icon_status.is_blocker() && !is_active;

        let action_btn = match build_state {
            BuildState::Running { .. } => widgets::button("Cancel Build")
                .variant(ButtonVariant::Danger)
                .build()
                .on_click({
                    let runner = self.runner.clone();
                    move || runner.cancel()
                }),
            BuildState::Cancelling { .. } => widgets::button("Cancelling\u{2026}")
                .variant(ButtonVariant::Danger)
                .disabled(true)
                .build(),
            _ => {
                let mut btn =
                    widgets::button(format!("Ship for {}", platform_display_name(platform)))
                        .key("ship-primary-action")
                        .variant(ButtonVariant::Primary)
                        .disabled(!can_ship)
                        .build();
                if can_ship {
                    let state = self.clone();
                    let actions = actions.clone();
                    btn = btn.on_click(move || state.start_ship(platform, &actions));
                }
                btn
            }
        };

        let subtitle = if !is_buildable {
            reports
                .iter()
                .find(|r| r.platform == platform)
                .and_then(PreflightReport::summary_reason)
                .unwrap_or_else(|| "Selected target is unavailable on this host.".into())
        } else if !id_valid {
            "Fix the Bundle Identifier before shipping.".to_string()
        } else if let Some(icon_err) = icon_status.blocker_message() {
            icon_err.to_string()
        } else if raw_dir.trim().is_empty() {
            "Click Ship to choose an export folder and build.".to_string()
        } else {
            format!("Exports & builds in {}", raw_dir.trim())
        };

        let subtitle_color =
            if !is_buildable || !id_valid || icon_status.blocker_message().is_some() {
                tc.warning
            } else {
                tc.text_secondary
            };

        let header = hstack(vec![
            vstack(vec![
                label("Build & Distribute")
                    .typography(title)
                    .color(tc.text)
                    .weight(FontWeight::SemiBold)
                    .build(),
                label(subtitle)
                    .typography(small)
                    .color(subtitle_color)
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            action_btn,
        ])
        .gap(Space::Md)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

        let mut items: Vec<View> = vec![header, divider().build()];

        // ── Status / Results / Dry-run card ─────────────────────────────
        // Show the dry-run pipeline preview when idle OR when viewing a
        // different target platform than a previously finished build.
        let build_matches_platform = match build_state {
            BuildState::Idle => false,
            BuildState::Running { platform: bp, .. }
            | BuildState::Cancelling { platform: bp, .. }
            | BuildState::Done { platform: bp, .. }
            | BuildState::Failed { platform: bp, .. }
            | BuildState::Cancelled { platform: bp, .. } => *bp == platform,
        };
        let show_dry_run =
            matches!(build_state, BuildState::Idle) || (!is_active && !build_matches_platform);

        match if show_dry_run {
            &BuildState::Idle
        } else {
            build_state
        } {
            BuildState::Idle => {
                let preview_cfg = build_ship_config(proj, None, platform, proj_dir);
                let steps = ShipPipeline::new(preview_cfg).dry_run(platform);
                let icon_name = proj
                    .ship
                    .icon
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.rsplit(['/', '\\']).next().unwrap_or(s));
                let mut step_views: Vec<View> = Vec::with_capacity(steps.len() + 1);
                for (idx, step) in steps.iter().enumerate() {
                    let description = if step.stage == Stage::Icons {
                        match icon_status {
                            AppIconStatus::UnsetOptional => {
                                "Skipped \u{2014} no app icon configured (bundles with warning)"
                                    .to_string()
                            }
                            AppIconStatus::UnsetRequired { .. } => {
                                "Blocked \u{2014} AppImage requires a square PNG app icon"
                                    .to_string()
                            }
                            AppIconStatus::Missing { .. } | AppIconStatus::InvalidFormat { .. } => {
                                "Blocked \u{2014} fix or clear the configured app icon".to_string()
                            }
                            AppIconStatus::Ready { .. } => match (platform, icon_name) {
                                (Platform::Web, Some(name)) => format!(
                                    "Generate web/PWA icons from {name} (192\u{00D7}192, 512\u{00D7}512, 32\u{00D7}32 favicon)"
                                ),
                                (_, Some(name)) => {
                                    format!("Generate platform icons from {name}")
                                }
                                _ => step.description.clone(),
                            },
                        }
                    } else {
                        step.description.clone()
                    };
                    step_views.push(
                        hstack(vec![
                            label(format!("{}.", idx + 1))
                                .typography(small)
                                .color(tc.text_tertiary)
                                .build()
                                .with_style(|s| s.width(20.0).flex_shrink(0.0)),
                            label(step.stage.to_string())
                                .typography(body)
                                .color(tc.text)
                                .weight(FontWeight::Medium)
                                .build()
                                .with_style(|s| s.width(140.0).flex_shrink(0.0)),
                            label(&description)
                                .typography(small)
                                .color(tc.text_secondary)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                        ])
                        .gap(Space::Sm)
                        .align(AlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                    );
                }
                items.push(section_card("Pipeline Preview", step_views, heading, tc));
            }
            BuildState::Running {
                stage,
                started,
                status_line,
                ..
            } => {
                let fraction = stage.progress_fraction().max(0.06);
                let elapsed = format_elapsed(started.elapsed());
                items.push(section_card(
                    "Build Progress",
                    vec![
                        hstack(vec![
                            label(format!("{stage}\u{2026}"))
                                .typography(body)
                                .color(tc.text)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            label(elapsed)
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                        ])
                        .align(AlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                        widgets::progress_bar(fraction).build(),
                        label(status_line)
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    ],
                    heading,
                    tc,
                ));
            }
            BuildState::Cancelling { stage, started, .. } => {
                let elapsed = format_elapsed(started.elapsed());
                items.push(section_card(
                    "Cancelling Build",
                    vec![
                        hstack(vec![
                            label(format!("Stopping {stage}\u{2026}"))
                                .typography(body)
                                .color(tc.warning)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            label(elapsed)
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                        ])
                        .align(AlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                        widgets::progress_bar(stage.progress_fraction().max(0.06)).build(),
                    ],
                    heading,
                    tc,
                ));
            }
            BuildState::Done {
                outputs, elapsed, ..
            } => {
                let mut rows: Vec<View> = vec![
                    label(format!(
                        "Built {} artifact{} in {}",
                        outputs.len(),
                        if outputs.len() == 1 { "" } else { "s" },
                        format_elapsed(*elapsed),
                    ))
                    .typography(body)
                    .color(tc.success)
                    .weight(FontWeight::SemiBold)
                    .build(),
                ];

                for artifact in outputs {
                    let path_str = artifact.path.to_string_lossy().into_owned();
                    let size_str = format_bytes(artifact.size_bytes);
                    let copy_path = path_str.clone();
                    let copy_toasts = self.toasts.clone();
                    let reveal_path = artifact.path.clone();
                    let reveal_toasts = self.toasts.clone();

                    let copy_btn = widgets::button("Copy Path")
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .build()
                        .on_click(move || {
                            match lumina::Clipboard::new()
                                .and_then(|mut cb| cb.set_text(&copy_path))
                            {
                                Ok(()) => {
                                    copy_toasts.show(
                                        toast("Copied artifact path")
                                            .variant(ToastVariant::Success),
                                        Duration::from_secs(3),
                                    );
                                }
                                Err(e) => {
                                    copy_toasts.show(
                                        toast(format!("Clipboard error: {e}"))
                                            .variant(ToastVariant::Error),
                                        Duration::from_secs(5),
                                    );
                                }
                            }
                        });

                    let reveal_btn = widgets::button("Reveal")
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .build()
                        .on_click(move || {
                            if let Err(e) = lumina::reveal_in_file_manager(&reveal_path) {
                                reveal_toasts.show(
                                    toast(format!("Could not reveal artifact: {e}"))
                                        .variant(ToastVariant::Error),
                                    Duration::from_secs(5),
                                );
                            }
                        });

                    let ctx_path = artifact.path.clone();
                    let st_ctx = self.clone();
                    let (fmt_bg, fmt_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
                    let card = vstack(vec![
                        hstack(vec![
                            label(artifact.format.to_uppercase())
                                .typography(small)
                                .color(fmt_fg)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(move |s| {
                                    s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                                        .background(fmt_bg)
                                        .corner_radius(Radius::Px(4.0))
                                }),
                            label(size_str)
                                .typography(small)
                                .color(tc.text_secondary)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            copy_btn,
                            reveal_btn,
                        ])
                        .gap(Space::Sm)
                        .align(AlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                        label(&path_str).typography(small).color(tc.text).build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Sm)
                            .background(tc.background)
                            .border(1.0, tc.border)
                            .corner_radius(Radius::Px(6.0))
                    })
                    .on_context_menu(move |e: &PointerEvent| {
                        st_ctx
                            .ctx_target
                            .set(Some(DistributeCtxTarget::Artifact(ctx_path.clone())));
                        st_ctx.ctx_position.set((e.x, e.y));
                        st_ctx.ctx_visible.set(true);
                        EventResult::Consume
                    });
                    rows.push(card);
                }

                items.push(section_card("Artifacts", rows, heading, tc));
            }
            BuildState::Failed {
                error,
                stage,
                elapsed,
                ..
            } => {
                let err_ctx = error.clone();
                let st_ctx = self.clone();
                items.push(
                    vstack(vec![
                        label(format!(
                            "Build failed during {stage} ({})",
                            format_elapsed(*elapsed)
                        ))
                        .typography(body)
                        .color(tc.error)
                        .weight(FontWeight::SemiBold)
                        .build(),
                        label(error).typography(small).color(tc.text).build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Md)
                            .background(tc.error.with_alpha(0.10))
                            .border(1.0, tc.error.with_alpha(0.45))
                            .corner_radius(Radius::Px(8.0))
                    })
                    .on_context_menu(move |e: &PointerEvent| {
                        st_ctx
                            .ctx_target
                            .set(Some(DistributeCtxTarget::FailedError(err_ctx.clone())));
                        st_ctx.ctx_position.set((e.x, e.y));
                        st_ctx.ctx_visible.set(true);
                        EventResult::Consume
                    }),
                );
            }
            BuildState::Cancelled { elapsed, .. } => {
                items.push(
                    label(format!(
                        "Build cancelled after {}.",
                        format_elapsed(*elapsed)
                    ))
                    .typography(body)
                    .color(tc.warning)
                    .weight(FontWeight::Medium)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Md)
                            .background(tc.warning.with_alpha(0.10))
                            .border(1.0, tc.warning.with_alpha(0.40))
                            .corner_radius(Radius::Px(8.0))
                    }),
                );
            }
        }

        // ── Collapsible Build Log ───────────────────────────────────────
        let log_lines = self.runner.log_snapshot();
        if !log_lines.is_empty() || is_active {
            let expanded = self.log_expanded.get();
            let toggle_btn = widgets::button(if expanded { "Hide" } else { "Show" })
                .key("ship-log-toggle")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click({
                    let sig = self.log_expanded.clone();
                    move || sig.update(|v| *v = !*v)
                });

            let copy_log_btn = widgets::button("Copy Log")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click({
                    let runner = self.runner.clone();
                    let toasts = self.toasts.clone();
                    move || {
                        let text = runner.log_as_text();
                        match lumina::Clipboard::new().and_then(|mut cb| cb.set_text(&text)) {
                            Ok(()) => {
                                toasts.show(
                                    toast("Copied build log").variant(ToastVariant::Success),
                                    Duration::from_secs(3),
                                );
                            }
                            Err(e) => {
                                toasts.show(
                                    toast(format!("Clipboard error: {e}"))
                                        .variant(ToastVariant::Error),
                                    Duration::from_secs(5),
                                );
                            }
                        }
                    }
                });

            let first_err = self.runner.first_error_line();
            let mut log_header_items = vec![
                label(format!("Build Log ({} lines)", log_lines.len()))
                    .typography(heading)
                    .color(tc.text)
                    .weight(FontWeight::SemiBold)
                    .build()
                    .with_style(|s| s.flex_grow(1.0)),
            ];
            if let Some(err_idx) = first_err {
                let log_scroll_sig = self.log_scroll.clone();
                let exp_sig = self.log_expanded.clone();
                let target_y = (err_idx as f32) * (small.line_height + 2.0);
                log_header_items.push(
                    widgets::button("Jump to Error")
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .build()
                        .on_click(move || {
                            exp_sig.set(true);
                            log_scroll_sig.update(|s| s.set_offset(target_y));
                        }),
                );
            }
            log_header_items.push(copy_log_btn);
            log_header_items.push(toggle_btn);

            let log_header = hstack(log_header_items)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0));

            let mut log_section = vec![log_header];
            if expanded {
                let line_views: Vec<View> = if log_lines.is_empty() {
                    vec![
                        label("Waiting for build output\u{2026}")
                            .typography(small)
                            .color(tc.text_tertiary)
                            .build(),
                    ]
                } else {
                    let stage_color = crate::theme::accent_ink(tc.primary, tc.background);
                    log_lines
                        .iter()
                        .enumerate()
                        .map(|(i, line)| {
                            let color = match line.kind {
                                LogKind::Stage => stage_color,
                                LogKind::Warning => tc.warning,
                                LogKind::Hook => tc.text_secondary,
                                LogKind::Stderr => {
                                    let t = line.text.trim_start();
                                    if t.starts_with("error") || first_err == Some(i) {
                                        tc.error
                                    } else {
                                        tc.text_secondary
                                    }
                                }
                                LogKind::Stdout => tc.text,
                            };
                            let line_ctx = line.text.clone();
                            let st_ctx = self.clone();
                            label(&line.text)
                                .typography(small)
                                .font_family("monospace")
                                .color(color)
                                .weight(if line.kind == LogKind::Stage {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                })
                                .build()
                                .on_context_menu(move |e: &PointerEvent| {
                                    st_ctx
                                        .ctx_target
                                        .set(Some(DistributeCtxTarget::LogLine(line_ctx.clone())));
                                    st_ctx.ctx_position.set((e.x, e.y));
                                    st_ctx.ctx_visible.set(true);
                                    EventResult::Consume
                                })
                        })
                        .collect()
                };

                let log_body = vstack(line_views)
                    .gap(Space::Px(2.0))
                    .build()
                    .with_style(|s| s.width_percent(100.0).padding(Space::Sm));

                let log_scroller = scroll_view(log_body)
                    .scroll(&self.log_scroll)
                    .key_prefix("distribute-log")
                    .stick_to_bottom(true)
                    .build();

                let log_box = View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .height(320.0)
                            .column()
                            .overflow(Overflow::Hidden)
                            .background(tc.background)
                            .border(1.0, tc.border)
                            .corner_radius(Radius::Px(6.0)),
                    )
                    .child(log_scroller);

                log_section.push(log_box);
            }

            items.push(vstack(log_section).gap(Space::Sm).build().with_style(|s| {
                s.width_percent(100.0)
                    .padding(Space::Md)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Px(8.0))
            }));
        }

        let content = vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0).padding(Space::Md));

        scroll_view(content)
            .scroll(&self.right_scroll)
            .key_prefix("distribute-right")
            .build()
    }

    /// Auto-export the current design (preserving user-owned files) and launch
    /// `cargo-ship` on the workspace's background runner.
    fn start_ship(&self, platform: Platform, actions: &DistributeActions) {
        let project = self.project.get_untracked();
        let proj_dir = (actions.project_dir)();

        // 0. Re-verify app icon status before exporting or compiling.
        let loaded_icon = match project
            .ship
            .icon
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let expanded = expand_tilde_path(raw);
                let lookup = expanded.to_string_lossy();
                self.assets
                    .borrow_mut()
                    .load_image(&lookup, proj_dir.as_deref())
            }
            None => ImageAssetStatus::Empty,
        };
        if let Some(msg) = inspect_app_icon(&project, platform, &loaded_icon).blocker_message() {
            self.toasts.show(
                toast(msg).variant(ToastVariant::Error),
                Duration::from_secs(5),
            );
            return;
        }

        // 1. Resolve or prompt for the crate export directory.
        let mut raw_dir = self.export_dir.get_untracked().trim().to_string();
        if raw_dir.is_empty()
            && let Some(resolved) = (actions.resolve_export_dir)()
        {
            raw_dir = resolved;
        }
        if raw_dir.is_empty() {
            let cfg = FileDialogConfig::new().title("Choose Export Crate Directory");
            let Some(chosen) = FileDialog::open_directory(cfg) else {
                return;
            };
            raw_dir = chosen.to_string_lossy().into_owned();
            self.export_dir.set(&raw_dir);
        }
        let dir = expand_tilde_path(&raw_dir);

        // 2. Generate crate sources and validate the design before touching disk.
        let generated = match generate_with_assets(&project, proj_dir.as_deref()) {
            Ok(g) => g,
            Err(err) => {
                self.toasts.show(
                    toast(format!("Cannot export design: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
                return;
            }
        };

        // 3. Guard against writing into an unrelated non-empty directory.
        if needs_overwrite_confirmation(&dir) {
            let confirmed = FileDialog::yes_no(
                "Export into Existing Directory?",
                &format!(
                    "\"{}\" is not empty and does not contain a previous Lumina export.\n\n\
                     Existing Cargo.toml, index.html, .gitignore, and src/app.rs will be \
                     preserved, while src/ui.rs and src/main.rs will be overwritten. Continue?",
                    dir.display()
                ),
            );
            if !confirmed {
                return;
            }
        }

        // 4. Write/refresh the crate on disk and remember the folder on the project.
        if let Err(err) = write_to_dir(&dir, &generated) {
            self.toasts.show(
                toast(format!("Export failed: {err}")).variant(ToastVariant::Error),
                Duration::from_secs(5),
            );
            return;
        }
        // If a prior export wrote relative `../lumina` paths into a folder that
        // is not beside the Lumina checkouts, repair those two dependency paths
        // automatically before launching `cargo-ship`.
        let _ = repair_broken_sibling_paths(&dir);
        // If the project switched from a built-in theme to a custom theme on
        // re-export, enable `lumina-ui`'s `serde` feature in the preserved
        // `Cargo.toml` so `CustomTheme` resolves without clobbering user edits.
        if let Ok(true) = ensure_custom_theme_serde_feature(&dir, &generated) {
            self.toasts.show(
                toast("Enabled lumina-ui serde feature in Cargo.toml for custom theme")
                    .variant(ToastVariant::Info),
                Duration::from_secs(4),
            );
        }
        // Append stub functions for any newly added events missing from a
        // preserved `src/app.rs` so incremental re-shipping compiles cleanly
        // without overwriting user handler code.
        if let Ok(added) = append_missing_handler_stubs(&dir, &generated)
            && !added.is_empty()
        {
            let count = added.len();
            self.toasts.show(
                toast(format!(
                    "Added {count} new handler stub{} to src/app.rs",
                    if count == 1 { "" } else { "s" }
                ))
                .variant(ToastVariant::Info),
                Duration::from_secs(4),
            );
        }
        let dir_str = dir.to_string_lossy().into_owned();
        self.export_dir.set(&dir_str);
        (actions.remember_export_dir)(&dir_str);

        // 5. Read back user-owned Cargo.toml (handles renamed bin/version) and launch.
        let crate_meta = read_exported_crate_meta(&dir);
        let ship_config =
            build_ship_config(&project, crate_meta.as_ref(), platform, proj_dir.as_deref());
        self.log_expanded.set(true);
        self.log_scroll.set(ScrollState::new());

        if let Err(msg) = self.runner.start(ship_config, dir, platform) {
            self.toasts.show(
                toast(msg).variant(ToastVariant::Warning),
                Duration::from_secs(4),
            );
        }
    }
}

// =============================================================================
// UI & Path Helpers
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
fn section_card(
    title: &str,
    mut body: Vec<View>,
    heading: lumina_ui::theme::TextMetrics,
    tc: &ThemeColors,
) -> View {
    let mut children = Vec::with_capacity(body.len() + 1);
    children.push(
        label(title)
            .typography(heading)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build(),
    );
    children.append(&mut body);
    vstack(children).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Md)
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(8.0))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn labeled_input(
    caption: &str,
    input: View,
    small: lumina_ui::theme::TextMetrics,
    tc: &ThemeColors,
) -> View {
    vstack(vec![
        label(caption)
            .typography(small)
            .color(tc.text_secondary)
            .weight(FontWeight::Medium)
            .build(),
        input.with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Px(4.0))
    .build()
    .with_style(|s| s.width_percent(100.0))
}

#[cfg(not(target_arch = "wasm32"))]
fn platform_display_name(platform: Platform) -> &'static str {
    match platform {
        Platform::Macos => "macOS",
        Platform::Linux => "Linux",
        Platform::Windows => "Windows",
        Platform::Web => "Web (WASM)",
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn format_display_label(fmt: &str) -> &'static str {
    match fmt {
        "app" => ".app",
        "dmg" => ".dmg",
        "deb" => ".deb",
        "appimage" => "AppImage",
        "pacman" => "pacman",
        "exe" => "Portable (.exe)",
        "nsis" => "NSIS Setup (.exe)",
        _ => "Package",
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn existing_dir_or_parent(path: &std::path::Path) -> Option<PathBuf> {
    if path.is_dir() {
        Some(path.to_path_buf())
    } else {
        path.parent()
            .filter(|p| p.is_dir())
            .map(std::path::Path::to_path_buf)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn make_state(project: Signal<Project>) -> DistributeViewState {
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let runner = BuildRunner::new();
        let assets = Rc::new(RefCell::new(AssetStore::new()));
        let assets_revision = Signal::new(0u64);
        DistributeViewState::new(project, undo, toasts, runner, assets, assets_revision)
    }

    fn make_actions(project_dir: Option<PathBuf>) -> DistributeActions {
        DistributeActions {
            remember_export_dir: Rc::new(|_| {}),
            resolve_export_dir: Rc::new(|| None),
            project_dir: Rc::new(move || project_dir.clone()),
        }
    }

    fn minimal_png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(24);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn distribute_context_menu_registers_overlay_and_builds_for_all_targets() {
        let project = Signal::new(Project::new("ShipTest"));
        let state = make_state(project);
        let actions = make_actions(None);

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(state.build(&actions));
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let has_ctx = tree
            .query_user_data::<OverlayRegistration>()
            .into_iter()
            .any(|(_, key, reg, _)| {
                key == Some("distribute-workspace")
                    && matches!(reg, OverlayRegistration::ContextMenu(_))
            });
        assert!(
            has_ctx,
            "distribute-workspace must register a ContextMenu overlay"
        );

        for target in [
            DistributeCtxTarget::AppIcon {
                stored: "assets/icon.png".to_string(),
                resolved: Some(PathBuf::from("/tmp/icon.png")),
            },
            DistributeCtxTarget::Artifact(PathBuf::from("/tmp/app.dmg")),
            DistributeCtxTarget::FailedError("linker failed".to_string()),
            DistributeCtxTarget::LogLine("error[E0425]: cannot find value".to_string()),
        ] {
            state.ctx_target.set(Some(target));
            let menu_view = state.build_context_menu_content();
            let mut menu_tree = lumina::ViewTree::new(menu_view).expect("menu tree");
            menu_tree.compute_layout(400.0, 400.0).expect("layout");
        }
    }

    struct CharMeasurer;
    impl lumina::TextMeasurer for CharMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            let char_w = font_size * 0.55;
            let natural_w = text.chars().count() as f32 * char_w;
            match max_width {
                Some(max_w) if max_w > 0.0 && natural_w > max_w => {
                    let lines = (natural_w / max_w).ceil().max(1.0);
                    (max_w, lines * line_height)
                }
                _ => (natural_w, line_height),
            }
        }
    }

    #[test]
    fn app_icon_picker_lays_out_cleanly_and_imports_valid_png_only() {
        let tmp =
            std::env::temp_dir().join(format!("lumina-app-icon-view-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let proj_dir = tmp.join("project");
        let ext_dir = tmp.join("external");
        std::fs::create_dir_all(&proj_dir).expect("proj_dir");
        std::fs::create_dir_all(&ext_dir).expect("ext_dir");

        let png_path = ext_dir.join("brand-icon.png");
        std::fs::write(&png_path, minimal_png_bytes(1024, 1024)).expect("write png");
        let bad_path = ext_dir.join("not-a-png.png");
        std::fs::write(&bad_path, b"not actually a png").expect("write bad file");

        let project = Signal::new(Project::new("IconPickerTest"));
        let state = make_state(project.clone());
        let actions = make_actions(Some(proj_dir.clone()));

        // Initial unset state: 64x64 preview well + Choose PNG button, no Clear button.
        let unset_root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(state.build(&actions));
        let mut unset_tree = lumina::ViewTree::new(unset_root).expect("unset tree");
        unset_tree
            .compute_layout_with_text(1280.0, 800.0, &mut CharMeasurer)
            .expect("layout");
        let preview_id = unset_tree
            .find_view_by_key("dist-app-icon-preview")
            .expect("preview well present");
        let preview_rect = unset_tree.get_bounds(preview_id).expect("preview bounds");
        assert!(
            (preview_rect.width - 64.0).abs() < 0.5 && (preview_rect.height - 64.0).abs() < 0.5,
            "expected 64x64 icon preview well, got {preview_rect:?}"
        );
        let choose_id = unset_tree
            .find_view_by_key("dist-app-icon-choose")
            .expect("choose button present");
        let choose_rect = unset_tree.get_bounds(choose_id).expect("choose bounds");
        assert!(
            choose_rect.width > 40.0 && choose_rect.height >= 20.0,
            "expected non-collapsed choose button, got {choose_rect:?}"
        );
        assert!(
            choose_rect.x >= preview_rect.x + preview_rect.width,
            "choose button ({choose_rect:?}) must not overlap preview well ({preview_rect:?})"
        );
        assert!(
            unset_tree.find_view_by_key("dist-app-icon-clear").is_none(),
            "clear button should be hidden when no icon is set"
        );

        // Non-PNG file is rejected cleanly without mutating project or copying into assets/.
        assert!(!state.set_app_icon_from_path(&bad_path, Some(&proj_dir)));
        assert!(project.get_untracked().ship.icon.is_none());
        assert!(!proj_dir.join("assets/not-a-png.png").exists());

        // Valid PNG imports into <project_dir>/assets/ and reveals the Clear button.
        assert!(state.set_app_icon_from_path(&png_path, Some(&proj_dir)));
        assert_eq!(
            project.get_untracked().ship.icon.as_deref(),
            Some("assets/brand-icon.png")
        );
        assert!(proj_dir.join("assets/brand-icon.png").is_file());

        let ready_root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(state.build(&actions));
        let mut ready_tree = lumina::ViewTree::new(ready_root).expect("ready tree");
        ready_tree
            .compute_layout_with_text(1280.0, 800.0, &mut CharMeasurer)
            .expect("layout");
        let ready_choose = ready_tree
            .get_bounds(
                ready_tree
                    .find_view_by_key("dist-app-icon-choose")
                    .expect("replace button"),
            )
            .expect("replace bounds");
        let clear_id = ready_tree
            .find_view_by_key("dist-app-icon-clear")
            .expect("clear button visible once icon is set");
        let clear_rect = ready_tree.get_bounds(clear_id).expect("clear bounds");
        assert!(
            clear_rect.width > 20.0 && clear_rect.height >= 20.0,
            "expected non-collapsed clear button, got {clear_rect:?}"
        );
        assert!(
            clear_rect.x >= ready_choose.x + ready_choose.width,
            "clear button ({clear_rect:?}) must not overlap replace button ({ready_choose:?})"
        );

        // Clear removes the icon cleanly.
        state.clear_app_icon();
        assert!(project.get_untracked().ship.icon.is_none());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn distribute_build_log_pins_to_bottom_unpins_on_scroll_up_and_repins() {
        use cargo_ship::pipeline::PipelineEvent;

        let project = Signal::new(Project::new("LogPinTest"));
        let state = make_state(project);
        let actions = make_actions(None);

        let layout_view = |state: &DistributeViewState| {
            let root = View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(state.build(&actions));
            let mut tree = lumina::ViewTree::new(root).expect("view tree");
            tree.compute_layout_with_text(1280.0, 800.0, &mut CharMeasurer)
                .expect("layout");
            lumina_ui::scroll_registry::drive_bounds(&tree);
            tree
        };

        // Stream enough lines to overflow the 320px build log viewport.
        for i in 0..40 {
            state.runner.apply_event(PipelineEvent::Output {
                line: format!("Compiling crate_{i:03} v0.1.0"),
                is_stderr: true,
            });
        }
        let _tree = layout_view(&state);
        let first = state.log_scroll.get_untracked();
        let first_max = (first.content_height() - first.viewport_height()).max(0.0);
        assert!(
            first_max > 100.0,
            "expected overflowing build log, got content={} viewport={}",
            first.content_height(),
            first.viewport_height()
        );
        assert!(
            (first.offset() - first_max).abs() < 0.5,
            "build log should pin to bottom ({first_max}), got {}",
            first.offset()
        );

        // Additional lines keep the viewport pinned to the new bottom.
        for i in 40..65 {
            state.runner.apply_event(PipelineEvent::Output {
                line: format!("Compiling crate_{i:03} v0.1.0"),
                is_stderr: true,
            });
        }
        let _tree = layout_view(&state);
        let second = state.log_scroll.get_untracked();
        let second_max = (second.content_height() - second.viewport_height()).max(0.0);
        assert!(second_max > first_max + 50.0);
        assert!(
            (second.offset() - second_max).abs() < 0.5,
            "streaming lines should keep build log pinned at {second_max}, got {}",
            second.offset()
        );

        // Scrolling up unpins so earlier lines remain in view while output streams.
        let read_pos = (second_max * 0.35).floor();
        state.log_scroll.update(|s| s.scroll_to(read_pos, false));
        for i in 65..85 {
            state.runner.apply_event(PipelineEvent::Output {
                line: format!("Compiling crate_{i:03} v0.1.0"),
                is_stderr: true,
            });
        }
        let _tree = layout_view(&state);
        let unpinned = state.log_scroll.get_untracked();
        let third_max = (unpinned.content_height() - unpinned.viewport_height()).max(0.0);
        assert!(third_max > second_max + 50.0);
        assert!(
            (unpinned.offset() - read_pos).abs() < 0.5,
            "scrolling up must unpin build log at {read_pos}, got {}",
            unpinned.offset()
        );

        // Scrolling back down to the bottom re-engages pinning for subsequent lines.
        state.log_scroll.update(|s| s.scroll_to(third_max, false));
        for i in 85..105 {
            state.runner.apply_event(PipelineEvent::Output {
                line: format!("Compiling crate_{i:03} v0.1.0"),
                is_stderr: true,
            });
        }
        let _tree = layout_view(&state);
        let repinned = state.log_scroll.get_untracked();
        let fourth_max = (repinned.content_height() - repinned.viewport_height()).max(0.0);
        assert!(fourth_max > third_max + 50.0);
        assert!(
            (repinned.offset() - fourth_max).abs() < 0.5,
            "returning to bottom should re-pin build log at {fourth_max}, got {}",
            repinned.offset()
        );
    }
}
