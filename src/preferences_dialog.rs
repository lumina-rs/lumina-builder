//! Preferences dialog — modal UI for editing user settings.
//!
//! A two-column dialog with category sidebar (Appearance, Projects, Editor)
//! and per-category property panels. Opened via Cmd+, or Edit > Preferences.
//!
//! Save model: changes are applied to signals immediately (live preview) —
//! appearance changes restyle the running UI via [`LiveAppearance`].
//! "Save" persists to disk and closes. "Cancel" reverts all signals to
//! the snapshot taken when the dialog was opened.

use lumina::{
    AlignItems, CursorStyle, EventResult, FontWeight, Key, KeyEvent, Overflow, Role, Signal, Style,
    StyleOverride, View,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::widgets::{self, NumberInputState, TextFieldState};
use lumina_ui::{Modal, Radius, ScrollState, scroll_view};

use crate::preferences::{CanvasBackground, LiveAppearance, SchemePreference, Settings};
use crate::theme::SizePreset;

// =============================================================================
// Preferences State
// =============================================================================

/// Persistent state for the preferences dialog, surviving across open/close.
#[derive(Clone)]
pub struct PreferencesState {
    /// Whether the dialog is visible.
    pub visible: Signal<bool>,

    /// Active category index (0=Appearance, 1=Projects, 2=Editor).
    category: Signal<usize>,

    // ── Appearance signals ───────────────────────────────────────────────
    scheme_idx: Signal<Option<usize>>,
    scheme_open: Signal<bool>,
    size_idx: Signal<Option<usize>>,
    size_open: Signal<bool>,
    canvas_bg_idx: Signal<Option<usize>>,
    canvas_bg_open: Signal<bool>,
    canvas_bg_custom: TextFieldState,
    accent_color: TextFieldState,
    accent_enabled: Signal<bool>,

    // ── Project signals ─────────────────────────────────────────────────
    save_dir: TextFieldState,

    // ── Editor signals ──────────────────────────────────────────────────
    grid_visible: Signal<bool>,
    grid_spacing: NumberInputState,
    snap_to_grid: Signal<bool>,
    rulers_visible: Signal<bool>,
    default_zoom: NumberInputState,
    pan_inertia: Signal<bool>,

    /// Scroll state for the content panel.
    pub scroll: Signal<ScrollState>,

    /// Snapshot of settings when the dialog was last opened, for cancel/revert.
    pub open_snapshot: Signal<Option<Settings>>,

    /// Live appearance signals — written on every appearance edit so the
    /// theme applies immediately, and on cancel/reset so it reverts.
    live: LiveAppearance,
}

impl PreferencesState {
    /// Create preferences state from the current settings on disk.
    pub fn new(settings: &Settings, live: LiveAppearance) -> Self {
        Self {
            visible: Signal::new(false),
            category: Signal::new(0),
            scheme_idx: Signal::new(Some(settings.appearance.scheme.to_index())),
            scheme_open: Signal::new(false),
            size_idx: Signal::new(Some(settings.appearance.size_preset.to_index())),
            size_open: Signal::new(false),
            canvas_bg_idx: Signal::new(Some(settings.appearance.canvas_background.index())),
            canvas_bg_open: Signal::new(false),
            canvas_bg_custom: TextFieldState::new(match &settings.appearance.canvas_background {
                CanvasBackground::Custom(hex) => hex.as_str(),
                _ => "",
            }),
            accent_color: TextFieldState::new(
                settings.appearance.accent_color.as_deref().unwrap_or(""),
            ),
            accent_enabled: Signal::new(settings.appearance.accent_color.is_some()),
            save_dir: TextFieldState::new(&settings.project.default_save_dir),
            grid_visible: Signal::new(settings.editor.grid_visible),
            grid_spacing: NumberInputState::new(settings.editor.grid_spacing),
            snap_to_grid: Signal::new(settings.editor.snap_to_grid),
            rulers_visible: Signal::new(settings.editor.rulers_visible),
            default_zoom: NumberInputState::new(settings.editor.default_zoom * 100.0),
            pan_inertia: Signal::new(settings.editor.pan_inertia),
            scroll: Signal::new(ScrollState::new()),
            open_snapshot: Signal::new(None),
            live,
        }
    }

    /// Snapshot current signal values into a `Settings` struct.
    ///
    /// Used for the cancel/revert snapshot — only the dialog-managed fields
    /// need to round-trip back into the dialog's signals via [`apply_settings`].
    /// Fields the dialog doesn't manage (e.g., `recent_projects`) are reset
    /// to their defaults here, so callers writing to disk should use
    /// [`apply_to`](Self::apply_to) instead to preserve those.
    ///
    /// [`apply_settings`]: Self::apply_settings
    pub fn to_settings(&self) -> Settings {
        let mut s = Settings::default();
        self.apply_to(&mut s);
        s
    }

    /// Mutates `target` in place with the dialog-managed fields, leaving
    /// any other fields (e.g., `recent_projects`) untouched.
    ///
    /// This is the version to use when persisting changes — callers should
    /// load the latest settings from disk, call `apply_to`, then save, so
    /// state owned by other subsystems isn't clobbered.
    pub fn apply_to(&self, target: &mut Settings) {
        use crate::preferences::*;

        let scheme = SchemePreference::from_index(self.scheme_idx.get_untracked().unwrap_or(0));
        let size_preset = SizePreset::from_index(self.size_idx.get_untracked().unwrap_or(0));
        let canvas_background = match self.canvas_bg_idx.get_untracked().unwrap_or(0) {
            1 => CanvasBackground::SystemWindow,
            2 => CanvasBackground::Custom(self.canvas_bg_custom.get_untracked()),
            _ => CanvasBackground::ThemeDefault,
        };
        let accent_color = if self.accent_enabled.get_untracked() {
            let hex = self.accent_color.get_untracked();
            if hex.is_empty() { None } else { Some(hex) }
        } else {
            None
        };

        target.appearance.scheme = scheme;
        target.appearance.size_preset = size_preset;
        target.appearance.accent_color = accent_color;
        target.appearance.canvas_background = canvas_background;

        target.project.default_save_dir = self.save_dir.get_untracked();

        target.editor.grid_visible = self.grid_visible.get_untracked();
        target.editor.grid_spacing = self.grid_spacing.get_untracked();
        target.editor.snap_to_grid = self.snap_to_grid.get_untracked();
        target.editor.rulers_visible = self.rulers_visible.get_untracked();
        target.editor.default_zoom = self.default_zoom.get_untracked() / 100.0;
        target.editor.pan_inertia = self.pan_inertia.get_untracked();
    }

    /// Take a snapshot of current state (call when dialog opens).
    pub fn snapshot(&self) {
        self.open_snapshot.set(Some(self.to_settings()));
    }

    /// Build the modal (headless — no trigger). Wire the signal externally.
    pub fn build(&self) -> View {
        let state = self.clone();
        Modal::new(&self.visible)
            .key("preferences-modal")
            .content(move || {
                // On first build after becoming visible: re-seed the editing
                // buffer from disk (theme shortcuts persist changes while the
                // dialog is closed, so it may be stale), then snapshot for
                // cancel/revert.
                if state.open_snapshot.get().is_none() {
                    state.apply_settings(&Settings::load());
                    state.snapshot();
                }
                state.build_dialog()
            })
            .build()
    }

    fn build_dialog(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let density = theme.density().scale;

        let body = theme.text_style(TextTier::Body);

        // ── Category sidebar ────────────────────────────────────────────
        let categories = ["Appearance", "Projects", "Editor"];
        let cat_count = categories.len();
        let sidebar_items: Vec<View> = categories
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let is_active = self.category.get() == i;
                let text_color = if is_active { tc.primary } else { tc.text };
                let bg = if is_active {
                    tc.primary.with_alpha(0.1)
                } else {
                    lumina::Color::TRANSPARENT
                };
                let hover_bg = tc.primary.with_alpha(if is_active { 0.14 } else { 0.06 });
                label(*name)
                    .typography(body)
                    .color(text_color)
                    .build()
                    .with_style(move |s| {
                        s.padding_vh(Space::Px(6.0), Space::Px(8.0))
                            .width_percent(100.0)
                            .background(bg)
                            .corner_radius(Radius::Px(4.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(hover_bg))
                    .role(Role::Tab)
                    .label(*name)
                    .on_click({
                        let cat = self.category.clone();
                        move || cat.set(i)
                    })
            })
            .collect();

        let sidebar = vstack(sidebar_items)
            .gap(Space::Xs)
            .build()
            .with_style(|s| {
                s.padding(Space::Px(12.0))
                    .width(160.0)
                    .min_width(160.0)
                    .flex_shrink(0.0)
            })
            .role(Role::Navigation)
            .label("Settings categories")
            .on_key_down({
                let cat = self.category.clone();
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    let current = cat.get();
                    match key {
                        Key::Down | Key::Right => {
                            if current + 1 < cat_count {
                                cat.set(current + 1);
                            }
                            EventResult::Consume
                        }
                        Key::Up | Key::Left => {
                            if current > 0 {
                                cat.set(current - 1);
                            }
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            });

        // ── Content area ────────────────────────────────────────────────
        let content = match self.category.get() {
            0 => self.build_appearance(&*theme),
            1 => self.build_projects(&*theme),
            2 => self.build_editor(&*theme),
            _ => View::new(),
        };

        let content_inner = vstack(vec![content])
            .build()
            .with_style(|s| s.padding(Space::Px(16.0)).width_percent(100.0));

        let content_scroll = scroll_view(content_inner)
            .fill()
            .scroll(&self.scroll)
            .key_prefix("prefs-content")
            .build();

        let content_panel = View::new()
            .style(
                Style::new()
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .column()
                    .overflow(Overflow::Hidden),
            )
            .child(content_scroll)
            .role(Role::TabPanel)
            .label(categories[self.category.get().min(categories.len() - 1)]);

        // ── Divider ─────────────────────────────────────────────────────
        let divider = View::new().style(
            Style::new()
                .width(1.0)
                .height_percent(100.0)
                .background(tc.border),
        );

        // ── Body: sidebar | divider | content ───────────────────────────
        // Stretch, not hstack's default centering: the panes must take the
        // row's full height for the content pane's fill scroller to have a
        // bounded height at all.
        let body_row = hstack(vec![sidebar, divider, content_panel])
            .gap(Space::Px(0.0))
            .align(AlignItems::Stretch)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0).width_percent(100.0));

        // ── Title + buttons ─────────────────────────────────────────────
        let title = label("Preferences")
            .typography(theme.text_style(TextTier::Subtitle))
            .color(tc.text)
            .build();

        let cancel_btn = widgets::button("Cancel")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_click({
                let state = self.clone();
                move || {
                    // Revert to snapshot
                    if let Some(snapshot) = state.open_snapshot.get() {
                        state.apply_settings(&snapshot);
                    }
                    state.open_snapshot.set(None);
                    state.visible.set(false);
                }
            });

        let save_btn = widgets::button("Save")
            .variant(widgets::ButtonVariant::Primary)
            .build()
            .on_click({
                let state = self.clone();
                move || {
                    // Load fresh from disk so fields the dialog doesn't
                    // manage (recent_projects, etc.) aren't clobbered by
                    // anything written since the dialog was opened.
                    let mut settings = Settings::load();
                    state.apply_to(&mut settings);
                    if let Err(e) = settings.save() {
                        eprintln!("Failed to save preferences: {e}");
                    }
                    state.open_snapshot.set(None);
                    state.visible.set(false);
                }
            });

        let header = hstack(vec![
            title,
            View::new().with_style(|s| s.flex_grow(1.0)),
            cancel_btn,
            save_btn,
        ])
        .gap(Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).padding(Space::Px(16.0)));

        // ── Footer: reset all ───────────────────────────────────────────
        let reset_btn = widgets::button("Reset All to Defaults")
            .variant(widgets::ButtonVariant::Ghost)
            .build()
            .on_click({
                let state = self.clone();
                move || {
                    let defaults = Settings::default();
                    state.apply_settings(&defaults);
                }
            });

        let footer = hstack(vec![
            reset_btn,
            View::new().with_style(|s| s.flex_grow(1.0)),
        ])
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(8.0), Space::Px(16.0))
        });

        // ── Separator lines ─────────────────────────────────────────────
        let sep = || {
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height(1.0)
                    .background(tc.border),
            )
        };

        // ── Dialog container ────────────────────────────────────────────
        let dialog_w = (600.0 * density).round();
        let dialog_h = (480.0 * density).round();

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
            .children(vec![header, sep(), body_row, sep(), footer])
            .role(Role::Dialog)
            .label("Preferences")
    }

    // ── Category panels ──────────────────────────────────────────────────

    fn build_appearance(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let small = theme.text_style(TextTier::Caption);

        let mut items = Vec::new();

        // Color Scheme
        let scheme_labels = ["System", "Light", "Dark", "True Black", "High Contrast"];
        items.push(pref_row(
            "Color Scheme",
            widgets::select(&scheme_labels, &self.scheme_idx, &self.scheme_open)
                .on_change({
                    let live = self.live.clone();
                    move |idx, _| live.set_scheme(&SchemePreference::from_index(idx))
                })
                .build(),
            tc.text_secondary,
            small,
        ));

        // Size Preset
        let size_labels = ["Compact", "Default", "Large", "Extra Large"];
        items.push(pref_row(
            "UI Size",
            widgets::select(&size_labels, &self.size_idx, &self.size_open)
                .on_change({
                    let live = self.live.clone();
                    move |idx, _| live.set_size(SizePreset::from_index(idx))
                })
                .build(),
            tc.text_secondary,
            small,
        ));

        // Accent Color
        items.push(widgets::toggle(&self.accent_enabled, "Custom accent color").build());
        if self.accent_enabled.get() {
            items.push(pref_row(
                "Accent Hex",
                widgets::text_input(&self.accent_color)
                    .key("prefs-accent-hex")
                    .placeholder("#E2BA5A")
                    .build(),
                tc.text_secondary,
                small,
            ));
        }

        // Canvas Background
        let bg_labels = ["Theme Default", "System Window", "Custom"];
        items.push(pref_row(
            "Canvas Background",
            widgets::select(&bg_labels, &self.canvas_bg_idx, &self.canvas_bg_open).build(),
            tc.text_secondary,
            small,
        ));
        if self.canvas_bg_idx.get() == Some(2) {
            items.push(pref_row(
                "Background Hex",
                widgets::text_input(&self.canvas_bg_custom)
                    .key("prefs-canvas-bg-hex")
                    .placeholder("#FFFFFF")
                    .build(),
                tc.text_secondary,
                small,
            ));
        }

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_projects(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);

        let items = vec![
            section_heading("Default Save Directory", tc.text, body),
            widgets::text_input(&self.save_dir)
                .key("prefs-save-dir")
                .placeholder("Documents/Lumina Projects")
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ];

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_editor(&self, theme: &dyn lumina_ui::theme::Theme) -> View {
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        // Grid
        let mut items = vec![
            section_heading("Grid", tc.text, body),
            widgets::toggle(&self.grid_visible, "Show grid").build(),
        ];
        items.push(pref_row(
            "Spacing (px)",
            widgets::number_input(&self.grid_spacing)
                .key("prefs-grid-spacing")
                .range(1.0, 64.0)
                .step(1.0)
                .precision(0)
                .build(),
            tc.text_secondary,
            small,
        ));
        items.push(widgets::toggle(&self.snap_to_grid, "Snap to grid").build());

        // Rulers
        items.push(section_heading("Rulers", tc.text, body));
        items.push(widgets::toggle(&self.rulers_visible, "Show rulers").build());

        // Zoom
        items.push(section_heading("Zoom", tc.text, body));
        items.push(pref_row(
            "Default zoom (%)",
            widgets::number_input(&self.default_zoom)
                .key("prefs-default-zoom")
                .range(25.0, 400.0)
                .step(25.0)
                .precision(0)
                .build(),
            tc.text_secondary,
            small,
        ));

        // Pan
        items.push(section_heading("Pan", tc.text, body));
        items.push(widgets::toggle(&self.pan_inertia, "Pan inertia (momentum)").build());

        vstack(items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    /// Apply a `Settings` snapshot back to all signals (used by Reset All,
    /// Cancel, and open-time re-seeding). Also live-applies the appearance so
    /// the visible theme matches the snapshot.
    pub fn apply_settings(&self, s: &Settings) {
        self.scheme_idx.set(Some(s.appearance.scheme.to_index()));
        self.size_idx.set(Some(s.appearance.size_preset.to_index()));
        self.live.set_scheme(&s.appearance.scheme);
        self.live.set_size(s.appearance.size_preset);

        self.canvas_bg_idx
            .set(Some(s.appearance.canvas_background.index()));
        if let CanvasBackground::Custom(hex) = &s.appearance.canvas_background {
            self.canvas_bg_custom.set(hex);
        } else {
            self.canvas_bg_custom.set("");
        }

        match &s.appearance.accent_color {
            Some(hex) => {
                self.accent_enabled.set(true);
                self.accent_color.set(hex);
            }
            None => {
                self.accent_enabled.set(false);
                self.accent_color.set("");
            }
        }

        self.save_dir.set(&s.project.default_save_dir);

        self.grid_visible.set(s.editor.grid_visible);
        self.grid_spacing.set(s.editor.grid_spacing);
        self.snap_to_grid.set(s.editor.snap_to_grid);
        self.rulers_visible.set(s.editor.rulers_visible);
        self.default_zoom.set(s.editor.default_zoom * 100.0);
        self.pan_inertia.set(s.editor.pan_inertia);
    }
}

// =============================================================================
// Helpers
// =============================================================================

fn section_heading(text: &str, color: lumina::Color, style: TextMetrics) -> View {
    label(text)
        .typography(style)
        .color(color)
        .weight(FontWeight::Bold)
        .build()
        .with_style(|s| s.padding_top(Space::Px(4.0)))
}

fn pref_row(
    lbl: &str,
    control: View,
    label_color: lumina::Color,
    label_style: TextMetrics,
) -> View {
    hstack(vec![
        label(lbl)
            .typography(label_style)
            .color(label_color)
            .build()
            .with_style(|s| s.min_width(120.0).flex_shrink(0.0)),
        control.with_style(|s| s.flex_grow(1.0)),
    ])
    .gap(Space::Md)
    .build()
    .with_style(|s| s.width_percent(100.0).align(lumina::AlignItems::Center))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{LiveAppearance, Settings};
    use lumina::ViewTree;

    struct FlatMeasurer;
    impl lumina::TextMeasurer for FlatMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _: Option<f32>,
            _: Option<u16>,
            _: Option<&str>,
        ) -> (f32, f32) {
            (text.len() as f32 * font_size * 0.6, line_height)
        }
    }

    /// Hover over a dropdown trigger inside the open modal must reach it: the
    /// overlay tree shares the app's interaction context, and the renderer's
    /// spring for the trigger must then move toward the hover style.
    #[test]
    fn dropdowns_inside_the_modal_take_hover() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, Style, Transition};
        use lumina_ui::StandardResolver;

        lumina_ui::reset_build_ids();
        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        state.visible.set(true);
        let root = View::new()
            .style(Style::new().width(1400.0).height(900.0))
            .child(state.build());
        let mut tree = ViewTree::new(root).expect("root");
        tree.set_overlay_resolver(Some(Box::new(StandardResolver::new())));
        tree.compute_layout_with_text(1400.0, 900.0, &mut FlatMeasurer)
            .expect("layout");

        let layer = tree.overlays().next().expect("the modal layer");
        let mut triggers = Vec::new();
        layer.tree.for_each_view(|v| {
            if let Some(k) = v.get_key()
                && k.contains("dropdown")
            {
                triggers.push(k.to_owned());
            }
        });
        let key = triggers
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("no dropdown trigger"));
        let (_, local) = layer.tree.view_by_key(&key).expect("trigger bounds");
        let (ox, oy) = layer
            .tree
            .transform()
            .map(|t| t.offset)
            .unwrap_or((0.0, 0.0));
        let (x, y) = (
            ox + local.x + local.width / 2.0,
            oy + local.y + local.height / 2.0,
        );

        let mut ctx = InteractionContext::new();
        ctx.init_animations_from_tree(&layer.tree, Transition::SMOOTH);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Move);
        assert_eq!(ctx.hovered(), Some(key.as_str()), "triggers: {triggers:?}");

        ctx.update_animations(0.1);
        let anim = ctx.get_animation(&key).expect("the trigger has springs");
        assert!(anim.hover.position() > 0.0, "hover spring did not move");
    }

    /// The content pane is a filled scroller inside the body row; the row
    /// must stretch it to full height or the pane lays out to nothing.
    #[test]
    fn content_pane_fills_the_dialog_body() {
        let settings = Settings::default();
        let state = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let mut tree = ViewTree::new(state.build_dialog()).expect("dialog view");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        let (_, pane) = tree
            .view_by_key("prefs-content-scroll-viewport")
            .expect("content pane in the tree");
        assert!(
            pane.height > 250.0,
            "content pane collapsed to {} px",
            pane.height
        );
    }
}
