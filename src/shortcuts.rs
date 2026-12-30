//! Every keyboard shortcut the builder binds, defined once.
//!
//! The app registers these for dispatch, the menus and toolbar tooltips
//! render them through `Shortcut::display`, and the keyboard directory
//! lists them. A binding that lives here cannot drift from its label.

use lumina::{Key, Modifier, Shortcut};

fn primary(key: Key) -> Shortcut {
    Shortcut::new(Modifier::Primary, key)
}

fn primary_shift(key: Key) -> Shortcut {
    Shortcut::with_modifiers([Modifier::Primary, Modifier::Shift], key)
}

fn primary_alt(key: Key) -> Shortcut {
    Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt], key)
}

fn primary_alt_shift(key: Key) -> Shortcut {
    Shortcut::with_modifiers([Modifier::Primary, Modifier::Alt, Modifier::Shift], key)
}

// ── File ────────────────────────────────────────────────────────────────

pub fn new_project() -> Shortcut {
    primary(Key::N)
}

pub fn open_project() -> Shortcut {
    primary(Key::O)
}

pub fn save() -> Shortcut {
    primary(Key::S)
}

pub fn save_as() -> Shortcut {
    primary_shift(Key::S)
}

pub fn export() -> Shortcut {
    primary_shift(Key::E)
}

pub fn export_pdf() -> Shortcut {
    primary_alt(Key::E)
}

pub fn version_history() -> Shortcut {
    primary_shift(Key::H)
}

// ── Edit ────────────────────────────────────────────────────────────────

pub fn undo() -> Shortcut {
    primary(Key::Z)
}

pub fn redo() -> Shortcut {
    primary_shift(Key::Z)
}

pub fn cut() -> Shortcut {
    primary(Key::X)
}

pub fn copy() -> Shortcut {
    primary(Key::C)
}

pub fn paste() -> Shortcut {
    primary(Key::V)
}

pub fn duplicate() -> Shortcut {
    primary(Key::D)
}

/// Backspace is the primary delete key; [`delete_selected_forward`] binds
/// the forward Delete key to the same action.
pub fn delete_selected() -> Shortcut {
    Shortcut::key_only(Key::Backspace)
}

pub fn delete_selected_forward() -> Shortcut {
    Shortcut::key_only(Key::Delete)
}

pub fn select_all() -> Shortcut {
    primary(Key::A)
}

pub fn toggle_lock() -> Shortcut {
    primary(Key::L)
}

pub fn toggle_hide() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::H)
}

// ── Canvas ──────────────────────────────────────────────────────────────

pub fn wrap_in_container() -> Shortcut {
    primary(Key::G)
}

pub fn unwrap_container() -> Shortcut {
    primary_shift(Key::G)
}

pub fn create_component() -> Shortcut {
    primary_alt(Key::K)
}

pub fn detach_instance() -> Shortcut {
    primary_alt(Key::B)
}

pub fn search_project() -> Shortcut {
    primary(Key::F)
}

pub fn preview() -> Shortcut {
    primary(Key::P)
}

pub fn preview_cycle_states() -> Shortcut {
    Shortcut::new(Modifier::Alt, Key::S)
}

pub fn dismiss() -> Shortcut {
    Shortcut::key_only(Key::Escape)
}

// ── Workspace ───────────────────────────────────────────────────────────

pub fn workspace_screens() -> Shortcut {
    primary(Key::Num1)
}

pub fn workspace_flow() -> Shortcut {
    primary(Key::Num2)
}

pub fn workspace_theme() -> Shortcut {
    primary(Key::Num3)
}

pub fn workspace_materials() -> Shortcut {
    primary(Key::Num4)
}

pub fn workspace_distribute() -> Shortcut {
    primary(Key::Num5)
}

// ── Tools ───────────────────────────────────────────────────────────────

pub fn selection_tool() -> Shortcut {
    Shortcut::key_only(Key::V)
}

pub fn hand_tool() -> Shortcut {
    Shortcut::key_only(Key::H)
}

/// Held rather than pressed: the canvas pans while Space is down.
pub fn pan_while_held() -> Shortcut {
    Shortcut::key_only(Key::Space)
}

// ── View ────────────────────────────────────────────────────────────────

pub fn zoom_in() -> Shortcut {
    primary(Key::Plus)
}

/// Alternate Zoom In binding (`Cmd+=` / `Ctrl+=`) for unshifted keyboards.
pub fn zoom_in_alt() -> Shortcut {
    primary(Key::Equal)
}

pub fn zoom_out() -> Shortcut {
    primary(Key::Minus)
}

pub fn zoom_to_fit() -> Shortcut {
    primary(Key::Num0)
}

pub fn zoom_to_100() -> Shortcut {
    primary_alt(Key::Num0)
}

pub fn zoom_to_selection() -> Shortcut {
    primary_alt(Key::F)
}

pub fn increase_ui_size() -> Shortcut {
    primary(Key::BracketRight)
}

pub fn decrease_ui_size() -> Shortcut {
    primary(Key::BracketLeft)
}

pub fn cycle_theme() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::D)
}

pub fn cycle_artboard_preset() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::R)
}

pub fn flip_artboard_orientation() -> Shortcut {
    primary_shift(Key::R)
}

pub fn focus_overlay() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::T)
}

pub fn focus_prev_stop() -> Shortcut {
    Shortcut::key_only(Key::BracketLeft)
}

pub fn focus_next_stop() -> Shortcut {
    Shortcut::key_only(Key::BracketRight)
}

pub fn cycle_color_vision() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::C)
}

pub fn a11y_report() -> Shortcut {
    primary_shift(Key::A)
}

pub fn design_lint() -> Shortcut {
    primary_shift(Key::L)
}

pub fn lint_badges() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::L)
}

pub fn canvas_grid() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::G)
}

// ── Alignment ───────────────────────────────────────────────────────────

pub fn align_left() -> Shortcut {
    primary_alt(Key::Left)
}

pub fn align_right() -> Shortcut {
    primary_alt(Key::Right)
}

pub fn align_top() -> Shortcut {
    primary_alt(Key::Up)
}

pub fn align_bottom() -> Shortcut {
    primary_alt(Key::Down)
}

pub fn center_horizontally() -> Shortcut {
    // Avoid Cmd+Alt+H, which is reserved by macOS "Hide Others".
    primary_alt(Key::C)
}

pub fn center_vertically() -> Shortcut {
    primary_alt(Key::M)
}

pub fn distribute_horizontally() -> Shortcut {
    primary_alt_shift(Key::H)
}

pub fn distribute_vertically() -> Shortcut {
    primary_alt_shift(Key::V)
}

// ── App ─────────────────────────────────────────────────────────────────

pub fn command_palette() -> Shortcut {
    primary(Key::K)
}

pub fn preferences() -> Shortcut {
    primary(Key::Comma)
}

pub fn keyboard_directory() -> Shortcut {
    primary(Key::Slash)
}

pub fn view_guide() -> Shortcut {
    Shortcut::key_only(Key::F1)
}

pub fn quit() -> Shortcut {
    Shortcut::quit()
}
