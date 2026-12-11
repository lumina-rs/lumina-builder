//! Collapsible per-view explanatory guides for Lumina Builder's five workspaces.
//!
//! Renders a non-blocking, height-animated guide band directly beneath the
//! toolbar so new users can read the spatial map, quick-start workflow, and key
//! concepts of `Screens`, `Flow`, `Theme`, `Materials`, or `Distribute` while
//! interacting directly with the live workspace underneath. Visibility is
//! persisted per view in [`EditorSettings::hidden_view_guides`] through the
//! shared `Rc<RefCell<Settings>>` cell.

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{AlignItems, FontWeight, Signal, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{columns, hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, collapsible, icon};
use lumina_ui::{Alignment as OverlayAlignment, Tooltip};

use crate::icons::ToolbarIcons;
use crate::materials_view::WorkspaceMode;
use crate::preferences::Settings;
use crate::shortcuts;

// =============================================================================
// State
// =============================================================================

/// Reactive state for the per-view explanatory guides.
///
/// Backed directly by the workspace's shared [`Settings`] cell and
/// `settings_revision` signal so toggles from the toolbar, Help menu, `F1`
/// shortcut, guide header, and Preferences dialog stay in sync from a single
/// source of truth.
#[derive(Clone)]
pub struct ViewGuideState {
    shared_settings: Rc<RefCell<Settings>>,
    settings_revision: Signal<u64>,
}

impl ViewGuideState {
    /// Creates view-guide state backed by the workspace's shared settings cell.
    pub fn new(shared_settings: Rc<RefCell<Settings>>, settings_revision: Signal<u64>) -> Self {
        Self {
            shared_settings,
            settings_revision,
        }
    }

    /// Returns `true` when the guide for `mode` is currently expanded.
    ///
    /// Tracks `settings_revision` so reactive UI components rebuild on change.
    pub fn is_open(&self, mode: WorkspaceMode) -> bool {
        let _ = self.settings_revision.get();
        self.is_open_untracked(mode)
    }

    /// Untracked check of whether the guide for `mode` is expanded.
    pub fn is_open_untracked(&self, mode: WorkspaceMode) -> bool {
        !self
            .shared_settings
            .borrow()
            .editor
            .is_view_guide_hidden(mode)
    }

    /// Number of guides currently visible (`0..=5`), tracking `settings_revision`.
    pub fn visible_count(&self) -> usize {
        let _ = self.settings_revision.get();
        self.shared_settings
            .borrow()
            .editor
            .visible_view_guide_count()
    }

    /// Toggles the guide for `mode` open or closed and persists settings.
    pub fn toggle(&self, mode: WorkspaceMode) {
        self.mutate(|settings| {
            settings.editor.toggle_view_guide(mode);
        });
    }

    /// Hides the guide for `mode` and persists settings.
    pub fn hide(&self, mode: WorkspaceMode) {
        self.mutate(|settings| {
            settings.editor.set_view_guide_hidden(mode, true);
        });
    }

    /// Expands all five view guides and persists settings.
    pub fn show_all(&self) {
        self.mutate(|settings| {
            settings.editor.show_all_view_guides();
        });
    }

    /// Hides all five view guides and persists settings.
    pub fn hide_all(&self) {
        self.mutate(|settings| {
            settings.editor.hide_all_view_guides();
        });
    }

    fn mutate(&self, f: impl FnOnce(&mut Settings)) {
        {
            let mut settings = self.shared_settings.borrow_mut();
            f(&mut settings);
            // Never overwrite the developer's on-disk settings during unit tests.
            #[cfg(not(test))]
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.settings_revision.update(|r| *r = r.wrapping_add(1));
    }
}

// =============================================================================
// Guide Content
// =============================================================================

struct ZoneItem {
    area: &'static str,
    detail: &'static str,
}

struct ViewGuideContent {
    mode: WorkspaceMode,
    summary: &'static str,
    zones: &'static [ZoneItem],
    steps: &'static [&'static str],
    tips: Vec<String>,
    next_mode: Option<WorkspaceMode>,
}

fn content_for(mode: WorkspaceMode) -> ViewGuideContent {
    let preview_key = shortcuts::preview().display();
    let export_key = shortcuts::export().display();

    match mode {
        WorkspaceMode::Screens => ViewGuideContent {
            mode,
            summary: "Build each screen\u{2019}s widget tree visually, then tune layout, style, and events.",
            zones: &[
                ZoneItem {
                    area: "Left",
                    detail: "Screens list, Layers hierarchy tree, and searchable Widget Palette.",
                },
                ZoneItem {
                    area: "Center",
                    detail: "Interactive artboard canvas for placing, selecting, and aligning widgets.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Inspector for properties, layout, style overrides, materials, and Events.",
                },
            ],
            steps: &[
                "Drag a container (VStack/HStack) or widget from the Palette onto the artboard.",
                "Select any widget to edit its copy, spacing, style, or assigned Material in the Inspector.",
                "Add Events to wire Navigate To transitions or name Rust handlers for app.rs.",
            ],
            tips: vec![
                "Hold Space (or press H) to pan the canvas; press V to return to Select.".into(),
                format!("Press {preview_key} anytime to test interactions in Live Preview."),
                "Visual changes export to ui.rs; your behavioral Rust code stays safe in app.rs."
                    .into(),
            ],
            next_mode: Some(WorkspaceMode::Flow),
        },
        WorkspaceMode::Flow => ViewGuideContent {
            mode,
            summary: "See every screen and navigation transition together as an interactive map.",
            zones: &[
                ZoneItem {
                    area: "Top bar",
                    detail: "Screen and transition totals, broken-link warnings, zoom, Fit, and + Screen.",
                },
                ZoneItem {
                    area: "Center",
                    detail: "Pannable flow graph of screen cards and directed transition arrows.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Flow Inspector for the entry screen, default transition, or selected edge.",
                },
            ],
            steps: &[
                "Drag screen cards to arrange your app\u{2019}s journey; double-click a card to edit it.",
                "Click an arrow or midpoint pill to change its target, mode (Push/Replace), or animation.",
                "Use Preview on any screen or edge to watch the exact transition run live.",
            ],
            tips: vec![
                "Arrows come from Navigate To actions configured on widget Events in Screens."
                    .into(),
                "Red edges highlight broken links whose target screen was renamed or deleted."
                    .into(),
                "Reset Layout auto-arranges cards cleanly outward from your entry screen.".into(),
            ],
            next_mode: Some(WorkspaceMode::Theme),
        },
        WorkspaceMode::Theme => ViewGuideContent {
            mode,
            summary: "Shape your app\u{2019}s visual language from macro mood down to individual widgets.",
            zones: &[
                ZoneItem {
                    area: "Left",
                    detail: "Built-in themes, Single vs. Follow OS light/dark appearance, and custom files.",
                },
                ZoneItem {
                    area: "Center",
                    detail: "Live Specimen stress-test, Current Screen preview, Split Diff, and TOML/JSON drawer.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Progressive tabs: DNA (macro sliders), Tokens (color & scale matrix), and Widgets.",
                },
            ],
            steps: &[
                "Pick a built-in starting theme on the left \u{2014} your first edit auto-forks a custom theme.",
                "Start in DNA to dial accent, polarity, corner radius, spacing, and motion together.",
                "Watch the top Contrast Health bar and use Auto-Fix if any pair drops below WCAG AA.",
            ],
            tips: vec![
                "Work left to right (DNA \u{2192} Tokens \u{2192} Widgets) and override widgets only when needed."
                    .into(),
                "Use Split Diff (Curtain wipe or Side-by-Side) to compare your edits against any built-in reference."
                    .into(),
                "Toggle Preview on Builder to try your theme live on the builder\u{2019}s own chrome."
                    .into(),
            ],
            next_mode: Some(WorkspaceMode::Materials),
        },
        WorkspaceMode::Materials => ViewGuideContent {
            mode,
            summary: "Author reusable optical surfaces (glass, frost, acrylic, tint) on a live stage.",
            zones: &[
                ZoneItem {
                    area: "Left",
                    detail: "Project Materials (with usage counts) and 5 families of built-in presets.",
                },
                ZoneItem {
                    area: "Center",
                    detail: "Interactive stage \u{2014} drag, rotate, and test materials over real backdrops.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Grouped Surface, Backdrop Blur, Displacement, Lighting, Bevel, and Shadow controls.",
                },
            ],
            steps: &[
                "Browse a preset family on the left; adjusting any control auto-forks it into your project.",
                "Drag the preview card over Current Screen or Color Shapes to judge legibility and blur.",
                "Assign named materials to containers in Screens, or click Copy Rust for standalone code.",
            ],
            tips: vec![
                "Click a material\u{2019}s usage badge on the left to jump straight to the widget using it."
                    .into(),
                "Steer specular highlights across bevels with the Surface & Lighting XY pad.".into(),
                "Copy Rust shares the exact emitter used by export \u{2014} what you preview is what ships."
                    .into(),
            ],
            next_mode: Some(WorkspaceMode::Distribute),
        },
        WorkspaceMode::Distribute => ViewGuideContent {
            mode,
            summary: "Export your design to Rust, compile release builds, and bundle native packages.",
            zones: &[
                ZoneItem {
                    area: "Left",
                    detail: "Export crate folder, target platform, formats, app identity, and signing metadata.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Ship/Cancel bar, Dry Run pipeline preview, live progress, build log, and artifacts.",
                },
            ],
            steps: &[
                "Choose an export directory and fill in your App Name, Version, and Bundle ID on the left.",
                "Verify host preflight checks and select target formats (.app, .dmg, .deb, .msi, or Web).",
                "Click Ship to export ui.rs, build, and bundle \u{2014} then Reveal outputs in your file manager.",
            ],
            tips: vec![
                "Re-shipping regenerates ui.rs automatically without overwriting your logic in app.rs."
                    .into(),
                "Signing secrets stay out of project files; credentials come from environment or keychain."
                    .into(),
                format!("Need raw Rust source only? Press {export_key} to open the Export Crate dialog."),
            ],
            next_mode: None,
        },
    }
}

// =============================================================================
// View Builder
// =============================================================================

/// Builds the height-animated collapsible View Guide band for `mode`.
///
/// Always returns a container with stable key `"workspace-view-guide"` so
/// `collapsible` can spring smoothly between `0px` and its natural height when
/// toggled.
pub fn build_view_guide(
    state: &ViewGuideState,
    mode: WorkspaceMode,
    on_switch_mode: impl Fn(WorkspaceMode) + 'static,
) -> View {
    let is_open = state.is_open(mode);
    let body = build_guide_body(state, mode, on_switch_mode);
    collapsible(is_open, body)
        .key("workspace-view-guide")
        .build()
}

fn build_guide_body(
    state: &ViewGuideState,
    mode: WorkspaceMode,
    on_switch_mode: impl Fn(WorkspaceMode) + 'static,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let spec = content_for(mode);

    let header = build_header(state, &spec, tc, body, small, on_switch_mode);

    let zones_card = build_zones_card(spec.zones, tc, small);
    let steps_card = build_steps_card(spec.steps, tc, small);
    let tips_card = build_tips_card(&spec.tips, tc, small);

    let cards = columns([zones_card, steps_card, tips_card])
        .gap(Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0));

    let content = vstack([header, cards])
        .gap(Space::Md)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding_vh(Space::Md, Space::Lg)
                .background(tc.background)
        });

    let bottom_sep = View::new().key("view-guide-bottom-sep").style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .flex_shrink(0.0)
            .background(tc.border),
    );

    vstack([content, bottom_sep])
        .gap(Space::Px(0.0))
        .build()
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
}

fn build_header(
    state: &ViewGuideState,
    spec: &ViewGuideContent,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
    on_switch_mode: impl Fn(WorkspaceMode) + 'static,
) -> View {
    let help_icon = icon(ToolbarIcons::builtin().help)
        .size(14.0)
        .color(tc.primary)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let title = label(format!("{} Guide", spec.mode.label()))
        .typography(body)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let step_pill = label(format!(
        "{} of {}",
        spec.mode.step_number(),
        WorkspaceMode::ALL.len()
    ))
    .typography(small)
    .color(tc.text_secondary)
    .build()
    .with_style(move |s| {
        s.padding_vh(Space::Px(1.0), Space::Px(7.0))
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Full)
            .flex_shrink(0.0)
    });

    let summary = label(spec.summary)
        .typography(small)
        .color(tc.text_secondary)
        .wrap()
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let mut actions: Vec<View> = Vec::new();
    if let Some(next) = spec.next_mode {
        actions.push(
            widgets::button(format!("Next: {} \u{2192}", next.label()))
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click(move || on_switch_mode(next)),
        );
    }

    let hide_state = state.clone();
    let hide_mode = spec.mode;
    let hide_btn = widgets::button("Hide")
        .variant(ButtonVariant::Secondary)
        .build()
        .label(format!("Hide {} guide", spec.mode.label()))
        .on_click(move || hide_state.hide(hide_mode));

    let hide_wrapped = Tooltip::new(format!(
        "Hide {} guide ({})",
        spec.mode.label(),
        shortcuts::view_guide().display()
    ))
    .key(format!("view-guide-hide-{}", spec.mode.key()))
    .trigger(hide_btn)
    .placement(OverlayAlignment::Bottom)
    .build();

    actions.push(hide_wrapped);

    let trailing = hstack(actions)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    hstack([help_icon, title, step_pill, summary, trailing])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0))
}

fn card_container(
    key: &'static str,
    title: &str,
    rows: Vec<View>,
    tc: &ThemeColors,
    small: TextMetrics,
) -> View {
    let heading = label(title)
        .typography(small)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build();

    let mut children = Vec::with_capacity(rows.len() + 1);
    children.push(heading);
    children.extend(rows);

    vstack(children)
        .gap(Space::Sm)
        .build()
        .key(key)
        .with_style(move |s| {
            // `width(0.0)` with `flex_grow(1.0)` gives all three cards strictly
            // equal widths regardless of line-length differences.
            s.width(0.0)
                .flex_grow(1.0)
                .min_width(0.0)
                .padding(Space::Md)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Md)
        })
}

fn build_zones_card(zones: &[ZoneItem], tc: &ThemeColors, small: TextMetrics) -> View {
    let rows = zones
        .iter()
        .map(|z| {
            let area_tag = label(z.area)
                .typography(small)
                .color(tc.text)
                .weight(FontWeight::Medium)
                .build()
                .with_style(move |s| {
                    s.min_width(54.0)
                        .padding_vh(Space::Px(1.0), Space::Px(6.0))
                        .center()
                        .background(tc.background)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0)
                });

            let detail = label(z.detail)
                .typography(small)
                .color(tc.text_secondary)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([area_tag, detail])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect();

    card_container(
        "view-guide-card-zones",
        "What\u{2019}s on Screen",
        rows,
        tc,
        small,
    )
}

fn build_steps_card(steps: &[&'static str], tc: &ThemeColors, small: TextMetrics) -> View {
    let rows = steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let num_badge = label(format!("{}", i + 1))
                .typography(small)
                .color(tc.primary)
                .weight(FontWeight::SemiBold)
                .build()
                .with_style(move |s| {
                    s.min_width(18.0)
                        .padding_vh(Space::Px(0.0), Space::Px(5.0))
                        .center()
                        .background(tc.primary.with_alpha(0.14))
                        .corner_radius(Radius::Full)
                        .flex_shrink(0.0)
                });

            let text = label(*step)
                .typography(small)
                .color(tc.text_secondary)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([num_badge, text])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect();

    card_container("view-guide-card-steps", "Quick Start", rows, tc, small)
}

fn build_tips_card(tips: &[String], tc: &ThemeColors, small: TextMetrics) -> View {
    let rows = tips
        .iter()
        .map(|tip| {
            let dot = label("\u{2022}")
                .typography(small)
                .color(tc.text_tertiary)
                .build()
                .with_style(|s| s.flex_shrink(0.0));

            let text = label(tip)
                .typography(small)
                .color(tc.text_secondary)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([dot, text])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect();

    card_container("view-guide-card-tips", "Good to Know", rows, tc, small)
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state() -> ViewGuideState {
        let settings = Rc::new(RefCell::new(Settings::default()));
        let rev = Signal::new(0u64);
        ViewGuideState::new(settings, rev)
    }

    #[test]
    fn all_five_views_have_complete_guide_content() {
        for mode in WorkspaceMode::ALL {
            let content = content_for(mode);
            assert_eq!(content.mode, mode);
            assert!(
                !content.summary.is_empty(),
                "summary missing for {}",
                mode.label()
            );
            assert!(
                content.zones.len() >= 2,
                "expected at least 2 screen zones for {}",
                mode.label()
            );
            assert_eq!(
                content.steps.len(),
                3,
                "expected 3 quick-start steps for {}",
                mode.label()
            );
            assert_eq!(
                content.tips.len(),
                3,
                "expected 3 tips for {}",
                mode.label()
            );
        }
    }

    #[test]
    fn toggle_hide_and_bulk_actions_update_per_view_state() {
        let state = test_state();
        assert_eq!(state.visible_count(), WorkspaceMode::ALL.len());
        assert!(state.is_open(WorkspaceMode::Screens));
        assert!(state.is_open(WorkspaceMode::Materials));

        state.hide(WorkspaceMode::Screens);
        assert!(!state.is_open(WorkspaceMode::Screens));
        assert!(state.is_open(WorkspaceMode::Materials));
        assert_eq!(state.visible_count(), 4);

        state.toggle(WorkspaceMode::Screens);
        assert!(state.is_open(WorkspaceMode::Screens));
        assert_eq!(state.visible_count(), 5);

        state.hide_all();
        assert_eq!(state.visible_count(), 0);
        for mode in WorkspaceMode::ALL {
            assert!(!state.is_open(mode));
        }

        state.show_all();
        assert_eq!(state.visible_count(), WorkspaceMode::ALL.len());
        for mode in WorkspaceMode::ALL {
            assert!(state.is_open(mode));
        }
    }

    #[test]
    fn expanded_and_collapsed_layout_bounds_across_all_views() {
        use lumina::{TextMeasurer, ViewTree};

        struct CharMeasurer;
        impl TextMeasurer for CharMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                let char_w = font_size * 0.55;
                let natural_w = text.chars().count() as f32 * char_w;
                match max_width {
                    Some(max_w) if max_w > 0.0 && natural_w > max_w => {
                        let lines = (natural_w / max_w).ceil().max(1.0);
                        (max_w, lines * line_height)
                    }
                    _ => (natural_w, line_height),
                }
            }
        }

        let state = test_state();
        for mode in WorkspaceMode::ALL {
            let mut open_tree =
                ViewTree::new(build_view_guide(&state, mode, |_| {})).expect("open view guide");
            open_tree
                .compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
                .expect("layout");

            let (_, guide) = open_tree
                .view_by_key("workspace-view-guide")
                .expect("guide container");
            let (_, sep) = open_tree
                .view_by_key("view-guide-bottom-sep")
                .expect("bottom sep");
            let (_, zones_card) = open_tree
                .view_by_key("view-guide-card-zones")
                .expect("zones card");
            let (_, steps_card) = open_tree
                .view_by_key("view-guide-card-steps")
                .expect("steps card");
            let (_, tips_card) = open_tree
                .view_by_key("view-guide-card-tips")
                .expect("tips card");

            assert!(
                guide.height > 100.0 && guide.height < 320.0,
                "{} guide height out of bounds: {} px",
                mode.label(),
                guide.height
            );
            assert!(
                sep.height >= 1.0,
                "{} bottom separator collapsed: {:?}",
                mode.label(),
                sep
            );
            assert!(
                (zones_card.width - steps_card.width).abs() < 2.0
                    && (steps_card.width - tips_card.width).abs() < 2.0,
                "{} guide cards should share width equally: zones={}, steps={}, tips={}",
                mode.label(),
                zones_card.width,
                steps_card.width,
                tips_card.width
            );

            state.hide(mode);
            let mut closed_tree =
                ViewTree::new(build_view_guide(&state, mode, |_| {})).expect("closed view guide");
            closed_tree
                .compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
                .expect("layout");

            let (_, collapsed) = closed_tree
                .view_by_key("workspace-view-guide")
                .expect("collapsed guide container");
            assert!(
                collapsed.height < 0.5,
                "{} collapsed guide should take 0px, got {} px",
                mode.label(),
                collapsed.height
            );
        }
    }
}
