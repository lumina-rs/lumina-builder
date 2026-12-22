//! Generated UI - do not edit.
//!
//! Regenerated on every export from your Lumina Builder design. Your state and
//! event handlers live in `app.rs`, which is never overwritten. Navigation is
//! wired directly to `state.nav`; named events call your handlers in `app.rs`.
//!
//! Images, icons, and custom widgets have no crate-side form yet, so they
//! export as a labelled panel holding their place in the layout, exactly as
//! the canvas draws them.

use lumina::{AlignItems, Dimension, FontWeight, JustifyContent, RichText};
use lumina_ui::prelude::*;
use lumina_ui::theme::TextTier;

use crate::app::AppState;

const ASSET_ICON_LUCIDE_SAVE: &[u8] = include_bytes!("../assets/icons/lucide_save.svg");

/// The app's screens - the route type driving `NavPath` and
/// `NavigationStack`. One unit variant per screen.
#[derive(Clone, PartialEq, Eq)]
pub enum Screen {
    Home,
    Settings,
    Profile,
}

/// Visual states for `Activity Card`.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityCardState {
    #[default]
    Default,
    Error,
    Loading,
}

/// The widget state the generated view owns: one field per control that
/// holds a value. Every field is a cheap, cloneable handle, so `UiState`
/// is `Clone` and every clone observes the same cells. Read them from your
/// handlers as `state.ui.<field>`.
#[derive(Clone)]
pub struct UiState {
    pub filter_sheet_visible: Signal<bool>,
    pub quick_modal_visible: Signal<bool>,
    pub nav_drawer_visible: Signal<bool>,
    pub settings_notifications: Signal<bool>,
    pub settings_checkbox: Signal<bool>,
    pub settings_dark_mode: Signal<bool>,
    pub settings_size: Signal<usize>,
    pub settings_range: Signal<usize>,
    pub settings_volume: Signal<f32>,
    pub settings_search: TextFieldState,
    pub validation: ValidationState,
    pub settings_api_key: TextFieldState,
    pub settings_notes: TextFieldState,
    pub settings_retries: NumberInputState,
    pub settings_accent: Signal<Hsv>,
    pub settings_region: Signal<Option<usize>>,
    pub settings_region_open: Signal<bool>,
    pub settings_section: Signal<usize>,
    pub profile_recent: ListState,
    pub profile_body: Signal<ScrollState>,
    pub activity_card_state: Signal<ActivityCardState>,
}

impl UiState {
    /// Creates the widget state, seeded from the design.
    pub fn new() -> Self {
        Self {
            filter_sheet_visible: Signal::new(false),
            quick_modal_visible: Signal::new(false),
            nav_drawer_visible: Signal::new(false),
            settings_notifications: Signal::new(true),
            settings_checkbox: Signal::new(false),
            settings_dark_mode: Signal::new(false),
            settings_size: Signal::new(1),
            settings_range: Signal::new(1),
            settings_volume: Signal::new(7.5),
            settings_search: TextFieldState::new("draft"),
            validation: ValidationState::new(),
            settings_api_key: TextFieldState::new(""),
            settings_notes: TextFieldState::new(""),
            settings_retries: NumberInputState::new(3.0),
            settings_accent: Signal::new(Hsv::new(0.0, 0.0, 1.0)),
            settings_region: Signal::new(Some(0)),
            settings_region_open: Signal::new(false),
            settings_section: Signal::new(0),
            profile_recent: ListState::new(),
            profile_body: Signal::new(ScrollState::new()),
            activity_card_state: Signal::new(ActivityCardState::Default),
        }
    }
}

/// The app's root view: the navigation stack over the screens.
pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route {
                Screen::Home => home_view(&state),
                Screen::Settings => settings_view(&state),
                Screen::Profile => profile_view(&state),
            }
        })
        .screen_label(screen_label)
        .build()
        .present(
            &state.ui.filter_sheet_visible,
            Presentation::Sheet {
                detents: vec![Detent::Fraction(0.6)],
                initial: 0,
                grabber: true,
            },
            {
                let state = state.clone();
                move || filter_sheet_view(&state)
            },
        )
        .child(
            Presented::new(&state.ui.quick_modal_visible)
                .presentation(Presentation::Modal {
                    max_width: Some(420.0),
                    max_height: None,
                })
                .dismiss_on_backdrop(false)
                .content({
                    let state = state.clone();
                    move || quick_modal_view(&state)
                })
                .build(),
        )
        .drawer(DrawerEdge::Leading, &state.ui.nav_drawer_visible, {
            let state = state.clone();
            move || nav_drawer_view(&state)
        })
}

/// Maps each route to its display name for the screen-change
/// announcement read by assistive technology.
fn screen_label(route: &Screen) -> String {
    match route {
        Screen::Home => "Home".to_string(),
        Screen::Settings => "Settings".to_string(),
        Screen::Profile => "Profile".to_string(),
    }
}

fn home_view(state: &AppState) -> View {
    let theme = ThemeContext::current_theme();
    vstack(vec![
        label("Demo App")
            .tier(TextTier::Title)
            .weight(FontWeight::Bold)
            .color(Color::hex(0x1A1A1A))
            .build(),
        label("A tour of \u{201c}every\u{201d} widget.")
            .tier(TextTier::Body)
            .font_size(15.0)
            .build(),
        panel()
            .glass(12.0)
            .build(vec![
                badge("New").variant(BadgeVariant::Success).build(),
                {
                    let ts = theme.text_style(TextTier::Footnote);
                    chip("Filter")
                        .selected(true)
                        .font_size(ts.size)
                        .font_weight(ts.weight)
                        .build()
                },
                progress_bar(0.4).label("Syncing").build(),
                spinner().size(20.0).build(),
            ])
            .with_style(|mut s| {
                s.width = Dimension::Percent(100.0);
                s.height = Dimension::Px(180.0);
                s.min_width = Dimension::Px(240.0);
                s.min_height = Dimension::Auto;
                s.max_width = Dimension::Px(640.0);
                s.max_height = Dimension::Percent(80.0);
                s = s.padding(Space::Lg);
                s = s.margin_edges(0.0, 8.0, 12.0, 8.0);
                s = s.flex_grow(1.0);
                s = s.flex_shrink(0.0);
                s = s.subtree_opacity(0.95);
                s = s.corner_radius(Radius::Px(10.0));
                s = s.border(1.0, Color::hex(0xD0D0D8));
                s = s.background(Color::hex(0xF5F5F7));
                s = s.align(AlignItems::Center);
                s = s.justify(JustifyContent::SpaceBetween);
                s
            }),
        hstack(vec![
            icon(IconSource::Svg(ASSET_ICON_LUCIDE_SAVE))
                .size(18.0)
                .color(Color::hex(0x3B82F6))
                .build(),
            rich_label(RichText::new().text("Formatted text")).build(),
            spacer().min(24.0).build(),
            Divider::vertical().thickness(2.0).build(),
        ])
        .gap(Space::Px(13.0))
        .build()
        .with_style(|mut s| {
            s = s.border(1.0, theme.colors().border);
            s
        }),
        zstack(vec![label("Layered").build()])
            .build()
            .with_style(|mut s| {
                s = s.inert();
                let dimmed = s.subtree_opacity * 0.5;
                s = s.subtree_opacity(dimmed);
                s
            }),
        divider()
            .color(Color::hex(0xE0E0E0).with_alpha(0.5019608))
            .build(),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let nav = state.nav.clone();
                move || nav.push(Screen::Settings)
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let state = state.clone();
                move || crate::app::saved(&state)
            }),
    ])
    .gap(Space::Md)
    .build()
}

fn settings_view(state: &AppState) -> View {
    vstack(vec![
        checkbox(state.ui.settings_notifications.get(), "Email me")
            .build()
            .on_click({
                let sig = state.ui.settings_notifications.clone();
                let state = state.clone();
                move || {
                    sig.update(|v| *v = !*v);
                    crate::app::saved(&state)
                }
            }),
        checkbox(state.ui.settings_checkbox.get(), "Also SMS")
            .build()
            .on_click({
                let sig = state.ui.settings_checkbox.clone();
                move || sig.update(|v| *v = !*v)
            }),
        toggle(&state.ui.settings_dark_mode, "Dark mode")
            .on_change({
                let state = state.clone();
                move |_| crate::app::saved(&state)
            })
            .build(),
        radio_group(&["Small", "Medium", "Large"], &state.ui.settings_size).build(),
        segmented_control(&["Day", "Week", "Month"], &state.ui.settings_range)
            .full_width(true)
            .label("Time range")
            .build(),
        slider(&state.ui.settings_volume)
            .range(0.0, 11.0)
            .step(0.5)
            .on_change({
                let state = state.clone();
                move |_| crate::app::saved(&state)
            })
            .build(),
        Tooltip::new("Filter settings")
            .shortcut("/")
            .trigger(
                text_input(&state.ui.settings_search)
                    .placeholder("Search")
                    .validation(state.ui.validation.result("settings_search"))
                    .on_change({
                        let state = state.clone();
                        move |v| validate_settings_search_change(&state, v)
                    })
                    .on_blur({
                        let state = state.clone();
                        move || validate_settings_search_blur(&state)
                    })
                    .on_submit({
                        let state = state.clone();
                        move |_| crate::app::saved(&state)
                    })
                    .build(),
            )
            .build(),
        text_input(&state.ui.settings_api_key)
            .placeholder("sk-\u{2026}")
            .disabled(true)
            .build(),
        text_area(&state.ui.settings_notes)
            .placeholder("Anything else?")
            .rows(4)
            .validation(state.ui.validation.result("settings_notes"))
            .on_change({
                let state = state.clone();
                move |v| validate_settings_notes_change(&state, v)
            })
            .build(),
        number_input(&state.ui.settings_retries)
            .range(0.0, 10.0)
            .step(1.0)
            .precision(0)
            .validation(state.ui.validation.result("settings_retries"))
            .build(),
        color_picker(&state.ui.settings_accent).build(),
        Tooltip::new("Hosting region")
            .placement(Alignment::Bottom)
            .trigger(
                select(
                    &["EU", "US"],
                    &state.ui.settings_region,
                    &state.ui.settings_region_open,
                )
                .placeholder("Pick one")
                .validation(state.ui.validation.result("settings_region"))
                .on_change({
                    let state = state.clone();
                    move |_, v| validate_settings_region_change(&state, v)
                })
                .on_blur({
                    let state = state.clone();
                    move || validate_settings_region_blur(&state)
                })
                .build(),
            )
            .build(),
        tabs(&["General", "Advanced"], &state.ui.settings_section).build(),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let nav = state.nav.clone();
                move || nav.replace_top(Screen::Profile)
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let nav = state.nav.clone();
                move || nav.set_root(Screen::Home)
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let nav = state.nav.clone();
                move || {
                    nav.back();
                }
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let vis = state.ui.filter_sheet_visible.clone();
                move || vis.set(true)
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let vis = state.ui.quick_modal_visible.clone();
                move || vis.set(true)
            }),
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let vis = state.ui.nav_drawer_visible.clone();
                move || vis.set(true)
            }),
    ])
    .gap(Space::Md)
    .build()
}

fn profile_view(state: &AppState) -> View {
    let theme = ThemeContext::current_theme();
    vstack(vec![
        breadcrumb(&["Home", "Profile"]).separator("/").build(),
        menu_bar(vec![
            menu_bar_item("File", vec![]),
            menu_bar_item("Edit", vec![]),
        ])
        .build(),
        toolbar(vec![ToolbarItem::custom(
            icon_button(IconSource::glyph('\u{2699}'), "Settings")
                .size(16.0)
                .build()
                .on_click({
                    let nav = state.nav.clone();
                    move || nav.push(Screen::Settings)
                }),
        )])
        .build(),
        menu(vec![
            menu_item("Rename")
                .action({
                    let state = state.clone();
                    move || crate::app::logged_out(&state)
                })
                .into(),
            menu_item("Delete")
                .action({
                    let state = state.clone();
                    move || crate::app::logged_out(&state)
                })
                .into(),
        ])
        .build(),
        table(
            &[
                TableColumn::new("Name", 160.0),
                TableColumn::new("Size", 80.0),
            ],
            &(0..3).collect::<Vec<usize>>(),
            |_row, _col, _selected| label("\u{2014}").build(),
        )
        .on_activate({
            let state = state.clone();
            move |_| crate::app::logged_out(&state)
        })
        .build(),
        tree_view(
            &[
                TreeNode::leaf(0, "Documents".to_string()),
                TreeNode::leaf(1, "Pictures".to_string()),
            ],
            |data, _depth, _selected| label(data.as_str()).build(),
        )
        .build(),
        list_view(
            &state.ui.profile_recent,
            vec![
                ListItem::new(0, "Report".to_string()),
                ListItem::new(1, "Invoice".to_string()),
            ],
            |data, _selected| label(data.as_str()).build(),
        )
        .build(),
        scroll_view(vstack(vec![label("Scrolls").build()]).build())
            .scroll(&state.ui.profile_body)
            .build(),
        split_view(label("Sidebar").build(), label("Detail").build())
            .initial_ratio(0.35)
            .build(),
        panel().build(vec![label("Image: Profile photo").build()]),
        crate::slots::spark_line(state),
        status_bar().left(vec![label("Ready").build()]).build(),
        match state.ui.activity_card_state.get() {
            ActivityCardState::Default => panel().build(vec![label("All caught up").build()]),
            ActivityCardState::Error => panel().build(vec![
                label("Failed to load activity").build(),
                button("Retry")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click({
                        let state = state.clone();
                        move || crate::app::retry_load(&state)
                    }),
            ]),
            ActivityCardState::Loading => {
                panel().build(vec![spinner().label("Loading activity...").build()])
            }
        },
        {
            let ts = theme.text_style(TextTier::Control);
            button("Sign out")
                .variant(ButtonVariant::Danger)
                .font_size(ts.size)
                .font_weight(ts.weight)
                .disabled(true)
                .build()
        },
        button("x")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click({
                let state = state.clone();
                move || crate::app::logged_out(&state)
            }),
    ])
    .gap(Space::Md)
    .build()
}

fn filter_sheet_view(state: &AppState) -> View {
    vstack(vec![
        hstack(vec![
            label("FilterSheet")
                .tier(TextTier::Subheading)
                .weight(FontWeight::Bold)
                .build(),
            spacer().build(),
            button("Close")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click({
                    let vis = state.ui.filter_sheet_visible.clone();
                    move || vis.set(false)
                }),
        ])
        .gap(Space::Md)
        .build()
        .with_style(|mut s| {
            s.width = Dimension::Percent(100.0);
            s
        }),
        label("Add overlay content here.")
            .tier(TextTier::Body)
            .build(),
    ])
    .gap(Space::Px(12.0))
    .build()
    .with_style(|mut s| {
        s.width = Dimension::Percent(100.0);
        s = s.padding(Space::Lg);
        s
    })
}

fn quick_modal_view(state: &AppState) -> View {
    panel()
        .variant(PanelVariant::Elevated)
        .build(vec![
            hstack(vec![
                label("QuickModal")
                    .tier(TextTier::Subheading)
                    .weight(FontWeight::Bold)
                    .build(),
                spacer().build(),
                button("Close")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click({
                        let vis = state.ui.quick_modal_visible.clone();
                        move || vis.set(false)
                    }),
            ])
            .gap(Space::Md)
            .build()
            .with_style(|mut s| {
                s.width = Dimension::Percent(100.0);
                s
            }),
            label("Add overlay content here.")
                .tier(TextTier::Body)
                .build(),
        ])
        .with_style(|mut s| {
            s.width = Dimension::Percent(100.0);
            s = s.padding(Space::Lg);
            s = s.corner_radius(Radius::Xl);
            s
        })
}

fn nav_drawer_view(state: &AppState) -> View {
    panel()
        .variant(PanelVariant::Elevated)
        .build(vec![
            hstack(vec![
                label("NavDrawer")
                    .tier(TextTier::Subheading)
                    .weight(FontWeight::Bold)
                    .build(),
                spacer().build(),
                button("Close")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click({
                        let vis = state.ui.nav_drawer_visible.clone();
                        move || vis.set(false)
                    }),
            ])
            .gap(Space::Md)
            .build()
            .with_style(|mut s| {
                s.width = Dimension::Percent(100.0);
                s
            }),
            label("Add overlay content here.")
                .tier(TextTier::Body)
                .build(),
        ])
        .with_style(|mut s| {
            s.width = Dimension::Percent(100.0);
            s.height = Dimension::Percent(100.0);
            s = s.padding(Space::Lg);
            s
        })
}

/// Validates every input on the `Settings` screen and returns `true` when all pass.
#[allow(dead_code)]
pub fn validate_settings(state: &AppState) -> bool {
    let validation = &state.ui.validation;
    let mut valid = true;
    let settings_search_val = state.ui.settings_search.get_untracked();
    valid &= validation.validate_field(
        "settings_search",
        &settings_search_val,
        &settings_search_rules(),
    );
    let settings_notes_val = state.ui.settings_notes.get_untracked();
    valid &= validation.validate_field(
        "settings_notes",
        &settings_notes_val,
        &settings_notes_rules(),
    );
    let settings_retries_val = state.ui.settings_retries.get_untracked().to_string();
    valid &= validation.validate_field(
        "settings_retries",
        &settings_retries_val,
        &settings_retries_rules(),
    );
    let settings_region_val_opts = &["EU", "US"];
    let settings_region_val_idx = state.ui.settings_region.get_untracked();
    let settings_region_val = settings_region_val_idx
        .and_then(|i| settings_region_val_opts.get(i).copied())
        .unwrap_or("");
    valid &= validation.validate_field(
        "settings_region",
        settings_region_val,
        &settings_region_rules(),
    );
    valid
}

fn settings_search_rules() -> Vec<FieldRule> {
    vec![
        FieldRule::required("Query is required"),
        FieldRule::min_length(2, "At least 2 characters"),
    ]
}

fn validate_settings_search_change(state: &AppState, value: &str) {
    state.ui.validation.on_change(
        "settings_search",
        ValidationTrigger::OnBlur,
        value,
        &settings_search_rules(),
    );
}

fn validate_settings_search_blur(state: &AppState) {
    let value = state.ui.settings_search.get_untracked();
    state.ui.validation.on_blur(
        "settings_search",
        ValidationTrigger::OnBlur,
        &value,
        &settings_search_rules(),
    );
}

fn settings_notes_rules() -> Vec<FieldRule> {
    vec![FieldRule::max_length(200, "Keep notes concise")]
}

fn validate_settings_notes_change(state: &AppState, value: &str) {
    state.ui.validation.on_change(
        "settings_notes",
        ValidationTrigger::OnChange,
        value,
        &settings_notes_rules(),
    );
}

fn settings_retries_rules() -> Vec<FieldRule> {
    vec![FieldRule::range(0.0, 10.0, "Must be 0 to 10")]
}

fn settings_region_rules() -> Vec<FieldRule> {
    vec![FieldRule::required("Choose a region")]
}

fn validate_settings_region_change(state: &AppState, value: &str) {
    state.ui.validation.on_change(
        "settings_region",
        ValidationTrigger::OnBlur,
        value,
        &settings_region_rules(),
    );
    crate::app::saved(state);
}

fn validate_settings_region_blur(state: &AppState) {
    let value_opts = &["EU", "US"];
    let value_idx = state.ui.settings_region.get_untracked();
    let value = value_idx
        .and_then(|i| value_opts.get(i).copied())
        .unwrap_or("");
    state.ui.validation.on_blur(
        "settings_region",
        ValidationTrigger::OnBlur,
        value,
        &settings_region_rules(),
    );
}
