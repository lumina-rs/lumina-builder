//! Version history dialog — modal UI for browsing and restoring snapshots.
//!
//! Shows the snapshot list (left) and a details panel (right). The user
//! picks a snapshot and clicks Restore to replace the current project with
//! that version.
//!
//! Uses [`crate::version_history`] for the storage layer; this module is
//! pure UI + selection state.

#![cfg(not(target_arch = "wasm32"))]

use std::rc::Rc;

use lumina::{
    Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View, clone,
};
use lumina_ui::layout::{columns, hstack, label, vstack};
use lumina_ui::theme::{Space, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{dialog_shell, scroll_view};
use lumina_ui::{Radius, ScrollState};

use crate::description::Project;
use crate::version_history::{self, SnapshotEntry};

// =============================================================================
// State
// =============================================================================

/// Reactive state for the version history dialog.
#[derive(Clone)]
pub struct VersionHistoryState {
    /// Whether the dialog is currently shown.
    pub visible: Signal<bool>,
    /// Index into the most-recently-fetched snapshot list. `None` until the
    /// user clicks a row, or after the underlying list changes.
    pub selected: Signal<Option<usize>>,
    /// Scroll position for the snapshot list.
    pub scroll: Signal<ScrollState>,
    /// Scroll position for the details sidebar.
    pub details_scroll: Signal<ScrollState>,
}

impl VersionHistoryState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            selected: Signal::new(None),
            scroll: Signal::new(ScrollState::new()),
            details_scroll: Signal::new(ScrollState::new()),
        }
    }

    /// Opens the dialog and clears any previous selection.
    pub fn open(&self) {
        self.selected.set(None);
        self.details_scroll.set(ScrollState::new());
        self.visible.set(true);
    }
}

impl Default for VersionHistoryState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Actions
// =============================================================================

/// Callbacks the dialog invokes in response to user input.
#[derive(Clone)]
pub struct VersionHistoryActions {
    /// Restore the given project state, replacing the current workspace
    /// project. Returns `true` if the restore succeeded, `false` if cancelled
    /// (so the dialog stays open when the user declines the discard prompt).
    pub restore: Rc<dyn Fn(Project) -> bool>,
    /// Reads the latest snapshot list from disk whenever the dialog builds.
    pub list_snapshots: Rc<dyn Fn() -> Vec<SnapshotEntry>>,
}

// =============================================================================
// Build
// =============================================================================

/// Builds the version history modal. Reads the current snapshot list
/// dynamically on open via `actions.list_snapshots`.
pub fn build_version_history(state: &VersionHistoryState, actions: &VersionHistoryActions) -> View {
    crate::editor_ui::builder_modal(&state.visible, "version-history-modal")
        .on_cancel(clone!([state => st], move || {
            st.selected.set(None);
            st.visible.set(false);
        }))
        .content(clone!([state, actions], move || {
            let snapshots = (actions.list_snapshots)();
            build_dialog(&state, &actions, &snapshots)
        }))
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

fn build_dialog(
    state: &VersionHistoryState,
    actions: &VersionHistoryActions,
    snapshots: &[SnapshotEntry],
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let subtitle_text = if snapshots.is_empty() {
        "Snapshots are recorded automatically each time you save.".to_string()
    } else {
        format!(
            "{} snapshot{} stored alongside this project.",
            snapshots.len(),
            if snapshots.len() == 1 { "" } else { "s" }
        )
    };

    // ── Snapshot list ───────────────────────────────────────────────────
    let selected_idx = state
        .selected
        .get()
        .filter(|&i| i < snapshots.len())
        .or_else(|| (!snapshots.is_empty()).then_some(0));
    let selected_loaded = selected_idx
        .and_then(|i| snapshots.get(i))
        .map(|snap| snap.load());

    let body_view: View = if snapshots.is_empty() {
        lumina_ui::widgets::empty_state("No snapshots yet")
            .description("Save the project to start a history.")
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0))
    } else {
        let rows: Vec<View> = snapshots
            .iter()
            .enumerate()
            .map(|(i, snap)| {
                snapshot_row(
                    i,
                    snap,
                    selected_idx == Some(i),
                    state.selected.clone(),
                    &*theme,
                )
            })
            .collect();

        let list = vstack(rows).gap(Space::Xs).build().fill_width();

        let scrollable = scroll_view(list)
            .scroll(&state.scroll)
            .key_prefix("version-history-list")
            .build();

        let list_pane = View::new()
            .style(
                Style::new()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .column()
                    .overflow(Overflow::Hidden),
            )
            .child(scrollable);

        let details = build_details(
            state,
            snapshots,
            selected_idx,
            selected_loaded.as_ref(),
            tc,
            small,
        );

        columns(vec![list_pane, details])
            .gap(Space::Lg)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
                    .padding_vh(Space::Px(12.0), Space::Px(16.0))
            })
    };

    let restore_enabled = matches!(selected_loaded, Some(Ok(_)));

    let snaps = snapshots.to_vec();
    let density = theme.density().scale;
    let dlg_w = 640.0_f32.min(820.0 / density);
    let dlg_h = 480.0_f32.min(580.0 / density);

    let snaps_for_enter = snaps.clone();
    let snap_count = snapshots.len();
    let do_restore = Rc::new(clone!(
        [
            state.visible => visible,
            state.selected => selected,
            actions.restore => restore,
        ],
        move || {
            let idx = selected
                .get_untracked()
                .filter(|&i| i < snaps.len())
                .or_else(|| (!snaps.is_empty()).then_some(0));
            let Some(idx) = idx else {
                return;
            };
            let Some(snap) = snaps.get(idx) else {
                return;
            };
            match snap.load() {
                Ok(project) => {
                    if restore(project) {
                        visible.set(false);
                    }
                }
                Err(e) => {
                    lumina::FileDialog::present_error("Failed to Restore Snapshot", &e.to_string());
                }
            }
        }
    ));
    dialog_shell("Version History", body_view)
        .subtitle(subtitle_text)
        .size(dlg_w, dlg_h)
        .cancel_label("Cancel")
        .on_cancel(clone!([state => st], move || {
            st.selected.set(None);
            st.visible.set(false);
        }))
        .confirm_label("Restore Selected")
        .confirm_disabled(!restore_enabled)
        .on_confirm(clone!([do_restore], move || do_restore()))
        .build()
        .on_key_down(clone!(
            [state.selected => sel, do_restore],
            move |e: &lumina::KeyEvent| {
                if snap_count == 0 {
                    return lumina::EventResult::Propagate;
                }
                if let lumina::KeyEvent::Down { key, modifiers } = e
                    && modifiers.is_empty()
                {
                    let cur = sel.get_untracked().unwrap_or(0);
                    match key {
                        lumina::Key::Down => {
                            sel.set(Some((cur + 1).min(snap_count - 1)));
                            return lumina::EventResult::Consume;
                        }
                        lumina::Key::Up => {
                            sel.set(Some(cur.saturating_sub(1)));
                            return lumina::EventResult::Consume;
                        }
                        lumina::Key::Enter if cur < snaps_for_enter.len() => {
                            do_restore();
                            return lumina::EventResult::Consume;
                        }
                        _ => {}
                    }
                }
                lumina::EventResult::Propagate
            }
        ))
}

// =============================================================================
// Helpers
// =============================================================================

fn snapshot_row(
    index: usize,
    snap: &SnapshotEntry,
    is_selected: bool,
    selected_signal: Signal<Option<usize>>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let (label_text, rel_age) = version_history::format_timestamp_local(&snap.timestamp);
    let size_text = if rel_age.is_empty() {
        format_bytes(snap.size_bytes)
    } else {
        format!("{rel_age}  \u{00B7}  {}", format_bytes(snap.size_bytes))
    };

    let title_view = label(&label_text)
        .body()
        .weight(FontWeight::SemiBold)
        .truncate()
        .build();

    let size_view = label(&size_text).caption().tertiary().build();

    let left = vstack(vec![title_view, size_view])
        .gap(Space::Xs)
        .build()
        .flex_fill();

    let (sel_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
    let (sel_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
    let bg = if is_selected {
        sel_bg
    } else {
        Color::TRANSPARENT
    };

    hstack(vec![left])
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(8.0), Space::Px(12.0))
                .corner_radius(Radius::Px(6.0))
                .background(bg)
                .cursor(CursorStyle::Pointer)
        })
        .hover_style(StyleOverride::new().background(if is_selected {
            sel_hover_bg
        } else {
            tc.hover_overlay
        }))
        .focused_style(
            StyleOverride::new()
                .outline(focus.width, tc.focus_ring)
                .outline_offset(focus.offset),
        )
        .focusable(true)
        .role(Role::ListItem)
        .label(&label_text)
        .on_click(move || selected_signal.set(Some(index)))
}

fn build_details(
    state: &VersionHistoryState,
    snapshots: &[SnapshotEntry],
    selected: Option<usize>,
    loaded: Option<&Result<Project, crate::project_file::ProjectFileError>>,
    tc: &ThemeColors,
    small: TextMetrics,
) -> View {
    let panel_style = |s: Style| {
        s.width(220.0)
            .min_width(220.0)
            .flex_shrink(0.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
    };

    let entry = match selected.and_then(|i| snapshots.get(i)) {
        Some(e) => e,
        None => {
            return View::new()
                .style(panel_style(Style::new().column().padding(Space::Px(16.0))))
                .child(
                    label("Select a snapshot to see details.")
                        .caption()
                        .tertiary()
                        .build(),
                );
        }
    };

    let (header_time, header_rel) = version_history::format_timestamp_local(&entry.timestamp);
    let header = label(&header_time)
        .body()
        .weight(FontWeight::SemiBold)
        .build();

    let mut items: Vec<View> = vec![header];
    if !header_rel.is_empty() {
        items.push(label(&header_rel).caption().tertiary().build());
    }

    match loaded {
        Some(Ok(project)) => {
            items.push(detail_row("Project", &project.metadata.name, tc, small));
            items.push(detail_row(
                "Screens",
                &project.screens.len().to_string(),
                tc,
                small,
            ));
            let widget_count = project
                .screens
                .iter()
                .map(|s| count_widgets(&s.root))
                .sum::<usize>();
            items.push(detail_row("Widgets", &widget_count.to_string(), tc, small));
            items.push(detail_row(
                "Size",
                &format_bytes(entry.size_bytes),
                tc,
                small,
            ));
            items.push(
                label("Restoring loads this snapshot as unsaved changes without overwriting your project file until you Save.")
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
            );
        }
        Some(Err(e)) => {
            items.push(
                label("Couldn't read this snapshot")
                    .caption()
                    .color(tc.error)
                    .build(),
            );
            items.push(label(e.to_string()).caption().tertiary().wrap().build());
        }
        None => {}
    }

    let inner = vstack(items)
        .gap(Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).padding(Space::Px(16.0)));

    scroll_view(inner)
        .scroll(&state.details_scroll)
        .key_prefix("version-history-details")
        .build()
        .with_style(panel_style)
}

fn detail_row(label_text: &str, value: &str, tc: &ThemeColors, small: TextMetrics) -> View {
    crate::editor_ui::kv_row(label_text, value, tc, small)
}

/// Recursively counts every widget node in a tree.
fn count_widgets(node: &crate::description::WidgetNode) -> usize {
    1 + node.children.iter().map(count_widgets).sum::<usize>()
}

/// Formats a byte count as a short human-readable string.
/// Coarse on purpose — exact byte counts aren't useful in this context.
fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};

    #[test]
    fn version_history_state_starts_hidden() {
        let s = VersionHistoryState::new();
        assert!(!s.visible.get_untracked());
        assert!(s.selected.get_untracked().is_none());
    }

    #[test]
    fn open_clears_selection_and_shows() {
        let s = VersionHistoryState::new();
        s.selected.set(Some(3));
        s.open();
        assert!(s.visible.get_untracked());
        assert!(s.selected.get_untracked().is_none());
    }

    #[test]
    fn count_widgets_includes_root_and_children() {
        let tree = WidgetNode::new(Widget::VStack { gap: None })
            .with_child(WidgetNode::new(Widget::Label {
                text: "a".to_string(),
            }))
            .with_child(
                WidgetNode::new(Widget::HStack { gap: None })
                    .with_child(WidgetNode::new(Widget::Label {
                        text: "b".to_string(),
                    }))
                    .with_child(WidgetNode::new(Widget::Label {
                        text: "c".to_string(),
                    })),
            );
        // 1 root + 1 label + 1 hstack + 2 labels = 5
        assert_eq!(count_widgets(&tree), 5);
    }

    #[test]
    fn format_bytes_thresholds() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(1024 * 1024), "1.0 MB");
        assert_eq!(format_bytes(1024 * 1024 * 3 / 2), "1.5 MB");
    }

    #[test]
    fn version_history_layout_keeps_separators_and_bounds_scroller() {
        use lumina::ViewTree;
        let state = VersionHistoryState::new();
        let actions = VersionHistoryActions {
            restore: Rc::new(|_| true),
            list_snapshots: Rc::new(Vec::new),
        };
        let snapshots = vec![SnapshotEntry {
            path: std::path::PathBuf::from("/tmp/nonexistent-snap.lumina"),
            timestamp: "2026-01-01T12-00-00".to_string(),
            size_bytes: 1024,
        }];
        let mut tree = ViewTree::new(build_dialog(&state, &actions, &snapshots)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("dialog-shell-top-sep").expect("top sep");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom sep");
        let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, scroller) = tree
            .view_by_key("version-history-list-scroll-viewport")
            .expect("scroller");

        assert!(top_sep.height >= 1.0, "top sep collapsed: {top_sep:?}");
        assert!(
            bottom_sep.height >= 1.0,
            "bottom sep collapsed: {bottom_sep:?}"
        );
        assert!(
            scroller.y >= header.y + header.height,
            "scroller ({}) overlapped header ({})",
            scroller.y,
            header.y + header.height
        );
        assert!(
            scroller.y + scroller.height <= footer.y + 0.5,
            "scroller bottom ({}) overlapped footer ({})",
            scroller.y + scroller.height,
            footer.y
        );
    }
}
