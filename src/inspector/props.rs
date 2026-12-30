//! Type-specific widget property editors and repeater data-binding wrappers.

use std::collections::BTreeMap;

use lumina::{
    AlignItems as LuminaAlignItems, Color, CursorStyle, EventResult, FontWeight, Overflow, Role,
    Style, View, clone,
};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{self, ButtonVariant as UiButtonVariant, button, text_input};
use lumina_ui::{Radius, Tooltip};

use crate::description::{
    BadgeVariant, ButtonVariant, ComponentDef, ComponentPropDef, ImageFit, ImageLoopMode,
    ProjectI18n, RepeaterBinding, Widget, format_i18n_binding, format_prop_binding,
    parse_i18n_binding, parse_prop_binding, sanitize_component_ident,
};
use crate::validation::{
    Bounds, FONT_SIZE, NON_NEGATIVE, NUMBER, PRECISION, TABLE_ROWS, TEXT_AREA_ROWS, UNIT,
};

use super::NodeEditorCtx;
use super::helpers::{
    bool_editor, enum_editor, icon_preview_row, integer_editor, item_icons_editor, number_editor,
    number_editor_with_precision, option_index_editor, optional_date_editor,
    optional_number_editor, optional_text_editor, set_indexed_icon, string_list_editor,
    table_columns_editor, text_editor, widget_color_editor,
};

// =============================================================================
// Property Editors per Widget Type
// =============================================================================

/// Enclosing repeater, component master, or i18n context and current node's bound properties.
pub(super) struct BindingCtx<'a> {
    pub(super) repeater: Option<&'a RepeaterBinding>,
    pub(super) component: Option<&'a ComponentDef>,
    pub(super) bindings: &'a BTreeMap<String, String>,
    pub(super) i18n_enabled: bool,
    pub(super) i18n_keys: Vec<String>,
    pub(super) i18n: &'a ProjectI18n,
    pub(super) on_open_i18n_editor: Option<&'a std::rc::Rc<dyn Fn(Option<String>)>>,
}

fn is_localizable_prop(prop_key: &str) -> bool {
    matches!(
        prop_key,
        "text" | "label" | "placeholder" | "title" | "message"
    )
}

fn static_string_for_prop(widget: &Widget, prop_key: &str) -> Option<String> {
    match (widget, prop_key) {
        (Widget::Label { text } | Widget::RichLabel { text }, "text") => Some(text.clone()),
        (Widget::Button { text, .. }, "text") => Some(text.clone()),
        (Widget::Checkbox { label, .. } | Widget::Toggle { label, .. }, "label") => {
            Some(label.clone())
        }
        (
            Widget::TextInput { placeholder, .. }
            | Widget::TextArea { placeholder, .. }
            | Widget::Select { placeholder, .. }
            | Widget::Combobox { placeholder, .. }
            | Widget::DatePicker { placeholder, .. },
            "placeholder",
        ) => Some(placeholder.clone()),
        (Widget::ProgressBar { label, .. } | Widget::Spinner { label, .. }, "label") => {
            label.clone()
        }
        (Widget::Badge { text, .. } | Widget::Chip { text, .. }, "text") => Some(text.clone()),
        (Widget::IconButton { label, .. }, "label") => Some(label.clone()),
        _ => None,
    }
}

/// Wraps a property editor with a bind / expose-as-prop / i18n toggle when the
/// node lives inside a repeater template or a reusable [`ComponentDef`] master,
/// when project Fluent localization is enabled on a localizable string property,
/// or when `prop_key` already has a binding.
///
/// Outside those contexts, returns `static_editor()` untouched.
fn bindable_prop(
    ctx: NodeEditorCtx<'_>,
    prop_key: &str,
    label_text: &str,
    bctx: &BindingCtx<'_>,
    static_editor: impl FnOnce() -> View,
) -> View {
    let bound_expr = bctx.bindings.get(prop_key);
    let show_i18n = bctx.i18n_enabled && is_localizable_prop(prop_key);
    if bctx.repeater.is_none() && bctx.component.is_none() && !show_i18n && bound_expr.is_none() {
        return static_editor();
    }
    let tc = ctx.theme.colors();
    let item_var = bctx
        .repeater
        .map(|r| r.item_var.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("item");

    let handle = ctx.handle();
    let key = prop_key.to_string();
    if let Some(expr) = bound_expr {
        let is_prop_bind = parse_prop_binding(expr).is_some();
        let i18n_msg_id = parse_i18n_binding(expr);
        let is_i18n_bind = i18n_msg_id.is_some();
        let bind_accent = if is_prop_bind {
            crate::widget_render::COMPONENT_ACCENT
        } else if is_i18n_bind {
            tc.secondary
        } else {
            tc.primary
        };
        let state = if let Some(msg_id) = i18n_msg_id {
            ctx.text_state(&format!("__bind_i18n_{prop_key}__"), msg_id)
        } else {
            ctx.text_state(&format!("__bind_{prop_key}__"), expr)
        };
        let (bound_bg, bound_fg) = crate::theme::accent_pill(bind_accent, tc.surface, 0.12);
        let tip = if is_prop_bind {
            "Bound to component prop \u{2014} click to unbind and edit a static value"
        } else if is_i18n_bind {
            "Localized translation key \u{2014} click to unbind and edit static text"
        } else {
            "Bound to repeater item data \u{2014} click to unbind and edit a static value"
        };
        let (badge_text, badge_icon) = if is_prop_bind {
            ("Prop", crate::icons::COMPONENT_ICON)
        } else if is_i18n_bind {
            ("Localized", crate::icons::GLOBE_ICON)
        } else {
            ("Bound", lumina_ui::WidgetIcons::builtin().link)
        };
        let unbind_btn = lumina_ui::overlay::Tooltip::new(tip)
            .trigger(
                button(badge_text)
                    .icon(badge_icon)
                    .variant(UiButtonVariant::Ghost)
                    .theme(ctx.theme)
                    .build()
                    .with_style(move |s| {
                        s.background(bound_bg)
                            .border(1.0, bound_fg)
                            .corner_radius(Radius::Px(4.0))
                            .flex_shrink(0.0)
                    })
                    .on_click(clone!([handle, key], move || {
                        handle.update_node(clone!([key], move |node| {
                            node.bindings.remove(&key);
                        }));
                    })),
            )
            .build()
            .no_shrink();

        let mut header_items = vec![
            label(label_text)
                .body()
                .color(crate::theme::accent_ink(bind_accent, tc.surface))
                .weight(FontWeight::SemiBold)
                .build(),
            spacer().into(),
        ];
        if is_i18n_bind && let Some(open_i18n) = bctx.on_open_i18n_editor {
            let open_cb = open_i18n.clone();
            header_items.push(
                Tooltip::new("Open Translations editor")
                    .trigger(
                        button("Edit")
                            .variant(UiButtonVariant::Ghost)
                            .theme(ctx.theme)
                            .build()
                            .no_shrink()
                            .on_click(move || open_cb(None)),
                    )
                    .build()
                    .no_shrink(),
            );
        }
        header_items.push(unbind_btn);
        let header = hstack(header_items).gap(Space::Xs).build().fill_width();

        let placeholder = if is_i18n_bind {
            "translation-key".to_string()
        } else if bctx.component.is_some() && bctx.repeater.is_none() {
            format!("props.{prop_key}")
        } else {
            format!("{item_var}.{prop_key}")
        };
        let path_input = text_input(&state)
            .placeholder(placeholder)
            .on_change(clone!([handle, key], move |new_text: &str| {
                let val = if is_i18n_bind {
                    let clean = new_text
                        .trim()
                        .strip_prefix(crate::description::I18N_BINDING_PREFIX)
                        .unwrap_or(new_text.trim());
                    format_i18n_binding(clean)
                } else {
                    new_text.to_string()
                };
                handle.update_node(clone!([key], move |node| {
                    node.bindings.insert(key, val);
                }));
            }))
            .build();

        let mut col = vec![header, path_input];

        if let Some(msg_id) = i18n_msg_id {
            let primary = bctx.i18n.primary_locale_tag();
            match bctx.i18n.preview_message(msg_id, Some(&primary)) {
                Some(resolved) => {
                    col.push(
                        label(format!("{primary}: \"{resolved}\""))
                            .caption()
                            .tertiary()
                            .wrap()
                            .build(),
                    );
                }
                None => {
                    col.push(
                        label(format!(
                            "Translation key \"{msg_id}\" not found in {primary}"
                        ))
                        .caption()
                        .color(tc.warning)
                        .wrap()
                        .build(),
                    );
                }
            }
            if !bctx.i18n_keys.is_empty() {
                let mut key_opts: Vec<widgets::SelectOption> =
                    Vec::with_capacity(bctx.i18n_keys.len() + 1);
                let mut selected_idx: Option<usize> = None;
                for (idx, k) in bctx.i18n_keys.iter().enumerate() {
                    if k == msg_id {
                        selected_idx = Some(idx);
                    }
                    let opt_label = match bctx.i18n.preview_message(k, Some(&primary)) {
                        Some(val) => {
                            let one_line = val.lines().next().unwrap_or("").trim();
                            let short: String = one_line.chars().take(28).collect();
                            if one_line.chars().count() > 28 {
                                format!("{k} \u{2014} {short}\u{2026}")
                            } else {
                                format!("{k} \u{2014} {short}")
                            }
                        }
                        None => k.clone(),
                    };
                    let target_expr = format_i18n_binding(k);
                    key_opts.push(widgets::select_option(opt_label).on_select(clone!(
                        [handle, key],
                        move || {
                            handle.update_node(clone!([key, target_expr], move |node| {
                                node.bindings.insert(key, target_expr);
                            }));
                        }
                    )));
                }
                let sel_idx = selected_idx.unwrap_or_else(|| {
                    let fallback_idx = key_opts.len();
                    key_opts.push(widgets::select_option(format!(
                        "{msg_id} (not in {primary})"
                    )));
                    fallback_idx
                });
                let sel_state =
                    ctx.select_state(&format!("__bind_i18n_pick_{prop_key}__"), sel_idx);
                col.push(
                    widgets::select_items_with_state(&key_opts, &sel_state)
                        .theme(ctx.theme)
                        .build()
                        .fill_width(),
                );
            }
        }

        // Quick-pick chips for existing component props
        if let Some(comp) = bctx.component
            && !comp.props.is_empty()
        {
            let chips: Vec<View> = comp
                .props
                .iter()
                .take(6)
                .map(|p| {
                    let target_expr = format_prop_binding(&p.name);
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
                        .label(format!("Bind to {target_expr}"))
                        .child(label(&p.name).caption().build())
                        .on_click(clone!([handle, key], move || {
                            handle.update_node(clone!([key, target_expr], move |node| {
                                node.bindings.insert(key, target_expr);
                            }));
                        }))
                })
                .collect();
            col.push(
                hstack(chips)
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| s.width_percent(100.0).overflow(Overflow::Hidden)),
            );
        }

        if let Some(rep) = bctx.repeater {
            let fields = rep.sample_field_names();
            if !fields.is_empty() {
                let chips: Vec<View> = fields
                    .into_iter()
                    .take(6)
                    .map(|field| {
                        let target_expr = format!("{item_var}.{field}");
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
                            .label(format!("Bind to {target_expr}"))
                            .child(label(&field).caption().build())
                            .on_click(clone!([handle, key], move || {
                                handle.update_node(clone!([key, target_expr], move |node| {
                                    node.bindings.insert(key, target_expr);
                                }));
                            }))
                    })
                    .collect();
                col.push(
                    hstack(chips)
                        .gap(Space::Xs)
                        .build()
                        .with_style(|s| s.width_percent(100.0).overflow(Overflow::Hidden)),
                );
            }
        }

        return vstack(col).gap(Space::Xs).build().with_style(move |s| {
            s.width_percent(100.0)
                .padding(Space::Xs)
                .background(bind_accent.with_alpha(0.12))
                .border(1.0, bind_accent)
                .corner_radius(Radius::Px(6.0))
        });
    }

    let mut trailing: Vec<View> = Vec::new();

    // One-click "Expose as Prop" when editing inside a ComponentDef master.
    if let Some(comp) = bctx.component {
        let comp_id = comp.id.clone();
        let nid = ctx.node_id.to_string();
        let doc = ctx.doc.clone();
        let prop_key_owned = key.clone();
        let expose_btn = button("")
            .icon(crate::icons::COMPONENT_ICON)
            .variant(UiButtonVariant::Ghost)
            .theme(ctx.theme)
            .build()
            .label(format!("Expose {label_text} as a component prop"))
            .no_shrink()
            .on_click(move || {
                let cid = comp_id.clone();
                let nid = nid.clone();
                let pkey = prop_key_owned.clone();
                doc.update_project(move |proj| {
                    let Some(comp) = proj.component_by_id_mut(&cid) else {
                        return;
                    };
                    let Some(node) = comp.root.find_node(&nid) else {
                        return;
                    };
                    let kind = super::components::infer_prop_kind_for_widget_field(node, &pkey);
                    let raw_base = match node.name.as_deref().map(str::trim) {
                        Some(n) if !n.is_empty() => n.to_string(),
                        _ => pkey.clone(),
                    };
                    let base = sanitize_component_ident(&raw_base, &pkey);
                    let mut prop_name = base.clone();
                    let mut n = 2_usize;
                    while comp.props.iter().any(|p| p.name == prop_name) {
                        prop_name = format!("{base}_{n}");
                        n += 1;
                    }
                    comp.props.push(ComponentPropDef {
                        name: prop_name.clone(),
                        kind,
                    });
                    if let Some(node_mut) = comp.root.find_node_mut(&nid) {
                        node_mut
                            .bindings
                            .insert(pkey, format_prop_binding(&prop_name));
                    }
                });
            });
        trailing.push(
            Tooltip::new(format!("Expose {label_text} as a component prop"))
                .trigger(expose_btn)
                .build()
                .no_shrink(),
        );
    }

    if show_i18n {
        let doc = ctx.doc.clone();
        let nid = ctx.node_id.to_string();
        let prop_key_owned = key.clone();
        let screen_idx = doc.active_screen.get_untracked();
        let active_comp = doc.active_component.get_untracked();
        let i18n_btn = button("")
            .key(format!("inspector-extract-i18n-{prop_key}"))
            .icon(crate::icons::GLOBE_ICON)
            .variant(UiButtonVariant::Secondary)
            .theme(ctx.theme)
            .build()
            .label(format!("Localize {label_text}"))
            .no_shrink()
            .on_click(move || {
                let nid = nid.clone();
                let pkey = prop_key_owned.clone();
                let active_comp = active_comp.clone();
                doc.update_project(move |proj| {
                    let existing_info = if let Some(ref cid) = active_comp {
                        proj.component_by_id(cid)
                            .and_then(|c| c.root.find_node(&nid))
                    } else {
                        proj.screens
                            .get(screen_idx)
                            .and_then(|s| s.root.find_node(&nid))
                    }
                    .map(|n| {
                        let preferred = n
                            .name
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string)
                            .unwrap_or_default();
                        let val = static_string_for_prop(&n.widget, &pkey).unwrap_or_default();
                        (preferred, val)
                    });
                    let Some((preferred, val)) = existing_info else {
                        return;
                    };
                    proj.i18n.fluent_enabled = true;
                    let ftl_key = proj.i18n.extract_or_reuse_key(&preferred, &val);
                    let binding = format_i18n_binding(&ftl_key);
                    let node_mut = if let Some(ref cid) = active_comp {
                        proj.component_by_id_mut(cid)
                            .and_then(|c| c.root.find_node_mut(&nid))
                    } else {
                        proj.screens
                            .get_mut(screen_idx)
                            .and_then(|s| s.root.find_node_mut(&nid))
                    };
                    if let Some(n) = node_mut {
                        n.bindings.insert(pkey, binding);
                    }
                });
            });
        trailing.push(
            Tooltip::new(format!(
                "Localize {label_text} \u{2014} extract to a translation key for internationalization"
            ))
            .trigger(i18n_btn)
            .build()
            .no_shrink(),
        );
    }

    if bctx.repeater.is_some() {
        let default_expr = format!("{item_var}.{prop_key}");
        let bind_btn = button("")
            .icon(lumina_ui::WidgetIcons::builtin().link)
            .variant(UiButtonVariant::Ghost)
            .theme(ctx.theme)
            .build()
            .label(format!("Bind {label_text} to {item_var} field"))
            .no_shrink()
            .on_click(move || {
                handle.update_node(clone!([key, default_expr => expr], move |node| {
                    node.bindings.insert(key, expr);
                }));
            });
        trailing.push(
            Tooltip::new(format!("Bind {label_text} to {item_var} field"))
                .trigger(bind_btn)
                .build()
                .no_shrink(),
        );
    }

    let mut row = vec![static_editor().flex_fill()];
    row.extend(trailing);
    hstack(row)
        .align(LuminaAlignItems::End)
        .gap(Space::Xs)
        .build()
        .fill_width()
}

pub(super) fn build_property_editors(
    ctx: NodeEditorCtx<'_>,
    widget: &Widget,
    bctx: &BindingCtx<'_>,
) -> Vec<View> {
    let theme = ctx.theme;
    match widget {
        // ── Layout ──────────────────────────────────────────────────────
        Widget::VStack { gap } | Widget::HStack { gap } => {
            vec![optional_number_editor(
                ctx,
                "Gap",
                *gap,
                8.0,
                NUMBER,
                (1, 1.0),
                |w, val| match w {
                    Widget::VStack { gap } | Widget::HStack { gap } => *gap = val,
                    _ => {}
                },
            )]
        }
        Widget::Spacer { min_size } => {
            vec![optional_number_editor(
                ctx,
                "Min Size",
                *min_size,
                16.0,
                NON_NEGATIVE,
                (1, 1.0),
                |w, val| {
                    if let Widget::Spacer { min_size } = w {
                        *min_size = val;
                    }
                },
            )]
        }
        Widget::RouteOutlet => {
            vec![
                label("Active routed screen content renders here when \"Wrap in shell\" is enabled on a screen.")
                    .typography(theme.text_style(TextTier::Caption))
                    .color(theme.colors().text_secondary)
                    .wrap()
                    .build(),
            ]
        }
        Widget::ComponentSlot => {
            vec![
                label("Placeholder where children dropped onto a component instance appear.")
                    .typography(theme.text_style(TextTier::Caption))
                    .color(theme.colors().text_secondary)
                    .wrap()
                    .build(),
            ]
        }
        Widget::ComponentInstance { .. } => Vec::new(),
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => {
            vec![
                bool_editor(ctx, "Vertical", *vertical, |w, val| {
                    if let Widget::Divider { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
                optional_number_editor(
                    ctx,
                    "Thickness",
                    *thickness,
                    1.0,
                    NON_NEGATIVE.at_least(0.5),
                    (1, 0.5),
                    |w, val| {
                        if let Widget::Divider { thickness, .. } = w {
                            *thickness = val;
                        }
                    },
                ),
                widget_color_editor(ctx, "Color", color, theme.colors().border, |w, val| {
                    if let Widget::Divider { color, .. } = w {
                        *color = val;
                    }
                }),
            ]
        }

        // ── Containers ──────────────────────────────────────────────────
        Widget::SplitView { ratio, vertical } => {
            vec![
                number_editor_with_precision(ctx, "Ratio", *ratio, UNIT, 2, 0.05, |w, val| {
                    if let Widget::SplitView { ratio, .. } = w {
                        *ratio = val;
                    }
                }),
                bool_editor(ctx, "Stack Vertically", *vertical, |w, val| {
                    if let Widget::SplitView { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
            ]
        }
        Widget::Panel { glass } => {
            vec![optional_number_editor(
                ctx,
                "Glass Blur",
                *glass,
                12.0,
                NON_NEGATIVE,
                (1, 1.0),
                |w, val| {
                    if let Widget::Panel { glass } = w {
                        *glass = val;
                    }
                },
            )]
        }

        // ── Input ───────────────────────────────────────────────────────
        Widget::Button {
            text,
            variant,
            icon: icon_name,
        } => {
            let vi = match variant {
                ButtonVariant::Primary => 0usize,
                ButtonVariant::Secondary => 1,
                ButtonVariant::Ghost => 2,
                ButtonVariant::Danger => 3,
            };
            let current_icon = icon_name.as_deref().unwrap_or("");
            let mut editors = vec![
                bindable_prop(ctx, "text", "Text", bctx, || {
                    text_editor(ctx, "Text", text, |w, val| {
                        if let Widget::Button { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    ctx,
                    "Variant",
                    &["Primary", "Secondary", "Ghost", "Danger"],
                    vi,
                    |w, idx| {
                        if let Widget::Button { variant, .. } = w {
                            *variant = match idx {
                                0 => ButtonVariant::Primary,
                                1 => ButtonVariant::Secondary,
                                2 => ButtonVariant::Ghost,
                                _ => ButtonVariant::Danger,
                            };
                        }
                    },
                ),
                bindable_prop(ctx, "icon", "Icon", bctx, || {
                    text_editor(ctx, "Icon", current_icon, |w, val| {
                        if let Widget::Button { icon, .. } = w {
                            let trimmed = val.trim().to_string();
                            *icon = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            };
                        }
                    })
                }),
            ];
            editors.push(icon_preview_row(ctx, current_icon));
            editors
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => {
            vec![
                bindable_prop(ctx, "label", "Label", bctx, || {
                    text_editor(ctx, "Label", lbl, |w, val| {
                        if let Widget::Checkbox { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(ctx, "checked", "Checked", bctx, || {
                    bool_editor(ctx, "Checked", *checked, |w, val| {
                        if let Widget::Checkbox { checked, .. } = w {
                            *checked = val;
                        }
                    })
                }),
            ]
        }
        Widget::Toggle { label: lbl, on } => {
            vec![
                bindable_prop(ctx, "label", "Label", bctx, || {
                    text_editor(ctx, "Label", lbl, |w, val| {
                        if let Widget::Toggle { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(ctx, "on", "On", bctx, || {
                    bool_editor(ctx, "On", *on, |w, val| {
                        if let Widget::Toggle { on, .. } = w {
                            *on = val;
                        }
                    })
                }),
            ]
        }
        Widget::RadioGroup { options, selected } => {
            vec![
                option_index_editor(
                    ctx,
                    "Selected",
                    options,
                    Some(*selected),
                    false,
                    |w, idx| {
                        if let Widget::RadioGroup { selected, .. } = w
                            && let Some(i) = idx
                        {
                            *selected = i;
                        }
                    },
                ),
                string_list_editor(
                    ctx,
                    "Options",
                    "radio_opt",
                    options,
                    1,
                    "Option",
                    |w, list| {
                        if let Widget::RadioGroup { options, selected } = w {
                            *options = list;
                            if !options.is_empty() && *selected >= options.len() {
                                *selected = options.len() - 1;
                            }
                        }
                    },
                ),
            ]
        }
        Widget::SegmentedControl {
            options,
            selected,
            full_width,
            label,
            option_icons,
            icon_only,
        } => {
            vec![
                option_index_editor(
                    ctx,
                    "Selected",
                    options,
                    Some(*selected),
                    false,
                    |w, idx| {
                        if let Widget::SegmentedControl { selected, .. } = w
                            && let Some(i) = idx
                        {
                            *selected = i;
                        }
                    },
                ),
                bool_editor(ctx, "Full Width", *full_width, |w, val| {
                    if let Widget::SegmentedControl { full_width, .. } = w {
                        *full_width = val;
                    }
                }),
                bool_editor(ctx, "Icon Only", *icon_only, |w, val| {
                    if let Widget::SegmentedControl { icon_only, .. } = w {
                        *icon_only = val;
                    }
                }),
                text_editor(
                    ctx,
                    "Accessible Label",
                    label.as_deref().unwrap_or(""),
                    |w, val| {
                        if let Widget::SegmentedControl { label, .. } = w {
                            let trimmed = val.trim().to_string();
                            *label = (!trimmed.is_empty()).then_some(trimmed);
                        }
                    },
                ),
                string_list_editor(
                    ctx,
                    "Options",
                    "segmented_opt",
                    options,
                    1,
                    "Option",
                    |w, list| {
                        if let Widget::SegmentedControl {
                            options,
                            selected,
                            option_icons,
                            ..
                        } = w
                        {
                            option_icons.truncate(list.len());
                            *options = list;
                            if !options.is_empty() && *selected >= options.len() {
                                *selected = options.len() - 1;
                            }
                        }
                    },
                ),
                item_icons_editor(
                    ctx,
                    "Option Icons",
                    "segmented_icon",
                    options,
                    option_icons,
                    |w, idx, val| {
                        if let Widget::SegmentedControl {
                            options,
                            option_icons,
                            ..
                        } = w
                        {
                            set_indexed_icon(option_icons, options.len(), idx, val);
                        }
                    },
                ),
            ]
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            vec![
                bindable_prop(ctx, "value", "Value", bctx, || {
                    number_editor(ctx, "Value", *value, NUMBER, |w, val| {
                        if let Widget::Slider { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(ctx, "min", "Min", bctx, || {
                    number_editor(ctx, "Min", *min, NUMBER, |w, val| {
                        if let Widget::Slider { min, .. } = w {
                            *min = val;
                        }
                    })
                }),
                bindable_prop(ctx, "max", "Max", bctx, || {
                    number_editor(ctx, "Max", *max, NUMBER, |w, val| {
                        if let Widget::Slider { max, .. } = w {
                            *max = val;
                        }
                    })
                }),
                bindable_prop(ctx, "step", "Step", bctx, || {
                    optional_number_editor(
                        ctx,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        (1, 1.0),
                        |w, val| {
                            if let Widget::Slider { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::TextInput {
            placeholder,
            value,
            spellcheck,
            password,
            reveal_toggle,
            clearable,
            leading_icon,
        } => {
            let mut rows = vec![
                bindable_prop(ctx, "value", "Value", bctx, || {
                    text_editor(ctx, "Value", value, |w, val| {
                        if let Widget::TextInput { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(ctx, "placeholder", "Placeholder", bctx, || {
                    text_editor(ctx, "Placeholder", placeholder, |w, val| {
                        if let Widget::TextInput { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    })
                }),
                optional_text_editor(
                    ctx,
                    "Leading Icon",
                    leading_icon.as_deref(),
                    "(none)",
                    |w, val| {
                        if let Widget::TextInput { leading_icon, .. } = w {
                            *leading_icon = val;
                        }
                    },
                ),
                bool_editor(ctx, "Clearable", *clearable, |w, val| {
                    if let Widget::TextInput { clearable, .. } = w {
                        *clearable = val;
                    }
                }),
                bool_editor(ctx, "Password Field", *password, |w, val| {
                    if let Widget::TextInput {
                        password,
                        reveal_toggle,
                        ..
                    } = w
                    {
                        *password = val;
                        if !val {
                            *reveal_toggle = false;
                        }
                    }
                }),
            ];
            if *password {
                rows.push(bool_editor(
                    ctx,
                    "Show Password Toggle",
                    *reveal_toggle,
                    |w, val| {
                        if let Widget::TextInput { reveal_toggle, .. } = w {
                            *reveal_toggle = val;
                        }
                    },
                ));
            }
            rows.push(bool_editor(ctx, "Spell Check", *spellcheck, |w, val| {
                if let Widget::TextInput { spellcheck, .. } = w {
                    *spellcheck = val;
                }
            }));
            rows
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
            spellcheck,
        } => {
            vec![
                bindable_prop(ctx, "value", "Value", bctx, || {
                    text_editor(ctx, "Value", value, |w, val| {
                        if let Widget::TextArea { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(ctx, "placeholder", "Placeholder", bctx, || {
                    text_editor(ctx, "Placeholder", placeholder, |w, val| {
                        if let Widget::TextArea { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    })
                }),
                optional_number_editor(
                    ctx,
                    "Rows",
                    rows.map(|r| r as f32),
                    3.0,
                    TEXT_AREA_ROWS.at_least(1.0),
                    (0, 1.0),
                    |w, val| {
                        if let Widget::TextArea { rows, .. } = w {
                            *rows = val.map(|v| v as usize);
                        }
                    },
                ),
                bool_editor(ctx, "Spell Check", *spellcheck, |w, val| {
                    if let Widget::TextArea { spellcheck, .. } = w {
                        *spellcheck = val;
                    }
                }),
            ]
        }
        Widget::NumberInput {
            value,
            min,
            max,
            step,
            precision,
        } => {
            vec![
                bindable_prop(ctx, "value", "Value", bctx, || {
                    number_editor(ctx, "Value", *value, NUMBER, |w, val| {
                        if let Widget::NumberInput { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(ctx, "min", "Min", bctx, || {
                    optional_number_editor(ctx, "Min", *min, 0.0, NUMBER, (1, 1.0), |w, val| {
                        if let Widget::NumberInput { min, .. } = w {
                            *min = val;
                        }
                    })
                }),
                bindable_prop(ctx, "max", "Max", bctx, || {
                    optional_number_editor(ctx, "Max", *max, 100.0, NUMBER, (1, 1.0), |w, val| {
                        if let Widget::NumberInput { max, .. } = w {
                            *max = val;
                        }
                    })
                }),
                bindable_prop(ctx, "step", "Step", bctx, || {
                    optional_number_editor(
                        ctx,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        (1, 1.0),
                        |w, val| {
                            if let Widget::NumberInput { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
                optional_number_editor(
                    ctx,
                    "Decimal Places",
                    precision.map(|p| p as f32),
                    0.0,
                    PRECISION,
                    (0, 1.0),
                    |w, val| {
                        if let Widget::NumberInput { precision, .. } = w {
                            *precision = val.map(|v| v as usize);
                        }
                    },
                ),
            ]
        }
        Widget::DatePicker {
            value,
            placeholder,
            editable,
            clearable,
            show_today,
            monday_first,
            calendar_system,
            min_date,
            max_date,
        } => {
            let mut cal_opts =
                Vec::with_capacity(crate::description::BuilderCalendarSystem::ALL.len() + 1);
            cal_opts.push("Locale Default");
            for cal in crate::description::BuilderCalendarSystem::ALL {
                cal_opts.push(cal.label());
            }
            let cal_idx = calendar_system
                .and_then(|c| {
                    crate::description::BuilderCalendarSystem::ALL
                        .iter()
                        .position(|&v| v == c)
                })
                .map_or(0, |i| i + 1);
            vec![
                bindable_prop(ctx, "value", "Initial Date", bctx, || {
                    optional_date_editor(
                        ctx,
                        "Initial Date",
                        value.as_deref(),
                        "YYYY-MM-DD",
                        |w, val| {
                            if let Widget::DatePicker { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(ctx, "placeholder", "Placeholder", bctx, || {
                    text_editor(ctx, "Placeholder", placeholder, |w, val| {
                        if let Widget::DatePicker { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    })
                }),
                enum_editor(ctx, "Calendar System", &cal_opts, cal_idx, |w, idx| {
                    if let Widget::DatePicker {
                        calendar_system, ..
                    } = w
                    {
                        *calendar_system = if idx == 0 {
                            None
                        } else {
                            crate::description::BuilderCalendarSystem::ALL
                                .get(idx - 1)
                                .copied()
                        };
                    }
                }),
                bool_editor(ctx, "Editable (Text Entry)", *editable, |w, val| {
                    if let Widget::DatePicker { editable, .. } = w {
                        *editable = val;
                    }
                }),
                bool_editor(ctx, "Clearable", *clearable, |w, val| {
                    if let Widget::DatePicker { clearable, .. } = w {
                        *clearable = val;
                    }
                }),
                bool_editor(ctx, "Show Today Button", *show_today, |w, val| {
                    if let Widget::DatePicker { show_today, .. } = w {
                        *show_today = val;
                    }
                }),
                bool_editor(ctx, "Monday First", *monday_first, |w, val| {
                    if let Widget::DatePicker { monday_first, .. } = w {
                        *monday_first = val;
                    }
                }),
                optional_date_editor(
                    ctx,
                    "Min Date",
                    min_date.as_deref(),
                    "YYYY-MM-DD",
                    |w, val| {
                        if let Widget::DatePicker { min_date, .. } = w {
                            *min_date = val;
                        }
                    },
                ),
                optional_date_editor(
                    ctx,
                    "Max Date",
                    max_date.as_deref(),
                    "YYYY-MM-DD",
                    |w, val| {
                        if let Widget::DatePicker { max_date, .. } = w {
                            *max_date = val;
                        }
                    },
                ),
            ]
        }
        Widget::Calendar {
            value,
            range_mode,
            range_end,
            show_today,
            show_clear,
            monday_first,
            calendar_system,
            min_date,
            max_date,
        } => {
            let mut cal_opts =
                Vec::with_capacity(crate::description::BuilderCalendarSystem::ALL.len() + 1);
            cal_opts.push("Locale Default");
            for cal in crate::description::BuilderCalendarSystem::ALL {
                cal_opts.push(cal.label());
            }
            let cal_idx = calendar_system
                .and_then(|c| {
                    crate::description::BuilderCalendarSystem::ALL
                        .iter()
                        .position(|&v| v == c)
                })
                .map_or(0, |i| i + 1);
            let mut rows = vec![
                bindable_prop(ctx, "value", "Initial Date", bctx, || {
                    optional_date_editor(
                        ctx,
                        "Initial Date",
                        value.as_deref(),
                        "YYYY-MM-DD",
                        |w, val| {
                            if let Widget::Calendar { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                enum_editor(ctx, "Calendar System", &cal_opts, cal_idx, |w, idx| {
                    if let Widget::Calendar {
                        calendar_system, ..
                    } = w
                    {
                        *calendar_system = if idx == 0 {
                            None
                        } else {
                            crate::description::BuilderCalendarSystem::ALL
                                .get(idx - 1)
                                .copied()
                        };
                    }
                }),
                bool_editor(ctx, "Range Mode", *range_mode, |w, val| {
                    if let Widget::Calendar { range_mode, .. } = w {
                        *range_mode = val;
                    }
                }),
            ];
            if *range_mode {
                rows.push(optional_date_editor(
                    ctx,
                    "Range End",
                    range_end.as_deref(),
                    "YYYY-MM-DD",
                    |w, val| {
                        if let Widget::Calendar { range_end, .. } = w {
                            *range_end = val;
                        }
                    },
                ));
            }
            rows.extend([
                bool_editor(ctx, "Show Today Button", *show_today, |w, val| {
                    if let Widget::Calendar { show_today, .. } = w {
                        *show_today = val;
                    }
                }),
                bool_editor(ctx, "Show Clear Button", *show_clear, |w, val| {
                    if let Widget::Calendar { show_clear, .. } = w {
                        *show_clear = val;
                    }
                }),
                bool_editor(ctx, "Monday First", *monday_first, |w, val| {
                    if let Widget::Calendar { monday_first, .. } = w {
                        *monday_first = val;
                    }
                }),
                optional_date_editor(
                    ctx,
                    "Min Date",
                    min_date.as_deref(),
                    "YYYY-MM-DD",
                    |w, val| {
                        if let Widget::Calendar { min_date, .. } = w {
                            *min_date = val;
                        }
                    },
                ),
                optional_date_editor(
                    ctx,
                    "Max Date",
                    max_date.as_deref(),
                    "YYYY-MM-DD",
                    |w, val| {
                        if let Widget::Calendar { max_date, .. } = w {
                            *max_date = val;
                        }
                    },
                ),
            ]);
            rows
        }
        Widget::Select {
            options,
            selected,
            placeholder,
        } => {
            vec![
                text_editor(ctx, "Placeholder", placeholder, |w, val| {
                    if let Widget::Select { placeholder, .. } = w {
                        *placeholder = val;
                    }
                }),
                option_index_editor(ctx, "Selected", options, *selected, true, |w, idx| {
                    if let Widget::Select { selected, .. } = w {
                        *selected = idx;
                    }
                }),
                string_list_editor(
                    ctx,
                    "Options",
                    "select_opt",
                    options,
                    1,
                    "Option",
                    |w, list| {
                        if let Widget::Select {
                            options, selected, ..
                        } = w
                        {
                            *options = list;
                            if let Some(idx) = *selected
                                && idx >= options.len()
                            {
                                *selected = if options.is_empty() {
                                    None
                                } else {
                                    Some(options.len() - 1)
                                };
                            }
                        }
                    },
                ),
            ]
        }
        Widget::Combobox {
            options,
            selected,
            placeholder,
            allow_custom,
            clearable,
            multiple,
            selected_indices,
            chip_wrap,
            max_visible_chips,
        } => {
            let mut rows = vec![
                bindable_prop(ctx, "placeholder", "Placeholder", bctx, || {
                    text_editor(ctx, "Placeholder", placeholder, |w, val| {
                        if let Widget::Combobox { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    })
                }),
                bool_editor(ctx, "Multiple", *multiple, |w, val| {
                    if let Widget::Combobox {
                        multiple,
                        selected,
                        selected_indices,
                        ..
                    } = w
                    {
                        *multiple = val;
                        if val
                            && selected_indices.is_empty()
                            && let Some(idx) = *selected
                        {
                            selected_indices.push(idx);
                        } else if !val && selected.is_none() {
                            *selected = selected_indices.first().copied();
                        }
                    }
                }),
            ];

            if *multiple {
                rows.push(bool_editor(ctx, "Wrap Chips", *chip_wrap, |w, val| {
                    if let Widget::Combobox { chip_wrap, .. } = w {
                        *chip_wrap = val;
                    }
                }));
                if !*chip_wrap {
                    rows.push(integer_editor(
                        ctx,
                        "Max Visible Chips (0 = auto)",
                        max_visible_chips.unwrap_or(0) as f32,
                        NON_NEGATIVE,
                        |w, val| {
                            if let Widget::Combobox {
                                max_visible_chips, ..
                            } = w
                            {
                                let n = val.round().max(0.0) as usize;
                                *max_visible_chips = (n > 0).then_some(n);
                            }
                        },
                    ));
                }
                if !options.is_empty() {
                    let checks: Vec<View> = options
                        .iter()
                        .enumerate()
                        .map(|(i, text)| {
                            let checked = selected_indices.contains(&i);
                            let display = if text.is_empty() {
                                format!("Option {}", i + 1)
                            } else {
                                text.clone()
                            };
                            let handle = ctx.handle();
                            let next_checked = !checked;
                            widgets::checkbox(checked, &display)
                                .theme(ctx.theme)
                                .build()
                                .on_click_event(move |_| {
                                    handle.update_node(move |node| {
                                        if let Widget::Combobox {
                                            selected_indices, ..
                                        } = &mut node.widget
                                        {
                                            if next_checked {
                                                if !selected_indices.contains(&i) {
                                                    selected_indices.push(i);
                                                }
                                            } else {
                                                selected_indices.retain(|&idx| idx != i);
                                            }
                                        }
                                    });
                                    EventResult::Consume
                                })
                        })
                        .collect();
                    let mut group = vec![label("Selected Options").body().secondary().build()];
                    group.extend(checks);
                    rows.push(vstack(group).gap(Space::Xs).build());
                }
            } else {
                rows.push(option_index_editor(
                    ctx,
                    "Selected",
                    options,
                    *selected,
                    true,
                    |w, idx| {
                        if let Widget::Combobox { selected, .. } = w {
                            *selected = idx;
                        }
                    },
                ));
            }

            rows.push(bool_editor(
                ctx,
                "Allow Custom Value",
                *allow_custom,
                |w, val| {
                    if let Widget::Combobox { allow_custom, .. } = w {
                        *allow_custom = val;
                    }
                },
            ));
            rows.push(bool_editor(ctx, "Clearable", *clearable, |w, val| {
                if let Widget::Combobox { clearable, .. } = w {
                    *clearable = val;
                }
            }));
            rows.push(string_list_editor(
                ctx,
                "Options",
                "combobox_opt",
                options,
                1,
                "Option",
                |w, list| {
                    if let Widget::Combobox {
                        options,
                        selected,
                        selected_indices,
                        ..
                    } = w
                    {
                        *options = list;
                        if let Some(idx) = *selected
                            && idx >= options.len()
                        {
                            *selected = if options.is_empty() {
                                None
                            } else {
                                Some(options.len() - 1)
                            };
                        }
                        selected_indices.retain(|&idx| idx < options.len());
                    }
                },
            ));
            rows
        }

        // ── Display ─────────────────────────────────────────────────────
        Widget::Label { text } => {
            vec![bindable_prop(ctx, "text", "Text", bctx, || {
                text_editor(ctx, "Text", text, |w, val| {
                    if let Widget::Label { text } = w {
                        *text = val;
                    }
                })
            })]
        }
        Widget::Image {
            source,
            alt,
            fit,
            tint,
            corner_radius,
            playing,
            loop_mode,
        } => {
            let fit_idx = match fit {
                None => 0usize,
                Some(ImageFit::Contain) => 1,
                Some(ImageFit::Cover) => 2,
                Some(ImageFit::Fill) => 3,
                Some(ImageFit::ScaleDown) => 4,
            };
            let loop_idx = match loop_mode {
                None => 0usize,
                Some(ImageLoopMode::Loop) => 1,
                Some(ImageLoopMode::PingPong) => 2,
                Some(ImageLoopMode::Once) => 3,
                Some(ImageLoopMode::OnceAndHold) => 4,
                Some(ImageLoopMode::Repeat(_)) => 5,
            };
            #[cfg(not(target_arch = "wasm32"))]
            let status = {
                let dir = ctx.doc.project_dir();
                ctx.doc
                    .assets
                    .borrow_mut()
                    .load_image(source, dir.as_deref())
            };
            #[cfg(target_arch = "wasm32")]
            let status = ctx.doc.assets.borrow_mut().load_image(source);

            let is_animated = matches!(
                &status,
                crate::assets::ImageAssetStatus::Loaded(loaded) if loaded.is_animated
            );

            let thumbnail = crate::assets::render_image_thumbnail(
                &status,
                source,
                *fit,
                tint.as_ref(),
                *corner_radius,
                crate::assets::ImagePlayback {
                    playing: *playing,
                    loop_mode: *loop_mode,
                },
                96.0,
                theme,
            );

            let mut action_btns: Vec<View> = Vec::new();
            #[cfg(not(target_arch = "wasm32"))]
            {
                let browse_label =
                    if matches!(status, crate::assets::ImageAssetStatus::Missing { .. }) {
                        "Re-link\u{2026}"
                    } else {
                        "Browse\u{2026}"
                    };
                let handle_browse = ctx.handle();
                let alt_is_default = alt.is_empty() || alt == "Image";
                action_btns.push(
                    button(browse_label)
                        .key("inspector-image-browse")
                        .variant(UiButtonVariant::Secondary)
                        .theme(theme)
                        .on_click(clone!([ctx.doc => doc_browse], move || {
                            let dir = doc_browse.project_dir();
                            let mut cfg = lumina::FileDialogConfig::new()
                                .title("Select Image")
                                .filter(lumina::FileFilter::IMAGE);
                            if let Some(ref d) = dir {
                                cfg = cfg.directory(d.clone());
                            }
                            let doc_cb = doc_browse.clone();
                            let handle_cb = handle_browse.clone();
                            lumina::FileDialog::present_open_file(cfg, move |picked| {
                                let Some(picked) = picked else {
                                    return;
                                };
                                match crate::assets::import_image_into_project(
                                    &picked,
                                    dir.as_deref(),
                                ) {
                                    Ok(rel) => {
                                        let stem = picked
                                            .file_stem()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("Image")
                                            .to_string();
                                        let dims =
                                            crate::assets::image_dimensions_from_file(&picked);
                                        let max_extent = doc_cb
                                            .project
                                            .get_untracked()
                                            .screens
                                            .get(doc_cb.active_screen.get_untracked())
                                            .map(|s| {
                                                (
                                                    (s.width - 48.0).clamp(120.0, 360.0),
                                                    (s.height - 48.0).clamp(120.0, 360.0),
                                                )
                                            })
                                            .unwrap_or((360.0, 360.0));
                                        let init_size = dims.map(|_| {
                                            crate::assets::image_initial_dimensions(
                                                dims, max_extent,
                                            )
                                        });
                                        handle_cb.update_node(move |n| {
                                            if let Widget::Image { source, alt, .. } = &mut n.widget
                                            {
                                                *source = rel;
                                                if alt_is_default {
                                                    *alt = stem;
                                                }
                                            }
                                            if n.style.width.is_none()
                                                && n.style.height.is_none()
                                                && let Some((w, h)) = init_size
                                            {
                                                n.style.width =
                                                    Some(crate::description::Dimension::Px(w));
                                                n.style.height =
                                                    Some(crate::description::Dimension::Px(h));
                                            }
                                        });
                                        doc_cb
                                            .assets_revision
                                            .update(|r| *r = r.wrapping_add(1));
                                    }
                                    Err(err) => {
                                        doc_cb.toasts.error(err);
                                    }
                                }
                            });
                        }))
                        .build(),
                );
            }
            if !source.is_empty() {
                let handle = ctx.handle();
                action_btns.push(
                    button("Clear")
                        .variant(UiButtonVariant::Ghost)
                        .theme(theme)
                        .on_click(move || {
                            handle.update_node(|n| {
                                if let Widget::Image { source, .. } = &mut n.widget {
                                    source.clear();
                                }
                            });
                        })
                        .build(),
                );
            }
            let preview_block = vstack(vec![thumbnail, hstack(action_btns).gap(Space::Xs).build()])
                .gap(Space::Xs)
                .build()
                .fill_width();

            let mut rows = vec![
                preview_block,
                text_editor(ctx, "Source", source, |w, val| {
                    if let Widget::Image { source, .. } = w {
                        *source = val;
                    }
                }),
                text_editor(ctx, "Alt Text", alt, |w, val| {
                    if let Widget::Image { alt, .. } = w {
                        *alt = val;
                    }
                }),
                enum_editor(
                    ctx,
                    "Fit",
                    &["Default", "Contain", "Cover", "Fill", "Scale Down"],
                    fit_idx,
                    |w, idx| {
                        if let Widget::Image { fit, .. } = w {
                            *fit = match idx {
                                0 => None,
                                1 => Some(ImageFit::Contain),
                                2 => Some(ImageFit::Cover),
                                3 => Some(ImageFit::Fill),
                                _ => Some(ImageFit::ScaleDown),
                            };
                        }
                    },
                ),
                widget_color_editor(ctx, "Tint", tint, Color::WHITE, |w, val| {
                    if let Widget::Image { tint, .. } = w {
                        *tint = val;
                    }
                }),
                optional_number_editor(
                    ctx,
                    "Corner Radius",
                    *corner_radius,
                    8.0,
                    NON_NEGATIVE,
                    (0, 1.0),
                    |w, val| {
                        if let Widget::Image { corner_radius, .. } = w {
                            *corner_radius = val;
                        }
                    },
                ),
            ];
            // Surface animation playback controls whenever the loaded asset is
            // animated or carries an explicit non-default playback override,
            // keeping static photo inspectors uncluttered.
            if is_animated || !*playing || loop_mode.is_some() {
                rows.push(bool_editor(ctx, "Playing", *playing, |w, val| {
                    if let Widget::Image { playing, .. } = w {
                        *playing = val;
                    }
                }));
                rows.push(enum_editor(
                    ctx,
                    "Loop Mode",
                    &[
                        "Default",
                        "Loop",
                        "Ping-Pong",
                        "Once",
                        "Once & Hold",
                        "Repeat",
                    ],
                    loop_idx,
                    |w, idx| {
                        if let Widget::Image { loop_mode, .. } = w {
                            *loop_mode = match idx {
                                0 => None,
                                1 => Some(ImageLoopMode::Loop),
                                2 => Some(ImageLoopMode::PingPong),
                                3 => Some(ImageLoopMode::Once),
                                4 => Some(ImageLoopMode::OnceAndHold),
                                _ => {
                                    let count = match *loop_mode {
                                        Some(ImageLoopMode::Repeat(n)) if n > 0 => n,
                                        _ => 2,
                                    };
                                    Some(ImageLoopMode::Repeat(count))
                                }
                            };
                        }
                    },
                ));
                if let Some(ImageLoopMode::Repeat(count)) = *loop_mode {
                    rows.push(integer_editor(
                        ctx,
                        "Repeat Count",
                        count.max(1) as f32,
                        Bounds::new(1.0, 1000.0),
                        |w, val| {
                            if let Widget::Image { loop_mode, .. } = w {
                                *loop_mode =
                                    Some(ImageLoopMode::Repeat(val.round().max(1.0) as u32));
                            }
                        },
                    ));
                }
            }
            rows
        }
        Widget::Icon { name, size, color } => {
            vec![
                icon_preview_row(ctx, name),
                text_editor(ctx, "Name", name, |w, val| {
                    if let Widget::Icon { name, .. } = w {
                        *name = val;
                    }
                }),
                optional_number_editor(ctx, "Size", *size, 24.0, FONT_SIZE, (0, 1.0), |w, val| {
                    if let Widget::Icon { size, .. } = w {
                        *size = val;
                    }
                }),
                widget_color_editor(ctx, "Color", color, theme.colors().text, |w, val| {
                    if let Widget::Icon { color, .. } = w {
                        *color = val;
                    }
                }),
            ]
        }
        Widget::Tabs { labels, active } => {
            vec![
                option_index_editor(ctx, "Active Tab", labels, Some(*active), false, |w, idx| {
                    if let Widget::Tabs { active, .. } = w
                        && let Some(i) = idx
                    {
                        *active = i;
                    }
                }),
                string_list_editor(ctx, "Tabs", "tab", labels, 1, "Tab", |w, list| {
                    if let Widget::Tabs { labels, active } = w {
                        *labels = list;
                        if !labels.is_empty() && *active >= labels.len() {
                            *active = labels.len() - 1;
                        }
                    }
                }),
            ]
        }
        Widget::ProgressBar {
            value,
            label: lbl,
            indeterminate,
        } => {
            let mut rows = vec![bool_editor(
                ctx,
                "Indeterminate",
                *indeterminate,
                |w, val| {
                    if let Widget::ProgressBar { indeterminate, .. } = w {
                        *indeterminate = val;
                    }
                },
            )];
            if !*indeterminate {
                rows.push(bindable_prop(
                    ctx,
                    "value",
                    "Progress (0.0\u{2013}1.0)",
                    bctx,
                    || {
                        number_editor_with_precision(
                            ctx,
                            "Progress (0.0\u{2013}1.0)",
                            *value,
                            UNIT,
                            2,
                            0.05,
                            |w, val| {
                                if let Widget::ProgressBar { value, .. } = w {
                                    *value = val;
                                }
                            },
                        )
                    },
                ));
            }
            rows.push(bindable_prop(ctx, "label", "Label", bctx, || {
                optional_text_editor(ctx, "Label", lbl.as_deref(), "(none)", |w, val| {
                    if let Widget::ProgressBar { label, .. } = w {
                        *label = val;
                    }
                })
            }));
            rows
        }
        Widget::Badge { text, variant } => {
            let vi = match variant {
                BadgeVariant::Default => 0usize,
                BadgeVariant::Success => 1,
                BadgeVariant::Warning => 2,
                BadgeVariant::Error => 3,
            };
            vec![
                bindable_prop(ctx, "text", "Text", bctx, || {
                    text_editor(ctx, "Text", text, |w, val| {
                        if let Widget::Badge { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    ctx,
                    "Variant",
                    &["Default", "Success", "Warning", "Error"],
                    vi,
                    |w, idx| {
                        if let Widget::Badge { variant, .. } = w {
                            *variant = match idx {
                                0 => BadgeVariant::Default,
                                1 => BadgeVariant::Success,
                                2 => BadgeVariant::Warning,
                                _ => BadgeVariant::Error,
                            };
                        }
                    },
                ),
            ]
        }
        Widget::Chip { text, selected } => {
            vec![
                bindable_prop(ctx, "text", "Text", bctx, || {
                    text_editor(ctx, "Text", text, |w, val| {
                        if let Widget::Chip { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                bindable_prop(ctx, "selected", "Selected", bctx, || {
                    bool_editor(ctx, "Selected", *selected, |w, val| {
                        if let Widget::Chip { selected, .. } = w {
                            *selected = val;
                        }
                    })
                }),
            ]
        }

        // ── Custom (§1.12) ───────────────────────────────────────────────
        Widget::Custom {
            type_name,
            properties,
        } => {
            let manifest = ctx.doc.custom_widgets.borrow().get(type_name).cloned();

            if let Some(manifest) = manifest {
                let mut v = vec![label(&manifest.name).caption().build()];
                for (prop_key, prop_def) in &manifest.properties {
                    let stored = properties.get(prop_key);
                    let editor = bindable_prop(ctx, prop_key, prop_key, bctx, || match prop_def {
                        crate::custom_widgets::CustomPropDef::F32 { min, max, step, .. } => {
                            let cur = prop_def.f32_value(stored);
                            let num_state =
                                ctx.number_state(&format!("__custom_{prop_key}__"), cur);
                            let lo = min.unwrap_or(NUMBER.min);
                            let hi = max.unwrap_or(NUMBER.max);
                            let st = step.unwrap_or(1.0);
                            let handle = ctx.handle();
                            vstack(vec![
                                label(prop_key).body().secondary().build(),
                                widgets::number_input(&num_state)
                                    .range(lo, hi)
                                    .step(st)
                                    .on_change(clone!([prop_key => k], move |val: f32| {
                                        handle.update_node(clone!([k], move |node| {
                                            if let Widget::Custom { properties, .. } =
                                                &mut node.widget
                                            {
                                                properties.insert(k, serde_json::json!(val));
                                            }
                                        }));
                                    }))
                                    .build(),
                            ])
                            .gap(Space::Xs)
                            .build()
                        }
                        crate::custom_widgets::CustomPropDef::Bool { .. } => {
                            let cur = prop_def.bool_value(stored);
                            let handle = ctx.handle();
                            let next_val = !cur;
                            widgets::checkbox(cur, prop_key).build().on_click_event(
                                clone!([prop_key => k], move |_| {
                                    handle.update_node(clone!([k], move |node| {
                                        if let Widget::Custom { properties, .. } = &mut node.widget
                                        {
                                            properties.insert(k, serde_json::Value::Bool(next_val));
                                        }
                                    }));
                                    EventResult::Consume
                                }),
                            )
                        }
                        crate::custom_widgets::CustomPropDef::Enum { options, .. } => {
                            let cur_str = prop_def.string_value(stored);
                            let cur_idx = options.iter().position(|o| o == &cur_str).unwrap_or(0);
                            let sel_state =
                                ctx.select_state(&format!("__custom_{prop_key}__"), cur_idx);
                            let opt_refs: Vec<&str> = options.iter().map(String::as_str).collect();
                            let handle = ctx.handle();
                            vstack(vec![
                                label(prop_key).body().secondary().build(),
                                widgets::select_with_state(&opt_refs, &sel_state)
                                    .on_change(clone!(
                                        [options => opts_cloned, prop_key => k],
                                        move |idx: usize, _lbl: &str| {
                                            if let Some(opt) = opts_cloned.get(idx).cloned() {
                                                handle.update_node(clone!([k], move |node| {
                                                    if let Widget::Custom { properties, .. } =
                                                        &mut node.widget
                                                    {
                                                        properties.insert(
                                                            k,
                                                            serde_json::Value::String(opt),
                                                        );
                                                    }
                                                }));
                                            }
                                        }
                                    ))
                                    .build(),
                            ])
                            .gap(Space::Xs)
                            .build()
                        }
                        crate::custom_widgets::CustomPropDef::String { .. } => {
                            let cur = prop_def.string_value(stored);
                            let ts = ctx.text_state(&format!("__custom_{prop_key}__"), &cur);
                            let handle = ctx.handle();
                            vstack(vec![
                                label(prop_key).body().secondary().build(),
                                text_input(&ts)
                                    .on_change(clone!([prop_key => k], move |new_text: &str| {
                                        let text = new_text.to_string();
                                        handle.update_node(clone!([k], move |node| {
                                            if let Widget::Custom { properties, .. } =
                                                &mut node.widget
                                            {
                                                properties
                                                    .insert(k, serde_json::Value::String(text));
                                            }
                                        }));
                                    }))
                                    .build(),
                            ])
                            .gap(Space::Xs)
                            .build()
                        }
                    });
                    v.push(editor);
                }
                v
            } else {
                // Slot (no matching manifest) — editable slot name + slots.rs preview.
                let slot_state = ctx.text_state("__custom_slot_name__", type_name);
                let preview_fn = type_name
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() {
                            c.to_ascii_lowercase()
                        } else {
                            '_'
                        }
                    })
                    .collect::<String>();
                let mut v = vec![
                    vstack(vec![
                        label("Slot Name").body().secondary().build(),
                        text_input(&slot_state)
                            .placeholder("MySlot")
                            .on_change({
                                let handle = ctx.handle();
                                move |new_text: &str| {
                                    let text = new_text.to_string();
                                    handle.update_node(move |node| {
                                        if let Widget::Custom { type_name, .. } = &mut node.widget {
                                            *type_name = text.clone();
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                    label(format!(
                        "Custom placeholder \"{preview_fn}\" (rendered via custom widget code)"
                    ))
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
                ];
                for (key, val) in properties {
                    v.push(label(format!("{key}: {val}")).caption().build());
                }
                v
            }
        }

        // ── Data ────────────────────────────────────────────────────────
        Widget::Table {
            columns,
            row_count,
            striped,
        } => {
            vec![
                integer_editor(
                    ctx,
                    "Rows",
                    *row_count as f32,
                    TABLE_ROWS.at_least(1.0),
                    |w, val| {
                        if let Widget::Table { row_count, .. } = w {
                            *row_count = val as usize;
                        }
                    },
                ),
                bool_editor(ctx, "Striped Rows", *striped, |w, val| {
                    if let Widget::Table { striped, .. } = w {
                        *striped = val;
                    }
                }),
                table_columns_editor(ctx, columns),
            ]
        }
        Widget::TreeView { items, item_icons } => {
            vec![
                string_list_editor(ctx, "Items", "tree_item", items, 0, "Item", |w, list| {
                    if let Widget::TreeView { items, item_icons } = w {
                        item_icons.truncate(list.len());
                        *items = list;
                    }
                }),
                item_icons_editor(
                    ctx,
                    "Item Icons",
                    "tree_icon",
                    items,
                    item_icons,
                    |w, idx, val| {
                        if let Widget::TreeView { items, item_icons } = w {
                            set_indexed_icon(item_icons, items.len(), idx, val);
                        }
                    },
                ),
            ]
        }
        Widget::ListView { items } => {
            vec![string_list_editor(
                ctx,
                "Items",
                "list_item",
                items,
                0,
                "Item",
                |w, list| {
                    if let Widget::ListView { items } = w {
                        *items = list;
                    }
                },
            )]
        }

        // ── Navigation ─────────────────────────────────────────────────────
        Widget::Breadcrumb {
            segments,
            separator,
        } => {
            vec![
                string_list_editor(ctx, "Segments", "crumb", segments, 1, "Page", |w, list| {
                    if let Widget::Breadcrumb { segments, .. } = w {
                        *segments = list;
                    }
                }),
                optional_text_editor(ctx, "Separator", separator.as_deref(), "/", |w, val| {
                    if let Widget::Breadcrumb { separator, .. } = w {
                        *separator = val;
                    }
                }),
            ]
        }
        Widget::MenuBar { labels } => {
            vec![string_list_editor(
                ctx,
                "Menus",
                "menubar",
                labels,
                1,
                "Menu",
                |w, list| {
                    if let Widget::MenuBar { labels } = w {
                        *labels = list;
                    }
                },
            )]
        }

        // ── Feedback ───────────────────────────────────────────────────────
        Widget::Spinner { size, label: lbl } => {
            vec![
                bindable_prop(ctx, "label", "Label", bctx, || {
                    optional_text_editor(ctx, "Label", lbl.as_deref(), "(none)", |w, val| {
                        if let Widget::Spinner { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(ctx, "size", "Size", bctx, || {
                    optional_number_editor(
                        ctx,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        (0, 1.0),
                        |w, val| {
                            if let Widget::Spinner { size, .. } = w {
                                *size = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Alert {
            message,
            title,
            variant,
        } => {
            let vi = crate::description::AlertVariant::ALL
                .iter()
                .position(|v| v == variant)
                .unwrap_or(0);
            vec![
                enum_editor(
                    ctx,
                    "Severity",
                    &["Info", "Success", "Warning", "Error"],
                    vi,
                    |w, idx| {
                        if let Widget::Alert { variant, .. } = w
                            && let Some(&v) = crate::description::AlertVariant::ALL.get(idx)
                        {
                            *variant = v;
                        }
                    },
                ),
                bindable_prop(ctx, "title", "Title", bctx, || {
                    optional_text_editor(ctx, "Title", title.as_deref(), "(none)", |w, val| {
                        if let Widget::Alert { title, .. } = w {
                            *title = val;
                        }
                    })
                }),
                bindable_prop(ctx, "message", "Message", bctx, || {
                    text_editor(ctx, "Message", message, |w, val| {
                        if let Widget::Alert { message, .. } = w {
                            *message = val;
                        }
                    })
                }),
            ]
        }
        Widget::EmptyState {
            title,
            description,
            icon,
            action_label,
        } => {
            vec![
                bindable_prop(ctx, "title", "Title", bctx, || {
                    text_editor(ctx, "Title", title, |w, val| {
                        if let Widget::EmptyState { title, .. } = w {
                            *title = val;
                        }
                    })
                }),
                bindable_prop(ctx, "description", "Description", bctx, || {
                    optional_text_editor(
                        ctx,
                        "Description",
                        description.as_deref(),
                        "(none)",
                        |w, val| {
                            if let Widget::EmptyState { description, .. } = w {
                                *description = val;
                            }
                        },
                    )
                }),
                optional_text_editor(ctx, "Icon", icon.as_deref(), "(none)", |w, val| {
                    if let Widget::EmptyState { icon, .. } = w {
                        *icon = val;
                    }
                }),
                bindable_prop(ctx, "action_label", "Action Button", bctx, || {
                    optional_text_editor(
                        ctx,
                        "Action Button",
                        action_label.as_deref(),
                        "(none)",
                        |w, val| {
                            if let Widget::EmptyState { action_label, .. } = w {
                                *action_label = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::ErrorState {
            title,
            description,
            retry_label,
        } => {
            vec![
                bindable_prop(ctx, "title", "Title", bctx, || {
                    text_editor(ctx, "Title", title, |w, val| {
                        if let Widget::ErrorState { title, .. } = w {
                            *title = val;
                        }
                    })
                }),
                bindable_prop(ctx, "description", "Description", bctx, || {
                    optional_text_editor(
                        ctx,
                        "Description",
                        description.as_deref(),
                        "(none)",
                        |w, val| {
                            if let Widget::ErrorState { description, .. } = w {
                                *description = val;
                            }
                        },
                    )
                }),
                bindable_prop(ctx, "retry_label", "Retry Button", bctx, || {
                    optional_text_editor(
                        ctx,
                        "Retry Button",
                        retry_label.as_deref(),
                        "(none)",
                        |w, val| {
                            if let Widget::ErrorState { retry_label, .. } = w {
                                *retry_label = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Skeleton { lines, shape } => {
            let si = crate::description::SkeletonShape::ALL
                .iter()
                .position(|s| s == shape)
                .unwrap_or(0);
            let mut rows = vec![enum_editor(
                ctx,
                "Shape",
                &["Text Lines", "Block", "Circle"],
                si,
                |w, idx| {
                    if let Widget::Skeleton { shape, .. } = w
                        && let Some(&s) = crate::description::SkeletonShape::ALL.get(idx)
                    {
                        *shape = s;
                    }
                },
            )];
            if matches!(shape, crate::description::SkeletonShape::Lines) {
                rows.push(integer_editor(
                    ctx,
                    "Lines",
                    *lines as f32,
                    TABLE_ROWS.at_least(1.0),
                    |w, val| {
                        if let Widget::Skeleton { lines, .. } = w {
                            *lines = (val as usize).clamp(1, 12);
                        }
                    },
                ));
            }
            rows
        }
        // ── Compound ───────────────────────────────────────────────────────
        Widget::RichLabel { text } => {
            vec![bindable_prop(ctx, "text", "Text", bctx, || {
                text_editor(ctx, "Text", text, |w, val| {
                    if let Widget::RichLabel { text } = w {
                        *text = val;
                    }
                })
            })]
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => {
            vec![
                icon_preview_row(ctx, icon_name),
                bindable_prop(ctx, "icon", "Icon", bctx, || {
                    text_editor(ctx, "Icon", icon_name, |w, val| {
                        if let Widget::IconButton { icon, .. } = w {
                            *icon = val;
                        }
                    })
                }),
                bindable_prop(ctx, "label", "Accessible Label", bctx, || {
                    text_editor(ctx, "Accessible Label", lbl, |w, val| {
                        if let Widget::IconButton { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(ctx, "size", "Size", bctx, || {
                    optional_number_editor(
                        ctx,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        (0, 1.0),
                        |w, val| {
                            if let Widget::IconButton { size, .. } = w {
                                *size = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Menu { items, item_icons } => {
            vec![
                string_list_editor(ctx, "Items", "menu_item", items, 1, "Item", |w, list| {
                    if let Widget::Menu { items, item_icons } = w {
                        item_icons.truncate(list.len());
                        *items = list;
                    }
                }),
                item_icons_editor(
                    ctx,
                    "Item Icons",
                    "menu_icon",
                    items,
                    item_icons,
                    |w, idx, val| {
                        if let Widget::Menu { items, item_icons } = w {
                            set_indexed_icon(item_icons, items.len(), idx, val);
                        }
                    },
                ),
            ]
        }

        // ── No editable properties ──────────────────────────────────────
        Widget::ZStack
        | Widget::ScrollView
        | Widget::ColorPicker
        | Widget::Toolbar
        | Widget::StatusBar => vec![],
    }
}
