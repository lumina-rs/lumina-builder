//! Right pane of the Theme Editor: provenance banner, contrast health header, and DNA/Tokens/Widgets tabs.

use std::time::Duration;

use lumina::{
    Color, CursorStyle, EventResult, FontWeight, PointerEvent, Radius, Role, Space, Style,
    StyleOverride, View, clone,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, BadgeVariant, ButtonVariant, ControlSize, IconSource, badge, collapsible, color_swatch,
    disclosure_group, icon, scroll_view, tabs, text_input, with_control_size,
};
use lumina_ui::{
    MotionProfile, Oklch, ThemeColorRole, ThemeConfig, ThemePolarity, ThemeSeed, contrast_ratio,
};

use crate::description::{Project, ThemeFileFormat};
use crate::theme_editor::{
    ContrastAudit, ThemeDocument, ThemeLayer, ThemePole, WidgetFieldKind, WidgetSection,
    format_color_hex, format_extra_font_features, parse_font_feature_tags, widget_section_specs,
};
use crate::validation::{Bounds, NON_NEGATIVE, SPRING_BOUNCE};

use super::helpers::{
    button_order_to_idx, control_shape_to_idx, density_to_idx, elevation_to_idx, feedback_to_idx,
    idx_to_button_order, idx_to_control_shape, idx_to_density, idx_to_elevation, idx_to_feedback,
    idx_to_separator, idx_to_text_field, select_row, select_row_with_tip, separator_to_idx,
    slider_num_row, slider_num_row_tipped, swatch_row, text_field_to_idx, toggle_row,
    toggle_row_with_tip,
};
use super::{ThemeCtxTarget, ThemeViewState};

impl ThemeViewState {
    // ── Right Pane: Contrast Header + Provenance + DNA / Tokens / Widgets ───

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_right_pane(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
        is_adaptive: bool,
        active_pole: ThemePole,
        active_layer: ThemeLayer,
    ) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_right_pane_inner(
                project,
                doc,
                resolved,
                audit,
                is_adaptive,
                active_pole,
                active_layer,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_right_pane_inner(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
        is_adaptive: bool,
        active_pole: ThemePole,
        active_layer: ThemeLayer,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let contrast_header = self.build_contrast_header(audit, active_layer);
        let provenance_banner = self.build_provenance_banner();

        let tab_bar = tabs(&["DNA", "Tokens", "Widgets"], &self.right_tab)
            .label("Theme editor inspector")
            .build()
            .no_shrink();

        let active_tab = self.right_tab.get();
        let body = match active_tab {
            0 => self.build_dna_tab(doc, resolved, is_adaptive, active_pole),
            1 => self.build_tokens_tab(doc, resolved),
            _ => self.build_widgets_tab(project, doc, resolved),
        };

        let scroll = scroll_view(body)
            .controller(&self.right_scroll)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        // Sticky footer: Copy + Export
        let copy_label = match doc.format {
            ThemeFileFormat::Toml => "Copy TOML",
            ThemeFileFormat::Json => "Copy JSON",
        };
        let copy_btn = widgets::button(copy_label)
            .key("theme-copy-source")
            .variant(ButtonVariant::Primary)
            .on_click(clone!([self => st], move || st.copy_source()))
            .build()
            .with_style(|s| s.flex_grow(1.0));
        #[cfg(not(target_arch = "wasm32"))]
        let footer_btns = vec![
            copy_btn,
            widgets::button("Export\u{2026}")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st], move || st.export_file()))
                .build(),
        ];
        #[cfg(target_arch = "wasm32")]
        let footer_btns = vec![copy_btn];
        let footer = hstack(footer_btns)
            .gap(Space::Md)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface));

        let _ = caption;
        let mut right_children = vec![contrast_header, divider().build()];
        if let Some(banner) = provenance_banner {
            right_children.push(banner);
            right_children.push(divider().build());
        }
        right_children.extend([
            tab_bar,
            divider().build(),
            scroll,
            divider().build(),
            footer,
        ]);

        vstack(right_children)
            .gap(Space::None)
            .build()
            .key("theme-right-pane")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .background(tc.surface)
            })
    }

    /// Sticky provenance banner shown when the user clicks an element on the
    /// Specimen, letting them jump straight to the driving semantic token or
    /// the widget's targeted override section.
    fn build_provenance_banner(&self) -> Option<View> {
        let (role, widget) = self.inspected_target.get()?;
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let consumers = ThemeConfig::role_consumers(role).len();

        Some(
            vstack([
                hstack([
                    label(format!(
                        "{} \u{00B7} {} ({consumers} uses)",
                        widget.label(),
                        role.label()
                    ))
                    .tier(TextTier::Caption)
                    .weight(FontWeight::SemiBold)
                    .truncate()
                    .build()
                    .flex_fill(),
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().close,
                        "Dismiss token provenance",
                    )
                    .size(12.0)
                    .color(tc.text_secondary)
                    .on_click(clone!(
                        [self.inspected_target => dismiss, self.highlighted_role => hl_clear],
                        move || {
                            dismiss.set(None);
                            hl_clear.set(None);
                        }
                    ))
                    .build(),
                ])
                .build(),
                hstack([
                    widgets::button("Edit Token")
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!(
                            [self.right_tab => tab, self.highlighted_role => hl],
                            move || {
                                tab.set(1);
                                hl.set(Some(role));
                            }
                        ))
                        .build(),
                    widgets::button(format!("Override {}", widget.label()))
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!(
                            [self.selected_widget => sel_w, self.right_tab => tab],
                            move || {
                                sel_w.set(widget);
                                tab.set(2);
                            }
                        ))
                        .build(),
                ])
                .gap(Space::Sm)
                .build(),
            ])
            .gap(Space::Sm)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .key("theme-provenance-banner")
            .with_style(move |s| s.flex_shrink(0.0).background(tc.surface_elevated)),
        )
    }

    fn build_contrast_header(&self, audit: &ContrastAudit, active_layer: ThemeLayer) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let expanded = self.contrast_expanded.get();

        let passing = audit.passing_count();
        let total = audit.total_count();
        let all_ok = audit.all_pass();
        let dot_color = if all_ok { tc.success } else { tc.warning };
        let standard_tag = match active_layer {
            ThemeLayer::Standard => "AA",
            ThemeLayer::HighContrast => "AAA",
        };
        let summary_content = if all_ok {
            hstack([
                label(format!("Contrast {passing}/{total} {standard_tag}"))
                    .tier(TextTier::Caption)
                    .weight(FontWeight::SemiBold)
                    .build(),
                icon(lumina_ui::WidgetIcons::builtin().checkmark)
                    .size(11.0)
                    .color(tc.success)
                    .build()
                    .no_shrink(),
            ])
            .gap(Space::Xs)
            .build()
        } else {
            let fails = total - passing;
            label(format!(
                "Contrast {passing}/{total} {standard_tag} \u{00B7} {fails} warning{}",
                if fails == 1 { "" } else { "s" }
            ))
            .tier(TextTier::Caption)
            .weight(FontWeight::SemiBold)
            .build()
        };

        let chevron_source = match (expanded, theme.widget_icons()) {
            (true, Some(icons)) => icons.chevron_up,
            (false, Some(icons)) => icons.chevron_down,
            (true, None) => IconSource::glyph('\u{25B4}'),
            (false, None) => IconSource::glyph('\u{25BE}'),
        };
        let chevron = icon(chevron_source)
            .size(caption.size)
            .color(tc.text_secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0).pointer_events(false));

        let header_row = hstack([
            View::new().style(
                Style::new()
                    .size(8.0, 8.0)
                    .corner_radius(Radius::Full)
                    .background(dot_color)
                    .flex_shrink(0.0),
            ),
            summary_content.with_style(|s| s.flex_grow(1.0)),
            chevron,
        ])
        .gap(Space::Sm)
        .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).cursor(CursorStyle::Pointer))
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .role(Role::Button)
        .label("Toggle contrast health report")
        .a11y_expanded(expanded)
        .on_click(clone!([self.contrast_expanded => sig], move || {
            sig.set(!sig.get_untracked())
        }));

        let mut audit_rows: Vec<View> = Vec::with_capacity(audit.checks.len());
        for (idx, check) in audit.checks.iter().enumerate() {
            let chip_view = View::new()
                .style(
                    Style::new()
                        .size(22.0, 16.0)
                        .center()
                        .background(check.bg)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0),
                )
                .child(label("Aa").caption().color(check.fg).build());

            let ratio_color = if check.passes { tc.success } else { tc.error };
            let mut row_items = vec![
                chip_view,
                label(check.label)
                    .tier(TextTier::Caption)
                    .truncate()
                    .build()
                    .flex_fill(),
                label(format!("{:.1}:1 {}", check.ratio, check.status_label()))
                    .caption()
                    .color(ratio_color)
                    .build()
                    .no_shrink(),
            ];

            if !check.passes {
                let fix_tip = check.fix_summary();
                let fix_btn = widgets::button("Fix")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .label(&fix_tip)
                    .on_click(clone!([self => st, audit], move || {
                        st.edit_doc(|doc, _| {
                            audit.auto_fix(doc, idx);
                        });
                    }));
                row_items.push(Tooltip::new(fix_tip).trigger(fix_btn).build());
            }

            audit_rows.push(
                hstack(row_items)
                    .gap(Space::Xs)
                    .padding_edges(Space::Px(2.0), Space::Md, Space::Px(2.0), Space::Md)
                    .build(),
            );
        }

        let audit_body = vstack(audit_rows)
            .gap(Space::Px(2.0))
            .padding_edges(Space::Px(0.0), Space::Px(0.0), Space::Sm, Space::Px(0.0))
            .build()
            .fill_width();

        let drawer = collapsible(expanded, audit_body)
            .key("theme-contrast-body")
            .build();

        vstack([header_row, drawer])
            .gap(Space::None)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
    }

    // ── Right Pane Tab 1: DNA (Macro Perceptual Controls) ───────────────────

    fn build_dna_tab(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let effective_seed = doc
            .seed
            .clone()
            .unwrap_or_else(|| ThemeSeed::from_theme(&resolved.to_theme()));
        let font_family = doc.font_family.clone().unwrap_or_default();
        let monospace_font_family = doc.monospace_font_family.clone().unwrap_or_default();
        let font_features = doc.font_features.clone();
        let mut sections: Vec<View> = Vec::new();

        // 1. Appearance & Neutrals
        let accent_hue = Oklch::from_color(resolved.colors.primary).h;
        sections.push(
            disclosure_group(
                "Appearance & Neutrals",
                &self.sec_polarity,
                clone!([self => st, effective_seed => seed], move || {
                    st.build_polarity_controls(&seed, accent_hue, is_adaptive, active_pole)
                }),
            )
            .build(),
        );

        // 2. Accent & Semantics
        sections.push(
            disclosure_group(
                "Accent & Semantics",
                &self.sec_accent,
                clone!([self => st, effective_seed => seed, resolved], move || {
                    st.build_accent_controls(&seed, &resolved)
                }),
            )
            .build(),
        );

        // 3. Geometry
        sections.push(
            disclosure_group(
                "Geometry",
                &self.sec_geometry,
                clone!([self => st, effective_seed => seed, resolved], move || {
                    st.build_geometry_controls(&seed, &resolved)
                }),
            )
            .build(),
        );

        // 4. Rhythm & Typography
        sections.push(
            disclosure_group(
                "Rhythm & Typography",
                &self.sec_rhythm,
                clone!([self => st, effective_seed => seed, resolved], move || {
                    st.build_rhythm_controls(
                        &font_family,
                        &monospace_font_family,
                        font_features.as_ref(),
                        &seed,
                        &resolved,
                    )
                }),
            )
            .build(),
        );

        // 5. Tactile & Motion
        sections.push(
            disclosure_group(
                "Tactile & Motion",
                &self.sec_tactile,
                clone!([self => st, resolved], move || {
                    st.build_tactile_controls(&resolved)
                }),
            )
            .build(),
        );

        vstack(sections)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .fill_width()
    }

    fn build_polarity_controls(
        &self,
        seed: &ThemeSeed,
        accent_hue: f32,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let dark_toggle = if is_adaptive {
            let pole_badge = match active_pole {
                ThemePole::Light => "Light mode",
                ThemePole::Dark => "Dark mode",
            };
            vstack([
                hstack([
                    label("Background tone")
                        .tier(TextTier::Caption)
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                    badge(pole_badge).variant(BadgeVariant::Default).build(),
                ])
                .build(),
                label("Controlled by the Light / Dark mode selector in Follow OS mode.")
                    .caption()
                    .tertiary()
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build()
        } else {
            let is_dark = self
                .controls
                .synced_bool("is_dark", seed.polarity.is_dark());
            toggle_row(
                "Dark surface",
                &is_dark,
                clone!([self => st], move |dark| {
                    st.edit_doc(|doc, res| {
                        let seed = doc.ensure_seed(res);
                        seed.polarity = if dark {
                            ThemePolarity::Dark
                        } else {
                            ThemePolarity::Light
                        };
                    });
                }),
            )
        };

        let preset_btn = |lbl: &str, hue: f32, chroma: f32| -> View {
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st], move || {
                    st.edit_doc(|doc, res| {
                        let seed = doc.ensure_seed(res);
                        seed.neutral_hue = hue;
                        seed.neutral_chroma = chroma;
                    });
                }))
                .build()
        };

        let presets = vstack([
            label("Neutral temperature").caption().build(),
            hstack([
                preset_btn("Pure", 0.0, 0.0),
                preset_btn("Cool", 250.0, 0.015),
                preset_btn("Warm", 55.0, 0.014),
                preset_btn("Accent", accent_hue, 0.016),
            ])
            .gap(Space::Sm)
            .build(),
        ])
        .gap(Space::Sm)
        .build();

        let neutral_hue = self.controls.number("neutral_hue", seed.neutral_hue);
        let hue_row = slider_num_row_tipped(
            "Neutral Hue (\u{00B0})",
            "OKLCH hue angle used to tint neutral backgrounds and borders (e.g. 250\u{00B0} cool slate, 55\u{00B0} warm stone).",
            &neutral_hue,
            (0.0, 360.0),
            Bounds::new(0.0, 360.0),
            5.0,
            0,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).neutral_hue = v;
                });
            }),
        );

        let neutral_chroma = self.controls.number("neutral_chroma", seed.neutral_chroma);
        let chroma_row = slider_num_row_tipped(
            "Neutral Chroma",
            "How strongly Neutral Hue tints grays and surfaces (0.000 = pure achromatic gray).",
            &neutral_chroma,
            (0.0, 0.04),
            Bounds::new(0.0, 0.04),
            0.001,
            3,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).neutral_chroma = v;
                });
            }),
        );

        let surface_contrast = self
            .controls
            .number("surface_contrast", seed.surface_contrast);
        let depth_row = slider_num_row_tipped(
            "Surface Depth",
            "Lightness separation between Background, Surface, and Elevated Surface layers.",
            &surface_contrast,
            (0.5, 2.0),
            Bounds::new(0.5, 2.0),
            0.05,
            2,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).surface_contrast = v;
                });
            }),
        );

        vstack([dark_toggle, presets, hue_row, chroma_row, depth_row])
            .gap(Space::Sm)
            .build()
    }

    fn build_accent_controls(&self, seed: &ThemeSeed, resolved: &ThemeConfig) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let swatch_accent = self
            .controls
            .swatch("swatch_accent", resolved.colors.primary);
        let accent_row = swatch_row(
            "Primary Accent",
            &swatch_accent,
            clone!([self => st], move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).accent = c;
                    doc.clear_color_override(ThemeColorRole::Primary);
                });
            }),
        );

        let quick_accents: [(&str, Color); 7] = [
            ("Blue", Color::hex(0x0070E8)),
            ("Indigo", Color::hex(0x6366F1)),
            ("Violet", Color::hex(0x8B5CF6)),
            ("Coral", Color::hex(0xE06C75)),
            ("Amber", Color::hex(0xF1CF88)),
            ("Emerald", Color::hex(0x10B981)),
            ("Teal", Color::hex(0x14B8A6)),
        ];
        let dots: Vec<View> = quick_accents
            .iter()
            .map(|(name, color)| {
                let c = *color;
                let dot = View::new()
                    .style(
                        Style::new()
                            .size(18.0, 18.0)
                            .corner_radius(Radius::Full)
                            .background(c)
                            .border(1.0, tc.border)
                            .cursor(CursorStyle::Pointer),
                    )
                    .role(Role::Button)
                    .label(format!("Set accent to {name}"))
                    .on_click(clone!([self => st], move || {
                        st.edit_doc(|doc, res| {
                            doc.ensure_seed(res).accent = c;
                            doc.clear_color_override(ThemeColorRole::Primary);
                        });
                    }));
                Tooltip::new(format!("Set primary accent to {name}"))
                    .trigger(dot)
                    .build()
                    .no_shrink()
            })
            .collect();

        let auto_harmonize = self.controls.synced_bool(
            "auto_harmonize",
            seed.success.is_none() && seed.warning.is_none() && seed.error.is_none(),
        );
        let auto_harm = toggle_row_with_tip(
            "Auto-harmonize semantics",
            Some(
                "Automatically derive Success, Warning, and Error colors to match the primary accent and surface contrast.",
            ),
            &auto_harmonize,
            clone!([self => st], move |auto_on| {
                st.edit_doc(|doc, res| {
                    let seed = doc.ensure_seed(res);
                    if auto_on {
                        seed.success = None;
                        seed.warning = None;
                        seed.error = None;
                        doc.clear_color_override(ThemeColorRole::Success);
                        doc.clear_color_override(ThemeColorRole::Warning);
                        doc.clear_color_override(ThemeColorRole::Error);
                    } else {
                        seed.success = Some(res.colors.success);
                        seed.warning = Some(res.colors.warning);
                        seed.error = Some(res.colors.error);
                    }
                });
            }),
        );

        let swatch_success = self
            .controls
            .swatch("swatch_success", resolved.colors.success);
        let succ_row = swatch_row(
            "Success",
            &swatch_success,
            clone!([self => st], move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).success = Some(c);
                    doc.clear_color_override(ThemeColorRole::Success);
                });
            }),
        );

        let swatch_warning = self
            .controls
            .swatch("swatch_warning", resolved.colors.warning);
        let warn_row = swatch_row(
            "Warning",
            &swatch_warning,
            clone!([self => st], move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).warning = Some(c);
                    doc.clear_color_override(ThemeColorRole::Warning);
                });
            }),
        );

        let swatch_error = self.controls.swatch("swatch_error", resolved.colors.error);
        let err_row = swatch_row(
            "Error",
            &swatch_error,
            clone!([self => st], move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).error = Some(c);
                    doc.clear_color_override(ThemeColorRole::Error);
                });
            }),
        );

        vstack([
            accent_row,
            hstack([
                label("Swatches").caption().build(),
                spacer().into(),
                hstack(dots).gap(Space::Xs).build(),
            ])
            .build(),
            auto_harm,
            succ_row,
            warn_row,
            err_row,
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_geometry_controls(&self, seed: &ThemeSeed, resolved: &ThemeConfig) -> View {
        let control_shape = self.controls.select_index(
            "control_shape",
            control_shape_to_idx(resolved.control_shape),
        );
        let shape_row = select_row(
            "Control Shape",
            &["Rounded", "Pill", "Sharp", "Squircle"],
            &control_shape,
            clone!([self => st], move |idx| {
                let shape = idx_to_control_shape(idx);
                if let Ok(val) = serde_json::to_value(shape) {
                    st.edit_doc(|doc, _| doc.set_top_field("control_shape", val));
                }
            }),
        );

        let radius_scale = self.controls.number("radius_scale", seed.radius_scale);
        let radius_row = slider_num_row(
            "Corner Radius Scale",
            &radius_scale,
            (0.0, 2.5),
            Bounds::new(0.0, 2.5),
            0.05,
            2,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).radius_scale = v;
                });
            }),
        );

        vstack([shape_row, radius_row]).gap(Space::Sm).build()
    }

    fn build_rhythm_controls(
        &self,
        font_family: &str,
        monospace_font_family: &str,
        font_features: Option<&lumina::FontFeatures>,
        seed: &ThemeSeed,
        resolved: &ThemeConfig,
    ) -> View {
        let font_family_state = self.controls.text("font_family", font_family);
        let font_block = vstack([
            label("Font Family (empty = Inter)").caption().build(),
            text_input(&font_family_state)
                .label("Font Family")
                .placeholder("System (Inter)")
                .on_change(clone!([self => st], move |text| {
                    let trimmed = text.trim().to_string();
                    st.edit_doc(|doc, _| {
                        doc.font_family = if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed)
                        };
                    });
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(2.0))
        .build();

        let mono_family_state = self
            .controls
            .text("monospace_font_family", monospace_font_family);
        let mono_block = vstack([
            label("Monospace Family (empty = System)").caption().build(),
            text_input(&mono_family_state)
                .label("Monospace Family")
                .placeholder("System (monospace)")
                .on_change(clone!([self => st], move |text| {
                    let trimmed = text.trim().to_string();
                    st.edit_doc(|doc, _| {
                        doc.monospace_font_family = if trimmed.is_empty() {
                            None
                        } else {
                            Some(trimmed)
                        };
                    });
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(2.0))
        .build();

        let effective_family = resolved
            .font_family
            .as_deref()
            .unwrap_or(lumina_ui::theme::system_font_family());
        let tag_val = |tag: &[u8; 4]| {
            font_features.and_then(|ff| {
                ff.as_slice()
                    .iter()
                    .rev()
                    .find(|f| &f.tag == tag)
                    .map(|f| f.value)
            })
        };
        let zero_on = tag_val(b"zero").map_or(effective_family == "Inter", |v| v != 0);
        let liga_on = tag_val(b"liga").is_none_or(|v| v != 0);

        let zero_sig = self.controls.synced_bool("ff_zero", zero_on);
        let zero_row = toggle_row_with_tip(
            "Slashed Zero",
            Some("Distinguish 0 from O in IDs, metrics, and code (OpenType \"zero\")."),
            &zero_sig,
            clone!([self => st], move |on| {
                st.edit_doc(|doc, _res| {
                    let updated = doc
                        .font_features
                        .clone()
                        .unwrap_or_default()
                        .merged_with(&lumina::FontFeatures::new().set(b"zero", u32::from(on)));
                    doc.font_features = Some(updated);
                });
            }),
        );

        let liga_sig = self.controls.synced_bool("ff_liga", liga_on);
        let liga_row = toggle_row_with_tip(
            "Standard Ligatures",
            Some("Enable or disable standard OpenType ligatures (\"liga\")."),
            &liga_sig,
            clone!([self => st], move |on| {
                st.edit_doc(|doc, _res| {
                    let updated = doc
                        .font_features
                        .clone()
                        .unwrap_or_default()
                        .merged_with(&lumina::FontFeatures::new().set(b"liga", u32::from(on)));
                    doc.font_features = Some(updated);
                });
            }),
        );

        let extra_tags_str = font_features
            .map(format_extra_font_features)
            .unwrap_or_default();
        let extra_tags_state = self.controls.text("font_features_extra", &extra_tags_str);
        let extra_tags_block = vstack([
            label("Extra OpenType Tags").caption().build(),
            text_input(&extra_tags_state)
                .label("Extra OpenType Tags")
                .placeholder("cv11, ss01, -cv05, salt=2")
                .on_change(clone!([self => st], move |text| {
                    let parsed = parse_font_feature_tags(text);
                    st.edit_doc(|doc, _res| {
                        // Preserve explicit `zero`/`liga` toggles while replacing all other tags.
                        let mut kept = lumina::FontFeatures::new();
                        if let Some(existing) = doc.font_features.as_ref() {
                            for f in existing.as_slice() {
                                if &f.tag == b"zero" || &f.tag == b"liga" {
                                    kept = kept.set(&f.tag, f.value);
                                }
                            }
                        }
                        let merged = kept.merged_with(&parsed);
                        doc.font_features = (!merged.is_empty()).then_some(merged);
                    });
                }))
                .build()
                .fill_width(),
        ])
        .gap(Space::Px(2.0))
        .build();

        let density = self
            .controls
            .select_index("density", density_to_idx(resolved.density));
        let density_row = select_row(
            "Density",
            &["Compact", "Standard", "Comfortable"],
            &density,
            clone!([self => st], move |idx| {
                let density = idx_to_density(idx);
                if let Ok(val) = serde_json::to_value(density) {
                    st.edit_doc(|doc, _| doc.set_top_field("density", val));
                }
            }),
        );

        let spacing_scale = self.controls.number("spacing_scale", seed.spacing_scale);
        let spacing_row = slider_num_row(
            "Spacing Scale",
            &spacing_scale,
            (0.75, 1.5),
            Bounds::new(0.75, 1.5),
            0.02,
            2,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).spacing_scale = v;
                });
            }),
        );

        let type_scale_factor = self
            .controls
            .number("type_scale_factor", seed.type_scale_factor);
        let type_row = slider_num_row(
            "Type Scale",
            &type_scale_factor,
            (0.8, 1.35),
            Bounds::new(0.8, 1.35),
            0.02,
            2,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).type_scale_factor = v;
                });
            }),
        );

        vstack([
            font_block,
            mono_block,
            zero_row,
            liga_row,
            extra_tags_block,
            density_row,
            spacing_row,
            type_row,
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_tactile_controls(&self, resolved: &ThemeConfig) -> View {
        let elevation = self
            .controls
            .select_index("elevation", elevation_to_idx(resolved.elevation_style));
        let elev_row = select_row(
            "Elevation",
            &["Shadow", "Tonal", "Blur", "Flat"],
            &elevation,
            clone!([self => st], move |idx| {
                if let Ok(val) = serde_json::to_value(idx_to_elevation(idx)) {
                    st.edit_doc(|doc, _| doc.set_top_field("elevation_style", val));
                }
            }),
        );

        let feedback = self
            .controls
            .select_index("feedback", feedback_to_idx(resolved.interaction_feedback));
        let feedback_row = select_row(
            "Interaction Feedback",
            &["Tint", "Scale", "None"],
            &feedback,
            clone!([self => st], move |idx| {
                if let Ok(val) = serde_json::to_value(idx_to_feedback(idx)) {
                    st.edit_doc(|doc, _| doc.set_top_field("interaction_feedback", val));
                }
            }),
        );

        let separator = self
            .controls
            .select_index("separator", separator_to_idx(resolved.separator_style));
        let sep_row = select_row(
            "Separator Style",
            &["Full", "Inset", "None"],
            &separator,
            clone!([self => st], move |idx| {
                if let Ok(val) = serde_json::to_value(idx_to_separator(idx)) {
                    st.edit_doc(|doc, _| doc.set_top_field("separator_style", val));
                }
            }),
        );

        let text_field = self
            .controls
            .select_index("text_field", text_field_to_idx(resolved.text_field_variant));
        let field_row = select_row(
            "Text Field",
            &["Outlined", "Filled", "Underlined"],
            &text_field,
            clone!([self => st], move |idx| {
                if let Ok(val) = serde_json::to_value(idx_to_text_field(idx)) {
                    st.edit_doc(|doc, _| doc.set_top_field("text_field_variant", val));
                }
            }),
        );

        let button_order = self
            .controls
            .select_index("button_order", button_order_to_idx(resolved.button_order));
        let order_row = select_row_with_tip(
            "Dialog Button Order",
            Some(
                "Primary Trailing places Confirm on the right (macOS/web style); Primary Leading places Confirm on the left (Windows style).",
            ),
            &["Primary Trailing", "Primary Leading"],
            &button_order,
            clone!([self => st], move |idx| {
                if let Ok(val) = serde_json::to_value(idx_to_button_order(idx)) {
                    st.edit_doc(|doc, _| doc.set_top_field("button_order", val));
                }
            }),
        );

        let spring_duration = self.controls.number(
            "spring_duration",
            resolved.motion_profile.spring_duration.as_millis() as f32,
        );
        let dur_row = slider_num_row(
            "Spring Duration (ms)",
            &spring_duration,
            (80.0, 600.0),
            NON_NEGATIVE,
            10.0,
            0,
            clone!([self => st], move |ms| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field(
                        "motion_profile",
                        "spring_duration",
                        serde_json::json!(ms.round() as u64),
                    );
                });
            }),
        );

        let spring_bounce = self
            .controls
            .number("spring_bounce", resolved.motion_profile.spring_bounce);
        let bounce_row = slider_num_row(
            "Spring Bounce",
            &spring_bounce,
            (0.0, 0.6),
            SPRING_BOUNCE,
            0.02,
            2,
            clone!([self => st], move |b| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field(
                        "motion_profile",
                        "spring_bounce",
                        serde_json::json!(b),
                    );
                });
            }),
        );

        let motion_preset = |lbl: &str, profile: MotionProfile| -> View {
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st], move || {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_duration",
                            serde_json::json!(profile.spring_duration.as_millis() as u64),
                        );
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_bounce",
                            serde_json::json!(profile.spring_bounce),
                        );
                    });
                }))
                .build()
        };

        let motion_presets = hstack([
            motion_preset(
                "Crisp",
                MotionProfile::build(|m| {
                    m.spring_duration = Duration::from_millis(160);
                    m.spring_bounce = 0.05;
                }),
            ),
            motion_preset("Balanced", MotionProfile::default()),
            motion_preset(
                "Fluid",
                MotionProfile::build(|m| {
                    m.spring_duration = Duration::from_millis(360);
                    m.spring_bounce = 0.25;
                }),
            ),
        ])
        .gap(Space::Sm)
        .build();

        vstack([
            elev_row,
            feedback_row,
            sep_row,
            field_row,
            order_row,
            dur_row,
            bounce_row,
            motion_presets,
        ])
        .gap(Space::Sm)
        .build()
    }

    // ── Right Pane Tab 2: Semantic Tokens & Scales ──────────────────────────

    fn build_tokens_tab(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        vstack([
            disclosure_group(
                "Surface & Ink Matrix",
                &self.sec_surface_matrix,
                clone!([self => st, doc, resolved], move || {
                    st.build_surface_matrix(&doc, &resolved)
                }),
            )
            .build(),
            disclosure_group(
                "Interactive & Semantic",
                &self.sec_interactive,
                clone!([self => st, doc, resolved], move || {
                    st.build_interactive_tokens(&doc, &resolved)
                }),
            )
            .build(),
            disclosure_group(
                "Radii & Spacing Scales",
                &self.sec_scales,
                clone!([self => st, resolved], move || st.build_scale_tokens(&resolved)),
            )
            .build(),
            disclosure_group(
                "Focus Ring & Timing",
                &self.sec_focus_timing,
                clone!([self => st, resolved], move || {
                    st.build_focus_timing_tokens(&resolved)
                }),
            )
            .build(),
        ])
        .gap(Space::Sm)
        .padding(Space::Sm)
        .build()
        .fill_width()
    }

    fn build_surface_matrix(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let c = &resolved.colors;

        // Visual layered preview card showing inks directly on each surface
        let surface_card = |title: &str, bg: Color| -> View {
            let r_pri = contrast_ratio(c.text, bg);
            let r_sec = contrast_ratio(c.text_secondary, bg);
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .column()
                        .gap(Space::Px(2.0))
                        .padding(Space::Sm)
                        .background(bg)
                        .border(1.0, c.border)
                        .corner_radius(Radius::Md),
                )
                .children(vec![
                    hstack([
                        label(title)
                            .caption()
                            .weight(FontWeight::SemiBold)
                            .color(c.text)
                            .build(),
                        spacer().into(),
                        label(format!("{r_pri:.1}:1"))
                            .caption()
                            .color(c.text)
                            .build(),
                    ])
                    .build(),
                    hstack([
                        label("Secondary text")
                            .caption()
                            .color(c.text_secondary)
                            .build(),
                        spacer().into(),
                        label(format!("{r_sec:.1}:1"))
                            .caption()
                            .color(c.text_secondary)
                            .build(),
                    ])
                    .build(),
                    View::new().style(
                        Style::new()
                            .width_percent(100.0)
                            .height(1.0)
                            .background(c.divider),
                    ),
                ])
        };

        let matrix = vstack([
            surface_card("Background", c.background),
            surface_card("Surface", c.surface),
            surface_card("Elevated Surface", c.surface_elevated),
        ])
        .gap(Space::Xs)
        .build();

        let roles = [
            ThemeColorRole::Background,
            ThemeColorRole::Surface,
            ThemeColorRole::SurfaceElevated,
            ThemeColorRole::Text,
            ThemeColorRole::TextSecondary,
            ThemeColorRole::TextTertiary,
            ThemeColorRole::Border,
            ThemeColorRole::Divider,
        ];
        let mut rows = vec![matrix];
        for role in roles {
            rows.push(self.build_role_token_row(doc, resolved, role));
        }
        let _ = tc;
        vstack(rows).gap(Space::Xs).build()
    }

    fn build_interactive_tokens(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let roles = [
            ThemeColorRole::Primary,
            ThemeColorRole::Secondary,
            ThemeColorRole::Success,
            ThemeColorRole::Warning,
            ThemeColorRole::Error,
            ThemeColorRole::FocusRing,
            ThemeColorRole::Selection,
            ThemeColorRole::HoverOverlay,
            ThemeColorRole::PressOverlay,
            ThemeColorRole::Disabled,
            ThemeColorRole::RowStripe,
        ];
        let rows: Vec<View> = roles
            .into_iter()
            .map(|r| self.build_role_token_row(doc, resolved, r))
            .collect();
        vstack(rows).gap(Space::Xs).build()
    }

    fn build_role_token_row(
        &self,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        role: ThemeColorRole,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();

        let role_idx = ThemeColorRole::ALL
            .iter()
            .position(|&r| r == role)
            .unwrap_or(0);
        let overridden = doc.has_color_override(role);
        let pal_ref = doc.color_palette_ref(role).map(str::to_string);
        let consumers = ThemeConfig::role_consumers(role).len();
        let hex = format_color_hex(role.get(&resolved.colors));
        let is_highlighted = self.highlighted_role.get() == Some(role);

        let subtitle = match (&pal_ref, consumers) {
            (Some(r), n) if n > 0 => format!("{r} ({hex}) \u{00B7} {n} uses"),
            (Some(r), _) => format!("{r} ({hex})"),
            (None, n) if n > 0 => format!("{hex} \u{00B7} {n} uses"),
            (None, _) => hex,
        };

        let mut left_title = vec![label(role.label()).body().truncate().build()];
        if overridden {
            left_title.push(
                View::new().style(
                    Style::new()
                        .size(6.0, 6.0)
                        .corner_radius(Radius::Full)
                        .background(tc.primary)
                        .flex_shrink(0.0),
                ),
            );
        }

        let label_col = vstack([
            hstack(left_title).gap(Space::Xs).build(),
            label(subtitle)
                .caption()
                .color(if pal_ref.is_some() {
                    tc.primary
                } else {
                    tc.text_tertiary
                })
                .build(),
        ])
        .gap(Space::None)
        .build()
        .flex_fill();

        let role_swatch = self
            .controls
            .swatch(&format!("role:{role:?}"), role.get(&resolved.colors));
        let swatch = color_swatch(&role_swatch)
            .label(role.label())
            .on_change(clone!([self => st], move |color| {
                st.edit_doc(|d, _| d.set_color_override(role, color));
            }))
            .build();

        let mut items = vec![label_col];
        if !doc.palette.is_empty() {
            let pal_keys: Vec<String> = doc.palette.keys().cloned().collect();
            let pal_tip = match &pal_ref {
                Some(r) => {
                    format!("Linked to saved color {r} — click to cycle saved colors or unlink")
                }
                None => "Link this color role to a named saved color".to_string(),
            };
            let link_btn =
                widgets::icon_button(lumina_ui::WidgetIcons::builtin().link, pal_tip.clone())
                    .size(13.0)
                    .color(if pal_ref.is_some() {
                        tc.primary
                    } else {
                        tc.text_secondary
                    })
                    .on_click(clone!([self => st, pal_ref => cur_ref], move || {
                        let next_key = match cur_ref.as_deref() {
                            None => pal_keys.first().cloned(),
                            Some(cur) => {
                                let idx = pal_keys.iter().position(|k| k == cur);
                                match idx {
                                    Some(i) => pal_keys.get(i + 1).cloned(),
                                    None => pal_keys.first().cloned(),
                                }
                            }
                        };
                        st.edit_doc(|d, _| match next_key.as_deref() {
                            Some(k) => d.set_color_palette_ref(role, k),
                            None => d.clear_color_override(role),
                        });
                    }))
                    .build()
                    .key(format!("theme-palette-ref-{role_idx}"));
            items.push(
                Tooltip::new(pal_tip)
                    .key(format!("theme-palette-ref-tip-{role_idx}"))
                    .trigger(link_btn)
                    .build()
                    .no_shrink(),
            );
        }
        items.push(swatch);
        if overridden {
            items.push(
                Tooltip::new(format!("Reset {} to derived value", role.label()))
                    .trigger(
                        widgets::icon_button(
                            lumina_ui::WidgetIcons::builtin().undo,
                            format!("Reset {} to derived value", role.label()),
                        )
                        .size(13.0)
                        .color(tc.text_secondary)
                        .on_click(clone!([self => st], move || {
                            st.edit_doc(|d, _| d.clear_color_override(role));
                        }))
                        .build(),
                    )
                    .build()
                    .no_shrink(),
            );
        }

        hstack(items)
            .gap(Space::Xs)
            .padding_edges(Space::Px(2.0), Space::Xs, Space::Px(2.0), Space::Xs)
            .build()
            .with_style(move |s| {
                if is_highlighted {
                    s.background(tc.selection).corner_radius(Radius::Sm)
                } else {
                    s
                }
            })
            .on_mouse_enter(clone!([self.highlighted_role => hl], move |_| {
                hl.set(Some(role));
                lumina::EventResult::Propagate
            }))
            .on_mouse_leave(clone!([self.highlighted_role => hl], move |_| {
                if hl.get_untracked() == Some(role) {
                    hl.set(None);
                }
                lumina::EventResult::Propagate
            }))
            .on_context_menu(clone!([self => st], move |e: &PointerEvent| {
                st.ctx_target.set(Some(ThemeCtxTarget::RoleToken(role)));
                st.ctx_position.set((e.x, e.y));
                st.ctx_visible.set(true);
                EventResult::Consume
            }))
    }

    fn build_scale_tokens(&self, resolved: &ThemeConfig) -> View {
        let num_field = |title: &str,
                         section: &'static str,
                         field: &'static str,
                         key: &str,
                         value: f32,
                         max: f32| {
            let state = self.controls.number(key, value);
            slider_num_row(
                title,
                &state,
                (0.0, max),
                NON_NEGATIVE,
                1.0,
                0,
                clone!([self => st], move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(section, field, serde_json::json!(v));
                    });
                }),
            )
        };

        vstack([
            num_field(
                "Radius SM",
                "radii",
                "sm",
                "radius_sm",
                resolved.radii.sm,
                24.0,
            ),
            num_field(
                "Radius MD",
                "radii",
                "md",
                "radius_md",
                resolved.radii.md,
                32.0,
            ),
            num_field(
                "Radius LG",
                "radii",
                "lg",
                "radius_lg",
                resolved.radii.lg,
                40.0,
            ),
            num_field(
                "Radius XL",
                "radii",
                "xl",
                "radius_xl",
                resolved.radii.xl,
                48.0,
            ),
            divider().build(),
            num_field(
                "Space XS",
                "spacing",
                "xs",
                "space_xs",
                resolved.spacing.xs,
                16.0,
            ),
            num_field(
                "Space SM",
                "spacing",
                "sm",
                "space_sm",
                resolved.spacing.sm,
                24.0,
            ),
            num_field(
                "Space MD",
                "spacing",
                "md",
                "space_md",
                resolved.spacing.md,
                32.0,
            ),
            num_field(
                "Space LG",
                "spacing",
                "lg",
                "space_lg",
                resolved.spacing.lg,
                48.0,
            ),
            num_field(
                "Space XL",
                "spacing",
                "xl",
                "space_xl",
                resolved.spacing.xl,
                64.0,
            ),
            num_field(
                "Space XXL",
                "spacing",
                "xxl",
                "space_xxl",
                resolved.spacing.xxl,
                80.0,
            ),
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_focus_timing_tokens(&self, resolved: &ThemeConfig) -> View {
        let focus_width = self
            .controls
            .number("focus_width", resolved.focus_ring.width);
        let fw = slider_num_row(
            "Focus Ring Width",
            &focus_width,
            (1.0, 5.0),
            NON_NEGATIVE,
            0.5,
            1,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field("focus_ring", "width", serde_json::json!(v));
                });
            }),
        );
        let focus_offset = self
            .controls
            .number("focus_offset", resolved.focus_ring.offset);
        let fo = slider_num_row(
            "Focus Ring Offset",
            &focus_offset,
            (0.0, 6.0),
            NON_NEGATIVE,
            0.5,
            1,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field("focus_ring", "offset", serde_json::json!(v));
                });
            }),
        );
        let timing_fast = self
            .controls
            .number("timing_fast", resolved.timing.fast.as_millis() as f32);
        let tf = slider_num_row(
            "Fast Timing (ms)",
            &timing_fast,
            (20.0, 300.0),
            NON_NEGATIVE,
            10.0,
            0,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field("timing", "fast", serde_json::json!(v.round() as u64));
                });
            }),
        );
        let timing_normal = self
            .controls
            .number("timing_normal", resolved.timing.normal.as_millis() as f32);
        let tn = slider_num_row(
            "Normal Timing (ms)",
            &timing_normal,
            (50.0, 600.0),
            NON_NEGATIVE,
            10.0,
            0,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field(
                        "timing",
                        "normal",
                        serde_json::json!(v.round() as u64),
                    );
                });
            }),
        );
        let timing_tooltip = self.controls.number(
            "timing_tooltip",
            resolved.timing.tooltip_delay.as_millis() as f32,
        );
        let tt = slider_num_row(
            "Tooltip Delay (ms)",
            &timing_tooltip,
            (0.0, 1500.0),
            NON_NEGATIVE,
            50.0,
            0,
            clone!([self => st], move |v| {
                st.edit_doc(|doc, _| {
                    doc.set_nested_field(
                        "timing",
                        "tooltip_delay",
                        serde_json::json!(v.round() as u64),
                    );
                });
            }),
        );

        vstack([fw, fo, divider().build(), tf, tn, tt])
            .gap(Space::Sm)
            .build()
    }

    // ── Right Pane Tab 3: Targeted Widget Sub-Theme Overrides ───────────────

    fn build_widgets_tab(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
    ) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();

        let section = self.selected_widget.get();
        let modified_only = self.widgets_modified_only.get();
        let section_labels: Vec<&str> = WidgetSection::ALL.iter().map(|s| s.label()).collect();
        let section_overrides = doc.section_override_count(section);

        let widget_section_state = self
            .controls
            .select_index("widget_section", section.index());
        let picker = select_row(
            "Widget Sub-Theme",
            &section_labels,
            &widget_section_state,
            clone!([self.selected_widget => sig], move |idx| {
                sig.set(WidgetSection::from_index(idx))
            }),
        );

        let mut header_items = vec![
            badge(section.category().label())
                .variant(BadgeVariant::Default)
                .build(),
            label(if section_overrides > 0 {
                format!("{section_overrides} overridden")
            } else {
                "All derived".to_string()
            })
            .caption()
            .build(),
            spacer().into(),
        ];
        if section_overrides > 0 {
            header_items.push(
                widgets::button("Reset Section")
                    .variant(ButtonVariant::Ghost)
                    .on_click(clone!([self => st], move || {
                        st.edit_doc(|d, _| d.clear_section_overrides(section));
                    }))
                    .build(),
            );
        }
        let section_header = hstack(header_items).gap(Space::Xs).build();

        let filter_toggle = toggle_row(
            "Modified only",
            &self.widgets_modified_only,
            clone!([self.widgets_modified_only => sig], move |v| sig.set(v)),
        );

        let mut rows: Vec<View> = vec![picker, section_header, filter_toggle, divider().build()];

        // Optical material binding for Panel / Menu / Tooltip
        if section.supports_material() {
            let mat_names: Vec<String> = project.materials.keys().cloned().collect();
            let mut mat_options: Vec<String> = vec!["None (flat / theme blur)".to_string()];
            mat_options.extend(mat_names.iter().cloned());
            let mat_opt_refs: Vec<&str> = mat_options.iter().map(String::as_str).collect();
            let bound_name = doc.bound_widget_material(section).map(str::to_string);
            let mat_idx = bound_name
                .as_deref()
                .and_then(|bound| mat_names.iter().position(|n| n == bound))
                .map_or(0, |i| i + 1);
            let widget_material_state = self.controls.select_index("widget_material", mat_idx);

            let mat_picker = select_row(
                "Optical Material",
                &mat_opt_refs,
                &widget_material_state,
                clone!(
                    [self => st, mat_names => names, project.materials => proj_mats],
                    move |idx| {
                        let chosen = if idx == 0 {
                            None
                        } else {
                            names.get(idx - 1).map(String::as_str)
                        };
                        st.edit_doc(|d, _| d.bind_widget_material(section, chosen, &proj_mats));
                    }
                ),
            );
            rows.push(mat_picker);

            if let Some(bound) = bound_name {
                rows.push(
                    widgets::button(format!("Edit \u{201C}{bound}\u{201D} in Materials"))
                        .icon(lumina_ui::WidgetIcons::builtin().external_link)
                        .variant(ButtonVariant::Secondary)
                        .on_click(clone!([self.on_edit_material => on_edit], move || {
                            if let Some(ref cb) = on_edit {
                                cb(&bound);
                            }
                        }))
                        .build(),
                );
            } else if mat_names.is_empty() {
                rows.push(
                    label("Create named optical materials in the Materials workspace to bind them here.").caption().tertiary()
                        .build(),
                );
            }
            rows.push(divider().build());
        }

        // Editable color & numeric sub-theme fields
        let specs = widget_section_specs(section, resolved);
        let mut rendered_any = false;

        for spec in specs {
            let field = spec.field;
            let overridden = doc.has_widget_field(section, field);
            match spec.kind {
                WidgetFieldKind::Color(col) => {
                    if modified_only && !overridden {
                        continue;
                    }
                    let swatch_state = self
                        .controls
                        .swatch(&format!("widget_color:{section:?}:{field}"), col);
                    rendered_any = true;
                    let mut title_parts = vec![
                        label(spec.label)
                            .body()
                            .color(if overridden {
                                tc.text
                            } else {
                                tc.text_secondary
                            })
                            .truncate()
                            .build(),
                    ];
                    if overridden {
                        title_parts.push(
                            View::new().style(
                                Style::new()
                                    .size(6.0, 6.0)
                                    .corner_radius(Radius::Full)
                                    .background(tc.primary)
                                    .flex_shrink(0.0),
                            ),
                        );
                    }
                    let lbl_col = vstack([
                        hstack(title_parts).gap(Space::Xs).build(),
                        label(format_color_hex(col)).caption().tertiary().build(),
                    ])
                    .gap(Space::None)
                    .build()
                    .flex_fill();

                    let sw = color_swatch(&swatch_state)
                        .label(spec.label)
                        .on_change(clone!([self => st], move |c| {
                            st.edit_doc(|d, _| d.set_widget_color(section, field, c));
                        }))
                        .build();

                    let mut row_items = vec![lbl_col, sw];
                    if overridden {
                        row_items.push(
                            Tooltip::new(format!("Reset {} to theme default", spec.label))
                                .trigger(
                                    widgets::icon_button(
                                        lumina_ui::WidgetIcons::builtin().undo,
                                        format!("Reset {} to theme default", spec.label),
                                    )
                                    .size(13.0)
                                    .color(tc.text_secondary)
                                    .on_click(clone!([self => st], move || {
                                        st.edit_doc(|d, _| d.clear_widget_field(section, field));
                                    }))
                                    .build(),
                                )
                                .build()
                                .no_shrink(),
                        );
                    }
                    rows.push(hstack(row_items).gap(Space::Xs).build());
                }
                WidgetFieldKind::Number {
                    value,
                    min,
                    max,
                    bounds,
                    step,
                    precision,
                } => {
                    if modified_only && !overridden {
                        continue;
                    }
                    let num_state = self
                        .controls
                        .number(&format!("widget_num:{section:?}:{field}"), value);
                    rendered_any = true;
                    let control = slider_num_row(
                        spec.label,
                        &num_state,
                        (min, max),
                        bounds,
                        step,
                        precision,
                        clone!([self => st], move |v| {
                            st.edit_doc(|d, _| d.set_widget_f32(section, field, v));
                        }),
                    );
                    if overridden {
                        rows.push(
                            hstack([
                                control.flex_fill(),
                                Tooltip::new(format!("Reset {} to theme default", spec.label))
                                    .trigger(
                                        widgets::icon_button(
                                            lumina_ui::WidgetIcons::builtin().undo,
                                            format!("Reset {} to theme default", spec.label),
                                        )
                                        .size(13.0)
                                        .color(tc.text_secondary)
                                        .on_click(clone!([self => st], move || {
                                            st.edit_doc(|d, _| d.clear_widget_field(section, field));
                                        }))
                                        .build(),
                                    )
                                    .build()
                                    .no_shrink(),
                            ])
                            .gap(Space::Xs)
                            .build(),
                        );
                    } else {
                        rows.push(control);
                    }
                }
                WidgetFieldKind::Choice { selected, options } => {
                    if modified_only && !overridden {
                        continue;
                    }
                    let sel_state = self
                        .controls
                        .select_index(&format!("widget_choice:{section:?}:{field}"), selected);
                    let labels: Vec<&str> = options.iter().map(|(_, lbl)| *lbl).collect();
                    rendered_any = true;
                    let control = select_row(
                        spec.label,
                        &labels,
                        &sel_state,
                        clone!([self => st], move |idx| {
                            if let Some(&(serialized, _)) = options.get(idx) {
                                st.edit_doc(|d, _| d.set_widget_str(section, field, serialized));
                            }
                        }),
                    );
                    if overridden {
                        rows.push(
                            hstack([
                                control.flex_fill(),
                                Tooltip::new(format!("Reset {} to theme default", spec.label))
                                    .trigger(
                                        widgets::icon_button(
                                            lumina_ui::WidgetIcons::builtin().undo,
                                            format!("Reset {} to theme default", spec.label),
                                        )
                                        .size(13.0)
                                        .color(tc.text_secondary)
                                        .on_click(clone!([self => st], move || {
                                            st.edit_doc(|d, _| d.clear_widget_field(section, field));
                                        }))
                                        .build(),
                                    )
                                    .build()
                                    .no_shrink(),
                            ])
                            .gap(Space::Xs)
                            .build(),
                        );
                    } else {
                        rows.push(control);
                    }
                }
            }
        }

        if modified_only && !rendered_any {
            rows.push(
                label(format!(
                    "No explicit overrides on {} \u{2014} every field currently inherits from DNA / Tokens.",
                    section.label()
                )).caption()
                .build(),
            );
        }

        vstack(rows)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .key("theme-widgets-tab")
            .fill_width()
    }
}
