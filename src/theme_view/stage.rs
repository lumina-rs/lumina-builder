//! Center stage of the Theme Editor: Specimen stress-test, Current Screen, Split Diff, and Source Drawer.

use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, Event, EventResult, FilterResult, FontWeight, Overflow,
    PointerEvent, Position, Radius, Role, Shadow, Space, Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    self, BadgeVariant, ButtonVariant, ControlSize, IconSource, ScrollController, ScrollbarGutter,
    badge, checkbox, chip, icon, panel, progress_bar, scroll_view, select, slider, split_view,
    tabs, text_input, toggle,
};
use lumina_ui::{ThemeColorRole, ThemeConfig, ThemePolarity, best_ink};

use crate::description::{Project, ThemeFileFormat};
use crate::icons::SIDEBAR_RIGHT_ICON;
use crate::theme_editor::{DiffTarget, ThemeDocument, ThemePole, WidgetSection};

use super::helpers::{concentric_item_radius, specimen_section};
use super::{SplitDiffLayout, ThemeStageMode, ThemeViewState};

impl ThemeViewState {
    // ── Center Stage: Specimen, Current Screen, & Live Source Drawer ────────

    pub(super) fn build_center_stage(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        companion_cfg: Option<&ThemeConfig>,
        active_pole: ThemePole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);

        let active_stage = self.stage_mode.get();
        let show_source = self.show_source_drawer.get();
        let source_maximized = show_source && self.source_drawer_maximized.get();
        let preview_chrome_on = self.preview_on_builder.get();
        let show_left = self.show_left_pane.get();
        let show_right = self.show_right_pane.get();
        let icons = lumina_ui::WidgetIcons::builtin();

        let pane_toggle_btn = |key: &'static str,
                               icon_src: IconSource,
                               open: bool,
                               a11y_label: &str,
                               on_toggle: Rc<dyn Fn()>|
         -> View {
            View::new()
                .key(key)
                .style(
                    Style::new()
                        .size(28.0, 28.0)
                        .center()
                        .corner_radius(Radius::Sm)
                        .background(if open {
                            tc.selection
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(1.0, if open { tc.border } else { Color::TRANSPARENT })
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if open {
                    tc.selection
                } else {
                    tc.hover_overlay
                }))
                .child(
                    icon(icon_src)
                        .size(14.0)
                        .color(if open { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .role(Role::Button)
                .label(a11y_label)
                .on_click(move || on_toggle())
        };

        let left_pane_toggle = {
            let st = self.clone();
            pane_toggle_btn(
                "theme-toggle-left-pane",
                icons.sidebar,
                show_left,
                if show_left {
                    "Hide theme catalog sidebar"
                } else {
                    "Show theme catalog sidebar"
                },
                Rc::new(move || st.toggle_left_pane()),
            )
        };

        let right_pane_toggle = {
            let st = self.clone();
            pane_toggle_btn(
                "theme-toggle-right-pane",
                SIDEBAR_RIGHT_ICON,
                show_right,
                if show_right {
                    "Hide theme inspector sidebar"
                } else {
                    "Show theme inspector sidebar"
                },
                Rc::new(move || st.toggle_right_pane()),
            )
        };

        let stage_pill = |title: &str, mode: ThemeStageMode| -> View {
            let on = active_stage == mode;
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                        .corner_radius(Radius::Sm)
                        .background(if on { tc.selection } else { Color::TRANSPARENT })
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if on {
                    tc.selection
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(title)
                        .typography(caption)
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("{title} preview"))
                .on_click(move || st.set_stage_mode(mode))
        };

        let chrome_preview_toggle = {
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Md, Space::Px(0.0), Space::Md)
                        .corner_radius(Radius::Sm)
                        .background(if preview_chrome_on {
                            tc.primary
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(
                            1.0,
                            if preview_chrome_on {
                                tc.primary
                            } else {
                                tc.border
                            },
                        )
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label("Preview on Builder")
                        .typography(caption)
                        .weight(if preview_chrome_on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if preview_chrome_on {
                            best_ink(tc.primary)
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label("Preview theme on builder chrome")
                .on_click(move || st.toggle_chrome_preview())
        };

        let source_toggle = {
            let sig = self.show_source_drawer.clone();
            let max_sig = self.source_drawer_maximized.clone();
            let fmt_tag = match doc.format {
                ThemeFileFormat::Toml => "</> TOML",
                ThemeFileFormat::Json => "</> JSON",
            };
            View::new()
                .style(
                    Style::new()
                        .height(28.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                        .corner_radius(Radius::Sm)
                        .background(if show_source {
                            tc.selection
                        } else {
                            Color::TRANSPARENT
                        })
                        .border(1.0, tc.border)
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .child(
                    label(fmt_tag)
                        .typography(caption)
                        .color(if show_source {
                            tc.text
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label("Toggle live theme source")
                .on_click(move || {
                    let next = !sig.get_untracked();
                    sig.set(next);
                    if !next {
                        max_sig.set(false);
                    }
                })
        };

        let bar_items = vec![
            left_pane_toggle,
            stage_pill("Specimen", ThemeStageMode::Specimen),
            stage_pill("Current Screen", ThemeStageMode::CurrentScreen),
            stage_pill("Split Diff", ThemeStageMode::SplitDiff),
            spacer().into(),
            chrome_preview_toggle,
            source_toggle,
            right_pane_toggle,
        ];

        let top_bar = hstack(bar_items)
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(10.0), Space::Md, Space::Px(10.0))
            .build()
            .key("theme-stage-top-bar")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let preview_theme = resolved.to_theme();
        let stage_body = match active_stage {
            ThemeStageMode::Specimen => {
                self.build_specimen_view(&preview_theme, &self.stage_scroll, true)
            }
            ThemeStageMode::CurrentScreen => {
                let idx = self.active_screen.get();
                let active_scheme =
                    if ThemePolarity::from_background(resolved.colors.background).is_dark() {
                        lumina::ColorScheme::Dark
                    } else {
                        lumina::ColorScheme::Light
                    };
                let backdrop = crate::canvas::render_screen_with_theme(
                    project,
                    idx,
                    &preview_theme,
                    active_scheme,
                );
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_height(0.0)
                            .padding(Space::Lg)
                            .background(tc.background)
                            .overflow(Overflow::Hidden),
                    )
                    .child(
                        View::new()
                            .style(
                                Style::new()
                                    .width_percent(100.0)
                                    .height_percent(100.0)
                                    .corner_radius(Radius::Lg)
                                    .border(1.0, tc.border)
                                    .overflow(Overflow::Hidden),
                            )
                            .child(backdrop),
                    )
            }
            ThemeStageMode::SplitDiff => {
                self.build_split_diff_stage(doc, resolved, companion_cfg, active_pole)
            }
        };

        let mut stage_children = vec![top_bar, divider().build()];

        if preview_chrome_on {
            let st_apply = self.clone();
            let st_revert = self.clone();
            let banner = hstack([
                label(
                    "Previewing on Builder Chrome (temporary \u{2014} reverts on workspace switch)",
                )
                .typography(caption)
                .color(tc.text)
                .truncate()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                widgets::button("Apply to Builder")
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || st_apply.apply_to_builder_chrome()),
                widgets::button("Revert")
                    .variant(ButtonVariant::Secondary)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || st_revert.stop_chrome_preview()),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .key("theme-chrome-preview-banner")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.selection));
            stage_children.push(banner);
            stage_children.push(divider().build());
        }

        if show_source {
            let source_text = doc.to_source().unwrap_or_else(|e| format!("# {e}"));
            let line_count = source_text.lines().count();
            let max_sig = self.source_drawer_maximized.clone();
            let close_sig = self.show_source_drawer.clone();
            let close_max_sig = self.source_drawer_maximized.clone();
            let drawer_header = hstack([
                label(format!(
                    "LIVE {} ({} lines)",
                    doc.format.ext().to_uppercase(),
                    line_count
                ))
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
                spacer().into(),
                widgets::button("Copy")
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Small)
                    .build()
                    .on_click({
                        let st = self.clone();
                        move || st.copy_source()
                    }),
                widgets::icon_button(
                    if source_maximized {
                        icons.fullscreen_exit
                    } else {
                        icons.fullscreen
                    },
                    if source_maximized {
                        "Restore live theme source drawer"
                    } else {
                        "Maximize live theme source drawer"
                    },
                )
                .size(13.0)
                .color(tc.text_secondary)
                .build()
                .key("theme-source-maximize")
                .on_click(move || max_sig.set(!max_sig.get_untracked())),
                widgets::icon_button(icons.close, "Close live theme source drawer")
                    .size(12.0)
                    .color(tc.text_secondary)
                    .build()
                    .key("theme-source-close")
                    .on_click(move || {
                        close_sig.set(false);
                        close_max_sig.set(false);
                    }),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Sm, Space::Px(12.0), Space::Sm, Space::Px(12.0))
            .build()
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

            let source_body = scroll_view(
                View::new()
                    .style(Style::new().width_percent(100.0).padding(Space::Sm))
                    .child(
                        label(source_text)
                            .typography(caption)
                            .color(tc.text)
                            .build(),
                    ),
            )
            .controller(&self.source_scroll)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(tc.background)
            });

            let drawer = vstack([drawer_header, divider().build(), source_body])
                .gap(Space::Px(0.0))
                .build()
                .key("theme-source-drawer")
                .with_style(|s| {
                    s.width_percent(100.0)
                        .height_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                });

            if source_maximized {
                stage_children.push(drawer);
            } else {
                let stage_with_drawer = split_view(stage_body, drawer)
                    .vertical()
                    .ratio(&self.source_drawer_ratio)
                    .min_first(140.0)
                    .min_second(110.0)
                    .build()
                    .key("theme-source-split")
                    .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));
                stage_children.push(stage_with_drawer);
            }
        } else {
            stage_children.push(stage_body);
        }

        vstack(stage_children)
            .gap(Space::Px(0.0))
            .build()
            .key("theme-stage-area")
            .with_style(|s| s.width_percent(100.0).height_percent(100.0).min_height(0.0))
    }

    /// Compares a reference theme against the active theme on the same 4-zone
    /// specimen via either the full-width Curtain wipe or Side-by-Side split.
    fn build_split_diff_stage(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        companion_cfg: Option<&ThemeConfig>,
        active_pole: ThemePole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);

        let target = self.diff_target.get();
        let diff_layout = self.diff_layout.get();
        let (ref_label, ref_cfg) =
            doc.resolve_diff_reference(&target, resolved, companion_cfg, active_pole);
        let ref_theme = ref_cfg.to_theme();
        let active_theme = resolved.to_theme();

        let diff_mode_pill = |key: &'static str, title: &str, layout: SplitDiffLayout| -> View {
            let on = diff_layout == layout;
            let sig = self.diff_layout.clone();
            View::new()
                .key(key)
                .style(
                    Style::new()
                        .height(22.0)
                        .center()
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                        .corner_radius(Radius::Sm)
                        .background(if on { tc.selection } else { Color::TRANSPARENT })
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(if on {
                    tc.selection
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(title)
                        .typography(caption)
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("{title} diff layout"))
                .on_click(move || sig.set(layout))
        };

        let diff_mode_switch = hstack([
            diff_mode_pill(
                "theme-diff-mode-curtain",
                "Curtain",
                SplitDiffLayout::Curtain,
            ),
            diff_mode_pill(
                "theme-diff-mode-side-by-side",
                "Side by Side",
                SplitDiffLayout::SideBySide,
            ),
        ])
        .gap(Space::Px(2.0))
        .align(AlignItems::Center)
        .padding(Space::Px(2.0))
        .build()
        .with_style(move |s| {
            s.flex_shrink(0.0)
                .corner_radius(Radius::Sm)
                .border(1.0, tc.border)
                .background(tc.background)
        });

        let diff_sig = self.diff_target.clone();
        let diff_target_select = select(
            DiffTarget::LABELS,
            &self.controls.diff_target_idx,
            &self.controls.diff_target_open,
        )
        .size(ControlSize::Small)
        .on_change(move |idx, _| {
            diff_sig.set(DiffTarget::from_index(idx));
        })
        .build()
        .with_style(|s| s.width(150.0).flex_shrink(0.0));

        let header_accent = crate::theme::accent_ink(tc.primary, tc.surface);
        let diff_header = hstack([
            label("REFERENCE")
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(header_accent)
                .build(),
            diff_target_select,
            label(&ref_label)
                .typography(caption)
                .color(tc.text_tertiary)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
            spacer().into(),
            diff_mode_switch,
            spacer().into(),
            label(&doc.name)
                .typography(caption)
                .color(tc.text_secondary)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
            label("ACTIVE")
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(header_accent)
                .build(),
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Xs, Space::Px(10.0), Space::Xs, Space::Px(10.0))
        .build()
        .key("theme-diff-header")
        .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let diff_body = match diff_layout {
            SplitDiffLayout::Curtain => {
                let ratio = self.curtain_ratio.get().clamp(0.05, 0.95);

                let active_layer = self
                    .build_specimen_content(&active_theme, true, false)
                    .key("theme-diff-active");

                let ref_inner = self
                    .build_specimen_content(&ref_theme, false, false)
                    .key("theme-diff-ref-content")
                    .with_style(move |s| s.width_percent(100.0 / ratio).flex_shrink(0.0));

                let ref_bg = ref_theme.colors().background;
                let ref_clip_layer = View::new()
                    .key("theme-diff-ref")
                    .style(
                        Style::new()
                            .absolute()
                            .top(0.0)
                            .bottom(0.0)
                            .left(0.0)
                            .width_percent(ratio * 100.0)
                            .column()
                            .align(AlignItems::Start)
                            .background(ref_bg)
                            .overflow(Overflow::Hidden),
                    )
                    .child(ref_inner);

                let stacked_content = View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .position(Position::Relative),
                    )
                    .children(vec![active_layer, ref_clip_layer]);

                let active_bg = active_theme.colors().background;
                let scroll = scroll_view(stacked_content)
                    .controller(&self.diff_curtain_scroll)
                    .scrollbar_gutter(ScrollbarGutter::Overlay)
                    .build()
                    .with_style(move |s| {
                        s.width_percent(100.0)
                            .height_percent(100.0)
                            .min_height(0.0)
                            .background(active_bg)
                    });

                let grip_bar = || {
                    View::new().style(
                        Style::new()
                            .size(1.5, 12.0)
                            .corner_radius(Radius::Px(1.0))
                            .background(tc.text_secondary),
                    )
                };
                let grab_pill = hstack([grip_bar(), grip_bar()])
                    .gap(Space::Px(3.0))
                    .align(AlignItems::Center)
                    .justify(lumina::JustifyContent::Center)
                    .build()
                    .with_style(move |s| {
                        s.size(18.0, 32.0)
                            .corner_radius(Radius::Px(9.0))
                            .background(tc.surface_elevated)
                            .border(1.5, tc.primary)
                            .box_shadow(vec![Shadow {
                                offset: [0.0, 2.0],
                                blur: 6.0,
                                spread: 0.0,
                                color: Color::rgba(0, 0, 0, 72),
                                inset: false,
                            }])
                    });

                let divider_line = View::new().style(
                    Style::new()
                        .absolute()
                        .top(0.0)
                        .bottom(0.0)
                        .left(7.0)
                        .width(2.0)
                        .background(tc.primary),
                );

                let curtain_sig = self.curtain_ratio.clone();
                let reset_sig = self.curtain_ratio.clone();
                let handle = View::new()
                    .key("theme-diff-curtain-handle")
                    .style(
                        Style::new()
                            .absolute()
                            .top(0.0)
                            .bottom(0.0)
                            .left_percent(ratio * 100.0)
                            .margin_left(-8.0)
                            .width(16.0)
                            .center()
                            .cursor(CursorStyle::ColResize),
                    )
                    .children(vec![divider_line, grab_pill])
                    .role(Role::Slider)
                    .label("Before and after curtain divider")
                    .a11y_number(ratio as f64, 0.05..=0.95)
                    .on_pointer_down(|_: &PointerEvent| EventResult::ConsumeAndCapture)
                    .on_pointer_move(move |e: &PointerEvent| {
                        if e.buttons_down & 1 != 0 && e.parent_width > 0.0 {
                            let delta = (e.local_x - e.view_width * 0.5) / e.parent_width;
                            curtain_sig.update(|r| *r = (*r + delta).clamp(0.05, 0.95));
                        }
                        EventResult::Propagate
                    })
                    .on_pointer_up(|_: &PointerEvent| EventResult::Release)
                    .on_double_click(move |_| {
                        reset_sig.set(0.5);
                        EventResult::Consume
                    });

                View::new()
                    .key("theme-diff-curtain")
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .flex_grow(1.0)
                            .min_height(0.0)
                            .position(Position::Relative)
                            .overflow(Overflow::Hidden),
                    )
                    .children(vec![scroll, handle])
            }
            SplitDiffLayout::SideBySide => {
                let left_pane = self
                    .build_specimen_view_with_sync(
                        &ref_theme,
                        &self.diff_left_scroll,
                        Some(&self.diff_right_scroll),
                        false,
                        true,
                    )
                    .key("theme-diff-ref");

                let right_pane = self
                    .build_specimen_view_with_sync(
                        &active_theme,
                        &self.diff_right_scroll,
                        Some(&self.diff_left_scroll),
                        true,
                        true,
                    )
                    .key("theme-diff-active");

                split_view(left_pane, right_pane)
                    .ratio(&self.diff_ratio)
                    .min_first(160.0)
                    .min_second(160.0)
                    .build()
                    .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
            }
        };

        vstack([diff_header, divider().build(), diff_body])
            .gap(Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0))
    }

    /// Wraps a specimen element with bidirectional cross-highlighting:
    /// - Highlights with a 2px accent ring when `highlighted_role` matches any
    ///   role in `roles`.
    /// - Clicking sets `inspected_target = Some((primary_role, widget))`.
    fn inspect_wrap(
        &self,
        child: View,
        primary_role: ThemeColorRole,
        roles: &[ThemeColorRole],
        widget: WidgetSection,
        enable_inspect: bool,
        accent: Color,
    ) -> View {
        let highlighted = enable_inspect
            && self
                .highlighted_role
                .get()
                .is_some_and(|hr| roles.contains(&hr));
        let mut style = Style::new().corner_radius(Radius::Md);
        if highlighted {
            // Paint the highlight ring as an SDF outline rather than a layout
            // border so hovering tokens in the inspector never shifts or
            // reflows the specimen.
            style = style.outline(2.0, accent).outline_offset(1.0);
        }
        if enable_inspect {
            style = style.cursor(CursorStyle::Pointer);
            let target_sig = self.inspected_target.clone();
            View::new().style(style).child(child).on_click(move || {
                target_sig.set(Some((primary_role, widget)));
            })
        } else {
            View::new().style(style).child(child)
        }
    }

    /// Builds the composed 4-zone stress-test Specimen rendered directly through
    /// `preview` (never the builder's ambient chrome theme) inside a scroll view.
    fn build_specimen_view(
        &self,
        preview: &dyn Theme,
        scroll_ctrl: &ScrollController,
        enable_inspect: bool,
    ) -> View {
        self.build_specimen_view_with_sync(preview, scroll_ctrl, None, enable_inspect, false)
    }

    /// Builds a scrollable Specimen with optional scroll-sync forwarding to a
    /// peer controller (used in Side-by-Side Split Diff) and optional `compact`
    /// responsive stacking for narrower panes.
    fn build_specimen_view_with_sync(
        &self,
        preview: &dyn Theme,
        scroll_ctrl: &ScrollController,
        sync_peer: Option<&ScrollController>,
        enable_inspect: bool,
        compact: bool,
    ) -> View {
        let bg = preview.colors().background;
        let content = self.build_specimen_content(preview, enable_inspect, compact);
        let mut sv = scroll_view(content).controller(scroll_ctrl);
        if let Some(peer) = sync_peer {
            let peer_scroll = peer.scroll_signal().clone();
            let peer_bar = peer.scrollbar_signal().clone();
            sv = sv.event_filter(move |event: &Event<'_>| {
                if let Event::Scroll(scroll_ev) = event {
                    let mut state = peer_scroll.get_untracked();
                    if state.can_consume_vertical(scroll_ev) {
                        state.apply_event_vertical(scroll_ev);
                        peer_scroll.set(state);
                        let mut bar = peer_bar.get_untracked();
                        bar.on_scroll_activity();
                        peer_bar.set(bar);
                    }
                }
                FilterResult::Pass
            });
        }
        sv.build().with_style(move |s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .background(bg)
        })
    }

    /// Builds the un-scrolled 4-zone Specimen content body.
    ///
    /// When `compact` is true (Side-by-Side Split Diff), multi-column horizontal
    /// strips stack into narrower-friendly rows so cards and buttons never crush.
    fn build_specimen_content(
        &self,
        preview: &dyn Theme,
        enable_inspect: bool,
        compact: bool,
    ) -> View {
        let pc = preview.colors();
        let caption = preview.text_style(TextTier::Caption);
        let body = preview.text_style(TextTier::Body);
        let subhead = preview.text_style(TextTier::Subheading);

        // ── Zone A: Nested Elevation Stack ──────────────────────────────────
        let nav_rows = ["Overview", "Deployments", "Metrics", "Settings"];
        let sel_bg = preview.list().selected_background.unwrap_or(pc.primary);
        let sel_fg = preview
            .list()
            .selected_text
            .unwrap_or_else(|| best_ink(sel_bg));
        let sidebar_outer_r = preview.panel().corner_radius;
        let sidebar_bw = 1.0;
        let sidebar_pad = preview.list().highlight_inset.max(6.0);
        let sidebar_item_r = concentric_item_radius(
            sidebar_outer_r,
            sidebar_bw,
            sidebar_pad,
            preview.list().item_radius,
        );
        let sidebar_items: Vec<View> = nav_rows
            .iter()
            .enumerate()
            .map(|(i, title)| {
                let active = i == 0;
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                            .corner_radius(Radius::Px(sidebar_item_r))
                            .background(if active { sel_bg } else { Color::TRANSPARENT }),
                    )
                    .child(
                        label(*title)
                            .typography(caption)
                            .color(if active { sel_fg } else { pc.text_secondary })
                            .weight(if active {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Normal
                            })
                            .build(),
                    )
            })
            .collect();

        let mini_sidebar_style = {
            let s = Style::new()
                .column()
                .gap(Space::Px(2.0))
                .padding(Space::Px(sidebar_pad))
                .background(pc.surface)
                .border(sidebar_bw, pc.border)
                .corner_radius(Radius::Px(sidebar_outer_r));
            if compact {
                s.flex_grow(1.0).min_width(0.0)
            } else {
                s.width(126.0).flex_shrink(0.0)
            }
        };
        let mini_sidebar = View::new()
            .style(mini_sidebar_style)
            .children(sidebar_items);

        let menu_outer_r = preview.menu().corner_radius;
        let menu_bw = preview.menu().border_width.max(1.0);
        let menu_pad = preview.menu().padding.max(4.0);
        let menu_item_r =
            concentric_item_radius(menu_outer_r, menu_bw, menu_pad, preview.menu().item_radius);
        let elevated_menu_style = {
            let s = Style::new()
                .column()
                .gap(Space::Px(2.0))
                .padding(Space::Px(menu_pad))
                .background(preview.menu().background.unwrap_or(pc.surface_elevated))
                .border(menu_bw, preview.menu().border_color.unwrap_or(pc.border))
                .corner_radius(Radius::Px(menu_outer_r))
                .box_shadow(vec![Shadow {
                    offset: [0.0, 4.0],
                    blur: 12.0,
                    spread: 0.0,
                    color: preview.menu().shadow_color,
                    inset: false,
                }]);
            if compact {
                s.flex_grow(1.0).min_width(0.0)
            } else {
                s.width(180.0).flex_shrink(0.0)
            }
        };
        let elevated_menu = View::new().style(elevated_menu_style).children(vec![
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .corner_radius(Radius::Px(menu_item_r))
                        .background(preview.menu().selected_background.unwrap_or(pc.primary)),
                )
                .child(
                    hstack([
                        label("Deploy Release")
                            .typography(caption)
                            .color(
                                preview
                                    .menu()
                                    .selected_text
                                    .unwrap_or_else(|| best_ink(pc.primary)),
                            )
                            .build(),
                        spacer().into(),
                        label("\u{2318}D")
                            .typography(caption)
                            .color(
                                preview
                                    .menu()
                                    .selected_shortcut_color
                                    .unwrap_or_else(|| best_ink(pc.primary).with_alpha(0.75)),
                            )
                            .build(),
                    ])
                    .align(AlignItems::Center)
                    .build(),
                ),
            View::new()
                .style(Style::new().width_percent(100.0).padding_edges(
                    Space::Xs,
                    Space::Sm,
                    Space::Xs,
                    Space::Sm,
                ))
                .child(
                    hstack([
                        label("Inspect Logs")
                            .typography(caption)
                            .color(pc.text)
                            .build(),
                        spacer().into(),
                        label("\u{2318}L")
                            .typography(caption)
                            .color(preview.menu().shortcut_color.unwrap_or(pc.text_secondary))
                            .build(),
                    ])
                    .align(AlignItems::Center)
                    .build(),
                ),
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height(1.0)
                    .background(preview.menu().separator_color.unwrap_or(pc.divider)),
            ),
            View::new()
                .style(Style::new().width_percent(100.0).padding_edges(
                    Space::Xs,
                    Space::Sm,
                    Space::Xs,
                    Space::Sm,
                ))
                .child(
                    label("Rollback\u{2026}")
                        .typography(caption)
                        .color(pc.error)
                        .build(),
                ),
        ]);

        let card_content = vstack([
            hstack([
                label("Production Cluster")
                    .typography(subhead)
                    .color(pc.text)
                    .build(),
                spacer().into(),
                badge("Healthy")
                    .variant(BadgeVariant::Success)
                    .theme(preview)
                    .build(),
            ])
            .align(AlignItems::Center)
            .build(),
            label("Surface card over root background with an elevated menu layer beside it.")
                .typography(caption)
                .color(pc.text_secondary)
                .build(),
            View::new().style(
                Style::new()
                    .width_percent(100.0)
                    .height(1.0)
                    .background(pc.divider),
            ),
            hstack([
                widgets::button("Deploy")
                    .variant(ButtonVariant::Primary)
                    .theme(preview)
                    .build(),
                widgets::button("Preview")
                    .variant(ButtonVariant::Secondary)
                    .theme(preview)
                    .build(),
                widgets::button("Delete")
                    .variant(ButtonVariant::Danger)
                    .theme(preview)
                    .build(),
            ])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build(),
        ])
        .gap(Space::Sm)
        .build();

        let main_card = panel()
            .theme(preview)
            .build(vec![card_content])
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let mini_sidebar = self.inspect_wrap(
            mini_sidebar,
            ThemeColorRole::Primary,
            &[
                ThemeColorRole::Primary,
                ThemeColorRole::Surface,
                ThemeColorRole::Border,
            ],
            WidgetSection::List,
            enable_inspect,
            pc.primary,
        );
        let main_card = self
            .inspect_wrap(
                main_card,
                ThemeColorRole::Surface,
                &[
                    ThemeColorRole::Surface,
                    ThemeColorRole::Text,
                    ThemeColorRole::Border,
                    ThemeColorRole::Divider,
                ],
                WidgetSection::Panel,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let elevated_menu = self.inspect_wrap(
            elevated_menu,
            ThemeColorRole::SurfaceElevated,
            &[
                ThemeColorRole::SurfaceElevated,
                ThemeColorRole::Primary,
                ThemeColorRole::Border,
            ],
            WidgetSection::Menu,
            enable_inspect,
            pc.primary,
        );

        let zone_a_body = if compact {
            let main_card_full = main_card.with_style(|s| s.width_percent(100.0));
            let mini_sidebar_flex = mini_sidebar.with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let elevated_menu_flex = elevated_menu.with_style(|s| s.flex_grow(1.0).min_width(0.0));
            vstack([
                main_card_full,
                hstack([mini_sidebar_flex, elevated_menu_flex])
                    .gap(Space::Sm)
                    .align(AlignItems::Start)
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            ])
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
        } else {
            hstack([mini_sidebar, main_card, elevated_menu])
                .gap(Space::Md)
                .align(AlignItems::Start)
                .build()
        };

        let zone_a = specimen_section(
            preview,
            "ELEVATION STACK \u{00B7} BACKGROUND \u{2192} SURFACE \u{2192} ELEVATED",
            zone_a_body,
        );

        // ── Zone B: Pinned Interaction State Strip ──────────────────────────
        let btn_t = preview.button();
        let prim_bg = btn_t.primary_background.unwrap_or(pc.primary);
        let prim_hover = btn_t.primary_hover.unwrap_or(prim_bg);
        let prim_press = btn_t.primary_pressed.unwrap_or(prim_bg);
        let prim_fg = btn_t.primary_text.unwrap_or_else(|| best_ink(prim_bg));
        let dis_bg = btn_t.disabled_background.unwrap_or(pc.disabled);
        let dis_fg = btn_t.disabled_text.unwrap_or(pc.text_tertiary);
        let focus_c = preview.focus_ring().color;
        let focus_w = preview.focus_ring().width.max(1.5);
        let btn_r = Radius::Px(btn_t.corner_radius);

        let state_btn = |state_lbl: &str,
                         bg: Color,
                         fg: Color,
                         border: Option<(f32, Color)>,
                         ring: Option<Color>|
         -> View {
            let mut pill = Style::new()
                .height(btn_t.height)
                .padding_edges(Space::Px(0.0), Space::Md, Space::Px(0.0), Space::Md)
                .center()
                .background(bg)
                .corner_radius(btn_r);
            if let Some((w, bc)) = border {
                pill = pill.border(w, bc);
            }
            if let Some(rc) = ring {
                pill = pill.box_shadow(vec![Shadow {
                    offset: [0.0, 0.0],
                    blur: 0.0,
                    spread: focus_w,
                    color: rc,
                    inset: false,
                }]);
            }
            vstack([
                label(state_lbl)
                    .typography(caption)
                    .color(pc.text_tertiary)
                    .build(),
                View::new().style(pill).child(
                    label("Action")
                        .typography(body)
                        .weight(FontWeight::Medium)
                        .color(fg)
                        .build(),
                ),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        };

        let state_strip = if compact {
            vstack([
                hstack([
                    state_btn("Idle", prim_bg, prim_fg, None, None),
                    state_btn("Hover", prim_hover, prim_fg, None, None),
                    state_btn("Pressed", prim_press, prim_fg, None, None),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
                hstack([
                    state_btn("Focused", prim_bg, prim_fg, None, Some(focus_c)),
                    state_btn("Disabled", dis_bg, dis_fg, Some((1.0, pc.border)), None),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
            hstack([
                state_btn("Idle", prim_bg, prim_fg, None, None),
                state_btn("Hover", prim_hover, prim_fg, None, None),
                state_btn("Pressed", prim_press, prim_fg, None, None),
                state_btn("Focused", prim_bg, prim_fg, None, Some(focus_c)),
                state_btn("Disabled", dis_bg, dis_fg, Some((1.0, pc.border)), None),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build()
        };

        let zone_b = specimen_section(
            preview,
            "PINNED STATES \u{00B7} IDLE / HOVER / PRESSED / FOCUSED / DISABLED",
            self.inspect_wrap(
                panel()
                    .theme(preview)
                    .build(vec![state_strip])
                    .with_style(|s| s.width_percent(100.0)),
                ThemeColorRole::Primary,
                &[
                    ThemeColorRole::Primary,
                    ThemeColorRole::FocusRing,
                    ThemeColorRole::Disabled,
                ],
                WidgetSection::Button,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0)),
        );

        // ── Zone C: Dense Form, Data & Feedback Cluster ─────────────────────
        let input_and_toggles = if compact {
            vstack([
                text_input(&self.controls.spec_input)
                    .placeholder("Search or filter\u{2026}")
                    .theme(preview)
                    .build()
                    .with_style(|s| s.width_percent(100.0).min_width(0.0)),
                hstack([
                    checkbox(self.controls.spec_checked.get(), "Auto-sync")
                        .theme(preview)
                        .build()
                        .on_click({
                            let sig = self.controls.spec_checked.clone();
                            move || sig.set(!sig.get_untracked())
                        }),
                    toggle(&self.controls.spec_toggle_on, "Live")
                        .theme(preview)
                        .build(),
                    toggle(&self.controls.spec_toggle_off, "Muted")
                        .theme(preview)
                        .build(),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
            hstack([
                text_input(&self.controls.spec_input)
                    .placeholder("Search or filter\u{2026}")
                    .theme(preview)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                checkbox(self.controls.spec_checked.get(), "Auto-sync")
                    .theme(preview)
                    .build()
                    .on_click({
                        let sig = self.controls.spec_checked.clone();
                        move || sig.set(!sig.get_untracked())
                    }),
                toggle(&self.controls.spec_toggle_on, "Live")
                    .theme(preview)
                    .build(),
                toggle(&self.controls.spec_toggle_off, "Muted")
                    .theme(preview)
                    .build(),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build()
        };

        let badges_and_chips = if compact {
            vstack([
                hstack([
                    badge("Default")
                        .variant(BadgeVariant::Default)
                        .theme(preview)
                        .build(),
                    badge("Info")
                        .variant(BadgeVariant::Info)
                        .theme(preview)
                        .build(),
                    badge("Success")
                        .variant(BadgeVariant::Success)
                        .theme(preview)
                        .build(),
                    badge("Warning")
                        .variant(BadgeVariant::Warning)
                        .theme(preview)
                        .build(),
                    badge("Error")
                        .variant(BadgeVariant::Error)
                        .theme(preview)
                        .build(),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
                hstack([
                    chip("Selected").selected(true).theme(preview).build(),
                    chip("Filter").selected(false).theme(preview).build(),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            ])
            .gap(Space::Xs)
            .build()
        } else {
            hstack([
                badge("Default")
                    .variant(BadgeVariant::Default)
                    .theme(preview)
                    .build(),
                badge("Info")
                    .variant(BadgeVariant::Info)
                    .theme(preview)
                    .build(),
                badge("Success")
                    .variant(BadgeVariant::Success)
                    .theme(preview)
                    .build(),
                badge("Warning")
                    .variant(BadgeVariant::Warning)
                    .theme(preview)
                    .build(),
                badge("Error")
                    .variant(BadgeVariant::Error)
                    .theme(preview)
                    .build(),
                spacer().into(),
                chip("Selected").selected(true).theme(preview).build(),
                chip("Filter").selected(false).theme(preview).build(),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        };

        let form_controls = vstack([
            tabs(&["General", "Access", "Tokens"], &self.controls.spec_tab)
                .theme(preview)
                .build(),
            input_and_toggles,
            hstack([
                slider(&self.controls.spec_slider)
                    .range(0.0, 1.0)
                    .theme(preview)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                progress_bar(self.controls.spec_slider.get())
                    .theme(preview)
                    .build()
                    .with_style(move |s| s.width(if compact { 88.0 } else { 120.0 })),
            ])
            .gap(Space::Md)
            .align(AlignItems::Center)
            .build(),
            badges_and_chips,
        ])
        .gap(Space::Sm)
        .build();

        // Compact striped data table + semantic banners
        let table_header_bg = preview.table().header_background.unwrap_or(pc.surface);
        let table_header_fg = preview
            .table()
            .header_text_color
            .unwrap_or(pc.text_secondary);
        let stripe_bg = preview.table().stripe_color.unwrap_or(pc.row_stripe);
        let table_border = preview.table().border_color.unwrap_or(pc.divider);

        let table_row = |col1: &str, col2: &str, col3: &str, bg: Color, fg: Color, bold: bool| {
            hstack([
                label(col1)
                    .typography(caption)
                    .weight(if bold {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .color(fg)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                label(col2)
                    .typography(caption)
                    .color(fg)
                    .truncate()
                    .build()
                    .with_style(move |s| s.width(if compact { 72.0 } else { 88.0 })),
                label(col3)
                    .typography(caption)
                    .color(fg)
                    .build()
                    .with_style(move |s| s.width(if compact { 48.0 } else { 64.0 })),
            ])
            .align(AlignItems::Center)
            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
            .build()
            .with_style(move |s| s.width_percent(100.0).background(bg))
        };

        let mini_table = View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .column()
                    .border(1.0, table_border)
                    .corner_radius(Radius::Px(preview.radii().md))
                    .overflow(Overflow::Hidden),
            )
            .children(vec![
                table_row(
                    "Token",
                    "Role",
                    "Ratio",
                    table_header_bg,
                    table_header_fg,
                    true,
                ),
                table_row(
                    "surface",
                    "Card backing",
                    "14.2:1",
                    Color::TRANSPARENT,
                    pc.text,
                    false,
                ),
                table_row("primary", "Selected row", "6.1:1", sel_bg, sel_fg, true),
                table_row(
                    "row_stripe",
                    "Zebra stripe",
                    "13.8:1",
                    stripe_bg,
                    pc.text,
                    false,
                ),
            ]);

        let status_pill = |title: &str, bg: Color| -> View {
            View::new()
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .background(bg)
                        .corner_radius(Radius::Px(preview.toast().corner_radius)),
                )
                .child(
                    label(title)
                        .typography(caption)
                        .weight(FontWeight::Medium)
                        .color(best_ink(bg))
                        .build(),
                )
        };

        let toast_strip = hstack([
            status_pill("Accent", pc.primary),
            status_pill("Success", pc.success),
            status_pill("Warning", pc.warning),
            status_pill("Error", pc.error),
        ])
        .gap(Space::Sm)
        .build();

        let form_controls = self
            .inspect_wrap(
                form_controls,
                ThemeColorRole::Border,
                &[
                    ThemeColorRole::Border,
                    ThemeColorRole::Primary,
                    ThemeColorRole::Text,
                    ThemeColorRole::TextTertiary,
                ],
                WidgetSection::TextInput,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

        let mini_table = self
            .inspect_wrap(
                mini_table,
                ThemeColorRole::Divider,
                &[
                    ThemeColorRole::Divider,
                    ThemeColorRole::RowStripe,
                    ThemeColorRole::Surface,
                ],
                WidgetSection::Table,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

        let toast_strip = self
            .inspect_wrap(
                toast_strip,
                ThemeColorRole::Success,
                &[
                    ThemeColorRole::Success,
                    ThemeColorRole::Warning,
                    ThemeColorRole::Error,
                    ThemeColorRole::Primary,
                ],
                WidgetSection::Toast,
                enable_inspect,
                pc.primary,
            )
            .with_style(|s| s.width_percent(100.0));

        let zone_c = specimen_section(
            preview,
            "FORM CONTROLS, DATA TABLE & SEMANTIC FEEDBACK",
            panel()
                .theme(preview)
                .build(vec![
                    vstack([form_controls, mini_table, toast_strip])
                        .gap(Space::Md)
                        .build(),
                ])
                .with_style(|s| s.width_percent(100.0)),
        );

        // ── Zone D: Typography & Geometry Ruler ─────────────────────────────
        let type_tiers = [
            ("Display", TextTier::Display),
            ("Title", TextTier::Title),
            ("Heading", TextTier::Heading),
            ("Body", TextTier::Body),
            ("Caption", TextTier::Caption),
            ("Footnote", TextTier::Footnote),
        ];
        let type_rows: Vec<View> = type_tiers
            .iter()
            .map(|(name, tier)| {
                let metrics = preview.text_style(*tier);
                hstack([
                    label(format!("{name} ({:.0}px)", metrics.size))
                        .typography(caption)
                        .color(pc.text_tertiary)
                        .build()
                        .with_style(move |s| {
                            s.width(if compact { 86.0 } else { 108.0 }).flex_shrink(0.0)
                        }),
                    label("The quick brown fox jumps cleanly")
                        .typography(metrics)
                        .color(pc.text)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
            })
            .collect();

        let r = preview.radii();
        let radius_chips: Vec<View> = [("sm", r.sm), ("md", r.md), ("lg", r.lg), ("xl", r.xl)]
            .iter()
            .map(|(lbl, val)| {
                vstack([
                    View::new().style(
                        Style::new()
                            .size(34.0, 26.0)
                            .background(pc.surface_elevated)
                            .border(1.5, pc.primary)
                            .corner_radius(Radius::Px(*val)),
                    ),
                    label(format!("{lbl} {val:.0}"))
                        .typography(caption)
                        .color(pc.text_secondary)
                        .build(),
                ])
                .gap(Space::Px(2.0))
                .align(AlignItems::Center)
                .build()
            })
            .collect();

        let sp = preview.spacing();
        let space_bars: Vec<View> = [
            ("xs", sp.xs),
            ("sm", sp.sm),
            ("md", sp.md),
            ("lg", sp.lg),
            ("xl", sp.xl),
        ]
        .iter()
        .map(|(lbl, val)| {
            hstack([
                label(format!("{lbl} {val:.0}px"))
                    .typography(caption)
                    .color(pc.text_secondary)
                    .build()
                    .with_style(|s| s.width(56.0)),
                View::new().style(
                    Style::new()
                        .height(8.0)
                        .width((*val * 2.5).clamp(4.0, 100.0))
                        .background(pc.primary.with_alpha(0.75))
                        .corner_radius(Radius::Sm),
                ),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
        })
        .collect();

        let geometry_ruler = if compact {
            vstack([
                hstack(radius_chips).gap(Space::Sm).build(),
                vstack(space_bars).gap(Space::Px(3.0)).build(),
            ])
            .gap(Space::Sm)
            .build()
        } else {
            hstack([
                hstack(radius_chips).gap(Space::Md).build(),
                spacer().into(),
                vstack(space_bars).gap(Space::Px(3.0)).build(),
            ])
            .align(AlignItems::Center)
            .build()
        };

        let zone_d = specimen_section(
            preview,
            "TYPOGRAPHY RAMP & GEOMETRY RULER",
            panel()
                .theme(preview)
                .build(vec![
                    vstack([
                        vstack(type_rows).gap(Space::Xs).build(),
                        View::new().style(
                            Style::new()
                                .width_percent(100.0)
                                .height(1.0)
                                .background(pc.divider),
                        ),
                        geometry_ruler,
                    ])
                    .gap(Space::Sm)
                    .build(),
                ])
                .with_style(|s| s.width_percent(100.0)),
        );

        vstack([zone_a, zone_b, zone_c, zone_d])
            .gap(if compact { Space::Md } else { Space::Lg })
            .padding(if compact { Space::Md } else { Space::Lg })
            .build()
            .with_style(move |s| s.width_percent(100.0).background(pc.background))
    }
}
