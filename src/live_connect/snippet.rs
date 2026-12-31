//! Formatting helpers for Live Connect: hex sRGBA conversion and "Copy Rust"
//! snippet generation from active [`LiveStyleSnapshot`] overrides.

use lumina::{AlignItems, Dimension, FlexDirection, JustifyContent};
use lumina_devtools::{LivePropertyField, LiveStyleSnapshot};

/// Formats an sRGBA `[r, g, b, a]` color (`0.0..=1.0`) as `#RRGGBB` (when
/// opaque) or `#RRGGBBAA` (when translucent).
pub(super) fn format_srgba_hex(rgba: [f32; 4]) -> String {
    let [r, g, b, a] = srgba_to_u8(rgba);
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Parses `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` (with or without `#`) into
/// sRGBA `[r, g, b, a]` in `0.0..=1.0`.
pub(super) fn parse_hex_srgba(input: &str) -> Option<[f32; 4]> {
    let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
    let (r, g, b, a) = match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            (r, g, b, 255)
        }
        4 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
            (r, g, b, a)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b, 255)
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            (r, g, b, a)
        }
        _ => return None,
    };
    Some([
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
        f32::from(a) / 255.0,
    ])
}

/// Formats active live overrides on `style` into an idiomatic Lumina Rust chain
/// (`.text(...)`, `.font_size(...)`, `.with_style(|s| ...)`).
///
/// Returns `None` when no editable fields are overridden.
pub fn format_live_overrides_rust(style: &LiveStyleSnapshot) -> Option<String> {
    if style.overridden_fields.is_empty() {
        return None;
    }

    let has = |field: LivePropertyField| style.overridden_fields.contains(&field);

    let mut view_calls: Vec<String> = Vec::new();
    if has(LivePropertyField::Text)
        && let Some(ref text) = style.text
    {
        view_calls.push(format!(".text({text:?})"));
    }
    if has(LivePropertyField::FontSize)
        && let Some(sz) = style.font_size
    {
        view_calls.push(format!(".font_size({})", fmt_f32(sz)));
    }

    let mut style_ops: Vec<StyleOp> = Vec::new();

    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::Width),
        "width",
        Some("width_percent"),
        style.width,
    );
    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::Height),
        "height",
        Some("height_percent"),
        style.height,
    );
    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::MinWidth),
        "min_width",
        None,
        style.min_width,
    );
    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::MinHeight),
        "min_height",
        None,
        style.min_height,
    );
    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::MaxWidth),
        "max_width",
        None,
        style.max_width,
    );
    push_dimension_op(
        &mut style_ops,
        has(LivePropertyField::MaxHeight),
        "max_height",
        None,
        style.max_height,
    );

    if has(LivePropertyField::FlexDirection) {
        let method = match style.flex_direction {
            FlexDirection::Row => "row()".to_string(),
            FlexDirection::Column => "column()".to_string(),
            FlexDirection::RowReverse => "flex_direction(FlexDirection::RowReverse)".to_string(),
            FlexDirection::ColumnReverse => {
                "flex_direction(FlexDirection::ColumnReverse)".to_string()
            }
        };
        style_ops.push(StyleOp::Method(method));
    }
    if has(LivePropertyField::JustifyContent) {
        let variant = match style.justify_content {
            JustifyContent::Start => "Start",
            JustifyContent::End => "End",
            JustifyContent::Center => "Center",
            JustifyContent::SpaceBetween => "SpaceBetween",
            JustifyContent::SpaceAround => "SpaceAround",
            JustifyContent::SpaceEvenly => "SpaceEvenly",
        };
        style_ops.push(StyleOp::Method(format!(
            "justify(JustifyContent::{variant})"
        )));
    }
    if has(LivePropertyField::AlignItems) {
        let variant = match style.align_items {
            AlignItems::Stretch => "Stretch",
            AlignItems::Start => "Start",
            AlignItems::End => "End",
            AlignItems::Center => "Center",
        };
        style_ops.push(StyleOp::Method(format!("align(AlignItems::{variant})")));
    }
    if has(LivePropertyField::FlexGrow) {
        style_ops.push(StyleOp::Method(format!(
            "flex_grow({})",
            fmt_f32(style.flex_grow)
        )));
    }
    if has(LivePropertyField::FlexShrink) {
        style_ops.push(StyleOp::Method(format!(
            "flex_shrink({})",
            fmt_f32(style.flex_shrink)
        )));
    }
    if has(LivePropertyField::Gap) {
        style_ops.push(StyleOp::Method(format!(
            "gap(Space::Px({}))",
            fmt_f32(style.gap)
        )));
    }
    if has(LivePropertyField::Padding) {
        style_ops.push(StyleOp::Method(fmt_padding(style.padding)));
    }
    if has(LivePropertyField::Margin) {
        style_ops.push(StyleOp::Method(fmt_margin(style.margin)));
    }
    if has(LivePropertyField::Background) {
        style_ops.push(StyleOp::Method(format!(
            "background({})",
            fmt_color(style.background)
        )));
    }
    if has(LivePropertyField::BorderWidth) || has(LivePropertyField::BorderColor) {
        if style.border_width <= 0.0 {
            style_ops.push(StyleOp::Method(
                "border(0.0, Color::TRANSPARENT)".to_string(),
            ));
        } else {
            style_ops.push(StyleOp::Method(format!(
                "border({}, {})",
                fmt_f32(style.border_width),
                fmt_color(style.border_color)
            )));
        }
    }
    if has(LivePropertyField::CornerRadius) {
        style_ops.push(StyleOp::Method(fmt_corner_radius(style.corner_radius)));
    }
    if has(LivePropertyField::Opacity) {
        style_ops.push(StyleOp::Method(format!(
            "opacity({})",
            fmt_f32(style.opacity)
        )));
    }
    if has(LivePropertyField::TextColor)
        && let Some(c) = style.text_color
    {
        style_ops.push(StyleOp::Method(format!("text_color({})", fmt_color(c))));
    }

    if view_calls.is_empty() && style_ops.is_empty() {
        return None;
    }

    if !style_ops.is_empty() {
        let needs_mut = style_ops.iter().any(|op| matches!(op, StyleOp::Assign(_)));
        let style_block = if needs_mut {
            let mut lines = Vec::with_capacity(style_ops.len() + 3);
            lines.push(".with_style(|mut s| {".to_string());
            for op in &style_ops {
                match op {
                    StyleOp::Method(m) => lines.push(format!("    s = s.{m};")),
                    StyleOp::Assign(a) => lines.push(format!("    {a};")),
                }
            }
            lines.push("    s".to_string());
            lines.push("})".to_string());
            lines.join("\n")
        } else if style_ops.len() == 1 {
            let StyleOp::Method(m) = &style_ops[0] else {
                unreachable!();
            };
            format!(".with_style(|s| s.{m})")
        } else {
            let mut lines = Vec::with_capacity(style_ops.len() + 2);
            lines.push(".with_style(|s| {".to_string());
            for (idx, op) in style_ops.iter().enumerate() {
                let StyleOp::Method(m) = op else {
                    unreachable!();
                };
                if idx == 0 {
                    lines.push(format!("    s.{m}"));
                } else {
                    lines.push(format!("        .{m}"));
                }
            }
            lines.push("})".to_string());
            lines.join("\n")
        };
        view_calls.push(style_block);
    }

    Some(view_calls.join("\n"))
}

enum StyleOp {
    Method(String),
    Assign(String),
}

fn push_dimension_op(
    out: &mut Vec<StyleOp>,
    included: bool,
    field: &str,
    percent_method: Option<&str>,
    dim: Dimension,
) {
    if !included {
        return;
    }
    match dim {
        Dimension::Px(v) => out.push(StyleOp::Method(format!("{field}({})", fmt_f32(v)))),
        Dimension::Percent(v) => {
            if let Some(m) = percent_method {
                out.push(StyleOp::Method(format!("{m}({})", fmt_f32(v))));
            } else {
                out.push(StyleOp::Assign(format!(
                    "s.{field} = Dimension::Percent({})",
                    fmt_f32(v)
                )));
            }
        }
        Dimension::Auto => out.push(StyleOp::Assign(format!("s.{field} = Dimension::Auto"))),
        Dimension::FitContent => match field {
            "width" => out.push(StyleOp::Method("width_fit_content()".to_string())),
            "height" => out.push(StyleOp::Method("height_fit_content()".to_string())),
            _ => out.push(StyleOp::Assign(format!(
                "s.{field} = Dimension::FitContent"
            ))),
        },
        Dimension::MinContent => match field {
            "width" => out.push(StyleOp::Method("width_min_content()".to_string())),
            "height" => out.push(StyleOp::Method("height_min_content()".to_string())),
            _ => out.push(StyleOp::Assign(format!(
                "s.{field} = Dimension::MinContent"
            ))),
        },
        Dimension::MaxContent => match field {
            "width" => out.push(StyleOp::Method("width_max_content()".to_string())),
            "height" => out.push(StyleOp::Method("height_max_content()".to_string())),
            _ => out.push(StyleOp::Assign(format!(
                "s.{field} = Dimension::MaxContent"
            ))),
        },
        _ => {}
    }
}

fn srgba_to_u8(rgba: [f32; 4]) -> [u8; 4] {
    [
        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn fmt_color(rgba: [f32; 4]) -> String {
    let [r, g, b, a] = srgba_to_u8(rgba);
    if a == 0 && r == 0 && g == 0 && b == 0 {
        return "Color::TRANSPARENT".to_string();
    }
    let hex = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    if a == 255 {
        format!("Color::hex(0x{hex:06X})")
    } else {
        format!(
            "Color::hex(0x{hex:06X}).with_alpha({})",
            fmt_f32(rgba[3].clamp(0.0, 1.0))
        )
    }
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn fmt_padding(p: [f32; 4]) -> String {
    let [t, r, b, l] = p;
    if approx_eq(t, r) && approx_eq(r, b) && approx_eq(b, l) {
        format!("padding(Space::Px({}))", fmt_f32(t))
    } else if approx_eq(t, b) && approx_eq(l, r) {
        format!(
            "padding_vh(Space::Px({}), Space::Px({}))",
            fmt_f32(t),
            fmt_f32(r)
        )
    } else {
        format!(
            "padding_edges(Space::Px({}), Space::Px({}), Space::Px({}), Space::Px({}))",
            fmt_f32(t),
            fmt_f32(r),
            fmt_f32(b),
            fmt_f32(l)
        )
    }
}

fn fmt_margin(m: [f32; 4]) -> String {
    let [t, r, b, l] = m;
    if approx_eq(t, r) && approx_eq(r, b) && approx_eq(b, l) {
        format!("margin({})", fmt_f32(t))
    } else if approx_eq(t, b) && approx_eq(l, r) {
        format!("margin_vh({}, {})", fmt_f32(t), fmt_f32(r))
    } else {
        format!(
            "margin_edges({}, {}, {}, {})",
            fmt_f32(t),
            fmt_f32(r),
            fmt_f32(b),
            fmt_f32(l)
        )
    }
}

fn fmt_corner_radius(r: [f32; 4]) -> String {
    let [tl, tr, br, bl] = r;
    if approx_eq(tl, tr) && approx_eq(tr, br) && approx_eq(br, bl) {
        format!("corner_radius(Radius::Px({}))", fmt_f32(tl))
    } else {
        format!(
            "corner_radii([Radius::Px({}), Radius::Px({}), Radius::Px({}), Radius::Px({})])",
            fmt_f32(tl),
            fmt_f32(tr),
            fmt_f32(br),
            fmt_f32(bl)
        )
    }
}

/// Formats `f32` as a clean Rust float literal (always containing a decimal
/// point, trimmed to at most 3 fractional digits without trailing zeros).
fn fmt_f32(v: f32) -> String {
    let clean = if v.abs() < 1e-4 { 0.0 } else { v };
    let rounded = (clean * 1000.0).round() / 1000.0;
    let s = format!("{rounded:.3}");
    let trimmed = s.trim_end_matches('0');
    if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    }
}
