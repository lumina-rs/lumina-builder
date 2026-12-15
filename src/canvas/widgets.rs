//! Individual widget rendering, repeater previews, and common `NodeStyle` application.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

use lumina::{
    AlignItems, Color, Dimension, EventResult, FontWeight, JustifyContent, Overflow, Signal,
    StrokePattern, Style, View,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack, zstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, Theme};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, MenuEntry, NumberInputState, TextFieldState, menu,
    menu_item,
};

use crate::description::{
    BadgeVariant, ButtonVariant, FontWeight as DescFontWeight, NodeStyle, ResponsiveSizeClass,
    Widget, WidgetNode,
};

use super::render::{RenderContext, RepeaterSampleCtx, build_node_widget};

// =============================================================================
// Widget Rendering
// =============================================================================

/// What a hidden node draws: nothing, in no space.
#[inline(never)]
pub(super) fn hidden_node_view() -> View {
    View::new().style(Style::new().size(0.0, 0.0))
}

/// Renders a non-interactive preview subtree for repeater copies without
/// selection wrappers, outlines, handles, or pointer handlers.
///
/// Iterative post-order so a repeater wrapping a maximally deep subtree keeps
/// O(1) stack usage.
pub(super) fn render_preview_subtree(
    root: &WidgetNode,
    ctx: &RenderContext<'_>,
    repeater_ctx: Option<RepeaterSampleCtx<'_>>,
) -> View {
    struct Frame<'a> {
        node: &'a WidgetNode,
        next_child: usize,
        child_views: Vec<View>,
        repeater_ctx: Option<RepeaterSampleCtx<'a>>,
        control_size: lumina_ui::ControlSize,
    }

    let root_control_size = root
        .effective_style(ctx.size_class)
        .control_size
        .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());
    let mut current = Frame {
        node: root,
        next_child: 0,
        child_views: Vec::with_capacity(root.children.len()),
        repeater_ctx,
        control_size: root_control_size,
    };
    let mut parents: Vec<Frame<'_>> = Vec::new();

    loop {
        if current.next_child == 0 && current.node.is_hidden_at(ctx.size_class) {
            let view = hidden_node_view();
            if let Some(mut parent) = parents.pop() {
                parent.child_views.push(view);
                current = parent;
                continue;
            }
            return view;
        }

        if current.next_child < current.node.children.len() {
            let child = &current.node.children[current.next_child];
            current.next_child += 1;
            let child_rctx = if let Some(rep) = &current.node.repeater {
                Some(RepeaterSampleCtx {
                    item_var: &rep.item_var,
                    sample: rep.sample_item(0),
                    copy_index: 0,
                })
            } else {
                current.repeater_ctx
            };
            let child_control_size = child
                .effective_style(ctx.size_class)
                .control_size
                .map_or(current.control_size, |c| c.to_ui());
            let next = Frame {
                node: child,
                next_child: 0,
                child_views: Vec::with_capacity(child.children.len()),
                repeater_ctx: child_rctx,
                control_size: child_control_size,
            };
            parents.push(std::mem::replace(&mut current, next));
            continue;
        }

        let control_size = current.control_size;
        let view = lumina_ui::with_control_size(control_size, || {
            build_preview_node(current.node, current.child_views, ctx, current.repeater_ctx)
        });
        if let Some(mut parent) = parents.pop() {
            parent.child_views.push(view);
            current = parent;
        } else {
            return view;
        }
    }
}

#[inline(never)]
fn build_preview_node(
    node: &WidgetNode,
    child_views: Vec<View>,
    ctx: &RenderContext<'_>,
    repeater_ctx: Option<RepeaterSampleCtx<'_>>,
) -> View {
    let widget_view = build_node_widget(node, child_views, ctx, false, repeater_ctx);
    let wrapped = wrap_preview_node(node, widget_view, ctx.size_class, ctx.tokens);
    if repeater_ctx.is_none() {
        wrapped.key(format!("preview-node-{}", node.id.0))
    } else {
        wrapped
    }
}

#[inline(never)]
fn wrap_preview_node(
    node: &WidgetNode,
    widget_view: View,
    size_class: ResponsiveSizeClass,
    tokens: &crate::tokens::ResolvedTokens,
) -> View {
    let eff_widget = node.effective_widget(size_class);
    let eff_style = node.effective_style(size_class);
    let mut style = wrapper_layout_style(&eff_widget, &eff_style, false, tokens);
    style.inert = true;
    View::new().style(style).child(widget_view)
}

/// One faded copy of a repeater's template child, the `copy`th after the
/// template itself. Clicking any preview copy selects the template node (§1.13).
#[inline(never)]
pub(super) fn preview_copy_view(
    child: &WidgetNode,
    copy: usize,
    ctx: &RenderContext<'_>,
    repeater_ctx: RepeaterSampleCtx<'_>,
    selection: Option<&Signal<HashSet<String>>>,
) -> View {
    let mut view = render_preview_subtree(child, ctx, Some(repeater_ctx))
        .key(format!("rep-{}-{}", copy - 1, child.id.0))
        .with_style(|mut s| {
            // Use `subtree_opacity` (not `opacity`) so the entire preview copy
            // subtree — text, badges, borders, controls — dims uniformly.
            s.subtree_opacity = 0.6;
            if selection.is_some() {
                s.inert = false;
            }
            s
        });
    if let Some(sel) = selection {
        let sel = sel.clone();
        let template_id = child.id.0.clone();
        view = view.on_click_event(move |_| {
            sel.set(HashSet::from([template_id.clone()]));
            EventResult::Consume
        });
    }
    view
}

/// Computes the outer layout/flex style for a canvas selection wrapper so the
/// node participates in its parent container identically to the exported app.
///
/// Without forwarding outer sizing (`width`, `height`, `flex_grow`, `margin`,
/// and intrinsic fill rules for `Spacer`/`Divider`/`Slider`/`ProgressBar`),
/// a bare `View::new()` wrapper breaks `Spacer`, `width: 100%`, and `flex_grow`.
#[inline(never)]
pub(super) fn wrapper_layout_style(
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    tokens: &crate::tokens::ResolvedTokens,
) -> Style {
    let mut s = Style::new();
    s.flex_direction = lumina::FlexDirection::Column;
    s.align_items = lumina::AlignItems::Stretch;

    if is_root {
        s.width = Dimension::Percent(100.0);
        s.height = Dimension::Percent(100.0);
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
        Widget::Divider { vertical, .. } => {
            if *vertical {
                s.height = Dimension::Percent(100.0);
            } else {
                s.width = Dimension::Percent(100.0);
            }
            s.flex_shrink = 0.0;
        }
        Widget::ProgressBar { .. }
        | Widget::Slider { .. }
        | Widget::Table { .. }
        | Widget::ColorPicker => {
            s.width = Dimension::Percent(100.0);
        }
        Widget::ScrollView => {
            s.width = Dimension::Percent(100.0);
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
            s.width = Dimension::Percent(100.0);
            s.height = Dimension::Percent(100.0);
            s.min_width = Dimension::Px(0.0);
            s.min_height = Dimension::Px(0.0);
        }
        Widget::Toolbar | Widget::StatusBar => {
            s.width = Dimension::Percent(100.0);
            s.flex_shrink = 0.0;
        }
        _ => {}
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
        s = s.margin_edges(top, right, bottom, left);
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

    s
}

/// Renders a Widget to a View, with children provided for containers.
///
/// All rendered widgets have pointer events disabled so clicks pass through
/// to the canvas selection layer. Widgets are themed with the project's app
/// theme so they look as they will at runtime, not like Studio chrome.
///
/// Dispatches to small out-of-line helpers per widget category so an
/// unoptimized build does not reserve stack slots for every widget arm at once.
/// Renders a read-only, slightly dimmed shared shell tree around `content`,
/// mounting the live interactive `content` at full opacity inside the shell's
/// [`Widget::RouteOutlet`] slot (§1.1).
pub(super) fn render_shell_frame_around(
    shell_root: &WidgetNode,
    content: View,
    ctx: &RenderContext<'_>,
) -> View {
    let mut outlet_slot = Some(content);
    render_shell_frame_node(shell_root, true, &mut outlet_slot, ctx)
}

fn render_shell_frame_node(
    node: &WidgetNode,
    is_root: bool,
    outlet_slot: &mut Option<View>,
    ctx: &RenderContext<'_>,
) -> View {
    if node.is_hidden_at(ctx.size_class) {
        return hidden_node_view();
    }
    let eff_widget = node.effective_widget(ctx.size_class);
    let eff_style = node.effective_style(ctx.size_class);
    let scoped_size = eff_style
        .control_size
        .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());

    lumina_ui::with_control_size(scoped_size, || {
        if matches!(eff_widget.as_ref(), Widget::RouteOutlet) {
            let mut slot_style = wrapper_layout_style(&eff_widget, &eff_style, is_root, ctx.tokens);
            slot_style.flex_grow = eff_style.flex_grow.unwrap_or(1.0);
            slot_style.min_width = Dimension::Px(0.0);
            slot_style.min_height = Dimension::Px(0.0);
            slot_style.overflow = Overflow::Hidden;
            let child = outlet_slot.take().unwrap_or_default();
            return View::new()
                .key("shell-frame-outlet")
                .style(slot_style)
                .child(child);
        }

        if !node.contains_route_outlet() {
            let mut chrome_style = Style::new().subtree_opacity(0.75);
            chrome_style.inert = true;
            // Preserve intrinsic flex/size participation inside the shell parent.
            let inner = render_preview_subtree(node, ctx, None);
            return inner.with_style(|mut s| {
                s.subtree_opacity = 0.75;
                s.inert = true;
                s
            });
        }

        let child_views: Vec<View> = node
            .children
            .iter()
            .map(|c| render_shell_frame_node(c, false, outlet_slot, ctx))
            .collect();
        let container_view = build_node_widget(node, child_views, ctx, is_root, None);
        let wrapper_style = wrapper_layout_style(&eff_widget, &eff_style, is_root, ctx.tokens);
        View::new()
            .key(format!("shell-frame-{}", node.id.0))
            .style(wrapper_style)
            .child(container_view)
    })
}

#[inline(never)]
pub(super) fn render_widget(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
) -> View {
    render_widget_with_validation(widget, style, children, ctx, None, None, false, None)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn render_widget_with_validation(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
    scroll_key_prefix: Option<&str>,
) -> View {
    if let Some(cs) = style.control_size {
        return lumina_ui::with_control_size(cs.to_ui(), || {
            render_widget_with_validation_inner(
                widget,
                style,
                children,
                ctx,
                validation,
                shortcut_hint,
                is_active_route,
                scroll_key_prefix,
            )
        });
    }
    render_widget_with_validation_inner(
        widget,
        style,
        children,
        ctx,
        validation,
        shortcut_hint,
        is_active_route,
        scroll_key_prefix,
    )
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn render_widget_with_validation_inner(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
    scroll_key_prefix: Option<&str>,
) -> View {
    let theme = ctx.theme;
    let resolved_material = style
        .material
        .as_ref()
        .and_then(|r| r.resolve(ctx.materials, ctx.scheme));
    let view = match widget {
        Widget::VStack { .. }
        | Widget::HStack { .. }
        | Widget::ZStack
        | Widget::Spacer { .. }
        | Widget::Divider { .. }
        | Widget::RouteOutlet
        | Widget::ScrollView
        | Widget::SplitView { .. }
        | Widget::Panel { .. }
        | Widget::Toolbar
        | Widget::StatusBar => render_layout_widget(
            widget,
            style,
            children,
            theme,
            ctx.tokens,
            resolved_material.as_ref(),
            scroll_key_prefix,
        ),

        Widget::Button { .. }
        | Widget::Checkbox { .. }
        | Widget::Toggle { .. }
        | Widget::RadioGroup { .. }
        | Widget::Slider { .. }
        | Widget::TextInput { .. }
        | Widget::TextArea { .. }
        | Widget::NumberInput { .. }
        | Widget::ColorPicker
        | Widget::Select { .. } => render_input_widget(
            widget,
            style,
            ctx,
            validation,
            shortcut_hint,
            is_active_route,
        ),

        Widget::Label { .. }
        | Widget::Image { .. }
        | Widget::Icon { .. }
        | Widget::Tabs { .. }
        | Widget::ProgressBar { .. }
        | Widget::Badge { .. }
        | Widget::Chip { .. }
        | Widget::Spinner { .. }
        | Widget::RichLabel { .. }
        | Widget::IconButton { .. }
        | Widget::Menu { .. }
        | Widget::Breadcrumb { .. }
        | Widget::MenuBar { .. }
        | Widget::Custom { .. } => {
            render_display_and_chrome_widget(widget, style, ctx, shortcut_hint, is_active_route)
        }

        Widget::Table { columns, row_count } => render_table_widget(columns, *row_count, theme),
        Widget::TreeView {
            items, item_icons, ..
        } => render_tree_view_widget(items, item_icons, ctx),
        Widget::ListView { items } => render_list_view_widget(items, theme),
    };

    // Panel already received `resolved_material` via `Panel::material(..)`.
    let apply_material = if matches!(widget, Widget::Panel { .. }) {
        None
    } else {
        resolved_material
    };
    let mut view = apply_node_style(view, style, apply_material, ctx.tokens);
    if is_active_route && !matches!(widget, Widget::Button { .. } | Widget::IconButton { .. }) {
        let active_bg = theme.colors().primary.with_alpha(0.14);
        view = view.with_style(move |s| s.background(active_bg));
    }

    // Container chrome disables only its own pointer hit-testing so user child
    // selection wrappers stay clickable. Leaf widgets hold no user children —
    // every descendant is internal widget chrome (radio options, checkbox boxes,
    // tabs, steppers, slider thumbs, resize grips) and must be inert so hover,
    // click, cursor, and Tab focus never leak into canvas previews.
    let is_container = widget.is_container();
    view.with_style(|mut s| {
        if is_container {
            s.pointer_events = false;
        } else {
            s.inert = true;
        }
        s
    })
}

static FALLBACK_SCROLL_SEQ: AtomicU64 = AtomicU64::new(1);

#[inline(never)]
fn render_layout_widget(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    theme: &dyn Theme,
    tokens: &crate::tokens::ResolvedTokens,
    material: Option<&lumina::Material>,
    scroll_key_prefix: Option<&str>,
) -> View {
    match widget {
        Widget::VStack { gap } => {
            let mut s = vstack(children);
            if let Some(g) = tokens.effective_gap(style, *gap) {
                s = s.gap(Space::Px(g));
            }
            s.build()
        }
        Widget::HStack { gap } => {
            let mut s = hstack(children);
            if let Some(g) = tokens.effective_gap(style, *gap) {
                s = s.gap(Space::Px(g));
            }
            s.build()
        }
        Widget::ZStack => zstack(children).build(),
        Widget::Spacer { min_size } => match min_size {
            Some(min) => spacer().min(*min).into(),
            None => spacer().into(),
        },
        Widget::RouteOutlet => {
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
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => {
            let mut d = if *vertical {
                lumina_ui::layout::Divider::vertical()
            } else {
                divider()
            };
            if let Some(t) = thickness {
                d = d.thickness(*t);
            }
            let resolved_color = color
                .as_ref()
                .and_then(|cv| cv.resolve(tokens))
                .unwrap_or(theme.colors().divider);
            d.color(resolved_color).build()
        }
        Widget::ScrollView => {
            let prefix = scroll_key_prefix.map(str::to_owned).unwrap_or_else(|| {
                let seq = FALLBACK_SCROLL_SEQ.fetch_add(1, Ordering::Relaxed);
                format!("canvas-sv-tmp-{seq}")
            });
            widgets::scroll_view(vstack(children).build())
                .theme(theme)
                .key_prefix(prefix)
                .cache_content(false)
                .build()
        }
        Widget::SplitView { ratio, vertical } => {
            let mut panes = children.into_iter();
            let first = panes.next().unwrap_or_default();
            let mut rest: Vec<View> = panes.collect();
            let second = match rest.len() {
                0 => View::new(),
                1 => rest.remove(0),
                _ => vstack(rest).build(),
            };
            let mut sv = widgets::split_view(first, second)
                .initial_ratio(*ratio)
                .resizable(false)
                .theme(theme);
            if *vertical {
                sv = sv.vertical();
            }
            sv.build()
        }
        Widget::Panel { glass } => {
            let mut p = widgets::panel().theme(theme);
            if let Some(mat) = material {
                p = p.material(mat.clone());
            } else if let Some(blur) = glass {
                p = p.glass(*blur);
            }
            p.build(children)
        }
        Widget::Toolbar => {
            let items = children
                .into_iter()
                .map(widgets::ToolbarItem::custom)
                .collect();
            widgets::toolbar(items).theme(theme).build()
        }
        Widget::StatusBar => widgets::status_bar().left(children).theme(theme).build(),
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_input_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
) -> View {
    let theme = ctx.theme;
    match widget {
        Widget::Button {
            text,
            variant,
            icon: icon_name,
        } => {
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
                .as_deref()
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
            } else if let Some(name) = icon_name.as_deref().filter(|s| !s.trim().is_empty())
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
                return View::new()
                    .style(
                        Style::new()
                            .row()
                            .align(AlignItems::Center)
                            .justify(JustifyContent::Center)
                            .padding_vh(Space::Px(6.0), Space::Px(12.0))
                            .background(bg)
                            .border(1.0, border_col)
                            .corner_radius(Radius::Md),
                    )
                    .child(crate::assets::render_button_with_dynamic_icon(
                        text, res, fg, fsize,
                    ));
            }
            b.build()
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => widgets::checkbox(*checked, lbl).theme(theme).build(),
        Widget::Toggle { label: lbl, on } => {
            let sig = Signal::new(*on);
            widgets::toggle(&sig, lbl).theme(theme).build()
        }
        Widget::RadioGroup { options, selected } => {
            let sig = Signal::new(*selected);
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            widgets::radio_group(&option_refs, &sig)
                .theme(theme)
                .build()
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            let sig = Signal::new(*value);
            let mut s = widgets::slider(&sig).range(*min, *max).theme(theme);
            if let Some(st) = step {
                s = s.step(*st);
            }
            s.build()
        }
        Widget::TextInput { placeholder, value } => {
            let state = TextFieldState::new(value);
            let mut ti = widgets::text_input(&state).theme(theme);
            if !placeholder.is_empty() {
                ti = ti.placeholder(placeholder);
            }
            if let Some(v) = validation {
                ti = ti.validation(v);
            }
            ti.build()
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            let state = TextFieldState::new(value);
            let mut ta = widgets::text_area(&state).theme(theme);
            if !placeholder.is_empty() {
                ta = ta.placeholder(placeholder);
            }
            if let Some(r) = rows {
                ta = ta.rows(*r);
            }
            if let Some(v) = validation {
                ta = ta.validation(v);
            }
            ta.build()
        }
        Widget::NumberInput {
            value,
            min: _,
            max: _,
            step,
            precision,
        } => {
            let state = NumberInputState::new(*value);
            let mut ni = widgets::number_input(&state).theme(theme);
            if let Some(st) = step {
                ni = ni.step(*st);
            }
            if let Some(p) = precision {
                ni = ni.precision(*p);
            }
            if let Some(v) = validation {
                ni = ni.validation(v);
            }
            ni.build()
        }
        Widget::ColorPicker => widgets::color_picker_static(Color::WHITE)
            .theme(theme)
            .build(),
        Widget::Select {
            options,
            selected,
            placeholder: _,
        } => {
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            let mut sel = widgets::select_static(&option_refs, *selected).theme(theme);
            if let Some(v) = validation {
                sel = sel.validation(v);
            }
            sel.build()
        }
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_display_and_chrome_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
) -> View {
    let theme = ctx.theme;
    match widget {
        Widget::Label { text } => {
            let mut l = label(text);
            if let Some(ts) = resolved_text(style, theme) {
                l = l.typography(ts);
            } else if let Some(size) = style.font_size {
                l = l.font_size(size);
            }
            if let Some(DescFontWeight::Bold) = style.font_weight {
                l = l.weight(FontWeight::Bold);
            }
            let color = style
                .text_color
                .as_ref()
                .and_then(|c| c.resolve(ctx.tokens))
                .unwrap_or(theme.colors().text);
            l = l.color(color);
            l.build()
        }
        Widget::Image {
            source,
            fit,
            alt,
            tint,
            corner_radius,
        } => {
            #[cfg(not(target_arch = "wasm32"))]
            let status = ctx.assets.borrow_mut().load_image(source, ctx.project_dir);
            #[cfg(target_arch = "wasm32")]
            let status = ctx.assets.borrow_mut().load_image(source);
            let sizing = crate::assets::ImageBoxSizing::for_canvas_node(style, &status);
            crate::assets::render_image_view_with_tokens(
                &status,
                source,
                alt,
                *fit,
                tint.as_ref(),
                *corner_radius,
                sizing,
                theme,
                Some(ctx.tokens),
            )
        }
        Widget::Icon { name, size, color } => {
            let sz = size.unwrap_or(24.0);
            let tint = color
                .as_ref()
                .and_then(|c| c.resolve(ctx.tokens))
                .unwrap_or(theme.colors().text);
            let store = ctx.assets.borrow();
            crate::assets::render_icon_by_name(&store.icons, name, sz, tint)
        }
        Widget::Tabs { labels, active } => {
            let sig = Signal::new(*active);
            let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            widgets::tabs(&label_refs, &sig).theme(theme).build()
        }
        Widget::ProgressBar { value, label: lbl } => {
            let mut pb = widgets::progress_bar(*value).theme(theme);
            if let Some(l) = lbl {
                pb = pb.label(l);
            }
            pb.build()
        }
        Widget::Badge { text, variant } => {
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
        Widget::Chip { text, selected } => {
            let mut c = widgets::chip(text).selected(*selected).theme(theme);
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
        Widget::Breadcrumb { segments, .. } => {
            let seg_refs: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
            widgets::breadcrumb(&seg_refs).theme(theme).build()
        }
        Widget::MenuBar { labels } => {
            let bar_items: Vec<widgets::MenuBarItem> = labels
                .iter()
                .map(|l| widgets::menu_bar_item(l, vec![]))
                .collect();
            widgets::menu_bar(bar_items).theme(theme).build()
        }
        Widget::Spinner { size, label: lbl } => {
            let mut s = widgets::spinner().theme(theme);
            if let Some(sz) = size {
                s = s.size(*sz);
            }
            if let Some(l) = lbl {
                s = s.label(l);
            }
            s.build()
        }
        Widget::RichLabel { text } => {
            let rt = lumina::RichText::new().text(text);
            widgets::rich_label(rt).theme(theme).build()
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => {
            let sz = size.unwrap_or(20.0);
            let resolved = ctx.assets.borrow().icons.resolve(icon_name);
            if let Some(ref res) = resolved {
                if let Some(src) = res.as_icon_source() {
                    widgets::icon_button(src, lbl)
                        .size(sz)
                        .theme(theme)
                        .active(is_active_route)
                        .build()
                } else {
                    let pad = (sz * 0.25).max(4.0);
                    let total = sz + pad * 2.0;
                    View::new()
                        .style(
                            Style::new()
                                .size(total, total)
                                .corner_radius(Radius::Px(total * 0.25))
                                .justify(JustifyContent::Center)
                                .align(AlignItems::Center),
                        )
                        .child(crate::assets::render_resolved_icon(
                            res,
                            sz,
                            theme.colors().text,
                        ))
                }
            } else {
                let source =
                    widgets::IconSource::glyph(icon_name.chars().next().unwrap_or('\u{2022}'));
                widgets::icon_button(source, lbl)
                    .size(sz)
                    .theme(theme)
                    .build()
            }
        }
        Widget::Menu { items, item_icons } => {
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
                    if i == 0
                        && let Some(ref sc) = shortcut_hint
                    {
                        entry = entry.shortcut(sc.clone());
                    }
                    entry.into()
                })
                .collect();
            menu(entries).theme(theme).build()
        }
        Widget::Custom { type_name, .. } => {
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
                if matches!(status, crate::assets::ImageAssetStatus::Loaded(_)) {
                    let sizing = crate::assets::ImageBoxSizing::for_canvas_node(style, &status);
                    return crate::assets::render_image_view(
                        &status,
                        rel_path,
                        type_name,
                        Some(crate::description::ImageFit::Contain),
                        None,
                        None,
                        sizing,
                        theme,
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
                        .background(theme.colors().surface)
                        .border(1.0, theme.colors().border)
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
                        .color(theme.colors().text)
                        .build(),
                    label(subtitle)
                        .font_size(10.0)
                        .color(theme.colors().text_tertiary)
                        .build(),
                ])
        }
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_table_widget(
    columns: &[crate::description::TableColumnDef],
    row_count: usize,
    theme: &dyn Theme,
) -> View {
    let col_defs: Vec<widgets::TableColumn> = columns
        .iter()
        .map(|c| widgets::TableColumn::new(&c.header, c.width))
        .collect();
    let rows: Vec<usize> = (0..row_count).collect();
    let tc = theme.colors();
    widgets::table(&col_defs, &rows, move |_row, _col, _selected| {
        label("\u{2014}")
            .font_size(11.0)
            .color(tc.text_secondary)
            .build()
    })
    .theme(theme)
    .build()
}

#[inline(never)]
fn render_tree_view_widget(
    items: &[String],
    item_icons: &[Option<String>],
    ctx: &RenderContext<'_>,
) -> View {
    let theme = ctx.theme;
    let store = ctx.assets.borrow();
    let nodes: Vec<widgets::TreeNode<(String, Option<crate::assets::ResolvedIcon>)>> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let icon = item_icons
                .get(i)
                .and_then(|o| o.as_deref())
                .filter(|s| !s.trim().is_empty())
                .and_then(|name| store.icons.resolve(name));
            widgets::TreeNode::leaf(i as u64, (item.clone(), icon))
        })
        .collect();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    widgets::tree_view(&nodes, move |data, _depth, _selected| {
        let lbl = label(data.0.as_str())
            .typography(body)
            .color(tc.text)
            .truncate()
            .build();
        if let Some(ref resolved) = data.1 {
            hstack(vec![
                crate::assets::render_resolved_icon(resolved, 14.0, tc.text_secondary),
                lbl,
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        } else {
            lbl
        }
    })
    .theme(theme)
    .build()
}

#[inline(never)]
fn render_list_view_widget(items: &[String], theme: &dyn Theme) -> View {
    let text_color = theme.colors().text;
    let body = theme.text_style(TextTier::Body);
    let list_items: Vec<widgets::ListItem<String>> = items
        .iter()
        .enumerate()
        .map(|(i, item)| widgets::ListItem::new(i as u64, item.clone()))
        .collect();
    widgets::list_view(
        &widgets::ListState::new(),
        list_items,
        move |data, _selected| {
            label(data.as_str())
                .typography(body)
                .color(text_color)
                .build()
        },
    )
    .viewport_height(120.0)
    .theme(theme)
    .build()
}

/// Minimum editor size for empty container placeholders.
pub(super) const PLACEHOLDER_MIN_SIZE: f32 = 44.0;

/// Placeholder border color — subdued, editor-chrome appearance.
const PLACEHOLDER_BORDER_COLOR: Color = Color::hex(0x888888);

/// Builds a placeholder view for an empty container on the canvas.
///
/// Renders as a dashed-border box with the container type label centered inside.
/// This is purely a design-time affordance — it doesn't exist in the description
/// format and won't appear in exported code.
/// The node's text style when it names a ramp tier: the tier resolved
/// through the designed app's theme, rescaled to an explicit `font_size` if
/// one is set so the override keeps the tier's leading ratio.
pub(crate) fn resolved_text(style: &NodeStyle, theme: &dyn Theme) -> Option<TextMetrics> {
    let tier = style.text_tier?;
    let ts = theme.text_style(tier.into());
    Some(style.font_size.map_or(ts, |size| ts.with_size(size)))
}

#[inline(never)]
pub(super) fn build_empty_container_placeholder(
    type_name: &str,
    is_root: bool,
    theme: &dyn Theme,
) -> View {
    let tc = theme.colors();

    let content = if is_root {
        vstack(vec![
            label("Empty screen")
                .typography(theme.text_style(TextTier::Body))
                .color(tc.text_secondary.with_alpha(0.85))
                .weight(FontWeight::Medium)
                .build(),
            label("Click or drag a widget from the Palette")
                .typography(theme.text_style(TextTier::Caption))
                .color(tc.text_tertiary.with_alpha(0.85))
                .build(),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
    } else {
        label(type_name)
            .font_size(11.0)
            .color(tc.text_secondary.with_alpha(0.6))
            .build()
    };

    View::new()
        .style(
            Style::new()
                .min_width(PLACEHOLDER_MIN_SIZE)
                .min_height(PLACEHOLDER_MIN_SIZE)
                .width_fill()
                .border(1.0, PLACEHOLDER_BORDER_COLOR.with_alpha(0.5))
                .stroke_pattern(StrokePattern::dashed(6.0, 4.0))
                .corner_radius(Radius::Px(6.0))
                .center()
                .padding(Space::Px(8.0))
                .inert(),
        )
        .child(content)
}

/// Applies NodeStyle overrides to a rendered widget view.
///
/// Applies all NodeStyle overrides to a rendered view via `with_style`.
///
/// Covers dimensions, spacing, flex, visual, alignment, and text_color.
/// Font size and font weight are text-level properties applied per-widget
/// in `render_widget`, not here.
/// Applies inner visual and content-box NodeStyle overrides to a rendered
/// widget view. Outer layout/flex properties (`width`, `height`, `min_*`,
/// `max_*`, `flex_grow`, `flex_shrink`, `margin`) live on the selection wrapper
/// via [`wrapper_layout_style`] so widgets participate in flex containers
/// identically to exported apps without double margins or nested percentages.
#[inline(never)]
pub(crate) fn apply_node_style(
    view: View,
    style: &NodeStyle,
    material: Option<lumina::Material>,
    tokens: &crate::tokens::ResolvedTokens,
) -> View {
    if style.is_empty() && material.is_none() {
        return view;
    }

    // Pre-resolve token and color values outside the closure (non-Copy).
    let opacity = tokens.effective_opacity(style);
    let corner_radius = tokens.effective_corner_radius(style);
    let shadow = style.shadow.map(|lvl| tokens.resolve_shadow(lvl));
    let border_widths = style.border_width.as_ref().map(|e| e.to_array());
    let default_border = tokens
        .colors
        .get("border")
        .copied()
        .unwrap_or(Color::hex(0x888888));
    let border_colors: [Color; 4] = match &style.border_color {
        Some(bc) => bc
            .to_array()
            .map(|c| c.and_then(|v| v.resolve(tokens)).unwrap_or(default_border)),
        None => [default_border; 4],
    };
    let background = style.background.as_ref().and_then(|c| c.resolve(tokens));
    let text_color = style.text_color.as_ref().and_then(|c| c.resolve(tokens));

    // Spacing: [top, right, bottom, left] or None.
    let padding = tokens.effective_padding(style);

    // Alignment — lumina's types used directly.
    let align_items = style.align_items;
    let justify_content = style.justify_content;

    let disabled = matches!(style.disabled, Some(true));

    view.with_style(move |mut s| {
        // Spacing
        if let Some([top, right, bottom, left]) = padding {
            s = s.padding_edges(
                Space::Px(top),
                Space::Px(right),
                Space::Px(bottom),
                Space::Px(left),
            );
        }
        // Visual
        if let Some(o) = opacity {
            s.subtree_opacity = o;
        }
        if let Some(r) = corner_radius {
            s = s.corner_radius(Radius::Px(r));
        }
        if let Some(preset) = shadow {
            if preset.softness > 0.0 || preset.color.a > 0.0 {
                s = s.shadow(preset.softness, preset.color, preset.offset);
            } else {
                s.box_shadows.clear();
            }
        }
        let apply_mat_border = |mut mat: lumina::Material, widths: [f32; 4]| {
            let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                && border_colors.iter().all(|&c| c == border_colors[0]);
            if uniform {
                return mat.border(widths[0], border_colors[0]);
            }
            if widths.iter().any(|&w| w <= 0.0) {
                mat = mat.border(0.0, Color::TRANSPARENT);
            }
            if widths[0] > 0.0 {
                mat = mat.border_top(widths[0], border_colors[0]);
            }
            if widths[1] > 0.0 {
                mat = mat.border_right(widths[1], border_colors[1]);
            }
            if widths[2] > 0.0 {
                mat = mat.border_bottom(widths[2], border_colors[2]);
            }
            if widths[3] > 0.0 {
                mat = mat.border_left(widths[3], border_colors[3]);
            }
            mat
        };
        if let Some(mut mat) = material {
            // `Style::with_material` suppresses style-synthesized borders, so
            // compose any explicit `border_width` directly onto the material.
            if let Some(widths) = border_widths {
                mat = apply_mat_border(mat, widths);
            }
            if mat.quad().backdrop_blur_enabled != 0 && background.is_none() {
                s.background = Color::TRANSPARENT;
            }
            s = s.with_material(mat);
        } else if let Some(widths) = border_widths {
            if let Some(existing) = s.inline_material.take() {
                s = s.with_material(apply_mat_border(*existing, widths));
            } else {
                let uniform = widths.iter().all(|&w| (w - widths[0]).abs() < 1e-4)
                    && border_colors.iter().all(|&c| c == border_colors[0]);
                if uniform {
                    s = s.border(widths[0], border_colors[0]);
                } else {
                    if widths.iter().any(|&w| w <= 0.0) {
                        s = s.border(0.0, Color::TRANSPARENT);
                    }
                    if widths[0] > 0.0 {
                        s = s.border_top(widths[0], border_colors[0]);
                    }
                    if widths[1] > 0.0 {
                        s = s.border_right(widths[1], border_colors[1]);
                    }
                    if widths[2] > 0.0 {
                        s = s.border_bottom(widths[2], border_colors[2]);
                    }
                    if widths[3] > 0.0 {
                        s = s.border_left(widths[3], border_colors[3]);
                    }
                }
            }
        }
        if let Some(bg) = background {
            s.background = bg;
        }
        if let Some(tc) = text_color {
            s.text_color = Some(tc);
        }
        // Alignment
        if let Some(ai) = align_items {
            s.align_items = ai;
        }
        if let Some(jc) = justify_content {
            s.justify_content = jc;
        }
        // Disabled
        if disabled {
            s.subtree_opacity *= 0.5;
        }
        s
    })
}
