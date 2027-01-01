//! Responsive layout editors: multi-artboard management, breakpoints, responsive scope overrides, and screen presentation.

use std::collections::HashSet;

use lumina::{Color, CursorStyle, EventResult, FontWeight, Role, Signal, View, clone};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::Space;
use lumina_ui::widgets::{
    self, AlertVariant, SelectOption, alert, select_items_with_state, select_option,
};
use lumina_ui::{Radius, StateStore};

use crate::description::{
    Artboard, DEFAULT_ARTBOARD_GAP, DEFAULT_DRAWER_SIZE, DEFAULT_MODAL_MAX_WIDTH, DrawerEdgeKind,
    Project, ProjectBreakpoints, ResponsiveSizeClass, Screen, ScreenPresentation, SheetDetent,
    StackDirection, WidgetNode, WindowBackdrop,
};
use crate::validation::{DETENT_FRACTION, NON_NEGATIVE, SCREEN_SIZE, TRAFFIC_LIGHT_INSET};

use super::helpers::close_icon_btn;
use super::style::collapsible_style_section;
use super::{DocRef, InspectorState, NodeEditorCtx};

/// Multi-artboard management section: list side-by-side artboards, focus, add from presets,
/// duplicate, remove, configure gap, and reset auto-arrangement (§1.10).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_artboards_manager_section(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &StateStore,
    screen_idx: usize,
    proj: &Project,
    effective_abs: &[Artboard],
    active_ab_idx: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let mut items: Vec<View> = Vec::new();

    let (ab_active_bg, ab_active_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.14);
    for (i, ab) in effective_abs.iter().enumerate() {
        let is_active = i == active_ab_idx;
        let cls = proj.breakpoints.classify(ab.width);
        let row_bg = if is_active {
            ab_active_bg
        } else {
            Color::TRANSPARENT
        };
        let mut row_children = vec![
            label(format!(
                "{} \u{00B7} {}\u{00D7}{} \u{00B7} {}",
                ab.name,
                ab.width.round() as i32,
                ab.height.round() as i32,
                cls.label()
            ))
            .caption()
            .color(if is_active { ab_active_fg } else { tc.text })
            .weight(if is_active {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .build()
            .flex_fill(),
            lumina_ui::overlay::Tooltip::new(format!("Duplicate artboard {}", ab.name))
                .trigger(
                    widgets::button("Duplicate")
                        .variant(widgets::ButtonVariant::Ghost)
                        .build()
                        .on_click_event(clone!(
                            [doc, inspector.active_artboard => active_sig, inspector.on_fit_canvas => on_fit],
                            move |_| {
                                doc.update_project(move |proj| {
                                    proj.materialize_artboards(screen_idx);
                                    if let Some(src) = proj.artboards.get(i).cloned() {
                                        let mut copy = Artboard::new(
                                            format!("{} Copy", src.name),
                                            src.width,
                                            src.height,
                                        );
                                        copy.show_bezel = src.show_bezel;
                                        proj.artboards.push(copy);
                                    }
                                });
                                let new_len = doc.project.get_untracked().artboards.len();
                                active_sig.set(new_len.saturating_sub(1));
                                if let Some(fit) = &on_fit {
                                    fit();
                                }
                                EventResult::Consume
                            }
                        )),
                )
                .build()
                .no_shrink(),
        ];
        if effective_abs.len() > 1 {
            row_children.push(
                close_icon_btn(format!("Remove artboard {}", ab.name), theme).on_click_event(
                    clone!(
                        [doc, inspector.active_artboard => active_sig, inspector.on_fit_canvas => on_fit],
                        move |_| {
                            doc.update_project(move |proj| {
                                if i < proj.artboards.len() && proj.artboards.len() > 1 {
                                    proj.artboards.remove(i);
                                    if proj.artboards.len() == 1
                                        && let Some(only) = proj.artboards.first()
                                        && let Some(s) = proj.screens.get_mut(screen_idx)
                                    {
                                        s.width = only.width;
                                        s.height = only.height;
                                    }
                                }
                            });
                            let remaining = doc
                                .project
                                .get_untracked()
                                .effective_artboards(screen_idx)
                                .len();
                            if active_sig.get_untracked() >= remaining {
                                active_sig.set(remaining.saturating_sub(1));
                            }
                            if let Some(fit) = &on_fit {
                                fit();
                            }
                            EventResult::Consume
                        }
                    ),
                ),
            );
        }

        items.push(
            hstack(row_children)
                .gap(Space::Xs)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(3.0), Space::Px(6.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(row_bg)
                        .cursor(CursorStyle::Pointer)
                })
                .on_click_event(clone!([inspector.active_artboard => active_sig], move |_| {
                    active_sig.set(i);
                    EventResult::Consume
                })),
        );
    }

    // Quick add-artboard buttons for side-by-side responsive comparison
    let add_presets: &[(&str, f32, f32, bool)] = &[
        ("Mobile", 390.0, 844.0, true),
        ("Tablet", 820.0, 1180.0, false),
        ("Wide", 1280.0, 800.0, false),
    ];
    let add_buttons: Vec<View> = add_presets
        .iter()
        .map(|&(ab_title, pw, ph, bezel)| {
            let ab_name = ab_title.to_string();
            lumina_ui::overlay::Tooltip::new(format!(
                "Add a {ab_title} artboard ({}×{})",
                pw as i32, ph as i32
            ))
            .trigger(
                widgets::button(ab_title)
                    .key(format!(
                        "inspector-add-artboard-{}",
                        ab_name.to_ascii_lowercase()
                    ))
                    .icon(lumina_ui::WidgetIcons::builtin().plus)
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .on_click_event(clone!(
                        [doc, inspector.active_artboard => active_sig, inspector.on_fit_canvas => on_fit],
                        move |_| {
                            doc.update_project(clone!([ab_name => name], move |proj| {
                                proj.materialize_artboards(screen_idx);
                                let mut ab = Artboard::new(name, pw, ph);
                                ab.show_bezel = bezel;
                                proj.artboards.push(ab);
                            }));
                            let new_len = doc.project.get_untracked().artboards.len();
                            active_sig.set(new_len.saturating_sub(1));
                            if let Some(fit) = &on_fit {
                                fit();
                            }
                            EventResult::Consume
                        }
                    )),
            )
            .build()
            .no_shrink()
        })
        .collect();
    items.push(hstack(add_buttons).gap(Space::Xs).build().fill_width());

    if effective_abs.len() > 1 {
        let gap_num = cache.number("__artboard_gap__", proj.artboard_gap);
        let any_manual_pos = proj.artboards.iter().any(|a| a.position.is_some());
        let mut layout_row = vec![
            label("Gap").caption().build(),
            widgets::number_input(&gap_num)
                .range(0.0, 500.0)
                .step(8.0)
                .on_change(clone!([doc], move |val: f32| {
                    doc.update_project(move |p| {
                        p.artboard_gap = val.clamp(0.0, 500.0);
                    });
                }))
                .build()
                .with_style(|s| s.width(72.0)),
            spacer().into(),
        ];
        if any_manual_pos {
            layout_row.push(
                widgets::button("Auto-Arrange")
                    .variant(widgets::ButtonVariant::Ghost)
                    .build()
                    .on_click_event(clone!([doc, inspector.on_fit_canvas => on_fit], move |_| {
                        doc.update_project(|p| {
                            for a in &mut p.artboards {
                                a.position = None;
                            }
                            if p.artboard_gap < 0.0 {
                                p.artboard_gap = DEFAULT_ARTBOARD_GAP;
                            }
                        });
                        if let Some(fit) = &on_fit {
                            fit();
                        }
                        EventResult::Consume
                    })),
            );
        }
        items.push(hstack(layout_row).gap(Space::Xs).build().fill_width());
    }

    items
}

/// Project-level responsive breakpoints (`compact`, `expanded`) and optional
/// exported minimum window size section (§1.10).
pub(super) fn build_breakpoints_section(
    doc: &DocRef,
    cache: &StateStore,
    proj: &Project,
) -> Vec<View> {
    let bp = proj.breakpoints;
    let compact_num = cache.number("__bp_compact__", bp.compact);
    let expanded_num = cache.number("__bp_expanded__", bp.expanded);

    let compact_col = vstack(vec![
        label("Compact <").body().secondary().build(),
        widgets::number_input(&compact_num)
            .range(100.0, (bp.expanded - 1.0).max(100.0))
            .step(10.0)
            .on_change(clone!([doc], move |val: f32| {
                doc.update_project(move |p| {
                    let clamped = val.clamp(100.0, (p.breakpoints.expanded - 1.0).max(100.0));
                    p.breakpoints.compact = clamped;
                });
            }))
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .flex_fill();

    let expanded_col = vstack(vec![
        label("Expanded \u{2265}").body().secondary().build(),
        widgets::number_input(&expanded_num)
            .range(bp.compact + 1.0, SCREEN_SIZE.max)
            .step(10.0)
            .on_change(clone!([doc], move |val: f32| {
                doc.update_project(move |p| {
                    let clamped = val.clamp(p.breakpoints.compact + 1.0, SCREEN_SIZE.max);
                    p.breakpoints.expanded = clamped;
                });
            }))
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .flex_fill();

    let mut items = vec![
        hstack(vec![compact_col, expanded_col])
            .gap(Space::Sm)
            .build()
            .fill_width(),
        label(format!(
            "Compact {} \u{00B7} Regular {} \u{00B7} Expanded {}",
            bp.range_label(ResponsiveSizeClass::Compact),
            bp.range_label(ResponsiveSizeClass::Regular),
            bp.range_label(ResponsiveSizeClass::Expanded),
        ))
        .caption()
        .build(),
    ];

    if !bp.is_default() {
        items.push(
            widgets::button("Reset to Defaults (600 / 1024)")
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_click_event(clone!([doc], move |_| {
                    doc.update_project(|p| {
                        p.breakpoints = ProjectBreakpoints::default();
                    });
                    EventResult::Consume
                })),
        );
    }

    // Optional exported minimum window size (.min_size(w, h))
    let has_min = proj.min_window_size.is_some();
    items.push(
        widgets::checkbox(has_min, "Export min window size")
            .build()
            .on_click_event(clone!([doc], move |_| {
                doc.update_project(move |p| {
                    if has_min {
                        p.min_window_size = None;
                    } else {
                        p.min_window_size = Some([320.0, 480.0]);
                    }
                });
                EventResult::Consume
            })),
    );
    if let Some([mw, mh]) = proj.min_window_size {
        let mw_num = cache.number("__min_win_w__", mw);
        let mh_num = cache.number("__min_win_h__", mh);
        let mw_col = vstack(vec![
            label("Min W").caption().build(),
            widgets::number_input(&mw_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change(clone!([doc], move |val: f32| {
                    doc.update_project(move |p| {
                        if let Some([_, h]) = p.min_window_size {
                            p.min_window_size = Some([val, h]);
                        }
                    });
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .flex_fill();
        let mh_col = vstack(vec![
            label("Min H").caption().build(),
            widgets::number_input(&mh_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change(clone!([doc], move |val: f32| {
                    doc.update_project(move |p| {
                        if let Some([w, _]) = p.min_window_size {
                            p.min_window_size = Some([w, val]);
                        }
                    });
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .flex_fill();
        items.push(
            hstack(vec![mw_col, mh_col])
                .gap(Space::Sm)
                .build()
                .fill_width(),
        );
    }

    items
}

/// Unified `STYLE & LAYOUT` header + segmented breakpoint scope bar (`All` |
/// `Compact` | `Regular` | `Expanded`) + collapsible `Responsive Layout`
/// subsection for per-size-class visibility/direction/gap/split overrides (§1.10).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_responsive_scope_controls(
    ctx: NodeEditorCtx<'_>,
    node: &WidgetNode,
    breakpoints: &ProjectBreakpoints,
    active_scope: Option<ResponsiveSizeClass>,
    active_artboard_class: ResponsiveSizeClass,
    scope_sig: &Signal<Option<ResponsiveSizeClass>>,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
) -> Vec<View> {
    let theme = ctx.theme;
    let tc = theme.colors();

    let scope_options: &[(Option<ResponsiveSizeClass>, &str)] = &[
        (None, "All"),
        (Some(ResponsiveSizeClass::Compact), "Compact"),
        (Some(ResponsiveSizeClass::Regular), "Regular"),
        (Some(ResponsiveSizeClass::Expanded), "Expanded"),
    ];

    let scope_labels: Vec<String> = scope_options
        .iter()
        .map(|&(_, lbl)| lbl.to_string())
        .collect();
    let overridden_classes: Vec<&'static str> = scope_options
        .iter()
        .filter_map(|&(opt, lbl)| opt.filter(|c| node.has_override_for(*c)).map(|_| lbl))
        .collect();
    let active_scope_idx = scope_options
        .iter()
        .position(|&(opt, _)| opt == active_scope)
        .unwrap_or(0);

    // Single unified heading row: "STYLE & LAYOUT" + right-aligned context & Clear action
    let scope_accent = crate::theme::accent_ink(tc.primary, tc.surface);
    let mut heading_row = vec![
        label("STYLE & LAYOUT")
            .caption()
            .color(if active_scope.is_some() {
                scope_accent
            } else {
                tc.text_secondary
            })
            .weight(FontWeight::SemiBold)
            .build()
            .role(Role::Heading { level: 3 }),
        spacer().into(),
    ];
    match active_scope {
        None => {
            heading_row.push(
                label(format!("Canvas: {}", active_artboard_class.label()))
                    .caption()
                    .build(),
            );
        }
        Some(class) => {
            heading_row.push(
                label(breakpoints.range_label(class))
                    .caption()
                    .color(scope_accent)
                    .build(),
            );
            if node.has_override_for(class) {
                let handle = ctx.handle();
                heading_row.push(
                    widgets::button("Clear")
                        .key("inspector-bp-clear-override")
                        .variant(widgets::ButtonVariant::Ghost)
                        .build()
                        .on_click_event(move |_| {
                            handle.update_node(move |n| n.clear_responsive_override(class));
                            EventResult::Consume
                        }),
                );
            }
        }
    }

    let segmented_bar = widgets::segmented_control_controlled(
        &scope_labels,
        Some(active_scope_idx),
        clone!([scope_sig => sig, expanded_signal => expanded_sig], move |idx: usize| {
            if let Some(&(opt, _)) = scope_options.get(idx) {
                sig.set(opt);
                if opt.is_some() {
                    expanded_sig.update(|set| {
                        set.insert("Responsive Layout");
                    });
                }
            }
        }),
    )
    .key("inspector-bp-scope")
    .label("Responsive breakpoint scope")
    .full_width(true)
    .theme(theme)
    .build();

    let mut out = vec![
        hstack(heading_row)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0).padding_left(Space::Xs)),
        segmented_bar,
    ];
    if !overridden_classes.is_empty() {
        let dot = lumina::View::new().style(
            lumina::Style::new()
                .size(6.0, 6.0)
                .corner_radius(Radius::Full)
                .background(scope_accent)
                .flex_shrink(0.0),
        );
        out.push(
            hstack(vec![
                dot,
                label(format!("Overrides: {}", overridden_classes.join(", ")))
                    .caption()
                    .color(scope_accent)
                    .build(),
            ])
            .gap(Space::Xs)
            .align(lumina::AlignItems::Center)
            .build()
            .with_style(|s| s.padding_left(Space::Xs)),
        );
    }

    let Some(class) = active_scope else {
        return out;
    };

    let ov = node.responsive_override(class);
    let layout_ov_count = ov.map_or(0, |o| {
        usize::from(o.hidden.is_some())
            + usize::from(o.direction.is_some())
            + usize::from(o.gap.is_some())
            + usize::from(o.split_ratio.is_some())
    });

    out.push(collapsible_style_section(
        "Responsive Layout",
        layout_ov_count,
        expanded.contains("Responsive Layout"),
        expanded_signal,
        theme,
        || {
            let mut body = Vec::new();

            // Visibility override at `class`: Inherit / Show / Hide
            let vis_ov = ov.and_then(|o| o.hidden);
            let vis_idx = match vis_ov {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            };
            let vis_seg = widgets::segmented_control_controlled(
                &["Inherit", "Show", "Hide"],
                Some(vis_idx),
                {
                    let handle = ctx.handle();
                    move |idx: usize| {
                        let val = match idx {
                            1 => Some(false),
                            2 => Some(true),
                            _ => None,
                        };
                        handle.update_node(move |n| {
                            n.edit_responsive_override(class, |o| o.hidden = val);
                        });
                    }
                },
            )
            .key("inspector-bp-vis")
            .label("Responsive visibility override")
            .theme(theme)
            .build();
            body.push(
                hstack(vec![
                    label("Visibility").caption().build(),
                    spacer().into(),
                    vis_seg,
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
            );

            // Layout axis override (VStack ↔ HStack, SplitView / Divider orientation)
            if node.supports_direction_override() {
                let dir_ov = ov.and_then(|o| o.direction);
                let dir_idx = match dir_ov {
                    None => 0,
                    Some(StackDirection::Vertical) => 1,
                    Some(StackDirection::Horizontal) => 2,
                };
                let dir_seg = widgets::segmented_control_controlled(
                    &["Inherit", "Vertical", "Horizontal"],
                    Some(dir_idx),
                    {
                        let handle = ctx.handle();
                        move |idx: usize| {
                            let val = match idx {
                                1 => Some(StackDirection::Vertical),
                                2 => Some(StackDirection::Horizontal),
                                _ => None,
                            };
                            handle.update_node(move |n| {
                                n.edit_responsive_override(class, |o| o.direction = val);
                            });
                        }
                    },
                )
                .key("inspector-bp-dir")
                .label("Responsive direction override")
                .theme(theme)
                .build();
                body.push(
                    hstack(vec![
                        label("Direction").caption().build(),
                        spacer().into(),
                        dir_seg,
                    ])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
                );
            }

            // Stack gap override (VStack / HStack)
            if node.supports_gap_override() {
                let gap_ov = ov.and_then(|o| o.gap);
                let eff_gap = node.effective_gap(class).unwrap_or(8.0);
                let gap_num = ctx.number_state("__bp_gap__", eff_gap);
                let mut gap_row = vec![
                    label("Gap").caption().build(),
                    spacer().into(),
                    widgets::number_input(&gap_num)
                        .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                        .step(2.0)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                handle.update_node(move |n| {
                                    n.edit_responsive_override(class, |o| {
                                        o.gap = Some(val.max(0.0))
                                    });
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width(76.0)),
                ];
                if gap_ov.is_some() {
                    let handle = ctx.handle();
                    gap_row.push(
                        close_icon_btn("Clear responsive gap", theme).on_click_event(move |_| {
                            handle.update_node(move |n| {
                                n.edit_responsive_override(class, |o| o.gap = None);
                            });
                            EventResult::Consume
                        }),
                    );
                }
                body.push(hstack(gap_row).gap(Space::Xs).build().fill_width());
            }

            // SplitView ratio override
            if node.supports_split_ratio_override() {
                let ratio_ov = ov.and_then(|o| o.split_ratio);
                let eff_ratio = node.effective_split_ratio(class).unwrap_or(0.5);
                let ratio_num = ctx.number_state("__bp_split_ratio__", eff_ratio);
                let mut ratio_row = vec![
                    label("Split Ratio").caption().build(),
                    spacer().into(),
                    widgets::number_input(&ratio_num)
                        .range(0.05, 0.95)
                        .step(0.05)
                        .precision(2)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                handle.update_node(move |n| {
                                    n.edit_responsive_override(class, |o| {
                                        o.split_ratio = Some(val.clamp(0.05, 0.95));
                                    });
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width(76.0)),
                ];
                if ratio_ov.is_some() {
                    let handle = ctx.handle();
                    ratio_row.push(
                        close_icon_btn("Clear responsive split ratio", theme).on_click_event(
                            move |_| {
                                handle.update_node(move |n| {
                                    n.edit_responsive_override(class, |o| o.split_ratio = None);
                                });
                                EventResult::Consume
                            },
                        ),
                    );
                }
                body.push(hstack(ratio_row).gap(Space::Xs).build().fill_width());
            }

            body
        },
    ));

    out
}

/// Builds the Presentation section controls for the Screen Inspector (§1.14).
pub(super) fn build_presentation_section(
    doc: &DocRef,
    cache: &StateStore,
    screen_idx: usize,
    screen: &Screen,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let mut items: Vec<View> = Vec::new();

    // Style selector: Page (Replace) / Modal / Sheet / Drawer / Fullscreen / Window
    let style_state = cache.select_index(
        "__screen_presentation_style__",
        screen.presentation.style_index(),
    );

    let make_style_opt = |opt_label: &str, next: ScreenPresentation| -> SelectOption {
        let is_window_next = next.is_window();
        select_option(opt_label).on_select(clone!([doc], move || {
            doc.update_project(clone!([next], move |p| {
                if let Some(s) = p.screens.get_mut(screen_idx) {
                    s.presentation = next;
                    s.dismiss_on_backdrop = None;
                    if is_window_next {
                        s.use_shell = false;
                    }
                }
            }));
        }))
    };
    let can_be_window = !screen.is_start && !screen.is_shell;
    let window_opt = if can_be_window {
        make_style_opt("Window", ScreenPresentation::window())
    } else {
        select_option("Window").disabled(true)
    };
    let style_options = vec![
        make_style_opt("Page (Replace)", ScreenPresentation::Replace),
        make_style_opt("Modal", ScreenPresentation::modal()),
        make_style_opt("Sheet", ScreenPresentation::sheet()),
        make_style_opt(
            "Drawer",
            ScreenPresentation::drawer(DrawerEdgeKind::Leading, DEFAULT_DRAWER_SIZE),
        ),
        make_style_opt("Fullscreen", ScreenPresentation::Fullscreen),
        window_opt,
    ];

    items.push(
        vstack(vec![
            label("Style").body().secondary().build(),
            select_items_with_state(&style_options, &style_state)
                .label("Presentation style")
                .theme(theme)
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Style-specific properties
    match &screen.presentation {
        ScreenPresentation::Replace => {
            items.push(
                label("Standard full-page route inside NavigationStack.")
                    .caption()
                    .build(),
            );
            return items;
        }
        ScreenPresentation::Modal {
            max_width,
            max_height,
        } => {
            let cur_mw = *max_width;
            let cur_mh = *max_height;

            let default_w = (screen.width - 48.0).clamp(160.0, DEFAULT_MODAL_MAX_WIDTH);
            let mw_toggle = widgets::checkbox(cur_mw.is_some(), "Max Width")
                .build()
                .on_click_event(clone!([doc], move |_| {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx)
                            && let ScreenPresentation::Modal { max_width, .. } = &mut s.presentation
                        {
                            *max_width = if max_width.is_some() {
                                None
                            } else {
                                Some(default_w)
                            };
                        }
                    });
                    EventResult::Consume
                }));
            items.push(mw_toggle);
            if let Some(mw) = cur_mw {
                let mw_state = cache.number("__screen_modal_max_w__", mw);
                items.push(
                    widgets::number_input(&mw_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Modal { max_width, .. } =
                                        &mut s.presentation
                                {
                                    *max_width = Some(val);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                );
            }

            let default_h = (screen.height * 0.6).clamp(120.0, 520.0);
            let mh_toggle = widgets::checkbox(cur_mh.is_some(), "Max Height")
                .build()
                .on_click_event(clone!([doc], move |_| {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx)
                            && let ScreenPresentation::Modal { max_height, .. } =
                                &mut s.presentation
                        {
                            *max_height = if max_height.is_some() {
                                None
                            } else {
                                Some(default_h)
                            };
                        }
                    });
                    EventResult::Consume
                }));
            items.push(mh_toggle);
            if let Some(mh) = cur_mh {
                let mh_state = cache.number("__screen_modal_max_h__", mh);
                items.push(
                    widgets::number_input(&mh_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Modal { max_height, .. } =
                                        &mut s.presentation
                                {
                                    *max_height = Some(val);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                );
            }
        }
        ScreenPresentation::Sheet { detent, grabber } => {
            let cur_detent = *detent;
            let cur_grabber = *grabber;
            let detent_mode = match cur_detent {
                None => 0usize,
                Some(SheetDetent::Fraction(_)) => 1,
                Some(SheetDetent::Height(_)) => 2,
            };
            let mode_state = cache.select_index("__screen_sheet_detent_mode__", detent_mode);
            let default_px = (screen.height * 0.5).round().clamp(120.0, screen.height);
            let mode_opts = vec![
                select_option("Default (50% / 92%)").on_select(clone!([doc], move || {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx)
                            && let ScreenPresentation::Sheet { detent, .. } = &mut s.presentation
                        {
                            *detent = None;
                        }
                    });
                })),
                select_option("Fraction (0.01\u{2013}1.0)").on_select(clone!([doc], move || {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx)
                            && let ScreenPresentation::Sheet { detent, .. } = &mut s.presentation
                            && !matches!(detent, Some(SheetDetent::Fraction(_)))
                        {
                            *detent = Some(SheetDetent::Fraction(0.5));
                        }
                    });
                })),
                select_option("Fixed Height (px)").on_select(clone!([doc], move || {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx)
                            && let ScreenPresentation::Sheet { detent, .. } = &mut s.presentation
                            && !matches!(detent, Some(SheetDetent::Height(_)))
                        {
                            *detent = Some(SheetDetent::Height(default_px));
                        }
                    });
                })),
            ];
            items.push(
                vstack(vec![
                    label("Detent").body().secondary().build(),
                    select_items_with_state(&mode_opts, &mode_state)
                        .label("Sheet detent")
                        .theme(theme)
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build(),
            );

            match cur_detent {
                Some(SheetDetent::Fraction(f)) => {
                    let frac_state = cache.number("__screen_sheet_frac__", f);
                    items.push(
                        vstack(vec![
                            label("Height Fraction").caption().build(),
                            widgets::number_input(&frac_state)
                                .range(DETENT_FRACTION.min, DETENT_FRACTION.max)
                                .step(0.05)
                                .precision(2)
                                .on_change(clone!([doc], move |val: f32| {
                                    doc.update_project(move |p| {
                                        if let Some(s) = p.screens.get_mut(screen_idx)
                                            && let ScreenPresentation::Sheet { detent, .. } =
                                                &mut s.presentation
                                        {
                                            *detent = Some(SheetDetent::Fraction(
                                                val.clamp(DETENT_FRACTION.min, DETENT_FRACTION.max),
                                            ));
                                        }
                                    });
                                }))
                                .build()
                                .fill_width(),
                        ])
                        .gap(Space::Px(2.0))
                        .build(),
                    );
                }
                Some(SheetDetent::Height(h)) => {
                    let h_state = cache.number("__screen_sheet_height__", h);
                    items.push(
                        vstack(vec![
                            label("Height (px)").caption().build(),
                            widgets::number_input(&h_state)
                                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                                .step(10.0)
                                .on_change(clone!([doc], move |val: f32| {
                                    doc.update_project(move |p| {
                                        if let Some(s) = p.screens.get_mut(screen_idx)
                                            && let ScreenPresentation::Sheet { detent, .. } =
                                                &mut s.presentation
                                        {
                                            *detent = Some(SheetDetent::Height(val));
                                        }
                                    });
                                }))
                                .build()
                                .fill_width(),
                        ])
                        .gap(Space::Px(2.0))
                        .build(),
                    );
                }
                None => {}
            }

            items.push(
                widgets::checkbox(cur_grabber, "Show grab handle")
                    .build()
                    .on_click_event(clone!([doc], move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { grabber, .. } =
                                    &mut s.presentation
                            {
                                *grabber = !*grabber;
                            }
                        });
                        EventResult::Consume
                    })),
            );
        }
        ScreenPresentation::Drawer { edge, size } => {
            let cur_edge = *edge;
            let cur_size = *size;
            let edge_state = cache.select_index("__screen_drawer_edge__", cur_edge.index());
            let edge_opts: Vec<SelectOption> = DrawerEdgeKind::ALL
                .iter()
                .copied()
                .map(|e| {
                    select_option(e.label()).on_select(clone!([doc], move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Drawer { edge, .. } = &mut s.presentation
                            {
                                *edge = e;
                            }
                        });
                    }))
                })
                .collect();
            items.push(
                vstack(vec![
                    label("Edge").body().secondary().build(),
                    select_items_with_state(&edge_opts, &edge_state)
                        .label("Drawer edge")
                        .theme(theme)
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build(),
            );

            let size_label = if cur_edge.is_horizontal() {
                "Width (px)"
            } else {
                "Height (px)"
            };
            let size_state = cache.number("__screen_drawer_size__", cur_size);
            items.push(
                vstack(vec![
                    label(size_label).body().secondary().build(),
                    widgets::number_input(&size_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Drawer { size, .. } =
                                        &mut s.presentation
                                {
                                    *size = val;
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build(),
            );
        }
        ScreenPresentation::Fullscreen => {
            items.push(
                label(
                    "Fills the viewport over a translucent backdrop. Explicit dismiss by default.",
                )
                .caption()
                .build(),
            );
        }
        ScreenPresentation::Window {
            title,
            open_on_launch,
            allow_multiple,
            resizable,
            decorations,
            transparent,
            min_width,
            min_height,
            max_width,
            max_height,
            chrome,
        } => {
            let cur_title = title.as_deref().unwrap_or("");
            let title_state = cache.text("__screen_window_title__", cur_title);
            let commit_title = clone!([doc, title_state => state], move || {
                let trimmed = state.get_untracked().trim().to_string();
                let next_title = if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                };
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx)
                        && let ScreenPresentation::Window { title, .. } = &mut s.presentation
                        && *title != next_title
                    {
                        *title = next_title;
                    }
                });
            });
            items.push(
                vstack(vec![
                    label("Window Title").caption().build(),
                    widgets::text_input(&title_state)
                        .placeholder(&screen.name)
                        .on_submit(clone!([commit_title => commit], move |_: &str| commit()))
                        .on_blur(commit_title)
                        .build()
                        .key("inspector-window-title")
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
            );

            let launch_sig = cache.synced_bool("__screen_window_open_on_launch__", *open_on_launch);
            items.push(
                lumina_ui::overlay::Tooltip::new(
                    "Open this window automatically alongside the main window at startup",
                )
                .trigger(
                    widgets::toggle(&launch_sig, "Open on Launch")
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { open_on_launch, .. } =
                                        &mut s.presentation
                                {
                                    *open_on_launch = checked;
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-open-on-launch"),
                )
                .build(),
            );

            let multi_sig = cache.synced_bool("__screen_window_allow_multiple__", *allow_multiple);
            items.push(
                lumina_ui::overlay::Tooltip::new(
                    "Open a new window each time instead of focusing the existing one",
                )
                .trigger(
                    widgets::toggle(&multi_sig, "Allow Multiple Copies")
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { allow_multiple, .. } =
                                        &mut s.presentation
                                {
                                    *allow_multiple = checked;
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-allow-multiple"),
                )
                .build(),
            );

            let resizable_sig = cache.synced_bool("__screen_window_resizable__", *resizable);
            items.push(
                widgets::toggle(&resizable_sig, "Resizable")
                    .theme(theme)
                    .on_change(clone!([doc], move |checked: bool| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Window { resizable, .. } =
                                    &mut s.presentation
                            {
                                *resizable = checked;
                            }
                        });
                    }))
                    .build()
                    .key("inspector-window-resizable"),
            );

            let decor_sig = cache.synced_bool("__screen_window_decorations__", *decorations);
            items.push(
                widgets::toggle(&decor_sig, "Show Titlebar")
                    .theme(theme)
                    .on_change(clone!([doc], move |checked: bool| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Window { decorations, .. } =
                                    &mut s.presentation
                            {
                                *decorations = checked;
                            }
                        });
                    }))
                    .build()
                    .key("inspector-window-decorations"),
            );

            let trans_sig = cache.synced_bool("__screen_window_transparent__", *transparent);
            items.push(
                lumina_ui::overlay::Tooltip::new(
                    "Clears the window background for floating panels and translucent glass",
                )
                .trigger(
                    widgets::toggle(&trans_sig, "Transparent Background")
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { transparent, .. } =
                                        &mut s.presentation
                                {
                                    *transparent = checked;
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-transparent"),
                )
                .build(),
            );

            // Secondary Window Chrome controls
            items.push(
                label("Window Chrome")
                    .caption()
                    .weight(FontWeight::SemiBold)
                    .build(),
            );
            let win_unified_sig =
                cache.synced_bool("__screen_window_unified__", chrome.unified_titlebar);
            items.push(
                lumina_ui::overlay::Tooltip::new(
                    "Extends content into a transparent top titlebar area without the native title text",
                )
                .trigger(
                    widgets::toggle(&win_unified_sig, "Unified Titlebar")
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { chrome, .. } =
                                        &mut s.presentation
                                {
                                    chrome.unified_titlebar = checked;
                                    if !checked {
                                        chrome.traffic_light_inset = None;
                                    }
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-unified-titlebar"),
                )
                .build(),
            );
            if chrome.unified_titlebar {
                let [ix, iy] = chrome.effective_traffic_light_inset();
                let ix_num = cache.number("__screen_window_inset_x__", ix);
                let iy_num = cache.number("__screen_window_inset_y__", iy);
                let ix_col = vstack(vec![
                    label("X").caption().build(),
                    widgets::number_input(&ix_num)
                        .range(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max)
                        .step(1.0)
                        .on_change(clone!([doc], move |val: f32| {
                            let clamped =
                                val.clamp(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max);
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { chrome, .. } =
                                        &mut s.presentation
                                {
                                    let [_, cur_y] = chrome.effective_traffic_light_inset();
                                    chrome.traffic_light_inset = Some([clamped, cur_y]);
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-inset-x")
                        .fill_width(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .flex_fill();
                let iy_col = vstack(vec![
                    label("Y").caption().build(),
                    widgets::number_input(&iy_num)
                        .range(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max)
                        .step(1.0)
                        .on_change(clone!([doc], move |val: f32| {
                            let clamped =
                                val.clamp(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max);
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { chrome, .. } =
                                        &mut s.presentation
                                {
                                    let [cur_x, _] = chrome.effective_traffic_light_inset();
                                    chrome.traffic_light_inset = Some([cur_x, clamped]);
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-inset-y")
                        .fill_width(),
                ])
                .gap(Space::Px(2.0))
                .build()
                .flex_fill();
                items.push(
                    vstack(vec![
                        label("Traffic-Light Inset").caption().build(),
                        hstack(vec![ix_col, iy_col])
                            .gap(Space::Sm)
                            .build()
                            .fill_width(),
                        label("Sets window-control clearance from the top-left corner.")
                            .caption()
                            .tertiary()
                            .wrap()
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
                );
            }

            let win_backdrop_state =
                cache.select_index("__screen_window_backdrop__", chrome.backdrop.index());
            let win_backdrop_opts: Vec<SelectOption> = WindowBackdrop::ALL
                .iter()
                .copied()
                .map(|kind| {
                    select_option(kind.label()).on_select(clone!([doc], move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Window { chrome, .. } =
                                    &mut s.presentation
                            {
                                chrome.backdrop = kind;
                            }
                        });
                    }))
                })
                .collect();
            items.push(
                vstack(vec![
                    label("Window Backdrop").caption().build(),
                    select_items_with_state(&win_backdrop_opts, &win_backdrop_state)
                        .label("Window Backdrop")
                        .theme(theme)
                        .build()
                        .key("inspector-window-backdrop")
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
            );
            if !chrome.backdrop.is_none() {
                items.push(
                    label(
                        "Window transparency is enabled automatically while a backdrop is active.",
                    )
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
                );
            }

            let floating_sig = cache.synced_bool(
                "__screen_window_floating_utility__",
                chrome.floating_utility,
            );
            items.push(
                lumina_ui::overlay::Tooltip::new(
                    "Keeps this secondary window floating above standard app windows",
                )
                .trigger(
                    widgets::toggle(&floating_sig, "Floating Utility Window")
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window { chrome, .. } =
                                        &mut s.presentation
                                {
                                    chrome.floating_utility = checked;
                                }
                            });
                        }))
                        .build()
                        .key("inspector-window-floating-utility"),
                )
                .build(),
            );

            // Minimum Size (optional width × height)
            let has_min = min_width.is_some() || min_height.is_some();
            let cur_min_w = min_width.unwrap_or_else(|| screen.width.clamp(160.0, 320.0));
            let cur_min_h = min_height.unwrap_or_else(|| screen.height.clamp(160.0, 240.0));
            let cur_max_w_opt = *max_width;
            let cur_max_h_opt = *max_height;
            items.push(
                widgets::checkbox(has_min, "Minimum Size")
                    .build()
                    .key("inspector-window-min-size-toggle")
                    .on_click_event(clone!([doc], move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Window {
                                    min_width,
                                    min_height,
                                    max_width,
                                    max_height,
                                    ..
                                } = &mut s.presentation
                            {
                                if min_width.is_some() || min_height.is_some() {
                                    *min_width = None;
                                    *min_height = None;
                                } else {
                                    let w = max_width.map_or(cur_min_w, |hi| cur_min_w.min(hi));
                                    let h = max_height.map_or(cur_min_h, |hi| cur_min_h.min(hi));
                                    *min_width = Some(w);
                                    *min_height = Some(h);
                                }
                            }
                        });
                        EventResult::Consume
                    })),
            );
            if has_min {
                let min_w_num = cache.number("__screen_window_min_w__", cur_min_w);
                let min_h_num = cache.number("__screen_window_min_h__", cur_min_h);
                let max_w_limit = cur_max_w_opt.unwrap_or(SCREEN_SIZE.max);
                let max_h_limit = cur_max_h_opt.unwrap_or(SCREEN_SIZE.max);
                let min_w_col = vstack(vec![
                    label("Min W").caption().build(),
                    widgets::number_input(&min_w_num)
                        .range(SCREEN_SIZE.min, max_w_limit)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window {
                                        min_width,
                                        max_width,
                                        ..
                                    } = &mut s.presentation
                                {
                                    let clamped = max_width.map_or(val, |hi| val.min(hi));
                                    *min_width = Some(clamped);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();
                let min_h_col = vstack(vec![
                    label("Min H").caption().build(),
                    widgets::number_input(&min_h_num)
                        .range(SCREEN_SIZE.min, max_h_limit)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window {
                                        min_height,
                                        max_height,
                                        ..
                                    } = &mut s.presentation
                                {
                                    let clamped = max_height.map_or(val, |hi| val.min(hi));
                                    *min_height = Some(clamped);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();
                items.push(
                    hstack(vec![min_w_col, min_h_col])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                );
            }

            // Maximum Size (optional width × height)
            let has_max = max_width.is_some() || max_height.is_some();
            let cur_max_w = max_width.unwrap_or_else(|| (screen.width * 1.5).max(800.0));
            let cur_max_h = max_height.unwrap_or_else(|| (screen.height * 1.5).max(600.0));
            let cur_min_w_opt = *min_width;
            let cur_min_h_opt = *min_height;
            items.push(
                widgets::checkbox(has_max, "Maximum Size")
                    .build()
                    .key("inspector-window-max-size-toggle")
                    .on_click_event(clone!([doc], move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Window {
                                    min_width,
                                    min_height,
                                    max_width,
                                    max_height,
                                    ..
                                } = &mut s.presentation
                            {
                                if max_width.is_some() || max_height.is_some() {
                                    *max_width = None;
                                    *max_height = None;
                                } else {
                                    let w = min_width.map_or(cur_max_w, |lo| cur_max_w.max(lo));
                                    let h = min_height.map_or(cur_max_h, |lo| cur_max_h.max(lo));
                                    *max_width = Some(w);
                                    *max_height = Some(h);
                                }
                            }
                        });
                        EventResult::Consume
                    })),
            );
            if has_max {
                let max_w_num = cache.number("__screen_window_max_w__", cur_max_w);
                let max_h_num = cache.number("__screen_window_max_h__", cur_max_h);
                let min_w_limit = cur_min_w_opt.unwrap_or(SCREEN_SIZE.min);
                let min_h_limit = cur_min_h_opt.unwrap_or(SCREEN_SIZE.min);
                let max_w_col = vstack(vec![
                    label("Max W").caption().build(),
                    widgets::number_input(&max_w_num)
                        .range(min_w_limit, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window {
                                        min_width,
                                        max_width,
                                        ..
                                    } = &mut s.presentation
                                {
                                    let clamped = min_width.map_or(val, |lo| val.max(lo));
                                    *max_width = Some(clamped);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();
                let max_h_col = vstack(vec![
                    label("Max H").caption().build(),
                    widgets::number_input(&max_h_num)
                        .range(min_h_limit, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change(clone!([doc], move |val: f32| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Window {
                                        min_height,
                                        max_height,
                                        ..
                                    } = &mut s.presentation
                                {
                                    let clamped = min_height.map_or(val, |lo| val.max(lo));
                                    *max_height = Some(clamped);
                                }
                            });
                        }))
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();
                items.push(
                    hstack(vec![max_w_col, max_h_col])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                );
            }

            return items;
        }
    }

    // Dismiss on backdrop toggle (shared by all overlay styles)
    let effective_dismiss = screen.effective_dismiss_on_backdrop();
    items.push(
        widgets::checkbox(effective_dismiss, "Dismiss on backdrop tap")
            .build()
            .on_click_event(clone!([doc], move |_| {
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx) {
                        let next = !s.effective_dismiss_on_backdrop();
                        if next == s.presentation.default_dismiss_on_backdrop() {
                            s.dismiss_on_backdrop = None;
                        } else {
                            s.dismiss_on_backdrop = Some(next);
                        }
                    }
                });
                EventResult::Consume
            })),
    );

    // Preview-underneath screen selector (design-time only)
    let other_screens: Vec<String> = proj
        .screens
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != screen_idx)
        .map(|(_, s)| s.name.clone())
        .collect();
    if !other_screens.is_empty() {
        let under_idx = match screen.preview_underneath.as_deref() {
            None => 0usize,
            Some(name) => other_screens
                .iter()
                .position(|s| s == name)
                .map(|i| i + 1)
                .unwrap_or(0),
        };
        let under_state = cache.select_index("__screen_preview_underneath__", under_idx);

        let mut under_opts =
            vec![
                select_option("Auto (Start screen)").on_select(clone!([doc], move || {
                    doc.update_project(move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx) {
                            s.preview_underneath = None;
                        }
                    });
                })),
            ];
        for name in &other_screens {
            under_opts.push(select_option(name).on_select(clone!(
                [doc, name => target],
                move || {
                    doc.update_project(clone!([target], move |p| {
                        if let Some(s) = p.screens.get_mut(screen_idx) {
                            s.preview_underneath = Some(target);
                        }
                    }));
                }
            )));
        }
        items.push(
            vstack(vec![
                label("Preview Underneath").body().secondary().build(),
                select_items_with_state(&under_opts, &under_state)
                    .label("Preview Underneath")
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    // §1.8 Design lint: warn if an overlay screen has no dismiss path
    if proj
        .overlay_screens_without_dismiss()
        .iter()
        .any(|n| n == &screen.name)
    {
        items.push(
            alert("No dismiss path: enable backdrop dismiss or wire a Dismiss Overlay event.")
                .variant(AlertVariant::Warning)
                .compact()
                .build(),
        );
    }

    items
}
