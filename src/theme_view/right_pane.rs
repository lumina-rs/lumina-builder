//! Right pane of the Theme Editor: provenance banner, contrast health header, and DNA/Tokens/Widgets tabs.

use std::time::Duration;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, PointerEvent, Radius, Role, Space,
    Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, BadgeVariant, ButtonVariant, ControlSize, IconSource, NumberInputState, badge,
    collapsible, color_swatch, disclosure_group, icon, scroll_view, tabs, text_input,
    with_control_size,
};
use lumina_ui::{MotionProfile, Oklch, ThemeColorRole, ThemeConfig, ThemePolarity, contrast_ratio};

use crate::description::{Project, ThemeFileFormat};
use crate::theme_editor::{
    ContrastAudit, ThemeDocument, ThemePole, WidgetFieldKind, WidgetSection, format_color_hex,
    widget_section_specs,
};
use crate::validation::{Bounds, NON_NEGATIVE, SPRING_BOUNCE};

use super::helpers::{
    idx_to_button_order, idx_to_control_shape, idx_to_density, idx_to_elevation, idx_to_feedback,
    idx_to_separator, idx_to_text_field, select_row, slider_num_row, swatch_row, toggle_row,
};
use super::{ThemeCtxTarget, ThemeViewState};

impl ThemeViewState {
    // ── Right Pane: Contrast Header + Provenance + DNA / Tokens / Widgets ───

    pub(super) fn build_right_pane(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_right_pane_inner(project, doc, resolved, audit, is_adaptive, active_pole)
        })
    }

    fn build_right_pane_inner(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        resolved: &ThemeConfig,
        audit: &ContrastAudit,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let contrast_header = self.build_contrast_header(audit);
        let provenance_banner = self.build_provenance_banner();

        let tab_bar = tabs(&["DNA", "Tokens", "Widgets"], &self.right_tab)
            .build()
            .with_style(|s| s.flex_shrink(0.0));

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
            .build()
            .on_click({
                let st = self.clone();
                move || st.copy_source()
            })
            .with_style(|s| s.flex_grow(1.0));
        #[cfg(not(target_arch = "wasm32"))]
        let footer_btns = vec![
            copy_btn,
            widgets::button("Export\u{2026}")
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click({
                    let st = self.clone();
                    move || st.export_file()
                }),
        ];
        #[cfg(target_arch = "wasm32")]
        let footer_btns = vec![copy_btn];
        let footer = hstack(footer_btns)
            .gap(Space::Md)
            .align(AlignItems::Center)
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
        let caption = chrome.text_style(TextTier::Caption);
        let consumers = ThemeConfig::role_consumers(role).len();

        let tab_tok = self.right_tab.clone();
        let hl_tok = self.highlighted_role.clone();
        let tab_w = self.right_tab.clone();
        let sel_w = self.selected_widget.clone();
        let dismiss = self.inspected_target.clone();
        let hl_clear = self.highlighted_role.clone();

        Some(
            vstack([
                hstack([
                    label(format!(
                        "{} \u{00B7} {} ({consumers} slots)",
                        widget.label(),
                        role.label()
                    ))
                    .typography(caption)
                    .weight(FontWeight::SemiBold)
                    .color(tc.text)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().close,
                        "Dismiss token provenance",
                    )
                    .size(12.0)
                    .color(tc.text_secondary)
                    .build()
                    .on_click(move || {
                        dismiss.set(None);
                        hl_clear.set(None);
                    }),
                ])
                .align(AlignItems::Center)
                .build(),
                hstack([
                    widgets::button("Edit Token")
                        .variant(ButtonVariant::Secondary)
                        .build()
                        .on_click(move || {
                            tab_tok.set(1);
                            hl_tok.set(Some(role));
                        }),
                    widgets::button(format!("Override {}", widget.label()))
                        .variant(ButtonVariant::Secondary)
                        .build()
                        .on_click(move || {
                            sel_w.set(widget);
                            tab_w.set(2);
                        }),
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

    fn build_contrast_header(&self, audit: &ContrastAudit) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let expanded = self.contrast_expanded.get();

        let passing = audit.passing_count();
        let total = audit.total_count();
        let all_ok = audit.all_pass();
        let dot_color = if all_ok { tc.success } else { tc.warning };
        let summary_text = if all_ok {
            format!("Contrast {passing}/{total} AA \u{2713}")
        } else {
            let fails = total - passing;
            format!(
                "Contrast {passing}/{total} \u{00B7} {fails} warning{}",
                if fails == 1 { "" } else { "s" }
            )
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
            label(summary_text)
                .typography(caption)
                .weight(FontWeight::SemiBold)
                .color(tc.text)
                .build()
                .with_style(|s| s.flex_grow(1.0)),
            chevron,
        ])
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .padding_edges(Space::Sm, Space::Md, Space::Sm, Space::Md)
        .build()
        .with_style(|s| s.width_percent(100.0).cursor(CursorStyle::Pointer))
        .hover_style(StyleOverride::new().background(tc.hover_overlay))
        .role(Role::Button)
        .label("Toggle contrast health report")
        .a11y_expanded(expanded)
        .on_click({
            let sig = self.contrast_expanded.clone();
            move || sig.set(!sig.get_untracked())
        });

        let mut audit_rows: Vec<View> = Vec::with_capacity(audit.checks.len());
        for (idx, check) in audit.checks.iter().enumerate() {
            let chip_view = View::new()
                .style(
                    Style::new()
                        .size(22.0, 16.0)
                        .center()
                        .background(check.bg)
                        .border(0.75, tc.border)
                        .corner_radius(Radius::Sm)
                        .flex_shrink(0.0),
                )
                .child(label("Aa").typography(caption).color(check.fg).build());

            let ratio_color = if check.passes { tc.success } else { tc.error };
            let mut row_items = vec![
                chip_view,
                label(check.label)
                    .typography(caption)
                    .color(tc.text)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                label(format!("{:.1}:1 {}", check.ratio, check.status_label()))
                    .typography(caption)
                    .color(ratio_color)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0)),
            ];

            if !check.passes {
                let st_fix = self.clone();
                let audit_clone = audit.clone();
                let fix_tip = check.fix_summary();
                let fix_btn = widgets::button("Fix")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .label(&fix_tip)
                    .on_click(move || {
                        st_fix.edit_doc(|doc, _| {
                            audit_clone.auto_fix(doc, idx);
                        });
                    });
                row_items.push(Tooltip::new(fix_tip).trigger(fix_btn).build());
            }

            audit_rows.push(
                hstack(row_items)
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .padding_edges(Space::Px(2.0), Space::Md, Space::Px(2.0), Space::Md)
                    .build(),
            );
        }

        let audit_body = vstack(audit_rows)
            .gap(Space::Px(2.0))
            .padding_edges(Space::Px(0.0), Space::Px(0.0), Space::Sm, Space::Px(0.0))
            .build()
            .with_style(|s| s.width_percent(100.0));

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
        _doc: &ThemeDocument,
        resolved: &ThemeConfig,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let mut sections: Vec<View> = Vec::new();

        // 1. Polarity & Neutrals
        let st_pol = self.clone();
        let accent_hue = Oklch::from_color(resolved.colors.primary).h;
        sections.push(
            disclosure_group("Polarity & Neutrals", &self.sec_polarity, move || {
                st_pol.build_polarity_controls(accent_hue, is_adaptive, active_pole)
            })
            .build(),
        );

        // 2. Accent & Semantics
        let st_acc = self.clone();
        sections.push(
            disclosure_group("Accent & Semantics", &self.sec_accent, move || {
                st_acc.build_accent_controls()
            })
            .build(),
        );

        // 3. Geometry
        let st_geo = self.clone();
        sections.push(
            disclosure_group("Geometry", &self.sec_geometry, move || {
                st_geo.build_geometry_controls()
            })
            .build(),
        );

        // 4. Rhythm & Typography
        let st_rhy = self.clone();
        sections.push(
            disclosure_group("Rhythm & Typography", &self.sec_rhythm, move || {
                st_rhy.build_rhythm_controls()
            })
            .build(),
        );

        // 5. Tactile & Motion
        let st_tac = self.clone();
        sections.push(
            disclosure_group("Tactile & Motion", &self.sec_tactile, move || {
                st_tac.build_tactile_controls()
            })
            .build(),
        );

        vstack(sections)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0))
    }

    fn build_polarity_controls(
        &self,
        accent_hue: f32,
        is_adaptive: bool,
        active_pole: ThemePole,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let dark_toggle = if is_adaptive {
            let pole_badge = match active_pole {
                ThemePole::Light => "Light pole",
                ThemePole::Dark => "Dark pole",
            };
            vstack([
                hstack([
                    label("Surface polarity")
                        .typography(caption)
                        .color(tc.text)
                        .build()
                        .with_style(|s| s.flex_grow(1.0)),
                    badge(pole_badge).variant(BadgeVariant::Default).build(),
                ])
                .align(AlignItems::Center)
                .build(),
                label("Controlled by the Light / Dark pole selector in Follow OS mode.")
                    .typography(caption)
                    .color(tc.text_tertiary)
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build()
        } else {
            toggle_row("Dark surface", &self.controls.is_dark, {
                let st = self.clone();
                move |dark| {
                    st.edit_doc(|doc, res| {
                        let seed = doc.ensure_seed(res);
                        seed.polarity = if dark {
                            ThemePolarity::Dark
                        } else {
                            ThemePolarity::Light
                        };
                    });
                }
            })
        };

        let preset_btn = |lbl: &str, hue: f32, chroma: f32| -> View {
            let st = self.clone();
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click(move || {
                    st.edit_doc(|doc, res| {
                        let seed = doc.ensure_seed(res);
                        seed.neutral_hue = hue;
                        seed.neutral_chroma = chroma;
                    });
                })
        };

        let presets = vstack([
            label("Neutral temperature")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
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

        let hue_row = slider_num_row(
            "Neutral Hue (\u{00B0})",
            &self.controls.neutral_hue,
            (0.0, 360.0),
            Bounds::new(0.0, 360.0),
            5.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).neutral_hue = v;
                    });
                }
            },
        );

        let chroma_row = slider_num_row(
            "Neutral Chroma",
            &self.controls.neutral_chroma,
            (0.0, 0.04),
            Bounds::new(0.0, 0.04),
            0.001,
            3,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).neutral_chroma = v;
                    });
                }
            },
        );

        let depth_row = slider_num_row(
            "Surface Depth",
            &self.controls.surface_contrast,
            (0.5, 2.0),
            Bounds::new(0.5, 2.0),
            0.05,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).surface_contrast = v;
                    });
                }
            },
        );

        vstack([dark_toggle, presets, hue_row, chroma_row, depth_row])
            .gap(Space::Sm)
            .build()
    }

    fn build_accent_controls(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let accent_row = swatch_row("Primary Accent", &self.controls.swatch_accent, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).accent = c;
                    doc.clear_color_override(ThemeColorRole::Primary);
                });
            }
        });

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
                let st = self.clone();
                View::new()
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
                    .on_click(move || {
                        st.edit_doc(|doc, res| {
                            doc.ensure_seed(res).accent = c;
                            doc.clear_color_override(ThemeColorRole::Primary);
                        });
                    })
            })
            .collect();

        let auto_harm = toggle_row("Auto-harmonize semantics", &self.controls.auto_harmonize, {
            let st = self.clone();
            move |auto_on| {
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
            }
        });

        let succ_row = swatch_row("Success", &self.controls.swatch_success, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).success = Some(c);
                    doc.clear_color_override(ThemeColorRole::Success);
                });
            }
        });

        let warn_row = swatch_row("Warning", &self.controls.swatch_warning, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).warning = Some(c);
                    doc.clear_color_override(ThemeColorRole::Warning);
                });
            }
        });

        let err_row = swatch_row("Error", &self.controls.swatch_error, {
            let st = self.clone();
            move |c| {
                st.edit_doc(|doc, res| {
                    doc.ensure_seed(res).error = Some(c);
                    doc.clear_color_override(ThemeColorRole::Error);
                });
            }
        });

        vstack([
            accent_row,
            hstack([
                label("Swatches")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
                spacer().into(),
                hstack(dots).gap(Space::Xs).build(),
            ])
            .align(AlignItems::Center)
            .build(),
            auto_harm,
            succ_row,
            warn_row,
            err_row,
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_geometry_controls(&self) -> View {
        let shape_row = select_row(
            "Control Shape",
            &["Rounded", "Pill", "Sharp", "Squircle"],
            &self.controls.control_shape_idx,
            &self.controls.control_shape_open,
            {
                let st = self.clone();
                move |idx| {
                    let shape = idx_to_control_shape(idx);
                    if let Ok(val) = serde_json::to_value(shape) {
                        st.edit_doc(|doc, _| doc.set_top_field("control_shape", val));
                    }
                }
            },
        );

        let radius_row = slider_num_row(
            "Corner Radius Scale",
            &self.controls.radius_scale,
            (0.0, 2.5),
            Bounds::new(0.0, 2.5),
            0.05,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).radius_scale = v;
                    });
                }
            },
        );

        vstack([shape_row, radius_row]).gap(Space::Sm).build()
    }

    fn build_rhythm_controls(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);

        let font_block = vstack([
            label("Font Family (empty = Inter)")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            text_input(&self.controls.font_family)
                .placeholder("System (Inter)")
                .on_change({
                    let st = self.clone();
                    move |text| {
                        let trimmed = text.trim().to_string();
                        st.edit_doc(|doc, _| {
                            doc.font_family = if trimmed.is_empty() {
                                None
                            } else {
                                Some(trimmed)
                            };
                        });
                    }
                })
                .build()
                .with_style(|s| s.width_percent(100.0)),
        ])
        .gap(Space::Px(2.0))
        .build();

        let density_row = select_row(
            "Density",
            &["Compact", "Standard", "Comfortable"],
            &self.controls.density_idx,
            &self.controls.density_open,
            {
                let st = self.clone();
                move |idx| {
                    let density = idx_to_density(idx);
                    if let Ok(val) = serde_json::to_value(density) {
                        st.edit_doc(|doc, _| doc.set_top_field("density", val));
                    }
                }
            },
        );

        let spacing_row = slider_num_row(
            "Spacing Scale",
            &self.controls.spacing_scale,
            (0.75, 1.5),
            Bounds::new(0.75, 1.5),
            0.02,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).spacing_scale = v;
                    });
                }
            },
        );

        let type_row = slider_num_row(
            "Type Scale",
            &self.controls.type_scale_factor,
            (0.8, 1.35),
            Bounds::new(0.8, 1.35),
            0.02,
            2,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, res| {
                        doc.ensure_seed(res).type_scale_factor = v;
                    });
                }
            },
        );

        vstack([font_block, density_row, spacing_row, type_row])
            .gap(Space::Sm)
            .build()
    }

    fn build_tactile_controls(&self) -> View {
        let elev_row = select_row(
            "Elevation",
            &["Shadow", "Tonal", "Blur", "Flat"],
            &self.controls.elevation_idx,
            &self.controls.elevation_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_elevation(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("elevation_style", val));
                    }
                }
            },
        );

        let feedback_row = select_row(
            "Interaction Feedback",
            &["Tint", "Scale", "None"],
            &self.controls.feedback_idx,
            &self.controls.feedback_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_feedback(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("interaction_feedback", val));
                    }
                }
            },
        );

        let sep_row = select_row(
            "Separator Style",
            &["Full", "Inset", "None"],
            &self.controls.separator_idx,
            &self.controls.separator_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_separator(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("separator_style", val));
                    }
                }
            },
        );

        let field_row = select_row(
            "Text Field",
            &["Outlined", "Filled", "Underlined"],
            &self.controls.text_field_idx,
            &self.controls.text_field_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_text_field(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("text_field_variant", val));
                    }
                }
            },
        );

        let order_row = select_row(
            "Dialog Button Order",
            &["Primary Trailing", "Primary Leading"],
            &self.controls.button_order_idx,
            &self.controls.button_order_open,
            {
                let st = self.clone();
                move |idx| {
                    if let Ok(val) = serde_json::to_value(idx_to_button_order(idx)) {
                        st.edit_doc(|doc, _| doc.set_top_field("button_order", val));
                    }
                }
            },
        );

        let dur_row = slider_num_row(
            "Spring Duration (ms)",
            &self.controls.spring_duration,
            (80.0, 600.0),
            NON_NEGATIVE,
            10.0,
            0,
            {
                let st = self.clone();
                move |ms| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_duration",
                            serde_json::json!(ms.round() as u64),
                        );
                    });
                }
            },
        );

        let bounce_row = slider_num_row(
            "Spring Bounce",
            &self.controls.spring_bounce,
            (0.0, 0.6),
            SPRING_BOUNCE,
            0.02,
            2,
            {
                let st = self.clone();
                move |b| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "motion_profile",
                            "spring_bounce",
                            serde_json::json!(b),
                        );
                    });
                }
            },
        );

        let motion_preset = |lbl: &str, profile: MotionProfile| -> View {
            let st = self.clone();
            widgets::button(lbl)
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click(move || {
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
                })
        };

        let motion_presets = hstack([
            motion_preset(
                "Crisp",
                MotionProfile {
                    spring_duration: Duration::from_millis(160),
                    spring_bounce: 0.05,
                },
            ),
            motion_preset("Balanced", MotionProfile::default()),
            motion_preset(
                "Fluid",
                MotionProfile {
                    spring_duration: Duration::from_millis(360),
                    spring_bounce: 0.25,
                },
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
        let doc_surf = doc.clone();
        let res_surf = resolved.clone();
        let st_surf = self.clone();

        let doc_int = doc.clone();
        let res_int = resolved.clone();
        let st_int = self.clone();

        let st_sc = self.clone();
        let st_ft = self.clone();

        vstack([
            disclosure_group(
                "Surface & Ink Matrix",
                &self.sec_surface_matrix,
                move || st_surf.build_surface_matrix(&doc_surf, &res_surf),
            )
            .build(),
            disclosure_group("Interactive & Semantic", &self.sec_interactive, move || {
                st_int.build_interactive_tokens(&doc_int, &res_int)
            })
            .build(),
            disclosure_group("Radii & Spacing Scales", &self.sec_scales, move || {
                st_sc.build_scale_tokens()
            })
            .build(),
            disclosure_group("Focus Ring & Timing", &self.sec_focus_timing, move || {
                st_ft.build_focus_timing_tokens()
            })
            .build(),
        ])
        .gap(Space::Sm)
        .padding(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0))
    }

    fn build_surface_matrix(&self, doc: &ThemeDocument, resolved: &ThemeConfig) -> View {
        let chrome = ThemeContext::current_theme();
        let tc = chrome.colors();
        let caption = chrome.text_style(TextTier::Caption);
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
                            .typography(caption)
                            .weight(FontWeight::SemiBold)
                            .color(c.text)
                            .build(),
                        spacer().into(),
                        label(format!("{r_pri:.1}:1"))
                            .typography(caption)
                            .color(c.text)
                            .build(),
                    ])
                    .align(AlignItems::Center)
                    .build(),
                    hstack([
                        label("Secondary text")
                            .typography(caption)
                            .color(c.text_secondary)
                            .build(),
                        spacer().into(),
                        label(format!("{r_sec:.1}:1"))
                            .typography(caption)
                            .color(c.text_secondary)
                            .build(),
                    ])
                    .align(AlignItems::Center)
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
        let caption = chrome.text_style(TextTier::Caption);
        let body = chrome.text_style(TextTier::Body);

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
            (Some(r), n) if n > 0 => format!("${r} ({hex}) \u{00B7} {n} slots"),
            (Some(r), _) => format!("${r} ({hex})"),
            (None, n) if n > 0 => format!("{hex} \u{00B7} {n} slots"),
            (None, _) => hex,
        };

        let mut left_title = vec![
            label(role.label())
                .typography(body)
                .color(tc.text)
                .truncate()
                .build(),
        ];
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
            hstack(left_title)
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            label(subtitle)
                .typography(caption)
                .color(if pal_ref.is_some() {
                    tc.primary
                } else {
                    tc.text_tertiary
                })
                .build(),
        ])
        .gap(Space::None)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let swatch = color_swatch(&self.controls.role_swatches[role_idx])
            .label(role.label())
            .on_change({
                let st = self.clone();
                move |color| {
                    st.edit_doc(|d, _| d.set_color_override(role, color));
                }
            })
            .build();

        let mut items = vec![label_col];
        if !doc.palette.is_empty() {
            let pal_keys: Vec<String> = doc.palette.keys().cloned().collect();
            let cur_ref = pal_ref.clone();
            let st_pal = self.clone();
            items.push(
                widgets::button(if cur_ref.is_some() { "$*" } else { "$" })
                    .key(format!("theme-palette-ref-{role_idx}"))
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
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
                        st_pal.edit_doc(|d, _| match next_key.as_deref() {
                            Some(k) => d.set_color_palette_ref(role, k),
                            None => d.clear_color_override(role),
                        });
                    }),
            );
        }
        items.push(swatch);
        if overridden {
            let st_rst = self.clone();
            items.push(
                widgets::button("\u{21BA}")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
                        st_rst.edit_doc(|d, _| d.clear_color_override(role));
                    }),
            );
        }

        let hl_enter = self.highlighted_role.clone();
        let hl_leave = self.highlighted_role.clone();
        let st_ctx = self.clone();
        hstack(items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Px(2.0), Space::Xs, Space::Px(2.0), Space::Xs)
            .build()
            .with_style(move |s| {
                if is_highlighted {
                    s.background(tc.selection).corner_radius(Radius::Sm)
                } else {
                    s
                }
            })
            .on_mouse_enter(move |_| {
                hl_enter.set(Some(role));
                lumina::EventResult::Propagate
            })
            .on_mouse_leave(move |_| {
                if hl_leave.get_untracked() == Some(role) {
                    hl_leave.set(None);
                }
                lumina::EventResult::Propagate
            })
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx.ctx_target.set(Some(ThemeCtxTarget::RoleToken(role)));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            })
    }

    fn build_scale_tokens(&self) -> View {
        let num_field = |title: &str,
                         section: &'static str,
                         field: &'static str,
                         state: &NumberInputState,
                         max: f32| {
            slider_num_row(title, state, (0.0, max), NON_NEGATIVE, 1.0, 0, {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(section, field, serde_json::json!(v));
                    });
                }
            })
        };

        vstack([
            num_field("Radius SM", "radii", "sm", &self.controls.radius_sm, 24.0),
            num_field("Radius MD", "radii", "md", &self.controls.radius_md, 32.0),
            num_field("Radius LG", "radii", "lg", &self.controls.radius_lg, 40.0),
            num_field("Radius XL", "radii", "xl", &self.controls.radius_xl, 48.0),
            divider().build(),
            num_field("Space XS", "spacing", "xs", &self.controls.space_xs, 16.0),
            num_field("Space SM", "spacing", "sm", &self.controls.space_sm, 24.0),
            num_field("Space MD", "spacing", "md", &self.controls.space_md, 32.0),
            num_field("Space LG", "spacing", "lg", &self.controls.space_lg, 48.0),
            num_field("Space XL", "spacing", "xl", &self.controls.space_xl, 64.0),
            num_field(
                "Space XXL",
                "spacing",
                "xxl",
                &self.controls.space_xxl,
                80.0,
            ),
        ])
        .gap(Space::Sm)
        .build()
    }

    fn build_focus_timing_tokens(&self) -> View {
        let fw = slider_num_row(
            "Focus Ring Width",
            &self.controls.focus_width,
            (1.0, 5.0),
            NON_NEGATIVE,
            0.5,
            1,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("focus_ring", "width", serde_json::json!(v));
                    });
                }
            },
        );
        let fo = slider_num_row(
            "Focus Ring Offset",
            &self.controls.focus_offset,
            (0.0, 6.0),
            NON_NEGATIVE,
            0.5,
            1,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("focus_ring", "offset", serde_json::json!(v));
                    });
                }
            },
        );
        let tf = slider_num_row(
            "Fast Timing (ms)",
            &self.controls.timing_fast,
            (20.0, 300.0),
            NON_NEGATIVE,
            10.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field("timing", "fast", serde_json::json!(v.round() as u64));
                    });
                }
            },
        );
        let tn = slider_num_row(
            "Normal Timing (ms)",
            &self.controls.timing_normal,
            (50.0, 600.0),
            NON_NEGATIVE,
            10.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "timing",
                            "normal",
                            serde_json::json!(v.round() as u64),
                        );
                    });
                }
            },
        );
        let tt = slider_num_row(
            "Tooltip Delay (ms)",
            &self.controls.timing_tooltip,
            (0.0, 1500.0),
            NON_NEGATIVE,
            50.0,
            0,
            {
                let st = self.clone();
                move |v| {
                    st.edit_doc(|doc, _| {
                        doc.set_nested_field(
                            "timing",
                            "tooltip_delay",
                            serde_json::json!(v.round() as u64),
                        );
                    });
                }
            },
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
        let caption = chrome.text_style(TextTier::Caption);
        let body = chrome.text_style(TextTier::Body);

        let section = self.selected_widget.get();
        let modified_only = self.widgets_modified_only.get();
        let section_labels: Vec<&str> = WidgetSection::ALL.iter().map(|s| s.label()).collect();
        let section_overrides = doc.section_override_count(section);

        let picker = select_row(
            "Widget Sub-Theme",
            &section_labels,
            &self.controls.widget_section_idx,
            &self.controls.widget_section_open,
            {
                let sig = self.selected_widget.clone();
                move |idx| sig.set(WidgetSection::from_index(idx))
            },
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
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
            spacer().into(),
        ];
        if section_overrides > 0 {
            let st_rst = self.clone();
            header_items.push(
                widgets::button("Reset Section")
                    .variant(ButtonVariant::Ghost)
                    .build()
                    .on_click(move || {
                        st_rst.edit_doc(|d, _| d.clear_section_overrides(section));
                    }),
            );
        }
        let section_header = hstack(header_items)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build();

        let filter_toggle = toggle_row("Modified only", &self.widgets_modified_only, {
            let sig = self.widgets_modified_only.clone();
            move |v| sig.set(v)
        });

        let mut rows: Vec<View> = vec![picker, section_header, filter_toggle, divider().build()];

        // Optical material binding for Panel / Menu / Tooltip
        if section.supports_material() {
            let mat_names: Vec<String> = project.materials.keys().cloned().collect();
            let mut mat_options: Vec<String> = vec!["None (flat / theme blur)".to_string()];
            mat_options.extend(mat_names.iter().cloned());
            let mat_opt_refs: Vec<&str> = mat_options.iter().map(String::as_str).collect();
            let bound_name = doc.bound_widget_material(section).map(str::to_string);

            let mat_picker = select_row(
                "Optical Material ($materials)",
                &mat_opt_refs,
                &self.controls.widget_material_idx,
                &self.controls.widget_material_open,
                {
                    let st = self.clone();
                    let names = mat_names.clone();
                    let proj_mats = project.materials.clone();
                    move |idx| {
                        let chosen = if idx == 0 {
                            None
                        } else {
                            names.get(idx - 1).map(String::as_str)
                        };
                        st.edit_doc(|d, _| d.bind_widget_material(section, chosen, &proj_mats));
                    }
                },
            );
            rows.push(mat_picker);

            if let Some(bound) = bound_name {
                let on_edit = self.on_edit_material.clone();
                rows.push(
                    widgets::button(format!(
                        "Edit \u{201C}{bound}\u{201D} in Materials \u{2197}"
                    ))
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || {
                        if let Some(ref cb) = on_edit {
                            cb(&bound);
                        }
                    }),
                );
            } else if mat_names.is_empty() {
                rows.push(
                    label("Create named optical materials in the Materials workspace to bind them here.")
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                );
            }
            rows.push(divider().build());
        }

        // Editable color & numeric sub-theme fields
        let specs = widget_section_specs(section, resolved);
        let mut color_slot = 0usize;
        let mut num_slot = 0usize;
        let mut rendered_any = false;

        for spec in specs {
            let field = spec.field;
            let overridden = doc.has_widget_field(section, field);
            match spec.kind {
                WidgetFieldKind::Color(col) => {
                    let slot_idx = color_slot;
                    color_slot += 1;
                    if modified_only && !overridden {
                        continue;
                    }
                    let Some(swatch_state) = self.controls.widget_swatches.get(slot_idx) else {
                        continue;
                    };
                    rendered_any = true;
                    let mut title_parts = vec![
                        label(spec.label)
                            .typography(body)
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
                        hstack(title_parts)
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                        label(format_color_hex(col))
                            .typography(caption)
                            .color(tc.text_tertiary)
                            .build(),
                    ])
                    .gap(Space::None)
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0));

                    let sw = color_swatch(swatch_state)
                        .label(spec.label)
                        .on_change({
                            let st = self.clone();
                            move |c| {
                                st.edit_doc(|d, _| d.set_widget_color(section, field, c));
                            }
                        })
                        .build();

                    let mut row_items = vec![lbl_col, sw];
                    if overridden {
                        let st_rst = self.clone();
                        row_items.push(
                            widgets::button("\u{21BA}")
                                .variant(ButtonVariant::Ghost)
                                .build()
                                .on_click(move || {
                                    st_rst.edit_doc(|d, _| d.clear_widget_field(section, field));
                                }),
                        );
                    }
                    rows.push(
                        hstack(row_items)
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                    );
                }
                WidgetFieldKind::Number {
                    min,
                    max,
                    bounds,
                    step,
                    precision,
                    ..
                } => {
                    let slot_idx = num_slot;
                    num_slot += 1;
                    if modified_only && !overridden {
                        continue;
                    }
                    let Some(num_state) = self.controls.widget_nums.get(slot_idx) else {
                        continue;
                    };
                    rendered_any = true;
                    let control = slider_num_row(
                        spec.label,
                        num_state,
                        (min, max),
                        bounds,
                        step,
                        precision,
                        {
                            let st = self.clone();
                            move |v| {
                                st.edit_doc(|d, _| d.set_widget_f32(section, field, v));
                            }
                        },
                    );
                    if overridden {
                        let st_rst = self.clone();
                        rows.push(
                            hstack([
                                control.with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                                widgets::button("\u{21BA}")
                                    .variant(ButtonVariant::Ghost)
                                    .build()
                                    .on_click(move || {
                                        st_rst
                                            .edit_doc(|d, _| d.clear_widget_field(section, field));
                                    }),
                            ])
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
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
                ))
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            );
        }

        vstack(rows)
            .gap(Space::Sm)
            .padding(Space::Sm)
            .build()
            .key("theme-widgets-tab")
            .with_style(|s| s.width_percent(100.0))
    }
}
