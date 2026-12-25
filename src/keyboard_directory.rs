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
    Shortcut, Signal, Style, StyleOverride, View, clone,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
use lumina_ui::theme::{Space, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, ControlSize, alert, button, dialog_shell, icon_button, menu,
    menu_item, scroll_view, text_input, with_control_size,
};
use lumina_ui::{ActionBinding, ActionId, ActionRegistry, Radius, ScrollState, TextFieldState};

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
    /// Live search/filter query for quickly finding shortcuts.
    pub search: TextFieldState,
    /// Two-step confirmation arm for Reset All to Defaults.
    reset_armed: Signal<bool>,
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
            search: TextFieldState::new(""),
            reset_armed: Signal::new(false),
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
        self.reset_armed.set(false);
        self.search.set("");
        self.search.focused_signal().set(true);
        self.ctx_visible.set(false);
        self.visible.set(true);
    }

    /// Closes the modal and clears any active capture or context menu.
    pub fn close(&self) {
        self.capturing.set(None);
        self.feedback.set(None);
        self.reset_armed.set(false);
        self.search.set("");
        self.search.focused_signal().set(false);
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
        self.search.focused_signal().set(false);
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
        self.reset_armed.set(false);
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
    crate::editor_ui::builder_modal(&state.visible, "keyboard-directory-modal")
        .content(clone!([state], move || build_dialog(&state)))
        // Route Escape through dialog key handling and `Workspace::dismiss_active_modal`
        // so capture cancellation and search clearing run before closing.
        .dismiss_on_escape(false)
        .dismiss_on_outside(true)
        .on_dismiss(clone!([state], move |_| {
            state.ctx_visible.set(false);
            state.reset_armed.set(false);
            state.search.set("");
            state.search.focused_signal().set(false);
            state.cancel_capture();
        }))
        .build()
}

fn build_badge_context_menu_registration(state: &KeyboardDirectoryState) -> OverlayRegistration {
    OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
        state.ctx_visible.clone(),
        state.ctx_position.clone(),
        clone!(
            [state],
            Rc::new(move || build_badge_context_menu_content(&state))
        ),
    ))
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
        entries.push(
            menu_item("Reset to Default")
                .action(clone!([state => st], move || st.reset_action(target)))
                .into(),
        );
    }
    if binding.current_shortcut.is_some() {
        entries.push(
            menu_item("Unbind")
                .action(clone!([state => st], move || st.unbind_action(target)))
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
    with_control_size(ControlSize::Small, || build_dialog_inner(state))
}

fn build_dialog_inner(state: &KeyboardDirectoryState) -> View {
    let _ = state.actions.revision().get();
    let capturing = state.capturing.get();
    let feedback = state.feedback.get();

    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let title_style = theme.text_style(TextTier::Subtitle);
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let all_categories = directory_categories(&state.actions);
    let query = state.search.get().trim().to_ascii_lowercase();
    let categories: Vec<DirectoryCategory> = if query.is_empty() {
        all_categories
    } else {
        all_categories
            .into_iter()
            .filter_map(|cat| {
                let cat_matches = cat.name.to_ascii_lowercase().contains(&query);
                let entries: Vec<DirectoryEntry> = cat
                    .entries
                    .into_iter()
                    .filter(|entry| {
                        cat_matches
                            || match entry {
                                DirectoryEntry::Action(b) => {
                                    b.display_name.to_ascii_lowercase().contains(&query)
                                        || b.current_shortcut.as_ref().is_some_and(|s| {
                                            s.display().to_ascii_lowercase().contains(&query)
                                        })
                                        || b.alternate_shortcut.as_ref().is_some_and(|s| {
                                            s.display().to_ascii_lowercase().contains(&query)
                                        })
                                }
                                DirectoryEntry::ReadOnly { keys, description } => {
                                    description.to_ascii_lowercase().contains(&query)
                                        || keys.display().to_ascii_lowercase().contains(&query)
                                }
                            }
                    })
                    .collect();
                if entries.is_empty() {
                    None
                } else {
                    Some(DirectoryCategory {
                        name: cat.name,
                        entries,
                    })
                }
            })
            .collect()
    };

    let mid = categories.len().div_ceil(2);
    let (left_cats, right_cats) = categories.split_at(mid);

    let grid: View = if categories.is_empty() {
        lumina_ui::widgets::empty_state(format!(
            "No shortcuts match \u{201C}{}\u{201D}",
            state.search.get().trim()
        ))
        .description("Try searching by action name, category, or key.")
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Xl, Space::Px(24.0))
        })
    } else {
        let left_col = build_column(state, left_cats, capturing, tc).key("kbd-col-left");
        let right_col = build_column(state, right_cats, capturing, tc).key("kbd-col-right");
        hstack(vec![left_col, right_col])
            .gap(Space::Xxl)
            .align(AlignItems::Start)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Px(12.0), Space::Px(24.0))
            })
            .user_data(build_badge_context_menu_registration(state))
    };

    let body_scroll = scroll_view(grid)
        .scroll(&state.scroll)
        .key_prefix("kbd-shortcuts")
        .build();

    let mut search_builder = text_input(&state.search)
        .key("kbd-directory-search")
        .placeholder("Filter shortcuts by name, category, or key\u{2026}")
        .on_change(clone!([state.scroll => scroll], move |_| {
            scroll.set(ScrollState::new());
        }));
    if capturing.is_none() {
        search_builder = search_builder.request_focus();
    }
    let mut search_row_items: Vec<View> = vec![search_builder.build().flex_fill()];
    if !query.is_empty() {
        search_row_items.push(
            icon_button(
                lumina_ui::WidgetIcons::builtin().close,
                "Clear shortcut filter (Esc)",
            )
            .size(12.0)
            .color(tc.text_secondary)
            .theme(&*theme)
            .on_click(clone!([state.search => search], move || {
                search.set("");
                search.focused_signal().set(true);
            }))
            .build(),
        );
    }
    let search_bar = hstack(search_row_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0).flex_shrink(0.0).padding_edges(
                Space::Sm,
                Space::Px(24.0),
                Space::None,
                Space::Px(24.0),
            )
        });

    let mut body_parts = vec![search_bar];
    if let Some(fb) = feedback {
        body_parts.push(build_feedback_banner(state, &fb, &*theme));
    }
    body_parts.push(body_scroll);
    let body_view = vstack(body_parts).gap(Space::None).build().with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(lumina::Overflow::Hidden)
    });

    // Clicking empty dialog background cancels active capture.
    let body_view = if capturing.is_some() {
        body_view.on_click_event(clone!([state => st], move |_| {
            st.cancel_capture();
            EventResult::Consume
        }))
    } else {
        body_view
    };

    let all_cats_for_height = directory_categories(&state.actions);
    let all_mid = all_cats_for_height.len().div_ceil(2);
    let (h_left, h_right) = all_cats_for_height.split_at(all_mid);
    let left_h = estimate_column_height(h_left, body, small);
    let right_h = estimate_column_height(h_right, body, small);
    let content_h = left_h.max(right_h) + 44.0;

    let header_h = 20.0 + title_style.line_height + 2.0 + small.line_height + 20.0;
    let footer_h = 16.0 + 32.0 + 16.0;
    let chrome_h = header_h + footer_h + 2.0 + 24.0;
    let base_h = (content_h + chrome_h).min(640.0 / density);
    let base_w = 780.0_f32.min(880.0 / density);

    let has_overrides = state.actions.has_overrides();
    let armed = state.reset_armed.get();
    let reset_all_btn: View = if armed && has_overrides {
        hstack(vec![
            button("Cancel")
                .key("kbd-reset-all-cancel")
                .variant(ButtonVariant::Secondary)
                .theme(&*theme)
                .on_click(clone!([state.reset_armed => ra], move || ra.set(false)))
                .build(),
            button("Confirm Reset All")
                .key("kbd-reset-all-confirm")
                .variant(ButtonVariant::Danger)
                .theme(&*theme)
                .on_click(clone!([state => st], move || st.reset_all()))
                .build(),
        ])
        .gap(Space::Xs)
        .build()
    } else {
        Tooltip::new(if has_overrides {
            "Restore all shortcuts back to factory defaults"
        } else {
            "All shortcuts are currently using their factory defaults"
        })
        .trigger(
            button("Reset All to Defaults")
                .key("kbd-reset-all-btn")
                .variant(ButtonVariant::Secondary)
                .disabled(!has_overrides)
                .theme(&*theme)
                .on_click(clone!([state.reset_armed => ra], move || ra.set(true)))
                .build(),
        )
        .build()
    };

    dialog_shell("Keyboard Shortcuts", body_view)
        .subtitle("Click any shortcut to remap it. Right-click a binding to reset or unbind.")
        .size(base_w, base_h)
        .footer_leading(reset_all_btn)
        .cancel_label("Close")
        .on_cancel(clone!([state => st], move || st.close()))
        .build()
        .on_key_down(clone!([state => st_key], move |ev: &KeyEvent| match ev {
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
            KeyEvent::Down {
                key: Key::Escape,
                modifiers,
                ..
            } if modifiers.is_empty() && !st_key.search.get_untracked().trim().is_empty() => {
                st_key.search.set("");
                EventResult::Consume
            }
            _ => EventResult::Propagate,
        }))
}

fn build_feedback_banner(
    state: &KeyboardDirectoryState,
    feedback: &CaptureFeedback,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let banner = match feedback {
        CaptureFeedback::Collision {
            proposed,
            colliding_name,
            ..
        } => {
            let swap_btn = button("Swap")
                .variant(ButtonVariant::Primary)
                .theme(theme)
                .on_click(clone!([state => st], move || st.confirm_swap()))
                .build();
            let cancel_btn = button("Cancel")
                .variant(ButtonVariant::Secondary)
                .theme(theme)
                .on_click(clone!([state => st], move || st.cancel_capture()))
                .build();
            alert(format!(
                "{} is already assigned to {colliding_name}. Reassign?",
                proposed.display()
            ))
            .variant(AlertVariant::Warning)
            .compact()
            .trailing(hstack(vec![swap_btn, cancel_btn]).gap(Space::Xs).build())
            .build()
        }
        CaptureFeedback::Error { message, .. } => alert(message)
            .variant(AlertVariant::Error)
            .compact()
            .build(),
        CaptureFeedback::Notice { message } => alert(message)
            .variant(AlertVariant::Warning)
            .compact()
            .build(),
    };

    View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .flex_shrink(0.0)
                .padding_edges(Space::Sm, Space::Px(24.0), Space::None, Space::Px(24.0)),
        )
        .child(banner)
}

// =============================================================================
// Helpers
// =============================================================================

fn build_column(
    state: &KeyboardDirectoryState,
    categories: &[DirectoryCategory],
    capturing: Option<ActionId>,
    tc: &ThemeColors,
) -> View {
    let sections: Vec<View> = categories
        .iter()
        .map(|cat| build_category(state, cat, capturing, tc))
        .collect();

    vstack(sections)
        .gap(Space::Px(20.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).flex_basis(0.0).min_width(0.0))
}

fn build_category(
    state: &KeyboardDirectoryState,
    category: &DirectoryCategory,
    capturing: Option<ActionId>,
    tc: &ThemeColors,
) -> View {
    let heading = label(&category.name)
        .body()
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(Space::Px(4.0)));

    let mut rows: Vec<View> = vec![heading];
    for entry in &category.entries {
        rows.push(shortcut_row(state, entry, capturing, tc));
    }

    vstack(rows).gap(Space::Xs).build().fill_width()
}

fn shortcut_row(
    state: &KeyboardDirectoryState,
    entry: &DirectoryEntry,
    capturing: Option<ActionId>,
    tc: &ThemeColors,
) -> View {
    match entry {
        DirectoryEntry::ReadOnly { keys, description } => {
            let desc = label(*description).caption().build().flex_fill();
            let badge = Tooltip::new(
                "Hold Space while dragging to pan the canvas (built-in, non-remappable)",
            )
            .trigger(
                label(keys.display())
                    .caption()
                    .tertiary()
                    .weight(FontWeight::Medium)
                    .build()
                    .with_style(|s| {
                        s.padding_vh(Space::Px(2.0), Space::Px(8.0))
                            .background(tc.surface.with_alpha(0.3))
                            .corner_radius(Radius::Px(4.0))
                            .border(1.0, tc.border.with_alpha(0.45))
                            .flex_shrink(0.0)
                    }),
            )
            .build()
            .no_shrink();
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
                .caption()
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
                .wrap()
                .build()
                .flex_fill();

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
                .hover_style(if is_capturing {
                    StyleOverride::new().background(bg)
                } else {
                    StyleOverride::new().background_overlay(tc.hover_overlay)
                })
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
                        .caption()
                        .color(text_col)
                        .weight(FontWeight::Medium)
                        .build(),
                )
                .on_click_event(clone!([state => st], move |_| {
                    if is_capturing {
                        st.cancel_capture();
                    } else {
                        st.start_capture(action_id);
                    }
                    EventResult::Consume
                }));

            if can_context {
                badge = badge.on_context_menu(clone!(
                    [
                        state.ctx_target => ctx_target,
                        state.ctx_position => ctx_position,
                        state.ctx_visible => ctx_visible,
                    ],
                    move |e: &PointerEvent| {
                        ctx_target.set(Some(action_id));
                        ctx_position.set((e.x, e.y));
                        ctx_visible.set(true);
                        EventResult::Consume
                    }
                ));
            }

            let mut row_children = vec![desc];
            if !is_capturing
                && !is_custom
                && let Some(ref alt) = binding.alternate_shortcut
            {
                let alt_badge = Tooltip::new(format!(
                    "Alternate default shortcut for {}",
                    binding.display_name
                ))
                .trigger(
                    label(alt.display())
                        .caption()
                        .tertiary()
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                                .background(tc.surface.with_alpha(0.3))
                                .corner_radius(Radius::Px(4.0))
                                .border(1.0, tc.border.with_alpha(0.5))
                                .flex_shrink(0.0)
                        }),
                )
                .build()
                .no_shrink();
                row_children.push(alt_badge);
            }
            row_children.push(badge);

            hstack(row_children).gap(Space::Xs).build().with_style(|s| {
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

        // Two columns must have balanced widths (within 1px).
        let (_, col_left) = tree.view_by_key("kbd-col-left").expect("left col");
        let (_, col_right) = tree.view_by_key("kbd-col-right").expect("right col");
        assert!(
            (col_left.width - col_right.width).abs() <= 1.0,
            "columns imbalanced: left={col_left:?}, right={col_right:?}"
        );
    }

    #[test]
    fn reset_all_requires_two_step_confirmation() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, ViewTree};

        let state = KeyboardDirectoryState::new();
        let sc =
            Shortcut::with_modifiers([lumina::Modifier::Primary, lumina::Modifier::Shift], Key::K);
        state
            .actions
            .set_shortcut(keybindings::FILE_SAVE, Some(sc.clone()));
        assert!(state.actions.has_overrides());

        let click_key = |tree: &mut ViewTree, key: &str| {
            let (_, b) = tree.view_by_key(key).expect(key);
            let mut ctx = InteractionContext::new();
            let pt = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
            tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, pt, PointerEventKind::Up);
        };

        let mut tree = ViewTree::new(build_dialog(&state)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "kbd-reset-all-btn");
        assert!(
            state.actions.has_overrides(),
            "first click must arm confirmation rather than wiping overrides immediately"
        );
        assert!(state.reset_armed.get_untracked());

        let mut tree = ViewTree::new(build_dialog(&state)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        click_key(&mut tree, "kbd-reset-all-confirm");
        assert!(
            !state.actions.has_overrides(),
            "confirming reset must clear all custom overrides"
        );
    }
}
