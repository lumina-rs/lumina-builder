//! Left pane of the Theme Editor: active theme header, appearance mode, and built-in theme bases.

use lumina::{Color, EventResult, FontWeight, PointerEvent, Radius, Space, Style, View, clone};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::overlay::{Alignment as OverlayAlignment, Tooltip};
use lumina_ui::theme::{StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant, ControlSize, color_swatch, interactive_surface, scroll_view, text_input,
    with_control_size,
};
use lumina_ui::{BUILTIN_THEME_NAMES, best_ink};

use crate::description::{AppearanceMode, HighContrastMode, Project, ThemeFileFormat};
use crate::theme_editor::{
    ThemeDocument, ThemeLayer, ThemePole, WidgetSection, base_name_to_app_theme,
    builtin_display_name, builtin_preview_swatches, format_color_hex,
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
        active_layer: ThemeLayer,
    ) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_left_pane_inner(
                project,
                doc,
                is_custom,
                is_paired,
                active_pole,
                active_layer,
            )
        })
    }

    fn build_left_pane_inner(
        &self,
        project: &Project,
        doc: &ThemeDocument,
        is_custom: bool,
        is_paired: bool,
        active_pole: ThemePole,
        active_layer: ThemeLayer,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        // Header bar
        #[cfg(not(target_arch = "wasm32"))]
        let header_children: Vec<View> = vec![
            label("Theme")
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build(),
            spacer().into(),
            widgets::button("Import\u{2026}")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st], move || st.import_file()))
                .build(),
        ];
        #[cfg(target_arch = "wasm32")]
        let header_children: Vec<View> = vec![
            label("Theme")
                .typography(theme.text_style(TextTier::Subheading))
                .color(tc.text)
                .build(),
            spacer().into(),
        ];
        let header = hstack(header_children)
            .padding_edges(Space::Md, Space::Px(12.0), Space::Md, Space::Px(12.0))
            .build()
            .no_shrink();

        let mut items: Vec<View> = Vec::new();

        // App Appearance Card (explicit Single vs Follow OS mode for both built-in and custom)
        let mode_pill = |lbl: &str, mode: AppearanceMode| -> View {
            let on = project.appearance_mode == mode;
            interactive_surface(
                label(lbl)
                    .caption()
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
            .active(on)
            .padding_vh(Space::Xs, Space::Sm)
            .background(if on { tc.primary } else { tc.surface })
            .border(1.0, if on { tc.primary } else { tc.border })
            .label(format!("App appearance: {lbl}"))
            .on_click(clone!([self => st], move || st.set_appearance_mode(mode)))
            .build()
            .with_style(|s| s.flex_grow(1.0).center())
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
            label("APP APPEARANCE").caption().build(),
            hstack([
                mode_pill("Single", AppearanceMode::Single),
                mode_pill("Follow OS", AppearanceMode::Adaptive),
            ])
            .gap(Space::Xs)
            .build(),
            label(mode_caption).caption().build(),
        ];

        if is_paired {
            let pole_pill = |lbl: &str, pole: ThemePole| -> View {
                let on = active_pole == pole;
                let mode_name = match pole {
                    ThemePole::Light => "Light mode",
                    ThemePole::Dark => "Dark mode",
                };
                Tooltip::new(format!("Preview and edit your app's {mode_name} theme"))
                    .key(format!("theme-pole-tip-{mode_name}"))
                    .placement(OverlayAlignment::Bottom)
                    .trigger(
                        interactive_surface(
                            label(lbl)
                                .caption()
                                .weight(if on {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Normal
                                })
                                .color(if on { tc.text } else { tc.text_secondary })
                                .truncate()
                                .build()
                                .with_style(|s| s.min_width(0.0)),
                        )
                        .active(on)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(if on { tc.selection } else { tc.surface })
                        .border(1.0, if on { tc.primary } else { tc.border })
                        .label(format!("Edit {mode_name}"))
                        .on_click(clone!([self => st], move || {
                            st.active_pole.set(pole);
                            st.sync_app_theme_idx();
                            st.refresh_chrome_preview();
                        }))
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0).center()),
                    )
                    .build()
                    .flex_fill()
            };
            let light_lbl = if is_custom || active_layer == ThemeLayer::HighContrast {
                "Light".to_string()
            } else {
                format!("Light: {}", project.app_theme.name())
            };
            let dark_lbl = if is_custom || active_layer == ThemeLayer::HighContrast {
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
                .build(),
            );
            if !is_custom && active_layer == ThemeLayer::Standard {
                let dark_t = project.effective_dark_app_theme();
                let is_family_pair = project.app_theme.default_dark_companion() == dark_t
                    && dark_t.default_light_companion() == project.app_theme;
                let pair_hint = if is_family_pair {
                    "Paired family \u{2014} picking another family updates both Light and Dark."
                } else {
                    "Custom pair \u{2014} picking a theme updates only the selected mode."
                };
                appearance_rows.push(label(pair_hint).caption().tertiary().wrap().build());
            }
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

        // High Contrast Card (Built-in WCAG AAA / Custom / Off)
        let hc_mode_pill = |key: &'static str, lbl: &str, mode: HighContrastMode| -> View {
            let on = project.high_contrast_mode == mode;
            interactive_surface(
                label(lbl)
                    .caption()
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
            .active(on)
            .padding_vh(Space::Xs, Space::Xs)
            .background(if on { tc.primary } else { tc.surface })
            .border(1.0, if on { tc.primary } else { tc.border })
            .label(format!("High contrast mode: {lbl}"))
            .on_click(clone!([self => st], move || st.set_high_contrast_mode(mode)))
            .build()
            .key(key)
            .with_style(|s| s.flex_grow(1.0).center())
        };

        let hc_caption = match project.high_contrast_mode {
            HighContrastMode::BuiltIn => "Switches to WCAG AAA theme on OS High Contrast.",
            HighContrastMode::Custom => "Uses your custom theme on OS High Contrast.",
            HighContrastMode::Off => "Keeps standard theme on OS High Contrast.",
        };

        let mut hc_rows: Vec<View> = vec![
            label("HIGH CONTRAST").caption().build(),
            hstack([
                hc_mode_pill("theme-hc-builtin", "Built-in", HighContrastMode::BuiltIn),
                hc_mode_pill("theme-hc-custom", "Custom", HighContrastMode::Custom),
                hc_mode_pill("theme-hc-off", "Off", HighContrastMode::Off),
            ])
            .gap(Space::Xs)
            .build(),
            label(hc_caption).caption().build(),
        ];

        if project.high_contrast_mode == HighContrastMode::Custom {
            let layer_pill = |key: &'static str, lbl: &str, layer: ThemeLayer| -> View {
                let on = active_layer == layer;
                interactive_surface(
                    label(lbl)
                        .caption()
                        .weight(if on {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .color(if on { tc.text } else { tc.text_secondary })
                        .build(),
                )
                .active(on)
                .padding_vh(Space::Xs, Space::Sm)
                .background(if on { tc.selection } else { tc.surface })
                .border(1.0, if on { tc.primary } else { tc.border })
                .label(format!("Edit {lbl} theme"))
                .on_click(clone!([self => st], move || {
                    st.active_layer.set(layer);
                    st.refresh_chrome_preview();
                }))
                .build()
                .key(key)
                .with_style(|s| s.flex_grow(1.0).center())
            };
            hc_rows.push(
                hstack([
                    layer_pill("theme-layer-standard", "Standard", ThemeLayer::Standard),
                    layer_pill("theme-layer-hc", "High Contrast", ThemeLayer::HighContrast),
                ])
                .gap(Space::Xs)
                .build(),
            );
        }

        items.push(
            View::new()
                .key("theme-hc-card")
                .style(
                    Style::new()
                        .column()
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .margin_edges(0.0, 8.0, 8.0, 8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(hc_rows),
        );

        // System Preferences Card (Follow System Accent + Follow System Text Scale)
        let follow_accent_sig = self.controls.synced_bool(
            "__theme_follow_system_accent__",
            project.follow_system_accent,
        );
        let follow_scale_sig = self.controls.synced_bool(
            "__theme_follow_system_text_scale__",
            project.follow_system_text_scale,
        );
        let sys_prefs_rows: Vec<View> = vec![
            label("SYSTEM PREFERENCES").caption().build(),
            vstack([
                widgets::toggle(&follow_accent_sig, "Follow System Accent")
                    .theme(&*theme)
                    .on_change(clone!([self => st], move |checked: bool| {
                        st.set_follow_system_accent(checked);
                    }))
                    .build()
                    .key("theme-follow-system-accent"),
                label("Tint controls with the operating system accent color when available.")
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
            vstack([
                widgets::toggle(&follow_scale_sig, "Follow System Text Scale")
                    .theme(&*theme)
                    .on_change(clone!([self => st], move |checked: bool| {
                        st.set_follow_system_text_scale(checked);
                    }))
                    .build()
                    .key("theme-follow-system-text-scale"),
                label("Scale typography with operating system text size preferences.")
                    .caption()
                    .tertiary()
                    .wrap()
                    .build(),
            ])
            .gap(Space::Px(2.0))
            .build(),
        ];
        items.push(
            View::new()
                .key("theme-system-prefs-card")
                .style(
                    Style::new()
                        .column()
                        .gap(Space::Sm)
                        .padding(Space::Sm)
                        .margin_edges(0.0, 8.0, 8.0, 8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(sys_prefs_rows),
        );

        // Active Theme Card
        let override_count = doc.override_count();
        let active_heading = if active_layer == ThemeLayer::HighContrast {
            if is_paired {
                match active_pole {
                    ThemePole::Light => "HIGH CONTRAST \u{00B7} LIGHT",
                    ThemePole::Dark => "HIGH CONTRAST \u{00B7} DARK",
                }
            } else {
                "HIGH CONTRAST THEME"
            }
        } else if is_custom {
            "PROJECT CUSTOM THEME"
        } else if is_paired {
            match active_pole {
                ThemePole::Light => "LIGHT MODE (BUILT-IN)",
                ThemePole::Dark => "DARK MODE (BUILT-IN)",
            }
        } else {
            "ACTIVE BUILT-IN THEME"
        };
        let mut active_rows: Vec<View> = vec![label(active_heading).caption().build()];

        if is_custom {
            let theme_name = self.controls.text("theme_name", &doc.name);
            active_rows.push(
                text_input(&theme_name)
                    .label("Theme name")
                    .placeholder("Theme name")
                    .on_change(clone!([self => st], move |text| {
                        let trimmed = text.trim().to_string();
                        if !trimmed.is_empty() {
                            st.edit_doc(|d, _| d.name = trimmed);
                        }
                    }))
                    .build()
                    .fill_width(),
            );

            let fmt_label = match doc.format {
                ThemeFileFormat::Toml => "Format: TOML",
                ThemeFileFormat::Json => "Format: JSON",
            };
            let fmt_btn = widgets::button(fmt_label)
                .key("theme-format-toggle")
                .variant(ButtonVariant::Ghost)
                .on_click(clone!([self => st], move || {
                    st.edit_doc(|d, _| {
                        d.format = match d.format {
                            ThemeFileFormat::Toml => ThemeFileFormat::Json,
                            ThemeFileFormat::Json => ThemeFileFormat::Toml,
                        };
                    });
                }))
                .build();

            let meta_row = hstack([label(format!(
                "Base: {} \u{00B7} {} override{}",
                builtin_display_name(&doc.base),
                override_count,
                if override_count == 1 { "" } else { "s" }
            ))
            .caption()
            .truncate()
            .build()
            .flex_fill()])
            .build();
            active_rows.push(meta_row);

            let mut action_btns: Vec<View> = vec![fmt_btn];
            if override_count > 0 {
                if self.reset_armed.get() {
                    action_btns.push(
                        widgets::button("Confirm Reset")
                            .variant(ButtonVariant::Danger)
                            .on_click(clone!([self => st], move || {
                                st.reset_armed.set(false);
                                st.reset_overrides();
                            }))
                            .build(),
                    );
                    action_btns.push(
                        widgets::button("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_click(clone!([self.reset_armed => armed], move || {
                                armed.set(false);
                            }))
                            .build(),
                    );
                } else {
                    action_btns.push(
                        Tooltip::new("Reset all custom theme overrides back to the base theme")
                            .key("theme-reset-overrides-tip")
                            .placement(OverlayAlignment::Bottom)
                            .trigger(
                                widgets::button("Reset")
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(clone!([self.reset_armed => armed], move || {
                                        armed.set(true);
                                    }))
                                    .build(),
                            )
                            .build(),
                    );
                }
            }
            active_rows.push(hstack(action_btns).gap(Space::Xs).build());
        } else {
            active_rows.push(label(&doc.name).body().weight(FontWeight::SemiBold).build());
            active_rows.push(
                label("Editing any control copies this theme into your project.")
                    .caption()
                    .build(),
            );
            let fork_label = if project.custom_theme.is_some() {
                "Switch to Custom Theme"
            } else {
                "Customize in Project"
            };
            active_rows.push(
                widgets::button(fork_label)
                    .key("theme-fork-custom")
                    .variant(ButtonVariant::Secondary)
                    .on_click(clone!([self => st], move || st.fork_active_to_custom()))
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
                        .margin_edges(0.0, 8.0, 8.0, 8.0)
                        .background(tc.surface_elevated)
                        .border(1.0, tc.border)
                        .corner_radius(Radius::Md),
                )
                .children(active_rows),
        );

        // Built-in Themes Browser
        let bases_heading = if active_layer == ThemeLayer::HighContrast {
            "BUILT-IN THEMES (HIGH CONTRAST BASE)"
        } else if is_paired && !is_custom {
            match active_pole {
                ThemePole::Light => "BUILT-IN THEMES (LIGHT MODE)",
                ThemePole::Dark => "BUILT-IN THEMES (DARK MODE)",
            }
        } else {
            "BUILT-IN THEMES"
        };
        items.push(
            label(bases_heading)
                .caption()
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
            let app_t = base_name_to_app_theme(slug);
            let is_active = if is_custom {
                doc.base == slug
            } else {
                app_t.as_ref() == Some(&active_builtin_for_slot)
            };
            let polarity_tag = app_t.as_ref().map(|t| match t.color_scheme() {
                lumina::ColorScheme::Dark => "Dark",
                lumina::ColorScheme::Light => "Light",
            });
            let row_tip = if is_custom {
                format!("Switch custom theme base to {}", builtin_display_name(slug))
            } else if is_paired {
                if let Some(ref t) = app_t {
                    let companion = match t.color_scheme() {
                        lumina::ColorScheme::Dark => t.default_light_companion(),
                        lumina::ColorScheme::Light => t.default_dark_companion(),
                    };
                    let has_pair = match t.color_scheme() {
                        lumina::ColorScheme::Dark => companion.default_dark_companion() == *t,
                        lumina::ColorScheme::Light => companion.default_light_companion() == *t,
                    };
                    if has_pair {
                        format!(
                            "{} — paired with {} in Follow OS mode (right-click to assign to Light or Dark only)",
                            builtin_display_name(slug),
                            companion.name()
                        )
                    } else {
                        format!(
                            "{} — right-click to assign specifically to Light or Dark mode",
                            builtin_display_name(slug)
                        )
                    }
                } else {
                    format!("Select {} theme", builtin_display_name(slug))
                }
            } else {
                format!("Use {} as project theme", builtin_display_name(slug))
            };

            let dots: Vec<View> = swatches
                .iter()
                .map(|&c| {
                    View::new().style(
                        Style::new()
                            .size(8.0, 8.0)
                            .corner_radius(Radius::Full)
                            .background(c)
                            .border(1.0, tc.border)
                            .flex_shrink(0.0),
                    )
                })
                .collect();

            let title_color = if is_active {
                tc.text
            } else {
                tc.text_secondary
            };

            let mut row_items = vec![
                hstack(dots).gap(Space::Px(2.0)).build().no_shrink(),
                label(builtin_display_name(slug))
                    .body()
                    .weight(if is_active {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Normal
                    })
                    .color(title_color)
                    .truncate()
                    .build()
                    .flex_fill(),
            ];
            if let Some(tag) = polarity_tag {
                row_items.push(label(tag).caption().tertiary().build().no_shrink());
            }

            let row = Tooltip::new(row_tip)
                .key(format!("theme-builtin-tip-{slug}"))
                .placement(OverlayAlignment::End)
                .trigger(
                    interactive_surface(hstack(row_items).gap(Space::Xs).build().fill_width())
                        .selected(is_active)
                        .padding_vh(Space::Xs, Space::Xs)
                        .label(format!("Select {} theme", builtin_display_name(slug)))
                        .on_click(clone!([self => st], move || {
                            if is_custom {
                                st.edit_doc(|d, _| d.base = slug.to_string());
                            } else {
                                st.select_builtin(slug);
                            }
                        }))
                        .build()
                        .fill_width()
                        .on_context_menu(clone!([self => st], move |e: &PointerEvent| {
                            st.ctx_target
                                .set(Some(ThemeCtxTarget::BuiltinBase(slug.to_string())));
                            st.ctx_position.set((e.x, e.y));
                            st.ctx_visible.set(true);
                            EventResult::Consume
                        })),
                )
                .build()
                .fill_width();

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

        // Named palette colors manager
        items.push(
            label("SAVED COLORS")
                .caption()
                .build()
                .with_style(|s| s.padding_edges(Space::Md, Space::Md, Space::Xs, Space::Md)),
        );

        for (pal_name, &pal_color) in &doc.palette {
            let pal_swatch = self
                .controls
                .swatch(&format!("palette:{pal_name}"), pal_color);
            let pal_row = hstack([
                color_swatch(&pal_swatch)
                    .label(pal_name)
                    .on_change(clone!([self => st, pal_name => k], move |c| {
                        st.edit_doc(|d, _| {
                            d.set_palette_entry(&k, c);
                        });
                    }))
                    .build(),
                vstack([
                    label(pal_name)
                        .tier(TextTier::Caption)
                        .weight(FontWeight::Medium)
                        .truncate()
                        .build(),
                    label(format_color_hex(pal_color))
                        .caption()
                        .tertiary()
                        .build(),
                ])
                .gap(Space::None)
                .build()
                .flex_fill(),
                widgets::icon_button(
                    lumina_ui::WidgetIcons::builtin().close,
                    format!("Remove saved color {pal_name}"),
                )
                .size(12.0)
                .color(tc.text_secondary)
                .on_click(clone!([self => st, pal_name => k], move || {
                    st.edit_doc(|d, _| d.remove_palette_entry(&k));
                }))
                .build(),
            ])
            .gap(Space::Xs)
            .padding_edges(Space::Px(2.0), Space::Sm, Space::Px(2.0), Space::Sm)
            .build()
            .on_context_menu(clone!([self => st, pal_name], move |e: &PointerEvent| {
                st.ctx_target
                    .set(Some(ThemeCtxTarget::PaletteEntry(pal_name.clone())));
                st.ctx_position.set((e.x, e.y));
                st.ctx_visible.set(true);
                EventResult::Consume
            }));
            items.push(pal_row);
        }

        // Add new palette color row (Enter or "+" adds the swatch)
        let new_palette_name = self.controls.text_draft("new_palette_name", "");
        let new_palette_swatch = self
            .controls
            .swatch_draft("new_palette_swatch", Color::hex(0xF1CF88));
        let add_palette_entry = clone!(
            [self => st, new_palette_name => name_state, new_palette_swatch => swatch_state],
            move || {
                let raw = name_state.get_untracked();
                let col = swatch_state.color();
                if !raw.trim().is_empty() {
                    st.edit_doc(|d, _| {
                        d.set_palette_entry(&raw, col);
                    });
                    name_state.set("");
                }
            }
        );
        let add_pal_row = hstack([
            text_input(&new_palette_name)
                .label("New saved color name")
                .placeholder("Brand gold")
                .on_submit(clone!([add_palette_entry => add], move |_| add()))
                .build()
                .flex_fill(),
            color_swatch(&new_palette_swatch)
                .label("New saved color")
                .build(),
            Tooltip::new("Add named color to theme palette")
                .key("theme-add-palette-tip")
                .placement(OverlayAlignment::Top)
                .trigger(
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().plus,
                        "Add named color to theme palette",
                    )
                    .size(14.0)
                    .color(tc.text_secondary)
                    .on_click(add_palette_entry)
                    .build(),
                )
                .build(),
        ])
        .gap(Space::Xs)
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
                    .caption()
                    .build()
                    .with_style(|s| s.padding_edges(Space::Sm, Space::Md, Space::Xs, Space::Md)),
            );
            for (sec, mat_name) in linked_slots {
                let mat_row = hstack([
                    label(format!("{}: {mat_name}", sec.label()))
                        .tier(TextTier::Caption)
                        .truncate()
                        .build()
                        .flex_fill(),
                    Tooltip::new(format!("Open {mat_name} in Materials workspace"))
                        .key(format!("theme-edit-mat-tip-{mat_name}"))
                        .placement(OverlayAlignment::Start)
                        .trigger(
                            widgets::icon_button(
                                lumina_ui::WidgetIcons::builtin().external_link,
                                format!("Open {mat_name} in Materials workspace"),
                            )
                            .size(13.0)
                            .color(tc.text_secondary)
                            .on_click(clone!([self.on_edit_material => on_edit], move || {
                                if let Some(ref cb) = on_edit {
                                    cb(&mat_name);
                                }
                            }))
                            .build(),
                        )
                        .build(),
                ])
                .gap(Space::Xs)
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
