use std::net::TcpListener;
use std::time::{Duration, Instant};

use lumina::{Style, View, ViewTree};
use lumina_devtools::{DevToolsServer, InspectorCommand, WidgetSnapshot};
use lumina_ui::theme::ThemeContext;

use super::dialog::build_connect_dialog_content;
use super::*;

fn ensure_test_theme() {
    let theme = crate::theme::StudioTheme::dark();
    ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));
}

fn sample_snapshot(base_id: u64) -> WidgetSnapshot {
    let mut save = WidgetSnapshot::default();
    save.id = base_id + 2;
    save.type_name = "Button".into();
    save.display_label = "Save".into();
    save.bounds = [28.0, 24.0, 96.0, 32.0];
    save.padding = [6.0, 12.0, 6.0, 12.0];
    save.role = Some("Button".into());
    save.label = Some("Save".into());
    save.text = Some("Save".into());
    save.focused = Some(true);

    let mut header = WidgetSnapshot::default();
    header.id = base_id + 1;
    header.type_name = "Nav".into();
    header.display_label = "Header".into();
    header.bounds = [16.0, 16.0, 992.0, 48.0];
    header.padding = [8.0, 12.0, 8.0, 12.0];
    header.margin = [0.0, 0.0, 12.0, 0.0];
    header.role = Some("Nav".into());
    header.label = Some("Header".into());
    header.children = vec![save];

    let mut cancel = WidgetSnapshot::default();
    cancel.id = base_id + 3;
    cancel.type_name = "Button".into();
    cancel.display_label = "Cancel".into();
    cancel.bounds = [16.0, 80.0, 120.0, 36.0];
    cancel.padding = [6.0, 12.0, 6.0, 12.0];
    cancel.margin = [4.0, 4.0, 4.0, 4.0];
    cancel.role = Some("Button".into());
    cancel.label = Some("Cancel".into());
    cancel.text = Some("Cancel".into());
    cancel.disabled = Some(true);

    let mut root = WidgetSnapshot::default();
    root.id = base_id;
    root.type_name = "View".into();
    root.display_label = "Root".into();
    root.bounds = [0.0, 0.0, 1024.0, 720.0];
    root.padding = [16.0, 16.0, 16.0, 16.0];
    root.children = vec![header, cancel];
    root
}

fn eventually(timeout: Duration, mut check: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if check() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    check()
}

#[test]
fn normalize_ws_url_handles_common_inputs_and_errors() {
    assert_eq!(
        normalize_ws_url("localhost:9229").unwrap(),
        "ws://localhost:9229"
    );
    assert_eq!(
        normalize_ws_url("127.0.0.1:9230").unwrap(),
        "ws://127.0.0.1:9230"
    );
    assert_eq!(
        normalize_ws_url("ws://127.0.0.1:9230").unwrap(),
        "ws://127.0.0.1:9230"
    );
    assert_eq!(normalize_ws_url("9230").unwrap(), "ws://127.0.0.1:9230");
    assert_eq!(normalize_ws_url(":9230").unwrap(), "ws://127.0.0.1:9230");
    assert!(normalize_ws_url("").is_err());
    assert!(normalize_ws_url("   ").is_err());
    assert!(normalize_ws_url("http://localhost:9229").is_err());
    assert!(normalize_ws_url("localhost 9229").is_err());
}

#[test]
fn selection_survives_view_id_churn_across_rebuilds() {
    let state = LiveConnectState::new();
    state.apply_snapshot(sample_snapshot(10));
    state.select_node(Some(12)); // Button "Save"
    assert_eq!(state.selected_id.get_untracked(), Some(12));

    // Target app rebuilds and assigns completely fresh ViewIds starting at 500.
    state.apply_snapshot(sample_snapshot(500));
    assert_eq!(
        state.selected_id.get_untracked(),
        Some(502),
        "selection should remap by structural path & identity after ViewId churn"
    );
}

#[test]
fn loopback_server_round_trip_snapshots_commands_and_selection_changed() {
    let leaf = View::new()
        .label("Target Leaf")
        .style(Style::new().width(80.0).height(32.0));
    let leaf_id = leaf.id().0;
    let mid = View::new()
        .label("Middle Container")
        .style(Style::new().width(200.0).height(100.0))
        .child(leaf);
    let mid_id = mid.id().0;
    let root = View::new()
        .style(Style::new().width(400.0).height(300.0))
        .child(mid);
    let mut tree = ViewTree::new(root).expect("tree");
    tree.compute_layout(400.0, 300.0).expect("layout");

    let mut server = DevToolsServer::new(0);
    server.start().expect("start devtools server");
    let port = server.port();

    let state = LiveConnectState::new();
    state.connect(&format!("127.0.0.1:{port}"));

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            state.is_connected()
        }),
        "builder client should connect to loopback DevToolsServer"
    );
    assert!(state.view_active.get_untracked());
    assert!(!state.dialog_open.get_untracked());

    // Push a snapshot from the server and verify receipt.
    server.broadcast_snapshot(&tree);
    assert!(
        eventually(Duration::from_secs(2), || {
            state.poll_events();
            state.snapshot.get_untracked().is_some()
        }),
        "client should receive broadcast Snapshot"
    );
    let snap = state.snapshot.get_untracked().expect("snapshot");
    assert_eq!(count_nodes(&snap), 3);

    // Builder hover + select should reach DevToolsServer's inspector command queue.
    state.hover_node(Some(mid_id));
    state.select_node(Some(mid_id));

    let mut received_cmds = Vec::new();
    assert!(
        eventually(Duration::from_secs(2), || {
            let _ = server.drain_input(None);
            received_cmds.extend(server.drain_inspector_commands());
            received_cmds
                .iter()
                .any(|c| matches!(c, InspectorCommand::Highlight { id } if *id == mid_id))
                && received_cmds
                    .iter()
                    .any(|c| matches!(c, InspectorCommand::Select { id } if *id == mid_id))
        }),
        "expected Highlight and Select commands, got: {received_cmds:?}"
    );

    // App broadcasts SelectionChanged (simulating F12 pick on leaf).
    server.broadcast_selection(Some(leaf_id));
    assert!(
        eventually(Duration::from_secs(2), || {
            state.poll_events();
            state.selected_id.get_untracked() == Some(leaf_id)
        }),
        "client should apply incoming SelectionChanged"
    );
    // Ancestors of leaf (root [] and middle [0]) must be expanded.
    let expanded = state.expanded_paths.get_untracked();
    assert!(expanded.contains(&hash_path(&[])));
    assert!(expanded.contains(&hash_path(&[0])));

    // Disconnect sends ClearSelection and drops the client cleanly.
    state.disconnect();
    assert!(!state.is_connected());
    assert!(!state.view_active.get_untracked());
    assert!(
        eventually(Duration::from_secs(2), || server.connected_clients() == 0),
        "server should observe disconnect"
    );
    server.stop();
}

#[test]
fn connecting_to_closed_port_surfaces_error_and_reopens_dialog() {
    // Grab an unused ephemeral port and immediately drop the listener.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    let closed_port = listener.local_addr().expect("addr").port();
    drop(listener);

    let state = LiveConnectState::new();
    state.connect(&format!("127.0.0.1:{closed_port}"));

    assert!(
        eventually(Duration::from_secs(4), || {
            state.poll_events();
            matches!(state.status.get_untracked(), ConnectionStatus::Error { .. })
        }),
        "connecting to a closed port should surface ConnectionStatus::Error"
    );
    assert!(state.dialog_open.get_untracked());
    assert!(!state.view_active.get_untracked());
}

#[test]
fn connect_dialog_layout_with_error_banner_has_non_overlapping_regions() {
    ensure_test_theme();
    let state = LiveConnectState::new();
    state.status.set(ConnectionStatus::Error {
        address: "ws://127.0.0.1:9229".into(),
        message: "Could not connect to ws://127.0.0.1:9229: Connection refused".into(),
    });

    let dialog_view = build_connect_dialog_content(&state);
    let mut tree = ViewTree::new(dialog_view).expect("dialog tree");
    tree.compute_layout(1280.0, 800.0).expect("dialog layout");

    let root_bounds = tree.get_bounds(tree.root().id()).expect("root bounds");
    assert!(
        root_bounds.width >= 400.0,
        "dialog width too narrow: {root_bounds:?}"
    );
    assert!(
        root_bounds.height >= 260.0,
        "dialog height too small: {root_bounds:?}"
    );

    // Verify child views inside the dialog shell do not collapse 1px separators
    // or overlap header/body/footer vertically.
    let top_children = tree.root().child_views();
    assert!(
        top_children.len() >= 3,
        "dialog_shell should have header, body, footer"
    );
    let mut prev_bottom = root_bounds.y - 0.5;
    for child in top_children {
        let b = tree.get_bounds(child.id()).expect("child bounds");
        assert!(
            b.y >= prev_bottom - 0.5,
            "dialog_shell section overlapped previous section: prev_bottom={prev_bottom}, bounds={b:?}"
        );
        assert!(
            b.height >= 1.0,
            "dialog_shell section/separator collapsed: {b:?}"
        );
        prev_bottom = b.y + b.height;
    }
}

#[test]
fn live_connect_three_pane_layout_has_non_overlapping_panes_and_usable_viewports() {
    ensure_test_theme();
    lumina_ui::viewport().set(lumina_ui::layout::Viewport {
        width: 1280.0,
        height: 720.0,
    });

    let state = LiveConnectState::new();
    state.status.set(ConnectionStatus::Connected {
        address: "ws://127.0.0.1:9230".into(),
    });
    state.apply_snapshot(sample_snapshot(100));
    state.selected_id.set(Some(102));
    state.hovered_id.set(Some(103));

    let root = View::new()
        .style(Style::new().width(1280.0).height(720.0).column())
        .child(state.build_workspace_view());

    let mut tree = ViewTree::new(root).expect("3-pane tree");
    tree.compute_layout(1280.0, 720.0).expect("3-pane layout");

    let snap = tree.snapshot();

    fn find_by_label<'a>(
        node: &'a lumina::tools::WidgetSnapshot,
        lbl: &str,
    ) -> Option<&'a lumina::tools::WidgetSnapshot> {
        if node.label.as_deref() == Some(lbl) {
            return Some(node);
        }
        node.children.iter().find_map(|c| find_by_label(c, lbl))
    }

    let left = find_by_label(&snap, "Live widget tree").expect("left tree pane");
    let center = find_by_label(&snap, "Live layout wireframe").expect("center wireframe pane");
    let right = find_by_label(&snap, "Live property inspector").expect("right inspector pane");

    assert!(
        left.bounds[2] >= 220.0,
        "left pane too narrow: {:?}",
        left.bounds
    );
    assert!(
        center.bounds[2] >= 320.0,
        "center pane too narrow: {:?}",
        center.bounds
    );
    assert!(
        right.bounds[2] >= 240.0,
        "right pane too narrow: {:?}",
        right.bounds
    );

    assert!(
        left.bounds[3] >= 600.0,
        "left pane height collapsed: {:?}",
        left.bounds
    );
    assert!(
        center.bounds[3] >= 600.0,
        "center pane height collapsed: {:?}",
        center.bounds
    );
    assert!(
        right.bounds[3] >= 600.0,
        "right pane height collapsed: {:?}",
        right.bounds
    );

    // Strictly left-to-right with zero horizontal overlap.
    assert!(
        left.bounds[0] + left.bounds[2] <= center.bounds[0] + 1.0,
        "left and center panes overlap: left={:?} center={:?}",
        left.bounds,
        center.bounds
    );
    assert!(
        center.bounds[0] + center.bounds[2] <= right.bounds[0] + 1.0,
        "center and right panes overlap: center={:?} right={:?}",
        center.bounds,
        right.bounds
    );

    // Wireframe artboard sits inside the center pane with positive area.
    let (_, artboard) = tree
        .view_by_key("live-wireframe-artboard")
        .expect("live-wireframe-artboard key");
    assert!(
        artboard.width >= 100.0 && artboard.height >= 80.0,
        "artboard too small: {artboard:?}"
    );
    assert!(artboard.x >= center.bounds[0] - 0.5);
    assert!(artboard.x + artboard.width <= center.bounds[0] + center.bounds[2] + 0.5);
}

#[test]
fn live_tree_overflows_horizontally_for_deeply_nested_widgets() {
    use lumina::layout::TextMeasurer;

    struct FixedCharMeasurer;
    impl TextMeasurer for FixedCharMeasurer {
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

    ensure_test_theme();
    lumina_ui::viewport().set(lumina_ui::layout::Viewport {
        width: 1280.0,
        height: 720.0,
    });

    // Build a 14-level deep snapshot mimicking `widgets_demo` leaf controls.
    let mut node = WidgetSnapshot::default();
    node.id = 500;
    node.type_name = "Button".into();
    node.display_label = "Deeply Nested Primary Action Button".into();
    node.bounds = [200.0, 200.0, 180.0, 36.0];
    node.padding = [4.0; 4];
    node.role = Some("Button".into());
    node.label = Some("Deeply Nested Primary Action Button".into());
    node.text = Some("Submit".into());
    node.disabled = Some(false);
    for depth in (0..14).rev() {
        let mut parent = WidgetSnapshot::default();
        parent.id = 400 + depth as u64;
        parent.type_name = "View".into();
        parent.display_label = format!("Container level {depth}");
        parent.bounds = [0.0, 0.0, 1024.0, 720.0];
        parent.children = vec![node];
        node = parent;
    }

    let state = LiveConnectState::new();
    state.status.set(ConnectionStatus::Connected {
        address: "ws://127.0.0.1:9230".into(),
    });
    state.apply_snapshot(node);
    // Select the deepest leaf so all 14 ancestors auto-expand.
    state.select_node(Some(500));

    let root = View::new()
        .style(Style::new().width(1280.0).height(720.0).column())
        .child(state.build_workspace_view());

    let mut tree = ViewTree::new(root).expect("deep live tree");
    tree.compute_layout_with_text(1280.0, 720.0, &mut FixedCharMeasurer)
        .expect("layout");

    let (content_w, _) = tree
        .content_size_by_key("live-tree-scroll-viewport")
        .expect("live-tree-scroll-viewport content size");
    let (_, viewport) = tree
        .view_by_key("live-tree-scroll-viewport")
        .expect("live-tree-scroll-viewport bounds");

    assert!(
        content_w > viewport.width + 120.0,
        "deeply nested live tree ({content_w}px) must overflow viewport ({}px) so horizontal scrolling works",
        viewport.width
    );
}

#[test]
fn hex_color_parse_and_format_round_trip() {
    use super::snippet::{format_srgba_hex, parse_hex_srgba};

    let c6 = parse_hex_srgba("#2A2825").expect("6-digit hex");
    assert_eq!(format_srgba_hex(c6), "#2A2825");

    let c8 = parse_hex_srgba("F1CF8880").expect("8-digit hex without #");
    assert_eq!(format_srgba_hex(c8), "#F1CF8880");

    let c3 = parse_hex_srgba("#0f8").expect("3-digit shorthand");
    assert_eq!(format_srgba_hex(c3), "#00FF88");

    let c4 = parse_hex_srgba("#f084").expect("4-digit shorthand");
    assert_eq!(format_srgba_hex(c4), "#FF008844");

    assert!(parse_hex_srgba("").is_none());
    assert!(parse_hex_srgba("#12").is_none());
    assert!(parse_hex_srgba("#ZZZZZZ").is_none());
}

#[test]
fn format_live_overrides_rust_covers_single_multi_mut_and_leaf_text() {
    use lumina::{AlignItems, Dimension, FlexDirection, JustifyContent};
    use lumina_devtools::{LivePropertyField, LiveStyleSnapshot};

    let empty = LiveStyleSnapshot::default();
    assert_eq!(format_live_overrides_rust(&empty), None);

    // Single style method stays compact on one line.
    let mut single = LiveStyleSnapshot::default();
    single.opacity = 0.75;
    single.overridden_fields = vec![LivePropertyField::Opacity];
    assert_eq!(
        format_live_overrides_rust(&single).as_deref(),
        Some(".with_style(|s| s.opacity(0.75))")
    );

    // Leaf text alone emits no empty `.with_style(...)`.
    let mut text_only = LiveStyleSnapshot::default();
    text_only.text = Some("Hello \"world\"".into());
    text_only.font_size = Some(18.0);
    text_only.overridden_fields = vec![LivePropertyField::Text, LivePropertyField::FontSize];
    assert_eq!(
        format_live_overrides_rust(&text_only).as_deref(),
        Some(".text(\"Hello \\\"world\\\"\")\n.font_size(18.0)")
    );

    // Multi-property chain with deduplicated border and shorthand spacing.
    let mut multi = LiveStyleSnapshot::default();
    multi.width = Dimension::Px(240.0);
    multi.height = Dimension::Percent(100.0);
    multi.flex_direction = FlexDirection::Column;
    multi.justify_content = JustifyContent::SpaceBetween;
    multi.align_items = AlignItems::Center;
    multi.padding = [8.0, 16.0, 8.0, 16.0];
    multi.margin = [4.0; 4];
    multi.gap = 12.0;
    multi.background = [1.0, 0.0, 0.5, 1.0];
    multi.border_width = 2.0;
    multi.border_color = [1.0, 1.0, 1.0, 0.5];
    multi.corner_radius = [4.0, 8.0, 4.0, 8.0];
    multi.overridden_fields = vec![
        LivePropertyField::Width,
        LivePropertyField::Height,
        LivePropertyField::FlexDirection,
        LivePropertyField::JustifyContent,
        LivePropertyField::AlignItems,
        LivePropertyField::Padding,
        LivePropertyField::Margin,
        LivePropertyField::Gap,
        LivePropertyField::Background,
        LivePropertyField::BorderWidth,
        LivePropertyField::BorderColor,
        LivePropertyField::CornerRadius,
    ];
    let code = format_live_overrides_rust(&multi).expect("multi snippet");
    assert!(code.starts_with(".with_style(|s| {"));
    assert!(code.contains("s.width(240.0)"));
    assert!(code.contains(".height_percent(100.0)"));
    assert!(code.contains(".column()"));
    assert!(code.contains(".justify(JustifyContent::SpaceBetween)"));
    assert!(code.contains(".align(AlignItems::Center)"));
    assert!(code.contains(".padding_vh(Space::Px(8.0), Space::Px(16.0))"));
    assert!(code.contains(".margin(4.0)"));
    assert!(code.contains(".gap(Space::Px(12.0))"));
    assert!(code.contains(".background(Color::hex(0xFF0080))"));
    assert_eq!(code.matches(".border(").count(), 1);
    assert!(code.contains(".border(2.0, Color::hex(0xFFFFFF).with_alpha(0.5))"));
    assert!(code.contains(
        ".corner_radii([Radius::Px(4.0), Radius::Px(8.0), Radius::Px(4.0), Radius::Px(8.0)])"
    ));

    // Dimension::Auto / min-max Percent switches to `|mut s|` assignment form.
    let mut with_auto = LiveStyleSnapshot::default();
    with_auto.width = Dimension::Auto;
    with_auto.min_width = Dimension::Percent(50.0);
    with_auto.opacity = 0.5;
    with_auto.overridden_fields = vec![
        LivePropertyField::Width,
        LivePropertyField::MinWidth,
        LivePropertyField::Opacity,
    ];
    let auto_code = format_live_overrides_rust(&with_auto).expect("auto snippet");
    assert!(auto_code.starts_with(".with_style(|mut s| {"));
    assert!(auto_code.contains("s.width = Dimension::Auto;"));
    assert!(auto_code.contains("s.min_width = Dimension::Percent(50.0);"));
    assert!(auto_code.contains("s = s.opacity(0.5);"));

    // Intrinsic sizing keywords emit ergonomic builder methods on width/height.
    let mut with_fit = LiveStyleSnapshot::default();
    with_fit.width = Dimension::FitContent;
    with_fit.height = Dimension::MinContent;
    with_fit.overridden_fields = vec![LivePropertyField::Width, LivePropertyField::Height];
    let fit_code = format_live_overrides_rust(&with_fit).expect("fit snippet");
    assert!(fit_code.contains(".width_fit_content()"));
    assert!(fit_code.contains(".height_min_content()"));
}

#[test]
fn loopback_live_editing_round_trip_style_edits_resets_and_rebuild_churn() {
    use lumina::api::design::Space;
    use lumina::{Dimension, ViewId};
    use lumina_devtools::{KeyStability, LiveProperty, LivePropertyField};

    fn build_app_root(label_text: &str) -> (View, u64) {
        let leaf = View::new()
            .key("save-btn")
            .label("Save Button")
            .text(label_text)
            .font_size(14.0)
            .style(
                Style::new()
                    .width(96.0)
                    .height(32.0)
                    .padding(Space::Px(6.0))
                    .opacity(1.0),
            );
        let leaf_id = leaf.id().0;
        let root = View::new()
            .key("app-root")
            .style(Style::new().width(400.0).height(300.0).column())
            .child(leaf);
        (root, leaf_id)
    }

    let (root, leaf_id) = build_app_root("Save");
    let mut tree = ViewTree::new(root).expect("tree");
    tree.compute_layout(400.0, 300.0).expect("layout");

    let mut server = DevToolsServer::new(0);
    server.start().expect("start devtools server");
    let port = server.port();

    let state = LiveConnectState::new();
    state.connect(&format!("127.0.0.1:{port}"));

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            state.is_connected()
        }),
        "client should connect to loopback DevToolsServer"
    );

    // Helper that mimics lumina-ui's app loop command handling for live edits.
    let process_server = |srv: &DevToolsServer, vt: &mut ViewTree, sel: &mut Option<u64>| {
        let _ = srv.drain_input(None);
        for cmd in srv.drain_inspector_commands() {
            match cmd {
                InspectorCommand::Select { id } => *sel = Some(id),
                InspectorCommand::ClearSelection => *sel = None,
                InspectorCommand::RequestNodeStyle { id } => srv.send_node_style(vt, id),
                InspectorCommand::SetProperty { id, property } => {
                    vt.set_live_property(ViewId(id), property);
                    vt.compute_layout(400.0, 300.0).expect("relayout");
                    srv.send_node_style(vt, id);
                    srv.broadcast_snapshot(vt);
                }
                InspectorCommand::ClearProperty { id, field } => {
                    vt.clear_live_property(ViewId(id), field);
                    vt.compute_layout(400.0, 300.0).expect("relayout");
                    srv.send_node_style(vt, id);
                    srv.broadcast_snapshot(vt);
                }
                InspectorCommand::ClearAllProperties => {
                    vt.clear_all_live_properties();
                    vt.compute_layout(400.0, 300.0).expect("relayout");
                    if let Some(id) = *sel {
                        srv.send_node_style(vt, id);
                    }
                    srv.broadcast_snapshot(vt);
                }
                InspectorCommand::RequestSnapshot => srv.broadcast_snapshot(vt),
                _ => {}
            }
        }
    };

    let mut server_sel: Option<u64> = None;
    server.broadcast_snapshot(&tree);
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            state.snapshot.get_untracked().is_some()
        }),
        "client should receive initial snapshot"
    );

    // 1. Selecting the leaf automatically requests and populates NodeStyle.
    state.select_node(Some(leaf_id));
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            state
                .node_style
                .with_untracked(|s| s.as_ref().is_some_and(|st| st.id == leaf_id))
        }),
        "selecting node should fetch LiveStyleSnapshot"
    );
    let initial = state.node_style.get_untracked().expect("initial style");
    assert_eq!(initial.key_stability, KeyStability::Explicit);
    assert_eq!(initial.text.as_deref(), Some("Save"));
    assert_eq!(initial.font_size, Some(14.0));
    assert!(initial.overridden_fields.is_empty());

    // 2. Apply multiple live edits (layout, appearance, leaf text).
    state.set_live_property(leaf_id, LiveProperty::Width(Dimension::Px(180.0)));
    state.set_live_property(leaf_id, LiveProperty::Opacity(0.6));
    state.set_live_property(leaf_id, LiveProperty::Text("Apply".into()));

    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            tree.live_override_count() == 3
                && state.total_override_count.get_untracked() == 3
                && state.node_style.with_untracked(|s| {
                    s.as_ref().is_some_and(|st| {
                        st.overridden_fields.len() == 3
                            && st.text.as_deref() == Some("Apply")
                            && (st.opacity - 0.6).abs() < 1e-3
                    })
                })
        }),
        "live edits should apply on target ViewTree and sync back to LiveConnectState"
    );
    let edited = state.node_style.get_untracked().expect("edited style");
    let snippet = format_live_overrides_rust(&edited).expect("rust snippet");
    assert!(snippet.contains(".text(\"Apply\")"));
    assert!(snippet.contains("width(180.0)"));
    assert!(snippet.contains("opacity(0.6)"));

    // 3. Single-field clear restores Opacity while keeping Width + Text.
    state.clear_live_property(leaf_id, LivePropertyField::Opacity);
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            tree.live_override_count() == 2
                && state.total_override_count.get_untracked() == 2
                && state.node_style.with_untracked(|s| {
                    s.as_ref().is_some_and(|st| {
                        !st.overridden_fields.contains(&LivePropertyField::Opacity)
                            && (st.opacity - 1.0).abs() < 1e-3
                    })
                })
        }),
        "clearing Opacity should restore base value and decrement override count"
    );

    // 4. Target app rebuilds with fresh ViewIds; selection remaps AND re-fetches
    //    NodeStyle with the persisted overrides intact.
    let (rebuilt_root, new_leaf_id) = build_app_root("Save");
    assert_ne!(new_leaf_id, leaf_id);
    tree.set_root(rebuilt_root).expect("set_root");
    tree.compute_layout(400.0, 300.0).expect("relayout");
    server.broadcast_snapshot(&tree);
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            state.selected_id.get_untracked() == Some(new_leaf_id)
                && state.node_style.with_untracked(|s| {
                    s.as_ref().is_some_and(|st| {
                        st.id == new_leaf_id
                            && st.overridden_fields.len() == 2
                            && st.text.as_deref() == Some("Apply")
                    })
                })
        }),
        "rebuilt tree should remap selection and fetch persisted live overrides"
    );

    // 5. Reset Node clears all remaining overrides on the selected widget.
    state.reset_selected_node();
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            tree.live_override_count() == 0
                && state.total_override_count.get_untracked() == 0
                && state.node_style.with_untracked(|s| {
                    s.as_ref().is_some_and(|st| st.overridden_fields.is_empty())
                })
        }),
        "Reset Node should clear all active overrides on the selected node"
    );

    // 6. Reset All clears overrides across the entire tree.
    let root_id = tree.root().id().0;
    state.set_live_property(root_id, LiveProperty::Gap(16.0));
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            tree.live_override_count() == 1
        }),
        "root override should apply"
    );
    state.clear_all_properties();
    assert!(
        eventually(Duration::from_secs(2), || {
            process_server(&server, &mut tree, &mut server_sel);
            state.poll_events();
            tree.live_override_count() == 0 && state.total_override_count.get_untracked() == 0
        }),
        "ClearAllProperties should reset all active overrides"
    );

    // 7. NodeStyleNotFound clears stale node_style cleanly.
    server.send_node_style(&tree, 999_999);
    state.selected_id.set(Some(999_999));
    assert!(
        eventually(Duration::from_secs(2), || {
            state.poll_events();
            state.node_style.get_untracked().is_none()
        }),
        "NodeStyleNotFound for selected ID should clear node_style"
    );

    state.disconnect();
    server.stop();
}

#[test]
fn live_inspector_editing_ui_layout_populated_with_overrides_and_leaf_text() {
    use lumina::Dimension;
    use lumina::layout::TextMeasurer;
    use lumina_devtools::{KeyStability, LivePropertyField, LiveStyleSnapshot};

    struct FixedCharMeasurer;
    impl TextMeasurer for FixedCharMeasurer {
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
                text.chars().count() as f32 * (font_size * 0.55),
                line_height,
            )
        }
    }

    ensure_test_theme();
    lumina_ui::viewport().set(lumina_ui::layout::Viewport {
        width: 1280.0,
        height: 720.0,
    });

    for &inspector_w in &[320.0_f32, 240.0_f32] {
        let state = LiveConnectState::new();
        state.right_width.set(inspector_w);
        state.status.set(ConnectionStatus::Connected {
            address: "ws://127.0.0.1:9230".into(),
        });
        state.apply_snapshot(sample_snapshot(100));
        state.selected_id.set(Some(102)); // Button "Save"

        let mut style = LiveStyleSnapshot::default();
        style.id = 102;
        style.key_stability = KeyStability::Positional;
        style.padding = [6.0, 12.0, 6.0, 12.0]; // triggers Individual 2x2 grid
        style.margin = [4.0, 4.0, 4.0, 4.0];
        style.gap = 8.0;
        style.width = Dimension::Px(96.0);
        style.height = Dimension::Px(32.0);
        style.min_width = Dimension::Px(64.0); // auto-opens Min / Max Constraints
        style.background = [0.18, 0.42, 0.85, 1.0];
        style.border_width = 1.0;
        style.border_color = [1.0, 1.0, 1.0, 0.4];
        style.corner_radius = [6.0, 6.0, 6.0, 6.0];
        style.opacity = 0.85;
        style.text = Some("Save".into());
        style.font_size = Some(14.0);
        style.text_color = Some([1.0, 1.0, 1.0, 1.0]);
        style.overridden_fields = vec![
            LivePropertyField::Padding,
            LivePropertyField::Width,
            LivePropertyField::Background,
            LivePropertyField::Opacity,
            LivePropertyField::Text,
        ];
        style.total_override_count = 5;
        state.total_override_count.set(5);
        state.node_style.set(Some(style));

        let root = View::new()
            .style(Style::new().width(1280.0).height(720.0).column())
            .child(state.build_workspace_view());

        let mut tree = ViewTree::new(root).expect("populated live inspector tree");
        tree.compute_layout_with_text(1280.0, 720.0, &mut FixedCharMeasurer)
            .expect("populated live inspector layout");

        let snap = tree.snapshot();
        fn find_by_label<'a>(
            node: &'a lumina::tools::WidgetSnapshot,
            lbl: &str,
        ) -> Option<&'a lumina::tools::WidgetSnapshot> {
            if node.label.as_deref() == Some(lbl) {
                return Some(node);
            }
            node.children.iter().find_map(|c| find_by_label(c, lbl))
        }

        let inspector = find_by_label(&snap, "Live property inspector").expect("inspector pane");
        assert!(
            inspector.bounds[2] >= 238.0,
            "inspector pane width collapsed at right_width={inspector_w}: {:?}",
            inspector.bounds
        );
        assert!(
            inspector.bounds[3] >= 600.0,
            "inspector pane height collapsed at right_width={inspector_w}: {:?}",
            inspector.bounds
        );

        // Header, top divider, scroll wrapper, footer divider, and sticky
        // override footer must stack vertically without overlapping or collapsing.
        assert!(
            inspector.children.len() >= 5,
            "populated inspector panel should have header, divider, body, footer divider, and override footer"
        );
        let mut prev_bottom = inspector.bounds[1] - 0.5;
        for child in &inspector.children {
            assert!(
                child.bounds[1] >= prev_bottom - 0.5,
                "inspector child overlapped previous section at width={inspector_w}: prev_bottom={prev_bottom}, bounds={:?}",
                child.bounds
            );
            assert!(
                child.bounds[3] >= 1.0,
                "inspector section/separator collapsed at width={inspector_w}: {:?}",
                child.bounds
            );
            prev_bottom = child.bounds[1] + child.bounds[3];
        }

        // Scroll viewport retains generous height even with the sticky override footer.
        let (_, scroll_vp) = tree
            .view_by_key("live-inspector-scroll-viewport")
            .expect("live-inspector-scroll-viewport");
        let (_, content_h) = tree
            .content_size_by_key("live-inspector-scroll-viewport")
            .expect("live-inspector content size");
        assert!(
            scroll_vp.height >= 460.0,
            "inspector scroll viewport crushed at width={inspector_w}: {scroll_vp:?}"
        );
        assert!(
            content_h > scroll_vp.height + 100.0,
            "populated editing inspector ({content_h}px) should exceed viewport ({}px)",
            scroll_vp.height
        );

        // Sticky override footer + Copy Rust + Reset Node sit cleanly below the scroll viewport.
        let (_, bar) = tree
            .view_by_key("live-override-action-bar")
            .expect("live-override-action-bar");
        assert!(
            bar.y >= scroll_vp.y + scroll_vp.height - 0.5,
            "sticky override footer should sit below scroll viewport: bar={bar:?} vp={scroll_vp:?}"
        );
        let (_, copy_btn) = tree
            .view_by_key("live-copy-rust-btn")
            .expect("live-copy-rust-btn");
        let (_, reset_btn) = tree
            .view_by_key("live-reset-node-btn")
            .expect("live-reset-node-btn");
        assert!(bar.width >= 180.0 && bar.height >= 24.0, "bar: {bar:?}");
        assert!(
            copy_btn.width >= 40.0 && copy_btn.height >= 20.0,
            "copy_btn: {copy_btn:?}"
        );
        assert!(
            reset_btn.width >= 40.0 && reset_btn.height >= 20.0,
            "reset_btn: {reset_btn:?}"
        );
        assert!(
            copy_btn.x + copy_btn.width <= reset_btn.x + 0.5,
            "Copy Rust and Reset Node overlapped at width={inspector_w}: copy={copy_btn:?} reset={reset_btn:?}"
        );
        assert!(
            reset_btn.x + reset_btn.width <= bar.x + bar.width + 0.5,
            "Reset Node overflowed override action bar at width={inspector_w}: reset={reset_btn:?} bar={bar:?}"
        );
    }
}

#[test]
fn live_tree_reveal_scrolls_offscreen_selection_and_latches_across_rebuild_churn() {
    use lumina_ui::ScrollState;
    use lumina_ui::widgets::TreeNode;

    // Build a tree with 20 flat siblings plus a deeply nested branch at the bottom.
    let mut deep = TreeNode::leaf(hash_path(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), ());
    for depth in (0..13).rev() {
        let mut p = vec![20usize];
        p.extend(std::iter::repeat_n(0usize, depth));
        deep = TreeNode::new(hash_path(&p), ()).children(vec![deep]);
    }
    let mut children: Vec<TreeNode<()>> = (0..20)
        .map(|i| TreeNode::leaf(hash_path(&[i]), ()))
        .collect();
    children.push(deep);
    let tree_nodes = vec![TreeNode::new(hash_path(&[]), ()).children(children)];

    let deep_hash = hash_path(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let state = LiveConnectState::new();

    // Seed a small viewport (200x112 = 4 rows tall) with a manual clock.
    let mut scroll = ScrollState::new().with_manual_clock();
    scroll.set_vertical_bounds(40.0 * 28.0, 112.0);
    scroll.set_horizontal_bounds(500.0, 200.0);
    state.tree_scroll.scroll_signal().set(scroll);

    state.reveal_selected_tree_row(&tree_nodes, Some(deep_hash), 28.0, 12.0);

    // Ancestors must have been expanded so the deep node is reachable.
    assert!(
        state
            .expanded_paths
            .get_untracked()
            .contains(&hash_path(&[]))
    );
    assert!(
        state
            .expanded_paths
            .get_untracked()
            .contains(&hash_path(&[20]))
    );

    // Advance physics: both vertical and horizontal scroll offsets must advance
    // to bring row ~34 at depth 14 into the 200x112 viewport.
    let mut s = state.tree_scroll.scroll_signal().get_untracked();
    for _ in 0..80 {
        s.advance_time(0.05);
        s.tick(0.05);
    }
    assert!(
        s.offset() > 500.0,
        "off-screen deep live tree row must scroll vertically into view, got y={}",
        s.offset()
    );
    assert!(
        s.offset_x() > 40.0,
        "deeply indented live tree row must scroll horizontally into view, got x={}",
        s.offset_x()
    );

    // Manual scroll back to top must NOT be overridden when revealing the same
    // structural path again (e.g. after a target app rebuild churns ViewIds).
    s.scroll_to_xy(0.0, 0.0, false);
    state.tree_scroll.scroll_signal().set(s);
    state.reveal_selected_tree_row(&tree_nodes, Some(deep_hash), 28.0, 12.0);
    let mut after = state.tree_scroll.scroll_signal().get_untracked();
    for _ in 0..20 {
        after.advance_time(0.05);
        after.tick(0.05);
    }
    assert!(
        after.offset().abs() < 0.5,
        "unchanged structural selection must stay latched and not yank scroll back, got y={}",
        after.offset()
    );
}

#[test]
fn normalize_listen_addr_handles_common_inputs_and_errors() {
    assert_eq!(normalize_listen_addr("9229").unwrap(), "127.0.0.1:9229");
    assert_eq!(normalize_listen_addr(":9230").unwrap(), "127.0.0.1:9230");
    assert_eq!(
        normalize_listen_addr("localhost:9231").unwrap(),
        "127.0.0.1:9231"
    );
    assert_eq!(
        normalize_listen_addr("ws://127.0.0.1:9232").unwrap(),
        "127.0.0.1:9232"
    );
    assert_eq!(normalize_listen_addr("127.0.0.1:0").unwrap(), "127.0.0.1:0");
    assert!(normalize_listen_addr("").is_err());
    assert!(normalize_listen_addr("   ").is_err());
    assert!(normalize_listen_addr("http://127.0.0.1:9229").is_err());
    assert!(normalize_listen_addr("127.0.0.1 9229").is_err());
    assert!(normalize_listen_addr("127.0.0.1").is_err());
}

#[test]
fn listen_mode_accepts_browser_client_and_survives_page_reload() {
    let state = LiveConnectState::new();
    state.listen("127.0.0.1:0");

    // Wait for the listener thread to bind an ephemeral port and publish its URL.
    let mut bound_url = String::new();
    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            if let ConnectionStatus::Listening { address } = state.status.get_untracked()
                && !address.ends_with(":0")
            {
                bound_url = address;
                return true;
            }
            false
        }),
        "listener should bind an ephemeral port and report ConnectionStatus::Listening"
    );

    // First browser tab connects out to Builder's listener.
    let (mut browser_ws, _) =
        tungstenite::connect(bound_url.as_str()).expect("browser client connect");
    if let tungstenite::stream::MaybeTlsStream::Plain(stream) = browser_ws.get_mut() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    }

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            state.is_connected()
        }),
        "builder should transition to Connected when browser dials in"
    );

    // Builder immediately requests an initial snapshot and the window list.
    let first_msg = browser_ws.read().expect("initial RequestSnapshot");
    assert!(
        matches!(
            first_msg,
            tungstenite::Message::Text(ref t)
                if matches!(
                    serde_json::from_str::<ProtocolMessage>(t),
                    Ok(ProtocolMessage::Command(InspectorCommand::RequestSnapshot))
                )
        ),
        "expected RequestSnapshot from builder, got {first_msg:?}"
    );
    let second_msg = browser_ws.read().expect("initial ListWindows");
    assert!(
        matches!(
            second_msg,
            tungstenite::Message::Text(ref t)
                if matches!(
                    serde_json::from_str::<ProtocolMessage>(t),
                    Ok(ProtocolMessage::Command(InspectorCommand::ListWindows))
                )
        ),
        "expected ListWindows from builder, got {second_msg:?}"
    );

    // Browser sends a snapshot.
    let snap1_json = serde_json::to_string(&ProtocolMessage::Snapshot {
        root: sample_snapshot(100),
    })
    .expect("serialize snapshot");
    browser_ws
        .send(tungstenite::Message::Text(snap1_json.into()))
        .expect("send snapshot");
    browser_ws.flush().expect("flush snapshot");

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            state
                .snapshot
                .with_untracked(|s| s.as_ref().is_some_and(|r| r.id == 100))
        }),
        "builder should ingest snapshot pushed by browser client"
    );

    // Builder sends a Highlight command; browser receives it.
    state.hover_node(Some(102));
    let cmd_msg = browser_ws.read().expect("Highlight command");
    assert!(
        matches!(
            cmd_msg,
            tungstenite::Message::Text(ref t)
                if matches!(
                    serde_json::from_str::<ProtocolMessage>(t),
                    Ok(ProtocolMessage::Command(InspectorCommand::Highlight { id: 102 }))
                )
        ),
        "expected Highlight {{ id: 102 }} on browser socket, got {cmd_msg:?}"
    );

    // Simulate browser tab reload: close the first socket.
    let _ = browser_ws.close(None);
    drop(browser_ws);

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            matches!(
                state.status.get_untracked(),
                ConnectionStatus::Listening { .. }
            ) && state.snapshot.with_untracked(Option::is_none)
        }),
        "after browser closes/reloads, builder must stay Listening and clear stale snapshot"
    );

    // Reloaded browser tab reconnects on the exact same port.
    let (mut reloaded_ws, _) =
        tungstenite::connect(bound_url.as_str()).expect("reloaded browser reconnect");
    let snap2_json = serde_json::to_string(&ProtocolMessage::Snapshot {
        root: sample_snapshot(200),
    })
    .expect("serialize second snapshot");
    reloaded_ws
        .send(tungstenite::Message::Text(snap2_json.into()))
        .expect("send second snapshot");
    reloaded_ws.flush().expect("flush second snapshot");

    assert!(
        eventually(Duration::from_secs(3), || {
            state.poll_events();
            state.is_connected()
                && state
                    .snapshot
                    .with_untracked(|s| s.as_ref().is_some_and(|r| r.id == 200))
        }),
        "reloaded browser tab should seamlessly re-attach and stream new snapshots"
    );

    state.disconnect();
    assert_eq!(state.status.get_untracked(), ConnectionStatus::Disconnected);
}

#[test]
fn listen_dialog_layout_with_listening_and_error_banners_has_non_overlapping_regions() {
    ensure_test_theme();

    for status in [
        ConnectionStatus::Disconnected,
        ConnectionStatus::Listening {
            address: "ws://127.0.0.1:9229".into(),
        },
        ConnectionStatus::Error {
            address: "ws://127.0.0.1:9229".into(),
            message: "Could not bind 127.0.0.1:9229: Address already in use".into(),
        },
    ] {
        let state = LiveConnectState::new();
        state.mode.set(ConnectMode::Listen);
        state.status.set(status.clone());

        let dialog_view = build_connect_dialog_content(&state);
        let mut tree = ViewTree::new(dialog_view).expect("listen dialog tree");
        tree.compute_layout(1280.0, 800.0)
            .expect("listen dialog layout");

        let root_bounds = tree.get_bounds(tree.root().id()).expect("root bounds");
        assert!(
            root_bounds.width >= 440.0,
            "listen dialog width too narrow for {status:?}: {root_bounds:?}"
        );
        let top_children = tree.root().child_views();
        assert!(
            top_children.len() >= 3,
            "dialog_shell should have header, body, footer for {status:?}"
        );
        let mut prev_bottom = root_bounds.y - 0.5;
        for child in top_children {
            let b = tree.get_bounds(child.id()).expect("child bounds");
            assert!(
                b.y >= prev_bottom - 0.5,
                "dialog_shell section overlapped for {status:?}: prev_bottom={prev_bottom}, bounds={b:?}"
            );
            assert!(
                b.height >= 1.0,
                "dialog_shell section/separator collapsed for {status:?}: {b:?}"
            );
            prev_bottom = b.y + b.height;
        }
    }
}

#[test]
fn live_connect_trace_tab_loads_binary_capture_and_lays_out() {
    ensure_test_theme();

    use lumina_devtools::trace::{
        CallsiteInfo, CallsiteKind, FieldEntry, FieldValue, FrameChunk, TraceCapture,
        TraceCaptureMetadata, TraceLevel, TraceRecord, WireframeNode,
    };

    let capture = TraceCapture::new(
        TraceCaptureMetadata::default(),
        vec![
            "lumina.frame".into(),
            "lumina::engine".into(),
            "Damage region marked".into(),
            "rect".into(),
            "Root".into(),
        ],
        vec![
            CallsiteInfo::new(0, 0, 1, TraceLevel::Trace, CallsiteKind::Span),
            CallsiteInfo::new(1, 2, 1, TraceLevel::Trace, CallsiteKind::Event),
        ],
        vec![
            FrameChunk::new(
                1,
                0,
                4_200,
                (1280, 720),
                vec![
                    TraceRecord::SpanOpen {
                        wire_id: 1,
                        parent_id: None,
                        callsite_id: 0,
                        ts_us: 0,
                        fields: Vec::new(),
                    },
                    TraceRecord::Event {
                        span_id: Some(1),
                        callsite_id: 1,
                        ts_us: 1_000,
                        message: Some(2),
                        fields: vec![FieldEntry::new(
                            3,
                            FieldValue::Rect([20.0, 30.0, 200.0, 50.0]),
                        )],
                    },
                    TraceRecord::SpanClose {
                        wire_id: 1,
                        duration_us: 4_200,
                    },
                ],
            )
            .with(|f| {
                f.wireframe = Some(vec![WireframeNode::new(1, 4, [0.0, 0.0, 1280.0, 720.0])]);
            }),
        ],
    );

    let bytes = capture.encode_bytes();
    let state = LiveConnectState::new();
    assert_eq!(state.active_tab.get_untracked(), LiveConnectTab::Inspect);

    // Regression: synchronously rebuilding the Live Connect workspace from an
    // Effect observing `active_tab` must not panic with `RefCell already mutably
    // borrowed` when `load_trace_bytes` transitions from `Inspect` to `Trace`.
    let rebuilt_on_trace = std::rc::Rc::new(std::cell::Cell::new(false));
    let _guard = {
        let s = state.clone();
        let flag = std::rc::Rc::clone(&rebuilt_on_trace);
        lumina::Effect::new(move || {
            if s.active_tab.get() == LiveConnectTab::Trace {
                let _ = s.build_workspace_view();
                flag.set(true);
            }
        })
    };

    state.load_trace_bytes(&bytes, Some("test.lumina-trace".into()));
    assert_eq!(state.active_tab.get_untracked(), LiveConnectTab::Trace);
    assert!(rebuilt_on_trace.get());
    assert!(state.trace_panel.borrow().has_session());

    let host = View::new()
        .style(Style::new().width(1280.0).height(800.0).column())
        .child(state.build_workspace_view());
    let mut tree = ViewTree::new(host).expect("live connect trace workspace tree");
    tree.compute_layout(1280.0, 800.0)
        .expect("live connect trace workspace layout");
    let ws = &tree.root().child_views()[0];
    let bounds = tree.get_bounds(ws.id()).expect("workspace bounds");
    assert!(
        bounds.width >= 1200.0 && bounds.height >= 760.0,
        "expected Live Connect Trace workspace to fill host pane, got {bounds:?}"
    );
}

#[test]
fn loopback_multi_window_list_select_snapshot_refresh_and_closed_error() {
    use lumina_devtools::WindowSummary;

    let mut server = DevToolsServer::new(0);
    server.set_windows(
        vec![
            WindowSummary::new("primary", "Main Editor", 2560, 1440, 2.0, true, true),
            WindowSummary::new("window-2", "Inspector", 800, 1200, 2.0, false, false),
        ],
        Some("primary".into()),
    );
    server.start().expect("start devtools server");
    let port = server.port();

    let state = LiveConnectState::new();
    state.connect(&format!("127.0.0.1:{port}"));

    // Connect triggers ListWindows automatically and populates remote_windows + selected_window_id.
    assert!(
        eventually(Duration::from_secs(3), || {
            let _ = server.take_pending_window_select();
            state.poll_events();
            state.is_connected() && state.remote_windows.get_untracked().len() == 2
        }),
        "client should receive WindowList on connect"
    );
    assert_eq!(
        state.selected_window_id.get_untracked().as_deref(),
        Some("primary")
    );

    // Seed a stale selection + node style to verify switching clears them cleanly.
    state.apply_snapshot(sample_snapshot(10));
    state.select_node(Some(12));
    assert_eq!(state.selected_id.get_untracked(), Some(12));
    let _ = server.drain_input(None);
    let _ = server.drain_inspector_commands();

    // Switch to the secondary window -> server receives SelectWindow("window-2").
    state.select_window("window-2");
    assert!(
        eventually(Duration::from_secs(2), || {
            server.take_pending_window_select().as_deref() == Some("window-2")
        }),
        "server should receive SelectWindow(window-2)"
    );

    // Server acknowledges switch; client updates selected_window_id, clears stale selection,
    // and requests a fresh Snapshot.
    server.send_window_selected("window-2");
    assert!(
        eventually(Duration::from_secs(2), || {
            state.poll_events();
            state.selected_window_id.get_untracked().as_deref() == Some("window-2")
        }),
        "client should apply WindowSelected(window-2)"
    );
    assert_eq!(
        state.selected_id.get_untracked(),
        None,
        "switching windows must clear stale selected widget ID"
    );
    assert!(
        state.node_style.get_untracked().is_none(),
        "switching windows must clear stale node style"
    );
    assert!(
        eventually(Duration::from_secs(2), || {
            let _ = server.drain_input(None);
            server
                .drain_inspector_commands()
                .iter()
                .any(|c| matches!(c, InspectorCommand::RequestSnapshot))
        }),
        "client must request a fresh Snapshot after WindowSelected"
    );

    // Selecting a closed window triggers WindowSelectFailed -> client refreshes ListWindows.
    server.set_windows(
        vec![WindowSummary::new(
            "primary",
            "Main Editor",
            2560,
            1440,
            2.0,
            true,
            true,
        )],
        Some("primary".into()),
    );
    state.select_window("window-99");
    assert!(
        eventually(Duration::from_secs(2), || {
            server.take_pending_window_select().as_deref() == Some("window-99")
        }),
        "server should receive SelectWindow(window-99)"
    );
    server.send_window_select_failed("window-99", "Window is no longer open");
    assert!(
        eventually(Duration::from_secs(2), || {
            let _ = server.take_pending_window_select();
            state.poll_events();
            state.remote_windows.get_untracked().len() == 1
        }),
        "WindowSelectFailed must trigger a ListWindows refresh"
    );
    assert_eq!(
        state.selected_window_id.get_untracked().as_deref(),
        Some("primary")
    );

    state.disconnect();
    server.stop();
}

#[test]
fn live_connect_toolbar_with_three_windows_and_pop_out_lays_out_cleanly() {
    use lumina::layout::TextMeasurer;

    struct FixedCharMeasurer;
    impl TextMeasurer for FixedCharMeasurer {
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
                text.chars().count() as f32 * (font_size * 0.55),
                line_height,
            )
        }
    }

    ensure_test_theme();

    for (detached, (win_w, win_h)) in [
        (false, (1040.0_f32, 680.0_f32)),
        (false, (720.0_f32, 460.0_f32)),
        (true, (1040.0_f32, 680.0_f32)),
        (true, (720.0_f32, 460.0_f32)),
    ] {
        lumina_ui::reset_build_ids();
        let state = LiveConnectState::new();
        state.status.set(ConnectionStatus::Connected {
            address: "ws://127.0.0.1:9229".into(),
        });
        state.detached.set(detached);
        state.remote_windows.set(vec![
            WindowSummary::new("primary", "Main Editor", 2560, 1440, 2.0, true, true),
            WindowSummary::new("preview", "Live Preview", 1280, 800, 2.0, false, false),
            WindowSummary::new("inspector", "Inspector", 720, 960, 2.0, false, false),
        ]);
        state.selected_window_id.set(Some("primary".into()));
        state.apply_snapshot(sample_snapshot(1));

        let view = state.build_workspace_view_with_window_action(Some(std::rc::Rc::new(|| {})));
        let mut tree = ViewTree::new(view).expect("live connect view tree");
        tree.compute_layout_with_text(win_w, win_h, &mut FixedCharMeasurer)
            .expect("live connect layout");

        let (top_bar_id, bar_b) = tree
            .view_by_key("live-connect-top-bar")
            .expect("live-connect-top-bar");
        assert!(
            bar_b.width >= win_w - 1.0 && bar_b.height >= 24.0,
            "detached={detached} {win_w}x{win_h}: top bar collapsed: {bar_b:?}"
        );

        let (_, switcher_b) = tree
            .view_by_key("live-connect-window-switcher")
            .expect("live-connect-window-switcher");
        assert!(
            switcher_b.width >= 60.0 && switcher_b.height >= 16.0,
            "detached={detached} {win_w}x{win_h}: window switcher collapsed: {switcher_b:?}"
        );

        let (_, sep_b) = tree
            .view_by_key("live-connect-window-sep")
            .expect("live-connect-window-sep");
        assert!(
            sep_b.width >= 1.0 && sep_b.height >= 12.0,
            "detached={detached} {win_w}x{win_h}: window separator collapsed: {sep_b:?}"
        );

        let action_key = if detached {
            "live-connect-dock-back-btn"
        } else {
            "live-connect-pop-out-btn"
        };
        let (_, action_b) = tree.view_by_key(action_key).expect(action_key);
        assert!(
            action_b.width >= 20.0 && action_b.height >= 20.0,
            "detached={detached} {win_w}x{win_h}: {action_key} collapsed: {action_b:?}"
        );
        assert!(
            action_b.x + action_b.width <= win_w + 0.5,
            "detached={detached} {win_w}x{win_h}: {action_key} clipped past right edge: {action_b:?}"
        );

        // Verify direct children of the toolbar do not overlap horizontally or clip.
        let mut child_ids = Vec::new();
        tree.for_each_view(|v| {
            if v.id() == top_bar_id {
                child_ids = v.child_views().iter().map(|c| c.id()).collect();
            }
        });
        assert!(!child_ids.is_empty(), "top bar must have child items");
        let mut prev_right: Option<f32> = None;
        for cid in child_ids {
            let cb = tree.get_bounds(cid).expect("toolbar child bounds");
            if let Some(pr) = prev_right {
                assert!(
                    cb.x >= pr - 0.5,
                    "detached={detached} {win_w}x{win_h}: toolbar child overlap prev_right={pr} next={cb:?}"
                );
            }
            assert!(
                cb.x + cb.width <= win_w + 0.5,
                "detached={detached} {win_w}x{win_h}: toolbar child overflowed right edge: {cb:?}"
            );
            prev_right = Some(cb.x + cb.width);
        }
    }
}
