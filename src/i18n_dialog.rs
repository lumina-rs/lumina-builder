//! Localization & Fluent Strings (`.ftl`) editor modal.
//!
//! Lets designers add/remove BCP-47 locales, edit `.ftl` resources live with
//! syntax highlighting and inline parse diagnostics via `lumina_ui::widgets::code_editor`,
//! audit missing keys against the primary locale via `lumina_ui::i18n::audit_catalog`,
//! and one-click seed missing translations from the source locale.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, Overflow, Role, Signal, SpanStyle,
    Style, StyleOverride, StyledSpan, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::i18n::LocaleTag;
use lumina_ui::layout::{Divider, columns, divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, CodeEditorState, ControlSize, ResolvedSyntaxPalette,
    ScrollController, TextFieldState, ToastHost, alert, button, code_editor, dialog_shell,
    fn_highlighter, icon_button, scroll_view, text_input, with_control_size,
};

use crate::description::{Project, ProjectI18n};
use crate::undo::UndoStack;

const PRESET_LOCALES: &[(&str, &str)] = &[
    ("en-US", "English"),
    ("de-DE", "German"),
    ("fr-FR", "French"),
    ("ja-JP", "Japanese"),
    ("ar-SA", "Arabic"),
    ("he-IL", "Hebrew"),
];

fn locale_display_name(tag: &str) -> Option<&'static str> {
    if let Some(&(_, name)) = PRESET_LOCALES
        .iter()
        .find(|&&(code, _)| code.eq_ignore_ascii_case(tag))
    {
        return Some(name);
    }
    let lang = tag.split(['-', '_']).next().unwrap_or("");
    match lang.to_ascii_lowercase().as_str() {
        "en" => Some("English"),
        "de" => Some("German"),
        "fr" => Some("French"),
        "es" => Some("Spanish"),
        "it" => Some("Italian"),
        "pt" => Some("Portuguese"),
        "ja" => Some("Japanese"),
        "ko" => Some("Korean"),
        "zh" => Some("Chinese"),
        "ar" => Some("Arabic"),
        "he" => Some("Hebrew"),
        "fa" => Some("Persian"),
        "hi" => Some("Hindi"),
        "th" => Some("Thai"),
        "nl" => Some("Dutch"),
        "sv" => Some("Swedish"),
        "pl" => Some("Polish"),
        "tr" => Some("Turkish"),
        "ru" => Some("Russian"),
        "uk" => Some("Ukrainian"),
        _ => None,
    }
}

/// Reactive state for the Locales & Strings (`.ftl`) editor modal.
#[derive(Clone)]
pub struct I18nDialogState {
    pub visible: Signal<bool>,
    pub selected_locale: Signal<String>,
    pub new_locale_input: TextFieldState,
    editors: Rc<RefCell<BTreeMap<String, CodeEditorState>>>,
    synced_text: Rc<RefCell<BTreeMap<String, String>>>,
    locale_scroll: ScrollController,
}

impl I18nDialogState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            selected_locale: Signal::new("en-US".to_string()),
            new_locale_input: TextFieldState::new(""),
            editors: Rc::new(RefCell::new(BTreeMap::new())),
            synced_text: Rc::new(RefCell::new(BTreeMap::new())),
            locale_scroll: ScrollController::new(0.0, 0.0).key_prefix("i18n-locale-list"),
        }
    }

    /// Opens the modal, selecting `locale` if provided (otherwise the project's
    /// primary locale).
    pub fn open_for(&self, project: &Project, locale: Option<&str>) {
        let target = locale
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| project.i18n.primary_locale_tag());
        self.selected_locale.set(target);
        self.new_locale_input.set("");
        self.visible.set(true);
    }

    fn editor_for(&self, locale: &str, content: &str) -> CodeEditorState {
        let mut editors = self.editors.borrow_mut();
        let mut synced = self.synced_text.borrow_mut();
        let editor = editors
            .entry(locale.to_string())
            .or_insert_with(|| {
                let ed = CodeEditorState::new(content);
                ed.set_highlighter(fn_highlighter(highlight_ftl_line));
                ed
            })
            .clone();
        let needs_sync = synced.get(locale).map(String::as_str) != Some(content);
        if needs_sync {
            if editor.snapshot().to_string() != content {
                editor.set_text(content);
            }
            synced.insert(locale.to_string(), content.to_string());
        }
        editor
    }

    fn record_local_edit(&self, locale: &str, content: &str) {
        self.synced_text
            .borrow_mut()
            .insert(locale.to_string(), content.to_string());
    }
}

impl Default for I18nDialogState {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds the Locales & Strings (`.ftl`) editor modal.
pub fn build_i18n_dialog(
    state: &I18nDialogState,
    project: &Signal<Project>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
) -> View {
    crate::editor_ui::builder_modal(&state.visible, "i18n-editor-modal")
        .content(clone!([state, project, undo, toasts], move || {
            with_control_size(ControlSize::Small, || {
                build_dialog_content(&state, &project, &undo, &toasts)
            })
        }))
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

fn mutate_project(
    project: &Signal<Project>,
    undo: &Rc<RefCell<UndoStack>>,
    f: impl FnOnce(&mut Project),
) {
    let before = project.get_untracked();
    let mut next = before.clone();
    f(&mut next);
    if next != before {
        undo.borrow_mut().push(before);
        project.set(next);
    }
}

fn build_dialog_content(
    state: &I18nDialogState,
    project: &Signal<Project>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let proj = project.get();

    let primary_tag = proj.i18n.primary_locale_tag();
    let audit = proj.i18n.audit_missing_translations();
    let parse_errors: BTreeMap<String, Vec<String>> =
        proj.i18n.validate_locales().into_iter().collect();

    let total_missing: usize = audit
        .as_ref()
        .map(|a| a.locales.values().map(|l| l.missing_keys.len()).sum())
        .unwrap_or(0);
    let total_errors = parse_errors.len();

    let mut active_tag = state.selected_locale.get();
    if !proj.i18n.locales.contains_key(&active_tag)
        && let Some(first) = proj.i18n.locales.keys().next()
    {
        active_tag = first.clone();
    }

    // ── Header trailing ─────────────────────────────────────────────────
    let (status_text, status_color) = if total_errors > 0 {
        (
            format!(
                "{total_errors} syntax {}",
                if total_errors == 1 { "error" } else { "errors" }
            ),
            tc.error,
        )
    } else if total_missing > 0 {
        (
            format!(
                "{total_missing} missing {}",
                if total_missing == 1 { "key" } else { "keys" }
            ),
            tc.warning,
        )
    } else {
        ("All locales in sync".to_string(), tc.success)
    };
    let (pill_bg, pill_fg) = crate::theme::accent_pill(status_color, tc.surface, 0.16);
    let status_pill = View::new()
        .style(
            Style::new()
                .padding_vh(Space::Px(2.0), Space::Px(8.0))
                .corner_radius(Radius::Full)
                .background(pill_bg),
        )
        .child(
            label(status_text)
                .caption()
                .color(pill_fg)
                .weight(FontWeight::SemiBold)
                .build(),
        );

    let header_trailing = hstack(vec![
        status_pill,
        icon_button(
            lumina_ui::WidgetIcons::builtin().close,
            "Close translations editor",
        )
        .size(12.0)
        .color(tc.text_secondary)
        .on_click(clone!([state.visible => vis], move || vis.set(false)))
        .build()
        .key("i18n-modal-close-x"),
    ])
    .align(AlignItems::Center)
    .gap(Space::Sm)
    .build();

    // ── Left sidebar: locale list + add controls ────────────────────────
    let focus = theme.focus_ring();
    let (sel_bg, sel_fg, sel_bar) = crate::theme::selected_row_colors(&*theme);

    // Pin the primary (source) locale at the top, followed by remaining locales alphabetically.
    let mut ordered_tags: Vec<&String> = proj.i18n.locales.keys().collect();
    ordered_tags.sort_by(|a, b| {
        let a_primary = **a == primary_tag;
        let b_primary = **b == primary_tag;
        b_primary.cmp(&a_primary).then_with(|| a.cmp(b))
    });

    let mut locale_rows: Vec<View> = Vec::with_capacity(ordered_tags.len());
    for tag in ordered_tags {
        let is_active = *tag == active_tag;
        let is_primary = *tag == primary_tag;
        let has_err = parse_errors.contains_key(tag);
        let missing_count = audit
            .as_ref()
            .and_then(|a| a.locales.get(tag))
            .map_or(0, |l| l.missing_keys.len());

        let mut row_items: Vec<View> = vec![
            label(tag)
                .body()
                .color(if is_active { sel_fg } else { tc.text })
                .weight(if is_active {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                })
                .build(),
        ];
        if is_primary {
            let (bg, fg) = crate::theme::accent_pill(tc.primary, tc.background, 0.16);
            row_items.push(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(5.0))
                            .corner_radius(Radius::Px(4.0))
                            .background(bg),
                    )
                    .child(
                        label("Source")
                            .caption()
                            .color(fg)
                            .weight(FontWeight::Medium)
                            .build(),
                    ),
            );
        } else if let Some(name) = locale_display_name(tag) {
            row_items.push(
                label(name)
                    .caption()
                    .color(if is_active {
                        sel_fg.with_alpha(0.75)
                    } else {
                        tc.text_tertiary
                    })
                    .truncate()
                    .build(),
            );
        }
        row_items.push(spacer().into());
        if has_err {
            let (bg, fg) = crate::theme::accent_pill(tc.error, tc.background, 0.20);
            row_items.push(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .corner_radius(Radius::Full)
                            .background(bg),
                    )
                    .child(
                        label("!")
                            .caption()
                            .color(fg)
                            .weight(FontWeight::Bold)
                            .build(),
                    ),
            );
        } else if missing_count > 0 {
            let (bg, fg) = crate::theme::accent_pill(tc.warning, tc.background, 0.20);
            row_items.push(
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(6.0))
                            .corner_radius(Radius::Full)
                            .background(bg),
                    )
                    .child(
                        label(format!("-{missing_count}"))
                            .caption()
                            .color(fg)
                            .weight(FontWeight::SemiBold)
                            .build(),
                    ),
            );
        } else if !is_primary {
            row_items.push(
                View::new().a11y_hidden(true).style(
                    Style::new()
                        .size(6.0, 6.0)
                        .corner_radius(Radius::Full)
                        .background(tc.success)
                        .flex_shrink(0.0),
                ),
            );
        }

        let row_bg = if is_active {
            sel_bg
        } else {
            Color::TRANSPARENT
        };
        let hover_bg = if is_active { sel_bg } else { tc.hover_overlay };
        let tag_click = tag.clone();
        let mut row_style = Style::new()
            .row()
            .align(AlignItems::Center)
            .gap(Space::Xs)
            .width_percent(100.0)
            .padding_vh(Space::Px(6.0), Space::Px(8.0))
            .corner_radius(Radius::Px(4.0))
            .background(row_bg)
            .cursor(CursorStyle::Pointer);
        if is_active {
            row_style = row_style.border_left(2.0, sel_bar);
        }
        locale_rows.push(
            View::new()
                .key(format!("i18n-locale-row-{tag}"))
                .role(Role::Tab)
                .label(format!("Select locale {tag}"))
                .focusable(true)
                .style(row_style)
                .hover_style(StyleOverride::new().background(hover_bg))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .children(row_items)
                .on_click_event(clone!([state.selected_locale => sel], move |_| {
                    sel.set(tag_click.clone());
                    EventResult::Consume
                })),
        );
    }

    let add_locale_action = clone!(
        [project, undo, toasts, state.selected_locale => sel, state.new_locale_input => inp],
        move |raw_tag: String| {
            let trimmed = raw_tag.trim().to_string();
            if trimmed.is_empty() {
                return;
            }
            if let Err(err) = LocaleTag::parse(&trimmed) {
                toasts.warning(format!("Invalid BCP-47 locale tag: {err}"));
                return;
            }
            let already = project.get_untracked().i18n.locales.contains_key(&trimmed);
            if already {
                sel.set(trimmed);
                inp.set("");
                return;
            }
            mutate_project(&project, &undo, |p| {
                p.i18n.fluent_enabled = true;
                p.i18n.locales.insert(trimmed.clone(), String::new());
                let seeded = p.i18n.seed_missing_keys_from_primary(&trimmed);
                if seeded == 0 {
                    let app_name = p.metadata.name.trim();
                    let title = if app_name.is_empty() { "My App" } else { app_name };
                    p.i18n.locales.insert(
                        trimmed.clone(),
                        format!("app-title = {title}\nwelcome = Welcome to {title}\n"),
                    );
                }
            });
            sel.set(trimmed);
            inp.set("");
        }
    );

    let add_row = hstack(vec![
        text_input(&state.new_locale_input)
            .key("i18n-add-locale-input")
            .placeholder("de-DE, ar-SA\u{2026}")
            .on_submit(clone!([add_locale_action => add], move |val: &str| {
                add(val.to_string());
            }))
            .build()
            .flex_fill(),
        button("+ Add")
            .key("i18n-add-locale-btn")
            .variant(ButtonVariant::Secondary)
            .build()
            .on_click_event(clone!(
                [add_locale_action => add, state.new_locale_input => inp],
                move |_| {
                    add(inp.get_untracked());
                    EventResult::Consume
                }
            )),
    ])
    .align(AlignItems::Center)
    .gap(Space::Xs)
    .build()
    .fill_width();

    let mut preset_chips: Vec<View> = Vec::new();
    for &(code, _name) in PRESET_LOCALES {
        if proj.i18n.locales.contains_key(code) {
            continue;
        }
        let code_owned = code.to_string();
        preset_chips.push(
            button(format!("+ {code}"))
                .key(format!("i18n-preset-{code}"))
                .variant(ButtonVariant::Ghost)
                .build()
                .with_style(move |s| {
                    s.flex_grow(1.0)
                        .flex_basis(0.0)
                        .min_width(0.0)
                        .border(1.0, tc.border.with_alpha(0.65))
                        .corner_radius(Radius::Px(4.0))
                        .padding_vh(Space::Px(3.0), Space::Px(6.0))
                })
                .on_click_event(clone!([add_locale_action => add], move |_| {
                    add(code_owned.clone());
                    EventResult::Consume
                })),
        );
    }

    let locales_header = hstack(vec![
        label("LOCALES")
            .caption()
            .secondary()
            .weight(FontWeight::SemiBold)
            .build(),
        spacer().into(),
        label(format!("{}", proj.i18n.locales.len()))
            .caption()
            .tertiary()
            .build(),
    ])
    .align(AlignItems::Center)
    .build()
    .fill_width();

    let mut sidebar_items: Vec<View> = vec![
        locales_header,
        scroll_view(vstack(locale_rows).gap(Space::Px(2.0)).build().fill_width())
            .controller(&state.locale_scroll)
            .build()
            .key("i18n-locale-scroll")
            .with_style(|s| s.flex_grow(1.0).min_height(120.0).width_percent(100.0)),
        divider().color(tc.border.with_alpha(0.6)).build(),
        label("Add Locale")
            .caption()
            .secondary()
            .weight(FontWeight::Medium)
            .build(),
        add_row,
    ];
    if !preset_chips.is_empty() {
        let mut preset_rows: Vec<View> = Vec::new();
        let mut iter = preset_chips.into_iter();
        loop {
            let mut chunk: Vec<View> = iter.by_ref().take(2).collect();
            if chunk.is_empty() {
                break;
            }
            if chunk.len() == 1 {
                chunk.push(
                    View::new().style(Style::new().flex_grow(1.0).flex_basis(0.0).min_width(0.0)),
                );
            }
            preset_rows.push(hstack(chunk).gap(Space::Xs).build().fill_width());
        }
        sidebar_items.push(vstack(preset_rows).gap(Space::Xs).build().fill_width());
    }

    let sidebar = View::new()
        .role(Role::Navigation)
        .label("Project locales")
        .style(
            Style::new()
                .column()
                .width(236.0)
                .min_width(236.0)
                .height_percent(100.0)
                .min_height(0.0)
                .flex_shrink(0.0)
                .gap(Space::Sm)
                .padding(Space::Px(14.0))
                .background(tc.background),
        )
        .children(sidebar_items);

    // ── Right pane: active `.ftl` editor ────────────────────────────────
    let right_pane = if let Some(current_src) = proj.i18n.locales.get(&active_tag) {
        let dir_badge = LocaleTag::parse(&active_tag)
            .map(|l| if l.is_rtl() { "RTL" } else { "LTR" })
            .unwrap_or("Invalid Tag");
        let missing_for_active = audit
            .as_ref()
            .and_then(|a| a.locales.get(&active_tag))
            .map_or(0, |l| l.missing_keys.len());
        let key_count = ProjectI18n::parse_ftl_entries(current_src).len();

        let mut editor_header_items: Vec<View> = vec![
            label(format!("locales/{active_tag}.ftl"))
                .body()
                .weight(FontWeight::SemiBold)
                .monospace()
                .build(),
            View::new()
                .style(
                    Style::new()
                        .padding_vh(Space::Px(1.0), Space::Px(6.0))
                        .corner_radius(Radius::Px(4.0))
                        .background(tc.background)
                        .border(1.0, tc.border.with_alpha(0.75)),
                )
                .child(label(dir_badge).caption().secondary().build()),
            label(format!(
                "\u{00B7} {key_count} {}",
                if key_count == 1 { "key" } else { "keys" }
            ))
            .caption()
            .tertiary()
            .build(),
            spacer().into(),
        ];

        if missing_for_active > 0 {
            let tag_seed = active_tag.clone();
            editor_header_items.push(
                button(format!("Seed {missing_for_active} Missing"))
                    .key("i18n-seed-missing-btn")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click_event(clone!([project, undo, toasts], move |_| {
                        let mut added = 0usize;
                        mutate_project(&project, &undo, |p| {
                            added = p.i18n.seed_missing_keys_from_primary(&tag_seed);
                        });
                        if added > 0 {
                            toasts.success(format!(
                                "Seeded {added} missing {} into {tag_seed}.ftl",
                                if added == 1 { "key" } else { "keys" }
                            ));
                        }
                        EventResult::Consume
                    })),
            );
        }

        let copy_src = current_src.clone();
        let copy_tag = active_tag.clone();
        editor_header_items.push(
            button("Copy")
                .key("i18n-copy-ftl-btn")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click_event(clone!([toasts], move |_| {
                    crate::editor_ui::copy_to_clipboard(
                        copy_src.clone(),
                        &toasts,
                        format!("Copied locales/{copy_tag}.ftl"),
                    );
                    EventResult::Consume
                })),
        );

        if proj.i18n.locales.len() > 1 && active_tag != primary_tag {
            let tag_rm = active_tag.clone();
            editor_header_items.push(
                button("Remove")
                    .key("i18n-remove-locale-btn")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click_event(clone!(
                        [project, undo, state.selected_locale => sel],
                        move |_| {
                            let mut next_tag = None;
                            mutate_project(&project, &undo, |p| {
                                p.i18n.locales.remove(&tag_rm);
                                next_tag = p.i18n.locales.keys().next().cloned();
                            });
                            if let Some(t) = next_tag {
                                sel.set(t);
                            }
                            EventResult::Consume
                        }
                    )),
            );
        }

        let editor_header = hstack(editor_header_items)
            .align(AlignItems::Center)
            .gap(Space::Xs)
            .build()
            .fill_width();

        let ed_state = state.editor_for(&active_tag, current_src);
        let tag_for_change = active_tag.clone();
        let editor_view = code_editor(&ed_state)
            .key(format!("i18n-ftl-editor-{active_tag}"))
            .label(format!("Fluent strings for {active_tag}"))
            .line_numbers(true)
            .on_edit(clone!(
                [state, project, undo, ed_state => ed],
                move |_| {
                    let owned = ed.snapshot().to_string();
                    state.record_local_edit(&tag_for_change, &owned);
                    let tag_c = tag_for_change.clone();
                    mutate_project(&project, &undo, |p| {
                        p.i18n.locales.insert(tag_c, owned);
                    });
                }
            ))
            .build();

        let mut right_children = vec![editor_header];
        if let Some(diags) = parse_errors.get(&active_tag) {
            right_children.push(
                alert("Fluent syntax error")
                    .variant(AlertVariant::Error)
                    .detail(diags.join(" · "))
                    .compact()
                    .build(),
            );
        } else if let Some(loc_audit) = audit.as_ref().and_then(|a| a.locales.get(&active_tag))
            && !loc_audit.missing_keys.is_empty()
        {
            let sample: Vec<&str> = loc_audit
                .missing_keys
                .iter()
                .take(5)
                .map(String::as_str)
                .collect();
            let suffix = if loc_audit.missing_keys.len() > 5 {
                format!(" (+{} more)", loc_audit.missing_keys.len() - 5)
            } else {
                String::new()
            };
            right_children.push(
                alert(format!(
                    "Missing {} {} relative to {primary_tag}",
                    loc_audit.missing_keys.len(),
                    if loc_audit.missing_keys.len() == 1 {
                        "key"
                    } else {
                        "keys"
                    }
                ))
                .variant(AlertVariant::Warning)
                .detail(format!("{}{suffix}", sample.join(", ")))
                .compact()
                .build(),
            );
        }
        right_children.push(editor_view);
        right_children.push(
            label(
                "Fluent syntax:  key = value  \u{00B7}  { $var }  \u{00B7}  CURRENCY($amount, currency: \"USD\")",
            )
            .caption()
            .tertiary()
            .build(),
        );

        View::new()
            .style(
                Style::new()
                    .column()
                    .flex_grow(1.0)
                    .height_percent(100.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .padding_edges(
                        Space::Px(14.0),
                        Space::Px(18.0),
                        Space::Px(12.0),
                        Space::Px(18.0),
                    )
                    .gap(Space::Sm),
            )
            .children(right_children)
    } else {
        View::new()
            .style(
                Style::new()
                    .column()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .padding(Space::Lg)
                    .gap(Space::Sm),
            )
            .children(vec![
                label("No locale bundles yet").subheading().build(),
                label("Add a locale on the left (e.g. en-US) to start authoring Project Fluent (.ftl) strings.")
                    .body()
                    .secondary()
                    .wrap()
                    .build(),
            ])
    };

    let body = columns(vec![
        sidebar,
        Divider::vertical().color(tc.border).build(),
        right_pane,
    ])
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .height_percent(100.0)
            .min_height(0.0)
            .flex_grow(1.0)
            .overflow(Overflow::Hidden)
    });

    let footer_leading = label(
        "Bind widget text properties with \"i18n:<key>\" or the i18n Extract button in the Inspector.",
    )
    .caption()
    .tertiary()
    .build();

    let density = theme.density().scale;
    let dlg_w = 860.0_f32.min(920.0 / density);
    let dlg_h = 600.0_f32.min(680.0 / density);

    dialog_shell("Localization & Fluent Strings (.ftl)", body)
        .subtitle(
            "Author multi-locale .ftl bundles, audit missing keys, and preview live on the canvas.",
        )
        .header_trailing(header_trailing)
        .footer_leading(footer_leading)
        .confirm_label("Done")
        .on_confirm(clone!([state.visible => vis], move || vis.set(false)))
        .size(dlg_w, dlg_h)
        .build()
        .key("i18n-editor-dialog")
}

/// Lightweight Project Fluent (`.ftl`) line highlighter for `CodeEditor`.
fn highlight_ftl_line(
    _line: usize,
    line: &str,
    palette: &ResolvedSyntaxPalette,
    out: &mut Vec<StyledSpan>,
) {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        out.push(StyledSpan::new(
            0..line.len(),
            SpanStyle::new().color(palette.comment).italic(),
        ));
        return;
    }

    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    // Leading message identifier (`foo-bar =`) or term (`-brand =`) or attribute (`    .label =`).
    if let Some(eq_idx) = line.find('=') {
        let lhs = &line[..eq_idx];
        let lhs_trim = lhs.trim();
        if !lhs_trim.is_empty() && !lhs_trim.contains(' ') {
            let start = lhs.len() - lhs.trim_start().len();
            let end = start + lhs_trim.len();
            let color = if lhs_trim.starts_with('.') {
                palette.attribute
            } else if lhs_trim.starts_with('-') {
                palette.type_name
            } else {
                palette.keyword
            };
            out.push(StyledSpan::new(start..end, SpanStyle::new().color(color)));
            out.push(StyledSpan::new(
                eq_idx..eq_idx + 1,
                SpanStyle::new().color(palette.operator),
            ));
            i = eq_idx + 1;
        }
    }

    // Highlight `{ ... }` placeables, `$variables`, `"strings"`, and `UPPER(...)` functions.
    while i < len {
        match bytes[i] {
            b'{' | b'}' => {
                out.push(StyledSpan::new(
                    i..i + 1,
                    SpanStyle::new().color(palette.operator),
                ));
                i += 1;
            }
            b'$' => {
                let start = i;
                i += 1;
                while i < len
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
                {
                    i += 1;
                }
                out.push(StyledSpan::new(
                    start..i,
                    SpanStyle::new().color(palette.number),
                ));
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < len {
                    if bytes[i] == b'\\' && i + 1 < len {
                        i += 2;
                    } else if bytes[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
                out.push(StyledSpan::new(
                    start..i,
                    SpanStyle::new().color(palette.string),
                ));
            }
            b'A'..=b'Z' => {
                let start = i;
                while i < len && (bytes[i].is_ascii_uppercase() || bytes[i] == b'_') {
                    i += 1;
                }
                if i < len && bytes[i] == b'(' {
                    out.push(StyledSpan::new(
                        start..i,
                        SpanStyle::new().color(palette.function),
                    ));
                }
            }
            _ => i += 1,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use lumina::ViewTree;

    #[test]
    fn i18n_dialog_renders_with_locales_audit_and_extract_roundtrip() {
        let mut proj = Project::new("I18nModalTest");
        proj.i18n.fluent_enabled = true;
        proj.i18n
            .locales
            .insert("en-US".into(), "app-title = Demo\nsave = Save\n".into());
        proj.i18n
            .locales
            .insert("ar-SA".into(), "app-title = عرض\n".into());

        let extracted = proj.i18n.extract_or_reuse_key("Submit Button", "Submit");
        assert_eq!(extracted, "submit-button");
        // Re-extracting the same text reuses the existing key instead of duplicating.
        assert_eq!(
            proj.i18n.extract_or_reuse_key("Other", "Submit"),
            "submit-button"
        );

        let proj_sig = Signal::new(proj.clone());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let dlg = I18nDialogState::new();
        dlg.open_for(&proj, Some("ar-SA"));

        let view = build_dialog_content(&dlg, &proj_sig, &undo, &toasts);
        let mut tree = ViewTree::new(view).expect("i18n dialog tree");
        tree.compute_layout(1000.0, 720.0).expect("layout");

        let mut saw_ar_file = false;
        let mut saw_rtl = false;
        let mut saw_seed_btn = false;
        tree.for_each_view(|v| {
            if let Some(tc) = v.text_content() {
                if tc.text == "locales/ar-SA.ftl" {
                    saw_ar_file = true;
                }
                if tc.text == "RTL" {
                    saw_rtl = true;
                }
                if tc.text.contains("Seed 2 Missing") {
                    saw_seed_btn = true;
                }
            }
        });
        assert!(
            saw_ar_file,
            "active locale header should show locales/ar-SA.ftl"
        );
        assert!(saw_rtl, "ar-SA should display RTL direction badge");
        assert!(
            saw_seed_btn,
            "ar-SA should offer one-click Seed 2 Missing button"
        );
    }
}
