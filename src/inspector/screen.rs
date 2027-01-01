//! Screen Inspector (when no widget is selected) and Multi-Selection Inspector (2+ widgets).

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{
    AlignItems as LuminaAlignItems, EventResult, FontWeight, Role, Signal, Style, View, clone,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{self, SelectOption, select_items_with_state, select_option, text_input};
use lumina_ui::{Radius, StateStore};

use crate::canvas::resolve_project_theme;
use crate::description::{
    Artboard, CustomPreset, DEVICE_PRESETS, DeviceCategory, LayoutDirection, NavTransitionKind,
    NodeStyle, Project, ProjectClosePolicy, QUICK_SCREEN_PRESETS, ResponsiveSizeClass, Screen,
    Widget, WidgetNode, WindowBackdrop,
};
use crate::validation::{SCREEN_SIZE, TRAFFIC_LIGHT_INSET};

use super::reactions::{
    build_project_guard_list, build_project_shortcut_list, build_project_toast_list,
};
use super::responsive::{
    build_artboards_manager_section, build_breakpoints_section, build_presentation_section,
};
use super::{DocRef, InspectorState, section_disclosure};

// =============================================================================
// Screen Inspector (shown when no widget is selected)
// =============================================================================

fn human_locale_name(tag: &str) -> String {
    let lang = tag.split(['-', '_']).next().unwrap_or(tag);
    match lang.to_ascii_lowercase().as_str() {
        "en" => "English".to_string(),
        "de" => "German".to_string(),
        "fr" => "French".to_string(),
        "es" => "Spanish".to_string(),
        "it" => "Italian".to_string(),
        "pt" => "Portuguese".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "zh" => "Chinese".to_string(),
        "ar" => "Arabic".to_string(),
        "he" => "Hebrew".to_string(),
        "fa" => "Persian".to_string(),
        "hi" => "Hindi".to_string(),
        "th" => "Thai".to_string(),
        "nl" => "Dutch".to_string(),
        "sv" => "Swedish".to_string(),
        "pl" => "Polish".to_string(),
        "tr" => "Turkish".to_string(),
        "ru" => "Russian".to_string(),
        "uk" => "Ukrainian".to_string(),
        _ => tag.to_string(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_screen_inspector(
    inspector: &InspectorState,
    doc: &DocRef,
    cache: &StateStore,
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
    let name_state = cache.text("__screen_name__", &screen.name);
    let commit_name = clone!([doc, name_state => state], move || {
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
            doc.toasts.warning("Screen name cannot be empty.");
            return;
        }
        if old_name == trimmed {
            return;
        }
        if taken {
            state.set(&old_name);
            doc.toasts
                .warning(format!("A screen named \"{trimmed}\" already exists."));
            return;
        }
        doc.update_project(move |proj| {
            proj.rename_screen(&old_name, &trimmed);
        });
    });
    let name_field = vstack(vec![
        label("Name").caption().build(),
        text_input(&name_state)
            .placeholder("Screen name")
            .on_submit(clone!([commit_name => commit], move |_: &str| commit()))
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
        label("Size Class").caption().build(),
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
    .build()
    .fill_width();

    // Side-by-side Width & Height inputs (targets active artboard; mirrors artboard 0 / single mode onto screen)
    let w_num = cache.number("__screen_width__", active_ab.width);
    let h_num = cache.number("__screen_height__", active_ab.height);

    let width_col = vstack(vec![
        label("Width").caption().build(),
        widgets::number_input(&w_num)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change(clone!([doc], move |val: f32| {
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
            }))
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .flex_fill();

    let height_col = vstack(vec![
        label("Height").caption().build(),
        widgets::number_input(&h_num)
            .range(SCREEN_SIZE.min, SCREEN_SIZE.max)
            .step(10.0)
            .on_change(clone!([doc], move |val: f32| {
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
            }))
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .flex_fill();

    let dims_row = hstack(vec![width_col, height_col])
        .gap(Space::Sm)
        .build()
        .fill_width();

    // Quick Size presets (Desktop / Wide / Mobile) as a real segmented control
    let quick_preset_names: Vec<&str> = QUICK_SCREEN_PRESETS.iter().map(|p| p.name).collect();
    let active_quick_preset = QUICK_SCREEN_PRESETS.iter().position(|preset| {
        (active_ab.width - preset.width).abs() < 1.0
            && (active_ab.height - preset.height).abs() < 1.0
    });
    let quick_presets_control = widgets::segmented_control_controlled(
        &quick_preset_names,
        active_quick_preset,
        clone!([doc, inspector.on_fit_canvas => on_fit], move |preset_idx: usize| {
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
                        (s.width - pw).abs() > f32::EPSILON || (s.height - ph).abs() > f32::EPSILON
                    })
                } else {
                    proj.artboards.get(active_ab_idx).is_some_and(|a| {
                        (a.width - pw).abs() > f32::EPSILON || (a.height - ph).abs() > f32::EPSILON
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
        }),
    )
    .key("inspector-quick-presets")
    .label("Quick artboard size presets")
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
            device_opts.push(select_option(lbl).on_select(clone!(
                [doc => doc_c, inspector.on_fit_canvas => on_fit],
                move || {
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
                }
            )));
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
        device_opts.push(select_option(lbl).on_select(clone!(
            [cp.name => pname, doc => doc_c, inspector.on_fit_canvas => on_fit],
            move || {
                doc_c.update_project(clone!([pname], move |proj| {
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
                }));
                if let Some(fit) = &on_fit {
                    fit();
                }
            }
        )));
    }
    let dev_state = cache.select_index("__device_preset_select__", matched_idx);
    let device_picker = vstack(vec![
        label("Device Preset").caption().build(),
        select_items_with_state(&device_opts, &dev_state)
            .label("Device Preset")
            .theme(theme)
            .build()
            .fill_width(),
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
        lumina_ui::overlay::Tooltip::new(format!(
            "Swap artboard width and height to {orient_label} ({})",
            crate::shortcuts::flip_artboard_orientation().display()
        ))
        .trigger(
            widgets::button(format!("Flip to {orient_label}"))
                .key("inspector-flip-orientation")
                .icon(crate::icons::ROTATE_ORIENTATION_ICON)
                .variant(widgets::ButtonVariant::Secondary)
                .truncate()
                .build(),
        )
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click_event(clone!([doc, inspector.on_fit_canvas => on_fit], move |_| {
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
        })),
    ];
    if let Some(on_fit_content) = inspector.on_fit_content.clone() {
        artboard_actions.push(
            lumina_ui::overlay::Tooltip::new("Resize artboard height to match its current content")
                .trigger(
                    widgets::button("Fit Content")
                        .key("inspector-fit-content")
                        .variant(widgets::ButtonVariant::Secondary)
                        .truncate()
                        .build(),
                )
                .build()
                .with_style(|s| s.min_width(0.0))
                .on_click_event(move |_| {
                    on_fit_content();
                    EventResult::Consume
                }),
        );
    }
    let actions_row = hstack(artboard_actions)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0).min_width(0.0));

    // Device bezel chrome toggle
    let show_bezel = active_ab.show_bezel;
    let bezel_sig = cache.synced_bool("__screen_bezel__", show_bezel);
    let bezel_toggle = widgets::toggle(&bezel_sig, "Device bezel frame")
        .theme(theme)
        .on_change(clone!([doc], move |next: bool| {
            doc.update_project(move |proj| {
                proj.materialize_artboards(screen_idx);
                if let Some(a) = proj.artboards.get_mut(active_ab_idx) {
                    a.show_bezel = next;
                }
            });
        }))
        .build();

    // Save current dimensions as a project custom preset
    let cp_name_state = cache.text_draft("__custom_preset_name__", "");
    let cw = active_ab.width;
    let ch = active_ab.height;
    let save_custom_preset = clone!([doc, cp_name_state => cp_state], move || {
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
    });
    let save_custom_row = hstack(vec![
        text_input(&cp_name_state)
            .placeholder("Save preset name\u{2026}")
            .on_submit(clone!([save_custom_preset => save], move |_: &str| save()))
            .build()
            .flex_fill(),
        widgets::button("Save")
            .variant(widgets::ButtonVariant::Secondary)
            .build()
            .on_click_event(move |_| {
                save_custom_preset();
                EventResult::Consume
            }),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width();

    let quick_presets_group = vstack(vec![
        label("Presets").caption().build(),
        quick_presets_control,
    ])
    .gap(Space::Xs)
    .build();

    let dir_idx = proj
        .direction
        .and_then(|d| LayoutDirection::ALL.iter().position(|&v| v == d))
        .map_or(0, |i| i + 1);
    let dir_state = cache.select_index("__screen_project_direction__", dir_idx);
    let mut dir_opts: Vec<SelectOption> = Vec::with_capacity(LayoutDirection::ALL.len() + 1);
    dir_opts.push(
        select_option("Default (LTR)").on_select(clone!([doc], move || {
            doc.update_project(|proj| proj.direction = None);
        })),
    );
    for &variant in LayoutDirection::ALL {
        dir_opts.push(
            select_option(variant.label()).on_select(clone!([doc], move || {
                doc.update_project(move |proj| proj.direction = Some(variant));
            })),
        );
    }
    let project_dir_row = vstack(vec![
        label("Layout Direction").caption().build(),
        select_items_with_state(&dir_opts, &dir_state)
            .label("Layout Direction")
            .theme(theme)
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width();

    let logical_edges_toggle = widgets::checkbox(
        proj.export.logical_edges,
        "Export logical inline edges (RTL-ready)",
    )
    .build()
    .key("inspector-export-logical-edges")
    .on_click(clone!([doc], move || {
        doc.update_project(|proj| proj.export.logical_edges = !proj.export.logical_edges);
    }));

    // Project Default Locale & Fluent (.ftl) localization controls
    const DEFAULT_LOCALE_PRESETS: &[(&str, Option<&str>)] = &[
        ("Default (Unset)", None),
        ("System Locale (Auto)", Some("system")),
        ("English (en-US)", Some("en-US")),
        ("German (de-DE)", Some("de-DE")),
        ("French (fr-FR)", Some("fr-FR")),
        (
            "Japanese \u{2014} Reiwa (ja-JP)",
            Some("ja-JP-u-ca-japanese"),
        ),
        (
            "Arabic \u{2014} Hijri (ar-SA)",
            Some("ar-SA-u-ca-islamic-umalqura"),
        ),
        ("Hebrew (he-IL)", Some("he-IL-u-ca-hebrew")),
        ("Persian (fa-IR)", Some("fa-IR-u-ca-persian")),
        (
            "Thai \u{2014} Buddhist (th-TH)",
            Some("th-TH-u-ca-buddhist"),
        ),
    ];
    let cur_locale = proj
        .i18n
        .default_locale
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut loc_idx = DEFAULT_LOCALE_PRESETS
        .iter()
        .position(|(_, tag)| *tag == cur_locale)
        .unwrap_or(0);
    let mut loc_opts: Vec<SelectOption> = Vec::with_capacity(DEFAULT_LOCALE_PRESETS.len() + 1);
    for &(lbl, tag) in DEFAULT_LOCALE_PRESETS {
        let tag_owned = tag.map(str::to_string);
        loc_opts.push(
            select_option(lbl).on_select(clone!([doc, tag_owned], move || {
                doc.update_project(clone!([tag_owned], move |proj| {
                    proj.i18n.default_locale = tag_owned;
                }));
            })),
        );
    }
    if let Some(custom) = cur_locale
        && !DEFAULT_LOCALE_PRESETS
            .iter()
            .any(|(_, t)| *t == Some(custom))
    {
        loc_idx = loc_opts.len();
        loc_opts.push(select_option(format!("Custom ({custom})")));
    }
    let loc_state = cache.select_index("__screen_project_locale__", loc_idx);
    let project_locale_row = vstack(vec![
        label("Default Locale").caption().build(),
        select_items_with_state(&loc_opts, &loc_state)
            .label("Default Locale")
            .theme(theme)
            .build()
            .fill_width(),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width();

    let fluent_toggle = widgets::checkbox(proj.i18n.fluent_enabled, "Localization & Translations")
        .build()
        .key("inspector-fluent-enabled")
        .on_click(clone!([doc], move || {
            doc.update_project(|proj| {
                proj.i18n.fluent_enabled = !proj.i18n.fluent_enabled;
                if proj.i18n.fluent_enabled && proj.i18n.locales.is_empty() {
                    let app_name = proj.metadata.name.trim();
                    let title = if app_name.is_empty() {
                        "My App"
                    } else {
                        app_name
                    };
                    proj.i18n.locales.insert(
                        "en-US".to_string(),
                        format!("app-title = {title}\nwelcome = Welcome to {title}\n"),
                    );
                }
            });
        }));

    let mut i18n_children = vec![project_locale_row, fluent_toggle];
    if proj.i18n.fluent_enabled || !proj.i18n.locales.is_empty() {
        let tags_summary = if proj.i18n.locales.is_empty() {
            "none".to_string()
        } else {
            let mut names = Vec::new();
            for tag in proj.i18n.locales.keys() {
                let name = human_locale_name(tag);
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            names.join(", ")
        };
        i18n_children.push(
            label(format!(
                "Languages: {tags_summary}. Click the globe next to any text field to localize it."
            ))
            .caption()
            .tertiary()
            .wrap()
            .build(),
        );
        if let Some(open_i18n) = inspector.on_open_i18n_editor.clone() {
            let missing_count: usize = proj
                .i18n
                .audit_missing_translations()
                .map(|a| a.locales.values().map(|l| l.missing_keys.len()).sum())
                .unwrap_or(0);
            let btn_label = if missing_count > 0 {
                format!("Edit Translations\u{2026} ({missing_count} missing)")
            } else {
                "Edit Translations\u{2026}".to_string()
            };
            i18n_children.push(
                widgets::button(btn_label)
                    .key("inspector-edit-translations")
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .fill_width()
                    .on_click_event(move |_| {
                        open_i18n(None);
                        EventResult::Consume
                    }),
            );
        }
        let extractable = proj.count_extractable_strings();
        if extractable > 0 {
            let primary_tag = proj.i18n.primary_locale_tag();
            let toasts = inspector.toasts.clone();
            let extract_label = format!(
                "Extract {extractable} Untranslated {}",
                if extractable == 1 {
                    "String"
                } else {
                    "Strings"
                }
            );
            let extract_btn = widgets::button(extract_label)
                .key("inspector-extract-all-i18n")
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .fill_width()
                .on_click_event(clone!([doc, toasts, primary_tag], move |_| {
                    doc.update_project(clone!([toasts, primary_tag], move |p| {
                        let extracted = p.extract_all_localizable_strings();
                        if extracted > 0 {
                            toasts.success(format!(
                                "Extracted {extracted} {} into {primary_tag} translations",
                                if extracted == 1 { "string" } else { "strings" }
                            ));
                        }
                    }));
                    EventResult::Consume
                }));
            i18n_children.push(
                lumina_ui::Tooltip::new(format!(
                    "Move all static widget text across this project into {primary_tag} translations and link them"
                ))
                .trigger(extract_btn)
                .build()
                .fill_width(),
            );
        }
    }
    let i18n_group = vstack(i18n_children).gap(Space::Xs).build().fill_width();

    let transparent_window_toggle =
        widgets::checkbox(proj.transparent_window, "Transparent window")
            .build()
            .key("inspector-transparent-window")
            .on_click(clone!([doc], move || {
                doc.update_project(|proj| proj.transparent_window = !proj.transparent_window);
            }));
    let transparent_window_row = vstack(vec![
        transparent_window_toggle,
        label("Clears the window background for floating HUDs and translucent glass apps.")
            .caption()
            .tertiary()
            .wrap()
            .build(),
    ])
    .gap(Space::Px(2.0))
    .build()
    .fill_width();

    // Primary Window Chrome (unified titlebar, traffic-light inset, behind-window backdrop)
    let chrome = proj.window_chrome;
    let unified_sig = cache.synced_bool("__project_chrome_unified__", chrome.unified_titlebar);
    let unified_toggle = lumina_ui::overlay::Tooltip::new(
        "Extends app content into a transparent top titlebar area without the native title text",
    )
    .trigger(
        widgets::toggle(&unified_sig, "Unified Titlebar")
            .theme(theme)
            .on_change(clone!([doc], move |checked: bool| {
                doc.update_project(move |p| {
                    p.window_chrome.unified_titlebar = checked;
                    if !checked {
                        p.window_chrome.traffic_light_inset = None;
                    }
                });
            }))
            .build()
            .key("inspector-window-chrome-unified"),
    )
    .build();

    let mut chrome_children: Vec<View> = vec![
        label("Window Chrome")
            .caption()
            .weight(FontWeight::SemiBold)
            .build(),
        unified_toggle,
    ];

    if chrome.unified_titlebar {
        let [ix, iy] = chrome.effective_traffic_light_inset();
        let ix_num = cache.number("__project_chrome_inset_x__", ix);
        let iy_num = cache.number("__project_chrome_inset_y__", iy);
        let ix_col = vstack(vec![
            label("X").caption().build(),
            widgets::number_input(&ix_num)
                .range(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max)
                .step(1.0)
                .on_change(clone!([doc], move |val: f32| {
                    let clamped = val.clamp(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max);
                    doc.update_project(move |p| {
                        let [_, cur_y] = p.window_chrome.effective_traffic_light_inset();
                        p.window_chrome.traffic_light_inset = Some([clamped, cur_y]);
                    });
                }))
                .build()
                .key("inspector-window-chrome-inset-x")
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
                    let clamped = val.clamp(TRAFFIC_LIGHT_INSET.min, TRAFFIC_LIGHT_INSET.max);
                    doc.update_project(move |p| {
                        let [cur_x, _] = p.window_chrome.effective_traffic_light_inset();
                        p.window_chrome.traffic_light_inset = Some([cur_x, clamped]);
                    });
                }))
                .build()
                .key("inspector-window-chrome-inset-y")
                .fill_width(),
        ])
        .gap(Space::Px(2.0))
        .build()
        .flex_fill();
        chrome_children.push(
            vstack(vec![
                label("Traffic-Light Inset").caption().build(),
                hstack(vec![ix_col, iy_col])
                    .gap(Space::Sm)
                    .build()
                    .fill_width(),
                label("Sets window-control clearance from the top-left corner and previews it on the canvas.")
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

    let backdrop_state = cache.select_index("__project_chrome_backdrop__", chrome.backdrop.index());
    let backdrop_opts: Vec<SelectOption> = WindowBackdrop::ALL
        .iter()
        .copied()
        .map(|kind| {
            select_option(kind.label()).on_select(clone!([doc], move || {
                doc.update_project(move |p| {
                    p.window_chrome.backdrop = kind;
                });
            }))
        })
        .collect();
    chrome_children.push(
        vstack(vec![
            label("Window Backdrop").caption().build(),
            select_items_with_state(&backdrop_opts, &backdrop_state)
                .label("Window Backdrop")
                .theme(theme)
                .build()
                .key("inspector-window-chrome-backdrop")
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    );
    if !chrome.backdrop.is_none() {
        chrome_children.push(
            label("Window transparency is enabled automatically while a backdrop is active.")
                .caption()
                .tertiary()
                .wrap()
                .build(),
        );
    }
    let window_chrome_group = vstack(chrome_children).gap(Space::Xs).build().fill_width();

    let mut artboard_items = vec![
        size_class_row,
        dims_row,
        quick_presets_group,
        device_picker,
        save_custom_row,
        actions_row,
        bezel_toggle,
        project_dir_row,
        logical_edges_toggle,
        i18n_group,
        transparent_window_row,
        divider().build(),
        window_chrome_group,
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
                .build()
                .key("inspector-apply-size-all-screens")
                .fill_width()
                .on_click_event(clone!([doc], move |_| {
                    doc.update_project(move |proj| {
                        for s in &mut proj.screens {
                            s.width = target_w;
                            s.height = target_h;
                        }
                    });
                    EventResult::Consume
                })),
        );
    }

    // Start screen toggle (screen-level identity property; disabled for overlays, shells, and windows)
    let is_start = screen.is_start;
    let is_shell = screen.is_shell;
    let is_overlay = screen.is_overlay();
    let is_window = screen.is_window();
    let start_sig = cache.synced_bool("__screen_is_start__", is_start);
    let start_tip = if is_overlay {
        "Overlay screens cannot be the starting screen"
    } else if is_window {
        "Secondary window screens cannot be the starting screen"
    } else if is_shell {
        "Shared layout shells cannot be the starting screen"
    } else if is_start {
        "App launches directly into this screen"
    } else {
        "Set this screen as the app's starting screen"
    };
    let start_toggle = lumina_ui::overlay::Tooltip::new(start_tip)
        .trigger(
            widgets::toggle(&start_sig, "Start screen")
                .theme(theme)
                .disabled(is_overlay || is_window || is_shell)
                .on_change(clone!([doc, start_sig => sig], move |checked: bool| {
                    if checked && !is_start && !is_overlay && !is_window && !is_shell {
                        doc.update_project(move |proj| {
                            for (i, s) in proj.screens.iter_mut().enumerate() {
                                s.is_start = i == screen_idx;
                            }
                        });
                    } else if !checked && is_start {
                        // A project always needs a start screen; keep active until another screen is promoted.
                        sig.set(true);
                    }
                }))
                .build(),
        )
        .build();

    let mut identity_items = vec![title_row, name_field, start_toggle];

    // Shared layout shell controls (§1.1)
    if is_shell {
        let shell_sig = cache.synced_bool("__screen_is_shell__", true);
        identity_items.push(
            widgets::toggle(&shell_sig, "Shared layout shell")
                .theme(theme)
                .on_change(clone!([doc], move |checked: bool| {
                    if !checked {
                        doc.update_project(move |proj| {
                            proj.unset_shell_screen(screen_idx);
                        });
                    }
                }))
                .build(),
        );
        if !screen.has_route_outlet() {
            identity_items.push(
                label("Add a RouteOutlet widget so routed screens mount inside this shell.")
                    .caption()
                    .color(tc.warning)
                    .wrap()
                    .build(),
            );
            identity_items.push(
                widgets::button("Insert Route Outlet")
                    .icon(lumina_ui::WidgetIcons::builtin().plus)
                    .variant(widgets::ButtonVariant::Secondary)
                    .build()
                    .key("inspector-insert-route-outlet")
                    .fill_width()
                    .on_click_event(clone!([doc], move |_| {
                        doc.update_project(move |proj| {
                            if let Some(s) = proj.screens.get_mut(screen_idx) {
                                let outlet = crate::description::WidgetNode::new(
                                    crate::description::Widget::RouteOutlet,
                                )
                                .with_name("Route Content")
                                .with_style(
                                    crate::description::NodeStyle {
                                        width: Some(crate::description::Dimension::Percent(100.0)),
                                        flex_grow: Some(1.0),
                                        ..Default::default()
                                    },
                                );
                                s.root.children.push(outlet);
                            }
                        });
                        EventResult::Consume
                    })),
            );
        }
    } else if !is_overlay && !is_window {
        if let Some(shell_idx) = proj.shell_screen_index()
            && let Some(shell) = proj.screens.get(shell_idx)
        {
            let use_shell_sig = cache.synced_bool("__screen_use_shell__", screen.use_shell);
            let edit_shell_btn = widgets::button("Edit")
                .key("inspector-edit-shell-screen")
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .label(format!("Edit shell screen {}", shell.name))
                .on_click_event(clone!(
                    [inspector.active_screen => active_screen_sig, inspector.selection => sel_sig],
                    move |_| {
                        active_screen_sig.set(shell_idx);
                        sel_sig.set(std::collections::HashSet::new());
                        EventResult::Consume
                    }
                ));
            identity_items.push(
                hstack(vec![
                    widgets::toggle(&use_shell_sig, format!("Wrap in shell ({})", shell.name))
                        .theme(theme)
                        .on_change(clone!([doc], move |checked: bool| {
                            doc.update_project(move |proj| {
                                if let Some(s) = proj.screens.get_mut(screen_idx) {
                                    s.use_shell = checked;
                                }
                            });
                        }))
                        .build(),
                    spacer().into(),
                    edit_shell_btn,
                ])
                .gap(Space::Xs)
                .build()
                .fill_width(),
            );
        } else if proj.screens.len() >= 2 {
            let shell_sig = cache.synced_bool("__screen_is_shell__", false);
            identity_items.push(
                widgets::toggle(&shell_sig, "Use as shared layout shell")
                    .theme(theme)
                    .on_change(clone!([doc], move |checked: bool| {
                        if checked {
                            doc.update_project(move |proj| {
                                proj.set_shell_screen(screen_idx);
                            });
                        }
                    }))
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
    let breakpoints_items = build_breakpoints_section(doc, cache, proj);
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

    let identity = vstack(identity_items).gap(Space::Sm).build().fill_width();

    // Project-wide default screen transition + connection counts
    let def_tr_state = cache.select_index(
        "__project_default_transition__",
        proj.default_transition.index(),
    );
    let def_tr_options: Vec<SelectOption> = NavTransitionKind::ALL
        .iter()
        .copied()
        .map(|kind| {
            select_option(kind.label()).on_select(clone!([doc], move || {
                doc.update_project(move |p| {
                    p.default_transition = kind;
                });
            }))
        })
        .collect();
    let default_transition_field = vstack(vec![
        label("Default Transition").caption().build(),
        select_items_with_state(&def_tr_options, &def_tr_state)
            .label("Default Transition")
            .theme(theme)
            .build()
            .fill_width(),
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
        .caption()
        .build();

    let hint = label("Select a widget on the canvas or Layers panel to edit its properties.")
        .caption()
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

    let close_policy_state =
        cache.select_index("__project_close_policy__", proj.close_policy.index());
    let close_policy_options: Vec<SelectOption> = ProjectClosePolicy::ALL
        .iter()
        .copied()
        .map(|policy| {
            select_option(policy.label()).on_select(clone!([doc], move || {
                doc.update_project(move |p| {
                    p.close_policy = policy;
                });
            }))
        })
        .collect();
    let close_policy_row = lumina_ui::overlay::Tooltip::new(
        "Controls whether closing the main window quits the app or waits until all windows close",
    )
    .trigger(
        vstack(vec![
            label("Close Behavior").caption().build(),
            select_items_with_state(&close_policy_options, &close_policy_state)
                .label("Close Behavior")
                .theme(theme)
                .build()
                .key("inspector-project-close-policy")
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width(),
    )
    .build()
    .fill_width();

    let project_heading = label("PROJECT")
        .caption()
        .tertiary()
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
        close_policy_row,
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
    inspector: &InspectorState,
    doc: &DocRef,
    root: &WidgetNode,
    selected_ids: &HashSet<String>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let selection = &inspector.selection;
    let sec_wrap_in = &inspector.sec_wrap_in;
    let sec_bulk_actions = &inspector.sec_bulk_actions;
    let actions = &inspector.actions;
    let tc = theme.colors();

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
            } else if ty.ends_with('s') {
                format!("{n} {ty}")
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
        label(breakdown).caption().build(),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width();

    let ids_vec: Vec<String> = selected_ids.iter().cloned().collect();

    // Wrap buttons (VStack / HStack / Panel)
    let make_wrap_btn = |btn_label: &str, make_container: fn() -> Widget| {
        widgets::button(btn_label)
            .variant(widgets::ButtonVariant::Secondary)
            .build()
            .flex_fill()
            .on_click_event(clone!([doc, selection, ids_vec => ids], move |_| {
                let new_wrapper_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
                doc.update_active_root(clone!(
                    [ids => ids_for_edit, new_wrapper_id => cap],
                    move |root| {
                        let Some(first_id) = ids_for_edit.first() else {
                            return;
                        };
                        let Some((parent_children, first_idx)) =
                            root.find_parent_of_mut(first_id)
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
                    }
                ));
                if let Some(wid) = new_wrapper_id.borrow_mut().take() {
                    selection.set(HashSet::from([wid]));
                }
                EventResult::Consume
            }))
    };

    let wrap_row = hstack(vec![
        make_wrap_btn("VStack", || Widget::VStack { gap: Some(8.0) }),
        make_wrap_btn("HStack", || Widget::HStack { gap: Some(8.0) }),
        make_wrap_btn("Panel", || Widget::Panel { glass: None }),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width();

    // Bulk state actions: Hide/Show, Lock/Unlock, Clear Styles, Delete
    let target_hidden = !all_hidden;
    let hide_btn = widgets::button(if all_hidden { "Show All" } else { "Hide All" })
        .key("inspector-bulk-hide")
        .variant(widgets::ButtonVariant::Secondary)
        .build()
        .flex_fill()
        .on_click_event(clone!([doc, ids_vec => ids], move |_| {
            doc.update_active_root(clone!([ids], move |root| {
                for id in &ids {
                    if let Some(node) = root.find_node_mut(id) {
                        node.hidden = target_hidden;
                    }
                }
            }));
            EventResult::Consume
        }));

    let target_locked = !all_locked;
    let lock_btn = widgets::button(if all_locked { "Unlock All" } else { "Lock All" })
        .key("inspector-bulk-lock")
        .variant(widgets::ButtonVariant::Secondary)
        .build()
        .flex_fill()
        .on_click_event(clone!([doc, ids_vec => ids], move |_| {
            doc.update_active_root(clone!([ids], move |root| {
                for id in &ids {
                    if let Some(node) = root.find_node_mut(id) {
                        node.locked = target_locked;
                    }
                }
            }));
            EventResult::Consume
        }));

    let visibility_row = hstack(vec![hide_btn, lock_btn])
        .gap(Space::Xs)
        .build()
        .fill_width();

    let clear_styles_btn = widgets::button("Clear Style Overrides")
        .variant(widgets::ButtonVariant::Secondary)
        .disabled(!any_styled)
        .build()
        .fill_width()
        .on_click_event(clone!([doc, ids_vec => ids], move |_| {
            if !any_styled {
                return EventResult::Consume;
            }
            doc.update_active_root(clone!([ids], move |root| {
                for id in &ids {
                    if let Some(node) = root.find_node_mut(id) {
                        node.style = NodeStyle::default();
                    }
                }
            }));
            EventResult::Consume
        }));

    let undo_shortcut = actions
        .shortcut_display(crate::keybindings::EDIT_UNDO)
        .unwrap_or_else(|| crate::shortcuts::undo().display());
    let delete_btn = widgets::button("Delete Selected")
        .variant(widgets::ButtonVariant::Danger)
        .disabled(deletable_count == 0)
        .build()
        .fill_width()
        .on_click_event(clone!([doc, selection, undo_shortcut], move |_| {
            if deletable_count == 0 {
                return EventResult::Consume;
            }
            doc.update_active_root(clone!([ids_vec => ids], move |root| {
                for id in &ids {
                    if root.id.0 != *id {
                        root.remove_node(id);
                    }
                }
            }));
            selection.update(|s| s.clear());
            doc.toasts.info(format!(
                "Deleted {deletable_count} {} — press {undo_shortcut} to undo",
                if deletable_count == 1 {
                    "widget"
                } else {
                    "widgets"
                }
            ));
            EventResult::Consume
        }));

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

#[cfg(test)]
mod tests {
    use super::human_locale_name;

    #[test]
    fn human_locale_name_maps_common_tags_without_raw_codes() {
        assert_eq!(human_locale_name("en-US"), "English");
        assert_eq!(human_locale_name("de-DE"), "German");
        assert_eq!(human_locale_name("fr-FR"), "French");
        assert_eq!(human_locale_name("pt_BR"), "Portuguese");
        assert_eq!(human_locale_name("ja-JP"), "Japanese");
    }
}
