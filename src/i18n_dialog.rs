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
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};
use lumina_ui::Radius;
use lumina_ui::i18n::LocaleTag;
use lumina_ui::layout::{Divider, columns, divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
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

/// Reactive state for the Localization & Translations (`.ftl`) editor modal.
#[derive(Clone)]
pub struct I18nDialogState {
    pub visible: Signal<bool>,
    pub selected_locale: Signal<String>,
    pub show_source_ref: Signal<bool>,
    pub new_locale_input: TextFieldState,
    editors: Rc<RefCell<BTreeMap<String, CodeEditorState>>>,
    synced_text: Rc<RefCell<BTreeMap<String, String>>>,
    source_ref_editor: CodeEditorState,
    synced_source_ref: Rc<RefCell<String>>,
    locale_scroll: ScrollController,
}

impl I18nDialogState {
    pub fn new() -> Self {
        let source_ref_editor = CodeEditorState::new("");
        source_ref_editor.set_highlighter(fn_highlighter(highlight_ftl_line));
        Self {
            visible: Signal::new(false),
            selected_locale: Signal::new("en-US".to_string()),
            show_source_ref: Signal::new(true),
            new_locale_input: TextFieldState::new(""),
            editors: Rc::new(RefCell::new(BTreeMap::new())),
            synced_text: Rc::new(RefCell::new(BTreeMap::new())),
            source_ref_editor,
            synced_source_ref: Rc::new(RefCell::new(String::new())),
            locale_scroll: ScrollController::new(0.0, 0.0).key_prefix("i18n-locale-list"),
        }
    }

    fn source_ref_for(&self, content: &str) -> CodeEditorState {
        let mut synced = self.synced_source_ref.borrow_mut();
        if *synced != content {
            if self.source_ref_editor.snapshot().to_string() != content {
                self.source_ref_editor.set_text(content);
            }
            synced.clear();
            synced.push_str(content);
        }
        self.source_ref_editor.clone()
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
                toasts.warning(format!(
                    "Invalid language code (e.g. en-US, de-DE): {err}"
                ));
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
        button("Add")
            .icon(lumina_ui::icons::WidgetIcons::builtin().plus)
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
            button(code)
                .icon(lumina_ui::icons::WidgetIcons::builtin().plus)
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
                .width(228.0)
                .min_width(228.0)
                .height_percent(100.0)
                .min_height(0.0)
                .flex_shrink(0.0)
                .gap(Space::Sm)
                .padding(Space::Md)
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
        let can_show_source_ref =
            active_tag != primary_tag && proj.i18n.locales.contains_key(&primary_tag);
        let source_ref_visible = can_show_source_ref && state.show_source_ref.get();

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

        if can_show_source_ref {
            let source_btn_base = button("Source")
                .key("i18n-toggle-source-ref")
                .variant(if source_ref_visible {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .build()
                .on_click_event(clone!([state.show_source_ref => show], move |_| {
                    show.set(!show.get_untracked());
                    EventResult::Consume
                }));
            let source_btn = if source_ref_visible {
                source_btn_base.with_style(move |s| s.border(1.0, tc.primary.with_alpha(0.55)))
            } else {
                source_btn_base
            };
            editor_header_items.push(
                Tooltip::new(if source_ref_visible {
                    format!("Hide read-only {primary_tag} source reference")
                } else {
                    format!("Show read-only {primary_tag} source reference side by side")
                })
                .placement(OverlayAlignment::Bottom)
                .trigger(source_btn)
                .build(),
            );
        }

        if missing_for_active > 0 {
            let tag_seed = active_tag.clone();
            editor_header_items.push(
                Tooltip::new(format!(
                    "Copy missing keys from {primary_tag} into {active_tag}"
                ))
                .placement(OverlayAlignment::Bottom)
                .trigger(
                    button(format!("Copy {missing_for_active} Missing"))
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
                                    "Added {added} missing {} to {tag_seed}",
                                    if added == 1 { "key" } else { "keys" }
                                ));
                            }
                            EventResult::Consume
                        })),
                )
                .build(),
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
                Tooltip::new(format!("Remove {active_tag} translations (can be undone)"))
                    .placement(OverlayAlignment::Bottom)
                    .trigger(
                        button("Remove")
                            .key("i18n-remove-locale-btn")
                            .variant(ButtonVariant::Ghost)
                            .build()
                            .on_click_event(clone!(
                                [project, undo, toasts, state.selected_locale => sel],
                                move |_| {
                                    let mut next_tag = None;
                                    mutate_project(&project, &undo, |p| {
                                        p.i18n.locales.remove(&tag_rm);
                                        next_tag = p.i18n.locales.keys().next().cloned();
                                    });
                                    if let Some(t) = next_tag {
                                        sel.set(t);
                                    }
                                    toasts.info(format!(
                                        "Removed {tag_rm} translations (Undo to restore)"
                                    ));
                                    EventResult::Consume
                                }
                            )),
                    )
                    .build(),
            );
        }

        let editor_header = hstack(editor_header_items)
            .align(AlignItems::Center)
            .gap(Space::Xs)
            .build()
            .fill_width();

        let ed_state = state.editor_for(&active_tag, current_src);
        let tag_for_change = active_tag.clone();
        let active_editor = code_editor(&ed_state)
            .key(format!("i18n-ftl-editor-{active_tag}"))
            .label(format!("Translations for {active_tag}"))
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

        let editor_area =
            if source_ref_visible && let Some(primary_src) = proj.i18n.locales.get(&primary_tag) {
                let source_ed = state.source_ref_for(primary_src);
                let source_col = View::new()
                    .style(
                        Style::new()
                            .column()
                            .flex_grow(0.85)
                            .flex_basis(0.0)
                            .min_width(0.0)
                            .min_height(0.0)
                            .height_percent(100.0)
                            .gap(Space::Xs),
                    )
                    .children(vec![
                        hstack(vec![
                            label(format!("Source ({primary_tag})"))
                                .caption()
                                .secondary()
                                .weight(FontWeight::Medium)
                                .build(),
                            spacer().into(),
                            label("Read-only").caption().tertiary().build(),
                        ])
                        .align(AlignItems::Center)
                        .build()
                        .fill_width(),
                        code_editor(&source_ed)
                            .key("i18n-ftl-source-ref")
                            .label(format!("Read-only source reference ({primary_tag})"))
                            .read_only(true)
                            .line_numbers(true)
                            .highlight_active_line(false)
                            .build(),
                    ]);

                let translation_col = View::new()
                    .style(
                        Style::new()
                            .column()
                            .flex_grow(1.15)
                            .flex_basis(0.0)
                            .min_width(0.0)
                            .min_height(0.0)
                            .height_percent(100.0)
                            .gap(Space::Xs),
                    )
                    .children(vec![
                        hstack(vec![
                            label(format!("Translation ({active_tag})"))
                                .caption()
                                .secondary()
                                .weight(FontWeight::Medium)
                                .build(),
                        ])
                        .align(AlignItems::Center)
                        .build()
                        .fill_width(),
                        active_editor,
                    ]);

                hstack(vec![source_col, translation_col])
                    .align(AlignItems::Stretch)
                    .gap(Space::Md)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .flex_grow(1.0)
                            .flex_basis(0.0)
                            .min_width(0.0)
                            .min_height(0.0)
                    })
            } else {
                active_editor
            };

        let mut right_children = vec![editor_header];
        if let Some(diags) = parse_errors.get(&active_tag) {
            right_children.push(
                alert("Translation syntax error")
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
        right_children.push(editor_area);
        right_children.push(
            label(
                "Syntax:  key = value  \u{00B7}  { $var }  \u{00B7}  CURRENCY($amount, currency: \"USD\")",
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
                    .padding(Space::Lg)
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
                label("No languages added yet").subheading().build(),
                label("Add a language on the left (e.g. en-US) to start authoring translations.")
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

    // ── Footer leading: bulk extract + .ftl folder import/export ────────
    let mut footer_actions: Vec<View> = Vec::new();
    let extractable = proj.count_extractable_strings();
    if extractable > 0 {
        let primary_for_toast = primary_tag.clone();
        footer_actions.push(
            Tooltip::new(format!(
                "Move all static widget text across this project into {primary_tag} translations and link them"
            ))
            .placement(OverlayAlignment::Top)
            .trigger(
                button(format!(
                    "Extract {extractable} {}",
                    if extractable == 1 {
                        "String"
                    } else {
                        "Strings"
                    }
                ))
                .key("i18n-modal-extract-all")
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click_event(clone!([project, undo, toasts], move |_| {
                    let mut count = 0usize;
                    mutate_project(&project, &undo, |p| {
                        count = p.extract_all_localizable_strings();
                    });
                    if count > 0 {
                        toasts.success(format!(
                            "Extracted {count} {} into {primary_for_toast} translations",
                            if count == 1 { "string" } else { "strings" }
                        ));
                    }
                    EventResult::Consume
                })),
            )
            .build(),
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        footer_actions.push(
            Tooltip::new(
                "Import *.ftl translation files from a folder (ideal for AI-agent or translator workflows)",
            )
            .placement(OverlayAlignment::Top)
            .trigger(
                button("Import .ftl\u{2026}")
                    .key("i18n-import-folder")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click_event(clone!([project, undo, toasts], move |_| {
                        let cfg = FileDialogConfig::new().title("Import Translations Folder (.ftl)");
                        FileDialog::present_open_directory(
                            cfg,
                            clone!([project, undo, toasts], move |dir| {
                                let Some(dir) = dir else {
                                    return;
                                };
                                let mut outcome: Result<(usize, Vec<String>), String> =
                                    Ok((0, Vec::new()));
                                mutate_project(&project, &undo, |p| {
                                    outcome = p.i18n.import_locales_from_dir(&dir);
                                });
                                match outcome {
                                    Ok((0, skipped)) if skipped.is_empty() => {
                                        toasts.warning("No .ftl files found in the selected folder.");
                                    }
                                    Ok((0, skipped)) => {
                                        toasts.warning(format!(
                                            "Skipped {} file(s) with unrecognized language codes (expected e.g. en-US.ftl): {}",
                                            skipped.len(),
                                            skipped.join(", ")
                                        ));
                                    }
                                    Ok((n, skipped)) if skipped.is_empty() => {
                                        toasts.success(format!(
                                            "Imported {n} translation {}",
                                            if n == 1 { "file" } else { "files" }
                                        ));
                                    }
                                    Ok((n, skipped)) => {
                                        toasts.info(format!(
                                            "Imported {n} file(s); skipped {}",
                                            skipped.join(", ")
                                        ));
                                    }
                                    Err(err) => {
                                        toasts.error(err);
                                    }
                                }
                            }),
                        );
                        EventResult::Consume
                    })),
            )
            .build(),
        );

        if !proj.i18n.locales.is_empty() {
            footer_actions.push(
                Tooltip::new(
                    "Export all locale .ftl files to a folder for external or agent translation",
                )
                .placement(OverlayAlignment::Top)
                .trigger(
                    button("Export .ftl\u{2026}")
                        .key("i18n-export-folder")
                        .variant(ButtonVariant::Ghost)
                        .build()
                        .on_click_event(clone!([project, toasts], move |_| {
                            let cfg =
                                FileDialogConfig::new().title("Export Translations Folder (.ftl)");
                            FileDialog::present_open_directory(
                                cfg,
                                clone!([project, toasts], move |dir| {
                                    let Some(dir) = dir else {
                                        return;
                                    };
                                    match project.get_untracked().i18n.export_locales_to_dir(&dir) {
                                        Ok(n) => {
                                            toasts.success(format!(
                                                "Exported {n} .ftl {} to {}",
                                                if n == 1 { "file" } else { "files" },
                                                dir.display()
                                            ));
                                        }
                                        Err(err) => {
                                            toasts.error(err);
                                        }
                                    }
                                }),
                            );
                            EventResult::Consume
                        })),
                )
                .build(),
            );
        }
    }

    let footer_leading = if footer_actions.is_empty() {
        label("Click the globe icon beside any text field in the Inspector to localize it.")
            .caption()
            .tertiary()
            .build()
    } else {
        hstack(footer_actions)
            .align(AlignItems::Center)
            .gap(Space::Xs)
            .build()
    };

    let density = theme.density().scale;
    let dlg_w = 920.0_f32.min(960.0 / density);
    let dlg_h = 600.0_f32.min(680.0 / density);

    dialog_shell("Localization & Translations", body)
        .subtitle(
            "Manage multi-language translations, catch missing keys, and preview live on the canvas.",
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
        use crate::description::{ButtonVariant as DescButtonVariant, Widget, WidgetNode};

        let mut proj = Project::new("I18nModalTest");
        proj.i18n.fluent_enabled = true;
        proj.i18n
            .locales
            .insert("en-US".into(), "app-title = Demo\nsave = Save\n".into());
        proj.i18n
            .locales
            .insert("ar-SA".into(), "app-title = عرض\n".into());
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Button {
                text: "Continue".into(),
                variant: DescButtonVariant::Primary,
                icon: None,
            })
            .with_name("Continue Button"),
        );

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

        // Stressed layout: non-primary RTL locale + missing-keys warning banner
        // + read-only source reference pane + bulk extract footer button active.
        let view = build_dialog_content(&dlg, &proj_sig, &undo, &toasts);
        let mut tree = ViewTree::new(view).expect("i18n dialog tree");
        tree.compute_layout(1024.0, 720.0).expect("layout");

        let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
        let (_, top_sep) = tree.view_by_key("dialog-shell-top-sep").expect("top sep");
        let (_, body) = tree.view_by_key("dialog-shell-body").expect("body");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
            .expect("bottom sep");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
        let (_, src_ref) = tree
            .view_by_key("i18n-ftl-source-ref")
            .expect("read-only source reference editor");
        let (_, active_ed) = tree
            .view_by_key("i18n-ftl-editor-ar-SA")
            .expect("active translation editor");

        assert!(top_sep.height >= 1.0, "top separator collapsed");
        assert!(bottom_sep.height >= 1.0, "bottom separator collapsed");
        assert!(header.y + header.height <= top_sep.y + 0.5);
        assert!(top_sep.y + top_sep.height <= body.y + 0.5);
        assert!(body.y + body.height <= bottom_sep.y + 0.5);
        assert!(bottom_sep.y + bottom_sep.height <= footer.y + 0.5);
        assert!(
            src_ref.width >= 200.0 && src_ref.height >= 240.0,
            "source reference editor must retain usable size, got {src_ref:?}"
        );
        assert!(
            active_ed.width >= 240.0 && active_ed.height >= 240.0,
            "active translation editor must retain usable size, got {active_ed:?}"
        );
        assert!(
            src_ref.x + src_ref.width <= active_ed.x + 0.5,
            "source reference and active editor must not overlap horizontally"
        );
        assert!(
            (src_ref.y - active_ed.y).abs() <= 1.0,
            "source reference and active editor tops must align"
        );

        let mut saw_ar_file = false;
        let mut saw_rtl = false;
        let mut saw_seed_btn = false;
        let mut saw_extract_btn = false;
        tree.for_each_view(|v| {
            if let Some(tc) = v.text_content() {
                if tc.text == "locales/ar-SA.ftl" {
                    saw_ar_file = true;
                }
                if tc.text == "RTL" {
                    saw_rtl = true;
                }
                if tc.text.contains("Copy 2 Missing") {
                    saw_seed_btn = true;
                }
                if tc.text.contains("Extract ") {
                    saw_extract_btn = true;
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
        assert!(
            saw_extract_btn,
            "footer should offer bulk Extract button when unbound strings exist"
        );
    }

    #[test]
    fn bulk_extract_and_ftl_dir_roundtrip() {
        use crate::description::{ButtonVariant as DescButtonVariant, Widget, WidgetNode};

        let mut proj = Project::new("BulkExtractTest");
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Label {
                text: "Welcome Home".into(),
            })
            .with_name("Hero Title"),
        );
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Button {
                text: "Get Started".into(),
                variant: DescButtonVariant::Primary,
                icon: None,
            })
            .with_name("CTA"),
        );

        assert!(proj.count_extractable_strings() >= 2);
        let extracted = proj.extract_all_localizable_strings();
        assert!(extracted >= 2);
        assert_eq!(proj.count_extractable_strings(), 0);
        // Second call is completely idempotent.
        assert_eq!(proj.extract_all_localizable_strings(), 0);
        assert!(proj.i18n.fluent_enabled);
        let en = proj.i18n.locales.get("en-US").expect("en-US bundle");
        assert!(en.contains("hero-title = Welcome Home"));
        assert!(en.contains("cta = Get Started"));

        #[cfg(not(target_arch = "wasm32"))]
        {
            let tmp = std::env::temp_dir().join(format!(
                "lumina-builder-ftl-roundtrip-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&tmp);
            let written = proj.i18n.export_locales_to_dir(&tmp).expect("export");
            assert_eq!(written, 1);

            // Simulate an AI agent or translator adding de-DE.ftl plus a non-locale file.
            std::fs::write(
                tmp.join("de-DE.ftl"),
                "hero-title = Willkommen\ncta = Loslegen\n",
            )
            .expect("write de-DE.ftl");
            std::fs::write(tmp.join("not a locale!.ftl"), "ignored = 1\n")
                .expect("write invalid ftl");

            let mut target = ProjectI18n::default();
            let (imported, skipped) = target.import_locales_from_dir(&tmp).expect("import");
            let _ = std::fs::remove_dir_all(&tmp);

            assert_eq!(imported, 2);
            assert_eq!(skipped, vec!["not a locale!.ftl".to_string()]);
            assert!(target.fluent_enabled);
            assert!(
                target
                    .locales
                    .get("de-DE")
                    .is_some_and(|s| s.contains("Willkommen"))
            );
        }
    }
}
