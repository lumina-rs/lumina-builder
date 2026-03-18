//! Lumina Builder — visual UI builder for the Lumina ecosystem.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

mod canvas;
mod description;
mod preferences;
mod theme;
mod workspace;

use lumina::{ColorScheme, Key, Shortcut, Signal};
use lumina_ui::theme::ThemeContext;

use crate::preferences::{SchemePreference, Settings};
use crate::theme::{Scheme, SizePreset, StudioTheme};
use crate::workspace::Workspace;

// =============================================================================
// Theme & Preferences Helpers
// =============================================================================

fn set_studio_theme(scheme: Scheme, size: SizePreset) {
    let theme = StudioTheme::from_scheme(scheme, size);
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

    // ── Workspace ───────────────────────────────────────────────────────
    let ws = Workspace::new(workspace::sample_design());

    // ── App ─────────────────────────────────────────────────────────────
    lumina_ui::app("Lumina Builder")
        .maximized(true)
        .min_size(800, 500)
        .on_setup({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            move |_cx| {
                set_studio_theme(scheme.get_untracked(), size_preset.get_untracked());
            }
        })
        // ── Keyboard shortcuts ──────────────────────────────────────────
        .shortcut(Shortcut::key_only(Key::D), "Cycle theme", {
            let scheme = scheme.clone();
            let manual = manual_theme_override.clone();
            let size_preset = size_preset.clone();
            move || {
                scheme.update(|s| *s = s.next());
                manual.set(true);
                set_studio_theme(scheme.get_untracked(), size_preset.get_untracked());
                save_preferences(&scheme, &manual, &size_preset);
            }
        })
        .shortcut(Shortcut::key_only(Key::BracketRight), "Increase UI size", {
            let scheme = scheme.clone();
            let manual = manual_theme_override.clone();
            let size_preset = size_preset.clone();
            move || {
                let current = size_preset.get_untracked();
                let next = current.next();
                if next != current {
                    size_preset.set(next);
                    set_studio_theme(scheme.get_untracked(), next);
                    save_preferences(&scheme, &manual, &size_preset);
                }
            }
        })
        .shortcut(Shortcut::key_only(Key::BracketLeft), "Decrease UI size", {
            let scheme = scheme.clone();
            let manual = manual_theme_override.clone();
            let size_preset = size_preset.clone();
            move || {
                let current = size_preset.get_untracked();
                let prev = current.prev();
                if prev != current {
                    size_preset.set(prev);
                    set_studio_theme(scheme.get_untracked(), prev);
                    save_preferences(&scheme, &manual, &size_preset);
                }
            }
        })
        .global_shortcut(Shortcut::key_only(Key::Escape), "Quit", || {
            std::process::exit(0)
        })
        .shortcut(Shortcut::key_only(Key::Q), "Quit", || std::process::exit(0))
        // ── Build UI ────────────────────────────────────────────────────
        .build({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let ws = ws.clone();

            move |_cx| {
                let s = scheme.get();
                let sp = size_preset.get();
                set_studio_theme(s, sp);

                ws.build()
            }
        })
        .run();

    Ok(())
}
