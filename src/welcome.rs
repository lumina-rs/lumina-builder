//! Welcome screen — first thing the user sees on launch.
//!
//! A modal dialog offering quick-start actions (New, Open, Sample) on the
//! left and a list of recent projects on the right. Dismissed when the user
//! picks any action; can be re-summoned via File > Welcome.
//!
//! State is intentionally minimal: a `visible` signal and a scroll position
//! for the recent list. The actions themselves live on the [`Workspace`]
//! and are passed in via the [`WelcomeActions`] adapter so this module
//! doesn't need to know how the workspace is wired internally.
//!
//! [`Workspace`]: crate::workspace::Workspace

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

use lumina::{Color, FontWeight, Overflow, Role, Signal, Style, View};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{CursorStyle, StyleOverride};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

use crate::preferences::RecentProject;

// =============================================================================
// State
// =============================================================================

/// Reactive state for the welcome screen.
///
/// `visible` controls whether the modal is shown. `scroll` is the scroll
/// position for the recent-projects list (kept here so it survives rebuilds).
#[derive(Clone)]
pub struct WelcomeState {
    pub visible: Signal<bool>,
    pub scroll: Signal<ScrollState>,
}

impl WelcomeState {
    /// Creates the state, defaulting to `visible = true` so the welcome
    /// modal appears on first build.
    pub fn new() -> Self {
        Self {
            visible: Signal::new(true),
            scroll: Signal::new(ScrollState::new()),
        }
    }
}

impl Default for WelcomeState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Actions
// =============================================================================

/// Callbacks the welcome screen invokes in response to user input.
///
/// Wrapped in `Rc` so the welcome screen can clone them into multiple
/// per-row click handlers without taking ownership of the underlying state.
#[derive(Clone)]
pub struct WelcomeActions {
    pub new_project: Rc<dyn Fn()>,
    #[cfg(not(target_arch = "wasm32"))]
    pub open_project: Rc<dyn Fn()>,
    #[cfg(not(target_arch = "wasm32"))]
    pub open_path: Rc<dyn Fn(PathBuf)>,
    pub open_sample: Rc<dyn Fn()>,
}

// =============================================================================
// Build
// =============================================================================

/// Builds the welcome screen as a modal overlay. Pass the workspace's
/// recent-projects list so the right column can render entries.
pub fn build_welcome(
    state: &WelcomeState,
    actions: &WelcomeActions,
    recent: &[RecentProject],
) -> View {
    let state = state.clone();
    let actions = actions.clone();
    let recent: Vec<RecentProject> = recent.to_vec();
    Modal::new(&state.visible)
        .key("welcome-modal")
        .content(move || build_dialog(&state, &actions, &recent))
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
        // Escape dismisses (reveals the blank Untitled project behind it).
        // Outside-click does NOT dismiss — the welcome is the first thing
        // the user sees, so an accidental click shouldn't close it before
        // they've had a chance to read it.
        .dismiss_on_escape(true)
        .dismiss_on_outside(false)
        .build()
}

fn build_dialog(state: &WelcomeState, actions: &WelcomeActions, recent: &[RecentProject]) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    // ── Header ──────────────────────────────────────────────────────────
    let title = label("Lumina Builder")
        .typography(theme.text_style(TextTier::Display))
        .color(tc.text)
        .weight(FontWeight::Bold)
        .build();

    let tagline = label("Design Lumina UIs visually. Export to idiomatic Rust.")
        .typography(theme.text_style(TextTier::Callout))
        .color(tc.text_secondary)
        .build();

    let header = vstack(vec![title, tagline])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.padding(Space::Px(24.0)).width_percent(100.0))
        .role(Role::Heading { level: 1 })
        .label("Lumina Builder");

    // ── Quick Start column ──────────────────────────────────────────────
    let quick_heading = section_label("Start", tc.text_secondary, small);

    let new_btn = widgets::button("New Project")
        .variant(ButtonVariant::Primary)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click({
            let visible = state.visible.clone();
            let f = actions.new_project.clone();
            move || {
                f();
                visible.set(false);
            }
        });
    let new_hint = subtitle_label("Start with an empty design", tc, small);

    #[cfg(not(target_arch = "wasm32"))]
    let open_btn = widgets::button("Open Project\u{2026}")
        .variant(ButtonVariant::Secondary)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click({
            let visible = state.visible.clone();
            let f = actions.open_project.clone();
            move || {
                f();
                visible.set(false);
            }
        });
    #[cfg(not(target_arch = "wasm32"))]
    let open_hint = subtitle_label("Browse for a .lumina file", tc, small);

    let sample_btn = widgets::button("Try the Sample")
        .variant(ButtonVariant::Ghost)
        .build()
        .with_style(|s| s.width_percent(100.0))
        .on_click({
            let visible = state.visible.clone();
            let f = actions.open_sample.clone();
            move || {
                f();
                visible.set(false);
            }
        });
    let sample_hint = subtitle_label("Open a demo design to explore", tc, small);

    let mut quick_items = vec![quick_heading, new_btn, new_hint];
    #[cfg(not(target_arch = "wasm32"))]
    {
        quick_items.push(spacer(8.0));
        quick_items.push(open_btn);
        quick_items.push(open_hint);
    }
    quick_items.push(spacer(8.0));
    quick_items.push(sample_btn);
    quick_items.push(sample_hint);

    let quick_column = vstack(quick_items)
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0).flex_grow(1.0));

    // ── Recent column ───────────────────────────────────────────────────
    let recent_heading = section_label("Recent", tc.text_secondary, small);

    let recent_body: View = if recent.is_empty() {
        empty_recent_state(tc, body, small)
    } else {
        let rows: Vec<View> = recent
            .iter()
            .map(|entry| {
                recent_row(
                    entry,
                    actions.clone(),
                    state.visible.clone(),
                    tc,
                    body,
                    small,
                )
            })
            .collect();
        let list = vstack(rows)
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0));
        scroll_view(list)
            .scroll(&state.scroll)
            .key_prefix("welcome-recent")
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
    };

    let recent_column = vstack(vec![recent_heading, recent_body])
        .gap(Space::Px(10.0))
        .build()
        .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));

    // ── Two-column body ─────────────────────────────────────────────────
    let body_row = hstack(vec![quick_column, recent_column])
        .gap(Space::Xxl)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .padding_vh(Space::Px(0.0), Space::Px(24.0))
        });

    // ── Footer ──────────────────────────────────────────────────────────
    let dismiss_btn = widgets::button("Continue without a project")
        .variant(ButtonVariant::Ghost)
        .build()
        .on_click({
            let visible = state.visible.clone();
            move || visible.set(false)
        });

    let footer = hstack(vec![
        View::new().with_style(|s| s.flex_grow(1.0)),
        dismiss_btn,
    ])
    .build()
    .with_style(|s| s.width_percent(100.0).padding(Space::Px(16.0)));

    // ── Container ───────────────────────────────────────────────────────
    let dialog_w = (640.0 * density).round();
    let dialog_h = (440.0 * density).round();

    View::new()
        .style(
            Style::new()
                .width(dialog_w)
                .height(dialog_h)
                .background(tc.surface_elevated)
                .corner_radius(Radius::Px(12.0))
                .border(1.0, tc.border)
                .overflow(Overflow::Hidden)
                .column()
                .gap(Space::Px(0.0)),
        )
        .children(vec![header, separator(tc), body_row, separator(tc), footer])
        .role(Role::Dialog)
        .label("Welcome to Lumina Builder")
}

// =============================================================================
// Helpers
// =============================================================================

fn separator(tc: &ThemeColors) -> View {
    View::new().style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .background(tc.border),
    )
}

fn spacer(height: f32) -> View {
    View::new().style(Style::new().height(height).width_percent(100.0))
}

fn section_label(text: &str, color: Color, style: TextMetrics) -> View {
    label(text)
        .typography(style)
        .color(color)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(Space::Px(4.0)))
}

fn subtitle_label(text: &str, tc: &ThemeColors, small: TextMetrics) -> View {
    label(text)
        .typography(small)
        .color(tc.text_tertiary)
        .build()
        .with_style(|s| s.padding_left(Space::Px(2.0)))
}

#[cfg(not(target_arch = "wasm32"))]
fn recent_row(
    entry: &RecentProject,
    actions: WelcomeActions,
    visible: Signal<bool>,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let path = PathBuf::from(&entry.path);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();
    let parent = path
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("")
        .to_string();
    let exists = path.exists();
    let relative = format_relative_time(entry.last_opened);

    let title_color = if exists { tc.text } else { tc.text_secondary };
    let title_view = label(&name)
        .typography(body)
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();

    let path_text = if exists {
        parent.clone()
    } else {
        format!("Missing  \u{00B7}  {parent}")
    };
    let path_view = label(&path_text)
        .typography(small)
        .color(tc.text_tertiary)
        .build();

    let time_view = label(&relative)
        .typography(small)
        .color(tc.text_tertiary)
        .build();

    let left = vstack(vec![title_view, path_view])
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let row = hstack(vec![left, time_view])
        .gap(Space::Px(12.0))
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(8.0), Space::Px(10.0))
                .corner_radius(Radius::Px(6.0))
                .cursor(if exists {
                    CursorStyle::Pointer
                } else {
                    CursorStyle::Default
                })
        });

    if exists {
        row.hover_style(StyleOverride::new().background(tc.hover_overlay))
            .role(Role::Button)
            .label(format!("Open {name}"))
            .on_click({
                let path = path.clone();
                let f = actions.open_path.clone();
                move || {
                    f(path.clone());
                    visible.set(false);
                }
            })
    } else {
        row.role(Role::ListItem).label(format!("{name} (missing)"))
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
fn recent_row(
    _entry: &RecentProject,
    _actions: WelcomeActions,
    _visible: Signal<bool>,
    _tc: &ThemeColors,
    _body: TextMetrics,
    _small: TextMetrics,
) -> View {
    View::new()
}

fn empty_recent_state(tc: &ThemeColors, body: TextMetrics, small: TextMetrics) -> View {
    let icon = label("\u{2014}")
        .typography(body)
        .color(tc.text_tertiary)
        .build();
    let text = label("No recent projects")
        .typography(small)
        .color(tc.text_tertiary)
        .build();
    let hint = label("New projects you save will appear here.")
        .typography(small)
        .color(tc.text_tertiary)
        .build();
    vstack(vec![icon, text, hint])
        .gap(Space::Px(6.0))
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .center()
                .padding(Space::Px(24.0))
        })
}

/// Formats a Unix timestamp as a coarse "time ago" string. Coarse on
/// purpose — the welcome screen needs an at-a-glance recency cue, not
/// minute-precision. "Today / Yesterday / 3 days ago / 2 weeks ago /
/// N months ago / N years ago".
#[cfg(not(target_arch = "wasm32"))]
fn format_relative_time(unix_seconds: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if unix_seconds == 0 || unix_seconds > now {
        return String::new();
    }
    let secs = now - unix_seconds;
    const MIN: u64 = 60;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;
    const WEEK: u64 = 7 * DAY;

    if secs < MIN {
        "Just now".to_string()
    } else if secs < HOUR {
        let m = secs / MIN;
        if m == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{m} minutes ago")
        }
    } else if secs < DAY {
        let h = secs / HOUR;
        if h == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{h} hours ago")
        }
    } else if secs < 2 * DAY {
        "Yesterday".to_string()
    } else if secs < WEEK {
        let d = secs / DAY;
        format!("{d} days ago")
    } else if secs < 4 * WEEK {
        let w = secs / WEEK;
        if w == 1 {
            "1 week ago".to_string()
        } else {
            format!("{w} weeks ago")
        }
    } else {
        // For older entries, fall back to a coarse "N months ago" rather
        // than building a full date formatter — chrono is heavy and the
        // welcome screen doesn't need calendar accuracy.
        let months = secs / (30 * DAY);
        if months <= 1 {
            "1 month ago".to_string()
        } else if months < 12 {
            format!("{months} months ago")
        } else {
            let years = months / 12;
            if years == 1 {
                "1 year ago".to_string()
            } else {
                format!("{years} years ago")
            }
        }
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn welcome_state_starts_visible() {
        let s = WelcomeState::new();
        assert!(s.visible.get_untracked());
    }

    #[test]
    fn welcome_visible_signal_can_toggle() {
        let s = WelcomeState::new();
        s.visible.set(false);
        assert!(!s.visible.get_untracked());
        s.visible.set(true);
        assert!(s.visible.get_untracked());
    }

    /// `format_relative_time` reads the wall clock through `std::time`, which
    /// wasm32-unknown-unknown does not have. It is desktop-only, and so are
    /// the tests that exercise it.
    #[cfg(not(target_arch = "wasm32"))]
    mod relative_time {
        use crate::welcome::format_relative_time;

        fn now() -> u64 {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        }

        #[test]
        fn relative_time_just_now_for_zero_delta() {
            assert_eq!(format_relative_time(now()), "Just now");
        }

        #[test]
        fn relative_time_minutes() {
            assert_eq!(
                format_relative_time(now().saturating_sub(60)),
                "1 minute ago"
            );
            assert_eq!(
                format_relative_time(now().saturating_sub(180)),
                "3 minutes ago"
            );
        }

        #[test]
        fn relative_time_hours() {
            assert_eq!(
                format_relative_time(now().saturating_sub(3600)),
                "1 hour ago"
            );
            assert_eq!(
                format_relative_time(now().saturating_sub(7200)),
                "2 hours ago"
            );
        }

        #[test]
        fn relative_time_days() {
            assert_eq!(
                format_relative_time(now().saturating_sub(86_400)),
                "Yesterday"
            );
            assert_eq!(
                format_relative_time(now().saturating_sub(2 * 86_400)),
                "2 days ago"
            );
            assert_eq!(
                format_relative_time(now().saturating_sub(3 * 86_400)),
                "3 days ago"
            );
        }

        #[test]
        fn relative_time_weeks() {
            assert_eq!(
                format_relative_time(now().saturating_sub(7 * 86_400)),
                "1 week ago"
            );
            assert_eq!(
                format_relative_time(now().saturating_sub(14 * 86_400)),
                "2 weeks ago"
            );
        }

        #[test]
        fn relative_time_months() {
            assert_eq!(
                format_relative_time(now().saturating_sub(60 * 86_400)),
                "2 months ago"
            );
        }

        #[test]
        fn relative_time_handles_future_or_zero() {
            assert_eq!(format_relative_time(0), "");
            assert_eq!(format_relative_time(now() + 1000), "");
        }
    }
}
