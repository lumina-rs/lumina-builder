//! Keyboard shortcut directory — interactive modal listing and customizing
//! all application shortcuts.
//!
//! Reads live bindings from the shared [`ActionRegistry`] (grouped by category
//! in a two-column layout). Clicking any remappable shortcut badge enters
//! capture mode, runs conflict validation (direct collisions with Swap/Cancel,
//! OS-reserved denial, global text-editing shadow warning, modifier-subset
//! hints), and persists overrides to `keybindings.json` / `localStorage`.

use std::rc::Rc;

use lumina::{
    AlignItems, CursorStyle, EventResult, FontWeight, Key, KeyEvent, Modifiers, PointerEvent, Role,
    Shortcut, Signal, Style, StyleOverride, View,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration,
};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{
    ButtonVariant, ControlSize, button, dialog_shell, menu, menu_item, scroll_view,
};
use lumina_ui::{
    ActionBinding, ActionId, ActionRegistry, Modal, ModalBackdrop, Radius, ScrollState,
};

use crate::keybindings::{self, BindingConflict};
use crate::shortcuts;

// =============================================================================
// State
// =============================================================================

/// Inline feedback shown inside the keyboard directory during/after capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureFeedback {
    /// Another action already holds `proposed` — prompts for `[Swap] [Cancel]`.
    Collision {
        target: ActionId,
        proposed: Shortcut,
        colliding_id: ActionId,
        colliding_name: String,
        notice: Option<String>,
    },
    /// OS-reserved shortcut rejected; stays in capture mode.
    Error { target: ActionId, message: String },
    /// Binding accepted with a soft advisory notice (text-editing shadow or modifier overlap).
    Notice { message: String },
}

/// Reactive state for the keyboard directory modal.
#[derive(Clone)]
pub struct KeyboardDirectoryState {
    /// Whether the directory modal is currently shown.
    pub visible: Signal<bool>,
    /// Scroll state for the shortcuts body on compact viewports / large UI scales.
    pub scroll: Signal<ScrollState>,
    /// Live remappable action registry shared with the app runner and menus.
    pub actions: ActionRegistry,
    /// Action currently waiting for a keypress in capture mode, if any.
    pub capturing: Signal<Option<ActionId>>,
    /// Inline collision / error / notice banner state.
    pub feedback: Signal<Option<CaptureFeedback>>,
    /// Right-click context menu state on a shortcut badge.
    ctx_visible: Signal<bool>,
    ctx_position: Signal<(f32, f32)>,
    ctx_target: Signal<Option<ActionId>>,
}

impl KeyboardDirectoryState {
    pub fn new() -> Self {
        Self::with_actions(keybindings::default_registry())
    }

    pub fn with_actions(actions: ActionRegistry) -> Self {
        Self {
            visible: Signal::new(false),
            scroll: Signal::new(ScrollState::new()),
            actions,
            capturing: Signal::new(None),
            feedback: Signal::new(None),
            ctx_visible: Signal::new(false),
            ctx_position: Signal::new((0.0, 0.0)),
            ctx_target: Signal::new(None),
        }
    }

    /// Opens the keyboard directory modal, resets scroll, and clears any stale capture state.
    pub fn open(&self) {
        self.scroll.set(ScrollState::new());
        self.capturing.set(None);
        self.feedback.set(None);
        self.ctx_visible.set(false);
        self.visible.set(true);
    }

    /// Closes the modal and clears any active capture or context menu.
    pub fn close(&self) {
        self.capturing.set(None);
        self.feedback.set(None);
        self.ctx_visible.set(false);
        self.visible.set(false);
    }

    /// Returns `true` when the modal is open and actively capturing a shortcut.
    pub fn is_capturing(&self) -> bool {
        self.visible.get_untracked() && self.capturing.get_untracked().is_some()
    }

    /// Starts capture mode for `action`.
    pub fn start_capture(&self, action: ActionId) {
        self.ctx_visible.set(false);
        self.feedback.set(None);
        self.capturing.set(Some(action));
    }

    /// Cancels any active capture or collision prompt, leaving existing bindings intact.
    pub fn cancel_capture(&self) {
        self.capturing.set(None);
        self.feedback.set(None);
    }

    /// Handles a key press while capture mode is active.
    ///
    /// Returns `true` when the key was consumed by capture mode (preventing
    /// normal app shortcuts from firing).
    pub fn handle_key_capture(&self, key: Key, mods: Modifiers) -> bool {
        if !self.visible.get_untracked() {
            return false;
        }
        let Some(target) = self.capturing.get_untracked() else {
            return false;
        };

        // Bare Escape cancels capture without closing the modal.
        if key == Key::Escape && mods.is_empty() {
            self.cancel_capture();
            return true;
        }

        let proposed = keybindings::shortcut_from_key_event(key, mods);
        let bindings = self.actions.bindings();
        let is_global = bindings
            .iter()
            .find(|b| b.id == target)
            .is_some_and(|b| b.global);

        let conflicts = keybindings::validate_binding(&proposed, target, is_global, &bindings);

        // 1. OS-reserved: hard reject, stay in capture mode.
        if let Some(BindingConflict::OsReserved { reason }) = conflicts
            .iter()
            .find(|c| matches!(c, BindingConflict::OsReserved { .. }))
        {
            self.feedback.set(Some(CaptureFeedback::Error {
                target,
                message: format!("This shortcut is reserved by your operating system ({reason})."),
            }));
            return true;
        }

        // Collect optional soft advisory messages (text-editing shadow / modifier overlap).
        let notice = collect_soft_notice(&conflicts);

        // 2. Direct collision: show inline Swap / Cancel prompt.
        if let Some(BindingConflict::DirectCollision { action, name }) = conflicts
            .iter()
            .find(|c| matches!(c, BindingConflict::DirectCollision { .. }))
        {
            self.feedback.set(Some(CaptureFeedback::Collision {
                target,
                proposed,
                colliding_id: *action,
                colliding_name: name.clone(),
                notice,
            }));
            return true;
        }

        // 3. Clean (or soft-warning only): commit immediately and persist.
        self.actions.set_shortcut(target, Some(proposed));
        keybindings::save_from_registry(&self.actions);
        self.capturing.set(None);
        self.feedback
            .set(notice.map(|message| CaptureFeedback::Notice { message }));
        true
    }

    /// Confirms a pending direct-collision swap: unbinds the displaced action
    /// and assigns the proposed shortcut to the target action.
    pub fn confirm_swap(&self) {
        let Some(CaptureFeedback::Collision {
            target,
            proposed,
            colliding_id,
            notice,
            ..
        }) = self.feedback.get_untracked()
        else {
            return;
        };
        self.actions.set_shortcut(colliding_id, None);
        self.actions.set_shortcut(target, Some(proposed));
        keybindings::save_from_registry(&self.actions);
        self.capturing.set(None);
        self.feedback
            .set(notice.map(|message| CaptureFeedback::Notice { message }));
    }

    /// Resets one action back to its default shortcut and persists.
    pub fn reset_action(&self, id: ActionId) {
        self.ctx_visible.set(false);
        if self.actions.reset(id) {
            keybindings::save_from_registry(&self.actions);
        }
    }

    /// Unbinds one action (`current_shortcut = None`) and persists.
    pub fn unbind_action(&self, id: ActionId) {
        self.ctx_visible.set(false);
        if self.actions.set_shortcut(id, None) {
            keybindings::save_from_registry(&self.actions);
        }
    }

    /// Resets every action back to factory defaults and clears `keybindings.json`.
    pub fn reset_all(&self) {
        self.capturing.set(None);
        self.feedback.set(None);
        self.ctx_visible.set(false);
        self.actions.reset_all();
        keybindings::save_from_registry(&self.actions);
    }
}

impl Default for KeyboardDirectoryState {
    fn default() -> Self {
        Self::new()
    }
}

fn collect_soft_notice(conflicts: &[BindingConflict]) -> Option<String> {
    let mut parts = Vec::new();
    for c in conflicts {
        match c {
            BindingConflict::TextEditingShadow { action } => {
                parts.push(format!(
                    "This global shortcut may interfere with text editing ({action})."
                ));
            }
            BindingConflict::ModifierSubsetHint {
                other_name,
                other_shortcut,
            } => {
                parts.push(format!(
                    "{} ({other_name}) is also bound \u{2014} be careful with modifier overlap.",
                    other_shortcut.display()
                ));
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

// =============================================================================
// Display Projection
// =============================================================================

/// One display row in the keyboard directory (either a live remappable action
/// or a read-only informational entry like "Hold to pan").
enum DirectoryEntry {
    Action(ActionBinding),
    ReadOnly {
        keys: Shortcut,
        description: &'static str,
    },
}

struct DirectoryCategory {
    name: String,
    entries: Vec<DirectoryEntry>,
}

fn directory_categories(actions: &ActionRegistry) -> Vec<DirectoryCategory> {
    let mut categories: Vec<DirectoryCategory> = Vec::new();
    for binding in actions.bindings() {
        if let Some(cat) = categories.iter_mut().find(|c| c.name == binding.category) {
            cat.entries.push(DirectoryEntry::Action(binding));
        } else {
            let name = binding.category.clone();
            categories.push(DirectoryCategory {
                name,
                entries: vec![DirectoryEntry::Action(binding)],
            });
        }
    }
    // Include the non-remappable hold-to-pan modifier under Tools.
    if let Some(tools) = categories.iter_mut().find(|c| c.name == "Tools") {
        tools.entries.push(DirectoryEntry::ReadOnly {
            keys: shortcuts::pan_while_held(),
            description: "Hold to pan",
        });
    }
    categories
}

// =============================================================================
// Build
// =============================================================================

/// Builds the keyboard shortcut directory modal.
pub fn build_keyboard_directory(state: &KeyboardDirectoryState) -> View {
    let capturing = state.capturing.get().is_some();
    let state_content = state.clone();
    let state_cancel = state.clone();
    Modal::new(&state.visible)
        .key("keyboard-directory-modal")
        .content(move || build_dialog(&state_content))
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(lumina::Color::BLACK.with_alpha(0.45)),
        })
        // While capturing a shortcut, Escape cancels capture instead of closing the modal.
        .dismiss_on_escape(!capturing)
        .dismiss_on_outside(true)
        .on_dismiss(move |_| {
            state_cancel.ctx_visible.set(false);
            state_cancel.cancel_capture();
        })
        .build()
}

fn build_badge_context_menu_registration(state: &KeyboardDirectoryState) -> OverlayRegistration {
    let state = state.clone();
    OverlayRegistration::ContextMenu(ContextMenuRegistration {
        visible: state.ctx_visible.clone(),
        position: state.ctx_position.clone(),
        content: Rc::new(move || build_badge_context_menu_content(&state)),
        placement: OverlayAlignment::BottomStart,
        offset: 0.0,
        flip: true,
        dismiss_on_outside: true,
    })
}

fn build_badge_context_menu_content(state: &KeyboardDirectoryState) -> View {
    let Some(target) = state.ctx_target.get_untracked() else {
        return View::new();
    };
    let Some(binding) = state.actions.binding(target) else {
        return View::new();
    };
    let mut entries = Vec::new();
    if binding.is_customized() {
        let st = state.clone();
        entries.push(
            menu_item("Reset to Default")
                .action(move || st.reset_action(target))
                .into(),
        );
    }
    if binding.current_shortcut.is_some() {
        let st = state.clone();
        entries.push(
            menu_item("Unbind")
                .action(move || st.unbind_action(target))
                .into(),
        );
    }
    if entries.is_empty() {
        return View::new();
    }
    menu(entries).close_signal(&state.ctx_visible).build()
}

fn estimate_column_height(
    categories: &[DirectoryCategory],
    body: TextMetrics,
    small: TextMetrics,
) -> f32 {
    let heading_h = body.line_height + 4.0;
    let row_h = small.line_height + 10.0;
    let row_gap = 2.0;
    let cat_gap = 20.0;

    let mut h = 0.0;
    for (i, cat) in categories.iter().enumerate() {
        if i > 0 {
            h += cat_gap;
        }
        h += heading_h;
        for j in 0..cat.entries.len() {
            h += row_h;
            if j + 1 < cat.entries.len() {
                h += row_gap;
            }
        }
    }
    h
}

fn build_dialog(state: &KeyboardDirectoryState) -> View {
    let _ = state.actions.revision().get();
    let capturing = state.capturing.get();
    let feedback = state.feedback.get();

    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let title_style = theme.text_style(TextTier::Subtitle);
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let categories = directory_categories(&state.actions);
    let mid = categories.len().div_ceil(2);
    let (left_cats, right_cats) = categories.split_at(mid);

    let left_col = build_column(state, left_cats, capturing, tc, body, small);
    let right_col = build_column(state, right_cats, capturing, tc, body, small);

    let grid = hstack(vec![left_col, right_col])
        .gap(Space::Xxl)
        .align(AlignItems::Start)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(12.0), Space::Px(24.0))
        })
        .user_data(build_badge_context_menu_registration(state));

    let body_scroll = scroll_view(grid)
        .scroll(&state.scroll)
        .key_prefix("kbd-shortcuts")
        .build();

    let body_view = if let Some(fb) = feedback {
        let banner = build_feedback_banner(state, &fb, tc, small, &*theme);
        vstack(vec![banner, body_scroll])
            .gap(Space::Px(0.0))
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(lumina::Overflow::Hidden)
            })
    } else {
        body_scroll
    };

    // Clicking empty dialog background cancels active capture.
    let body_view = if capturing.is_some() {
        let st = state.clone();
        body_view.on_click_event(move |_| {
            st.cancel_capture();
            EventResult::Consume
        })
    } else {
        body_view
    };

    let left_h = estimate_column_height(left_cats, body, small);
    let right_h = estimate_column_height(right_cats, body, small);
    let content_h = left_h.max(right_h);

    let header_h = 20.0 + title_style.line_height + 2.0 + small.line_height + 20.0;
    let footer_h = 16.0 + 32.0 + 16.0;
    let chrome_h = header_h + footer_h + 2.0 + 24.0;
    let base_h = (content_h + chrome_h).min(640.0 / density);
    let base_w = 780.0_f32.min(880.0 / density);

    let has_overrides = state.actions.has_overrides();
    let reset_all_btn = button("Reset All to Defaults")
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Small)
        .disabled(!has_overrides)
        .theme(&*theme)
        .build()
        .on_click({
            let st = state.clone();
            move || st.reset_all()
        });

    let st_close = state.clone();
    let st_key = state.clone();
    dialog_shell("Keyboard Shortcuts", body_view)
        .subtitle("Click any shortcut to remap it. Right-click a customized binding to reset.")
        .size(base_w, base_h)
        .footer_leading(reset_all_btn)
        .cancel_label("Close")
        .on_cancel(move || st_close.close())
        .build()
        .on_key_down(move |ev: &KeyEvent| match ev {
            // While a collision prompt is showing, let Enter/Space activate
            // the focused [Swap] or [Cancel] button instead of capturing them.
            KeyEvent::Down { key, modifiers, .. }
                if matches!(
                    st_key.feedback.get_untracked(),
                    Some(CaptureFeedback::Collision { .. })
                ) && modifiers.is_empty()
                    && matches!(key, Key::Enter | Key::Space) =>
            {
                EventResult::Propagate
            }
            KeyEvent::Down { key, modifiers, .. }
                if st_key.handle_key_capture(*key, *modifiers) =>
            {
                EventResult::Consume
            }
            _ => EventResult::Propagate,
        })
}

fn build_feedback_banner(
    state: &KeyboardDirectoryState,
    feedback: &CaptureFeedback,
    tc: &ThemeColors,
    small: TextMetrics,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    match feedback {
        CaptureFeedback::Collision {
            proposed,
            colliding_name,
            ..
        } => {
            let msg = label(format!(
                "{} is already assigned to {colliding_name}. Reassign?",
                proposed.display()
            ))
            .typography(small)
            .color(tc.text)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let swap_btn = button("Swap")
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click({
                    let st = state.clone();
                    move || st.confirm_swap()
                });
            let cancel_btn = button("Cancel")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click({
                    let st = state.clone();
                    move || st.cancel_capture()
                });
            hstack(vec![msg, swap_btn, cancel_btn])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .flex_shrink(0.0)
                        .padding_vh(Space::Px(8.0), Space::Px(24.0))
                        .background(tc.warning.with_alpha(0.14))
                        .border_bottom(1.0, tc.warning.with_alpha(0.5))
                })
        }
        CaptureFeedback::Error { message, .. } => hstack(vec![
            label(message)
                .typography(small)
                .color(tc.error)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        ])
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .padding_vh(Space::Px(8.0), Space::Px(24.0))
                .background(tc.error.with_alpha(0.12))
                .border_bottom(1.0, tc.error.with_alpha(0.45))
        }),
        CaptureFeedback::Notice { message } => hstack(vec![
            label(message)
                .typography(small)
                .color(tc.warning)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        ])
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .padding_vh(Space::Px(8.0), Space::Px(24.0))
                .background(tc.warning.with_alpha(0.10))
                .border_bottom(1.0, tc.warning.with_alpha(0.35))
        }),
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn build_column(
    state: &KeyboardDirectoryState,
    categories: &[DirectoryCategory],
    capturing: Option<ActionId>,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let sections: Vec<View> = categories
        .iter()
        .map(|cat| build_category(state, cat, capturing, tc, body, small))
        .collect();

    vstack(sections)
        .gap(Space::Px(20.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
}

fn build_category(
    state: &KeyboardDirectoryState,
    category: &DirectoryCategory,
    capturing: Option<ActionId>,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let heading = label(&category.name)
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(Space::Px(4.0)));

    let mut rows: Vec<View> = vec![heading];
    for entry in &category.entries {
        rows.push(shortcut_row(state, entry, capturing, tc, small));
    }

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn shortcut_row(
    state: &KeyboardDirectoryState,
    entry: &DirectoryEntry,
    capturing: Option<ActionId>,
    tc: &ThemeColors,
    small: TextMetrics,
) -> View {
    match entry {
        DirectoryEntry::ReadOnly { keys, description } => {
            let desc = label(*description)
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let badge = label(keys.display())
                .typography(small)
                .color(tc.text_tertiary)
                .weight(FontWeight::Medium)
                .build()
                .with_style(|s| {
                    s.padding_vh(Space::Px(2.0), Space::Px(8.0))
                        .background(tc.surface.with_alpha(0.4))
                        .corner_radius(Radius::Px(4.0))
                        .border(1.0, tc.border.with_alpha(0.6))
                        .flex_shrink(0.0)
                });
            hstack(vec![desc, badge]).build().with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Px(4.0), Space::Px(0.0))
                    .align(AlignItems::Center)
            })
        }
        DirectoryEntry::Action(binding) => {
            let is_capturing = capturing == Some(binding.id);
            let is_custom = binding.is_customized();
            let desc = label(&binding.display_name)
                .typography(small)
                .color(if is_custom {
                    tc.text
                } else {
                    tc.text_secondary
                })
                .weight(if is_custom {
                    FontWeight::Medium
                } else {
                    FontWeight::Normal
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            let badge_text = if is_capturing {
                "Press a shortcut\u{2026}".to_string()
            } else {
                binding
                    .current_shortcut
                    .as_ref()
                    .map(Shortcut::display)
                    .unwrap_or_else(|| "\u{2014}".to_string())
            };

            let (cap_bg, cap_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
            let (cust_bg, cust_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.10);
            let (bg, border_col, text_col) = if is_capturing {
                (cap_bg, cap_fg, cap_fg)
            } else if is_custom {
                (cust_bg, cust_fg, tc.text)
            } else {
                (tc.surface.with_alpha(0.6), tc.border, tc.text)
            };

            let action_id = binding.id;
            let st_click = state.clone();
            let ctx_visible = state.ctx_visible.clone();
            let ctx_position = state.ctx_position.clone();
            let ctx_target = state.ctx_target.clone();
            let can_context = is_custom || binding.current_shortcut.is_some();

            let current_theme = ThemeContext::current_theme();
            let focus = current_theme.focus_ring();
            let mut badge = View::new()
                .key(format!("kbd-badge-{}", action_id.0))
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(8.0))
                        .background(bg)
                        .corner_radius(Radius::Px(4.0))
                        .border(1.0, border_col)
                        .flex_shrink(0.0)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_capturing {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .focusable(true)
                .role(Role::Button)
                .label(format!("Remap {} ({badge_text})", binding.display_name))
                .child(
                    label(&badge_text)
                        .typography(small)
                        .color(text_col)
                        .weight(FontWeight::Medium)
                        .build(),
                )
                .on_click_event(move |_| {
                    if is_capturing {
                        st_click.cancel_capture();
                    } else {
                        st_click.start_capture(action_id);
                    }
                    EventResult::Consume
                });

            if can_context {
                badge = badge.on_context_menu(move |e: &PointerEvent| {
                    ctx_target.set(Some(action_id));
                    ctx_position.set((e.x, e.y));
                    ctx_visible.set(true);
                    EventResult::Consume
                });
            }

            hstack(vec![desc, badge]).build().with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Px(4.0), Space::Px(0.0))
                    .align(AlignItems::Center)
            })
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn state_starts_hidden() {
        let s = KeyboardDirectoryState::new();
        assert!(!s.visible.get_untracked());
    }

    #[test]
    fn open_sets_visible() {
        let s = KeyboardDirectoryState::new();
        s.open();
        assert!(s.visible.get_untracked());
    }

    #[test]
    fn categories_are_non_empty() {
        let reg = keybindings::default_registry();
        for category in directory_categories(&reg) {
            assert!(
                !category.name.is_empty(),
                "category name should not be empty"
            );
            assert!(
                !category.entries.is_empty(),
                "category '{}' should have at least one entry",
                category.name
            );
        }
    }

    #[test]
    fn capture_remaps_detects_collision_swaps_and_cancels_on_escape() {
        let s = KeyboardDirectoryState::new();
        s.open();

        // Escape cancels capture without modifying bindings.
        s.start_capture(keybindings::FILE_SAVE);
        assert!(s.is_capturing());
        assert!(s.handle_key_capture(Key::Escape, Modifiers::none()));
        assert!(!s.is_capturing());
        assert_eq!(
            s.actions.shortcut(keybindings::FILE_SAVE),
            Some(shortcuts::save().normalized())
        );

        // Capturing an unused combo remaps immediately.
        s.start_capture(keybindings::FILE_SAVE);
        let mac = lumina::platform::mac_keyboard_conventions();
        let primary_shift = Modifiers {
            meta: mac,
            ctrl: !mac,
            shift: true,
            alt: false,
        };
        assert!(s.handle_key_capture(Key::K, primary_shift));
        assert!(!s.is_capturing());
        assert_eq!(
            s.actions.shortcut(keybindings::FILE_SAVE),
            Some(
                Shortcut::with_modifiers(
                    [lumina::Modifier::Primary, lumina::Modifier::Shift],
                    Key::K
                )
                .normalized()
            )
        );

        // Capturing Paste's shortcut triggers a Collision prompt; Swap unbinds Paste.
        s.start_capture(keybindings::FILE_SAVE);
        let primary_only = Modifiers {
            meta: mac,
            ctrl: !mac,
            shift: false,
            alt: false,
        };
        assert!(s.handle_key_capture(Key::V, primary_only));
        assert!(matches!(
            s.feedback.get_untracked(),
            Some(CaptureFeedback::Collision {
                colliding_id,
                ..
            }) if colliding_id == keybindings::EDIT_PASTE
        ));
        s.confirm_swap();
        assert_eq!(
            s.actions.shortcut(keybindings::FILE_SAVE),
            Some(shortcuts::paste().normalized())
        );
        assert_eq!(s.actions.shortcut(keybindings::EDIT_PASTE), None);

        // Reset All restores factory defaults.
        s.reset_all();
        assert_eq!(
            s.actions.shortcut(keybindings::FILE_SAVE),
            Some(shortcuts::save().normalized())
        );
        assert_eq!(
            s.actions.shortcut(keybindings::EDIT_PASTE),
            Some(shortcuts::paste().normalized())
        );
    }

    #[test]
    fn keyboard_directory_separators_and_scroller_are_bounded() {
        use lumina::ViewTree;
        let state = KeyboardDirectoryState::new();
        let mut tree = ViewTree::new(build_dialog(&state)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("dialog-shell-top-sep").expect("top sep");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom sep");
        let (_, scroller) = tree
            .view_by_key("kbd-shortcuts-scroll-viewport")
            .expect("scroller");

        assert!(top_sep.height >= 1.0, "top sep collapsed: {top_sep:?}");
        assert!(
            bottom_sep.height >= 1.0,
            "bottom sep collapsed: {bottom_sep:?}"
        );
        assert!(
            scroller.height > 200.0,
            "shortcuts scroller collapsed to {} px",
            scroller.height
        );
    }
}
