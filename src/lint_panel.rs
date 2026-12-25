//! Collapsible Design Lint workspace panel (§1.8).
//!
//! Displays live contrast, layout, readability, accessibility, and behavior
//! findings across the project with severity/category/widget filters,
//! per-issue suppression, one-click fixes, and "Show me" navigation.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lumina::{
    AlignItems, EventResult, JustifyContent, Overflow, Rect, Signal, Style, StyleOverride, View,
    clone,
};
use lumina_ui::layout::{divider, hstack, label, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    ButtonVariant, ControlSize, ScrollAxis, ScrollController, ToastHost, button, icon, icon_button,
    interactive_surface, scroll_view, with_control_size,
};
use lumina_ui::{ActionRegistry, Radius, StyledText};

use crate::description::Project;
use crate::design_lint::{
    LayoutGeometry, LintCategory, LintIssue, LintReport, LintSeverity, LintTarget, evaluate_project,
};
use crate::edit;
use crate::undo::UndoStack;

/// Callback executed when the user clicks "Show me" on a lint issue.
pub type RevealLintTarget = Rc<dyn Fn(&LintTarget)>;

/// Memoized live lint evaluation keyed by `(project_version, active_screen, layout_bounds_revision, rtl_preview)`.
type CachedLintReport = Rc<RefCell<Option<((u64, usize, u64, bool), LintReport)>>>;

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
    /// Live accessibility simulation state shared with the canvas (so RTL preview
    /// informs reading-order and scrollbar-gutter lints).
    a11y_simulation: Option<Signal<crate::a11y_audit::AccessibilitySimulation>>,
    /// Memoized live lint report keyed by `(project_version, active_screen, layout_bounds_revision, rtl_preview)`
    /// so toolbar and drawer rebuilds share one evaluation without cloning `Project`.
    cached_report: CachedLintReport,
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
            a11y_simulation: None,
            cached_report: Rc::new(RefCell::new(None)),
        }
    }

    /// Connects the header `Audit Report` button to the Accessibility Audit modal (§4.4).
    pub fn with_on_open_audit_report(mut self, f: impl Fn() + 'static) -> Self {
        self.on_open_audit_report = Some(Rc::new(f));
        self
    }

    /// Connects the canvas accessibility simulation signal so live RTL preview
    /// overrides inform reading-order and scrollbar-gutter lint rules.
    pub fn with_a11y_simulation(
        mut self,
        sim: Signal<crate::a11y_audit::AccessibilitySimulation>,
    ) -> Self {
        self.a11y_simulation = Some(sim);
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
    /// `active_screen`, `layout_bounds_revision`, and live `rtl_preview`),
    /// memoized per `(project_version, active_screen, layout_bounds_revision, rtl_preview)`.
    pub fn evaluate_live(&self) -> LintReport {
        // Subscribe to reactive dependencies without cloning the entire Project.
        let proj_ver = self.project.with(|_| self.project.version());
        let screen_idx = self.active_screen.get();
        let bounds_rev = self.layout_bounds_revision.get();
        let rtl_preview = self
            .a11y_simulation
            .as_ref()
            .is_some_and(|s| s.get().rtl_preview);
        let cache_key = (proj_ver, screen_idx, bounds_rev, rtl_preview);
        if let Some((cached_key, cached_report)) = self.cached_report.borrow().as_ref()
            && *cached_key == cache_key
        {
            return cached_report.clone();
        }
        let report = self.project.with_untracked(|proj| {
            let bounds = self.design_bounds.borrow();
            evaluate_project(
                proj,
                Some(LayoutGeometry {
                    active_screen: screen_idx,
                    design_bounds: &bounds,
                    rtl_preview,
                }),
            )
        });
        *self.cached_report.borrow_mut() = Some((cache_key, report.clone()));
        report
    }

    /// Builds the collapsible Design Lint panel UI.
    pub fn build(&self) -> View {
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let heading = theme.text_style(TextTier::Subheading);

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
            let count_text = count.to_string();
            let tip = if active {
                format!("Showing {} only — click to clear filter", sev.label())
            } else {
                format!("Filter by {} ({count})", sev.label())
            };
            let pill = interactive_surface(
                hstack([
                    icon(sev.icon_source())
                        .size(11.0)
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                    label(&count_text)
                        .caption()
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                ])
                .gap(Space::Px(4.0))
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.pointer_events(false)),
            )
            .key(format!("lint-sev-{}", sev.label().to_ascii_lowercase()))
            .label(format!("Filter {} ({count})", sev.label()))
            .active(active)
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
            .on_click(clone!(
                [self.severity_filter => sev_sig, self.show_suppressed => sup_sig],
                move || {
                    sup_sig.set(false);
                    if sev_sig.get_untracked() == Some(sev) {
                        sev_sig.set(None);
                    } else {
                        sev_sig.set(Some(sev));
                    }
                }
            ))
            .build()
            .no_shrink();
            crate::editor_ui::tipped(pill, tip).no_shrink()
        };

        let (pill_bg, pill_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
        let pill_border = pill_fg.with_alpha(0.55);

        let make_cat_chip = |cat: Option<LintCategory>, text: &str| -> View {
            let active = !show_suppressed && cat_filter == cat;
            let bg = if active {
                pill_bg
            } else {
                lumina::Color::TRANSPARENT
            };
            let fg = if active { pill_fg } else { tc.text_secondary };
            interactive_surface(
                label(text)
                    .caption()
                    .color(fg)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
            )
            .key(format!("lint-cat-{}", text.to_ascii_lowercase()))
            .label(format!("Filter category {text}"))
            .active(active)
            .padding_vh(Space::Px(2.0), Space::Px(7.0))
            .background(bg)
            .on_click(clone!(
                [self.category_filter => cat_sig, self.show_suppressed => sup_sig],
                move || {
                    sup_sig.set(false);
                    cat_sig.set(cat);
                }
            ))
            .build()
            .no_shrink()
        };

        let mut filter_items = vec![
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
            filter_items.push(make_cat_chip(Some(cat), cat.label()));
        }

        if let Some(ref nid) = node_filter {
            let widget_name = self.project.with_untracked(|proj| {
                proj.screens
                    .iter()
                    .find_map(|s| s.root.find_node(nid).map(|n| n.display_name().to_string()))
            });
            let chip_label = match widget_name {
                Some(ref name) => format!("Widget: {name}"),
                None => "Widget filter".to_string(),
            };
            let chip = interactive_surface(
                hstack([
                    label(&chip_label)
                        .caption()
                        .color(pill_fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                    icon(lumina_ui::WidgetIcons::builtin().close)
                        .size(10.0)
                        .color(pill_fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                ])
                .gap(Space::Px(4.0))
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.pointer_events(false)),
            )
            .key("lint-node-filter-chip")
            .label("Clear widget filter")
            .padding_vh(Space::Px(2.0), Space::Px(7.0))
            .background(pill_bg)
            .border(1.0, pill_border)
            .corner_radius(Radius::Full)
            .on_click(clone!([self.node_filter => nf_sig], move || nf_sig.set(None)))
            .build()
            .no_shrink();
            filter_items.push(
                crate::editor_ui::tipped(chip, "Click to clear widget filter and show all issues")
                    .no_shrink(),
            );
        }

        let filter_strip = scroll_view(
            hstack(filter_items)
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
        )
        .axis(ScrollAxis::Horizontal)
        .show_scrollbar(false)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0).height(24.0));

        let mut header_items = vec![
            label("Design Lint")
                .typography(heading)
                .color(tc.text)
                .build()
                .no_shrink(),
            filter_strip,
        ];

        // Direct toggle for on-canvas lint badges right where lint issues are reviewed.
        let badges_on = self.badges_visible.get();
        let badges_bg = if badges_on {
            pill_bg
        } else {
            tc.surface_elevated
        };
        let badges_border = if badges_on {
            pill_border
        } else {
            tc.border.with_alpha(0.5)
        };
        let badges_fg = if badges_on {
            pill_fg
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
                .background(if badges_on { pill_fg } else { tc.text_tertiary })
                .flex_shrink(0.0)
                .pointer_events(false),
        );
        let badges_pill = interactive_surface(
            hstack([
                badges_dot,
                label(if badges_on {
                    "Canvas Badges"
                } else {
                    "Badges Off"
                })
                .caption()
                .color(badges_fg)
                .build()
                .with_style(|s| s.pointer_events(false)),
            ])
            .gap(Space::Px(5.0))
            .build()
            .with_style(|s| s.pointer_events(false)),
        )
        .key("lint-badges-toggle")
        .label(&badges_tip)
        .active(badges_on)
        .padding_vh(Space::Px(2.0), Space::Px(8.0))
        .background(badges_bg)
        .border(1.0, badges_border)
        .on_click(clone!(
            [self.badges_visible => vis, self.on_toggle_badges => on_toggle],
            move || {
                if let Some(ref cb) = on_toggle {
                    cb();
                } else {
                    vis.update(|v| *v = !*v);
                }
            }
        ))
        .build()
        .no_shrink();
        header_items.push(
            Tooltip::new(badges_tip)
                .trigger(badges_pill)
                .build()
                .no_shrink(),
        );

        if let Some(ref on_report) = self.on_open_audit_report {
            let report_pill = interactive_surface(
                label("Accessibility Report")
                    .tier(TextTier::Caption)
                    .build()
                    .with_style(|s| s.pointer_events(false)),
            )
            .key("lint-a11y-report-btn")
            .label("Open Accessibility Audit Report")
            .padding_vh(Space::Px(2.0), Space::Px(8.0))
            .background(tc.surface_elevated)
            .border(1.0, tc.border.with_alpha(0.6))
            .on_click(clone!([on_report => cb], move || cb()))
            .build()
            .no_shrink();
            #[cfg(not(target_arch = "wasm32"))]
            let report_tip = "Open Accessibility Audit Report (HTML / PDF / JSON)";
            #[cfg(target_arch = "wasm32")]
            let report_tip = "Open Accessibility Audit Report (HTML / JSON)";
            header_items.push(
                Tooltip::new(report_tip)
                    .trigger(report_pill)
                    .build()
                    .key("lint-a11y-report-tip")
                    .no_shrink(),
            );
        }

        if suppressed_count > 0 || show_suppressed {
            let sup_bg = if show_suppressed {
                pill_bg
            } else {
                tc.surface_elevated
            };
            let sup_fg = if show_suppressed {
                pill_fg
            } else {
                tc.text_secondary
            };
            header_items.push(
                interactive_surface(
                    label(format!("Suppressed ({suppressed_count})"))
                        .caption()
                        .color(sup_fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .key("lint-suppressed-toggle")
                .label(format!("Toggle suppressed issues ({suppressed_count})"))
                .active(show_suppressed)
                .padding_vh(Space::Px(2.0), Space::Px(8.0))
                .background(sup_bg)
                .border(1.0, tc.border.with_alpha(0.5))
                .on_click(clone!(
                    [self.show_suppressed => sup_sig],
                    move || sup_sig.update(|v| *v = !*v)
                ))
                .build()
                .no_shrink(),
            );
        }

        header_items.push(
            icon_button(
                lumina_ui::WidgetIcons::builtin().close,
                "Close Design Lint panel",
            )
            .size(12.0)
            .color(tc.text_secondary)
            .on_click(clone!([self.open => open_sig], move || {
                open_sig.set(false);
            }))
            .build()
            .key("lint-panel-close")
            .no_shrink(),
        );

        let header = hstack(header_items)
            .gap(Space::Sm)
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
            let is_clean_state = !show_suppressed
                && sev_filter.is_none()
                && cat_filter.is_none()
                && node_filter.is_none();
            let empty_msg = if show_suppressed {
                "No suppressed issues."
            } else if !is_clean_state {
                "No design lint issues match the current filters."
            } else {
                "No design lint issues detected."
            };
            let mut empty_items = Vec::new();
            if is_clean_state {
                empty_items.push(
                    icon(lumina_ui::WidgetIcons::builtin().checkmark)
                        .size(14.0)
                        .color(tc.success)
                        .build(),
                );
            }
            empty_items.push(
                label(empty_msg)
                    .body()
                    .color(if report.active_count() == 0 && !show_suppressed {
                        tc.success
                    } else {
                        tc.text_secondary
                    })
                    .build(),
            );
            if sev_filter.is_some()
                || cat_filter.is_some()
                || node_filter.is_some()
                || show_suppressed
            {
                empty_items.push(
                    button("Clear Filters")
                        .variant(ButtonVariant::Ghost)
                        .theme(&*theme)
                        .build()
                        .on_click_event(clone!(
                            [self.severity_filter => sf, self.category_filter => cf, self.node_filter => nf, self.show_suppressed => sup],
                            move |_| {
                                sf.set(None);
                                cf.set(None);
                                nf.set(None);
                                sup.set(false);
                                EventResult::Consume
                            }
                        )),
                );
            }
            hstack(empty_items)
                .gap(Space::Md)
                .justify(JustifyContent::Center)
                .build()
                .with_style(|s| s.width_percent(100.0).padding(Space::Lg))
        } else {
            let rows: Vec<View> = matching
                .iter()
                .map(|issue| self.build_issue_row(issue, &*theme))
                .collect();
            vstack(rows).gap(Space::None).build().fill_width()
        };

        let scroller = scroll_view(list_content)
            .controller(&self.scroll)
            .build()
            .key("lint-panel-scroll");

        let div = divider().build().key("lint-panel-divider");

        vstack(vec![header, div, scroller])
            .gap(Space::None)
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
                icon(issue.severity.icon_source())
                    .size(12.0)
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
            .child(label(issue.category.label()).caption().build());

        let location = label(issue.target.display_location())
            .caption()
            .tertiary()
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0));

        let top_line = hstack(vec![
            label(&issue.summary)
                .body()
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
            cat_tag,
            location,
        ])
        .gap(Space::Sm)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .min_width(0.0)
                .overflow(Overflow::Hidden)
        });

        let detail_line = label(&issue.detail)
            .caption()
            .truncate()
            .build()
            .with_style(|s| s.width_percent(100.0).min_width(0.0));

        let full_issue_tip = format!("{}\n{}", issue.summary, issue.detail);
        let text_col = Tooltip::new(full_issue_tip)
            .trigger(
                vstack(vec![top_line, detail_line])
                    .gap(Space::Px(2.0))
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .min_width(0.0)
                            .overflow(Overflow::Hidden)
                    }),
            )
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden));

        let mut actions = Vec::new();

        // Target reveal action
        if let Some(ref on_reveal) = self.on_reveal {
            let (reveal_label, reveal_tip) = match issue.target {
                crate::design_lint::LintTarget::Locale { .. } => (
                    "Edit Translations",
                    "Open Localization & Translations for this language",
                ),
                _ => (
                    "Show on canvas",
                    "Select and reveal this target on the canvas",
                ),
            };
            actions.push(
                Tooltip::new(reveal_tip)
                    .trigger(
                        button(reveal_label)
                            .variant(ButtonVariant::Ghost)
                            .theme(theme)
                            .build()
                            .on_click_event(clone!(
                                [on_reveal => cb, issue.target => target],
                                move |_| {
                                    cb(&target);
                                    EventResult::Consume
                                }
                            )),
                    )
                    .build()
                    .no_shrink(),
            );
        }

        // One-click Fix button
        if !issue.suppressed
            && let Some(ref fix) = issue.fix
        {
            let fix_label = fix.label();
            actions.push(
                button(fix_label)
                    .variant(ButtonVariant::Secondary)
                    .theme(theme)
                    .build()
                    .on_click_event(clone!(
                        [fix => fix_clone, self.project => proj, self.undo => undo, self.toasts => toasts],
                        move |_| {
                            let applied = RefCell::new(false);
                            let committed = edit::commit(&proj, &undo, &toasts, |p| {
                                *applied.borrow_mut() = fix_clone.apply(p);
                            });
                            if committed && *applied.borrow() {
                                toasts.success(format!("Applied: {fix_label}"));
                            }
                            EventResult::Consume
                        }
                    )),
            );
        }

        // Suppress / Restore button
        {
            let is_suppressed = issue.suppressed;
            let btn_lbl = if is_suppressed { "Restore" } else { "Suppress" };
            actions.push(
                button(btn_lbl)
                    .variant(ButtonVariant::Ghost)
                    .theme(theme)
                    .build()
                    .on_click_event(clone!(
                        [issue.id => issue_id, self.project => proj, self.undo => undo, self.toasts => toasts],
                        move |_| {
                            edit::commit(
                                &proj,
                                &undo,
                                &toasts,
                                clone!([issue_id => id], move |p| {
                                    if is_suppressed {
                                        p.suppressed_lints.remove(&id);
                                    } else {
                                        p.suppressed_lints.insert(id);
                                    }
                                }),
                            );
                            EventResult::Consume
                        }
                    )),
            );
        }

        let action_row = hstack(actions).gap(Space::Xs).build().no_shrink();

        hstack(vec![sev_badge, text_col, action_row])
            .gap(Space::Sm)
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
