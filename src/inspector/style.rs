//! Style override editors: layout sizing, edges, colors, borders, typography, materials, and shadows.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{AlignItems as LuminaAlignItems, Color, EventResult, Signal, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, ControlSize, SelectOption, disclosure_group_controlled,
    select_items, select_option,
};

use crate::description::{
    AlignItems, BorderColors, ColorValue, Dimension, Edges, FontWeight as DescFontWeight,
    JustifyContent, MaterialDef, MaterialPreset, MaterialRef, NodeStyle, Project,
    TextTier as DescTextTier, Widget,
};
use crate::edit;
use crate::materials::unique_material_name;
use crate::validation::{Bounds, FONT_SIZE, NON_NEGATIVE, NUMBER, UNIT};

use super::helpers::close_icon_btn;
use super::{DocRef, EditMaterialCallback, EditorCache};

// =============================================================================
// Style Override Editors
// =============================================================================

/// Builds a slider+number_input row for an optional style property.
///
/// `slider_range` sets the ergonomic drag track; `bounds` enforces the actual
/// validation limit on typed/stepped input so values past the slider track
/// (e.g. pill/circle corner radii) stay editable. When `value` is `Some`, a
/// compact reset button clears the override back to `None` so explicit `0.0`
/// remains distinct from theme default.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
pub(super) fn slider_row(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    cache_key: &str,
    slider_key: &str,
    value: Option<f32>,
    default_value: f32,
    slider_range: (f32, f32),
    bounds: Bounds,
    precision: usize,
    extra_action: Option<View>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<f32>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let (slider_min, slider_max) = slider_range;
    let num = cache
        .borrow_mut()
        .number_state(cache_key, value.unwrap_or(default_value));
    let sig = num.signal();

    let mut header_items = vec![
        label(label_text)
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
    ];
    if let Some(action) = extra_action {
        header_items.push(action);
    }
    if value.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {label_text}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| {
                        updater(style, None);
                    });
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let s = widgets::slider(&sig)
        .key(slider_key)
        .range(slider_min, slider_max)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                doc.update_style(&id, move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = widgets::number_input(&num)
        .size(ControlSize::Small)
        .range(bounds.min, bounds.max)
        .step(if precision == 0 {
            1.0
        } else {
            0.1_f32.powi(precision as i32)
        })
        .precision(precision)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                let val = val.clamp(bounds.min, bounds.max);
                doc.update_style(&id, move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .with_style(|s| s.width(76.0).flex_shrink(0.0));

    let row = hstack(vec![s, ni])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));
    vstack(vec![header, row]).gap(Space::Xs).build()
}

/// Dimension editor — mode select (Default/Auto/Px/%) + number input for value.
///
/// Uses `select_items` with per-item `on_select` closures so each option
/// carries its own write action. No index mapping.
pub(super) fn dimension_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Dimension>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Dimension>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let (mode_idx, num_val) = match value {
        None => (0usize, 0.0),
        Some(Dimension::Auto) => (1, 0.0),
        Some(Dimension::Px(v)) => (2, *v),
        Some(Dimension::Percent(v)) => (3, *v),
    };

    let mode_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__dim_mode_{label_text}__"), mode_idx);
    let open_sig = cache
        .borrow_mut()
        .bool_signal(&format!("__dim_open_{label_text}__"), false);
    let val_num = cache
        .borrow_mut()
        .number_state(&format!("__dim_val_{label_text}__"), num_val);
    let val_sig = val_num.signal();

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    // Build per-item on_select actions — each captures val_sig so switching to
    // Px or % carries the current value (seeding 100% if switching to % from 0
    // so the widget doesn't collapse to 0% width/height).
    let make_option =
        |name: &str, seed_if_zero: f32, dim_fn: fn(f32) -> Option<Dimension>| -> SelectOption {
            select_option(name).on_select({
                let doc = doc.clone();
                let id = node_id.to_string();
                let vs = val_sig.clone();
                move || {
                    let raw = vs.get_untracked();
                    let v = if raw.abs() < 0.001 && seed_if_zero > 0.0 {
                        seed_if_zero
                    } else {
                        raw
                    };
                    let dim = dim_fn(v);
                    let id = id.clone();
                    doc.update_style(&id, move |style| updater(style, dim));
                }
            })
        };

    let options = vec![
        select_option("Default").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| updater(style, None));
            }
        }),
        select_option("Auto").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| {
                    updater(style, Some(Dimension::Auto));
                });
            }
        }),
        make_option("Px", 0.0, |v| Some(Dimension::Px(v))),
        make_option("%", 100.0, |v| Some(Dimension::Percent(v))),
    ];

    let has_numeric_value = matches!(mode_idx, 2 | 3);

    let mode_select = select_items(&options, &mode_sig, &open_sig)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let row = if has_numeric_value {
        let ni = widgets::number_input(&val_num)
            .size(ControlSize::Small)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                let mode_sig = mode_sig.clone();
                move |val: f32| {
                    let mode = mode_sig.get_untracked().unwrap_or(0);
                    let dim = match mode {
                        2 => Some(Dimension::Px(val)),
                        3 => Some(Dimension::Percent(val)),
                        _ => return,
                    };
                    doc.update_style(&id, move |style| updater(style, dim));
                }
            })
            .build()
            .with_style(|s| s.width(72.0).flex_shrink(0.0));
        hstack(vec![mode_select, ni])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
    } else {
        mode_select.with_style(|s| s.width_percent(100.0))
    };
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Edges editor — uniform or individual (T/R/B/L) number inputs for padding/margin.
pub(super) fn edges_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Edges>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Edges>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let [top, right, bottom, left] = match value {
        Some(edges) => edges.to_array(),
        None => [0.0; 4],
    };
    let is_individual = matches!(value, Some(Edges::Individual { .. }));

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    // Anchor the Individual checkbox and optional Clear button in a fixed header
    // row so toggling between uniform and per-side modes never jumps vertically.
    let mode_toggle = widgets::checkbox(is_individual, "Individual")
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            let cache_ref = cache.clone();
            let label_t = label_text.to_string();
            let v_uniform = top;
            move |_| {
                if is_individual {
                    let v = cache_ref
                        .borrow()
                        .numbers
                        .get(&format!("__edges_{label_t}_0__"))
                        .map(|s| s.get_untracked())
                        .unwrap_or(0.0);
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            if v.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(v))
                            },
                        );
                    });
                } else {
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            Some(Edges::Individual {
                                top: v_uniform,
                                right: v_uniform,
                                bottom: v_uniform,
                                left: v_uniform,
                            }),
                        );
                    });
                }
                EventResult::Consume
            }
        });

    let mut header_items = vec![lbl, spacer().into(), mode_toggle];
    if value.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {label_text}"), theme).on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| updater(style, None));
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    if is_individual {
        // Four individual inputs in a spacious 2×2 grid (Top/Right, Bottom/Left).
        let names = ["Top", "Right", "Bottom", "Left"];
        let vals = [top, right, bottom, left];
        let mut cells = Vec::with_capacity(4);
        for (i, (name, &val)) in names.iter().zip(vals.iter()).enumerate() {
            let num = cache
                .borrow_mut()
                .number_state(&format!("__edges_{label_text}_{i}__"), val);
            let ni = widgets::number_input(&num)
                .size(ControlSize::Small)
                .range(NUMBER.min, NUMBER.max)
                .step(1.0)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let cache_ref = cache.clone();
                    let label_t = label_text.to_string();
                    move |_val: f32| {
                        let c = cache_ref.borrow();
                        let t = c
                            .numbers
                            .get(&format!("__edges_{label_t}_0__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let r = c
                            .numbers
                            .get(&format!("__edges_{label_t}_1__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let b = c
                            .numbers
                            .get(&format!("__edges_{label_t}_2__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let l = c
                            .numbers
                            .get(&format!("__edges_{label_t}_3__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        drop(c);
                        doc.update_style(&id, move |style| {
                            updater(
                                style,
                                Some(Edges::Individual {
                                    top: t,
                                    right: r,
                                    bottom: b,
                                    left: l,
                                }),
                            );
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0));
            let name_lbl = label(*name)
                .typography(small)
                .color(tc.text_secondary)
                .build();
            cells.push(
                vstack(vec![name_lbl, ni])
                    .gap(Space::Px(2.0))
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            );
        }
        let mut iter = cells.into_iter();
        let top_cell = iter.next();
        let right_cell = iter.next();
        let bottom_cell = iter.next();
        let left_cell = iter.next();
        let row1 = hstack(top_cell.into_iter().chain(right_cell).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));
        let row2 = hstack(bottom_cell.into_iter().chain(left_cell).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));

        vstack(vec![header, row1, row2]).gap(Space::Xs).build()
    } else {
        // Uniform: single number input
        let num = cache
            .borrow_mut()
            .number_state(&format!("__edges_{label_text}_uniform__"), top);
        let ni = widgets::number_input(&num)
            .size(ControlSize::Small)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |val: f32| {
                    doc.update_style(&id, move |style| {
                        updater(
                            style,
                            if val.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(val))
                            },
                        );
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0));

        vstack(vec![header, ni]).gap(Space::Xs).build()
    }
}

/// Color editor — color picker swatch + Clear button.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
pub(super) fn color_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<ColorValue>),
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let color = value.as_ref().and_then(|c| c.to_color()).unwrap_or(default);

    let key = format!("__style_{label_text}__");
    let swatch_state = cache.borrow_mut().swatch_state(&key, color);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |color: Color| {
                let cv = ColorValue::from_color(color);
                doc.update_style(&id, move |style| {
                    updater(style, Some(cv.clone()));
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
            .variant(lumina_ui::widgets::ButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    doc.update_style(&id, move |style| updater(style, None));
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

/// Live WCAG 2.1 contrast badge rendered inline beneath foreground/background
/// color pickers in the Inspector (§1.8).
pub(super) fn inline_contrast_badge(
    doc: &DocRef,
    info: &crate::design_lint::InlineContrastInfo,
    offer_fix: bool,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let (glyph, grade_text, tone) = if info.passes_aa {
        let tier = if info.ratio >= 7.0 { "AAA" } else { "AA" };
        ("\u{2713}", tier, tc.success)
    } else if info.ratio >= 3.0 {
        ("\u{26A0}", "AA fail", tc.warning)
    } else {
        ("\u{2715}", "Low", tc.error)
    };

    let primary_text = format!("{glyph} {:.1}:1 {grade_text}", info.ratio);
    let mut row_items = vec![
        View::new()
            .key("inspector-contrast-badge")
            .style(
                Style::new()
                    .padding_vh(Space::Px(2.0), Space::Px(6.0))
                    .background(tone.with_alpha(0.14))
                    .border(1.0, tone.with_alpha(0.42))
                    .corner_radius(Radius::Sm)
                    .flex_shrink(0.0),
            )
            .child(label(&primary_text).typography(small).color(tone).build()),
    ];

    if let Some((other_pole, other_ratio)) = info.other_pole_fail {
        let pole_name = match other_pole {
            crate::theme_editor::ThemePole::Light => "Light",
            crate::theme_editor::ThemePole::Dark => "Dark",
        };
        let other_tone = if other_ratio < 3.0 {
            tc.error
        } else {
            tc.warning
        };
        row_items.push(
            label(format!("{pole_name} {other_ratio:.1}:1"))
                .typography(small)
                .color(other_tone)
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
        );
    }

    row_items.push(spacer().into());

    if offer_fix
        && (!info.passes_aa || info.other_pole_fail.is_some())
        && let Some(ref fix) = info.fix
    {
        let fix_clone = fix.clone();
        let proj = doc.project.clone();
        let undo = doc.undo.clone();
        let toasts = doc.toasts.clone();
        let btn_label = fix.label();
        row_items.push(
            widgets::button(btn_label)
                .key("inspector-contrast-fix")
                .variant(lumina_ui::widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click_event(move |_| {
                    crate::edit::commit(&proj, &undo, &toasts, |p| {
                        fix_clone.apply(p);
                    });
                    EventResult::Consume
                }),
        );
    }

    hstack(row_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Border editor — uniform (`All`) or per-edge (`Top`, `Right`, `Bottom`, `Left`)
/// widths and colors, matching the Materials workspace border controls.
pub(super) fn border_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    style: &NodeStyle,
    default_border_color: Color,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let is_per_edge = matches!(style.border_width, Some(Edges::Individual { .. }))
        || matches!(style.border_color, Some(BorderColors::Individual { .. }));

    let mode_bar = widgets::segmented_control_controlled(
        &["All", "Per Edge"],
        Some(usize::from(is_per_edge)),
        {
            let doc_c = doc.clone();
            let id = node_id.to_string();
            move |idx: usize| {
                let to_per_edge = idx == 1;
                doc_c.update_style(&id, move |s| {
                    if to_per_edge {
                        if !matches!(s.border_width, Some(Edges::Individual { .. })) {
                            let v = s.border_width.as_ref().map_or(0.0, Edges::prominent_value);
                            s.border_width = Some(Edges::Individual {
                                top: v,
                                right: v,
                                bottom: v,
                                left: v,
                            });
                        }
                    } else {
                        let idx = s.border_width.as_ref().map_or(0, Edges::prominent_index);
                        let w = s.border_width.as_ref().map_or(0.0, Edges::prominent_value);
                        s.border_width = if w > 0.0 {
                            Some(Edges::Uniform(w))
                        } else {
                            None
                        };
                        let col = s
                            .border_color
                            .as_ref()
                            .and_then(|bc| bc.edge(idx).or_else(|| bc.first_color()).cloned());
                        s.border_color = col.map(BorderColors::Uniform);
                    }
                });
            }
        },
    )
    .key("style-border-mode-bar")
    .label("Border mode")
    .size(ControlSize::Small)
    .theme(theme)
    .build();

    let mut header_children: Vec<View> = vec![
        label("Border")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        mode_bar,
    ];

    if style.border_width.is_some() || style.border_color.is_some() {
        let doc_c = doc.clone();
        let id = node_id.to_string();
        header_children.push(
            widgets::button("Clear")
                .key("style-border-clear")
                .variant(UiButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(theme)
                .build()
                .on_click_event(move |_| {
                    doc_c.update_style(&id, |s| {
                        s.border_width = None;
                        s.border_color = None;
                    });
                    EventResult::Consume
                }),
        );
    }

    let header = hstack(header_children)
        .gap(Space::Xs)
        .align(LuminaAlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let mut rows = vec![header];

    if is_per_edge {
        let widths = style
            .border_width
            .as_ref()
            .map_or([0.0; 4], Edges::to_array);
        const EDGES: [(&str, &str); 4] = [
            ("Top", "top"),
            ("Right", "right"),
            ("Bottom", "bottom"),
            ("Left", "left"),
        ];
        for (i, (edge_label, side_slug)) in EDGES.into_iter().enumerate() {
            let num_state = cache
                .borrow_mut()
                .number_state(&format!("__style_border_w_{i}__"), widths[i]);
            let ni = widgets::number_input(&num_state)
                .key(format!("style-border-{side_slug}-w"))
                .size(ControlSize::Small)
                .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                .step(0.5)
                .precision(1)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |val: f32| {
                        let clamped = val.clamp(NON_NEGATIVE.min, NON_NEGATIVE.max);
                        doc.update_style(&id, move |s| {
                            let mut arr = s.border_width.as_ref().map_or([0.0; 4], Edges::to_array);
                            arr[i] = clamped;
                            s.border_width = Some(Edges::Individual {
                                top: arr[0],
                                right: arr[1],
                                bottom: arr[2],
                                left: arr[3],
                            });
                        });
                    }
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            let edge_color = style
                .border_color
                .as_ref()
                .and_then(|bc| bc.edge(i))
                .and_then(ColorValue::to_color)
                .unwrap_or(default_border_color);
            let sw_key = format!("__style_border_c_{i}__");
            let sw_state = cache.borrow_mut().swatch_state(&sw_key, edge_color);
            let sw = widgets::color_swatch(&sw_state)
                .key(format!("style-border-{side_slug}-color"))
                .label(format!("{edge_label} Border Color"))
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |color: Color| {
                        let cv = ColorValue::from_color(color);
                        doc.update_style(&id, move |s| {
                            s.border_color = BorderColors::with_edge(
                                s.border_color.as_ref(),
                                i,
                                Some(cv.clone()),
                            );
                            let mut arr = s.border_width.as_ref().map_or([0.0; 4], Edges::to_array);
                            if arr[i] <= 0.0 {
                                arr[i] = 1.0;
                            }
                            s.border_width = Some(Edges::Individual {
                                top: arr[0],
                                right: arr[1],
                                bottom: arr[2],
                                left: arr[3],
                            });
                        });
                    }
                })
                .build();

            let edge_lbl = label(edge_label)
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.width(46.0).flex_shrink(0.0));

            rows.push(
                hstack(vec![edge_lbl, ni, sw])
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            );
        }
    } else {
        let uniform_w = style.border_width.as_ref().map(Edges::prominent_value);
        let uniform_c = style
            .border_color
            .as_ref()
            .and_then(BorderColors::first_color)
            .cloned();
        rows.push(slider_row(
            doc,
            cache,
            node_id,
            "Border Width",
            "__style_border_width__",
            "style-border-width",
            uniform_w,
            0.0,
            (0.0, 10.0),
            NON_NEGATIVE,
            1,
            None,
            theme,
            |s, v| s.border_width = v.map(Edges::Uniform),
        ));
        rows.push(color_editor(
            doc,
            cache,
            node_id,
            "Border Color",
            &uniform_c,
            default_border_color,
            theme,
            |s, v| s.border_color = v.map(BorderColors::Uniform),
        ));
    }

    vstack(rows).gap(Space::Xs).build()
}

/// Select editor for NodeStyle enums — each option carries its own on_select action.
pub(super) fn style_select_editor(
    cache: &Rc<RefCell<EditorCache>>,
    label_text: &str,
    options: Vec<SelectOption>,
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();

    let sig = cache
        .borrow_mut()
        .enum_signal(&format!("__style_{label_text}__"), current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("__style_{label_text}_open__"), false);

    let lbl = label(label_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let sel = select_items(&options, &sig, &open)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Returns whether a widget renders text that responds to Text style overrides.
pub(super) fn widget_uses_text(widget: &Widget) -> bool {
    !matches!(
        widget,
        Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Image { .. }
            | Widget::Icon { .. }
            | Widget::ColorPicker
            | Widget::ProgressBar { .. }
            | Widget::Slider { .. }
            | Widget::Toolbar
            | Widget::StatusBar
    )
}

/// Counts active (non-default) overrides in each style subsection.
pub(super) fn style_override_counts(style: &NodeStyle) -> [(&'static str, usize); 7] {
    let dim_count = [
        style.width.is_some(),
        style.height.is_some(),
        style.min_width.is_some(),
        style.min_height.is_some(),
        style.max_width.is_some(),
        style.max_height.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let spacing_count = usize::from(style.padding.is_some()) + usize::from(style.margin.is_some());
    let flex_count =
        usize::from(style.flex_grow.is_some()) + usize::from(style.flex_shrink.is_some());
    let visual_count = [
        style.opacity.is_some(),
        style.corner_radius.is_some(),
        style.border_width.is_some(),
        style.background.is_some(),
        style.border_color.is_some(),
        style.material.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let text_count = [
        style.text_tier.is_some(),
        style.font_size.is_some(),
        style.text_color.is_some(),
        style.font_weight.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let align_count =
        usize::from(style.align_items.is_some()) + usize::from(style.justify_content.is_some());
    let interaction_count = usize::from(style.disabled.is_some());

    [
        ("Dimensions", dim_count),
        ("Spacing", spacing_count),
        ("Flex", flex_count),
        ("Visual", visual_count),
        ("Text", text_count),
        ("Alignment", align_count),
        ("Interaction", interaction_count),
    ]
}

/// Style subsections that start expanded when a node is first selected:
/// any subsection that already carries a non-default override.
pub(super) fn initial_expanded_style_sections(style: &NodeStyle) -> HashSet<&'static str> {
    style_override_counts(style)
        .into_iter()
        .filter(|&(_, count)| count > 0)
        .map(|(name, _)| name)
        .collect()
}

/// Collapsible style subsection backed by `disclosure_group_controlled` with an
/// optional trailing override-count badge.
pub(super) fn collapsible_style_section(
    name: &'static str,
    override_count: usize,
    is_expanded: bool,
    expanded_signal: &Signal<HashSet<&'static str>>,
    theme: &dyn lumina_ui::theme::Theme,
    build_body: impl FnOnce() -> Vec<View>,
) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let body_view = if is_expanded {
        Some(
            vstack(build_body())
                .gap(Space::Sm)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        )
    } else {
        None
    };

    let sig = expanded_signal.clone();
    let mut group = disclosure_group_controlled(
        name,
        is_expanded,
        move || {
            sig.update(|set| {
                if set.contains(name) {
                    set.remove(name);
                } else {
                    set.insert(name);
                }
            });
        },
        move || body_view.unwrap_or_default(),
    )
    .theme(theme);

    if override_count > 0 {
        let badge = View::new()
            .style(
                Style::new()
                    .padding_left(Space::Px(5.0))
                    .padding_right(Space::Px(5.0))
                    .padding_top(Space::Px(1.0))
                    .padding_bottom(Space::Px(1.0))
                    .corner_radius(Radius::Px(4.0))
                    .background(tc.primary.with_alpha(0.18))
                    .pointer_events(false),
            )
            .child(
                label(override_count.to_string())
                    .font_size((small.size - 1.0).max(9.0))
                    .color(tc.primary)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
            );
        group = group.trailing(badge);
    }

    group.build()
}

/// Builds a Vec of SelectOption with on_select closures for an `Option<T>` NodeStyle field.
///
/// First option is always "Default" (sets field to None). Remaining options map
/// to specific enum variants.
pub(super) fn make_enum_options<T: Copy + 'static>(
    doc: &DocRef,
    node_id: &str,
    variants: &[(&str, T)],
    updater: fn(&mut NodeStyle, Option<T>),
) -> Vec<SelectOption> {
    let mut opts = vec![select_option("Default").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            let id = id.clone();
            doc.update_style(&id, move |style| updater(style, None));
        }
    })];
    for &(name, value) in variants {
        opts.push(select_option(name).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |style| updater(style, Some(value)));
            }
        }));
    }
    opts
}

/// Lightweight Material picker row inside the Visual style section (§1.15).
///
/// Full material authoring lives in the dedicated Materials workspace view;
/// here the widget inspector keeps only a compact selector (`None`, project
/// materials, built-in presets, or `Inline`) plus quick actions:
/// - **Edit in Materials** — jumps to the Materials view with this material active
/// - **Detach** — copies a named/preset material into a widget-local inline copy
/// - **Save as Named** — promotes an inline material into `Project::materials`
#[allow(clippy::too_many_arguments)]
pub(super) fn material_picker_row(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    screen_idx: usize,
    project: &Project,
    current: Option<&MaterialRef>,
    on_edit_material: Option<&EditMaterialCallback>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);

    let mut options: Vec<SelectOption> = Vec::new();
    let mut selected_idx = 0_usize;

    // 0: None
    options.push(select_option("None").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            let id = id.clone();
            doc.update_style(&id, |s| s.material = None);
        }
    }));

    // Named project materials
    for name in project.materials.keys() {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Named(n)) if n == name) {
            selected_idx = idx;
        }
        options.push(select_option(format!("{name} (Project)")).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            let mat_name = name.clone();
            move || {
                let id = id.clone();
                let mat_name = mat_name.clone();
                doc.update_style(&id, move |s| {
                    s.material = Some(MaterialRef::Named(mat_name));
                });
            }
        }));
    }

    // Built-in engine presets
    for &preset in MaterialPreset::ALL {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Preset(p)) if *p == preset) {
            selected_idx = idx;
        }
        options.push(select_option(preset.label()).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_style(&id, move |s| {
                    s.material = Some(MaterialRef::Preset(preset));
                });
            }
        }));
    }

    // If this node currently holds an inline material, include it as the
    // active option so the select trigger reads cleanly.
    if matches!(current, Some(MaterialRef::Inline(_))) {
        selected_idx = options.len();
        options.push(select_option("Custom (Inline)"));
    }

    let sel_sig = cache
        .borrow_mut()
        .enum_signal("__style_material__", selected_idx);
    let open_sig = cache
        .borrow_mut()
        .bool_signal("__style_material_open__", false);

    let picker = select_items(&options, &sel_sig, &open_sig)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let mut children = vec![
        label("Material")
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        picker,
    ];

    if let Some(mat_ref) = current {
        let mut actions: Vec<View> = Vec::new();
        if let Some(on_edit) = on_edit_material {
            let cb = Rc::clone(on_edit);
            let mat_clone = mat_ref.clone();
            let id = node_id.to_string();
            actions.push(
                widgets::button("Edit in Materials")
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .on_click(move || cb(&mat_clone, screen_idx, &id)),
            );
        }

        match mat_ref {
            MaterialRef::Named(_) | MaterialRef::Preset(_) => {
                let resolved_cfg =
                    mat_ref.resolve_config(&project.materials, project.active_color_scheme());
                if let Some(cfg) = resolved_cfg {
                    let base_preset = match mat_ref {
                        MaterialRef::Preset(p) => Some(*p),
                        MaterialRef::Named(n) => {
                            project.materials.get(n).and_then(|d| d.base_preset)
                        }
                        MaterialRef::Inline(_) => None,
                    };
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    actions.push(
                        widgets::button("Detach")
                            .variant(widgets::ButtonVariant::Ghost)
                            .build()
                            .on_click(move || {
                                let id = id.clone();
                                let def = MaterialDef {
                                    config: cfg.clone(),
                                    base_preset,
                                };
                                doc.update_style(&id, move |s| {
                                    s.material = Some(MaterialRef::Inline(Box::new(def)));
                                });
                            }),
                    );
                }
            }
            MaterialRef::Inline(def) => {
                let project_sig = doc.project.clone();
                let undo = doc.undo.clone();
                let toasts = doc.toasts.clone();
                let id = node_id.to_string();
                let def = (**def).clone();
                actions.push(
                    widgets::button("Save as Named")
                        .variant(widgets::ButtonVariant::Ghost)
                        .build()
                        .on_click(move || {
                            let id = id.clone();
                            let def = def.clone();
                            edit::commit(&project_sig, &undo, &toasts, move |proj| {
                                let base = def
                                    .base_preset
                                    .map_or("Custom Material", MaterialPreset::label);
                                let name = unique_material_name(&proj.materials, base);
                                proj.materials.insert(name.clone(), def);
                                if let Some(screen) = proj.screens.get_mut(screen_idx)
                                    && let Some(node) = screen.root.find_node_mut(&id)
                                {
                                    node.style.material = Some(MaterialRef::Named(name));
                                }
                            });
                        }),
                );
            }
        }

        if !actions.is_empty() {
            children.push(
                hstack(actions)
                    .gap(Space::Xs)
                    .align(lumina::AlignItems::Center)
                    .build(),
            );
        }
    }

    vstack(children)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_style_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    screen_idx: usize,
    project: &Project,
    active_pole: crate::theme_editor::ThemePole,
    widget: &Widget,
    style: &NodeStyle,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
    on_edit_material: Option<&EditMaterialCallback>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let app_tc = crate::design_lint::project_active_theme_colors(project, active_pole);
    let contrast_info =
        crate::design_lint::evaluate_node_contrast(project, screen_idx, node_id, active_pole);
    let counts = style_override_counts(style);
    let count_of = |name: &str| {
        counts
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |&(_, c)| c)
    };
    let mut items = Vec::new();

    // ── Dimensions ──────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Dimensions",
        count_of("Dimensions"),
        expanded.contains("Dimensions"),
        expanded_signal,
        theme,
        || {
            [
                (
                    "Width",
                    &style.width,
                    NodeStyle::set_width as fn(&mut NodeStyle, Option<Dimension>),
                ),
                ("Height", &style.height, NodeStyle::set_height as _),
                ("Min Width", &style.min_width, NodeStyle::set_min_width as _),
                (
                    "Min Height",
                    &style.min_height,
                    NodeStyle::set_min_height as _,
                ),
                ("Max Width", &style.max_width, NodeStyle::set_max_width as _),
                (
                    "Max Height",
                    &style.max_height,
                    NodeStyle::set_max_height as _,
                ),
            ]
            .into_iter()
            .map(|(name, value, updater)| {
                dimension_editor(doc, cache, node_id, name, value, theme, updater)
            })
            .collect()
        },
    ));

    // ── Spacing ─────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Spacing",
        count_of("Spacing"),
        expanded.contains("Spacing"),
        expanded_signal,
        theme,
        || {
            vec![
                edges_editor(
                    doc,
                    cache,
                    node_id,
                    "Padding",
                    &style.padding,
                    theme,
                    |s, v| s.padding = v,
                ),
                edges_editor(
                    doc,
                    cache,
                    node_id,
                    "Margin",
                    &style.margin,
                    theme,
                    |s, v| s.margin = v,
                ),
            ]
        },
    ));

    // ── Flex ────────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Flex",
        count_of("Flex"),
        expanded.contains("Flex"),
        expanded_signal,
        theme,
        || {
            vec![
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Flex Grow",
                    "__style_flex_grow__",
                    "style-flex-grow",
                    style.flex_grow,
                    0.0,
                    (0.0, 10.0),
                    NON_NEGATIVE,
                    1,
                    None,
                    theme,
                    |s, v| s.flex_grow = v,
                ),
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Flex Shrink",
                    "__style_flex_shrink__",
                    "style-flex-shrink",
                    style.flex_shrink,
                    1.0,
                    (0.0, 10.0),
                    NON_NEGATIVE,
                    1,
                    None,
                    theme,
                    |s, v| s.flex_shrink = v,
                ),
            ]
        },
    ));

    // ── Visual ──────────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Visual",
        count_of("Visual"),
        expanded.contains("Visual"),
        expanded_signal,
        theme,
        || {
            let full_radius = Radius::Full.resolve(&lumina::RadiusScale::default());
            let is_full_radius = style
                .corner_radius
                .is_some_and(|r| (r - full_radius).abs() < 0.01);
            let full_radius_btn = widgets::button("Full")
                .key("style-corner-radius-full")
                .variant(if is_full_radius {
                    widgets::ButtonVariant::Secondary
                } else {
                    widgets::ButtonVariant::Ghost
                })
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |_| {
                        doc.update_style(&id, move |s| {
                            s.corner_radius = if is_full_radius {
                                None
                            } else {
                                Some(full_radius)
                            };
                        });
                        EventResult::Consume
                    }
                });
            let mut visual_rows = vec![
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Opacity",
                    "__style_opacity__",
                    "style-opacity",
                    style.opacity,
                    1.0,
                    (0.0, 1.0),
                    UNIT,
                    2,
                    None,
                    theme,
                    |s, v| s.opacity = v,
                ),
                slider_row(
                    doc,
                    cache,
                    node_id,
                    "Corner Radius",
                    "__style_corner_radius__",
                    "style-corner-radius",
                    style.corner_radius,
                    0.0,
                    (0.0, 64.0),
                    NON_NEGATIVE,
                    1,
                    Some(full_radius_btn),
                    theme,
                    |s, v| s.corner_radius = v,
                ),
                color_editor(
                    doc,
                    cache,
                    node_id,
                    "Background",
                    &style.background,
                    app_tc.surface,
                    theme,
                    |s, v| s.background = v,
                ),
            ];
            if style.background.is_some()
                && let Some(ref info) = contrast_info
            {
                visual_rows.push(inline_contrast_badge(doc, info, true, theme));
            }
            visual_rows.push(border_editor(
                doc,
                cache,
                node_id,
                style,
                app_tc.border,
                theme,
            ));
            visual_rows.push(material_picker_row(
                doc,
                cache,
                node_id,
                screen_idx,
                project,
                style.material.as_ref(),
                on_edit_material,
                theme,
            ));
            visual_rows
        },
    ));

    // ── Text (only on text-bearing widgets, or if already overridden) ───
    let text_count = count_of("Text");
    if widget_uses_text(widget) || text_count > 0 {
        items.push(collapsible_style_section(
            "Text",
            text_count,
            expanded.contains("Text"),
            expanded_signal,
            theme,
            || {
                let tier_variants: Vec<(&str, DescTextTier)> =
                    DescTextTier::ALL.iter().map(|&t| (t.label(), t)).collect();
                let tier_select = style_select_editor(
                    cache,
                    "Text Tier",
                    make_enum_options(doc, node_id, &tier_variants, |s, v| s.text_tier = v),
                    style
                        .text_tier
                        .and_then(|t| DescTextTier::ALL.iter().position(|&c| c == t))
                        .map_or(0, |i| i + 1),
                    theme,
                );
                let tier_size = style
                    .text_tier
                    .map_or(14.0, |t| theme.text_style(t.into()).size);
                let fs_val = style.font_size.unwrap_or(tier_size);
                let fs_num = cache
                    .borrow_mut()
                    .number_state("__style_font_size__", fs_val);
                let small = theme.text_style(TextTier::Caption);
                let mut fs_header = vec![
                    label("Font Size")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                ];
                if style.font_size.is_some() {
                    fs_header.push(close_icon_btn("Clear Font Size", theme).on_click_event({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |_| {
                            doc.update_style(&id, |s| s.font_size = None);
                            EventResult::Consume
                        }
                    }));
                }
                let font_size = vstack(vec![
                    hstack(fs_header)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                    widgets::number_input(&fs_num)
                        .size(ControlSize::Small)
                        .range(FONT_SIZE.min, FONT_SIZE.max)
                        .precision(1)
                        .step(1.0)
                        .on_change({
                            let doc = doc.clone();
                            let id = node_id.to_string();
                            move |val: f32| {
                                doc.update_style(&id, move |s| {
                                    s.font_size = if (val - tier_size).abs() < 0.001 {
                                        None
                                    } else {
                                        Some(val)
                                    };
                                });
                            }
                        })
                        .build(),
                ])
                .gap(Space::Xs)
                .build();
                let text_color = color_editor(
                    doc,
                    cache,
                    node_id,
                    "Text Color",
                    &style.text_color,
                    app_tc.text,
                    theme,
                    |s, v| s.text_color = v,
                );
                let font_weight = style_select_editor(
                    cache,
                    "Font Weight",
                    make_enum_options(
                        doc,
                        node_id,
                        &[
                            ("Normal", DescFontWeight::Normal),
                            ("Bold", DescFontWeight::Bold),
                        ],
                        |s, v| s.font_weight = v,
                    ),
                    match &style.font_weight {
                        None => 0,
                        Some(DescFontWeight::Normal) => 1,
                        Some(DescFontWeight::Bold) => 2,
                    },
                    theme,
                );
                let mut text_rows = vec![tier_select, font_size, text_color];
                if let Some(ref info) = contrast_info {
                    text_rows.push(inline_contrast_badge(doc, info, true, theme));
                }
                text_rows.push(font_weight);
                text_rows
            },
        ));
    }

    // ── Alignment (containers only, or if already overridden) ───────────
    let align_count = count_of("Alignment");
    if widget.is_container() || align_count > 0 {
        items.push(collapsible_style_section(
            "Alignment",
            align_count,
            expanded.contains("Alignment"),
            expanded_signal,
            theme,
            || {
                vec![
                    style_select_editor(
                        cache,
                        "Align Items",
                        make_enum_options(
                            doc,
                            node_id,
                            &[
                                ("Start", AlignItems::Start),
                                ("Center", AlignItems::Center),
                                ("End", AlignItems::End),
                                ("Stretch", AlignItems::Stretch),
                            ],
                            |s, v| s.align_items = v,
                        ),
                        match &style.align_items {
                            None => 0,
                            Some(AlignItems::Start) => 1,
                            Some(AlignItems::Center) => 2,
                            Some(AlignItems::End) => 3,
                            Some(AlignItems::Stretch) => 4,
                        },
                        theme,
                    ),
                    style_select_editor(
                        cache,
                        "Justify Content",
                        make_enum_options(
                            doc,
                            node_id,
                            &[
                                ("Start", JustifyContent::Start),
                                ("Center", JustifyContent::Center),
                                ("End", JustifyContent::End),
                                ("Space Between", JustifyContent::SpaceBetween),
                                ("Space Around", JustifyContent::SpaceAround),
                                ("Space Evenly", JustifyContent::SpaceEvenly),
                            ],
                            |s, v| s.justify_content = v,
                        ),
                        match &style.justify_content {
                            None => 0,
                            Some(JustifyContent::Start) => 1,
                            Some(JustifyContent::Center) => 2,
                            Some(JustifyContent::End) => 3,
                            Some(JustifyContent::SpaceBetween) => 4,
                            Some(JustifyContent::SpaceAround) => 5,
                            Some(JustifyContent::SpaceEvenly) => 6,
                        },
                        theme,
                    ),
                ]
            },
        ));
    }

    // ── Interaction ─────────────────────────────────────────────────────
    items.push(collapsible_style_section(
        "Interaction",
        count_of("Interaction"),
        expanded.contains("Interaction"),
        expanded_signal,
        theme,
        || {
            let disabled_val = style.disabled.unwrap_or(false);
            vec![
                widgets::checkbox(disabled_val, "Disabled")
                    .build()
                    .on_click_event({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        let new_val = !disabled_val;
                        move |_| {
                            doc.update_style(&id, move |s| {
                                s.disabled = if new_val { Some(true) } else { None };
                            });
                            EventResult::Consume
                        }
                    }),
            ]
        },
    ));

    items
}
