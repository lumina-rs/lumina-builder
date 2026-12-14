//! Dedicated Theme Editor Workspace View (`WorkspaceMode::Theme`, §3.2).
//!
//! Structured around three progressive zoom levels — **DNA** (perceptual macro
//! controls) → **Tokens** (paired surface/ink matrix + scales + `$palette`
//! refs) → **Widgets** (targeted sub-theme overrides + `$materials` linkage) —
//! alongside a composed 4-zone **Specimen** stress-test stage with
//! bidirectional cross-highlighting, **Current Screen** preview, side-by-side
//! **Split Diff**, live **Preview on Builder** chrome dogfooding, sticky 8-pair
//! **Contrast Health Header**, and collapsible sparse TOML/JSON drawer.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use lumina::{Color, Signal, Style, View};
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration,
};
use lumina_ui::widgets::{
    ColorSwatchState, MenuEntry, NumberInputState, ScrollController, TextFieldState, ToastHost,
    ToastVariant, menu, menu_item, menu_separator, split_view, toast,
};
use lumina_ui::{ThemeColorRole, ThemeConfig, ThemeSeed};

#[cfg(not(target_arch = "wasm32"))]
use crate::description::ThemeFileFormat;
use crate::description::{AppTheme, AppearanceMode, Project};
use crate::edit;
use crate::preferences::{BuilderTheme, LiveAppearance, Settings};
use crate::theme_editor::{
    ContrastAudit, DiffTarget, ThemeDocument, ThemePole, WidgetFieldKind, WidgetSection,
    base_name_to_app_theme, builtin_display_name, format_color_hex, widget_section_specs,
};
use crate::undo::UndoStack;

mod helpers;
mod left_pane;
mod right_pane;
mod stage;
#[cfg(test)]
mod tests;

use helpers::{
    button_order_to_idx, control_shape_to_idx, copy_text_to_clipboard, density_to_idx,
    elevation_to_idx, feedback_to_idx, separator_to_idx, text_field_to_idx,
};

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
    /// Compares a reference theme against the active theme on the same specimen
    /// via a full-width Curtain wipe or Side-by-Side split.
    SplitDiff,
}

/// Presentation layout for [`ThemeStageMode::SplitDiff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SplitDiffLayout {
    /// Full-width before/after wipe: Reference is clipped to the left of a
    /// draggable vertical curtain and Active renders at full width underneath.
    #[default]
    Curtain,
    /// Two side-by-side panes separated by a resizable `split_view`, using a
    /// compact specimen layout and synchronized scrolling.
    SideBySide,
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

    // Slice 2: Named $palette manager, Split Diff, and Widgets override pool
    new_palette_name: TextFieldState,
    new_palette_swatch: ColorSwatchState,
    palette_swatches: [ColorSwatchState; 32],
    diff_target_idx: Signal<Option<usize>>,
    diff_target_open: Signal<bool>,
    widget_section_idx: Signal<Option<usize>>,
    widget_section_open: Signal<bool>,
    widget_material_idx: Signal<Option<usize>>,
    widget_material_open: Signal<bool>,
    widget_swatches: [ColorSwatchState; 12],
    widget_nums: [NumberInputState; 8],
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
            swatch_accent: ColorSwatchState::new(Color::hex(0x0A74E6)),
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
            new_palette_name: TextFieldState::new(""),
            new_palette_swatch: ColorSwatchState::new(Color::hex(0xF1CF88)),
            palette_swatches: std::array::from_fn(|_| ColorSwatchState::new(Color::WHITE)),
            diff_target_idx: Signal::new(Some(0)),
            diff_target_open: Signal::new(false),
            widget_section_idx: Signal::new(Some(0)),
            widget_section_open: Signal::new(false),
            widget_material_idx: Signal::new(Some(0)),
            widget_material_open: Signal::new(false),
            widget_swatches: std::array::from_fn(|_| ColorSwatchState::new(Color::WHITE)),
            widget_nums: std::array::from_fn(|_| NumberInputState::new(0.0)),
        }
    }

    fn sync_from(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        selected_widget: WidgetSection,
        project_material_names: &[String],
    ) {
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

        let new_dark = effective_seed.polarity.is_dark();
        if self.is_dark.get_untracked() != new_dark {
            self.is_dark.set(new_dark);
        }
        let new_harm = effective_seed.success.is_none()
            && effective_seed.warning.is_none()
            && effective_seed.error.is_none();
        if self.auto_harmonize.get_untracked() != new_harm {
            self.auto_harmonize.set(new_harm);
        }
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

        // Sync named $palette swatches
        for (i, (_, &col)) in doc
            .palette
            .iter()
            .take(self.palette_swatches.len())
            .enumerate()
        {
            sync_swatch(&self.palette_swatches[i], col);
        }

        // Sync Widgets tab section selector, material binding, and control pool
        self.widget_section_idx.set(Some(selected_widget.index()));
        let mat_idx = doc
            .bound_widget_material(selected_widget)
            .and_then(|bound| project_material_names.iter().position(|n| n == bound))
            .map_or(0, |i| i + 1);
        self.widget_material_idx.set(Some(mat_idx));

        let specs = widget_section_specs(selected_widget, resolved);
        let mut color_slot = 0usize;
        let mut num_slot = 0usize;
        for spec in specs {
            match spec.kind {
                WidgetFieldKind::Color(c) => {
                    if let Some(sw) = self.widget_swatches.get(color_slot) {
                        sync_swatch(sw, c);
                    }
                    color_slot += 1;
                }
                WidgetFieldKind::Number { value, .. } => {
                    if let Some(ni) = self.widget_nums.get(num_slot) {
                        sync_num(ni, value);
                    }
                    num_slot += 1;
                }
            }
        }
    }
}

/// Target item for the Theme workspace context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ThemeCtxTarget {
    /// Semantic color token row in the Tokens tab.
    RoleToken(ThemeColorRole),
    /// Built-in base row in the left pane.
    BuiltinBase(String),
    /// Named `$palette` entry row in the left pane.
    PaletteEntry(String),
}

// =============================================================================
// ThemeViewState
// =============================================================================

type EditMaterialCallback = Rc<dyn Fn(&str)>;

/// Reactive state for the dedicated Theme Editor workspace view.
#[derive(Clone)]
pub struct ThemeViewState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    app_theme_idx: Signal<Option<usize>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    live_appearance: LiveAppearance,
    shared_settings: Rc<RefCell<Settings>>,
    settings_revision: Signal<u64>,
    on_edit_material: Option<EditMaterialCallback>,

    // Pane layout & scroll controllers
    left_width: Signal<f32>,
    right_width: Signal<f32>,
    diff_ratio: Signal<f32>,
    curtain_ratio: Signal<f32>,
    source_drawer_ratio: Signal<f32>,
    show_left_pane: Signal<bool>,
    show_right_pane: Signal<bool>,
    /// Remembers whether the left pane was visible before entering Split Diff
    /// so leaving Split Diff restores it unless the user explicitly toggled it.
    left_before_split_diff: Signal<Option<bool>>,
    left_scroll: ScrollController,
    stage_scroll: ScrollController,
    diff_curtain_scroll: ScrollController,
    diff_left_scroll: ScrollController,
    diff_right_scroll: ScrollController,
    right_scroll: ScrollController,
    source_scroll: ScrollController,

    // Stage & right-rail UI state
    stage_mode: Signal<ThemeStageMode>,
    diff_layout: Signal<SplitDiffLayout>,
    /// Shared Light/Dark preview & authoring pole (also read by the Design
    /// canvas & status bar when `project.is_adaptive()`).
    pub active_pole: Signal<ThemePole>,
    diff_target: Signal<DiffTarget>,
    preview_on_builder: Signal<bool>,
    right_tab: Signal<usize>,
    selected_widget: Signal<WidgetSection>,
    widgets_modified_only: Signal<bool>,
    inspected_target: Signal<Option<(ThemeColorRole, WidgetSection)>>,
    highlighted_role: Signal<Option<ThemeColorRole>>,
    contrast_expanded: Signal<bool>,
    show_source_drawer: Signal<bool>,
    source_drawer_maximized: Signal<bool>,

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

    // Context menu state
    ctx_visible: Signal<bool>,
    ctx_position: Signal<(f32, f32)>,
    ctx_target: Signal<Option<ThemeCtxTarget>>,
}

impl ThemeViewState {
    /// Creates a new Theme Editor view state backed by the workspace's shared
    /// project, screen, theme-picker, undo, toast, and appearance signals.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        app_theme_idx: Signal<Option<usize>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        live_appearance: LiveAppearance,
        shared_settings: Rc<RefCell<Settings>>,
        settings_revision: Signal<u64>,
    ) -> Self {
        Self {
            project,
            active_screen,
            app_theme_idx,
            undo,
            toasts,
            live_appearance,
            shared_settings,
            settings_revision,
            on_edit_material: None,
            left_width: Signal::new(230.0),
            right_width: Signal::new(340.0),
            diff_ratio: Signal::new(0.5),
            curtain_ratio: Signal::new(0.5),
            source_drawer_ratio: Signal::new(0.68),
            show_left_pane: Signal::new(true),
            show_right_pane: Signal::new(true),
            left_before_split_diff: Signal::new(None),
            left_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-left"),
            stage_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-stage"),
            diff_curtain_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-diff-curtain"),
            diff_left_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-diff-left"),
            diff_right_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-diff-right"),
            right_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-right"),
            source_scroll: ScrollController::new(0.0, 0.0).key_prefix("theme-source"),
            stage_mode: Signal::new(ThemeStageMode::Specimen),
            diff_layout: Signal::new(SplitDiffLayout::Curtain),
            active_pole: Signal::new(ThemePole::Light),
            diff_target: Signal::new(DiffTarget::Base),
            preview_on_builder: Signal::new(false),
            right_tab: Signal::new(0),
            selected_widget: Signal::new(WidgetSection::Button),
            widgets_modified_only: Signal::new(false),
            inspected_target: Signal::new(None),
            highlighted_role: Signal::new(None),
            contrast_expanded: Signal::new(false),
            show_source_drawer: Signal::new(false),
            source_drawer_maximized: Signal::new(false),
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
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
        }
    }

    /// Dismisses any open Theme workspace context menu.
    pub fn dismiss_context_menu(&self) {
        self.ctx_visible.set(false);
    }

    /// Registers a callback invoked when the user clicks "Edit in Materials"
    /// for a linked `$material`.
    pub fn with_edit_material(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.on_edit_material = Some(Rc::new(f));
        self
    }

    /// Clears any transient live builder-chrome theme preview.
    pub fn stop_chrome_preview(&self) {
        if self.preview_on_builder.get_untracked() {
            self.preview_on_builder.set(false);
        }
        self.live_appearance.set_preview_chrome_theme(None);
    }

    /// Switches the center-stage mode, auto-collapsing the left theme catalog
    /// sidebar on entering Split Diff to reclaim horizontal room and restoring
    /// it when leaving (unless the user toggled it manually in the meantime).
    pub fn set_stage_mode(&self, next: ThemeStageMode) {
        let prev = self.stage_mode.get_untracked();
        if prev != ThemeStageMode::SplitDiff && next == ThemeStageMode::SplitDiff {
            let was_open = self.show_left_pane.get_untracked();
            self.left_before_split_diff.set(Some(was_open));
            if was_open {
                self.show_left_pane.set(false);
            }
        } else if prev == ThemeStageMode::SplitDiff
            && next != ThemeStageMode::SplitDiff
            && let Some(restore) = self.left_before_split_diff.get_untracked()
        {
            self.show_left_pane.set(restore);
            self.left_before_split_diff.set(None);
        }
        self.stage_mode.set(next);
    }

    /// Toggles visibility of the left theme-catalog sidebar.
    pub fn toggle_left_pane(&self) {
        let next = !self.show_left_pane.get_untracked();
        self.show_left_pane.set(next);
        // Explicit user override takes precedence over auto-restore.
        self.left_before_split_diff.set(None);
    }

    /// Toggles visibility of the right theme-inspector sidebar.
    pub fn toggle_right_pane(&self) {
        let next = !self.show_right_pane.get_untracked();
        self.show_right_pane.set(next);
    }

    /// Expands the Contrast Health Header so the user lands directly on any
    /// failing contrast checks when clicking the status-bar warning pill.
    pub fn open_contrast_audit(&self) {
        self.contrast_expanded.set(true);
        self.show_right_pane.set(true);
        self.set_stage_mode(ThemeStageMode::Specimen);
    }

    /// Switches the project between [`AppearanceMode::Single`] (fixed single
    /// theme) and [`AppearanceMode::Adaptive`] (follows OS Light/Dark).
    ///
    /// Transitions are non-destructive:
    /// - `Single → Adaptive` preserves the active theme in its natural pole
    ///   (Light or Dark) and populates/synthesizes the opposite pole (reusing
    ///   any cached companion when available).
    /// - `Adaptive → Single` locks the app to whichever pole (`Light` or
    ///   `Dark`) is currently selected while keeping the opposite pole cached
    ///   so re-enabling `Follow OS` restores edits without loss.
    pub fn set_appearance_mode(&self, target: AppearanceMode) {
        let project = self.project.get_untracked();
        if project.appearance_mode == target {
            return;
        }
        let current_pole = self.active_pole.get_untracked();

        match target {
            AppearanceMode::Adaptive => {
                if project.app_theme == AppTheme::Custom {
                    let Some(ct) = project.custom_theme.clone() else {
                        return;
                    };
                    let primary_scheme =
                        Project::classify_custom_source_scheme(&ct.source, ct.format);
                    let cached_dark_scheme = ct
                        .dark_source
                        .as_deref()
                        .map(|ds| Project::classify_custom_source_scheme(ds, ct.format));

                    let (new_custom, next_pole) = if primary_scheme == lumina::ColorScheme::Dark {
                        // Authored theme is Dark: place it in `dark_source` and
                        // reuse a cached Light theme or synthesize a Light companion.
                        let light_src = if cached_dark_scheme == Some(lumina::ColorScheme::Light) {
                            ct.dark_source.clone().unwrap_or_default()
                        } else {
                            let (mut dark_doc, _, _) =
                                ThemeDocument::from_project_pole(&project, ThemePole::Light);
                            dark_doc.sync_project_materials(&project.materials);
                            let dark_resolved = dark_doc.resolve().unwrap_or_default();
                            let light_doc = dark_doc.synthesize_light_companion(&dark_resolved);
                            match light_doc.to_source() {
                                Ok(src) => src,
                                Err(_) => return,
                            }
                        };
                        let mut updated = ct.clone();
                        updated.dark_source = Some(ct.source);
                        updated.source = light_src;
                        (updated, ThemePole::Dark)
                    } else {
                        // Authored theme is Light: keep it in `source` and reuse a
                        // cached Dark theme or synthesize a Dark companion.
                        let dark_src = if cached_dark_scheme == Some(lumina::ColorScheme::Dark) {
                            ct.dark_source.clone().unwrap_or_default()
                        } else {
                            let (mut light_doc, _, _) =
                                ThemeDocument::from_project_pole(&project, ThemePole::Light);
                            light_doc.sync_project_materials(&project.materials);
                            let light_resolved = light_doc.resolve().unwrap_or_default();
                            let dark_doc = light_doc.synthesize_dark_companion(&light_resolved);
                            match dark_doc.to_source() {
                                Ok(src) => src,
                                Err(_) => return,
                            }
                        };
                        let mut updated = ct.clone();
                        updated.dark_source = Some(dark_src);
                        (updated, ThemePole::Light)
                    };

                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.custom_theme = Some(new_custom);
                        p.app_theme = AppTheme::Custom;
                        p.appearance_mode = AppearanceMode::Adaptive;
                    });
                    if committed {
                        self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                        self.active_pole.set(next_pole);
                        self.refresh_chrome_preview();
                        self.toasts.show(
                            toast("Enabled Follow OS (Light + Dark)")
                                .variant(ToastVariant::Success),
                            Duration::from_secs(3),
                        );
                    }
                } else {
                    // Built-in theme: place light theme in `app_theme`, dark in `dark_app_theme`.
                    let is_dark = project.app_theme.color_scheme() == lumina::ColorScheme::Dark;
                    let (light_theme, dark_theme, next_pole) = if is_dark {
                        (
                            project.app_theme.default_light_companion(),
                            project.app_theme.clone(),
                            ThemePole::Dark,
                        )
                    } else {
                        let dark = match &project.dark_app_theme {
                            Some(t) if *t != AppTheme::Custom => t.clone(),
                            _ => project.app_theme.default_dark_companion(),
                        };
                        (project.app_theme.clone(), dark, ThemePole::Light)
                    };
                    let light_idx = light_theme.index();
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.app_theme = light_theme;
                        p.dark_app_theme = Some(dark_theme);
                        p.appearance_mode = AppearanceMode::Adaptive;
                    });
                    if committed {
                        self.app_theme_idx.set(Some(light_idx));
                        self.active_pole.set(next_pole);
                        self.refresh_chrome_preview();
                        self.toasts.show(
                            toast("Enabled Follow OS (Light + Dark)")
                                .variant(ToastVariant::Success),
                            Duration::from_secs(3),
                        );
                    }
                }
            }
            AppearanceMode::Single => {
                if project.app_theme == AppTheme::Custom {
                    let keep_dark = current_pole == ThemePole::Dark
                        && project
                            .custom_theme
                            .as_ref()
                            .is_some_and(|ct| ct.dark_source.is_some());
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        if keep_dark
                            && let Some(ref mut ct) = p.custom_theme
                            && let Some(dark_src) = ct.dark_source.take()
                        {
                            let prev_light = std::mem::replace(&mut ct.source, dark_src);
                            ct.dark_source = Some(prev_light);
                        }
                        p.appearance_mode = AppearanceMode::Single;
                    });
                    if committed {
                        self.active_pole.set(ThemePole::Light);
                        self.refresh_chrome_preview();
                        let updated = self.project.get_untracked();
                        let msg = match updated.active_color_scheme() {
                            lumina::ColorScheme::Dark => {
                                "Locked app to Dark only (ignores OS appearance)"
                            }
                            lumina::ColorScheme::Light => {
                                "Locked app to Light only (ignores OS appearance)"
                            }
                        };
                        self.toasts.show(
                            toast(msg).variant(ToastVariant::Info),
                            Duration::from_secs(3),
                        );
                    }
                } else {
                    let chosen = if current_pole == ThemePole::Dark {
                        project.effective_dark_app_theme()
                    } else {
                        project.app_theme.clone()
                    };
                    let chosen_idx = chosen.index();
                    let msg = match chosen.color_scheme() {
                        lumina::ColorScheme::Dark => {
                            "Locked app to Dark only (ignores OS appearance)"
                        }
                        lumina::ColorScheme::Light => {
                            "Locked app to Light only (ignores OS appearance)"
                        }
                    };
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.app_theme = chosen;
                        p.appearance_mode = AppearanceMode::Single;
                    });
                    if committed {
                        self.app_theme_idx.set(Some(chosen_idx));
                        self.active_pole.set(ThemePole::Light);
                        self.refresh_chrome_preview();
                        self.toasts.show(
                            toast(msg).variant(ToastVariant::Info),
                            Duration::from_secs(3),
                        );
                    }
                }
            }
        }
    }

    fn toggle_chrome_preview(&self) {
        let next = !self.preview_on_builder.get_untracked();
        self.preview_on_builder.set(next);
        if next {
            self.refresh_chrome_preview();
        } else {
            self.live_appearance.set_preview_chrome_theme(None);
        }
    }

    fn refresh_chrome_preview(&self) {
        if !self.preview_on_builder.get_untracked() {
            return;
        }
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let (mut doc, _, _) = ThemeDocument::from_project_pole(&project, pole);
        doc.sync_project_materials(&project.materials);
        if let Ok(cfg) = doc.resolve() {
            self.live_appearance
                .set_preview_chrome_theme(Some(cfg.into_theme()));
        }
    }

    /// Saves the active theme into the user's builder themes directory and
    /// applies it as the persisted builder chrome theme.
    fn apply_to_builder_chrome(&self) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let (mut doc, _, _) = ThemeDocument::from_project_pole(&project, pole);
        doc.sync_project_materials(&project.materials);
        let Ok(src) = doc.to_source() else {
            self.toasts.show(
                toast("Could not serialize theme").variant(ToastVariant::Error),
                Duration::from_secs(4),
            );
            return;
        };

        #[cfg(not(target_arch = "wasm32"))]
        {
            let slug: String = doc
                .name
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect();
            let slug = slug.trim_matches('-');
            let slug = if slug.is_empty() { "custom" } else { slug };
            let dir = dirs::config_dir()
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("lumina-builder")
                .join("themes");
            if let Err(e) = std::fs::create_dir_all(&dir) {
                self.toasts.show(
                    toast(format!("Failed to create themes directory: {e}"))
                        .variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
                return;
            }
            let path = dir.join(format!("{slug}.theme.{}", doc.format.ext()));
            if let Err(e) = std::fs::write(&path, &src) {
                self.toasts.show(
                    toast(format!("Failed to write builder theme: {e}"))
                        .variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
                return;
            }
            let path_str = path.to_string_lossy().to_string();
            self.stop_chrome_preview();
            self.live_appearance
                .set_builder_theme(BuilderTheme::File(path_str.clone()));
            {
                let mut settings = self.shared_settings.borrow_mut();
                settings.appearance.builder_theme = BuilderTheme::File(path_str);
                let _ = settings.save();
            }
            self.settings_revision
                .set(self.settings_revision.get_untracked().wrapping_add(1));
            self.toasts.show(
                toast(format!(
                    "Applied \u{201C}{}\u{201D} to Builder Chrome",
                    doc.name
                ))
                .variant(ToastVariant::Success),
                Duration::from_secs(3),
            );
        }

        #[cfg(target_arch = "wasm32")]
        {
            self.stop_chrome_preview();
            if self
                .live_appearance
                .load_chrome_theme_str(&src, Some(doc.format.ext()))
                .is_ok()
            {
                self.live_appearance
                    .set_builder_theme(BuilderTheme::File(String::new()));
                {
                    let mut settings = self.shared_settings.borrow_mut();
                    settings.appearance.builder_theme = BuilderTheme::File(String::new());
                }
                self.settings_revision
                    .set(self.settings_revision.get_untracked().wrapping_add(1));
                self.toasts.show(
                    toast(format!(
                        "Applied \u{201C}{}\u{201D} to Builder Chrome",
                        doc.name
                    ))
                    .variant(ToastVariant::Success),
                    Duration::from_secs(3),
                );
            }
        }
    }

    // ── Project Mutation Helpers ────────────────────────────────────────────

    /// Loads the active [`ThemeDocument`], applies `mutate`, re-serializes to
    /// sparse TOML/JSON, and commits it onto `Project::custom_theme` (auto-forking
    /// from any built-in `AppTheme` on first edit).
    fn edit_doc(&self, mutate: impl FnOnce(&mut ThemeDocument, &ThemeConfig)) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let (mut doc, is_custom, is_paired) = ThemeDocument::from_project_pole(&project, pole);
        doc.sync_project_materials(&project.materials);
        let resolved = doc.resolve().unwrap_or_default();
        if !is_custom {
            doc.name = format!("Custom {}", builtin_display_name(&doc.base));
        }
        mutate(&mut doc, &resolved);

        let result = if is_paired && pole == ThemePole::Dark {
            let (mut light_doc, _, _) =
                ThemeDocument::from_project_pole(&project, ThemePole::Light);
            light_doc.sync_project_materials(&project.materials);
            light_doc.name = doc.name.clone();
            light_doc.format = doc.format;
            doc.to_source()
                .and_then(|dark_src| light_doc.to_project_custom_theme_with_dark(Some(dark_src)))
        } else if is_paired && !is_custom {
            // Auto-forking a built-in Adaptive theme from the Light pole:
            // preserve the paired built-in Dark theme as `dark_source` too.
            let (mut dark_doc, _, _) = ThemeDocument::from_project_pole(&project, ThemePole::Dark);
            dark_doc.sync_project_materials(&project.materials);
            dark_doc.name = doc.name.clone();
            dark_doc.format = doc.format;
            dark_doc
                .to_source()
                .and_then(|dark_src| doc.to_project_custom_theme_with_dark(Some(dark_src)))
        } else {
            let existing_dark = project
                .custom_theme
                .as_ref()
                .and_then(|ct| ct.dark_source.clone());
            doc.to_project_custom_theme_with_dark(existing_dark)
        };

        match result {
            Ok(custom) => {
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.custom_theme = Some(custom);
                    p.app_theme = AppTheme::Custom;
                });
                if committed {
                    self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                    self.refresh_chrome_preview();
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
    ///
    /// When the project is in [`AppearanceMode::Adaptive`] and the user is
    /// currently on [`ThemePole::Dark`], updates `dark_app_theme` instead of
    /// overwriting the Light slot.
    fn select_builtin(&self, slug: &str) {
        let Some(app_theme) = base_name_to_app_theme(slug) else {
            return;
        };
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        if project.is_adaptive() && pole == ThemePole::Dark {
            let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                p.dark_app_theme = Some(app_theme.clone());
                if p.app_theme == AppTheme::Custom {
                    p.app_theme = app_theme.default_light_companion();
                }
            });
            if committed {
                let idx = self.project.get_untracked().app_theme.index();
                self.app_theme_idx.set(Some(idx));
                self.refresh_chrome_preview();
            }
            return;
        }
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.app_theme = app_theme.clone();
        });
        if committed {
            self.app_theme_idx.set(Some(app_theme.index()));
            self.refresh_chrome_preview();
        }
    }

    /// Assigns a built-in theme slug explicitly to the Light or Dark pole when
    /// in Follow OS (`Adaptive`) mode and focuses that pole.
    fn select_builtin_for_pole(&self, slug: &str, pole: ThemePole) {
        let Some(app_theme) = base_name_to_app_theme(slug) else {
            return;
        };
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| match pole {
            ThemePole::Light => {
                p.app_theme = app_theme.clone();
            }
            ThemePole::Dark => {
                p.dark_app_theme = Some(app_theme.clone());
                if p.app_theme == AppTheme::Custom {
                    p.app_theme = app_theme.default_light_companion();
                }
            }
        });
        if committed {
            let idx = self.project.get_untracked().app_theme.index();
            self.app_theme_idx.set(Some(idx));
            self.active_pole.set(pole);
            self.refresh_chrome_preview();
        }
    }

    /// Switches to Split Diff comparing the active theme against `slug`.
    fn compare_in_split_diff(&self, slug: &str) {
        let target = DiffTarget::Builtin(slug.to_string());
        self.controls.diff_target_idx.set(target.to_index());
        self.diff_target.set(target);
        self.set_stage_mode(ThemeStageMode::SplitDiff);
    }

    /// Forks a specific built-in theme slug into `Project::custom_theme` in a single undo step.
    fn fork_builtin_to_custom(&self, slug: &str) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let is_paired = project.is_adaptive();
        let mut doc = ThemeDocument::from_builtin(slug);
        doc.sync_project_materials(&project.materials);
        doc.name = format!("Custom {}", builtin_display_name(slug));

        let result = if is_paired && pole == ThemePole::Dark {
            let (mut light_doc, _, _) =
                ThemeDocument::from_project_pole(&project, ThemePole::Light);
            light_doc.sync_project_materials(&project.materials);
            light_doc.name = doc.name.clone();
            light_doc.format = doc.format;
            doc.to_source()
                .and_then(|dark_src| light_doc.to_project_custom_theme_with_dark(Some(dark_src)))
        } else if is_paired {
            let (mut dark_doc, _, _) = ThemeDocument::from_project_pole(&project, ThemePole::Dark);
            dark_doc.sync_project_materials(&project.materials);
            dark_doc.name = doc.name.clone();
            dark_doc.format = doc.format;
            dark_doc
                .to_source()
                .and_then(|dark_src| doc.to_project_custom_theme_with_dark(Some(dark_src)))
        } else {
            let existing_dark = project
                .custom_theme
                .as_ref()
                .and_then(|ct| ct.dark_source.clone());
            doc.to_project_custom_theme_with_dark(existing_dark)
        };

        match result {
            Ok(custom) => {
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.custom_theme = Some(custom);
                    p.app_theme = AppTheme::Custom;
                });
                if committed {
                    self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                    self.refresh_chrome_preview();
                    self.toasts.show(
                        toast(format!(
                            "Forked {} into project",
                            builtin_display_name(slug)
                        ))
                        .variant(ToastVariant::Success),
                        Duration::from_secs(2),
                    );
                }
            }
            Err(err) => {
                self.toasts.show(
                    toast(format!("Theme fork error: {err}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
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
        let pole = self.active_pole.get_untracked();
        let (doc, _, _) = ThemeDocument::from_project_pole(&project, pole);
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
                if let Ok(custom) = doc.to_project_custom_theme_with_dark(None) {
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
        let pole = self.active_pole.get_untracked();
        let (mut doc, _, is_adaptive) = ThemeDocument::from_project_pole(&project, pole);
        let slug: String = doc
            .name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "theme" } else { slug };
        let suffix = if is_adaptive && pole == ThemePole::Dark {
            "-dark"
        } else {
            ""
        };
        let cfg = lumina::FileDialogConfig::new()
            .title("Export Theme")
            .default_name(format!("{slug}{suffix}.theme.{}", doc.format.ext()))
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
        let raw_pole = self.active_pole.get();
        let (mut doc, is_custom, is_paired) = ThemeDocument::from_project_pole(&project, raw_pole);
        let active_pole = if is_paired {
            raw_pole
        } else {
            ThemePole::Light
        };
        doc.sync_project_materials(&project.materials);
        let resolved = doc.resolve().unwrap_or_default();
        let companion_cfg = if is_paired {
            let other_pole = match active_pole {
                ThemePole::Light => ThemePole::Dark,
                ThemePole::Dark => ThemePole::Light,
            };
            let (mut other_doc, _, _) = ThemeDocument::from_project_pole(&project, other_pole);
            other_doc.sync_project_materials(&project.materials);
            other_doc.resolve().ok()
        } else {
            None
        };
        let audit = ContrastAudit::evaluate(&resolved);
        let selected_widget = self.selected_widget.get();
        let mat_names: Vec<String> = project.materials.keys().cloned().collect();
        self.controls
            .sync_from(&doc, &resolved, selected_widget, &mat_names);

        let show_left = self.show_left_pane.get();
        let show_right = self.show_right_pane.get();

        let center_stage = self.build_center_stage(
            &project,
            &doc,
            &resolved,
            companion_cfg.as_ref(),
            active_pole,
        );

        let left_pane = self.build_left_pane(&project, &doc, is_custom, is_paired, active_pole);
        let right_pane =
            self.build_right_pane(&project, &doc, &resolved, &audit, is_paired, active_pole);

        let inner_split = split_view(center_stage, right_pane)
            .second_size(&self.right_width)
            .second_collapsed(!show_right)
            .min_first(320.0)
            .min_second(280.0)
            .max_second(420.0)
            .build();

        let workspace_body = split_view(left_pane, inner_split)
            .first_size(&self.left_width)
            .first_collapsed(!show_left)
            .min_first(190.0)
            .max_first(290.0)
            .min_second(420.0)
            .build();

        let ctx_registration = self.build_context_menu_registration();

        View::new()
            .key("theme-workspace")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .user_data(ctx_registration)
            .child(workspace_body)
    }

    fn build_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = {
            let st = self.clone();
            Rc::new(move || st.build_context_menu_content())
        };
        OverlayRegistration::ContextMenu(ContextMenuRegistration {
            visible: self.ctx_visible.clone(),
            position: self.ctx_position.clone(),
            content,
            placement: OverlayAlignment::BottomStart,
            offset: 0.0,
            flip: true,
            dismiss_on_outside: true,
        })
    }

    fn build_context_menu_content(&self) -> View {
        let close_signal = self.ctx_visible.clone();
        let target = self.ctx_target.get_untracked();
        let project = self.project.get_untracked();
        let raw_pole = self.active_pole.get_untracked();
        let (mut doc, is_custom, is_paired) = ThemeDocument::from_project_pole(&project, raw_pole);
        doc.sync_project_materials(&project.materials);
        let resolved = doc.resolve().unwrap_or_default();

        let items: Vec<MenuEntry> = match target {
            Some(ThemeCtxTarget::RoleToken(role)) => {
                let color = role.get(&resolved.colors);
                let hex = format_color_hex(color);
                let overridden = doc.has_color_override(role);
                let pal_ref = doc.color_palette_ref(role).map(str::to_string);

                let copy_hex = hex.clone();
                let copy_toasts = self.toasts.clone();
                let mut entries: Vec<MenuEntry> = vec![
                    menu_item(format!("Copy Hex ({hex})"))
                        .action(move || {
                            copy_text_to_clipboard(&copy_hex, &copy_toasts, role.label());
                        })
                        .into(),
                ];

                if !doc.palette.is_empty() {
                    let mut pal_entries: Vec<MenuEntry> = doc
                        .palette
                        .keys()
                        .map(|pal_name| {
                            let st = self.clone();
                            let key = pal_name.clone();
                            menu_item(format!("${pal_name}"))
                                .checked(pal_ref.as_deref() == Some(pal_name.as_str()))
                                .action(move || {
                                    let k = key.clone();
                                    st.edit_doc(|d, _| d.set_color_palette_ref(role, &k));
                                })
                                .into()
                        })
                        .collect();
                    if pal_ref.is_some() {
                        pal_entries.push(menu_separator());
                        let st_unlink = self.clone();
                        pal_entries.push(
                            menu_item("Unlink (Keep Color)")
                                .action(move || {
                                    st_unlink.edit_doc(|d, _| d.set_color_override(role, color));
                                })
                                .into(),
                        );
                    }
                    entries.push(menu_item("Bind to Palette").submenu(pal_entries).into());
                }

                let st_reset = self.clone();
                entries.push(menu_separator());
                entries.push(
                    menu_item("Reset to Base")
                        .disabled(!overridden)
                        .action(move || {
                            st_reset.edit_doc(|d, _| d.clear_color_override(role));
                        })
                        .into(),
                );
                entries
            }
            Some(ThemeCtxTarget::BuiltinBase(slug)) => {
                let mut entries: Vec<MenuEntry> = Vec::new();
                if is_custom {
                    let is_base = doc.base == slug;
                    let st_base = self.clone();
                    let slug_base = slug.clone();
                    entries.push(
                        menu_item("Use as Base Theme")
                            .disabled(is_base)
                            .action(move || {
                                let s = slug_base.clone();
                                st_base.edit_doc(|d, _| d.base = s);
                            })
                            .into(),
                    );
                    entries.push(menu_separator());
                } else if is_paired {
                    let target_app = base_name_to_app_theme(&slug);
                    let is_light_slot = target_app.as_ref() == Some(&project.app_theme);
                    let is_dark_slot =
                        target_app.as_ref() == Some(&project.effective_dark_app_theme());
                    let st_light = self.clone();
                    let st_dark = self.clone();
                    let slug_light = slug.clone();
                    let slug_dark = slug.clone();
                    entries.push(
                        menu_item("Use as Light Slot")
                            .disabled(is_light_slot)
                            .action(move || {
                                st_light.select_builtin_for_pole(&slug_light, ThemePole::Light)
                            })
                            .into(),
                    );
                    entries.push(
                        menu_item("Use as Dark Slot")
                            .disabled(is_dark_slot)
                            .action(move || {
                                st_dark.select_builtin_for_pole(&slug_dark, ThemePole::Dark)
                            })
                            .into(),
                    );
                    entries.push(menu_separator());
                }

                let st_diff = self.clone();
                let slug_diff = slug.clone();
                entries.push(
                    menu_item("Compare in Split Diff")
                        .action(move || st_diff.compare_in_split_diff(&slug_diff))
                        .into(),
                );

                if !is_custom {
                    let st_fork = self.clone();
                    let slug_fork = slug;
                    entries.push(
                        menu_item("Fork to Custom Theme")
                            .action(move || st_fork.fork_builtin_to_custom(&slug_fork))
                            .into(),
                    );
                }
                entries
            }
            Some(ThemeCtxTarget::PaletteEntry(name)) => {
                if let Some(&color) = doc.palette.get(&name) {
                    let hex = format_color_hex(color);
                    let ref_text = format!("${name}");
                    let copy_hex = hex.clone();
                    let copy_ref = ref_text.clone();
                    let toasts_hex = self.toasts.clone();
                    let toasts_ref = self.toasts.clone();
                    let label_hex = ref_text.clone();
                    let label_ref = ref_text.clone();
                    let st_del = self.clone();
                    let del_name = name;

                    vec![
                        menu_item(format!("Copy Hex ({hex})"))
                            .action(move || {
                                copy_text_to_clipboard(&copy_hex, &toasts_hex, &label_hex);
                            })
                            .into(),
                        menu_item(format!("Copy Reference ({ref_text})"))
                            .action(move || {
                                copy_text_to_clipboard(&copy_ref, &toasts_ref, &label_ref);
                            })
                            .into(),
                        menu_separator(),
                        menu_item("Delete")
                            .action(move || {
                                let k = del_name.clone();
                                st_del.edit_doc(|d, _| d.remove_palette_entry(&k));
                            })
                            .into(),
                    ]
                } else {
                    vec![menu_item("No Actions").disabled(true).into()]
                }
            }
            None => vec![menu_item("No Actions").disabled(true).into()],
        };

        menu(items).close_signal(&close_signal).build()
    }
}
