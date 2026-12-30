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

use std::cell::{Cell, RefCell};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

use lumina::{
    Color, CursorStyle, FontWeight, Overflow, Role, Signal, SpanStyle, StyleOverride, StyledSpan,
    View, clone,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::theme::ThemeColors;
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, AlertVariant, ButtonVariant, CodeEditorState, ResolvedSyntaxPalette, TextFieldState,
    alert, code_editor, dialog_shell, fn_highlighter,
};

use crate::description::Project;
#[cfg(not(target_arch = "wasm32"))]
use crate::export::{
    ExportChange, ExportWriteReport, crate_slug, diff, ensure_required_lumina_ui_features,
    needs_overwrite_confirmation, read_manifest, write_to_dir,
};
use crate::export::{GeneratedProject, generate_with_assets};

// =============================================================================
// State
// =============================================================================

struct PreviewFile {
    name: String,
    source: Rc<str>,
    line_count: usize,
    editor: CodeEditorState,
}

struct ExportSnapshot {
    open_epoch: u64,
    project_name: String,
    appearance_summary: String,
    #[cfg(not(target_arch = "wasm32"))]
    is_unsaved_project: bool,
    generation: Result<Rc<GeneratedProject>, String>,
    lint_report: Rc<crate::design_lint::LintReport>,
    preview_files: Vec<PreviewFile>,
}

impl ExportSnapshot {
    fn compute(
        open_epoch: u64,
        project: &Project,
        #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
    ) -> Self {
        let generation = generate_with_assets(
            project,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir,
        )
        .map(Rc::new)
        .map_err(|e| e.to_string());
        let lint_report = Rc::new(crate::design_lint::evaluate_project(project, None));
        let preview_files = match &generation {
            Ok(gen_proj) => build_preview_files(gen_proj),
            Err(_) => Vec::new(),
        };
        Self {
            open_epoch,
            project_name: project.metadata.name.clone(),
            appearance_summary: project.appearance_summary(),
            #[cfg(not(target_arch = "wasm32"))]
            is_unsaved_project: project_dir.is_none(),
            generation,
            lint_report,
            preview_files,
        }
    }
}

fn build_preview_files(generated: &GeneratedProject) -> Vec<PreviewFile> {
    let mut raw: Vec<(&str, &str)> = vec![
        ("src/ui.rs", generated.ui_rs.as_str()),
        ("src/app.rs", generated.app_rs.as_str()),
    ];
    if let Some(ref slots_src) = generated.slots_rs {
        raw.push(("src/slots.rs", slots_src.as_str()));
    }
    raw.push(("src/main.rs", generated.main_rs.as_str()));
    if let Some((rel, content)) = &generated.theme_file {
        raw.push((rel.as_str(), content.as_str()));
    }
    if let Some((rel, content)) = &generated.dark_theme_file {
        raw.push((rel.as_str(), content.as_str()));
    }
    if let Some((rel, content)) = &generated.hc_theme_file {
        raw.push((rel.as_str(), content.as_str()));
    }
    if let Some((rel, content)) = &generated.hc_dark_theme_file {
        raw.push((rel.as_str(), content.as_str()));
    }
    for (rel, content) in &generated.locale_files {
        raw.push((rel.as_str(), content.as_str()));
    }
    raw.extend([
        ("Cargo.toml", generated.cargo_toml.as_str()),
        ("index.html", generated.index_html.as_str()),
        (".gitignore", generated.gitignore.as_str()),
        (
            crate::export::THIRD_PARTY_NOTICES_REL_PATH,
            generated.third_party_notices.as_str(),
        ),
    ]);

    raw.into_iter()
        .map(|(name, content)| {
            let editor = CodeEditorState::new(content);
            if name.ends_with(".rs") {
                editor.set_highlighter(fn_highlighter(highlight_rust_preview_line));
            } else if name.ends_with(".toml") {
                editor.set_highlighter(fn_highlighter(highlight_toml_preview_line));
            }
            let line_count = editor.snapshot().line_count();
            PreviewFile {
                name: name.to_string(),
                source: Rc::from(content),
                line_count,
                editor,
            }
        })
        .collect()
}

fn highlight_rust_preview_line(
    _line: usize,
    line: &str,
    palette: &ResolvedSyntaxPalette,
    out: &mut Vec<StyledSpan>,
) {
    const KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "fn",
        "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
        "return", "self", "Self", "static", "struct", "super", "trait", "type", "use", "where",
        "while",
    ];
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        let b = bytes[i];
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            out.push(StyledSpan::new(
                i..len,
                SpanStyle::new().color(palette.comment).italic(),
            ));
            break;
        }
        if b == b'#' && i + 1 < len && bytes[i + 1] == b'[' {
            let start = i;
            i += 2;
            while i < len && bytes[i] != b']' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            out.push(StyledSpan::color(start..i, palette.attribute));
            continue;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push(StyledSpan::color(start..i, palette.string));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
            {
                i += 1;
            }
            out.push(StyledSpan::color(start..i, palette.number));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = &line[start..i];
            if ident == "true" || ident == "false" {
                out.push(StyledSpan::color(start..i, palette.constant));
            } else if KEYWORDS.contains(&ident) {
                out.push(StyledSpan::new(
                    start..i,
                    SpanStyle::new().color(palette.keyword).bold(),
                ));
            } else if i < len && bytes[i] == b'!' {
                i += 1;
                out.push(StyledSpan::color(start..i, palette.attribute));
            } else if i < len && bytes[i] == b'(' {
                out.push(StyledSpan::color(start..i, palette.function));
            } else if ident.chars().next().is_some_and(char::is_uppercase) {
                out.push(StyledSpan::color(start..i, palette.type_name));
            }
            continue;
        }
        i += 1;
    }
}

fn highlight_toml_preview_line(
    _line: usize,
    line: &str,
    palette: &ResolvedSyntaxPalette,
    out: &mut Vec<StyledSpan>,
) {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if trimmed.starts_with('#') {
        out.push(StyledSpan::new(
            indent..line.len(),
            SpanStyle::new().color(palette.comment).italic(),
        ));
    } else if trimmed.starts_with('[') && trimmed.ends_with(']') {
        out.push(StyledSpan::new(
            indent..line.len(),
            SpanStyle::new().color(palette.keyword).bold(),
        ));
    } else if let Some(eq) = line.find('=') {
        out.push(StyledSpan::color(indent..eq, palette.type_name));
        let val = &line[eq + 1..];
        if let Some(q1) = val.find('"')
            && let Some(q2) = val[q1 + 1..].rfind('"')
        {
            let s = eq + 1 + q1;
            let e = s + 1 + q2 + 1;
            out.push(StyledSpan::color(s..e, palette.string));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct CachedDirPreflight {
    open_epoch: u64,
    export_epoch: u64,
    raw_dir: String,
    existing_files: HashSet<String>,
    changes: Vec<ExportChange>,
}

#[cfg(not(target_arch = "wasm32"))]
fn compute_dir_preflight(
    open_epoch: u64,
    export_epoch: u64,
    raw_dir: &str,
    generated: &GeneratedProject,
) -> CachedDirPreflight {
    let mut existing_files = HashSet::new();
    let mut changes = Vec::new();
    if !raw_dir.trim().is_empty() {
        let target_dir = expand_tilde_path(raw_dir);
        let mut candidates: Vec<&str> = vec![
            "src/ui.rs",
            "src/main.rs",
            crate::export::THIRD_PARTY_NOTICES_REL_PATH,
            "src/app.rs",
            "Cargo.toml",
            "index.html",
            ".gitignore",
        ];
        if generated.slots_rs.is_some() {
            candidates.push("src/slots.rs");
        }
        if let Some((rel, _)) = &generated.theme_file {
            candidates.push(rel.as_str());
        }
        if let Some((rel, _)) = &generated.dark_theme_file {
            candidates.push(rel.as_str());
        }
        if let Some((rel, _)) = &generated.hc_theme_file {
            candidates.push(rel.as_str());
        }
        if let Some((rel, _)) = &generated.hc_dark_theme_file {
            candidates.push(rel.as_str());
        }
        for (rel, _) in &generated.locale_files {
            candidates.push(rel.as_str());
        }
        for rel in candidates {
            if target_dir.join(rel).exists() {
                existing_files.insert(rel.to_string());
            }
        }
        if let Some(prev) = read_manifest(&target_dir) {
            changes = diff(&prev, &generated.manifest);
        }
    }
    CachedDirPreflight {
        open_epoch,
        export_epoch,
        raw_dir: raw_dir.to_string(),
        existing_files,
        changes,
    }
}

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
    /// Monotonic counter incremented on every `open()` / `reset_for_project()`
    /// so `cached_snapshot` is computed once per modal open session.
    open_epoch: Rc<Cell<u64>>,
    /// Memoized codegen, Design Lint report, and pre-split preview lines for
    /// the current open session.
    cached_snapshot: Rc<RefCell<Option<Rc<ExportSnapshot>>>>,
    /// Incremented after a successful export write so `cached_preflight`
    /// refreshes file status pills against disk.
    #[cfg(not(target_arch = "wasm32"))]
    export_epoch: Rc<Cell<u64>>,
    /// Memoized directory `stat` and manifest diff keyed by `(open_epoch,
    /// export_epoch, raw_dir)`.
    #[cfg(not(target_arch = "wasm32"))]
    cached_preflight: Rc<RefCell<Option<Rc<CachedDirPreflight>>>>,
    /// Last successful write report (shown inline after clicking Export).
    #[cfg(not(target_arch = "wasm32"))]
    last_report: Signal<Option<ExportWriteReport>>,
    /// Whether the last export enabled `lumina-ui`'s `serde` feature in a
    /// preserved `Cargo.toml` for a custom theme.
    #[cfg(not(target_arch = "wasm32"))]
    last_cargo_features_added: Signal<Vec<&'static str>>,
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
    /// Index of the preview tab most recently copied to clipboard (for inline `"Copied"` feedback).
    copied_tab: Signal<Option<usize>>,
    /// Whether the re-export change list is expanded past its 2-line preview.
    #[cfg(not(target_arch = "wasm32"))]
    changes_expanded: Signal<bool>,
    /// Inline `"Copied"` feedback for the change-list summary copy button.
    #[cfg(not(target_arch = "wasm32"))]
    changes_copied: Signal<bool>,
}

impl ExportDialogState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            output_dir: TextFieldState::new(""),
            preview_tab: Signal::new(0),
            open_epoch: Rc::new(Cell::new(0)),
            cached_snapshot: Rc::new(RefCell::new(None)),
            #[cfg(not(target_arch = "wasm32"))]
            export_epoch: Rc::new(Cell::new(0)),
            #[cfg(not(target_arch = "wasm32"))]
            cached_preflight: Rc::new(RefCell::new(None)),
            #[cfg(not(target_arch = "wasm32"))]
            last_report: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            last_cargo_features_added: Signal::new(Vec::new()),
            #[cfg(not(target_arch = "wasm32"))]
            last_io_error: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            save_project_in_crate: Signal::new(true),
            #[cfg(not(target_arch = "wasm32"))]
            last_saved_project_file: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            last_lint_summary: Signal::new(None),
            copied_tab: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            changes_expanded: Signal::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            changes_copied: Signal::new(false),
        }
    }

    /// Opens the dialog, optionally seeding `output_dir` if it is currently blank.
    #[cfg(test)]
    pub fn open(&self, default_dir: Option<&str>) {
        self.open_with_save_default(default_dir, true);
    }

    /// Opens the dialog with an explicit default for co-locating `<slug>.lumina`
    /// inside an exported crate when the project is unsaved.
    pub fn open_with_save_default(
        &self,
        default_dir: Option<&str>,
        #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] save_in_crate_default: bool,
    ) {
        if self.output_dir.get_untracked().trim().is_empty()
            && let Some(dir) = default_dir
        {
            self.output_dir.set(dir);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.save_project_in_crate.set(save_in_crate_default);
        self.open_epoch.set(self.open_epoch.get().wrapping_add(1));
        *self.cached_snapshot.borrow_mut() = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.cached_preflight.borrow_mut() = None;
            self.changes_expanded.set(false);
            self.changes_copied.set(false);
        }
        self.copied_tab.set(None);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.last_report.set(None);
            self.last_cargo_features_added.set(Vec::new());
            self.last_io_error.set(None);
            self.last_saved_project_file.set(None);
            self.last_lint_summary.set(None);
        }
        self.visible.set(true);
    }

    /// Clears project-specific export state when the workspace loads or creates
    /// a different project so a previous project's path or report never leaks.
    pub fn reset_for_project(&self) {
        self.open_epoch.set(self.open_epoch.get().wrapping_add(1));
        *self.cached_snapshot.borrow_mut() = None;
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.cached_preflight.borrow_mut() = None;
            self.changes_expanded.set(false);
            self.changes_copied.set(false);
        }
        self.output_dir.set("");
        self.preview_tab.set(0);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.last_report.set(None);
            self.last_cargo_features_added.set(Vec::new());
            self.last_io_error.set(None);
            self.save_project_in_crate.set(true);
            self.last_saved_project_file.set(None);
            self.last_lint_summary.set(None);
        }
    }

    fn snapshot_for_open(
        &self,
        get_project: &Rc<dyn Fn() -> Project>,
        #[cfg(not(target_arch = "wasm32"))] get_project_dir: &Rc<dyn Fn() -> Option<PathBuf>>,
    ) -> Rc<ExportSnapshot> {
        let epoch = self.open_epoch.get();
        if let Some(existing) = self.cached_snapshot.borrow().as_ref()
            && existing.open_epoch == epoch
        {
            return Rc::clone(existing);
        }
        let project = get_project();
        #[cfg(not(target_arch = "wasm32"))]
        let project_dir = get_project_dir();
        let snap = Rc::new(ExportSnapshot::compute(
            epoch,
            &project,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir.as_deref(),
        ));
        *self.cached_snapshot.borrow_mut() = Some(Rc::clone(&snap));
        snap
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dir_preflight(&self, raw_dir: &str, generated: &GeneratedProject) -> Rc<CachedDirPreflight> {
        let open_epoch = self.open_epoch.get();
        let export_epoch = self.export_epoch.get();
        if let Some(existing) = self.cached_preflight.borrow().as_ref()
            && existing.open_epoch == open_epoch
            && existing.export_epoch == export_epoch
            && existing.raw_dir == raw_dir
        {
            return Rc::clone(existing);
        }
        let fresh = Rc::new(compute_dir_preflight(
            open_epoch,
            export_epoch,
            raw_dir,
            generated,
        ));
        *self.cached_preflight.borrow_mut() = Some(Rc::clone(&fresh));
        fresh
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

/// Builds the Export to Rust modal overlay. Snapshots the current project via
/// `get_project` once when the modal opens and reuses the generated crate,
/// Design Lint report, and pre-split preview lines across tab switches and
/// directory edits until the modal is reopened.
pub fn build_export_dialog(
    state: &ExportDialogState,
    get_project: Rc<dyn Fn() -> Project>,
    #[cfg(not(target_arch = "wasm32"))] get_project_dir: Rc<dyn Fn() -> Option<std::path::PathBuf>>,
    on_exported: OnExportedCallback,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    crate::editor_ui::builder_modal(&state.visible, "export-modal")
        .content(clone!([state], move || {
            let snapshot = state.snapshot_for_open(
                &get_project,
                #[cfg(not(target_arch = "wasm32"))]
                &get_project_dir,
            );
            build_dialog_from_snapshot(
                &state,
                &snapshot,
                Rc::clone(&on_exported),
                Rc::clone(&on_open_lint),
            )
        }))
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

#[cfg(test)]
fn build_dialog(
    state: &ExportDialogState,
    project: &Project,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
    on_exported: OnExportedCallback,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    let snapshot = ExportSnapshot::compute(
        state.open_epoch.get(),
        project,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    );
    build_dialog_from_snapshot(state, &snapshot, on_exported, on_open_lint)
}

fn build_dialog_from_snapshot(
    state: &ExportDialogState,
    snapshot: &ExportSnapshot,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] on_exported: OnExportedCallback,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;

    let generation = &snapshot.generation;
    let lint_report = &snapshot.lint_report;
    let has_lint_errors = lint_report.has_blocking_errors();

    let summary_text = match generation {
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
                snapshot.project_name,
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
            snapshot.project_name
        ),
    };

    // ── Body ────────────────────────────────────────────────────────────
    let mut body_items: Vec<View> = Vec::new();

    // Target crate root directory selector (desktop only)
    #[cfg(not(target_arch = "wasm32"))]
    let raw_dir = state.output_dir.get();

    #[cfg(not(target_arch = "wasm32"))]
    let can_export = generation.is_ok() && !has_lint_errors && !raw_dir.trim().is_empty();

    #[cfg(not(target_arch = "wasm32"))]
    let do_export: Option<Rc<dyn Fn()>> = if let Ok(generated) = generation
        && can_export
    {
        let generated = Rc::clone(generated);
        let is_unsaved_project = snapshot.is_unsaved_project;
        let export_lint = lint_report.export_summary();
        Some(Rc::new(clone!(
            [
                state.output_dir => output_dir,
                state.last_report => last_report,
                state.last_cargo_features_added => last_cargo_features_added,
                state.last_io_error => last_io_error,
                state.last_saved_project_file => last_saved_project_file,
                state.save_project_in_crate => save_project_in_crate,
                state.last_lint_summary => last_lint_summary,
                state.export_epoch => export_epoch,
                state.cached_preflight => cached_preflight,
                state.changes_copied => changes_copied,
                on_exported,
            ],
            move || {
                let dir = expand_tilde_path(&output_dir.get_untracked());
                let save_lumina = is_unsaved_project && save_project_in_crate.get_untracked();
                let lumina_path = dir.join(format!("{}.lumina", generated.crate_name));

                let run_write = clone!(
                    [
                        generated,
                        export_lint,
                        last_report,
                        last_cargo_features_added,
                        last_io_error,
                        last_saved_project_file,
                        last_lint_summary,
                        export_epoch,
                        cached_preflight,
                        changes_copied,
                        on_exported,
                    ],
                    move |target_dir: std::path::PathBuf| {
                        match write_to_dir(&target_dir, &generated) {
                            Ok(report) => {
                                let features_added =
                                    ensure_required_lumina_ui_features(&target_dir, &generated)
                                        .unwrap_or_default();
                                let saved_project =
                                    on_exported(&target_dir.to_string_lossy(), save_lumina);
                                export_epoch.set(export_epoch.get().wrapping_add(1));
                                *cached_preflight.borrow_mut() = None;
                                changes_copied.set(false);
                                last_io_error.set(None);
                                last_cargo_features_added.set(features_added);
                                last_saved_project_file.set(saved_project);
                                last_lint_summary.set(Some(export_lint.clone()));
                                last_report.set(Some(report));
                            }
                            Err(e) => {
                                last_report.set(None);
                                last_cargo_features_added.set(Vec::new());
                                last_saved_project_file.set(None);
                                last_lint_summary.set(None);
                                last_io_error.set(Some(e.to_string()));
                            }
                        }
                    }
                );

                let maybe_confirm_lumina = move |target_dir: std::path::PathBuf| {
                    if save_lumina && lumina_path.exists() {
                        let msg = format!(
                            "\"{}\" already exists.\n\nOverwrite it with the current design?",
                            lumina_path.display()
                        );
                        FileDialog::present_yes_no(
                            "Overwrite Existing Project File?",
                            &msg,
                            move |confirmed| {
                                if confirmed {
                                    run_write(target_dir);
                                }
                            },
                        );
                    } else {
                        run_write(target_dir);
                    }
                };

                if needs_overwrite_confirmation(&dir) {
                    let msg = format!(
                        "\"{}\" is not empty and does not contain a previous Lumina export.\n\n\
                         Existing Cargo.toml, index.html, .gitignore, src/app.rs, and src/slots.rs \
                         will be preserved, while src/ui.rs, src/main.rs, THIRD_PARTY_NOTICES.md, \
                         exported theme files, and referenced assets may be overwritten. Continue?",
                        dir.display()
                    );
                    FileDialog::present_yes_no(
                        "Export into Existing Directory?",
                        &msg,
                        move |confirmed| {
                            if confirmed {
                                maybe_confirm_lumina(dir);
                            }
                        },
                    );
                } else {
                    maybe_confirm_lumina(dir);
                }
            }
        )))
    } else {
        None
    };

    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir_label = label("Crate directory")
            .caption()
            .weight(FontWeight::Medium)
            .build();

        let mut dir_builder = widgets::text_input(&state.output_dir)
            .key("export-output-dir")
            .placeholder("/path/to/my-app")
            .request_focus()
            .on_change(clone!(
                [
                    state.last_report => report,
                    state.last_io_error => err,
                    state.last_saved_project_file => saved,
                    state.changes_copied => copied,
                ],
                move |_| {
                    report.set(None);
                    err.set(None);
                    saved.set(None);
                    copied.set(false);
                }
            ));
        if let Some(ref export_fn) = do_export {
            let export_fn = Rc::clone(export_fn);
            dir_builder = dir_builder.on_submit(move |_| export_fn());
        }
        let dir_input = dir_builder.build().flex_fill();

        let browse_btn = widgets::button("Browse\u{2026}")
            .variant(ButtonVariant::Secondary)
            .on_click(clone!(
                [
                    state.output_dir => output_dir,
                    state.last_report => report,
                    state.last_io_error => err,
                    state.last_saved_project_file => saved,
                ],
                move || {
                    let mut config = FileDialogConfig::new().title("Choose Export Crate Directory");
                    let cur = expand_tilde_path(&output_dir.get_untracked());
                    if let Some(existing) = existing_dir_or_parent(&cur) {
                        config = config.directory(existing);
                    }
                    FileDialog::present_open_directory(
                        config,
                        clone!([output_dir, report, err, saved], move |chosen| {
                            if let Some(chosen) = chosen {
                                output_dir.set(&chosen.to_string_lossy());
                                report.set(None);
                                err.set(None);
                                saved.set(None);
                            }
                        }),
                    );
                }
            ))
            .build();

        let dir_row = hstack(vec![dir_input, browse_btn])
            .gap(Space::Sm)
            .build()
            .fill_width();

        let dir_footer = if snapshot.is_unsaved_project {
            let slug = generation
                .as_ref()
                .map(|g| g.crate_name.clone())
                .unwrap_or_else(|_| crate_slug(&snapshot.project_name));
            widgets::checkbox(
                state.save_project_in_crate.get(),
                format!("Save {slug} project file in crate folder so you can reopen & re-export"),
            )
            .build()
            .key("export-save-project-checkbox")
            .on_click(clone!(
                [state.save_project_in_crate => save_sig],
                move || save_sig.update(|v| *v = !*v)
            ))
        } else {
            label(
                "Writes Cargo.toml, index.html, .gitignore, and src/. Resolves local lumina and lumina-ui paths automatically.",
            ).caption().tertiary()
            .build()
        };

        body_items.push(
            vstack(vec![dir_label, dir_row, dir_footer])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_shrink(0.0)),
        );
    }

    match generation {
        Err(err) => {
            body_items.push(
                alert("Cannot export this project yet")
                    .variant(AlertVariant::Error)
                    .detail(err.clone())
                    .build()
                    .key("export-error-banner")
                    .no_shrink(),
            );
        }
        Ok(generated) => {
            // Appearance mode summary + inactive toggle warning (if any)
            let appearance_row = hstack(vec![
                label("Appearance")
                    .caption()
                    .tertiary()
                    .build()
                    .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                label(&snapshot.appearance_summary)
                    .tier(TextTier::Caption)
                    .weight(FontWeight::Medium)
                    .build(),
            ])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));
            body_items.push(appearance_row);

            // Unified Design Lint Export Gate (§1.8): errors block export,
            // warnings inform without blocking.
            body_items.push(build_lint_gate_card(
                lint_report,
                &state.visible,
                Rc::clone(&on_open_lint),
            ));

            #[cfg(target_arch = "wasm32")]
            let _ = generated;

            // File plan pills + preflight re-export diff (desktop)
            #[cfg(not(target_arch = "wasm32"))]
            {
                let preflight = state.dir_preflight(&raw_dir, generated);
                let exists = |rel: &str| preflight.existing_files.contains(rel);

                let mut gen_file_pills = vec![
                    file_status_pill(
                        "src/ui.rs",
                        if exists("src/ui.rs") {
                            "Overwrite"
                        } else {
                            "Create"
                        },
                        false,
                        tc,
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
                    ),
                    file_status_pill(
                        crate::export::THIRD_PARTY_NOTICES_REL_PATH,
                        if exists(crate::export::THIRD_PARTY_NOTICES_REL_PATH) {
                            "Overwrite"
                        } else {
                            "Create"
                        },
                        false,
                        tc,
                    ),
                ];
                if let Some((rel, _)) = &generated.theme_file {
                    gen_file_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                    ));
                }
                if let Some((rel, _)) = &generated.dark_theme_file {
                    gen_file_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                    ));
                }
                if let Some((rel, _)) = &generated.hc_theme_file {
                    gen_file_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                    ));
                }
                if let Some((rel, _)) = &generated.hc_dark_theme_file {
                    gen_file_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Overwrite" } else { "Create" },
                        false,
                        tc,
                    ));
                }
                let gen_pills_rows: View = if gen_file_pills.len() <= 3 {
                    hstack(gen_file_pills)
                        .gap(Space::Sm)
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
                } else {
                    let mut rows = Vec::new();
                    let mut iter = gen_file_pills.into_iter();
                    loop {
                        let chunk: Vec<View> = iter.by_ref().take(3).collect();
                        if chunk.is_empty() {
                            break;
                        }
                        rows.push(hstack(chunk).gap(Space::Sm).build());
                    }
                    vstack(rows)
                        .gap(Space::Xs)
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
                };
                let gen_row = hstack(vec![
                    label("Generated")
                        .caption()
                        .tertiary()
                        .build()
                        .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                    gen_pills_rows,
                ])
                .gap(Space::Sm)
                .align(lumina::AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

                let mut owned_file_pills = vec![file_status_pill(
                    "src/app.rs",
                    if exists("src/app.rs") {
                        "Preserve"
                    } else {
                        "Create"
                    },
                    exists("src/app.rs"),
                    tc,
                )];
                if generated.slots_rs.is_some() {
                    owned_file_pills.push(file_status_pill(
                        "src/slots.rs",
                        if exists("src/slots.rs") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("src/slots.rs"),
                        tc,
                    ));
                }
                for (rel, _) in &generated.locale_files {
                    owned_file_pills.push(file_status_pill(
                        rel,
                        if exists(rel) { "Preserve" } else { "Create" },
                        exists(rel),
                        tc,
                    ));
                }
                owned_file_pills.extend([
                    file_status_pill(
                        "Cargo.toml",
                        if exists("Cargo.toml") {
                            "Preserve"
                        } else {
                            "Create"
                        },
                        exists("Cargo.toml"),
                        tc,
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
                    ),
                ]);
                let owned_pills_rows: View = if owned_file_pills.len() <= 3 {
                    hstack(owned_file_pills)
                        .gap(Space::Sm)
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
                } else {
                    let mut rows = Vec::new();
                    let mut iter = owned_file_pills.into_iter();
                    loop {
                        let chunk: Vec<View> = iter.by_ref().take(3).collect();
                        if chunk.is_empty() {
                            break;
                        }
                        rows.push(hstack(chunk).gap(Space::Sm).build());
                    }
                    vstack(rows)
                        .gap(Space::Xs)
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
                };
                let owned_row = hstack(vec![
                    label("User-owned")
                        .caption()
                        .tertiary()
                        .build()
                        .with_style(|s| s.width(74.0).flex_shrink(0.0)),
                    owned_pills_rows,
                ])
                .gap(Space::Sm)
                .align(lumina::AlignItems::Start)
                .build()
                .key("export-owned-row")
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
                        alert(format!("Export failed: {io_err}"))
                            .variant(AlertVariant::Error)
                            .compact()
                            .build()
                            .no_shrink(),
                    );
                } else if let Some(report) = state.last_report.get() {
                    body_items.push(build_report_banner(
                        &report,
                        &generated.crate_name,
                        &state.last_cargo_features_added.get(),
                        state.last_saved_project_file.get().as_deref(),
                        state.last_lint_summary.get().as_ref(),
                        &state.changes_expanded,
                        &state.changes_copied,
                        tc,
                    ));
                } else if !preflight.changes.is_empty() {
                    body_items.push(build_changes_box(
                        "Changes since last export",
                        &preflight.changes,
                        &state.changes_expanded,
                        &state.changes_copied,
                        tc,
                    ));
                }
            }

            // Code preview tabs + virtualized source box
            body_items.push(build_code_preview(state, &snapshot.preview_files, &*theme));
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
    .caption()
    .color(if has_lint_errors {
        tc.error
    } else {
        tc.text_tertiary
    })
    .build();

    let base_w = 780.0_f32.min(900.0 / density);
    let base_h = 640.0_f32.min(740.0 / density);

    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut shell = dialog_shell("Export Crate", body_view)
        .subtitle(summary_text)
        .size(base_w, base_h)
        .footer_leading(foot_note)
        .cancel_label("Close")
        .on_cancel(clone!([state.visible => visible], move || visible.set(false)));

    #[cfg(not(target_arch = "wasm32"))]
    {
        let btn_label = if state.last_report.get().is_some() {
            "Export Again"
        } else {
            "Export Crate"
        };
        shell = shell.confirm_label(btn_label).confirm_disabled(!can_export);
        if let Some(ref export_fn) = do_export {
            let export_fn = Rc::clone(export_fn);
            shell = shell.on_confirm(move || export_fn());
        }
    }

    shell.build().with_style(|mut s| {
        s.max_width = lumina::Dimension::Percent(94.0);
        s.max_height = lumina::Dimension::Percent(92.0);
        s.min_width = lumina::Dimension::Px(0.0);
        s
    })
}

// =============================================================================
// Helpers
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
fn file_status_pill(filename: &str, status: &str, preserved: bool, tc: &ThemeColors) -> View {
    let name_view = label(filename)
        .tier(TextTier::Caption)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build()
        .with_style(|s| s.min_width(0.0));
    let badge_color = if preserved {
        tc.success
    } else {
        tc.text_secondary
    };
    let status_view = label(status)
        .caption()
        .color(badge_color)
        .build()
        .no_shrink();
    hstack(vec![name_view, status_view])
        .gap(Space::Xs)
        .build()
        .key(format!("export-pill-{filename}"))
        .with_style(move |s| {
            s.min_width(0.0)
                .padding_vh(Space::Px(4.0), Space::Px(8.0))
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(6.0))
        })
}

fn build_lint_gate_card(
    report: &crate::design_lint::LintReport,
    modal_visible: &Signal<bool>,
    on_open_lint: Rc<dyn Fn(bool)>,
) -> View {
    let errors = report.error_count();
    let warnings = report.warning_count();
    let infos = report.info_count();
    let suppressed = report.suppressed_count();

    if errors == 0 && warnings == 0 {
        let mut msg = report.summary_line();
        if infos > 0 && !msg.contains("hint") {
            msg.push_str(&format!(" ({infos} hints)"));
        }
        return alert(msg)
            .variant(AlertVariant::Success)
            .compact()
            .build()
            .key("export-lint-gate")
            .no_shrink();
    }

    let is_blocking = errors > 0;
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

    let open_btn = widgets::button(if is_blocking {
        "Review Errors"
    } else {
        "Open Design Lint"
    })
    .key("export-lint-review-btn")
    .variant(ButtonVariant::Ghost)
    .size(lumina_ui::widgets::ControlSize::Small)
    .on_click(clone!([modal_visible => vis], move || {
        vis.set(false);
        on_open_lint(is_blocking);
    }))
    .build();

    // Keep non-blocking warnings to a single compact bar so the code preview
    // keeps plenty of room; show up to 2 blocking error lines when export is
    // gated so the user can see why without opening the lint drawer first.
    if !is_blocking {
        return alert(headline)
            .variant(AlertVariant::Warning)
            .compact()
            .trailing(open_btn)
            .build()
            .key("export-lint-gate")
            .no_shrink();
    }

    let listed: Vec<_> = report
        .active_issues()
        .filter(|i| i.severity == crate::design_lint::LintSeverity::Error)
        .collect();
    let mut detail_lines: Vec<String> = listed
        .iter()
        .take(2)
        .map(|issue| {
            format!(
                "\u{2022} {} \u{2014} {}",
                issue.target.display_location(),
                issue.summary
            )
        })
        .collect();
    if listed.len() > 2 {
        detail_lines.push(format!("\u{2026} and {} more", listed.len() - 2));
    }

    alert(headline)
        .variant(AlertVariant::Error)
        .compact()
        .detail(detail_lines.join("\n"))
        .trailing(open_btn)
        .build()
        .key("export-lint-gate")
        .no_shrink()
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn build_report_banner(
    report: &ExportWriteReport,
    crate_name: &str,
    cargo_features_added: &[&'static str],
    saved_project_file: Option<&std::path::Path>,
    lint_summary: Option<&crate::design_lint::ExportLintSummary>,
    changes_expanded: &Signal<bool>,
    changes_copied: &Signal<bool>,
    tc: &ThemeColors,
) -> View {
    let headline = if report.is_reexport {
        format!(
            "Re-exported crate \u{201C}{crate_name}\u{201D} to {}",
            report.output_dir.display()
        )
    } else {
        format!(
            "Exported crate \u{201C}{crate_name}\u{201D} to {}",
            report.output_dir.display()
        )
    };
    let written = report.written_paths();
    let preserved = report.preserved_paths();
    let detail = if preserved.is_empty() {
        format!(
            "Created {}  \u{00B7}  run cargo run in that folder to launch.",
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
            .caption()
            .color(tc.success)
            .weight(FontWeight::SemiBold)
            .build(),
        label(&detail).caption().build(),
    ];
    if let Some(lumina_path) = saved_project_file {
        let name = lumina_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project.lumina");
        rows.push(
            label(format!(
                "\u{2022} Saved design file {name} in crate folder — reopen this folder or file in Builder anytime."
            )).caption()
            .build(),
        );
    }
    if !cargo_features_added.is_empty() {
        rows.push(
            label(format!(
                "\u{2022} Enabled lumina-ui feature{} in Cargo.toml: {}.",
                if cargo_features_added.len() == 1 {
                    ""
                } else {
                    "s"
                },
                cargo_features_added.join(", ")
            ))
            .caption()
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
                .caption()
                .color(if ls.warnings > 0 {
                    tc.warning
                } else {
                    tc.text_secondary
                })
                .build(),
        );
    }
    let mut ordered: Vec<&ExportChange> = report.changes.iter().collect();
    ordered.sort_by_key(|c| !c.needs_action());
    let expanded = changes_expanded.get();
    let visible_limit = if expanded { ordered.len() } else { 2 };
    for change in ordered.iter().take(visible_limit) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        let msg = change.message().replace('`', "");
        rows.push(
            label(format!("\u{2022} {msg}"))
                .caption()
                .color(color)
                .truncate()
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
        );
    }
    if !ordered.is_empty() {
        rows.push(build_changes_footer(
            &ordered,
            changes_expanded,
            changes_copied,
        ));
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
    changes_expanded: &Signal<bool>,
    changes_copied: &Signal<bool>,
    tc: &ThemeColors,
) -> View {
    let mut rows = vec![
        label(title)
            .tier(TextTier::Caption)
            .weight(FontWeight::SemiBold)
            .build(),
    ];
    // Show actionable `app.rs` items before informational ones so key
    // reminders (new events, `UiState` seam) are never truncated off.
    let mut ordered: Vec<&ExportChange> = changes.iter().collect();
    ordered.sort_by_key(|c| !c.needs_action());
    let expanded = changes_expanded.get();
    let visible_limit = if expanded { ordered.len() } else { 2 };
    for change in ordered.iter().take(visible_limit) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        let msg = change.message().replace('`', "");
        rows.push(
            label(format!("\u{2022} {msg}"))
                .caption()
                .color(color)
                .truncate()
                .build()
                .with_style(|s| s.width_percent(100.0).min_width(0.0)),
        );
    }
    rows.push(build_changes_footer(
        &ordered,
        changes_expanded,
        changes_copied,
    ));
    vstack(rows).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(10.0))
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
            .flex_shrink(0.0)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_changes_footer(
    ordered: &[&ExportChange],
    changes_expanded: &Signal<bool>,
    changes_copied: &Signal<bool>,
) -> View {
    let expanded = changes_expanded.get();
    let copied = changes_copied.get();
    let mut items: Vec<View> = Vec::new();
    if ordered.len() > 2 {
        let toggle_label = if expanded {
            "Show fewer".to_string()
        } else {
            format!("Show all {} changes", ordered.len())
        };
        items.push(
            widgets::button(toggle_label)
                .variant(ButtonVariant::Ghost)
                .size(widgets::ControlSize::Small)
                .on_click(clone!([changes_expanded], move || {
                    changes_expanded.set(!changes_expanded.get_untracked());
                }))
                .build(),
        );
    }
    let summary_text: String = ordered
        .iter()
        .map(|c| format!("- {}", c.message().replace('`', "")))
        .collect::<Vec<_>>()
        .join("\n");
    items.push(
        Tooltip::new("Copy all export change notes to clipboard")
            .key("export-copy-changes-tip")
            .placement(OverlayAlignment::Top)
            .trigger(
                widgets::button(if copied {
                    "Copied summary"
                } else {
                    "Copy summary"
                })
                .variant(ButtonVariant::Ghost)
                .size(widgets::ControlSize::Small)
                .on_click(clone!([changes_copied], move || {
                    crate::editor_ui::copy_to_clipboard_quiet(&summary_text);
                    changes_copied.set(true);
                }))
                .build(),
            )
            .build(),
    );
    hstack(items).gap(Space::Xs).build()
}

fn build_code_preview(
    state: &ExportDialogState,
    files: &[PreviewFile],
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let active_tab = state.preview_tab.get().min(files.len().saturating_sub(1));

    let (tab_bg, tab_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
    let tab_buttons: Vec<View> = files
        .iter()
        .enumerate()
        .map(|(i, file)| {
            let active = active_tab == i;
            let text_color = if active { tab_fg } else { tc.text_secondary };
            let bg = if active { tab_bg } else { Color::TRANSPARENT };
            label(&file.name)
                .caption()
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
                .label(file.name.clone())
                .on_click(clone!(
                    [
                        state.preview_tab => tab,
                        state.copied_tab => copied_tab,
                    ],
                    move || {
                        if tab.get_untracked() != i {
                            copied_tab.set(None);
                            tab.set(i);
                        }
                    }
                ))
        })
        .collect();

    let active_file = &files[active_tab];
    let line_count = active_file.line_count;
    let lines_lbl = label(format!("{line_count} lines"))
        .caption()
        .tertiary()
        .build()
        .no_shrink();

    let source_for_copy = Rc::clone(&active_file.source);
    let copied_here = state.copied_tab.get() == Some(active_tab);
    let copy_label = if copied_here { "Copied" } else { "Copy" };
    let copy_tip = format!("Copy {} to clipboard", active_file.name);
    let copy_btn = Tooltip::new(copy_tip)
        .key("export-copy-file-tip")
        .placement(OverlayAlignment::Top)
        .trigger(
            widgets::button(copy_label)
                .variant(widgets::ButtonVariant::Ghost)
                .size(widgets::ControlSize::Small)
                .on_click(clone!([state.copied_tab => copied_sig], move || {
                    crate::editor_ui::copy_to_clipboard_quiet(source_for_copy.as_ref());
                    copied_sig.set(Some(active_tab));
                }))
                .build(),
        )
        .build();

    let tabs_rows: View = if tab_buttons.len() <= 5 {
        hstack(tab_buttons)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden))
    } else {
        let mut rows = Vec::new();
        let mut iter = tab_buttons.into_iter();
        loop {
            let chunk: Vec<View> = iter.by_ref().take(5).collect();
            if chunk.is_empty() {
                break;
            }
            rows.push(hstack(chunk).gap(Space::Xs).build());
        }
        vstack(rows)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden))
    };

    let tab_count = files.len();
    let tab_bar = hstack(vec![tabs_rows, lines_lbl, copy_btn])
        .gap(Space::Xs)
        .build()
        .on_key_down(clone!(
            [
                state.preview_tab => tab,
                state.copied_tab => copied_tab,
            ],
            move |e: &lumina::KeyEvent| {
                if tab_count <= 1 {
                    return lumina::EventResult::Propagate;
                }
                if let lumina::KeyEvent::Down { key, modifiers } = e
                    && modifiers.is_empty()
                {
                    let cur = tab.get_untracked().min(tab_count - 1);
                    let next = match key {
                        lumina::Key::Right => Some((cur + 1) % tab_count),
                        lumina::Key::Left => Some(if cur == 0 { tab_count - 1 } else { cur - 1 }),
                        _ => None,
                    };
                    if let Some(next_idx) = next {
                        copied_tab.set(None);
                        tab.set(next_idx);
                        return lumina::EventResult::Consume;
                    }
                }
                lumina::EventResult::Propagate
            }
        ))
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let code_box = code_editor(&active_file.editor)
        .key("export-preview")
        .label(format!("{} preview", active_file.name))
        .read_only(true)
        .line_numbers(true)
        .highlight_active_line(false)
        .theme(theme)
        .build();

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
    use lumina::{Style, ViewTree};
    use lumina_ui::widgets::ScrollAlign;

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
            .view_by_key("export-preview-code-clip")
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
            .view_by_key("export-preview-code-clip")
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
            .view_by_key("export-preview-code-clip")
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
        state.last_cargo_features_added.set(vec!["serde"]);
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
            .view_by_key("export-preview-code-clip")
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn export_dialog_with_paired_standard_and_custom_hc_themes_keeps_preview_spacious() {
        use crate::description::{
            AppTheme, AppearanceMode, HighContrastMode, ProjectCustomTheme, ThemeFileFormat,
        };

        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-hc-all-4"));

        let mut project = Project::new("HighContrastDemo");
        project.appearance_mode = AppearanceMode::Adaptive;
        project.app_theme = AppTheme::Custom;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Brand".to_string(),
            format: ThemeFileFormat::Toml,
            source: "name = \"Brand\"\nbase = \"frosted\"\n".to_string(),
            dark_source: Some("name = \"Brand\"\nbase = \"obsidian\"\n".to_string()),
        });
        project.high_contrast_mode = HighContrastMode::Custom;
        project.high_contrast_theme = Some(ProjectCustomTheme {
            name: "Brand HC".to_string(),
            format: ThemeFileFormat::Toml,
            source: "name = \"Brand HC\"\nbase = \"high_contrast\"\n".to_string(),
            dark_source: Some("name = \"Brand HC\"\nbase = \"high_contrast_dark\"\n".to_string()),
        });

        let mut tree = ViewTree::new(build_dialog(
            &state,
            &project,
            None,
            Rc::new(|_, _| None),
            Rc::new(|_| {}),
        ))
        .expect("dialog with 4 theme files");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, preview) = tree
            .view_by_key("export-preview-code-clip")
            .expect("preview scroller");
        assert!(
            preview.height >= 150.0,
            "code preview viewport got crushed with 4 bundled theme files: {preview:?}"
        );
        assert!(
            preview.y + preview.height <= footer.y + 0.5,
            "preview overlapped footer with 4 theme files: preview={preview:?}, footer={footer:?}"
        );
    }

    #[test]
    fn export_dialog_memoizes_project_and_virtualizes_large_code_preview() {
        let state = ExportDialogState::new();
        let mut project = Project::new("LargeDemo");
        for i in 0..60 {
            project.screens[0]
                .root
                .children
                .push(WidgetNode::new(Widget::Button {
                    text: format!("Action Button {i}"),
                    variant: Default::default(),
                    icon: None,
                }));
        }
        let get_project_calls = Rc::new(Cell::new(0usize));

        let modal = build_export_dialog(
            &state,
            {
                let project = project.clone();
                let calls = Rc::clone(&get_project_calls);
                Rc::new(move || {
                    calls.set(calls.get() + 1);
                    project.clone()
                })
            },
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(|| None),
            noop_on_exported(),
            Rc::new(|_| {}),
        );

        let mut tree = ViewTree::new(
            View::new()
                .style(Style::new().width(1400.0).height(900.0))
                .child(modal),
        )
        .expect("root");
        tree.set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
        let mut ctx = lumina::InteractionContext::new();
        struct FixedMeasurer;
        impl lumina::TextMeasurer for FixedMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }
        let mut measurer = FixedMeasurer;

        state.open(Some("/tmp/lumina-export-memo"));
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("open layout");
        assert_eq!(get_project_calls.get(), 1);

        // Verify the large ui.rs preview is windowed rather than materializing
        // all lines into the overlay tree.
        let total_lines = state
            .cached_snapshot
            .borrow()
            .as_ref()
            .unwrap()
            .preview_files[0]
            .line_count;
        assert!(
            total_lines > 200,
            "expected large ui.rs, got {total_lines} lines"
        );
        fn count_views(v: &View) -> usize {
            1 + v.child_views().iter().map(count_views).sum::<usize>()
        }
        let ov_tree = &tree.overlay("export-modal").expect("export modal").tree;
        let preview_vp = ov_tree
            .id_for_key("export-preview-code-clip")
            .expect("virtual preview viewport");
        let built_rows = count_views(ov_tree.view_at(preview_vp).unwrap());
        assert!(
            built_rows < total_lines,
            "expected virtualized preview window (built {built_rows} views vs {total_lines} total lines)"
        );

        // Simulate the app runner frame loop: sync overlay components, measure
        // viewport height, scroll deep into the file, and process partial updates.
        lumina_ui::sync_components(&tree);
        lumina_ui::apply_measured_sizes(&tree);
        let _patched_after_measure = lumina_ui::process_partial_updates(&mut tree, |k, e| {
            panic!("measure patch failed for {k}: {e}");
        });
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("post-measure layout");
        let active_editor = state
            .cached_snapshot
            .borrow()
            .as_ref()
            .expect("snapshot")
            .preview_files[0]
            .editor
            .clone();
        active_editor.scroll_to_line(150, ScrollAlign::Top);
        let patched_after_scroll = lumina_ui::process_partial_updates(&mut tree, |k, e| {
            panic!("scroll patch failed for {k}: {e}");
        });
        assert!(
            patched_after_scroll >= 1,
            "scrolling export preview must patch its code_editor component inside the kept modal"
        );
        let ov_tree = &tree.overlay("export-modal").expect("export modal").tree;
        assert!(
            ov_tree.id_for_key("export-preview-row-0").is_none(),
            "line 0 should be evicted after scrolling to line 150"
        );
        assert!(
            ov_tree.id_for_key("export-preview-row-150").is_some(),
            "line 150 should be materialized after scrolling to line 150"
        );

        // Animating frames, tab switches, and output_dir edits reuse the snapshot.
        for _ in 0..4 {
            tree.update_overlay_animations(0.016);
            ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
                .expect("anim frame");
        }
        state.preview_tab.set(1);
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("tab switch");
        state.output_dir.set("/tmp/lumina-export-memo-2");
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("dir edit");
        assert_eq!(
            get_project_calls.get(),
            1,
            "project should be snapshotted once per modal open"
        );

        // Closing and reopening refreshes the snapshot.
        state.visible.set(false);
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("close");
        state.open(Some("/tmp/lumina-export-memo-2"));
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("reopen");
        assert_eq!(
            get_project_calls.get(),
            2,
            "reopening must refresh the project snapshot"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn user_owned_file_pills_wrap_within_modal_bounds() {
        let state = ExportDialogState::new();
        let mut project = Project::new("MultiLocaleDemo");
        project.i18n.fluent_enabled = true;
        project
            .i18n
            .locales
            .insert("en-US".into(), "hello = Hello\n".into());
        project
            .i18n
            .locales
            .insert("ar-SA".into(), "hello = مرحبا\n".into());
        project.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::RouteOutlet));

        let modal = build_export_dialog(
            &state,
            Rc::new(move || project.clone()),
            Rc::new(|| None),
            noop_on_exported(),
            Rc::new(|_| {}),
        );

        let mut tree = ViewTree::new(
            View::new()
                .style(Style::new().width(1400.0).height(900.0))
                .child(modal),
        )
        .expect("root");
        tree.set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
        let mut ctx = lumina::InteractionContext::new();
        struct FixedMeasurer;
        impl lumina::TextMeasurer for FixedMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }
        let mut measurer = FixedMeasurer;

        state.open(Some("/tmp/lumina-export-owned-wrap"));
        ctx.layout_frame(&mut tree, 1400.0, 900.0, 0.016, &mut measurer)
            .expect("open layout");

        let ov_tree = &tree.overlay("export-modal").expect("export modal").tree;
        let (_, header) = ov_tree.view_by_key("dialog-shell-header").expect("header");
        let modal_right = header.x + header.width;
        let (_, owned_row) = ov_tree.view_by_key("export-owned-row").expect("owned row");
        assert!(
            owned_row.x + owned_row.width <= modal_right + 0.5,
            "owned row overflowed modal: {owned_row:?} vs modal_right={modal_right}"
        );
        for key in [
            "export-pill-src/ui.rs",
            "export-pill-src/main.rs",
            "export-pill-THIRD_PARTY_NOTICES.md",
            "export-pill-src/app.rs",
            "export-pill-locales/en-US.ftl",
            "export-pill-locales/ar-SA.ftl",
            "export-pill-Cargo.toml",
            "export-pill-index.html",
            "export-pill-.gitignore",
        ] {
            let (_, pill) = ov_tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("missing pill {key}"));
            assert!(
                pill.x + pill.width <= modal_right + 0.5,
                "pill {key} overflowed modal right edge ({modal_right}): {pill:?}"
            );
            assert!(
                pill.width >= 40.0 && pill.height >= 16.0,
                "pill {key} crushed: {pill:?}"
            );
        }
        let preview_names: Vec<String> = state
            .cached_snapshot
            .borrow()
            .as_ref()
            .expect("snapshot")
            .preview_files
            .iter()
            .map(|f| f.name.clone())
            .collect();
        assert!(
            preview_names.contains(&crate::export::THIRD_PARTY_NOTICES_REL_PATH.to_string()),
            "ExportDialog preview tabs must include THIRD_PARTY_NOTICES.md: {preview_names:?}"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn export_dialog_clamps_within_720px_viewport() {
        let state = ExportDialogState::new();
        let project = Project::new("NarrowViewportExport");
        let modal = build_export_dialog(
            &state,
            Rc::new(move || project.clone()),
            Rc::new(|| None),
            noop_on_exported(),
            Rc::new(|_| {}),
        );

        let mut tree = ViewTree::new(
            View::new()
                .style(Style::new().width(720.0).height(640.0))
                .child(modal),
        )
        .expect("root");
        tree.set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
        let mut ctx = lumina::InteractionContext::new();
        struct FixedMeasurer;
        impl lumina::TextMeasurer for FixedMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }
        let mut measurer = FixedMeasurer;

        state.open(Some("/tmp/lumina-export-720"));
        ctx.layout_frame(&mut tree, 720.0, 640.0, 0.016, &mut measurer)
            .expect("720px layout");

        let ov = tree.overlay("export-modal").expect("export modal");
        let (_, header) = ov.tree.view_by_key("dialog-shell-header").expect("header");
        assert!(
            header.width <= 720.0,
            "Export dialog must clamp cleanly inside 720px viewport: {header:?}"
        );
    }
}
