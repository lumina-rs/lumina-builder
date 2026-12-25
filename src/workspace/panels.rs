//! Screen list panel (with drag reorder, inline rename, and context menu) and project search palette.

use std::rc::Rc;

use lumina::{
    CursorStyle, DragData, EventResult, Key, KeyEvent, Role, Style, StyleOverride, View, clone,
};
use lumina_ui::Radius;
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::overlay::{ContextMenuRegistration, OverlayRegistration, Tooltip};
use lumina_ui::theme::{Space, ThemeContext};
use lumina_ui::widgets::{
    self, MenuEntry, drop_zone, menu, menu_item, menu_separator, panel, scroll_view, text_input,
};

use crate::description::{ComponentDef, ComponentId, Screen};
use crate::materials_view::WorkspaceMode;

use super::{LeftTopTab, ScreenDragPayload, Workspace};

impl Workspace {
    /// Builds the screen list panel — header, draggable rows with inline
    /// rename + context menu, and an Add Screen button.
    ///
    /// Each row is both draggable (`ScreenDragPayload` carrying the source
    /// index) and a drop_zone that accepts the same payload. Dropping on
    /// a row inserts the dragged screen at that index. Right-click opens
    /// a single shared ContextMenuRegistration registered on the outer
    /// panel; menu actions dispatch to [`Workspace::rename_screen`] and
    /// friends so they share one undo history with canvas edits.
    pub(super) fn build_screen_list(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let proj = self.project.get();
        let top_tab = self.left_top_tab.get();
        let active_comp = self.active_component.get();
        let active_idx = self.active_screen.get();
        let screen_count = proj.screens.len();
        let rename_target = self.screen_rename_target.get();

        let comp_tab_label = if proj.components.is_empty() {
            "Components".to_string()
        } else {
            format!("Components ({})", proj.components.len())
        };
        let focus = theme.focus_ring();
        let make_top_tab = |tab: LeftTopTab, text: String, key: &'static str| -> View {
            let is_active = top_tab == tab;
            let bg = if is_active {
                crate::theme::accent_pill(tc.primary, tc.surface, 0.14).0
            } else {
                lumina::Color::TRANSPARENT
            };
            let fg = if is_active {
                tc.text
            } else {
                tc.text_secondary
            };
            View::new()
                .key(key)
                .role(Role::Tab)
                .label(&text)
                .a11y_selected(is_active)
                .focusable(true)
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .padding_vh(Space::Px(4.0), Space::Px(6.0))
                        .background(bg)
                        .corner_radius(Radius::Sm)
                        .justify(lumina::JustifyContent::Center)
                        .align(lumina::AlignItems::Center)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(&text)
                        .caption()
                        .color(fg)
                        .truncate()
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(clone!([self.left_top_tab => tab_sig], move || {
                    tab_sig.set(tab);
                }))
        };
        let header = lumina_ui::layout::hstack(vec![
            make_top_tab(
                LeftTopTab::Screens,
                "Screens".to_string(),
                "left-top-tab-screens",
            ),
            make_top_tab(
                LeftTopTab::Components,
                comp_tab_label,
                "left-top-tab-components",
            ),
        ])
        .gap(Space::Px(4.0))
        .build()
        .with_style(|s| {
            s.width_percent(100.0).flex_shrink(0.0).padding_edges(
                Space::Sm,
                Space::Sm,
                Space::Xs,
                Space::Sm,
            )
        });

        if top_tab == LeftTopTab::Components {
            return self.build_component_list_pane(header, &proj, active_comp.as_ref());
        }

        let mut items: Vec<View> = Vec::new();

        for (i, screen) in proj.screens.iter().enumerate() {
            items.push(self.build_screen_row(
                i,
                screen,
                active_comp.is_none() && active_idx == i,
                rename_target == Some(i),
            ));
        }

        // Add screen & overlay screen buttons
        let plus_icon = lumina_ui::icons::WidgetIcons::builtin().plus;
        items.push(
            lumina_ui::layout::hstack(vec![
                Tooltip::new("Add a new full screen to the project")
                    .trigger(
                        widgets::button("Screen")
                            .icon(plus_icon)
                            .variant(widgets::ButtonVariant::Ghost)
                            .size(widgets::ControlSize::Small)
                            .build()
                            .key("add-screen-btn")
                            .on_click_event(clone!([self => ws], move |_| {
                                ws.add_screen();
                                EventResult::Consume
                            })),
                    )
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                Tooltip::new("Add a new modal, sheet, or drawer overlay screen")
                    .trigger(
                        widgets::button("Overlay")
                            .icon(plus_icon)
                            .variant(widgets::ButtonVariant::Ghost)
                            .size(widgets::ControlSize::Small)
                            .build()
                            .key("add-overlay-screen-btn")
                            .on_click_event(clone!([self => ws], move |_| {
                                ws.add_overlay_screen(
                                    crate::description::ScreenPresentation::modal(),
                                );
                                EventResult::Consume
                            })),
                    )
                    .build()
                    .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width(),
        );

        let content = vstack(items)
            .gap(Space::Sm)
            .build()
            .with_style(|s| {
                s.width_percent(100.0).padding_edges(
                    Space::Xs,
                    Space::Sm,
                    Space::Md,
                    Space::Px(12.0),
                )
            })
            .role(Role::List)
            .label("Screens");
        let scrollable = scroll_view(content)
            .controller(&self.screen_list_scroll)
            .build()
            .fill_pane()
            .on_key_down(clone!(
                [self.active_screen => active, self.canvas.selection => selection],
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    let current = active.get();
                    match key {
                        Key::Down => {
                            if current + 1 < screen_count {
                                active.set(current + 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        Key::Up => {
                            if current > 0 {
                                active.set(current - 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            ));

        let ctx_registration = self.build_screen_context_menu_registration();

        let _ = screen_count;
        panel()
            .corner_radius(Radius::None)
            .flush()
            .build(vec![header, scrollable])
            .with_style(|s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(lumina::Overflow::Hidden)
            })
            .user_data(ctx_registration)
            .role(Role::Navigation)
            .label("Screen list")
    }

    /// Builds a single screen list row — either a label (with start-screen
    /// dot, drag + drop, right-click) or an inline text_input when the row
    /// is currently being renamed.
    fn build_screen_row(
        &self,
        i: usize,
        screen: &Screen,
        is_active: bool,
        is_renaming: bool,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();
        let (sel_bg, sel_fg, sel_accent) = crate::theme::selected_row_colors(&*theme);
        let text_color = if is_active { sel_fg } else { tc.text };
        let bg = if is_active {
            sel_bg
        } else {
            lumina::Color::TRANSPARENT
        };
        let hover_bg = if is_active {
            sel_bg
        } else {
            theme.list().hover_background.unwrap_or(tc.hover_overlay)
        };
        let a11y_label = screen.name.clone();

        // Body content: either an inline text_input (rename mode) or a
        // label (optionally prefixed with the start-screen indicator dot).
        let content: View = if is_renaming {
            text_input(&self.screen_rename_buffer)
                .request_focus()
                .on_submit(clone!([self => ws], move |_| ws.commit_screen_rename()))
                .on_blur(clone!([self => ws], move || ws.commit_screen_rename()))
                .build()
                .with_style(|s| s.width_percent(100.0).flex_grow(1.0))
        } else if screen.is_start {
            // Start screen gets a primary-colored dot as an affordance —
            // same visual language as the dirty-file bullet in the status
            // bar, so the two "state markers" feel consistent.
            let dot = View::new().style(
                Style::new()
                    .width(6.0)
                    .height(6.0)
                    .flex_shrink(0.0)
                    .corner_radius(Radius::Px(3.0))
                    .background(sel_accent),
            );
            let lbl = label(&screen.name)
                .body()
                .color(text_color)
                .truncate()
                .build();
            // Narrow accessibility hint appended to the name so assistive
            // technology conveys the indicator's meaning without leaning
            // on the visual dot.
            let hint = Tooltip::new("Entry screen shown first when the app launches")
                .key(format!("screen-start-badge-{i}"))
                .trigger(label("start").caption().build())
                .build()
                .no_shrink();
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(vec![dot, lbl, hint])
        } else if screen.is_shell {
            let dot = View::new().style(
                Style::new()
                    .width(6.0)
                    .height(6.0)
                    .flex_shrink(0.0)
                    .corner_radius(Radius::Px(2.0))
                    .background(tc.secondary),
            );
            let lbl = label(&screen.name)
                .body()
                .color(text_color)
                .truncate()
                .build()
                .flex_fill();
            let hint = Tooltip::new("Shared layout shell wrapping routed screens")
                .key(format!("screen-shell-badge-{i}"))
                .trigger(label("shell").caption().build())
                .build()
                .no_shrink();
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(vec![dot, lbl, hint])
        } else if let Some(overlay_icon) =
            crate::icons::overlay_presentation_icon(&screen.presentation)
        {
            let icon_view = widgets::icon(overlay_icon)
                .size(13.0)
                .color(if is_active {
                    sel_accent
                } else {
                    tc.text_secondary
                })
                .build()
                .no_shrink();
            let lbl = label(&screen.name)
                .body()
                .color(text_color)
                .truncate()
                .build()
                .flex_fill();
            let mut row_children = vec![icon_view, lbl];
            if let Some(badge) = screen.presentation.short_badge() {
                row_children.push(
                    Tooltip::new(format!("Overlay presentation: {badge}"))
                        .key(format!("screen-overlay-badge-{i}"))
                        .trigger(label(badge).caption().build())
                        .build()
                        .no_shrink(),
                );
            }
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(row_children)
        } else {
            label(&screen.name)
                .body()
                .color(text_color)
                .truncate()
                .build()
                .with_style(|s| s.flex_grow(1.0))
        };

        let mut row_style = Style::new()
            .row()
            .align(lumina::AlignItems::Center)
            .padding_vh(Space::Px(4.0), Space::Px(8.0))
            .width_percent(100.0)
            .background(bg)
            .corner_radius(Radius::Px(4.0))
            .cursor(CursorStyle::Pointer);
        if is_active {
            row_style = row_style.border_left(2.0, sel_accent);
        }
        let mut row = View::new()
            .style(row_style)
            .child(content)
            .role(Role::ListItem)
            .label(&a11y_label);

        // Hover affordance only applies when not in rename mode — an
        // actively edited row shouldn't flicker under the cursor.
        if !is_renaming {
            row = row.hover_style(StyleOverride::new().background(hover_bg));
        }

        // Click to activate (not applicable in rename mode — the text_input
        // captures its own clicks).
        if !is_renaming {
            row = row.on_click_event(clone!(
                [
                    self.active_screen => active,
                    self.active_component => active_comp,
                    self.canvas.selection => selection
                ],
                move |_| {
                    active_comp.set(None);
                    active.set(i);
                    selection.update(|s| s.clear());
                    EventResult::Consume
                }
            ));

            // Right-click: open the shared context menu anchored at the
            // click position with this row's index as the target.
            row = row.on_context_menu(clone!(
                [
                    self.screen_ctx_visible => ctx_visible,
                    self.screen_ctx_position => ctx_pos,
                    self.screen_ctx_target => ctx_target,
                    self.active_screen => active,
                    self.active_component => active_comp,
                    self.canvas.selection => selection,
                ],
                move |e| {
                    // Mirror Finder/VS Code: right-click selects the row.
                    active_comp.set(None);
                    active.set(i);
                    selection.update(|s| s.clear());
                    ctx_target.set(Some(i));
                    ctx_pos.set((e.x, e.y));
                    ctx_visible.set(true);
                    EventResult::Consume
                }
            ));
        }

        // Draggable + drop zone for reorder. Wrap before draggable so the
        // drop_zone sees the drag payload before the draggable handler.
        let drop_highlight = StyleOverride::new()
            .border(1.5, tc.primary.with_alpha(0.7))
            .background(tc.primary.with_alpha(0.08));
        let mut row = drop_zone(row)
            .accepts_fn(|data| data.get::<ScreenDragPayload>().is_some())
            .on_drop(clone!([self => ws], move |data, _x, _y| {
                if let Some(payload) = data.get::<ScreenDragPayload>() {
                    ws.move_screen(payload.from_index, i);
                    return EventResult::Consume;
                }
                EventResult::Propagate
            }))
            .highlight_style(drop_highlight)
            .build();

        // Make the row draggable (unless we're actively renaming it — in
        // that case the text_input owns the interactions).
        if !is_renaming {
            row = row.draggable(DragData::new(ScreenDragPayload { from_index: i }));
        }

        row
    }

    /// Builds the ContextMenuRegistration for the screen list — shared
    /// across all rows so there's only one overlay to position and dismiss.
    fn build_screen_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = Rc::new(clone!([self => ws], move || {
            ws.build_screen_context_menu_content()
        }));
        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.screen_ctx_visible.clone(),
            self.screen_ctx_position.clone(),
            content,
        ))
    }

    fn build_screen_context_menu_content(&self) -> View {
        let close_signal = self.screen_ctx_visible.clone();
        let target = self.screen_ctx_target.get_untracked();

        let items: Vec<MenuEntry> = if let Some(idx) = target {
            let proj = self.project.get_untracked();
            let screen_count = proj.screens.len();
            let is_start = proj.screens.get(idx).is_some_and(|s| s.is_start);
            let is_shell = proj.screens.get(idx).is_some_and(|s| s.is_shell);
            let is_overlay = proj.screens.get(idx).is_some_and(|s| s.is_overlay());
            let is_only = screen_count <= 1;
            let is_first = idx == 0;
            let is_last = idx + 1 >= screen_count;

            let shell_item = if is_shell {
                menu_item("Remove Shared Shell Role")
                    .action(clone!([self => ws], move || ws.unset_shell_screen(idx)))
                    .into()
            } else {
                menu_item("Set as Shared Shell")
                    .disabled(is_overlay || is_only)
                    .action(clone!([self => ws], move || ws.set_shell_screen(idx)))
                    .into()
            };

            vec![
                menu_item("Rename\u{2026}")
                    .action(clone!([self => ws], move || ws.begin_screen_rename(idx)))
                    .into(),
                menu_item("Duplicate")
                    .action(clone!([self => ws], move || ws.duplicate_screen(idx)))
                    .into(),
                menu_separator(),
                menu_item("Set as Start Screen")
                    .disabled(is_start || is_overlay || is_shell)
                    .action(clone!([self => ws], move || ws.set_start_screen(idx)))
                    .into(),
                shell_item,
                menu_item("Add Shared Shell Screen")
                    .disabled(proj.shell_screen().is_some())
                    .action(clone!([self => ws], move || ws.add_shell_screen()))
                    .into(),
                menu_separator(),
                menu_item("Move Up")
                    .disabled(is_first)
                    .action(clone!([self => ws], move || {
                        ws.move_screen(idx, idx.saturating_sub(1))
                    }))
                    .into(),
                menu_item("Move Down")
                    .disabled(is_last)
                    .action(clone!([self => ws], move || ws.move_screen(idx, idx + 1)))
                    .into(),
                menu_separator(),
                menu_item("Delete")
                    .disabled(is_only)
                    .action(clone!([self => ws], move || ws.delete_screen(idx)))
                    .into(),
            ]
        } else {
            // Nothing targeted — fall back to Add Screen / Overlay / Shell.
            let has_shell = self.project.get_untracked().shell_screen().is_some();
            vec![
                menu_item("Add Screen")
                    .action(clone!([self => ws], move || ws.add_screen()))
                    .into(),
                menu_item("Add Overlay Screen")
                    .action(clone!([self => ws], move || {
                        ws.add_overlay_screen(crate::description::ScreenPresentation::modal())
                    }))
                    .into(),
                menu_item("Add Shared Shell Screen")
                    .disabled(has_shell)
                    .action(clone!([self => ws], move || ws.add_shell_screen()))
                    .into(),
            ]
        };

        menu(items).close_signal(&close_signal).build()
    }

    /// Begins an inline rename for the screen at `idx`. Seeds the rename
    /// buffer with the screen's current name.
    pub fn begin_screen_rename(&self, idx: usize) {
        let name = self
            .project
            .get_untracked()
            .screens
            .get(idx)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.screen_rename_buffer.set(&name);
        self.screen_rename_target.set(Some(idx));
    }

    /// Commits any pending screen rename. No-op if none in progress.
    pub fn commit_screen_rename(&self) {
        if let Some(idx) = self.screen_rename_target.get_untracked() {
            let value = self.screen_rename_buffer.get();
            self.rename_screen(idx, &value);
            self.screen_rename_target.set(None);
        }
    }

    /// Cancels any pending screen rename without committing.
    pub fn cancel_screen_rename(&self) {
        self.screen_rename_target.set(None);
    }

    // ── Components list pane (top-left Components tab) ─────────────────────

    fn build_component_list_pane(
        &self,
        header: View,
        proj: &crate::description::Project,
        active_comp: Option<&ComponentId>,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let rename_target = self.component_rename_target.get();

        let mut items: Vec<View> = Vec::new();
        if proj.components.is_empty() {
            items.push(
                label("No reusable components yet. Right-click any widget and choose Create Component, or add one below.")
                    .caption()
                    .color(tc.text_secondary)
                    .wrap()
                    .build()
                    .with_style(|s| s.padding_vh(Space::Xs, Space::Xs)),
            );
        } else {
            for comp in &proj.components {
                let inst_count = proj.component_instance_count(&comp.id);
                let is_active = active_comp == Some(&comp.id);
                let is_renaming = rename_target.as_ref() == Some(&comp.id);
                items.push(self.build_component_row(comp, inst_count, is_active, is_renaming));
            }
        }

        items.push(
            Tooltip::new("Create a new blank reusable component")
                .key("add-component-btn-tip")
                .trigger(
                    widgets::button("Component")
                        .icon(lumina_ui::icons::WidgetIcons::builtin().plus)
                        .variant(widgets::ButtonVariant::Ghost)
                        .size(widgets::ControlSize::Small)
                        .build()
                        .key("add-component-btn")
                        .on_click_event(clone!([self => ws], move |_| {
                            ws.add_component();
                            EventResult::Consume
                        })),
                )
                .build()
                .fill_width(),
        );

        let content = vstack(items)
            .gap(Space::Xs)
            .build()
            .with_style(|s| {
                s.width_percent(100.0).padding_edges(
                    Space::Xs,
                    Space::Sm,
                    Space::Md,
                    Space::Px(12.0),
                )
            })
            .role(Role::List)
            .label("Components");
        let scrollable = scroll_view(content)
            .controller(&self.screen_list_scroll)
            .build()
            .fill_pane();

        let ctx_reg = self.build_component_context_menu_registration();
        panel()
            .corner_radius(Radius::None)
            .flush()
            .build(vec![header, scrollable])
            .with_style(|s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(lumina::Overflow::Hidden)
            })
            .user_data(ctx_reg)
            .role(Role::Navigation)
            .label("Component list")
    }

    fn build_component_row(
        &self,
        comp: &ComponentDef,
        inst_count: usize,
        is_active: bool,
        is_renaming: bool,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();
        let accent = crate::widget_render::COMPONENT_ACCENT;
        let (sel_bg, sel_fg, _) = crate::theme::selected_row_colors(&*theme);
        let text_color = if is_active { sel_fg } else { tc.text };
        let bg = if is_active {
            sel_bg
        } else {
            lumina::Color::TRANSPARENT
        };
        let hover_bg = if is_active {
            sel_bg
        } else {
            theme.list().hover_background.unwrap_or(tc.hover_overlay)
        };
        let comp_id = comp.id.clone();

        let content: View = if is_renaming {
            text_input(&self.component_rename_buffer)
                .request_focus()
                .on_submit(clone!([self => ws], move |_| ws.commit_component_rename()))
                .on_blur(clone!([self => ws], move || ws.commit_component_rename()))
                .build()
                .with_style(|s| s.width_percent(100.0).flex_grow(1.0))
        } else {
            let count_lbl = Tooltip::new(format!(
                "Placed {inst_count} time{} in project screens",
                if inst_count == 1 { "" } else { "s" }
            ))
            .key(format!("comp-count-tip-{}", comp.id.0))
            .trigger(
                label(format!("{inst_count} used"))
                    .caption()
                    .color(tc.text_secondary)
                    .build(),
            )
            .build()
            .no_shrink();
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(vec![
                    widgets::icon(crate::icons::COMPONENT_ICON)
                        .size(13.0)
                        .color(if is_active { sel_fg } else { accent })
                        .build()
                        .with_style(|s| s.flex_shrink(0.0)),
                    label(&comp.name)
                        .body()
                        .color(text_color)
                        .truncate()
                        .build()
                        .flex_fill(),
                    count_lbl,
                ])
        };

        let mut row_style = Style::new()
            .row()
            .align(lumina::AlignItems::Center)
            .padding_vh(Space::Px(4.0), Space::Px(8.0))
            .width_percent(100.0)
            .background(bg)
            .corner_radius(Radius::Px(4.0))
            .cursor(CursorStyle::Pointer);
        if is_active {
            row_style = row_style.border_left(2.0, accent);
        }
        let mut row = View::new()
            .style(row_style)
            .child(content)
            .role(Role::ListItem)
            .label(&comp.name);
        if !is_renaming {
            row = row
                .hover_style(StyleOverride::new().background(hover_bg))
                .on_click_event(clone!([self.canvas => canvas, comp_id], move |_| {
                    canvas.edit_component(comp_id.clone());
                    EventResult::Consume
                }))
                .on_context_menu(clone!(
                    [
                        self.component_ctx_visible => ctx_vis,
                        self.component_ctx_position => ctx_pos,
                        self.component_ctx_target => ctx_target,
                        comp_id
                    ],
                    move |e| {
                        ctx_target.set(Some(comp_id.clone()));
                        ctx_pos.set((e.x, e.y));
                        ctx_vis.set(true);
                        EventResult::Consume
                    }
                ));
        } else {
            row = row.on_key_down(clone!([self => ws], move |e: &KeyEvent| {
                if matches!(e, KeyEvent::Down { key: Key::Escape, .. }) {
                    ws.cancel_component_rename();
                    return EventResult::Consume;
                }
                EventResult::Propagate
            }));
        }
        row
    }

    fn build_component_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = Rc::new(clone!([self => ws], move || {
            let target = ws.component_ctx_target.get_untracked();
            let close_signal = ws.component_ctx_visible.clone();
            let items: Vec<MenuEntry> = if let Some(cid) = target {
                let inst_count = ws.project.get_untracked().component_instance_count(&cid);
                let mut entries = vec![
                    menu_item("Edit Master")
                        .action(clone!([ws, cid], move || ws.canvas.edit_component(cid.clone())))
                        .into(),
                    menu_item("Rename\u{2026}")
                        .action(clone!([ws, cid], move || ws.begin_component_rename(&cid)))
                        .into(),
                    menu_item("Duplicate")
                        .action(clone!([ws, cid], move || ws.duplicate_component(&cid)))
                        .into(),
                    menu_separator(),
                ];
                if inst_count > 0 {
                    entries.push(
                        menu_item(format!("Delete & Detach ({inst_count})"))
                            .action(clone!([ws, cid], move || ws.delete_component(&cid, true)))
                            .into(),
                    );
                }
                entries.push(
                    menu_item("Delete Component")
                        .action(clone!([ws, cid], move || ws.delete_component(&cid, false)))
                        .into(),
                );
                entries
            } else {
                vec![
                    menu_item("New Component")
                        .action(clone!([ws], move || ws.add_component()))
                        .into(),
                ]
            };
            menu(items).close_signal(&close_signal).build()
        }));
        OverlayRegistration::ContextMenu(ContextMenuRegistration::new(
            self.component_ctx_visible.clone(),
            self.component_ctx_position.clone(),
            content,
        ))
    }

    pub fn begin_component_rename(&self, id: &ComponentId) {
        let name = self
            .project
            .get_untracked()
            .component_by_id(id)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        self.component_rename_buffer.set(&name);
        self.component_rename_target.set(Some(id.clone()));
    }

    pub fn commit_component_rename(&self) {
        if let Some(cid) = self.component_rename_target.get_untracked() {
            let value = self.component_rename_buffer.get();
            self.rename_component(&cid, &value);
            self.component_rename_target.set(None);
        }
    }

    pub fn cancel_component_rename(&self) {
        self.component_rename_target.set(None);
    }

    // ── Project search (Cmd+F) ─────────────────────────────────────────────

    /// Toggles the search palette. When opening, the query is cleared so
    /// Cmd+F always starts fresh rather than resuming a previous search.
    /// The text_input auto-focuses via its `.focused(true)` flag during the
    /// next build pass.
    pub fn toggle_search(&self) {
        let visible = self.search_visible.get_untracked();
        if visible {
            self.close_search();
        } else {
            self.open_search();
        }
    }

    /// Opens the search palette and resets the query and highlight index.
    pub fn open_search(&self) {
        self.search_query.set("");
        self.search_selected_idx.set(0);
        self.search_visible.set(true);
    }

    /// Closes the search palette without selecting anything.
    pub fn close_search(&self) {
        self.search_visible.set(false);
    }

    /// Handles Escape while the search palette is open: clears a non-empty
    /// query on the first press, and closes the palette on the second press.
    pub fn handle_search_escape(&self) {
        if !self.search_query.get_untracked().is_empty() {
            self.search_query.set("");
            self.search_selected_idx.set(0);
        } else {
            self.close_search();
        }
    }

    /// Jumps to a search hit: activates its screen or component, selects the node,
    /// zooms-to-selection so it lands in view, and closes the palette.
    pub(super) fn pick_search_hit(&self, hit: &crate::description::SearchHit) {
        let proj = self.project.get_untracked();
        if let Some(ref cid) = hit.component_id {
            if proj.component_by_id(cid).is_none() {
                return;
            }
            self.left_top_tab.set(LeftTopTab::Components);
            self.active_component.set(Some(cid.clone()));
            if self.mode.get_untracked() != WorkspaceMode::Screens {
                self.mode.set(WorkspaceMode::Screens);
            }
            let mut sel = std::collections::HashSet::new();
            sel.insert(hit.node_id.clone());
            self.canvas.selection.set(sel);
            self.canvas.zoom_to_selection();
            self.close_search();
            return;
        }
        let Some(screen) = proj.screens.get(hit.screen_idx) else {
            // Result stale — refuse rather than panic.
            return;
        };
        self.active_component.set(None);
        self.active_screen.set_unchecked(hit.screen_idx);
        if self.mode.get_untracked() != WorkspaceMode::Screens {
            self.mode.set(WorkspaceMode::Screens);
        }
        self.canvas.activate_states_for_node(screen, &hit.node_id);
        let mut sel = std::collections::HashSet::new();
        sel.insert(hit.node_id.clone());
        self.canvas.selection.set(sel);
        self.canvas.zoom_to_selection();
        self.close_search();
    }

    /// Builds the search palette — a floating card positioned near the top
    /// of the main area that shows the query input plus a scrollable result
    /// list with Up/Down/Enter keyboard navigation and click-outside dismiss.
    pub(super) fn build_search_palette(&self) -> View {
        if !self.search_visible.get() {
            return View::new().style(Style::new().absolute().width(0.0).height(0.0));
        }

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        // Results list. Live-filtered against the query. We cap the visible
        // set to something reasonable so a 1-char query on a huge project
        // can't bog the build down.
        let query = self.search_query.get();
        let proj = self.project.get();
        let hits = proj.search(&query);
        let result_count = hits.len();
        const MAX_VISIBLE_RESULTS: usize = 50;
        let visible_count = result_count.min(MAX_VISIBLE_RESULTS);
        let selected_idx = if visible_count == 0 {
            0
        } else {
            self.search_selected_idx.get().min(visible_count - 1)
        };

        // Query input — autofocuses on open so the user can start typing
        // immediately. Up/Down moves selection; Enter picks the highlighted hit.
        let input = text_input(&self.search_query)
            .placeholder("Search widgets by name, type, or text\u{2026}")
            .request_focus()
            .consume_vertical_arrows(false)
            .on_change(clone!([self.search_selected_idx => sel], move |_| sel.set(0)))
            .on_submit(clone!([self => ws], move |_| {
                let proj = ws.project.get_untracked();
                let hits = proj.search(&ws.search_query.get());
                let idx = ws
                    .search_selected_idx
                    .get_untracked()
                    .min(hits.len().saturating_sub(1));
                if let Some(hit) = hits.get(idx) {
                    ws.pick_search_hit(hit);
                }
            }))
            .build()
            .fill_width();

        let header = View::new()
            .style(
                Style::new()
                    .row()
                    .gap(Space::Px(8.0))
                    .align(lumina::AlignItems::Center)
                    .padding(Space::Px(12.0))
                    .width_percent(100.0)
                    .flex_shrink(0.0),
            )
            .child(input);

        let results_view: View = if query.trim().is_empty() {
            label("Start typing to search widgets across all screens.")
                .caption()
                .build()
                .with_style(|s| s.padding(Space::Px(12.0)))
        } else if hits.is_empty() {
            label("No widgets match your search.")
                .caption()
                .build()
                .with_style(|s| s.padding(Space::Px(12.0)))
        } else {
            let mut rows: Vec<View> = Vec::new();
            for (i, hit) in hits.iter().take(MAX_VISIBLE_RESULTS).enumerate() {
                rows.push(self.build_search_result_row(hit, i == selected_idx, tc));
            }
            if result_count > MAX_VISIBLE_RESULTS {
                rows.push(
                    label(format!(
                        "\u{2026} and {} more (refine your search)",
                        result_count - MAX_VISIBLE_RESULTS
                    ))
                    .caption()
                    .build()
                    .with_style(|s| s.padding(Space::Px(8.0))),
                );
            }
            scroll_view(vstack(rows).gap(Space::None).build().fill_width())
                .controller(&self.search_results_scroll)
                .external_bounds()
                .build()
                .with_style(|s| s.width_percent(100.0).max_height(360.0))
        };

        let card = panel()
            .flush()
            .elevation(lumina_ui::ShadowLevel::Lg)
            .background(tc.surface_elevated)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(10.0))
            .shadow(32.0)
            .shadow_color(lumina::Color::BLACK.with_alpha(0.25))
            .build(vec![header, divider().build(), results_view])
            .with_style(|s| s.width(520.0).overflow(lumina::Overflow::Hidden))
            .role(Role::Dialog)
            .label("Search project")
            .on_click_event(|_| EventResult::Consume)
            .on_key_down(clone!(
                [self => ws, self.search_selected_idx => sel],
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    if key == Key::Escape {
                        ws.handle_search_escape();
                        return EventResult::Consume;
                    }
                    if visible_count == 0 {
                        return EventResult::Propagate;
                    }
                    let current = sel.get_untracked().min(visible_count - 1);
                    match key {
                        Key::Down => {
                            sel.set((current + 1).min(visible_count - 1));
                            EventResult::Consume
                        }
                        Key::Up => {
                            sel.set(current.saturating_sub(1));
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            ));

        // Full-window transparent click-outside backdrop hosting the card,
        // elevated above all canvas artboard headers and badges (`z_index <= 120`).
        View::new()
            .key("search-palette-backdrop")
            .style(
                Style::new()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .top(0.0)
                    .bottom(0.0)
                    .z_index(200.0)
                    .padding_top(Space::Px(80.0))
                    .row()
                    .justify(lumina::JustifyContent::Center)
                    .align(lumina::AlignItems::Start),
            )
            .on_click_event(clone!([self => ws], move |_| {
                ws.close_search();
                EventResult::Consume
            }))
            .child(card)
    }

    /// Builds one clickable row in the search results list.
    fn build_search_result_row(
        &self,
        hit: &crate::description::SearchHit,
        is_selected: bool,
        tc: &lumina_ui::theme::ThemeColors,
    ) -> View {
        let display = hit.display_name.clone();
        let subtitle = match &hit.snippet {
            Some(snippet) => format!(
                "{} \u{2022} {} \u{2022} {}",
                hit.type_name, hit.screen_name, snippet
            ),
            None => format!("{} \u{2022} {}", hit.type_name, hit.screen_name),
        };

        let theme = ThemeContext::current_theme();
        let (sel_bg, sel_fg, sel_bar) = crate::theme::selected_row_colors(&*theme);
        let main_line = label(&display)
            .body()
            .color(if is_selected { sel_fg } else { tc.text })
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0));
        let sub_line = label(&subtitle)
            .caption()
            .truncate()
            .build()
            .with_style(|s| s.min_width(0.0));

        let content = vstack(vec![main_line, sub_line])
            .gap(Space::Xs)
            .build()
            .fill_width();

        let bg = if is_selected {
            sel_bg
        } else {
            lumina::Color::TRANSPARENT
        };
        let hover_bg = if is_selected {
            sel_bg
        } else {
            theme.list().hover_background.unwrap_or(tc.hover_overlay)
        };

        let mut row_style = Style::new()
            .row()
            .align(lumina::AlignItems::Center)
            .width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(12.0))
            .background(bg)
            .cursor(CursorStyle::Pointer);
        if is_selected {
            row_style = row_style.border_left(2.0, sel_bar);
        }

        View::new()
            .style(row_style)
            .child(content)
            .hover_style(StyleOverride::new().background(hover_bg))
            .on_click_event(clone!([self => ws, hit], move |_| {
                ws.pick_search_hit(&hit);
                EventResult::Consume
            }))
            .role(Role::ListItem)
            .label(&hit.display_name)
    }
}
