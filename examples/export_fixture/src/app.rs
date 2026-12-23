//! Application state and event handlers - scaffolded once, yours to edit.
//!
//! Lumina Builder generates this file on the first export and never
//! overwrites it. Add fields to `AppState`, seed them in `AppState::new`,
//! and fill in the event handlers below. On re-export the builder only
//! reports changes here (new or removed events, a moved start screen); it
//! never edits your code.

use lumina_ui::{NavPath, SetupContext};

use crate::ui::{Screen, UiState};

/// The application state. Every field is a cheap, cloneable handle (a
/// `Signal`, `NavPath`, or `Rc`-backed type), so `AppState` is `Clone` and
/// the build closure holds a clone that observes the same reactive cells.
/// Handlers mutate these handles and the view rebuilds reactively.
#[derive(Clone)]
pub struct AppState {
    /// The navigation history. The visible screen is its top entry.
    pub nav: NavPath<Screen>,
    /// The designed controls' values, generated from the design. Read
    /// them here; the builder regenerates the struct, never this field.
    pub ui: UiState,
    // Your fields go below (use `Signal<T>` for reactive state); re-export
    // never touches them.
}

impl AppState {
    /// Creates the initial state, seeded to the start screen.
    pub fn new() -> Self {
        Self {
            nav: NavPath::new(Screen::Home),
            ui: UiState::new(),
        }
    }
}

/// Runs once when the window and GPU device are ready, before the first frame.
///
/// Use `ctx` to register foreign textures, attach `on_pre_render` callbacks,
/// load custom fonts, or initialize GPU resources on `state`.
pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}

// Event handlers: one per named event, called from the generated view.
// Mutate `state` (its signals or `state.nav`) and the view rebuilds; drop
// the underscore from `_state` when you reach for it.

/// Handles the `Saved` event.
pub fn saved(_state: &AppState) {
    // TODO: handle Saved
}

/// Handles the `LoggedOut` event.
pub fn logged_out(_state: &AppState) {
    // TODO: handle LoggedOut
}

/// Handles the `RetryLoad` event.
pub fn retry_load(_state: &AppState) {
    // TODO: handle RetryLoad
}
