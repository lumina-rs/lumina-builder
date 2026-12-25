//! Crash recovery dialog — modal UI for inspecting, recovering, or discarding
//! autosaved drafts left behind by previous interrupted sessions.
//!
//! Dismissing via "Later" or Escape is strictly non-destructive: it leaves all
//! drafts intact so the user can return to them via File > Recover Unsaved
//! Work… or on the next launch. Only explicit "Discard Draft" or "Discard All"
//! deletes recovery drafts.

use std::cell::Cell;
use std::rc::Rc;

use lumina::{
    Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View, clone,
};
use lumina_ui::layout::{columns, hstack, label, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::{Space, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, AlertVariant, alert, dialog_shell, scroll_view};
use lumina_ui::{Radius, ScrollState};

use crate::autosave::{RecoveryEntry, format_local_timestamp, format_relative_age};
#[cfg(not(target_arch = "wasm32"))]
use crate::welcome::shorten_home_path;

// =============================================================================
// State
// =============================================================================

/// Pending two-step in-app confirmation for destructive draft deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingDiscard {
    /// Armed confirmation to discard a single recovery draft.
    Entry(RecoveryEntry),
    /// Armed confirmation to discard all listed recovery drafts.
    All,
}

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
    /// Scroll position for the details pane.
    pub details_scroll: Signal<ScrollState>,
    /// Armed two-step confirmation target before unlinking drafts on disk.
    pub pending_discard: Signal<Option<PendingDiscard>>,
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
            details_scroll: Signal::new(ScrollState::new()),
            pending_discard: Signal::new(None),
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
        self.details_scroll.set(ScrollState::new());
        self.pending_discard.set(None);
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
        self.pending_discard.set(None);
    }

    /// Cancels any armed discard confirmation without deleting drafts.
    pub fn cancel_confirm(&self) {
        self.pending_discard.set(None);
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
    crate::editor_ui::builder_modal(&state.visible, "recovery-modal")
        .on_cancel(clone!([state, actions], move || {
            state.pending_discard.set(None);
            state.visible.set(false);
            (actions.on_dismiss)();
        }))
        .content(clone!([state, actions], move || {
            let entries = state.entries.get();
            build_dialog(&state, &actions, &entries)
        }))
        .dismiss_on_escape(false)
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
    let small = theme.text_style(TextTier::Caption);

    let subtitle_text = match entries.len() {
        0 => "No unsaved recovery drafts remain.".to_string(),
        1 => "1 unsaved draft was found from a previous session.".to_string(),
        n => format!("{n} unsaved drafts were found from previous sessions."),
    };

    let selected_idx = state.selected.get();
    let selected_entry = selected_idx.and_then(|i| entries.get(i)).cloned();
    let pending = state.pending_discard.get();

    let body_view: View = if entries.is_empty() {
        lumina_ui::widgets::empty_state("No recovery drafts")
            .description(
                "Autosaved crash-recovery drafts appear here if Lumina Builder closes unexpectedly.",
            )
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0))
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
                    state.pending_discard.clone(),
                    tc,
                )
            })
            .collect();

        let list = vstack(rows).gap(Space::Xs).build().fill_width();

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

        let details = build_details(
            selected_entry.as_ref(),
            pending.as_ref(),
            state,
            actions,
            tc,
            small,
        );

        let columns_row = columns(vec![list_pane, details])
            .gap(Space::Lg)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
            });

        let mut body_parts = vec![columns_row];
        if let Some(PendingDiscard::All) = pending {
            let confirm_bar = alert(format!(
                "Permanently delete all {} unsaved recovery draft{}? This cannot be undone.",
                entries.len(),
                if entries.len() == 1 { "" } else { "s" }
            ))
            .variant(AlertVariant::Error)
            .compact()
            .trailing(
                hstack(vec![
                    widgets::button("Cancel")
                        .key("recovery-cancel-discard-all")
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .on_click(clone!([state.pending_discard => pd], move || pd.set(None)))
                        .build(),
                    widgets::button("Confirm Discard All")
                        .key("recovery-confirm-discard-all")
                        .variant(widgets::ButtonVariant::Danger)
                        .size(widgets::ControlSize::Small)
                        .on_click(clone!(
                            [state.pending_discard => pd, actions.discard_all => discard_all],
                            move || {
                                pd.set(None);
                                discard_all();
                            }
                        ))
                        .build(),
                ])
                .gap(Space::Xs)
                .build(),
            )
            .build()
            .key("recovery-discard-all-confirm")
            .no_shrink();
            body_parts.push(confirm_bar);
        }

        vstack(body_parts).gap(Space::Sm).build().with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
                .padding_vh(Space::Px(12.0), Space::Px(16.0))
        })
    };

    let discard_all_armed = matches!(pending, Some(PendingDiscard::All));
    let discard_all_btn = Tooltip::new("Permanently delete all unsaved recovery drafts")
        .placement(OverlayAlignment::Top)
        .trigger(
            widgets::button("Discard All")
                .key("recovery-discard-all-btn")
                .variant(widgets::ButtonVariant::Danger)
                .disabled(entries.is_empty() || discard_all_armed)
                .on_click(clone!(
                    [state.pending_discard => pd],
                    move || pd.set(Some(PendingDiscard::All))
                ))
                .build(),
        )
        .build();

    let density = theme.density().scale;
    let dlg_w = 680.0_f32.min(820.0 / density);
    let dlg_h = 460.0_f32.min(580.0 / density);

    let entry_count = entries.len();
    let confirm_disabled = selected_entry.is_none();
    let do_recover = Rc::new(clone!(
        [state, actions.recover => recover_fn],
        move || {
            let Some(entry) = selected_entry.clone() else {
                return;
            };
            state.pending_discard.set(None);
            if recover_fn(entry) {
                let _ = state.take_open_welcome_on_close();
                state.visible.set(false);
            }
        }
    ));
    dialog_shell("Recover Unsaved Work", body_view)
        .subtitle(subtitle_text)
        .size(dlg_w, dlg_h)
        .footer_leading(discard_all_btn)
        .cancel_label("Later")
        .on_cancel(clone!(
            [state.visible => visible, state.pending_discard => pd, actions.on_dismiss => on_dismiss],
            move || {
                pd.set(None);
                visible.set(false);
                on_dismiss();
            }
        ))
        .confirm_label("Recover")
        .confirm_disabled(confirm_disabled)
        .on_confirm(clone!([do_recover], move || do_recover()))
        .build()
        .on_key_down(clone!(
            [state.selected => sel, state.pending_discard => pd, do_recover],
            move |e: &lumina::KeyEvent| {
                if let lumina::KeyEvent::Down { key, modifiers } = e
                    && modifiers.is_empty()
                {
                    if *key == lumina::Key::Escape && pd.get_untracked().is_some() {
                        pd.set(None);
                        return lumina::EventResult::Consume;
                    }
                    if entry_count == 0 {
                        return lumina::EventResult::Propagate;
                    }
                    let cur = sel.get_untracked().unwrap_or(0);
                    match key {
                        lumina::Key::Down => {
                            pd.set(None);
                            sel.set(Some((cur + 1).min(entry_count - 1)));
                            return lumina::EventResult::Consume;
                        }
                        lumina::Key::Up => {
                            pd.set(None);
                            sel.set(Some(cur.saturating_sub(1)));
                            return lumina::EventResult::Consume;
                        }
                        lumina::Key::Enter if !confirm_disabled => {
                            do_recover();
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
// Sub-views
// =============================================================================

fn draft_row(
    idx: usize,
    entry: &RecoveryEntry,
    is_selected: bool,
    selected: Signal<Option<usize>>,
    pending_discard: Signal<Option<PendingDiscard>>,
    tc: &ThemeColors,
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
        .body()
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();

    let relative = format_relative_age(entry.saved_at);
    let time_lbl = label(if relative.is_empty() {
        format_local_timestamp(entry.saved_at)
    } else {
        relative
    })
    .caption()
    .tertiary()
    .build()
    .no_shrink();

    let header = hstack(vec![
        title.with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden)),
        time_lbl,
    ])
    .gap(Space::Sm)
    .build()
    .fill_width();

    let location = format_draft_location(entry);
    let location_lbl = label(location).caption().build();

    let counts = label(format!(
        "{} screen{}  \u{00B7}  {} widget{}",
        entry.screen_count,
        if entry.screen_count == 1 { "" } else { "s" },
        entry.widget_count,
        if entry.widget_count == 1 { "" } else { "s" },
    ))
    .caption()
    .tertiary()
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
        .on_click(move || {
            pending_discard.set(None);
            selected.set(Some(idx));
        })
}

fn build_details(
    entry: Option<&RecoveryEntry>,
    pending_discard: Option<&PendingDiscard>,
    state: &RecoveryDialogState,
    actions: &RecoveryDialogActions,
    tc: &ThemeColors,
    small: TextMetrics,
) -> View {
    let mut children: Vec<View> = Vec::new();

    if let Some(entry) = entry {
        let heading = label(&entry.project_name)
            .body()
            .weight(FontWeight::SemiBold)
            .build();
        children.push(heading);

        let source_value = format_draft_location(entry);
        let local_time = format_local_timestamp(entry.saved_at);
        let relative = format_relative_age(entry.saved_at);
        let saved_label = if relative.is_empty() {
            local_time
        } else {
            format!("{local_time} ({relative})")
        };

        children.push(detail_pair("Source", &source_value, tc, small));
        children.push(detail_pair("Autosaved", &saved_label, tc, small));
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
            children.push(
                alert("The saved project file on disk was modified more recently than this draft.")
                    .variant(AlertVariant::Warning)
                    .compact()
                    .build()
                    .no_shrink(),
            );
        }

        let note_text = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                "Recovering opens the draft as unsaved changes without overwriting your project file until you Save. Clicking Later keeps drafts available under File \u{203A} Recover Unsaved Work\u{2026}"
            }
            #[cfg(target_arch = "wasm32")]
            {
                "Recovering restores this browser-saved draft into the workspace. Clicking Later keeps drafts available under File \u{203A} Recover Unsaved Work\u{2026}"
            }
        };
        let note = label(note_text).caption().tertiary().wrap().build();
        children.push(note);

        let entry_armed = matches!(
            pending_discard,
            Some(PendingDiscard::Entry(armed)) if armed.session_id == entry.session_id
        );
        if entry_armed {
            children.push(
                alert("Delete this recovery draft permanently? This cannot be undone.")
                    .variant(AlertVariant::Error)
                    .compact()
                    .build()
                    .no_shrink(),
            );
            children.push(
                hstack(vec![
                    widgets::button("Cancel")
                        .key("recovery-cancel-discard-one")
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .on_click(clone!([state.pending_discard => pd], move || pd.set(None)))
                        .build(),
                    widgets::button("Confirm Discard")
                        .key("recovery-confirm-discard-one")
                        .variant(widgets::ButtonVariant::Danger)
                        .size(widgets::ControlSize::Small)
                        .on_click(clone!(
                            [
                                state.pending_discard => pd,
                                actions.discard_entry => discard,
                                entry => entry_clone,
                            ],
                            move || {
                                pd.set(None);
                                discard(entry_clone.clone());
                            }
                        ))
                        .build(),
                ])
                .gap(Space::Xs)
                .build(),
            );
        } else {
            let discard_one = Tooltip::new("Permanently delete this recovery draft")
                .placement(OverlayAlignment::Top)
                .trigger(
                    widgets::button("Discard Draft")
                        .key("recovery-discard-one-btn")
                        .variant(widgets::ButtonVariant::Danger)
                        .size(widgets::ControlSize::Small)
                        .on_click(clone!(
                            [state.pending_discard => pd, entry => entry_clone],
                            move || pd.set(Some(PendingDiscard::Entry(entry_clone.clone())))
                        ))
                        .build(),
                )
                .build();
            children.push(discard_one);
        }
    } else {
        children.push(
            label("Select a draft to inspect its details.")
                .caption()
                .tertiary()
                .build(),
        );
    }

    let inner = vstack(children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).padding(Space::Md));

    scroll_view(inner)
        .scroll(&state.details_scroll)
        .key_prefix("recovery-details")
        .build()
        .key("recovery-details-pane")
        .with_style(|s| {
            s.width(248.0)
                .min_width(248.0)
                .flex_shrink(0.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(8.0))
        })
}

fn detail_pair(key: &str, value: &str, tc: &ThemeColors, small: TextMetrics) -> View {
    crate::editor_ui::kv_row(key, value, tc, small)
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

    #[test]
    fn discard_requires_in_app_two_step_confirmation() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind};
        use std::cell::Cell;

        let discarded_one = Rc::new(Cell::new(0usize));
        let discarded_all = Rc::new(Cell::new(0usize));
        let actions = RecoveryDialogActions {
            recover: Rc::new(|_| true),
            discard_entry: Rc::new(clone!([discarded_one], move |_| {
                discarded_one.set(discarded_one.get() + 1);
            })),
            discard_all: Rc::new(clone!([discarded_all], move || {
                discarded_all.set(discarded_all.get() + 1);
            })),
            on_dismiss: Rc::new(|| {}),
        };

        let state = RecoveryDialogState::new();
        let entries = vec![sample_entry("A", false), sample_entry("B", false)];
        state.open_with(entries.clone(), false);

        let click_key = |tree: &mut ViewTree, key: &str| {
            let (_, bounds) = tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("missing key {key}"));
            let mut ctx = InteractionContext::new();
            let pt = PointerEvent::new(
                bounds.x + bounds.width * 0.5,
                bounds.y + bounds.height * 0.5,
            );
            tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Up);
        };

        // 1. Clicking Discard Draft arms confirmation without deleting yet.
        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "recovery-discard-one-btn");
        assert_eq!(discarded_one.get(), 0);
        assert!(matches!(
            state.pending_discard.get_untracked(),
            Some(PendingDiscard::Entry(_))
        ));

        // 2. Cancel disarms without deleting.
        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "recovery-cancel-discard-one");
        assert_eq!(discarded_one.get(), 0);
        assert!(state.pending_discard.get_untracked().is_none());

        // 3. Arm again and confirm -> invokes discard_entry once.
        state
            .pending_discard
            .set(Some(PendingDiscard::Entry(entries[0].clone())));
        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "recovery-confirm-discard-one");
        assert_eq!(discarded_one.get(), 1);
        assert!(state.pending_discard.get_untracked().is_none());

        // 4. Discard All requires confirmation too.
        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "recovery-discard-all-btn");
        assert_eq!(discarded_all.get(), 0);
        assert!(matches!(
            state.pending_discard.get_untracked(),
            Some(PendingDiscard::All)
        ));

        let mut tree = ViewTree::new(build_dialog(&state, &actions, &entries)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "recovery-confirm-discard-all");
        assert_eq!(discarded_all.get(), 1);
    }
}
