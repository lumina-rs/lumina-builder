//! Responsive layout editors: multi-artboard management, breakpoints, responsive scope overrides, and screen presentation.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{
    AlignItems as LuminaAlignItems, Color, CursorStyle, EventResult, FontWeight, Role, Signal, View,
};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{self, ControlSize, SelectOption, select_items, select_option};

use crate::description::{
    Artboard, DEFAULT_ARTBOARD_GAP, DEFAULT_DRAWER_SIZE, DrawerEdgeKind, Project,
    ProjectBreakpoints, ResponsiveSizeClass, Screen, ScreenPresentation, SheetDetent,
    StackDirection, WidgetNode,
};
use crate::validation::{DETENT_FRACTION, NON_NEGATIVE, SCREEN_SIZE};

use super::helpers::close_icon_btn;
use super::style::collapsible_style_section;
use super::{DocRef, EditorCache, InspectorState};

/// Multi-artboard management section: list side-by-side artboards, focus, add from presets,
/// duplicate, remove, configure gap, and reset auto-arrangement (§1.10).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_artboards_manager_section(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    proj: &Project,
    effective_abs: &[Artboard],
    active_ab_idx: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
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
        let active_sig = inspector.active_artboard.clone();
        let mut row_children = vec![
            label(format!(
                "{} \u{00B7} {}\u{00D7}{} \u{00B7} {}",
                ab.name,
                ab.width.round() as i32,
                ab.height.round() as i32,
                cls.label()
            ))
            .typography(small)
            .color(if is_active { ab_active_fg } else { tc.text })
            .weight(if is_active {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            widgets::button("Dup")
                .variant(widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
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
                }),
        ];
        if effective_abs.len() > 1 {
            row_children.push(
                close_icon_btn(format!("Remove artboard {}", ab.name), theme).on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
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
                }),
            );
        }

        items.push(
            hstack(row_children)
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(3.0), Space::Px(6.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(row_bg)
                        .cursor(CursorStyle::Pointer)
                })
                .on_click_event(move |_| {
                    active_sig.set(i);
                    EventResult::Consume
                }),
        );
    }

    // Quick "+ Add Artboard" buttons for side-by-side responsive comparison
    let add_presets: &[(&str, f32, f32, bool)] = &[
        ("+ Mobile", 390.0, 844.0, true),
        ("+ Tablet", 820.0, 1180.0, false),
        ("+ Wide", 1280.0, 800.0, false),
    ];
    let add_buttons: Vec<View> = add_presets
        .iter()
        .map(|&(btn_lbl, pw, ph, bezel)| {
            let ab_name = btn_lbl.trim_start_matches("+ ").to_string();
            widgets::button(btn_lbl)
                .key(format!(
                    "inspector-add-artboard-{}",
                    ab_name.to_ascii_lowercase()
                ))
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let active_sig = inspector.active_artboard.clone();
                    let on_fit = inspector.on_fit_canvas.clone();
                    move |_| {
                        let name = ab_name.clone();
                        doc.update_project(move |proj| {
                            proj.materialize_artboards(screen_idx);
                            let mut ab = Artboard::new(name, pw, ph);
                            ab.show_bezel = bezel;
                            proj.artboards.push(ab);
                        });
                        let new_len = doc.project.get_untracked().artboards.len();
                        active_sig.set(new_len.saturating_sub(1));
                        if let Some(fit) = &on_fit {
                            fit();
                        }
                        EventResult::Consume
                    }
                })
        })
        .collect();
    items.push(
        hstack(add_buttons)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    );

    if effective_abs.len() > 1 {
        let gap_num = cache
            .borrow_mut()
            .number_state("__artboard_gap__", proj.artboard_gap);
        let any_manual_pos = proj.artboards.iter().any(|a| a.position.is_some());
        let mut layout_row = vec![
            label("Gap")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&gap_num)
                .range(0.0, 500.0)
                .step(8.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            p.artboard_gap = val.clamp(0.0, 500.0);
                        });
                    }
                })
                .build()
                .with_style(|s| s.width(72.0)),
            spacer().into(),
        ];
        if any_manual_pos {
            layout_row.push(
                widgets::button("Auto-Arrange")
                    .variant(widgets::ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click_event({
                        let doc = doc.clone();
                        let on_fit = inspector.on_fit_canvas.clone();
                        move |_| {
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
                        }
                    }),
            );
        }
        items.push(
            hstack(layout_row)
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    items
}

/// Project-level responsive breakpoints (`compact`, `expanded`) and optional
/// exported minimum window size section (§1.10).
pub(super) fn build_breakpoints_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let bp = proj.breakpoints;
    let compact_num = cache
        .borrow_mut()
        .number_state("__bp_compact__", bp.compact);
    let expanded_num = cache
        .borrow_mut()
        .number_state("__bp_expanded__", bp.expanded);

    let compact_col = vstack(vec![
        label("Compact <")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&compact_num)
            .range(100.0, (bp.expanded - 1.0).max(100.0))
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |p| {
                        let clamped = val.clamp(100.0, (p.breakpoints.expanded - 1.0).max(100.0));
                        p.breakpoints.compact = clamped;
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let expanded_col = vstack(vec![
        label("Expanded \u{2265}")
            .typography(body)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&expanded_num)
            .range(bp.compact + 1.0, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |p| {
                        let clamped = val.clamp(p.breakpoints.compact + 1.0, SCREEN_SIZE.max);
                        p.breakpoints.expanded = clamped;
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let mut items = vec![
        hstack(vec![compact_col, expanded_col])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        label(format!(
            "Compact {} \u{00B7} Regular {} \u{00B7} Expanded {}",
            bp.range_label(ResponsiveSizeClass::Compact),
            bp.range_label(ResponsiveSizeClass::Regular),
            bp.range_label(ResponsiveSizeClass::Expanded),
        ))
        .typography(small)
        .color(tc.text_secondary)
        .build(),
    ];

    if !bp.is_default() {
        items.push(
            widgets::button("Reset to Defaults (600 / 1024)")
                .variant(widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    move |_| {
                        doc.update_project(|p| {
                            p.breakpoints = ProjectBreakpoints::default();
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    // Optional exported minimum window size (.min_size(w, h))
    let has_min = proj.min_window_size.is_some();
    items.push(
        widgets::checkbox(has_min, "Export min window size")
            .build()
            .on_click_event({
                let doc = doc.clone();
                move |_| {
                    doc.update_project(move |p| {
                        if has_min {
                            p.min_window_size = None;
                        } else {
                            p.min_window_size = Some([320.0, 480.0]);
                        }
                    });
                    EventResult::Consume
                }
            }),
    );
    if let Some([mw, mh]) = proj.min_window_size {
        let mw_num = cache.borrow_mut().number_state("__min_win_w__", mw);
        let mh_num = cache.borrow_mut().number_state("__min_win_h__", mh);
        let mw_col = vstack(vec![
            label("Min W")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&mw_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            if let Some([_, h]) = p.min_window_size {
                                p.min_window_size = Some([val, h]);
                            }
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let mh_col = vstack(vec![
            label("Min H")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&mh_num)
                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                .step(10.0)
                .on_change({
                    let doc = doc.clone();
                    move |val: f32| {
                        doc.update_project(move |p| {
                            if let Some([w, _]) = p.min_window_size {
                                p.min_window_size = Some([w, val]);
                            }
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        items.push(
            hstack(vec![mw_col, mh_col])
                .gap(Space::Sm)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    items
}

/// Unified `STYLE & LAYOUT` header + segmented breakpoint scope bar (`All` |
/// `Compact` | `Regular` | `Expanded`) + collapsible `Responsive Layout`
/// subsection for per-size-class visibility/direction/gap/split overrides (§1.10).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_responsive_scope_controls(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node: &WidgetNode,
    breakpoints: &ProjectBreakpoints,
    active_scope: Option<ResponsiveSizeClass>,
    active_artboard_class: ResponsiveSizeClass,
    scope_sig: &Signal<Option<ResponsiveSizeClass>>,
    expanded: &HashSet<&'static str>,
    expanded_signal: &Signal<HashSet<&'static str>>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    let node_id = node.id.0.clone();

    let scope_options: &[(Option<ResponsiveSizeClass>, &str)] = &[
        (None, "All"),
        (Some(ResponsiveSizeClass::Compact), "Compact"),
        (Some(ResponsiveSizeClass::Regular), "Regular"),
        (Some(ResponsiveSizeClass::Expanded), "Expanded"),
    ];

    let scope_labels: Vec<String> = scope_options
        .iter()
        .map(|&(opt, lbl)| {
            if opt.is_some_and(|c| node.has_override_for(c)) {
                format!("{lbl} \u{2022}")
            } else {
                lbl.to_string()
            }
        })
        .collect();
    let active_scope_idx = scope_options
        .iter()
        .position(|&(opt, _)| opt == active_scope)
        .unwrap_or(0);

    // Single unified heading row: "STYLE & LAYOUT" + right-aligned context & Clear action
    let scope_accent = crate::theme::accent_ink(tc.primary, tc.surface);
    let mut heading_row = vec![
        label("STYLE & LAYOUT")
            .typography(small)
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
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }
        Some(class) => {
            heading_row.push(
                label(breakpoints.range_label(class))
                    .typography(small)
                    .color(scope_accent)
                    .build(),
            );
            if node.has_override_for(class) {
                let doc_c = doc.clone();
                let id = node_id.clone();
                heading_row.push(
                    widgets::button("Clear")
                        .key("inspector-bp-clear-override")
                        .variant(widgets::ButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .build()
                        .on_click_event(move |_| {
                            doc_c.update_node(&id, move |n| n.clear_responsive_override(class));
                            EventResult::Consume
                        }),
                );
            }
        }
    }

    let segmented_bar =
        widgets::segmented_control_controlled(&scope_labels, Some(active_scope_idx), {
            let sig = scope_sig.clone();
            let expanded_sig = expanded_signal.clone();
            move |idx: usize| {
                if let Some(&(opt, _)) = scope_options.get(idx) {
                    sig.set(opt);
                    if opt.is_some() {
                        expanded_sig.update(|set| {
                            set.insert("Responsive Layout");
                        });
                    }
                }
            }
        })
        .key("inspector-bp-scope")
        .label("Responsive breakpoint scope")
        .size(ControlSize::Small)
        .full_width(true)
        .theme(theme)
        .build();

    let mut out = vec![
        hstack(heading_row)
            .gap(Space::Xs)
            .align(LuminaAlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0).padding_left(Space::Xs)),
        segmented_bar,
    ];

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
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    move |idx: usize| {
                        let val = match idx {
                            1 => Some(false),
                            2 => Some(true),
                            _ => None,
                        };
                        doc_c.update_node(&id, move |n| {
                            n.edit_responsive_override(class, |o| o.hidden = val);
                        });
                    }
                },
            )
            .key("inspector-bp-vis")
            .label("Responsive visibility override")
            .size(ControlSize::Small)
            .theme(theme)
            .build();
            body.push(
                hstack(vec![
                    label("Visibility")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    vis_seg,
                ])
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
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
                        let doc_c = doc.clone();
                        let id = node_id.clone();
                        move |idx: usize| {
                            let val = match idx {
                                1 => Some(StackDirection::Vertical),
                                2 => Some(StackDirection::Horizontal),
                                _ => None,
                            };
                            doc_c.update_node(&id, move |n| {
                                n.edit_responsive_override(class, |o| o.direction = val);
                            });
                        }
                    },
                )
                .key("inspector-bp-dir")
                .label("Responsive direction override")
                .size(ControlSize::Small)
                .theme(theme)
                .build();
                body.push(
                    hstack(vec![
                        label("Direction")
                            .typography(small)
                            .color(tc.text_secondary)
                            .build(),
                        spacer().into(),
                        dir_seg,
                    ])
                    .gap(Space::Xs)
                    .align(LuminaAlignItems::Center)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
                );
            }

            // Stack gap override (VStack / HStack)
            if node.supports_gap_override() {
                let gap_ov = ov.and_then(|o| o.gap);
                let eff_gap = node.effective_gap(class).unwrap_or(8.0);
                let gap_num = cache.borrow_mut().number_state("__bp_gap__", eff_gap);
                let mut gap_row = vec![
                    label("Gap")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    widgets::number_input(&gap_num)
                        .size(ControlSize::Small)
                        .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                        .step(2.0)
                        .on_change({
                            let doc_c = doc.clone();
                            let id = node_id.clone();
                            move |val: f32| {
                                doc_c.update_node(&id, move |n| {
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
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    gap_row.push(
                        close_icon_btn("Clear responsive gap", theme).on_click_event(move |_| {
                            doc_c.update_node(&id, move |n| {
                                n.edit_responsive_override(class, |o| o.gap = None);
                            });
                            EventResult::Consume
                        }),
                    );
                }
                body.push(
                    hstack(gap_row)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            // SplitView ratio override
            if node.supports_split_ratio_override() {
                let ratio_ov = ov.and_then(|o| o.split_ratio);
                let eff_ratio = node.effective_split_ratio(class).unwrap_or(0.5);
                let ratio_num = cache
                    .borrow_mut()
                    .number_state("__bp_split_ratio__", eff_ratio);
                let mut ratio_row = vec![
                    label("Split Ratio")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                    spacer().into(),
                    widgets::number_input(&ratio_num)
                        .range(0.05, 0.95)
                        .step(0.05)
                        .precision(2)
                        .on_change({
                            let doc_c = doc.clone();
                            let id = node_id.clone();
                            move |val: f32| {
                                doc_c.update_node(&id, move |n| {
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
                    let doc_c = doc.clone();
                    let id = node_id.clone();
                    ratio_row.push(
                        close_icon_btn("Clear responsive split ratio", theme).on_click_event(
                            move |_| {
                                doc_c.update_node(&id, move |n| {
                                    n.edit_responsive_override(class, |o| o.split_ratio = None);
                                });
                                EventResult::Consume
                            },
                        ),
                    );
                }
                body.push(
                    hstack(ratio_row)
                        .gap(Space::Xs)
                        .align(LuminaAlignItems::Center)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            body
        },
    ));

    out
}

/// Builds the Presentation section controls for the Screen Inspector (§1.14).
pub(super) fn build_presentation_section(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    screen: &Screen,
    proj: &Project,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let mut items: Vec<View> = Vec::new();

    // Style selector: Page (Replace) / Modal / Sheet / Drawer / Fullscreen
    let style_sig = cache.borrow_mut().enum_signal(
        "__screen_presentation_style__",
        screen.presentation.style_index(),
    );
    let style_open = cache
        .borrow_mut()
        .bool_signal("__screen_presentation_style_open__", false);

    let make_style_opt = |opt_label: &str, next: ScreenPresentation| -> SelectOption {
        let doc = doc.clone();
        select_option(opt_label).on_select(move || {
            let next = next.clone();
            doc.update_project(move |p| {
                if let Some(s) = p.screens.get_mut(screen_idx) {
                    s.presentation = next;
                    s.dismiss_on_backdrop = None;
                }
            });
        })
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
    ];

    items.push(
        vstack(vec![
            label("Style")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            select_items(&style_options, &style_sig, &style_open)
                .theme(theme)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Style-specific properties
    match &screen.presentation {
        ScreenPresentation::Replace => {
            items.push(
                label("Standard full-page route inside NavigationStack.")
                    .typography(small)
                    .color(tc.text_secondary)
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

            let mw_toggle = widgets::checkbox(cur_mw.is_some(), "Max Width")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let default_w = (screen.width - 48.0).clamp(160.0, 420.0);
                    move |_| {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Modal { max_width, .. } =
                                    &mut s.presentation
                            {
                                *max_width = if max_width.is_some() {
                                    None
                                } else {
                                    Some(default_w)
                                };
                            }
                        });
                        EventResult::Consume
                    }
                });
            items.push(mw_toggle);
            if let Some(mw) = cur_mw {
                let mw_state = cache
                    .borrow_mut()
                    .number_state("__screen_modal_max_w__", mw);
                items.push(
                    widgets::number_input(&mw_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Modal { max_width, .. } =
                                            &mut s.presentation
                                    {
                                        *max_width = Some(val);
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }

            let mh_toggle = widgets::checkbox(cur_mh.is_some(), "Max Height")
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let default_h = (screen.height * 0.6).clamp(120.0, 520.0);
                    move |_| {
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
                    }
                });
            items.push(mh_toggle);
            if let Some(mh) = cur_mh {
                let mh_state = cache
                    .borrow_mut()
                    .number_state("__screen_modal_max_h__", mh);
                items.push(
                    widgets::number_input(&mh_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Modal { max_height, .. } =
                                            &mut s.presentation
                                    {
                                        *max_height = Some(val);
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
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
            let mode_sig = cache
                .borrow_mut()
                .enum_signal("__screen_sheet_detent_mode__", detent_mode);
            let mode_open = cache
                .borrow_mut()
                .bool_signal("__screen_sheet_detent_mode_open__", false);
            let mode_opts = vec![
                select_option("Default (50% / 92%)").on_select({
                    let doc = doc.clone();
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                            {
                                *detent = None;
                            }
                        });
                    }
                }),
                select_option("Fraction (0.01\u{2013}1.0)").on_select({
                    let doc = doc.clone();
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                                && !matches!(detent, Some(SheetDetent::Fraction(_)))
                            {
                                *detent = Some(SheetDetent::Fraction(0.5));
                            }
                        });
                    }
                }),
                select_option("Fixed Height (px)").on_select({
                    let doc = doc.clone();
                    let default_px = (screen.height * 0.5).round().clamp(120.0, screen.height);
                    move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Sheet { detent, .. } =
                                    &mut s.presentation
                                && !matches!(detent, Some(SheetDetent::Height(_)))
                            {
                                *detent = Some(SheetDetent::Height(default_px));
                            }
                        });
                    }
                }),
            ];
            items.push(
                vstack(vec![
                    label("Detent")
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    select_items(&mode_opts, &mode_sig, &mode_open)
                        .theme(theme)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build(),
            );

            match cur_detent {
                Some(SheetDetent::Fraction(f)) => {
                    let frac_state = cache.borrow_mut().number_state("__screen_sheet_frac__", f);
                    items.push(
                        vstack(vec![
                            label("Height Fraction")
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                            widgets::number_input(&frac_state)
                                .range(DETENT_FRACTION.min, DETENT_FRACTION.max)
                                .step(0.05)
                                .precision(2)
                                .on_change({
                                    let doc = doc.clone();
                                    move |val: f32| {
                                        doc.update_project(move |p| {
                                            if let Some(s) = p.screens.get_mut(screen_idx)
                                                && let ScreenPresentation::Sheet { detent, .. } =
                                                    &mut s.presentation
                                            {
                                                *detent = Some(SheetDetent::Fraction(val.clamp(
                                                    DETENT_FRACTION.min,
                                                    DETENT_FRACTION.max,
                                                )));
                                            }
                                        });
                                    }
                                })
                                .build()
                                .with_style(|s| s.width_percent(100.0)),
                        ])
                        .gap(Space::Px(2.0))
                        .build(),
                    );
                }
                Some(SheetDetent::Height(h)) => {
                    let h_state = cache
                        .borrow_mut()
                        .number_state("__screen_sheet_height__", h);
                    items.push(
                        vstack(vec![
                            label("Height (px)")
                                .typography(small)
                                .color(tc.text_secondary)
                                .build(),
                            widgets::number_input(&h_state)
                                .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                                .step(10.0)
                                .on_change({
                                    let doc = doc.clone();
                                    move |val: f32| {
                                        doc.update_project(move |p| {
                                            if let Some(s) = p.screens.get_mut(screen_idx)
                                                && let ScreenPresentation::Sheet { detent, .. } =
                                                    &mut s.presentation
                                            {
                                                *detent = Some(SheetDetent::Height(val));
                                            }
                                        });
                                    }
                                })
                                .build()
                                .with_style(|s| s.width_percent(100.0)),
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
                    .on_click_event({
                        let doc = doc.clone();
                        move |_| {
                            doc.update_project(move |p| {
                                if let Some(s) = p.screens.get_mut(screen_idx)
                                    && let ScreenPresentation::Sheet { grabber, .. } =
                                        &mut s.presentation
                                {
                                    *grabber = !*grabber;
                                }
                            });
                            EventResult::Consume
                        }
                    }),
            );
        }
        ScreenPresentation::Drawer { edge, size } => {
            let cur_edge = *edge;
            let cur_size = *size;
            let edge_sig = cache
                .borrow_mut()
                .enum_signal("__screen_drawer_edge__", cur_edge.index());
            let edge_open = cache
                .borrow_mut()
                .bool_signal("__screen_drawer_edge_open__", false);
            let edge_opts: Vec<SelectOption> = DrawerEdgeKind::ALL
                .iter()
                .copied()
                .map(|e| {
                    let doc = doc.clone();
                    select_option(e.label()).on_select(move || {
                        doc.update_project(move |p| {
                            if let Some(s) = p.screens.get_mut(screen_idx)
                                && let ScreenPresentation::Drawer { edge, .. } = &mut s.presentation
                            {
                                *edge = e;
                            }
                        });
                    })
                })
                .collect();
            items.push(
                vstack(vec![
                    label("Edge")
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    select_items(&edge_opts, &edge_sig, &edge_open)
                        .theme(theme)
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                ])
                .gap(Space::Xs)
                .build(),
            );

            let size_label = if cur_edge.is_horizontal() {
                "Width (px)"
            } else {
                "Height (px)"
            };
            let size_state = cache
                .borrow_mut()
                .number_state("__screen_drawer_size__", cur_size);
            items.push(
                vstack(vec![
                    label(size_label)
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                    widgets::number_input(&size_state)
                        .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
                        .step(10.0)
                        .on_change({
                            let doc = doc.clone();
                            move |val: f32| {
                                doc.update_project(move |p| {
                                    if let Some(s) = p.screens.get_mut(screen_idx)
                                        && let ScreenPresentation::Drawer { size, .. } =
                                            &mut s.presentation
                                    {
                                        *size = val;
                                    }
                                });
                            }
                        })
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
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
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            );
        }
    }

    // Dismiss on backdrop toggle (shared by all overlay styles)
    let effective_dismiss = screen.effective_dismiss_on_backdrop();
    items.push(
        widgets::checkbox(effective_dismiss, "Dismiss on backdrop tap")
            .build()
            .on_click_event({
                let doc = doc.clone();
                move |_| {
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
                }
            }),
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
        let under_sig = cache
            .borrow_mut()
            .enum_signal("__screen_preview_underneath__", under_idx);
        let under_open = cache
            .borrow_mut()
            .bool_signal("__screen_preview_underneath_open__", false);

        let mut under_opts = vec![select_option("Auto (Start screen)").on_select({
            let doc = doc.clone();
            move || {
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx) {
                        s.preview_underneath = None;
                    }
                });
            }
        })];
        for name in &other_screens {
            let target = name.clone();
            let doc = doc.clone();
            under_opts.push(select_option(name).on_select(move || {
                let target = target.clone();
                doc.update_project(move |p| {
                    if let Some(s) = p.screens.get_mut(screen_idx) {
                        s.preview_underneath = Some(target);
                    }
                });
            }));
        }
        items.push(
            vstack(vec![
                label("Preview Underneath")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                select_items(&under_opts, &under_sig, &under_open)
                    .theme(theme)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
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
            label("No dismiss path: enable backdrop dismiss or wire a Dismiss Overlay event.")
                .typography(small)
                .color(tc.warning)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(6.0), Space::Px(8.0))
                        .background(tc.warning.with_alpha(0.10))
                        .border(1.0, tc.warning.with_alpha(0.4))
                        .corner_radius(Radius::Px(6.0))
                }),
        );
    }

    items
}
