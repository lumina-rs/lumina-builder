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
    WidgetSnapshot {
        id: base_id,
        type_name: "View".into(),
        display_label: "Root".into(),
        bounds: [0.0, 0.0, 1024.0, 720.0],
        padding: [16.0, 16.0, 16.0, 16.0],
        margin: [0.0; 4],
        children: vec![
            WidgetSnapshot {
                id: base_id + 1,
                type_name: "Nav".into(),
                display_label: "Header".into(),
                bounds: [16.0, 16.0, 992.0, 48.0],
                padding: [8.0, 12.0, 8.0, 12.0],
                margin: [0.0, 0.0, 12.0, 0.0],
                role: Some("Nav".into()),
                label: Some("Header".into()),
                children: vec![WidgetSnapshot {
                    id: base_id + 2,
                    type_name: "Button".into(),
                    display_label: "Save".into(),
                    bounds: [28.0, 24.0, 96.0, 32.0],
                    padding: [6.0, 12.0, 6.0, 12.0],
                    margin: [0.0; 4],
                    role: Some("Button".into()),
                    label: Some("Save".into()),
                    text: Some("Save".into()),
                    focused: Some(true),
                    children: vec![],
                    ..Default::default()
                }],
                ..Default::default()
            },
            WidgetSnapshot {
                id: base_id + 3,
                type_name: "Button".into(),
                display_label: "Cancel".into(),
                bounds: [16.0, 80.0, 120.0, 36.0],
                padding: [6.0, 12.0, 6.0, 12.0],
                margin: [4.0, 4.0, 4.0, 4.0],
                role: Some("Button".into()),
                label: Some("Cancel".into()),
                text: Some("Cancel".into()),
                disabled: Some(true),
                children: vec![],
                ..Default::default()
            },
        ],
        ..Default::default()
    }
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
    let mut node = WidgetSnapshot {
        id: 500,
        type_name: "Button".into(),
        display_label: "Deeply Nested Primary Action Button".into(),
        bounds: [200.0, 200.0, 180.0, 36.0],
        padding: [4.0; 4],
        margin: [0.0; 4],
        children: vec![],
        role: Some("Button".into()),
        label: Some("Deeply Nested Primary Action Button".into()),
        text: Some("Submit".into()),
        value: None,
        disabled: Some(false),
        expanded: None,
        selected: None,
        checked: None,
        focused: None,
    };
    for depth in (0..14).rev() {
        node = WidgetSnapshot {
            id: 400 + depth as u64,
            type_name: "View".into(),
            display_label: format!("Container level {depth}"),
            bounds: [0.0, 0.0, 1024.0, 720.0],
            padding: [0.0; 4],
            margin: [0.0; 4],
            children: vec![node],
            role: None,
            label: None,
            text: None,
            value: None,
            disabled: None,
            expanded: None,
            selected: None,
            checked: None,
            focused: None,
        };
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
