//! Crash recovery dialog — modal UI for inspecting, recovering, or discarding
//! autosaved drafts left behind by previous interrupted sessions.
//!
//! Dismissing via "Later" or Escape is strictly non-destructive: it leaves all
//! drafts intact so the user can return to them via File > Recover Unsaved
//! Work… or on the next launch. Only explicit "Discard Draft" or "Discard All"
//! deletes recovery drafts.

use std::cell::Cell;
use std::rc::Rc;

use lumina::{Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View};
use lumina_ui::layout::{columns, hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, dialog_shell, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

use crate::autosave::{RecoveryEntry, format_utc_timestamp};
use crate::welcome::format_relative_time;
#[cfg(not(target_arch = "wasm32"))]
use crate::welcome::shorten_home_path;

// =============================================================================
// State
// =============================================================================

/// Reactive state for the crash recovery dialog.
#[derive(Clone)]
pub struct RecoveryDialogState {
    /// Whether the dialog is currently visible.
    pub visible: Signal<bool>,
    /// Current list of recoverable drafts.
    pub entries: Signal<Vec<RecoveryEntry>>,
    /// Index of the selected entry in `entries`.
    pub selected: Signal<Option<usize>>,
    /// Scroll position for the draft list.
    pub scroll: Signal<ScrollState>,
    /// Whether dismissing without recovering should open the Welcome screen
    /// (true when this dialog superseded Welcome on startup).
    open_welcome_on_close: Rc<Cell<bool>>,
}

impl RecoveryDialogState {
    /// Creates an initially hidden recovery dialog state.
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            entries: Signal::new(Vec::new()),
            selected: Signal::new(None),
            scroll: Signal::new(ScrollState::new()),
            open_welcome_on_close: Rc::new(Cell::new(false)),
        }
    }

    /// Opens the dialog populated with `entries`. When `open_welcome_on_close`
    /// is `true`, dismissing without recovering falls through to the Welcome
    /// screen.
    pub fn open_with(&self, entries: Vec<RecoveryEntry>, open_welcome_on_close: bool) {
        let initial_sel = if entries.is_empty() { None } else { Some(0) };
        self.entries.set(entries);
        self.selected.set(initial_sel);
        self.scroll.set(ScrollState::new());
        self.open_welcome_on_close.set(open_welcome_on_close);
        self.visible.set(true);
    }

    /// Updates the stored draft list and clamps `selected` to stay in range.
    pub fn set_entries(&self, entries: Vec<RecoveryEntry>) {
        let next_sel = if entries.is_empty() {
            None
        } else {
            let cur = self.selected.get_untracked().unwrap_or(0);
            Some(cur.min(entries.len() - 1))
        };
        self.entries.set(entries);
        self.selected.set(next_sel);
    }

    /// Consumes and returns whether dismissing should open the Welcome modal.
    pub fn take_open_welcome_on_close(&self) -> bool {
        self.open_welcome_on_close.replace(false)
    }
}

impl Default for RecoveryDialogState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Actions
// =============================================================================

/// Workspace callbacks invoked by the recovery dialog.
#[derive(Clone)]
pub struct RecoveryDialogActions {
    /// Recovers the chosen draft into the active workspace. Returns `true` if
    /// recovery succeeded (dialog closes and Welcome stays suppressed);
    /// returns `false` if cancelled or failed (dialog stays open).
    pub recover: Rc<dyn Fn(RecoveryEntry) -> bool>,
    /// Permanently discards a single draft and updates the entry list.
    pub discard_entry: Rc<dyn Fn(RecoveryEntry)>,
    /// Permanently discards all listed drafts (after confirmation).
    pub discard_all: Rc<dyn Fn()>,
    /// Called when the user dismisses the dialog without recovering ("Later",
    /// Escape, or after discarding the last remaining draft).
    pub on_dismiss: Rc<dyn Fn()>,
}

// =============================================================================
// Build
// =============================================================================

/// Builds the crash recovery modal overlay.
pub fn build_recovery_dialog(state: &RecoveryDialogState, actions: &RecoveryDialogActions) -> View {
    let state = state.clone();
    let actions = actions.clone();
    let cancel_state = state.clone();
    let cancel_actions = actions.clone();
    Modal::new(&state.visible)
        .key("recovery-modal")
        .on_cancel(move || {
            cancel_state.visible.set(false);
            (cancel_actions.on_dismiss)();
        })
        .content(move || {
            let entries = state.entries.get();
            build_dialog(&state, &actions, &entries)
        })
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
        .dismiss_on_escape(true)
        // Avoid accidental dismissal on launch from a stray click.
        .dismiss_on_outside(false)
        .build()
}

fn build_dialog(
    state: &RecoveryDialogState,
    actions: &RecoveryDialogActions,
    entries: &[RecoveryEntry],
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let subtitle_text = match entries.len() {
        0 => "No unsaved recovery drafts remain.".to_string(),
        1 => "1 unsaved draft was found from a previous session.".to_string(),
        n => format!("{n} unsaved drafts were found from previous sessions."),
    };

    let selected_idx = state.selected.get();
    let selected_entry = selected_idx.and_then(|i| entries.get(i)).cloned();

    let body_view: View = if entries.is_empty() {
        empty_state(tc, body, small)
    } else {
        let rows: Vec<View> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                draft_row(
                    i,
                    entry,
                    selected_idx == Some(i),
                    state.selected.clone(),
                    tc,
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
            .key_prefix("recovery-draft-list")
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

        let details = build_details(selected_entry.as_ref(), actions, tc, body, small);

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

    let discard_all_btn = widgets::button("Discard All")
        .variant(widgets::ButtonVariant::Ghost)
        .disabled(entries.is_empty())
        .build()
        .on_click({
            let discard_all = actions.discard_all.clone();
            move || discard_all()
        });

    let visible_cancel = state.visible.clone();
    let on_dismiss = actions.on_dismiss.clone();

    let visible_recover = state.visible.clone();
    let recover_entry = selected_entry.clone();
    let recover_fn = actions.recover.clone();
    let recover_state = state.clone();

    let density = theme.density().scale;
    let dlg_w = 680.0_f32.min(820.0 / density);
    let dlg_h = 460.0_f32.min(580.0 / density);

    dialog_shell("Recover Unsaved Work", body_view)
        .subtitle(subtitle_text)
        .size(dlg_w, dlg_h)
        .footer_leading(discard_all_btn)
        .cancel_label("Later")
        .on_cancel(move || {
            visible_cancel.set(false);
            on_dismiss();
        })
        .confirm_label("Recover")
        .confirm_disabled(selected_entry.is_none())
        .on_confirm(move || {
            let Some(entry) = recover_entry.clone() else {
                return;
            };
            if recover_fn(entry) {
                let _ = recover_state.take_open_welcome_on_close();
                visible_recover.set(false);
            }
        })
        .build()
}

// =============================================================================
// Sub-views
// =============================================================================

fn draft_row(
    idx: usize,
    entry: &RecoveryEntry,
    is_selected: bool,
    selected: Signal<Option<usize>>,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let (sel_bg, sel_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.14);
    let (sel_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
    let bg = if is_selected {
        sel_bg
    } else {
        Color::TRANSPARENT
    };
    let hover_bg = if is_selected {
        sel_hover_bg
    } else {
        tc.hover_overlay
    };
    let border = if is_selected {
        sel_fg.with_alpha(0.55)
    } else {
        Color::TRANSPARENT
    };

    let title_color = if is_selected { sel_fg } else { tc.text };
    let title = label(&entry.project_name)
        .typography(body)
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();

    let relative = format_relative_time(entry.saved_at);
    let time_lbl = label(if relative.is_empty() {
        format_utc_timestamp(entry.saved_at)
    } else {
        relative
    })
    .typography(small)
    .color(tc.text_tertiary)
    .build()
    .with_style(|s| s.flex_shrink(0.0));

    let header = hstack(vec![
        title.with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden)),
        time_lbl,
    ])
    .gap(Space::Sm)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let location = format_draft_location(entry);
    let location_lbl = label(location)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let counts = label(format!(
        "{} screen{}  \u{00B7}  {} widget{}",
        entry.screen_count,
        if entry.screen_count == 1 { "" } else { "s" },
        entry.widget_count,
        if entry.widget_count == 1 { "" } else { "s" },
    ))
    .typography(small)
    .color(tc.text_tertiary)
    .build();

    let current_theme = ThemeContext::current_theme();
    let focus = current_theme.focus_ring();
    vstack(vec![header, location_lbl, counts])
        .gap(Space::Px(2.0))
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(8.0), Space::Px(10.0))
                .background(bg)
                .border(1.0, border)
                .corner_radius(Radius::Px(6.0))
                .cursor(CursorStyle::Pointer)
        })
        .hover_style(StyleOverride::new().background(hover_bg))
        .focused_style(
            StyleOverride::new()
                .outline(focus.width, tc.focus_ring)
                .outline_offset(focus.offset),
        )
        .focusable(true)
        .role(Role::Button)
        .label(format!("Select recovery draft {}", entry.project_name))
        .on_click(move || selected.set(Some(idx)))
}

fn build_details(
    entry: Option<&RecoveryEntry>,
    actions: &RecoveryDialogActions,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let mut children: Vec<View> = Vec::new();

    if let Some(entry) = entry {
        let heading = label(&entry.project_name)
            .typography(body)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build();
        children.push(heading);

        let source_value = format_draft_location(entry);
        let saved_label = format_utc_timestamp(entry.saved_at);

        children.push(detail_pair("Source", &source_value, tc, small));
        children.push(detail_pair("Autosaved (UTC)", &saved_label, tc, small));
        children.push(detail_pair(
            "Contents",
            &format!(
                "{} screen{}, {} widget{}",
                entry.screen_count,
                if entry.screen_count == 1 { "" } else { "s" },
                entry.widget_count,
                if entry.widget_count == 1 { "" } else { "s" },
            ),
            tc,
            small,
        ));
        children.push(detail_pair(
            "Draft size",
            &format_bytes(entry.size_bytes),
            tc,
            small,
        ));

        if entry.original_modified_after_draft {
            let warn =
                label("The saved .lumina file on disk was modified more recently than this draft.")
                    .typography(small)
                    .color(tc.warning)
                    .wrap()
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Sm)
                            .background(tc.warning.with_alpha(0.12))
                            .border(1.0, tc.warning.with_alpha(0.35))
                            .corner_radius(Radius::Px(6.0))
                    });
            children.push(warn);
        }

        let note_text = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                "Recovering opens the draft as unsaved changes without overwriting your .lumina file until you Save."
            }
            #[cfg(target_arch = "wasm32")]
            {
                "Recovering restores this browser-saved draft into the workspace."
            }
        };
        let note = label(note_text)
            .typography(small)
            .color(tc.text_tertiary)
            .wrap()
            .build();
        children.push(note);

        let discard_one = widgets::button("Discard Draft")
            .variant(widgets::ButtonVariant::Danger)
            .size(widgets::ControlSize::Small)
            .build()
            .on_click({
                let discard = actions.discard_entry.clone();
                let entry_clone = entry.clone();
                move || discard(entry_clone.clone())
            });
        children.push(discard_one);
    } else {
        children.push(
            label("Select a draft to inspect its details.")
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }

    vstack(children)
        .gap(Space::Sm)
        .build()
        .key("recovery-details-pane")
        .with_style(|s| {
            s.width(248.0)
                .min_width(248.0)
                .flex_shrink(0.0)
                .padding(Space::Md)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(8.0))
        })
}

fn detail_pair(key: &str, value: &str, tc: &ThemeColors, small: TextMetrics) -> View {
    let k = label(key).typography(small).color(tc.text_tertiary).build();
    let v = label(value).typography(small).color(tc.text).wrap().build();
    vstack(vec![k, v])
        .gap(Space::Px(1.0))
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn empty_state(tc: &ThemeColors, body: TextMetrics, small: TextMetrics) -> View {
    let title = label("No recovery drafts")
        .typography(body)
        .color(tc.text_secondary)
        .weight(FontWeight::SemiBold)
        .build();
    let subtitle =
        label("Autosaved crash-recovery drafts appear here if Lumina Builder closes unexpectedly.")
            .typography(small)
            .color(tc.text_tertiary)
            .wrap()
            .build();
    vstack(vec![title, subtitle])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .center()
                .padding(Space::Px(24.0))
        })
}

fn format_draft_location(entry: &RecoveryEntry) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        entry
            .original_path
            .as_deref()
            .and_then(|p| p.to_str())
            .map(shorten_home_path)
            .unwrap_or_else(|| "Untitled project (never saved)".to_string())
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = entry;
        "Browser draft (local storage)".to_string()
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::PathBuf;

    use lumina::ViewTree;

    use super::*;

    fn sample_entry(name: &str, newer_original: bool) -> RecoveryEntry {
        RecoveryEntry {
            session_id: format!("session-{name}"),
            #[cfg(not(target_arch = "wasm32"))]
            path: PathBuf::from(format!("/tmp/{name}.recovery.json")),
            #[cfg(not(target_arch = "wasm32"))]
            lock_path: PathBuf::from(format!("/tmp/{name}.lock")),
            original_path: Some(PathBuf::from(format!("/tmp/{name}.lumina"))),
            saved_at: 1_750_000_000,
            project_name: name.to_string(),
            screen_count: 2,
            widget_count: 14,
            size_bytes: 4096,
            original_modified_after_draft: newer_original,
        }
    }

    fn stub_actions() -> RecoveryDialogActions {
        RecoveryDialogActions {
            recover: Rc::new(|_| true),
            discard_entry: Rc::new(|_| {}),
            discard_all: Rc::new(|| {}),
            on_dismiss: Rc::new(|| {}),
        }
    }

    #[test]
    fn recovery_dialog_layout_keeps_separators_and_bounds_scroller() {
        let state = RecoveryDialogState::new();
        let entries = vec![
            sample_entry("Taskflow", false),
            sample_entry("Dashboard", true),
        ];
        state.open_with(entries.clone(), true);
        let actions = stub_actions();

        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree
            .view_by_key("dialog-shell-top-sep")
            .expect("top separator");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom separator");
        assert!(
            top_sep.height >= 1.0,
            "top separator collapsed: {top_sep:?}"
        );
        assert!(
            bottom_sep.height >= 1.0,
            "bottom separator collapsed: {bottom_sep:?}"
        );

        let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, scroller) = tree
            .view_by_key("recovery-draft-list-scroll-viewport")
            .expect("draft scroller");
        let (_, details) = tree
            .view_by_key("recovery-details-pane")
            .expect("details pane");

        assert!(scroller.height > 150.0, "scroller collapsed: {scroller:?}");
        assert!(
            scroller.y >= header.y + header.height - 0.5,
            "scroller overlapped header"
        );
        assert!(
            scroller.y + scroller.height <= footer.y + 0.5,
            "scroller overlapped footer"
        );
        assert!(
            details.x >= scroller.x + scroller.width,
            "details pane overlapped list"
        );
    }

    #[test]
    fn set_entries_clamps_selection_and_clears_when_empty() {
        let state = RecoveryDialogState::new();
        state.open_with(
            vec![sample_entry("A", false), sample_entry("B", false)],
            false,
        );
        state.selected.set(Some(1));
        state.set_entries(vec![sample_entry("A", false)]);
        assert_eq!(state.selected.get_untracked(), Some(0));

        state.set_entries(Vec::new());
        assert_eq!(state.selected.get_untracked(), None);
    }
}
