//! Accessibility Audit Report modal (§4.4).
//!
//! Displays a live WCAG AA/AAA accessibility audit report for the active
//! project with overall score, per-widget pass/warning/fail status, screen
//! reader announcement previews, CVD contrast readouts, concrete remediation
//! steps, "Show me" canvas navigation, and one-click HTML / PDF / JSON export.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, JustifyContent, Overflow, Rect, Role, Signal,
    Style, StyleOverride, View,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, ControlSize, ScrollController, ToastHost, alert, button,
    dialog_shell, scroll_view, segmented_control_controlled,
};

#[cfg(not(target_arch = "wasm32"))]
use crate::a11y_audit::render_pdf_report;
use crate::a11y_audit::{
    AccessibilityAuditReport, AuditReportOptions, AuditStatus, WcagLevel, WidgetAuditEntry,
    generate_audit_report, render_html_report, render_json_report,
};
use crate::description::Project;
use crate::design_lint::LayoutGeometry;

/// Callback invoked when the user clicks "Show me" on a widget row (`screen_idx`, `node_id`).
pub type RevealAuditWidget = Rc<dyn Fn(usize, &str)>;

/// Reactive state for the Accessibility Audit Report modal.
#[derive(Clone)]
pub struct A11yReportDialogState {
    pub visible: Signal<bool>,
    pub wcag_level: Signal<WcagLevel>,
    pub status_filter: Signal<Option<AuditStatus>>,
    pub screen_filter: Signal<Option<usize>>,
    pub scroll: ScrollController,
}

impl A11yReportDialogState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            wcag_level: Signal::new(WcagLevel::Aa),
            status_filter: Signal::new(None),
            screen_filter: Signal::new(None),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("a11y-report-list"),
        }
    }

    pub fn open(&self) {
        self.status_filter.set(None);
        self.screen_filter.set(None);
        self.visible.set(true);
    }
}

impl Default for A11yReportDialogState {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds the Accessibility Audit Report modal.
#[allow(clippy::too_many_arguments)]
pub fn build_a11y_report_dialog(
    state: &A11yReportDialogState,
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    design_bounds: &Rc<RefCell<HashMap<String, Rect>>>,
    layout_bounds_revision: &Signal<u64>,
    toasts: &ToastHost,
    on_reveal: Option<RevealAuditWidget>,
) -> View {
    let state = state.clone();
    let project = project.clone();
    let active_screen = active_screen.clone();
    let design_bounds = design_bounds.clone();
    let layout_bounds_revision = layout_bounds_revision.clone();
    let toasts = toasts.clone();

    crate::editor_ui::builder_modal(&state.visible, "a11y-report-modal")
        .content(move || {
            let proj = project.get();
            let active_idx = active_screen.get();
            let _ = layout_bounds_revision.get();
            let bounds = design_bounds.borrow();
            let level = state.wcag_level.get();
            let report = generate_audit_report(
                &proj,
                Some(LayoutGeometry {
                    active_screen: active_idx,
                    design_bounds: &bounds,
                }),
                AuditReportOptions {
                    level,
                    check_color_blindness: true,
                },
            );
            build_dialog_content(&state, &report, &toasts, on_reveal.as_ref())
        })
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

fn build_dialog_content(
    state: &A11yReportDialogState,
    report: &AccessibilityAuditReport,
    toasts: &ToastHost,
    on_reveal: Option<&RevealAuditWidget>,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let subheading = theme.text_style(TextTier::Subheading);
    let body = theme.text_style(TextTier::Body);
    let caption = theme.text_style(TextTier::Caption);

    let level = state.wcag_level.get();
    let status_filter = state.status_filter.get();
    let screen_filter = state.screen_filter.get();

    // ── Header trailing controls ────────────────────────────────────────
    let level_sig = state.wcag_level.clone();
    let close_top = state.visible.clone();
    let header_trailing = hstack(vec![
        segmented_control_controlled(
            &["WCAG AA", "WCAG AAA"],
            Some(usize::from(level == WcagLevel::Aaa)),
            move |idx| {
                level_sig.set(if idx == 1 {
                    WcagLevel::Aaa
                } else {
                    WcagLevel::Aa
                });
            },
        )
        .key("a11y-report-wcag-level")
        .label("WCAG conformance level")
        .size(ControlSize::Small)
        .theme(&*theme)
        .build(),
        button("\u{00D7}")
            .key("a11y-report-close-x")
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(&*theme)
            .on_click(move || close_top.set(false))
            .build()
            .label("Close accessibility report"),
    ])
    .gap(Space::Sm)
    .build();

    // ── Scorecard + Filter Bar (sticky, flex_shrink = 0) ────────────────
    let score_color = if report.fail_widgets > 0 {
        tc.error
    } else if report.warning_widgets > 0 {
        tc.warning
    } else {
        tc.success
    };

    let make_kpi = |title: &str, value: String, tone: Color| -> View {
        View::new()
            .style(
                Style::new()
                    .column()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .padding_vh(Space::Px(8.0), Space::Px(10.0))
                    .gap(Space::Px(2.0))
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border.with_alpha(0.75))
                    .corner_radius(Radius::Sm),
            )
            .children(vec![
                label(title)
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
                label(value)
                    .typography(subheading)
                    .color(tone)
                    .weight(FontWeight::Bold)
                    .build(),
            ])
    };

    let kpi_row = View::new()
        .key("a11y-report-kpis")
        .style(
            Style::new()
                .row()
                .width_percent(100.0)
                .gap(Space::Sm)
                .flex_shrink(0.0),
        )
        .children(vec![
            make_kpi("Score", format!("{}%", report.score_percent), score_color),
            make_kpi("Failed", format!("{}", report.fail_widgets), tc.error),
            make_kpi(
                "Warnings",
                format!("{}", report.warning_widgets),
                tc.warning,
            ),
            make_kpi("Passed", format!("{}", report.pass_widgets), tc.success),
            make_kpi(
                "Tab Stops",
                format!("{}", report.focusable_widgets),
                tc.text,
            ),
        ]);

    let make_filter_pill =
        |key: String, text: String, active: bool, tone: Color, on_click: Box<dyn Fn()>| -> View {
            View::new()
                .key(key)
                .role(Role::Button)
                .label(text.clone())
                .style(
                    Style::new()
                        .height(22.0)
                        .padding_vh(Space::Px(0.0), Space::Px(8.0))
                        .background(if active {
                            tone.with_alpha(0.18)
                        } else {
                            tc.surface_elevated
                        })
                        .border(
                            1.0,
                            if active {
                                tone.with_alpha(0.65)
                            } else {
                                tc.border.with_alpha(0.6)
                            },
                        )
                        .corner_radius(Radius::Full)
                        .center()
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label(text)
                        .typography(caption)
                        .color(if active { tone } else { tc.text_secondary })
                        .weight(if active {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Medium
                        })
                        .build()
                        .with_style(|s| s.pointer_events_none()),
                )
                .on_click(on_click)
        };

    let mut filter_items: Vec<View> = Vec::new();
    let sf_all = state.status_filter.clone();
    filter_items.push(make_filter_pill(
        "a11y-filter-all".into(),
        format!("All ({})", report.total_widgets),
        status_filter.is_none(),
        tc.primary,
        Box::new(move || sf_all.set(None)),
    ));
    let sf_fail = state.status_filter.clone();
    filter_items.push(make_filter_pill(
        "a11y-filter-fail".into(),
        format!("Fail ({})", report.fail_widgets),
        status_filter == Some(AuditStatus::Fail),
        tc.error,
        Box::new(move || sf_fail.set(Some(AuditStatus::Fail))),
    ));
    let sf_warn = state.status_filter.clone();
    filter_items.push(make_filter_pill(
        "a11y-filter-warn".into(),
        format!("Warn ({})", report.warning_widgets),
        status_filter == Some(AuditStatus::Warning),
        tc.warning,
        Box::new(move || sf_warn.set(Some(AuditStatus::Warning))),
    ));
    let sf_pass = state.status_filter.clone();
    filter_items.push(make_filter_pill(
        "a11y-filter-pass".into(),
        format!("Pass ({})", report.pass_widgets),
        status_filter == Some(AuditStatus::Pass),
        tc.success,
        Box::new(move || sf_pass.set(Some(AuditStatus::Pass))),
    ));

    if report.screens.len() > 1 {
        filter_items.push(
            View::new().style(
                Style::new()
                    .width(1.0)
                    .height(14.0)
                    .background(tc.border)
                    .flex_shrink(0.0),
            ),
        );
        let sc_all = state.screen_filter.clone();
        filter_items.push(make_filter_pill(
            "a11y-screen-all".into(),
            "All Screens".into(),
            screen_filter.is_none(),
            tc.primary,
            Box::new(move || sc_all.set(None)),
        ));
        for sc in &report.screens {
            let sc_sig = state.screen_filter.clone();
            let s_idx = sc.screen_idx;
            filter_items.push(make_filter_pill(
                format!("a11y-screen-{s_idx}"),
                sc.screen_name.clone(),
                screen_filter == Some(s_idx),
                tc.primary,
                Box::new(move || sc_sig.set(Some(s_idx))),
            ));
        }
    }

    let filter_row = View::new()
        .key("a11y-report-filters")
        .style(
            Style::new()
                .row()
                .width_percent(100.0)
                .align(AlignItems::Center)
                .gap(Space::Xs)
                .overflow(Overflow::Hidden)
                .flex_shrink(0.0),
        )
        .children(filter_items);

    let summary_band = View::new()
        .key("a11y-report-summary")
        .style(
            Style::new()
                .column()
                .width_percent(100.0)
                .gap(Space::Sm)
                .padding_vh(Space::Px(10.0), Space::Px(18.0))
                .background(tc.background)
                .flex_shrink(0.0),
        )
        .children(vec![kpi_row, filter_row]);

    // ── Scrollable Audit Body (flex_grow = 1, min_height = 0) ───────────
    let mut rows: Vec<View> = Vec::new();

    if !report.global_findings.is_empty() && status_filter != Some(AuditStatus::Pass) {
        let mut gf_cards = vec![
            label("Project, Theme & Screen Findings")
                .typography(caption)
                .color(tc.text_secondary)
                .weight(FontWeight::SemiBold)
                .build(),
        ];
        for f in &report.global_findings {
            let variant = if f.status == AuditStatus::Fail {
                AlertVariant::Error
            } else {
                AlertVariant::Warning
            };
            gf_cards.push(
                alert(format!(
                    "[{}] {} ({})",
                    f.status.label().to_uppercase(),
                    f.summary,
                    f.wcag_criterion
                ))
                .variant(variant)
                .detail(format!("Fix: {}", f.remediation))
                .compact()
                .build(),
            );
        }
        rows.push(
            vstack(gf_cards)
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0)),
        );
    }

    let filtered_widgets: Vec<&WidgetAuditEntry> = report
        .widgets
        .iter()
        .filter(|w| status_filter.is_none_or(|s| w.status == s))
        .filter(|w| screen_filter.is_none_or(|s| w.screen_idx == s))
        .collect();

    if filtered_widgets.is_empty() {
        rows.push(
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .padding(Space::Lg)
                        .center(),
                )
                .child(
                    label("No widgets match the active filter.")
                        .typography(body)
                        .color(tc.text_secondary)
                        .build(),
                ),
        );
    } else {
        for w in filtered_widgets {
            rows.push(build_widget_audit_row(
                w,
                state.visible.clone(),
                on_reveal,
                &*theme,
            ));
        }
    }

    let list_content = vstack(rows).gap(Space::Sm).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(12.0), Space::Px(18.0))
    });

    let scroller = scroll_view(list_content)
        .controller(&state.scroll)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        });

    let body_viewport = View::new()
        .key("a11y-report-viewport")
        .style(
            Style::new()
                .column()
                .width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
                .background(tc.background),
        )
        .child(scroller);

    // ── Footer (sticky, flex_shrink = 0) ────────────────────────────────
    let report_html = report.clone();
    let toasts_html = toasts.clone();
    let report_pdf = report.clone();
    let toasts_pdf = toasts.clone();
    let report_json = report.clone();
    let toasts_json = toasts.clone();
    let close_bottom = state.visible.clone();

    let mut footer_items = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        footer_items.push(
            button("Export HTML\u{2026}")
                .key("a11y-report-export-html")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(&*theme)
                .build()
                .on_click(move || {
                    let default_name = format!(
                        "{}-a11y-report.html",
                        sanitize_filename(&report_html.project_name)
                    );
                    let cfg = lumina::FileDialogConfig::new()
                        .title("Export Accessibility Report (HTML)")
                        .default_name(&default_name)
                        .filter(lumina::FileFilter::new("HTML Report", &["html"]));
                    if let Some(path) = lumina::FileDialog::save_file(cfg) {
                        let html = render_html_report(&report_html);
                        match std::fs::write(&path, html) {
                            Ok(()) => {
                                toasts_html.success(format!(
                                    "Saved HTML audit report to {}",
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                toasts_html.error(format!("Failed to write HTML report: {e}"));
                            }
                        }
                    }
                }),
        );
        footer_items.push(
            button("Export PDF\u{2026}")
                .key("a11y-report-export-pdf")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(&*theme)
                .build()
                .on_click(move || {
                    let default_name = format!(
                        "{}-a11y-report.pdf",
                        sanitize_filename(&report_pdf.project_name)
                    );
                    let cfg = lumina::FileDialogConfig::new()
                        .title("Export Accessibility Report (PDF)")
                        .default_name(&default_name)
                        .filter(lumina::FileFilter::new("PDF Document", &["pdf"]));
                    if let Some(path) = lumina::FileDialog::save_file(cfg) {
                        let pdf_bytes = render_pdf_report(&report_pdf);
                        match std::fs::write(&path, pdf_bytes) {
                            Ok(()) => {
                                toasts_pdf.success(format!(
                                    "Saved PDF audit report to {}",
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                toasts_pdf.error(format!("Failed to write PDF report: {e}"));
                            }
                        }
                    }
                }),
        );
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (&report_pdf, &toasts_pdf);
        footer_items.push(
            button("Copy HTML")
                .key("a11y-report-copy-html")
                .variant(ButtonVariant::Secondary)
                .size(ControlSize::Small)
                .theme(&*theme)
                .build()
                .on_click(move || {
                    let html = render_html_report(&report_html);
                    copy_report_text(&html, &toasts_html, "HTML audit report");
                }),
        );
    }

    footer_items.push(
        button("Copy JSON")
            .key("a11y-report-copy-json")
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Small)
            .theme(&*theme)
            .on_click(move || match render_json_report(&report_json) {
                Ok(json) => {
                    copy_report_text(&json, &toasts_json, "JSON audit report");
                }
                Err(e) => {
                    toasts_json.error(format!("Failed to serialize JSON report: {e}"));
                }
            })
            .build(),
    );

    let footer_leading = hstack(footer_items).gap(Space::Sm).build();

    let sep_mid = divider()
        .color(tc.border)
        .build()
        .key("a11y-report-sep-mid");

    let dialog_body = vstack(vec![summary_band, sep_mid, body_viewport])
        .gap(Space::None)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        });

    let density = theme.density().scale;
    let dlg_w = 820.0_f32.min(900.0 / density);
    let dlg_h = 620.0_f32.min(700.0 / density);

    dialog_shell("Accessibility Audit Report", dialog_body)
        .subtitle(format!(
            "{} \u{00B7} {} \u{00B7} {} screens \u{00B7} {} widgets",
            report.project_name,
            report.theme_name,
            report.screens.len(),
            report.total_widgets
        ))
        .header_trailing(header_trailing)
        .footer_leading(footer_leading)
        .confirm_label("Close")
        .on_confirm(move || close_bottom.set(false))
        .size(dlg_w, dlg_h)
        .build()
        .key("a11y-report-dialog")
}

fn build_widget_audit_row(
    w: &WidgetAuditEntry,
    visible: Signal<bool>,
    on_reveal: Option<&RevealAuditWidget>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let caption = theme.text_style(TextTier::Caption);

    let tone = match w.status {
        AuditStatus::Fail => tc.error,
        AuditStatus::Warning => tc.warning,
        AuditStatus::Pass => tc.success,
    };

    let focus_chip = match w.focus_order {
        Some(ord) => format!("Tab #{ord}"),
        None if !w.keyboard_reachable => "Mouse-only".to_string(),
        None => "Static".to_string(),
    };

    let mut top_row_items = vec![
        View::new()
            .style(
                Style::new()
                    .height(18.0)
                    .padding_vh(Space::Px(0.0), Space::Px(7.0))
                    .background(tone.with_alpha(0.16))
                    .border(1.0, tone.with_alpha(0.55))
                    .corner_radius(Radius::Full)
                    .center()
                    .flex_shrink(0.0),
            )
            .child(
                label(w.status.label().to_uppercase())
                    .typography(caption)
                    .color(tone)
                    .weight(FontWeight::Bold)
                    .build(),
            ),
        label(format!(
            "{} \u{203A} {} ({})",
            w.screen_name, w.node_name, w.widget_type
        ))
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build()
        .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
        View::new()
            .style(
                Style::new()
                    .height(18.0)
                    .padding_vh(Space::Px(0.0), Space::Px(6.0))
                    .background(tc.surface)
                    .border(1.0, tc.border.with_alpha(0.75))
                    .corner_radius(Radius::Sm)
                    .center()
                    .flex_shrink(0.0),
            )
            .child(
                label(format!("{} \u{00B7} {}", w.semantic_role, focus_chip))
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
            ),
        spacer().into(),
    ];

    if let Some(reveal) = on_reveal {
        let cb = Rc::clone(reveal);
        let screen_idx = w.screen_idx;
        let node_id = w.node_id.clone();
        top_row_items.push(
            View::new()
                .role(Role::Button)
                .label(format!("Show {} on canvas", w.node_name))
                .style(
                    Style::new()
                        .height(22.0)
                        .padding_vh(Space::Px(0.0), Space::Px(8.0))
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .center()
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(tc.hover_on(tc.surface)))
                .child(
                    label("Show me")
                        .typography(caption)
                        .color(crate::theme::accent_ink(tc.primary, tc.surface))
                        .weight(FontWeight::Medium)
                        .build()
                        .with_style(|s| s.pointer_events_none()),
                )
                .on_click(move || {
                    visible.set(false);
                    cb(screen_idx, &node_id);
                }),
        );
    }

    let mut card_children = vec![
        hstack(top_row_items)
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        label(format!("Screen reader: \"{}\"", w.announcement))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
    ];

    if let Some(c) = &w.contrast {
        card_children.push(
            label(format!(
                "Contrast: {:.2}:1 ({}) \u{00B7} Deutan {:.2}:1 \u{00B7} Protan {:.2}:1 \u{00B7} Tritan {:.2}:1",
                c.normal_ratio,
                if c.passes_aaa {
                    "AAA"
                } else if c.passes_aa {
                    "AA"
                } else {
                    "Fail"
                },
                c.deuteranopia_ratio,
                c.protanopia_ratio,
                c.tritanopia_ratio
            ))
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        );
    }

    for f in &w.findings {
        let variant = if f.status == AuditStatus::Fail {
            AlertVariant::Error
        } else {
            AlertVariant::Warning
        };
        card_children.push(
            alert(format!("{} ({})", f.summary, f.wcag_criterion))
                .variant(variant)
                .detail(format!("Remediation: {}", f.remediation))
                .compact()
                .build(),
        );
    }

    View::new()
        .key(format!("a11y-row-{}-{}", w.screen_idx, w.node_id))
        .style(
            Style::new()
                .column()
                .width_percent(100.0)
                .gap(Space::Px(5.0))
                .padding(Space::Sm)
                .background(tc.surface_elevated)
                .border(1.0, tc.border.with_alpha(0.75))
                .corner_radius(Radius::Sm)
                .justify(JustifyContent::Start),
        )
        .children(card_children)
}

fn copy_report_text(text: &str, toasts: &ToastHost, label_desc: &str) {
    crate::editor_ui::copy_to_clipboard(text, toasts, format!("Copied {label_desc} to clipboard"));
}

#[cfg(not(target_arch = "wasm32"))]
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "project".to_string()
    } else {
        trimmed.to_string()
    }
}

// =============================================================================
// Headless Layout Tests (AGENTS.md modal invariant)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{
        ColorValue, NodeStyle, Screen, ScreenPresentation, Widget, WidgetNode,
    };
    use lumina::ViewTree;

    #[test]
    fn a11y_report_dialog_layout_keeps_separators_and_spacious_viewport_under_worst_case() {
        // Worst-case populated project: multiple screens, undismissable overlay
        // (triggers global findings), failing contrast, unlabeled IconButton,
        // mouse-only clickable Panel, and passing buttons.
        let mut proj = Project::new("Stressed A11y Project");
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::IconButton {
                icon: "trash".into(),
                label: String::new(),
                size: Some(20.0),
            })
            .with_name("DeleteBtn"),
        );
        let mut low_c = WidgetNode::new(Widget::Label {
            text: "Faint status copy".into(),
        });
        low_c.style = NodeStyle {
            text_color: Some(ColorValue::hex("#CCCCCC")),
            background: Some(ColorValue::hex("#FFFFFF")),
            ..Default::default()
        };
        proj.screens[0].root.children.push(low_c);
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("ClickableCard")
                .with_event("on_click", "OpenCard"),
        );
        for i in 0..8 {
            proj.screens[0]
                .root
                .children
                .push(WidgetNode::new(Widget::Button {
                    text: format!("Action {i}"),
                    variant: crate::description::ButtonVariant::Primary,
                    icon: None,
                }));
        }
        let mut trapped_overlay = Screen::new_overlay("Trapped Modal", ScreenPresentation::modal());
        trapped_overlay.dismiss_on_backdrop = Some(false);
        trapped_overlay.root.children.clear();
        proj.screens.push(trapped_overlay);

        let report = generate_audit_report(
            &proj,
            None,
            AuditReportOptions {
                level: WcagLevel::Aaa,
                check_color_blindness: true,
            },
        );
        assert!(!report.global_findings.is_empty());
        assert!(report.fail_widgets > 0);

        let state = A11yReportDialogState::new();
        state.wcag_level.set(WcagLevel::Aaa);
        let toasts = ToastHost::new();
        let view = build_dialog_content(&state, &report, &toasts, None);

        let mut tree = ViewTree::new(view).expect("ViewTree");
        tree.compute_layout(900.0, 700.0).expect("compute_layout");

        let bounds = |k: &str| {
            let id = tree
                .find_view_by_key(k)
                .unwrap_or_else(|| panic!("missing key {k}"));
            tree.get_bounds(id)
                .unwrap_or_else(|| panic!("missing bounds {k}"))
        };

        let header = bounds("dialog-shell-header");
        let sep_top = bounds("dialog-shell-top-sep");
        let summary = bounds("a11y-report-summary");
        let sep_mid = bounds("a11y-report-sep-mid");
        let viewport = bounds("a11y-report-viewport");
        let sep_bot = bounds("dialog-shell-bottom-sep");
        let footer = bounds("dialog-shell-footer");
        let wcag_toggle = bounds("a11y-report-wcag-level");

        // All 1px separators must remain non-collapsed.
        assert!(sep_top.height >= 1.0, "sep_top collapsed: {sep_top:?}");
        assert!(sep_mid.height >= 1.0, "sep_mid collapsed: {sep_mid:?}");
        assert!(sep_bot.height >= 1.0, "sep_bot collapsed: {sep_bot:?}");

        // Regions must stack flush against each 1px separator.
        assert!((sep_top.y - (header.y + header.height)).abs() < 0.5);
        assert!((summary.y - (sep_top.y + sep_top.height)).abs() < 0.5);
        assert!((sep_mid.y - (summary.y + summary.height)).abs() < 0.5);
        assert!((viewport.y - (sep_mid.y + sep_mid.height)).abs() < 0.5);
        assert!((sep_bot.y - (viewport.y + viewport.height)).abs() < 0.5);
        assert!((footer.y - (sep_bot.y + sep_bot.height)).abs() < 0.5);

        // Header trailing WCAG toggle must have non-zero width and stay inside header.
        assert!(
            wcag_toggle.width >= 40.0 && wcag_toggle.height >= 20.0,
            "wcag toggle collapsed unexpectedly: {wcag_toggle:?}"
        );
        assert!(
            wcag_toggle.x + wcag_toggle.width <= header.x + header.width + 0.5,
            "wcag toggle overflowed header: {wcag_toggle:?} vs {header:?}"
        );

        // Primary scrollable viewport must retain generous usable height.
        assert!(
            viewport.height >= 260.0,
            "viewport crushed under populated AAA report: {viewport:?}"
        );
    }
}
