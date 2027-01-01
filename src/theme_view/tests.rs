use lumina::{Color, Role};
use lumina_ui::BUILTIN_THEME_NAMES;
use lumina_ui::theme::Theme;

use super::helpers::concentric_item_radius;
use super::*;

fn test_state() -> ThemeViewState {
    let project = Signal::new(Project::new("ThemeTest"));
    let active_screen = Signal::new(0);
    let app_theme_idx = Signal::new(Some(AppTheme::Frosted.index()));
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let settings = Settings::default();
    let live = LiveAppearance::from_settings(&settings);
    let shared = Rc::new(RefCell::new(settings));
    let rev = Signal::new(0);
    ThemeViewState::new(
        project,
        active_screen,
        app_theme_idx,
        undo,
        toasts,
        live,
        shared,
        rev,
    )
}

#[test]
fn theme_view_layout_has_non_collapsed_three_panes_and_drawer() {
    let st = test_state();
    st.show_source_drawer.set(true);

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let ws_id = tree
        .find_view_by_key("theme-workspace")
        .expect("theme workspace");
    let ws = tree.get_bounds(ws_id).expect("ws bounds");
    assert!(ws.width >= 1200.0);
    assert!(ws.height >= 700.0);

    let left = tree
        .get_bounds(tree.find_view_by_key("theme-left-pane").expect("left pane"))
        .expect("left bounds");
    let stage = tree
        .get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
        .expect("stage bounds");
    let right = tree
        .get_bounds(
            tree.find_view_by_key("theme-right-pane")
                .expect("right pane"),
        )
        .expect("right bounds");
    let drawer = tree
        .get_bounds(
            tree.find_view_by_key("theme-source-drawer")
                .expect("source drawer"),
        )
        .expect("drawer bounds");

    assert!(left.width >= 190.0, "left width: {}", left.width);
    assert!(stage.width >= 360.0, "stage width: {}", stage.width);
    assert!(right.width >= 280.0, "right width: {}", right.width);
    assert!(drawer.height >= 150.0, "drawer height: {}", drawer.height);
    // Non-overlapping horizontal panes
    assert!(left.x + left.width <= stage.x + 2.0);
    assert!(stage.x + stage.width <= right.x + 2.0);
}

#[test]
fn editing_dna_auto_forks_builtin_and_syncs_picker_and_undo() {
    let st = test_state();
    st.set_appearance_mode(AppearanceMode::Single);
    st.select_builtin("obsidian");
    assert_eq!(st.project.get_untracked().app_theme, AppTheme::Obsidian);
    assert_eq!(
        st.app_theme_idx.get_untracked(),
        Some(AppTheme::Obsidian.index())
    );

    // Editing accent auto-forks into AppTheme::Custom with base = "obsidian".
    st.edit_doc(|doc, res| {
        doc.ensure_seed(res).accent = Color::hex(0xF1CF88);
    });
    let proj = st.project.get_untracked();
    assert_eq!(proj.app_theme, AppTheme::Custom);
    assert_eq!(
        st.app_theme_idx.get_untracked(),
        Some(AppTheme::Custom.index())
    );
    let ct = proj.custom_theme.as_ref().expect("custom theme populated");
    assert!(ct.source.contains("base = \"obsidian\""));
    assert!(ct.source.contains("#F1CF88"));
    assert!(st.undo.borrow().undo_depth() >= 2);
}

#[test]
fn adaptive_select_builtin_routes_by_polarity_and_pairs_family() {
    let st = test_state();
    // Starts Adaptive (Frosted / Obsidian) on Light pole.
    // Picking Glass Dark switches to Dark pole and pairs Glass Light / Glass Dark.
    st.select_builtin("glass_dark");
    assert_eq!(st.active_pole.get_untracked(), ThemePole::Dark);
    let proj = st.project.get_untracked();
    assert_eq!(proj.app_theme, AppTheme::GlassLight);
    assert_eq!(proj.dark_app_theme, Some(AppTheme::GlassDark));

    // Picking Win11 Light while on Dark pole switches to Light pole and pairs Win11.
    st.select_builtin("win11_light");
    assert_eq!(st.active_pole.get_untracked(), ThemePole::Light);
    let proj = st.project.get_untracked();
    assert_eq!(proj.app_theme, AppTheme::Win11Light);
    assert_eq!(proj.dark_app_theme, Some(AppTheme::Win11Dark));
}

#[test]
fn tokens_tab_and_current_screen_mode_layout_cleanly() {
    let st = test_state();
    st.right_tab.set(1);
    st.stage_mode.set(ThemeStageMode::CurrentScreen);
    st.contrast_expanded.set(true);

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let right = tree
        .get_bounds(
            tree.find_view_by_key("theme-right-pane")
                .expect("right pane"),
        )
        .expect("right bounds");
    assert!(right.width >= 280.0);
    assert!(right.height >= 700.0);
}

#[test]
fn split_diff_widgets_tab_provenance_and_chrome_preview_layout_and_sync() {
    let st = test_state();
    st.stage_mode.set(ThemeStageMode::SplitDiff);
    st.diff_target.set(DiffTarget::InvertedPolarity);
    st.right_tab.set(2);
    st.selected_widget.set(WidgetSection::Panel);
    st.inspected_target
        .set(Some((ThemeColorRole::Primary, WidgetSection::Button)));

    // Enable transient live builder chrome preview and verify revert.
    st.toggle_chrome_preview();
    assert!(st.preview_on_builder.get_untracked());
    assert!(
        st.live_appearance
            .preview_chrome_theme
            .get_untracked()
            .is_some()
    );

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let ref_pane = tree
        .get_bounds(tree.find_view_by_key("theme-diff-ref").expect("diff ref"))
        .expect("ref bounds");
    let act_pane = tree
        .get_bounds(
            tree.find_view_by_key("theme-diff-active")
                .expect("diff active"),
        )
        .expect("active bounds");
    let prov = tree
        .get_bounds(
            tree.find_view_by_key("theme-provenance-banner")
                .expect("provenance banner"),
        )
        .expect("prov bounds");
    let banner = tree
        .get_bounds(
            tree.find_view_by_key("theme-chrome-preview-banner")
                .expect("chrome preview banner"),
        )
        .expect("banner bounds");

    assert!(
        ref_pane.width >= 160.0,
        "ref pane width: {}",
        ref_pane.width
    );
    assert!(
        act_pane.width >= 160.0,
        "active pane width: {}",
        act_pane.width
    );
    assert!(prov.height >= 24.0, "provenance height: {}", prov.height);
    assert!(banner.height >= 24.0, "banner height: {}", banner.height);

    st.stop_chrome_preview();
    assert!(!st.preview_on_builder.get_untracked());
    assert!(
        st.live_appearance
            .preview_chrome_theme
            .get_untracked()
            .is_none()
    );
}

#[test]
fn paired_light_dark_poles_edit_independently_and_switch_to_single_cleanly() {
    let st = test_state();
    // Start in Single mode to test Single → Adaptive pairing cleanly.
    st.set_appearance_mode(AppearanceMode::Single);
    // Fork Light theme with indigo accent.
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x4F46E5));
    });
    assert!(!st.project.get_untracked().is_adaptive());

    // Enable Follow OS (synthesizes Dark companion) and edit Dark pole independently.
    st.set_appearance_mode(AppearanceMode::Adaptive);
    assert!(st.project.get_untracked().is_adaptive());
    st.active_pole.set(ThemePole::Dark);
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Primary, Color::hex(0xF1CF88));
    });

    let proj = st.project.get_untracked();
    let (light_doc, _, is_adaptive) = ThemeDocument::from_project_pole(&proj, ThemePole::Light);
    let (dark_doc, _, _) = ThemeDocument::from_project_pole(&proj, ThemePole::Dark);
    assert!(is_adaptive);
    assert_eq!(
        format_color_hex(light_doc.resolve().expect("light").colors.primary),
        "#4F46E5"
    );
    assert_eq!(
        format_color_hex(dark_doc.resolve().expect("dark").colors.primary),
        "#F1CF88"
    );

    // PairedPole split diff + open_contrast_audit layout cleanly.
    st.stage_mode.set(ThemeStageMode::SplitDiff);
    st.diff_target.set(DiffTarget::PairedPole);
    st.open_contrast_audit();
    assert!(st.contrast_expanded.get_untracked());

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    // Switching to Single while on Dark locks app to Dark-only non-destructively.
    st.set_appearance_mode(AppearanceMode::Single);
    let locked_dark = st.project.get_untracked();
    assert!(!locked_dark.is_adaptive());
    assert_eq!(locked_dark.active_color_scheme(), lumina::ColorScheme::Dark);
    assert_eq!(st.active_pole.get_untracked(), ThemePole::Light);

    // Switching back to Follow OS restores both poles without losing edits.
    st.set_appearance_mode(AppearanceMode::Adaptive);
    let restored = st.project.get_untracked();
    assert!(restored.is_adaptive());
    let (r_light, _, _) = ThemeDocument::from_project_pole(&restored, ThemePole::Light);
    let (r_dark, _, _) = ThemeDocument::from_project_pole(&restored, ThemePole::Dark);
    assert_eq!(
        format_color_hex(r_light.resolve().expect("light").colors.primary),
        "#4F46E5"
    );
    assert_eq!(
        format_color_hex(r_dark.resolve().expect("dark").colors.primary),
        "#F1CF88"
    );
}

#[test]
fn dark_first_custom_theme_synthesizes_light_companion_when_enabling_follow_os() {
    let st = test_state();
    st.set_appearance_mode(AppearanceMode::Single);
    st.select_builtin("obsidian");
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Primary, Color::hex(0x38BDF8));
    });
    assert_eq!(
        st.project.get_untracked().active_color_scheme(),
        lumina::ColorScheme::Dark
    );

    st.set_appearance_mode(AppearanceMode::Adaptive);
    let proj = st.project.get_untracked();
    assert!(proj.is_adaptive());
    assert_eq!(st.active_pole.get_untracked(), ThemePole::Dark);
    assert_eq!(
        proj.color_scheme_for_preview(false),
        lumina::ColorScheme::Light
    );
    assert_eq!(
        proj.color_scheme_for_preview(true),
        lumina::ColorScheme::Dark
    );
}

#[test]
fn specimen_and_split_diff_scroll_views_measure_and_scroll_on_wheel() {
    use lumina::InteractionContext;
    use lumina::api::events::ScrollEvent;

    let st = test_state();
    st.show_source_drawer.set(true);

    // 1. Default Specimen stage in a realistic 1280x600 window.
    let root = View::new()
        .style(Style::new().size(1280.0, 600.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 600.0).expect("layout");
    lumina_ui::scroll_registry::drive_bounds(&tree);

    let stage_state = st.stage_scroll.scroll_signal().get_untracked();
    assert!(
        stage_state.viewport_height() > 100.0,
        "specimen viewport_height should be measured, got {}",
        stage_state.viewport_height()
    );
    assert!(
        stage_state.content_height() > stage_state.viewport_height(),
        "specimen content ({}) should overflow viewport ({})",
        stage_state.content_height(),
        stage_state.viewport_height()
    );

    let (_, stage_rect) = tree
        .view_by_key("theme-stage-scroll-viewport")
        .expect("theme-stage-scroll-viewport must exist in tree");
    let cx = stage_rect.x + stage_rect.width * 0.5;
    let cy = stage_rect.y + stage_rect.height * 0.5;
    let mut ctx = InteractionContext::new();
    let consumed = tree.handle_scroll_event(&mut ctx, ScrollEvent::new(cx, cy, 0.0, -2.0));
    assert!(consumed, "wheel event over specimen must be consumed");
    assert!(
        st.stage_scroll.offset() > 0.0,
        "specimen scroll offset should advance on wheel, got {}",
        st.stage_scroll.offset()
    );

    // Left, right, and source drawer scroll views also measure non-zero viewports.
    assert!(
        st.left_scroll
            .scroll_signal()
            .get_untracked()
            .viewport_height()
            > 100.0,
        "left_scroll viewport_height should be measured"
    );
    assert!(
        st.right_scroll
            .scroll_signal()
            .get_untracked()
            .viewport_height()
            > 100.0,
        "right_scroll viewport_height should be measured"
    );
    assert!(
        st.source_scroll
            .scroll_signal()
            .get_untracked()
            .viewport_height()
            > 50.0,
        "source_scroll viewport_height should be measured"
    );

    // 2. Split Diff (Curtain default): single shared scroll view measures & scrolls.
    st.show_source_drawer.set(false);
    st.set_stage_mode(ThemeStageMode::SplitDiff);
    let curtain_root = View::new()
        .style(Style::new().size(1280.0, 600.0).column())
        .child(st.build());
    let mut curtain_tree = lumina::ViewTree::new(curtain_root).expect("curtain tree");
    curtain_tree
        .compute_layout(1280.0, 600.0)
        .expect("curtain layout");
    lumina_ui::scroll_registry::drive_bounds(&curtain_tree);

    let curtain_state = st.diff_curtain_scroll.scroll_signal().get_untracked();
    assert!(
        curtain_state.viewport_height() > 100.0
            && curtain_state.content_height() > curtain_state.viewport_height(),
        "curtain scroll should measure overflow: viewport={}, content={}",
        curtain_state.viewport_height(),
        curtain_state.content_height()
    );
    let (_, curtain_rect) = curtain_tree
        .view_by_key("theme-diff-curtain-scroll-viewport")
        .expect("theme-diff-curtain-scroll-viewport must exist");
    let mut cctx = InteractionContext::new();
    let curtain_hit = curtain_tree.handle_scroll_event(
        &mut cctx,
        ScrollEvent::new(
            curtain_rect.x + curtain_rect.width * 0.75,
            curtain_rect.y + curtain_rect.height * 0.5,
            0.0,
            -2.0,
        ),
    );
    assert!(curtain_hit, "curtain wheel event must be consumed");
    assert!(
        st.diff_curtain_scroll.offset() > 0.0,
        "curtain scroll offset must advance"
    );

    // 3. Split Diff (Side-by-Side): both panes measure, scroll, and sync together.
    st.diff_layout.set(SplitDiffLayout::SideBySide);
    let diff_root = View::new()
        .style(Style::new().size(1280.0, 600.0).column())
        .child(st.build());
    let mut diff_tree = lumina::ViewTree::new(diff_root).expect("diff tree");
    diff_tree
        .compute_layout(1280.0, 600.0)
        .expect("diff layout");
    lumina_ui::scroll_registry::drive_bounds(&diff_tree);

    for (name, ctrl) in [
        ("diff_left", &st.diff_left_scroll),
        ("diff_right", &st.diff_right_scroll),
    ] {
        let s = ctrl.scroll_signal().get_untracked();
        assert!(
            s.viewport_height() > 100.0 && s.content_height() > s.viewport_height(),
            "{name} should measure overflow: viewport={}, content={}",
            s.viewport_height(),
            s.content_height()
        );
    }

    let (_, left_rect) = diff_tree
        .view_by_key("theme-diff-left-scroll-viewport")
        .expect("theme-diff-left-scroll-viewport must exist in diff tree");
    let mut dctx = InteractionContext::new();
    let hit = diff_tree.handle_scroll_event(
        &mut dctx,
        ScrollEvent::new(
            left_rect.x + left_rect.width * 0.5,
            left_rect.y + left_rect.height * 0.5,
            0.0,
            -2.0,
        ),
    );
    assert!(hit, "diff_left wheel event must be consumed");
    assert!(
        st.diff_left_scroll.offset() > 0.0,
        "diff_left scroll offset must advance"
    );
    assert!(
        (st.diff_right_scroll.offset() - st.diff_left_scroll.offset()).abs() < 1.0,
        "scrolling diff_left must sync diff_right (left={}, right={})",
        st.diff_left_scroll.offset(),
        st.diff_right_scroll.offset()
    );
}

#[test]
fn collapsible_sidebars_and_split_diff_auto_collapse() {
    let st = test_state();
    assert!(st.show_left_pane.get_untracked());
    assert!(st.show_right_pane.get_untracked());

    // Entering Split Diff auto-collapses the left sidebar while keeping the
    // right inspector open, giving the stage much more horizontal room.
    st.set_stage_mode(ThemeStageMode::SplitDiff);
    assert!(!st.show_left_pane.get_untracked());
    assert!(st.show_right_pane.get_untracked());

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");
    let left_slot_key = format!("__split_first_px_{:?}", st.left_width.id());
    let (left_slot_id, left_slot) = tree.view_by_key(&left_slot_key).expect("left split slot");
    assert_eq!(
        left_slot.width, 0.0,
        "left pane slot should collapse to 0px when hidden, got {}",
        left_slot.width
    );
    assert!(
        tree.get_style(left_slot_id).expect("left slot style").inert,
        "collapsed left pane slot should be inert"
    );
    let stage = tree
        .get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
        .expect("stage bounds");
    assert!(
        stage.width >= 840.0,
        "stage should reclaim left sidebar width in Split Diff, got {}",
        stage.width
    );

    // Leaving Split Diff restores the left sidebar automatically.
    st.set_stage_mode(ThemeStageMode::Specimen);
    assert!(st.show_left_pane.get_untracked());

    // Re-entering Split Diff and manually reopening the left sidebar clears
    // auto-restore so explicit user overrides stick.
    st.set_stage_mode(ThemeStageMode::SplitDiff);
    assert!(!st.show_left_pane.get_untracked());
    st.toggle_left_pane();
    assert!(st.show_left_pane.get_untracked());
    st.set_stage_mode(ThemeStageMode::Specimen);
    assert!(st.show_left_pane.get_untracked());

    // Collapsing both sidebars gives the stage full window width.
    st.toggle_left_pane();
    st.toggle_right_pane();
    assert!(!st.show_left_pane.get_untracked());
    assert!(!st.show_right_pane.get_untracked());

    let full_root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut full_tree = lumina::ViewTree::new(full_root).expect("full tree");
    full_tree.compute_layout(1280.0, 800.0).expect("layout");
    let full_stage = full_tree
        .get_bounds(
            full_tree
                .find_view_by_key("theme-stage-area")
                .expect("full stage"),
        )
        .expect("full stage bounds");
    assert!(
        (full_stage.width - 1280.0).abs() < 1.0,
        "with both sidebars hidden, stage should fill 1280px, got {}",
        full_stage.width
    );

    // open_contrast_audit re-opens the right pane so the audit is visible.
    st.open_contrast_audit();
    assert!(st.show_right_pane.get_untracked());
    assert!(st.contrast_expanded.get_untracked());
}

#[test]
fn curtain_diff_renders_full_width_and_clips_by_ratio() {
    let st = test_state();
    st.set_stage_mode(ThemeStageMode::SplitDiff);
    st.curtain_ratio.set(0.35);

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("curtain tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let active = tree
        .get_bounds(
            tree.find_view_by_key("theme-diff-active")
                .expect("diff active"),
        )
        .expect("active bounds");
    let ref_clip = tree
        .get_bounds(tree.find_view_by_key("theme-diff-ref").expect("diff ref"))
        .expect("ref clip bounds");
    let ref_content = tree
        .get_bounds(
            tree.find_view_by_key("theme-diff-ref-content")
                .expect("diff ref content"),
        )
        .expect("ref content bounds");
    let handle = tree
        .get_bounds(
            tree.find_view_by_key("theme-diff-curtain-handle")
                .expect("curtain handle"),
        )
        .expect("handle bounds");

    assert!(
        (ref_clip.width - active.width * 0.35).abs() < 2.0,
        "ref clip ({}) should be 35% of active ({})",
        ref_clip.width,
        active.width
    );
    assert!(
        (ref_content.width - active.width).abs() < 2.0,
        "inner ref specimen ({}) must stay full width ({}), never squashed",
        ref_content.width,
        active.width
    );
    assert!(
        handle.width >= 12.0 && handle.height > 200.0,
        "curtain handle should span viewport height: {handle:?}"
    );
    let handle_center_x = handle.x + handle.width * 0.5;
    let clip_edge_x = ref_clip.x + ref_clip.width;
    assert!(
        (handle_center_x - clip_edge_x).abs() < 1.0,
        "curtain handle center ({handle_center_x}) must align with clip edge ({clip_edge_x})"
    );
}

#[test]
fn source_drawer_is_resizable_and_maximizable() {
    let st = test_state();
    st.show_source_drawer.set(true);

    // Default ratio (0.68): drawer occupies bottom ~32% of stage body.
    let measure_drawer = |state: &ThemeViewState| -> (f32, bool) {
        let root = View::new()
            .style(Style::new().size(1280.0, 700.0).column())
            .child(state.build());
        let mut tree = lumina::ViewTree::new(root).expect("tree");
        tree.compute_layout(1280.0, 700.0).expect("layout");
        let has_split = tree.find_view_by_key("theme-source-split").is_some();
        let drawer = tree
            .get_bounds(
                tree.find_view_by_key("theme-source-drawer")
                    .expect("source drawer"),
            )
            .expect("drawer bounds");
        (drawer.height, has_split)
    };

    let (default_h, has_split) = measure_drawer(&st);
    assert!(
        has_split,
        "unmaximized source drawer must use vertical split_view"
    );
    assert!(default_h >= 110.0, "default drawer height: {default_h}");

    // Dragging the vertical split ratio upward grows the drawer height.
    st.source_drawer_ratio.set(0.40);
    let (taller_h, _) = measure_drawer(&st);
    assert!(
        taller_h > default_h + 100.0,
        "resizing split ratio should grow drawer: default={default_h}, taller={taller_h}"
    );

    // Maximizing fills the stage body and removes the split divider.
    st.source_drawer_maximized.set(true);
    let (max_h, max_has_split) = measure_drawer(&st);
    assert!(
        !max_has_split,
        "maximized source drawer should replace split"
    );
    assert!(
        max_h > taller_h + 100.0,
        "maximized drawer should fill stage height: taller={taller_h}, max={max_h}"
    );
}

#[test]
fn dark_mode_toggle_moves_knob_independently_of_auto_harmonize_toggle() {
    use lumina::InteractionContext;

    fn find_switch<'a>(view: &'a View, a11y_label: &str) -> Option<&'a View> {
        let a11y = view.a11y();
        if a11y.role == Role::Switch && a11y.label.as_deref() == Some(a11y_label) {
            return Some(view);
        }
        view.child_views()
            .iter()
            .find_map(|c| find_switch(c, a11y_label))
    }

    let st = test_state();
    st.set_appearance_mode(AppearanceMode::Single);
    let mut ctx = InteractionContext::new();
    lumina_ui::run_post_build(&mut ctx);
    lumina_ui::reset_build_ids();

    let initial_view = st.build();
    let dark_sw = find_switch(&initial_view, "Dark surface").expect("Dark surface switch");
    let harm_sw = find_switch(&initial_view, "Auto-harmonize semantics")
        .expect("Auto-harmonize semantics switch");
    let dark_knob_key = dark_sw.child_views()[0].child_views()[0]
        .get_key()
        .expect("dark knob key")
        .to_string();
    let harm_knob_key = harm_sw.child_views()[0].child_views()[0]
        .get_key()
        .expect("harm knob key")
        .to_string();
    assert_ne!(
        dark_knob_key, harm_knob_key,
        "sibling inspector toggles must not collide on knob key"
    );

    let initial_dark = st.controls.bool("is_dark", false).get_untracked();
    let initial_harm = st.controls.bool("auto_harmonize", false).get_untracked();
    lumina_ui::run_post_build(&mut ctx);
    assert_eq!(
        ctx.is_selected(&dark_knob_key),
        initial_dark,
        "initial dark knob position must match polarity"
    );
    assert_eq!(
        ctx.is_selected(&harm_knob_key),
        initial_harm,
        "initial auto-harmonize knob position must match signal"
    );

    // Click the Dark surface switch and rebuild.
    let dark_id = dark_sw.id();
    let mut tree = lumina::ViewTree::new(initial_view).expect("tree");
    tree.dispatch_click(dark_id);
    assert_eq!(
        st.controls.bool("is_dark", false).get_untracked(),
        !initial_dark,
        "clicking Dark surface flips signal"
    );

    lumina_ui::reset_build_ids();
    let rebuilt = st.build();
    let rebuilt_dark_sw = find_switch(&rebuilt, "Dark surface").expect("Dark surface switch");
    let rebuilt_dark_knob_key = rebuilt_dark_sw.child_views()[0].child_views()[0]
        .get_key()
        .expect("rebuilt dark knob key");
    assert_eq!(
        rebuilt_dark_knob_key, dark_knob_key,
        "dark knob key stays stable across rebuilds so it springs smoothly"
    );

    lumina_ui::run_post_build(&mut ctx);
    assert_eq!(
        ctx.is_selected(&dark_knob_key),
        !initial_dark,
        "dark knob selected state must flip after click"
    );
    assert_eq!(
        ctx.is_selected(&harm_knob_key),
        initial_harm,
        "auto-harmonize knob must remain unaffected"
    );
}

#[test]
fn specimen_list_and_menu_items_clear_rounded_container_borders() {
    for &slug in BUILTIN_THEME_NAMES {
        let cfg = ThemeConfig::from_builtin(slug).expect("builtin base");
        let theme = cfg.to_theme();

        let sidebar_pad = theme.list().highlight_inset.max(6.0);
        let sidebar_r = concentric_item_radius(
            theme.panel().corner_radius,
            1.0,
            sidebar_pad,
            theme.list().item_radius,
        );
        let sidebar_inner = (theme.panel().corner_radius - 1.0).max(0.0);
        assert!(
            sidebar_pad + sidebar_r + 1e-4 >= sidebar_inner,
            "{slug}: sidebar item (pad={sidebar_pad}, r={sidebar_r}) clips inner border (r={sidebar_inner})"
        );

        let menu_bw = theme.menu().border_width.max(1.0);
        let menu_pad = theme.menu().padding.max(4.0);
        let menu_r = concentric_item_radius(
            theme.menu().corner_radius,
            menu_bw,
            menu_pad,
            theme.menu().item_radius,
        );
        let menu_inner = (theme.menu().corner_radius - menu_bw).max(0.0);
        assert!(
            menu_pad + menu_r + 1e-4 >= menu_inner,
            "{slug}: menu item (pad={menu_pad}, r={menu_r}) clips inner border (r={menu_inner})"
        );
    }

    // Obsidian/Frosted rounded cards give the selected sidebar row a concentric pill radius.
    let obsidian = ThemeConfig::from_builtin("obsidian")
        .expect("obsidian")
        .to_theme();
    let obs_r = concentric_item_radius(
        obsidian.panel().corner_radius,
        1.0,
        obsidian.list().highlight_inset.max(6.0),
        obsidian.list().item_radius,
    );
    assert!(
        obs_r >= 4.0,
        "obsidian sidebar item radius should be rounded, got {obs_r}"
    );

    // Sharp Solstice stays sharp because its outer corner radius is already smaller than the inset.
    let solstice = ThemeConfig::from_builtin("solstice")
        .expect("solstice")
        .to_theme();
    let sol_r = concentric_item_radius(
        solstice.panel().corner_radius,
        1.0,
        solstice.list().highlight_inset.max(6.0),
        solstice.list().item_radius,
    );
    assert_eq!(
        sol_r, 0.0,
        "solstice sharp sidebar stays square inside its inset"
    );
}

#[test]
fn hover_highlighting_tokens_causes_zero_specimen_reflow() {
    let st = test_state();
    let layout_specimen = |role: Option<ThemeColorRole>| -> ((f32, f32), usize) {
        st.highlighted_role.set(role);
        lumina_ui::reset_build_ids();
        let root = View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build());
        let mut tree = lumina::ViewTree::new(root).expect("view tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");
        let content_size = tree
            .content_size_by_key("theme-stage-scroll-viewport")
            .expect("specimen content size");
        let outline_count = tree
            .generate_quads()
            .into_iter()
            .filter(|q| {
                q.style.is_outline_only() && (q.style.outline_width_val() - 2.0).abs() < 0.01
            })
            .count();
        (content_size, outline_count)
    };

    let (baseline_size, baseline_outlines) = layout_specimen(None);
    for role in [
        ThemeColorRole::Primary,
        ThemeColorRole::Surface,
        ThemeColorRole::Text,
        ThemeColorRole::Border,
    ] {
        let (hl_size, hl_outlines) = layout_specimen(Some(role));
        assert!(
            (hl_size.0 - baseline_size.0).abs() < 1e-3
                && (hl_size.1 - baseline_size.1).abs() < 1e-3,
            "highlighting {role:?} reflowed specimen: baseline={baseline_size:?}, highlighted={hl_size:?}"
        );
        assert!(
            hl_outlines > baseline_outlines,
            "highlighting {role:?} should emit outline highlight quads"
        );
    }
}

#[test]
fn contrast_dropdown_animates_height_open_and_closed() {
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

    let st = test_state();
    let build_root = || {
        lumina_ui::reset_build_ids();
        View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build())
    };

    let mut ctx = InteractionContext::new();
    let mut tree = lumina::ViewTree::new(build_root()).expect("tree");
    let dt = 1.0 / 60.0;
    ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
        .expect("initial layout");
    assert_eq!(
        tree.view_by_key("theme-contrast-body")
            .expect("contrast body")
            .1
            .height,
        0.0
    );

    // Open: first frame is mid-flight, then settles to full height > 100px.
    st.contrast_expanded.set(true);
    tree.set_root(build_root()).expect("open root");
    ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
        .expect("open frame 1");
    assert!(tree.has_animating_sizes(), "opening must animate height");
    let mid_open = tree
        .view_by_key("theme-contrast-body")
        .expect("contrast body")
        .1
        .height;

    for _ in 0..300 {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("open step");
        if !tree.has_animating_sizes() {
            break;
        }
    }
    let full_h = tree
        .view_by_key("theme-contrast-body")
        .expect("contrast body")
        .1
        .height;
    assert!(
        full_h > 100.0,
        "settled expanded height should be > 100px, got {full_h}"
    );
    assert!(
        mid_open > 0.0 && mid_open < full_h,
        "first open frame height ({mid_open}) should be strictly between 0 and {full_h}"
    );

    // Close: animates smoothly back down to 0px.
    st.contrast_expanded.set(false);
    tree.set_root(build_root()).expect("close root");
    ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
        .expect("close frame 1");
    assert!(tree.has_animating_sizes(), "closing must animate height");
    let mid_close = tree
        .view_by_key("theme-contrast-body")
        .expect("contrast body")
        .1
        .height;
    assert!(
        mid_close > 0.0 && mid_close < full_h,
        "first close frame height ({mid_close}) should be strictly between 0 and {full_h}"
    );

    for _ in 0..300 {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("close step");
        if !tree.has_animating_sizes() {
            break;
        }
    }
    assert_eq!(
        tree.view_by_key("theme-contrast-body")
            .expect("contrast body")
            .1
            .height,
        0.0
    );
}

#[test]
fn collapsing_and_expanding_sidebars_animates_specimen_canvas_reciprocally() {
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

    let st = test_state();
    let build_root = || {
        lumina_ui::reset_build_ids();
        View::new()
            .style(Style::new().size(1280.0, 800.0).column())
            .child(st.build())
    };

    let mut ctx = InteractionContext::new();
    let mut tree = lumina::ViewTree::new(build_root()).expect("tree");
    let dt = 1.0 / 60.0;
    ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
        .expect("initial");

    let stage_bounds = |tree: &lumina::ViewTree| {
        tree.get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
            .expect("stage bounds")
    };
    let right_bounds = |tree: &lumina::ViewTree| {
        tree.get_bounds(tree.find_view_by_key("theme-right-pane").expect("right"))
            .expect("right bounds")
    };
    let left_bounds = |tree: &lumina::ViewTree| {
        tree.get_bounds(tree.find_view_by_key("theme-left-pane").expect("left"))
            .expect("left bounds")
    };

    let open_stage = stage_bounds(&tree);
    let open_right = right_bounds(&tree);
    let open_left = left_bounds(&tree);

    // 1. Collapse left "Theme" sidebar: specimen canvas slides left and
    // widens monotonically while right inspector stays stationary.
    st.toggle_left_pane();
    tree.set_root(build_root()).expect("collapse left");
    let mut left_exit_w = Vec::new();
    let mut left_exit_x = Vec::new();
    loop {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("left exit step");
        let s = stage_bounds(&tree);
        let r = right_bounds(&tree);
        assert!(
            (r.x - open_right.x).abs() <= 1.0 && (r.width - open_right.width).abs() <= 1.0,
            "right inspector must stay steady during left collapse: {r:?} vs {open_right:?}"
        );
        left_exit_w.push(s.width);
        left_exit_x.push(s.x);
        if !tree.has_animating_sizes() {
            break;
        }
        assert!(left_exit_w.len() < 300, "left collapse never settled");
    }
    let closed_left_stage = stage_bounds(&tree);
    assert!(
        left_exit_w.len() > 5,
        "left collapse must animate over frames"
    );
    assert_eq!(closed_left_stage.x, 0.0);
    assert!(
        left_exit_w.windows(2).all(|w| w[1] >= w[0]),
        "specimen canvas must widen monotonically on left collapse: {left_exit_w:?}"
    );
    assert!(
        left_exit_x.windows(2).all(|x| x[1] <= x[0]),
        "specimen canvas x must move left monotonically on collapse: {left_exit_x:?}"
    );

    // 2. Re-open left sidebar: enter trajectory must mirror exit.
    st.toggle_left_pane();
    tree.set_root(build_root()).expect("expand left");
    let mut left_enter_w = Vec::new();
    let mut left_enter_x = Vec::new();
    loop {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("left enter step");
        let s = stage_bounds(&tree);
        let r = right_bounds(&tree);
        assert!(
            (r.x - open_right.x).abs() <= 1.0 && (r.width - open_right.width).abs() <= 1.0,
            "right inspector must stay steady during left expand: {r:?} vs {open_right:?}"
        );
        left_enter_w.push(s.width);
        left_enter_x.push(s.x);
        if !tree.has_animating_sizes() {
            break;
        }
        assert!(left_enter_w.len() < 300, "left expand never settled");
    }
    assert_eq!(
        left_exit_w.len(),
        left_enter_w.len(),
        "left collapse ({}) and expand ({}) must take the same frame count",
        left_exit_w.len(),
        left_enter_w.len()
    );
    let lw_sum = open_stage.width + closed_left_stage.width;
    let lx_sum = open_stage.x + closed_left_stage.x;
    for (i, ((ew, nw), (ex, nx))) in left_exit_w
        .iter()
        .zip(left_enter_w.iter())
        .zip(left_exit_x.iter().zip(left_enter_x.iter()))
        .enumerate()
    {
        assert!(
            ((ew + nw) - lw_sum).abs() <= 2.0,
            "frame {i}: specimen width not reciprocal: exit={ew}, enter={nw}, sum={lw_sum}"
        );
        assert!(
            ((ex + nx) - lx_sum).abs() <= 2.0,
            "frame {i}: specimen x not reciprocal: exit={ex}, enter={nx}, sum={lx_sum}"
        );
    }

    // 3. Collapse and re-open right sidebar: reciprocal rightward expansion,
    // left sidebar stays stationary.
    st.toggle_right_pane();
    tree.set_root(build_root()).expect("collapse right");
    let mut right_exit_w = Vec::new();
    loop {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("right exit step");
        let s = stage_bounds(&tree);
        let l = left_bounds(&tree);
        assert!(
            (l.x - open_left.x).abs() <= 1.0 && (l.width - open_left.width).abs() <= 1.0,
            "left sidebar must stay steady during right collapse: {l:?} vs {open_left:?}"
        );
        assert!((s.x - open_stage.x).abs() <= 1.0);
        right_exit_w.push(s.width);
        if !tree.has_animating_sizes() {
            break;
        }
        assert!(right_exit_w.len() < 300, "right collapse never settled");
    }
    let closed_right_w = *right_exit_w.last().unwrap();
    assert!(right_exit_w.len() > 5);
    assert!(right_exit_w.windows(2).all(|w| w[1] >= w[0]));

    st.toggle_right_pane();
    tree.set_root(build_root()).expect("expand right");
    let mut right_enter_w = Vec::new();
    loop {
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("right enter step");
        let s = stage_bounds(&tree);
        let l = left_bounds(&tree);
        assert!((l.x - open_left.x).abs() <= 1.0 && (l.width - open_left.width).abs() <= 1.0);
        assert!((s.x - open_stage.x).abs() <= 1.0);
        right_enter_w.push(s.width);
        if !tree.has_animating_sizes() {
            break;
        }
        assert!(right_enter_w.len() < 300, "right expand never settled");
    }
    assert_eq!(right_exit_w.len(), right_enter_w.len());
    let rw_sum = open_stage.width + closed_right_w;
    for (i, (ew, nw)) in right_exit_w.iter().zip(right_enter_w.iter()).enumerate() {
        assert!(
            ((ew + nw) - rw_sum).abs() <= 2.0,
            "frame {i}: right toggle specimen width not reciprocal: exit={ew}, enter={nw}, sum={rw_sum}"
        );
    }
}

#[test]
fn theme_context_menu_registers_overlay_and_handles_tokens_bases_and_palette() {
    let st = test_state();
    st.edit_doc(|d, _| {
        d.set_palette_entry("brand_gold", Color::srgb(0.9, 0.7, 0.2));
        d.set_color_palette_ref(ThemeColorRole::Primary, "brand_gold");
    });

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let has_ctx = tree
        .query_user_data::<OverlayRegistration>()
        .into_iter()
        .any(|(_, key, reg, _)| {
            key == Some("theme-workspace") && matches!(reg, OverlayRegistration::ContextMenu(_))
        });
    assert!(
        has_ctx,
        "theme-workspace must register a ContextMenu overlay"
    );

    // RoleToken, BuiltinBase, and PaletteEntry menus all build cleanly.
    for target in [
        ThemeCtxTarget::RoleToken(ThemeColorRole::Primary),
        ThemeCtxTarget::BuiltinBase("obsidian".to_string()),
        ThemeCtxTarget::PaletteEntry("brand_gold".to_string()),
    ] {
        st.ctx_target.set(Some(target));
        let menu_view = st.build_context_menu_content();
        let mut menu_tree = lumina::ViewTree::new(menu_view).expect("menu tree");
        menu_tree.compute_layout(400.0, 400.0).expect("layout");
    }

    // Split diff shortcut targets any built-in slug directly.
    st.compare_in_split_diff("nord");
    assert_eq!(st.stage_mode.get_untracked(), ThemeStageMode::SplitDiff);
    assert_eq!(
        st.diff_target.get_untracked(),
        DiffTarget::Builtin("nord".to_string())
    );

    // Pole slot assignment updates dark slot explicitly and switches pole.
    st.set_appearance_mode(AppearanceMode::Adaptive);
    st.select_builtin_for_pole("obsidian", ThemePole::Dark);
    assert_eq!(st.active_pole.get_untracked(), ThemePole::Dark);
    assert_eq!(
        st.project.get_untracked().dark_app_theme,
        Some(AppTheme::Obsidian)
    );
}

#[test]
fn high_contrast_modes_custom_editing_aaa_audit_preview_and_layout() {
    use crate::a11y_audit::{AccessibilitySimulation, resolve_simulated_theme};
    use crate::description::HighContrastMode;
    use crate::design_lint::{LintFix, LintRuleId, LintTarget, evaluate_project};
    use crate::theme_editor::{ContrastAudit, ThemeLayer};
    use lumina::Color;

    let st = test_state();
    // Default new project uses Built-in WCAG AAA high contrast.
    assert_eq!(
        st.project.get_untracked().high_contrast_mode,
        HighContrastMode::BuiltIn
    );
    assert_eq!(st.active_layer.get_untracked(), ThemeLayer::Standard);

    // Switching to Custom initializes a paired WCAG AAA high-contrast theme
    // and activates the HighContrast editing layer without touching primary app_theme.
    st.set_high_contrast_mode(HighContrastMode::Custom);
    let proj = st.project.get_untracked();
    assert_eq!(proj.high_contrast_mode, HighContrastMode::Custom);
    assert_eq!(proj.app_theme, AppTheme::Frosted);
    assert_eq!(st.active_layer.get_untracked(), ThemeLayer::HighContrast);
    let hc = proj
        .high_contrast_theme
        .as_ref()
        .expect("custom HC initialized");
    assert!(
        hc.dark_source.is_some(),
        "adaptive project seeds both HC poles"
    );

    // Both initial HC poles pass 8/8 WCAG AAA checks.
    for pole in [ThemePole::Light, ThemePole::Dark] {
        let (doc, is_custom, _) =
            ThemeDocument::from_project_slot(&proj, pole, ThemeLayer::HighContrast);
        assert!(is_custom);
        let cfg = doc.resolve().expect("HC resolves");
        let audit = ContrastAudit::evaluate_high_contrast(&cfg);
        assert!(
            audit.all_pass(),
            "starter HC {pole:?} should pass 8/8 AAA checks: {:?}",
            audit.checks
        );
    }

    // Editing Light HC primary color updates only high_contrast_theme (not app_theme/custom_theme).
    let hc_light_accent = Color::hex(0x003399);
    st.active_pole.set(ThemePole::Light);
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Primary, hc_light_accent);
    });
    let after_light = st.project.get_untracked();
    assert_eq!(after_light.app_theme, AppTheme::Frosted);
    assert!(after_light.custom_theme.is_none());

    // Editing Dark HC primary color independently preserves Light HC.
    let hc_dark_accent = Color::hex(0xFFEE44);
    st.active_pole.set(ThemePole::Dark);
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Primary, hc_dark_accent);
    });
    let after_both = st.project.get_untracked();

    // Preview simulation honors Custom HC per pole.
    let sim = AccessibilitySimulation {
        high_contrast: true,
        ..Default::default()
    };
    let sim_light = resolve_simulated_theme(&after_both, false, &sim);
    let sim_dark = resolve_simulated_theme(&after_both, true, &sim);
    assert_eq!(
        format_color_hex(sim_light.colors().primary),
        format_color_hex(hc_light_accent)
    );
    assert_eq!(
        format_color_hex(sim_dark.colors().primary),
        format_color_hex(hc_dark_accent)
    );

    // Deliberately drop Light HC text contrast to ~5:1 (passes AA, fails AAA) -> Design Lint flags & fixes it.
    st.active_pole.set(ThemePole::Light);
    st.edit_doc(|doc, _| {
        doc.set_color_override(ThemeColorRole::Text, Color::hex(0x6E6E6E));
    });
    let mut lint_proj = st.project.get_untracked();
    let report = evaluate_project(&lint_proj, None);
    let hc_issue = report
        .issues
        .iter()
        .find(|i| {
            i.rule == LintRuleId::ThemeContrast
                && matches!(
                    i.target,
                    LintTarget::Theme {
                        pole: ThemePole::Light,
                        layer: ThemeLayer::HighContrast,
                        ..
                    }
                )
        })
        .expect("Design Lint should flag AAA contrast failure on custom HC theme");
    let fix = hc_issue
        .fix
        .clone()
        .expect("HC contrast issue has Auto-Fix");
    assert!(matches!(
        fix,
        LintFix::AutoFixThemeContrast {
            layer: ThemeLayer::HighContrast,
            ..
        }
    ));
    assert!(
        fix.apply(&mut lint_proj),
        "Auto-Fix applies cleanly to HC slot"
    );
    let (fixed_doc, _, _) =
        ThemeDocument::from_project_slot(&lint_proj, ThemePole::Light, ThemeLayer::HighContrast);
    let fixed_audit = ContrastAudit::evaluate_high_contrast(&fixed_doc.resolve().unwrap());
    assert!(
        fixed_audit.checks[0].passes,
        "Auto-Fix should bring Text/Background back to AAA"
    );

    // Switching to Off keeps standard theme under Preview simulation and preserves custom HC non-destructively.
    st.set_high_contrast_mode(HighContrastMode::Off);
    let off_proj = st.project.get_untracked();
    assert_eq!(st.active_layer.get_untracked(), ThemeLayer::Standard);
    assert!(off_proj.high_contrast_theme.is_some());
    let sim_off = resolve_simulated_theme(&off_proj, false, &sim);
    let std_light = crate::canvas::resolve_project_theme_for_pole(&off_proj, false);
    assert_eq!(sim_off.colors().background, std_light.colors().background);

    // Switching to BuiltIn uses built-in HighContrastTheme under simulation.
    st.set_high_contrast_mode(HighContrastMode::BuiltIn);
    let builtin_proj = st.project.get_untracked();
    let sim_builtin_dark = resolve_simulated_theme(&builtin_proj, true, &sim);
    assert_eq!(
        sim_builtin_dark.colors().background,
        lumina_ui::theme::HighContrastTheme::dark()
            .colors()
            .background
    );

    // Re-enabling Custom restores previous HC edits without loss.
    st.set_high_contrast_mode(HighContrastMode::Custom);
    let restored = st.project.get_untracked();
    let (r_dark, _, _) =
        ThemeDocument::from_project_slot(&restored, ThemePole::Dark, ThemeLayer::HighContrast);
    assert_eq!(
        format_color_hex(r_dark.resolve().unwrap().colors.primary),
        format_color_hex(hc_dark_accent)
    );

    // Headless layout check with Custom HC + Adaptive poles + expanded Contrast Health drawer.
    st.contrast_expanded.set(true);
    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("theme view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");
    let (_, hc_card) = tree.view_by_key("theme-hc-card").expect("HC card present");
    assert!(
        hc_card.width >= 180.0 && hc_card.height >= 20.0,
        "HC card collapsed: {hc_card:?}"
    );
    for key in [
        "theme-hc-builtin",
        "theme-hc-custom",
        "theme-hc-off",
        "theme-layer-standard",
        "theme-layer-hc",
    ] {
        let (_, r) = tree.view_by_key(key).expect(key);
        assert!(r.width > 20.0 && r.height > 0.0, "{key} collapsed: {r:?}");
    }
    let (_, left_pane) = tree.view_by_key("theme-left-pane").expect("left pane");
    let (_, right_pane) = tree.view_by_key("theme-right-pane").expect("right pane");
    assert!(left_pane.height >= 700.0 && right_pane.height >= 700.0);
}

#[test]
fn theme_view_system_preferences_card_toggles_undo_and_layouts_cleanly() {
    let st = test_state();
    assert!(!st.project.get_untracked().follow_system_accent);
    assert!(st.project.get_untracked().follow_system_text_scale);

    // Toggle both settings via undoable ThemeViewState methods.
    st.set_follow_system_accent(true);
    assert!(st.project.get_untracked().follow_system_accent);
    st.set_follow_system_text_scale(false);
    assert!(!st.project.get_untracked().follow_system_text_scale);

    // Undo restores previous states in reverse order.
    let prev = st
        .undo
        .borrow_mut()
        .undo(st.project.get_untracked())
        .expect("undo text scale");
    st.project.set(prev);
    assert!(st.project.get_untracked().follow_system_text_scale);
    assert!(st.project.get_untracked().follow_system_accent);

    let prev2 = st
        .undo
        .borrow_mut()
        .undo(st.project.get_untracked())
        .expect("undo system accent");
    st.project.set(prev2);
    assert!(!st.project.get_untracked().follow_system_accent);

    // Verify System Preferences card and both toggles mount cleanly in left pane.
    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("theme view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");
    let (_, card) = tree
        .view_by_key("theme-system-prefs-card")
        .expect("System Preferences card present");
    assert!(
        card.width >= 180.0 && card.height >= 40.0,
        "System Preferences card collapsed: {card:?}"
    );
    for key in [
        "theme-follow-system-accent",
        "theme-follow-system-text-scale",
    ] {
        let (_, r) = tree.view_by_key(key).expect(key);
        assert!(r.width > 40.0 && r.height > 12.0, "{key} collapsed: {r:?}");
    }
}

#[test]
fn theme_view_rhythm_font_features_and_specimen_layout_cleanly() {
    let st = test_state();
    st.edit_doc(|doc, _| {
        doc.monospace_font_family = Some("JetBrains Mono".into());
        doc.font_features = Some(lumina::FontFeatures::new().set(b"zero", 1).set(b"cv11", 1));
    });
    st.right_tab.set(0);

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("theme view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let stage = tree
        .get_bounds(tree.find_view_by_key("theme-stage-area").expect("stage"))
        .expect("stage bounds");
    let right = tree
        .get_bounds(
            tree.find_view_by_key("theme-right-pane")
                .expect("right pane"),
        )
        .expect("right bounds");
    assert!(stage.width >= 360.0 && stage.height >= 700.0);
    assert!(right.width >= 280.0 && right.height >= 700.0);
}

#[test]
fn split_diff_curtain_slider_operates_via_keyboard_and_left_pane_poles_stay_bounded() {
    use lumina::{InteractionContext, Key, KeyEvent, Modifiers};

    let st = test_state();
    st.select_builtin("win11_light");
    st.stage_mode.set(ThemeStageMode::SplitDiff);
    st.left_width.set(190.0);

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("theme view tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    // Narrow left pane pole pills ("Light: Windows 11 Light", "Dark: Windows 11 Dark")
    // must remain strictly within the left pane width without overflowing.
    let (_, left_pane) = tree.view_by_key("theme-left-pane").expect("left pane");
    assert!(
        left_pane.width <= 200.0,
        "expected narrow left pane, got {left_pane:?}"
    );

    // Curtain slider must be focusable and keyboard-operable.
    let (_, handle_bounds) = tree
        .view_by_key("theme-diff-curtain-handle")
        .expect("curtain handle");
    let mut ctx = InteractionContext::new();
    let ptr = lumina::PointerEvent::new(
        handle_bounds.x + handle_bounds.width * 0.5,
        handle_bounds.y + handle_bounds.height * 0.5,
    );
    tree.handle_pointer_event(&mut ctx, ptr, lumina::PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, ptr, lumina::PointerEventKind::Up);
    assert!(
        ctx.is_focused("theme-diff-curtain-handle"),
        "clicking curtain divider must focus it"
    );

    let initial = st.curtain_ratio.get_untracked();
    assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Right, Modifiers::none())));
    assert!(
        (st.curtain_ratio.get_untracked() - (initial + 0.05)).abs() < 0.001,
        "Right arrow must move curtain ratio by +0.05"
    );
    assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Left, Modifiers::shift())));
    assert!(
        (st.curtain_ratio.get_untracked() - (initial + 0.04)).abs() < 0.001,
        "Shift+Left arrow must nudge curtain ratio by -0.01"
    );
    assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Home, Modifiers::none())));
    assert!((st.curtain_ratio.get_untracked() - 0.05).abs() < 0.001);
    assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::End, Modifiers::none())));
    assert!((st.curtain_ratio.get_untracked() - 0.95).abs() < 0.001);
    assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Enter, Modifiers::none())));
    assert!((st.curtain_ratio.get_untracked() - 0.5).abs() < 0.001);
}

#[test]
fn segmented_control_widgets_tab_and_specimen_layout_with_joined_style() {
    use lumina::Role;

    let st = test_state();
    st.right_tab.set(2);
    st.selected_widget.set(WidgetSection::SegmentedControl);
    st.edit_doc(|doc, _| {
        doc.set_widget_str(WidgetSection::SegmentedControl, "style", "joined");
    });

    let root = View::new()
        .style(Style::new().size(1280.0, 800.0).column())
        .child(st.build());
    let mut tree = lumina::ViewTree::new(root).expect("theme tree");
    tree.compute_layout(1280.0, 800.0).expect("layout");

    let mut combobox_labels = Vec::new();
    let mut saw_view_mode_seg = false;
    tree.for_each_view(|v| {
        let a11y = v.a11y();
        if a11y.role == Role::ComboBox
            && let Some(lbl) = a11y.label.as_deref()
        {
            combobox_labels.push(lbl.to_string());
        }
        if a11y.label.as_deref() == Some("View mode") {
            let b = tree.get_bounds(v.id()).expect("seg bounds");
            assert!(
                b.width > 60.0 && b.height >= 20.0,
                "Specimen SegmentedControl collapsed: {b:?}"
            );
            saw_view_mode_seg = true;
        }
    });
    assert!(
        saw_view_mode_seg,
        "Specimen stage must render live SegmentedControl labeled \"View mode\""
    );
    assert!(
        combobox_labels.iter().any(|l| l == "Layout Style"),
        "Widgets tab for Segmented Control must expose Layout Style picker, got {combobox_labels:?}"
    );
}
