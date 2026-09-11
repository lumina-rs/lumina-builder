//! Generated UI - do not edit.
//!
//! Regenerated on every export from your Lumina Builder design. Your state and
//! event handlers live in `app.rs`, which is never overwritten. Navigation is
//! wired directly to `state.nav`; named events call your handlers in `app.rs`.

use lumina_ui::prelude::*;

use crate::app::AppState;

/// The app's screens - the route type driving `NavPath` and
/// `NavigationStack`. One unit variant per screen.
#[derive(Clone, PartialEq, Eq)]
pub enum Screen {
    Main,
}

/// The app's root view: the navigation stack over the screens.
pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route {
                Screen::Main => main_view(&state),
            }
        })
        .screen_label(screen_label)
        .build()
    // Overlay presentations (sheets, drawers, modals) attach here when you
    // add them.
}

/// Maps each route to its display name for the screen-change
/// announcement read by assistive technology.
fn screen_label(route: &Screen) -> String {
    match route {
        Screen::Main => "Main".to_string(),
    }
}

fn main_view(_state: &AppState) -> View {
    // Placeholder body. Full widget-layout export is not implemented yet.
    vstack(vec![label("Main").build()]).gap(Space::Lg).build()
}
