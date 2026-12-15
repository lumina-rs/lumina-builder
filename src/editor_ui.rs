//! Shared editor chrome helpers used across Studio views and modals.
//!
//! Consolidates repeated property rows (`slider_num_row`, `toggle_row`,
//! `swatch_row`, `select_row`), cross-platform clipboard copying with toast
//! feedback, key-value metadata rows, section headings, and the standard
//! blurred modal backdrop configuration.

use std::rc::Rc;

use lumina::{AlignItems, Color, FontWeight, Signal, Space, View};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{Modal, ModalBackdrop};
use lumina_ui::theme::{StyledText, TextMetrics, TextTier, ThemeColors, ThemeContext};
use lumina_ui::widgets::{
    ColorSwatchState, NumberInputState, ToastHost, color_swatch, number_input, select, slider,
    toggle,
};

use crate::validation::Bounds;

// =============================================================================
// Shared Property Control Rows
// =============================================================================

/// Paired horizontal slider and numeric input stacked beneath a caption label.
///
/// Passing `slider_key: Some(...)` preserves pointer drag capture across
/// reactive view rebuilds.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slider_num_row(
    title: &str,
    slider_key: Option<&str>,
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
    let mut s = slider(&sig).range(slider_min, slider_max).on_change({
        let cb = Rc::clone(&on_change);
        let st = state.clone();
        move |v| {
            st.set(v);
            cb(v);
        }
    });
    if let Some(key) = slider_key {
        s = s.key(key);
    }
    let s = s.build().with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = number_input(state)
        .range(bounds.min, bounds.max)
        .step(step)
        .precision(precision)
        .on_change({
            let cb = Rc::clone(&on_change);
            move |v| cb(v.clamp(bounds.min, bounds.max))
        })
        .build()
        .with_style(|s| s.width(84.0).flex_shrink(0.0));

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

/// Label on the left, toggle switch on the right.
pub(crate) fn toggle_row(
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

/// Label on the left, interactive color swatch button on the right.
pub(crate) fn swatch_row(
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

/// Caption label stacked above a full-width select dropdown.
pub(crate) fn select_row(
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
// Cross-Platform Clipboard + Toast Helper
// =============================================================================

/// Copies `text` to the system clipboard on both desktop and `wasm32`, showing
/// an info toast on success or an error toast on failure.
pub(crate) fn copy_to_clipboard(
    text: impl Into<String>,
    toasts: &ToastHost,
    success_msg: impl Into<String>,
) {
    let toasts = toasts.clone();
    let success_msg = success_msg.into();
    lumina::clipboard::write_text(text, move |result| match result {
        Ok(()) => {
            toasts.info(success_msg);
        }
        Err(err) => {
            toasts.error(format!("Clipboard error: {err}"));
        }
    });
}

/// Copies `text` to the system clipboard on both desktop and `wasm32` without
/// showing a toast (for dialogs that do not hold a `ToastHost`).
pub(crate) fn copy_to_clipboard_quiet(text: impl Into<String>) {
    lumina::clipboard::write_text(text, |_| {});
}

// =============================================================================
// Modal, Heading & Key-Value Chrome
// =============================================================================

/// Creates a [`Modal`] preconfigured with the standard Studio blurred backdrop.
pub(crate) fn builder_modal(visible: &Signal<bool>, key: &'static str) -> Modal {
    Modal::new(visible).key(key).backdrop(ModalBackdrop::Blur {
        radius: 4.0,
        tint: Some(Color::BLACK.with_alpha(0.45)),
    })
}

/// Stacked key/value metadata row for detail sidebars and summary cards.
pub(crate) fn kv_row(key: &str, value: &str, tc: &ThemeColors, style: TextMetrics) -> View {
    let k = label(key).typography(style).color(tc.text_tertiary).build();
    let v = label(value).typography(style).color(tc.text).wrap().build();
    vstack(vec![k, v])
        .gap(Space::Px(1.0))
        .build()
        .with_style(|s| s.width_percent(100.0))
}

/// Section heading label with consistent non-shrinking layout.
pub(crate) fn section_heading(text: &str, color: Color, style: TextMetrics) -> View {
    label(text)
        .typography(style)
        .color(color)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_top(Space::Px(4.0)).flex_shrink(0.0))
}
