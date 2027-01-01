//! Cross-cutting widget node sections: repeaters, tooltips, accessibility, form validation, and node states.

use std::collections::HashSet;

use lumina::{
    AlignItems as LuminaAlignItems, Color, CursorStyle, EventResult, FontWeight, Key, KeyEvent,
    Role, Signal, Style, StyleOverride, View, clone,
};
use lumina_ui::layout::{hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, TextTier};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, SelectOption, button, select_items_with_state,
    select_option, text_input,
};
use lumina_ui::{Radius, Tooltip};

use crate::description::{
    RepeaterBinding, TooltipConfig, TooltipPlacement, ValidationRule, ValidationTrigger,
    ValidationType, Widget, WidgetNode,
};
use crate::validation::{NON_NEGATIVE, NUMBER, PREVIEW_COUNT};

use super::helpers::close_icon_btn;
use super::{InspectorState, NodeEditorCtx, section_disclosure};

// =============================================================================
// Repeater Editors
// =============================================================================

pub(super) fn build_repeater_editors(
    ctx: NodeEditorCtx<'_>,
    repeater: Option<&RepeaterBinding>,
) -> Vec<View> {
    let theme = ctx.theme;
    let tc = theme.colors();
    let mut items = Vec::new();

    let enabled = repeater.is_some();

    // Toggle: "Repeats over collection"
    items.push(
        widgets::checkbox(enabled, "Repeats over collection")
            .build()
            .on_click_event({
                let handle = ctx.handle();
                move |_| {
                    let new_val = !enabled;
                    handle.update_node(move |node| {
                        node.repeater = if new_val {
                            Some(RepeaterBinding::default())
                        } else {
                            None
                        };
                    });
                    EventResult::Consume
                }
            }),
    );

    // When enabled, show the binding fields
    if let Some(binding) = repeater {
        // Collection path
        let coll_state = ctx.text_state("__repeater_collection__", &binding.collection);
        items.push(
            vstack(vec![
                label("Collection").body().secondary().build(),
                text_input(&coll_state)
                    .label("Collection")
                    .placeholder("e.g. tasks")
                    .on_change({
                        let handle = ctx.handle();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            handle.update_node(move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.collection = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Item variable name
        let var_state = ctx.text_state("__repeater_item_var__", &binding.item_var);
        items.push(
            vstack(vec![
                label("Item Variable").body().secondary().build(),
                text_input(&var_state)
                    .label("Item Variable")
                    .placeholder("e.g. task")
                    .on_change({
                        let handle = ctx.handle();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            handle.update_node(move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.item_var = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Preview count
        let count_num = ctx.number_state("__repeater_sample_count__", binding.sample_count as f32);
        items.push(
            vstack(vec![
                label("Preview Count").body().secondary().build(),
                widgets::number_input(&count_num)
                    .label("Preview Count")
                    .range(1.0, PREVIEW_COUNT.max)
                    .step(1.0)
                    .on_change({
                        let handle = ctx.handle();
                        move |val: f32| {
                            let count = val as usize;
                            handle.update_node(move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_count = count;
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Key field (optional)
        let key_state = ctx.text_state("__repeater_key__", binding.key.as_deref().unwrap_or(""));
        items.push(
            vstack(vec![
                label("Key Field (optional)").body().secondary().build(),
                text_input(&key_state)
                    .label("Key Field")
                    .placeholder("e.g. id")
                    .on_change({
                        let handle = ctx.handle();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            handle.update_node(move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.key = if text.is_empty() {
                                        None
                                    } else {
                                        Some(text.clone())
                                    };
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Collapsible JSON Sample Data editor (§1.13)
        let sample_open =
            ctx.persistent_bool("__repeater_sample_open__", binding.sample_data.is_some());
        let initial_json = binding
            .sample_data
            .as_ref()
            .and_then(|d| serde_json::to_string_pretty(d).ok())
            .unwrap_or_default();
        let sample_state = ctx.draft_text_state("__repeater_sample_data__", &initial_json);
        let sample_err = ctx.error_signal("__repeater_sample_err__");

        let mut sample_body: Vec<View> = vec![
            widgets::text_area(&sample_state)
                .label("Sample Data JSON")
                .key(format!("repeater-sample-json-{}", ctx.node_id))
                .placeholder("[{\"id\": \"1\", \"name\": \"Item 1\"}]")
                .rows(8)
                .build(),
        ];
        if let Some(err_msg) = sample_err.get() {
            sample_body.push(label(&err_msg).caption().color(tc.error).build());
        }
        let mut btn_row = vec![
            button("Apply JSON")
                .variant(UiButtonVariant::Secondary)
                .theme(theme)
                .on_click(clone!(
                    [sample_state => state, sample_err => err_sig],
                    {
                        let handle = ctx.handle();
                        move || {
                            let raw = state.get_untracked();
                            let trimmed = raw.trim();
                            if trimmed.is_empty() {
                                err_sig.set(None);
                                handle.update_node(|node| {
                                    if let Some(r) = &mut node.repeater {
                                        r.sample_data = None;
                                    }
                                });
                                return;
                            }
                            match serde_json::from_str::<Vec<serde_json::Value>>(trimmed) {
                                Ok(arr) => {
                                    err_sig.set(None);
                                    handle.update_node(move |node| {
                                        if let Some(r) = &mut node.repeater {
                                            if arr.is_empty() {
                                                r.sample_data = None;
                                            } else {
                                                r.sample_count =
                                                    arr.len().clamp(1, PREVIEW_COUNT.max as usize);
                                                r.sample_data = Some(arr);
                                            }
                                        }
                                    });
                                }
                                Err(e) => {
                                    err_sig.set(Some(format!("Expected JSON array: {e}")));
                                }
                            }
                        }
                    }
                ))
                .build(),
        ];
        if binding.sample_data.is_some() {
            let handle = ctx.handle();
            btn_row.push(
                button("Clear")
                    .variant(UiButtonVariant::Ghost)
                    .theme(theme)
                    .on_click(clone!(
                        [sample_state => state, sample_err => err_sig],
                        move || {
                            state.set("");
                            err_sig.set(None);
                            handle.update_node(|node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_data = None;
                                }
                            });
                        }
                    ))
                    .build(),
            );
        }
        sample_body.push(hstack(btn_row).gap(Space::Xs).build());
        let sample_title = match binding.sample_data.as_ref().filter(|d| !d.is_empty()) {
            Some(items) => format!("Sample Data ({})", items.len()),
            None => "Sample Data (JSON)".to_string(),
        };
        items.push(section_disclosure(
            &sample_title,
            &sample_open,
            sample_body,
            theme,
        ));
    }

    items
}

// =============================================================================
// Tooltip Editors (§1.20)
// =============================================================================

pub(super) fn build_tooltip_editors(
    ctx: NodeEditorCtx<'_>,
    tooltip: Option<&TooltipConfig>,
    auto_shortcut: Option<String>,
    app_theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let theme = ctx.theme;
    let tc = theme.colors();
    let mut items = Vec::new();

    let current_text = tooltip.map(|t| t.text.as_str()).unwrap_or("");
    let current_shortcut = tooltip.and_then(|t| t.shortcut.as_deref()).unwrap_or("");
    let current_placement = tooltip.map(|t| t.placement).unwrap_or_default();

    // Tooltip text
    let handle = ctx.handle();
    let text_state = ctx.text_state("__tooltip_text__", current_text);
    items.push(
        vstack(vec![
            label("Message").body().secondary().build(),
            text_input(&text_state)
                .label("Tooltip message")
                .placeholder("Hover tooltip text\u{2026}")
                .on_change(clone!(
                    [handle, auto_shortcut => auto_sc],
                    move |new_text: &str| {
                        let text = new_text.to_string();
                        handle.update_node(clone!([auto_sc], move |node| {
                            if text.is_empty()
                                && node
                                    .tooltip
                                    .as_ref()
                                    .and_then(|t| t.shortcut.as_deref())
                                    .unwrap_or("")
                                    .is_empty()
                            {
                                node.tooltip = None;
                            } else {
                                let was_none = node.tooltip.is_none();
                                let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                                cfg.text = text;
                                if was_none && cfg.shortcut.is_none() {
                                    cfg.shortcut = auto_sc;
                                }
                            }
                        }));
                    }
                ))
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Shortcut hint
    let sc_state = ctx.text_state("__tooltip_shortcut__", current_shortcut);
    let mut sc_header_items = vec![
        label("Shortcut Hint").body().secondary().build(),
        spacer().into(),
    ];
    if current_shortcut.is_empty()
        && let Some(ref hint_sc) = auto_shortcut
    {
        sc_header_items.push(
            button(format!("Use {hint_sc}"))
                .variant(UiButtonVariant::Ghost)
                .on_click(clone!([handle, hint_sc => hint_clone], move || {
                    handle.update_node(clone!([hint_clone => sc], move |node| {
                        let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                        cfg.shortcut = Some(sc);
                    }));
                }))
                .build(),
        );
    }
    items.push(
        vstack(vec![
            hstack(sc_header_items)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center)),
            text_input(&sc_state)
                .label("Shortcut Hint")
                .placeholder(format!("e.g. {}", crate::shortcuts::save().display()))
                .on_change({
                    let handle = ctx.handle();
                    move |new_sc: &str| {
                        let sc = new_sc.trim().to_string();
                        handle.update_node(move |node| {
                            if sc.is_empty() {
                                if let Some(cfg) = &mut node.tooltip {
                                    cfg.shortcut = None;
                                    if cfg.text.is_empty() {
                                        node.tooltip = None;
                                    }
                                }
                            } else {
                                let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                                cfg.shortcut = Some(sc.clone());
                            }
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Placement picker
    let placement_idx = TooltipPlacement::ALL
        .iter()
        .position(|p| *p == current_placement)
        .unwrap_or(0);
    let placement_state = ctx.select_state("__tooltip_placement__", placement_idx);
    let placement_opts: Vec<SelectOption> = TooltipPlacement::ALL
        .iter()
        .map(|&placement| {
            let handle = ctx.handle();
            select_option(placement.label()).on_select(move || {
                handle.update_node(move |node| {
                    let cfg = node.tooltip.get_or_insert_with(TooltipConfig::default);
                    cfg.placement = placement;
                });
            })
        })
        .collect();
    items.push(
        vstack(vec![
            label("Placement").body().secondary().build(),
            select_items_with_state(&placement_opts, &placement_state)
                .label("Tooltip placement")
                .theme(theme)
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Inline themed preview & Clear action when configured
    if let Some(cfg) = tooltip.filter(|t| t.is_active()) {
        let preview_bubble = Tooltip::preview_view(&cfg.text, cfg.shortcut.as_deref(), app_theme);
        let preview_box = View::new()
            .key("inspector-tooltip-preview")
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Sm)
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Sm)
                    .row()
                    .align(lumina::AlignItems::Center)
                    .justify(lumina::JustifyContent::Center),
            )
            .child(preview_bubble);

        items.push(
            vstack(vec![
                hstack(vec![
                    label("Preview").caption().build(),
                    spacer().into(),
                    button("Clear")
                        .variant(UiButtonVariant::Ghost)
                        .on_click({
                            let handle = ctx.handle();
                            move || {
                                handle.update_node(|node| {
                                    node.tooltip = None;
                                });
                            }
                        })
                        .build(),
                ])
                .build()
                .fill_width(),
                preview_box,
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    items
}

// =============================================================================
// Accessibility Editors (Phase 4)
// =============================================================================

pub(super) fn build_accessibility_editors(
    ctx: NodeEditorCtx<'_>,
    node: &WidgetNode,
    shortcut_hint: Option<&str>,
    adjacent_label: Option<&str>,
) -> Vec<View> {
    use crate::a11y_audit::{synthesize_announcement, widget_is_natively_focusable};
    use crate::description::AccessibleRole;

    let theme = ctx.theme;

    let tc = theme.colors();
    let mut items = Vec::new();

    // Live Screen Reader Announcement preview
    let ann = synthesize_announcement(
        node,
        &node.widget,
        &node.style,
        shortcut_hint,
        None,
        adjacent_label,
    );
    let preview_border = if ann.missing_label || ann.missing_role {
        tc.warning.with_alpha(0.65)
    } else {
        tc.border
    };
    let preview_bg = if ann.missing_label || ann.missing_role {
        tc.warning.with_alpha(0.08)
    } else {
        tc.surface_elevated
    };
    items.push(
        View::new()
            .key("inspector-a11y-sr-preview")
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .padding(Space::Sm)
                    .gap(Space::Px(3.0))
                    .background(preview_bg)
                    .border(1.0, preview_border)
                    .corner_radius(Radius::Sm),
            )
            .children(vec![
                label(if ann.missing_label || ann.missing_role {
                    "Screen Reader Preview \u{00B7} Needs Attention"
                } else {
                    "Screen Reader Preview"
                })
                .caption()
                .color(if ann.missing_label || ann.missing_role {
                    tc.warning
                } else {
                    tc.text_secondary
                })
                .weight(FontWeight::SemiBold)
                .build(),
                label(format!("\"{}\"", ann.spoken))
                    .tier(TextTier::Caption)
                    .build(),
            ]),
    );

    // Accessible Label override
    let current_label = node.accessibility.label.as_deref().unwrap_or("");
    let label_state = ctx.text_state("__a11y_label__", current_label);
    items.push(
        vstack(vec![
            label("Accessible Label").body().secondary().build(),
            text_input(&label_state)
                .label("Accessible Label")
                .placeholder("Override screen reader name\u{2026}")
                .on_change({
                    let handle = ctx.handle();
                    move |new_text: &str| {
                        let trimmed = new_text.trim().to_string();
                        handle.update_node(move |n| {
                            n.accessibility.label =
                                (!trimmed.is_empty()).then_some(trimmed.clone());
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Semantic Role override
    let current_role_idx = node
        .accessibility
        .role
        .and_then(|r| AccessibleRole::ALL.iter().position(|cand| *cand == r))
        .map(|i| i + 1)
        .unwrap_or(0);
    let role_state = ctx.select_state("__a11y_role__", current_role_idx);
    let mut role_options = vec![select_option("Auto (from widget)").on_select({
        let handle = ctx.handle();
        move || {
            handle.update_node(|n| {
                n.accessibility.role = None;
            });
        }
    })];
    for role in AccessibleRole::ALL {
        let handle = ctx.handle();
        role_options.push(select_option(role.label()).on_select(move || {
            handle.update_node(move |n| {
                n.accessibility.role = Some(role);
            });
        }));
    }
    items.push(
        vstack(vec![
            label("Semantic Role").body().secondary().build(),
            select_items_with_state(&role_options, &role_state)
                .label("Semantic Role")
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Extended Description
    let current_desc = node.accessibility.description.as_deref().unwrap_or("");
    let desc_state = ctx.text_state("__a11y_desc__", current_desc);
    items.push(
        vstack(vec![
            label("Description").body().secondary().build(),
            text_input(&desc_state)
                .label("Accessibility Description")
                .placeholder("Extra context announced after role\u{2026}")
                .on_change({
                    let handle = ctx.handle();
                    move |new_text: &str| {
                        let trimmed = new_text.trim().to_string();
                        handle.update_node(move |n| {
                            n.accessibility.description =
                                (!trimmed.is_empty()).then_some(trimmed.clone());
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Decorative / Hide from Screen Readers
    let hidden_sig = Signal::new(node.accessibility.hidden);
    let handle_hidden = ctx.handle();
    items.push(
        widgets::toggle(&hidden_sig, "Hide from Screen Readers")
            .theme(theme)
            .on_change(clone!([hidden_sig => sig], move |checked: bool| {
                sig.set(checked);
                handle_hidden.update_node(move |n| {
                    n.accessibility.hidden = checked;
                });
            }))
            .build(),
    );

    // Keyboard Focusable toggle (for non-natively-focusable widgets like clickable Panels)
    if !widget_is_natively_focusable(&node.widget) {
        let focus_sig = Signal::new(node.accessibility.focusable);
        let handle_focus = ctx.handle();
        items.push(
            widgets::toggle(&focus_sig, "Keyboard Focusable")
                .theme(theme)
                .on_change(clone!([focus_sig => sig], move |checked: bool| {
                    sig.set(checked);
                    handle_focus.update_node(move |n| {
                        n.accessibility.focusable = checked;
                    });
                }))
                .build(),
        );
    }

    items
}

// =============================================================================
// Validation Editors (§1.21)
// =============================================================================

pub(super) fn build_validation_editors(
    ctx: NodeEditorCtx<'_>,
    widget: &Widget,
    rules: &[ValidationRule],
    trigger: ValidationTrigger,
    error_preview_nodes: &Signal<HashSet<String>>,
) -> Vec<View> {
    let theme = ctx.theme;
    let tc = theme.colors();
    let mut items = Vec::new();

    // Design-time error state preview toggle on canvas
    if !rules.is_empty() {
        let preview_on = error_preview_nodes.get().contains(ctx.node_id);
        let id = ctx.node_id.to_string();
        items.push(
            widgets::checkbox(preview_on, "Preview error state")
                .build()
                .key("inspector-validation-error-preview")
                .on_click_event(clone!([error_preview_nodes => sig], move |_| {
                    sig.update(|set| {
                        if !set.remove(&id) {
                            set.insert(id.clone());
                        }
                    });
                    EventResult::Consume
                })),
        );
    }

    // Individual rule cards
    for (idx, rule) in rules.iter().enumerate() {
        let mut card_items: Vec<View> = Vec::new();

        // Header row: rule type picker + remove button
        let type_idx = rule.rule.picker_index();
        let type_state = ctx.select_state(&format!("__val_type_{idx}__"), type_idx);
        let type_opts: Vec<SelectOption> = ValidationType::PICKER_LABELS
            .iter()
            .enumerate()
            .map(|(opt_idx, &opt_label)| {
                let handle = ctx.handle();
                select_option(opt_label).on_select(move || {
                    handle.update_node(move |node| {
                        if let Some(existing) = node.validation.get_mut(idx) {
                            let prev_default = existing.rule.default_message();
                            let new_type = ValidationType::from_picker_index(opt_idx);
                            let next_default = new_type.default_message();
                            if existing.message.is_empty() || existing.message == prev_default {
                                existing.message = next_default;
                            }
                            existing.rule = new_type;
                        }
                    });
                })
            })
            .collect();

        let type_select = select_items_with_state(&type_opts, &type_state)
            .label(format!("Validation rule {}", idx + 1))
            .theme(theme)
            .build()
            .flex_fill();

        let handle_rm = ctx.handle();
        let target_id_base = ctx.node_id.to_string();
        let remove_btn = close_icon_btn("Remove rule", theme)
            .on_click(clone!([error_preview_nodes => preview_sig], move || {
                handle_rm.update_node(clone!(
                    [preview_sig, target_id_base => target_id],
                    move |node| {
                        if idx < node.validation.len() {
                            node.validation.remove(idx);
                        }
                        if node.validation.is_empty() {
                            preview_sig.update(|set| {
                                set.remove(&target_id);
                            });
                        }
                    }
                ));
            }))
            .label("Remove validation rule");

        card_items.push(
            hstack(vec![type_select, remove_btn])
                .gap(Space::Xs)
                .build()
                .fill_width(),
        );

        // Rule-specific parameter editor
        match &rule.rule {
            ValidationType::MinLength { min } => {
                let min_num = ctx.number_state(&format!("__val_min_len_{idx}__"), *min as f32);
                card_items.push(
                    hstack(vec![
                        label("Min chars").caption().build(),
                        spacer().into(),
                        widgets::number_input(&min_num)
                            .label("Min chars")
                            .range(NON_NEGATIVE.min, NON_NEGATIVE.max)
                            .step(1.0)
                            .width(88.0)
                            .on_change({
                                let handle = ctx.handle();
                                move |val: f32| {
                                    let min_val = val.max(0.0).round() as usize;
                                    handle.update_node(move |node| {
                                        if let Some(r) = node.validation.get_mut(idx) {
                                            let prev_def = r.rule.default_message();
                                            r.rule = ValidationType::MinLength { min: min_val };
                                            if r.message == prev_def {
                                                r.message = r.rule.default_message();
                                            }
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
                );
            }
            ValidationType::MaxLength { max } => {
                let max_num = ctx.number_state(&format!("__val_max_len_{idx}__"), *max as f32);
                card_items.push(
                    hstack(vec![
                        label("Max chars").caption().build(),
                        spacer().into(),
                        widgets::number_input(&max_num)
                            .label("Max chars")
                            .range(1.0, NON_NEGATIVE.max)
                            .step(1.0)
                            .width(88.0)
                            .on_change({
                                let handle = ctx.handle();
                                move |val: f32| {
                                    let max_val = val.max(1.0).round() as usize;
                                    handle.update_node(move |node| {
                                        if let Some(r) = node.validation.get_mut(idx) {
                                            let prev_def = r.rule.default_message();
                                            r.rule = ValidationType::MaxLength { max: max_val };
                                            if r.message == prev_def {
                                                r.message = r.rule.default_message();
                                            }
                                        }
                                    });
                                }
                            })
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
                );
            }
            ValidationType::Pattern { pattern } => {
                let pat_state = ctx.text_state(&format!("__val_pattern_{idx}__"), pattern);
                let mut pat_input = text_input(&pat_state)
                    .label("Regex Pattern")
                    .placeholder(r"^\S+@\S+\.\S+$")
                    .on_change({
                        let handle = ctx.handle();
                        move |new_pat: &str| {
                            let pat = new_pat.to_string();
                            handle.update_node(move |node| {
                                if let Some(r) = node.validation.get_mut(idx) {
                                    r.rule = ValidationType::Pattern {
                                        pattern: pat.clone(),
                                    };
                                }
                            });
                        }
                    });
                if !pattern.is_empty() && !lumina_ui::is_valid_regex(pattern) {
                    pat_input = pat_input.validation(lumina_ui::ValidationResult::Error(
                        "Invalid regular expression".into(),
                    ));
                }
                card_items.push(
                    vstack(vec![
                        label("Regex Pattern").caption().build(),
                        pat_input.build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                );
            }
            ValidationType::Range { min, max } => {
                let min_num = ctx.number_state(&format!("__val_range_min_{idx}__"), *min as f32);
                let max_num = ctx.number_state(&format!("__val_range_max_{idx}__"), *max as f32);
                let min_col = vstack(vec![
                    label("Min").caption().build(),
                    widgets::number_input(&min_num)
                        .label("Range minimum")
                        .range(NUMBER.min, NUMBER.max)
                        .step(1.0)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                let lo = f64::from(val);
                                handle.update_node(move |node| {
                                    if let Some(r) = node.validation.get_mut(idx)
                                        && let ValidationType::Range { min, max } = &mut r.rule
                                    {
                                        let prev_def = ValidationType::Range {
                                            min: *min,
                                            max: *max,
                                        }
                                        .default_message();
                                        *min = lo;
                                        if *max < *min {
                                            *max = *min;
                                        }
                                        if r.message == prev_def {
                                            r.message = r.rule.default_message();
                                        }
                                    }
                                });
                            }
                        })
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();

                let max_col = vstack(vec![
                    label("Max").caption().build(),
                    widgets::number_input(&max_num)
                        .label("Range maximum")
                        .range(NUMBER.min, NUMBER.max)
                        .step(1.0)
                        .on_change({
                            let handle = ctx.handle();
                            move |val: f32| {
                                let hi = f64::from(val);
                                handle.update_node(move |node| {
                                    if let Some(r) = node.validation.get_mut(idx)
                                        && let ValidationType::Range { min, max } = &mut r.rule
                                    {
                                        let prev_def = ValidationType::Range {
                                            min: *min,
                                            max: *max,
                                        }
                                        .default_message();
                                        *max = hi;
                                        if *min > *max {
                                            *min = *max;
                                        }
                                        if r.message == prev_def {
                                            r.message = r.rule.default_message();
                                        }
                                    }
                                });
                            }
                        })
                        .build()
                        .fill_width(),
                ])
                .gap(Space::Xs)
                .build()
                .flex_fill();

                card_items.push(
                    hstack(vec![min_col, max_col])
                        .gap(Space::Sm)
                        .build()
                        .fill_width(),
                );
            }
            ValidationType::Required | ValidationType::Email | ValidationType::Url => {}
        }

        // Error message field
        let msg_state = ctx.text_state(&format!("__val_msg_{idx}__"), &rule.message);
        card_items.push(
            vstack(vec![
                label("Error Message").caption().build(),
                text_input(&msg_state)
                    .label("Error Message")
                    .placeholder(rule.rule.default_message())
                    .on_change({
                        let handle = ctx.handle();
                        move |new_msg: &str| {
                            let msg = new_msg.to_string();
                            handle.update_node(move |node| {
                                if let Some(r) = node.validation.get_mut(idx) {
                                    r.message = msg.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        items.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Sm)
                        .padding(Space::Sm)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm),
                )
                .children(card_items),
        );
    }

    // Add Rule button
    let is_number_input = matches!(widget, Widget::NumberInput { .. });
    items.push(
        button("Add Rule")
            .icon(lumina_ui::WidgetIcons::builtin().plus)
            .variant(UiButtonVariant::Secondary)
            .build()
            .fill_width()
            .on_click({
                let handle = ctx.handle();
                move || {
                    handle.update_node(move |node| {
                        let has_required = node
                            .validation
                            .iter()
                            .any(|r| matches!(r.rule, ValidationType::Required));
                        let next_type = if !has_required {
                            ValidationType::Required
                        } else if is_number_input {
                            ValidationType::Range {
                                min: 0.0,
                                max: 100.0,
                            }
                        } else {
                            ValidationType::MinLength { min: 3 }
                        };
                        node.validation
                            .push(ValidationRule::with_default_message(next_type));
                    });
                }
            }),
    );

    // Trigger picker (shown once at least one rule exists)
    if !rules.is_empty() {
        let trig_idx = ValidationTrigger::ALL
            .iter()
            .position(|t| *t == trigger)
            .unwrap_or(1);
        let trig_state = ctx.select_state("__val_trigger__", trig_idx);
        let trig_opts: Vec<SelectOption> = ValidationTrigger::ALL
            .iter()
            .map(|&t| {
                let handle = ctx.handle();
                select_option(t.label()).on_select(move || {
                    handle.update_node(move |node| {
                        node.validation_trigger = t;
                    });
                })
            })
            .collect();
        items.push(
            vstack(vec![
                label("Validate Trigger").body().secondary().build(),
                select_items_with_state(&trig_opts, &trig_state)
                    .label("Validate Trigger")
                    .theme(theme)
                    .build()
                    .fill_width(),
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    items
}

// =============================================================================
// Node States Editors (§1.16)
// =============================================================================

pub(super) fn build_states_editors(
    inspector: &InspectorState,
    owner: &WidgetNode,
    active_state: Option<&str>,
    discourage_nesting: bool,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let tc = theme.colors();
    let owner_id = owner.id.0.clone();
    let mut items: Vec<View> = Vec::new();

    if discourage_nesting {
        items.push(
            label("Already inside a state variant \u{2014} avoid nesting states deeper than one level.").caption()
                .color(tc.warning)
                .build(),
        );
    }

    // Default state row (always first, cannot be renamed or removed).
    let (state_active_bg, state_active_fg) =
        crate::theme::accent_pill(tc.primary, tc.surface, 0.14);
    let (state_active_hover_bg, _) = crate::theme::accent_pill(tc.primary, tc.surface, 0.18);
    let state_active_border = state_active_fg.with_alpha(0.55);
    {
        let is_active = active_state.is_none();
        let row_bg = if is_active {
            state_active_bg
        } else {
            Color::TRANSPARENT
        };
        let row_border = if is_active {
            state_active_border
        } else {
            tc.border.with_alpha(0.5)
        };
        let dot_color = if is_active {
            state_active_fg
        } else {
            tc.text_tertiary
        };
        items.push(
            View::new()
                .key("inspector-state-row-default")
                .role(Role::Tab)
                .label("Default state")
                .style(
                    Style::new()
                        .row()
                        .width_percent(100.0)
                        .min_height(28.0)
                        .align(LuminaAlignItems::Center)
                        .gap(Space::Sm)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(row_bg)
                        .border(1.0, row_border)
                        .corner_radius(Radius::Md)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    state_active_hover_bg
                } else {
                    tc.hover_overlay
                }))
                .children(vec![
                    View::new().style(
                        Style::new()
                            .size(7.0, 7.0)
                            .corner_radius(Radius::Full)
                            .background(dot_color)
                            .flex_shrink(0.0),
                    ),
                    label("Default")
                        .body()
                        .color(if is_active { state_active_fg } else { tc.text })
                        .weight(if is_active {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .build(),
                    spacer().into(),
                    label("base").caption().build(),
                ])
                .on_click(clone!([inspector => insp, owner_id => oid], move || {
                    insp.select_node_state(&oid, None)
                })),
        );
    }

    // Named state rows.
    let renaming = inspector.renaming_state.get();
    for state_name in owner.states.keys() {
        let is_active = active_state == Some(state_name.as_str());
        let is_renaming = renaming
            .as_ref()
            .is_some_and(|(oid, old)| oid == &owner_id && old == state_name);

        if is_renaming {
            let rename_err = inspector.rename_state_error.get();

            let mut form: Vec<View> = vec![
                View::new()
                    .style(Style::new().width_percent(100.0))
                    .focusable(false)
                    .child(
                        text_input(&inspector.rename_state_buf)
                            .label("Rename state")
                            .key("inspector-rename-state-input")
                            .placeholder("state_name")
                            .request_focus()
                            .on_submit(clone!(
                                [inspector => insp, owner_id => oid, state_name => old],
                                move |text: &str| {
                                    match insp.rename_node_state(&oid, &old, text) {
                                        Ok(()) => {
                                            insp.renaming_state.set(None);
                                            insp.rename_state_error.set(None);
                                        }
                                        Err(err) => insp.rename_state_error.set(Some(err)),
                                    }
                                }
                            ))
                            .theme(theme)
                            .build()
                            .fill_width(),
                    )
                    .on_key_down(clone!([inspector => insp], move |e: &KeyEvent| match e {
                        KeyEvent::Down {
                            key: Key::Escape, ..
                        } => {
                            insp.renaming_state.set(None);
                            insp.rename_state_error.set(None);
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    })),
            ];
            if let Some(err) = rename_err {
                form.push(label(&err).caption().color(tc.error).build());
            }
            form.push(
                hstack(vec![
                    button("Save")
                        .variant(UiButtonVariant::Primary)
                        .theme(theme)
                        .on_click(clone!(
                            [inspector => insp, owner_id => oid, state_name => old],
                            move || {
                                let next = insp.rename_state_buf.get();
                                match insp.rename_node_state(&oid, &old, &next) {
                                    Ok(()) => {
                                        insp.renaming_state.set(None);
                                        insp.rename_state_error.set(None);
                                    }
                                    Err(err) => insp.rename_state_error.set(Some(err)),
                                }
                            }
                        ))
                        .build(),
                    button("Cancel")
                        .variant(UiButtonVariant::Ghost)
                        .theme(theme)
                        .on_click(clone!([inspector => insp], move || {
                            insp.renaming_state.set(None);
                            insp.rename_state_error.set(None);
                        }))
                        .build(),
                ])
                .gap(Space::Xs)
                .build(),
            );
            items.push(vstack(form).gap(Space::Xs).build().with_style(|s| {
                s.width_percent(100.0)
                    .padding(Space::Sm)
                    .background(tc.surface_elevated)
                    .border(1.0, state_active_border)
                    .corner_radius(Radius::Md)
            }));
            continue;
        }

        let row_bg = if is_active {
            state_active_bg
        } else {
            Color::TRANSPARENT
        };
        let row_border = if is_active {
            state_active_border
        } else {
            tc.border.with_alpha(0.5)
        };
        let dot_color = if is_active {
            state_active_fg
        } else {
            tc.text_tertiary
        };
        let is_modified = owner.is_state_modified(state_name);

        let select_hit = View::new()
            .key(format!("inspector-state-row-{state_name}"))
            .role(Role::Tab)
            .label(format!("State {state_name}"))
            .style(
                Style::new()
                    .row()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(22.0)
                    .align(LuminaAlignItems::Center)
                    .gap(Space::Sm)
                    .cursor(CursorStyle::Pointer),
            )
            .children(vec![
                View::new().style(
                    Style::new()
                        .size(7.0, 7.0)
                        .corner_radius(Radius::Full)
                        .background(dot_color)
                        .flex_shrink(0.0),
                ),
                label(state_name)
                    .body()
                    .color(if is_active { state_active_fg } else { tc.text })
                    .weight(if is_active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .build(),
            ])
            .on_click(clone!(
                [inspector => insp, owner_id => oid, state_name => sname],
                move || insp.select_node_state(&oid, Some(&sname))
            ));

        let rename_btn = button("Rename")
            .variant(UiButtonVariant::Ghost)
            .theme(theme)
            .build()
            .key(format!("inspector-state-rename-{state_name}"))
            .on_click(clone!(
                [inspector => insp, owner_id => oid, state_name => sname],
                move || {
                    insp.adding_state.set(false);
                    insp.rename_state_buf.set(&sname);
                    insp.rename_state_error.set(None);
                    insp.renaming_state.set(Some((oid.clone(), sname.clone())));
                }
            ));

        let remove_btn = close_icon_btn(format!("Remove state {state_name}"), theme)
            .key(format!("inspector-state-remove-{state_name}"))
            .on_click(clone!(
                [inspector => insp, owner_id => oid, state_name => sname],
                move || {
                    if is_modified {
                        insp.pending_delete_state
                            .set(Some((oid.clone(), sname.clone())));
                        insp.delete_state_modal_visible.set(true);
                    } else {
                        insp.remove_node_state(&oid, &sname);
                    }
                }
            ));

        items.push(
            View::new()
                .style(
                    Style::new()
                        .row()
                        .width_percent(100.0)
                        .min_height(28.0)
                        .align(LuminaAlignItems::Center)
                        .gap(Space::Xs)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(row_bg)
                        .border(1.0, row_border)
                        .corner_radius(Radius::Md),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    state_active_hover_bg
                } else {
                    tc.hover_overlay
                }))
                .children(vec![select_hit, rename_btn, remove_btn]),
        );
    }

    // Add State inline form or button.
    if inspector.adding_state.get() {
        let err = inspector.new_state_error.get();

        let mut form: Vec<View> = vec![
            View::new()
                .style(Style::new().width_percent(100.0))
                .focusable(false)
                .child(
                    text_input(&inspector.new_state_name)
                        .label("New state name")
                        .key("inspector-new-state-input")
                        .placeholder("e.g. loading, error, empty")
                        .request_focus()
                        .on_submit(clone!(
                            [inspector => insp, owner_id => oid],
                            move |text: &str| {
                                match insp.add_node_state(&oid, text) {
                                    Ok(()) => {
                                        insp.adding_state.set(false);
                                        insp.new_state_error.set(None);
                                        insp.new_state_name.set("");
                                    }
                                    Err(msg) => insp.new_state_error.set(Some(msg)),
                                }
                            }
                        ))
                        .theme(theme)
                        .build()
                        .fill_width(),
                )
                .on_key_down(clone!([inspector => insp], move |e: &KeyEvent| match e {
                    KeyEvent::Down {
                        key: Key::Escape, ..
                    } => {
                        insp.adding_state.set(false);
                        insp.new_state_error.set(None);
                        EventResult::Consume
                    }
                    _ => EventResult::Propagate,
                })),
        ];
        if let Some(msg) = err {
            form.push(label(&msg).caption().color(tc.error).build());
        } else {
            form.push(
                label(
                    "Use letters, numbers, and underscores (starts with a letter or underscore).",
                )
                .caption()
                .build(),
            );
        }
        form.push(
            hstack(vec![
                button("Add")
                    .variant(UiButtonVariant::Primary)
                    .theme(theme)
                    .build()
                    .key("inspector-confirm-add-state-btn")
                    .on_click(clone!([inspector => insp, owner_id => oid], move || {
                        let text = insp.new_state_name.get();
                        match insp.add_node_state(&oid, &text) {
                            Ok(()) => {
                                insp.adding_state.set(false);
                                insp.new_state_error.set(None);
                                insp.new_state_name.set("");
                            }
                            Err(msg) => insp.new_state_error.set(Some(msg)),
                        }
                    })),
                button("Cancel")
                    .variant(UiButtonVariant::Ghost)
                    .theme(theme)
                    .on_click(clone!([inspector => insp], move || {
                        insp.adding_state.set(false);
                        insp.new_state_error.set(None);
                    }))
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );
        items.push(vstack(form).gap(Space::Xs).build().with_style(|s| {
            s.width_percent(100.0)
                .padding(Space::Sm)
                .background(tc.surface_elevated)
                .border(1.0, tc.border)
                .corner_radius(Radius::Md)
        }));
    } else {
        items.push(
            button("Add State")
                .icon(lumina_ui::WidgetIcons::builtin().plus)
                .variant(UiButtonVariant::Secondary)
                .theme(theme)
                .build()
                .key("inspector-add-state-btn")
                .fill_width()
                .on_click(clone!([inspector => insp], move || {
                    insp.renaming_state.set(None);
                    insp.new_state_name.set("");
                    insp.new_state_error.set(None);
                    insp.adding_state.set(true);
                })),
        );
    }

    items
}
