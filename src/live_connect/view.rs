//! 3-pane Live Connect workspace view:
//!
//! ```text
//! ┌──────────────────┬───────────────────────────────────┬──────────────────────────┐
//! │ Live Widget Tree │     Live Layout Wireframe Map     │      Live Inspector      │
//! └──────────────────┴───────────────────────────────────┴──────────────────────────┘
//! ```

use std::collections::HashMap;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, JustifyContent, Overflow, Position,
    Role, Style, StyleOverride, View,
};
use lumina_devtools::WidgetSnapshot;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, ScrollAxis, TreeNode, panel, scroll_view, split_view,
    text_input, tree_view,
};
use lumina_ui::{Radius, component};

use super::{
    ConnectionStatus, LiveConnectState, breadcrumb_for_id, count_nodes, find_node_by_id, hash_path,
    node_short_name,
};

/// Upper cap on individual wireframe boxes rendered simultaneously so extreme
/// virtualized/debug trees stay within 60 Hz layout budgets. Selected and
/// hovered nodes are always rendered even if the tree exceeds this cap.
const MAX_WIREFRAME_BOXES: usize = 500;

/// Minimum wireframe pane dimensions when computing the auto-fit scale.
const WIREFRAME_PADDING: f32 = 24.0;

impl LiveConnectState {
    /// Builds the 3-pane Live Connect workspace body.
    pub fn build_workspace_view(&self) -> View {
        let left_pane = component("live_tree_pane", {
            let state = self.clone();
            move || build_live_tree_pane(&state)
        });

        let center_pane = component("live_wireframe_pane", {
            let state = self.clone();
            move || build_live_wireframe_pane(&state)
        });

        let right_pane = component("live_inspector_pane", {
            let state = self.clone();
            move || build_live_inspector_pane(&state)
        });

        let center_and_right = split_view(center_pane, right_pane)
            .second_size(&self.right_width)
            .min_first(320.0)
            .min_second(240.0)
            .max_second(480.0)
            .build()
            .with_style(|s| {
                s.flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .height_percent(100.0)
            });

        split_view(left_pane, center_and_right)
            .first_size(&self.left_width)
            .min_first(220.0)
            .max_first(460.0)
            .min_second(520.0)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
    }
}

// =============================================================================
// Left Pane: Live Widget Tree
// =============================================================================

#[derive(Clone)]
struct LiveRowData {
    view_id: u64,
    type_name: String,
    summary: String,
    is_focused: bool,
}

fn build_live_tree_pane(state: &LiveConnectState) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let body = theme.text_style(TextTier::Body);
    let widget_icons = WidgetIcons::current();

    let status = state.status.get();
    let snapshot = state.snapshot.get();
    let selected_id = state.selected_id.get();
    let hovered_id = state.hovered_id.get();
    let query = state.search_query.get().trim().to_lowercase();

    let addr_label = status.short_address().unwrap_or("Disconnected").to_string();
    let status_dot_color = match status {
        ConnectionStatus::Connected { .. } => tc.success,
        ConnectionStatus::Connecting { .. } => tc.warning,
        ConnectionStatus::Error { .. } => tc.error,
        ConnectionStatus::Disconnected => tc.text_tertiary,
    };

    let dot = View::new().style(
        Style::new()
            .width(8.0)
            .height(8.0)
            .corner_radius(Radius::Full)
            .background(status_dot_color)
            .flex_shrink(0.0),
    );
    let addr_text = label(&addr_label)
        .typography(caption)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build()
        .with_style(|s| s.min_width(0.0).flex_grow(1.0));

    let disconnect_btn = widgets::button("Disconnect")
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Small)
        .build()
        .on_click({
            let state = state.clone();
            move || state.disconnect()
        });

    let header = hstack([dot, addr_text, disconnect_btn])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .flex_shrink(0.0)
        });

    let search_bar = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .padding_edges(Space::Px(0.0), Space::Md, Space::Sm, Space::Md)
                .flex_shrink(0.0),
        )
        .child(
            text_input(&state.search_query)
                .placeholder("Filter widgets\u{2026}")
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );

    let sep = divider().build().with_style(|s| s.flex_shrink(0.0));

    let content = match snapshot {
        None => View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .padding(Space::Lg),
            )
            .child(
                label("Waiting for first widget snapshot\u{2026}")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
            ),
        Some(ref root) => {
            let mut hash_to_id = HashMap::new();
            let mut selected_hash = None;
            let mut tree_nodes = Vec::new();
            if let Some(node) = build_live_tree_node(
                root,
                &mut Vec::new(),
                &query,
                selected_id,
                &mut selected_hash,
                &mut hash_to_id,
            ) {
                tree_nodes.push(node);
            }

            if tree_nodes.is_empty() {
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_height(0.0)
                            .center()
                            .padding(Space::Lg),
                    )
                    .child(
                        label("No widgets match this filter.")
                            .typography(body)
                            .color(tc.text_secondary)
                            .build(),
                    )
            } else {
                let hash_to_id = Rc::new(hash_to_id);
                let state_hover = state.clone();
                let mut tv = tree_view(
                    &tree_nodes,
                    move |data: &LiveRowData, _depth, is_selected| {
                        let is_hovered = hovered_id == Some(data.view_id);
                        let name_color = if is_selected {
                            tc.text
                        } else if is_hovered {
                            tc.primary
                        } else {
                            tc.text_secondary
                        };

                        let mut row_children = vec![
                            label(&data.summary)
                                .typography(caption)
                                .color(name_color)
                                .weight(if is_selected {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                })
                                .truncate()
                                .build()
                                .with_style(|s| s.min_width(0.0).flex_grow(1.0)),
                        ];

                        if data.is_focused {
                            row_children.push(
                                label("focus")
                                    .typography(caption)
                                    .color(tc.primary)
                                    .build()
                                    .with_style(|s| {
                                        s.padding_vh(Space::Px(0.0), Space::Px(4.0))
                                            .background(tc.primary.with_alpha(0.14))
                                            .corner_radius(Radius::Px(3.0))
                                            .flex_shrink(0.0)
                                    }),
                            );
                        }

                        row_children.push(
                            label(format!("#{}", data.view_id))
                                .typography(caption)
                                .color(tc.text_tertiary)
                                .build()
                                .with_style(|s| s.flex_shrink(0.0)),
                        );

                        let hover_state = state_hover.clone();
                        let vid = data.view_id;
                        hstack(row_children)
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build()
                            .with_style(|s| s.width_percent(100.0).min_width(0.0))
                            .on_mouse_enter(move |_| {
                                hover_state.hover_node(Some(vid));
                                EventResult::Propagate
                            })
                    },
                )
                .indent_width(12.0)
                .horizontal_overflow(false)
                .expanded_signal(state.expanded_paths.clone())
                .on_select({
                    let state = state.clone();
                    let hash_to_id = Rc::clone(&hash_to_id);
                    move |path_hash: u64| {
                        if let Some(&view_id) = hash_to_id.get(&path_hash) {
                            state.select_node(Some(view_id));
                        }
                    }
                })
                .a11y_label(|data: &LiveRowData| format!("{} #{}", data.type_name, data.view_id));

                if let Some(sel_hash) = selected_hash {
                    tv = tv.selected(sel_hash);
                }
                if let Some(icons) = widget_icons {
                    tv = tv.icons(icons);
                }

                let tree_body = tv.build();
                let scroller = scroll_view(tree_body)
                    .axis(ScrollAxis::Both)
                    .controller(&state.tree_scroll)
                    .build();

                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_width(0.0)
                            .min_height(0.0)
                            .overflow(Overflow::Hidden),
                    )
                    .child(scroller)
            }
        }
    };

    panel()
        .corner_radius(Radius::None)
        .flush()
        .build(vec![header, search_bar, sep, content])
        .with_style(|s| {
            s.width_percent(100.0)
                .height_percent(100.0)
                .min_width(0.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden)
        })
        .role(Role::Navigation)
        .label("Live widget tree")
}

fn build_live_tree_node(
    node: &WidgetSnapshot,
    path: &mut Vec<usize>,
    query: &str,
    selected_id: Option<u64>,
    selected_hash: &mut Option<u64>,
    hash_to_id: &mut HashMap<u64, u64>,
) -> Option<TreeNode<LiveRowData>> {
    let path_hash = hash_path(path);
    let mut children = Vec::new();
    for (i, child) in node.children.iter().enumerate() {
        path.push(i);
        if let Some(child_tree) =
            build_live_tree_node(child, path, query, selected_id, selected_hash, hash_to_id)
        {
            children.push(child_tree);
        }
        path.pop();
    }

    let matches_self = query.is_empty() || node_matches_query(node, query);
    if !matches_self && children.is_empty() {
        return None;
    }

    hash_to_id.insert(path_hash, node.id);
    if selected_id == Some(node.id) {
        *selected_hash = Some(path_hash);
    }

    let data = LiveRowData {
        view_id: node.id,
        type_name: node.type_name.clone(),
        summary: node_short_name(node),
        is_focused: node.focused == Some(true),
    };

    let mut tree_node = TreeNode::new(path_hash, data);
    if !children.is_empty() {
        tree_node = tree_node.children(children);
    }
    Some(tree_node)
}

fn node_matches_query(node: &WidgetSnapshot, query: &str) -> bool {
    if node.type_name.to_lowercase().contains(query) {
        return true;
    }
    if node.display_label.to_lowercase().contains(query) {
        return true;
    }
    if let Some(ref lbl) = node.label
        && lbl.to_lowercase().contains(query)
    {
        return true;
    }
    if let Some(ref txt) = node.text
        && txt.to_lowercase().contains(query)
    {
        return true;
    }
    if let Some(ref val) = node.value
        && val.to_lowercase().contains(query)
    {
        return true;
    }
    if let Some(stripped) = query.strip_prefix('#') {
        return node.id.to_string().contains(stripped);
    }
    node.id.to_string().contains(query)
}

// =============================================================================
// Center Pane: Live Layout Wireframe Map
// =============================================================================

fn build_live_wireframe_pane(state: &LiveConnectState) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let body = theme.text_style(TextTier::Body);

    let snapshot = state.snapshot.get();
    let selected_id = state.selected_id.get();
    let hovered_id = state.hovered_id.get();
    let vp = lumina_ui::viewport().get();
    let left_w = state.left_width.get();
    let right_w = state.right_width.get();

    let (dims_label, total_nodes) = match snapshot.as_ref() {
        Some(root) => (
            format!("{:.0} \u{00D7} {:.0}", root.bounds[2], root.bounds[3]),
            count_nodes(root),
        ),
        None => ("\u{2014}".to_string(), 0),
    };

    let refresh_btn = widgets::button("Refresh")
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Small)
        .build()
        .on_click({
            let state = state.clone();
            move || state.request_snapshot()
        });

    let mut header_items = vec![
        label("Live Layout")
            .typography(caption)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build(),
        label(dims_label)
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        label(format!("{total_nodes} widgets"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build(),
        spacer().into(),
        label("Click to highlight in app \u{00B7} F12 in app to pick")
            .typography(caption)
            .color(tc.text_tertiary)
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0)),
        refresh_btn,
    ];

    if selected_id.is_some() {
        header_items.push(
            widgets::button("Clear")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click({
                    let state = state.clone();
                    move || state.select_node(None)
                }),
        );
    }

    let header = hstack(header_items)
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .background(tc.surface)
                .flex_shrink(0.0)
        });

    let sep = divider().build().with_style(|s| s.flex_shrink(0.0));

    let stage = match snapshot.as_ref() {
        None => View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .background(tc.background),
            )
            .child(
                label("Connected \u{2014} waiting for the app to render a frame.")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
            ),
        Some(root) => {
            let root_w = root.bounds[2].max(1.0);
            let root_h = root.bounds[3].max(1.0);
            // Approximate available center viewport dimensions from the window
            // viewport minus split panes and top/bottom builder chrome.
            let avail_w = (vp.width - left_w - right_w - 24.0 - WIREFRAME_PADDING * 2.0).max(200.0);
            let avail_h = (vp.height - 150.0 - WIREFRAME_PADDING * 2.0).max(160.0);
            let scale = (avail_w / root_w).min(avail_h / root_h).clamp(0.1, 1.5);

            let stage_w = (root_w * scale).round();
            let stage_h = (root_h * scale).round();

            let mut flattened = Vec::new();
            collect_wireframe_nodes(root, 0, &mut flattened);
            // Paint larger containers behind smaller/deeper controls so full-viewport
            // overlays (like empty toast hosts) never steal clicks from buttons beneath.
            flattened.sort_by(|(a, da), (b, db)| {
                let area_a = a.bounds[2].max(0.0) * a.bounds[3].max(0.0);
                let area_b = b.bounds[2].max(0.0) * b.bounds[3].max(0.0);
                area_b.total_cmp(&area_a).then_with(|| da.cmp(db))
            });

            let mut boxes: Vec<View> =
                Vec::with_capacity(flattened.len().min(MAX_WIREFRAME_BOXES) + 4);
            let mut rendered_count = 0usize;
            for (node, depth) in &flattened {
                let is_selected = selected_id == Some(node.id);
                let is_hovered = hovered_id == Some(node.id);
                if rendered_count >= MAX_WIREFRAME_BOXES && !is_selected && !is_hovered {
                    continue;
                }
                rendered_count += 1;

                let [x, y, w, h] = node.bounds;
                if w <= 0.5 || h <= 0.5 {
                    continue;
                }

                let sx = (x - root.bounds[0]) * scale;
                let sy = (y - root.bounds[1]) * scale;
                let sw = (w * scale).max(2.0);
                let sh = (h * scale).max(2.0);

                let (bg, border_color, border_w) = if is_selected {
                    (
                        Color::srgba(0.93, 0.2, 0.93, 0.14),
                        Color::srgba(0.93, 0.2, 0.93, 0.92),
                        2.0,
                    )
                } else if is_hovered {
                    (
                        tc.primary.with_alpha(0.14),
                        tc.primary.with_alpha(0.90),
                        2.0,
                    )
                } else if node.role.is_some() {
                    (
                        tc.surface_elevated.with_alpha(0.30),
                        tc.primary.with_alpha(0.32),
                        1.0,
                    )
                } else {
                    let alpha = (0.14 + (*depth as f32 * 0.02)).min(0.30);
                    (Color::TRANSPARENT, tc.border.with_alpha(alpha), 1.0)
                };

                let select_state = state.clone();
                let hover_state = state.clone();
                let node_id = node.id;

                let mut box_view = View::new()
                    .style(
                        Style::new()
                            .position(Position::Absolute)
                            .left(sx)
                            .top(sy)
                            .width(sw)
                            .height(sh)
                            .column()
                            .align(AlignItems::Start)
                            .justify(JustifyContent::Start)
                            .background(bg)
                            .border(border_w, border_color)
                            .overflow(Overflow::Hidden)
                            .cursor(CursorStyle::Pointer),
                    )
                    .hover_style(StyleOverride::new().border(
                        if is_selected { 2.0 } else { 1.5 },
                        if is_selected {
                            Color::srgba(0.93, 0.2, 0.93, 1.0)
                        } else {
                            tc.primary
                        },
                    ))
                    .on_mouse_enter(move |_| {
                        hover_state.hover_node(Some(node_id));
                        EventResult::Propagate
                    })
                    .on_click_event(move |_| {
                        select_state.select_node(Some(node_id));
                        EventResult::Consume
                    });

                // Show compact top-left label on selected/hovered nodes and
                // non-container semantic controls (skipping full-screen wrappers
                // like Nav/ScrollView/Group so labels never stack over cards).
                let show_inline_tag = is_selected
                    || is_hovered
                    || node.role.as_deref().is_some_and(|r| {
                        !matches!(
                            r,
                            "Nav" | "Navigation" | "ScrollView" | "Group" | "ScrollBar"
                        )
                    });
                if show_inline_tag && sw >= 60.0 && sh >= 22.0 {
                    let tag = node_short_name(node);
                    box_view = box_view.child(
                        label(&tag)
                            .typography(caption)
                            .color(if is_selected {
                                tc.text
                            } else if is_hovered {
                                tc.primary
                            } else {
                                tc.text_secondary
                            })
                            .truncate()
                            .build()
                            .with_style(|s| {
                                s.padding_vh(Space::Px(2.0), Space::Px(4.0))
                                    .width_percent(100.0)
                                    .pointer_events(false)
                            }),
                    );
                }

                boxes.push(box_view);
            }

            // Draw box-model margin & padding overlay on top for the selected node.
            if let Some(sel_id) = selected_id
                && let Some(sel) = find_node_by_id(root, sel_id)
            {
                push_wireframe_box_model(&mut boxes, sel, root.bounds, scale);
            }

            let clear_state = state.clone();
            let artboard = View::new()
                .key("live-wireframe-artboard")
                .style(
                    Style::new()
                        .width(stage_w)
                        .height(stage_h)
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Px(6.0))
                        .overflow(Overflow::Hidden),
                )
                .children(boxes);

            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .min_height(0.0)
                        .background(tc.background)
                        .center()
                        .overflow(Overflow::Hidden)
                        .padding(Space::Md),
                )
                .on_click_event(move |_| {
                    clear_state.select_node(None);
                    EventResult::Consume
                })
                .child(artboard)
        }
    };

    View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .height_percent(100.0)
                .min_width(0.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden),
        )
        .children(vec![header, sep, stage])
        .role(Role::Group)
        .label("Live layout wireframe")
}

fn collect_wireframe_nodes<'a>(
    node: &'a WidgetSnapshot,
    depth: usize,
    out: &mut Vec<(&'a WidgetSnapshot, usize)>,
) {
    out.push((node, depth));
    for child in &node.children {
        collect_wireframe_nodes(child, depth + 1, out);
    }
}

fn push_wireframe_box_model(
    boxes: &mut Vec<View>,
    node: &WidgetSnapshot,
    root_bounds: [f32; 4],
    scale: f32,
) {
    let [bx, by, bw, bh] = node.bounds;
    let [pt, pr, pb, pl] = node.padding;
    let [mt, mr, mb, ml] = node.margin;

    let sx = (bx - root_bounds[0]) * scale;
    let sy = (by - root_bounds[1]) * scale;
    let sw = bw * scale;
    let sh = bh * scale;

    if mt > 0.0 || mr > 0.0 || mb > 0.0 || ml > 0.0 {
        boxes.push(
            View::new().style(
                Style::new()
                    .position(Position::Absolute)
                    .left(sx - ml * scale)
                    .top(sy - mt * scale)
                    .width((bw + ml + mr) * scale)
                    .height((bh + mt + mb) * scale)
                    .background(Color::srgba(0.96, 0.65, 0.25, 0.16))
                    .pointer_events(false),
            ),
        );
    }
    if pt > 0.0 || pr > 0.0 || pb > 0.0 || pl > 0.0 {
        boxes.push(
            View::new().style(
                Style::new()
                    .position(Position::Absolute)
                    .left(sx)
                    .top(sy)
                    .width(sw)
                    .height(sh)
                    .background(Color::srgba(0.39, 0.78, 0.47, 0.16))
                    .pointer_events(false),
            ),
        );
    }
}

// =============================================================================
// Right Pane: Live Property Inspector
// =============================================================================

fn build_live_inspector_pane(state: &LiveConnectState) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let body = theme.text_style(TextTier::Body);

    let snapshot = state.snapshot.get();
    let selected_id = state.selected_id.get();
    let selected_node = snapshot
        .as_ref()
        .zip(selected_id)
        .and_then(|(root, id)| find_node_by_id(root, id).map(|node| (root, node)));

    let mut header_items = vec![
        label("Live Inspector")
            .typography(caption)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build(),
        spacer().into(),
    ];
    if selected_node.is_some() {
        header_items.push(
            widgets::button("Clear")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click({
                    let state = state.clone();
                    move || state.select_node(None)
                }),
        );
    }
    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .flex_shrink(0.0)
        });
    let sep = divider().build().with_style(|s| s.flex_shrink(0.0));

    let body_content = match selected_node {
        None => View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .padding(Space::Lg),
            )
            .child(
                label(
                    "Select a widget in the Live Tree, click a box in the layout map, or press F12 in the running app.",
                )
                .typography(body)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.width_percent(100.0)),
            ),
        Some((root, node)) => {
            let mut sections = Vec::new();

            // ── Identity ────────────────────────────────────────────────
            let type_badge = label(&node.type_name)
                .typography(caption)
                .color(tc.primary)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| {
                    s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                        .background(tc.primary.with_alpha(0.14))
                        .corner_radius(Radius::Px(4.0))
                        .flex_shrink(0.0)
                });
            let id_badge = label(format!("#{}", node.id))
                .typography(caption)
                .color(tc.text_tertiary)
                .build()
                .with_style(|s| s.flex_shrink(0.0));
            let title_row = hstack([type_badge, id_badge, spacer().into()])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0));

            let mut id_rows = vec![title_row];
            let heading = node_short_name(node);
            if heading != node.type_name {
                id_rows.push(
                    label(&heading)
                        .typography(body)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }
            let crumb = breadcrumb_for_id(root, node.id);
            if crumb.len() > 1 {
                // Keep deep widget-tree paths compact so Layout & A11y stay above the fold.
                let compact = if crumb.len() > 4 {
                    format!(
                        "\u{2026} \u{203A} {}",
                        crumb[crumb.len() - 3..].join(" \u{203A} ")
                    )
                } else {
                    crumb.join(" \u{203A} ")
                };
                id_rows.push(
                    label(compact)
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }
            id_rows.push(prop_row(
                "Children",
                &node.children.len().to_string(),
                tc.text_secondary,
                tc.text,
                caption,
            ));
            sections.push(inspector_section("Identity", id_rows, tc, caption));

            // ── Layout & Box Model ──────────────────────────────────────
            let [bx, by, bw, bh] = node.bounds;
            let [pt, pr, pb, pl] = node.padding;
            let [mt, mr, mb, ml] = node.margin;
            let layout_rows = vec![
                build_mini_box_model(node, tc, caption),
                prop_row(
                    "Position",
                    &format!("{bx:.1}, {by:.1}"),
                    tc.text_secondary,
                    tc.text,
                    caption,
                ),
                prop_row(
                    "Size",
                    &format!("{bw:.1} \u{00D7} {bh:.1}"),
                    tc.text_secondary,
                    tc.text,
                    caption,
                ),
                prop_row(
                    "Padding",
                    &format!("{pt:.0} {pr:.0} {pb:.0} {pl:.0}"),
                    tc.text_secondary,
                    tc.text,
                    caption,
                ),
                prop_row(
                    "Margin",
                    &format!("{mt:.0} {mr:.0} {mb:.0} {ml:.0}"),
                    tc.text_secondary,
                    tc.text,
                    caption,
                ),
            ];
            sections.push(inspector_section("Layout", layout_rows, tc, caption));

            // ── Content & Accessibility ─────────────────────────────────
            let mut a11y_rows = Vec::new();
            if let Some(ref role) = node.role {
                a11y_rows.push(prop_row("Role", role, tc.text_secondary, tc.text, caption));
            }
            if let Some(ref lbl) = node.label {
                a11y_rows.push(prop_row("Label", lbl, tc.text_secondary, tc.text, caption));
            }
            if let Some(ref txt) = node.text {
                a11y_rows.push(prop_row("Text", txt, tc.text_secondary, tc.text, caption));
            }
            if let Some(ref val) = node.value {
                a11y_rows.push(prop_row("Value", val, tc.text_secondary, tc.text, caption));
            }

            let mut flags = Vec::new();
            if node.focused == Some(true) {
                flags.push(("focused", tc.primary));
            }
            if node.selected == Some(true) {
                flags.push(("selected", tc.primary));
            }
            if node.checked == Some(true) {
                flags.push(("checked", tc.success));
            }
            if node.expanded == Some(true) {
                flags.push(("expanded", tc.text_secondary));
            } else if node.expanded == Some(false) {
                flags.push(("collapsed", tc.text_secondary));
            }
            if node.disabled == Some(true) {
                flags.push(("disabled", tc.warning));
            }

            if !flags.is_empty() {
                let pills: Vec<View> = flags
                    .into_iter()
                    .map(|(name, color)| {
                        label(name)
                            .typography(caption)
                            .color(color)
                            .weight(FontWeight::SemiBold)
                            .build()
                            .with_style(move |s| {
                                s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                                    .background(color.with_alpha(0.14))
                                    .corner_radius(Radius::Px(4.0))
                                    .flex_shrink(0.0)
                            })
                    })
                    .collect();
                a11y_rows.push(
                    hstack(pills)
                        .gap(Space::Xs)
                        .align(AlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            if a11y_rows.is_empty() {
                a11y_rows.push(
                    label("No accessibility or text metadata reported.")
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                );
            }
            sections.push(inspector_section(
                "Content & Accessibility",
                a11y_rows,
                tc,
                caption,
            ));

            let list = vstack(sections)
                .gap(Space::Md)
                .build()
                .with_style(|s| s.width_percent(100.0).padding(Space::Md));

            let scroller = scroll_view(list)
                .axis(ScrollAxis::Vertical)
                .controller(&state.inspector_scroll)
                .build();

            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .min_height(0.0)
                        .overflow(Overflow::Hidden),
                )
                .child(scroller)
        }
    };

    panel()
        .corner_radius(Radius::None)
        .flush()
        .build(vec![header, sep, body_content])
        .with_style(|s| {
            s.width_percent(100.0)
                .height_percent(100.0)
                .min_width(0.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden)
        })
        .role(Role::Group)
        .label("Live property inspector")
}

fn inspector_section(
    title: &str,
    rows: Vec<View>,
    tc: &lumina_ui::theme::ThemeColors,
    caption: TextMetrics,
) -> View {
    let title_view = label(title)
        .typography(caption)
        .color(tc.text_secondary)
        .weight(FontWeight::SemiBold)
        .build();
    let mut items = Vec::with_capacity(rows.len() + 1);
    items.push(title_view);
    items.extend(rows);
    vstack(items).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Sm)
            .background(tc.surface_elevated)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
    })
}

fn prop_row(
    key: &str,
    value: &str,
    key_color: Color,
    value_color: Color,
    caption: TextMetrics,
) -> View {
    let k = label(key)
        .typography(caption)
        .color(key_color)
        .build()
        .with_style(|s| s.width(72.0).flex_shrink(0.0));
    let v = label(value)
        .typography(caption)
        .color(value_color)
        .truncate()
        .build()
        .with_style(|s| s.min_width(0.0).flex_grow(1.0));
    hstack([k, v])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).min_width(0.0))
}

fn build_mini_box_model(
    node: &WidgetSnapshot,
    tc: &lumina_ui::theme::ThemeColors,
    caption: TextMetrics,
) -> View {
    let [_, _, bw, bh] = node.bounds;
    let [pt, pr, pb, pl] = node.padding;
    let [mt, mr, mb, ml] = node.margin;

    let content_box = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .padding_vh(Space::Xs, Space::Sm)
                .background(tc.primary.with_alpha(0.14))
                .border(1.0, tc.primary.with_alpha(0.6))
                .corner_radius(Radius::Px(3.0))
                .center(),
        )
        .child(
            label(format!("{bw:.0} \u{00D7} {bh:.0}"))
                .typography(caption)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
        );

    let pad_middle = hstack([
        label(format!("{pl:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
        content_box.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        label(format!("{pr:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let pad_box = vstack([
        label(format!("pad {pt:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        pad_middle,
        label(format!("{pb:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .align(AlignItems::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Xs)
            .background(Color::srgba(0.39, 0.78, 0.47, 0.14))
            .border(1.0, Color::srgba(0.39, 0.78, 0.47, 0.45))
            .corner_radius(Radius::Px(4.0))
    });

    let margin_middle = hstack([
        label(format!("{ml:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
        pad_box.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        label(format!("{mr:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    vstack([
        label(format!("margin {mt:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build(),
        margin_middle,
        label(format!("{mb:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .align(AlignItems::Center)
    .justify(JustifyContent::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Xs)
            .background(Color::srgba(0.96, 0.65, 0.25, 0.12))
            .border(1.0, Color::srgba(0.96, 0.65, 0.25, 0.4))
            .corner_radius(Radius::Px(5.0))
    })
}
