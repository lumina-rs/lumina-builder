//! Project Asset Sidebar & Broken-Reference Re-link Dialog (§2.3).
//!
//! Lists every image and icon referenced across the current project in a
//! `tree_view`, surfaces broken image references with warning badges, supports
//! dragging project images onto the canvas, jumps directly to referencing
//! widgets on click, and provides a `dialog_shell` modal to re-link broken
//! image paths across all usages in one undoable edit.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{
    AlignItems, CursorStyle, DragData, EventResult, Overflow, Signal, Style, View, clone,
};
use lumina_ui::ScrollController;
use lumina_ui::layout::{divider, hstack, label, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, ControlSize, TextFieldState, ToastHost, TreeNode, alert, button,
    dialog_shell, draggable, icon, panel, scroll_view, text_input, tree_view, with_control_size,
};

use crate::assets::{
    AssetStore, AssetUsage, ImageAssetHealth, ImageDragPayload, ImagePlayback, format_bytes,
    relink_image_source, render_icon_by_name, render_image_thumbnail, render_image_view,
    scan_project_assets,
};
use crate::description::{ImageFit, Project};
use crate::edit;
use crate::project_file::ProjectFile;
use crate::undo::UndoStack;

/// Callback fired when the user clicks an asset usage row `(screen_idx, node_id)`.
type RevealNodeCallback = Rc<dyn Fn(usize, String)>;
/// Callback fired when the user clicks "+ Image" in the Asset Sidebar header.
#[cfg(not(target_arch = "wasm32"))]
type ImportImagesCallback = Rc<dyn Fn(Vec<std::path::PathBuf>)>;

/// Data carried by each node in the Project Asset Sidebar `tree_view`.
#[derive(Clone)]
enum AssetTreeItem {
    /// Category folder (`"Images"` or `"Icons"`).
    Category {
        title: String,
        count: usize,
        broken: usize,
    },
    /// Deduplicated image asset entry.
    Image {
        source: String,
        usage_count: usize,
        health: ImageAssetHealth,
    },
    /// Deduplicated icon asset entry.
    Icon {
        name: String,
        usage_count: usize,
        resolved_set: Option<String>,
    },
    /// Individual widget reference underneath an image or icon entry.
    Usage(AssetUsage),
}

/// State for the Project Asset Sidebar and its Re-link modal dialog.
#[derive(Clone)]
pub struct AssetSidebarState {
    project: Signal<Project>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    assets: Rc<RefCell<AssetStore>>,
    assets_revision: Signal<u64>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    project_file: Rc<RefCell<ProjectFile>>,
    expanded: Signal<HashSet<u64>>,
    scroll: ScrollController,
    on_reveal_node: Option<RevealNodeCallback>,
    #[cfg(not(target_arch = "wasm32"))]
    on_import_images: Option<ImportImagesCallback>,
    // ── Re-link Broken Asset dialog state ───────────────────────────────
    pub relink_visible: Signal<bool>,
    relink_old_source: Signal<String>,
    relink_new_source: TextFieldState,
    relink_usage_count: Signal<usize>,
}

const CAT_IMAGES_ID: u64 = 1;
const CAT_ICONS_ID: u64 = 2;

/// Deterministic 64-bit FNV-1a hash with high bit set so asset tree node IDs
/// stay stable across edits and never collide with `CAT_IMAGES_ID` / `CAT_ICONS_ID`.
fn stable_asset_node_id(tag: u8, key: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(tag);
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h | (1u64 << 63)
}

impl AssetSidebarState {
    pub fn new(
        project: Signal<Project>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        assets: Rc<RefCell<AssetStore>>,
        assets_revision: Signal<u64>,
        project_file: Rc<RefCell<ProjectFile>>,
    ) -> Self {
        let mut expanded = HashSet::new();
        expanded.insert(CAT_IMAGES_ID);
        expanded.insert(CAT_ICONS_ID);
        Self {
            project,
            undo,
            toasts,
            assets,
            assets_revision,
            project_file,
            expanded: Signal::new(expanded),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("assets-sidebar"),
            on_reveal_node: None,
            #[cfg(not(target_arch = "wasm32"))]
            on_import_images: None,
            relink_visible: Signal::new(false),
            relink_old_source: Signal::new(String::new()),
            relink_new_source: TextFieldState::new(""),
            relink_usage_count: Signal::new(0),
        }
    }

    /// Connects clicking a usage row to switch screens and select the widget.
    pub fn with_reveal_node(mut self, f: impl Fn(usize, String) + 'static) -> Self {
        self.on_reveal_node = Some(Rc::new(f));
        self
    }

    /// Connects the "+ Image" button to the workspace's image import handler.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn with_import_images(mut self, f: impl Fn(Vec<std::path::PathBuf>) + 'static) -> Self {
        self.on_import_images = Some(Rc::new(f));
        self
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

    /// Opens the Re-link modal for a broken image source path.
    pub fn open_relink(&self, old_source: String, usage_count: usize) {
        self.relink_old_source.set(old_source.clone());
        self.relink_new_source.set(&old_source);
        self.relink_usage_count.set(usage_count);
        self.relink_visible.set(true);
    }

    /// Closes the Re-link modal without modifying the project.
    pub fn close_relink(&self) {
        self.relink_visible.set(false);
    }

    /// Commits the re-link across all matching `Widget::Image` nodes.
    fn commit_relink(&self) -> bool {
        let old_src = self.relink_old_source.get_untracked();
        let new_src = self.relink_new_source.get_untracked().trim().to_string();
        if old_src.is_empty() || new_src.is_empty() || old_src == new_src {
            self.toasts
                .warning("Enter a different non-empty image path to re-link");
            return false;
        }
        let updated_count = Rc::new(RefCell::new(0usize));
        let ok = edit::commit(
            &self.project,
            &self.undo,
            &self.toasts,
            clone!(
                [updated_count => count_slot, old_src => old_c, new_src => new_c],
                move |proj| {
                    *count_slot.borrow_mut() = relink_image_source(proj, &old_c, &new_c);
                }
            ),
        );
        if ok {
            self.assets.borrow_mut().clear_image_cache();
            self.assets_revision.update(|r| *r = r.wrapping_add(1));
            self.relink_visible.set(false);
            let n = *updated_count.borrow();
            self.toasts.success(format!(
                "Re-linked {n} widget{} to \"{new_src}\"",
                if n == 1 { "" } else { "s" }
            ));
            true
        } else {
            false
        }
    }

    /// Builds the Project Asset Sidebar panel view.
    pub fn build(&self) -> View {
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let proj = self.project.get();
        let _ = self.assets_revision.get();

        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        #[cfg(not(target_arch = "wasm32"))]
        let report = {
            let mut store = self.assets.borrow_mut();
            scan_project_assets(&proj, &mut store, proj_dir.as_deref())
        };
        #[cfg(target_arch = "wasm32")]
        let report = {
            let mut store = self.assets.borrow_mut();
            scan_project_assets(&proj, &mut store)
        };

        let broken_images = report.broken_image_count();

        // ── Compact summary + Import action row (tab bar above already labels Assets) ──
        let summary_text = format!(
            "{} image{} \u{00B7} {} icon{}",
            report.images.len(),
            if report.images.len() == 1 { "" } else { "s" },
            report.icons.len(),
            if report.icons.len() == 1 { "" } else { "s" },
        );
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut action_row_children =
            vec![label(summary_text).caption().truncate().build().flex_fill()];
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(ref import_cb) = self.on_import_images {
            action_row_children.push(
                Tooltip::new("Import an image file into the project")
                    .trigger(
                        button("Image")
                            .icon(lumina_ui::WidgetIcons::builtin().plus)
                            .variant(ButtonVariant::Secondary)
                            .on_click(clone!([import_cb => cb, proj_dir => dir], move || {
                                let mut cfg = lumina::FileDialogConfig::new()
                                    .title("Import Image")
                                    .filter(lumina::FileFilter::IMAGE);
                                if let Some(ref d) = dir {
                                    cfg = cfg.directory(d.clone());
                                }
                                let cb_open = cb.clone();
                                lumina::FileDialog::present_open_file(cfg, move |picked| {
                                    if let Some(picked) = picked {
                                        cb_open(vec![picked]);
                                    }
                                });
                            }))
                            .build(),
                    )
                    .build()
                    .no_shrink(),
            );
        }

        let mut header_children = vec![
            hstack(action_row_children)
                .gap(Space::Xs)
                .build()
                .fill_width(),
        ];

        // ── Broken-reference banner ─────────────────────────────────────
        if broken_images > 0 {
            let first_broken = report.broken_images().into_iter().next().cloned();
            let relink_btn = button("Re-link\u{2026}")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st_relink], move || {
                    if let Some(ref entry) = first_broken {
                        st_relink.open_relink(entry.source.clone(), entry.usages.len());
                    }
                }))
                .build();
            let banner = alert(format!(
                "{broken_images} broken image{}",
                if broken_images == 1 { "" } else { "s" }
            ))
            .variant(AlertVariant::Error)
            .compact()
            .trailing(relink_btn)
            .build();
            header_children.push(banner);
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

        // ── Tree view of Images + Icons ─────────────────────────────────
        let body_view = if report.images.is_empty() && report.icons.is_empty() {
            View::new()
                .style(
                    Style::new()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                        .padding(Space::Md),
                )
                .child(
                    vstack(vec![
                        label("No assets used yet").body().secondary()
                            .build(),
                        label("Drop PNG, JPEG, or SVG files onto the canvas, or add icons from the Icons tab.").caption()
                            .build(),
                    ])
                    .gap(Space::Xs)
                    .build(),
                )
        } else {
            let mut image_nodes: Vec<TreeNode<AssetTreeItem>> = Vec::new();
            for entry in &report.images {
                let entry_id = stable_asset_node_id(1, &entry.source);
                let usage_children: Vec<TreeNode<AssetTreeItem>> = entry
                    .usages
                    .iter()
                    .enumerate()
                    .map(|(ui, u)| {
                        let uid = stable_asset_node_id(
                            2,
                            &format!("{}:{}:{}:{}", entry.source, u.screen_idx, u.node_id, ui),
                        );
                        TreeNode::leaf(uid, AssetTreeItem::Usage(u.clone()))
                    })
                    .collect();
                image_nodes.push(
                    TreeNode::new(
                        entry_id,
                        AssetTreeItem::Image {
                            source: entry.source.clone(),
                            usage_count: entry.usages.len(),
                            health: entry.health.clone(),
                        },
                    )
                    .children(usage_children),
                );
            }

            let mut icon_nodes: Vec<TreeNode<AssetTreeItem>> = Vec::new();
            for entry in &report.icons {
                let entry_id = stable_asset_node_id(3, &entry.name);
                let usage_children: Vec<TreeNode<AssetTreeItem>> = entry
                    .usages
                    .iter()
                    .enumerate()
                    .map(|(ui, u)| {
                        let uid = stable_asset_node_id(
                            4,
                            &format!("{}:{}:{}:{}", entry.name, u.screen_idx, u.node_id, ui),
                        );
                        TreeNode::leaf(uid, AssetTreeItem::Usage(u.clone()))
                    })
                    .collect();
                icon_nodes.push(
                    TreeNode::new(
                        entry_id,
                        AssetTreeItem::Icon {
                            name: entry.name.clone(),
                            usage_count: entry.usages.len(),
                            resolved_set: entry.resolved_set.clone(),
                        },
                    )
                    .children(usage_children),
                );
            }

            let root_nodes = vec![
                TreeNode::new(
                    CAT_IMAGES_ID,
                    AssetTreeItem::Category {
                        title: "Images".to_string(),
                        count: report.images.len(),
                        broken: broken_images,
                    },
                )
                .children(image_nodes),
                TreeNode::new(
                    CAT_ICONS_ID,
                    AssetTreeItem::Category {
                        title: "Icons".to_string(),
                        count: report.icons.len(),
                        broken: report.unresolved_icon_count(),
                    },
                )
                .children(icon_nodes),
            ];

            let text_col = tc.text;
            let secondary_col = tc.text_secondary;
            let error_col = tc.error;
            let warning_col = tc.warning;
            #[cfg(not(target_arch = "wasm32"))]
            let dir_for_thumb = proj_dir.clone();

            let tv = tree_view(
                &root_nodes,
                clone!(
                    [self.assets => assets_rc, self => st_row, self.on_reveal_node => reveal_cb],
                    move |item, _depth, _selected| {
                let t = ThemeContext::current_theme();
                match item {
                    AssetTreeItem::Category {
                        title,
                        count,
                        broken,
                    } => {
                        let mut parts = vec![
                            label(format!("{title} ({count})"))
                                .body()
                                .color(text_col)
                                .build()
                                .flex_fill(),
                        ];
                        if *broken > 0 {
                            let broken_tip = format!(
                                "{broken} broken image{}",
                                if *broken == 1 { "" } else { "s" }
                            );
                            parts.push(
                                Tooltip::new(broken_tip)
                                    .trigger(
                                        hstack([
                                            icon(lumina_ui::WidgetIcons::builtin().warning)
                                                .size(12.0)
                                                .color(error_col)
                                                .build(),
                                            label(broken.to_string())
                                                .caption()
                                                .color(error_col)
                                                .build(),
                                        ])
                                        .gap(Space::Px(3.0))
                                        .align(AlignItems::Center)
                                        .build(),
                                    )
                                    .build()
                                    .no_shrink(),
                            );
                        }
                        hstack(parts).gap(Space::Xs).build().fill_width()
                    }
                    AssetTreeItem::Image {
                        source,
                        usage_count,
                        health,
                    } => {
                        let short_name = source.rsplit(['/', '\\']).next().unwrap_or(source);
                        let is_missing = matches!(health, ImageAssetHealth::Missing { .. });
                        let thumb = if is_missing {
                            icon(lumina_ui::WidgetIcons::builtin().warning)
                                .size(16.0)
                                .color(error_col)
                                .build()
                                .no_shrink()
                        } else {
                            #[cfg(not(target_arch = "wasm32"))]
                            let status = assets_rc
                                .borrow_mut()
                                .load_image(source, dir_for_thumb.as_deref());
                            #[cfg(target_arch = "wasm32")]
                            let status = assets_rc.borrow_mut().load_image(source);
                            render_image_view(
                                &status,
                                source,
                                "",
                                Some(ImageFit::Cover),
                                None,
                                Some(3.0),
                                ImagePlayback::PAUSED,
                                crate::assets::ImageBoxSizing::fixed(18.0, 18.0),
                                &*t,
                            )
                            .no_shrink()
                        };

                        let (meta, is_animated) = match health {
                            ImageAssetHealth::Ok {
                                byte_len,
                                is_animated,
                                ..
                            } => {
                                let label = if *is_animated {
                                    format!(
                                        "Animated \u{00b7} \u{00d7}{usage_count} \u{00b7} {}",
                                        format_bytes(*byte_len)
                                    )
                                } else {
                                    format!(
                                        "\u{00d7}{usage_count} \u{00b7} {}",
                                        format_bytes(*byte_len)
                                    )
                                };
                                (label, *is_animated)
                            }
                            ImageAssetHealth::Missing { .. } => ("Missing".to_string(), false),
                        };

                        let name_tip = if is_missing {
                            format!("Missing image: {source}")
                        } else if is_animated {
                            format!("{source} \u{00B7} Animated \u{00B7} Drag onto canvas to place")
                        } else {
                            format!("{source} \u{00B7} Drag onto canvas to place")
                        };
                        let mut row_parts = vec![
                            thumb,
                            Tooltip::new(name_tip)
                                .trigger(
                                    label(short_name)
                                        .body()
                                        .color(if is_missing { error_col } else { text_col })
                                        .truncate()
                                        .build()
                                        .with_style(|s| s.min_width(0.0)),
                                )
                                .build()
                                .flex_fill(),
                            label(&meta)
                                .caption()
                                .color(if is_missing { error_col } else { secondary_col })
                                .build()
                                .no_shrink(),
                        ];

                        if is_missing {
                            let uc = *usage_count;
                            row_parts.push(
                                Tooltip::new("Re-link this broken image path across all referencing widgets")
                                    .trigger(
                                        button("Re-link\u{2026}")
                                            .variant(ButtonVariant::Secondary)
                                            .build()
                                            .on_click_event(clone!(
                                                [st_row => st_r, source => src_r],
                                                move |_| {
                                                    st_r.open_relink(src_r.clone(), uc);
                                                    EventResult::Consume
                                                }
                                            )),
                                    )
                                    .build()
                                    .no_shrink(),
                            );
                        }

                        let row = hstack(row_parts).gap(Space::Xs).build().with_style(|s| {
                            let s = s.width_percent(100.0);
                            if is_missing {
                                s
                            } else {
                                s.cursor(CursorStyle::Grab)
                            }
                        });

                        if is_missing {
                            row
                        } else {
                            draggable(
                                row,
                                DragData::new(ImageDragPayload {
                                    source: source.clone(),
                                }),
                            )
                            .build()
                        }
                    }
                    AssetTreeItem::Icon {
                        name,
                        usage_count,
                        resolved_set,
                    } => {
                        let preview = {
                            let store = assets_rc.borrow();
                            render_icon_by_name(
                                &store.icons,
                                name,
                                15.0,
                                if resolved_set.is_some() {
                                    text_col
                                } else {
                                    warning_col
                                },
                            )
                            .no_shrink()
                        };
                        let display_name = if resolved_set.is_some() {
                            name.split_once(':').map(|(_, short)| short).unwrap_or(name)
                        } else {
                            name.as_str()
                        };
                        let badge_text = match resolved_set {
                            Some(set) => format!("\u{00d7}{usage_count} \u{00b7} {set}"),
                            None => format!("\u{00d7}{usage_count} \u{00b7} glyph"),
                        };
                        hstack(vec![
                            preview,
                            label(display_name)
                                .body()
                                .color(text_col)
                                .truncate()
                                .build()
                                .flex_fill(),
                            label(&badge_text)
                                .caption()
                                .color(if resolved_set.is_some() {
                                    secondary_col
                                } else {
                                    warning_col
                                })
                                .build()
                                .no_shrink(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width()
                    }
                    AssetTreeItem::Usage(usage) => {
                        let text = format!("{} \u{203a} {}", usage.screen_name, usage.node_label);
                        let row = label(&text)
                            .caption()
                            .color(secondary_col)
                            .truncate()
                            .build()
                            .with_style(|s| {
                                s.width_percent(100.0)
                                    .min_width(0.0)
                                    .cursor(CursorStyle::Pointer)
                            });
                        if let Some(ref cb) = reveal_cb {
                            let screen_idx = usage.screen_idx;
                            row.on_click_event(clone!(
                                [cb, usage.node_id => nid],
                                move |_| {
                                    cb(screen_idx, nid.clone());
                                    EventResult::Consume
                                }
                            ))
                        } else {
                            row
                        }
                    }
                }
            }))
            .a11y_label(|item| match item {
                AssetTreeItem::Category { title, count, .. } => format!("{title} ({count})"),
                AssetTreeItem::Image { source, .. } => source.clone(),
                AssetTreeItem::Icon { name, .. } => name.clone(),
                AssetTreeItem::Usage(u) => format!("{} \u{203a} {}", u.screen_name, u.node_label),
            })
            .node_icon(|item, _has_children| match item {
                AssetTreeItem::Category { .. } => Some(lumina_ui::WidgetIcons::builtin().folder),
                AssetTreeItem::Image { .. }
                | AssetTreeItem::Icon { .. }
                | AssetTreeItem::Usage(_) => None,
            })
            .expanded_signal(self.expanded.clone())
            .indent_width(12.0)
            .build();

            scroll_view(tv)
                .controller(&self.scroll)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                        .overflow(Overflow::Hidden)
                })
        };

        panel()
            .flush()
            .build(vec![header_block, divider().build(), body_view])
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .column()
            })
    }

    /// Builds the Re-link Broken Asset modal dialog (`dialog_shell` + `Modal`).
    pub fn build_relink_modal(&self) -> View {
        let visible = self.relink_visible.get();
        if !visible {
            return View::new();
        }
        crate::editor_ui::builder_modal(&self.relink_visible, "asset-relink-modal")
            .content(clone!([self => st], move || st.build_relink_dialog_content()))
            .on_dismiss(clone!([self => st], move |_| st.close_relink()))
            .build()
    }

    fn build_relink_dialog_content(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body_t = theme.text_style(TextTier::Body);

        let old_source = self.relink_old_source.get();
        let new_source = self.relink_new_source.get();
        let usage_count = self.relink_usage_count.get();
        let trimmed_new = new_source.trim();
        let can_relink =
            !old_source.is_empty() && !trimmed_new.is_empty() && trimmed_new != old_source.trim();

        #[cfg(not(target_arch = "wasm32"))]
        let status = {
            let dir = self.project_dir();
            self.assets
                .borrow_mut()
                .load_image(&new_source, dir.as_deref())
        };
        #[cfg(target_arch = "wasm32")]
        let status = self.assets.borrow_mut().load_image(&new_source);

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut input_row_children = vec![
            text_input(&self.relink_new_source)
                .placeholder("assets/replacement.png")
                .request_focus()
                .on_submit(clone!([self => st_submit], move |_| {
                    st_submit.commit_relink();
                }))
                .build()
                .flex_fill(),
        ];
        #[cfg(not(target_arch = "wasm32"))]
        {
            input_row_children.push(
                button("Browse\u{2026}")
                    .variant(ButtonVariant::Secondary)
                    .on_click(clone!([self => st_browse], move || {
                        let dir = st_browse.project_dir();
                        let mut cfg = lumina::FileDialogConfig::new()
                            .title("Select Replacement Image")
                            .filter(lumina::FileFilter::IMAGE);
                        if let Some(ref d) = dir {
                            cfg = cfg.directory(d.clone());
                        }
                        let st_cb = st_browse.clone();
                        lumina::FileDialog::present_open_file(cfg, move |picked| {
                            let Some(picked) = picked else {
                                return;
                            };
                            match crate::assets::import_image_into_project(&picked, dir.as_deref())
                            {
                                Ok(rel) => {
                                    st_cb.relink_new_source.set(&rel);
                                    st_cb.assets_revision.update(|r| *r = r.wrapping_add(1));
                                }
                                Err(err) => {
                                    st_cb.toasts.error(err);
                                }
                            }
                        });
                    }))
                    .build(),
            );
        }

        let preview = render_image_thumbnail(
            &status,
            &new_source,
            Some(ImageFit::Contain),
            None,
            Some(6.0),
            ImagePlayback::default(),
            110.0,
            &*theme,
        );

        let mut body_children = vec![
            label(format!(
                "Replace broken path \"{old_source}\" across {usage_count} widget{}:",
                if usage_count == 1 { "" } else { "s" }
            ))
            .typography(body_t)
            .color(tc.text)
            .wrap()
            .build(),
            label("New image path (relative to project)")
                .caption()
                .build(),
            hstack(input_row_children)
                .gap(Space::Sm)
                .build()
                .fill_width(),
        ];
        if !can_relink {
            body_children.push(
                label("Enter a different non-empty asset path to enable Re-link.")
                    .caption()
                    .color(tc.text_tertiary)
                    .build(),
            );
        }
        body_children.push(preview);

        let body = vstack(body_children)
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0).padding(Space::Md));

        dialog_shell("Re-link Broken Asset", body)
            .size(460.0, 360.0)
            .cancel_label("Cancel")
            .confirm_label(format!("Re-link ({usage_count})"))
            .confirm_disabled(!can_relink)
            .on_cancel(clone!([self => st], move || st.close_relink()))
            .on_confirm(clone!([self => st], move || {
                st.commit_relink();
            }))
            .build()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};
    use crate::theme::StudioTheme;
    use lumina::ViewTree;

    fn test_sidebar(project: Project) -> AssetSidebarState {
        let file = Rc::new(RefCell::new(ProjectFile::untitled(&project)));
        AssetSidebarState::new(
            Signal::new(project),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
            Rc::new(RefCell::new(AssetStore::new())),
            Signal::new(0),
            file,
        )
    }

    #[test]
    fn asset_sidebar_and_relink_dialog_layout_headless() {
        let theme = StudioTheme::light();
        ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));

        let mut project = Project::new("AssetSidebarLayout");
        project.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Image {
                source: "assets/very_long_hero_background_illustration_final_v2.png".into(),
                fit: None,
                alt: "Hero".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }));
        project.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Icon {
                name: "lucide:star".into(),
                size: Some(20.0),
                color: None,
            }));

        let sidebar = test_sidebar(project);

        // 1. Sidebar layout check.
        let root = View::new()
            .style(Style::new().size(220.0, 420.0).column())
            .child(sidebar.build());
        let mut tree = ViewTree::new(root).expect("sidebar tree");
        tree.compute_layout(220.0, 420.0).expect("sidebar layout");
        let panel_view = &tree.root().child_views()[0];
        let header_b = tree.get_bounds(panel_view.child_views()[0].id()).unwrap();
        let div_b = tree.get_bounds(panel_view.child_views()[1].id()).unwrap();
        let body_b = tree.get_bounds(panel_view.child_views()[2].id()).unwrap();
        assert!(div_b.height >= 1.0, "separator collapsed");
        assert!(
            body_b.height > 150.0,
            "asset tree body squeezed: {}",
            body_b.height
        );
        assert!(body_b.y >= header_b.y + header_b.height);

        // Long asset filename must truncate without overlapping the metadata/Re-link siblings.
        let mut name_b = None;
        let mut missing_b = None;
        tree.for_each_view(|v| {
            if let Some(t) = v.text_content() {
                if t.text.contains("very_long_hero") {
                    name_b = tree.get_bounds(v.id());
                } else if t.text == "Missing" {
                    missing_b = tree.get_bounds(v.id());
                }
            }
        });
        if let (Some(nb), Some(mb)) = (name_b, missing_b) {
            assert!(
                nb.x + nb.width <= mb.x + 0.5,
                "long filename ({nb:?}) overlapped Missing label ({mb:?})"
            );
        }

        // 2. Re-link dialog layout check.
        sidebar.open_relink(
            "assets/very_long_hero_background_illustration_final_v2.png".into(),
            1,
        );
        let dlg_root = View::new()
            .style(Style::new().size(800.0, 600.0))
            .child(sidebar.build_relink_dialog_content());
        let mut dlg_tree = ViewTree::new(dlg_root).expect("dialog tree");
        dlg_tree
            .compute_layout(800.0, 600.0)
            .expect("dialog layout");
        let dlg_b = dlg_tree
            .get_bounds(dlg_tree.root().child_views()[0].id())
            .unwrap();
        assert!(dlg_b.width >= 400.0 && dlg_b.height >= 300.0);
    }

    #[test]
    fn commit_relink_updates_all_matching_widgets_and_closes_dialog() {
        let mut project = Project::new("RelinkTest");
        project.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Image {
                source: "assets/old.png".into(),
                fit: None,
                alt: "A".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }));
        project.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Image {
                source: "assets/old.png".into(),
                fit: None,
                alt: "B".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }));

        let sidebar = test_sidebar(project);
        sidebar.open_relink("assets/old.png".into(), 2);
        sidebar.relink_new_source.set("assets/new.png");
        assert!(sidebar.commit_relink());
        assert!(!sidebar.relink_visible.get_untracked());

        let updated = sidebar.project.get_untracked();
        for child in &updated.screens[0].root.children {
            assert!(matches!(
                child.widget,
                Widget::Image { ref source, .. } if source == "assets/new.png"
            ));
        }
    }
}
