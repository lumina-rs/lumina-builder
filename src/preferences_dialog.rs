//! Preferences dialog — modal UI for editing user settings.
//!
//! A two-column dialog with category sidebar (Appearance, Projects, Editor, Developer)
//! and per-category property panels. Opened via Cmd+, or Edit > Preferences.
//!
//! Save model: appearance, zoom, and canvas-interaction changes apply to live
//! signals immediately (live preview) — appearance and canvas changes update the
//! running UI via [`LiveAppearance`]. "Save" persists to disk and updates the
//! shared in-memory [`Settings`]. "Cancel", Escape, or clicking outside reverts
//! all signals to the snapshot taken when the dialog was opened.

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{
    Color, CursorStyle, EventResult, Key, KeyEvent, Overflow, Role, Signal, Style, StyleOverride,
    View, clone,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig, FileFilter};
use lumina_ui::layout::{Divider, columns, hstack, label, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::widgets::{self, ColorSwatchState, NumberInputState, TextFieldState, dialog_shell};
use lumina_ui::{Radius, ScrollState, scroll_view};

use crate::a11y_audit::WcagLevel;
use crate::description::ThemeFileFormat;
use crate::preferences::{
    BuilderTheme, CanvasBackground, DEFAULT_BUNDLE_ID_PREFIX, DEFAULT_LIVE_CONNECT_ADDRESS,
    LiveAppearance, MAX_AUTOSAVE_INTERVAL_SECS, MAX_GRID_SPACING, MAX_HISTORY_SNAPSHOTS,
    MAX_RECOVERY_RETENTION_DAYS, MAX_TOOLTIP_DELAY_MS, MIN_AUTOSAVE_INTERVAL_SECS,
    MIN_GRID_SPACING, MIN_HISTORY_SNAPSHOTS, MIN_TOOLTIP_DELAY_MS, SchemePreference, Settings,
    format_hex_color, parse_hex_color,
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

    /// Active category index (0=Appearance, 1=Projects, 2=Editor, 3=Developer).
    category: Signal<usize>,

    // ── Appearance signals ───────────────────────────────────────────────
    builder_theme: widgets::SelectState,
    theme_file_path: TextFieldState,
    scheme: widgets::SelectState,
    size: widgets::SelectState,
    canvas_bg: widgets::SelectState,
    canvas_bg_swatch: ColorSwatchState,
    accent_swatch: ColorSwatchState,
    accent_enabled: Signal<bool>,
    tooltip_delay_ms: NumberInputState,

    // ── Project signals ─────────────────────────────────────────────────
    save_dir: TextFieldState,
    export_dir: TextFieldState,
    show_welcome_on_startup: Signal<bool>,
    reopen_last_project: Signal<bool>,
    remember_project_template: Signal<bool>,
    save_project_in_crate_default: Signal<bool>,
    autosave_enabled: Signal<bool>,
    autosave_interval_secs: NumberInputState,
    recovery_retention_days: NumberInputState,
    default_theme_format: widgets::SelectState,
    version_history_enabled: Signal<bool>,
    max_history_snapshots: NumberInputState,

    // ── Editor signals ──────────────────────────────────────────────────
    default_zoom: NumberInputState,
    grid_visible: Signal<bool>,
    grid_spacing: NumberInputState,
    scroll_wheel_zooms: Signal<bool>,
    snap_artboard_resize: Signal<bool>,
    lint_badges_visible: Signal<bool>,
    default_wcag_level: widgets::SelectState,
    preview_fallback_toasts: Signal<bool>,

    // ── Developer signals ───────────────────────────────────────────────
    default_bundle_id_prefix: TextFieldState,
    default_author: TextFieldState,
    default_macos_signing_identity: TextFieldState,
    default_macos_apple_id: TextFieldState,
    default_macos_team_id: TextFieldState,
    default_macos_api_key_id: TextFieldState,
    default_macos_api_issuer: TextFieldState,
    default_windows_timestamp_url: TextFieldState,
    default_live_connect_address: TextFieldState,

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

    /// Live keybinding registry for dynamic shortcut tooltips.
    actions: lumina_ui::ActionRegistry,

    /// Staged one-shot maintenance actions applied only on Save (keeps Save/Cancel consistent).
    pending_clear_template: Signal<bool>,
    pending_clear_recent: Signal<bool>,
    clear_recent_armed: Signal<bool>,
    pending_reset_guides: Signal<bool>,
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
            builder_theme: widgets::SelectState::new(Some(
                settings.appearance.builder_theme.to_index(),
            )),
            theme_file_path: TextFieldState::new(&initial_theme_file),
            scheme: widgets::SelectState::new(Some(settings.appearance.scheme.to_index())),
            size: widgets::SelectState::new(Some(settings.appearance.size_preset.to_index())),
            canvas_bg: widgets::SelectState::new(Some(
                settings.appearance.canvas_background.index(),
            )),
            canvas_bg_swatch: ColorSwatchState::new(initial_canvas_bg),
            accent_swatch: ColorSwatchState::new(initial_accent),
            accent_enabled: Signal::new(settings.appearance.accent_color.is_some()),
            tooltip_delay_ms: NumberInputState::new(
                settings.appearance.effective_tooltip_delay_ms() as f32,
            ),
            save_dir: TextFieldState::new(&settings.project.default_save_dir),
            export_dir: TextFieldState::new(&settings.project.default_export_dir),
            show_welcome_on_startup: Signal::new(settings.project.show_welcome_on_startup),
            reopen_last_project: Signal::new(settings.project.reopen_last_project),
            remember_project_template: Signal::new(settings.project.remember_project_template),
            save_project_in_crate_default: Signal::new(
                settings.project.save_project_in_crate_default,
            ),
            autosave_enabled: Signal::new(settings.project.autosave_enabled),
            autosave_interval_secs: NumberInputState::new(
                settings.project.effective_autosave_interval_secs() as f32,
            ),
            recovery_retention_days: NumberInputState::new(
                settings.project.effective_recovery_retention_days() as f32,
            ),
            default_theme_format: widgets::SelectState::new(Some(theme_format_to_index(
                settings.project.default_theme_format,
            ))),
            version_history_enabled: Signal::new(settings.project.version_history_enabled),
            max_history_snapshots: NumberInputState::new(
                settings.project.effective_max_history_snapshots() as f32,
            ),
            default_zoom: NumberInputState::new(settings.editor.default_zoom * 100.0),
            grid_visible: Signal::new(settings.editor.grid_visible),
            grid_spacing: NumberInputState::new(settings.editor.effective_grid_spacing()),
            scroll_wheel_zooms: Signal::new(settings.editor.scroll_wheel_zooms),
            snap_artboard_resize: Signal::new(settings.editor.snap_artboard_resize),
            lint_badges_visible: Signal::new(settings.editor.lint_badges_visible),
            default_wcag_level: widgets::SelectState::new(Some(wcag_level_to_index(
                settings.editor.default_wcag_level,
            ))),
            preview_fallback_toasts: Signal::new(settings.editor.preview_fallback_toasts),
            default_bundle_id_prefix: TextFieldState::new(
                &settings.project.default_bundle_id_prefix,
            ),
            default_author: TextFieldState::new(&settings.project.default_author),
            default_macos_signing_identity: TextFieldState::new(
                &settings.project.default_macos_signing_identity,
            ),
            default_macos_apple_id: TextFieldState::new(&settings.project.default_macos_apple_id),
            default_macos_team_id: TextFieldState::new(&settings.project.default_macos_team_id),
            default_macos_api_key_id: TextFieldState::new(
                &settings.project.default_macos_api_key_id,
            ),
            default_macos_api_issuer: TextFieldState::new(
                &settings.project.default_macos_api_issuer,
            ),
            default_windows_timestamp_url: TextFieldState::new(
                &settings.project.default_windows_timestamp_url,
            ),
            default_live_connect_address: TextFieldState::new(
                &settings.project.default_live_connect_address,
            ),
            scroll: Signal::new(ScrollState::new()),
            open_snapshot: Signal::new(None),
            live,
            shared_settings,
            settings_revision,
            actions: crate::keybindings::default_registry(),
            pending_clear_template: Signal::new(false),
            pending_clear_recent: Signal::new(false),
            clear_recent_armed: Signal::new(false),
            pending_reset_guides: Signal::new(false),
        }
    }

    /// Attaches the live [`ActionRegistry`](lumina_ui::ActionRegistry) so
    /// tooltips display current user keybindings.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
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
            self.builder_theme.get_untracked().unwrap_or(0),
            &self.theme_file_path.get_untracked(),
        );
        let scheme = SchemePreference::from_index(self.scheme.get_untracked().unwrap_or(0));
        let size_preset = SizePreset::from_index(self.size.get_untracked().unwrap_or(0));
        let canvas_background = match self.canvas_bg.get_untracked().unwrap_or(0) {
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
        target.appearance.tooltip_delay_ms =
            self.tooltip_delay_ms
                .get_untracked()
                .round()
                .clamp(MIN_TOOLTIP_DELAY_MS as f32, MAX_TOOLTIP_DELAY_MS as f32) as u32;

        target.project.default_save_dir = self.save_dir.get_untracked();
        target.project.default_export_dir = self.export_dir.get_untracked();
        target.project.show_welcome_on_startup = self.show_welcome_on_startup.get_untracked();
        target.project.reopen_last_project = self.reopen_last_project.get_untracked();
        target.project.remember_project_template = self.remember_project_template.get_untracked();
        target.project.save_project_in_crate_default =
            self.save_project_in_crate_default.get_untracked();
        target.project.autosave_enabled = self.autosave_enabled.get_untracked();
        target.project.autosave_interval_secs =
            self.autosave_interval_secs.get_untracked().round().clamp(
                MIN_AUTOSAVE_INTERVAL_SECS as f32,
                MAX_AUTOSAVE_INTERVAL_SECS as f32,
            ) as u32;
        target.project.recovery_retention_days =
            self.recovery_retention_days
                .get_untracked()
                .round()
                .clamp(0.0, MAX_RECOVERY_RETENTION_DAYS as f32) as u32;
        target.project.default_theme_format =
            theme_format_from_index(self.default_theme_format.get_untracked().unwrap_or(0));
        target.project.version_history_enabled = self.version_history_enabled.get_untracked();
        target.project.max_history_snapshots = self
            .max_history_snapshots
            .get_untracked()
            .round()
            .clamp(MIN_HISTORY_SNAPSHOTS as f32, MAX_HISTORY_SNAPSHOTS as f32)
            as usize;
        target.project.default_bundle_id_prefix = self.default_bundle_id_prefix.get_untracked();
        target.project.default_author = self.default_author.get_untracked();
        target.project.default_macos_signing_identity =
            self.default_macos_signing_identity.get_untracked();
        target.project.default_macos_apple_id = self.default_macos_apple_id.get_untracked();
        target.project.default_macos_team_id = self.default_macos_team_id.get_untracked();
        target.project.default_macos_api_key_id = self.default_macos_api_key_id.get_untracked();
        target.project.default_macos_api_issuer = self.default_macos_api_issuer.get_untracked();
        target.project.default_windows_timestamp_url =
            self.default_windows_timestamp_url.get_untracked();
        target.project.default_live_connect_address =
            self.default_live_connect_address.get_untracked();

        target.editor.default_zoom = (self.default_zoom.get_untracked() / 100.0)
            .clamp(crate::canvas::MIN_ZOOM, crate::canvas::MAX_ZOOM);
        target.editor.grid_visible = self.grid_visible.get_untracked();
        target.editor.grid_spacing = self
            .grid_spacing
            .get_untracked()
            .round()
            .clamp(MIN_GRID_SPACING, MAX_GRID_SPACING);
        target.editor.scroll_wheel_zooms = self.scroll_wheel_zooms.get_untracked();
        target.editor.snap_artboard_resize = self.snap_artboard_resize.get_untracked();
        target.editor.lint_badges_visible = self.lint_badges_visible.get_untracked();
        target.editor.default_wcag_level =
            wcag_level_from_index(self.default_wcag_level.get_untracked().unwrap_or(0));
        target.editor.preview_fallback_toasts = self.preview_fallback_toasts.get_untracked();
    }

    /// Take a snapshot of current state (call when dialog opens).
    pub fn snapshot(&self) {
        self.open_snapshot.set(Some(self.to_settings()));
    }

    /// Closes any open select dropdowns inside the dialog.
    fn close_dropdowns(&self) {
        self.builder_theme.close();
        self.scheme.close();
        self.size.close();
        self.canvas_bg.close();
        self.default_theme_format.close();
        self.default_wcag_level.close();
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
        self.pending_clear_template.set(false);
        self.pending_clear_recent.set(false);
        self.clear_recent_armed.set(false);
        self.pending_reset_guides.set(false);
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
            if self.pending_clear_template.get_untracked() {
                settings.project.clear_project_template();
            }
            if self.pending_clear_recent.get_untracked() {
                #[cfg(not(target_arch = "wasm32"))]
                settings.project.clear_recent();
            }
            if self.pending_reset_guides.get_untracked() {
                settings.editor.reset_seen_view_guides();
            }
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.pending_clear_template.set(false);
        self.pending_clear_recent.set(false);
        self.clear_recent_armed.set(false);
        self.pending_reset_guides.set(false);
        self.settings_revision.update(|r| *r += 1);
        self.open_snapshot.set(None);
        self.visible.set(false);
    }

    /// Build the modal (headless — no trigger). Wire the signal externally.
    pub fn build(&self) -> View {
        crate::editor_ui::builder_modal(&self.visible, "preferences-modal")
            .dismiss_on_outside(false)
            .on_cancel(clone!([self => st], move || st.cancel()))
            .content(clone!([self => state], move || {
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
            }))
            .build()
    }

    fn build_dialog(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        // ── Category sidebar ────────────────────────────────────────────
        let focus = theme.focus_ring();
        let categories = ["Appearance", "Projects", "Editor", "Developer"];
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
                    .body()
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
                    .on_click(clone!([self => state], move || state.select_category(i)))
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
            .on_key_down(clone!([self => state], move |e: &KeyEvent| {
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
            }));

        // ── Content area ────────────────────────────────────────────────
        let content = match self.category.get() {
            0 => self.build_appearance(&*theme),
            1 => self.build_projects(&*theme),
            2 => self.build_editor(&*theme),
            3 => self.build_developer(&*theme),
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
        .build()
        .with_style(|s| s.flex_grow(1.0).min_height(0.0).width_percent(100.0));

        // ── Footer leading action ───────────────────────────────────────
        let reset_btn = Tooltip::new(
            "Reset all preferences in this dialog to factory defaults (click Save to apply)",
        )
        .key("prefs-reset-all-tip")
        .trigger(
            widgets::button("Reset All to Defaults")
                .variant(widgets::ButtonVariant::Secondary)
                .on_click(clone!([self => state], move || {
                    let defaults = Settings::default();
                    state.apply_settings(&defaults);
                }))
                .build(),
        )
        .build();

        let density = theme.density().scale;
        let dlg_w = 660.0_f32.min(860.0 / density);
        let dlg_h = 460.0_f32.min(580.0 / density);
        dialog_shell("Preferences", body_row)
            .size(dlg_w, dlg_h)
            .footer_leading(reset_btn)
            .cancel_label("Cancel")
            .on_cancel(clone!([self => st], move || st.cancel()))
            .confirm_label("Save")
            .on_confirm(clone!([self => st], move || st.save()))
            .build()
    }

    // ── Category panels ──────────────────────────────────────────────────

    fn build_appearance(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let small = theme.text_style(TextTier::Caption);
        let defaults = Settings::default();

        let mut items = Vec::new();

        // Builder Chrome Theme (Studio, any built-in lumina-ui theme, or TOML/JSON file)
        let active_theme_idx = self.builder_theme.get().unwrap_or(0);
        let theme_labels = BuilderTheme::selector_labels();
        let theme_modified = active_theme_idx != defaults.appearance.builder_theme.to_index();
        items.push(pref_row_resettable(
            "Builder Theme",
            widgets::select_with_state(&theme_labels, &self.builder_theme)
                .label("Builder Theme")
                .on_change(clone!(
                    [self.live => live, self.theme_file_path => path_field],
                    move |idx, _| {
                        let next = BuilderTheme::from_index(idx, &path_field.get_untracked());
                        live.set_builder_theme(next);
                    }
                ))
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "builder-theme",
                "Builder Theme",
                theme_modified,
                clone!(
                    [
                        self.builder_theme => state,
                        self.theme_file_path => path_field,
                        self.live => live,
                    ],
                    move || {
                        state.set(Some(BuilderTheme::Studio.to_index()));
                        path_field.set("");
                        live.set_builder_theme(BuilderTheme::Studio);
                    }
                ),
            ),
        ));

        if active_theme_idx == BuilderTheme::CUSTOM_FILE_INDEX {
            let path_input = widgets::text_input(&self.theme_file_path)
                .label("Theme File")
                .placeholder("/path/to/my.theme.toml or .json")
                .on_change(clone!([self.live => live], move |text: &str| {
                    live.set_builder_theme(BuilderTheme::File(text.to_string()));
                }))
                .build()
                .with_style(|s| s.flex_grow(1.0));

            #[cfg(not(target_arch = "wasm32"))]
            let file_row = {
                let browse_btn = widgets::button("Browse\u{2026}")
                    .variant(widgets::ButtonVariant::Secondary)
                    .on_click(clone!(
                        [self.theme_file_path => path_field, self.live => live],
                        move || {
                            let cfg = FileDialogConfig::new().title("Select Theme File").filter(
                                FileFilter::new("Lumina Theme (TOML / JSON)", &["toml", "json"]),
                            );
                            FileDialog::present_open_file(
                                cfg,
                                clone!([path_field, live], move |path| {
                                    if let Some(path) = path {
                                        let path_str = path.to_string_lossy().into_owned();
                                        path_field.set(&path_str);
                                        live.set_builder_theme(BuilderTheme::File(path_str));
                                    }
                                }),
                            );
                        }
                    ))
                    .build();
                let reload_btn = widgets::button("Reload")
                    .variant(widgets::ButtonVariant::Secondary)
                    .on_click(clone!(
                        [self.theme_file_path => path_field, self.live => live],
                        move || {
                            let p = path_field.get_untracked();
                            let _ = live.load_chrome_theme_file(&p);
                        }
                    ))
                    .build();
                hstack(vec![path_input, browse_btn, reload_btn])
                    .gap(Space::Sm)
                    .build()
                    .fill_width()
            };

            #[cfg(target_arch = "wasm32")]
            let file_row = path_input.fill_width();

            items.push(pref_row("Theme File", file_row, tc.text_secondary, small));
            if let Some(err) = self.live.chrome_theme_error.get() {
                items.push(label(err).caption().color(tc.error).build());
            } else {
                items.push(
                    label("Edits saved to this TOML or JSON file hot-reload live.")
                        .caption()
                        .tertiary()
                        .build(),
                );
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let export_btn = widgets::button("Export Current Theme\u{2026}")
                .variant(widgets::ButtonVariant::Secondary)
                .on_click(clone!([self.live => live], move || {
                    let cfg = FileDialogConfig::new()
                        .title("Export Builder Theme")
                        .default_name("builder.theme.toml")
                        .filter(FileFilter::new("TOML Theme", &["toml"]))
                        .filter(FileFilter::new("JSON Theme", &["json"]));
                    let current = ThemeContext::current_theme();
                    let theme_cfg = lumina_ui::ThemeConfig::from_theme(current.as_ref());
                    FileDialog::present_save_file(
                        cfg,
                        clone!([live], move |path| {
                            let Some(path) = path else {
                                return;
                            };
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
                        }),
                    );
                }))
                .build();
            items.push(pref_row_tipped(
                "Theme Template",
                "Export the active builder chrome theme as a TOML or JSON starter file you can customize.",
                "prefs-tip-theme-template",
                export_btn,
                tc.text_secondary,
                small,
            ));
        }

        // UI Size applies to every builder theme (Studio, built-ins, and custom files).
        let size_labels = ["Compact", "Default", "Large", "Extra Large"];
        let default_size_idx = defaults.appearance.size_preset.to_index();
        let size_modified = self.size.get().unwrap_or(default_size_idx) != default_size_idx;
        items.push(pref_row_resettable(
            "UI Size",
            widgets::select_with_state(&size_labels, &self.size)
                .label("UI Size")
                .on_change(clone!(
                    [self.live => live],
                    move |idx, _| live.set_size(SizePreset::from_index(idx))
                ))
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "ui-size",
                "UI Size",
                size_modified,
                clone!([self.size => state, self.live => live], move || {
                    let def = SizePreset::default();
                    state.set(Some(def.to_index()));
                    live.set_size(def);
                }),
            ),
        ));

        if active_theme_idx == 0 {
            // Color Scheme (Studio)
            let scheme_labels = ["System", "Light", "Dark", "True Black", "High Contrast"];
            let default_scheme_idx = defaults.appearance.scheme.to_index();
            let scheme_modified =
                self.scheme.get().unwrap_or(default_scheme_idx) != default_scheme_idx;
            items.push(pref_row_resettable(
                "Color Scheme",
                widgets::select_with_state(&scheme_labels, &self.scheme)
                    .label("Color Scheme")
                    .on_change(clone!(
                        [self.live => live],
                        move |idx, _| live.set_scheme(&SchemePreference::from_index(idx))
                    ))
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "color-scheme",
                    "Color Scheme",
                    scheme_modified,
                    clone!([self.scheme => state, self.live => live], move || {
                        let def = SchemePreference::default();
                        state.set(Some(def.to_index()));
                        live.set_scheme(&def);
                    }),
                ),
            ));

            // Custom Accent Color (live-previewed via StudioTheme)
            let accent_modified = self.accent_enabled.get();
            items.push(toggle_row_resettable(
                widgets::toggle(&self.accent_enabled, "Custom accent color")
                    .on_change(clone!(
                        [self.live => live, self.accent_swatch => swatch],
                        move |enabled| {
                            if enabled {
                                live.set_accent_color(Some(swatch.color()));
                            } else {
                                live.set_accent_color(None);
                            }
                        }
                    ))
                    .build(),
                field_reset_btn(
                    "accent-color",
                    "Custom accent color",
                    accent_modified,
                    clone!(
                        [
                            self.accent_enabled => enabled_sig,
                            self.accent_swatch => swatch,
                            self.live => live,
                        ],
                        move || {
                            enabled_sig.set(false);
                            swatch.seed(DEFAULT_CUSTOM_ACCENT);
                            live.set_accent_color(None);
                        }
                    ),
                ),
            ));
            if self.accent_enabled.get() {
                let current_hex = format_hex_color(self.accent_swatch.color());
                let picker = widgets::color_swatch(&self.accent_swatch)
                    .label("Accent Color")
                    .key("prefs-accent-swatch")
                    .on_change(clone!([self.live => live], move |color: Color| {
                        live.set_accent_color(Some(color));
                    }))
                    .build();
                let hex_lbl = label(&current_hex).caption().build();
                let swatch_row = hstack(vec![picker, hex_lbl]).gap(Space::Sm).build();
                items.push(pref_row(
                    "Accent Color",
                    swatch_row,
                    tc.text_secondary,
                    small,
                ));
            }
        } else {
            items.push(
                label("Color Scheme and Custom Accent apply only to the built-in Studio theme.")
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
            );
        }

        // Canvas Background (live-previewed on the canvas pasteboard)
        let bg_labels = ["Theme Default", "System Window", "Custom"];
        let default_bg_idx = defaults.appearance.canvas_background.index();
        let bg_modified = self.canvas_bg.get().unwrap_or(default_bg_idx) != default_bg_idx;
        items.push(pref_row_resettable_tipped(
            "Canvas Background",
            "Backdrop color behind artboards on the Screens canvas.",
            "prefs-tip-canvas-bg",
            widgets::select_with_state(&bg_labels, &self.canvas_bg)
                .label("Canvas Background")
                .on_change(clone!(
                    [self.live => live, self.canvas_bg_swatch => swatch],
                    move |idx, _| {
                        let bg = match idx {
                            1 => CanvasBackground::SystemWindow,
                            2 => CanvasBackground::Custom(format_hex_color(swatch.color())),
                            _ => CanvasBackground::ThemeDefault,
                        };
                        live.set_canvas_background(bg);
                    }
                ))
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "canvas-bg",
                "Canvas Background",
                bg_modified,
                clone!(
                    [
                        self.canvas_bg => state,
                        self.canvas_bg_swatch => swatch,
                        self.live => live,
                    ],
                    move || {
                        state.set(Some(CanvasBackground::ThemeDefault.index()));
                        swatch.seed(DEFAULT_CUSTOM_CANVAS_BG);
                        live.set_canvas_background(CanvasBackground::ThemeDefault);
                    }
                ),
            ),
        ));
        if self.canvas_bg.get() == Some(2) {
            let current_hex = format_hex_color(self.canvas_bg_swatch.color());
            let picker = widgets::color_swatch(&self.canvas_bg_swatch)
                .label("Canvas Background Color")
                .key("prefs-canvas-bg-swatch")
                .on_change(clone!([self.live => live], move |color: Color| {
                    live.set_canvas_background(CanvasBackground::Custom(format_hex_color(color)));
                }))
                .build();
            let hex_lbl = label(&current_hex).caption().build();
            let swatch_row = hstack(vec![picker, hex_lbl]).gap(Space::Sm).build();
            items.push(pref_row(
                "Background Color",
                swatch_row,
                tc.text_secondary,
                small,
            ));
        }

        let def_tooltip_delay = defaults.appearance.effective_tooltip_delay_ms() as f32;
        let tooltip_delay_modified = (self.tooltip_delay_ms.get() - def_tooltip_delay).abs() >= 0.5;
        let body = theme.text_style(TextTier::Body);
        items.push(section_heading("Interaction", tc.text, body));
        items.push(pref_row_resettable_tipped(
            "Tooltip delay (ms)",
            "Hover delay before toolbar and control tooltips appear.",
            "prefs-tip-tooltip-delay",
            widgets::number_input(&self.tooltip_delay_ms)
                .label("Tooltip delay (ms)")
                .key("prefs-tooltip-delay")
                .range(MIN_TOOLTIP_DELAY_MS as f32, MAX_TOOLTIP_DELAY_MS as f32)
                .step(50.0)
                .on_change(clone!([self.live => live], move |ms: f32| {
                    live.set_tooltip_delay_ms(ms.round() as u32);
                }))
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "tooltip-delay",
                "Tooltip delay (ms)",
                tooltip_delay_modified,
                clone!(
                    [self.tooltip_delay_ms => num, self.live => live],
                    move || {
                        num.set(def_tooltip_delay);
                        live.set_tooltip_delay_ms(def_tooltip_delay.round() as u32);
                    }
                ),
            ),
        ));

        vstack(items).gap(Space::Md).build().fill_width()
    }

    fn build_projects(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);
        let defaults = Settings::default();

        // Subscribe to revision so clearing recent projects or templates refreshes live.
        let _ = self.settings_revision.get();

        let dir_input = widgets::text_input(&self.save_dir)
            .label("Default Save Directory")
            .key("prefs-save-dir")
            .placeholder("Documents/Lumina Projects")
            .build()
            .flex_fill();

        let save_dir_modified = self.save_dir.get() != defaults.project.default_save_dir;
        let save_dir_reset = field_reset_btn(
            "save-dir",
            "Default Save Directory",
            save_dir_modified,
            clone!(
                [
                    self.save_dir => field,
                    defaults.project.default_save_dir => def_dir,
                ],
                move || field.set(&def_dir)
            ),
        );

        #[cfg(not(target_arch = "wasm32"))]
        let dir_row = {
            let browse_btn = widgets::button("Browse\u{2026}")
                .variant(widgets::ButtonVariant::Secondary)
                .on_click(clone!([self.save_dir => save_dir], move || {
                    let mut config = FileDialogConfig::new().title("Choose Default Save Directory");
                    let current = save_dir.get_untracked();
                    if !current.trim().is_empty() {
                        let p = std::path::PathBuf::from(&current);
                        if p.is_dir() {
                            config = config.directory(p);
                        }
                    }
                    FileDialog::present_open_directory(
                        config,
                        clone!([save_dir], move |chosen| {
                            if let Some(chosen) = chosen {
                                save_dir.set(&chosen.to_string_lossy());
                            }
                        }),
                    );
                }))
                .build();
            let mut row = vec![dir_input, browse_btn];
            if let Some(btn) = save_dir_reset {
                row.push(btn);
            }
            hstack(row).gap(Space::Sm).build().fill_width()
        };

        #[cfg(target_arch = "wasm32")]
        let dir_row = {
            let mut row = vec![dir_input];
            if let Some(btn) = save_dir_reset {
                row.push(btn);
            }
            hstack(row).gap(Space::Sm).build().fill_width()
        };

        let dir_hint = label("Used as the starting folder when saving or opening projects.")
            .caption()
            .tertiary()
            .build();

        let export_dir_input = widgets::text_input(&self.export_dir)
            .label("Default Export Directory")
            .key("prefs-export-dir")
            .placeholder("Same as project directory (default)")
            .build()
            .flex_fill();
        let export_dir_modified = self.export_dir.get() != defaults.project.default_export_dir;
        let export_dir_reset = field_reset_btn(
            "export-dir",
            "Default Export Directory",
            export_dir_modified,
            clone!([self.export_dir => field], move || field.set("")),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let export_dir_row = {
            let browse_btn = widgets::button("Browse\u{2026}")
                .variant(widgets::ButtonVariant::Secondary)
                .on_click(clone!([self.export_dir => export_dir], move || {
                    let mut config =
                        FileDialogConfig::new().title("Choose Default Export Directory");
                    let current = export_dir.get_untracked();
                    if !current.trim().is_empty() {
                        let p = std::path::PathBuf::from(&current);
                        if p.is_dir() {
                            config = config.directory(p);
                        }
                    }
                    FileDialog::present_open_directory(
                        config,
                        clone!([export_dir], move |chosen| {
                            if let Some(chosen) = chosen {
                                export_dir.set(&chosen.to_string_lossy());
                            }
                        }),
                    );
                }))
                .build();
            let mut row = vec![export_dir_input, browse_btn];
            if let Some(btn) = export_dir_reset {
                row.push(btn);
            }
            hstack(row).gap(Space::Sm).build().fill_width()
        };
        #[cfg(target_arch = "wasm32")]
        let export_dir_row = {
            let mut row = vec![export_dir_input];
            if let Some(btn) = export_dir_reset {
                row.push(btn);
            }
            hstack(row).gap(Space::Sm).build().fill_width()
        };
        let export_dir_hint = label(
            "Starting parent folder for Export Rust Crate. Leave empty to export beside the current project.",
        )
        .caption()
        .tertiary()
        .wrap()
        .build();

        let welcome_modified =
            self.show_welcome_on_startup.get() != defaults.project.show_welcome_on_startup;
        let welcome_def = defaults.project.show_welcome_on_startup;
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
                clone!(
                    [self.show_welcome_on_startup => sig],
                    move || sig.set(welcome_def)
                ),
            ),
        );

        #[cfg(not(target_arch = "wasm32"))]
        let reopen_row = {
            let reopen_modified =
                self.reopen_last_project.get() != defaults.project.reopen_last_project;
            let reopen_def = defaults.project.reopen_last_project;
            toggle_row_resettable(
                Tooltip::new(
                    "Reopens the most recent project automatically on launch (skipped when crash-recovery drafts exist).",
                )
                .key("prefs-tip-reopen-last")
                .trigger(
                    widgets::toggle(&self.reopen_last_project, "Reopen last project on startup")
                        .build(),
                )
                .build(),
                field_reset_btn(
                    "reopen-last",
                    "Reopen last project on startup",
                    reopen_modified,
                    clone!([self.reopen_last_project => sig], move || sig.set(reopen_def)),
                ),
            )
        };

        let remember_tpl_modified =
            self.remember_project_template.get() != defaults.project.remember_project_template;
        let remember_tpl_def = defaults.project.remember_project_template;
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
                clone!(
                    [self.remember_project_template => sig],
                    move || sig.set(remember_tpl_def)
                ),
            ),
        );

        let save_in_crate_modified = self.save_project_in_crate_default.get()
            != defaults.project.save_project_in_crate_default;
        let save_in_crate_def = defaults.project.save_project_in_crate_default;
        let save_in_crate_row = toggle_row_resettable(
            Tooltip::new(
                "When exporting an unsaved project to a Rust crate, pre-check saving its project file inside the folder.",
            )
            .key("prefs-tip-save-in-crate")
            .trigger(
                widgets::toggle(
                    &self.save_project_in_crate_default,
                    "Save project file inside exported crate by default",
                )
                .build(),
            )
            .build(),
            field_reset_btn(
                "save-in-crate",
                "Save project file inside exported crate by default",
                save_in_crate_modified,
                clone!(
                    [self.save_project_in_crate_default => sig],
                    move || sig.set(save_in_crate_def)
                ),
            ),
        );

        let remembered_tpl = self
            .shared_settings
            .borrow()
            .project
            .last_project_template
            .clone();
        let pending_clear_tpl = self.pending_clear_template.get();
        let tpl_summary = if pending_clear_tpl {
            "Remembered template will clear when you Save.".to_string()
        } else {
            match &remembered_tpl {
                Some(tpl) => format!("Next new project: {}", tpl.summary()),
                None => "No project template remembered yet (defaults to Frosted / Obsidian \u{00B7} 480\u{00D7}720).".to_string(),
            }
        };
        let clear_tpl_btn = widgets::button(if pending_clear_tpl {
            "Undo Clear"
        } else {
            "Clear"
        })
        .variant(widgets::ButtonVariant::Secondary)
        .size(widgets::ControlSize::Small)
        .disabled(remembered_tpl.is_none() && !pending_clear_tpl)
        .build()
        .key("prefs-clear-template")
        .on_click(clone!(
            [self.pending_clear_template => pending],
            move || {
                pending.update(|v| *v = !*v);
            }
        ));
        let tpl_status_row = hstack(vec![
            label(&tpl_summary).caption().wrap().build().flex_fill(),
            clear_tpl_btn,
        ])
        .gap(Space::Sm)
        .build()
        .fill_width();

        let autosave_on = self.autosave_enabled.get();
        let autosave_modified = autosave_on != defaults.project.autosave_enabled;
        let autosave_def = defaults.project.autosave_enabled;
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
                clone!(
                    [self.autosave_enabled => sig],
                    move || sig.set(autosave_def)
                ),
            ),
        );
        let default_interval = defaults.project.effective_autosave_interval_secs() as f32;
        let interval_modified = (self.autosave_interval_secs.get() - default_interval).abs() >= 0.5;
        let autosave_hint = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                "Drafts flush ~5 seconds after you pause and at least once per interval without overwriting your saved project file."
            }
            #[cfg(target_arch = "wasm32")]
            {
                "Drafts are saved to browser local storage ~5 seconds after you pause and at least once per interval."
            }
        };

        let mut items = vec![
            section_heading("Default Save Directory", tc.text, body),
            dir_row,
            dir_hint,
            section_heading("Default Export Directory", tc.text, body),
            export_dir_row,
            export_dir_hint,
            section_heading("Startup & New Projects", tc.text, body),
            welcome_row,
        ];
        #[cfg(not(target_arch = "wasm32"))]
        items.push(reopen_row);
        items.extend([
            remember_tpl_row,
            tpl_status_row,
            save_in_crate_row,
            section_heading("Autosave & Recovery", tc.text, body),
            autosave_row,
            pref_row_resettable(
                "Max interval (s)",
                widgets::number_input(&self.autosave_interval_secs)
                    .label("Max interval (s)")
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
                    clone!(
                        [self.autosave_interval_secs => num],
                        move || num.set(default_interval)
                    ),
                ),
            ),
            label(autosave_hint).caption().tertiary().wrap().build(),
        ]);
        let def_retention = defaults.project.effective_recovery_retention_days() as f32;
        let retention_modified = (self.recovery_retention_days.get() - def_retention).abs() >= 0.5;
        items.push(pref_row_resettable_tipped(
            "Draft retention (days)",
            "Prune unrecovered crash drafts older than this many days on startup (0 = keep forever).",
            "prefs-tip-recovery-retention",
            widgets::number_input(&self.recovery_retention_days)
                .label("Draft retention (days)")
                .key("prefs-recovery-retention")
                .range(0.0, MAX_RECOVERY_RETENTION_DAYS as f32)
                .step(1.0)
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "recovery-retention",
                "Draft retention (days)",
                retention_modified,
                clone!([self.recovery_retention_days => num], move || {
                    num.set(def_retention);
                }),
            ),
        ));
        let theme_fmt_labels = ["TOML (.theme.toml)", "JSON (.theme.json)"];
        let def_fmt_idx = theme_format_to_index(defaults.project.default_theme_format);
        let fmt_modified = self.default_theme_format.get().unwrap_or(def_fmt_idx) != def_fmt_idx;
        items.push(pref_row_resettable_tipped(
            "Default theme format",
            "Serialization format used when customizing a built-in theme in a project.",
            "prefs-tip-theme-format",
            widgets::select_with_state(&theme_fmt_labels, &self.default_theme_format)
                .label("Default theme format")
                .build(),
            tc.text_secondary,
            small,
            field_reset_btn(
                "default-theme-format",
                "Default theme format",
                fmt_modified,
                clone!([self.default_theme_format => sel], move || {
                    sel.set(Some(def_fmt_idx));
                }),
            ),
        ));

        #[cfg(not(target_arch = "wasm32"))]
        {
            let history_on = self.version_history_enabled.get();
            let history_modified = history_on != defaults.project.version_history_enabled;
            let history_def = defaults.project.version_history_enabled;
            let default_max_snaps = defaults.project.effective_max_history_snapshots() as f32;
            let max_snaps_modified =
                (self.max_history_snapshots.get() - default_max_snaps).abs() >= 0.5;
            items.push(section_heading("Version History", tc.text, body));
            items.push(toggle_row_resettable(
                widgets::toggle(
                    &self.version_history_enabled,
                    "Save version snapshots on project save",
                )
                .build(),
                field_reset_btn(
                    "version-history-enabled",
                    "Save version snapshots on project save",
                    history_modified,
                    clone!(
                        [self.version_history_enabled => sig],
                        move || sig.set(history_def)
                    ),
                ),
            ));
            items.push(pref_row_resettable(
                "Max snapshots",
                widgets::number_input(&self.max_history_snapshots)
                    .label("Max snapshots")
                    .key("prefs-max-history-snapshots")
                    .range(MIN_HISTORY_SNAPSHOTS as f32, MAX_HISTORY_SNAPSHOTS as f32)
                    .step(5.0)
                    .disabled(!history_on)
                    .build(),
                if history_on {
                    tc.text_secondary
                } else {
                    tc.text_tertiary
                },
                small,
                field_reset_btn(
                    "max-history-snapshots",
                    "Max snapshots",
                    max_snaps_modified,
                    clone!(
                        [self.max_history_snapshots => num],
                        move || num.set(default_max_snaps)
                    ),
                ),
            ));
            items.push(
                label("Snapshots are stored in a local version history folder alongside each saved project file.")
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
            );
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let recent_count = self.shared_settings.borrow().project.recent_projects.len();
            let pending_clear = self.pending_clear_recent.get();
            let armed = self.clear_recent_armed.get();
            let summary = if pending_clear {
                "Recent projects list will clear when you Save.".to_string()
            } else {
                match recent_count {
                    0 => "No recent projects stored.".to_string(),
                    1 => "1 recent project stored.".to_string(),
                    n => format!("{n} recent projects stored."),
                }
            };
            let summary_lbl = label(&summary)
                .caption()
                .build()
                .with_style(|s| s.flex_grow(1.0));

            let recent_actions: View = if pending_clear {
                widgets::button("Undo Clear")
                    .variant(widgets::ButtonVariant::Secondary)
                    .on_click(clone!(
                        [self.pending_clear_recent => pending, self.clear_recent_armed => armed_sig],
                        move || {
                            pending.set(false);
                            armed_sig.set(false);
                        }
                    ))
                    .build()
            } else if armed {
                hstack(vec![
                    widgets::button("Keep")
                        .variant(widgets::ButtonVariant::Secondary)
                        .on_click(clone!([self.clear_recent_armed => armed_sig], move || {
                            armed_sig.set(false);
                        }))
                        .build(),
                    widgets::button("Confirm Clear")
                        .variant(widgets::ButtonVariant::Danger)
                        .on_click(clone!(
                            [self.pending_clear_recent => pending, self.clear_recent_armed => armed_sig],
                            move || {
                                armed_sig.set(false);
                                pending.set(true);
                            }
                        ))
                        .build(),
                ])
                .gap(Space::Xs)
                .build()
            } else {
                widgets::button("Clear Recent")
                    .variant(widgets::ButtonVariant::Secondary)
                    .disabled(recent_count == 0)
                    .on_click(clone!([self.clear_recent_armed => armed_sig], move || {
                        armed_sig.set(true);
                    }))
                    .build()
            };

            items.push(section_heading("Recent Projects", tc.text, body));
            items.push(
                hstack(vec![summary_lbl, recent_actions])
                    .gap(Space::Sm)
                    .build()
                    .fill_width(),
            );
        }

        vstack(items).gap(Space::Md).build().fill_width()
    }

    fn build_editor(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        let _ = self.settings_revision.get();
        let _ = self.actions.revision().get();
        let total_guides = crate::materials_view::WorkspaceMode::ALL.len();
        let seen_guides = self.shared_settings.borrow().editor.seen_view_guide_count();
        let pending_reset_guides = self.pending_reset_guides.get();
        let guide_summary = if pending_reset_guides {
            "View guide indicators will reset when you Save.".to_string()
        } else {
            match seen_guides {
                0 => "No view guides opened yet.".to_string(),
                n if n == total_guides => format!("All {total_guides} view guides viewed."),
                n => format!("{n} of {total_guides} view guides viewed."),
            }
        };

        let reset_indicators_btn = widgets::button(if pending_reset_guides {
            "Undo Reset"
        } else {
            "Reset Indicators"
        })
        .variant(widgets::ButtonVariant::Secondary)
        .disabled(seen_guides == 0 && !pending_reset_guides)
        .on_click(clone!(
            [self.pending_reset_guides => pending],
            move || pending.update(|v| *v = !*v)
        ))
        .build();

        let guides_row = hstack(vec![
            label(&guide_summary).caption().build().flex_fill(),
            reset_indicators_btn,
        ])
        .gap(Space::Sm)
        .build()
        .fill_width();

        let defaults = Settings::default();
        let default_zoom_pct = defaults.editor.default_zoom * 100.0;
        let def_zoom_factor = defaults.editor.default_zoom;
        let zoom_modified = (self.default_zoom.get() - default_zoom_pct).abs() >= 0.5;

        let grid_on = self.grid_visible.get();
        let def_grid_visible = defaults.editor.grid_visible;
        let grid_visible_modified = grid_on != def_grid_visible;
        let def_grid_spacing = defaults.editor.effective_grid_spacing();
        let grid_spacing_modified = (self.grid_spacing.get() - def_grid_spacing).abs() >= 0.5;

        let def_scroll_zoom = defaults.editor.scroll_wheel_zooms;
        let scroll_zoom_modified = self.scroll_wheel_zooms.get() != def_scroll_zoom;

        let def_snap_resize = defaults.editor.snap_artboard_resize;
        let snap_resize_modified = self.snap_artboard_resize.get() != def_snap_resize;

        let def_lint_badges = defaults.editor.lint_badges_visible;
        let badges_modified = self.lint_badges_visible.get() != def_lint_badges;

        let wcag_labels = ["WCAG AA (4.5:1)", "WCAG AAA (7.0:1)"];
        let def_wcag_idx = wcag_level_to_index(defaults.editor.default_wcag_level);
        let wcag_modified = self.default_wcag_level.get().unwrap_or(def_wcag_idx) != def_wcag_idx;

        let def_preview_toasts = defaults.editor.preview_fallback_toasts;
        let preview_toasts_modified = self.preview_fallback_toasts.get() != def_preview_toasts;

        let items = vec![
            section_heading("Canvas Navigation & Grid", tc.text, body),
            pref_row_resettable(
                "Default zoom (%)",
                widgets::number_input(&self.default_zoom)
                    .label("Default zoom (%)")
                    .key("prefs-default-zoom")
                    .range(
                        crate::canvas::MIN_ZOOM * 100.0,
                        crate::canvas::MAX_ZOOM * 100.0,
                    )
                    .step(25.0)
                    .on_change(clone!(
                        [self.live => live],
                        move |pct: f32| live.set_default_zoom(pct / 100.0)
                    ))
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "default-zoom",
                    "Default zoom (%)",
                    zoom_modified,
                    clone!(
                        [self.default_zoom => zoom_num, self.live => live],
                        move || {
                            zoom_num.set(default_zoom_pct);
                            live.set_default_zoom(def_zoom_factor);
                        }
                    ),
                ),
            ),
            label("Applied when creating or opening a project, and on Zoom to Fit.")
                .caption()
                .tertiary()
                .build(),
            toggle_row_resettable(
                Tooltip::new(crate::keybindings::tooltip_with_shortcut(
                    "Display a subtle adaptive reference grid on the canvas pasteboard",
                    &self.actions,
                    crate::keybindings::VIEW_CANVAS_GRID,
                ))
                .key("prefs-tip-grid-visible")
                .trigger(
                    widgets::toggle(&self.grid_visible, "Show canvas pasteboard grid")
                        .on_change(clone!(
                            [self.live => live],
                            move |visible: bool| live.set_grid_visible(visible)
                        ))
                        .build(),
                )
                .build(),
                field_reset_btn(
                    "grid-visible",
                    "Show canvas pasteboard grid",
                    grid_visible_modified,
                    clone!(
                        [self.grid_visible => sig, self.live => live],
                        move || {
                            sig.set(def_grid_visible);
                            live.set_grid_visible(def_grid_visible);
                        }
                    ),
                ),
            ),
            pref_row_resettable_tipped(
                "Grid spacing (px)",
                "Base grid cell size at 100% zoom. Scales cleanly by powers of 2 as you zoom in or out.",
                "prefs-tip-grid-spacing",
                widgets::number_input(&self.grid_spacing)
                    .label("Grid spacing (px)")
                    .key("prefs-grid-spacing")
                    .range(MIN_GRID_SPACING, MAX_GRID_SPACING)
                    .step(4.0)
                    .disabled(!grid_on)
                    .on_change(clone!(
                        [self.live => live],
                        move |px: f32| live.set_grid_spacing(px)
                    ))
                    .build(),
                if grid_on {
                    tc.text_secondary
                } else {
                    tc.text_tertiary
                },
                small,
                field_reset_btn(
                    "grid-spacing",
                    "Grid spacing (px)",
                    grid_spacing_modified,
                    clone!(
                        [self.grid_spacing => num, self.live => live],
                        move || {
                            num.set(def_grid_spacing);
                            live.set_grid_spacing(def_grid_spacing);
                        }
                    ),
                ),
            ),
            toggle_row_resettable(
                Tooltip::new(
                    "Zoom directly with the scroll wheel instead of panning. Hold Shift to pan vertically.",
                )
                .key("prefs-tip-scroll-zoom")
                .trigger(
                    widgets::toggle(&self.scroll_wheel_zooms, "Scroll wheel zooms canvas")
                        .on_change(clone!(
                            [self.live => live],
                            move |enabled: bool| live.set_scroll_wheel_zooms(enabled)
                        ))
                        .build(),
                )
                .build(),
                field_reset_btn(
                    "scroll-wheel-zooms",
                    "Scroll wheel zooms canvas",
                    scroll_zoom_modified,
                    clone!(
                        [self.scroll_wheel_zooms => sig, self.live => live],
                        move || {
                            sig.set(def_scroll_zoom);
                            live.set_scroll_wheel_zooms(def_scroll_zoom);
                        }
                    ),
                ),
            ),
            toggle_row_resettable(
                Tooltip::new(
                    "Magnetically snap artboard edges to device presets and project breakpoints while dragging resize handles.",
                )
                .key("prefs-tip-snap-resize")
                .trigger(
                    widgets::toggle(
                        &self.snap_artboard_resize,
                        "Snap artboard resize to presets & breakpoints",
                    )
                    .on_change(clone!(
                        [self.live => live],
                        move |enabled: bool| live.set_snap_artboard_resize(enabled)
                    ))
                    .build(),
                )
                .build(),
                field_reset_btn(
                    "snap-artboard-resize",
                    "Snap artboard resize to presets & breakpoints",
                    snap_resize_modified,
                    clone!(
                        [self.snap_artboard_resize => sig, self.live => live],
                        move || {
                            sig.set(def_snap_resize);
                            live.set_snap_artboard_resize(def_snap_resize);
                        }
                    ),
                ),
            ),
            section_heading("Design Lint & Accessibility", tc.text, body),
            toggle_row_resettable(
                widgets::toggle(&self.lint_badges_visible, "Show canvas lint badges")
                    .on_change(clone!(
                        [self.live => live],
                        move |visible: bool| live.set_lint_badges_visible(visible)
                    ))
                    .build(),
                field_reset_btn(
                    "lint-badges",
                    "Show canvas lint badges",
                    badges_modified,
                    clone!(
                        [self.lint_badges_visible => sig, self.live => live],
                        move || {
                            sig.set(def_lint_badges);
                            live.set_lint_badges_visible(def_lint_badges);
                        }
                    ),
                ),
            ),
            label("Overlay warning and error badges on flagged widgets in the canvas. Disabling hides only the canvas overlay; the Design Lint panel, status bar, and export checks stay active.").caption().tertiary()
                .wrap()
                .build(),
            pref_row_resettable_tipped(
                "Default WCAG level",
                "Initial conformance target when opening the Accessibility Report.",
                "prefs-tip-wcag-level",
                widgets::select_with_state(&wcag_labels, &self.default_wcag_level)
                    .label("Default WCAG level")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "default-wcag-level",
                    "Default WCAG level",
                    wcag_modified,
                    clone!([self.default_wcag_level => sel], move || {
                        sel.set(Some(def_wcag_idx));
                    }),
                ),
            ),
            section_heading("Live Preview", tc.text, body),
            toggle_row_resettable(
                Tooltip::new(
                    "Show an informational toast when a named event fires in Live Preview without a configured Toast Reaction.",
                )
                .key("prefs-tip-preview-fallback-toasts")
                .trigger(
                    widgets::toggle(
                        &self.preview_fallback_toasts,
                        "Show fallback event toasts in Live Preview",
                    )
                    .on_change(clone!(
                        [self.live => live],
                        move |enabled: bool| live.set_preview_fallback_toasts(enabled)
                    ))
                    .build(),
                )
                .build(),
                field_reset_btn(
                    "preview-fallback-toasts",
                    "Show fallback event toasts in Live Preview",
                    preview_toasts_modified,
                    clone!(
                        [self.preview_fallback_toasts => sig, self.live => live],
                        move || {
                            sig.set(def_preview_toasts);
                            live.set_preview_fallback_toasts(def_preview_toasts);
                        }
                    ),
                ),
            ),
            section_heading("View Guides", tc.text, body),
            guides_row,
            label("Per-view guides open on demand via F1 or the toolbar Guide button. Unviewed guides show an accent dot on the button.").caption().tertiary()
                .wrap()
                .build(),
        ];

        vstack(items).gap(Space::Md).build().fill_width()
    }

    fn build_developer(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);
        let defaults = Settings::default();

        let bundle_modified =
            self.default_bundle_id_prefix.get() != defaults.project.default_bundle_id_prefix;
        let author_modified = self.default_author.get() != defaults.project.default_author;
        let mac_id_modified = self.default_macos_signing_identity.get()
            != defaults.project.default_macos_signing_identity;
        let mac_apple_modified =
            self.default_macos_apple_id.get() != defaults.project.default_macos_apple_id;
        let mac_team_modified =
            self.default_macos_team_id.get() != defaults.project.default_macos_team_id;
        let mac_api_key_modified =
            self.default_macos_api_key_id.get() != defaults.project.default_macos_api_key_id;
        let mac_api_issuer_modified =
            self.default_macos_api_issuer.get() != defaults.project.default_macos_api_issuer;
        let win_ts_modified = self.default_windows_timestamp_url.get()
            != defaults.project.default_windows_timestamp_url;
        let live_addr_modified = self.default_live_connect_address.get()
            != defaults.project.default_live_connect_address;

        let items = vec![
            section_heading("Distribute", tc.text, body),
            pref_row_resettable_tipped(
                "Bundle ID prefix",
                "Reverse-DNS organization prefix used when initializing new Distribute bundle IDs.",
                "prefs-tip-bundle-prefix",
                widgets::text_input(&self.default_bundle_id_prefix)
                    .label("Bundle ID prefix")
                    .key("prefs-bundle-id-prefix")
                    .placeholder(DEFAULT_BUNDLE_ID_PREFIX)
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "bundle-id-prefix",
                    "Bundle ID prefix",
                    bundle_modified,
                    clone!([self.default_bundle_id_prefix => field], move || {
                        field.set(DEFAULT_BUNDLE_ID_PREFIX);
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "Default author(s)",
                "Prefilled as Cargo package authors when opening Distribute on a project without authors.",
                "prefs-tip-default-author",
                widgets::text_input(&self.default_author)
                    .label("Default author(s)")
                    .key("prefs-default-author")
                    .placeholder("Your Name <you@example.com>")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "default-author",
                    "Default author(s)",
                    author_modified,
                    clone!([self.default_author => field], move || field.set("")),
                ),
            ),
            pref_row_resettable_tipped(
                "macOS Signing ID",
                "Default code-signing identity name (non-secret) prefilled in Distribute for macOS builds.",
                "prefs-tip-macos-signing",
                widgets::text_input(&self.default_macos_signing_identity)
                    .label("macOS Signing ID")
                    .key("prefs-macos-signing-id")
                    .placeholder("Developer ID Application: …")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "macos-signing-id",
                    "macOS Signing ID",
                    mac_id_modified,
                    clone!([self.default_macos_signing_identity => field], move || {
                        field.set("");
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "macOS Apple ID",
                "Default Apple ID email (non-secret) prefilled for macOS notarization.",
                "prefs-tip-macos-apple-id",
                widgets::text_input(&self.default_macos_apple_id)
                    .label("macOS Apple ID")
                    .key("prefs-macos-apple-id")
                    .placeholder("dev@example.com")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "macos-apple-id",
                    "macOS Apple ID",
                    mac_apple_modified,
                    clone!([self.default_macos_apple_id => field], move || {
                        field.set("");
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "macOS Team ID",
                "Default 10-character Apple Developer Team ID prefilled for macOS notarization.",
                "prefs-tip-macos-team-id",
                widgets::text_input(&self.default_macos_team_id)
                    .label("macOS Team ID")
                    .key("prefs-macos-team-id")
                    .placeholder("ABCDE12345")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "macos-team-id",
                    "macOS Team ID",
                    mac_team_modified,
                    clone!([self.default_macos_team_id => field], move || {
                        field.set("");
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "macOS API Key ID",
                "Default App Store Connect API Key ID (non-secret) prefilled for macOS notarization.",
                "prefs-tip-macos-api-key-id",
                widgets::text_input(&self.default_macos_api_key_id)
                    .label("macOS API Key ID")
                    .key("prefs-macos-api-key-id")
                    .placeholder("ABC123DEF4")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "macos-api-key-id",
                    "macOS API Key ID",
                    mac_api_key_modified,
                    clone!([self.default_macos_api_key_id => field], move || {
                        field.set("");
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "macOS API Issuer",
                "Default App Store Connect API Issuer UUID (non-secret) prefilled for macOS notarization.",
                "prefs-tip-macos-api-issuer",
                widgets::text_input(&self.default_macos_api_issuer)
                    .label("macOS API Issuer")
                    .key("prefs-macos-api-issuer")
                    .placeholder("00000000-0000-0000-0000-000000000000")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "macos-api-issuer",
                    "macOS API Issuer",
                    mac_api_issuer_modified,
                    clone!([self.default_macos_api_issuer => field], move || {
                        field.set("");
                    }),
                ),
            ),
            pref_row_resettable_tipped(
                "Windows Timestamp",
                "Default Authenticode RFC-3161 timestamp server URL prefilled for Windows code signing.",
                "prefs-tip-win-ts-url",
                widgets::text_input(&self.default_windows_timestamp_url)
                    .label("Windows Timestamp")
                    .key("prefs-win-timestamp-url")
                    .placeholder("http://timestamp.digicert.com")
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "win-timestamp-url",
                    "Windows Timestamp URL",
                    win_ts_modified,
                    clone!([self.default_windows_timestamp_url => field], move || {
                        field.set("");
                    }),
                ),
            ),
            label("Non-secret Distribute defaults applied whenever a project leaves those fields blank. Passwords and certificates stay in OS keychains or environment variables.")
                .caption()
                .tertiary()
                .wrap()
                .build(),
            section_heading("Live Connect", tc.text, body),
            pref_row_resettable_tipped(
                "Default address",
                "Default host:port prefilled in the Live Connect address bar.",
                "prefs-tip-live-connect-addr",
                widgets::text_input(&self.default_live_connect_address)
                    .label("Default Live Connect address")
                    .key("prefs-live-connect-addr")
                    .placeholder(DEFAULT_LIVE_CONNECT_ADDRESS)
                    .build(),
                tc.text_secondary,
                small,
                field_reset_btn(
                    "live-connect-addr",
                    "Default Live Connect address",
                    live_addr_modified,
                    clone!([self.default_live_connect_address => field], move || {
                        field.set(DEFAULT_LIVE_CONNECT_ADDRESS);
                    }),
                ),
            ),
            label("Prefilled when opening Live Connect to inspect a running Lumina app over WebSocket.")
                .caption()
                .tertiary()
                .wrap()
                .build(),
        ];

        vstack(items).gap(Space::Md).build().fill_width()
    }

    /// Apply a `Settings` snapshot back to all signals (used by Reset All,
    /// Cancel, and open-time re-seeding). Also live-applies the appearance so
    /// the visible theme and canvas match the snapshot.
    pub fn apply_settings(&self, s: &Settings) {
        self.builder_theme
            .sync(Some(s.appearance.builder_theme.to_index()));
        if let BuilderTheme::File(path) = &s.appearance.builder_theme {
            self.theme_file_path.sync(path);
        } else {
            self.theme_file_path.sync("");
        }
        self.live
            .set_builder_theme(s.appearance.builder_theme.clone());

        self.scheme.sync(Some(s.appearance.scheme.to_index()));
        self.size.sync(Some(s.appearance.size_preset.to_index()));
        self.live.set_scheme(&s.appearance.scheme);
        self.live.set_size(s.appearance.size_preset);

        self.canvas_bg
            .sync(Some(s.appearance.canvas_background.index()));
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

        let delay_ms = s.appearance.effective_tooltip_delay_ms();
        self.tooltip_delay_ms.set(delay_ms as f32);
        self.live.set_tooltip_delay_ms(delay_ms);

        self.save_dir.set(&s.project.default_save_dir);
        self.export_dir.set(&s.project.default_export_dir);
        self.show_welcome_on_startup
            .set(s.project.show_welcome_on_startup);
        self.reopen_last_project.set(s.project.reopen_last_project);
        self.remember_project_template
            .set(s.project.remember_project_template);
        self.save_project_in_crate_default
            .set(s.project.save_project_in_crate_default);
        self.autosave_enabled.set(s.project.autosave_enabled);
        self.autosave_interval_secs
            .set(s.project.effective_autosave_interval_secs() as f32);
        self.recovery_retention_days
            .set(s.project.effective_recovery_retention_days() as f32);
        self.default_theme_format
            .sync(Some(theme_format_to_index(s.project.default_theme_format)));
        self.version_history_enabled
            .set(s.project.version_history_enabled);
        self.max_history_snapshots
            .set(s.project.effective_max_history_snapshots() as f32);
        self.default_bundle_id_prefix
            .set(&s.project.default_bundle_id_prefix);
        self.default_author.set(&s.project.default_author);
        self.default_macos_signing_identity
            .set(&s.project.default_macos_signing_identity);
        self.default_macos_apple_id
            .set(&s.project.default_macos_apple_id);
        self.default_macos_team_id
            .set(&s.project.default_macos_team_id);
        self.default_macos_api_key_id
            .set(&s.project.default_macos_api_key_id);
        self.default_macos_api_issuer
            .set(&s.project.default_macos_api_issuer);
        self.default_windows_timestamp_url
            .set(&s.project.default_windows_timestamp_url);
        self.default_live_connect_address
            .set(&s.project.default_live_connect_address);

        self.default_zoom.set(s.editor.default_zoom * 100.0);
        self.live.set_default_zoom(s.editor.default_zoom);
        self.grid_visible.set(s.editor.grid_visible);
        self.live.set_grid_visible(s.editor.grid_visible);
        let spacing = s.editor.effective_grid_spacing();
        self.grid_spacing.set(spacing);
        self.live.set_grid_spacing(spacing);
        self.scroll_wheel_zooms.set(s.editor.scroll_wheel_zooms);
        self.live
            .set_scroll_wheel_zooms(s.editor.scroll_wheel_zooms);
        self.snap_artboard_resize.set(s.editor.snap_artboard_resize);
        self.live
            .set_snap_artboard_resize(s.editor.snap_artboard_resize);
        self.lint_badges_visible.set(s.editor.lint_badges_visible);
        self.live
            .set_lint_badges_visible(s.editor.lint_badges_visible);
        self.default_wcag_level
            .sync(Some(wcag_level_to_index(s.editor.default_wcag_level)));
        self.preview_fallback_toasts
            .set(s.editor.preview_fallback_toasts);
        self.live
            .set_preview_fallback_toasts(s.editor.preview_fallback_toasts);
    }
}

fn theme_format_to_index(format: ThemeFileFormat) -> usize {
    match format {
        ThemeFileFormat::Toml => 0,
        ThemeFileFormat::Json => 1,
    }
}

fn theme_format_from_index(idx: usize) -> ThemeFileFormat {
    match idx {
        1 => ThemeFileFormat::Json,
        _ => ThemeFileFormat::Toml,
    }
}

fn wcag_level_to_index(level: WcagLevel) -> usize {
    match level {
        WcagLevel::Aa => 0,
        WcagLevel::Aaa => 1,
    }
}

fn wcag_level_from_index(idx: usize) -> WcagLevel {
    match idx {
        1 => WcagLevel::Aaa,
        _ => WcagLevel::Aa,
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn section_heading(text: &str, color: lumina::Color, style: TextMetrics) -> View {
    crate::editor_ui::section_heading(text, color, style)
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

#[cfg(not(target_arch = "wasm32"))]
fn pref_row_tipped(
    lbl: &str,
    tip: &str,
    tip_key: &str,
    control: View,
    label_color: lumina::Color,
    label_style: TextMetrics,
) -> View {
    pref_row_resettable_tipped(lbl, tip, tip_key, control, label_color, label_style, None)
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
        control.flex_fill(),
    ];
    if let Some(btn) = reset_btn {
        children.push(btn);
    }
    hstack(children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center))
}

fn pref_row_resettable_tipped(
    lbl: &str,
    tip: &str,
    tip_key: &str,
    control: View,
    label_color: lumina::Color,
    label_style: TextMetrics,
    reset_btn: Option<View>,
) -> View {
    let lbl_view = Tooltip::new(tip)
        .key(tip_key)
        .trigger(
            label(lbl)
                .typography(label_style)
                .color(label_color)
                .build(),
        )
        .build()
        .with_style(|s| s.min_width(120.0).flex_shrink(0.0));
    let mut children = vec![lbl_view, control.flex_fill()];
    if let Some(btn) = reset_btn {
        children.push(btn);
    }
    hstack(children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center))
}

fn toggle_row_resettable(toggle_view: View, reset_btn: Option<View>) -> View {
    let mut children = vec![toggle_view.flex_fill()];
    if let Some(btn) = reset_btn {
        children.push(btn);
    }
    hstack(children).gap(Space::Sm).build().fill_width()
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
                && (v.a11y().role == lumina::Role::ComboBox || k.contains("dropdown"))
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
        assert!(anim.hover().position() > 0.0, "hover spring did not move");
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
        live.set_grid_visible(false);
        live.set_grid_spacing(32.0);
        live.set_scroll_wheel_zooms(true);
        live.set_snap_artboard_resize(false);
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
        assert!(live.grid_visible.get_untracked());
        assert!((live.grid_spacing.get_untracked() - 24.0).abs() < f32::EPSILON);
        assert!(!live.scroll_wheel_zooms.get_untracked());
        assert!(live.snap_artboard_resize.get_untracked());
        assert!(live.lint_badges_visible.get_untracked());
    }

    /// Applying preferences preserves unmanaged fields like `recent_projects`
    /// and `seen_view_guides`, while persisting all newly exposed fields.
    #[test]
    fn apply_to_preserves_recent_projects_and_unexposed_fields() {
        let mut target = Settings::default();
        #[cfg(not(target_arch = "wasm32"))]
        target.project.touch_recent("/tmp/demo.lumina");
        target
            .editor
            .mark_view_guide_seen(crate::materials_view::WorkspaceMode::Screens);

        let state = PreferencesState::new(&target, LiveAppearance::from_settings(&target));
        state.export_dir.set("/tmp/exports");
        state.show_welcome_on_startup.set(false);
        state.reopen_last_project.set(true);
        state.save_project_in_crate_default.set(false);
        state.autosave_enabled.set(false);
        state.autosave_interval_secs.set(30.0);
        state.version_history_enabled.set(false);
        state.max_history_snapshots.set(25.0);
        state.default_bundle_id_prefix.set("io.fenwyk");
        state.default_live_connect_address.set("127.0.0.1:9333");
        state.default_zoom.set(125.0);
        state.grid_visible.set(false);
        state.grid_spacing.set(32.0);
        state.scroll_wheel_zooms.set(true);
        state.snap_artboard_resize.set(false);
        state.lint_badges_visible.set(false);
        state.default_wcag_level.set(Some(1));
        state.apply_to(&mut target);

        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(target.project.recent_projects.len(), 1);
        assert_eq!(target.editor.seen_view_guide_count(), 1);
        assert_eq!(target.project.default_export_dir, "/tmp/exports");
        assert!(!target.project.show_welcome_on_startup);
        assert!(target.project.reopen_last_project);
        assert!(!target.project.save_project_in_crate_default);
        assert!(!target.project.autosave_enabled);
        assert_eq!(target.project.autosave_interval_secs, 30);
        assert!(!target.project.version_history_enabled);
        assert_eq!(target.project.max_history_snapshots, 25);
        assert_eq!(target.project.default_bundle_id_prefix, "io.fenwyk");
        assert_eq!(
            target.project.default_live_connect_address,
            "127.0.0.1:9333"
        );
        assert!((target.editor.default_zoom - 1.25).abs() < f32::EPSILON);
        assert!(!target.editor.grid_visible);
        assert!((target.editor.grid_spacing - 32.0).abs() < f32::EPSILON);
        assert!(target.editor.scroll_wheel_zooms);
        assert!(!target.editor.snap_artboard_resize);
        assert!(!target.editor.lint_badges_visible);
        assert_eq!(target.editor.default_wcag_level, WcagLevel::Aaa);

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
        settings.project.default_export_dir = "/custom/exports".into();
        settings.project.show_welcome_on_startup = false;
        settings.project.reopen_last_project = true;
        settings.project.remember_project_template = false;
        settings.project.save_project_in_crate_default = false;
        settings.project.last_project_template = Some(ProjectTemplateDefaults {
            app_theme: AppTheme::Obsidian,
            appearance_mode: AppearanceMode::Single,
            dark_app_theme: None,
            high_contrast_mode: crate::description::HighContrastMode::BuiltIn,
            canvas_width: 1280.0,
            canvas_height: 800.0,
        });
        settings.project.autosave_enabled = false;
        settings.project.autosave_interval_secs = 120;
        settings.project.version_history_enabled = false;
        settings.project.max_history_snapshots = 25;
        settings.project.default_bundle_id_prefix = "io.fenwyk".into();
        settings.project.default_live_connect_address = "127.0.0.1:9333".into();
        settings.editor.default_zoom = 1.5;
        settings.editor.grid_visible = false;
        settings.editor.grid_spacing = 32.0;
        settings.editor.scroll_wheel_zooms = true;
        settings.editor.snap_artboard_resize = false;
        settings.editor.lint_badges_visible = false;
        settings.editor.default_wcag_level = WcagLevel::Aaa;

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
            state.size.get_untracked(),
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
            "prefs-reset-export-dir",
            "prefs-reset-show-welcome",
            "prefs-reset-remember-template",
            "prefs-clear-template",
            "prefs-reset-save-in-crate",
            "prefs-reset-autosave-enabled",
            "prefs-reset-autosave-interval",
        ] {
            let (_, b) = proj_tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("expected button {key}"));
            assert!(b.width > 16.0 && b.height > 12.0, "{key} collapsed: {b:?}");
        }

        // Category 2 (Editor): zoom + grid + scroll + snap + lint + WCAG resets.
        state.select_category(2);
        let mut ed_tree = ViewTree::new(state.build_dialog()).expect("editor dialog");
        ed_tree
            .compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");
        for key in [
            "prefs-reset-default-zoom",
            "prefs-reset-grid-visible",
            "prefs-reset-grid-spacing",
            "prefs-reset-scroll-wheel-zooms",
            "prefs-reset-snap-artboard-resize",
            "prefs-reset-lint-badges",
            "prefs-reset-default-wcag-level",
        ] {
            let (_, b) = ed_tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("expected editor reset button {key}"));
            assert!(b.width > 16.0 && b.height > 12.0, "{key} collapsed: {b:?}");
        }
        let (_, zoom_reset) = ed_tree
            .view_by_key("prefs-reset-default-zoom")
            .expect("zoom reset");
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

        // Category 3 (Developer): bundle ID prefix + Live Connect address resets.
        state.select_category(3);
        let mut dev_tree = ViewTree::new(state.build_dialog()).expect("developer dialog");
        dev_tree
            .compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");
        let (_, dev_pane) = dev_tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("developer scroller");
        assert!(
            dev_pane.height > 250.0,
            "developer scroller collapsed: {dev_pane:?}"
        );
        for key in [
            "prefs-reset-bundle-id-prefix",
            "prefs-reset-live-connect-addr",
        ] {
            let (_, b) = dev_tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("expected developer reset button {key}"));
            assert!(b.width > 16.0 && b.height > 12.0, "{key} collapsed: {b:?}");
        }
    }

    #[test]
    fn preferences_form_controls_publish_explicit_screen_reader_names() {
        use lumina::Role;

        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));

        for cat in 0..=3 {
            state.select_category(cat);
            let mut tree = ViewTree::new(state.build_dialog()).expect("prefs tree");
            tree.compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
                .expect("layout");
            let mut unnamed = Vec::new();
            tree.for_each_view(|v| {
                let a11y = v.a11y();
                if matches!(a11y.role, Role::ComboBox | Role::TextField | Role::Switch) {
                    let lbl = a11y.label.as_deref().unwrap_or("").trim();
                    if lbl.is_empty() || lbl == "Select" {
                        unnamed.push((a11y.role, v.get_key().map(str::to_string)));
                    }
                }
            });
            assert!(
                unnamed.is_empty(),
                "Preferences category {cat} has unnamed form controls: {unnamed:?}"
            );
        }
    }
}
