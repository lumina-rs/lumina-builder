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

use lumina::{Signal, Style, View, clone};
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration};
use lumina_ui::widgets::{
    MenuEntry, ScrollController, ToastHost, menu, menu_item, menu_separator, split_view,
};
use lumina_ui::{StateStore, ThemeColorRole, ThemeConfig};

use crate::description::{
    AppTheme, AppearanceMode, HighContrastMode, Project, ProjectCustomTheme, ThemeFileFormat,
};
use crate::edit;
use crate::preferences::{BuilderTheme, LiveAppearance, Settings};
use crate::theme_editor::{
    ContrastAudit, DiffTarget, ThemeDocument, ThemeLayer, ThemePole, WidgetSection,
    base_name_to_app_theme, builtin_display_name, format_color_hex,
};
use crate::undo::UndoStack;

mod helpers;
mod left_pane;
mod right_pane;
mod stage;
#[cfg(test)]
mod tests;

use helpers::copy_text_to_clipboard;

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
    pub(crate) left_width: Signal<f32>,
    pub(crate) right_width: Signal<f32>,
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
    /// Whether the Theme Editor is currently authoring the standard theme or
    /// the project's custom High Contrast companion (`HighContrastMode::Custom`).
    pub active_layer: Signal<ThemeLayer>,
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

    controls: StateStore,

    // Context menu state
    ctx_visible: Signal<bool>,
    ctx_position: Signal<(f32, f32)>,
    ctx_target: Signal<Option<ThemeCtxTarget>>,
    /// Two-step confirmation guard for resetting all custom theme overrides.
    pub(super) reset_armed: Signal<bool>,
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
            active_layer: Signal::new(ThemeLayer::Standard),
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
            controls: StateStore::new(),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
            reset_armed: Signal::new(false),
        }
    }

    /// Dismisses any open Theme workspace context menu.
    pub fn dismiss_context_menu(&self) {
        self.ctx_visible.set(false);
        self.reset_armed.set(false);
    }

    /// Handles Escape in the Theme workspace: closes context menu, then source
    /// drawer, then provenance banner, then temporary builder-chrome preview.
    pub fn handle_escape(&self) {
        if self.ctx_visible.get_untracked() {
            self.ctx_visible.set(false);
        } else if self.show_source_drawer.get_untracked() {
            self.show_source_drawer.set(false);
            self.source_drawer_maximized.set(false);
        } else if self.inspected_target.get_untracked().is_some() {
            self.inspected_target.set(None);
            self.highlighted_role.set(None);
        } else if self.preview_on_builder.get_untracked() {
            self.stop_chrome_preview();
        }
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

    /// Opens the Contrast Health Header focused on a specific `(pole, layer)`
    /// (used when jumping from a Design Lint theme contrast issue).
    pub fn open_contrast_audit_for(&self, pole: ThemePole, layer: ThemeLayer) {
        let proj = self.project.get_untracked();
        if proj.is_adaptive() {
            self.active_pole.set(pole);
            self.sync_app_theme_idx();
        }
        if layer == ThemeLayer::HighContrast
            && proj.high_contrast_mode == HighContrastMode::Custom
            && proj.high_contrast_theme.is_some()
        {
            self.active_layer.set(ThemeLayer::HighContrast);
        } else {
            self.active_layer.set(ThemeLayer::Standard);
        }
        self.open_contrast_audit();
    }

    /// Returns the effective contrast layer for `project` without creating a
    /// reactive dependency. Automatically clamps back to [`ThemeLayer::Standard`]
    /// if the project is not in [`HighContrastMode::Custom`].
    fn effective_layer_untracked(&self, project: &Project) -> ThemeLayer {
        if project.high_contrast_mode == HighContrastMode::Custom
            && self.active_layer.get_untracked() == ThemeLayer::HighContrast
        {
            ThemeLayer::HighContrast
        } else {
            ThemeLayer::Standard
        }
    }

    /// Switches the project's OS High Contrast policy between
    /// [`HighContrastMode::BuiltIn`], [`HighContrastMode::Custom`], and
    /// [`HighContrastMode::Off`].
    ///
    /// Transitions are non-destructive: switching away from `Custom` preserves
    /// `Project::high_contrast_theme` so re-enabling `Custom` restores prior
    /// edits without loss. Entering `Custom` for the first time seeds a clean
    /// WCAG AAA theme (or Light/Dark pair in Follow OS mode) inheriting from
    /// `high_contrast` / `high_contrast_dark` and the project's font family.
    pub fn set_high_contrast_mode(&self, target: HighContrastMode) {
        let project = self.project.get_untracked();
        if project.high_contrast_mode == target {
            return;
        }

        match target {
            HighContrastMode::Custom => {
                let default_fmt = self.shared_settings.borrow().project.default_theme_format;
                let format = project
                    .custom_theme
                    .as_ref()
                    .map_or(default_fmt, |ct| ct.format);
                let font_family = project.custom_theme.as_ref().and_then(|ct| {
                    ThemeDocument::from_source(&ct.name, ct.format, &ct.source)
                        .ok()
                        .and_then(|d| d.font_family)
                });
                let base_name = project
                    .custom_theme
                    .as_ref()
                    .map(|ct| format!("{} High Contrast", ct.name))
                    .unwrap_or_else(|| "High Contrast".to_string());

                let prepared = match project.high_contrast_theme.clone() {
                    Some(existing) => {
                        if project.is_adaptive() && existing.dark_source.is_none() {
                            ensure_hc_adaptive_pair(existing, font_family.clone())
                        } else {
                            Ok(existing)
                        }
                    }
                    None => build_initial_custom_hc(&project, &base_name, format, font_family),
                };

                let Ok(hc_theme) = prepared else {
                    self.toasts
                        .error("Could not initialize custom high-contrast theme");
                    return;
                };

                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.high_contrast_theme = Some(hc_theme);
                    p.high_contrast_mode = HighContrastMode::Custom;
                });
                if committed {
                    self.active_layer.set(ThemeLayer::HighContrast);
                    self.refresh_chrome_preview();
                    self.toasts
                        .success("Enabled Custom High Contrast (editing HC theme)");
                }
            }
            HighContrastMode::BuiltIn => {
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.high_contrast_mode = HighContrastMode::BuiltIn;
                });
                if committed {
                    self.active_layer.set(ThemeLayer::Standard);
                    self.refresh_chrome_preview();
                    self.toasts
                        .info("Using built-in WCAG AAA High Contrast on OS High Contrast");
                }
            }
            HighContrastMode::Off => {
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                    p.high_contrast_mode = HighContrastMode::Off;
                });
                if committed {
                    self.active_layer.set(ThemeLayer::Standard);
                    self.refresh_chrome_preview();
                    self.toasts
                        .info("Disabled OS High Contrast override (keeps standard theme)");
                }
            }
        }
    }

    /// Updates [`Project::follow_system_accent`] as an undoable edit.
    pub fn set_follow_system_accent(&self, enabled: bool) {
        if self.project.get_untracked().follow_system_accent == enabled {
            return;
        }
        edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.follow_system_accent = enabled;
        });
    }

    /// Updates [`Project::follow_system_text_scale`] as an undoable edit.
    pub fn set_follow_system_text_scale(&self, enabled: bool) {
        if self.project.get_untracked().follow_system_text_scale == enabled {
            return;
        }
        edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.follow_system_text_scale = enabled;
        });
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

                    let updated_hc = project
                        .high_contrast_theme
                        .clone()
                        .and_then(|hc| ensure_hc_adaptive_pair(hc, None).ok());

                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.custom_theme = Some(new_custom);
                        p.app_theme = AppTheme::Custom;
                        p.appearance_mode = AppearanceMode::Adaptive;
                        if let Some(hc) = updated_hc {
                            p.high_contrast_theme = Some(hc);
                        }
                    });
                    if committed {
                        self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                        self.active_pole.set(next_pole);
                        self.refresh_chrome_preview();
                        self.toasts.success("Enabled Follow OS (Light + Dark)");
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
                    let updated_hc = project
                        .high_contrast_theme
                        .clone()
                        .and_then(|hc| ensure_hc_adaptive_pair(hc, None).ok());
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.app_theme = light_theme;
                        p.dark_app_theme = Some(dark_theme);
                        p.appearance_mode = AppearanceMode::Adaptive;
                        if let Some(hc) = updated_hc {
                            p.high_contrast_theme = Some(hc);
                        }
                    });
                    if committed {
                        self.active_pole.set(next_pole);
                        self.sync_app_theme_idx();
                        self.refresh_chrome_preview();
                        self.toasts.success("Enabled Follow OS (Light + Dark)");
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
                        if keep_dark
                            && let Some(ref mut hc) = p.high_contrast_theme
                            && let Some(dark_src) = hc.dark_source.take()
                        {
                            let prev_light = std::mem::replace(&mut hc.source, dark_src);
                            hc.dark_source = Some(prev_light);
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
                        self.toasts.info(msg);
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
                    let keep_hc_dark = current_pole == ThemePole::Dark
                        || chosen.color_scheme() == lumina::ColorScheme::Dark;
                    let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                        p.app_theme = chosen;
                        p.appearance_mode = AppearanceMode::Single;
                        if keep_hc_dark
                            && let Some(ref mut hc) = p.high_contrast_theme
                            && let Some(dark_src) = hc.dark_source.take()
                        {
                            let prev_light = std::mem::replace(&mut hc.source, dark_src);
                            hc.dark_source = Some(prev_light);
                        }
                    });
                    if committed {
                        self.app_theme_idx.set(Some(chosen_idx));
                        self.active_pole.set(ThemePole::Light);
                        self.refresh_chrome_preview();
                        self.toasts.info(msg);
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

    pub(crate) fn sync_app_theme_idx(&self) {
        let proj = self.project.get_untracked();
        let dark_pole = self.active_pole.get_untracked() == ThemePole::Dark;
        let idx = proj.active_app_theme_for_pole(dark_pole).index();
        self.app_theme_idx.set(Some(idx));
    }

    pub(crate) fn refresh_chrome_preview(&self) {
        if !self.preview_on_builder.get_untracked() {
            return;
        }
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let layer = self.effective_layer_untracked(&project);
        let (mut doc, _, _) = ThemeDocument::from_project_slot(&project, pole, layer);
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
        let layer = self.effective_layer_untracked(&project);
        let (mut doc, _, _) = ThemeDocument::from_project_slot(&project, pole, layer);
        doc.sync_project_materials(&project.materials);
        let Ok(src) = doc.to_source() else {
            self.toasts.error("Could not serialize theme");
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
                self.toasts
                    .error(format!("Failed to create themes directory: {e}"));
                return;
            }
            let path = dir.join(format!("{slug}.theme.{}", doc.format.ext()));
            if let Err(e) = std::fs::write(&path, &src) {
                self.toasts
                    .error(format!("Failed to write builder theme: {e}"));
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
            self.toasts.success(format!(
                "Applied \u{201C}{}\u{201D} to Builder Chrome",
                doc.name
            ));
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
                self.toasts.success(format!(
                    "Applied \u{201C}{}\u{201D} to Builder Chrome",
                    doc.name
                ));
            }
        }
    }

    // ── Project Mutation Helpers ────────────────────────────────────────────

    /// Loads the active [`ThemeDocument`], applies `mutate`, re-serializes to
    /// sparse TOML/JSON, and commits it onto `Project::custom_theme` (standard
    /// layer, auto-forking from any built-in `AppTheme` on first edit) or
    /// `Project::high_contrast_theme` (when editing custom High Contrast).
    fn edit_doc(&self, mutate: impl FnOnce(&mut ThemeDocument, &ThemeConfig)) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let layer = self.effective_layer_untracked(&project);
        let (mut doc, is_custom, is_paired) =
            ThemeDocument::from_project_slot(&project, pole, layer);
        doc.sync_project_materials(&project.materials);
        let resolved = doc.resolve().unwrap_or_default();
        if !is_custom {
            doc.name = format!("Custom {}", builtin_display_name(&doc.base));
            doc.format = self.shared_settings.borrow().project.default_theme_format;
        }
        mutate(&mut doc, &resolved);

        match layer {
            ThemeLayer::HighContrast => {
                let result = if is_paired && pole == ThemePole::Dark {
                    let (mut light_doc, _, _) = ThemeDocument::from_project_slot(
                        &project,
                        ThemePole::Light,
                        ThemeLayer::HighContrast,
                    );
                    light_doc.sync_project_materials(&project.materials);
                    light_doc.name = doc.name.clone();
                    light_doc.format = doc.format;
                    doc.to_source().and_then(|dark_src| {
                        light_doc.to_project_custom_theme_with_dark(Some(dark_src))
                    })
                } else if is_paired {
                    let existing_dark = project
                        .high_contrast_theme
                        .as_ref()
                        .and_then(|hc| hc.dark_source.clone());
                    let dark_src = match existing_dark {
                        Some(ds) => Ok(ds),
                        None => {
                            let (mut dark_doc, _, _) = ThemeDocument::from_project_slot(
                                &project,
                                ThemePole::Dark,
                                ThemeLayer::HighContrast,
                            );
                            dark_doc.sync_project_materials(&project.materials);
                            dark_doc.name = doc.name.clone();
                            dark_doc.format = doc.format;
                            dark_doc.to_source()
                        }
                    };
                    dark_src.and_then(|ds| doc.to_project_custom_theme_with_dark(Some(ds)))
                } else {
                    let existing_dark = project
                        .high_contrast_theme
                        .as_ref()
                        .and_then(|hc| hc.dark_source.clone());
                    doc.to_project_custom_theme_with_dark(existing_dark)
                };

                match result {
                    Ok(hc_custom) => {
                        let committed =
                            edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                                p.high_contrast_theme = Some(hc_custom);
                                p.high_contrast_mode = HighContrastMode::Custom;
                            });
                        if committed {
                            self.refresh_chrome_preview();
                        }
                    }
                    Err(err) => {
                        self.toasts
                            .error(format!("High-contrast theme update error: {err}"));
                    }
                }
            }
            ThemeLayer::Standard => {
                let result = if is_paired && pole == ThemePole::Dark {
                    let (mut light_doc, _, _) =
                        ThemeDocument::from_project_pole(&project, ThemePole::Light);
                    light_doc.sync_project_materials(&project.materials);
                    light_doc.name = doc.name.clone();
                    light_doc.format = doc.format;
                    doc.to_source().and_then(|dark_src| {
                        light_doc.to_project_custom_theme_with_dark(Some(dark_src))
                    })
                } else if is_paired && !is_custom {
                    // Auto-forking a built-in Adaptive theme from the Light pole:
                    // preserve the paired built-in Dark theme as `dark_source` too.
                    let (mut dark_doc, _, _) =
                        ThemeDocument::from_project_pole(&project, ThemePole::Dark);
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
                        let committed =
                            edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                                p.custom_theme = Some(custom);
                                p.app_theme = AppTheme::Custom;
                            });
                        if committed {
                            self.app_theme_idx.set(Some(AppTheme::Custom.index()));
                            self.refresh_chrome_preview();
                        }
                    }
                    Err(err) => {
                        self.toasts.error(format!("Theme update error: {err}"));
                    }
                }
            }
        }
    }

    /// Selects a built-in theme directly on the project (read-only preview until
    /// edited, matching the Materials preset workflow).
    ///
    /// In [`AppearanceMode::Adaptive`] (`Follow OS`), behaves consistently with
    /// the status-bar theme picker: routes light themes to the Light mode and
    /// dark themes to the Dark mode (advancing the paired companion when on a
    /// default family pair) and switches the active preview pole to match.
    /// Explicit cross-polarity overrides remain available via right-click
    /// (`Use for Light Mode` / `Use for Dark Mode`).
    fn select_builtin(&self, slug: &str) {
        let Some(app_theme) = base_name_to_app_theme(slug) else {
            return;
        };
        self.reset_armed.set(false);
        let project = self.project.get_untracked();
        let prev_light = project.app_theme.clone();
        let prev_dark = project.effective_dark_app_theme();
        if project.is_adaptive() {
            let target_pole = match app_theme.color_scheme() {
                lumina::ColorScheme::Dark => ThemePole::Dark,
                lumina::ColorScheme::Light => ThemePole::Light,
            };
            let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                p.set_adaptive_builtin_theme(app_theme.clone());
            });
            self.active_pole.set(target_pole);
            if committed {
                self.sync_app_theme_idx();
                self.refresh_chrome_preview();
                let updated = self.project.get_untracked();
                let new_light = updated.app_theme.clone();
                let new_dark = updated.effective_dark_app_theme();
                if new_light != prev_light && new_dark != prev_dark {
                    self.toasts.info(format!(
                        "Paired theme: {} / {}",
                        new_light.name(),
                        new_dark.name()
                    ));
                }
            }
            return;
        }
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.app_theme = app_theme.clone();
        });
        if committed {
            self.sync_app_theme_idx();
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
            self.active_pole.set(pole);
            self.sync_app_theme_idx();
            self.refresh_chrome_preview();
        }
    }

    /// Switches to Split Diff comparing the active theme against `slug`.
    fn compare_in_split_diff(&self, slug: &str) {
        let target = DiffTarget::Builtin(slug.to_string());
        let _ = self.controls.select("diff_target", target.to_index());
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
                    self.toasts.success(format!(
                        "Copied theme \u{201C}{}\u{201D} into project",
                        builtin_display_name(slug)
                    ));
                }
            }
            Err(err) => {
                self.toasts
                    .error(format!("Could not customize theme: {err}"));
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
        self.toasts.success("Copied theme into project");
    }

    /// Resets all sparse overrides on the active custom theme back to its base.
    fn reset_overrides(&self) {
        self.edit_doc(|doc, _| {
            doc.reset_all_overrides();
        });
        self.toasts.info("Reset theme overrides to base");
    }

    /// Copies the sparse TOML or JSON source of the active theme to the clipboard.
    fn copy_source(&self) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let layer = self.effective_layer_untracked(&project);
        let (doc, _, _) = ThemeDocument::from_project_slot(&project, pole, layer);
        match doc.to_source() {
            Ok(src) => copy_text_to_clipboard(
                &src,
                &self.toasts,
                &format!("{} ({})", doc.name, doc.format.ext().to_uppercase()),
            ),
            Err(err) => {
                self.toasts
                    .error(format!("Failed to serialize theme: {err}"));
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
        let view = self.clone();
        lumina::FileDialog::present_open_file(cfg, move |path| {
            let Some(path) = path else {
                return;
            };
            let Ok(content) = std::fs::read_to_string(&path) else {
                view.toasts.error("Could not read theme file");
                return;
            };
            let format = ThemeFileFormat::detect(&content, path.to_str());
            let fallback_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Imported Theme");
            match ThemeDocument::from_source(fallback_name, format, &content) {
                Ok(doc) => {
                    let project = view.project.get_untracked();
                    let layer = view.effective_layer_untracked(&project);
                    let pole = view.active_pole.get_untracked();
                    if layer == ThemeLayer::HighContrast {
                        let is_paired = project.is_adaptive();
                        let result = if is_paired && pole == ThemePole::Dark {
                            let (light_doc, _, _) = ThemeDocument::from_project_slot(
                                &project,
                                ThemePole::Light,
                                ThemeLayer::HighContrast,
                            );
                            doc.to_source().and_then(|dark_src| {
                                light_doc.to_project_custom_theme_with_dark(Some(dark_src))
                            })
                        } else {
                            let existing_dark = project
                                .high_contrast_theme
                                .as_ref()
                                .and_then(|hc| hc.dark_source.clone());
                            doc.to_project_custom_theme_with_dark(existing_dark)
                        };
                        if let Ok(hc_custom) = result {
                            let display_name = hc_custom.name.clone();
                            let committed =
                                edit::commit(&view.project, &view.undo, &view.toasts, |p| {
                                    p.high_contrast_theme = Some(hc_custom);
                                    p.high_contrast_mode = HighContrastMode::Custom;
                                });
                            if committed {
                                view.refresh_chrome_preview();
                                view.toasts.success(format!(
                                    "Imported high-contrast theme \u{201C}{display_name}\u{201D}"
                                ));
                            }
                        }
                    } else if let Ok(custom) = doc.to_project_custom_theme_with_dark(None) {
                        let display_name = custom.name.clone();
                        let committed =
                            edit::commit(&view.project, &view.undo, &view.toasts, |p| {
                                p.custom_theme = Some(custom);
                                p.app_theme = AppTheme::Custom;
                            });
                        if committed {
                            view.app_theme_idx.set(Some(AppTheme::Custom.index()));
                            view.toasts
                                .success(format!("Imported theme \u{201C}{display_name}\u{201D}"));
                        }
                    }
                }
                Err(err) => {
                    view.toasts.error(format!("Invalid theme file: {err}"));
                }
            }
        });
    }

    /// Exports the active sparse theme document to a `.theme.toml` or `.theme.json` file.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_file(&self) {
        let project = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        let layer = self.effective_layer_untracked(&project);
        let (mut doc, _, is_adaptive) = ThemeDocument::from_project_slot(&project, pole, layer);
        let slug: String = doc
            .name
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let slug = slug.trim_matches('-');
        let slug = if slug.is_empty() { "theme" } else { slug };
        let suffix = match (layer, is_adaptive && pole == ThemePole::Dark) {
            (ThemeLayer::HighContrast, true) => "-hc-dark",
            (ThemeLayer::HighContrast, false) => "-hc",
            (ThemeLayer::Standard, true) => "-dark",
            (ThemeLayer::Standard, false) => "",
        };
        let cfg = lumina::FileDialogConfig::new()
            .title("Export Theme")
            .default_name(format!("{slug}{suffix}.theme.{}", doc.format.ext()))
            .filter(lumina::FileFilter::new("TOML Theme", &["toml"]))
            .filter(lumina::FileFilter::new("JSON Theme", &["json"]));
        let toasts = self.toasts.clone();
        lumina::FileDialog::present_save_file(cfg, move |path| {
            let Some(path) = path else {
                return;
            };
            doc.format = ThemeFileFormat::detect("", path.to_str());
            match doc
                .to_source()
                .and_then(|src| std::fs::write(&path, src).map_err(|e| format!("Write error: {e}")))
            {
                Ok(()) => {
                    toasts.success(format!("Exported theme to {}", path.display()));
                }
                Err(err) => {
                    toasts.error(err);
                }
            }
        });
    }

    // ── Top-Level Build ─────────────────────────────────────────────────────

    /// Builds the full 3-pane Theme Editor workspace view.
    pub fn build(&self) -> View {
        let project = self.project.get();
        let raw_pole = self.active_pole.get();
        let raw_layer = self.active_layer.get();
        let active_layer = if project.high_contrast_mode == HighContrastMode::Custom
            && raw_layer == ThemeLayer::HighContrast
        {
            ThemeLayer::HighContrast
        } else {
            ThemeLayer::Standard
        };
        let (mut doc, is_custom, is_paired) =
            ThemeDocument::from_project_slot(&project, raw_pole, active_layer);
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
            let (mut other_doc, _, _) =
                ThemeDocument::from_project_slot(&project, other_pole, active_layer);
            other_doc.sync_project_materials(&project.materials);
            other_doc.resolve().ok()
        } else {
            None
        };
        let audit = ContrastAudit::evaluate_for_layer(&resolved, active_layer);

        let show_left = self.show_left_pane.get();
        let show_right = self.show_right_pane.get();

        let center_stage = self.build_center_stage(
            &project,
            &doc,
            &resolved,
            companion_cfg.as_ref(),
            active_pole,
        );

        let left_pane = self.build_left_pane(
            &project,
            &doc,
            is_custom,
            is_paired,
            active_pole,
            active_layer,
        );
        let right_pane = self.build_right_pane(
            &project,
            &doc,
            &resolved,
            &audit,
            is_paired,
            active_pole,
            active_layer,
        );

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
        let content: Rc<dyn Fn() -> View> = Rc::new(clone!([self => st], move || {
            st.build_context_menu_content()
        }));
        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.ctx_visible.clone(),
            self.ctx_position.clone(),
            content,
        ))
    }

    fn build_context_menu_content(&self) -> View {
        let close_signal = self.ctx_visible.clone();
        let target = self.ctx_target.get_untracked();
        let project = self.project.get_untracked();
        let raw_pole = self.active_pole.get_untracked();
        let active_layer = self.effective_layer_untracked(&project);
        let (mut doc, is_custom, is_paired) =
            ThemeDocument::from_project_slot(&project, raw_pole, active_layer);
        doc.sync_project_materials(&project.materials);
        let resolved = doc.resolve().unwrap_or_default();

        let items: Vec<MenuEntry> = match target {
            Some(ThemeCtxTarget::RoleToken(role)) => {
                let color = role.get(&resolved.colors);
                let hex = format_color_hex(color);
                let overridden = doc.has_color_override(role);
                let pal_ref = doc.color_palette_ref(role).map(str::to_string);

                let mut entries: Vec<MenuEntry> = vec![
                    menu_item(format!("Copy Hex ({hex})"))
                        .action(clone!([hex, self.toasts => toasts], move || {
                            copy_text_to_clipboard(&hex, &toasts, role.label());
                        }))
                        .into(),
                ];

                if !doc.palette.is_empty() {
                    let mut pal_entries: Vec<MenuEntry> = doc
                        .palette
                        .keys()
                        .map(|pal_name| {
                            menu_item(format!("${pal_name}"))
                                .checked(pal_ref.as_deref() == Some(pal_name.as_str()))
                                .action(clone!([self => st, pal_name => key], move || {
                                    st.edit_doc(|d, _| d.set_color_palette_ref(role, &key));
                                }))
                                .into()
                        })
                        .collect();
                    if pal_ref.is_some() {
                        pal_entries.push(menu_separator());
                        pal_entries.push(
                            menu_item("Unlink (Keep Color)")
                                .action(clone!([self => st], move || {
                                    st.edit_doc(|d, _| d.set_color_override(role, color));
                                }))
                                .into(),
                        );
                    }
                    entries.push(menu_item("Bind to Palette").submenu(pal_entries).into());
                }

                entries.push(menu_separator());
                entries.push(
                    menu_item("Reset to Base")
                        .disabled(!overridden)
                        .action(clone!([self => st], move || {
                            st.edit_doc(|d, _| d.clear_color_override(role));
                        }))
                        .into(),
                );
                entries
            }
            Some(ThemeCtxTarget::BuiltinBase(slug)) => {
                let mut entries: Vec<MenuEntry> = Vec::new();
                if is_custom {
                    let is_base = doc.base == slug;
                    entries.push(
                        menu_item("Use as Base Theme")
                            .disabled(is_base)
                            .action(clone!([self => st, slug], move || {
                                st.edit_doc(|d, _| d.base = slug.clone());
                            }))
                            .into(),
                    );
                    entries.push(menu_separator());
                } else if is_paired {
                    let target_app = base_name_to_app_theme(&slug);
                    let is_light_slot = target_app.as_ref() == Some(&project.app_theme);
                    let is_dark_slot =
                        target_app.as_ref() == Some(&project.effective_dark_app_theme());
                    entries.push(
                        menu_item("Use as Light Slot")
                            .disabled(is_light_slot)
                            .action(clone!([self => st, slug], move || {
                                st.select_builtin_for_pole(&slug, ThemePole::Light)
                            }))
                            .into(),
                    );
                    entries.push(
                        menu_item("Use as Dark Slot")
                            .disabled(is_dark_slot)
                            .action(clone!([self => st, slug], move || {
                                st.select_builtin_for_pole(&slug, ThemePole::Dark)
                            }))
                            .into(),
                    );
                    entries.push(menu_separator());
                }

                entries.push(
                    menu_item("Compare in Split Diff")
                        .action(clone!([self => st, slug], move || {
                            st.compare_in_split_diff(&slug)
                        }))
                        .into(),
                );

                if !is_custom {
                    entries.push(
                        menu_item("Customize in Project")
                            .action(clone!([self => st], move || {
                                st.fork_builtin_to_custom(&slug)
                            }))
                            .into(),
                    );
                }
                entries
            }
            Some(ThemeCtxTarget::PaletteEntry(name)) => {
                if let Some(&color) = doc.palette.get(&name) {
                    let hex = format_color_hex(color);
                    let ref_text = format!("${name}");

                    vec![
                        menu_item(format!("Copy Hex ({hex})"))
                            .action(clone!([hex, self.toasts => toasts, ref_text], move || {
                                copy_text_to_clipboard(&hex, &toasts, &ref_text);
                            }))
                            .into(),
                        menu_item(format!("Copy Reference ({ref_text})"))
                            .action(clone!([ref_text, self.toasts => toasts], move || {
                                copy_text_to_clipboard(&ref_text, &toasts, &ref_text);
                            }))
                            .into(),
                        menu_separator(),
                        menu_item("Delete")
                            .action(clone!([self => st], move || {
                                st.edit_doc(|d, _| d.remove_palette_entry(&name));
                            }))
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

/// Builds an initial custom high-contrast [`ProjectCustomTheme`] matching
/// `project`'s appearance mode (`Single` vs `Adaptive`) and polarity.
fn build_initial_custom_hc(
    project: &Project,
    name: &str,
    format: ThemeFileFormat,
    font_family: Option<String>,
) -> Result<ProjectCustomTheme, String> {
    if project.is_adaptive() {
        let light = ThemeDocument::starter_high_contrast(name, format, font_family.clone(), false);
        let dark = ThemeDocument::starter_high_contrast(name, format, font_family, true);
        let dark_src = dark.to_source()?;
        light.to_project_custom_theme_with_dark(Some(dark_src))
    } else {
        let dark = project.active_color_scheme() == lumina::ColorScheme::Dark;
        let doc = ThemeDocument::starter_high_contrast(name, format, font_family, dark);
        doc.to_project_custom_theme_with_dark(None)
    }
}

/// Ensures an existing custom high-contrast theme has both Light (`source`)
/// and Dark (`dark_source`) poles populated when entering `AppearanceMode::Adaptive`.
fn ensure_hc_adaptive_pair(
    existing: ProjectCustomTheme,
    fallback_font: Option<String>,
) -> Result<ProjectCustomTheme, String> {
    let primary_scheme = Project::classify_custom_source_scheme(&existing.source, existing.format);
    let cached_scheme = existing
        .dark_source
        .as_deref()
        .map(|ds| Project::classify_custom_source_scheme(ds, existing.format));
    let font_family = ThemeDocument::from_source(&existing.name, existing.format, &existing.source)
        .ok()
        .and_then(|d| d.font_family)
        .or(fallback_font);

    if primary_scheme == lumina::ColorScheme::Dark {
        let light_src = if cached_scheme == Some(lumina::ColorScheme::Light) {
            existing.dark_source.clone().unwrap_or_default()
        } else {
            ThemeDocument::starter_high_contrast(
                &existing.name,
                existing.format,
                font_family,
                false,
            )
            .to_source()?
        };
        Ok(ProjectCustomTheme {
            name: existing.name,
            format: existing.format,
            source: light_src,
            dark_source: Some(existing.source),
        })
    } else {
        let dark_src = if cached_scheme == Some(lumina::ColorScheme::Dark) {
            existing.dark_source.clone().unwrap_or_default()
        } else {
            ThemeDocument::starter_high_contrast(&existing.name, existing.format, font_family, true)
                .to_source()?
        };
        Ok(ProjectCustomTheme {
            name: existing.name,
            format: existing.format,
            source: existing.source,
            dark_source: Some(dark_src),
        })
    }
}
