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
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use lumina::{AlignItems, FontWeight, Signal, Style, View};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{
    CursorStyle, EventResult, FileDialog, FileDialogConfig, Overflow, PointerEvent, Role,
    StyleOverride,
};
use lumina_ui::Radius;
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
    MenuEntry, ScrollState, TextFieldState, ToastVariant, menu, menu_item, scroll_view, split_view,
    toast,
};

use crate::description::Project;
use crate::undo::UndoStack;

#[cfg(not(target_arch = "wasm32"))]
use cargo_ship::config::Platform;
#[cfg(not(target_arch = "wasm32"))]
use cargo_ship::pipeline::{PreflightReport, ShipPipeline, preflight_all};

#[cfg(not(target_arch = "wasm32"))]
use crate::edit;
#[cfg(not(target_arch = "wasm32"))]
use crate::export::{
    crate_slug, generate_with_assets, needs_overwrite_confirmation, repair_broken_sibling_paths,
    write_to_dir,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::ship::config::{
    LINUX_CATEGORIES, available_formats_for, build_ship_config, default_identifier,
    read_exported_crate_meta, selected_formats, validate_identifier,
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
    ) -> Self {
        let state = Self {
            project,
            undo,
            toasts,
            runner,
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
        let cfg = build_ship_config(&project, None, Platform::host());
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
        let reports = self.preflight.get();

        let left_pane = self.build_left_pane(&proj, platform, &reports, actions, tc);
        let right_pane =
            self.build_right_pane(&proj, platform, &reports, &build_state, actions, tc);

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
    fn build_left_pane(
        &self,
        proj: &Project,
        platform: Platform,
        reports: &[PreflightReport],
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

            let bg = if selected {
                tc.primary.with_alpha(0.12)
            } else {
                tc.background
            };
            let border_color = if selected { tc.primary } else { tc.border };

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
                    tc.primary.with_alpha(0.16)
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
            for fmt in available_formats {
                let is_on = active_formats.iter().any(|f| f.eq_ignore_ascii_case(fmt));
                let bg = if is_on {
                    tc.primary.with_alpha(0.15)
                } else {
                    tc.background
                };
                let fg = if is_on { tc.primary } else { tc.text_secondary };
                let border = if is_on { tc.primary } else { tc.border };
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

    fn build_right_pane(
        &self,
        proj: &Project,
        platform: Platform,
        reports: &[PreflightReport],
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

        let can_ship = is_buildable && id_valid && !is_active;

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
        } else if raw_dir.trim().is_empty() {
            "Click Ship to choose an export folder and build.".to_string()
        } else {
            format!("Exports & builds in {}", raw_dir.trim())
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
                    .color(tc.text_secondary)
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
        match build_state {
            BuildState::Idle => {
                let preview_cfg = build_ship_config(proj, None, platform);
                let steps = ShipPipeline::new(preview_cfg).dry_run(platform);
                let mut step_views: Vec<View> = Vec::with_capacity(steps.len() + 1);
                for (idx, step) in steps.iter().enumerate() {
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
                            label(&step.description)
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
                        .variant(ButtonVariant::Primary)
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
                    let card = vstack(vec![
                        hstack(vec![
                            label(artifact.format.to_uppercase())
                                .typography(small)
                                .color(tc.primary)
                                .weight(FontWeight::SemiBold)
                                .build()
                                .with_style(|s| {
                                    s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                                        .background(tc.primary.with_alpha(0.12))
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

            let log_header = hstack(vec![
                label(format!("Build Log ({} lines)", log_lines.len()))
                    .typography(heading)
                    .color(tc.text)
                    .weight(FontWeight::SemiBold)
                    .build()
                    .with_style(|s| s.flex_grow(1.0)),
                copy_log_btn,
                toggle_btn,
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0));

            let mut log_section = vec![log_header];
            if expanded {
                let first_err = self.runner.first_error_line();
                let line_views: Vec<View> = if log_lines.is_empty() {
                    vec![
                        label("Waiting for build output\u{2026}")
                            .typography(small)
                            .color(tc.text_tertiary)
                            .build(),
                    ]
                } else {
                    log_lines
                        .iter()
                        .enumerate()
                        .map(|(i, line)| {
                            let color = match line.kind {
                                LogKind::Stage => tc.primary,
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
        let proj_dir = (actions.project_dir)();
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
        let dir_str = dir.to_string_lossy().into_owned();
        self.export_dir.set(&dir_str);
        (actions.remember_export_dir)(&dir_str);

        // 5. Read back user-owned Cargo.toml (handles renamed bin/version) and launch.
        let crate_meta = read_exported_crate_meta(&dir);
        let ship_config = build_ship_config(&project, crate_meta.as_ref(), platform);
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
fn expand_tilde_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if trimmed == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    PathBuf::from(trimmed)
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
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn distribute_context_menu_registers_overlay_and_builds_for_all_targets() {
        let project = Signal::new(Project::new("ShipTest"));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let runner = BuildRunner::new();
        let state = DistributeViewState::new(project, undo, toasts, runner);
        let actions = DistributeActions {
            remember_export_dir: Rc::new(|_| {}),
            resolve_export_dir: Rc::new(|| None),
            project_dir: Rc::new(|| None),
        };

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
}
