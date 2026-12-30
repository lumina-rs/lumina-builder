use lumina::{ColorScheme, Dimension, DragData, Style, View};
use lumina_ui::theme::TextTier;

use super::overlays::canvas_node_key;
use super::widgets::{PLACEHOLDER_MIN_SIZE, render_widget};
use super::*;
use crate::description::{
    ButtonVariant, DrawerEdgeKind, Project, Screen, ScreenPresentation, SheetDetent, Widget,
    WidgetNode,
};
use lumina::{AlignItems, JustifyContent};

fn test_canvas() -> CanvasState {
    let project = Signal::new(Project::new("Test"));
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    CanvasState::new(project, active_screen, undo, ToastHost::new())
}

fn test_theme() -> lumina_ui::theme::FrostedTheme {
    lumina_ui::theme::FrostedTheme::new()
}

#[test]
fn canvas_state_new() {
    let canvas = test_canvas();
    assert!(canvas.selection.get_untracked().is_empty());
    assert_eq!(canvas.zoom.get_untracked(), 1.0);
    assert_eq!(canvas.pan_x.get_untracked(), 0.0);
    assert_eq!(canvas.pan_y.get_untracked(), 0.0);
}

#[test]
fn marquee_rect_normalizes() {
    let m = MarqueeState {
        active: true,
        start: [100.0, 200.0],
        current: [50.0, 300.0],
        additive: false,
    };
    let [x, y, w, h] = m.rect();
    assert_eq!(x, 50.0);
    assert_eq!(y, 200.0);
    assert_eq!(w, 50.0);
    assert_eq!(h, 100.0);
}

#[test]
fn marquee_default_inactive() {
    let m = MarqueeState::default();
    assert!(!m.active);
}

#[test]
fn selection_single_click() {
    let canvas = test_canvas();
    canvas.selection.update(|s| {
        s.insert("node-1".to_string());
    });
    assert!(canvas.selection.get_untracked().contains("node-1"));
    assert_eq!(canvas.selection.get_untracked().len(), 1);
}

#[test]
fn selection_shift_click_adds() {
    let canvas = test_canvas();
    canvas.selection.update(|s| {
        s.insert("node-1".to_string());
        s.insert("node-2".to_string());
    });
    assert_eq!(canvas.selection.get_untracked().len(), 2);
}

#[test]
fn selection_clear() {
    let canvas = test_canvas();
    canvas.selection.update(|s| {
        s.insert("node-1".to_string());
        s.insert("node-2".to_string());
    });
    canvas.selection.update(|s| s.clear());
    assert!(canvas.selection.get_untracked().is_empty());
}

#[test]
fn zoom_clamp() {
    let canvas = test_canvas();
    canvas.zoom.set(0.01);
    let z = canvas.zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM);
    assert!(z >= MIN_ZOOM);
}

#[test]
fn snap_zoom_hits_100() {
    assert_eq!(snap_zoom(0.99), 1.0);
    assert_eq!(snap_zoom(1.01), 1.0);
    assert_eq!(snap_zoom(1.0), 1.0);
}

#[test]
fn snap_zoom_misses_when_far() {
    let z = 0.85;
    assert_eq!(snap_zoom(z), z);
}

#[test]
fn snap_zoom_hits_all_levels() {
    for &level in SNAP_LEVELS {
        assert_eq!(snap_zoom(level + 0.01), level);
        assert_eq!(snap_zoom(level - 0.01), level);
    }
}

#[test]
fn apply_zoom_at_center_preserves_pan() {
    let canvas = test_canvas();
    // Zoom at origin with pan at origin — pan should stay at 0
    apply_zoom_at(
        &canvas.zoom,
        &canvas.pan_x,
        &canvas.pan_y,
        0.0,
        0.0,
        1.5,
        false,
    );
    assert_eq!(canvas.pan_x.get_untracked(), 0.0);
    assert_eq!(canvas.pan_y.get_untracked(), 0.0);
    assert!((canvas.zoom.get_untracked() - 1.5).abs() < 0.001);
}

#[test]
fn apply_zoom_at_cursor_adjusts_pan() {
    let canvas = test_canvas();
    // Zoom 2x at cursor (400, 300) — pan should shift toward cursor
    apply_zoom_at(
        &canvas.zoom,
        &canvas.pan_x,
        &canvas.pan_y,
        400.0,
        300.0,
        2.0,
        false,
    );
    // new_pan = cursor * (1 - ratio) + 0 * ratio = 400 * (1 - 2) = -400
    assert!((canvas.pan_x.get_untracked() - (-400.0)).abs() < 0.01);
    assert!((canvas.pan_y.get_untracked() - (-300.0)).abs() < 0.01);
}

#[test]
fn apply_zoom_at_clamps_max() {
    let canvas = test_canvas();
    // Try to zoom way beyond max
    apply_zoom_at(
        &canvas.zoom,
        &canvas.pan_x,
        &canvas.pan_y,
        0.0,
        0.0,
        100.0,
        false,
    );
    assert_eq!(canvas.zoom.get_untracked(), MAX_ZOOM);
}

#[test]
fn apply_zoom_at_clamps_min() {
    let canvas = test_canvas();
    // Try to zoom way below min
    apply_zoom_at(
        &canvas.zoom,
        &canvas.pan_x,
        &canvas.pan_y,
        0.0,
        0.0,
        0.01,
        false,
    );
    assert_eq!(canvas.zoom.get_untracked(), MIN_ZOOM);
}

#[test]
fn apply_zoom_at_snaps_when_enabled() {
    let canvas = test_canvas();
    canvas.zoom.set(0.49);
    // Factor that would land at ~0.5 (0.49 * 1.02 ≈ 0.4998)
    apply_zoom_at(
        &canvas.zoom,
        &canvas.pan_x,
        &canvas.pan_y,
        0.0,
        0.0,
        1.02,
        true,
    );
    assert_eq!(canvas.zoom.get_untracked(), 0.5);
}

#[test]
fn zoom_to_fit_resets() {
    let canvas = test_canvas();
    canvas.zoom.set(2.5);
    canvas.pan_x.set(100.0);
    canvas.pan_y.set(-50.0);
    canvas.zoom_to_fit();
    assert_eq!(canvas.zoom.get_untracked(), 1.0);
    assert_eq!(canvas.pan_x.get_untracked(), 0.0);
    assert_eq!(canvas.pan_y.get_untracked(), 0.0);
}

#[test]
fn zoom_to_selection_resets_zoom() {
    let canvas = test_canvas();
    canvas.zoom.set(3.0);
    canvas.selection.update(|s| {
        s.insert("node-1".to_string());
    });
    canvas.zoom_to_selection();
    assert_eq!(canvas.zoom.get_untracked(), 1.0);
}

#[test]
fn zoom_to_selection_noop_when_empty() {
    let canvas = test_canvas();
    canvas.zoom.set(2.0);
    canvas.zoom_to_selection();
    // Zoom unchanged when no selection
    assert_eq!(canvas.zoom.get_untracked(), 2.0);
}

#[test]
fn recenter_uses_last_viewport_and_preserves_zoom() {
    let canvas = test_canvas();
    // No-op until a viewport size has been recorded.
    canvas.pan_x.set(42.0);
    canvas.pan_y.set(-18.0);
    canvas.recenter();
    assert_eq!(canvas.pan_x.get_untracked(), 42.0);
    assert_eq!(canvas.pan_y.get_untracked(), -18.0);

    // Once a viewport size is recorded, recenter centers at the current zoom.
    canvas.viewport_size.set([1000.0, 800.0]);
    canvas.zoom.set(0.5);
    canvas.project.update(|p| {
        p.screens[0].width = 390.0;
        p.screens[0].height = 844.0;
    });
    canvas.recenter();
    assert_eq!(canvas.zoom.get_untracked(), 0.5);
    assert!((canvas.pan_x.get_untracked() - (1000.0 - 390.0 * 0.5) / 2.0).abs() < 0.01);
    assert!((canvas.pan_y.get_untracked() - (800.0 - 844.0 * 0.5) / 2.0).abs() < 0.01);
}

#[test]
fn sync_selection_overlay_records_viewport_size_without_selection() {
    lumina_ui::reset_build_ids();
    let canvas = test_canvas();
    assert_eq!(canvas.viewport_size.get_untracked(), [0.0, 0.0]);

    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
    let theme = test_theme();
    let sidebar = View::new().style(
        Style::new()
            .width(200.0)
            .height_percent(100.0)
            .flex_shrink(0.0),
    );
    let canvas_view = canvas.build(&root, 880.0, 620.0, &theme).key("canvas");
    let wrapped = View::new()
        .style(Style::new().row().width(1000.0).height(700.0))
        .child(sidebar)
        .child(canvas_view);
    let mut tree = ViewTree::new(wrapped).expect("workspace tree");
    tree.compute_layout(1000.0, 700.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);

    let vp_bounds = tree
        .get_rendered_bounds(tree.find_view_by_key("canvas").expect("viewport"))
        .expect("viewport bounds");
    let [vw, vh] = canvas.viewport_size.get_untracked();
    assert!(vw > 0.0 && vh > 0.0);
    assert!(
        (vw - vp_bounds.width).abs() < 0.01,
        "expected viewport width {}, got {vw}",
        vp_bounds.width
    );
    assert!(
        (vh - vp_bounds.height).abs() < 0.01,
        "expected viewport height {}, got {vh}",
        vp_bounds.height
    );
}

#[test]
fn render_widget_label() {
    let theme = test_theme();
    let tokens = crate::tokens::ResolvedTokens::default();
    let mats = BTreeMap::new();
    let assets = RefCell::new(crate::assets::AssetStore::new());
    let ctx = RenderContext {
        artboard_idx: 0,
        theme: &theme,
        tokens: &tokens,
        theme_transition: lumina::Transition::INSTANT,
        materials: &mats,
        components: &[],
        component_props: None,
        keyboard_shortcuts: &[],
        active_route_name: None,
        elevated_overlay_root: false,
        scheme: ColorScheme::Light,
        size_class: ResponsiveSizeClass::Regular,
        font_scale: 1.0,
        pseudolocalize: false,
        error_preview: None,
        assets: &assets,
        custom_widgets: None,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: None,
    };
    let style = NodeStyle::default();
    let view = render_widget(
        &Widget::Label {
            text: "Hello".to_string(),
        },
        &style,
        vec![],
        &ctx,
    );
    // View was created (no panic)
    let _ = view;
}

#[test]
fn render_widget_vstack_with_children() {
    let theme = test_theme();
    let tokens = crate::tokens::ResolvedTokens::default();
    let mats = BTreeMap::new();
    let assets = RefCell::new(crate::assets::AssetStore::new());
    let ctx = RenderContext {
        artboard_idx: 0,
        theme: &theme,
        tokens: &tokens,
        theme_transition: lumina::Transition::INSTANT,
        materials: &mats,
        components: &[],
        component_props: None,
        keyboard_shortcuts: &[],
        active_route_name: None,
        elevated_overlay_root: false,
        scheme: ColorScheme::Light,
        size_class: ResponsiveSizeClass::Regular,
        font_scale: 1.0,
        pseudolocalize: false,
        error_preview: None,
        assets: &assets,
        custom_widgets: None,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: None,
    };
    let style = NodeStyle::default();
    let child1 = render_widget(
        &Widget::Label {
            text: "A".to_string(),
        },
        &NodeStyle::default(),
        vec![],
        &ctx,
    );
    let child2 = render_widget(
        &Widget::Label {
            text: "B".to_string(),
        },
        &NodeStyle::default(),
        vec![],
        &ctx,
    );
    let view = render_widget(
        &Widget::VStack { gap: Some(8.0) },
        &style,
        vec![child1, child2],
        &ctx,
    );
    let _ = view;
}

#[test]
fn resolved_text_follows_the_tier_and_rescales_for_an_override() {
    use crate::description::TextTier as DescTextTier;
    use crate::widget_render::resolved_text;
    let theme = test_theme();
    let title = theme.text_style(TextTier::Title);

    let mut style = NodeStyle::default();
    assert!(resolved_text(&style, &theme).is_none());

    style.text_tier = Some(DescTextTier::Title);
    let ts = resolved_text(&style, &theme).expect("tier resolves");
    assert_eq!(ts.size, title.size);
    assert_eq!(ts.weight, title.weight);
    assert_eq!(ts.line_height, title.line_height);

    style.font_size = Some(40.0);
    let ts = resolved_text(&style, &theme).expect("override resolves");
    assert_eq!(ts.size, 40.0);
    assert!((ts.line_height / ts.size - title.line_height / title.size).abs() < 1e-4);
}

/// A chain of `depth` widgets, each the only child of the one above.
fn nested(depth: usize) -> WidgetNode {
    let mut node = WidgetNode::new(Widget::Label {
        text: "leaf".to_string(),
    });
    for _ in 1..depth {
        node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(node);
    }
    node
}

/// Builds and lays out a screen nested `depth` deep on a thread with
/// `stack_kib` of stack.
fn draws_within(depth: usize, stack_kib: usize) -> bool {
    std::thread::Builder::new()
        .stack_size(stack_kib * 1024)
        .spawn(move || {
            let canvas = test_canvas();
            canvas.project.update(|p| p.screens[0].root = nested(depth));
            let mut tree = lumina::ViewTree::new(canvas.build_active()).expect("canvas view");
            tree.compute_layout(1200.0, 800.0).expect("layout");
        })
        .expect("the thread starts")
        .join()
        .is_ok()
}

/// The deepest tree a project holds builds and lays out inside Windows'
/// 1 MiB main-thread stack even in an unoptimized build: tree rendering is
/// iterative (O(1) stack in tree depth) and the canvas viewport / widget
/// builders live in out-of-line frames (~222 KiB for canvas build alone,
/// Apple M4, 2026-12-08). Failing, the thread overflows its stack and the
/// test process aborts.
#[test]
fn the_deepest_tree_a_project_holds_draws_on_a_one_mebibyte_stack() {
    assert!(draws_within(crate::validation::MAX_TREE_DEPTH, 1024));
}

#[test]
fn a_repeater_wrapping_the_deepest_tree_builds_on_a_one_mebibyte_stack() {
    let depth = crate::validation::MAX_TREE_DEPTH;
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let mut root = nested(depth);
            root.repeater = Some(crate::description::RepeaterBinding {
                sample_count: 2,
                ..Default::default()
            });
            let canvas = test_canvas();
            canvas.project.update(|p| p.screens[0].root = root);
            let _view = canvas.build_active();
        })
        .expect("the thread starts")
        .join()
        .expect("repeater preview at max depth fits in 1 MiB stack");
}

#[test]
fn a_table_at_the_deepest_level_builds_on_a_one_mebibyte_stack() {
    let depth = crate::validation::MAX_TREE_DEPTH;
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(move || {
            let mut node = WidgetNode::new(Widget::Table {
                columns: vec![crate::description::TableColumnDef::new("A", 100.0)],
                row_count: 3,
                striped: false,
            });
            for _ in 1..depth {
                node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(node);
            }
            let canvas = test_canvas();
            canvas.project.update(|p| p.screens[0].root = node);
            let _view = canvas.build_active();
        })
        .expect("the thread starts")
        .join()
        .expect("table leaf at max depth fits in 1 MiB stack");
}

#[test]
fn a_repeater_previews_one_copy_of_its_children_per_count() {
    let canvas = test_canvas();
    let theme = test_theme();
    let label = || WidgetNode::new(Widget::Label { text: "row".into() });
    let mut node = WidgetNode::new(Widget::VStack { gap: None })
        .with_child(label())
        .with_child(label());
    assert_eq!(canvas.render_children(&node, &theme).len(), 2);

    for (sample_count, views) in [(0, 2), (1, 2), (3, 6)] {
        node.repeater = Some(crate::description::RepeaterBinding {
            sample_count,
            ..Default::default()
        });
        assert_eq!(
            canvas.render_children(&node, &theme).len(),
            views,
            "sample_count {sample_count}"
        );
    }
}

#[test]
fn wrapping_a_widget_nests_it_one_level_deeper() {
    let canvas = test_canvas();
    let root = nested(3);
    let leaf = root.children[0].children[0].id.0.clone();
    canvas.project.update(|p| p.screens[0].root = root);
    canvas.selection.update(|s| {
        s.insert(leaf.clone());
    });

    canvas.wrap_selected();

    let root = canvas.project.get_untracked().screens[0].root.clone();
    let wrapper = &root.children[0].children[0];
    assert!(matches!(wrapper.widget, Widget::VStack { .. }));
    assert_eq!(wrapper.children[0].id.0, leaf);
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([wrapper.id.0.clone()])
    );
    assert_eq!(canvas.undo.borrow().undo_depth(), 1);
}

#[test]
fn wrapping_at_the_deepest_level_is_refused_and_says_why() {
    use crate::validation::MAX_TREE_DEPTH;

    let canvas = test_canvas();
    let root = nested(MAX_TREE_DEPTH);
    let mut leaf = &root;
    while let Some(child) = leaf.children.first() {
        leaf = child;
    }
    let leaf = leaf.id.0.clone();
    canvas.project.update(|p| p.screens[0].root = root.clone());
    canvas.selection.update(|s| {
        s.insert(leaf.clone());
    });

    canvas.wrap_selected();

    assert_eq!(canvas.project.get_untracked().screens[0].root, root);
    assert!(canvas.selection.get_untracked().contains(&leaf));
    assert_eq!(canvas.undo.borrow().undo_depth(), 0);
    assert_eq!(canvas.toasts.visible_count(), 1);
}

#[test]
fn render_node_creates_wrapper() {
    let canvas = test_canvas();
    let theme = test_theme();
    let node = WidgetNode::new(Widget::Button {
        text: "Click".to_string(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let view = canvas.render_node(&node, &theme);
    let _ = view;
}

#[test]
fn render_node_tree() {
    let canvas = test_canvas();
    let theme = test_theme();
    let tree = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Hello".to_string(),
        }))
        .with_child(WidgetNode::new(Widget::Button {
            text: "OK".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        }));
    let view = canvas.render_node(&tree, &theme);
    let _ = view;
}

#[test]
fn app_theme_default_is_frosted() {
    assert_eq!(AppTheme::default(), AppTheme::Frosted);
}

#[test]
fn canvas_drag_payload_roundtrip() {
    let payload = CanvasDragPayload {
        node_id: "test-123".to_string(),
    };
    let data = DragData::new(payload);
    let recovered = data.get::<CanvasDragPayload>();
    assert!(recovered.is_some());
    assert_eq!(recovered.map(|p| p.node_id.as_str()), Some("test-123"));
}

#[test]
fn palette_drag_payload_roundtrip() {
    let payload = PaletteDragPayload {
        widget: Widget::Button {
            text: "OK".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        },
        name: None,
        repeater: None,
    };
    let data = DragData::new(payload);
    assert!(data.get::<PaletteDragPayload>().is_some());
    assert!(data.get::<CanvasDragPayload>().is_none());
}

#[test]
fn app_theme_roundtrip_index() {
    for (i, theme) in AppTheme::ALL.iter().enumerate() {
        assert_eq!(theme.index(), i);
        assert_eq!(AppTheme::from_index(i), *theme);
    }
    assert_eq!(
        AppTheme::from_index(AppTheme::ALL.len() + 5),
        AppTheme::default()
    );
}

#[test]
fn all_app_themes_resolve_and_match_color_scheme() {
    for theme in AppTheme::ALL {
        let resolved = resolve_app_theme(theme);
        let bg = resolved.colors().background;
        let lum = 0.2126 * bg.linear_r() + 0.7152 * bg.linear_g() + 0.0722 * bg.linear_b();
        match theme.color_scheme() {
            lumina::ColorScheme::Dark => {
                assert!(
                    lum < 0.25,
                    "{} reported Dark but resolved background luminance is {lum:.3}",
                    theme.name()
                );
            }
            lumina::ColorScheme::Light => {
                assert!(
                    lum > 0.25,
                    "{} reported Light but resolved background luminance is {lum:.3}",
                    theme.name()
                );
            }
        }
        let json = serde_json::to_string(theme).unwrap();
        let roundtripped: AppTheme = serde_json::from_str(&json).unwrap();
        assert_eq!(&roundtripped, theme);
    }
}

#[test]
fn custom_project_theme_and_studio_roundtrip_resolve_cleanly() {
    use crate::description::{ProjectCustomTheme, ThemeFileFormat};

    let studio = crate::theme::StudioTheme::dark();
    let toml = lumina_ui::ThemeConfig::from_theme(&studio)
        .to_toml()
        .expect("StudioTheme serializes to TOML");

    let mut project = Project::new("CustomThemeApp");
    project.app_theme = AppTheme::Custom;
    project.custom_theme = Some(ProjectCustomTheme {
        name: "Studio Dark Export".to_string(),
        format: ThemeFileFormat::Toml,
        source: toml,
        dark_source: None,
    });

    let resolved = resolve_project_theme(&project);
    assert_eq!(project.active_color_scheme(), lumina::ColorScheme::Dark);
    let bg = resolved.colors().background;
    assert!((bg.linear_r() - studio.colors().background.linear_r()).abs() < 0.01);
    assert!((bg.linear_g() - studio.colors().background.linear_g()).abs() < 0.01);
    assert!((bg.linear_b() - studio.colors().background.linear_b()).abs() < 0.01);
}

#[test]
fn resolve_project_theme_for_pole_respects_appearance_mode() {
    use crate::description::AppearanceMode;

    // Default new project is Adaptive (Frosted + Obsidian).
    let mut project = Project::new("AdaptiveCanvas");
    assert!(project.is_adaptive());
    let light = resolve_project_theme_for_pole(&project, false);
    let dark = resolve_project_theme_for_pole(&project, true);
    let lum = |c: Color| 0.2126 * c.linear_r() + 0.7152 * c.linear_g() + 0.0722 * c.linear_b();
    assert!(lum(light.colors().background) > 0.25);
    assert!(lum(dark.colors().background) < 0.25);
    assert_eq!(
        project.color_scheme_for_preview(false),
        lumina::ColorScheme::Light
    );
    assert_eq!(
        project.color_scheme_for_preview(true),
        lumina::ColorScheme::Dark
    );

    // In Single mode, preview_dark is ignored and always resolves the primary theme.
    project.appearance_mode = AppearanceMode::Single;
    let locked = resolve_project_theme_for_pole(&project, true);
    assert!(lum(locked.colors().background) > 0.25);
    assert_eq!(
        project.color_scheme_for_preview(true),
        lumina::ColorScheme::Light
    );
}

// ======================================================================
// Zoom bounds
// ======================================================================

#[test]
fn zoom_bounds_are_reasonable() {
    assert_eq!(MIN_ZOOM, 0.25);
    assert_eq!(MAX_ZOOM, 5.0);
    // Snap levels should all be within bounds
    for &level in SNAP_LEVELS {
        assert!(level >= MIN_ZOOM);
        assert!(level <= MAX_ZOOM);
    }
}

// ======================================================================
// clamp_pan — bounded canvas
// ======================================================================

#[test]
fn clamp_pan_allows_centered_artboard() {
    // Artboard 400x300 at zoom 1.0 in an 800x600 viewport
    // Centered pan = (800-400)/2=200, (600-300)/2=150
    let pan_x = Signal::new(200.0);
    let pan_y = Signal::new(150.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
    assert!((pan_x.get_untracked() - 200.0).abs() < 0.1);
    assert!((pan_y.get_untracked() - 150.0).abs() < 0.1);
}

#[test]
fn clamp_pan_prevents_panning_into_void() {
    // Try to pan artboard way off screen to the right
    let pan_x = Signal::new(5000.0);
    let pan_y = Signal::new(5000.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
    // max_x = viewport_w - margin = 800 - 400 = 400
    assert!(pan_x.get_untracked() <= 400.0);
    // max_y = viewport_h - margin = 600 - 300 = 300
    assert!(pan_y.get_untracked() <= 300.0);
}

#[test]
fn clamp_pan_prevents_panning_past_left() {
    // Try to pan artboard way off to the left
    let pan_x = Signal::new(-5000.0);
    let pan_y = Signal::new(-5000.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
    // min_x = -(scaled_w - margin) = -(400 - 400) = 0
    assert!(pan_x.get_untracked() >= 0.0);
    // min_y = -(scaled_h - margin) = -(300 - 300) = 0
    assert!(pan_y.get_untracked() >= 0.0);
}

#[test]
fn clamp_pan_respects_zoom() {
    // At zoom 2x, artboard takes 800x600 — in an 800x600 viewport
    // margin = 400x300
    // min_x = -(800 - 400) = -400, max_x = 800 - 400 = 400
    let pan_x = Signal::new(-500.0);
    let pan_y = Signal::new(0.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 2.0, 800.0, 600.0);
    assert!((pan_x.get_untracked() - (-400.0)).abs() < 0.1);
}

#[test]
fn clamp_pan_artboard_edge_reaches_center() {
    // Key property: artboard edge can reach viewport center
    // At zoom 1.0, artboard 400x300, viewport 800x600
    // max_x = 800 - 400 = 400 (artboard left edge at viewport center)
    let pan_x = Signal::new(400.0);
    let pan_y = Signal::new(300.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 1.0, 800.0, 600.0);
    assert!((pan_x.get_untracked() - 400.0).abs() < 0.1);
    assert!((pan_y.get_untracked() - 300.0).abs() < 0.1);
}

#[test]
fn clamp_pan_small_artboard_large_viewport() {
    // Tiny artboard (100x100) in large viewport (1000x1000) at zoom 1.0
    // margin = 500x500
    // min_x = -(100 - 500) = 400, max_x = 1000 - 500 = 500
    // The artboard can be positioned anywhere from 400..500 on x
    let pan_x = Signal::new(450.0);
    let pan_y = Signal::new(450.0);
    clamp_pan(&pan_x, &pan_y, 100.0, 100.0, 1.0, 1000.0, 1000.0);
    assert!((pan_x.get_untracked() - 450.0).abs() < 0.1);
    assert!((pan_y.get_untracked() - 450.0).abs() < 0.1);
}

#[test]
fn clamp_pan_zoomed_out_artboard() {
    // At zoom 0.5, artboard 400x300 → scaled 200x150, viewport 800x600
    // margin = 400x300
    // min_x = -(200 - 400) = 200, max_x = 800 - 400 = 400
    let pan_x = Signal::new(100.0); // below min
    let pan_y = Signal::new(100.0);
    clamp_pan(&pan_x, &pan_y, 400.0, 300.0, 0.5, 800.0, 600.0);
    assert!(pan_x.get_untracked() >= 200.0);
}

// ======================================================================
// Empty container placeholders
// ======================================================================

#[test]
fn empty_container_renders_placeholder() {
    let canvas = test_canvas();
    let theme = test_theme();
    // Empty VStack should produce a placeholder (not a zero-sized widget)
    let node = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
    assert!(node.children.is_empty());
    let view = canvas.render_node(&node, &theme);
    // Should succeed without panic
    let _ = view;
}

#[test]
fn nonempty_container_renders_children() {
    let canvas = test_canvas();
    let theme = test_theme();
    // VStack with a child should render normally (not placeholder)
    let node = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(WidgetNode::new(
        Widget::Label {
            text: "Hello".to_string(),
        },
    ));
    assert!(!node.children.is_empty());
    let view = canvas.render_node(&node, &theme);
    let _ = view;
}

#[test]
fn all_container_types_get_placeholder() {
    let canvas = test_canvas();
    let theme = test_theme();
    let containers = vec![
        Widget::VStack { gap: None },
        Widget::HStack { gap: None },
        Widget::ZStack,
        Widget::ScrollView,
        Widget::SplitView {
            ratio: 0.5,
            vertical: false,
        },
        Widget::Panel { glass: None },
        Widget::Toolbar,
        Widget::StatusBar,
    ];
    for widget in containers {
        assert!(
            widget.is_container(),
            "{} should be a container",
            widget.type_name()
        );
        let node = WidgetNode::new(widget);
        // Should render placeholder without panic for all container types
        let view = canvas.render_node(&node, &theme);
        let _ = view;
    }
}

#[test]
fn non_container_does_not_get_placeholder() {
    let canvas = test_canvas();
    let theme = test_theme();
    // A label (non-container) with no children should still render the widget, not a placeholder
    let node = WidgetNode::new(Widget::Label {
        text: "".to_string(),
    });
    assert!(!node.widget.is_container());
    let view = canvas.render_node(&node, &theme);
    let _ = view;
}

#[test]
// Deliberate compile-time-constant guard: trips if the placeholder size
// constant is ever edited outside the sane range.
#[allow(clippy::assertions_on_constants)]
fn placeholder_constants_are_reasonable() {
    assert!(
        PLACEHOLDER_MIN_SIZE >= 32.0,
        "placeholder should be at least 32pt"
    );
    assert!(
        PLACEHOLDER_MIN_SIZE <= 64.0,
        "placeholder should not be huge"
    );
}

// ── Alignment tests ──────────────────────────────────────────────

#[test]
fn align_resolve_vstack_left() {
    let (prop, val) = AlignAction::Left.resolve(false);
    assert!(matches!(prop, AlignProperty::AlignItems));
    assert!(matches!(val, AlignValue::Start));
}

#[test]
fn align_resolve_hstack_left() {
    let (prop, val) = AlignAction::Left.resolve(true);
    assert!(matches!(prop, AlignProperty::JustifyContent));
    assert!(matches!(val, AlignValue::Start));
}

#[test]
fn align_resolve_vstack_bottom() {
    let (prop, val) = AlignAction::Bottom.resolve(false);
    assert!(matches!(prop, AlignProperty::JustifyContent));
    assert!(matches!(val, AlignValue::End));
}

#[test]
fn align_resolve_hstack_top() {
    let (prop, val) = AlignAction::Top.resolve(true);
    assert!(matches!(prop, AlignProperty::AlignItems));
    assert!(matches!(val, AlignValue::Start));
}

#[test]
fn align_resolve_distribute_h_in_hstack() {
    let (prop, val) = AlignAction::DistributeH.resolve(true);
    assert!(matches!(prop, AlignProperty::JustifyContent));
    assert!(matches!(val, AlignValue::SpaceEvenly));
}

#[test]
fn align_resolve_distribute_v_in_vstack() {
    let (prop, val) = AlignAction::DistributeV.resolve(false);
    assert!(matches!(prop, AlignProperty::JustifyContent));
    assert!(matches!(val, AlignValue::SpaceEvenly));
}

#[test]
fn can_align_empty_selection() {
    let canvas = test_canvas();
    assert!(!canvas.can_align());
}

#[test]
fn can_align_with_selection_in_vstack() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });
    assert!(canvas.can_align());
}

#[test]
fn can_align_false_for_non_flow_parent() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::ZStack).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });
    assert!(!canvas.can_align());
}

#[test]
fn align_selected_noop_on_non_flow_parent() {
    // A ZStack has no main axis, so align_selected must refuse to touch
    // the parent — otherwise a keyboard shortcut would silently push an
    // undo snapshot with an irrelevant style mutation.
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let zstack = WidgetNode::new(Widget::ZStack).with_child(child);
    let zstack_id = zstack.id.0.clone();
    canvas.project.update(|p| p.screens[0].root = zstack);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });

    canvas.align_selected(AlignAction::CenterH);

    let proj = canvas.project.get_untracked();
    let parent = proj.screens[0].root.find_node(&zstack_id);
    assert_eq!(parent.map(|n| n.style.align_items), Some(None));
    assert_eq!(parent.map(|n| n.style.justify_content), Some(None));
    assert!(!canvas.undo.borrow().can_undo(), "no-op must not push undo");
}

#[test]
fn align_selected_sets_parent_align_items() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let vstack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    let vstack_id = vstack.id.0.clone();
    canvas.project.update(|p| p.screens[0].root = vstack);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });

    canvas.align_selected(AlignAction::Right);

    let proj = canvas.project.get_untracked();
    let parent = proj.screens[0].root.find_node(&vstack_id);
    assert_eq!(
        parent.map(|n| n.style.align_items),
        Some(Some(AlignItems::End))
    );
}

#[test]
fn align_selected_sets_parent_justify_content() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let hstack = WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_child(child);
    let hstack_id = hstack.id.0.clone();
    canvas.project.update(|p| p.screens[0].root = hstack);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });

    canvas.align_selected(AlignAction::Left);

    let proj = canvas.project.get_untracked();
    let parent = proj.screens[0].root.find_node(&hstack_id);
    assert_eq!(
        parent.map(|n| n.style.justify_content),
        Some(Some(JustifyContent::Start))
    );
}

#[test]
fn align_selected_is_undoable() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let vstack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    let vstack_id = vstack.id.0.clone();
    canvas.project.update(|p| p.screens[0].root = vstack);
    canvas.selection.update(|s| {
        s.insert(child_id);
    });

    canvas.align_selected(AlignAction::CenterH);

    // Parent should now have align_items: Center
    let proj = canvas.project.get_untracked();
    assert_eq!(
        proj.screens[0]
            .root
            .find_node(&vstack_id)
            .map(|n| n.style.align_items),
        Some(Some(AlignItems::Center))
    );

    // Undo should restore to None
    assert!(canvas.undo.borrow().can_undo());
    let current = canvas.project.get_untracked();
    let restored = canvas.undo.borrow_mut().undo(current);
    assert!(restored.is_some());
    let restored = restored.unwrap();
    assert_eq!(
        restored.screens[0]
            .root
            .find_node(&vstack_id)
            .map(|n| n.style.align_items),
        Some(None)
    );
}

#[test]
fn rename_node_sets_name() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.rename_node(&child_id, "Greeting");

    let proj = canvas.project.get_untracked();
    let node = proj.screens[0].root.find_node(&child_id);
    assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Greeting"));
}

#[test]
fn rename_node_trims_whitespace() {
    let canvas = test_canvas();
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.rename_node(&child_id, "  Hero Label  ");

    let proj = canvas.project.get_untracked();
    let node = proj.screens[0].root.find_node(&child_id);
    assert_eq!(node.and_then(|n| n.name.as_deref()), Some("Hero Label"));
}

#[test]
fn rename_node_empty_clears_custom_name() {
    let canvas = test_canvas();
    let mut child = WidgetNode::new(Widget::Label { text: "hi".into() });
    child.name = Some("Old Name".into());
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.rename_node(&child_id, "   ");

    let proj = canvas.project.get_untracked();
    let node = proj.screens[0].root.find_node(&child_id);
    assert_eq!(node.and_then(|n| n.name.clone()), None);
}

#[test]
fn rename_node_noop_skips_undo() {
    let canvas = test_canvas();
    let mut child = WidgetNode::new(Widget::Label { text: "hi".into() });
    child.name = Some("Hero".into());
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.rename_node(&child_id, "Hero");

    assert!(
        !canvas.undo.borrow().can_undo(),
        "no-op rename must not push undo"
    );
}

#[test]
fn move_node_to_screen_transfers_subtree() {
    let canvas = test_canvas();
    // Add a second screen.
    canvas
        .project
        .update(|p| p.screens.push(Screen::new("Two")));
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.move_node_to_screen(&child_id, 1);

    let proj = canvas.project.get_untracked();
    assert!(
        proj.screens[0].root.find_node(&child_id).is_none(),
        "source screen must no longer contain the node"
    );
    assert!(
        proj.screens[1].root.find_node(&child_id).is_some(),
        "target screen must now contain the node"
    );
    assert_eq!(
        canvas.active_screen.get_untracked(),
        1,
        "active screen follows the move"
    );
    assert!(
        canvas.selection.get_untracked().contains(&child_id),
        "moved node becomes the new selection"
    );
}

#[test]
fn move_node_to_same_screen_is_noop() {
    let canvas = test_canvas();
    canvas
        .project
        .update(|p| p.screens.push(Screen::new("Two")));
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.move_node_to_screen(&child_id, 0);

    assert!(
        !canvas.undo.borrow().can_undo(),
        "same-screen move must not push undo"
    );
}

#[test]
fn move_node_to_screen_is_undoable() {
    let canvas = test_canvas();
    canvas
        .project
        .update(|p| p.screens.push(Screen::new("Two")));
    let child = WidgetNode::new(Widget::Label { text: "hi".into() });
    let child_id = child.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(child);
    canvas.project.update(|p| p.screens[0].root = root);

    canvas.move_node_to_screen(&child_id, 1);
    assert!(canvas.undo.borrow().can_undo());

    let current = canvas.project.get_untracked();
    let restored = canvas
        .undo
        .borrow_mut()
        .undo(current)
        .expect("undo returns state");
    assert!(
        restored.screens[0].root.find_node(&child_id).is_some(),
        "undo puts the node back in screen 0"
    );
    assert!(
        restored.screens[1].root.find_node(&child_id).is_none(),
        "undo removes the node from screen 1"
    );
}

#[test]
fn canvas_wrapper_forwards_spacer_percent_width_and_flex_grow() {
    use crate::description::{Dimension, Edges};
    use lumina::{Role, TextMeasurer, ViewTree};
    use lumina_ui::theme::ObsidianTheme;

    struct CharMeasurer;
    impl TextMeasurer for CharMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            _font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (text.chars().count() as f32 * 8.0, line_height)
        }
    }

    let root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
        .with_style(NodeStyle {
            padding: Some(Edges::Uniform(16.0)),
            ..Default::default()
        })
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(WidgetNode::new(Widget::Label {
                    text: "Left".into(),
                }))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Right".into(),
                    variant: ButtonVariant::Primary,
                    icon: None,
                })),
        )
        .with_child(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::TextInput {
                        placeholder: String::new(),
                        value: "Hi".into(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: false,
                        leading_icon: None,
                    })
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        ..Default::default()
                    }),
                ),
        )
        .with_child(WidgetNode::new(Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: None,
        }));

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 800.0, 600.0, &theme);
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout_with_text(1000.0, 800.0, &mut CharMeasurer)
        .expect("layout");

    let artboard_id = tree.find_view_by_key("artboard").expect("artboard");
    let ab = tree.get_bounds(artboard_id).expect("artboard bounds");
    assert!((ab.width - 800.0).abs() < 1.0);

    let mut right_btn = None;
    let mut input_rect = None;
    let mut slider_rect = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Right") {
            right_btn = tree.get_bounds(v.id());
        } else if v.a11y().role == Role::TextField {
            input_rect = tree.get_bounds(v.id());
        } else if v.a11y().role == Role::Slider {
            slider_rect = tree.get_bounds(v.id());
        }
    });

    let btn = right_btn.expect("Right button");
    assert!(
        btn.x > ab.x + 600.0,
        "Spacer must push Right button near artboard right edge, got x={} (artboard {}..{})",
        btn.x,
        ab.x,
        ab.x + ab.width
    );

    let inp = input_rect.expect("TextInput");
    assert!(
        inp.width > 700.0,
        "100% TextInput inside 100% Panel should span artboard, got width={}",
        inp.width
    );

    let sld = slider_rect.expect("Slider");
    assert!(
        sld.width > 700.0,
        "Slider should span artboard inner width, got width={}",
        sld.width
    );
}

#[test]
fn repeater_preview_copies_do_not_duplicate_selection_frame() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let checkbox = WidgetNode::new(Widget::Checkbox {
        label: "Item".into(),
        checked: false,
    });
    let checkbox_id = checkbox.id.0.clone();
    let row = WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_child(checkbox);
    let repeater = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_repeater(RepeaterBinding {
            collection: "state.items".into(),
            sample_count: 4,
            ..Default::default()
        })
        .with_child(row);
    let root = WidgetNode::new(Widget::ScrollView).with_child(repeater);

    let canvas = test_canvas();
    canvas.selection.update(|s| {
        s.insert(checkbox_id.clone());
    });
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 400.0, 300.0, &theme);
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(600.0, 400.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);

    let layer = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay layer");
    assert!(
        layer.z_index < 0,
        "selection overlay must stay beneath standard overlays (menus/modals)"
    );
    assert!(!layer.blocks_pointer);
    assert!(layer.hit_test_content);

    let mut frame_count = 0usize;
    let mut handle_count = 0usize;
    layer.tree.for_each_view(|v| {
        if let Some(k) = v.get_key() {
            if k == "selection-frame" || k.starts_with("selection-frame-") {
                frame_count += 1;
            } else if k.starts_with("handle-") {
                handle_count += 1;
            }
        }
    });
    assert_eq!(
        frame_count, 1,
        "only the editable template row should render a selection frame, not preview copies"
    );
    assert_eq!(
        handle_count, 0,
        "non-interactive corner resize handles must not be rendered"
    );

    let node_id = tree
        .find_view_by_key(&canvas_node_key(&checkbox_id))
        .expect("selected node");
    let nb = tree
        .get_rendered_bounds(node_id)
        .expect("selected node bounds");
    let frame_id = layer
        .tree
        .find_view_by_key("selection-frame")
        .expect("selection-frame");
    let fb = layer.tree.get_bounds(frame_id).expect("frame bounds");
    let expected_outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    assert!(
        (fb.x - (nb.x - expected_outset)).abs() < 0.01
            && (fb.y - (nb.y - expected_outset)).abs() < 0.01,
        "selection overlay frame must sit outset around edge-flush node without artboard/ScrollView clipping: frame={fb:?}, node={nb:?}"
    );
}

#[test]
fn selection_frame_adds_uniform_padding_around_text_area_and_handles_clear_content() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let text_area = WidgetNode::new(Widget::TextArea {
        placeholder: "Notes".into(),
        value: "Hello world".into(),
        rows: Some(3),
        spellcheck: false,
    });
    let ta_id = text_area.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_style(NodeStyle {
            padding: Some(crate::description::Edges::Uniform(16.0)),
            ..Default::default()
        })
        .with_child(text_area);

    let canvas = test_canvas();
    canvas.pan_x.set(50.0);
    canvas.pan_y.set(40.0);
    canvas.selection.update(|s| {
        s.insert(ta_id.clone());
    });

    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 400.0, 300.0, &theme);
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(600.0, 400.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);

    let node_bounds = tree
        .get_rendered_bounds(
            tree.find_view_by_key(&canvas_node_key(&ta_id))
                .expect("text area wrapper"),
        )
        .expect("text area bounds");
    let layer = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay");
    let frame_bounds = layer
        .tree
        .get_bounds(
            layer
                .tree
                .find_view_by_key("selection-frame")
                .expect("selection-frame"),
        )
        .expect("frame bounds");

    // Inner edge of the 2px border must be SELECTION_PADDING clear of every edge.
    let inner_left = frame_bounds.x + SELECTION_BORDER_WIDTH;
    let inner_top = frame_bounds.y + SELECTION_BORDER_WIDTH;
    let inner_right = frame_bounds.x + frame_bounds.width - SELECTION_BORDER_WIDTH;
    let inner_bottom = frame_bounds.y + frame_bounds.height - SELECTION_BORDER_WIDTH;
    assert!((node_bounds.x - inner_left - SELECTION_PADDING).abs() < 0.01);
    assert!((node_bounds.y - inner_top - SELECTION_PADDING).abs() < 0.01);
    assert!((inner_right - (node_bounds.x + node_bounds.width) - SELECTION_PADDING).abs() < 0.01);
    assert!((inner_bottom - (node_bounds.y + node_bounds.height) - SELECTION_PADDING).abs() < 0.01);

    // Non-interactive corner resize handles must not be drawn until widget
    // drag-resizing exists (no false affordances).
    assert!(layer.tree.find_view_by_key("handle-nw").is_none());
    assert!(layer.tree.find_view_by_key("handle-se").is_none());
}

#[test]
fn selection_overlay_tracks_zoom_viewport_clip_multi_select_and_clear() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let a = WidgetNode::new(Widget::Label { text: "A".into() });
    let b = WidgetNode::new(Widget::Label { text: "B".into() });
    let a_id = a.id.0.clone();
    let b_id = b.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_child(a)
        .with_child(b);

    let canvas = test_canvas();
    canvas.zoom.set(2.0);
    canvas.pan_x.set(30.0);
    canvas.pan_y.set(20.0);
    canvas.selection.update(|s| {
        s.insert(a_id.clone());
    });

    let theme = ObsidianTheme::new();
    let sidebar = View::new().style(Style::new().width(180.0).height_percent(100.0));
    // Overwrite the canvas root key to `"canvas"`, mirroring `workspace.rs`'s
    // `component("canvas", ...)` wrapper so viewport fallback lookup is covered.
    let canvas_view = canvas.build(&root, 300.0, 200.0, &theme).key("canvas");
    let wrapped = View::new()
        .style(
            Style::new()
                .row()
                .width_percent(100.0)
                .height_percent(100.0),
        )
        .child(sidebar)
        .child(canvas_view);
    let mut tree = ViewTree::new(wrapped).expect("workspace tree");
    tree.compute_layout(800.0, 500.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);

    let vp_bounds = tree
        .get_rendered_bounds(tree.find_view_by_key("canvas").expect("viewport"))
        .expect("viewport bounds");
    let a_bounds = tree
        .get_rendered_bounds(tree.find_view_by_key(&canvas_node_key(&a_id)).expect("a"))
        .expect("a bounds");

    let layer = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay");
    let clip_bounds = layer
        .tree
        .get_bounds(
            layer
                .tree
                .find_view_by_key("canvas-selection-clip")
                .expect("clip"),
        )
        .expect("clip bounds");
    assert!(
        (clip_bounds.x - vp_bounds.x).abs() < 0.01
            && (clip_bounds.width - vp_bounds.width).abs() < 0.01,
        "selection clip container must match canvas-viewport: clip={clip_bounds:?}, vp={vp_bounds:?}"
    );

    let frame_bounds = layer
        .tree
        .get_bounds(
            layer
                .tree
                .find_view_by_key("selection-frame")
                .expect("frame"),
        )
        .expect("frame bounds");
    let expected_outset = SELECTION_PADDING + SELECTION_BORDER_WIDTH;
    assert!(
        (frame_bounds.x - (a_bounds.x - expected_outset)).abs() < 0.01
            && (frame_bounds.width - (a_bounds.width + expected_outset * 2.0)).abs() < 0.01,
        "selection padding stays constant in logical pixels under 2x zoom: frame={frame_bounds:?}, node={a_bounds:?}"
    );

    // Multi-select renders two frames and omits corner handles.
    canvas.selection.update(|s| {
        s.insert(b_id.clone());
    });
    canvas.sync_selection_overlay(&mut tree);
    let layer = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("multi-select overlay");
    let mut frames = 0usize;
    let mut handles = 0usize;
    layer.tree.for_each_view(|v| {
        if let Some(k) = v.get_key() {
            if k == "selection-frame" || k.starts_with("selection-frame-") {
                frames += 1;
            } else if k.starts_with("handle-") {
                handles += 1;
            }
        }
    });
    assert_eq!(frames, 2);
    assert_eq!(handles, 0);

    // Clearing selection removes the overlay layer.
    canvas.selection.update(|s| s.clear());
    canvas.sync_selection_overlay(&mut tree);
    assert!(tree.overlay(SELECTION_OVERLAY_KEY).is_none());
}

#[test]
fn toggle_repeater_enables_and_disables_on_containers_only() {
    let canvas = test_canvas();
    let leaf = WidgetNode::new(Widget::Label { text: "Hi".into() });
    let leaf_id = leaf.id.0.clone();
    let stack = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(leaf);
    let stack_id = stack.id.0.clone();
    canvas.project.update(|p| {
        p.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(stack);
    });

    // Non-container is a no-op
    canvas.toggle_repeater(&leaf_id);
    assert!(
        canvas.project.get_untracked().screens[0]
            .root
            .find_node(&leaf_id)
            .unwrap()
            .repeater
            .is_none()
    );

    // Container toggles on then off
    canvas.toggle_repeater(&stack_id);
    assert!(
        canvas.project.get_untracked().screens[0]
            .root
            .find_node(&stack_id)
            .unwrap()
            .repeater
            .is_some()
    );
    canvas.toggle_repeater(&stack_id);
    assert!(
        canvas.project.get_untracked().screens[0]
            .root
            .find_node(&stack_id)
            .unwrap()
            .repeater
            .is_none()
    );
}

#[test]
fn canvas_leaf_widgets_are_inert_so_internal_children_never_intercept_hit_tests() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let leaf_nodes = vec![
        WidgetNode::new(Widget::RadioGroup {
            options: vec!["Obsidian".into(), "Frosted".into(), "High Contrast".into()],
            selected: 0,
        }),
        WidgetNode::new(Widget::Checkbox {
            label: "Design system tokens".into(),
            checked: true,
        }),
        WidgetNode::new(Widget::Toggle {
            label: "Notifications".into(),
            on: true,
        }),
        WidgetNode::new(Widget::Tabs {
            labels: vec!["General".into(), "Advanced".into()],
            active: 0,
        }),
        WidgetNode::new(Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: Some(1.0),
        }),
        WidgetNode::new(Widget::NumberInput {
            value: 42.0,
            min: Some(0.0),
            max: Some(100.0),
            step: Some(1.0),
            precision: Some(0),
        }),
        WidgetNode::new(Widget::TextArea {
            placeholder: "Notes".into(),
            value: "Hello".into(),
            rows: Some(2),
            spellcheck: false,
        }),
        WidgetNode::new(Widget::Select {
            options: vec!["One".into(), "Two".into()],
            selected: Some(0),
            placeholder: String::new(),
        }),
        WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        }),
        WidgetNode::new(Widget::Chip {
            text: "Design".into(),
            selected: false,
        }),
    ];

    let ids: Vec<(String, &'static str)> = leaf_nodes
        .iter()
        .map(|n| (n.id.0.clone(), n.widget.type_name()))
        .collect();

    // Nest inside a Panel + VStack to confirm containers stay transparent
    // for hit-testing while leaf subtrees are completely inert.
    let mut inner = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
    for node in leaf_nodes {
        inner = inner.with_child(node);
    }
    let panel = WidgetNode::new(Widget::Panel { glass: None }).with_child(inner);
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(panel);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = View::new()
        .style(
            Style::new()
                .column()
                .width_percent(100.0)
                .height_percent(100.0),
        )
        .child(canvas.build(&root, 400.0, 900.0, &theme));
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(600.0, 1000.0).expect("layout");

    for (id, type_name) in ids {
        let wrapper_id = tree
            .find_view_by_key(&canvas_node_key(&id))
            .expect("leaf wrapper");
        let bounds = tree
            .get_rendered_bounds(wrapper_id)
            .expect("leaf wrapper bounds");
        assert!(
            bounds.width > 0.0 && bounds.height > 0.0,
            "{type_name} should lay out with positive size: {bounds:?}"
        );

        // Sample interior points (including near left/top where radio circles,
        // checkbox boxes, and tabs sit, and near bottom-right where steppers
        // and textarea resize grips sit).
        for &(fx, fy) in &[
            (0.1, 0.2),
            (0.5, 0.5),
            (0.9, 0.8),
            (0.15, 0.5),
            (0.15, 0.85),
        ] {
            let px = bounds.x + bounds.width * fx;
            let py = bounds.y + bounds.height * fy;
            let hit = tree.node_at(px, py);
            assert_eq!(
                hit,
                Some(wrapper_id),
                "{type_name} at ({px:.1}, {py:.1}) hit internal child {hit:?} instead of canvas wrapper {wrapper_id:?}"
            );
        }
    }
}

#[test]
fn selection_overlay_shows_tooltip_and_validation_badges_and_error_preview() {
    use crate::description::{TooltipConfig, ValidationRule, ValidationType};

    let input = WidgetNode::new(Widget::TextInput {
        placeholder: "Email".into(),
        value: String::new(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    })
    .with_tooltip(TooltipConfig::new("Enter email"))
    .with_validation(vec![ValidationRule::new(
        ValidationType::Required,
        "Email is required",
    )]);
    let input_id = input.id.0.clone();

    let mut project = Project::new("BadgeTest");
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(input);

    let proj_sig = Signal::new(project.clone());
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let canvas = CanvasState::new(proj_sig, active_screen, undo, ToastHost::new());
    canvas.selection.update(|s| {
        s.insert(input_id.clone());
    });

    let theme = test_theme();
    let view = View::new()
        .style(Style::new().column().width(600.0).height(500.0))
        .child(canvas.build(&project.screens[0].root, 400.0, 300.0, &theme));
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(600.0, 500.0).expect("layout");

    // Design mode must NOT attach hover Tooltip overlays on the canvas.
    let tooltip_regs = tree
        .query_user_data::<lumina_ui::overlay::OverlayRegistration>()
        .filter(|(_, _, r, _)| matches!(r, lumina_ui::overlay::OverlayRegistration::Tooltip(_)))
        .count();
    assert_eq!(
        tooltip_regs, 0,
        "design canvas must not render hover tooltips"
    );

    // Selection overlay must display both tooltip and validation indicator badges.
    canvas.sync_selection_overlay(&mut tree);
    let overlay = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay");
    assert!(
        overlay
            .tree
            .find_view_by_key("selection-badge-tooltip")
            .is_some(),
        "tooltip badge should appear on selection frame"
    );
    assert!(
        overlay
            .tree
            .find_view_by_key("selection-badge-validation")
            .is_some(),
        "validation badge should appear on selection frame"
    );

    // Enabling design-time error preview renders the error message text on the canvas.
    canvas.error_preview_nodes.update(|s| {
        s.insert(input_id.clone());
    });
    let err_view = canvas.build(&project.screens[0].root, 400.0, 300.0, &theme);
    let err_tree = ViewTree::new(err_view).expect("err tree");
    let mut saw_error_msg = false;
    err_tree.for_each_view(|v| {
        if v.text_content()
            .is_some_and(|t| t.text == "Email is required")
        {
            saw_error_msg = true;
        }
    });
    assert!(
        saw_error_msg,
        "error-state preview toggle should show validation error text on canvas"
    );
}

#[test]
fn overlay_screen_canvas_composites_underneath_scrim_and_chrome() {
    let mut project = Project::new("OverlayCanvas");
    project.screens[0].width = 400.0;
    project.screens[0].height = 600.0;

    // Modal overlay screen with explicit max_width
    let mut modal = Screen::new_overlay(
        "SettingsModal",
        ScreenPresentation::Modal {
            max_width: Some(300.0),
            max_height: Some(240.0),
        },
    );
    modal.width = 400.0;
    modal.height = 600.0;

    // Sheet overlay screen with fixed 260px height + grabber
    let mut sheet = Screen::new_overlay(
        "FilterSheet",
        ScreenPresentation::Sheet {
            detent: Some(SheetDetent::Height(260.0)),
            grabber: true,
        },
    );
    sheet.width = 400.0;
    sheet.height = 600.0;

    // Drawer overlay screen on trailing edge, 220px wide
    let mut drawer = Screen::new_overlay(
        "NavDrawer",
        ScreenPresentation::Drawer {
            edge: DrawerEdgeKind::Trailing,
            size: 220.0,
        },
    );
    drawer.width = 400.0;
    drawer.height = 600.0;

    project.screens.extend([modal, sheet, drawer]);
    let proj_sig = Signal::new(project);
    let active_screen = Signal::new(1);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let canvas = CanvasState::new(proj_sig, active_screen.clone(), undo, ToastHost::new());

    // 1. Modal composites dimmed underneath + scrim + centered 300x240 chrome + resize handles.
    let mut tree = ViewTree::new(canvas.build_active()).expect("modal tree");
    tree.compute_layout(800.0, 800.0).expect("modal layout");
    assert!(tree.find_view_by_key("overlay-underneath").is_some());
    assert!(tree.find_view_by_key("overlay-scrim").is_some());
    assert!(tree.find_view_by_key("overlay-resize-modal-w").is_some());
    assert!(tree.find_view_by_key("overlay-resize-modal-h").is_some());
    let chrome_id = tree
        .find_view_by_key("overlay-chrome")
        .expect("modal chrome");
    let cb = tree.get_bounds(chrome_id).expect("modal chrome bounds");
    assert!((cb.width - 300.0).abs() < 1.0, "modal width={}", cb.width);
    assert!(
        (cb.height - 240.0).abs() < 1.0,
        "modal height={}",
        cb.height
    );

    // 2. Sheet anchors at bottom of 600px artboard with height 260px and grabber.
    active_screen.set(2);
    let mut tree = ViewTree::new(canvas.build_active()).expect("sheet tree");
    tree.compute_layout(800.0, 800.0).expect("sheet layout");
    assert!(tree.find_view_by_key("overlay-sheet-grabber").is_some());
    assert!(tree.find_view_by_key("overlay-resize-sheet-h").is_some());
    let chrome_id = tree
        .find_view_by_key("overlay-chrome")
        .expect("sheet chrome");
    let sb = tree.get_bounds(chrome_id).expect("sheet bounds");
    assert!((sb.width - 400.0).abs() < 1.0, "sheet width={}", sb.width);
    assert!(
        (sb.height - 260.0).abs() < 1.0,
        "sheet height={}",
        sb.height
    );

    // 3. Trailing drawer anchors at right edge with width 220px.
    active_screen.set(3);
    let mut tree = ViewTree::new(canvas.build_active()).expect("drawer tree");
    tree.compute_layout(800.0, 800.0).expect("drawer layout");
    assert!(
        tree.find_view_by_key("overlay-resize-drawer-size")
            .is_some()
    );
    let chrome_id = tree
        .find_view_by_key("overlay-chrome")
        .expect("drawer chrome");
    let db = tree.get_bounds(chrome_id).expect("drawer bounds");
    assert!((db.width - 220.0).abs() < 1.0, "drawer width={}", db.width);
    assert!(
        (db.height - 600.0).abs() < 1.0,
        "drawer height={}",
        db.height
    );
}

#[test]
fn overlay_modal_chrome_and_scrim_lift_above_underneath_screen_text() {
    let mut project = crate::workspace::sample_project();
    let mut modal = Screen::new_overlay(
        "BigModal",
        ScreenPresentation::Modal {
            max_width: Some(600.0),
            max_height: Some(580.0),
        },
    );
    modal.width = project.screens[0].width;
    modal.height = project.screens[0].height;
    let modal_idx = project.screens.len();
    project.screens.push(modal);

    let proj_sig = Signal::new(project);
    let active_screen = Signal::new(modal_idx);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let canvas = CanvasState::new(proj_sig, active_screen, undo, ToastHost::new());

    struct StubTextMeasurer;
    impl lumina::TextMeasurer for StubTextMeasurer {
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

    let root = View::new()
        .style(Style::new().column().size(1200.0, 900.0))
        .child(canvas.build_active());
    let mut tree = ViewTree::new(root).expect("modal tree");
    tree.compute_layout_with_text(1200.0, 900.0, &mut StubTextMeasurer)
        .expect("modal layout");

    let underneath_style = tree
        .find_view_by_key("overlay-underneath")
        .and_then(|id| tree.get_style(id))
        .expect("overlay-underneath");
    assert!(
        underneath_style.subtree_opacity < 1.0,
        "underlying screen must use subtree_opacity so its children dim"
    );

    let scrim_z = tree
        .find_view_by_key("overlay-scrim")
        .and_then(|id| tree.get_style(id))
        .expect("overlay-scrim")
        .z_index;
    let host_z = tree
        .find_view_by_key("overlay-modal-host")
        .and_then(|id| tree.get_style(id))
        .expect("overlay-modal-host")
        .z_index;
    assert!(
        scrim_z > 10.0,
        "scrim must lift above underlying screen text and widgets: {scrim_z}"
    );
    assert!(
        host_z > scrim_z,
        "modal chrome must lift above scrim: host={host_z} scrim={scrim_z}"
    );

    // Verify in the generated clipped scene that underlying Taskflow labels
    // sit strictly below the modal card's quad z-index.
    let interaction = lumina::InteractionContext::new();
    let scene = tree.generate_clipped_scene_uncached(&interaction, 0.0);
    let kpi_texts: Vec<_> = scene
        .text
        .iter()
        .filter(|t| {
            matches!(
                t.text.as_str(),
                "Tasks Completed" | "Sprint Progress" | "On Track" | "73%"
            )
        })
        .collect();
    assert!(
        !kpi_texts.is_empty(),
        "expected underlying KPI labels in scene"
    );
    for item in &kpi_texts {
        assert!(
            item.z_index < scrim_z,
            "underlying text {:?} at z={} must stay below scrim z={scrim_z}",
            item.text,
            item.z_index
        );
        assert!(
            item.z_index < host_z,
            "underlying text {:?} at z={} must stay below modal z={host_z}",
            item.text,
            item.z_index
        );
    }
}

#[test]
fn overlay_artboard_glass_themes_blur_without_glass_on_glass() {
    use crate::description::{AppTheme, AppearanceMode, ScreenPresentation};

    for app_theme in [AppTheme::GlassLight, AppTheme::GlassDark] {
        let mut project = Project::new("GlassOverlayArtboard");
        project.appearance_mode = AppearanceMode::Single;
        project.app_theme = app_theme.clone();

        let panel_modal = Screen::new_overlay("PanelModal", ScreenPresentation::modal());
        let bare_modal = Screen {
            name: "BareModal".to_string(),
            root: WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(WidgetNode::new(
                Widget::Label {
                    text: "Bare body".to_string(),
                },
            )),
            presentation: ScreenPresentation::modal(),
            ..Screen::new("BareModal")
        };
        let sheet = Screen::new_overlay("FilterSheet", ScreenPresentation::sheet());
        project.screens.extend([panel_modal, bare_modal, sheet]);

        let proj_sig = Signal::new(project);
        let active_screen = Signal::new(1);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(proj_sig, active_screen.clone(), undo, ToastHost::new());

        // 1. Panel-rooted modal: overlay-chrome omits synthetic surface so the
        //    root Panel is the single blurred surface.
        let mut tree = ViewTree::new(canvas.build_active()).expect("panel modal tree");
        tree.compute_layout(800.0, 800.0)
            .expect("panel modal layout");
        let chrome_id = tree.find_view_by_key("overlay-chrome").expect("chrome");
        let chrome_style = tree.get_style(chrome_id).expect("chrome style");
        assert!(
            chrome_style.background.alpha() == 0.0 && chrome_style.inline_material.is_none(),
            "{app_theme:?}: Panel-rooted modal chrome must not stack a second glass surface"
        );
        let mut has_panel_blur = false;
        tree.for_each_view(|v| {
            if v.id() != chrome_id
                && tree
                    .get_style(v.id())
                    .and_then(|s| s.inline_material.as_deref())
                    .is_some_and(|m| m.quad().backdrop_blur_enabled())
            {
                has_panel_blur = true;
            }
        });
        assert!(
            has_panel_blur,
            "{app_theme:?}: Panel-rooted modal must render a backdrop-blurred Panel"
        );

        // 2. Bare VStack modal: overlay-chrome supplies the dialog glass material.
        active_screen.set(2);
        let mut tree = ViewTree::new(canvas.build_active()).expect("bare modal tree");
        tree.compute_layout(800.0, 800.0)
            .expect("bare modal layout");
        let bare_chrome = tree
            .get_style(
                tree.find_view_by_key("overlay-chrome")
                    .expect("bare chrome"),
            )
            .expect("bare chrome style");
        assert_eq!(bare_chrome.background, Color::TRANSPARENT);
        assert!(
            bare_chrome
                .inline_material
                .as_deref()
                .is_some_and(|m| m.quad().backdrop_blur_enabled()),
            "{app_theme:?}: bare modal overlay-chrome must carry backdrop blur"
        );

        // 3. Sheet: overlay-chrome supplies the dialog glass material.
        active_screen.set(3);
        let mut tree = ViewTree::new(canvas.build_active()).expect("sheet tree");
        tree.compute_layout(800.0, 800.0).expect("sheet layout");
        let sheet_chrome = tree
            .get_style(
                tree.find_view_by_key("overlay-chrome")
                    .expect("sheet chrome"),
            )
            .expect("sheet chrome style");
        assert_eq!(sheet_chrome.background, Color::TRANSPARENT);
        assert!(
            sheet_chrome
                .inline_material
                .as_deref()
                .is_some_and(|m| m.quad().backdrop_blur_enabled()),
            "{app_theme:?}: sheet overlay-chrome must carry backdrop blur"
        );
    }
}

#[test]
fn canvas_node_states_switch_isolate_and_layout_switcher() {
    let mut proj = Project::new("CanvasStates");
    let card = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_name("Task Card")
        .with_child(WidgetNode::new(Widget::Label {
            text: "Default body".into(),
        }));
    let card_id = card.id.0.clone();
    proj.screens[0].root.children.push(card);

    let project = Signal::new(proj);
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let canvas = CanvasState::new(project.clone(), active_screen, undo, ToastHost::new());

    // Add "loading" state — clones default, activates "loading", selects variant root.
    assert!(canvas.add_node_state(&card_id, "loading").is_ok());
    assert_eq!(
        canvas
            .active_states
            .get_untracked()
            .get(&card_id)
            .map(String::as_str),
        Some("loading")
    );
    let loading_root_id = project.get_untracked().screens[0]
        .root
        .find_node(&card_id)
        .unwrap()
        .states["loading"]
        .id
        .0
        .clone();
    assert!(canvas.selection.get_untracked().contains(&loading_root_id));

    // Build canvas & verify switcher pill + active variant root render and lay out cleanly.
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
    tree.compute_layout(900.0, 700.0).expect("canvas layout");
    assert!(tree.find_view_by_key("canvas-state-switcher").is_some());
    assert!(tree.find_view_by_key("canvas-state-pill-default").is_some());
    assert!(tree.find_view_by_key("canvas-state-pill-loading").is_some());
    assert!(
        tree.find_view_by_key(&canvas_node_key(&loading_root_id))
            .is_some(),
        "active loading variant must render in place of default"
    );
    let sw_bounds = tree
        .get_bounds(tree.find_view_by_key("canvas-state-switcher").unwrap())
        .expect("switcher bounds");
    assert!(
        sw_bounds.width > 40.0 && sw_bounds.height >= 24.0,
        "unexpected switcher bounds: {sw_bounds:?}"
    );

    // State isolation: Delete on state variant root is refused (does not remove state).
    canvas.delete_selected();
    assert!(
        project.get_untracked().screens[0]
            .root
            .find_node(&loading_root_id)
            .is_some()
    );

    // Rename state updates active_states map; invalid name rejected.
    assert!(
        canvas
            .rename_node_state(&card_id, "loading", "123bad")
            .is_err()
    );
    assert!(
        canvas
            .rename_node_state(&card_id, "loading", "fetching")
            .is_ok()
    );
    assert_eq!(
        canvas
            .active_states
            .get_untracked()
            .get(&card_id)
            .map(String::as_str),
        Some("fetching")
    );

    // Switching to Default restores card_id selection.
    canvas.set_node_state(&card_id, None);
    assert!(!canvas.active_states.get_untracked().contains_key(&card_id));
    assert!(canvas.selection.get_untracked().contains(&card_id));

    // Removing state cleans up states map.
    canvas.remove_node_state(&card_id, "fetching");
    assert!(
        !project.get_untracked().screens[0]
            .root
            .find_node(&card_id)
            .unwrap()
            .has_states()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn image_widget_matches_intrinsic_bounds_and_resizes_inner_view_when_style_changes() {
    let tmp = std::env::temp_dir().join(format!(
        "lumina-builder-canvas-img-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&tmp).unwrap();
    let img_path = tmp.join("wide.svg");
    std::fs::write(
        &img_path,
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 240 120\"><rect width=\"240\" height=\"120\" fill=\"#3b82f6\"/></svg>",
    )
    .unwrap();

    let mut proj = Project::new("ImageBounds");
    let img_node = WidgetNode::new(Widget::Image {
        source: img_path.to_string_lossy().into_owned(),
        fit: Some(crate::description::ImageFit::Contain),
        alt: "Wide".into(),
        tint: None,
        corner_radius: None,
        playing: true,
        loop_mode: None,
    });
    let img_id = img_node.id.0.clone();
    proj.screens[0].root.children.push(img_node);

    let project = Signal::new(proj);
    let active_screen = Signal::new(0usize);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let canvas = CanvasState::new(project.clone(), active_screen, undo, toasts);
    let node_key = canvas_node_key(&img_id);

    fn find_first_child_id(view: &View, target: lumina::ViewId) -> Option<lumina::ViewId> {
        if view.id() == target {
            return view.child_views().first().map(View::id);
        }
        for child in view.child_views() {
            if let Some(found) = find_first_child_id(child, target) {
                return Some(found);
            }
        }
        None
    }

    // 1. Unsized image matches its intrinsic 240x120 dimensions on BOTH wrapper and inner image.
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
    tree.compute_layout(900.0, 700.0).expect("canvas layout");
    let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
    let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
    let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
    let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
    assert!(
        (wrapper_bounds.width - 240.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!(
        (wrapper_bounds.height - 120.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!((inner_bounds.width - 240.0).abs() < 0.5, "{inner_bounds:?}");
    assert!(
        (inner_bounds.height - 120.0).abs() < 0.5,
        "{inner_bounds:?}"
    );

    // 2. Shrinking width to 80px (with height 120px) resizes the inner image to 80x120 with Contain.
    project.update(|p| {
        let n = p.screens[0].root.find_node_mut(&img_id).unwrap();
        n.style.width = Some(Dimension::Px(80.0));
        n.style.height = Some(Dimension::Px(120.0));
    });
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree resized");
    tree.compute_layout(900.0, 700.0)
        .expect("canvas layout resized");
    let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
    let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
    let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
    let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
    assert!(
        (wrapper_bounds.width - 80.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!(
        (wrapper_bounds.height - 120.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!((inner_bounds.width - 80.0).abs() < 0.5, "{inner_bounds:?}");
    assert!(
        (inner_bounds.height - 120.0).abs() < 0.5,
        "{inner_bounds:?}"
    );
    assert_eq!(
        tree.get_style(inner_id)
            .expect("inner style")
            .image_fit_val(),
        lumina::ImageFit::Contain
    );

    // 3. Setting only width=100px (height=None) scales height proportionally to 50px (2:1 aspect).
    project.update(|p| {
        let n = p.screens[0].root.find_node_mut(&img_id).unwrap();
        n.style.width = Some(Dimension::Px(100.0));
        n.style.height = None;
    });
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree aspect");
    tree.compute_layout(900.0, 700.0)
        .expect("canvas layout aspect");
    let wrapper_id = tree.find_view_by_key(&node_key).expect("wrapper");
    let wrapper_bounds = tree.get_bounds(wrapper_id).expect("wrapper bounds");
    let inner_id = find_first_child_id(tree.root(), wrapper_id).expect("inner view");
    let inner_bounds = tree.get_bounds(inner_id).expect("inner bounds");
    assert!(
        (wrapper_bounds.width - 100.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!(
        (wrapper_bounds.height - 50.0).abs() < 0.5,
        "{wrapper_bounds:?}"
    );
    assert!((inner_bounds.width - 100.0).abs() < 0.5, "{inner_bounds:?}");
    assert!((inner_bounds.height - 50.0).abs() < 0.5, "{inner_bounds:?}");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn multi_artboard_renders_each_size_class_independently() {
    let mut proj = Project::new("MultiArtboard");
    proj.artboards = vec![
        Artboard::new("Desktop", 880.0, 620.0),
        Artboard::new("Mobile", 390.0, 844.0),
    ];

    // Row on Regular/Expanded, Column on Compact, with a sidebar hidden on Compact.
    let mut sidebar = WidgetNode::new(Widget::Panel { glass: None });
    sidebar.style.width = Some(Dimension::Px(200.0));
    sidebar.style.height = Some(Dimension::Px(100.0));
    sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
        ov.hidden = Some(true);
    });
    let sidebar_id = sidebar.id.0.clone();

    let mut card = WidgetNode::new(Widget::Panel { glass: None });
    card.style.width = Some(Dimension::Px(120.0));
    card.style.height = Some(Dimension::Px(60.0));
    let card_id = card.id.0.clone();

    let mut row = WidgetNode::new(Widget::HStack { gap: Some(12.0) })
        .with_child(sidebar)
        .with_child(card);
    row.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
        ov.direction = Some(crate::description::StackDirection::Vertical);
    });
    proj.screens[0].root = row;

    let project = Signal::new(proj);
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let canvas = CanvasState::new(project, active_screen, undo, toasts);

    // Active artboard = 0 (Desktop, Regular): sidebar is visible, row is horizontal.
    let mut tree = ViewTree::new(canvas.build_active()).expect("multi-artboard tree");
    tree.compute_layout(1600.0, 1000.0)
        .expect("multi-artboard layout");

    let desktop_ab = tree.find_view_by_key("artboard").expect("active artboard");
    let mobile_ab = tree
        .find_view_by_key("artboard-1")
        .expect("second artboard");
    let db = tree.get_bounds(desktop_ab).expect("desktop bounds");
    let mb = tree.get_bounds(mobile_ab).expect("mobile bounds");
    assert!((db.width - 880.0).abs() < 1.0, "{db:?}");
    assert!((mb.width - 390.0).abs() < 1.0, "{mb:?}");
    assert!(
        mb.x >= db.x + db.width + 60.0,
        "mobile artboard should sit to the right of desktop with gap: desktop={db:?} mobile={mb:?}"
    );

    // Sidebar is rendered on Desktop (active artboard 0) with width 200
    let sb_desktop = tree
        .find_view_by_key(&canvas_node_key(&sidebar_id))
        .expect("sidebar on desktop");
    let sb_bounds = tree.get_bounds(sb_desktop).expect("sidebar bounds");
    assert!((sb_bounds.width - 200.0).abs() < 1.0, "{sb_bounds:?}");

    // Sidebar is hidden on Mobile (inactive artboard 1): no wrapper key for it on artboard 1
    assert!(
        tree.find_view_by_key(&format!("canvas-ab-1-node-{sidebar_id}"))
            .is_none(),
        "Compact-hidden sidebar must not render on Mobile artboard"
    );
    // Card still renders on Mobile artboard
    assert!(
        tree.find_view_by_key(&format!("canvas-ab-1-node-{card_id}"))
            .is_some(),
        "Card should render on Mobile artboard"
    );

    // Flip orientation swaps active artboard dimensions
    canvas.flip_active_artboard_orientation();
    let (_, ab_after, _) = canvas.active_artboard_info().expect("active ab");
    assert!((ab_after.width - 620.0).abs() < 0.5);
    assert!((ab_after.height - 880.0).abs() < 0.5);
}

#[test]
fn repeater_selection_badge_and_sample_data_preview_count() {
    let lbl = WidgetNode::new(Widget::Label {
        text: "Static".into(),
    })
    .with_binding("text", "row.title");
    let lbl_id = lbl.id.0.clone();
    let rep = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
        .with_repeater(RepeaterBinding {
            collection: "state.rows".into(),
            item_var: "row".into(),
            key: Some("id".into()),
            sample_data: Some(vec![
                serde_json::json!({ "id": 1, "title": "Alpha" }),
                serde_json::json!({ "id": 2, "title": "Beta" }),
                serde_json::json!({ "id": 3, "title": "Gamma" }),
            ]),
            sample_count: 3,
        })
        .with_child(lbl);
    let rep_id = rep.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(rep.clone());

    let canvas = test_canvas();
    canvas.project.update(|p| p.screens[0].root = root.clone());
    let theme = test_theme();
    assert_eq!(canvas.render_children(&rep, &theme).len(), 3);

    // Dialing sample_count down from 3 -> 2 updates the canvas copy count immediately.
    let mut rep_two = rep.clone();
    rep_two.repeater.as_mut().unwrap().sample_count = 2;
    assert_eq!(canvas.render_children(&rep_two, &theme).len(), 2);

    canvas.selection.update(|s| {
        s.insert(rep_id);
    });
    let view = canvas.build(&root, 400.0, 300.0, &theme);
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(600.0, 400.0).expect("layout");
    // Preview copies (rep-0-*, rep-1-*) must use subtree_opacity 0.6 so children dim.
    let copy1_style = tree
        .find_view_by_key(&format!("rep-0-{lbl_id}"))
        .and_then(|id| tree.get_style(id))
        .expect("first preview copy");
    assert!(
        (copy1_style.subtree_opacity - 0.6).abs() < 1e-4,
        "expected preview copy subtree_opacity 0.6, got {}",
        copy1_style.subtree_opacity
    );
    canvas.sync_selection_overlay(&mut tree);
    struct StubMeasurer;
    impl lumina::TextMeasurer for StubMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            (text.chars().count() as f32 * font_size * 0.6, line_height)
        }
    }
    assert!(
        tree.layout_pending_overlays_with_text(600.0, 400.0, &mut StubMeasurer)
            .expect("overlay text layout"),
        "sync_selection_overlay must mark overlay pending text layout"
    );
    let layer = tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay");
    let (_, badge_bounds) = layer
        .tree
        .view_by_key("selection-badge-repeater")
        .expect("selecting a repeater container must render its ×N badge");
    let (_, text_bounds) = layer
        .tree
        .view_by_key("selection-badge-repeater-label")
        .expect("repeater badge label");
    let pill_center = badge_bounds.x + badge_bounds.width * 0.5;
    let text_center = text_bounds.x + text_bounds.width * 0.5;
    assert!(
        (pill_center - text_center).abs() < 0.5,
        "×N label must be centered inside pill: pill={badge_bounds:?}, text={text_bounds:?}"
    );
}

#[test]
fn apply_node_style_supports_per_edge_borders_on_style_and_material() {
    use crate::description::{BorderColors, ColorValue, Edges};

    let left_only = NodeStyle {
        border_width: Some(Edges::Individual {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 5.0,
        }),
        border_color: Some(BorderColors::Individual {
            top: None,
            right: None,
            bottom: None,
            left: Some(ColorValue::hex("#3B82F6")),
        }),
        ..NodeStyle::default()
    };

    // On a view that starts with a 1px theme border, left-only clears T/R/B.
    let tokens = crate::tokens::ResolvedTokens::default();
    let base = View::new()
        .key("per-edge-style")
        .style(Style::new().border(1.0, Color::WHITE));
    let styled = apply_node_style(base, &left_only, None, true, &tokens);
    let tree = ViewTree::new(styled).expect("styled tree");
    let vid = tree.find_view_by_key("per-edge-style").expect("view");
    let st = tree.get_style(vid).expect("style");
    assert_eq!(st.border_widths(), [0.0, 0.0, 0.0, 5.0]);
    assert_eq!(st.border_edges()[3], Some((5.0, Color::hex(0x3B82F6))));

    // On a material that starts with a 1px uniform border, left-only clears T/R/B too.
    let mat = lumina::Material::new().border(1.0, Color::WHITE);
    let styled_mat = apply_node_style(
        View::new().key("per-edge-mat"),
        &left_only,
        Some(mat),
        true,
        &tokens,
    );
    let mat_tree = ViewTree::new(styled_mat).expect("mat tree");
    let mvid = mat_tree.find_view_by_key("per-edge-mat").expect("view");
    let mst = mat_tree.get_style(mvid).expect("style");
    assert_eq!(mst.border_widths(), [0.0, 0.0, 0.0, 5.0]);
}

#[test]
fn focus_overlay_syncs_badges_steps_selection_and_clears_when_toggled_off() {
    let mut proj = Project::new("Focus Overlay Test");
    let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
    let heading = WidgetNode::new(Widget::Label {
        text: "Header".into(),
    });
    let first_btn = WidgetNode::new(Widget::Button {
        text: "First".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let first_id = first_btn.id.0.clone();
    let input = WidgetNode::new(Widget::TextInput {
        placeholder: "Search".into(),
        value: String::new(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    });
    let input_id = input.id.0.clone();
    let second_btn = WidgetNode::new(Widget::Button {
        text: "Done".into(),
        variant: ButtonVariant::Secondary,
        icon: None,
    });
    let second_id = second_btn.id.0.clone();
    root.children = vec![heading, first_btn, input, second_btn];
    proj.screens[0].root = root;

    let canvas = CanvasState::new(
        Signal::new(proj),
        Signal::new(0),
        Rc::new(RefCell::new(UndoStack::new())),
        ToastHost::new(),
    );

    // Off by default: neither HUD nor overlay layer is mounted.
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree");
    tree.compute_layout(800.0, 600.0).expect("layout");
    canvas.sync_focus_overlay(&mut tree);
    assert!(
        tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .is_none()
    );
    assert!(tree.find_view_by_key("canvas-focus-hud").is_none());

    // Turn on: HUD renders inside viewport and overlay layer shows 3 badges.
    canvas.toggle_focus_overlay();
    assert!(canvas.focus_overlay.get_untracked());
    let mut tree = ViewTree::new(canvas.build_active()).expect("canvas tree on");
    tree.compute_layout(800.0, 600.0).expect("layout on");
    canvas.sync_focus_overlay(&mut tree);
    assert!(tree.find_view_by_key("canvas-focus-hud").is_some());
    let layer = tree
        .overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
        .expect("focus overlay layer mounted");
    assert!(layer.tree.find_view_by_key("focus-badge-0-1").is_some());
    assert!(layer.tree.find_view_by_key("focus-badge-0-2").is_some());
    assert!(layer.tree.find_view_by_key("focus-badge-0-3").is_some());
    assert!(layer.tree.find_view_by_key("focus-badge-0-4").is_none());

    // Stepping forward wraps 1 -> 2 -> 3 -> 1, backward wraps 1 -> 3.
    canvas.step_focus_stop(false);
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([first_id.clone()])
    );
    canvas.step_focus_stop(false);
    assert_eq!(canvas.selection.get_untracked(), HashSet::from([input_id]));
    canvas.step_focus_stop(false);
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([second_id.clone()])
    );
    canvas.step_focus_stop(false);
    assert_eq!(canvas.selection.get_untracked(), HashSet::from([first_id]));
    canvas.step_focus_stop(true);
    assert_eq!(canvas.selection.get_untracked(), HashSet::from([second_id]));

    // Turn off: overlay layer is removed cleanly.
    canvas.set_focus_overlay(false);
    canvas.sync_focus_overlay(&mut tree);
    assert!(
        tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .is_none()
    );
}

#[test]
fn focus_overlay_passes_pointer_events_to_hud_buttons_and_canvas_widgets() {
    use lumina::{InteractionContext, PointerEvent, PointerEventKind};

    let mut proj = Project::new("Focus Clicks");
    let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
    let btn1 = WidgetNode::new(Widget::Button {
        text: "First".into(),
        variant: crate::description::ButtonVariant::Primary,
        icon: None,
    });
    let btn1_id = btn1.id.0.clone();
    let btn2 = WidgetNode::new(Widget::Button {
        text: "Second".into(),
        variant: crate::description::ButtonVariant::Secondary,
        icon: None,
    });
    let btn2_id = btn2.id.0.clone();
    root.children = vec![btn1, btn2];
    proj.screens[0].root = root;

    let canvas = CanvasState::new(
        Signal::new(proj),
        Signal::new(0),
        Rc::new(RefCell::new(UndoStack::new())),
        ToastHost::new(),
    );
    canvas.set_focus_overlay(true);

    let root_view = View::new()
        .style(Style::new().size(800.0, 600.0).column())
        .child(canvas.build_active());
    let mut tree = ViewTree::new(root_view).expect("canvas tree");
    tree.compute_layout(800.0, 600.0).expect("layout");
    canvas.sync_focus_overlay(&mut tree);
    assert!(
        tree.overlay(crate::focus_overlay::FOCUS_OVERLAY_KEY)
            .is_some()
    );

    let mut ctx = InteractionContext::new();
    let click_key = |tree: &mut ViewTree, ctx: &mut InteractionContext, key: &str| {
        let vid = tree.find_view_by_key(key).expect(key);
        let b = tree.get_rendered_bounds(vid).expect("bounds");
        let ev = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
        tree.handle_pointer_event(ctx, ev, PointerEventKind::Down);
        tree.handle_pointer_event(ctx, ev, PointerEventKind::Up);
    };

    // 1. Clicking a canvas widget passes through the focus overlay layer.
    click_key(&mut tree, &mut ctx, &canvas_node_key(&btn2_id));
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([btn2_id.clone()]),
        "clicking canvas widget must work while focus overlay is active"
    );

    // 2. Clicking the HUD Next button steps focus order (btn2 -> wraps to btn1).
    click_key(&mut tree, &mut ctx, "focus-hud-next");
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([btn1_id.clone()]),
        "clicking focus-hud-next must step selection"
    );

    // 3. Clicking the HUD Prev button steps focus order back (btn1 -> btn2).
    click_key(&mut tree, &mut ctx, "focus-hud-prev");
    assert_eq!(
        canvas.selection.get_untracked(),
        HashSet::from([btn2_id]),
        "clicking focus-hud-prev must step selection backward"
    );

    // 4. Clicking the HUD Close button dismisses the focus overlay mode.
    click_key(&mut tree, &mut ctx, "focus-hud-close");
    assert!(
        !canvas.focus_overlay.get_untracked(),
        "clicking focus-hud-close must exit focus overlay mode"
    );
}

#[test]
fn lint_overlay_renders_clickable_badge_and_clears_after_fix() {
    use crate::description::ColorValue;
    use lumina::{InteractionContext, PointerEvent, PointerEventKind};
    let mut proj = Project::new("Lint Overlay Test");
    proj.appearance_mode = crate::description::AppearanceMode::Single;
    let bad = WidgetNode::new(Widget::Label {
        text: "Faint".into(),
    })
    .with_name("Faint Label")
    .with_style(NodeStyle {
        text_color: Some(ColorValue("#F2F2F2".into())),
        background: Some(ColorValue("#FFFFFF".into())),
        ..Default::default()
    });
    let bad_id = bad.id.0.clone();
    proj.screens[0].root.children.push(bad);

    let clicked = Rc::new(RefCell::new(None::<String>));
    let clicked_cb = clicked.clone();
    let project = Signal::new(proj);
    let canvas = CanvasState::new(
        project.clone(),
        Signal::new(0),
        Rc::new(RefCell::new(UndoStack::new())),
        ToastHost::new(),
    )
    .with_on_lint_badge_click(move |id| *clicked_cb.borrow_mut() = Some(id));

    let view = View::new()
        .style(Style::new().width(900.0).height(640.0).column())
        .child(canvas.build_active());
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(900.0, 640.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);
    canvas.sync_lint_overlay(&mut tree);

    let overlay = tree
        .overlay(LINT_OVERLAY_KEY)
        .expect("lint overlay layer should exist for contrast error");
    let badge_key = format!("lint-badge-{bad_id}");
    let badge_vid = overlay
        .tree
        .find_view_by_key(&badge_key)
        .expect("badge should exist for flagged node");
    let b = overlay
        .tree
        .get_rendered_bounds(badge_vid)
        .expect("badge bounds");
    assert!(
        b.width >= 16.0 && b.height >= 16.0,
        "badge collapsed: {b:?}"
    );
    let hit_in_overlay = overlay
        .tree
        .node_at(b.x + b.width * 0.5, b.y + b.height * 0.5);
    assert_eq!(
        hit_in_overlay,
        Some(badge_vid),
        "badge not hit in overlay! b={b:?}, cached={:?}, clip={:?}",
        overlay.tree.cached_bounds(),
        overlay
            .tree
            .find_view_by_key("canvas-lint-clip")
            .and_then(|id| overlay.tree.get_rendered_bounds(id))
    );

    let mut ctx = InteractionContext::new();
    let ev = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
    tree.handle_pointer_event(&mut ctx, ev, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, ev, PointerEventKind::Up);
    assert_eq!(clicked.borrow().as_deref(), Some(bad_id.as_str()));
    assert!(canvas.selection.get_untracked().contains(&bad_id));

    // Fix the contrast and re-sync: overlay must clear.
    project.update(|p| {
        if let Some(n) = p.screens[0].root.find_node_mut(&bad_id) {
            n.style.text_color = Some(ColorValue("#111111".into()));
        }
    });
    canvas.sync_lint_overlay(&mut tree);
    assert!(
        tree.overlay(LINT_OVERLAY_KEY).is_none(),
        "lint overlay should clear once all issues are fixed"
    );
}

#[test]
fn lint_overlay_hides_when_lint_badges_visible_is_disabled() {
    use crate::description::ColorValue;
    let mut proj = Project::new("Lint Overlay Pref Test");
    proj.appearance_mode = crate::description::AppearanceMode::Single;
    let bad = WidgetNode::new(Widget::Label {
        text: "Faint".into(),
    })
    .with_style(NodeStyle {
        text_color: Some(ColorValue("#F2F2F2".into())),
        background: Some(ColorValue("#FFFFFF".into())),
        ..Default::default()
    });
    proj.screens[0].root.children.push(bad);

    let project = Signal::new(proj);
    let canvas = CanvasState::new(
        project,
        Signal::new(0),
        Rc::new(RefCell::new(UndoStack::new())),
        ToastHost::new(),
    );

    let view = View::new()
        .style(Style::new().width(900.0).height(640.0).column())
        .child(canvas.build_active());
    let mut tree = ViewTree::new(view).expect("canvas tree");
    tree.compute_layout(900.0, 640.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);
    canvas.sync_lint_overlay(&mut tree);
    assert!(tree.overlay(LINT_OVERLAY_KEY).is_some());

    canvas.lint_badges_visible.set(false);
    canvas.sync_lint_overlay(&mut tree);
    assert!(
        tree.overlay(LINT_OVERLAY_KEY).is_none(),
        "lint overlay must clear when lint_badges_visible is false"
    );

    canvas.lint_badges_visible.set(true);
    canvas.sync_lint_overlay(&mut tree);
    assert!(
        tree.overlay(LINT_OVERLAY_KEY).is_some(),
        "lint overlay must restore when lint_badges_visible is re-enabled"
    );
}

#[test]
fn canvas_split_view_preview_matches_export_ratio_and_selection() {
    use lumina::{InteractionContext, PointerEvent, PointerEventKind, ViewTree};
    use lumina_ui::theme::ObsidianTheme;

    let first = WidgetNode::new(Widget::Panel { glass: None })
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Sidebar".into(),
        }));
    let first_id = first.id.0.clone();
    let second = WidgetNode::new(Widget::Panel { glass: None })
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Detail".into(),
        }));
    let second_id = second.id.0.clone();
    let split = WidgetNode::new(Widget::SplitView {
        ratio: 0.3,
        vertical: false,
    })
    .with_child(first)
    .with_child(second);
    let split_id = split.id.0.clone();

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = View::new()
        .style(Style::new().width(900.0).height(500.0).column())
        .child(canvas.build(&split, 800.0, 400.0, &theme));
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(900.0, 500.0).expect("layout");

    let split_bounds = tree
        .get_rendered_bounds(
            tree.find_view_by_key(&canvas_node_key(&split_id))
                .expect("split node"),
        )
        .expect("split bounds");
    let first_bounds = tree
        .get_rendered_bounds(
            tree.find_view_by_key(&canvas_node_key(&first_id))
                .expect("first node"),
        )
        .expect("first bounds");
    let second_bounds = tree
        .get_rendered_bounds(
            tree.find_view_by_key(&canvas_node_key(&second_id))
                .expect("second node"),
        )
        .expect("second bounds");

    assert!(
        (split_bounds.width - 798.0).abs() < 1.0 && (split_bounds.height - 398.0).abs() < 1.0,
        "root SplitView should fill artboard inner bounds (1px border inset): {split_bounds:?}"
    );
    let gap = second_bounds.x - (first_bounds.x + first_bounds.width);
    assert!(
        gap >= 1.0,
        "SplitView divider must sit between panes: first={first_bounds:?}, second={second_bounds:?}"
    );
    let actual_ratio = first_bounds.width / (first_bounds.width + second_bounds.width);
    assert!(
        (actual_ratio - 0.3).abs() < 0.03,
        "SplitView first pane should honor ratio 0.3: actual={actual_ratio:.3}, first={first_bounds:?}, second={second_bounds:?}"
    );

    // Clicking the divider selects the SplitView (not eaten by drag resize);
    // clicking inside the first pane selects the first child.
    let mut ctx = InteractionContext::new();
    let divider_x = first_bounds.x + first_bounds.width + gap * 0.5;
    let mid_y = split_bounds.y + split_bounds.height * 0.5;
    let divider_ev = PointerEvent::new(divider_x, mid_y);
    tree.handle_pointer_event(&mut ctx, divider_ev, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, divider_ev, PointerEventKind::Up);
    assert!(
        canvas.selection.get_untracked().contains(&split_id),
        "clicking SplitView divider should select SplitView"
    );

    let pane_ev = PointerEvent::new(first_bounds.x + 10.0, first_bounds.y + 8.0);
    tree.handle_pointer_event(&mut ctx, pane_ev, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, pane_ev, PointerEventKind::Up);
    assert!(
        canvas.selection.get_untracked().contains(&first_id),
        "clicking first pane child should select child"
    );
}

#[test]
fn canvas_split_view_vertical_honors_ratio_and_stacks_extra_children() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let top = WidgetNode::new(Widget::Label { text: "Top".into() });
    let top_id = top.id.0.clone();
    let mid = WidgetNode::new(Widget::Label { text: "Mid".into() });
    let mid_id = mid.id.0.clone();
    let bot = WidgetNode::new(Widget::Label { text: "Bot".into() });
    let bot_id = bot.id.0.clone();
    let split = WidgetNode::new(Widget::SplitView {
        ratio: 0.4,
        vertical: true,
    })
    .with_child(top)
    .with_child(mid)
    .with_child(bot);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = canvas.build(&split, 400.0, 500.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(600.0, 600.0).expect("layout");

    let top_b = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&top_id))
                .expect("top"),
        )
        .expect("top bounds");
    let mid_b = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&mid_id))
                .expect("mid"),
        )
        .expect("mid bounds");
    let bot_b = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&bot_id))
                .expect("bot"),
        )
        .expect("bot bounds");

    assert!(
        mid_b.y > top_b.y + 150.0,
        "second pane should start near 40% height (~200px): top={top_b:?}, mid={mid_b:?}"
    );
    assert!(
        bot_b.y >= mid_b.y + mid_b.height,
        "extra SplitView children should stack vertically in second pane like export: mid={mid_b:?}, bot={bot_b:?}"
    );
}

#[test]
fn canvas_toolbar_and_status_bar_match_theme_chrome_heights() {
    use lumina::{Role, ViewTree};
    use lumina_ui::theme::{ObsidianTheme, Theme};

    let tb_btn = WidgetNode::new(Widget::Button {
        text: "Run".into(),
        variant: crate::description::ButtonVariant::Primary,
        icon: None,
    });
    let tb = WidgetNode::new(Widget::Toolbar).with_child(tb_btn);
    let tb_id = tb.id.0.clone();

    let sb_lbl = WidgetNode::new(Widget::Label {
        text: "Ready".into(),
    });
    let sb = WidgetNode::new(Widget::StatusBar).with_child(sb_lbl);
    let sb_id = sb.id.0.clone();

    let body = WidgetNode::new(Widget::Spacer { min_size: None });
    let root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
        .with_child(tb)
        .with_child(body)
        .with_child(sb);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 800.0, 500.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(900.0, 600.0).expect("layout");

    let tb_b = tree
        .get_bounds(tree.find_view_by_key(&canvas_node_key(&tb_id)).expect("tb"))
        .expect("tb bounds");
    let sb_b = tree
        .get_bounds(tree.find_view_by_key(&canvas_node_key(&sb_id)).expect("sb"))
        .expect("sb bounds");

    assert!(
        (tb_b.height - theme.toolbar().height).abs() < 1.0,
        "Toolbar height should match theme.toolbar().height ({}): got {tb_b:?}",
        theme.toolbar().height
    );
    assert!(
        (tb_b.width - 798.0).abs() < 1.0,
        "Toolbar should span artboard inner width (1px border inset): {tb_b:?}"
    );
    assert!(
        (sb_b.height - theme.status_bar().height).abs() < 1.0,
        "StatusBar height should match theme.status_bar().height ({}): got {sb_b:?}",
        theme.status_bar().height
    );
    assert!(
        (sb_b.width - 798.0).abs() < 1.0,
        "StatusBar should span artboard inner width (1px border inset): {sb_b:?}"
    );

    let mut saw_toolbar_role = false;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Toolbar {
            saw_toolbar_role = true;
        }
    });
    assert!(
        saw_toolbar_role,
        "Toolbar preview should expose Role::Toolbar"
    );
}

#[test]
fn canvas_divider_uses_app_theme_color_and_explicit_overrides() {
    use lumina_ui::theme::{FrostedTheme, HighContrastTheme, Theme};

    let mut proj = Project::new("Divider Theme");
    let default_div = WidgetNode::new(Widget::Divider {
        vertical: false,
        thickness: Some(3.0),
        color: None,
    });
    let explicit_div = WidgetNode::new(Widget::Divider {
        vertical: true,
        thickness: Some(4.0),
        color: Some(crate::description::ColorValue("#FF0000".into())),
    });
    proj.screens[0].root = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
        .with_child(default_div.clone())
        .with_child(explicit_div.clone());

    let theme = HighContrastTheme::dark();
    let other_theme = FrostedTheme::new();
    assert_ne!(theme.colors().divider, other_theme.colors().divider);

    let tokens = crate::tokens::ResolvedTokens::from_project_with_theme(
        &proj,
        &theme,
        crate::theme_editor::ThemePole::Dark,
    );
    let assets = RefCell::new(crate::assets::AssetStore::new());
    let ctx = RenderContext {
        artboard_idx: 0,
        theme: &theme,
        tokens: &tokens,
        theme_transition: lumina::Transition::INSTANT,
        materials: &proj.materials,
        components: &proj.components,
        component_props: None,
        keyboard_shortcuts: &[],
        active_route_name: None,
        elevated_overlay_root: false,
        scheme: ColorScheme::Dark,
        size_class: ResponsiveSizeClass::Regular,
        font_scale: 1.0,
        pseudolocalize: false,
        error_preview: None,
        assets: &assets,
        custom_widgets: None,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: None,
    };

    let v_default = render_widget(&default_div.widget, &default_div.style, vec![], &ctx);
    let _ = v_default.with_style(|s| {
        assert_eq!(
            s.background,
            theme.colors().divider,
            "Divider without explicit color must resolve from app theme, not ambient Studio theme"
        );
        assert_eq!(s.height, Dimension::Px(3.0));
        s
    });

    let v_explicit = render_widget(&explicit_div.widget, &explicit_div.style, vec![], &ctx);
    let _ = v_explicit.with_style(|s| {
        assert_eq!(s.background, Color::hex(0xFF0000));
        assert_eq!(s.width, Dimension::Px(4.0));
        s
    });
}

#[test]
fn canvas_color_picker_renders_full_picker_matching_export() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let picker = WidgetNode::new(Widget::ColorPicker);
    let picker_id = picker.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(picker);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 320.0, 400.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(500.0, 500.0).expect("layout");

    let bounds = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&picker_id))
                .expect("picker"),
        )
        .expect("picker bounds");
    assert!(
        bounds.width > 200.0 && bounds.height > 150.0,
        "ColorPicker preview must render the full picker (SV area + hue bar + swatch), not a 32x32 placeholder: {bounds:?}"
    );
    let mut saw_hex = false;
    tree.for_each_view(|v| {
        if v.text_content().is_some_and(|tc| tc.text == "#FFFFFF") {
            saw_hex = true;
        }
    });
    assert!(
        saw_hex,
        "ColorPicker preview should open on #FFFFFF to match exported Hsv::new(0.0, 0.0, 1.0)"
    );
}

#[test]
fn canvas_date_picker_and_calendar_render_real_widgets() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let dp = WidgetNode::new(Widget::DatePicker {
        value: Some("2026-12-19".into()),
        placeholder: "YYYY-MM-DD".into(),
        editable: true,
        clearable: true,
        show_today: true,
        monday_first: false,
        calendar_system: None,
        min_date: None,
        max_date: None,
    });
    let dp_id = dp.id.0.clone();

    let cal = WidgetNode::new(Widget::Calendar {
        value: Some("2026-12-10".into()),
        range_mode: true,
        range_end: Some("2026-12-18".into()),
        show_today: true,
        show_clear: true,
        monday_first: false,
        calendar_system: None,
        min_date: None,
        max_date: None,
    });
    let cal_id = cal.id.0.clone();

    let root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
        .with_child(dp)
        .with_child(cal);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 400.0, 600.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(600.0, 700.0).expect("layout");

    let dp_bounds = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&dp_id))
                .expect("date picker"),
        )
        .expect("date picker bounds");
    assert!(
        dp_bounds.width >= 150.0 && dp_bounds.height >= 28.0,
        "DatePicker canvas preview should have real field bounds: {dp_bounds:?}"
    );

    let cal_bounds = tree
        .get_bounds(
            tree.find_view_by_key(&canvas_node_key(&cal_id))
                .expect("calendar"),
        )
        .expect("calendar bounds");
    assert!(
        cal_bounds.width >= 200.0 && cal_bounds.height >= 220.0,
        "Calendar canvas preview should render the full month grid: {cal_bounds:?}"
    );

    let mut saw_month_header = false;
    tree.for_each_view(|v| {
        if v.text_content()
            .is_some_and(|tc| tc.text == "December 2026")
        {
            saw_month_header = true;
        }
    });
    assert!(
        saw_month_header,
        "Calendar canvas preview should show December 2026 for seeded date 2026-12-10"
    );
}

#[test]
fn canvas_calendar_hebrew_and_pseudolocalize_preview() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let cal = WidgetNode::new(Widget::Calendar {
        value: Some("2026-12-10".into()),
        range_mode: false,
        range_end: None,
        show_today: false,
        show_clear: false,
        monday_first: false,
        calendar_system: Some(crate::description::BuilderCalendarSystem::Hebrew),
        min_date: None,
        max_date: None,
    });
    let lbl = WidgetNode::new(Widget::Label {
        text: "Save Changes".into(),
    });
    let root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
        .with_child(cal)
        .with_child(lbl);

    let canvas = test_canvas();
    canvas.a11y_simulation.update(|s| {
        s.preview_locale = Some("he-IL-u-ca-hebrew".into());
        s.pseudolocalize = true;
    });
    let theme = ObsidianTheme::new();
    let view = canvas.build(&root, 400.0, 600.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(600.0, 700.0).expect("layout");

    let mut saw_hebrew_header = false;
    let mut saw_pseudo_label = false;
    let mut texts = Vec::new();
    tree.for_each_view(|v| {
        if let Some(tc) = v.text_content() {
            texts.push(tc.text.clone());
            if tc.text.contains("5787")
                || tc
                    .text
                    .chars()
                    .any(|c| ('\u{0590}'..='\u{05FF}').contains(&c))
            {
                saw_hebrew_header = true;
            }
            if tc.text.starts_with('[') && tc.text.ends_with(']') && tc.text.chars().count() > 14 {
                saw_pseudo_label = true;
            }
        }
    });
    assert!(
        saw_hebrew_header,
        "Hebrew calendar canvas preview should render Hebrew month/year for 2026-12-10, got: {texts:?}"
    );
    assert!(
        saw_pseudo_label,
        "Pseudolocalize simulation should expand static Label text with brackets, got: {texts:?}"
    );
}

#[test]
fn canvas_scroll_view_reserves_gutter_and_preserves_overflow_height() {
    use lumina::{Role, ViewTree};
    use lumina_ui::theme::{ObsidianTheme, Theme, VistaTheme};
    use lumina_ui::widgets::ScrollbarConfig;

    let tall = WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
        width: Some(Dimension::Percent(100.0)),
        height: Some(Dimension::Px(420.0)),
        ..Default::default()
    });
    let tall_id = tall.id.0.clone();

    let sv1 = WidgetNode::new(Widget::ScrollView).with_child(tall);
    let sv1_id = sv1.id.0.clone();
    let sv2 = WidgetNode::new(Widget::ScrollView).with_child(WidgetNode::new(Widget::Label {
        text: "Second scroller".into(),
    }));
    let root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_child(sv1)
        .with_child(sv2);

    let canvas = test_canvas();
    let themes: [&dyn Theme; 2] = [&ObsidianTheme::new(), &VistaTheme::new()];
    for theme in themes {
        let view = canvas.build(&root, 400.0, 300.0, theme);
        let mut tree = ViewTree::new(view).expect("tree");
        tree.compute_layout(600.0, 500.0).expect("layout");

        let sv_bounds = tree
            .get_bounds(
                tree.find_view_by_key(&canvas_node_key(&sv1_id))
                    .expect("sv1"),
            )
            .expect("sv1 bounds");
        let tall_bounds = tree
            .get_bounds(
                tree.find_view_by_key(&canvas_node_key(&tall_id))
                    .expect("tall"),
            )
            .expect("tall bounds");

        let sb_cfg = ScrollbarConfig::from_theme(theme);
        let expected_gutter = if theme.scroll_view().auto_hide {
            0.0
        } else {
            sb_cfg.width + sb_cfg.padding * 2.0
        };
        assert!(
            sv_bounds.height > 100.0 && sv_bounds.height < 200.0,
            "two sibling ScrollViews should split vertical height evenly: {sv_bounds:?}"
        );
        assert!(
            (tall_bounds.height - 420.0).abs() < 1.0,
            "ScrollView must preserve child's natural overflowing height instead of squishing it: {tall_bounds:?}"
        );
        assert!(
            ((sv_bounds.width - tall_bounds.width) - expected_gutter).abs() < 1.5,
            "ScrollView gutter mismatch (expected {expected_gutter}px for auto_hide={}): sv={sv_bounds:?}, child={tall_bounds:?}",
            theme.scroll_view().auto_hide
        );

        let mut scroll_roles = 0usize;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::ScrollView {
                scroll_roles += 1;
            }
        });
        assert!(
            scroll_roles >= 2,
            "both ScrollView previews must build distinct Role::ScrollView viewports (got {scroll_roles})"
        );
    }
}

#[test]
fn canvas_scroll_view_routes_padding_inside_viewport_and_preserves_gutter() {
    use crate::description::Edges;
    use lumina::ViewTree;
    use lumina_ui::theme::{ObsidianTheme, Theme, VistaTheme};
    use lumina_ui::widgets::ScrollbarConfig;

    let card = WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
        width: Some(Dimension::Percent(100.0)),
        height: Some(Dimension::Px(120.0)),
        ..Default::default()
    });
    let card_id = card.id.0.clone();
    let sv = WidgetNode::new(Widget::ScrollView)
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Individual {
                top: 10.0,
                right: 24.0,
                bottom: 20.0,
                left: 24.0,
            }),
            ..Default::default()
        })
        .with_child(card);
    let sv_id = sv.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_child(sv);

    let canvas = test_canvas();
    let themes: [&dyn Theme; 2] = [&ObsidianTheme::new(), &VistaTheme::new()];
    for theme in themes {
        let view = canvas.build(&root, 400.0, 300.0, theme);
        let mut tree = ViewTree::new(view).expect("tree");
        tree.compute_layout(600.0, 500.0).expect("layout");

        let sv_view_id = tree.find_view_by_key(&canvas_node_key(&sv_id)).expect("sv");
        let sv_bounds = tree.get_bounds(sv_view_id).expect("sv bounds");
        let mut vp_id = None;
        tree.for_each_view(|v| {
            if vp_id.is_none() && v.a11y().role == lumina::Role::ScrollView {
                let mut cur = Some(v.id());
                while let Some(id) = cur {
                    if id == sv_view_id {
                        vp_id = Some(v.id());
                        break;
                    }
                    cur = tree.find_parent(id);
                }
            }
        });
        let vp_bounds = tree
            .get_bounds(vp_id.expect("ScrollView viewport descendant"))
            .expect("vp bounds");
        let card_bounds = tree
            .get_bounds(
                tree.find_view_by_key(&canvas_node_key(&card_id))
                    .expect("card"),
            )
            .expect("card bounds");

        let sb_cfg = ScrollbarConfig::from_theme(theme);
        let expected_gutter = if theme.scroll_view().auto_hide {
            0.0
        } else {
            sb_cfg.width + sb_cfg.padding * 2.0
        };
        assert!(
            (vp_bounds.x - sv_bounds.x).abs() < 0.5 && (vp_bounds.y - sv_bounds.y).abs() < 0.5,
            "viewport clip rect stays flush with ScrollView origin: sv={sv_bounds:?}, vp={vp_bounds:?}"
        );
        assert!(
            ((sv_bounds.width - vp_bounds.width) - expected_gutter).abs() < 1.5,
            "ScrollView padding must preserve auto scrollbar gutter ({expected_gutter}px): sv={sv_bounds:?}, vp={vp_bounds:?}"
        );
        assert!(
            ((card_bounds.x - vp_bounds.x) - 24.0).abs() < 1.0,
            "card must be inset 24px inside viewport left edge: card={card_bounds:?}, vp={vp_bounds:?}"
        );
        assert!(
            ((card_bounds.y - vp_bounds.y) - 10.0).abs() < 1.0,
            "card must be inset 10px inside viewport top edge: card={card_bounds:?}, vp={vp_bounds:?}"
        );
        assert!(
            (((vp_bounds.x + vp_bounds.width) - (card_bounds.x + card_bounds.width)) - 24.0).abs()
                < 1.0,
            "card must be inset 24px inside viewport right edge: card={card_bounds:?}, vp={vp_bounds:?}"
        );
    }
}

#[test]
fn canvas_scroll_view_is_static_and_does_not_register_or_steal_wheel() {
    use crate::description::Edges;
    use lumina::api::events::{ScrollEvent, ScrollPhase};
    use lumina::{InteractionContext, Role, ViewTree};
    use lumina_ui::theme::VistaTheme;

    let tall = WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
        width: Some(Dimension::Percent(100.0)),
        height: Some(Dimension::Px(600.0)),
        ..Default::default()
    });
    let sv = WidgetNode::new(Widget::ScrollView)
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(16.0)),
            ..Default::default()
        })
        .with_child(tall);
    let sv_id = sv.id.0.clone();
    let root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_child(sv);

    let canvas = test_canvas();
    let initial_zoom = canvas.zoom.get_untracked();
    let initial_pan_y = canvas.pan_y.get_untracked();
    let theme = VistaTheme::new();
    let view = View::new()
        .style(Style::new().column().size(800.0, 600.0))
        .child(canvas.build(&root, 400.0, 300.0, &theme));
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(800.0, 600.0).expect("layout");

    let sv_view_id = tree.find_view_by_key(&canvas_node_key(&sv_id)).expect("sv");
    let mut vp_key: Option<String> = None;
    let mut vp_id = None;
    tree.for_each_view(|v| {
        if vp_id.is_none() && v.a11y().role == Role::ScrollView {
            let mut cur = Some(v.id());
            while let Some(id) = cur {
                if id == sv_view_id {
                    vp_id = Some(v.id());
                    vp_key = v.get_key().map(str::to_owned);
                    break;
                }
                cur = tree.find_parent(id);
            }
        }
    });
    let vp_id = vp_id.expect("ScrollView viewport descendant");
    let vp_key = vp_key.expect("ScrollView viewport key");

    assert!(
        lumina_ui::scroll_registry::scroll_container_signal(&vp_key).is_none()
            && lumina_ui::scroll_registry::scroll_container_controller(&vp_key).is_none(),
        "design-canvas ScrollView must not register a live controller in scroll_registry (key={vp_key})"
    );

    let vp_bounds = tree.get_bounds(vp_id).expect("vp bounds");
    let cx = vp_bounds.x + vp_bounds.width * 0.5;
    let cy = vp_bounds.y + vp_bounds.height * 0.5;
    let mut ctx = InteractionContext::new();

    // Default pan mode: wheel over the artboard ScrollView pans the canvas cleanly.
    let wheel_pan = ScrollEvent::new(cx, cy, 0.0, -60.0).with_phase(ScrollPhase::Moved);
    tree.handle_scroll_event(&mut ctx, wheel_pan);
    assert!(
        (canvas.pan_y.get_untracked() - initial_pan_y).abs() > 1.0,
        "wheel event over an artboard ScrollView must pan the design canvas instead of being consumed by the preview"
    );

    // Wheel-zooms mode: wheel over the artboard ScrollView reaches the canvas zoom handler.
    canvas.scroll_wheel_zooms.set(true);
    let wheel_zoom = ScrollEvent::new(cx, cy, 0.0, 60.0).with_phase(ScrollPhase::Moved);
    tree.handle_scroll_event(&mut ctx, wheel_zoom);
    assert!(
        (canvas.zoom.get_untracked() - initial_zoom).abs() > 0.01,
        "wheel event in zoom mode over an artboard ScrollView must zoom the design canvas"
    );
}

#[test]
fn canvas_control_size_cascades_from_container_and_allows_child_override() {
    use crate::description::ControlSize;
    use lumina::ViewTree;
    use lumina_ui::theme::FrostedTheme;

    let inherited_btn = WidgetNode::new(Widget::Button {
        text: "Small".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let inherited_id = inherited_btn.id.0.clone();

    let mut large_btn = WidgetNode::new(Widget::Button {
        text: "Large".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    large_btn.style.control_size = Some(ControlSize::Large);
    let large_id = large_btn.id.0.clone();

    let mut regular_btn = WidgetNode::new(Widget::Button {
        text: "Regular".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    regular_btn.style.control_size = Some(ControlSize::Regular);
    let regular_id = regular_btn.id.0.clone();

    let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_child(inherited_btn)
        .with_child(regular_btn)
        .with_child(large_btn);
    root.style.control_size = Some(ControlSize::Small);

    let canvas = test_canvas();
    let theme = FrostedTheme::new();
    let view = canvas.build(&root, 400.0, 400.0, &theme);
    let mut tree = ViewTree::new(view).expect("tree");
    tree.compute_layout(500.0, 500.0).expect("layout");

    let height_of = |id: &str| {
        tree.get_bounds(tree.find_view_by_key(&canvas_node_key(id)).expect("node"))
            .expect("bounds")
            .height
    };
    let small_h = height_of(&inherited_id);
    let reg_h = height_of(&regular_id);
    let large_h = height_of(&large_id);
    assert!(
        small_h < reg_h && reg_h < large_h,
        "expected small ({small_h}) < regular ({reg_h}) < large ({large_h})"
    );
}

#[test]
fn default_pasteboard_darkens_in_linear_space_without_crushing_dark_themes() {
    use super::viewport::resolve_pasteboard_color;
    use crate::preferences::CanvasBackground;
    use lumina_ui::theme::{FrostedTheme, GlassTheme, Theme};

    let glass_bg = GlassTheme::dark().colors().background;
    let glass_pb = resolve_pasteboard_color(glass_bg, &CanvasBackground::ThemeDefault);
    let [r, g, b, a] = glass_pb.to_rgba8();
    assert_eq!(a, 255);
    assert!(
        r >= 8 && g >= 8 && b >= 11 && b > r,
        "GlassTheme pasteboard should be a dark slate near #09090D, not double-gamma #010101: got ({r}, {g}, {b})"
    );
    assert!(
        glass_pb.luminance() < glass_bg.luminance(),
        "pasteboard should remain darker than the artboard background"
    );

    let light_bg = FrostedTheme::new().colors().background;
    let light_pb = resolve_pasteboard_color(light_bg, &CanvasBackground::ThemeDefault);
    assert!(light_pb.luminance() < light_bg.luminance());
    assert!((light_pb.linear_r() - light_bg.linear_r() * 0.65).abs() < 1e-5);
}

#[test]
fn adaptive_grid_step_stays_legible_across_zoom_range() {
    use super::adaptive_grid_step;

    // 100% zoom with 24px spacing stays 24px.
    assert!((adaptive_grid_step(24.0, 1.0) - 24.0).abs() < 1e-4);
    // Zoomed far out (25% -> 6px raw) doubles until >= 12px (12px).
    assert!((adaptive_grid_step(24.0, 0.25) - 12.0).abs() < 1e-4);
    // Zoomed far in (500% -> 120px raw) halves until <= 64px (60px).
    assert!((adaptive_grid_step(24.0, 5.0) - 60.0).abs() < 1e-4);
    // Small base spacing (8px at 100%) doubles to 16px.
    assert!((adaptive_grid_step(8.0, 1.0) - 16.0).abs() < 1e-4);
}

#[test]
fn pasteboard_grid_renders_when_enabled_and_hides_when_disabled() {
    use lumina_ui::theme::FrostedTheme;

    let canvas = test_canvas();
    let theme = FrostedTheme::new();
    let root = canvas.project.get_untracked().screens[0].root.clone();

    // Default: grid visible -> canvas-grid-lines exists in the viewport tree.
    canvas.grid_visible.set(true);
    let view_on = canvas.build(&root, 400.0, 400.0, &theme);
    let mut tree_on = ViewTree::new(view_on).expect("tree");
    tree_on.compute_layout(800.0, 600.0).expect("layout");
    assert!(
        tree_on.find_view_by_key("canvas-grid-lines").is_some(),
        "pasteboard grid lines must mount when grid_visible is true"
    );

    // Disabled: grid lines are omitted cleanly.
    canvas.grid_visible.set(false);
    let view_off = canvas.build(&root, 400.0, 400.0, &theme);
    let mut tree_off = ViewTree::new(view_off).expect("tree");
    tree_off.compute_layout(800.0, 600.0).expect("layout");
    assert!(
        tree_off.find_view_by_key("canvas-grid-lines").is_none(),
        "pasteboard grid lines must not mount when grid_visible is false"
    );
}

#[test]
fn pan_and_zoom_keep_layout_bounds_revision_constant_and_track_node_bounds_algebraically() {
    let canvas = test_canvas();
    let btn_a = WidgetNode::new(Widget::Button {
        text: "Confirm".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    })
    .with_style(crate::description::NodeStyle {
        width: Some(crate::description::Dimension::Px(145.0)),
        height: Some(crate::description::Dimension::Px(36.0)),
        ..Default::default()
    });
    let id_a = btn_a.id.0.clone();

    let btn_b = WidgetNode::new(Widget::Button {
        text: "Cancel".into(),
        variant: ButtonVariant::Secondary,
        icon: None,
    })
    .with_style(crate::description::NodeStyle {
        width: Some(crate::description::Dimension::Px(113.0)),
        height: Some(crate::description::Dimension::Px(32.0)),
        ..Default::default()
    });
    let id_b = btn_b.id.0.clone();

    canvas.project.update(|proj| {
        proj.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_child(btn_a)
            .with_child(btn_b);
    });
    let root_id = canvas.project.get_untracked().screens[0].root.id.0.clone();

    // Start from a non-trivial baked pose inside an offset parent container so
    // viewport.x / viewport.y are also non-zero.
    canvas.pan_x.set(32.5);
    canvas.pan_y.set(18.25);
    canvas.zoom.set(1.25);

    let outer = View::new()
        .style(Style::new().row().width(1000.0).height(700.0))
        .children(vec![
            View::new().style(Style::new().width(220.0).height(700.0).flex_shrink(0.0)),
            canvas.build_active(),
        ]);
    let mut tree = ViewTree::new(outer).expect("tree");
    tree.compute_layout(1000.0, 700.0).expect("layout");
    canvas.sync_selection_overlay(&mut tree);

    let initial_rev = canvas.layout_bounds_revision.get_untracked();
    assert!(
        initial_rev >= 1,
        "initial sync must populate design bounds revision"
    );
    let initial_design = canvas.last_design_bounds.borrow().clone();
    assert!(initial_design.contains_key(&root_id));
    assert!(initial_design.contains_key(&id_a));
    assert!(initial_design.contains_key(&id_b));

    let vp_id = tree.find_view_by_key("canvas-viewport").expect("viewport");
    let poses: &[(f32, f32, f32)] = &[
        (0.0, 0.0, 1.0),
        (-137.43, 89.17, 0.37),
        (241.8, -63.9, 0.731),
        (15.125, 42.875, 1.137),
        (-58.6, -112.4, 1.89),
        (310.25, 195.75, 2.63),
        (-22.3, 14.9, 4.23),
    ];

    for &(px, py, z) in poses {
        canvas.pan_x.set(px);
        canvas.pan_y.set(py);
        canvas.zoom.set(z);
        canvas.sync_selection_overlay(&mut tree);

        assert_eq!(
            canvas.layout_bounds_revision.get_untracked(),
            initial_rev,
            "layout_bounds_revision must not bump during pan/zoom ({px}, {py}, {z})"
        );
        assert_eq!(
            *canvas.last_design_bounds.borrow(),
            initial_design,
            "logical design bounds must stay invariant during pan/zoom"
        );

        let vp = tree
            .get_rendered_bounds(vp_id)
            .expect("viewport rendered bounds");
        let node_bounds = canvas.last_node_bounds.borrow();
        for (id, d) in &initial_design {
            let view_id = tree
                .find_view_by_key(&canvas_node_key(id))
                .expect("canvas node view");
            let rendered = tree
                .get_rendered_bounds(view_id)
                .expect("node rendered bounds");
            let expected_local = Rect {
                x: rendered.x - vp.x,
                y: rendered.y - vp.y,
                width: rendered.width,
                height: rendered.height,
            };
            let actual_local = node_bounds.get(id).copied().expect("cached node bounds");

            assert!(
                (actual_local.x - (d.x * z + px)).abs() < 1e-3
                    && (actual_local.y - (d.y * z + py)).abs() < 1e-3
                    && (actual_local.width - d.width * z).abs() < 1e-3
                    && (actual_local.height - d.height * z).abs() < 1e-3,
                "algebraic identity failed for {id} at ({px}, {py}, {z}): actual={actual_local:?}, design={d:?}"
            );
            assert!(
                (actual_local.x - expected_local.x).abs() < 1e-2
                    && (actual_local.y - expected_local.y).abs() < 1e-2
                    && (actual_local.width - expected_local.width).abs() < 1e-2
                    && (actual_local.height - expected_local.height).abs() < 1e-2,
                "cached node bounds drifted from rendered bounds for {id} at ({px}, {py}, {z}): actual={actual_local:?}, expected={expected_local:?}"
            );
        }
    }
}

#[test]
fn canvas_rtl_preview_and_node_direction_reverse_hstack_children() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;

    let first = WidgetNode::new(Widget::Spacer {
        min_size: Some(60.0),
    })
    .with_style(NodeStyle {
        width: Some(lumina::Dimension::Px(80.0)),
        height: Some(lumina::Dimension::Px(32.0)),
        ..Default::default()
    });
    let first_id = first.id.0.clone();

    let second = WidgetNode::new(Widget::Spacer {
        min_size: Some(60.0),
    })
    .with_style(NodeStyle {
        width: Some(lumina::Dimension::Px(80.0)),
        height: Some(lumina::Dimension::Px(32.0)),
        ..Default::default()
    });
    let second_id = second.id.0.clone();

    let root = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
        .with_child(first)
        .with_child(second);

    let canvas = test_canvas();
    let theme = ObsidianTheme::new();

    // LTR baseline: first child sits to the left of second child.
    let ltr_view = canvas.build(&root, 400.0, 200.0, &theme);
    let mut ltr_tree = ViewTree::new(ltr_view).expect("ltr tree");
    ltr_tree.compute_layout(500.0, 300.0).expect("ltr layout");
    let ltr_first = ltr_tree
        .get_bounds(
            ltr_tree
                .find_view_by_key(&canvas_node_key(&first_id))
                .expect("first"),
        )
        .expect("first bounds");
    let ltr_second = ltr_tree
        .get_bounds(
            ltr_tree
                .find_view_by_key(&canvas_node_key(&second_id))
                .expect("second"),
        )
        .expect("second bounds");
    assert!(
        ltr_first.x < ltr_second.x,
        "LTR HStack should place first left of second: first={ltr_first:?}, second={ltr_second:?}"
    );

    // Live RTL preview toggle flips the artboard without mutating the project.
    canvas.a11y_simulation.update(|s| s.rtl_preview = true);
    let rtl_view = canvas.build(&root, 400.0, 200.0, &theme);
    let mut rtl_tree = ViewTree::new(rtl_view).expect("rtl tree");
    rtl_tree.compute_layout(500.0, 300.0).expect("rtl layout");
    let rtl_first = rtl_tree
        .get_bounds(
            rtl_tree
                .find_view_by_key(&canvas_node_key(&first_id))
                .expect("first"),
        )
        .expect("first bounds");
    let rtl_second = rtl_tree
        .get_bounds(
            rtl_tree
                .find_view_by_key(&canvas_node_key(&second_id))
                .expect("second"),
        )
        .expect("second bounds");
    assert!(
        rtl_first.x > rtl_second.x,
        "RTL preview HStack should place first right of second: first={rtl_first:?}, second={rtl_second:?}"
    );
}

#[test]
fn canvas_rtl_preview_focus_overlay_and_lint_panel_report_zero_backtracks() {
    use lumina::ViewTree;
    use lumina_ui::theme::ObsidianTheme;
    use lumina_ui::widgets::ToastHost;

    let btn_a = WidgetNode::new(Widget::Button {
        text: "First".into(),
        variant: crate::description::ButtonVariant::Primary,
        icon: None,
    });
    let btn_b = WidgetNode::new(Widget::Button {
        text: "Second".into(),
        variant: crate::description::ButtonVariant::Secondary,
        icon: None,
    });
    let id_a = btn_a.id.0.clone();
    let id_b = btn_b.id.0.clone();

    let mut project = Project::new("RtlFocusCanvas");
    project.screens[0].width = 480.0;
    project.screens[0].height = 200.0;
    project.screens[0].root = WidgetNode::new(Widget::HStack { gap: Some(12.0) })
        .with_style(NodeStyle {
            width: Some(lumina::Dimension::Percent(100.0)),
            height: Some(lumina::Dimension::Percent(100.0)),
            padding: Some(crate::description::Edges::Uniform(16.0)),
            ..Default::default()
        })
        .with_child(btn_a)
        .with_child(btn_b);

    let proj_sig = Signal::new(project.clone());
    let active_screen = Signal::new(0usize);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let canvas = CanvasState::new(
        proj_sig.clone(),
        active_screen.clone(),
        undo.clone(),
        toasts.clone(),
    );
    let lint_panel = crate::lint_panel::LintPanelState::new(
        proj_sig,
        active_screen,
        undo,
        toasts,
        canvas.last_design_bounds.clone(),
        canvas.layout_bounds_revision.clone(),
    )
    .with_a11y_simulation(canvas.a11y_simulation.clone());

    canvas.a11y_simulation.update(|s| s.rtl_preview = true);
    canvas.set_focus_overlay(true);

    let theme = ObsidianTheme::new();
    let view = canvas.build(&project.screens[0].root, 480.0, 200.0, &theme);
    let mut tree = ViewTree::new(view).expect("rtl canvas tree");
    tree.compute_layout(800.0, 600.0).expect("rtl layout");

    canvas.sync_selection_overlay(&mut tree);
    canvas.sync_focus_overlay(&mut tree);

    let bounds = canvas.last_design_bounds.borrow();
    assert!(
        bounds[&id_a].x > bounds[&id_b].x,
        "RTL preview should position First right of Second: a={:?}, b={:?}",
        bounds[&id_a],
        bounds[&id_b]
    );
    drop(bounds);

    assert_eq!(
        canvas.focus_backtracks.get_untracked(),
        0,
        "RTL preview focus overlay must report 0 reading-order backtracks"
    );

    let report = lint_panel.evaluate_live();
    let backtracks: Vec<_> = report
        .active_issues()
        .filter(|i| i.rule == crate::design_lint::LintRuleId::FocusOrderBacktrack)
        .collect();
    assert!(
        backtracks.is_empty(),
        "LintPanel live evaluation under RTL preview must report 0 FocusOrderBacktrack issues: {backtracks:#?}"
    );
}

#[test]
fn apply_node_style_wires_3d_perspective_and_canvas_preserves_3d_through_wrappers() {
    use crate::description::{BackfaceVisibilityKind, TransformStyleKind};

    let three_d = NodeStyle {
        perspective: Some(800.0),
        perspective_origin: Some([0.25, 0.75]),
        transform_style: Some(TransformStyleKind::Preserve3d),
        rotation_x_deg: Some(15.0),
        rotation_y_deg: Some(-20.0),
        rotation_z_deg: Some(5.0),
        translate_z: Some(36.0),
        backface_visibility: Some(BackfaceVisibilityKind::Hidden),
        ..NodeStyle::default()
    };

    let tokens = crate::tokens::ResolvedTokens::default();
    let styled = apply_node_style(View::new().key("node-3d"), &three_d, None, true, &tokens);
    let tree = ViewTree::new(styled).expect("3d view tree");
    let vid = tree.find_view_by_key("node-3d").expect("node-3d view");
    let st = tree.get_style(vid).expect("node-3d style");
    assert_eq!(st.perspective_val(), Some(800.0));
    assert_eq!(st.perspective_origin_val(), [0.25, 0.75]);
    assert_eq!(st.transform_style_val(), lumina::TransformStyle::Preserve3d);
    assert_eq!(
        st.rotation_3d_val(),
        lumina::Rotation3D::euler(15.0, -20.0, 5.0)
    );
    assert_eq!(st.translate_z_val(), 36.0);
    assert_eq!(
        st.backface_visibility_val(),
        lumina::BackfaceVisibility::Hidden
    );

    // Canvas wrapper inside a Preserve3d parent passes preserve-3d through, and
    // selecting a 3D node displays the "3D" selection badge on its flat frame.
    let mut project = Project::new("Canvas 3D Test");
    project.screens[0].root.style.perspective = Some(800.0);
    let mut card = WidgetNode::new(Widget::Panel { glass: Some(8.0) }).with_style(NodeStyle {
        transform_style: Some(TransformStyleKind::Preserve3d),
        rotation_y_deg: Some(25.0),
        ..NodeStyle::default()
    });
    let child = WidgetNode::new(Widget::Label {
        text: "Depth Layer".into(),
    })
    .with_style(NodeStyle {
        translate_z: Some(24.0),
        ..NodeStyle::default()
    });
    let child_id = child.id.0.clone();
    card.children.push(child);
    project.screens[0].root.children.push(card);

    let proj_sig = Signal::new(project.clone());
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let canvas = CanvasState::new(proj_sig, active_screen, undo, toasts);
    canvas.selection.set(HashSet::from([child_id.clone()]));

    let theme = lumina_ui::theme::ObsidianTheme::new();
    let view = canvas.build(&project.screens[0].root, 640.0, 480.0, &theme);
    let mut canvas_tree = ViewTree::new(view).expect("canvas 3d tree");
    canvas_tree
        .compute_layout(900.0, 700.0)
        .expect("canvas 3d layout");

    let child_wrapper_id = canvas_tree
        .find_view_by_key(&format!("canvas-node-{child_id}"))
        .expect("child wrapper");
    assert_eq!(
        canvas_tree
            .get_style(child_wrapper_id)
            .expect("wrapper style")
            .transform_style_val(),
        lumina::TransformStyle::Preserve3d,
        "selection wrapper inside a Preserve3d container must preserve 3D"
    );

    canvas.sync_selection_overlay(&mut canvas_tree);
    let overlay = canvas_tree
        .overlay(SELECTION_OVERLAY_KEY)
        .expect("selection overlay");
    assert!(
        overlay
            .tree
            .find_view_by_key("selection-badge-3d")
            .is_some(),
        "selected 3D widget must render the 3D badge on its selection frame"
    );
}

#[test]
fn unified_titlebar_mounts_traffic_light_clearance_guide_and_backdrop_enables_checkerboard() {
    use crate::description::{Screen, ScreenPresentation, WindowBackdrop, WindowChrome};

    let proj = Project::new("Chrome Canvas");
    let proj_sig = Signal::new(proj);
    let active_screen = Signal::new(0);
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let canvas = CanvasState::new(proj_sig.clone(), active_screen.clone(), undo, toasts);

    // Default project mounts neither clearance guide nor transparency checkerboard.
    let mut default_tree = ViewTree::new(canvas.build_active()).expect("default canvas tree");
    default_tree
        .compute_layout(1000.0, 700.0)
        .expect("default layout");
    assert!(
        default_tree
            .find_view_by_key("traffic-light-clearance-guide")
            .is_none(),
        "default project must not show traffic-light clearance guide"
    );
    assert!(
        default_tree
            .find_view_by_key("transparent-checkerboard")
            .is_none(),
        "default opaque project must not show transparency checkerboard"
    );

    // Enabling unified_titlebar + Sidebar backdrop mounts both non-interactive guide & checkerboard.
    proj_sig.update(|p| {
        p.window_chrome = WindowChrome {
            unified_titlebar: true,
            traffic_light_inset: Some([20.0, 16.0]),
            backdrop: WindowBackdrop::Sidebar,
            floating_utility: false,
        };
    });
    let mut chrome_tree = ViewTree::new(canvas.build_active()).expect("chrome canvas tree");
    chrome_tree
        .compute_layout(1000.0, 700.0)
        .expect("chrome layout");
    let guide_id = chrome_tree
        .find_view_by_key("traffic-light-clearance-guide")
        .expect("unified_titlebar must mount traffic-light clearance guide");
    let guide_style = chrome_tree.get_style(guide_id).expect("guide style");
    assert!(
        !guide_style.pointer_events,
        "clearance guide must be non-interactive (pointer_events: false)"
    );
    let guide_bounds = chrome_tree.get_bounds(guide_id).expect("guide bounds");
    assert!(
        guide_bounds.width >= 52.0 && guide_bounds.height >= 16.0,
        "clearance guide collapsed: {guide_bounds:?}"
    );
    assert!(
        chrome_tree
            .find_view_by_key("transparent-checkerboard")
            .is_some(),
        "non-None WindowBackdrop must mount transparency checkerboard"
    );

    // Secondary Window screen with its own chrome mounts guide when active.
    proj_sig.update(|p| {
        p.window_chrome = WindowChrome::default();
        let mut util = Screen::new("Inspector");
        util.use_shell = false;
        util.presentation = ScreenPresentation::Window {
            title: Some("Inspector".into()),
            open_on_launch: false,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: WindowChrome {
                unified_titlebar: true,
                traffic_light_inset: Some([12.0, 12.0]),
                backdrop: WindowBackdrop::Hud,
                floating_utility: true,
            },
        };
        p.screens.push(util);
    });
    active_screen.set(1);
    let mut sec_tree = ViewTree::new(canvas.build_active()).expect("secondary window canvas tree");
    sec_tree
        .compute_layout(1000.0, 700.0)
        .expect("secondary layout");
    assert!(
        sec_tree
            .find_view_by_key("traffic-light-clearance-guide")
            .is_some(),
        "secondary Window screen with unified_titlebar must mount clearance guide"
    );
    assert!(
        sec_tree
            .find_view_by_key("transparent-checkerboard")
            .is_some(),
        "secondary Window screen with Hud backdrop must mount checkerboard"
    );
}
