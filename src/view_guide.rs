//! On-demand per-view guide popover for Lumina Builder's five workspaces.
//!
//! Opens from the toolbar `Guide` button (or `F1` / Help menu) as an anchored
//! `Popover` so the workspace launches unobstructed and never shifts layout.
//! Each view's guide (`Screens`, `Flow`, `Theme`, `Materials`, `Distribute`) is
//! organized into three focused tabs (`Quick Start`, `On Screen`, `Tips`) with
//! an in-place `Next` link for touring all five modes. Unviewed guides display
//! a quiet accent dot on the toolbar button until opened, persisted via
//! [`EditorSettings::seen_view_guides`].

use std::cell::RefCell;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, Role, Signal, Style, StyleOverride, View,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, ThemeColors, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, icon, icon_button, tabs, with_control_size,
};
use lumina_ui::{Alignment as OverlayAlignment, Popover, Radius, Tooltip, WidgetIcons};

use crate::icons::ToolbarIcons;
use crate::keybindings;
use crate::materials_view::WorkspaceMode;
use crate::preferences::Settings;

/// Logical width of the anchored View Guide popover body.
const POPOVER_WIDTH: f32 = 416.0;

/// Minimum height of the active tab pane so switching between `Quick Start`,
/// `On Screen`, and `Tips` keeps the footer vertically steady.
const TAB_BODY_MIN_HEIGHT: f32 = 132.0;

const TAB_LABELS: [&str; 3] = ["Quick Start", "On Screen", "Tips"];

// =============================================================================
// State
// =============================================================================

/// Reactive state for the on-demand per-view guide popover.
///
/// Open/closed state and the active tab are session-only so the app always
/// opens cleanly into the workspace. Per-view "seen" markers are persisted in
/// the shared [`Settings`] cell so the toolbar's unread dot clears once a view's
/// guide has been opened.
#[derive(Clone)]
pub struct ViewGuideState {
    open: Signal<bool>,
    active_tab: Signal<usize>,
    shared_settings: Rc<RefCell<Settings>>,
    settings_revision: Signal<u64>,
    actions: lumina_ui::ActionRegistry,
}

impl ViewGuideState {
    /// Creates view-guide state backed by the workspace's shared settings cell.
    pub fn new(shared_settings: Rc<RefCell<Settings>>, settings_revision: Signal<u64>) -> Self {
        Self {
            open: Signal::new(false),
            active_tab: Signal::new(0),
            shared_settings,
            settings_revision,
            actions: keybindings::default_registry(),
        }
    }

    /// Connects the view guide to the workspace's live action registry so
    /// shortcut hints reflect user keybindings.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
    }

    /// Underlying visibility signal bound to the toolbar [`Popover`].
    pub fn open_signal(&self) -> &Signal<bool> {
        &self.open
    }

    /// Returns `true` while the guide popover is open, tracking `open`.
    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// Returns `true` if the user has not yet opened the guide for `mode`.
    ///
    /// Tracks `settings_revision` so the toolbar indicator updates reactively.
    pub fn has_unseen(&self, mode: WorkspaceMode) -> bool {
        let _ = self.settings_revision.get();
        !self
            .shared_settings
            .borrow()
            .editor
            .is_view_guide_seen(mode)
    }

    /// Number of workspace view guides opened at least once (`0..=5`).
    #[cfg(test)]
    pub fn seen_count(&self) -> usize {
        let _ = self.settings_revision.get();
        self.shared_settings.borrow().editor.seen_view_guide_count()
    }

    /// Opens the guide popover for `mode` on `Quick Start` and marks `mode` seen.
    pub fn open_for(&self, mode: WorkspaceMode) {
        self.active_tab.set(0);
        self.mark_seen(mode);
        self.open.set(true);
    }

    /// Advances an already-open guide to `mode`, resetting to `Quick Start`
    /// and marking `mode` as seen.
    pub fn advance_to(&self, mode: WorkspaceMode) {
        self.active_tab.set(0);
        self.mark_seen(mode);
    }

    /// Closes the guide popover.
    pub fn close(&self) {
        self.open.set(false);
    }

    /// Toggles the guide popover for `mode`, marking `mode` seen on open.
    pub fn toggle(&self, mode: WorkspaceMode) {
        if self.open.get_untracked() {
            self.open.set(false);
        } else {
            self.open_for(mode);
        }
    }

    /// Marks `mode` as seen in persisted settings (no-op if already recorded).
    pub fn mark_seen(&self, mode: WorkspaceMode) {
        let changed = {
            let mut settings = self.shared_settings.borrow_mut();
            let newly_seen = settings.editor.mark_view_guide_seen(mode);
            if newly_seen {
                // Never overwrite the developer's on-disk settings during unit tests.
                #[cfg(not(test))]
                if let Err(e) = settings.save() {
                    eprintln!("Failed to save preferences: {e}");
                }
            }
            newly_seen
        };
        if changed {
            self.settings_revision.update(|r| *r = r.wrapping_add(1));
        }
    }

    /// Clears all persisted seen markers so unread indicators reappear.
    #[cfg(test)]
    pub fn reset_seen(&self) {
        {
            let mut settings = self.shared_settings.borrow_mut();
            settings.editor.reset_seen_view_guides();
            #[cfg(not(test))]
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.settings_revision.update(|r| *r = r.wrapping_add(1));
    }

    /// Selects a tab inside the popover (`0` = Quick Start, `1` = On Screen, `2` = Tips).
    #[cfg(test)]
    pub fn set_tab(&self, idx: usize) {
        self.active_tab.set(idx.min(TAB_LABELS.len() - 1));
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

fn content_for(mode: WorkspaceMode, actions: &lumina_ui::ActionRegistry) -> ViewGuideContent {
    let preview_tip = match actions.shortcut(keybindings::CANVAS_PREVIEW) {
        Some(sc) => format!(
            "Press {} anytime to test interactions in Live Preview.",
            sc.display()
        ),
        None => "Click Preview anytime to test interactions in Live Preview.".into(),
    };
    let export_tip = match actions.shortcut(keybindings::FILE_EXPORT) {
        Some(sc) => format!(
            "Need raw Rust source only? Press {} to open the Export Crate dialog.",
            sc.display()
        ),
        None => {
            "Need raw Rust source only? Open File \u{2192} Export to open the Export Crate dialog."
                .into()
        }
    };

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
                preview_tip,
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
                    detail: "Export crate folder, target platform, formats, app icon, identity, and signing metadata.",
                },
                ZoneItem {
                    area: "Right",
                    detail: "Ship/Cancel bar, Dry Run pipeline preview, live progress, build log, and artifacts.",
                },
            ],
            steps: &[
                "Choose an export directory, pick a PNG app icon, and fill in your App Name, Version, and Bundle ID on the left.",
                "Verify host preflight checks and select target formats (.app, .dmg, .deb, .msi, or Web).",
                "Click Ship to export ui.rs, build, and bundle \u{2014} then Reveal outputs in your file manager.",
            ],
            tips: vec![
                "Re-shipping regenerates ui.rs automatically without overwriting your logic in app.rs."
                    .into(),
                "Signing secrets stay out of project files; credentials come from environment or keychain."
                    .into(),
                export_tip,
            ],
            next_mode: None,
        },
    }
}

// =============================================================================
// Toolbar Trigger + Anchored Popover
// =============================================================================

/// Styling parameters inherited from the workspace toolbar so the Guide button
/// matches sibling controls.
pub struct GuideButtonStyle {
    pub height: f32,
    pub radius: f32,
    pub active_bg: Color,
}

/// Callbacks invoked from inside the View Guide popover footer.
#[derive(Clone)]
pub struct GuideActions {
    pub switch_mode: Rc<dyn Fn(WorkspaceMode)>,
    pub open_shortcuts: Rc<dyn Fn()>,
    pub open_docs: Rc<dyn Fn(WorkspaceMode)>,
}

/// Builds the toolbar `Guide` button wrapped in its anchored [`Popover`] and
/// hover [`Tooltip`].
///
/// The popover reads `mode_signal` reactively inside its content builder so
/// clicking `Next: <Mode> →` switches workspaces and refreshes the guide in
/// place without dismissing or shifting the anchor.
pub fn build_guide_toolbar_button(
    state: &ViewGuideState,
    mode_signal: Signal<WorkspaceMode>,
    style: GuideButtonStyle,
    actions: GuideActions,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let focus = theme.focus_ring();
    let active_mode = mode_signal.get();
    let guide_open = state.is_open();
    let has_unseen = state.has_unseen(active_mode);

    let guide_bg = if guide_open {
        style.active_bg
    } else {
        Color::TRANSPARENT
    };
    let guide_fg = if guide_open {
        tc.text
    } else {
        tc.text_secondary
    };
    let accent_fg = crate::theme::accent_ink(tc.primary, tc.surface);
    let guide_icon_color = if guide_open || has_unseen {
        accent_fg
    } else {
        guide_fg
    };

    let mut trigger_children = vec![
        icon(ToolbarIcons::builtin().help)
            .size(14.0)
            .color(guide_icon_color)
            .build(),
        label("Guide")
            .typography(theme.text_style(TextTier::Caption))
            .color(guide_fg)
            .weight(if guide_open {
                FontWeight::SemiBold
            } else {
                FontWeight::Normal
            })
            .build(),
    ];

    if !guide_open && has_unseen {
        trigger_children.push(
            View::new().key("tb-view-guide-dot").style(
                Style::new()
                    .width(6.0)
                    .height(6.0)
                    .corner_radius(Radius::Full)
                    .background(accent_fg)
                    .flex_shrink(0.0),
            ),
        );
    }

    let trigger = View::new()
        .style(
            Style::new()
                .row()
                .height(style.height)
                .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                .align(AlignItems::Center)
                .gap(Space::Xs)
                .corner_radius(Radius::Px(style.radius))
                .background(guide_bg)
                .cursor(CursorStyle::Pointer),
        )
        .hover_style(StyleOverride::new().background(if guide_open {
            style.active_bg
        } else {
            tc.hover_overlay
        }))
        .focused_style(
            StyleOverride::new()
                .outline(focus.width, tc.focus_ring)
                .outline_offset(focus.offset),
        )
        .children(trigger_children)
        .role(Role::Button)
        .label(format!("Toggle {} guide", active_mode.label()));

    let popover_state = state.clone();
    let popover_mode = mode_signal.clone();
    let toggle_state = state.clone();
    let popover = Popover::new(state.open_signal())
        .key("tb-view-guide-popover")
        .placement(OverlayAlignment::BottomEnd)
        .offset(6.0)
        .trap_focus(true)
        .trigger(trigger)
        .content(move || {
            let current_mode = popover_mode.get();
            build_guide_popover_content(&popover_state, current_mode, &actions)
        })
        .build()
        // Replace Popover's default toggle handler so opening also marks the
        // current view as seen and clears the unread dot immediately.
        .on_click(move || toggle_state.toggle(active_mode));

    let _ = state.actions.revision().get();
    let guide_tip = if guide_open {
        keybindings::tooltip_with_shortcut(
            &format!("Hide {} guide", active_mode.label()),
            &state.actions,
            keybindings::APP_VIEW_GUIDE,
        )
    } else {
        keybindings::tooltip_with_shortcut(
            &format!("Open {} guide", active_mode.label()),
            &state.actions,
            keybindings::APP_VIEW_GUIDE,
        )
    };

    Tooltip::new(guide_tip)
        .key("tb-view-guide")
        .trigger(popover)
        .placement(OverlayAlignment::Bottom)
        .build()
}

// =============================================================================
// Popover Content
// =============================================================================

/// Builds the tabbed body rendered inside the anchored View Guide popover.
pub fn build_guide_popover_content(
    state: &ViewGuideState,
    mode: WorkspaceMode,
    actions: &GuideActions,
) -> View {
    with_control_size(ControlSize::Small, || {
        build_guide_popover_content_inner(state, mode, actions)
    })
}

fn build_guide_popover_content_inner(
    state: &ViewGuideState,
    mode: WorkspaceMode,
    actions: &GuideActions,
) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let _ = state.actions.revision().get();
    let spec = content_for(mode, &state.actions);

    let header = build_header(state, &spec, tc, body, small);

    let summary = label(spec.summary)
        .typography(small)
        .color(tc.text_secondary)
        .wrap()
        .build()
        .key("view-guide-summary")
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let tab_bar = tabs(&TAB_LABELS, &state.active_tab)
        .build()
        .key("view-guide-tabs")
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let active_tab = state.active_tab.get();
    let tab_rows = match active_tab {
        1 => build_zones_rows(spec.zones, tc, small),
        2 => build_tips_rows(&spec.tips, tc, small),
        _ => build_steps_rows(spec.steps, tc, small),
    };

    let tab_body = vstack(tab_rows)
        .gap(Space::Sm)
        .build()
        .key("view-guide-tab-body")
        .with_style(|s| {
            s.width_percent(100.0)
                .min_height(TAB_BODY_MIN_HEIGHT)
                .padding_vh(Space::Xs, Space::Px(0.0))
                .flex_shrink(0.0)
        });

    let footer_sep = View::new().key("view-guide-footer-sep").style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .flex_shrink(0.0)
            .background(tc.border),
    );

    let footer = build_footer(state, &spec, actions);

    vstack([header, summary, tab_bar, tab_body, footer_sep, footer])
        .gap(Space::Sm)
        .build()
        .key("view-guide-popover-content")
        .with_style(|s| s.width(POPOVER_WIDTH).padding(Space::Xs))
}

fn build_header(
    state: &ViewGuideState,
    spec: &ViewGuideContent,
    tc: &ThemeColors,
    body: TextMetrics,
    small: TextMetrics,
) -> View {
    let help_icon = icon(ToolbarIcons::builtin().help)
        .size(14.0)
        .color(crate::theme::accent_ink(tc.primary, tc.surface))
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

    let spacer = View::new().style(Style::new().flex_grow(1.0));

    let close_state = state.clone();
    let close_btn = icon_button(
        WidgetIcons::builtin().close,
        format!("Close {} guide", spec.mode.label()),
    )
    .tooltip(keybindings::tooltip_with_shortcut(
        "Close guide",
        &state.actions,
        keybindings::APP_VIEW_GUIDE,
    ))
    .size(12.0)
    .color(tc.text_secondary)
    .build()
    .key("view-guide-close")
    .on_click(move || close_state.close());

    hstack([help_icon, title, step_pill, spacer, close_btn])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .key("view-guide-header")
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
}

fn build_steps_rows(steps: &[&'static str], tc: &ThemeColors, small: TextMetrics) -> Vec<View> {
    let (badge_bg, badge_fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.14);
    steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            // Wrap the digit label in a fixed square flex container so `.center()`
            // centers the measured text glyph inside a true circle (`center()` on
            // a leaf text node only affects child layout, not its own text).
            let num_badge = View::new()
                .key(format!("view-guide-step-badge-{}", i + 1))
                .style(
                    Style::new()
                        .width(18.0)
                        .height(18.0)
                        .center()
                        .background(badge_bg)
                        .corner_radius(Radius::Full)
                        .flex_shrink(0.0),
                )
                .child(
                    label(format!("{}", i + 1))
                        .typography(small)
                        .color(badge_fg)
                        .weight(FontWeight::SemiBold)
                        .build()
                        .key(format!("view-guide-step-digit-{}", i + 1)),
                );

            let text = label(*step)
                .typography(small)
                .color(tc.text)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([num_badge, text])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect()
}

fn build_zones_rows(zones: &[ZoneItem], tc: &ThemeColors, small: TextMetrics) -> Vec<View> {
    zones
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let area_tag = View::new()
                .key(format!("view-guide-zone-tag-{i}"))
                .style(
                    Style::new()
                        .min_width(54.0)
                        .padding_vh(Space::Px(1.0), Space::Px(6.0))
                        .center()
                        .background(tc.background)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0),
                )
                .child(
                    label(z.area)
                        .typography(small)
                        .color(tc.text)
                        .weight(FontWeight::Medium)
                        .build()
                        .key(format!("view-guide-zone-label-{i}")),
                );

            let detail = label(z.detail)
                .typography(small)
                .color(tc.text)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([area_tag, detail])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect()
}

fn build_tips_rows(tips: &[String], tc: &ThemeColors, small: TextMetrics) -> Vec<View> {
    let bullet_color = crate::theme::accent_ink(tc.primary, tc.surface);
    tips.iter()
        .map(|tip| {
            let dot = label("\u{2022}")
                .typography(small)
                .color(bullet_color)
                .build()
                .with_style(|s| s.flex_shrink(0.0));

            let text = label(tip)
                .typography(small)
                .color(tc.text)
                .wrap()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));

            hstack([dot, text])
                .gap(Space::Sm)
                .align(AlignItems::Start)
                .build()
                .with_style(|s| s.width_percent(100.0))
        })
        .collect()
}

fn build_footer(state: &ViewGuideState, spec: &ViewGuideContent, actions: &GuideActions) -> View {
    let shortcuts_state = state.clone();
    let open_shortcuts = actions.open_shortcuts.clone();
    let shortcuts_btn = widgets::button(keybindings::tooltip_with_shortcut(
        "Shortcuts",
        &state.actions,
        keybindings::APP_KEYBOARD_DIRECTORY,
    ))
    .key("view-guide-shortcuts")
    .variant(ButtonVariant::Ghost)
    .build()
    .on_click(move || {
        shortcuts_state.close();
        open_shortcuts();
    });

    let docs_state = state.clone();
    let open_docs = actions.open_docs.clone();
    let docs_mode = spec.mode;
    let docs_btn = Tooltip::new(format!("Open {} manual in browser", spec.mode.label()))
        .key("view-guide-manual")
        .placement(OverlayAlignment::Top)
        .trigger(
            widgets::button("Manual \u{2197}")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click(move || {
                    docs_state.close();
                    open_docs(docs_mode);
                }),
        )
        .build();

    let spacer = View::new().style(Style::new().flex_grow(1.0));

    let prev_mode = WorkspaceMode::ALL
        .iter()
        .position(|&m| m == spec.mode)
        .and_then(|i| i.checked_sub(1))
        .map(|i| WorkspaceMode::ALL[i]);

    // Share one stable key across Next and Done so advancing views keeps focus
    // on the primary footer action instead of stranding it on a removed label key.
    let trailing = if let Some(next) = spec.next_mode {
        let next_state = state.clone();
        let switch_mode = actions.switch_mode.clone();
        widgets::button(format!("Next: {} \u{2192}", next.label()))
            .key("view-guide-next")
            .variant(ButtonVariant::Secondary)
            .build()
            .on_click(move || {
                next_state.advance_to(next);
                switch_mode(next);
            })
    } else {
        let done_state = state.clone();
        widgets::button("Done")
            .key("view-guide-next")
            .variant(ButtonVariant::Primary)
            .build()
            .on_click(move || done_state.close())
    };

    let mut footer_items = vec![shortcuts_btn, docs_btn, spacer];
    if let Some(prev) = prev_mode {
        let prev_state = state.clone();
        let switch_mode = actions.switch_mode.clone();
        footer_items.push(
            icon_button(
                WidgetIcons::builtin().chevron_left,
                format!("Previous: {}", prev.label()),
            )
            .tooltip(format!("Previous: {}", prev.label()))
            .size(14.0)
            .build()
            .key("view-guide-prev")
            .on_click(move || {
                prev_state.advance_to(prev);
                switch_mode(prev);
            }),
        );
    }
    footer_items.push(trailing);

    hstack(footer_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .key("view-guide-footer")
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use lumina::{TextMeasurer, ViewTree};
    use lumina_ui::OverlayRegistration;

    fn test_state() -> ViewGuideState {
        let settings = Rc::new(RefCell::new(Settings::default()));
        let rev = Signal::new(0u64);
        ViewGuideState::new(settings, rev)
    }

    fn noop_actions() -> GuideActions {
        GuideActions {
            switch_mode: Rc::new(|_| {}),
            open_shortcuts: Rc::new(|| {}),
            open_docs: Rc::new(|_| {}),
        }
    }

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

    #[test]
    fn all_five_views_have_complete_guide_content() {
        let actions = keybindings::default_registry();
        for mode in WorkspaceMode::ALL {
            let content = content_for(mode, &actions);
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
    fn popover_starts_closed_and_tracks_seen_views() {
        let state = test_state();
        assert!(!state.is_open());
        assert_eq!(state.seen_count(), 0);
        for mode in WorkspaceMode::ALL {
            assert!(state.has_unseen(mode));
        }

        // Opening for Screens marks only Screens as seen.
        state.toggle(WorkspaceMode::Screens);
        assert!(state.is_open());
        assert!(!state.has_unseen(WorkspaceMode::Screens));
        assert!(state.has_unseen(WorkspaceMode::Flow));
        assert_eq!(state.seen_count(), 1);

        // Toggling again closes while preserving seen state.
        state.toggle(WorkspaceMode::Screens);
        assert!(!state.is_open());
        assert!(!state.has_unseen(WorkspaceMode::Screens));

        // Reset restores all unread indicators.
        state.reset_seen();
        assert_eq!(state.seen_count(), 0);
        assert!(state.has_unseen(WorkspaceMode::Screens));
    }

    #[test]
    fn toolbar_trigger_registers_popover_and_clears_unread_dot_when_seen() {
        let state = test_state();
        let mode_sig = Signal::new(WorkspaceMode::Screens);
        let style = || GuideButtonStyle {
            height: 28.0,
            radius: 6.0,
            active_bg: Color::TRANSPARENT,
        };

        let unseen_view =
            build_guide_toolbar_button(&state, mode_sig.clone(), style(), noop_actions());
        let unseen_tree = ViewTree::new(unseen_view).expect("unseen toolbar button");
        assert!(
            unseen_tree.view_by_key("tb-view-guide-dot").is_some(),
            "unread dot should appear before Screens guide is opened"
        );
        let mut has_popover = false;
        unseen_tree.for_each_view(|v| {
            if v.get_key() == Some("tb-view-guide-popover")
                && matches!(
                    v.get_user_data::<OverlayRegistration>(),
                    Some(OverlayRegistration::Popover(_))
                )
            {
                has_popover = true;
            }
        });
        assert!(has_popover, "toolbar button must register a Popover");

        state.open_for(WorkspaceMode::Screens);
        state.close();

        let seen_view = build_guide_toolbar_button(&state, mode_sig, style(), noop_actions());
        let seen_tree = ViewTree::new(seen_view).expect("seen toolbar button");
        assert!(
            seen_tree.view_by_key("tb-view-guide-dot").is_none(),
            "unread dot should disappear once Screens guide has been seen"
        );
    }

    #[test]
    fn popover_layout_bounds_and_non_overlapping_sections_across_all_views_and_tabs() {
        let state = test_state();
        let actions = noop_actions();

        for mode in WorkspaceMode::ALL {
            for tab_idx in 0..TAB_LABELS.len() {
                state.set_tab(tab_idx);
                let mut tree = ViewTree::new(build_guide_popover_content(&state, mode, &actions))
                    .expect("guide popover content");
                tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
                    .expect("layout");

                let (_, root) = tree
                    .view_by_key("view-guide-popover-content")
                    .expect("popover root");
                let (_, header) = tree.view_by_key("view-guide-header").expect("header");
                let (_, summary) = tree.view_by_key("view-guide-summary").expect("summary");
                let (_, tab_bar) = tree.view_by_key("view-guide-tabs").expect("tab bar");
                let (_, body) = tree.view_by_key("view-guide-tab-body").expect("tab body");
                let (_, sep) = tree
                    .view_by_key("view-guide-footer-sep")
                    .expect("footer separator");
                let (_, footer) = tree.view_by_key("view-guide-footer").expect("footer");

                assert!(
                    (root.width - POPOVER_WIDTH).abs() < 1.0,
                    "{} tab {} width mismatch: {}",
                    mode.label(),
                    tab_idx,
                    root.width
                );
                assert!(
                    root.height > 200.0 && root.height < 460.0,
                    "{} tab {} height out of bounds: {} px",
                    mode.label(),
                    tab_idx,
                    root.height
                );
                assert!(
                    sep.height >= 1.0,
                    "{} tab {} footer separator collapsed: {:?}",
                    mode.label(),
                    tab_idx,
                    sep
                );
                assert!(
                    header.y + header.height <= summary.y + 0.5,
                    "header overlaps summary in {} tab {}",
                    mode.label(),
                    tab_idx
                );
                assert!(
                    summary.y + summary.height <= tab_bar.y + 0.5,
                    "summary overlaps tab bar in {} tab {}",
                    mode.label(),
                    tab_idx
                );
                assert!(
                    tab_bar.y + tab_bar.height <= body.y + 0.5,
                    "tab bar overlaps body in {} tab {}",
                    mode.label(),
                    tab_idx
                );
                assert!(
                    body.y + body.height <= sep.y + 0.5,
                    "body overlaps separator in {} tab {}",
                    mode.label(),
                    tab_idx
                );
                assert!(
                    sep.y + sep.height <= footer.y + 0.5,
                    "separator overlaps footer in {} tab {}",
                    mode.label(),
                    tab_idx
                );

                let (_, shortcuts_b) = tree
                    .view_by_key("view-guide-shortcuts")
                    .expect("shortcuts btn");
                let (_, manual_b) = tree.view_by_key("view-guide-manual").expect("manual btn");
                let (_, next_b) = tree.view_by_key("view-guide-next").expect("next btn");
                assert!(
                    shortcuts_b.x + shortcuts_b.width <= manual_b.x + 0.5,
                    "shortcuts overlaps manual button in {}",
                    mode.label()
                );
                assert!(
                    manual_b.x + manual_b.width <= next_b.x + 0.5,
                    "manual button overlaps next/done button in {}",
                    mode.label()
                );
                assert!(
                    next_b.x + next_b.width <= root.x + root.width + 0.5,
                    "footer overflows popover width in {}",
                    mode.label()
                );
            }
        }
    }

    #[test]
    fn switching_views_or_reopening_resets_tab_to_quick_start() {
        let state = test_state();
        state.open_for(WorkspaceMode::Screens);
        state.set_tab(2);
        assert_eq!(state.active_tab.get_untracked(), 2);

        state.advance_to(WorkspaceMode::Flow);
        assert_eq!(
            state.active_tab.get_untracked(),
            0,
            "Next-view transition should reset to Quick Start"
        );
        assert!(!state.has_unseen(WorkspaceMode::Flow));

        state.set_tab(2);
        state.close();
        state.open_for(WorkspaceMode::Theme);
        assert_eq!(
            state.active_tab.get_untracked(),
            0,
            "Reopening guide on another view should start on Quick Start"
        );
    }

    #[test]
    fn step_badges_and_zone_tags_center_their_text_children() {
        let state = test_state();
        let actions = noop_actions();

        state.set_tab(0);
        let mut steps_tree = ViewTree::new(build_guide_popover_content(
            &state,
            WorkspaceMode::Screens,
            &actions,
        ))
        .expect("steps popover");
        steps_tree
            .compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        for i in 1..=3 {
            let (_, badge) = steps_tree
                .view_by_key(&format!("view-guide-step-badge-{i}"))
                .expect("step badge");
            let (_, digit) = steps_tree
                .view_by_key(&format!("view-guide-step-digit-{i}"))
                .expect("step digit");
            assert!(
                (badge.width - 18.0).abs() < 0.5 && (badge.height - 18.0).abs() < 0.5,
                "step badge {i} should be a 18x18 circle, got {}x{}",
                badge.width,
                badge.height
            );
            let badge_cx = badge.x + badge.width * 0.5;
            let digit_cx = digit.x + digit.width * 0.5;
            let badge_cy = badge.y + badge.height * 0.5;
            let digit_cy = digit.y + digit.height * 0.5;
            assert!(
                (badge_cx - digit_cx).abs() <= 1.0 && (badge_cy - digit_cy).abs() <= 1.0,
                "step digit {i} not centered in badge: badge=({badge_cx},{badge_cy}), digit=({digit_cx},{digit_cy})"
            );
        }

        state.set_tab(1);
        let mut zones_tree = ViewTree::new(build_guide_popover_content(
            &state,
            WorkspaceMode::Screens,
            &actions,
        ))
        .expect("zones popover");
        zones_tree
            .compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        for i in 0..3 {
            let (_, tag) = zones_tree
                .view_by_key(&format!("view-guide-zone-tag-{i}"))
                .expect("zone tag");
            let (_, lbl) = zones_tree
                .view_by_key(&format!("view-guide-zone-label-{i}"))
                .expect("zone label");
            let tag_cx = tag.x + tag.width * 0.5;
            let lbl_cx = lbl.x + lbl.width * 0.5;
            assert!(
                (tag_cx - lbl_cx).abs() <= 1.0,
                "zone label {i} not horizontally centered in tag: tag_cx={tag_cx}, lbl_cx={lbl_cx}"
            );
        }
    }

    #[test]
    fn guide_popover_traps_focus_and_preserves_next_focus_across_all_views() {
        use lumina::{InteractionContext, Key, KeyEvent, Modifiers, OverlayFocus};
        use lumina_ui::StandardResolver;

        let state = test_state();
        let mode_sig = Signal::new(WorkspaceMode::Screens);
        let actions = GuideActions {
            switch_mode: {
                let mode_sig = mode_sig.clone();
                Rc::new(move |next| mode_sig.set(next))
            },
            open_shortcuts: Rc::new(|| {}),
            open_docs: Rc::new(|_| {}),
        };
        let btn_style = || GuideButtonStyle {
            height: 28.0,
            radius: 6.0,
            active_bg: Color::TRANSPARENT,
        };
        let build_root = || {
            lumina_ui::reset_build_ids();
            let mut row_children: Vec<View> = WorkspaceMode::ALL
                .iter()
                .map(|m| {
                    View::new()
                        .key(format!("tb-mode-{}", m.label().to_lowercase()))
                        .style(Style::new().width(64.0).height(28.0))
                        .role(Role::Button)
                        .label(m.label())
                        .on_click(|| {})
                })
                .collect();
            row_children.push(build_guide_toolbar_button(
                &state,
                mode_sig.clone(),
                btn_style(),
                actions.clone(),
            ));
            row_children.push(
                View::new()
                    .key("tb-preview")
                    .style(Style::new().width(80.0).height(28.0))
                    .role(Role::Button)
                    .label("Preview")
                    .on_click(|| {}),
            );
            View::new()
                .style(Style::new().width(1280.0).height(900.0).row())
                .children(row_children)
        };

        state.open_for(WorkspaceMode::Screens);
        let mut tree = ViewTree::new(build_root()).expect("toolbar root");
        tree.set_overlay_resolver(Some(Box::new(StandardResolver::new())));
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        let layer = tree
            .overlay("tb-view-guide-popover")
            .expect("guide popover overlay");
        assert_eq!(
            layer.focus,
            OverlayFocus::Trapped,
            "multi-control guide popover must trap keyboard focus"
        );

        let mut ctx = InteractionContext::new();
        let tab = |tree: &mut ViewTree, ctx: &mut InteractionContext, shift: bool| -> String {
            let mods = if shift {
                Modifiers::shift()
            } else {
                Modifiers::default()
            };
            assert!(tree.handle_key_event(ctx, KeyEvent::down(Key::Tab, mods)));
            ctx.focused().expect("Tab focuses a control").to_owned()
        };

        // Tabbing cycles exclusively through the popover's controls and never
        // leaks to the five preceding mode buttons or the trailing preview button.
        let stop0 = tab(&mut tree, &mut ctx, false);
        let stop1 = tab(&mut tree, &mut ctx, false);
        let stop2 = tab(&mut tree, &mut ctx, false);
        let stop3 = tab(&mut tree, &mut ctx, false);
        let stop4 = tab(&mut tree, &mut ctx, false);
        let wrap = tab(&mut tree, &mut ctx, false);
        assert_eq!(stop0, "view-guide-close");
        assert!(stop1.contains("tabs"), "expected active tab, got {stop1}");
        assert_eq!(stop2, "view-guide-shortcuts");
        assert_eq!(stop3, "view-guide-manual");
        assert_eq!(stop4, "view-guide-next");
        assert_eq!(wrap, "view-guide-close");

        // Move back onto Next and tour every remaining view via Enter.
        assert_eq!(tab(&mut tree, &mut ctx, true), "view-guide-next");

        for expected_next in [
            WorkspaceMode::Flow,
            WorkspaceMode::Theme,
            WorkspaceMode::Materials,
            WorkspaceMode::Distribute,
        ] {
            assert!(
                tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Enter, Modifiers::default())),
                "Enter must activate Next toward {}",
                expected_next.label()
            );
            assert_eq!(mode_sig.get_untracked(), expected_next);

            tree.set_root(build_root()).expect("rebuild root");
            tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
                .expect("relayout");

            assert_eq!(
                ctx.focused(),
                Some("view-guide-next"),
                "focus must remain on the trailing action after advancing to {}",
                expected_next.label()
            );
            assert!(ctx.is_focus_visible());
            let overlay = tree
                .overlay("tb-view-guide-popover")
                .expect("guide stays open");
            assert!(
                overlay.tree.find_view_by_key("view-guide-next").is_some(),
                "trailing button key must exist in {}",
                expected_next.label()
            );

            // One Tab wraps straight to Close inside the popover; Shift+Tab
            // returns directly to Next/Done.
            assert_eq!(tab(&mut tree, &mut ctx, false), "view-guide-close");
            assert_eq!(tab(&mut tree, &mut ctx, true), "view-guide-next");
        }

        // On Distribute the same key now backs Done and Enter closes the guide.
        assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Enter, Modifiers::default())));
        assert!(!state.is_open(), "Done should close the guide popover");
    }

    #[test]
    fn clicking_next_with_pointer_keeps_subsequent_tab_inside_guide_popover() {
        use lumina::{
            InteractionContext, Key, KeyEvent, Modifiers, PointerEvent, PointerEventKind,
        };
        use lumina_ui::StandardResolver;

        let state = test_state();
        let mode_sig = Signal::new(WorkspaceMode::Screens);
        let actions = GuideActions {
            switch_mode: {
                let mode_sig = mode_sig.clone();
                Rc::new(move |next| mode_sig.set(next))
            },
            open_shortcuts: Rc::new(|| {}),
            open_docs: Rc::new(|_| {}),
        };
        let build_root = || {
            lumina_ui::reset_build_ids();
            let mut row_children: Vec<View> = WorkspaceMode::ALL
                .iter()
                .map(|m| {
                    View::new()
                        .key(format!("tb-mode-{}", m.label().to_lowercase()))
                        .style(Style::new().width(64.0).height(28.0))
                        .role(Role::Button)
                        .label(m.label())
                        .on_click(|| {})
                })
                .collect();
            row_children.push(build_guide_toolbar_button(
                &state,
                mode_sig.clone(),
                GuideButtonStyle {
                    height: 28.0,
                    radius: 6.0,
                    active_bg: Color::TRANSPARENT,
                },
                actions.clone(),
            ));
            View::new()
                .style(Style::new().width(1280.0).height(900.0).row())
                .children(row_children)
        };

        state.open_for(WorkspaceMode::Screens);
        let mut tree = ViewTree::new(build_root()).expect("toolbar root");
        tree.set_overlay_resolver(Some(Box::new(StandardResolver::new())));
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        let layer = tree
            .overlay("tb-view-guide-popover")
            .expect("guide popover overlay");
        let (_, local) = layer
            .tree
            .view_by_key("view-guide-next")
            .expect("Next button bounds");
        let (ox, oy) = layer
            .tree
            .transform()
            .map(|t| t.offset)
            .unwrap_or((0.0, 0.0));
        let (cx, cy) = (
            ox + local.x + local.width * 0.5,
            oy + local.y + local.height * 0.5,
        );

        let mut ctx = InteractionContext::new();
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(cx, cy), PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(cx, cy), PointerEventKind::Up);
        assert_eq!(mode_sig.get_untracked(), WorkspaceMode::Flow);
        assert_eq!(ctx.focused(), Some("view-guide-next"));

        // Rebuild for Flow mode, then press Tab once: focus must land visibly
        // inside the popover immediately instead of resetting to toolbar stop 0.
        tree.set_root(build_root()).expect("rebuild root");
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("relayout");

        assert!(tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Tab, Modifiers::default())));
        assert_eq!(ctx.focused(), Some("view-guide-close"));
        assert!(ctx.is_focus_visible());
    }

    #[test]
    fn manual_button_closes_popover_and_opens_active_mode_docs() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind};

        let state = test_state();
        state.open_for(WorkspaceMode::Materials);
        let opened = Rc::new(RefCell::new(None::<WorkspaceMode>));
        let actions = GuideActions {
            switch_mode: Rc::new(|_| {}),
            open_shortcuts: Rc::new(|| {}),
            open_docs: {
                let opened = opened.clone();
                Rc::new(move |m| *opened.borrow_mut() = Some(m))
            },
        };

        let mut tree = ViewTree::new(build_guide_popover_content(
            &state,
            WorkspaceMode::Materials,
            &actions,
        ))
        .expect("guide popover");
        tree.compute_layout_with_text(1280.0, 900.0, &mut CharMeasurer)
            .expect("layout");

        let (_, btn) = tree
            .view_by_key("view-guide-manual")
            .expect("manual button");
        let (cx, cy) = (btn.x + btn.width * 0.5, btn.y + btn.height * 0.5);

        let mut ctx = InteractionContext::new();
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(cx, cy), PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(cx, cy), PointerEventKind::Up);

        assert!(!state.is_open(), "clicking Manual should close the popover");
        assert_eq!(*opened.borrow(), Some(WorkspaceMode::Materials));
    }
}
