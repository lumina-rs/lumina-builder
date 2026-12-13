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

use lumina::{
    AlignItems, Color, CursorStyle, Event, EventResult, FilterResult, FontWeight, Overflow,
    PointerEvent, Position, Radius, Role, Shadow, Signal, Space, Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration, Tooltip,
};
use lumina_ui::theme::{StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    self, BadgeVariant, ButtonVariant, ColorSwatchState, ControlSize, IconSource, MenuEntry,
    NumberInputState, ScrollController, ScrollbarGutter, TextFieldState, ToastHost, ToastVariant,
    badge, checkbox, chip, collapsible, color_swatch, disclosure_group, icon, menu, menu_item,
    menu_separator, number_input, panel, progress_bar, scroll_view, select, slider, split_view,
    tabs, text_input, toast, toggle,
};
use lumina_ui::{
    BUILTIN_THEME_NAMES, ButtonOrder, ControlShape, Density, ElevationStyle, InteractionFeedback,
    MotionProfile, Oklch, SeparatorStyle, TextDensity, TextFieldVariant, ThemeColorRole,
    ThemeConfig, ThemePolarity, ThemeSeed, best_ink, contrast_ratio,
};

use crate::description::{AppTheme, AppearanceMode, Project, ThemeFileFormat};
use crate::edit;
use crate::icons::SIDEBAR_RIGHT_ICON;
use crate::preferences::{BuilderTheme, LiveAppearance, Settings};
use crate::theme_editor::{
    ContrastAudit, DiffTarget, ThemeDocument, ThemePole, WidgetFieldKind, WidgetSection,
    base_name_to_app_theme, builtin_display_name, builtin_preview_swatches, format_color_hex,
    widget_section_specs,
};
use crate::undo::UndoStack;
use crate::validation::{Bounds, NON_NEGATIVE, SPRING_BOUNCE};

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

    // ── Left Pane: Active Theme & Built-in Bases ────────────────────────────

    fn build_left_pane(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        is_custom: bool,
        is_paired: bool,
        active_pole: ThemePole,
    ) -> View {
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
                    .size(ControlSize::Small)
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
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        let mut items: Vec<View> = Vec::new();

        // App Appearance Card (explicit Single vs Follow OS mode for both built-in and custom)
        let mode_pill = |lbl: &str, mode: AppearanceMode| -> View {
            let on = project.appearance_mode == mode;
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .center()
                        .corner_radius(Radius::Sm)
                        .background(if on { tc.primary } else { tc.surface })
                        .border(1.0, if on { tc.primary } else { tc.border })
                        .cursor(CursorStyle::Pointer),
                )
                .child(
                    label(lbl)
                        .typography(caption)
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on {
                            best_ink(tc.primary)
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("App appearance: {lbl}"))
                .on_click(move || st.set_appearance_mode(mode))
        };

        let mode_caption = if is_paired {
            "Follows OS light & dark mode on export."
        } else {
            match project.active_color_scheme() {
                lumina::ColorScheme::Dark => "Dark only \u{2014} ignores OS light mode.",
                lumina::ColorScheme::Light => "Light only \u{2014} ignores OS dark mode.",
            }
        };

        let mut appearance_rows: Vec<View> = vec![
            label("APP APPEARANCE")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            hstack([
                mode_pill("Single", AppearanceMode::Single),
                mode_pill("Follow OS", AppearanceMode::Adaptive),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build(),
            label(mode_caption)
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
        ];

        if is_paired {
            let pole_pill = |lbl: &str, pole: ThemePole| -> View {
                let on = active_pole == pole;
                let st = self.clone();
                View::new()
                    .style(
                        Style::new()
                            .flex_grow(1.0)
                            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                            .center()
                            .corner_radius(Radius::Sm)
                            .background(if on { tc.selection } else { tc.surface })
                            .border(1.0, if on { tc.primary } else { tc.border })
                            .cursor(CursorStyle::Pointer),
                    )
                    .child(
                        label(lbl)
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
                    .label(format!("Edit {lbl} pole"))
                    .on_click(move || {
                        st.active_pole.set(pole);
                        st.refresh_chrome_preview();
                    })
            };
            let light_lbl = if is_custom {
                "Light".to_string()
            } else {
                format!("Light: {}", project.app_theme.name())
            };
            let dark_lbl = if is_custom {
                "Dark".to_string()
            } else {
                format!("Dark: {}", project.effective_dark_app_theme().name())
            };
            appearance_rows.push(
                hstack([
                    pole_pill(&light_lbl, ThemePole::Light),
                    pole_pill(&dark_lbl, ThemePole::Dark),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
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
                .children(appearance_rows),
        );

        // Active Theme Card
        let override_count = doc.override_count();
        let mut active_rows: Vec<View> = vec![
            label(if is_custom {
                "PROJECT CUSTOM THEME"
            } else if is_paired {
                match active_pole {
                    ThemePole::Light => "LIGHT SLOT (BUILT-IN)",
                    ThemePole::Dark => "DARK SLOT (BUILT-IN)",
                }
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
                .key("theme-format-toggle")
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
                    .key("theme-fork-custom")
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
        let bases_heading = if is_paired && !is_custom {
            match active_pole {
                ThemePole::Light => "BUILT-IN BASES (LIGHT SLOT)",
                ThemePole::Dark => "BUILT-IN BASES (DARK SLOT)",
            }
        } else {
            "BUILT-IN BASES"
        };
        items.push(
            label(bases_heading)
                .typography(caption)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
        );

        let active_builtin_for_slot = if is_paired && active_pole == ThemePole::Dark {
            project.effective_dark_app_theme()
        } else {
            project.app_theme.clone()
        };
        for &slug in BUILTIN_THEME_NAMES {
            let swatches = builtin_preview_swatches(slug);
            let is_active = if is_custom {
                doc.base == slug
            } else {
                base_name_to_app_theme(slug).as_ref() == Some(&active_builtin_for_slot)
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
            let st_ctx = self.clone();
            let slug_owned = slug.to_string();
            let slug_ctx = slug.to_string();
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
            })
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx
                    .ctx_target
                    .set(Some(ThemeCtxTarget::BuiltinBase(slug_ctx.clone())));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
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

        // Named $palette Manager
        items.push(
            label("PALETTE ($REFS)")
                .typography(caption)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding_edges(Space::Md, Space::Md, Space::Xs, Space::Md)),
        );

        for (i, (pal_name, &pal_color)) in doc
            .palette
            .iter()
            .take(self.controls.palette_swatches.len())
            .enumerate()
        {
            let name_edit = pal_name.clone();
            let name_del = pal_name.clone();
            let name_ctx = pal_name.clone();
            let st_edit = self.clone();
            let st_del = self.clone();
            let st_ctx = self.clone();
            let pal_row = hstack([
                color_swatch(&self.controls.palette_swatches[i])
                    .label(format!("${pal_name}"))
                    .on_change(move |c| {
                        let k = name_edit.clone();
                        st_edit.edit_doc(|d, _| {
                            d.set_palette_entry(&k, c);
                        });
                    })
                    .build(),
                vstack([
                    label(format!("${pal_name}"))
                        .typography(caption)
                        .weight(FontWeight::Medium)
                        .color(tc.text)
                        .truncate()
                        .build(),
                    label(format_color_hex(pal_color))
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                ])
                .gap(Space::Px(0.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                widgets::icon_button(
                    lumina_ui::WidgetIcons::builtin().close,
                    format!("Remove palette entry {name_del}"),
                )
                .size(12.0)
                .color(tc.text_secondary)
                .build()
                .on_click(move || {
                    let k = name_del.clone();
                    st_del.edit_doc(|d, _| d.remove_palette_entry(&k));
                }),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Px(2.0), Space::Sm, Space::Px(2.0), Space::Sm)
            .build()
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx
                    .ctx_target
                    .set(Some(ThemeCtxTarget::PaletteEntry(name_ctx.clone())));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            });
            items.push(pal_row);
        }

        // Add new $palette entry row (Enter or "+" adds the swatch)
        let add_palette_entry = {
            let st = self.clone();
            move || {
                let raw = st.controls.new_palette_name.get_untracked();
                let col = st.controls.new_palette_swatch.color();
                if !raw.trim().is_empty() {
                    st.edit_doc(|d, _| {
                        d.set_palette_entry(&raw, col);
                    });
                    st.controls.new_palette_name.set("");
                }
            }
        };
        let add_pal_row = hstack([
            text_input(&self.controls.new_palette_name)
                .size(ControlSize::Small)
                .placeholder("brand_gold")
                .on_submit({
                    let add = add_palette_entry.clone();
                    move |_| add()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            color_swatch(&self.controls.new_palette_swatch)
                .label("New palette color")
                .build(),
            widgets::button("+")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(add_palette_entry),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .padding_edges(Space::Xs, Space::Sm, Space::Sm, Space::Sm)
        .build();
        items.push(add_pal_row);

        // Linked Optical Materials Summary
        let linked_slots: Vec<(WidgetSection, String)> = [
            WidgetSection::Panel,
            WidgetSection::Menu,
            WidgetSection::Tooltip,
        ]
        .into_iter()
        .filter_map(|sec| doc.bound_widget_material(sec).map(|m| (sec, m.to_string())))
        .collect();

        if !linked_slots.is_empty() {
            items.push(
                label("LINKED MATERIALS")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build()
                    .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
            );
            for (sec, mat_name) in linked_slots {
                let mat_click = mat_name.clone();
                let on_edit = self.on_edit_material.clone();
                let mat_row = hstack([
                    label(format!("{} \u{2192} ${mat_name}", sec.label()))
                        .typography(caption)
                        .color(tc.text)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    widgets::button("\u{2197}")
                        .variant(ButtonVariant::Ghost)
                        .build()
                        .on_click(move || {
                            if let Some(ref cb) = on_edit {
                                cb(&mat_click);
                            }
                        }),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .padding_edges(Space::Px(2.0), Space::Sm, Space::Px(2.0), Space::Sm)
                .build();
                items.push(mat_row);
            }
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
        companion_cfg: Option<&ThemeConfig>,
        active_pole: ThemePole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);

        let active_stage = self.stage_mode.get();
        let show_source = self.show_source_drawer.get();
        let source_maximized = show_source && self.source_drawer_maximized.get();
        let preview_chrome_on = self.preview_on_builder.get();
        let show_left = self.show_left_pane.get();
        let show_right = self.show_right_pane.get();
        let icons = lumina_ui::WidgetIcons::builtin();

        let pane_toggle_btn = |key: &'static str,
                               icon_src: IconSource,
                               open: bool,
                               a11y_label: &str,
                               on_toggle: Rc<dyn Fn()>|
         -> View {
            View::new()
                .key(key)
                .style(
                    Style::new()
                        .size(28.0, 28.0)
                        .center()
                        .corner_radius(Radius::Sm)
                        .background(if open {
                            tc.selection
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(1.0, if open { tc.border } else { Color::TRANSPARENT })
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if open {
                    tc.selection
                } else {
                    tc.hover_overlay
                }))
                .child(
                    icon(icon_src)
                        .size(14.0)
                        .color(if open { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .role(Role::Button)
                .label(a11y_label)
                .on_click(move || on_toggle())
        };

        let left_pane_toggle = {
            let st = self.clone();
            pane_toggle_btn(
                "theme-toggle-left-pane",
                icons.sidebar,
                show_left,
                if show_left {
                    "Hide theme catalog sidebar"
                } else {
                    "Show theme catalog sidebar"
                },
                Rc::new(move || st.toggle_left_pane()),
            )
        };

        let right_pane_toggle = {
            let st = self.clone();
            pane_toggle_btn(
                "theme-toggle-right-pane",
                SIDEBAR_RIGHT_ICON,
                show_right,
                if show_right {
                    "Hide theme inspector sidebar"
                } else {
                    "Show theme inspector sidebar"
                },
                Rc::new(move || st.toggle_right_pane()),
            )
        };

        let stage_pill = |title: &str, mode: ThemeStageMode| -> View {
            let on = active_stage == mode;
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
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
                .on_click(move || st.set_stage_mode(mode))
        };

        let chrome_preview_toggle = {
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Md, Space::Px(0.0), Space::Md)
                        .corner_radius(Radius::Sm)
                        .background(if preview_chrome_on {
                            tc.primary
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(
                            1.0,
                            if preview_chrome_on {
                                tc.primary
                            } else {
                                tc.border
                            },
                        )
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label("Preview on Builder")
                        .typography(caption)
                        .weight(if preview_chrome_on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if preview_chrome_on {
                            best_ink(tc.primary)
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label("Preview theme on builder chrome")
                .on_click(move || st.toggle_chrome_preview())
        };

        let source_toggle = {
            let sig = self.show_source_drawer.clone();
            let max_sig = self.source_drawer_maximized.clone();
            let fmt_tag = match doc.format {
                ThemeFileFormat::Toml => "</> TOML",
                ThemeFileFormat::Json => "</> JSON",
            };
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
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
                .on_click(move || {
                    let next = !sig.get_untracked();
                    sig.set(next);
                    if !next {
                        max_sig.set(false);
                    }
                })
        };

        let bar_items = vec![
            left_pane_toggle,
            stage_pill("Specimen", ThemeStageMode::Specimen),
            stage_pill("Current Screen", ThemeStageMode::CurrentScreen),
            stage_pill("Split Diff", ThemeStageMode::SplitDiff),
            spacer().into(),
            chrome_preview_toggle,
            source_toggle,
            right_pane_toggle,
        ];

        let top_bar = hstack(bar_items)
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(10.0), Space::Md, Space::Px(10.0))
            .build()
            .key("theme-stage-top-bar")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let preview_theme = resolved.to_theme();
        let stage_body = match active_stage {
            ThemeStageMode::Specimen => {
                self.build_specimen_view(&preview_theme, &self.stage_scroll, true)
            }
            ThemeStageMode::CurrentScreen => {
                let idx = self.active_screen.get();
                let active_scheme =
                    if ThemePolarity::from_background(resolved.colors.background).is_dark() {
                        lumina::ColorScheme::Dark
                    } else {
                        lumina::ColorScheme::Light
                    };
                let backdrop = crate::canvas::render_screen_with_theme(
                    project,
                    idx,
                    &preview_theme,
                    active_scheme,
                );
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
            ThemeStageMode::SplitDiff => {
                self.build_split_diff_stage(doc, resolved, companion_cfg, active_pole)
            }
        };

        let mut stage_children = vec![top_bar, divider().build()];

        if preview_chrome_on {
            let st_apply = self.clone();
            let st_revert = self.clone();
            let banner = hstack([
                label(
                    "Previewing on Builder Chrome (temporary \u{2014} reverts on workspace switch)",
                )
                .typography(caption)
                .color(tc.text)
                .truncate()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                widgets::button("Apply to Builder")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || st_apply.apply_to_builder_chrome()),
                widgets::button("Revert")
                    .variant(ButtonVariant::Secondary)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || st_revert.stop_chrome_preview()),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .key("theme-chrome-preview-banner")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.selection));
            stage_children.push(banner);
            stage_children.push(divider().build());
        }

        if show_source {
            let source_text = doc.to_source().unwrap_or_else(|e| format!("# {e}"));
            let line_count = source_text.lines().count();
            let max_sig = self.source_drawer_maximized.clone();
            let close_sig = self.show_source_drawer.clone();
            let close_max_sig = self.source_drawer_maximized.clone();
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
                    .size(ControlSize::Small)
                    .build()
                    .on_click({
                        let st = self.clone();
                        move || st.copy_source()
                    }),
                widgets::icon_button(
                    if source_maximized {
                        icons.fullscreen_exit
                    } else {
                        icons.fullscreen
                    },
                    if source_maximized {
                        "Restore live theme source drawer"
                    } else {
                        "Maximize live theme source drawer"
                    },
                )
                .size(13.0)
                .color(tc.text_secondary)
                .build()
                .key("theme-source-maximize")
                .on_click(move || max_sig.set(!max_sig.get_untracked())),
                widgets::icon_button(icons.close, "Close live theme source drawer")
                    .size(12.0)
                    .color(tc.text_secondary)
                    .build()
                    .key("theme-source-close")
                    .on_click(move || {
                        close_sig.set(false);
                        close_max_sig.set(false);
                    }),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Sm, Space::Px(12.0), Space::Sm, Space::Px(12.0))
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
                .with_style(|s| {
                    s.width_percent(100.0)
                        .height_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                });

            if source_maximized {
                stage_children.push(drawer);
            } else {
                let stage_with_drawer = split_view(stage_body, drawer)
                    .vertical()
                    .ratio(&self.source_drawer_ratio)
                    .min_first(140.0)
                    .min_second(110.0)
                    .build()
                    .key("theme-source-split")
                    .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));
                stage_children.push(stage_with_drawer);
            }
        } else {
            stage_children.push(stage_body);
        }

        vstack(stage_children)
            .gap(Space::Px(0.0))
            .build()
            .key("theme-stage-area")
            .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0))
    }

    /// Compares a reference theme against the active theme on the same 4-zone
    /// specimen via either the full-width Curtain wipe or Side-by-Side split.
    fn build_split_diff_stage(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        companion_cfg: Option<&ThemeConfig>,
        active_pole: ThemePole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);

        let target = self.diff_target.get();
        let diff_layout = self.diff_layout.get();
        let (ref_label, ref_cfg) =
            doc.resolve_diff_reference(&target, resolved, companion_cfg, active_pole);
        let ref_theme = ref_cfg.to_theme();
        let active_theme = resolved.to_theme();

        let diff_mode_pill = |key: &'static str, title: &str, layout: SplitDiffLayout| -> View {
            let on = diff_layout == layout;
            let sig = self.diff_layout.clone();
            View::new()
                .key(key)
                .style(
                    Style::new()
                        .height(22.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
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
                .label(format!("{title} diff layout"))
                .on_click(move || sig.set(layout))
        };

        let diff_mode_switch = hstack([
            diff_mode_pill(
                "theme-diff-mode-curtain",
                "Curtain",
                SplitDiffLayout::Curtain,
            ),
            diff_mode_pill(
                "theme-diff-mode-side-by-side",
                "Side by Side",
                SplitDiffLayout::SideBySide,
            ),
        ])
        .gap(Space::Px(2.0))
        .align(AlignItems::Center)
        .padding(Space::Px(2.0))
        .build()
        .with_style(move |s| {
            s.flex_shrink(0.0)
                .corner_radius(Radius::Sm)
                .border(1.0, tc.border)
                .background(tc.background)
        });

        let diff_sig = self.diff_target.clone();
        let diff_target_select = select(
            DiffTarget::LABELS,
            &self.controls.diff_target_idx,
            &self.controls.diff_target_open,
        )
        .size(ControlSize::Small)
        .on_change(move |idx, _| {
            diff_sig.set(DiffTarget::from_index(idx));
        })
        .build()
        .with_style(|s| s.width(150.0).flex_shrink(0.0));

        let diff_header = hstack([
            label("REFERENCE")
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(tc.primary)
                .build(),
            diff_target_select,
            label(&ref_label)
                .typography(caption)
                .color(tc.text_tertiary)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
            spacer().into(),
            diff_mode_switch,
            spacer().into(),
            label(&doc.name)
                .typography(caption)
                .color(tc.text_secondary)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
            label("ACTIVE")
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(tc.primary)
                .build(),
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Xs, Space::Px(10.0), Space::Xs, Space::Px(10.0))
        .build()
        .key("theme-diff-header")
        .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let diff_body = match diff_layout {
            SplitDiffLayout::Curtain => {
                let ratio = self.curtain_ratio.get().clamp(0.05, 0.95);

                let active_layer = self
                    .build_specimen_content(&active_theme, true, false)
                    .key("theme-diff-active");

                let ref_inner = self
                    .build_specimen_content(&ref_theme, false, false)
                    .key("theme-diff-ref-content")
                    .with_style(move |s| s.width_percent(100.0 / ratio).flex_shrink(0.0));

                let ref_bg = ref_theme.colors().background;
                let ref_clip_layer = View::new()
                    .key("theme-diff-ref")
                    .style(
                        Style::new()
                            .absolute()
                            .top(0.0)
                            .bottom(0.0)
                            .left(0.0)
                            .width_percent(ratio * 100.0)
                            .column()
                            .align(AlignItems::Start)
                            .background(ref_bg)
                            .overflow(Overflow::Hidden),
                    )
                    .child(ref_inner);

                let stacked_content = View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .position(Position::Relative),
                    )
                    .children(vec![active_layer, ref_clip_layer]);

                let active_bg = active_theme.colors().background;
                let scroll = scroll_view(stacked_content)
                    .controller(&self.diff_curtain_scroll)
                    .scrollbar_gutter(ScrollbarGutter::Overlay)
                    .build()
                    .with_style(move |s| {
                        s.width_percent(100.0)
                            .height_percent(100.0)
                            .min_height(0.0)
                            .background(active_bg)
                    });

                let grip_bar = || {
                    View::new().style(
                        Style::new()
                            .size(1.5, 12.0)
                            .corner_radius(Radius::Px(1.0))
                            .background(tc.text_secondary),
                    )
                };
                let grab_pill = hstack([grip_bar(), grip_bar()])
                    .gap(Space::Px(3.0))
                    .align(AlignItems::Center)
                    .justify(lumina::JustifyContent::Center)
                    .build()
                    .with_style(move |s| {
                        s.size(18.0, 32.0)
                            .corner_radius(Radius::Px(9.0))
                            .background(tc.surface_elevated)
                            .border(1.5, tc.primary)
                            .box_shadow(vec![Shadow {
                                offset: [0.0, 2.0],
                                blur: 6.0,
                                spread: 0.0,
                                color: Color::rgba(0, 0, 0, 72),
                                inset: false,
                            }])
                    });

                let divider_line = View::new().style(
                    Style::new()
                        .absolute()
                        .top(0.0)
                        .bottom(0.0)
                        .left(7.0)
                        .width(2.0)
                        .background(tc.primary),
                );

                let curtain_sig = self.curtain_ratio.clone();
                let reset_sig = self.curtain_ratio.clone();
                let handle = View::new()
                    .key("theme-diff-curtain-handle")
                    .style(
                        Style::new()
                            .absolute()
                            .top(0.0)
                            .bottom(0.0)
                            .left_percent(ratio * 100.0)
                            .margin_left(-8.0)
                            .width(16.0)
                            .center()
                            .cursor(CursorStyle::ColResize),
                    )
                    .children(vec![divider_line, grab_pill])
                    .role(Role::Slider)
                    .label("Before and after curtain divider")
                    .a11y_number(ratio as f64, 0.05..=0.95)
                    .on_pointer_down(|_: &PointerEvent| EventResult::ConsumeAndCapture)
                    .on_pointer_move(move |e: &PointerEvent| {
                        if e.buttons_down & 1 != 0 && e.parent_width > 0.0 {
                            let delta = (e.local_x - e.view_width * 0.5) / e.parent_width;
                            curtain_sig.update(|r| *r = (*r + delta).clamp(0.05, 0.95));
                        }
                        EventResult::Propagate
                    })
                    .on_pointer_up(|_: &PointerEvent| EventResult::Release)
                    .on_double_click(move |_| {
                        reset_sig.set(0.5);
                        EventResult::Consume
                    });

                View::new()
                    .key("theme-diff-curtain")
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_height(0.0)
                            .position(Position::Relative)
                            .overflow(Overflow::Hidden),
                    )
                    .children(vec![scroll, handle])
            }
            SplitDiffLayout::SideBySide => {
                let left_pane = self
                    .build_specimen_view_with_sync(
                        &ref_theme,
                        &self.diff_left_scroll,
                        Some(&self.diff_right_scroll),
                        false,
                        true,
                    )
                    .key("theme-diff-ref");

                let right_pane = self
                    .build_specimen_view_with_sync(
                        &active_theme,
                        &self.diff_right_scroll,
                        Some(&self.diff_left_scroll),
                        true,
                        true,
                    )
                    .key("theme-diff-active");

                split_view(left_pane, right_pane)
                    .ratio(&self.diff_ratio)
                    .min_first(160.0)
                    .min_second(160.0)
                    .build()
                    .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
            }
        };

        vstack([diff_header, divider().build(), diff_body])
            .gap(Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
    }

    /// Wraps a specimen element with bidirectional cross-highlighting:
    /// - Highlights with a 2px accent ring when `highlighted_role` matches any
    ///   role in `roles`.
    /// - Clicking sets `inspected_target = Some((primary_role, widget))`.
    fn inspect_wrap(
        &self,
        child: View,
        primary_role: ThemeColorRole,
        roles: &[ThemeColorRole],
        widget: WidgetSection,
        enable_inspect: bool,
        accent: Color,
    ) -> View {
        let highlighted = enable_inspect
            && self
                .highlighted_role
                .get()
                .is_some_and(|hr| roles.contains(&hr));
        let mut style = Style::new().corner_radius(Radius::Md);
        if highlighted {
            // Paint the highlight ring as an SDF outline rather than a layout
            // border so hovering tokens in the inspector never shifts or
            // reflows the specimen.
            style = style.outline(2.0, accent).outline_offset(1.0);
        }
        if enable_inspect {
            style = style.cursor(CursorStyle::Pointer);
            let target_sig = self.inspected_target.clone();
            View::new().style(style).child(child).on_click(move || {
                target_sig.set(Some((primary_role, widget)));
            })
        } else {
            View::new().style(style).child(child)
        }
    }

    /// Builds the composed 4-zone stress-test Specimen rendered directly through
    /// `preview` (never the builder's ambient chrome theme) inside a scroll view.
    fn build_specimen_view(
        &self,
        preview: &dyn Theme,
        scroll_ctrl: &ScrollController,
        enable_inspect: bool,
    ) -> View {
        self.build_specimen_view_with_sync(preview, scroll_ctrl, None, enable_inspect, false)
    }

    /// Builds a scrollable Specimen with optional scroll-sync forwarding to a
    /// peer controller (used in Side-by-Side Split Diff) and optional `compact`
    /// responsive stacking for narrower panes.
    fn build_specimen_view_with_sync(
        &self,
        preview: &dyn Theme,
        scroll_ctrl: &ScrollController,
        sync_peer: Option<&ScrollController>,
        enable_inspect: bool,
        compact: bool,
    ) -> View {
        let bg = preview.colors().background;
        let content = self.build_specimen_content(preview, enable_inspect, compact);
        let mut sv = scroll_view(content).controller(scroll_ctrl);
        if let Some(peer) = sync_peer {
            let peer_scroll = peer.scroll_signal().clone();
            let peer_bar = peer.scrollbar_signal().clone();
            sv = sv.event_filter(move |event: &Event<'_>| {
                if let Event::Scroll(scroll_ev) = event {
                    let mut state = peer_scroll.get_untracked();
                    if state.can_consume_vertical(scroll_ev) {
                        state.apply_event_vertical(scroll_ev);
                        peer_scroll.set(state);
                        let mut bar = peer_bar.get_untracked();
                        bar.on_scroll_activity();
                        peer_bar.set(bar);
                    }
                }
                FilterResult::Pass
            });
        }
        sv.build().with_style(move |s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .background(bg)
        })
    }

    /// Builds the un-scrolled 4-zone Specimen content body.
    ///
    /// When `compact` is true (Side-by-Side Split Diff), multi-column horizontal
    /// strips stack into narrower-friendly rows so cards and buttons never crush.
    fn build_specimen_content(
        &self,
        preview: &dyn Theme,
        enable_inspect: bool,
        compact: bool,
    ) -> View {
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
        let sidebar_outer_r = preview.panel().corner_radius;
        let sidebar_bw = 1.0;
        let sidebar_pad = preview.list().highlight_inset.max(6.0);
        let sidebar_item_r = concentric_item_radius(
            sidebar_outer_r,
            sidebar_bw,
            sidebar_pad,
            preview.list().item_radius,
        );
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
                            .corner_radius(Radius::Px(sidebar_item_r))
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

        let mini_sidebar_style = {
            let s = Style::new()
                .column()
                .gap(Space::Px(2.0))
                .padding(Space::Px(sidebar_pad))
                .background(pc.surface)
                .border(sidebar_bw, pc.border)
                .corner_radius(Radius::Px(sidebar_outer_r));
            if compact {
                s.flex_grow(1.0).min_width(0.0)
            } else {
                s.width(126.0).flex_shrink(0.0)
            }
        };
        let mini_sidebar = View::new()
            .style(mini_sidebar_style)
            .children(sidebar_items);

        let menu_outer_r = preview.menu().corner_radius;
        let menu_bw = preview.menu().border_width.max(1.0);
        let menu_pad = preview.menu().padding.max(4.0);
        let menu_item_r =
            concentric_item_radius(menu_outer_r, menu_bw, menu_pad, preview.menu().item_radius);
        let elevated_menu_style = {
            let s = Style::new()
                .column()
                .gap(Space::Px(2.0))
                .padding(Space::Px(menu_pad))
                .background(preview.menu().background.unwrap_or(pc.surface_elevated))
                .border(menu_bw, preview.menu().border_color.unwrap_or(pc.border))
                .corner_radius(Radius::Px(menu_outer_r))
                .box_shadow(vec![Shadow {
                    offset: [0.0, 4.0],
                    blur: 12.0,
                    spread: 0.0,
                    color: preview.menu().shadow_color,
                    inset: false,
                }]);
            if compact {
                s.flex_grow(1.0).min_width(0.0)
            } else {
                s.width(180.0).flex_shrink(0.0)
            }
        };
        let elevated_menu = View::new().style(elevated_menu_style).children(vec![
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .corner_radius(Radius::Px(menu_item_r))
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

        let mini_sidebar = self.inspect_wrap(
            mini_sidebar,
            ThemeColorRole::Primary,
            &[
                ThemeColorRole::Primary,
                ThemeColorRole::Surface,
                ThemeColorRole::Border,
            ],
            WidgetSection::List,
            enable_inspect,
            pc.primary,
        );
        let main_card = self
            .inspect_wrap(
                main_card,
                ThemeColorRole::Surface,
                &[
                    ThemeColorRole::Surface,
                    ThemeColorRole::Text,
                    ThemeColorRole::Border,
                    ThemeColorRole::Divider,
                ],
                WidgetSection::Panel,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let elevated_menu = self.inspect_wrap(
            elevated_menu,
            ThemeColorRole::SurfaceElevated,
            &[
                ThemeColorRole::SurfaceElevated,
                ThemeColorRole::Primary,
                ThemeColorRole::Border,
            ],
            WidgetSection::Menu,
            enable_inspect,
            pc.primary,
        );

        let zone_a_body = if compact {
            let main_card_full = main_card.with_style(|s| s.width_percent(100.0));
            let mini_sidebar_flex = mini_sidebar.with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let elevated_menu_flex = elevated_menu.with_style(|s| s.flex_grow(1.0).min_width(0.0));
            vstack([
                main_card_full,
                hstack([mini_sidebar_flex, elevated_menu_flex])
                    .gap(Space::Sm)
                    .align(AlignItems::Start)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            ])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
        } else {
            hstack([mini_sidebar, main_card, elevated_menu])
                .gap(Space::Md)
                .align(AlignItems::Start)
                .build()
        };

        let zone_a = specimen_section(
            preview,
            "ELEVATION STACK \u{00B7} BACKGROUND \u{2192} SURFACE \u{2192} ELEVATED",
            zone_a_body,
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

        let state_strip = if compact {
            vstack([
                hstack([
                    state_btn("Idle", prim_bg, prim_fg, None, None),
                    state_btn("Hover", prim_hover, prim_fg, None, None),
                    state_btn("Pressed", prim_press, prim_fg, None, None),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
                hstack([
                    state_btn("Focused", prim_bg, prim_fg, None, Some(focus_c)),
                    state_btn("Disabled", dis_bg, dis_fg, Some((1.0, pc.border)), None),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
            hstack([
                state_btn("Idle", prim_bg, prim_fg, None, None),
                state_btn("Hover", prim_hover, prim_fg, None, None),
                state_btn("Pressed", prim_press, prim_fg, None, None),
                state_btn("Focused", prim_bg, prim_fg, None, Some(focus_c)),
                state_btn("Disabled", dis_bg, dis_fg, Some((1.0, pc.border)), None),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build()
        };

        let zone_b = specimen_section(
            preview,
            "PINNED STATES \u{00B7} IDLE / HOVER / PRESSED / FOCUSED / DISABLED",
            self.inspect_wrap(
                panel()
                    .theme(preview)
                    .build(vec![state_strip])
                    .with_style(|s| s.width_percent(100.0)),
                ThemeColorRole::Primary,
                &[
                    ThemeColorRole::Primary,
                    ThemeColorRole::FocusRing,
                    ThemeColorRole::Disabled,
                ],
                WidgetSection::Button,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0)),
        );

        // ── Zone C: Dense Form, Data & Feedback Cluster ─────────────────────
        let input_and_toggles = if compact {
            vstack([
                text_input(&self.controls.spec_input)
                    .placeholder("Search or filter\u{2026}")
                    .theme(preview)
                    .build()
                    .with_style(|s| s.width_percent(100.0).min_width(0.0)),
                hstack([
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
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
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
            .build()
        };

        let badges_and_chips = if compact {
            vstack([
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
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
                hstack([
                    chip("Selected").selected(true).theme(preview).build(),
                    chip("Filter").selected(false).theme(preview).build(),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Xs)
            .build()
        } else {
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
            .build()
        };

        let form_controls = vstack([
            tabs(&["General", "Access", "Tokens"], &self.controls.spec_tab)
                .theme(preview)
                .build(),
            input_and_toggles,
            hstack([
                slider(&self.controls.spec_slider)
                    .range(0.0, 1.0)
                    .theme(preview)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                progress_bar(self.controls.spec_slider.get())
                    .theme(preview)
                    .build()
                    .with_style(move |s| s.width(if compact { 88.0 } else { 120.0 })),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build(),
            badges_and_chips,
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
                    .truncate()
                    .build()
                    .with_style(move |s| s.width(if compact { 72.0 } else { 88.0 })),
                label(col3)
                    .typography(caption)
                    .color(fg)
                    .build()
                    .with_style(move |s| s.width(if compact { 48.0 } else { 64.0 })),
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

        let form_controls = self
            .inspect_wrap(
                form_controls,
                ThemeColorRole::Border,
                &[
                    ThemeColorRole::Border,
                    ThemeColorRole::Primary,
                    ThemeColorRole::Text,
                    ThemeColorRole::TextTertiary,
                ],
                WidgetSection::TextInput,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

        let mini_table = self
            .inspect_wrap(
                mini_table,
                ThemeColorRole::Divider,
                &[
                    ThemeColorRole::Divider,
                    ThemeColorRole::RowStripe,
                    ThemeColorRole::Surface,
                ],
                WidgetSection::Table,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

        let toast_strip = self
            .inspect_wrap(
                toast_strip,
                ThemeColorRole::Success,
                &[
                    ThemeColorRole::Success,
                    ThemeColorRole::Warning,
                    ThemeColorRole::Error,
                    ThemeColorRole::Primary,
                ],
                WidgetSection::Toast,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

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
                        .with_style(move |s| {
                            s.width(if compact { 86.0 } else { 108.0 }).flex_shrink(0.0)
                        }),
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

        let geometry_ruler = if compact {
            vstack([
                hstack(radius_chips).gap(Space::Sm).build(),
                vstack(space_bars).gap(Space::Px(3.0)).build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
            hstack([
                hstack(radius_chips).gap(Space::Md).build(),
                spacer().into(),
                vstack(space_bars).gap(Space::Px(3.0)).build(),
            ])
            .align(AlignItems::Center)
            .build()
        };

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
                        geometry_ruler,
                    ])
                    .gap(Space::Sm)
                    .build(),
                ])
                .with_style(|s| s.width_percent(100.0)),
        );

        vstack([zone_a, zone_b, zone_c, zone_d])
            .gap(if compact { Space::Md } else { Space::Lg })
            .padding(if compact { Space::Md } else { Space::Lg })
            .build()
            .with_style(move |s| s.width_percent(100.0).background(pc.background))
    }

    // ── Right Pane: Contrast Header + Provenance + DNA / Tokens / Widgets ───

    fn build_right_pane(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let contrast_header = self.build_contrast_header(audit);
        let provenance_banner = self.build_provenance_banner();

        let tab_bar = tabs(&["DNA", "Tokens", "Widgets"], &self.right_tab)
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        let active_tab = self.right_tab.get();
        let body = match active_tab {
            0 => self.build_dna_tab(doc, resolved, is_adaptive, active_pole),
            1 => self.build_tokens_tab(doc, resolved),
            _ => self.build_widgets_tab(project, doc, resolved),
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
            .key("theme-copy-source")
            .variant(ButtonVariant::Primary)
            .size(ControlSize::Small)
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
                .size(ControlSize::Small)
                .build()
                .on_click({
                    let st = self.clone();
                    move || st.export_file()
                }),
        ];
        #[cfg(target_arch = "wasm32")]
        let footer_btns = vec![copy_btn];
        let footer = hstack(footer_btns)
            .gap(Space::Md)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let _ = caption;
        let mut right_children = vec![contrast_header, divider().build()];
        if let Some(banner) = provenance_banner {
            right_children.push(banner);
            right_children.push(divider().build());
        }
        right_children.extend([
            tab_bar,
            divider().build(),
            scroll,
            divider().build(),
            footer,
        ]);

        vstack(right_children)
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

    /// Sticky provenance banner shown when the user clicks an element on the
    /// Specimen, letting them jump straight to the driving semantic token or
    /// the widget's targeted override section.
    fn build_provenance_banner(&self) -> Option<View> {
        let (role, widget) = self.inspected_target.get()?;
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);
        let consumers = ThemeConfig::role_consumers(role).len();

        let tab_tok = self.right_tab.clone();
        let hl_tok = self.highlighted_role.clone();
        let tab_w = self.right_tab.clone();
        let sel_w = self.selected_widget.clone();
        let dismiss = self.inspected_target.clone();
        let hl_clear = self.highlighted_role.clone();

        Some(
            vstack([
                hstack([
                    label(format!(
                        "{} \u{00B7} {} ({consumers} slots)",
                        widget.label(),
                        role.label()
                    ))
                    .typography(caption)
                    .weight(FontWeight::SemiBold)
                    .color(tc.text)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().close,
                        "Dismiss token provenance",
                    )
                    .size(12.0)
                    .color(tc.text_secondary)
                    .build()
                    .on_click(move || {
                        dismiss.set(None);
                        hl_clear.set(None);
                    }),
                ])
                .align(AlignItems::Center)
                .build(),
                hstack([
                    widgets::button("Edit Token")
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .build()
                        .on_click(move || {
                            tab_tok.set(1);
                            hl_tok.set(Some(role));
                        }),
                    widgets::button(format!("Override {}", widget.label()))
                        .variant(ButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .build()
                        .on_click(move || {
                            sel_w.set(widget);
                            tab_w.set(2);
                        }),
                ])
                .gap(Space::Sm)
                .build(),
            ])
            .gap(Space::Sm)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .key("theme-provenance-banner")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface_elevated)),
        )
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

        let chevron_source = match (expanded, theme.widget_icons()) {
            (true, Some(icons)) => icons.chevron_up,
            (false, Some(icons)) => icons.chevron_down,
            (true, None) => IconSource::glyph('\u{25B4}'),
            (false, None) => IconSource::glyph('\u{25BE}'),
        };
        let chevron = icon(chevron_source)
            .size(caption.size)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0).pointer_events(false));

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
            chevron,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).cursor(CursorStyle::Pointer))
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .role(Role::Button)
        .label("Toggle contrast health report")
        .a11y_expanded(expanded)
        .on_click({
            let sig = self.contrast_expanded.clone();
            move || sig.set(!sig.get_untracked())
        });

        let mut audit_rows: Vec<View> = Vec::with_capacity(audit.checks.len());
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
                label(format!("{:.1}:1 {}", check.ratio, check.status_label()))
                    .typography(caption)
                    .color(ratio_color)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0)),
            ];

            if !check.passes {
                let st_fix = self.clone();
                let audit_clone = audit.clone();
                let fix_tip = check.fix_summary();
                let fix_btn = widgets::button("Fix")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .label(&fix_tip)
                    .on_click(move || {
                        st_fix.edit_doc(|doc, _| {
                            audit_clone.auto_fix(doc, idx);
                        });
                    });
                row_items.push(Tooltip::new(fix_tip).trigger(fix_btn).build());
            }

            audit_rows.push(
                hstack(row_items)
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .padding_edges(Space::Px(2.0), Space::Md, Space::Px(2.0), Space::Md)
                    .build(),
            );
        }

        let audit_body = vstack(audit_rows)
            .gap(Space::Px(2.0))
            .padding_edges(Space::Px(0.0), Space::Px(0.0), Space::Sm, Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0));

        let drawer = collapsible(expanded, audit_body)
            .key("theme-contrast-body")
            .build();

        vstack([header_row, drawer])
            .gap(Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
    }

    // ── Right Pane Tab 1: DNA (Macro Perceptual Controls) ───────────────────

    fn build_dna_tab(
        &self,
        _doc: &ThemeDocument,
        resolved: &ThemeConfig,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let mut sections: Vec<View> = Vec::new();

        // 1. Polarity & Neutrals
        let st_pol = self.clone();
        let accent_hue = Oklch::from_color(resolved.colors.primary).h;
        sections.push(
            disclosure_group("Polarity & Neutrals", &self.sec_polarity, move || {
                st_pol.build_polarity_controls(accent_hue, is_adaptive, active_pole)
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

    fn build_polarity_controls(
        &self,
        accent_hue: f32,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let dark_toggle = if is_adaptive {
            let pole_badge = match active_pole {
                ThemePole::Light => "Light pole",
                ThemePole::Dark => "Dark pole",
            };
            vstack([
                hstack([
                    label("Surface polarity")
                        .typography(caption)
                        .color(tc.text)
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                    badge(pole_badge).variant(BadgeVariant::Default).build(),
                ])
                .align(AlignItems::Center)
                .build(),
                label("Controlled by the Light / Dark pole selector in Follow OS mode.")
                    .typography(caption)
                    .color(tc.text_tertiary)
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build()
        } else {
            toggle_row("Dark surface", &self.controls.is_dark, {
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
            })
        };

        let preset_btn = |lbl: &str, hue: f32, chroma: f32| -> View {
            let st = self.clone();
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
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
            .gap(Space::Sm)
            .build(),
        ])
        .gap(Space::Sm)
        .build();

        let hue_row = slider_num_row(
            "Neutral Hue (\u{00B0})",
            &self.controls.neutral_hue,
            (0.0, 360.0),
            Bounds::new(0.0, 360.0),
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
            (0.0, 0.04),
            Bounds::new(0.0, 0.04),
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
            (0.5, 2.0),
            Bounds::new(0.5, 2.0),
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
            ("Blue", Color::hex(0x0070E8)),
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
            (0.0, 2.5),
            Bounds::new(0.0, 2.5),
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
            (0.75, 1.5),
            Bounds::new(0.75, 1.5),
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
            (0.8, 1.35),
            Bounds::new(0.8, 1.35),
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
            (80.0, 600.0),
            NON_NEGATIVE,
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
            (0.0, 0.6),
            SPRING_BOUNCE,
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
                .size(ControlSize::Small)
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
        .gap(Space::Sm)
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
        let pal_ref = doc.color_palette_ref(role).map(str::to_string);
        let consumers = ThemeConfig::role_consumers(role).len();
        let hex = format_color_hex(role.get(&resolved.colors));
        let is_highlighted = self.highlighted_role.get() == Some(role);

        let subtitle = match (&pal_ref, consumers) {
            (Some(r), n) if n > 0 => format!("${r} ({hex}) \u{00B7} {n} slots"),
            (Some(r), _) => format!("${r} ({hex})"),
            (None, n) if n > 0 => format!("{hex} \u{00B7} {n} slots"),
            (None, _) => hex,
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
                .color(if pal_ref.is_some() {
                    tc.primary
                } else {
                    tc.text_tertiary
                })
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

        let mut items = vec![label_col];
        if !doc.palette.is_empty() {
            let pal_keys: Vec<String> = doc.palette.keys().cloned().collect();
            let cur_ref = pal_ref.clone();
            let st_pal = self.clone();
            items.push(
                widgets::button(if cur_ref.is_some() { "$*" } else { "$" })
                    .key(format!("theme-palette-ref-{role_idx}"))
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
                        let next_key = match cur_ref.as_deref() {
                            None => pal_keys.first().cloned(),
                            Some(cur) => {
                                let idx = pal_keys.iter().position(|k| k == cur);
                                match idx {
                                    Some(i) => pal_keys.get(i + 1).cloned(),
                                    None => pal_keys.first().cloned(),
                                }
                            }
                        };
                        st_pal.edit_doc(|d, _| match next_key.as_deref() {
                            Some(k) => d.set_color_palette_ref(role, k),
                            None => d.clear_color_override(role),
                        });
                    }),
            );
        }
        items.push(swatch);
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

        let hl_enter = self.highlighted_role.clone();
        let hl_leave = self.highlighted_role.clone();
        let st_ctx = self.clone();
        hstack(items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Px(2.0), Space::Xs, Space::Px(2.0), Space::Xs)
            .build()
            .with_style(move |s| {
                if is_highlighted {
                    s.background(tc.selection).corner_radius(Radius::Sm)
                } else {
                    s
                }
            })
            .on_mouse_enter(move |_| {
                hl_enter.set(Some(role));
                lumina::EventResult::Propagate
            })
            .on_mouse_leave(move |_| {
                if hl_leave.get_untracked() == Some(role) {
                    hl_leave.set(None);
                }
                lumina::EventResult::Propagate
            })
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx.ctx_target.set(Some(ThemeCtxTarget::RoleToken(role)));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            })
    }

    fn build_scale_tokens(&self) -> View {
        let num_field = |title: &str,
                         section: &'static str,
                         field: &'static str,
                         state: &NumberInputState,
                         max: f32| {
            slider_num_row(title, state, (0.0, max), NON_NEGATIVE, 1.0, 0, {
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
            (1.0, 5.0),
            NON_NEGATIVE,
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
            (0.0, 6.0),
            NON_NEGATIVE,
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
            (20.0, 300.0),
            NON_NEGATIVE,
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
            (50.0, 600.0),
            NON_NEGATIVE,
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
            (0.0, 1500.0),
            NON_NEGATIVE,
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

    // ── Right Pane Tab 3: Targeted Widget Sub-Theme Overrides ───────────────

    fn build_widgets_tab(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);
        let body = chrome.text_style(TextTier::Body);

        let section = self.selected_widget.get();
        let modified_only = self.widgets_modified_only.get();
        let section_labels: Vec<&str> = WidgetSection::ALL.iter().map(|s| s.label()).collect();
        let section_overrides = doc.section_override_count(section);

        let picker = select_row(
            "Widget Sub-Theme",
            &section_labels,
            &self.controls.widget_section_idx,
            &self.controls.widget_section_open,
            {
                let sig = self.selected_widget.clone();
                move |idx| sig.set(WidgetSection::from_index(idx))
            },
        );

        let mut header_items = vec![
            badge(section.category().label())
                .variant(BadgeVariant::Default)
                .build(),
            label(if section_overrides > 0 {
                format!("{section_overrides} overridden")
            } else {
                "All derived".to_string()
            })
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
            spacer().into(),
        ];
        if section_overrides > 0 {
            let st_rst = self.clone();
            header_items.push(
                widgets::button("Reset Section")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
                        st_rst.edit_doc(|d, _| d.clear_section_overrides(section));
                    }),
            );
        }
        let section_header = hstack(header_items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build();

        let filter_toggle = toggle_row("Modified only", &self.widgets_modified_only, {
            let sig = self.widgets_modified_only.clone();
            move |v| sig.set(v)
        });

        let mut rows: Vec<View> = vec![picker, section_header, filter_toggle, divider().build()];

        // Optical material binding for Panel / Menu / Tooltip
        if section.supports_material() {
            let mat_names: Vec<String> = project.materials.keys().cloned().collect();
            let mut mat_options: Vec<String> = vec!["None (flat / theme blur)".to_string()];
            mat_options.extend(mat_names.iter().cloned());
            let mat_opt_refs: Vec<&str> = mat_options.iter().map(String::as_str).collect();
            let bound_name = doc.bound_widget_material(section).map(str::to_string);

            let mat_picker = select_row(
                "Optical Material ($materials)",
                &mat_opt_refs,
                &self.controls.widget_material_idx,
                &self.controls.widget_material_open,
                {
                    let st = self.clone();
                    let names = mat_names.clone();
                    let proj_mats = project.materials.clone();
                    move |idx| {
                        let chosen = if idx == 0 {
                            None
                        } else {
                            names.get(idx - 1).map(String::as_str)
                        };
                        st.edit_doc(|d, _| d.bind_widget_material(section, chosen, &proj_mats));
                    }
                },
            );
            rows.push(mat_picker);

            if let Some(bound) = bound_name {
                let on_edit = self.on_edit_material.clone();
                rows.push(
                    widgets::button(format!(
                        "Edit \u{201C}{bound}\u{201D} in Materials \u{2197}"
                    ))
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || {
                        if let Some(ref cb) = on_edit {
                            cb(&bound);
                        }
                    }),
                );
            } else if mat_names.is_empty() {
                rows.push(
                    label("Create named optical materials in the Materials workspace to bind them here.")
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                );
            }
            rows.push(divider().build());
        }

        // Editable color & numeric sub-theme fields
        let specs = widget_section_specs(section, resolved);
        let mut color_slot = 0usize;
        let mut num_slot = 0usize;
        let mut rendered_any = false;

        for spec in specs {
            let field = spec.field;
            let overridden = doc.has_widget_field(section, field);
            match spec.kind {
                WidgetFieldKind::Color(col) => {
                    let slot_idx = color_slot;
                    color_slot += 1;
                    if modified_only && !overridden {
                        continue;
                    }
                    let Some(swatch_state) = self.controls.widget_swatches.get(slot_idx) else {
                        continue;
                    };
                    rendered_any = true;
                    let mut title_parts = vec![
                        label(spec.label)
                            .typography(body)
                            .color(if overridden {
                                tc.text
                            } else {
                                tc.text_secondary
                            })
                            .truncate()
                            .build(),
                    ];
                    if overridden {
                        title_parts.push(
                            View::new().style(
                                Style::new()
                                    .size(6.0, 6.0)
                                    .corner_radius(Radius::Full)
                                    .background(tc.primary)
                                    .flex_shrink(0.0),
                            ),
                        );
                    }
                    let lbl_col = vstack([
                        hstack(title_parts)
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                        label(format_color_hex(col))
                            .typography(caption)
                            .color(tc.text_tertiary)
                            .build(),
                    ])
                    .gap(Space::Px(0.0))
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

                    let sw = color_swatch(swatch_state)
                        .label(spec.label)
                        .on_change({
                            let st = self.clone();
                            move |c| {
                                st.edit_doc(|d, _| d.set_widget_color(section, field, c));
                            }
                        })
                        .build();

                    let mut row_items = vec![lbl_col, sw];
                    if overridden {
                        let st_rst = self.clone();
                        row_items.push(
                            widgets::button("\u{21BA}")
                                .variant(ButtonVariant::Ghost)
                                .build()
                                .on_click(move || {
                                    st_rst.edit_doc(|d, _| d.clear_widget_field(section, field));
                                }),
                        );
                    }
                    rows.push(
                        hstack(row_items)
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                    );
                }
                WidgetFieldKind::Number {
                    min,
                    max,
                    bounds,
                    step,
                    precision,
                    ..
                } => {
                    let slot_idx = num_slot;
                    num_slot += 1;
                    if modified_only && !overridden {
                        continue;
                    }
                    let Some(num_state) = self.controls.widget_nums.get(slot_idx) else {
                        continue;
                    };
                    rendered_any = true;
                    let control = slider_num_row(
                        spec.label,
                        num_state,
                        (min, max),
                        bounds,
                        step,
                        precision,
                        {
                            let st = self.clone();
                            move |v| {
                                st.edit_doc(|d, _| d.set_widget_f32(section, field, v));
                            }
                        },
                    );
                    if overridden {
                        let st_rst = self.clone();
                        rows.push(
                            hstack([
                                control.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                                widgets::button("\u{21BA}")
                                    .variant(ButtonVariant::Ghost)
                                    .build()
                                    .on_click(move || {
                                        st_rst
                                            .edit_doc(|d, _| d.clear_widget_field(section, field));
                                    }),
                            ])
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                        );
                    } else {
                        rows.push(control);
                    }
                }
            }
        }

        if modified_only && !rendered_any {
            rows.push(
                label(format!(
                    "No explicit overrides on {} \u{2014} every field currently inherits from DNA / Tokens.",
                    section.label()
                ))
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            );
        }

        vstack(rows)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .key("theme-widgets-tab")
            .with_style(|s| s.width_percent(100.0))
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

#[allow(clippy::too_many_arguments)]
fn slider_num_row(
    title: &str,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    step: f32,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let on_change = Rc::new(on_change);
    let (slider_min, slider_max) = slider_range;

    let sig = state.signal();
    let s = slider(&sig)
        .range(slider_min, slider_max)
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
        .range(bounds.min, bounds.max)
        .step(step)
        .precision(precision)
        .on_change({
            let cb = Rc::clone(&on_change);
            move |v| cb(v.clamp(bounds.min, bounds.max))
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

/// Computes an inset row's corner radius so it never pokes past the curved
/// inner border of its rounded container (`padding + item_radius >= inner_r`).
fn concentric_item_radius(
    outer_radius: f32,
    border_width: f32,
    padding: f32,
    theme_item_radius: f32,
) -> f32 {
    let concentric = (outer_radius - border_width - padding).max(0.0);
    theme_item_radius.max(concentric)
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
        toggle(checked, "")
            .on_change(on_change)
            .build()
            .label(title),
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
        let settings = Settings::default();
        let live = LiveAppearance::from_settings(&settings);
        let shared = Rc::new(RefCell::new(settings));
        let rev = Signal::new(0);
        ThemeViewState::new(
            project,
            active_screen,
            app_theme_idx,
            undo,
            toasts,
            live,
            shared,
            rev,
        )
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

    #[test]
    fn split_diff_widgets_tab_provenance_and_chrome_preview_layout_and_sync() {
        let st = test_state();
        st.stage_mode.set(ThemeStageMode::SplitDiff);
        st.diff_target.set(DiffTarget::InvertedPolarity);
        st.right_tab.set(2);
        st.selected_widget.set(WidgetSection::Panel);
        st.inspected_target
            .set(Some((ThemeColorRole::Primary, WidgetSection::Button)));

        // Enable transient live builder chrome preview and verify revert.
        st.toggle_chrome_preview();
        assert!(st.preview_on_builder.get_untracked());
        assert!(
            st.live_appearance
                .preview_chrome_theme
                .get_untracked()
                .is_some()
        );

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let ref_pane = tree
            .get_bounds(tree.find_view_by_key("theme-diff-ref").expect("diff ref"))
            .expect("ref bounds");
        let act_pane = tree
            .get_bounds(
                tree.find_view_by_key("theme-diff-active")
                    .expect("diff active"),
            )
            .expect("active bounds");
        let prov = tree
            .get_bounds(
                tree.find_view_by_key("theme-provenance-banner")
                    .expect("provenance banner"),
            )
            .expect("prov bounds");
        let banner = tree
            .get_bounds(
                tree.find_view_by_key("theme-chrome-preview-banner")
                    .expect("chrome preview banner"),
            )
            .expect("banner bounds");

        assert!(
            ref_pane.width >= 160.0,
            "ref pane width: {}",
            ref_pane.width
        );
        assert!(
            act_pane.width >= 160.0,
            "active pane width: {}",
            act_pane.width
        );
        assert!(prov.height >= 24.0, "provenance height: {}", prov.height);
        assert!(banner.height >= 24.0, "banner height: {}", banner.height);

        st.stop_chrome_preview();
        assert!(!st.preview_on_builder.get_untracked());
        assert!(
            st.live_appearance
                .preview_chrome_theme
                .get_untracked()
                .is_none()
        );
    }

    #[test]
    fn paired_light_dark_poles_edit_independently_and_switch_to_single_cleanly() {
        let st = test_state();
        // Start in Single mode to test Single → Adaptive pairing cleanly.
        st.set_appearance_mode(AppearanceMode::Single);
        // Fork Light theme with indigo accent.
        st.edit_doc(|doc, _| {
            doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x4F46E5));
        });
        assert!(!st.project.get_untracked().is_adaptive());

        // Enable Follow OS (synthesizes Dark companion) and edit Dark pole independently.
        st.set_appearance_mode(AppearanceMode::Adaptive);
        assert!(st.project.get_untracked().is_adaptive());
        st.active_pole.set(ThemePole::Dark);
        st.edit_doc(|doc, _| {
            doc.set_color_override(ThemeColorRole::Primary, Color::hex(0xF1CF88));
        });

        let proj = st.project.get_untracked();
        let (light_doc, _, is_adaptive) = ThemeDocument::from_project_pole(&proj, ThemePole::Light);
        let (dark_doc, _, _) = ThemeDocument::from_project_pole(&proj, ThemePole::Dark);
        assert!(is_adaptive);
        assert_eq!(
            format_color_hex(light_doc.resolve().expect("light").colors.primary),
            "#4F46E5"
        );
        assert_eq!(
            format_color_hex(dark_doc.resolve().expect("dark").colors.primary),
            "#F1CF88"
        );

        // PairedPole split diff + open_contrast_audit layout cleanly.
        st.stage_mode.set(ThemeStageMode::SplitDiff);
        st.diff_target.set(DiffTarget::PairedPole);
        st.open_contrast_audit();
        assert!(st.contrast_expanded.get_untracked());

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        // Switching to Single while on Dark locks app to Dark-only non-destructively.
        st.set_appearance_mode(AppearanceMode::Single);
        let locked_dark = st.project.get_untracked();
        assert!(!locked_dark.is_adaptive());
        assert_eq!(locked_dark.active_color_scheme(), lumina::ColorScheme::Dark);
        assert_eq!(st.active_pole.get_untracked(), ThemePole::Light);

        // Switching back to Follow OS restores both poles without losing edits.
        st.set_appearance_mode(AppearanceMode::Adaptive);
        let restored = st.project.get_untracked();
        assert!(restored.is_adaptive());
        let (r_light, _, _) = ThemeDocument::from_project_pole(&restored, ThemePole::Light);
        let (r_dark, _, _) = ThemeDocument::from_project_pole(&restored, ThemePole::Dark);
        assert_eq!(
            format_color_hex(r_light.resolve().expect("light").colors.primary),
            "#4F46E5"
        );
        assert_eq!(
            format_color_hex(r_dark.resolve().expect("dark").colors.primary),
            "#F1CF88"
        );
    }

    #[test]
    fn dark_first_custom_theme_synthesizes_light_companion_when_enabling_follow_os() {
        let st = test_state();
        st.set_appearance_mode(AppearanceMode::Single);
        st.select_builtin("obsidian");
        st.edit_doc(|doc, _| {
            doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x38BDF8));
        });
        assert_eq!(
            st.project.get_untracked().active_color_scheme(),
            lumina::ColorScheme::Dark
        );

        st.set_appearance_mode(AppearanceMode::Adaptive);
        let proj = st.project.get_untracked();
        assert!(proj.is_adaptive());
        assert_eq!(st.active_pole.get_untracked(), ThemePole::Dark);
        assert_eq!(
            proj.color_scheme_for_preview(false),
            lumina::ColorScheme::Light
        );
        assert_eq!(
            proj.color_scheme_for_preview(true),
            lumina::ColorScheme::Dark
        );
    }

    #[test]
    fn specimen_and_split_diff_scroll_views_measure_and_scroll_on_wheel() {
        use lumina::InteractionContext;
        use lumina::api::events::ScrollEvent;

        let st = test_state();
        st.show_source_drawer.set(true);

        // 1. Default Specimen stage in a realistic 1280x600 window.
        let root = View::new()
            .style(Style::new().size(1280.0, 600.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 600.0).expect("layout");
        lumina_ui::scroll_registry::drive_bounds(&tree);

        let stage_state = st.stage_scroll.scroll_signal().get_untracked();
        assert!(
            stage_state.viewport_height() > 100.0,
            "specimen viewport_height should be measured, got {}",
            stage_state.viewport_height()
        );
        assert!(
            stage_state.content_height() > stage_state.viewport_height(),
            "specimen content ({}) should overflow viewport ({})",
            stage_state.content_height(),
            stage_state.viewport_height()
        );

        let (_, stage_rect) = tree
            .view_by_key("theme-stage-scroll-viewport")
            .expect("theme-stage-scroll-viewport must exist in tree");
        let cx = stage_rect.x + stage_rect.width * 0.5;
        let cy = stage_rect.y + stage_rect.height * 0.5;
        let mut ctx = InteractionContext::new();
        let consumed = tree.handle_scroll_event(&mut ctx, ScrollEvent::new(cx, cy, 0.0, -2.0));
        assert!(consumed, "wheel event over specimen must be consumed");
        assert!(
            st.stage_scroll.offset() > 0.0,
            "specimen scroll offset should advance on wheel, got {}",
            st.stage_scroll.offset()
        );

        // Left, right, and source drawer scroll views also measure non-zero viewports.
        assert!(
            st.left_scroll
                .scroll_signal()
                .get_untracked()
                .viewport_height()
                > 100.0,
            "left_scroll viewport_height should be measured"
        );
        assert!(
            st.right_scroll
                .scroll_signal()
                .get_untracked()
                .viewport_height()
                > 100.0,
            "right_scroll viewport_height should be measured"
        );
        assert!(
            st.source_scroll
                .scroll_signal()
                .get_untracked()
                .viewport_height()
                > 50.0,
            "source_scroll viewport_height should be measured"
        );

        // 2. Split Diff (Curtain default): single shared scroll view measures & scrolls.
        st.show_source_drawer.set(false);
        st.set_stage_mode(ThemeStageMode::SplitDiff);
        let curtain_root = View::new()
            .style(Style::new().size(1280.0, 600.0).column())
            .child(st.build());
        let mut curtain_tree = lumina::ViewTree::new(curtain_root).expect("curtain tree");
        curtain_tree
            .compute_layout(1280.0, 600.0)
            .expect("curtain layout");
        lumina_ui::scroll_registry::drive_bounds(&curtain_tree);

        let curtain_state = st.diff_curtain_scroll.scroll_signal().get_untracked();
        assert!(
            curtain_state.viewport_height() > 100.0
                && curtain_state.content_height() > curtain_state.viewport_height(),
            "curtain scroll should measure overflow: viewport={}, content={}",
            curtain_state.viewport_height(),
            curtain_state.content_height()
        );
        let (_, curtain_rect) = curtain_tree
            .view_by_key("theme-diff-curtain-scroll-viewport")
            .expect("theme-diff-curtain-scroll-viewport must exist");
        let mut cctx = InteractionContext::new();
        let curtain_hit = curtain_tree.handle_scroll_event(
            &mut cctx,
            ScrollEvent::new(
                curtain_rect.x + curtain_rect.width * 0.75,
                curtain_rect.y + curtain_rect.height * 0.5,
                0.0,
                -2.0,
            ),
        );
        assert!(curtain_hit, "curtain wheel event must be consumed");
        assert!(
            st.diff_curtain_scroll.offset() > 0.0,
            "curtain scroll offset must advance"
        );

        // 3. Split Diff (Side-by-Side): both panes measure, scroll, and sync together.
        st.diff_layout.set(SplitDiffLayout::SideBySide);
        let diff_root = View::new()
            .style(Style::new().size(1280.0, 600.0).column())
            .child(st.build());
        let mut diff_tree = lumina::ViewTree::new(diff_root).expect("diff tree");
        diff_tree
            .compute_layout(1280.0, 600.0)
            .expect("diff layout");
        lumina_ui::scroll_registry::drive_bounds(&diff_tree);

        for (name, ctrl) in [
            ("diff_left", &st.diff_left_scroll),
            ("diff_right", &st.diff_right_scroll),
        ] {
            let s = ctrl.scroll_signal().get_untracked();
            assert!(
                s.viewport_height() > 100.0 && s.content_height() > s.viewport_height(),
                "{name} should measure overflow: viewport={}, content={}",
                s.viewport_height(),
                s.content_height()
            );
        }

        let (_, left_rect) = diff_tree
            .view_by_key("theme-diff-left-scroll-viewport")
            .expect("theme-diff-left-scroll-viewport must exist in diff tree");
        let mut dctx = InteractionContext::new();
        let hit = diff_tree.handle_scroll_event(
            &mut dctx,
            ScrollEvent::new(
                left_rect.x + left_rect.width * 0.5,
                left_rect.y + left_rect.height * 0.5,
                0.0,
                -2.0,
            ),
        );
        assert!(hit, "diff_left wheel event must be consumed");
        assert!(
            st.diff_left_scroll.offset() > 0.0,
            "diff_left scroll offset must advance"
        );
        assert!(
            (st.diff_right_scroll.offset() - st.diff_left_scroll.offset()).abs() < 1.0,
            "scrolling diff_left must sync diff_right (left={}, right={})",
            st.diff_left_scroll.offset(),
            st.diff_right_scroll.offset()
        );
    }

    #[test]
    fn collapsible_sidebars_and_split_diff_auto_collapse() {
        let st = test_state();
        assert!(st.show_left_pane.get_untracked());
        assert!(st.show_right_pane.get_untracked());

        // Entering Split Diff auto-collapses the left sidebar while keeping the
        // right inspector open, giving the stage much more horizontal room.
        st.set_stage_mode(ThemeStageMode::SplitDiff);
        assert!(!st.show_left_pane.get_untracked());
        assert!(st.show_right_pane.get_untracked());

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");
        let left_slot_key = format!("__split_first_px_{:?}", st.left_width.id());
        let (left_slot_id, left_slot) = tree.view_by_key(&left_slot_key).expect("left split slot");
        assert_eq!(
            left_slot.width, 0.0,
            "left pane slot should collapse to 0px when hidden, got {}",
            left_slot.width
        );
        assert!(
            tree.get_style(left_slot_id).expect("left slot style").inert,
            "collapsed left pane slot should be inert"
        );
        let stage = tree
            .get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
            .expect("stage bounds");
        assert!(
            stage.width >= 840.0,
            "stage should reclaim left sidebar width in Split Diff, got {}",
            stage.width
        );

        // Leaving Split Diff restores the left sidebar automatically.
        st.set_stage_mode(ThemeStageMode::Specimen);
        assert!(st.show_left_pane.get_untracked());

        // Re-entering Split Diff and manually reopening the left sidebar clears
        // auto-restore so explicit user overrides stick.
        st.set_stage_mode(ThemeStageMode::SplitDiff);
        assert!(!st.show_left_pane.get_untracked());
        st.toggle_left_pane();
        assert!(st.show_left_pane.get_untracked());
        st.set_stage_mode(ThemeStageMode::Specimen);
        assert!(st.show_left_pane.get_untracked());

        // Collapsing both sidebars gives the stage full window width.
        st.toggle_left_pane();
        st.toggle_right_pane();
        assert!(!st.show_left_pane.get_untracked());
        assert!(!st.show_right_pane.get_untracked());

        let full_root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut full_tree = lumina::ViewTree::new(full_root).expect("full tree");
        full_tree.compute_layout(1280.0, 800.0).expect("layout");
        let full_stage = full_tree
            .get_bounds(
                full_tree
                    .find_view_by_key("theme-stage-area")
                    .expect("full stage"),
            )
            .expect("full stage bounds");
        assert!(
            (full_stage.width - 1280.0).abs() < 1.0,
            "with both sidebars hidden, stage should fill 1280px, got {}",
            full_stage.width
        );

        // open_contrast_audit re-opens the right pane so the audit is visible.
        st.open_contrast_audit();
        assert!(st.show_right_pane.get_untracked());
        assert!(st.contrast_expanded.get_untracked());
    }

    #[test]
    fn curtain_diff_renders_full_width_and_clips_by_ratio() {
        let st = test_state();
        st.set_stage_mode(ThemeStageMode::SplitDiff);
        st.curtain_ratio.set(0.35);

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("curtain tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let active = tree
            .get_bounds(
                tree.find_view_by_key("theme-diff-active")
                    .expect("diff active"),
            )
            .expect("active bounds");
        let ref_clip = tree
            .get_bounds(tree.find_view_by_key("theme-diff-ref").expect("diff ref"))
            .expect("ref clip bounds");
        let ref_content = tree
            .get_bounds(
                tree.find_view_by_key("theme-diff-ref-content")
                    .expect("diff ref content"),
            )
            .expect("ref content bounds");
        let handle = tree
            .get_bounds(
                tree.find_view_by_key("theme-diff-curtain-handle")
                    .expect("curtain handle"),
            )
            .expect("handle bounds");

        assert!(
            (ref_clip.width - active.width * 0.35).abs() < 2.0,
            "ref clip ({}) should be 35% of active ({})",
            ref_clip.width,
            active.width
        );
        assert!(
            (ref_content.width - active.width).abs() < 2.0,
            "inner ref specimen ({}) must stay full width ({}), never squashed",
            ref_content.width,
            active.width
        );
        assert!(
            handle.width >= 12.0 && handle.height > 200.0,
            "curtain handle should span viewport height: {handle:?}"
        );
        let handle_center_x = handle.x + handle.width * 0.5;
        let clip_edge_x = ref_clip.x + ref_clip.width;
        assert!(
            (handle_center_x - clip_edge_x).abs() < 1.0,
            "curtain handle center ({handle_center_x}) must align with clip edge ({clip_edge_x})"
        );
    }

    #[test]
    fn source_drawer_is_resizable_and_maximizable() {
        let st = test_state();
        st.show_source_drawer.set(true);

        // Default ratio (0.68): drawer occupies bottom ~32% of stage body.
        let measure_drawer = |state: &ThemeViewState| -> (f32, bool) {
            let root = View::new()
                .style(Style::new().size(1280.0, 700.0).column())
                .child(state.build());
            let mut tree = lumina::ViewTree::new(root).expect("tree");
            tree.compute_layout(1280.0, 700.0).expect("layout");
            let has_split = tree.find_view_by_key("theme-source-split").is_some();
            let drawer = tree
                .get_bounds(
                    tree.find_view_by_key("theme-source-drawer")
                        .expect("source drawer"),
                )
                .expect("drawer bounds");
            (drawer.height, has_split)
        };

        let (default_h, has_split) = measure_drawer(&st);
        assert!(
            has_split,
            "unmaximized source drawer must use vertical split_view"
        );
        assert!(default_h >= 110.0, "default drawer height: {default_h}");

        // Dragging the vertical split ratio upward grows the drawer height.
        st.source_drawer_ratio.set(0.40);
        let (taller_h, _) = measure_drawer(&st);
        assert!(
            taller_h > default_h + 100.0,
            "resizing split ratio should grow drawer: default={default_h}, taller={taller_h}"
        );

        // Maximizing fills the stage body and removes the split divider.
        st.source_drawer_maximized.set(true);
        let (max_h, max_has_split) = measure_drawer(&st);
        assert!(
            !max_has_split,
            "maximized source drawer should replace split"
        );
        assert!(
            max_h > taller_h + 100.0,
            "maximized drawer should fill stage height: taller={taller_h}, max={max_h}"
        );
    }

    #[test]
    fn dark_mode_toggle_moves_knob_independently_of_auto_harmonize_toggle() {
        use lumina::InteractionContext;

        fn find_switch<'a>(view: &'a View, a11y_label: &str) -> Option<&'a View> {
            let a11y = view.a11y();
            if a11y.role == Role::Switch && a11y.label.as_deref() == Some(a11y_label) {
                return Some(view);
            }
            view.child_views()
                .iter()
                .find_map(|c| find_switch(c, a11y_label))
        }

        let st = test_state();
        st.set_appearance_mode(AppearanceMode::Single);
        let mut ctx = InteractionContext::new();
        lumina_ui::run_post_build(&mut ctx);
        lumina_ui::reset_build_ids();

        let initial_view = st.build();
        let dark_sw = find_switch(&initial_view, "Dark surface").expect("Dark surface switch");
        let harm_sw = find_switch(&initial_view, "Auto-harmonize semantics")
            .expect("Auto-harmonize semantics switch");
        let dark_knob_key = dark_sw.child_views()[0].child_views()[0]
            .get_key()
            .expect("dark knob key")
            .to_string();
        let harm_knob_key = harm_sw.child_views()[0].child_views()[0]
            .get_key()
            .expect("harm knob key")
            .to_string();
        assert_ne!(
            dark_knob_key, harm_knob_key,
            "sibling inspector toggles must not collide on knob key"
        );

        let initial_dark = st.controls.is_dark.get_untracked();
        let initial_harm = st.controls.auto_harmonize.get_untracked();
        lumina_ui::run_post_build(&mut ctx);
        assert_eq!(
            ctx.is_selected(&dark_knob_key),
            initial_dark,
            "initial dark knob position must match polarity"
        );
        assert_eq!(
            ctx.is_selected(&harm_knob_key),
            initial_harm,
            "initial auto-harmonize knob position must match signal"
        );

        // Click the Dark surface switch and rebuild.
        let dark_id = dark_sw.id();
        let mut tree = lumina::ViewTree::new(initial_view).expect("tree");
        tree.dispatch_click(dark_id);
        assert_eq!(
            st.controls.is_dark.get_untracked(),
            !initial_dark,
            "clicking Dark surface flips signal"
        );

        lumina_ui::reset_build_ids();
        let rebuilt = st.build();
        let rebuilt_dark_sw = find_switch(&rebuilt, "Dark surface").expect("Dark surface switch");
        let rebuilt_dark_knob_key = rebuilt_dark_sw.child_views()[0].child_views()[0]
            .get_key()
            .expect("rebuilt dark knob key");
        assert_eq!(
            rebuilt_dark_knob_key, dark_knob_key,
            "dark knob key stays stable across rebuilds so it springs smoothly"
        );

        lumina_ui::run_post_build(&mut ctx);
        assert_eq!(
            ctx.is_selected(&dark_knob_key),
            !initial_dark,
            "dark knob selected state must flip after click"
        );
        assert_eq!(
            ctx.is_selected(&harm_knob_key),
            initial_harm,
            "auto-harmonize knob must remain unaffected"
        );
    }

    #[test]
    fn specimen_list_and_menu_items_clear_rounded_container_borders() {
        for &slug in BUILTIN_THEME_NAMES {
            let cfg = ThemeConfig::from_builtin(slug).expect("builtin base");
            let theme = cfg.to_theme();

            let sidebar_pad = theme.list().highlight_inset.max(6.0);
            let sidebar_r = concentric_item_radius(
                theme.panel().corner_radius,
                1.0,
                sidebar_pad,
                theme.list().item_radius,
            );
            let sidebar_inner = (theme.panel().corner_radius - 1.0).max(0.0);
            assert!(
                sidebar_pad + sidebar_r + 1e-4 >= sidebar_inner,
                "{slug}: sidebar item (pad={sidebar_pad}, r={sidebar_r}) clips inner border (r={sidebar_inner})"
            );

            let menu_bw = theme.menu().border_width.max(1.0);
            let menu_pad = theme.menu().padding.max(4.0);
            let menu_r = concentric_item_radius(
                theme.menu().corner_radius,
                menu_bw,
                menu_pad,
                theme.menu().item_radius,
            );
            let menu_inner = (theme.menu().corner_radius - menu_bw).max(0.0);
            assert!(
                menu_pad + menu_r + 1e-4 >= menu_inner,
                "{slug}: menu item (pad={menu_pad}, r={menu_r}) clips inner border (r={menu_inner})"
            );
        }

        // Obsidian/Frosted rounded cards give the selected sidebar row a concentric pill radius.
        let obsidian = ThemeConfig::from_builtin("obsidian")
            .expect("obsidian")
            .to_theme();
        let obs_r = concentric_item_radius(
            obsidian.panel().corner_radius,
            1.0,
            obsidian.list().highlight_inset.max(6.0),
            obsidian.list().item_radius,
        );
        assert!(
            obs_r >= 4.0,
            "obsidian sidebar item radius should be rounded, got {obs_r}"
        );

        // Sharp Solstice stays sharp because its outer corner radius is already smaller than the inset.
        let solstice = ThemeConfig::from_builtin("solstice")
            .expect("solstice")
            .to_theme();
        let sol_r = concentric_item_radius(
            solstice.panel().corner_radius,
            1.0,
            solstice.list().highlight_inset.max(6.0),
            solstice.list().item_radius,
        );
        assert_eq!(
            sol_r, 0.0,
            "solstice sharp sidebar stays square inside its inset"
        );
    }

    #[test]
    fn hover_highlighting_tokens_causes_zero_specimen_reflow() {
        let st = test_state();
        let layout_specimen = |role: Option<ThemeColorRole>| -> ((f32, f32), usize) {
            st.highlighted_role.set(role);
            lumina_ui::reset_build_ids();
            let root = View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(st.build());
            let mut tree = lumina::ViewTree::new(root).expect("view tree");
            tree.compute_layout(1280.0, 800.0).expect("layout");
            let content_size = tree
                .content_size_by_key("theme-stage-scroll-viewport")
                .expect("specimen content size");
            let outline_count = tree
                .generate_quads()
                .into_iter()
                .filter(|q| q.style.outline_only && (q.style.outline_width - 2.0).abs() < 0.01)
                .count();
            (content_size, outline_count)
        };

        let (baseline_size, baseline_outlines) = layout_specimen(None);
        for role in [
            ThemeColorRole::Primary,
            ThemeColorRole::Surface,
            ThemeColorRole::Text,
            ThemeColorRole::Border,
        ] {
            let (hl_size, hl_outlines) = layout_specimen(Some(role));
            assert!(
                (hl_size.0 - baseline_size.0).abs() < 1e-3
                    && (hl_size.1 - baseline_size.1).abs() < 1e-3,
                "highlighting {role:?} reflowed specimen: baseline={baseline_size:?}, highlighted={hl_size:?}"
            );
            assert!(
                hl_outlines > baseline_outlines,
                "highlighting {role:?} should emit outline highlight quads"
            );
        }
    }

    #[test]
    fn contrast_dropdown_animates_height_open_and_closed() {
        use lumina::InteractionContext;

        struct ApproxText;
        impl lumina::TextMeasurer for ApproxText {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (
                    text.len() as f32 * font_size * 0.5,
                    line_height.max(font_size),
                )
            }
        }

        let st = test_state();
        let build_root = || {
            lumina_ui::reset_build_ids();
            View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(st.build())
        };

        let mut ctx = InteractionContext::new();
        let mut tree = lumina::ViewTree::new(build_root()).expect("tree");
        let dt = 1.0 / 60.0;
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("initial layout");
        assert_eq!(
            tree.view_by_key("theme-contrast-body")
                .expect("contrast body")
                .1
                .height,
            0.0
        );

        // Open: first frame is mid-flight, then settles to full height > 100px.
        st.contrast_expanded.set(true);
        tree.set_root(build_root()).expect("open root");
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("open frame 1");
        assert!(tree.has_animating_sizes(), "opening must animate height");
        let mid_open = tree
            .view_by_key("theme-contrast-body")
            .expect("contrast body")
            .1
            .height;

        for _ in 0..300 {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("open step");
            if !tree.has_animating_sizes() {
                break;
            }
        }
        let full_h = tree
            .view_by_key("theme-contrast-body")
            .expect("contrast body")
            .1
            .height;
        assert!(
            full_h > 100.0,
            "settled expanded height should be > 100px, got {full_h}"
        );
        assert!(
            mid_open > 0.0 && mid_open < full_h,
            "first open frame height ({mid_open}) should be strictly between 0 and {full_h}"
        );

        // Close: animates smoothly back down to 0px.
        st.contrast_expanded.set(false);
        tree.set_root(build_root()).expect("close root");
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("close frame 1");
        assert!(tree.has_animating_sizes(), "closing must animate height");
        let mid_close = tree
            .view_by_key("theme-contrast-body")
            .expect("contrast body")
            .1
            .height;
        assert!(
            mid_close > 0.0 && mid_close < full_h,
            "first close frame height ({mid_close}) should be strictly between 0 and {full_h}"
        );

        for _ in 0..300 {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("close step");
            if !tree.has_animating_sizes() {
                break;
            }
        }
        assert_eq!(
            tree.view_by_key("theme-contrast-body")
                .expect("contrast body")
                .1
                .height,
            0.0
        );
    }

    #[test]
    fn collapsing_and_expanding_sidebars_animates_specimen_canvas_reciprocally() {
        use lumina::InteractionContext;

        struct ApproxText;
        impl lumina::TextMeasurer for ApproxText {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (
                    text.len() as f32 * font_size * 0.5,
                    line_height.max(font_size),
                )
            }
        }

        let st = test_state();
        let build_root = || {
            lumina_ui::reset_build_ids();
            View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(st.build())
        };

        let mut ctx = InteractionContext::new();
        let mut tree = lumina::ViewTree::new(build_root()).expect("tree");
        let dt = 1.0 / 60.0;
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("initial");

        let stage_bounds = |tree: &lumina::ViewTree| {
            tree.get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
                .expect("stage bounds")
        };
        let right_bounds = |tree: &lumina::ViewTree| {
            tree.get_bounds(tree.find_view_by_key("theme-right-pane").expect("right"))
                .expect("right bounds")
        };
        let left_bounds = |tree: &lumina::ViewTree| {
            tree.get_bounds(tree.find_view_by_key("theme-left-pane").expect("left"))
                .expect("left bounds")
        };

        let open_stage = stage_bounds(&tree);
        let open_right = right_bounds(&tree);
        let open_left = left_bounds(&tree);

        // 1. Collapse left "Theme" sidebar: specimen canvas slides left and
        // widens monotonically while right inspector stays stationary.
        st.toggle_left_pane();
        tree.set_root(build_root()).expect("collapse left");
        let mut left_exit_w = Vec::new();
        let mut left_exit_x = Vec::new();
        loop {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("left exit step");
            let s = stage_bounds(&tree);
            let r = right_bounds(&tree);
            assert!(
                (r.x - open_right.x).abs() <= 1.0 && (r.width - open_right.width).abs() <= 1.0,
                "right inspector must stay steady during left collapse: {r:?} vs {open_right:?}"
            );
            left_exit_w.push(s.width);
            left_exit_x.push(s.x);
            if !tree.has_animating_sizes() {
                break;
            }
            assert!(left_exit_w.len() < 300, "left collapse never settled");
        }
        let closed_left_stage = stage_bounds(&tree);
        assert!(
            left_exit_w.len() > 5,
            "left collapse must animate over frames"
        );
        assert_eq!(closed_left_stage.x, 0.0);
        assert!(
            left_exit_w.windows(2).all(|w| w[1] >= w[0]),
            "specimen canvas must widen monotonically on left collapse: {left_exit_w:?}"
        );
        assert!(
            left_exit_x.windows(2).all(|x| x[1] <= x[0]),
            "specimen canvas x must move left monotonically on collapse: {left_exit_x:?}"
        );

        // 2. Re-open left sidebar: enter trajectory must mirror exit.
        st.toggle_left_pane();
        tree.set_root(build_root()).expect("expand left");
        let mut left_enter_w = Vec::new();
        let mut left_enter_x = Vec::new();
        loop {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("left enter step");
            let s = stage_bounds(&tree);
            let r = right_bounds(&tree);
            assert!(
                (r.x - open_right.x).abs() <= 1.0 && (r.width - open_right.width).abs() <= 1.0,
                "right inspector must stay steady during left expand: {r:?} vs {open_right:?}"
            );
            left_enter_w.push(s.width);
            left_enter_x.push(s.x);
            if !tree.has_animating_sizes() {
                break;
            }
            assert!(left_enter_w.len() < 300, "left expand never settled");
        }
        assert_eq!(
            left_exit_w.len(),
            left_enter_w.len(),
            "left collapse ({}) and expand ({}) must take the same frame count",
            left_exit_w.len(),
            left_enter_w.len()
        );
        let lw_sum = open_stage.width + closed_left_stage.width;
        let lx_sum = open_stage.x + closed_left_stage.x;
        for (i, ((ew, nw), (ex, nx))) in left_exit_w
            .iter()
            .zip(left_enter_w.iter())
            .zip(left_exit_x.iter().zip(left_enter_x.iter()))
            .enumerate()
        {
            assert!(
                ((ew + nw) - lw_sum).abs() <= 2.0,
                "frame {i}: specimen width not reciprocal: exit={ew}, enter={nw}, sum={lw_sum}"
            );
            assert!(
                ((ex + nx) - lx_sum).abs() <= 2.0,
                "frame {i}: specimen x not reciprocal: exit={ex}, enter={nx}, sum={lx_sum}"
            );
        }

        // 3. Collapse and re-open right sidebar: reciprocal rightward expansion,
        // left sidebar stays stationary.
        st.toggle_right_pane();
        tree.set_root(build_root()).expect("collapse right");
        let mut right_exit_w = Vec::new();
        loop {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("right exit step");
            let s = stage_bounds(&tree);
            let l = left_bounds(&tree);
            assert!(
                (l.x - open_left.x).abs() <= 1.0 && (l.width - open_left.width).abs() <= 1.0,
                "left sidebar must stay steady during right collapse: {l:?} vs {open_left:?}"
            );
            assert!((s.x - open_stage.x).abs() <= 1.0);
            right_exit_w.push(s.width);
            if !tree.has_animating_sizes() {
                break;
            }
            assert!(right_exit_w.len() < 300, "right collapse never settled");
        }
        let closed_right_w = *right_exit_w.last().unwrap();
        assert!(right_exit_w.len() > 5);
        assert!(right_exit_w.windows(2).all(|w| w[1] >= w[0]));

        st.toggle_right_pane();
        tree.set_root(build_root()).expect("expand right");
        let mut right_enter_w = Vec::new();
        loop {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("right enter step");
            let s = stage_bounds(&tree);
            let l = left_bounds(&tree);
            assert!((l.x - open_left.x).abs() <= 1.0 && (l.width - open_left.width).abs() <= 1.0);
            assert!((s.x - open_stage.x).abs() <= 1.0);
            right_enter_w.push(s.width);
            if !tree.has_animating_sizes() {
                break;
            }
            assert!(right_enter_w.len() < 300, "right expand never settled");
        }
        assert_eq!(right_exit_w.len(), right_enter_w.len());
        let rw_sum = open_stage.width + closed_right_w;
        for (i, (ew, nw)) in right_exit_w.iter().zip(right_enter_w.iter()).enumerate() {
            assert!(
                ((ew + nw) - rw_sum).abs() <= 2.0,
                "frame {i}: right toggle specimen width not reciprocal: exit={ew}, enter={nw}, sum={rw_sum}"
            );
        }
    }

    #[test]
    fn theme_context_menu_registers_overlay_and_handles_tokens_bases_and_palette() {
        let st = test_state();
        st.edit_doc(|d, _| {
            d.set_palette_entry("brand_gold", Color::srgb(0.9, 0.7, 0.2));
            d.set_color_palette_ref(ThemeColorRole::Primary, "brand_gold");
        });

        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let has_ctx = tree
            .query_user_data::<OverlayRegistration>()
            .into_iter()
            .any(|(_, key, reg, _)| {
                key == Some("theme-workspace") && matches!(reg, OverlayRegistration::ContextMenu(_))
            });
        assert!(
            has_ctx,
            "theme-workspace must register a ContextMenu overlay"
        );

        // RoleToken, BuiltinBase, and PaletteEntry menus all build cleanly.
        for target in [
            ThemeCtxTarget::RoleToken(ThemeColorRole::Primary),
            ThemeCtxTarget::BuiltinBase("obsidian".to_string()),
            ThemeCtxTarget::PaletteEntry("brand_gold".to_string()),
        ] {
            st.ctx_target.set(Some(target));
            let menu_view = st.build_context_menu_content();
            let mut menu_tree = lumina::ViewTree::new(menu_view).expect("menu tree");
            menu_tree.compute_layout(400.0, 400.0).expect("layout");
        }

        // Split diff shortcut targets any built-in slug directly.
        st.compare_in_split_diff("nord");
        assert_eq!(st.stage_mode.get_untracked(), ThemeStageMode::SplitDiff);
        assert_eq!(
            st.diff_target.get_untracked(),
            DiffTarget::Builtin("nord".to_string())
        );

        // Pole slot assignment updates dark slot explicitly and switches pole.
        st.set_appearance_mode(AppearanceMode::Adaptive);
        st.select_builtin_for_pole("obsidian", ThemePole::Dark);
        assert_eq!(st.active_pole.get_untracked(), ThemePole::Dark);
        assert_eq!(
            st.project.get_untracked().dark_app_theme,
            Some(AppTheme::Obsidian)
        );
    }
}
