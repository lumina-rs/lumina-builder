//! Screen Inspector (when no widget is selected) and Multi-Selection Inspector (2+ widgets).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{AlignItems as LuminaAlignItems, EventResult, FontWeight, Role, Signal, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ControlSize, SelectOption, select_items, select_option, text_input,
};

use crate::canvas::resolve_project_theme;
use crate::description::{
    Artboard, CustomPreset, DEVICE_PRESETS, DeviceCategory, NavTransitionKind, NodeStyle, Project,
    QUICK_SCREEN_PRESETS, ResponsiveSizeClass, Screen, Widget, WidgetNode,
};
use crate::validation::SCREEN_SIZE;

use super::reactions::{
    build_project_guard_list, build_project_shortcut_list, build_project_toast_list,
};
use super::responsive::{
    build_artboards_manager_section, build_breakpoints_section, build_presentation_section,
};
use super::{DocRef, EditorCache, InspectorState, section_disclosure};

// =============================================================================
// Screen Inspector (shown when no widget is selected)
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(super) fn build_screen_inspector(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    screen_idx: usize,
    screen: &Screen,
    proj: &Project,
    sec_artboard: &Signal<bool>,
    sec_artboards: &Signal<bool>,
    sec_breakpoints: &Signal<bool>,
    sec_presentation: &Signal<bool>,
    sec_navigation: &Signal<bool>,
    sec_toast_reactions: &Signal<bool>,
    sec_confirmation_guards: &Signal<bool>,
    sec_keyboard_shortcuts: &Signal<bool>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let effective_abs = proj.effective_artboards(screen_idx);
    let multi_artboard = !proj.artboards.is_empty();
    let active_ab_idx = inspector
        .active_artboard
        .get()
        .min(effective_abs.len().saturating_sub(1));
    let active_ab = effective_abs
        .get(active_ab_idx)
        .cloned()
        .unwrap_or_else(|| Artboard::new(&screen.name, screen.width, screen.height));
    let active_class = proj.breakpoints.classify(active_ab.width);

    // Header row: "Screen" + optional Start badge
    let mut header_children = vec![
        label("Screen")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .weight(FontWeight::Bold)
            .build(),
    ];
    if screen.is_start {
        let (start_bg, start_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
        header_children.push(
            View::new()
                .style(
                    Style::new()
                        .padding_left(Space::Px(6.0))
                        .padding_right(Space::Px(6.0))
                        .padding_top(Space::Px(1.0))
                        .padding_bottom(Space::Px(1.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(start_bg),
                )
                .child(
                    label("Start")
                        .font_size((small.size - 1.0).max(9.0))
                        .color(start_fg)
                        .build(),
                ),
        );
    }
    if screen.is_shell {
        header_children.push(
            View::new()
                .style(
                    Style::new()
                        .padding_left(Space::Px(6.0))
                        .padding_right(Space::Px(6.0))
                        .padding_top(Space::Px(1.0))
                        .padding_bottom(Space::Px(1.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(tc.secondary.with_alpha(0.18)),
                )
                .child(
                    label("Shell")
                        .font_size((small.size - 1.0).max(9.0))
                        .color(tc.secondary)
                        .build(),
                ),
        );
    }
    if let Some(badge) = screen.presentation.short_badge() {
        header_children.push(
            View::new()
                .style(
                    Style::new()
                        .padding_left(Space::Px(6.0))
                        .padding_right(Space::Px(6.0))
                        .padding_top(Space::Px(1.0))
                        .padding_bottom(Space::Px(1.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(tc.secondary.with_alpha(0.18)),
                )
                .child(
                    label(badge)
                        .font_size((small.size - 1.0).max(9.0))
                        .color(tc.secondary)
                        .build(),
                ),
        );
    }
    let title_row = hstack(header_children)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.align(LuminaAlignItems::Center));

    // Screen Name (commits on Enter or blur so navigation references update atomically)
    let name_state = cache
        .borrow_mut()
        .text_state("__screen_name__", &screen.name);
    let commit_name = {
        let doc = doc.clone();
        let state = name_state.clone();
        move || {
            let trimmed = state.get_untracked().trim().to_string();
            let (old_name, taken) = {
                let proj = doc.project.get_untracked();
                let old = proj.screens.get(screen_idx).map(|s| s.name.clone());
                let dup = proj
                    .screens
                    .iter()
                    .enumerate()
                    .any(|(i, s)| i != screen_idx && s.name == trimmed);
                (old, dup)
            };
            let Some(old_name) = old_name else { return };
            if trimmed.is_empty() {
                state.set(&old_name);
                doc.toasts.show(
                    widgets::toast("Screen name cannot be empty.")
                        .variant(widgets::ToastVariant::Warning),
                    std::time::Duration::from_secs(3),
                );
                return;
            }
            if old_name == trimmed {
                return;
            }
            if taken {
                state.set(&old_name);
                doc.toasts.show(
                    widgets::toast(format!("A screen named \"{trimmed}\" already exists."))
                        .variant(widgets::ToastVariant::Warning),
                    std::time::Duration::from_secs(3),
                );
                return;
            }
            doc.update_project(move |proj| {
                proj.rename_screen(&old_name, &trimmed);
            });
        }
    };
    let name_field = vstack(vec![
        label("Name")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        text_input(&name_state)
            .size(ControlSize::Small)
            .placeholder("Screen name")
            .on_submit({
                let commit = commit_name.clone();
                move |_: &str| commit()
            })
            .on_blur(commit_name)
            .build(),
    ])
    .gap(Space::Xs)
    .build();

    // Active SizeClass badge row inside Artboard section
    let raw_class_color = match active_class {
        ResponsiveSizeClass::Compact => tc.warning,
        ResponsiveSizeClass::Regular => tc.primary,
        ResponsiveSizeClass::Expanded => tc.secondary,
    };
    let (class_bg, class_fg) = crate::theme::accent_pill(raw_class_color, tc.surface, 0.16);
    let size_class_row = hstack(vec![
        label("Size Class")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        spacer().into(),
        View::new()
            .style(
                Style::new()
                    .padding_vh(Space::Px(1.0), Space::Px(6.0))
                    .corner_radius(Radius::Px(4.0))
                    .background(class_bg),
            )
            .child(
                label(format!(
                    "{} ({})",
                    active_class.label(),
                    proj.breakpoints.range_label(active_class)
                ))
                .font_size((small.size - 1.0).max(9.0))
                .color(class_fg)
                .weight(FontWeight::SemiBold)
                .build(),
            ),
    ])
    .align(LuminaAlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    // Side-by-side Width & Height inputs (targets active artboard; mirrors artboard 0 / single mode onto screen)
    let w_num = cache
        .borrow_mut()
        .number_state("__screen_width__", active_ab.width);
    let h_num = cache
        .borrow_mut()
        .number_state("__screen_height__", active_ab.height);

    let width_col = vstack(vec![
        label("Width")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&w_num)
            .size(ControlSize::Small)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.width = val;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.width = val;
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.width = val;
                            }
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

    let height_col = vstack(vec![
        label("Height")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        widgets::number_input(&h_num)
            .size(ControlSize::Small)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change({
                let doc = doc.clone();
                move |val: f32| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.height = val;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.height = val;
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.height = val;
                            }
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

    let dims_row = hstack(vec![width_col, height_col])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Quick Size presets (Desktop / Wide / Mobile) as a real segmented control
    let quick_preset_names: Vec<&str> = QUICK_SCREEN_PRESETS.iter().map(|p| p.name).collect();
    let active_quick_preset = QUICK_SCREEN_PRESETS.iter().position(|preset| {
        (active_ab.width - preset.width).abs() < 1.0
            && (active_ab.height - preset.height).abs() < 1.0
    });
    let quick_presets_control =
        widgets::segmented_control_controlled(&quick_preset_names, active_quick_preset, {
            let doc = doc.clone();
            let on_fit = inspector.on_fit_canvas.clone();
            move |preset_idx: usize| {
                let Some(preset) = QUICK_SCREEN_PRESETS.get(preset_idx) else {
                    return;
                };
                let pw = preset.width;
                let ph = preset.height;
                let preset_name = preset.name;
                let needs_resize = {
                    let proj = doc.project.get_untracked();
                    if proj.artboards.is_empty() {
                        proj.screens.get(screen_idx).is_some_and(|s| {
                            (s.width - pw).abs() > f32::EPSILON
                                || (s.height - ph).abs() > f32::EPSILON
                        })
                    } else {
                        proj.artboards.get(active_ab_idx).is_some_and(|a| {
                            (a.width - pw).abs() > f32::EPSILON
                                || (a.height - ph).abs() > f32::EPSILON
                        })
                    }
                };
                if needs_resize {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                s.width = pw;
                                s.height = ph;
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.width = pw;
                                a.height = ph;
                                a.name = preset_name.to_string();
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                s.width = pw;
                                s.height = ph;
                            }
                        }
                    });
                }
                if let Some(fit) = &on_fit {
                    fit();
                }
            }
        })
        .key("inspector-quick-presets")
        .label("Quick artboard size presets")
        .size(ControlSize::Small)
        .full_width(true)
        .theme(theme)
        .build();

    // Categorized Device Preset picker (Phone / Tablet / Desktop + Custom presets)
    let mut device_opts: Vec<SelectOption> = Vec::new();
    let mut matched_idx: usize = 0;
    device_opts.push(select_option("Custom dimensions"));
    for category in DeviceCategory::BUILTIN {
        for preset in DEVICE_PRESETS.iter().filter(|p| p.category == category) {
            let opt_idx = device_opts.len();
            if (active_ab.width - preset.width).abs() < 1.0
                && (active_ab.height - preset.height).abs() < 1.0
            {
                matched_idx = opt_idx;
            }
            let lbl = format!(
                "{}: {} ({}\u{00D7}{})",
                category.label(),
                preset.name,
                preset.width as i32,
                preset.height as i32
            );
            let pw = preset.width;
            let ph = preset.height;
            let pname = preset.name;
            let is_phone = preset.category == DeviceCategory::Phone;
            let doc_c = doc.clone();
            let on_fit = inspector.on_fit_canvas.clone();
            device_opts.push(select_option(lbl).on_select(move || {
                doc_c.update_project(move |proj| {
                    if proj.artboards.is_empty() {
                        if let Some(s) = proj.screens.get_mut(screen_idx) {
                            s.width = pw;
                            s.height = ph;
                        }
                    } else {
                        if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                            a.width = pw;
                            a.height = ph;
                            a.name = pname.to_string();
                            a.show_bezel = is_phone;
                        }
                        if active_ab_idx == 0
                            && let Some(s) = proj.screens.get_mut(screen_idx)
                        {
                            s.width = pw;
                            s.height = ph;
                        }
                    }
                });
                if let Some(fit) = &on_fit {
                    fit();
                }
            }));
        }
    }
    for cp in &proj.custom_presets {
        let opt_idx = device_opts.len();
        if (active_ab.width - cp.width).abs() < 1.0 && (active_ab.height - cp.height).abs() < 1.0 {
            matched_idx = opt_idx;
        }
        let lbl = format!(
            "Custom: {} ({}\u{00D7}{})",
            cp.name, cp.width as i32, cp.height as i32
        );
        let pw = cp.width;
        let ph = cp.height;
        let pname = cp.name.clone();
        let doc_c = doc.clone();
        let on_fit = inspector.on_fit_canvas.clone();
        device_opts.push(select_option(lbl).on_select(move || {
            let pname = pname.clone();
            doc_c.update_project(move |proj| {
                if proj.artboards.is_empty() {
                    if let Some(s) = proj.screens.get_mut(screen_idx) {
                        s.width = pw;
                        s.height = ph;
                    }
                } else {
                    if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                        a.width = pw;
                        a.height = ph;
                        a.name = pname;
                    }
                    if active_ab_idx == 0
                        && let Some(s) = proj.screens.get_mut(screen_idx)
                    {
                        s.width = pw;
                        s.height = ph;
                    }
                }
            });
            if let Some(fit) = &on_fit {
                fit();
            }
        }));
    }
    let dev_sig = cache
        .borrow_mut()
        .enum_signal("__device_preset_select__", matched_idx);
    let dev_open = cache
        .borrow_mut()
        .bool_signal("__device_preset_open__", false);
    let device_picker = vstack(vec![
        label("Device Preset")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        select_items(&device_opts, &dev_sig, &dev_open)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build();

    // Orientation flip & Fit to Content action row
    let orient_label = if active_ab.is_landscape() {
        "Portrait"
    } else {
        "Landscape"
    };
    let mut artboard_actions = vec![
        widgets::button(format!("Flip \u{21C4} {orient_label}"))
            .key("inspector-flip-orientation")
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))
            .on_click_event({
                let doc = doc.clone();
                let on_fit = inspector.on_fit_canvas.clone();
                move |_| {
                    doc.update_project(move |proj| {
                        if proj.artboards.is_empty() {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                std::mem::swap(&mut s.width, &mut s.height);
                            }
                        } else {
                            if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                                a.flip_orientation();
                            }
                            if active_ab_idx == 0
                                && let Some(s) = proj.screens.get_mut(screen_idx)
                            {
                                std::mem::swap(&mut s.width, &mut s.height);
                            }
                        }
                    });
                    if let Some(fit) = &on_fit {
                        fit();
                    }
                    EventResult::Consume
                }
            }),
    ];
    if let Some(on_fit_content) = inspector.on_fit_content.clone() {
        artboard_actions.push(
            widgets::button("Fit Content")
                .key("inspector-fit-content")
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .on_click_event(move |_| {
                    on_fit_content();
                    EventResult::Consume
                }),
        );
    }
    let actions_row = hstack(artboard_actions)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Device bezel chrome toggle
    let show_bezel = active_ab.show_bezel;
    let bezel_sig = cache
        .borrow_mut()
        .bool_signal("__screen_bezel__", show_bezel);
    let bezel_toggle = widgets::toggle(&bezel_sig, "Device bezel frame")
        .theme(theme)
        .on_change({
            let doc = doc.clone();
            move |next: bool| {
                doc.update_project(move |proj| {
                    proj.materialize_artboards(screen_idx);
                    if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                        a.show_bezel = next;
                    }
                });
            }
        })
        .build();

    // Save current dimensions as a project custom preset
    let cp_name_state = cache
        .borrow_mut()
        .draft_text_state("__custom_preset_name__", "");
    let save_custom_preset = {
        let doc = doc.clone();
        let cp_state = cp_name_state.clone();
        let cw = active_ab.width;
        let ch = active_ab.height;
        move || {
            let trimmed = cp_state.get_untracked().trim().to_string();
            let name = if trimmed.is_empty() {
                format!("{}\u{00D7}{}", cw.round() as i32, ch.round() as i32)
            } else {
                trimmed
            };
            cp_state.set("");
            doc.update_project(move |proj| {
                proj.custom_presets.retain(|p| p.name != name);
                proj.custom_presets.push(CustomPreset {
                    name,
                    width: cw,
                    height: ch,
                });
            });
        }
    };
    let save_custom_row = hstack(vec![
        text_input(&cp_name_state)
            .size(ControlSize::Small)
            .placeholder("Save preset name\u{2026}")
            .on_submit({
                let save = save_custom_preset.clone();
                move |_: &str| save()
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        widgets::button("Save")
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .on_click_event({
                let save = save_custom_preset;
                move |_| {
                    save();
                    EventResult::Consume
                }
            }),
    ])
    .gap(Space::Xs)
    .align(LuminaAlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let quick_presets_group = vstack(vec![
        label("Presets")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        quick_presets_control,
    ])
    .gap(Space::Xs)
    .build();

    let mut artboard_items = vec![
        size_class_row,
        dims_row,
        quick_presets_group,
        device_picker,
        save_custom_row,
        actions_row,
        bezel_toggle,
    ];
    let target_w = screen.width;
    let target_h = screen.height;
    let other_screens_differ = !multi_artboard
        && proj.screens.iter().enumerate().any(|(i, s)| {
            i != screen_idx
                && ((s.width - target_w).abs() >= 1.0 || (s.height - target_h).abs() >= 1.0)
        });
    if other_screens_differ {
        artboard_items.push(
            widgets::button("Apply size to all screens")
                .variant(widgets::ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .build()
                .key("inspector-apply-size-all-screens")
                .with_style(|s| s.width_percent(100.0))
                .on_click_event({
                    let doc = doc.clone();
                    move |_| {
                        doc.update_project(move |proj| {
                            for s in &mut proj.screens {
                                s.width = target_w;
                                s.height = target_h;
                            }
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    // Start screen toggle (screen-level identity property; disabled for overlays and shells)
    let is_start = screen.is_start;
    let is_shell = screen.is_shell;
    let is_overlay = screen.is_overlay();
    let start_sig = cache
        .borrow_mut()
        .bool_signal("__screen_is_start__", is_start);
    let start_toggle = widgets::toggle(&start_sig, "Start screen")
        .theme(theme)
        .disabled(is_overlay || is_shell)
        .on_change({
            let doc = doc.clone();
            let sig = start_sig.clone();
            move |checked: bool| {
                if checked && !is_start && !is_overlay && !is_shell {
                    doc.update_project(move |proj| {
                        for (i, s) in proj.screens.iter_mut().enumerate() {
                            s.is_start = i == screen_idx;
                        }
                    });
                } else if !checked && is_start {
                    // A project always needs a start screen; keep active until another screen is promoted.
                    sig.set(true);
                }
            }
        })
        .build();

    let mut identity_items = vec![title_row, name_field, start_toggle];

    // Shared layout shell controls (§1.1)
    if is_shell {
        let shell_sig = cache.borrow_mut().bool_signal("__screen_is_shell__", true);
        identity_items.push(
            widgets::toggle(&shell_sig, "Shared layout shell")
                .theme(theme)
                .on_change({
                    let doc = doc.clone();
                    move |checked: bool| {
                        if !checked {
                            doc.update_project(move |proj| {
                                proj.unset_shell_screen(screen_idx);
                            });
                        }
                    }
                })
                .build(),
        );
        if !screen.has_route_outlet() {
            identity_items.push(
                label("Add a RouteOutlet widget so routed screens mount inside this shell.")
                    .typography(small)
                    .color(tc.warning)
                    .wrap()
                    .build(),
            );
            identity_items.push(
                widgets::button("+ Insert Route Outlet")
                    .variant(widgets::ButtonVariant::Secondary)
                    .size(ControlSize::Small)
                    .build()
                    .key("inspector-insert-route-outlet")
                    .with_style(|s| s.width_percent(100.0))
                    .on_click_event({
                        let doc = doc.clone();
                        move |_| {
                            doc.update_project(move |proj| {
                                if let Some(s) = proj.screens.get_mut(screen_idx) {
                                    let outlet = crate::description::WidgetNode::new(
                                        crate::description::Widget::RouteOutlet,
                                    )
                                    .with_name("Route Content")
                                    .with_style(
                                        crate::description::NodeStyle {
                                            width: Some(crate::description::Dimension::Percent(
                                                100.0,
                                            )),
                                            flex_grow: Some(1.0),
                                            ..Default::default()
                                        },
                                    );
                                    s.root.children.push(outlet);
                                }
                            });
                            EventResult::Consume
                        }
                    }),
            );
        }
    } else if !is_overlay {
        if let Some(shell_idx) = proj.shell_screen_index()
            && let Some(shell) = proj.screens.get(shell_idx)
        {
            let use_shell_sig = cache
                .borrow_mut()
                .bool_signal("__screen_use_shell__", screen.use_shell);
            let active_screen_sig = inspector.active_screen.clone();
            let sel_sig = inspector.selection.clone();
            let edit_shell_btn = widgets::button("Edit")
                .key("inspector-edit-shell-screen")
                .variant(widgets::ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .label(format!("Edit shell screen {}", shell.name))
                .on_click_event(move |_| {
                    active_screen_sig.set(shell_idx);
                    sel_sig.set(std::collections::HashSet::new());
                    EventResult::Consume
                });
            identity_items.push(
                hstack(vec![
                    widgets::toggle(&use_shell_sig, format!("Wrap in shell ({})", shell.name))
                        .theme(theme)
                        .on_change({
                            let doc = doc.clone();
                            move |checked: bool| {
                                doc.update_project(move |proj| {
                                    if let Some(s) = proj.screens.get_mut(screen_idx) {
                                        s.use_shell = checked;
                                    }
                                });
                            }
                        })
                        .build(),
                    spacer().into(),
                    edit_shell_btn,
                ])
                .gap(Space::Xs)
                .align(LuminaAlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
            );
        } else if proj.screens.len() >= 2 {
            let shell_sig = cache.borrow_mut().bool_signal("__screen_is_shell__", false);
            identity_items.push(
                widgets::toggle(&shell_sig, "Use as shared layout shell")
                    .theme(theme)
                    .on_change({
                        let doc = doc.clone();
                        move |checked: bool| {
                            if checked {
                                doc.update_project(move |proj| {
                                    proj.set_shell_screen(screen_idx);
                                });
                            }
                        }
                    })
                    .build(),
            );
        }
    }

    // Multi-Artboards manager section (§1.10)
    let artboards_items = build_artboards_manager_section(
        inspector,
        doc,
        cache,
        screen_idx,
        proj,
        &effective_abs,
        active_ab_idx,
        theme,
    );
    let artboards_title = if effective_abs.len() > 1 {
        format!("Responsive Artboards ({})", effective_abs.len())
    } else {
        "Responsive Artboards".to_string()
    };

    // Project Responsive Breakpoints + Min Window Size section (§1.10)
    let breakpoints_items = build_breakpoints_section(doc, cache, proj, theme);
    let breakpoints_title = if proj.breakpoints.is_default() {
        "Breakpoints".to_string()
    } else {
        format!(
            "Breakpoints ({}/{})",
            proj.breakpoints.compact.round() as i32,
            proj.breakpoints.expanded.round() as i32
        )
    };

    let presentation_items =
        build_presentation_section(doc, cache, screen_idx, screen, proj, theme);

    let identity = vstack(identity_items)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));

    // Project-wide default screen transition + connection counts
    let def_tr_sig = cache.borrow_mut().enum_signal(
        "__project_default_transition__",
        proj.default_transition.index(),
    );
    let def_tr_open = cache
        .borrow_mut()
        .bool_signal("__project_default_transition_open__", false);
    let def_tr_options: Vec<SelectOption> = NavTransitionKind::ALL
        .iter()
        .copied()
        .map(|kind| {
            let doc = doc.clone();
            select_option(kind.label()).on_select(move || {
                doc.update_project(move |p| {
                    p.default_transition = kind;
                });
            })
        })
        .collect();
    let default_transition_field = vstack(vec![
        label("Default Transition")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
        select_items(&def_tr_options, &def_tr_sig, &def_tr_open)
            .size(ControlSize::Small)
            .theme(theme)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Xs)
    .build();

    let edges = proj.nav_edges();
    let outgoing = edges
        .iter()
        .filter(|e| e.source_screen_idx == screen_idx)
        .count();
    let incoming = edges
        .iter()
        .filter(|e| e.target_screen_idx == Some(screen_idx))
        .count();
    let links_summary = label(format!("{outgoing} outgoing \u{00B7} {incoming} incoming"))
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let hint = label("Select a widget on the canvas or Layers panel to edit its properties.")
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let toast_title = if proj.toast_reactions.is_empty() {
        "Toast Reactions".to_string()
    } else {
        format!("Toast Reactions ({})", proj.toast_reactions.len())
    };
    let guard_title = if proj.confirmation_guards.is_empty() {
        "Confirmation Guards".to_string()
    } else {
        format!("Confirmation Guards ({})", proj.confirmation_guards.len())
    };
    let shortcut_title = if proj.keyboard_shortcuts.is_empty() {
        "Keyboard Shortcuts".to_string()
    } else {
        format!("Keyboard Shortcuts ({})", proj.keyboard_shortcuts.len())
    };

    let app_theme = resolve_project_theme(proj);
    let toast_items = build_project_toast_list(doc, cache, proj, theme, &*app_theme);
    let guard_items = build_project_guard_list(doc, cache, proj, theme, &*app_theme);
    let shortcut_items = build_project_shortcut_list(inspector, doc, cache, proj, theme);

    let project_heading = label("PROJECT")
        .typography(small)
        .color(tc.text_tertiary)
        .weight(FontWeight::SemiBold)
        .build()
        .role(Role::Heading { level: 3 })
        .with_style(|s| s.padding_top(Space::Xs));

    vec![
        identity,
        divider().build(),
        section_disclosure("Artboard", sec_artboard, artboard_items, theme),
        section_disclosure("Presentation", sec_presentation, presentation_items, theme),
        divider().build(),
        project_heading,
        section_disclosure(&artboards_title, sec_artboards, artboards_items, theme),
        section_disclosure(
            &breakpoints_title,
            sec_breakpoints,
            breakpoints_items,
            theme,
        ),
        section_disclosure(
            "Navigation",
            sec_navigation,
            vec![default_transition_field, links_summary],
            theme,
        ),
        section_disclosure(&toast_title, sec_toast_reactions, toast_items, theme),
        section_disclosure(&guard_title, sec_confirmation_guards, guard_items, theme),
        section_disclosure(
            &shortcut_title,
            sec_keyboard_shortcuts,
            shortcut_items,
            theme,
        ),
        divider().build(),
        hint,
    ]
}

// =============================================================================
// Multi-Selection Inspector (shown when 2+ widgets are selected)
// =============================================================================

pub(super) fn build_multi_selection_inspector(
    doc: &DocRef,
    selection: &Signal<HashSet<String>>,
    root: &WidgetNode,
    selected_ids: &HashSet<String>,
    sec_wrap_in: &Signal<bool>,
    sec_bulk_actions: &Signal<bool>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);

    let mut type_counts: std::collections::BTreeMap<&'static str, usize> =
        std::collections::BTreeMap::new();
    let mut all_hidden = true;
    let mut all_locked = true;
    let mut any_styled = false;
    let mut deletable_count = 0usize;
    let mut found_count = 0usize;

    for id in selected_ids {
        if let Some(node) = root.find_node(id) {
            found_count += 1;
            *type_counts.entry(node.widget.type_name()).or_insert(0) += 1;
            if !node.hidden {
                all_hidden = false;
            }
            if !node.locked {
                all_locked = false;
            }
            if !node.style.is_empty() {
                any_styled = true;
            }
            if node.id.0 != root.id.0 {
                deletable_count += 1;
            }
        }
    }

    let breakdown: String = type_counts
        .into_iter()
        .map(|(ty, n)| {
            if n == 1 {
                format!("1 {ty}")
            } else {
                format!("{n} {ty}s")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let identity = vstack(vec![
        label(format!("{found_count} widgets selected"))
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .weight(FontWeight::Bold)
            .build(),
        label(breakdown)
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let ids_vec: Vec<String> = selected_ids.iter().cloned().collect();

    // Wrap buttons (VStack / HStack / Panel)
    let make_wrap_btn = |btn_label: &str, make_container: fn() -> Widget| {
        let doc = doc.clone();
        let selection = selection.clone();
        let ids = ids_vec.clone();
        widgets::button(btn_label)
            .variant(widgets::ButtonVariant::Secondary)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))
            .on_click_event(move |_| {
                let ids_for_edit = ids.clone();
                let new_wrapper_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
                let cap = new_wrapper_id.clone();
                doc.update_active_root(move |root| {
                    let Some(first_id) = ids_for_edit.first() else {
                        return;
                    };
                    let Some((parent_children, first_idx)) = root.find_parent_of_mut(first_id)
                    else {
                        return;
                    };
                    let mut indices: Vec<usize> = parent_children
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| ids_for_edit.contains(&c.id.0))
                        .map(|(i, _)| i)
                        .collect();
                    if indices.is_empty() {
                        return;
                    }
                    indices.sort_unstable();
                    let mut removed: Vec<WidgetNode> = Vec::with_capacity(indices.len());
                    for &i in indices.iter().rev() {
                        removed.push(parent_children.remove(i));
                    }
                    removed.reverse();
                    let wrapper = WidgetNode::new(make_container()).with_children(removed);
                    *cap.borrow_mut() = Some(wrapper.id.0.clone());
                    let insert_pos = first_idx.min(parent_children.len());
                    parent_children.insert(insert_pos, wrapper);
                });
                if let Some(wid) = new_wrapper_id.borrow_mut().take() {
                    selection.set(HashSet::from([wid]));
                }
                EventResult::Consume
            })
    };

    let wrap_row = hstack(vec![
        make_wrap_btn("VStack", || Widget::VStack { gap: Some(8.0) }),
        make_wrap_btn("HStack", || Widget::HStack { gap: Some(8.0) }),
        make_wrap_btn("Panel", || Widget::Panel { glass: None }),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0));

    // Bulk state actions: Hide/Show, Lock/Unlock, Clear Styles, Delete
    let hide_btn = widgets::button(if all_hidden { "Show All" } else { "Hide All" })
        .key("inspector-bulk-hide")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            let target_hidden = !all_hidden;
            move |_| {
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.hidden = target_hidden;
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let lock_btn = widgets::button(if all_locked { "Unlock All" } else { "Lock All" })
        .key("inspector-bulk-lock")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            let target_locked = !all_locked;
            move |_| {
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.locked = target_locked;
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let visibility_row = hstack(vec![hide_btn, lock_btn])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let clear_styles_btn = widgets::button("Clear Style Overrides")
        .variant(widgets::ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .disabled(!any_styled)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click_event({
            let doc = doc.clone();
            let ids = ids_vec.clone();
            move |_| {
                if !any_styled {
                    return EventResult::Consume;
                }
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if let Some(node) = root.find_node_mut(id) {
                            node.style = NodeStyle::default();
                        }
                    }
                });
                EventResult::Consume
            }
        });

    let delete_btn = widgets::button("Delete Selected")
        .variant(widgets::ButtonVariant::Danger)
        .size(ControlSize::Small)
        .disabled(deletable_count == 0)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click_event({
            let doc = doc.clone();
            let selection = selection.clone();
            let ids = ids_vec;
            move |_| {
                if deletable_count == 0 {
                    return EventResult::Consume;
                }
                let ids = ids.clone();
                doc.update_active_root(move |root| {
                    for id in &ids {
                        if root.id.0 != *id {
                            root.remove_node(id);
                        }
                    }
                });
                selection.update(|s| s.clear());
                EventResult::Consume
            }
        });

    vec![
        identity,
        divider().build(),
        section_disclosure("Wrap In", sec_wrap_in, vec![wrap_row], theme),
        section_disclosure(
            "Bulk Actions",
            sec_bulk_actions,
            vec![
                visibility_row,
                clear_styles_btn,
                divider().build(),
                delete_btn,
            ],
            theme,
        ),
    ]
}
