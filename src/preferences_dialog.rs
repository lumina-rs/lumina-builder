//! Preferences dialog — modal UI for editing user settings.
//!
//! A split-view dialog with category sidebar (Appearance, Projects, Editor)
//! and per-category property panels. Opened via Cmd+, or Edit > Preferences.

use lumina::{EventResult, FontWeight, Overflow, Signal, Style, View};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{self, NumberInputState, TextFieldState};
use lumina_ui::{Modal, split_view};

use crate::preferences::{CanvasBackground, Settings};
use crate::theme::{Scheme, SizePreset};

// =============================================================================
// Preferences State
// =============================================================================

/// Persistent state for the preferences dialog, surviving across open/close.
#[derive(Clone)]
pub struct PreferencesState {
    /// Whether the dialog is visible.
    pub visible: Signal<bool>,

    /// Active category index (0=Appearance, 1=Projects, 2=Editor).
    category: Signal<usize>,

    /// Search/filter text.
    search: TextFieldState,

    // ── Appearance signals ───────────────────────────────────────────────
    scheme_idx: Signal<Option<usize>>,
    scheme_open: Signal<bool>,
    size_idx: Signal<Option<usize>>,
    size_open: Signal<bool>,
    canvas_bg_idx: Signal<Option<usize>>,
    canvas_bg_open: Signal<bool>,
    canvas_bg_custom: TextFieldState,
    accent_color: TextFieldState,
    accent_enabled: Signal<bool>,

    // ── Project signals ─────────────────────────────────────────────────
    save_dir: TextFieldState,

    // ── Editor signals ──────────────────────────────────────────────────
    grid_visible: Signal<bool>,
    grid_spacing: NumberInputState,
    snap_to_grid: Signal<bool>,
    rulers_visible: Signal<bool>,
    default_zoom: NumberInputState,
    pan_inertia: Signal<bool>,
}

impl PreferencesState {
    /// Create preferences state from the current settings on disk.
    pub fn new(settings: &Settings) -> Self {
        let scheme_idx = match &settings.appearance.scheme {
            crate::preferences::SchemePreference::System => 0,
            crate::preferences::SchemePreference::Fixed(s) => match s {
                Scheme::Light => 1,
                Scheme::Dark => 2,
                Scheme::TrueBlack => 3,
                Scheme::HighContrast => 4,
            },
        };
        let size_idx = match settings.appearance.size_preset {
            SizePreset::Compact => 0,
            SizePreset::Default => 1,
            SizePreset::Large => 2,
            SizePreset::ExtraLarge => 3,
        };
        let canvas_bg_idx = settings.appearance.canvas_background.index();
        let canvas_bg_custom = match &settings.appearance.canvas_background {
            CanvasBackground::Custom(hex) => hex.clone(),
            _ => String::new(),
        };
        let accent_text = settings
            .appearance
            .accent_color
            .clone()
            .unwrap_or_default();
        let accent_enabled = settings.appearance.accent_color.is_some();

        Self {
            visible: Signal::new(false),
            category: Signal::new(0),
            search: TextFieldState::new(""),
            scheme_idx: Signal::new(Some(scheme_idx)),
            scheme_open: Signal::new(false),
            size_idx: Signal::new(Some(size_idx)),
            size_open: Signal::new(false),
            canvas_bg_idx: Signal::new(Some(canvas_bg_idx)),
            canvas_bg_open: Signal::new(false),
            canvas_bg_custom: TextFieldState::new(&canvas_bg_custom),
            accent_color: TextFieldState::new(&accent_text),
            accent_enabled: Signal::new(accent_enabled),
            save_dir: TextFieldState::new(&settings.project.default_save_dir),
            grid_visible: Signal::new(settings.editor.grid_visible),
            grid_spacing: NumberInputState::new(settings.editor.grid_spacing),
            snap_to_grid: Signal::new(settings.editor.snap_to_grid),
            rulers_visible: Signal::new(settings.editor.rulers_visible),
            default_zoom: NumberInputState::new(settings.editor.default_zoom * 100.0),
            pan_inertia: Signal::new(settings.editor.pan_inertia),
        }
    }

    /// Snapshot current signal values into a `Settings` struct for saving.
    pub fn to_settings(&self) -> Settings {
        use crate::preferences::*;

        let scheme = match self.scheme_idx.get_untracked().unwrap_or(0) {
            1 => SchemePreference::Fixed(Scheme::Light),
            2 => SchemePreference::Fixed(Scheme::Dark),
            3 => SchemePreference::Fixed(Scheme::TrueBlack),
            4 => SchemePreference::Fixed(Scheme::HighContrast),
            _ => SchemePreference::System,
        };
        let size_preset = match self.size_idx.get_untracked().unwrap_or(0) {
            1 => SizePreset::Default,
            2 => SizePreset::Large,
            3 => SizePreset::ExtraLarge,
            _ => SizePreset::Compact,
        };
        let canvas_background = match self.canvas_bg_idx.get_untracked().unwrap_or(0) {
            1 => CanvasBackground::SystemWindow,
            2 => {
                let hex = self.canvas_bg_custom.get_untracked();
                CanvasBackground::Custom(hex)
            }
            _ => CanvasBackground::ThemeDefault,
        };
        let accent_color = if self.accent_enabled.get_untracked() {
            let hex = self.accent_color.get_untracked();
            if hex.is_empty() { None } else { Some(hex) }
        } else {
            None
        };

        Settings {
            version: 1,
            appearance: AppearanceSettings {
                scheme,
                size_preset,
                accent_color,
                canvas_background,
            },
            project: ProjectSettings {
                default_save_dir: self.save_dir.get_untracked(),
            },
            editor: EditorSettings {
                grid_visible: self.grid_visible.get_untracked(),
                grid_spacing: self.grid_spacing.get_untracked(),
                snap_to_grid: self.snap_to_grid.get_untracked(),
                rulers_visible: self.rulers_visible.get_untracked(),
                default_zoom: self.default_zoom.get_untracked() / 100.0,
                pan_inertia: self.pan_inertia.get_untracked(),
            },
        }
    }

    /// Build the modal (headless — no trigger). Wire the signal externally.
    pub fn build(&self) -> View {
        let state = self.clone();
        Modal::new(&self.visible)
            .key("preferences-modal")
            .content(move || state.build_dialog())
            .build()
    }

    fn build_dialog(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let body = theme.font_size();

        // ── Category sidebar ────────────────────────────────────────────
        let categories = ["Appearance", "Projects", "Editor"];
        let sidebar_items: Vec<View> = categories
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let is_active = self.category.get() == i;
                let text_color = if is_active { tc.primary } else { tc.text };
                let mut row = label(*name).font_size(body).color(text_color).build();
                if is_active {
                    row = row.with_style(|s| {
                        s.background(tc.primary.with_alpha(0.1)).corner_radius(4.0)
                    });
                }
                row = row
                    .with_style(|s| {
                        s.padding_vh(6.0, 8.0).width_percent(100.0)
                    })
                    .on_pointer_down({
                        let cat = self.category.clone();
                        move |_| {
                            cat.set(i);
                            EventResult::Consume
                        }
                    });
                row
            })
            .collect();

        let sidebar = vstack(sidebar_items)
            .gap(2.0)
            .build()
            .with_style(|s| s.padding(12.0).width_percent(100.0));

        // ── Content area ────────────────────────────────────────────────
        let content = match self.category.get() {
            0 => self.build_appearance(&*theme),
            1 => self.build_projects(&*theme),
            2 => self.build_editor(&*theme),
            _ => View::new(),
        };

        let content_panel = vstack(vec![content])
            .build()
            .with_style(|s| {
                s.padding(16.0)
                    .width_percent(100.0)
                    .overflow(Overflow::Hidden)
            });

        // ── Search bar ──────────────────────────────────────────────────
        let search = widgets::text_input(&self.search)
            .key("prefs-search")
            .placeholder("Search settings\u{2026}")
            .build()
            .with_style(|s| s.width_percent(100.0));

        // ── Title + close ───────────────────────────────────────────────
        let title = label("Preferences")
            .font_size(body + 4.0)
            .color(tc.text)
            .build();
        let close_btn = widgets::button("Done")
            .variant(widgets::ButtonVariant::Primary)
            .build()
            .on_pointer_down({
                let visible = self.visible.clone();
                let state = self.clone();
                move |_| {
                    let settings = state.to_settings();
                    if let Err(e) = settings.save() {
                        eprintln!("Failed to save preferences: {e}");
                    }
                    visible.set(false);
                    EventResult::Consume
                }
            });

        let header = hstack(vec![title, View::new().with_style(|s| s.flex_grow(1.0)), close_btn])
            .build()
            .with_style(|s| s.width_percent(100.0).padding_vh(0.0, 16.0).padding_top(16.0));

        // ── Reset all button ────────────────────────────────────────────
        let reset_btn = widgets::button("Reset All to Defaults")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_pointer_down({
                let state = self.clone();
                move |_| {
                    let defaults = Settings::default();
                    state.apply_settings(&defaults);
                    EventResult::Consume
                }
            });

        let footer = hstack(vec![reset_btn, View::new().with_style(|s| s.flex_grow(1.0))])
            .build()
            .with_style(|s| s.width_percent(100.0).padding_vh(8.0, 16.0));

        // ── Split view: sidebar | content ───────────────────────────────
        let split_ratio = Signal::new(0.25);
        let body_split = split_view(sidebar, content_panel)
            .ratio(&split_ratio)
            .min_first(120.0)
            .max_first(200.0)
            .min_second(300.0)
            .build();

        let body_area = View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden),
            )
            .child(body_split);

        // ── Dialog container ────────────────────────────────────────────
        let search_row = search.with_style(|s| s.padding_vh(8.0, 16.0));

        View::new()
            .style(
                Style::new()
                    .width(600.0)
                    .height(480.0)
                    .background(tc.surface_elevated)
                    .corner_radius(12.0)
                    .border(1.0, tc.border)
                    .overflow(Overflow::Hidden)
                    .column(),
            )
            .children(vec![header, search_row, body_area, footer])
    }

    // ── Category panels ──────────────────────────────────────────────────

    fn build_appearance(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let small = theme.small_size();

        let mut items = Vec::new();

        // Section: Color Scheme
        let scheme_labels = ["System", "Light", "Dark", "True Black", "High Contrast"];
        items.push(pref_row(
            "Color Scheme",
            widgets::select(&scheme_labels, &self.scheme_idx)
                .open_signal(&self.scheme_open)
                .build(),
            tc.text_secondary,
            small,
        ));

        // Section: Size Preset
        let size_labels = ["Compact", "Default", "Large", "Extra Large"];
        items.push(pref_row(
            "UI Size",
            widgets::select(&size_labels, &self.size_idx)
                .open_signal(&self.size_open)
                .build(),
            tc.text_secondary,
            small,
        ));

        // Section: Accent Color
        items.push(
            widgets::toggle(&self.accent_enabled, "Custom accent color")
                .build(),
        );
        if self.accent_enabled.get() {
            items.push(pref_row(
                "Accent Hex",
                widgets::text_input(&self.accent_color)
                    .key("prefs-accent-hex")
                    .placeholder("#E2BA5A")
                    .build(),
                tc.text_secondary,
                small,
            ));
        }

        // Section: Canvas Background
        let bg_labels = ["Theme Default", "System Window", "Custom"];
        items.push(pref_row(
            "Canvas Background",
            widgets::select(&bg_labels, &self.canvas_bg_idx)
                .open_signal(&self.canvas_bg_open)
                .build(),
            tc.text_secondary,
            small,
        ));
        if self.canvas_bg_idx.get() == Some(2) {
            items.push(pref_row(
                "Background Hex",
                widgets::text_input(&self.canvas_bg_custom)
                    .key("prefs-canvas-bg-hex")
                    .placeholder("#FFFFFF")
                    .build(),
                tc.text_secondary,
                small,
            ));
        }

        vstack(items)
            .gap(8.0)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_projects(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.font_size();
        let small = theme.small_size();

        let mut items = Vec::new();

        items.push(section_heading("Default Save Directory", tc.text, body));
        items.push(
            widgets::text_input(&self.save_dir)
                .key("prefs-save-dir")
                .placeholder("~/Documents/Lumina Projects/")
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );

        items.push(
            label("More project settings (recent projects, auto-save, templates) coming soon.")
                .font_size(small)
                .color(tc.text_tertiary)
                .build(),
        );

        vstack(items)
            .gap(8.0)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_editor(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.font_size();
        let small = theme.small_size();

        let mut items = Vec::new();

        // Grid
        items.push(section_heading("Grid", tc.text, body));
        items.push(widgets::toggle(&self.grid_visible, "Show grid").build());
        items.push(
            pref_row(
                "Spacing (px)",
                widgets::number_input(&self.grid_spacing)
                    .key("prefs-grid-spacing")
                    .range(1.0, 64.0)
                    .step(1.0)
                    .precision(0)
                    .build(),
                tc.text_secondary,
                small,
            ),
        );
        items.push(widgets::toggle(&self.snap_to_grid, "Snap to grid").build());

        // Rulers
        items.push(section_heading("Rulers", tc.text, body));
        items.push(widgets::toggle(&self.rulers_visible, "Show rulers").build());

        // Zoom
        items.push(section_heading("Zoom", tc.text, body));
        items.push(
            pref_row(
                "Default zoom (%)",
                widgets::number_input(&self.default_zoom)
                    .key("prefs-default-zoom")
                    .range(25.0, 400.0)
                    .step(25.0)
                    .precision(0)
                    .build(),
                tc.text_secondary,
                small,
            ),
        );

        // Pan
        items.push(section_heading("Pan", tc.text, body));
        items.push(widgets::toggle(&self.pan_inertia, "Pan inertia (momentum)").build());

        vstack(items)
            .gap(8.0)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    /// Apply a `Settings` snapshot back to all signals (used by Reset All).
    fn apply_settings(&self, s: &Settings) {
        use crate::preferences::SchemePreference;

        let scheme_idx = match &s.appearance.scheme {
            SchemePreference::System => 0,
            SchemePreference::Fixed(scheme) => match scheme {
                Scheme::Light => 1,
                Scheme::Dark => 2,
                Scheme::TrueBlack => 3,
                Scheme::HighContrast => 4,
            },
        };
        self.scheme_idx.set(Some(scheme_idx));

        let size_idx = match s.appearance.size_preset {
            SizePreset::Compact => 0,
            SizePreset::Default => 1,
            SizePreset::Large => 2,
            SizePreset::ExtraLarge => 3,
        };
        self.size_idx.set(Some(size_idx));

        self.canvas_bg_idx.set(Some(s.appearance.canvas_background.index()));
        if let CanvasBackground::Custom(hex) = &s.appearance.canvas_background {
            self.canvas_bg_custom.set(hex);
        } else {
            self.canvas_bg_custom.set("");
        }

        match &s.appearance.accent_color {
            Some(hex) => {
                self.accent_enabled.set(true);
                self.accent_color.set(hex);
            }
            None => {
                self.accent_enabled.set(false);
                self.accent_color.set("");
            }
        }

        self.save_dir.set(&s.project.default_save_dir);

        self.grid_visible.set(s.editor.grid_visible);
        self.grid_spacing.set(s.editor.grid_spacing);
        self.snap_to_grid.set(s.editor.snap_to_grid);
        self.rulers_visible.set(s.editor.rulers_visible);
        self.default_zoom.set(s.editor.default_zoom * 100.0);
        self.pan_inertia.set(s.editor.pan_inertia);
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn section_heading(text: &str, color: lumina::Color, font_size: f32) -> View {
    label(text)
        .font_size(font_size)
        .color(color)
        .weight(FontWeight::Bold)
        .build()
        .with_style(|s| s.padding_top(4.0))
}

fn pref_row(
    lbl: &str,
    control: View,
    label_color: lumina::Color,
    label_size: f32,
) -> View {
    hstack(vec![
        label(lbl)
            .font_size(label_size)
            .color(label_color)
            .build()
            .with_style(|s| s.width(120.0)),
        control.with_style(|s| s.flex_grow(1.0)),
    ])
    .gap(8.0)
    .build()
    .with_style(|s| s.width_percent(100.0))
}
