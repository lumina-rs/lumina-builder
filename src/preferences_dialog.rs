//! Preferences dialog — modal UI for editing user settings.
//!
//! A two-column dialog with category sidebar (Appearance, Projects, Editor)
//! and per-category property panels. Opened via Cmd+, or Edit > Preferences.
//!
//! Save model: appearance and zoom changes apply to live signals immediately
//! (live preview) — appearance changes restyle the running UI via
//! [`LiveAppearance`]. "Save" persists to disk and updates the shared in-memory
//! [`Settings`]. "Cancel", Escape, or clicking outside reverts all signals to
//! the snapshot taken when the dialog was opened.

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, Key, KeyEvent, Overflow, Role, Signal,
    Style, StyleOverride, View,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig, FileFilter};
use lumina_ui::layout::{Divider, columns, hstack, label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::widgets::{self, ColorSwatchState, NumberInputState, TextFieldState, dialog_shell};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState, scroll_view};

use crate::preferences::{
    BuilderTheme, CanvasBackground, LiveAppearance, MAX_AUTOSAVE_INTERVAL_SECS,
    MIN_AUTOSAVE_INTERVAL_SECS, SchemePreference, Settings, format_hex_color, parse_hex_color,
};
use crate::theme::SizePreset;

/// Default custom accent color seed (studio amber) when enabling a custom accent
/// for the first time.
const DEFAULT_CUSTOM_ACCENT: Color = Color::hex(0xE2BA5A);

/// Default custom canvas background seed when selecting Custom for the first time.
const DEFAULT_CUSTOM_CANVAS_BG: Color = Color::hex(0x1E1D1B);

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

    // ── Appearance signals ───────────────────────────────────────────────
    builder_theme_idx: Signal<Option<usize>>,
    builder_theme_open: Signal<bool>,
    theme_file_path: TextFieldState,
    scheme_idx: Signal<Option<usize>>,
    scheme_open: Signal<bool>,
    size_idx: Signal<Option<usize>>,
    size_open: Signal<bool>,
    canvas_bg_idx: Signal<Option<usize>>,
    canvas_bg_open: Signal<bool>,
    canvas_bg_swatch: ColorSwatchState,
    accent_swatch: ColorSwatchState,
    accent_enabled: Signal<bool>,

    // ── Project signals ─────────────────────────────────────────────────
    save_dir: TextFieldState,
    show_welcome_on_startup: Signal<bool>,
    remember_project_template: Signal<bool>,
    autosave_enabled: Signal<bool>,
    autosave_interval_secs: NumberInputState,

    // ── Editor signals ──────────────────────────────────────────────────
    default_zoom: NumberInputState,
    lint_badges_visible: Signal<bool>,

    /// Scroll state for the content panel.
    pub scroll: Signal<ScrollState>,

    /// Snapshot of settings when the dialog was last opened, for cancel/revert.
    pub open_snapshot: Signal<Option<Settings>>,

    /// Live appearance signals — written on every appearance edit so the
    /// theme and canvas update immediately, and on cancel/reset so they revert.
    live: LiveAppearance,

    /// Shared in-memory settings cell — kept in sync with `Workspace` and
    /// shortcuts so saving preferences never gets clobbered by recent-project
    /// bookkeeping (and vice versa).
    shared_settings: Rc<RefCell<Settings>>,

    /// Monotonic revision bumped whenever settings or recent projects change,
    /// so reactive views (Welcome screen, Projects recent count) refresh.
    settings_revision: Signal<u64>,
}

impl PreferencesState {
    /// Create standalone preferences state from a `Settings` value.
    #[cfg(test)]
    pub fn new(settings: &Settings, live: LiveAppearance) -> Self {
        Self::with_shared(
            Rc::new(RefCell::new(settings.clone())),
            Signal::new(0),
            live,
        )
    }

    /// Create preferences state backed by a shared `Settings` cell and revision
    /// counter so the dialog, shortcuts, and workspace share one source of truth.
    pub fn with_shared(
        shared_settings: Rc<RefCell<Settings>>,
        settings_revision: Signal<u64>,
        live: LiveAppearance,
    ) -> Self {
        let settings = shared_settings.borrow().clone();
        let initial_accent = settings
            .appearance
            .accent_color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or(DEFAULT_CUSTOM_ACCENT);
        let initial_canvas_bg = match &settings.appearance.canvas_background {
            CanvasBackground::Custom(hex) => {
                parse_hex_color(hex).unwrap_or(DEFAULT_CUSTOM_CANVAS_BG)
            }
            _ => DEFAULT_CUSTOM_CANVAS_BG,
        };
        let initial_theme_file = match &settings.appearance.builder_theme {
            BuilderTheme::File(path) => path.clone(),
            _ => String::new(),
        };
        Self {
            visible: Signal::new(false),
            category: Signal::new(0),
            builder_theme_idx: Signal::new(Some(settings.appearance.builder_theme.to_index())),
            builder_theme_open: Signal::new(false),
            theme_file_path: TextFieldState::new(&initial_theme_file),
            scheme_idx: Signal::new(Some(settings.appearance.scheme.to_index())),
            scheme_open: Signal::new(false),
            size_idx: Signal::new(Some(settings.appearance.size_preset.to_index())),
            size_open: Signal::new(false),
            canvas_bg_idx: Signal::new(Some(settings.appearance.canvas_background.index())),
            canvas_bg_open: Signal::new(false),
            canvas_bg_swatch: ColorSwatchState::new(initial_canvas_bg),
            accent_swatch: ColorSwatchState::new(initial_accent),
            accent_enabled: Signal::new(settings.appearance.accent_color.is_some()),
            save_dir: TextFieldState::new(&settings.project.default_save_dir),
            show_welcome_on_startup: Signal::new(settings.project.show_welcome_on_startup),
            remember_project_template: Signal::new(settings.project.remember_project_template),
            autosave_enabled: Signal::new(settings.project.autosave_enabled),
            autosave_interval_secs: NumberInputState::new(
                settings.project.effective_autosave_interval_secs() as f32,
            ),
            default_zoom: NumberInputState::new(settings.editor.default_zoom * 100.0),
            lint_badges_visible: Signal::new(settings.editor.lint_badges_visible),
            scroll: Signal::new(ScrollState::new()),
            open_snapshot: Signal::new(None),
            live,
            shared_settings,
            settings_revision,
        }
    }

    /// Returns the shared settings cell backing this preferences dialog.
    pub fn shared_settings(&self) -> Rc<RefCell<Settings>> {
        self.shared_settings.clone()
    }

    /// Returns the revision signal bumped when shared settings change.
    pub fn settings_revision(&self) -> Signal<u64> {
        self.settings_revision.clone()
    }

    /// Returns the live appearance handle managed by this dialog.
    pub fn live(&self) -> &LiveAppearance {
        &self.live
    }

    /// Snapshot current signal values into a `Settings` struct.
    ///
    /// Used for the cancel/revert snapshot — only the dialog-managed fields
    /// need to round-trip back into the dialog's signals via [`apply_settings`].
    /// Fields the dialog doesn't manage (e.g., `recent_projects`) are preserved
    /// when saving via [`apply_to`](Self::apply_to).
    ///
    /// [`apply_settings`]: Self::apply_settings
    pub fn to_settings(&self) -> Settings {
        let mut s = Settings::default();
        self.apply_to(&mut s);
        s
    }

    /// Mutates `target` in place with the dialog-managed fields, leaving
    /// any other fields (e.g., `recent_projects` or unexposed editor fields)
    /// untouched.
    pub fn apply_to(&self, target: &mut Settings) {
        let builder_theme = BuilderTheme::from_index(
            self.builder_theme_idx.get_untracked().unwrap_or(0),
            &self.theme_file_path.get_untracked(),
        );
        let scheme = SchemePreference::from_index(self.scheme_idx.get_untracked().unwrap_or(0));
        let size_preset = SizePreset::from_index(self.size_idx.get_untracked().unwrap_or(0));
        let canvas_background = match self.canvas_bg_idx.get_untracked().unwrap_or(0) {
            1 => CanvasBackground::SystemWindow,
            2 => CanvasBackground::Custom(format_hex_color(self.canvas_bg_swatch.color())),
            _ => CanvasBackground::ThemeDefault,
        };
        let accent_color = if self.accent_enabled.get_untracked() {
            Some(format_hex_color(self.accent_swatch.color()))
        } else {
            None
        };

        target.appearance.builder_theme = builder_theme;
        target.appearance.scheme = scheme;
        target.appearance.size_preset = size_preset;
        target.appearance.accent_color = accent_color;
        target.appearance.canvas_background = canvas_background;

        target.project.default_save_dir = self.save_dir.get_untracked();
        target.project.show_welcome_on_startup = self.show_welcome_on_startup.get_untracked();
        target.project.remember_project_template = self.remember_project_template.get_untracked();
        target.project.autosave_enabled = self.autosave_enabled.get_untracked();
        target.project.autosave_interval_secs =
            self.autosave_interval_secs.get_untracked().round().clamp(
                MIN_AUTOSAVE_INTERVAL_SECS as f32,
                MAX_AUTOSAVE_INTERVAL_SECS as f32,
            ) as u32;

        target.editor.default_zoom = (self.default_zoom.get_untracked() / 100.0)
            .clamp(crate::canvas::MIN_ZOOM, crate::canvas::MAX_ZOOM);
        target.editor.lint_badges_visible = self.lint_badges_visible.get_untracked();
    }

    /// Take a snapshot of current state (call when dialog opens).
    pub fn snapshot(&self) {
        self.open_snapshot.set(Some(self.to_settings()));
    }

    /// Closes any open select dropdowns inside the dialog.
    fn close_dropdowns(&self) {
        self.builder_theme_open.set(false);
        self.scheme_open.set(false);
        self.size_open.set(false);
        self.canvas_bg_open.set(false);
    }

    /// Switches active category, closing dropdowns and resetting scroll.
    fn select_category(&self, idx: usize) {
        if self.category.get_untracked() != idx {
            self.close_dropdowns();
            self.scroll.set(ScrollState::new());
            self.category.set(idx);
        }
    }

    /// Cancels editing: reverts live appearance and buffer signals to the
    /// open-time snapshot, clears the snapshot, and closes the dialog.
    pub fn cancel(&self) {
        self.close_dropdowns();
        if let Some(snapshot) = self.open_snapshot.get_untracked() {
            self.apply_settings(&snapshot);
        }
        self.open_snapshot.set(None);
        self.visible.set(false);
    }

    /// Persists the current dialog values into the shared `Settings` and disk,
    /// then closes the dialog.
    pub fn save(&self) {
        self.close_dropdowns();
        {
            let mut settings = self.shared_settings.borrow_mut();
            self.apply_to(&mut settings);
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.settings_revision.update(|r| *r += 1);
        self.open_snapshot.set(None);
        self.visible.set(false);
    }

    /// Build the modal (headless — no trigger). Wire the signal externally.
    pub fn build(&self) -> View {
        let state = self.clone();
        let dismiss_state = self.clone();
        Modal::new(&self.visible)
            .key("preferences-modal")
            .backdrop(ModalBackdrop::Blur {
                radius: 4.0,
                tint: Some(Color::BLACK.with_alpha(0.45)),
            })
            .dismiss_on_outside(false)
            .on_cancel(move || {
                dismiss_state.cancel();
            })
            .content(move || {
                // On first build after becoming visible: re-seed the editing
                // buffer from the shared settings (shortcuts or the Welcome
                // screen may have changed settings while the dialog was closed),
                // then snapshot for cancel/revert.
                if state.open_snapshot.get().is_none() {
                    let current = state.shared_settings.borrow().clone();
                    state.apply_settings(&current);
                    state.snapshot();
                }
                state.build_dialog()
            })
            .build()
    }

    fn build_dialog(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let body = theme.text_style(TextTier::Body);

        // ── Category sidebar ────────────────────────────────────────────
        let focus = theme.focus_ring();
        let categories = ["Appearance", "Projects", "Editor"];
        let cat_count = categories.len();
        let (sel_bg, sel_fg, sel_bar) = crate::theme::selected_row_colors(&*theme);
        let list_hover = theme.list().hover_background.unwrap_or(tc.hover_overlay);
        let sidebar_items: Vec<View> = categories
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let is_active = self.category.get() == i;
                let text_color = if is_active { sel_fg } else { tc.text };
                let bg = if is_active {
                    sel_bg
                } else {
                    lumina::Color::TRANSPARENT
                };
                let hover_bg = if is_active { sel_bg } else { list_hover };
                label(*name)
                    .typography(body)
                    .color(text_color)
                    .build()
                    .with_style(move |s| {
                        let s = s
                            .padding_vh(Space::Px(6.0), Space::Px(8.0))
                            .width_percent(100.0)
                            .background(bg)
                            .corner_radius(Radius::Px(4.0))
                            .cursor(CursorStyle::Pointer);
                        if is_active {
                            s.border_left(2.0, sel_bar)
                        } else {
                            s
                        }
                    })
                    .hover_style(StyleOverride::new().background(hover_bg))
                    .focused_style(
                        StyleOverride::new()
                            .outline(focus.width, tc.focus_ring)
                            .outline_offset(focus.offset),
                    )
                    .focusable(true)
                    .role(Role::Tab)
                    .label(*name)
                    .on_click({
                        let state = self.clone();
                        move || state.select_category(i)
                    })
            })
            .collect();

        let sidebar = vstack(sidebar_items)
            .gap(Space::Xs)
            .build()
            .with_style(|s| {
                s.padding(Space::Px(12.0))
                    .width(160.0)
                    .min_width(160.0)
                    .flex_shrink(0.0)
            })
            .role(Role::Navigation)
            .label("Settings categories")
            .on_key_down({
                let state = self.clone();
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    let current = state.category.get();
                    match key {
                        Key::Down | Key::Right => {
                            if current + 1 < cat_count {
                                state.select_category(current + 1);
                            }
                            EventResult::Consume
                        }
                        Key::Up | Key::Left => {
                            if current > 0 {
                                state.select_category(current - 1);
                            }
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            });

        // ── Content area ────────────────────────────────────────────────
        let content = match self.category.get() {
            0 => self.build_appearance(&*theme),
            1 => self.build_projects(&*theme),
            2 => self.build_editor(&*theme),
            _ => View::new(),
        };

        let content_inner = vstack(vec![content])
            .build()
            .with_style(|s| s.padding(Space::Px(16.0)).width_percent(100.0));

        let content_scroll = scroll_view(content_inner)
            .scroll(&self.scroll)
            .key_prefix("prefs-content")
            .build();

        let content_panel = View::new()
            .style(
                Style::new()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .column()
                    .overflow(Overflow::Hidden),
            )
            .child(content_scroll)
            .role(Role::TabPanel)
            .label(categories[self.category.get().min(categories.len() - 1)]);

        // ── Body: sidebar | divider | content ───────────────────────────
        let body_row = columns(vec![
            sidebar,
            Divider::vertical().color(tc.border).build(),
            content_panel,
        ])
        .gap(Space::Px(0.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_height(0.0).width_percent(100.0));

        // ── Footer leading action ───────────────────────────────────────
        let reset_btn = widgets::button("Reset All to Defaults")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_click({
                let state = self.clone();
                move || {
                    let defaults = Settings::default();
                    state.apply_settings(&defaults);
                }
            });

        let density = theme.density().scale;
        let dlg_w = 600.0_f32.min(820.0 / density);
        let dlg_h = 460.0_f32.min(580.0 / density);
        let cancel_state = self.clone();
        let save_state = self.clone();
        dialog_shell("Preferences", body_row)
            .size(dlg_w, dlg_h)
            .footer_leading(reset_btn)
            .cancel_label("Cancel")
            .on_cancel(move || cancel_state.cancel())
            .confirm_label("Save")
            .on_confirm(move || save_state.save())
            .build()
    }

    // ── Category panels ──────────────────────────────────────────────────

    fn build_appearance(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let small = theme.text_style(TextTier::Caption);
        let defaults = Settings::default();

        let mut items = Vec::new();

        // Builder Chrome Theme (Studio, any built-in lumina-ui theme, or TOML/JSON file)
        let active_theme_idx = self.builder_theme_idx.get().unwrap_or(0);
        let theme_labels = BuilderTheme::selector_labels();
        let theme_modified = active_theme_idx != defaults.appearance.builder_theme.to_index();
        items.push(pref_row_resettable(
            "Builder Theme",
            widgets::select(
                &theme_labels,
                &self.builder_theme_idx,
                &self.builder_theme_open,
            )
            .on_change({
                let live = self.live.clone();
                let path_field = self.theme_file_path.clone();
                move |idx, _| {
                    let next = BuilderTheme::from_index(idx, &path_field.get_untracked());
                    live.set_builder_theme(next);
                }
            })
            .build(),
            tc.text_secondary,
            small,
            field_reset_btn("builder-theme", "Builder Theme", theme_modified, {
                let idx_sig = self.builder_theme_idx.clone();
                let path_field = self.theme_file_path.clone();
                let live = self.live.clone();
                move || {
                    idx_sig.set(Some(BuilderTheme::Studio.to_index()));
                    path_field.set("");
                    live.set_builder_theme(BuilderTheme::Studio);
                }
            }),
        ));

        if active_theme_idx == BuilderTheme::CUSTOM_FILE_INDEX {
            let path_input = widgets::text_input(&self.theme_file_path)
                .placeholder("/path/to/my.theme.toml or .json")
                .on_change({
                    let live = self.live.clone();
                    move |text: &str| {
                        live.set_builder_theme(BuilderTheme::File(text.to_string()));
                    }
                })
                .build()
                .with_style(|s| s.flex_grow(1.0));

            #[cfg(not(target_arch = "wasm32"))]
            let file_row = {
                let browse_btn = widgets::button("Browse\u{2026}")
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .on_click({
                        let path_field = self.theme_file_path.clone();
                        let live = self.live.clone();
                        move || {
                            let cfg = FileDialogConfig::new().title("Select Theme File").filter(
                                FileFilter::new("Lumina Theme (TOML / JSON)", &["toml", "json"]),
                            );
                            if let Some(path) = FileDialog::open_file(cfg) {
                                let path_str = path.to_string_lossy().into_owned();
                                path_field.set(&path_str);
                                live.set_builder_theme(BuilderTheme::File(path_str));
                            }
                        }
                    });
                let reload_btn = widgets::button("Reload")
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .on_click({
                        let path_field = self.theme_file_path.clone();
                        let live = self.live.clone();
                        move || {
                            let p = path_field.get_untracked();
                            let _ = live.load_chrome_theme_file(&p);
                        }
                    });
                hstack(vec![path_input, browse_btn, reload_btn])
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0))
            };

            #[cfg(target_arch = "wasm32")]
            let file_row = path_input.with_style(|s| s.width_percent(100.0));

            items.push(pref_row("Theme File", file_row, tc.text_secondary, small));
            if let Some(err) = self.live.chrome_theme_error.get() {
                items.push(label(err).typography(small).color(tc.error).build());
            } else {
                items.push(
                    label("Edits saved to this TOML or JSON file hot-reload live.")
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build(),
                );
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let export_btn = widgets::button("Export Current Theme\u{2026}")
                .variant(widgets::ButtonVariant::Secondary)
                .build()
                .on_click({
                    let live = self.live.clone();
                    move || {
                        let cfg = FileDialogConfig::new()
                            .title("Export Builder Theme")
                            .default_name("builder.theme.toml")
                            .filter(FileFilter::new("TOML Theme", &["toml"]))
                            .filter(FileFilter::new("JSON Theme", &["json"]));
                        if let Some(path) = FileDialog::save_file(cfg) {
                            let current = ThemeContext::current_theme();
                            let theme_cfg = lumina_ui::ThemeConfig::from_theme(current.as_ref());
                            let is_json = path
                                .extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| e.eq_ignore_ascii_case("json"));
                            let serialized = if is_json {
                                theme_cfg.to_json()
                            } else {
                                theme_cfg.to_toml()
                            };
                            match serialized {
                                Ok(text) => {
                                    if let Err(e) = std::fs::write(&path, text) {
                                        live.chrome_theme_error
                                            .set(Some(format!("Failed to write theme: {e}")));
                                    } else {
                                        live.chrome_theme_error.set(None);
                                    }
                                }
                                Err(e) => {
                                    live.chrome_theme_error.set(Some(e.to_string()));
                                }
                            }
                        }
                    }
                });
            items.push(pref_row(
                "Starter File",
                export_btn,
                tc.text_secondary,
                small,
            ));
        }

        // UI Size applies to every builder theme (Studio, built-ins, and custom files).
        let size_labels = ["Compact", "Default", "Large", "Extra Large"];
        let default_size_idx = defaults.appearance.size_preset.to_index();
        let size_modified = self.size_idx.get().unwrap_or(default_size_idx) != default_size_idx;
        items.push(pref_row_resettable(
            "UI Size",
            widgets::select(&size_labels, &self.size_idx, &self.size_open)
                .on_change({
                    let live = self.live.clone();
                    move |idx, _| live.set_size(SizePreset::from_index(idx))
                })
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn("ui-size", "UI Size", size_modified, {
                let idx_sig = self.size_idx.clone();
                let live = self.live.clone();
                move || {
                    let def = SizePreset::default();
                    idx_sig.set(Some(def.to_index()));
                    live.set_size(def);
                }
            }),
        ));

        if active_theme_idx == 0 {
            // Color Scheme (Studio)
            let scheme_labels = ["System", "Light", "Dark", "True Black", "High Contrast"];
            let default_scheme_idx = defaults.appearance.scheme.to_index();
            let scheme_modified =
                self.scheme_idx.get().unwrap_or(default_scheme_idx) != default_scheme_idx;
            items.push(pref_row_resettable(
                "Color Scheme",
                widgets::select(&scheme_labels, &self.scheme_idx, &self.scheme_open)
                    .on_change({
                        let live = self.live.clone();
                        move |idx, _| live.set_scheme(&SchemePreference::from_index(idx))
                    })
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn("color-scheme", "Color Scheme", scheme_modified, {
                    let idx_sig = self.scheme_idx.clone();
                    let live = self.live.clone();
                    move || {
                        let def = SchemePreference::default();
                        idx_sig.set(Some(def.to_index()));
                        live.set_scheme(&def);
                    }
                }),
            ));

            // Custom Accent Color (live-previewed via StudioTheme)
            let accent_modified = self.accent_enabled.get();
            items.push(toggle_row_resettable(
                widgets::toggle(&self.accent_enabled, "Custom accent color")
                    .on_change({
                        let live = self.live.clone();
                        let swatch = self.accent_swatch.clone();
                        move |enabled| {
                            if enabled {
                                live.set_accent_color(Some(swatch.color()));
                            } else {
                                live.set_accent_color(None);
                            }
                        }
                    })
                    .build(),
                field_reset_btn("accent-color", "Custom accent color", accent_modified, {
                    let enabled_sig = self.accent_enabled.clone();
                    let swatch = self.accent_swatch.clone();
                    let live = self.live.clone();
                    move || {
                        enabled_sig.set(false);
                        swatch.seed(DEFAULT_CUSTOM_ACCENT);
                        live.set_accent_color(None);
                    }
                }),
            ));
            if self.accent_enabled.get() {
                let current_hex = format_hex_color(self.accent_swatch.color());
                let picker = widgets::color_swatch(&self.accent_swatch)
                    .label("Accent Color")
                    .key("prefs-accent-swatch")
                    .on_change({
                        let live = self.live.clone();
                        move |color: Color| {
                            live.set_accent_color(Some(color));
                        }
                    })
                    .build();
                let hex_lbl = label(&current_hex)
                    .typography(small)
                    .color(tc.text_secondary)
                    .build();
                let swatch_row = hstack(vec![picker, hex_lbl])
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build();
                items.push(pref_row(
                    "Accent Color",
                    swatch_row,
                    tc.text_secondary,
                    small,
                ));
            }
        }

        // Canvas Background (live-previewed on the canvas pasteboard)
        let bg_labels = ["Theme Default", "System Window", "Custom"];
        let default_bg_idx = defaults.appearance.canvas_background.index();
        let bg_modified = self.canvas_bg_idx.get().unwrap_or(default_bg_idx) != default_bg_idx;
        items.push(pref_row_resettable(
            "Canvas Background",
            widgets::select(&bg_labels, &self.canvas_bg_idx, &self.canvas_bg_open)
                .on_change({
                    let live = self.live.clone();
                    let swatch = self.canvas_bg_swatch.clone();
                    move |idx, _| {
                        let bg = match idx {
                            1 => CanvasBackground::SystemWindow,
                            2 => CanvasBackground::Custom(format_hex_color(swatch.color())),
                            _ => CanvasBackground::ThemeDefault,
                        };
                        live.set_canvas_background(bg);
                    }
                })
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn("canvas-bg", "Canvas Background", bg_modified, {
                let idx_sig = self.canvas_bg_idx.clone();
                let swatch = self.canvas_bg_swatch.clone();
                let live = self.live.clone();
                move || {
                    idx_sig.set(Some(CanvasBackground::ThemeDefault.index()));
                    swatch.seed(DEFAULT_CUSTOM_CANVAS_BG);
                    live.set_canvas_background(CanvasBackground::ThemeDefault);
                }
            }),
        ));
        if self.canvas_bg_idx.get() == Some(2) {
            let current_hex = format_hex_color(self.canvas_bg_swatch.color());
            let picker = widgets::color_swatch(&self.canvas_bg_swatch)
                .label("Canvas Background Color")
                .key("prefs-canvas-bg-swatch")
                .on_change({
                    let live = self.live.clone();
                    move |color: Color| {
                        live.set_canvas_background(CanvasBackground::Custom(format_hex_color(
                            color,
                        )));
                    }
                })
                .build();
            let hex_lbl = label(&current_hex)
                .typography(small)
                .color(tc.text_secondary)
                .build();
            let swatch_row = hstack(vec![picker, hex_lbl])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build();
            items.push(pref_row(
                "Background Color",
                swatch_row,
                tc.text_secondary,
                small,
            ));
        }

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_projects(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);
        let defaults = Settings::default();

        // Subscribe to revision so clearing recent projects or templates refreshes live.
        let _ = self.settings_revision.get();

        let dir_input = widgets::text_input(&self.save_dir)
            .key("prefs-save-dir")
            .placeholder("Documents/Lumina Projects")
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let save_dir_modified = self.save_dir.get() != defaults.project.default_save_dir;
        let save_dir_reset =
            field_reset_btn("save-dir", "Default Save Directory", save_dir_modified, {
                let field = self.save_dir.clone();
                let def_dir = defaults.project.default_save_dir.clone();
                move || field.set(&def_dir)
            });

        #[cfg(not(target_arch = "wasm32"))]
        let dir_row = {
            let save_dir = self.save_dir.clone();
            let browse_btn = widgets::button("Browse\u{2026}")
                .variant(widgets::ButtonVariant::Secondary)
                .build()
                .on_click(move || {
                    let mut config = FileDialogConfig::new().title("Choose Default Save Directory");
                    let current = save_dir.get_untracked();
                    if !current.trim().is_empty() {
                        let p = std::path::PathBuf::from(&current);
                        if p.is_dir() {
                            config = config.directory(p);
                        }
                    }
                    if let Some(chosen) = FileDialog::open_directory(config) {
                        save_dir.set(&chosen.to_string_lossy());
                    }
                });
            let mut row = vec![dir_input, browse_btn];
            if let Some(btn) = save_dir_reset {
                row.push(btn);
            }
            hstack(row)
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0))
        };

        #[cfg(target_arch = "wasm32")]
        let dir_row = {
            let mut row = vec![dir_input];
            if let Some(btn) = save_dir_reset {
                row.push(btn);
            }
            hstack(row)
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0))
        };

        let dir_hint = label("Used as the starting folder when saving or opening projects.")
            .typography(small)
            .color(tc.text_tertiary)
            .build();

        let welcome_modified =
            self.show_welcome_on_startup.get() != defaults.project.show_welcome_on_startup;
        let welcome_row = toggle_row_resettable(
            widgets::toggle(
                &self.show_welcome_on_startup,
                "Show welcome screen on startup",
            )
            .build(),
            field_reset_btn(
                "show-welcome",
                "Show welcome screen on startup",
                welcome_modified,
                {
                    let sig = self.show_welcome_on_startup.clone();
                    let def = defaults.project.show_welcome_on_startup;
                    move || sig.set(def)
                },
            ),
        );

        let remember_tpl_modified =
            self.remember_project_template.get() != defaults.project.remember_project_template;
        let remember_tpl_row = toggle_row_resettable(
            widgets::toggle(
                &self.remember_project_template,
                "Remember last-used theme & canvas size",
            )
            .build(),
            field_reset_btn(
                "remember-template",
                "Remember last-used theme & canvas size",
                remember_tpl_modified,
                {
                    let sig = self.remember_project_template.clone();
                    let def = defaults.project.remember_project_template;
                    move || sig.set(def)
                },
            ),
        );

        let remembered_tpl = self
            .shared_settings
            .borrow()
            .project
            .last_project_template
            .clone();
        let tpl_summary = match &remembered_tpl {
            Some(tpl) => format!("Next new project: {}", tpl.summary()),
            None => "No project template remembered yet (defaults to Frosted / Obsidian \u{00B7} 480\u{00D7}720).".to_string(),
        };
        let clear_tpl_btn = widgets::button("Clear")
            .variant(widgets::ButtonVariant::Secondary)
            .size(widgets::ControlSize::Small)
            .disabled(remembered_tpl.is_none())
            .build()
            .key("prefs-clear-template")
            .on_click({
                let shared = self.shared_settings.clone();
                let rev = self.settings_revision.clone();
                move || {
                    {
                        let mut s = shared.borrow_mut();
                        s.project.clear_project_template();
                        #[cfg(not(test))]
                        if let Err(e) = s.save() {
                            eprintln!("Failed to save preferences: {e}");
                        }
                    }
                    rev.update(|r| *r = r.wrapping_add(1));
                }
            });
        let tpl_status_row = hstack(vec![
            label(&tpl_summary)
                .typography(small)
                .color(tc.text_secondary)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            clear_tpl_btn,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

        let autosave_on = self.autosave_enabled.get();
        let autosave_modified = autosave_on != defaults.project.autosave_enabled;
        let autosave_row = toggle_row_resettable(
            widgets::toggle(
                &self.autosave_enabled,
                "Save automatic crash-recovery drafts",
            )
            .build(),
            field_reset_btn(
                "autosave-enabled",
                "Save automatic crash-recovery drafts",
                autosave_modified,
                {
                    let sig = self.autosave_enabled.clone();
                    let def = defaults.project.autosave_enabled;
                    move || sig.set(def)
                },
            ),
        );
        let default_interval = defaults.project.effective_autosave_interval_secs() as f32;
        let interval_modified = (self.autosave_interval_secs.get() - default_interval).abs() >= 0.5;
        let autosave_hint = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                "Drafts flush ~5 seconds after you pause and at least once per interval without overwriting your .lumina file."
            }
            #[cfg(target_arch = "wasm32")]
            {
                "Drafts are saved to browser local storage ~5 seconds after you pause and at least once per interval."
            }
        };

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut items = vec![
            section_heading("Default Save Directory", tc.text, body),
            dir_row,
            dir_hint,
            section_heading("Startup & New Projects", tc.text, body),
            welcome_row,
            remember_tpl_row,
            tpl_status_row,
            section_heading("Autosave & Recovery", tc.text, body),
            autosave_row,
            pref_row_resettable(
                "Max interval (s)",
                widgets::number_input(&self.autosave_interval_secs)
                    .key("prefs-autosave-interval")
                    .range(
                        MIN_AUTOSAVE_INTERVAL_SECS as f32,
                        MAX_AUTOSAVE_INTERVAL_SECS as f32,
                    )
                    .step(10.0)
                    .disabled(!autosave_on)
                    .build(),
                if autosave_on {
                    tc.text_secondary
                } else {
                    tc.text_tertiary
                },
                small,
                field_reset_btn(
                    "autosave-interval",
                    "Max interval (s)",
                    interval_modified,
                    {
                        let num = self.autosave_interval_secs.clone();
                        move || num.set(default_interval)
                    },
                ),
            ),
            label(autosave_hint)
                .typography(small)
                .color(tc.text_tertiary)
                .wrap()
                .build(),
        ];

        #[cfg(not(target_arch = "wasm32"))]
        {
            let recent_count = self.shared_settings.borrow().project.recent_projects.len();
            let summary = match recent_count {
                0 => "No recent projects stored.".to_string(),
                1 => "1 recent project stored.".to_string(),
                n => format!("{n} recent projects stored."),
            };
            let summary_lbl = label(&summary)
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.flex_grow(1.0));

            let clear_btn = widgets::button("Clear Recent")
                .variant(widgets::ButtonVariant::Secondary)
                .disabled(recent_count == 0)
                .build()
                .on_click({
                    let shared = self.shared_settings.clone();
                    let rev = self.settings_revision.clone();
                    move || {
                        {
                            let mut s = shared.borrow_mut();
                            s.project.clear_recent();
                            if let Err(e) = s.save() {
                                eprintln!("Failed to save preferences: {e}");
                            }
                        }
                        rev.update(|r| *r += 1);
                    }
                });

            items.push(section_heading("Recent Projects", tc.text, body));
            items.push(
                hstack(vec![summary_lbl, clear_btn])
                    .gap(Space::Sm)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            );
        }

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_editor(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        let _ = self.settings_revision.get();
        let total_guides = crate::materials_view::WorkspaceMode::ALL.len();
        let seen_guides = self.shared_settings.borrow().editor.seen_view_guide_count();
        let guide_summary = match seen_guides {
            0 => "No view guides opened yet.".to_string(),
            n if n == total_guides => format!("All {total_guides} view guides viewed."),
            n => format!("{n} of {total_guides} view guides viewed."),
        };

        let reset_indicators_btn = widgets::button("Reset Indicators")
            .variant(widgets::ButtonVariant::Secondary)
            .disabled(seen_guides == 0)
            .build()
            .on_click({
                let shared = self.shared_settings.clone();
                let rev = self.settings_revision.clone();
                move || {
                    {
                        let mut s = shared.borrow_mut();
                        s.editor.reset_seen_view_guides();
                        #[cfg(not(test))]
                        if let Err(e) = s.save() {
                            eprintln!("Failed to save preferences: {e}");
                        }
                    }
                    rev.update(|r| *r = r.wrapping_add(1));
                }
            });

        let guides_row = hstack(vec![
            label(&guide_summary)
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            reset_indicators_btn,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

        let defaults = Settings::default();
        let default_zoom_pct = defaults.editor.default_zoom * 100.0;
        let zoom_modified = (self.default_zoom.get() - default_zoom_pct).abs() >= 0.5;
        let badges_modified = self.lint_badges_visible.get() != defaults.editor.lint_badges_visible;

        let items = vec![
            section_heading("Canvas Zoom", tc.text, body),
            pref_row_resettable(
                "Default zoom (%)",
                widgets::number_input(&self.default_zoom)
                    .key("prefs-default-zoom")
                    .range(
                        crate::canvas::MIN_ZOOM * 100.0,
                        crate::canvas::MAX_ZOOM * 100.0,
                    )
                    .step(25.0)
                    .on_change({
                        let live = self.live.clone();
                        move |pct: f32| live.set_default_zoom(pct / 100.0)
                    })
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn("default-zoom", "Default zoom (%)", zoom_modified, {
                    let zoom_num = self.default_zoom.clone();
                    let live = self.live.clone();
                    let def_factor = defaults.editor.default_zoom;
                    move || {
                        zoom_num.set(default_zoom_pct);
                        live.set_default_zoom(def_factor);
                    }
                }),
            ),
            label("Applied when creating or opening a project, and on Zoom to Fit.")
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
            section_heading("Design Lint", tc.text, body),
            toggle_row_resettable(
                widgets::toggle(&self.lint_badges_visible, "Show canvas lint badges")
                    .on_change({
                        let live = self.live.clone();
                        move |visible: bool| live.set_lint_badges_visible(visible)
                    })
                    .build(),
                field_reset_btn(
                    "lint-badges",
                    "Show canvas lint badges",
                    badges_modified,
                    {
                        let sig = self.lint_badges_visible.clone();
                        let live = self.live.clone();
                        let def = defaults.editor.lint_badges_visible;
                        move || {
                            sig.set(def);
                            live.set_lint_badges_visible(def);
                        }
                    },
                ),
            ),
            label("Overlay warning and error badges on flagged widgets in the canvas. Disabling hides only the canvas overlay; the Design Lint panel, status bar, and export checks stay active.")
                .typography(small)
                .color(tc.text_tertiary)
                .wrap()
                .build(),
            section_heading("View Guides", tc.text, body),
            guides_row,
            label("Per-view guides open on demand via F1 or the toolbar Guide button. Unviewed guides show an accent dot on the button.")
                .typography(small)
                .color(tc.text_tertiary)
                .wrap()
                .build(),
        ];

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    /// Apply a `Settings` snapshot back to all signals (used by Reset All,
    /// Cancel, and open-time re-seeding). Also live-applies the appearance so
    /// the visible theme and canvas match the snapshot.
    pub fn apply_settings(&self, s: &Settings) {
        self.builder_theme_idx
            .set(Some(s.appearance.builder_theme.to_index()));
        if let BuilderTheme::File(path) = &s.appearance.builder_theme {
            self.theme_file_path.set(path);
        } else {
            self.theme_file_path.set("");
        }
        self.live
            .set_builder_theme(s.appearance.builder_theme.clone());

        self.scheme_idx.set(Some(s.appearance.scheme.to_index()));
        self.size_idx.set(Some(s.appearance.size_preset.to_index()));
        self.live.set_scheme(&s.appearance.scheme);
        self.live.set_size(s.appearance.size_preset);

        self.canvas_bg_idx
            .set(Some(s.appearance.canvas_background.index()));
        if let CanvasBackground::Custom(hex) = &s.appearance.canvas_background
            && let Some(c) = parse_hex_color(hex)
        {
            self.canvas_bg_swatch.seed(c);
        } else {
            self.canvas_bg_swatch.seed(DEFAULT_CUSTOM_CANVAS_BG);
        }
        self.live
            .set_canvas_background(s.appearance.canvas_background.clone());

        match s
            .appearance
            .accent_color
            .as_deref()
            .and_then(parse_hex_color)
        {
            Some(c) => {
                self.accent_enabled.set(true);
                self.accent_swatch.seed(c);
                self.live.set_accent_color(Some(c));
            }
            None => {
                self.accent_enabled.set(false);
                self.accent_swatch.seed(DEFAULT_CUSTOM_ACCENT);
                self.live.set_accent_color(None);
            }
        }

        self.save_dir.set(&s.project.default_save_dir);
        self.show_welcome_on_startup
            .set(s.project.show_welcome_on_startup);
        self.remember_project_template
            .set(s.project.remember_project_template);
        self.autosave_enabled.set(s.project.autosave_enabled);
        self.autosave_interval_secs
            .set(s.project.effective_autosave_interval_secs() as f32);

        self.default_zoom.set(s.editor.default_zoom * 100.0);
        self.live.set_default_zoom(s.editor.default_zoom);
        self.lint_badges_visible.set(s.editor.lint_badges_visible);
        self.live
            .set_lint_badges_visible(s.editor.lint_badges_visible);
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn section_heading(text: &str, color: lumina::Color, style: TextMetrics) -> View {
    label(text)
        .typography(style)
        .color(color)
        .weight(FontWeight::Bold)
        .build()
        .with_style(|s| s.padding_top(Space::Px(4.0)))
}

fn field_reset_btn(
    slug: &str,
    field_label: &str,
    modified: bool,
    on_reset: impl Fn() + 'static,
) -> Option<View> {
    if !modified {
        return None;
    }
    Some(
        widgets::button("Reset")
            .variant(widgets::ButtonVariant::Ghost)
            .size(widgets::ControlSize::Small)
            .build()
            .key(format!("prefs-reset-{slug}"))
            .label(format!("Reset {field_label} to default"))
            .on_click(on_reset),
    )
}

fn pref_row(
    lbl: &str,
    control: View,
    label_color: lumina::Color,
    label_style: TextMetrics,
) -> View {
    pref_row_resettable(lbl, control, label_color, label_style, None)
}

fn pref_row_resettable(
    lbl: &str,
    control: View,
    label_color: lumina::Color,
    label_style: TextMetrics,
    reset_btn: Option<View>,
) -> View {
    let mut children = vec![
        label(lbl)
            .typography(label_style)
            .color(label_color)
            .build()
            .with_style(|s| s.min_width(120.0).flex_shrink(0.0)),
        control.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
    ];
    if let Some(btn) = reset_btn {
        children.push(btn);
    }
    hstack(children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center))
}

fn toggle_row_resettable(toggle_view: View, reset_btn: Option<View>) -> View {
    let mut children = vec![toggle_view.with_style(|s| s.flex_grow(1.0).min_width(0.0))];
    if let Some(btn) = reset_btn {
        children.push(btn);
    }
    hstack(children)
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{LiveAppearance, Settings};
    use crate::theme::Scheme;
    use lumina::ViewTree;

    struct FlatMeasurer;
    impl lumina::TextMeasurer for FlatMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _: Option<f32>,
            _: Option<u16>,
            _: Option<&str>,
        ) -> (f32, f32) {
            (text.len() as f32 * font_size * 0.6, line_height)
        }
    }

    /// Hover over a dropdown trigger inside the open modal must reach it: the
    /// overlay tree shares the app's interaction context, and the renderer's
    /// spring for the trigger must then move toward the hover style.
    #[test]
    fn dropdowns_inside_the_modal_take_hover() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, Style, Transition};
        use lumina_ui::StandardResolver;

        lumina_ui::reset_build_ids();
        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        state.visible.set(true);
        let root = View::new()
            .style(Style::new().width(1400.0).height(900.0))
            .child(state.build());
        let mut tree = ViewTree::new(root).expect("root");
        tree.set_overlay_resolver(Some(Box::new(StandardResolver::new())));
        tree.compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");

        let layer = tree.overlays().next().expect("the modal layer");
        let mut triggers = Vec::new();
        layer.tree.for_each_view(|v| {
            if let Some(k) = v.get_key()
                && k.contains("dropdown")
            {
                triggers.push(k.to_owned());
            }
        });
        let key = triggers
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("no dropdown trigger"));
        let (_, local) = layer.tree.view_by_key(&key).expect("trigger bounds");
        let (ox, oy) = layer
            .tree
            .transform()
            .map(|t| t.offset)
            .unwrap_or((0.0, 0.0));
        let (x, y) = (
            ox + local.x + local.width / 2.0,
            oy + local.y + local.height / 2.0,
        );

        let mut ctx = InteractionContext::new();
        ctx.init_animations_from_tree(&layer.tree, Transition::SMOOTH);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Move);
        assert_eq!(ctx.hovered(), Some(key.as_str()), "triggers: {triggers:?}");

        ctx.update_animations(0.1);
        let anim = ctx.get_animation(&key).expect("the trigger has springs");
        assert!(anim.hover.position() > 0.0, "hover spring did not move");
    }

    /// The content pane is a filled scroller inside the body row; the row
    /// must stretch it to full height or the pane lays out to nothing.
    #[test]
    fn content_pane_fills_the_dialog_body() {
        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let mut tree = ViewTree::new(state.build_dialog()).expect("dialog view");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        let (_, pane) = tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("content pane in the tree");
        assert!(
            pane.height > 250.0,
            "content pane collapsed to {} px",
            pane.height
        );
    }

    /// Cancelling (or dismissing via Escape / outside click) must revert live
    /// appearance changes and clear the open snapshot so the next open re-seeds.
    #[test]
    fn cancel_reverts_live_appearance_and_clears_snapshot() {
        let mut settings = Settings::default();
        settings.appearance.scheme = SchemePreference::Fixed(Scheme::Dark);
        let live = LiveAppearance::from_settings(&settings);
        let state = PreferencesState::new(&settings, live.clone());

        state.visible.set(true);
        state.snapshot();

        // Simulate live preview edits inside the dialog.
        live.set_scheme(&SchemePreference::Fixed(Scheme::Light));
        live.set_accent_color(Some(Color::hex(0x3B82F6)));
        live.set_canvas_background(CanvasBackground::SystemWindow);
        live.set_default_zoom(1.5);
        live.set_lint_badges_visible(false);

        state.cancel();

        assert!(!state.visible.get_untracked());
        assert!(state.open_snapshot.get_untracked().is_none());
        assert_eq!(live.scheme.get_untracked(), Scheme::Dark);
        assert!(live.accent_color.get_untracked().is_none());
        assert_eq!(
            live.canvas_background.get_untracked(),
            CanvasBackground::ThemeDefault
        );
        assert!((live.default_zoom.get_untracked() - 1.0).abs() < f32::EPSILON);
        assert!(live.lint_badges_visible.get_untracked());
    }

    /// Applying preferences preserves unmanaged fields like `recent_projects`
    /// and unexposed editor settings.
    #[test]
    fn apply_to_preserves_recent_projects_and_unexposed_fields() {
        let mut target = Settings::default();
        #[cfg(not(target_arch = "wasm32"))]
        target.project.touch_recent("/tmp/demo.lumina");
        target.editor.grid_visible = false;

        let state = PreferencesState::new(&target, LiveAppearance::from_settings(&target));
        state.show_welcome_on_startup.set(false);
        state.autosave_enabled.set(false);
        state.autosave_interval_secs.set(30.0);
        state.default_zoom.set(125.0);
        state.lint_badges_visible.set(false);
        state.apply_to(&mut target);

        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(target.project.recent_projects.len(), 1);
        assert!(!target.project.show_welcome_on_startup);
        assert!(!target.project.autosave_enabled);
        assert_eq!(target.project.autosave_interval_secs, 30);
        assert!((target.editor.default_zoom - 1.25).abs() < f32::EPSILON);
        assert!(!target.editor.lint_badges_visible);
        assert!(!target.editor.grid_visible);

        // Default zoom matches the canvas's full 25%..500% range.
        state.default_zoom.set(crate::canvas::MAX_ZOOM * 100.0);
        state.apply_to(&mut target);
        assert!((target.editor.default_zoom - crate::canvas::MAX_ZOOM).abs() < f32::EPSILON);
    }

    #[test]
    fn projects_category_lays_out_cleanly_inside_dialog() {
        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        state.select_category(1);
        let mut tree = ViewTree::new(state.build_dialog()).expect("dialog view");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree
            .view_by_key("dialog-shell-top-sep")
            .expect("top separator");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom separator");
        assert!(top_sep.height >= 1.0);
        assert!(bottom_sep.height >= 1.0);

        let (_, pane) = tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("projects scroller");
        assert!(pane.height > 250.0, "projects pane collapsed: {pane:?}");
    }

    #[test]
    fn per_field_reset_buttons_show_when_modified_and_revert_individually() {
        use crate::description::{AppTheme, AppearanceMode};
        use crate::preferences::ProjectTemplateDefaults;
        use lumina::{InteractionContext, PointerEvent, PointerEventKind};

        let mut settings = Settings::default();
        settings.appearance.scheme = SchemePreference::Fixed(Scheme::Dark);
        settings.appearance.size_preset = SizePreset::Large;
        settings.appearance.accent_color = Some("#3366FF".into());
        settings.appearance.canvas_background = CanvasBackground::Custom("#222222".into());
        settings.project.default_save_dir = "/custom/projects".into();
        settings.project.show_welcome_on_startup = false;
        settings.project.remember_project_template = false;
        settings.project.last_project_template = Some(ProjectTemplateDefaults {
            app_theme: AppTheme::Obsidian,
            appearance_mode: AppearanceMode::Single,
            dark_app_theme: None,
            canvas_width: 1280.0,
            canvas_height: 800.0,
        });
        settings.project.autosave_enabled = false;
        settings.project.autosave_interval_secs = 120;
        settings.editor.default_zoom = 1.5;
        settings.editor.lint_badges_visible = false;

        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));

        // Category 0 (Appearance): all modified fields show non-collapsed Reset buttons
        // and the primary scroll viewport retains usable height.
        let mut tree = ViewTree::new(state.build_dialog()).expect("appearance dialog");
        tree.compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");
        let (_, pane) = tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("appearance scroller");
        assert!(
            pane.height > 250.0,
            "appearance scroller collapsed: {pane:?}"
        );
        for key in [
            "prefs-reset-ui-size",
            "prefs-reset-color-scheme",
            "prefs-reset-accent-color",
            "prefs-reset-canvas-bg",
        ] {
            let (_, b) = tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("expected reset button {key}"));
            assert!(b.width > 16.0 && b.height > 12.0, "{key} collapsed: {b:?}");
        }

        // Click UI Size Reset and confirm ONLY UI Size reverted (live + state).
        let (_, size_reset_bounds) = tree.view_by_key("prefs-reset-ui-size").unwrap();
        let mut ctx = InteractionContext::new();
        let pt = PointerEvent::new(
            size_reset_bounds.x + size_reset_bounds.width / 2.0,
            size_reset_bounds.y + size_reset_bounds.height / 2.0,
        );
        tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Up);

        assert_eq!(
            state.live().size_preset.get_untracked(),
            SizePreset::default()
        );
        assert_eq!(
            state.size_idx.get_untracked(),
            Some(SizePreset::default().to_index())
        );
        assert!(
            state.accent_enabled.get_untracked(),
            "resetting UI Size must not touch Custom Accent"
        );

        // Category 1 (Projects): worst-case modified state with template summary + all resets.
        state.select_category(1);
        let mut proj_tree = ViewTree::new(state.build_dialog()).expect("projects dialog");
        proj_tree
            .compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");
        let (_, proj_pane) = proj_tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("projects scroller");
        assert!(
            proj_pane.height > 250.0,
            "projects scroller collapsed: {proj_pane:?}"
        );
        for key in [
            "prefs-reset-save-dir",
            "prefs-reset-show-welcome",
            "prefs-reset-remember-template",
            "prefs-clear-template",
            "prefs-reset-autosave-enabled",
            "prefs-reset-autosave-interval",
        ] {
            let (_, b) = proj_tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("expected button {key}"));
            assert!(b.width > 16.0 && b.height > 12.0, "{key} collapsed: {b:?}");
        }

        // Category 2 (Editor): zoom + lint badges resets.
        state.select_category(2);
        let mut ed_tree = ViewTree::new(state.build_dialog()).expect("editor dialog");
        ed_tree
            .compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");
        let (_, zoom_reset) = ed_tree
            .view_by_key("prefs-reset-default-zoom")
            .expect("zoom reset");
        assert!(zoom_reset.width > 16.0 && zoom_reset.height > 12.0);
        let pt = PointerEvent::new(
            zoom_reset.x + zoom_reset.width / 2.0,
            zoom_reset.y + zoom_reset.height / 2.0,
        );
        ed_tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Down);
        ed_tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Up);
        assert!((state.live().default_zoom.get_untracked() - 1.0).abs() < 1e-4);
        assert!(
            !state.lint_badges_visible.get_untracked(),
            "resetting zoom must not touch lint badges"
        );
    }
}
