//! End-to-end CPU interaction tests exercising real Lumina Builder panels
//! through `lumina_ui::testing::TestHarness` (real layout, AccessKit queries,
//! occlusion checks, pointer/keyboard dispatch, and virtual clock stepping).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use lumina::{Key, Modifiers, Role, Signal};
use lumina_ui::prelude::*;
use lumina_ui::testing::{
    TestError, TestHarness, by_id, by_label, by_role, by_role_and_label, by_text,
};

use crate::description::{ButtonVariant, Project, Widget, WidgetNode};
use crate::inspector::InspectorState;
use crate::preferences::{LiveAppearance, Settings};
use crate::preferences_dialog::PreferencesState;
use crate::shortcuts;
use crate::undo::UndoStack;

fn primary_modifiers() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers {
            meta: true,
            ..Modifiers::none()
        }
    } else {
        Modifiers::ctrl()
    }
}

fn primary_shift_modifiers() -> Modifiers {
    let mut mods = primary_modifiers();
    mods.shift = true;
    mods
}

#[test]
fn inspector_edits_button_text_via_pointer_and_keyboard() -> Result<(), TestError> {
    let node = WidgetNode::new(Widget::Button {
        text: "Save".to_owned(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let node_id = node.id.0.clone();
    let mut proj = Project::new("Test Project");
    proj.screens[0].root.children.push(node);

    let project = Signal::new(proj);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let inspector = InspectorState::new(
        project.clone(),
        Signal::new(0),
        Signal::new(HashSet::from([node_id.clone()])),
        undo.clone(),
        toasts,
    );

    let inspector_b = inspector.clone();
    let mut harness = TestHarness::new(400, 900, move || inspector_b.build())?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // Locate the TextInput currently displaying "Save" inside the Inspector.
    let field = harness
        .find_all(&by_role(Role::TextField))
        .into_iter()
        .find(|n| n.value.as_deref() == Some("Save"))
        .expect("Inspector should expose a TextField with value \"Save\"");

    harness.click(&by_id(field.id))?;
    harness.type_text(" Now")?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let updated_text = project.with(|p| {
        p.screens[0]
            .root
            .children
            .iter()
            .find(|n| n.id.0 == node_id)
            .and_then(|n| match &n.widget {
                Widget::Button { text, .. } => Some(text.clone()),
                _ => None,
            })
    });
    assert_eq!(updated_text.as_deref(), Some("Save Now"));
    assert!(undo.borrow().can_undo(), "Inspector edit must push undo");
    Ok(())
}

#[test]
fn preferences_modal_escape_and_cancel_revert_live_edits() -> Result<(), TestError> {
    let settings = Settings::default();
    let initial_grid = settings.editor.grid_visible;
    let live = LiveAppearance::from_settings(&settings);
    let state = PreferencesState::new(&settings, live.clone());

    let state_b = state.clone();
    let bg_clicks = Rc::new(std::cell::Cell::new(0u32));
    let bg_cb = Rc::clone(&bg_clicks);

    let mut harness = TestHarness::new(1280, 800, move || {
        let bg_cb = Rc::clone(&bg_cb);
        vstack([
            button("Behind Modal")
                .build()
                .on_click(move || bg_cb.set(bg_cb.get() + 1)),
            state_b.build(),
        ])
        .padding(Space::Md)
        .build()
    })?;

    // Open preferences modal with a fresh open-time snapshot.
    state.snapshot();
    state.visible.set(true);
    harness.run_until_idle(Duration::from_secs(1))?;

    // Background button must be blocked by the modal backdrop.
    assert!(matches!(
        harness.click(&by_label("Behind Modal")),
        Err(TestError::NotHittable { .. })
    ));
    assert_eq!(bg_clicks.get(), 0);

    // Switch to the Editor category and toggle the live pasteboard grid switch.
    harness.click(&by_text("Editor"))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    harness.click(&by_role_and_label(
        Role::Switch,
        "Show canvas pasteboard grid",
    ))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_ne!(
        live.grid_visible.get(),
        initial_grid,
        "toggle click should live-preview grid visibility"
    );

    // Pressing Escape must dismiss the modal and revert live preview state.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !state.visible.get(),
        "Escape should close preferences modal"
    );
    assert_eq!(
        live.grid_visible.get(),
        initial_grid,
        "Escape must revert live grid_visible to the open-time snapshot"
    );

    // Re-open, toggle again, and click the Cancel footer button.
    state.snapshot();
    state.visible.set(true);
    harness.run_until_idle(Duration::from_secs(1))?;
    harness.click(&by_role_and_label(
        Role::Switch,
        "Show canvas pasteboard grid",
    ))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_ne!(live.grid_visible.get(), initial_grid);

    harness.click(&by_role_and_label(Role::Button, "Cancel"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !state.visible.get(),
        "Cancel should close preferences modal"
    );
    assert_eq!(
        live.grid_visible.get(),
        initial_grid,
        "Cancel must revert live grid_visible to the open-time snapshot"
    );
    Ok(())
}

#[test]
fn builder_shortcuts_dispatch_through_from_app() -> Result<(), TestError> {
    let log = Signal::new(Vec::<&'static str>::new());
    let log_u = log.clone();
    let log_r = log.clone();
    let log_s = log.clone();
    let log_b = log.clone();

    let builder = lumina_ui::app("Builder Shortcuts Harness")
        .size(800, 600)
        .shortcut(shortcuts::undo(), "Undo", move || {
            log_u.update(|entries| entries.push("undo"));
        })
        .shortcut(shortcuts::redo(), "Redo", move || {
            log_r.update(|entries| entries.push("redo"));
        })
        .global_shortcut(shortcuts::save(), "Save", move || {
            log_s.update(|entries| entries.push("save"));
        })
        .build(move |_cx| label(format!("events={}", log_b.get().len())).build());

    let mut harness = TestHarness::from_app(builder)?;
    assert!(harness.find(&by_text("events=0")).is_ok());

    harness.press_key(Key::Z, primary_modifiers())?;
    harness.press_key(Key::Z, primary_shift_modifiers())?;
    harness.press_key(Key::S, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;

    assert_eq!(log.get(), vec!["undo", "redo", "save"]);
    assert!(harness.find(&by_text("events=3")).is_ok());
    Ok(())
}
