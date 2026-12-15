//! Right-hand Live Inspector pane (§5.3 Slice B):
//!
//! Displays selected widget identity (including key-stability badge), computed
//! box model & geometry, live-editable style and leaf-text controls driven by
//! [`LiveStyleSnapshot`], per-field/node/app override reset actions, "Copy Rust"
//! snippet export, and accessibility metadata.

use std::collections::HashMap;

use lumina::{
    AlignItems, Color, CursorStyle, Dimension, EventResult, FlexDirection, FontWeight,
    JustifyContent, Overflow, Role, Signal, Style, View,
};
use lumina_devtools::{
    KeyStability, LiveProperty, LivePropertyField, LiveStyleSnapshot, WidgetSnapshot,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::{
    Space, StyledText, TextMetrics, TextTier, Theme, ThemeColors, ThemeContext,
};
use lumina_ui::widgets::{
    self, ButtonVariant, ColorSwatchState, ControlSize, NumberInputState, ScrollAxis, SelectOption,
    TextFieldState, panel, scroll_view, select_items, select_option, text_input,
};

use super::snippet::{format_srgba_hex, parse_hex_srgba};
use super::{LiveConnectState, breadcrumb_for_id, find_node_by_id, node_short_name};

// =============================================================================
// Per-Node Editor State Cache
// =============================================================================

/// Preserves interactive editor widget state (`NumberInputState`,
/// `TextFieldState`, `ColorSwatchState`, dropdown open flags, section
/// disclosures) across reactive rebuilds and `ViewId` churn on the same node.
#[derive(Default)]
pub(super) struct LiveEditorCache {
    owner_key: Option<String>,
    numbers: HashMap<String, NumberInputState>,
    texts: HashMap<String, TextFieldState>,
    text_synced: HashMap<String, String>,
    enums: HashMap<String, Signal<Option<usize>>>,
    bools: HashMap<String, Signal<bool>>,
    swatches: HashMap<String, ColorSwatchState>,
}

impl LiveEditorCache {
    fn ensure_for(&mut self, owner_key: &str) {
        if self.owner_key.as_deref() != Some(owner_key) {
            self.clear();
            self.owner_key = Some(owner_key.to_string());
        }
    }

    pub(super) fn clear(&mut self) {
        self.owner_key = None;
        self.numbers.clear();
        self.texts.clear();
        self.text_synced.clear();
        self.enums.clear();
        self.bools.clear();
        self.swatches.clear();
    }

    fn number_state(&mut self, key: &str, value: f32) -> NumberInputState {
        let state = self
            .numbers
            .entry(key.to_string())
            .or_insert_with(|| NumberInputState::new(value));
        if !state.is_editing()
            && !state.is_scrubbing()
            && (state.get_untracked() - value).abs() > 1e-4
        {
            state.set(value);
        }
        state.clone()
    }

    /// Returns a cached `TextFieldState` synced to `value` only when the
    /// external value actually changes, so in-progress user drafts (e.g.
    /// partial hex strings like `#ff0`) are never clobbered mid-keystroke.
    fn text_state(&mut self, key: &str, value: &str) -> TextFieldState {
        let state = self
            .texts
            .entry(key.to_string())
            .or_insert_with(|| TextFieldState::new(value));
        let changed_externally = self
            .text_synced
            .get(key)
            .is_none_or(|prev| prev.as_str() != value);
        if changed_externally {
            self.text_synced.insert(key.to_string(), value.to_string());
            if state.get_untracked() != value {
                state.set(value);
            }
        }
        state.clone()
    }

    fn enum_signal(&mut self, key: &str, value: usize) -> Signal<Option<usize>> {
        let sig = self
            .enums
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(Some(value)));
        if sig.get_untracked() != Some(value) {
            sig.set(Some(value));
        }
        sig.clone()
    }

    fn open_signal(&mut self, key: &str) -> Signal<bool> {
        self.persistent_bool(key, false)
    }

    fn persistent_bool(&mut self, key: &str, initial: bool) -> Signal<bool> {
        self.bools
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(initial))
            .clone()
    }

    fn swatch_state(&mut self, key: &str, color: Color) -> ColorSwatchState {
        let state = self
            .swatches
            .entry(key.to_string())
            .or_insert_with(|| ColorSwatchState::new(color));
        state.seed(color);
        state.clone()
    }
}

// =============================================================================
// Top-Level Live Inspector Pane
// =============================================================================

pub(super) fn build_live_inspector_pane(state: &LiveConnectState) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let body = theme.text_style(TextTier::Body);

    let snapshot = state.snapshot.get();
    let selected_id = state.selected_id.get();
    let node_style = state.node_style.get();
    let total_overrides = state.total_override_count.get();

    let selected_node = snapshot
        .as_ref()
        .zip(selected_id)
        .and_then(|(root, id)| find_node_by_id(root, id).map(|node| (root, node)));

    let matching_style =
        selected_node.and_then(|(_, node)| node_style.as_ref().filter(|s| s.id == node.id));

    // ── Sticky Header ───────────────────────────────────────────────────
    let mut header_items = vec![
        label("Live Inspector")
            .typography(caption)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0)),
        spacer().into(),
    ];
    if total_overrides > 0 {
        header_items.push(
            label(format!("{total_overrides}"))
                .typography(caption)
                .color(tc.primary)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| {
                    s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                        .background(tc.primary.with_alpha(0.14))
                        .corner_radius(Radius::Px(4.0))
                        .flex_shrink(0.0)
                }),
        );
        header_items.push(
            widgets::button("Reset All")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .build()
                .on_click({
                    let state = state.clone();
                    move || state.clear_all_properties()
                }),
        );
    }
    if selected_node.is_some() {
        header_items.push(
            widgets::icon_button(lumina_ui::WidgetIcons::builtin().close, "Clear selection")
                .size(12.0)
                .color(tc.text_secondary)
                .theme(&*theme)
                .build()
                .on_click({
                    let state = state.clone();
                    move || state.select_node(None)
                }),
        );
    }

    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .flex_shrink(0.0)
        });

    let sep = divider().build().with_style(|s| s.flex_shrink(0.0));

    let body_content = match selected_node {
        None => View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .padding(Space::Lg),
            )
            .child(
                label(
                    "Select a widget in the Live Tree, click a box in the layout map, or press F12 in the running app.",
                )
                .typography(body)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.width_percent(100.0)),
            ),
        Some((root, node)) => {
            let cache_key = state.selected_cache_key(node.id);
            state.editor_cache.borrow_mut().ensure_for(&cache_key);

            let mut sections = Vec::new();
            sections.push(build_identity_section(
                root,
                node,
                matching_style,
                tc,
                caption,
                body,
            ));

            if let Some(style) = matching_style {
                sections.push(build_box_model_section(state, node, tc, caption));
                sections.push(build_spacing_section(state, style, &*theme, caption));
                sections.push(build_layout_section(state, style, &*theme, caption));
                sections.push(build_appearance_section(state, style, &*theme, caption));
                if style.text.is_some() {
                    sections.push(build_leaf_text_section(state, style, &*theme, caption));
                }
            } else {
                sections.push(build_box_model_section(state, node, tc, caption));
                sections.push(inspector_card(
                    "Live Styles",
                    vec![
                        label("Loading editable styles from target app\u{2026}")
                            .typography(caption)
                            .color(tc.text_tertiary)
                            .build(),
                    ],
                    tc,
                    caption,
                ));
            }

            sections.push(build_a11y_section(state, node, tc, caption));

            let list = vstack(sections)
                .gap(Space::Md)
                .build()
                .with_style(|s| s.width_percent(100.0).padding(Space::Md));

            let scroller = scroll_view(list)
                .axis(ScrollAxis::Vertical)
                .controller(&state.inspector_scroll)
                .build();

            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .min_height(0.0)
                        .overflow(Overflow::Hidden),
                )
                .child(scroller)
        }
    };

    let mut pane_children = vec![header, sep, body_content];
    if let Some(style) = matching_style
        && !style.overridden_fields.is_empty()
    {
        pane_children.push(divider().build().with_style(|s| s.flex_shrink(0.0)));
        pane_children.push(build_override_action_bar(state, style, tc, caption));
    }

    panel()
        .corner_radius(Radius::None)
        .flush()
        .build(pane_children)
        .with_style(|s| {
            s.width_percent(100.0)
                .height_percent(100.0)
                .min_width(0.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden)
        })
        .role(Role::Group)
        .label("Live property inspector")
}

// =============================================================================
// Identity & Override Summary Bar
// =============================================================================

fn build_identity_section(
    root: &WidgetSnapshot,
    node: &WidgetSnapshot,
    style: Option<&LiveStyleSnapshot>,
    tc: &ThemeColors,
    caption: TextMetrics,
    body: TextMetrics,
) -> View {
    let type_badge = label(&node.type_name)
        .typography(caption)
        .color(tc.primary)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| {
            s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                .background(tc.primary.with_alpha(0.14))
                .corner_radius(Radius::Px(4.0))
                .flex_shrink(0.0)
        });
    let id_badge = label(format!("#{}", node.id))
        .typography(caption)
        .color(tc.text_tertiary)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let mut title_items = vec![type_badge, id_badge, spacer().into()];
    if let Some(st) = style {
        title_items.push(key_stability_badge(st.key_stability, tc, caption));
    }

    let title_row = hstack(title_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let mut id_rows = vec![title_row];
    let heading = node_short_name(node);
    if heading != node.type_name {
        id_rows.push(
            label(&heading)
                .typography(body)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .truncate()
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }
    let crumb = breadcrumb_for_id(root, node.id);
    if crumb.len() > 1 {
        let compact = if crumb.len() > 4 {
            format!(
                "\u{2026} \u{203A} {}",
                crumb[crumb.len() - 3..].join(" \u{203A} ")
            )
        } else {
            crumb.join(" \u{203A} ")
        };
        id_rows.push(
            label(compact)
                .typography(caption)
                .color(tc.text_tertiary)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }
    id_rows.push(prop_row(
        "Children",
        &node.children.len().to_string(),
        tc.text_secondary,
        tc.text,
        caption,
    ));
    inspector_card("Identity", id_rows, tc, caption)
}

fn key_stability_badge(stability: KeyStability, tc: &ThemeColors, caption: TextMetrics) -> View {
    let (text, color, tip) = match stability {
        KeyStability::Explicit => (
            "keyed",
            tc.success,
            "Explicit .key(...) \u{2014} live overrides stay attached across structural rebuilds",
        ),
        _ => (
            "positional",
            tc.warning,
            "Positional auto-key \u{2014} overrides survive identical rebuilds, but sibling insertions may shift them",
        ),
    };
    let pill = label(text)
        .typography(caption)
        .color(color)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(move |s| {
            s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                .background(color.with_alpha(0.14))
                .corner_radius(Radius::Px(4.0))
                .flex_shrink(0.0)
        });
    Tooltip::new(tip)
        .key("live-key-stability-tip")
        .trigger(pill)
        .placement(OverlayAlignment::Bottom)
        .build()
}

fn build_override_action_bar(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    tc: &ThemeColors,
    caption: TextMetrics,
) -> View {
    let count = style.overridden_fields.len();
    let dot = View::new().style(
        Style::new()
            .width(6.0)
            .height(6.0)
            .corner_radius(Radius::Full)
            .background(tc.primary)
            .flex_shrink(0.0),
    );
    let summary = label(if count == 1 {
        "1 override".to_string()
    } else {
        format!("{count} overrides")
    })
    .typography(caption)
    .color(tc.text)
    .weight(FontWeight::SemiBold)
    .build()
    .with_style(|s| s.flex_shrink(0.0));

    let summary_row = hstack([dot, summary, spacer().into()])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let copy_btn = widgets::button("Copy Rust")
        .variant(ButtonVariant::Secondary)
        .size(ControlSize::Small)
        .build()
        .key("live-copy-rust-btn")
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click({
            let state = state.clone();
            move || state.copy_rust_snippet()
        });

    let reset_btn = widgets::button("Reset Node")
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Small)
        .build()
        .key("live-reset-node-btn")
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
        .on_click({
            let state = state.clone();
            move || state.reset_selected_node()
        });

    let actions_row = hstack([copy_btn, reset_btn])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([summary_row, actions_row])
        .gap(Space::Xs)
        .build()
        .key("live-override-action-bar")
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Sm, Space::Md)
                .background(tc.primary.with_alpha(0.08))
                .flex_shrink(0.0)
        })
}

// =============================================================================
// Computed Box Model & Geometry
// =============================================================================

fn build_box_model_section(
    state: &LiveConnectState,
    node: &WidgetSnapshot,
    tc: &ThemeColors,
    caption: TextMetrics,
) -> View {
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_box_model__", true);
    let [bx, by, bw, bh] = node.bounds;
    collapsible_card(
        "Computed Box",
        open,
        0,
        vec![
            build_mini_box_model(node, tc, caption),
            prop_row(
                "Position",
                &format!("{bx:.1}, {by:.1}"),
                tc.text_secondary,
                tc.text,
                caption,
            ),
            prop_row(
                "Size",
                &format!("{bw:.1} \u{00D7} {bh:.1}"),
                tc.text_secondary,
                tc.text,
                caption,
            ),
        ],
        tc,
        caption,
    )
}

// =============================================================================
// Box & Spacing Section (Padding, Margin, Gap)
// =============================================================================

fn build_spacing_section(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let tc = theme.colors();
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_spacing__", true);
    let override_count = count_overrides(
        style,
        &[
            LivePropertyField::Padding,
            LivePropertyField::Margin,
            LivePropertyField::Gap,
        ],
    );

    let padding_ed = quad_edges_editor(
        state,
        style,
        "Padding",
        LivePropertyField::Padding,
        style.padding,
        ["Top", "Right", "Bottom", "Left"],
        0.0,
        4096.0,
        theme,
        caption,
        LiveProperty::Padding,
    );
    let margin_ed = quad_edges_editor(
        state,
        style,
        "Margin",
        LivePropertyField::Margin,
        style.margin,
        ["Top", "Right", "Bottom", "Left"],
        -4096.0,
        4096.0,
        theme,
        caption,
        LiveProperty::Margin,
    );
    let gap_ed = scalar_number_editor(
        state,
        style,
        "Gap",
        LivePropertyField::Gap,
        style.gap,
        0.0,
        4096.0,
        1.0,
        0,
        theme,
        caption,
        LiveProperty::Gap,
    );

    collapsible_card(
        "Box & Spacing",
        open,
        override_count,
        vec![padding_ed, margin_ed, gap_ed],
        tc,
        caption,
    )
}

// =============================================================================
// Layout & Sizing Section
// =============================================================================

fn build_layout_section(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let tc = theme.colors();
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_layout__", true);
    let override_count = count_overrides(
        style,
        &[
            LivePropertyField::Width,
            LivePropertyField::Height,
            LivePropertyField::MinWidth,
            LivePropertyField::MinHeight,
            LivePropertyField::MaxWidth,
            LivePropertyField::MaxHeight,
            LivePropertyField::FlexDirection,
            LivePropertyField::JustifyContent,
            LivePropertyField::AlignItems,
            LivePropertyField::FlexGrow,
            LivePropertyField::FlexShrink,
        ],
    );

    let width_ed = dimension_editor(
        state,
        style,
        "Width",
        LivePropertyField::Width,
        style.width,
        theme,
        caption,
        LiveProperty::Width,
    );
    let height_ed = dimension_editor(
        state,
        style,
        "Height",
        LivePropertyField::Height,
        style.height,
        theme,
        caption,
        LiveProperty::Height,
    );

    let dir_idx = match style.flex_direction {
        FlexDirection::Row => 0,
        FlexDirection::Column => 1,
        FlexDirection::RowReverse => 2,
        FlexDirection::ColumnReverse => 3,
    };
    let flex_dir_ed = enum_editor(
        state,
        style,
        "Flex Direction",
        LivePropertyField::FlexDirection,
        dir_idx,
        &[
            ("Row", LiveProperty::FlexDirection(FlexDirection::Row)),
            ("Column", LiveProperty::FlexDirection(FlexDirection::Column)),
            (
                "Row Reverse",
                LiveProperty::FlexDirection(FlexDirection::RowReverse),
            ),
            (
                "Column Reverse",
                LiveProperty::FlexDirection(FlexDirection::ColumnReverse),
            ),
        ],
        theme,
        caption,
    );

    let just_idx = match style.justify_content {
        JustifyContent::Start => 0,
        JustifyContent::End => 1,
        JustifyContent::Center => 2,
        JustifyContent::SpaceBetween => 3,
        JustifyContent::SpaceAround => 4,
        JustifyContent::SpaceEvenly => 5,
    };
    let justify_ed = enum_editor(
        state,
        style,
        "Justify Content",
        LivePropertyField::JustifyContent,
        just_idx,
        &[
            ("Start", LiveProperty::JustifyContent(JustifyContent::Start)),
            ("End", LiveProperty::JustifyContent(JustifyContent::End)),
            (
                "Center",
                LiveProperty::JustifyContent(JustifyContent::Center),
            ),
            (
                "Space Between",
                LiveProperty::JustifyContent(JustifyContent::SpaceBetween),
            ),
            (
                "Space Around",
                LiveProperty::JustifyContent(JustifyContent::SpaceAround),
            ),
            (
                "Space Evenly",
                LiveProperty::JustifyContent(JustifyContent::SpaceEvenly),
            ),
        ],
        theme,
        caption,
    );

    let align_idx = match style.align_items {
        AlignItems::Stretch => 0,
        AlignItems::Start => 1,
        AlignItems::End => 2,
        AlignItems::Center => 3,
    };
    let align_ed = enum_editor(
        state,
        style,
        "Align Items",
        LivePropertyField::AlignItems,
        align_idx,
        &[
            ("Stretch", LiveProperty::AlignItems(AlignItems::Stretch)),
            ("Start", LiveProperty::AlignItems(AlignItems::Start)),
            ("End", LiveProperty::AlignItems(AlignItems::End)),
            ("Center", LiveProperty::AlignItems(AlignItems::Center)),
        ],
        theme,
        caption,
    );

    let grow_ed = scalar_number_editor(
        state,
        style,
        "Flex Grow",
        LivePropertyField::FlexGrow,
        style.flex_grow,
        0.0,
        100.0,
        0.1,
        2,
        theme,
        caption,
        LiveProperty::FlexGrow,
    )
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));
    let shrink_ed = scalar_number_editor(
        state,
        style,
        "Flex Shrink",
        LivePropertyField::FlexShrink,
        style.flex_shrink,
        0.0,
        100.0,
        0.1,
        2,
        theme,
        caption,
        LiveProperty::FlexShrink,
    )
    .with_style(|s| s.flex_grow(1.0).min_width(0.0));
    let flex_factors_row = hstack([grow_ed, shrink_ed])
        .gap(Space::Sm)
        .align(AlignItems::Start)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let any_constraints = !matches!(
        (
            style.min_width,
            style.min_height,
            style.max_width,
            style.max_height
        ),
        (
            Dimension::Auto,
            Dimension::Auto,
            Dimension::Auto,
            Dimension::Auto
        )
    ) || count_overrides(
        style,
        &[
            LivePropertyField::MinWidth,
            LivePropertyField::MinHeight,
            LivePropertyField::MaxWidth,
            LivePropertyField::MaxHeight,
        ],
    ) > 0;
    let constraints_open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_constraints__", any_constraints);
    let constraints_is_open = constraints_open.get();

    let chevron = widgets::icon(if constraints_is_open {
        lumina_ui::WidgetIcons::builtin().chevron_down
    } else {
        lumina_ui::WidgetIcons::builtin().chevron_right
    })
    .size(12.0)
    .color(tc.text_tertiary)
    .build();
    let constraints_toggle = hstack([
        chevron,
        label("Min / Max Constraints")
            .typography(caption)
            .color(tc.text_secondary)
            .weight(FontWeight::SemiBold)
            .build(),
        spacer().into(),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(2.0), Space::Px(0.0))
            .cursor(CursorStyle::Pointer)
    })
    .role(Role::Button)
    .label("Toggle Min and Max Constraints")
    .on_click({
        let sig = constraints_open.clone();
        move || sig.set(!sig.get_untracked())
    });

    let mut rows = vec![
        width_ed,
        height_ed,
        flex_dir_ed,
        justify_ed,
        align_ed,
        flex_factors_row,
        constraints_toggle,
    ];
    if constraints_is_open {
        rows.push(dimension_editor(
            state,
            style,
            "Min Width",
            LivePropertyField::MinWidth,
            style.min_width,
            theme,
            caption,
            LiveProperty::MinWidth,
        ));
        rows.push(dimension_editor(
            state,
            style,
            "Min Height",
            LivePropertyField::MinHeight,
            style.min_height,
            theme,
            caption,
            LiveProperty::MinHeight,
        ));
        rows.push(dimension_editor(
            state,
            style,
            "Max Width",
            LivePropertyField::MaxWidth,
            style.max_width,
            theme,
            caption,
            LiveProperty::MaxWidth,
        ));
        rows.push(dimension_editor(
            state,
            style,
            "Max Height",
            LivePropertyField::MaxHeight,
            style.max_height,
            theme,
            caption,
            LiveProperty::MaxHeight,
        ));
    }

    collapsible_card("Layout & Sizing", open, override_count, rows, tc, caption)
}

// =============================================================================
// Appearance Section (Background, Border, Corner Radius, Opacity)
// =============================================================================

fn build_appearance_section(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let tc = theme.colors();
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_appearance__", true);
    let override_count = count_overrides(
        style,
        &[
            LivePropertyField::Background,
            LivePropertyField::BorderWidth,
            LivePropertyField::BorderColor,
            LivePropertyField::CornerRadius,
            LivePropertyField::Opacity,
        ],
    );

    let bg_ed = color_hex_editor(
        state,
        style,
        "Background",
        LivePropertyField::Background,
        style.background,
        theme,
        caption,
        LiveProperty::Background,
    );
    let border_w_ed = scalar_number_editor(
        state,
        style,
        "Border Width",
        LivePropertyField::BorderWidth,
        style.border_width,
        0.0,
        128.0,
        1.0,
        1,
        theme,
        caption,
        LiveProperty::BorderWidth,
    );
    let border_c_ed = color_hex_editor(
        state,
        style,
        "Border Color",
        LivePropertyField::BorderColor,
        style.border_color,
        theme,
        caption,
        LiveProperty::BorderColor,
    );
    let radius_ed = quad_edges_editor(
        state,
        style,
        "Corner Radius",
        LivePropertyField::CornerRadius,
        style.corner_radius,
        ["TL", "TR", "BR", "BL"],
        0.0,
        1024.0,
        theme,
        caption,
        LiveProperty::CornerRadius,
    );
    let opacity_ed = opacity_editor(state, style, theme, caption);

    collapsible_card(
        "Appearance",
        open,
        override_count,
        vec![bg_ed, border_w_ed, border_c_ed, radius_ed, opacity_ed],
        tc,
        caption,
    )
}

// =============================================================================
// Leaf Text Section (Text, Font Size, Text Color)
// =============================================================================

fn build_leaf_text_section(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let tc = theme.colors();
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_leaf_text__", true);
    let override_count = count_overrides(
        style,
        &[
            LivePropertyField::Text,
            LivePropertyField::FontSize,
            LivePropertyField::TextColor,
        ],
    );

    let mut rows = Vec::new();

    if let Some(ref current_text) = style.text {
        let is_overridden = style.overridden_fields.contains(&LivePropertyField::Text);
        let text_state = state
            .editor_cache
            .borrow_mut()
            .text_state("__live_text__", current_text);
        let header = field_header(
            state,
            style.id,
            "Text",
            LivePropertyField::Text,
            is_overridden,
            None,
            theme,
            caption,
        );
        let input = text_input(&text_state)
            .size(ControlSize::Small)
            .theme(theme)
            .on_change({
                let state = state.clone();
                let id = style.id;
                move |val| state.set_live_property(id, LiveProperty::Text(val.to_string()))
            })
            .build()
            .with_style(|s| s.width_percent(100.0));
        rows.push(
            vstack([header, input])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    if let Some(font_size) = style.font_size {
        rows.push(scalar_number_editor(
            state,
            style,
            "Font Size",
            LivePropertyField::FontSize,
            font_size,
            1.0,
            512.0,
            1.0,
            1,
            theme,
            caption,
            LiveProperty::FontSize,
        ));
    }

    let text_color = style.text_color.unwrap_or_else(|| tc.text.to_srgba());
    rows.push(color_hex_editor(
        state,
        style,
        "Text Color",
        LivePropertyField::TextColor,
        text_color,
        theme,
        caption,
        LiveProperty::TextColor,
    ));

    collapsible_card("Leaf Text", open, override_count, rows, tc, caption)
}

// =============================================================================
// Content & Accessibility Section (Read-only Metadata)
// =============================================================================

fn build_a11y_section(
    state: &LiveConnectState,
    node: &WidgetSnapshot,
    tc: &ThemeColors,
    caption: TextMetrics,
) -> View {
    let open = state
        .editor_cache
        .borrow_mut()
        .persistent_bool("__sec_a11y__", true);
    let mut a11y_rows = Vec::new();
    if let Some(ref role) = node.role {
        a11y_rows.push(prop_row("Role", role, tc.text_secondary, tc.text, caption));
    }
    if let Some(ref lbl) = node.label {
        a11y_rows.push(prop_row("Label", lbl, tc.text_secondary, tc.text, caption));
    }
    if let Some(ref txt) = node.text {
        a11y_rows.push(prop_row("Text", txt, tc.text_secondary, tc.text, caption));
    }
    if let Some(ref val) = node.value {
        a11y_rows.push(prop_row("Value", val, tc.text_secondary, tc.text, caption));
    }

    let mut flags = Vec::new();
    if node.focused == Some(true) {
        flags.push(("focused", tc.primary));
    }
    if node.selected == Some(true) {
        flags.push(("selected", tc.primary));
    }
    if node.checked == Some(true) {
        flags.push(("checked", tc.success));
    }
    if node.expanded == Some(true) {
        flags.push(("expanded", tc.text_secondary));
    } else if node.expanded == Some(false) {
        flags.push(("collapsed", tc.text_secondary));
    }
    if node.disabled == Some(true) {
        flags.push(("disabled", tc.warning));
    }

    if !flags.is_empty() {
        let pills: Vec<View> = flags
            .into_iter()
            .map(|(name, color)| {
                label(name)
                    .typography(caption)
                    .color(color)
                    .weight(FontWeight::SemiBold)
                    .build()
                    .with_style(move |s| {
                        s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                            .background(color.with_alpha(0.14))
                            .corner_radius(Radius::Px(4.0))
                            .flex_shrink(0.0)
                    })
            })
            .collect();
        a11y_rows.push(
            hstack(pills)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    if a11y_rows.is_empty() {
        a11y_rows.push(
            label("No accessibility or text metadata reported.")
                .typography(caption)
                .color(tc.text_tertiary)
                .build(),
        );
    }

    collapsible_card("Content & Accessibility", open, 0, a11y_rows, tc, caption)
}

// =============================================================================
// Reusable Property Editor Primitives
// =============================================================================

#[allow(clippy::too_many_arguments)]
fn field_header(
    state: &LiveConnectState,
    node_id: u64,
    label_text: &str,
    field: LivePropertyField,
    is_overridden: bool,
    extra: Option<View>,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let tc = theme.colors();
    let mut items = Vec::new();
    if is_overridden {
        items.push(
            View::new().style(
                Style::new()
                    .width(6.0)
                    .height(6.0)
                    .corner_radius(Radius::Full)
                    .background(tc.primary)
                    .flex_shrink(0.0),
            ),
        );
    }
    items.push(
        label(label_text)
            .typography(caption)
            .color(if is_overridden {
                tc.text
            } else {
                tc.text_secondary
            })
            .weight(if is_overridden {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .build(),
    );
    items.push(spacer().into());
    if let Some(extra_view) = extra {
        items.push(extra_view);
    }
    if is_overridden {
        items.push(
            widgets::icon_button(
                lumina_ui::WidgetIcons::builtin().close,
                format!("Reset {label_text}"),
            )
            .size(11.0)
            .color(tc.text_secondary)
            .theme(theme)
            .build()
            .on_click_event({
                let state = state.clone();
                move |_| {
                    state.clear_live_property(node_id, field);
                    EventResult::Consume
                }
            }),
        );
    }
    hstack(items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
fn scalar_number_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    label_text: &str,
    field: LivePropertyField,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    precision: usize,
    theme: &dyn Theme,
    caption: TextMetrics,
    build_prop: fn(f32) -> LiveProperty,
) -> View {
    let is_overridden = style.overridden_fields.contains(&field);
    let num_state = state
        .editor_cache
        .borrow_mut()
        .number_state(&format!("__num_{label_text}__"), value);
    let header = field_header(
        state,
        style.id,
        label_text,
        field,
        is_overridden,
        None,
        theme,
        caption,
    );
    let input = widgets::number_input(&num_state)
        .size(ControlSize::Small)
        .range(min, max)
        .step(step)
        .precision(precision)
        .on_change({
            let state = state.clone();
            let id = style.id;
            move |v: f32| state.set_live_property(id, build_prop(v.clamp(min, max)))
        })
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([header, input])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
fn quad_edges_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    label_text: &str,
    field: LivePropertyField,
    values: [f32; 4],
    corner_names: [&str; 4],
    min: f32,
    max: f32,
    theme: &dyn Theme,
    caption: TextMetrics,
    build_prop: fn([f32; 4]) -> LiveProperty,
) -> View {
    let tc = theme.colors();
    let is_overridden = style.overridden_fields.contains(&field);
    let is_uniform = (values[0] - values[1]).abs() < 1e-3
        && (values[1] - values[2]).abs() < 1e-3
        && (values[2] - values[3]).abs() < 1e-3;
    let indiv_sig = state
        .editor_cache
        .borrow_mut()
        .persistent_bool(&format!("__quad_indiv_{label_text}__"), !is_uniform);
    let is_individual = indiv_sig.get();

    let mode_toggle = widgets::checkbox(is_individual, "Individual")
        .build()
        .on_click_event({
            let sig = indiv_sig.clone();
            let state = state.clone();
            let id = style.id;
            let first = values[0];
            move |_| {
                let next = !sig.get_untracked();
                sig.set(next);
                if !next {
                    state.set_live_property(id, build_prop([first; 4]));
                }
                EventResult::Consume
            }
        });

    let header = field_header(
        state,
        style.id,
        label_text,
        field,
        is_overridden,
        Some(mode_toggle),
        theme,
        caption,
    );

    if is_individual {
        let mut cells = Vec::with_capacity(4);
        for (idx, (&name, &val)) in corner_names.iter().zip(values.iter()).enumerate() {
            let num = state
                .editor_cache
                .borrow_mut()
                .number_state(&format!("__quad_{label_text}_{idx}__"), val);
            let ni = widgets::number_input(&num)
                .size(ControlSize::Small)
                .range(min, max)
                .step(1.0)
                .precision(0)
                .on_change({
                    let state = state.clone();
                    let id = style.id;
                    let fallback = values;
                    move |new_v: f32| {
                        // Read fresh values from optimistic `node_style` so rapid edits
                        // across two sides never overwrite each other.
                        let mut current = state
                            .node_style
                            .with_untracked(|slot| {
                                slot.as_ref().filter(|s| s.id == id).map(|s| match field {
                                    LivePropertyField::Padding => s.padding,
                                    LivePropertyField::Margin => s.margin,
                                    LivePropertyField::CornerRadius => s.corner_radius,
                                    _ => fallback,
                                })
                            })
                            .unwrap_or(fallback);
                        current[idx] = new_v.clamp(min, max);
                        state.set_live_property(id, build_prop(current));
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0));
            cells.push(
                vstack([
                    label(name)
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                    ni,
                ])
                .gap(Space::Px(2.0))
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            );
        }
        let mut it = cells.into_iter();
        let row1 = hstack(it.by_ref().take(2).collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));
        let row2 = hstack(it.collect::<Vec<_>>())
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));
        vstack([header, row1, row2])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0))
    } else {
        let num = state
            .editor_cache
            .borrow_mut()
            .number_state(&format!("__quad_{label_text}_uniform__"), values[0]);
        let ni = widgets::number_input(&num)
            .size(ControlSize::Small)
            .range(min, max)
            .step(1.0)
            .precision(0)
            .on_change({
                let state = state.clone();
                let id = style.id;
                move |v: f32| {
                    let clamped = v.clamp(min, max);
                    state.set_live_property(id, build_prop([clamped; 4]));
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0));
        vstack([header, ni])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }
}

#[allow(clippy::too_many_arguments)]
fn dimension_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    label_text: &str,
    field: LivePropertyField,
    value: Dimension,
    theme: &dyn Theme,
    caption: TextMetrics,
    build_prop: fn(Dimension) -> LiveProperty,
) -> View {
    let is_overridden = style.overridden_fields.contains(&field);
    let (mode_idx, num_val) = match value {
        Dimension::Auto => (0usize, 0.0),
        Dimension::Px(v) => (1, v),
        Dimension::Percent(v) => (2, v),
    };

    let (mode_sig, open_sig, val_num) = {
        let mut cache = state.editor_cache.borrow_mut();
        (
            cache.enum_signal(&format!("__dim_mode_{label_text}__"), mode_idx),
            cache.open_signal(&format!("__dim_open_{label_text}__")),
            cache.number_state(&format!("__dim_val_{label_text}__"), num_val),
        )
    };
    let val_sig = val_num.signal();

    let header = field_header(
        state,
        style.id,
        label_text,
        field,
        is_overridden,
        None,
        theme,
        caption,
    );

    let options: Vec<SelectOption> = vec![
        select_option("Auto").on_select({
            let state = state.clone();
            let id = style.id;
            move || state.set_live_property(id, build_prop(Dimension::Auto))
        }),
        select_option("Px").on_select({
            let state = state.clone();
            let id = style.id;
            let vs = val_sig.clone();
            move || {
                let raw = vs.get_untracked().max(0.0);
                let v = if raw < 0.001 { 100.0 } else { raw };
                state.set_live_property(id, build_prop(Dimension::Px(v)));
            }
        }),
        select_option("%").on_select({
            let state = state.clone();
            let id = style.id;
            let vs = val_sig.clone();
            move || {
                let raw = vs.get_untracked().max(0.0);
                let v = if raw < 0.001 { 100.0 } else { raw };
                state.set_live_property(id, build_prop(Dimension::Percent(v)));
            }
        }),
    ];

    let mode_select = select_items(&options, &mode_sig, &open_sig)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let row = if matches!(mode_idx, 1 | 2) {
        let ni = widgets::number_input(&val_num)
            .size(ControlSize::Small)
            .range(0.0, 10000.0)
            .step(1.0)
            .precision(0)
            .on_change({
                let state = state.clone();
                let id = style.id;
                let mode_sig = mode_sig.clone();
                move |val: f32| {
                    let dim = match mode_sig.get_untracked().unwrap_or(0) {
                        1 => Dimension::Px(val.max(0.0)),
                        2 => Dimension::Percent(val.max(0.0)),
                        _ => return,
                    };
                    state.set_live_property(id, build_prop(dim));
                }
            })
            .build()
            .with_style(|s| s.width(76.0).flex_shrink(0.0));
        hstack([mode_select, ni])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0))
    } else {
        mode_select.with_style(|s| s.width_percent(100.0))
    };

    vstack([header, row])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
fn enum_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    label_text: &str,
    field: LivePropertyField,
    selected_idx: usize,
    variants: &[(&str, LiveProperty)],
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let is_overridden = style.overridden_fields.contains(&field);
    let (sel_sig, open_sig) = {
        let mut cache = state.editor_cache.borrow_mut();
        (
            cache.enum_signal(&format!("__enum_sel_{label_text}__"), selected_idx),
            cache.open_signal(&format!("__enum_open_{label_text}__")),
        )
    };

    let header = field_header(
        state,
        style.id,
        label_text,
        field,
        is_overridden,
        None,
        theme,
        caption,
    );

    let options: Vec<SelectOption> = variants
        .iter()
        .map(|(name, prop)| {
            let state = state.clone();
            let id = style.id;
            let prop = prop.clone();
            select_option(*name).on_select(move || state.set_live_property(id, prop.clone()))
        })
        .collect();

    let sel = select_items(&options, &sel_sig, &open_sig)
        .size(ControlSize::Small)
        .theme(theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([header, sel])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
fn color_hex_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    label_text: &str,
    field: LivePropertyField,
    srgba: [f32; 4],
    theme: &dyn Theme,
    caption: TextMetrics,
    build_prop: fn([f32; 4]) -> LiveProperty,
) -> View {
    let is_overridden = style.overridden_fields.contains(&field);
    let color = Color::srgba(srgba[0], srgba[1], srgba[2], srgba[3]);
    let hex_str = format_srgba_hex(srgba);
    let swatch_key = format!("__live_swatch_{label_text}__");
    let (swatch_state, hex_state) = {
        let mut cache = state.editor_cache.borrow_mut();
        (
            cache.swatch_state(&swatch_key, color),
            cache.text_state(&format!("__live_hex_{label_text}__"), &hex_str),
        )
    };

    let header = field_header(
        state,
        style.id,
        label_text,
        field,
        is_overridden,
        None,
        theme,
        caption,
    );

    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(swatch_key)
        .on_change({
            let state = state.clone();
            let id = style.id;
            move |new_color: Color| {
                state.set_live_property(id, build_prop(new_color.to_srgba()));
            }
        })
        .build();

    let hex_input = text_input(&hex_state)
        .size(ControlSize::Small)
        .placeholder("#RRGGBB")
        .theme(theme)
        .on_change({
            let state = state.clone();
            let id = style.id;
            move |raw| {
                if let Some(parsed) = parse_hex_srgba(raw) {
                    state.set_live_property(id, build_prop(parsed));
                }
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let row = hstack([picker, hex_input])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([header, row])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn opacity_editor(
    state: &LiveConnectState,
    style: &LiveStyleSnapshot,
    theme: &dyn Theme,
    caption: TextMetrics,
) -> View {
    let is_overridden = style
        .overridden_fields
        .contains(&LivePropertyField::Opacity);
    let num = state
        .editor_cache
        .borrow_mut()
        .number_state("__live_opacity__", style.opacity);
    let sig = num.signal();

    let header = field_header(
        state,
        style.id,
        "Opacity",
        LivePropertyField::Opacity,
        is_overridden,
        None,
        theme,
        caption,
    );

    let slider = widgets::slider(&sig)
        .key("live-opacity-slider")
        .range(0.0, 1.0)
        .on_change({
            let state = state.clone();
            let id = style.id;
            move |v: f32| state.set_live_property(id, LiveProperty::Opacity(v.clamp(0.0, 1.0)))
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = widgets::number_input(&num)
        .size(ControlSize::Small)
        .range(0.0, 1.0)
        .step(0.05)
        .precision(2)
        .on_change({
            let state = state.clone();
            let id = style.id;
            move |v: f32| state.set_live_property(id, LiveProperty::Opacity(v.clamp(0.0, 1.0)))
        })
        .build()
        .with_style(|s| s.width(68.0).flex_shrink(0.0));

    let row = hstack([slider, ni])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([header, row])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

// =============================================================================
// Card, Row & Mini Box-Model Helpers
// =============================================================================

fn count_overrides(style: &LiveStyleSnapshot, fields: &[LivePropertyField]) -> usize {
    fields
        .iter()
        .filter(|f| style.overridden_fields.contains(f))
        .count()
}

fn inspector_card(title: &str, rows: Vec<View>, tc: &ThemeColors, caption: TextMetrics) -> View {
    let title_view = label(title)
        .typography(caption)
        .color(tc.text_secondary)
        .weight(FontWeight::SemiBold)
        .build();
    let mut items = Vec::with_capacity(rows.len() + 1);
    items.push(title_view);
    items.extend(rows);
    vstack(items).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Sm)
            .background(tc.surface_elevated)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
    })
}

fn collapsible_card(
    title: &str,
    open: Signal<bool>,
    override_count: usize,
    rows: Vec<View>,
    tc: &ThemeColors,
    caption: TextMetrics,
) -> View {
    let is_open = open.get();
    let chevron = widgets::icon(if is_open {
        lumina_ui::WidgetIcons::builtin().chevron_down
    } else {
        lumina_ui::WidgetIcons::builtin().chevron_right
    })
    .size(12.0)
    .color(tc.text_tertiary)
    .build();

    let mut header_items = vec![
        chevron,
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .weight(FontWeight::SemiBold)
            .build(),
        spacer().into(),
    ];
    if override_count > 0 {
        header_items.push(
            label(format!("{override_count}"))
                .typography(caption)
                .color(tc.primary)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(|s| {
                    s.padding_vh(Space::Px(0.0), Space::Px(5.0))
                        .background(tc.primary.with_alpha(0.14))
                        .corner_radius(Radius::Px(4.0))
                        .flex_shrink(0.0)
                }),
        );
    }

    let header = hstack(header_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).cursor(CursorStyle::Pointer))
        .role(Role::Button)
        .label(format!("Toggle {title} section"))
        .on_click({
            let sig = open.clone();
            move || sig.set(!sig.get_untracked())
        });

    let mut items = Vec::with_capacity(if is_open { rows.len() + 1 } else { 1 });
    items.push(header);
    if is_open {
        items.extend(rows);
    }
    vstack(items).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Sm)
            .background(tc.surface_elevated)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
    })
}

fn prop_row(
    key: &str,
    value: &str,
    key_color: Color,
    value_color: Color,
    caption: TextMetrics,
) -> View {
    let k = label(key)
        .typography(caption)
        .color(key_color)
        .build()
        .with_style(|s| s.width(72.0).flex_shrink(0.0));
    let v = label(value)
        .typography(caption)
        .color(value_color)
        .truncate()
        .build()
        .with_style(|s| s.min_width(0.0).flex_grow(1.0));
    hstack([k, v])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).min_width(0.0))
}

fn build_mini_box_model(node: &WidgetSnapshot, tc: &ThemeColors, caption: TextMetrics) -> View {
    let [_, _, bw, bh] = node.bounds;
    let [pt, pr, pb, pl] = node.padding;
    let [mt, mr, mb, ml] = node.margin;

    let content_box = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .padding_vh(Space::Xs, Space::Sm)
                .background(tc.primary.with_alpha(0.14))
                .border(1.0, tc.primary.with_alpha(0.6))
                .corner_radius(Radius::Px(3.0))
                .center(),
        )
        .child(
            label(format!("{bw:.0} \u{00D7} {bh:.0}"))
                .typography(caption)
                .color(tc.text)
                .weight(FontWeight::SemiBold)
                .build(),
        );

    let pad_middle = hstack([
        label(format!("{pl:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
        content_box.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        label(format!("{pr:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    let pad_box = vstack([
        label(format!("pad {pt:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        pad_middle,
        label(format!("{pb:.0}"))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .align(AlignItems::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Xs)
            .background(Color::srgba(0.39, 0.78, 0.47, 0.14))
            .border(1.0, Color::srgba(0.39, 0.78, 0.47, 0.45))
            .corner_radius(Radius::Px(4.0))
    });

    let margin_middle = hstack([
        label(format!("{ml:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
        pad_box.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
        label(format!("{mr:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build()
            .with_style(|s| s.flex_shrink(0.0)),
    ])
    .gap(Space::Xs)
    .align(AlignItems::Center)
    .build()
    .with_style(|s| s.width_percent(100.0));

    vstack([
        label(format!("margin {mt:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build(),
        margin_middle,
        label(format!("{mb:.0}"))
            .typography(caption)
            .color(tc.text_tertiary)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .align(AlignItems::Center)
    .justify(JustifyContent::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Xs)
            .background(Color::srgba(0.96, 0.65, 0.25, 0.12))
            .border(1.0, Color::srgba(0.96, 0.65, 0.25, 0.4))
            .corner_radius(Radius::Px(5.0))
    })
}
