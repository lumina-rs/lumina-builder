//! Inspector editors for reusable [`ComponentDef`] masters and [`Widget::ComponentInstance`] nodes.

use std::collections::BTreeMap;

use lumina::{AlignItems, Color, CursorStyle, FontWeight, Role, Style, View, clone};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, StyledText, TextTier, Theme};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, SelectOption, button, checkbox, number_input,
    select_items_with_state, select_option, text_input,
};
use lumina_ui::{Radius, StateStore};

use crate::description::{
    ColorValue, ComponentDef, ComponentEventDef, ComponentId, ComponentPropDef, ComponentPropKind,
    ComponentPropValue, Project, RepeaterBinding, Widget, WidgetNode, format_prop_binding,
    parse_prop_binding, sanitize_component_ident, validate_component_ident,
};
use crate::validation::{NUMBER, SCREEN_SIZE};

use super::{DocRef, InspectorState, NodeEditorCtx, section_disclosure};

// =============================================================================
// Component Definition Inspector (when editing a master with no selection)
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(super) fn build_component_def_inspector(
    insp: &InspectorState,
    edits: &DocRef,
    cache: &StateStore,
    comp: &ComponentDef,
    proj: &Project,
    theme: &dyn Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let accent = crate::widget_render::COMPONENT_ACCENT;
    let comp_id = comp.id.clone();
    let inst_count = proj.component_instance_count(&comp_id);
    let mut items: Vec<View> = Vec::new();

    // Header card: Component identity + instance count + Return button
    let count_str = if inst_count == 1 {
        "1 instance".to_string()
    } else {
        format!("{inst_count} instances")
    };
    let (pill_bg, pill_fg) = crate::theme::accent_pill(accent, tc.surface, 0.14);
    let mut header_row = vec![
        widgets::icon(crate::icons::COMPONENT_ICON)
            .size(14.0)
            .color(accent)
            .build(),
        label("Component Master")
            .typography(theme.text_style(TextTier::Subheading))
            .weight(FontWeight::Bold)
            .color(tc.text)
            .build(),
        spacer().into(),
        View::new()
            .style(
                Style::new()
                    .padding_vh(Space::Px(2.0), Space::Px(6.0))
                    .background(pill_bg)
                    .corner_radius(Radius::Full),
            )
            .child(label(&count_str).caption().color(pill_fg).build()),
    ];
    let _ = &mut header_row;
    items.push(
        hstack(header_row)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .fill_width(),
    );

    if let Some(ref on_exit) = insp.on_exit_component {
        items.push(
            button("Back to Screen")
                .icon(lumina_ui::WidgetIcons::builtin().arrow_left)
                .variant(UiButtonVariant::Secondary)
                .theme(theme)
                .build()
                .fill_width()
                .on_click(clone!([on_exit => cb], move || cb())),
        );
    }

    // Name & Description
    let name_state = cache.text("__comp_name__", &comp.name);
    items.push(
        vstack(vec![
            label("Name").caption().color(tc.text_secondary).build(),
            text_input(&name_state)
                .placeholder("Component Name")
                .on_change(clone!([edits, comp_id], move |new_val: &str| {
                    let trimmed = new_val.trim().to_string();
                    if trimmed.is_empty() {
                        return;
                    }
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id) {
                            c.name = trimmed;
                        }
                    }));
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(3.0))
        .build()
        .fill_width(),
    );

    let desc_state = cache.text("__comp_desc__", &comp.description);
    items.push(
        vstack(vec![
            label("Description")
                .caption()
                .color(tc.text_secondary)
                .build(),
            text_input(&desc_state)
                .placeholder("Short description (shown in Palette & Rust docs)")
                .on_change(clone!([edits, comp_id], move |new_val: &str| {
                    let val = new_val.to_string();
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id) {
                            c.description = val;
                        }
                    }));
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(3.0))
        .build()
        .fill_width(),
    );

    // Artboard Preview Size
    let w_st = cache.number("__comp_w__", comp.width);
    let h_st = cache.number("__comp_h__", comp.height);
    let w_input = number_input(&w_st)
        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
        .step(10.0)
        .precision(0)
        .theme(theme)
        .on_change(clone!([edits, comp_id], move |val| {
            edits.update_project(clone!([comp_id], move |proj| {
                if let Some(c) = proj.component_by_id_mut(&comp_id) {
                    c.width = val.clamp(SCREEN_SIZE.min, SCREEN_SIZE.max);
                }
            }));
        }))
        .build();
    let h_input = number_input(&h_st)
        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
        .step(10.0)
        .precision(0)
        .theme(theme)
        .on_change(clone!([edits, comp_id], move |val| {
            edits.update_project(clone!([comp_id], move |proj| {
                if let Some(c) = proj.component_by_id_mut(&comp_id) {
                    c.height = val.clamp(SCREEN_SIZE.min, SCREEN_SIZE.max);
                }
            }));
        }))
        .build();
    items.push(
        hstack(vec![
            vstack(vec![
                label("Preview W")
                    .caption()
                    .color(tc.text_secondary)
                    .build(),
                w_input.fill_width(),
            ])
            .gap(Space::Px(2.0))
            .build()
            .flex_fill(),
            vstack(vec![
                label("Preview H")
                    .caption()
                    .color(tc.text_secondary)
                    .build(),
                h_input.fill_width(),
            ])
            .gap(Space::Px(2.0))
            .build()
            .flex_fill(),
        ])
        .gap(Space::Sm)
        .build()
        .fill_width(),
    );

    items.push(divider().build());

    // Exposed Props section
    let mut prop_rows: Vec<View> = Vec::new();
    if comp.props.is_empty() {
        prop_rows.push(
            label("No props declared yet. Add one below or click the link icon on any widget property inside this component.")
                .caption()
                .color(tc.text_secondary)
                .wrap()
                .build(),
        );
    } else {
        for (pi, prop) in comp.props.iter().enumerate() {
            prop_rows.push(build_prop_def_card(edits, cache, &comp_id, pi, prop, theme));
        }
    }

    // Inline Add Prop form
    let new_prop_name = cache.text("__new_comp_prop_name__", "");
    let new_prop_kind = cache.select("__new_comp_prop_kind__", Some(0));
    let kind_opts: Vec<SelectOption> = ComponentPropKind::TYPE_LABELS
        .iter()
        .enumerate()
        .map(|(i, lbl)| {
            select_option(*lbl).on_select(clone!([new_prop_kind], move || {
                new_prop_kind.sync(Some(i));
            }))
        })
        .collect();
    let add_prop_btn = button("Add Prop")
        .icon(lumina_ui::WidgetIcons::builtin().plus)
        .variant(UiButtonVariant::Secondary)
        .theme(theme)
        .build()
        .on_click(clone!(
            [edits, comp_id, new_prop_name, new_prop_kind],
            move || {
                let raw = new_prop_name.get();
                let sanitized = sanitize_component_ident(&raw, "prop");
                let kind_idx = new_prop_kind.selected_signal().get_untracked().unwrap_or(0);
                let kind = ComponentPropKind::default_for_type_index(kind_idx);
                let ok = edits.update_project_checked(clone!([comp_id, sanitized], move |proj| {
                    if let Some(c) = proj.component_by_id_mut(&comp_id) {
                        let mut final_name = sanitized.clone();
                        let mut n = 2_usize;
                        while c.props.iter().any(|p| p.name == final_name) {
                            final_name = format!("{sanitized}_{n}");
                            n += 1;
                        }
                        c.props.push(ComponentPropDef {
                            name: final_name,
                            kind,
                        });
                    }
                }));
                if ok {
                    new_prop_name.set("");
                }
            }
        ));
    prop_rows.push(
        vstack(vec![
            hstack(vec![
                text_input(&new_prop_name)
                    .placeholder("prop_name")
                    .build()
                    .flex_fill(),
                select_items_with_state(&kind_opts, &new_prop_kind)
                    .theme(theme)
                    .build()
                    .with_style(|s| s.width(86.0).flex_shrink(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width(),
            add_prop_btn.fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );

    let props_title = if comp.props.is_empty() {
        "Props".to_string()
    } else {
        format!("Props ({})", comp.props.len())
    };
    items.push(section_disclosure(
        &props_title,
        &insp.sec_component_props,
        prop_rows,
        theme,
    ));

    // Exposed Events section
    let mut ev_rows: Vec<View> = Vec::new();
    if comp.events.is_empty() {
        ev_rows.push(
            label("Expose callbacks that instances can wire to handlers or navigation.")
                .caption()
                .color(tc.text_secondary)
                .wrap()
                .build(),
        );
    } else {
        for (ei, ev) in comp.events.iter().enumerate() {
            let ev_name = ev.name.clone();
            ev_rows.push(
                hstack(vec![
                    widgets::icon(crate::icons::COMPONENT_ICON)
                        .size(12.0)
                        .color(accent)
                        .build()
                        .no_shrink(),
                    label(&ev_name).body().color(tc.text).build().flex_fill(),
                    super::helpers::close_icon_btn(format!("Remove event {ev_name}"), theme)
                        .no_shrink()
                        .on_click(clone!([edits, comp_id], move || {
                            edits.update_project(clone!([comp_id], move |proj| {
                                if let Some(c) = proj.component_by_id_mut(&comp_id)
                                    && ei < c.events.len()
                                {
                                    c.events.remove(ei);
                                }
                            }));
                        })),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .fill_width(),
            );
        }
    }
    let new_ev_name = cache.text("__new_comp_ev_name__", "");
    let add_ev_btn = button("Add Event")
        .icon(lumina_ui::WidgetIcons::builtin().plus)
        .variant(UiButtonVariant::Secondary)
        .theme(theme)
        .build()
        .on_click(clone!([edits, comp_id, new_ev_name], move || {
            let raw = new_ev_name.get();
            let sanitized = sanitize_component_ident(&raw, "on_action");
            if validate_component_ident(&sanitized).is_err() {
                return;
            }
            let ok = edits.update_project_checked(clone!([comp_id, sanitized], move |proj| {
                if let Some(c) = proj.component_by_id_mut(&comp_id) {
                    let mut final_name = sanitized.clone();
                    let mut n = 2_usize;
                    while c.events.iter().any(|e| e.name == final_name) {
                        final_name = format!("{sanitized}_{n}");
                        n += 1;
                    }
                    c.events.push(ComponentEventDef::new(final_name));
                }
            }));
            if ok {
                new_ev_name.set("");
            }
        }));
    ev_rows.push(
        hstack(vec![
            text_input(&new_ev_name)
                .placeholder("on_action")
                .build()
                .flex_fill(),
            add_ev_btn.no_shrink(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );

    let events_title = if comp.events.is_empty() {
        "Exposed Events".to_string()
    } else {
        format!("Exposed Events ({})", comp.events.len())
    };
    items.push(section_disclosure(
        &events_title,
        &insp.sec_component_events,
        ev_rows,
        theme,
    ));

    // Slot status hint
    let slot_note = if comp.has_slot() {
        "Contains a ComponentSlot — instances accept child widgets."
    } else {
        "Drop a ComponentSlot from Layout to let instances accept child widgets."
    };
    items.push(
        label(slot_note)
            .caption()
            .color(tc.text_secondary)
            .wrap()
            .build(),
    );

    items
}

fn build_prop_def_card(
    edits: &DocRef,
    cache: &StateStore,
    comp_id: &ComponentId,
    pi: usize,
    prop: &ComponentPropDef,
    theme: &dyn Theme,
) -> View {
    let tc = theme.colors();
    let prop_name = prop.name.clone();
    let header = hstack(vec![
        label(&prop.name)
            .body()
            .weight(FontWeight::SemiBold)
            .color(tc.text)
            .build()
            .flex_fill(),
        label(prop.kind.type_label())
            .caption()
            .color(tc.text_secondary)
            .build()
            .no_shrink(),
        super::helpers::close_icon_btn(format!("Remove prop {prop_name}"), theme)
            .no_shrink()
            .on_click(clone!([edits, comp_id], move || {
                edits.update_project(clone!([comp_id], move |proj| {
                    if let Some(c) = proj.component_by_id_mut(&comp_id)
                        && pi < c.props.len()
                    {
                        c.props.remove(pi);
                    }
                }));
            })),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .fill_width();

    let default_editor: View = match &prop.kind {
        ComponentPropKind::String { default }
        | ComponentPropKind::Icon { default }
        | ComponentPropKind::Image { default } => {
            let st = cache.text(&format!("__cprop_def_{prop_name}__"), default);
            text_input(&st)
                .placeholder("Default value")
                .on_change(clone!([edits, comp_id], move |v: &str| {
                    let s = v.to_string();
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id)
                            && let Some(p) = c.props.get_mut(pi)
                        {
                            match &mut p.kind {
                                ComponentPropKind::String { default }
                                | ComponentPropKind::Icon { default }
                                | ComponentPropKind::Image { default } => *default = s,
                                _ => {}
                            }
                        }
                    }));
                }))
                .build()
                .fill_width()
        }
        ComponentPropKind::Bool { default } => {
            let cur = *default;
            let next = !cur;
            checkbox(cur, "Default enabled")
                .theme(theme)
                .build()
                .on_click(clone!([edits, comp_id], move || {
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id)
                            && let Some(p) = c.props.get_mut(pi)
                            && let ComponentPropKind::Bool { default } = &mut p.kind
                        {
                            *default = next;
                        }
                    }));
                }))
        }
        ComponentPropKind::F32 {
            default,
            min,
            max,
            step,
        } => {
            let st = cache.number(&format!("__cprop_def_{prop_name}__"), *default);
            number_input(&st)
                .range(min.unwrap_or(NUMBER.min), max.unwrap_or(NUMBER.max))
                .step(step.unwrap_or(1.0))
                .theme(theme)
                .on_change(clone!([edits, comp_id], move |val| {
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id)
                            && let Some(p) = c.props.get_mut(pi)
                            && let ComponentPropKind::F32 { default, .. } = &mut p.kind
                        {
                            *default = val;
                        }
                    }));
                }))
                .build()
                .fill_width()
        }
        ComponentPropKind::Color { default } => {
            let st = cache.text(&format!("__cprop_def_{prop_name}__"), &default.0);
            text_input(&st)
                .placeholder("#RRGGBB or token")
                .on_change(clone!([edits, comp_id], move |v: &str| {
                    let s = v.trim().to_string();
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id)
                            && let Some(p) = c.props.get_mut(pi)
                            && let ComponentPropKind::Color { default } = &mut p.kind
                        {
                            *default = ColorValue(s);
                        }
                    }));
                }))
                .build()
                .fill_width()
        }
        ComponentPropKind::Enum { options, default } => {
            let joined = options.join(", ");
            let opts_st = cache.text(&format!("__cprop_opts_{prop_name}__"), &joined);
            let opts_input = text_input(&opts_st)
                .placeholder("Option 1, Option 2")
                .on_change(clone!([edits, comp_id], move |v: &str| {
                    let parsed: Vec<String> = v
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    if parsed.is_empty() {
                        return;
                    }
                    edits.update_project(clone!([comp_id], move |proj| {
                        if let Some(c) = proj.component_by_id_mut(&comp_id)
                            && let Some(p) = c.props.get_mut(pi)
                            && let ComponentPropKind::Enum { options, default } = &mut p.kind
                        {
                            *options = parsed;
                            if default.as_ref().is_none_or(|d| !options.contains(d)) {
                                *default = options.first().cloned();
                            }
                        }
                    }));
                }))
                .build()
                .fill_width();
            let cur_idx = default
                .as_deref()
                .and_then(|d| options.iter().position(|o| o == d))
                .unwrap_or(0);
            let sel_st = cache.select(&format!("__cprop_def_{prop_name}__"), Some(cur_idx));
            let sel_opts: Vec<SelectOption> = options
                .iter()
                .map(|o| {
                    let chosen = o.clone();
                    select_option(o).on_select(clone!([edits, comp_id], move || {
                        let chosen = chosen.clone();
                        edits.update_project(clone!([comp_id], move |proj| {
                            if let Some(c) = proj.component_by_id_mut(&comp_id)
                                && let Some(p) = c.props.get_mut(pi)
                                && let ComponentPropKind::Enum { default, .. } = &mut p.kind
                            {
                                *default = Some(chosen);
                            }
                        }));
                    }))
                })
                .collect();
            vstack(vec![
                opts_input,
                select_items_with_state(&sel_opts, &sel_st)
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width()
        }
    };

    View::new()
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
        .children(vec![header, default_editor])
}

// =============================================================================
// Component Instance Inspector (when a Widget::ComponentInstance is selected)
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(super) fn build_component_instance_section(
    insp: &InspectorState,
    ctx: NodeEditorCtx<'_>,
    node: &WidgetNode,
    component_id: &ComponentId,
    overrides: &BTreeMap<String, ComponentPropValue>,
    proj: &Project,
    enclosing_repeater: Option<&RepeaterBinding>,
    outer_component_props: &[ComponentPropDef],
) -> Vec<View> {
    let theme = ctx.theme;
    let tc = theme.colors();
    let accent = crate::widget_render::COMPONENT_ACCENT;
    let mut rows: Vec<View> = Vec::new();

    let Some(def) = proj.component_by_id(component_id) else {
        rows.push(
            label(format!(
                "Missing component definition ({}). Detach or delete this instance.",
                component_id.0
            ))
            .caption()
            .color(tc.error)
            .wrap()
            .build(),
        );
        return rows;
    };

    // Component master header + action buttons
    let (pill_bg, pill_fg) = crate::theme::accent_pill(accent, tc.surface, 0.14);
    rows.push(
        hstack(vec![
            widgets::icon(crate::icons::COMPONENT_ICON)
                .size(13.0)
                .color(accent)
                .build(),
            label(&def.name)
                .body()
                .weight(FontWeight::SemiBold)
                .color(pill_fg)
                .truncate()
                .build()
                .flex_fill(),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Xs, Space::Sm)
                .background(pill_bg)
                .corner_radius(Radius::Md)
        }),
    );

    let mut action_btns: Vec<View> = Vec::new();
    if let Some(ref on_edit) = insp.on_edit_component {
        let cid = component_id.clone();
        action_btns.push(
            button("Edit Master")
                .variant(UiButtonVariant::Secondary)
                .theme(theme)
                .build()
                .flex_fill()
                .on_click(clone!([on_edit => cb, cid], move || cb(cid.clone()))),
        );
    }
    if let Some(ref on_detach) = insp.on_detach_instance {
        let nid = node.id.0.clone();
        action_btns.push(
            button("Detach")
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .build()
                .flex_fill()
                .on_click(clone!([on_detach => cb, nid], move || cb(nid.clone()))),
        );
    }
    if !action_btns.is_empty() {
        rows.push(hstack(action_btns).gap(Space::Xs).build().fill_width());
    }

    if !overrides.is_empty() {
        let handle = ctx.handle();
        rows.push(
            button(format!("Reset Overrides ({})", overrides.len()))
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .build()
                .fill_width()
                .on_click(move || {
                    handle.update_node(|n| {
                        if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                            overrides.clear();
                        }
                    });
                }),
        );
    }

    if def.props.is_empty() {
        rows.push(
            label("This component has no exposed props. Open Edit Master to expose properties.")
                .caption()
                .color(tc.text_secondary)
                .wrap()
                .build(),
        );
    } else {
        for prop in &def.props {
            rows.push(build_instance_prop_row(
                ctx,
                node,
                prop,
                overrides.get(&prop.name),
                enclosing_repeater,
                outer_component_props,
            ));
        }
    }

    if def.has_slot() {
        rows.push(
            label(format!(
                "Slot children: {} (drag widgets onto this instance to mount inside slot)",
                node.children.len()
            ))
            .caption()
            .color(tc.text_secondary)
            .wrap()
            .build(),
        );
    }

    rows
}

fn build_instance_prop_row(
    ctx: NodeEditorCtx<'_>,
    node: &WidgetNode,
    prop: &ComponentPropDef,
    override_val: Option<&ComponentPropValue>,
    enclosing_repeater: Option<&RepeaterBinding>,
    outer_component_props: &[ComponentPropDef],
) -> View {
    let theme = ctx.theme;
    let tc = theme.colors();
    let handle = ctx.handle();
    let prop_name = prop.name.clone();
    let is_overridden = override_val.is_some();
    let effective = override_val
        .filter(|v| prop.kind.accepts(v))
        .cloned()
        .unwrap_or_else(|| prop.kind.default_value());

    let bound_expr = node.bindings.get(&prop.name);
    let can_bind = enclosing_repeater.is_some() || !outer_component_props.is_empty();

    // Header row: prop name + override dot + reset + bind toggle
    let mut header_items: Vec<View> = vec![
        label(&prop.name)
            .caption()
            .weight(if is_overridden || bound_expr.is_some() {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .color(if bound_expr.is_some() {
                crate::theme::accent_ink(tc.primary, tc.surface)
            } else if is_overridden {
                crate::theme::accent_ink(crate::widget_render::COMPONENT_ACCENT, tc.surface)
            } else {
                tc.text_secondary
            })
            .build(),
        spacer().into(),
    ];

    if is_overridden && bound_expr.is_none() {
        header_items.push(
            Tooltip::new("Reset to component default")
                .trigger(
                    button("")
                        .icon(lumina_ui::WidgetIcons::builtin().undo)
                        .variant(UiButtonVariant::Ghost)
                        .theme(theme)
                        .build()
                        .label(format!("Reset {prop_name} to default"))
                        .no_shrink()
                        .on_click(clone!([handle, prop_name => key], move || {
                            handle.update_node(clone!([key], move |n| {
                                if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                                    overrides.remove(&key);
                                }
                            }));
                        })),
                )
                .build()
                .no_shrink(),
        );
    }

    if let Some(expr) = bound_expr {
        header_items.push(
            button("Unbind")
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .build()
                .no_shrink()
                .on_click(clone!([handle, prop_name => key], move || {
                    handle.update_node(clone!([key], move |n| {
                        n.bindings.remove(&key);
                    }));
                })),
        );
        let st = ctx.text_state(&format!("__inst_bind_{prop_name}__"), expr);
        let input = text_input(&st)
            .placeholder("item.field or props.name")
            .on_change(clone!([handle, prop_name => key], move |v: &str| {
                let s = v.to_string();
                handle.update_node(clone!([key], move |n| {
                    n.bindings.insert(key, s);
                }));
            }))
            .build()
            .fill_width();
        return vstack(vec![
            hstack(header_items)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .fill_width(),
            input,
        ])
        .gap(Space::Px(3.0))
        .build()
        .fill_width();
    }

    if can_bind {
        let default_expr = if let Some(rep) = enclosing_repeater {
            let var = rep.item_var.trim();
            let var = if var.is_empty() { "item" } else { var };
            format!("{var}.{}", prop.name)
        } else if let Some(first_outer) = outer_component_props.first() {
            format_prop_binding(&first_outer.name)
        } else {
            format_prop_binding(&prop.name)
        };
        header_items.push(
            Tooltip::new("Bind this prop to repeater data or an outer component prop")
                .trigger(
                    button("")
                        .icon(lumina_ui::WidgetIcons::builtin().link)
                        .variant(UiButtonVariant::Ghost)
                        .theme(theme)
                        .build()
                        .label(format!("Bind {prop_name}"))
                        .no_shrink()
                        .on_click(clone!([handle, prop_name => key, default_expr], move || {
                            handle.update_node(clone!([key, default_expr => expr], move |n| {
                                n.bindings.insert(key, expr);
                            }));
                        })),
                )
                .build()
                .no_shrink(),
        );
    }

    let editor: View = match &prop.kind {
        ComponentPropKind::String { .. }
        | ComponentPropKind::Icon { .. }
        | ComponentPropKind::Image { .. }
        | ComponentPropKind::Color { .. } => {
            let cur = effective.as_str().unwrap_or("");
            let st = ctx.text_state(&format!("__inst_prop_{prop_name}__"), cur);
            let placeholder = match &prop.kind {
                ComponentPropKind::Icon { .. } => "Icon name (e.g. star)",
                ComponentPropKind::Image { .. } => "Image asset path",
                ComponentPropKind::Color { .. } => "#RRGGBB or token",
                _ => "Value",
            };
            text_input(&st)
                .placeholder(placeholder)
                .on_change(clone!([handle, prop_name => key], move |v: &str| {
                    let val = ComponentPropValue::String(v.to_string());
                    handle.update_node_coalesced(
                        &format!("inst_prop:{key}"),
                        clone!([key], move |n| {
                            if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                                overrides.insert(key, val);
                            }
                        }),
                    );
                }))
                .build()
                .fill_width()
        }
        ComponentPropKind::Bool { .. } => {
            let cur = effective.as_bool().unwrap_or(false);
            let next = !cur;
            checkbox(cur, &prop.name).theme(theme).build().on_click(
                clone!([handle, prop_name => key], move || {
                    handle.update_node(clone!([key], move |n| {
                        if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                            overrides.insert(key, ComponentPropValue::Bool(next));
                        }
                    }));
                }),
            )
        }
        ComponentPropKind::F32 { min, max, step, .. } => {
            let cur = effective.as_f32().unwrap_or(0.0);
            let st = ctx.number_state(&format!("__inst_prop_{prop_name}__"), cur);
            number_input(&st)
                .range(min.unwrap_or(NUMBER.min), max.unwrap_or(NUMBER.max))
                .step(step.unwrap_or(1.0))
                .theme(theme)
                .on_change(clone!([handle, prop_name => key], move |val| {
                    handle.update_node(clone!([key], move |n| {
                        if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                            overrides.insert(key, ComponentPropValue::F32(val));
                        }
                    }));
                }))
                .build()
                .fill_width()
        }
        ComponentPropKind::Enum { options, .. } => {
            let cur = effective.as_str().unwrap_or("");
            let cur_idx = options.iter().position(|o| o == cur).unwrap_or(0);
            let sel_st = ctx.select_state(&format!("__inst_prop_{prop_name}__"), cur_idx);
            let sel_opts: Vec<SelectOption> = options
                .iter()
                .map(|o| {
                    let chosen = o.clone();
                    select_option(o).on_select(clone!([handle, prop_name => key], move || {
                        let val = ComponentPropValue::String(chosen.clone());
                        handle.update_node(clone!([key], move |n| {
                            if let Widget::ComponentInstance { overrides, .. } = &mut n.widget {
                                overrides.insert(key, val);
                            }
                        }));
                    }))
                })
                .collect();
            select_items_with_state(&sel_opts, &sel_st)
                .theme(theme)
                .build()
                .fill_width()
        }
    };

    vstack(vec![
        hstack(header_items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .fill_width(),
        editor,
    ])
    .gap(Space::Px(3.0))
    .build()
    .fill_width()
}

// =============================================================================
// One-Click "Expose as Prop" Helper (used from Inspector when editing master)
// =============================================================================

/// Infers a typed [`ComponentPropKind`] seeded from `node`'s current value for `prop_key`.
pub(super) fn infer_prop_kind_for_widget_field(
    node: &WidgetNode,
    prop_key: &str,
) -> ComponentPropKind {
    if prop_key == "visible" {
        return ComponentPropKind::Bool {
            default: !node.hidden,
        };
    }
    match prop_key {
        "style.background" => {
            return ComponentPropKind::Color {
                default: node
                    .style
                    .background
                    .clone()
                    .unwrap_or_else(|| ColorValue::token("surface")),
            };
        }
        "style.text_color" => {
            return ComponentPropKind::Color {
                default: node
                    .style
                    .text_color
                    .clone()
                    .unwrap_or_else(|| ColorValue::token("text")),
            };
        }
        "style.border_color" => {
            return ComponentPropKind::Color {
                default: node
                    .style
                    .border_color
                    .as_ref()
                    .and_then(|b| b.first_color().cloned())
                    .unwrap_or_else(|| ColorValue::token("border")),
            };
        }
        "style.opacity" => {
            return ComponentPropKind::F32 {
                default: node.style.opacity.unwrap_or(1.0),
                min: Some(0.0),
                max: Some(1.0),
                step: Some(0.05),
            };
        }
        "style.corner_radius" => {
            return ComponentPropKind::F32 {
                default: node.style.corner_radius.unwrap_or(8.0),
                min: Some(0.0),
                max: None,
                step: Some(1.0),
            };
        }
        _ => {}
    }

    match (&node.widget, prop_key) {
        (Widget::Label { text } | Widget::RichLabel { text }, "text") => {
            ComponentPropKind::String {
                default: text.clone(),
            }
        }
        (Widget::Button { text, .. }, "text") => ComponentPropKind::String {
            default: text.clone(),
        },
        (Widget::Button { icon, .. }, "icon") => ComponentPropKind::Icon {
            default: icon.clone().unwrap_or_default(),
        },
        (Widget::Checkbox { label, .. } | Widget::Toggle { label, .. }, "label") => {
            ComponentPropKind::String {
                default: label.clone(),
            }
        }
        (Widget::Checkbox { checked, .. }, "checked") => {
            ComponentPropKind::Bool { default: *checked }
        }
        (Widget::Toggle { on, .. }, "on") => ComponentPropKind::Bool { default: *on },
        (
            Widget::Slider {
                min,
                max,
                value,
                step,
            },
            "value",
        ) => ComponentPropKind::F32 {
            default: *value,
            min: Some(*min),
            max: Some(*max),
            step: *step,
        },
        (Widget::Slider { min, .. }, "min") => ComponentPropKind::F32 {
            default: *min,
            min: None,
            max: None,
            step: Some(1.0),
        },
        (Widget::Slider { max, .. }, "max") => ComponentPropKind::F32 {
            default: *max,
            min: None,
            max: None,
            step: Some(1.0),
        },
        (Widget::TextInput { value, .. } | Widget::TextArea { value, .. }, "value") => {
            ComponentPropKind::String {
                default: value.clone(),
            }
        }
        (Widget::DatePicker { value, .. } | Widget::Calendar { value, .. }, "value") => {
            ComponentPropKind::String {
                default: value.clone().unwrap_or_default(),
            }
        }
        (
            Widget::TextInput { placeholder, .. }
            | Widget::TextArea { placeholder, .. }
            | Widget::DatePicker { placeholder, .. }
            | Widget::Select { placeholder, .. }
            | Widget::Combobox { placeholder, .. },
            "placeholder",
        ) => ComponentPropKind::String {
            default: placeholder.clone(),
        },
        (
            Widget::NumberInput {
                value,
                min,
                max,
                step,
                ..
            },
            "value",
        ) => ComponentPropKind::F32 {
            default: *value,
            min: *min,
            max: *max,
            step: *step,
        },
        (Widget::ProgressBar { value, .. }, "value") => ComponentPropKind::F32 {
            default: *value,
            min: Some(0.0),
            max: Some(1.0),
            step: Some(0.05),
        },
        (Widget::ProgressBar { label, .. } | Widget::Spinner { label, .. }, "label") => {
            ComponentPropKind::String {
                default: label.clone().unwrap_or_default(),
            }
        }
        (Widget::Badge { text, .. } | Widget::Chip { text, .. }, "text") => {
            ComponentPropKind::String {
                default: text.clone(),
            }
        }
        (Widget::Chip { selected, .. }, "selected") => {
            ComponentPropKind::Bool { default: *selected }
        }
        (Widget::Icon { name, .. }, "name") => ComponentPropKind::Icon {
            default: name.clone(),
        },
        (Widget::Icon { color, .. }, "color") => ComponentPropKind::Color {
            default: color
                .clone()
                .unwrap_or_else(|| ColorValue::token("primary")),
        },
        (
            Widget::Icon { size, .. }
            | Widget::Spinner { size, .. }
            | Widget::IconButton { size, .. },
            "size",
        ) => ComponentPropKind::F32 {
            default: size.unwrap_or(16.0),
            min: Some(8.0),
            max: Some(128.0),
            step: Some(2.0),
        },
        (Widget::IconButton { icon, .. }, "icon") => ComponentPropKind::Icon {
            default: icon.clone(),
        },
        (Widget::IconButton { label, .. }, "label") => ComponentPropKind::String {
            default: label.clone(),
        },
        (Widget::Image { source, .. }, "source") => ComponentPropKind::Image {
            default: source.clone(),
        },
        (Widget::Image { alt, .. }, "alt") => ComponentPropKind::String {
            default: alt.clone(),
        },
        (Widget::Image { playing, .. }, "playing") => ComponentPropKind::Bool { default: *playing },
        (Widget::Divider { color, .. }, "color") => ComponentPropKind::Color {
            default: color.clone().unwrap_or_else(|| ColorValue::token("border")),
        },
        (Widget::Divider { thickness, .. }, "thickness") => ComponentPropKind::F32 {
            default: thickness.unwrap_or(1.0),
            min: Some(0.5),
            max: Some(16.0),
            step: Some(0.5),
        },
        _ => ComponentPropKind::String {
            default: String::new(),
        },
    }
}

/// Builds a compact conditional-visibility binding row shown inside a Component master
/// so any widget can be toggled on/off per instance via a `Bool` component prop.
pub(super) fn build_component_visibility_binding_row(
    ctx: NodeEditorCtx<'_>,
    node: &WidgetNode,
    comp_id: &ComponentId,
    comp_props: &[ComponentPropDef],
) -> View {
    let theme = ctx.theme;
    let tc = theme.colors();
    let handle = ctx.handle();
    let accent = crate::widget_render::COMPONENT_ACCENT;
    let bound_prop = node
        .bindings
        .get("visible")
        .and_then(|expr| parse_prop_binding(expr));

    let bool_props: Vec<&ComponentPropDef> = comp_props
        .iter()
        .filter(|p| matches!(p.kind, ComponentPropKind::Bool { .. }))
        .collect();

    if let Some(prop_name) = bound_prop {
        let (pill_bg, pill_fg) = crate::theme::accent_pill(accent, tc.surface, 0.14);
        return hstack(vec![
            label(format!("Visible when props.{prop_name}"))
                .caption()
                .color(pill_fg)
                .weight(FontWeight::Medium)
                .truncate()
                .build()
                .flex_fill(),
            button("Unbind")
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .build()
                .no_shrink()
                .on_click(move || {
                    handle.update_node(|n| {
                        n.bindings.remove("visible");
                    });
                }),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Xs, Space::Sm)
                .background(pill_bg)
                .corner_radius(Radius::Sm)
        });
    }

    let mut controls: Vec<View> = Vec::new();
    for bp in bool_props.iter().take(3) {
        let pname = bp.name.clone();
        controls.push(
            View::new()
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(6.0))
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Px(4.0))
                        .cursor(CursorStyle::Pointer),
                )
                .role(Role::Button)
                .label(format!("Bind visibility to {pname}"))
                .child(label(&pname).caption().build())
                .on_click(clone!([handle, pname], move || {
                    let expr = format_prop_binding(&pname);
                    handle.update_node(move |n| {
                        n.bindings.insert("visible".to_string(), expr);
                    });
                })),
        );
    }

    let expose_btn = Tooltip::new("Expose a boolean prop to toggle this widget's visibility per instance")
        .trigger(
            button("Visibility Prop")
                .icon(lumina_ui::WidgetIcons::builtin().plus)
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .build()
                .no_shrink()
                .on_click(clone!([ctx.doc => doc, comp_id, node.id.0 => nid], move || {
                    let cid = comp_id.clone();
                    let nid = nid.clone();
                    doc.update_project(move |proj| {
                        let Some(comp) = proj.component_by_id_mut(&cid) else {
                            return;
                        };
                        let base = comp
                            .root
                            .find_node(&nid)
                            .map(|n| format!("show_{}", sanitize_component_ident(n.display_name(), "item")))
                            .unwrap_or_else(|| "show_item".to_string());
                        let mut prop_name = base.clone();
                        let mut i = 2_usize;
                        while comp.props.iter().any(|p| p.name == prop_name) {
                            prop_name = format!("{base}_{i}");
                            i += 1;
                        }
                        let default_vis = comp
                            .root
                            .find_node(&nid)
                            .map(|n| !n.hidden)
                            .unwrap_or(true);
                        comp.props.push(ComponentPropDef::bool(prop_name.clone(), default_vis));
                        if let Some(n) = comp.root.find_node_mut(&nid) {
                            n.bindings
                                .insert("visible".to_string(), format_prop_binding(&prop_name));
                        }
                    });
                })),
        )
        .build()
        .no_shrink();

    let mut row = vec![
        label("Visibility")
            .caption()
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
    ];
    row.extend(controls);
    row.push(expose_btn);
    hstack(row)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .fill_width()
}

/// Ensures `Color` is referenced cleanly if needed by future chips.
#[allow(dead_code)]
fn _accent_color() -> Color {
    crate::widget_render::COMPONENT_ACCENT
}
