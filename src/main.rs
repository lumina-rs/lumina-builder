//! Lumina Builder — visual UI builder for the Lumina ecosystem.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

mod canvas;
mod description;
mod export;
mod icons;
mod inspector;
mod palette;
mod preferences;
mod preferences_dialog;
mod project_file;
mod theme;
mod tree_panel;
mod undo;
#[cfg(not(target_arch = "wasm32"))]
mod version_history;
#[cfg(not(target_arch = "wasm32"))]
mod version_history_dialog;
mod welcome;
mod workspace;

use std::cell::Cell;
use std::rc::Rc;

use lumina::{ColorScheme, Key, Modifier, Shortcut, Signal};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::theme::ThemeContext;

use crate::preferences::{SchemePreference, Settings};
use crate::preferences_dialog::PreferencesState;
use crate::theme::{Scheme, SizePreset, StudioTheme};
use crate::workspace::Workspace;

// =============================================================================
// Theme & Preferences Helpers
// =============================================================================

fn set_studio_theme(scheme: Scheme, size: SizePreset, icons: Option<WidgetIcons>) {
    let mut theme = StudioTheme::from_scheme(scheme, size);
    if let Some(icons) = icons {
        theme.set_icons(icons);
    }
    ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
}

fn save_preferences(
    scheme: &Signal<Scheme>,
    manual: &Signal<bool>,
    size_preset: &Signal<SizePreset>,
) {
    // Load existing settings so we don't clobber project/editor prefs.
    let mut settings = Settings::load();
    settings.appearance.scheme = if manual.get_untracked() {
        SchemePreference::Fixed(scheme.get_untracked())
    } else {
        SchemePreference::System
    };
    settings.appearance.size_preset = size_preset.get_untracked();
    if let Err(e) = settings.save() {
        eprintln!("Failed to save preferences: {e}");
    }
}

// =============================================================================
// Entry Point
// =============================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let settings = Settings::load();
    let system_dark = ColorScheme::detect().is_dark();

    let (initial_scheme, manual_override) = match settings.appearance.scheme {
        SchemePreference::System => {
            let s = if system_dark {
                Scheme::Dark
            } else {
                Scheme::Light
            };
            (s, false)
        }
        SchemePreference::Fixed(s) => (s, true),
    };

    // ── State signals ───────────────────────────────────────────────────
    let scheme = Signal::new(initial_scheme);
    let manual_theme_override = Signal::new(manual_override);
    let size_preset = Signal::new(settings.appearance.size_preset);
    let widget_icons: Rc<Cell<Option<WidgetIcons>>> = Rc::new(Cell::new(None));

    // ── Preferences ────────────────────────────────────────────────────
    let prefs_state = PreferencesState::new(&settings);

    // ── Workspace ───────────────────────────────────────────────────────
    // Start with a blank Untitled project — the welcome screen offers
    // "Try the Sample" as an explicit action for users who want the demo.
    let initial_project = description::Project::new("Untitled");
    let ws = Workspace::new(initial_project, prefs_state.clone(), settings);

    // ── App ─────────────────────────────────────────────────────────────
    lumina_ui::app("Lumina Builder")
        .maximized(true)
        .min_size(800, 500)
        .scroll(false)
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
        .on_setup({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let widget_icons = widget_icons.clone();
            let canvas = ws.canvas.clone();
            move |cx| {
                let icons = WidgetIcons::load(cx.renderer, 16);
                widget_icons.set(icons);
                set_studio_theme(scheme.get_untracked(), size_preset.get_untracked(), icons);

                // Load tree panel icons (widget type indicators).
                if let Some(tree_icons) = crate::icons::TreeIcons::load(cx.renderer) {
                    crate::icons::TreeIcons::set_current(tree_icons);
                }

                // Load toolbar icons (cursor, hand).
                if let Some(toolbar_icons) = crate::icons::ToolbarIcons::load(cx.renderer) {
                    crate::icons::ToolbarIcons::set_current(toolbar_icons);
                }

                // Center the artboard in the estimated canvas viewport area.
                // The canvas occupies the center of a split layout:
                //   outer_ratio=0.15 (left sidebar), inner_ratio=0.75 (canvas portion)
                let size = cx.window.inner_size();
                let scale = cx.window.scale_factor() as f32;
                let window_w = size.width as f32 / scale;
                let window_h = size.height as f32 / scale;
                let est_viewport_w = window_w * (1.0 - 0.15) * 0.75;
                let est_viewport_h = window_h - 60.0;
                canvas.center_in_viewport(est_viewport_w, est_viewport_h);
            }
        })
        // ── Scroll infrastructure ────────────────────────────────────────
        //
        // Content/viewport heights live in Rc<Cell> (not the signal) so
        // after_layout can update them without triggering reactive rebuilds.
        // The tick callback reads these cells to set bounds before physics.
        .on_tick({
            let palette_scroll = ws.palette.scroll.clone();
            let inspector_scroll = ws.inspector.scroll.clone();
            let screen_scroll = ws.screen_list_scroll.clone();
            let prefs_scroll = ws.prefs.scroll.clone();
            let layers_scroll = ws.tree_panel.scroll.clone();
            let pal_ch = ws.palette_content_h.clone();
            let pal_vh = ws.palette_viewport_h.clone();
            let ins_ch = ws.inspector_content_h.clone();
            let ins_vh = ws.inspector_viewport_h.clone();
            let scr_ch = ws.screen_content_h.clone();
            let scr_vh = ws.screen_viewport_h.clone();
            let prf_ch = ws.prefs_content_h.clone();
            let prf_vh = ws.prefs_viewport_h.clone();
            let lay_ch = ws.layers_content_h.clone();
            let lay_vh = ws.layers_viewport_h.clone();
            move |dt| {
                #[cfg(feature = "profiler")]
                let scroll_start = web_time::Instant::now();

                for (scroll_signal, ch, vh) in [
                    (&palette_scroll, &pal_ch, &pal_vh),
                    (&inspector_scroll, &ins_ch, &ins_vh),
                    (&screen_scroll, &scr_ch, &scr_vh),
                    (&prefs_scroll, &prf_ch, &prf_vh),
                    (&layers_scroll, &lay_ch, &lay_vh),
                ] {
                    let c = ch.get();
                    let v = vh.get();
                    let mut state = scroll_signal.get_untracked();
                    // Always keep bounds current so on_scroll has correct limits.
                    // Use set_quiet for bounds-only updates (PartialEq ignores
                    // bounds, so set() would silently drop the write).
                    state.set_bounds(0.0, 0.0, c, v);
                    let max_scroll = (c - v).max(0.0);
                    if max_scroll <= 0.0
                        && state.offset().abs() < 0.1
                        && state.velocity().abs() < 0.1
                    {
                        scroll_signal.set_quiet(state);
                        continue;
                    }
                    state.tick(dt);
                    scroll_signal.set(state);
                }

                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("scroll:physics", scroll_start.elapsed());
            }
        })
        .after_layout({
            let palette_scroll = ws.palette.scroll.clone();
            let inspector_scroll = ws.inspector.scroll.clone();
            let screen_scroll = ws.screen_list_scroll.clone();
            let prefs_scroll = ws.prefs.scroll.clone();
            let layers_scroll = ws.tree_panel.scroll.clone();
            let pal_ch = ws.palette_content_h.clone();
            let pal_vh = ws.palette_viewport_h.clone();
            let ins_ch = ws.inspector_content_h.clone();
            let ins_vh = ws.inspector_viewport_h.clone();
            let scr_ch = ws.screen_content_h.clone();
            let scr_vh = ws.screen_viewport_h.clone();
            let prf_ch = ws.prefs_content_h.clone();
            let prf_vh = ws.prefs_viewport_h.clone();
            let lay_ch = ws.layers_content_h.clone();
            let lay_vh = ws.layers_viewport_h.clone();
            move |tree| {
                // Read layout sizes into cells AND directly onto the scroll
                // state (via set_quiet — no reactive rebuild).
                for (prefix, ch, vh, scroll) in [
                    ("palette", &pal_ch, &pal_vh, &palette_scroll),
                    ("inspector", &ins_ch, &ins_vh, &inspector_scroll),
                    ("screens", &scr_ch, &scr_vh, &screen_scroll),
                    ("prefs-content", &prf_ch, &prf_vh, &prefs_scroll),
                    ("layers", &lay_ch, &lay_vh, &layers_scroll),
                ] {
                    let content_key = format!("{prefix}-scroll-content");
                    let vp_key = format!("{prefix}-scroll-viewport");
                    if let Some((_, content_h)) = tree.content_size_by_key(&content_key) {
                        ch.set(content_h);
                    }
                    if let Some((_, rect)) = tree.view_by_key(&vp_key) {
                        vh.set(rect.height);
                    }
                    // Persist bounds onto the signal so on_scroll sees them
                    let mut state = scroll.get_untracked();
                    state.set_bounds(0.0, 0.0, ch.get(), vh.get());
                    scroll.set_quiet(state);
                }
                // Apply scroll offsets to the tree (render-time, no rebuild)
                tree.set_scroll_offset_by_key(
                    "palette-scroll-content",
                    0.0,
                    -palette_scroll.get_untracked().offset(),
                );
                tree.set_scroll_offset_by_key(
                    "inspector-scroll-content",
                    0.0,
                    -inspector_scroll.get_untracked().offset(),
                );
                tree.set_scroll_offset_by_key(
                    "screens-scroll-content",
                    0.0,
                    -screen_scroll.get_untracked().offset(),
                );
                tree.set_scroll_offset_by_key(
                    "prefs-content-scroll-content",
                    0.0,
                    -prefs_scroll.get_untracked().offset(),
                );
                tree.set_scroll_offset_by_key(
                    "layers-scroll-content",
                    0.0,
                    -layers_scroll.get_untracked().offset(),
                );
            }
        })
        // ── Theme shortcuts ────────────────────────────────────────────
        .shortcut(Shortcut::new(Modifier::Shift, Key::D), "Cycle theme", {
            let scheme = scheme.clone();
            let manual = manual_theme_override.clone();
            let size_preset = size_preset.clone();
            let widget_icons = widget_icons.clone();
            move || {
                scheme.update(|s| *s = s.next());
                manual.set(true);
                set_studio_theme(
                    scheme.get_untracked(),
                    size_preset.get_untracked(),
                    widget_icons.get(),
                );
                save_preferences(&scheme, &manual, &size_preset);
            }
        })
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::BracketRight),
            "Increase UI size",
            {
                let scheme = scheme.clone();
                let manual = manual_theme_override.clone();
                let size_preset = size_preset.clone();
                let widget_icons = widget_icons.clone();
                move || {
                    let current = size_preset.get_untracked();
                    let next = current.next();
                    if next != current {
                        size_preset.set(next);
                        set_studio_theme(scheme.get_untracked(), next, widget_icons.get());
                        save_preferences(&scheme, &manual, &size_preset);
                    }
                }
            },
        )
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::BracketLeft),
            "Decrease UI size",
            {
                let scheme = scheme.clone();
                let manual = manual_theme_override.clone();
                let size_preset = size_preset.clone();
                let widget_icons = widget_icons.clone();
                move || {
                    let current = size_preset.get_untracked();
                    let prev = current.prev();
                    if prev != current {
                        size_preset.set(prev);
                        set_studio_theme(scheme.get_untracked(), prev, widget_icons.get());
                        save_preferences(&scheme, &manual, &size_preset);
                    }
                }
            },
        )
        .shortcut(Shortcut::quit(), "Quit", || {
            #[cfg(not(target_arch = "wasm32"))]
            std::process::exit(0);
        })
        // ── File shortcuts ───────────────────────────────────────────────
        .shortcut(Shortcut::new(Modifier::Primary, Key::N), "New project", {
            let ws = ws.clone();
            move || ws.new_project()
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::O), "Open project", {
            let ws = ws.clone();
            move || ws.open_project()
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::S), "Save", {
            let ws = ws.clone();
            move || {
                ws.save();
            }
        })
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Shift], Key::S),
            "Save As\u{2026}",
            {
                let ws = ws.clone();
                move || {
                    ws.save_as();
                }
            },
        )
        // ── Preferences shortcut ─────────────────────────────────────
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::Comma),
            "Preferences",
            {
                let prefs = prefs_state.clone();
                move || {
                    let is_open = prefs.visible.get();
                    if is_open {
                        // Closing via shortcut acts like Cancel — revert to snapshot.
                        if let Some(snapshot) = prefs.open_snapshot.get() {
                            prefs.apply_settings(&snapshot);
                        }
                        prefs.open_snapshot.set(None);
                        prefs.visible.set(false);
                    } else {
                        prefs.visible.set(true);
                    }
                }
            },
        )
        // ── Undo/Redo shortcuts ──────────────────────────────────────────
        .shortcut(Shortcut::new(Modifier::Primary, Key::Z), "Undo", {
            let ws = ws.clone();
            move || ws.undo()
        })
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Shift], Key::Z),
            "Redo",
            {
                let ws = ws.clone();
                move || ws.redo()
            },
        )
        // ── Canvas editing shortcuts ───────────────────────────────────
        .shortcut(Shortcut::key_only(Key::Backspace), "Delete selected", {
            let canvas = ws.canvas.clone();
            move || canvas.delete_selected()
        })
        .shortcut(Shortcut::key_only(Key::Delete), "Delete selected", {
            let canvas = ws.canvas.clone();
            move || canvas.delete_selected()
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::X), "Cut", {
            let canvas = ws.canvas.clone();
            move || canvas.cut_selected()
        })
        .shortcut(Shortcut::copy(), "Copy", {
            let canvas = ws.canvas.clone();
            move || canvas.copy_selected()
        })
        .shortcut(Shortcut::paste(), "Paste", {
            let canvas = ws.canvas.clone();
            move || canvas.paste()
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::D), "Duplicate", {
            let canvas = ws.canvas.clone();
            move || canvas.duplicate_selected()
        })
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::G),
            "Wrap in container",
            {
                let canvas = ws.canvas.clone();
                move || canvas.wrap_selected()
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Shift], Key::G),
            "Unwrap container",
            {
                let canvas = ws.canvas.clone();
                move || canvas.unwrap_selected()
            },
        )
        // ── Canvas zoom shortcuts ─────────────────────────────────────
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::Num0),
            "Zoom to fit",
            {
                let canvas = ws.canvas.clone();
                move || canvas.zoom_to_fit()
            },
        )
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::Num1),
            "Zoom to selection",
            {
                let canvas = ws.canvas.clone();
                move || canvas.zoom_to_selection()
            },
        )
        // ── Search ─────────────────────────────────────────────────────
        .shortcut(
            Shortcut::new(Modifier::Primary, Key::F),
            "Search project",
            {
                let ws = ws.clone();
                move || ws.toggle_search()
            },
        )
        // ── Escape (global — fires even when a text input has focus) ──
        // Priority: search palette > screen rename > tree panel rename.
        // Each check is gated so Escape is a no-op when nothing dismissable
        // is open, allowing the key to propagate normally.
        .global_shortcut(Shortcut::key_only(Key::Escape), "Dismiss", {
            let ws = ws.clone();
            move || {
                if ws.search_visible.get_untracked() {
                    ws.close_search();
                } else if ws.screen_rename_target.get_untracked().is_some() {
                    ws.cancel_screen_rename();
                } else if ws.tree_panel.rename_target.get_untracked().is_some() {
                    ws.tree_panel.cancel_rename();
                }
            }
        })
        // ── Tool mode shortcuts ────────────────────────────────────────
        .shortcut(Shortcut::key_only(Key::V), "Selection tool", {
            let tool_mode = ws.canvas.tool_mode.clone();
            move || tool_mode.set(canvas::ToolMode::Select)
        })
        .shortcut(Shortcut::key_only(Key::H), "Hand tool", {
            let tool_mode = ws.canvas.tool_mode.clone();
            move || tool_mode.set(canvas::ToolMode::Pan)
        })
        // ── Alignment shortcuts ────────────────────────────────────────
        // Cmd+Alt+arrow aligns the selection's flow-container parent along
        // the corresponding edge; Cmd+Alt+H/V centers. No-ops silently when
        // the selection's parent isn't a flow container.
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::Left),
            "Align left",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::Left)
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::Right),
            "Align right",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::Right)
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::Up),
            "Align top",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::Top)
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::Down),
            "Align bottom",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::Bottom)
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::H),
            "Center horizontally",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::CenterH)
            },
        )
        .shortcut(
            Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], Key::M),
            "Center vertically",
            {
                let canvas = ws.canvas.clone();
                move || canvas.align_selected(canvas::AlignAction::CenterV)
            },
        )
        // ── Build UI ────────────────────────────────────────────────────
        .build({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let widget_icons = widget_icons.clone();
            let ws = ws.clone();

            move |cx| {
                let s = scheme.get();
                let sp = size_preset.get();
                set_studio_theme(s, sp, widget_icons.get());

                // Subscribe to file_revision so the title updates on save, open,
                // new, and dirty-state transitions. Project is read untracked —
                // per-edit rebuilds are handled by individual panel components.
                let _ = ws.file_revision.get();
                cx.window().set_title(&ws.window_title());

                ws.build()
            }
        })
        .run();

    Ok(())
}
