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

use lumina::{
    Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View, clone,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{EventResult, PointerEvent};
use lumina_ui::layout::{Divider, columns, hstack, label, vstack};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration, Tooltip,
};
use lumina_ui::theme::{Space, TextMetrics, TextTier};
use lumina_ui::theme::{Theme, ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, dialog_shell, scroll_view};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::widgets::{MenuEntry, menu, menu_item, menu_separator};
use lumina_ui::{Radius, ScrollState};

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
    #[cfg(not(target_arch = "wasm32"))]
    ctx_visible: Signal<bool>,
    #[cfg(not(target_arch = "wasm32"))]
    ctx_position: Signal<(f32, f32)>,
    #[cfg(not(target_arch = "wasm32"))]
    ctx_target: Signal<Option<PathBuf>>,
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
            #[cfg(not(target_arch = "wasm32"))]
            ctx_visible: Signal::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            ctx_position: Signal::new((0.0, 0.0)),
            #[cfg(not(target_arch = "wasm32"))]
            ctx_target: Signal::new(None),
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
    pub open_template: Rc<dyn Fn(&'static str) -> bool>,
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
    crate::editor_ui::builder_modal(&state.visible, "welcome-modal")
        .content(clone!([state, actions], move || {
            // Subscribe to settings changes so removing a recent item or
            // toggling "Show on startup" refreshes the dialog live.
            let _ = actions.settings_revision.get();
            let recent = (actions.recent_projects)();
            build_dialog(&state, &actions, &recent)
        }))
        // Escape dismisses; outside-click does not so an accidental click on
        // launch doesn't dismiss before the user chooses a starting action.
        .dismiss_on_escape(true)
        .dismiss_on_outside(false)
        .on_cancel(clone!([state => st], move || {
            #[cfg(not(target_arch = "wasm32"))]
            st.ctx_visible.set(false);
            st.visible.set(false);
        }))
        .build()
}

fn build_dialog(state: &WelcomeState, actions: &WelcomeActions, recent: &[RecentProject]) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let small = theme.text_style(TextTier::Caption);

    let version_pill = label(format!("v{}", env!("CARGO_PKG_VERSION")))
        .caption()
        .build()
        .with_style(move |s| {
            s.padding_vh(Space::Px(2.0), Space::Px(8.0))
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Full)
                .flex_shrink(0.0)
        });

    // ── Quick Start column ──────────────────────────────────────────────
    let quick_heading =
        section_label("Start", tc.text_secondary, small).key("welcome-start-heading");

    let new_card = action_card(
        "New Project",
        "Start with a blank canvas",
        true,
        &*theme,
        clone!([state.visible => visible, actions.new_project => f], move || {
            if f() {
                visible.set(false);
            }
        }),
    );

    #[cfg(not(target_arch = "wasm32"))]
    let open_card = action_card(
        "Open Project\u{2026}",
        "Browse for a project file on disk",
        false,
        &*theme,
        clone!([state.visible => visible, actions.open_project => f], move || {
            if f() {
                visible.set(false);
            }
        }),
    );

    let sample_card = action_card(
        "Try Taskflow Sample",
        "Explore a 3-screen interactive demo",
        false,
        &*theme,
        clone!([state.visible => visible, actions.open_sample => f], move || {
            if f() {
                visible.set(false);
            }
        }),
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

    // ── Recent column ───────────────────────────────────────────────────
    let recent_heading =
        section_label("Recent", tc.text_secondary, small).key("welcome-recent-heading");

    let recent_body: View = if recent.is_empty() {
        lumina_ui::widgets::empty_state("No recent projects")
            .description("Projects you open or save will appear here.")
            .build()
            .with_style(|mut s| {
                s.height = lumina::Dimension::Auto;
                s.flex_grow(1.0).min_height(0.0)
            })
    } else {
        let rows: Vec<View> = recent
            .iter()
            .map(|entry| recent_row(entry, actions.clone(), state, tc))
            .collect();
        let list = vstack(rows).gap(Space::Xs).build().fill_width();
        let scroller = scroll_view(list)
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
        .key("welcome-recent-column")
        .with_style(|s| {
            s.flex_grow(1.0)
                .min_width(0.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        });
    #[cfg(not(target_arch = "wasm32"))]
    let recent_column =
        recent_column.user_data(build_recent_context_menu_registration(state, actions));

    // ── Two-column body ─────────────────────────────────────────────────
    let body_row = columns(vec![
        quick_column,
        Divider::vertical().color(tc.border).build(),
        recent_column,
    ])
    .gap(Space::Px(20.0))
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .padding_vh(Space::Px(20.0), Space::Px(24.0))
    });

    // ── Starter Templates strip ─────────────────────────────────────────
    let templates_heading = section_label("Starter Templates", tc.text_secondary, small)
        .key("welcome-templates-heading");
    let template_cards: Vec<View> = crate::templates::TEMPLATES
        .iter()
        .map(|tpl| {
            let id = tpl.id;
            action_card(
                tpl.name,
                tpl.summary,
                false,
                &*theme,
                clone!([state.visible => visible, actions.open_template => f], move || {
                    if f(id) {
                        visible.set(false);
                    }
                }),
            )
            .with_style(|s| s.flex_grow(1.0).flex_basis(0.0).min_width(0.0))
        })
        .collect();
    let mut cards_iter = template_cards.into_iter();
    let row_one: Vec<View> = cards_iter.by_ref().take(2).collect();
    let row_two: Vec<View> = cards_iter.collect();
    let template_rows = vstack(vec![
        hstack(row_one)
            .gap(Space::Sm)
            .align(lumina::AlignItems::Stretch)
            .build()
            .fill_width(),
        hstack(row_two)
            .gap(Space::Sm)
            .align(lumina::AlignItems::Stretch)
            .build()
            .fill_width(),
    ])
    .gap(Space::Sm)
    .build()
    .fill_width();
    let templates_section = vstack(vec![templates_heading, template_rows])
        .gap(Space::Sm)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .padding_vh(Space::Px(12.0), Space::Px(24.0))
        });

    let full_body = vstack(vec![
        body_row,
        Divider::new().color(tc.border).build(),
        templates_section,
    ])
    .gap(Space::Px(0.0))
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
    });

    // ── Footer leading toggle ───────────────────────────────────────────
    let show_startup = (actions.show_on_startup)();
    let startup_checkbox = widgets::checkbox(show_startup, "Show on startup")
        .build()
        .on_click(clone!(
            [actions.set_show_on_startup => set_show],
            move || set_show(!show_startup)
        ));

    dialog_shell("Lumina Builder", full_body)
        .subtitle("Design Lumina UIs visually. Export to idiomatic Rust.")
        .header_trailing(version_pill)
        .size(720.0, 560.0)
        .footer_leading(startup_checkbox)
        .cancel_label("Close")
        .on_cancel(clone!([state => st], move || {
            #[cfg(not(target_arch = "wasm32"))]
            st.ctx_visible.set(false);
            st.visible.set(false);
        }))
        .build()
}

#[cfg(not(target_arch = "wasm32"))]
fn build_recent_context_menu_registration(
    state: &WelcomeState,
    actions: &WelcomeActions,
) -> OverlayRegistration {
    let content: Rc<dyn Fn() -> View> = clone!(
        [state, actions],
        Rc::new(move || build_recent_context_menu_content(&state, &actions))
    );
    OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
        state.ctx_visible.clone(),
        state.ctx_position.clone(),
        content,
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn build_recent_context_menu_content(state: &WelcomeState, actions: &WelcomeActions) -> View {
    let target = state.ctx_target.get_untracked();

    let items: Vec<MenuEntry> = if let Some(path) = target {
        let exists = path.exists();
        let copy_str = path.to_string_lossy().into_owned();

        vec![
            menu_item("Open")
                .disabled(!exists)
                .action(clone!(
                    [path, actions.open_path => open_fn, state.visible => visible],
                    move || {
                        if open_fn(path.clone()) {
                            visible.set(false);
                        }
                    }
                ))
                .into(),
            menu_item("Reveal in File Manager")
                .disabled(!exists)
                .action(clone!([path], move || {
                    let _ = lumina::reveal_in_file_manager(&path);
                }))
                .into(),
            menu_item("Copy Path")
                .action(move || {
                    crate::editor_ui::copy_to_clipboard_quiet(copy_str.as_str());
                })
                .into(),
            menu_separator(),
            menu_item("Remove from Recent")
                .action(clone!([actions.forget_recent => forget_fn], move || {
                    forget_fn(path.clone())
                }))
                .into(),
        ]
    } else {
        vec![menu_item("No Actions").disabled(true).into()]
    };

    menu(items).close_signal(&state.ctx_visible).build()
}

// =============================================================================
// Helpers
// =============================================================================

fn section_label(text: &str, color: Color, style: TextMetrics) -> View {
    crate::editor_ui::section_heading(text, color, style)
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

    let (bg, hover_override, border_color, title_color, subtitle_color) = if primary {
        let fg = theme.button().primary_text.unwrap_or(tc.text);
        let hover = theme.button().primary_hover.unwrap_or(tc.primary);
        (
            tc.primary,
            StyleOverride::new().background(hover),
            tc.primary,
            fg,
            fg.with_alpha(0.78),
        )
    } else {
        (
            tc.surface,
            StyleOverride::new().background_overlay(tc.hover_overlay),
            tc.border,
            tc.text,
            tc.text_secondary,
        )
    };

    let title_view = label(title)
        .body()
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .build();
    let subtitle_view = label(subtitle).caption().color(subtitle_color).build();

    let focus = theme.focus_ring();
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
        .hover_style(hover_override)
        .pressed_style(StyleOverride::new().scale(0.985))
        .focused_style(
            StyleOverride::new()
                .outline(focus.width, tc.focus_ring)
                .outline_offset(focus.offset),
        )
        .focusable(true)
        .role(Role::Button)
        .label(title)
        .on_click(on_click)
}

/// Replaces the user's home directory prefix with `~` so paths stay compact.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn shorten_home_path(path: &str) -> String {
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
    state: &WelcomeState,
    tc: &ThemeColors,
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
        .body()
        .color(title_color)
        .weight(FontWeight::SemiBold)
        .truncate()
        .build();

    let path_text = if exists {
        parent
    } else {
        format!("Missing  \u{00B7}  {parent}")
    };
    let path_view = label(&path_text)
        .caption()
        .color(if exists { tc.text_tertiary } else { tc.warning })
        .truncate()
        .build();

    let time_view = label(&relative).caption().tertiary().build().no_shrink();

    let remove_btn = lumina_ui::widgets::icon_button(
        lumina_ui::WidgetIcons::builtin().close,
        format!("Remove {name} from recent projects"),
    )
    .size(12.0)
    .color(tc.text_tertiary)
    .build()
    .on_click_event(clone!(
        [path, actions.forget_recent => forget],
        move |_| {
            forget(path.clone());
            EventResult::Consume
        }
    ));

    let left = vstack(vec![title_view, path_view])
        .gap(Space::Px(2.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0).overflow(Overflow::Hidden));

    let row = hstack(vec![left, time_view, remove_btn])
        .gap(Space::Px(8.0))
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

    let row = row.on_context_menu(clone!(
        [
            path => ctx_path,
            state.ctx_target => ctx_target,
            state.ctx_position => ctx_position,
            state.ctx_visible => ctx_visible,
        ],
        move |e: &PointerEvent| {
            ctx_target.set(Some(ctx_path.clone()));
            ctx_position.set((e.x, e.y));
            ctx_visible.set(true);
            EventResult::Consume
        }
    ));

    let current_theme = ThemeContext::current_theme();
    let focus = current_theme.focus_ring();
    let full_path_tip = if exists {
        entry.path.clone()
    } else {
        format!("File not found: {}", entry.path)
    };
    let interactive_row = if exists {
        row.hover_style(StyleOverride::new().background(tc.hover_overlay))
            .focused_style(
                StyleOverride::new()
                    .outline(focus.width, tc.focus_ring)
                    .outline_offset(focus.offset),
            )
            .focusable(true)
            .role(Role::Button)
            .label(format!("Open {name}"))
            .on_click(clone!(
                [path, actions.open_path => f, state.visible => visible],
                move || {
                    if f(path.clone()) {
                        visible.set(false);
                    }
                }
            ))
    } else {
        row.role(Role::ListItem).label(format!("{name} (missing)"))
    };

    Tooltip::new(full_path_tip)
        .key(format!("welcome-recent-tip-{}", entry.path))
        .placement(OverlayAlignment::Top)
        .trigger(interactive_row)
        .build()
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
fn recent_row(
    _entry: &RecentProject,
    _actions: WelcomeActions,
    _state: &WelcomeState,
    _tc: &ThemeColors,
) -> View {
    View::new()
}

/// Formats a Unix timestamp as a coarse "time ago" string. Coarse on
/// purpose — the welcome screen needs an at-a-glance recency cue, not
/// minute-precision. "Today / Yesterday / 3 days ago / 2 weeks ago /
/// N months ago / N years ago".
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn format_relative_time(unix_seconds: u64) -> String {
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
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
            open_template: Rc::new(move |_| succeed),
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

        let (_, top_sep) = tree
            .view_by_key("dialog-shell-top-sep")
            .expect("top separator");
        let (_, bottom_sep) = tree
            .view_by_key("dialog-shell-bottom-sep")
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

        let (_, header) = tree.view_by_key("dialog-shell-header").expect("header");
        let (_, footer) = tree.view_by_key("dialog-shell-footer").expect("footer");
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn welcome_recent_context_menu_registers_nested_overlay_and_builds() {
        let state = WelcomeState::new();
        let actions = stub_actions(true);
        let recent = vec![RecentProject {
            path: "/tmp/nonexistent-lumina-project.lumina".to_string(),
            last_opened: 1_700_000_000,
        }];

        let mut tree = ViewTree::new(build_dialog(&state, &actions, &recent)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let has_ctx = tree
            .query_user_data::<OverlayRegistration>()
            .into_iter()
            .any(|(_, key, reg, _)| {
                key == Some("welcome-recent-column")
                    && matches!(reg, OverlayRegistration::ContextMenu(_))
            });
        assert!(
            has_ctx,
            "welcome-recent-column must register a ContextMenu overlay"
        );

        state.ctx_target.set(Some(PathBuf::from(
            "/tmp/nonexistent-lumina-project.lumina",
        )));
        let menu_view = build_recent_context_menu_content(&state, &actions);
        let mut menu_tree = ViewTree::new(menu_view).expect("menu tree");
        menu_tree.compute_layout(400.0, 400.0).expect("layout");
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
