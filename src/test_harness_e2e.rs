//! End-to-end CPU interaction tests exercising real Lumina Builder panels
//! through `lumina_ui::testing::TestHarness` (real layout, AccessKit queries,
//! occlusion checks, pointer/keyboard dispatch, and virtual clock stepping).

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use lumina::{Key, Modifiers, Role, Signal};
use lumina_ui::prelude::*;
use lumina_ui::testing::{
    TestError, TestHarness, by_id, by_key, by_label, by_role, by_role_and_label, by_text,
};

use crate::description::{
    AppearanceMode, ButtonVariant, ColorValue, EventAction, NavMode, NodeStyle, Project, Screen,
    Widget, WidgetNode,
};
use crate::inspector::InspectorState;
use crate::materials_view::WorkspaceMode;
use crate::preferences::{LiveAppearance, Settings};
use crate::preferences_dialog::PreferencesState;
use crate::shortcuts;
use crate::undo::UndoStack;

/// Removes temporary directories created by tests on drop so failed runs never
/// leave scratch folders behind.
struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, TestError> {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).map_err(|e| TestError::ViewTree(e.to_string()))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Routes `preferences::config_dir()` to a temporary directory for the life of
/// a test so saving settings/recent projects never touches user config on disk.
struct TestConfigDirGuard {
    prev: Option<PathBuf>,
    _dir: TempDirGuard,
}

impl TestConfigDirGuard {
    fn new(prefix: &str) -> Result<Self, TestError> {
        let dir = TempDirGuard::new(prefix)?;
        let prev = crate::preferences::set_test_config_dir(Some(dir.path().to_path_buf()));
        Ok(Self { prev, _dir: dir })
    }
}

impl Drop for TestConfigDirGuard {
    fn drop(&mut self) {
        let _ = crate::preferences::set_test_config_dir(self.prev.take());
    }
}

fn subtree_contains_text(tree: &lumina::ViewTree, root_key: &str, needle: &str) -> bool {
    fn walk(view: &lumina::View, needle: &str) -> bool {
        if view
            .text_content()
            .is_some_and(|tc| tc.text.contains(needle))
        {
            return true;
        }
        view.child_views().iter().any(|child| walk(child, needle))
    }
    tree.find_view_by_key(root_key)
        .and_then(|id| tree.view_at(id))
        .is_some_and(|view| walk(view, needle))
}

fn is_descendant(
    tree: &lumina::ViewTree,
    mut id: lumina::ViewId,
    ancestor: lumina::ViewId,
) -> bool {
    loop {
        if id == ancestor {
            return true;
        }
        match tree.find_parent(id) {
            Some(parent) => id = parent,
            None => return false,
        }
    }
}

fn find_button_in_subtree(
    harness: &TestHarness,
    ancestor_key: &str,
    label: &str,
) -> Result<lumina_ui::testing::NodeSnapshot, TestError> {
    let tree = harness.tree()?;
    let ancestor_id = tree
        .find_view_by_key(ancestor_key)
        .ok_or_else(|| TestError::NotFound {
            target: format!("key({ancestor_key:?})"),
        })?;
    harness
        .find_all(&by_role_and_label(Role::Button, label))
        .into_iter()
        .find(|n| is_descendant(tree, n.id, ancestor_id))
        .ok_or_else(|| TestError::NotFound {
            target: format!("button({label:?}) inside key({ancestor_key:?})"),
        })
}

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

#[test]
fn full_workspace_shell_end_to_end_flow() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-e2e-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-e2e-recovery")?;
    let export_dir = TempDirGuard::new("lumina-builder-e2e-export")?;
    let (ws, app) = crate::build_test_workspace_app(
        Project::new("Workspace Shell E2E"),
        1440,
        900,
        recovery_dir.path().to_path_buf(),
    );

    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.mode.get_untracked(), WorkspaceMode::Screens);
    assert!(ws.project.with(|p| p.screens[0].root.children.is_empty()));

    // ── 1. Palette search + click-to-insert (Label) ─────────────────────
    harness.click(&by_key("palette-search"))?;
    harness.type_text("Label")?;
    harness.run_until_idle(Duration::from_secs(1))?;

    assert_eq!(
        harness.find(&by_key("palette-search"))?.value.as_deref(),
        Some("Label")
    );
    assert!(
        harness
            .find(&by_role_and_label(Role::ListItem, "Label"))
            .is_ok(),
        "Palette search for 'Label' must surface the Label item"
    );
    assert!(
        harness
            .find(&by_role_and_label(Role::ListItem, "Slider"))
            .is_err(),
        "Palette search for 'Label' must filter out unrelated widgets"
    );

    harness.click(&by_role_and_label(Role::ListItem, "Label"))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let label_id = ws.project.with(|p| {
        assert_eq!(p.screens[0].root.children.len(), 1);
        assert!(matches!(
            p.screens[0].root.children[0].widget,
            Widget::Label { .. }
        ));
        p.screens[0].root.children[0].id.0.clone()
    });
    assert!(
        ws.canvas.selection.get_untracked().contains(&label_id),
        "Inserting a widget from the palette should select it"
    );
    let label_canvas_key = format!("canvas-node-{label_id}");
    assert!(
        harness.find(&by_key(&label_canvas_key)).is_ok(),
        "Inserted Label must lay out on the canvas"
    );

    // ── 2. Palette search clear + Enter-to-insert (Button) ──────────────
    harness.click(&by_label("Clear widget search"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        harness.find(&by_key("palette-search"))?.value.as_deref(),
        Some("")
    );

    harness.click(&by_key("palette-search"))?;
    harness.type_text("Button")?;
    harness.press_key(Key::Enter, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;

    assert_eq!(
        harness.find(&by_key("palette-search"))?.value.as_deref(),
        Some(""),
        "Submitting palette search via Enter must clear the query"
    );
    let button_id = ws.project.with(|p| {
        assert_eq!(p.screens[0].root.children.len(), 2);
        assert!(matches!(
            p.screens[0].root.children[1].widget,
            Widget::Button { .. }
        ));
        p.screens[0].root.children[1].id.0.clone()
    });
    assert!(
        ws.canvas.selection.get_untracked().contains(&button_id),
        "Enter-inserted Button should become the active selection"
    );
    let button_canvas_key = format!("canvas-node-{button_id}");
    assert!(
        harness.find(&by_key(&button_canvas_key)).is_ok(),
        "Inserted Button must lay out on the canvas"
    );

    // ── 3. Canvas selection via real pointer clicks on the artboard ─────
    harness.click(&by_key(&label_canvas_key))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([label_id.clone()]),
        "Clicking the Label on the canvas must select only the Label"
    );
    assert!(
        harness
            .find_all(&by_role(Role::TextField))
            .iter()
            .any(|n| n.value.as_deref() == Some("Label")),
        "Inspector must reflect the canvas-selected Label"
    );

    harness.click(&by_key(&button_canvas_key))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([button_id.clone()]),
        "Clicking the Button on the canvas must switch selection to the Button"
    );

    // ── 4. Inspector edit through real pointer + keyboard input ─────────
    let button_text_field = harness
        .find_all(&by_role(Role::TextField))
        .into_iter()
        .find(|n| n.value.as_deref() == Some("Button"))
        .expect("Inspector should expose a TextField with value \"Button\"");
    harness.click(&by_id(button_text_field.id))?;
    harness.type_text(" Ship")?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let current_button_text = || {
        ws.project.with(|p| {
            p.screens[0]
                .root
                .children
                .iter()
                .find(|n| n.id.0 == button_id)
                .and_then(|n| match &n.widget {
                    Widget::Button { text, .. } => Some(text.clone()),
                    _ => None,
                })
        })
    };
    assert_eq!(current_button_text().as_deref(), Some("Button Ship"));
    assert!(
        subtree_contains_text(harness.tree()?, &button_canvas_key, "Button Ship"),
        "Edited Button text must propagate to the live canvas preview"
    );

    // ── 5. Undo / Redo through real AppBuilder keyboard shortcuts ───────
    // Return focus to the canvas node so workspace Cmd/Ctrl+Z fires instead
    // of the TextField's internal text-edit undo buffer.
    harness.click(&by_key(&button_canvas_key))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // Undo #1: reverts coalesced Inspector text edit ("Button Ship" -> "Button").
    harness.press_key(Key::Z, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        current_button_text().as_deref(),
        Some("Button"),
        "First Undo must revert the Inspector edit"
    );
    assert!(
        !subtree_contains_text(harness.tree()?, &button_canvas_key, "Button Ship"),
        "Canvas preview must drop reverted text after Undo"
    );

    // Undo #2: removes the inserted Button widget.
    harness.press_key(Key::Z, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.project.with(|p| p.screens[0].root.children.len()),
        1,
        "Second Undo must remove the inserted Button"
    );
    assert!(
        harness.find(&by_key(&button_canvas_key)).is_err(),
        "Undone Button must disappear from the canvas"
    );

    // Redo #1 & #2: restore Button and its edited label "Button Ship".
    harness.press_key(Key::Z, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.project.with(|p| p.screens[0].root.children.len()), 2);
    assert_eq!(current_button_text().as_deref(), Some("Button"));

    harness.press_key(Key::Z, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        current_button_text().as_deref(),
        Some("Button Ship"),
        "Second Redo must restore the edited Button text"
    );
    assert!(
        subtree_contains_text(harness.tree()?, &button_canvas_key, "Button Ship"),
        "Canvas preview must restore edited text after Redo"
    );

    // ── 6. Workspace switching (toolbar clicks + keyboard shortcuts) ────
    for (pill_label, expected_mode) in [
        ("Flow workspace", WorkspaceMode::Flow),
        ("Theme workspace", WorkspaceMode::Theme),
        ("Materials workspace", WorkspaceMode::Materials),
        ("Distribute workspace", WorkspaceMode::Distribute),
    ] {
        harness.click(&by_label(pill_label))?;
        harness.run_until_idle(Duration::from_secs(1))?;
        assert_eq!(
            ws.mode.get_untracked(),
            expected_mode,
            "Clicking {pill_label} must switch workspace mode to {expected_mode:?}"
        );
        assert!(
            harness.find(&by_key("palette-search")).is_err(),
            "Screens palette must unmount outside Screens mode ({expected_mode:?})"
        );
    }

    // Switch back to Screens via Cmd/Ctrl+1, then bounce to Flow via Cmd/Ctrl+2
    // and back to Screens via Cmd/Ctrl+1.
    harness.press_key(Key::Num1, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.mode.get_untracked(), WorkspaceMode::Screens);
    assert!(harness.find(&by_key("palette-search")).is_ok());

    harness.press_key(Key::Num2, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.mode.get_untracked(), WorkspaceMode::Flow);

    harness.press_key(Key::Num1, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.mode.get_untracked(), WorkspaceMode::Screens);
    assert!(harness.find(&by_key(&button_canvas_key)).is_ok());

    // ── 7. Export modal (shortcut, occlusion, preview tabs, disk export, Escape) ──
    harness.press_key(Key::E, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.export_dialog.visible.get_untracked(),
        "Cmd/Ctrl+Shift+E must open the Export Crate modal"
    );

    // Background workspace controls must be occluded by the modal backdrop.
    assert!(
        matches!(
            harness.click(&by_key("palette-search")),
            Err(TestError::NotHittable { .. })
        ),
        "Modal backdrop must block clicks to the underlying workspace"
    );

    // Generated code preview must expose file tabs and reflect the edited Button text.
    assert!(
        harness
            .find(&by_role_and_label(Role::Tab, "src/ui.rs"))
            .is_ok()
    );
    assert!(
        harness
            .all_nodes()
            .iter()
            .any(|n| n.text.as_deref().is_some_and(|t| t.contains("Button Ship"))),
        "Export modal src/ui.rs preview must contain the edited Button text"
    );

    // Switch preview tab to Cargo.toml via real pointer click.
    harness.click(&by_role_and_label(Role::Tab, "Cargo.toml"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        harness
            .all_nodes()
            .iter()
            .any(|n| n.text.as_deref().is_some_and(|t| t.contains("[package]"))),
        "Switching to Cargo.toml tab must display the generated manifest"
    );

    // Point the output directory input at an isolated temp directory and click Export Crate.
    harness.click(&by_key("export-output-dir"))?;
    harness.press_key(Key::A, primary_modifiers())?;
    harness.press_key(Key::Backspace, Modifiers::none())?;
    harness.type_text(&export_dir.path().to_string_lossy())?;
    harness.run_until_idle(Duration::from_secs(1))?;

    harness.click(&by_role_and_label(Role::Button, "Export Crate"))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let ui_rs_path = export_dir.path().join("src/ui.rs");
    let cargo_toml_path = export_dir.path().join("Cargo.toml");
    let slug = crate::export::crate_slug("Workspace Shell E2E");
    let colocated_project_path = export_dir.path().join(format!("{slug}.lumina"));
    assert!(
        ui_rs_path.exists() && cargo_toml_path.exists() && colocated_project_path.exists(),
        "Clicking Export Crate must write {}, {}, and {}",
        ui_rs_path.display(),
        cargo_toml_path.display(),
        colocated_project_path.display(),
    );
    assert!(
        ws.settings
            .borrow()
            .project
            .recent_projects
            .iter()
            .any(|entry| std::path::Path::new(&entry.path) == colocated_project_path),
        "Co-located export must record the saved .lumina file in recent projects"
    );
    let ui_rs_disk = std::fs::read_to_string(&ui_rs_path).expect("read exported src/ui.rs");
    assert!(
        ui_rs_disk.contains("Button Ship"),
        "Exported src/ui.rs on disk must contain the edited Button text"
    );
    assert!(
        harness
            .find(&by_role_and_label(Role::Button, "Export Again"))
            .is_ok(),
        "Post-export footer button should update to 'Export Again'"
    );

    // Pressing Escape must dismiss the Export modal and restore workspace hittability.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !ws.export_dialog.visible.get_untracked(),
        "Escape must close the Export modal"
    );
    harness.click(&by_key("palette-search"))?;
    Ok(())
}

#[test]
fn live_preview_project_search_and_escape_priority_seam() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-preview-seam-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-preview-seam-recovery")?;

    let mut proj = Project::new("Preview Seam");
    proj.screens[0].name = "Home".to_owned();
    let mut nav_button = WidgetNode::new(Widget::Button {
        text: "Go Details".to_owned(),
        variant: ButtonVariant::Primary,
        icon: None,
    })
    .with_name("Go Details");
    nav_button.events.insert(
        "on_click".to_owned(),
        EventAction::NavigateTo {
            screen: "Details".to_owned(),
            mode: NavMode::Push,
            transition: None,
        },
    );
    let nav_button_id = nav_button.id.0.clone();
    proj.screens[0].root.children.push(nav_button);

    let mut details_screen = Screen::new("Details");
    let detail_label = WidgetNode::new(Widget::Label {
        text: "Secret Detail Banner".to_owned(),
    })
    .with_name("Secret Detail Banner");
    let detail_label_id = detail_label.id.0.clone();
    details_screen.root.children.push(detail_label);
    proj.screens.push(details_screen);

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // Select the Home button on the canvas first so we can verify Escape priority.
    let nav_btn_canvas_key = format!("canvas-node-{nav_button_id}");
    harness.click(&by_key(&nav_btn_canvas_key))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([nav_button_id.clone()])
    );

    // ── 1. Project search (Cmd/Ctrl+F) Escape priority & cross-screen jump ──
    harness.press_key(Key::F, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.search_visible.get_untracked(),
        "Cmd/Ctrl+F must open the project search palette"
    );
    harness.type_text("Secret Detail")?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // First Escape clears the non-empty query; second Escape closes the search
    // palette without clearing canvas selection behind it.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.search_visible.get_untracked());
    assert!(ws.search_query.get_untracked().is_empty());

    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(!ws.search_visible.get_untracked());
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([nav_button_id.clone()]),
        "Dismissing project search must preserve underlying canvas selection"
    );

    // Re-open project search, jump to Screen 1 ("Details"), then jump back to Home.
    harness.press_key(Key::F, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    harness.type_text("Secret Detail")?;
    harness.press_key(Key::Enter, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(!ws.search_visible.get_untracked());
    assert_eq!(
        ws.active_screen.get_untracked(),
        1,
        "Picking a search hit on Details must switch active_screen to 1"
    );
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([detail_label_id])
    );

    harness.press_key(Key::F, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    harness.type_text("Go Details")?;
    harness.press_key(Key::Enter, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.active_screen.get_untracked(), 0);
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([nav_button_id.clone()])
    );

    // ── 2. Live Preview (Cmd/Ctrl+P), shortcut gating, navigation, Escape stack ──
    harness.press_key(Key::P, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.preview.active.get_untracked(),
        "Cmd/Ctrl+P must enter Live Preview"
    );
    assert!(harness.find(&by_key("preview-artboard")).is_ok());

    // Workspace mode shortcuts must be gated while Preview is active.
    harness.press_key(Key::Num2, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.mode.get_untracked(),
        WorkspaceMode::Screens,
        "Workspace switching shortcut must be blocked while Live Preview is active"
    );

    // Click the interactive button inside the Live Preview artboard to push "Details".
    assert!(
        harness.find(&by_key("preview-back-tip"))?.disabled,
        "Preview Back button must start disabled at the root screen"
    );
    harness.click(&by_role_and_label(Role::Button, "Go Details"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !harness.find(&by_key("preview-back-tip"))?.disabled,
        "Clicking NavigateTo button in Live Preview must push onto NavigationStack and enable Back"
    );
    assert!(
        subtree_contains_text(harness.tree()?, "preview-hud", "Home \u{203A} Details"),
        "Preview HUD breadcrumb trail must reflect the pushed route"
    );
    assert!(
        subtree_contains_text(harness.tree()?, "preview-artboard", "Secret Detail Banner"),
        "Live Preview artboard must render the navigated destination screen"
    );

    // Escape #1 pops the pushed screen while staying inside Live Preview.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.preview.active.get_untracked(),
        "First Escape at non-root Preview screen must pop navigation without closing Preview"
    );
    assert!(
        harness.find(&by_key("preview-back-tip"))?.disabled,
        "After Escape pops back to root, Preview Back button must be disabled again"
    );
    assert!(subtree_contains_text(
        harness.tree()?,
        "preview-artboard",
        "Go Details"
    ));

    // Escape #2 exits Live Preview back to Screens while preserving canvas selection.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !ws.preview.active.get_untracked(),
        "Second Escape at root Preview screen must exit Live Preview"
    );
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([nav_button_id]),
        "Exiting Live Preview must not clear underlying canvas selection"
    );

    // Escape #3 on the Screens canvas clears canvas selection.
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.canvas.selection.get_untracked().is_empty(),
        "Escape on the active Screens canvas must clear selection"
    );
    Ok(())
}

#[test]
fn palette_to_canvas_real_drag_and_drop_inserts_and_selects_widget() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-dnd-seam-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-dnd-seam-recovery")?;

    let proj = Project::new("Drag Drop Seam");
    let root_id = proj.screens[0].root.id.0.clone();

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.project.with(|p| p.screens[0].root.children.is_empty()));

    // Filter the palette so the Button row is guaranteed visible at the top.
    harness.click(&by_key("palette-search"))?;
    harness.type_text("Button")?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let from = harness
        .find(&by_role_and_label(Role::ListItem, "Button"))?
        .center();
    let root_canvas_key = format!("canvas-node-{root_id}");
    let to = harness.find(&by_key(&root_canvas_key))?.center();

    // Drag across the split-pane boundary from Palette onto the canvas root container.
    harness.drag(from, to, 12)?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let dropped_id = ws.project.with(|p| {
        assert_eq!(
            p.screens[0].root.children.len(),
            1,
            "Dragging Button from Palette onto canvas root must insert exactly 1 widget"
        );
        assert!(matches!(
            p.screens[0].root.children[0].widget,
            Widget::Button { .. }
        ));
        p.screens[0].root.children[0].id.0.clone()
    });
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([dropped_id.clone()]),
        "Dropped widget must become the active canvas selection"
    );
    let dropped_canvas_key = format!("canvas-node-{dropped_id}");
    assert!(
        harness.find(&by_key(&dropped_canvas_key)).is_ok(),
        "Dropped widget must lay out on the canvas"
    );

    // Undo through the workspace shortcut removes the dropped widget cleanly.
    harness.click(&by_key(&dropped_canvas_key))?;
    harness.press_key(Key::Z, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.project.with(|p| p.screens[0].root.children.is_empty()),
        "Undo after drag-drop must remove the inserted widget"
    );
    Ok(())
}

#[test]
fn design_lint_export_gate_handoff_to_lint_panel_and_canvas_jump() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-lint-seam-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-lint-seam-recovery")?;

    let mut proj = Project::new("Lint Gate Seam");
    proj.appearance_mode = AppearanceMode::Single;
    proj.screens[0].name = "Home".to_owned();

    // Place a severe low-contrast Label (#F2F2F2 on #FFFFFF -> blocking LintSeverity::Error)
    // on Screen 1 so jumping from Design Lint exercises cross-screen navigation + selection.
    let mut settings_screen = Screen::new("Settings");
    let faint_label = WidgetNode::new(Widget::Label {
        text: "Faint Title".to_owned(),
    })
    .with_name("Faint Title")
    .with_style(NodeStyle {
        text_color: Some(ColorValue("#F2F2F2".to_owned())),
        background: Some(ColorValue("#FFFFFF".to_owned())),
        ..Default::default()
    });
    let faint_label_id = faint_label.id.0.clone();
    settings_screen.root.children.push(faint_label);
    proj.screens.push(settings_screen);

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.active_screen.get_untracked(), 0);
    assert!(ws.canvas.selection.get_untracked().is_empty());

    // 1. Open Export modal — blocking Design Lint error must disable "Export Crate".
    harness.press_key(Key::E, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.export_dialog.visible.get_untracked());
    assert!(harness.find(&by_key("export-lint-gate")).is_ok());
    assert!(
        harness
            .find(&by_role_and_label(Role::Button, "Export Crate"))?
            .disabled,
        "Blocking Design Lint error must disable the Export Crate confirm button"
    );

    // 2. Click "Review Errors" (export-lint-review-btn) to hand off to the Lint drawer.
    harness.click(&by_key("export-lint-review-btn"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !ws.export_dialog.visible.get_untracked(),
        "Clicking Review Errors must dismiss the Export modal"
    );
    assert!(
        ws.lint_panel.open.get_untracked(),
        "Review Errors handoff must open the Design Lint panel"
    );
    let lint_panel_bounds = harness.find(&by_key("lint_panel"))?.bounds;
    assert!(
        lint_panel_bounds.height > 80.0,
        "Design Lint panel should animate open to a usable height (got {} px)",
        lint_panel_bounds.height
    );
    assert!(harness.find(&by_key("lint-panel-header")).is_ok());

    // 3. Click "Show on canvas" inside the finding row to jump to Screen 1 and select the node.
    let show_btn = find_button_in_subtree(&harness, "lint_panel", "Show on canvas")?;
    harness.click(&by_id(show_btn.id))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.active_screen.get_untracked(),
        1,
        "Show on canvas must switch to the screen owning the offending widget"
    );
    assert_eq!(
        ws.canvas.selection.get_untracked(),
        HashSet::from([faint_label_id.clone()]),
        "Show on canvas must select the offending widget"
    );
    assert!(
        harness
            .find(&by_key(format!("canvas-node-{faint_label_id}")))
            .is_ok(),
        "Selected offending widget must be laid out on the jumped-to screen"
    );

    // 4. Apply the one-click "Use Theme Text Color" action inside LintPanel and confirm Export unblocks.
    let fix_btn = find_button_in_subtree(&harness, "lint_panel", "Use Theme Text Color")?;
    harness.click(&by_id(fix_btn.id))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    harness.press_key(Key::E, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.export_dialog.visible.get_untracked());
    assert!(
        !harness
            .find(&by_role_and_label(Role::Button, "Export Crate"))?
            .disabled,
        "After applying the one-click contrast fix, the Export Crate button must be unblocked"
    );
    Ok(())
}

#[test]
fn segmented_control_and_transparent_window_authoring_and_preview_flow() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-03-parity-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-03-parity-recovery")?;

    let mut proj = Project::new("Parity Studio");
    proj.appearance_mode = AppearanceMode::Single;
    proj.screens[0].name = "Home".to_owned();

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // 1. Toggle Transparent Window in Screen Inspector and verify Canvas checkerboard mounts.
    assert!(!ws.project.get_untracked().transparent_window);
    assert!(harness.find(&by_key("transparent-checkerboard")).is_err());
    harness.click(&by_key("inspector-transparent-window"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.project.get_untracked().transparent_window,
        "Clicking Transparent window checkbox must enable Project::transparent_window"
    );
    assert!(
        harness.find(&by_key("transparent-checkerboard")).is_ok(),
        "Canvas artboard must mount transparency checkerboard when transparent_window is enabled"
    );

    // 2. Insert SegmentedControl via Palette search and verify it lays out on Canvas.
    harness.click(&by_key("palette-search"))?;
    harness.type_text("SegmentedControl")?;
    harness.press_key(Key::Enter, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let sc_id = ws.project.with(|p| {
        assert_eq!(p.screens[0].root.children.len(), 1);
        assert!(matches!(
            p.screens[0].root.children[0].widget,
            Widget::SegmentedControl { .. }
        ));
        p.screens[0].root.children[0].id.0.clone()
    });
    let canvas_key = format!("canvas-node-{sc_id}");
    assert!(
        harness.find(&by_key(&canvas_key)).is_ok(),
        "Inserted SegmentedControl must lay out on the canvas"
    );

    // 3. Move focus off the palette search input, open Live Preview (Cmd+P),
    //    and verify checkerboard + pointer click + keyboard ArrowRight stepping.
    harness.click(&by_key(&canvas_key))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    harness.press_key(Key::P, primary_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.preview.active.get_untracked());
    assert!(
        harness.find(&by_key("preview-artboard")).is_ok(),
        "Live Preview artboard must be visible"
    );
    let opt1_before = harness.find(&by_role_and_label(Role::RadioButton, "Option 1"))?;
    assert_eq!(opt1_before.checked, Some(true));
    harness.click(&by_role_and_label(Role::RadioButton, "Option 2"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    let opt2_after = harness.find(&by_role_and_label(Role::RadioButton, "Option 2"))?;
    assert_eq!(
        opt2_after.checked,
        Some(true),
        "Clicking the second segment in Live Preview must select Option 2"
    );
    harness.press_key(Key::Right, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    let opt3_after = harness.find(&by_role_and_label(Role::RadioButton, "Option 3"))?;
    assert_eq!(
        opt3_after.checked,
        Some(true),
        "Pressing ArrowRight on focused SegmentedControl in Live Preview must advance to Option 3"
    );
    Ok(())
}

#[test]
fn menu_bar_responder_routing_and_shortcut_capture_clears_accelerators() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-menu-responder-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-menu-responder-recovery")?;

    let mut proj = Project::new("Menu Responder");
    proj.appearance_mode = AppearanceMode::Single;
    proj.screens[0].name = "Home".to_owned();

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // 1. Insert a Button via Palette search so the canvas has an undoable edit.
    harness.click(&by_key("palette-search"))?;
    harness.type_text("Button")?;
    harness.press_key(Key::Enter, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(ws.project.with(|p| p.screens[0].root.children.len()), 1);

    // 2. Focus Palette search again, type text, and dispatch StandardCommand::Undo.
    //    The focused TextInput must consume Undo without reverting the canvas insert.
    harness.click(&by_key("palette-search"))?;
    harness.type_text("xyz")?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(harness.dispatch_command(lumina::StandardCommand::Undo)?);
    harness.run_until_idle(Duration::from_secs(1))?;
    assert_eq!(
        ws.project.with(|p| p.screens[0].root.children.len()),
        1,
        "StandardCommand::Undo in a focused TextInput must not undo the canvas project"
    );

    // 3. Move focus off the text input onto the canvas node; now Undo falls back
    //    to AppBuilder::on_command and undoes the canvas widget insertion.
    let btn_id = ws
        .project
        .with(|p| p.screens[0].root.children[0].id.0.clone());
    harness.click(&by_key(format!("canvas-node-{btn_id}")))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(harness.dispatch_command(lumina::StandardCommand::Undo)?);
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        ws.project.with(|p| p.screens[0].root.children.is_empty()),
        "StandardCommand::Undo on the canvas must fall back to AppBuilder::on_command"
    );

    // 4. Verify shortcut capture clears live menu item accelerators so a
    //    Cmd chord reaches the recorder instead of firing the menu action,
    //    and updates the live menu binding afterward.
    let original = ws
        .keyboard_directory
        .actions
        .shortcut(crate::keybindings::VIEW_DESIGN_LINT);
    ws.keyboard_directory.visible.set(true);
    ws.keyboard_directory
        .start_capture(crate::keybindings::VIEW_DESIGN_LINT);
    harness.run_until_idle(Duration::from_secs(1))?;
    // Press Cmd+Shift+E (normally File > Export...) while capturing; it must
    // be captured (or conflict-prompted) rather than opening the Export modal.
    harness.press_key(Key::E, primary_shift_modifiers())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(
        !ws.export_dialog.visible.get_untracked(),
        "Pressing Cmd+Shift+E while capturing a shortcut must not trigger File > Export"
    );
    ws.keyboard_directory.cancel_capture();
    ws.keyboard_directory.visible.set(false);
    assert_eq!(
        ws.keyboard_directory
            .actions
            .shortcut(crate::keybindings::VIEW_DESIGN_LINT),
        original
    );
    Ok(())
}

#[test]
fn i18n_fluent_authoring_extract_modal_and_lint_e2e_flow() -> Result<(), TestError> {
    let _config_dir = TestConfigDirGuard::new("lumina-builder-i18n-e2e-config")?;
    let recovery_dir = TempDirGuard::new("lumina-builder-i18n-e2e-recovery")?;

    let mut proj = Project::new("GlobalApp");
    proj.appearance_mode = AppearanceMode::Single;
    let btn = WidgetNode::new(Widget::Button {
        text: "Save Changes".to_string(),
        variant: crate::description::ButtonVariant::Primary,
        icon: None,
    })
    .with_name("Save Button");
    let btn_id = btn.id.0.clone();
    proj.screens[0].root.children.push(btn);

    let (ws, app) =
        crate::build_test_workspace_app(proj, 1440, 900, recovery_dir.path().to_path_buf());
    let mut harness = TestHarness::from_app(app)?;
    harness.run_until_idle(Duration::from_secs(1))?;

    // 1. Enable Fluent Localization (.ftl) in Screen Inspector.
    harness.click(&by_key("inspector-fluent-enabled"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.project.with(|p| p.i18n.fluent_enabled));
    assert!(ws.project.with(|p| p.i18n.locales.contains_key("en-US")));

    // 2. Open the Translations (.ftl) modal and add German (`de-DE`) via 1-click preset.
    harness.click(&by_key("inspector-edit-translations"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.i18n_dialog.visible.get_untracked());
    harness.click(&by_key("i18n-preset-de-DE"))?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(ws.project.with(|p| p.i18n.locales.contains_key("de-DE")));
    assert!(
        harness.find(&by_text("locales/de-DE.ftl")).is_ok(),
        "i18n modal must switch to newly added locales/de-DE.ftl"
    );
    harness.press_key(Key::Escape, Modifiers::none())?;
    harness.run_until_idle(Duration::from_secs(1))?;
    assert!(!ws.i18n_dialog.visible.get_untracked());

    // 3. Select the Save Button on canvas and click one-click 🌐 Extract to `.ftl`.
    ws.canvas.selection.update(|s| {
        s.clear();
        s.insert(btn_id.clone());
    });
    harness.run_until_idle(Duration::from_secs(1))?;
    harness.click(&by_key("inspector-extract-i18n-text"))?;
    harness.run_until_idle(Duration::from_secs(1))?;

    let bound_expr = ws.project.with(|p| {
        p.screens[0]
            .root
            .find_node(&btn_id)
            .and_then(|n| n.bindings.get("text").cloned())
    });
    assert_eq!(bound_expr.as_deref(), Some("i18n:save-button"));
    assert!(
        ws.project.with(|p| {
            p.i18n
                .locales
                .get("en-US")
                .is_some_and(|s| s.contains("save-button = Save Changes"))
        }),
        "Extract button must append `save-button = Save Changes` to en-US.ftl"
    );

    // 4. Design Lint now flags `de-DE.ftl` as missing `save-button` with a one-click seed fix.
    let report = crate::design_lint::evaluate_project(&ws.project.get_untracked(), None);
    let missing = report
        .active_issues()
        .find(|i| i.rule == crate::design_lint::LintRuleId::MissingTranslation)
        .expect("Design Lint must flag MissingTranslation for de-DE after extracting a new key");
    assert!(missing.detail.contains("save-button"));
    let fix = missing.fix.clone().expect("SeedMissingTranslations fix");
    ws.project.update(|p| {
        let _ = fix.apply(p);
    });
    let after = crate::design_lint::evaluate_project(&ws.project.get_untracked(), None);
    assert!(
        after
            .active_issues()
            .all(|i| i.rule != crate::design_lint::LintRuleId::MissingTranslation),
        "Applying SeedMissingTranslations must clear MissingTranslation"
    );
    Ok(())
}
