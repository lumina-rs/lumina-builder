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

// ── Canvas ──────────────────────────────────────────────────────────────

pub fn wrap_in_container() -> Shortcut {
    primary(Key::G)
}

pub fn unwrap_container() -> Shortcut {
    primary_shift(Key::G)
}

pub fn search_project() -> Shortcut {
    primary(Key::F)
}

pub fn preview() -> Shortcut {
    primary(Key::P)
}

pub fn dismiss() -> Shortcut {
    Shortcut::key_only(Key::Escape)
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

pub fn zoom_to_selection() -> Shortcut {
    primary(Key::Num1)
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

pub fn cycle_color_vision() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::C)
}

pub fn design_lint() -> Shortcut {
    primary_shift(Key::L)
}

pub fn lint_badges() -> Shortcut {
    Shortcut::new(Modifier::Shift, Key::L)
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

// ── App ─────────────────────────────────────────────────────────────────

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
