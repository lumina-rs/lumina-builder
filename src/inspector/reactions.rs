//! Per-event and project-level toast reactions, confirmation guards, and keyboard shortcut editors.

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{EventResult, FontWeight, KeyEvent, Overflow, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, ControlSize, SelectOption, alert_dialog, button,
    confirm_dialog, select_items, select_option, text_input,
};

use crate::description::{
    ConfirmationGuard, GuardVariant, Project, ToastActionConfig, ToastReaction, ToastVariant,
    default_toast_duration, is_destructive_event_name,
};
use crate::validation::NON_NEGATIVE;

use super::helpers::close_icon_btn;
use super::{DocRef, EditorCache, InspectorState, ShortcutRecordTarget};

// =============================================================================
// Per-Event Reactions & Shortcuts Editors (§1.17, §1.18, §1.19)
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(super) fn build_event_shortcut_row(
    inspector: &InspectorState,
    doc: &DocRef,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    node_id: Option<&str>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();

    let bound = proj.shortcut_for_event(handler_name);
    let active_rec = inspector.recording_shortcut.get();
    let is_recording = matches!(
        active_rec.as_ref(),
        Some(ShortcutRecordTarget::ForEvent { event, .. }) if event == handler_name
    );

    let btn_label = if is_recording {
        "Press keys\u{2026}".to_string()
    } else if let Some(sc) = bound {
        sc.display_string()
    } else {
        "Record\u{2026}".to_string()
    };
    let btn_variant = if is_recording {
        UiButtonVariant::Primary
    } else if bound.is_some() {
        UiButtonVariant::Secondary
    } else {
        UiButtonVariant::Ghost
    };

    let target = ShortcutRecordTarget::ForEvent {
        event: handler_name.to_string(),
        node_id: node_id.map(ToString::to_string),
    };
    let mut rec_btn = button(&btn_label)
        .variant(btn_variant)
        .size(ControlSize::Small)
        .build()
        .key(format!("inspector-shortcut-record-{slot_key}"))
        .on_click({
            let rec_sig = inspector.recording_shortcut.clone();
            let target = target.clone();
            move || {
                if is_recording {
                    rec_sig.set(None);
                } else {
                    rec_sig.set(Some(target.clone()));
                }
            }
        });
    if is_recording {
        let insp = inspector.clone();
        rec_btn = rec_btn.on_key_down(move |e: &KeyEvent| {
            if let KeyEvent::Down { key, modifiers } = e
                && insp.commit_recorded_shortcut(*key, *modifiers)
            {
                return EventResult::Consume;
            }
            EventResult::Propagate
        });
    }

    let mut row_items = vec![
        label("Shortcut")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        rec_btn,
    ];
    if bound.is_some() {
        let ev_name = handler_name.to_string();
        row_items.push(close_icon_btn("Clear shortcut", theme).on_click({
            let doc = doc.clone();
            move || {
                let ev = ev_name.clone();
                doc.update_project(move |p| {
                    p.keyboard_shortcuts.retain(|s| s.event != ev);
                });
            }
        }));
    }

    out.push(
        hstack(row_items)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    if let Some(sc) = bound {
        let combo = sc.canonical_combo();
        let conflicts: Vec<&str> = proj
            .keyboard_shortcuts
            .iter()
            .filter(|other| other.event != handler_name && other.canonical_combo() == combo)
            .map(|other| other.event.as_str())
            .collect();
        if !conflicts.is_empty() {
            out.push(
                label(format!("Conflicts with {}", conflicts.join(", ")))
                    .typography(small)
                    .color(tc.error)
                    .build(),
            );
        }
        if let Some(warn) = sc.platform_conflict_warning() {
            out.push(label(warn).typography(small).color(tc.warning).build());
        }
        if let Some(nid) = node_id
            && let Some(screen) = proj.screens.get(doc.active_screen.get_untracked())
            && let Some(node) = screen.root.find_node(nid)
            && node.widget.supports_shortcut_hint()
        {
            let show_hint = node.show_shortcut_hint;
            let nid_owned = nid.to_string();
            let doc_toggle = doc.clone();
            out.push(
                widgets::checkbox(show_hint, "Show shortcut hint on widget")
                    .build()
                    .key(format!("inspector-shortcut-hint-{slot_key}"))
                    .on_click(move || {
                        let nid_c = nid_owned.clone();
                        doc_toggle.update_active_root(move |root| {
                            if let Some(n) = root.find_node_mut(&nid_c) {
                                n.show_shortcut_hint = !n.show_shortcut_hint;
                            }
                        });
                    }),
            );
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_event_toast_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();
    let reaction = proj.toast_reactions.get(handler_name);
    let enabled = reaction.is_some();

    let ev_for_toggle = handler_name.to_string();
    out.push(
        widgets::checkbox(enabled, "Show toast when event fires")
            .build()
            .key(format!("inspector-toast-toggle-{slot_key}"))
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    let ev = ev_for_toggle.clone();
                    doc.update_project(move |p| match p.toast_reactions.entry(ev.clone()) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            e.remove();
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            let mut r = ToastReaction::new(format!("{ev} completed"));
                            r.variant = ToastVariant::Success;
                            e.insert(r);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    let Some(toast_cfg) = reaction else {
        return out;
    };

    let mut fields: Vec<View> = Vec::new();

    // Toast message text
    let text_state = cache.borrow_mut().text_state(
        &format!("__toast_text_{slot_key}_{handler_name}__"),
        &toast_cfg.text,
    );
    fields.push(
        vstack(vec![
            label("Toast Message")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&text_state)
                .placeholder("Document saved")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_text: &str| {
                        let ev = ev.clone();
                        let text = new_text.to_string();
                        doc.update_project(move |p| {
                            if let Some(r) = p.toast_reactions.get_mut(&ev) {
                                r.text = text;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Variant selector
    let var_idx = ToastVariant::ALL
        .iter()
        .position(|v| *v == toast_cfg.variant)
        .unwrap_or(0);
    let var_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__toast_var_{slot_key}_{handler_name}__"), var_idx);
    let var_open = cache.borrow_mut().bool_signal(
        &format!("__toast_var_open_{slot_key}_{handler_name}__"),
        false,
    );
    let var_opts: Vec<SelectOption> = ToastVariant::ALL
        .iter()
        .copied()
        .map(|variant| {
            let doc = doc.clone();
            let ev = handler_name.to_string();
            select_option(variant.label()).on_select(move || {
                let ev = ev.clone();
                doc.update_project(move |p| {
                    if let Some(r) = p.toast_reactions.get_mut(&ev) {
                        r.variant = variant;
                    }
                });
            })
        })
        .collect();
    fields.push(
        vstack(vec![
            label("Variant")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            select_items(&var_opts, &var_sig, &var_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Sticky toggle + Duration
    let is_sticky = toast_cfg.is_sticky();
    fields.push(
        widgets::checkbox(is_sticky, "Sticky (manual dismiss)")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let ev = handler_name.to_string();
                move |_| {
                    let ev = ev.clone();
                    doc.update_project(move |p| {
                        if let Some(r) = p.toast_reactions.get_mut(&ev) {
                            r.duration_secs = if r.is_sticky() {
                                default_toast_duration()
                            } else {
                                0.0
                            };
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if !is_sticky {
        let dur_num = cache.borrow_mut().number_state(
            &format!("__toast_dur_{slot_key}_{handler_name}__"),
            toast_cfg.duration_secs,
        );
        fields.push(
            hstack(vec![
                label("Duration (s)")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                spacer().into(),
                widgets::number_input(&dur_num)
                    .range(0.1, NON_NEGATIVE.max)
                    .step(0.5)
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |v: f32| {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                if let Some(r) = p.toast_reactions.get_mut(&ev) {
                                    r.duration_secs = v;
                                }
                            });
                        }
                    })
                    .build()
                    .with_style(|s| s.width(88.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
        );
    }

    // Optional action button
    let has_action = toast_cfg.action.is_some();
    fields.push(
        widgets::checkbox(has_action, "Action button")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let ev = handler_name.to_string();
                move |_| {
                    let ev = ev.clone();
                    doc.update_project(move |p| {
                        if let Some(r) = p.toast_reactions.get_mut(&ev) {
                            if r.action.is_some() {
                                r.action = None;
                            } else {
                                r.action = Some(ToastActionConfig {
                                    label: "Undo".to_string(),
                                    event: format!("Undo{ev}"),
                                });
                            }
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if let Some(ref action) = toast_cfg.action {
        let lbl_state = cache.borrow_mut().text_state(
            &format!("__toast_act_lbl_{slot_key}_{handler_name}__"),
            &action.label,
        );
        let ev_state = cache.borrow_mut().text_state(
            &format!("__toast_act_ev_{slot_key}_{handler_name}__"),
            &action.event,
        );
        fields.push(
            hstack(vec![
                vstack(vec![
                    label("Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&lbl_state)
                        .placeholder("Undo")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |new_lbl: &str| {
                                let ev = ev.clone();
                                let lbl = new_lbl.to_string();
                                doc.update_project(move |p| {
                                    if let Some(r) = p.toast_reactions.get_mut(&ev)
                                        && let Some(ref mut a) = r.action
                                    {
                                        a.label = lbl;
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                vstack(vec![
                    label("Event")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&ev_state)
                        .placeholder("UndoAction")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |new_ev: &str| {
                                let ev = ev.clone();
                                let target = new_ev.to_string();
                                doc.update_project(move |p| {
                                    if let Some(r) = p.toast_reactions.get_mut(&ev)
                                        && let Some(ref mut a) = r.action
                                    {
                                        a.event = target;
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        );
    }

    // Inline themed live toast preview
    let mut preview_toast = widgets::toast(if toast_cfg.text.is_empty() {
        "Toast message"
    } else {
        &toast_cfg.text
    })
    .variant(toast_cfg.variant.to_ui())
    .theme(app_theme)
    .dismissible(is_sticky);
    if let Some(ref a) = toast_cfg.action
        && !a.label.trim().is_empty()
    {
        preview_toast = preview_toast.action(&a.label);
    }
    let preview_card = preview_toast
        .build()
        .with_style(|s| s.width_percent(100.0).pointer_events(false));
    fields.push(
        View::new()
            .key(format!("inspector-toast-preview-{slot_key}"))
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Xs)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .overflow(Overflow::Hidden),
            )
            .child(preview_card),
    );

    out.push(vstack(fields).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_left(Space::Sm)
            .border_left(2.0, tc.primary.with_alpha(0.35))
    }));
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_event_guard_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    slot_key: &str,
    handler_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut out = Vec::new();
    let guard = proj.confirmation_guards.get(handler_name);
    let enabled = guard.is_some();

    let ev_for_toggle = handler_name.to_string();
    out.push(
        widgets::checkbox(enabled, "Require confirmation")
            .build()
            .key(format!("inspector-guard-toggle-{slot_key}"))
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    let ev = ev_for_toggle.clone();
                    doc.update_project(move |p| match p.confirmation_guards.entry(ev.clone()) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            e.remove();
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            let mut g = ConfirmationGuard::new(
                                ev.clone(),
                                "Are you sure you want to continue?",
                            );
                            g.destructive = is_destructive_event_name(&ev);
                            e.insert(g);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    let Some(guard_cfg) = guard else {
        return out;
    };

    let mut fields: Vec<View> = Vec::new();

    // Variant picker: Confirm vs Alert
    let var_idx = GuardVariant::ALL
        .iter()
        .position(|v| *v == guard_cfg.variant)
        .unwrap_or(0);
    let var_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__guard_var_{slot_key}_{handler_name}__"), var_idx);
    let var_open = cache.borrow_mut().bool_signal(
        &format!("__guard_var_open_{slot_key}_{handler_name}__"),
        false,
    );
    let var_opts: Vec<SelectOption> = GuardVariant::ALL
        .iter()
        .copied()
        .map(|variant| {
            let doc = doc.clone();
            let ev = handler_name.to_string();
            select_option(variant.label()).on_select(move || {
                let ev = ev.clone();
                doc.update_project(move |p| {
                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                        g.variant = variant;
                    }
                });
            })
        })
        .collect();
    fields.push(
        vstack(vec![
            label("Dialog Type")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            select_items(&var_opts, &var_sig, &var_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Title
    let title_state = cache.borrow_mut().text_state(
        &format!("__guard_title_{slot_key}_{handler_name}__"),
        &guard_cfg.title,
    );
    fields.push(
        vstack(vec![
            label("Title")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&title_state)
                .placeholder("Delete Item")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_title: &str| {
                        let ev = ev.clone();
                        let title = new_title.to_string();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.title = title;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Message
    let msg_state = cache.borrow_mut().text_state(
        &format!("__guard_msg_{slot_key}_{handler_name}__"),
        &guard_cfg.message,
    );
    fields.push(
        vstack(vec![
            label("Message")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            text_input(&msg_state)
                .placeholder("This cannot be undone.")
                .on_change({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |new_msg: &str| {
                        let ev = ev.clone();
                        let msg = new_msg.to_string();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.message = msg;
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Px(2.0))
        .build(),
    );

    // Confirm / OK button label (+ Cancel label for Confirm)
    let confirm_state = cache.borrow_mut().text_state(
        &format!("__guard_confirm_lbl_{slot_key}_{handler_name}__"),
        guard_cfg.confirm_label.as_deref().unwrap_or(""),
    );
    let confirm_placeholder = match guard_cfg.variant {
        GuardVariant::Confirm => "Confirm",
        GuardVariant::Alert => "OK",
    };
    if guard_cfg.variant == GuardVariant::Confirm {
        let cancel_state = cache.borrow_mut().text_state(
            &format!("__guard_cancel_lbl_{slot_key}_{handler_name}__"),
            guard_cfg.cancel_label.as_deref().unwrap_or(""),
        );
        fields.push(
            hstack(vec![
                vstack(vec![
                    label("Confirm Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&confirm_state)
                        .placeholder(confirm_placeholder)
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |val: &str| {
                                let ev = ev.clone();
                                let trimmed = val.trim().to_string();
                                doc.update_project(move |p| {
                                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                        g.confirm_label = (!trimmed.is_empty()).then_some(trimmed);
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                vstack(vec![
                    label("Cancel Label")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    text_input(&cancel_state)
                        .placeholder("Cancel")
                        .on_change({
                            let doc = doc.clone();
                            let ev = handler_name.to_string();
                            move |val: &str| {
                                let ev = ev.clone();
                                let trimmed = val.trim().to_string();
                                doc.update_project(move |p| {
                                    if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                        g.cancel_label = (!trimmed.is_empty()).then_some(trimmed);
                                    }
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        );

        fields.push(
            widgets::checkbox(guard_cfg.destructive, "Destructive action")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let ev = handler_name.to_string();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_project(move |p| {
                            if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                g.destructive = !g.destructive;
                            }
                        });
                        EventResult::Consume
                    }
                }),
        );

        let cancel_ev_state = cache.borrow_mut().text_state(
            &format!("__guard_cancel_ev_{slot_key}_{handler_name}__"),
            guard_cfg.cancel_event.as_deref().unwrap_or(""),
        );
        fields.push(
            vstack(vec![
                label("Cancel Event (optional)")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&cancel_ev_state)
                    .placeholder("e.g. DeleteCancelled")
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |val: &str| {
                            let ev = ev.clone();
                            let trimmed = val.trim().to_string();
                            doc.update_project(move |p| {
                                if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                    g.cancel_event = (!trimmed.is_empty()).then_some(trimmed);
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );
    } else {
        fields.push(
            vstack(vec![
                label("OK Label")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&confirm_state)
                    .placeholder(confirm_placeholder)
                    .on_change({
                        let doc = doc.clone();
                        let ev = handler_name.to_string();
                        move |val: &str| {
                            let ev = ev.clone();
                            let trimmed = val.trim().to_string();
                            doc.update_project(move |p| {
                                if let Some(g) = p.confirmation_guards.get_mut(&ev) {
                                    g.confirm_label = (!trimmed.is_empty()).then_some(trimmed);
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        );
    }

    // Inline miniature themed dialog preview using the real lumina-ui dialog widget
    let preview_title = if guard_cfg.title.is_empty() {
        "Confirm"
    } else {
        &guard_cfg.title
    };
    let preview_msg = if guard_cfg.message.is_empty() {
        "Are you sure?"
    } else {
        &guard_cfg.message
    };
    let dialog_view = match guard_cfg.variant {
        GuardVariant::Confirm => {
            let mut d = confirm_dialog(preview_title, preview_msg)
                .theme(app_theme)
                .danger(guard_cfg.destructive);
            if let Some(ref lbl) = guard_cfg.confirm_label {
                d = d.confirm_label(lbl);
            }
            if let Some(ref lbl) = guard_cfg.cancel_label {
                d = d.cancel_label(lbl);
            }
            d.build()
        }
        GuardVariant::Alert => {
            let mut d = alert_dialog(preview_title, preview_msg).theme(app_theme);
            if let Some(ref lbl) = guard_cfg.confirm_label {
                d = d.ok_label(lbl);
            }
            d.build()
        }
    }
    .with_style(|s| s.width_percent(100.0).pointer_events(false));

    fields.push(
        View::new()
            .key(format!("inspector-guard-preview-{slot_key}"))
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Xs)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .overflow(Overflow::Hidden),
            )
            .child(dialog_view),
    );

    out.push(vstack(fields).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_left(Space::Sm)
            .border_left(2.0, tc.warning.with_alpha(0.45))
    }));
    out
}

// =============================================================================
// Project-Level Reactions & Shortcuts Overview (Screen Inspector)
// =============================================================================

pub(super) fn build_project_toast_list(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let triggered = proj.triggered_events();
    let mut items = Vec::new();

    if proj.toast_reactions.is_empty() {
        items.push(
            label("No toast reactions configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (event, r) in &proj.toast_reactions {
            let orphaned = !triggered.contains(event);
            let mut card_rows = vec![
                hstack(vec![
                    label(event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    label(r.variant.label())
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    close_icon_btn(format!("Remove toast for {event}"), theme).on_click({
                        let doc = doc.clone();
                        let ev = event.clone();
                        move || {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                p.toast_reactions.remove(&ev);
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
                label(format!(
                    "\u{201C}{}\u{201D} \u{00B7} {}",
                    r.text,
                    if r.is_sticky() {
                        "Sticky".to_string()
                    } else {
                        format!("{:.1}s", r.duration_secs)
                    }
                ))
                .typography(small)
                .color(tc.text_secondary)
                .truncate()
                .build(),
            ];
            if orphaned {
                card_rows.push(
                    label("Orphaned: no widget or shortcut fires this event")
                        .typography(small)
                        .color(tc.warning)
                        .build(),
                );
            }
            let preview_card = widgets::toast(&r.text)
                .variant(r.variant.to_ui())
                .theme(app_theme)
                .dismissible(r.is_sticky())
                .build()
                .with_style(|s| s.width_percent(100.0).pointer_events(false));
            card_rows.push(preview_card);

            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Xs)
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border)
                            .overflow(Overflow::Hidden),
                    )
                    .children(card_rows),
            );
        }
    }

    // Add new project-level toast reaction
    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_toast_ev__", "");
    let commit_add_toast = {
        let doc = doc.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            doc.update_project(move |p| {
                p.toast_reactions
                    .entry(name.clone())
                    .or_insert_with(|| ToastReaction::new(format!("{name} completed")));
            });
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let commit = commit_add_toast.clone();
                    move |_: &str| commit()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("+ Add")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(commit_add_toast),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}

pub(super) fn build_project_guard_list(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
    _app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let triggered = proj.triggered_events();
    let mut items = Vec::new();

    if proj.confirmation_guards.is_empty() {
        items.push(
            label("No confirmation guards configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (event, g) in &proj.confirmation_guards {
            let orphaned = !triggered.contains(event);
            let mut card_rows = vec![
                hstack(vec![
                    label(event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    label(if g.destructive && g.variant == GuardVariant::Confirm {
                        "Danger"
                    } else {
                        g.variant.short_label()
                    })
                    .typography(small)
                    .color(if g.destructive && g.variant == GuardVariant::Confirm {
                        tc.error
                    } else {
                        tc.text_secondary
                    })
                    .build(),
                    close_icon_btn(format!("Remove guard for {event}"), theme).on_click({
                        let doc = doc.clone();
                        let ev = event.clone();
                        move || {
                            let ev = ev.clone();
                            doc.update_project(move |p| {
                                p.confirmation_guards.remove(&ev);
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
                label(format!("{} \u{2014} {}", g.title, g.message))
                    .typography(small)
                    .color(tc.text_secondary)
                    .truncate()
                    .build(),
            ];
            if orphaned {
                card_rows.push(
                    label("Orphaned: no widget or shortcut fires this event")
                        .typography(small)
                        .color(tc.warning)
                        .build(),
                );
            }
            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Px(2.0))
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border),
                    )
                    .children(card_rows),
            );
        }
    }

    // Suggest guards for unguarded destructive widget events (§1.18 lint)
    for event in proj.widget_fired_events() {
        if is_destructive_event_name(&event) && !proj.confirmation_guards.contains_key(&event) {
            let ev_clone = event.clone();
            items.push(
                hstack(vec![
                    label(format!("Unguarded: {event}"))
                        .typography(small)
                        .color(tc.warning)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    button("Add Guard")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .build()
                        .on_click({
                            let doc = doc.clone();
                            move || {
                                let ev = ev_clone.clone();
                                doc.update_project(move |p| {
                                    let mut g = ConfirmationGuard::new(
                                        ev.clone(),
                                        "This cannot be undone.",
                                    );
                                    g.destructive = true;
                                    p.confirmation_guards.insert(ev, g);
                                });
                            }
                        }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            );
        }
    }

    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_guard_ev__", "");
    let commit_add_guard = {
        let doc = doc.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            doc.update_project(move |p| {
                p.confirmation_guards
                    .entry(name.clone())
                    .or_insert_with(|| {
                        let mut g = ConfirmationGuard::new(
                            name.clone(),
                            "Are you sure you want to continue?",
                        );
                        g.destructive = is_destructive_event_name(&name);
                        g
                    });
            });
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let commit = commit_add_guard.clone();
                    move |_: &str| commit()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("+ Add")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(commit_add_guard),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}

pub(super) fn build_project_shortcut_list(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();
    let active_rec = inspector.recording_shortcut.get();

    // Filter input when multiple shortcuts exist
    let filter_state = cache
        .borrow_mut()
        .draft_text_state("__proj_sc_filter__", "");
    let filter_query = filter_state.get().trim().to_ascii_lowercase();
    if proj.keyboard_shortcuts.len() > 2 || !filter_query.is_empty() {
        items.push(
            text_input(&filter_state)
                .placeholder("Filter shortcuts\u{2026}")
                .build(),
        );
    }

    if proj.keyboard_shortcuts.is_empty() {
        items.push(
            label("No app shortcuts configured yet.")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    } else {
        for (i, sc) in proj.keyboard_shortcuts.iter().enumerate() {
            let combo_str = sc.display_string();
            if !filter_query.is_empty()
                && !sc.event.to_ascii_lowercase().contains(&filter_query)
                && !combo_str.to_ascii_lowercase().contains(&filter_query)
            {
                continue;
            }
            let is_recording = active_rec == Some(ShortcutRecordTarget::ReplaceIndex(i));
            let combo = sc.canonical_combo();
            let duplicate = proj
                .keyboard_shortcuts
                .iter()
                .enumerate()
                .any(|(j, other)| j != i && other.canonical_combo() == combo);
            let sources = proj.widgets_firing_event(&sc.event);

            let rec_btn = button(if is_recording {
                "Press keys\u{2026}".to_string()
            } else {
                combo_str
            })
            .key(format!("inspector-project-shortcut-record-{i}"))
            .variant(if is_recording {
                UiButtonVariant::Primary
            } else {
                UiButtonVariant::Secondary
            })
            .size(ControlSize::Small)
            .build()
            .on_click({
                let rec_sig = inspector.recording_shortcut.clone();
                move || {
                    if is_recording {
                        rec_sig.set(None);
                    } else {
                        rec_sig.set(Some(ShortcutRecordTarget::ReplaceIndex(i)));
                    }
                }
            });

            let mut card_rows = vec![
                hstack(vec![
                    rec_btn,
                    label(&sc.event)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::SemiBold)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    close_icon_btn(format!("Remove shortcut for {}", sc.event), theme).on_click({
                        let doc = doc.clone();
                        move || {
                            doc.update_project(move |p| {
                                if i < p.keyboard_shortcuts.len() {
                                    p.keyboard_shortcuts.remove(i);
                                }
                            });
                        }
                    }),
                ])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            ];

            if sources.is_empty() {
                card_rows.push(
                    label("Shortcut-only (no widget fires this event)")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            } else {
                let summary: Vec<String> = sources
                    .iter()
                    .take(3)
                    .map(|(scr, w)| format!("{scr}: {w}"))
                    .collect();
                card_rows.push(
                    label(format!("Widgets: {}", summary.join(", ")))
                        .typography(small)
                        .color(tc.text_secondary)
                        .truncate()
                        .build(),
                );
            }
            if duplicate {
                card_rows.push(
                    label("Duplicate key combination")
                        .typography(small)
                        .color(tc.error)
                        .build(),
                );
            }
            if let Some(warn) = sc.platform_conflict_warning() {
                card_rows.push(label(warn).typography(small).color(tc.warning).build());
            }

            items.push(
                View::new()
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Px(2.0))
                            .padding(Space::Xs)
                            .corner_radius(Radius::Sm)
                            .background(tc.surface)
                            .border(1.0, tc.border),
                    )
                    .children(card_rows),
            );
        }
    }

    // Show visible recording banner when recording a brand-new event shortcut
    if let Some(ShortcutRecordTarget::ForEvent {
        ref event,
        node_id: None,
    }) = active_rec
    {
        let rec_sig = inspector.recording_shortcut.clone();
        let (rec_bg, rec_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.10);
        let rec_border = rec_fg.with_alpha(0.55);
        items.push(
            hstack(vec![
                label(format!(
                    "Press keys for \"{event}\"\u{2026} (Esc to cancel)"
                ))
                .typography(small)
                .color(rec_fg)
                .weight(FontWeight::Medium)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                button("Cancel")
                    .variant(UiButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || rec_sig.set(None)),
            ])
            .gap(Space::Xs)
            .align(lumina::AlignItems::Center)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Xs, Space::Sm)
                    .background(rec_bg)
                    .border(1.0, rec_border)
                    .corner_radius(Radius::Sm)
            }),
        );
    }

    // Add new shortcut by event name and immediately start recording
    let add_ev = cache
        .borrow_mut()
        .draft_text_state("__proj_add_sc_ev__", "");
    let start_recording_new = {
        let rec_sig = inspector.recording_shortcut.clone();
        let add_ev = add_ev.clone();
        move || {
            let name = add_ev.get_untracked().trim().to_string();
            if name.is_empty() {
                return;
            }
            add_ev.set("");
            rec_sig.set(Some(ShortcutRecordTarget::ForEvent {
                event: name,
                node_id: None,
            }));
        }
    };
    items.push(
        hstack(vec![
            text_input(&add_ev)
                .placeholder("Event name\u{2026}")
                .on_submit({
                    let start = start_recording_new.clone();
                    move |_: &str| start()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            button("Record")
                .variant(UiButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click(start_recording_new),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
    );

    items
}
