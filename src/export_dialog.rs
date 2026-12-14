//! Export to Rust dialog — modal UI for inspecting generated files and writing
//! a standalone, compilable Cargo crate (`Cargo.toml`, `index.html`,
//! `.gitignore`, `src/ui.rs`, `src/main.rs`, and first-export `src/app.rs`) to
//! disk.
//!
//! Opened via File > Export… or Cmd+Shift+E. Uses [`crate::export::generate`]
//! live so validation errors (broken navigation targets, duplicate screen names,
//! unsupported events) surface before anything touches disk, and compares
//! against any existing `.lumina-export-manifest.json` in the crate root so
//! re-exports show exact `src/app.rs` action items without overwriting
//! user-owned files.

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, TextFieldState, dialog_shell, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

use crate::description::Project;
#[cfg(not(target_arch = "wasm32"))]
use crate::export::{
    ExportChange, ExportWriteReport, crate_slug, diff, ensure_custom_theme_serde_feature,
    needs_overwrite_confirmation, read_manifest, write_to_dir,
};
use crate::export::{GeneratedProject, generate_with_assets};

// =============================================================================
// State
// =============================================================================

/// Reactive state for the Export to Rust dialog.
#[derive(Clone)]
pub struct ExportDialogState {
    /// Whether the modal is shown.
    pub visible: Signal<bool>,
    /// Target crate root directory path.
    pub output_dir: TextFieldState,
    /// Active code preview tab (0 = src/ui.rs, 1 = src/app.rs, 2 = src/main.rs,
    /// 3 = Cargo.toml, 4 = index.html, 5 = .gitignore).
    preview_tab: Signal<usize>,
    /// Scroll state for the generated code preview pane.
    code_scroll: Signal<ScrollState>,
    /// Last successful write report (shown inline after clicking Export).
    #[cfg(not(target_arch = "wasm32"))]
    last_report: Signal<Option<ExportWriteReport>>,
    /// Whether the last export enabled `lumina-ui`'s `serde` feature in a
    /// preserved `Cargo.toml` for a custom theme.
    #[cfg(not(target_arch = "wasm32"))]
    last_cargo_serde_added: Signal<bool>,
    /// Last filesystem I/O error, if writing failed.
    #[cfg(not(target_arch = "wasm32"))]
    last_io_error: Signal<Option<String>>,
    /// Whether to save `<crate-slug>.lumina` in the crate folder when exporting
    /// a project that has not yet been saved to disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub save_project_in_crate: Signal<bool>,
    /// Path of the `.lumina` file co-located during the most recent export.
    #[cfg(not(target_arch = "wasm32"))]
    last_saved_project_file: Signal<Option<PathBuf>>,
    /// Design lint summary captured at the time of the most recent export (§1.8).
    #[cfg(not(target_arch = "wasm32"))]
    last_lint_summary: Signal<Option<crate::design_lint::ExportLintSummary>>,
}

impl ExportDialogState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            output_dir: TextFieldState::new(""),
            preview_tab: Signal::new(0),
            code_scroll: Signal::new(ScrollState::new()),
            #[cfg(not(target_arch = "wasm32"))]
            last_report: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            last_cargo_serde_added: Signal::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            last_io_error: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            save_project_in_crate: Signal::new(true),
            #[cfg(not(target_arch = "wasm32"))]
            last_saved_project_file: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            last_lint_summary: Signal::new(None),
        }
    }

    /// Opens the dialog, optionally seeding `output_dir` if it is currently blank.
    pub fn open(&self, default_dir: Option<&str>) {
        if self.output_dir.get_untracked().trim().is_empty()
            && let Some(dir) = default_dir
        {
            self.output_dir.set(dir);
        }
        self.code_scroll.set(ScrollState::new());
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.last_report.set(None);
            self.last_cargo_serde_added.set(false);
            self.last_io_error.set(None);
            self.last_saved_project_file.set(None);
            self.last_lint_summary.set(None);
        }
        self.visible.set(true);
    }

    /// Clears project-specific export state when the workspace loads or creates
    /// a different project so a previous project's path or report never leaks.
    pub fn reset_for_project(&self) {
        self.output_dir.set("");
        self.preview_tab.set(0);
        self.code_scroll.set(ScrollState::new());
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.last_report.set(None);
            self.last_cargo_serde_added.set(false);
            self.last_io_error.set(None);
            self.save_project_in_crate.set(true);
            self.last_saved_project_file.set(None);
            self.last_lint_summary.set(None);
        }
    }
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Build
// =============================================================================

/// Callback invoked after a successful crate export. On desktop it receives
/// `(crate_dir, save_project_in_dir)` and returns the path of the `.lumina`
/// file if co-located into `crate_dir`.
#[cfg(not(target_arch = "wasm32"))]
pub type OnExportedCallback = Rc<dyn Fn(&str, bool) -> Option<PathBuf>>;

/// Callback invoked after a successful crate export on web.
#[cfg(target_arch = "wasm32")]
pub type OnExportedCallback = Rc<dyn Fn(&str)>;

/// Builds the Export to Rust modal overlay. Reads the current project live via
/// `get_project` whenever the modal opens or rebuilds.
pub fn build_export_dialog(
    state: &ExportDialogState,
    get_project: Rc<dyn Fn() -> Project>,
    #[cfg(not(target_arch = "wasm32"))] get_project_dir: Rc<dyn Fn() -> Option<std::path::PathBuf>>,
    on_exported: OnExportedCallback,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    let state = state.clone();
    Modal::new(&state.visible)
        .key("export-modal")
        .content(move || {
            let project = get_project();
            #[cfg(not(target_arch = "wasm32"))]
            let project_dir = get_project_dir();
            build_dialog(
                &state,
                &project,
                #[cfg(not(target_arch = "wasm32"))]
                project_dir.as_deref(),
                Rc::clone(&on_exported),
                Rc::clone(&on_open_lint),
            )
        })
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

fn build_dialog(
    state: &ExportDialogState,
    project: &Project,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] on_exported: OnExportedCallback,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let generation = generate_with_assets(
        project,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    );
    let lint_report = crate::design_lint::evaluate_project(project, None);
    let has_lint_errors = lint_report.has_blocking_errors();

    let summary_text = match &generation {
        Ok(gen_proj) => {
            let s = gen_proj.manifest.screens.len();
            let e = gen_proj.manifest.events.len();
            let a = gen_proj.assets.len();
            let asset_part = if a > 0 {
                format!("  \u{00B7}  {a} asset{}", if a == 1 { "" } else { "s" })
            } else {
                String::new()
            };
            format!(
                "{}  \u{00B7}  crate {}  \u{00B7}  {} screen{}  \u{00B7}  {} event handler{}{}",
                project.metadata.name,
                gen_proj.crate_name,
                s,
                if s == 1 { "" } else { "s" },
                e,
                if e == 1 { "" } else { "s" },
                asset_part,
            )
        }
        Err(_) => format!(
            "{}  \u{00B7}  fix export errors before writing crate",
            project.metadata.name
        ),
    };

    // ── Body ────────────────────────────────────────────────────────────
    let mut body_items: Vec<View> = Vec::new();

    // Target crate root directory selector (desktop only)
    #[cfg(not(target_arch = "wasm32"))]
    let raw_dir = state.output_dir.get();
    #[cfg(not(target_arch = "wasm32"))]
    let target_dir = expand_tilde_path(&raw_dir);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir_label = label("Crate directory")
            .typography(small)
            .color(tc.text_secondary)
            .weight(FontWeight::Medium)
            .build();

        let dir_input = widgets::text_input(&state.output_dir)
            .key("export-output-dir")
            .placeholder("/path/to/my-app")
            .on_change({
                let report = state.last_report.clone();
                let err = state.last_io_error.clone();
                let saved = state.last_saved_project_file.clone();
                move |_| {
                    report.set(None);
                    err.set(None);
                    saved.set(None);
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let browse_btn = widgets::button("Browse\u{2026}")
            .variant(ButtonVariant::Secondary)
            .build()
            .on_click({
                let output_dir = state.output_dir.clone();
                let report = state.last_report.clone();
                let err = state.last_io_error.clone();
                let saved = state.last_saved_project_file.clone();
                move || {
                    let mut config = FileDialogConfig::new().title("Choose Export Crate Directory");
                    let cur = expand_tilde_path(&output_dir.get_untracked());
                    if let Some(existing) = existing_dir_or_parent(&cur) {
                        config = config.directory(existing);
                    }
                    if let Some(chosen) = FileDialog::open_directory(config) {
                        output_dir.set(&chosen.to_string_lossy());
                        report.set(None);
                        err.set(None);
                        saved.set(None);
                    }
                }
            });

        let dir_row = hstack(vec![dir_input, browse_btn])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0));

        let dir_footer = if project_dir.is_none() {
            let slug = generation
                .as_ref()
                .map(|g| g.crate_name.clone())
                .unwrap_or_else(|_| crate_slug(&project.metadata.name));
            let save_sig = state.save_project_in_crate.clone();
            widgets::checkbox(
                state.save_project_in_crate.get(),
                format!("Save {slug}.lumina in crate folder so you can reopen & re-export"),
            )
            .build()
            .key("export-save-project-checkbox")
            .on_click(move || save_sig.update(|v| *v = !*v))
        } else {
            label(
                "Writes Cargo.toml, index.html, .gitignore, and src/. Resolves local lumina and lumina-ui paths automatically.",
            )
            .typography(small)
            .color(tc.text_tertiary)
            .build()
        };

        body_items.push(
            vstack(vec![dir_label, dir_row, dir_footer])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_shrink(0.0)),
        );
    }

    match &generation {
        Err(err) => {
            let err_title = label("Cannot export this project yet")
                .typography(body)
                .color(tc.error)
                .weight(FontWeight::SemiBold)
                .build();
            let err_msg = label(err.to_string())
                .typography(small)
                .color(tc.text)
                .build();
            body_items.push(
                vstack(vec![err_title, err_msg])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Px(12.0))
                            .background(tc.error.with_alpha(0.10))
                            .border(1.0, tc.error.with_alpha(0.45))
                            .corner_radius(Radius::Px(6.0))
                    })
                    .key("export-error-banner"),
            );
        }
        Ok(generated) => {
            // Appearance mode summary + inactive toggle warning (if any)
            let appearance_row = hstack(vec![
                label("Appearance")
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build()
                    .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                label(project.appearance_summary())
                    .typography(small)
                    .color(tc.text)
                    .weight(FontWeight::Medium)
                    .build(),
            ])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));
            body_items.push(appearance_row);

            // Unified Design Lint Export Gate (§1.8): errors block export,
            // warnings inform without blocking.
            body_items.push(build_lint_gate_card(
                &lint_report,
                &state.visible,
                Rc::clone(&on_open_lint),
                tc,
                small,
            ));

            // File plan pills + preflight re-export diff (desktop)
            #[cfg(not(target_arch = "wasm32"))]
            {
                let has_dir = !raw_dir.trim().is_empty();
                let exists = |rel: &str| has_dir && target_dir.join(rel).exists();

                let mut gen_pills = vec![
                    label("Generated")
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build()
                        .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                    file_status_pill(
                        "src/ui.rs",
                        if exists("src/ui.rs") {
                            "Overwrite"
                        } else {
                            "Create"
                        },
                        false,
                        tc,
                        small,
                    ),
                    file_status_pill(
                        "src/main.rs",
                        if exists("src/main.rs") {
                            "Overwrite"
                        } else {
                            "Create"
                        },
                        false,
                        tc,
                        small,
                    ),
                ];
                if let Some((rel, _)) = &generated.theme_file {
                    gen_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                        small,
                    ));
                }
                if let Some((rel, _)) = &generated.dark_theme_file {
                    gen_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                        small,
                    ));
                }
                let gen_row = hstack(gen_pills)
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

                let mut owned_pills = vec![
                    label("User-owned")
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build()
                        .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                    file_status_pill(
                        "src/app.rs",
                        if exists("src/app.rs") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("src/app.rs"),
                        tc,
                        small,
                    ),
                ];
                if generated.slots_rs.is_some() {
                    owned_pills.push(file_status_pill(
                        "src/slots.rs",
                        if exists("src/slots.rs") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("src/slots.rs"),
                        tc,
                        small,
                    ));
                }
                owned_pills.extend([
                    file_status_pill(
                        "Cargo.toml",
                        if exists("Cargo.toml") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("Cargo.toml"),
                        tc,
                        small,
                    ),
                    file_status_pill(
                        "index.html",
                        if exists("index.html") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("index.html"),
                        tc,
                        small,
                    ),
                    file_status_pill(
                        ".gitignore",
                        if exists(".gitignore") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists(".gitignore"),
                        tc,
                        small,
                    ),
                ]);
                let owned_row = hstack(owned_pills)
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

                body_items.push(
                    vstack(vec![gen_row, owned_row])
                        .gap(Space::Xs)
                        .build()
                        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
                        .key("export-file-plan"),
                );

                // Show either the post-export report banner or preflight diff
                if let Some(io_err) = state.last_io_error.get() {
                    body_items.push(
                        label(format!("Export failed: {io_err}"))
                            .typography(small)
                            .color(tc.error)
                            .build()
                            .with_style(|s| {
                                s.width_percent(100.0)
                                    .padding_vh(Space::Px(8.0), Space::Px(10.0))
                                    .background(tc.error.with_alpha(0.10))
                                    .border(1.0, tc.error.with_alpha(0.45))
                                    .corner_radius(Radius::Px(6.0))
                                    .flex_shrink(0.0)
                            }),
                    );
                } else if let Some(report) = state.last_report.get() {
                    body_items.push(build_report_banner(
                        &report,
                        &generated.crate_name,
                        state.last_cargo_serde_added.get(),
                        state.last_saved_project_file.get().as_deref(),
                        state.last_lint_summary.get().as_ref(),
                        tc,
                        small,
                    ));
                } else if has_dir && let Some(prev) = read_manifest(&target_dir) {
                    let changes = diff(&prev, &generated.manifest);
                    if !changes.is_empty() {
                        body_items.push(build_changes_box(
                            "Changes since last export",
                            &changes,
                            tc,
                            small,
                        ));
                    }
                }
            }

            // Code preview tabs + scrollable source box
            body_items.push(build_code_preview(state, generated, &*theme, small));
        }
    }

    let body_view = vstack(body_items).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .padding_vh(Space::Px(12.0), Space::Px(20.0))
    });

    // ── Footer ──────────────────────────────────────────────────────────
    let foot_note = label(if has_lint_errors {
        "Resolve or suppress blocking Design Lint errors before exporting."
    } else {
        "User-owned files are preserved automatically on re-export."
    })
    .typography(small)
    .color(if has_lint_errors {
        tc.error
    } else {
        tc.text_tertiary
    })
    .build();

    let visible_close = state.visible.clone();
    let base_w = 780.0_f32.min(900.0 / density);
    let base_h = 640.0_f32.min(740.0 / density);

    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut shell = dialog_shell("Export Crate", body_view)
        .subtitle(summary_text)
        .size(base_w, base_h)
        .footer_leading(foot_note)
        .cancel_label("Close")
        .on_cancel(move || visible_close.set(false));

    #[cfg(not(target_arch = "wasm32"))]
    {
        let can_export = generation.is_ok() && !has_lint_errors && !raw_dir.trim().is_empty();
        let btn_label = if state.last_report.get().is_some() {
            "Export Again"
        } else {
            "Export Crate"
        };
        shell = shell.confirm_label(btn_label).confirm_disabled(!can_export);
        if let Ok(generated) = generation
            && can_export
        {
            let output_dir = state.output_dir.clone();
            let last_report = state.last_report.clone();
            let last_cargo_serde_added = state.last_cargo_serde_added.clone();
            let last_io_error = state.last_io_error.clone();
            let last_saved_project_file = state.last_saved_project_file.clone();
            let save_project_in_crate = state.save_project_in_crate.clone();
            let is_unsaved_project = project_dir.is_none();
            let last_lint_summary = state.last_lint_summary.clone();
            let export_lint = lint_report.export_summary();
            shell = shell.on_confirm(move || {
                let dir = expand_tilde_path(&output_dir.get_untracked());
                let save_lumina = is_unsaved_project && save_project_in_crate.get_untracked();
                let lumina_path = dir.join(format!("{}.lumina", generated.crate_name));
                if needs_overwrite_confirmation(&dir) {
                    let confirmed = FileDialog::yes_no(
                        "Export into Existing Directory?",
                        &format!(
                            "\"{}\" is not empty and does not contain a previous Lumina export.\n\n\
                             Existing Cargo.toml, index.html, .gitignore, and src/app.rs will be \
                             preserved, while src/ui.rs, src/main.rs, src/slots.rs, exported theme \
                             files, and referenced assets may be overwritten. Continue?",
                            dir.display()
                        ),
                    );
                    if !confirmed {
                        return;
                    }
                }
                if save_lumina && lumina_path.exists() {
                    let confirmed = FileDialog::yes_no(
                        "Overwrite Existing Project File?",
                        &format!(
                            "\"{}\" already exists.\n\nOverwrite it with the current design?",
                            lumina_path.display()
                        ),
                    );
                    if !confirmed {
                        return;
                    }
                }
                match write_to_dir(&dir, &generated) {
                    Ok(report) => {
                        let serde_added =
                            ensure_custom_theme_serde_feature(&dir, &generated).unwrap_or(false);
                        let saved_project = on_exported(&dir.to_string_lossy(), save_lumina);
                        last_io_error.set(None);
                        last_cargo_serde_added.set(serde_added);
                        last_saved_project_file.set(saved_project);
                        last_lint_summary.set(Some(export_lint.clone()));
                        last_report.set(Some(report));
                    }
                    Err(e) => {
                        last_report.set(None);
                        last_cargo_serde_added.set(false);
                        last_saved_project_file.set(None);
                        last_lint_summary.set(None);
                        last_io_error.set(Some(e.to_string()));
                    }
                }
            });
        }
    }

    shell.build()
}

// =============================================================================
// Helpers
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
fn file_status_pill(
    filename: &str,
    status: &str,
    preserved: bool,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let name_view = label(filename)
        .typography(small)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build();
    let badge_color = if preserved {
        tc.success
    } else {
        tc.text_secondary
    };
    let status_view = label(status).typography(small).color(badge_color).build();
    hstack(vec![name_view, status_view])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(move |s| {
            s.padding_vh(Space::Px(4.0), Space::Px(8.0))
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(6.0))
        })
}

fn build_lint_gate_card(
    report: &crate::design_lint::LintReport,
    modal_visible: &Signal<bool>,
    on_open_lint: Rc<dyn Fn(bool)>,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let errors = report.error_count();
    let warnings = report.warning_count();
    let infos = report.info_count();
    let suppressed = report.suppressed_count();

    if errors == 0 && warnings == 0 {
        let mut msg = format!("\u{2713} {}", report.summary_line());
        if infos > 0 && !msg.contains("hint") {
            msg.push_str(&format!(" ({infos} hints)"));
        }
        return View::new()
            .key("export-lint-gate")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding_vh(Space::Px(6.0), Space::Px(10.0))
                    .background(tc.success.with_alpha(0.08))
                    .border(1.0, tc.success.with_alpha(0.35))
                    .corner_radius(Radius::Px(6.0))
                    .flex_shrink(0.0),
            )
            .child(
                label(&msg)
                    .typography(small)
                    .color(tc.success)
                    .weight(FontWeight::Medium)
                    .build(),
            );
    }

    let is_blocking = errors > 0;
    let tone = if is_blocking { tc.error } else { tc.warning };
    let headline = if is_blocking {
        format!(
            "Export blocked \u{2014} {errors} design lint error{}{}",
            if errors == 1 { "" } else { "s" },
            if warnings > 0 {
                format!(
                    " and {warnings} warning{}",
                    if warnings == 1 { "" } else { "s" }
                )
            } else {
                String::new()
            }
        )
    } else {
        format!(
            "Design Lint: {warnings} warning{} \u{2014} export allowed{}",
            if warnings == 1 { "" } else { "s" },
            if suppressed > 0 {
                format!(" ({suppressed} suppressed)")
            } else {
                String::new()
            }
        )
    };

    let vis = modal_visible.clone();
    let open_btn = widgets::button(if is_blocking {
        "Review Errors"
    } else {
        "Open Design Lint"
    })
    .key("export-lint-review-btn")
    .variant(ButtonVariant::Ghost)
    .size(lumina_ui::widgets::ControlSize::Small)
    .build()
    .on_click(move || {
        vis.set(false);
        on_open_lint(is_blocking);
    });

    let header = hstack(vec![
        label(&headline)
            .typography(small)
            .color(tone)
            .weight(FontWeight::SemiBold)
            .truncate()
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        open_btn,
    ])
    .gap(Space::Sm)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    // Keep non-blocking warnings to a single compact bar so the code preview
    // keeps plenty of room; show up to 2 blocking error lines when export is
    // gated so the user can see why without opening the lint drawer first.
    if !is_blocking {
        return View::new()
            .key("export-lint-gate")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding_vh(Space::Px(4.0), Space::Px(10.0))
                    .background(tone.with_alpha(0.10))
                    .border(1.0, tone.with_alpha(0.45))
                    .corner_radius(Radius::Px(6.0))
                    .flex_shrink(0.0),
            )
            .child(header);
    }

    let mut rows = vec![header];
    let listed: Vec<_> = report
        .active_issues()
        .filter(|i| i.severity == crate::design_lint::LintSeverity::Error)
        .collect();
    for issue in listed.iter().take(2) {
        rows.push(
            label(format!(
                "\u{2022} {} \u{2014} {}",
                issue.target.display_location(),
                issue.summary
            ))
            .typography(small)
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.width_percent(100.0).min_width(0.0)),
        );
    }
    if listed.len() > 2 {
        rows.push(
            label(format!("\u{2026} and {} more", listed.len() - 2))
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .key("export-lint-gate")
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(6.0), Space::Px(10.0))
                .background(tone.with_alpha(0.10))
                .border(1.0, tone.with_alpha(0.45))
                .corner_radius(Radius::Px(6.0))
                .flex_shrink(0.0)
        })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_report_banner(
    report: &ExportWriteReport,
    crate_name: &str,
    cargo_serde_added: bool,
    saved_project_file: Option<&std::path::Path>,
    lint_summary: Option<&crate::design_lint::ExportLintSummary>,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let headline = if report.is_reexport {
        format!(
            "Re-exported crate `{crate_name}` to {}",
            report.output_dir.display()
        )
    } else {
        format!(
            "Exported crate `{crate_name}` to {}",
            report.output_dir.display()
        )
    };
    let written = report.written_paths();
    let preserved = report.preserved_paths();
    let detail = if preserved.is_empty() {
        format!(
            "Created {}  \u{00B7}  run `cargo run` in that folder to launch.",
            written.join(", ")
        )
    } else {
        format!(
            "Written: {}  \u{00B7}  Preserved: {}",
            written.join(", "),
            preserved.join(", ")
        )
    };
    let mut rows = vec![
        label(&headline)
            .typography(small)
            .color(tc.success)
            .weight(FontWeight::SemiBold)
            .build(),
        label(&detail)
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ];
    if let Some(lumina_path) = saved_project_file {
        let name = lumina_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project.lumina");
        rows.push(
            label(format!(
                "\u{2022} Saved design file {name} in crate folder — reopen this folder or file in Builder anytime."
            ))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        );
    }
    if cargo_serde_added {
        rows.push(
            label("\u{2022} Enabled lumina-ui `serde` feature in Cargo.toml for custom theme.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    }
    if let Some(ls) = lint_summary {
        let lint_line = if ls.errors == 0 && ls.warnings == 0 {
            format!(
                "\u{2022} Design Lint: Passed ({} hint{}, {} suppressed)",
                ls.info,
                if ls.info == 1 { "" } else { "s" },
                ls.suppressed
            )
        } else {
            format!(
                "\u{2022} Design Lint: {} warning{}, {} hint{}, {} suppressed",
                ls.warnings,
                if ls.warnings == 1 { "" } else { "s" },
                ls.info,
                if ls.info == 1 { "" } else { "s" },
                ls.suppressed
            )
        };
        rows.push(
            label(&lint_line)
                .typography(small)
                .color(if ls.warnings > 0 {
                    tc.warning
                } else {
                    tc.text_secondary
                })
                .build(),
        );
    }
    for change in report.changes.iter().take(2) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        rows.push(
            label(format!("\u{2022} {}", change.message()))
                .typography(small)
                .color(color)
                .truncate()
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
        );
    }
    if report.changes.len() > 2 {
        rows.push(
            label(format!("… and {} more changes", report.changes.len() - 2))
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }
    vstack(rows).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(10.0))
            .background(tc.success.with_alpha(0.08))
            .border(1.0, tc.success.with_alpha(0.40))
            .corner_radius(Radius::Px(6.0))
            .flex_shrink(0.0)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_changes_box(
    title: &str,
    changes: &[ExportChange],
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let mut rows = vec![
        label(title)
            .typography(small)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build(),
    ];
    // Show actionable `app.rs` items before informational ones so key
    // reminders (new events, `UiState` seam) are never truncated off.
    let mut ordered: Vec<&ExportChange> = changes.iter().collect();
    ordered.sort_by_key(|c| !c.needs_action());
    for change in ordered.iter().take(2) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        rows.push(
            label(format!("\u{2022} {}", change.message()))
                .typography(small)
                .color(color)
                .truncate()
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
        );
    }
    if changes.len() > 2 {
        rows.push(
            label(format!("… and {} more changes", changes.len() - 2))
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }
    vstack(rows).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(10.0))
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
            .flex_shrink(0.0)
    })
}

fn build_code_preview(
    state: &ExportDialogState,
    generated: &GeneratedProject,
    theme: &dyn lumina_ui::theme::Theme,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let mut files: Vec<(&str, &str)> = vec![
        ("src/ui.rs", generated.ui_rs.as_str()),
        ("src/app.rs", generated.app_rs.as_str()),
    ];
    if let Some(ref slots_src) = generated.slots_rs {
        files.push(("src/slots.rs", slots_src.as_str()));
    }
    files.push(("src/main.rs", generated.main_rs.as_str()));
    if let Some((rel, content)) = &generated.theme_file {
        files.push((rel.as_str(), content.as_str()));
    }
    if let Some((rel, content)) = &generated.dark_theme_file {
        files.push((rel.as_str(), content.as_str()));
    }
    files.extend([
        ("Cargo.toml", generated.cargo_toml.as_str()),
        ("index.html", generated.index_html.as_str()),
        (".gitignore", generated.gitignore.as_str()),
    ]);
    let active_tab = state.preview_tab.get().min(files.len() - 1);

    let tab_buttons: Vec<View> = files
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            let active = active_tab == i;
            let text_color = if active {
                tc.primary
            } else {
                tc.text_secondary
            };
            let bg = if active {
                tc.primary.with_alpha(0.12)
            } else {
                Color::TRANSPARENT
            };
            label(*name)
                .typography(small)
                .color(text_color)
                .weight(if active {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                })
                .build()
                .with_style(move |s| {
                    s.padding_vh(Space::Px(4.0), Space::Px(8.0))
                        .background(bg)
                        .corner_radius(Radius::Px(4.0))
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0)
                })
                .hover_style(StyleOverride::new().background(if active {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .focusable(true)
                .role(Role::Tab)
                .label(*name)
                .on_click({
                    let tab = state.preview_tab.clone();
                    let scroll = state.code_scroll.clone();
                    move || {
                        if tab.get_untracked() != i {
                            scroll.set(ScrollState::new());
                            tab.set(i);
                        }
                    }
                })
        })
        .collect();

    let source = files[active_tab].1;
    let line_count = source.lines().count();
    let lines_lbl = label(format!("{line_count} lines"))
        .typography(small)
        .color(tc.text_tertiary)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let source_for_copy = source.to_string();
    let copy_btn = widgets::button("Copy")
        .variant(widgets::ButtonVariant::Ghost)
        .size(widgets::ControlSize::Small)
        .build()
        .on_click(move || {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = lumina::Clipboard::new().and_then(|mut cb| cb.set_text(&source_for_copy));
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &source_for_copy;
            }
        });

    let tabs_rows: View = if tab_buttons.len() <= 5 {
        hstack(tab_buttons)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden))
    } else {
        let split = tab_buttons.len().div_ceil(2);
        let mut iter = tab_buttons.into_iter();
        let row1: Vec<View> = iter.by_ref().take(split).collect();
        let row2: Vec<View> = iter.collect();
        vstack(vec![
            hstack(row1)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            hstack(row2)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden))
    };

    let tab_bar = hstack(vec![tabs_rows, lines_lbl, copy_btn])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let code_view = label(source)
        .typography(small)
        .font_family("monospace")
        .color(tc.text)
        .build()
        .with_style(|s| s.width_percent(100.0).padding(Space::Px(12.0)));

    let scroller = scroll_view(code_view)
        .scroll(&state.code_scroll)
        .key_prefix("export-preview")
        .build();

    let code_box = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(6.0)),
        )
        .child(scroller);

    vstack(vec![tab_bar, code_box])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        })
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

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::{EventAction, Widget, WidgetNode};
    use lumina::ViewTree;

    fn noop_on_exported() -> OnExportedCallback {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Rc::new(|_, _| None)
        }
        #[cfg(target_arch = "wasm32")]
        {
            Rc::new(|_| {})
        }
    }

    #[test]
    fn export_dialog_starts_hidden_and_seeds_default_dir_on_open() {
        let state = ExportDialogState::new();
        assert!(!state.visible.get_untracked());
        state.open(Some("/tmp/demo"));
        assert!(state.visible.get_untracked());
        assert_eq!(state.output_dir.get_untracked(), "/tmp/demo");

        state.reset_for_project();
        assert_eq!(state.output_dir.get_untracked(), "");
    }

    #[test]
    fn export_dialog_layout_keeps_separators_and_bounds_preview() {
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-preview"));
        let project = Project::new("Demo App");

        let mut tree = ViewTree::new(build_dialog(
            &state,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            None,
            noop_on_exported(),
            Rc::new(|_| {}),
        ))
        .expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("dialog-shell-top-sep").expect("top sep");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom sep");
        let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, preview) = tree
            .view_by_key("export-preview-scroll-viewport")
            .expect("preview scroller");

        assert!(top_sep.height >= 1.0, "top sep collapsed: {top_sep:?}");
        assert!(
            bottom_sep.height >= 1.0,
            "bottom sep collapsed: {bottom_sep:?}"
        );
        assert!(
            preview.y >= header.y + header.height,
            "preview ({}) overlapped header ({})",
            preview.y,
            header.y + header.height
        );
        assert!(
            preview.y + preview.height <= footer.y + 0.5,
            "preview bottom ({}) overlapped footer ({})",
            preview.y + preview.height,
            footer.y
        );
        assert!(
            preview.height >= 120.0,
            "preview viewport too cramped: {preview:?}"
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (_, plan) = tree.view_by_key("export-file-plan").expect("file plan");
            assert!(
                plan.x + plan.width <= footer.x + footer.width + 0.5,
                "file plan overflowed dialog width: plan={plan:?}, footer={footer:?}"
            );
        }
    }

    #[test]
    fn export_dialog_surfaces_broken_nav_error_banner() {
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-error"));
        let mut project = Project::new("Broken");
        let mut btn = WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: Default::default(),
            icon: None,
        });
        btn.events.insert(
            "on_click".to_string(),
            EventAction::navigate_to("NonExistentScreen"),
        );
        project.screens[0].root.children.push(btn);

        let tree = ViewTree::new(build_dialog(
            &state,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            None,
            noop_on_exported(),
            Rc::new(|_| {}),
        ))
        .expect("dialog");
        assert!(
            tree.find_view_by_key("export-error-banner").is_some(),
            "expected broken navigation error banner"
        );
    }

    #[test]
    fn export_dialog_lint_gate_blocks_on_contrast_error_and_opens_lint_panel() {
        use crate::description::{AppearanceMode, ColorValue, NodeStyle};
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-lint-gate"));
        let mut project = Project::new("LintBlocked");
        project.appearance_mode = AppearanceMode::Single;
        project.screens[0].root.children.push(
            WidgetNode::new(Widget::Label {
                text: "Invisible".into(),
            })
            .with_style(NodeStyle {
                text_color: Some(ColorValue("#F2F2F2".into())),
                background: Some(ColorValue("#FFFFFF".into())),
                ..Default::default()
            }),
        );

        let opened = Rc::new(std::cell::Cell::new(None::<bool>));
        let opened_cb = opened.clone();
        let tree = ViewTree::new(build_dialog(
            &state,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            None,
            noop_on_exported(),
            Rc::new(move |errors_only| opened_cb.set(Some(errors_only))),
        ))
        .expect("dialog");
        assert!(
            tree.find_view_by_key("export-lint-gate").is_some(),
            "expected export lint gate card"
        );
        assert!(
            tree.find_view_by_key("export-lint-review-btn").is_some(),
            "expected review errors button"
        );
        assert!(opened.get().is_none());
    }

    #[test]
    fn export_dialog_preview_stays_spacious_with_lint_warnings_and_adaptive_custom_themes() {
        use crate::description::{
            AppearanceMode, ColorValue, NodeStyle, ProjectCustomTheme, ThemeFileFormat,
        };

        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-warnings"));
        let mut project = Project::new("Taskflow");
        project.appearance_mode = AppearanceMode::Adaptive;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Custom Breeze Light".into(),
            format: ThemeFileFormat::Toml,
            source: "base = \"breeze_light\"\n".into(),
            dark_source: Some("base = \"obsidian\"\n".into()),
        });
        // Add several warning-level widgets (low contrast ~2.5:1) so the lint
        // banner is active alongside two custom theme files in the tab bar.
        for i in 0..8 {
            project.screens[0].root.children.push(
                WidgetNode::new(Widget::Button {
                    text: format!("Action {i}"),
                    variant: Default::default(),
                    icon: None,
                })
                .with_style(NodeStyle {
                    text_color: Some(ColorValue("#3DAEE9".into())),
                    background: Some(ColorValue("#D6EDF9".into())),
                    ..Default::default()
                }),
            );
        }

        let mut tree = ViewTree::new(build_dialog(
            &state,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            None,
            noop_on_exported(),
            Rc::new(|_| {}),
        ))
        .expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, preview) = tree
            .view_by_key("export-preview-scroll-viewport")
            .expect("preview scroller");
        assert!(
            preview.height >= 200.0,
            "code preview viewport got crushed with lint warnings + adaptive themes: {preview:?}"
        );
        assert!(
            preview.y + preview.height <= footer.y + 0.5,
            "preview overlapped footer: preview={preview:?}, footer={footer:?}"
        );

        // Also verify blocking errors leave a usable code preview (>= 150px).
        project.screens[0].root.children.push(
            WidgetNode::new(Widget::Label {
                text: "Invisible".into(),
            })
            .with_style(NodeStyle {
                text_color: Some(ColorValue("#F2F2F2".into())),
                background: Some(ColorValue("#FFFFFF".into())),
                ..Default::default()
            }),
        );
        let mut blocked_tree = ViewTree::new(build_dialog(
            &state,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            None,
            noop_on_exported(),
            Rc::new(|_| {}),
        ))
        .expect("blocked dialog");
        blocked_tree.compute_layout(1400.0, 900.0).expect("layout");
        let (_, blocked_preview) = blocked_tree
            .view_by_key("export-preview-scroll-viewport")
            .expect("blocked preview scroller");
        assert!(
            blocked_preview.height >= 150.0,
            "code preview viewport got crushed with blocking lint errors: {blocked_preview:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn export_dialog_shows_colocate_checkbox_only_when_unsaved_and_keeps_report_layout_spacious() {
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-colocate"));
        let project = Project::new("Taskflow");

        // Unsaved project (`project_dir = None`) shows the co-location checkbox checked by default.
        assert!(state.save_project_in_crate.get_untracked());
        let unsaved_tree = ViewTree::new(build_dialog(
            &state,
            &project,
            None,
            Rc::new(|_, _| None),
            Rc::new(|_| {}),
        ))
        .expect("unsaved dialog");
        assert!(
            unsaved_tree
                .find_view_by_key("export-save-project-checkbox")
                .is_some(),
            "unsaved project should show co-locate .lumina checkbox"
        );

        // Saved project (`project_dir = Some(...)`) hides the checkbox and keeps the report banner spacious.
        state.last_saved_project_file.set(Some(PathBuf::from(
            "/tmp/lumina-export-colocate/taskflow.lumina",
        )));
        state.last_cargo_serde_added.set(true);
        state.last_report.set(Some(ExportWriteReport {
            output_dir: PathBuf::from("/tmp/lumina-export-colocate"),
            files: Vec::new(),
            is_reexport: false,
            changes: Vec::new(),
        }));
        let mut saved_tree = ViewTree::new(build_dialog(
            &state,
            &project,
            Some(std::path::Path::new("/tmp/lumina-export-colocate")),
            Rc::new(|_, _| None),
            Rc::new(|_| {}),
        ))
        .expect("saved dialog");
        assert!(
            saved_tree
                .find_view_by_key("export-save-project-checkbox")
                .is_none(),
            "already-saved project should not show co-locate checkbox"
        );
        saved_tree.compute_layout(1400.0, 900.0).expect("layout");
        let (_, footer) = saved_tree
            .view_by_key("dialog-shell-footer")
            .expect("footer");
        let (_, preview) = saved_tree
            .view_by_key("export-preview-scroll-viewport")
            .expect("preview scroller");
        assert!(
            preview.height >= 150.0,
            "code preview viewport got crushed with post-export report banner: {preview:?}"
        );
        assert!(
            preview.y + preview.height <= footer.y + 0.5,
            "preview overlapped footer: preview={preview:?}, footer={footer:?}"
        );
    }
}
