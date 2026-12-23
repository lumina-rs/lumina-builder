//! Generated entry point - do not edit.
//!
//! Regenerated on every export. The window title, size, and theme come
//! from the project; Escape is wired to navigation back.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod slots;
mod ui;

use lumina_ui::prelude::*;

use crate::app::AppState;
use crate::ui::view;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let light = FrostedTheme::new();
    let dark = ObsidianTheme::new();
    let ctx = ThemeContext::new(light, dark)
        .with_high_contrast(HighContrastTheme::new(), HighContrastTheme::dark());
    ThemeContext::set_current(ctx);
    let state = AppState::new();
    lumina_ui::app("Demo App")
        .size(480, 720)
        .global_shortcut(Shortcut::key_only(Key::Escape), "Back", {
            let nav = state.nav.clone();
            move || {
                if nav.can_pop() {
                    nav.system_back();
                }
            }
        })
        .on_setup({
            let state = state.clone();
            move |ctx| crate::app::on_setup(&state, ctx)
        })
        .build({
            let state = state.clone();
            move |_cx| view(&state)
        })
        .run()?;
    Ok(())
}
