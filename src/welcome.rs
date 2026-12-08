//! Welcome screen — first thing the user sees on launch.
//!
//! A modal dialog offering quick-start action cards (New, Open, Sample) on the
//! left and a live recent-projects list on the right. Dismissed only when an
//! action succeeds (cancelling a file picker or unsaved-changes prompt keeps
//! the dialog open) or via Close / Escape. Can be re-summoned via File > Welcome.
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

#[cfg(not(target_arch = "wasm32"))]
use lumina::EventResult;
use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{Theme, ThemeColors, ThemeContext};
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
        Self::with_visible(true)
    }

    /// Creates the state with an explicit initial visibility (honoring the
    /// user's `show_welcome_on_startup` preference).
    pub fn with_visible(visible: bool) -> Self {
        Self {
            visible: Signal::new(visible),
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
/// Project-opening callbacks return `bool` indicating whether a project was
/// actually created/opened — the dialog only dismisses on `true`, so cancelling
/// a native file picker or discard confirmation keeps Welcome open.
#[derive(Clone)]
pub struct WelcomeActions {
    pub new_project: Rc<dyn Fn() -> bool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub open_project: Rc<dyn Fn() -> bool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub open_path: Rc<dyn Fn(PathBuf) -> bool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub forget_recent: Rc<dyn Fn(PathBuf)>,
    pub open_sample: Rc<dyn Fn() -> bool>,
    pub recent_projects: Rc<dyn Fn() -> Vec<RecentProject>>,
    pub show_on_startup: Rc<dyn Fn() -> bool>,
    pub set_show_on_startup: Rc<dyn Fn(bool)>,
    pub settings_revision: Signal<u64>,
}

// =============================================================================
// Build
// =============================================================================

/// Builds the welcome screen as a modal overlay.
pub fn build_welcome(state: &WelcomeState, actions: &WelcomeActions) -> View {
    let state = state.clone();
    let actions = actions.clone();
    Modal::new(&state.visible)
        .key("welcome-modal")
        .content(move || {
            // Subscribe to settings changes so removing a recent item or
            // toggling "Show on startup" refreshes the dialog live.
            let _ = actions.settings_revision.get();
            let recent = (actions.recent_projects)();
            build_dialog(&state, &actions, &recent)
        })
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
        // Escape dismisses; outside-click does not so an accidental click on
        // launch doesn't dismiss before the user chooses a starting action.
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

    let version_pill = label(format!("v{}", env!("CARGO_PKG_VERSION")))
        .typography(small)
        .color(tc.text_secondary)
        .build()
        .with_style(move |s| {
            s.padding_vh(Space::Px(2.0), Space::Px(8.0))
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Full)
                .flex_shrink(0.0)
        });

    let title_row = hstack(vec![title, version_pill])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build();

    let tagline = label("Design Lumina UIs visually. Export to idiomatic Rust.")
        .typography(theme.text_style(TextTier::Callout))
        .color(tc.text_secondary)
        .build();

    let header = vstack(vec![title_row, tagline])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.padding_vh(Space::Px(20.0), Space::Px(24.0))
                .width_percent(100.0)
                .flex_shrink(0.0)
        })
        .key("welcome-header")
        .role(Role::Heading { level: 1 })
        .label("Lumina Builder");

    // ── Quick Start column ──────────────────────────────────────────────
    let quick_heading =
        section_label("Start", tc.text_secondary, small).key("welcome-start-heading");

    let new_card = action_card(
        "New Project",
        "Start with a blank multi-screen canvas",
        true,
        &*theme,
        {
            let visible = state.visible.clone();
            let f = actions.new_project.clone();
            move || {
                if f() {
                    visible.set(false);
                }
            }
        },
    );

    #[cfg(not(target_arch = "wasm32"))]
    let open_card = action_card(
        "Open Project\u{2026}",
        "Browse for a .lumina file on disk",
        false,
        &*theme,
        {
            let visible = state.visible.clone();
            let f = actions.open_project.clone();
            move || {
                if f() {
                    visible.set(false);
                }
            }
        },
    );

    let sample_card = action_card(
        "Try Taskflow Sample",
        "Explore a 3-screen interactive demo",
        false,
        &*theme,
        {
            let visible = state.visible.clone();
            let f = actions.open_sample.clone();
            move || {
                if f() {
                    visible.set(false);
                }
            }
        },
    );

    let mut quick_items = vec![quick_heading, new_card];
    #[cfg(not(target_arch = "wasm32"))]
    quick_items.push(open_card);
    quick_items.push(sample_card);

    let quick_col_w = (248.0 * density).round();
    let quick_column = vstack(quick_items)
        .gap(Space::Sm)
        .build()
        .with_style(move |s| s.width(quick_col_w).min_width(quick_col_w).flex_shrink(0.0));

    // ── Vertical divider ────────────────────────────────────────────────
    let col_divider = View::new().style(
        Style::new()
            .width(1.0)
            .height_percent(100.0)
            .flex_shrink(0.0)
            .background(tc.border),
    );

    // ── Recent column ───────────────────────────────────────────────────
    let recent_heading =
        section_label("Recent", tc.text_secondary, small).key("welcome-recent-heading");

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
        let scroller = scroll_view(list)
            .fill()
            .scroll(&state.scroll)
            .key_prefix("welcome-recent")
            .build();
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .column()
                    .overflow(Overflow::Hidden),
            )
            .child(scroller)
    };

    let recent_column = vstack(vec![recent_heading, recent_body])
        .gap(Space::Sm)
        .build()
        .with_style(|s| {
            s.flex_grow(1.0)
                .min_width(0.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        });

    // ── Two-column body ─────────────────────────────────────────────────
    // Stretch (not hstack's default centering) so both columns align at the
    // top and the recent scroller has a strictly bounded height.
    let body_row = hstack(vec![quick_column, col_divider, recent_column])
        .gap(Space::Px(20.0))
        .align(AlignItems::Stretch)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
                .padding_vh(Space::Px(20.0), Space::Px(24.0))
        });

    // ── Footer ──────────────────────────────────────────────────────────
    let show_startup = (actions.show_on_startup)();
    let startup_checkbox = widgets::checkbox(show_startup, "Show on startup")
        .build()
        .on_click({
            let set_show = actions.set_show_on_startup.clone();
            move || set_show(!show_startup)
        });

    let close_btn = widgets::button("Close")
        .variant(ButtonVariant::Ghost)
        .build()
        .on_click({
            let visible = state.visible.clone();
            move || visible.set(false)
        });

    let footer = hstack(vec![
        startup_checkbox,
        View::new().with_style(|s| s.flex_grow(1.0)),
        close_btn,
    ])
    .align(AlignItems::Center)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(12.0), Space::Px(24.0))
            .flex_shrink(0.0)
    })
    .key("welcome-footer");

    // ── Container ───────────────────────────────────────────────────────
    let dialog_w = (680.0 * density).round();
    let dialog_h = (456.0 * density).round();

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
        .children(vec![
            header,
            separator(tc).key("welcome-top-sep"),
            body_row,
            separator(tc).key("welcome-bottom-sep"),
            footer,
        ])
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
            .flex_shrink(0.0)
            .background(tc.border),
    )
}

fn section_label(text: &str, color: Color, style: TextMetrics) -> View {
    label(text)
        .typography(style)
        .color(color)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(Space::Px(2.0)).flex_shrink(0.0))
}

/// Full-width clickable action card with title + subtitle inside one surface.
fn action_card<F: Fn() + 'static>(
    title: &str,
    subtitle: &str,
    primary: bool,
    theme: &dyn Theme,
    on_click: F,
) -> View {
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let (bg, hover_bg, border_color, title_color, subtitle_color) = if primary {
        let fg = theme.button().primary_text.unwrap_or(tc.text);
        let hover = theme.button().primary_hover.unwrap_or(tc.primary);
        (tc.primary, hover, tc.primary, fg, fg.with_alpha(0.78))
    } else {
        (
            tc.surface,
            tc.hover_overlay,
            tc.border,
            tc.text,
            tc.text_secondary,
        )
    };

    let title_view = label(title)
        .typography(body)
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();
    let subtitle_view = label(subtitle)
        .typography(small)
        .color(subtitle_color)
        .build();

    vstack(vec![title_view, subtitle_view])
        .gap(Space::Px(2.0))
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(10.0), Space::Px(12.0))
                .background(bg)
                .border(1.0, border_color)
                .corner_radius(Radius::Px(8.0))
                .cursor(CursorStyle::Pointer)
        })
        .hover_style(StyleOverride::new().background(hover_bg))
        .role(Role::Button)
        .label(title)
        .on_click(on_click)
}

/// Replaces the user's home directory prefix with `~` so paths stay compact.
#[cfg(not(target_arch = "wasm32"))]
fn shorten_home_path(path: &str) -> String {
    if let Some(home) = dirs::home_dir()
        && let Some(home_str) = home.to_str()
        && let Some(rest) = path.strip_prefix(home_str)
    {
        if rest.is_empty() {
            return "~".to_string();
        }
        if rest.starts_with(std::path::MAIN_SEPARATOR) {
            return format!("~{rest}");
        }
    }
    path.to_string()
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
        .map(shorten_home_path)
        .unwrap_or_default();
    let exists = path.exists();
    let relative = format_relative_time(entry.last_opened);

    let title_color = if exists { tc.text } else { tc.text_secondary };
    let title_view = label(&name)
        .typography(body)
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();

    let path_text = if exists {
        parent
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
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let remove_btn = label("\u{00D7}")
        .typography(body)
        .color(tc.text_tertiary)
        .build()
        .with_style(|s| {
            s.padding_vh(Space::Px(2.0), Space::Px(6.0))
                .corner_radius(Radius::Px(4.0))
                .cursor(CursorStyle::Pointer)
                .flex_shrink(0.0)
        })
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .role(Role::Button)
        .label(format!("Remove {name} from recent projects"))
        .on_click_event({
            let path = path.clone();
            let forget = actions.forget_recent.clone();
            move |_| {
                forget(path.clone());
                EventResult::Consume
            }
        });

    let left = vstack(vec![title_view, path_view])
        .gap(Space::Px(2.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden));

    let row = hstack(vec![left, time_view, remove_btn])
        .gap(Space::Px(8.0))
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(8.0), Space::Px(8.0))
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
                    if f(path.clone()) {
                        visible.set(false);
                    }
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
    let hint = label("Projects you open or save will appear here.")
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
    use lumina::ViewTree;

    fn stub_actions(succeed: bool) -> WelcomeActions {
        WelcomeActions {
            new_project: Rc::new(move || succeed),
            #[cfg(not(target_arch = "wasm32"))]
            open_project: Rc::new(move || succeed),
            #[cfg(not(target_arch = "wasm32"))]
            open_path: Rc::new(move |_| succeed),
            #[cfg(not(target_arch = "wasm32"))]
            forget_recent: Rc::new(|_| {}),
            open_sample: Rc::new(move || succeed),
            recent_projects: Rc::new(Vec::new),
            show_on_startup: Rc::new(|| true),
            set_show_on_startup: Rc::new(|_| {}),
            settings_revision: Signal::new(0),
        }
    }

    #[test]
    fn welcome_state_starts_visible() {
        let s = WelcomeState::new();
        assert!(s.visible.get_untracked());
    }

    #[test]
    fn welcome_state_honors_startup_preference() {
        let s = WelcomeState::with_visible(false);
        assert!(!s.visible.get_untracked());
    }

    #[test]
    fn welcome_visible_signal_can_toggle() {
        let s = WelcomeState::new();
        s.visible.set(false);
        assert!(!s.visible.get_untracked());
        s.visible.set(true);
        assert!(s.visible.get_untracked());
    }

    /// Regression test for the welcome layout overflow bug: the top separator
    /// must keep its 1px height, the Start and Recent column headings must
    /// top-align, and the recent scroll viewport must stay strictly inside
    /// the body between header and footer.
    #[test]
    fn welcome_columns_align_and_separators_do_not_collapse() {
        let state = WelcomeState::new();
        let actions = stub_actions(true);
        let recent = vec![
            RecentProject {
                path: "/tmp/one.lumina".to_string(),
                last_opened: 1_700_000_000,
            },
            RecentProject {
                path: "/tmp/two.lumina".to_string(),
                last_opened: 1_700_000_000,
            },
        ];

        let mut tree = ViewTree::new(build_dialog(&state, &actions, &recent)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("welcome-top-sep").expect("top separator");
        let (_, bottom_sep) = tree
            .view_by_key("welcome-bottom-sep")
            .expect("bottom separator");
        assert!(
            top_sep.height >= 1.0,
            "top separator collapsed: {top_sep:?}"
        );
        assert!(
            bottom_sep.height >= 1.0,
            "bottom separator collapsed: {bottom_sep:?}"
        );

        let (_, start_h) = tree
            .view_by_key("welcome-start-heading")
            .expect("start heading");
        let (_, recent_h) = tree
            .view_by_key("welcome-recent-heading")
            .expect("recent heading");
        assert!(
            (start_h.y - recent_h.y).abs() < 1.0,
            "Start ({}) and Recent ({}) headings misaligned",
            start_h.y,
            recent_h.y
        );

        let (_, header) = tree.view_by_key("welcome-header").expect("header");
        let (_, footer) = tree.view_by_key("welcome-footer").expect("footer");
        let (_, scroller) = tree
            .view_by_key("welcome-recent-scroll-viewport")
            .expect("recent scroller");
        assert!(
            scroller.y >= header.y + header.height,
            "recent scroller ({}) overlapped header bottom ({})",
            scroller.y,
            header.y + header.height
        );
        assert!(
            scroller.y + scroller.height <= footer.y + 0.5,
            "recent scroller bottom ({}) overlapped footer ({})",
            scroller.y + scroller.height,
            footer.y
        );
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
