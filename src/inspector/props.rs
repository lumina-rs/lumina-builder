//! Type-specific widget property editors and repeater data-binding wrappers.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use lumina::{
    AlignItems as LuminaAlignItems, Color, CursorStyle, EventResult, FontWeight, Overflow, Role,
    Style, View,
};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{self, ButtonVariant as UiButtonVariant, ControlSize, button, text_input};
use lumina_ui::{Radius, Tooltip};

use crate::description::{BadgeVariant, ButtonVariant, ImageFit, RepeaterBinding, Widget};
use crate::validation::{
    FONT_SIZE, NON_NEGATIVE, NUMBER, PRECISION, TABLE_ROWS, TEXT_AREA_ROWS, UNIT,
};

use super::helpers::{
    bool_editor, enum_editor, icon_preview_row, integer_editor, item_icons_editor, number_editor,
    number_editor_with_precision, option_index_editor, optional_number_editor,
    optional_text_editor, set_indexed_icon, string_list_editor, table_columns_editor, text_editor,
    widget_color_editor,
};
use super::{DocRef, EditorCache};

// =============================================================================
// Property Editors per Widget Type
// =============================================================================

/// Enclosing repeater context and current node's bound properties (§1.13).
pub(super) struct BindingCtx<'a> {
    pub(super) repeater: Option<&'a RepeaterBinding>,
    pub(super) bindings: &'a BTreeMap<String, String>,
}

/// Wraps a property editor with a chain-link bind toggle when the node lives
/// inside a repeater template (or already has a binding on `prop_key`).
///
/// Outside repeaters (and with no binding), returns `static_editor()` untouched.
#[allow(clippy::too_many_arguments)]
fn bindable_prop(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    prop_key: &str,
    label_text: &str,
    bctx: &BindingCtx<'_>,
    theme: &dyn lumina_ui::theme::Theme,
    static_editor: impl FnOnce() -> View,
) -> View {
    let bound_expr = bctx.bindings.get(prop_key);
    if bctx.repeater.is_none() && bound_expr.is_none() {
        return static_editor();
    }
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let caption = theme.text_style(TextTier::Caption);
    let item_var = bctx
        .repeater
        .map(|r| r.item_var.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("item");

    if let Some(expr) = bound_expr {
        let state = cache
            .borrow_mut()
            .text_state(&format!("__bind_{prop_key}__"), expr);
        let (bound_bg, bound_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.12);
        let unbind_btn = button("\u{1F517} Bound")
            .variant(UiButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(move |s| {
                s.background(bound_bg)
                    .border(1.0, bound_fg)
                    .corner_radius(Radius::Px(4.0))
                    .flex_shrink(0.0)
            })
            .on_click({
                let doc = doc.clone();
                let id = node_id.to_string();
                let key = prop_key.to_string();
                move || {
                    let key = key.clone();
                    doc.update_node(&id, move |node| {
                        node.bindings.remove(&key);
                    });
                }
            });

        let header = hstack(vec![
            label(label_text)
                .typography(body)
                .color(crate::theme::accent_ink(tc.primary, tc.surface))
                .weight(FontWeight::SemiBold)
                .build(),
            spacer().into(),
            unbind_btn,
        ])
        .align(LuminaAlignItems::Center)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

        let path_input = text_input(&state)
            .placeholder(format!("{item_var}.{prop_key}"))
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let key = prop_key.to_string();
                move |new_text: &str| {
                    let key = key.clone();
                    let val = new_text.to_string();
                    doc.update_node(&id, move |node| {
                        node.bindings.insert(key, val);
                    });
                }
            })
            .build();

        let mut col = vec![header, path_input];

        if let Some(rep) = bctx.repeater {
            let fields = rep.sample_field_names();
            if !fields.is_empty() {
                let chips: Vec<View> = fields
                    .into_iter()
                    .take(6)
                    .map(|field| {
                        let target_expr = format!("{item_var}.{field}");
                        let doc_chip = doc.clone();
                        let id_chip = node_id.to_string();
                        let key_chip = prop_key.to_string();
                        let target_clone = target_expr.clone();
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
                            .child(
                                label(&field)
                                    .typography(caption)
                                    .color(tc.text_secondary)
                                    .build(),
                            )
                            .on_click(move || {
                                let key_chip = key_chip.clone();
                                let target_clone = target_clone.clone();
                                doc_chip.update_node(&id_chip, move |node| {
                                    node.bindings.insert(key_chip, target_clone);
                                });
                            })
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

        return vstack(col).gap(Space::Xs).build().with_style(|s| {
            s.width_percent(100.0)
                .padding(Space::Xs)
                .background(tc.primary.with_alpha(0.12))
                .border(1.0, tc.primary)
                .corner_radius(Radius::Px(6.0))
        });
    }

    let default_expr = format!("{item_var}.{prop_key}");
    let bind_btn = button("\u{1F517}")
        .variant(UiButtonVariant::Ghost)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_shrink(0.0))
        .on_click({
            let doc = doc.clone();
            let id = node_id.to_string();
            let key = prop_key.to_string();
            let expr = default_expr;
            move || {
                let key = key.clone();
                let expr = expr.clone();
                doc.update_node(&id, move |node| {
                    node.bindings.insert(key, expr);
                });
            }
        });
    let bind_tip = Tooltip::new(format!("Bind {label_text} to {item_var} field"))
        .trigger(bind_btn)
        .build();

    hstack(vec![
        static_editor().with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        bind_tip,
    ])
    .align(LuminaAlignItems::Start)
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0))
}

pub(super) fn build_property_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    widget: &Widget,
    bctx: &BindingCtx<'_>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    match widget {
        // ── Layout ──────────────────────────────────────────────────────
        Widget::VStack { gap } | Widget::HStack { gap } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Gap",
                *gap,
                8.0,
                NUMBER,
                1,
                1.0,
                theme,
                |w, val| match w {
                    Widget::VStack { gap } | Widget::HStack { gap } => *gap = val,
                    _ => {}
                },
            )]
        }
        Widget::Spacer { min_size } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Min Size",
                *min_size,
                16.0,
                NON_NEGATIVE,
                1,
                1.0,
                theme,
                |w, val| {
                    if let Widget::Spacer { min_size } = w {
                        *min_size = val;
                    }
                },
            )]
        }
        Widget::RouteOutlet => {
            vec![
                label("Mounted content slot inside a Shared Shell screen. Routed screens with 'Wrap in Shared Shell' enabled render here during Preview and Export.")
                    .typography(theme.text_style(TextTier::Caption))
                    .color(theme.colors().text_secondary)
                    .wrap()
                    .build(),
            ]
        }
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => {
            vec![
                bool_editor(doc, node_id, "Vertical", *vertical, theme, |w, val| {
                    if let Widget::Divider { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Thickness",
                    *thickness,
                    1.0,
                    NON_NEGATIVE.at_least(0.5),
                    1,
                    0.5,
                    theme,
                    |w, val| {
                        if let Widget::Divider { thickness, .. } = w {
                            *thickness = val;
                        }
                    },
                ),
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Color",
                    color,
                    theme.colors().border,
                    theme,
                    |w, val| {
                        if let Widget::Divider { color, .. } = w {
                            *color = val;
                        }
                    },
                ),
            ]
        }

        // ── Containers ──────────────────────────────────────────────────
        Widget::SplitView { ratio, vertical } => {
            vec![
                number_editor_with_precision(
                    doc,
                    cache,
                    node_id,
                    "Ratio",
                    *ratio,
                    UNIT,
                    2,
                    0.05,
                    theme,
                    |w, val| {
                        if let Widget::SplitView { ratio, .. } = w {
                            *ratio = val;
                        }
                    },
                ),
                bool_editor(doc, node_id, "Vertical", *vertical, theme, |w, val| {
                    if let Widget::SplitView { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
            ]
        }
        Widget::Panel { glass } => {
            vec![optional_number_editor(
                doc,
                cache,
                node_id,
                "Glass Blur",
                *glass,
                12.0,
                NON_NEGATIVE,
                1,
                1.0,
                theme,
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
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Button { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Primary", "Secondary", "Ghost", "Danger"],
                    vi,
                    theme,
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
                bindable_prop(doc, cache, node_id, "icon", "Icon", bctx, theme, || {
                    text_editor(
                        doc,
                        cache,
                        node_id,
                        "Icon",
                        current_icon,
                        theme,
                        |w, val| {
                            if let Widget::Button { icon, .. } = w {
                                let trimmed = val.trim().to_string();
                                *icon = if trimmed.is_empty() {
                                    None
                                } else {
                                    Some(trimmed)
                                };
                            }
                        },
                    )
                }),
            ];
            editors.push(icon_preview_row(doc, current_icon, theme));
            editors
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::Checkbox { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "checked",
                    "Checked",
                    bctx,
                    theme,
                    || {
                        bool_editor(doc, node_id, "Checked", *checked, theme, |w, val| {
                            if let Widget::Checkbox { checked, .. } = w {
                                *checked = val;
                            }
                        })
                    },
                ),
            ]
        }
        Widget::Toggle { label: lbl, on } => {
            vec![
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::Toggle { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "on", "On", bctx, theme, || {
                    bool_editor(doc, node_id, "On", *on, theme, |w, val| {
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
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    options,
                    Some(*selected),
                    false,
                    theme,
                    |w, idx| {
                        if let Widget::RadioGroup { selected, .. } = w
                            && let Some(i) = idx
                        {
                            *selected = i;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Options",
                    "radio_opt",
                    options,
                    1,
                    "Option",
                    theme,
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
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        NUMBER,
                        theme,
                        |w, val| {
                            if let Widget::Slider { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "min", "Min", bctx, theme, || {
                    number_editor(doc, cache, node_id, "Min", *min, NUMBER, theme, |w, val| {
                        if let Widget::Slider { min, .. } = w {
                            *min = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "max", "Max", bctx, theme, || {
                    number_editor(doc, cache, node_id, "Max", *max, NUMBER, theme, |w, val| {
                        if let Widget::Slider { max, .. } = w {
                            *max = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "step", "Step", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::Slider { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::TextInput { placeholder, value } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                        if let Widget::TextInput { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "placeholder",
                    "Placeholder",
                    bctx,
                    theme,
                    || {
                        text_editor(
                            doc,
                            cache,
                            node_id,
                            "Placeholder",
                            placeholder,
                            theme,
                            |w, val| {
                                if let Widget::TextInput { placeholder, .. } = w {
                                    *placeholder = val;
                                }
                            },
                        )
                    },
                ),
            ]
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                        if let Widget::TextArea { value, .. } = w {
                            *value = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "placeholder",
                    "Placeholder",
                    bctx,
                    theme,
                    || {
                        text_editor(
                            doc,
                            cache,
                            node_id,
                            "Placeholder",
                            placeholder,
                            theme,
                            |w, val| {
                                if let Widget::TextArea { placeholder, .. } = w {
                                    *placeholder = val;
                                }
                            },
                        )
                    },
                ),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    rows.map(|r| r as f32),
                    3.0,
                    TEXT_AREA_ROWS.at_least(1.0),
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::TextArea { rows, .. } = w {
                            *rows = val.map(|v| v as usize);
                        }
                    },
                ),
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
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        NUMBER,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "min", "Min", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Min",
                        *min,
                        0.0,
                        NUMBER,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { min, .. } = w {
                                *min = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "max", "Max", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Max",
                        *max,
                        100.0,
                        NUMBER,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { max, .. } = w {
                                *max = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "step", "Step", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Step",
                        *step,
                        1.0,
                        NON_NEGATIVE,
                        1,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::NumberInput { step, .. } = w {
                                *step = val;
                            }
                        },
                    )
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Precision",
                    precision.map(|p| p as f32),
                    0.0,
                    PRECISION,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::NumberInput { precision, .. } = w {
                            *precision = val.map(|v| v as usize);
                        }
                    },
                ),
            ]
        }
        Widget::Select {
            options,
            selected,
            placeholder,
        } => {
            vec![
                text_editor(
                    doc,
                    cache,
                    node_id,
                    "Placeholder",
                    placeholder,
                    theme,
                    |w, val| {
                        if let Widget::Select { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    },
                ),
                option_index_editor(
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    options,
                    *selected,
                    true,
                    theme,
                    |w, idx| {
                        if let Widget::Select { selected, .. } = w {
                            *selected = idx;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Options",
                    "select_opt",
                    options,
                    1,
                    "Option",
                    theme,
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

        // ── Display ─────────────────────────────────────────────────────
        Widget::Label { text } => {
            vec![bindable_prop(
                doc,
                cache,
                node_id,
                "text",
                "Text",
                bctx,
                theme,
                || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Label { text } = w {
                            *text = val;
                        }
                    })
                },
            )]
        }
        Widget::Image {
            source,
            alt,
            fit,
            tint,
            corner_radius,
        } => {
            let fit_idx = match fit {
                None => 0usize,
                Some(ImageFit::Contain) => 1,
                Some(ImageFit::Cover) => 2,
                Some(ImageFit::Fill) => 3,
                Some(ImageFit::ScaleDown) => 4,
            };
            #[cfg(not(target_arch = "wasm32"))]
            let status = {
                let dir = doc.project_dir();
                doc.assets.borrow_mut().load_image(source, dir.as_deref())
            };
            #[cfg(target_arch = "wasm32")]
            let status = doc.assets.borrow_mut().load_image(source);

            let thumbnail = crate::assets::render_image_thumbnail(
                &status,
                source,
                *fit,
                tint.as_ref(),
                *corner_radius,
                (180.0, 96.0),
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
                let doc_browse = doc.clone();
                let nid = node_id.to_string();
                let alt_is_default = alt.is_empty() || alt == "Image";
                action_btns.push(
                    button(browse_label)
                        .key("inspector-image-browse")
                        .variant(UiButtonVariant::Secondary)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            let dir = doc_browse.project_dir();
                            let mut cfg = lumina::FileDialogConfig::new()
                                .title("Select Image")
                                .filter(lumina::FileFilter::IMAGE);
                            if let Some(ref d) = dir {
                                cfg = cfg.directory(d.clone());
                            }
                            if let Some(picked) = lumina::FileDialog::open_file(cfg) {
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
                                        let max_extent = doc_browse
                                            .project
                                            .get_untracked()
                                            .screens
                                            .get(doc_browse.active_screen.get_untracked())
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
                                        doc_browse.update_node(&nid, move |n| {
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
                                        doc_browse
                                            .assets_revision
                                            .update(|r| *r = r.wrapping_add(1));
                                    }
                                    Err(err) => {
                                        doc_browse.toasts.show(
                                            lumina_ui::widgets::toast(err)
                                                .variant(lumina_ui::widgets::ToastVariant::Error),
                                            std::time::Duration::from_secs(4),
                                        );
                                    }
                                }
                            }
                        }),
                );
            }
            if !source.is_empty() {
                let doc_clear = doc.clone();
                let nid = node_id.to_string();
                action_btns.push(
                    button("Clear")
                        .variant(UiButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .theme(theme)
                        .build()
                        .on_click(move || {
                            doc_clear.update_node(&nid, |n| {
                                if let Widget::Image { source, .. } = &mut n.widget {
                                    source.clear();
                                }
                            });
                        }),
                );
            }
            let preview_block = vstack(vec![
                thumbnail,
                hstack(action_btns)
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build(),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0));

            vec![
                preview_block,
                text_editor(doc, cache, node_id, "Source", source, theme, |w, val| {
                    if let Widget::Image { source, .. } = w {
                        *source = val;
                    }
                }),
                text_editor(doc, cache, node_id, "Alt Text", alt, theme, |w, val| {
                    if let Widget::Image { alt, .. } = w {
                        *alt = val;
                    }
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Fit",
                    &["Default", "Contain", "Cover", "Fill", "Scale Down"],
                    fit_idx,
                    theme,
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
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Tint",
                    tint,
                    Color::WHITE,
                    theme,
                    |w, val| {
                        if let Widget::Image { tint, .. } = w {
                            *tint = val;
                        }
                    },
                ),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Corner Radius",
                    *corner_radius,
                    8.0,
                    NON_NEGATIVE,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::Image { corner_radius, .. } = w {
                            *corner_radius = val;
                        }
                    },
                ),
            ]
        }
        Widget::Icon { name, size, color } => {
            vec![
                icon_preview_row(doc, name, theme),
                text_editor(doc, cache, node_id, "Name", name, theme, |w, val| {
                    if let Widget::Icon { name, .. } = w {
                        *name = val;
                    }
                }),
                optional_number_editor(
                    doc,
                    cache,
                    node_id,
                    "Size",
                    *size,
                    24.0,
                    FONT_SIZE,
                    0,
                    1.0,
                    theme,
                    |w, val| {
                        if let Widget::Icon { size, .. } = w {
                            *size = val;
                        }
                    },
                ),
                widget_color_editor(
                    doc,
                    cache,
                    node_id,
                    "Color",
                    color,
                    theme.colors().text,
                    theme,
                    |w, val| {
                        if let Widget::Icon { color, .. } = w {
                            *color = val;
                        }
                    },
                ),
            ]
        }
        Widget::Tabs { labels, active } => {
            vec![
                option_index_editor(
                    doc,
                    cache,
                    node_id,
                    "Active Tab",
                    labels,
                    Some(*active),
                    false,
                    theme,
                    |w, idx| {
                        if let Widget::Tabs { active, .. } = w
                            && let Some(i) = idx
                        {
                            *active = i;
                        }
                    },
                ),
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Tabs",
                    "tab",
                    labels,
                    1,
                    "Tab",
                    theme,
                    |w, list| {
                        if let Widget::Tabs { labels, active } = w {
                            *labels = list;
                            if !labels.is_empty() && *active >= labels.len() {
                                *active = labels.len() - 1;
                            }
                        }
                    },
                ),
            ]
        }
        Widget::ProgressBar { value, label: lbl } => {
            vec![
                bindable_prop(doc, cache, node_id, "value", "Value", bctx, theme, || {
                    number_editor_with_precision(
                        doc,
                        cache,
                        node_id,
                        "Value",
                        *value,
                        UNIT,
                        2,
                        0.05,
                        theme,
                        |w, val| {
                            if let Widget::ProgressBar { value, .. } = w {
                                *value = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    optional_text_editor(
                        doc,
                        cache,
                        node_id,
                        "Label",
                        lbl.as_deref(),
                        "(none)",
                        theme,
                        |w, val| {
                            if let Widget::ProgressBar { label, .. } = w {
                                *label = val;
                            }
                        },
                    )
                }),
            ]
        }
        Widget::Badge { text, variant } => {
            let vi = match variant {
                BadgeVariant::Default => 0usize,
                BadgeVariant::Success => 1,
                BadgeVariant::Warning => 2,
                BadgeVariant::Error => 3,
            };
            vec![
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Badge { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Default", "Success", "Warning", "Error"],
                    vi,
                    theme,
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
                bindable_prop(doc, cache, node_id, "text", "Text", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::Chip { text, .. } = w {
                            *text = val;
                        }
                    })
                }),
                bindable_prop(
                    doc,
                    cache,
                    node_id,
                    "selected",
                    "Selected",
                    bctx,
                    theme,
                    || {
                        bool_editor(doc, node_id, "Selected", *selected, theme, |w, val| {
                            if let Widget::Chip { selected, .. } = w {
                                *selected = val;
                            }
                        })
                    },
                ),
            ]
        }

        // ── Custom (§1.12) ───────────────────────────────────────────────
        Widget::Custom {
            type_name,
            properties,
        } => {
            let tc = theme.colors();
            let body = theme.text_style(TextTier::Body);
            let small = theme.text_style(TextTier::Caption);
            let manifest = doc.custom_widgets.borrow().get(type_name).cloned();

            if let Some(manifest) = manifest {
                let mut v = vec![
                    label(format!("{} ({})", manifest.name, manifest.constructor))
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ];
                for (prop_key, prop_def) in &manifest.properties {
                    let stored = properties.get(prop_key);
                    let key_owned = prop_key.clone();
                    let editor =
                        bindable_prop(doc, cache, node_id, prop_key, prop_key, bctx, theme, || {
                            match prop_def {
                                crate::custom_widgets::CustomPropDef::F32 {
                                    min,
                                    max,
                                    step,
                                    ..
                                } => {
                                    let cur = prop_def.f32_value(stored);
                                    let num_state = cache
                                        .borrow_mut()
                                        .number_state(&format!("__custom_{prop_key}__"), cur);
                                    let lo = min.unwrap_or(NUMBER.min);
                                    let hi = max.unwrap_or(NUMBER.max);
                                    let st = step.unwrap_or(1.0);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        widgets::number_input(&num_state)
                                            .range(lo, hi)
                                            .step(st)
                                            .on_change(move |val: f32| {
                                                let k = k.clone();
                                                doc.update_node(&id, move |node| {
                                                    if let Widget::Custom { properties, .. } =
                                                        &mut node.widget
                                                    {
                                                        properties
                                                            .insert(k, serde_json::json!(val));
                                                    }
                                                });
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                                crate::custom_widgets::CustomPropDef::Bool { .. } => {
                                    let cur = prop_def.bool_value(stored);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    let next_val = !cur;
                                    widgets::checkbox(cur, prop_key).build().on_click_event(
                                        move |_| {
                                            let k = k.clone();
                                            doc.update_node(&id, move |node| {
                                                if let Widget::Custom { properties, .. } =
                                                    &mut node.widget
                                                {
                                                    properties.insert(
                                                        k,
                                                        serde_json::Value::Bool(next_val),
                                                    );
                                                }
                                            });
                                            EventResult::Consume
                                        },
                                    )
                                }
                                crate::custom_widgets::CustomPropDef::Enum { options, .. } => {
                                    let cur_str = prop_def.string_value(stored);
                                    let cur_idx =
                                        options.iter().position(|o| o == &cur_str).unwrap_or(0);
                                    let sig = cache
                                        .borrow_mut()
                                        .enum_signal(&format!("__custom_{prop_key}__"), cur_idx);
                                    let open = cache
                                        .borrow_mut()
                                        .bool_signal(&format!("__custom_{prop_key}_open__"), false);
                                    let opt_refs: Vec<&str> =
                                        options.iter().map(String::as_str).collect();
                                    let opts_cloned = options.clone();
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        widgets::select(&opt_refs, &sig, &open)
                                            .on_change(move |idx: usize, _lbl: &str| {
                                                if let Some(opt) = opts_cloned.get(idx).cloned() {
                                                    let k = k.clone();
                                                    doc.update_node(&id, move |node| {
                                                        if let Widget::Custom {
                                                            properties, ..
                                                        } = &mut node.widget
                                                        {
                                                            properties.insert(
                                                                k,
                                                                serde_json::Value::String(opt),
                                                            );
                                                        }
                                                    });
                                                }
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                                crate::custom_widgets::CustomPropDef::String { .. } => {
                                    let cur = prop_def.string_value(stored);
                                    let ts = cache
                                        .borrow_mut()
                                        .text_state(&format!("__custom_{prop_key}__"), &cur);
                                    let doc = doc.clone();
                                    let id = node_id.to_string();
                                    let k = key_owned.clone();
                                    vstack(vec![
                                        label(prop_key)
                                            .typography(body)
                                            .color(tc.text_secondary)
                                            .build(),
                                        text_input(&ts)
                                            .on_change(move |new_text: &str| {
                                                let k = k.clone();
                                                let text = new_text.to_string();
                                                doc.update_node(&id, move |node| {
                                                    if let Widget::Custom { properties, .. } =
                                                        &mut node.widget
                                                    {
                                                        properties.insert(
                                                            k,
                                                            serde_json::Value::String(text),
                                                        );
                                                    }
                                                });
                                            })
                                            .build(),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                }
                            }
                        });
                    v.push(editor);
                }
                v
            } else {
                // Slot (no matching manifest) — editable slot name + slots.rs preview.
                let slot_state = cache
                    .borrow_mut()
                    .text_state("__custom_slot_name__", type_name);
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
                        label("Slot Name")
                            .typography(body)
                            .color(tc.text_secondary)
                            .build(),
                        text_input(&slot_state)
                            .placeholder("MySlot")
                            .on_change({
                                let doc = doc.clone();
                                let id = node_id.to_string();
                                move |new_text: &str| {
                                    let text = new_text.to_string();
                                    doc.update_node(&id, move |node| {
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
                    label(format!("Exports as slots::{preview_fn}(state)"))
                        .typography(small)
                        .color(tc.text_tertiary)
                        .build(),
                ];
                for (key, val) in properties {
                    v.push(
                        label(format!("{key}: {val}"))
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                    );
                }
                v
            }
        }

        // ── Data ────────────────────────────────────────────────────────
        Widget::Table { columns, row_count } => {
            vec![
                integer_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    *row_count as f32,
                    TABLE_ROWS.at_least(1.0),
                    theme,
                    |w, val| {
                        if let Widget::Table { row_count, .. } = w {
                            *row_count = val as usize;
                        }
                    },
                ),
                table_columns_editor(doc, cache, node_id, columns, theme),
            ]
        }
        Widget::TreeView { items, item_icons } => {
            vec![
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Items",
                    "tree_item",
                    items,
                    0,
                    "Item",
                    theme,
                    |w, list| {
                        if let Widget::TreeView { items, item_icons } = w {
                            item_icons.truncate(list.len());
                            *items = list;
                        }
                    },
                ),
                item_icons_editor(
                    doc,
                    cache,
                    node_id,
                    "Item Icons",
                    "tree_icon",
                    items,
                    item_icons,
                    theme,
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
                doc,
                cache,
                node_id,
                "Items",
                "list_item",
                items,
                0,
                "Item",
                theme,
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
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Segments",
                    "crumb",
                    segments,
                    1,
                    "Page",
                    theme,
                    |w, list| {
                        if let Widget::Breadcrumb { segments, .. } = w {
                            *segments = list;
                        }
                    },
                ),
                optional_text_editor(
                    doc,
                    cache,
                    node_id,
                    "Separator",
                    separator.as_deref(),
                    "/",
                    theme,
                    |w, val| {
                        if let Widget::Breadcrumb { separator, .. } = w {
                            *separator = val;
                        }
                    },
                ),
            ]
        }
        Widget::MenuBar { labels } => {
            vec![string_list_editor(
                doc,
                cache,
                node_id,
                "Menus",
                "menubar",
                labels,
                1,
                "Menu",
                theme,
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
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    optional_text_editor(
                        doc,
                        cache,
                        node_id,
                        "Label",
                        lbl.as_deref(),
                        "(none)",
                        theme,
                        |w, val| {
                            if let Widget::Spinner { label, .. } = w {
                                *label = val;
                            }
                        },
                    )
                }),
                bindable_prop(doc, cache, node_id, "size", "Size", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        0,
                        1.0,
                        theme,
                        |w, val| {
                            if let Widget::Spinner { size, .. } = w {
                                *size = val;
                            }
                        },
                    )
                }),
            ]
        }
        // ── Compound ───────────────────────────────────────────────────────
        Widget::RichLabel { text } => {
            vec![bindable_prop(
                doc,
                cache,
                node_id,
                "text",
                "Text",
                bctx,
                theme,
                || {
                    text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                        if let Widget::RichLabel { text } = w {
                            *text = val;
                        }
                    })
                },
            )]
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => {
            vec![
                icon_preview_row(doc, icon_name, theme),
                bindable_prop(doc, cache, node_id, "icon", "Icon", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Icon", icon_name, theme, |w, val| {
                        if let Widget::IconButton { icon, .. } = w {
                            *icon = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "label", "Label", bctx, theme, || {
                    text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                        if let Widget::IconButton { label, .. } = w {
                            *label = val;
                        }
                    })
                }),
                bindable_prop(doc, cache, node_id, "size", "Size", bctx, theme, || {
                    optional_number_editor(
                        doc,
                        cache,
                        node_id,
                        "Size",
                        *size,
                        20.0,
                        FONT_SIZE,
                        0,
                        1.0,
                        theme,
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
                string_list_editor(
                    doc,
                    cache,
                    node_id,
                    "Items",
                    "menu_item",
                    items,
                    1,
                    "Item",
                    theme,
                    |w, list| {
                        if let Widget::Menu { items, item_icons } = w {
                            item_icons.truncate(list.len());
                            *items = list;
                        }
                    },
                ),
                item_icons_editor(
                    doc,
                    cache,
                    node_id,
                    "Item Icons",
                    "menu_icon",
                    items,
                    item_icons,
                    theme,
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
