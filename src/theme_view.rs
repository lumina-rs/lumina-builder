//! Dedicated Theme Editor Workspace View (`WorkspaceMode::Theme`, §3.2).
//!
//! Structured around three progressive zoom levels — **DNA** (perceptual macro
//! controls) → **Tokens** (paired surface/ink matrix + scales) → *(Slice 2:
//! targeted widget overrides)* — alongside a composed 4-zone **Specimen**
//! stress-test stage, live **Current Screen** preview, sticky 8-pair **Contrast
//! Health Header**, and collapsible sparse TOML/JSON drawer.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, Overflow, Radius, Role, Shadow, Signal, Space,
    Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    self, BadgeVariant, ButtonVariant, ColorSwatchState, NumberInputState, ScrollController,
    TextFieldState, ToastHost, ToastVariant, badge, checkbox, chip, color_swatch, disclosure_group,
    number_input, panel, progress_bar, scroll_view, select, slider, split_view, tabs, text_input,
    toast, toggle,
};
use lumina_ui::{
    BUILTIN_THEME_NAMES, ButtonOrder, ControlShape, Density, ElevationStyle, InteractionFeedback,
    MotionProfile, Oklch, SeparatorStyle, TextDensity, TextFieldVariant, ThemeColorRole,
    ThemeConfig, ThemePolarity, ThemeSeed, best_ink, contrast_ratio,
};

use crate::description::{AppTheme, Project, ThemeFileFormat};
use crate::edit;
use crate::theme_editor::{
    ContrastAudit, ThemeDocument, base_name_to_app_theme, builtin_display_name,
    builtin_preview_swatches, format_color_hex,
};
use crate::undo::UndoStack;

// =============================================================================
// Stage Mode & Right-Rail Tab
// =============================================================================

/// Center-stage preview mode in the Theme Editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeStageMode {
    /// Composed 4-zone stress-test specimen (elevation stack, pinned states,
    /// dense form/data/feedback cluster, and typography/geometry ruler).
    #[default]
    Specimen,
    /// Live preview of the project's active design screen under the theme.
    CurrentScreen,
}

// =============================================================================
// Persistent Control Signals
// =============================================================================

#[derive(Clone)]
struct ThemeControlSignals {
    // Metadata
    theme_name: TextFieldState,
    font_family: TextFieldState,

    // DNA macro controls
    is_dark: Signal<bool>,
    auto_harmonize: Signal<bool>,
    neutral_hue: NumberInputState,
    neutral_chroma: NumberInputState,
    surface_contrast: NumberInputState,
    radius_scale: NumberInputState,
    spacing_scale: NumberInputState,
    type_scale_factor: NumberInputState,
    spring_duration: NumberInputState,
    spring_bounce: NumberInputState,
    swatch_accent: ColorSwatchState,
    swatch_success: ColorSwatchState,
    swatch_warning: ColorSwatchState,
    swatch_error: ColorSwatchState,

    // DNA platform dropdowns
    control_shape_idx: Signal<Option<usize>>,
    control_shape_open: Signal<bool>,
    elevation_idx: Signal<Option<usize>>,
    elevation_open: Signal<bool>,
    feedback_idx: Signal<Option<usize>>,
    feedback_open: Signal<bool>,
    density_idx: Signal<Option<usize>>,
    density_open: Signal<bool>,
    separator_idx: Signal<Option<usize>>,
    separator_open: Signal<bool>,
    text_field_idx: Signal<Option<usize>>,
    text_field_open: Signal<bool>,
    button_order_idx: Signal<Option<usize>>,
    button_order_open: Signal<bool>,

    // Semantic token swatches (indexed in ThemeColorRole::ALL order)
    role_swatches: [ColorSwatchState; 19],

    // Token scale controls
    radius_sm: NumberInputState,
    radius_md: NumberInputState,
    radius_lg: NumberInputState,
    radius_xl: NumberInputState,
    space_xs: NumberInputState,
    space_sm: NumberInputState,
    space_md: NumberInputState,
    space_lg: NumberInputState,
    space_xl: NumberInputState,
    space_xxl: NumberInputState,
    focus_width: NumberInputState,
    focus_offset: NumberInputState,
    timing_fast: NumberInputState,
    timing_normal: NumberInputState,
    timing_tooltip: NumberInputState,

    // Interactive Specimen widget signals
    spec_checked: Signal<bool>,
    spec_toggle_on: Signal<bool>,
    spec_toggle_off: Signal<bool>,
    spec_slider: Signal<f32>,
    spec_tab: Signal<usize>,
    spec_input: TextFieldState,
}

impl ThemeControlSignals {
    fn new() -> Self {
        Self {
            theme_name: TextFieldState::new("Custom Theme"),
            font_family: TextFieldState::new(""),
            is_dark: Signal::new(true),
            auto_harmonize: Signal::new(true),
            neutral_hue: NumberInputState::new(240.0),
            neutral_chroma: NumberInputState::new(0.01),
            surface_contrast: NumberInputState::new(1.0),
            radius_scale: NumberInputState::new(1.0),
            spacing_scale: NumberInputState::new(1.0),
            type_scale_factor: NumberInputState::new(1.0),
            spring_duration: NumberInputState::new(250.0),
            spring_bounce: NumberInputState::new(0.15),
            swatch_accent: ColorSwatchState::new(Color::hex(0x0A84FF)),
            swatch_success: ColorSwatchState::new(Color::hex(0x30D158)),
            swatch_warning: ColorSwatchState::new(Color::hex(0xFF9F0A)),
            swatch_error: ColorSwatchState::new(Color::hex(0xFF453A)),
            control_shape_idx: Signal::new(Some(0)),
            control_shape_open: Signal::new(false),
            elevation_idx: Signal::new(Some(0)),
            elevation_open: Signal::new(false),
            feedback_idx: Signal::new(Some(0)),
            feedback_open: Signal::new(false),
            density_idx: Signal::new(Some(1)),
            density_open: Signal::new(false),
            separator_idx: Signal::new(Some(0)),
            separator_open: Signal::new(false),
            text_field_idx: Signal::new(Some(0)),
            text_field_open: Signal::new(false),
            button_order_idx: Signal::new(Some(0)),
            button_order_open: Signal::new(false),
            role_swatches: std::array::from_fn(|_| ColorSwatchState::new(Color::WHITE)),
            radius_sm: NumberInputState::new(4.0),
            radius_md: NumberInputState::new(6.0),
            radius_lg: NumberInputState::new(8.0),
            radius_xl: NumberInputState::new(12.0),
            space_xs: NumberInputState::new(2.0),
            space_sm: NumberInputState::new(4.0),
            space_md: NumberInputState::new(8.0),
            space_lg: NumberInputState::new(16.0),
            space_xl: NumberInputState::new(24.0),
            space_xxl: NumberInputState::new(32.0),
            focus_width: NumberInputState::new(2.0),
            focus_offset: NumberInputState::new(2.0),
            timing_fast: NumberInputState::new(100.0),
            timing_normal: NumberInputState::new(200.0),
            timing_tooltip: NumberInputState::new(500.0),
            spec_checked: Signal::new(true),
            spec_toggle_on: Signal::new(true),
            spec_toggle_off: Signal::new(false),
            spec_slider: Signal::new(0.65),
            spec_tab: Signal::new(0),
            spec_input: TextFieldState::new("Quarterly forecast"),
        }
    }

    fn sync_from(&self, doc: &ThemeDocument, resolved: &ThemeConfig) {
        let sync_num = |state: &NumberInputState, v: f32| {
            if (state.get_untracked() - v).abs() > 1e-4 {
                state.set(v);
            }
        };
        let sync_swatch = |state: &ColorSwatchState, c: Color| {
            state.seed(c);
        };

        if self.theme_name.get_untracked() != doc.name {
            self.theme_name.set(&doc.name);
        }
        let family_str = doc.font_family.as_deref().unwrap_or("");
        if self.font_family.get_untracked() != family_str {
            self.font_family.set(family_str);
        }

        let effective_seed = doc
            .seed
            .clone()
            .unwrap_or_else(|| ThemeSeed::from_theme(&resolved.to_theme()));

        self.is_dark.set(effective_seed.polarity.is_dark());
        self.auto_harmonize.set(
            effective_seed.success.is_none()
                && effective_seed.warning.is_none()
                && effective_seed.error.is_none(),
        );
        sync_num(&self.neutral_hue, effective_seed.neutral_hue);
        sync_num(&self.neutral_chroma, effective_seed.neutral_chroma);
        sync_num(&self.surface_contrast, effective_seed.surface_contrast);
        sync_num(&self.radius_scale, effective_seed.radius_scale);
        sync_num(&self.spacing_scale, effective_seed.spacing_scale);
        sync_num(&self.type_scale_factor, effective_seed.type_scale_factor);
        sync_num(
            &self.spring_duration,
            resolved.motion_profile.spring_duration.as_millis() as f32,
        );
        sync_num(&self.spring_bounce, resolved.motion_profile.spring_bounce);

        sync_swatch(&self.swatch_accent, resolved.colors.primary);
        sync_swatch(&self.swatch_success, resolved.colors.success);
        sync_swatch(&self.swatch_warning, resolved.colors.warning);
        sync_swatch(&self.swatch_error, resolved.colors.error);

        self.control_shape_idx
            .set(Some(control_shape_to_idx(resolved.control_shape)));
        self.elevation_idx
            .set(Some(elevation_to_idx(resolved.elevation_style)));
        self.feedback_idx
            .set(Some(feedback_to_idx(resolved.interaction_feedback)));
        self.density_idx.set(Some(density_to_idx(resolved.density)));
        self.separator_idx
            .set(Some(separator_to_idx(resolved.separator_style)));
        self.text_field_idx
            .set(Some(text_field_to_idx(resolved.text_field_variant)));
        self.button_order_idx
            .set(Some(button_order_to_idx(resolved.button_order)));

        for (i, &role) in ThemeColorRole::ALL.iter().enumerate() {
            sync_swatch(&self.role_swatches[i], role.get(&resolved.colors));
        }

        sync_num(&self.radius_sm, resolved.radii.sm);
        sync_num(&self.radius_md, resolved.radii.md);
        sync_num(&self.radius_lg, resolved.radii.lg);
        sync_num(&self.radius_xl, resolved.radii.xl);
        sync_num(&self.space_xs, resolved.spacing.xs);
        sync_num(&self.space_sm, resolved.spacing.sm);
        sync_num(&self.space_md, resolved.spacing.md);
        sync_num(&self.space_lg, resolved.spacing.lg);
        sync_num(&self.space_xl, resolved.spacing.xl);
        sync_num(&self.space_xxl, resolved.spacing.xxl);
        sync_num(&self.focus_width, resolved.focus_ring.width);
        sync_num(&self.focus_offset, resolved.focus_ring.offset);
        sync_num(&self.timing_fast, resolved.timing.fast.as_millis() as f32);
        sync_num(
            &self.timing_normal,
            resolved.timing.normal.as_millis() as f32,
        );
        sync_num(
            &self.timing_tooltip,
            resolved.timing.tooltip_delay.as_millis() as f32,
        );
    }
}

// =============================================================================
// ThemeViewState
// =============================================================================

/// Reactive state for the dedicated Theme Editor workspace view.
#[derive(Clone)]
pub struct ThemeViewState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    app_theme_idx: Signal<Option<usize>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,

    // Pane layout & scroll controllers
    outer_ratio: Signal<f32>,
    inner_ratio: Signal<f32>,
    left_scroll: ScrollController,
    stage_scroll: ScrollController,
    right_scroll: ScrollController,
    source_scroll: ScrollController,

    // Stage & right-rail UI state
    stage_mode: Signal<ThemeStageMode>,
    right_tab: Signal<usize>,
    contrast_expanded: Signal<bool>,
    show_source_drawer: Signal<bool>,

    // Disclosure states
    sec_polarity: Signal<bool>,
    sec_accent: Signal<bool>,
    sec_geometry: Signal<bool>,
    sec_rhythm: Signal<bool>,
    sec_tactile: Signal<bool>,
    sec_surface_matrix: Signal<bool>,
    sec_interactive: Signal<bool>,
    sec_scales: Signal<bool>,
    sec_focus_timing: Signal<bool>,

    controls: ThemeControlSignals,
}

impl ThemeViewState {
    /// Creates a new Theme Editor view state backed by the workspace's shared
    /// project, screen, theme-picker, undo, and toast signals.
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        app_theme_idx: Signal<Option<usize>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        Self {
            project,
            active_screen,
            app_theme_idx,
            undo,
            toasts,
            outer_ratio: Signal::new(0.19),
            inner_ratio: Signal::new(0.67),
            left_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-left"),
            stage_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-stage"),
            right_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-right"),
            source_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-source"),
            stage_mode: Signal::new(ThemeStageMode::Specimen),
            right_tab: Signal::new(0),
            contrast_expanded: Signal::new(false),
            show_source_drawer: Signal::new(false),
            sec_polarity: Signal::new(true),
            sec_accent: Signal::new(true),
            sec_geometry: Signal::new(true),
            sec_rhythm: Signal::new(false),
            sec_tactile: Signal::new(false),
            sec_surface_matrix: Signal::new(true),
            sec_interactive: Signal::new(true),
            sec_scales: Signal::new(false),
            sec_focus_timing: Signal::new(false),
            controls: ThemeControlSignals::new(),
        }
    }

    // ── Project Mutation Helpers ────────────────────────────────────────────

    /// Loads the active [`ThemeDocument`], applies `mutate`, re-serializes to
    /// sparse TOML/JSON, and commits it onto `Project::custom_theme` (auto-forking
    /// from any built-in `AppTheme` on first edit).
    fn edit_doc(&self, mutate: impl FnOnce(&mut ThemeDocument, &ThemeConfig)) {
        let project = self.project.get_untracked();
        let (mut doc, is_custom) = ThemeDocument::from_project(&project);
        let resolved = doc.resolve().unwrap_or_default();
        if !is_custom {
            doc.name = format!("Custom {}", builtin_display_name(&doc.base));
        }
        mutate(&mut doc, &resolved);

        match doc.to_project_custom_theme() {
            Ok(custom) => {
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.custom_theme = Some(custom);
                    p.app_theme = AppTheme::Custom;
                });
                if committed {
                    self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                }
            }
            Err(err) => {
                self.toasts.show(
                    toast(format!("Theme update error: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    }

    /// Selects a built-in theme directly on the project (read-only preview until
    /// edited, matching the Materials preset workflow).
    fn select_builtin(&self, slug: &str) {
        let Some(app_theme) = base_name_to_app_theme(slug) else {
            return;
        };
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.app_theme = app_theme.clone();
        });
        if committed {
            self.app_theme_idx.set(Some(app_theme.index()));
        }
    }

    /// Switches to the project's existing custom theme if present, or forks the
    /// active built-in theme into `Project::custom_theme`.
    fn fork_active_to_custom(&self) {
        let project = self.project.get_untracked();
        if project.custom_theme.is_some() && project.app_theme != AppTheme::Custom {
            let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                p.app_theme = AppTheme::Custom;
            });
            if committed {
                self.app_theme_idx.set(Some(AppTheme::Custom.index()));
            }
            return;
        }
        self.edit_doc(|_, _| {});
        self.toasts.show(
            toast("Forked theme into project").variant(ToastVariant::Success),
            Duration::from_secs(2),
        );
    }

    /// Resets all sparse overrides on the active custom theme back to its base.
    fn reset_overrides(&self) {
        self.edit_doc(|doc, _| {
            doc.reset_all_overrides();
        });
        self.toasts.show(
            toast("Reset theme overrides to base").variant(ToastVariant::Info),
            Duration::from_secs(2),
        );
    }

    /// Copies the sparse TOML or JSON source of the active theme to the clipboard.
    fn copy_source(&self) {
        let project = self.project.get_untracked();
        let (doc, _) = ThemeDocument::from_project(&project);
        match doc.to_source() {
            Ok(src) => copy_text_to_clipboard(
                &src,
                &self.toasts,
                &format!("{} ({})", doc.name, doc.format.ext().to_uppercase()),
            ),
            Err(err) => {
                self.toasts.show(
                    toast(format!("Failed to serialize theme: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(4),
                );
            }
        }
    }

    /// Opens a native file dialog to import a `.theme.toml` or `.theme.json` file.
    #[cfg(not(target_arch = "wasm32"))]
    fn import_file(&self) {
        let cfg = lumina::FileDialogConfig::new()
            .title("Import Theme")
            .filter(lumina::FileFilter::new(
                "Lumina Theme (TOML / JSON)",
                &["toml", "json"],
            ));
        let Some(path) = lumina::FileDialog::open_file(cfg) else {
            return;
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            self.toasts.show(
                toast("Could not read theme file").variant(ToastVariant::Error),
                Duration::from_secs(4),
            );
            return;
        };
        let format = ThemeFileFormat::detect(&content, path.to_str());
        let fallback_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Theme");
        match ThemeDocument::from_source(fallback_name, format, &content) {
            Ok(doc) => {
                if let Ok(custom) = doc.to_project_custom_theme() {
                    let display_name = custom.name.clone();
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.custom_theme = Some(custom);
                        p.app_theme = AppTheme::Custom;
                    });
                    if committed {
                        self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                        self.toasts.show(
                            toast(format!("Imported theme \u{201C}{display_name}\u{201D}"))
                                .variant(ToastVariant::Success),
                            Duration::from_secs(3),
                        );
                    }
                }
            }
            Err(err) => {
                self.toasts.show(
                    toast(format!("Invalid theme file: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    }

    /// Exports the active sparse theme document to a `.theme.toml` or `.theme.json` file.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_file(&self) {
        let project = self.project.get_untracked();
        let (mut doc, _) = ThemeDocument::from_project(&project);
        let slug: String = doc
            .name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "theme" } else { slug };
        let cfg = lumina::FileDialogConfig::new()
            .title("Export Theme")
            .default_name(format!("{slug}.theme.{}", doc.format.ext()))
            .filter(lumina::FileFilter::new("TOML Theme", &["toml"]))
            .filter(lumina::FileFilter::new("JSON Theme", &["json"]));
        let Some(path) = lumina::FileDialog::save_file(cfg) else {
            return;
        };
        doc.format = ThemeFileFormat::detect("", path.to_str());
        match doc
            .to_source()
            .and_then(|src| std::fs::write(&path, src).map_err(|e| format!("Write error: {e}")))
        {
            Ok(()) => {
                self.toasts.show(
                    toast(format!("Exported theme to {}", path.display()))
                        .variant(ToastVariant::Success),
                    Duration::from_secs(3),
                );
            }
            Err(err) => {
                self.toasts.show(
                    toast(err).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    }

    // ── Top-Level Build ─────────────────────────────────────────────────────

    /// Builds the full 3-pane Theme Editor workspace view.
    pub fn build(&self) -> View {
        let project = self.project.get();
        let (doc, is_custom) = ThemeDocument::from_project(&project);
        let resolved = doc.resolve().unwrap_or_default();
        let audit = ContrastAudit::evaluate(&resolved);
        self.controls.sync_from(&doc, &resolved);

        let left_pane = self.build_left_pane(&project, &doc, is_custom);
        let center_stage = self.build_center_stage(&project, &doc, &resolved);
        let right_pane = self.build_right_pane(&doc, &resolved, &audit);

        let inner_split = split_view(center_stage, right_pane)
            .ratio(&self.inner_ratio)
            .min_first(360.0)
            .min_second(280.0)
            .max_second(420.0)
            .build();

        let outer_split = split_view(left_pane, inner_split)
            .ratio(&self.outer_ratio)
            .min_first(190.0)
            .max_first(290.0)
            .min_second(640.0)
            .build();

        View::new()
            .key("theme-workspace")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .child(outer_split)
    }

    // ── Left Pane: Active Theme & Built-in Bases ────────────────────────────

    fn build_left_pane(&self, project: &Project, doc: &ThemeDocument, is_custom: bool) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let body = theme.text_style(TextTier::Body);

        // Header bar
        #[cfg(not(target_arch = "wasm32"))]
        let header_children: Vec<View> = {
            let st = self.clone();
            vec![
                label("Theme")
                    .typography(theme.text_style(TextTier::Subheading))
                    .color(tc.text)
                    .build(),
                spacer().into(),
                widgets::button("Import\u{2026}")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || st.import_file()),
            ]
        };
        #[cfg(target_arch = "wasm32")]
        let header_children: Vec<View> = vec![
            label("Theme")
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build(),
            spacer().into(),
        ];
        let header = hstack(header_children)
            .align(AlignItems::Center)
            .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        let mut items: Vec<View> = Vec::new();

        // Active Theme Card
        let override_count = doc.override_count();
        let mut active_rows: Vec<View> = vec![
            label(if is_custom {
                "PROJECT CUSTOM THEME"
            } else {
                "ACTIVE BUILT-IN THEME"
            })
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        ];

        if is_custom {
            let st_name = self.clone();
            active_rows.push(
                text_input(&self.controls.theme_name)
                    .placeholder("Theme name")
                    .on_change(move |text| {
                        let trimmed = text.trim().to_string();
                        if !trimmed.is_empty() {
                            st_name.edit_doc(|d, _| d.name = trimmed);
                        }
                    })
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            );

            let fmt_label = match doc.format {
                ThemeFileFormat::Toml => "Format: TOML",
                ThemeFileFormat::Json => "Format: JSON",
            };
            let st_fmt = self.clone();
            let fmt_btn = widgets::button(fmt_label)
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click(move || {
                    st_fmt.edit_doc(|d, _| {
                        d.format = match d.format {
                            ThemeFileFormat::Toml => ThemeFileFormat::Json,
                            ThemeFileFormat::Json => ThemeFileFormat::Toml,
                        };
                    });
                });

            let meta_row = hstack([label(format!(
                "Base: {} \u{00B7} {} override{}",
                builtin_display_name(&doc.base),
                override_count,
                if override_count == 1 { "" } else { "s" }
            ))
            .typography(caption)
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))])
            .align(AlignItems::Center)
            .build();
            active_rows.push(meta_row);

            let mut action_btns: Vec<View> = vec![fmt_btn];
            if override_count > 0 {
                let st_reset = self.clone();
                action_btns.push(
                    widgets::button("Reset")
                        .variant(ButtonVariant::Secondary)
                        .build()
                        .on_click(move || st_reset.reset_overrides()),
                );
            }
            active_rows.push(
                hstack(action_btns)
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .build(),
            );
        } else {
            active_rows.push(
                label(&doc.name)
                    .typography(body)
                    .weight(FontWeight::SemiBold)
                    .color(tc.text)
                    .build(),
            );
            active_rows.push(
                label("Editing any control forks this base into your project.")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
            );
            let st_fork = self.clone();
            let fork_label = if project.custom_theme.is_some() {
                "Switch to Custom Theme"
            } else {
                "Fork to Custom Theme"
            };
            active_rows.push(
                widgets::button(fork_label)
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || st_fork.fork_active_to_custom()),
            );
        }

        items.push(
            View::new()
                .style(
                    Style::new()
                        .column()
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .margin(8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(active_rows),
        );

        // Built-in Bases Browser
        items.push(
            label("BUILT-IN BASES")
                .typography(caption)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
        );

        for &slug in BUILTIN_THEME_NAMES {
            let swatches = builtin_preview_swatches(slug);
            let is_active = if is_custom {
                doc.base == slug
            } else {
                base_name_to_app_theme(slug).as_ref() == Some(&project.app_theme)
            };

            let dots: Vec<View> = swatches
                .iter()
                .map(|&c| {
                    View::new().style(
                        Style::new()
                            .size(10.0, 10.0)
                            .corner_radius(Radius::Full)
                            .background(c)
                            .border(0.75, tc.border)
                            .flex_shrink(0.0),
                    )
                })
                .collect();

            let row_bg = if is_active {
                tc.selection
            } else {
                Color::TRANSPARENT
            };
            let title_color = if is_active {
                tc.text
            } else {
                tc.text_secondary
            };

            let st_pick = self.clone();
            let slug_owned = slug.to_string();
            let row = hstack([
                hstack(dots)
                    .gap(Space::Px(2.0))
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0)),
                label(builtin_display_name(slug))
                    .typography(body)
                    .weight(if is_active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .color(title_color)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .background(row_bg)
                    .corner_radius(Radius::Sm)
                    .cursor(CursorStyle::Pointer)
            })
            .hover_style(StyleOverride::new().background(if is_active {
                tc.selection
            } else {
                tc.hover_overlay
            }))
            .role(Role::Button)
            .label(format!("Select {} theme", builtin_display_name(slug)))
            .on_click(move || {
                if is_custom {
                    st_pick.edit_doc(|d, _| d.base = slug_owned.clone());
                } else {
                    st_pick.select_builtin(&slug_owned);
                }
            });

            items.push(
                View::new()
                    .style(Style::new().padding_edges(
                        Space::Px(1.0),
                        Space::Sm,
                        Space::Px(1.0),
                        Space::Sm,
                    ))
                    .child(row),
            );
        }

        let scroll = scroll_view(vstack(items).gap(Space::Px(0.0)).build())
            .controller(&self.left_scroll)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        vstack([header, divider().build(), scroll])
            .gap(Space::Px(0.0))
            .build()
            .key("theme-left-pane")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .background(tc.surface)
            })
    }

    // ── Center Stage: Specimen, Current Screen, & Live Source Drawer ────────

    fn build_center_stage(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);

        let active_stage = self.stage_mode.get();
        let show_source = self.show_source_drawer.get();

        let stage_pill = |title: &str, mode: ThemeStageMode| -> View {
            let on = active_stage == mode;
            let sig = self.stage_mode.clone();
            View::new()
                .style(
                    Style::new()
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .corner_radius(Radius::Sm)
                        .background(if on { tc.selection } else { Color::TRANSPARENT })
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if on {
                    tc.selection
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(title)
                        .typography(caption)
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("{title} preview"))
                .on_click(move || sig.set(mode))
        };

        let source_toggle = {
            let sig = self.show_source_drawer.clone();
            let fmt_tag = match doc.format {
                ThemeFileFormat::Toml => "</> TOML",
                ThemeFileFormat::Json => "</> JSON",
            };
            View::new()
                .style(
                    Style::new()
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .corner_radius(Radius::Sm)
                        .background(if show_source {
                            tc.selection
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(1.0, tc.border)
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label(fmt_tag)
                        .typography(caption)
                        .color(if show_source {
                            tc.text
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label("Toggle live theme source")
                .on_click(move || sig.set(!sig.get_untracked()))
        };

        let polarity_label = if ThemePolarity::from_background(resolved.colors.background).is_dark()
        {
            "Dark"
        } else {
            "Light"
        };

        let top_bar = hstack([
            stage_pill("Specimen", ThemeStageMode::Specimen),
            stage_pill("Current Screen", ThemeStageMode::CurrentScreen),
            spacer().into(),
            label(format!("{} \u{00B7} {}", doc.name, polarity_label))
                .typography(caption)
                .color(tc.text_secondary)
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
            source_toggle,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
        .build()
        .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let preview_theme = resolved.to_theme();
        let stage_body = match active_stage {
            ThemeStageMode::Specimen => self.build_specimen_stage(&preview_theme),
            ThemeStageMode::CurrentScreen => {
                let idx = self.active_screen.get();
                let backdrop = crate::canvas::render_screen_backdrop(project, idx);
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_height(0.0)
                            .padding(Space::Lg)
                            .background(tc.background)
                            .overflow(Overflow::Hidden),
                    )
                    .child(
                        View::new()
                            .style(
                                Style::new()
                                    .width_percent(100.0)
                                    .height_percent(100.0)
                                    .corner_radius(Radius::Lg)
                                    .border(1.0, tc.border)
                                    .overflow(Overflow::Hidden),
                            )
                            .child(backdrop),
                    )
            }
        };

        let mut stage_children = vec![top_bar, divider().build(), stage_body];

        if show_source {
            let source_text = doc.to_source().unwrap_or_else(|e| format!("# {e}"));
            let line_count = source_text.lines().count();
            let drawer_header = hstack([
                label(format!(
                    "LIVE {} ({} lines)",
                    doc.format.ext().to_uppercase(),
                    line_count
                ))
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
                spacer().into(),
                widgets::button("Copy")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click({
                        let st = self.clone();
                        move || st.copy_source()
                    }),
            ])
            .align(AlignItems::Center)
            .padding_edges(Space::Xs, Space::Md, Space::Xs, Space::Md)
            .build()
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

            let source_body = scroll_view(
                View::new()
                    .style(Style::new().width_percent(100.0).padding(Space::Sm))
                    .child(
                        label(source_text)
                            .typography(caption)
                            .color(tc.text)
                            .build(),
                    ),
            )
            .controller(&self.source_scroll)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(tc.background)
            });

            let drawer = vstack([drawer_header, divider().build(), source_body])
                .gap(Space::Px(0.0))
                .build()
                .key("theme-source-drawer")
                .with_style(|s| s.width_percent(100.0).height(190.0).flex_shrink(0.0));

            stage_children.push(divider().build());
            stage_children.push(drawer);
        }

        vstack(stage_children)
            .gap(Space::Px(0.0))
            .build()
            .key("theme-stage-area")
            .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0))
    }

    /// Builds the composed 4-zone stress-test Specimen rendered directly through
    /// `preview` (never the builder's ambient chrome theme).
    fn build_specimen_stage(&self, preview: &dyn Theme) -> View {
        let pc = preview.colors();
        let caption = preview.text_style(TextTier::Caption);
        let body = preview.text_style(TextTier::Body);
        let subhead = preview.text_style(TextTier::Subheading);

        // ── Zone A: Nested Elevation Stack ──────────────────────────────────
        let nav_rows = ["Overview", "Deployments", "Metrics", "Settings"];
        let sel_bg = preview.list().selected_background.unwrap_or(pc.primary);
        let sel_fg = preview
            .list()
            .selected_text
            .unwrap_or_else(|| best_ink(sel_bg));
        let sidebar_items: Vec<View> = nav_rows
            .iter()
            .enumerate()
            .map(|(i, title)| {
                let active = i == 0;
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                            .corner_radius(Radius::Px(preview.list().item_radius))
                            .background(if active { sel_bg } else { Color::TRANSPARENT }),
                    )
                    .child(
                        label(*title)
                            .typography(caption)
                            .color(if active { sel_fg } else { pc.text_secondary })
                            .weight(if active {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Normal
                            })
                            .build(),
                    )
            })
            .collect();

        let mini_sidebar = View::new()
            .style(
                Style::new()
                    .width(126.0)
                    .flex_shrink(0.0)
                    .column()
                    .gap(Space::Px(2.0))
                    .padding(Space::Xs)
                    .background(pc.surface)
                    .border(1.0, pc.border)
                    .corner_radius(Radius::Px(preview.panel().corner_radius)),
            )
            .children(sidebar_items);

        let elevated_menu = View::new()
            .style(
                Style::new()
                    .width(180.0)
                    .flex_shrink(0.0)
                    .column()
                    .gap(Space::Px(2.0))
                    .padding(Space::Xs)
                    .background(preview.menu().background.unwrap_or(pc.surface_elevated))
                    .border(
                        preview.menu().border_width.max(1.0),
                        preview.menu().border_color.unwrap_or(pc.border),
                    )
                    .corner_radius(Radius::Px(preview.menu().corner_radius))
                    .box_shadow(vec![Shadow {
                        offset: [0.0, 4.0],
                        blur: 12.0,
                        spread: 0.0,
                        color: preview.menu().shadow_color,
                        inset: false,
                    }]),
            )
            .children(vec![
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                            .corner_radius(Radius::Px(preview.menu().item_radius))
                            .background(preview.menu().selected_background.unwrap_or(pc.primary)),
                    )
                    .child(
                        hstack([
                            label("Deploy Release")
                                .typography(caption)
                                .color(
                                    preview
                                        .menu()
                                        .selected_text
                                        .unwrap_or_else(|| best_ink(pc.primary)),
                                )
                                .build(),
                            spacer().into(),
                            label("\u{2318}D")
                                .typography(caption)
                                .color(
                                    preview
                                        .menu()
                                        .selected_shortcut_color
                                        .unwrap_or_else(|| best_ink(pc.primary).with_alpha(0.75)),
                                )
                                .build(),
                        ])
                        .align(AlignItems::Center)
                        .build(),
                    ),
                View::new()
                    .style(Style::new().width_percent(100.0).padding_edges(
                        Space::Xs,
                        Space::Sm,
                        Space::Xs,
                        Space::Sm,
                    ))
                    .child(
                        hstack([
                            label("Inspect Logs")
                                .typography(caption)
                                .color(pc.text)
                                .build(),
                            spacer().into(),
                            label("\u{2318}L")
                                .typography(caption)
                                .color(preview.menu().shortcut_color.unwrap_or(pc.text_secondary))
                                .build(),
                        ])
                        .align(AlignItems::Center)
                        .build(),
                    ),
                View::new().style(
                    Style::new()
                        .width_percent(100.0)
                        .height(1.0)
                        .background(preview.menu().separator_color.unwrap_or(pc.divider)),
                ),
                View::new()
                    .style(Style::new().width_percent(100.0).padding_edges(
                        Space::Xs,
                        Space::Sm,
                        Space::Xs,
                        Space::Sm,
                    ))
                    .child(
                        label("Rollback\u{2026}")
                            .typography(caption)
                            .color(pc.error)
                            .build(),
                    ),
            ]);

        let card_content = vstack([
            hstack([
                label("Production Cluster")
                    .typography(subhead)
                    .color(pc.text)
                    .build(),
                spacer().into(),
                badge("Healthy")
                    .variant(BadgeVariant::Success)
                    .theme(preview)
                    .build(),
            ])
            .align(AlignItems::Center)
            .build(),
            label("Surface card over root background with an elevated menu layer beside it.")
                .typography(caption)
                .color(pc.text_secondary)
                .build(),
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height(1.0)
                    .background(pc.divider),
            ),
            hstack([
                widgets::button("Deploy")
                    .variant(ButtonVariant::Primary)
                    .theme(preview)
                    .build(),
                widgets::button("Preview")
                    .variant(ButtonVariant::Secondary)
                    .theme(preview)
                    .build(),
                widgets::button("Delete")
                    .variant(ButtonVariant::Danger)
                    .theme(preview)
                    .build(),
            ])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build(),
        ])
        .gap(Space::Sm)
        .build();

        let main_card = panel()
            .theme(preview)
            .build(vec![card_content])
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let zone_a = specimen_section(
            preview,
            "ELEVATION STACK \u{00B7} BACKGROUND \u{2192} SURFACE \u{2192} ELEVATED",
            hstack([mini_sidebar, main_card, elevated_menu])
                .gap(Space::Md)
                .align(AlignItems::Start)
                .build(),
        );

        // ── Zone B: Pinned Interaction State Strip ──────────────────────────
        let btn_t = preview.button();
        let prim_bg = btn_t.primary_background.unwrap_or(pc.primary);
        let prim_hover = btn_t.primary_hover.unwrap_or(prim_bg);
        let prim_press = btn_t.primary_pressed.unwrap_or(prim_bg);
        let prim_fg = btn_t.primary_text.unwrap_or_else(|| best_ink(prim_bg));
        let dis_bg = btn_t.disabled_background.unwrap_or(pc.disabled);
        let dis_fg = btn_t.disabled_text.unwrap_or(pc.text_tertiary);
        let focus_c = preview.focus_ring().color;
        let focus_w = preview.focus_ring().width.max(1.5);
        let btn_r = Radius::Px(btn_t.corner_radius);

        let state_btn = |state_lbl: &str,
                         bg: Color,
                         fg: Color,
                         border: Option<(f32, Color)>,
                         ring: Option<Color>|
         -> View {
            let mut pill = Style::new()
                .height(btn_t.height)
                .padding_edges(Space::Px(0.0), Space::Md, Space::Px(0.0), Space::Md)
                .center()
                .background(bg)
                .corner_radius(btn_r);
            if let Some((w, bc)) = border {
                pill = pill.border(w, bc);
            }
            if let Some(rc) = ring {
                pill = pill.box_shadow(vec![Shadow {
                    offset: [0.0, 0.0],
                    blur: 0.0,
                    spread: focus_w,
                    color: rc,
                    inset: false,
                }]);
            }
            vstack([
                label(state_lbl)
                    .typography(caption)
                    .color(pc.text_tertiary)
                    .build(),
                View::new().style(pill).child(
                    label("Action")
                        .typography(body)
                        .weight(FontWeight::Medium)
                        .color(fg)
                        .build(),
                ),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        };

        let state_strip = hstack([
            state_btn("Idle", prim_bg, prim_fg, None, None),
            state_btn("Hover", prim_hover, prim_fg, None, None),
            state_btn("Pressed", prim_press, prim_fg, None, None),
            state_btn("Focused", prim_bg, prim_fg, None, Some(focus_c)),
            state_btn("Disabled", dis_bg, dis_fg, Some((1.0, pc.border)), None),
        ])
        .gap(Space::Md)
        .align(AlignItems::Center)
        .build();

        let zone_b = specimen_section(
            preview,
            "PINNED STATES \u{00B7} IDLE / HOVER / PRESSED / FOCUSED / DISABLED",
            panel()
                .theme(preview)
                .build(vec![state_strip])
                .with_style(|s| s.width_percent(100.0)),
        );

        // ── Zone C: Dense Form, Data & Feedback Cluster ─────────────────────
        let form_controls = vstack([
            tabs(&["General", "Access", "Tokens"], &self.controls.spec_tab)
                .theme(preview)
                .build(),
            hstack([
                text_input(&self.controls.spec_input)
                    .placeholder("Search or filter\u{2026}")
                    .theme(preview)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                checkbox(self.controls.spec_checked.get(), "Auto-sync")
                    .theme(preview)
                    .build()
                    .on_click({
                        let sig = self.controls.spec_checked.clone();
                        move || sig.set(!sig.get_untracked())
                    }),
                toggle(&self.controls.spec_toggle_on, "Live")
                    .theme(preview)
                    .build(),
                toggle(&self.controls.spec_toggle_off, "Muted")
                    .theme(preview)
                    .build(),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build(),
            hstack([
                slider(&self.controls.spec_slider)
                    .range(0.0, 1.0)
                    .theme(preview)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                progress_bar(self.controls.spec_slider.get())
                    .theme(preview)
                    .build()
                    .with_style(|s| s.width(120.0)),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build(),
            hstack([
                badge("Default")
                    .variant(BadgeVariant::Default)
                    .theme(preview)
                    .build(),
                badge("Info")
                    .variant(BadgeVariant::Info)
                    .theme(preview)
                    .build(),
                badge("Success")
                    .variant(BadgeVariant::Success)
                    .theme(preview)
                    .build(),
                badge("Warning")
                    .variant(BadgeVariant::Warning)
                    .theme(preview)
                    .build(),
                badge("Error")
                    .variant(BadgeVariant::Error)
                    .theme(preview)
                    .build(),
                spacer().into(),
                chip("Selected").selected(true).theme(preview).build(),
                chip("Filter").selected(false).theme(preview).build(),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build(),
        ])
        .gap(Space::Sm)
        .build();

        // Compact striped data table + semantic banners
        let table_header_bg = preview.table().header_background.unwrap_or(pc.surface);
        let table_header_fg = preview
            .table()
            .header_text_color
            .unwrap_or(pc.text_secondary);
        let stripe_bg = preview.table().stripe_color.unwrap_or(pc.row_stripe);
        let table_border = preview.table().border_color.unwrap_or(pc.divider);

        let table_row = |col1: &str, col2: &str, col3: &str, bg: Color, fg: Color, bold: bool| {
            hstack([
                label(col1)
                    .typography(caption)
                    .weight(if bold {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .color(fg)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                label(col2)
                    .typography(caption)
                    .color(fg)
                    .build()
                    .with_style(|s| s.width(88.0)),
                label(col3)
                    .typography(caption)
                    .color(fg)
                    .build()
                    .with_style(|s| s.width(64.0)),
            ])
            .align(AlignItems::Center)
            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
            .build()
            .with_style(move |s| s.width_percent(100.0).background(bg))
        };

        let mini_table = View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .column()
                    .border(1.0, table_border)
                    .corner_radius(Radius::Px(preview.radii().md))
                    .overflow(Overflow::Hidden),
            )
            .children(vec![
                table_row(
                    "Token",
                    "Role",
                    "Ratio",
                    table_header_bg,
                    table_header_fg,
                    true,
                ),
                table_row(
                    "surface",
                    "Card backing",
                    "14.2:1",
                    Color::TRANSPARENT,
                    pc.text,
                    false,
                ),
                table_row("primary", "Selected row", "6.1:1", sel_bg, sel_fg, true),
                table_row(
                    "row_stripe",
                    "Zebra stripe",
                    "13.8:1",
                    stripe_bg,
                    pc.text,
                    false,
                ),
            ]);

        let status_pill = |title: &str, bg: Color| -> View {
            View::new()
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .background(bg)
                        .corner_radius(Radius::Px(preview.toast().corner_radius)),
                )
                .child(
                    label(title)
                        .typography(caption)
                        .weight(FontWeight::Medium)
                        .color(best_ink(bg))
                        .build(),
                )
        };

        let toast_strip = hstack([
            status_pill("Accent", pc.primary),
            status_pill("Success", pc.success),
            status_pill("Warning", pc.warning),
            status_pill("Error", pc.error),
        ])
        .gap(Space::Sm)
        .build();

        let zone_c = specimen_section(
            preview,
            "FORM CONTROLS, DATA TABLE & SEMANTIC FEEDBACK",
            panel()
                .theme(preview)
                .build(vec![
                    vstack([form_controls, mini_table, toast_strip])
                        .gap(Space::Md)
                        .build(),
                ])
                .with_style(|s| s.width_percent(100.0)),
        );

        // ── Zone D: Typography & Geometry Ruler ─────────────────────────────
        let type_tiers = [
            ("Display", TextTier::Display),
            ("Title", TextTier::Title),
            ("Heading", TextTier::Heading),
            ("Body", TextTier::Body),
            ("Caption", TextTier::Caption),
            ("Footnote", TextTier::Footnote),
        ];
        let type_rows: Vec<View> = type_tiers
            .iter()
            .map(|(name, tier)| {
                let metrics = preview.text_style(*tier);
                hstack([
                    label(format!("{name} ({:.0}px)", metrics.size))
                        .typography(caption)
                        .color(pc.text_tertiary)
                        .build()
                        .with_style(|s| s.width(108.0).flex_shrink(0.0)),
                    label("The quick brown fox jumps cleanly")
                        .typography(metrics)
                        .color(pc.text)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
            })
            .collect();

        let r = preview.radii();
        let radius_chips: Vec<View> = [("sm", r.sm), ("md", r.md), ("lg", r.lg), ("xl", r.xl)]
            .iter()
            .map(|(lbl, val)| {
                vstack([
                    View::new().style(
                        Style::new()
                            .size(34.0, 26.0)
                            .background(pc.surface_elevated)
                            .border(1.5, pc.primary)
                            .corner_radius(Radius::Px(*val)),
                    ),
                    label(format!("{lbl} {val:.0}"))
                        .typography(caption)
                        .color(pc.text_secondary)
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .align(AlignItems::Center)
                .build()
            })
            .collect();

        let sp = preview.spacing();
        let space_bars: Vec<View> = [
            ("xs", sp.xs),
            ("sm", sp.sm),
            ("md", sp.md),
            ("lg", sp.lg),
            ("xl", sp.xl),
        ]
        .iter()
        .map(|(lbl, val)| {
            hstack([
                label(format!("{lbl} {val:.0}px"))
                    .typography(caption)
                    .color(pc.text_secondary)
                    .build()
                    .with_style(|s| s.width(56.0)),
                View::new().style(
                    Style::new()
                        .height(8.0)
                        .width((*val * 2.5).clamp(4.0, 100.0))
                        .background(pc.primary.with_alpha(0.75))
                        .corner_radius(Radius::Sm),
                ),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        })
        .collect();

        let zone_d = specimen_section(
            preview,
            "TYPOGRAPHY RAMP & GEOMETRY RULER",
            panel()
                .theme(preview)
                .build(vec![
                    vstack([
                        vstack(type_rows).gap(Space::Xs).build(),
                        View::new().style(
                            Style::new()
                                .width_percent(100.0)
                                .height(1.0)
                                .background(pc.divider),
                        ),
                        hstack([
                            hstack(radius_chips).gap(Space::Md).build(),
                            spacer().into(),
                            vstack(space_bars).gap(Space::Px(3.0)).build(),
                        ])
                        .align(AlignItems::Center)
                        .build(),
                    ])
                    .gap(Space::Sm)
                    .build(),
                ])
                .with_style(|s| s.width_percent(100.0)),
        );

        let content = vstack([zone_a, zone_b, zone_c, zone_d])
            .gap(Space::Lg)
            .padding(Space::Lg)
            .build()
            .with_style(move |s| s.width_percent(100.0).background(pc.background));

        scroll_view(content)
            .controller(&self.stage_scroll)
            .build()
            .key("theme-specimen-scroll")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(pc.background)
            })
    }

    // ── Right Pane: Contrast Header + DNA / Tokens + Footer ─────────────────

    fn build_right_pane(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let contrast_header = self.build_contrast_header(audit);

        let tab_bar = tabs(&["DNA", "Tokens"], &self.right_tab)
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        let active_tab = self.right_tab.get();
        let body = match active_tab {
            0 => self.build_dna_tab(doc, resolved),
            _ => self.build_tokens_tab(doc, resolved),
        };

        let scroll = scroll_view(body)
            .controller(&self.right_scroll)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        // Sticky footer: Copy + Export
        let copy_label = match doc.format {
            ThemeFileFormat::Toml => "Copy TOML",
            ThemeFileFormat::Json => "Copy JSON",
        };
        let copy_btn = widgets::button(copy_label)
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let st = self.clone();
                move || st.copy_source()
            })
            .with_style(|s| s.flex_grow(1.0));
        #[cfg(not(target_arch = "wasm32"))]
        let footer_btns = vec![
            copy_btn,
            widgets::button("Export\u{2026}")
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click({
                    let st = self.clone();
                    move || st.export_file()
                }),
        ];
        #[cfg(target_arch = "wasm32")]
        let footer_btns = vec![copy_btn];
        let footer = hstack(footer_btns)
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
            .build()
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let _ = caption;
        vstack([
            contrast_header,
            divider().build(),
            tab_bar,
            divider().build(),
            scroll,
            divider().build(),
            footer,
        ])
        .gap(Space::Px(0.0))
        .build()
        .key("theme-right-pane")
        .with_style(move |s| {
            s.width_percent(100.0)
                .height_percent(100.0)
                .min_height(0.0)
                .background(tc.surface)
        })
    }

    fn build_contrast_header(&self, audit: &ContrastAudit) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let expanded = self.contrast_expanded.get();

        let passing = audit.passing_count();
        let total = audit.total_count();
        let all_ok = audit.all_pass();
        let dot_color = if all_ok { tc.success } else { tc.warning };
        let summary_text = if all_ok {
            format!("Contrast {passing}/{total} AA \u{2713}")
        } else {
            let fails = total - passing;
            format!(
                "Contrast {passing}/{total} \u{00B7} {fails} warning{}",
                if fails == 1 { "" } else { "s" }
            )
        };

        let header_row = hstack([
            View::new().style(
                Style::new()
                    .size(8.0, 8.0)
                    .corner_radius(Radius::Full)
                    .background(dot_color)
                    .flex_shrink(0.0),
            ),
            label(summary_text)
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(tc.text)
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            label(if expanded { "\u{25B4}" } else { "\u{25BE}" })
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).cursor(CursorStyle::Pointer))
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .role(Role::Button)
        .label("Toggle contrast health report")
        .on_click({
            let sig = self.contrast_expanded.clone();
            move || sig.set(!sig.get_untracked())
        });

        if !expanded {
            return View::new()
                .style(Style::new().width_percent(100.0).flex_shrink(0.0))
                .child(header_row);
        }

        let mut rows: Vec<View> = vec![header_row];
        for (idx, check) in audit.checks.iter().enumerate() {
            let chip_view = View::new()
                .style(
                    Style::new()
                        .size(22.0, 16.0)
                        .center()
                        .background(check.bg)
                        .border(0.75, tc.border)
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0),
                )
                .child(label("Aa").typography(caption).color(check.fg).build());

            let ratio_color = if check.passes { tc.success } else { tc.error };
            let mut row_items = vec![
                chip_view,
                label(check.label)
                    .typography(caption)
                    .color(tc.text)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                label(format!("{:.1}:1 {}", check.ratio, check.grade.label()))
                    .typography(caption)
                    .color(ratio_color)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0)),
            ];

            if !check.passes {
                let st_fix = self.clone();
                let audit_clone = audit.clone();
                row_items.push(
                    widgets::button("Fix")
                        .variant(ButtonVariant::Secondary)
                        .build()
                        .on_click(move || {
                            st_fix.edit_doc(|doc, _| {
                                audit_clone.auto_fix(doc, idx);
                            });
                        }),
                );
            }

            rows.push(
                hstack(row_items)
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .padding_edges(Space::Px(2.0), Space::Md, Space::Px(2.0), Space::Md)
                    .build(),
            );
        }

        vstack(rows)
            .gap(Space::Px(2.0))
            .padding_edges(Space::Px(0.0), Space::Px(0.0), Space::Sm, Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
    }

    // ── Right Pane Tab 1: DNA (Macro Perceptual Controls) ───────────────────

    fn build_dna_tab(&self, _doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let mut sections: Vec<View> = Vec::new();

        // 1. Polarity & Neutrals
        let st_pol = self.clone();
        let accent_hue = Oklch::from_color(resolved.colors.primary).h;
        sections.push(
            disclosure_group("Polarity & Neutrals", &self.sec_polarity, move || {
                st_pol.build_polarity_controls(accent_hue)
            })
            .build(),
        );

        // 2. Accent & Semantics
        let st_acc = self.clone();
        sections.push(
            disclosure_group("Accent & Semantics", &self.sec_accent, move || {
                st_acc.build_accent_controls()
            })
            .build(),
        );

        // 3. Geometry
        let st_geo = self.clone();
        sections.push(
            disclosure_group("Geometry", &self.sec_geometry, move || {
                st_geo.build_geometry_controls()
            })
            .build(),
        );

        // 4. Rhythm & Typography
        let st_rhy = self.clone();
        sections.push(
            disclosure_group("Rhythm & Typography", &self.sec_rhythm, move || {
                st_rhy.build_rhythm_controls()
            })
            .build(),
        );

        // 5. Tactile & Motion
        let st_tac = self.clone();
        sections.push(
            disclosure_group("Tactile & Motion", &self.sec_tactile, move || {
                st_tac.build_tactile_controls()
            })
            .build(),
        );

        vstack(sections)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_polarity_controls(&self, accent_hue: f32) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let dark_toggle = toggle_row("Dark mode", &self.controls.is_dark, {
            let st = self.clone();
            move |dark| {
                st.edit_doc(|doc, res| {
                    let seed = doc.ensure_seed(res);
                    seed.polarity = if dark {
                        ThemePolarity::Dark
                    } else {
                        ThemePolarity::Light
                    };
                });
            }
        });

        let preset_btn = |lbl: &str, hue: f32, chroma: f32| -> View {
            let st = self.clone();
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click(move || {
                    st.edit_doc(|doc, res| {
                        let seed = doc.ensure_seed(res);
                        seed.neutral_hue = hue;
                        seed.neutral_chroma = chroma;
                    });
                })
        };

        let presets = vstack([
            label("Neutral temperature")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            hstack([
                preset_btn("Pure", 0.0, 0.0),
                preset_btn("Cool", 250.0, 0.015),
                preset_btn("Warm", 55.0, 0.014),
                preset_btn("Accent", accent_hue, 0.016),
            ])
            .gap(Space::Xs)
            .build(),
        ])
        .gap(Space::Xs)
        .build();

        let hue_row = slider_num_row(
            "Neutral Hue (\u{00B0})",
            &self.controls.neutral_hue,
            0.0,
            360.0,
            5.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).neutral_hue = v;
                    });
                }
            },
        );

        let chroma_row = slider_num_row(
            "Neutral Chroma",
            &self.controls.neutral_chroma,
            0.0,
            0.04,
            0.001,
            3,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).neutral_chroma = v;
                    });
                }
            },
        );

        let depth_row = slider_num_row(
            "Surface Depth",
            &self.controls.surface_contrast,
            0.5,
            2.0,
            0.05,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).surface_contrast = v;
                    });
                }
            },
        );

        vstack([dark_toggle, presets, hue_row, chroma_row, depth_row])
            .gap(Space::Sm)
            .build()
    }

    fn build_accent_controls(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let accent_row = swatch_row("Primary Accent", &self.controls.swatch_accent, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).accent = c;
                    doc.clear_color_override(ThemeColorRole::Primary);
                });
            }
        });

        let quick_accents: [(&str, Color); 7] = [
            ("Blue", Color::hex(0x0A84FF)),
            ("Indigo", Color::hex(0x6366F1)),
            ("Violet", Color::hex(0x8B5CF6)),
            ("Coral", Color::hex(0xE06C75)),
            ("Amber", Color::hex(0xF1CF88)),
            ("Emerald", Color::hex(0x10B981)),
            ("Teal", Color::hex(0x14B8A6)),
        ];
        let dots: Vec<View> = quick_accents
            .iter()
            .map(|(name, color)| {
                let c = *color;
                let st = self.clone();
                View::new()
                    .style(
                        Style::new()
                            .size(18.0, 18.0)
                            .corner_radius(Radius::Full)
                            .background(c)
                            .border(1.0, tc.border)
                            .cursor(CursorStyle::Pointer),
                    )
                    .role(Role::Button)
                    .label(format!("Set accent to {name}"))
                    .on_click(move || {
                        st.edit_doc(|doc, res| {
                            doc.ensure_seed(res).accent = c;
                            doc.clear_color_override(ThemeColorRole::Primary);
                        });
                    })
            })
            .collect();

        let auto_harm = toggle_row("Auto-harmonize semantics", &self.controls.auto_harmonize, {
            let st = self.clone();
            move |auto_on| {
                st.edit_doc(|doc, res| {
                    let seed = doc.ensure_seed(res);
                    if auto_on {
                        seed.success = None;
                        seed.warning = None;
                        seed.error = None;
                        doc.clear_color_override(ThemeColorRole::Success);
                        doc.clear_color_override(ThemeColorRole::Warning);
                        doc.clear_color_override(ThemeColorRole::Error);
                    } else {
                        seed.success = Some(res.colors.success);
                        seed.warning = Some(res.colors.warning);
                        seed.error = Some(res.colors.error);
                    }
                });
            }
        });

        let succ_row = swatch_row("Success", &self.controls.swatch_success, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).success = Some(c);
                    doc.clear_color_override(ThemeColorRole::Success);
                });
            }
        });

        let warn_row = swatch_row("Warning", &self.controls.swatch_warning, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).warning = Some(c);
                    doc.clear_color_override(ThemeColorRole::Warning);
                });
            }
        });

        let err_row = swatch_row("Error", &self.controls.swatch_error, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).error = Some(c);
                    doc.clear_color_override(ThemeColorRole::Error);
                });
            }
        });

        vstack([
            accent_row,
            hstack([
                label("Swatches")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
                spacer().into(),
                hstack(dots).gap(Space::Xs).build(),
            ])
            .align(AlignItems::Center)
            .build(),
            auto_harm,
            succ_row,
            warn_row,
            err_row,
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_geometry_controls(&self) -> View {
        let shape_row = select_row(
            "Control Shape",
            &["Rounded", "Pill", "Sharp", "Squircle"],
            &self.controls.control_shape_idx,
            &self.controls.control_shape_open,
            {
                let st = self.clone();
                move |idx| {
                    let shape = idx_to_control_shape(idx);
                    if let Ok(val) = serde_json::to_value(shape) {
                        st.edit_doc(|doc, _| doc.set_top_field("control_shape", val));
                    }
                }
            },
        );

        let radius_row = slider_num_row(
            "Corner Radius Scale",
            &self.controls.radius_scale,
            0.0,
            2.5,
            0.05,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).radius_scale = v;
                    });
                }
            },
        );

        vstack([shape_row, radius_row]).gap(Space::Sm).build()
    }

    fn build_rhythm_controls(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let font_block = vstack([
            label("Font Family (empty = Inter)")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            text_input(&self.controls.font_family)
                .placeholder("System (Inter)")
                .on_change({
                    let st = self.clone();
                    move |text| {
                        let trimmed = text.trim().to_string();
                        st.edit_doc(|doc, _| {
                            doc.font_family = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            };
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build();

        let density_row = select_row(
            "Density",
            &["Compact", "Standard", "Comfortable"],
            &self.controls.density_idx,
            &self.controls.density_open,
            {
                let st = self.clone();
                move |idx| {
                    let density = idx_to_density(idx);
                    if let Ok(val) = serde_json::to_value(density) {
                        st.edit_doc(|doc, _| doc.set_top_field("density", val));
                    }
                }
            },
        );

        let spacing_row = slider_num_row(
            "Spacing Scale",
            &self.controls.spacing_scale,
            0.75,
            1.5,
            0.02,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).spacing_scale = v;
                    });
                }
            },
        );

        let type_row = slider_num_row(
            "Type Scale",
            &self.controls.type_scale_factor,
            0.8,
            1.35,
            0.02,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).type_scale_factor = v;
                    });
                }
            },
        );

        vstack([font_block, density_row, spacing_row, type_row])
            .gap(Space::Sm)
            .build()
    }

    fn build_tactile_controls(&self) -> View {
        let elev_row = select_row(
            "Elevation",
            &["Shadow", "Tonal", "Blur", "Flat"],
            &self.controls.elevation_idx,
            &self.controls.elevation_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_elevation(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("elevation_style", val));
                    }
                }
            },
        );

        let feedback_row = select_row(
            "Interaction Feedback",
            &["Tint", "Scale", "None"],
            &self.controls.feedback_idx,
            &self.controls.feedback_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_feedback(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("interaction_feedback", val));
                    }
                }
            },
        );

        let sep_row = select_row(
            "Separator Style",
            &["Full", "Inset", "None"],
            &self.controls.separator_idx,
            &self.controls.separator_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_separator(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("separator_style", val));
                    }
                }
            },
        );

        let field_row = select_row(
            "Text Field",
            &["Outlined", "Filled", "Underlined"],
            &self.controls.text_field_idx,
            &self.controls.text_field_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_text_field(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("text_field_variant", val));
                    }
                }
            },
        );

        let order_row = select_row(
            "Dialog Button Order",
            &["Primary Trailing", "Primary Leading"],
            &self.controls.button_order_idx,
            &self.controls.button_order_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_button_order(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("button_order", val));
                    }
                }
            },
        );

        let dur_row = slider_num_row(
            "Spring Duration (ms)",
            &self.controls.spring_duration,
            80.0,
            600.0,
            10.0,
            0,
            {
                let st = self.clone();
                move |ms| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_duration",
                            serde_json::json!(ms.round() as u64),
                        );
                    });
                }
            },
        );

        let bounce_row = slider_num_row(
            "Spring Bounce",
            &self.controls.spring_bounce,
            0.0,
            0.6,
            0.02,
            2,
            {
                let st = self.clone();
                move |b| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_bounce",
                            serde_json::json!(b),
                        );
                    });
                }
            },
        );

        let motion_preset = |lbl: &str, profile: MotionProfile| -> View {
            let st = self.clone();
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click(move || {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_duration",
                            serde_json::json!(profile.spring_duration.as_millis() as u64),
                        );
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_bounce",
                            serde_json::json!(profile.spring_bounce),
                        );
                    });
                })
        };

        let motion_presets = hstack([
            motion_preset(
                "Crisp",
                MotionProfile {
                    spring_duration: Duration::from_millis(160),
                    spring_bounce: 0.05,
                },
            ),
            motion_preset("Balanced", MotionProfile::default()),
            motion_preset(
                "Fluid",
                MotionProfile {
                    spring_duration: Duration::from_millis(360),
                    spring_bounce: 0.25,
                },
            ),
        ])
        .gap(Space::Xs)
        .build();

        vstack([
            elev_row,
            feedback_row,
            sep_row,
            field_row,
            order_row,
            dur_row,
            bounce_row,
            motion_presets,
        ])
        .gap(Space::Sm)
        .build()
    }

    // ── Right Pane Tab 2: Semantic Tokens & Scales ──────────────────────────

    fn build_tokens_tab(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let doc_surf = doc.clone();
        let res_surf = resolved.clone();
        let st_surf = self.clone();

        let doc_int = doc.clone();
        let res_int = resolved.clone();
        let st_int = self.clone();

        let st_sc = self.clone();
        let st_ft = self.clone();

        vstack([
            disclosure_group(
                "Surface & Ink Matrix",
                &self.sec_surface_matrix,
                move || st_surf.build_surface_matrix(&doc_surf, &res_surf),
            )
            .build(),
            disclosure_group("Interactive & Semantic", &self.sec_interactive, move || {
                st_int.build_interactive_tokens(&doc_int, &res_int)
            })
            .build(),
            disclosure_group("Radii & Spacing Scales", &self.sec_scales, move || {
                st_sc.build_scale_tokens()
            })
            .build(),
            disclosure_group("Focus Ring & Timing", &self.sec_focus_timing, move || {
                st_ft.build_focus_timing_tokens()
            })
            .build(),
        ])
        .gap(Space::Sm)
        .padding(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0))
    }

    fn build_surface_matrix(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);
        let c = &resolved.colors;

        // Visual layered preview card showing inks directly on each surface
        let surface_card = |title: &str, bg: Color| -> View {
            let r_pri = contrast_ratio(c.text, bg);
            let r_sec = contrast_ratio(c.text_secondary, bg);
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Px(2.0))
                        .padding(Space::Sm)
                        .background(bg)
                        .border(1.0, c.border)
                        .corner_radius(Radius::Md),
                )
                .children(vec![
                    hstack([
                        label(title)
                            .typography(caption)
                            .weight(FontWeight::SemiBold)
                            .color(c.text)
                            .build(),
                        spacer().into(),
                        label(format!("{r_pri:.1}:1"))
                            .typography(caption)
                            .color(c.text)
                            .build(),
                    ])
                    .align(AlignItems::Center)
                    .build(),
                    hstack([
                        label("Secondary text")
                            .typography(caption)
                            .color(c.text_secondary)
                            .build(),
                        spacer().into(),
                        label(format!("{r_sec:.1}:1"))
                            .typography(caption)
                            .color(c.text_secondary)
                            .build(),
                    ])
                    .align(AlignItems::Center)
                    .build(),
                    View::new().style(
                        Style::new()
                            .width_percent(100.0)
                            .height(1.0)
                            .background(c.divider),
                    ),
                ])
        };

        let matrix = vstack([
            surface_card("Background", c.background),
            surface_card("Surface", c.surface),
            surface_card("Elevated Surface", c.surface_elevated),
        ])
        .gap(Space::Xs)
        .build();

        let roles = [
            ThemeColorRole::Background,
            ThemeColorRole::Surface,
            ThemeColorRole::SurfaceElevated,
            ThemeColorRole::Text,
            ThemeColorRole::TextSecondary,
            ThemeColorRole::TextTertiary,
            ThemeColorRole::Border,
            ThemeColorRole::Divider,
        ];
        let mut rows = vec![matrix];
        for role in roles {
            rows.push(self.build_role_token_row(doc, resolved, role));
        }
        let _ = tc;
        vstack(rows).gap(Space::Xs).build()
    }

    fn build_interactive_tokens(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let roles = [
            ThemeColorRole::Primary,
            ThemeColorRole::Secondary,
            ThemeColorRole::Success,
            ThemeColorRole::Warning,
            ThemeColorRole::Error,
            ThemeColorRole::FocusRing,
            ThemeColorRole::Selection,
            ThemeColorRole::HoverOverlay,
            ThemeColorRole::PressOverlay,
            ThemeColorRole::Disabled,
            ThemeColorRole::RowStripe,
        ];
        let rows: Vec<View> = roles
            .into_iter()
            .map(|r| self.build_role_token_row(doc, resolved, r))
            .collect();
        vstack(rows).gap(Space::Xs).build()
    }

    fn build_role_token_row(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        role: ThemeColorRole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);
        let body = chrome.text_style(TextTier::Body);

        let role_idx = ThemeColorRole::ALL
            .iter()
            .position(|&r| r == role)
            .unwrap_or(0);
        let overridden = doc.has_color_override(role);
        let consumers = ThemeConfig::role_consumers(role).len();
        let hex = format_color_hex(role.get(&resolved.colors));

        let subtitle = if consumers > 0 {
            format!("{hex} \u{00B7} {consumers} slots")
        } else {
            hex
        };

        let mut left_title = vec![
            label(role.label())
                .typography(body)
                .color(tc.text)
                .truncate()
                .build(),
        ];
        if overridden {
            left_title.push(
                View::new().style(
                    Style::new()
                        .size(6.0, 6.0)
                        .corner_radius(Radius::Full)
                        .background(tc.primary)
                        .flex_shrink(0.0),
                ),
            );
        }

        let label_col = vstack([
            hstack(left_title)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            label(subtitle)
                .typography(caption)
                .color(tc.text_tertiary)
                .build(),
        ])
        .gap(Space::Px(0.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let swatch = color_swatch(&self.controls.role_swatches[role_idx])
            .label(role.label())
            .on_change({
                let st = self.clone();
                move |color| {
                    st.edit_doc(|d, _| d.set_color_override(role, color));
                }
            })
            .build();

        let mut items = vec![label_col, swatch];
        if overridden {
            let st_rst = self.clone();
            items.push(
                widgets::button("\u{21BA}")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
                        st_rst.edit_doc(|d, _| d.clear_color_override(role));
                    }),
            );
        }

        hstack(items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
    }

    fn build_scale_tokens(&self) -> View {
        let num_field = |title: &str,
                         section: &'static str,
                         field: &'static str,
                         state: &NumberInputState,
                         max: f32| {
            slider_num_row(title, state, 0.0, max, 1.0, 0, {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(section, field, serde_json::json!(v));
                    });
                }
            })
        };

        vstack([
            num_field("Radius SM", "radii", "sm", &self.controls.radius_sm, 24.0),
            num_field("Radius MD", "radii", "md", &self.controls.radius_md, 32.0),
            num_field("Radius LG", "radii", "lg", &self.controls.radius_lg, 40.0),
            num_field("Radius XL", "radii", "xl", &self.controls.radius_xl, 48.0),
            divider().build(),
            num_field("Space XS", "spacing", "xs", &self.controls.space_xs, 16.0),
            num_field("Space SM", "spacing", "sm", &self.controls.space_sm, 24.0),
            num_field("Space MD", "spacing", "md", &self.controls.space_md, 32.0),
            num_field("Space LG", "spacing", "lg", &self.controls.space_lg, 48.0),
            num_field("Space XL", "spacing", "xl", &self.controls.space_xl, 64.0),
            num_field(
                "Space XXL",
                "spacing",
                "xxl",
                &self.controls.space_xxl,
                80.0,
            ),
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_focus_timing_tokens(&self) -> View {
        let fw = slider_num_row(
            "Focus Ring Width",
            &self.controls.focus_width,
            1.0,
            5.0,
            0.5,
            1,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("focus_ring", "width", serde_json::json!(v));
                    });
                }
            },
        );
        let fo = slider_num_row(
            "Focus Ring Offset",
            &self.controls.focus_offset,
            0.0,
            6.0,
            0.5,
            1,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("focus_ring", "offset", serde_json::json!(v));
                    });
                }
            },
        );
        let tf = slider_num_row(
            "Fast Timing (ms)",
            &self.controls.timing_fast,
            20.0,
            300.0,
            10.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("timing", "fast", serde_json::json!(v.round() as u64));
                    });
                }
            },
        );
        let tn = slider_num_row(
            "Normal Timing (ms)",
            &self.controls.timing_normal,
            50.0,
            600.0,
            10.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "timing",
                            "normal",
                            serde_json::json!(v.round() as u64),
                        );
                    });
                }
            },
        );
        let tt = slider_num_row(
            "Tooltip Delay (ms)",
            &self.controls.timing_tooltip,
            0.0,
            1500.0,
            50.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "timing",
                            "tooltip_delay",
                            serde_json::json!(v.round() as u64),
                        );
                    });
                }
            },
        );

        vstack([fw, fo, divider().build(), tf, tn, tt])
            .gap(Space::Sm)
            .build()
    }
}

// =============================================================================
// Shared UI Helpers
// =============================================================================

fn specimen_section(preview: &dyn Theme, heading: &str, body: View) -> View {
    let pc = preview.colors();
    let caption = preview.text_style(TextTier::Caption);
    vstack([
        label(heading)
            .typography(caption)
            .weight(FontWeight::SemiBold)
            .color(pc.text_tertiary)
            .build(),
        body,
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0))
}

fn slider_num_row(
    title: &str,
    state: &NumberInputState,
    min: f32,
    max: f32,
    step: f32,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let on_change = Rc::new(on_change);

    let sig = state.signal();
    let s = slider(&sig)
        .range(min, max)
        .on_change({
            let cb = Rc::clone(&on_change);
            let st = state.clone();
            move |v| {
                st.set(v);
                cb(v);
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = number_input(state)
        .range(min, max)
        .step(step)
        .precision(precision)
        .scroll_to_step(true)
        .on_change({
            let cb = Rc::clone(&on_change);
            move |v| cb(v.clamp(min, max))
        })
        .build()
        .with_style(|s| s.width(80.0).flex_shrink(0.0));

    vstack([
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        hstack([s, ni])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .build()
}

fn toggle_row(title: &str, checked: &Signal<bool>, on_change: impl Fn(bool) + 'static) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    hstack([
        label(title)
            .typography(body)
            .color(tc.text)
            .build()
            .with_style(|s| s.flex_grow(1.0)),
        toggle(checked, "").on_change(on_change).build(),
    ])
    .align(AlignItems::Center)
    .build()
}

fn swatch_row(title: &str, state: &ColorSwatchState, on_change: impl Fn(Color) + 'static) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    hstack([
        label(title)
            .typography(body)
            .color(tc.text)
            .build()
            .with_style(|s| s.flex_grow(1.0)),
        color_swatch(state)
            .label(title)
            .on_change(on_change)
            .build(),
    ])
    .align(AlignItems::Center)
    .build()
}

fn select_row(
    title: &str,
    options: &[&str],
    selected: &Signal<Option<usize>>,
    open: &Signal<bool>,
    on_change: impl Fn(usize) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    vstack([
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        select(options, selected, open)
            .on_change(move |idx, _| on_change(idx))
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Px(2.0))
    .build()
}

// =============================================================================
// Clipboard Helper (Native & Web)
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
fn copy_text_to_clipboard(text: &str, toasts: &ToastHost, label_desc: &str) {
    match lumina::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
        Ok(()) => {
            toasts.show(
                toast(format!("Copied {label_desc} to clipboard")).variant(ToastVariant::Success),
                Duration::from_secs(3),
            );
        }
        Err(e) => {
            toasts.show(
                toast(format!("Clipboard error: {e}")).variant(ToastVariant::Error),
                Duration::from_secs(5),
            );
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn copy_text_to_clipboard(text: &str, toasts: &ToastHost, label_desc: &str) {
    let text = text.to_string();
    let label_desc = label_desc.to_string();
    let toasts = toasts.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let result = match lumina::web::WebClipboard::new() {
            Ok(clip) => clip.write_text(&text).await,
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => {
                toasts.show(
                    toast(format!("Copied {label_desc} to clipboard"))
                        .variant(ToastVariant::Success),
                    Duration::from_secs(3),
                );
            }
            Err(e) => {
                toasts.show(
                    toast(format!("Clipboard error: {e:?}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    });
}

// =============================================================================
// Platform Enum Index Mappings
// =============================================================================

fn control_shape_to_idx(shape: ControlShape) -> usize {
    match shape {
        ControlShape::Rounded { .. } => 0,
        ControlShape::Pill => 1,
        ControlShape::Sharp => 2,
        ControlShape::Squircle { .. } => 3,
    }
}

fn idx_to_control_shape(idx: usize) -> ControlShape {
    match idx {
        1 => ControlShape::Pill,
        2 => ControlShape::Sharp,
        3 => ControlShape::Squircle { radius: 8.0 },
        _ => ControlShape::Rounded { radius: 6.0 },
    }
}

fn elevation_to_idx(e: ElevationStyle) -> usize {
    match e {
        ElevationStyle::Shadow => 0,
        ElevationStyle::Tonal => 1,
        ElevationStyle::Blur => 2,
        ElevationStyle::Flat => 3,
    }
}

fn idx_to_elevation(idx: usize) -> ElevationStyle {
    match idx {
        1 => ElevationStyle::Tonal,
        2 => ElevationStyle::Blur,
        3 => ElevationStyle::Flat,
        _ => ElevationStyle::Shadow,
    }
}

fn feedback_to_idx(f: InteractionFeedback) -> usize {
    match f {
        InteractionFeedback::Scale { .. } => 1,
        InteractionFeedback::None => 2,
        _ => 0,
    }
}

fn idx_to_feedback(idx: usize) -> InteractionFeedback {
    match idx {
        1 => InteractionFeedback::Scale { factor: 0.97 },
        2 => InteractionFeedback::None,
        _ => InteractionFeedback::Tint,
    }
}

fn density_to_idx(d: Density) -> usize {
    if d.scale < 0.9 {
        0
    } else if d.scale > 1.1 {
        2
    } else {
        1
    }
}

fn idx_to_density(idx: usize) -> Density {
    match idx {
        0 => Density {
            scale: 0.85,
            min_target_size: 20.0,
            text: TextDensity::Compact,
        },
        2 => Density {
            scale: 1.15,
            min_target_size: 28.0,
            text: TextDensity::Comfortable,
        },
        _ => Density::default(),
    }
}

fn separator_to_idx(s: SeparatorStyle) -> usize {
    match s {
        SeparatorStyle::FullWidth => 0,
        SeparatorStyle::Inset { .. } => 1,
        SeparatorStyle::None => 2,
    }
}

fn idx_to_separator(idx: usize) -> SeparatorStyle {
    match idx {
        1 => SeparatorStyle::Inset { leading: 16.0 },
        2 => SeparatorStyle::None,
        _ => SeparatorStyle::FullWidth,
    }
}

fn text_field_to_idx(v: TextFieldVariant) -> usize {
    match v {
        TextFieldVariant::Outlined => 0,
        TextFieldVariant::Filled => 1,
        TextFieldVariant::Underlined => 2,
    }
}

fn idx_to_text_field(idx: usize) -> TextFieldVariant {
    match idx {
        1 => TextFieldVariant::Filled,
        2 => TextFieldVariant::Underlined,
        _ => TextFieldVariant::Outlined,
    }
}

fn button_order_to_idx(o: ButtonOrder) -> usize {
    match o {
        ButtonOrder::ConfirmTrailing => 0,
        ButtonOrder::ConfirmLeading | ButtonOrder::Stacked => 1,
    }
}

fn idx_to_button_order(idx: usize) -> ButtonOrder {
    match idx {
        1 => ButtonOrder::ConfirmLeading,
        _ => ButtonOrder::ConfirmTrailing,
    }
}

// =============================================================================
// Tests (Headless Layout + Edit / Auto-Fork / Undo)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> ThemeViewState {
        let project = Signal::new(Project::new("ThemeTest"));
        let active_screen = Signal::new(0);
        let app_theme_idx = Signal::new(Some(AppTheme::Frosted.index()));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        ThemeViewState::new(project, active_screen, app_theme_idx, undo, toasts)
    }

    #[test]
    fn theme_view_layout_has_non_collapsed_three_panes_and_drawer() {
        let st = test_state();
        st.show_source_drawer.set(true);

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let ws_id = tree
            .find_view_by_key("theme-workspace")
            .expect("theme workspace");
        let ws = tree.get_bounds(ws_id).expect("ws bounds");
        assert!(ws.width >= 1200.0);
        assert!(ws.height >= 700.0);

        let left = tree
            .get_bounds(tree.find_view_by_key("theme-left-pane").expect("left pane"))
            .expect("left bounds");
        let stage = tree
            .get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
            .expect("stage bounds");
        let right = tree
            .get_bounds(
                tree.find_view_by_key("theme-right-pane")
                    .expect("right pane"),
            )
            .expect("right bounds");
        let drawer = tree
            .get_bounds(
                tree.find_view_by_key("theme-source-drawer")
                    .expect("source drawer"),
            )
            .expect("drawer bounds");

        assert!(left.width >= 190.0, "left width: {}", left.width);
        assert!(stage.width >= 360.0, "stage width: {}", stage.width);
        assert!(right.width >= 280.0, "right width: {}", right.width);
        assert!(drawer.height >= 150.0, "drawer height: {}", drawer.height);
        // Non-overlapping horizontal panes
        assert!(left.x + left.width <= stage.x + 2.0);
        assert!(stage.x + stage.width <= right.x + 2.0);
    }

    #[test]
    fn editing_dna_auto_forks_builtin_and_syncs_picker_and_undo() {
        let st = test_state();
        st.select_builtin("obsidian");
        assert_eq!(st.project.get_untracked().app_theme, AppTheme::Obsidian);
        assert_eq!(
            st.app_theme_idx.get_untracked(),
            Some(AppTheme::Obsidian.index())
        );

        // Editing accent auto-forks into AppTheme::Custom with base = "obsidian".
        st.edit_doc(|doc, res| {
            doc.ensure_seed(res).accent = Color::hex(0xF1CF88);
        });
        let proj = st.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::Custom);
        assert_eq!(
            st.app_theme_idx.get_untracked(),
            Some(AppTheme::Custom.index())
        );
        let ct = proj.custom_theme.as_ref().expect("custom theme populated");
        assert!(ct.source.contains("base = \"obsidian\""));
        assert!(ct.source.contains("#F1CF88"));
        assert!(st.undo.borrow().undo_depth() >= 2);
    }

    #[test]
    fn tokens_tab_and_current_screen_mode_layout_cleanly() {
        let st = test_state();
        st.right_tab.set(1);
        st.stage_mode.set(ThemeStageMode::CurrentScreen);
        st.contrast_expanded.set(true);

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let right = tree
            .get_bounds(
                tree.find_view_by_key("theme-right-pane")
                    .expect("right pane"),
            )
            .expect("right bounds");
        assert!(right.width >= 280.0);
        assert!(right.height >= 700.0);
    }
}
