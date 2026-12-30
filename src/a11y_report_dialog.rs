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
    AlignItems, Color, FontWeight, JustifyContent, Overflow, Rect, Signal, Style, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::{Space, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, ControlSize, ScrollController, ToastHost, alert, button,
    dialog_shell, icon_button, interactive_surface, scroll_view, segmented_control_controlled,
    with_control_size,
};

use crate::a11y_audit::{
    AccessibilityAuditReport, AccessibilitySimulation, AuditReportOptions, AuditStatus, WcagLevel,
    WidgetAuditEntry, generate_audit_report, render_html_report, render_json_report,
    render_pdf_report,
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
    a11y_simulation: &Signal<AccessibilitySimulation>,
    toasts: &ToastHost,
    on_reveal: Option<RevealAuditWidget>,
) -> View {
    crate::editor_ui::builder_modal(&state.visible, "a11y-report-modal")
        .content(clone!(
            [
                state,
                project,
                active_screen,
                design_bounds,
                layout_bounds_revision,
                a11y_simulation,
                toasts,
            ],
            move || {
                let proj = project.get();
                let active_idx = active_screen.get();
                let _ = layout_bounds_revision.get();
                let rtl_preview = a11y_simulation.get().rtl_preview;
                let bounds = design_bounds.borrow();
                let level = state.wcag_level.get();
                let report = generate_audit_report(
                    &proj,
                    Some(LayoutGeometry {
                        active_screen: active_idx,
                        design_bounds: &bounds,
                        rtl_preview,
                    }),
                    AuditReportOptions {
                        level,
                        check_color_blindness: true,
                    },
                );
                build_dialog_content(&state, &report, &toasts, on_reveal.as_ref())
            }
        ))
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
    with_control_size(ControlSize::Small, || {
        build_dialog_content_inner(state, report, toasts, on_reveal)
    })
}

fn build_dialog_content_inner(
    state: &A11yReportDialogState,
    report: &AccessibilityAuditReport,
    toasts: &ToastHost,
    on_reveal: Option<&RevealAuditWidget>,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();

    let level = state.wcag_level.get();
    let status_filter = state.status_filter.get();
    let screen_filter = state.screen_filter.get();

    // ── Header trailing controls ────────────────────────────────────────
    let header_trailing = hstack(vec![
        Tooltip::new(
            "WCAG AA (4.5:1 normal text, 3:1 large) vs. WCAG AAA (7:1 normal, 4.5:1 large)",
        )
        .key("a11y-report-wcag-level")
        .placement(OverlayAlignment::Bottom)
        .trigger(
            segmented_control_controlled(
                &["WCAG AA", "WCAG AAA"],
                Some(usize::from(level == WcagLevel::Aaa)),
                clone!([state.wcag_level => level_sig], move |idx| {
                    level_sig.set(if idx == 1 {
                        WcagLevel::Aaa
                    } else {
                        WcagLevel::Aa
                    });
                }),
            )
            .key("a11y-report-wcag-level")
            .label("WCAG conformance level")
            .build(),
        )
        .build(),
        icon_button(
            lumina_ui::WidgetIcons::builtin().close,
            "Close accessibility report",
        )
        .size(12.0)
        .color(tc.text_secondary)
        .on_click(clone!([state.visible => visible], move || visible.set(false)))
        .build()
        .key("a11y-report-close-x"),
    ])
    .gap(Space::Sm)
    .build();

    // ── Scorecard + Filter Bar (sticky, flex_shrink = 0) ────────────────
    let score_color = if report.total_failures > 0 {
        tc.error
    } else if report.total_warnings > 0 {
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
                label(title).caption().build(),
                label(value)
                    .subheading()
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
                .min_width(0.0)
                .gap(Space::Sm)
                .flex_shrink(0.0),
        )
        .children(vec![
            make_kpi("Score", format!("{}%", report.score_percent), score_color),
            make_kpi("Failed", format!("{}", report.total_failures), tc.error),
            make_kpi("Warnings", format!("{}", report.total_warnings), tc.warning),
            make_kpi("Passed", format!("{}", report.pass_widgets), tc.success),
            make_kpi(
                "Tab Stops",
                format!("{}", report.focusable_widgets),
                tc.text,
            ),
        ]);

    let make_filter_pill =
        |key: String, text: String, active: bool, tone: Color, on_click: Box<dyn Fn()>| -> View {
            interactive_surface(
                label(&text)
                    .caption()
                    .color(if active { tone } else { tc.text_secondary })
                    .weight(if active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Medium
                    })
                    .build()
                    .with_style(|s| s.pointer_events_none()),
            )
            .key(key)
            .label(text)
            .active(active)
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
            .on_click(on_click)
            .build()
            .with_style(|s| s.height(22.0).center().flex_shrink(0.0))
        };

    let mut status_items: Vec<View> = Vec::new();
    status_items.push(make_filter_pill(
        "a11y-filter-all".into(),
        format!("All ({})", report.total_widgets),
        status_filter.is_none(),
        tc.primary,
        clone!([state.status_filter => sf], Box::new(move || sf.set(None))),
    ));
    status_items.push(make_filter_pill(
        "a11y-filter-fail".into(),
        format!("Fail ({})", report.fail_widgets),
        status_filter == Some(AuditStatus::Fail),
        tc.error,
        clone!(
            [state.status_filter => sf],
            Box::new(move || sf.set(Some(AuditStatus::Fail)))
        ),
    ));
    status_items.push(make_filter_pill(
        "a11y-filter-warn".into(),
        format!("Warn ({})", report.warning_widgets),
        status_filter == Some(AuditStatus::Warning),
        tc.warning,
        clone!(
            [state.status_filter => sf],
            Box::new(move || sf.set(Some(AuditStatus::Warning)))
        ),
    ));
    status_items.push(make_filter_pill(
        "a11y-filter-pass".into(),
        format!("Pass ({})", report.pass_widgets),
        status_filter == Some(AuditStatus::Pass),
        tc.success,
        clone!(
            [state.status_filter => sf],
            Box::new(move || sf.set(Some(AuditStatus::Pass)))
        ),
    ));

    let mut filter_rows: Vec<View> = vec![
        View::new()
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .align(AlignItems::Center)
                    .gap(Space::Xs)
                    .flex_shrink(0.0),
            )
            .children(status_items),
    ];

    if report.screens.len() > 1 {
        let mut screen_pills: Vec<View> = Vec::with_capacity(report.screens.len() + 1);
        screen_pills.push(make_filter_pill(
            "a11y-screen-all".into(),
            "All Screens".into(),
            screen_filter.is_none(),
            tc.primary,
            clone!([state.screen_filter => sc], Box::new(move || sc.set(None))),
        ));
        for sc in &report.screens {
            let s_idx = sc.screen_idx;
            screen_pills.push(make_filter_pill(
                format!("a11y-screen-{s_idx}"),
                sc.screen_name.clone(),
                screen_filter == Some(s_idx),
                tc.primary,
                clone!(
                    [state.screen_filter => sc_sig],
                    Box::new(move || sc_sig.set(Some(s_idx)))
                ),
            ));
        }
        // Chunk screen pills into wrapping rows of up to 5 so 6+ screens never
        // overflow horizontally past the modal edge.
        let mut iter = screen_pills.into_iter();
        loop {
            let chunk: Vec<View> = iter.by_ref().take(5).collect();
            if chunk.is_empty() {
                break;
            }
            filter_rows.push(
                View::new()
                    .style(
                        Style::new()
                            .row()
                            .width_percent(100.0)
                            .align(AlignItems::Center)
                            .gap(Space::Xs)
                            .flex_shrink(0.0),
                    )
                    .children(chunk),
            );
        }
    }

    let filter_row = vstack(filter_rows)
        .gap(Space::Xs)
        .build()
        .key("a11y-report-filters")
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let summary_band = View::new()
        .key("a11y-report-summary")
        .style(
            Style::new()
                .column()
                .width_percent(100.0)
                .min_width(0.0)
                .gap(Space::Sm)
                .padding_vh(Space::Px(10.0), Space::Px(14.0))
                .background(tc.background)
                .flex_shrink(0.0),
        )
        .children(vec![kpi_row, filter_row]);

    // ── Scrollable Audit Body (flex_grow = 1, min_height = 0) ───────────
    let mut rows: Vec<View> = Vec::new();

    if !report.global_findings.is_empty() && status_filter != Some(AuditStatus::Pass) {
        let mut gf_cards = vec![
            label("Project, Theme & Screen Findings")
                .caption()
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
        rows.push(vstack(gf_cards).gap(Space::Xs).build().fill_width());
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
                        .body()
                        .secondary()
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
    let mut footer_items = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    {
        footer_items.push(
            button("Export HTML\u{2026}")
                .key("a11y-report-export-html")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([report, toasts], move || {
                    let default_name = format!(
                        "{}-a11y-report.html",
                        sanitize_filename(&report.project_name)
                    );
                    let cfg = lumina::FileDialogConfig::new()
                        .title("Export Accessibility Report (HTML)")
                        .default_name(&default_name)
                        .filter(lumina::FileFilter::new("HTML Report", &["html"]));
                    lumina::FileDialog::present_save_file(
                        cfg,
                        clone!([report, toasts], move |path| {
                            let Some(path) = path else {
                                return;
                            };
                            let html = render_html_report(&report);
                            match std::fs::write(&path, html) {
                                Ok(()) => {
                                    toasts.success(format!(
                                        "Saved HTML audit report to {}",
                                        path.display()
                                    ));
                                }
                                Err(e) => {
                                    toasts.error(format!("Failed to write HTML report: {e}"));
                                }
                            }
                        }),
                    );
                }))
                .build(),
        );
        footer_items.push(
            button("Export PDF\u{2026}")
                .key("a11y-report-export-pdf")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([report, toasts], move || {
                    let default_name = format!(
                        "{}-a11y-report.pdf",
                        sanitize_filename(&report.project_name)
                    );
                    let cfg = lumina::FileDialogConfig::new()
                        .title("Export Accessibility Report (PDF)")
                        .default_name(&default_name)
                        .filter(lumina::FileFilter::new("PDF Document", &["pdf"]));
                    lumina::FileDialog::present_save_file(
                        cfg,
                        clone!([report, toasts], move |path| {
                            let Some(path) = path else {
                                return;
                            };
                            let pdf_bytes = render_pdf_report(&report);
                            match std::fs::write(&path, pdf_bytes) {
                                Ok(()) => {
                                    toasts.success(format!(
                                        "Saved PDF audit report to {}",
                                        path.display()
                                    ));
                                }
                                Err(e) => {
                                    toasts.error(format!("Failed to write PDF report: {e}"));
                                }
                            }
                        }),
                    );
                }))
                .build(),
        );
    }
    #[cfg(target_arch = "wasm32")]
    {
        footer_items.push(
            button("Copy HTML")
                .key("a11y-report-copy-html")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([report, toasts], move || {
                    let html = render_html_report(&report);
                    copy_report_text(&html, &toasts, "HTML audit report");
                }))
                .build(),
        );
        footer_items.push(
            button("Download PDF")
                .key("a11y-report-export-pdf")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([report, toasts], move || {
                    let default_name = format!(
                        "{}-a11y-report.pdf",
                        crate::pdf_export::sanitize_pdf_filename(&report.project_name)
                    );
                    let pdf_bytes = render_pdf_report(&report);
                    match crate::pdf_export::trigger_browser_download_pdf(&default_name, &pdf_bytes)
                    {
                        Ok(()) => {
                            toasts.success(format!("Downloaded {default_name}"));
                        }
                        Err(e) => {
                            toasts.error(format!("Failed to download PDF report: {e}"));
                        }
                    }
                }))
                .build(),
        );
    }

    footer_items.push(
        button("Copy JSON")
            .key("a11y-report-copy-json")
            .variant(ButtonVariant::Ghost)
            .on_click(clone!([report, toasts], move || {
                match render_json_report(&report) {
                    Ok(json) => {
                        copy_report_text(&json, &toasts, "JSON audit report");
                    }
                    Err(e) => {
                        toasts.error(format!("Failed to serialize JSON report: {e}"));
                    }
                }
            }))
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

    let screen_count = report.screens.len();
    let widget_count = report.total_widgets;
    dialog_shell("Accessibility Audit Report", dialog_body)
        .subtitle(format!(
            "{} \u{00B7} {} \u{00B7} {} screen{} \u{00B7} {} widget{}",
            report.project_name,
            report.theme_name,
            screen_count,
            if screen_count == 1 { "" } else { "s" },
            widget_count,
            if widget_count == 1 { "" } else { "s" },
        ))
        .header_trailing(header_trailing)
        .footer_leading(footer_leading)
        .confirm_label("Close")
        .on_confirm(clone!([state.visible => visible], move || visible.set(false)))
        .size(dlg_w, dlg_h)
        .build()
        .key("a11y-report-dialog")
        .with_style(|mut s| {
            s.max_width = lumina::Dimension::Percent(94.0);
            s.max_height = lumina::Dimension::Percent(92.0);
            s.min_width = lumina::Dimension::Px(0.0);
            s
        })
}

fn build_widget_audit_row(
    w: &WidgetAuditEntry,
    visible: Signal<bool>,
    on_reveal: Option<&RevealAuditWidget>,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let tc = theme.colors();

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
                    .caption()
                    .color(tone)
                    .weight(FontWeight::Bold)
                    .build(),
            ),
        label(format!(
            "{} \u{203A} {} ({})",
            w.screen_name, w.node_name, w.widget_type
        ))
        .body()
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
                    .caption()
                    .build(),
            ),
        spacer().into(),
    ];

    if let Some(reveal) = on_reveal {
        let screen_idx = w.screen_idx;
        top_row_items.push(
            Tooltip::new("Close report and select this widget on the canvas")
                .key(format!("a11y-show-tip-{}", w.node_id))
                .placement(OverlayAlignment::Top)
                .trigger(
                    interactive_surface(
                        label("Show on canvas")
                            .caption()
                            .color(crate::theme::accent_ink(tc.primary, tc.surface))
                            .weight(FontWeight::Medium)
                            .build()
                            .with_style(|s| s.pointer_events_none()),
                    )
                    .label(format!("Show {} on canvas", w.node_name))
                    .padding_vh(Space::Px(0.0), Space::Px(8.0))
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .on_click(clone!([reveal => cb, w.node_id => node_id], move || {
                        visible.set(false);
                        cb(screen_idx, &node_id);
                    }))
                    .build()
                    .with_style(|s| s.height(22.0).center().flex_shrink(0.0)),
                )
                .build(),
        );
    }

    let mut card_children = vec![
        hstack(top_row_items).gap(Space::Sm).build().fill_width(),
        label(format!("Screen reader: \"{}\"", w.announcement))
            .caption()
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
            )).caption()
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

    #[test]
    fn screen_filter_pills_wrap_cleanly_for_many_screens() {
        let mut proj = Project::new("ManyScreensProject");
        for i in 1..=8 {
            proj.screens.push(Screen::new(&format!("Screen {i}")));
        }

        let report = generate_audit_report(&proj, None, AuditReportOptions::default());
        assert_eq!(report.screens.len(), 9);

        let state = A11yReportDialogState::new();
        let toasts = ToastHost::new();
        let view = build_dialog_content(&state, &report, &toasts, None);

        let mut tree = ViewTree::new(view).expect("ViewTree");
        tree.compute_layout(900.0, 700.0).expect("compute_layout");

        let filters_id = tree
            .find_view_by_key("a11y-report-filters")
            .expect("filters");
        let filters = tree.get_bounds(filters_id).expect("filters bounds");
        let viewport_id = tree
            .find_view_by_key("a11y-report-viewport")
            .expect("viewport");
        let viewport = tree.get_bounds(viewport_id).expect("viewport bounds");

        assert!(
            viewport.height >= 220.0,
            "viewport crushed with 9 screens: {viewport:?}"
        );
        for i in 0..9 {
            let key = format!("a11y-screen-{i}");
            let pid = tree
                .find_view_by_key(&key)
                .unwrap_or_else(|| panic!("missing pill {key}"));
            let pb = tree.get_bounds(pid).expect("pill bounds");
            assert!(
                pb.x + pb.width <= filters.x + filters.width + 0.5,
                "screen pill {key} overflowed filter bar: {pb:?} vs {filters:?}"
            );
        }
    }

    #[test]
    fn a11y_report_dialog_clamps_within_720px_viewport() {
        let proj = Project::new("NarrowA11yReport");
        let report = generate_audit_report(&proj, None, AuditReportOptions::default());
        let state = A11yReportDialogState::new();
        let toasts = ToastHost::new();
        let view = build_dialog_content(&state, &report, &toasts, None);

        let mut tree = ViewTree::new(
            View::new()
                .style(Style::new().width(720.0).height(640.0))
                .child(view),
        )
        .expect("ViewTree");
        tree.compute_layout(720.0, 640.0).expect("720px layout");

        let dlg_id = tree.find_view_by_key("a11y-report-dialog").expect("dialog");
        let dlg = tree.get_bounds(dlg_id).expect("dialog bounds");
        let kpi_id = tree.find_view_by_key("a11y-report-kpis").expect("kpis");
        let kpi = tree.get_bounds(kpi_id).expect("kpi bounds");

        assert!(
            dlg.width <= 720.0,
            "a11y report dialog overflowed 720px viewport: {dlg:?}"
        );
        assert!(
            kpi.x + kpi.width <= dlg.x + dlg.width + 0.5,
            "kpi row overflowed dialog width: {kpi:?} vs {dlg:?}"
        );
    }
}
