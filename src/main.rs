//! Lumina Builder — visual UI builder for the Lumina ecosystem.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

mod canvas;
mod description;
mod inspector;
mod palette;
mod preferences;
mod theme;
mod workspace;

use std::cell::Cell;
use std::rc::Rc;

use lumina::{ColorScheme, Key, Modifier, Shortcut, Signal};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::theme::ThemeContext;

use crate::preferences::{SchemePreference, Settings};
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
    let settings = Settings {
        version: 1,
        appearance: preferences::AppearanceSettings {
            scheme: if manual.get_untracked() {
                SchemePreference::Fixed(scheme.get_untracked())
            } else {
                SchemePreference::System
            },
            size_preset: size_preset.get_untracked(),
        },
    };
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

    // ── Workspace ───────────────────────────────────────────────────────
    let ws = Workspace::new(workspace::sample_project());

    // ── App ─────────────────────────────────────────────────────────────
    lumina_ui::app("Lumina Builder")
        .maximized(true)
        .min_size(800, 500)
        .scroll(false)
        .on_setup({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let widget_icons = widget_icons.clone();
            let canvas = ws.canvas.clone();
            move |cx| {
                let icons = WidgetIcons::load(cx.renderer, 16);
                widget_icons.set(icons);
                set_studio_theme(scheme.get_untracked(), size_preset.get_untracked(), icons);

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
        .shortcut(Shortcut::new(Modifier::Primary, Key::BracketRight), "Increase UI size", {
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
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::BracketLeft), "Decrease UI size", {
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
        })
        .shortcut(Shortcut::quit(), "Quit", || std::process::exit(0))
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
        // ── Build UI ────────────────────────────────────────────────────
        .build({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let widget_icons = widget_icons.clone();
            let ws = ws.clone();

            move |_cx| {
                let s = scheme.get();
                let sp = size_preset.get();
                set_studio_theme(s, sp, widget_icons.get());

                ws.build()
            }
        })
        .run();

    Ok(())
}
