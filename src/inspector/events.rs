//! Widget event binding editors: named handlers, navigation actions, overlay triggers, and inline reactions.

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{
    AlignItems, CursorStyle, EventResult, FontWeight, Overflow, Role, Signal, Style, View,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{self, SelectOption, select_items, select_option, text_input};

use crate::description::{
    DEFAULT_DRAWER_SIZE, DrawerEdgeKind, EventAction, NavMode, NavTransitionKind, Project,
    RepeaterBinding, Screen, ScreenPresentation, Widget,
};

use super::helpers::close_icon_btn;
use super::reactions::{
    build_event_guard_section, build_event_shortcut_row, build_event_toast_section,
};
use super::{DocRef, EditorCache, InspectorState};

// =============================================================================
// Event Editors
// =============================================================================

/// Available event names per widget type.
pub(super) fn available_events(widget: &Widget) -> &'static [&'static str] {
    match widget {
        Widget::Button { .. } | Widget::Chip { .. } | Widget::IconButton { .. } => &["on_click"],
        Widget::Checkbox { .. } | Widget::Toggle { .. } | Widget::RadioGroup { .. } => {
            &["on_change"]
        }
        Widget::Select { .. } => &["on_change"],
        // Only the single-line field has a submit: a text area's Return inserts
        // a newline, and a number input commits through `on_change`.
        Widget::TextInput { .. } => &["on_submit", "on_change"],
        Widget::TextArea { .. } | Widget::NumberInput { .. } => &["on_change"],
        Widget::Tabs { .. } => &["on_change"],
        Widget::Slider { .. } => &["on_change"],
        Widget::Breadcrumb { .. } => &["on_navigate"],
        Widget::ListView { .. } | Widget::TreeView { .. } | Widget::Table { .. } => &["on_select"],
        Widget::Menu { .. } => &["on_select"],
        _ => &[],
    }
}

// Internal event-editor builder: each argument is a distinct piece of
// per-widget context; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_event_editors(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    events: &std::collections::BTreeMap<String, EventAction>,
    widget: &Widget,
    enclosing_repeater: Option<&RepeaterBinding>,
    proj: &Project,
    screen_names: &[String],
    active_screen_idx: usize,
    theme: &dyn lumina_ui::theme::Theme,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let is_adaptive = proj.is_adaptive();
    let default_transition = proj.default_transition;
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();
    let avail = available_events(widget);

    // Default navigation target when switching an event to NavigateTo:
    // prefer the first screen other than the active one, else screen 0.
    let default_target_screen = screen_names
        .iter()
        .enumerate()
        .find(|&(i, _)| i != active_screen_idx)
        .or_else(|| screen_names.first().map(|s| (0, s)))
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| "Main".to_string());

    // Default overlay target when switching an event to PresentOverlay:
    // prefer the first overlay screen other than the active one, else any other screen.
    let default_overlay_screen = proj
        .screens
        .iter()
        .enumerate()
        .find(|&(i, s)| i != active_screen_idx && s.is_overlay())
        .or_else(|| {
            proj.screens
                .iter()
                .enumerate()
                .find(|(_, s)| s.is_overlay())
        })
        .map(|(_, s)| s.name.clone())
        .unwrap_or_else(|| default_target_screen.clone());

    // Show interactive editors for existing event bindings
    for (event_name, action) in events {
        let mut card_children: Vec<View> = Vec::new();

        // Card header: event name + remove button
        let header_row = hstack(vec![
            label(event_name)
                .typography(small)
                .color(tc.text)
                .weight(FontWeight::Medium)
                .build(),
            spacer().into(),
            close_icon_btn(format!("Remove {event_name}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move |_| {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        node.events.remove(&ev);
                    });
                    EventResult::Consume
                }
            }),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
        card_children.push(header_row);

        // Action kind selector: Handler / Navigate / Back / Present Overlay / Dismiss Overlay / Toggle Light / Dark
        let kind_idx = match action {
            EventAction::Handler { .. } => 0usize,
            EventAction::NavigateTo { .. } => 1,
            EventAction::NavigateBack => 2,
            EventAction::PresentOverlay { .. } => 3,
            EventAction::DismissOverlay => 4,
            EventAction::ToggleColorScheme => 5,
        };
        let kind_sig = cache
            .borrow_mut()
            .enum_signal(&format!("__ev_kind_{event_name}__"), kind_idx);
        let kind_open = cache
            .borrow_mut()
            .bool_signal(&format!("__ev_kind_open_{event_name}__"), false);
        let mut kind_options = vec![
            select_option("Handler").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::Handler { .. })) {
                            node.events.insert(ev, EventAction::handler("Action"));
                        }
                    });
                }
            }),
            select_option("Navigate to Screen").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                let target = default_target_screen.clone();
                move || {
                    let ev = ev.clone();
                    let target = target.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::NavigateTo { .. })) {
                            node.events.insert(ev, EventAction::navigate_to(&target));
                        }
                    });
                }
            }),
            select_option("Navigate Back").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::NavigateBack)) {
                            node.events.insert(ev, EventAction::navigate_back());
                        }
                    });
                }
            }),
            select_option("Present Overlay").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                let target = default_overlay_screen.clone();
                move || {
                    let ev = ev.clone();
                    let target = target.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(
                            node.events.get(&ev),
                            Some(EventAction::PresentOverlay { .. })
                        ) {
                            node.events
                                .insert(ev, EventAction::present_overlay(&target));
                        }
                    });
                }
            }),
            select_option("Dismiss Overlay").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::DismissOverlay)) {
                            node.events.insert(ev, EventAction::dismiss_overlay());
                        }
                    });
                }
            }),
        ];
        if is_adaptive || matches!(action, EventAction::ToggleColorScheme) {
            kind_options.push(select_option("Toggle Light / Dark").on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let ev = event_name.clone();
                move || {
                    let ev = ev.clone();
                    doc.update_node(&id, move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::ToggleColorScheme)) {
                            node.events.insert(ev, EventAction::toggle_color_scheme());
                        }
                    });
                }
            }));
        }
        card_children.push(
            select_items(&kind_options, &kind_sig, &kind_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );

        // Kind-specific controls
        match action {
            EventAction::Handler { name, item_args } => {
                let handler_state = cache
                    .borrow_mut()
                    .text_state(&format!("__ev_handler_{event_name}__"), name);
                card_children.push(
                    text_input(&handler_state)
                        .placeholder("handler_name")
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            let ev = event_name.clone();
                            move |new_text: &str| {
                                let ev = ev.clone();
                                let text = new_text.to_string();
                                doc.update_node(&id, move |node| {
                                    let existing_args = match node.events.get(&ev) {
                                        Some(EventAction::Handler { item_args, .. }) => {
                                            item_args.clone()
                                        }
                                        _ => Vec::new(),
                                    };
                                    node.events.insert(
                                        ev,
                                        EventAction::handler_with_args(&text, existing_args),
                                    );
                                });
                            }
                        })
                        .build(),
                );

                // Item-identity arguments when inside a repeater template (§1.13)
                if enclosing_repeater.is_some() || !item_args.is_empty() {
                    let item_var = enclosing_repeater
                        .map(|r| r.item_var.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("item");
                    let args_joined = item_args.join(", ");
                    let args_state = cache
                        .borrow_mut()
                        .text_state(&format!("__ev_item_args_{event_name}__"), &args_joined);
                    card_children.push(
                        label("Include from item")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                    card_children.push(
                        text_input(&args_state)
                            .placeholder(format!("{item_var}.id"))
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                let ev = event_name.clone();
                                move |new_text: &str| {
                                    let ev = ev.clone();
                                    let parsed: Vec<String> = new_text
                                        .split(',')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    doc.update_node(&id, move |node| {
                                        if let Some(EventAction::Handler { item_args, .. }) =
                                            node.events.get_mut(&ev)
                                        {
                                            *item_args = parsed.clone();
                                        }
                                    });
                                }
                            })
                            .build(),
                    );
                    if let Some(rep) = enclosing_repeater {
                        let fields = rep.sample_field_names();
                        if !fields.is_empty() {
                            let chips: Vec<View> = fields
                                .into_iter()
                                .take(5)
                                .map(|field| {
                                    let expr = format!("{item_var}.{field}");
                                    let already = item_args.iter().any(|a| a.trim() == expr);
                                    let doc_c = doc.clone();
                                    let id_c = node_id.to_string();
                                    let ev_c = event_name.clone();
                                    let expr_c = expr.clone();
                                    let (pill_bg, pill_fg) =
                                        crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
                                    View::new()
                                        .style(
                                            Style::new()
                                                .padding_vh(Space::Px(2.0), Space::Px(6.0))
                                                .background(if already {
                                                    pill_bg
                                                } else {
                                                    tc.surface
                                                })
                                                .border(
                                                    1.0,
                                                    if already { pill_fg } else { tc.border },
                                                )
                                                .corner_radius(Radius::Px(4.0))
                                                .cursor(CursorStyle::Pointer),
                                        )
                                        .role(Role::Button)
                                        .label(format!("Toggle item argument {expr}"))
                                        .child(
                                            label(if already {
                                                format!("\u{2713} {field}")
                                            } else {
                                                format!("+ {field}")
                                            })
                                            .typography(small)
                                            .color(if already {
                                                pill_fg
                                            } else {
                                                tc.text_secondary
                                            })
                                            .build(),
                                        )
                                        .on_click(move || {
                                            let ev_c = ev_c.clone();
                                            let expr_c = expr_c.clone();
                                            doc_c.update_node(&id_c, move |node| {
                                                if let Some(EventAction::Handler {
                                                    item_args,
                                                    ..
                                                }) = node.events.get_mut(&ev_c)
                                                {
                                                    if let Some(pos) = item_args
                                                        .iter()
                                                        .position(|a| a.trim() == expr_c)
                                                    {
                                                        item_args.remove(pos);
                                                    } else {
                                                        item_args.push(expr_c);
                                                    }
                                                }
                                            });
                                        })
                                })
                                .collect();
                            card_children.push(
                                hstack(chips).gap(Space::Xs).build().with_style(|s| {
                                    s.width_percent(100.0).overflow(Overflow::Hidden)
                                }),
                            );
                        }
                    }
                }

                // Cross-cutting reactions keyed to this named event (§1.17–§1.19)
                if !name.trim().is_empty() {
                    card_children.push(divider().build());
                    card_children.extend(build_event_shortcut_row(
                        inspector,
                        doc,
                        proj,
                        event_name,
                        name,
                        Some(node_id),
                        theme,
                    ));
                    card_children.extend(build_event_toast_section(
                        doc, cache, proj, event_name, name, theme, app_theme,
                    ));
                    card_children.extend(build_event_guard_section(
                        doc, cache, proj, event_name, name, theme, app_theme,
                    ));
                }
            }
            EventAction::NavigateTo {
                screen,
                mode,
                transition,
            } => {
                let current_mode = *mode;
                let current_transition = *transition;
                let screen_idx = screen_names.iter().position(|s| s == screen);
                let screen_sig = {
                    let mut c = cache.borrow_mut();
                    let sig = c
                        .enums
                        .entry(format!("__ev_screen_{event_name}__"))
                        .or_insert_with(|| Signal::new(screen_idx));
                    if sig.get_untracked() != screen_idx {
                        sig.set(screen_idx);
                    }
                    sig.clone()
                };
                let screen_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_screen_open_{event_name}__"), false);
                let screen_options: Vec<SelectOption> = screen_names
                    .iter()
                    .map(|name| {
                        let target_name = name.clone();
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        select_option(name).on_select(move || {
                            let ev = ev.clone();
                            let target = target_name.clone();
                            doc.update_node(&id, move |node| {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        current_mode,
                                        current_transition,
                                    ),
                                );
                            });
                        })
                    })
                    .collect();

                let target_placeholder = if screen_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Target Screen")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&screen_options, &screen_sig, &screen_open)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // History mode selector: Push / Replace / Reset
                let mode_idx = match current_mode {
                    NavMode::Push => 0usize,
                    NavMode::Replace => 1,
                    NavMode::Reset => 2,
                };
                let mode_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_mode_{event_name}__"), mode_idx);
                let mode_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_mode_open_{event_name}__"), false);
                let make_mode_opt = |opt_label: &str, nav_mode: NavMode| -> SelectOption {
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = event_name.clone();
                    let target = screen.clone();
                    select_option(opt_label).on_select(move || {
                        let ev = ev.clone();
                        let target = target.clone();
                        doc.update_node(&id, move |node| {
                            node.events.insert(
                                ev,
                                EventAction::navigate_to_configured(
                                    &target,
                                    nav_mode,
                                    current_transition,
                                ),
                            );
                        });
                    })
                };
                let mode_options = vec![
                    make_mode_opt("Push (keep back)", NavMode::Push),
                    make_mode_opt("Replace (swap)", NavMode::Replace),
                    make_mode_opt("Reset (clear history)", NavMode::Reset),
                ];
                card_children.push(
                    vstack(vec![
                        label("Mode")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&mode_options, &mode_sig, &mode_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Visual transition selector: Project default / Slide / Fade / None
                let tr_idx = match current_transition {
                    None => 0usize,
                    Some(NavTransitionKind::SlidePush) => 1,
                    Some(NavTransitionKind::Fade) => 2,
                    Some(NavTransitionKind::None) => 3,
                };
                let tr_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_transition_{event_name}__"), tr_idx);
                let tr_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_transition_open_{event_name}__"), false);
                let make_tr_opt =
                    |opt_label: String, tr_override: Option<NavTransitionKind>| -> SelectOption {
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let target = screen.clone();
                        select_option(opt_label).on_select(move || {
                            let ev = ev.clone();
                            let target = target.clone();
                            doc.update_node(&id, move |node| {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        current_mode,
                                        tr_override,
                                    ),
                                );
                            });
                        })
                    };
                let tr_options = vec![
                    make_tr_opt(
                        format!("Project default ({})", default_transition.short_label()),
                        None,
                    ),
                    make_tr_opt(
                        NavTransitionKind::SlidePush.label().to_string(),
                        Some(NavTransitionKind::SlidePush),
                    ),
                    make_tr_opt(
                        NavTransitionKind::Fade.label().to_string(),
                        Some(NavTransitionKind::Fade),
                    ),
                    make_tr_opt(
                        NavTransitionKind::None.label().to_string(),
                        Some(NavTransitionKind::None),
                    ),
                ];
                card_children.push(
                    vstack(vec![
                        label("Transition")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&tr_options, &tr_sig, &tr_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Active-route highlighting toggle (§1.1 shared shell nav links)
                let highlight_on = proj
                    .screens
                    .get(doc.active_screen.get_untracked())
                    .and_then(|s| s.root.find_node(node_id))
                    .is_some_and(|n| n.highlight_active_route);
                let id_for_active = node_id.to_string();
                let doc_active = doc.clone();
                card_children.push(
                    widgets::checkbox(highlight_on, "Highlight when active route")
                        .build()
                        .key(format!("inspector-active-route-{event_name}"))
                        .on_click(move || {
                            let nid = id_for_active.clone();
                            doc_active.update_node(&nid, |n| {
                                n.highlight_active_route = !n.highlight_active_route;
                            });
                        }),
                );
            }
            EventAction::NavigateBack => {
                card_children.push(
                    label("Pops the navigation stack (guard-aware via nav.back()).")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            }
            EventAction::PresentOverlay {
                screen,
                presentation,
            } => {
                let current_override = presentation.clone();
                // List overlay screens first, then remaining screens so any screen can be presented.
                let mut ordered_screens: Vec<&Screen> =
                    proj.screens.iter().filter(|s| s.is_overlay()).collect();
                ordered_screens.extend(proj.screens.iter().filter(|s| !s.is_overlay()));

                let target_idx = ordered_screens.iter().position(|s| s.name == *screen);
                let target_sig = {
                    let mut c = cache.borrow_mut();
                    let sig = c
                        .enums
                        .entry(format!("__ev_ov_screen_{event_name}__"))
                        .or_insert_with(|| Signal::new(target_idx));
                    if sig.get_untracked() != target_idx {
                        sig.set(target_idx);
                    }
                    sig.clone()
                };
                let target_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_ov_screen_open_{event_name}__"), false);
                let target_options: Vec<SelectOption> = ordered_screens
                    .iter()
                    .map(|s| {
                        let target_name = s.name.clone();
                        let display = match s.presentation.short_badge() {
                            Some(b) => format!("{} ({b})", s.name),
                            None => s.name.clone(),
                        };
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let ov_pres = current_override.clone();
                        select_option(display).on_select(move || {
                            let ev = ev.clone();
                            let target = target_name.clone();
                            let ov_pres = ov_pres.clone();
                            doc.update_node(&id, move |node| {
                                node.events
                                    .insert(ev, EventAction::present_overlay_as(&target, ov_pres));
                            });
                        })
                    })
                    .collect();

                let target_placeholder = if target_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select overlay screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Overlay Screen")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&target_options, &target_sig, &target_open)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Optional per-action presentation override
                let target_default_label = proj
                    .screen(screen)
                    .map(|s| {
                        if s.is_overlay() {
                            s.presentation.style_label()
                        } else {
                            "Modal"
                        }
                    })
                    .unwrap_or("Modal");
                let pres_idx = match current_override.as_ref() {
                    None | Some(ScreenPresentation::Replace) => 0usize,
                    Some(ScreenPresentation::Modal { .. }) => 1,
                    Some(ScreenPresentation::Sheet { .. }) => 2,
                    Some(ScreenPresentation::Drawer { .. }) => 3,
                    Some(ScreenPresentation::Fullscreen) => 4,
                };
                let pres_sig = cache
                    .borrow_mut()
                    .enum_signal(&format!("__ev_ov_pres_{event_name}__"), pres_idx);
                let pres_open = cache
                    .borrow_mut()
                    .bool_signal(&format!("__ev_ov_pres_open_{event_name}__"), false);
                let make_pres_opt =
                    |opt_label: String, pres: Option<ScreenPresentation>| -> SelectOption {
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let ev = event_name.clone();
                        let target = screen.clone();
                        select_option(opt_label).on_select(move || {
                            let ev = ev.clone();
                            let target = target.clone();
                            let pres = pres.clone();
                            doc.update_node(&id, move |node| {
                                node.events
                                    .insert(ev, EventAction::present_overlay_as(&target, pres));
                            });
                        })
                    };
                let pres_options = vec![
                    make_pres_opt(format!("Screen default ({target_default_label})"), None),
                    make_pres_opt("Modal".to_string(), Some(ScreenPresentation::modal())),
                    make_pres_opt("Sheet".to_string(), Some(ScreenPresentation::sheet())),
                    make_pres_opt(
                        "Drawer".to_string(),
                        Some(ScreenPresentation::drawer(
                            DrawerEdgeKind::Leading,
                            DEFAULT_DRAWER_SIZE,
                        )),
                    ),
                    make_pres_opt(
                        "Fullscreen".to_string(),
                        Some(ScreenPresentation::Fullscreen),
                    ),
                ];
                card_children.push(
                    vstack(vec![
                        label("Presentation")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        select_items(&pres_options, &pres_sig, &pres_open)
                            .theme(theme)
                            .build()
                            .with_style(|s| s.width_percent(100.0)),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );
            }
            EventAction::DismissOverlay => {
                card_children.push(
                    label("Dismisses the topmost presented overlay.")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            }
            EventAction::ToggleColorScheme => {
                if is_adaptive {
                    card_children.push(
                        label("Flips Light / Dark at runtime via toggle_color_scheme().")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                } else {
                    card_children.push(
                        label("Inactive in Single appearance mode — switch Theme to Follow OS.")
                            .typography(small)
                            .color(tc.warning)
                            .build(),
                    );
                }
            }
        }

        let card = View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .gap(Space::Xs)
                    .padding(Space::Px(8.0))
                    .corner_radius(Radius::Px(6.0))
                    .background(tc.surface)
                    .border(1.0, tc.border),
            )
            .children(card_children);
        items.push(card);
    }

    // Show available events that haven't been bound yet
    for &ev_name in avail {
        if events.contains_key(ev_name) {
            continue;
        }
        items.push(
            widgets::button(format!("+ {ev_name}"))
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = ev_name.to_string();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_node(&id, move |node| {
                            node.events
                                .insert(ev.clone(), EventAction::handler("Action"));
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    if items.is_empty() {
        items.push(
            label("No events available")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
        );
    }

    items
}
