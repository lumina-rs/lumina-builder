//! Inspector — typed property editing for the selected widget.
//!
//! When a single widget is selected on the canvas, the inspector shows its
//! type-specific properties with appropriate editors. Changes write back
//! to the document signal and the canvas updates in real time.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{Color, FontWeight, Role, Signal, View, clone};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, ColorSwatchState, ControlSize, NumberInputState,
    SelectState, TextFieldState, ToastHost, button, confirm_dialog, disclosure_group, panel,
    scroll_view, with_control_size,
};
use lumina_ui::{PresentExt, Radius, ScrollController, ScrollState, StateStore};

use crate::canvas::resolve_project_theme;
use crate::description::{
    ComponentId, KeyboardShortcut, MaterialRef, NodeStyle, Project, ResponsiveSizeClass, Widget,
    WidgetNode, state_variant_name, validate_state_name,
};
use crate::edit;
use crate::undo::UndoStack;

mod components;
mod events;
mod helpers;
mod props;
mod reactions;
mod responsive;
mod screen;
mod sections;
mod style;
#[cfg(test)]
mod tests;

use events::{available_events_for_project, build_event_editors};
use helpers::name_editor;
use props::{BindingCtx, build_property_editors};
use responsive::build_responsive_scope_controls;
use screen::{build_multi_selection_inspector, build_screen_inspector};
use sections::{
    build_accessibility_editors, build_repeater_editors, build_states_editors,
    build_tooltip_editors, build_validation_editors,
};
use style::{build_style_editors, initial_expanded_style_sections};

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
    pub active_component: Signal<Option<ComponentId>>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    cache: StateStore,
    /// Last scope key passed to `cache.scope(...)`, tracked separately so
    /// scroll resets and disclosure auto-expansion know when selection or
    /// responsive scope changed.
    last_scope_key: Rc<RefCell<Option<String>>>,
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
    pub(super) sec_component_props: Signal<bool>,
    pub(super) sec_component_events: Signal<bool>,
    sec_component_instance: Signal<bool>,
    /// Optional callbacks connecting Inspector component actions to Canvas/Workspace.
    pub(super) on_edit_component: Option<Rc<dyn Fn(ComponentId)>>,
    pub(super) on_exit_component: Option<Rc<dyn Fn()>>,
    pub(super) on_detach_instance: Option<Rc<dyn Fn(String)>>,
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
    /// Optional callback that opens the Locales & Fluent Strings (`.ftl`) editor modal.
    pub(super) on_open_i18n_editor: Option<Rc<dyn Fn(Option<String>)>>,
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
    /// Action registry for formatting live shortcut hints in undo toasts.
    actions: lumina_ui::ActionRegistry,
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
            active_component: Signal::new(None),
            selection,
            undo,
            toasts,
            cache: StateStore::new(),
            last_scope_key: Rc::new(RefCell::new(None)),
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
            sec_component_props: Signal::new(true),
            sec_component_events: Signal::new(true),
            sec_component_instance: Signal::new(true),
            on_edit_component: None,
            on_exit_component: None,
            on_detach_instance: None,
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
            on_open_i18n_editor: None,
            active_artboard: Signal::new(0),
            active_breakpoint_scope: Signal::new(None),
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
            custom_widgets_revision: Signal::new(0),
            preview_pole: Signal::new(crate::theme_editor::ThemePole::Light),
            actions: crate::keybindings::default_registry(),
        }
    }

    /// Cancels and closes any pending modified-state deletion dialog.
    pub(crate) fn cancel_delete_state(&self) {
        self.pending_delete_state.set(None);
        self.delete_state_modal_visible.set(false);
    }

    /// Connects the inspector to the shared active-component signal and master/detach callbacks.
    pub fn with_component_editing(
        mut self,
        active_component: Signal<Option<ComponentId>>,
        on_edit: impl Fn(ComponentId) + 'static,
        on_exit: impl Fn() + 'static,
        on_detach: impl Fn(String) + 'static,
    ) -> Self {
        self.active_component = active_component;
        self.on_edit_component = Some(Rc::new(on_edit));
        self.on_exit_component = Some(Rc::new(on_exit));
        self.on_detach_instance = Some(Rc::new(on_detach));
        self
    }

    /// Shares the canvas light/dark preview pole so inline contrast badges track it live.
    pub fn with_preview_pole(mut self, pole: Signal<crate::theme_editor::ThemePole>) -> Self {
        self.preview_pole = pole;
        self
    }

    /// Switches the Inspector to a responsive breakpoint scope and expands
    /// `Responsive Layout` so visibility/direction/gap overrides are visible immediately.
    pub fn inspect_responsive_class(&self, class: ResponsiveSizeClass) {
        self.active_breakpoint_scope.set(Some(class));
        self.expanded_style_sections.update(|set| {
            set.insert("Responsive Layout");
        });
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

    /// Connects the Inspector's "Edit Translations (.ftl)…" actions to open the i18n editor modal.
    pub fn with_open_i18n_editor(mut self, f: impl Fn(Option<String>) + 'static) -> Self {
        self.on_open_i18n_editor = Some(Rc::new(f));
        self
    }

    /// Shares the active artboard index signal with the canvas (§1.10).
    pub fn with_active_artboard(mut self, active_artboard: Signal<usize>) -> Self {
        self.active_artboard = active_artboard;
        self
    }

    /// Connects the Inspector to the shared live `ActionRegistry` for dynamic shortcut hints.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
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
            return Err(format!("State \"{name}\" already exists"));
        }
        if owner
            .states
            .keys()
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "Conflicts with generated code name \"{new_variant}\""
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
        let undo_shortcut = self
            .actions
            .shortcut_display(crate::keybindings::EDIT_UNDO)
            .unwrap_or_else(|| crate::shortcuts::undo().display());
        self.toasts.info(format!(
            "Deleted state \"{state_name}\" — press {undo_shortcut} to undo"
        ));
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
            return Err(format!("State \"{old_name}\" not found"));
        }
        if owner.states.contains_key(new_name) {
            return Err(format!("State \"{new_name}\" already exists"));
        }
        if owner
            .states
            .keys()
            .filter(|k| k.as_str() != old_name)
            .any(|k| state_variant_name(k) == new_variant)
        {
            return Err(format!(
                "Conflicts with generated code name \"{new_variant}\""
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
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        #[cfg(feature = "profiler")]
        let build_start = Instant::now();

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let header = label("Inspector")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .build()
            .role(Role::Heading { level: 2 });
        let sel = self.selection.get();
        let proj = self.project.get();
        let active_comp_id = self.active_component.get();
        let active_comp_def = active_comp_id
            .as_ref()
            .and_then(|cid| proj.component_by_id(cid));
        let idx = self.active_screen.get();
        let Some(doc) = active_comp_def
            .map(|c| &c.root)
            .or_else(|| proj.screens.get(idx).map(|s| &s.root))
        else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let _ = self.assets_revision.get();
        let scope = self.active_breakpoint_scope.get();
        let _ = self.custom_widgets_revision.get();
        let edits = DocRef {
            project: self.project.clone(),
            active_screen: self.active_screen.clone(),
            active_component: self.active_component.clone(),
            undo: self.undo.clone(),
            toasts: self.toasts.clone(),
            assets: self.assets.clone(),
            assets_revision: self.assets_revision.clone(),
            project_file: self.project_file.clone(),
            on_open_icon_browser: self.on_open_icon_browser.clone(),
            style_scope: scope,
            custom_widgets: self.custom_widgets.clone(),
        };

        // No widget selected — inspect the active ComponentDef master or active Screen.
        if sel.is_empty() {
            if let Some(comp) = active_comp_def {
                let comp_key = format!("__component_{}__", comp.id.0);
                {
                    let prev = self.last_scope_key.borrow_mut().replace(comp_key.clone());
                    let changed = prev.as_deref() != Some(comp_key.as_str());
                    self.cache.scope(&comp_key);
                    if changed {
                        self.scroll.scroll_signal().set(ScrollState::new());
                    }
                }
                let comp_items = components::build_component_def_inspector(
                    self,
                    &edits,
                    &self.cache,
                    comp,
                    &proj,
                    &*theme,
                );
                return build_panel(header, comp_items, &self.scroll);
            }
            let Some(screen) = proj.screens.get(idx) else {
                return build_panel(header, Vec::new(), &self.scroll);
            };
            let ab_idx = self.active_artboard.get();
            let screen_prefix = format!("__screen_{idx}_");
            let screen_key = format!("{screen_prefix}ab_{ab_idx}__");
            {
                let prev = self.last_scope_key.borrow_mut().replace(screen_key.clone());
                let same_screen = prev
                    .as_deref()
                    .is_some_and(|p| p.starts_with(&screen_prefix));
                let changed = prev.as_deref() != Some(screen_key.as_str());
                self.cache.scope(&screen_key);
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
                let prev = self.last_scope_key.borrow_mut().replace(multi_key.clone());
                let changed = prev.as_deref() != Some(multi_key.as_str());
                self.cache.scope(&multi_key);
                if changed {
                    self.scroll.scroll_signal().set(ScrollState::new());
                }
            }
            let multi_items = build_multi_selection_inspector(self, &edits, doc, &sel, &*theme);
            return build_panel(header, multi_items, &self.scroll);
        }

        // Single selection
        let Some(id) = sel.iter().next() else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let Some(node) = doc.find_node(id) else {
            return build_panel(
                header,
                vec![label("Widget not found.").caption().build()],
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
            let prev = self.last_scope_key.borrow_mut().replace(cache_key.clone());
            let node_changed = prev.as_deref() != Some(cache_key.as_str());
            let prev_base_id = prev.as_deref().and_then(|k| k.split("::").next());
            let same_node_scope_switch = prev_base_id == Some(id.as_str());
            self.cache.scope(&cache_key);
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
            let enc_owner_name = enc_owner.display_name().to_string();
            let (enc_bg, enc_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.10);
            let enc_border = enc_fg.with_alpha(0.45);
            sections.push(
                hstack(vec![
                    widgets::icon(crate::icons::STATES_BADGE_ICON)
                        .size(12.0)
                        .color(enc_fg)
                        .build(),
                    label(format!("{enc_owner_name} \u{00B7} {enc_state}"))
                        .caption()
                        .color(enc_fg)
                        .weight(FontWeight::Medium)
                        .build(),
                    spacer().into(),
                    button("Default")
                        .variant(UiButtonVariant::Ghost)
                        .theme(&*theme)
                        .on_click(clone!(
                            [self => insp, enc_owner.id.0 => enc_owner_id],
                            move || insp.select_node_state(&enc_owner_id, None)
                        ))
                        .build(),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(move |s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(enc_bg)
                        .border(1.0, enc_border)
                        .corner_radius(Radius::Md)
                }),
            );
        }

        let ctx = NodeEditorCtx::new(&edits, &self.cache, id, &*theme);

        // Identity section: widget type badge + name editor
        let widget_heading = match node.widget {
            Widget::ComponentInstance { .. } => "Component Instance",
            Widget::ComponentSlot => "Component Slot",
            _ => node.widget.type_name(),
        };
        let identity = vstack(vec![
            label(widget_heading)
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .weight(FontWeight::Bold)
                .build(),
            name_editor(ctx, node.name.as_deref().unwrap_or("")),
        ])
        .gap(Space::Sm)
        .build()
        .fill_width();
        sections.push(identity);

        let mut primary_groups: Vec<View> = Vec::new();

        let enclosing_repeater = doc.ancestor_repeater(id);
        let i18n_enabled = proj.i18n.fluent_enabled || !proj.i18n.locales.is_empty();
        let i18n_keys = if i18n_enabled {
            proj.i18n.all_message_keys()
        } else {
            Vec::new()
        };
        let binding_ctx = BindingCtx {
            repeater: enclosing_repeater,
            component: active_comp_def,
            bindings: &node.bindings,
            i18n_enabled,
            i18n_keys,
            i18n: &proj.i18n,
            on_open_i18n_editor: self.on_open_i18n_editor.as_ref(),
        };

        // Component Instance section (replaces generic Properties when inspecting an instance)
        if let Widget::ComponentInstance {
            component_id,
            overrides,
        } = &node.widget
        {
            let outer_props = active_comp_def.map(|c| c.props.as_slice()).unwrap_or(&[]);
            let inst_rows = components::build_component_instance_section(
                self,
                ctx,
                node,
                component_id,
                overrides,
                &proj,
                enclosing_repeater,
                outer_props,
            );
            sections.push(divider().build());
            sections.push(section_disclosure(
                "Component",
                &self.sec_component_instance,
                inst_rows,
                &*theme,
            ));
        }

        // Properties section
        #[cfg(feature = "profiler")]
        let props_start = Instant::now();

        let mut props = build_property_editors(ctx, &node.widget, &binding_ctx);
        if let Some(comp) = active_comp_def
            && node.id.0 != comp.root.id.0
        {
            props.push(components::build_component_visibility_binding_row(
                ctx,
                node,
                &comp.id,
                &comp.props,
            ));
        }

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
            ctx,
            node,
            &proj.breakpoints,
            scope,
            active_ab_class,
            &self.active_breakpoint_scope,
            &expanded,
            &self.expanded_style_sections,
        ));

        let active_pole = self.preview_pole.get();
        let style_editors = build_style_editors(
            ctx,
            idx,
            &proj,
            active_pole,
            &node.widget,
            &inspected_style,
            &expanded,
            &self.expanded_style_sections,
            self.on_edit_material.as_ref(),
        );
        sections.extend(style_editors);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:style_editors", style_start.elapsed());

        // Behavior & interactivity sections (collapsed by default unless configured)
        // Repeater section (containers only)
        if node.widget.is_container() {
            let rep_editors = build_repeater_editors(ctx, node.repeater.as_ref());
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
                ctx,
                &node.widget,
                &node.validation,
                node.validation_trigger,
                &self.error_preview_nodes,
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
            let tt_editors =
                build_tooltip_editors(ctx, node.tooltip.as_ref(), auto_shortcut, &*app_theme);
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
                ctx,
                node,
                auto_shortcut.as_deref(),
                adj_label.as_deref(),
            );
            primary_groups.push(section_disclosure(
                "Accessibility",
                &self.sec_accessibility,
                a11y_editors,
                &*theme,
            ));
        }

        // Events section
        let avail_events = available_events_for_project(&node.widget, &proj);
        if !avail_events.is_empty() || !node.events.is_empty() {
            let screen_names: Vec<String> = proj.screens.iter().map(|s| s.name.clone()).collect();
            let app_theme = resolve_project_theme(&proj);
            let ev_editors = build_event_editors(
                self,
                ctx,
                &node.events,
                &node.widget,
                enclosing_repeater,
                &proj,
                &screen_names,
                idx,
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
        view.modal(
            &self.delete_state_modal_visible,
            clone!(
                [self.pending_delete_state => pending, self.delete_state_modal_visible => visible, self => insp],
                move || {
                    let Some((owner_id, state_name)) = pending.get_untracked() else {
                        return View::new();
                    };
                    let msg = format!(
                        "State \"{state_name}\" has been modified from the default subtree. Remove it and discard its widgets?"
                    );
                    confirm_dialog("Remove State", &msg)
                        .danger(true)
                        .confirm_label("Remove")
                        .on_confirm(clone!(
                            [insp, pending, visible, owner_id, state_name],
                            move || {
                                insp.remove_node_state(&owner_id, &state_name);
                                pending.set(None);
                                visible.set(false);
                            }
                        ))
                        .on_cancel(clone!([pending, visible], move || {
                            pending.set(None);
                            visible.set(false);
                        }))
                        .build()
                }
            ),
        )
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
        vstack(body_items).gap(Space::Sm).build().fill_width()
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
        .flush()
        .build(vec![header, scrollable])
        .with_style(|s| s.width_percent(100.0).height_percent(100.0))
        .role(Role::Group)
        .label("Inspector")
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
    active_component: Signal<Option<ComponentId>>,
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
        let comp_id = self.active_component.get_untracked();
        let idx = self.active_screen.get_untracked();
        let id = id.to_string();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            let root = if let Some(ref cid) = comp_id {
                proj.component_by_id_mut(cid).map(|c| &mut c.root)
            } else {
                proj.screens.get_mut(idx).map(|s| &mut s.root)
            };
            if let Some(root) = root
                && let Some(node) = root.find_node_mut(&id)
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
        let comp_id = self.active_component.get_untracked();
        let idx = self.active_screen.get_untracked();
        let id = id.to_string();
        edit::commit_coalesced(
            &self.project,
            &self.undo,
            &self.toasts,
            coalesce_key,
            move |proj| {
                let root = if let Some(ref cid) = comp_id {
                    proj.component_by_id_mut(cid).map(|c| &mut c.root)
                } else {
                    proj.screens.get_mut(idx).map(|s| &mut s.root)
                };
                if let Some(root) = root
                    && let Some(node) = root.find_node_mut(&id)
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

    /// Edits the project as one undoable step (used for screen- and component-level properties).
    fn update_project(&self, f: impl FnOnce(&mut Project) + 'static) {
        edit::commit(&self.project, &self.undo, &self.toasts, f);
    }

    /// Like [`Self::update_project`], returning whether validation accepted the edit.
    fn update_project_checked(&self, f: impl FnOnce(&mut Project) + 'static) -> bool {
        edit::commit(&self.project, &self.undo, &self.toasts, f)
    }

    /// Edits the active screen's or active component's root tree as one undoable step.
    fn update_active_root(&self, f: impl FnOnce(&mut WidgetNode) + 'static) {
        let comp_id = self.active_component.get_untracked();
        let idx = self.active_screen.get_untracked();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            let root = if let Some(ref cid) = comp_id {
                proj.component_by_id_mut(cid).map(|c| &mut c.root)
            } else {
                proj.screens.get_mut(idx).map(|s| &mut s.root)
            };
            if let Some(root) = root {
                f(root);
            }
        });
    }
}

// =============================================================================
// NodeEditorCtx & Owned NodeHandle
// =============================================================================

/// Borrowed context threaded through single-node inspector builders so helpers
/// share `(doc, cache, node_id, theme)` without repeating 4 parameters at every
/// call site.
#[derive(Clone, Copy)]
struct NodeEditorCtx<'a> {
    doc: &'a DocRef,
    cache: &'a StateStore,
    node_id: &'a str,
    theme: &'a dyn lumina_ui::theme::Theme,
}

/// Owned `'static` edit handle cloned from [`NodeEditorCtx`] for widget event
/// closures, eliminating repetitive `doc.clone()` + `node_id.to_string()` pairs.
#[derive(Clone)]
struct NodeHandle {
    doc: DocRef,
    node_id: String,
}

impl NodeHandle {
    fn update_node(&self, f: impl FnOnce(&mut WidgetNode) + 'static) {
        self.doc.update_node(&self.node_id, f);
    }

    fn update_node_coalesced(&self, coalesce_key: &str, f: impl FnOnce(&mut WidgetNode) + 'static) {
        self.doc
            .update_node_coalesced(&self.node_id, coalesce_key, f);
    }

    fn update_style(&self, f: impl FnOnce(&mut NodeStyle) + 'static) {
        self.doc.update_style(&self.node_id, f);
    }
}

impl<'a> NodeEditorCtx<'a> {
    fn new(
        doc: &'a DocRef,
        cache: &'a StateStore,
        node_id: &'a str,
        theme: &'a dyn lumina_ui::theme::Theme,
    ) -> Self {
        Self {
            doc,
            cache,
            node_id,
            theme,
        }
    }

    /// Clones an owned `'static` handle for use inside widget callbacks.
    fn handle(self) -> NodeHandle {
        NodeHandle {
            doc: self.doc.clone(),
            node_id: self.node_id.to_string(),
        }
    }

    fn text_state(self, key: &str, value: &str) -> TextFieldState {
        self.cache.text(key, value)
    }

    fn draft_text_state(self, key: &str, initial: &str) -> TextFieldState {
        self.cache.text_draft(key, initial)
    }

    fn number_state(self, key: &str, value: f32) -> NumberInputState {
        self.cache.number(key, value)
    }

    fn select_state(self, key: &str, value: usize) -> SelectState {
        self.cache.select_index(key, value)
    }

    fn opt_select_state(self, key: &str, value: Option<usize>) -> SelectState {
        self.cache.select(key, value)
    }

    fn persistent_bool(self, key: &str, initial: bool) -> Signal<bool> {
        self.cache.bool(key, initial)
    }

    fn error_signal(self, key: &str) -> Signal<Option<String>> {
        self.cache.opt_string(key)
    }

    fn swatch_state(self, key: &str, color: Color) -> ColorSwatchState {
        self.cache.swatch(key, color)
    }
}
