//! Collapsible Design Lint workspace panel (§1.8).
//!
//! Displays live contrast, layout, readability, accessibility, and behavior
//! findings across the project with severity/category/widget filters,
//! per-issue suppression, one-click fixes, and "Show me" navigation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use lumina::{
    AlignItems, CursorStyle, EventResult, JustifyContent, Overflow, Rect, Role, Signal, Style,
    StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    ButtonVariant, ControlSize, ScrollController, ToastHost, ToastVariant, button, scroll_view,
    toast,
};
use lumina_ui::{ActionRegistry, Radius, StyledText};

use crate::description::Project;
use crate::design_lint::{
    LayoutGeometry, LintCategory, LintFix, LintIssue, LintReport, LintSeverity, LintTarget,
    evaluate_project,
};
use crate::edit;
use crate::undo::UndoStack;

/// Callback executed when the user clicks "Show me" on a lint issue.
pub type RevealLintTarget = Rc<dyn Fn(&LintTarget)>;

/// Reactive state for the collapsible Design Lint bottom drawer.
#[derive(Clone)]
pub struct LintPanelState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    design_bounds: Rc<RefCell<HashMap<String, Rect>>>,
    layout_bounds_revision: Signal<u64>,
    /// Whether the Design Lint panel is currently expanded.
    pub open: Signal<bool>,
    /// Persistent height (logical px) of the bottom Design Lint drawer when open.
    pub drawer_height: Signal<f32>,
    /// Optional severity filter (`None` = all severities).
    pub severity_filter: Signal<Option<LintSeverity>>,
    /// Optional category filter (`None` = all categories).
    pub category_filter: Signal<Option<LintCategory>>,
    /// Optional widget node ID filter (set when clicking a canvas lint badge).
    pub node_filter: Signal<Option<String>>,
    /// When `true`, displays suppressed issues with a "Restore" action instead of active issues.
    pub show_suppressed: Signal<bool>,
    /// Scroll state for the issue list.
    pub scroll: ScrollController,
    /// Navigation callback ("Show me").
    on_reveal: Option<RevealLintTarget>,
    /// Live visibility of on-canvas lint badges (shared with CanvasState/Preferences).
    badges_visible: Signal<bool>,
    /// Shared action registry for displaying the live `Shift+L` shortcut in tooltips.
    actions: ActionRegistry,
    /// Callback invoked when the user clicks the header `Canvas Badges` toggle pill.
    on_toggle_badges: Option<Rc<dyn Fn()>>,
    /// Callback invoked when the user clicks the header `Audit Report` button (§4.4).
    on_open_audit_report: Option<Rc<dyn Fn()>>,
}

impl LintPanelState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        design_bounds: Rc<RefCell<HashMap<String, Rect>>>,
        layout_bounds_revision: Signal<u64>,
    ) -> Self {
        Self {
            project,
            active_screen,
            undo,
            toasts,
            design_bounds,
            layout_bounds_revision,
            open: Signal::new(false),
            drawer_height: Signal::new(220.0),
            severity_filter: Signal::new(None),
            category_filter: Signal::new(None),
            node_filter: Signal::new(None),
            show_suppressed: Signal::new(false),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("lint-panel"),
            on_reveal: None,
            badges_visible: Signal::new(true),
            actions: crate::keybindings::default_registry(),
            on_toggle_badges: None,
            on_open_audit_report: None,
        }
    }

    /// Connects the header `Audit Report` button to the Accessibility Audit modal (§4.4).
    pub fn with_on_open_audit_report(mut self, f: impl Fn() + 'static) -> Self {
        self.on_open_audit_report = Some(Rc::new(f));
        self
    }

    /// Connects "Show me" clicks to workspace navigation.
    pub fn with_on_reveal(mut self, f: impl Fn(&LintTarget) + 'static) -> Self {
        self.on_reveal = Some(Rc::new(f));
        self
    }

    /// Connects the header `Canvas Badges` toggle pill to the live visibility
    /// signal, action registry (for shortcut tooltips), and persisted toggle callback.
    pub fn with_badges_toggle(
        mut self,
        badges_visible: Signal<bool>,
        actions: ActionRegistry,
        on_toggle: impl Fn() + 'static,
    ) -> Self {
        self.badges_visible = badges_visible;
        self.actions = actions;
        self.on_toggle_badges = Some(Rc::new(on_toggle));
        self
    }

    /// Toggles panel open/closed state.
    pub fn toggle(&self) {
        let next = !self.open.get_untracked();
        self.open.set(next);
        if next {
            self.node_filter.set(None);
        }
    }

    /// Opens the panel filtered to a specific widget node (from canvas badge click).
    pub fn open_for_node(&self, node_id: String) {
        self.severity_filter.set(None);
        self.category_filter.set(None);
        self.show_suppressed.set(false);
        self.node_filter.set(Some(node_id));
        self.open.set(true);
    }

    /// Opens the panel filtered to blocking errors (from Export gate).
    pub fn open_errors(&self) {
        self.severity_filter.set(Some(LintSeverity::Error));
        self.category_filter.set(None);
        self.node_filter.set(None);
        self.show_suppressed.set(false);
        self.open.set(true);
    }

    /// Opens the panel showing all active issues.
    pub fn open_all(&self) {
        self.severity_filter.set(None);
        self.category_filter.set(None);
        self.node_filter.set(None);
        self.show_suppressed.set(false);
        self.open.set(true);
    }

    /// Evaluates the current project reactively (subscribing to `project`,
    /// `active_screen`, and `layout_bounds_revision`).
    pub fn evaluate_live(&self) -> LintReport {
        let proj = self.project.get();
        let screen_idx = self.active_screen.get();
        let _ = self.layout_bounds_revision.get();
        let bounds = self.design_bounds.borrow();
        evaluate_project(
            &proj,
            Some(LayoutGeometry {
                active_screen: screen_idx,
                design_bounds: &bounds,
            }),
        )
    }

    /// Builds the collapsible Design Lint panel UI.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let heading = theme.text_style(TextTier::Subheading);
        let body = theme.text_style(TextTier::Body);
        let caption = theme.text_style(TextTier::Caption);

        let report = self.evaluate_live();
        let sev_filter = self.severity_filter.get();
        let cat_filter = self.category_filter.get();
        let node_filter = self.node_filter.get();
        let show_suppressed = self.show_suppressed.get();

        let err_count = report.error_count();
        let warn_count = report.warning_count();
        let info_count = report.info_count();
        let suppressed_count = report.suppressed_count();

        // ── Header bar (sticky, flex_shrink = 0) ────────────────────────
        let make_sev_pill = |sev: LintSeverity, count: usize, tone: lumina::Color| -> View {
            let active = !show_suppressed && sev_filter == Some(sev);
            let bg = if active {
                tone.with_alpha(0.22)
            } else if count > 0 {
                tone.with_alpha(0.10)
            } else {
                tc.surface_elevated
            };
            let fg = if count > 0 || active {
                tone
            } else {
                tc.text_tertiary
            };
            let sev_sig = self.severity_filter.clone();
            let sup_sig = self.show_suppressed.clone();
            let text = format!("{} {count}", sev.icon_glyph());
            View::new()
                .key(format!("lint-sev-{}", sev.label().to_ascii_lowercase()))
                .role(Role::Button)
                .label(format!("Filter {} ({count})", sev.label()))
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(7.0))
                        .background(bg)
                        .border(
                            1.0,
                            if active {
                                tone.with_alpha(0.65)
                            } else {
                                tc.border.with_alpha(0.45)
                            },
                        )
                        .corner_radius(Radius::Full)
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label(&text)
                        .typography(caption)
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(move || {
                    sup_sig.set(false);
                    if sev_sig.get_untracked() == Some(sev) {
                        sev_sig.set(None);
                    } else {
                        sev_sig.set(Some(sev));
                    }
                })
        };

        let make_cat_chip = |cat: Option<LintCategory>, text: &str| -> View {
            let active = !show_suppressed && cat_filter == cat;
            let bg = if active {
                tc.primary.with_alpha(0.16)
            } else {
                lumina::Color::TRANSPARENT
            };
            let fg = if active {
                tc.primary
            } else {
                tc.text_secondary
            };
            let cat_sig = self.category_filter.clone();
            let sup_sig = self.show_suppressed.clone();
            View::new()
                .key(format!("lint-cat-{}", text.to_ascii_lowercase()))
                .role(Role::Button)
                .label(format!("Filter category {text}"))
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(7.0))
                        .background(bg)
                        .corner_radius(Radius::Sm)
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if active {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(text)
                        .typography(caption)
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(move || {
                    sup_sig.set(false);
                    cat_sig.set(cat);
                })
        };

        let mut header_items = vec![
            label("Design Lint")
                .typography(heading)
                .color(tc.text)
                .build()
                .with_style(|s| s.flex_shrink(0.0)),
            make_sev_pill(LintSeverity::Error, err_count, tc.error),
            make_sev_pill(LintSeverity::Warning, warn_count, tc.warning),
            make_sev_pill(LintSeverity::Info, info_count, tc.text_secondary),
            View::new().style(
                Style::new()
                    .width(1.0)
                    .height(14.0)
                    .background(tc.border)
                    .flex_shrink(0.0),
            ),
            make_cat_chip(None, "All"),
        ];
        for cat in LintCategory::ALL {
            header_items.push(make_cat_chip(Some(cat), cat.label()));
        }

        if node_filter.is_some() {
            let nf_sig = self.node_filter.clone();
            header_items.push(
                View::new()
                    .key("lint-node-filter-chip")
                    .role(Role::Button)
                    .label("Clear widget filter")
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(2.0), Space::Px(7.0))
                            .background(tc.primary.with_alpha(0.16))
                            .border(1.0, tc.primary.with_alpha(0.45))
                            .corner_radius(Radius::Full)
                            .cursor(CursorStyle::Pointer)
                            .flex_shrink(0.0),
                    )
                    .child(
                        label("Widget filter \u{00D7}")
                            .typography(caption)
                            .color(tc.primary)
                            .build()
                            .with_style(|s| s.pointer_events(false)),
                    )
                    .on_click(move || nf_sig.set(None)),
            );
        }

        header_items.push(spacer().into());

        // Direct toggle for on-canvas lint badges right where lint issues are reviewed.
        let badges_on = self.badges_visible.get();
        let badges_bg = if badges_on {
            tc.primary.with_alpha(0.16)
        } else {
            tc.surface_elevated
        };
        let badges_border = if badges_on {
            tc.primary.with_alpha(0.45)
        } else {
            tc.border.with_alpha(0.5)
        };
        let badges_fg = if badges_on {
            tc.primary
        } else {
            tc.text_secondary
        };
        let badges_tip = crate::keybindings::tooltip_with_shortcut(
            if badges_on {
                "Hide canvas lint badges"
            } else {
                "Show canvas lint badges"
            },
            &self.actions,
            crate::keybindings::VIEW_LINT_BADGES,
        );
        let badges_dot = View::new().style(
            Style::new()
                .size(6.0, 6.0)
                .corner_radius(Radius::Full)
                .background(if badges_on {
                    tc.primary
                } else {
                    tc.text_tertiary
                })
                .flex_shrink(0.0)
                .pointer_events(false),
        );
        let badges_pill = View::new()
            .key("lint-badges-toggle")
            .role(Role::Button)
            .label(&badges_tip)
            .style(
                Style::new()
                    .padding_vh(Space::Px(2.0), Space::Px(8.0))
                    .background(badges_bg)
                    .border(1.0, badges_border)
                    .corner_radius(Radius::Sm)
                    .cursor(CursorStyle::Pointer)
                    .flex_shrink(0.0),
            )
            .hover_style(StyleOverride::new().background(if badges_on {
                tc.primary.with_alpha(0.22)
            } else {
                tc.hover_overlay
            }))
            .child(
                hstack([
                    badges_dot,
                    label(if badges_on {
                        "Canvas Badges"
                    } else {
                        "Badges Off"
                    })
                    .typography(caption)
                    .color(badges_fg)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
                ])
                .gap(Space::Px(5.0))
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.pointer_events(false)),
            )
            .on_click({
                let vis = self.badges_visible.clone();
                let on_toggle = self.on_toggle_badges.clone();
                move || {
                    if let Some(ref cb) = on_toggle {
                        cb();
                    } else {
                        vis.update(|v| *v = !*v);
                    }
                }
            });
        header_items.push(
            Tooltip::new(badges_tip)
                .trigger(badges_pill)
                .build()
                .key("lint-badges-toggle")
                .with_style(|s| s.flex_shrink(0.0)),
        );

        if let Some(ref on_report) = self.on_open_audit_report {
            let cb = Rc::clone(on_report);
            let report_pill = View::new()
                .key("lint-a11y-report-btn")
                .role(Role::Button)
                .label("Open Accessibility Audit Report")
                .style(
                    Style::new()
                        .padding_vh(Space::Px(2.0), Space::Px(8.0))
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border.with_alpha(0.6))
                        .corner_radius(Radius::Sm)
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(tc.hover_overlay))
                .child(
                    label("A11y Report")
                        .typography(caption)
                        .color(tc.text)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(move || cb());
            header_items.push(
                Tooltip::new("Open Accessibility Audit Report (HTML / PDF / JSON)")
                    .trigger(report_pill)
                    .build()
                    .key("lint-a11y-report-tip")
                    .with_style(|s| s.flex_shrink(0.0)),
            );
        }

        if suppressed_count > 0 || show_suppressed {
            let sup_sig = self.show_suppressed.clone();
            let sup_bg = if show_suppressed {
                tc.primary.with_alpha(0.16)
            } else {
                tc.surface_elevated
            };
            let sup_fg = if show_suppressed {
                tc.primary
            } else {
                tc.text_secondary
            };
            header_items.push(
                View::new()
                    .key("lint-suppressed-toggle")
                    .role(Role::Button)
                    .label(format!("Toggle suppressed issues ({suppressed_count})"))
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(2.0), Space::Px(8.0))
                            .background(sup_bg)
                            .border(1.0, tc.border.with_alpha(0.5))
                            .corner_radius(Radius::Sm)
                            .cursor(CursorStyle::Pointer)
                            .flex_shrink(0.0),
                    )
                    .child(
                        label(format!("Suppressed ({suppressed_count})"))
                            .typography(caption)
                            .color(sup_fg)
                            .build()
                            .with_style(|s| s.pointer_events(false)),
                    )
                    .on_click(move || sup_sig.update(|v| *v = !*v)),
            );
        }

        let open_sig = self.open.clone();
        header_items.push(
            button("\u{00D7}")
                .key("lint-panel-close")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Small)
                .theme(&*theme)
                .build()
                .label("Close Design Lint panel")
                .on_click_event(move |_| {
                    open_sig.set(false);
                    EventResult::Consume
                }),
        );

        let header = hstack(header_items)
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .key("lint-panel-header")
            .with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Px(6.0), Space::Px(12.0))
                    .background(tc.surface)
                    .flex_shrink(0.0)
            });

        // ── Filtered issue rows ─────────────────────────────────────────
        let matching: Vec<&LintIssue> = report
            .issues
            .iter()
            .filter(|issue| {
                if issue.suppressed != show_suppressed {
                    return false;
                }
                if !show_suppressed {
                    if let Some(sev) = sev_filter
                        && issue.severity != sev
                    {
                        return false;
                    }
                    if let Some(cat) = cat_filter
                        && issue.category != cat
                    {
                        return false;
                    }
                }
                if let Some(ref nf) = node_filter
                    && issue.target.node_id() != Some(nf.as_str())
                {
                    return false;
                }
                true
            })
            .collect();

        let list_content = if matching.is_empty() {
            let empty_msg = if show_suppressed {
                "No suppressed issues."
            } else if sev_filter.is_some() || cat_filter.is_some() || node_filter.is_some() {
                "No design lint issues match the current filters."
            } else {
                "\u{2713} No design lint issues detected."
            };
            let mut empty_items = vec![
                label(empty_msg)
                    .typography(body)
                    .color(if report.active_count() == 0 && !show_suppressed {
                        tc.success
                    } else {
                        tc.text_secondary
                    })
                    .build(),
            ];
            if sev_filter.is_some()
                || cat_filter.is_some()
                || node_filter.is_some()
                || show_suppressed
            {
                let sf = self.severity_filter.clone();
                let cf = self.category_filter.clone();
                let nf = self.node_filter.clone();
                let sup = self.show_suppressed.clone();
                empty_items.push(
                    button("Clear Filters")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Small)
                        .theme(&*theme)
                        .build()
                        .on_click_event(move |_| {
                            sf.set(None);
                            cf.set(None);
                            nf.set(None);
                            sup.set(false);
                            EventResult::Consume
                        }),
                );
            }
            hstack(empty_items)
                .gap(Space::Md)
                .align(AlignItems::Center)
                .justify(JustifyContent::Center)
                .build()
                .with_style(|s| s.width_percent(100.0).padding(Space::Lg))
        } else {
            let rows: Vec<View> = matching
                .iter()
                .map(|issue| self.build_issue_row(issue, &*theme))
                .collect();
            vstack(rows)
                .gap(Space::Px(0.0))
                .build()
                .with_style(|s| s.width_percent(100.0))
        };

        let scroller = scroll_view(list_content)
            .controller(&self.scroll)
            .build()
            .key("lint-panel-scroll");

        let div = divider().build().key("lint-panel-divider");

        vstack(vec![header, div, scroller])
            .gap(Space::Px(0.0))
            .build()
            .key("lint-panel-root")
            .with_style(|s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
                    .background(tc.background)
            })
    }

    fn build_issue_row(&self, issue: &LintIssue, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let caption = theme.text_style(TextTier::Caption);

        let sev_color = match issue.severity {
            LintSeverity::Error => tc.error,
            LintSeverity::Warning => tc.warning,
            LintSeverity::Info => tc.text_secondary,
        };

        let sev_badge = View::new()
            .style(
                Style::new()
                    .width(20.0)
                    .height(20.0)
                    .background(sev_color.with_alpha(0.14))
                    .corner_radius(Radius::Sm)
                    .justify(JustifyContent::Center)
                    .align(AlignItems::Center)
                    .flex_shrink(0.0),
            )
            .child(
                label(issue.severity.icon_glyph())
                    .typography(caption)
                    .color(sev_color)
                    .build(),
            );

        let cat_tag = View::new()
            .style(
                Style::new()
                    .padding_vh(Space::Px(1.0), Space::Px(5.0))
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border.with_alpha(0.45))
                    .corner_radius(Radius::Sm)
                    .flex_shrink(0.0),
            )
            .child(
                label(issue.category.label())
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
            );

        let location = label(issue.target.display_location())
            .typography(caption)
            .color(tc.text_tertiary)
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0));

        let top_line = hstack(vec![
            label(&issue.summary)
                .typography(body)
                .color(tc.text)
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
            cat_tag,
            location,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .min_width(0.0)
                .overflow(Overflow::Hidden)
        });

        let detail_line = label(&issue.detail)
            .typography(caption)
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.width_percent(100.0).min_width(0.0));

        let text_col = vstack(vec![top_line, detail_line])
            .gap(Space::Px(2.0))
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden));

        let mut actions = Vec::new();

        // "Show me" button
        if let Some(ref on_reveal) = self.on_reveal {
            let cb = on_reveal.clone();
            let target = issue.target.clone();
            actions.push(
                button("Show me")
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .on_click_event(move |_| {
                        cb(&target);
                        EventResult::Consume
                    }),
            );
        }

        // One-click Fix button
        if !issue.suppressed
            && let Some(ref fix) = issue.fix
        {
            let fix_clone: LintFix = fix.clone();
            let proj = self.project.clone();
            let undo = self.undo.clone();
            let toasts = self.toasts.clone();
            let fix_label = fix.label();
            actions.push(
                button(fix_label)
                    .variant(ButtonVariant::Secondary)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .on_click_event(move |_| {
                        let applied = RefCell::new(false);
                        let committed = edit::commit(&proj, &undo, &toasts, |p| {
                            *applied.borrow_mut() = fix_clone.apply(p);
                        });
                        if committed && *applied.borrow() {
                            toasts.show(
                                toast(format!("Applied: {fix_label}"))
                                    .variant(ToastVariant::Success),
                                Duration::from_secs(3),
                            );
                        }
                        EventResult::Consume
                    }),
            );
        }

        // Suppress / Restore button
        {
            let issue_id = issue.id.clone();
            let is_suppressed = issue.suppressed;
            let proj = self.project.clone();
            let undo = self.undo.clone();
            let toasts = self.toasts.clone();
            let btn_lbl = if is_suppressed { "Restore" } else { "Suppress" };
            actions.push(
                button(btn_lbl)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .theme(theme)
                    .build()
                    .on_click_event(move |_| {
                        let id = issue_id.clone();
                        edit::commit(&proj, &undo, &toasts, move |p| {
                            if is_suppressed {
                                p.suppressed_lints.remove(&id);
                            } else {
                                p.suppressed_lints.insert(id);
                            }
                        });
                        EventResult::Consume
                    }),
            );
        }

        let action_row = hstack(actions)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        hstack(vec![sev_badge, text_col, action_row])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .key(format!("lint-row-{}", issue.id))
            .with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Px(7.0), Space::Px(12.0))
                    .border_bottom(1.0, tc.border.with_alpha(0.35))
            })
            .hover_style(StyleOverride::new().background(tc.hover_overlay))
    }
}

// =============================================================================
// Headless Layout Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{AppearanceMode, ColorValue, NodeStyle, Widget, WidgetNode};
    use lumina::ViewTree;

    #[test]
    fn lint_panel_header_divider_and_scroll_region_lay_out_without_overlap() {
        let mut proj = Project::new("LintPanelLayout");
        proj.appearance_mode = AppearanceMode::Single;
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Label {
                text: "Low Contrast".into(),
            })
            .with_name("Faint Title")
            .with_style(NodeStyle {
                text_color: Some(ColorValue("#F2F2F2".into())),
                background: Some(ColorValue("#FFFFFF".into())),
                ..Default::default()
            }),
        );
        proj.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::IconButton {
                icon: "lucide:settings".into(),
                label: "Settings".into(),
                size: Some(32.0),
            }));

        let panel = LintPanelState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
            Rc::new(RefCell::new(HashMap::new())),
            Signal::new(0),
        );
        panel.open.set(true);

        let root = View::new()
            .style(Style::new().width(960.0).height(240.0).column())
            .child(panel.build());
        let mut tree = ViewTree::new(root).expect("lint panel tree");
        tree.compute_layout(960.0, 240.0).expect("layout");

        let header = tree
            .get_rendered_bounds(tree.find_view_by_key("lint-panel-header").expect("header"))
            .expect("header bounds");
        let div = tree
            .get_rendered_bounds(
                tree.find_view_by_key("lint-panel-divider")
                    .expect("divider"),
            )
            .expect("divider bounds");
        let scroll = tree
            .get_rendered_bounds(tree.find_view_by_key("lint-panel-scroll").expect("scroll"))
            .expect("scroll bounds");

        assert!(header.height >= 24.0, "header collapsed: {header:?}");
        assert!(div.height >= 1.0, "1px divider collapsed: {div:?}");
        assert!(
            scroll.height >= 120.0,
            "scroll region collapsed: {scroll:?}"
        );
        assert!(
            div.y >= header.y + header.height - 0.5,
            "divider overlaps header: header={header:?}, div={div:?}"
        );
        let badges_toggle = tree
            .get_rendered_bounds(
                tree.find_view_by_key("lint-badges-toggle")
                    .expect("canvas badges toggle pill"),
            )
            .expect("badges toggle bounds");
        assert!(
            badges_toggle.width >= 20.0 && badges_toggle.height >= 10.0,
            "canvas badges toggle pill collapsed: {badges_toggle:?}"
        );
        assert!(
            badges_toggle.x + badges_toggle.width <= header.x + header.width + 0.5,
            "canvas badges toggle overflowed header: pill={badges_toggle:?}, header={header:?}"
        );
        assert!(
            scroll.y >= div.y + div.height - 0.5,
            "scroll overlaps divider: div={div:?}, scroll={scroll:?}"
        );
    }
}
