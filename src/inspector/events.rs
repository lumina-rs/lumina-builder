//! Widget event binding editors: named handlers, navigation actions, overlay triggers, and inline reactions.

use lumina::{
    AlignItems, CursorStyle, EventResult, FontWeight, Overflow, Role, Style, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, TextTier};
use lumina_ui::widgets::{self, SelectOption, select_items_with_state, select_option, text_input};

use crate::description::{
    DEFAULT_DRAWER_SIZE, DrawerEdgeKind, EventAction, NavMode, NavTransitionKind, Project,
    RepeaterBinding, Screen, ScreenPresentation, Widget,
};

use super::helpers::close_icon_btn;
use super::reactions::{
    build_event_guard_section, build_event_shortcut_row, build_event_toast_section,
};
use super::{InspectorState, NodeEditorCtx};

// =============================================================================
// Event Editors
// =============================================================================

/// Available event names per widget type (including exposed events on `ComponentInstance`).
pub(super) fn available_events_for_project(widget: &Widget, proj: &Project) -> Vec<String> {
    if let Widget::ComponentInstance { component_id, .. } = widget {
        return proj
            .component_by_id(component_id)
            .map(|c| c.all_exposed_event_names())
            .unwrap_or_default();
    }
    available_events(widget)
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// Available event names per built-in widget type.
pub(super) fn available_events(widget: &Widget) -> &'static [&'static str] {
    match widget {
        Widget::Button { .. }
        | Widget::Chip { .. }
        | Widget::IconButton { .. }
        | Widget::EmptyState { .. }
        | Widget::ErrorState { .. } => &["on_click"],
        Widget::Checkbox { .. }
        | Widget::Toggle { .. }
        | Widget::RadioGroup { .. }
        | Widget::SegmentedControl { .. } => &["on_change"],
        Widget::Select { .. } => &["on_change"],
        Widget::Combobox { .. } => &["on_change", "on_query_change"],
        // Only the single-line field has a submit: a text area's Return inserts
        // a newline, and a number input commits through `on_change`.
        Widget::TextInput { .. } => &["on_submit", "on_change"],
        Widget::TextArea { .. } | Widget::NumberInput { .. } | Widget::DatePicker { .. } => {
            &["on_change"]
        }
        Widget::Calendar {
            range_mode: true, ..
        } => &["on_range_change", "on_change"],
        Widget::Calendar {
            range_mode: false, ..
        } => &["on_change"],
        Widget::Tabs { .. } => &["on_change"],
        Widget::Slider { .. } => &["on_change"],
        Widget::Breadcrumb { .. } => &["on_navigate"],
        Widget::ListView { .. } | Widget::TreeView { .. } | Widget::Table { .. } => &["on_select"],
        Widget::Menu { .. } => &["on_select"],
        _ => &[],
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_event_editors(
    inspector: &InspectorState,
    ctx: NodeEditorCtx<'_>,
    events: &std::collections::BTreeMap<String, EventAction>,
    widget: &Widget,
    enclosing_repeater: Option<&RepeaterBinding>,
    proj: &Project,
    screen_names: &[String],
    active_screen_idx: usize,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let theme = ctx.theme;
    let is_adaptive = proj.is_adaptive();
    let default_transition = proj.default_transition;
    let tc = theme.colors();
    let mut items = Vec::new();
    let avail = available_events_for_project(widget, proj);
    let in_component = inspector.active_component.get_untracked().is_some();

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

    let handle = ctx.handle();

    // Show interactive editors for existing event bindings
    for (event_name, action) in events {
        let mut card_children: Vec<View> = Vec::new();

        // Card header: event name + remove button
        let header_row = hstack(vec![
            label(event_name)
                .tier(TextTier::Caption)
                .weight(FontWeight::Medium)
                .build(),
            spacer().into(),
            close_icon_btn(format!("Remove {event_name}"), theme).on_click_event(clone!(
                [handle, event_name => ev],
                move |_| {
                    handle.update_node(clone!([ev], move |node| {
                        node.events.remove(&ev);
                    }));
                    EventResult::Consume
                }
            )),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
        card_children.push(header_row);

        // Action kind selector: Handler / Navigate / Back / Present Overlay / Dismiss Overlay / Toggle Light / Dark / Component Event
        let show_toggle_scheme = is_adaptive || matches!(action, EventAction::ToggleColorScheme);
        let show_comp_event = in_component || matches!(action, EventAction::ComponentEvent { .. });
        let kind_idx = match action {
            EventAction::Handler { .. } => 0usize,
            EventAction::NavigateTo { .. } => 1,
            EventAction::NavigateBack => 2,
            EventAction::PresentOverlay { .. } => 3,
            EventAction::DismissOverlay => 4,
            EventAction::ToggleColorScheme => 5,
            EventAction::ComponentEvent { .. } => {
                if show_toggle_scheme {
                    6
                } else {
                    5
                }
            }
        };
        let kind_state = ctx.select_state(&format!("__ev_kind_{event_name}__"), kind_idx);
        let mut kind_options = vec![
            select_option("Handler").on_select(clone!([handle, event_name => ev], move || {
                handle.update_node(clone!([ev], move |node| {
                    if !matches!(node.events.get(&ev), Some(EventAction::Handler { .. })) {
                        node.events.insert(ev, EventAction::handler("Action"));
                    }
                }));
            })),
            select_option("Navigate to Screen").on_select(clone!(
                [handle, event_name => ev, default_target_screen => target],
                move || {
                    handle.update_node(clone!([ev, target], move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::NavigateTo { .. })) {
                            node.events.insert(ev, EventAction::navigate_to(&target));
                        }
                    }));
                }
            )),
            select_option("Navigate Back").on_select(clone!([handle, event_name => ev], move || {
                handle.update_node(clone!([ev], move |node| {
                    if !matches!(node.events.get(&ev), Some(EventAction::NavigateBack)) {
                        node.events.insert(ev, EventAction::navigate_back());
                    }
                }));
            })),
            select_option("Present Overlay").on_select(clone!(
                [handle, event_name => ev, default_overlay_screen => target],
                move || {
                    handle.update_node(clone!([ev, target], move |node| {
                        if !matches!(
                            node.events.get(&ev),
                            Some(EventAction::PresentOverlay { .. })
                        ) {
                            node.events
                                .insert(ev, EventAction::present_overlay(&target));
                        }
                    }));
                }
            )),
            select_option("Dismiss Overlay").on_select(clone!(
                [handle, event_name => ev],
                move || {
                    handle.update_node(clone!([ev], move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::DismissOverlay)) {
                            node.events.insert(ev, EventAction::dismiss_overlay());
                        }
                    }));
                }
            )),
        ];
        if show_toggle_scheme {
            kind_options.push(select_option("Toggle Light / Dark").on_select(clone!(
                [handle, event_name => ev],
                move || {
                    handle.update_node(clone!([ev], move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::ToggleColorScheme)) {
                            node.events.insert(ev, EventAction::toggle_color_scheme());
                        }
                    }));
                }
            )));
        }
        if show_comp_event {
            let default_comp_ev = inspector
                .active_component
                .get_untracked()
                .and_then(|cid| proj.component_by_id(&cid))
                .and_then(|c| c.events.first())
                .map(|e| e.name.clone())
                .unwrap_or_else(|| event_name.clone());
            kind_options.push(select_option("Component Event").on_select(clone!(
                [handle, event_name => ev, default_comp_ev],
                move || {
                    handle.update_node(clone!([ev, default_comp_ev => target], move |node| {
                        if !matches!(node.events.get(&ev), Some(EventAction::ComponentEvent { .. }))
                        {
                            node.events
                                .insert(ev, EventAction::component_event(&target));
                        }
                    }));
                }
            )));
        }
        card_children.push(
            select_items_with_state(&kind_options, &kind_state)
                .theme(theme)
                .build()
                .fill_width(),
        );

        // Kind-specific controls
        match action {
            EventAction::Handler { name, item_args } => {
                let handler_state = ctx.text_state(&format!("__ev_handler_{event_name}__"), name);
                card_children.push(
                    text_input(&handler_state)
                        .placeholder("handler_name")
                        .on_change(clone!([handle, event_name => ev], move |new_text: &str| {
                            let text = new_text.to_string();
                            handle.update_node(clone!([ev], move |node| {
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
                            }));
                        }))
                        .build(),
                );

                // Item-identity arguments when inside a repeater template (§1.13)
                if enclosing_repeater.is_some() || !item_args.is_empty() {
                    let item_var = enclosing_repeater
                        .map(|r| r.item_var.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("item");
                    let args_joined = item_args.join(", ");
                    let args_state =
                        ctx.text_state(&format!("__ev_item_args_{event_name}__"), &args_joined);
                    card_children.push(label("Include from item").caption().build());
                    card_children.push(
                        text_input(&args_state)
                            .placeholder(format!("{item_var}.id"))
                            .on_change(clone!(
                                [handle, event_name => ev],
                                move |new_text: &str| {
                                    let parsed: Vec<String> = new_text
                                        .split(',')
                                        .map(|s| s.trim().to_string())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    handle.update_node(clone!([ev], move |node| {
                                        if let Some(EventAction::Handler { item_args, .. }) =
                                            node.events.get_mut(&ev)
                                        {
                                            *item_args = parsed;
                                        }
                                    }));
                                }
                            ))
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
                                            hstack(vec![
                                                widgets::icon(if already {
                                                    lumina_ui::WidgetIcons::builtin().checkmark
                                                } else {
                                                    lumina_ui::WidgetIcons::builtin().plus
                                                })
                                                .size(11.0)
                                                .color(if already {
                                                    pill_fg
                                                } else {
                                                    tc.text_secondary
                                                })
                                                .build(),
                                                label(field)
                                                    .caption()
                                                    .color(if already {
                                                        pill_fg
                                                    } else {
                                                        tc.text_secondary
                                                    })
                                                    .build(),
                                            ])
                                            .gap(Space::Px(3.0))
                                            .align(AlignItems::Center)
                                            .build(),
                                        )
                                        .on_click(clone!(
                                            [handle, event_name => ev_c],
                                            move || {
                                                handle.update_node(clone!(
                                                    [ev_c, expr => expr_c],
                                                    move |node| {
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
                                                    }
                                                ));
                                            }
                                        ))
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
                        ctx.doc,
                        proj,
                        event_name,
                        name,
                        Some(ctx.node_id),
                        theme,
                    ));
                    card_children.extend(build_event_toast_section(
                        ctx.doc, ctx.cache, proj, event_name, name, theme, app_theme,
                    ));
                    card_children.extend(build_event_guard_section(
                        ctx.doc, ctx.cache, proj, event_name, name, theme, app_theme,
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
                let screen_state =
                    ctx.opt_select_state(&format!("__ev_screen_{event_name}__"), screen_idx);
                let screen_options: Vec<SelectOption> = screen_names
                    .iter()
                    .map(|name| {
                        select_option(name).on_select(clone!(
                            [handle, event_name => ev, name => target_name],
                            move || {
                                handle.update_node(clone!(
                                    [ev, target_name => target],
                                    move |node| {
                                        node.events.insert(
                                            ev,
                                            EventAction::navigate_to_configured(
                                                &target,
                                                current_mode,
                                                current_transition,
                                            ),
                                        );
                                    }
                                ));
                            }
                        ))
                    })
                    .collect();

                let target_placeholder = if screen_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Target Screen").caption().build(),
                        select_items_with_state(&screen_options, &screen_state)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .fill_width(),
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
                let mode_state = ctx.select_state(&format!("__ev_mode_{event_name}__"), mode_idx);
                let make_mode_opt = |opt_label: &str, nav_mode: NavMode| -> SelectOption {
                    select_option(opt_label).on_select(clone!(
                        [handle, event_name => ev, screen => target],
                        move || {
                            handle.update_node(clone!([ev, target], move |node| {
                                node.events.insert(
                                    ev,
                                    EventAction::navigate_to_configured(
                                        &target,
                                        nav_mode,
                                        current_transition,
                                    ),
                                );
                            }));
                        }
                    ))
                };
                let mode_options = vec![
                    make_mode_opt("Push (keep back)", NavMode::Push),
                    make_mode_opt("Replace (swap)", NavMode::Replace),
                    make_mode_opt("Reset (clear history)", NavMode::Reset),
                ];
                card_children.push(
                    vstack(vec![
                        label("Mode").caption().build(),
                        select_items_with_state(&mode_options, &mode_state)
                            .theme(theme)
                            .build()
                            .fill_width(),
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
                let tr_state = ctx.select_state(&format!("__ev_transition_{event_name}__"), tr_idx);
                let make_tr_opt =
                    |opt_label: String, tr_override: Option<NavTransitionKind>| -> SelectOption {
                        select_option(opt_label).on_select(clone!(
                            [handle, event_name => ev, screen => target],
                            move || {
                                handle.update_node(clone!([ev, target], move |node| {
                                    node.events.insert(
                                        ev,
                                        EventAction::navigate_to_configured(
                                            &target,
                                            current_mode,
                                            tr_override,
                                        ),
                                    );
                                }));
                            }
                        ))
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
                        label("Transition").caption().build(),
                        select_items_with_state(&tr_options, &tr_state)
                            .theme(theme)
                            .build()
                            .fill_width(),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );

                // Active-route highlighting toggle (§1.1 shared shell nav links)
                let highlight_on = proj
                    .screens
                    .get(ctx.doc.active_screen.get_untracked())
                    .and_then(|s| s.root.find_node(ctx.node_id))
                    .is_some_and(|n| n.highlight_active_route);
                card_children.push(
                    widgets::checkbox(highlight_on, "Highlight when active route")
                        .build()
                        .key(format!("inspector-active-route-{event_name}"))
                        .on_click(clone!([handle], move || {
                            handle.update_node(|n| {
                                n.highlight_active_route = !n.highlight_active_route;
                            });
                        })),
                );
            }
            EventAction::NavigateBack => {
                card_children.push(
                    label("Returns to the previous screen in the navigation stack.")
                        .caption()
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
                let target_state =
                    ctx.opt_select_state(&format!("__ev_ov_screen_{event_name}__"), target_idx);
                let target_options: Vec<SelectOption> = ordered_screens
                    .iter()
                    .map(|s| {
                        let display = match s.presentation.short_badge() {
                            Some(b) => format!("{} ({b})", s.name),
                            None => s.name.clone(),
                        };
                        select_option(display).on_select(clone!(
                            [handle, event_name => ev, s.name => target_name, current_override => ov_pres],
                            move || {
                                handle.update_node(clone!(
                                    [ev, target_name => target, ov_pres],
                                    move |node| {
                                        node.events.insert(
                                            ev,
                                            EventAction::present_overlay_as(&target, ov_pres),
                                        );
                                    }
                                ));
                            }
                        ))
                    })
                    .collect();

                let target_placeholder = if target_idx.is_none() {
                    format!("Missing: {screen}")
                } else {
                    "Select overlay screen".to_string()
                };
                card_children.push(
                    vstack(vec![
                        label("Overlay Screen").caption().build(),
                        select_items_with_state(&target_options, &target_state)
                            .placeholder(target_placeholder)
                            .theme(theme)
                            .build()
                            .fill_width(),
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
                    None
                    | Some(ScreenPresentation::Replace)
                    | Some(ScreenPresentation::Window { .. }) => 0usize,
                    Some(ScreenPresentation::Modal { .. }) => 1,
                    Some(ScreenPresentation::Sheet { .. }) => 2,
                    Some(ScreenPresentation::Drawer { .. }) => 3,
                    Some(ScreenPresentation::Fullscreen) => 4,
                };
                let pres_state =
                    ctx.select_state(&format!("__ev_ov_pres_{event_name}__"), pres_idx);
                let make_pres_opt =
                    |opt_label: String, pres: Option<ScreenPresentation>| -> SelectOption {
                        select_option(opt_label).on_select(clone!(
                            [handle, event_name => ev, screen => target],
                            move || {
                                handle.update_node(clone!([ev, target, pres], move |node| {
                                    node.events
                                        .insert(ev, EventAction::present_overlay_as(&target, pres));
                                }));
                            }
                        ))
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
                        label("Presentation").caption().build(),
                        select_items_with_state(&pres_options, &pres_state)
                            .theme(theme)
                            .build()
                            .fill_width(),
                    ])
                    .gap(Space::Px(2.0))
                    .build(),
                );
            }
            EventAction::DismissOverlay => {
                card_children.push(
                    label("Dismisses the topmost presented overlay.")
                        .caption()
                        .build(),
                );
            }
            EventAction::ToggleColorScheme => {
                if is_adaptive {
                    card_children.push(
                        label("Switches between Light and Dark appearance at runtime.")
                            .caption()
                            .build(),
                    );
                } else {
                    card_children.push(
                        label("Inactive in Single appearance mode — switch Theme to Follow OS.")
                            .caption()
                            .color(tc.warning)
                            .build(),
                    );
                }
            }
            EventAction::ComponentEvent { name } => {
                let ev_name_state = ctx.text_state(&format!("__ev_comp_{event_name}__"), name);
                card_children.push(
                    text_input(&ev_name_state)
                        .placeholder("on_action")
                        .on_change(clone!([handle, event_name => ev], move |new_text: &str| {
                            let text = new_text.to_string();
                            handle.update_node(clone!([ev], move |node| {
                                node.events
                                    .insert(ev, EventAction::component_event(&text));
                            }));
                        }))
                        .build(),
                );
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
    for ev_name in &avail {
        if events.contains_key(ev_name.as_str()) {
            continue;
        }
        let ev_owned = ev_name.clone();
        items.push(
            lumina_ui::overlay::Tooltip::new(format!("Bind an action to {ev_name}"))
                .trigger(
                    widgets::button(ev_name)
                        .icon(lumina_ui::WidgetIcons::builtin().plus)
                        .variant(widgets::ButtonVariant::Ghost)
                        .build()
                        .on_click_event(clone!([handle, ev_owned], move |_| {
                            handle.update_node(clone!([ev_owned], move |node| {
                                node.events.insert(ev_owned, EventAction::handler("Action"));
                            }));
                            EventResult::Consume
                        })),
                )
                .build(),
        );
    }

    if items.is_empty() {
        items.push(label("No events available").body().secondary().build());
    }

    items
}
