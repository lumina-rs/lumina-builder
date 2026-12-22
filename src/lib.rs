//! Lumina Builder — visual UI builder for the Lumina ecosystem.
//!
//! This crate is primarily an application binary (`lumina-builder`), exposing a
//! single [`run`] entry point so external hosts (such as the WebAssembly web
//! wrapper) can embed Builder directly from crates.io. All internal editor
//! modules remain private.

mod a11y_audit;
mod a11y_report_dialog;
mod asset_sidebar;
mod assets;
mod autosave;
mod canvas;
mod custom_widgets;
mod description;
mod design_lint;
mod docs_links;
mod edit;
mod editor_ui;
mod export;
mod export_dialog;
mod flow_view;
mod focus_overlay;
mod icon_browser;
mod icons;
mod inspector;
mod keybindings;
mod keyboard_directory;
mod lint_panel;
#[cfg(not(target_arch = "wasm32"))]
mod live_connect;
mod materials;
mod materials_view;
mod palette;
mod preferences;
mod preferences_dialog;
mod preview;
mod project_file;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod proptest_project;
mod recovery_dialog;
mod ship;
mod shortcuts;
mod theme;
mod theme_editor;
mod theme_view;
mod token_inspector;
mod tokens;
mod tree_panel;
mod undo;
mod validation;
#[cfg(not(target_arch = "wasm32"))]
mod version_history;
#[cfg(not(target_arch = "wasm32"))]
mod version_history_dialog;
mod view_guide;
mod welcome;
mod widget_render;
mod workspace;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test_harness_e2e;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use lumina::{Color, Key, Signal, clone};
use lumina_ui::CustomTheme;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::theme::ThemeContext;

use crate::keyboard_directory::KeyboardDirectoryState;
use crate::preferences::{BuilderTheme, LiveAppearance, Settings};
use crate::preferences_dialog::PreferencesState;
use crate::theme::{Scheme, SizePreset, StudioTheme};
use crate::workspace::Workspace;

/// Fuzzing & regression-corpus entry point exercising `.lumina` project JSON
/// deserialization and `validation::validate`.
#[doc(hidden)]
pub fn fuzz_parse_and_validate_project(data: &[u8]) {
    if let Ok(project) = serde_json::from_slice::<description::Project>(data) {
        let _ = validation::validate(&project);
    }
}

// =============================================================================
// Theme & Preferences Helpers
// =============================================================================

fn apply_builder_theme(
    builder_theme: &BuilderTheme,
    custom_theme: Option<&CustomTheme>,
    scheme: Scheme,
    size: SizePreset,
    accent: Option<Color>,
    tooltip_delay_ms: u32,
    icons: Option<WidgetIcons>,
) {
    let tooltip_delay = std::time::Duration::from_millis(u64::from(tooltip_delay_ms));
    match builder_theme {
        BuilderTheme::Studio => {
            let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent)
                .with_tooltip_delay(tooltip_delay);
            if let Some(icons) = icons {
                theme.set_icons(icons);
            }
            ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
        }
        BuilderTheme::Builtin(name) => {
            if let Some(mut cfg) = lumina_ui::ThemeConfig::from_builtin(name) {
                size.apply_to_config(&mut cfg);
                cfg.timing.tooltip_delay = tooltip_delay;
                let mut theme = cfg.into_theme();
                if let Some(icons) = icons {
                    theme = theme.with_widget_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            } else {
                let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent)
                    .with_tooltip_delay(tooltip_delay);
                if let Some(icons) = icons {
                    theme.set_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            }
        }
        BuilderTheme::File(_) => {
            if let Some(custom) = custom_theme {
                let mut cfg = custom.config().clone();
                size.apply_to_config(&mut cfg);
                cfg.timing.tooltip_delay = tooltip_delay;
                let mut theme = cfg.into_theme();
                if let Some(icons) = icons {
                    theme = theme.with_widget_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            } else {
                let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent)
                    .with_tooltip_delay(tooltip_delay);
                if let Some(icons) = icons {
                    theme.set_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            }
        }
    }
}

/// Optional `--theme <path>` CLI override for launching with a live TOML/JSON
/// builder chrome theme file.
#[cfg(not(target_arch = "wasm32"))]
fn cli_theme_override() -> Option<String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--theme" {
            return args.next();
        }
        if let Some(path) = arg.strip_prefix("--theme=") {
            return Some(path.to_string());
        }
    }
    None
}

/// Optional positional CLI path (`.lumina` file or crate folder containing
/// one) to open immediately on startup.
#[cfg(not(target_arch = "wasm32"))]
fn cli_startup_path() -> Option<std::path::PathBuf> {
    cli_startup_path_from(std::env::args().skip(1))
}

#[cfg(not(target_arch = "wasm32"))]
fn cli_startup_path_from<I>(args: I) -> Option<std::path::PathBuf>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--theme" {
            let _ = iter.next();
            continue;
        }
        if arg.starts_with("--") {
            continue;
        }
        if !arg.is_empty() {
            return Some(std::path::PathBuf::from(arg));
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn file_stamp(path: &std::path::Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn save_preferences(appearance: &LiveAppearance, shared: &Rc<RefCell<Settings>>) {
    // Update the shared settings in place so recent projects, canvas background,
    // and workspace settings stay in sync and never clobber each other.
    let mut settings = shared.borrow_mut();
    settings.appearance.builder_theme = appearance.builder_theme.get_untracked();
    settings.appearance.scheme = appearance.to_preference();
    settings.appearance.size_preset = appearance.size_preset.get_untracked();
    if let Err(e) = settings.save() {
        eprintln!("Failed to save preferences: {e}");
    }
}

// =============================================================================
// Headless CI Accessibility Audit CLI (§4.4)
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuditOutputFormat {
    Text,
    Json,
    Html,
    Pdf,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct AuditCliArgs {
    target_path: std::path::PathBuf,
    level: a11y_audit::WcagLevel,
    fail_on: a11y_audit::AuditFailThreshold,
    format: AuditOutputFormat,
    output: Option<std::path::PathBuf>,
    baseline: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
const AUDIT_USAGE: &str = "\
Usage: lumina-builder audit <project.lumina | project-dir> [OPTIONS]

Runs a headless accessibility audit (including layout bounds) for CI pipelines.

Options:
  --level <aa|aaa>           Target WCAG conformance level (default: aa)
  --fail-on <fail|warning>   Exit code 1 threshold (default: fail)
  --format <text|json|html|pdf>
                             Report output format (default: text)
  --output, -o <path>        Write report to file instead of stdout (required for pdf)
  --baseline <report.json>   Fail only on new regressions vs a saved JSON audit report
  --help, -h                 Print this help message

Exit codes:
  0  Audit passed (or no regressions vs --baseline)
  1  Audit failed threshold or regressed vs --baseline
  2  Invalid CLI usage or project load error";

#[cfg(not(target_arch = "wasm32"))]
fn parse_audit_cli_args(args: &[String]) -> Result<Option<AuditCliArgs>, String> {
    let mut target_path: Option<std::path::PathBuf> = None;
    let mut level = a11y_audit::WcagLevel::Aa;
    let mut fail_on = a11y_audit::AuditFailThreshold::Fail;
    let mut format = AuditOutputFormat::Text;
    let mut output: Option<std::path::PathBuf> = None;
    let mut baseline: Option<std::path::PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "-h" | "--help" => return Ok(None),
            "--level" => {
                i += 1;
                let val = args.get(i).ok_or("--level requires `aa` or `aaa`")?;
                level = match val.to_ascii_lowercase().as_str() {
                    "aa" => a11y_audit::WcagLevel::Aa,
                    "aaa" => a11y_audit::WcagLevel::Aaa,
                    other => return Err(format!("invalid --level `{other}` (expected aa or aaa)")),
                };
            }
            "--fail-on" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--fail-on requires `fail` or `warning`")?;
                fail_on = match val.to_ascii_lowercase().as_str() {
                    "fail" | "error" => a11y_audit::AuditFailThreshold::Fail,
                    "warning" | "warn" => a11y_audit::AuditFailThreshold::Warning,
                    other => {
                        return Err(format!(
                            "invalid --fail-on `{other}` (expected fail or warning)"
                        ));
                    }
                };
            }
            "--format" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--format requires `text`, `json`, `html`, or `pdf`")?;
                format = match val.to_ascii_lowercase().as_str() {
                    "text" => AuditOutputFormat::Text,
                    "json" => AuditOutputFormat::Json,
                    "html" => AuditOutputFormat::Html,
                    "pdf" => AuditOutputFormat::Pdf,
                    other => {
                        return Err(format!(
                            "invalid --format `{other}` (expected text, json, html, or pdf)"
                        ));
                    }
                };
            }
            "-o" | "--output" => {
                i += 1;
                let val = args.get(i).ok_or("--output requires a file path")?;
                output = Some(std::path::PathBuf::from(val));
            }
            "--baseline" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--baseline requires a JSON report path")?;
                baseline = Some(std::path::PathBuf::from(val));
            }
            flag if flag.starts_with("--") => {
                return Err(format!("unknown option `{flag}`"));
            }
            pos => {
                if target_path.is_some() {
                    return Err(format!("unexpected extra argument `{pos}`"));
                }
                target_path = Some(std::path::PathBuf::from(pos));
            }
        }
        i += 1;
    }

    let Some(target_path) = target_path else {
        return Err("missing <project.lumina | project-dir> argument".to_string());
    };
    if format == AuditOutputFormat::Pdf && output.is_none() {
        return Err("--format pdf requires --output <path>".to_string());
    }

    Ok(Some(AuditCliArgs {
        target_path,
        level,
        fail_on,
        format,
        output,
        baseline,
    }))
}

#[cfg(not(target_arch = "wasm32"))]
fn resolve_audit_project_path(path: &std::path::Path) -> Result<std::path::PathBuf, String> {
    if path.is_dir() {
        let found = project_file::find_projects_in_dir(path)
            .map_err(|e| format!("failed to scan {}: {e}", path.display()))?;
        found
            .into_iter()
            .next()
            .ok_or_else(|| format!("no .lumina project file found in {}", path.display()))
    } else {
        Ok(path.to_path_buf())
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_headless_audit_cli(raw_args: &[String]) -> i32 {
    let parsed = match parse_audit_cli_args(raw_args) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{AUDIT_USAGE}");
            return 0;
        }
        Err(msg) => {
            eprintln!("error: {msg}\n\n{AUDIT_USAGE}");
            return 2;
        }
    };

    let project_path = match resolve_audit_project_path(&parsed.target_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 2;
        }
    };

    let project = match project_file::read_project(&project_path) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: failed to open {}: {e}", project_path.display());
            return 2;
        }
    };

    let report = a11y_audit::generate_audit_report_headless(
        &project,
        a11y_audit::AuditReportOptions {
            level: parsed.level,
            check_color_blindness: true,
        },
    );

    let comparison = if let Some(ref base_path) = parsed.baseline {
        let raw = match std::fs::read_to_string(base_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "error: failed to read baseline {}: {e}",
                    base_path.display()
                );
                return 2;
            }
        };
        let baseline_report: a11y_audit::AccessibilityAuditReport = match serde_json::from_str(&raw)
        {
            Ok(r) => r,
            Err(e) => {
                eprintln!(
                    "error: failed to parse baseline JSON {}: {e}",
                    base_path.display()
                );
                return 2;
            }
        };
        Some(a11y_audit::compare_with_baseline(&report, &baseline_report))
    } else {
        None
    };

    let write_result: Result<(), String> = match parsed.format {
        AuditOutputFormat::Text => {
            let text = a11y_audit::render_text_report(&report, comparison.as_ref());
            if let Some(ref out) = parsed.output {
                std::fs::write(out, text).map_err(|e| e.to_string())
            } else {
                print!("{text}");
                Ok(())
            }
        }
        AuditOutputFormat::Json => match a11y_audit::render_json_report(&report) {
            Ok(json) => {
                if let Some(ref out) = parsed.output {
                    std::fs::write(out, json).map_err(|e| e.to_string())
                } else {
                    println!("{json}");
                    Ok(())
                }
            }
            Err(e) => Err(e.to_string()),
        },
        AuditOutputFormat::Html => {
            let html = a11y_audit::render_html_report(&report);
            if let Some(ref out) = parsed.output {
                std::fs::write(out, html).map_err(|e| e.to_string())
            } else {
                print!("{html}");
                Ok(())
            }
        }
        AuditOutputFormat::Pdf => {
            let pdf = a11y_audit::render_pdf_report(&report);
            match parsed.output {
                Some(ref out) => std::fs::write(out, pdf).map_err(|e| e.to_string()),
                None => Err("--format pdf requires --output <path>".to_string()),
            }
        }
    };

    if let Err(e) = write_result {
        eprintln!("error: failed to write audit report: {e}");
        return 2;
    }

    let failed = match &comparison {
        Some(cmp) => cmp.has_regressions(parsed.fail_on),
        None => report.fails_threshold(parsed.fail_on),
    };
    if failed { 1 } else { 0 }
}

// =============================================================================
// Entry Point
// =============================================================================

/// Launches Lumina Builder on desktop or in the browser (WebAssembly + WebGPU).
///
/// On desktop targets, handles CLI flags (`audit`, `--theme`, and an optional
/// startup `.lumina` file or project directory) before opening the interactive
/// workspace window.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(not(target_arch = "wasm32"))]
    autosave::init_local_utc_offset();

    #[cfg(not(target_arch = "wasm32"))]
    {
        let cli_args: Vec<String> = std::env::args().skip(1).collect();
        if cli_args
            .first()
            .is_some_and(|a| a == "audit" || a == "--audit")
        {
            let code = run_headless_audit_cli(&cli_args[1..]);
            std::process::exit(code);
        }
    }

    let settings = Settings::load();

    // ── State signals ───────────────────────────────────────────────────
    let appearance = LiveAppearance::from_settings(&settings);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(theme_path) = cli_theme_override() {
        appearance.set_builder_theme(BuilderTheme::File(theme_path));
    }
    let widget_icons: Rc<Cell<Option<WidgetIcons>>> = Rc::new(Cell::new(None));

    // ── Shared Settings & Preferences ───────────────────────────────────
    let shared_settings = Rc::new(RefCell::new(settings.clone()));
    let settings_revision = Signal::new(0u64);
    let prefs_state = PreferencesState::with_shared(
        shared_settings.clone(),
        settings_revision,
        appearance.clone(),
    );

    // ── Keybindings & Keyboard directory ───────────────────────────────
    let actions = keybindings::default_registry();
    let saved_overrides = keybindings::load_overrides();
    if !saved_overrides.is_empty() {
        for (winner, displaced) in actions.apply_overrides(&saved_overrides) {
            eprintln!(
                "Keybinding conflict at startup: custom `{winner}` displaced default `{displaced}` (unbound)."
            );
        }
    }
    let kbd_state = KeyboardDirectoryState::with_actions(actions.clone());

    // ── Workspace ───────────────────────────────────────────────────────
    // Start with a blank Untitled project — the welcome screen offers
    // "Try the Sample" as an explicit action for users who want the demo.
    let initial_project = description::Project::new("Untitled");
    let ws = Workspace::new(
        initial_project,
        prefs_state.clone(),
        kbd_state.clone(),
        settings,
    );

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(startup_path) = cli_startup_path() {
        if ws.open_path_or_folder(&startup_path) {
            ws.welcome.visible.set(false);
        }
    } else if !ws.recovery_dialog.visible.get_untracked()
        && shared_settings.borrow().project.reopen_last_project
    {
        let last_path = shared_settings
            .borrow()
            .project
            .recent_projects
            .first()
            .map(|r| std::path::PathBuf::from(&r.path));
        if let Some(path) = last_path
            && path.exists()
            && ws.open_path(&path)
        {
            ws.welcome.visible.set(false);
        }
    }

    let app = build_workspace_app(WorkspaceAppContext {
        ws,
        appearance,
        actions,
        prefs_state,
        kbd_state,
        shared_settings,
        widget_icons,
    });

    app.run()?;

    Ok(())
}

struct WorkspaceAppContext {
    ws: Workspace,
    appearance: LiveAppearance,
    actions: lumina_ui::ActionRegistry,
    prefs_state: PreferencesState,
    kbd_state: KeyboardDirectoryState,
    shared_settings: Rc<RefCell<Settings>>,
    widget_icons: Rc<Cell<Option<WidgetIcons>>>,
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn build_test_workspace_app(
    project: description::Project,
    width: u32,
    height: u32,
    recovery_dir: std::path::PathBuf,
) -> (Workspace, lumina_ui::AppBuilder) {
    let mut settings = Settings::default();
    settings.project.show_welcome_on_startup = false;
    settings.layout.window_width = width;
    settings.layout.window_height = height;
    settings.layout.window_maximized = false;

    let appearance = LiveAppearance::from_settings(&settings);
    let widget_icons = Rc::new(Cell::new(Some(WidgetIcons::builtin())));
    let shared_settings = Rc::new(RefCell::new(settings.clone()));
    let settings_revision = Signal::new(0u64);
    let prefs_state = PreferencesState::with_shared(
        shared_settings.clone(),
        settings_revision,
        appearance.clone(),
    );
    let actions = keybindings::default_registry();
    let kbd_state = KeyboardDirectoryState::with_actions(actions.clone());
    let ws = Workspace::new_with_recovery_store(
        project,
        prefs_state.clone(),
        kbd_state.clone(),
        settings,
        crate::autosave::RecoveryStore::new(recovery_dir),
    );
    // Match `on_setup` viewport centering (CPU `TestHarness` skips GPU `on_setup`).
    let est_viewport_w = width as f32 * (1.0 - 0.15) * 0.75;
    let est_viewport_h = height as f32 - 60.0;
    ws.canvas.center_in_viewport(est_viewport_w, est_viewport_h);

    let app = build_workspace_app(WorkspaceAppContext {
        ws: ws.clone(),
        appearance,
        actions,
        prefs_state,
        kbd_state,
        shared_settings,
        widget_icons,
    });
    (ws, app)
}

fn build_workspace_app(ctx: WorkspaceAppContext) -> lumina_ui::AppBuilder {
    let WorkspaceAppContext {
        ws,
        appearance,
        actions,
        prefs_state,
        kbd_state,
        shared_settings,
        widget_icons,
    } = ctx;

    // ── App ─────────────────────────────────────────────────────────────
    let saved_layout = shared_settings.borrow().layout.clamped();
    let last_window_geometry = Rc::new(std::cell::Cell::new((
        saved_layout.window_width,
        saved_layout.window_height,
        saved_layout.window_maximized,
    )));
    let app = lumina_ui::app("Lumina Builder")
        .with_actions(actions.clone())
        .size(saved_layout.window_width, saved_layout.window_height)
        .maximized(saved_layout.window_maximized)
        .min_size(800, 500)
        .scroll(false);

    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_file_drop({
        let ws = ws.clone();
        let mut handler = lumina::FileDropHandler::new()
            .accept_extensions(crate::assets::SUPPORTED_IMAGE_EXTENSIONS);
        move |event| match event {
            lumina_ui::FileDropEvent::Hovered { path } => {
                handler.on_hover(0.0, 0.0, vec![path]);
                if let Some(paths) = handler.state().paths()
                    && let Some(first) = paths.first()
                {
                    let name = first
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("image")
                        .to_string();
                    if ws.mode.get_untracked() == crate::materials_view::WorkspaceMode::Distribute {
                        ws.distribute_view.set_file_drop_hover(Some(name));
                    } else {
                        ws.canvas.file_drop_hover.set(Some(name));
                    }
                }
            }
            lumina_ui::FileDropEvent::Cancelled => {
                handler.on_leave();
                ws.canvas.file_drop_hover.set(None);
                ws.distribute_view.set_file_drop_hover(None);
            }
            lumina_ui::FileDropEvent::Dropped { path } => {
                ws.canvas.file_drop_hover.set(None);
                ws.distribute_view.set_file_drop_hover(None);
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("lumina-trace"))
                {
                    ws.live_connect.load_trace_file(&path);
                } else {
                    handler.on_drop(0.0, 0.0, vec![path]);
                    if let Some((_, _, paths)) = handler.take_dropped() {
                        ws.handle_dropped_images(paths);
                    }
                }
            }
            _ => {}
        }
    });

    let app = app
        .on_key_event(clone!(
            [ws.canvas.space_held => space_held, ws.canvas.pan_dragging => pan_dragging],
            move |key, pressed, _mods| {
                // Only clear pan-hold on release here; press activation lives in
                // `on_shortcut_key` so typing Space in text inputs or pressing
                // Space on focused buttons never triggers canvas pan mode.
                if key == Key::Space && !pressed {
                    if space_held.get_untracked() {
                        space_held.set(false);
                    }
                    if pan_dragging.get_untracked() {
                        pan_dragging.set(false);
                    }
                }
            }
        ))
        .on_shortcut_key(clone!([ws, actions], move |key, mods| {
            if ws.keyboard_directory.handle_key_capture(key, mods) {
                return true;
            }
            if ws.inspector.commit_recorded_shortcut(key, mods) {
                return true;
            }
            if ws.has_open_modal() {
                return false;
            }
            if ws.preview.active.get_untracked() {
                if actions.matches_action(
                    keybindings::CANVAS_PREVIEW,
                    key,
                    mods.ctrl,
                    mods.shift,
                    mods.alt,
                    mods.meta,
                ) || actions.matches_action(
                    keybindings::VIEW_CYCLE_COLOR_VISION,
                    key,
                    mods.ctrl,
                    mods.shift,
                    mods.alt,
                    mods.meta,
                ) || actions.matches_action(
                    keybindings::APP_QUIT,
                    key,
                    mods.ctrl,
                    mods.shift,
                    mods.alt,
                    mods.meta,
                ) {
                    return false;
                }
                ws.preview.handle_shortcut_key(key, mods);
                return true;
            }
            if key == Key::Space && mods.is_empty() && ws.is_screens_canvas_active() {
                if !ws.canvas.space_held.get_untracked() {
                    ws.canvas.space_held.set(true);
                }
                return true;
            }
            false
        }))
        .on_setup(clone!(
            [appearance, widget_icons, ws.canvas => canvas],
            move |cx| {
                let icons = WidgetIcons::current();
                widget_icons.set(icons);
                apply_builder_theme(
                    &appearance.builder_theme.get_untracked(),
                    appearance
                        .custom_chrome_theme
                        .get_untracked()
                        .as_ref()
                        .map(|loaded| &loaded.theme),
                    appearance.scheme.get_untracked(),
                    appearance.size_preset.get_untracked(),
                    appearance.accent_color.get_untracked(),
                    appearance.tooltip_delay_ms.get_untracked(),
                    icons,
                );

                // Center the artboard in the estimated canvas viewport area.
                // The canvas occupies the center of a split layout:
                //   outer_ratio=0.15 (left sidebar), inner_ratio=0.75 (canvas portion)
                let (window_w, window_h) = cx.size();
                let est_viewport_w = window_w * (1.0 - 0.15) * 0.75;
                let est_viewport_h = window_h - 60.0;
                canvas.center_in_viewport(est_viewport_w, est_viewport_h);
            }
        ))
        // ── Theme actions ──────────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::VIEW_CYCLE_THEME),
            clone!([appearance, shared_settings, widget_icons, ws], move || {
                if ws.has_open_modal() {
                    return;
                }
                if appearance.builder_theme.get_untracked() != BuilderTheme::Studio {
                    ws.show_info_toast(
                        "Scheme cycling applies to the Studio theme (change builder theme in Preferences).",
                    );
                    return;
                }
                appearance.scheme.update(|s| *s = s.next());
                appearance.manual_override.set(true);
                apply_builder_theme(
                    &BuilderTheme::Studio,
                    None,
                    appearance.scheme.get_untracked(),
                    appearance.size_preset.get_untracked(),
                    appearance.accent_color.get_untracked(),
                    appearance.tooltip_delay_ms.get_untracked(),
                    widget_icons.get(),
                );
                save_preferences(&appearance, &shared_settings);
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_CYCLE_ARTBOARD_PRESET),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.cycle_preset();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_FLIP_ARTBOARD_ORIENTATION),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.flip_active_artboard_orientation();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_UI_SCALE_UP),
            clone!([appearance, shared_settings, widget_icons, ws], move || {
                if ws.has_open_modal() {
                    return;
                }
                let current = appearance.size_preset.get_untracked();
                let next = current.next();
                if next != current {
                    appearance.size_preset.set(next);
                    apply_builder_theme(
                        &appearance.builder_theme.get_untracked(),
                        appearance
                            .custom_chrome_theme
                            .get_untracked()
                            .as_ref()
                            .map(|loaded| &loaded.theme),
                        appearance.scheme.get_untracked(),
                        next,
                        appearance.accent_color.get_untracked(),
                        appearance.tooltip_delay_ms.get_untracked(),
                        widget_icons.get(),
                    );
                    save_preferences(&appearance, &shared_settings);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_UI_SCALE_DOWN),
            clone!([appearance, shared_settings, widget_icons, ws], move || {
                if ws.has_open_modal() {
                    return;
                }
                let current = appearance.size_preset.get_untracked();
                let prev = current.prev();
                if prev != current {
                    appearance.size_preset.set(prev);
                    apply_builder_theme(
                        &appearance.builder_theme.get_untracked(),
                        appearance
                            .custom_chrome_theme
                            .get_untracked()
                            .as_ref()
                            .map(|loaded| &loaded.theme),
                        appearance.scheme.get_untracked(),
                        prev,
                        appearance.accent_color.get_untracked(),
                        appearance.tooltip_delay_ms.get_untracked(),
                        widget_icons.get(),
                    );
                    save_preferences(&appearance, &shared_settings);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::APP_QUIT),
            clone!([kbd_state => kbd], move || {
                if !kbd.is_capturing() {
                    #[cfg(not(target_arch = "wasm32"))]
                    lumina_ui::request_close();
                }
            }),
        )
        // ── File actions ───────────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::FILE_NEW),
            clone!([ws], move || {
                let from_welcome = ws.is_only_welcome_modal_open();
                if (!ws.has_open_modal() || from_welcome) && ws.new_project() && from_welcome {
                    ws.welcome.visible.set(false);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::FILE_OPEN),
            clone!([ws], move || {
                let from_welcome = ws.is_only_welcome_modal_open();
                if (!ws.has_open_modal() || from_welcome) && ws.open_project() && from_welcome {
                    ws.welcome.visible.set(false);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::FILE_SAVE),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.save();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::FILE_SAVE_AS),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.save_as();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::FILE_EXPORT),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.open_export();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::FILE_VERSION_HISTORY),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    #[cfg(not(target_arch = "wasm32"))]
                    ws.show_version_history();
                    #[cfg(target_arch = "wasm32")]
                    let _ = &ws;
                }
            }),
        )
        // ── Preferences action ─────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::APP_PREFERENCES),
            clone!([ws, prefs_state => prefs], move || {
                if prefs.visible.get_untracked() {
                    // Closing via shortcut acts like Cancel — revert to snapshot.
                    prefs.cancel();
                } else if !ws.has_open_modal() {
                    prefs.visible.set(true);
                }
            }),
        )
        // ── Undo/Redo actions ──────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::EDIT_UNDO),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.undo();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_REDO),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.redo();
                }
            }),
        )
        // ── Canvas & workspace editing actions ─────────────────────────
        .action(
            keybindings::spec_for(keybindings::EDIT_DELETE),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.delete_selected(),
                    materials_view::WorkspaceMode::Flow => {
                        if !ws.flow_view.delete_selected_edge()
                            && let flow_view::FlowSelection::Screen(idx) =
                                ws.flow_view.selection.get_untracked()
                        {
                            ws.delete_screen(idx);
                            ws.flow_view.selection.set(flow_view::FlowSelection::None);
                        }
                    }
                    materials_view::WorkspaceMode::Materials => ws.materials_view.delete_selected(),
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_CUT),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.cut_selected();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_COPY),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.copy_selected();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_PASTE),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.paste();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_DUPLICATE),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.duplicate_selected(),
                    materials_view::WorkspaceMode::Flow => {
                        if let flow_view::FlowSelection::Screen(idx) =
                            ws.flow_view.selection.get_untracked()
                        {
                            ws.duplicate_screen(idx);
                        }
                    }
                    materials_view::WorkspaceMode::Materials => {
                        ws.materials_view.duplicate_selected()
                    }
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_SELECT_ALL),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.select_all();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_TOGGLE_LOCK),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.toggle_lock_selected();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::EDIT_TOGGLE_HIDE),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.toggle_hide_selected();
                }
            }),
        )
        // ── Workspace mode switchers ───────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::WORKSPACE_SCREENS),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.switch_mode(materials_view::WorkspaceMode::Screens);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::WORKSPACE_FLOW),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.switch_mode(materials_view::WorkspaceMode::Flow);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::WORKSPACE_THEME),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.switch_mode(materials_view::WorkspaceMode::Theme);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::WORKSPACE_MATERIALS),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.switch_mode(materials_view::WorkspaceMode::Materials);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::WORKSPACE_DISTRIBUTE),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.switch_mode(materials_view::WorkspaceMode::Distribute);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::CANVAS_WRAP),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.wrap_selected();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::CANVAS_UNWRAP),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.unwrap_selected();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::CANVAS_CREATE_COMPONENT),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.create_component_from_selection();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::CANVAS_DETACH_INSTANCE),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.detach_selected_instances();
                }
            }),
        )
        // ── Canvas & Flow zoom actions ─────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::VIEW_ZOOM_IN),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.zoom_in(),
                    materials_view::WorkspaceMode::Flow => ws.flow_view.zoom_in(),
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_ZOOM_OUT),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.zoom_out(),
                    materials_view::WorkspaceMode::Flow => ws.flow_view.zoom_out(),
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_ZOOM_FIT),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.zoom_to_fit(),
                    materials_view::WorkspaceMode::Flow => ws.flow_view.fit_view(),
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_ZOOM_100),
            clone!([ws], move || {
                if ws.has_open_modal() || ws.is_live_connect_active() {
                    return;
                }
                match ws.mode.get_untracked() {
                    materials_view::WorkspaceMode::Screens => ws.canvas.zoom_to_100(),
                    materials_view::WorkspaceMode::Flow => ws.flow_view.zoom_to_100(),
                    _ => {}
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_ZOOM_SELECTION),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.zoom_to_selection();
                }
            }),
        )
        // ── Search & Preview ───────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::CANVAS_SEARCH),
            clone!([ws], move || {
                if ws.search_visible.get_untracked() || !ws.has_open_modal() {
                    ws.toggle_search();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::CANVAS_PREVIEW),
            clone!([ws], move || {
                if !ws.has_open_modal() {
                    ws.toggle_preview();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::PREVIEW_CYCLE_STATES),
            clone!([ws], move || {
                if ws.preview.active.get_untracked() {
                    let _ = ws.preview.cycle_visible_states();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_FOCUS_OVERLAY),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && ws.is_screens_canvas_active()
                    && !ws.preview.active.get_untracked()
                {
                    ws.canvas.toggle_focus_overlay();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_FOCUS_PREV),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && ws.is_screens_canvas_active()
                    && !ws.preview.active.get_untracked()
                    && ws.canvas.focus_overlay.get_untracked()
                {
                    ws.canvas.step_focus_stop(true);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_FOCUS_NEXT),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && ws.is_screens_canvas_active()
                    && !ws.preview.active.get_untracked()
                    && ws.canvas.focus_overlay.get_untracked()
                {
                    ws.canvas.step_focus_stop(false);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_CYCLE_COLOR_VISION),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && (ws.preview.active.get_untracked() || ws.is_screens_canvas_active())
                {
                    ws.cycle_color_vision();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_A11Y_REPORT),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.open_a11y_report();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_DESIGN_LINT),
            clone!([ws], move || {
                if !ws.has_open_modal() && !ws.preview.active.get_untracked() {
                    ws.lint_panel.toggle();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_LINT_BADGES),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && ws.is_screens_canvas_active()
                    && !ws.preview.active.get_untracked()
                {
                    ws.toggle_lint_badges();
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::VIEW_CANVAS_GRID),
            clone!([ws], move || {
                if !ws.has_open_modal()
                    && ws.is_screens_canvas_active()
                    && !ws.preview.active.get_untracked()
                {
                    ws.toggle_canvas_grid();
                }
            }),
        )
        // ── Escape (global — fires even when a text input has focus) ──
        // Priority: keybinding capture > inspector shortcut record > search palette >
        // live preview > screen rename > tree panel rename > open modal (handled by Modal) >
        // popovers / overlays / Live Connect selection / canvas pan tool / selection clear.
        .action(
            keybindings::spec_for(keybindings::CANVAS_DISMISS),
            clone!([ws], move || {
                if ws.keyboard_directory.is_capturing() {
                    ws.keyboard_directory.cancel_capture();
                } else if ws.inspector.recording_shortcut.get_untracked().is_some() {
                    ws.inspector.cancel_shortcut_recording();
                } else if ws.search_visible.get_untracked() {
                    ws.close_search();
                } else if ws.preview.active.get_untracked() {
                    ws.preview.handle_escape();
                } else if ws.screen_rename_target.get_untracked().is_some() {
                    ws.cancel_screen_rename();
                } else if ws.tree_panel.rename_target.get_untracked().is_some() {
                    ws.tree_panel.cancel_rename();
                } else if ws.has_open_modal() {
                    // Active modal owns Escape dismissal; never dismiss background overlays behind it.
                } else if ws.a11y_sim_popover_open.get_untracked() {
                    ws.a11y_sim_popover_open.set(false);
                } else if ws.is_live_connect_active() {
                    #[cfg(not(target_arch = "wasm32"))]
                    if ws.live_connect.selected_id.get_untracked().is_some() {
                        ws.live_connect.select_node(None);
                    }
                } else if ws.canvas.focus_overlay.get_untracked()
                    && ws.is_screens_canvas_active()
                {
                    ws.canvas.set_focus_overlay(false);
                } else if ws.is_screens_canvas_active() {
                    if ws.canvas.tool_mode.get_untracked() == canvas::ToolMode::Pan {
                        ws.canvas.tool_mode.set(canvas::ToolMode::Select);
                    } else if !ws.canvas.selection.get_untracked().is_empty() {
                        ws.canvas.selection.update(|s| s.clear());
                    }
                } else {
                    match ws.mode.get_untracked() {
                        materials_view::WorkspaceMode::Flow => ws.flow_view.handle_escape(),
                        materials_view::WorkspaceMode::Theme => ws.theme_view.handle_escape(),
                        materials_view::WorkspaceMode::Materials => {
                            ws.materials_view.handle_escape()
                        }
                        _ => {}
                    }
                }
            }),
        )
        // ── Tool mode actions ──────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::TOOLS_SELECT),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.tool_mode.set(canvas::ToolMode::Select);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::TOOLS_HAND),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.tool_mode.set(canvas::ToolMode::Pan);
                }
            }),
        )
        // ── Alignment actions ──────────────────────────────────────────
        .action(
            keybindings::spec_for(keybindings::ALIGN_LEFT),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::Left);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_RIGHT),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::Right);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_TOP),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::Top);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_BOTTOM),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::Bottom);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_CENTER_H),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::CenterH);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_CENTER_V),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::CenterV);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_DISTRIBUTE_H),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::DistributeH);
                }
            }),
        )
        .action(
            keybindings::spec_for(keybindings::ALIGN_DISTRIBUTE_V),
            clone!([ws], move || {
                if !ws.has_open_modal() && ws.is_screens_canvas_active() {
                    ws.canvas.align_selected(canvas::AlignAction::DistributeV);
                }
            }),
        )
        // ── Keyboard shortcut directory & View Guide ────────────────────
        .action(
            keybindings::spec_for(keybindings::APP_VIEW_GUIDE),
            clone!([ws, kbd_state => kbd], move || {
                if kbd.is_capturing() || ws.has_open_modal() {
                    return;
                }
                ws.toggle_active_view_guide();
            }),
        )
        .action(
            keybindings::spec_for(keybindings::APP_KEYBOARD_DIRECTORY),
            clone!([ws, kbd_state => kbd], move || {
                if kbd.is_capturing() {
                    return;
                }
                let is_open = kbd.visible.get_untracked();
                if is_open {
                    kbd.close();
                } else if !ws.has_open_modal() {
                    kbd.open();
                }
            }),
        )
        // ── Build UI ────────────────────────────────────────────────────
        .build(clone!([appearance, widget_icons, ws, last_window_geometry], move |cx| {
            #[cfg(target_arch = "wasm32")]
            let _ = &last_window_geometry;
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(win) = cx.window() {
                let inner = win.inner_size();
                let sf = win.scale_factor().max(0.5);
                let w = (f64::from(inner.width) / sf).round() as u32;
                let h = (f64::from(inner.height) / sf).round() as u32;
                let is_max = win.is_maximized();
                if w >= 800 && h >= 500 {
                    last_window_geometry.set((w, h, is_max));
                }
            }
            let bt = appearance.builder_theme.get();
            let custom = appearance.custom_chrome_theme.get();
            let preview = appearance.preview_chrome_theme.get();
            let s = appearance.scheme.get();
            let sp = appearance.size_preset.get();
            let accent = appearance.accent_color.get();
            let tooltip_delay_ms = appearance.tooltip_delay_ms.get();
            let icons = widget_icons.get();
            if let Some(ref preview_loaded) = preview {
                apply_builder_theme(
                    &BuilderTheme::File(String::new()),
                    Some(&preview_loaded.theme),
                    s,
                    sp,
                    accent,
                    tooltip_delay_ms,
                    icons,
                );
            } else {
                apply_builder_theme(
                    &bt,
                    custom.as_ref().map(|loaded| &loaded.theme),
                    s,
                    sp,
                    accent,
                    tooltip_delay_ms,
                    icons,
                );
            }

            // Subscribe to file_revision so the title updates on save, open,
            // new, and dirty-state transitions. Project is read untracked —
            // per-edit rebuilds are handled by individual panel components.
            let _ = ws.file_revision.get();
            cx.set_title(&ws.window_title());

            #[cfg(not(target_arch = "wasm32"))]
            ws.live_connect
                .install_main_thread_sender(cx.main_thread_sender());

            ws.build()
        }))
        .after_layout(clone!([ws.canvas => canvas], move |tree| {
            canvas.sync_selection_overlay(tree);
            canvas.sync_lint_overlay(tree);
            canvas.sync_focus_overlay(tree);
        }));

    // Live-reload external `.theme.toml` / `.theme.json` files for both the
    // builder chrome and any imported app theme when edited on disk.
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_interval(std::time::Duration::from_millis(500), {
        let appearance = appearance.clone();
        let ws = ws.clone();
        let mut last_chrome: Option<(String, Option<(std::time::SystemTime, u64)>)> = None;
        let mut last_app: Option<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)> = None;
        let mut last_dirty: bool = false;
        move || {
            let dirty = ws.is_dirty();
            if dirty != last_dirty {
                last_dirty = dirty;
                ws.file_revision.update(|r| *r += 1);
            }
            if let BuilderTheme::File(path_str) = appearance.builder_theme.get_untracked()
                && !path_str.trim().is_empty()
            {
                let stamp = file_stamp(std::path::Path::new(path_str.trim()));
                let changed = match &last_chrome {
                    Some((prev_path, prev_stamp)) if prev_path == &path_str => *prev_stamp != stamp,
                    _ => false,
                };
                last_chrome = Some((path_str.clone(), stamp));
                if changed && stamp.is_some() {
                    match appearance.load_chrome_theme_file(&path_str) {
                        Ok(name) => {
                            ws.show_info_toast(&format!("Reloaded builder theme \"{name}\""))
                        }
                        Err(e) => ws.show_error_toast(&format!("Theme reload error: {e}")),
                    }
                }
            } else {
                last_chrome = None;
            }

            if let Some(app_path) = ws.app_theme_source_path() {
                let stamp = file_stamp(&app_path);
                let changed = match &last_app {
                    Some((prev_path, prev_stamp)) if prev_path == &app_path => *prev_stamp != stamp,
                    _ => false,
                };
                last_app = Some((app_path.clone(), stamp));
                if changed && stamp.is_some() {
                    ws.reload_app_theme_from_path(&app_path);
                }
            } else {
                last_app = None;
            }

            ws.sync_custom_widgets();
        }
    });

    // Drain background `cargo-ship` build events into the reactive Distribute UI
    // and status bar at 10 Hz (no-ops immediately when no build is running).
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_interval(
        std::time::Duration::from_millis(100),
        clone!([ws], move || ws.drain_build_runner()),
    );

    // Advance the autosave debounce/interval scheduler at 1 Hz on both desktop
    // and web. Changes to Preferences > Projects apply immediately.
    let app = app.on_interval(
        std::time::Duration::from_secs(1),
        clone!([ws], move || ws.tick_autosave()),
    );

    // Quit (including macOS ⌘Q and App Menu → Quit) asks for the same close the
    // window's close button does, so this one handler stands between any of
    // them and unsaved work.
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_close(clone!([ws, last_window_geometry], move || {
        if !ws.confirm_quit() {
            return false;
        }
        let (w, h, maximized) = last_window_geometry.get();
        ws.persist_layout_settings(w, h, maximized);
        true
    }));

    // On web, guard tab close / navigation with the browser's native
    // `beforeunload` prompt whenever unsaved edits exist (no-op on native).
    app.on_before_unload(move || ws.before_unload_decision())
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use super::cli_startup_path_from;
    use std::path::PathBuf;

    #[test]
    fn cli_startup_path_ignores_theme_flag_and_takes_positional_path() {
        assert_eq!(cli_startup_path_from(Vec::<String>::new()), None);
        assert_eq!(
            cli_startup_path_from(["--theme".into(), "studio.toml".into()]),
            None
        );
        assert_eq!(
            cli_startup_path_from(["--theme".into(), "studio.toml".into(), "./my-app".into(),]),
            Some(PathBuf::from("./my-app"))
        );
        assert_eq!(
            cli_startup_path_from([
                "--theme=studio.toml".into(),
                "./my-app/my-app.lumina".into(),
            ]),
            Some(PathBuf::from("./my-app/my-app.lumina"))
        );
    }

    #[test]
    fn headless_audit_cli_parses_flags_and_detects_regressions_and_writes_reports() {
        let parsed = super::parse_audit_cli_args(&[
            "demo.lumina".into(),
            "--level".into(),
            "aaa".into(),
            "--fail-on".into(),
            "warning".into(),
            "--format".into(),
            "html".into(),
            "--output".into(),
            "out.html".into(),
        ])
        .expect("parse ok")
        .expect("some args");
        assert_eq!(parsed.level, crate::a11y_audit::WcagLevel::Aaa);
        assert_eq!(
            parsed.fail_on,
            crate::a11y_audit::AuditFailThreshold::Warning
        );
        assert_eq!(parsed.format, super::AuditOutputFormat::Html);

        // End-to-end headless run on a temporary project file.
        let tmp_dir =
            std::env::temp_dir().join(format!("lumina-a11y-cli-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).expect("mkdir");

        let mut clean_proj = crate::description::Project::new("CleanApp");
        clean_proj.screens[0]
            .root
            .children
            .push(crate::description::WidgetNode::new(
                crate::description::Widget::Button {
                    text: "Save".into(),
                    variant: crate::description::ButtonVariant::Primary,
                    icon: None,
                },
            ));
        let proj_path = tmp_dir.join("clean.lumina");
        crate::project_file::write_project(&proj_path, &clean_proj).expect("write clean");

        let baseline_json = tmp_dir.join("baseline.json");
        let html_out = tmp_dir.join("report.html");
        let pdf_out = tmp_dir.join("report.pdf");

        // Clean project passes AA and writes baseline JSON, HTML, and PDF.
        assert_eq!(
            super::run_headless_audit_cli(&[
                proj_path.to_string_lossy().into_owned(),
                "--format".into(),
                "json".into(),
                "--output".into(),
                baseline_json.to_string_lossy().into_owned(),
            ]),
            0
        );
        assert_eq!(
            super::run_headless_audit_cli(&[
                proj_path.to_string_lossy().into_owned(),
                "--format".into(),
                "html".into(),
                "--output".into(),
                html_out.to_string_lossy().into_owned(),
            ]),
            0
        );
        assert_eq!(
            super::run_headless_audit_cli(&[
                proj_path.to_string_lossy().into_owned(),
                "--format".into(),
                "pdf".into(),
                "--output".into(),
                pdf_out.to_string_lossy().into_owned(),
            ]),
            0
        );
        assert!(
            std::fs::read_to_string(&html_out)
                .unwrap()
                .contains("CleanApp")
        );
        assert!(std::fs::read(&pdf_out).unwrap().starts_with(b"%PDF-1.4"));

        // Adding a mouse-only clickable panel causes exit code 1 vs baseline.
        let mut regressed = clean_proj;
        regressed.screens[0].root.children.push(
            crate::description::WidgetNode::new(crate::description::Widget::Panel { glass: None })
                .with_event("on_click", "TapCard"),
        );
        let reg_path = tmp_dir.join("regressed.lumina");
        crate::project_file::write_project(&reg_path, &regressed).expect("write regressed");

        assert_eq!(
            super::run_headless_audit_cli(&[
                reg_path.to_string_lossy().into_owned(),
                "--baseline".into(),
                baseline_json.to_string_lossy().into_owned(),
                "--fail-on".into(),
                "warning".into(),
            ]),
            1
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
