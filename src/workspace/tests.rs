use lumina::Role;

use super::sample::{SAMPLE_SCREEN_HEIGHT, SAMPLE_SCREEN_WIDTH};
use super::*;
use crate::description::{AppTheme, AppearanceMode, Widget, WidgetNode};
use crate::keyboard_directory::KeyboardDirectoryState;
use crate::preferences::{LiveAppearance, Settings};
use crate::preferences_dialog::PreferencesState;

fn test_workspace() -> Workspace {
    let project = Project::new("Test");
    let settings = Settings::default();
    let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
    let kbd = KeyboardDirectoryState::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir =
            std::env::temp_dir().join(format!("lumina-ws-test-recovery-{}", uuid::Uuid::new_v4()));
        Workspace::new_with_recovery_store(
            project,
            prefs,
            kbd,
            settings,
            crate::autosave::RecoveryStore::new(dir),
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        Workspace::new(project, prefs, kbd, settings)
    }
}

fn names(ws: &Workspace) -> Vec<String> {
    ws.project
        .get_untracked()
        .screens
        .iter()
        .map(|s| s.name.clone())
        .collect()
}

/// Quitting asks only when there is something to lose. Asking here would
/// open a native dialog and the test would never return.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn quitting_with_nothing_unsaved_does_not_ask() {
    let ws = test_workspace();

    assert!(!ws.is_dirty());
    assert!(ws.confirm_quit());
}

#[test]
fn before_unload_prompts_only_when_dirty_and_does_not_mutate_state() {
    let ws = test_workspace();

    assert_eq!(
        ws.before_unload_decision(),
        lumina_ui::UnloadDecision::Allow
    );

    ws.do_action(|p| {
        p.metadata.name = "Edited".to_string();
    });
    assert_eq!(
        ws.before_unload_decision(),
        lumina_ui::UnloadDecision::Prompt
    );
    // Repeated checks remain dirty: the browser does not report whether the
    // user clicked Stay or Leave, so beforeunload must never clear state.
    assert!(ws.is_dirty_untracked());

    ws.undo();
    assert_eq!(
        ws.before_unload_decision(),
        lumina_ui::UnloadDecision::Allow
    );
}

/// The left sidebar is a shrink contest between the screen list, the
/// layers panel, and the palette. The screen list keeps its fixed height
/// and the two growing panels split the rest, so neither collapses to its
/// floor.
#[test]
fn left_sidebar_shares_height_between_layers_and_palette() {
    use lumina::ViewTree;

    let ws = test_workspace();
    let (w, h) = (1400.0, 900.0);
    let mut tree = ViewTree::new(ws.build()).expect("workspace view");
    tree.compute_layout(w, h).expect("layout");
    let height = |key: &str| {
        let id = tree
            .find_view_by_key(key)
            .unwrap_or_else(|| panic!("{key} view"));
        tree.get_bounds(id).expect("bounds").height
    };

    let layers = height("layers");
    let palette = height("palette");
    assert!(layers > 150.0, "layers panel squeezed to {layers} px");
    assert!(palette > 150.0, "palette squeezed to {palette} px");
    assert!(
        (layers - palette).abs() < layers.max(palette) * 0.5,
        "panels should share the sidebar, got layers {layers} px and palette {palette} px"
    );
}

#[test]
fn icons_tab_virtual_list_rebuilds_rows_on_scroll() {
    use lumina::ViewTree;

    let ws = test_workspace();
    ws.left_bottom_tab.set(LeftBottomTab::Icons);
    let mut tree = ViewTree::new(ws.build()).expect("workspace view");
    lumina_ui::sync_components(&tree);
    tree.compute_layout(1400.0, 900.0).expect("layout");

    // Initially row 0 is built and deep rows (e.g. index 85, Material set) are virtualized out.
    assert!(
        tree.id_for_key("icon-browser-list-rows-row-0").is_some(),
        "first icon row should be built"
    );
    assert!(
        tree.id_for_key("icon-browser-list-rows-row-85").is_none(),
        "row 85 should start outside the initial virtual window"
    );

    // Scroll deep into the list (111 items × 30px = 3330px; offset 2550px puts row 85 at top).
    ws.icon_browser.list_state.rows.scroll_to_index(85, false);
    let patched = lumina_ui::process_partial_updates(&mut tree, |k, e| {
        panic!("partial update for {k} failed: {e}");
    });
    assert!(
        patched >= 1,
        "scrolling icon browser must patch its virtual_list component"
    );
    assert!(
        tree.id_for_key("icon-browser-list-rows-row-85").is_some(),
        "scrolling down must materialize row 85 instead of empty spacer"
    );
}

#[test]
fn chrome_bars_are_flush_and_status_bar_contains_theme_select() {
    use lumina::{Role, ViewTree};

    let ws = test_workspace();
    let (w, h) = (1400.0, 900.0);
    let mut tree = ViewTree::new(ws.build()).expect("workspace view");
    tree.compute_layout(w, h).expect("layout");

    let rect = |key: &str| {
        let id = tree
            .find_view_by_key(key)
            .unwrap_or_else(|| panic!("{key} view"));
        tree.get_bounds(id).expect("bounds")
    };

    let tb = rect("toolbar");
    let sb = rect("status_bar");
    let screens = rect("screen_list");
    let layers = rect("layers");
    let palette = rect("palette");

    assert!(
        (sb.y + sb.height - h).abs() < 1.0,
        "status bar bottom ({}) should sit flush at window bottom ({h})",
        sb.y + sb.height
    );
    let screens_layers_gap = layers.y - (screens.y + screens.height);
    assert!(
        (1.0..=8.0).contains(&screens_layers_gap),
        "layers top ({}) should sit below screens ({}) separated by a draggable splitter (got {screens_layers_gap}px)",
        layers.y,
        screens.y + screens.height
    );
    let layers_palette_gap = palette.y - (layers.y + layers.height);
    assert!(
        (1.0..=8.0).contains(&layers_palette_gap),
        "palette top ({}) should sit below layers ({}) separated by a draggable splitter (got {layers_palette_gap}px)",
        palette.y,
        layers.y + layers.height
    );
    assert!(
        (screens.y - (tb.y + tb.height)).abs() < 1.0,
        "main area top ({}) should sit flush below toolbar ({}) with popover guide closed",
        screens.y,
        tb.y + tb.height
    );
    assert!(
        !ws.view_guide.is_open(),
        "view guide popover should start closed on launch"
    );
    assert!(
        tree.find_view_by_key("tb-view-guide-dot").is_some(),
        "unseen Screens guide should show the toolbar unread dot"
    );

    let mut combo_rect = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::ComboBox {
            combo_rect = tree.get_bounds(v.id());
        }
    });
    let combo = combo_rect.expect("theme select combobox in status bar");
    assert!(
        combo.y >= sb.y && combo.y + combo.height <= sb.y + sb.height,
        "theme select ({}, h={}) must fit inside status bar ({}, h={})",
        combo.y,
        combo.height,
        sb.y,
        sb.height
    );

    // Opening the guide popover marks Screens seen without shifting the workspace layout.
    ws.toggle_active_view_guide();
    assert!(ws.view_guide.is_open());
    let mut open_tree = ViewTree::new(ws.build()).expect("open guide workspace view");
    open_tree.compute_layout(w, h).expect("layout");
    let o_tb = open_tree.view_by_key("toolbar").expect("toolbar").1;
    let o_screens = open_tree.view_by_key("screen_list").expect("screen_list").1;
    assert!(
        (o_screens.y - (o_tb.y + o_tb.height)).abs() < 1.0,
        "opening guide popover must not push main area ({}) away from toolbar ({})",
        o_screens.y,
        o_tb.y + o_tb.height
    );
    assert!(
        open_tree.find_view_by_key("tb-view-guide-dot").is_none(),
        "unread dot should clear once Screens guide is opened"
    );
}

/// The screen list moves between screens on Up and Down. While a screen
/// is being renamed its field has focus, and the same keys move the caret
/// instead of switching screens under the rename.
#[test]
fn up_and_down_in_a_screen_rename_stay_in_the_field() {
    use lumina::{InteractionContext, Key, KeyEvent, Modifiers, PointerEvent, PointerEventKind};
    use lumina::{Role, ViewTree};

    let ws = test_workspace();
    ws.add_screen();
    ws.add_screen();
    ws.active_screen.set(1);
    ws.begin_screen_rename(1);

    let mut tree = ViewTree::new(ws.build()).expect("workspace view");
    tree.compute_layout(1400.0, 900.0).expect("layout");
    let mut list = None;
    tree.for_each_view(|v| {
        if v.a11y().label.as_deref() == Some("Screen list") {
            list = Some(v.id());
        }
    });
    let list = tree
        .get_bounds(list.expect("the screen list"))
        .expect("list bounds");
    let mut field = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::TextField
            && let Some(b) = tree.get_bounds(v.id())
            && list.contains(b.x + 1.0, b.y + 1.0)
        {
            field = Some(b);
        }
    });
    let field = field.expect("the rename field inside the screen list");

    let mut ctx = InteractionContext::new();
    let press = PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
    tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
    let none = Modifiers::default();
    tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Up, none));
    assert_eq!(
        ws.active_screen.get_untracked(),
        1,
        "Up leaves the screen put"
    );
    tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Down, none));
    assert_eq!(
        ws.active_screen.get_untracked(),
        1,
        "Down leaves the screen put"
    );
    assert_eq!(ws.screen_rename_target.get_untracked(), Some(1));
}

#[test]
fn unique_screen_name_respects_existing() {
    let mut project = Project::new("P");
    project.screens[0].name = "Screen".into();
    project.screens.push(Screen::new("Screen 2"));
    assert_eq!(unique_screen_name(&project, "Screen"), "Screen 3");
    assert_eq!(unique_screen_name(&project, "Other"), "Other");
}

#[test]
fn add_screen_appends_and_activates() {
    let ws = test_workspace();
    ws.project.update(|p| {
        p.screens[0].width = 390.0;
        p.screens[0].height = 844.0;
    });
    let before = ws.project.get_untracked().screens.len();

    ws.add_screen();

    let proj = ws.project.get_untracked();
    let after = proj.screens.len();
    assert_eq!(after, before + 1);
    assert_eq!(ws.active_screen.get_untracked(), after - 1);
    assert_eq!(proj.screens[after - 1].width, 390.0);
    assert_eq!(proj.screens[after - 1].height, 844.0);
    assert!(ws.undo.borrow().can_undo(), "add_screen must be undoable");
}

#[test]
fn add_screen_picks_unique_name() {
    let ws = test_workspace();
    // Rename the initial screen to "Screen" so the next add should
    // pick "Screen 2" — verifying the unique-name helper is plumbed.
    ws.project.update(|p| p.screens[0].name = "Screen".into());
    ws.add_screen();
    let n = names(&ws);
    assert_eq!(n, vec!["Screen", "Screen 2"]);
}

#[test]
fn rename_screen_commits_trimmed_name() {
    let ws = test_workspace();
    ws.rename_screen(0, "  Hero  ");
    assert_eq!(ws.project.get_untracked().screens[0].name, "Hero");
}

#[test]
fn rename_screen_rejects_duplicate() {
    let ws = test_workspace();
    ws.add_screen(); // project now has 2 screens
    ws.project.update(|p| p.screens[1].name = "Taken".into());
    ws.rename_screen(0, "Taken");
    // Index 0 must not have been renamed because index 1 already owns
    // that name — silent rejection, not a panic.
    assert_ne!(ws.project.get_untracked().screens[0].name, "Taken");
}

#[test]
fn rename_screen_empty_is_noop() {
    let ws = test_workspace();
    let before = ws.project.get_untracked().screens[0].name.clone();
    ws.rename_screen(0, "   ");
    assert_eq!(ws.project.get_untracked().screens[0].name, before);
    assert!(!ws.undo.borrow().can_undo());
}

#[test]
fn duplicate_screen_inserts_after_with_copy_suffix() {
    let ws = test_workspace();
    ws.project
        .update(|p| p.screens[0].name = "Dashboard".into());
    ws.duplicate_screen(0);
    let n = names(&ws);
    assert_eq!(n, vec!["Dashboard", "Dashboard Copy"]);
    assert_eq!(ws.active_screen.get_untracked(), 1);
}

#[test]
fn duplicate_screen_bumps_copy_name_when_colliding() {
    let ws = test_workspace();
    ws.project.update(|p| {
        p.screens[0].name = "A".into();
        p.screens.push(Screen::new("A Copy"));
    });
    ws.duplicate_screen(0);
    let n = names(&ws);
    assert_eq!(n, vec!["A", "A Copy 2", "A Copy"]);
}

#[test]
fn delete_screen_refuses_last_one() {
    let ws = test_workspace();
    assert_eq!(ws.project.get_untracked().screens.len(), 1);
    ws.delete_screen(0);
    assert_eq!(
        ws.project.get_untracked().screens.len(),
        1,
        "last screen must survive"
    );
}

#[test]
fn delete_screen_promotes_new_start_if_needed() {
    let ws = test_workspace();
    // Make screen 0 the start, add two more. Delete screen 0 and
    // check that screen 1 (now at index 0) inherits the start flag.
    ws.project.update(|p| p.screens[0].is_start = true);
    ws.add_screen();
    ws.add_screen();
    ws.delete_screen(0);
    assert!(ws.project.get_untracked().screens[0].is_start);
}

#[test]
fn delete_screen_updates_active_index() {
    let ws = test_workspace();
    ws.add_screen();
    ws.add_screen();
    assert_eq!(ws.project.get_untracked().screens.len(), 3);
    ws.active_screen.set_unchecked(2);
    ws.delete_screen(0);
    // Active should shift left by one since a lower-indexed screen was removed.
    assert_eq!(ws.active_screen.get_untracked(), 1);
}

#[test]
fn move_screen_reorders() {
    let ws = test_workspace();
    ws.project.update(|p| p.screens[0].name = "A".into());
    ws.add_screen();
    ws.add_screen();
    ws.project.update(|p| {
        p.screens[1].name = "B".into();
        p.screens[2].name = "C".into();
    });
    ws.move_screen(0, 2);
    assert_eq!(names(&ws), vec!["B", "C", "A"]);
}

#[test]
fn move_screen_keeps_active_in_view() {
    let ws = test_workspace();
    ws.add_screen();
    ws.add_screen();
    // Active = screen at index 1. Moving index 0 → 2 should shift
    // active to index 0 (since the screen at 1 now sits at 0).
    ws.active_screen.set_unchecked(1);
    ws.move_screen(0, 2);
    assert_eq!(ws.active_screen.get_untracked(), 0);
}

#[test]
fn set_start_screen_unsets_others() {
    let ws = test_workspace();
    ws.add_screen();
    ws.add_screen();
    ws.project.update(|p| p.screens[0].is_start = true);

    ws.set_start_screen(2);

    let proj = ws.project.get_untracked();
    assert!(!proj.screens[0].is_start);
    assert!(!proj.screens[1].is_start);
    assert!(proj.screens[2].is_start);
}

#[test]
fn screen_rename_flow_commits_buffer() {
    let ws = test_workspace();
    ws.begin_screen_rename(0);
    ws.screen_rename_buffer.set("Renamed");
    ws.commit_screen_rename();
    assert!(ws.screen_rename_target.get_untracked().is_none());
    assert_eq!(ws.project.get_untracked().screens[0].name, "Renamed");
}

#[test]
fn screen_rename_cancel_discards_buffer() {
    let ws = test_workspace();
    let before = ws.project.get_untracked().screens[0].name.clone();
    ws.begin_screen_rename(0);
    ws.screen_rename_buffer.set("Junk");
    ws.cancel_screen_rename();
    assert!(ws.screen_rename_target.get_untracked().is_none());
    assert_eq!(ws.project.get_untracked().screens[0].name, before);
}

// ── Search ─────────────────────────────────────────────────────────
#[test]
fn toggle_search_flips_visibility_and_resets_query() {
    let ws = test_workspace();
    ws.search_query.set("stale");
    ws.toggle_search();
    assert!(ws.search_visible.get_untracked());
    assert_eq!(ws.search_query.get(), "", "open must reset the query");
    ws.toggle_search();
    assert!(!ws.search_visible.get_untracked());
}

#[test]
fn pick_search_hit_jumps_to_screen_and_selects_node() {
    let ws = test_workspace();
    // Project: screen 0 has a label, screen 1 has a button named "Save".
    ws.add_screen();
    let save_node = WidgetNode::new(Widget::Button {
        text: "Save".into(),
        variant: crate::description::ButtonVariant::Primary,
        icon: None,
    });
    let save_id = save_node.id.0.clone();
    ws.project.update(|p| {
        p.screens[1].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(save_node);
    });

    // Search for "Save" and pick the first hit.
    let hits = ws.project.get_untracked().search("Save");
    assert_eq!(hits.len(), 1);
    ws.open_search();
    ws.pick_search_hit(&hits[0]);

    assert_eq!(ws.active_screen.get_untracked(), 1, "jumps to screen 1");
    assert!(
        ws.canvas.selection.get_untracked().contains(&save_id),
        "selects the matched node"
    );
    assert!(!ws.search_visible.get_untracked(), "closes the palette");
}

#[test]
fn pick_search_hit_noop_for_stale_screen_index() {
    let ws = test_workspace();
    // Hand-build a hit pointing at a screen that doesn't exist —
    // simulates what would happen if the project changed between
    // search and pick without the palette being dismissed.
    let hit = crate::description::SearchHit {
        screen_idx: 99,
        component_id: None,
        screen_name: "Ghost".into(),
        node_id: "phantom".into(),
        display_name: "Phantom".into(),
        type_name: "Label",
        snippet: None,
    };
    let active_before = ws.active_screen.get_untracked();
    ws.open_search();
    ws.pick_search_hit(&hit);
    assert_eq!(ws.active_screen.get_untracked(), active_before);
    assert!(
        ws.search_visible.get_untracked(),
        "stale hits must not close the palette",
    );
}

// ── Sample project ──────────────────────────────────────────────────

#[test]
fn sample_project_exports_cleanly_with_navigation_and_handlers() {
    let project = sample_project();
    assert_eq!(project.screens.len(), 5);
    assert_eq!(project.screens[0].name, "Dashboard");
    assert!(project.screens[0].is_start);
    assert_eq!(project.screens[1].name, "Tasks");
    assert_eq!(project.screens[2].name, "Settings");
    assert_eq!(project.screens[3].name, "New Task");
    assert!(project.screens[3].presentation.is_overlay());
    assert!(
        matches!(
            project.screens[3].root.widget,
            Widget::Panel { glass: None }
        ),
        "New Task modal must root in a theme-following Panel so exported apps render a real modal surface"
    );
    assert_eq!(project.screens[4].name, "App Shell");
    assert!(project.screens[4].is_shell);
    assert!(project.screens[4].has_route_outlet());

    assert_eq!(project.appearance_mode, AppearanceMode::Adaptive);
    assert_eq!(project.app_theme, AppTheme::Frosted);
    assert_eq!(project.dark_app_theme, Some(AppTheme::Obsidian));
    assert!(project.materials.contains_key("Surface Card"));
    assert!(
        project
            .materials
            .values()
            .all(|m| m.config.backdrop.is_none()),
        "Taskflow's plain-background sample should not define backdrop-blur materials"
    );
    fn assert_no_backdrop_blur(node: &WidgetNode, project: &Project) {
        assert!(
            !matches!(node.widget, Widget::Panel { glass: Some(_) }),
            "Taskflow node {:?} should not enable Panel glass blur",
            node.name
        );
        if let Some(mat_ref) = &node.style.material {
            for scheme in [lumina::ColorScheme::Light, lumina::ColorScheme::Dark] {
                let cfg = mat_ref
                    .resolve_config(&project.materials, scheme)
                    .expect("Taskflow material reference must resolve");
                assert!(
                    cfg.backdrop.is_none(),
                    "Taskflow node {:?} should not use a backdrop-blur material",
                    node.name
                );
            }
        }
        for child in &node.children {
            assert_no_backdrop_blur(child, project);
        }
        for variant in node.states.values() {
            assert_no_backdrop_blur(variant, project);
        }
    }
    for screen in &project.screens {
        assert_no_backdrop_blur(&screen.root, &project);
    }
    assert!(project.toast_reactions.contains_key("create_task"));
    assert!(project.toast_reactions.contains_key("save_settings"));
    assert!(
        project
            .confirmation_guards
            .contains_key("reset_preferences")
    );
    assert_eq!(project.keyboard_shortcuts.len(), 2);

    let generated = crate::export::generate(&project).expect("sample project must export");
    assert!(
        generated.ui_rs.contains("Screen::Dashboard")
            && generated.ui_rs.contains("Screen::Tasks")
            && generated.ui_rs.contains("Screen::Settings"),
        "all main screens must appear in generated ui.rs"
    );
    assert!(
        generated.ui_rs.contains("nav.push(Screen::Settings)"),
        "Dashboard should push Settings"
    );
    assert!(
        generated.ui_rs.contains("nav.push(Screen::Tasks)"),
        "Dashboard should push Tasks"
    );
    assert!(
        generated.ui_rs.contains("nav.set_root(Screen::Dashboard)"),
        "subscreens should reset back to Dashboard"
    );
    assert!(
        generated.ui_rs.contains("app_shell_view(state, nav)"),
        "Taskflow view() should wrap NavigationStack in app_shell_view"
    );
    assert!(
        generated
            .ui_rs
            .contains("matches!(state.nav.top(), Some(Screen::Dashboard))"),
        "App Shell nav controls should emit active-route highlighting"
    );
    assert!(
        generated
            .ui_rs
            .contains(".shortcut(Shortcut::new(Modifier::Primary, Key::S))"),
        "Settings Save button should emit inline shortcut hint"
    );
    assert!(
        generated.ui_rs.contains("TextTier::Title"),
        "semantic TextTier typography should lower to theme tiers"
    );
    assert!(
        generated.app_rs.contains("pub fn create_task(")
            && generated.app_rs.contains("pub fn save_settings(")
            && generated.app_rs.contains("pub fn reset_preferences(")
            && generated
                .app_rs
                .contains("pub fn toggle_task(_state: &AppState, _id: String)")
            && generated
                .app_rs
                .contains("pub fn toggle_dashboard_task(_state: &AppState)"),
        "wired handlers should generate typed stubs in app.rs"
    );
    assert!(
        generated
            .app_rs
            .contains("#[derive(Clone, PartialEq)]\npub struct TaskItem")
            && generated
                .app_rs
                .contains("pub tasks: Signal<Vec<TaskItem>>")
            && generated.app_rs.contains("tasks: Signal::new(Vec::new())"),
        "Taskflow repeater collection should be signal-native with PartialEq item struct"
    );
    let normalized_ui: String = generated
        .ui_rs
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        normalized_ui.contains("state.tasks.get().into_iter()"),
        "Taskflow repeater should read state.tasks reactively"
    );
    assert!(
        generated
            .ui_rs
            .contains("component(format!(\"tasks.task.{}\", task.id),")
            && generated
                .ui_rs
                .contains("component(\"shell.desktop_sidebar\","),
        "Taskflow export should wrap repeater rows and reactive App Shell chrome in component()"
    );
    assert!(
        generated
            .ui_rs
            .contains("pub new_task_title: TextFieldState")
            && generated
                .ui_rs
                .contains("pub new_task_notes: TextFieldState")
            && generated
                .ui_rs
                .contains("pub new_task_priority: Signal<Option<usize>>")
            && generated
                .ui_rs
                .contains("pub new_task_tag: Signal<Option<usize>>"),
        "New Task modal inputs should expose readable UiState field names"
    );
    assert_eq!(generated.crate_name, "taskflow");
    assert!(generated.cargo_toml.contains("name = \"taskflow\""));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn export_directory_remembers_colocated_relative_and_absolute_paths() {
    let ws = test_workspace();
    let project = Project::new("Order History");
    let file = ProjectFile::loaded(
        std::path::PathBuf::from("/tmp/studio/order-history.lumina"),
        &project,
    );
    ws.replace_project(project, file);

    // Exporting into the same directory as the `.lumina` file stores `"."`
    // and resolves back to the clean directory path (no trailing `/.`).
    ws.remember_export_directory("/tmp/studio");
    assert_eq!(
        ws.project.get_untracked().export.directory.as_deref(),
        Some(".")
    );
    ws.export_dialog.reset_for_project();
    ws.open_export();
    assert_eq!(ws.export_dialog.output_dir.get_untracked(), "/tmp/studio");

    // Exporting underneath the project file's parent stores a relative path.
    ws.remember_export_directory("/tmp/studio/crates/order-history");
    assert_eq!(
        ws.project.get_untracked().export.directory.as_deref(),
        Some("crates/order-history")
    );
    ws.export_dialog.reset_for_project();
    ws.open_export();
    assert_eq!(
        ws.export_dialog.output_dir.get_untracked(),
        "/tmp/studio/crates/order-history"
    );

    // Exporting outside the project file's parent stores the absolute path.
    ws.remember_export_directory("/tmp/other-root/order-history");
    assert_eq!(
        ws.project.get_untracked().export.directory.as_deref(),
        Some("/tmp/other-root/order-history")
    );
    ws.export_dialog.reset_for_project();
    ws.open_export();
    assert_eq!(
        ws.export_dialog.output_dir.get_untracked(),
        "/tmp/other-root/order-history"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn complete_export_colocates_unsaved_project_and_reopens_by_folder() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("lumina-colocate-test-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();

    let ws = test_workspace();
    let sample = sample_project();
    ws.replace_project(sample.clone(), ProjectFile::untitled(&sample));
    assert!(ws.file.borrow().path.is_none());

    let saved = ws
        .complete_export(&dir.to_string_lossy(), true)
        .expect("unsaved project should be saved into crate folder");
    assert_eq!(saved, dir.join("taskflow.lumina"));
    assert!(saved.is_file());
    assert!(
        !ws.is_dirty(),
        "co-located save should leave workspace clean"
    );
    assert_eq!(
        ws.project.get_untracked().export.directory.as_deref(),
        Some(".")
    );

    // A fresh workspace can reopen the crate folder directly and remembers
    // the crate folder as its export target.
    let ws2 = test_workspace();
    assert!(ws2.open_path_or_folder(&dir));
    assert_eq!(ws2.project.get_untracked().metadata.name, "Taskflow");
    assert_eq!(ws2.file.borrow().path.as_deref(), Some(saved.as_path()));
    ws2.open_export();
    assert_eq!(
        ws2.export_dialog.output_dir.get_untracked(),
        dir.to_string_lossy()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sample_project_screens_fit_within_their_artboards() {
    use lumina::{TextMeasurer, ViewTree};
    use lumina_ui::theme::ObsidianTheme;

    struct CharMeasurer;
    impl TextMeasurer for CharMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            let char_w = font_size * 0.55;
            let natural_w = text.chars().count() as f32 * char_w;
            match max_width {
                Some(max_w) if max_w > 0.0 && natural_w > max_w => {
                    let lines = (natural_w / max_w).ceil().max(1.0);
                    (max_w, lines * line_height)
                }
                _ => (natural_w, line_height),
            }
        }
    }

    let viewports: &[(&str, f32, f32)] = &[
        ("Desktop", SAMPLE_SCREEN_WIDTH, SAMPLE_SCREEN_HEIGHT),
        ("Wide", 1280.0, 800.0),
        ("Mobile", 390.0, 844.0),
    ];

    let project = sample_project();
    let settings = Settings::default();
    let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
    let kbd = KeyboardDirectoryState::new();
    let ws = Workspace::new(project.clone(), prefs, kbd, settings);
    let theme = ObsidianTheme::new();

    for &(vp_name, vp_w, vp_h) in viewports {
        for (idx, screen) in project.screens.iter().enumerate() {
            ws.active_screen.set_unchecked(idx);
            let view = if screen.presentation.is_overlay() {
                ws.project.update(|p| {
                    p.screens[idx].width = vp_w;
                    p.screens[idx].height = vp_h;
                });
                ws.canvas.build_active()
            } else {
                ws.canvas.build(&screen.root, vp_w, vp_h, &theme)
            };
            let mut tree = ViewTree::new(view).expect("canvas tree");
            tree.compute_layout_with_text(1600.0, 1200.0, &mut CharMeasurer)
                .expect("layout");

            let artboard_id = tree.find_view_by_key("artboard").expect("artboard");
            let ab = tree.get_bounds(artboard_id).expect("artboard bounds");
            assert!(
                (ab.width - vp_w).abs() < 1.0 && (ab.height - vp_h).abs() < 1.0,
                "screen '{}' ({vp_name}) artboard size mismatch: got {}x{}",
                screen.name,
                ab.width,
                ab.height
            );

            // Controls inside a ScrollView may scroll vertically below the viewport;
            // every control must still fit horizontally inside the artboard, and
            // non-scrollable controls must fit vertically too.
            let mut scroll_ids = Vec::new();
            tree.for_each_view(|v| {
                if v.a11y().role == Role::ScrollView {
                    scroll_ids.push(v.id());
                }
            });
            let is_inside_scroll = |mut id: lumina::ViewId| -> bool {
                while let Some(parent) = tree.find_parent(id) {
                    if scroll_ids.contains(&parent) {
                        return true;
                    }
                    id = parent;
                }
                false
            };

            let mut saw_breadcrumb = false;
            tree.for_each_view(|v| {
                let role = v.a11y().role;
                if role == Role::Navigation {
                    saw_breadcrumb = true;
                }
                if matches!(
                    role,
                    Role::Button
                        | Role::Checkbox
                        | Role::Switch
                        | Role::TextField
                        | Role::Slider
                        | Role::ComboBox
                        | Role::RadioButton
                        | Role::Link
                        | Role::Navigation
                ) {
                    let b = tree.get_bounds(v.id()).expect("control bounds");
                    assert!(
                        b.x >= ab.x - 1.0 && b.x + b.width <= ab.x + ab.width + 1.0,
                        "screen '{}' ({vp_name}) control {:?} ({:?}) overflows artboard horizontally {:?}: got {:?}",
                        screen.name,
                        role,
                        v.a11y().label,
                        ab,
                        b
                    );
                    if !is_inside_scroll(v.id()) {
                        assert!(
                            b.y >= ab.y - 1.0 && b.y + b.height <= ab.y + ab.height + 1.0,
                            "screen '{}' ({vp_name}) control {:?} ({:?}) overflows artboard vertically {:?}: got {:?}",
                            screen.name,
                            role,
                            v.a11y().label,
                            ab,
                            b
                        );
                    }
                }
            });

            if screen.name == "Tasks" {
                if vp_name == "Mobile" {
                    assert!(
                        !saw_breadcrumb,
                        "Tasks breadcrumb must hide on Mobile to avoid clipping"
                    );
                } else {
                    assert!(
                        saw_breadcrumb,
                        "Tasks breadcrumb should be visible on {vp_name}"
                    );
                }
            }
        }
    }
}

#[test]
fn sample_settings_columns_stay_equal_before_and_after_typing_bio() {
    use lumina::ViewTree;
    use lumina_ui::theme::FrostedTheme;

    fn find_by_name<'a>(node: &'a WidgetNode, target: &str) -> Option<&'a WidgetNode> {
        if node.name.as_deref() == Some(target) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_by_name(child, target))
    }

    fn set_bio_value(node: &mut WidgetNode, new_value: &str) -> bool {
        if let Widget::TextArea { value, .. } = &mut node.widget {
            *value = new_value.to_string();
            return true;
        }
        node.children
            .iter_mut()
            .any(|child| set_bio_value(child, new_value))
    }

    let measure_settings = |bio_value: &str, vp_w: f32, vp_h: f32| {
        let mut project = sample_project();
        let settings_screen = project
            .screens
            .iter_mut()
            .find(|s| s.name == "Settings")
            .expect("Settings screen");
        if !bio_value.is_empty() {
            assert!(
                set_bio_value(&mut settings_screen.root, bio_value),
                "Settings should contain Bio TextArea"
            );
        }
        let profile_id = find_by_name(&settings_screen.root, "Profile")
            .expect("Profile panel")
            .id
            .0
            .clone();
        let prefs_id = find_by_name(&settings_screen.root, "Preferences")
            .expect("Preferences panel")
            .id
            .0
            .clone();

        let settings = Settings::default();
        let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let kbd = KeyboardDirectoryState::new();
        let ws = Workspace::new(project.clone(), prefs, kbd, settings);
        let theme = FrostedTheme::new();
        let root = &project
            .screens
            .iter()
            .find(|s| s.name == "Settings")
            .expect("Settings")
            .root;
        let view = ws.canvas.build(root, vp_w, vp_h, &theme);
        let mut tree = ViewTree::new(view).expect("canvas tree");
        let mut measurer = lumina::text::TextRenderer::new();
        tree.compute_layout_with_text(1600.0, 1200.0, &mut measurer)
            .expect("layout");
        let (_, prof) = tree
            .view_by_key(&format!("canvas-node-{profile_id}"))
            .expect("Profile bounds");
        let (_, pref) = tree
            .view_by_key(&format!("canvas-node-{prefs_id}"))
            .expect("Preferences bounds");
        (prof, pref)
    };

    let (empty_prof, empty_pref) = measure_settings("", SAMPLE_SCREEN_WIDTH, SAMPLE_SCREEN_HEIGHT);
    assert!(
        (empty_prof.width - empty_pref.width).abs() <= 1.0,
        "Settings columns must be equal width with placeholder showing: Profile={}, Preferences={}",
        empty_prof.width,
        empty_pref.width
    );

    let (typed_prof, typed_pref) = measure_settings("a", SAMPLE_SCREEN_WIDTH, SAMPLE_SCREEN_HEIGHT);
    assert!(
        (typed_prof.width - empty_prof.width).abs() <= 0.5
            && (typed_pref.width - empty_pref.width).abs() <= 0.5,
        "Typing into Bio must not reflow Settings columns: empty=({}, {}), typed=({}, {})",
        empty_prof.width,
        empty_pref.width,
        typed_prof.width,
        typed_pref.width
    );

    let (compact_prof, compact_pref) = measure_settings("", 390.0, 844.0);
    assert!(
        compact_prof.height > 100.0 && compact_pref.height > 100.0,
        "Compact vertical Settings columns must keep intrinsic height (flex_basis: Auto): Profile={}, Preferences={}",
        compact_prof.height,
        compact_pref.height
    );
    assert!(
        compact_pref.y >= compact_prof.y + compact_prof.height - 1.0,
        "Compact Settings columns should stack vertically without overlap"
    );
}

#[test]
fn undo_after_add_screen_clamps_active_screen() {
    let ws = test_workspace();
    let initial_screens = ws.project.get_untracked().screens.len();
    ws.add_screen();
    assert_eq!(
        ws.project.get_untracked().screens.len(),
        initial_screens + 1
    );
    assert_eq!(ws.active_screen.get_untracked(), initial_screens);

    ws.undo();
    assert_eq!(ws.project.get_untracked().screens.len(), initial_screens);
    assert_eq!(
        ws.active_screen.get_untracked(),
        initial_screens - 1,
        "active_screen must clamp back into range after undoing Add Screen"
    );
}

#[test]
fn undo_resyncs_app_theme_dropdown_index() {
    let ws = test_workspace();
    let original = ws.project.get_untracked().app_theme.index();
    let next = (original + 1) % AppTheme::ALL.len();
    ws.do_action(|p| {
        p.app_theme = AppTheme::from_index(next);
    });
    ws.app_theme.set(Some(next));

    ws.undo();
    assert_eq!(ws.app_theme.get_untracked(), Some(original));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn restore_snapshot_keeps_disk_baseline_dirty() {
    let ws = test_workspace();
    assert!(!ws.is_dirty());

    let older = Project::new("Older Snapshot");
    assert!(ws.restore_snapshot(older));
    assert!(
        ws.is_dirty(),
        "restoring an older snapshot must register as dirty until saved"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn startup_discovers_crashed_draft_supersedes_welcome_and_recovers() {
    let recovery_dir =
        std::env::temp_dir().join(format!("lumina-ws-recovery-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&recovery_dir).unwrap();

    // Simulate a crashed session with an unsaved untitled project.
    let mut crashed_project = Project::new("Crashed Draft");
    crashed_project.screens[0].name = "Recovered Home".to_string();
    {
        let mut crashed = crate::autosave::RecoveryStore::new(recovery_dir.clone());
        crashed.write_draft(&crashed_project, None).unwrap();
    }

    // Launch a new workspace pointing at the same recovery dir.
    let settings = Settings::default();
    let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
    let ws = Workspace::new_with_recovery_store(
        Project::new("Untitled"),
        prefs,
        KeyboardDirectoryState::new(),
        settings,
        crate::autosave::RecoveryStore::new(recovery_dir.clone()),
    );

    assert!(ws.recovery_dialog.visible.get_untracked());
    assert!(
        !ws.welcome.visible.get_untracked(),
        "Welcome should stay suppressed while recovery dialog is open"
    );
    assert_eq!(ws.recoverable_count.get_untracked(), 1);

    let entry = ws.recovery_dialog.entries.get_untracked()[0].clone();
    assert!(ws.recover_entry_confirmed(entry.clone()));
    assert_eq!(ws.project.get_untracked().metadata.name, "Crashed Draft");
    assert_eq!(ws.project.get_untracked().screens[0].name, "Recovered Home");
    assert!(
        ws.is_dirty(),
        "recovered untitled project must stay dirty until saved"
    );
    assert!(
        ws.autosave_saved_at.get_untracked().is_some(),
        "active session must immediately re-protect recovered work"
    );
    assert!(
        !entry.path.exists(),
        "old crashed draft should be removed once active session protects it"
    );
    assert_eq!(ws.recoverable_count.get_untracked(), 0);

    // Saving to disk clears the active session's draft and dirty indicator.
    let save_path = recovery_dir.join("SavedRecovered.lumina");
    assert!(ws.write_to(&save_path));
    assert!(!ws.is_dirty());
    assert!(ws.autosave_saved_at.get_untracked().is_none());
    assert!(!ws.autosave.borrow().store().session_draft_path().exists());

    let _ = std::fs::remove_dir_all(&recovery_dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn autosave_tick_writes_after_debounce_and_clears_on_undo_to_clean() {
    let ws = test_workspace();
    let t0 = web_time::Instant::now();

    // Mutate the project via an undoable edit.
    ws.do_action(|p| {
        p.metadata.name = "Edited".to_string();
    });
    assert!(ws.is_dirty());

    // First tick observes the edit; 4s later still debouncing; 5s later flushes.
    ws.tick_autosave_at(t0);
    assert!(ws.autosave_saved_at.get_untracked().is_none());
    ws.tick_autosave_at(t0 + std::time::Duration::from_secs(4));
    assert!(ws.autosave_saved_at.get_untracked().is_none());
    ws.tick_autosave_at(t0 + std::time::Duration::from_secs(5));
    assert!(ws.autosave_saved_at.get_untracked().is_some());
    let draft_path = ws.autosave.borrow().store().session_draft_path();
    assert!(draft_path.exists());

    // Undo back to clean baseline removes the draft on next tick.
    ws.undo();
    assert!(!ws.is_dirty());
    ws.tick_autosave_at(t0 + std::time::Duration::from_secs(6));
    assert!(ws.autosave_saved_at.get_untracked().is_none());
    assert!(!draft_path.exists());

    let _ = std::fs::remove_dir_all(ws.autosave.borrow().store().dir());
}

#[test]
fn add_overlay_screen_appends_activates_and_is_undoable() {
    let ws = test_workspace();
    let initial_len = ws.project.get_untracked().screens.len();
    ws.add_overlay_screen(crate::description::ScreenPresentation::sheet());
    let proj = ws.project.get_untracked();
    assert_eq!(proj.screens.len(), initial_len + 1);
    let added = proj.screens.last().unwrap();
    assert!(added.is_overlay());
    assert!(matches!(
        added.presentation,
        crate::description::ScreenPresentation::Sheet { .. }
    ));
    assert_eq!(ws.active_screen.get_untracked(), initial_len);
    assert!(ws.undo.borrow().can_undo());

    ws.undo();
    assert_eq!(ws.project.get_untracked().screens.len(), initial_len);
}

#[test]
fn switching_screen_presets_fits_and_centers_canvas_and_undo_restores() {
    use lumina::{InteractionContext, PointerEvent, PointerEventKind, Role, ViewTree};

    lumina_ui::reset_build_ids();
    let ws = test_workspace();
    let (vw, vh) = (1000.0, 800.0);
    ws.canvas.center_in_viewport(vw, vh);

    let expected_fit = |w: f32, h: f32| -> (f32, f32, f32) {
        let z = ((vw - 64.0) / w).min((vh - 64.0) / h).min(1.0);
        (z, (vw - w * z) / 2.0, (vh - h * z) / 2.0)
    };
    let assert_fitted = |w: f32, h: f32| {
        let (ez, ex, ey) = expected_fit(w, h);
        assert!(
            (ws.canvas.zoom.get_untracked() - ez).abs() < 0.001,
            "expected zoom {ez}, got {}",
            ws.canvas.zoom.get_untracked()
        );
        assert!((ws.canvas.pan_x.get_untracked() - ex).abs() < 0.01);
        assert!((ws.canvas.pan_y.get_untracked() - ey).abs() < 0.01);
    };

    let click_preset = |name: &str| {
        let root = View::new()
            .style(Style::new().width(300.0).height(900.0))
            .child(ws.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout(300.0, 900.0).expect("layout");
        let mut btn_bounds = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::RadioButton && v.a11y().label.as_deref() == Some(name) {
                btn_bounds = tree.get_bounds(v.id());
            }
        });
        let btn = btn_bounds.unwrap_or_else(|| panic!("{name} preset button"));
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    };

    // Switch to Mobile (390×844) — fits vertically in 800px viewport and centers.
    ws.canvas.zoom.set(1.5);
    ws.canvas.pan_x.set(10.0);
    ws.canvas.pan_y.set(10.0);
    click_preset("Mobile");
    assert_fitted(390.0, 844.0);

    // Switch to Wide (1280×800) — fits horizontally in 1000px viewport and centers.
    click_preset("Wide");
    assert_fitted(1280.0, 800.0);

    // Pan/zoom away and click already-active Wide — re-fits & centers without adding an undo step.
    let depth_before = ws.undo.borrow().undo_depth();
    ws.canvas.zoom.set(1.5);
    ws.canvas.pan_x.set(123.0);
    ws.canvas.pan_y.set(-45.0);
    click_preset("Wide");
    assert_eq!(ws.undo.borrow().undo_depth(), depth_before);
    assert_fitted(1280.0, 800.0);

    // Switch to Desktop (880×620) — fits at 100% and centers.
    click_preset("Desktop");
    assert_fitted(880.0, 620.0);

    // Undo back to Wide — fits and centers Wide.
    ws.undo();
    assert_fitted(1280.0, 800.0);

    // Redo back to Desktop — fits and centers Desktop.
    ws.redo();
    assert_fitted(880.0, 620.0);

    // Undoing a non-resize edit preserves zoom and pan.
    ws.do_action(|p| {
        p.metadata.name = "Renamed".into();
    });
    ws.canvas.zoom.set(1.25);
    ws.canvas.pan_x.set(77.0);
    ws.canvas.pan_y.set(33.0);
    ws.undo();
    assert_eq!(ws.canvas.zoom.get_untracked(), 1.25);
    assert_eq!(ws.canvas.pan_x.get_untracked(), 77.0);
    assert_eq!(ws.canvas.pan_y.get_untracked(), 33.0);
}

#[test]
fn toggling_design_lint_panel_animates_vertical_split_smoothly() {
    use lumina::InteractionContext;

    struct ApproxText;
    impl lumina::TextMeasurer for ApproxText {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (
                text.len() as f32 * font_size * 0.5,
                line_height.max(font_size),
            )
        }
    }

    let ws = test_workspace();
    let build_root = || {
        lumina_ui::reset_build_ids();
        View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(ws.build())
    };

    let slot_key = format!("__split_second_px2_{:?}", ws.lint_panel.drawer_height.id());
    let mut ctx = InteractionContext::new();
    let mut tree = lumina::ViewTree::new(build_root()).expect("workspace tree");
    let dt = 1.0 / 60.0;
    ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
        .expect("initial");

    let slot_height = |tree: &lumina::ViewTree| {
        tree.get_bounds(tree.find_view_by_key(&slot_key).expect("lint split slot"))
            .expect("slot bounds")
            .height
    };
    assert_eq!(
        slot_height(&tree),
        0.0,
        "lint panel starts collapsed at 0px"
    );
    assert!(
        tree.get_style(tree.find_view_by_key(&slot_key).unwrap())
            .unwrap()
            .inert,
        "collapsed lint slot must be inert"
    );

    // Open the Design Lint drawer and step frames: height must interpolate smoothly.
    ws.lint_panel.open.set(true);
    tree.set_root(build_root()).expect("update open");
    let mut heights = Vec::new();
    for _ in 0..45 {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("step open");
        heights.push(slot_height(&tree));
    }
    assert!(
        heights.iter().any(|&h| h > 10.0 && h < 200.0),
        "expected intermediate animated heights while opening, got: {heights:?}"
    );
    let settled_open = *heights.last().unwrap();
    assert!(
        (settled_open - 220.0).abs() < 4.0,
        "expected open drawer to settle near 220px, got {settled_open}"
    );

    // Close the drawer and step frames: height must spring smoothly back to 0px.
    ws.lint_panel.open.set(false);
    tree.set_root(build_root()).expect("update close");
    let mut close_heights = Vec::new();
    for _ in 0..45 {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("step close");
        close_heights.push(slot_height(&tree));
    }
    assert!(
        close_heights.iter().any(|&h| h > 10.0 && h < 200.0),
        "expected intermediate animated heights while closing, got: {close_heights:?}"
    );
    let settled_closed = *close_heights.last().unwrap();
    assert!(
        settled_closed < 1.0,
        "expected closed drawer to settle at 0px, got {settled_closed}"
    );
}

#[test]
fn color_vision_cycle_and_toolbar_popover_layout() {
    use crate::a11y_audit::ColorVisionMode;
    use lumina::ViewTree;

    let ws = test_workspace();
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Normal
    );

    // Cycling on the canvas steps through all four profiles and wraps.
    ws.cycle_color_vision();
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Deuteranopia
    );
    ws.cycle_color_vision();
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Protanopia
    );
    ws.cycle_color_vision();
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Tritanopia
    );
    ws.cycle_color_vision();
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Normal
    );

    // When Live Preview is open, cycling operates on the preview simulation instead.
    ws.preview.open_at(None);
    ws.cycle_color_vision();
    assert_eq!(
        ws.preview.simulation.get_untracked().color_vision,
        ColorVisionMode::Deuteranopia
    );
    assert_eq!(
        ws.canvas.a11y_simulation.get_untracked().color_vision,
        ColorVisionMode::Normal
    );
    ws.preview.close();

    // Open the toolbar Accessibility Simulation popover in populated active state
    // and verify trigger + popover overlay lay out with non-collapsed bounds.
    ws.canvas.a11y_simulation.update(|s| {
        s.color_vision = ColorVisionMode::Deuteranopia;
        s.high_contrast = true;
    });
    ws.a11y_sim_popover_open.set(true);
    struct ApproxText;
    impl lumina::TextMeasurer for ApproxText {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (
                text.len() as f32 * font_size * 0.55,
                line_height.max(font_size),
            )
        }
    }

    let root = ws.build();
    let mut tree = ViewTree::new(root).expect("workspace tree");
    tree.set_overlay_resolver(Some(Box::new(lumina_ui::StandardResolver::new())));
    tree.compute_layout_with_text(1280.0, 800.0, &mut ApproxText)
        .expect("layout");

    let trigger_id = tree
        .find_view_by_key("tb-a11y-sim-tip")
        .expect("toolbar a11y sim trigger present");
    let trigger_bounds = tree.get_bounds(trigger_id).expect("trigger bounds");
    assert!(trigger_bounds.width > 20.0 && trigger_bounds.height >= 20.0);

    let popover_layer = tree
        .overlays()
        .find(|layer| {
            layer
                .tree
                .find_view_by_key("a11y-sim-popover-cvd")
                .is_some()
        })
        .expect("a11y simulation popover overlay resolved");
    let ptree = &popover_layer.tree;

    let cvd_id = ptree
        .find_view_by_key("a11y-sim-popover-cvd")
        .expect("segmented color vision picker mounted when popover open");
    let hc_id = ptree
        .find_view_by_key("a11y-sim-popover-hc")
        .expect("high contrast checkbox mounted");
    let lt_id = ptree
        .find_view_by_key("a11y-sim-popover-lt")
        .expect("large text checkbox mounted");
    let reset_id = ptree
        .find_view_by_key("a11y-sim-popover-reset")
        .expect("reset button mounted while active");

    for (name, id) in [
        ("cvd", cvd_id),
        ("hc", hc_id),
        ("lt", lt_id),
        ("reset", reset_id),
    ] {
        let b = ptree
            .get_bounds(id)
            .unwrap_or_else(|| panic!("{name} bounds"));
        assert!(
            b.width > 10.0 && b.height > 10.0,
            "{name} should have non-collapsed bounds, got {b:?}"
        );
    }
    let cvd_b = ptree.get_bounds(cvd_id).unwrap();
    let hc_b = ptree.get_bounds(hc_id).unwrap();
    let lt_b = ptree.get_bounds(lt_id).unwrap();
    assert!(
        hc_b.y >= cvd_b.y + cvd_b.height,
        "checkboxes must sit below the CVD segmented picker without overlap"
    );
    assert!(
        lt_b.y >= hc_b.y + hc_b.height,
        "large text toggle must sit below high contrast without overlap"
    );
}

#[test]
fn accessibility_popover_text_scale_and_accent_simulation_state_and_reset() {
    use crate::a11y_audit::{
        AccessibilitySimulation, SystemAccentPreset, TextScalePreset, resolve_simulated_theme,
    };
    use lumina::ViewTree;
    use lumina_ui::theme::{TextTier, Theme};

    let ws = test_workspace();
    let proj = ws.project.get_untracked();
    let base_theme = resolve_simulated_theme(&proj, false, &AccessibilitySimulation::default());

    // Simulate 150% text scale and Purple OS accent.
    ws.canvas.a11y_simulation.update(|s| {
        s.set_text_scale(TextScalePreset::Scale150);
        s.system_accent = SystemAccentPreset::Purple;
    });
    let sim = ws.canvas.a11y_simulation.get_untracked();
    assert!(sim.is_any_active());
    assert!(sim.is_canvas_simulation_active());
    assert!((sim.font_scale() - 1.5).abs() < 1e-5);
    assert!(!sim.large_text);
    let summary = sim.active_summary();
    assert!(
        summary.contains("150% Text") && summary.contains("Purple Accent"),
        "toolbar summary should mention active text scale and accent, got: {summary:?}"
    );

    let simulated = resolve_simulated_theme(&proj, false, &sim);
    assert!(
        (simulated.text_style(TextTier::Body).size
            - base_theme.text_style(TextTier::Body).size * 1.5)
            .abs()
            < 0.01,
        "150% text scale must scale body typography by 1.5x"
    );
    assert_eq!(
        simulated.colors().primary,
        SystemAccentPreset::Purple.color().unwrap(),
        "system accent simulation must tint primary color"
    );

    // High Contrast simulation preserves HighContrastTheme colors over preview accent.
    let mut hc_sim = sim.clone();
    hc_sim.high_contrast = true;
    let hc_theme = resolve_simulated_theme(&proj, false, &hc_sim);
    assert_eq!(
        hc_theme.colors().primary,
        lumina_ui::theme::HighContrastTheme::new().colors().primary,
        "High Contrast simulation must preserve high-contrast palette over preview accent"
    );

    // Popover renders Text Scale + System Accent controls cleanly and Reset clears both.
    ws.a11y_sim_popover_open.set(true);
    struct ApproxText;
    impl lumina::TextMeasurer for ApproxText {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (
                text.len() as f32 * font_size * 0.55,
                line_height.max(font_size),
            )
        }
    }
    let root = ws.build();
    let mut tree = ViewTree::new(root).expect("workspace tree");
    tree.set_overlay_resolver(Some(Box::new(lumina_ui::StandardResolver::new())));
    tree.compute_layout_with_text(1280.0, 900.0, &mut ApproxText)
        .expect("layout");

    let popover_layer = tree
        .overlays()
        .find(|layer| {
            layer
                .tree
                .find_view_by_key("a11y-sim-popover-text-scale")
                .is_some()
        })
        .expect("a11y popover resolved with text scale picker");
    let popover_key = popover_layer.key.clone();
    let ptree = &popover_layer.tree;

    let scale_id = ptree
        .find_view_by_key("a11y-sim-popover-text-scale")
        .expect("text scale segmented control mounted");
    let accent_id = ptree
        .find_view_by_key("a11y-sim-popover-accent")
        .expect("system accent section mounted");
    let reset_id = ptree
        .find_view_by_key("a11y-sim-popover-reset")
        .expect("reset button mounted");

    let scale_b = ptree.get_bounds(scale_id).unwrap();
    let accent_b = ptree.get_bounds(accent_id).unwrap();
    assert!(scale_b.width > 120.0 && scale_b.height > 16.0);
    assert!(accent_b.width > 120.0 && accent_b.height > 24.0);
    assert!(
        accent_b.y >= scale_b.y + scale_b.height,
        "accent section must sit cleanly below text scale picker: scale={scale_b:?}, accent={accent_b:?}"
    );

    // Click Reset button in popover and confirm both text_scale and system_accent reset.
    let overlay_tree = tree
        .overlay_mut(&popover_key)
        .expect("mutable popover overlay");
    assert!(overlay_tree.dispatch_click(reset_id));
    let cleared = ws.canvas.a11y_simulation.get_untracked();
    assert_eq!(cleared.effective_text_scale(), TextScalePreset::Scale100);
    assert_eq!(cleared.system_accent, SystemAccentPreset::ThemeDefault);
    assert!(!cleared.is_any_active());
}

#[test]
fn new_project_remembers_last_used_theme_and_canvas_size() {
    use crate::description::{AppTheme, AppearanceMode};

    let ws = test_workspace();
    // Modify the current project's theme and screen size so it becomes dirty.
    ws.do_action(|p| {
        p.app_theme = AppTheme::Obsidian;
        p.appearance_mode = AppearanceMode::Single;
        p.dark_app_theme = None;
        p.screens[0].width = 1280.0;
        p.screens[0].height = 800.0;
    });
    // Mark clean on the modified project so new_project() doesn't trigger a native confirm dialog,
    // after recording its template as save/theme-picker would.
    let snap = ws.project.get_untracked();
    ws.record_project_template(&snap, 0);
    ws.file.borrow_mut().mark_clean(&snap);

    assert!(ws.new_project(), "clean workspace creates a new project");
    let created = ws.project.get_untracked();
    assert_eq!(created.app_theme, AppTheme::Obsidian);
    assert_eq!(created.appearance_mode, AppearanceMode::Single);
    assert_eq!(created.screens[0].width, 1280.0);
    assert_eq!(created.screens[0].height, 800.0);

    // Disabling remember_project_template restores factory defaults on New Project.
    ws.settings.borrow_mut().project.remember_project_template = false;
    assert!(ws.new_project());
    let fresh = ws.project.get_untracked();
    assert_eq!(fresh.app_theme, AppTheme::Frosted);
    assert_eq!(fresh.appearance_mode, AppearanceMode::Adaptive);
    assert_eq!(fresh.screens[0].width, 480.0);
    assert_eq!(fresh.screens[0].height, 720.0);
}

#[test]
fn shell_screen_workflow_is_undoable_and_roundtrips_serde() {
    let ws = test_workspace();
    let initial_len = ws.project.get_untracked().screens.len();
    assert!(ws.project.get_untracked().shell_screen().is_none());

    ws.add_shell_screen();
    let proj = ws.project.get_untracked();
    assert_eq!(proj.screens.len(), initial_len + 1);
    let shell = proj.shell_screen().expect("shell screen created");
    assert!(shell.is_shell);
    assert!(shell.has_route_outlet());

    // Serde round-trip preserves is_shell, use_shell, and Widget::RouteOutlet.
    let json = serde_json::to_string(&proj).expect("serialize");
    let parsed: crate::description::Project = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(parsed, proj);

    // Unset and undo restore shell cleanly.
    let shell_idx = proj.shell_screen_index().unwrap();
    ws.unset_shell_screen(shell_idx);
    assert!(ws.project.get_untracked().shell_screen().is_none());
    ws.undo();
    assert_eq!(
        ws.project.get_untracked().shell_screen_index(),
        Some(shell_idx)
    );
}

#[test]
fn canvas_wraps_route_screen_in_dimmed_shell_frame_with_shell_badge() {
    use lumina::ViewTree;

    let project = sample_project();
    let settings = Settings::default();
    let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
    let kbd = KeyboardDirectoryState::new();
    let ws = Workspace::new(project, prefs, kbd, settings);

    // Dashboard (index 0) uses App Shell — canvas wraps it inside shell-frame-outlet
    // and labels the artboard header with the shell badge while keeping Dashboard editable.
    // Offset pan so the floating artboard header (top: -26) sits inside the clipped viewport.
    ws.active_screen.set(0);
    ws.canvas.pan_x.set(80.0);
    ws.canvas.pan_y.set(80.0);
    let view = lumina::View::new()
        .style(lumina::Style::new().width(1280.0).height(800.0).column())
        .child(ws.canvas.build_active());
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    assert!(
        tree.find_view_by_key("shell-frame-outlet").is_some(),
        "wrapped screen should mount inside shell-frame-outlet"
    );
    assert!(
        tree.find_view_by_key("artboard-shell-badge-0").is_some(),
        "artboard header should show Shell badge"
    );
    let dash_root_key = format!(
        "canvas-node-{}",
        ws.project.get_untracked().screens[0].root.id.0
    );
    assert!(
        tree.find_view_by_key(&dash_root_key).is_some(),
        "Dashboard's own interactive root node must remain mounted and selectable"
    );

    // Clicking the Shell badge in the artboard header jumps straight to editing App Shell
    // and clears any active widget selection.
    ws.canvas.selection.set(std::collections::HashSet::from([ws
        .project
        .get_untracked()
        .screens[0]
        .root
        .id
        .0
        .clone()]));
    let badge_id = tree
        .find_view_by_key("artboard-shell-badge-0")
        .expect("shell badge");
    let badge_b = tree.get_bounds(badge_id).expect("shell badge bounds");
    let mut ctx = lumina::InteractionContext::new();
    let ev = lumina::PointerEvent::new(
        badge_b.x + badge_b.width * 0.5,
        badge_b.y + badge_b.height * 0.5,
    );
    tree.handle_pointer_event(&mut ctx, ev, lumina::PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, ev, lumina::PointerEventKind::Up);
    assert_eq!(
        ws.active_screen.get_untracked(),
        4,
        "clicking Shell badge should jump to App Shell screen"
    );
    assert!(
        ws.canvas.selection.get_untracked().is_empty(),
        "jumping to shell screen should clear previous screen selection"
    );

    // App Shell itself (index 4) edits directly without double-wrapping.
    let shell_view = ws.canvas.build_active();
    let shell_tree = ViewTree::new(shell_view).expect("shell canvas tree");
    assert!(shell_tree.find_view_by_key("shell-frame-outlet").is_none());
    assert!(
        shell_tree
            .find_view_by_key("artboard-shell-badge-0")
            .is_none()
    );

    // Clicking the `C` responsive badge on Desktop Sidebar in Layers selects the
    // node, switches the Inspector scope to Compact, and expands Responsive Layout.
    let sidebar_id = ws.project.get_untracked().screens[4].root.children[0]
        .id
        .0
        .clone();
    let layers_view = lumina::View::new()
        .style(lumina::Style::new().width(280.0).height(600.0))
        .child(ws.tree_panel.build());
    let mut layers_tree = ViewTree::new(layers_view).expect("layers tree");
    layers_tree.compute_layout(280.0, 600.0).expect("layout");
    let resp_badge_id = layers_tree
        .find_view_by_key(&format!("layer-resp-badge-{sidebar_id}"))
        .expect("Desktop Sidebar C badge in Layers");
    let rb = layers_tree
        .get_bounds(resp_badge_id)
        .expect("C badge bounds");
    let mut lctx = lumina::InteractionContext::new();
    let click = lumina::PointerEvent::new(rb.x + rb.width * 0.5, rb.y + rb.height * 0.5);
    layers_tree.handle_pointer_event(&mut lctx, click, lumina::PointerEventKind::Down);
    layers_tree.handle_pointer_event(&mut lctx, click, lumina::PointerEventKind::Up);

    assert!(ws.canvas.selection.get_untracked().contains(&sidebar_id));
    assert_eq!(
        ws.inspector.active_breakpoint_scope.get_untracked(),
        Some(crate::description::ResponsiveSizeClass::Compact)
    );
    let insp_tree = ViewTree::new(ws.inspector.build()).expect("inspector tree");
    assert!(
        insp_tree.find_view_by_key("inspector-bp-vis-2").is_some(),
        "Responsive Layout should auto-expand so the Compact visibility control is immediately visible"
    );
}

#[test]
fn taskflow_status_bar_ember_and_solstice_render_in_live_preview() {
    use lumina::ViewTree;
    use lumina_ui::theme::{AquaTheme, EmberTheme, ObsidianTheme, SolsticeTheme, Theme as _};

    use crate::theme_editor::ThemePole;

    let ws = test_workspace();
    let artboard_bg = |ws: &Workspace| -> lumina::Color {
        let tree = ViewTree::new(ws.preview.build()).expect("preview tree");
        let id = tree
            .find_view_by_key("preview-artboard")
            .expect("preview-artboard");
        tree.get_style(id).expect("artboard style").background
    };

    // Taskflow starts Adaptive (Frosted / Obsidian) on the Light pole.
    // Picking Ember in the status bar must populate the Dark slot, switch to
    // the Dark pole, and render Ember (not Obsidian) in Live Preview.
    ws.select_status_bar_theme(AppTheme::Ember.index(), false);
    {
        let proj = ws.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::Frosted);
        assert_eq!(proj.dark_app_theme, Some(AppTheme::Ember));
        assert_eq!(ws.theme_view.active_pole.get_untracked(), ThemePole::Dark);
        assert_eq!(ws.app_theme.get_untracked(), Some(AppTheme::Ember.index()));
    }
    ws.toggle_preview();
    assert!(ws.preview.is_dark_mode());
    assert_eq!(
        artboard_bg(&ws),
        EmberTheme::new().colors().background,
        "Live Preview must render Ember rather than falling back to Obsidian"
    );
    assert_ne!(artboard_bg(&ws), ObsidianTheme::new().colors().background);
    ws.toggle_preview();

    // Switching to Solstice updates the Dark slot and renders Solstice in Live Preview.
    ws.select_status_bar_theme(AppTheme::Solstice.index(), false);
    assert_eq!(
        ws.project.get_untracked().dark_app_theme,
        Some(AppTheme::Solstice)
    );
    assert_eq!(
        ws.app_theme.get_untracked(),
        Some(AppTheme::Solstice.index())
    );
    ws.toggle_preview();
    assert!(ws.preview.is_dark_mode());
    assert_eq!(
        artboard_bg(&ws),
        SolsticeTheme::new().colors().background,
        "Live Preview must render Solstice rather than falling back to Obsidian"
    );
    ws.toggle_preview();

    // Undo while on the Dark pole restores Ember and keeps the status-bar picker synced.
    ws.undo();
    assert_eq!(
        ws.project.get_untracked().dark_app_theme,
        Some(AppTheme::Ember)
    );
    assert_eq!(ws.app_theme.get_untracked(), Some(AppTheme::Ember.index()));

    // Picking a light theme switches back to the Light pole without clobbering the Dark slot.
    ws.select_status_bar_theme(AppTheme::Aqua.index(), false);
    {
        let proj = ws.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::Aqua);
        assert_eq!(proj.dark_app_theme, Some(AppTheme::Ember));
        assert_eq!(ws.theme_view.active_pole.get_untracked(), ThemePole::Light);
        assert_eq!(ws.app_theme.get_untracked(), Some(AppTheme::Aqua.index()));
    }
    ws.toggle_preview();
    assert!(!ws.preview.is_dark_mode());
    assert_eq!(artboard_bg(&ws), AquaTheme::new().colors().background);
}

#[test]
fn selecting_builtin_theme_in_adaptive_mode_pairs_family_companion() {
    let ws = test_workspace();

    // Taskflow starts Adaptive (Frosted / Obsidian — the Frosted family default pair).
    // Picking Glass Light must pair Glass Dark automatically rather than leaving
    // the dark slot stuck on Obsidian.
    ws.select_status_bar_theme(AppTheme::GlassLight.index(), false);
    {
        let proj = ws.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::GlassLight);
        assert_eq!(proj.dark_app_theme, Some(AppTheme::GlassDark));
    }

    // Switching directly to Win11 Light from Glass Light / Glass Dark also
    // advances the default companion to Win11 Dark.
    ws.select_status_bar_theme(AppTheme::Win11Light.index(), false);
    {
        let proj = ws.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::Win11Light);
        assert_eq!(proj.dark_app_theme, Some(AppTheme::Win11Dark));
    }

    // Selecting Glass Dark while on a default pair advances the light slot to Glass Light.
    ws.select_status_bar_theme(AppTheme::GlassDark.index(), false);
    {
        let proj = ws.project.get_untracked();
        assert_eq!(proj.app_theme, AppTheme::GlassLight);
        assert_eq!(proj.dark_app_theme, Some(AppTheme::GlassDark));
    }

    // Choosing a non-companion dark theme (Ember) establishes an explicit
    // cross-family pair that subsequent light picks preserve.
    ws.select_status_bar_theme(AppTheme::Ember.index(), false);
    assert_eq!(ws.project.get_untracked().app_theme, AppTheme::GlassLight);
    assert_eq!(
        ws.project.get_untracked().dark_app_theme,
        Some(AppTheme::Ember)
    );
    ws.select_status_bar_theme(AppTheme::Aqua.index(), false);
    assert_eq!(ws.project.get_untracked().app_theme, AppTheme::Aqua);
    assert_eq!(
        ws.project.get_untracked().dark_app_theme,
        Some(AppTheme::Ember)
    );
}

#[test]
fn screens_panel_add_screen_and_overlay_buttons_share_row() {
    use lumina::ViewTree;

    let ws = test_workspace();
    let root = ws.build();
    let mut tree = ViewTree::new(root).expect("workspace tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let screen_id = tree
        .find_view_by_key("add-screen-btn")
        .expect("+ Screen button present");
    let overlay_id = tree
        .find_view_by_key("add-overlay-screen-btn")
        .expect("+ Overlay button present");
    let sb = tree.get_bounds(screen_id).expect("add-screen-btn bounds");
    let ob = tree
        .get_bounds(overlay_id)
        .expect("add-overlay-screen-btn bounds");

    assert!(
        sb.width >= 40.0 && ob.width >= 40.0,
        "both buttons must have visible width: screen={sb:?}, overlay={ob:?}"
    );
    assert!(
        ob.x >= sb.x + sb.width,
        "+ Overlay must sit to the right of + Screen without overlap: screen={sb:?}, overlay={ob:?}"
    );
    assert!(
        ob.x + ob.width <= 260.0,
        "+ Overlay must stay inside the left sidebar bounds: overlay={ob:?}"
    );
}

#[test]
fn canvas_zoom_patches_only_zoom_readout_without_rebuilding_status_bar_or_root() {
    use lumina::{Effect, ViewTree};
    use std::cell::{Cell, RefCell};

    let ws = test_workspace();
    let root_runs = Rc::new(Cell::new(0usize));
    let latest_root = Rc::new(RefCell::new(None));
    let _root_effect = Effect::new({
        let ws = ws.clone();
        let root_runs = root_runs.clone();
        let latest_root = latest_root.clone();
        move || {
            root_runs.set(root_runs.get() + 1);
            *latest_root.borrow_mut() = Some(ws.build());
        }
    });
    assert_eq!(root_runs.get(), 1);

    let root = latest_root.borrow_mut().take().expect("initial root");
    let mut tree = ViewTree::new(root).expect("workspace tree");
    lumina_ui::sync_components(&tree);
    tree.compute_layout(1280.0, 800.0).expect("layout");
    ws.canvas.sync_selection_overlay(&mut tree);
    let rev_before = ws.canvas.layout_bounds_revision.get_untracked();
    assert!(rev_before >= 1);
    // Drain the one-time initial `layout_bounds_revision` (`0 -> 1`) status-bar
    // update so the workspace is in steady state before zooming.
    let _ = lumina_ui::process_partial_updates(&mut tree, |k, e| {
        panic!("unexpected initial settle patch failure for {k}: {e}");
    });

    // Mutate canvas zoom and pan: must patch only the 2 zoom-tracking leaves
    // (`"sb_zoom_readout"` and `"canvas_grid"`), never waking `"status_bar"`
    // (`evaluate_live()`), `"canvas"`, or the root `ws.build()` Effect, and
    // must keep `layout_bounds_revision` constant even after those partial
    // patches bump `tree.rebuild_counter()`.
    ws.canvas.zoom.set(1.37);
    ws.canvas.pan_x.set(-48.7);
    assert_eq!(
        root_runs.get(),
        1,
        "zoom must not wake root workspace build"
    );

    let patched = lumina_ui::process_partial_updates(&mut tree, |k, e| {
        panic!("unexpected patch failure for {k}: {e}");
    });
    assert_eq!(
        patched, 2,
        "zoom change must patch only sb_zoom_readout and canvas_grid (got {patched} patched components)"
    );

    tree.compute_layout(1280.0, 800.0)
        .expect("post-zoom layout");
    ws.canvas.sync_selection_overlay(&mut tree);
    assert_eq!(
        ws.canvas.layout_bounds_revision.get_untracked(),
        rev_before,
        "partial zoom patches must not bust DesignBoundsSyncKey or bump layout_bounds_revision"
    );
    let post_sync_patched = lumina_ui::process_partial_updates(&mut tree, |k, e| {
        panic!("unexpected post-sync patch failure for {k}: {e}");
    });
    assert_eq!(
        post_sync_patched, 0,
        "sync_selection_overlay during zoom must not wake status_bar or lint_panel"
    );

    let mut zoom_label = None;
    tree.for_each_view(|v| {
        if v.get_key() == Some("sb_zoom_readout") {
            zoom_label = v.a11y().label.clone();
        }
    });
    assert_eq!(
        zoom_label.as_deref(),
        Some("Zoom 137% — click to fit"),
        "zoom readout label must reflect updated zoom percentage"
    );
}

#[test]
fn switch_mode_patches_workspace_mode_body_without_root_rebuild_and_preserves_layout() {
    use lumina::{Effect, ViewTree};
    use std::cell::{Cell, RefCell};

    let ws = test_workspace();
    let root_runs = Rc::new(Cell::new(0usize));
    let latest_root = Rc::new(RefCell::new(None));
    let _root_effect = Effect::new({
        let ws = ws.clone();
        let root_runs = root_runs.clone();
        let latest_root = latest_root.clone();
        move || {
            root_runs.set(root_runs.get() + 1);
            *latest_root.borrow_mut() = Some(ws.build());
        }
    });
    assert_eq!(root_runs.get(), 1);

    let root = latest_root.borrow_mut().take().expect("initial root");
    let mut tree = ViewTree::new(root).expect("workspace tree");
    lumina_ui::sync_components(&tree);
    tree.compute_layout(1400.0, 900.0).expect("initial layout");

    let transitions: &[(WorkspaceMode, &str)] = &[
        (WorkspaceMode::Theme, "theme_view"),
        (WorkspaceMode::Flow, "flow_view"),
        (WorkspaceMode::Materials, "materials_view"),
        (WorkspaceMode::Distribute, "distribute_view"),
        (WorkspaceMode::Screens, "canvas"),
    ];

    for &(target_mode, expected_inner_key) in transitions {
        ws.switch_mode(target_mode);
        assert_eq!(
            root_runs.get(),
            1,
            "switching to {target_mode:?} must not re-run the root Workspace::build Effect"
        );

        let patched = lumina_ui::process_partial_updates(&mut tree, |k, e| {
            panic!("patch_subtree failed for {k} on switch to {target_mode:?}: {e}");
        });
        assert!(
            patched >= 1,
            "switching to {target_mode:?} must patch workspace_mode_body cleanly"
        );

        tree.compute_layout(1400.0, 900.0)
            .expect("post-switch layout");

        let body_id = tree
            .find_view_by_key("workspace_mode_body")
            .expect("workspace_mode_body present");
        let body_bounds = tree
            .get_bounds(body_id)
            .expect("workspace_mode_body bounds");
        assert!(
            body_bounds.width >= 1300.0 && body_bounds.height >= 700.0,
            "workspace_mode_body collapsed in {target_mode:?}: {body_bounds:?}"
        );

        let inner_id = tree
            .find_view_by_key(expected_inner_key)
            .unwrap_or_else(|| {
                panic!("{expected_inner_key} key must stay intact in {target_mode:?}")
            });
        let inner_bounds = tree.get_bounds(inner_id).expect("inner mode view bounds");
        assert!(
            inner_bounds.width >= 400.0 && inner_bounds.height >= 500.0,
            "{expected_inner_key} collapsed in {target_mode:?}: {inner_bounds:?}"
        );
    }
}

#[test]
fn reusable_components_workspace_layout_and_project_integration() {
    use crate::description::{
        ButtonVariant, ComponentDef, ComponentEventDef, ComponentPropDef, ComponentPropValue,
        EventAction, MaterialDef, MaterialRef, Screen, ScreenPresentation, Widget, WidgetNode,
    };
    use lumina::ViewTree;
    use std::collections::{BTreeMap, HashSet};

    let ws = test_workspace();

    // Build a screen containing a Panel -> [Label, Button], then convert it into a component.
    let mut panel = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("StatCard")
        .with_child(WidgetNode::new(Widget::Label {
            text: "Metric".into(),
        }))
        .with_child(WidgetNode::new(Widget::Button {
            text: "Inspect".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        }));
    let panel_id = panel.id.0.clone();
    panel.style.width = Some(crate::description::Dimension::Px(240.0));
    ws.project.update(|p| {
        p.screens[0].root.children.push(panel);
    });
    ws.canvas.selection.set(HashSet::from([panel_id.clone()]));

    // 1. Create component from selection replaces node with a ComponentInstance.
    ws.canvas.create_component_from_selection();
    let comp_id = ws
        .project
        .get_untracked()
        .components
        .first()
        .expect("component must be created")
        .id
        .clone();
    assert_eq!(ws.project.get_untracked().components.len(), 1);
    assert_eq!(
        ws.project
            .get_untracked()
            .component_instance_count(&comp_id),
        1
    );

    // 2. Switch left sidebar top tab to Components & render full workspace layout (instance selected).
    ws.left_top_tab.set(LeftTopTab::Components);
    let mut tree = ViewTree::new(ws.build()).expect("workspace tree with instance selected");
    tree.compute_layout(1440.0, 900.0)
        .expect("workspace layout with instance selected");

    let mut comp_list_bounds = None;
    let mut saw_instance_edit_btn = false;
    tree.for_each_view(|v| {
        if v.a11y().label.as_deref() == Some("Component list") {
            comp_list_bounds = tree.get_bounds(v.id());
        }
        if v.text_content().is_some_and(|t| t.text == "Edit Master") {
            saw_instance_edit_btn = true;
        }
    });
    let clb = comp_list_bounds.expect("Component list must render in left sidebar");
    assert!(
        clb.width > 80.0 && clb.height > 20.0,
        "Component list must have non-zero bounds: {clb:?}"
    );
    assert!(
        saw_instance_edit_btn,
        "Component Instance Inspector must show Edit Master action"
    );

    // 3. Enter master editing mode and verify component-edit banner + master Inspector layout.
    ws.canvas.edit_component(comp_id.clone());
    let mut master_tree = ViewTree::new(ws.build()).expect("workspace tree in master edit mode");
    master_tree
        .compute_layout(1440.0, 900.0)
        .expect("workspace layout in master edit mode");

    let mut saw_banner_back = false;
    let mut saw_master_header = false;
    master_tree.for_each_view(|v| {
        if let Some(tc) = v.text_content() {
            if tc.text.starts_with("Back to ") {
                saw_banner_back = true;
            }
            if tc.text == "Component Master" {
                saw_master_header = true;
            }
        }
    });
    assert!(
        saw_banner_back,
        "Canvas component-edit banner must render Back button"
    );
    assert!(
        saw_master_header,
        "Component master Inspector must render Component Master header when nothing is selected"
    );

    // 4. Exit master edit mode & detach instance, then undo.
    ws.canvas.exit_component_edit();
    assert!(ws.active_component.get_untracked().is_none());
    let inst_id = ws.project.get_untracked().screens[0].root.children[0]
        .id
        .0
        .clone();
    ws.canvas.selection.set(HashSet::from([inst_id]));
    ws.canvas.detach_selected_instances();
    assert_eq!(
        ws.project
            .get_untracked()
            .component_instance_count(&comp_id),
        0
    );

    // 5. Project-wide integration: Focus Map, A11y Audit, Design Lint, Flow edges, Materials & Tokens.
    let mut modal_hdr = ComponentDef::new("Modal Header");
    modal_hdr.props = vec![ComponentPropDef::string("title", "Confirm")];
    modal_hdr.events = vec![ComponentEventDef::new("on_help")];
    let mut close_btn = WidgetNode::new(Widget::Button {
        text: "Close".into(),
        variant: ButtonVariant::Secondary,
        icon: None,
    });
    close_btn
        .events
        .insert("on_click".into(), EventAction::DismissOverlay);
    let mut nav_btn = WidgetNode::new(Widget::Button {
        text: "Settings".into(),
        variant: ButtonVariant::Ghost,
        icon: None,
    });
    nav_btn
        .events
        .insert("on_click".into(), EventAction::navigate_to("Settings"));
    let mut hdr_root = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
        .with_child(
            WidgetNode::new(Widget::Label {
                text: "Confirm".into(),
            })
            .with_binding("text", "props.title"),
        )
        .with_child(close_btn)
        .with_child(nav_btn);
    hdr_root.style.material = Some(MaterialRef::Named("GlassCard".into()));
    modal_hdr.root = hdr_root;
    let hdr_id = modal_hdr.id.clone();

    let mut proj = Project::new("Integration");
    proj.materials
        .insert("GlassCard".into(), MaterialDef::default());
    proj.components.push(modal_hdr);

    let mut modal_screen = Screen::new("Confirm Modal");
    modal_screen.presentation = ScreenPresentation::modal();
    modal_screen.dismiss_on_backdrop = Some(false);
    modal_screen.root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(
        WidgetNode::new(Widget::ComponentInstance {
            component_id: hdr_id,
            overrides: BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Delete Item".into()),
            )]),
        }),
    );
    let settings = Screen::new("Settings");
    proj.screens.push(modal_screen);
    proj.screens.push(settings);

    // Focus map discovers both buttons inside the ComponentInstance on Confirm Modal.
    let focus_map = crate::focus_overlay::analyze_screen_focus(
        &proj,
        &proj.screens[1],
        crate::description::ResponsiveSizeClass::Expanded,
        &BTreeMap::new(),
    );
    assert!(
        focus_map.stops.len() >= 2,
        "FocusMap must discover interactive controls inside ComponentInstance, got {:?}",
        focus_map.stops
    );

    // Overlay dismiss check recognizes DismissOverlay inside the reusable Modal Header component.
    assert!(
        proj.overlay_screens_without_dismiss().is_empty(),
        "DismissOverlay inside a reusable component must satisfy overlay dismiss check"
    );

    // Flow nav_edges discovers fixed NavigateTo inside the instantiated component.
    let edges = proj.nav_edges();
    assert!(
        edges
            .iter()
            .any(|e| e.source_screen_idx == 1 && e.target_screen_name == "Settings"),
        "nav_edges must include NavigateTo inside instantiated component, got {edges:?}"
    );

    // Material rename updates component master too.
    assert!(crate::materials::rename_material(
        &mut proj,
        "GlassCard",
        "FrostedCard"
    ));
    assert_eq!(
        proj.components[0].root.style.material,
        Some(MaterialRef::Named("FrostedCard".into()))
    );
}

#[test]
fn p0_5_dismiss_active_modal_covers_all_modals_and_reverts_prefs() {
    let ws = test_workspace();
    // Welcome modal starts visible by default on startup; clear it cleanly first.
    assert!(ws.welcome.visible.get_untracked());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.has_open_modal());

    // 1. Export dialog
    ws.export_dialog.visible.set(true);
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.export_dialog.visible.get_untracked());
    assert!(!ws.has_open_modal());

    // 2. Accessibility report dialog
    ws.a11y_report_dialog.visible.set(true);
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.a11y_report_dialog.visible.get_untracked());

    // 3. Preferences dialog: must run cancel() and revert live preview edits.
    let initial_accent = ws.prefs.live().accent_color.get_untracked();
    ws.prefs.snapshot();
    ws.prefs.visible.set(true);
    ws.prefs.live().accent_color.set(Some(lumina::Color::RED));
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.prefs.visible.get_untracked());
    assert_eq!(ws.prefs.live().accent_color.get_untracked(), initial_accent);

    // 4. Keyboard directory: non-empty search clears first, second dismisses.
    ws.keyboard_directory.visible.set(true);
    ws.keyboard_directory.search.set("undo");
    assert!(ws.dismiss_active_modal());
    assert!(ws.keyboard_directory.visible.get_untracked());
    assert_eq!(ws.keyboard_directory.search.get_untracked(), "");
    assert!(ws.dismiss_active_modal());
    assert!(!ws.keyboard_directory.visible.get_untracked());

    // 5. Recovery dialog: disarms pending_discard first, then closes and falls
    // back to Welcome when startup-linked.
    ws.recovery_dialog.open_with(Vec::new(), true);
    ws.recovery_dialog
        .pending_discard
        .set(Some(crate::recovery_dialog::PendingDiscard::All));
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(ws.recovery_dialog.visible.get_untracked());
    assert_eq!(ws.recovery_dialog.pending_discard.get_untracked(), None);
    assert!(ws.dismiss_active_modal());
    assert!(!ws.recovery_dialog.visible.get_untracked());
    assert!(ws.welcome.visible.get_untracked());

    // 6. Welcome modal
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.welcome.visible.get_untracked());

    // 7. Localization dialog
    ws.i18n_dialog.visible.set(true);
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.i18n_dialog.visible.get_untracked());

    // 8. Asset relink modal
    ws.asset_sidebar.relink_visible.set(true);
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.asset_sidebar.relink_visible.get_untracked());

    // 9. Inspector delete-state confirmation modal
    ws.inspector.delete_state_modal_visible.set(true);
    assert!(ws.has_open_modal());
    assert!(ws.dismiss_active_modal());
    assert!(!ws.inspector.delete_state_modal_visible.get_untracked());

    // 10. Desktop-only modals (Version History & Live Connect dialog)
    #[cfg(not(target_arch = "wasm32"))]
    {
        ws.version_history.visible.set(true);
        assert!(ws.has_open_modal());
        assert!(ws.dismiss_active_modal());
        assert!(!ws.version_history.visible.get_untracked());

        ws.live_connect.dialog_open.set(true);
        assert!(ws.has_open_modal());
        assert!(ws.dismiss_active_modal());
        assert!(!ws.live_connect.dialog_open.get_untracked());
    }

    assert!(!ws.has_open_modal());
    assert!(!ws.dismiss_active_modal());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn p0_5_unsaved_version_history_uses_non_blocking_info_toast() {
    use lumina::ViewTree;

    let ws = test_workspace();
    ws.welcome.visible.set(false);
    assert!(ws.file.borrow().path.is_none());

    ws.show_version_history();
    assert!(!ws.version_history.visible.get_untracked());

    let mut tree = ViewTree::new(ws.build()).expect("workspace tree");
    tree.set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
    let mut ctx = lumina::InteractionContext::new();
    struct FixedMeasurer;
    impl lumina::TextMeasurer for FixedMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (text.len() as f32 * font_size * 0.6, line_height)
        }
    }
    let mut measurer = FixedMeasurer;
    ctx.layout_frame(&mut tree, 1280.0, 800.0, 0.016, &mut measurer)
        .expect("layout frame");

    let has_toast = tree.overlays().any(|ov| {
        ov.tree.generate_positioned_text(None).iter().any(|t| {
            t.text
                .contains("Save the project first to start a version history.")
        })
    });
    assert!(
        has_toast,
        "unsaved version history request should emit an in-app toast instead of blocking"
    );
}

#[test]
fn p0_6_search_escape_clears_query_before_closing_and_paints_above_shell_badge() {
    use lumina::ViewTree;

    let ws = test_workspace();
    ws.welcome.visible.set(false);
    ws.add_shell_screen();
    // Switch back to screen 0 (normal screen) so the canvas renders its "Shell: App Shell" badge.
    ws.active_screen.set(0);
    ws.open_search();
    ws.search_query.set("Button");
    ws.search_selected_idx.set(2);

    // First Escape clears a non-empty search query while keeping the palette open.
    ws.handle_search_escape();
    assert_eq!(ws.search_query.get_untracked(), "");
    assert_eq!(ws.search_selected_idx.get_untracked(), 0);
    assert!(ws.search_visible.get_untracked());

    // Verify search palette renders strictly above canvas artboard badges ("Shell: ...").
    let mut tree = ViewTree::new(ws.build()).expect("workspace tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");
    let texts = tree.generate_positioned_text(None);
    let shell_badge_z = texts
        .iter()
        .find(|t| t.text.starts_with("Shell:"))
        .map(|t| t.z_index)
        .expect("Shell artboard badge should be present in rendered canvas");
    let palette_prompt_z = texts
        .iter()
        .find(|t| t.text.contains("Start typing to search widgets"))
        .map(|t| t.z_index)
        .expect("search palette prompt should be rendered");
    assert!(
        palette_prompt_z > shell_badge_z,
        "search palette ({palette_prompt_z}) must paint strictly above artboard Shell badge ({shell_badge_z})"
    );

    // Second Escape closes the search palette.
    ws.handle_search_escape();
    assert!(!ws.search_visible.get_untracked());
}

#[test]
fn shard_a_p2_4_narrow_1024x680_workspace_chrome_has_non_collapsed_bounds() {
    use lumina::ViewTree;

    let ws = test_workspace();
    ws.welcome.visible.set(false);
    ws.do_action(|p| {
        p.metadata.name = "A Very Long Customer Workspace Project Name That Truncates".to_string();
    });
    ws.cycle_color_vision();
    ws.left_top_tab.set(super::LeftTopTab::Components);

    let (w, h) = (1024.0, 680.0);
    let mut tree = ViewTree::new(ws.build()).expect("workspace view");
    tree.compute_layout(w, h).expect("layout at 1024x680");

    for key in [
        "tb-preview",
        "tb-a11y-sim-btn",
        "sb-theme-select-tip",
        "sb-a11y-sim-tip",
        "sb-lint-tip",
        "sb-appearance-tip",
        "palette",
    ] {
        let id = tree
            .find_view_by_key(key)
            .unwrap_or_else(|| panic!("missing workspace key `{key}` at 1024x680"));
        let b = tree.get_bounds(id).expect("bounds");
        assert!(
            b.width > 1.0 && b.height > 1.0,
            "`{key}` collapsed at 1024x680: {b:?}"
        );
        assert!(
            b.x >= -0.5 && b.x + b.width <= w + 0.5,
            "`{key}` overflowed 1024px window width: {b:?}"
        );
    }
}

#[test]
fn p0_11_delete_screen_and_component_emit_undo_toast_with_shortcut() {
    use crate::description::{Widget, WidgetNode};
    use lumina::ViewTree;
    use std::collections::HashSet;

    let ws = test_workspace();
    ws.welcome.visible.set(false);
    ws.add_screen();

    let undo_sc = ws
        .keyboard_directory
        .actions
        .shortcut(crate::keybindings::EDIT_UNDO)
        .expect("EDIT_UNDO shortcut should be bound")
        .display();

    let overlay_contains = |ws: &Workspace, needle: &str| -> bool {
        let mut tree = ViewTree::new(ws.build()).expect("workspace tree");
        tree.set_overlay_resolver(Some(Box::new(lumina_ui::overlay::StandardResolver::new())));
        let mut ctx = lumina::InteractionContext::new();
        struct FixedMeasurer;
        impl lumina::TextMeasurer for FixedMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (text.len() as f32 * font_size * 0.6, line_height)
            }
        }
        let mut measurer = FixedMeasurer;
        ctx.layout_frame(&mut tree, 1280.0, 800.0, 0.016, &mut measurer)
            .expect("layout frame");
        tree.overlays().any(|ov| {
            ov.tree
                .generate_positioned_text(None)
                .iter()
                .any(|t| t.text.contains(needle))
        })
    };

    let deleted_screen_name = ws.project.get_untracked().screens[1].name.clone();
    ws.delete_screen(1);
    assert!(
        overlay_contains(&ws, &deleted_screen_name),
        "screen delete toast must mention deleted screen name `{deleted_screen_name}`"
    );
    assert!(
        overlay_contains(&ws, &undo_sc),
        "screen delete toast must include live undo shortcut `{undo_sc}`"
    );

    ws.toasts.dismiss_all();

    let card = WidgetNode::new(Widget::Panel { glass: None }).with_name("ToastTestCard");
    let card_id = card.id.0.clone();
    ws.project.update(|p| {
        p.screens[0].root.children.push(card);
    });
    ws.canvas.selection.set(HashSet::from([card_id]));
    ws.canvas.create_component_from_selection();
    let comp_id = ws
        .project
        .get_untracked()
        .components
        .first()
        .expect("component created")
        .id
        .clone();

    ws.delete_component(&comp_id, false);
    assert!(
        overlay_contains(&ws, "ToastTestCard"),
        "component delete toast must mention deleted component name"
    );
    assert!(
        overlay_contains(&ws, &undo_sc),
        "component delete toast must include live undo shortcut `{undo_sc}`"
    );
}

#[test]
fn command_palette_toggle_two_step_escape_and_executes_screens_templates_widgets_and_actions() {
    let ws = test_workspace();
    assert!(!ws.command_palette_visible.get_untracked());

    // Toggle open and confirm modal gating tracks it.
    ws.toggle_command_palette();
    assert!(ws.command_palette_visible.get_untracked());
    assert!(ws.has_open_modal());

    // Two-step Escape clears non-empty query first, then closes on second Escape.
    ws.command_palette_state.query().set("alert");
    ws.handle_command_palette_escape();
    assert!(ws.command_palette_visible.get_untracked());
    assert!(ws.command_palette_state.query().get_untracked().is_empty());
    ws.handle_command_palette_escape();
    assert!(!ws.command_palette_visible.get_untracked());

    // Build command palette view while open and verify it mounts cleanly.
    ws.toggle_command_palette();
    let palette_view = ws.build_command_palette();
    let mut tree = lumina::ViewTree::new(palette_view).expect("command palette tree");
    tree.compute_layout(1280.0, 800.0).expect("palette layout");
    assert!(tree.find_view_by_key("command-palette-closed").is_none());
    ws.toggle_command_palette();

    // Load starter template cleanly before making unsaved edits.
    ws.execute_command_palette_id("template:dashboard");
    assert_eq!(
        ws.project.get_untracked().metadata.name,
        "Analytics Dashboard"
    );

    // Execute screen switch, widget insertion, and workspace mode action via palette IDs.
    ws.add_screen();
    assert_eq!(ws.active_screen.get_untracked(), 1);
    ws.execute_command_palette_id("screen:0");
    assert_eq!(ws.active_screen.get_untracked(), 0);

    let before_count = ws.project.get_untracked().screens[0].root.children.len();
    ws.execute_command_palette_id("insert:Alert");
    let after_children = &ws.project.get_untracked().screens[0].root.children;
    assert_eq!(after_children.len(), before_count + 1);
    assert!(matches!(
        after_children.last().map(|n| &n.widget),
        Some(Widget::Alert { .. })
    ));

    ws.execute_command_palette_id(crate::keybindings::WORKSPACE_FLOW.0);
    assert_eq!(ws.mode.get_untracked(), WorkspaceMode::Flow);
}
