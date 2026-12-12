//! Lumina Builder — visual UI builder for the Lumina ecosystem.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![cfg_attr(not(test), deny(clippy::expect_used))]
#![cfg_attr(not(test), deny(clippy::panic))]

mod asset_sidebar;
mod assets;
mod autosave;
mod canvas;
mod description;
mod edit;
mod export;
mod export_dialog;
mod flow_view;
mod icon_browser;
mod icons;
mod inspector;
mod keyboard_directory;
mod materials;
mod materials_view;
mod palette;
mod preferences;
mod preferences_dialog;
mod preview;
mod project_file;
mod recovery_dialog;
mod ship;
mod shortcuts;
mod theme;
mod theme_editor;
mod theme_view;
mod tree_panel;
mod undo;
mod validation;
#[cfg(not(target_arch = "wasm32"))]
mod version_history;
#[cfg(not(target_arch = "wasm32"))]
mod version_history_dialog;
mod view_guide;
mod welcome;
mod workspace;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use lumina::{Color, Key, Signal};
use lumina_ui::CustomTheme;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::theme::ThemeContext;

use crate::keyboard_directory::KeyboardDirectoryState;
use crate::preferences::{BuilderTheme, LiveAppearance, Settings};
use crate::preferences_dialog::PreferencesState;
use crate::theme::{Scheme, SizePreset, StudioTheme};
use crate::workspace::Workspace;

// =============================================================================
// Theme & Preferences Helpers
// =============================================================================

fn apply_builder_theme(
    builder_theme: &BuilderTheme,
    custom_theme: Option<&CustomTheme>,
    scheme: Scheme,
    size: SizePreset,
    accent: Option<Color>,
    icons: Option<WidgetIcons>,
) {
    match builder_theme {
        BuilderTheme::Studio => {
            let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent);
            if let Some(icons) = icons {
                theme.set_icons(icons);
            }
            ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
        }
        BuilderTheme::Builtin(name) => {
            if let Some(mut cfg) = lumina_ui::ThemeConfig::from_builtin(name) {
                size.apply_to_config(&mut cfg);
                let mut theme = cfg.into_theme();
                if let Some(icons) = icons {
                    theme = theme.with_widget_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            } else {
                let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent);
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
                let mut theme = cfg.into_theme();
                if let Some(icons) = icons {
                    theme = theme.with_widget_icons(icons);
                }
                ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
            } else {
                let mut theme = StudioTheme::from_scheme_with_accent(scheme, size, accent);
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
// Entry Point
// =============================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Settings::load();

    // ── State signals ───────────────────────────────────────────────────
    let appearance = LiveAppearance::from_settings(&settings);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(theme_path) = cli_theme_override() {
        appearance.set_builder_theme(BuilderTheme::File(theme_path));
    }
    let builder_theme = appearance.builder_theme.clone();
    let custom_chrome_theme = appearance.custom_chrome_theme.clone();
    let scheme = appearance.scheme.clone();
    let size_preset = appearance.size_preset.clone();
    let accent_color = appearance.accent_color.clone();
    let widget_icons: Rc<Cell<Option<WidgetIcons>>> = Rc::new(Cell::new(None));

    // ── Shared Settings & Preferences ───────────────────────────────────
    let shared_settings = Rc::new(RefCell::new(settings.clone()));
    let settings_revision = Signal::new(0u64);
    let prefs_state = PreferencesState::with_shared(
        shared_settings.clone(),
        settings_revision,
        appearance.clone(),
    );

    // ── Keyboard directory ─────────────────────────────────────────────
    let kbd_state = KeyboardDirectoryState::new();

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

    // ── App ─────────────────────────────────────────────────────────────
    let app = lumina_ui::app("Lumina Builder")
        .maximized(true)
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
                    ws.canvas.file_drop_hover.set(Some(name));
                }
            }
            lumina_ui::FileDropEvent::Cancelled => {
                handler.on_leave();
                ws.canvas.file_drop_hover.set(None);
            }
            lumina_ui::FileDropEvent::Dropped { path } => {
                handler.on_drop(0.0, 0.0, vec![path]);
                ws.canvas.file_drop_hover.set(None);
                if let Some((_, _, paths)) = handler.take_dropped() {
                    ws.handle_dropped_images(paths);
                }
            }
        }
    });

    let app = app
        .on_key_event({
            let space_held = ws.canvas.space_held.clone();
            let pan_dragging = ws.canvas.pan_dragging.clone();
            move |key, pressed, _mods| {
                if key == Key::Space {
                    space_held.set(pressed);
                    // If Space released mid-drag, end the pan-drag
                    if !pressed {
                        pan_dragging.set(false);
                    }
                }
            }
        })
        .on_shortcut_key({
            let ws = ws.clone();
            move |key, mods| {
                if ws.inspector.commit_recorded_shortcut(key, mods) {
                    return true;
                }
                if ws.preview.active.get_untracked() {
                    if shortcuts::preview().matches(key, mods.ctrl, mods.shift, mods.alt, mods.meta)
                        || shortcuts::quit()
                            .matches(key, mods.ctrl, mods.shift, mods.alt, mods.meta)
                    {
                        return false;
                    }
                    ws.preview.handle_shortcut_key(key, mods);
                    return true;
                }
                false
            }
        })
        .on_setup({
            let builder_theme = builder_theme.clone();
            let custom_chrome_theme = custom_chrome_theme.clone();
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let accent_color = accent_color.clone();
            let widget_icons = widget_icons.clone();
            let canvas = ws.canvas.clone();
            move |cx| {
                let icons = WidgetIcons::current();
                widget_icons.set(icons);
                apply_builder_theme(
                    &builder_theme.get_untracked(),
                    custom_chrome_theme
                        .get_untracked()
                        .as_ref()
                        .map(|loaded| &loaded.theme),
                    scheme.get_untracked(),
                    size_preset.get_untracked(),
                    accent_color.get_untracked(),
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
        })
        // ── Theme shortcuts ────────────────────────────────────────────
        .shortcut(shortcuts::cycle_theme(), "Cycle theme", {
            let appearance = appearance.clone();
            let shared_settings = shared_settings.clone();
            let widget_icons = widget_icons.clone();
            move || {
                appearance.builder_theme.set(BuilderTheme::Studio);
                appearance.scheme.update(|s| *s = s.next());
                appearance.manual_override.set(true);
                apply_builder_theme(
                    &BuilderTheme::Studio,
                    None,
                    appearance.scheme.get_untracked(),
                    appearance.size_preset.get_untracked(),
                    appearance.accent_color.get_untracked(),
                    widget_icons.get(),
                );
                save_preferences(&appearance, &shared_settings);
            }
        })
        .shortcut(
            shortcuts::cycle_artboard_preset(),
            "Cycle artboard size preset",
            {
                let canvas = ws.canvas.clone();
                let mode = ws.mode.clone();
                move || {
                    if mode.get_untracked() == materials_view::WorkspaceMode::Screens {
                        canvas.cycle_preset();
                    }
                }
            },
        )
        .shortcut(
            shortcuts::flip_artboard_orientation(),
            "Flip artboard orientation",
            {
                let canvas = ws.canvas.clone();
                let mode = ws.mode.clone();
                move || {
                    if mode.get_untracked() == materials_view::WorkspaceMode::Screens {
                        canvas.flip_active_artboard_orientation();
                    }
                }
            },
        )
        .shortcut(shortcuts::increase_ui_size(), "Increase UI size", {
            let appearance = appearance.clone();
            let shared_settings = shared_settings.clone();
            let widget_icons = widget_icons.clone();
            move || {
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
                        widget_icons.get(),
                    );
                    save_preferences(&appearance, &shared_settings);
                }
            }
        })
        .shortcut(shortcuts::decrease_ui_size(), "Decrease UI size", {
            let appearance = appearance.clone();
            let shared_settings = shared_settings.clone();
            let widget_icons = widget_icons.clone();
            move || {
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
                        widget_icons.get(),
                    );
                    save_preferences(&appearance, &shared_settings);
                }
            }
        })
        .shortcut(shortcuts::quit(), "Quit", || {
            #[cfg(not(target_arch = "wasm32"))]
            lumina_ui::request_close();
        })
        // ── File shortcuts ───────────────────────────────────────────────
        .shortcut(shortcuts::new_project(), "New project", {
            let ws = ws.clone();
            move || {
                ws.new_project();
            }
        })
        .shortcut(shortcuts::open_project(), "Open project", {
            let ws = ws.clone();
            move || {
                ws.open_project();
            }
        })
        .shortcut(shortcuts::save(), "Save", {
            let ws = ws.clone();
            move || {
                ws.save();
            }
        })
        .shortcut(shortcuts::save_as(), "Save As\u{2026}", {
            let ws = ws.clone();
            move || {
                ws.save_as();
            }
        })
        .shortcut(shortcuts::export(), "Export to Rust", {
            let ws = ws.clone();
            move || ws.open_export()
        })
        // ── Preferences shortcut ─────────────────────────────────────
        .shortcut(shortcuts::preferences(), "Preferences", {
            let prefs = prefs_state.clone();
            move || {
                if prefs.visible.get() {
                    // Closing via shortcut acts like Cancel — revert to snapshot.
                    prefs.cancel();
                } else {
                    prefs.visible.set(true);
                }
            }
        })
        // ── Undo/Redo shortcuts ──────────────────────────────────────────
        .shortcut(shortcuts::undo(), "Undo", {
            let ws = ws.clone();
            move || ws.undo()
        })
        .shortcut(shortcuts::redo(), "Redo", {
            let ws = ws.clone();
            move || ws.redo()
        })
        // ── Canvas editing shortcuts ───────────────────────────────────
        .shortcut(shortcuts::delete_selected(), "Delete selected", {
            let canvas = ws.canvas.clone();
            move || canvas.delete_selected()
        })
        .shortcut(shortcuts::delete_selected_forward(), "Delete selected", {
            let canvas = ws.canvas.clone();
            move || canvas.delete_selected()
        })
        .shortcut(shortcuts::cut(), "Cut", {
            let canvas = ws.canvas.clone();
            move || canvas.cut_selected()
        })
        .shortcut(shortcuts::copy(), "Copy", {
            let canvas = ws.canvas.clone();
            move || canvas.copy_selected()
        })
        .shortcut(shortcuts::paste(), "Paste", {
            let canvas = ws.canvas.clone();
            move || canvas.paste()
        })
        .shortcut(shortcuts::duplicate(), "Duplicate", {
            let canvas = ws.canvas.clone();
            move || canvas.duplicate_selected()
        })
        .shortcut(shortcuts::wrap_in_container(), "Wrap in container", {
            let canvas = ws.canvas.clone();
            move || canvas.wrap_selected()
        })
        .shortcut(shortcuts::unwrap_container(), "Unwrap container", {
            let canvas = ws.canvas.clone();
            move || canvas.unwrap_selected()
        })
        // ── Canvas zoom shortcuts ─────────────────────────────────────
        .shortcut(shortcuts::zoom_in(), "Zoom in", {
            let canvas = ws.canvas.clone();
            move || canvas.zoom_in()
        })
        .shortcut(shortcuts::zoom_in_alt(), "Zoom in", {
            let canvas = ws.canvas.clone();
            move || canvas.zoom_in()
        })
        .shortcut(shortcuts::zoom_out(), "Zoom out", {
            let canvas = ws.canvas.clone();
            move || canvas.zoom_out()
        })
        .shortcut(shortcuts::zoom_to_fit(), "Zoom to fit", {
            let canvas = ws.canvas.clone();
            move || canvas.zoom_to_fit()
        })
        .shortcut(shortcuts::zoom_to_selection(), "Zoom to selection", {
            let canvas = ws.canvas.clone();
            move || canvas.zoom_to_selection()
        })
        // ── Search & Preview ───────────────────────────────────────────
        .shortcut(shortcuts::search_project(), "Search project", {
            let ws = ws.clone();
            move || ws.toggle_search()
        })
        .shortcut(shortcuts::preview(), "Toggle live preview", {
            let ws = ws.clone();
            move || ws.toggle_preview()
        })
        // ── Escape (global — fires even when a text input has focus) ──
        // Priority: search palette > live preview > screen rename > tree panel rename.
        // Each check is gated so Escape is a no-op when nothing dismissable
        // is open, allowing the key to propagate normally.
        .global_shortcut(shortcuts::dismiss(), "Dismiss", {
            let ws = ws.clone();
            move || {
                if ws.inspector.recording_shortcut.get_untracked().is_some() {
                    ws.inspector.cancel_shortcut_recording();
                } else if ws.search_visible.get_untracked() {
                    ws.close_search();
                } else if ws.preview.active.get_untracked() {
                    ws.preview.handle_escape();
                } else if ws.screen_rename_target.get_untracked().is_some() {
                    ws.cancel_screen_rename();
                } else if ws.tree_panel.rename_target.get_untracked().is_some() {
                    ws.tree_panel.cancel_rename();
                }
            }
        })
        // ── Tool mode shortcuts ────────────────────────────────────────
        .shortcut(shortcuts::selection_tool(), "Selection tool", {
            let tool_mode = ws.canvas.tool_mode.clone();
            move || tool_mode.set(canvas::ToolMode::Select)
        })
        .shortcut(shortcuts::hand_tool(), "Hand tool", {
            let tool_mode = ws.canvas.tool_mode.clone();
            move || tool_mode.set(canvas::ToolMode::Pan)
        })
        // ── Alignment shortcuts ────────────────────────────────────────
        // Cmd+Alt+arrow aligns the selection's flow-container parent along
        // the corresponding edge; Cmd+Alt+H/V centers. No-ops silently when
        // the selection's parent isn't a flow container.
        .shortcut(shortcuts::align_left(), "Align left", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::Left)
        })
        .shortcut(shortcuts::align_right(), "Align right", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::Right)
        })
        .shortcut(shortcuts::align_top(), "Align top", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::Top)
        })
        .shortcut(shortcuts::align_bottom(), "Align bottom", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::Bottom)
        })
        .shortcut(shortcuts::center_horizontally(), "Center horizontally", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::CenterH)
        })
        .shortcut(shortcuts::center_vertically(), "Center vertically", {
            let canvas = ws.canvas.clone();
            move || canvas.align_selected(canvas::AlignAction::CenterV)
        })
        // ── Keyboard shortcut directory & View Guide ────────────────────
        .shortcut(shortcuts::view_guide(), "Toggle view guide", {
            let ws = ws.clone();
            move || ws.toggle_active_view_guide()
        })
        .shortcut(shortcuts::keyboard_directory(), "Keyboard shortcuts", {
            let kbd = kbd_state.clone();
            move || {
                let is_open = kbd.visible.get();
                if is_open {
                    kbd.visible.set(false);
                } else {
                    kbd.open();
                }
            }
        })
        // ── Build UI ────────────────────────────────────────────────────
        .build({
            let builder_theme = builder_theme.clone();
            let custom_chrome_theme = custom_chrome_theme.clone();
            let preview_chrome_theme = appearance.preview_chrome_theme.clone();
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let accent_color = accent_color.clone();
            let widget_icons = widget_icons.clone();
            let ws = ws.clone();

            move |cx| {
                let bt = builder_theme.get();
                let custom = custom_chrome_theme.get();
                let preview = preview_chrome_theme.get();
                let s = scheme.get();
                let sp = size_preset.get();
                let accent = accent_color.get();
                let icons = widget_icons.get();
                if let Some(ref preview_loaded) = preview {
                    apply_builder_theme(
                        &BuilderTheme::File(String::new()),
                        Some(&preview_loaded.theme),
                        s,
                        sp,
                        accent,
                        icons,
                    );
                } else {
                    apply_builder_theme(
                        &bt,
                        custom.as_ref().map(|loaded| &loaded.theme),
                        s,
                        sp,
                        accent,
                        icons,
                    );
                }

                // Subscribe to file_revision so the title updates on save, open,
                // new, and dirty-state transitions. Project is read untracked —
                // per-edit rebuilds are handled by individual panel components.
                let _ = ws.file_revision.get();
                cx.set_title(&ws.window_title());

                ws.build()
            }
        })
        .after_layout({
            let canvas = ws.canvas.clone();
            move |tree| canvas.sync_selection_overlay(tree)
        });

    // Live-reload external `.theme.toml` / `.theme.json` files for both the
    // builder chrome and any imported app theme when edited on disk.
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_interval(std::time::Duration::from_millis(500), {
        let appearance = appearance.clone();
        let ws = ws.clone();
        let mut last_chrome: Option<(String, Option<(std::time::SystemTime, u64)>)> = None;
        let mut last_app: Option<(std::path::PathBuf, Option<(std::time::SystemTime, u64)>)> = None;
        move || {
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
        }
    });

    // Drain background `cargo-ship` build events into the reactive Distribute UI
    // and status bar at 10 Hz (no-ops immediately when no build is running).
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_interval(std::time::Duration::from_millis(100), {
        let ws = ws.clone();
        move || ws.drain_build_runner()
    });

    // Advance the autosave debounce/interval scheduler at 1 Hz on both desktop
    // and web. Changes to Preferences > Projects apply immediately.
    let app = app.on_interval(std::time::Duration::from_secs(1), {
        let ws = ws.clone();
        move || ws.tick_autosave()
    });

    // Quit asks for the same close the window's close button does, so this
    // one handler stands between either of them and unsaved work.
    #[cfg(not(target_arch = "wasm32"))]
    let app = app.on_close(move || ws.confirm_quit());

    app.run()?;

    Ok(())
}
