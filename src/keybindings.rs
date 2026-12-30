//! User-remappable keyboard bindings, persistence, and conflict validation.
//!
//! Design of record: `docs/completed/custom-keybindings.md`.
//!
//! Only user overrides (bindings differing from factory defaults) are persisted
//! to `keybindings.json` (native) or `localStorage` (web). New actions added in
//! future versions automatically inherit their defaults without migration.

use std::collections::BTreeMap;

use lumina::{Key, Modifier, Modifiers, Shortcut};
use lumina_ui::{ActionBinding, ActionId, ActionRegistry, ActionSpec};
use serde::{Deserialize, Serialize};

use crate::shortcuts;

// =============================================================================
// Stable Action IDs
// =============================================================================

pub const FILE_NEW: ActionId = ActionId("file.new");
pub const FILE_OPEN: ActionId = ActionId("file.open");
pub const FILE_SAVE: ActionId = ActionId("file.save");
pub const FILE_SAVE_AS: ActionId = ActionId("file.save_as");
pub const FILE_EXPORT: ActionId = ActionId("file.export");
pub const FILE_EXPORT_PDF: ActionId = ActionId("file.export_pdf");
pub const FILE_VERSION_HISTORY: ActionId = ActionId("file.version_history");

pub const EDIT_UNDO: ActionId = ActionId("edit.undo");
pub const EDIT_REDO: ActionId = ActionId("edit.redo");
pub const EDIT_CUT: ActionId = ActionId("edit.cut");
pub const EDIT_COPY: ActionId = ActionId("edit.copy");
pub const EDIT_PASTE: ActionId = ActionId("edit.paste");
pub const EDIT_DUPLICATE: ActionId = ActionId("edit.duplicate");
pub const EDIT_DELETE: ActionId = ActionId("edit.delete");
pub const EDIT_SELECT_ALL: ActionId = ActionId("edit.select_all");
pub const EDIT_TOGGLE_LOCK: ActionId = ActionId("edit.toggle_lock");
pub const EDIT_TOGGLE_HIDE: ActionId = ActionId("edit.toggle_hide");

pub const CANVAS_WRAP: ActionId = ActionId("canvas.wrap");
pub const CANVAS_UNWRAP: ActionId = ActionId("canvas.unwrap");
pub const CANVAS_CREATE_COMPONENT: ActionId = ActionId("canvas.create_component");
pub const CANVAS_DETACH_INSTANCE: ActionId = ActionId("canvas.detach_instance");
pub const CANVAS_SEARCH: ActionId = ActionId("canvas.search");
pub const CANVAS_PREVIEW: ActionId = ActionId("canvas.preview");
pub const PREVIEW_CYCLE_STATES: ActionId = ActionId("preview.cycle_states");
pub const CANVAS_DISMISS: ActionId = ActionId("canvas.dismiss");

pub const WORKSPACE_SCREENS: ActionId = ActionId("workspace.screens");
pub const WORKSPACE_FLOW: ActionId = ActionId("workspace.flow");
pub const WORKSPACE_THEME: ActionId = ActionId("workspace.theme");
pub const WORKSPACE_MATERIALS: ActionId = ActionId("workspace.materials");
pub const WORKSPACE_DISTRIBUTE: ActionId = ActionId("workspace.distribute");

pub const TOOLS_SELECT: ActionId = ActionId("tools.select");
pub const TOOLS_HAND: ActionId = ActionId("tools.hand");

pub const VIEW_ZOOM_IN: ActionId = ActionId("view.zoom_in");
pub const VIEW_ZOOM_OUT: ActionId = ActionId("view.zoom_out");
pub const VIEW_ZOOM_FIT: ActionId = ActionId("view.zoom_fit");
pub const VIEW_ZOOM_100: ActionId = ActionId("view.zoom_100");
pub const VIEW_ZOOM_SELECTION: ActionId = ActionId("view.zoom_selection");
pub const VIEW_UI_SCALE_UP: ActionId = ActionId("view.ui_scale_up");
pub const VIEW_UI_SCALE_DOWN: ActionId = ActionId("view.ui_scale_down");
pub const VIEW_CYCLE_THEME: ActionId = ActionId("view.cycle_theme");
pub const VIEW_CYCLE_ARTBOARD_PRESET: ActionId = ActionId("view.cycle_artboard_preset");
pub const VIEW_FLIP_ARTBOARD_ORIENTATION: ActionId = ActionId("view.flip_artboard_orientation");
pub const VIEW_FOCUS_OVERLAY: ActionId = ActionId("view.focus_overlay");
pub const VIEW_FOCUS_PREV: ActionId = ActionId("view.focus_prev");
pub const VIEW_FOCUS_NEXT: ActionId = ActionId("view.focus_next");
pub const VIEW_CYCLE_COLOR_VISION: ActionId = ActionId("view.cycle_color_vision");
pub const VIEW_A11Y_REPORT: ActionId = ActionId("view.a11y_report");
pub const VIEW_DESIGN_LINT: ActionId = ActionId("view.design_lint");
pub const VIEW_LINT_BADGES: ActionId = ActionId("view.lint_badges");
pub const VIEW_CANVAS_GRID: ActionId = ActionId("view.canvas_grid");

pub const ALIGN_LEFT: ActionId = ActionId("alignment.left");
pub const ALIGN_RIGHT: ActionId = ActionId("alignment.right");
pub const ALIGN_TOP: ActionId = ActionId("alignment.top");
pub const ALIGN_BOTTOM: ActionId = ActionId("alignment.bottom");
pub const ALIGN_CENTER_H: ActionId = ActionId("alignment.center_h");
pub const ALIGN_CENTER_V: ActionId = ActionId("alignment.center_v");
pub const ALIGN_DISTRIBUTE_H: ActionId = ActionId("alignment.distribute_h");
pub const ALIGN_DISTRIBUTE_V: ActionId = ActionId("alignment.distribute_v");

pub const APP_COMMAND_PALETTE: ActionId = ActionId("app.command_palette");
pub const APP_PREFERENCES: ActionId = ActionId("app.preferences");
pub const APP_KEYBOARD_DIRECTORY: ActionId = ActionId("app.keyboard_directory");
pub const APP_VIEW_GUIDE: ActionId = ActionId("app.view_guide");
pub const APP_QUIT: ActionId = ActionId("app.quit");

/// Returns the factory specification for one action ID, used by `main.rs`
/// when registering handlers and by tests constructing default registries.
pub fn spec_for(id: ActionId) -> ActionSpec {
    match id.0 {
        "file.new" => ActionSpec::new(FILE_NEW, "New project")
            .category("File")
            .default_shortcut(shortcuts::new_project()),
        "file.open" => ActionSpec::new(FILE_OPEN, "Open project")
            .category("File")
            .default_shortcut(shortcuts::open_project()),
        "file.save" => ActionSpec::new(FILE_SAVE, "Save")
            .category("File")
            .default_shortcut(shortcuts::save()),
        "file.save_as" => ActionSpec::new(FILE_SAVE_AS, "Save As")
            .category("File")
            .default_shortcut(shortcuts::save_as()),
        "file.export" => ActionSpec::new(FILE_EXPORT, "Export Rust project")
            .category("File")
            .default_shortcut(shortcuts::export()),
        "file.export_pdf" => ActionSpec::new(FILE_EXPORT_PDF, "Export Vector PDF deck")
            .category("File")
            .default_shortcut(shortcuts::export_pdf()),
        "file.version_history" => ActionSpec::new(FILE_VERSION_HISTORY, "Version history")
            .category("File")
            .default_shortcut(shortcuts::version_history()),

        "edit.undo" => ActionSpec::new(EDIT_UNDO, "Undo")
            .category("Edit")
            .default_shortcut(shortcuts::undo()),
        "edit.redo" => ActionSpec::new(EDIT_REDO, "Redo")
            .category("Edit")
            .default_shortcut(shortcuts::redo()),
        "edit.cut" => ActionSpec::new(EDIT_CUT, "Cut")
            .category("Edit")
            .default_shortcut(shortcuts::cut()),
        "edit.copy" => ActionSpec::new(EDIT_COPY, "Copy")
            .category("Edit")
            .default_shortcut(shortcuts::copy()),
        "edit.paste" => ActionSpec::new(EDIT_PASTE, "Paste")
            .category("Edit")
            .default_shortcut(shortcuts::paste()),
        "edit.duplicate" => ActionSpec::new(EDIT_DUPLICATE, "Duplicate")
            .category("Edit")
            .default_shortcut(shortcuts::duplicate()),
        "edit.delete" => ActionSpec::new(EDIT_DELETE, "Delete selected")
            .category("Edit")
            .default_shortcut(shortcuts::delete_selected())
            .alternate_shortcut(shortcuts::delete_selected_forward()),
        "edit.select_all" => ActionSpec::new(EDIT_SELECT_ALL, "Select all")
            .category("Edit")
            .default_shortcut(shortcuts::select_all()),
        "edit.toggle_lock" => ActionSpec::new(EDIT_TOGGLE_LOCK, "Lock / unlock selected")
            .category("Edit")
            .default_shortcut(shortcuts::toggle_lock()),
        "edit.toggle_hide" => ActionSpec::new(EDIT_TOGGLE_HIDE, "Hide / show selected")
            .category("Edit")
            .default_shortcut(shortcuts::toggle_hide()),

        "canvas.wrap" => ActionSpec::new(CANVAS_WRAP, "Wrap in container")
            .category("Canvas")
            .default_shortcut(shortcuts::wrap_in_container()),
        "canvas.unwrap" => ActionSpec::new(CANVAS_UNWRAP, "Unwrap container")
            .category("Canvas")
            .default_shortcut(shortcuts::unwrap_container()),
        "canvas.create_component" => ActionSpec::new(CANVAS_CREATE_COMPONENT, "Create component")
            .category("Canvas")
            .default_shortcut(shortcuts::create_component()),
        "canvas.detach_instance" => {
            ActionSpec::new(CANVAS_DETACH_INSTANCE, "Detach component instance")
                .category("Canvas")
                .default_shortcut(shortcuts::detach_instance())
        }
        "canvas.search" => ActionSpec::new(CANVAS_SEARCH, "Search project")
            .category("Canvas")
            .default_shortcut(shortcuts::search_project()),
        "canvas.dismiss" => ActionSpec::new(CANVAS_DISMISS, "Dismiss / cancel")
            .category("Canvas")
            .default_shortcut(shortcuts::dismiss())
            .global(true),

        "workspace.screens" => ActionSpec::new(WORKSPACE_SCREENS, "Screens workspace")
            .category("Workspace")
            .default_shortcut(shortcuts::workspace_screens()),
        "workspace.flow" => ActionSpec::new(WORKSPACE_FLOW, "Flow workspace")
            .category("Workspace")
            .default_shortcut(shortcuts::workspace_flow()),
        "workspace.theme" => ActionSpec::new(WORKSPACE_THEME, "Theme workspace")
            .category("Workspace")
            .default_shortcut(shortcuts::workspace_theme()),
        "workspace.materials" => ActionSpec::new(WORKSPACE_MATERIALS, "Materials workspace")
            .category("Workspace")
            .default_shortcut(shortcuts::workspace_materials()),
        "workspace.distribute" => ActionSpec::new(WORKSPACE_DISTRIBUTE, "Distribute workspace")
            .category("Workspace")
            .default_shortcut(shortcuts::workspace_distribute()),

        "tools.select" => ActionSpec::new(TOOLS_SELECT, "Selection tool")
            .category("Tools")
            .default_shortcut(shortcuts::selection_tool()),
        "tools.hand" => ActionSpec::new(TOOLS_HAND, "Hand tool (pan)")
            .category("Tools")
            .default_shortcut(shortcuts::hand_tool()),

        "view.zoom_in" => ActionSpec::new(VIEW_ZOOM_IN, "Zoom in")
            .category("View")
            .default_shortcut(shortcuts::zoom_in())
            .alternate_shortcut(shortcuts::zoom_in_alt()),
        "view.zoom_out" => ActionSpec::new(VIEW_ZOOM_OUT, "Zoom out")
            .category("View")
            .default_shortcut(shortcuts::zoom_out()),
        "view.zoom_fit" => ActionSpec::new(VIEW_ZOOM_FIT, "Zoom to fit")
            .category("View")
            .default_shortcut(shortcuts::zoom_to_fit()),
        "view.zoom_100" => ActionSpec::new(VIEW_ZOOM_100, "Zoom to 100%")
            .category("View")
            .default_shortcut(shortcuts::zoom_to_100()),
        "view.zoom_selection" => ActionSpec::new(VIEW_ZOOM_SELECTION, "Zoom to selection")
            .category("View")
            .default_shortcut(shortcuts::zoom_to_selection()),
        "canvas.preview" => ActionSpec::new(CANVAS_PREVIEW, "Live Preview")
            .category("View")
            .default_shortcut(shortcuts::preview()),
        "preview.cycle_states" => ActionSpec::new(PREVIEW_CYCLE_STATES, "Cycle preview states")
            .category("View")
            .default_shortcut(shortcuts::preview_cycle_states()),
        "view.ui_scale_up" => ActionSpec::new(VIEW_UI_SCALE_UP, "Increase UI size")
            .category("View")
            .default_shortcut(shortcuts::increase_ui_size()),
        "view.ui_scale_down" => ActionSpec::new(VIEW_UI_SCALE_DOWN, "Decrease UI size")
            .category("View")
            .default_shortcut(shortcuts::decrease_ui_size()),
        "view.cycle_theme" => ActionSpec::new(VIEW_CYCLE_THEME, "Cycle Light / Dark")
            .category("View")
            .default_shortcut(shortcuts::cycle_theme()),
        "view.cycle_artboard_preset" => {
            ActionSpec::new(VIEW_CYCLE_ARTBOARD_PRESET, "Cycle artboard size preset")
                .category("View")
                .default_shortcut(shortcuts::cycle_artboard_preset())
        }
        "view.flip_artboard_orientation" => {
            ActionSpec::new(VIEW_FLIP_ARTBOARD_ORIENTATION, "Flip artboard orientation")
                .category("View")
                .default_shortcut(shortcuts::flip_artboard_orientation())
        }
        "view.focus_overlay" => ActionSpec::new(VIEW_FOCUS_OVERLAY, "Focus order overlay")
            .category("View")
            .default_shortcut(shortcuts::focus_overlay()),
        "view.focus_prev" => ActionSpec::new(VIEW_FOCUS_PREV, "Previous focus stop")
            .category("View")
            .default_shortcut(shortcuts::focus_prev_stop()),
        "view.focus_next" => ActionSpec::new(VIEW_FOCUS_NEXT, "Next focus stop")
            .category("View")
            .default_shortcut(shortcuts::focus_next_stop()),
        "view.cycle_color_vision" => {
            ActionSpec::new(VIEW_CYCLE_COLOR_VISION, "Cycle color vision profile")
                .category("View")
                .default_shortcut(shortcuts::cycle_color_vision())
        }
        "view.a11y_report" => ActionSpec::new(VIEW_A11Y_REPORT, "Accessibility report")
            .category("View")
            .default_shortcut(shortcuts::a11y_report()),
        "view.design_lint" => ActionSpec::new(VIEW_DESIGN_LINT, "Design Lint panel")
            .category("View")
            .default_shortcut(shortcuts::design_lint()),
        "view.lint_badges" => ActionSpec::new(VIEW_LINT_BADGES, "Canvas lint badges")
            .category("View")
            .default_shortcut(shortcuts::lint_badges()),
        "view.canvas_grid" => ActionSpec::new(VIEW_CANVAS_GRID, "Canvas pasteboard grid")
            .category("View")
            .default_shortcut(shortcuts::canvas_grid()),

        "alignment.left" => ActionSpec::new(ALIGN_LEFT, "Align left")
            .category("Alignment")
            .default_shortcut(shortcuts::align_left()),
        "alignment.right" => ActionSpec::new(ALIGN_RIGHT, "Align right")
            .category("Alignment")
            .default_shortcut(shortcuts::align_right()),
        "alignment.top" => ActionSpec::new(ALIGN_TOP, "Align top")
            .category("Alignment")
            .default_shortcut(shortcuts::align_top()),
        "alignment.bottom" => ActionSpec::new(ALIGN_BOTTOM, "Align bottom")
            .category("Alignment")
            .default_shortcut(shortcuts::align_bottom()),
        "alignment.center_h" => ActionSpec::new(ALIGN_CENTER_H, "Center horizontally")
            .category("Alignment")
            .default_shortcut(shortcuts::center_horizontally()),
        "alignment.center_v" => ActionSpec::new(ALIGN_CENTER_V, "Center vertically")
            .category("Alignment")
            .default_shortcut(shortcuts::center_vertically()),
        "alignment.distribute_h" => ActionSpec::new(ALIGN_DISTRIBUTE_H, "Distribute horizontally")
            .category("Alignment")
            .default_shortcut(shortcuts::distribute_horizontally()),
        "alignment.distribute_v" => ActionSpec::new(ALIGN_DISTRIBUTE_V, "Distribute vertically")
            .category("Alignment")
            .default_shortcut(shortcuts::distribute_vertically()),

        "app.command_palette" => ActionSpec::new(APP_COMMAND_PALETTE, "Command Palette")
            .category("App")
            .default_shortcut(shortcuts::command_palette()),
        "app.preferences" => ActionSpec::new(APP_PREFERENCES, "Preferences")
            .category("App")
            .default_shortcut(shortcuts::preferences()),
        "app.keyboard_directory" => ActionSpec::new(APP_KEYBOARD_DIRECTORY, "Keyboard Shortcuts")
            .category("App")
            .default_shortcut(shortcuts::keyboard_directory()),
        "app.view_guide" => ActionSpec::new(APP_VIEW_GUIDE, "View Guide")
            .category("App")
            .default_shortcut(shortcuts::view_guide()),
        "app.quit" => ActionSpec::new(APP_QUIT, "Quit")
            .category("App")
            .default_shortcut(shortcuts::quit()),
        other => ActionSpec::new(id, other),
    }
}

/// Ordered list of every remappable action ID in display order.
pub const ALL_ACTION_IDS: &[ActionId] = &[
    FILE_NEW,
    FILE_OPEN,
    FILE_SAVE,
    FILE_SAVE_AS,
    FILE_EXPORT,
    FILE_EXPORT_PDF,
    FILE_VERSION_HISTORY,
    EDIT_UNDO,
    EDIT_REDO,
    EDIT_CUT,
    EDIT_COPY,
    EDIT_PASTE,
    EDIT_DUPLICATE,
    EDIT_DELETE,
    EDIT_SELECT_ALL,
    EDIT_TOGGLE_LOCK,
    EDIT_TOGGLE_HIDE,
    CANVAS_WRAP,
    CANVAS_UNWRAP,
    CANVAS_CREATE_COMPONENT,
    CANVAS_DETACH_INSTANCE,
    CANVAS_SEARCH,
    CANVAS_DISMISS,
    WORKSPACE_SCREENS,
    WORKSPACE_FLOW,
    WORKSPACE_THEME,
    WORKSPACE_MATERIALS,
    WORKSPACE_DISTRIBUTE,
    TOOLS_SELECT,
    TOOLS_HAND,
    VIEW_ZOOM_IN,
    VIEW_ZOOM_OUT,
    VIEW_ZOOM_FIT,
    VIEW_ZOOM_100,
    VIEW_ZOOM_SELECTION,
    CANVAS_PREVIEW,
    PREVIEW_CYCLE_STATES,
    VIEW_UI_SCALE_UP,
    VIEW_UI_SCALE_DOWN,
    VIEW_CYCLE_THEME,
    VIEW_CYCLE_ARTBOARD_PRESET,
    VIEW_FLIP_ARTBOARD_ORIENTATION,
    VIEW_FOCUS_OVERLAY,
    VIEW_FOCUS_PREV,
    VIEW_FOCUS_NEXT,
    VIEW_CYCLE_COLOR_VISION,
    VIEW_A11Y_REPORT,
    VIEW_DESIGN_LINT,
    VIEW_LINT_BADGES,
    VIEW_CANVAS_GRID,
    ALIGN_LEFT,
    ALIGN_RIGHT,
    ALIGN_TOP,
    ALIGN_BOTTOM,
    ALIGN_CENTER_H,
    ALIGN_CENTER_V,
    ALIGN_DISTRIBUTE_H,
    ALIGN_DISTRIBUTE_V,
    APP_COMMAND_PALETTE,
    APP_PREFERENCES,
    APP_KEYBOARD_DIRECTORY,
    APP_VIEW_GUIDE,
    APP_QUIT,
];

/// Creates an [`ActionRegistry`] seeded with every builder action's default
/// binding (used by tests and standalone components before `main.rs` attaches
/// handlers).
pub fn default_registry() -> ActionRegistry {
    let reg = ActionRegistry::new();
    for &id in ALL_ACTION_IDS {
        reg.register(spec_for(id));
    }
    reg
}

/// Formats a live action's shortcut for tooltip display: `"Label (⌘S)"` when
/// bound, or bare `"Label"` when unbound.
pub fn tooltip_with_shortcut(label: &str, actions: &ActionRegistry, id: ActionId) -> String {
    match actions.shortcut(id) {
        Some(sc) => format!("{label} ({})", sc.display()),
        None => label.to_string(),
    }
}

/// Converts a physical keypress + modifiers into a platform-portable
/// [`Shortcut`] (`Primary` for Cmd on macOS / Ctrl elsewhere).
pub fn shortcut_from_key_event(key: Key, mods: Modifiers) -> Shortcut {
    let mac = lumina::platform::mac_keyboard_conventions();
    let mut list = Vec::new();
    if mac {
        if mods.meta {
            list.push(Modifier::Primary);
        }
        if mods.ctrl {
            list.push(Modifier::Ctrl);
        }
    } else {
        if mods.ctrl {
            list.push(Modifier::Primary);
        }
        if mods.meta {
            list.push(Modifier::Cmd);
        }
    }
    if mods.alt {
        list.push(Modifier::Alt);
    }
    if mods.shift {
        list.push(Modifier::Shift);
    }
    Shortcut::with_modifiers(list, key).normalized()
}

// =============================================================================
// Persistence (`keybindings.json` / `localStorage`)
// =============================================================================

const KEYBINDINGS_SCHEMA_VERSION: u32 = 1;
#[cfg(target_arch = "wasm32")]
const WEB_KEYBINDINGS_KEY: &str = "lumina_builder.keybindings.v1";

/// On-disk JSON format for `keybindings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindingsFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub bindings: BTreeMap<String, Option<Shortcut>>,
}

fn default_version() -> u32 {
    KEYBINDINGS_SCHEMA_VERSION
}

impl Default for KeybindingsFile {
    fn default() -> Self {
        Self {
            version: KEYBINDINGS_SCHEMA_VERSION,
            bindings: BTreeMap::new(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn keybindings_path() -> std::path::PathBuf {
    crate::preferences::config_dir().join("keybindings.json")
}

/// Loads persisted user keybinding overrides (empty map if absent or unreadable).
pub fn load_overrides() -> BTreeMap<String, Option<Shortcut>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = keybindings_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return BTreeMap::new();
        };
        match serde_json::from_str::<KeybindingsFile>(&raw) {
            Ok(file) => file.bindings,
            Err(e) => {
                eprintln!("Warning: could not parse {}: {e}", path.display());
                BTreeMap::new()
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
            return BTreeMap::new();
        };
        let Ok(Some(raw)) = storage.get_item(WEB_KEYBINDINGS_KEY) else {
            return BTreeMap::new();
        };
        serde_json::from_str::<KeybindingsFile>(&raw)
            .map(|f| f.bindings)
            .unwrap_or_default()
    }
}

/// Persists only user overrides from `actions` to disk / `localStorage`.
/// Removes the file when all actions are back on factory defaults.
pub fn save_from_registry(actions: &ActionRegistry) {
    save_overrides(&actions.overrides());
}

/// Persists `overrides` (removing the backing file when empty).
pub fn save_overrides(overrides: &BTreeMap<String, Option<Shortcut>>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = keybindings_path();
        if overrides.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = KeybindingsFile {
            version: KEYBINDINGS_SCHEMA_VERSION,
            bindings: overrides.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&file) {
            let _ = std::fs::write(&path, json);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
            return;
        };
        if overrides.is_empty() {
            let _ = storage.remove_item(WEB_KEYBINDINGS_KEY);
            return;
        }
        let file = KeybindingsFile {
            version: KEYBINDINGS_SCHEMA_VERSION,
            bindings: overrides.clone(),
        };
        if let Ok(json) = serde_json::to_string(&file) {
            let _ = storage.set_item(WEB_KEYBINDINGS_KEY, &json);
        }
    }
}

// =============================================================================
// Conflict Prevention
// =============================================================================

/// Result of validating a proposed shortcut at assignment time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingConflict {
    /// Another action already uses this exact shortcut.
    DirectCollision { action: ActionId, name: String },
    /// This combo is reserved by the operating system and the app will never receive it.
    OsReserved { reason: &'static str },
    /// This global shortcut shadows a standard text-editing command.
    TextEditingShadow { action: &'static str },
    /// Another bound shortcut shares the same key with a strict superset/subset of modifiers.
    ModifierSubsetHint {
        other_name: String,
        other_shortcut: Shortcut,
    },
}

/// Validates `proposed` before assigning it to `for_action`.
pub fn validate_binding(
    proposed: &Shortcut,
    for_action: ActionId,
    is_global: bool,
    bindings: &[ActionBinding],
) -> Vec<BindingConflict> {
    let norm = proposed.normalized();
    let mut conflicts = Vec::new();

    if let Some(reason) = os_reserved_reason(&norm) {
        conflicts.push(BindingConflict::OsReserved { reason });
    }

    for entry in bindings {
        if entry.id == for_action {
            continue;
        }
        if let Some(ref cur) = entry.current_shortcut {
            let cur_norm = cur.normalized();
            if cur_norm == norm {
                conflicts.push(BindingConflict::DirectCollision {
                    action: entry.id,
                    name: entry.display_name.clone(),
                });
            } else if cur_norm.key == norm.key
                && !norm.modifiers.is_empty()
                && norm.modifiers.len() < cur_norm.modifiers.len()
                && norm
                    .modifiers
                    .iter()
                    .all(|m| cur_norm.modifiers.contains(m))
            {
                conflicts.push(BindingConflict::ModifierSubsetHint {
                    other_name: entry.display_name.clone(),
                    other_shortcut: cur_norm,
                });
            }
        }
        if let Some(ref alt) = entry.alternate_shortcut
            && alt.normalized() == norm
        {
            conflicts.push(BindingConflict::DirectCollision {
                action: entry.id,
                name: entry.display_name.clone(),
            });
        }
    }

    if is_global && let Some(action) = text_editing_shadow(&norm) {
        conflicts.push(BindingConflict::TextEditingShadow { action });
    }

    conflicts
}

/// Checks the platform-conditional OS-reserved shortcut deny-list.
fn os_reserved_reason(sc: &Shortcut) -> Option<&'static str> {
    let mac = lumina::platform::mac_keyboard_conventions();
    let has = |m: Modifier| sc.modifiers.contains(&m);
    let primary =
        has(Modifier::Primary) || (mac && has(Modifier::Cmd)) || (!mac && has(Modifier::Ctrl));
    let shift = has(Modifier::Shift);
    let alt = has(Modifier::Alt);
    let ctrl = has(Modifier::Ctrl);

    if mac {
        if primary && !shift && !alt && !ctrl {
            return match sc.key {
                Key::H => Some("Hide application (macOS)"),
                Key::M => Some("Minimize window (macOS)"),
                Key::Q => Some("Quit application (macOS)"),
                Key::Tab => Some("Application switcher (macOS)"),
                Key::Space => Some("Spotlight search (macOS)"),
                _ => None,
            };
        }
        if primary && alt && !shift && !ctrl && sc.key == Key::H {
            return Some("Hide other applications (macOS)");
        }
        if primary && shift && !alt && !ctrl {
            return match sc.key {
                Key::Num3 | Key::Num4 | Key::Num5 => Some("System screenshot (macOS)"),
                _ => None,
            };
        }
        if primary && ctrl && !shift && !alt && sc.key == Key::Q {
            return Some("Lock screen (macOS)");
        }
    } else {
        if has(Modifier::Cmd) {
            return Some("Super / OS key combination");
        }
        if primary && alt && !shift && sc.key == Key::Delete {
            return Some("System security screen");
        }
        if alt && !primary && !shift && sc.key == Key::Tab {
            return Some("Window switcher");
        }
        if alt && !primary && !shift && sc.key == Key::F4 {
            return Some("Close window");
        }
    }
    None
}

/// Checks whether a global shortcut overlaps standard text-editing commands.
fn text_editing_shadow(sc: &Shortcut) -> Option<&'static str> {
    let has_primary = sc.modifiers.contains(&Modifier::Primary);
    let has_shift = sc.modifiers.contains(&Modifier::Shift);
    let has_alt = sc.modifiers.contains(&Modifier::Alt);
    let has_ctrl = sc.modifiers.contains(&Modifier::Ctrl);

    if has_primary && !has_alt && !has_ctrl && !has_shift {
        return match sc.key {
            Key::A => Some("Select All"),
            Key::C => Some("Copy"),
            Key::V => Some("Paste"),
            Key::X => Some("Cut"),
            Key::Z => Some("Undo"),
            _ => None,
        };
    }
    if has_primary && has_shift && !has_alt && !has_ctrl && sc.key == Key::Z {
        return Some("Redo");
    }
    if !sc.modifiers.is_empty()
        && matches!(
            sc.key,
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Backspace | Key::Delete
        )
    {
        return Some("Text cursor / deletion navigation");
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn default_registry_contains_all_actions() {
        let reg = default_registry();
        assert_eq!(reg.bindings().len(), ALL_ACTION_IDS.len());
        assert_eq!(
            reg.shortcut(FILE_SAVE),
            Some(shortcuts::save().normalized())
        );
        assert!(!reg.has_overrides());
    }

    #[test]
    fn validate_binding_detects_direct_collision_and_modifier_subset_hint() {
        let reg = default_registry();
        let bindings = reg.bindings();

        // Direct collision with Paste (Primary+V).
        let c = validate_binding(&shortcuts::paste(), FILE_SAVE, false, &bindings);
        assert!(c.iter().any(|x| matches!(
            x,
            BindingConflict::DirectCollision { action, .. } if *action == EDIT_PASTE
        )));

        // Re-assigning Save's own shortcut does not self-collide.
        let self_check = validate_binding(&shortcuts::save(), FILE_SAVE, false, &bindings);
        assert!(
            !self_check
                .iter()
                .any(|x| matches!(x, BindingConflict::DirectCollision { .. }))
        );

        // Modifier-subset hint: Primary+E when Primary+Shift+E (Export) is bound.
        let subset = validate_binding(
            &Shortcut::new(Modifier::Primary, Key::E),
            FILE_SAVE,
            false,
            &bindings,
        );
        assert!(subset.iter().any(|x| matches!(
            x,
            BindingConflict::ModifierSubsetHint { other_name, .. } if other_name == "Export Rust project"
        )));
    }

    #[test]
    fn validate_binding_blocks_os_reserved_and_warns_global_text_shadow() {
        let reg = default_registry();
        let bindings = reg.bindings();

        lumina::platform::set_mac_keyboard_conventions(Some(true));
        let mac_res = validate_binding(
            &Shortcut::new(Modifier::Primary, Key::Space),
            FILE_SAVE,
            false,
            &bindings,
        );
        assert!(
            mac_res
                .iter()
                .any(|x| matches!(x, BindingConflict::OsReserved { .. }))
        );

        lumina::platform::set_mac_keyboard_conventions(Some(false));
        let win_res = validate_binding(
            &Shortcut::new(Modifier::Alt, Key::F4),
            FILE_SAVE,
            false,
            &bindings,
        );
        assert!(
            win_res
                .iter()
                .any(|x| matches!(x, BindingConflict::OsReserved { .. }))
        );
        lumina::platform::set_mac_keyboard_conventions(None);

        // Global text-editing shadow warning on Cmd+C when is_global = true, not when false.
        let shadow_global = validate_binding(&shortcuts::copy(), CANVAS_DISMISS, true, &bindings);
        assert!(
            shadow_global
                .iter()
                .any(|x| matches!(x, BindingConflict::TextEditingShadow { action: "Copy" }))
        );
        let shadow_local = validate_binding(&shortcuts::copy(), FILE_SAVE, false, &bindings);
        assert!(
            !shadow_local
                .iter()
                .any(|x| matches!(x, BindingConflict::TextEditingShadow { .. }))
        );
    }

    #[test]
    fn keybindings_file_round_trips_and_apply_overrides_resolves_startup_collision() {
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "file.save".to_string(),
            Some(Shortcut::with_modifiers(
                [Modifier::Primary, Modifier::Shift],
                Key::K,
            )),
        );
        overrides.insert(
            "canvas.wrap".to_string(),
            Some(shortcuts::copy()), // collides with uncustomized edit.copy default
        );
        overrides.insert("edit.duplicate".to_string(), None);

        let file = KeybindingsFile {
            version: KEYBINDINGS_SCHEMA_VERSION,
            bindings: overrides.clone(),
        };
        let json = serde_json::to_string_pretty(&file).unwrap();
        let decoded: KeybindingsFile = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, file);

        let reg = default_registry();
        let collisions = reg.apply_overrides(&decoded.bindings);
        assert_eq!(collisions, vec![(CANVAS_WRAP, EDIT_COPY)]);
        assert_eq!(
            reg.shortcut(CANVAS_WRAP),
            Some(shortcuts::copy().normalized())
        );
        assert_eq!(reg.shortcut(EDIT_COPY), None);
        assert_eq!(reg.shortcut(EDIT_DUPLICATE), None);
    }

    #[test]
    fn all_default_shortcuts_are_unique_and_not_os_reserved() {
        let reg = default_registry();
        let bindings = reg.bindings();
        for mac in [true, false] {
            lumina::platform::set_mac_keyboard_conventions(Some(mac));
            for b in &bindings {
                let Some(ref sc) = b.default_shortcut else {
                    continue;
                };
                let conflicts = validate_binding(sc, b.id, b.global, &bindings);
                for c in &conflicts {
                    match c {
                        BindingConflict::DirectCollision { action, name } => {
                            panic!(
                                "default shortcut {} on {:?} collides with {:?} ({name})",
                                sc.display(),
                                b.id,
                                action
                            );
                        }
                        BindingConflict::OsReserved { reason } => {
                            // APP_QUIT intentionally binds Cmd+Q on macOS.
                            if b.id != APP_QUIT {
                                panic!(
                                    "default shortcut {} on {:?} is OS-reserved (mac={mac}): {reason}",
                                    sc.display(),
                                    b.id
                                );
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        lumina::platform::set_mac_keyboard_conventions(None);
    }
}
