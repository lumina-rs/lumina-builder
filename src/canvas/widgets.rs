//! Individual widget rendering, repeater previews, and common `NodeStyle` application.

use std::collections::HashSet;

use lumina::{
    AlignItems, Color, Dimension, EventResult, FontWeight, Overflow, Signal, StrokePattern, Style,
    View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, Theme};
use lumina_ui::widgets::{self, NumberInputState, TextFieldState};

use crate::description::{
    BackfaceVisibilityKind, NodeStyle, ResponsiveSizeClass, TransformStyleKind, Widget, WidgetNode,
};
use crate::widget_render::{self, SharedWidgetCtx, WidgetRenderMode};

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
        direction: lumina::ResolvedDirection,
    }

    let root_eff_style = root.effective_style(ctx.size_class);
    let root_control_size = root_eff_style
        .control_size
        .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());
    let inherited_dir = lumina_ui::current_direction();
    let root_direction = root_eff_style
        .direction
        .map_or(inherited_dir, |d| d.resolve_with(inherited_dir));
    let mut current = Frame {
        node: root,
        next_child: 0,
        child_views: Vec::with_capacity(root.children.len()),
        repeater_ctx,
        control_size: root_control_size,
        direction: root_direction,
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
            let child_eff_style = child.effective_style(ctx.size_class);
            let child_control_size = child_eff_style
                .control_size
                .map_or(current.control_size, |c| c.to_ui());
            let child_direction = child_eff_style
                .direction
                .map_or(current.direction, |d| d.resolve_with(current.direction));
            let next = Frame {
                node: child,
                next_child: 0,
                child_views: Vec::with_capacity(child.children.len()),
                repeater_ctx: child_rctx,
                control_size: child_control_size,
                direction: child_direction,
            };
            parents.push(std::mem::replace(&mut current, next));
            continue;
        }

        let control_size = current.control_size;
        let direction = current.direction;
        let view = lumina_ui::with_resolved_direction(direction, || {
            lumina_ui::with_control_size(control_size, || {
                build_preview_node(current.node, current.child_views, ctx, current.repeater_ctx)
            })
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
        view = view.on_click_event(clone!([sel, child.id.0 => template_id], move |_| {
            sel.set(HashSet::from([template_id.clone()]));
            EventResult::Consume
        }));
    }
    view
}

/// Computes the outer layout/flex style for a canvas selection wrapper so the
/// node participates in its parent container identically to the exported app.
#[inline(never)]
pub(super) fn wrapper_layout_style(
    widget: &Widget,
    style: &NodeStyle,
    is_root: bool,
    tokens: &crate::tokens::ResolvedTokens,
) -> Style {
    widget_render::outer_wrapper_style(widget, style, is_root, tokens)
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
    let inherited_dir = lumina_ui::current_direction();
    let scoped_dir = eff_style
        .direction
        .map_or(inherited_dir, |d| d.resolve_with(inherited_dir));

    lumina_ui::with_resolved_direction(scoped_dir, || {
        lumina_ui::with_control_size(scoped_size, || {
            if matches!(eff_widget.as_ref(), Widget::RouteOutlet) {
                let mut slot_style =
                    wrapper_layout_style(&eff_widget, &eff_style, is_root, ctx.tokens);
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
    })
}

#[inline(never)]
pub(super) fn render_widget(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
) -> View {
    render_widget_with_validation(widget, style, children, ctx, None, None, None, false, false)
}

#[inline(never)]
#[allow(clippy::too_many_arguments)]
pub(super) fn render_widget_with_validation(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
    a11y_label: Option<&str>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
    elevated_panel: bool,
) -> View {
    if let Some(cs) = style.control_size {
        return lumina_ui::with_control_size(cs.to_ui(), || {
            render_widget_with_validation_inner(
                widget,
                style,
                children,
                ctx,
                validation,
                a11y_label,
                shortcut_hint,
                is_active_route,
                elevated_panel,
            )
        });
    }
    render_widget_with_validation_inner(
        widget,
        style,
        children,
        ctx,
        validation,
        a11y_label,
        shortcut_hint,
        is_active_route,
        elevated_panel,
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
    a11y_label: Option<&str>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
    elevated_panel: bool,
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
        | Widget::ComponentSlot
        | Widget::ComponentInstance { .. }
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
            elevated_panel,
        ),

        Widget::Button { .. }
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
        | Widget::Combobox { .. } => render_input_widget(
            widget,
            style,
            ctx,
            validation,
            a11y_label,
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
        | Widget::Alert { .. }
        | Widget::EmptyState { .. }
        | Widget::ErrorState { .. }
        | Widget::Skeleton { .. }
        | Widget::RichLabel { .. }
        | Widget::IconButton { .. }
        | Widget::Menu { .. }
        | Widget::Breadcrumb { .. }
        | Widget::MenuBar { .. }
        | Widget::Custom { .. } => render_display_and_chrome_widget(
            widget,
            style,
            ctx,
            a11y_label,
            shortcut_hint,
            is_active_route,
        ),

        Widget::Table {
            columns,
            row_count,
            striped,
        } => render_table_widget(columns, *row_count, *striped, theme),
        Widget::TreeView {
            items, item_icons, ..
        } => render_tree_view_widget(items, item_icons, ctx),
        Widget::ListView { items } => render_list_view_widget(items, theme),
    };

    // Panel already received `resolved_material` via `Panel::material(..)`;
    // ScrollView already received `padding` via `content_padding_edges(..)`.
    let apply_material = if matches!(widget, Widget::Panel { .. }) {
        None
    } else {
        resolved_material
    };
    let apply_padding = !matches!(widget, Widget::ScrollView);
    let view = apply_node_style(view, style, apply_material, apply_padding, ctx.tokens);
    let mut view = crate::assets::apply_node_texture_mask(
        view,
        style,
        ctx.assets,
        #[cfg(not(target_arch = "wasm32"))]
        ctx.project_dir,
    );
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

fn shared_ctx<'a>(ctx: &'a RenderContext<'a>) -> SharedWidgetCtx<'a> {
    SharedWidgetCtx {
        theme: ctx.theme,
        tokens: ctx.tokens,
        assets: ctx.assets,
        custom_widgets: ctx.custom_widgets,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir: ctx.project_dir,
        mode: WidgetRenderMode::StaticCanvas,
    }
}

#[inline(never)]
fn render_layout_widget(
    widget: &Widget,
    style: &NodeStyle,
    children: Vec<View>,
    theme: &dyn Theme,
    tokens: &crate::tokens::ResolvedTokens,
    material: Option<&lumina::Material>,
    elevated_panel: bool,
) -> View {
    match widget {
        Widget::VStack { gap } => widget_render::render_vstack(children, *gap, style, tokens),
        Widget::HStack { gap } => widget_render::render_hstack(children, *gap, style, tokens),
        Widget::ZStack => widget_render::render_zstack(children),
        Widget::Spacer { min_size } => widget_render::render_spacer(*min_size),
        Widget::RouteOutlet => widget_render::render_route_outlet_placeholder(theme),
        Widget::ComponentSlot => widget_render::render_component_slot_placeholder(theme),
        Widget::ComponentInstance { component_id, .. } => {
            widget_render::render_missing_component_placeholder(theme, &component_id.0)
        }
        Widget::Divider {
            vertical,
            thickness,
            color,
        } => widget_render::render_divider(*vertical, *thickness, color.as_ref(), theme, tokens),
        Widget::ScrollView => {
            let mut sv = widgets::scroll_view_static(vstack(children).build())
                .theme(theme)
                .cache_content(false);
            if let Some([top, right, bottom, left]) = tokens.effective_padding(style) {
                sv = sv.content_padding_edges(
                    Space::Px(top),
                    Space::Px(right),
                    Space::Px(bottom),
                    Space::Px(left),
                );
            }
            sv.build()
        }
        Widget::SplitView { ratio, vertical } => {
            widget_render::render_split_view(children, *ratio, *vertical, false, theme)
        }
        Widget::Panel { glass } => widget_render::render_panel_with_variant(
            children,
            *glass,
            material,
            elevated_panel,
            theme,
        ),
        Widget::Toolbar => widget_render::render_toolbar(children, theme),
        Widget::StatusBar => widget_render::render_status_bar(children, theme),
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_input_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
    validation: Option<lumina_ui::ValidationResult>,
    a11y_label: Option<&str>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
) -> View {
    let theme = ctx.theme;
    let shared = shared_ctx(ctx);
    match widget {
        Widget::Button {
            text,
            variant,
            icon: icon_name,
        } => widget_render::render_button(
            text,
            *variant,
            icon_name.as_deref(),
            style,
            &shared,
            shortcut_hint,
            is_active_route,
        ),
        Widget::Checkbox {
            label: lbl,
            checked,
        } => {
            let mut w = widgets::checkbox(*checked, lbl).theme(theme);
            if let Some(a11y) = a11y_label {
                w = w.a11y_label(a11y);
            }
            w.build()
        }
        Widget::Toggle { label: lbl, on } => {
            let sig = Signal::new(*on);
            let mut w = widgets::toggle(&sig, lbl).theme(theme);
            if let Some(a11y) = a11y_label {
                w = w.a11y_label(a11y);
            }
            w.build()
        }
        Widget::RadioGroup { options, selected } => {
            let sig = Signal::new(*selected);
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            let mut w = widgets::radio_group(&option_refs, &sig).theme(theme);
            if let Some(a11y) = a11y_label {
                w = w.label(a11y);
            }
            w.build()
        }
        Widget::SegmentedControl {
            options,
            selected,
            full_width,
            label,
            option_icons,
            icon_only,
        } => {
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            let active = (!options.is_empty()).then(|| (*selected).min(options.len() - 1));
            let mut sc = widgets::segmented_control_static(&option_refs, active)
                .full_width(*full_width)
                .icon_only(*icon_only)
                .theme(theme);
            if option_icons
                .iter()
                .any(|o| o.as_deref().is_some_and(|s| !s.trim().is_empty()))
            {
                let shared = shared_ctx(ctx);
                let resolved: Vec<Option<widgets::IconSource>> = (0..options.len())
                    .map(|i| {
                        option_icons
                            .get(i)
                            .and_then(|o| o.as_deref())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .and_then(|name| widget_render::resolve_icon_source(name, &shared))
                    })
                    .collect();
                sc = sc.icons(resolved);
            }
            if let Some(lbl) =
                a11y_label.or_else(|| label.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            {
                sc = sc.label(lbl);
            }
            sc.build()
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            let sig = Signal::new(*value);
            let mut s = widgets::slider(&sig).range(*min, *max).theme(theme);
            if let Some(a11y) = a11y_label {
                s = s.label(a11y);
            }
            if let Some(st) = step {
                s = s.step(*st);
            }
            s.build()
        }
        Widget::TextInput {
            placeholder,
            value,
            password,
            reveal_toggle,
            clearable,
            leading_icon,
            ..
        } => {
            let state = TextFieldState::new(value);
            let mut ti = widgets::text_input(&state).theme(theme);
            if let Some(a11y) = a11y_label {
                ti = ti.label(a11y);
            }
            if !placeholder.is_empty() {
                ti = ti.placeholder(placeholder);
            }
            if *password {
                ti = ti.content_type(lumina::ImeContentType::new(
                    lumina::ImeContentKind::Password,
                ));
                if *reveal_toggle {
                    let eye = lumina_ui::icons::WidgetIcons::pick_or(|i| i.eye, '•');
                    ti = ti.trailing_icon(eye);
                }
            }
            if *clearable {
                ti = ti.clearable(true);
            }
            if let Some(name) = leading_icon
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let shared = shared_ctx(ctx);
                if let Some(src) = widget_render::resolve_icon_source(name, &shared) {
                    ti = ti.leading_icon(src);
                }
            }
            if style.monospace == Some(true) {
                ti = ti.monospace();
            }
            if let Some(vars) = style.resolved_font_variations() {
                ti = ti.font_variations(vars);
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
            ..
        } => {
            let state = TextFieldState::new(value);
            let mut ta = widgets::text_area(&state).theme(theme);
            if let Some(a11y) = a11y_label {
                ta = ta.label(a11y);
            }
            if !placeholder.is_empty() {
                ta = ta.placeholder(placeholder);
            }
            if let Some(r) = rows {
                ta = ta.rows(*r);
            }
            if style.monospace == Some(true) {
                ta = ta.monospace();
            }
            if let Some(vars) = style.resolved_font_variations() {
                ta = ta.font_variations(vars);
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
            if let Some(a11y) = a11y_label {
                ni = ni.label(a11y);
            }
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
        Widget::ColorPicker => widget_render::render_color_picker(None, None, theme),
        Widget::DatePicker {
            value,
            placeholder,
            editable,
            clearable,
            show_today,
            monday_first,
            calendar_system,
            min_date,
            max_date,
        } => widget_render::render_date_picker_static(
            value.as_deref(),
            placeholder,
            *editable,
            *clearable,
            *show_today,
            *monday_first,
            *calendar_system,
            min_date.as_deref(),
            max_date.as_deref(),
            validation,
            a11y_label,
            theme,
        ),
        Widget::Calendar {
            value,
            range_mode,
            range_end,
            show_today,
            show_clear,
            monday_first,
            calendar_system,
            min_date,
            max_date,
        } => widget_render::render_calendar_static(
            value.as_deref(),
            *range_mode,
            range_end.as_deref(),
            *show_today,
            *show_clear,
            *monday_first,
            *calendar_system,
            min_date.as_deref(),
            max_date.as_deref(),
            a11y_label,
            theme,
        ),
        Widget::Select {
            options,
            selected,
            placeholder: _,
        } => {
            let option_refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
            let mut sel = widgets::select_static(&option_refs, *selected).theme(theme);
            if let Some(a11y) = a11y_label {
                sel = sel.label(a11y);
            }
            if let Some(v) = validation {
                sel = sel.validation(v);
            }
            sel.build()
        }
        Widget::Combobox {
            options,
            selected,
            placeholder,
            allow_custom,
            clearable,
            multiple,
            selected_indices,
            chip_wrap,
            max_visible_chips,
        } => {
            let explicit_width = match style.width {
                Some(crate::description::Dimension::Px(px)) => Some(px),
                _ => None,
            };
            widget_render::render_combobox_static(
                options,
                *selected,
                placeholder,
                *allow_custom,
                *clearable,
                *multiple,
                selected_indices,
                *chip_wrap,
                *max_visible_chips,
                explicit_width,
                validation,
                a11y_label,
                theme,
            )
        }
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_display_and_chrome_widget(
    widget: &Widget,
    style: &NodeStyle,
    ctx: &RenderContext<'_>,
    a11y_label: Option<&str>,
    shortcut_hint: Option<lumina::Shortcut>,
    is_active_route: bool,
) -> View {
    let theme = ctx.theme;
    let shared = shared_ctx(ctx);
    match widget {
        Widget::Label { text } => widget_render::render_label(text, style, theme, ctx.tokens),
        Widget::Image {
            source,
            fit,
            alt,
            tint,
            corner_radius,
            playing,
            loop_mode,
        } => widget_render::render_image(
            source,
            *fit,
            alt,
            tint.as_ref(),
            *corner_radius,
            crate::assets::ImagePlayback {
                playing: *playing,
                loop_mode: *loop_mode,
            },
            style,
            &shared,
        ),
        Widget::Icon { name, size, color } => {
            widget_render::render_icon(name, *size, color.as_ref(), &shared)
        }
        Widget::Tabs { labels, active } => {
            let sig = Signal::new(*active);
            let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
            let mut w = widgets::tabs(&label_refs, &sig).theme(theme);
            if let Some(a11y) = a11y_label {
                w = w.label(a11y);
            }
            w.build()
        }
        Widget::ProgressBar {
            value,
            label: lbl,
            indeterminate,
        } => widget_render::render_progress_bar(*value, lbl.as_deref(), *indeterminate, theme),
        Widget::Badge { text, variant } => {
            widget_render::render_badge(text, *variant, style, theme)
        }
        Widget::Chip { text, selected } => {
            widget_render::render_chip(text, *selected, style, theme)
        }
        Widget::Breadcrumb { segments, .. } => {
            let seg_refs: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
            widgets::breadcrumb(&seg_refs).theme(theme).build()
        }
        Widget::MenuBar { labels } => widget_render::render_menu_bar(labels, theme),
        Widget::Spinner { size, label: lbl } => {
            widget_render::render_spinner(*size, lbl.as_deref(), theme)
        }
        Widget::Alert {
            message,
            title,
            variant,
        } => widget_render::render_alert(message, title.as_deref(), *variant, theme),
        Widget::EmptyState {
            title,
            description,
            icon,
            action_label,
        } => widget_render::render_empty_state(
            title,
            description.as_deref(),
            icon.as_deref(),
            action_label.as_deref(),
            &shared,
            None,
        ),
        Widget::ErrorState {
            title,
            description,
            retry_label,
        } => widget_render::render_error_state(
            title,
            description.as_deref(),
            retry_label.as_deref(),
            theme,
            None,
        ),
        Widget::Skeleton { lines, shape } => widget_render::render_skeleton(*lines, *shape, theme),
        Widget::RichLabel { text } => {
            widget_render::render_rich_label(text, style, theme, ctx.tokens)
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            size,
        } => widget_render::render_icon_button(
            icon_name,
            lbl,
            *size,
            &shared,
            is_active_route,
            false,
        ),
        Widget::Menu { items, item_icons } => {
            widget_render::render_menu(items, item_icons, &shared, shortcut_hint, None)
        }
        Widget::Custom { type_name, .. } => widget_render::render_custom(type_name, style, &shared),
        _ => unreachable!("dispatched by category"),
    }
}

#[inline(never)]
fn render_table_widget(
    columns: &[crate::description::TableColumnDef],
    row_count: usize,
    striped: bool,
    theme: &dyn Theme,
) -> View {
    let col_defs: Vec<widgets::TableColumn> = columns
        .iter()
        .map(|c| {
            widgets::TableColumn::new(&c.header, c.width)
                .sortable(c.sortable)
                .resizable(c.resizable)
        })
        .collect();
    let rows: Vec<usize> = (0..row_count).collect();
    let text_secondary = theme.colors().text_secondary;
    widgets::table(&col_defs, &rows, move |_row, _col, _selected| {
        label("\u{2014}")
            .font_size(11.0)
            .color(text_secondary)
            .build()
    })
    .striped(striped)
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
    let text_color = theme.colors().text;
    let text_secondary = theme.colors().text_secondary;
    let body = theme.text_style(TextTier::Body);
    widgets::tree_view(&nodes, move |data, _depth, _selected| {
        let lbl = label(data.0.as_str())
            .typography(body)
            .color(text_color)
            .truncate()
            .build();
        if let Some(ref resolved) = data.1 {
            hstack(vec![
                crate::assets::render_resolved_icon(resolved, 14.0, text_secondary),
                lbl,
            ])
            .gap(Space::Xs)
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
    apply_padding: bool,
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
    let padding = if apply_padding {
        tokens.effective_padding(style)
    } else {
        None
    };

    // Alignment & container wrapping — lumina's types used directly.
    let align_items = style.align_items;
    let justify_content = style.justify_content;
    let flex_wrap = style.flex_wrap;
    let direction = style.direction.map(|d| d.to_lumina());

    // 3D & Perspective
    let perspective = style.perspective;
    let perspective_origin = style.perspective_origin;
    let transform_style = style.transform_style.map(TransformStyleKind::to_lumina);
    let rotation_3d = style.has_3d_rotation().then(|| {
        lumina::Rotation3D::euler(
            style.rotation_x_deg.unwrap_or(0.0),
            style.rotation_y_deg.unwrap_or(0.0),
            style.rotation_z_deg.unwrap_or(0.0),
        )
    });
    let translate_z = style.translate_z.filter(|z| z.abs() > 1e-4);
    let backface_visibility = style
        .backface_visibility
        .map(BackfaceVisibilityKind::to_lumina);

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
            if preset.softness > 0.0 || preset.color.alpha() > 0.0 {
                s = s.shadow(preset.softness, preset.color, preset.offset);
            } else {
                s.clear_box_shadows();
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
            if mat.quad().backdrop_blur_enabled() && background.is_none() {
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
        // Alignment & container wrapping
        if let Some(ai) = align_items {
            s.align_items = ai;
        }
        if let Some(jc) = justify_content {
            s.justify_content = jc;
        }
        if let Some(fw) = flex_wrap {
            s.flex_wrap = fw;
        }
        if let Some(dir) = direction {
            s = s.direction(dir);
        }
        // 3D & Perspective
        if let Some(d) = perspective {
            s = s.perspective(d);
        }
        if let Some([ox, oy]) = perspective_origin {
            s = s.perspective_origin(ox, oy);
        }
        if let Some(ts) = transform_style {
            s = s.transform_style(ts);
        }
        if let Some(rot) = rotation_3d {
            s = s.rotation_3d(rot);
        }
        if let Some(z) = translate_z {
            s = s.translate_z(z);
        }
        if let Some(bv) = backface_visibility {
            s = s.backface_visibility(bv);
        }
        // Disabled
        if disabled {
            s.subtree_opacity *= 0.5;
        }
        s
    })
}
