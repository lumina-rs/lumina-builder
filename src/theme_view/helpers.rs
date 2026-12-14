//! Shared UI rows, clipboard helpers, and platform enum index mappings for the Theme Editor.

use std::rc::Rc;
use std::time::Duration;

use lumina::{AlignItems, Color, FontWeight, Signal, Space, View};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    ColorSwatchState, NumberInputState, ToastHost, ToastVariant, color_swatch, number_input,
    select, slider, toast, toggle,
};
use lumina_ui::{
    ButtonOrder, ControlShape, Density, ElevationStyle, InteractionFeedback, SeparatorStyle,
    TextDensity, TextFieldVariant,
};

use crate::validation::Bounds;

// =============================================================================
// Shared UI Helpers
// =============================================================================

pub(super) fn specimen_section(preview: &dyn Theme, heading: &str, body: View) -> View {
    let pc = preview.colors();
    let caption = preview.text_style(TextTier::Caption);
    vstack([
        label(heading)
            .typography(caption)
            .weight(FontWeight::SemiBold)
            .color(pc.text_tertiary)
            .build(),
        body,
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn slider_num_row(
    title: &str,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    step: f32,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    let on_change = Rc::new(on_change);
    let (slider_min, slider_max) = slider_range;

    let sig = state.signal();
    let s = slider(&sig)
        .range(slider_min, slider_max)
        .on_change({
            let cb = Rc::clone(&on_change);
            let st = state.clone();
            move |v| {
                st.set(v);
                cb(v);
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = number_input(state)
        .range(bounds.min, bounds.max)
        .step(step)
        .precision(precision)
        .on_change({
            let cb = Rc::clone(&on_change);
            move |v| cb(v.clamp(bounds.min, bounds.max))
        })
        .build()
        .with_style(|s| s.width(80.0).flex_shrink(0.0));

    vstack([
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        hstack([s, ni])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build(),
    ])
    .gap(Space::Px(2.0))
    .build()
}

/// Computes an inset row's corner radius so it never pokes past the curved
/// inner border of its rounded container (`padding + item_radius >= inner_r`).
pub(super) fn concentric_item_radius(
    outer_radius: f32,
    border_width: f32,
    padding: f32,
    theme_item_radius: f32,
) -> f32 {
    let concentric = (outer_radius - border_width - padding).max(0.0);
    theme_item_radius.max(concentric)
}

pub(super) fn toggle_row(
    title: &str,
    checked: &Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    hstack([
        label(title)
            .typography(body)
            .color(tc.text)
            .build()
            .with_style(|s| s.flex_grow(1.0)),
        toggle(checked, "")
            .on_change(on_change)
            .build()
            .label(title),
    ])
    .align(AlignItems::Center)
    .build()
}

pub(super) fn swatch_row(
    title: &str,
    state: &ColorSwatchState,
    on_change: impl Fn(Color) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    hstack([
        label(title)
            .typography(body)
            .color(tc.text)
            .build()
            .with_style(|s| s.flex_grow(1.0)),
        color_swatch(state)
            .label(title)
            .on_change(on_change)
            .build(),
    ])
    .align(AlignItems::Center)
    .build()
}

pub(super) fn select_row(
    title: &str,
    options: &[&str],
    selected: &Signal<Option<usize>>,
    open: &Signal<bool>,
    on_change: impl Fn(usize) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let caption = theme.text_style(TextTier::Caption);
    vstack([
        label(title)
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        select(options, selected, open)
            .on_change(move |idx, _| on_change(idx))
            .build()
            .with_style(|s| s.width_percent(100.0)),
    ])
    .gap(Space::Px(2.0))
    .build()
}

// =============================================================================
// Clipboard Helper (Native & Web)
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn copy_text_to_clipboard(text: &str, toasts: &ToastHost, label_desc: &str) {
    match lumina::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
        Ok(()) => {
            toasts.show(
                toast(format!("Copied {label_desc} to clipboard")).variant(ToastVariant::Success),
                Duration::from_secs(3),
            );
        }
        Err(e) => {
            toasts.show(
                toast(format!("Clipboard error: {e}")).variant(ToastVariant::Error),
                Duration::from_secs(5),
            );
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn copy_text_to_clipboard(text: &str, toasts: &ToastHost, label_desc: &str) {
    let text = text.to_string();
    let label_desc = label_desc.to_string();
    let toasts = toasts.clone();
    wasm_bindgen_futures::spawn_local(async move {
        let result = match lumina::web::WebClipboard::new() {
            Ok(clip) => clip.write_text(&text).await,
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => {
                toasts.show(
                    toast(format!("Copied {label_desc} to clipboard"))
                        .variant(ToastVariant::Success),
                    Duration::from_secs(3),
                );
            }
            Err(e) => {
                toasts.show(
                    toast(format!("Clipboard error: {e:?}")).variant(ToastVariant::Error),
                    Duration::from_secs(5),
                );
            }
        }
    });
}

// =============================================================================
// Platform Enum Index Mappings
// =============================================================================

pub(super) fn control_shape_to_idx(shape: ControlShape) -> usize {
    match shape {
        ControlShape::Rounded { .. } => 0,
        ControlShape::Pill => 1,
        ControlShape::Sharp => 2,
        ControlShape::Squircle { .. } => 3,
    }
}

pub(super) fn idx_to_control_shape(idx: usize) -> ControlShape {
    match idx {
        1 => ControlShape::Pill,
        2 => ControlShape::Sharp,
        3 => ControlShape::Squircle { radius: 8.0 },
        _ => ControlShape::Rounded { radius: 6.0 },
    }
}

pub(super) fn elevation_to_idx(e: ElevationStyle) -> usize {
    match e {
        ElevationStyle::Shadow => 0,
        ElevationStyle::Tonal => 1,
        ElevationStyle::Blur => 2,
        ElevationStyle::Flat => 3,
    }
}

pub(super) fn idx_to_elevation(idx: usize) -> ElevationStyle {
    match idx {
        1 => ElevationStyle::Tonal,
        2 => ElevationStyle::Blur,
        3 => ElevationStyle::Flat,
        _ => ElevationStyle::Shadow,
    }
}

pub(super) fn feedback_to_idx(f: InteractionFeedback) -> usize {
    match f {
        InteractionFeedback::Scale { .. } => 1,
        InteractionFeedback::None => 2,
        _ => 0,
    }
}

pub(super) fn idx_to_feedback(idx: usize) -> InteractionFeedback {
    match idx {
        1 => InteractionFeedback::Scale { factor: 0.97 },
        2 => InteractionFeedback::None,
        _ => InteractionFeedback::Tint,
    }
}

pub(super) fn density_to_idx(d: Density) -> usize {
    if d.scale < 0.9 {
        0
    } else if d.scale > 1.1 {
        2
    } else {
        1
    }
}

pub(super) fn idx_to_density(idx: usize) -> Density {
    match idx {
        0 => Density {
            scale: 0.85,
            min_target_size: 20.0,
            text: TextDensity::Compact,
        },
        2 => Density {
            scale: 1.15,
            min_target_size: 28.0,
            text: TextDensity::Comfortable,
        },
        _ => Density::default(),
    }
}

pub(super) fn separator_to_idx(s: SeparatorStyle) -> usize {
    match s {
        SeparatorStyle::FullWidth => 0,
        SeparatorStyle::Inset { .. } => 1,
        SeparatorStyle::None => 2,
    }
}

pub(super) fn idx_to_separator(idx: usize) -> SeparatorStyle {
    match idx {
        1 => SeparatorStyle::Inset { leading: 16.0 },
        2 => SeparatorStyle::None,
        _ => SeparatorStyle::FullWidth,
    }
}

pub(super) fn text_field_to_idx(v: TextFieldVariant) -> usize {
    match v {
        TextFieldVariant::Outlined => 0,
        TextFieldVariant::Filled => 1,
        TextFieldVariant::Underlined => 2,
    }
}

pub(super) fn idx_to_text_field(idx: usize) -> TextFieldVariant {
    match idx {
        1 => TextFieldVariant::Filled,
        2 => TextFieldVariant::Underlined,
        _ => TextFieldVariant::Outlined,
    }
}

pub(super) fn button_order_to_idx(o: ButtonOrder) -> usize {
    match o {
        ButtonOrder::ConfirmTrailing => 0,
        ButtonOrder::ConfirmLeading | ButtonOrder::Stacked => 1,
    }
}

pub(super) fn idx_to_button_order(idx: usize) -> ButtonOrder {
    match idx {
        1 => ButtonOrder::ConfirmLeading,
        _ => ButtonOrder::ConfirmTrailing,
    }
}
