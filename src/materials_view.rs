//! Dedicated Materials Workspace View (§1.15).
//!
//! Optical materials (blur, refraction, fresnel, vibrancy) need a generous,
//! interactive stage over real backdrops rather than a tiny inspector swatch.
//! This module implements the top-level **Materials** workspace mode alongside
//! **Screens**:
//!
//! - **Left pane**: Project Materials (create, duplicate, inline rename,
//!   delete with usage clearing, usage count badges that jump back to the
//!   using widget) + grouped Built-in Presets browser (read-only preview with
//!   auto-fork into the project on first edit).
//! - **Center stage**: `glass_workshop`-style interactive preview with a
//!   draggable + rotatable preview card (rounded rect or ellipse, resizable
//!   corner radius) over switchable test backdrops including the user's
//!   **Current Screen**, Color Shapes, Document Text, Checkerboard, Light/Dark
//!   surfaces, and a native custom image picker.
//! - **Right pane**: Grouped `disclosure_group` controls for Backdrop Blur,
//!   Displacement, Surface & Lighting (with `xy_pad` light source), Bevel &
//!   Border, and Shape & Shadows, plus a sticky **"Copy Rust"** button backed
//!   by the exact same emitter as `ui.rs` export.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

#[cfg(test)]
use lumina::Role;
use lumina::{
    AlignItems, BackdropConfig, BlurAlgorithm, BlurRamp, Color, CursorStyle, DisplacementShape,
    EventResult, FontWeight, JustifyContent, Key, KeyEvent, LightingMode, Material, MaterialBorder,
    MaterialConfig, MaterialGradient, MaterialGradientKind, Overflow, PointerEvent, Radius, Shadow,
    ShadowMode, Signal, Space, Style, SurfaceEffect, View, clone,
};
use lumina_ui::StateStore;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
use lumina_ui::theme::{StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ColorSwatchState, ControlSize, HandleVisibility, MenuEntry,
    NumberInputState, ScrollAxis, ScrollController, SelectState, TextFieldState, ToastHost,
    color_swatch, disclosure_group, interactive_surface, menu, menu_item, menu_separator,
    number_input, rotatable, scroll_view, segmented_control_controlled, select_with_state, slider,
    split_view, with_control_size, xy_pad,
};

use crate::description::{
    MaterialDef, MaterialPreset, MaterialPresetCategory, MaterialRef, Project,
};
use crate::edit;
use crate::materials::{
    border_is_uniform, delete_material, emit_copy_rust_snippet, material_usages,
    prominent_border_edge, rename_material, unique_material_name,
};
use crate::undo::UndoStack;
use crate::validation::{
    BRIGHTNESS, Bounds, DISPLACEMENT_IOR, FILL_ANGLE, FRESNEL_INTENSITY, NON_NEGATIVE, NUMBER,
    SPECULAR_POWER, UNIT,
};

// =============================================================================
// Workspace Mode & Selection
// =============================================================================

/// Top-level workspace mode in Lumina Builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMode {
    /// Design screens, layout trees, and widget properties.
    #[default]
    Screens,
    /// Visualize and configure screen-to-screen navigation flows and transitions.
    Flow,
    /// Design and audit the project's theme visually (DNA, semantic tokens, specimen).
    Theme,
    /// Author reusable optical materials on an interactive stage.
    Materials,
    /// Build, bundle, and distribute native application packages via cargo-ship.
    Distribute,
}

impl WorkspaceMode {
    /// All top-level workspace modes in toolbar order.
    pub const ALL: [Self; 5] = [
        Self::Screens,
        Self::Flow,
        Self::Theme,
        Self::Materials,
        Self::Distribute,
    ];

    /// Stable lowercase identifier for settings persistence and widget keys.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Screens => "screens",
            Self::Flow => "flow",
            Self::Theme => "theme",
            Self::Materials => "materials",
            Self::Distribute => "distribute",
        }
    }

    /// Human-readable workspace label matching the toolbar switcher.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Screens => "Screens",
            Self::Flow => "Flow",
            Self::Theme => "Theme",
            Self::Materials => "Materials",
            Self::Distribute => "Distribute",
        }
    }

    /// 1-based position in the five-view workflow (`Screens` = 1 .. `Distribute` = 5).
    pub const fn step_number(self) -> usize {
        match self {
            Self::Screens => 1,
            Self::Flow => 2,
            Self::Theme => 3,
            Self::Materials => 4,
            Self::Distribute => 5,
        }
    }
}

/// Which material is currently active in the Materials workspace view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaterialSelection {
    /// A named material stored in `Project::materials`.
    Named(String),
    /// A read-only built-in engine preset. Editing any parameter auto-forks it
    /// into `Project::materials` and switches selection to `Named(...)`.
    Preset(MaterialPreset),
    /// A one-off inline material stored on a specific widget node.
    Inline { screen_idx: usize, node_id: String },
}

/// Preview card geometry on the center stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardShape {
    #[default]
    RoundedRect,
    Ellipse,
}

/// Encoded image bytes for a custom stage backdrop.
#[derive(Clone)]
pub struct StageImage {
    pub data: Arc<[u8]>,
    pub hash: u64,
}

impl StageImage {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn new(data: impl Into<Arc<[u8]>>) -> Self {
        use std::hash::{Hash, Hasher};
        let data: Arc<[u8]> = data.into();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        data.hash(&mut hasher);
        Self {
            hash: hasher.finish(),
            data,
        }
    }
}

impl PartialEq for StageImage {
    fn eq(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}

/// Switchable test backdrop behind the preview card.
#[derive(Clone, PartialEq)]
pub enum StageBackdrop {
    /// Renders the user's active project screen behind the card.
    CurrentScreen,
    /// High-contrast geometric color composition for judging blur & refraction.
    ColorShapes,
    /// Dense body typography for checking glass readability.
    TextDocument,
    /// Classic 20px checkerboard for inspecting optical distortion.
    Checkerboard,
    /// Clean neutral light studio backdrop.
    LightSurface,
    /// Clean neutral dark studio backdrop.
    DarkSurface,
    /// User-selected image file (native).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Image(StageImage),
}

impl StageBackdrop {
    const LABELS: &'static [&'static str] = &[
        "Current Screen",
        "Color Shapes",
        "Document Text",
        "Checkerboard",
        "Light Surface",
        "Dark Surface",
    ];

    fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::CurrentScreen,
            1 => Self::ColorShapes,
            2 => Self::TextDocument,
            3 => Self::Checkerboard,
            4 => Self::LightSurface,
            5 => Self::DarkSurface,
            _ => Self::ColorShapes,
        }
    }

    fn index(&self) -> Option<usize> {
        match self {
            Self::CurrentScreen => Some(0),
            Self::ColorShapes => Some(1),
            Self::TextDocument => Some(2),
            Self::Checkerboard => Some(3),
            Self::LightSurface => Some(4),
            Self::DarkSurface => Some(5),
            Self::Image(_) => None,
        }
    }
}

/// Active pointer drag gesture on the preview card.
#[derive(Debug, Clone, Copy)]
struct CardDrag {
    start_pointer: [f32; 2],
    start_pos: [f32; 2],
    active: bool,
}

const DRAG_SLOP_PX: f32 = 4.0;
const DEFAULT_CARD_X: f32 = 220.0;
const DEFAULT_CARD_Y: f32 = 160.0;
const DEFAULT_CARD_W: f32 = 300.0;
const DEFAULT_CARD_H: f32 = 200.0;
const DEFAULT_CARD_RADIUS: f32 = 24.0;

/// Target item for the Materials workspace context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MaterialCtxTarget {
    Named(String),
    Preset(MaterialPreset),
}

// =============================================================================
// MaterialsViewState
// =============================================================================

/// Reactive state for the dedicated Materials workspace view.
#[derive(Clone)]
pub struct MaterialsViewState {
    pub project: Signal<Project>,
    pub active_screen: Signal<usize>,
    pub workspace_mode: Signal<WorkspaceMode>,
    pub canvas_selection: Signal<HashSet<String>>,
    pub undo: Rc<RefCell<UndoStack>>,
    pub toasts: ToastHost,
    pub actions: lumina_ui::ActionRegistry,

    /// Currently active material in the Materials view.
    pub selected: Signal<MaterialSelection>,
    /// Named material currently being inline-renamed in the left pane.
    renaming: Signal<Option<String>>,
    rename_buffer: TextFieldState,
    /// Named material awaiting two-step delete confirmation in the left pane.
    pending_delete: Signal<Option<String>>,

    // Context menu state
    ctx_visible: Signal<bool>,
    ctx_position: Signal<(f32, f32)>,
    ctx_target: Signal<Option<MaterialCtxTarget>>,

    // Stage state
    pub backdrop: Signal<StageBackdrop>,
    backdrop_select: SelectState,
    pub card_shape: Signal<CardShape>,
    pub card_x: Signal<f32>,
    pub card_y: Signal<f32>,
    pub card_radius: NumberInputState,
    pub card_angle: Signal<f32>,
    drag: Rc<RefCell<Option<CardDrag>>>,

    // Split & scroll state
    pub(crate) outer_ratio: Signal<f32>,
    pub(crate) inner_ratio: Signal<f32>,
    left_scroll: ScrollController,
    right_scroll: ScrollController,

    // Disclosure group expansion states
    sec_surface_fill: Signal<bool>,
    sec_backdrop: Signal<bool>,
    sec_displacement: Signal<bool>,
    sec_lighting: Signal<bool>,
    sec_bevel_border: Signal<bool>,
    sec_shape_shadows: Signal<bool>,

    // Border editor mode (`false` = uniform All, `true` = Per Edge).
    border_per_edge: Signal<bool>,
    last_synced_selection: Rc<RefCell<Option<MaterialSelection>>>,

    // Right-pane persistent controls
    controls: StateStore,
}

impl MaterialsViewState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        workspace_mode: Signal<WorkspaceMode>,
        canvas_selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        let initial_sel = {
            let proj = project.get_untracked();
            match proj.materials.keys().next() {
                Some(name) => MaterialSelection::Named(name.clone()),
                None => MaterialSelection::Preset(MaterialPreset::RefractiveLens),
            }
        };
        Self {
            project,
            active_screen,
            workspace_mode,
            canvas_selection,
            undo,
            toasts,
            actions: crate::keybindings::default_registry(),
            selected: Signal::new(initial_sel),
            renaming: Signal::new(None),
            rename_buffer: TextFieldState::new(""),
            pending_delete: Signal::new(None),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
            backdrop: Signal::new(StageBackdrop::ColorShapes),
            backdrop_select: SelectState::new(Some(1)),
            card_shape: Signal::new(CardShape::RoundedRect),
            card_x: Signal::new(DEFAULT_CARD_X),
            card_y: Signal::new(DEFAULT_CARD_Y),
            card_radius: NumberInputState::new(DEFAULT_CARD_RADIUS),
            card_angle: Signal::new(0.0),
            drag: Rc::new(RefCell::new(None)),
            outer_ratio: Signal::new(0.21),
            inner_ratio: Signal::new(0.64),
            left_scroll: ScrollController::new(0.0, 0.0).key_prefix("mat-left"),
            right_scroll: ScrollController::new(0.0, 0.0).key_prefix("mat-right"),
            sec_surface_fill: Signal::new(true),
            sec_backdrop: Signal::new(true),
            sec_displacement: Signal::new(false),
            sec_lighting: Signal::new(true),
            sec_bevel_border: Signal::new(false),
            sec_shape_shadows: Signal::new(false),
            border_per_edge: Signal::new(false),
            last_synced_selection: Rc::new(RefCell::new(None)),
            controls: StateStore::new(),
        }
    }

    /// Connects the Materials view to the shared live `ActionRegistry` for dynamic shortcut hints.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
    }

    /// Switches the workspace to Materials mode and focuses the given material
    /// reference (invoked by the Widget Inspector's "Edit in Materials" action).
    pub fn open_for_ref(&self, mat_ref: &MaterialRef, screen_idx: usize, node_id: &str) {
        let sel = match mat_ref {
            MaterialRef::Named(name) => MaterialSelection::Named(name.clone()),
            MaterialRef::Preset(preset) => MaterialSelection::Preset(*preset),
            MaterialRef::Inline(_) => MaterialSelection::Inline {
                screen_idx,
                node_id: node_id.to_string(),
            },
        };
        self.selected.set(sel);
        self.workspace_mode.set(WorkspaceMode::Materials);
    }

    /// Resets the preview card position, rotation, and corner radius.
    pub fn reset_stage_card(&self) {
        self.card_x.set(DEFAULT_CARD_X);
        self.card_y.set(DEFAULT_CARD_Y);
        self.card_angle.set(0.0);
        self.card_radius.set(DEFAULT_CARD_RADIUS);
        self.card_shape.set(CardShape::RoundedRect);
    }

    /// Resolves the active selection against `project` into `(title, config,
    /// preset_if_readonly, is_named)`.
    pub fn resolve_active(
        &self,
        project: &Project,
    ) -> (String, MaterialConfig, Option<MaterialPreset>, bool) {
        let scheme = project.active_color_scheme();
        match self.selected.get() {
            MaterialSelection::Named(name) => match project.materials.get(&name) {
                Some(def) => (name, def.config.clone(), None, true),
                None => {
                    let fallback = MaterialPreset::RefractiveLens;
                    (
                        fallback.label().to_string(),
                        fallback.to_config(scheme),
                        Some(fallback),
                        false,
                    )
                }
            },
            MaterialSelection::Preset(preset) => (
                preset.label().to_string(),
                preset.to_config(scheme),
                Some(preset),
                false,
            ),
            MaterialSelection::Inline {
                screen_idx,
                node_id,
            } => {
                let inline_cfg = project
                    .screens
                    .get(screen_idx)
                    .and_then(|s| s.root.find_node(&node_id))
                    .and_then(|n| match &n.style.material {
                        Some(MaterialRef::Inline(def)) => {
                            Some((format!("{} (Inline)", n.display_name()), def.config.clone()))
                        }
                        _ => None,
                    });
                match inline_cfg {
                    Some((title, cfg)) => (title, cfg, None, false),
                    None => {
                        let fallback = MaterialPreset::RefractiveLens;
                        (
                            fallback.label().to_string(),
                            fallback.to_config(scheme),
                            Some(fallback),
                            false,
                        )
                    }
                }
            }
        }
    }

    /// Mutates the active material's [`MaterialConfig`] as one undoable edit.
    ///
    /// If the active selection is a read-only built-in preset, automatically
    /// forks it into `Project::materials` (recording `base_preset`), switches
    /// selection to the new named material, and notifies via a brief toast.
    pub fn mutate_active(&self, edit_cfg: impl FnOnce(&mut MaterialConfig)) {
        let sel = self.selected.get_untracked();
        match sel {
            MaterialSelection::Named(name) => {
                edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
                    if let Some(def) = proj.materials.get_mut(&name) {
                        edit_cfg(&mut def.config);
                    }
                });
            }
            MaterialSelection::Preset(preset) => {
                let mut created_name: Option<String> = None;
                let committed = edit::commit(&self.project, &self.undo, &self.toasts, |proj| {
                    let scheme = proj.active_color_scheme();
                    let mut def = preset.to_def(scheme);
                    edit_cfg(&mut def.config);
                    let name = unique_material_name(&proj.materials, preset.label());
                    proj.materials.insert(name.clone(), def);
                    created_name = Some(name);
                });
                if committed && let Some(name) = created_name {
                    self.selected.set(MaterialSelection::Named(name.clone()));
                    self.toasts.info(format!(
                        "Created \u{201C}{name}\u{201D} from {}",
                        preset.label()
                    ));
                }
            }
            MaterialSelection::Inline {
                screen_idx,
                node_id,
            } => {
                edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
                    if let Some(screen) = proj.screens.get_mut(screen_idx)
                        && let Some(node) = screen.root.find_node_mut(&node_id)
                        && let Some(MaterialRef::Inline(def)) = &mut node.style.material
                    {
                        edit_cfg(&mut def.config);
                    }
                });
            }
        }
    }

    /// Creates a new named material in `Project::materials` (from blank frosted
    /// glass or from a preset) and selects it.
    pub fn create_material(&self, base_name: &str, def: MaterialDef) -> Option<String> {
        let mut created = None;
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |proj| {
            let name = unique_material_name(&proj.materials, base_name);
            proj.materials.insert(name.clone(), def);
            created = Some(name);
        });
        if committed && let Some(ref name) = created {
            self.selected.set(MaterialSelection::Named(name.clone()));
        }
        created
    }

    /// Duplicates a named project material and selects the copy.
    pub fn duplicate_named(&self, source_name: &str) {
        let proj = self.project.get_untracked();
        let Some(def) = proj.materials.get(source_name).cloned() else {
            return;
        };
        let copy_stem = format!("{source_name} Copy");
        let _ = self.create_material(&copy_stem, def);
    }

    /// Forks a built-in preset explicitly into `Project::materials`.
    pub fn fork_preset(&self, preset: MaterialPreset) {
        let scheme = self.project.get_untracked().active_color_scheme();
        let def = preset.to_def(scheme);
        if let Some(name) = self.create_material(preset.label(), def) {
            self.toasts
                .success(format!("Saved \u{201C}{name}\u{201D} to project"));
        }
    }

    /// Deletes a named project material and clears any references across screens.
    pub fn delete_named(&self, name: &str) {
        let target = name.to_string();
        let mut cleared = 0_usize;
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |proj| {
            cleared = delete_material(proj, &target);
        });
        if committed {
            self.pending_delete.set(None);
            if matches!(self.selected.get_untracked(), MaterialSelection::Named(ref n) if n == name)
            {
                let next = self
                    .project
                    .get_untracked()
                    .materials
                    .keys()
                    .next()
                    .cloned()
                    .map(MaterialSelection::Named)
                    .unwrap_or(MaterialSelection::Preset(MaterialPreset::RefractiveLens));
                self.selected.set(next);
            }
            self.toasts.info(self.format_delete_toast(name, cleared));
        }
    }

    fn format_delete_toast(&self, name: &str, cleared: usize) -> String {
        let undo_sc = self
            .actions
            .shortcut_display(crate::keybindings::EDIT_UNDO)
            .unwrap_or_else(|| crate::shortcuts::undo().display());
        if cleared > 0 {
            format!(
                "Deleted \u{201C}{name}\u{201D} (cleared from {cleared} widget{}) — press {undo_sc} to undo",
                if cleared == 1 { "" } else { "s" }
            )
        } else {
            format!("Deleted \u{201C}{name}\u{201D} — press {undo_sc} to undo")
        }
    }

    /// Begins inline renaming of a named project material.
    fn start_rename(&self, name: &str) {
        self.rename_buffer.set(name);
        self.renaming.set(Some(name.to_string()));
    }

    /// Commits an active inline rename.
    fn commit_rename(&self) {
        let Some(old_name) = self.renaming.get_untracked() else {
            return;
        };
        let new_name = self.rename_buffer.get_untracked().trim().to_string();
        self.renaming.set(None);
        if new_name.is_empty() || new_name == old_name {
            return;
        }
        let mut renamed = false;
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |proj| {
            renamed = rename_material(proj, &old_name, &new_name);
        });
        if committed && renamed {
            if matches!(self.selected.get_untracked(), MaterialSelection::Named(ref n) if n == &old_name)
            {
                self.selected.set(MaterialSelection::Named(new_name));
            }
        } else if !renamed {
            self.toasts.warning(format!(
                "A material named \u{201C}{new_name}\u{201D} already exists"
            ));
        }
    }

    /// Dismisses any open Materials workspace context menu.
    pub fn dismiss_context_menu(&self) {
        self.ctx_visible.set(false);
    }

    /// Handles Escape in the Materials workspace: closes context menu or cancels inline rename.
    pub fn handle_escape(&self) {
        if self.ctx_visible.get_untracked() {
            self.ctx_visible.set(false);
        } else if self.renaming.get_untracked().is_some() {
            self.renaming.set(None);
        }
    }

    /// Deletes the currently selected named project material (no-op on built-in presets).
    pub fn delete_selected(&self) {
        if let MaterialSelection::Named(name) = self.selected.get_untracked() {
            self.delete_named(&name);
        }
    }

    /// Duplicates the currently selected named project material (or forks the active preset).
    pub fn duplicate_selected(&self) {
        match self.selected.get_untracked() {
            MaterialSelection::Named(name) => self.duplicate_named(&name),
            MaterialSelection::Preset(preset) => self.fork_preset(preset),
            MaterialSelection::Inline { .. } => {}
        }
    }

    /// Copies the standalone Rust snippet for the active material to the system
    /// clipboard and shows a confirmation toast.
    pub fn copy_rust(&self) -> String {
        let proj = self.project.get_untracked();
        let scheme = proj.active_color_scheme();
        let (title, cfg, preset, _) = self.resolve_active(&proj);
        let snippet = emit_copy_rust_snippet(&title, &cfg, preset, scheme);
        copy_to_clipboard(&snippet, &self.toasts, &title);
        snippet
    }

    /// Copies the standalone Rust snippet for a specific named project material.
    pub fn copy_rust_for_named(&self, name: &str) -> Option<String> {
        let proj = self.project.get_untracked();
        let def = proj.materials.get(name)?;
        let scheme = proj.active_color_scheme();
        let snippet = emit_copy_rust_snippet(name, &def.config, None, scheme);
        copy_to_clipboard(&snippet, &self.toasts, name);
        Some(snippet)
    }

    /// Copies the standalone Rust snippet for a specific built-in preset.
    pub fn copy_rust_for_preset(&self, preset: MaterialPreset) -> String {
        let proj = self.project.get_untracked();
        let scheme = proj.active_color_scheme();
        let cfg = preset.to_config(scheme);
        let snippet = emit_copy_rust_snippet(preset.label(), &cfg, Some(preset), scheme);
        copy_to_clipboard(&snippet, &self.toasts, preset.label());
        snippet
    }

    /// Jumps back to the Screens workspace, activates `screen_idx`, and selects `node_id`.
    fn jump_to_widget(&self, screen_idx: usize, node_id: String) {
        self.active_screen.set(screen_idx);
        self.canvas_selection.update(|s| {
            s.clear();
            s.insert(node_id);
        });
        self.workspace_mode.set(WorkspaceMode::Screens);
    }

    // =========================================================================
    // View Tree Construction
    // =========================================================================

    /// Builds the 3-pane Materials workspace view (Browser | Stage | Controls).
    pub fn build(&self) -> View {
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        let project = self.project.get();
        let (title, cfg, preset_opt, is_named) = self.resolve_active(&project);
        self.sync_border_mode(&cfg);

        let left_pane = self.build_left_pane(&project);
        let center_stage = self.build_stage(&project, &title, &cfg, preset_opt);
        let right_pane = self.build_right_pane(&title, &cfg, preset_opt, is_named);

        let inner_split = split_view(center_stage, right_pane)
            .ratio(&self.inner_ratio)
            .min_first(320.0)
            .min_second(260.0)
            .max_second(380.0)
            .build();

        let outer_split = split_view(left_pane, inner_split)
            .ratio(&self.outer_ratio)
            .min_first(180.0)
            .max_first(300.0)
            .min_second(580.0)
            .build();

        let ctx_registration = self.build_context_menu_registration();

        View::new()
            .key("materials-workspace")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .user_data(ctx_registration)
            .child(outer_split)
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
        let proj = self.project.get_untracked();

        let items: Vec<MenuEntry> = match target {
            Some(MaterialCtxTarget::Named(name)) if proj.materials.contains_key(&name) => {
                let usages = material_usages(&proj, &name);
                let usage_entry: MenuEntry = match usages.as_slice() {
                    [] => menu_item("No Widget Usages").disabled(true).into(),
                    [single] => {
                        let screen_idx = single.screen_idx;
                        menu_item(format!(
                            "Jump to {} ({})",
                            single.node_name, single.screen_name
                        ))
                        .action(clone!([self => st, single.node_id.0 => node_id], move || {
                            st.jump_to_widget(screen_idx, node_id.clone())
                        }))
                        .into()
                    }
                    many => {
                        let sub_entries: Vec<MenuEntry> = many
                            .iter()
                            .map(|u| {
                                let screen_idx = u.screen_idx;
                                menu_item(format!("{} ({})", u.node_name, u.screen_name))
                                    .action(clone!([self => st, u.node_id.0 => node_id], move || {
                                        st.jump_to_widget(screen_idx, node_id.clone())
                                    }))
                                    .into()
                            })
                            .collect();
                        menu_item(format!("Jump to Usage ({})", many.len()))
                            .submenu(sub_entries)
                            .into()
                    }
                };

                vec![
                    menu_item("Rename\u{2026}")
                        .action(clone!([self => st, name], move || st.start_rename(&name)))
                        .into(),
                    menu_item("Duplicate")
                        .action(clone!([self => st, name], move || {
                            st.duplicate_named(&name)
                        }))
                        .into(),
                    menu_item("Copy Rust")
                        .action(clone!([self => st, name], move || {
                            let _ = st.copy_rust_for_named(&name);
                        }))
                        .into(),
                    menu_separator(),
                    usage_entry,
                    menu_separator(),
                    menu_item("Delete")
                        .action(clone!([self => st], move || st.delete_named(&name)))
                        .into(),
                ]
            }
            Some(MaterialCtxTarget::Preset(preset)) => vec![
                menu_item("Save to Project")
                    .action(clone!([self => st], move || st.fork_preset(preset)))
                    .into(),
                menu_item("Copy Rust")
                    .action(clone!([self => st], move || {
                        let _ = st.copy_rust_for_preset(preset);
                    }))
                    .into(),
            ],
            _ => vec![
                menu_item("New Material")
                    .action(clone!([self => st], move || {
                        let _ = st.create_material("New Material", MaterialDef::default());
                    }))
                    .into(),
            ],
        };

        menu(items).close_signal(&close_signal).build()
    }

    // ── Left Pane: Project Materials & Built-In Presets ─────────────────────

    fn build_left_pane(&self, project: &Project) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let active_sel = self.selected.get();
        let renaming = self.renaming.get();

        // Header row with "New" button — starts from a clean blank Material::new()
        let new_btn = Tooltip::new("Create a new reusable project material")
            .trigger(
                widgets::button("New")
                    .icon(lumina_ui::WidgetIcons::builtin().plus)
                    .variant(ButtonVariant::Secondary)
                    .on_click(clone!([self => st], move || {
                        st.pending_delete.set(None);
                        let _ = st.create_material("New Material", MaterialDef::default());
                    }))
                    .build(),
            )
            .build()
            .no_shrink();

        let header = hstack([
            label("Materials")
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build(),
            spacer().into(),
            new_btn,
        ])
        .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
        .build();

        let mut list_items: Vec<View> = Vec::new();

        // ── Section: Project Materials ──────────────────────────────────────
        list_items.push(
            label("PROJECT MATERIALS")
                .caption()
                .build()
                .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
        );

        if project.materials.is_empty() {
            list_items.push(
                label("No project materials yet. Click New or edit any preset below.")
                    .caption()
                    .build()
                    .with_style(|s| s.padding_edges(Space::Xs, Space::Md, Space::Sm, Space::Md)),
            );
        } else {
            for (name, def) in &project.materials {
                let is_selected = matches!(&active_sel, MaterialSelection::Named(n) if n == name);
                let usages = material_usages(project, name);
                let is_renaming = renaming.as_deref() == Some(name.as_str());

                if is_renaming {
                    let input = widgets::text_input(&self.rename_buffer)
                        .label("Material name")
                        .key(format!("mat-rename-{name}"))
                        .on_submit(clone!([self => st], move |_| st.commit_rename()))
                        .on_blur(clone!([self => st], move || st.commit_rename()))
                        .build();
                    list_items.push(
                        View::new()
                            .style(Style::new().padding_edges(
                                Space::Xs,
                                Space::Sm,
                                Space::Xs,
                                Space::Sm,
                            ))
                            .focusable(false)
                            .on_key_down(clone!([self => st], move |e: &KeyEvent| {
                                if let KeyEvent::Down {
                                    key: Key::Escape, ..
                                } = e
                                {
                                    st.renaming.set(None);
                                    return EventResult::Consume;
                                }
                                EventResult::Propagate
                            }))
                            .child(input),
                    );
                    continue;
                }

                let swatch = material_mini_swatch(&def.config, tc.border);

                let name_lbl = label(name)
                    .body()
                    .weight(if is_selected {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .truncate()
                    .build()
                    .flex_fill();

                let mut row_children = vec![swatch, name_lbl];

                // Usage count badge — click jumps straight to the first using widget
                if let Some(first_usage) = usages.first().cloned() {
                    let count_text = format!("{}×", usages.len());
                    let usage_tip = if usages.len() == 1 {
                        format!(
                            "Used by {} on {} — click to jump",
                            first_usage.node_name, first_usage.screen_name
                        )
                    } else {
                        format!(
                            "Used by {} widgets — click to jump to {} on {}",
                            usages.len(),
                            first_usage.node_name,
                            first_usage.screen_name
                        )
                    };
                    let badge = Tooltip::new(usage_tip)
                        .trigger(
                            interactive_surface(label(&count_text).caption().build())
                                .padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .corner_radius(Radius::Full)
                                .background(tc.surface_elevated)
                                .label(format!(
                                    "Jump to {} on {}",
                                    first_usage.node_name, first_usage.screen_name
                                ))
                                .on_click(clone!([self => st], move || {
                                    st.jump_to_widget(
                                        first_usage.screen_idx,
                                        first_usage.node_id.0.clone(),
                                    );
                                }))
                                .build(),
                        )
                        .build()
                        .no_shrink();
                    row_children.push(badge);
                }

                let row =
                    interactive_surface(hstack(row_children).gap(Space::Sm).build().fill_width())
                        .selected(is_selected)
                        .padding_vh(Space::Xs, Space::Sm)
                        .label(format!("Material {name}"))
                        .on_click(clone!([self => st, name], move || {
                            st.pending_delete.set(None);
                            st.selected.set(MaterialSelection::Named(name.clone()))
                        }))
                        .build()
                        .fill_width()
                        .on_context_menu(clone!([self => st, name], move |e: &PointerEvent| {
                            st.ctx_target
                                .set(Some(MaterialCtxTarget::Named(name.clone())));
                            st.ctx_position.set((e.x, e.y));
                            st.ctx_visible.set(true);
                            EventResult::Consume
                        }));

                list_items.push(
                    View::new()
                        .style(Style::new().padding_edges(
                            Space::Px(1.0),
                            Space::Sm,
                            Space::Px(1.0),
                            Space::Sm,
                        ))
                        .child(row),
                );

                // Compact action strip when selected: Rename / Duplicate / two-step Delete
                if is_selected {
                    let confirming = self.pending_delete.get().as_deref() == Some(name.as_str());
                    let action_strip = if confirming {
                        let delete_lbl = if usages.is_empty() {
                            "Confirm Delete".to_string()
                        } else {
                            format!("Confirm ({} used)", usages.len())
                        };
                        hstack([
                            compact_text_action(
                                &delete_lbl,
                                tc.error,
                                clone!([self => st, name], move || st.delete_named(&name)),
                            ),
                            spacer().into(),
                            compact_text_action(
                                "Cancel",
                                tc.text_secondary,
                                clone!([self.pending_delete => pd], move || pd.set(None)),
                            ),
                        ])
                    } else {
                        hstack([
                            compact_text_action(
                                "Rename",
                                tc.text_secondary,
                                clone!([self => st, name], move || st.start_rename(&name)),
                            ),
                            compact_text_action(
                                "Duplicate",
                                tc.text_secondary,
                                clone!([self => st, name], move || st.duplicate_named(&name)),
                            ),
                            spacer().into(),
                            compact_text_action(
                                "Delete",
                                tc.error,
                                clone!(
                                    [self.pending_delete => pd, name],
                                    move || pd.set(Some(name.clone()))
                                ),
                            ),
                        ])
                    }
                    .gap(Space::Sm)
                    .padding_edges(Space::Px(2.0), Space::Md, Space::Xs, Space::Md)
                    .build();
                    list_items.push(action_strip);
                }
            }
        }

        list_items.push(divider().build());

        // ── Section: Built-In Presets ───────────────────────────────────────
        let scheme = project.active_color_scheme();
        for &cat in MaterialPresetCategory::ALL {
            list_items.push(
                label(format!("PRESETS \u{2014} {}", cat.label().to_uppercase()))
                    .caption()
                    .build()
                    .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
            );

            for &preset in MaterialPreset::ALL {
                if preset.category() != cat {
                    continue;
                }
                let is_selected = matches!(active_sel, MaterialSelection::Preset(p) if p == preset);
                let swatch = material_mini_swatch(&preset.to_config(scheme), tc.border);

                let row = interactive_surface(
                    hstack([
                        swatch,
                        label(preset.label())
                            .body()
                            .weight(if is_selected {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Normal
                            })
                            .truncate()
                            .build()
                            .flex_fill(),
                    ])
                    .gap(Space::Sm)
                    .build()
                    .fill_width(),
                )
                .selected(is_selected)
                .padding_vh(Space::Xs, Space::Sm)
                .label(format!("Preset {}", preset.label()))
                .on_click(clone!([self => st], move || {
                    st.selected.set(MaterialSelection::Preset(preset))
                }))
                .build()
                .fill_width()
                .on_context_menu(clone!([self => st], move |e: &PointerEvent| {
                    st.ctx_target.set(Some(MaterialCtxTarget::Preset(preset)));
                    st.ctx_position.set((e.x, e.y));
                    st.ctx_visible.set(true);
                    EventResult::Consume
                }));

                let row_tipped = Tooltip::new(preset.description())
                    .trigger(row)
                    .build()
                    .fill_width();

                list_items.push(
                    View::new()
                        .style(Style::new().padding_edges(
                            Space::Px(1.0),
                            Space::Sm,
                            Space::Px(1.0),
                            Space::Sm,
                        ))
                        .child(row_tipped),
                );
            }
        }

        let scroll = scroll_view(vstack(list_items).gap(Space::None).build())
            .controller(&self.left_scroll)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        vstack([header, divider().build(), scroll])
            .gap(Space::None)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .background(tc.surface)
            })
    }

    // ── Center Stage: glass_workshop-style Interactive Preview ──────────────

    fn build_stage(
        &self,
        project: &Project,
        title: &str,
        cfg: &MaterialConfig,
        preset_opt: Option<MaterialPreset>,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        // ── Stage top bar: backdrop picker, shape toggle, preview radius, image button, reset
        let backdrop_picker = Tooltip::new("Choose the test backdrop behind the preview card")
            .trigger(
                select_with_state(StageBackdrop::LABELS, &self.backdrop_select)
                    .label("Stage backdrop")
                    .on_change(clone!([self => st], move |idx, _| {
                        st.backdrop.set(StageBackdrop::from_index(idx));
                    }))
                    .build()
                    .with_style(|s| s.width(140.0)),
            )
            .build()
            .no_shrink();

        let current_shape = self.card_shape.get();
        let shape_btn =
            Tooltip::new("Toggle preview card shape between rounded rectangle and ellipse")
                .trigger(
                    widgets::button(match current_shape {
                        CardShape::RoundedRect => "Rect",
                        CardShape::Ellipse => "Ellipse",
                    })
                    .key("materials-card-shape")
                    .variant(ButtonVariant::Secondary)
                    .on_click(clone!([self.card_shape => shape], move || {
                        shape.set(match shape.get_untracked() {
                            CardShape::RoundedRect => CardShape::Ellipse,
                            CardShape::Ellipse => CardShape::RoundedRect,
                        });
                    }))
                    .build(),
                )
                .build()
                .no_shrink();

        let reset_btn =
            Tooltip::new("Reset preview card position, rotation, shape, and corner radius")
                .trigger(
                    widgets::button("Reset Card")
                        .variant(ButtonVariant::Ghost)
                        .on_click(clone!([self => st], move || st.reset_stage_card()))
                        .build(),
                )
                .build()
                .no_shrink();

        let mut bar_items = vec![label("Backdrop").caption().build(), backdrop_picker];

        #[cfg(not(target_arch = "wasm32"))]
        {
            let img_btn = Tooltip::new("Load a custom image file as the preview stage backdrop")
                .trigger(
                    widgets::button("Image\u{2026}")
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!([self => st], move || st.pick_backdrop_image()))
                        .build(),
                )
                .build()
                .no_shrink();
            bar_items.push(img_btn);
        }

        bar_items.push(spacer().into());
        bar_items.push(label("Shape").caption().build());
        bar_items.push(shape_btn);
        if current_shape == CardShape::RoundedRect {
            let radius_input = Tooltip::new(
                "Corner radius of the preview card on this stage (not saved on the material)",
            )
            .trigger(
                number_input(&self.card_radius)
                    .label("Preview card radius")
                    .key("mat-card-radius")
                    .range(0.0, DEFAULT_CARD_H * 0.5)
                    .step(2.0)
                    .precision(0)
                    .on_change(clone!([self.card_radius => card_radius], move |v| {
                        card_radius.set(v.clamp(0.0, DEFAULT_CARD_H * 0.5));
                    }))
                    .build()
                    .with_style(|s| s.width(76.0).flex_shrink(0.0)),
            )
            .build()
            .no_shrink();
            bar_items.push(label("Radius").caption().build().no_shrink());
            bar_items.push(radius_input);
        }
        bar_items.push(reset_btn);

        let stage_bar_scroll = scroll_view(
            hstack(bar_items)
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
        )
        .axis(ScrollAxis::Horizontal)
        .show_scrollbar(false)
        .build()
        .with_style(|s| s.height(28.0).min_width(0.0));

        let stage_bar = View::new()
            .key("materials-stage-bar")
            .style(
                Style::new()
                    .row()
                    .align(AlignItems::Center)
                    .width_percent(100.0)
                    .min_width(0.0)
                    .flex_shrink(0.0)
                    .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
                    .background(tc.surface),
            )
            .child(stage_bar_scroll);

        // ── Stage canvas: backdrop + draggable/rotatable preview card ───────
        let backdrop_mode = self.backdrop.get();
        self.backdrop_select.sync(backdrop_mode.index());
        let backdrop_layer =
            build_stage_backdrop(&backdrop_mode, project, self.active_screen.get());

        let material = Material::from_config(cfg);
        let card_x = self.card_x.get();
        let card_y = self.card_y.get();
        let card_radius = self.card_radius.get();
        let has_surface_fill = cfg.fill_gradient.is_some_and(|g| !g.is_empty());
        let card_bg = if cfg.backdrop.is_some() || has_surface_fill {
            Color::TRANSPARENT
        } else {
            // Blank opaque optical materials (without a fill gradient or
            // backdrop) still need a neutral surface fill so specular
            // highlights and bevels read clearly.
            Color::srgb(0.28, 0.30, 0.34)
        };

        let mut card_style = Style::new()
            .absolute()
            .left(card_x)
            .top(card_y)
            .size(DEFAULT_CARD_W, DEFAULT_CARD_H)
            .background(card_bg)
            .corner_radius(Radius::Px(card_radius))
            .column()
            .justify(JustifyContent::Center)
            .align(AlignItems::Center)
            .padding(Space::Lg)
            .gap(Space::Xs)
            .z_index(10.0)
            .cursor(CursorStyle::Grab)
            .with_material(material);

        if current_shape == CardShape::Ellipse {
            card_style = card_style.ellipse();
        }

        let alt_modifier = if lumina::platform::mac_keyboard_conventions() {
            "Option"
        } else {
            "Alt"
        };
        let rotate_chord = format!("{alt_modifier}-drag");
        let default_subtitle = format!("Drag to move \u{00B7} {rotate_chord} or handle to rotate");
        let subtitle = if let Some(preset) = preset_opt {
            preset.description()
        } else {
            &default_subtitle
        };

        let card_text_color = preview_card_text_color(cfg);

        let card_view = View::new()
            .key("materials-preview-card")
            .style(card_style)
            .child(
                label(title)
                    .typography(theme.text_style(TextTier::Heading))
                    .color(card_text_color)
                    .build(),
            )
            .child(
                label(subtitle)
                    .caption()
                    .color(card_text_color.with_alpha(0.75))
                    .build(),
            );

        let movable = install_card_move(card_view, &self.card_x, &self.card_y, &self.drag);
        let interactive_card = rotatable(movable, self.card_angle.clone())
            .handle_visibility(HandleVisibility::Always)
            .build();

        let stage_area = View::new()
            .key("materials-stage-area")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
                    .background(tc.background),
            )
            .child(backdrop_layer)
            .child(interactive_card);

        // Footer hint bar
        let hint_text = format!(
            "Drag card over backdrop to inspect blur, vibrancy, and refraction. {rotate_chord} or drag the handle to rotate."
        );
        let hint = hstack([label(hint_text).caption().truncate().build().flex_fill()])
            .padding_edges(Space::Xs, Space::Md, Space::Xs, Space::Md)
            .build()
            .with_style(move |s| s.background(tc.surface));

        vstack([
            stage_bar,
            divider().build(),
            stage_area,
            divider().build(),
            hint,
        ])
        .gap(Space::None)
        .build()
        .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pick_backdrop_image(&self) {
        let cfg = lumina::FileDialogConfig::new()
            .title("Choose Backdrop Image")
            .filter(lumina::FileFilter::new(
                "Images",
                &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
            ));
        let backdrop = self.backdrop.clone();
        let backdrop_select = self.backdrop_select.clone();
        let toasts = self.toasts.clone();
        lumina::FileDialog::present_open_file(cfg, move |path| {
            let Some(path) = path else {
                return;
            };
            match std::fs::read(&path) {
                Ok(bytes) => {
                    backdrop.set(StageBackdrop::Image(StageImage::new(bytes)));
                    backdrop_select.set(None);
                }
                Err(e) => {
                    toasts.error(format!("Could not load image: {e}"));
                }
            }
        });
    }

    // ── Right Pane: Grouped Controls + Copy Rust ────────────────────────────

    fn build_right_pane(
        &self,
        title: &str,
        cfg: &MaterialConfig,
        preset_opt: Option<MaterialPreset>,
        is_named: bool,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        // Header: material title + "Copy Rust" button (+ "Save to Project" for presets)
        let copy_btn = Tooltip::new("Copy standalone Rust Material code to clipboard")
            .trigger(
                widgets::button("Copy Rust")
                    .variant(ButtonVariant::Primary)
                    .on_click(clone!([self => st], move || {
                        let _ = st.copy_rust();
                    }))
                    .build(),
            )
            .build()
            .no_shrink();

        let header = hstack([
            label(title)
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .truncate()
                .build()
                .flex_fill(),
            copy_btn,
        ])
        .gap(Space::Md)
        .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
        .build();

        let mut sections: Vec<View> = Vec::new();

        // Preset callout banner (explains auto-fork + offers explicit button)
        if let Some(preset) = preset_opt {
            let fork_btn = Tooltip::new("Copy this built-in preset into Project Materials so you can customize and reuse it")
                .trigger(
                    widgets::button("Save to Project")
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!([self => st], move || st.fork_preset(preset)))
                        .build(),
                )
                .build()
                .no_shrink();
            let banner = hstack([
                label("Built-in preset \u{2014} editing any control copies it into your project.")
                    .caption()
                    .build()
                    .flex_fill(),
                fork_btn,
            ])
            .gap(Space::Md)
            .padding(Space::Md)
            .build()
            .with_style(move |s| {
                s.background(tc.surface_elevated)
                    .corner_radius(Radius::Sm)
                    .border(1.0, tc.border)
            });
            sections.push(banner);
        } else if !is_named {
            sections.push(
                label("Editing one-off inline material on widget.")
                    .caption()
                    .build(),
            );
        }

        // 1. Surface Fill Gradient
        let active_fill = cfg.fill_gradient.filter(|g| !g.is_empty());
        sections.push(
            disclosure_group(
                "Surface Fill",
                &self.sec_surface_fill,
                clone!([self => st], move || {
                    st.build_surface_fill_controls(active_fill)
                }),
            )
            .build(),
        );

        // 2. Backdrop Blur
        let backdrop = cfg.backdrop;
        sections.push(
            disclosure_group(
                "Backdrop Blur",
                &self.sec_backdrop,
                clone!([self => st], move || {
                    st.build_backdrop_controls(backdrop)
                }),
            )
            .build(),
        );

        // 3. Displacement
        sections.push(
            disclosure_group(
                "Displacement",
                &self.sec_displacement,
                clone!([self => st], move || {
                    st.build_displacement_controls(backdrop)
                }),
            )
            .build(),
        );

        // 4. Surface & Lighting
        sections.push(
            disclosure_group(
                "Surface & Lighting",
                &self.sec_lighting,
                clone!([self => st, cfg], move || st.build_lighting_controls(&cfg)),
            )
            .build(),
        );

        // 5. Bevel & Border
        sections.push(
            disclosure_group(
                "Bevel & Border",
                &self.sec_bevel_border,
                clone!([self => st, cfg], move || {
                    st.build_bevel_border_controls(&cfg)
                }),
            )
            .build(),
        );

        // 6. Shape & Shadows
        sections.push(
            disclosure_group(
                "Shape & Shadows",
                &self.sec_shape_shadows,
                clone!([self => st, cfg], move || {
                    st.build_shape_shadow_controls(&cfg)
                }),
            )
            .build(),
        );

        let scroll = scroll_view(
            vstack(sections)
                .gap(Space::Sm)
                .padding_edges(Space::Md, Space::Sm, Space::Md, Space::Md)
                .build(),
        )
        .controller(&self.right_scroll)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        vstack([header, divider().build(), scroll])
            .gap(Space::None)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .background(tc.surface)
            })
    }

    fn build_surface_fill_controls(&self, active_fill: Option<MaterialGradient>) -> View {
        let fill_enabled = self
            .controls
            .synced_bool("fill_enabled", active_fill.is_some());
        let mut rows = vec![toggle_row(
            "Enable Fill Gradient",
            &fill_enabled,
            clone!([self => st], move |enabled| {
                st.mutate_active(|c| {
                    if enabled {
                        c.fill_gradient.get_or_insert_with(|| {
                            MaterialGradient::linear(
                                Color::srgb(0.24, 0.27, 0.33),
                                Color::srgb(0.14, 0.16, 0.21),
                                135.0,
                            )
                        });
                    } else {
                        c.fill_gradient = None;
                    }
                });
            }),
        )];

        if let Some(grad) = active_fill {
            let fill_kind = self.controls.select_index(
                "fill_kind",
                match grad.kind {
                    MaterialGradientKind::Linear => 0,
                    MaterialGradientKind::Conic => 1,
                    _ => 0,
                },
            );
            let swatch_fill_start = self.controls.swatch("fill_start", grad.start);
            let swatch_fill_end = self.controls.swatch("fill_end", grad.end);
            let fill_angle = self.controls.number("fill_angle", grad.angle_degrees);

            rows.push(select_row(
                "Type",
                "mat-fill-kind",
                &["Linear", "Conic"],
                &fill_kind,
                clone!([self => st], move |idx| {
                    let kind = if idx == 1 {
                        MaterialGradientKind::Conic
                    } else {
                        MaterialGradientKind::Linear
                    };
                    st.mutate_active(|c| {
                        c.fill_gradient
                            .get_or_insert_with(|| {
                                MaterialGradient::linear(
                                    Color::srgb(0.24, 0.27, 0.33),
                                    Color::srgb(0.14, 0.16, 0.21),
                                    135.0,
                                )
                            })
                            .kind = kind;
                    });
                }),
            ));
            rows.push(swatch_row(
                "Start Color",
                &swatch_fill_start,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        c.fill_gradient
                            .get_or_insert_with(|| MaterialGradient::solid(color))
                            .start = color;
                    });
                }),
            ));
            rows.push(swatch_row(
                "End Color",
                &swatch_fill_end,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        c.fill_gradient
                            .get_or_insert_with(|| MaterialGradient::solid(color))
                            .end = color;
                    });
                }),
            ));
            rows.push(slider_num_row(
                "Angle",
                "mat-fill-angle",
                &fill_angle,
                (0.0, 360.0),
                FILL_ANGLE,
                0,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        if let Some(g) = &mut c.fill_gradient {
                            g.angle_degrees = v;
                        }
                    });
                }),
            ));
        }

        vstack(rows).gap(Space::Sm).build()
    }

    fn build_backdrop_controls(&self, backdrop: Option<BackdropConfig>) -> View {
        let backdrop_enabled = self
            .controls
            .synced_bool("backdrop_enabled", backdrop.is_some());
        let mut rows = Vec::new();
        rows.push(toggle_row(
            "Enable Backdrop",
            &backdrop_enabled,
            clone!([self => st], move |enabled| {
                st.mutate_active(|c| {
                    if enabled {
                        c.backdrop.get_or_insert_with(BackdropConfig::default);
                    } else {
                        c.backdrop = None;
                    }
                });
            }),
        ));

        if let Some(bc) = backdrop {
            let blur_radius = self.controls.number("blur_radius", bc.blur_radius);
            let alg = self
                .controls
                .select_index("alg", algorithm_to_index(bc.algorithm));
            let ramp = self
                .controls
                .select_index("ramp", blur_ramp_to_index(bc.ramp));
            let vibrancy = self.controls.number("vibrancy", bc.vibrancy);
            let brightness = self.controls.number("brightness", bc.brightness);
            let effect_strength = self.controls.number("effect_strength", bc.effect_strength);
            let swatch_tint = self.controls.swatch("tint", bc.tint);
            let swatch_glass_fill = self.controls.swatch("glass_fill", bc.glass_fill_color);
            let noise_intensity = self.controls.number("noise_intensity", bc.noise_intensity);
            let blue_noise = self.controls.synced_bool("blue_noise", bc.blue_noise);

            rows.push(slider_num_row(
                "Blur Radius",
                "mat-blur-radius",
                &blur_radius,
                (0.0, 50.0),
                NON_NEGATIVE,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .blur_radius = v;
                    });
                }),
            ));
            rows.push(select_row_tipped(
                "Algorithm",
                "Blur kernel: Kawase is fast and smooth, Gaussian is mathematically exact, DualFilter gives wide soft blur with low cost.",
                "mat-blur-alg",
                &["Kawase", "Gaussian", "DualFilter"],
                &alg,
                clone!([self => st], move |idx| {
                    let alg = index_to_algorithm(idx);
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .algorithm = alg;
                    });
                }),
            ));
            rows.push(select_row_tipped(
                "Blur Ramp",
                "Spatial falloff for blur radius across the surface (Uniform, top-to-bottom fade, or radial focus).",
                "mat-blur-ramp",
                &["Uniform", "Top to Bottom", "Bottom to Top", "Radial Focus"],
                &ramp,
                clone!([self => st], move |idx| {
                    let ramp = index_to_blur_ramp(idx);
                    st.mutate_active(|c| {
                        c.backdrop.get_or_insert_with(BackdropConfig::default).ramp = ramp;
                    });
                }),
            ));
            rows.push(slider_num_row_tipped(
                "Vibrancy",
                "Color saturation multiplier applied to the blurred backdrop (1.0 = neutral, >1.0 boosts vividness).",
                "mat-vibrancy",
                &vibrancy,
                (0.0, 3.0),
                NON_NEGATIVE,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .vibrancy = v;
                    });
                }),
            ));
            rows.push(slider_num_row(
                "Brightness",
                "mat-brightness",
                &brightness,
                (-1.0, 1.0),
                BRIGHTNESS,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .brightness = v;
                    });
                }),
            ));
            rows.push(slider_num_row_tipped(
                "Effect Mix",
                "Blends between raw backdrop (0.0) and full blur + refraction effect (1.0).",
                "mat-effect-strength",
                &effect_strength,
                (0.0, 1.0),
                UNIT,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .effect_strength = v;
                    });
                }),
            ));
            rows.push(swatch_row_tipped(
                "Tint",
                "Translucent color wash blended directly over the blurred backdrop.",
                &swatch_tint,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        c.backdrop.get_or_insert_with(BackdropConfig::default).tint = color;
                    });
                }),
            ));
            rows.push(swatch_row_tipped(
                "Glass Fill",
                "Internal body fill color of the glass material, layered above the backdrop tint.",
                &swatch_glass_fill,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .glass_fill_color = color;
                    });
                }),
            ));
            rows.push(slider_num_row(
                "Noise Grain",
                "mat-noise",
                &noise_intensity,
                (0.0, 0.15),
                UNIT,
                3,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .noise_intensity = v;
                    });
                }),
            ));
            rows.push(toggle_row_tipped(
                "Blue Noise",
                "Uses blue-noise dithering instead of white noise for smoother, less clumpy frosted glass grain.",
                &blue_noise,
                clone!([self => st], move |enabled| {
                    st.mutate_active(|c| {
                        c.backdrop
                            .get_or_insert_with(BackdropConfig::default)
                            .blue_noise = enabled;
                    });
                }),
            ));
        }

        vstack(rows).gap(Space::Sm).build()
    }

    fn build_displacement_controls(&self, backdrop: Option<BackdropConfig>) -> View {
        let shape = backdrop
            .map(|b| DisplacementShape::from_u32(b.displacement_shape))
            .unwrap_or(DisplacementShape::None);
        let disp = self
            .controls
            .select_index("disp", displacement_to_index(shape));
        let mut rows = Vec::new();
        rows.push(select_row(
            "Shape",
            "mat-disp-shape",
            &[
                "None",
                "Convex Lens",
                "Concave Lens",
                "Ripple",
                "Heat Haze",
                "Swirl",
                "Edge Band",
            ],
            &disp,
            clone!([self => st], move |idx| {
                let next_shape = index_to_displacement(idx);
                st.mutate_active(|c| {
                    if next_shape == DisplacementShape::None {
                        if let Some(b) = &mut c.backdrop {
                            b.displacement_shape = 0;
                        }
                        return;
                    }
                    let b = c.backdrop.get_or_insert_with(BackdropConfig::default);
                    b.displacement_shape = next_shape as u32;
                    match next_shape {
                        DisplacementShape::ConvexLens | DisplacementShape::ConcaveLens => {
                            if b.displacement_strength <= 0.0 {
                                b.displacement_strength = 0.2;
                            }
                            if c.corner_smoothing < 0.5 {
                                c.corner_smoothing = 0.6;
                            }
                        }
                        DisplacementShape::EdgeBand => {
                            if b.displacement_edge_pull <= 0.0 {
                                b.displacement_edge_pull = 51.5;
                                b.displacement_edge_width = 5.8;
                            }
                        }
                        DisplacementShape::Ripple
                        | DisplacementShape::HeatHaze
                        | DisplacementShape::Swirl => {
                            if b.displacement_strength <= 0.0 {
                                b.displacement_strength = 0.12;
                            }
                        }
                        DisplacementShape::None => {}
                        _ => {}
                    }
                });
            }),
        ));

        let bc = backdrop.unwrap_or_default();
        match shape {
            DisplacementShape::None => {}
            DisplacementShape::EdgeBand => {
                let disp_edge_pull = self
                    .controls
                    .number("disp_edge_pull", bc.displacement_edge_pull);
                let disp_edge_width = self
                    .controls
                    .number("disp_edge_width", bc.displacement_edge_width);
                rows.push(slider_num_row_tipped(
                    "Edge Pull",
                    "How strongly pixels near the glass perimeter refract inward (logical px).",
                    "mat-disp-edge-pull",
                    &disp_edge_pull,
                    (0.0, 80.0),
                    NON_NEGATIVE,
                    1,
                    clone!([self => st], move |v| {
                        st.mutate_active(|c| {
                            c.backdrop
                                .get_or_insert_with(BackdropConfig::default)
                                .displacement_edge_pull = v;
                        });
                    }),
                ));
                rows.push(slider_num_row_tipped(
                    "Edge Width",
                    "Thickness of the refractive perimeter band around the glass edge (logical px).",
                    "mat-disp-edge-width",
                    &disp_edge_width,
                    (0.5, 32.0),
                    NON_NEGATIVE,
                    1,
                    clone!([self => st], move |v| {
                        st.mutate_active(|c| {
                            c.backdrop
                                .get_or_insert_with(BackdropConfig::default)
                                .displacement_edge_width = v;
                        });
                    }),
                ));
            }
            _ => {
                let disp_strength = self
                    .controls
                    .number("disp_strength", bc.displacement_strength);
                rows.push(slider_num_row(
                    "Strength",
                    "mat-disp-strength",
                    &disp_strength,
                    (0.0, 1.0),
                    UNIT,
                    2,
                    clone!([self => st], move |v| {
                        st.mutate_active(|c| {
                            c.backdrop
                                .get_or_insert_with(BackdropConfig::default)
                                .displacement_strength = v;
                        });
                    }),
                ));
                if matches!(
                    shape,
                    DisplacementShape::ConvexLens | DisplacementShape::ConcaveLens
                ) {
                    let disp_edge_strength = self
                        .controls
                        .number("disp_edge_strength", bc.displacement_edge_strength);
                    rows.push(slider_num_row_tipped(
                        "Edge Strength",
                        "Extra refraction boost near the curved rim of the lens.",
                        "mat-disp-edge-strength",
                        &disp_edge_strength,
                        (0.0, 1.0),
                        UNIT,
                        2,
                        clone!([self => st], move |v| {
                            st.mutate_active(|c| {
                                c.backdrop
                                    .get_or_insert_with(BackdropConfig::default)
                                    .displacement_edge_strength = v;
                            });
                        }),
                    ));
                }
                let disp_ior = self.controls.number("disp_ior", bc.displacement_ior);
                rows.push(slider_num_row_tipped(
                    "IOR",
                    "Index of refraction (1.0 = air/none, 1.33 = water, 1.5 = glass, 2.4 = diamond).",
                    "mat-disp-ior",
                    &disp_ior,
                    (1.0, 3.0),
                    DISPLACEMENT_IOR,
                    2,
                    clone!([self => st], move |v| {
                        st.mutate_active(|c| {
                            c.backdrop
                                .get_or_insert_with(BackdropConfig::default)
                                .displacement_ior = v;
                        });
                    }),
                ));
            }
        }

        vstack(rows).gap(Space::Sm).build()
    }

    fn build_lighting_controls(&self, cfg: &MaterialConfig) -> View {
        let light_x = self.controls.synced_f32("light_x", cfg.light_position[0]);
        let light_y = self.controls.synced_f32("light_y", cfg.light_position[1]);
        let specular_intensity = self
            .controls
            .number("specular_intensity", cfg.specular_intensity);
        let specular_power = self.controls.number("specular_power", cfg.specular_power);
        let fresnel_intensity = self
            .controls
            .number("fresnel_intensity", cfg.fresnel_intensity);
        let light_mode = self
            .controls
            .select_index("light_mode", lighting_mode_to_index(cfg.lighting_mode));
        let lighting_strength = self
            .controls
            .number("lighting_strength", cfg.lighting_strength);
        let effect = self
            .controls
            .select_index("effect", surface_effect_to_index(cfg.surface_effect));
        let surface_effect_intensity = self
            .controls
            .number("surface_effect_intensity", cfg.surface_effect_intensity);

        let light_pad = hstack([
            label("Light Position")
                .caption()
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            xy_pad(&light_x, &light_y)
                .key("mat-light-xy")
                .range_x(0.0, 1.0)
                .range_y(0.0, 1.0)
                .size(88.0)
                .label("Light position")
                .on_change(clone!([self => st], move |x, y| {
                    st.mutate_active(|c| c.light_position = [x, y]);
                }))
                .build(),
        ])
        .build();

        let mut rows = vec![
            slider_num_row_tipped(
                "Specular",
                "Brightness of the glossy surface reflection highlight.",
                "mat-specular",
                &specular_intensity,
                (0.0, 1.0),
                NON_NEGATIVE,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.specular_intensity = v)
                }),
            ),
            slider_num_row_tipped(
                "Sharpness",
                "Specular exponent: lower values give a broad matte sheen, higher values create a tight mirror highlight.",
                "mat-spec-power",
                &specular_power,
                (1.0, 64.0),
                SPECULAR_POWER,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.specular_power = v)
                }),
            ),
            slider_num_row_tipped(
                "Fresnel Rim",
                "Grazing-angle edge glow that simulates light reflecting off curved glass edges.",
                "mat-fresnel",
                &fresnel_intensity,
                (0.0, 2.0),
                FRESNEL_INTENSITY,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.fresnel_intensity = v)
                }),
            ),
            light_pad,
            select_row(
                "Dynamic Light",
                "mat-light-mode",
                &["Static", "Cursor", "Animated"],
                &light_mode,
                clone!([self => st], move |idx| {
                    let mode = index_to_lighting_mode(idx);
                    st.mutate_active(|c| {
                        c.lighting_mode = mode;
                        if mode != LightingMode::Static && c.lighting_strength <= 0.0 {
                            c.lighting_strength = 0.4;
                        }
                    });
                }),
            ),
        ];
        if cfg.lighting_mode != LightingMode::Static {
            rows.push(slider_num_row(
                "Light Strength",
                "mat-light-strength",
                &lighting_strength,
                (0.0, 1.0),
                UNIT,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.lighting_strength = v)
                }),
            ));
        }
        rows.push(select_row(
            "Surface Effect",
            "mat-surface-effect",
            &["Static", "Shimmer", "Pulse", "Ripple"],
            &effect,
            clone!([self => st], move |idx| {
                let eff = index_to_surface_effect(idx);
                st.mutate_active(|c| {
                    c.surface_effect = eff;
                    if eff != SurfaceEffect::Static && c.surface_effect_intensity <= 0.0 {
                        c.surface_effect_intensity = 0.15;
                    }
                });
            }),
        ));
        if cfg.surface_effect != SurfaceEffect::Static {
            rows.push(slider_num_row(
                "Effect Intensity",
                "mat-effect-int",
                &surface_effect_intensity,
                (0.0, 1.0),
                UNIT,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.surface_effect_intensity = v)
                }),
            ));
        }
        vstack(rows).gap(Space::Sm).build()
    }

    fn build_bevel_border_controls(&self, cfg: &MaterialConfig) -> View {
        let theme = ThemeContext::current_theme();
        let per_edge = self.border_per_edge.get();

        let mode_bar = segmented_control_controlled(
            &["All", "Per Side"],
            Some(usize::from(per_edge)),
            clone!([self => st], move |idx: usize| st.set_border_mode(idx == 1)),
        )
        .key("mat-border-mode-bar")
        .label("Border mode")
        .theme(&*theme)
        .build();

        let border_header = hstack([
            label("Border")
                .caption()
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            mode_bar,
        ])
        .gap(Space::Sm)
        .build();

        let bevel_intensity = self.controls.number("bevel_intensity", cfg.bevel_intensity);
        let bevel_spread = self.controls.number("bevel_spread", cfg.bevel_spread);
        let swatch_bevel = self.controls.swatch("bevel", cfg.bevel_color);

        let mut rows = vec![
            slider_num_row(
                "Bevel Intensity",
                "mat-bevel-int",
                &bevel_intensity,
                (0.0, 1.0),
                UNIT,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.bevel_intensity = v)
                }),
            ),
            slider_num_row(
                "Bevel Spread",
                "mat-bevel-spread",
                &bevel_spread,
                (0.0, 32.0),
                NON_NEGATIVE,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.bevel_spread = v)
                }),
            ),
            swatch_row(
                "Bevel Color",
                &swatch_bevel,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| c.bevel_color = color)
                }),
            ),
            divider().build(),
            border_header,
        ];

        let default_border_color = Color::WHITE.with_alpha(0.2);
        let (bw, bc) =
            cfg.border
                .filter(|b| !b.is_empty())
                .map_or((0.0, default_border_color), |b| {
                    let idx = prominent_border_edge(&b);
                    (b.widths[idx], b.colors[idx])
                });

        if per_edge {
            const EDGES: [(&str, &str, &str); 4] = [
                ("Top", "mat-border-top", "mat-border-top-color"),
                ("Right", "mat-border-right", "mat-border-right-color"),
                ("Bottom", "mat-border-bottom", "mat-border-bottom-color"),
                ("Left", "mat-border-left", "mat-border-left-color"),
            ];
            for (idx, (edge_name, slider_key, swatch_key)) in EDGES.into_iter().enumerate() {
                let edge_w = cfg.border.map_or(0.0, |b| b.widths[idx]);
                let edge_c = cfg.border.map_or(bc, |b| {
                    if b.widths[idx] > 0.0 || b.colors[idx].alpha() > 0.0 {
                        b.colors[idx]
                    } else {
                        bc
                    }
                });
                let width_state = self.controls.number(&format!("border_width:{idx}"), edge_w);
                let swatch_state = self.controls.swatch(&format!("border_edge:{idx}"), edge_c);
                rows.push(border_edge_row(
                    edge_name,
                    slider_key,
                    swatch_key,
                    &width_state,
                    &swatch_state,
                    clone!([self => st, swatch_state => sw], move |w| {
                        let fallback_color = sw.color();
                        st.mutate_active(|c| {
                            let mut b = c.border.unwrap_or_default();
                            if w > 0.0 && b.widths[idx] <= 0.0 && b.colors[idx].alpha() <= 0.0 {
                                b.colors[idx] = fallback_color;
                            }
                            b.widths[idx] = w;
                            c.border = if b.is_empty() { None } else { Some(b) };
                        });
                    }),
                    clone!([self => st], move |color| {
                        st.mutate_active(|c| {
                            let mut b = c.border.unwrap_or_default();
                            if b.widths[idx] <= 0.0 {
                                b.widths[idx] = 1.0;
                            }
                            b.colors[idx] = color;
                            c.border = Some(b);
                        });
                    }),
                ));
            }
        } else {
            let border_width = self.controls.number("border_width", bw);
            let swatch_border = self.controls.swatch("border", bc);
            rows.push(slider_num_row(
                "Border Width",
                "mat-border-w",
                &border_width,
                (0.0, 8.0),
                NON_NEGATIVE,
                1,
                clone!([self => st], move |w| {
                    st.mutate_active(|c| {
                        if w <= 0.0 {
                            c.border = None;
                        } else {
                            let col = c.border.map_or(Color::WHITE.with_alpha(0.2), |b| {
                                b.colors[prominent_border_edge(&b)]
                            });
                            c.border = Some(MaterialBorder::uniform(w, col));
                        }
                    });
                }),
            ));
            rows.push(swatch_row(
                "Border Color",
                &swatch_border,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        let w = c
                            .border
                            .map_or(1.0, |b| b.widths[prominent_border_edge(&b)].max(0.5));
                        c.border = Some(MaterialBorder::uniform(w, color));
                    });
                }),
            ));
        }

        vstack(rows).gap(Space::Sm).build()
    }

    fn sync_border_mode(&self, cfg: &MaterialConfig) {
        let current_sel = self.selected.get_untracked();
        let is_non_uniform = cfg
            .border
            .is_some_and(|b| !b.is_empty() && !border_is_uniform(&b));
        let selection_changed = {
            let mut last = self.last_synced_selection.borrow_mut();
            if last.as_ref() != Some(&current_sel) {
                *last = Some(current_sel);
                true
            } else {
                false
            }
        };
        if selection_changed {
            if self.border_per_edge.get_untracked() != is_non_uniform {
                self.border_per_edge.set(is_non_uniform);
            }
        } else if is_non_uniform && !self.border_per_edge.get_untracked() {
            self.border_per_edge.set(true);
        }
    }

    fn set_border_mode(&self, per_edge: bool) {
        if per_edge {
            self.border_per_edge.set(true);
            return;
        }
        // Switching back to All: collapse any non-uniform border to uniform.
        let project = self.project.get_untracked();
        let (_, cfg, _, _) = self.resolve_active(&project);
        let is_non_uniform = cfg
            .border
            .is_some_and(|b| !b.is_empty() && !border_is_uniform(&b));
        self.border_per_edge.set(false);
        if is_non_uniform {
            self.mutate_active(|c| {
                if let Some(b) = c.border.filter(|b| !b.is_empty()) {
                    let idx = prominent_border_edge(&b);
                    c.border = Some(MaterialBorder::uniform(b.widths[idx], b.colors[idx]));
                } else {
                    c.border = None;
                }
            });
        }
    }

    fn build_shape_shadow_controls(&self, cfg: &MaterialConfig) -> View {
        let corner_smoothing = self
            .controls
            .number("corner_smoothing", cfg.corner_smoothing);
        let outer_shadow = cfg.shadows.iter().find(|s| !s.inset);
        let shadow_enabled = self
            .controls
            .synced_bool("shadow_enabled", outer_shadow.is_some());
        let mut rows = vec![
            slider_num_row_tipped(
                "Corner Smoothing",
                "Continuous superellipse (squircle) curvature blend (0 = circular corners, 0.6 = Apple-style squircle).",
                "mat-corner-smooth",
                &corner_smoothing,
                (0.0, 1.0),
                UNIT,
                2,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| c.corner_smoothing = v)
                }),
            ),
            toggle_row(
                "Drop Shadow",
                &shadow_enabled,
                clone!([self => st], move |enabled| {
                    st.mutate_active(|c| {
                        if enabled {
                            if !c.shadows.iter().any(|s| !s.inset) {
                                c.shadows.push(Shadow {
                                    offset: [0.0, 10.0],
                                    blur: 20.0,
                                    spread: 0.0,
                                    color: Color::BLACK.with_alpha(0.25),
                                    inset: false,
                                });
                            }
                        } else {
                            c.shadows.retain(|s| s.inset);
                        }
                    });
                }),
            ),
        ];

        if let Some(s) = outer_shadow {
            let shadow_blur = self.controls.number("shadow_blur", s.blur);
            let shadow_offset_y = self.controls.number("shadow_offset_y", s.offset[1]);
            let swatch_shadow = self.controls.swatch("shadow", s.color);
            let shadow_mode = self.controls.select_index(
                "shadow_mode",
                match cfg.shadow_mode {
                    ShadowMode::Solid => 0,
                    ShadowMode::Caustic { .. } => 1,
                    _ => 0,
                },
            );
            rows.push(slider_num_row(
                "Shadow Blur",
                "mat-shadow-blur",
                &shadow_blur,
                (0.0, 48.0),
                NON_NEGATIVE,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| !s.inset) {
                            s.blur = v;
                        }
                    });
                }),
            ));
            rows.push(slider_num_row(
                "Shadow Offset Y",
                "mat-shadow-y",
                &shadow_offset_y,
                (-24.0, 32.0),
                NUMBER,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| !s.inset) {
                            s.offset[1] = v;
                        }
                    });
                }),
            ));
            rows.push(swatch_row(
                "Shadow Color",
                &swatch_shadow,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| !s.inset) {
                            s.color = color;
                        }
                    });
                }),
            ));
            rows.push(select_row_tipped(
                "Shadow Mode",
                "Solid casts a normal tinted drop shadow; Caustic projects refracted light from the glass tint into the shadow.",
                "mat-shadow-mode",
                &["Solid", "Caustic (Glass)"],
                &shadow_mode,
                clone!([self => st], move |idx| {
                    let mode = if idx == 1 {
                        ShadowMode::Caustic {
                            saturation_boost: 1.15,
                            brightness_boost: 0.05,
                        }
                    } else {
                        ShadowMode::Solid
                    };
                    st.mutate_active(|c| c.shadow_mode = mode);
                }),
            ));
        }

        let inset_shadow = cfg.shadows.iter().find(|s| s.inset);
        let inset_shadow_enabled = self
            .controls
            .synced_bool("inset_shadow_enabled", inset_shadow.is_some());
        rows.push(toggle_row(
            "Inset Shadow",
            &inset_shadow_enabled,
            clone!([self => st], move |enabled| {
                st.mutate_active(|c| {
                    if enabled {
                        if !c.shadows.iter().any(|s| s.inset) {
                            c.shadows.push(Shadow {
                                offset: [0.0, 4.0],
                                blur: 14.0,
                                spread: 1.0,
                                color: Color::BLACK.with_alpha(0.65),
                                inset: true,
                            });
                        }
                    } else {
                        c.shadows.retain(|s| !s.inset);
                    }
                });
            }),
        ));

        if let Some(s) = inset_shadow {
            let inset_shadow_blur = self.controls.number("inset_shadow_blur", s.blur);
            let inset_shadow_offset_y = self.controls.number("inset_shadow_offset_y", s.offset[1]);
            let swatch_inset_shadow = self.controls.swatch("inset_shadow", s.color);
            rows.push(slider_num_row(
                "Inset Blur",
                "mat-inset-shadow-blur",
                &inset_shadow_blur,
                (0.0, 48.0),
                NON_NEGATIVE,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| s.inset) {
                            s.blur = v;
                        }
                    });
                }),
            ));
            rows.push(slider_num_row(
                "Inset Offset Y",
                "mat-inset-shadow-y",
                &inset_shadow_offset_y,
                (-24.0, 24.0),
                NUMBER,
                1,
                clone!([self => st], move |v| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| s.inset) {
                            s.offset[1] = v;
                        }
                    });
                }),
            ));
            rows.push(swatch_row(
                "Inset Color",
                &swatch_inset_shadow,
                clone!([self => st], move |color| {
                    st.mutate_active(|c| {
                        if let Some(s) = c.shadows.iter_mut().find(|s| s.inset) {
                            s.color = color;
                        }
                    });
                }),
            ));
        }

        vstack(rows).gap(Space::Sm).build()
    }
}

// =============================================================================
// Stage Backdrops & Card Dragging
// =============================================================================

fn build_stage_backdrop(mode: &StageBackdrop, project: &Project, active_screen: usize) -> View {
    match mode {
        StageBackdrop::CurrentScreen => with_control_size(ControlSize::Regular, || {
            crate::canvas::render_screen_backdrop(project, active_screen)
        }),
        StageBackdrop::ColorShapes => build_color_shapes_backdrop(),
        StageBackdrop::TextDocument => build_text_document_backdrop(),
        StageBackdrop::Checkerboard => build_checkerboard_backdrop(),
        StageBackdrop::LightSurface => {
            View::new().style(Style::new().fill().background(Color::hex(0xEFEFF4)))
        }
        StageBackdrop::DarkSurface => {
            View::new().style(Style::new().fill().background(Color::hex(0x16171C)))
        }
        StageBackdrop::Image(img) => View::new()
            .style(Style::new().fill().image_fit(lumina::ImageFit::Cover))
            .raster_image(Arc::clone(&img.data)),
    }
}

fn build_color_shapes_backdrop() -> View {
    // Rich color gradient + bold geometric shapes and high-contrast stripes so
    // blur radius, vibrancy, tint, and lens refraction read immediately.
    let bg = View::new().style(
        Style::new()
            .fill()
            .gradient(Color::hex(0x1E2A78), Color::hex(0xFF5E62))
            .gradient_angle(0.65),
    );

    let orb_a = View::new().style(
        Style::new()
            .absolute()
            .left(140.0)
            .top(95.0)
            .size(210.0, 210.0)
            .ellipse()
            .gradient(Color::hex(0x00F5A0), Color::hex(0x00D9F5))
            .gradient_angle(0.4),
    );

    let orb_b = View::new().style(
        Style::new()
            .absolute()
            .left(390.0)
            .top(210.0)
            .size(230.0, 230.0)
            .ellipse()
            .gradient(Color::hex(0xF9D423), Color::hex(0xFF4E50))
            .gradient_angle(1.1),
    );

    let stripe_block = View::new()
        .style(
            Style::new()
                .absolute()
                .left(210.0)
                .top(285.0)
                .size(290.0, 124.0)
                .corner_radius(Radius::Md)
                .background(Color::hex(0x12131A))
                .padding(Space::Md)
                .column()
                .gap(Space::Sm),
        )
        .child(
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height(14.0)
                    .corner_radius(Radius::Full)
                    .background(Color::WHITE),
            ),
        )
        .child(
            View::new().style(
                Style::new()
                    .width_percent(75.0)
                    .height(14.0)
                    .corner_radius(Radius::Full)
                    .background(Color::hex(0x38BDF8)),
            ),
        )
        .child(
            View::new().style(
                Style::new()
                    .width_percent(90.0)
                    .height(14.0)
                    .corner_radius(Radius::Full)
                    .background(Color::hex(0xFB7185)),
            ),
        );

    View::new()
        .style(Style::new().fill().overflow(Overflow::Hidden))
        .child(bg)
        .child(orb_a)
        .child(orb_b)
        .child(stripe_block)
}

fn build_text_document_backdrop() -> View {
    let paragraphs = [
        "Optical Materials & Legibility",
        "Glass surfaces float over real application content: sidebars over document lists, floating palettes over artboards, and sheets over dashboards. Drag the card across this text to verify contrast, blur radius, and vibrancy.",
        "Fine letterforms immediately reveal blur artifacts, excessive brightness shifts, and chromatic fringing that flat color fields hide. Pair frosted backgrounds with subtle borders and corner smoothing for clean separation.",
        "0123456789  ABCDEFGHIJKLMNOPQRSTUVWXYZ  abcdefghijklmnopqrstuvwxyz",
    ];
    let mut children = Vec::with_capacity(paragraphs.len());
    for (i, text) in paragraphs.iter().enumerate() {
        let mut lbl = label(*text)
            .font_size(if i == 0 { 24.0 } else { 15.0 })
            .color(if i == 0 {
                Color::hex(0x111827)
            } else {
                Color::hex(0x374151)
            });
        if i == 0 {
            lbl = lbl.weight(FontWeight::Bold);
        }
        children.push(lbl.build());
    }
    View::new()
        .style(
            Style::new()
                .fill()
                .background(Color::hex(0xFAFAFC))
                .padding(Space::Xl)
                .column()
                .gap(Space::Md),
        )
        .children(children)
}

fn build_checkerboard_backdrop() -> View {
    const CELL: f32 = 24.0;
    const COLS: usize = 48;
    const ROWS: usize = 32;
    let mut cells = Vec::with_capacity(COLS * ROWS / 2);
    for r in 0..ROWS {
        for c in 0..COLS {
            if (r + c) % 2 == 0 {
                cells.push(
                    View::new().style(
                        Style::new()
                            .absolute()
                            .left(c as f32 * CELL)
                            .top(r as f32 * CELL)
                            .size(CELL, CELL)
                            .background(Color::hex(0x22242C)),
                    ),
                );
            }
        }
    }
    View::new()
        .style(
            Style::new()
                .fill()
                .background(Color::hex(0xE8EAF0))
                .overflow(Overflow::Hidden),
        )
        .children(cells)
}

fn install_card_move(
    view: View,
    card_x: &Signal<f32>,
    card_y: &Signal<f32>,
    drag: &Rc<RefCell<Option<CardDrag>>>,
) -> View {
    view.on_pointer_down(clone!([drag, card_x, card_y], move |e: &PointerEvent| {
        if e.modifiers.alt {
            return EventResult::Propagate;
        }
        *drag.borrow_mut() = Some(CardDrag {
            start_pointer: [e.x, e.y],
            start_pos: [card_x.get_untracked(), card_y.get_untracked()],
            active: false,
        });
        EventResult::ConsumeAndCapture
    }))
    .on_pointer_move(clone!([drag, card_x, card_y], move |e: &PointerEvent| {
        let mut slot = drag.borrow_mut();
        let Some(state) = slot.as_mut() else {
            return EventResult::Propagate;
        };
        let dx = e.x - state.start_pointer[0];
        let dy = e.y - state.start_pointer[1];
        if !state.active && (dx * dx + dy * dy).sqrt() >= DRAG_SLOP_PX {
            state.active = true;
        }
        if state.active {
            card_x.set((state.start_pos[0] + dx).round().clamp(16.0, 960.0));
            card_y.set((state.start_pos[1] + dy).round().clamp(16.0, 640.0));
            return EventResult::Consume;
        }
        EventResult::Propagate
    }))
    .on_pointer_up(clone!([drag], move |_e: &PointerEvent| {
        if drag.borrow_mut().take().is_some() {
            EventResult::Release
        } else {
            EventResult::Propagate
        }
    }))
}

// =============================================================================
// Reusable Control Row Helpers
// =============================================================================

/// Chooses legible preview card text ink for `cfg`: dark ink on light opaque
/// surfaces and bright frosted fills, crisp light ink on dark or clear glass.
fn preview_card_text_color(cfg: &MaterialConfig) -> Color {
    let luma = |c: Color| 0.2126 * c.linear_r() + 0.7152 * c.linear_g() + 0.0722 * c.linear_b();

    if let Some(grad) = cfg.fill_gradient.filter(|g| !g.is_empty()) {
        let avg_alpha = (grad.start.alpha() + grad.end.alpha()) * 0.5;
        if avg_alpha >= 0.45 {
            let avg_luma = (luma(grad.start) + luma(grad.end)) * 0.5;
            return if avg_luma > 0.32 {
                Color::srgba(0.08, 0.10, 0.14, 0.94)
            } else {
                Color::WHITE.with_alpha(0.95)
            };
        }
    }

    if let Some(bc) = &cfg.backdrop {
        if bc.glass_fill_color.alpha() >= 0.45 && luma(bc.glass_fill_color) > 0.42 {
            return Color::srgba(0.08, 0.10, 0.14, 0.92);
        }
        return Color::WHITE.with_alpha(0.94);
    }

    Color::WHITE.with_alpha(0.95)
}

fn material_mini_swatch(cfg: &MaterialConfig, fallback_border: Color) -> View {
    let mut style = Style::new()
        .size(18.0, 18.0)
        .flex_shrink(0.0)
        .corner_radius(Radius::Px(if cfg.corner_smoothing > 0.3 {
            6.0
        } else {
            4.0
        }));

    if let Some(grad) = cfg.fill_gradient.filter(|g| !g.is_empty()) {
        style = match grad.kind {
            MaterialGradientKind::Linear => style
                .gradient(grad.start, grad.end)
                .gradient_angle(grad.angle_degrees.to_radians()),
            MaterialGradientKind::Conic => style
                .conic_gradient(grad.start, grad.end)
                .gradient_angle(grad.angle_degrees.to_radians()),
            _ => style,
        };
    } else if let Some(bc) = &cfg.backdrop {
        if bc.tint.alpha() > 0.08 {
            style = style.background(bc.tint);
        } else if bc.glass_fill_color.alpha() > 0.08 {
            style = style.background(bc.glass_fill_color);
        } else if bc.displacement_shape != 0 {
            style = style
                .gradient(
                    Color::srgba(0.56, 0.84, 1.0, 0.78),
                    Color::srgba(0.86, 0.95, 1.0, 0.45),
                )
                .gradient_angle(135.0_f32.to_radians());
        } else {
            style = style
                .gradient(
                    Color::srgba(0.75, 0.86, 0.98, 0.72),
                    Color::srgba(0.90, 0.95, 1.0, 0.36),
                )
                .gradient_angle(90.0_f32.to_radians());
        }
    } else if cfg.specular_intensity > 0.0 {
        style = style
            .gradient(Color::srgb(0.55, 0.58, 0.65), Color::srgb(0.32, 0.35, 0.42))
            .gradient_angle(135.0_f32.to_radians());
    } else {
        style = style.background(Color::srgb(0.6, 0.6, 0.65));
    }

    if let Some(b) = cfg.border.filter(|b| !b.is_empty()) {
        // Highlight prominent accent edges (like AccentCallout's left bar) on the swatch.
        if border_is_uniform(&b) {
            let c = if b.colors[0].alpha() > 0.18 {
                b.colors[0]
            } else {
                fallback_border
            };
            style = style.border(b.widths[0].clamp(1.0, 2.0), c);
        } else {
            let edge_w = |w: f32| {
                if w > 2.0 {
                    3.0
                } else if w > 0.0 {
                    1.0
                } else {
                    0.0
                }
            };
            if b.widths[0] > 0.0 {
                style = style.border_top(edge_w(b.widths[0]), b.colors[0]);
            }
            if b.widths[1] > 0.0 {
                style = style.border_right(edge_w(b.widths[1]), b.colors[1]);
            }
            if b.widths[2] > 0.0 {
                style = style.border_bottom(edge_w(b.widths[2]), b.colors[2]);
            }
            if b.widths[3] > 0.0 {
                style = style.border_left(edge_w(b.widths[3]), b.colors[3]);
            }
        }
    } else {
        style = style.border(1.0, fallback_border);
    }

    View::new().style(style)
}

fn compact_text_action(text: &str, color: Color, on_click: impl Fn() + 'static) -> View {
    interactive_surface(label(text).caption().color(color).build())
        .padding_vh(Space::Px(2.0), Space::Px(5.0))
        .label(text)
        .on_click(on_click)
        .build()
}

fn slider_num_row(
    title: &str,
    slider_key: &str,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let (slider_min, slider_max) = slider_range;
    let step = ((slider_max - slider_min) / 50.0).max(0.005);
    crate::editor_ui::slider_num_row(
        title,
        Some(slider_key),
        state,
        slider_range,
        bounds,
        step,
        precision,
        on_change,
    )
}

fn border_edge_row(
    edge_name: &str,
    slider_key: &str,
    swatch_key: &str,
    width_state: &NumberInputState,
    swatch_state: &ColorSwatchState,
    on_width: impl Fn(f32) + 'static,
    on_color: impl Fn(Color) + 'static,
) -> View {
    let on_width = Rc::new(on_width);
    let sig = width_state.signal();

    let s = slider(&sig)
        .key(slider_key)
        .range(0.0, 8.0)
        .on_change(clone!([on_width => cb, width_state => st], move |v| {
            st.set(v);
            cb(v);
        }))
        .build()
        .flex_fill();

    let ni = number_input(width_state)
        .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
        .step(0.5)
        .precision(1)
        .on_change(clone!([on_width => cb], move |v| {
            cb(v.clamp(NON_NEGATIVE.min, NON_NEGATIVE.max))
        }))
        .build()
        .with_style(|s| s.width(84.0).flex_shrink(0.0));

    let sw = color_swatch(swatch_state)
        .key(swatch_key)
        .label(format!("{edge_name} Border Color"))
        .on_change(on_color)
        .build();

    vstack([
        label(edge_name).caption().build(),
        hstack([s, ni, sw]).gap(Space::Xs).build(),
    ])
    .gap(Space::Px(2.0))
    .build()
}

#[allow(clippy::too_many_arguments)]
fn slider_num_row_tipped(
    title: &str,
    tip: &str,
    slider_key: &str,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let (slider_min, slider_max) = slider_range;
    let step = ((slider_max - slider_min) / 50.0).max(0.005);
    crate::editor_ui::slider_num_row_with_tip(
        title,
        Some(tip),
        Some(slider_key),
        state,
        slider_range,
        bounds,
        step,
        precision,
        on_change,
    )
}

fn toggle_row(title: &str, checked: &Signal<bool>, on_change: impl Fn(bool) + 'static) -> View {
    crate::editor_ui::toggle_row(title, checked, on_change)
}

fn toggle_row_tipped(
    title: &str,
    tip: &str,
    checked: &Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> View {
    crate::editor_ui::toggle_row_with_tip(title, Some(tip), checked, on_change)
}

fn swatch_row(title: &str, state: &ColorSwatchState, on_change: impl Fn(Color) + 'static) -> View {
    crate::editor_ui::swatch_row(title, state, on_change)
}

fn swatch_row_tipped(
    title: &str,
    tip: &str,
    state: &ColorSwatchState,
    on_change: impl Fn(Color) + 'static,
) -> View {
    crate::editor_ui::swatch_row_with_tip(title, Some(tip), state, on_change)
}

fn select_row(
    title: &str,
    _key: &str,
    options: &[&str],
    state: &SelectState,
    on_change: impl Fn(usize) + 'static,
) -> View {
    crate::editor_ui::select_row(title, options, state, on_change)
}

fn select_row_tipped(
    title: &str,
    tip: &str,
    _key: &str,
    options: &[&str],
    state: &SelectState,
    on_change: impl Fn(usize) + 'static,
) -> View {
    crate::editor_ui::select_row_with_tip(title, Some(tip), options, state, on_change)
}

// =============================================================================
// Clipboard Helper (Native & Web)
// =============================================================================

fn copy_to_clipboard(text: &str, toasts: &ToastHost, title: &str) {
    crate::editor_ui::copy_to_clipboard(
        text,
        toasts,
        format!("Copied Rust snippet for \u{201C}{title}\u{201D}"),
    );
}

// =============================================================================
// Enum Index Mappings
// =============================================================================

fn algorithm_to_index(alg: BlurAlgorithm) -> usize {
    match alg {
        BlurAlgorithm::Kawase => 0,
        BlurAlgorithm::Gaussian => 1,
        BlurAlgorithm::DualFilter => 2,
        _ => 0,
    }
}

fn index_to_algorithm(idx: usize) -> BlurAlgorithm {
    match idx {
        1 => BlurAlgorithm::Gaussian,
        2 => BlurAlgorithm::DualFilter,
        _ => BlurAlgorithm::Kawase,
    }
}

fn blur_ramp_to_index(ramp: Option<BlurRamp>) -> usize {
    match ramp {
        None => 0,
        Some(BlurRamp::Linear { from, to }) if from[1] >= to[1] => 1,
        Some(BlurRamp::Linear { .. }) => 2,
        Some(BlurRamp::Radial { .. }) => 3,
        Some(_) => 0,
    }
}

fn index_to_blur_ramp(idx: usize) -> Option<BlurRamp> {
    match idx {
        1 => Some(BlurRamp::linear([0.0, 1.0], [0.0, 0.0])),
        2 => Some(BlurRamp::linear([0.0, 0.0], [0.0, 1.0])),
        3 => Some(BlurRamp::radial([0.5, 0.5], 0.2, 0.85)),
        _ => None,
    }
}

fn displacement_to_index(shape: DisplacementShape) -> usize {
    match shape {
        DisplacementShape::None => 0,
        DisplacementShape::ConvexLens => 1,
        DisplacementShape::ConcaveLens => 2,
        DisplacementShape::Ripple => 3,
        DisplacementShape::HeatHaze => 4,
        DisplacementShape::Swirl => 5,
        DisplacementShape::EdgeBand => 6,
        _ => 0,
    }
}

fn index_to_displacement(idx: usize) -> DisplacementShape {
    match idx {
        1 => DisplacementShape::ConvexLens,
        2 => DisplacementShape::ConcaveLens,
        3 => DisplacementShape::Ripple,
        4 => DisplacementShape::HeatHaze,
        5 => DisplacementShape::Swirl,
        6 => DisplacementShape::EdgeBand,
        _ => DisplacementShape::None,
    }
}

fn lighting_mode_to_index(mode: LightingMode) -> usize {
    match mode {
        LightingMode::Static => 0,
        LightingMode::Cursor => 1,
        LightingMode::Animated => 2,
        _ => 0,
    }
}

fn index_to_lighting_mode(idx: usize) -> LightingMode {
    match idx {
        1 => LightingMode::Cursor,
        2 => LightingMode::Animated,
        _ => LightingMode::Static,
    }
}

fn surface_effect_to_index(effect: SurfaceEffect) -> usize {
    match effect {
        SurfaceEffect::Static => 0,
        SurfaceEffect::Shimmer => 1,
        SurfaceEffect::Pulse => 2,
        SurfaceEffect::Ripple => 3,
        _ => 0,
    }
}

fn index_to_surface_effect(idx: usize) -> SurfaceEffect {
    match idx {
        1 => SurfaceEffect::Shimmer,
        2 => SurfaceEffect::Pulse,
        3 => SurfaceEffect::Ripple,
        _ => SurfaceEffect::Static,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> MaterialsViewState {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let workspace_mode = Signal::new(WorkspaceMode::Materials);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        MaterialsViewState::new(
            project,
            active_screen,
            workspace_mode,
            selection,
            undo,
            toasts,
        )
    }

    #[test]
    fn editing_a_preset_auto_forks_into_project_materials() {
        let st = test_state();
        st.selected
            .set(MaterialSelection::Preset(MaterialPreset::GlassRegular));
        assert!(st.project.get_untracked().materials.is_empty());

        st.mutate_active(|cfg| {
            cfg.backdrop
                .get_or_insert_with(BackdropConfig::default)
                .blur_radius = 32.0;
        });

        let proj = st.project.get_untracked();
        assert_eq!(proj.materials.len(), 1);
        let def = proj.materials.get("Glass Regular").expect("auto-forked");
        assert_eq!(def.base_preset, Some(MaterialPreset::GlassRegular));
        assert_eq!(def.config.backdrop.unwrap().blur_radius, 32.0);
        assert_eq!(
            st.selected.get_untracked(),
            MaterialSelection::Named("Glass Regular".to_string())
        );
    }

    #[test]
    fn materials_view_layout_has_non_collapsed_three_panes() {
        let st = test_state();
        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let ws_id = tree
            .find_view_by_key("materials-workspace")
            .expect("materials workspace");
        let ws_bounds = tree.get_bounds(ws_id).expect("ws bounds");
        assert!(ws_bounds.width >= 1200.0);
        assert!(ws_bounds.height >= 700.0);

        let stage_id = tree
            .find_view_by_key("materials-stage-area")
            .expect("stage area");
        let stage_bounds = tree.get_bounds(stage_id).expect("stage bounds");
        assert!(
            stage_bounds.width >= 320.0,
            "stage width: {}",
            stage_bounds.width
        );
        assert!(
            stage_bounds.height >= 400.0,
            "stage height: {}",
            stage_bounds.height
        );

        let card_id = tree
            .find_view_by_key("materials-preview-card")
            .expect("preview card");
        let card_bounds = tree.get_bounds(card_id).expect("card bounds");
        assert_eq!(card_bounds.width, DEFAULT_CARD_W);
        assert_eq!(card_bounds.height, DEFAULT_CARD_H);
    }

    #[test]
    fn preview_card_handle_is_visible_and_rotates_across_rebuilds() {
        let st = test_state();
        let build_root = || {
            View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(st.build())
        };
        let mut tree = lumina::ViewTree::new(build_root()).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");
        let mut ctx = lumina::InteractionContext::new();

        let card_id = tree
            .find_view_by_key("materials-preview-card")
            .expect("preview card");
        let cb = tree.get_rendered_bounds(card_id).expect("card bounds");
        let (cx, cy) = (cb.x + cb.width * 0.5, cb.y + cb.height * 0.5);

        let handle_key = format!("__rotatable-handle-{:?}", st.card_angle.id());
        let handle_id = tree
            .find_view_by_key(&handle_key)
            .expect("rotation handle must be visible on materials preview card");
        let hb = tree.get_rendered_bounds(handle_id).expect("handle bounds");
        let (hx, hy) = (hb.x + hb.width * 0.5, hb.y + hb.height * 0.5);
        assert!(
            (hx - cx).abs() <= 1.0,
            "handle centered over card: {hx} vs {cx}"
        );
        assert!(
            hy < cb.y,
            "handle sits above card top edge: {hy} vs {}",
            cb.y
        );

        // Dragging the handle clockwise 90° around the card center rotates card_angle.
        let mut down = PointerEvent::new(hx, hy);
        down.buttons_down = 1;
        tree.handle_pointer_event(&mut ctx, down, lumina::PointerEventKind::Down);
        tree.set_root(build_root()).expect("rebuild after down");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let mut mv = PointerEvent::new(cx + (cy - hy), cy);
        mv.buttons_down = 1;
        tree.handle_pointer_event(&mut ctx, mv, lumina::PointerEventKind::Move);
        assert!(
            (st.card_angle.get_untracked() - std::f32::consts::FRAC_PI_2).abs() < 0.05,
            "handle drag should rotate card by ~90°, got {}",
            st.card_angle.get_untracked().to_degrees()
        );

        let up = PointerEvent::new(cx + (cy - hy), cy);
        tree.handle_pointer_event(&mut ctx, up, lumina::PointerEventKind::Up);
    }

    #[test]
    fn duplicate_delete_and_open_for_ref_manage_selection_and_mode() {
        let st = test_state();
        st.fork_preset(MaterialPreset::HolographicFoil);
        assert!(
            st.project
                .get_untracked()
                .materials
                .contains_key("Holographic Foil")
        );

        st.duplicate_named("Holographic Foil");
        assert!(
            st.project
                .get_untracked()
                .materials
                .contains_key("Holographic Foil Copy")
        );

        st.delete_named("Holographic Foil Copy");
        assert!(
            !st.project
                .get_untracked()
                .materials
                .contains_key("Holographic Foil Copy")
        );

        st.workspace_mode.set(WorkspaceMode::Screens);
        st.open_for_ref(
            &MaterialRef::Named("Holographic Foil".to_string()),
            0,
            "node-1",
        );
        assert_eq!(st.workspace_mode.get_untracked(), WorkspaceMode::Materials);
        assert_eq!(
            st.selected.get_untracked(),
            MaterialSelection::Named("Holographic Foil".to_string())
        );

        let snippet = emit_copy_rust_snippet(
            "Holographic Foil",
            &st.project
                .get_untracked()
                .materials
                .get("Holographic Foil")
                .unwrap()
                .config,
            None,
            lumina::ColorScheme::Light,
        );
        assert!(snippet.contains("Material::new()"));
        assert!(snippet.contains("SurfaceEffect::Shimmer"));
        assert!(snippet.contains(".gradient("));
    }

    #[test]
    fn adaptive_preview_card_text_uses_dark_ink_on_light_surfaces() {
        let light_card = MaterialPreset::ElevatedCard.to_config(lumina::ColorScheme::Light);
        let dark_card = MaterialPreset::ElevatedCard.to_config(lumina::ColorScheme::Dark);
        let neon = MaterialPreset::NeonGlow.to_config(lumina::ColorScheme::Light);
        let brushed = MaterialPreset::BrushedMetal.to_config(lumina::ColorScheme::Light);

        let light_ink = preview_card_text_color(&light_card);
        let dark_ink = preview_card_text_color(&dark_card);
        let neon_ink = preview_card_text_color(&neon);
        let brushed_ink = preview_card_text_color(&brushed);

        assert!(light_ink.linear_r() < 0.2, "light card should use dark ink");
        assert!(
            brushed_ink.linear_r() < 0.2,
            "brushed metal should use dark ink"
        );
        assert!(dark_ink.linear_r() > 0.8, "dark card should use light ink");
        assert!(neon_ink.linear_r() > 0.8, "neon glow should use light ink");
    }

    #[test]
    fn all_presets_build_cleanly_in_materials_view() {
        let st = test_state();
        for &preset in MaterialPreset::ALL {
            st.selected.set(MaterialSelection::Preset(preset));
            let root = View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(st.build());
            let mut tree = lumina::ViewTree::new(root).expect("view tree");
            tree.compute_layout(1280.0, 800.0).expect("layout");
        }
    }

    #[test]
    fn blank_new_material_starts_with_default_config_and_clean_rust() {
        let st = test_state();
        let name = st
            .create_material("New Material", MaterialDef::default())
            .expect("created");
        let proj = st.project.get_untracked();
        let def = proj.materials.get(&name).expect("stored");
        assert_eq!(def.config, MaterialConfig::default());
        assert_eq!(def.base_preset, None);
        assert_eq!(def.config.backdrop, None);
        let snippet = emit_copy_rust_snippet(&name, &def.config, None, lumina::ColorScheme::Light);
        assert_eq!(snippet, "// New Material\nMaterial::new()\n");
    }

    #[test]
    fn materials_context_menu_registers_overlay_and_builds_for_named_and_preset() {
        let st = test_state();
        let name = st
            .create_material("CardGlass", MaterialDef::default())
            .expect("created");
        // Assign the material to two widgets so the multi-usage submenu branch runs.
        st.project.update(|p| {
            let mut n1 = crate::description::WidgetNode::new(crate::description::Widget::Panel {
                glass: None,
            });
            n1.style.material = Some(MaterialRef::Named(name.clone()));
            let mut n2 = crate::description::WidgetNode::new(crate::description::Widget::Panel {
                glass: None,
            });
            n2.style.material = Some(MaterialRef::Named(name.clone()));
            p.screens[0].root.children.push(n1);
            p.screens[0].root.children.push(n2);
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
                key == Some("materials-workspace")
                    && matches!(reg, OverlayRegistration::ContextMenu(_))
            });
        assert!(
            has_ctx,
            "materials-workspace must register a ContextMenu overlay"
        );

        st.ctx_target
            .set(Some(MaterialCtxTarget::Named(name.clone())));
        let named_menu = st.build_context_menu_content();
        let mut named_tree = lumina::ViewTree::new(named_menu).expect("named menu");
        named_tree.compute_layout(400.0, 400.0).expect("layout");

        st.ctx_target.set(Some(MaterialCtxTarget::Preset(
            MaterialPreset::RefractiveLens,
        )));
        let preset_menu = st.build_context_menu_content();
        let mut preset_tree = lumina::ViewTree::new(preset_menu).expect("preset menu");
        preset_tree.compute_layout(400.0, 400.0).expect("layout");

        // Copying Rust for a specific preset doesn't alter current selection.
        let prev_sel = st.selected.get_untracked();
        let snippet = st.copy_rust_for_preset(MaterialPreset::RefractiveLens);
        assert!(!snippet.is_empty());
        assert_eq!(st.selected.get_untracked(), prev_sel);
    }

    #[test]
    fn material_slider_rows_accept_values_past_soft_track_max() {
        let st = test_state();
        let mut def = MaterialDef::default();
        def.config.backdrop = Some(BackdropConfig::default());
        let name = st.create_material("HeavyGlass", def).expect("created");
        st.selected.set(MaterialSelection::Named(name.clone()));

        let root = View::new()
            .style(Style::new().size(1280.0, 2400.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 2400.0).expect("layout");

        let blur_slider = tree
            .find_view_by_key("mat-blur-radius")
            .expect("blur radius slider");
        let sb = tree.get_bounds(blur_slider).expect("slider bounds");
        let mut field = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(b) = tree.get_bounds(v.id())
                && (b.y + b.height * 0.5 - (sb.y + sb.height * 0.5)).abs() < 12.0
                && b.x > sb.x
            {
                field = Some(b);
            }
        });
        let fb = field.expect("blur radius number input");
        let mut ctx = lumina::InteractionContext::new();
        let press = lumina::PointerEvent::new(fb.x + fb.width * 0.5, fb.y + fb.height * 0.5);
        tree.handle_pointer_event(&mut ctx, press, lumina::PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, press, lumina::PointerEventKind::Up);
        tree.handle_ime_event(
            &ctx,
            lumina::ImeEvent::ReplaceRange {
                range: (0, usize::MAX),
                text: "80".to_string(),
            },
        );

        let proj = st.project.get_untracked();
        let blur = proj
            .materials
            .get(&name)
            .and_then(|d| d.config.backdrop.as_ref())
            .map(|b| b.blur_radius);
        assert_eq!(
            blur,
            Some(80.0),
            "blur radius above 50px slider track must not be clamped"
        );
    }

    #[test]
    fn per_edge_border_controls_reflect_and_edit_asymmetric_materials() {
        let st = test_state();
        st.sec_bevel_border.set(true);
        st.selected
            .set(MaterialSelection::Preset(MaterialPreset::AccentCallout));

        let build_tree = |st: &MaterialsViewState| {
            let root = View::new()
                .style(Style::new().size(1280.0, 2400.0).column())
                .child(st.build());
            let mut tree = lumina::ViewTree::new(root).expect("view tree");
            tree.compute_layout(1280.0, 2400.0).expect("layout");
            tree
        };

        // Accent Callout automatically enters Per-Edge mode with exact widths synced.
        let tree = build_tree(&st);
        assert!(
            st.border_per_edge.get_untracked(),
            "asymmetric preset must auto-enable Per Edge mode"
        );
        assert_eq!(
            st.controls
                .number_draft("border_width:0", 0.0)
                .get_untracked(),
            1.0
        );
        assert_eq!(
            st.controls
                .number_draft("border_width:1", 0.0)
                .get_untracked(),
            1.0
        );
        assert_eq!(
            st.controls
                .number_draft("border_width:2", 0.0)
                .get_untracked(),
            1.0
        );
        assert_eq!(
            st.controls
                .number_draft("border_width:3", 0.0)
                .get_untracked(),
            5.0
        );
        assert!(tree.find_view_by_key("mat-border-left").is_some());
        assert!(tree.find_view_by_key("mat-border-w").is_none());

        // Typing into the Left edge number input auto-forks Accent Callout and
        // updates ONLY the left edge while preserving top/right/bottom.
        let left_slider = tree
            .find_view_by_key("mat-border-left")
            .expect("left border slider");
        let sb = tree.get_bounds(left_slider).expect("slider bounds");
        let mut field = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(b) = tree.get_bounds(v.id())
                && (b.y + b.height * 0.5 - (sb.y + sb.height * 0.5)).abs() < 12.0
                && b.x > sb.x
            {
                field = Some(b);
            }
        });
        let fb = field.expect("left border number input");
        let mut tree = tree;
        let mut ctx = lumina::InteractionContext::new();
        let press = lumina::PointerEvent::new(fb.x + fb.width * 0.5, fb.y + fb.height * 0.5);
        tree.handle_pointer_event(&mut ctx, press, lumina::PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, press, lumina::PointerEventKind::Up);
        tree.handle_ime_event(
            &ctx,
            lumina::ImeEvent::ReplaceRange {
                range: (0, usize::MAX),
                text: "6".to_string(),
            },
        );

        let proj = st.project.get_untracked();
        let forked = proj
            .materials
            .get("Accent Callout")
            .expect("editing preset must auto-fork");
        let b = forked.config.border.expect("border present");
        assert_eq!(b.widths, [1.0, 1.0, 1.0, 6.0]);

        let snippet = emit_copy_rust_snippet(
            "Accent Callout",
            &forked.config,
            None,
            lumina::ColorScheme::Light,
        );
        assert!(snippet.contains(".border_left(6.0,"), "{snippet}");
        assert!(snippet.contains(".border_top(1.0,"), "{snippet}");

        // Switching back to All collapses to uniform using the prominent edge (6.0).
        st.set_border_mode(false);
        let proj_uniform = st.project.get_untracked();
        let collapsed = proj_uniform
            .materials
            .get("Accent Callout")
            .unwrap()
            .config
            .border
            .expect("collapsed border");
        assert!(border_is_uniform(&collapsed));
        assert_eq!(collapsed.widths, [6.0; 4]);

        // Switching to a uniform preset resets mode to All without forking.
        let count_before = st.project.get_untracked().materials.len();
        st.selected
            .set(MaterialSelection::Preset(MaterialPreset::ElevatedCard));
        let tree_uniform = build_tree(&st);
        assert!(!st.border_per_edge.get_untracked());
        assert!(tree_uniform.find_view_by_key("mat-border-w").is_some());
        st.set_border_mode(true);
        assert_eq!(
            st.project.get_untracked().materials.len(),
            count_before,
            "toggling Per Edge on a read-only preset must not fork until edited"
        );

        // Single-edge preset (ProgressiveFrost) seeds a non-transparent swatch
        // for zero-width edges so raising Left produces a visible border.
        st.selected
            .set(MaterialSelection::Preset(MaterialPreset::ProgressiveFrost));
        let _ = build_tree(&st);
        assert!(st.border_per_edge.get_untracked());
        assert_eq!(
            st.controls
                .number_draft("border_width:0", 0.0)
                .get_untracked(),
            1.0
        );
        assert_eq!(
            st.controls
                .number_draft("border_width:3", 0.0)
                .get_untracked(),
            0.0
        );
        assert!(
            st.controls
                .swatch_draft("border_edge:3", Color::TRANSPARENT)
                .color()
                .alpha()
                > 0.0,
            "zero-width edge swatch must seed a visible fallback color"
        );
    }

    #[test]
    fn materials_stage_bar_does_not_clip_or_collide_at_min_window_width() {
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

        let st = test_state();
        let root = View::new()
            .style(Style::new().size(960.0, 640.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("materials view");
        tree.compute_layout_with_text(960.0, 640.0, &mut FlatMeasurer)
            .expect("min width layout");

        let bar_id = tree
            .find_view_by_key("materials-stage-bar")
            .expect("materials stage bar");
        let bar_b = tree.get_bounds(bar_id).expect("stage bar bounds");
        let shape_id = tree
            .find_view_by_key("materials-card-shape")
            .expect("shape button");
        let shape_b = tree.get_bounds(shape_id).expect("shape bounds");
        let radius_id = tree
            .find_view_by_key("mat-card-radius")
            .expect("radius input");
        let radius_b = tree.get_bounds(radius_id).expect("radius bounds");

        assert!(
            bar_b.width >= 300.0 && bar_b.height >= 28.0,
            "stage bar collapsed at 960px: {bar_b:?}"
        );
        assert!(
            shape_b.width >= 40.0 && radius_b.width >= 70.0,
            "stage bar controls squeezed at 960px: shape={shape_b:?}, radius={radius_b:?}"
        );
        assert!(
            shape_b.x + shape_b.width <= radius_b.x + 0.5,
            "shape button ({shape_b:?}) overlapped radius input ({radius_b:?})"
        );
    }

    #[test]
    fn delete_named_toast_uses_live_action_registry_undo_shortcut() {
        let reg = crate::keybindings::default_registry();
        reg.set_shortcut(
            crate::keybindings::EDIT_UNDO,
            Some(lumina::Shortcut::new(lumina::Modifier::Alt, lumina::Key::U)),
        );
        let st = test_state().with_actions(reg.clone());
        let expected = reg
            .shortcut_display(crate::keybindings::EDIT_UNDO)
            .expect("registered undo display");
        let msg = st.format_delete_toast("GlassCard", 2);
        assert!(
            msg.contains(&expected) && msg.contains("cleared from 2 widgets"),
            "expected live undo shortcut {expected} in toast: {msg}"
        );
    }
}
