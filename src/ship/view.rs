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

use lumina::{AlignItems, FontWeight, Signal, Style, View, clone};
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
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::theme::ThemeColors;
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, ToastHost};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::widgets::{
    ControlSize, IconSource, MenuEntry, ScrollState, TextFieldState, icon, image_bytes, menu,
    menu_item, scroll_view, split_view, with_control_size,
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
    crate_slug, ensure_required_lumina_ui_features, generate_with_assets,
    needs_overwrite_confirmation, repair_broken_sibling_paths, sync_app_rs_scaffolding,
    write_to_dir,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::ship::config::{
    AppIconStatus, LINUX_CATEGORIES, available_formats_for, build_ship_config, default_identifier,
    default_identifier_with_prefix, expand_tilde_path, icon_output_summary, inspect_app_icon,
    read_exported_crate_meta, resolve_icon_path, selected_formats, validate_identifier,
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
    macos_api_key_id: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    macos_api_issuer: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    windows_thumbprint: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    windows_timestamp_url: TextFieldState,
    #[cfg(not(target_arch = "wasm32"))]
    universal_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    macos_background_app_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    linux_desktop_toggle: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    linux_cat: widgets::SelectState,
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
    #[cfg(not(target_arch = "wasm32"))]
    default_bundle_prefix: Option<Rc<dyn Fn() -> String>>,
    #[cfg(not(target_arch = "wasm32"))]
    default_ship_fields: Option<Rc<dyn Fn() -> DistributeSigningDefaults>>,
    #[cfg(target_arch = "wasm32")]
    _wasm: (),
}

/// User-level defaults from Preferences → Developer seeded into empty Distribute
/// signing/author fields for new projects.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Default)]
pub struct DistributeSigningDefaults {
    pub author: String,
    pub macos_signing_identity: String,
    pub macos_apple_id: String,
    pub macos_team_id: String,
    pub macos_api_key_id: String,
    pub macos_api_issuer: String,
    pub windows_timestamp_url: String,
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
            macos_api_key_id: TextFieldState::new(""),
            macos_api_issuer: TextFieldState::new(""),
            windows_thumbprint: TextFieldState::new(""),
            windows_timestamp_url: TextFieldState::new(""),
            universal_toggle: Signal::new(false),
            macos_background_app_toggle: Signal::new(false),
            linux_desktop_toggle: Signal::new(true),
            linux_cat: widgets::SelectState::new(Some(0)),
            web_optimize_toggle: Signal::new(true),
            web_sw_toggle: Signal::new(false),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
            default_bundle_prefix: None,
            default_ship_fields: None,
        };
        state.sync_fields_from_project(None);
        state
    }

    /// Connects Distribute to the user's configured default reverse-DNS bundle ID prefix.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_bundle_prefix(mut self, f: impl Fn() -> String + 'static) -> Self {
        self.default_bundle_prefix = Some(Rc::new(f));
        self.sync_fields_from_project(None);
        self
    }

    /// Connects Distribute to user-level author & code-signing defaults from Preferences.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_signing_defaults(
        mut self,
        f: impl Fn() -> DistributeSigningDefaults + 'static,
    ) -> Self {
        self.default_ship_fields = Some(Rc::new(f));
        self.sync_fields_from_project(None);
        self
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
                self.toasts
                    .error(format!("Could not read icon file: {err}"));
                return false;
            }
        };
        if parse_png_dimensions(&raw).is_none() {
            self.toasts.error(
                "App icon must be a valid PNG file (1024\u{00D7}1024 square PNG recommended).",
            );
            return false;
        }
        let stored = match import_image_into_project(path, project_dir) {
            Ok(rel) => rel,
            Err(err) => {
                self.toasts.error(err);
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
            self.toasts.success(format!("Set app icon to {filename}"));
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

        let view = self.clone();
        let proj_dir_owned = project_dir.map(Path::to_path_buf);
        FileDialog::present_open_file(cfg, move |picked| {
            if let Some(picked) = picked {
                view.set_app_icon_from_path(&picked, proj_dir_owned.as_deref());
            }
        });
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

    /// Returns a copy of `proj` with empty author / signing / notarization fields
    /// filled from Preferences → Developer defaults so both Dry Run and Ship use
    /// the exact values shown in the Distribute inputs.
    #[cfg(not(target_arch = "wasm32"))]
    fn project_with_signing_defaults(&self, proj: &Project) -> Project {
        let mut effective = proj.clone();
        let Some(defaults) = self.default_ship_fields.as_ref().map(|f| f()) else {
            return effective;
        };
        let fill = |slot: &mut Option<String>, fallback: &str| {
            let empty = slot.as_deref().is_none_or(|s| s.trim().is_empty());
            let fb = fallback.trim();
            if empty && !fb.is_empty() {
                *slot = Some(fb.to_string());
            }
        };
        if effective.metadata.authors.is_empty() && !defaults.author.trim().is_empty() {
            effective.metadata.authors = defaults
                .author
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
        fill(
            &mut effective.ship.macos_signing_identity,
            &defaults.macos_signing_identity,
        );
        fill(&mut effective.ship.macos_apple_id, &defaults.macos_apple_id);
        fill(&mut effective.ship.macos_team_id, &defaults.macos_team_id);
        fill(
            &mut effective.ship.macos_api_key_id,
            &defaults.macos_api_key_id,
        );
        fill(
            &mut effective.ship.macos_api_issuer,
            &defaults.macos_api_issuer,
        );
        fill(
            &mut effective.ship.windows_timestamp_url,
            &defaults.windows_timestamp_url,
        );
        effective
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

        self.app_name.sync(&proj.metadata.name);
        self.app_version.sync(&proj.metadata.app_version);
        let slug = crate_slug(&proj.metadata.name);
        let id = proj.ship.identifier.clone().unwrap_or_else(|| {
            if let Some(ref get_prefix) = self.default_bundle_prefix {
                default_identifier_with_prefix(&get_prefix(), &slug)
            } else {
                default_identifier(&slug)
            }
        });
        self.bundle_id.sync(&id);
        let defaults = self
            .default_ship_fields
            .as_ref()
            .map(|f| f())
            .unwrap_or_default();
        self.app_description.sync(&proj.metadata.description);
        let authors_str = if proj.metadata.authors.is_empty() {
            defaults.author
        } else {
            proj.metadata.authors.join(", ")
        };
        self.app_authors.sync(&authors_str);
        self.macos_signing_identity.sync(
            proj.ship
                .macos_signing_identity
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.macos_signing_identity.as_str()),
        );
        self.macos_apple_id.sync(
            proj.ship
                .macos_apple_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.macos_apple_id.as_str()),
        );
        self.macos_team_id.sync(
            proj.ship
                .macos_team_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.macos_team_id.as_str()),
        );
        self.macos_api_key_id.sync(
            proj.ship
                .macos_api_key_id
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.macos_api_key_id.as_str()),
        );
        self.macos_api_issuer.sync(
            proj.ship
                .macos_api_issuer
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.macos_api_issuer.as_str()),
        );
        self.windows_thumbprint.sync(
            proj.ship
                .windows_certificate_thumbprint
                .as_deref()
                .unwrap_or(""),
        );
        self.windows_timestamp_url.sync(
            proj.ship
                .windows_timestamp_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(defaults.windows_timestamp_url.as_str()),
        );
        self.universal_toggle.set(proj.ship.universal_binary);
        self.macos_background_app_toggle
            .set(proj.ship.macos_background_app);
        self.linux_desktop_toggle.set(proj.ship.linux_desktop_entry);
        self.web_optimize_toggle.set(proj.ship.web_optimize);
        self.web_sw_toggle.set(proj.ship.web_service_worker);

        let cat_name = proj.ship.linux_category.as_deref().unwrap_or("Utility");
        let cat_pos = LINUX_CATEGORIES
            .iter()
            .position(|c| c.eq_ignore_ascii_case(cat_name))
            .unwrap_or(0);
        self.linux_cat.sync(Some(cat_pos));
    }

    /// Build the full-width Distribute workspace view.
    #[cfg(target_arch = "wasm32")]
    pub fn build(&self, actions: &DistributeActions) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let title = theme.text_style(TextTier::Heading);

        let card = vstack(vec![
            label("Build & Distribute")
                .typography(title)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
            label(
                "Compiling and packaging native applications runs in the desktop build of Lumina Builder. You can still inspect and copy the generated Rust crate here.",
            ).body().secondary()
            .build(),
            widgets::button("Preview Exported Crate")
                .variant(ButtonVariant::Primary)
                .on_click(clone!([actions.open_export => open_export], move || open_export()))
                .build(),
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
        with_control_size(ControlSize::Small, || self.build_inner(actions))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn build_inner(&self, actions: &DistributeActions) -> View {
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
        let content: Rc<dyn Fn() -> View> =
            Rc::new(clone!([self => st], move || st.build_context_menu_content()));
        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.ctx_visible.clone(),
            self.ctx_position.clone(),
            content,
        ))
    }

    fn copy_text_with_toast(&self, text: &str, success_msg: &str) {
        crate::editor_ui::copy_to_clipboard(text, &self.toasts, success_msg);
    }

    fn build_context_menu_content(&self) -> View {
        let target = self.ctx_target.get_untracked();

        let items: Vec<MenuEntry> = match target {
            Some(DistributeCtxTarget::AppIcon { stored, resolved }) => {
                let exists = resolved.as_deref().is_some_and(Path::exists);
                let copy_path = resolved
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or(stored);
                vec![
                    menu_item("Reveal in File Manager")
                        .disabled(!exists)
                        .action(clone!(
                            [resolved => reveal_path, self.toasts => reveal_toasts],
                            move || {
                                if let Some(ref p) = reveal_path
                                    && let Err(e) = lumina::reveal_in_file_manager(p)
                                {
                                    reveal_toasts.error(format!("Could not reveal icon: {e}"));
                                }
                            }
                        ))
                        .into(),
                    menu_item("Copy Path")
                        .action(clone!([self => st_copy], move || {
                            st_copy.copy_text_with_toast(&copy_path, "Copied app icon path");
                        }))
                        .into(),
                    menu_item("Clear App Icon")
                        .action(clone!([self => st_clear], move || {
                            st_clear.clear_app_icon();
                        }))
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::Artifact(path)) => {
                let copy_path = path.to_string_lossy().into_owned();
                vec![
                    menu_item("Reveal in File Manager")
                        .action(clone!(
                            [path => reveal_path, self.toasts => reveal_toasts],
                            move || {
                                if let Err(e) = lumina::reveal_in_file_manager(&reveal_path) {
                                    reveal_toasts.error(format!("Could not reveal artifact: {e}"));
                                }
                            }
                        ))
                        .into(),
                    menu_item("Copy Path")
                        .action(clone!([self => st_copy], move || {
                            st_copy.copy_text_with_toast(&copy_path, "Copied artifact path");
                        }))
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::FailedError(err)) => {
                let has_log = !self.runner.log_snapshot().is_empty();
                vec![
                    menu_item("Copy Error")
                        .action(clone!([self => st_err], move || {
                            st_err.copy_text_with_toast(&err, "Copied build error");
                        }))
                        .into(),
                    menu_item("Copy Full Log")
                        .disabled(!has_log)
                        .action(clone!([self => st_log], move || {
                            let full = st_log.runner.log_as_text();
                            st_log.copy_text_with_toast(&full, "Copied build log");
                        }))
                        .into(),
                ]
            }
            Some(DistributeCtxTarget::LogLine(line)) => {
                vec![
                    menu_item("Copy Line")
                        .action(clone!([self => st_line], move || {
                            st_line.copy_text_with_toast(&line, "Copied log line");
                        }))
                        .into(),
                    menu_item("Copy Full Log")
                        .action(clone!([self => st_log], move || {
                            let full = st_log.runner.log_as_text();
                            st_log.copy_text_with_toast(&full, "Copied build log");
                        }))
                        .into(),
                ]
            }
            None => vec![menu_item("No Actions").disabled(true).into()],
        };

        menu(items).close_signal(&self.ctx_visible).build()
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

        let mut sections: Vec<View> = Vec::new();

        // ── Crate Directory ─────────────────────────────────────────────
        let dir_input = widgets::text_input(&self.export_dir)
            .label("Export Crate Directory")
            .key("distribute-export-dir")
            .placeholder("/path/to/exported-crate")
            .build()
            .flex_fill();

        let browse_btn = widgets::button("Browse\u{2026}")
            .variant(ButtonVariant::Secondary)
            .on_click(clone!(
                [self.export_dir => export_dir, actions.remember_export_dir => remember],
                move || {
                    let mut cfg = FileDialogConfig::new().title("Choose Export Crate Directory");
                    let cur = expand_tilde_path(&export_dir.get_untracked());
                    if let Some(dir) = existing_dir_or_parent(&cur) {
                        cfg = cfg.directory(dir);
                    }
                    FileDialog::present_open_directory(
                        cfg,
                        clone!([export_dir, remember], move |chosen| {
                            if let Some(chosen) = chosen {
                                let text = chosen.to_string_lossy().into_owned();
                                export_dir.set(&text);
                                remember(&text);
                            }
                        }),
                    );
                }
            ))
            .build();

        sections.push(section_card(
            "Export Crate",
            vec![
                hstack(vec![dir_input, browse_btn])
                    .gap(Space::Sm)
                    .build()
                    .fill_width(),
                label(
                    "Clicking Ship updates the generated UI files in this crate while preserving your custom app code and configuration.",
                )
                .caption()
                .tertiary()
                .build(),
            ],
            heading,
            tc,
        ));

        // ── Target Platform ─────────────────────────────────────────────
        let recheck_btn = Tooltip::new("Re-run toolchain and host capability checks")
            .trigger(
                widgets::button("Re-check")
                    .variant(ButtonVariant::Ghost)
                    .on_click(clone!([self => state], move || state.refresh_preflight()))
                    .build(),
            )
            .build()
            .no_shrink();

        let target_header = hstack(vec![
            label("Target Platform")
                .typography(heading)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            recheck_btn,
        ])
        .build()
        .fill_width();

        let theme = ThemeContext::current_theme();
        let focus = theme.focus_ring();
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
                        .body()
                        .color(if buildable { tc.text } else { tc.text_tertiary })
                        .weight(if selected {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Medium
                        })
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                    label(badge_text).caption().color(badge_color).build(),
                ])
                .build()
                .fill_width(),
            ];
            if let Some(reason_text) = reason {
                row_lines.push(label(reason_text).caption().tertiary().build());
            }

            let (sel_bg, sel_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
            let (sel_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
            let bg = if selected { sel_bg } else { tc.background };
            let border_color = if selected { sel_fg } else { tc.border };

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
                .hover_style(if selected {
                    StyleOverride::new().background(sel_hover_bg)
                } else {
                    StyleOverride::new().background_overlay(tc.hover_overlay)
                })
                .role(Role::RadioButton)
                .a11y_checked(selected)
                .focusable(true)
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .label(format!("{name_lbl} target ({badge_text})"))
                .on_click(clone!([self.selected_platform => sel_sig], move || {
                    sel_sig.set(target)
                }));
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

                let chip = label(format_display_label(fmt))
                    .caption()
                    .color(fg)
                    .weight(if is_on {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .build()
                    .key(format!("dist-fmt-{fmt}"))
                    .with_style(move |s| {
                        s.padding_vh(Space::Px(5.0), Space::Px(10.0))
                            .background(bg)
                            .border(1.0, border)
                            .corner_radius(Radius::Px(6.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(tc.hover_on(bg)))
                    .role(Role::Checkbox)
                    .a11y_checked(is_on)
                    .focusable(true)
                    .focused_style(
                        StyleOverride::new()
                            .outline(focus.width, tc.focus_ring)
                            .outline_offset(focus.offset),
                    )
                    .label(format!("Format {}", format_display_label(fmt)))
                    .on_click(clone!([self => st], move || {
                        let unchanged = {
                            let proj = st.project.get_untracked();
                            let current = selected_formats(&proj, platform);
                            current.len() == 1 && current[0].eq_ignore_ascii_case(&fmt_str)
                        };
                        if unchanged {
                            return;
                        }
                        edit::commit(&st.project, &st.undo, &st.toasts, |p| {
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
                        st.refresh_preflight();
                    }));
                chips.push(chip);
            }

            let mut fmt_items = vec![hstack(chips).gap(Space::Sm).build()];

            if platform == Platform::Macos {
                fmt_items.push(
                    widgets::toggle(&self.universal_toggle, "Universal binary (arm64 + x86_64)")
                        .on_change(clone!([self => st], move |enabled| {
                            edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                p.ship.universal_binary = enabled;
                            });
                            st.refresh_preflight();
                        }))
                        .build(),
                );
                fmt_items.push(
                    widgets::toggle(
                        &self.macos_background_app_toggle,
                        "Background app (hide from Dock and app switcher)",
                    )
                    .on_change(clone!([self => st], move |enabled| {
                        edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                            p.ship.macos_background_app = enabled;
                        });
                    }))
                    .build(),
                );
            }

            if platform == Platform::Linux {
                fmt_items.push(
                    widgets::toggle(&self.linux_desktop_toggle, "Generate .desktop menu entry")
                        .on_change(clone!([self => st], move |enabled| {
                            edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                p.ship.linux_desktop_entry = enabled;
                            });
                        }))
                        .build(),
                );

                let cat_select = widgets::select_with_state(LINUX_CATEGORIES, &self.linux_cat)
                    .label("Menu category")
                    .on_change(clone!([self => st], move |idx, lbl| {
                        st.linux_cat.set(Some(idx));
                        let cat = lbl.to_string();
                        edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                            p.ship.linux_category = Some(cat.clone());
                        });
                    }))
                    .build();

                fmt_items.push(
                    hstack(vec![
                        label("Menu category")
                            .caption()
                            .build()
                            .with_style(|s| s.flex_grow(1.0)),
                        cat_select,
                    ])
                    .gap(Space::Sm)
                    .build()
                    .fill_width(),
                );
            }

            sections.push(section_card("Package Formats", fmt_items, heading, tc));
        } else if platform == Platform::Web {
            sections.push(section_card(
                "Web / PWA Options",
                vec![
                    widgets::toggle(&self.web_optimize_toggle, "Optimize WASM with wasm-opt -Oz")
                        .on_change(clone!([self => st], move |enabled| {
                            edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                p.ship.web_optimize = enabled;
                            });
                        }))
                        .build(),
                    widgets::toggle(
                        &self.web_sw_toggle,
                        "Generate offline service worker (sw.js)",
                    )
                    .on_change(clone!([self => st], move |enabled| {
                        edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                            p.ship.web_service_worker = enabled;
                        });
                    }))
                    .build(),
                    label(
                        "Uses exported index.html (Trunk auto-detected) and writes manifest.json + WASM assets into target/ship/web.",
                    ).caption().tertiary()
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
            tc,
        ));

        // ── Identity ────────────────────────────────────────────────────
        let id_value = self.bundle_id.get();
        let id_validation = validate_identifier(&id_value);

        let name_field = labeled_input(
            "App Name",
            widgets::text_input(&self.app_name)
                .label("App Name")
                .key("dist-app-name")
                .placeholder("My App")
                .on_change(clone!([self => st], move |val| {
                    let next = val.to_string();
                    edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                        p.metadata.name = next.clone();
                    });
                }))
                .build(),
        );

        let version_field = labeled_input(
            "Version",
            widgets::text_input(&self.app_version)
                .label("Version")
                .key("dist-app-version")
                .placeholder("0.1.0")
                .on_change(clone!([self => st], move |val| {
                    let next = val.to_string();
                    edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                        p.metadata.app_version = next.clone();
                    });
                }))
                .build(),
        );

        let mut id_children = vec![labeled_input(
            "Bundle Identifier",
            widgets::text_input(&self.bundle_id)
                .label("Bundle Identifier")
                .key("dist-bundle-id")
                .placeholder("com.example.my-app")
                .on_change(clone!([self => st], move |val| {
                    let trimmed = val.trim().to_string();
                    edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                        p.ship.identifier = (!trimmed.is_empty()).then(|| trimmed.clone());
                    });
                }))
                .build(),
        )];
        if let Err(msg) = id_validation {
            id_children.push(label(msg).caption().color(tc.error).build());
        }

        let desc_field = labeled_input(
            "Description",
            widgets::text_input(&self.app_description)
                .label("Description")
                .key("dist-description")
                .placeholder("Short description for installers and metadata")
                .on_change(clone!([self => st], move |val| {
                    let next = val.to_string();
                    edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                        p.metadata.description = next.clone();
                    });
                }))
                .build(),
        );

        let authors_field = labeled_input(
            "Authors (comma-separated)",
            widgets::text_input(&self.app_authors)
                .label("Authors")
                .key("dist-authors")
                .placeholder("Jane Doe, Acme Studio")
                .on_change(clone!([self => st], move |val| {
                    let parsed: Vec<String> = val
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect();
                    edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                        p.metadata.authors = parsed.clone();
                    });
                }))
                .build(),
        );

        let mut identity_items = vec![
            hstack(vec![
                name_field.with_style(|s| s.flex_grow(2.0).min_width(0.0)),
                version_field.flex_fill(),
            ])
            .gap(Space::Sm)
            .build()
            .fill_width(),
        ];
        identity_items.extend(id_children);
        identity_items.push(desc_field);
        identity_items.push(authors_field);

        sections.push(section_card("Identity", identity_items, heading, tc));

        // ── Signing (macOS / Windows only; secrets stay in env vars) ────
        if platform == Platform::Macos {
            let effective_proj = self.project_with_signing_defaults(proj);
            let has_api_key_meta = effective_proj
                .ship
                .macos_api_key_id
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || effective_proj
                    .ship
                    .macos_api_issuer
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
            let missing_api_key_path = has_api_key_meta
                && std::env::var_os("SHIP_APPLE_API_KEY_PATH")
                    .is_none_or(|v| v.to_string_lossy().trim().is_empty());
            let mut macos_sign_items = vec![
                labeled_input(
                    "Signing Identity (optional, \"-\" for ad-hoc)",
                    widgets::text_input(&self.macos_signing_identity)
                        .label("Signing Identity")
                        .key("dist-macos-sign-id")
                        .placeholder("Developer ID Application: Name (TEAMID)")
                        .on_change(clone!([self => st], move |val| {
                            let trimmed = val.trim().to_string();
                            edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                p.ship.macos_signing_identity =
                                    (!trimmed.is_empty()).then(|| trimmed.clone());
                            });
                        }))
                        .build(),
                ),
                hstack(vec![
                    labeled_input(
                        "API Key ID (recommended)",
                        widgets::text_input(&self.macos_api_key_id)
                            .label("API Key ID")
                            .key("dist-macos-api-key-id")
                            .placeholder("ABC123DEF4")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.macos_api_key_id =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    )
                    .flex_fill(),
                    labeled_input(
                        "API Issuer UUID",
                        widgets::text_input(&self.macos_api_issuer)
                            .label("API Issuer UUID")
                            .key("dist-macos-api-issuer")
                            .placeholder("00000000-0000-0000-0000-000000000000")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.macos_api_issuer =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    )
                    .with_style(|s| s.flex_grow(1.8).min_width(0.0)),
                ])
                .gap(Space::Sm)
                .build()
                .fill_width(),
            ];
            if missing_api_key_path {
                macos_sign_items.push(
                    label("Set your App Store Connect API key path in the environment before shipping to complete notarization.")
                        .caption()
                        .color(tc.warning)
                        .wrap()
                        .build()
                        .key("dist-macos-api-key-path-warning"),
                );
            }
            macos_sign_items.push(
                hstack(vec![
                    labeled_input(
                        "Apple ID",
                        widgets::text_input(&self.macos_apple_id)
                            .label("Apple ID")
                            .key("dist-macos-apple-id")
                            .placeholder("you@example.com")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.macos_apple_id =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    )
                    .with_style(|s| s.flex_grow(1.5).min_width(0.0)),
                    labeled_input(
                        "Team ID",
                        widgets::text_input(&self.macos_team_id)
                            .label("Team ID")
                            .key("dist-macos-team-id")
                            .placeholder("TEAMID")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.macos_team_id =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    )
                    .flex_fill(),
                ])
                .gap(Space::Sm)
                .build()
                .fill_width(),
            );
            macos_sign_items.push(
                Tooltip::new("For App Store Connect API Key notarization set SHIP_APPLE_API_KEY_PATH; for Apple ID notarization set SHIP_APPLE_PASSWORD in your environment.")
                    .key("dist-macos-secrets-tip")
                    .trigger(
                        label("Secrets and passwords stay in your OS keychain or environment variables and are never saved to project files.")
                            .caption()
                            .tertiary()
                            .wrap()
                            .build(),
                    )
                    .build(),
            );
            sections.push(section_card(
                "Signing & Notarization (macOS)",
                macos_sign_items,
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
                            .label("Certificate Thumbprint")
                            .key("dist-win-thumbprint")
                            .placeholder("SHA-1 / SHA-256 thumbprint")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.windows_certificate_thumbprint =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    ),
                    labeled_input(
                        "Timestamp Server URL",
                        widgets::text_input(&self.windows_timestamp_url)
                            .label("Timestamp Server URL")
                            .key("dist-win-timestamp")
                            .placeholder("http://timestamp.digicert.com")
                            .on_change(clone!([self => st], move |val| {
                                let trimmed = val.trim().to_string();
                                edit::commit(&st.project, &st.undo, &st.toasts, |p| {
                                    p.ship.windows_timestamp_url =
                                        (!trimmed.is_empty()).then(|| trimmed.clone());
                                });
                            }))
                            .build(),
                    ),
                    label("Certificates and passwords stay outside project files.")
                        .caption()
                        .tertiary()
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
            .on_click(clone!([self => browse_state_preview], move || {
                browse_state_preview.browse_app_icon(browse_dir_preview.as_deref());
            }))
            .child(preview_inner);

        if let Some(stored) = stored_path {
            let stored_owned = stored.to_string();
            let resolved = resolve_icon_path(stored, proj_dir);
            preview_well = preview_well.on_context_menu(clone!(
                [self => st_ctx],
                move |e: &PointerEvent| {
                    st_ctx.ctx_target.set(Some(DistributeCtxTarget::AppIcon {
                        stored: stored_owned.clone(),
                        resolved: resolved.clone(),
                    }));
                    st_ctx.ctx_position.set((e.x, e.y));
                    st_ctx.ctx_visible.set(true);
                    EventResult::Consume
                }
            ));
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
                .body()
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
                .caption()
                .build()
                .no_shrink(),
            );
            if warning.is_none() {
                header_row.push(
                    label("Ready")
                        .caption()
                        .color(tc.success)
                        .weight(FontWeight::Medium)
                        .build()
                        .no_shrink(),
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
        let browse_dir = proj_dir.map(Path::to_path_buf);
        let mut btn_row: Vec<View> = vec![
            widgets::button(choose_label)
                .key("dist-app-icon-choose")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => browse_state], move || {
                    browse_state.browse_app_icon(browse_dir.as_deref());
                }))
                .build(),
        ];
        if stored_path.is_some() {
            btn_row.push(
                widgets::button("Clear")
                    .key("dist-app-icon-clear")
                    .variant(ButtonVariant::Ghost)
                    .on_click(clone!([self => clear_state], move || {
                        clear_state.clear_app_icon()
                    }))
                    .build(),
            );
        }

        let sub_label = label(&sub_text)
            .caption()
            .color(sub_color)
            .truncate()
            .selectable(true)
            .build()
            .with_style(|s| s.width_percent(100.0).min_width(0.0));
        let sub_view = if stored_path.is_some() {
            Tooltip::new(sub_text)
                .key("dist-app-icon-path-tip")
                .trigger(sub_label)
                .build()
                .fill_width()
        } else {
            sub_label
        };

        let details = vstack(vec![
            hstack(header_row)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
            sub_view,
            hstack(btn_row).gap(Space::Xs).build(),
        ])
        .gap(Space::Xs)
        .build()
        .flex_fill();

        let top_row = hstack(vec![preview_well, details])
            .gap(Space::Md)
            .build()
            .fill_width();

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
                label(footer_text).caption().color(footer_color).build(),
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
                .on_click(clone!([self.runner => runner], move || runner.cancel()))
                .build(),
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
                    btn = btn.on_click(clone!([self => state, actions], move || {
                        state.start_ship(platform, &actions)
                    }));
                }
                let tip = if !is_buildable {
                    reports
                        .iter()
                        .find(|r| r.platform == platform)
                        .and_then(PreflightReport::summary_reason)
                        .unwrap_or_else(|| "Selected target is unavailable on this host.".into())
                } else if !id_valid {
                    "Enter a valid reverse-DNS Bundle Identifier (e.g. com.acme.myapp) first."
                        .to_string()
                } else if let Some(icon_err) = icon_status.blocker_message() {
                    icon_err.to_string()
                } else {
                    format!(
                        "Export updated Rust sources and package for {}",
                        platform_display_name(platform)
                    )
                };
                Tooltip::new(tip)
                    .key("ship-primary-action")
                    .trigger(btn)
                    .build()
                    .no_shrink()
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
                label(&subtitle)
                    .caption()
                    .color(subtitle_color)
                    .truncate()
                    .build()
                    .with_style(|s| s.min_width(0.0)),
            ])
            .gap(Space::Px(2.0))
            .build()
            .flex_fill(),
            action_btn,
        ])
        .gap(Space::Md)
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
                let effective_proj = self.project_with_signing_defaults(proj);
                let preview_cfg = build_ship_config(&effective_proj, None, platform, proj_dir);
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
                                .caption()
                                .tertiary()
                                .build()
                                .with_style(|s| s.width(20.0).flex_shrink(0.0)),
                            label(step.stage.to_string())
                                .body()
                                .weight(FontWeight::Medium)
                                .build()
                                .with_style(|s| s.width(140.0).flex_shrink(0.0)),
                            label(&description)
                                .caption()
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                        ])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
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
                                .body()
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            label(elapsed).caption().build(),
                        ])
                        .build()
                        .fill_width(),
                        widgets::progress_bar(fraction).build(),
                        label(status_line).caption().build(),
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
                                .body()
                                .color(tc.warning)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            label(elapsed).caption().build(),
                        ])
                        .build()
                        .fill_width(),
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
                    .body()
                    .color(tc.success)
                    .weight(FontWeight::SemiBold)
                    .build(),
                ];

                for artifact in outputs {
                    let path_str = artifact.path.to_string_lossy().into_owned();
                    let size_str = format_bytes(artifact.size_bytes);

                    let copy_btn = Tooltip::new("Copy full path to this packaged artifact")
                        .trigger(
                            widgets::button("Copy Path")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!(
                                    [path_str => copy_path, self.toasts => copy_toasts],
                                    move || {
                                        crate::editor_ui::copy_to_clipboard(
                                            copy_path.as_str(),
                                            &copy_toasts,
                                            "Copied artifact path",
                                        );
                                    }
                                ))
                                .build(),
                        )
                        .build()
                        .no_shrink();

                    let reveal_btn = Tooltip::new("Reveal artifact in system file manager")
                        .trigger(
                            widgets::button("Reveal")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!(
                                    [artifact.path => reveal_path, self.toasts => reveal_toasts],
                                    move || {
                                        if let Err(e) = lumina::reveal_in_file_manager(&reveal_path)
                                        {
                                            reveal_toasts
                                                .error(format!("Could not reveal artifact: {e}"));
                                        }
                                    }
                                ))
                                .build(),
                        )
                        .build()
                        .no_shrink();

                    let (fmt_bg, fmt_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
                    let card = vstack(vec![
                        hstack(vec![
                            label(artifact.format.to_uppercase())
                                .caption()
                                .color(fmt_fg)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(move |s| {
                                    s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                                        .background(fmt_bg)
                                        .corner_radius(Radius::Px(4.0))
                                }),
                            label(size_str)
                                .caption()
                                .build()
                                .with_style(|s| s.flex_grow(1.0)),
                            copy_btn,
                            reveal_btn,
                        ])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                        Tooltip::new(&path_str)
                            .key(format!("dist-artifact-path-{}", artifact.format))
                            .trigger(
                                label(&path_str)
                                    .tier(TextTier::Caption)
                                    .truncate()
                                    .selectable(true)
                                    .build()
                                    .with_style(|s| s.width_percent(100.0).min_width(0.0)),
                            )
                            .build()
                            .fill_width(),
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
                    .on_context_menu(clone!(
                        [artifact.path => ctx_path, self => st_ctx],
                        move |e: &PointerEvent| {
                            st_ctx
                                .ctx_target
                                .set(Some(DistributeCtxTarget::Artifact(ctx_path.clone())));
                            st_ctx.ctx_position.set((e.x, e.y));
                            st_ctx.ctx_visible.set(true);
                            EventResult::Consume
                        }
                    ));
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
                items.push(
                    widgets::alert(format!(
                        "Build failed during {stage} ({})",
                        format_elapsed(*elapsed)
                    ))
                    .variant(widgets::AlertVariant::Error)
                    .detail(error)
                    .build()
                    .on_context_menu(clone!(
                        [error => err_ctx, self => st_ctx],
                        move |e: &PointerEvent| {
                            st_ctx
                                .ctx_target
                                .set(Some(DistributeCtxTarget::FailedError(err_ctx.clone())));
                            st_ctx.ctx_position.set((e.x, e.y));
                            st_ctx.ctx_visible.set(true);
                            EventResult::Consume
                        }
                    )),
                );
            }
            BuildState::Cancelled { elapsed, .. } => {
                items.push(
                    widgets::alert(format!(
                        "Build cancelled after {}.",
                        format_elapsed(*elapsed)
                    ))
                    .variant(widgets::AlertVariant::Warning)
                    .build(),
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
                .on_click(clone!([self.log_expanded => sig], move || {
                    sig.update(|v| *v = !*v)
                }))
                .build();

            let copy_log_btn = Tooltip::new("Copy full build log output to clipboard")
                .trigger(
                    widgets::button("Copy Log")
                        .variant(ButtonVariant::Ghost)
                        .on_click(
                            clone!([self.runner => runner, self.toasts => toasts], move || {
                                let text = runner.log_as_text();
                                crate::editor_ui::copy_to_clipboard(
                                    text,
                                    &toasts,
                                    "Copied build log",
                                );
                            }),
                        )
                        .build(),
                )
                .build()
                .no_shrink();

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
                let target_y = (err_idx as f32) * (small.line_height + 2.0);
                log_header_items.push(
                    Tooltip::new("Scroll build log directly to the first error line")
                        .trigger(
                            widgets::button("Jump to Error")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!(
                                    [self.log_scroll => log_scroll_sig, self.log_expanded => exp_sig],
                                    move || {
                                        exp_sig.set(true);
                                        log_scroll_sig.update(|s| s.set_offset(target_y));
                                    }
                                ))
                                .build(),
                        )
                        .build()
                        .no_shrink(),
                );
            }
            log_header_items.push(copy_log_btn);
            log_header_items.push(toggle_btn);

            let log_header = hstack(log_header_items).gap(Space::Xs).build().fill_width();

            let mut log_section = vec![log_header];
            if expanded {
                let line_views: Vec<View> = if log_lines.is_empty() {
                    vec![
                        label("Waiting for build output\u{2026}")
                            .caption()
                            .tertiary()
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
                            label(&line.text)
                                .caption()
                                .monospace()
                                .selectable(true)
                                .color(color)
                                .weight(if line.kind == LogKind::Stage {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                })
                                .build()
                                .on_context_menu(clone!(
                                    [line.text => line_ctx, self => st_ctx],
                                    move |e: &PointerEvent| {
                                        st_ctx.ctx_target.set(Some(DistributeCtxTarget::LogLine(
                                            line_ctx.clone(),
                                        )));
                                        st_ctx.ctx_position.set((e.x, e.y));
                                        st_ctx.ctx_visible.set(true);
                                        EventResult::Consume
                                    }
                                ))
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
            self.toasts.error(msg);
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
            let view = self.clone();
            let actions_owned = actions.clone();
            FileDialog::present_open_directory(cfg, move |chosen| {
                let Some(chosen) = chosen else {
                    return;
                };
                let chosen_str = chosen.to_string_lossy().into_owned();
                view.export_dir.set(&chosen_str);
                view.finish_ship_in_dir(
                    project,
                    proj_dir,
                    platform,
                    expand_tilde_path(&chosen_str),
                    &actions_owned,
                );
            });
            return;
        }
        self.finish_ship_in_dir(
            project,
            proj_dir,
            platform,
            expand_tilde_path(&raw_dir),
            actions,
        );
    }

    fn finish_ship_in_dir(
        &self,
        project: Project,
        proj_dir: Option<PathBuf>,
        platform: Platform,
        dir: PathBuf,
        actions: &DistributeActions,
    ) {
        // 2. Generate crate sources and validate the design before touching disk.
        let generated = match generate_with_assets(&project, proj_dir.as_deref()) {
            Ok(g) => g,
            Err(err) => {
                self.toasts.error(format!("Cannot export design: {err}"));
                return;
            }
        };

        // 3. Guard against writing into an unrelated non-empty directory.
        if needs_overwrite_confirmation(&dir) {
            let msg = format!(
                "\"{}\" is not empty and does not contain a previous Lumina export.\n\n\
                 Existing Cargo.toml, index.html, .gitignore, and src/app.rs will be \
                 preserved, while src/ui.rs and src/main.rs will be overwritten. Continue?",
                dir.display()
            );
            let view = self.clone();
            let actions_owned = actions.clone();
            FileDialog::present_yes_no("Export into Existing Directory?", &msg, move |confirmed| {
                if confirmed {
                    view.finish_ship_confirmed(
                        project,
                        proj_dir,
                        platform,
                        dir,
                        generated,
                        &actions_owned,
                    );
                }
            });
            return;
        }

        self.finish_ship_confirmed(project, proj_dir, platform, dir, generated, actions);
    }

    fn finish_ship_confirmed(
        &self,
        project: Project,
        proj_dir: Option<PathBuf>,
        platform: Platform,
        dir: PathBuf,
        generated: crate::export::GeneratedProject,
        actions: &DistributeActions,
    ) {
        // 4. Write/refresh the crate on disk and remember the folder on the project.
        if let Err(err) = write_to_dir(&dir, &generated) {
            self.toasts.error(format!("Export failed: {err}"));
            return;
        }
        // If a prior export wrote relative `../lumina` paths into a folder that
        // is not beside the Lumina checkouts, repair those two dependency paths
        // automatically before launching `cargo-ship`.
        let _ = repair_broken_sibling_paths(&dir);
        // Enable any newly required `lumina-ui` features (e.g. `serde`, `svg`,
        // `raster-images`, `overlays`, `toast`) in the preserved `Cargo.toml`
        // without clobbering user edits.
        if let Ok(added) = ensure_required_lumina_ui_features(&dir, &generated)
            && !added.is_empty()
        {
            self.toasts.info(format!(
                "Enabled lumina-ui feature{} in Cargo.toml: {}",
                if added.len() == 1 { "" } else { "s" },
                added.join(", ")
            ));
        }
        // Sync missing handlers, untouched stub signatures, and repeater
        // collection scaffolds in a preserved `src/app.rs` so incremental
        // re-shipping compiles cleanly without overwriting user code.
        if let Ok(sync) = sync_app_rs_scaffolding(&dir, &generated)
            && !sync.is_empty()
        {
            let mut parts = Vec::new();
            if !sync.added_handlers.is_empty() {
                let n = sync.added_handlers.len();
                parts.push(format!(
                    "added {n} handler stub{}",
                    if n == 1 { "" } else { "s" }
                ));
            }
            if !sync.updated_handler_stubs.is_empty() {
                let n = sync.updated_handler_stubs.len();
                parts.push(format!(
                    "updated {n} stub signature{}",
                    if n == 1 { "" } else { "s" }
                ));
            }
            if sync.added_setup_hook {
                parts.push("added on_setup hook".to_string());
            }
            if !sync.added_repeaters.is_empty() {
                let n = sync.added_repeaters.len();
                parts.push(format!(
                    "added {n} repeater{}",
                    if n == 1 { "" } else { "s" }
                ));
            }
            self.toasts
                .info(format!("Updated src/app.rs ({})", parts.join(", ")));
        }
        let dir_str = dir.to_string_lossy().into_owned();
        self.export_dir.set(&dir_str);
        (actions.remember_export_dir)(&dir_str);

        // 5. Read back user-owned Cargo.toml (handles renamed bin/version) and launch.
        let crate_meta = read_exported_crate_meta(&dir);
        let effective_project = self.project_with_signing_defaults(&project);
        let ship_config = build_ship_config(
            &effective_project,
            crate_meta.as_ref(),
            platform,
            proj_dir.as_deref(),
        );
        self.log_expanded.set(true);
        self.log_scroll.set(ScrollState::new());

        if let Err(msg) = self.runner.start(ship_config, dir, platform) {
            self.toasts.warning(msg);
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
fn labeled_input(caption: &str, input: View) -> View {
    vstack(vec![
        label(caption).caption().weight(FontWeight::Medium).build(),
        input.fill_width(),
    ])
    .gap(Space::Px(4.0))
    .build()
    .fill_width()
}

#[cfg(not(target_arch = "wasm32"))]
fn platform_display_name(platform: Platform) -> &'static str {
    match platform {
        Platform::Macos => "macOS",
        Platform::Linux => "Linux",
        Platform::Windows => "Windows",
        Platform::Web => "Web (WASM)",
        _ => platform.as_str(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn format_display_label(fmt: &str) -> &'static str {
    match fmt {
        "app" => ".app",
        "dmg" => ".dmg",
        "deb" => ".deb",
        "rpm" => ".rpm",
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

    #[test]
    fn macos_signing_card_with_api_key_and_background_app_lays_out_cleanly() {
        let mut proj = Project::new("MacNotarizeTest");
        proj.ship.macos_signing_identity = Some("-".into());
        proj.ship.macos_api_key_id = Some("KEY1234567".into());
        proj.ship.macos_api_issuer = Some("11111111-2222-3333-4444-555555555555".into());
        proj.ship.macos_background_app = true;

        let project = Signal::new(proj);
        let state = make_state(project);
        state.selected_platform.set(Platform::Macos);
        state.sync_fields_from_project(None);
        let actions = make_actions(None);

        let root = View::new()
            .style(Style::new().size(1280.0, 900.0).column())
            .child(state.build(&actions));
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        let api_key_id = tree
            .find_view_by_key("dist-macos-api-key-id")
            .expect("API Key ID input");
        let api_issuer = tree
            .find_view_by_key("dist-macos-api-issuer")
            .expect("API Issuer input");
        let key_rect = tree.get_bounds(api_key_id).expect("key bounds");
        let issuer_rect = tree.get_bounds(api_issuer).expect("issuer bounds");
        assert!(
            key_rect.width > 40.0 && key_rect.height >= 20.0,
            "API Key ID input collapsed: {key_rect:?}"
        );
        assert!(
            issuer_rect.width > 40.0 && issuer_rect.height >= 20.0,
            "API Issuer input collapsed: {issuer_rect:?}"
        );
        assert!(
            issuer_rect.x >= key_rect.x + key_rect.width,
            "API Issuer ({issuer_rect:?}) must not overlap API Key ID ({key_rect:?})"
        );
        assert!(state.macos_background_app_toggle.get_untracked());

        // Preferences -> Developer signing defaults merge into empty project fields for Dry Run / Ship.
        let empty_proj = Signal::new(Project::new("DefaultsMergeTest"));
        let default_state =
            make_state(empty_proj.clone()).with_signing_defaults(|| DistributeSigningDefaults {
                author: "Acme Studio".into(),
                macos_signing_identity: "-".into(),
                macos_api_key_id: "DEFKEY9876".into(),
                macos_api_issuer: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee".into(),
                ..Default::default()
            });
        let merged = default_state.project_with_signing_defaults(&empty_proj.get_untracked());
        let merged_cfg = build_ship_config(&merged, None, Platform::Macos, None);
        let merged_mac = merged_cfg.macos.expect("merged macos config");
        assert_eq!(merged_cfg.package.authors, vec!["Acme Studio"]);
        assert_eq!(merged_mac.signing_identity.as_deref(), Some("-"));
        assert_eq!(merged_mac.api_key_id.as_deref(), Some("DEFKEY9876"));
        assert_eq!(
            merged_mac.api_issuer.as_deref(),
            Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
        );
    }

    #[test]
    fn linux_format_chips_include_rpm_lay_out_cleanly_and_toggle_on_click() {
        let project = Signal::new(Project::new("LinuxRpmUiTest"));
        let state = make_state(project.clone());
        state.selected_platform.set(Platform::Linux);
        let actions = make_actions(None);

        let root = View::new()
            .style(Style::new().size(1280.0, 900.0).column())
            .child(state.build(&actions));
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        let mut prev_right: Option<f32> = None;
        for fmt in ["deb", "rpm", "appimage", "pacman"] {
            let id = tree
                .find_view_by_key(&format!("dist-fmt-{fmt}"))
                .unwrap_or_else(|| panic!("missing format chip dist-fmt-{fmt}"));
            let rect = tree.get_bounds(id).expect("chip bounds");
            assert!(
                rect.width > 24.0 && rect.height >= 20.0,
                "chip {fmt} collapsed: {rect:?}"
            );
            if let Some(prev) = prev_right {
                assert!(
                    rect.x >= prev - 0.5 || rect.y >= rect.height,
                    "chip {fmt} ({rect:?}) overlapped previous chip (right={prev})"
                );
            }
            prev_right = Some(rect.x + rect.width);
        }

        // Clicking `.rpm` toggles it into `project.ship.formats["linux"]`.
        let rpm_id = tree
            .find_view_by_key("dist-fmt-rpm")
            .expect("rpm format chip");
        let rpm_rect = tree.get_bounds(rpm_id).expect("rpm bounds");
        let cx = rpm_rect.x + rpm_rect.width * 0.5;
        let cy = rpm_rect.y + rpm_rect.height * 0.5;
        let mut ctx = lumina::InteractionContext::new();
        let ev = lumina::PointerEvent::new(cx, cy);
        tree.handle_pointer_event(&mut ctx, ev, lumina::PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, ev, lumina::PointerEventKind::Up);

        let selected = selected_formats(&project.get_untracked(), Platform::Linux);
        assert_eq!(selected, vec!["deb", "rpm"]);
    }
}
