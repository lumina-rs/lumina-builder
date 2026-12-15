//! Left pane of the Theme Editor: active theme header, appearance mode, and built-in theme bases.

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, PointerEvent, Radius, Role, Space,
    Style, StyleOverride, View,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, color_swatch, scroll_view, text_input, with_control_size,
};
use lumina_ui::{BUILTIN_THEME_NAMES, best_ink};

use crate::description::{AppearanceMode, Project, ThemeFileFormat};
use crate::theme_editor::{
    ThemeDocument, ThemePole, WidgetSection, base_name_to_app_theme, builtin_display_name,
    builtin_preview_swatches, format_color_hex,
};

use super::{ThemeCtxTarget, ThemeViewState};

impl ThemeViewState {
    // ── Left Pane: Active Theme & Built-in Bases ────────────────────────────

    pub(super) fn build_left_pane(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        is_custom: bool,
        is_paired: bool,
        active_pole: ThemePole,
    ) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_left_pane_inner(project, doc, is_custom, is_paired, active_pole)
        })
    }

    fn build_left_pane_inner(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        is_custom: bool,
        is_paired: bool,
        active_pole: ThemePole,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let body = theme.text_style(TextTier::Body);

        // Header bar
        #[cfg(not(target_arch = "wasm32"))]
        let header_children: Vec<View> = {
            let st = self.clone();
            vec![
                label("Theme")
                    .typography(theme.text_style(TextTier::Subheading))
                    .color(tc.text)
                    .build(),
                spacer().into(),
                widgets::button("Import\u{2026}")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || st.import_file()),
            ]
        };
        #[cfg(target_arch = "wasm32")]
        let header_children: Vec<View> = vec![
            label("Theme")
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build(),
            spacer().into(),
        ];
        let header = hstack(header_children)
            .align(AlignItems::Center)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .with_style(|s| s.flex_shrink(0.0));

        let mut items: Vec<View> = Vec::new();

        // App Appearance Card (explicit Single vs Follow OS mode for both built-in and custom)
        let mode_pill = |lbl: &str, mode: AppearanceMode| -> View {
            let on = project.appearance_mode == mode;
            let st = self.clone();
            View::new()
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                        .center()
                        .corner_radius(Radius::Sm)
                        .background(if on { tc.primary } else { tc.surface })
                        .border(1.0, if on { tc.primary } else { tc.border })
                        .cursor(CursorStyle::Pointer),
                )
                .child(
                    label(lbl)
                        .typography(caption)
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on {
                            best_ink(tc.primary)
                        } else {
                            tc.text_secondary
                        })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("App appearance: {lbl}"))
                .on_click(move || st.set_appearance_mode(mode))
        };

        let mode_caption = if is_paired {
            "Follows OS light & dark mode on export."
        } else {
            match project.active_color_scheme() {
                lumina::ColorScheme::Dark => "Dark only \u{2014} ignores OS light mode.",
                lumina::ColorScheme::Light => "Light only \u{2014} ignores OS dark mode.",
            }
        };

        let mut appearance_rows: Vec<View> = vec![
            label("APP APPEARANCE")
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
            hstack([
                mode_pill("Single", AppearanceMode::Single),
                mode_pill("Follow OS", AppearanceMode::Adaptive),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build(),
            label(mode_caption)
                .typography(caption)
                .color(tc.text_secondary)
                .build(),
        ];

        if is_paired {
            let pole_pill = |lbl: &str, pole: ThemePole| -> View {
                let on = active_pole == pole;
                let st = self.clone();
                View::new()
                    .style(
                        Style::new()
                            .flex_grow(1.0)
                            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
                            .center()
                            .corner_radius(Radius::Sm)
                            .background(if on { tc.selection } else { tc.surface })
                            .border(1.0, if on { tc.primary } else { tc.border })
                            .cursor(CursorStyle::Pointer),
                    )
                    .child(
                        label(lbl)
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
                    .label(format!("Edit {lbl} pole"))
                    .on_click(move || {
                        st.active_pole.set(pole);
                        st.refresh_chrome_preview();
                    })
            };
            let light_lbl = if is_custom {
                "Light".to_string()
            } else {
                format!("Light: {}", project.app_theme.name())
            };
            let dark_lbl = if is_custom {
                "Dark".to_string()
            } else {
                format!("Dark: {}", project.effective_dark_app_theme().name())
            };
            appearance_rows.push(
                hstack([
                    pole_pill(&light_lbl, ThemePole::Light),
                    pole_pill(&dark_lbl, ThemePole::Dark),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build(),
            );
        }

        items.push(
            View::new()
                .style(
                    Style::new()
                        .column()
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .margin(8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(appearance_rows),
        );

        // Active Theme Card
        let override_count = doc.override_count();
        let mut active_rows: Vec<View> = vec![
            label(if is_custom {
                "PROJECT CUSTOM THEME"
            } else if is_paired {
                match active_pole {
                    ThemePole::Light => "LIGHT SLOT (BUILT-IN)",
                    ThemePole::Dark => "DARK SLOT (BUILT-IN)",
                }
            } else {
                "ACTIVE BUILT-IN THEME"
            })
            .typography(caption)
            .color(tc.text_secondary)
            .build(),
        ];

        if is_custom {
            let st_name = self.clone();
            active_rows.push(
                text_input(&self.controls.theme_name)
                    .placeholder("Theme name")
                    .on_change(move |text| {
                        let trimmed = text.trim().to_string();
                        if !trimmed.is_empty() {
                            st_name.edit_doc(|d, _| d.name = trimmed);
                        }
                    })
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            );

            let fmt_label = match doc.format {
                ThemeFileFormat::Toml => "Format: TOML",
                ThemeFileFormat::Json => "Format: JSON",
            };
            let st_fmt = self.clone();
            let fmt_btn = widgets::button(fmt_label)
                .key("theme-format-toggle")
                .variant(ButtonVariant::Ghost)
                .build()
                .on_click(move || {
                    st_fmt.edit_doc(|d, _| {
                        d.format = match d.format {
                            ThemeFileFormat::Toml => ThemeFileFormat::Json,
                            ThemeFileFormat::Json => ThemeFileFormat::Toml,
                        };
                    });
                });

            let meta_row = hstack([label(format!(
                "Base: {} \u{00B7} {} override{}",
                builtin_display_name(&doc.base),
                override_count,
                if override_count == 1 { "" } else { "s" }
            ))
            .typography(caption)
            .color(tc.text_secondary)
            .truncate()
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0))])
            .align(AlignItems::Center)
            .build();
            active_rows.push(meta_row);

            let mut action_btns: Vec<View> = vec![fmt_btn];
            if override_count > 0 {
                let st_reset = self.clone();
                action_btns.push(
                    widgets::button("Reset")
                        .variant(ButtonVariant::Secondary)
                        .build()
                        .on_click(move || st_reset.reset_overrides()),
                );
            }
            active_rows.push(
                hstack(action_btns)
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .build(),
            );
        } else {
            active_rows.push(
                label(&doc.name)
                    .typography(body)
                    .weight(FontWeight::SemiBold)
                    .color(tc.text)
                    .build(),
            );
            active_rows.push(
                label("Editing any control forks this base into your project.")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build(),
            );
            let st_fork = self.clone();
            let fork_label = if project.custom_theme.is_some() {
                "Switch to Custom Theme"
            } else {
                "Fork to Custom Theme"
            };
            active_rows.push(
                widgets::button(fork_label)
                    .key("theme-fork-custom")
                    .variant(ButtonVariant::Secondary)
                    .build()
                    .on_click(move || st_fork.fork_active_to_custom()),
            );
        }

        items.push(
            View::new()
                .style(
                    Style::new()
                        .column()
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .margin(8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(active_rows),
        );

        // Built-in Bases Browser
        let bases_heading = if is_paired && !is_custom {
            match active_pole {
                ThemePole::Light => "BUILT-IN BASES (LIGHT SLOT)",
                ThemePole::Dark => "BUILT-IN BASES (DARK SLOT)",
            }
        } else {
            "BUILT-IN BASES"
        };
        items.push(
            label(bases_heading)
                .typography(caption)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
        );

        let active_builtin_for_slot = if is_paired && active_pole == ThemePole::Dark {
            project.effective_dark_app_theme()
        } else {
            project.app_theme.clone()
        };
        for &slug in BUILTIN_THEME_NAMES {
            let swatches = builtin_preview_swatches(slug);
            let is_active = if is_custom {
                doc.base == slug
            } else {
                base_name_to_app_theme(slug).as_ref() == Some(&active_builtin_for_slot)
            };

            let dots: Vec<View> = swatches
                .iter()
                .map(|&c| {
                    View::new().style(
                        Style::new()
                            .size(10.0, 10.0)
                            .corner_radius(Radius::Full)
                            .background(c)
                            .border(0.75, tc.border)
                            .flex_shrink(0.0),
                    )
                })
                .collect();

            let row_bg = if is_active {
                tc.selection
            } else {
                Color::TRANSPARENT
            };
            let title_color = if is_active {
                tc.text
            } else {
                tc.text_secondary
            };

            let st_pick = self.clone();
            let st_ctx = self.clone();
            let slug_owned = slug.to_string();
            let slug_ctx = slug.to_string();
            let row = hstack([
                hstack(dots)
                    .gap(Space::Px(2.0))
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0)),
                label(builtin_display_name(slug))
                    .typography(body)
                    .weight(if is_active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .color(title_color)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .background(row_bg)
                    .corner_radius(Radius::Sm)
                    .cursor(CursorStyle::Pointer)
            })
            .hover_style(StyleOverride::new().background(if is_active {
                tc.selection
            } else {
                tc.hover_overlay
            }))
            .role(Role::Button)
            .label(format!("Select {} theme", builtin_display_name(slug)))
            .on_click(move || {
                if is_custom {
                    st_pick.edit_doc(|d, _| d.base = slug_owned.clone());
                } else {
                    st_pick.select_builtin(&slug_owned);
                }
            })
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx
                    .ctx_target
                    .set(Some(ThemeCtxTarget::BuiltinBase(slug_ctx.clone())));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            });

            items.push(
                View::new()
                    .style(Style::new().padding_edges(
                        Space::Px(1.0),
                        Space::Sm,
                        Space::Px(1.0),
                        Space::Sm,
                    ))
                    .child(row),
            );
        }

        // Named $palette Manager
        items.push(
            label("PALETTE ($REFS)")
                .typography(caption)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding_edges(Space::Md, Space::Md, Space::Xs, Space::Md)),
        );

        for (i, (pal_name, &pal_color)) in doc
            .palette
            .iter()
            .take(self.controls.palette_swatches.len())
            .enumerate()
        {
            let name_edit = pal_name.clone();
            let name_del = pal_name.clone();
            let name_ctx = pal_name.clone();
            let st_edit = self.clone();
            let st_del = self.clone();
            let st_ctx = self.clone();
            let pal_row = hstack([
                color_swatch(&self.controls.palette_swatches[i])
                    .label(format!("${pal_name}"))
                    .on_change(move |c| {
                        let k = name_edit.clone();
                        st_edit.edit_doc(|d, _| {
                            d.set_palette_entry(&k, c);
                        });
                    })
                    .build(),
                vstack([
                    label(format!("${pal_name}"))
                        .typography(caption)
                        .weight(FontWeight::Medium)
                        .color(tc.text)
                        .truncate()
                        .build(),
                    label(format_color_hex(pal_color))
                        .typography(caption)
                        .color(tc.text_tertiary)
                        .build(),
                ])
                .gap(Space::None)
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                widgets::icon_button(
                    lumina_ui::WidgetIcons::builtin().close,
                    format!("Remove palette entry {name_del}"),
                )
                .size(12.0)
                .color(tc.text_secondary)
                .build()
                .on_click(move || {
                    let k = name_del.clone();
                    st_del.edit_doc(|d, _| d.remove_palette_entry(&k));
                }),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .padding_edges(Space::Px(2.0), Space::Sm, Space::Px(2.0), Space::Sm)
            .build()
            .on_context_menu(move |e: &PointerEvent| {
                st_ctx
                    .ctx_target
                    .set(Some(ThemeCtxTarget::PaletteEntry(name_ctx.clone())));
                st_ctx.ctx_position.set((e.x, e.y));
                st_ctx.ctx_visible.set(true);
                EventResult::Consume
            });
            items.push(pal_row);
        }

        // Add new $palette entry row (Enter or "+" adds the swatch)
        let add_palette_entry = {
            let st = self.clone();
            move || {
                let raw = st.controls.new_palette_name.get_untracked();
                let col = st.controls.new_palette_swatch.color();
                if !raw.trim().is_empty() {
                    st.edit_doc(|d, _| {
                        d.set_palette_entry(&raw, col);
                    });
                    st.controls.new_palette_name.set("");
                }
            }
        };
        let add_pal_row = hstack([
            text_input(&self.controls.new_palette_name)
                .placeholder("brand_gold")
                .on_submit({
                    let add = add_palette_entry.clone();
                    move |_| add()
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            color_swatch(&self.controls.new_palette_swatch)
                .label("New palette color")
                .build(),
            widgets::button("+")
                .variant(ButtonVariant::Secondary)
                .build()
                .on_click(add_palette_entry),
        ])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .padding_edges(Space::Xs, Space::Sm, Space::Sm, Space::Sm)
        .build();
        items.push(add_pal_row);

        // Linked Optical Materials Summary
        let linked_slots: Vec<(WidgetSection, String)> = [
            WidgetSection::Panel,
            WidgetSection::Menu,
            WidgetSection::Tooltip,
        ]
        .into_iter()
        .filter_map(|sec| doc.bound_widget_material(sec).map(|m| (sec, m.to_string())))
        .collect();

        if !linked_slots.is_empty() {
            items.push(
                label("LINKED MATERIALS")
                    .typography(caption)
                    .color(tc.text_secondary)
                    .build()
                    .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
            );
            for (sec, mat_name) in linked_slots {
                let mat_click = mat_name.clone();
                let on_edit = self.on_edit_material.clone();
                let mat_row = hstack([
                    label(format!("{} \u{2192} ${mat_name}", sec.label()))
                        .typography(caption)
                        .color(tc.text)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                    widgets::button("\u{2197}")
                        .variant(ButtonVariant::Ghost)
                        .build()
                        .on_click(move || {
                            if let Some(ref cb) = on_edit {
                                cb(&mat_click);
                            }
                        }),
                ])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .padding_edges(Space::Px(2.0), Space::Sm, Space::Px(2.0), Space::Sm)
                .build();
                items.push(mat_row);
            }
        }

        let scroll = scroll_view(vstack(items).gap(Space::None).build())
            .controller(&self.left_scroll)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_height(0.0));

        vstack([header, divider().build(), scroll])
            .gap(Space::None)
            .build()
            .key("theme-left-pane")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .min_height(0.0)
                    .background(tc.surface)
            })
    }
}
