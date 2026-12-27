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
    AlignItems, Color, CursorStyle, EventResult, FontWeight, JustifyContent, Key, KeyEvent,
    Overflow, Position, Role, Style, StyleOverride, View, clone,
};
use lumina_devtools::{WidgetSnapshot, WindowSummary};
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, ScrollAxis, SelectOption, TreeNode, button, icon,
    icon_button, panel, scroll_view, select_items_with_state, select_option, split_view,
    text_input, tree_view, with_control_size,
};
use lumina_ui::{Radius, component};

use super::inspector::build_live_inspector_pane;
use super::{
    ConnectionStatus, LiveConnectState, LiveConnectTab, count_nodes, find_node_by_id, hash_path,
    node_short_name,
};

/// Upper cap on individual wireframe boxes rendered simultaneously so extreme
/// virtualized/debug trees stay within 60 Hz layout budgets. Selected and
/// hovered nodes are always rendered even if the tree exceeds this cap.
const MAX_WIREFRAME_BOXES: usize = 500;

/// Minimum wireframe pane dimensions when computing the auto-fit scale.
const WIREFRAME_PADDING: f32 = 24.0;

/// Formats a compact plain-language option label for one remote window in the
/// Live Connect toolbar switcher (title + logical dimensions + Main tag).
fn format_window_option_label(w: &WindowSummary) -> String {
    let scale = if w.scale_factor > 0.0 && w.scale_factor.is_finite() {
        w.scale_factor
    } else {
        1.0
    };
    let lw = (f64::from(w.width) / scale).round() as u32;
    let lh = (f64::from(w.height) / scale).round() as u32;
    let title = if w.title.trim().is_empty() {
        "Window"
    } else {
        w.title.trim()
    };
    if w.is_primary {
        format!("{title} (Main \u{00B7} {lw}\u{00D7}{lh})")
    } else {
        format!("{title} ({lw}\u{00D7}{lh})")
    }
}

impl LiveConnectState {
    /// Builds the Live Connect workspace body (`Inspect` 3-pane view or `Trace Scope` tab).
    #[cfg(test)]
    pub fn build_workspace_view(&self) -> View {
        self.build_workspace_view_with_window_action(None)
    }

    /// Builds the Live Connect workspace body with an optional Pop Out / Dock Back handler.
    pub fn build_workspace_view_with_window_action(
        &self,
        on_toggle_detach: Option<Rc<dyn Fn()>>,
    ) -> View {
        let state = self.clone();
        component("live_connect_root", move || {
            with_control_size(ControlSize::Small, || {
                state.build_workspace_view_inner(on_toggle_detach.clone())
            })
        })
        .fill_pane()
    }

    fn build_workspace_view_inner(&self, on_toggle_detach: Option<Rc<dyn Fn()>>) -> View {
        let active_tab = self.active_tab.get();
        let connected = matches!(self.status.get(), ConnectionStatus::Connected { .. });
        let recording = self.trace_recording.get();
        let detached = self.detached.get();
        let remote_windows = self.remote_windows.get();
        let selected_window_id = self.selected_window_id.get();
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let mut bar_items = vec![
            button("Inspect")
                .variant(ButtonVariant::Ghost)
                .active(active_tab == LiveConnectTab::Inspect)
                .on_click(clone!([self => s], move || {
                    s.active_tab.set(LiveConnectTab::Inspect);
                }))
                .build()
                .no_shrink(),
            button("Trace Scope")
                .variant(ButtonVariant::Ghost)
                .active(active_tab == LiveConnectTab::Trace)
                .on_click(clone!([self => s], move || {
                    s.active_tab.set(LiveConnectTab::Trace);
                }))
                .build()
                .no_shrink(),
        ];

        // Multi-window switcher: visible only when the connected app has 2+ open windows.
        if connected && remote_windows.len() > 1 {
            let active_idx = selected_window_id
                .as_deref()
                .and_then(|sel| remote_windows.iter().position(|w| w.id == sel))
                .or_else(|| remote_windows.iter().position(|w| w.is_primary))
                .unwrap_or(0);
            self.window_select.sync(Some(active_idx));
            let win_opts: Vec<SelectOption> = remote_windows
                .iter()
                .map(|w| {
                    let target_id = w.id.clone();
                    select_option(format_window_option_label(w))
                        .icon(crate::icons::WINDOW_ICON)
                        .on_select(clone!([self => s, target_id], move || {
                            s.select_window(target_id.clone());
                        }))
                })
                .collect();
            let switcher = Tooltip::new("Switch inspected window")
                .key("live-connect-window-switcher")
                .trigger(
                    hstack(vec![
                        icon(crate::icons::WINDOW_ICON)
                            .size(14.0)
                            .color(tc.text_secondary)
                            .build()
                            .no_shrink(),
                        select_items_with_state(&win_opts, &self.window_select)
                            .in_toolbar()
                            .build()
                            .with_style(|s| s.flex_shrink(1.0).min_width(96.0).max_width(220.0)),
                    ])
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.flex_shrink(1.0).min_width(114.0).max_width(240.0)),
                )
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(114.0).max_width(240.0));
            bar_items.push(
                View::new().style(
                    Style::new()
                        .width(1.0)
                        .height(16.0)
                        .background(tc.border)
                        .flex_shrink(0.0),
                ),
            );
            bar_items.push(switcher);
        }

        bar_items.push(spacer().into());

        if connected {
            if recording {
                bar_items.push(
                    button("Stop & Pull Trace")
                        .variant(ButtonVariant::Primary)
                        .on_click(clone!([self => s], move || s.stop_trace_capture()))
                        .build()
                        .no_shrink(),
                );
            } else {
                bar_items.push(
                    button("Record Trace")
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!([self => s], move || s.start_trace_capture()))
                        .build()
                        .no_shrink(),
                );
                bar_items.push(
                    button("Dump Ring")
                        .variant(ButtonVariant::Ghost)
                        .on_click(clone!([self => s], move || s.dump_trace_ring()))
                        .build()
                        .no_shrink(),
                );
            }
        }

        bar_items.push(
            button("Open Trace\u{2026}")
                .variant(ButtonVariant::Ghost)
                .on_click(clone!([self => s], move || s.open_trace_file_dialog()))
                .build()
                .no_shrink(),
        );
        if active_tab == LiveConnectTab::Trace && self.has_trace_session() {
            bar_items.push(
                button("Compare Baseline…")
                    .variant(ButtonVariant::Ghost)
                    .on_click(clone!([self => s], move || s.open_baseline_trace_file_dialog()))
                    .build()
                    .no_shrink(),
            );
        }

        // Desktop-only Pop Out / Dock Back window action.
        bar_items.push(
            View::new().key("live-connect-window-sep").style(
                Style::new()
                    .width(1.0)
                    .height(16.0)
                    .background(tc.border)
                    .flex_shrink(0.0),
            ),
        );
        if detached {
            bar_items.push(
                icon_button(crate::icons::DOCK_BACK_ICON, "Dock Live Connect back")
                    .tooltip("Dock Live Connect back into the main window")
                    .size(15.0)
                    .build()
                    .key("live-connect-dock-back-btn")
                    .no_shrink()
                    .on_click(move || {
                        if let Some(ref cb) = on_toggle_detach {
                            cb();
                        }
                    }),
            );
        } else {
            bar_items.push(
                icon_button(crate::icons::POP_OUT_ICON, "Pop out Live Connect")
                    .tooltip("Open Live Connect in a separate window")
                    .size(15.0)
                    .build()
                    .key("live-connect-pop-out-btn")
                    .no_shrink()
                    .on_click(move || {
                        if let Some(ref cb) = on_toggle_detach {
                            cb();
                        }
                    }),
            );
        }

        let top_bar = hstack(bar_items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .key("live-connect-top-bar")
            .with_style(|s| {
                s.padding_vh(Space::Xs, Space::Sm)
                    .background(tc.surface_elevated)
                    .flex_shrink(0.0)
            });

        let body = match active_tab {
            LiveConnectTab::Trace => {
                let panel = self.trace_panel.borrow().clone();
                panel
                    .build_embedded_view()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0).min_height(0.0))
            }
            LiveConnectTab::Inspect => {
                let left_pane = component(
                    "live_tree_pane",
                    clone!([self => state], move || build_live_tree_pane(&state)),
                );

                let center_pane = component(
                    "live_wireframe_pane",
                    clone!([self => state], move || build_live_wireframe_pane(&state)),
                );

                let right_pane = component(
                    "live_inspector_pane",
                    clone!([self => state], move || build_live_inspector_pane(&state)),
                );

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
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0).min_height(0.0))
            }
        };

        vstack([top_bar, divider().build(), body])
            .gap(Space::Px(0.0))
            .build()
            .fill_pane()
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
    let widget_icons = WidgetIcons::current();

    let status = state.status.get();
    let snapshot = state.snapshot.get();
    let selected_id = state.selected_id.get();
    let hovered_id = state.hovered_id.get();
    let query = state.search_query.get().trim().to_lowercase();

    let addr_label = status.short_address().unwrap_or("Disconnected").to_string();
    let status_dot_color = match status {
        ConnectionStatus::Connected { .. } => tc.success,
        ConnectionStatus::Listening { .. } => tc.primary,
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
        .tier(TextTier::Caption)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build()
        .with_style(|s| s.min_width(0.0).flex_grow(1.0));

    let stop_label = if matches!(status, ConnectionStatus::Listening { .. }) {
        "Stop"
    } else {
        "Disconnect"
    };
    let disconnect_btn = widgets::button(stop_label)
        .variant(ButtonVariant::Ghost)
        .on_click(clone!([state], move || state.disconnect()))
        .build();

    let header = hstack([dot, addr_text, disconnect_btn])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .flex_shrink(0.0)
        });

    let mut search_row_items = vec![
        text_input(&state.search_query)
            .placeholder("Filter widgets\u{2026}")
            .build()
            .flex_fill(),
    ];
    if !query.is_empty() {
        search_row_items.push(
            icon_button(WidgetIcons::builtin().close, "Clear widget filter (Esc)")
                .size(12.0)
                .color(tc.text_secondary)
                .on_click(clone!([state.search_query => q], move || q.set("")))
                .build(),
        );
    }
    let search_bar = hstack(search_row_items)
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_edges(Space::Px(0.0), Space::Md, Space::Sm, Space::Md)
                .flex_shrink(0.0)
        })
        .on_key_down(clone!([state.search_query => q], move |e: &KeyEvent| {
            if matches!(e, KeyEvent::Down { key: Key::Escape, modifiers } if modifiers.is_empty())
                && !q.get_untracked().trim().is_empty()
            {
                q.set("");
                return EventResult::Consume;
            }
            EventResult::Propagate
        }));

    let sep = divider().build().no_shrink();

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
                    .body()
                    .secondary()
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
                            .body()
                            .secondary()
                            .build(),
                    )
            } else {
                state.reveal_selected_tree_row(
                    &tree_nodes,
                    selected_hash,
                    theme.list().item_height,
                    12.0,
                );
                let hash_to_id = Rc::new(hash_to_id);
                let text_color = tc.text;
                let primary_color = tc.primary;
                let secondary_color = tc.text_secondary;
                let mut tv = tree_view(
                    &tree_nodes,
                    clone!([state => state_hover], move |data: &LiveRowData, _depth, is_selected| {
                        let is_hovered = hovered_id == Some(data.view_id);
                        let name_color = if is_selected {
                            text_color
                        } else if is_hovered {
                            primary_color
                        } else {
                            secondary_color
                        };

                        let mut row_children = vec![
                            label(&data.summary)
                                .caption()
                                .color(name_color)
                                .weight(if is_selected {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                })
                                .build()
                                .no_shrink(),
                        ];

                        if data.is_focused {
                            row_children.push(
                                label("focus")
                                    .caption()
                                    .color(primary_color)
                                    .build()
                                    .with_style(move |s| {
                                        s.padding_vh(Space::Px(0.0), Space::Px(4.0))
                                            .background(primary_color.with_alpha(0.14))
                                            .corner_radius(Radius::Px(3.0))
                                            .flex_shrink(0.0)
                                    }),
                            );
                        }

                        row_children.push(
                            label(format!("#{}", data.view_id))
                                .caption()
                                .tertiary()
                                .build()
                                .no_shrink(),
                        );

                        let vid = data.view_id;
                        hstack(row_children)
                            .gap(Space::Xs)
                            .build()
                            .on_mouse_enter(clone!([state_hover => hover_state], move |_| {
                                hover_state.hover_node(Some(vid));
                                EventResult::Propagate
                            }))
                    }),
                )
                .indent_width(12.0)
                .horizontal_overflow(true)
                .expanded_signal(state.expanded_paths.clone())
                .on_select(clone!([state, hash_to_id], move |path_hash: u64| {
                    if let Some(&view_id) = hash_to_id.get(&path_hash) {
                        state.select_node(Some(view_id));
                    }
                }))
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
                    .fill()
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
        .on_click(clone!([state], move || state.request_snapshot()))
        .build();

    let mut header_items = vec![
        label("Live Layout")
            .tier(TextTier::Caption)
            .weight(FontWeight::SemiBold)
            .build(),
        label(dims_label).caption().build(),
        label(format!("{total_nodes} widgets"))
            .caption()
            .tertiary()
            .build(),
        spacer().into(),
        label("Click to highlight in app \u{00B7} F12 in app to pick")
            .caption()
            .tertiary()
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0)),
        refresh_btn,
    ];

    if selected_id.is_some() {
        header_items.push(
            widgets::button("Clear")
                .variant(ButtonVariant::Ghost)
                .on_click(clone!([state], move || state.select_node(None)))
                .build(),
        );
    }

    let header = hstack(header_items).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Sm, Space::Md)
            .background(tc.surface)
            .flex_shrink(0.0)
    });

    let sep = divider().build().no_shrink();

    let status = state.status.get();
    let empty_msg = match &status {
        ConnectionStatus::Listening { address } => {
            format!("Listening on {address} \u{2014} open or reload your Lumina web app to attach.")
        }
        _ => "Connected \u{2014} waiting for the app to render a frame.".to_string(),
    };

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
            .child(label(empty_msg).body().secondary().build()),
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
                    .on_mouse_enter(clone!([state], move |_| {
                        state.hover_node(Some(node_id));
                        EventResult::Propagate
                    }))
                    .on_click_event(clone!([state], move |_| {
                        state.select_node(Some(node_id));
                        EventResult::Consume
                    }));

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
                            .caption()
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
                .on_click_event(clone!([state], move |_| {
                    state.select_node(None);
                    EventResult::Consume
                }))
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
