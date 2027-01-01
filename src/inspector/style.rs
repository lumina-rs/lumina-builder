//! Style override editors: layout sizing, edges, colors, borders, typography, materials, and shadows.

use std::collections::HashSet;

use lumina::{Color, EventResult, Signal, Style, View, clone};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, SelectOption, disclosure_group_controlled,
    select_items_with_state, select_option,
};

use crate::description::{
    AlignItems, BackfaceVisibilityKind, BorderColors, ColorValue, ControlSize as DescControlSize,
    Dimension, Edges, FlexWrap, FontWeight as DescFontWeight, ImageFit, JustifyContent,
    LayoutDirection, MaterialDef, MaterialPreset, MaterialRef, NodeStyle, Project, ShadowToken,
    TextTier as DescTextTier, TextureMaskFit, TextureMaskMode, TextureMaskStyle,
    TransformStyleKind, Widget,
};
use crate::edit;
use crate::materials::unique_material_name;
use crate::tokens::{ResolvedTokens, color_token_name};
use crate::validation::{Bounds, FONT_SIZE, MASK_BLUR_RADIUS, NON_NEGATIVE, NUMBER, UNIT};

use super::helpers::close_icon_btn;
use super::{EditMaterialCallback, NodeEditorCtx};

// =============================================================================
// Style Override Editors
// =============================================================================

/// Configuration for a slider + numeric style override row.
pub(super) struct StyleSliderSpec<'a> {
    pub label: &'a str,
    pub cache_key: &'a str,
    pub slider_key: &'a str,
    pub value: Option<f32>,
    pub default_value: f32,
    pub slider_range: (f32, f32),
    pub bounds: Bounds,
    pub precision: usize,
}

/// Builds a slider+number_input row for an optional style property.
///
/// `slider_range` sets the ergonomic drag track; `bounds` enforces the actual
/// validation limit on typed/stepped input so values past the slider track
/// (e.g. pill/circle corner radii) stay editable. When `value` is `Some`, a
/// compact reset button clears the override back to `None` so explicit `0.0`
/// remains distinct from theme default.
pub(super) fn slider_row(
    ctx: NodeEditorCtx<'_>,
    spec: StyleSliderSpec<'_>,
    extra_action: Option<View>,
    updater: fn(&mut NodeStyle, Option<f32>),
) -> View {
    let (slider_min, slider_max) = spec.slider_range;
    let num = ctx.number_state(spec.cache_key, spec.value.unwrap_or(spec.default_value));
    let sig = num.signal();

    let mut header_items = vec![label(spec.label).caption().build(), spacer().into()];
    if let Some(action) = extra_action {
        header_items.push(action);
    }
    if spec.value.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {}", spec.label), ctx.theme).on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_style(move |style| {
                        updater(style, None);
                    });
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items).gap(Space::Xs).build().fill_width();

    let s = widgets::slider(&sig)
        .label(spec.label)
        .key(spec.slider_key)
        .range(slider_min, slider_max)
        .on_change({
            let handle = ctx.handle();
            move |val: f32| {
                handle.update_style(move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .flex_fill();

    let bounds = spec.bounds;
    let ni = widgets::number_input(&num)
        .label(spec.label)
        .range(bounds.min, bounds.max)
        .step(if spec.precision == 0 {
            1.0
        } else {
            0.1_f32.powi(spec.precision as i32)
        })
        .precision(spec.precision)
        .on_change({
            let handle = ctx.handle();
            move |val: f32| {
                let val = val.clamp(bounds.min, bounds.max);
                handle.update_style(move |style| {
                    updater(style, Some(val));
                });
            }
        })
        .build()
        .with_style(|s| s.width(76.0).flex_shrink(0.0));

    let row = hstack(vec![s, ni]).gap(Space::Sm).build().fill_width();
    vstack(vec![header, row]).gap(Space::Xs).build()
}

/// Dimension editor — mode select (Default/Auto/Px/% plus optional intrinsic
/// Fit/Min/Max Content keywords) + number input for numeric modes.
///
/// Uses `select_items` with per-item `on_select` closures so each option
/// carries its own write action. No index mapping.
pub(super) fn dimension_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: &Option<Dimension>,
    allow_intrinsic: bool,
    updater: fn(&mut NodeStyle, Option<Dimension>),
) -> View {
    let (mode_idx, num_val) = match value {
        None => (0usize, 0.0),
        Some(Dimension::Auto) => (1, 0.0),
        Some(Dimension::Px(v)) => (2, *v),
        Some(Dimension::Percent(v)) => (3, *v),
        Some(Dimension::FitContent) if allow_intrinsic => (4, 0.0),
        Some(Dimension::MinContent) if allow_intrinsic => (5, 0.0),
        Some(Dimension::MaxContent) if allow_intrinsic => (6, 0.0),
        Some(_) => (1, 0.0),
    };

    let mode_state = ctx.select_state(&format!("__dim_mode_{label_text}__"), mode_idx);
    let val_num = ctx.number_state(&format!("__dim_val_{label_text}__"), num_val);
    let val_sig = val_num.signal();

    let lbl = label(label_text).caption().build();

    // Build per-item on_select actions — each captures val_sig so switching to
    // Px or % carries the current value (seeding 100% if switching to % from 0
    // so the widget doesn't collapse to 0% width/height).
    let make_option =
        |name: &str, seed_if_zero: f32, dim_fn: fn(f32) -> Option<Dimension>| -> SelectOption {
            let handle = ctx.handle();
            select_option(name).on_select(clone!([val_sig => vs], move || {
                let raw = vs.get_untracked();
                let v = if raw.abs() < 0.001 && seed_if_zero > 0.0 {
                    seed_if_zero
                } else {
                    raw
                };
                let dim = dim_fn(v);
                handle.update_style(move |style| updater(style, dim));
            }))
        };

    let make_keyword = |name: &str, dim: Option<Dimension>| -> SelectOption {
        let handle = ctx.handle();
        select_option(name).on_select(move || {
            handle.update_style(move |style| updater(style, dim));
        })
    };

    let mut options = vec![
        make_keyword("Default", None),
        make_keyword("Auto", Some(Dimension::Auto)),
        make_option("Pixels", 0.0, |v| Some(Dimension::Px(v))),
        make_option("%", 100.0, |v| Some(Dimension::Percent(v))),
    ];
    if allow_intrinsic {
        options.push(make_keyword("Fit Content", Some(Dimension::FitContent)));
        options.push(make_keyword("Min Content", Some(Dimension::MinContent)));
        options.push(make_keyword("Max Content", Some(Dimension::MaxContent)));
    }

    let has_numeric_value = matches!(mode_idx, 2 | 3);

    let mode_select = select_items_with_state(&options, &mode_state)
        .label(format!("{label_text} unit"))
        .theme(ctx.theme)
        .build()
        .flex_fill();

    let row = if has_numeric_value {
        let handle = ctx.handle();
        let ni = widgets::number_input(&val_num)
            .label(label_text)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change(clone!([mode_state], move |val: f32| {
                let mode = mode_state.get_untracked().unwrap_or(0);
                let dim = match mode {
                    2 => Some(Dimension::Px(val)),
                    3 => Some(Dimension::Percent(val)),
                    _ => return,
                };
                handle.update_style(move |style| updater(style, dim));
            }))
            .build()
            .with_style(|s| s.width(72.0).flex_shrink(0.0));
        hstack(vec![mode_select, ni])
            .gap(Space::Sm)
            .build()
            .fill_width()
    } else {
        mode_select.fill_width()
    };
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Compact dropdown for binding a scalar or spacing property to a named design token.
fn token_select_row(
    ctx: NodeEditorCtx<'_>,
    cache_key: &str,
    a11y_label: &str,
    bound: Option<&str>,
    entries: &[(String, String)],
    on_select_token: impl Fn(Option<String>) + Clone + 'static,
) -> View {
    let mut selected_idx = 0usize;
    let mut options: Vec<SelectOption> = Vec::with_capacity(entries.len() + 1);
    options.push(
        select_option("Custom")
            .on_select(clone!([on_select_token => cb_clear], move || cb_clear(None))),
    );
    for (idx, (token_name, display)) in entries.iter().enumerate() {
        if bound.is_some_and(|b| b.eq_ignore_ascii_case(token_name)) {
            selected_idx = idx + 1;
        }
        options.push(select_option(display.as_str()).on_select(clone!(
            [on_select_token => cb, token_name => name],
            move || cb(Some(name.clone()))
        )));
    }

    let sel_state = ctx.select_state(&format!("__tok_sel_{cache_key}__"), selected_idx);
    select_items_with_state(&options, &sel_state)
        .label(a11y_label)
        .theme(ctx.theme)
        .build()
        .fill_width()
}

/// Small accented pill badge showing a bound token name (e.g. `md` or `primary`).
fn token_pill(name: &str, theme: &dyn lumina_ui::theme::Theme) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    let (bg, fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
    lumina_ui::overlay::Tooltip::new(format!("Bound to design token \"{name}\""))
        .trigger(
            View::new()
                .style(
                    Style::new()
                        .padding_vh(Space::Px(1.0), Space::Px(5.0))
                        .corner_radius(Radius::Sm)
                        .background(bg)
                        .flex_shrink(0.0),
                )
                .child(
                    label(name)
                        .font_size((small.size - 1.0).max(9.0))
                        .color(fg)
                        .build(),
                ),
        )
        .build()
        .no_shrink()
}

/// Edges editor — uniform or individual (T/R/B/L) number inputs for padding/margin,
/// with optional spacing-token binding (`xs..xxl` or custom project spacing tokens).
pub(super) fn edges_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: &Option<Edges>,
    bound_token: Option<&str>,
    tokens: &ResolvedTokens,
    updater: fn(&mut NodeStyle, Option<Edges>),
    token_updater: fn(&mut NodeStyle, Option<String>),
) -> View {
    let resolved_px = bound_token.and_then(|t| tokens.resolve_spacing(t));
    let [top, right, bottom, left] = match (resolved_px, value) {
        (Some(px), _) => [px; 4],
        (None, Some(edges)) => edges.to_array(),
        (None, None) => [0.0; 4],
    };
    let is_individual = bound_token.is_none() && matches!(value, Some(Edges::Individual { .. }));

    let lbl = label(label_text).caption().build();

    let spacing_entries: Vec<(String, String)> = tokens
        .spacing_names()
        .into_iter()
        .map(|name| {
            let px = tokens.spacing.get(&name).copied().unwrap_or(0.0);
            let disp = format!("{name} ({px:.0} px)");
            (name, disp)
        })
        .collect();
    let tok_picker = token_select_row(
        ctx,
        label_text,
        &format!("{label_text} token"),
        bound_token,
        &spacing_entries,
        {
            let handle = ctx.handle();
            let current_px = top;
            move |tok| {
                handle.update_style(move |style| {
                    if let Some(name) = tok {
                        token_updater(style, Some(name));
                        updater(style, None);
                    } else {
                        token_updater(style, None);
                        if current_px > 0.001 {
                            updater(style, Some(Edges::Uniform(current_px)));
                        }
                    }
                });
            }
        },
    );

    // Anchor the Individual checkbox and optional Clear button in a fixed header
    // row so toggling between uniform and per-side modes never jumps vertically.
    let handle_mode = ctx.handle();
    let label_t = label_text.to_string();
    let v_uniform = top;
    let mode_toggle = widgets::checkbox(is_individual, "Per Side")
        .build()
        .on_click_event(clone!([ctx.cache => cache_ref], move |_| {
            if is_individual {
                let v = cache_ref
                    .number_draft(&format!("__edges_{label_t}_0__"), 0.0)
                    .get_untracked();
                handle_mode.update_style(move |style| {
                    token_updater(style, None);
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
                handle_mode.update_style(move |style| {
                    token_updater(style, None);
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
        }));

    let mut header_items = vec![lbl, spacer().into(), mode_toggle];
    if value.is_some() || bound_token.is_some() {
        header_items.push(
            close_icon_btn(format!("Clear {label_text}"), ctx.theme).on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_style(move |style| {
                        token_updater(style, None);
                        updater(style, None);
                    });
                    EventResult::Consume
                }
            }),
        );
    }
    let header = hstack(header_items).gap(Space::Xs).build().fill_width();

    if let Some(tok_name) = bound_token {
        let px_str = resolved_px.map_or_else(|| "unresolved".to_string(), |v| format!("{v:.0} px"));
        let info = hstack(vec![
            token_pill(tok_name, ctx.theme),
            label(px_str).caption().build(),
            spacer().into(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width();
        return vstack(vec![header, tok_picker, info])
            .gap(Space::Xs)
            .build();
    }

    if is_individual {
        // Four individual inputs in a spacious 2×2 grid (Top/Right, Bottom/Left).
        let names = ["Top", "Right", "Bottom", "Left"];
        let vals = [top, right, bottom, left];
        let mut cells = Vec::with_capacity(4);
        for (i, (name, &val)) in names.iter().zip(vals.iter()).enumerate() {
            let num = ctx.number_state(&format!("__edges_{label_text}_{i}__"), val);
            let handle = ctx.handle();
            let label_t = label_text.to_string();
            let ni = widgets::number_input(&num)
                .label(format!("{label_text} {name}"))
                .range(NUMBER.min, NUMBER.max)
                .step(1.0)
                .on_change(clone!([ctx.cache => cache_ref], move |_val: f32| {
                    let t = cache_ref
                        .number_draft(&format!("__edges_{label_t}_0__"), 0.0)
                        .get_untracked();
                    let r = cache_ref
                        .number_draft(&format!("__edges_{label_t}_1__"), 0.0)
                        .get_untracked();
                    let b = cache_ref
                        .number_draft(&format!("__edges_{label_t}_2__"), 0.0)
                        .get_untracked();
                    let l = cache_ref
                        .number_draft(&format!("__edges_{label_t}_3__"), 0.0)
                        .get_untracked();
                    handle.update_style(move |style| {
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
                }))
                .build()
                .fill_width();
            let name_lbl = label(*name).caption().build();
            cells.push(
                vstack(vec![name_lbl, ni])
                    .gap(Space::Px(2.0))
                    .build()
                    .flex_fill(),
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
            .fill_width();
        let row2 = hstack(bottom_cell.into_iter().chain(left_cell).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .fill_width();

        vstack(vec![header, row1, row2]).gap(Space::Xs).build()
    } else {
        // Uniform: single number input
        let num = ctx.number_state(&format!("__edges_{label_text}_uniform__"), top);
        let ni = widgets::number_input(&num)
            .label(label_text)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .on_change({
                let handle = ctx.handle();
                move |val: f32| {
                    handle.update_style(move |style| {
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
            .fill_width();

        vstack(vec![header, tok_picker, ni]).gap(Space::Xs).build()
    }
}

/// Color editor — color picker swatch + semantic/`$palette` token dropdown + Clear button.
pub(super) fn color_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    tokens: &ResolvedTokens,
    updater: fn(&mut NodeStyle, Option<ColorValue>),
) -> View {
    let color = value
        .as_ref()
        .and_then(|c| c.resolve(tokens))
        .unwrap_or(default);

    let key = format!("__style_{label_text}__");
    let swatch_state = ctx.swatch_state(&key, color);

    let lbl = label(label_text).caption().build();

    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let handle = ctx.handle();
            move |color: Color| {
                let cv = ColorValue::from_color(color);
                handle.update_style(move |style| {
                    updater(style, Some(cv.clone()));
                });
            }
        })
        .build();

    let bound_token = value
        .as_ref()
        .filter(|cv| cv.is_token())
        .map(|cv| cv.0.as_str());
    let value_label: View = match value {
        Some(cv) if cv.is_token() => token_pill(&cv.0, ctx.theme),
        Some(cv) => label(&cv.0).tier(TextTier::Caption).build(),
        None => label("Default").caption().build(),
    };

    let mut row_children = vec![picker, value_label, spacer().into()];
    if value.is_some() {
        let clear = widgets::button("Clear")
            .variant(lumina_ui::widgets::ButtonVariant::Ghost)
            .theme(ctx.theme)
            .build()
            .on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_style(move |style| updater(style, None));
                    EventResult::Consume
                }
            });
        row_children.push(clear);
    }

    let row = hstack(row_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).align(AlignItems::Center));

    // Semantic theme color roles + project `$palette` references.
    let mut color_entries: Vec<(String, String)> = Vec::new();
    for &role in lumina_ui::ThemeColorRole::ALL {
        let tok = color_token_name(role);
        color_entries.push((tok.to_string(), format!("{tok} ({})", role.label())));
    }
    for pal in &tokens.palette_names {
        let tok = format!("${pal}");
        color_entries.push((tok.clone(), format!("{tok} (Palette)")));
    }
    let tok_picker = token_select_row(
        ctx,
        &format!("color_{label_text}"),
        &format!("{label_text} token"),
        bound_token,
        &color_entries,
        {
            let handle = ctx.handle();
            let current_color = color;
            move |tok| {
                handle.update_style(move |style| {
                    if let Some(name) = tok {
                        updater(style, Some(ColorValue::token(&name)));
                    } else {
                        updater(style, Some(ColorValue::from_color(current_color)));
                    }
                });
            }
        },
    );

    vstack(vec![lbl, row, tok_picker]).gap(Space::Xs).build()
}

/// Live WCAG 2.1 contrast badge rendered inline beneath foreground/background
/// color pickers in the Inspector (§1.8).
pub(super) fn inline_contrast_badge(
    ctx: NodeEditorCtx<'_>,
    info: &crate::design_lint::InlineContrastInfo,
    offer_fix: bool,
) -> View {
    let tc = ctx.theme.colors();

    let icons = lumina_ui::WidgetIcons::builtin();
    let (status_icon, grade_text, tone) = if info.passes_aa {
        let tier = if info.ratio >= 7.0 { "AAA" } else { "AA" };
        (icons.checkmark, tier, tc.success)
    } else if info.ratio >= 3.0 {
        (icons.warning, "AA fail", tc.warning)
    } else {
        (icons.error, "Low", tc.error)
    };

    let primary_text = format!("{:.1}:1 {grade_text}", info.ratio);
    let contrast_tip = if info.passes_aa {
        format!(
            "WCAG contrast ratio {:.1}:1 ({grade_text} pass: \u{2265}4.5:1 AA, \u{2265}7.0:1 AAA)",
            info.ratio
        )
    } else {
        format!(
            "WCAG contrast ratio {:.1}:1 — below 4.5:1 AA threshold for normal text",
            info.ratio
        )
    };
    let mut row_items = vec![
        lumina_ui::overlay::Tooltip::new(contrast_tip)
            .key("inspector-contrast-badge")
            .trigger(
                hstack(vec![
                    widgets::icon(status_icon)
                        .size(11.0)
                        .color(tone)
                        .build()
                        .no_shrink(),
                    label(&primary_text).caption().color(tone).build(),
                ])
                .gap(Space::Px(3.0))
                .align(lumina::AlignItems::Center)
                .build()
                .key("inspector-contrast-badge")
                .with_style(move |s| {
                    s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                        .background(tone.with_alpha(0.14))
                        .border(1.0, tone.with_alpha(0.42))
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0)
                }),
            )
            .build()
            .no_shrink(),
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
                .caption()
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
        let btn_label = fix.label();
        row_items.push(
            widgets::button(btn_label)
                .key("inspector-contrast-fix")
                .variant(lumina_ui::widgets::ButtonVariant::Ghost)
                .theme(ctx.theme)
                .build()
                .on_click_event(clone!(
                    [fix => fix_clone, ctx.doc.project => proj, ctx.doc.undo => undo, ctx.doc.toasts => toasts],
                    move |_| {
                        crate::edit::commit(&proj, &undo, &toasts, |p| {
                            fix_clone.apply(p);
                        });
                        EventResult::Consume
                    }
                )),
        );
    }

    hstack(row_items).gap(Space::Xs).build().fill_width()
}

/// Border editor — uniform (`All`) or per-edge (`Top`, `Right`, `Bottom`, `Left`)
/// widths and colors, matching the Materials workspace border controls.
pub(super) fn border_editor(
    ctx: NodeEditorCtx<'_>,
    style: &NodeStyle,
    default_border_color: Color,
    tokens: &ResolvedTokens,
) -> View {
    let is_per_edge = matches!(style.border_width, Some(Edges::Individual { .. }))
        || matches!(style.border_color, Some(BorderColors::Individual { .. }));

    let mode_bar = widgets::segmented_control_controlled(
        &["All", "Per Side"],
        Some(usize::from(is_per_edge)),
        {
            let handle = ctx.handle();
            move |idx: usize| {
                let to_per_edge = idx == 1;
                handle.update_style(move |s| {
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
    .theme(ctx.theme)
    .build();

    let mut header_children: Vec<View> =
        vec![label("Border").caption().build(), spacer().into(), mode_bar];

    if style.border_width.is_some() || style.border_color.is_some() {
        let handle = ctx.handle();
        header_children.push(
            widgets::button("Clear")
                .key("style-border-clear")
                .variant(UiButtonVariant::Ghost)
                .theme(ctx.theme)
                .build()
                .on_click_event(move |_| {
                    handle.update_style(|s| {
                        s.border_width = None;
                        s.border_color = None;
                    });
                    EventResult::Consume
                }),
        );
    }

    let header = hstack(header_children).gap(Space::Xs).build().fill_width();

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
            let num_state = ctx.number_state(&format!("__style_border_w_{i}__"), widths[i]);
            let ni = widgets::number_input(&num_state)
                .label(format!("Border {edge_label} width"))
                .key(format!("style-border-{side_slug}-w"))
                .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                .step(0.5)
                .precision(1)
                .on_change({
                    let handle = ctx.handle();
                    move |val: f32| {
                        let clamped = val.clamp(NON_NEGATIVE.min, NON_NEGATIVE.max);
                        handle.update_style(move |s| {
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
                .flex_fill();

            let edge_color = style
                .border_color
                .as_ref()
                .and_then(|bc| bc.edge(i))
                .and_then(|cv| cv.resolve(tokens))
                .unwrap_or(default_border_color);
            let sw_key = format!("__style_border_c_{i}__");
            let sw_state = ctx.swatch_state(&sw_key, edge_color);
            let sw = widgets::color_swatch(&sw_state)
                .key(format!("style-border-{side_slug}-color"))
                .label(format!("{edge_label} Border Color"))
                .on_change({
                    let handle = ctx.handle();
                    move |color: Color| {
                        let cv = ColorValue::from_color(color);
                        handle.update_style(move |s| {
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
                .caption()
                .build()
                .with_style(|s| s.width(46.0).flex_shrink(0.0));

            rows.push(
                hstack(vec![edge_lbl, ni, sw])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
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
            ctx,
            StyleSliderSpec {
                label: "Border Width",
                cache_key: "__style_border_width__",
                slider_key: "style-border-width",
                value: uniform_w,
                default_value: 0.0,
                slider_range: (0.0, 10.0),
                bounds: NON_NEGATIVE,
                precision: 1,
            },
            None,
            |s, v| s.border_width = v.map(Edges::Uniform),
        ));
        rows.push(color_editor(
            ctx,
            "Border Color",
            &uniform_c,
            default_border_color,
            tokens,
            |s, v| s.border_color = v.map(BorderColors::Uniform),
        ));
    }

    vstack(rows).gap(Space::Xs).build()
}

/// Select editor for NodeStyle enums — each option carries its own on_select action.
pub(super) fn style_select_editor(
    ctx: NodeEditorCtx<'_>,
    label_text: &str,
    options: Vec<SelectOption>,
    current: usize,
) -> View {
    let sel_state = ctx.select_state(&format!("__style_{label_text}__"), current);

    let lbl = label(label_text).caption().build();

    let sel = select_items_with_state(&options, &sel_state)
        .label(label_text)
        .theme(ctx.theme)
        .build()
        .fill_width();

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Returns whether a widget renders text that responds to Text style overrides.
pub(super) fn widget_uses_text(widget: &Widget) -> bool {
    widget.uses_text()
}

/// Counts active (non-default) overrides in each style subsection.
pub(super) fn style_override_counts(style: &NodeStyle) -> [(&'static str, usize); 8] {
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
    let spacing_count = usize::from(style.padding.is_some() || style.tokens.padding.is_some())
        + usize::from(style.margin.is_some() || style.tokens.margin.is_some())
        + usize::from(style.tokens.gap.is_some());
    let flex_count = usize::from(style.flex_grow.is_some())
        + usize::from(style.flex_shrink.is_some())
        + usize::from(style.flex_basis.is_some())
        + usize::from(style.flex_wrap.is_some());
    let visual_count = [
        style.opacity.is_some() || style.tokens.opacity.is_some(),
        style.corner_radius.is_some() || style.tokens.corner_radius.is_some(),
        style.border_width.is_some(),
        style.background.is_some(),
        style.border_color.is_some(),
        style.material.is_some(),
        style.shadow.is_some(),
        style.texture_mask.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let three_d_count = [
        style.perspective.is_some(),
        style.perspective_origin.is_some(),
        style.transform_style.is_some(),
        style.rotation_x_deg.is_some(),
        style.rotation_y_deg.is_some(),
        style.rotation_z_deg.is_some(),
        style.translate_z.is_some(),
        style.backface_visibility.is_some(),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let text_count = [
        style.text_tier.is_some(),
        style.font_size.is_some(),
        style.text_color.is_some(),
        style.font_weight.is_some(),
        style.letter_spacing.is_some(),
        style.monospace.is_some(),
        style.tabular_nums.is_some(),
        style
            .font_variations
            .as_ref()
            .is_some_and(|m| !m.is_empty()),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    let align_count =
        usize::from(style.align_items.is_some()) + usize::from(style.justify_content.is_some());
    let interaction_count = usize::from(style.disabled.is_some())
        + usize::from(style.control_size.is_some())
        + usize::from(style.direction.is_some());

    [
        ("Dimensions", dim_count),
        ("Spacing", spacing_count),
        ("Flex", flex_count),
        ("Visual", visual_count),
        ("3D & Perspective", three_d_count),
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

    let body_view = vstack(build_body()).gap(Space::Sm).build().fill_width();

    let mut group = disclosure_group_controlled(
        name,
        is_expanded,
        clone!([expanded_signal => sig], move || {
            sig.update(|set| {
                if set.contains(name) {
                    set.remove(name);
                } else {
                    set.insert(name);
                }
            });
        }),
        move || body_view,
    )
    .theme(theme);

    if override_count > 0 {
        let (badge_bg, badge_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
        let badge = View::new()
            .style(
                Style::new()
                    .padding_left(Space::Px(5.0))
                    .padding_right(Space::Px(5.0))
                    .padding_top(Space::Px(1.0))
                    .padding_bottom(Space::Px(1.0))
                    .corner_radius(Radius::Px(4.0))
                    .background(badge_bg)
                    .pointer_events(false),
            )
            .child(
                label(override_count.to_string())
                    .font_size((small.size - 1.0).max(9.0))
                    .color(badge_fg)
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
    ctx: NodeEditorCtx<'_>,
    variants: &[(&str, T)],
    updater: fn(&mut NodeStyle, Option<T>),
) -> Vec<SelectOption> {
    let mut opts = vec![select_option("Default").on_select({
        let handle = ctx.handle();
        move || {
            handle.update_style(move |style| updater(style, None));
        }
    })];
    for &(name, value) in variants {
        opts.push(select_option(name).on_select({
            let handle = ctx.handle();
            move || {
                handle.update_style(move |style| updater(style, Some(value)));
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
pub(super) fn material_picker_row(
    ctx: NodeEditorCtx<'_>,
    screen_idx: usize,
    project: &Project,
    current: Option<&MaterialRef>,
    on_edit_material: Option<&EditMaterialCallback>,
) -> View {
    let mut options: Vec<SelectOption> = Vec::new();
    let mut selected_idx = 0_usize;

    // 0: None
    options.push(select_option("None").on_select({
        let handle = ctx.handle();
        move || {
            handle.update_style(|s| s.material = None);
        }
    }));

    // Named project materials
    for name in project.materials.keys() {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Named(n)) if n == name) {
            selected_idx = idx;
        }
        let handle = ctx.handle();
        options.push(select_option(format!("{name} (Project)")).on_select(clone!(
            [name => mat_name],
            move || {
                handle.update_style(clone!([mat_name], move |s| {
                    s.material = Some(MaterialRef::Named(mat_name));
                }));
            }
        )));
    }

    // Built-in engine presets
    for &preset in MaterialPreset::ALL {
        let idx = options.len();
        if matches!(current, Some(MaterialRef::Preset(p)) if *p == preset) {
            selected_idx = idx;
        }
        options.push(select_option(preset.label()).on_select({
            let handle = ctx.handle();
            move || {
                handle.update_style(move |s| {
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

    let sel_state = ctx.select_state("__style_material__", selected_idx);

    let picker = select_items_with_state(&options, &sel_state)
        .label("Material")
        .build()
        .fill_width();

    let mut children = vec![label("Material").caption().build(), picker];

    if let Some(mat_ref) = current {
        let mut actions: Vec<View> = Vec::new();
        if let Some(on_edit) = on_edit_material {
            let id = ctx.node_id.to_string();
            actions.push(
                lumina_ui::overlay::Tooltip::new(
                    "Open this material in the Materials workspace to inspect or edit optical layers",
                )
                .trigger(
                    widgets::button("Edit in Materials")
                        .variant(widgets::ButtonVariant::Secondary)
                        .on_click(clone!(
                            [on_edit => cb, mat_ref => mat_clone],
                            move || cb(&mat_clone, screen_idx, &id)
                        ))
                        .build(),
                )
                .build(),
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
                    let handle = ctx.handle();
                    actions.push(
                        lumina_ui::overlay::Tooltip::new(
                            "Convert this shared material into a widget-local inline copy",
                        )
                        .trigger(
                            widgets::button("Detach")
                                .variant(widgets::ButtonVariant::Ghost)
                                .on_click(move || {
                                    let def = MaterialDef {
                                        config: cfg.clone(),
                                        base_preset,
                                    };
                                    handle.update_style(move |s| {
                                        s.material = Some(MaterialRef::Inline(Box::new(def)));
                                    });
                                })
                                .build(),
                        )
                        .build(),
                    );
                }
            }
            MaterialRef::Inline(def) => {
                let id = ctx.node_id.to_string();
                actions.push(
                    lumina_ui::overlay::Tooltip::new(
                        "Promote this inline material to a reusable named project material",
                    )
                    .trigger(
                        widgets::button("Save as Named")
                            .variant(widgets::ButtonVariant::Ghost)
                            .on_click(clone!(
                                [ctx.doc.project => project_sig, ctx.doc.undo => undo, ctx.doc.toasts => toasts, **def => def],
                                move || {
                                    edit::commit(
                                        &project_sig,
                                        &undo,
                                        &toasts,
                                        clone!([id, def], move |proj| {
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
                                        }),
                                    );
                                }
                            ))
                            .build(),
                    )
                    .build(),
                );
            }
        }

        if !actions.is_empty() {
            children.push(hstack(actions).gap(Space::Xs).build());
        }
    }

    vstack(children).gap(Space::Xs).build().fill_width()
}

/// Texture Mask editor inside the Visual style section.
///
/// Stays compact when unset (`Browse…` / `Set Path`); when configured, surfaces
/// a centered thumbnail preview, source path input, `Fit`, `Mode`, `Invert Mask`,
/// `Blur Radius`, and `Offset X` / `Offset Y` controls, plus an inline warning
/// if a non-raster (SVG) asset is referenced.
pub(super) fn texture_mask_editor(
    ctx: NodeEditorCtx<'_>,
    current: Option<&TextureMaskStyle>,
) -> View {
    let theme = ctx.theme;
    let tc = theme.colors();

    let mut header_items = vec![label("Texture Mask").caption().build(), spacer().into()];
    if current.is_some() {
        let handle = ctx.handle();
        header_items.push(
            widgets::button("Clear")
                .key("style-texture-mask-clear")
                .variant(UiButtonVariant::Ghost)
                .theme(theme)
                .on_click(move || {
                    handle.update_style(|s| s.texture_mask = None);
                })
                .build(),
        );
    }
    let header = hstack(header_items).gap(Space::Xs).build().fill_width();

    #[cfg(not(target_arch = "wasm32"))]
    let make_browse_button = |label_text: &'static str, key: &'static str| {
        let handle_browse = ctx.handle();
        widgets::button(label_text)
            .key(key)
            .variant(UiButtonVariant::Secondary)
            .theme(theme)
            .on_click(clone!([ctx.doc => doc_browse], move || {
                let dir = doc_browse.project_dir();
                let mut cfg = lumina::FileDialogConfig::new()
                    .title("Select Mask Image")
                    .filter(lumina::FileFilter::new(
                        "Mask Images",
                        &[
                            "png", "webp", "gif", "jpg", "jpeg", "bmp", "tif", "tiff", "avif",
                            "qoi",
                        ],
                    ));
                if let Some(ref d) = dir {
                    cfg = cfg.directory(d.clone());
                }
                let doc_cb = doc_browse.clone();
                let handle_cb = handle_browse.clone();
                lumina::FileDialog::present_open_file(cfg, move |picked| {
                    let Some(picked) = picked else {
                        return;
                    };
                    match crate::assets::import_image_into_project(&picked, dir.as_deref()) {
                        Ok(rel) => {
                            handle_cb.update_style(move |s| match &mut s.texture_mask {
                                Some(existing) => existing.source = rel,
                                None => s.texture_mask = Some(TextureMaskStyle::new(rel)),
                            });
                            doc_cb.assets_revision.update(|r| *r = r.wrapping_add(1));
                        }
                        Err(err) => {
                            doc_cb.toasts.error(err);
                        }
                    }
                });
            }))
            .build()
    };

    let Some(mask) = current else {
        let mut actions: Vec<View> = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        actions.push(make_browse_button(
            "Browse\u{2026}",
            "style-texture-mask-browse",
        ));
        let handle = ctx.handle();
        actions.push(
            widgets::button("Set Path")
                .key("style-texture-mask-add")
                .variant({
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        UiButtonVariant::Ghost
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        UiButtonVariant::Secondary
                    }
                })
                .theme(theme)
                .on_click(move || {
                    handle.update_style(|s| {
                        s.texture_mask = Some(TextureMaskStyle::default());
                    });
                })
                .build(),
        );
        return vstack(vec![header, hstack(actions).gap(Space::Xs).build()])
            .gap(Space::Xs)
            .build()
            .fill_width();
    };

    #[cfg(not(target_arch = "wasm32"))]
    let status = {
        let dir = ctx.doc.project_dir();
        ctx.doc
            .assets
            .borrow_mut()
            .load_image(&mask.source, dir.as_deref())
    };
    #[cfg(target_arch = "wasm32")]
    let status = ctx.doc.assets.borrow_mut().load_image(&mask.source);

    let is_svg = matches!(
        &status,
        crate::assets::ImageAssetStatus::Loaded(loaded)
            if loaded.kind == crate::assets::ImageKind::Svg
    );

    let thumbnail = crate::assets::render_image_thumbnail(
        &status,
        &mask.source,
        Some(ImageFit::Contain),
        None,
        None,
        crate::assets::ImagePlayback::default(),
        72.0,
        theme,
    );

    let mut rows = vec![header, thumbnail];

    if is_svg {
        rows.push(
            label(
                "Texture masks require a raster image (PNG, WebP, GIF, JPEG); SVG is not supported.",
            )
            .caption()
            .color(tc.warning)
            .build(),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let browse_label = if matches!(status, crate::assets::ImageAssetStatus::Missing { .. }) {
            "Re-link\u{2026}"
        } else {
            "Browse\u{2026}"
        };
        rows.push(
            hstack(vec![make_browse_button(
                browse_label,
                "style-texture-mask-browse",
            )])
            .gap(Space::Xs)
            .build(),
        );
    }

    // Source path
    let src_state = ctx.text_state("__style_texture_mask_source__", &mask.source);
    let src_input = widgets::text_input(&src_state)
        .label("Mask Source")
        .key("style-texture-mask-source")
        .placeholder("assets/mask.png")
        .on_change({
            let handle = ctx.handle();
            move |val: &str| {
                let val = val.to_string();
                handle.update_style(move |s| match &mut s.texture_mask {
                    Some(m) => m.source = val,
                    None => s.texture_mask = Some(TextureMaskStyle::new(val)),
                });
            }
        })
        .build()
        .fill_width();
    rows.push(
        vstack(vec![label("Mask Source").caption().build(), src_input])
            .gap(Space::Xs)
            .build()
            .fill_width(),
    );

    // Fit select
    let fit_idx = TextureMaskFit::ALL
        .iter()
        .position(|&f| f == mask.fit)
        .unwrap_or(0);
    let fit_opts: Vec<SelectOption> = TextureMaskFit::ALL
        .iter()
        .map(|&fit_val| {
            let handle = ctx.handle();
            select_option(fit_val.label()).on_select(move || {
                handle.update_style(move |s| {
                    if let Some(m) = &mut s.texture_mask {
                        m.fit = fit_val;
                    }
                });
            })
        })
        .collect();
    let fit_state = ctx.select_state("__style_texture_mask_fit__", fit_idx);
    rows.push(
        vstack(vec![
            label("Mask Fit").caption().build(),
            select_items_with_state(&fit_opts, &fit_state)
                .label("Mask Fit")
                .build()
                .key("style-texture-mask-fit")
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );

    // Mode select
    let mode_idx = TextureMaskMode::ALL
        .iter()
        .position(|&m| m == mask.mode)
        .unwrap_or(0);
    let mode_opts: Vec<SelectOption> = TextureMaskMode::ALL
        .iter()
        .map(|&mode_val| {
            let handle = ctx.handle();
            select_option(mode_val.label()).on_select(move || {
                handle.update_style(move |s| {
                    if let Some(m) = &mut s.texture_mask {
                        m.mode = mode_val;
                    }
                });
            })
        })
        .collect();
    let mode_state = ctx.select_state("__style_texture_mask_mode__", mode_idx);
    rows.push(
        vstack(vec![
            label("Mask Mode").caption().build(),
            select_items_with_state(&mode_opts, &mode_state)
                .label("Mask Mode")
                .build()
                .key("style-texture-mask-mode")
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );

    // Invert toggle
    let next_invert = !mask.invert;
    rows.push(
        widgets::checkbox(mask.invert, "Invert Mask")
            .build()
            .key("style-texture-mask-invert")
            .on_click_event({
                let handle = ctx.handle();
                move |_| {
                    handle.update_style(move |s| {
                        if let Some(m) = &mut s.texture_mask {
                            m.invert = next_invert;
                        }
                    });
                    EventResult::Consume
                }
            }),
    );

    // Blur radius slider + numeric input
    let blur_num = ctx.number_state("__style_texture_mask_blur__", mask.blur_radius);
    let blur_sig = blur_num.signal();
    let blur_slider = widgets::slider(&blur_sig)
        .label("Mask Blur")
        .key("style-texture-mask-blur")
        .range(MASK_BLUR_RADIUS.min, MASK_BLUR_RADIUS.max)
        .on_change({
            let handle = ctx.handle();
            move |val: f32| {
                let clamped = val.clamp(MASK_BLUR_RADIUS.min, MASK_BLUR_RADIUS.max);
                handle.update_style(move |s| {
                    if let Some(m) = &mut s.texture_mask {
                        m.blur_radius = clamped;
                    }
                });
            }
        })
        .build()
        .flex_fill();
    let blur_input = widgets::number_input(&blur_num)
        .label("Mask Blur")
        .range(MASK_BLUR_RADIUS.min, MASK_BLUR_RADIUS.max)
        .step(1.0)
        .precision(1)
        .on_change({
            let handle = ctx.handle();
            move |val: f32| {
                let clamped = val.clamp(MASK_BLUR_RADIUS.min, MASK_BLUR_RADIUS.max);
                handle.update_style(move |s| {
                    if let Some(m) = &mut s.texture_mask {
                        m.blur_radius = clamped;
                    }
                });
            }
        })
        .build()
        .with_style(|s| s.width(76.0).flex_shrink(0.0));
    rows.push(
        vstack(vec![
            label("Mask Blur").caption().build(),
            hstack(vec![blur_slider, blur_input])
                .gap(Space::Sm)
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );

    // Offset X / Y
    let ox_num = ctx.number_state("__style_texture_mask_offset_x__", mask.offset[0]);
    let oy_num = ctx.number_state("__style_texture_mask_offset_y__", mask.offset[1]);
    let ox_cell = vstack(vec![
        label("Offset X").caption().build(),
        widgets::number_input(&ox_num)
            .label("Mask Offset X")
            .key("style-texture-mask-offset-x")
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .precision(1)
            .on_change({
                let handle = ctx.handle();
                move |val: f32| {
                    let clamped = val.clamp(NUMBER.min, NUMBER.max);
                    handle.update_style(move |s| {
                        if let Some(m) = &mut s.texture_mask {
                            m.offset[0] = clamped;
                        }
                    });
                }
            })
            .build()
            .fill_width(),
    ])
    .gap(Space::Px(2.0))
    .build()
    .flex_fill();
    let oy_cell = vstack(vec![
        label("Offset Y").caption().build(),
        widgets::number_input(&oy_num)
            .label("Mask Offset Y")
            .key("style-texture-mask-offset-y")
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .precision(1)
            .on_change({
                let handle = ctx.handle();
                move |val: f32| {
                    let clamped = val.clamp(NUMBER.min, NUMBER.max);
                    handle.update_style(move |s| {
                        if let Some(m) = &mut s.texture_mask {
                            m.offset[1] = clamped;
                        }
                    });
                }
            })
            .build()
            .fill_width(),
    ])
    .gap(Space::Px(2.0))
    .build()
    .flex_fill();
    rows.push(
        hstack(vec![ox_cell, oy_cell])
            .gap(Space::Sm)
            .build()
            .fill_width(),
    );

    vstack(rows).gap(Space::Xs).build().fill_width()
}

/// Builds the controls inside the collapsed-by-default `"3D & Perspective"`
/// style section: container camera controls for containers, 3D Euler tilt and
/// depth offset for all widgets, and a one-click Reset 3D action when active.
fn build_three_d_section_rows(
    ctx: NodeEditorCtx<'_>,
    widget: &Widget,
    style: &NodeStyle,
) -> Vec<View> {
    let theme = ctx.theme;
    let mut rows: Vec<View> = Vec::new();

    let show_camera = widget.is_container()
        || style.perspective.is_some()
        || style.perspective_origin.is_some()
        || style.transform_style.is_some();

    if show_camera {
        rows.push(
            label("Container Camera")
                .caption()
                .weight(lumina::FontWeight::SemiBold)
                .build(),
        );

        // Perspective Depth preset selector
        let preset_idx = match style.perspective {
            None => 0usize,
            Some(d) if (d - 1200.0).abs() < 0.5 => 1,
            Some(d) if (d - 800.0).abs() < 0.5 => 2,
            Some(d) if (d - 500.0).abs() < 0.5 => 3,
            Some(_) => 4,
        };
        let current_depth = style.perspective.unwrap_or(800.0).clamp(100.0, 4000.0);
        let depth_opts = vec![
            select_option("Off").on_select({
                let handle = ctx.handle();
                move || {
                    handle.update_style(|s| {
                        s.perspective = None;
                        s.perspective_origin = None;
                    });
                }
            }),
            select_option("Subtle (1200)").on_select({
                let handle = ctx.handle();
                move || {
                    handle.update_style(|s| s.perspective = Some(1200.0));
                }
            }),
            select_option("Medium (800)").on_select({
                let handle = ctx.handle();
                move || {
                    handle.update_style(|s| s.perspective = Some(800.0));
                }
            }),
            select_option("Strong (500)").on_select({
                let handle = ctx.handle();
                move || {
                    handle.update_style(|s| s.perspective = Some(500.0));
                }
            }),
            select_option("Custom").on_select({
                let handle = ctx.handle();
                let seed = if matches!(preset_idx, 1..=3) {
                    (current_depth - 50.0).max(100.0)
                } else {
                    current_depth
                };
                move || {
                    handle.update_style(move |s| s.perspective = Some(seed));
                }
            }),
        ];
        let depth_sel_state = ctx.select_state("__style_3d_perspective_preset__", preset_idx);
        rows.push(
            vstack(vec![
                lumina_ui::overlay::Tooltip::new(
                    "Camera distance for 3D child layers; smaller distances exaggerate depth",
                )
                .trigger(label("Perspective Depth").caption().build())
                .build(),
                select_items_with_state(&depth_opts, &depth_sel_state)
                    .label("Perspective Depth")
                    .theme(theme)
                    .build()
                    .key("style-3d-perspective-preset")
                    .fill_width(),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width(),
        );

        if let Some(depth) = style.perspective {
            let depth_num = ctx.number_state("__style_3d_perspective_px__", depth);
            rows.push(
                hstack(vec![
                    label("Pixels").caption().build(),
                    spacer().into(),
                    widgets::number_input(&depth_num)
                        .label("Perspective Depth (px)")
                        .key("style-3d-perspective-px")
                        .range(100.0, 4000.0)
                        .step(50.0)
                        .precision(0)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                let clamped = val.clamp(100.0, 4000.0);
                                handle.update_style(move |s| s.perspective = Some(clamped));
                            }
                        })
                        .build()
                        .with_style(|s| s.width(96.0).flex_shrink(0.0)),
                ])
                .gap(Space::Sm)
                .build()
                .with_style(|s| s.align(AlignItems::Center))
                .fill_width(),
            );

            // Vanishing Point (Horizontal % / Vertical %)
            let [ox, oy] = style.perspective_origin.unwrap_or([0.5, 0.5]);
            let ox_pct = (ox * 100.0).clamp(0.0, 100.0);
            let oy_pct = (oy * 100.0).clamp(0.0, 100.0);
            let ox_num = ctx.number_state("__style_3d_origin_x__", ox_pct);
            let oy_num = ctx.number_state("__style_3d_origin_y__", oy_pct);

            let mut vp_header = vec![label("Vanishing Point").caption().build(), spacer().into()];
            if style.perspective_origin.is_some() {
                vp_header.push(
                    close_icon_btn("Clear Vanishing Point", theme).on_click_event({
                        let handle = ctx.handle();
                        move |_| {
                            handle.update_style(|s| s.perspective_origin = None);
                            EventResult::Consume
                        }
                    }),
                );
            }
            let ox_cell = vstack(vec![
                label("Horizontal %").caption().build(),
                widgets::number_input(&ox_num)
                    .label("Transform Origin Horizontal %")
                    .key("style-3d-origin-x")
                    .range(0.0, 100.0)
                    .step(5.0)
                    .precision(0)
                    .on_change({
                        let handle = ctx.handle();
                        move |val: f32| {
                            let nx = (val.clamp(0.0, 100.0)) / 100.0;
                            handle.update_style(move |s| {
                                let cur_y = s.perspective_origin.map_or(0.5, |o| o[1]);
                                s.perspective_origin =
                                    if (nx - 0.5).abs() < 1e-4 && (cur_y - 0.5).abs() < 1e-4 {
                                        None
                                    } else {
                                        Some([nx, cur_y])
                                    };
                            });
                        }
                    })
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Px(2.0))
            .build()
            .flex_fill();
            let oy_cell = vstack(vec![
                label("Vertical %").caption().build(),
                widgets::number_input(&oy_num)
                    .label("Transform Origin Vertical %")
                    .key("style-3d-origin-y")
                    .range(0.0, 100.0)
                    .step(5.0)
                    .precision(0)
                    .on_change({
                        let handle = ctx.handle();
                        move |val: f32| {
                            let ny = (val.clamp(0.0, 100.0)) / 100.0;
                            handle.update_style(move |s| {
                                let cur_x = s.perspective_origin.map_or(0.5, |o| o[0]);
                                s.perspective_origin =
                                    if (cur_x - 0.5).abs() < 1e-4 && (ny - 0.5).abs() < 1e-4 {
                                        None
                                    } else {
                                        Some([cur_x, ny])
                                    };
                            });
                        }
                    })
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Px(2.0))
            .build()
            .flex_fill();

            rows.push(
                vstack(vec![
                    hstack(vp_header).gap(Space::Xs).build().fill_width(),
                    hstack(vec![ox_cell, oy_cell])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
            );
        }

        let preserve_on = style.transform_style == Some(TransformStyleKind::Preserve3d);
        let preserve_sig = ctx.cache.synced_bool("__style_3d_preserve__", preserve_on);
        rows.push(
            lumina_ui::overlay::Tooltip::new(
                "Keep child layers in shared 3D depth space instead of flattening them",
            )
            .trigger(
                widgets::toggle(&preserve_sig, "Keep Children in 3D")
                    .theme(theme)
                    .on_change({
                        let handle = ctx.handle();
                        move |checked: bool| {
                            handle.update_style(move |s| {
                                s.transform_style =
                                    checked.then_some(TransformStyleKind::Preserve3d);
                            });
                        }
                    })
                    .build()
                    .key("style-3d-preserve"),
            )
            .build(),
        );
    }

    // ── 3D Transform (all widgets) ──────────────────────────────────────
    rows.push(
        label("3D Transform")
            .caption()
            .weight(lumina::FontWeight::SemiBold)
            .build(),
    );

    let make_axis_cell = |caption: &'static str,
                          tip: &'static str,
                          cache_key: &'static str,
                          view_key: &'static str,
                          value: Option<f32>,
                          range: (f32, f32),
                          step: f32,
                          updater: fn(&mut NodeStyle, Option<f32>)|
     -> View {
        let num = ctx.number_state(cache_key, value.unwrap_or(0.0));
        let (lo, hi) = range;
        vstack(vec![
            lumina_ui::overlay::Tooltip::new(tip)
                .trigger(label(caption).caption().build())
                .build(),
            widgets::number_input(&num)
                .label(caption)
                .key(view_key)
                .range(lo, hi)
                .step(step)
                .precision(1)
                .on_change({
                    let handle = ctx.handle();
                    move |val: f32| {
                        let clamped = val.clamp(lo, hi);
                        let next = (clamped.abs() >= 0.001).then_some(clamped);
                        handle.update_style(move |s| updater(s, next));
                    }
                })
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(2.0))
        .build()
        .flex_fill()
    };

    let rx_cell = make_axis_cell(
        "Tilt X",
        "Tilt forward or backward in degrees (-180 to 180)",
        "__style_3d_rot_x__",
        "style-3d-rot-x",
        style.rotation_x_deg,
        (-180.0, 180.0),
        1.0,
        |s, v| s.rotation_x_deg = v,
    );
    let ry_cell = make_axis_cell(
        "Turn Y",
        "Turn left or right in degrees (-180 to 180)",
        "__style_3d_rot_y__",
        "style-3d-rot-y",
        style.rotation_y_deg,
        (-180.0, 180.0),
        1.0,
        |s, v| s.rotation_y_deg = v,
    );
    let rz_cell = make_axis_cell(
        "Spin Z",
        "Spin clockwise or counterclockwise in degrees (-180 to 180)",
        "__style_3d_rot_z__",
        "style-3d-rot-z",
        style.rotation_z_deg,
        (-180.0, 180.0),
        1.0,
        |s, v| s.rotation_z_deg = v,
    );
    let tz_cell = make_axis_cell(
        "Depth Offset",
        "Move closer to or further from the viewer in pixels (-500 to 500)",
        "__style_3d_translate_z__",
        "style-3d-translate-z",
        style.translate_z,
        (-500.0, 500.0),
        2.0,
        |s, v| s.translate_z = v,
    );

    rows.push(
        hstack(vec![rx_cell, ry_cell])
            .gap(Space::Sm)
            .build()
            .fill_width(),
    );
    rows.push(
        hstack(vec![rz_cell, tz_cell])
            .gap(Space::Sm)
            .build()
            .fill_width(),
    );

    let backface_hidden = style.backface_visibility == Some(BackfaceVisibilityKind::Hidden);
    let backface_sig = ctx
        .cache
        .synced_bool("__style_3d_backface__", backface_hidden);
    rows.push(
        lumina_ui::overlay::Tooltip::new(
            "Hide this layer when rotated more than 90 degrees away from the viewer",
        )
        .trigger(
            widgets::toggle(&backface_sig, "Hide Back Face")
                .theme(theme)
                .on_change({
                    let handle = ctx.handle();
                    move |checked: bool| {
                        handle.update_style(move |s| {
                            s.backface_visibility =
                                checked.then_some(BackfaceVisibilityKind::Hidden);
                        });
                    }
                })
                .build()
                .key("style-3d-backface"),
        )
        .build(),
    );

    if style.has_any_3d() {
        let handle = ctx.handle();
        rows.push(
            hstack(vec![
                spacer().into(),
                lumina_ui::overlay::Tooltip::new(
                    "Clear all 3D and perspective overrides on this widget",
                )
                .trigger(
                    widgets::button("Reset 3D")
                        .key("style-3d-reset")
                        .variant(UiButtonVariant::Ghost)
                        .theme(theme)
                        .on_click(move || {
                            handle.update_style(NodeStyle::clear_3d);
                        })
                        .build(),
                )
                .build(),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width(),
        );
    }

    rows
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_style_editors(
    ctx: NodeEditorCtx<'_>,
    screen_idx: usize,
    project: &Project,
    active_pole: crate::theme_editor::ThemePole,
    widget: &Widget,
    style: &NodeStyle,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
    on_edit_material: Option<&EditMaterialCallback>,
) -> Vec<View> {
    let theme = ctx.theme;
    let app_tc = crate::design_lint::project_active_theme_colors(project, active_pole);
    let resolved_tokens = ResolvedTokens::from_project(project, active_pole);
    let contrast_info =
        crate::design_lint::evaluate_node_contrast(project, screen_idx, ctx.node_id, active_pole);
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
                    true,
                    NodeStyle::set_width as fn(&mut NodeStyle, Option<Dimension>),
                ),
                ("Height", &style.height, true, NodeStyle::set_height as _),
                (
                    "Min Width",
                    &style.min_width,
                    false,
                    NodeStyle::set_min_width as _,
                ),
                (
                    "Min Height",
                    &style.min_height,
                    false,
                    NodeStyle::set_min_height as _,
                ),
                (
                    "Max Width",
                    &style.max_width,
                    false,
                    NodeStyle::set_max_width as _,
                ),
                (
                    "Max Height",
                    &style.max_height,
                    false,
                    NodeStyle::set_max_height as _,
                ),
            ]
            .into_iter()
            .map(|(name, value, allow_intrinsic, updater)| {
                dimension_editor(ctx, name, value, allow_intrinsic, updater)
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
            let mut rows = vec![
                edges_editor(
                    ctx,
                    "Padding",
                    &style.padding,
                    style.tokens.padding.as_deref(),
                    &resolved_tokens,
                    |s, v| s.padding = v,
                    |s, t| s.tokens.padding = t,
                ),
                edges_editor(
                    ctx,
                    "Margin",
                    &style.margin,
                    style.tokens.margin.as_deref(),
                    &resolved_tokens,
                    |s, v| s.margin = v,
                    |s, t| s.tokens.margin = t,
                ),
            ];
            if matches!(widget, Widget::VStack { .. } | Widget::HStack { .. }) {
                let spacing_entries: Vec<(String, String)> = resolved_tokens
                    .spacing_names()
                    .into_iter()
                    .map(|name| {
                        let px = resolved_tokens.spacing.get(&name).copied().unwrap_or(0.0);
                        (name.clone(), format!("{name} ({px:.0} px)"))
                    })
                    .collect();
                let mut gap_hdr = vec![label("Gap Token").caption().build(), spacer().into()];
                if let Some(ref tok) = style.tokens.gap {
                    gap_hdr.push(token_pill(tok, theme));
                }
                let gap_picker = token_select_row(
                    ctx,
                    "gap",
                    "Gap token",
                    style.tokens.gap.as_deref(),
                    &spacing_entries,
                    {
                        let handle = ctx.handle();
                        move |tok| {
                            handle.update_style(move |s| s.tokens.gap = tok);
                        }
                    },
                );
                rows.push(
                    vstack(vec![
                        hstack(gap_hdr).gap(Space::Xs).build().fill_width(),
                        gap_picker,
                    ])
                    .gap(Space::Xs)
                    .build(),
                );
            }
            rows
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
            let mut rows = vec![
                slider_row(
                    ctx,
                    StyleSliderSpec {
                        label: "Flex Grow",
                        cache_key: "__style_flex_grow__",
                        slider_key: "style-flex-grow",
                        value: style.flex_grow,
                        default_value: 0.0,
                        slider_range: (0.0, 10.0),
                        bounds: NON_NEGATIVE,
                        precision: 1,
                    },
                    None,
                    |s, v| s.flex_grow = v,
                ),
                slider_row(
                    ctx,
                    StyleSliderSpec {
                        label: "Flex Shrink",
                        cache_key: "__style_flex_shrink__",
                        slider_key: "style-flex-shrink",
                        value: style.flex_shrink,
                        default_value: 1.0,
                        slider_range: (0.0, 10.0),
                        bounds: NON_NEGATIVE,
                        precision: 1,
                    },
                    None,
                    |s, v| s.flex_shrink = v,
                ),
                dimension_editor(
                    ctx,
                    "Flex Basis",
                    &style.flex_basis,
                    true,
                    NodeStyle::set_flex_basis,
                ),
            ];
            if widget.is_container() || style.flex_wrap.is_some() {
                rows.push(style_select_editor(
                    ctx,
                    "Wrap",
                    make_enum_options(
                        ctx,
                        &[
                            ("No Wrap", FlexWrap::NoWrap),
                            ("Wrap", FlexWrap::Wrap),
                            ("Wrap Reverse", FlexWrap::WrapReverse),
                            ("Balance", FlexWrap::Balance),
                            ("Balance Reverse", FlexWrap::BalanceReverse),
                        ],
                        |s, v| s.flex_wrap = v,
                    ),
                    match &style.flex_wrap {
                        None => 0,
                        Some(FlexWrap::NoWrap) => 1,
                        Some(FlexWrap::Wrap) => 2,
                        Some(FlexWrap::WrapReverse) => 3,
                        Some(FlexWrap::Balance) => 4,
                        Some(FlexWrap::BalanceReverse) => 5,
                        Some(_) => 0,
                    },
                ));
            }
            rows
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
            let eff_radius = resolved_tokens.effective_corner_radius(style);
            let is_full_radius = style.tokens.corner_radius.as_deref() == Some("full")
                || eff_radius.is_some_and(|r| (r - full_radius).abs() < 0.01);
            let full_radius_btn = lumina_ui::overlay::Tooltip::new(if is_full_radius {
                "Clear full pill corner radius"
            } else {
                "Set full pill / circle corner radius (9999px)"
            })
            .key("style-corner-radius-full")
            .trigger(
                widgets::button("Full")
                    .key("style-corner-radius-full")
                    .variant(widgets::ButtonVariant::Ghost)
                    .active(is_full_radius)
                    .build()
                    .on_click_event({
                        let handle = ctx.handle();
                        move |_| {
                            handle.update_style(move |s| {
                                s.tokens.corner_radius = None;
                                s.corner_radius = if is_full_radius {
                                    None
                                } else {
                                    Some(full_radius)
                                };
                            });
                            EventResult::Consume
                        }
                    }),
            )
            .build()
            .no_shrink();
            let opacity_entries: Vec<(String, String)> = resolved_tokens
                .opacity_names()
                .into_iter()
                .map(|name| {
                    let v = resolved_tokens.opacity.get(&name).copied().unwrap_or(1.0);
                    (name.clone(), format!("{name} ({:.0}%)", v * 100.0))
                })
                .collect();
            let opacity_tok_picker = token_select_row(
                ctx,
                "opacity",
                "Opacity token",
                style.tokens.opacity.as_deref(),
                &opacity_entries,
                {
                    let handle = ctx.handle();
                    let fallback = resolved_tokens.effective_opacity(style);
                    move |tok| {
                        handle.update_style(move |s| {
                            if let Some(name) = tok {
                                s.tokens.opacity = Some(name);
                                s.opacity = None;
                            } else {
                                s.tokens.opacity = None;
                                if let Some(v) = fallback {
                                    s.opacity = Some(v);
                                }
                            }
                        });
                    }
                },
            );
            let radius_entries: Vec<(String, String)> = resolved_tokens
                .radius_names()
                .into_iter()
                .map(|name| {
                    let v = resolved_tokens.radii.get(&name).copied().unwrap_or(0.0);
                    let disp = if v >= 999.0 {
                        format!("{name} (pill)")
                    } else {
                        format!("{name} ({v:.0} px)")
                    };
                    (name, disp)
                })
                .collect();
            let radius_tok_picker = token_select_row(
                ctx,
                "corner_radius",
                "Corner radius token",
                style.tokens.corner_radius.as_deref(),
                &radius_entries,
                {
                    let handle = ctx.handle();
                    let fallback = eff_radius;
                    move |tok| {
                        handle.update_style(move |s| {
                            if let Some(name) = tok {
                                s.tokens.corner_radius = Some(name);
                                s.corner_radius = None;
                            } else {
                                s.tokens.corner_radius = None;
                                if let Some(v) = fallback {
                                    s.corner_radius = Some(v);
                                }
                            }
                        });
                    }
                },
            );
            let shadow_variants: Vec<(&str, ShadowToken)> =
                ShadowToken::ALL.iter().map(|&s| (s.label(), s)).collect();
            let shadow_select = style_select_editor(
                ctx,
                "Shadow",
                make_enum_options(ctx, &shadow_variants, |s, v| s.shadow = v),
                style
                    .shadow
                    .and_then(|s| ShadowToken::ALL.iter().position(|&c| c == s))
                    .map_or(0, |i| i + 1),
            );
            let mut visual_rows = vec![
                slider_row(
                    ctx,
                    StyleSliderSpec {
                        label: "Opacity",
                        cache_key: "__style_opacity__",
                        slider_key: "style-opacity",
                        value: resolved_tokens.effective_opacity(style),
                        default_value: 1.0,
                        slider_range: (0.0, 1.0),
                        bounds: UNIT,
                        precision: 2,
                    },
                    style
                        .tokens
                        .opacity
                        .as_deref()
                        .map(|t| token_pill(t, theme)),
                    |s, v| {
                        s.tokens.opacity = None;
                        s.opacity = v;
                    },
                ),
                opacity_tok_picker,
                slider_row(
                    ctx,
                    StyleSliderSpec {
                        label: "Corner Radius",
                        cache_key: "__style_corner_radius__",
                        slider_key: "style-corner-radius",
                        value: eff_radius,
                        default_value: 0.0,
                        slider_range: (0.0, 64.0),
                        bounds: NON_NEGATIVE,
                        precision: 1,
                    },
                    Some(full_radius_btn),
                    |s, v| {
                        s.tokens.corner_radius = None;
                        s.corner_radius = v;
                    },
                ),
                radius_tok_picker,
                shadow_select,
                color_editor(
                    ctx,
                    "Background",
                    &style.background,
                    app_tc.surface,
                    &resolved_tokens,
                    |s, v| s.background = v,
                ),
            ];
            if style.background.is_some()
                && let Some(ref info) = contrast_info
            {
                visual_rows.push(inline_contrast_badge(ctx, info, true));
            }
            visual_rows.push(border_editor(ctx, style, app_tc.border, &resolved_tokens));
            visual_rows.push(material_picker_row(
                ctx,
                screen_idx,
                project,
                style.material.as_ref(),
                on_edit_material,
            ));
            visual_rows.push(texture_mask_editor(ctx, style.texture_mask.as_ref()));
            visual_rows
        },
    ));

    // ── 3D & Perspective (collapsed by default) ─────────────────────────
    items.push(collapsible_style_section(
        "3D & Perspective",
        count_of("3D & Perspective"),
        expanded.contains("3D & Perspective"),
        expanded_signal,
        theme,
        || build_three_d_section_rows(ctx, widget, style),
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
                    ctx,
                    "Text Tier",
                    make_enum_options(ctx, &tier_variants, |s, v| s.text_tier = v),
                    style
                        .text_tier
                        .and_then(|t| DescTextTier::ALL.iter().position(|&c| c == t))
                        .map_or(0, |i| i + 1),
                );
                let tier_size = style
                    .text_tier
                    .map_or(14.0, |t| resolved_tokens.resolve_typography(t).size);
                let fs_val = style.font_size.unwrap_or(tier_size);
                let fs_num = ctx.number_state("__style_font_size__", fs_val);
                let mut fs_header = vec![label("Font Size").caption().build(), spacer().into()];
                if style.font_size.is_some() {
                    fs_header.push(close_icon_btn("Clear Font Size", theme).on_click_event({
                        let handle = ctx.handle();
                        move |_| {
                            handle.update_style(|s| s.font_size = None);
                            EventResult::Consume
                        }
                    }));
                }
                let font_size = vstack(vec![
                    hstack(fs_header).gap(Space::Xs).build().fill_width(),
                    widgets::number_input(&fs_num)
                        .label("Font Size")
                        .range(FONT_SIZE.min, FONT_SIZE.max)
                        .precision(1)
                        .step(1.0)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                handle.update_style(move |s| {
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
                    ctx,
                    "Text Color",
                    &style.text_color,
                    app_tc.text,
                    &resolved_tokens,
                    |s, v| s.text_color = v,
                );
                let font_weight = style_select_editor(
                    ctx,
                    "Font Weight",
                    make_enum_options(
                        ctx,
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
                );
                let mut text_rows = vec![tier_select, font_size, text_color];
                if let Some(ref info) = contrast_info {
                    text_rows.push(inline_contrast_badge(ctx, info, true));
                }
                text_rows.push(font_weight);

                let supports_tracking =
                    matches!(widget, Widget::Label { .. } | Widget::RichLabel { .. })
                        || style.letter_spacing.is_some();
                if supports_tracking {
                    let tier_ls = style.text_tier.map_or(0.0, |t| {
                        resolved_tokens.resolve_typography(t).letter_spacing
                    });
                    let ls_val = style.letter_spacing.unwrap_or(tier_ls);
                    let ls_num = ctx.number_state("__style_letter_spacing__", ls_val);
                    let mut ls_header = vec![
                        label("Letter Spacing (px)").caption().build(),
                        spacer().into(),
                    ];
                    if style.letter_spacing.is_some() {
                        ls_header.push(
                            close_icon_btn("Clear Letter Spacing", theme).on_click_event({
                                let handle = ctx.handle();
                                move |_| {
                                    handle.update_style(|s| s.letter_spacing = None);
                                    EventResult::Consume
                                }
                            }),
                        );
                    }
                    text_rows.push(
                        vstack(vec![
                            hstack(ls_header).gap(Space::Xs).build().fill_width(),
                            widgets::number_input(&ls_num)
                                .label("Letter Spacing")
                                .range(-4.0, 16.0)
                                .step(0.1)
                                .precision(2)
                                .on_change({
                                    let handle = ctx.handle();
                                    move |val: f32| {
                                        handle.update_style(move |s| {
                                            s.letter_spacing = if (val - tier_ls).abs() < 0.001 {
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
                        .build(),
                    );
                }

                let supports_mono = matches!(
                    widget,
                    Widget::Label { .. }
                        | Widget::RichLabel { .. }
                        | Widget::TextInput { .. }
                        | Widget::TextArea { .. }
                ) || style.monospace.is_some();
                if supports_mono {
                    let mono_on = style.monospace.unwrap_or(false);
                    let new_val = !mono_on;
                    text_rows.push(
                        widgets::checkbox(mono_on, "Monospace (theme mono font)")
                            .build()
                            .on_click_event({
                                let handle = ctx.handle();
                                move |_| {
                                    handle.update_style(move |s| {
                                        s.monospace = new_val.then_some(true);
                                    });
                                    EventResult::Consume
                                }
                            }),
                    );
                }

                let supports_tnum =
                    matches!(widget, Widget::Label { .. } | Widget::RichLabel { .. })
                        || style.tabular_nums.is_some();
                if supports_tnum {
                    let tnum_on = style.tabular_nums.unwrap_or(false);
                    let new_val = !tnum_on;
                    text_rows.push(
                        widgets::checkbox(tnum_on, "Tabular Numbers (fixed-width digits)")
                            .build()
                            .on_click_event({
                                let handle = ctx.handle();
                                move |_| {
                                    handle.update_style(move |s| {
                                        s.tabular_nums = new_val.then_some(true);
                                    });
                                    EventResult::Consume
                                }
                            }),
                    );
                }

                let supports_variations = matches!(
                    widget,
                    Widget::Label { .. }
                        | Widget::RichLabel { .. }
                        | Widget::TextInput { .. }
                        | Widget::TextArea { .. }
                ) || style
                    .font_variations
                    .as_ref()
                    .is_some_and(|m| !m.is_empty());
                if supports_variations {
                    const STANDARD_AXES: &[(&str, &str, f32, f32, f32, f32, usize)] = &[
                        ("wght", "Weight", 400.0, 100.0, 900.0, 10.0, 0),
                        ("wdth", "Width", 100.0, 50.0, 200.0, 2.0, 0),
                        ("slnt", "Slant", 0.0, -20.0, 20.0, 0.5, 1),
                        ("opsz", "Optical Size", 14.0, 6.0, 144.0, 1.0, 1),
                        ("GRAD", "Grade", 0.0, -200.0, 200.0, 5.0, 0),
                    ];
                    let active_map = style.font_variations.as_ref();
                    let mut axis_rows: Vec<View> = Vec::new();
                    if let Some(vars) = active_map {
                        for (tag, &val) in vars {
                            let (axis_label, min_v, max_v, step_v, prec) =
                                STANDARD_AXES.iter().find(|(t, ..)| t == tag).map_or(
                                    (tag.as_str(), -1000.0, 1000.0, 1.0, 1),
                                    |(_, lbl, _, lo, hi, st, p)| (*lbl, *lo, *hi, *st, *p),
                                );
                            let num_state =
                                ctx.number_state(&format!("__style_font_var_{tag}__"), val);
                            let tag_for_change = tag.clone();
                            let tag_for_remove = tag.clone();
                            axis_rows.push(
                                vstack(vec![
                                    hstack(vec![
                                        label(axis_label).caption().build(),
                                        spacer().into(),
                                        close_icon_btn(format!("Remove {axis_label} Axis"), theme)
                                            .on_click_event({
                                                let handle = ctx.handle();
                                                move |_| {
                                                    let key = tag_for_remove.clone();
                                                    handle.update_style(move |s| {
                                                        if let Some(ref mut map) = s.font_variations
                                                        {
                                                            map.remove(&key);
                                                            if map.is_empty() {
                                                                s.font_variations = None;
                                                            }
                                                        }
                                                    });
                                                    EventResult::Consume
                                                }
                                            }),
                                    ])
                                    .gap(Space::Xs)
                                    .build()
                                    .fill_width(),
                                    widgets::number_input(&num_state)
                                        .label(axis_label)
                                        .range(min_v, max_v)
                                        .step(step_v)
                                        .precision(prec)
                                        .on_change({
                                            let handle = ctx.handle();
                                            move |new_val: f32| {
                                                let key = tag_for_change.clone();
                                                handle.update_style(move |s| {
                                                    s.font_variations
                                                        .get_or_insert_with(
                                                            std::collections::BTreeMap::new,
                                                        )
                                                        .insert(key, new_val);
                                                });
                                            }
                                        })
                                        .build(),
                                ])
                                .gap(Space::Xs)
                                .build(),
                            );
                        }
                    }

                    let remaining: Vec<_> = STANDARD_AXES
                        .iter()
                        .filter(|(tag, ..)| !active_map.is_some_and(|m| m.contains_key(*tag)))
                        .collect();
                    if !remaining.is_empty() {
                        let mut opts = vec![select_option("Add Axis\u{2026}")];
                        for &&(tag, axis_label, default_val, ..) in &remaining {
                            let handle = ctx.handle();
                            opts.push(select_option(axis_label).on_select(move || {
                                handle.update_style(move |s| {
                                    s.font_variations
                                        .get_or_insert_with(std::collections::BTreeMap::new)
                                        .insert(tag.to_string(), default_val);
                                });
                            }));
                        }
                        let sel_state = ctx.select_state("__style_font_var_add__", 0);
                        axis_rows.push(
                            select_items_with_state(&opts, &sel_state)
                                .label("Add Variable Font Axis")
                                .theme(theme)
                                .build()
                                .fill_width(),
                        );
                    }

                    text_rows.push(
                        vstack(
                            std::iter::once(label("Variable Font Axes").caption().build())
                                .chain(axis_rows)
                                .collect::<Vec<_>>(),
                        )
                        .gap(Space::Xs)
                        .build(),
                    );
                }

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
                        ctx,
                        "Align Items",
                        make_enum_options(
                            ctx,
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
                    ),
                    style_select_editor(
                        ctx,
                        "Justify Content",
                        make_enum_options(
                            ctx,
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
            let size_variants: Vec<(&str, DescControlSize)> = DescControlSize::ALL
                .iter()
                .map(|&cs| (cs.label(), cs))
                .collect();
            let control_size_select = style_select_editor(
                ctx,
                "Control Size",
                make_enum_options(ctx, &size_variants, |s, v| s.control_size = v),
                style
                    .control_size
                    .and_then(|cs| DescControlSize::ALL.iter().position(|&c| c == cs))
                    .map_or(0, |i| i + 1),
            );
            let dir_variants: Vec<(&str, LayoutDirection)> = LayoutDirection::ALL
                .iter()
                .map(|&d| (d.label(), d))
                .collect();
            let direction_select = style_select_editor(
                ctx,
                "Direction",
                make_enum_options(ctx, &dir_variants, |s, v| s.direction = v),
                style
                    .direction
                    .and_then(|d| LayoutDirection::ALL.iter().position(|&v| v == d))
                    .map_or(0, |i| i + 1),
            );
            let disabled_val = style.disabled.unwrap_or(false);
            vec![
                control_size_select,
                direction_select,
                widgets::checkbox(disabled_val, "Disabled")
                    .build()
                    .on_click_event({
                        let handle = ctx.handle();
                        let new_val = !disabled_val;
                        move |_| {
                            handle.update_style(move |s| {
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
