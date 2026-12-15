//! Reusable inspector field editors: text, numeric, enum, boolean, color, icon, string list, and table column editors.

use lumina::{AlignItems, AlignItems as LuminaAlignItems, Color, EventResult, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, SelectOption, button, select_items, select_option,
    text_input,
};

use crate::description::{ColorValue, TableColumnDef, Widget};
use crate::validation::{Bounds, NON_NEGATIVE};

use super::NodeEditorCtx;

/// Compact vector close/remove icon button (never a text `"×"` glyph).
pub(super) fn close_icon_btn(
    label: impl Into<String>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    widgets::icon_button(lumina_ui::WidgetIcons::builtin().close, label)
        .size(12.0)
        .color(theme.colors().text_secondary)
        .theme(theme)
        .build()
}

/// Live preview row for an icon reference + quick button to open the Icon Browser.
pub(super) fn icon_preview_row(ctx: NodeEditorCtx<'_>, icon_name: &str) -> View {
    let tc = ctx.theme.colors();
    let trimmed = icon_name.trim();
    let resolved_label = if trimmed.is_empty() {
        "No icon".to_string()
    } else {
        match ctx.doc.assets.borrow().icons.resolve(trimmed) {
            Some(res) => format!("{} \u{00b7} {}", res.set_label(), trimmed),
            None => format!("Glyph fallback: {trimmed}"),
        }
    };

    let mut row_children: Vec<View> = Vec::new();
    let badge_preview = if trimmed.is_empty() {
        View::new().style(
            Style::new()
                .size(24.0, 24.0)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Sm)
                .flex_shrink(0.0),
        )
    } else {
        let store = ctx.doc.assets.borrow();
        View::new()
            .style(
                Style::new()
                    .size(24.0, 24.0)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .justify(lumina::JustifyContent::Center)
                    .align(LuminaAlignItems::Center)
                    .flex_shrink(0.0),
            )
            .child(crate::assets::render_icon_by_name(
                &store.icons,
                trimmed,
                16.0,
                tc.text,
            ))
    };
    row_children.push(badge_preview);
    row_children.push(
        label(&resolved_label)
            .typography(ctx.theme.text_style(TextTier::Caption))
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
    );
    if let Some(ref open_cb) = ctx.doc.on_open_icon_browser {
        let cb = open_cb.clone();
        row_children.push(
            button("Icons")
                .variant(UiButtonVariant::Secondary)
                .theme(ctx.theme)
                .build()
                .on_click(move || cb()),
        );
    }

    hstack(row_children)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Updates an indexed per-item icon slot, pruning trailing `None`s so JSON stays clean.
pub(super) fn set_indexed_icon(
    item_icons: &mut Vec<Option<String>>,
    item_count: usize,
    idx: usize,
    val: String,
) {
    if idx >= item_count {
        return;
    }
    if item_icons.len() < item_count {
        item_icons.resize(item_count, None);
    }
    let trimmed = val.trim().to_string();
    item_icons[idx] = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    };
    while item_icons.last().is_some_and(Option::is_none) {
        item_icons.pop();
    }
}

/// Compact per-item icon editor for `Menu` and `TreeView` items (§2.2).
pub(super) fn item_icons_editor(
    ctx: NodeEditorCtx<'_>,
    title: &str,
    key_prefix: &str,
    items: &[String],
    item_icons: &[Option<String>],
    setter: impl Fn(&mut Widget, usize, String) + Clone + 'static,
) -> View {
    let tc = ctx.theme.colors();
    let caption = ctx.theme.text_style(TextTier::Caption);
    let mut rows: Vec<View> = Vec::with_capacity(items.len() + 1);

    let mut header_children = vec![
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
    ];
    if let Some(ref open_cb) = ctx.doc.on_open_icon_browser {
        let cb = open_cb.clone();
        header_children.push(
            button("Browse")
                .variant(UiButtonVariant::Ghost)
                .theme(ctx.theme)
                .build()
                .on_click(move || cb()),
        );
    }
    rows.push(
        hstack(header_children)
            .gap(Space::Xs)
            .align(LuminaAlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    );

    for (idx, item_label) in items.iter().enumerate() {
        let current = item_icons.get(idx).and_then(|o| o.as_deref()).unwrap_or("");
        let field_key = format!("{key_prefix}_{idx}");
        let state = ctx.text_state(&field_key, current);
        let preview = if current.trim().is_empty() {
            View::new().style(
                Style::new()
                    .size(18.0, 18.0)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .flex_shrink(0.0),
            )
        } else {
            let store = ctx.doc.assets.borrow();
            View::new()
                .style(
                    Style::new()
                        .size(18.0, 18.0)
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .justify(lumina::JustifyContent::Center)
                        .align(LuminaAlignItems::Center)
                        .flex_shrink(0.0),
                )
                .child(crate::assets::render_icon_by_name(
                    &store.icons,
                    current,
                    12.0,
                    tc.text,
                ))
        };
        let handle = ctx.handle();
        let setter_clone = setter.clone();
        let input = text_input(&state)
            .placeholder(format!("Icon for {item_label}"))
            .theme(ctx.theme)
            .on_change(move |val| {
                let s = setter_clone.clone();
                let owned = val.to_string();
                handle.update_node(move |n| s(&mut n.widget, idx, owned));
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        rows.push(
            hstack(vec![preview, input])
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

// =============================================================================
// Editor Helpers
// =============================================================================

/// Optional numeric property editor: shows `NumberInput` + reset (`×`) when
/// `Some`, or a muted `"Default"` + `"+ Set"` button when `None` so optional
/// properties are never hidden from the user.
pub(super) fn optional_number_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: Option<f32>,
    default_seed: f32,
    bounds: Bounds,
    precision_step: (usize, f32),
    updater: fn(&mut Widget, Option<f32>),
) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();
    let (precision, step) = precision_step;

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    if let Some(val) = value {
        let state = ctx.number_state(label_text, val);
        let input = widgets::number_input(&state)
            .range(bounds.min, bounds.max)
            .precision(precision)
            .step(step)
            .on_change({
                let handle = ctx.handle();
                move |new_val: f32| {
                    handle.update_node(move |node| {
                        updater(&mut node.widget, Some(new_val));
                    });
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let reset = close_icon_btn(format!("Clear {label_text}"), ctx.theme).on_click_event({
            let handle = ctx.handle();
            move |_| {
                handle.update_node(move |node| {
                    updater(&mut node.widget, None);
                });
                EventResult::Consume
            }
        });
        let row = hstack(vec![input, reset])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
        vstack(vec![lbl, row]).gap(Space::Xs).build()
    } else {
        let set_btn = widgets::button("+ Set")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_node(move |node| {
                        updater(&mut node.widget, Some(default_seed));
                    });
                    EventResult::Consume
                }
            });
        hstack(vec![
            lbl,
            spacer().into(),
            label("Default")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            set_btn,
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center))
    }
}

/// Optional text property editor — empty string stores `None`, non-empty stores `Some`.
pub(super) fn optional_text_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: Option<&str>,
    placeholder: &str,
    updater: fn(&mut Widget, Option<String>),
) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let tc = ctx.theme.colors();
    let state = ctx.text_state(&format!("__opt_text_{label_text}__"), value.unwrap_or(""));

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .placeholder(placeholder)
        .on_change({
            let handle = ctx.handle();
            move |new_text: &str| {
                let opt = if new_text.is_empty() {
                    None
                } else {
                    Some(new_text.to_string())
                };
                handle.update_node(move |node| {
                    updater(&mut node.widget, opt);
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Optional color property editor for widget-specific color fields (e.g., Divider, Icon).
pub(super) fn widget_color_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    updater: fn(&mut Widget, Option<ColorValue>),
) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();

    let proj_snap = ctx.doc.project.get_untracked();
    let resolved_tokens = crate::tokens::ResolvedTokens::from_project(
        &proj_snap,
        crate::theme_editor::ThemePole::Light,
    );
    let color = value
        .as_ref()
        .and_then(|c| c.resolve(&resolved_tokens))
        .unwrap_or(default);
    let key = format!("__widget_color_{label_text}__");
    let swatch_state = ctx.swatch_state(&key, color);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let handle = ctx.handle();
            move |c: Color| {
                let cv = ColorValue::from_color(c);
                handle.update_node(move |node| {
                    updater(&mut node.widget, Some(cv.clone()));
                });
            }
        })
        .build();

    let value_label = match value {
        Some(cv) => label(&cv.0).typography(small).color(tc.text).build(),
        None => label("Default")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    };

    let mut row_children = vec![picker, value_label, spacer().into()];
    if value.is_some() {
        let clear = widgets::button("Clear")
            .variant(widgets::ButtonVariant::Ghost)
            .theme(ctx.theme)
            .build()
            .on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_node(move |node| updater(&mut node.widget, None));
                    EventResult::Consume
                }
            });
        row_children.push(clear);
    }

    let row = hstack(row_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Dropdown selecting an index from a widget's dynamic string options list
/// (used by `Select::selected`, `RadioGroup::selected`, and `Tabs::active`).
pub(super) fn option_index_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    items: &[String],
    current: Option<usize>,
    allow_none: bool,
    updater: fn(&mut Widget, Option<usize>),
) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let tc = ctx.theme.colors();

    let selected_slot = if allow_none {
        match current {
            None => 0usize,
            Some(i) if i < items.len() => i + 1,
            Some(_) => 0,
        }
    } else {
        current
            .map(|i| i.min(items.len().saturating_sub(1)))
            .unwrap_or(0)
    };

    let sig = ctx.enum_signal(&format!("__opt_idx_{label_text}__"), selected_slot);
    let open = ctx.open_signal(&format!("__opt_idx_open_{label_text}__"));

    let mut select_opts: Vec<SelectOption> = Vec::new();
    if allow_none {
        let handle = ctx.handle();
        select_opts.push(select_option("None").on_select(move || {
            handle.update_node(move |node| updater(&mut node.widget, None));
        }));
    }
    for (i, text) in items.iter().enumerate() {
        let display = if text.is_empty() {
            format!("Item {}", i + 1)
        } else {
            text.clone()
        };
        let handle = ctx.handle();
        select_opts.push(select_option(&display).on_select(move || {
            handle.update_node(move |node| updater(&mut node.widget, Some(i)));
        }));
    }

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let sel = select_items(&select_opts, &sig, &open)
        .theme(ctx.theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Editable list of string items (add, edit in place, remove) for Select,
/// RadioGroup, Tabs, Breadcrumb, MenuBar, Menu, TreeView, and ListView.
pub(super) fn string_list_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    cache_prefix: &str,
    items: &[String],
    min_items: usize,
    new_item_prefix: &str,
    updater: fn(&mut Widget, Vec<String>),
) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();

    let header = hstack(vec![
        label(label_text)
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        label(format!("{}", items.len()))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    let mut rows: Vec<View> = vec![header];
    let can_remove = items.len() > min_items;
    let items_owned: Vec<String> = items.to_vec();

    for (i, item) in items.iter().enumerate() {
        let state = ctx.text_state(&format!("__list_{cache_prefix}_{i}__"), item);
        let input = text_input(&state)
            .on_change({
                let handle = ctx.handle();
                let snapshot = items_owned.clone();
                move |new_text: &str| {
                    let mut next = snapshot.clone();
                    if let Some(slot) = next.get_mut(i) {
                        *slot = new_text.to_string();
                    }
                    handle.update_node(move |node| updater(&mut node.widget, next));
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let mut row_children = vec![input];
        if can_remove {
            let remove = close_icon_btn("Remove option", ctx.theme).on_click_event({
                let handle = ctx.handle();
                let snapshot = items_owned.clone();
                move |_| {
                    let mut next = snapshot.clone();
                    if i < next.len() {
                        next.remove(i);
                    }
                    handle.update_node(move |node| updater(&mut node.widget, next));
                    EventResult::Consume
                }
            });
            row_children.push(remove);
        }

        rows.push(
            hstack(row_children)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(AlignItems::Center)),
        );
    }

    let add_label = format!("+ Add {new_item_prefix}");
    let add_btn = widgets::button(add_label)
        .variant(widgets::ButtonVariant::Ghost)
        .build()
        .on_click_event({
            let handle = ctx.handle();
            let snapshot = items_owned;
            let prefix = new_item_prefix.to_string();
            move |_| {
                let mut next = snapshot.clone();
                let n = next.len() + 1;
                next.push(format!("{prefix} {n}"));
                handle.update_node(move |node| updater(&mut node.widget, next));
                EventResult::Consume
            }
        });
    rows.push(add_btn);

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Editable Table columns list (header text + pixel width + add/remove).
pub(super) fn table_columns_editor(ctx: NodeEditorCtx<'_>, columns: &[TableColumnDef]) -> View {
    let body = ctx.theme.text_style(TextTier::Body);
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();

    let header = hstack(vec![
        label("Columns")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        label(format!("{}", columns.len()))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    let mut rows: Vec<View> = vec![header];
    let cols_owned: Vec<TableColumnDef> = columns.to_vec();

    for (i, col) in columns.iter().enumerate() {
        let h_state = ctx.text_state(&format!("__tbl_col_h_{i}__"), &col.header);
        let w_state = ctx.number_state(&format!("__tbl_col_w_{i}__"), col.width);

        let h_input = text_input(&h_state)
            .placeholder("Header")
            .on_change({
                let handle = ctx.handle();
                move |new_text: &str| {
                    let text = new_text.to_string();
                    handle.update_node(move |node| {
                        if let Widget::Table { columns, .. } = &mut node.widget
                            && let Some(c) = columns.get_mut(i)
                        {
                            c.header = text;
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let w_input = widgets::number_input(&w_state)
            .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
            .step(10.0)
            .on_change({
                let handle = ctx.handle();
                move |val: f32| {
                    handle.update_node(move |node| {
                        if let Widget::Table { columns, .. } = &mut node.widget
                            && let Some(c) = columns.get_mut(i)
                        {
                            c.width = val;
                        }
                    });
                }
            })
            .build()
            .with_style(|s| s.width(68.0).flex_shrink(0.0));

        let remove = close_icon_btn("Remove column", ctx.theme).on_click_event({
            let handle = ctx.handle();
            move |_| {
                handle.update_node(move |node| {
                    if let Widget::Table { columns, .. } = &mut node.widget
                        && i < columns.len()
                    {
                        columns.remove(i);
                    }
                });
                EventResult::Consume
            }
        });

        rows.push(
            hstack(vec![h_input, w_input, remove])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(AlignItems::Center)),
        );
    }

    let next_n = cols_owned.len() + 1;
    let add_btn = widgets::button("+ Add Column")
        .variant(widgets::ButtonVariant::Ghost)
        .build()
        .on_click_event({
            let handle = ctx.handle();
            move |_| {
                handle.update_node(move |node| {
                    if let Widget::Table { columns, .. } = &mut node.widget {
                        columns.push(TableColumnDef::new(&format!("Column {next_n}"), 120.0));
                    }
                });
                EventResult::Consume
            }
        });
    rows.push(add_btn);

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Text property editor — uses cached TextFieldState so focus persists.
pub(super) fn text_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: &str,
    updater: fn(&mut Widget, String),
) -> View {
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();
    let state = ctx.text_state(label_text, value);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .on_change({
            let handle = ctx.handle();
            let coalesce_key = format!("text:{}:{label_text}", ctx.node_id);
            move |new_text: &str| {
                let text = new_text.to_string();
                handle.update_node_coalesced(&coalesce_key, move |node| {
                    updater(&mut node.widget, text.clone());
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Numeric property editor — uses cached NumberInputState so value persists.
/// The field clamps what is typed to `bounds`, the range the project may
/// hold for this property.
pub(super) fn number_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    updater: fn(&mut Widget, f32),
) -> View {
    number_editor_with_precision(ctx, label_text, value, bounds, 1, 1.0, updater)
}

/// Integer property editor (`precision(0)`, `step(1.0)`).
pub(super) fn integer_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    updater: fn(&mut Widget, f32),
) -> View {
    number_editor_with_precision(ctx, label_text, value, bounds, 0, 1.0, updater)
}

pub(super) fn number_editor_with_precision(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    precision: usize,
    step: f32,
    updater: fn(&mut Widget, f32),
) -> View {
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();
    let state = ctx.number_state(label_text, value);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = widgets::number_input(&state)
        .range(bounds.min, bounds.max)
        .precision(precision)
        .step(step)
        .on_change({
            let handle = ctx.handle();
            move |new_val: f32| {
                handle.update_node(move |node| {
                    updater(&mut node.widget, new_val);
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Enum property editor — uses cached Signal for select dropdown state.
pub(super) fn enum_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    options: &[&str],
    current: usize,
    updater: fn(&mut Widget, usize),
) -> View {
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();
    let sig = ctx.enum_signal(label_text, current);
    let open = ctx.open_signal(&format!("{label_text}_open"));

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let sel = widgets::select(options, &sig, &open)
        .on_change({
            let handle = ctx.handle();
            move |idx: usize, _label: &str| {
                handle.update_node(move |node| {
                    updater(&mut node.widget, idx);
                });
            }
        })
        .build();

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Boolean property editor — real checkbox widget with click-to-toggle.
pub(super) fn bool_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: bool,
    updater: fn(&mut Widget, bool),
) -> View {
    widgets::checkbox(value, label_text)
        .build()
        .on_click_event({
            let handle = ctx.handle();
            let new_val = !value;
            move |_| {
                handle.update_node(move |node| {
                    updater(&mut node.widget, new_val);
                });
                EventResult::Consume
            }
        })
}

// =============================================================================
// Name Editor
// =============================================================================

/// Widget name editor — text input at the top of the inspector.
pub(super) fn name_editor(ctx: NodeEditorCtx<'_>, current_name: &str) -> View {
    let small = ctx.theme.text_style(TextTier::Caption);
    let tc = ctx.theme.colors();
    let state = ctx.text_state("__name__", current_name);

    let lbl = label("Name")
        .typography(small)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .placeholder("(unnamed)")
        .on_change({
            let handle = ctx.handle();
            let coalesce_key = format!("name:{}", ctx.node_id);
            move |new_text: &str| {
                let name = if new_text.is_empty() {
                    None
                } else {
                    Some(new_text.to_string())
                };
                handle.update_node_coalesced(&coalesce_key, move |node| node.name = name);
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}
