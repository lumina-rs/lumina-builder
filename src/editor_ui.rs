//! Shared editor chrome helpers used across Studio views and modals.
//!
//! Consolidates repeated property rows (`slider_num_row`, `toggle_row`,
//! `swatch_row`, `select_row`), cross-platform clipboard copying with toast
//! feedback, key-value metadata rows, section headings, and the standard
//! blurred modal backdrop configuration.

use std::rc::Rc;

use lumina::{Color, FontWeight, Signal, Space, View, clone};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{Modal, ModalBackdrop, Tooltip};
use lumina_ui::theme::{StyledText, TextMetrics, ThemeColors};
use lumina_ui::widgets::{
    ColorSwatchState, NumberInputState, SelectState, ToastHost, color_swatch, number_input,
    select_with_state, slider, toggle,
};

use crate::validation::Bounds;

// =============================================================================
// Shared Property Control Rows
// =============================================================================

/// Wraps `view` in a standard hover tooltip, preserving `view`'s existing key
/// when present so animations, focus, and keyed lookups remain intact.
pub(crate) fn tipped(view: View, tip: impl Into<String>) -> View {
    let mut tooltip = Tooltip::new(tip);
    if let Some(k) = view.get_key() {
        tooltip = tooltip.key(k.to_owned());
    }
    tooltip.trigger(view).build()
}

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
    slider_num_row_with_tip(
        title,
        None,
        slider_key,
        state,
        slider_range,
        bounds,
        step,
        precision,
        on_change,
    )
}

/// Like [`slider_num_row`], attaching an explanatory hover tooltip to the label.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slider_num_row_with_tip(
    title: &str,
    tip: Option<&str>,
    slider_key: Option<&str>,
    state: &NumberInputState,
    slider_range: (f32, f32),
    bounds: Bounds,
    step: f32,
    precision: usize,
    on_change: impl Fn(f32) + 'static,
) -> View {
    let on_change = Rc::new(on_change);
    let (slider_min, slider_max) = slider_range;

    let sig = state.signal();
    let mut s = slider(&sig)
        .label(title)
        .range(slider_min, slider_max)
        .on_change(clone!([on_change => cb, state => st], move |v| {
            st.set(v);
            cb(v);
        }));
    if let Some(key) = slider_key {
        s = s.key(key);
    }
    let s = s.build().flex_fill();

    let ni = number_input(state)
        .label(title)
        .range(bounds.min, bounds.max)
        .step(step)
        .precision(precision)
        .on_change(clone!([on_change => cb], move |v| {
            cb(v.clamp(bounds.min, bounds.max))
        }))
        .build()
        .with_style(|s| s.width(84.0).flex_shrink(0.0));

    let heading = label(title).caption().build();
    let heading = match tip {
        Some(t) => tipped(heading, t),
        None => heading,
    };

    vstack([heading, hstack([s, ni]).gap(Space::Sm).build()])
        .gap(Space::Px(2.0))
        .build()
}

/// Label on the left, toggle switch on the right.
pub(crate) fn toggle_row(
    title: &str,
    checked: &Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> View {
    toggle_row_with_tip(title, None, checked, on_change)
}

/// Like [`toggle_row`], attaching an explanatory hover tooltip to the row label.
pub(crate) fn toggle_row_with_tip(
    title: &str,
    tip: Option<&str>,
    checked: &Signal<bool>,
    on_change: impl Fn(bool) + 'static,
) -> View {
    let lbl = label(title).body().build();
    let lbl = match tip {
        Some(t) => tipped(lbl, t),
        None => lbl,
    }
    .with_style(|s| s.flex_grow(1.0));
    hstack([
        lbl,
        toggle(checked, "")
            .a11y_label(title)
            .on_change(on_change)
            .build(),
    ])
    .build()
}

/// Label on the left, interactive color swatch button on the right.
pub(crate) fn swatch_row(
    title: &str,
    state: &ColorSwatchState,
    on_change: impl Fn(Color) + 'static,
) -> View {
    swatch_row_with_tip(title, None, state, on_change)
}

/// Like [`swatch_row`], attaching an explanatory hover tooltip to the row label.
pub(crate) fn swatch_row_with_tip(
    title: &str,
    tip: Option<&str>,
    state: &ColorSwatchState,
    on_change: impl Fn(Color) + 'static,
) -> View {
    let lbl = label(title).body().build();
    let lbl = match tip {
        Some(t) => tipped(lbl, t),
        None => lbl,
    }
    .with_style(|s| s.flex_grow(1.0));
    hstack([
        lbl,
        color_swatch(state)
            .label(title)
            .on_change(on_change)
            .build(),
    ])
    .build()
}

/// Caption label stacked above a full-width select dropdown.
pub(crate) fn select_row(
    title: &str,
    options: &[&str],
    state: &SelectState,
    on_change: impl Fn(usize) + 'static,
) -> View {
    select_row_with_tip(title, None, options, state, on_change)
}

/// Like [`select_row`], attaching an explanatory hover tooltip to the label.
pub(crate) fn select_row_with_tip(
    title: &str,
    tip: Option<&str>,
    options: &[&str],
    state: &SelectState,
    on_change: impl Fn(usize) + 'static,
) -> View {
    let heading = label(title).caption().build();
    let heading = match tip {
        Some(t) => tipped(heading, t),
        None => heading,
    };
    vstack([
        heading,
        select_with_state(options, state)
            .label(title)
            .on_change(move |idx, _| on_change(idx))
            .build()
            .fill_width(),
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
    let success_msg = success_msg.into();
    lumina::clipboard::write_text(
        text,
        clone!([toasts], move |result| match result {
            Ok(()) => {
                toasts.info(success_msg);
            }
            Err(err) => {
                toasts.error(format!("Clipboard error: {err}"));
            }
        }),
    );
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
    vstack(vec![k, v]).gap(Space::Px(1.0)).build().fill_width()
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
