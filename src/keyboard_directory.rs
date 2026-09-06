//! Keyboard shortcut directory — modal listing all available shortcuts.
//!
//! Shows shortcuts organized by category in a two-column layout for
//! easy scanning. The dialog sizes itself to fit all content so
//! everything is visible at a glance. Opened via the Help menu or
//! Cmd+/.

use lumina::{AlignItems, FontWeight, Overflow, Role, Signal, Style, View};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{StyledText, TextStyle, TextTier};
use lumina_ui::theme::{ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant};
use lumina_ui::{Modal, ModalBackdrop};

// =============================================================================
// State
// =============================================================================

/// Reactive state for the keyboard directory modal.
#[derive(Clone)]
pub struct KeyboardDirectoryState {
    /// Whether the directory modal is currently shown.
    pub visible: Signal<bool>,
}

impl KeyboardDirectoryState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
        }
    }

    /// Opens the keyboard directory modal.
    pub fn open(&self) {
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
    keys: &'static str,
    description: &'static str,
}

/// A named category of shortcuts.
struct ShortcutCategory {
    name: &'static str,
    entries: &'static [ShortcutEntry],
}

/// All keyboard shortcuts in the app, organized by category.
///
/// Mac symbols: \u{2318} Cmd, \u{21E7} Shift, \u{2325} Option/Alt,
/// \u{232B} Delete/Backspace
const SHORTCUT_CATEGORIES: &[ShortcutCategory] = &[
    ShortcutCategory {
        name: "File",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318}N",
                description: "New project",
            },
            ShortcutEntry {
                keys: "\u{2318}O",
                description: "Open project",
            },
            ShortcutEntry {
                keys: "\u{2318}S",
                description: "Save",
            },
            ShortcutEntry {
                keys: "\u{21E7}\u{2318}S",
                description: "Save as\u{2026}",
            },
        ],
    },
    ShortcutCategory {
        name: "Edit",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318}Z",
                description: "Undo",
            },
            ShortcutEntry {
                keys: "\u{21E7}\u{2318}Z",
                description: "Redo",
            },
            ShortcutEntry {
                keys: "\u{2318}X",
                description: "Cut",
            },
            ShortcutEntry {
                keys: "\u{2318}C",
                description: "Copy",
            },
            ShortcutEntry {
                keys: "\u{2318}V",
                description: "Paste",
            },
            ShortcutEntry {
                keys: "\u{2318}D",
                description: "Duplicate",
            },
            ShortcutEntry {
                keys: "\u{232B}",
                description: "Delete selected",
            },
        ],
    },
    ShortcutCategory {
        name: "Canvas",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318}G",
                description: "Wrap in container",
            },
            ShortcutEntry {
                keys: "\u{21E7}\u{2318}G",
                description: "Unwrap container",
            },
            ShortcutEntry {
                keys: "\u{2318}F",
                description: "Search project",
            },
            ShortcutEntry {
                keys: "Esc",
                description: "Dismiss",
            },
        ],
    },
    ShortcutCategory {
        name: "Tools",
        entries: &[
            ShortcutEntry {
                keys: "V",
                description: "Selection tool",
            },
            ShortcutEntry {
                keys: "H",
                description: "Hand tool",
            },
            ShortcutEntry {
                keys: "Space",
                description: "Hold to pan",
            },
        ],
    },
    ShortcutCategory {
        name: "View",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318}0",
                description: "Zoom to fit",
            },
            ShortcutEntry {
                keys: "\u{2318}1",
                description: "Zoom to selection",
            },
            ShortcutEntry {
                keys: "\u{2318}]",
                description: "Increase UI size",
            },
            ShortcutEntry {
                keys: "\u{2318}[",
                description: "Decrease UI size",
            },
            ShortcutEntry {
                keys: "\u{21E7}D",
                description: "Cycle theme",
            },
        ],
    },
    ShortcutCategory {
        name: "Alignment",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318}\u{2325}\u{2190}",
                description: "Align left",
            },
            ShortcutEntry {
                keys: "\u{2318}\u{2325}\u{2192}",
                description: "Align right",
            },
            ShortcutEntry {
                keys: "\u{2318}\u{2325}\u{2191}",
                description: "Align top",
            },
            ShortcutEntry {
                keys: "\u{2318}\u{2325}\u{2193}",
                description: "Align bottom",
            },
            ShortcutEntry {
                keys: "\u{2318}\u{2325}H",
                description: "Center horizontally",
            },
            ShortcutEntry {
                keys: "\u{2318}\u{2325}M",
                description: "Center vertically",
            },
        ],
    },
    ShortcutCategory {
        name: "App",
        entries: &[
            ShortcutEntry {
                keys: "\u{2318},",
                description: "Preferences",
            },
            ShortcutEntry {
                keys: "\u{2318}/",
                description: "Keyboard shortcuts",
            },
            ShortcutEntry {
                keys: "\u{2318}Q",
                description: "Quit",
            },
        ],
    },
];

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
    body: TextStyle,
    small: TextStyle,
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

    let header_text = vstack(vec![title, subtitle]).gap(2.0).build();

    let header = hstack(vec![
        header_text,
        View::new().with_style(|s| s.flex_grow(1.0)),
    ])
    .build()
    .with_style(|s| s.width_percent(100.0).padding(20.0));

    // ── Two-column shortcut grid ────────────────────────────────────────
    // Split categories across two columns for scanability; an odd count
    // leaves the extra category on the left.
    let mid = SHORTCUT_CATEGORIES.len().div_ceil(2);
    let left_cats = &SHORTCUT_CATEGORIES[..mid];
    let right_cats = &SHORTCUT_CATEGORIES[mid..];

    let left_col = build_column(left_cats, tc, body, small);
    let right_col = build_column(right_cats, tc, body, small);

    let columns = hstack(vec![left_col, right_col])
        .gap(32.0)
        .align(AlignItems::Start)
        .build()
        .with_style(|s| s.width_percent(100.0).padding_vh(12.0, 24.0));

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
    .gap(8.0)
    .build()
    .with_style(|s| s.width_percent(100.0).padding(16.0));

    // ── Container ───────────────────────────────────────────────────────
    // Size the dialog to fit all content. The width is fixed; the height
    // is computed from the tallest column so nothing is clipped.
    let left_h = estimate_column_height(left_cats, body, small);
    let right_h = estimate_column_height(right_cats, body, small);
    let content_h = left_h.max(right_h);

    let header_h = 20.0 + title_style.line_height + 2.0 + small.line_height + 20.0;
    let footer_h = 16.0 + 32.0 + 16.0; // padding + button + padding
    let chrome_h = header_h + footer_h + 2.0 + 24.0; // separators + body padding
    let dialog_h = ((content_h + chrome_h) * density).round();

    let dialog_w = (760.0 * density).round();

    View::new()
        .style(
            Style::new()
                .width(dialog_w)
                .height(dialog_h)
                .background(tc.surface_elevated)
                .corner_radius(12.0)
                .border(1.0, tc.border)
                .overflow(Overflow::Hidden)
                .column(),
        )
        .children(vec![header, separator(tc), columns, separator(tc), footer])
        .role(Role::Dialog)
        .label("Keyboard Shortcuts")
}

// =============================================================================
// Helpers
// =============================================================================

fn build_column(
    categories: &[ShortcutCategory],
    tc: &ThemeColors,
    body: TextStyle,
    small: TextStyle,
) -> View {
    let sections: Vec<View> = categories
        .iter()
        .map(|cat| build_category(cat, tc, body, small))
        .collect();

    vstack(sections)
        .gap(20.0)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0))
}

fn separator(tc: &ThemeColors) -> View {
    View::new().style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .background(tc.border),
    )
}

fn build_category(
    category: &ShortcutCategory,
    tc: &ThemeColors,
    body: TextStyle,
    small: TextStyle,
) -> View {
    let heading = label(category.name)
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.padding_bottom(4.0));

    let mut rows: Vec<View> = vec![heading];

    for entry in category.entries {
        rows.push(shortcut_row(entry, tc, small));
    }

    vstack(rows)
        .gap(2.0)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn shortcut_row(entry: &ShortcutEntry, tc: &ThemeColors, small: TextStyle) -> View {
    let description = label(entry.description)
        .typography(small)
        .color(tc.text_secondary)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let key_label = label(entry.keys)
        .typography(small)
        .color(tc.text)
        .weight(FontWeight::Medium)
        .build()
        .with_style(|s| {
            s.padding_vh(2.0, 8.0)
                .background(tc.surface.with_alpha(0.6))
                .corner_radius(4.0)
                .border(1.0, tc.border)
                .flex_shrink(0.0)
        });

    hstack(vec![description, key_label])
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(4.0, 0.0)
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
        for category in SHORTCUT_CATEGORIES {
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
    fn all_entries_have_keys_and_descriptions() {
        for category in SHORTCUT_CATEGORIES {
            for entry in category.entries {
                assert!(!entry.keys.is_empty(), "shortcut key should not be empty");
                assert!(
                    !entry.description.is_empty(),
                    "description should not be empty for key '{}'",
                    entry.keys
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
        let mid = SHORTCUT_CATEGORIES.len().div_ceil(2);
        let left_h = estimate_column_height(&SHORTCUT_CATEGORIES[..mid], body, small);
        let right_h = estimate_column_height(&SHORTCUT_CATEGORIES[mid..], body, small);

        // Both columns should be non-trivial height
        assert!(left_h > 200.0, "left column too short: {left_h}");
        assert!(right_h > 200.0, "right column too short: {right_h}");

        // Taller column shouldn't exceed a reasonable max
        let max_h = left_h.max(right_h);
        assert!(max_h < 800.0, "content too tall for a dialog: {max_h}");
    }
}
