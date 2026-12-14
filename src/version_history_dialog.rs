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

use lumina::{Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View};
use lumina_ui::layout::{columns, hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{dialog_shell, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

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
}

impl VersionHistoryState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            selected: Signal::new(None),
            scroll: Signal::new(ScrollState::new()),
        }
    }

    /// Opens the dialog and clears any previous selection.
    pub fn open(&self) {
        self.selected.set(None);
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
    let state = state.clone();
    let actions = actions.clone();
    Modal::new(&state.visible)
        .key("version-history-modal")
        .content(move || {
            let snapshots = (actions.list_snapshots)();
            build_dialog(&state, &actions, &snapshots)
        })
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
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
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let subtitle_text = if snapshots.is_empty() {
        "No snapshots yet. Save the project to start a history.".to_string()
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
        empty_state(tc, &*theme)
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
                    body,
                    small,
                )
            })
            .collect();

        let list = vstack(rows)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0));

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
            snapshots,
            selected_idx,
            selected_loaded.as_ref(),
            tc,
            body,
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

    let visible_cancel = state.visible.clone();
    let visible_restore = state.visible.clone();
    let selected = state.selected.clone();
    let snaps = snapshots.to_vec();
    let restore = actions.restore.clone();
    let density = theme.density().scale;
    let dlg_w = 640.0_f32.min(820.0 / density);
    let dlg_h = 480.0_f32.min(580.0 / density);

    dialog_shell("Version History", body_view)
        .subtitle(subtitle_text)
        .size(dlg_w, dlg_h)
        .cancel_label("Cancel")
        .on_cancel(move || visible_cancel.set(false))
        .confirm_label("Restore Selected")
        .confirm_disabled(!restore_enabled)
        .on_confirm(move || {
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
                        visible_restore.set(false);
                    }
                }
                Err(e) => {
                    lumina::FileDialog::error("Failed to Restore Snapshot", &e.to_string());
                }
            }
        })
        .build()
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
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let label_text = format!(
        "{} UTC",
        version_history::format_timestamp_label(&snap.timestamp)
    );
    let size_text = format_bytes(snap.size_bytes);

    let title_view = label(&label_text)
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build();

    let size_view = label(&size_text)
        .typography(small)
        .color(tc.text_tertiary)
        .build();

    let left = vstack(vec![title_view, size_view])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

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
    snapshots: &[SnapshotEntry],
    selected: Option<usize>,
    loaded: Option<&Result<Project, crate::project_file::ProjectFileError>>,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let panel_style = |s: Style| {
        s.width(220.0)
            .min_width(220.0)
            .flex_shrink(0.0)
            .padding(Space::Px(16.0))
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
            .min_height(0.0)
    };

    let entry = match selected.and_then(|i| snapshots.get(i)) {
        Some(e) => e,
        None => {
            return View::new().style(panel_style(Style::new().column())).child(
                label("Select a snapshot to see details.")
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
            );
        }
    };

    let header = label(format!(
        "{} UTC",
        version_history::format_timestamp_label(&entry.timestamp)
    ))
    .typography(body)
    .color(tc.text)
    .weight(FontWeight::SemiBold)
    .build();

    let mut items: Vec<View> = vec![header];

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
        }
        Some(Err(e)) => {
            items.push(
                label("Couldn't read this snapshot")
                    .typography(small)
                    .color(tc.error)
                    .build(),
            );
            items.push(
                label(e.to_string())
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
            );
        }
        None => {}
    }

    View::new()
        .style(panel_style(Style::new().column()))
        .children(vec![
            vstack(items)
                .gap(Space::Md)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
}

fn detail_row(label_text: &str, value: &str, tc: &ThemeColors, small: TextMetrics) -> View {
    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_tertiary)
        .build();
    let val = label(value).typography(small).color(tc.text).build();
    vstack(vec![lbl, val])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn empty_state(tc: &ThemeColors, theme: &dyn lumina_ui::theme::Theme) -> View {
    let small = theme.text_style(TextTier::Caption);
    let icon = label("\u{2014}")
        .typography(theme.text_style(TextTier::Subtitle))
        .color(tc.text_tertiary)
        .build();
    let text = label("No snapshots yet")
        .typography(theme.text_style(TextTier::Callout))
        .color(tc.text_secondary)
        .weight(FontWeight::SemiBold)
        .build();
    let hint = label("Save the project to start a history.")
        .typography(small)
        .color(tc.text_tertiary)
        .build();
    vstack(vec![icon, text, hint])
        .gap(Space::Px(6.0))
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .center()
                .padding(Space::Px(24.0))
        })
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
