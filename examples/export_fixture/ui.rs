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
    Home,
    Settings,
    Profile,
}

/// The app's root view: the navigation stack over the screens.
pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route {
                Screen::Home => home_view(&state),
                Screen::Settings => settings_view(&state),
                Screen::Profile => profile_view(&state),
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
        Screen::Home => "Home".to_string(),
        Screen::Settings => "Settings".to_string(),
        Screen::Profile => "Profile".to_string(),
    }
}

fn home_view(state: &AppState) -> View {
    // Placeholder body: this screen's wired events, shown as buttons.
    // Full widget-layout export is not implemented yet.
    vstack(vec![
        label("Home").build(),
        button("\u{2192} Settings").build().on_click({
            let nav = state.nav.clone();
            move || nav.push(Screen::Settings)
        }),
        button("Saved").build().on_click({
            let state = state.clone();
            move || crate::app::saved(&state)
        }),
    ])
    .gap(Space::Lg)
    .build()
}

fn settings_view(state: &AppState) -> View {
    // Placeholder body: this screen's wired events, shown as buttons.
    // Full widget-layout export is not implemented yet.
    vstack(vec![
        label("Settings").build(),
        button("\u{2192} Profile (replace)").build().on_click({
            let nav = state.nav.clone();
            move || nav.replace_top(Screen::Profile)
        }),
        button("\u{2192} Home (reset)").build().on_click({
            let nav = state.nav.clone();
            move || nav.set_root(Screen::Home)
        }),
    ])
    .gap(Space::Lg)
    .build()
}

fn profile_view(state: &AppState) -> View {
    // Placeholder body: this screen's wired events, shown as buttons.
    // Full widget-layout export is not implemented yet.
    vstack(vec![
        label("Profile").build(),
        button("LoggedOut").build().on_click({
            let state = state.clone();
            move || crate::app::logged_out(&state)
        }),
    ])
    .gap(Space::Lg)
    .build()
}
