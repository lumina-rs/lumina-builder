//! Shared widget rendering core and outer-layout rules used by both the design
//! canvas (`canvas::widgets`) and Live Preview (`preview`).
//!
//! Keeping outer-layout rules and stateless/visual widget builders in one
//! module prevents drift between Canvas, Preview, and exported apps. Canvas
//! still applies its inert/pointer-events wrapper in `canvas::widgets`, while
//! Preview attaches interactive widget signals, validation, and event handlers
//! in `preview`.

use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, Dimension, FontWeight, JustifyContent, Overflow, Role, Signal,
    StrokePattern, Style, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack, zstack};
use lumina_ui::theme::{ShadowLevel, Space, StyledText, TextMetrics, TextTier, Theme};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, CalendarState, CivilDate, DatePickerState, Hsv,
    MenuEntry, Weekday, menu, menu_item,
};

use crate::assets::{AssetStore, ImageAssetStatus, ImageBoxSizing};
use crate::custom_widgets::CustomWidgetRegistry;
use crate::description::{
    BadgeVariant, ButtonVariant, ColorValue, FontWeight as DescFontWeight, ImageFit, NodeStyle,
    Widget, WidgetNode,
};
use crate::tokens::ResolvedTokens;

// =============================================================================
// Render Mode & Context
// =============================================================================

/// Distinguishes static canvas previews from interactive Live Preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WidgetRenderMode {
    /// Design-time canvas preview (inert, no live click/resize state).
    StaticCanvas,
    /// Interactive Live Preview inside the artboard simulator.
    LivePreview,
}

/// Returns `true` when this widget consumes `node.accessibility.effective_label()`
/// directly on its `lumina-ui` builder before `.build()` (via `.label(...)` or
/// `.a11y_label(...)`), so post-`.build()` accessibility wiring must not attach
/// a duplicate or mis-targeted `.label(...)` to the outer `View` (such as a
/// validation error-drawer column).
pub(crate) fn widget_consumes_a11y_label(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
            | Widget::DatePicker { .. }
            | Widget::Calendar { .. }
            | Widget::Slider { .. }
            | Widget::RadioGroup { .. }
            | Widget::Tabs { .. }
            | Widget::SegmentedControl { .. }
            | Widget::Toggle { .. }
            | Widget::Checkbox { .. }
    )
}

/// Shared read-only environment needed by both Canvas and Preview when building
/// individual widget views.
pub(crate) struct SharedWidgetCtx<'a> {
    pub theme: &'a dyn Theme,
    pub tokens: &'a ResolvedTokens,
    pub assets: &'a RefCell<AssetStore>,
    pub custom_widgets: Option<&'a RefCell<CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub project_dir: Option<&'a Path>,
    pub mode: WidgetRenderMode,
}

// =============================================================================
// Shared Outer Layout Rules
// =============================================================================

/// Applies shared outer layout/flex rules (root fill, intrinsic widget fill and
/// sizing, and explicit `NodeStyle` dimension/margin/flex overrides) onto `s`.
///
/// Both Canvas (`outer_wrapper_style`, on the selection wrapper) and Live
/// Preview (`apply_outer_layout_style`, directly on the widget view) call this
/// function so every widget participates in parent flex containers identically.
pub(crate) fn apply_outer_layout_to_style(
    s: &mut Style,
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    tokens: &ResolvedTokens,
) {
    if is_root {
        s.width = Dimension::Percent(100.0);
        s.height = Dimension::Percent(100.0);
    }

    if widget.fills_width_by_default() {
        s.width = Dimension::Percent(100.0);
    }

    match widget {
        Widget::Spacer { min_size } => {
            s.flex_grow = 1.0;
            if let Some(min) = min_size {
                s.min_width = Dimension::Px(*min);
                s.min_height = Dimension::Px(*min);
            }
        }
        Widget::RouteOutlet => {
            s.flex_grow = 1.0;
            s.min_width = Dimension::Px(0.0);
            s.min_height = Dimension::Px(120.0);
        }
        Widget::ComponentSlot => {
            s.min_width = Dimension::Px(48.0);
            s.min_height = Dimension::Px(48.0);
        }
        Widget::Divider { vertical, .. } => {
            if *vertical {
                s.height = Dimension::Percent(100.0);
            }
            s.flex_shrink = 0.0;
        }
        Widget::ScrollView => {
            s.min_width = Dimension::Px(0.0);
            s.min_height = Dimension::Px(0.0);
            s.overflow = Overflow::Hidden;
            if !is_root && style.height.is_none() {
                s.flex_grow = 1.0;
                s.flex_shrink = 1.0;
                s.flex_basis = Dimension::Px(0.0);
            }
        }
        Widget::SplitView { .. } => {
            s.height = Dimension::Percent(100.0);
            s.min_width = Dimension::Px(0.0);
            s.min_height = Dimension::Px(0.0);
        }
        Widget::Toolbar | Widget::StatusBar => {
            s.flex_shrink = 0.0;
        }
        Widget::VStack { .. }
        | Widget::HStack { .. }
        | Widget::ZStack
        | Widget::Panel { .. }
        | Widget::Button { .. }
        | Widget::Checkbox { .. }
        | Widget::Toggle { .. }
        | Widget::RadioGroup { .. }
        | Widget::SegmentedControl { .. }
        | Widget::Slider { .. }
        | Widget::TextInput { .. }
        | Widget::TextArea { .. }
        | Widget::NumberInput { .. }
        | Widget::ColorPicker
        | Widget::DatePicker { .. }
        | Widget::Calendar { .. }
        | Widget::Select { .. }
        | Widget::Combobox { .. }
        | Widget::Label { .. }
        | Widget::Image { .. }
        | Widget::Icon { .. }
        | Widget::Tabs { .. }
        | Widget::ProgressBar { .. }
        | Widget::Badge { .. }
        | Widget::Chip { .. }
        | Widget::Table { .. }
        | Widget::TreeView { .. }
        | Widget::ListView { .. }
        | Widget::Breadcrumb { .. }
        | Widget::MenuBar { .. }
        | Widget::Spinner { .. }
        | Widget::Alert { .. }
        | Widget::EmptyState { .. }
        | Widget::ErrorState { .. }
        | Widget::Skeleton { .. }
        | Widget::RichLabel { .. }
        | Widget::IconButton { .. }
        | Widget::Menu { .. }
        | Widget::Custom { .. }
        | Widget::ComponentInstance { .. } => {}
    }

    if let Some(w) = style.width {
        s.width = w;
    }
    if let Some(h) = style.height {
        s.height = h;
    }
    if let Some(mw) = style.min_width {
        s.min_width = mw;
    }
    if let Some(mh) = style.min_height {
        s.min_height = mh;
    }
    if let Some(mw) = style.max_width {
        s.max_width = mw;
    }
    if let Some(mh) = style.max_height {
        s.max_height = mh;
    }
    if let Some([top, right, bottom, left]) = tokens.effective_margin(style) {
        *s = s.clone().margin_edges(top, right, bottom, left);
    }
    if let Some(fg) = style.flex_grow {
        s.flex_grow = fg;
    }
    if let Some(fs) = style.flex_shrink {
        s.flex_shrink = fs;
    }
    if let Some(fb) = style.flex_basis {
        s.flex_basis = fb;
    }
}

/// Computes the outer layout/flex style for a canvas selection wrapper so the
/// node participates in its parent container identically to the exported app.
#[inline(never)]
pub(crate) fn outer_wrapper_style(
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    tokens: &ResolvedTokens,
) -> Style {
    let mut s = Style::new();
    s.flex_direction = lumina::FlexDirection::Column;
    s.align_items = AlignItems::Stretch;
    apply_outer_layout_to_style(&mut s, widget, style, is_root, tokens);
    s
}

/// Applies the shared outer layout/flex rules directly onto a Preview widget's
/// `View`.
#[inline(never)]
pub(crate) fn apply_outer_layout_style(
    view: View,
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    tokens: &ResolvedTokens,
) -> View {
    let margin = tokens.effective_margin(style);
    view.with_style(clone!([widget, style], move |mut s| {
        apply_outer_layout_to_style_with_margin(&mut s, &widget, &style, is_root, margin);
        s
    }))
}

fn apply_outer_layout_to_style_with_margin(
    s: &mut Style,
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    margin: Option<[f32; 4]>,
) {
    let empty_tokens = ResolvedTokens::default();
    let mut style_without_margin = style.clone();
    style_without_margin.margin = None;
    style_without_margin.tokens.margin = None;
    apply_outer_layout_to_style(s, widget, &style_without_margin, is_root, &empty_tokens);
    if let Some([top, right, bottom, left]) = margin {
        *s = s.clone().margin_edges(top, right, bottom, left);
    }
}

// =============================================================================
// Shared Typography Helper
// =============================================================================

/// The node's text style when it names a ramp tier: the tier resolved through
/// the designed app's theme, rescaled to an explicit `font_size` if one is set
/// so the override keeps the tier's leading ratio.
pub(crate) fn resolved_text(style: &NodeStyle, theme: &dyn Theme) -> Option<TextMetrics> {
    let tier = style.text_tier?;
    let ts = theme.text_style(tier.into());
    Some(style.font_size.map_or(ts, |size| ts.with_size(size)))
}

// =============================================================================
// Shared Layout & Container Widget Builders
// =============================================================================

pub(crate) fn render_vstack(
    children: Vec<View>,
    gap: Option<f32>,
    style: &NodeStyle,
    tokens: &ResolvedTokens,
) -> View {
    let mut s = vstack(children);
    if let Some(g) = tokens.effective_gap(style, gap) {
        s = s.gap(Space::Px(g));
    }
    s.build()
}

pub(crate) fn render_hstack(
    children: Vec<View>,
    gap: Option<f32>,
    style: &NodeStyle,
    tokens: &ResolvedTokens,
) -> View {
    let mut s = hstack(children);
    if let Some(g) = tokens.effective_gap(style, gap) {
        s = s.gap(Space::Px(g));
    }
    s.build()
}

pub(crate) fn render_zstack(children: Vec<View>) -> View {
    zstack(children).build()
}

pub(crate) fn render_spacer(min_size: Option<f32>) -> View {
    match min_size {
        Some(min) => spacer().min(min).into(),
        None => spacer().into(),
    }
}

pub(crate) fn render_route_outlet_placeholder(theme: &dyn Theme) -> View {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    vstack(vec![
        label("Route Outlet")
            .typography(body)
            .weight(FontWeight::SemiBold)
            .color(tc.primary)
            .build(),
        label("Routed screens render here")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(move |s| {
        s.width_percent(100.0)
            .min_height(120.0)
            .flex_grow(1.0)
            .center()
            .padding(Space::Md)
            .background(tc.primary.with_alpha(0.06))
            .border(1.5, tc.primary.with_alpha(0.45))
            .stroke_pattern(StrokePattern::dashed(6.0, 4.0))
            .corner_radius(Radius::Md)
    })
}

/// Violet accent used to visually distinguish reusable component chrome & slots.
pub(crate) const COMPONENT_ACCENT: Color = Color::hex(0x8B5CF6);

pub(crate) fn render_component_slot_placeholder(theme: &dyn Theme) -> View {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    vstack(vec![
        label("Component Slot")
            .typography(body)
            .weight(FontWeight::SemiBold)
            .color(COMPONENT_ACCENT)
            .build(),
        label("Instance children mount here")
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(move |s| {
        s.width_percent(100.0)
            .min_height(56.0)
            .center()
            .padding(Space::Md)
            .background(COMPONENT_ACCENT.with_alpha(0.07))
            .border(1.5, COMPONENT_ACCENT.with_alpha(0.5))
            .stroke_pattern(StrokePattern::dashed(5.0, 4.0))
            .corner_radius(Radius::Md)
    })
}

pub(crate) fn render_missing_component_placeholder(theme: &dyn Theme, id: &str) -> View {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    vstack(vec![
        label("Missing Component")
            .typography(body)
            .weight(FontWeight::SemiBold)
            .color(tc.error)
            .build(),
        label(format!("ID: {id}"))
            .typography(small)
            .color(tc.text_secondary)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(move |s| {
        s.padding(Space::Md)
            .min_height(44.0)
            .center()
            .background(tc.error.with_alpha(0.08))
            .border(1.5, tc.error.with_alpha(0.5))
            .stroke_pattern(StrokePattern::dashed(4.0, 3.0))
            .corner_radius(Radius::Md)
    })
}

pub(crate) fn render_divider(
    vertical: bool,
    thickness: Option<f32>,
    color: Option<&ColorValue>,
    theme: &dyn Theme,
    tokens: &ResolvedTokens,
) -> View {
    let mut d = if vertical {
        lumina_ui::layout::Divider::vertical()
    } else {
        divider()
    };
    if let Some(t) = thickness {
        d = d.thickness(t);
    }
    let resolved_color = color
        .and_then(|cv| cv.resolve(tokens))
        .unwrap_or(theme.colors().divider);
    d.color(resolved_color).build()
}

pub(crate) fn render_split_view(
    children: Vec<View>,
    ratio: f32,
    vertical: bool,
    resizable: bool,
    theme: &dyn Theme,
) -> View {
    let mut panes = children.into_iter();
    let first = panes.next().unwrap_or_default();
    let mut rest: Vec<View> = panes.collect();
    let second = match rest.len() {
        0 => View::new(),
        1 => rest.remove(0),
        _ => vstack(rest).build(),
    };
    let mut sv = widgets::split_view(first, second)
        .initial_ratio(ratio)
        .resizable(resizable)
        .theme(theme);
    if vertical {
        sv = sv.vertical();
    }
    sv.build()
}

pub(crate) fn render_panel_with_variant(
    children: Vec<View>,
    glass: Option<f32>,
    material: Option<&lumina::Material>,
    elevated: bool,
    theme: &dyn Theme,
) -> View {
    let mut p = widgets::panel().theme(theme);
    if let Some(mat) = material {
        p = p.material(mat.clone());
    } else if let Some(blur) = glass {
        p = p.glass(blur);
    } else if elevated {
        p = p.variant(widgets::PanelVariant::Elevated);
    }
    p.build(children)
}

pub(crate) fn render_toolbar(children: Vec<View>, theme: &dyn Theme) -> View {
    let items = children
        .into_iter()
        .map(widgets::ToolbarItem::custom)
        .collect();
    widgets::toolbar(items).theme(theme).build()
}

pub(crate) fn render_status_bar(children: Vec<View>, theme: &dyn Theme) -> View {
    widgets::status_bar().left(children).theme(theme).build()
}

/// Returns whether an overlay screen's root node already paints its own
/// surface (`Panel`, explicit `Material`, or explicit background).
///
/// Preview and Design Canvas skip their fallback chrome surface when true so
/// `Panel`-rooted overlays do not double-frame or stack glass-on-glass.
pub(crate) fn node_supplies_own_surface(node: &WidgetNode) -> bool {
    matches!(node.widget, Widget::Panel { .. })
        || node.style.material.is_some()
        || node.style.background.is_some()
}

/// Returns whether an overlay screen's root fills its container height with
/// its own surface (used for drawers, which always span the full edge).
pub(crate) fn node_supplies_full_height_surface(node: &WidgetNode) -> bool {
    node_supplies_own_surface(node)
        && matches!(
            node.style.height,
            Some(Dimension::Percent(p)) if (p - 100.0).abs() < 0.01
        )
}

/// Applies the active theme's transient-overlay surface (`theme.dialog()`) to
/// a fallback modal, sheet, or drawer container in Preview or Design Canvas.
///
/// Mirrors `lumina_ui::widgets::Dialog::build`: when the theme supplies a
/// dialog `Material` (e.g. `GlassTheme`'s `GlassVariant::Menu`), attaches it
/// over `Color::TRANSPARENT` so backdrop blur renders instead of an unblurred
/// translucent fallback fill.
pub(crate) fn apply_overlay_surface(
    mut style: Style,
    theme: &dyn Theme,
    default_radius: Option<f32>,
) -> Style {
    let colors = theme.colors();
    let dialog = theme.dialog();
    let border_col = dialog.border_color.unwrap_or(colors.border);
    let shadow_col = if dialog.shadow > 0.0 {
        theme.shadow_preset(ShadowLevel::Xl).color
    } else {
        Color::TRANSPARENT
    };

    if let Some(mut material) = dialog.material.clone() {
        if dialog.border_width > 0.0 {
            material = material.border(dialog.border_width, border_col);
        }
        if dialog.shadow > 0.0 {
            material = material.shadow(dialog.shadow, shadow_col, [0.0, dialog.shadow / 4.0]);
        }
        style = style.background(Color::TRANSPARENT).with_material(material);
    } else {
        let bg = dialog.background.unwrap_or(colors.surface_elevated);
        let bw = if dialog.border_width > 0.0 {
            dialog.border_width
        } else {
            1.0
        };
        style = style.background(bg).border(bw, border_col);
        if dialog.shadow > 0.0 {
            style = style.shadow(dialog.shadow, shadow_col, [0.0, dialog.shadow / 4.0]);
        }
    }

    if let Some(fallback_r) = default_radius {
        let r = if dialog.corner_radius > 0.0 {
            dialog.corner_radius
        } else {
            fallback_r
        };
        style = style.corner_radius(Radius::Px(r));
    }

    style
}

// =============================================================================
// Shared Control, Display & Chrome Widget Builders
// =============================================================================

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_button(
    text: &str,
    variant: ButtonVariant,
    icon_name: Option<&str>,
    style: &NodeStyle,
    ctx: &SharedWidgetCtx<'_>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
) -> View {
    let theme = ctx.theme;
    let ui_variant = if is_active_route {
        UiButtonVariant::Primary
    } else {
        match variant {
            ButtonVariant::Primary => UiButtonVariant::Primary,
            ButtonVariant::Secondary => UiButtonVariant::Secondary,
            ButtonVariant::Ghost => UiButtonVariant::Ghost,
            ButtonVariant::Danger => UiButtonVariant::Danger,
        }
    };
    let resolved_icon = icon_name
        .filter(|s| !s.trim().is_empty())
        .and_then(|name| ctx.assets.borrow().icons.resolve(name));
    let mut b = widgets::button(text)
        .variant(ui_variant)
        .theme(theme)
        .shortcut_opt(shortcut_hint);
    if let Some(ref res) = resolved_icon
        && let Some(src) = res.as_icon_source()
    {
        b = b.icon(src);
    } else if let Some(name) = icon_name.filter(|s| !s.trim().is_empty())
        && resolved_icon.is_none()
    {
        b = b.icon(widgets::IconSource::glyph(
            name.chars().next().unwrap_or('\u{2022}'),
        ));
    }
    if let Some(ts) = resolved_text(style, theme) {
        b = b.font_size(ts.size).font_weight(ts.weight);
    } else if let Some(size) = style.font_size {
        b = b.font_size(size);
    }
    if let Some(DescFontWeight::Bold) = style.font_weight {
        b = b.font_weight(FontWeight::Bold);
    }
    if ctx.mode == WidgetRenderMode::LivePreview && matches!(style.disabled, Some(true)) {
        b = b.disabled(true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(ref res) = resolved_icon
        && res.as_icon_source().is_none()
    {
        let tc = theme.colors();
        let (bg, fg, border_col) = match variant {
            ButtonVariant::Primary => (tc.primary, Color::WHITE, tc.primary),
            ButtonVariant::Danger => (tc.error, Color::WHITE, tc.error),
            ButtonVariant::Secondary => (tc.surface_elevated, tc.text, tc.border),
            ButtonVariant::Ghost => (Color::TRANSPARENT, tc.text, Color::TRANSPARENT),
        };
        let fsize = style
            .font_size
            .or_else(|| resolved_text(style, theme).map(|t| t.size))
            .unwrap_or(13.0);
        let mut style_box = Style::new()
            .row()
            .align(AlignItems::Center)
            .justify(JustifyContent::Center)
            .padding_vh(Space::Px(6.0), Space::Px(12.0))
            .background(bg)
            .border(1.0, border_col)
            .corner_radius(Radius::Md);
        if ctx.mode == WidgetRenderMode::LivePreview && !matches!(style.disabled, Some(true)) {
            style_box = style_box.cursor(CursorStyle::Pointer);
        }
        let mut view =
            View::new()
                .style(style_box)
                .child(crate::assets::render_button_with_dynamic_icon(
                    text, res, fg, fsize,
                ));
        if ctx.mode == WidgetRenderMode::LivePreview {
            view = view.role(Role::Button).label(text);
            if is_active_route {
                view = view.a11y_checked(true);
            }
        }
        return view;
    }

    let view = b.build();
    if ctx.mode == WidgetRenderMode::LivePreview && is_active_route {
        view.a11y_checked(true)
    } else {
        view
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_icon_button(
    icon_name: &str,
    lbl: &str,
    size: Option<f32>,
    ctx: &SharedWidgetCtx<'_>,
    is_active_route: bool,
    suppress_builtin_tooltip: bool,
) -> View {
    let theme = ctx.theme;
    let sz = size.unwrap_or(20.0);
    let resolved = ctx.assets.borrow().icons.resolve(icon_name);
    if let Some(ref res) = resolved
        && res.as_icon_source().is_none()
    {
        let pad = (sz * 0.25).max(4.0);
        let total = sz + pad * 2.0;
        let mut s = Style::new()
            .size(total, total)
            .corner_radius(Radius::Px(total * 0.25))
            .justify(JustifyContent::Center)
            .align(AlignItems::Center);
        if ctx.mode == WidgetRenderMode::LivePreview {
            s = s.cursor(CursorStyle::Pointer);
        }
        let mut view = View::new()
            .style(s)
            .child(crate::assets::render_resolved_icon(
                res,
                sz,
                theme.colors().text,
            ));
        if ctx.mode == WidgetRenderMode::LivePreview {
            view = view.role(Role::Button).label(lbl);
        }
        return view;
    }

    let source = resolved
        .as_ref()
        .and_then(|r| r.as_icon_source())
        .unwrap_or_else(|| {
            widgets::IconSource::glyph(icon_name.chars().next().unwrap_or('\u{2022}'))
        });
    let mut ib = widgets::icon_button(source, lbl)
        .size(sz)
        .theme(theme)
        .active(is_active_route);
    if suppress_builtin_tooltip {
        ib = ib.no_tooltip();
    }
    ib.build()
}

pub(crate) fn render_color_picker(
    hsv_signal: Option<&Signal<Hsv>>,
    on_change: Option<Rc<dyn Fn()>>,
    theme: &dyn Theme,
) -> View {
    let mut cp = match hsv_signal {
        Some(sig) => widgets::color_picker(sig).theme(theme),
        None => widgets::color_picker_static(Color::WHITE).theme(theme),
    };
    if let Some(cb) = on_change {
        cp = cp.on_change(move |_| cb());
    }
    cp.build()
}

/// Parses an optional ISO date string (`YYYY-MM-DD`) stored on a `Widget::DatePicker`
/// or `Widget::Calendar` node.
pub(crate) fn parse_optional_date(raw: Option<&str>) -> Option<CivilDate> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(CivilDate::parse_flexible)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_date_picker_static(
    value: Option<&str>,
    placeholder: &str,
    editable: bool,
    clearable: bool,
    show_today: bool,
    monday_first: bool,
    calendar_system: Option<crate::description::BuilderCalendarSystem>,
    min_date: Option<&str>,
    max_date: Option<&str>,
    validation: Option<lumina_ui::ValidationResult>,
    a11y_label: Option<&str>,
    theme: &dyn Theme,
) -> View {
    let state = DatePickerState::new(parse_optional_date(value));
    let mut dp = widgets::date_picker(&state)
        .editable(editable)
        .clearable(clearable)
        .show_today(show_today)
        .theme(theme);
    if !placeholder.is_empty() {
        dp = dp.placeholder(placeholder);
    }
    if let Some(lbl) = a11y_label {
        dp = dp.label(lbl);
    }
    if monday_first {
        dp = dp.week_start(Weekday::Monday);
    }
    if let Some(sys) = calendar_system {
        dp = dp.calendar_system(sys.to_ui());
    }
    if let Some(min) = parse_optional_date(min_date) {
        dp = dp.min_date(min);
    }
    if let Some(max) = parse_optional_date(max_date) {
        dp = dp.max_date(max);
    }
    if let Some(v) = validation {
        dp = dp.validation(v);
    }
    dp.build()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_calendar_static(
    value: Option<&str>,
    range_mode: bool,
    range_end: Option<&str>,
    show_today: bool,
    show_clear: bool,
    monday_first: bool,
    calendar_system: Option<crate::description::BuilderCalendarSystem>,
    min_date: Option<&str>,
    max_date: Option<&str>,
    a11y_label: Option<&str>,
    theme: &dyn Theme,
) -> View {
    let start = parse_optional_date(value);
    let end = parse_optional_date(range_end);
    let state = if range_mode {
        CalendarState::range(start, end)
    } else {
        CalendarState::new(start)
    };
    let mut cal = widgets::calendar(&state)
        .show_today(show_today)
        .show_clear(show_clear)
        .theme(theme);
    if let Some(lbl) = a11y_label {
        cal = cal.label(lbl);
    }
    if monday_first {
        cal = cal.week_start(Weekday::Monday);
    }
    if let Some(sys) = calendar_system {
        cal = cal.calendar_system(sys.to_ui());
    }
    if let Some(min) = parse_optional_date(min_date) {
        cal = cal.min_date(min);
    }
    if let Some(max) = parse_optional_date(max_date) {
        cal = cal.max_date(max);
    }
    cal.build()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_combobox_static(
    options: &[String],
    selected: Option<usize>,
    placeholder: &str,
    allow_custom: bool,
    clearable: bool,
    multiple: bool,
    selected_indices: &[usize],
    chip_wrap: bool,
    max_visible_chips: Option<usize>,
    width: Option<f32>,
    validation: Option<lumina_ui::ValidationResult>,
    a11y_label: Option<&str>,
    theme: &dyn Theme,
) -> View {
    if multiple {
        let selected_labels: Vec<&str> = selected_indices
            .iter()
            .filter_map(|&i| options.get(i).map(String::as_str))
            .collect();
        let chip_mode = if chip_wrap {
            widgets::MultiComboboxChipMode::Wrap
        } else {
            widgets::MultiComboboxChipMode::SingleLineOverflow
        };
        let ph = if placeholder.is_empty() {
            "Search\u{2026}"
        } else {
            placeholder
        };
        let v = widgets::multi_combobox_static(
            &selected_labels,
            ph,
            chip_mode,
            max_visible_chips,
            clearable,
            width.unwrap_or(220.0),
            theme,
        );
        return match a11y_label {
            Some(lbl) => v.label(lbl),
            None => v,
        };
    }

    let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
    let mut cb = widgets::combobox_static(&option_refs, selected)
        .allow_custom(allow_custom)
        .clearable(clearable)
        .theme(theme);
    if !placeholder.is_empty() {
        cb = cb.placeholder(placeholder);
    }
    if let Some(lbl) = a11y_label {
        cb = cb.label(lbl);
    }
    if let Some(v) = validation {
        cb = cb.validation(v);
    }
    cb.build()
}

pub(crate) fn render_label(
    text: &str,
    style: &NodeStyle,
    theme: &dyn Theme,
    tokens: &ResolvedTokens,
) -> View {
    let mut l = label(text).theme(theme);
    if let Some(ts) = resolved_text(style, theme) {
        l = l.typography(ts);
    } else if let Some(size) = style.font_size {
        l = l.font_size(size);
    }
    if let Some(w) = style.font_weight {
        l = l.weight(match w {
            DescFontWeight::Normal => FontWeight::Normal,
            DescFontWeight::Bold => FontWeight::Bold,
        });
    }
    if let Some(ls) = style.letter_spacing {
        l = l.letter_spacing(ls);
    }
    if style.monospace == Some(true) {
        l = l.monospace();
    }
    if style.tabular_nums == Some(true) {
        l = l.tabular_nums();
    }
    if let Some(vars) = style.resolved_font_variations() {
        l = l.font_variations(vars);
    }
    let color = style
        .text_color
        .as_ref()
        .and_then(|c| c.resolve(tokens))
        .unwrap_or(theme.colors().text);
    l.color(color).build()
}

pub(crate) fn render_badge(
    text: &str,
    variant: BadgeVariant,
    style: &NodeStyle,
    theme: &dyn Theme,
) -> View {
    let ui_variant = match variant {
        BadgeVariant::Default => widgets::BadgeVariant::Default,
        BadgeVariant::Success => widgets::BadgeVariant::Success,
        BadgeVariant::Warning => widgets::BadgeVariant::Warning,
        BadgeVariant::Error => widgets::BadgeVariant::Error,
    };
    let mut b = widgets::badge(text).variant(ui_variant).theme(theme);
    if let Some(ts) = resolved_text(style, theme) {
        b = b.font_size(ts.size).font_weight(ts.weight);
    } else if let Some(size) = style.font_size {
        b = b.font_size(size);
    }
    if let Some(DescFontWeight::Bold) = style.font_weight {
        b = b.font_weight(FontWeight::Bold);
    }
    b.build()
}

pub(crate) fn render_chip(
    text: &str,
    selected: bool,
    style: &NodeStyle,
    theme: &dyn Theme,
) -> View {
    let mut c = widgets::chip(text).selected(selected).theme(theme);
    if let Some(ts) = resolved_text(style, theme) {
        c = c.font_size(ts.size).font_weight(ts.weight);
    } else if let Some(size) = style.font_size {
        c = c.font_size(size);
    }
    if let Some(DescFontWeight::Bold) = style.font_weight {
        c = c.font_weight(FontWeight::Bold);
    }
    c.build()
}

pub(crate) fn render_progress_bar(
    value: f32,
    lbl: Option<&str>,
    indeterminate: bool,
    theme: &dyn Theme,
) -> View {
    let mut pb = widgets::progress_bar(value)
        .indeterminate(indeterminate)
        .theme(theme);
    if let Some(l) = lbl {
        pb = pb.label(l);
    }
    pb.build()
}

pub(crate) fn render_alert(
    message: &str,
    title: Option<&str>,
    variant: crate::description::AlertVariant,
    theme: &dyn Theme,
) -> View {
    let mut a = match title.map(str::trim).filter(|s| !s.is_empty()) {
        Some(t) => widgets::alert(t).detail(message),
        None => widgets::alert(message),
    };
    a = a.variant(variant.to_ui()).theme(theme);
    a.build()
}

pub(crate) fn render_empty_state(
    title: &str,
    description: Option<&str>,
    icon_name: Option<&str>,
    action_label: Option<&str>,
    shared: &SharedWidgetCtx<'_>,
    on_action: Option<std::rc::Rc<dyn Fn()>>,
) -> View {
    let mut es = widgets::empty_state(title);
    if let Some(desc) = description.map(str::trim).filter(|s| !s.is_empty()) {
        es = es.description(desc);
    }
    if let Some(name) = icon_name.map(str::trim).filter(|s| !s.is_empty())
        && let Some(src) = resolve_icon_source(name, shared)
    {
        es = es.icon(src);
    }
    if let Some(lbl) = action_label.map(str::trim).filter(|s| !s.is_empty()) {
        let cb = on_action.unwrap_or_else(|| std::rc::Rc::new(|| {}));
        es = es.action(lbl, move || cb());
    }
    es.build()
}

pub(crate) fn render_error_state(
    title: &str,
    description: Option<&str>,
    retry_label: Option<&str>,
    _theme: &dyn Theme,
    on_retry: Option<std::rc::Rc<dyn Fn()>>,
) -> View {
    let mut es = widgets::error_state(title);
    if let Some(desc) = description.map(str::trim).filter(|s| !s.is_empty()) {
        es = es.description(desc);
    }
    if let Some(lbl) = retry_label.map(str::trim).filter(|s| !s.is_empty()) {
        let cb = on_retry.unwrap_or_else(|| std::rc::Rc::new(|| {}));
        es = es.retry(lbl, move || cb());
    }
    es.build()
}

pub(crate) fn render_skeleton(
    lines: usize,
    shape: crate::description::SkeletonShape,
    _theme: &dyn Theme,
) -> View {
    use crate::description::SkeletonShape;
    match shape {
        SkeletonShape::Lines => widgets::skeleton().lines(lines.clamp(1, 12)).build(),
        SkeletonShape::Block => widgets::skeleton_block(200.0, 96.0),
        SkeletonShape::Circle => widgets::skeleton_circle(48.0),
    }
}

pub(crate) fn resolve_icon_source(
    name: &str,
    shared: &SharedWidgetCtx<'_>,
) -> Option<widgets::IconSource> {
    let store = shared.assets.borrow();
    store
        .icons
        .resolve(name)
        .and_then(|resolved| resolved.as_icon_source())
}

pub(crate) fn render_spinner(size: Option<f32>, lbl: Option<&str>, theme: &dyn Theme) -> View {
    let mut s = widgets::spinner().theme(theme);
    if let Some(sz) = size {
        s = s.size(sz);
    }
    if let Some(l) = lbl {
        s = s.label(l);
    }
    s.build()
}

pub(crate) fn render_rich_label(
    text: &str,
    style: &NodeStyle,
    theme: &dyn Theme,
    tokens: &ResolvedTokens,
) -> View {
    let rt = lumina::RichText::new().text(text);
    let mut rl = widgets::rich_label(rt).theme(theme);
    if let Some(tier) = style.text_tier {
        rl = rl.tier(tier.into());
    }
    if let Some(size) = style.font_size {
        rl = rl.font_size(size);
    }
    if let Some(ls) = style.letter_spacing {
        rl = rl.letter_spacing(ls);
    }
    if style.monospace == Some(true) {
        rl = rl.monospace();
    }
    if style.tabular_nums == Some(true) {
        rl = rl.tabular_nums();
    }
    if let Some(vars) = style.resolved_font_variations() {
        rl = rl.font_variations(vars);
    }
    if let Some(color) = style.text_color.as_ref().and_then(|c| c.resolve(tokens)) {
        rl = rl.color(color);
    }
    rl.build()
}

pub(crate) fn render_icon(
    name: &str,
    size: Option<f32>,
    color: Option<&ColorValue>,
    ctx: &SharedWidgetCtx<'_>,
) -> View {
    let sz = size.unwrap_or(24.0);
    let tint = color
        .and_then(|c| c.resolve(ctx.tokens))
        .unwrap_or(ctx.theme.colors().text);
    let store = ctx.assets.borrow();
    crate::assets::render_icon_by_name(&store.icons, name, sz, tint)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_image(
    source: &str,
    fit: Option<ImageFit>,
    alt: &str,
    tint: Option<&ColorValue>,
    corner_radius: Option<f32>,
    playback: crate::assets::ImagePlayback,
    style: &NodeStyle,
    ctx: &SharedWidgetCtx<'_>,
) -> View {
    #[cfg(not(target_arch = "wasm32"))]
    let status = ctx.assets.borrow_mut().load_image(source, ctx.project_dir);
    #[cfg(target_arch = "wasm32")]
    let status = ctx.assets.borrow_mut().load_image(source);
    let sizing = match ctx.mode {
        WidgetRenderMode::StaticCanvas => ImageBoxSizing::for_canvas_node(style, &status),
        WidgetRenderMode::LivePreview => ImageBoxSizing::for_preview_node(style, &status),
    };
    crate::assets::render_image_view_with_tokens(
        &status,
        source,
        alt,
        fit,
        tint,
        corner_radius,
        playback,
        sizing,
        ctx.theme,
        Some(ctx.tokens),
    )
}

pub(crate) fn render_menu(
    items: &[String],
    item_icons: &[Option<String>],
    ctx: &SharedWidgetCtx<'_>,
    shortcut_hint: Option<lumina::Shortcut>,
    on_select: Option<Rc<dyn Fn()>>,
) -> View {
    let store = ctx.assets.borrow();
    let entries: Vec<MenuEntry> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let mut entry = menu_item(item);
            if let Some(icon_name) = item_icons
                .get(i)
                .and_then(|o| o.as_deref())
                .filter(|s| !s.trim().is_empty())
                && let Some(src) = store
                    .icons
                    .resolve(icon_name)
                    .and_then(|r| r.as_icon_source())
            {
                entry = entry.icon(src);
            }
            if let Some(ref cb) = on_select {
                entry = entry.action(clone!([cb], move || cb()));
            }
            if i == 0
                && let Some(ref sc) = shortcut_hint
            {
                entry = entry.shortcut(sc.clone());
            }
            entry.into()
        })
        .collect();
    menu(entries).theme(ctx.theme).build()
}

pub(crate) fn render_menu_bar(labels: &[String], theme: &dyn Theme) -> View {
    let bar_items: Vec<widgets::MenuBarItem> = labels
        .iter()
        .map(|l| widgets::menu_bar_item(l, vec![]))
        .collect();
    widgets::menu_bar(bar_items).theme(theme).build()
}

pub(crate) fn render_custom(type_name: &str, style: &NodeStyle, ctx: &SharedWidgetCtx<'_>) -> View {
    let manifest_info = ctx.custom_widgets.and_then(|reg| {
        let reg = reg.borrow();
        reg.get(type_name).map(|m| (true, m.preview.clone()))
    });
    let (is_manifested, preview_path) = match manifest_info {
        Some((m, p)) => (m, p),
        None => (false, None),
    };
    if let Some(rel_path) = preview_path.as_deref().filter(|s| !s.trim().is_empty()) {
        #[cfg(not(target_arch = "wasm32"))]
        let status = ctx
            .assets
            .borrow_mut()
            .load_image(rel_path, ctx.project_dir);
        #[cfg(target_arch = "wasm32")]
        let status = ctx.assets.borrow_mut().load_image(rel_path);
        if matches!(status, ImageAssetStatus::Loaded(_)) {
            let sizing = match ctx.mode {
                WidgetRenderMode::StaticCanvas => ImageBoxSizing::for_canvas_node(style, &status),
                WidgetRenderMode::LivePreview => ImageBoxSizing::for_preview_node(style, &status),
            };
            return crate::assets::render_image_view(
                &status,
                rel_path,
                type_name,
                Some(ImageFit::Contain),
                None,
                None,
                crate::assets::ImagePlayback::default(),
                sizing,
                ctx.theme,
            );
        }
    }
    let subtitle = if is_manifested {
        "Custom Widget"
    } else {
        "Slot"
    };
    View::new()
        .style(
            Style::new()
                .min_width(120.0)
                .min_height(48.0)
                .padding_vh(Space::Px(8.0), Space::Px(12.0))
                .background(ctx.theme.colors().surface)
                .border(1.0, ctx.theme.colors().border)
                .corner_radius(Radius::Px(6.0))
                .column()
                .align(AlignItems::Center)
                .justify(JustifyContent::Center)
                .gap(Space::Px(2.0)),
        )
        .children(vec![
            label(type_name)
                .font_size(12.0)
                .weight(FontWeight::SemiBold)
                .color(ctx.theme.colors().text)
                .build(),
            label(subtitle)
                .font_size(10.0)
                .color(ctx.theme.colors().text_tertiary)
                .build(),
        ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::description::TableColumnDef;
    use std::collections::BTreeMap;

    fn all_widget_samples() -> Vec<Widget> {
        vec![
            Widget::VStack { gap: Some(8.0) },
            Widget::HStack { gap: Some(8.0) },
            Widget::ZStack,
            Widget::Spacer {
                min_size: Some(12.0),
            },
            Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            },
            Widget::Divider {
                vertical: true,
                thickness: Some(2.0),
                color: None,
            },
            Widget::RouteOutlet,
            Widget::ScrollView,
            Widget::SplitView {
                ratio: 0.4,
                vertical: false,
            },
            Widget::Panel { glass: None },
            Widget::Button {
                text: "Save".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            },
            Widget::Checkbox {
                label: "Agree".into(),
                checked: true,
            },
            Widget::Toggle {
                label: "Dark".into(),
                on: false,
            },
            Widget::RadioGroup {
                options: vec!["A".into(), "B".into()],
                selected: 0,
            },
            Widget::SegmentedControl {
                options: vec!["Day".into(), "Week".into()],
                selected: 0,
                full_width: false,
                label: None,
                option_icons: Vec::new(),
                icon_only: false,
            },
            Widget::Slider {
                min: 0.0,
                max: 100.0,
                value: 50.0,
                step: None,
            },
            Widget::TextInput {
                placeholder: "Name".into(),
                value: String::new(),
                spellcheck: false,
                password: false,
                reveal_toggle: false,
                clearable: false,
                leading_icon: None,
            },
            Widget::TextArea {
                placeholder: "Notes".into(),
                value: String::new(),
                rows: Some(3),
                spellcheck: false,
            },
            Widget::NumberInput {
                value: 1.0,
                min: None,
                max: None,
                step: None,
                precision: None,
            },
            Widget::ColorPicker,
            Widget::Select {
                options: vec!["One".into()],
                selected: None,
                placeholder: "Pick".into(),
            },
            Widget::Combobox {
                options: vec!["One".into(), "Two".into()],
                selected: Some(0),
                placeholder: "Search".into(),
                allow_custom: false,
                clearable: true,
                multiple: false,
                selected_indices: Vec::new(),
                chip_wrap: false,
                max_visible_chips: None,
            },
            Widget::Combobox {
                options: vec!["One".into(), "Two".into(), "Three".into()],
                selected: None,
                placeholder: "Skills".into(),
                allow_custom: true,
                clearable: true,
                multiple: true,
                selected_indices: vec![0, 1],
                chip_wrap: false,
                max_visible_chips: None,
            },
            Widget::Label {
                text: "Hello".into(),
            },
            Widget::Image {
                source: String::new(),
                fit: None,
                alt: "Alt".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            },
            Widget::Icon {
                name: "star".into(),
                size: None,
                color: None,
            },
            Widget::Tabs {
                labels: vec!["One".into(), "Two".into()],
                active: 0,
            },
            Widget::ProgressBar {
                value: 0.5,
                label: Some("50%".into()),
                indeterminate: false,
            },
            Widget::Badge {
                text: "New".into(),
                variant: BadgeVariant::Default,
            },
            Widget::Chip {
                text: "Tag".into(),
                selected: false,
            },
            Widget::Table {
                columns: vec![TableColumnDef::new("Col", 100.0)],
                row_count: 2,
                striped: false,
            },
            Widget::TreeView {
                items: vec!["Root".into()],
                item_icons: Vec::new(),
            },
            Widget::ListView {
                items: vec!["Item".into()],
            },
            Widget::Breadcrumb {
                segments: vec!["Home".into(), "Settings".into()],
                separator: None,
            },
            Widget::MenuBar {
                labels: vec!["File".into()],
            },
            Widget::Spinner {
                size: None,
                label: None,
            },
            Widget::Alert {
                message: "Saved".into(),
                title: Some("Notice".into()),
                variant: crate::description::AlertVariant::Success,
            },
            Widget::EmptyState {
                title: "Empty".into(),
                description: Some("No items yet".into()),
                icon: None,
                action_label: Some("Create".into()),
            },
            Widget::ErrorState {
                title: "Failed".into(),
                description: Some("Retry later".into()),
                retry_label: Some("Retry".into()),
            },
            Widget::Skeleton {
                lines: 3,
                shape: crate::description::SkeletonShape::Lines,
            },
            Widget::RichLabel {
                text: "Rich".into(),
            },
            Widget::IconButton {
                icon: "plus".into(),
                label: "Add".into(),
                size: None,
            },
            Widget::Menu {
                items: vec!["Open".into()],
                item_icons: Vec::new(),
            },
            Widget::Toolbar,
            Widget::StatusBar,
            Widget::Custom {
                type_name: "Chart".into(),
                properties: BTreeMap::new(),
            },
        ]
    }

    fn view_style(view: View) -> Style {
        let id = view.id();
        let tree = lumina::ViewTree::new(view).expect("view tree");
        tree.get_style(id).expect("root style").clone()
    }

    #[test]
    fn canvas_and_preview_outer_layout_parity_all_widgets() {
        let tokens = ResolvedTokens::default();
        let default_style = NodeStyle::default();
        let explicit_style = NodeStyle {
            width: Some(Dimension::Px(220.0)),
            height: Some(Dimension::Px(48.0)),
            min_width: Some(Dimension::Px(80.0)),
            min_height: Some(Dimension::Px(24.0)),
            max_width: Some(Dimension::Px(400.0)),
            max_height: Some(Dimension::Px(200.0)),
            flex_grow: Some(2.0),
            flex_shrink: Some(0.0),
            flex_basis: Some(Dimension::Px(120.0)),
            ..NodeStyle::default()
        };

        for widget in all_widget_samples() {
            for is_root in [false, true] {
                for node_style in [&default_style, &explicit_style] {
                    let canvas_style = outer_wrapper_style(&widget, node_style, is_root, &tokens);
                    let preview_view = apply_outer_layout_style(
                        View::new(),
                        &widget,
                        node_style,
                        is_root,
                        &tokens,
                    );
                    let preview_style = view_style(preview_view);

                    assert_eq!(
                        preview_style.width,
                        canvas_style.width,
                        "width mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.height,
                        canvas_style.height,
                        "height mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.min_width,
                        canvas_style.min_width,
                        "min_width mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.min_height,
                        canvas_style.min_height,
                        "min_height mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.max_width,
                        canvas_style.max_width,
                        "max_width mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.max_height,
                        canvas_style.max_height,
                        "max_height mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.flex_grow,
                        canvas_style.flex_grow,
                        "flex_grow mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.flex_shrink,
                        canvas_style.flex_shrink,
                        "flex_shrink mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.flex_basis,
                        canvas_style.flex_basis,
                        "flex_basis mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                    assert_eq!(
                        preview_style.overflow,
                        canvas_style.overflow,
                        "overflow mismatch for {:?} (is_root={is_root})",
                        widget.type_name()
                    );
                }
            }
        }
    }

    #[test]
    fn preview_outer_layout_fixes_previously_missing_six_widgets() {
        let tokens = ResolvedTokens::default();
        let empty = NodeStyle::default();

        let cp = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::ColorPicker,
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(cp.width, Dimension::Percent(100.0));

        let split = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::SplitView {
                ratio: 0.5,
                vertical: false,
            },
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(split.width, Dimension::Percent(100.0));
        assert_eq!(split.height, Dimension::Percent(100.0));

        let tb = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::Toolbar,
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(tb.width, Dimension::Percent(100.0));
        assert_eq!(tb.flex_shrink, 0.0);

        let sb = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::StatusBar,
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(sb.width, Dimension::Percent(100.0));
        assert_eq!(sb.flex_shrink, 0.0);

        let hdiv = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            },
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(hdiv.width, Dimension::Percent(100.0));
        assert_eq!(hdiv.flex_shrink, 0.0);

        let vdiv = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::Divider {
                vertical: true,
                thickness: None,
                color: None,
            },
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(vdiv.height, Dimension::Percent(100.0));
        assert_eq!(vdiv.flex_shrink, 0.0);

        let outlet = view_style(apply_outer_layout_style(
            View::new(),
            &Widget::RouteOutlet,
            &empty,
            false,
            &tokens,
        ));
        assert_eq!(outlet.flex_grow, 1.0);
        assert_eq!(outlet.min_height, Dimension::Px(120.0));
    }
}
