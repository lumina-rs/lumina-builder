//! Icon Browser panel (§2.2) — searchable browser for bundled & custom SVG icon sets.
//!
//! Displays icons from `lumina-ui`'s `EmbeddedIconSet`-backed **Lucide** and
//! **Material** sets plus any user-provided SVG directories configured on
//! `Project::icon_dirs`. Every icon row is draggable onto the canvas (inserting
//! a `Widget::Icon` into a container or assigning directly to a `Button`,
//! `IconButton`, `Icon`, `Menu`, or `TreeView` icon slot) and click-to-insert /
//! click-to-assign.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{AlignItems, CursorStyle, DragData, EventResult, Overflow, Signal, Style, View};
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::Radius;
use lumina_ui::layout::{divider, hstack, label, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::ControlSize;
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::widgets::{ButtonVariant, button};
use lumina_ui::widgets::{
    ListItem, ListState, TextFieldState, ToastHost, ToastVariant, draggable, icon_button,
    list_view, panel, select, text_input, toast,
};

use crate::assets::{
    AssetStore, IconDragPayload, IconEntry, assign_icon_to_widget, render_resolved_icon,
    widget_accepts_icon_slot,
};
use crate::description::{Project, Widget, WidgetNode};
use crate::edit;
use crate::project_file::ProjectFile;
use crate::undo::UndoStack;

/// State for the searchable Icon Browser panel in the left sidebar.
#[derive(Clone)]
pub struct IconBrowserState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    assets: Rc<RefCell<AssetStore>>,
    assets_revision: Signal<u64>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    project_file: Rc<RefCell<ProjectFile>>,
    search: TextFieldState,
    set_index: Signal<Option<usize>>,
    set_open: Signal<bool>,
    pub(crate) list_state: ListState,
}

impl IconBrowserState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        assets: Rc<RefCell<AssetStore>>,
        assets_revision: Signal<u64>,
        project_file: Rc<RefCell<ProjectFile>>,
    ) -> Self {
        Self {
            project,
            active_screen,
            selection,
            undo,
            toasts,
            assets,
            assets_revision,
            project_file,
            search: TextFieldState::new(""),
            set_index: Signal::new(Some(0)),
            set_open: Signal::new(false),
            list_state: ListState::new(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn project_dir(&self) -> Option<std::path::PathBuf> {
        self.project_file
            .borrow()
            .path
            .as_deref()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
    }

    /// Assigns `icon_ref` to the currently selected widget if it accepts an
    /// icon slot, or inserts a new `Widget::Icon` into the active container.
    fn apply_or_insert_icon(&self, icon_ref: String) {
        let screen_idx = self.active_screen.get_untracked();
        let sel = self.selection.get_untracked();
        let selected_id = if sel.len() == 1 {
            sel.iter().next().cloned()
        } else {
            None
        };

        let assigns_slot = selected_id.as_deref().is_some_and(|sid| {
            let proj = self.project.get_untracked();
            proj.screens
                .get(screen_idx)
                .and_then(|s| s.root.find_node(sid))
                .is_some_and(|n| widget_accepts_icon_slot(&n.widget))
        });

        if assigns_slot && let Some(sid) = selected_id {
            let icon_clone = icon_ref.clone();
            let sid_clone = sid.clone();
            if edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
                if let Some(screen) = proj.screens.get_mut(screen_idx)
                    && let Some(node) = screen.root.find_node_mut(&sid_clone)
                {
                    assign_icon_to_widget(&mut node.widget, &icon_clone);
                }
            }) {
                self.toasts.show(
                    toast(format!("Assigned icon \"{icon_ref}\"")).variant(ToastVariant::Success),
                    std::time::Duration::from_secs(2),
                );
            }
            return;
        }

        let new_node = WidgetNode::new(Widget::Icon {
            name: icon_ref.clone(),
            size: Some(24.0),
            color: None,
        });
        let new_id = new_node.id.0.clone();
        let target_sel = selected_id;
        if edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            let Some(screen) = proj.screens.get_mut(screen_idx) else {
                return;
            };
            let target_id = target_sel.as_deref().and_then(|sid| {
                if screen
                    .root
                    .find_node(sid)
                    .is_some_and(|n| n.widget.is_container())
                {
                    Some(sid.to_string())
                } else {
                    screen.root.find_parent_of(sid).map(|p| p.0.id.0.clone())
                }
            });
            if let Some(target) = target_id
                .as_deref()
                .and_then(|tid| screen.root.find_node_mut(tid))
            {
                target.children.push(new_node);
            } else {
                screen.root.children.push(new_node);
            }
        }) {
            self.selection.update(|s| {
                s.clear();
                s.insert(new_id);
            });
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn add_svg_folder(&self) {
        let dir = self.project_dir();
        let mut cfg = lumina::FileDialogConfig::new().title("Select SVG Icon Folder");
        if let Some(ref d) = dir {
            cfg = cfg.directory(d.clone());
        }
        let Some(picked) = lumina::FileDialog::open_directory(cfg) else {
            return;
        };
        let stored = crate::assets::make_project_relative(&picked, dir.as_deref());
        let stored_check = stored.clone();
        if edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if !proj.icon_dirs.iter().any(|d| d == &stored_check) {
                proj.icon_dirs.push(stored_check);
            }
        }) {
            let proj = self.project.get_untracked();
            self.assets
                .borrow_mut()
                .icons
                .reload_user_dirs(&proj.icon_dirs, dir.as_deref());
            self.assets_revision.update(|r| *r = r.wrapping_add(1));
            self.toasts.show(
                toast(format!("Added icon folder \"{stored}\"")).variant(ToastVariant::Success),
                std::time::Duration::from_secs(3),
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn remove_svg_folder(&self, configured: String) {
        let dir = self.project_dir();
        let removed_label = configured.clone();
        if edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            proj.icon_dirs.retain(|d| d != &configured);
        }) {
            let proj = self.project.get_untracked();
            self.assets
                .borrow_mut()
                .icons
                .reload_user_dirs(&proj.icon_dirs, dir.as_deref());
            self.set_index.set(Some(0));
            self.assets_revision.update(|r| *r = r.wrapping_add(1));
            self.toasts.show(
                toast(format!("Removed icon folder \"{removed_label}\"")),
                std::time::Duration::from_secs(2),
            );
        }
    }

    /// Builds the Icon Browser panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let caption = theme.text_style(TextTier::Caption);

        #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
        let proj = self.project.get();
        let _ = self.assets_revision.get();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self.project_dir();
            self.assets.borrow_mut().sync_project(&proj, dir.as_deref());
        }

        let set_options = self.assets.borrow().icons.set_options();
        let option_labels: Vec<String> = set_options.iter().map(|(_, lbl)| lbl.clone()).collect();
        let option_refs: Vec<&str> = option_labels.iter().map(String::as_str).collect();
        let active_idx = self
            .set_index
            .get()
            .filter(|&i| i < set_options.len())
            .unwrap_or(0);
        let active_set_id = set_options
            .get(active_idx)
            .map(|(id, _)| id.as_str())
            .unwrap_or("all");

        // ── Set filter dropdown + Folder button on one compact row ──────
        let set_picker = select(&option_refs, &self.set_index, &self.set_open)
            .size(ControlSize::Small)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut top_row_children = vec![set_picker];
        #[cfg(not(target_arch = "wasm32"))]
        {
            let st = self.clone();
            top_row_children.push(
                button("+ Folder")
                    .variant(ButtonVariant::Secondary)
                    .size(ControlSize::Small)
                    .build()
                    .on_click(move || st.add_svg_folder()),
            );
        }
        let top_row = hstack(top_row_children)
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0));

        // ── Search input ────────────────────────────────────────────────
        let search_text = self.search.get();
        let search_input = text_input(&self.search)
            .key("icon-browser-search")
            .size(ControlSize::Small)
            .placeholder("Search icons\u{2026}")
            .consume_vertical_arrows(false)
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));
        let search_bar = if search_text.is_empty() {
            search_input.with_style(|s| s.width_percent(100.0))
        } else {
            let clear_btn =
                icon_button(lumina_ui::WidgetIcons::builtin().close, "Clear icon search")
                    .size(12.0)
                    .color(tc.text_secondary)
                    .build()
                    .on_click_event({
                        let search = self.search.clone();
                        move |_| {
                            search.set("");
                            EventResult::Consume
                        }
                    });
            hstack(vec![search_input, clear_btn])
                .gap(Space::Xs)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0))
        };

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut header_children = vec![top_row, search_bar];

        // ── Configured custom SVG folders (removable) ───────────────────
        #[cfg(not(target_arch = "wasm32"))]
        {
            let summaries = self.assets.borrow().icons.user_dir_summaries();
            if !summaries.is_empty() {
                let mut folder_rows: Vec<View> = Vec::with_capacity(summaries.len());
                for (configured, lbl, count, err) in summaries {
                    let st = self.clone();
                    let cfg_rm = configured.clone();
                    let detail = if err.is_some() {
                        format!("{lbl} (missing)")
                    } else {
                        format!("{lbl} ({count})")
                    };
                    let detail_color = if err.is_some() {
                        tc.error
                    } else {
                        tc.text_secondary
                    };
                    let row = hstack(vec![
                        label(&detail)
                            .typography(caption)
                            .color(detail_color)
                            .truncate()
                            .build()
                            .with_style(|s| s.flex_grow(1.0).min_width(0.0)),
                        icon_button(
                            lumina_ui::WidgetIcons::builtin().close,
                            format!("Remove icon folder {lbl}"),
                        )
                        .size(10.0)
                        .color(tc.text_secondary)
                        .build()
                        .on_click_event(move |_| {
                            st.remove_svg_folder(cfg_rm.clone());
                            EventResult::Consume
                        }),
                    ])
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding_vh(Space::Px(2.0), Space::Px(6.0))
                            .background(tc.surface)
                            .corner_radius(Radius::Sm)
                    });
                    folder_rows.push(row);
                }
                header_children.push(
                    vstack(folder_rows)
                        .gap(Space::Px(3.0))
                        .build()
                        .with_style(|s| s.width_percent(100.0)),
                );
            }
        }

        let header_block = vstack(header_children)
            .gap(Space::Xs)
            .build()
            .with_style(|s| {
                s.width_percent(100.0).flex_shrink(0.0).padding_edges(
                    Space::Sm,
                    Space::Px(10.0),
                    Space::Sm,
                    Space::Px(10.0),
                )
            });

        // ── Filtered icon list via list_view ────────────────────────────
        let entries: Vec<IconEntry> = self
            .assets
            .borrow()
            .icons
            .search(active_set_id, &search_text);
        let list_body = if entries.is_empty() {
            let empty_msg = if search_text.trim().is_empty() {
                "No icons in this folder."
            } else {
                "No icons match your search."
            };
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                        .padding(Space::Md),
                )
                .child(
                    label(empty_msg)
                        .typography(caption)
                        .color(tc.text_secondary)
                        .build(),
                )
        } else {
            let list_items: Vec<ListItem<IconEntry>> = entries
                .into_iter()
                .enumerate()
                .map(|(i, e)| ListItem::new(i as u64, e))
                .collect();
            let refs_for_activate: Rc<Vec<String>> = Rc::new(
                list_items
                    .iter()
                    .map(|it| it.data.reference.clone())
                    .collect(),
            );
            let st_activate = self.clone();
            let text_col = tc.text;
            let secondary_col = tc.text_secondary;
            let primary_col = tc.primary;

            let lv = list_view(&self.list_state, list_items, move |entry, selected| {
                let icon_col = if selected { primary_col } else { text_col };
                let row = hstack(vec![
                    render_resolved_icon(&entry.resolved, 16.0, icon_col)
                        .with_style(|s| s.flex_shrink(0.0).pointer_events(false)),
                    label(&entry.display_name)
                        .typography(body)
                        .color(text_col)
                        .truncate()
                        .build()
                        .with_style(|s| s.flex_grow(1.0).min_width(0.0).pointer_events(false)),
                    label(&entry.set_label)
                        .typography(caption)
                        .color(secondary_col)
                        .build()
                        .with_style(|s| s.flex_shrink(0.0).pointer_events(false)),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .padding_vh(Space::Px(2.0), Space::Px(4.0))
                        .cursor(CursorStyle::Grab)
                });

                let tip_text = format!(
                    "{} ({}) \u{2014} double-click or drag to add",
                    entry.display_name, entry.set_label
                );
                let with_tip = Tooltip::new(tip_text)
                    .trigger(row)
                    .delay_group("icon-browser")
                    .build()
                    .with_style(|s| s.width_percent(100.0));

                let drag_payload = DragData::new(IconDragPayload {
                    icon_name: entry.reference.clone(),
                });

                draggable(with_tip, drag_payload)
                    .build()
                    .with_style(|s| s.width_percent(100.0))
            })
            .key("icon-browser-list")
            .item_height(30.0)
            .on_activate(move |id| {
                if let Some(icon_ref) = refs_for_activate.get(id as usize) {
                    st_activate.apply_or_insert_icon(icon_ref.clone());
                }
            })
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
            });

            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                        .overflow(Overflow::Hidden),
                )
                .child(lv)
        };

        panel()
            .flush()
            .build(vec![header_block, divider().build(), list_body])
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .column()
                    .gap(Space::Px(0.0))
            })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::description::ButtonVariant;
    use crate::theme::StudioTheme;
    use lumina::ViewTree;
    use lumina_ui::theme::ThemeContext;

    fn test_browser(project: Project) -> IconBrowserState {
        let file = Rc::new(RefCell::new(ProjectFile::untitled(&project)));
        IconBrowserState::new(
            Signal::new(project),
            Signal::new(0),
            Signal::new(HashSet::new()),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
            Rc::new(RefCell::new(AssetStore::new())),
            Signal::new(0),
            file,
        )
    }

    #[test]
    fn icon_browser_layout_has_non_collapsed_divider_and_bounded_list() {
        let theme = StudioTheme::light();
        ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));

        let browser = test_browser(Project::new("IconLayout"));
        let root = View::new()
            .style(Style::new().size(220.0, 420.0).column())
            .child(browser.build());
        let mut tree = ViewTree::new(root).expect("tree");
        tree.compute_layout(220.0, 420.0).expect("layout");

        let panel_view = &tree.root().child_views()[0];
        assert_eq!(
            panel_view.child_views().len(),
            3,
            "header, divider, list body"
        );
        let header_b = tree.get_bounds(panel_view.child_views()[0].id()).unwrap();
        let div_b = tree.get_bounds(panel_view.child_views()[1].id()).unwrap();
        let body_b = tree.get_bounds(panel_view.child_views()[2].id()).unwrap();

        assert!(header_b.height > 40.0, "header should have height");
        assert!(
            div_b.height >= 1.0,
            "divider must not collapse: {}",
            div_b.height
        );
        assert!(
            body_b.height > 150.0,
            "list body should fill remaining space: {}",
            body_b.height
        );
        assert!(
            body_b.y >= header_b.y + header_b.height,
            "list body must not overlap header"
        );
    }

    #[test]
    fn apply_or_insert_assigns_to_selected_button_or_inserts_icon() {
        let mut proj = Project::new("IconAssign");
        let btn = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let btn_id = btn.id.0.clone();
        proj.screens[0].root.children.push(btn);

        let browser = test_browser(proj);
        browser.selection.update(|s| {
            s.insert(btn_id.clone());
        });
        browser.apply_or_insert_icon("lucide:save".to_string());

        let updated = browser.project.get_untracked();
        let node = updated.screens[0].root.find_node(&btn_id).unwrap();
        assert!(matches!(
            node.widget,
            Widget::Button { icon: Some(ref s), .. } if s == "lucide:save"
        ));

        // With nothing selected, inserts a new Widget::Icon into the screen root.
        browser.selection.update(|s| s.clear());
        browser.apply_or_insert_icon("material:home".to_string());
        let updated2 = browser.project.get_untracked();
        assert_eq!(updated2.screens[0].root.children.len(), 2);
        assert!(matches!(
            updated2.screens[0].root.children[1].widget,
            Widget::Icon { ref name, .. } if name == "material:home"
        ));
    }
}
