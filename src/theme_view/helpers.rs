//! Shared UI rows, clipboard helpers, and platform enum index mappings for the Theme Editor.

use lumina::{FontWeight, Space, View};
use lumina_ui::layout::{label, vstack};
use lumina_ui::theme::{StyledText, TextTier, Theme};
use lumina_ui::widgets::{NumberInputState, ToastHost};
use lumina_ui::{
    ButtonOrder, ControlShape, Density, ElevationStyle, InteractionFeedback, SeparatorStyle,
    TextDensity, TextFieldVariant,
};

pub(super) use crate::editor_ui::{
    select_row, select_row_with_tip, swatch_row, toggle_row, toggle_row_with_tip,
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
    .fill_width()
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
    crate::editor_ui::slider_num_row(
        title,
        None,
        state,
        slider_range,
        bounds,
        step,
        precision,
        on_change,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn slider_num_row_tipped(
    title: &str,
    tip: &str,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    step: f32,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    crate::editor_ui::slider_num_row_with_tip(
        title,
        Some(tip),
        None,
        state,
        slider_range,
        bounds,
        step,
        precision,
        on_change,
    )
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

// =============================================================================
// Clipboard Helper (Native & Web)
// =============================================================================

pub(super) fn copy_text_to_clipboard(text: &str, toasts: &ToastHost, label_desc: &str) {
    crate::editor_ui::copy_to_clipboard(text, toasts, format!("Copied {label_desc} to clipboard"));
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
        _ => 0,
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
        _ => 0,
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
        0 => Density::build(|d| {
            d.scale = 0.85;
            d.min_target_size = 20.0;
            d.text = TextDensity::Compact;
        }),
        2 => Density::build(|d| {
            d.scale = 1.15;
            d.min_target_size = 28.0;
            d.text = TextDensity::Comfortable;
        }),
        _ => Density::default(),
    }
}

pub(super) fn separator_to_idx(s: SeparatorStyle) -> usize {
    match s {
        SeparatorStyle::FullWidth => 0,
        SeparatorStyle::Inset { .. } => 1,
        SeparatorStyle::None => 2,
        _ => 0,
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
        _ => 0,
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
        _ => 0,
    }
}

pub(super) fn idx_to_button_order(idx: usize) -> ButtonOrder {
    match idx {
        1 => ButtonOrder::ConfirmLeading,
        _ => ButtonOrder::ConfirmTrailing,
    }
}
