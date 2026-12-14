//! Inspector — typed property editing for the selected widget.
//!
//! When a single widget is selected on the canvas, the inspector shows its
//! type-specific properties with appropriate editors. Changes write back
//! to the document signal and the canvas updates in real time.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    AlignItems as LuminaAlignItems, Color, CursorStyle, EventResult, FontWeight, Key, KeyEvent,
    Overflow, Role, Signal, Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, ColorSwatchState, ControlSize, NumberInputState,
    SelectOption, TextFieldState, ToastHost, alert_dialog, button, confirm_dialog,
    disclosure_group, disclosure_group_controlled, panel, scroll_view, select_items, select_option,
    text_input,
};
use lumina_ui::{PresentExt, Radius, ScrollController, ScrollState, Tooltip};

use crate::canvas::resolve_project_theme;
use crate::description::{
    AlignItems, Artboard, BadgeVariant, BorderColors, ButtonVariant, ColorValue, ConfirmationGuard,
    CustomPreset, DEFAULT_ARTBOARD_GAP, DEFAULT_DRAWER_SIZE, DEVICE_PRESETS, DeviceCategory,
    Dimension, DrawerEdgeKind, Edges, EventAction, FontWeight as DescFontWeight, GuardVariant,
    ImageFit, JustifyContent, KeyboardShortcut, MaterialDef, MaterialPreset, MaterialRef, NavMode,
    NavTransitionKind, NodeStyle, Project, ProjectBreakpoints, QUICK_SCREEN_PRESETS,
    RepeaterBinding, ResponsiveSizeClass, Screen, ScreenPresentation, SheetDetent, StackDirection,
    TableColumnDef, TextTier as DescTextTier, ToastActionConfig, ToastReaction, ToastVariant,
    TooltipConfig, TooltipPlacement, ValidationRule, ValidationTrigger, ValidationType, Widget,
    WidgetNode, default_toast_duration, is_destructive_event_name, state_variant_name,
    validate_state_name,
};
use crate::edit;
use crate::materials::unique_material_name;
use crate::undo::UndoStack;
use crate::validation::{
    Bounds, DETENT_FRACTION, FONT_SIZE, NON_NEGATIVE, NUMBER, PRECISION, PREVIEW_COUNT,
    SCREEN_SIZE, TABLE_ROWS, TEXT_AREA_ROWS, UNIT,
};

// =============================================================================
// Per-Selection State Cache
// =============================================================================

/// Caches interactive widget state (TextFieldState, Signals) across rebuilds.
/// Invalidated when the inspected node changes.
#[derive(Clone, Default)]
struct EditorCache {
    /// The node ID this cache was built for.
    node_id: Option<String>,
    /// Cached TextFieldStates keyed by property name.
    text: HashMap<String, TextFieldState>,
    /// Cached NumberInputState keyed by property name.
    numbers: HashMap<String, NumberInputState>,
    /// Cached enum selection signals keyed by property name.
    enums: HashMap<String, Signal<Option<usize>>>,
    /// Cached open/close signals for select dropdowns keyed by property name.
    bools: HashMap<String, Signal<bool>>,
    /// Persistent user-toggled booleans (e.g. Sample Data disclosure) not reset on rebuild.
    persistent_bools: HashMap<String, Signal<bool>>,
    /// Persistent error/status string signals (e.g. Sample Data JSON parse error).
    errors: HashMap<String, Signal<Option<String>>>,
    /// Cached color-swatch states (popover open flag + picker HSV) keyed by
    /// property name. Persisted so the picker's hue survives rebuilds.
    swatches: HashMap<String, ColorSwatchState>,
}

impl EditorCache {
    /// Ensure the cache is for the given node. Clears if the node changed.
    fn ensure_for(&mut self, node_id: &str) {
        if self.node_id.as_deref() != Some(node_id) {
            self.node_id = Some(node_id.to_string());
            self.text.clear();
            self.numbers.clear();
            self.enums.clear();
            self.bools.clear();
            self.persistent_bools.clear();
            self.errors.clear();
            self.swatches.clear();
        }
    }

    fn text_state(&mut self, key: &str, value: &str) -> TextFieldState {
        let state = self
            .text
            .entry(key.to_string())
            .or_insert_with(|| TextFieldState::new(value));
        if state.get_untracked() != value {
            state.set(value);
        }
        state.clone()
    }

    /// Returns a cached TextFieldState seeded once on creation without
    /// clobbering in-progress edits on rebuild (used for draft JSON editing).
    fn draft_text_state(&mut self, key: &str, initial: &str) -> TextFieldState {
        self.text
            .entry(key.to_string())
            .or_insert_with(|| TextFieldState::new(initial))
            .clone()
    }

    fn persistent_bool(&mut self, key: &str, initial: bool) -> Signal<bool> {
        self.persistent_bools
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(initial))
            .clone()
    }

    fn error_signal(&mut self, key: &str) -> Signal<Option<String>> {
        self.errors
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(None))
            .clone()
    }

    fn number_state(&mut self, key: &str, value: f32) -> NumberInputState {
        let state = self
            .numbers
            .entry(key.to_string())
            .or_insert_with(|| NumberInputState::new(value));
        if state.get_untracked() != value {
            state.set(value);
        }
        state.clone()
    }

    fn enum_signal(&mut self, key: &str, value: usize) -> Signal<Option<usize>> {
        let sig = self
            .enums
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(Some(value)));
        if sig.get_untracked() != Some(value) {
            sig.set(Some(value));
        }
        sig.clone()
    }

    fn bool_signal(&mut self, key: &str, value: bool) -> Signal<bool> {
        let sig = self
            .bools
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(value));
        if sig.get_untracked() != value {
            sig.set(value);
        }
        sig.clone()
    }

    /// Returns the persistent swatch state for a color property, syncing it
    /// with the document color. `ColorSwatchState::seed` preserves hue when the
    /// 8-bit RGB/alpha matches, so calling it on rebuild won't snap hue on gray.
    fn swatch_state(&mut self, key: &str, color: Color) -> ColorSwatchState {
        let state = self
            .swatches
            .entry(key.to_string())
            .or_insert_with(|| ColorSwatchState::new(color));
        state.seed(color);
        state.clone()
    }
}

// =============================================================================
// Inspector State
// =============================================================================

/// Callback invoked when the user clicks "Edit in Materials" in the Inspector.
type EditMaterialCallback = Rc<dyn Fn(&MaterialRef, usize, &str)>;

/// Which shortcut slot the Inspector is currently capturing a live key combo for (§1.19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShortcutRecordTarget {
    /// Bind or replace the shortcut for a named event (optionally auto-populating
    /// `node_id`'s tooltip shortcut hint when unset).
    ForEvent {
        event: String,
        node_id: Option<String>,
    },
    /// Replace the key+modifiers on an existing entry in `Project::keyboard_shortcuts`.
    ReplaceIndex(usize),
}

/// Inspector state — reads selection and document to show property editors.
/// Owns a per-selection state cache so interactive widgets (text fields,
/// select dropdowns, number inputs) persist across reactive rebuilds.
#[derive(Clone)]
pub struct InspectorState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    cache: Rc<RefCell<EditorCache>>,
    /// Which collapsible style subsections are currently expanded.
    expanded_style_sections: Signal<HashSet<&'static str>>,
    /// Open/closed states for top-level Inspector disclosure groups.
    sec_properties: Signal<bool>,
    sec_repeater: Signal<bool>,
    sec_tooltip: Signal<bool>,
    sec_accessibility: Signal<bool>,
    sec_validation: Signal<bool>,
    sec_events: Signal<bool>,
    sec_states: Signal<bool>,
    sec_artboard: Signal<bool>,
    sec_artboards: Signal<bool>,
    sec_breakpoints: Signal<bool>,
    sec_presentation: Signal<bool>,
    sec_navigation: Signal<bool>,
    sec_toast_reactions: Signal<bool>,
    sec_confirmation_guards: Signal<bool>,
    sec_keyboard_shortcuts: Signal<bool>,
    sec_wrap_in: Signal<bool>,
    sec_bulk_actions: Signal<bool>,
    /// Active shortcut-recording target, when the user clicked "Record…".
    pub recording_shortcut: Signal<Option<ShortcutRecordTarget>>,
    /// Shared signal of node IDs currently previewing their validation error state on the canvas.
    error_preview_nodes: Signal<HashSet<String>>,
    /// Shared map of active node states (`owner_node_id -> state_name`) synced with the canvas (§1.16).
    active_states: Signal<BTreeMap<String, String>>,
    /// Inline add-state form visibility, text buffer, and validation error (§1.16).
    adding_state: Signal<bool>,
    new_state_name: TextFieldState,
    new_state_error: Signal<Option<String>>,
    /// Inline rename-state target `(owner_id, old_name)`, text buffer, and error (§1.16).
    renaming_state: Signal<Option<(String, String)>>,
    rename_state_buf: TextFieldState,
    rename_state_error: Signal<Option<String>>,
    /// Pending confirmation dialog when deleting a modified state variant (§1.16).
    pending_delete_state: Signal<Option<(String, String)>>,
    pub(crate) delete_state_modal_visible: Signal<bool>,
    /// Scroll state for the inspector panel.
    pub scroll: ScrollController,
    /// Optional callback invoked by the Material picker's "Edit in Materials"
    /// action: `(material_ref, screen_idx, node_id)`.
    on_edit_material: Option<EditMaterialCallback>,
    /// Shared asset store (image byte cache + Lucide/Material/user icon sets).
    assets: Rc<RefCell<crate::assets::AssetStore>>,
    /// Revision signal bumped when assets change.
    assets_revision: Signal<u64>,
    /// Shared project file handle for project-relative image browsing/thumbnails.
    project_file: Option<Rc<RefCell<crate::project_file::ProjectFile>>>,
    /// Optional callback that switches the left sidebar to the Icon Browser tab.
    on_open_icon_browser: Option<Rc<dyn Fn()>>,
    /// Optional callback that fits and centers the canvas viewport on the active screen.
    on_fit_canvas: Option<Rc<dyn Fn()>>,
    /// Optional callback that fits the active artboard height to its natural content (§1.10).
    on_fit_content: Option<Rc<dyn Fn()>>,
    /// Active artboard index (shared with `CanvasState::active_artboard`, §1.10).
    pub active_artboard: Signal<usize>,
    /// Active responsive override editing scope (`None` = Base / All sizes, `Some(c)` = override for `c`, §1.10).
    pub active_breakpoint_scope: Signal<Option<ResponsiveSizeClass>>,
    /// Shared custom widget manifest registry (§1.12).
    custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    /// Revision signal bumped when custom widget manifests reload.
    custom_widgets_revision: Signal<u64>,
    /// Active light/dark preview pole (shared with `CanvasState::preview_pole`) for
    /// real-time WCAG contrast feedback in color editors (§1.8).
    preview_pole: Signal<crate::theme_editor::ThemePole>,
}

impl InspectorState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        Self {
            project,
            active_screen,
            selection,
            undo,
            toasts,
            cache: Rc::new(RefCell::new(EditorCache::default())),
            expanded_style_sections: Signal::new(HashSet::new()),
            sec_properties: Signal::new(true),
            sec_repeater: Signal::new(false),
            sec_tooltip: Signal::new(false),
            sec_accessibility: Signal::new(false),
            sec_validation: Signal::new(false),
            sec_events: Signal::new(false),
            sec_states: Signal::new(false),
            sec_artboard: Signal::new(true),
            sec_artboards: Signal::new(false),
            sec_breakpoints: Signal::new(false),
            sec_presentation: Signal::new(false),
            sec_navigation: Signal::new(false),
            sec_toast_reactions: Signal::new(false),
            sec_confirmation_guards: Signal::new(false),
            sec_keyboard_shortcuts: Signal::new(false),
            sec_wrap_in: Signal::new(true),
            sec_bulk_actions: Signal::new(true),
            recording_shortcut: Signal::new(None),
            error_preview_nodes: Signal::new(HashSet::new()),
            active_states: Signal::new(BTreeMap::new()),
            adding_state: Signal::new(false),
            new_state_name: TextFieldState::new(""),
            new_state_error: Signal::new(None),
            renaming_state: Signal::new(None),
            rename_state_buf: TextFieldState::new(""),
            rename_state_error: Signal::new(None),
            pending_delete_state: Signal::new(None),
            delete_state_modal_visible: Signal::new(false),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("inspector"),
            on_edit_material: None,
            assets: Rc::new(RefCell::new(crate::assets::AssetStore::new())),
            assets_revision: Signal::new(0),
            project_file: None,
            on_open_icon_browser: None,
            on_fit_canvas: None,
            on_fit_content: None,
            active_artboard: Signal::new(0),
            active_breakpoint_scope: Signal::new(None),
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
            custom_widgets_revision: Signal::new(0),
            preview_pole: Signal::new(crate::theme_editor::ThemePole::Light),
        }
    }

    /// Shares the canvas light/dark preview pole so inline contrast badges track it live.
    pub fn with_preview_pole(mut self, pole: Signal<crate::theme_editor::ThemePole>) -> Self {
        self.preview_pole = pole;
        self
    }

    /// Connects the inspector to the shared custom widget registry (§1.12).
    pub fn with_custom_widgets(
        mut self,
        custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
        custom_widgets_revision: Signal<u64>,
    ) -> Self {
        self.custom_widgets = custom_widgets;
        self.custom_widgets_revision = custom_widgets_revision;
        self
    }

    /// Connects the inspector to the shared asset store and project file.
    pub fn with_assets(
        mut self,
        assets: Rc<RefCell<crate::assets::AssetStore>>,
        assets_revision: Signal<u64>,
        project_file: Rc<RefCell<crate::project_file::ProjectFile>>,
    ) -> Self {
        self.assets = assets;
        self.assets_revision = assets_revision;
        self.project_file = Some(project_file);
        self
    }

    /// Connects the Inspector's "Browse Icons" actions to open the Icon Browser tab.
    pub fn with_open_icon_browser(mut self, f: impl Fn() + 'static) -> Self {
        self.on_open_icon_browser = Some(Rc::new(f));
        self
    }

    /// Connects the Inspector's screen size presets to fit and center the canvas.
    pub fn with_fit_canvas(mut self, f: impl Fn() + 'static) -> Self {
        self.on_fit_canvas = Some(Rc::new(f));
        self
    }

    /// Connects the Inspector's "Fit to Content" action to measure and resize the active artboard (§1.10).
    pub fn with_fit_content(mut self, f: impl Fn() + 'static) -> Self {
        self.on_fit_content = Some(Rc::new(f));
        self
    }

    /// Shares the active artboard index signal with the canvas (§1.10).
    pub fn with_active_artboard(mut self, active_artboard: Signal<usize>) -> Self {
        self.active_artboard = active_artboard;
        self
    }

    /// Cancels an active shortcut recording session.
    pub fn cancel_shortcut_recording(&self) {
        self.recording_shortcut.set(None);
    }

    /// Captures a pressed key + modifiers into the active shortcut recording
    /// target, if recording is active. Returns `true` when the key was claimed.
    pub fn commit_recorded_shortcut(&self, key: lumina::Key, mods: lumina::Modifiers) -> bool {
        let Some(target) = self.recording_shortcut.get_untracked() else {
            return false;
        };
        if key == lumina::Key::Escape && !mods.ctrl && !mods.alt && !mods.meta && !mods.shift {
            self.recording_shortcut.set(None);
            return true;
        }
        let screen_idx = self.active_screen.get_untracked();
        let target_clone = target.clone();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            match target_clone {
                ShortcutRecordTarget::ForEvent { event, node_id } => {
                    let sc = KeyboardShortcut::from_key_and_modifiers(key, mods, &event);
                    let display = sc.display_string();
                    if let Some(existing) = proj
                        .keyboard_shortcuts
                        .iter_mut()
                        .find(|s| s.event == event)
                    {
                        existing.key = sc.key;
                        existing.modifiers = sc.modifiers;
                    } else {
                        proj.keyboard_shortcuts.push(sc);
                    }
                    // §1.20 auto-shortcut hint: populate when tooltip exists with no shortcut yet.
                    if let Some(id) = node_id
                        && let Some(screen) = proj.screens.get_mut(screen_idx)
                        && let Some(node) = screen.root.find_node_mut(&id)
                        && let Some(ref mut tt) = node.tooltip
                        && tt.shortcut.is_none()
                    {
                        tt.shortcut = Some(display);
                    }
                }
                ShortcutRecordTarget::ReplaceIndex(idx) => {
                    if let Some(existing) = proj.keyboard_shortcuts.get_mut(idx) {
                        let sc =
                            KeyboardShortcut::from_key_and_modifiers(key, mods, &existing.event);
                        existing.key = sc.key;
                        existing.modifiers = sc.modifiers;
                    }
                }
            }
        });
        self.recording_shortcut.set(None);
        true
    }

    /// Shares the canvas's error-state preview signal so the Validation
    /// section's toggle drives design-time error styling on the canvas (§1.21).
    pub fn with_error_preview(mut self, error_preview_nodes: Signal<HashSet<String>>) -> Self {
        self.error_preview_nodes = error_preview_nodes;
        self
    }

    /// Shares the canvas's active node states map so the States section and
    /// canvas state switcher stay in lockstep (§1.16).
    pub fn with_active_states(mut self, active_states: Signal<BTreeMap<String, String>>) -> Self {
        self.active_states = active_states;
        self
    }

    /// Switches `owner_id` to `state_name` (`None` = Default) and updates
    /// selection to that state's root node (§1.16).
    pub fn select_node_state(&self, owner_id: &str, state_name: Option<&str>) {
        let target_sel = {
            let proj = self.project.get_untracked();
            let idx = self.active_screen.get_untracked();
            let Some(owner) = proj
                .screens
                .get(idx)
                .and_then(|s| s.root.find_node(owner_id))
            else {
                return;
            };
            match state_name {
                None => Some(owner.id.0.clone()),
                Some(name) => owner.states.get(name).map(|v| v.id.0.clone()),
            }
        };
        let Some(sel_id) = target_sel else {
            return;
        };
        self.active_states.update(|map| match state_name {
            None => {
                map.remove(owner_id);
            }
            Some(name) => {
                map.insert(owner_id.to_string(), name.to_string());
            }
        });
        self.selection.update(|s| {
            s.clear();
            s.insert(sel_id);
        });
    }

    /// Creates a new state on `owner_id` from a deep clone of its default subtree.
    pub fn add_node_state(&self, owner_id: &str, raw_name: &str) -> Result<(), String> {
        let name = raw_name.trim();
        validate_state_name(name).map_err(str::to_string)?;
        let new_variant = state_variant_name(name);

        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(owner) = proj
            .screens
            .get(idx)
            .and_then(|s| s.root.find_node(owner_id))
        else {
            return Err("Selected widget not found".to_string());
        };
        if owner.states.contains_key(name) {
            return Err(format!("State `{name}` already exists"));
        }
        if owner
            .states
            .keys()
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "Collides with existing enum variant `{new_variant}`"
            ));
        }

        let variant_subtree = owner.clone_as_state_variant();
        let variant_root_id = variant_subtree.id.0.clone();
        let owner_owned = owner_id.to_string();
        let name_owned = name.to_string();

        let committed = edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx)
                && let Some(target) = screen.root.find_node_mut(&owner_owned)
            {
                target.states.insert(name_owned, variant_subtree);
            }
        });
        if !committed {
            return Err("Could not add state".to_string());
        }
        self.active_states.update(|map| {
            map.insert(owner_id.to_string(), name.to_string());
        });
        self.selection.update(|s| {
            s.clear();
            s.insert(variant_root_id);
        });
        Ok(())
    }

    /// Removes `state_name` from `owner_id` immediately (caller checks confirmation first).
    pub fn remove_node_state(&self, owner_id: &str, state_name: &str) {
        let idx = self.active_screen.get_untracked();
        let owner_owned = owner_id.to_string();
        let name_owned = state_name.to_string();
        let was_active = self
            .active_states
            .get_untracked()
            .get(owner_id)
            .is_some_and(|s| s == state_name);

        let committed = edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx)
                && let Some(owner) = screen.root.find_node_mut(&owner_owned)
            {
                owner.states.remove(&name_owned);
            }
        });
        if !committed {
            return;
        }
        if was_active {
            self.active_states.update(|map| {
                map.remove(owner_id);
            });
            self.selection.update(|s| {
                s.clear();
                s.insert(owner_id.to_string());
            });
        }
    }

    /// Renames `old_name` to `raw_new_name` on `owner_id`.
    pub fn rename_node_state(
        &self,
        owner_id: &str,
        old_name: &str,
        raw_new_name: &str,
    ) -> Result<(), String> {
        let new_name = raw_new_name.trim();
        if new_name == old_name {
            return Ok(());
        }
        validate_state_name(new_name).map_err(str::to_string)?;
        let new_variant = state_variant_name(new_name);

        let proj = self.project.get_untracked();
        let idx = self.active_screen.get_untracked();
        let Some(owner) = proj
            .screens
            .get(idx)
            .and_then(|s| s.root.find_node(owner_id))
        else {
            return Err("Selected widget not found".to_string());
        };
        if !owner.states.contains_key(old_name) {
            return Err(format!("State `{old_name}` not found"));
        }
        if owner.states.contains_key(new_name) {
            return Err(format!("State `{new_name}` already exists"));
        }
        if owner
            .states
            .keys()
            .filter(|k| k.as_str() != old_name)
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "Collides with existing enum variant `{new_variant}`"
            ));
        }

        let owner_owned = owner_id.to_string();
        let old_owned = old_name.to_string();
        let new_owned = new_name.to_string();
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx)
                && let Some(owner) = screen.root.find_node_mut(&owner_owned)
                && let Some(subtree) = owner.states.remove(&old_owned)
            {
                owner.states.insert(new_owned, subtree);
            }
        });
        if !committed {
            return Err("Could not rename state".to_string());
        }
        self.active_states.update(|map| {
            if map.get(owner_id).is_some_and(|s| s == old_name) {
                map.insert(owner_id.to_string(), new_name.to_string());
            }
        });
        Ok(())
    }

    /// Registers a callback that opens the dedicated Materials view for the
    /// given material reference.
    pub fn with_edit_material(
        mut self,
        handler: impl Fn(&MaterialRef, usize, &str) + 'static,
    ) -> Self {
        self.on_edit_material = Some(Rc::new(handler));
        self
    }

    /// Builds the inspector panel view.
    pub fn build(&self) -> View {
        #[cfg(feature = "profiler")]
        let build_start = Instant::now();

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let small = theme.text_style(TextTier::Caption);

        let header = label("Inspector")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .build()
            .role(Role::Heading { level: 2 });
        let sel = self.selection.get();
        let proj = self.project.get();
        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let doc = &screen.root;
        let _ = self.assets_revision.get();
        let scope = self.active_breakpoint_scope.get();
        let _ = self.custom_widgets_revision.get();
        let edits = DocRef {
            project: self.project.clone(),
            active_screen: self.active_screen.clone(),
            undo: self.undo.clone(),
            toasts: self.toasts.clone(),
            assets: self.assets.clone(),
            assets_revision: self.assets_revision.clone(),
            project_file: self.project_file.clone(),
            on_open_icon_browser: self.on_open_icon_browser.clone(),
            style_scope: scope,
            custom_widgets: self.custom_widgets.clone(),
        };

        // No widget selected — inspect the active Screen (name, dimensions, presets, start flag).
        if sel.is_empty() {
            let ab_idx = self.active_artboard.get();
            let screen_prefix = format!("__screen_{idx}_");
            let screen_key = format!("{screen_prefix}ab_{ab_idx}__");
            {
                let mut cache = self.cache.borrow_mut();
                let same_screen = cache
                    .node_id
                    .as_deref()
                    .is_some_and(|prev| prev.starts_with(&screen_prefix));
                let changed = cache.node_id.as_deref() != Some(screen_key.as_str());
                cache.ensure_for(&screen_key);
                // Switching artboards on the same screen should keep the user's
                // scroll position instead of yanking back to the top.
                if changed && !same_screen {
                    self.scroll.scroll_signal().set(ScrollState::new());
                }
            }
            let screen_items = build_screen_inspector(
                self,
                &edits,
                &self.cache,
                idx,
                screen,
                &proj,
                &self.sec_artboard,
                &self.sec_artboards,
                &self.sec_breakpoints,
                &self.sec_presentation,
                &self.sec_navigation,
                &self.sec_toast_reactions,
                &self.sec_confirmation_guards,
                &self.sec_keyboard_shortcuts,
                &*theme,
            );
            return build_panel(header, screen_items, &self.scroll);
        }

        // Multi-selection — bulk wrap, visibility/lock, clear styles, delete
        if sel.len() > 1 {
            let multi_key = format!("__multi_{}__", sel.len());
            {
                let mut cache = self.cache.borrow_mut();
                let changed = cache.node_id.as_deref() != Some(multi_key.as_str());
                cache.ensure_for(&multi_key);
                if changed {
                    self.scroll.scroll_signal().set(ScrollState::new());
                }
            }
            let multi_items = build_multi_selection_inspector(
                &edits,
                &self.selection,
                doc,
                &sel,
                &self.sec_wrap_in,
                &self.sec_bulk_actions,
                &*theme,
            );
            return build_panel(header, multi_items, &self.scroll);
        }

        // Single selection
        let Some(id) = sel.iter().next() else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let Some(node) = doc.find_node(id) else {
            return build_panel(
                header,
                vec![
                    label("Widget not found.")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ],
                &self.scroll,
            );
        };

        // Ensure cache is for the current node; reset scroll and auto-expand
        // style subsections that have overrides when selection changes.
        #[cfg(feature = "profiler")]
        let cache_start = Instant::now();

        let state_root_owner = doc.find_state_root_owner(id);
        let enclosing_state = doc.find_state_owner(id);
        let states_owner: &WidgetNode = state_root_owner.map(|(owner, _)| owner).unwrap_or(node);
        let active_state_for_owner: Option<String> = state_root_owner
            .map(|(_, s)| s.to_string())
            .or_else(|| self.active_states.get().get(&states_owner.id.0).cloned());
        let nesting_depth = doc.state_nesting_depth(id);

        // When editing a non-default state variant, reflect it in the Inspector header (§1.16).
        let header = if let Some((_, state_name)) = enclosing_state {
            label(format!("Inspector \u{2014} {state_name} state"))
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build()
                .role(Role::Heading { level: 2 })
        } else {
            header
        };

        let scope_tag = match scope {
            None => "all",
            Some(ResponsiveSizeClass::Compact) => "compact",
            Some(ResponsiveSizeClass::Regular) => "regular",
            Some(ResponsiveSizeClass::Expanded) => "expanded",
        };
        let cache_key = format!("{id}::{scope_tag}");
        let inspected_style: NodeStyle = match scope {
            None => node.style.clone(),
            Some(class) => node
                .responsive_override(class)
                .map(|ov| ov.style.clone())
                .unwrap_or_default(),
        };

        {
            let mut cache = self.cache.borrow_mut();
            let node_changed = cache.node_id.as_deref() != Some(cache_key.as_str());
            let prev_base_id = cache
                .node_id
                .as_deref()
                .and_then(|k| k.split("::").next())
                .map(str::to_string);
            let same_node_scope_switch = prev_base_id.as_deref() == Some(id.as_str());
            cache.ensure_for(&cache_key);
            if node_changed && !same_node_scope_switch {
                self.scroll.scroll_signal().set(ScrollState::new());
                let mut extra = initial_expanded_style_sections(&inspected_style);
                if scope.is_some() {
                    extra.insert("Responsive Layout");
                }
                // Keep user-opened style sections open while auto-opening any
                // sections that carry overrides on the newly selected node.
                if !extra.is_empty() {
                    let mut next = self.expanded_style_sections.get_untracked();
                    next.extend(extra);
                    self.expanded_style_sections.set_quiet(next);
                }
                self.sec_repeater.set_quiet(node.repeater.is_some());
                self.sec_events.set_quiet(!node.events.is_empty());
                self.sec_tooltip.set_quiet(node.has_tooltip());
                self.sec_accessibility.set_quiet(node.has_accessibility());
                self.sec_validation.set_quiet(node.has_validation());
                self.sec_states.set_quiet(states_owner.has_states());
                self.adding_state.set_quiet(false);
                self.new_state_error.set_quiet(None);
                self.renaming_state.set_quiet(None);
                self.rename_state_error.set_quiet(None);
            } else if node_changed {
                let mut extra = initial_expanded_style_sections(&inspected_style);
                if scope.is_some() {
                    extra.insert("Responsive Layout");
                }
                if !extra.is_empty() {
                    self.expanded_style_sections.update(|set| set.extend(extra));
                }
            }
        }

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:cache_invalidation", cache_start.elapsed());

        let mut sections: Vec<View> = Vec::new();

        // When editing a descendant inside a non-default state variant, surface
        // which state is active with a one-click return to Default.
        if let Some((enc_owner, enc_state)) = enclosing_state
            && state_root_owner.is_none()
        {
            let enc_owner_id = enc_owner.id.0.clone();
            let enc_owner_name = enc_owner.display_name().to_string();
            let insp = self.clone();
            sections.push(
                hstack(vec![
                    widgets::icon(crate::icons::STATES_BADGE_ICON)
                        .size(12.0)
                        .color(tc.primary)
                        .build(),
                    label(format!("{enc_owner_name} \u{00B7} {enc_state}"))
                        .typography(small)
                        .color(tc.primary)
                        .weight(FontWeight::Medium)
                        .build(),
                    spacer().into(),
                    button("Default")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .theme(&*theme)
                        .build()
                        .on_click(move || insp.select_node_state(&enc_owner_id, None)),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(tc.primary.with_alpha(0.10))
                        .border(1.0, tc.primary.with_alpha(0.28))
                        .corner_radius(Radius::Md)
                }),
            );
        }

        // Identity section: widget type badge + name editor
        let identity = vstack(vec![
            label(node.widget.type_name())
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .weight(FontWeight::Bold)
                .build(),
            name_editor(
                &edits,
                &self.cache,
                id,
                node.name.as_deref().unwrap_or(""),
                &*theme,
            ),
        ])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));
        sections.push(identity);

        let mut primary_groups: Vec<View> = Vec::new();

        let enclosing_repeater = screen.root.ancestor_repeater(id);
        let binding_ctx = BindingCtx {
            repeater: enclosing_repeater,
            bindings: &node.bindings,
        };

        // Properties section
        #[cfg(feature = "profiler")]
        let props_start = Instant::now();

        let props =
            build_property_editors(&edits, &self.cache, id, &node.widget, &binding_ctx, &*theme);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:property_editors", props_start.elapsed());

        if !props.is_empty() {
            sections.push(divider().build());
            sections.push(section_disclosure(
                "Properties",
                &self.sec_properties,
                props,
                &*theme,
            ));
        }

        // Unified Style & Layout section — promoted right below Properties so
        // the highest-frequency visual/layout edits don't sit below empty
        // Repeater/Events/Tooltip sections.
        #[cfg(feature = "profiler")]
        let style_start = Instant::now();

        let expanded = self.expanded_style_sections.get();
        let active_ab_class = {
            let abs = proj.effective_artboards(idx);
            let ab_i = self.active_artboard.get().min(abs.len().saturating_sub(1));
            abs.get(ab_i)
                .map(|a| proj.breakpoints.classify(a.width))
                .unwrap_or(ResponsiveSizeClass::Regular)
        };
        sections.push(divider().build());
        sections.extend(build_responsive_scope_controls(
            &edits,
            &self.cache,
            node,
            &proj.breakpoints,
            scope,
            active_ab_class,
            &self.active_breakpoint_scope,
            &expanded,
            &self.expanded_style_sections,
            &*theme,
        ));

        let active_pole = self.preview_pole.get();
        let style_editors = build_style_editors(
            &edits,
            &self.cache,
            id,
            idx,
            &proj,
            active_pole,
            &node.widget,
            &inspected_style,
            &expanded,
            &self.expanded_style_sections,
            self.on_edit_material.as_ref(),
            &*theme,
        );
        sections.extend(style_editors);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:style_editors", style_start.elapsed());

        // Behavior & interactivity sections (collapsed by default unless configured)
        // Repeater section (containers only)
        if node.widget.is_container() {
            let rep_editors =
                build_repeater_editors(&edits, &self.cache, id, node.repeater.as_ref(), &*theme);
            primary_groups.push(section_disclosure(
                "Repeater",
                &self.sec_repeater,
                rep_editors,
                &*theme,
            ));
        }

        // Validation section (input widgets only — §1.21)
        if node.widget.supports_validation() {
            let val_editors = build_validation_editors(
                &edits,
                &self.cache,
                id,
                &node.widget,
                &node.validation,
                node.validation_trigger,
                &self.error_preview_nodes,
                &*theme,
            );
            primary_groups.push(section_disclosure(
                "Validation",
                &self.sec_validation,
                val_editors,
                &*theme,
            ));
        }

        // Tooltip section (any widget — §1.20)
        {
            let app_theme = resolve_project_theme(&proj);
            let auto_shortcut = proj.auto_shortcut_hint_for_node(node);
            let tt_editors = build_tooltip_editors(
                &edits,
                &self.cache,
                id,
                node.tooltip.as_ref(),
                auto_shortcut,
                &*theme,
                &*app_theme,
            );
            primary_groups.push(section_disclosure(
                "Tooltip",
                &self.sec_tooltip,
                tt_editors,
                &*theme,
            ));
        }

        // Accessibility section (Phase 4)
        {
            let auto_shortcut = proj.auto_shortcut_hint_for_node(node);
            let adj_label = proj.screens.get(idx).and_then(|screen| {
                screen.root.find_parent_of(id).and_then(|(parent, ci)| {
                    crate::a11y_audit::infer_adjacent_label(&parent.children, ci)
                })
            });
            let a11y_editors = build_accessibility_editors(
                &edits,
                &self.cache,
                id,
                node,
                auto_shortcut.as_deref(),
                adj_label.as_deref(),
                &*theme,
            );
            primary_groups.push(section_disclosure(
                "Accessibility",
                &self.sec_accessibility,
                a11y_editors,
                &*theme,
            ));
        }

        // Events section
        let avail_events = available_events(&node.widget);
        if !avail_events.is_empty() || !node.events.is_empty() {
            let screen_names: Vec<String> = proj.screens.iter().map(|s| s.name.clone()).collect();
            let app_theme = resolve_project_theme(&proj);
            let ev_editors = build_event_editors(
                self,
                &edits,
                &self.cache,
                id,
                &node.events,
                &node.widget,
                enclosing_repeater,
                &proj,
                &screen_names,
                idx,
                &*theme,
                &*app_theme,
            );
            let ev_title = if node.events.is_empty() {
                "Events".to_string()
            } else {
                format!("Events ({})", node.events.len())
            };
            primary_groups.push(section_disclosure(
                &ev_title,
                &self.sec_events,
                ev_editors,
                &*theme,
            ));
        }

        // States section (§1.16)
        {
            let states_editors = build_states_editors(
                self,
                states_owner,
                active_state_for_owner.as_deref(),
                state_root_owner.is_none() && nesting_depth >= 1,
                &*theme,
            );
            let title = if states_owner.has_states() {
                format!("States ({})", states_owner.states.len() + 1)
            } else {
                "States".to_string()
            };
            primary_groups.push(section_disclosure(
                &title,
                &self.sec_states,
                states_editors,
                &*theme,
            ));
        }

        if !primary_groups.is_empty() {
            sections.push(divider().build());
            sections.extend(primary_groups);
        }

        let result = build_panel(header, sections, &self.scroll);
        let result = self.attach_delete_state_modal(result);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:build", build_start.elapsed());

        result
    }

    /// Attaches the confirmation modal shown when removing a modified state variant (§1.16).
    fn attach_delete_state_modal(&self, view: View) -> View {
        let pending = self.pending_delete_state.clone();
        let visible = self.delete_state_modal_visible.clone();
        let insp = self.clone();
        view.modal(&self.delete_state_modal_visible, move || {
            let Some((owner_id, state_name)) = pending.get_untracked() else {
                return View::new();
            };
            let msg = format!(
                "State `{state_name}` has been modified from the default subtree. Remove it and discard its widgets?"
            );
            let insp_confirm = insp.clone();
            let pending_confirm = pending.clone();
            let vis_confirm = visible.clone();
            let owner_confirm = owner_id.clone();
            let state_confirm = state_name.clone();
            let pending_cancel = pending.clone();
            let vis_cancel = visible.clone();
            confirm_dialog("Remove State", &msg)
                .danger(true)
                .confirm_label("Remove")
                .on_confirm(move || {
                    insp_confirm.remove_node_state(&owner_confirm, &state_confirm);
                    pending_confirm.set(None);
                    vis_confirm.set(false);
                })
                .on_cancel(move || {
                    pending_cancel.set(None);
                    vis_cancel.set(false);
                })
                .build()
        })
    }
}

/// Wraps a top-level Inspector section in a standard collapsible `disclosure_group`.
fn section_disclosure(
    title: &str,
    open: &Signal<bool>,
    body_items: Vec<View>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    disclosure_group(title, open, move || {
        vstack(body_items)
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
    })
    .theme(theme)
    .build()
}

// =============================================================================
// Panel Helper
// =============================================================================

fn build_panel(header: View, items: Vec<View>, scroll: &ScrollController) -> View {
    let header = header.with_style(|s| {
        s.flex_shrink(0.0)
            .padding_edges(Space::Md, Space::Md, Space::Sm, Space::Md)
    });
    let content = vstack(items).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_edges(Space::Sm, Space::Md, Space::Lg, Space::Md)
    });
    let scrollable = scroll_view(content).controller(scroll).build();

    panel()
        .corner_radius(Radius::None)
        .padding(Space::Px(0.0))
        .gap(Space::Px(0.0))
        .build(vec![header, scrollable])
        .with_style(|s| s.width_percent(100.0).height_percent(100.0))
        .role(Role::Group)
        .label("Inspector")
}

// =============================================================================
// Screen Inspector (shown when no widget is selected)
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_screen_inspector(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    screen: &Screen,
    proj: &Project,
    sec_artboard: &Signal<bool>,
    sec_artboards: &Signal<bool>,
    sec_breakpoints: &Signal<bool>,
    sec_presentation: &Signal<bool>,
    sec_navigation: &Signal<bool>,
    sec_toast_reactions: &Signal<bool>,
    sec_confirmation_guards: &Signal<bool>,
    sec_keyboard_shortcuts: &Signal<bool>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let effective_abs = proj.effective_artboards(screen_idx);
    let multi_artboard = !proj.artboards.is_empty();
    let active_ab_idx = inspector
        .active_artboard
        .get()
        .min(effective_abs.len().saturating_sub(1));
    let active_ab = effective_abs
        .get(active_ab_idx)
        .cloned()
        .unwrap_or_else(|| Artboard::new(&screen.name, screen.width, screen.height));
    let active_class = proj.breakpoints.classify(active_ab.width);

    // Header row: "Screen" + optional Start badge
    let mut header_children = vec![
        label("Screen")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .weight(FontWeight::Bold)
            .build(),
    ];
    if screen.is_start {
        header_children.push(
            View::new()
                .style(
                    Style::new()
                        .padding_left(Space::Px(6.0))
                        .padding_right(Space::Px(6.0))
                        .padding_top(Space::Px(1.0))
                        .padding_bottom(Space::Px(1.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(tc.primary.with_alpha(0.18)),
                )
                .child(
                    label("Start")
                        .font_size((small.size - 1.0).max(9.0))
                        .color(tc.primary)
                        .build(),
                ),
        );
    }
    if let Some(badge) = screen.presentation.short_badge() {
        header_children.push(
            View::new()
                .style(
                    Style::new()
                        .padding_left(Space::Px(6.0))
                        .padding_right(Space::Px(6.0))
                        .padding_top(Space::Px(1.0))
                        .padding_bottom(Space::Px(1.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(tc.secondary.with_alpha(0.18)),
                )
                .child(
                    label(badge)
                        .font_size((small.size - 1.0).max(9.0))
                        .color(tc.secondary)
                        .build(),
                ),
        );
    }
    let title_row = hstack(header_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.align(LuminaAlignItems::Center));

    // Screen Name (commits on Enter or blur so navigation references update atomically)
    let name_state = cache
        .borrow_mut()
        .text_state("__screen_name__", &screen.name);
    let commit_name = {
        let doc = doc.clone();
        let state = name_state.clone();
        move || {
            let trimmed = state.get_untracked().trim().to_string();
            let (old_name, taken) = {
                let proj = doc.project.get_untracked();
                let old = proj.screens.get(screen_idx).map(|s| s.name.clone());
                let dup = proj
                    .screens
                    .iter()
                    .enumerate()
                    .any(|(i, s)| i != screen_idx && s.name == trimmed);
                (old, dup)
            };
            let Some(old_name) = old_name else { return };
            if trimmed.is_empty() {
                state.set(&old_name);
                doc.toasts.show(
                    widgets::toast("Screen name cannot be empty.")
                        .variant(widgets::ToastVariant::Warning),
                    std::time::Duration::from_secs(3),
                );
                return;
            }
            if old_name == trimmed {
                return;
            }
            if taken {
                state.set(&old_name);
                doc.toasts.show(
                    widgets::toast(format!("A screen named \"{trimmed}\" already exists."))
                        .variant(widgets::ToastVariant::Warning),
                    std::time::Duration::from_secs(3),
                );
                return;
            }
            doc.update_project(move |proj| {
                proj.rename_screen(&old_name, &trimmed);
            });
        }
    };
    let name_field = vstack(vec![
        label("Name")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        text_input(&name_state)
            .size(ControlSize::Small)
            .placeholder("Screen name")
            .on_submit({
                let commit = commit_name.clone();
                move |_: &str| commit()
            })
            .on_blur(commit_name)
            .build(),
    ])
    .gap(Space::Xs)
    .build();

    // Active SizeClass badge row inside Artboard section
    let class_color = match active_class {
        ResponsiveSizeClass::Compact => tc.warning,
        ResponsiveSizeClass::Regular => tc.primary,
        ResponsiveSizeClass::Expanded => tc.secondary,
    };
    let size_class_row = hstack(vec![
        label("Size Class")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        View::new()
            .style(
                Style::new()
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .corner_radius(Radius::Px(4.0))
                    .background(class_color.with_alpha(0.16)),
            )
            .child(
                label(format!(
                    "{} ({})",
                    active_class.label(),
                    proj.breakpoints.range_label(active_class)
                ))
                .font_size((small.size - 1.0).max(9.0))
                .color(class_color)
                .weight(FontWeight::SemiBold)
                .build(),
            ),
    ])
    .align(LuminaAlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    // Side-by-side Width & Height inputs (targets active artboard; mirrors artboard 0 / single mode onto screen)
    let w_num = cache
        .borrow_mut()
        .number_state("__screen_width__", active_ab.width);
    let h_num = cache
        .borrow_mut()
        .number_state("__screen_height__", active_ab.height);

    let width_col = vstack(vec![
        label("Width")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&w_num)
            .size(ControlSize::Small)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.width = val;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.width = val;
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.width = val;
                            }
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let height_col = vstack(vec![
        label("Height")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&h_num)
            .size(ControlSize::Small)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.height = val;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.height = val;
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.height = val;
                            }
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let dims_row = hstack(vec![width_col, height_col])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Quick Size presets (Desktop / Wide / Mobile) as a real segmented control
    let quick_preset_names: Vec<&str> = QUICK_SCREEN_PRESETS.iter().map(|p| p.name).collect();
    let active_quick_preset = QUICK_SCREEN_PRESETS.iter().position(|preset| {
        (active_ab.width - preset.width).abs() < 1.0
            && (active_ab.height - preset.height).abs() < 1.0
    });
    let quick_presets_control =
        widgets::segmented_control_controlled(&quick_preset_names, active_quick_preset, {
            let doc = doc.clone();
            let on_fit = inspector.on_fit_canvas.clone();
            move |preset_idx: usize| {
                let Some(preset) = QUICK_SCREEN_PRESETS.get(preset_idx) else {
                    return;
                };
                let pw = preset.width;
                let ph = preset.height;
                let preset_name = preset.name;
                let needs_resize = {
                    let proj = doc.project.get_untracked();
                    if proj.artboards.is_empty() {
                        proj.screens.get(screen_idx).is_some_and(|s| {
                            (s.width - pw).abs() > f32::EPSILON
                                || (s.height - ph).abs() > f32::EPSILON
                        })
                    } else {
                        proj.artboards.get(active_ab_idx).is_some_and(|a| {
                            (a.width - pw).abs() > f32::EPSILON
                                || (a.height - ph).abs() > f32::EPSILON
                        })
                    }
                };
                if needs_resize {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.width = pw;
                                s.height = ph;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.width = pw;
                                a.height = ph;
                                a.name = preset_name.to_string();
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.width = pw;
                                s.height = ph;
                            }
                        }
                    });
                }
                if let Some(fit) = &on_fit {
                    fit();
                }
            }
        })
        .key("inspector-quick-presets")
        .label("Quick artboard size presets")
        .size(ControlSize::Small)
        .full_width(true)
        .theme(theme)
        .build();

    // Categorized Device Preset picker (Phone / Tablet / Desktop + Custom presets)
    let mut device_opts: Vec<SelectOption> = Vec::new();
    let mut matched_idx: usize = 0;
    device_opts.push(select_option("Custom dimensions"));
    for category in DeviceCategory::BUILTIN {
        for preset in DEVICE_PRESETS.iter().filter(|p| p.category == category) {
            let opt_idx = device_opts.len();
            if (active_ab.width - preset.width).abs() < 1.0
                && (active_ab.height - preset.height).abs() < 1.0
            {
                matched_idx = opt_idx;
            }
            let lbl = format!(
                "{}: {} ({}\u{00D7}{})",
                category.label(),
                preset.name,
                preset.width as i32,
                preset.height as i32
            );
            let pw = preset.width;
            let ph = preset.height;
            let pname = preset.name;
            let is_phone = preset.category == DeviceCategory::Phone;
            let doc_c = doc.clone();
            let on_fit = inspector.on_fit_canvas.clone();
            device_opts.push(select_option(lbl).on_select(move || {
                doc_c.update_project(move |proj| {
                    if proj.artboards.is_empty() {
                        if let Some(s) = proj.screens.get_mut(screen_idx) {
                            s.width = pw;
                            s.height = ph;
                        }
                    } else {
                        if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                            a.width = pw;
                            a.height = ph;
                            a.name = pname.to_string();
                            a.show_bezel = is_phone;
                        }
                        if active_ab_idx == 0
                            && let Some(s) = proj.screens.get_mut(screen_idx)
                        {
                            s.width = pw;
                            s.height = ph;
                        }
                    }
                });
                if let Some(fit) = &on_fit {
                    fit();
                }
            }));
        }
    }
    for cp in &proj.custom_presets {
        let opt_idx = device_opts.len();
        if (active_ab.width - cp.width).abs() < 1.0 && (active_ab.height - cp.height).abs() < 1.0 {
            matched_idx = opt_idx;
        }
        let lbl = format!(
            "Custom: {} ({}\u{00D7}{})",
            cp.name, cp.width as i32, cp.height as i32
        );
        let pw = cp.width;
        let ph = cp.height;
        let pname = cp.name.clone();
        let doc_c = doc.clone();
        let on_fit = inspector.on_fit_canvas.clone();
        device_opts.push(select_option(lbl).on_select(move || {
            let pname = pname.clone();
            doc_c.update_project(move |proj| {
                if proj.artboards.is_empty() {
                    if let Some(s) = proj.screens.get_mut(screen_idx) {
                        s.width = pw;
                        s.height = ph;
                    }
                } else {
                    if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                        a.width = pw;
                        a.height = ph;
                        a.name = pname;
                    }
                    if active_ab_idx == 0
                        && let Some(s) = proj.screens.get_mut(screen_idx)
                    {
                        s.width = pw;
                        s.height = ph;
                    }
                }
            });
            if let Some(fit) = &on_fit {
                fit();
            }
        }));
    }
    let dev_sig = cache
        .borrow_mut()
        .enum_signal("__device_preset_select__", matched_idx);
    let dev_open = cache
        .borrow_mut()
        .bool_signal("__device_preset_open__", false);
    let device_picker = vstack(vec![
        label("Device Preset")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        select_items(&device_opts, &dev_sig, &dev_open)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build();

    // Orientation flip & Fit to Content action row
    let orient_label = if active_ab.is_landscape() {
        "Portrait"
    } else {
        "Landscape"
    };
    let mut artboard_actions = vec![
        widgets::button(format!("Flip \u{21C4} {orient_label}"))
            .key("inspector-flip-orientation")
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))
            .on_click_event({
                let doc = doc.clone();
                let on_fit = inspector.on_fit_canvas.clone();
                move |_| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                std::mem::swap(&mut s.width, &mut s.height);
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.flip_orientation();
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                std::mem::swap(&mut s.width, &mut s.height);
                            }
                        }
                    });
                    if let Some(fit) = &on_fit {
                        fit();
                    }
                    EventResult::Consume
                }
            }),
    ];
    if let Some(on_fit_content) = inspector.on_fit_content.clone() {
        artboard_actions.push(
            widgets::button("Fit Content")
                .key("inspector-fit-content")
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click_event(move |_| {
                    on_fit_content();
                    EventResult::Consume
                }),
        );
    }
    let actions_row = hstack(artboard_actions)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Device bezel chrome toggle
    let show_bezel = active_ab.show_bezel;
    let bezel_sig = cache
        .borrow_mut()
        .bool_signal("__screen_bezel__", show_bezel);
    let bezel_toggle = widgets::toggle(&bezel_sig, "Device bezel frame")
        .theme(theme)
        .on_change({
            let doc = doc.clone();
            move |next: bool| {
                doc.update_project(move |proj| {
                    proj.materialize_artboards(screen_idx);
                    if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                        a.show_bezel = next;
                    }
                });
            }
        })
        .build();

    // Save current dimensions as a project custom preset
    let cp_name_state = cache
        .borrow_mut()
        .draft_text_state("__custom_preset_name__", "");
    let save_custom_preset = {
        let doc = doc.clone();
        let cp_state = cp_name_state.clone();
        let cw = active_ab.width;
        let ch = active_ab.height;
        move || {
            let trimmed = cp_state.get_untracked().trim().to_string();
            let name = if trimmed.is_empty() {
                format!("{}\u{00D7}{}", cw.round() as i32, ch.round() as i32)
            } else {
                trimmed
            };
            cp_state.set("");
            doc.update_project(move |proj| {
                proj.custom_presets.retain(|p| p.name != name);
                proj.custom_presets.push(CustomPreset {
                    name,
                    width: cw,
                    height: ch,
                });
            });
        }
    };
    let save_custom_row = hstack(vec![
        text_input(&cp_name_state)
            .size(ControlSize::Small)
            .placeholder("Save preset name\u{2026}")
            .on_submit({
                let save = save_custom_preset.clone();
                move |_: &str| save()
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        widgets::button("Save")
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .on_click_event({
                let save = save_custom_preset;
                move |_| {
                    save();
                    EventResult::Consume
                }
            }),
    ])
    .gap(Space::Xs)
    .align(LuminaAlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let quick_presets_group = vstack(vec![
        label("Presets")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        quick_presets_control,
    ])
    .gap(Space::Xs)
    .build();

    let mut artboard_items = vec![
        size_class_row,
        dims_row,
        quick_presets_group,
        device_picker,
        save_custom_row,
        actions_row,
        bezel_toggle,
    ];
    let target_w = screen.width;
    let target_h = screen.height;
    let other_screens_differ = !multi_artboard
        && proj.screens.iter().enumerate().any(|(i, s)| {
            i != screen_idx
                && ((s.width - target_w).abs() >= 1.0 || (s.height - target_h).abs() >= 1.0)
        });
    if other_screens_differ {
        artboard_items.push(
            widgets::button("Apply size to all screens")
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .key("inspector-apply-size-all-screens")
                .with_style(|s| s.width_percent(100.0))
                .on_click_event({
                    let doc = doc.clone();
                    move |_| {
                        doc.update_project(move |proj| {
                            for s in &mut proj.screens {
                                s.width = target_w;
                                s.height = target_h;
                            }
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    // Start screen toggle (screen-level identity property; disabled for overlays)
    let is_start = screen.is_start;
    let is_overlay = screen.is_overlay();
    let start_sig = cache
        .borrow_mut()
        .bool_signal("__screen_is_start__", is_start);
    let start_toggle = widgets::toggle(&start_sig, "Start screen")
        .theme(theme)
        .disabled(is_overlay)
        .on_change({
            let doc = doc.clone();
            let sig = start_sig.clone();
            move |checked: bool| {
                if checked && !is_start && !is_overlay {
                    doc.update_project(move |proj| {
                        for (i, s) in proj.screens.iter_mut().enumerate() {
                            s.is_start = i == screen_idx;
                        }
                    });
                } else if !checked && is_start {
                    // A project always needs a start screen; keep active until another screen is promoted.
                    sig.set(true);
                }
            }
        })
        .build();

    // Multi-Artboards manager section (§1.10)
    let artboards_items = build_artboards_manager_section(
        inspector,
        doc,
        cache,
        screen_idx,
        proj,
        &effective_abs,
        active_ab_idx,
        theme,
    );
    let artboards_title = if effective_abs.len() > 1 {
        format!("Responsive Artboards ({})", effective_abs.len())
    } else {
        "Responsive Artboards".to_string()
    };

    // Project Responsive Breakpoints + Min Window Size section (§1.10)
    let breakpoints_items = build_breakpoints_section(doc, cache, proj, theme);
    let breakpoints_title = if proj.breakpoints.is_default() {
        "Breakpoints".to_string()
    } else {
        format!(
            "Breakpoints ({}/{})",
            proj.breakpoints.compact.round() as i32,
            proj.breakpoints.expanded.round() as i32
        )
    };

    let presentation_items =
        build_presentation_section(doc, cache, screen_idx, screen, proj, theme);

    let identity = vstack(vec![title_row, name_field, start_toggle])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Project-wide default screen transition + connection counts
    let def_tr_sig = cache.borrow_mut().enum_signal(
        "__project_default_transition__",
        proj.default_transition.index(),
    );
    let def_tr_open = cache
        .borrow_mut()
        .bool_signal("__project_default_transition_open__", false);
    let def_tr_options: Vec<SelectOption> = NavTransitionKind::ALL
        .iter()
        .copied()
        .map(|kind| {
            let doc = doc.clone();
            select_option(kind.label()).on_select(move || {
                doc.update_project(move |p| {
                    p.default_transition = kind;
                });
            })
        })
        .collect();
    let default_transition_field = vstack(vec![
        label("Default Transition")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        select_items(&def_tr_options, &def_tr_sig, &def_tr_open)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build();

    let edges = proj.nav_edges();
    let outgoing = edges
        .iter()
        .filter(|e| e.source_screen_idx == screen_idx)
        .count();
    let incoming = edges
        .iter()
        .filter(|e| e.target_screen_idx == Some(screen_idx))
        .count();
    let links_summary = label(format!("{outgoing} outgoing \u{00B7} {incoming} incoming"))
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let hint = label("Select a widget on the canvas or Layers panel to edit its properties.")
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let toast_title = if proj.toast_reactions.is_empty() {
        "Toast Reactions".to_string()
    } else {
        format!("Toast Reactions ({})", proj.toast_reactions.len())
    };
    let guard_title = if proj.confirmation_guards.is_empty() {
        "Confirmation Guards".to_string()
    } else {
        format!("Confirmation Guards ({})", proj.confirmation_guards.len())
    };
    let shortcut_title = if proj.keyboard_shortcuts.is_empty() {
        "Keyboard Shortcuts".to_string()
    } else {
        format!("Keyboard Shortcuts ({})", proj.keyboard_shortcuts.len())
    };

    let app_theme = resolve_project_theme(proj);
    let toast_items = build_project_toast_list(doc, cache, proj, theme, &*app_theme);
    let guard_items = build_project_guard_list(doc, cache, proj, theme, &*app_theme);
    let shortcut_items = build_project_shortcut_list(inspector, doc, cache, proj, theme);

    let project_heading = label("PROJECT")
        .typography(small)
        .color(tc.text_tertiary)
        .weight(FontWeight::SemiBold)
        .build()
        .role(Role::Heading { level: 3 })
        .with_style(|s| s.padding_top(Space::Xs));

    vec![
        identity,
        divider().build(),
        section_disclosure("Artboard", sec_artboard, artboard_items, theme),
        section_disclosure("Presentation", sec_presentation, presentation_items, theme),
        divider().build(),
        project_heading,
        section_disclosure(&artboards_title, sec_artboards, artboards_items, theme),
        section_disclosure(
            &breakpoints_title,
            sec_breakpoints,
            breakpoints_items,
            theme,
        ),
        section_disclosure(
            "Navigation",
            sec_navigation,
            vec![default_transition_field, links_summary],
            theme,
        ),
        section_disclosure(&toast_title, sec_toast_reactions, toast_items, theme),
        section_disclosure(&guard_title, sec_confirmation_guards, guard_items, theme),
        section_disclosure(
            &shortcut_title,
            sec_keyboard_shortcuts,
            shortcut_items,
            theme,
        ),
        divider().build(),
        hint,
    ]
}

/// Multi-artboard management section: list side-by-side artboards, focus, add from presets,
/// duplicate, remove, configure gap, and reset auto-arrangement (§1.10).
#[allow(clippy::too_many_arguments)]
fn build_artboards_manager_section(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    proj: &Project,
    effective_abs: &[Artboard],
    active_ab_idx: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    let mut items: Vec<View> = Vec::new();

    for (i, ab) in effective_abs.iter().enumerate() {
        let is_active = i == active_ab_idx;
        let cls = proj.breakpoints.classify(ab.width);
        let row_bg = if is_active {
            tc.primary.with_alpha(0.14)
        } else {
            Color::TRANSPARENT
        };
        let active_sig = inspector.active_artboard.clone();
        let mut row_children = vec![
            label(format!(
                "{} \u{00B7} {}\u{00D7}{} \u{00B7} {}",
                ab.name,
                ab.width.round() as i32,
                ab.height.round() as i32,
                cls.label()
            ))
            .typography(small)
            .color(if is_active { tc.primary } else { tc.text })
            .weight(if is_active {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            widgets::button("Dup")
                .variant(widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
                    move |_| {
                        doc.update_project(move |proj| {
                            proj.materialize_artboards(screen_idx);
                            if let Some(src) = proj.artboards.get(i).cloned() {
                                let mut copy = Artboard::new(
                                    format!("{} Copy", src.name),
                                    src.width,
                                    src.height,
                                );
                                copy.show_bezel = src.show_bezel;
                                proj.artboards.push(copy);
                            }
                        });
                        let new_len = doc.project.get_untracked().artboards.len();
                        active_sig.set(new_len.saturating_sub(1));
                        if let Some(fit) = &on_fit {
                            fit();
                        }
                        EventResult::Consume
                    }
                }),
        ];
        if effective_abs.len() > 1 {
            row_children.push(
                close_icon_btn(format!("Remove artboard {}", ab.name), theme).on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
                    move |_| {
                        doc.update_project(move |proj| {
                            if i < proj.artboards.len() && proj.artboards.len() > 1 {
                                proj.artboards.remove(i);
                                if proj.artboards.len() == 1
                                    && let Some(only) = proj.artboards.first()
                                    && let Some(s) = proj.screens.get_mut(screen_idx)
                                {
                                    s.width = only.width;
                                    s.height = only.height;
                                }
                            }
                        });
                        let remaining = doc
                            .project
                            .get_untracked()
                            .effective_artboards(screen_idx)
                            .len();
                        if active_sig.get_untracked() >= remaining {
                            active_sig.set(remaining.saturating_sub(1));
                        }
                        if let Some(fit) = &on_fit {
                            fit();
                        }
                        EventResult::Consume
                    }
                }),
            );
        }

        items.push(
            hstack(row_children)
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(3.0), Space::Px(6.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(row_bg)
                        .cursor(CursorStyle::Pointer)
                })
                .on_click_event(move |_| {
                    active_sig.set(i);
                    EventResult::Consume
                }),
        );
    }

    // Quick "+ Add Artboard" buttons for side-by-side responsive comparison
    let add_presets: &[(&str, f32, f32, bool)] = &[
        ("+ Mobile", 390.0, 844.0, true),
        ("+ Tablet", 820.0, 1180.0, false),
        ("+ Wide", 1280.0, 800.0, false),
    ];
    let add_buttons: Vec<View> = add_presets
        .iter()
        .map(|&(btn_lbl, pw, ph, bezel)| {
            let ab_name = btn_lbl.trim_start_matches("+ ").to_string();
            widgets::button(btn_lbl)
                .key(format!(
                    "inspector-add-artboard-{}",
                    ab_name.to_ascii_lowercase()
                ))
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
                    move |_| {
                        let name = ab_name.clone();
                        doc.update_project(move |proj| {
                            proj.materialize_artboards(screen_idx);
                            let mut ab = Artboard::new(name, pw, ph);
                            ab.show_bezel = bezel;
                            proj.artboards.push(ab);
                        });
                        let new_len = doc.project.get_untracked().artboards.len();
                        active_sig.set(new_len.saturating_sub(1));
                        if let Some(fit) = &on_fit {
                            fit();
                        }
                        EventResult::Consume
                    }
                })
        })
        .collect();
    items.push(
        hstack(add_buttons)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    );

    if effective_abs.len() > 1 {
        let gap_num = cache
            .borrow_mut()
            .number_state("__artboard_gap__", proj.artboard_gap);
        let any_manual_pos = proj.artboards.iter().any(|a| a.position.is_some());
        let mut layout_row = vec![
            label("Gap")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&gap_num)
                .range(0.0, 500.0)
                .step(8.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            p.artboard_gap = val.clamp(0.0, 500.0);
                        });
                    }
                })
                .build()
                .with_style(|s| s.width(72.0)),
            spacer().into(),
        ];
        if any_manual_pos {
            layout_row.push(
                widgets::button("Auto-Arrange")
                    .variant(widgets::ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click_event({
                        let doc = doc.clone();
                        let on_fit = inspector.on_fit_canvas.clone();
                        move |_| {
                            doc.update_project(|p| {
                                for a in &mut p.artboards {
                                    a.position = None;
                                }
                                if p.artboard_gap < 0.0 {
                                    p.artboard_gap = DEFAULT_ARTBOARD_GAP;
                                }
                            });
                            if let Some(fit) = &on_fit {
                                fit();
                            }
                            EventResult::Consume
                        }
                    }),
            );
        }
        items.push(
            hstack(layout_row)
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    items
}

/// Project-level responsive breakpoints (`compact`, `expanded`) and optional
/// exported minimum window size section (§1.10).
fn build_breakpoints_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let bp = proj.breakpoints;
    let compact_num = cache
        .borrow_mut()
        .number_state("__bp_compact__", bp.compact);
    let expanded_num = cache
        .borrow_mut()
        .number_state("__bp_expanded__", bp.expanded);

    let compact_col = vstack(vec![
        label("Compact <")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&compact_num)
            .range(100.0, (bp.expanded - 1.0).max(100.0))
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |p| {
                        let clamped = val.clamp(100.0, (p.breakpoints.expanded - 1.0).max(100.0));
                        p.breakpoints.compact = clamped;
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let expanded_col = vstack(vec![
        label("Expanded \u{2265}")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&expanded_num)
            .range(bp.compact + 1.0, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |p| {
                        let clamped = val.clamp(p.breakpoints.compact + 1.0, SCREEN_SIZE.max);
                        p.breakpoints.expanded = clamped;
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let mut items = vec![
        hstack(vec![compact_col, expanded_col])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        label(format!(
            "Compact {} \u{00B7} Regular {} \u{00B7} Expanded {}",
            bp.range_label(ResponsiveSizeClass::Compact),
            bp.range_label(ResponsiveSizeClass::Regular),
            bp.range_label(ResponsiveSizeClass::Expanded),
        ))
        .typography(small)
        .color(tc.text_secondary)
        .build(),
    ];

    if !bp.is_default() {
        items.push(
            widgets::button("Reset to Defaults (600 / 1024)")
                .variant(widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    move |_| {
                        doc.update_project(|p| {
                            p.breakpoints = ProjectBreakpoints::default();
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    // Optional exported minimum window size (.min_size(w, h))
    let has_min = proj.min_window_size.is_some();
    items.push(
        widgets::checkbox(has_min, "Export min window size")
            .build()
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    doc.update_project(move |p| {
                        if has_min {
                            p.min_window_size = None;
                        } else {
                            p.min_window_size = Some([320.0, 480.0]);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if let Some([mw, mh]) = proj.min_window_size {
        let mw_num = cache.borrow_mut().number_state("__min_win_w__", mw);
        let mh_num = cache.borrow_mut().number_state("__min_win_h__", mh);
        let mw_col = vstack(vec![
            label("Min W")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&mw_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            if let Some([_, h]) = p.min_window_size {
                                p.min_window_size = Some([val, h]);
                            }
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let mh_col = vstack(vec![
            label("Min H")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&mh_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            if let Some([w, _]) = p.min_window_size {
                                p.min_window_size = Some([w, val]);
                            }
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        items.push(
            hstack(vec![mw_col, mh_col])
                .gap(Space::Sm)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    items
}

/// Unified `STYLE & LAYOUT` header + segmented breakpoint scope bar (`All` |
/// `Compact` | `Regular` | `Expanded`) + collapsible `Responsive Layout`
/// subsection for per-size-class visibility/direction/gap/split overrides (§1.10).
#[allow(clippy::too_many_arguments)]
fn build_responsive_scope_controls(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node: &WidgetNode,
    breakpoints: &ProjectBreakpoints,
    active_scope: Option<ResponsiveSizeClass>,
    active_artboard_class: ResponsiveSizeClass,
    scope_sig: &Signal<Option<ResponsiveSizeClass>>,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    let node_id = node.id.0.clone();

    let scope_options: &[(Option<ResponsiveSizeClass>, &str)] = &[
        (None, "All"),
        (Some(ResponsiveSizeClass::Compact), "Compact"),
        (Some(ResponsiveSizeClass::Regular), "Regular"),
        (Some(ResponsiveSizeClass::Expanded), "Expanded"),
    ];

    let scope_labels: Vec<String> = scope_options
        .iter()
        .map(|&(opt, lbl)| {
            if opt.is_some_and(|c| node.has_override_for(c)) {
                format!("{lbl} \u{2022}")
            } else {
                lbl.to_string()
            }
        })
        .collect();
    let active_scope_idx = scope_options
        .iter()
        .position(|&(opt, _)| opt == active_scope)
        .unwrap_or(0);

    // Single unified heading row: "STYLE & LAYOUT" + right-aligned context & Clear action
    let mut heading_row = vec![
        label("STYLE & LAYOUT")
            .typography(small)
            .color(if active_scope.is_some() {
                tc.primary
            } else {
                tc.text_secondary
            })
            .weight(FontWeight::SemiBold)
            .build()
            .role(Role::Heading { level: 3 }),
        spacer().into(),
    ];
    match active_scope {
        None => {
            heading_row.push(
                label(format!("Canvas: {}", active_artboard_class.label()))
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }
        Some(class) => {
            heading_row.push(
                label(breakpoints.range_label(class))
                    .typography(small)
                    .color(tc.primary)
                    .build(),
            );
            if node.has_override_for(class) {
                let doc_c = doc.clone();
                let id = node_id.clone();
                heading_row.push(
                    widgets::button("Clear")
                        .key("inspector-bp-clear-override")
                        .variant(widgets::ButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .build()
                        .on_click_event(move |_| {
                            doc_c.update_node(&id, move |n| n.clear_responsive_override(class));
                            EventResult::Consume
                        }),
                );
            }
        }
    }

    let segmented_bar =
        widgets::segmented_control_controlled(&scope_labels, Some(active_scope_idx), {
            let sig = scope_sig.clone();
            move |idx: usize| {
                if let Some(&(opt, _)) = scope_options.get(idx) {
                    sig.set(opt);
                }
            }
        })
        .key("inspector-bp-scope")
        .label("Responsive breakpoint scope")
        .size(ControlSize::Small)
        .full_width(true)
        .theme(theme)
        .build();

    let mut out = vec![
        hstack(heading_row)
            .gap(Space::Xs)
            .align(LuminaAlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0).padding_left(Space::Xs)),
        segmented_bar,
    ];

    let Some(class) = active_scope else {
        return out;
    };

    let ov = node.responsive_override(class);
    let layout_ov_count = ov.map_or(0, |o| {
        usize::from(o.hidden.is_some())
            + usize::from(o.direction.is_some())
            + usize::from(o.gap.is_some())
            + usize::from(o.split_ratio.is_some())
    });

    out.push(collapsible_style_section(
        "Responsive Layout",
        layout_ov_count,
        expanded.contains("Responsive Layout"),
        expanded_signal,
        theme,
        || {
            let mut body = Vec::new();

            // Visibility override at `class`: Inherit / Show / Hide
            let vis_ov = ov.and_then(|o| o.hidden);
            let vis_idx = match vis_ov {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            };
            let vis_seg = widgets::segmented_control_controlled(
                &["Inherit", "Show", "Hide"],
                Some(vis_idx),
                {
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    move |idx: usize| {
                        let val = match idx {
                            1 => Some(false),
                            2 => Some(true),
                            _ => None,
                        };
                        doc_c.update_node(&id, move |n| {
                            n.edit_responsive_override(class, |o| o.hidden = val);
                        });
                    }
                },
            )
            .key("inspector-bp-vis")
            .label("Responsive visibility override")
            .size(ControlSize::Small)
            .theme(theme)
            .build();
            body.push(
                hstack(vec![
                    label("Visibility")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    vis_seg,
                ])
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
            );

            // Layout axis override (VStack ↔ HStack, SplitView / Divider orientation)
            if node.supports_direction_override() {
                let dir_ov = ov.and_then(|o| o.direction);
                let dir_idx = match dir_ov {
                    None => 0,
                    Some(StackDirection::Vertical) => 1,
                    Some(StackDirection::Horizontal) => 2,
                };
                let dir_seg = widgets::segmented_control_controlled(
                    &["Inherit", "Vertical", "Horizontal"],
                    Some(dir_idx),
                    {
                        let doc_c = doc.clone();
                        let id = node_id.clone();
                        move |idx: usize| {
                            let val = match idx {
                                1 => Some(StackDirection::Vertical),
                                2 => Some(StackDirection::Horizontal),
                                _ => None,
                            };
                            doc_c.update_node(&id, move |n| {
                                n.edit_responsive_override(class, |o| o.direction = val);
                            });
                        }
                    },
                )
                .key("inspector-bp-dir")
                .label("Responsive direction override")
                .size(ControlSize::Small)
                .theme(theme)
                .build();
                body.push(
                    hstack(vec![
                        label("Direction")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        spacer().into(),
                        dir_seg,
                    ])
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                );
            }

            // Stack gap override (VStack / HStack)
            if node.supports_gap_override() {
                let gap_ov = ov.and_then(|o| o.gap);
                let eff_gap = node.effective_gap(class).unwrap_or(8.0);
                let gap_num = cache.borrow_mut().number_state("__bp_gap__", eff_gap);
                let mut gap_row = vec![
                    label("Gap")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    widgets::number_input(&gap_num)
                        .size(ControlSize::Small)
                        .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                        .step(2.0)
                        .on_change({
                            let doc_c = doc.clone();
                            let id = node_id.clone();
                            move |val: f32| {
                                doc_c.update_node(&id, move |n| {
                                    n.edit_responsive_override(class, |o| {
                                        o.gap = Some(val.max(0.0))
                                    });
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width(76.0)),
                ];
                if gap_ov.is_some() {
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    gap_row.push(
                        close_icon_btn("Clear responsive gap", theme).on_click_event(move |_| {
                            doc_c.update_node(&id, move |n| {
                                n.edit_responsive_override(class, |o| o.gap = None);
                            });
                            EventResult::Consume
                        }),
                    );
                }
                body.push(
                    hstack(gap_row)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            // SplitView ratio override
            if node.supports_split_ratio_override() {
                let ratio_ov = ov.and_then(|o| o.split_ratio);
                let eff_ratio = node.effective_split_ratio(class).unwrap_or(0.5);
                let ratio_num = cache
                    .borrow_mut()
                    .number_state("__bp_split_ratio__", eff_ratio);
                let mut ratio_row = vec![
                    label("Split Ratio")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    widgets::number_input(&ratio_num)
                        .range(0.05, 0.95)
                        .step(0.05)
                        .precision(2)
                        .on_change({
                            let doc_c = doc.clone();
                            let id = node_id.clone();
                            move |val: f32| {
                                doc_c.update_node(&id, move |n| {
                                    n.edit_responsive_override(class, |o| {
                                        o.split_ratio = Some(val.clamp(0.05, 0.95));
                                    });
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width(76.0)),
                ];
                if ratio_ov.is_some() {
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    ratio_row.push(
                        close_icon_btn("Clear responsive split ratio", theme).on_click_event(
                            move |_| {
                                doc_c.update_node(&id, move |n| {
                                    n.edit_responsive_override(class, |o| o.split_ratio = None);
                                });
                                EventResult::Consume
                            },
                        ),
                    );
                }
                body.push(
                    hstack(ratio_row)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            body
        },
    ));

    out
}

/// Builds the Presentation section controls for the Screen Inspector (§1.14).
fn build_presentation_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    screen: &Screen,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let mut items: Vec<View> = Vec::new();

    // Style selector: Page (Replace) / Modal / Sheet / Drawer / Fullscreen
    let style_sig = cache.borrow_mut().enum_signal(
        "__screen_presentation_style__",
        screen.presentation.style_index(),
    );
    let style_open = cache
        .borrow_mut()
        .bool_signal("__screen_presentation_style_open__", false);

    let make_style_opt = |opt_label: &str, next: ScreenPresentation| -> SelectOption {
        let doc = doc.clone();
        select_option(opt_label).on_select(move || {
            let next = next.clone();
            doc.update_project(move |p| {
                if let Some(s) = p.screens.get_mut(screen_idx) {
                    s.presentation = next;
                    s.dismiss_on_backdrop = None;
                }
            });
        })
    };
    let style_options = vec![
        make_style_opt("Page (Replace)", ScreenPresentation::Replace),
        make_style_opt("Modal", ScreenPresentation::modal()),
        make_style_opt("Sheet", ScreenPresentation::sheet()),
        make_style_opt(
            "Drawer",
            ScreenPresentation::drawer(DrawerEdgeKind::Leading, DEFAULT_DRAWER_SIZE),
        ),
        make_style_opt("Fullscreen", ScreenPresentation::Fullscreen),
    ];

    items.push(
        vstack(vec![
            label("Style")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            select_items(&style_options, &style_sig, &style_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Style-specific properties
    match &screen.presentation {
        ScreenPresentation::Replace => {
            items.push(
                label("Standard full-page route inside NavigationStack.")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
            return items;
        }
        ScreenPresentation::Modal {
            max_width,
            max_height,
        } => {
            let cur_mw = *max_width;
            let cur_mh = *max_height;

            let mw_toggle = widgets::checkbox(cur_mw.is_some(), "Max Width")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let default_w = (screen.width - 48.0).clamp(160.0, 420.0);
                    move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Modal { max_width, .. } =
                                    &mut s.presentation
                            {
                                *max_width = if max_width.is_some() {
                                    None
                                } else {
                                    Some(default_w)
                                };
                            }
                        });
                        EventResult::Consume
                    }
                });
            items.push(mw_toggle);
            if let Some(mw) = cur_mw {
                let mw_state = cache
                    .borrow_mut()
                    .number_state("__screen_modal_max_w__", mw);
                items.push(
                    widgets::number_input(&mw_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Modal { max_width, .. } =
                                            &mut s.presentation
                                    {
                                        *max_width = Some(val);
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            let mh_toggle = widgets::checkbox(cur_mh.is_some(), "Max Height")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let default_h = (screen.height * 0.6).clamp(120.0, 520.0);
                    move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Modal { max_height, .. } =
                                    &mut s.presentation
                            {
                                *max_height = if max_height.is_some() {
                                    None
                                } else {
                                    Some(default_h)
                                };
                            }
                        });
                        EventResult::Consume
                    }
                });
            items.push(mh_toggle);
            if let Some(mh) = cur_mh {
                let mh_state = cache
                    .borrow_mut()
                    .number_state("__screen_modal_max_h__", mh);
                items.push(
                    widgets::number_input(&mh_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Modal { max_height, .. } =
                                            &mut s.presentation
                                    {
                                        *max_height = Some(val);
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }
        }
        ScreenPresentation::Sheet { detent, grabber } => {
            let cur_detent = *detent;
            let cur_grabber = *grabber;
            let detent_mode = match cur_detent {
                None => 0usize,
                Some(SheetDetent::Fraction(_)) => 1,
                Some(SheetDetent::Height(_)) => 2,
            };
            let mode_sig = cache
                .borrow_mut()
                .enum_signal("__screen_sheet_detent_mode__", detent_mode);
            let mode_open = cache
                .borrow_mut()
                .bool_signal("__screen_sheet_detent_mode_open__", false);
            let mode_opts = vec![
                select_option("Default (50% / 92%)").on_select({
                    let doc = doc.clone();
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                            {
                                *detent = None;
                            }
                        });
                    }
                }),
                select_option("Fraction (0.01\u{2013}1.0)").on_select({
                    let doc = doc.clone();
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                                && !matches!(detent, Some(SheetDetent::Fraction(_)))
                            {
                                *detent = Some(SheetDetent::Fraction(0.5));
                            }
                        });
                    }
                }),
                select_option("Fixed Height (px)").on_select({
                    let doc = doc.clone();
                    let default_px = (screen.height * 0.5).round().clamp(120.0, screen.height);
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                                && !matches!(detent, Some(SheetDetent::Height(_)))
                            {
                                *detent = Some(SheetDetent::Height(default_px));
                            }
                        });
                    }
                }),
            ];
            items.push(
                vstack(vec![
                    label("Detent")
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    select_items(&mode_opts, &mode_sig, &mode_open)
                        .theme(theme)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build(),
            );

            match cur_detent {
                Some(SheetDetent::Fraction(f)) => {
                    let frac_state = cache.borrow_mut().number_state("__screen_sheet_frac__", f);
                    items.push(
                        vstack(vec![
                            label("Height Fraction")
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                            widgets::number_input(&frac_state)
                                .range(DETENT_FRACTION.min, DETENT_FRACTION.max)
                                .step(0.05)
                                .precision(2)
                                .on_change({
                                    let doc = doc.clone();
                                    move |val: f32| {
                                        doc.update_project(move |p| {
                                            if let Some(s) = p.screens.get_mut(screen_idx)
                                                && let ScreenPresentation::Sheet { detent, .. } =
                                                    &mut s.presentation
                                            {
                                                *detent = Some(SheetDetent::Fraction(val.clamp(
                                                    DETENT_FRACTION.min,
                                                    DETENT_FRACTION.max,
                                                )));
                                            }
                                        });
                                    }
                                })
                                .build()
                                .with_style(|s| s.width_percent(100.0)),
                        ])
                        .gap(Space::Px(2.0))
                        .build(),
                    );
                }
                Some(SheetDetent::Height(h)) => {
                    let h_state = cache
                        .borrow_mut()
                        .number_state("__screen_sheet_height__", h);
                    items.push(
                        vstack(vec![
                            label("Height (px)")
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                            widgets::number_input(&h_state)
                                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                                .step(10.0)
                                .on_change({
                                    let doc = doc.clone();
                                    move |val: f32| {
                                        doc.update_project(move |p| {
                                            if let Some(s) = p.screens.get_mut(screen_idx)
                                                && let ScreenPresentation::Sheet { detent, .. } =
                                                    &mut s.presentation
                                            {
                                                *detent = Some(SheetDetent::Height(val));
                                            }
                                        });
                                    }
                                })
                                .build()
                                .with_style(|s| s.width_percent(100.0)),
                        ])
                        .gap(Space::Px(2.0))
                        .build(),
                    );
                }
                None => {}
            }

            items.push(
                widgets::checkbox(cur_grabber, "Show grab handle")
                    .build()
                    .on_click_event({
                        let doc = doc.clone();
                        move |_| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Sheet { grabber, .. } =
                                        &mut s.presentation
                                {
                                    *grabber = !*grabber;
                                }
                            });
                            EventResult::Consume
                        }
                    }),
            );
        }
        ScreenPresentation::Drawer { edge, size } => {
            let cur_edge = *edge;
            let cur_size = *size;
            let edge_sig = cache
                .borrow_mut()
                .enum_signal("__screen_drawer_edge__", cur_edge.index());
            let edge_open = cache
                .borrow_mut()
                .bool_signal("__screen_drawer_edge_open__", false);
            let edge_opts: Vec<SelectOption> = DrawerEdgeKind::ALL
                .iter()
                .copied()
                .map(|e| {
                    let doc = doc.clone();
                    select_option(e.label()).on_select(move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Drawer { edge, .. } = &mut s.presentation
                            {
                                *edge = e;
                            }
                        });
                    })
                })
                .collect();
            items.push(
                vstack(vec![
                    label("Edge")
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    select_items(&edge_opts, &edge_sig, &edge_open)
                        .theme(theme)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build(),
            );

            let size_label = if cur_edge.is_horizontal() {
                "Width (px)"
            } else {
                "Height (px)"
            };
            let size_state = cache
                .borrow_mut()
                .number_state("__screen_drawer_size__", cur_size);
            items.push(
                vstack(vec![
                    label(size_label)
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    widgets::number_input(&size_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Drawer { size, .. } =
                                            &mut s.presentation
                                    {
                                        *size = val;
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build(),
            );
        }
        ScreenPresentation::Fullscreen => {
            items.push(
                label(
                    "Fills the viewport over a translucent backdrop. Explicit dismiss by default.",
                )
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            );
        }
    }

    // Dismiss on backdrop toggle (shared by all overlay styles)
    let effective_dismiss = screen.effective_dismiss_on_backdrop();
    items.push(
        widgets::checkbox(effective_dismiss, "Dismiss on backdrop tap")
            .build()
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx) {
                            let next = !s.effective_dismiss_on_backdrop();
                            if next == s.presentation.default_dismiss_on_backdrop() {
                                s.dismiss_on_backdrop = None;
                            } else {
                                s.dismiss_on_backdrop = Some(next);
                            }
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    // Preview-underneath screen selector (design-time only)
    let other_screens: Vec<String> = proj
        .screens
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != screen_idx)
        .map(|(_, s)| s.name.clone())
        .collect();
    if !other_screens.is_empty() {
        let under_idx = match screen.preview_underneath.as_deref() {
            None => 0usize,
            Some(name) => other_screens
                .iter()
                .position(|s| s == name)
                .map(|i| i + 1)
                .unwrap_or(0),
        };
        let under_sig = cache
            .borrow_mut()
            .enum_signal("__screen_preview_underneath__", under_idx);
        let under_open = cache
            .borrow_mut()
            .bool_signal("__screen_preview_underneath_open__", false);

        let mut under_opts = vec![select_option("Auto (Start screen)").on_select({
            let doc = doc.clone();
            move || {
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx) {
                        s.preview_underneath = None;
                    }
                });
            }
        })];
        for name in &other_screens {
            let target = name.clone();
            let doc = doc.clone();
            under_opts.push(select_option(name).on_select(move || {
                let target = target.clone();
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx) {
                        s.preview_underneath = Some(target);
                    }
                });
            }));
        }
        items.push(
            vstack(vec![
                label("Preview Underneath")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                select_items(&under_opts, &under_sig, &under_open)
                    .theme(theme)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    // §1.8 Design lint: warn if an overlay screen has no dismiss path
    if proj
        .overlay_screens_without_dismiss()
        .iter()
        .any(|n| n == &screen.name)
    {
        items.push(
            label("No dismiss path: enable backdrop dismiss or wire a Dismiss Overlay event.")
                .typography(small)
                .color(tc.warning)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(6.0), Space::Px(8.0))
                        .background(tc.warning.with_alpha(0.10))
                        .border(1.0, tc.warning.with_alpha(0.4))
                        .corner_radius(Radius::Px(6.0))
                }),
        );
    }

    items
}

// =============================================================================
// Multi-Selection Inspector (shown when 2+ widgets are selected)
// =============================================================================

fn build_multi_selection_inspector(
    doc: &DocRef,
    selection: &Signal<HashSet<String>>,
    root: &WidgetNode,
    selected_ids: &HashSet<String>,
    sec_wrap_in: &Signal<bool>,
    sec_bulk_actions: &Signal<bool>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let mut type_counts: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    let mut all_hidden = true;
    let mut all_locked = true;
    let mut any_styled = false;
    let mut deletable_count = 0usize;
    let mut found_count = 0usize;

    for id in selected_ids {
        if let Some(node) = root.find_node(id) {
            found_count += 1;
            *type_counts.entry(node.widget.type_name()).or_insert(0) += 1;
            if !node.hidden {
                all_hidden = false;
            }
            if !node.locked {
                all_locked = false;
            }
            if !node.style.is_empty() {
                any_styled = true;
            }
            if node.id.0 != root.id.0 {
                deletable_count += 1;
            }
        }
    }

    let breakdown: String = type_counts
        .into_iter()
        .map(|(ty, n)| {
            if n == 1 {
                format!("1 {ty}")
            } else {
                format!("{n} {ty}s")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let identity = vstack(vec![
        label(format!("{found_count} widgets selected"))
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .weight(FontWeight::Bold)
            .build(),
        label(breakdown)
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let ids_vec: Vec<String> = selected_ids.iter().cloned().collect();

    // Wrap buttons (VStack / HStack / Panel)
    let make_wrap_btn = |btn_label: &str, make_container: fn() -> Widget| {
        let doc = doc.clone();
        let selection = selection.clone();
        let ids = ids_vec.clone();
        widgets::button(btn_label)
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))
            .on_click_event(move |_| {
                let ids_for_edit = ids.clone();
                let new_wrapper_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
                let cap = new_wrapper_id.clone();
                doc.update_active_root(move |root| {
                    let Some(first_id) = ids_for_edit.first() else {
                        return;
                    };
                    let Some((parent_children, first_idx)) = root.find_parent_of_mut(first_id)
                    else {
                        return;
                    };
                    let mut indices: Vec<usize> = parent_children
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| ids_for_edit.contains(&c.id.0))
                        .map(|(i, _)| i)
                        .collect();
                    if indices.is_empty() {
                        return;
                    }
                    indices.sort_unstable();
                    let mut removed: Vec<WidgetNode> = Vec::with_capacity(indices.len());
                    for &i in indices.iter().rev() {
                        removed.push(parent_children.remove(i));
                    }
                    removed.reverse();
                    let wrapper = WidgetNode::new(make_container()).with_children(removed);
                    *cap.borrow_mut() = Some(wrapper.id.0.clone());
                    let insert_pos = first_idx.min(parent_children.len());
                    parent_children.insert(insert_pos, wrapper);
                });
                if let Some(wid) = new_wrapper_id.borrow_mut().take() {
                    selection.set(HashSet::from([wid]));
                }
                EventResult::Consume
            })
    };

    let wrap_row = hstack(vec![
        make_wrap_btn("VStack", || Widget::VStack { gap: Some(8.0) }),
        make_wrap_btn("HStack", || Widget::HStack { gap: Some(8.0) }),
        make_wrap_btn("Panel", || Widget::Panel { glass: None }),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0));

    // Bulk state actions: Hide/Show, Lock/Unlock, Clear Styles, Delete
    let hide_btn = widgets::button(if all_hidden { "Show All" } else { "Hide All" })
        .key("inspector-bulk-hide")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            let target_hidden = !all_hidden;
            move |_| {
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.hidden = target_hidden;
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let lock_btn = widgets::button(if all_locked { "Unlock All" } else { "Lock All" })
        .key("inspector-bulk-lock")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            let target_locked = !all_locked;
            move |_| {
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.locked = target_locked;
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let visibility_row = hstack(vec![hide_btn, lock_btn])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let clear_styles_btn = widgets::button("Clear Style Overrides")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .disabled(!any_styled)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            move |_| {
                if !any_styled {
                    return EventResult::Consume;
                }
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.style = NodeStyle::default();
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let delete_btn = widgets::button("Delete Selected")
        .variant(widgets::ButtonVariant::Danger)
        .size(ControlSize::Small)
        .disabled(deletable_count == 0)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click_event({
            let doc = doc.clone();
            let selection = selection.clone();
            let ids = ids_vec;
            move |_| {
                if deletable_count == 0 {
                    return EventResult::Consume;
                }
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if root.id.0 != *id {
                            root.remove_node(id);
                        }
                    }
                });
                selection.update(|s| s.clear());
                EventResult::Consume
            }
        });

    vec![
        identity,
        divider().build(),
        section_disclosure("Wrap In", sec_wrap_in, vec![wrap_row], theme),
        section_disclosure(
            "Bulk Actions",
            sec_bulk_actions,
            vec![
                visibility_row,
                clear_styles_btn,
                divider().build(),
                delete_btn,
            ],
            theme,
        ),
    ]
}

// =============================================================================
// Property Editors per Widget Type
// =============================================================================

/// Enclosing repeater context and current node's bound properties (§1.13).
struct BindingCtx<'a> {
    repeater: Option<&'a RepeaterBinding>,
    bindings: &'a BTreeMap<String, String>,
}

/// Wraps a property editor with a chain-link bind toggle when the node lives
/// inside a repeater template (or already has a binding on `prop_key`).
///
/// Outside repeaters (and with no binding), returns `static_editor()` untouched.
#[allow(clippy::too_many_arguments)]
fn bindable_prop(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    prop_key: &str,
    label_text: &str,
    bctx: &BindingCtx<'_>,
    theme: &dyn lumina_ui::theme::Theme,
    static_editor: impl FnOnce() -> View,
) -> View {
    let bound_expr = bctx.bindings.get(prop_key);
    if bctx.repeater.is_none() && bound_expr.is_none() {
        return static_editor();
    }
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let caption = theme.text_style(TextTier::Caption);
    let item_var = bctx
        .repeater
        .map(|r| r.item_var.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("item");

    if let Some(expr) = bound_expr {
        let state = cache
            .borrow_mut()
            .text_state(&format!("__bind_{prop_key}__"), expr);
        let unbind_btn = button("\u{1F517} Bound")
            .variant(UiButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| {
                s.background(tc.primary.with_alpha(0.12))
                    .border(1.0, tc.primary)
                    .corner_radius(Radius::Px(4.0))
                    .flex_shrink(0.0)
            })
            .on_click({
                let doc = doc.clone();
                let id = node_id.to_string();
                let key = prop_key.to_string();
                move || {
                    let key = key.clone();
                    doc.update_node(&id, move |node| {
                        node.bindings.remove(&key);
                    });
                }
            });

        let header = hstack(vec![
            label(label_text)
                .typography(body)
                .color(tc.primary)
                .weight(FontWeight::SemiBold)
                .build(),
            spacer().into(),
            unbind_btn,
        ])
        .align(LuminaAlignItems::Center)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

        let path_input = text_input(&state)
            .placeholder(format!("{item_var}.{prop_key}"))
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let key = prop_key.to_string();
                move |new_text: &str| {
                    let key = key.clone();
                    let val = new_text.to_string();
                    doc.update_node(&id, move |node| {
                        node.bindings.insert(key, val);
                    });
                }
            })
            .build();

        let mut col = vec![header, path_input];

        if let Some(rep) = bctx.repeater {
            let fields = rep.sample_field_names();
            if !fields.is_empty() {
                let chips: Vec<View> = fields
                    .into_iter()
                    .take(6)
                    .map(|field| {
                        let target_expr = format!("{item_var}.{field}");
                        let doc_chip = doc.clone();
                        let id_chip = node_id.to_string();
                        let key_chip = prop_key.to_string();
                        let target_clone = target_expr.clone();
                        View::new()
                            .style(
                                Style::new()
                                    .padding_vh(Space::Px(2.0), Space::Px(6.0))
                                    .background(tc.surface)
                                    .border(1.0, tc.border)
                                    .corner_radius(Radius::Px(4.0))
                                    .cursor(CursorStyle::Pointer),
                            )
                            .role(Role::Button)
                            .label(format!("Bind to {target_expr}"))
                            .child(
                                label(&field)
                                    .typography(caption)
                                    .color(tc.text_secondary)
                                    .build(),
                            )
                            .on_click(move || {
                                let key_chip = key_chip.clone();
                                let target_clone = target_clone.clone();
                                doc_chip.update_node(&id_chip, move |node| {
                                    node.bindings.insert(key_chip, target_clone);
                                });
                            })
                    })
                    .collect();
                col.push(
                    hstack(chips)
                        .gap(Space::Xs)
                        .build()
                        .with_style(|s| s.width_percent(100.0).overflow(Overflow::Hidden)),
                );
            }
        }

        return vstack(col).gap(Space::Xs).build().with_style(|s| {
            s.width_percent(100.0)
                .padding(Space::Xs)
                .background(tc.primary.with_alpha(0.12))
                .border(1.0, tc.primary)
                .corner_radius(Radius::Px(6.0))
        });
    }

    let default_expr = format!("{item_var}.{prop_key}");
    let bind_btn = button("\u{1F517}")
        .variant(UiButtonVariant::Ghost)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_shrink(0.0))
        .on_click({
            let doc = doc.clone();
            let id = node_id.to_string();
            let key = prop_key.to_string();
            let expr = default_expr;
            move || {
                let key = key.clone();
                let expr = expr.clone();
                doc.update_node(&id, move |node| {
                    node.bindings.insert(key, expr);
                });
            }
        });
    let bind_tip = Tooltip::new(format!("Bind {label_text} to {item_var} field"))
        .trigger(bind_btn)
        .build();

    hstack(vec![
        static_editor().with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        bind_tip,
    ])
    .align(LuminaAlignItems::Start)
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0))
}

fn build_property_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    widget: &Widget,
    bctx: &BindingCtx<'_>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    match widget {
        // ── Layout ──────────────────────────────────────────────────────
        Widget::VStack { gap } | Widget::HStack { gap } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Gap",
                *gap,
                8.0,
                NUMBER,
                1,
                1.0,
                theme,
                |w, val| match w {
                    Widget::VStack { gap } | Widget::HStack { gap } => *gap = val,
                    _ => {}
                },
            )]
        }
        Widget::Spacer { min_size } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Min Size",
                *min_size,
                16.0,
                NON_NEGATIVE,
                1,
                1.0,
                theme,
                |w, val| {
                    if let Widget::Spacer { min_size } = w {
                        *min_size = val;
                    }
                },
            )]
        }
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => {
            vec![
                bool_editor(doc, node_id, "Vertical", *vertical, theme, |w, val| {
                    if let Widget::Divider { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Thickness",
                    *thickness,
                    1.0,
                    NON_NEGATIVE.at_least(0.5),
                    1,
                    0.5,
                    theme,
                    |w, val| {
                        if let Widget::Divider { thickness, .. } = w {
                            *thickness = val;
                        }
                    },
                ),
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Color",
                    color,
                    theme.colors().border,
                    theme,
                    |w, val| {
                        if let Widget::Divider { color, .. } = w {
                            *color = val;
                        }
                    },
                ),
            ]
        }

        // ── Containers ──────────────────────────────────────────────────
        Widget::SplitView { ratio, vertical } => {
            vec![
                number_editor_with_precision(
                    doc,
                    cache,
                    node_id,
                    "Ratio",
                    *ratio,
                    UNIT,
                    2,
                    0.05,
                    theme,
                    |w, val| {
                        if let Widget::SplitView { ratio, .. } = w {
                            *ratio = val;
                        }
                    },
                ),
                bool_editor(doc, node_id, "Vertical", *vertical, theme, |w, val| {
                    if let Widget::SplitView { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
            ]
        }
        Widget::Panel { glass } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Glass Blur",
                *glass,
                12.0,
                NON_NEGATIVE,
                1,
                1.0,
                theme,
                |w, val| {
                    if let Widget::Panel { glass } = w {
                        *glass = val;
                    }
                },
            )]
        }

        // ── Input ───────────────────────────────────────────────────────
        Widget::Button {
            text,
            variant,
            icon: icon_name,
        } => {
            let vi = match variant {
                ButtonVariant::Primary => 0usize,
                ButtonVariant::Secondary => 1,
                ButtonVariant::Ghost => 2,
                ButtonVariant::Danger => 3,
            };
            let current_icon = icon_name.as_deref().unwrap_or("");
            let mut editors = vec![
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Button { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Primary", "Secondary", "Ghost", "Danger"],
                    vi,
                    theme,
                    |w, idx| {
                        if let Widget::Button { variant, .. } = w {
                            *variant = match idx {
                                0 => ButtonVariant::Primary,
                                1 => ButtonVariant::Secondary,
                                2 => ButtonVariant::Ghost,
                                _ => ButtonVariant::Danger,
                            };
                        }
                    },
                ),
                bindable_prop(doc, cache, node_id, "icon", "Icon", bctx, theme, || {
                    text_editor(
                        doc,
                        cache,
                        node_id,
                        "Icon",
                        current_icon,
                        theme,
                        |w, val| {
                            if let Widget::Button { icon, .. } = w {
                                let trimmed = val.trim().to_string();
                                *icon = if trimmed.is_empty() {
                                    None
                                } else {
                                    Some(trimmed)
                                };
                            }
                        },
                    )
                }),
            ];
            editors.push(icon_preview_row(doc, current_icon, theme));
            editors
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::Checkbox { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "checked",
                    "Checked",
                    bctx,
                    theme,
                    || {
                        bool_editor(doc, node_id, "Checked", *checked, theme, |w, val| {
                            if let Widget::Checkbox { checked, .. } = w {
                                *checked = val;
                            }
                        })
                    },
                ),
            ]
        }
        Widget::Toggle { label: lbl, on } => {
            vec![
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::Toggle { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "on", "On", bctx, theme, || {
                    bool_editor(doc, node_id, "On", *on, theme, |w, val| {
                        if let Widget::Toggle { on, .. } = w {
                            *on = val;
                        }
                    })
                }),
            ]
        }
        Widget::RadioGroup { options, selected } => {
            vec![
                option_index_editor(
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    options,
                    Some(*selected),
                    false,
                    theme,
                    |w, idx| {
                        if let Widget::RadioGroup { selected, .. } = w
                            && let Some(i) = idx
                        {
                            *selected = i;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Options",
                    "radio_opt",
                    options,
                    1,
                    "Option",
                    theme,
                    |w, list| {
                        if let Widget::RadioGroup { options, selected } = w {
                            *options = list;
                            if !options.is_empty() && *selected >= options.len() {
                                *selected = options.len() - 1;
                            }
                        }
                    },
                ),
            ]
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        NUMBER,
                        theme,
                        |w, val| {
                            if let Widget::Slider { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "min", "Min", bctx, theme, || {
                    number_editor(doc, cache, node_id, "Min", *min, NUMBER, theme, |w, val| {
                        if let Widget::Slider { min, .. } = w {
                            *min = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "max", "Max", bctx, theme, || {
                    number_editor(doc, cache, node_id, "Max", *max, NUMBER, theme, |w, val| {
                        if let Widget::Slider { max, .. } = w {
                            *max = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "step", "Step", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::Slider { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::TextInput { placeholder, value } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                        if let Widget::TextInput { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "placeholder",
                    "Placeholder",
                    bctx,
                    theme,
                    || {
                        text_editor(
                            doc,
                            cache,
                            node_id,
                            "Placeholder",
                            placeholder,
                            theme,
                            |w, val| {
                                if let Widget::TextInput { placeholder, .. } = w {
                                    *placeholder = val;
                                }
                            },
                        )
                    },
                ),
            ]
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                        if let Widget::TextArea { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "placeholder",
                    "Placeholder",
                    bctx,
                    theme,
                    || {
                        text_editor(
                            doc,
                            cache,
                            node_id,
                            "Placeholder",
                            placeholder,
                            theme,
                            |w, val| {
                                if let Widget::TextArea { placeholder, .. } = w {
                                    *placeholder = val;
                                }
                            },
                        )
                    },
                ),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    rows.map(|r| r as f32),
                    3.0,
                    TEXT_AREA_ROWS.at_least(1.0),
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::TextArea { rows, .. } = w {
                            *rows = val.map(|v| v as usize);
                        }
                    },
                ),
            ]
        }
        Widget::NumberInput {
            value,
            min,
            max,
            step,
            precision,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        NUMBER,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "min", "Min", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Min",
                        *min,
                        0.0,
                        NUMBER,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { min, .. } = w {
                                *min = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "max", "Max", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Max",
                        *max,
                        100.0,
                        NUMBER,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { max, .. } = w {
                                *max = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "step", "Step", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Precision",
                    precision.map(|p| p as f32),
                    0.0,
                    PRECISION,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::NumberInput { precision, .. } = w {
                            *precision = val.map(|v| v as usize);
                        }
                    },
                ),
            ]
        }
        Widget::Select {
            options,
            selected,
            placeholder,
        } => {
            vec![
                text_editor(
                    doc,
                    cache,
                    node_id,
                    "Placeholder",
                    placeholder,
                    theme,
                    |w, val| {
                        if let Widget::Select { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    },
                ),
                option_index_editor(
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    options,
                    *selected,
                    true,
                    theme,
                    |w, idx| {
                        if let Widget::Select { selected, .. } = w {
                            *selected = idx;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Options",
                    "select_opt",
                    options,
                    1,
                    "Option",
                    theme,
                    |w, list| {
                        if let Widget::Select {
                            options, selected, ..
                        } = w
                        {
                            *options = list;
                            if let Some(idx) = *selected
                                && idx >= options.len()
                            {
                                *selected = if options.is_empty() {
                                    None
                                } else {
                                    Some(options.len() - 1)
                                };
                            }
                        }
                    },
                ),
            ]
        }

        // ── Display ─────────────────────────────────────────────────────
        Widget::Label { text } => {
            vec![bindable_prop(
                doc,
                cache,
                node_id,
                "text",
                "Text",
                bctx,
                theme,
                || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Label { text } = w {
                            *text = val;
                        }
                    })
                },
            )]
        }
        Widget::Image {
            source,
            alt,
            fit,
            tint,
            corner_radius,
        } => {
            let fit_idx = match fit {
                None => 0usize,
                Some(ImageFit::Contain) => 1,
                Some(ImageFit::Cover) => 2,
                Some(ImageFit::Fill) => 3,
                Some(ImageFit::ScaleDown) => 4,
            };
            #[cfg(not(target_arch = "wasm32"))]
            let status = {
                let dir = doc.project_dir();
                doc.assets.borrow_mut().load_image(source, dir.as_deref())
            };
            #[cfg(target_arch = "wasm32")]
            let status = doc.assets.borrow_mut().load_image(source);

            let thumbnail = crate::assets::render_image_thumbnail(
                &status,
                source,
                *fit,
                tint.as_ref(),
                *corner_radius,
                (180.0, 96.0),
                theme,
            );

            let mut action_btns: Vec<View> = Vec::new();
            #[cfg(not(target_arch = "wasm32"))]
            {
                let browse_label =
                    if matches!(status, crate::assets::ImageAssetStatus::Missing { .. }) {
                        "Re-link\u{2026}"
                    } else {
                        "Browse\u{2026}"
                    };
                let doc_browse = doc.clone();
                let nid = node_id.to_string();
                let alt_is_default = alt.is_empty() || alt == "Image";
                action_btns.push(
                    button(browse_label)
                        .key("inspector-image-browse")
                        .variant(UiButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            let dir = doc_browse.project_dir();
                            let mut cfg = lumina::FileDialogConfig::new()
                                .title("Select Image")
                                .filter(lumina::FileFilter::IMAGE);
                            if let Some(ref d) = dir {
                                cfg = cfg.directory(d.clone());
                            }
                            if let Some(picked) = lumina::FileDialog::open_file(cfg) {
                                match crate::assets::import_image_into_project(
                                    &picked,
                                    dir.as_deref(),
                                ) {
                                    Ok(rel) => {
                                        let stem = picked
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("Image")
                                            .to_string();
                                        let dims =
                                            crate::assets::image_dimensions_from_file(&picked);
                                        let max_extent = doc_browse
                                            .project
                                            .get_untracked()
                                            .screens
                                            .get(doc_browse.active_screen.get_untracked())
                                            .map(|s| {
                                                (
                                                    (s.width - 48.0).clamp(120.0, 360.0),
                                                    (s.height - 48.0).clamp(120.0, 360.0),
                                                )
                                            })
                                            .unwrap_or((360.0, 360.0));
                                        let init_size = dims.map(|_| {
                                            crate::assets::image_initial_dimensions(
                                                dims, max_extent,
                                            )
                                        });
                                        doc_browse.update_node(&nid, move |n| {
                                            if let Widget::Image { source, alt, .. } = &mut n.widget
                                            {
                                                *source = rel;
                                                if alt_is_default {
                                                    *alt = stem;
                                                }
                                            }
                                            if n.style.width.is_none()
                                                && n.style.height.is_none()
                                                && let Some((w, h)) = init_size
                                            {
                                                n.style.width =
                                                    Some(crate::description::Dimension::Px(w));
                                                n.style.height =
                                                    Some(crate::description::Dimension::Px(h));
                                            }
                                        });
                                        doc_browse
                                            .assets_revision
                                            .update(|r| *r = r.wrapping_add(1));
                                    }
                                    Err(err) => {
                                        doc_browse.toasts.show(
                                            lumina_ui::widgets::toast(err)
                                                .variant(lumina_ui::widgets::ToastVariant::Error),
                                            std::time::Duration::from_secs(4),
                                        );
                                    }
                                }
                            }
                        }),
                );
            }
            if !source.is_empty() {
                let doc_clear = doc.clone();
                let nid = node_id.to_string();
                action_btns.push(
                    button("Clear")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            doc_clear.update_node(&nid, |n| {
                                if let Widget::Image { source, .. } = &mut n.widget {
                                    source.clear();
                                }
                            });
                        }),
                );
            }
            let preview_block = vstack(vec![
                thumbnail,
                hstack(action_btns)
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build(),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0));

            vec![
                preview_block,
                text_editor(doc, cache, node_id, "Source", source, theme, |w, val| {
                    if let Widget::Image { source, .. } = w {
                        *source = val;
                    }
                }),
                text_editor(doc, cache, node_id, "Alt Text", alt, theme, |w, val| {
                    if let Widget::Image { alt, .. } = w {
                        *alt = val;
                    }
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Fit",
                    &["Default", "Contain", "Cover", "Fill", "Scale Down"],
                    fit_idx,
                    theme,
                    |w, idx| {
                        if let Widget::Image { fit, .. } = w {
                            *fit = match idx {
                                0 => None,
                                1 => Some(ImageFit::Contain),
                                2 => Some(ImageFit::Cover),
                                3 => Some(ImageFit::Fill),
                                _ => Some(ImageFit::ScaleDown),
                            };
                        }
                    },
                ),
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Tint",
                    tint,
                    Color::WHITE,
                    theme,
                    |w, val| {
                        if let Widget::Image { tint, .. } = w {
                            *tint = val;
                        }
                    },
                ),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Corner Radius",
                    *corner_radius,
                    8.0,
                    NON_NEGATIVE,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::Image { corner_radius, .. } = w {
                            *corner_radius = val;
                        }
                    },
                ),
            ]
        }
        Widget::Icon { name, size, color } => {
            vec![
                icon_preview_row(doc, name, theme),
                text_editor(doc, cache, node_id, "Name", name, theme, |w, val| {
                    if let Widget::Icon { name, .. } = w {
                        *name = val;
                    }
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Size",
                    *size,
                    24.0,
                    FONT_SIZE,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::Icon { size, .. } = w {
                            *size = val;
                        }
                    },
                ),
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Color",
                    color,
                    theme.colors().text,
                    theme,
                    |w, val| {
                        if let Widget::Icon { color, .. } = w {
                            *color = val;
                        }
                    },
                ),
            ]
        }
        Widget::Tabs { labels, active } => {
            vec![
                option_index_editor(
                    doc,
                    cache,
                    node_id,
                    "Active Tab",
                    labels,
                    Some(*active),
                    false,
                    theme,
                    |w, idx| {
                        if let Widget::Tabs { active, .. } = w
                            && let Some(i) = idx
                        {
                            *active = i;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Tabs",
                    "tab",
                    labels,
                    1,
                    "Tab",
                    theme,
                    |w, list| {
                        if let Widget::Tabs { labels, active } = w {
                            *labels = list;
                            if !labels.is_empty() && *active >= labels.len() {
                                *active = labels.len() - 1;
                            }
                        }
                    },
                ),
            ]
        }
        Widget::ProgressBar { value, label: lbl } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor_with_precision(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        UNIT,
                        2,
                        0.05,
                        theme,
                        |w, val| {
                            if let Widget::ProgressBar { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    optional_text_editor(
                        doc,
                        cache,
                        node_id,
                        "Label",
                        lbl.as_deref(),
                        "(none)",
                        theme,
                        |w, val| {
                            if let Widget::ProgressBar { label, .. } = w {
                                *label = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Badge { text, variant } => {
            let vi = match variant {
                BadgeVariant::Default => 0usize,
                BadgeVariant::Success => 1,
                BadgeVariant::Warning => 2,
                BadgeVariant::Error => 3,
            };
            vec![
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Badge { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Default", "Success", "Warning", "Error"],
                    vi,
                    theme,
                    |w, idx| {
                        if let Widget::Badge { variant, .. } = w {
                            *variant = match idx {
                                0 => BadgeVariant::Default,
                                1 => BadgeVariant::Success,
                                2 => BadgeVariant::Warning,
                                _ => BadgeVariant::Error,
                            };
                        }
                    },
                ),
            ]
        }
        Widget::Chip { text, selected } => {
            vec![
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Chip { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "selected",
                    "Selected",
                    bctx,
                    theme,
                    || {
                        bool_editor(doc, node_id, "Selected", *selected, theme, |w, val| {
                            if let Widget::Chip { selected, .. } = w {
                                *selected = val;
                            }
                        })
                    },
                ),
            ]
        }

        // ── Custom (§1.12) ───────────────────────────────────────────────
        Widget::Custom {
            type_name,
            properties,
        } => {
            let tc = theme.colors();
            let body = theme.text_style(TextTier::Body);
            let small = theme.text_style(TextTier::Caption);
            let manifest = doc.custom_widgets.borrow().get(type_name).cloned();

            if let Some(manifest) = manifest {
                let mut v = vec![
                    label(format!("{} ({})", manifest.name, manifest.constructor))
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ];
                for (prop_key, prop_def) in &manifest.properties {
                    let stored = properties.get(prop_key);
                    let key_owned = prop_key.clone();
                    let editor =
                        bindable_prop(doc, cache, node_id, prop_key, prop_key, bctx, theme, || {
                            match prop_def {
                                crate::custom_widgets::CustomPropDef::F32 {
                                    min,
                                    max,
                                    step,
                                    ..
                                } => {
                                    let cur = prop_def.f32_value(stored);
                                    let num_state = cache
                                        .borrow_mut()
                                        .number_state(&format!("__custom_{prop_key}__"), cur);
                                    let lo = min.unwrap_or(NUMBER.min);
                                    let hi = max.unwrap_or(NUMBER.max);
                                    let st = step.unwrap_or(1.0);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        widgets::number_input(&num_state)
                                            .range(lo, hi)
                                            .step(st)
                                            .on_change(move |val: f32| {
                                                let k = k.clone();
                                                doc.update_node(&id, move |node| {
                                                    if let Widget::Custom { properties, .. } =
                                                        &mut node.widget
                                                    {
                                                        properties
                                                            .insert(k, serde_json::json!(val));
                                                    }
                                                });
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                                crate::custom_widgets::CustomPropDef::Bool { .. } => {
                                    let cur = prop_def.bool_value(stored);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    let next_val = !cur;
                                    widgets::checkbox(cur, prop_key).build().on_click_event(
                                        move |_| {
                                            let k = k.clone();
                                            doc.update_node(&id, move |node| {
                                                if let Widget::Custom { properties, .. } =
                                                    &mut node.widget
                                                {
                                                    properties.insert(
                                                        k,
                                                        serde_json::Value::Bool(next_val),
                                                    );
                                                }
                                            });
                                            EventResult::Consume
                                        },
                                    )
                                }
                                crate::custom_widgets::CustomPropDef::Enum { options, .. } => {
                                    let cur_str = prop_def.string_value(stored);
                                    let cur_idx =
                                        options.iter().position(|o| o == &cur_str).unwrap_or(0);
                                    let sig = cache
                                        .borrow_mut()
                                        .enum_signal(&format!("__custom_{prop_key}__"), cur_idx);
                                    let open = cache
                                        .borrow_mut()
                                        .bool_signal(&format!("__custom_{prop_key}_open__"), false);
                                    let opt_refs: Vec<&str> =
                                        options.iter().map(String::as_str).collect();
                                    let opts_cloned = options.clone();
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        widgets::select(&opt_refs, &sig, &open)
                                            .on_change(move |idx: usize, _lbl: &str| {
                                                if let Some(opt) = opts_cloned.get(idx).cloned() {
                                                    let k = k.clone();
                                                    doc.update_node(&id, move |node| {
                                                        if let Widget::Custom {
                                                            properties, ..
                                                        } = &mut node.widget
                                                        {
                                                            properties.insert(
                                                                k,
                                                                serde_json::Value::String(opt),
                                                            );
                                                        }
                                                    });
                                                }
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                                crate::custom_widgets::CustomPropDef::String { .. } => {
                                    let cur = prop_def.string_value(stored);
                                    let ts = cache
                                        .borrow_mut()
                                        .text_state(&format!("__custom_{prop_key}__"), &cur);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        text_input(&ts)
                                            .on_change(move |new_text: &str| {
                                                let k = k.clone();
                                                let text = new_text.to_string();
                                                doc.update_node(&id, move |node| {
                                                    if let Widget::Custom { properties, .. } =
                                                        &mut node.widget
                                                    {
                                                        properties.insert(
                                                            k,
                                                            serde_json::Value::String(text),
                                                        );
                                                    }
                                                });
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                            }
                        });
                    v.push(editor);
                }
                v
            } else {
                // Slot (no matching manifest) — editable slot name + slots.rs preview.
                let slot_state = cache
                    .borrow_mut()
                    .text_state("__custom_slot_name__", type_name);
                let preview_fn = type_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() {
                            c.to_ascii_lowercase()
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>();
                let mut v = vec![
                    vstack(vec![
                        label("Slot Name")
                            .typography(body)
                            .color(tc.text_secondary)
                            .build(),
                        text_input(&slot_state)
                            .placeholder("MySlot")
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                move |new_text: &str| {
                                    let text = new_text.to_string();
                                    doc.update_node(&id, move |node| {
                                        if let Widget::Custom { type_name, .. } = &mut node.widget {
                                            *type_name = text.clone();
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                    label(format!("Exports as slots::{preview_fn}(state)"))
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build(),
                ];
                for (key, val) in properties {
                    v.push(
                        label(format!("{key}: {val}"))
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                }
                v
            }
        }

        // ── Data ────────────────────────────────────────────────────────
        Widget::Table { columns, row_count } => {
            vec![
                integer_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    *row_count as f32,
                    TABLE_ROWS.at_least(1.0),
                    theme,
                    |w, val| {
                        if let Widget::Table { row_count, .. } = w {
                            *row_count = val as usize;
                        }
                    },
                ),
                table_columns_editor(doc, cache, node_id, columns, theme),
            ]
        }
        Widget::TreeView { items, item_icons } => {
            vec![
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Items",
                    "tree_item",
                    items,
                    0,
                    "Item",
                    theme,
                    |w, list| {
                        if let Widget::TreeView { items, item_icons } = w {
                            item_icons.truncate(list.len());
                            *items = list;
                        }
                    },
                ),
                item_icons_editor(
                    doc,
                    cache,
                    node_id,
                    "Item Icons",
                    "tree_icon",
                    items,
                    item_icons,
                    theme,
                    |w, idx, val| {
                        if let Widget::TreeView { items, item_icons } = w {
                            set_indexed_icon(item_icons, items.len(), idx, val);
                        }
                    },
                ),
            ]
        }
        Widget::ListView { items } => {
            vec![string_list_editor(
                doc,
                cache,
                node_id,
                "Items",
                "list_item",
                items,
                0,
                "Item",
                theme,
                |w, list| {
                    if let Widget::ListView { items } = w {
                        *items = list;
                    }
                },
            )]
        }

        // ── Navigation ─────────────────────────────────────────────────────
        Widget::Breadcrumb {
            segments,
            separator,
        } => {
            vec![
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Segments",
                    "crumb",
                    segments,
                    1,
                    "Page",
                    theme,
                    |w, list| {
                        if let Widget::Breadcrumb { segments, .. } = w {
                            *segments = list;
                        }
                    },
                ),
                optional_text_editor(
                    doc,
                    cache,
                    node_id,
                    "Separator",
                    separator.as_deref(),
                    "/",
                    theme,
                    |w, val| {
                        if let Widget::Breadcrumb { separator, .. } = w {
                            *separator = val;
                        }
                    },
                ),
            ]
        }
        Widget::MenuBar { labels } => {
            vec![string_list_editor(
                doc,
                cache,
                node_id,
                "Menus",
                "menubar",
                labels,
                1,
                "Menu",
                theme,
                |w, list| {
                    if let Widget::MenuBar { labels } = w {
                        *labels = list;
                    }
                },
            )]
        }

        // ── Feedback ───────────────────────────────────────────────────────
        Widget::Spinner { size, label: lbl } => {
            vec![
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    optional_text_editor(
                        doc,
                        cache,
                        node_id,
                        "Label",
                        lbl.as_deref(),
                        "(none)",
                        theme,
                        |w, val| {
                            if let Widget::Spinner { label, .. } = w {
                                *label = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "size", "Size", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        0,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::Spinner { size, .. } = w {
                                *size = val;
                            }
                        },
                    )
                }),
            ]
        }
        // ── Compound ───────────────────────────────────────────────────────
        Widget::RichLabel { text } => {
            vec![bindable_prop(
                doc,
                cache,
                node_id,
                "text",
                "Text",
                bctx,
                theme,
                || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::RichLabel { text } = w {
                            *text = val;
                        }
                    })
                },
            )]
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => {
            vec![
                icon_preview_row(doc, icon_name, theme),
                bindable_prop(doc, cache, node_id, "icon", "Icon", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Icon", icon_name, theme, |w, val| {
                        if let Widget::IconButton { icon, .. } = w {
                            *icon = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::IconButton { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "size", "Size", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        0,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::IconButton { size, .. } = w {
                                *size = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Menu { items, item_icons } => {
            vec![
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Items",
                    "menu_item",
                    items,
                    1,
                    "Item",
                    theme,
                    |w, list| {
                        if let Widget::Menu { items, item_icons } = w {
                            item_icons.truncate(list.len());
                            *items = list;
                        }
                    },
                ),
                item_icons_editor(
                    doc,
                    cache,
                    node_id,
                    "Item Icons",
                    "menu_icon",
                    items,
                    item_icons,
                    theme,
                    |w, idx, val| {
                        if let Widget::Menu { items, item_icons } = w {
                            set_indexed_icon(item_icons, items.len(), idx, val);
                        }
                    },
                ),
            ]
        }

        // ── No editable properties ──────────────────────────────────────
        Widget::ZStack
        | Widget::ScrollView
        | Widget::ColorPicker
        | Widget::Toolbar
        | Widget::StatusBar => vec![],
    }
}

// =============================================================================
// DocRef Helper
// =============================================================================

/// What an editor needs to change the inspected widget: the project, the
/// screen it is on, the undo history, and where a refused edit is reported.
#[derive(Clone)]
struct DocRef {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    assets: Rc<RefCell<crate::assets::AssetStore>>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    assets_revision: Signal<u64>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    project_file: Option<Rc<RefCell<crate::project_file::ProjectFile>>>,
    on_open_icon_browser: Option<Rc<dyn Fn()>>,
    /// Active breakpoint editing scope for style editors (`None` = Base / All sizes, §1.10).
    style_scope: Option<ResponsiveSizeClass>,
    custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
}

impl DocRef {
    #[cfg(not(target_arch = "wasm32"))]
    fn project_dir(&self) -> Option<std::path::PathBuf> {
        self.project_file.as_ref().and_then(|f| {
            f.borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
        })
    }
    /// Edits the widget `id` as one undoable step. An edit that would leave
    /// the project invalid is not made, and the user is told why.
    fn update_node(&self, id: &str, f: impl FnOnce(&mut WidgetNode) + 'static) {
        let idx = self.active_screen.get_untracked();
        let id = id.to_string();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx)
                && let Some(node) = screen.root.find_node_mut(&id)
            {
                f(node);
            }
        });
    }

    /// Like [`Self::update_node`], coalescing rapid consecutive edits carrying
    /// the same `coalesce_key` (e.g. typing into one text field) into one undo step.
    fn update_node_coalesced(
        &self,
        id: &str,
        coalesce_key: &str,
        f: impl FnOnce(&mut WidgetNode) + 'static,
    ) {
        let idx = self.active_screen.get_untracked();
        let id = id.to_string();
        edit::commit_coalesced(
            &self.project,
            &self.undo,
            &self.toasts,
            coalesce_key,
            move |proj| {
                if let Some(screen) = proj.screens.get_mut(idx)
                    && let Some(node) = screen.root.find_node_mut(&id)
                {
                    f(node);
                }
            },
        );
    }

    /// Edits the active style target of widget `id`: base `node.style` when
    /// `style_scope` is `None`, or `node.responsive[class].style` when scoped (§1.10).
    fn update_style(&self, id: &str, f: impl FnOnce(&mut NodeStyle) + 'static) {
        let scope = self.style_scope;
        self.update_node(id, move |node| match scope {
            None => f(&mut node.style),
            Some(class) => node.edit_responsive_override(class, |ov| f(&mut ov.style)),
        });
    }

    /// Edits the project as one undoable step (used for screen-level properties).
    fn update_project(&self, f: impl FnOnce(&mut Project) + 'static) {
        edit::commit(&self.project, &self.undo, &self.toasts, f);
    }

    /// Edits the active screen's root tree as one undoable step (used for
    /// multi-selection bulk operations).
    fn update_active_root(&self, f: impl FnOnce(&mut WidgetNode) + 'static) {
        let idx = self.active_screen.get_untracked();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx) {
                f(&mut screen.root);
            }
        });
    }
}

/// Compact vector close/remove icon button (never a text `"×"` glyph).
fn close_icon_btn(label: impl Into<String>, theme: &dyn lumina_ui::theme::Theme) -> View {
    widgets::icon_button(lumina_ui::WidgetIcons::builtin().close, label)
        .size(12.0)
        .color(theme.colors().text_secondary)
        .theme(theme)
        .build()
}

/// Live preview row for an icon reference + quick button to open the Icon Browser.
fn icon_preview_row(doc: &DocRef, icon_name: &str, theme: &dyn lumina_ui::theme::Theme) -> View {
    let tc = theme.colors();
    let trimmed = icon_name.trim();
    let resolved_label = if trimmed.is_empty() {
        "No icon".to_string()
    } else {
        match doc.assets.borrow().icons.resolve(trimmed) {
            Some(res) => format!("{} \u{00b7} {}", res.set_label(), trimmed),
            None => format!("Glyph fallback: {trimmed}"),
        }
    };

    let mut row_children: Vec<View> = Vec::new();
    let badge_preview = if trimmed.is_empty() {
        View::new().style(
            Style::new()
                .size(24.0, 24.0)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Sm)
                .flex_shrink(0.0),
        )
    } else {
        let store = doc.assets.borrow();
        View::new()
            .style(
                Style::new()
                    .size(24.0, 24.0)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .justify(lumina::JustifyContent::Center)
                    .align(LuminaAlignItems::Center)
                    .flex_shrink(0.0),
            )
            .child(crate::assets::render_icon_by_name(
                &store.icons,
                trimmed,
                16.0,
                tc.text,
            ))
    };
    row_children.push(badge_preview);
    row_children.push(
        label(&resolved_label)
            .typography(theme.text_style(TextTier::Caption))
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
    );
    if let Some(ref open_cb) = doc.on_open_icon_browser {
        let cb = open_cb.clone();
        row_children.push(
            button("Icons")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click(move || cb()),
        );
    }

    hstack(row_children)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Updates an indexed per-item icon slot, pruning trailing `None`s so JSON stays clean.
fn set_indexed_icon(
    item_icons: &mut Vec<Option<String>>,
    item_count: usize,
    idx: usize,
    val: String,
) {
    if idx >= item_count {
        return;
    }
    if item_icons.len() < item_count {
        item_icons.resize(item_count, None);
    }
    let trimmed = val.trim().to_string();
    item_icons[idx] = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    };
    while item_icons.last().is_some_and(Option::is_none) {
        item_icons.pop();
    }
}

/// Compact per-item icon editor for `Menu` and `TreeView` items (§2.2).
#[allow(clippy::too_many_arguments)]
fn item_icons_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    title: &str,
    key_prefix: &str,
    items: &[String],
    item_icons: &[Option<String>],
    theme: &dyn lumina_ui::theme::Theme,
    setter: impl Fn(&mut Widget, usize, String) + Clone + 'static,
) -> View {
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let mut rows: Vec<View> = Vec::with_capacity(items.len() + 1);

    let mut header_children = vec![
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
    ];
    if let Some(ref open_cb) = doc.on_open_icon_browser {
        let cb = open_cb.clone();
        header_children.push(
            button("Browse")
                .variant(UiButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click(move || cb()),
        );
    }
    rows.push(
        hstack(header_children)
            .gap(Space::Xs)
            .align(LuminaAlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    );

    for (idx, item_label) in items.iter().enumerate() {
        let current = item_icons.get(idx).and_then(|o| o.as_deref()).unwrap_or("");
        let field_key = format!("{key_prefix}_{idx}");
        let state = cache.borrow_mut().text_state(&field_key, current);
        let preview = if current.trim().is_empty() {
            View::new().style(
                Style::new()
                    .size(18.0, 18.0)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .flex_shrink(0.0),
            )
        } else {
            let store = doc.assets.borrow();
            View::new()
                .style(
                    Style::new()
                        .size(18.0, 18.0)
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .justify(lumina::JustifyContent::Center)
                        .align(LuminaAlignItems::Center)
                        .flex_shrink(0.0),
                )
                .child(crate::assets::render_icon_by_name(
                    &store.icons,
                    current,
                    12.0,
                    tc.text,
                ))
        };
        let doc_change = doc.clone();
        let nid = node_id.to_string();
        let setter_clone = setter.clone();
        let input = text_input(&state)
            .placeholder(format!("Icon for {item_label}"))
            .theme(theme)
            .on_change(move |val| {
                let s = setter_clone.clone();
                let owned = val.to_string();
                doc_change.update_node(&nid, move |n| s(&mut n.widget, idx, owned));
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        rows.push(
            hstack(vec![preview, input])
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

// =============================================================================
// Editor Helpers
// =============================================================================

/// Optional numeric property editor: shows `NumberInput` + reset (`×`) when
/// `Some`, or a muted `"Default"` + `"+ Set"` button when `None` so optional
/// properties are never hidden from the user.
#[allow(clippy::too_many_arguments)]
fn optional_number_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: Option<f32>,
    default_seed: f32,
    bounds: Bounds,
    precision: usize,
    step: f32,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, Option<f32>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    if let Some(val) = value {
        let state = cache.borrow_mut().number_state(label_text, val);
        let input = widgets::number_input(&state)
            .range(bounds.min, bounds.max)
            .precision(precision)
            .step(step)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |new_val: f32| {
                    doc.update_node(&id, move |node| {
                        updater(&mut node.widget, Some(new_val));
                    });
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let reset = close_icon_btn(format!("Clear {label_text}"), theme).on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |_| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, None);
                });
                EventResult::Consume
            }
        });
        let row = hstack(vec![input, reset])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
        vstack(vec![lbl, row]).gap(Space::Xs).build()
    } else {
        let set_btn = widgets::button("+ Set")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_node(&id, move |node| {
                        updater(&mut node.widget, Some(default_seed));
                    });
                    EventResult::Consume
                }
            });
        hstack(vec![
            lbl,
            spacer().into(),
            label("Default")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            set_btn,
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center))
    }
}

/// Optional text property editor — empty string stores `None`, non-empty stores `Some`.
#[allow(clippy::too_many_arguments)]
fn optional_text_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: Option<&str>,
    placeholder: &str,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, Option<String>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let state = cache
        .borrow_mut()
        .text_state(&format!("__opt_text_{label_text}__"), value.unwrap_or(""));

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .placeholder(placeholder)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_text: &str| {
                let opt = if new_text.is_empty() {
                    None
                } else {
                    Some(new_text.to_string())
                };
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, opt);
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Optional color property editor for widget-specific color fields (e.g., Divider, Icon).
#[allow(clippy::too_many_arguments)]
fn widget_color_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, Option<ColorValue>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let color = value.as_ref().and_then(|c| c.to_color()).unwrap_or(default);
    let key = format!("__widget_color_{label_text}__");
    let swatch_state = cache.borrow_mut().swatch_state(&key, color);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |c: Color| {
                let cv = ColorValue::from_color(c);
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, Some(cv.clone()));
                });
            }
        })
        .build();

    let value_label = match value {
        Some(cv) => label(&cv.0).typography(small).color(tc.text).build(),
        None => label("Default")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    };

    let mut row_children = vec![picker, value_label, spacer().into()];
    if value.is_some() {
        let clear = widgets::button("Clear")
            .variant(widgets::ButtonVariant::Ghost)
            .theme(theme)
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_node(&id, move |node| updater(&mut node.widget, None));
                    EventResult::Consume
                }
            });
        row_children.push(clear);
    }

    let row = hstack(row_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Dropdown selecting an index from a widget's dynamic string options list
/// (used by `Select::selected`, `RadioGroup::selected`, and `Tabs::active`).
#[allow(clippy::too_many_arguments)]
fn option_index_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    items: &[String],
    current: Option<usize>,
    allow_none: bool,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, Option<usize>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();

    let selected_slot = if allow_none {
        match current {
            None => 0usize,
            Some(i) if i < items.len() => i + 1,
            Some(_) => 0,
        }
    } else {
        current
            .map(|i| i.min(items.len().saturating_sub(1)))
            .unwrap_or(0)
    };

    let sig = cache
        .borrow_mut()
        .enum_signal(&format!("__opt_idx_{label_text}__"), selected_slot);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("__opt_idx_open_{label_text}__"), false);

    let mut select_opts: Vec<SelectOption> = Vec::new();
    if allow_none {
        select_opts.push(select_option("None").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_node(&id, move |node| updater(&mut node.widget, None));
            }
        }));
    }
    for (i, text) in items.iter().enumerate() {
        let display = if text.is_empty() {
            format!("Item {}", i + 1)
        } else {
            text.clone()
        };
        select_opts.push(select_option(&display).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_node(&id, move |node| updater(&mut node.widget, Some(i)));
            }
        }));
    }

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let sel = select_items(&select_opts, &sig, &open)
        .theme(theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Editable list of string items (add, edit in place, remove) for Select,
/// RadioGroup, Tabs, Breadcrumb, MenuBar, Menu, TreeView, and ListView.
#[allow(clippy::too_many_arguments)]
fn string_list_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    cache_prefix: &str,
    items: &[String],
    min_items: usize,
    new_item_prefix: &str,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, Vec<String>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let header = hstack(vec![
        label(label_text)
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        label(format!("{}", items.len()))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    let mut rows: Vec<View> = vec![header];
    let can_remove = items.len() > min_items;
    let items_owned: Vec<String> = items.to_vec();

    for (i, item) in items.iter().enumerate() {
        let state = cache
            .borrow_mut()
            .text_state(&format!("__list_{cache_prefix}_{i}__"), item);
        let input = text_input(&state)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let snapshot = items_owned.clone();
                move |new_text: &str| {
                    let mut next = snapshot.clone();
                    if let Some(slot) = next.get_mut(i) {
                        *slot = new_text.to_string();
                    }
                    doc.update_node(&id, move |node| updater(&mut node.widget, next));
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let mut row_children = vec![input];
        if can_remove {
            let remove = close_icon_btn("Remove option", theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let snapshot = items_owned.clone();
                move |_| {
                    let mut next = snapshot.clone();
                    if i < next.len() {
                        next.remove(i);
                    }
                    doc.update_node(&id, move |node| updater(&mut node.widget, next));
                    EventResult::Consume
                }
            });
            row_children.push(remove);
        }

        rows.push(
            hstack(row_children)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(AlignItems::Center)),
        );
    }

    let add_label = format!("+ Add {new_item_prefix}");
    let add_btn = widgets::button(add_label)
        .variant(widgets::ButtonVariant::Ghost)
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            let snapshot = items_owned;
            let prefix = new_item_prefix.to_string();
            move |_| {
                let mut next = snapshot.clone();
                let n = next.len() + 1;
                next.push(format!("{prefix} {n}"));
                doc.update_node(&id, move |node| updater(&mut node.widget, next));
                EventResult::Consume
            }
        });
    rows.push(add_btn);

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Editable Table columns list (header text + pixel width + add/remove).
fn table_columns_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    columns: &[TableColumnDef],
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let header = hstack(vec![
        label("Columns")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        label(format!("{}", columns.len()))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    let mut rows: Vec<View> = vec![header];
    let cols_owned: Vec<TableColumnDef> = columns.to_vec();

    for (i, col) in columns.iter().enumerate() {
        let h_state = cache
            .borrow_mut()
            .text_state(&format!("__tbl_col_h_{i}__"), &col.header);
        let w_state = cache
            .borrow_mut()
            .number_state(&format!("__tbl_col_w_{i}__"), col.width);

        let h_input = text_input(&h_state)
            .placeholder("Header")
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |new_text: &str| {
                    let text = new_text.to_string();
                    doc.update_node(&id, move |node| {
                        if let Widget::Table { columns, .. } = &mut node.widget
                            && let Some(c) = columns.get_mut(i)
                        {
                            c.header = text;
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let w_input = widgets::number_input(&w_state)
            .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |val: f32| {
                    doc.update_node(&id, move |node| {
                        if let Widget::Table { columns, .. } = &mut node.widget
                            && let Some(c) = columns.get_mut(i)
                        {
                            c.width = val;
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.width(68.0).flex_shrink(0.0));

        let remove = close_icon_btn("Remove column", theme).on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |_| {
                doc.update_node(&id, move |node| {
                    if let Widget::Table { columns, .. } = &mut node.widget
                        && i < columns.len()
                    {
                        columns.remove(i);
                    }
                });
                EventResult::Consume
            }
        });

        rows.push(
            hstack(vec![h_input, w_input, remove])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(AlignItems::Center)),
        );
    }

    let next_n = cols_owned.len() + 1;
    let add_btn = widgets::button("+ Add Column")
        .variant(widgets::ButtonVariant::Ghost)
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |_| {
                doc.update_node(&id, move |node| {
                    if let Widget::Table { columns, .. } = &mut node.widget {
                        columns.push(TableColumnDef::new(&format!("Column {next_n}"), 120.0));
                    }
                });
                EventResult::Consume
            }
        });
    rows.push(add_btn);

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Text property editor — uses cached TextFieldState so focus persists.
fn text_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &str,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, String),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let state = cache.borrow_mut().text_state(label_text, value);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .size(ControlSize::Small)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            let coalesce_key = format!("text:{node_id}:{label_text}");
            move |new_text: &str| {
                let text = new_text.to_string();
                doc.update_node_coalesced(&id, &coalesce_key, move |node| {
                    updater(&mut node.widget, text.clone());
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Numeric property editor — uses cached NumberInputState so value persists.
/// The field clamps what is typed to `bounds`, the range the project may
/// hold for this property.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn number_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, f32),
) -> View {
    number_editor_with_precision(
        doc, cache, node_id, label_text, value, bounds, 1, 1.0, theme, updater,
    )
}

/// Integer property editor (`precision(0)`, `step(1.0)`).
#[allow(clippy::too_many_arguments)]
fn integer_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, f32),
) -> View {
    number_editor_with_precision(
        doc, cache, node_id, label_text, value, bounds, 0, 1.0, theme, updater,
    )
}

#[allow(clippy::too_many_arguments)]
fn number_editor_with_precision(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    precision: usize,
    step: f32,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, f32),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let state = cache.borrow_mut().number_state(label_text, value);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = widgets::number_input(&state)
        .size(ControlSize::Small)
        .range(bounds.min, bounds.max)
        .precision(precision)
        .step(step)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_val: f32| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, new_val);
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Enum property editor — uses cached Signal for select dropdown state.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn enum_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    options: &[&str],
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, usize),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let sig = cache.borrow_mut().enum_signal(label_text, current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("{label_text}_open"), false);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let sel = widgets::select(options, &sig, &open)
        .size(ControlSize::Small)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |idx: usize, _label: &str| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, idx);
                });
            }
        })
        .build();

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Boolean property editor — real checkbox widget with click-to-toggle.
fn bool_editor(
    doc: &DocRef,
    node_id: &str,
    label_text: &str,
    value: bool,
    _theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, bool),
) -> View {
    widgets::checkbox(value, label_text)
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            let new_val = !value;
            move |_| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, new_val);
                });
                EventResult::Consume
            }
        })
}

// =============================================================================
// Name Editor
// =============================================================================

/// Widget name editor — text input at the top of the inspector.
fn name_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    current_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let state = cache.borrow_mut().text_state("__name__", current_name);

    let lbl = label("Name")
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .size(ControlSize::Small)
        .placeholder("(unnamed)")
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            let coalesce_key = format!("name:{node_id}");
            move |new_text: &str| {
                let name = if new_text.is_empty() {
                    None
                } else {
                    Some(new_text.to_string())
                };
                doc.update_node_coalesced(&id, &coalesce_key, move |node| node.name = name);
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

// =============================================================================
// Style Override Editors
// =============================================================================

/// Builds a slider+number_input row for an optional style property.
///
/// `slider_range` sets the ergonomic drag track; `bounds` enforces the actual
/// validation limit on typed/stepped input so values past the slider track
/// (e.g. pill/circle corner radii) stay editable. When `value` is `Some`, a
/// compact reset button clears the override back to `None` so explicit `0.0`
/// remains distinct from theme default.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn slider_row(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    cache_key: &str,
    slider_key: &str,
    value: Option<f32>,
    default_value: f32,
    slider_range: (f32, f32),
    bounds: Bounds,
    precision: usize,
    extra_action: Option<View>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<f32>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let (slider_min, slider_max) = slider_range;
    let num = cache
        .borrow_mut()
        .number_state(cache_key, value.unwrap_or(default_value));
    let sig = num.signal();

    let mut header_items = vec![
        label(label_text)
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
    ];
    if let Some(action) = extra_action {
        header_items.push(action);
    }
    if value.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {label_text}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| {
                        updater(style, None);
                    });
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let s = widgets::slider(&sig)
        .key(slider_key)
        .range(slider_min, slider_max)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                doc.update_style(&id, move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = widgets::number_input(&num)
        .size(ControlSize::Small)
        .range(bounds.min, bounds.max)
        .step(if precision == 0 {
            1.0
        } else {
            0.1_f32.powi(precision as i32)
        })
        .precision(precision)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                let val = val.clamp(bounds.min, bounds.max);
                doc.update_style(&id, move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .with_style(|s| s.width(76.0).flex_shrink(0.0));

    let row = hstack(vec![s, ni])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));
    vstack(vec![header, row]).gap(Space::Xs).build()
}

/// Dimension editor — mode select (Default/Auto/Px/%) + number input for value.
///
/// Uses `select_items` with per-item `on_select` closures so each option
/// carries its own write action. No index mapping.
fn dimension_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Dimension>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Dimension>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let (mode_idx, num_val) = match value {
        None => (0usize, 0.0),
        Some(Dimension::Auto) => (1, 0.0),
        Some(Dimension::Px(v)) => (2, *v),
        Some(Dimension::Percent(v)) => (3, *v),
    };

    let mode_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__dim_mode_{label_text}__"), mode_idx);
    let open_sig = cache
        .borrow_mut()
        .bool_signal(&format!("__dim_open_{label_text}__"), false);
    let val_num = cache
        .borrow_mut()
        .number_state(&format!("__dim_val_{label_text}__"), num_val);
    let val_sig = val_num.signal();

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    // Build per-item on_select actions — each captures val_sig so switching to
    // Px or % carries the current value (seeding 100% if switching to % from 0
    // so the widget doesn't collapse to 0% width/height).
    let make_option =
        |name: &str, seed_if_zero: f32, dim_fn: fn(f32) -> Option<Dimension>| -> SelectOption {
            select_option(name).on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let vs = val_sig.clone();
                move || {
                    let raw = vs.get_untracked();
                    let v = if raw.abs() < 0.001 && seed_if_zero > 0.0 {
                        seed_if_zero
                    } else {
                        raw
                    };
                    let dim = dim_fn(v);
                    let id = id.clone();
                    doc.update_style(&id, move |style| updater(style, dim));
                }
            })
        };

    let options = vec![
        select_option("Default").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| updater(style, None));
            }
        }),
        select_option("Auto").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| {
                    updater(style, Some(Dimension::Auto));
                });
            }
        }),
        make_option("Px", 0.0, |v| Some(Dimension::Px(v))),
        make_option("%", 100.0, |v| Some(Dimension::Percent(v))),
    ];

    let has_numeric_value = matches!(mode_idx, 2 | 3);

    let mode_select = select_items(&options, &mode_sig, &open_sig)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let row = if has_numeric_value {
        let ni = widgets::number_input(&val_num)
            .size(ControlSize::Small)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let mode_sig = mode_sig.clone();
                move |val: f32| {
                    let mode = mode_sig.get_untracked().unwrap_or(0);
                    let dim = match mode {
                        2 => Some(Dimension::Px(val)),
                        3 => Some(Dimension::Percent(val)),
                        _ => return,
                    };
                    doc.update_style(&id, move |style| updater(style, dim));
                }
            })
            .build()
            .with_style(|s| s.width(72.0).flex_shrink(0.0));
        hstack(vec![mode_select, ni])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
    } else {
        mode_select.with_style(|s| s.width_percent(100.0))
    };
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Edges editor — uniform or individual (T/R/B/L) number inputs for padding/margin.
fn edges_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Edges>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Edges>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let [top, right, bottom, left] = match value {
        Some(edges) => edges.to_array(),
        None => [0.0; 4],
    };
    let is_individual = matches!(value, Some(Edges::Individual { .. }));

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    // Anchor the Individual checkbox and optional Clear button in a fixed header
    // row so toggling between uniform and per-side modes never jumps vertically.
    let mode_toggle = widgets::checkbox(is_individual, "Individual")
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            let cache_ref = cache.clone();
            let label_t = label_text.to_string();
            let v_uniform = top;
            move |_| {
                if is_individual {
                    let v = cache_ref
                        .borrow()
                        .numbers
                        .get(&format!("__edges_{label_t}_0__"))
                        .map(|s| s.get_untracked())
                        .unwrap_or(0.0);
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            if v.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(v))
                            },
                        );
                    });
                } else {
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            Some(Edges::Individual {
                                top: v_uniform,
                                right: v_uniform,
                                bottom: v_uniform,
                                left: v_uniform,
                            }),
                        );
                    });
                }
                EventResult::Consume
            }
        });

    let mut header_items = vec![lbl, spacer().into(), mode_toggle];
    if value.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {label_text}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| updater(style, None));
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    if is_individual {
        // Four individual inputs in a spacious 2×2 grid (Top/Right, Bottom/Left).
        let names = ["Top", "Right", "Bottom", "Left"];
        let vals = [top, right, bottom, left];
        let mut cells = Vec::with_capacity(4);
        for (i, (name, &val)) in names.iter().zip(vals.iter()).enumerate() {
            let num = cache
                .borrow_mut()
                .number_state(&format!("__edges_{label_text}_{i}__"), val);
            let ni = widgets::number_input(&num)
                .size(ControlSize::Small)
                .range(NUMBER.min, NUMBER.max)
                .step(1.0)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let cache_ref = cache.clone();
                    let label_t = label_text.to_string();
                    move |_val: f32| {
                        let c = cache_ref.borrow();
                        let t = c
                            .numbers
                            .get(&format!("__edges_{label_t}_0__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let r = c
                            .numbers
                            .get(&format!("__edges_{label_t}_1__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let b = c
                            .numbers
                            .get(&format!("__edges_{label_t}_2__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let l = c
                            .numbers
                            .get(&format!("__edges_{label_t}_3__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        drop(c);
                        doc.update_style(&id, move |style| {
                            updater(
                                style,
                                Some(Edges::Individual {
                                    top: t,
                                    right: r,
                                    bottom: b,
                                    left: l,
                                }),
                            );
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0));
            let name_lbl = label(*name)
                .typography(small)
                .color(tc.text_secondary)
                .build();
            cells.push(
                vstack(vec![name_lbl, ni])
                    .gap(Space::Px(2.0))
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            );
        }
        let mut iter = cells.into_iter();
        let top_cell = iter.next();
        let right_cell = iter.next();
        let bottom_cell = iter.next();
        let left_cell = iter.next();
        let row1 = hstack(top_cell.into_iter().chain(right_cell).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));
        let row2 = hstack(bottom_cell.into_iter().chain(left_cell).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));

        vstack(vec![header, row1, row2]).gap(Space::Xs).build()
    } else {
        // Uniform: single number input
        let num = cache
            .borrow_mut()
            .number_state(&format!("__edges_{label_text}_uniform__"), top);
        let ni = widgets::number_input(&num)
            .size(ControlSize::Small)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |val: f32| {
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            if val.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(val))
                            },
                        );
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0));

        vstack(vec![header, ni]).gap(Space::Xs).build()
    }
}

/// Color editor — color picker swatch + Clear button.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn color_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<ColorValue>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let color = value.as_ref().and_then(|c| c.to_color()).unwrap_or(default);

    let key = format!("__style_{label_text}__");
    let swatch_state = cache.borrow_mut().swatch_state(&key, color);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |color: Color| {
                let cv = ColorValue::from_color(color);
                doc.update_style(&id, move |style| {
                    updater(style, Some(cv.clone()));
                });
            }
        })
        .build();

    let value_label = match value {
        Some(cv) => label(&cv.0).typography(small).color(tc.text).build(),
        None => label("Default")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    };

    let mut row_children = vec![picker, value_label, spacer().into()];
    if value.is_some() {
        let clear = widgets::button("Clear")
            .variant(lumina_ui::widgets::ButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| updater(style, None));
                    EventResult::Consume
                }
            });
        row_children.push(clear);
    }

    let row = hstack(row_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Live WCAG 2.1 contrast badge rendered inline beneath foreground/background
/// color pickers in the Inspector (§1.8).
fn inline_contrast_badge(
    doc: &DocRef,
    info: &crate::design_lint::InlineContrastInfo,
    offer_fix: bool,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let (glyph, grade_text, tone) = if info.passes_aa {
        let tier = if info.ratio >= 7.0 { "AAA" } else { "AA" };
        ("\u{2713}", tier, tc.success)
    } else if info.ratio >= 3.0 {
        ("\u{26A0}", "AA fail", tc.warning)
    } else {
        ("\u{2715}", "Low", tc.error)
    };

    let primary_text = format!("{glyph} {:.1}:1 {grade_text}", info.ratio);
    let mut row_items = vec![
        View::new()
            .key("inspector-contrast-badge")
            .style(
                Style::new()
                    .padding_vh(Space::Px(2.0), Space::Px(6.0))
                    .background(tone.with_alpha(0.14))
                    .border(1.0, tone.with_alpha(0.42))
                    .corner_radius(Radius::Sm)
                    .flex_shrink(0.0),
            )
            .child(label(&primary_text).typography(small).color(tone).build()),
    ];

    if let Some((other_pole, other_ratio)) = info.other_pole_fail {
        let pole_name = match other_pole {
            crate::theme_editor::ThemePole::Light => "Light",
            crate::theme_editor::ThemePole::Dark => "Dark",
        };
        let other_tone = if other_ratio < 3.0 {
            tc.error
        } else {
            tc.warning
        };
        row_items.push(
            label(format!("{pole_name} {other_ratio:.1}:1"))
                .typography(small)
                .color(other_tone)
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
        );
    }

    row_items.push(spacer().into());

    if offer_fix
        && (!info.passes_aa || info.other_pole_fail.is_some())
        && let Some(ref fix) = info.fix
    {
        let fix_clone = fix.clone();
        let proj = doc.project.clone();
        let undo = doc.undo.clone();
        let toasts = doc.toasts.clone();
        let btn_label = fix.label();
        row_items.push(
            widgets::button(btn_label)
                .key("inspector-contrast-fix")
                .variant(lumina_ui::widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click_event(move |_| {
                    crate::edit::commit(&proj, &undo, &toasts, |p| {
                        fix_clone.apply(p);
                    });
                    EventResult::Consume
                }),
        );
    }

    hstack(row_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Border editor — uniform (`All`) or per-edge (`Top`, `Right`, `Bottom`, `Left`)
/// widths and colors, matching the Materials workspace border controls.
fn border_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    style: &NodeStyle,
    default_border_color: Color,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let is_per_edge = matches!(style.border_width, Some(Edges::Individual { .. }))
        || matches!(style.border_color, Some(BorderColors::Individual { .. }));

    let mode_bar = widgets::segmented_control_controlled(
        &["All", "Per Edge"],
        Some(usize::from(is_per_edge)),
        {
            let doc_c = doc.clone();
            let id = node_id.to_string();
            move |idx: usize| {
                let to_per_edge = idx == 1;
                doc_c.update_style(&id, move |s| {
                    if to_per_edge {
                        if !matches!(s.border_width, Some(Edges::Individual { .. })) {
                            let v = s.border_width.as_ref().map_or(0.0, Edges::prominent_value);
                            s.border_width = Some(Edges::Individual {
                                top: v,
                                right: v,
                                bottom: v,
                                left: v,
                            });
                        }
                    } else {
                        let idx = s.border_width.as_ref().map_or(0, Edges::prominent_index);
                        let w = s.border_width.as_ref().map_or(0.0, Edges::prominent_value);
                        s.border_width = if w > 0.0 {
                            Some(Edges::Uniform(w))
                        } else {
                            None
                        };
                        let col = s
                            .border_color
                            .as_ref()
                            .and_then(|bc| bc.edge(idx).or_else(|| bc.first_color()).cloned());
                        s.border_color = col.map(BorderColors::Uniform);
                    }
                });
            }
        },
    )
    .key("style-border-mode-bar")
    .label("Border mode")
    .size(ControlSize::Small)
    .theme(theme)
    .build();

    let mut header_children: Vec<View> = vec![
        label("Border")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        mode_bar,
    ];

    if style.border_width.is_some() || style.border_color.is_some() {
        let doc_c = doc.clone();
        let id = node_id.to_string();
        header_children.push(
            widgets::button("Clear")
                .key("style-border-clear")
                .variant(UiButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click_event(move |_| {
                    doc_c.update_style(&id, |s| {
                        s.border_width = None;
                        s.border_color = None;
                    });
                    EventResult::Consume
                }),
        );
    }

    let header = hstack(header_children)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let mut rows = vec![header];

    if is_per_edge {
        let widths = style
            .border_width
            .as_ref()
            .map_or([0.0; 4], Edges::to_array);
        const EDGES: [(&str, &str); 4] = [
            ("Top", "top"),
            ("Right", "right"),
            ("Bottom", "bottom"),
            ("Left", "left"),
        ];
        for (i, (edge_label, side_slug)) in EDGES.into_iter().enumerate() {
            let num_state = cache
                .borrow_mut()
                .number_state(&format!("__style_border_w_{i}__"), widths[i]);
            let ni = widgets::number_input(&num_state)
                .key(format!("style-border-{side_slug}-w"))
                .size(ControlSize::Small)
                .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                .step(0.5)
                .precision(1)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |val: f32| {
                        let clamped = val.clamp(NON_NEGATIVE.min, NON_NEGATIVE.max);
                        doc.update_style(&id, move |s| {
                            let mut arr = s.border_width.as_ref().map_or([0.0; 4], Edges::to_array);
                            arr[i] = clamped;
                            s.border_width = Some(Edges::Individual {
                                top: arr[0],
                                right: arr[1],
                                bottom: arr[2],
                                left: arr[3],
                            });
                        });
                    }
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            let edge_color = style
                .border_color
                .as_ref()
                .and_then(|bc| bc.edge(i))
                .and_then(ColorValue::to_color)
                .unwrap_or(default_border_color);
            let sw_key = format!("__style_border_c_{i}__");
            let sw_state = cache.borrow_mut().swatch_state(&sw_key, edge_color);
            let sw = widgets::color_swatch(&sw_state)
                .key(format!("style-border-{side_slug}-color"))
                .label(format!("{edge_label} Border Color"))
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |color: Color| {
                        let cv = ColorValue::from_color(color);
                        doc.update_style(&id, move |s| {
                            s.border_color = BorderColors::with_edge(
                                s.border_color.as_ref(),
                                i,
                                Some(cv.clone()),
                            );
                            let mut arr = s.border_width.as_ref().map_or([0.0; 4], Edges::to_array);
                            if arr[i] <= 0.0 {
                                arr[i] = 1.0;
                            }
                            s.border_width = Some(Edges::Individual {
                                top: arr[0],
                                right: arr[1],
                                bottom: arr[2],
                                left: arr[3],
                            });
                        });
                    }
                })
                .build();

            let edge_lbl = label(edge_label)
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.width(46.0).flex_shrink(0.0));

            rows.push(
                hstack(vec![edge_lbl, ni, sw])
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            );
        }
    } else {
        let uniform_w = style.border_width.as_ref().map(Edges::prominent_value);
        let uniform_c = style
            .border_color
            .as_ref()
            .and_then(BorderColors::first_color)
            .cloned();
        rows.push(slider_row(
            doc,
            cache,
            node_id,
            "Border Width",
            "__style_border_width__",
            "style-border-width",
            uniform_w,
            0.0,
            (0.0, 10.0),
            NON_NEGATIVE,
            1,
            None,
            theme,
            |s, v| s.border_width = v.map(Edges::Uniform),
        ));
        rows.push(color_editor(
            doc,
            cache,
            node_id,
            "Border Color",
            &uniform_c,
            default_border_color,
            theme,
            |s, v| s.border_color = v.map(BorderColors::Uniform),
        ));
    }

    vstack(rows).gap(Space::Xs).build()
}

/// Select editor for NodeStyle enums — each option carries its own on_select action.
fn style_select_editor(
    cache: &Rc<RefCell<EditorCache>>,
    label_text: &str,
    options: Vec<SelectOption>,
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let sig = cache
        .borrow_mut()
        .enum_signal(&format!("__style_{label_text}__"), current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("__style_{label_text}_open__"), false);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let sel = select_items(&options, &sig, &open)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Returns whether a widget renders text that responds to Text style overrides.
fn widget_uses_text(widget: &Widget) -> bool {
    !matches!(
        widget,
        Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::ColorPicker
            | Widget::ProgressBar { .. }
            | Widget::Slider { .. }
            | Widget::Toolbar
            | Widget::StatusBar
    )
}

/// Counts active (non-default) overrides in each style subsection.
fn style_override_counts(style: &NodeStyle) -> [(&'static str, usize); 7] {
    let dim_count = [
        style.width.is_some(),
        style.height.is_some(),
        style.min_width.is_some(),
        style.min_height.is_some(),
        style.max_width.is_some(),
        style.max_height.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let spacing_count = usize::from(style.padding.is_some()) + usize::from(style.margin.is_some());
    let flex_count =
        usize::from(style.flex_grow.is_some()) + usize::from(style.flex_shrink.is_some());
    let visual_count = [
        style.opacity.is_some(),
        style.corner_radius.is_some(),
        style.border_width.is_some(),
        style.background.is_some(),
        style.border_color.is_some(),
        style.material.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let text_count = [
        style.text_tier.is_some(),
        style.font_size.is_some(),
        style.text_color.is_some(),
        style.font_weight.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let align_count =
        usize::from(style.align_items.is_some()) + usize::from(style.justify_content.is_some());
    let interaction_count = usize::from(style.disabled.is_some());

    [
        ("Dimensions", dim_count),
        ("Spacing", spacing_count),
        ("Flex", flex_count),
        ("Visual", visual_count),
        ("Text", text_count),
        ("Alignment", align_count),
        ("Interaction", interaction_count),
    ]
}

/// Style subsections that start expanded when a node is first selected:
/// any subsection that already carries a non-default override.
fn initial_expanded_style_sections(style: &NodeStyle) -> HashSet<&'static str> {
    style_override_counts(style)
        .into_iter()
        .filter(|&(_, count)| count > 0)
        .map(|(name, _)| name)
        .collect()
}

/// Collapsible style subsection backed by `disclosure_group_controlled` with an
/// optional trailing override-count badge.
fn collapsible_style_section(
    name: &'static str,
    override_count: usize,
    is_expanded: bool,
    expanded_signal: &Signal<HashSet<&'static str>>,
    theme: &dyn lumina_ui::theme::Theme,
    build_body: impl FnOnce() -> Vec<View>,
) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let body_view = if is_expanded {
        Some(
            vstack(build_body())
                .gap(Space::Sm)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        )
    } else {
        None
    };

    let sig = expanded_signal.clone();
    let mut group = disclosure_group_controlled(
        name,
        is_expanded,
        move || {
            sig.update(|set| {
                if set.contains(name) {
                    set.remove(name);
                } else {
                    set.insert(name);
                }
            });
        },
        move || body_view.unwrap_or_default(),
    )
    .theme(theme);

    if override_count > 0 {
        let badge = View::new()
            .style(
                Style::new()
                    .padding_left(Space::Px(5.0))
                    .padding_right(Space::Px(5.0))
                    .padding_top(Space::Px(1.0))
                    .padding_bottom(Space::Px(1.0))
                    .corner_radius(Radius::Px(4.0))
                    .background(tc.primary.with_alpha(0.18))
                    .pointer_events(false),
            )
            .child(
                label(override_count.to_string())
                    .font_size((small.size - 1.0).max(9.0))
                    .color(tc.primary)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
            );
        group = group.trailing(badge);
    }

    group.build()
}

/// Builds a Vec of SelectOption with on_select closures for an `Option<T>` NodeStyle field.
///
/// First option is always "Default" (sets field to None). Remaining options map
/// to specific enum variants.
fn make_enum_options<T: Copy + 'static>(
    doc: &DocRef,
    node_id: &str,
    variants: &[(&str, T)],
    updater: fn(&mut NodeStyle, Option<T>),
) -> Vec<SelectOption> {
    let mut opts = vec![select_option("Default").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            let id = id.clone();
            doc.update_style(&id, move |style| updater(style, None));
        }
    })];
    for &(name, value) in variants {
        opts.push(select_option(name).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| updater(style, Some(value)));
            }
        }));
    }
    opts
}

/// Lightweight Material picker row inside the Visual style section (§1.15).
///
/// Full material authoring lives in the dedicated Materials workspace view;
/// here the widget inspector keeps only a compact selector (`None`, project
/// materials, built-in presets, or `Inline`) plus quick actions:
/// - **Edit in Materials** — jumps to the Materials view with this material active
/// - **Detach** — copies a named/preset material into a widget-local inline copy
/// - **Save as Named** — promotes an inline material into `Project::materials`
#[allow(clippy::too_many_arguments)]
fn material_picker_row(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    screen_idx: usize,
    project: &Project,
    current: Option<&MaterialRef>,
    on_edit_material: Option<&EditMaterialCallback>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);

    let mut options: Vec<SelectOption> = Vec::new();
    let mut selected_idx = 0_usize;

    // 0: None
    options.push(select_option("None").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            let id = id.clone();
            doc.update_style(&id, |s| s.material = None);
        }
    }));

    // Named project materials
    for name in project.materials.keys() {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Named(n)) if n == name) {
            selected_idx = idx;
        }
        options.push(select_option(format!("{name} (Project)")).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            let mat_name = name.clone();
            move || {
                let id = id.clone();
                let mat_name = mat_name.clone();
                doc.update_style(&id, move |s| {
                    s.material = Some(MaterialRef::Named(mat_name));
                });
            }
        }));
    }

    // Built-in engine presets
    for &preset in MaterialPreset::ALL {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Preset(p)) if *p == preset) {
            selected_idx = idx;
        }
        options.push(select_option(preset.label()).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |s| {
                    s.material = Some(MaterialRef::Preset(preset));
                });
            }
        }));
    }

    // If this node currently holds an inline material, include it as the
    // active option so the select trigger reads cleanly.
    if matches!(current, Some(MaterialRef::Inline(_))) {
        selected_idx = options.len();
        options.push(select_option("Custom (Inline)"));
    }

    let sel_sig = cache
        .borrow_mut()
        .enum_signal("__style_material__", selected_idx);
    let open_sig = cache
        .borrow_mut()
        .bool_signal("__style_material_open__", false);

    let picker = select_items(&options, &sel_sig, &open_sig)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let mut children = vec![
        label("Material")
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        picker,
    ];

    if let Some(mat_ref) = current {
        let mut actions: Vec<View> = Vec::new();
        if let Some(on_edit) = on_edit_material {
            let cb = Rc::clone(on_edit);
            let mat_clone = mat_ref.clone();
            let id = node_id.to_string();
            actions.push(
                widgets::button("Edit in Materials")
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .on_click(move || cb(&mat_clone, screen_idx, &id)),
            );
        }

        match mat_ref {
            MaterialRef::Named(_) | MaterialRef::Preset(_) => {
                let resolved_cfg =
                    mat_ref.resolve_config(&project.materials, project.active_color_scheme());
                if let Some(cfg) = resolved_cfg {
                    let base_preset = match mat_ref {
                        MaterialRef::Preset(p) => Some(*p),
                        MaterialRef::Named(n) => {
                            project.materials.get(n).and_then(|d| d.base_preset)
                        }
                        MaterialRef::Inline(_) => None,
                    };
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    actions.push(
                        widgets::button("Detach")
                            .variant(widgets::ButtonVariant::Ghost)
                            .build()
                            .on_click(move || {
                                let id = id.clone();
                                let def = MaterialDef {
                                    config: cfg.clone(),
                                    base_preset,
                                };
                                doc.update_style(&id, move |s| {
                                    s.material = Some(MaterialRef::Inline(Box::new(def)));
                                });
                            }),
                    );
                }
            }
            MaterialRef::Inline(def) => {
                let project_sig = doc.project.clone();
                let undo = doc.undo.clone();
                let toasts = doc.toasts.clone();
                let id = node_id.to_string();
                let def = (**def).clone();
                actions.push(
                    widgets::button("Save as Named")
                        .variant(widgets::ButtonVariant::Ghost)
                        .build()
                        .on_click(move || {
                            let id = id.clone();
                            let def = def.clone();
                            edit::commit(&project_sig, &undo, &toasts, move |proj| {
                                let base = def
                                    .base_preset
                                    .map_or("Custom Material", MaterialPreset::label);
                                let name = unique_material_name(&proj.materials, base);
                                proj.materials.insert(name.clone(), def);
                                if let Some(screen) = proj.screens.get_mut(screen_idx)
                                    && let Some(node) = screen.root.find_node_mut(&id)
                                {
                                    node.style.material = Some(MaterialRef::Named(name));
                                }
                            });
                        }),
                );
            }
        }

        if !actions.is_empty() {
            children.push(
                hstack(actions)
                    .gap(Space::Xs)
                    .align(lumina::AlignItems::Center)
                    .build(),
            );
        }
    }

    vstack(children)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
fn build_style_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    screen_idx: usize,
    project: &Project,
    active_pole: crate::theme_editor::ThemePole,
    widget: &Widget,
    style: &NodeStyle,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
    on_edit_material: Option<&EditMaterialCallback>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let app_tc = crate::design_lint::project_active_theme_colors(project, active_pole);
    let contrast_info =
        crate::design_lint::evaluate_node_contrast(project, screen_idx, node_id, active_pole);
    let counts = style_override_counts(style);
    let count_of = |name: &str| {
        counts
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |&(_, c)| c)
    };
    let mut items = Vec::new();

    // ── Dimensions ──────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Dimensions",
        count_of("Dimensions"),
        expanded.contains("Dimensions"),
        expanded_signal,
        theme,
        || {
            [
                (
                    "Width",
                    &style.width,
                    NodeStyle::set_width as fn(&mut NodeStyle, Option<Dimension>),
                ),
                ("Height", &style.height, NodeStyle::set_height as _),
                ("Min Width", &style.min_width, NodeStyle::set_min_width as _),
                (
                    "Min Height",
                    &style.min_height,
                    NodeStyle::set_min_height as _,
                ),
                ("Max Width", &style.max_width, NodeStyle::set_max_width as _),
                (
                    "Max Height",
                    &style.max_height,
                    NodeStyle::set_max_height as _,
                ),
            ]
            .into_iter()
            .map(|(name, value, updater)| {
                dimension_editor(doc, cache, node_id, name, value, theme, updater)
            })
            .collect()
        },
    ));

    // ── Spacing ─────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Spacing",
        count_of("Spacing"),
        expanded.contains("Spacing"),
        expanded_signal,
        theme,
        || {
            vec![
                edges_editor(
                    doc,
                    cache,
                    node_id,
                    "Padding",
                    &style.padding,
                    theme,
                    |s, v| s.padding = v,
                ),
                edges_editor(
                    doc,
                    cache,
                    node_id,
                    "Margin",
                    &style.margin,
                    theme,
                    |s, v| s.margin = v,
                ),
            ]
        },
    ));

    // ── Flex ────────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Flex",
        count_of("Flex"),
        expanded.contains("Flex"),
        expanded_signal,
        theme,
        || {
            vec![
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Flex Grow",
                    "__style_flex_grow__",
                    "style-flex-grow",
                    style.flex_grow,
                    0.0,
                    (0.0, 10.0),
                    NON_NEGATIVE,
                    1,
                    None,
                    theme,
                    |s, v| s.flex_grow = v,
                ),
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Flex Shrink",
                    "__style_flex_shrink__",
                    "style-flex-shrink",
                    style.flex_shrink,
                    1.0,
                    (0.0, 10.0),
                    NON_NEGATIVE,
                    1,
                    None,
                    theme,
                    |s, v| s.flex_shrink = v,
                ),
            ]
        },
    ));

    // ── Visual ──────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Visual",
        count_of("Visual"),
        expanded.contains("Visual"),
        expanded_signal,
        theme,
        || {
            let full_radius = Radius::Full.resolve(&lumina::RadiusScale::default());
            let is_full_radius = style
                .corner_radius
                .is_some_and(|r| (r - full_radius).abs() < 0.01);
            let full_radius_btn = widgets::button("Full")
                .key("style-corner-radius-full")
                .variant(if is_full_radius {
                    widgets::ButtonVariant::Secondary
                } else {
                    widgets::ButtonVariant::Ghost
                })
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |_| {
                        doc.update_style(&id, move |s| {
                            s.corner_radius = if is_full_radius {
                                None
                            } else {
                                Some(full_radius)
                            };
                        });
                        EventResult::Consume
                    }
                });
            let mut visual_rows = vec![
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Opacity",
                    "__style_opacity__",
                    "style-opacity",
                    style.opacity,
                    1.0,
                    (0.0, 1.0),
                    UNIT,
                    2,
                    None,
                    theme,
                    |s, v| s.opacity = v,
                ),
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Corner Radius",
                    "__style_corner_radius__",
                    "style-corner-radius",
                    style.corner_radius,
                    0.0,
                    (0.0, 64.0),
                    NON_NEGATIVE,
                    1,
                    Some(full_radius_btn),
                    theme,
                    |s, v| s.corner_radius = v,
                ),
                color_editor(
                    doc,
                    cache,
                    node_id,
                    "Background",
                    &style.background,
                    app_tc.surface,
                    theme,
                    |s, v| s.background = v,
                ),
            ];
            if style.background.is_some()
                && let Some(ref info) = contrast_info
            {
                visual_rows.push(inline_contrast_badge(doc, info, true, theme));
            }
            visual_rows.push(border_editor(
                doc,
                cache,
                node_id,
                style,
                app_tc.border,
                theme,
            ));
            visual_rows.push(material_picker_row(
                doc,
                cache,
                node_id,
                screen_idx,
                project,
                style.material.as_ref(),
                on_edit_material,
                theme,
            ));
            visual_rows
        },
    ));

    // ── Text (only on text-bearing widgets, or if already overridden) ───
    let text_count = count_of("Text");
    if widget_uses_text(widget) || text_count > 0 {
        items.push(collapsible_style_section(
            "Text",
            text_count,
            expanded.contains("Text"),
            expanded_signal,
            theme,
            || {
                let tier_variants: Vec<(&str, DescTextTier)> =
                    DescTextTier::ALL.iter().map(|&t| (t.label(), t)).collect();
                let tier_select = style_select_editor(
                    cache,
                    "Text Tier",
                    make_enum_options(doc, node_id, &tier_variants, |s, v| s.text_tier = v),
                    style
                        .text_tier
                        .and_then(|t| DescTextTier::ALL.iter().position(|&c| c == t))
                        .map_or(0, |i| i + 1),
                    theme,
                );
                let tier_size = style
                    .text_tier
                    .map_or(14.0, |t| theme.text_style(t.into()).size);
                let fs_val = style.font_size.unwrap_or(tier_size);
                let fs_num = cache
                    .borrow_mut()
                    .number_state("__style_font_size__", fs_val);
                let small = theme.text_style(TextTier::Caption);
                let mut fs_header = vec![
                    label("Font Size")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                ];
                if style.font_size.is_some() {
                    fs_header.push(close_icon_btn("Clear Font Size", theme).on_click_event({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |_| {
                            doc.update_style(&id, |s| s.font_size = None);
                            EventResult::Consume
                        }
                    }));
                }
                let font_size = vstack(vec![
                    hstack(fs_header)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                    widgets::number_input(&fs_num)
                        .size(ControlSize::Small)
                        .range(FONT_SIZE.min, FONT_SIZE.max)
                        .precision(1)
                        .step(1.0)
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            move |val: f32| {
                                doc.update_style(&id, move |s| {
                                    s.font_size = if (val - tier_size).abs() < 0.001 {
                                        None
                                    } else {
                                        Some(val)
                                    };
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Xs)
                .build();
                let text_color = color_editor(
                    doc,
                    cache,
                    node_id,
                    "Text Color",
                    &style.text_color,
                    app_tc.text,
                    theme,
                    |s, v| s.text_color = v,
                );
                let font_weight = style_select_editor(
                    cache,
                    "Font Weight",
                    make_enum_options(
                        doc,
                        node_id,
                        &[
                            ("Normal", DescFontWeight::Normal),
                            ("Bold", DescFontWeight::Bold),
                        ],
                        |s, v| s.font_weight = v,
                    ),
                    match &style.font_weight {
                        None => 0,
                        Some(DescFontWeight::Normal) => 1,
                        Some(DescFontWeight::Bold) => 2,
                    },
                    theme,
                );
                let mut text_rows = vec![tier_select, font_size, text_color];
                if let Some(ref info) = contrast_info {
                    text_rows.push(inline_contrast_badge(doc, info, true, theme));
                }
                text_rows.push(font_weight);
                text_rows
            },
        ));
    }

    // ── Alignment (containers only, or if already overridden) ───────────
    let align_count = count_of("Alignment");
    if widget.is_container() || align_count > 0 {
        items.push(collapsible_style_section(
            "Alignment",
            align_count,
            expanded.contains("Alignment"),
            expanded_signal,
            theme,
            || {
                vec![
                    style_select_editor(
                        cache,
                        "Align Items",
                        make_enum_options(
                            doc,
                            node_id,
                            &[
                                ("Start", AlignItems::Start),
                                ("Center", AlignItems::Center),
                                ("End", AlignItems::End),
                                ("Stretch", AlignItems::Stretch),
                            ],
                            |s, v| s.align_items = v,
                        ),
                        match &style.align_items {
                            None => 0,
                            Some(AlignItems::Start) => 1,
                            Some(AlignItems::Center) => 2,
                            Some(AlignItems::End) => 3,
                            Some(AlignItems::Stretch) => 4,
                        },
                        theme,
                    ),
                    style_select_editor(
                        cache,
                        "Justify Content",
                        make_enum_options(
                            doc,
                            node_id,
                            &[
                                ("Start", JustifyContent::Start),
                                ("Center", JustifyContent::Center),
                                ("End", JustifyContent::End),
                                ("Space Between", JustifyContent::SpaceBetween),
                                ("Space Around", JustifyContent::SpaceAround),
                                ("Space Evenly", JustifyContent::SpaceEvenly),
                            ],
                            |s, v| s.justify_content = v,
                        ),
                        match &style.justify_content {
                            None => 0,
                            Some(JustifyContent::Start) => 1,
                            Some(JustifyContent::Center) => 2,
                            Some(JustifyContent::End) => 3,
                            Some(JustifyContent::SpaceBetween) => 4,
                            Some(JustifyContent::SpaceAround) => 5,
                            Some(JustifyContent::SpaceEvenly) => 6,
                        },
                        theme,
                    ),
                ]
            },
        ));
    }

    // ── Interaction ─────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Interaction",
        count_of("Interaction"),
        expanded.contains("Interaction"),
        expanded_signal,
        theme,
        || {
            let disabled_val = style.disabled.unwrap_or(false);
            vec![
                widgets::checkbox(disabled_val, "Disabled")
                    .build()
                    .on_click_event({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let new_val = !disabled_val;
                        move |_| {
                            doc.update_style(&id, move |s| {
                                s.disabled = if new_val { Some(true) } else { None };
                            });
                            EventResult::Consume
                        }
                    }),
            ]
        },
    ));

    items
}

// =============================================================================
// Repeater Editors
// =============================================================================

fn build_repeater_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    repeater: Option<&RepeaterBinding>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let mut items = Vec::new();

    let enabled = repeater.is_some();

    // Toggle: "Repeats over collection"
    items.push(
        widgets::checkbox(enabled, "Repeats over collection")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    let new_val = !enabled;
                    doc.update_node(&id, move |node| {
                        node.repeater = if new_val {
                            Some(RepeaterBinding::default())
                        } else {
                            None
                        };
                    });
                    EventResult::Consume
                }
            }),
    );

    // When enabled, show the binding fields
    if let Some(binding) = repeater {
        // Collection path
        let coll_state = cache
            .borrow_mut()
            .text_state("__repeater_collection__", &binding.collection);
        items.push(
            vstack(vec![
                label("Collection")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&coll_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.collection = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Item variable name
        let var_state = cache
            .borrow_mut()
            .text_state("__repeater_item_var__", &binding.item_var);
        items.push(
            vstack(vec![
                label("Item Variable")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&var_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.item_var = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Preview count
        let count_num = cache
            .borrow_mut()
            .number_state("__repeater_sample_count__", binding.sample_count as f32);
        items.push(
            vstack(vec![
                label("Preview Count")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                widgets::number_input(&count_num)
                    .range(1.0, PREVIEW_COUNT.max)
                    .step(1.0)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |val: f32| {
                            let count = val as usize;
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_count = count;
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Key field (optional)
        let key_state = cache
            .borrow_mut()
            .text_state("__repeater_key__", binding.key.as_deref().unwrap_or(""));
        items.push(
            vstack(vec![
                label("Key Field (optional)")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&key_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.key = if text.is_empty() {
                                        None
                                    } else {
                                        Some(text.clone())
                                    };
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Collapsible JSON Sample Data editor (§1.13)
        let sample_open = cache
            .borrow_mut()
            .persistent_bool("__repeater_sample_open__", binding.sample_data.is_some());
        let initial_json = binding
            .sample_data
            .as_ref()
            .and_then(|d| serde_json::to_string_pretty(d).ok())
            .unwrap_or_default();
        let sample_state = cache
            .borrow_mut()
            .draft_text_state("__repeater_sample_data__", &initial_json);
        let sample_err = cache.borrow_mut().error_signal("__repeater_sample_err__");
        let caption = theme.text_style(TextTier::Caption);

        let mut sample_body: Vec<View> = vec![
            widgets::text_area(&sample_state)
                .key(format!("repeater-sample-json-{node_id}"))
                .placeholder("[{\"id\": \"1\", \"name\": \"Item 1\"}]")
                .rows(8)
                .build(),
        ];
        if let Some(err_msg) = sample_err.get() {
            sample_body.push(label(&err_msg).typography(caption).color(tc.error).build());
        }
        let mut btn_row = vec![
            button("Apply JSON")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let state = sample_state.clone();
                    let err_sig = sample_err.clone();
                    move || {
                        let raw = state.get_untracked();
                        let trimmed = raw.trim();
                        if trimmed.is_empty() {
                            err_sig.set(None);
                            doc.update_node(&id, |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_data = None;
                                }
                            });
                            return;
                        }
                        match serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
                            Ok(arr) => {
                                err_sig.set(None);
                                doc.update_node(&id, move |node| {
                                    if let Some(r) = &mut node.repeater {
                                        if arr.is_empty() {
                                            r.sample_data = None;
                                        } else {
                                            r.sample_count =
                                                arr.len().clamp(1, PREVIEW_COUNT.max as usize);
                                            r.sample_data = Some(arr.clone());
                                        }
                                    }
                                });
                            }
                            Err(e) => {
                                err_sig.set(Some(format!("Expected JSON array: {e}")));
                            }
                        }
                    }
                }),
        ];
        if binding.sample_data.is_some() {
            btn_row.push(
                button("Clear")
                    .variant(UiButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .on_click({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let state = sample_state.clone();
                        let err_sig = sample_err.clone();
                        move || {
                            state.set("");
                            err_sig.set(None);
                            doc.update_node(&id, |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_data = None;
                                }
                            });
                        }
                    }),
            );
        }
        sample_body.push(
            hstack(btn_row)
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build(),
        );
        let sample_title = match binding.sample_data.as_ref().filter(|d| !d.is_empty()) {
            Some(items) => format!("Sample Data ({})", items.len()),
            None => "Sample Data (JSON)".to_string(),
        };
        items.push(section_disclosure(
            &sample_title,
            &sample_open,
            sample_body,
            theme,
        ));
    }

    items
}

// =============================================================================
// Tooltip Editors (§1.20)
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_tooltip_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    tooltip: Option<&TooltipConfig>,
    auto_shortcut: Option<String>,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();

    let current_text = tooltip.map(|t| t.text.as_str()).unwrap_or("");
    let current_shortcut = tooltip.and_then(|t| t.shortcut.as_deref()).unwrap_or("");
    let current_placement = tooltip.map(|t| t.placement).unwrap_or_default();

    // Tooltip text
    let text_state = cache
        .borrow_mut()
        .text_state("__tooltip_text__", current_text);
    items.push(
        vstack(vec![
            label("Message")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            text_input(&text_state)
                .placeholder("Hover tooltip text\u{2026}")
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let auto_sc = auto_shortcut.clone();
                    move |new_text: &str| {
                        let text = new_text.to_string();
                        let auto_sc = auto_sc.clone();
                        doc.update_node(&id, move |node| {
                            if text.is_empty()
                                && node
                                    .tooltip
                                    .as_ref()
                                    .and_then(|t| t.shortcut.as_deref())
                                    .unwrap_or("")
                                    .is_empty()
                            {
                                node.tooltip = None;
                            } else {
                                let was_none = node.tooltip.is_none();
                                let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                                cfg.text = text.clone();
                                if was_none && cfg.shortcut.is_none() {
                                    cfg.shortcut = auto_sc;
                                }
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Shortcut hint
    let sc_state = cache
        .borrow_mut()
        .text_state("__tooltip_shortcut__", current_shortcut);
    let mut sc_header_items = vec![
        label("Shortcut Hint")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
    ];
    if current_shortcut.is_empty()
        && let Some(ref hint_sc) = auto_shortcut
    {
        let hint_clone = hint_sc.clone();
        sc_header_items.push(
            button(format!("Use {hint_sc}"))
                .variant(UiButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move || {
                        let sc = hint_clone.clone();
                        doc.update_node(&id, move |node| {
                            let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                            cfg.shortcut = Some(sc);
                        });
                    }
                }),
        );
    }
    items.push(
        vstack(vec![
            hstack(sc_header_items)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            text_input(&sc_state)
                .placeholder("e.g. \u{2318}S")
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |new_sc: &str| {
                        let sc = new_sc.trim().to_string();
                        doc.update_node(&id, move |node| {
                            if sc.is_empty() {
                                if let Some(cfg) = &mut node.tooltip {
                                    cfg.shortcut = None;
                                    if cfg.text.is_empty() {
                                        node.tooltip = None;
                                    }
                                }
                            } else {
                                let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                                cfg.shortcut = Some(sc.clone());
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Placement picker
    let placement_idx = TooltipPlacement::ALL
        .iter()
        .position(|p| *p == current_placement)
        .unwrap_or(0);
    let placement_sig = cache
        .borrow_mut()
        .enum_signal("__tooltip_placement__", placement_idx);
    let placement_open = cache
        .borrow_mut()
        .bool_signal("__tooltip_placement_open__", false);
    let placement_opts: Vec<SelectOption> = TooltipPlacement::ALL
        .iter()
        .map(|&placement| {
            let doc = doc.clone();
            let id = node_id.to_string();
            select_option(placement.label()).on_select(move || {
                doc.update_node(&id, move |node| {
                    let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                    cfg.placement = placement;
                });
            })
        })
        .collect();
    items.push(
        vstack(vec![
            label("Placement")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            select_items(&placement_opts, &placement_sig, &placement_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Inline themed preview & Clear action when configured
    if let Some(cfg) = tooltip.filter(|t| t.is_active()) {
        let preview_bubble = Tooltip::preview_view(&cfg.text, cfg.shortcut.as_deref(), app_theme);
        let preview_box = View::new()
            .key("inspector-tooltip-preview")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Sm)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .row()
                    .align(lumina::AlignItems::Center)
                    .justify(lumina::JustifyContent::Center),
            )
            .child(preview_bubble);

        items.push(
            vstack(vec![
                hstack(vec![
                    label("Preview")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    button("Clear")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .build()
                        .on_click({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            move || {
                                doc.update_node(&id, |node| {
                                    node.tooltip = None;
                                });
                            }
                        }),
                ])
                .build()
                .with_style(|s| s.width_percent(100.0)),
                preview_box,
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    items
}

// =============================================================================
// Accessibility Editors (Phase 4)
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_accessibility_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    node: &WidgetNode,
    shortcut_hint: Option<&str>,
    adjacent_label: Option<&str>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    use crate::a11y_audit::{synthesize_announcement, widget_is_natively_focusable};
    use crate::description::AccessibleRole;

    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();

    // Live Screen Reader Announcement preview
    let ann = synthesize_announcement(
        node,
        &node.widget,
        &node.style,
        shortcut_hint,
        None,
        adjacent_label,
    );
    let preview_border = if ann.missing_label || ann.missing_role {
        tc.warning.with_alpha(0.65)
    } else {
        tc.border
    };
    let preview_bg = if ann.missing_label || ann.missing_role {
        tc.warning.with_alpha(0.08)
    } else {
        tc.surface_elevated
    };
    items.push(
        View::new()
            .key("inspector-a11y-sr-preview")
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .padding(Space::Sm)
                    .gap(Space::Px(3.0))
                    .background(preview_bg)
                    .border(1.0, preview_border)
                    .corner_radius(Radius::Sm),
            )
            .children(vec![
                label(if ann.missing_label || ann.missing_role {
                    "Screen Reader Preview \u{00B7} Needs Attention"
                } else {
                    "Screen Reader Preview"
                })
                .typography(small)
                .color(if ann.missing_label || ann.missing_role {
                    tc.warning
                } else {
                    tc.text_secondary
                })
                .weight(FontWeight::SemiBold)
                .build(),
                label(format!("\"{}\"", ann.spoken))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]),
    );

    // Accessible Label override
    let current_label = node.accessibility.label.as_deref().unwrap_or("");
    let label_state = cache
        .borrow_mut()
        .text_state("__a11y_label__", current_label);
    items.push(
        vstack(vec![
            label("Accessible Label")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            text_input(&label_state)
                .size(ControlSize::Small)
                .placeholder("Override screen reader name\u{2026}")
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |new_text: &str| {
                        let trimmed = new_text.trim().to_string();
                        doc.update_node(&id, move |n| {
                            n.accessibility.label =
                                (!trimmed.is_empty()).then_some(trimmed.clone());
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Semantic Role override
    let current_role_idx = node
        .accessibility
        .role
        .and_then(|r| AccessibleRole::ALL.iter().position(|cand| *cand == r))
        .map(|i| i + 1)
        .unwrap_or(0);
    let role_sig = cache
        .borrow_mut()
        .enum_signal("__a11y_role__", current_role_idx);
    let role_open = cache.borrow_mut().bool_signal("__a11y_role_open__", false);
    let mut role_options = vec![select_option("Auto (from widget)").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            doc.update_node(&id, |n| {
                n.accessibility.role = None;
            });
        }
    })];
    for role in AccessibleRole::ALL {
        let doc = doc.clone();
        let id = node_id.to_string();
        role_options.push(select_option(role.label()).on_select(move || {
            doc.update_node(&id, move |n| {
                n.accessibility.role = Some(role);
            });
        }));
    }
    items.push(
        vstack(vec![
            label("Semantic Role")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            select_items(&role_options, &role_sig, &role_open)
                .size(ControlSize::Small)
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Extended Description
    let current_desc = node.accessibility.description.as_deref().unwrap_or("");
    let desc_state = cache.borrow_mut().text_state("__a11y_desc__", current_desc);
    items.push(
        vstack(vec![
            label("Description")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            text_input(&desc_state)
                .size(ControlSize::Small)
                .placeholder("Extra context announced after role\u{2026}")
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |new_text: &str| {
                        let trimmed = new_text.trim().to_string();
                        doc.update_node(&id, move |n| {
                            n.accessibility.description =
                                (!trimmed.is_empty()).then_some(trimmed.clone());
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Decorative / Hide from Screen Readers
    let hidden_sig = Signal::new(node.accessibility.hidden);
    items.push(
        widgets::toggle(&hidden_sig, "Hide from Screen Readers")
            .theme(theme)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let sig = hidden_sig.clone();
                move |checked: bool| {
                    sig.set(checked);
                    doc.update_node(&id, move |n| {
                        n.accessibility.hidden = checked;
                    });
                }
            })
            .build(),
    );

    // Keyboard Focusable toggle (for non-natively-focusable widgets like clickable Panels)
    if !widget_is_natively_focusable(&node.widget) {
        let focus_sig = Signal::new(node.accessibility.focusable);
        items.push(
            widgets::toggle(&focus_sig, "Keyboard Focusable")
                .theme(theme)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let sig = focus_sig.clone();
                    move |checked: bool| {
                        sig.set(checked);
                        doc.update_node(&id, move |n| {
                            n.accessibility.focusable = checked;
                        });
                    }
                })
                .build(),
        );
    }

    items
}

// =============================================================================
// Validation Editors (§1.21)
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_validation_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    widget: &Widget,
    rules: &[ValidationRule],
    trigger: ValidationTrigger,
    error_preview_nodes: &Signal<HashSet<String>>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();

    // Design-time error state preview toggle on canvas
    if !rules.is_empty() {
        let preview_on = error_preview_nodes.get().contains(node_id);
        items.push(
            widgets::checkbox(preview_on, "Preview error state")
                .build()
                .key("inspector-validation-error-preview")
                .on_click_event({
                    let sig = error_preview_nodes.clone();
                    let id = node_id.to_string();
                    move |_| {
                        sig.update(|set| {
                            if !set.remove(&id) {
                                set.insert(id.clone());
                            }
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    // Individual rule cards
    for (idx, rule) in rules.iter().enumerate() {
        let mut card_items: Vec<View> = Vec::new();

        // Header row: rule type picker + remove button
        let type_idx = rule.rule.picker_index();
        let type_sig = cache
            .borrow_mut()
            .enum_signal(&format!("__val_type_{idx}__"), type_idx);
        let type_open = cache
            .borrow_mut()
            .bool_signal(&format!("__val_type_open_{idx}__"), false);
        let type_opts: Vec<SelectOption> = ValidationType::PICKER_LABELS
            .iter()
            .enumerate()
            .map(|(opt_idx, &opt_label)| {
                let doc = doc.clone();
                let id = node_id.to_string();
                select_option(opt_label).on_select(move || {
                    doc.update_node(&id, move |node| {
                        if let Some(existing) = node.validation.get_mut(idx) {
                            let prev_default = existing.rule.default_message();
                            let new_type = ValidationType::from_picker_index(opt_idx);
                            let next_default = new_type.default_message();
                            if existing.message.is_empty() || existing.message == prev_default {
                                existing.message = next_default;
                            }
                            existing.rule = new_type;
                        }
                    });
                })
            })
            .collect();

        let type_select = select_items(&type_opts, &type_sig, &type_open)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let remove_btn = close_icon_btn("Remove rule", theme)
            .on_click({
                let doc = doc.clone();
                let id = node_id.to_string();
                let preview_sig = error_preview_nodes.clone();
                move || {
                    let preview_sig = preview_sig.clone();
                    let target_id = id.clone();
                    doc.update_node(&id, move |node| {
                        if idx < node.validation.len() {
                            node.validation.remove(idx);
                        }
                        if node.validation.is_empty() {
                            preview_sig.update(|set| {
                                set.remove(&target_id);
                            });
                        }
                    });
                }
            })
            .label("Remove validation rule");

        card_items.push(
            hstack(vec![type_select, remove_btn])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );

        // Rule-specific parameter editor
        match &rule.rule {
            ValidationType::MinLength { min } => {
                let min_num = cache
                    .borrow_mut()
                    .number_state(&format!("__val_min_len_{idx}__"), *min as f32);
                card_items.push(
                    hstack(vec![
                        label("Min chars")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        spacer().into(),
                        widgets::number_input(&min_num)
                            .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                            .step(1.0)
                            .width(88.0)
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                move |val: f32| {
                                    let min_val = val.max(0.0).round() as usize;
                                    doc.update_node(&id, move |node| {
                                        if let Some(r) = node.validation.get_mut(idx) {
                                            let prev_def = r.rule.default_message();
                                            r.rule = ValidationType::MinLength { min: min_val };
                                            if r.message == prev_def {
                                                r.message = r.rule.default_message();
                                            }
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                );
            }
            ValidationType::MaxLength { max } => {
                let max_num = cache
                    .borrow_mut()
                    .number_state(&format!("__val_max_len_{idx}__"), *max as f32);
                card_items.push(
                    hstack(vec![
                        label("Max chars")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        spacer().into(),
                        widgets::number_input(&max_num)
                            .range(1.0, NON_NEGATIVE.max)
                            .step(1.0)
                            .width(88.0)
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                move |val: f32| {
                                    let max_val = val.max(1.0).round() as usize;
                                    doc.update_node(&id, move |node| {
                                        if let Some(r) = node.validation.get_mut(idx) {
                                            let prev_def = r.rule.default_message();
                                            r.rule = ValidationType::MaxLength { max: max_val };
                                            if r.message == prev_def {
                                                r.message = r.rule.default_message();
                                            }
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                );
            }
            ValidationType::Pattern { pattern } => {
                let pat_state = cache
                    .borrow_mut()
                    .text_state(&format!("__val_pattern_{idx}__"), pattern);
                let mut pat_input = text_input(&pat_state)
                    .placeholder(r"^\S+@\S+\.\S+$")
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_pat: &str| {
                            let pat = new_pat.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = node.validation.get_mut(idx) {
                                    r.rule = ValidationType::Pattern {
                                        pattern: pat.clone(),
                                    };
                                }
                            });
                        }
                    });
                if !pattern.is_empty() && !lumina_ui::is_valid_regex(pattern) {
                    pat_input = pat_input.validation(lumina_ui::ValidationResult::Error(
                        "Invalid regular expression".into(),
                    ));
                }
                card_items.push(
                    vstack(vec![
                        label("Regex Pattern")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        pat_input.build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                );
            }
            ValidationType::Range { min, max } => {
                let min_num = cache
                    .borrow_mut()
                    .number_state(&format!("__val_range_min_{idx}__"), *min as f32);
                let max_num = cache
                    .borrow_mut()
                    .number_state(&format!("__val_range_max_{idx}__"), *max as f32);
                let min_col = vstack(vec![
                    label("Min")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    widgets::number_input(&min_num)
                        .range(NUMBER.min, NUMBER.max)
                        .step(1.0)
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            move |val: f32| {
                                let lo = f64::from(val);
                                doc.update_node(&id, move |node| {
                                    if let Some(r) = node.validation.get_mut(idx)
                                        && let ValidationType::Range { min, max } = &mut r.rule
                                    {
                                        let prev_def = ValidationType::Range {
                                            min: *min,
                                            max: *max,
                                        }
                                        .default_message();
                                        *min = lo;
                                        if *max < *min {
                                            *max = *min;
                                        }
                                        if r.message == prev_def {
                                            r.message = r.rule.default_message();
                                        }
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

                let max_col = vstack(vec![
                    label("Max")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    widgets::number_input(&max_num)
                        .range(NUMBER.min, NUMBER.max)
                        .step(1.0)
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            move |val: f32| {
                                let hi = f64::from(val);
                                doc.update_node(&id, move |node| {
                                    if let Some(r) = node.validation.get_mut(idx)
                                        && let ValidationType::Range { min, max } = &mut r.rule
                                    {
                                        let prev_def = ValidationType::Range {
                                            min: *min,
                                            max: *max,
                                        }
                                        .default_message();
                                        *max = hi;
                                        if *min > *max {
                                            *min = *max;
                                        }
                                        if r.message == prev_def {
                                            r.message = r.rule.default_message();
                                        }
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

                card_items.push(
                    hstack(vec![min_col, max_col])
                        .gap(Space::Sm)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }
            ValidationType::Required | ValidationType::Email | ValidationType::Url => {}
        }

        // Error message field
        let msg_state = cache
            .borrow_mut()
            .text_state(&format!("__val_msg_{idx}__"), &rule.message);
        card_items.push(
            vstack(vec![
                label("Error Message")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&msg_state)
                    .placeholder(rule.rule.default_message())
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_msg: &str| {
                            let msg = new_msg.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = node.validation.get_mut(idx) {
                                    r.message = msg.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        items.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Sm)
                        .padding(Space::Sm)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm),
                )
                .children(card_items),
        );
    }

    // "+ Add Rule" button
    let is_number_input = matches!(widget, Widget::NumberInput { .. });
    items.push(
        button("+ Add Rule")
            .variant(UiButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.width_percent(100.0))
            .on_click({
                let doc = doc.clone();
                let id = node_id.to_string();
                move || {
                    doc.update_node(&id, move |node| {
                        let has_required = node
                            .validation
                            .iter()
                            .any(|r| matches!(r.rule, ValidationType::Required));
                        let next_type = if !has_required {
                            ValidationType::Required
                        } else if is_number_input {
                            ValidationType::Range {
                                min: 0.0,
                                max: 100.0,
                            }
                        } else {
                            ValidationType::MinLength { min: 3 }
                        };
                        node.validation
                            .push(ValidationRule::with_default_message(next_type));
                    });
                }
            }),
    );

    // Trigger picker (shown once at least one rule exists)
    if !rules.is_empty() {
        let trig_idx = ValidationTrigger::ALL
            .iter()
            .position(|t| *t == trigger)
            .unwrap_or(1);
        let trig_sig = cache.borrow_mut().enum_signal("__val_trigger__", trig_idx);
        let trig_open = cache
            .borrow_mut()
            .bool_signal("__val_trigger_open__", false);
        let trig_opts: Vec<SelectOption> = ValidationTrigger::ALL
            .iter()
            .map(|&t| {
                let doc = doc.clone();
                let id = node_id.to_string();
                select_option(t.label()).on_select(move || {
                    doc.update_node(&id, move |node| {
                        node.validation_trigger = t;
                    });
                })
            })
            .collect();
        items.push(
            vstack(vec![
                label("Validate Trigger")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                select_items(&trig_opts, &trig_sig, &trig_open)
                    .theme(theme)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    items
}

// =============================================================================
// Node States Editors (§1.16)
// =============================================================================

fn build_states_editors(
    inspector: &InspectorState,
    owner: &WidgetNode,
    active_state: Option<&str>,
    discourage_nesting: bool,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    let body = theme.text_style(TextTier::Body);
    let owner_id = owner.id.0.clone();
    let mut items: Vec<View> = Vec::new();

    if discourage_nesting {
        items.push(
            label("Already inside a state variant \u{2014} avoid nesting states deeper than one level.")
                .typography(small)
                .color(tc.warning)
                .build(),
        );
    }

    // Default state row (always first, cannot be renamed or removed).
    {
        let is_active = active_state.is_none();
        let insp = inspector.clone();
        let oid = owner_id.clone();
        let row_bg = if is_active {
            tc.primary.with_alpha(0.14)
        } else {
            Color::TRANSPARENT
        };
        let row_border = if is_active {
            tc.primary.with_alpha(0.45)
        } else {
            tc.border.with_alpha(0.5)
        };
        let dot_color = if is_active {
            tc.primary
        } else {
            tc.text_secondary.with_alpha(0.4)
        };
        items.push(
            View::new()
                .key("inspector-state-row-default")
                .role(Role::Tab)
                .label("Default state")
                .style(
                    Style::new()
                        .row()
                        .width_percent(100.0)
                        .min_height(28.0)
                        .align(LuminaAlignItems::Center)
                        .gap(Space::Sm)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(row_bg)
                        .border(1.0, row_border)
                        .corner_radius(Radius::Md)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    tc.primary.with_alpha(0.18)
                } else {
                    tc.hover_overlay
                }))
                .children(vec![
                    View::new().style(
                        Style::new()
                            .size(7.0, 7.0)
                            .corner_radius(Radius::Full)
                            .background(dot_color)
                            .flex_shrink(0.0),
                    ),
                    label("Default")
                        .typography(body)
                        .color(if is_active { tc.primary } else { tc.text })
                        .weight(if is_active {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .build(),
                    spacer().into(),
                    label("base")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ])
                .on_click(move || insp.select_node_state(&oid, None)),
        );
    }

    // Named state rows.
    let renaming = inspector.renaming_state.get();
    for state_name in owner.states.keys() {
        let is_active = active_state == Some(state_name.as_str());
        let is_renaming = renaming
            .as_ref()
            .is_some_and(|(oid, old)| oid == &owner_id && old == state_name);

        if is_renaming {
            let insp_submit = inspector.clone();
            let insp_save = inspector.clone();
            let insp_cancel = inspector.clone();
            let insp_esc = inspector.clone();
            let oid_sub = owner_id.clone();
            let old_sub = state_name.clone();
            let oid_save = owner_id.clone();
            let old_save = state_name.clone();
            let rename_buf = inspector.rename_state_buf.clone();
            let rename_buf_save = inspector.rename_state_buf.clone();
            let rename_err = inspector.rename_state_error.get();

            let mut form: Vec<View> = vec![
                View::new()
                    .style(Style::new().width_percent(100.0))
                    .focusable(false)
                    .child(
                        text_input(&rename_buf)
                            .key("inspector-rename-state-input")
                            .placeholder("state_name")
                            .request_focus()
                            .on_submit(move |text: &str| {
                                match insp_submit.rename_node_state(&oid_sub, &old_sub, text) {
                                    Ok(()) => {
                                        insp_submit.renaming_state.set(None);
                                        insp_submit.rename_state_error.set(None);
                                    }
                                    Err(err) => insp_submit.rename_state_error.set(Some(err)),
                                }
                            })
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    )
                    .on_key_down(move |e: &KeyEvent| match e {
                        KeyEvent::Down {
                            key: Key::Escape, ..
                        } => {
                            insp_esc.renaming_state.set(None);
                            insp_esc.rename_state_error.set(None);
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }),
            ];
            if let Some(err) = rename_err {
                form.push(label(&err).typography(small).color(tc.error).build());
            }
            form.push(
                hstack(vec![
                    button("Save")
                        .variant(UiButtonVariant::Primary)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            let next = rename_buf_save.get();
                            match insp_save.rename_node_state(&oid_save, &old_save, &next) {
                                Ok(()) => {
                                    insp_save.renaming_state.set(None);
                                    insp_save.rename_state_error.set(None);
                                }
                                Err(err) => insp_save.rename_state_error.set(Some(err)),
                            }
                        }),
                    button("Cancel")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            insp_cancel.renaming_state.set(None);
                            insp_cancel.rename_state_error.set(None);
                        }),
                ])
                .gap(Space::Xs)
                .build(),
            );
            items.push(vstack(form).gap(Space::Xs).build().with_style(|s| {
                s.width_percent(100.0)
                    .padding(Space::Sm)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.primary.with_alpha(0.5))
                    .corner_radius(Radius::Md)
            }));
            continue;
        }

        let row_bg = if is_active {
            tc.primary.with_alpha(0.14)
        } else {
            Color::TRANSPARENT
        };
        let row_border = if is_active {
            tc.primary.with_alpha(0.45)
        } else {
            tc.border.with_alpha(0.5)
        };
        let dot_color = if is_active {
            tc.primary
        } else {
            tc.text_secondary.with_alpha(0.4)
        };
        let is_modified = owner.is_state_modified(state_name);

        let insp_sel = inspector.clone();
        let oid_sel = owner_id.clone();
        let sname_sel = state_name.clone();

        let insp_ren = inspector.clone();
        let oid_ren = owner_id.clone();
        let sname_ren = state_name.clone();

        let insp_del = inspector.clone();
        let oid_del = owner_id.clone();
        let sname_del = state_name.clone();

        let select_hit = View::new()
            .key(format!("inspector-state-row-{state_name}"))
            .role(Role::Tab)
            .label(format!("State {state_name}"))
            .style(
                Style::new()
                    .row()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(22.0)
                    .align(LuminaAlignItems::Center)
                    .gap(Space::Sm)
                    .cursor(CursorStyle::Pointer),
            )
            .children(vec![
                View::new().style(
                    Style::new()
                        .size(7.0, 7.0)
                        .corner_radius(Radius::Full)
                        .background(dot_color)
                        .flex_shrink(0.0),
                ),
                label(state_name)
                    .typography(body)
                    .color(if is_active { tc.primary } else { tc.text })
                    .weight(if is_active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .build(),
            ])
            .on_click(move || insp_sel.select_node_state(&oid_sel, Some(&sname_sel)));

        let rename_btn = button("Rename")
            .variant(UiButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .key(format!("inspector-state-rename-{state_name}"))
            .on_click(move || {
                insp_ren.adding_state.set(false);
                insp_ren.rename_state_buf.set(&sname_ren);
                insp_ren.rename_state_error.set(None);
                insp_ren
                    .renaming_state
                    .set(Some((oid_ren.clone(), sname_ren.clone())));
            });

        let remove_btn = close_icon_btn(format!("Remove state {state_name}"), theme)
            .key(format!("inspector-state-remove-{state_name}"))
            .on_click(move || {
                if is_modified {
                    insp_del
                        .pending_delete_state
                        .set(Some((oid_del.clone(), sname_del.clone())));
                    insp_del.delete_state_modal_visible.set(true);
                } else {
                    insp_del.remove_node_state(&oid_del, &sname_del);
                }
            });

        items.push(
            View::new()
                .style(
                    Style::new()
                        .row()
                        .width_percent(100.0)
                        .min_height(28.0)
                        .align(LuminaAlignItems::Center)
                        .gap(Space::Xs)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(row_bg)
                        .border(1.0, row_border)
                        .corner_radius(Radius::Md),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    tc.primary.with_alpha(0.18)
                } else {
                    tc.hover_overlay
                }))
                .children(vec![select_hit, rename_btn, remove_btn]),
        );
    }

    // Add State inline form or button.
    if inspector.adding_state.get() {
        let insp_sub = inspector.clone();
        let insp_add = inspector.clone();
        let insp_cancel = inspector.clone();
        let insp_esc = inspector.clone();
        let oid_sub = owner_id.clone();
        let oid_add = owner_id.clone();
        let buf = inspector.new_state_name.clone();
        let buf_add = inspector.new_state_name.clone();
        let err = inspector.new_state_error.get();

        let mut form: Vec<View> = vec![
            View::new()
                .style(Style::new().width_percent(100.0))
                .focusable(false)
                .child(
                    text_input(&buf)
                        .key("inspector-new-state-input")
                        .placeholder("e.g. loading, error, empty")
                        .request_focus()
                        .on_submit(move |text: &str| {
                            match insp_sub.add_node_state(&oid_sub, text) {
                                Ok(()) => {
                                    insp_sub.adding_state.set(false);
                                    insp_sub.new_state_error.set(None);
                                    insp_sub.new_state_name.set("");
                                }
                                Err(msg) => insp_sub.new_state_error.set(Some(msg)),
                            }
                        })
                        .theme(theme)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                )
                .on_key_down(move |e: &KeyEvent| match e {
                    KeyEvent::Down {
                        key: Key::Escape, ..
                    } => {
                        insp_esc.adding_state.set(false);
                        insp_esc.new_state_error.set(None);
                        EventResult::Consume
                    }
                    _ => EventResult::Propagate,
                }),
        ];
        if let Some(msg) = err {
            form.push(label(&msg).typography(small).color(tc.error).build());
        } else {
            form.push(
                label("Must be a valid Rust identifier (becomes an enum variant).")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }
        form.push(
            hstack(vec![
                button("Add")
                    .variant(UiButtonVariant::Primary)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .key("inspector-confirm-add-state-btn")
                    .on_click(move || {
                        let text = buf_add.get();
                        match insp_add.add_node_state(&oid_add, &text) {
                            Ok(()) => {
                                insp_add.adding_state.set(false);
                                insp_add.new_state_error.set(None);
                                insp_add.new_state_name.set("");
                            }
                            Err(msg) => insp_add.new_state_error.set(Some(msg)),
                        }
                    }),
                button("Cancel")
                    .variant(UiButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .on_click(move || {
                        insp_cancel.adding_state.set(false);
                        insp_cancel.new_state_error.set(None);
                    }),
            ])
            .gap(Space::Xs)
            .build(),
        );
        items.push(vstack(form).gap(Space::Xs).build().with_style(|s| {
            s.width_percent(100.0)
                .padding(Space::Sm)
                .background(tc.surface_elevated)
                .border(1.0, tc.border)
                .corner_radius(Radius::Md)
        }));
    } else {
        let insp = inspector.clone();
        items.push(
            button("+ Add State")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .key("inspector-add-state-btn")
                .with_style(|s| s.width_percent(100.0))
                .on_click(move || {
                    insp.renaming_state.set(None);
                    insp.new_state_name.set("");
                    insp.new_state_error.set(None);
                    insp.adding_state.set(true);
                }),
        );
    }

    items
}

// =============================================================================
// Event Editors
// =============================================================================

/// Available event names per widget type.
fn available_events(widget: &Widget) -> &'static [&'static str] {
    match widget {
        Widget::Button { .. } | Widget::Chip { .. } | Widget::IconButton { .. } => &["on_click"],
        Widget::Checkbox { .. } | Widget::Toggle { .. } | Widget::RadioGroup { .. } => {
            &["on_change"]
        }
        Widget::Select { .. } => &["on_change"],
        // Only the single-line field has a submit: a text area's Return inserts
        // a newline, and a number input commits through `on_change`.
        Widget::TextInput { .. } => &["on_submit", "on_change"],
        Widget::TextArea { .. } | Widget::NumberInput { .. } => &["on_change"],
        Widget::Tabs { .. } => &["on_change"],
        Widget::Slider { .. } => &["on_change"],
        Widget::Breadcrumb { .. } => &["on_navigate"],
        Widget::ListView { .. } | Widget::TreeView { .. } | Widget::Table { .. } => &["on_select"],
        Widget::Menu { .. } => &["on_select"],
        _ => &[],
    }
}

// Internal event-editor builder: each argument is a distinct piece of
// per-widget context; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn build_event_editors(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    events: &std::collections::BTreeMap<String, EventAction>,
    widget: &Widget,
    enclosing_repeater: Option<&RepeaterBinding>,
    proj: &Project,
    screen_names: &[String],
    active_screen_idx: usize,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let is_adaptive = proj.is_adaptive();
    let default_transition = proj.default_transition;
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();
    let avail = available_events(widget);

    // Default navigation target when switching an event to NavigateTo:
    // prefer the first screen other than the active one, else screen 0.
    let default_target_screen = screen_names
        .iter()
        .enumerate()
        .find(|&(i, _)| i != active_screen_idx)
        .or_else(|| screen_names.first().map(|s| (0, s)))
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| "Main".to_string());

    // Default overlay target when switching an event to PresentOverlay:
    // prefer the first overlay screen other than the active one, else any other screen.
    let default_overlay_screen = proj
        .screens
        .iter()
        .enumerate()
        .find(|&(i, s)| i != active_screen_idx && s.is_overlay())
        .or_else(|| {
            proj.screens
                .iter()
                .enumerate()
                .find(|(_, s)| s.is_overlay())
        })
        .map(|(_, s)| s.name.clone())
        .unwrap_or_else(|| default_target_screen.clone());

    // Show interactive editors for existing event bindings
    for (event_name, action) in events {
        let mut card_children: Vec<View> = Vec::new();

        // Card header: event name + remove button
        let header_row = hstack(vec![
            label(event_name)
                .typography(small)
                .color(tc.text)
                .weight(FontWeight::Medium)
                .build(),
            spacer().into(),
            close_icon_btn(format!("Remove {event_name}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move |_| {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        node.events.remove(&ev);
                    });
                    EventResult::Consume
                }
            }),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
        card_children.push(header_row);

        // Action kind selector: Handler / Navigate / Back / Present Overlay / Dismiss Overlay / Toggle Light / Dark
        let kind_idx = match action {
            EventAction::Handler { .. } => 0usize,
            EventAction::NavigateTo { .. } => 1,
            EventAction::NavigateBack => 2,
            EventAction::PresentOverlay { .. } => 3,
            EventAction::DismissOverlay => 4,
            EventAction::ToggleColorScheme => 5,
        };
        let kind_sig = cache
            .borrow_mut()
            .enum_signal(&format!("__ev_kind_{event_name}__"), kind_idx);
        let kind_open = cache
            .borrow_mut()
            .bool_signal(&format!("__ev_kind_open_{event_name}__"), false);
        let mut kind_options = vec![
            select_option("Handler").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::Handler { .. })) {
                            node.events.insert(ev, EventAction::handler("Action"));
                        }
                    });
                }
            }),
            select_option("Navigate to Screen").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                let target = default_target_screen.clone();
                move || {
                    let ev = ev.clone();
                    let target = target.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::NavigateTo { .. })) {
                            node.events.insert(ev, EventAction::navigate_to(&target));
                        }
                    });
                }
            }),
            select_option("Navigate Back").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::NavigateBack)) {
                            node.events.insert(ev, EventAction::navigate_back());
                        }
                    });
                }
            }),
            select_option("Present Overlay").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                let target = default_overlay_screen.clone();
                move || {
                    let ev = ev.clone();
                    let target = target.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(
                            node.events.get(&ev),
                            Some(EventAction::PresentOverlay { .. })
                        ) {
                            node.events
                                .insert(ev, EventAction::present_overlay(&target));
                        }
                    });
                }
            }),
            select_option("Dismiss Overlay").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::DismissOverlay)) {
                            node.events.insert(ev, EventAction::dismiss_overlay());
                        }
                    });
                }
            }),
        ];
        if is_adaptive || matches!(action, EventAction::ToggleColorScheme) {
            kind_options.push(select_option("Toggle Light / Dark").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::ToggleColorScheme)) {
                            node.events.insert(ev, EventAction::toggle_color_scheme());
                        }
                    });
                }
            }));
        }
        card_children.push(
            select_items(&kind_options, &kind_sig, &kind_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );

        // Kind-specific controls
        match action {
            EventAction::Handler { name, item_args } => {
                let handler_state = cache
                    .borrow_mut()
                    .text_state(&format!("__ev_handler_{event_name}__"), name);
                card_children.push(
                    text_input(&handler_state)
                        .placeholder("handler_name")
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            let ev = event_name.clone();
                            move |new_text: &str| {
                                let ev = ev.clone();
                                let text = new_text.to_string();
                                doc.update_node(&id, move |node| {
                                    let existing_args = match node.events.get(&ev) {
                                        Some(EventAction::Handler { item_args, .. }) => {
                                            item_args.clone()
                                        }
                                        _ => Vec::new(),
                                    };
                                    node.events.insert(
                                        ev,
                                        EventAction::handler_with_args(&text, existing_args),
                                    );
                                });
                            }
                        })
                        .build(),
                );

                // Item-identity arguments when inside a repeater template (§1.13)
                if enclosing_repeater.is_some() || !item_args.is_empty() {
                    let item_var = enclosing_repeater
                        .map(|r| r.item_var.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("item");
                    let args_joined = item_args.join(", ");
                    let args_state = cache
                        .borrow_mut()
                        .text_state(&format!("__ev_item_args_{event_name}__"), &args_joined);
                    card_children.push(
                        label("Include from item")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                    card_children.push(
                        text_input(&args_state)
                            .placeholder(format!("{item_var}.id"))
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                let ev = event_name.clone();
                                move |new_text: &str| {
                                    let ev = ev.clone();
                                    let parsed: Vec<String> = new_text
                                        .split(',')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    doc.update_node(&id, move |node| {
                                        if let Some(EventAction::Handler { item_args, .. }) =
                                            node.events.get_mut(&ev)
                                        {
                                            *item_args = parsed.clone();
                                        }
                                    });
                                }
                            })
                            .build(),
                    );
                    if let Some(rep) = enclosing_repeater {
                        let fields = rep.sample_field_names();
                        if !fields.is_empty() {
                            let chips: Vec<View> = fields
                                .into_iter()
                                .take(5)
                                .map(|field| {
                                    let expr = format!("{item_var}.{field}");
                                    let already = item_args.iter().any(|a| a.trim() == expr);
                                    let doc_c = doc.clone();
                                    let id_c = node_id.to_string();
                                    let ev_c = event_name.clone();
                                    let expr_c = expr.clone();
                                    View::new()
                                        .style(
                                            Style::new()
                                                .padding_vh(Space::Px(2.0), Space::Px(6.0))
                                                .background(if already {
                                                    tc.primary.with_alpha(0.12)
                                                } else {
                                                    tc.surface
                                                })
                                                .border(
                                                    1.0,
                                                    if already { tc.primary } else { tc.border },
                                                )
                                                .corner_radius(Radius::Px(4.0))
                                                .cursor(CursorStyle::Pointer),
                                        )
                                        .role(Role::Button)
                                        .label(format!("Toggle item argument {expr}"))
                                        .child(
                                            label(if already {
                                                format!("\u{2713} {field}")
                                            } else {
                                                format!("+ {field}")
                                            })
                                            .typography(small)
                                            .color(if already {
                                                tc.primary
                                            } else {
                                                tc.text_secondary
                                            })
                                            .build(),
                                        )
                                        .on_click(move || {
                                            let ev_c = ev_c.clone();
                                            let expr_c = expr_c.clone();
                                            doc_c.update_node(&id_c, move |node| {
                                                if let Some(EventAction::Handler {
                                                    item_args,
                                                    ..
                                                }) = node.events.get_mut(&ev_c)
                                                {
                                                    if let Some(pos) = item_args
                                                        .iter()
                                                        .position(|a| a.trim() == expr_c)
                                                    {
                                                        item_args.remove(pos);
                                                    } else {
                                                        item_args.push(expr_c);
                                                    }
                                                }
                                            });
                                        })
                                })
                                .collect();
                            card_children.push(
                                hstack(chips).gap(Space::Xs).build().with_style(|s| {
                                    s.width_percent(100.0).overflow(Overflow::Hidden)
                                }),
                            );
                        }
                    }
                }

                // Cross-cutting reactions keyed to this named event (§1.17–§1.19)
                if !name.trim().is_empty() {
                    card_children.push(divider().build());
                    card_children.extend(build_event_shortcut_row(
                        inspector,
                        doc,
                        proj,
                        event_name,
                        name,
                        Some(node_id),
                        theme,
                    ));
                    card_children.extend(build_event_toast_section(
                        doc, cache, proj, event_name, name, theme, app_theme,
                    ));
                    card_children.extend(build_event_guard_section(
                        doc, cache, proj, event_name, name, theme, app_theme,
                    ));
                }
            }
            EventAction::NavigateTo {
                screen,
                mode,
                transition,
            } => {
                let current_mode = *mode;
                let current_transition = *transition;
                let screen_idx = screen_names.iter().position(|s| s == screen);
                let screen_sig = {
                    let mut c = cache.borrow_mut();
                    let sig = c
                        .enums
                        .entry(format!("__ev_screen_{event_name}__"))
                        .or_insert_with(|| Signal::new(screen_idx));
                    if sig.get_untracked() != screen_idx {
                        sig.set(screen_idx);
                    }
                    sig.clone()
                };
                let screen_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_screen_open_{event_name}__"), false);
                let screen_options: Vec<SelectOption> = screen_names
                    .iter()
                    .map(|name| {
                        let target_name = name.clone();
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        select_option(name).on_select(move || {
                            let ev = ev.clone();
                            let target = target_name.clone();
                            doc.update_node(&id, move |node| {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        current_mode,
                                        current_transition,
                                    ),
                                );
                            });
                        })
                    })
                    .collect();

                let target_placeholder = if screen_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Target Screen")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&screen_options, &screen_sig, &screen_open)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // History mode selector: Push / Replace / Reset
                let mode_idx = match current_mode {
                    NavMode::Push => 0usize,
                    NavMode::Replace => 1,
                    NavMode::Reset => 2,
                };
                let mode_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_mode_{event_name}__"), mode_idx);
                let mode_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_mode_open_{event_name}__"), false);
                let make_mode_opt = |opt_label: &str, nav_mode: NavMode| -> SelectOption {
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = event_name.clone();
                    let target = screen.clone();
                    select_option(opt_label).on_select(move || {
                        let ev = ev.clone();
                        let target = target.clone();
                        doc.update_node(&id, move |node| {
                            node.events.insert(
                                ev,
                                EventAction::navigate_to_configured(
                                    &target,
                                    nav_mode,
                                    current_transition,
                                ),
                            );
                        });
                    })
                };
                let mode_options = vec![
                    make_mode_opt("Push (keep back)", NavMode::Push),
                    make_mode_opt("Replace (swap)", NavMode::Replace),
                    make_mode_opt("Reset (clear history)", NavMode::Reset),
                ];
                card_children.push(
                    vstack(vec![
                        label("Mode")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&mode_options, &mode_sig, &mode_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Visual transition selector: Project default / Slide / Fade / None
                let tr_idx = match current_transition {
                    None => 0usize,
                    Some(NavTransitionKind::SlidePush) => 1,
                    Some(NavTransitionKind::Fade) => 2,
                    Some(NavTransitionKind::None) => 3,
                };
                let tr_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_transition_{event_name}__"), tr_idx);
                let tr_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_transition_open_{event_name}__"), false);
                let make_tr_opt =
                    |opt_label: String, tr_override: Option<NavTransitionKind>| -> SelectOption {
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let target = screen.clone();
                        select_option(opt_label).on_select(move || {
                            let ev = ev.clone();
                            let target = target.clone();
                            doc.update_node(&id, move |node| {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        current_mode,
                                        tr_override,
                                    ),
                                );
                            });
                        })
                    };
                let tr_options = vec![
                    make_tr_opt(
                        format!("Project default ({})", default_transition.short_label()),
                        None,
                    ),
                    make_tr_opt(
                        NavTransitionKind::SlidePush.label().to_string(),
                        Some(NavTransitionKind::SlidePush),
                    ),
                    make_tr_opt(
                        NavTransitionKind::Fade.label().to_string(),
                        Some(NavTransitionKind::Fade),
                    ),
                    make_tr_opt(
                        NavTransitionKind::None.label().to_string(),
                        Some(NavTransitionKind::None),
                    ),
                ];
                card_children.push(
                    vstack(vec![
                        label("Transition")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&tr_options, &tr_sig, &tr_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );
            }
            EventAction::NavigateBack => {
                card_children.push(
                    label("Pops the navigation stack (guard-aware via nav.back()).")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            }
            EventAction::PresentOverlay {
                screen,
                presentation,
            } => {
                let current_override = presentation.clone();
                // List overlay screens first, then remaining screens so any screen can be presented.
                let mut ordered_screens: Vec<&Screen> =
                    proj.screens.iter().filter(|s| s.is_overlay()).collect();
                ordered_screens.extend(proj.screens.iter().filter(|s| !s.is_overlay()));

                let target_idx = ordered_screens.iter().position(|s| s.name == *screen);
                let target_sig = {
                    let mut c = cache.borrow_mut();
                    let sig = c
                        .enums
                        .entry(format!("__ev_ov_screen_{event_name}__"))
                        .or_insert_with(|| Signal::new(target_idx));
                    if sig.get_untracked() != target_idx {
                        sig.set(target_idx);
                    }
                    sig.clone()
                };
                let target_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_ov_screen_open_{event_name}__"), false);
                let target_options: Vec<SelectOption> = ordered_screens
                    .iter()
                    .map(|s| {
                        let target_name = s.name.clone();
                        let display = match s.presentation.short_badge() {
                            Some(b) => format!("{} ({b})", s.name),
                            None => s.name.clone(),
                        };
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let ov_pres = current_override.clone();
                        select_option(display).on_select(move || {
                            let ev = ev.clone();
                            let target = target_name.clone();
                            let ov_pres = ov_pres.clone();
                            doc.update_node(&id, move |node| {
                                node.events
                                    .insert(ev, EventAction::present_overlay_as(&target, ov_pres));
                            });
                        })
                    })
                    .collect();

                let target_placeholder = if target_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select overlay screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Overlay Screen")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&target_options, &target_sig, &target_open)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Optional per-action presentation override
                let target_default_label = proj
                    .screen(screen)
                    .map(|s| {
                        if s.is_overlay() {
                            s.presentation.style_label()
                        } else {
                            "Modal"
                        }
                    })
                    .unwrap_or("Modal");
                let pres_idx = match current_override.as_ref() {
                    None | Some(ScreenPresentation::Replace) => 0usize,
                    Some(ScreenPresentation::Modal { .. }) => 1,
                    Some(ScreenPresentation::Sheet { .. }) => 2,
                    Some(ScreenPresentation::Drawer { .. }) => 3,
                    Some(ScreenPresentation::Fullscreen) => 4,
                };
                let pres_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_ov_pres_{event_name}__"), pres_idx);
                let pres_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_ov_pres_open_{event_name}__"), false);
                let make_pres_opt =
                    |opt_label: String, pres: Option<ScreenPresentation>| -> SelectOption {
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let target = screen.clone();
                        select_option(opt_label).on_select(move || {
                            let ev = ev.clone();
                            let target = target.clone();
                            let pres = pres.clone();
                            doc.update_node(&id, move |node| {
                                node.events
                                    .insert(ev, EventAction::present_overlay_as(&target, pres));
                            });
                        })
                    };
                let pres_options = vec![
                    make_pres_opt(format!("Screen default ({target_default_label})"), None),
                    make_pres_opt("Modal".to_string(), Some(ScreenPresentation::modal())),
                    make_pres_opt("Sheet".to_string(), Some(ScreenPresentation::sheet())),
                    make_pres_opt(
                        "Drawer".to_string(),
                        Some(ScreenPresentation::drawer(
                            DrawerEdgeKind::Leading,
                            DEFAULT_DRAWER_SIZE,
                        )),
                    ),
                    make_pres_opt(
                        "Fullscreen".to_string(),
                        Some(ScreenPresentation::Fullscreen),
                    ),
                ];
                card_children.push(
                    vstack(vec![
                        label("Presentation")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&pres_options, &pres_sig, &pres_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );
            }
            EventAction::DismissOverlay => {
                card_children.push(
                    label("Dismisses the topmost presented overlay.")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            }
            EventAction::ToggleColorScheme => {
                if is_adaptive {
                    card_children.push(
                        label("Flips Light / Dark at runtime via toggle_color_scheme().")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                } else {
                    card_children.push(
                        label("Inactive in Single appearance mode — switch Theme to Follow OS.")
                            .typography(small)
                            .color(tc.warning)
                            .build(),
                    );
                }
            }
        }

        let card = View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .gap(Space::Xs)
                    .padding(Space::Px(8.0))
                    .corner_radius(Radius::Px(6.0))
                    .background(tc.surface)
                    .border(1.0, tc.border),
            )
            .children(card_children);
        items.push(card);
    }

    // Show available events that haven't been bound yet
    for &ev_name in avail {
        if events.contains_key(ev_name) {
            continue;
        }
        items.push(
            widgets::button(format!("+ {ev_name}"))
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = ev_name.to_string();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_node(&id, move |node| {
                            node.events
                                .insert(ev.clone(), EventAction::handler("Action"));
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    if items.is_empty() {
        items.push(
            label("No events available")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
        );
    }

    items
}

// =============================================================================
// Per-Event Reactions & Shortcuts Editors (§1.17, §1.18, §1.19)
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn build_event_shortcut_row(
    inspector: &InspectorState,
    doc: &DocRef,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    node_id: Option<&str>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();

    let bound = proj.shortcut_for_event(handler_name);
    let active_rec = inspector.recording_shortcut.get();
    let is_recording = matches!(
        active_rec.as_ref(),
        Some(ShortcutRecordTarget::ForEvent { event, .. }) if event == handler_name
    );

    let btn_label = if is_recording {
        "Press keys\u{2026}".to_string()
    } else if let Some(sc) = bound {
        sc.display_string()
    } else {
        "Record\u{2026}".to_string()
    };
    let btn_variant = if is_recording {
        UiButtonVariant::Primary
    } else if bound.is_some() {
        UiButtonVariant::Secondary
    } else {
        UiButtonVariant::Ghost
    };

    let target = ShortcutRecordTarget::ForEvent {
        event: handler_name.to_string(),
        node_id: node_id.map(ToString::to_string),
    };
    let mut rec_btn = button(&btn_label)
        .variant(btn_variant)
        .size(ControlSize::Small)
        .build()
        .key(format!("inspector-shortcut-record-{slot_key}"))
        .on_click({
            let rec_sig = inspector.recording_shortcut.clone();
            let target = target.clone();
            move || {
                if is_recording {
                    rec_sig.set(None);
                } else {
                    rec_sig.set(Some(target.clone()));
                }
            }
        });
    if is_recording {
        let insp = inspector.clone();
        rec_btn = rec_btn.on_key_down(move |e: &KeyEvent| {
            if let KeyEvent::Down { key, modifiers } = e
                && insp.commit_recorded_shortcut(*key, *modifiers)
            {
                return EventResult::Consume;
            }
            EventResult::Propagate
        });
    }

    let mut row_items = vec![
        label("Shortcut")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        rec_btn,
    ];
    if bound.is_some() {
        let ev_name = handler_name.to_string();
        row_items.push(close_icon_btn("Clear shortcut", theme).on_click({
            let doc = doc.clone();
            move || {
                let ev = ev_name.clone();
                doc.update_project(move |p| {
                    p.keyboard_shortcuts.retain(|s| s.event != ev);
                });
            }
        }));
    }

    out.push(
        hstack(row_items)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    if let Some(sc) = bound {
        let combo = sc.canonical_combo();
        let conflicts: Vec<&str> = proj
            .keyboard_shortcuts
            .iter()
            .filter(|other| other.event != handler_name && other.canonical_combo() == combo)
            .map(|other| other.event.as_str())
            .collect();
        if !conflicts.is_empty() {
            out.push(
                label(format!("Conflicts with {}", conflicts.join(", ")))
                    .typography(small)
                    .color(tc.error)
                    .build(),
            );
        }
        if let Some(warn) = sc.platform_conflict_warning() {
            out.push(label(warn).typography(small).color(tc.warning).build());
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn build_event_toast_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();
    let reaction = proj.toast_reactions.get(handler_name);
    let enabled = reaction.is_some();

    let ev_for_toggle = handler_name.to_string();
    out.push(
        widgets::checkbox(enabled, "Show toast when event fires")
            .build()
            .key(format!("inspector-toast-toggle-{slot_key}"))
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    let ev = ev_for_toggle.clone();
                    doc.update_project(move |p| match p.toast_reactions.entry(ev.clone()) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            e.remove();
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            let mut r = ToastReaction::new(format!("{ev} completed"));
                            r.variant = ToastVariant::Success;
                            e.insert(r);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    let Some(toast_cfg) = reaction else {
        return out;
    };

    let mut fields: Vec<View> = Vec::new();

    // Toast message text
    let text_state = cache.borrow_mut().text_state(
        &format!("__toast_text_{slot_key}_{handler_name}__"),
        &toast_cfg.text,
    );
    fields.push(
        vstack(vec![
            label("Toast Message")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&text_state)
                .placeholder("Document saved")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_text: &str| {
                        let ev = ev.clone();
                        let text = new_text.to_string();
                        doc.update_project(move |p| {
                            if let Some(r) = p.toast_reactions.get_mut(&ev) {
                                r.text = text;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Variant selector
    let var_idx = ToastVariant::ALL
        .iter()
        .position(|v| *v == toast_cfg.variant)
        .unwrap_or(0);
    let var_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__toast_var_{slot_key}_{handler_name}__"), var_idx);
    let var_open = cache.borrow_mut().bool_signal(
        &format!("__toast_var_open_{slot_key}_{handler_name}__"),
        false,
    );
    let var_opts: Vec<SelectOption> = ToastVariant::ALL
        .iter()
        .copied()
        .map(|variant| {
            let doc = doc.clone();
            let ev = handler_name.to_string();
            select_option(variant.label()).on_select(move || {
                let ev = ev.clone();
                doc.update_project(move |p| {
                    if let Some(r) = p.toast_reactions.get_mut(&ev) {
                        r.variant = variant;
                    }
                });
            })
        })
        .collect();
    fields.push(
        vstack(vec![
            label("Variant")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            select_items(&var_opts, &var_sig, &var_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Sticky toggle + Duration
    let is_sticky = toast_cfg.is_sticky();
    fields.push(
        widgets::checkbox(is_sticky, "Sticky (manual dismiss)")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let ev = handler_name.to_string();
                move |_| {
                    let ev = ev.clone();
                    doc.update_project(move |p| {
                        if let Some(r) = p.toast_reactions.get_mut(&ev) {
                            r.duration_secs = if r.is_sticky() {
                                default_toast_duration()
                            } else {
                                0.0
                            };
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if !is_sticky {
        let dur_num = cache.borrow_mut().number_state(
            &format!("__toast_dur_{slot_key}_{handler_name}__"),
            toast_cfg.duration_secs,
        );
        fields.push(
            hstack(vec![
                label("Duration (s)")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                spacer().into(),
                widgets::number_input(&dur_num)
                    .range(0.1, NON_NEGATIVE.max)
                    .step(0.5)
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |v: f32| {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                if let Some(r) = p.toast_reactions.get_mut(&ev) {
                                    r.duration_secs = v;
                                }
                            });
                        }
                    })
                    .build()
                    .with_style(|s| s.width(88.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
        );
    }

    // Optional action button
    let has_action = toast_cfg.action.is_some();
    fields.push(
        widgets::checkbox(has_action, "Action button")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let ev = handler_name.to_string();
                move |_| {
                    let ev = ev.clone();
                    doc.update_project(move |p| {
                        if let Some(r) = p.toast_reactions.get_mut(&ev) {
                            if r.action.is_some() {
                                r.action = None;
                            } else {
                                r.action = Some(ToastActionConfig {
                                    label: "Undo".to_string(),
                                    event: format!("Undo{ev}"),
                                });
                            }
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if let Some(ref action) = toast_cfg.action {
        let lbl_state = cache.borrow_mut().text_state(
            &format!("__toast_act_lbl_{slot_key}_{handler_name}__"),
            &action.label,
        );
        let ev_state = cache.borrow_mut().text_state(
            &format!("__toast_act_ev_{slot_key}_{handler_name}__"),
            &action.event,
        );
        fields.push(
            hstack(vec![
                vstack(vec![
                    label("Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&lbl_state)
                        .placeholder("Undo")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |new_lbl: &str| {
                                let ev = ev.clone();
                                let lbl = new_lbl.to_string();
                                doc.update_project(move |p| {
                                    if let Some(r) = p.toast_reactions.get_mut(&ev)
                                        && let Some(ref mut a) = r.action
                                    {
                                        a.label = lbl;
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                vstack(vec![
                    label("Event")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&ev_state)
                        .placeholder("UndoAction")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |new_ev: &str| {
                                let ev = ev.clone();
                                let target = new_ev.to_string();
                                doc.update_project(move |p| {
                                    if let Some(r) = p.toast_reactions.get_mut(&ev)
                                        && let Some(ref mut a) = r.action
                                    {
                                        a.event = target;
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        );
    }

    // Inline themed live toast preview
    let mut preview_toast = widgets::toast(if toast_cfg.text.is_empty() {
        "Toast message"
    } else {
        &toast_cfg.text
    })
    .variant(toast_cfg.variant.to_ui())
    .theme(app_theme)
    .dismissible(is_sticky);
    if let Some(ref a) = toast_cfg.action
        && !a.label.trim().is_empty()
    {
        preview_toast = preview_toast.action(&a.label);
    }
    let preview_card = preview_toast
        .build()
        .with_style(|s| s.width_percent(100.0).pointer_events(false));
    fields.push(
        View::new()
            .key(format!("inspector-toast-preview-{slot_key}"))
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Xs)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .overflow(Overflow::Hidden),
            )
            .child(preview_card),
    );

    out.push(vstack(fields).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_left(Space::Sm)
            .border_left(2.0, tc.primary.with_alpha(0.35))
    }));
    out
}

#[allow(clippy::too_many_arguments)]
fn build_event_guard_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();
    let guard = proj.confirmation_guards.get(handler_name);
    let enabled = guard.is_some();

    let ev_for_toggle = handler_name.to_string();
    out.push(
        widgets::checkbox(enabled, "Require confirmation")
            .build()
            .key(format!("inspector-guard-toggle-{slot_key}"))
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    let ev = ev_for_toggle.clone();
                    doc.update_project(move |p| match p.confirmation_guards.entry(ev.clone()) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            e.remove();
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            let mut g = ConfirmationGuard::new(
                                ev.clone(),
                                "Are you sure you want to continue?",
                            );
                            g.destructive = is_destructive_event_name(&ev);
                            e.insert(g);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    let Some(guard_cfg) = guard else {
        return out;
    };

    let mut fields: Vec<View> = Vec::new();

    // Variant picker: Confirm vs Alert
    let var_idx = GuardVariant::ALL
        .iter()
        .position(|v| *v == guard_cfg.variant)
        .unwrap_or(0);
    let var_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__guard_var_{slot_key}_{handler_name}__"), var_idx);
    let var_open = cache.borrow_mut().bool_signal(
        &format!("__guard_var_open_{slot_key}_{handler_name}__"),
        false,
    );
    let var_opts: Vec<SelectOption> = GuardVariant::ALL
        .iter()
        .copied()
        .map(|variant| {
            let doc = doc.clone();
            let ev = handler_name.to_string();
            select_option(variant.label()).on_select(move || {
                let ev = ev.clone();
                doc.update_project(move |p| {
                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                        g.variant = variant;
                    }
                });
            })
        })
        .collect();
    fields.push(
        vstack(vec![
            label("Dialog Type")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            select_items(&var_opts, &var_sig, &var_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Title
    let title_state = cache.borrow_mut().text_state(
        &format!("__guard_title_{slot_key}_{handler_name}__"),
        &guard_cfg.title,
    );
    fields.push(
        vstack(vec![
            label("Title")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&title_state)
                .placeholder("Delete Item")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_title: &str| {
                        let ev = ev.clone();
                        let title = new_title.to_string();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.title = title;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Message
    let msg_state = cache.borrow_mut().text_state(
        &format!("__guard_msg_{slot_key}_{handler_name}__"),
        &guard_cfg.message,
    );
    fields.push(
        vstack(vec![
            label("Message")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&msg_state)
                .placeholder("This cannot be undone.")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_msg: &str| {
                        let ev = ev.clone();
                        let msg = new_msg.to_string();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.message = msg;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Confirm / OK button label (+ Cancel label for Confirm)
    let confirm_state = cache.borrow_mut().text_state(
        &format!("__guard_confirm_lbl_{slot_key}_{handler_name}__"),
        guard_cfg.confirm_label.as_deref().unwrap_or(""),
    );
    let confirm_placeholder = match guard_cfg.variant {
        GuardVariant::Confirm => "Confirm",
        GuardVariant::Alert => "OK",
    };
    if guard_cfg.variant == GuardVariant::Confirm {
        let cancel_state = cache.borrow_mut().text_state(
            &format!("__guard_cancel_lbl_{slot_key}_{handler_name}__"),
            guard_cfg.cancel_label.as_deref().unwrap_or(""),
        );
        fields.push(
            hstack(vec![
                vstack(vec![
                    label("Confirm Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&confirm_state)
                        .placeholder(confirm_placeholder)
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |val: &str| {
                                let ev = ev.clone();
                                let trimmed = val.trim().to_string();
                                doc.update_project(move |p| {
                                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                        g.confirm_label = (!trimmed.is_empty()).then_some(trimmed);
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                vstack(vec![
                    label("Cancel Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&cancel_state)
                        .placeholder("Cancel")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |val: &str| {
                                let ev = ev.clone();
                                let trimmed = val.trim().to_string();
                                doc.update_project(move |p| {
                                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                        g.cancel_label = (!trimmed.is_empty()).then_some(trimmed);
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        );

        fields.push(
            widgets::checkbox(guard_cfg.destructive, "Destructive action")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.destructive = !g.destructive;
                            }
                        });
                        EventResult::Consume
                    }
                }),
        );

        let cancel_ev_state = cache.borrow_mut().text_state(
            &format!("__guard_cancel_ev_{slot_key}_{handler_name}__"),
            guard_cfg.cancel_event.as_deref().unwrap_or(""),
        );
        fields.push(
            vstack(vec![
                label("Cancel Event (optional)")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&cancel_ev_state)
                    .placeholder("e.g. DeleteCancelled")
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |val: &str| {
                            let ev = ev.clone();
                            let trimmed = val.trim().to_string();
                            doc.update_project(move |p| {
                                if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                    g.cancel_event = (!trimmed.is_empty()).then_some(trimmed);
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );
    } else {
        fields.push(
            vstack(vec![
                label("OK Label")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&confirm_state)
                    .placeholder(confirm_placeholder)
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |val: &str| {
                            let ev = ev.clone();
                            let trimmed = val.trim().to_string();
                            doc.update_project(move |p| {
                                if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                    g.confirm_label = (!trimmed.is_empty()).then_some(trimmed);
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );
    }

    // Inline miniature themed dialog preview using the real lumina-ui dialog widget
    let preview_title = if guard_cfg.title.is_empty() {
        "Confirm"
    } else {
        &guard_cfg.title
    };
    let preview_msg = if guard_cfg.message.is_empty() {
        "Are you sure?"
    } else {
        &guard_cfg.message
    };
    let dialog_view = match guard_cfg.variant {
        GuardVariant::Confirm => {
            let mut d = confirm_dialog(preview_title, preview_msg)
                .theme(app_theme)
                .danger(guard_cfg.destructive);
            if let Some(ref lbl) = guard_cfg.confirm_label {
                d = d.confirm_label(lbl);
            }
            if let Some(ref lbl) = guard_cfg.cancel_label {
                d = d.cancel_label(lbl);
            }
            d.build()
        }
        GuardVariant::Alert => {
            let mut d = alert_dialog(preview_title, preview_msg).theme(app_theme);
            if let Some(ref lbl) = guard_cfg.confirm_label {
                d = d.ok_label(lbl);
            }
            d.build()
        }
    }
    .with_style(|s| s.width_percent(100.0).pointer_events(false));

    fields.push(
        View::new()
            .key(format!("inspector-guard-preview-{slot_key}"))
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Xs)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .overflow(Overflow::Hidden),
            )
            .child(dialog_view),
    );

    out.push(vstack(fields).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_left(Space::Sm)
            .border_left(2.0, tc.warning.with_alpha(0.45))
    }));
    out
}

// =============================================================================
// Project-Level Reactions & Shortcuts Overview (Screen Inspector)
// =============================================================================

fn build_project_toast_list(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let triggered = proj.triggered_events();
    let mut items = Vec::new();

    if proj.toast_reactions.is_empty() {
        items.push(
            label("No toast reactions configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (event, r) in &proj.toast_reactions {
            let orphaned = !triggered.contains(event);
            let mut card_rows = vec![
                hstack(vec![
                    label(event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    label(r.variant.label())
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    close_icon_btn(format!("Remove toast for {event}"), theme).on_click({
                        let doc = doc.clone();
                        let ev = event.clone();
                        move || {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                p.toast_reactions.remove(&ev);
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
                label(format!(
                    "\u{201C}{}\u{201D} \u{00B7} {}",
                    r.text,
                    if r.is_sticky() {
                        "Sticky".to_string()
                    } else {
                        format!("{:.1}s", r.duration_secs)
                    }
                ))
                .typography(small)
                .color(tc.text_secondary)
                .truncate()
                .build(),
            ];
            if orphaned {
                card_rows.push(
                    label("Orphaned: no widget or shortcut fires this event")
                        .typography(small)
                        .color(tc.warning)
                        .build(),
                );
            }
            let preview_card = widgets::toast(&r.text)
                .variant(r.variant.to_ui())
                .theme(app_theme)
                .dismissible(r.is_sticky())
                .build()
                .with_style(|s| s.width_percent(100.0).pointer_events(false));
            card_rows.push(preview_card);

            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Xs)
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border)
                            .overflow(Overflow::Hidden),
                    )
                    .children(card_rows),
            );
        }
    }

    // Add new project-level toast reaction
    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_toast_ev__", "");
    let commit_add_toast = {
        let doc = doc.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            doc.update_project(move |p| {
                p.toast_reactions
                    .entry(name.clone())
                    .or_insert_with(|| ToastReaction::new(format!("{name} completed")));
            });
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let commit = commit_add_toast.clone();
                    move |_: &str| commit()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("+ Add")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(commit_add_toast),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}

fn build_project_guard_list(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
    _app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let triggered = proj.triggered_events();
    let mut items = Vec::new();

    if proj.confirmation_guards.is_empty() {
        items.push(
            label("No confirmation guards configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (event, g) in &proj.confirmation_guards {
            let orphaned = !triggered.contains(event);
            let mut card_rows = vec![
                hstack(vec![
                    label(event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    label(if g.destructive && g.variant == GuardVariant::Confirm {
                        "Danger"
                    } else {
                        g.variant.short_label()
                    })
                    .typography(small)
                    .color(if g.destructive && g.variant == GuardVariant::Confirm {
                        tc.error
                    } else {
                        tc.text_secondary
                    })
                    .build(),
                    close_icon_btn(format!("Remove guard for {event}"), theme).on_click({
                        let doc = doc.clone();
                        let ev = event.clone();
                        move || {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                p.confirmation_guards.remove(&ev);
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
                label(format!("{} \u{2014} {}", g.title, g.message))
                    .typography(small)
                    .color(tc.text_secondary)
                    .truncate()
                    .build(),
            ];
            if orphaned {
                card_rows.push(
                    label("Orphaned: no widget or shortcut fires this event")
                        .typography(small)
                        .color(tc.warning)
                        .build(),
                );
            }
            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Px(2.0))
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border),
                    )
                    .children(card_rows),
            );
        }
    }

    // Suggest guards for unguarded destructive widget events (§1.18 lint)
    for event in proj.widget_fired_events() {
        if is_destructive_event_name(&event) && !proj.confirmation_guards.contains_key(&event) {
            let ev_clone = event.clone();
            items.push(
                hstack(vec![
                    label(format!("Unguarded: {event}"))
                        .typography(small)
                        .color(tc.warning)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    button("Add Guard")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .build()
                        .on_click({
                            let doc = doc.clone();
                            move || {
                                let ev = ev_clone.clone();
                                doc.update_project(move |p| {
                                    let mut g = ConfirmationGuard::new(
                                        ev.clone(),
                                        "This cannot be undone.",
                                    );
                                    g.destructive = true;
                                    p.confirmation_guards.insert(ev, g);
                                });
                            }
                        }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            );
        }
    }

    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_guard_ev__", "");
    let commit_add_guard = {
        let doc = doc.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            doc.update_project(move |p| {
                p.confirmation_guards
                    .entry(name.clone())
                    .or_insert_with(|| {
                        let mut g = ConfirmationGuard::new(
                            name.clone(),
                            "Are you sure you want to continue?",
                        );
                        g.destructive = is_destructive_event_name(&name);
                        g
                    });
            });
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let commit = commit_add_guard.clone();
                    move |_: &str| commit()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("+ Add")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(commit_add_guard),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}

fn build_project_shortcut_list(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();
    let active_rec = inspector.recording_shortcut.get();

    // Filter input when multiple shortcuts exist
    let filter_state = cache
        .borrow_mut()
        .draft_text_state("__proj_sc_filter__", "");
    let filter_query = filter_state.get().trim().to_ascii_lowercase();
    if proj.keyboard_shortcuts.len() > 2 || !filter_query.is_empty() {
        items.push(
            text_input(&filter_state)
                .placeholder("Filter shortcuts\u{2026}")
                .build(),
        );
    }

    if proj.keyboard_shortcuts.is_empty() {
        items.push(
            label("No app shortcuts configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (i, sc) in proj.keyboard_shortcuts.iter().enumerate() {
            let combo_str = sc.display_string();
            if !filter_query.is_empty()
                && !sc.event.to_ascii_lowercase().contains(&filter_query)
                && !combo_str.to_ascii_lowercase().contains(&filter_query)
            {
                continue;
            }
            let is_recording = active_rec == Some(ShortcutRecordTarget::ReplaceIndex(i));
            let combo = sc.canonical_combo();
            let duplicate = proj
                .keyboard_shortcuts
                .iter()
                .enumerate()
                .any(|(j, other)| j != i && other.canonical_combo() == combo);
            let sources = proj.widgets_firing_event(&sc.event);

            let rec_btn = button(if is_recording {
                "Press keys\u{2026}".to_string()
            } else {
                combo_str
            })
            .key(format!("inspector-project-shortcut-record-{i}"))
            .variant(if is_recording {
                UiButtonVariant::Primary
            } else {
                UiButtonVariant::Secondary
            })
            .size(ControlSize::Small)
            .build()
            .on_click({
                let rec_sig = inspector.recording_shortcut.clone();
                move || {
                    if is_recording {
                        rec_sig.set(None);
                    } else {
                        rec_sig.set(Some(ShortcutRecordTarget::ReplaceIndex(i)));
                    }
                }
            });

            let mut card_rows = vec![
                hstack(vec![
                    rec_btn,
                    label(&sc.event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    close_icon_btn(format!("Remove shortcut for {}", sc.event), theme).on_click({
                        let doc = doc.clone();
                        move || {
                            doc.update_project(move |p| {
                                if i < p.keyboard_shortcuts.len() {
                                    p.keyboard_shortcuts.remove(i);
                                }
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            ];

            if sources.is_empty() {
                card_rows.push(
                    label("Shortcut-only (no widget fires this event)")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            } else {
                let summary: Vec<String> = sources
                    .iter()
                    .take(3)
                    .map(|(scr, w)| format!("{scr}: {w}"))
                    .collect();
                card_rows.push(
                    label(format!("Widgets: {}", summary.join(", ")))
                        .typography(small)
                        .color(tc.text_secondary)
                        .truncate()
                        .build(),
                );
            }
            if duplicate {
                card_rows.push(
                    label("Duplicate key combination")
                        .typography(small)
                        .color(tc.error)
                        .build(),
                );
            }
            if let Some(warn) = sc.platform_conflict_warning() {
                card_rows.push(label(warn).typography(small).color(tc.warning).build());
            }

            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Px(2.0))
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border),
                    )
                    .children(card_rows),
            );
        }
    }

    // Show visible recording banner when recording a brand-new event shortcut
    if let Some(ShortcutRecordTarget::ForEvent {
        ref event,
        node_id: None,
    }) = active_rec
    {
        let rec_sig = inspector.recording_shortcut.clone();
        items.push(
            hstack(vec![
                label(format!(
                    "Press keys for \"{event}\"\u{2026} (Esc to cancel)"
                ))
                .typography(small)
                .color(tc.primary)
                .weight(FontWeight::Medium)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                button("Cancel")
                    .variant(UiButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || rec_sig.set(None)),
            ])
            .gap(Space::Xs)
            .align(lumina::AlignItems::Center)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Xs, Space::Sm)
                    .background(tc.primary.with_alpha(0.10))
                    .border(1.0, tc.primary.with_alpha(0.35))
                    .corner_radius(Radius::Sm)
            }),
        );
    }

    // Add new shortcut by event name and immediately start recording
    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_sc_ev__", "");
    let start_recording_new = {
        let rec_sig = inspector.recording_shortcut.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            rec_sig.set(Some(ShortcutRecordTarget::ForEvent {
                event: name,
                node_id: None,
            }));
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let start = start_recording_new.clone();
                    move |_: &str| start()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("Record")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(start_recording_new),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::{MAX_TABLE_ROWS, validate};
    use lumina::{ImeEvent, InteractionContext, PointerEvent, PointerEventKind, ViewTree};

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

    /// An inspector on a project whose one widget, `widget`, is selected.
    struct Inspecting {
        inspector: InspectorState,
        project: Signal<Project>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        id: String,
    }

    impl Inspecting {
        fn new(widget: Widget) -> Self {
            lumina_ui::reset_build_ids();
            let node = WidgetNode::new(widget);
            let id = node.id.0.clone();
            let mut project = Project::new("Test");
            project.screens[0].root.children.push(node);
            let project = Signal::new(project);
            let undo = Rc::new(RefCell::new(UndoStack::new()));
            let toasts = ToastHost::new();
            let inspector = InspectorState::new(
                project.clone(),
                Signal::new(0),
                Signal::new(HashSet::from([id.clone()])),
                undo.clone(),
                toasts.clone(),
            );
            Self {
                inspector,
                project,
                undo,
                toasts,
                id,
            }
        }

        fn doc(&self) -> DocRef {
            DocRef {
                project: self.project.clone(),
                active_screen: Signal::new(0),
                undo: self.undo.clone(),
                toasts: self.toasts.clone(),
                assets: Rc::new(RefCell::new(crate::assets::AssetStore::new())),
                assets_revision: Signal::new(0),
                project_file: None,
                on_open_icon_browser: None,
                style_scope: None,
                custom_widgets: Rc::new(RefCell::new(
                    crate::custom_widgets::CustomWidgetRegistry::new(),
                )),
            }
        }

        fn widget(&self) -> Widget {
            self.project.get_untracked().screens[0].root.children[0]
                .widget
                .clone()
        }

        /// Focuses the inspector's `nth` text field from the top (the name
        /// field is the first) and replaces what it holds with `text`, as a
        /// platform edit or a screen reader's set-value does.
        fn type_into_field(&self, nth: usize, text: &str) {
            let root = View::new()
                .style(lumina::Style::new().width(320.0).height(4000.0))
                .child(self.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let mut fields = Vec::new();
            tree.for_each_view(|v| {
                if v.a11y().role == Role::TextField
                    && let Some(bounds) = tree.get_bounds(v.id())
                {
                    fields.push(bounds);
                }
            });
            fields.sort_by(|a, b| a.y.total_cmp(&b.y));
            let field = fields.get(nth).expect("the field");

            let mut ctx = InteractionContext::new();
            let press =
                PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
            tree.handle_ime_event(
                &ctx,
                ImeEvent::ReplaceRange {
                    range: (0, usize::MAX),
                    text: text.to_string(),
                },
            );
        }
    }

    fn table(row_count: usize) -> Widget {
        Widget::Table {
            columns: vec![],
            row_count,
        }
    }

    /// The Rows field is the second text field: the name comes first.
    const FIRST_PROPERTY: usize = 1;

    #[test]
    fn the_rows_field_takes_a_number_within_the_bound() {
        let inspecting = Inspecting::new(table(3));
        inspecting.type_into_field(FIRST_PROPERTY, "25");
        assert_eq!(inspecting.widget(), table(25));
    }

    #[test]
    fn the_rows_field_clamps_a_number_past_the_bound() {
        let inspecting = Inspecting::new(table(3));
        inspecting.type_into_field(FIRST_PROPERTY, "4000000000");
        assert_eq!(inspecting.widget(), table(MAX_TABLE_ROWS));
        assert_eq!(inspecting.toasts.visible_count(), 0, "clamped, not refused");
    }

    #[test]
    fn a_number_too_long_to_be_finite_is_clamped() {
        let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
        // Forty digits: more than an f32 holds, so it parses as infinity.
        inspecting.type_into_field(FIRST_PROPERTY, &"9".repeat(40));
        assert_eq!(
            inspecting.widget(),
            Widget::VStack {
                gap: Some(NUMBER.max)
            }
        );
        assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
    }

    #[test]
    fn a_sliders_minimum_cannot_be_typed_above_its_maximum() {
        let slider = Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: None,
        };
        let inspecting = Inspecting::new(slider.clone());
        // Value, then Min.
        inspecting.type_into_field(FIRST_PROPERTY + 1, "200");
        assert_eq!(inspecting.widget(), slider);
        assert_eq!(
            inspecting.toasts.visible_count(),
            1,
            "refused, with the reason"
        );
        assert_eq!(inspecting.undo.borrow().undo_depth(), 0);
    }

    #[test]
    fn an_editor_cannot_commit_what_the_project_cannot_hold() {
        let inspecting = Inspecting::new(table(3));
        inspecting.doc().update_node(&inspecting.id, |node| {
            node.widget = table(usize::MAX);
        });
        assert_eq!(inspecting.widget(), table(3));
        assert_eq!(inspecting.toasts.visible_count(), 1);

        inspecting.doc().update_node(&inspecting.id, |node| {
            node.style.font_size = Some(0.0);
        });
        assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
        assert_eq!(inspecting.undo.borrow().undo_depth(), 0);
    }

    #[test]
    fn empty_selection_inspects_active_screen_and_presets_resize_artboard() {
        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector =
            InspectorState::new(project.clone(), active_screen, selection, undo, toasts);

        let root = View::new()
            .style(Style::new().width(300.0).height(800.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("screen inspector view");
        tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
            .expect("layout");

        // Click the "Mobile" preset segment (390×844)
        let mut mobile_bounds = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::RadioButton && v.a11y().label.as_deref() == Some("Mobile") {
                mobile_bounds = tree.get_bounds(v.id());
            }
        });
        let btn = mobile_bounds.expect("Mobile preset button");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

        let screen = project.get_untracked().screens[0].clone();
        assert_eq!(screen.width, 390.0);
        assert_eq!(screen.height, 844.0);
    }

    #[test]
    fn screen_inspector_apply_size_to_all_screens_syncs_mismatched_screens() {
        lumina_ui::reset_build_ids();
        let mut proj = crate::workspace::sample_project();
        proj.screens[0].width = 390.0;
        proj.screens[0].height = 844.0;
        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector =
            InspectorState::new(project.clone(), active_screen, selection, undo, toasts);

        let root = View::new()
            .style(Style::new().width(300.0).height(1000.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("screen inspector view");
        tree.compute_layout_with_text(300.0, 1000.0, &mut FlatMeasurer)
            .expect("layout");

        let (_, btn) = tree
            .view_by_key("inspector-apply-size-all-screens")
            .expect("Apply size to all screens button should show when screens differ");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

        let synced = project.get_untracked();
        for s in &synced.screens {
            assert_eq!(
                (s.width, s.height),
                (390.0, 844.0),
                "screen '{}' should match Mobile size",
                s.name
            );
        }

        // Once all screens share the same size, the button hides cleanly.
        let rebuilt = View::new()
            .style(Style::new().width(300.0).height(1000.0))
            .child(inspector.build());
        let tree_after = ViewTree::new(rebuilt).expect("rebuilt inspector view");
        assert!(
            tree_after
                .find_view_by_key("inspector-apply-size-all-screens")
                .is_none(),
            "button should hide once every screen has the same dimensions"
        );
    }

    #[test]
    fn events_section_allows_editing_handler_name_and_removing_binding() {
        let btn = WidgetNode::new(Widget::Button {
            text: "Go".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_event("on_click", "old_action");

        let inspecting = Inspecting::new(btn.widget.clone());
        inspecting.project.update(|p| {
            p.screens[0].root.children[0].events = btn.events.clone();
        });

        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let mut fields = Vec::new();
        let mut remove_btn = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(bounds) = tree.get_bounds(v.id())
            {
                fields.push(bounds);
            } else if v.a11y().role == Role::Button
                && v.a11y().label.as_deref() == Some("Remove on_click")
            {
                remove_btn = tree.get_bounds(v.id());
            }
        });
        fields.sort_by(|a, b| a.y.total_cmp(&b.y));
        assert_eq!(fields.len(), 4, "expected Name, Text, Icon, Handler fields");

        // Focus Handler field (index 3) and replace "old_action" -> "save_item"
        let field = fields[3];
        let mut ctx = InteractionContext::new();
        let press = PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
        tree.handle_ime_event(
            &ctx,
            ImeEvent::ReplaceRange {
                range: (0, "old_action".len()),
                text: "save_item".to_string(),
            },
        );
        let ev = inspecting.project.get_untracked().screens[0].root.children[0]
            .events
            .get("on_click")
            .cloned();
        assert_eq!(ev, Some(EventAction::handler("save_item")));

        // Clicking × removes the binding
        let rb = remove_btn.expect("remove button");
        let click = PointerEvent::new(rb.x + rb.width / 2.0, rb.y + rb.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .events
                .is_empty(),
            "clicking × should remove the event binding"
        );
    }

    #[test]
    fn style_sections_filter_by_widget_and_auto_expand_overrides() {
        // VStack (non-text container) with padding override:
        // - Alignment is present, Text is hidden, Spacing starts expanded.
        let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
        inspecting.project.update(|p| {
            p.screens[0].root.children[0].style.padding = Some(Edges::Uniform(12.0));
        });
        let root = View::new()
            .style(Style::new().width(300.0).height(1600.0))
            .child(inspecting.inspector.build());
        let tree = ViewTree::new(root).expect("vstack inspector");

        let mut disclosure_labels = Vec::new();
        tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && let Some(lbl) = v.a11y().label.as_deref()
            {
                disclosure_labels.push(lbl.to_string());
            }
        });
        assert!(disclosure_labels.iter().any(|l| l == "Alignment"));
        assert!(!disclosure_labels.iter().any(|l| l == "Text"));
        assert!(
            inspecting
                .inspector
                .expanded_style_sections
                .get_untracked()
                .contains("Spacing"),
            "Spacing should auto-expand when padding is overridden"
        );
        assert!(
            !inspecting
                .inspector
                .expanded_style_sections
                .get_untracked()
                .contains("Visual"),
            "Visual should stay collapsed when unset"
        );

        // Leaf Label without overrides: Text is present, Alignment is hidden.
        let leaf = Inspecting::new(Widget::Label { text: "Hi".into() });
        let root = View::new()
            .style(Style::new().width(300.0).height(1600.0))
            .child(leaf.inspector.build());
        let tree = ViewTree::new(root).expect("label inspector");
        let mut leaf_disclosures = Vec::new();
        tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && let Some(lbl) = v.a11y().label.as_deref()
            {
                leaf_disclosures.push(lbl.to_string());
            }
        });
        assert!(leaf_disclosures.iter().any(|l| l == "Text"));
        assert!(!leaf_disclosures.iter().any(|l| l == "Alignment"));
    }

    #[test]
    fn individual_edges_checkbox_works_from_zero() {
        let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
        // Prime initial build (auto-expands overridden sections), then expand Spacing.
        let _ = inspecting.inspector.build();
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Spacing");
        });
        let root = View::new()
            .style(Style::new().width(300.0).height(1600.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("spacing view");
        tree.compute_layout_with_text(300.0, 1600.0, &mut FlatMeasurer)
            .expect("layout");

        // First "Individual" checkbox belongs to Padding (currently None / 0).
        let mut checkbox_bounds = None;
        tree.for_each_view(|v| {
            if checkbox_bounds.is_none()
                && v.a11y().role == Role::Checkbox
                && v.a11y().label.as_deref() == Some("Individual")
            {
                checkbox_bounds = tree.get_bounds(v.id());
            }
        });
        let cb = checkbox_bounds.expect("Padding Individual checkbox");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

        let padding = inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .padding
            .clone();
        assert_eq!(
            padding,
            Some(Edges::Individual {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }),
            "checking Individual at 0 must open Individual mode instead of snapping back to None"
        );
    }

    #[test]
    fn dimension_editor_hides_numeric_input_when_default_or_auto() {
        let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
        // Prime cache and expand Dimensions (all 6 dimensions are Default = None)
        let _ = inspecting.inspector.build();
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Dimensions");
        });

        let count_text_fields = || {
            let root = View::new()
                .style(Style::new().width(300.0).height(1600.0))
                .child(inspecting.inspector.build());
            let tree = ViewTree::new(root).expect("dims view");
            let mut n = 0usize;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::TextField {
                    n += 1;
                }
            });
            n
        };

        // Name + Gap = 2 text fields (0 numeric dimension inputs while all are Default).
        assert_eq!(count_text_fields(), 2);

        // Setting Width to Px adds exactly 1 numeric input.
        inspecting.project.update(|p| {
            p.screens[0].root.children[0].style.width = Some(Dimension::Px(240.0));
        });
        assert_eq!(count_text_fields(), 3);
    }

    #[test]
    fn optional_properties_starting_as_none_can_be_set_and_cleared() {
        let inspecting = Inspecting::new(Widget::Panel { glass: None });
        let root = View::new()
            .style(Style::new().width(300.0).height(800.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("panel view");
        tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
            .expect("layout");

        let mut set_btn = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("+ Set") {
                set_btn = tree.get_bounds(v.id());
            }
        });
        let b = set_btn.expect("+ Set button for Panel.glass");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(b.x + b.width / 2.0, b.y + b.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert_eq!(inspecting.widget(), Widget::Panel { glass: Some(12.0) });

        // Rebuild and click × to clear back to None
        let root = View::new()
            .style(Style::new().width(300.0).height(800.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("panel set view");
        tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
            .expect("layout");
        let mut clear_btn = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button
                && v.a11y().label.as_deref() == Some("Clear Glass Blur")
            {
                clear_btn = tree.get_bounds(v.id());
            }
        });
        let cb = clear_btn.expect("× reset button for Panel.glass");
        let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert_eq!(inspecting.widget(), Widget::Panel { glass: None });
    }

    #[test]
    fn select_options_and_table_columns_can_be_added_in_inspector() {
        // Select: click "+ Add Option"
        let sel = Inspecting::new(Widget::Select {
            options: vec!["Admin".into()],
            selected: Some(0),
            placeholder: String::new(),
        });
        let root = View::new()
            .style(Style::new().width(300.0).height(1200.0))
            .child(sel.inspector.build());
        let mut tree = ViewTree::new(root).expect("select view");
        tree.compute_layout_with_text(300.0, 1200.0, &mut FlatMeasurer)
            .expect("layout");
        let mut add_opt = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("+ Add Option") {
                add_opt = tree.get_bounds(v.id());
            }
        });
        let b = add_opt.expect("+ Add Option button");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(b.x + b.width / 2.0, b.y + b.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert_eq!(
            sel.widget(),
            Widget::Select {
                options: vec!["Admin".into(), "Option 2".into()],
                selected: Some(0),
                placeholder: String::new(),
            }
        );

        // Table: click "+ Add Column"
        let tbl = Inspecting::new(table(4));
        let root = View::new()
            .style(Style::new().width(300.0).height(1200.0))
            .child(tbl.inspector.build());
        let mut tree = ViewTree::new(root).expect("table view");
        tree.compute_layout_with_text(300.0, 1200.0, &mut FlatMeasurer)
            .expect("layout");
        let mut add_col = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("+ Add Column") {
                add_col = tree.get_bounds(v.id());
            }
        });
        let cb = add_col.expect("+ Add Column button");
        let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert_eq!(
            tbl.widget(),
            Widget::Table {
                columns: vec![TableColumnDef::new("Column 1", 120.0)],
                row_count: 4,
            }
        );
    }

    #[test]
    fn multi_selection_inspector_supports_hide_lock_wrap_and_delete() {
        lumina_ui::reset_build_ids();
        let a = WidgetNode::new(Widget::Label { text: "A".into() });
        let b = WidgetNode::new(Widget::Label { text: "B".into() });
        let id_a = a.id.0.clone();
        let id_b = b.id.0.clone();
        let mut project = Project::new("Test");
        project.screens[0].root.children.push(a);
        project.screens[0].root.children.push(b);

        let project = Signal::new(project);
        let selection = Signal::new(HashSet::from([id_a.clone(), id_b.clone()]));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector = InspectorState::new(
            project.clone(),
            Signal::new(0),
            selection.clone(),
            undo,
            toasts,
        );

        let click_button = |label_name: &str| {
            let root = View::new()
                .style(Style::new().width(300.0).height(1000.0))
                .child(inspector.build());
            let mut tree = ViewTree::new(root).expect("multi view");
            tree.compute_layout_with_text(300.0, 1000.0, &mut FlatMeasurer)
                .expect("layout");
            let mut rect = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some(label_name) {
                    rect = tree.get_bounds(v.id());
                }
            });
            let r = rect.unwrap_or_else(|| panic!("missing button '{label_name}'"));
            let mut ctx = InteractionContext::new();
            let p = PointerEvent::new(r.x + r.width / 2.0, r.y + r.height / 2.0);
            tree.handle_pointer_event(&mut ctx, p, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, p, PointerEventKind::Up);
        };

        // Hide All -> both hidden; button flips to Show All
        click_button("Hide All");
        let root_after = project.get_untracked().screens[0].root.clone();
        assert!(root_after.find_node(&id_a).unwrap().hidden);
        assert!(root_after.find_node(&id_b).unwrap().hidden);

        // Lock All -> both locked
        click_button("Lock All");
        let root_after = project.get_untracked().screens[0].root.clone();
        assert!(root_after.find_node(&id_a).unwrap().locked);
        assert!(root_after.find_node(&id_b).unwrap().locked);

        // Wrap in HStack -> both wrapped in one HStack and wrapper becomes selection
        click_button("HStack");
        let root_after = project.get_untracked().screens[0].root.clone();
        assert_eq!(root_after.children.len(), 1);
        assert!(matches!(
            root_after.children[0].widget,
            Widget::HStack { .. }
        ));
        assert_eq!(root_after.children[0].children.len(), 2);
        assert_eq!(selection.get_untracked().len(), 1);
    }

    #[test]
    fn top_level_inspector_sections_use_disclosure_groups_and_collapse() {
        let inspecting = Inspecting::new(Widget::Button {
            text: "Go".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let root = View::new()
            .style(Style::new().width(320.0).height(2000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 2000.0, &mut FlatMeasurer)
            .expect("layout");

        let mut props_header = None;
        let mut disclosure_labels = Vec::new();
        tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && let Some(lbl) = v.a11y().label.as_deref()
            {
                disclosure_labels.push((lbl.to_string(), v.a11y().expanded));
                if lbl == "Properties" {
                    props_header = tree.get_bounds(v.id());
                }
            }
        });
        assert!(
            disclosure_labels
                .iter()
                .any(|(l, exp)| l == "Properties" && *exp == Some(true)),
            "Properties should be an expanded disclosure group, got {disclosure_labels:?}"
        );
        assert!(
            disclosure_labels
                .iter()
                .any(|(l, exp)| l == "Events" && *exp == Some(false)),
            "Events should start collapsed when empty, got {disclosure_labels:?}"
        );

        let b = props_header.expect("Properties header bounds");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(b.x + 12.0, b.y + b.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        assert!(
            !inspecting.inspector.sec_properties.get_untracked(),
            "clicking Properties disclosure header should collapse it"
        );
    }

    #[test]
    fn inspector_scrollbar_sits_flush_at_panel_edge_without_overlapping_inputs() {
        let inspecting = Inspecting::new(Widget::Label { text: "73%".into() });
        // Prime selection cache (first build resets scroll on node change).
        let _ = inspecting.inspector.build();
        // Seed overflowing scroll bounds so the scrollbar is built and laid out.
        inspecting.inspector.scroll.scroll_signal().update(|s| {
            s.set_vertical_bounds(1200.0, 400.0);
        });
        inspecting.inspector.scroll.scrollbar_signal().update(|b| {
            b.opacity = 1.0;
        });

        let root = View::new()
            .style(Style::new().width(280.0).height(400.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(280.0, 400.0, &mut FlatMeasurer)
            .expect("layout");

        let (_, bar_rect) = tree
            .view_by_key("inspector-scrollbar")
            .expect("inspector scrollbar");
        assert!(
            (bar_rect.x + bar_rect.width - 280.0).abs() <= 2.0,
            "scrollbar right ({}) should sit flush against the 280px panel edge",
            bar_rect.x + bar_rect.width
        );

        let mut field_count = 0usize;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(bounds) = tree.get_bounds(v.id())
            {
                field_count += 1;
                assert!(
                    bounds.x + bounds.width <= bar_rect.x + 0.5,
                    "text field right ({}) must not overlap scrollbar left ({})",
                    bounds.x + bounds.width,
                    bar_rect.x
                );
            }
        });
        assert!(field_count >= 2, "expected Name and Text fields");
    }

    #[test]
    fn tooltip_and_validation_sections_render_and_preview_cleanly() {
        let inspecting = Inspecting::new(Widget::TextInput {
            placeholder: "you@example.com".into(),
            value: String::new(),
        });
        let node_id = inspecting.id.clone();
        inspecting.project.update(|proj| {
            if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
                node.tooltip = Some(TooltipConfig {
                    text: "Work email".into(),
                    shortcut: Some("\u{2318}E".into()),
                    placement: TooltipPlacement::Below,
                });
                node.validation = vec![
                    ValidationRule::new(ValidationType::Required, "Email required"),
                    ValidationRule::new(ValidationType::Email, "Invalid email"),
                ];
            }
        });
        inspecting.inspector.sec_tooltip.set(true);
        inspecting.inspector.sec_validation.set(true);

        let root = View::new()
            .style(Style::new().width(320.0).height(2400.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 2400.0, &mut FlatMeasurer)
            .expect("layout");

        let mut labels = Vec::new();
        tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && let Some(lbl) = v.a11y().label.as_deref()
            {
                labels.push(lbl.to_string());
            }
        });
        assert!(
            labels.iter().any(|l| l == "Tooltip"),
            "missing Tooltip section: {labels:?}"
        );
        assert!(
            labels.iter().any(|l| l == "Validation"),
            "missing Validation section: {labels:?}"
        );
        assert!(
            tree.view_by_key("inspector-tooltip-preview").is_some(),
            "tooltip inline preview should render when tooltip text is non-empty"
        );
        assert!(
            tree.view_by_key("inspector-validation-error-preview")
                .is_some(),
            "error preview toggle should render when validation rules exist"
        );
    }

    #[test]
    fn reactions_and_shortcuts_render_in_event_and_project_inspectors() {
        let inspecting = Inspecting::new(Widget::Button {
            text: "Delete".into(),
            variant: ButtonVariant::Danger,
            icon: None,
        });
        let node_id = inspecting.id.clone();
        inspecting.project.update(|proj| {
            if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
                node.events
                    .insert("on_click".into(), EventAction::handler("DeleteItem"));
            }
            proj.toast_reactions
                .insert("DeleteItem".into(), ToastReaction::new("Item deleted"));
            proj.confirmation_guards.insert(
                "DeleteItem".into(),
                ConfirmationGuard::new("Delete Item", "This cannot be undone."),
            );
            proj.keyboard_shortcuts.push(KeyboardShortcut::new(
                "Delete",
                vec![crate::description::ShortcutModifier::Cmd],
                "DeleteItem",
            ));
        });
        inspecting.inspector.sec_events.set(true);

        // Single-selection Event inspector with inline toast + guard previews + shortcut recorder
        let root = View::new()
            .style(Style::new().width(320.0).height(2600.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("event inspector view");
        tree.compute_layout_with_text(320.0, 2600.0, &mut FlatMeasurer)
            .expect("layout");
        assert!(
            tree.view_by_key("inspector-shortcut-record-on_click")
                .is_some(),
            "shortcut recorder button should render"
        );
        assert!(
            tree.view_by_key("inspector-toast-preview-on_click")
                .is_some(),
            "inline toast preview should render"
        );
        assert!(
            tree.view_by_key("inspector-guard-preview-on_click")
                .is_some(),
            "inline guard dialog preview should render"
        );

        // Recording a shortcut commits to project and auto-populates tooltip hint when present
        inspecting.project.update(|proj| {
            if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
                node.tooltip = Some(TooltipConfig {
                    text: "Delete this item".into(),
                    shortcut: None,
                    placement: TooltipPlacement::Above,
                });
            }
        });
        inspecting
            .inspector
            .recording_shortcut
            .set(Some(ShortcutRecordTarget::ForEvent {
                event: "DeleteItem".into(),
                node_id: Some(node_id.clone()),
            }));
        let claimed = inspecting.inspector.commit_recorded_shortcut(
            lumina::Key::Backspace,
            lumina::Modifiers {
                meta: cfg!(target_os = "macos"),
                ctrl: !cfg!(target_os = "macos"),
                shift: false,
                alt: false,
            },
        );
        assert!(claimed);
        assert!(
            inspecting
                .inspector
                .recording_shortcut
                .get_untracked()
                .is_none()
        );
        let proj_after = inspecting.project.get_untracked();
        assert_eq!(proj_after.keyboard_shortcuts[0].key, "Backspace");
        assert!(
            proj_after.screens[0]
                .root
                .find_node(&node_id)
                .and_then(|n| n.tooltip.as_ref())
                .and_then(|t| t.shortcut.as_ref())
                .is_some(),
            "recording a shortcut should auto-populate unset tooltip shortcut hint"
        );

        // Project-level Screen inspector (no selection) shows all three overview sections
        inspecting.inspector.selection.set(HashSet::new());
        inspecting.inspector.sec_toast_reactions.set(true);
        inspecting.inspector.sec_confirmation_guards.set(true);
        inspecting.inspector.sec_keyboard_shortcuts.set(true);
        let proj_root = View::new()
            .style(Style::new().width(320.0).height(2600.0))
            .child(inspecting.inspector.build());
        let mut proj_tree = ViewTree::new(proj_root).expect("project inspector view");
        proj_tree
            .compute_layout_with_text(320.0, 2600.0, &mut FlatMeasurer)
            .expect("layout");
        let mut sections = Vec::new();
        proj_tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && let Some(lbl) = v.a11y().label.as_deref()
            {
                sections.push(lbl.to_string());
            }
        });
        assert!(
            sections.iter().any(|s| s.starts_with("Toast Reactions")),
            "missing Toast Reactions section: {sections:?}"
        );
        assert!(
            sections
                .iter()
                .any(|s| s.starts_with("Confirmation Guards")),
            "missing Confirmation Guards section: {sections:?}"
        );
        assert!(
            sections.iter().any(|s| s.starts_with("Keyboard Shortcuts")),
            "missing Keyboard Shortcuts section: {sections:?}"
        );
    }

    #[test]
    fn event_remove_and_shortcut_clear_buttons_have_distinct_keys_and_hover() {
        lumina_ui::reset_build_ids();
        let inspecting = Inspecting::new(Widget::Button {
            text: "Action".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let node_id = inspecting.id.clone();
        inspecting.project.update(|proj| {
            if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
                node.events
                    .insert("on_click".into(), EventAction::handler("Action"));
            }
            proj.keyboard_shortcuts.push(KeyboardShortcut::new(
                "n",
                vec![crate::description::ShortcutModifier::Cmd],
                "Action",
            ));
        });
        inspecting.inspector.sec_events.set(true);

        let root = View::new()
            .style(Style::new().width(320.0).height(1200.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("event inspector view");
        tree.compute_layout_with_text(320.0, 1200.0, &mut FlatMeasurer)
            .expect("layout");

        let mut remove_btn = None;
        let mut clear_btn = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button {
                match v.a11y().label.as_deref() {
                    Some("Remove on_click") => {
                        remove_btn = Some((v.id(), v.get_key().expect("keyed").to_string()));
                    }
                    Some("Clear shortcut") => {
                        clear_btn = Some((v.id(), v.get_key().expect("keyed").to_string()));
                    }
                    _ => {}
                }
            }
        });
        let (remove_id, remove_key) = remove_btn.expect("Remove on_click button");
        let (clear_id, clear_key) = clear_btn.expect("Clear shortcut button");
        assert_ne!(
            remove_key, clear_key,
            "the two × buttons must not share a key"
        );

        let rb = tree.get_bounds(remove_id).expect("remove bounds");
        let _cb = tree.get_bounds(clear_id).expect("clear bounds");
        let mut ctx = InteractionContext::new();
        let rx = rb.x + rb.width * 0.5;
        let ry = rb.y + rb.height * 0.5;
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Move);
        assert!(
            ctx.is_hovered(&remove_key),
            "Remove on_click should be hovered"
        );
        assert!(
            !ctx.is_hovered(&clear_key),
            "Clear shortcut must not steal hover from Remove on_click"
        );

        tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Up);
        let proj = inspecting.project.get_untracked();
        assert!(
            proj.screens[0]
                .root
                .find_node(&node_id)
                .unwrap()
                .events
                .is_empty(),
            "clicking Remove on_click must remove the event binding"
        );
        assert_eq!(
            proj.keyboard_shortcuts.len(),
            1,
            "clicking Remove on_click must not clear the shortcut"
        );
    }

    #[test]
    fn inspector_states_section_header_add_rename_and_layout() {
        let mut proj = Project::new("InspStates");
        let card = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Order Card")
            .with_child(WidgetNode::new(Widget::Label {
                text: "Orders".into(),
            }));
        let card_id = card.id.0.clone();
        proj.screens[0].root.children.push(card);

        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::from([card_id.clone()]));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let active_states = Signal::new(BTreeMap::new());
        let insp = InspectorState::new(
            project.clone(),
            active_screen,
            selection.clone(),
            undo,
            ToastHost::new(),
        )
        .with_active_states(active_states.clone());

        // Invalid state name rejected, valid name accepted and activates new state.
        assert!(insp.add_node_state(&card_id, "default").is_err());
        assert!(insp.add_node_state(&card_id, "loading").is_ok());
        assert_eq!(
            active_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("loading")
        );

        // Inspector build shows the state-specific header and state rows cleanly.
        let mut tree = ViewTree::new(insp.build()).expect("inspector states tree");
        tree.compute_layout(300.0, 800.0).expect("inspector layout");
        assert!(
            tree.find_view_by_key("inspector-state-row-default")
                .is_some()
        );
        assert!(
            tree.find_view_by_key("inspector-state-row-loading")
                .is_some()
        );
        assert!(tree.find_view_by_key("inspector-add-state-btn").is_some());
        let row_bounds = tree
            .get_bounds(
                tree.find_view_by_key("inspector-state-row-loading")
                    .unwrap(),
            )
            .expect("loading row bounds");
        assert!(
            row_bounds.width > 40.0 && row_bounds.height >= 20.0,
            "unexpected state row bounds: {row_bounds:?}"
        );

        // Rename and remove work cleanly.
        assert!(insp.rename_node_state(&card_id, "loading", "empty").is_ok());
        assert_eq!(
            active_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("empty")
        );
        insp.remove_node_state(&card_id, "empty");
        assert!(active_states.get_untracked().is_empty());
        assert!(selection.get_untracked().contains(&card_id));
    }

    #[test]
    fn style_slider_rows_accept_large_values_full_radius_and_explicit_zero() {
        let inspecting = Inspecting::new(Widget::Panel { glass: None });
        let _ = inspecting.inspector.build();
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Flex");
            s.insert("Visual");
        });

        // Helper: find the TextField sharing the same row as a keyed slider and type `text`.
        let type_next_to_slider = |slider_key: &str, text: &str| {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let slider_id = tree.find_view_by_key(slider_key).expect("slider key");
            let sb = tree.get_bounds(slider_id).expect("slider bounds");
            let mut target = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::TextField
                    && let Some(b) = tree.get_bounds(v.id())
                    && (b.y + b.height * 0.5 - (sb.y + sb.height * 0.5)).abs() < 12.0
                    && b.x > sb.x
                {
                    target = Some(b);
                }
            });
            let field = target.expect("paired number input");
            assert!(
                field.x >= sb.x + sb.width - 0.5,
                "slider and number input must not overlap"
            );
            let mut ctx = InteractionContext::new();
            let press =
                PointerEvent::new(field.x + field.width * 0.5, field.y + field.height * 0.5);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
            tree.handle_ime_event(
                &ctx,
                ImeEvent::ReplaceRange {
                    range: (0, usize::MAX),
                    text: text.to_string(),
                },
            );
        };

        // Corner radius past the slider's 64px soft track persists unclamped.
        type_next_to_slider("style-corner-radius", "200");
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .corner_radius,
            Some(200.0)
        );
        // Rebuilding the inspector keeps the large value intact.
        let _ = inspecting.inspector.build();
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .corner_radius,
            Some(200.0)
        );

        // Border width and Flex Grow past their 10px/10x soft tracks persist unclamped.
        type_next_to_slider("style-border-width", "24");
        type_next_to_slider("style-flex-grow", "12");
        let style = inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .clone();
        assert_eq!(style.border_width, Some(Edges::Uniform(24.0)));
        assert_eq!(style.flex_grow, Some(12.0));

        // Clicking the Full button sets Radius::Full (9999.0) and exports Radius::Full.
        let click_button = |key_or_label: &str, by_key: bool| {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let bounds = if by_key {
                let id = tree.find_view_by_key(key_or_label).expect("button by key");
                tree.get_bounds(id).expect("button bounds")
            } else {
                let mut found = None;
                tree.for_each_view(|v| {
                    if v.a11y().role == Role::Button
                        && v.a11y().label.as_deref() == Some(key_or_label)
                    {
                        found = tree.get_bounds(v.id());
                    }
                });
                found.expect("button by label")
            };
            let mut ctx = InteractionContext::new();
            let click = PointerEvent::new(
                bounds.x + bounds.width * 0.5,
                bounds.y + bounds.height * 0.5,
            );
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        };

        let full_radius = Radius::Full.resolve(&lumina::RadiusScale::default());
        click_button("style-corner-radius-full", true);
        let proj_full = inspecting.project.get_untracked();
        assert_eq!(
            proj_full.screens[0].root.children[0].style.corner_radius,
            Some(full_radius)
        );
        let exported = crate::export::generate(&proj_full).expect("export");
        assert!(
            exported.ui_rs.contains("Radius::Full"),
            "Full corner radius must emit Radius::Full"
        );

        // Full button and Clear Corner Radius button sit cleanly side by side without overlap.
        {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let full_b = tree
                .get_bounds(tree.find_view_by_key("style-corner-radius-full").unwrap())
                .expect("full bounds");
            let mut clear_b = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::Button
                    && v.a11y().label.as_deref() == Some("Clear Corner Radius")
                {
                    clear_b = tree.get_bounds(v.id());
                }
            });
            let clear_b = clear_b.expect("Clear Corner Radius button");
            assert!(
                clear_b.x >= full_b.x + full_b.width - 0.5,
                "Full ({full_b:?}) and Clear ({clear_b:?}) must not overlap"
            );
        }

        // Explicitly typing 0 stores Some(0.0) (sharp corners), distinct from None.
        type_next_to_slider("style-corner-radius", "0");
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .corner_radius,
            Some(0.0)
        );

        // Clicking Clear Corner Radius resets back to None (theme default).
        click_button("Clear Corner Radius", false);
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .corner_radius,
            None
        );
        assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
    }

    #[test]
    fn inspector_breakpoint_scope_edits_responsive_overrides_without_touching_base() {
        let inspecting = Inspecting::new(Widget::HStack { gap: Some(16.0) });

        // Prime the inspector cache for this node, then switch breakpoint scope to Compact
        // and expand Visual so the Full corner radius button is visible.
        let _ = inspecting.inspector.build();
        inspecting
            .inspector
            .active_breakpoint_scope
            .set(Some(ResponsiveSizeClass::Compact));
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Visual");
        });

        let click_key = |key: &str| {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let vid = tree.find_view_by_key(key).expect(key);
            let b = tree.get_bounds(vid).expect("bounds");
            let cx = b.x + b.width * 0.5;
            let cy = b.y + b.height * 0.5;
            let mut ctx = InteractionContext::new();
            let click = PointerEvent::new(cx, cy);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        };

        click_key("inspector-bp-dir-1");
        click_key("inspector-bp-vis-2");
        click_key("style-corner-radius-full");

        let proj = inspecting.project.get_untracked();
        let node = &proj.screens[0].root.children[0];
        // Base properties remain completely untouched
        assert_eq!(node.widget, Widget::HStack { gap: Some(16.0) });
        assert!(!node.hidden);
        assert_eq!(node.style.corner_radius, None);

        // Compact override holds all three edits
        let ov = node
            .responsive_override(ResponsiveSizeClass::Compact)
            .expect("compact override");
        assert_eq!(ov.direction, Some(StackDirection::Vertical));
        assert_eq!(ov.hidden, Some(true));
        assert!(ov.style.corner_radius.is_some());

        // Clear removes the entire Compact override cleanly
        click_key("inspector-bp-clear-override");
        let proj_after = inspecting.project.get_untracked();
        let node_after = &proj_after.screens[0].root.children[0];
        assert!(!node_after.has_responsive_overrides());
    }

    #[test]
    fn inspector_per_edge_border_editor_toggles_and_updates_individual_edges() {
        let inspecting = Inspecting::new(Widget::Panel { glass: None });
        inspecting.project.update(|p| {
            let s = &mut p.screens[0].root.children[0].style;
            s.border_width = Some(Edges::Uniform(1.0));
            s.border_color = Some(BorderColors::Uniform(ColorValue::hex("#3B82F6")));
        });
        let _ = inspecting.inspector.build();
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Visual");
        });

        let click_key = |key: &str| {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let vid = tree.find_view_by_key(key).expect(key);
            let b = tree.get_bounds(vid).expect("bounds");
            let mut ctx = InteractionContext::new();
            let click = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        };

        // Switch to Per Edge mode — uniform 1px becomes Individual { 1, 1, 1, 1 }.
        click_key("style-border-mode-bar-1");
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .border_width,
            Some(Edges::Individual {
                top: 1.0,
                right: 1.0,
                bottom: 1.0,
                left: 1.0,
            })
        );

        // Edit Left border width to 5px via the Left number input.
        {
            let root = View::new()
                .style(Style::new().width(320.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let left_id = tree
                .find_view_by_key("style-border-left-w")
                .expect("left border number input");
            let lb = tree.get_bounds(left_id).expect("bounds");
            let mut field = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::TextField
                    && let Some(b) = tree.get_bounds(v.id())
                    && b.x >= lb.x - 1.0
                    && b.x + b.width <= lb.x + lb.width + 1.0
                    && b.y >= lb.y - 1.0
                    && b.y + b.height <= lb.y + lb.height + 1.0
                {
                    field = Some(b);
                }
            });
            let fb = field.expect("left border text field");
            let mut ctx = InteractionContext::new();
            let click = PointerEvent::new(fb.x + fb.width * 0.5, fb.y + fb.height * 0.5);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
            tree.handle_ime_event(
                &ctx,
                ImeEvent::ReplaceRange {
                    range: (0, usize::MAX),
                    text: "5".to_string(),
                },
            );
        }

        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .border_width,
            Some(Edges::Individual {
                top: 1.0,
                right: 1.0,
                bottom: 1.0,
                left: 5.0,
            })
        );

        // Switching back to All collapses to the prominent edge (5px).
        click_key("style-border-mode-bar-0");
        assert_eq!(
            inspecting.project.get_untracked().screens[0].root.children[0]
                .style
                .border_width,
            Some(Edges::Uniform(5.0))
        );
    }

    #[test]
    fn inspector_color_well_alpha_slider_persists_across_rebuild() {
        use lumina::OverlayResolver;
        use lumina_ui::overlay::StandardResolver;

        let inspecting = Inspecting::new(Widget::VStack { gap: None });
        // First build primes the node cache (which resets expanded sections).
        let _ = inspecting.inspector.build();
        inspecting.inspector.expanded_style_sections.update(|s| {
            s.insert("Visual");
        });

        let build_tree = || {
            let root = View::new()
                .style(Style::new().width(360.0).height(4000.0))
                .child(inspecting.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(360.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            tree
        };

        // Click the Background color well to open its popover.
        let mut tree = build_tree();
        let well_id = tree
            .find_view_by_key("__style_Background__")
            .expect("Background color well");
        let well_b = tree.get_bounds(well_id).expect("well bounds");
        let mut ctx = InteractionContext::new();
        let well_pt = PointerEvent::new(
            well_b.x + well_b.width * 0.5,
            well_b.y + well_b.height * 0.5,
        );
        tree.handle_pointer_event(&mut ctx, well_pt, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, well_pt, PointerEventKind::Up);

        // Resolve the open popover and find the alpha slider bar.
        let resolver = StandardResolver::new();
        let mut layers = resolver.resolve(&tree, &mut FlatMeasurer, (360.0, 4000.0));
        assert_eq!(layers.len(), 1, "Background swatch opens one popover");
        let mut pop_tree = layers.pop().unwrap().tree;

        let find_alpha_bar = |t: &ViewTree| -> (lumina::ViewId, String) {
            t.view_node_pairs()
                .map(|(id, _)| *id)
                .find_map(|id| {
                    let a = t.get_a11y(id)?;
                    let lbl = a.label.as_deref()?;
                    (a.role == Role::Slider && lbl.starts_with("Opacity:"))
                        .then(|| (id, lbl.to_string()))
                })
                .expect("Opacity slider in color picker popover")
        };

        let (alpha_id, initial_lbl) = find_alpha_bar(&pop_tree);
        assert_eq!(initial_lbl, "Opacity: 100%");

        // Click at 25% along the alpha bar (in window coordinates — pop_tree
        // applies its own RenderTransform offset during hit-testing).
        let alpha_b = pop_tree.get_bounds(alpha_id).expect("alpha bar bounds");
        let origin = pop_tree.transform().map_or((0.0, 0.0), |t| t.offset);
        let click_x = origin.0 + alpha_b.x + alpha_b.width * 0.25;
        let click_y = origin.1 + alpha_b.y + alpha_b.height * 0.5;
        let mut pop_ctx = InteractionContext::new();
        let click = PointerEvent::new(click_x, click_y);
        pop_tree.handle_pointer_event(&mut pop_ctx, click, PointerEventKind::Down);
        pop_tree.handle_pointer_event(&mut pop_ctx, click, PointerEventKind::Up);

        // The document must record an 8-digit #RRGGBBAA hex with ~25% alpha.
        let proj = inspecting.project.get_untracked();
        let bg = proj.screens[0].root.children[0]
            .style
            .background
            .as_ref()
            .expect("background color written");
        assert_eq!(
            bg.0.len(),
            9,
            "translucent color serializes as #RRGGBBAA: {}",
            bg.0
        );
        let parsed = bg.to_color().expect("valid #RRGGBBAA");
        assert!(
            (parsed.a - 0.25).abs() < 0.03,
            "stored alpha should be ~0.25, got {} ({})",
            parsed.a,
            bg.0
        );
        assert_eq!(validate(&proj), Ok(()));

        // Rebuild the inspector (simulating the reactive rebuild after edit)
        // and re-resolve the popover: swatch_state::seed must NOT reset alpha
        // back to 100%.
        let rebuilt = build_tree();
        let layers_after = resolver.resolve(&rebuilt, &mut FlatMeasurer, (360.0, 4000.0));
        assert_eq!(layers_after.len(), 1, "popover stays open after rebuild");
        let (_, after_lbl) = find_alpha_bar(&layers_after[0].tree);
        assert_ne!(
            after_lbl, "Opacity: 100%",
            "alpha must not snap back to 100% on rebuild"
        );
        assert!(
            after_lbl == "Opacity: 25%"
                || after_lbl == "Opacity: 24%"
                || after_lbl == "Opacity: 26%",
            "expected ~25% opacity after rebuild, got {after_lbl}"
        );
    }
}
