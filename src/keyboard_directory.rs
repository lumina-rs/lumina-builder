//! Keyboard shortcut directory — modal listing all available shortcuts.
//!
//! Shows shortcuts organized by category in a two-column layout for
//! easy scanning. The dialog sizes itself to fit all content so
//! everything is visible at a glance. Opened via the Help menu or
//! its own shortcut.

use lumina::{AlignItems, FontWeight, Overflow, Role, Shortcut, Signal, Style, View};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

use crate::shortcuts;

// =============================================================================
// State
// =============================================================================

/// Reactive state for the keyboard directory modal.
#[derive(Clone)]
pub struct KeyboardDirectoryState {
    /// Whether the directory modal is currently shown.
    pub visible: Signal<bool>,
    /// Scroll state for the shortcuts body on compact viewports / large UI scales.
    pub scroll: Signal<ScrollState>,
}

impl KeyboardDirectoryState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            scroll: Signal::new(ScrollState::new()),
        }
    }

    /// Opens the keyboard directory modal and resets scroll to the top.
    pub fn open(&self) {
        self.scroll.set(ScrollState::new());
        self.visible.set(true);
    }
}

impl Default for KeyboardDirectoryState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Shortcut Data
// =============================================================================

/// A single shortcut entry for display.
struct ShortcutEntry {
    keys: Shortcut,
    description: &'static str,
}

/// A named category of shortcuts.
struct ShortcutCategory {
    name: &'static str,
    entries: Vec<ShortcutEntry>,
}

fn entry(keys: Shortcut, description: &'static str) -> ShortcutEntry {
    ShortcutEntry { keys, description }
}

/// All keyboard shortcuts in the app, organized by category.
fn shortcut_categories() -> Vec<ShortcutCategory> {
    vec![
        ShortcutCategory {
            name: "File",
            entries: vec![
                entry(shortcuts::new_project(), "New project"),
                entry(shortcuts::open_project(), "Open project"),
                entry(shortcuts::save(), "Save"),
                entry(shortcuts::save_as(), "Save as\u{2026}"),
                entry(shortcuts::export(), "Export to Rust\u{2026}"),
            ],
        },
        ShortcutCategory {
            name: "Edit",
            entries: vec![
                entry(shortcuts::undo(), "Undo"),
                entry(shortcuts::redo(), "Redo"),
                entry(shortcuts::cut(), "Cut"),
                entry(shortcuts::copy(), "Copy"),
                entry(shortcuts::paste(), "Paste"),
                entry(shortcuts::duplicate(), "Duplicate"),
                entry(shortcuts::delete_selected(), "Delete selected"),
            ],
        },
        ShortcutCategory {
            name: "Canvas",
            entries: vec![
                entry(shortcuts::wrap_in_container(), "Wrap in container"),
                entry(shortcuts::unwrap_container(), "Unwrap container"),
                entry(shortcuts::search_project(), "Search project"),
                entry(shortcuts::dismiss(), "Dismiss"),
            ],
        },
        ShortcutCategory {
            name: "Tools",
            entries: vec![
                entry(shortcuts::selection_tool(), "Selection tool"),
                entry(shortcuts::hand_tool(), "Hand tool"),
                entry(shortcuts::pan_while_held(), "Hold to pan"),
            ],
        },
        ShortcutCategory {
            name: "View",
            entries: vec![
                entry(shortcuts::zoom_in(), "Zoom in"),
                entry(shortcuts::zoom_out(), "Zoom out"),
                entry(shortcuts::zoom_to_fit(), "Zoom to fit"),
                entry(shortcuts::zoom_to_selection(), "Zoom to selection"),
                entry(shortcuts::increase_ui_size(), "Increase UI size"),
                entry(shortcuts::decrease_ui_size(), "Decrease UI size"),
                entry(shortcuts::cycle_theme(), "Cycle theme"),
            ],
        },
        ShortcutCategory {
            name: "Alignment",
            entries: vec![
                entry(shortcuts::align_left(), "Align left"),
                entry(shortcuts::align_right(), "Align right"),
                entry(shortcuts::align_top(), "Align top"),
                entry(shortcuts::align_bottom(), "Align bottom"),
                entry(shortcuts::center_horizontally(), "Center horizontally"),
                entry(shortcuts::center_vertically(), "Center vertically"),
            ],
        },
        ShortcutCategory {
            name: "App",
            entries: vec![
                entry(shortcuts::preferences(), "Preferences"),
                entry(shortcuts::keyboard_directory(), "Keyboard shortcuts"),
                entry(shortcuts::quit(), "Quit"),
            ],
        },
    ]
}

// =============================================================================
// Build
// =============================================================================

/// Builds the keyboard shortcut directory modal.
pub fn build_keyboard_directory(state: &KeyboardDirectoryState) -> View {
    let state = state.clone();
    Modal::new(&state.visible)
        .key("keyboard-directory-modal")
        .content(move || build_dialog(&state))
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(lumina::Color::BLACK.with_alpha(0.45)),
        })
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

/// Estimates the pixel height of one column of categories, given the
/// current theme's font sizes. Used to size the dialog so everything
/// is visible without scrolling.
fn estimate_column_height(
    categories: &[ShortcutCategory],
    body: TextMetrics,
    small: TextMetrics,
) -> f32 {
    let heading_h = body.line_height + 4.0; // heading text + padding_bottom
    let row_h = small.line_height + 8.0; // description text + vertical padding
    let row_gap = 2.0;
    let cat_gap = 20.0;

    let mut h = 0.0;
    for (i, cat) in categories.iter().enumerate() {
        if i > 0 {
            h += cat_gap;
        }
        h += heading_h;
        for j in 0..cat.entries.len() {
            h += row_h;
            if j + 1 < cat.entries.len() {
                h += row_gap;
            }
        }
    }
    h
}

fn build_dialog(state: &KeyboardDirectoryState) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let title_style = theme.text_style(TextTier::Subtitle);
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    // ── Header ──────────────────────────────────────────────────────────
    let title = label("Keyboard Shortcuts")
        .typography(title_style)
        .color(tc.text)
        .build();

    let subtitle = label("All available shortcuts in Lumina Builder")
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let header_text = vstack(vec![title, subtitle]).gap(Space::Xs).build();

    let header = hstack(vec![
        header_text,
        View::new().with_style(|s| s.flex_grow(1.0)),
    ])
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Px(20.0))
            .flex_shrink(0.0)
    })
    .key("kbd-header");

    // ── Two-column shortcut grid ────────────────────────────────────────
    // Split categories across two columns for scanability; an odd count
    // leaves the extra category on the left.
    let categories = shortcut_categories();
    let mid = categories.len().div_ceil(2);
    let (left_cats, right_cats) = categories.split_at(mid);

    let left_col = build_column(left_cats, tc, body, small);
    let right_col = build_column(right_cats, tc, body, small);

    let columns = hstack(vec![left_col, right_col])
        .gap(Space::Xxl)
        .align(AlignItems::Start)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(12.0), Space::Px(24.0))
        });

    let body_scroll = scroll_view(columns)
        .fill()
        .scroll(&state.scroll)
        .key_prefix("kbd-shortcuts")
        .build();

    let body_pane = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden),
        )
        .child(body_scroll);

    // ── Footer ──────────────────────────────────────────────────────────
    let close_btn = widgets::button("Close")
        .variant(ButtonVariant::Ghost)
        .build()
        .on_click({
            let visible = state.visible.clone();
            move || visible.set(false)
        });

    let footer = hstack(vec![
        View::new().with_style(|s| s.flex_grow(1.0)),
        close_btn,
    ])
    .gap(Space::Md)
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .padding(Space::Px(16.0))
            .flex_shrink(0.0)
    })
    .key("kbd-footer");

    // ── Container ───────────────────────────────────────────────────────
    // Size the dialog to fit content up to a sensible max height; if the
    // UI density is Large/XL or the window is compact, the body scrolls.
    let left_h = estimate_column_height(left_cats, body, small);
    let right_h = estimate_column_height(right_cats, body, small);
    let content_h = left_h.max(right_h);

    let header_h = 20.0 + title_style.line_height + 2.0 + small.line_height + 20.0;
    let footer_h = 16.0 + 32.0 + 16.0; // padding + button + padding
    let chrome_h = header_h + footer_h + 2.0 + 24.0; // separators + body padding
    let dialog_h = ((content_h + chrome_h) * density).round().min(620.0);

    let dialog_w = (760.0 * density).round().min(860.0);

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
            separator(tc).key("kbd-top-sep"),
            body_pane,
            separator(tc).key("kbd-bottom-sep"),
            footer,
        ])
        .role(Role::Dialog)
        .label("Keyboard Shortcuts")
}

// =============================================================================
// Helpers
// =============================================================================

fn build_column(
    categories: &[ShortcutCategory],
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let sections: Vec<View> = categories
        .iter()
        .map(|cat| build_category(cat, tc, body, small))
        .collect();

    vstack(sections)
        .gap(Space::Px(20.0))
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
}

fn separator(tc: &ThemeColors) -> View {
    View::new().style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .flex_shrink(0.0)
            .background(tc.border),
    )
}

fn build_category(
    category: &ShortcutCategory,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let heading = label(category.name)
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(Space::Px(4.0)));

    let mut rows: Vec<View> = vec![heading];

    for entry in &category.entries {
        rows.push(shortcut_row(entry, tc, small));
    }

    vstack(rows)
        .gap(Space::Xs)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn shortcut_row(entry: &ShortcutEntry, tc: &ThemeColors, small: TextMetrics) -> View {
    let description = label(entry.description)
        .typography(small)
        .color(tc.text_secondary)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let key_label = label(entry.keys.display())
        .typography(small)
        .color(tc.text)
        .weight(FontWeight::Medium)
        .build()
        .with_style(|s| {
            s.padding_vh(Space::Px(2.0), Space::Px(8.0))
                .background(tc.surface.with_alpha(0.6))
                .corner_radius(Radius::Px(4.0))
                .border(1.0, tc.border)
                .flex_shrink(0.0)
        });

    hstack(vec![description, key_label])
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(4.0), Space::Px(0.0))
                .align(lumina::AlignItems::Center)
        })
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_starts_hidden() {
        let s = KeyboardDirectoryState::new();
        assert!(!s.visible.get_untracked());
    }

    #[test]
    fn open_sets_visible() {
        let s = KeyboardDirectoryState::new();
        s.open();
        assert!(s.visible.get_untracked());
    }

    #[test]
    fn categories_are_non_empty() {
        for category in shortcut_categories() {
            assert!(
                !category.name.is_empty(),
                "category name should not be empty"
            );
            assert!(
                !category.entries.is_empty(),
                "category '{}' should have at least one entry",
                category.name
            );
        }
    }

    #[test]
    fn all_entries_have_descriptions() {
        for category in shortcut_categories() {
            for entry in &category.entries {
                assert!(
                    !entry.description.is_empty(),
                    "description should not be empty for shortcut '{}'",
                    entry.keys.display()
                );
            }
        }
    }

    #[test]
    fn dialog_height_fits_all_content() {
        // Verify the estimate produces a reasonable height for current data.
        // Using the neutral ramp's body and caption tiers.
        let scale = lumina_ui::theme::TypeScale::default();
        let density = lumina_ui::theme::Density::default();
        let body = scale.resolve(TextTier::Body, &density);
        let small = scale.resolve(TextTier::Caption, &density);
        let categories = shortcut_categories();
        let (left, right) = categories.split_at(categories.len().div_ceil(2));
        let left_h = estimate_column_height(left, body, small);
        let right_h = estimate_column_height(right, body, small);

        // Both columns should be non-trivial height
        assert!(left_h > 200.0, "left column too short: {left_h}");
        assert!(right_h > 200.0, "right column too short: {right_h}");

        // Taller column shouldn't exceed a reasonable max
        let max_h = left_h.max(right_h);
        assert!(max_h < 800.0, "content too tall for a dialog: {max_h}");
    }

    #[test]
    fn keyboard_directory_separators_and_scroller_are_bounded() {
        use lumina::ViewTree;
        let state = KeyboardDirectoryState::new();
        let mut tree = ViewTree::new(build_dialog(&state)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("kbd-top-sep").expect("top sep");
        let (_, bottom_sep) = tree.view_by_key("kbd-bottom-sep").expect("bottom sep");
        let (_, scroller) = tree
            .view_by_key("kbd-shortcuts-scroll-viewport")
            .expect("scroller");

        assert!(top_sep.height >= 1.0, "top sep collapsed: {top_sep:?}");
        assert!(
            bottom_sep.height >= 1.0,
            "bottom sep collapsed: {bottom_sep:?}"
        );
        assert!(
            scroller.height > 200.0,
            "shortcuts scroller collapsed to {} px",
            scroller.height
        );
    }
}
