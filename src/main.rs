//! Lumina Builder — visual UI builder for the Lumina ecosystem.
//!
//! This is the application entry point. Currently shows a demo of the Studio theme.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

mod canvas;
mod description;
mod preferences;
mod theme;

use lumina::{Color, ColorScheme, Key, Shortcut, Signal, Style, View};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Theme, ThemeContext};
use lumina_ui::widgets::{
    ButtonVariant, TextFieldState, ToastVariant, button, checkbox, panel, select, slider, tabs,
    text_input, toast,
};

use crate::preferences::{SchemePreference, Settings};
use crate::theme::{Scheme, SizePreset, StudioTheme};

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
// UI Build Functions
// =============================================================================

/// Section header inside a panel.
fn section_label(text: &str, theme: &StudioTheme) -> View {
    label(text)
        .font_size(theme.label().subheading_size)
        .color(theme.colors().text)
        .build()
}

fn swatch_view(name: &str, color: Color, label_color: Color, small_size: f32) -> View {
    let swatch = View::new().style(
        Style::new()
            .size(40.0, 40.0)
            .background(color)
            .corner_radius(4.0)
            .border(1.0, Color::hex(0x808080).with_alpha(0.2)),
    );
    let name_view = label(name).font_size(small_size).color(label_color).build();
    vstack([swatch, name_view]).gap(4.0).build()
}

fn build_buttons_tab(theme: &StudioTheme) -> View {
    let tc = theme.colors();

    let primary = button("Export Project")
        .variant(ButtonVariant::Primary)
        .theme(theme)
        .build();
    let secondary = button("Save Draft")
        .variant(ButtonVariant::Secondary)
        .theme(theme)
        .build();
    let ghost = button("Cancel")
        .variant(ButtonVariant::Ghost)
        .theme(theme)
        .build();
    let danger = button("Delete")
        .variant(ButtonVariant::Danger)
        .theme(theme)
        .build();
    let buttons_row = hstack([primary, secondary, ghost, danger]).gap(8.0).build();

    let disabled_label = label("Disabled")
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let dis_primary = button("Export")
        .variant(ButtonVariant::Primary)
        .theme(theme)
        .disabled(true)
        .build();
    let dis_secondary = button("Save")
        .variant(ButtonVariant::Secondary)
        .theme(theme)
        .disabled(true)
        .build();
    let disabled_row = hstack([disabled_label, dis_primary, dis_secondary])
        .gap(8.0)
        .build();

    let focused_label = label("Focused")
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let focused_btn = button("Focused Button")
        .variant(ButtonVariant::Primary)
        .theme(theme)
        .focused(true)
        .build();
    let focused_row = hstack([focused_label, focused_btn]).gap(8.0).build();

    let variants_panel = panel().theme(theme).build(vec![
        section_label("Button Variants", theme),
        buttons_row,
        disabled_row,
        focused_row,
    ]);

    // Accent swatches
    let accent_swatch = View::new().style(
        Style::new()
            .size(48.0, 48.0)
            .background(tc.primary)
            .corner_radius(6.0),
    );
    let accent_hover_swatch = View::new().style(
        Style::new()
            .size(48.0, 48.0)
            .background(theme.button().primary_hover.unwrap_or(tc.primary))
            .corner_radius(6.0),
    );
    let accent_pressed_swatch = View::new().style(
        Style::new()
            .size(48.0, 48.0)
            .background(theme.button().primary_pressed.unwrap_or(tc.primary))
            .corner_radius(6.0),
    );

    let accent_labels = hstack([
        label("Default")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build(),
        View::new().style(Style::new().width(20.0)),
        label("Hover")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build(),
        View::new().style(Style::new().width(26.0)),
        label("Pressed")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build(),
    ])
    .build();

    let accent_swatches = hstack([accent_swatch, accent_hover_swatch, accent_pressed_swatch])
        .gap(8.0)
        .build();

    let accent_panel = panel().theme(theme).build(vec![
        section_label("Amber Accent", theme),
        accent_swatches,
        accent_labels,
    ]);

    vstack([variants_panel, accent_panel]).gap(12.0).build()
}

fn build_inputs_tab(
    theme: &StudioTheme,
    search_field: &TextFieldState,
    name_field: &TextFieldState,
    check_a: &Signal<bool>,
    check_b: &Signal<bool>,
    check_c: &Signal<bool>,
    slider_a: &Signal<f32>,
    slider_b: &Signal<f32>,
) -> View {
    let tc = theme.colors();

    // Text inputs
    let search_label = label("Search")
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let search = text_input(search_field)
        .placeholder("Search widgets...")
        .theme(theme)
        .build();
    let name_label = label("Project Name")
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let name = text_input(name_field).theme(theme).build();

    let inputs_panel = panel().theme(theme).build(vec![
        section_label("Text Inputs", theme),
        vstack([search_label, search]).gap(4.0).build(),
        vstack([name_label, name]).gap(4.0).build(),
    ]);

    // Checkboxes
    let check_a_val = check_a.get_untracked();
    let check_b_val = check_b.get_untracked();
    let check_c_val = check_c.get_untracked();

    let cb_a = checkbox(check_a_val, "Show grid")
        .theme(theme)
        .build()
        .on_click({
            let sig = check_a.clone();
            move || sig.update(|v| *v = !*v)
        });
    let cb_b = checkbox(check_b_val, "Snap to guides")
        .theme(theme)
        .build()
        .on_click({
            let sig = check_b.clone();
            move || sig.update(|v| *v = !*v)
        });
    let cb_c = checkbox(check_c_val, "Auto-save")
        .theme(theme)
        .build()
        .on_click({
            let sig = check_c.clone();
            move || sig.update(|v| *v = !*v)
        });

    let checks_panel =
        panel()
            .theme(theme)
            .build(vec![section_label("Checkboxes", theme), cb_a, cb_b, cb_c]);

    // Sliders
    let slider_a_val = slider_a.get_untracked();
    let slider_a_label = label(format!("Zoom: {:.0}%", slider_a_val))
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let slider_a_widget = slider(slider_a).range(25.0, 400.0).theme(theme).build();

    let slider_b_val = slider_b.get_untracked();
    let slider_b_label = label(format!("Grid spacing: {:.0}px", slider_b_val))
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let slider_b_widget = slider(slider_b).range(4.0, 64.0).theme(theme).build();

    let sliders_panel = panel().theme(theme).build(vec![
        section_label("Sliders", theme),
        vstack([slider_a_label, slider_a_widget]).gap(4.0).build(),
        vstack([slider_b_label, slider_b_widget]).gap(4.0).build(),
    ]);

    vstack([inputs_panel, checks_panel, sliders_panel])
        .gap(12.0)
        .build()
}

fn build_data_tab(theme: &StudioTheme, select_value: &Signal<Option<usize>>) -> View {
    let tc = theme.colors();

    let select_label = label("Export target")
        .font_size(theme.small_size())
        .color(tc.text_secondary)
        .build();
    let target_select = select(
        &["Lumina (Rust)", "SwiftUI", "Compose", "HTML/CSS"],
        select_value,
    )
    .theme(theme)
    .build();

    let select_panel = panel().theme(theme).build(vec![
        section_label("Select", theme),
        select_label,
        target_select,
    ]);

    let panel_a = panel().theme(theme).build(vec![
        section_label("Inspector", theme),
        label("Properties for the selected widget appear here.")
            .font_size(theme.font_size())
            .color(tc.text_secondary)
            .build(),
    ]);
    let panel_b = panel().theme(theme).build(vec![
        section_label("Palette", theme),
        label("Drag widgets from here onto the canvas.")
            .font_size(theme.font_size())
            .color(tc.text_secondary)
            .build(),
    ]);
    let panels_row = hstack([
        View::new().style(Style::new().width_fill()).child(panel_a),
        View::new().style(Style::new().width_fill()).child(panel_b),
    ])
    .gap(12.0)
    .build();

    // Surface swatches
    let canvas_bg = theme.canvas_color();
    let surfaces = hstack([
        swatch_view("Canvas", canvas_bg, tc.text_secondary, theme.small_size()),
        swatch_view(
            "Sfc 0",
            tc.background,
            tc.text_secondary,
            theme.small_size(),
        ),
        swatch_view("Sfc 1", tc.surface, tc.text_secondary, theme.small_size()),
        swatch_view(
            "Sfc 2",
            theme.text_input().background.unwrap_or(tc.surface),
            tc.text_secondary,
            theme.small_size(),
        ),
        swatch_view("Border", tc.border, tc.text_secondary, theme.small_size()),
    ])
    .gap(8.0)
    .build();

    let surfaces_panel = panel()
        .theme(theme)
        .build(vec![section_label("Surface Hierarchy", theme), surfaces]);

    vstack([select_panel, panels_row, surfaces_panel])
        .gap(12.0)
        .build()
}

fn build_feedback_tab(theme: &StudioTheme) -> View {
    let tc = theme.colors();

    let info = toast("Processing your export...")
        .variant(ToastVariant::Info)
        .theme(theme)
        .build();
    let success = toast("Project saved successfully")
        .variant(ToastVariant::Success)
        .theme(theme)
        .action("Undo")
        .build();
    let warning = toast("Unsaved changes will be lost")
        .variant(ToastVariant::Warning)
        .theme(theme)
        .dismissible(true)
        .build();
    let error = toast("Export failed: missing widget reference")
        .variant(ToastVariant::Error)
        .theme(theme)
        .action("Retry")
        .dismissible(true)
        .build();

    let toasts_panel = panel().theme(theme).build(vec![
        section_label("Toast Notifications", theme),
        info,
        success,
        warning,
        error,
    ]);

    // Typography scale
    let heading_size = theme.heading_size();
    let body_size = theme.font_size();
    let small_size = theme.small_size();

    let type_heading = label(format!("Heading ({heading_size:.0}px)"))
        .font_size(heading_size)
        .color(tc.text)
        .build();
    let type_body = label(format!(
        "Body text ({body_size:.0}px) \u{2014} the default size for builder chrome"
    ))
    .font_size(body_size)
    .color(tc.text)
    .build();
    let type_secondary = label(format!(
        "Secondary text ({body_size:.0}px) \u{2014} descriptions, labels"
    ))
    .font_size(body_size)
    .color(tc.text_secondary)
    .build();
    let type_caption = label(format!(
        "Caption ({small_size:.0}px) \u{2014} metadata, coordinates, shortcuts"
    ))
    .font_size(small_size)
    .color(tc.text_secondary)
    .build();

    let type_panel = panel().theme(theme).build(vec![
        section_label("Typography Scale", theme),
        type_heading,
        type_body,
        type_secondary,
        type_caption,
    ]);

    vstack([toasts_panel, type_panel]).gap(12.0).build()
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
    let active_tab = Signal::new(0usize);
    let slider_a = Signal::new(65.0f32);
    let slider_b = Signal::new(40.0f32);
    let check_a = Signal::new(true);
    let check_b = Signal::new(false);
    let check_c = Signal::new(true);
    let select_value = Signal::new(Some(0usize));

    // Text field state (moved into the build closure)
    let search_field = TextFieldState::new("");
    let name_field = TextFieldState::new("Lumina Builder");

    // ── App ─────────────────────────────────────────────────────────────
    lumina_ui::app("Lumina Builder \u{2014} Studio Theme")
        .maximized(true)
        .min_size(500, 400)
        .on_setup({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            move |_cx| {
                set_studio_theme(
                    scheme.get_untracked(),
                    size_preset.get_untracked(),
                );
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
        .shortcut(Shortcut::key_only(Key::Num1), "Buttons tab", {
            let tab = active_tab.clone();
            move || tab.set(0)
        })
        .shortcut(Shortcut::key_only(Key::Num2), "Inputs tab", {
            let tab = active_tab.clone();
            move || tab.set(1)
        })
        .shortcut(Shortcut::key_only(Key::Num3), "Data tab", {
            let tab = active_tab.clone();
            move || tab.set(2)
        })
        .shortcut(Shortcut::key_only(Key::Num4), "Feedback tab", {
            let tab = active_tab.clone();
            move || tab.set(3)
        })
        .global_shortcut(Shortcut::key_only(Key::Escape), "Quit", || {
            std::process::exit(0)
        })
        .shortcut(Shortcut::key_only(Key::Q), "Quit", || {
            std::process::exit(0)
        })
        // ── Build UI ────────────────────────────────────────────────────
        .build({
            let scheme = scheme.clone();
            let size_preset = size_preset.clone();
            let active_tab = active_tab.clone();
            let slider_a = slider_a.clone();
            let slider_b = slider_b.clone();
            let check_a = check_a.clone();
            let check_b = check_b.clone();
            let check_c = check_c.clone();
            let select_value = select_value.clone();

            move |_cx| {
                let s = scheme.get();
                let sp = size_preset.get();
                let theme = StudioTheme::from_scheme(s, sp);
                let tc = theme.colors();
                let tab = active_tab.get();

                // Update ambient theme (drives AppBuilder background color)
                set_studio_theme(s, sp);

                // ── Header ──────────────────────────────────────────────
                let title = label("Lumina Builder")
                    .font_size(theme.heading_size())
                    .color(tc.text)
                    .build();
                let subtitle = label("Studio Theme Preview")
                    .font_size(theme.small_size())
                    .color(tc.text_secondary)
                    .build();
                let title_stack = vstack([title, subtitle]).gap(2.0).build();

                let next_scheme_label = match s.next() {
                    Scheme::Light => "Light Mode",
                    Scheme::Dark => "Dark Mode",
                    Scheme::TrueBlack => "True Black",
                    Scheme::HighContrast => "High Contrast",
                };
                let theme_btn = button(next_scheme_label)
                    .variant(ButtonVariant::Ghost)
                    .theme(&theme)
                    .build()
                    .on_click({
                        let scheme = scheme.clone();
                        let manual = manual_theme_override.clone();
                        let size_preset = size_preset.clone();
                        move || {
                            scheme.update(|s| *s = s.next());
                            manual.set(true);
                            set_studio_theme(
                                scheme.get_untracked(),
                                size_preset.get_untracked(),
                            );
                            save_preferences(&scheme, &manual, &size_preset);
                        }
                    });

                let header = hstack([title_stack, spacer().into(), theme_btn]).build();

                // ── Tab bar ─────────────────────────────────────────────
                let tab_bar =
                    tabs(&["Buttons", "Inputs", "Data", "Feedback"], &active_tab)
                        .theme(&theme)
                        .build();

                // ── Tab content ─────────────────────────────────────────
                let content = match tab {
                    0 => build_buttons_tab(&theme),
                    1 => build_inputs_tab(
                        &theme,
                        &search_field,
                        &name_field,
                        &check_a,
                        &check_b,
                        &check_c,
                        &slider_a,
                        &slider_b,
                    ),
                    2 => build_data_tab(&theme, &select_value),
                    3 => build_feedback_tab(&theme),
                    _ => View::new(),
                };

                // ── Status bar ──────────────────────────────────────────
                let variant_name = s.name();
                let size_name = theme.size_preset().name();
                let status = label(format!(
                    "{variant_name} \u{00B7} {size_name}  \u{00B7}  D cycle theme  \u{00B7}  [ ] size  \u{00B7}  1-4 tabs  \u{00B7}  Q quit"
                ))
                .font_size(theme.small_size())
                .color(tc.text_secondary)
                .build();

                vstack([header, tab_bar, content, spacer().into(), status])
                    .gap(16.0)
                    .padding(24.0)
                    .build()
            }
        })
        .run();

    Ok(())
}
