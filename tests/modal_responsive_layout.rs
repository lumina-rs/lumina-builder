//! Headless responsive modal layout tests verifying large builder dialogs
//! (`ExportDialog` and `A11yReportDialog` dimensions and layouts) fit inside a
//! narrow 720px viewport without horizontal overflow.

#![cfg(not(target_arch = "wasm32"))]

use lumina::{AlignItems, Overflow, Style, View, ViewTree};
use lumina_ui::layout::{Divider, divider, hstack, label, vstack};
use lumina_ui::theme::{FrostedTheme, Space, ThemeContext};
use lumina_ui::widgets::{ButtonVariant, button, dialog_shell, scroll_view};

struct FlatMeasurer;

impl lumina::TextMeasurer for FlatMeasurer {
    fn measure_text(
        &mut self,
        text: &str,
        font_size: f32,
        line_height: f32,
        _: Option<f32>,
        _: Option<u16>,
        _: Option<&str>,
    ) -> (f32, f32) {
        (text.len() as f32 * font_size * 0.55, line_height)
    }
}

fn assert_dialog_fits_viewport(shell: View, viewport_w: f32, viewport_h: f32, label_name: &str) {
    let mut tree = ViewTree::new(shell).expect("dialog tree");
    tree.compute_layout_with_text(viewport_w, viewport_h, &mut FlatMeasurer)
        .expect("dialog layout");

    let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
    let (_, top_sep) = tree.view_by_key("dialog-shell-top-sep").expect("top sep");
    let (_, bottom_sep) = tree
        .view_by_key("dialog-shell-bottom-sep")
        .expect("bottom sep");
    let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");

    let shell_bounds = tree.get_bounds(tree.root().id()).expect("shell bounds");

    assert!(
        shell_bounds.width > 0.0 && shell_bounds.width <= viewport_w + 0.5,
        "{label_name} overflowed {viewport_w}px viewport width: {shell_bounds:?}"
    );
    assert!(
        shell_bounds.x >= -0.5 && shell_bounds.x + shell_bounds.width <= viewport_w + 0.5,
        "{label_name} exceeded viewport horizontal bounds [0, {viewport_w}]: {shell_bounds:?}"
    );
    assert!(
        shell_bounds.height > 0.0 && shell_bounds.height <= viewport_h + 0.5,
        "{label_name} overflowed {viewport_h}px viewport height: {shell_bounds:?}"
    );

    assert!(top_sep.height >= 1.0, "{label_name} top sep collapsed");
    assert!(
        bottom_sep.height >= 1.0,
        "{label_name} bottom sep collapsed"
    );
    assert!(
        header.x >= -0.5 && header.x + header.width <= viewport_w + 0.5,
        "{label_name} header overflowed {viewport_w}px: {header:?}"
    );
    assert!(
        footer.x >= -0.5 && footer.x + footer.width <= viewport_w + 0.5,
        "{label_name} footer overflowed {viewport_w}px: {footer:?}"
    );
}

#[test]
fn export_dialog_shell_fits_inside_720px_viewport_without_horizontal_overflow() {
    let theme = FrostedTheme::new();
    ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));

    let sidebar = View::new()
        .style(
            Style::new()
                .width(240.0)
                .min_width(0.0)
                .height_percent(100.0)
                .column(),
        )
        .child(label("Files").caption().build());

    let preview = View::new()
        .style(
            Style::new()
                .flex_grow(1.0)
                .min_width(0.0)
                .height_percent(100.0)
                .overflow(Overflow::Hidden)
                .column(),
        )
        .child(scroll_view(label("pub fn main() {}").build()).build());

    let body = hstack(vec![sidebar, Divider::vertical().build(), preview])
        .gap(Space::None)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        });

    let shell = dialog_shell("Export Crate", body)
        .subtitle("3 generated files · 1 preserved user file")
        .size(780.0, 640.0)
        .footer_leading(
            label("User-owned files are preserved automatically on re-export.")
                .caption()
                .truncate()
                .build(),
        )
        .cancel_label("Close")
        .confirm_label("Export Crate")
        .build();

    assert_dialog_fits_viewport(shell, 720.0, 720.0, "ExportDialog");
}

#[test]
fn a11y_report_dialog_shell_fits_inside_720px_viewport_without_horizontal_overflow() {
    let theme = FrostedTheme::new();
    ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));

    let header_trailing = hstack(vec![
        button("AA").variant(ButtonVariant::Secondary).build(),
        button("AAA").variant(ButtonVariant::Ghost).build(),
    ])
    .gap(Space::Xs)
    .build();

    let footer_leading = hstack(vec![
        button("Copy HTML").variant(ButtonVariant::Ghost).build(),
        button("Copy JSON").variant(ButtonVariant::Ghost).build(),
    ])
    .gap(Space::Sm)
    .build();

    let summary_band = vstack(vec![
        label("Summary: 4 passing · 1 warning").caption().build(),
    ])
    .gap(Space::Xs)
    .build()
    .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let body_viewport = scroll_view(
        vstack(vec![label("Widget audit entries").body().build()])
            .gap(Space::Xs)
            .build(),
    )
    .build();

    let dialog_body = vstack(vec![summary_band, divider().build(), body_viewport])
        .gap(Space::None)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .align(AlignItems::Stretch)
                .overflow(Overflow::Hidden)
        });

    let shell = dialog_shell("Accessibility Audit Report", dialog_body)
        .subtitle("Demo Project · Frosted · 2 screens · 14 widgets")
        .header_trailing(header_trailing)
        .footer_leading(footer_leading)
        .confirm_label("Close")
        .size(820.0, 620.0)
        .build();

    assert_dialog_fits_viewport(shell, 720.0, 720.0, "A11yReportDialog");
}
