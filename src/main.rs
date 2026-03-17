//! Lumina Builder — visual UI builder for the Lumina ecosystem.
//!
//! This is the application entry point. Currently shows a demo of the Studio theme.

#![deny(unsafe_code)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

mod preferences;
mod theme;

use std::sync::Arc;
use std::time::Instant;

use lumina::{Color, ColorScheme, Engine, Renderer, Signal, Style, View, ViewTree};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::Theme;
use lumina_ui::widgets::TextFieldState;
use lumina_ui::widgets::{
    ButtonVariant, ToastVariant, button, checkbox, panel, select, slider, tabs, text_input, toast,
};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::preferences::{SchemePreference, Settings};
use crate::theme::{Scheme, SizePreset, StudioTheme, dark, highcontrast, light, trueblack};

// =============================================================================
// Application State
// =============================================================================

struct App {
    window: Option<Arc<Window>>,
    renderer: Option<Renderer<'static>>,
    engine: Engine,
    view_tree: Option<ViewTree>,

    // Theme
    scheme: Signal<Scheme>,
    manual_theme_override: Signal<bool>,
    last_system_dark: bool,
    size_preset: Signal<SizePreset>,

    // Widget state
    active_tab: Signal<usize>,
    slider_a: Signal<f32>,
    slider_b: Signal<f32>,
    check_a: Signal<bool>,
    check_b: Signal<bool>,
    check_c: Signal<bool>,
    select_value: Signal<Option<usize>>,
    select_open: Signal<bool>,
    search_field: TextFieldState,
    name_field: TextFieldState,

    // Timing
    start_time: Instant,
    needs_rebuild: bool,
}

impl App {
    fn new() -> Self {
        let settings = Settings::load();
        let system_dark = ColorScheme::detect().is_dark();

        let (scheme, manual_override) = match settings.appearance.scheme {
            SchemePreference::System => {
                let s = if system_dark { Scheme::Dark } else { Scheme::Light };
                (s, false)
            }
            SchemePreference::Fixed(s) => (s, true),
        };

        Self {
            window: None,
            renderer: None,
            engine: Engine::new(240),
            view_tree: None,

            scheme: Signal::new(scheme),
            manual_theme_override: Signal::new(manual_override),
            last_system_dark: system_dark,
            size_preset: Signal::new(settings.appearance.size_preset),

            active_tab: Signal::new(0),
            slider_a: Signal::new(65.0),
            slider_b: Signal::new(40.0),
            check_a: Signal::new(true),
            check_b: Signal::new(false),
            check_c: Signal::new(true),
            select_value: Signal::new(Some(0)),
            select_open: Signal::new(false),
            search_field: TextFieldState::new(""),
            name_field: TextFieldState::new("Lumina Builder"),

            start_time: Instant::now(),
            needs_rebuild: false,
        }
    }

    fn theme(&self) -> StudioTheme {
        let size = self.size_preset.get_untracked();
        let scheme = self.scheme.get_untracked();
        StudioTheme::from_scheme(scheme, size)
    }

    fn build_ui(&self) -> View {
        let theme = self.theme();
        let tc = theme.colors();
        let scheme = self.scheme.get_untracked();
        let active_tab = self.active_tab.get_untracked();

        // ── Header ──────────────────────────────────────────────────────
        let title = label("Lumina Builder")
            .font_size(theme.heading_size())
            .color(tc.text)
            .build();

        let subtitle = label("Studio Theme Preview")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();

        let title_stack = vstack([title, subtitle]).gap(2.0).build();

        let next_scheme_label = match scheme.next() {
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
                let scheme_sig = self.scheme.clone();
                let manual = self.manual_theme_override.clone();
                move || {
                    scheme_sig.update(|s| *s = s.next());
                    manual.set(true);
                }
            });

        let header = hstack([title_stack, spacer().into(), theme_btn]).build();

        // ── Tab bar ─────────────────────────────────────────────────────
        let tab_bar = tabs(&["Buttons", "Inputs", "Data", "Feedback"], &self.active_tab)
            .theme(&theme)
            .build();

        // ── Tab content ─────────────────────────────────────────────────
        let content = match active_tab {
            0 => self.build_buttons_tab(&theme),
            1 => self.build_inputs_tab(&theme),
            2 => self.build_data_tab(&theme),
            3 => self.build_feedback_tab(&theme),
            _ => View::new(),
        };

        // ── Status bar ──────────────────────────────────────────────────
        let variant_name = scheme.name();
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

    // ── Tab: Buttons ────────────────────────────────────────────────────
    fn build_buttons_tab(&self, theme: &StudioTheme) -> View {
        let tc = theme.colors();

        // Button variants panel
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

        // Accent swatches panel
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

    // ── Tab: Inputs ─────────────────────────────────────────────────────
    fn build_inputs_tab(&self, theme: &StudioTheme) -> View {
        let tc = theme.colors();

        // Text inputs panel
        let search_label = label("Search")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();
        let search = text_input(&self.search_field)
            .placeholder("Search widgets...")
            .theme(theme)
            .build();

        let name_label = label("Project Name")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();
        let name = text_input(&self.name_field).theme(theme).build();

        let inputs_panel = panel().theme(theme).build(vec![
            section_label("Text Inputs", theme),
            vstack([search_label, search]).gap(4.0).build(),
            vstack([name_label, name]).gap(4.0).build(),
        ]);

        // Checkboxes panel
        let check_a_val = self.check_a.get_untracked();
        let check_b_val = self.check_b.get_untracked();
        let check_c_val = self.check_c.get_untracked();

        let cb_a = checkbox(check_a_val, "Show grid")
            .theme(theme)
            .build()
            .on_click({
                let sig = self.check_a.clone();
                move || sig.update(|v| *v = !*v)
            });
        let cb_b = checkbox(check_b_val, "Snap to guides")
            .theme(theme)
            .build()
            .on_click({
                let sig = self.check_b.clone();
                move || sig.update(|v| *v = !*v)
            });
        let cb_c = checkbox(check_c_val, "Auto-save")
            .theme(theme)
            .build()
            .on_click({
                let sig = self.check_c.clone();
                move || sig.update(|v| *v = !*v)
            });

        let checks_panel =
            panel()
                .theme(theme)
                .build(vec![section_label("Checkboxes", theme), cb_a, cb_b, cb_c]);

        // Sliders panel
        let slider_a_val = self.slider_a.get_untracked();
        let slider_a_label = label(format!("Zoom: {:.0}%", slider_a_val))
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();
        let slider_a = slider(&self.slider_a)
            .range(25.0, 400.0)
            .theme(theme)
            .build();

        let slider_b_val = self.slider_b.get_untracked();
        let slider_b_label = label(format!("Grid spacing: {:.0}px", slider_b_val))
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();
        let slider_b = slider(&self.slider_b).range(4.0, 64.0).theme(theme).build();

        let sliders_panel = panel().theme(theme).build(vec![
            section_label("Sliders", theme),
            vstack([slider_a_label, slider_a]).gap(4.0).build(),
            vstack([slider_b_label, slider_b]).gap(4.0).build(),
        ]);

        vstack([inputs_panel, checks_panel, sliders_panel])
            .gap(12.0)
            .build()
    }

    // ── Tab: Data ───────────────────────────────────────────────────────
    fn build_data_tab(&self, theme: &StudioTheme) -> View {
        let tc = theme.colors();

        // Select panel
        let select_label = label("Export target")
            .font_size(theme.small_size())
            .color(tc.text_secondary)
            .build();

        let target_select = select(
            &["Lumina (Rust)", "SwiftUI", "Compose", "HTML/CSS"],
            &self.select_value,
        )
        .open_signal(&self.select_open)
        .theme(theme)
        .build();

        let select_panel = panel().theme(theme).build(vec![
            section_label("Select", theme),
            select_label,
            target_select,
        ]);

        // Nested panels demo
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

        // Surface swatches panel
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

    // ── Tab: Feedback ───────────────────────────────────────────────────
    fn build_feedback_tab(&self, theme: &StudioTheme) -> View {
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

        // Typography sample panel — sizes adapt to the current preset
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

    fn save_preferences(&self) {
        let settings = Settings {
            version: 1,
            appearance: preferences::AppearanceSettings {
                scheme: if self.manual_theme_override.get_untracked() {
                    SchemePreference::Fixed(self.scheme.get_untracked())
                } else {
                    SchemePreference::System
                },
                size_preset: self.size_preset.get_untracked(),
            },
        };
        if let Err(e) = settings.save() {
            eprintln!("Failed to save preferences: {e}");
        }
    }

    fn rebuild_ui(&mut self) {
        let view = self.build_ui();

        if let Some(ref mut existing_tree) = self.view_tree {
            if let Err(e) = existing_tree.set_root(view) {
                eprintln!("Failed to set root: {e}");
                return;
            }
        } else {
            let mut new_tree = match ViewTree::new(view) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("Failed to create ViewTree: {e}");
                    return;
                }
            };
            new_tree
                .set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
            self.view_tree = Some(new_tree);
        }

        self.needs_rebuild = false;
    }

    fn check_state_changes(&mut self) {
        let tab = self.active_tab.get_untracked();
        let scheme = self.scheme.get_untracked();
        let sa = self.slider_a.get_untracked();
        let sb = self.slider_b.get_untracked();
        let ca = self.check_a.get_untracked();
        let cb = self.check_b.get_untracked();
        let cc = self.check_c.get_untracked();
        let sel = self.select_value.get_untracked();
        let size = self.size_preset.get_untracked();

        let sa_bits = (sa * 10.0) as u64;
        let sb_bits = (sb * 10.0) as u64;

        // Scheme discriminant as u8 for the state tuple
        let scheme_idx = match scheme {
            Scheme::Light => 0u8,
            Scheme::Dark => 1,
            Scheme::TrueBlack => 2,
            Scheme::HighContrast => 3,
        };

        type State = (
            usize,
            u8,
            u64,
            u64,
            bool,
            bool,
            bool,
            Option<usize>,
            SizePreset,
        );

        use std::cell::Cell;
        thread_local! {
            static LAST: Cell<State> =
                const { Cell::new((999, 0, 0, 0, false, false, false, None, SizePreset::Compact)) };
        }

        LAST.with(|last| {
            let prev = last.get();
            let curr = (
                tab, scheme_idx, sa_bits, sb_bits, ca, cb, cc, sel, size,
            );
            if prev != curr {
                // Save preferences when scheme or size changes
                if prev.1 != curr.1 || prev.8 != curr.8 {
                    self.save_preferences();
                }
                last.set(curr);
                self.needs_rebuild = true;
            }
        });

        // Text field cursor blink — skip while a dropdown overlay is open,
        // because a full rebuild destroys the overlay and causes flicker.
        if !self.select_open.get_untracked() {
            let blink_ms = self.theme().text_input().cursor_blink_ms;
            if self.search_field.needs_redraw(blink_ms) || self.name_field.needs_redraw(blink_ms)
            {
                self.needs_rebuild = true;
            }
        }
    }
}

// =============================================================================
// Helpers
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

// =============================================================================
// Application Handler
// =============================================================================

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let (renderer, window) = match pollster::block_on(Renderer::create_window(
            Window::default_attributes()
                .with_title("Lumina Builder \u{2014} Studio Theme")
                .with_maximized(true)
                .with_min_inner_size(LogicalSize::new(500, 400)),
            event_loop,
        )) {
            Ok(rw) => rw,
            Err(e) => {
                eprintln!("Failed to create renderer: {e}");
                event_loop.exit();
                return;
            }
        };

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.start_time = Instant::now();
        self.rebuild_ui();

        println!("Lumina Builder \u{2014} Studio Theme Preview");
        println!("========================================");
        println!();
        println!("Controls:");
        println!(
            "  D: Cycle theme (Light \u{2192} Dark \u{2192} True Black \u{2192} High Contrast)"
        );
        println!("  [ / ]: Decrease / increase UI size");
        println!("  1-4: Switch tabs");
        println!("  Q/Escape: Quit");
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(renderer), Some(tree)) = (&mut self.renderer, &mut self.view_tree) {
            renderer.dispatch_event(tree, &event);

            // Follow system color scheme unless manually overridden
            let system_dark = renderer.color_scheme().is_dark();
            if system_dark != self.last_system_dark {
                self.last_system_dark = system_dark;
                self.manual_theme_override.set(false);
                self.scheme.set(if system_dark {
                    Scheme::Dark
                } else {
                    Scheme::Light
                });
                self.needs_rebuild = true;
            } else if !self.manual_theme_override.get_untracked() {
                let current_dark = self.scheme.get_untracked().is_dark();
                if current_dark != system_dark {
                    self.scheme.set(if system_dark {
                        Scheme::Dark
                    } else {
                        Scheme::Light
                    });
                    self.needs_rebuild = true;
                }
            }
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                if !pressed {
                    return;
                }

                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape | KeyCode::KeyQ) => {
                        event_loop.exit();
                    }
                    PhysicalKey::Code(KeyCode::KeyD) => {
                        self.scheme.update(|s| *s = s.next());
                        self.manual_theme_override.set(true);
                        self.needs_rebuild = true;
                    }
                    PhysicalKey::Code(KeyCode::BracketRight) => {
                        let current = self.size_preset.get_untracked();
                        let next = current.next();
                        if next != current {
                            self.size_preset.set(next);
                            self.needs_rebuild = true;
                        }
                    }
                    PhysicalKey::Code(KeyCode::BracketLeft) => {
                        let current = self.size_preset.get_untracked();
                        let prev = current.prev();
                        if prev != current {
                            self.size_preset.set(prev);
                            self.needs_rebuild = true;
                        }
                    }
                    PhysicalKey::Code(KeyCode::Digit1) => self.active_tab.set(0),
                    PhysicalKey::Code(KeyCode::Digit2) => self.active_tab.set(1),
                    PhysicalKey::Code(KeyCode::Digit3) => self.active_tab.set(2),
                    PhysicalKey::Code(KeyCode::Digit4) => self.active_tab.set(3),
                    _ => {}
                }
            }

            WindowEvent::Resized(_) => {
                self.rebuild_ui();
            }

            WindowEvent::RedrawRequested => {
                self.check_state_changes();

                if self.needs_rebuild {
                    self.rebuild_ui();
                }

                let Some(renderer) = &mut self.renderer else {
                    return;
                };
                let Some(tree) = &mut self.view_tree else {
                    return;
                };

                self.engine.update_timing();
                while self.engine.consume_tick() {
                    self.engine
                        .tick_animations(renderer.interaction_state_mut());
                    tree.update_overlay_animations(self.engine.tick_rate().as_secs_f32());
                }

                let bg = match self.scheme.get_untracked() {
                    Scheme::Light => light::SURFACE_0,
                    Scheme::Dark => dark::SURFACE_0,
                    Scheme::TrueBlack => trueblack::SURFACE_0,
                    Scheme::HighContrast => highcontrast::SURFACE_0,
                };
                let clear_color = wgpu::Color {
                    r: bg.r as f64,
                    g: bg.g as f64,
                    b: bg.b as f64,
                    a: 1.0,
                };

                let time = self.start_time.elapsed().as_secs_f32();

                let result = renderer
                    .frame(clear_color, time)
                    .map(|frame| frame.animated_view_tree(tree).present());

                match result {
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => eprintln!("Render error: {e}"),
                    Err(e) => eprintln!("Frame error: {e}"),
                }

                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

// =============================================================================
// Entry Point
// =============================================================================

fn main() -> Result<(), Box<dyn std::error::Error>> {
    env_logger::init();

    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = App::new();
    event_loop.run_app(&mut app)?;
    Ok(())
}
