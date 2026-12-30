//! Canvas editing actions: zoom, alignment, clipboard, delete, lock/hide, wrap/unwrap, and screen moves.

use std::cell::RefCell;
use std::rc::Rc;

use crate::description::{
    ComponentDef, NodeStyle, Project, RepeaterBinding, Widget, WidgetNode,
    materialize_component_instance,
};
use crate::edit;

use super::{
    AlignAction, AlignProperty, BuilderClipboard, CanvasState, MAX_ZOOM, MIN_ZOOM, apply_zoom_at,
    compute_artboard_layout,
};

fn format_delete_undo_toast(
    deleted_names: &[String],
    actions: &lumina_ui::ActionRegistry,
) -> String {
    let undo_sc = actions
        .shortcut_display(crate::keybindings::EDIT_UNDO)
        .unwrap_or_else(|| crate::shortcuts::undo().display());
    let count = deleted_names.len();
    if count == 1 {
        format!(
            "Deleted \"{}\" \u{2014} press {undo_sc} to undo",
            deleted_names[0]
        )
    } else {
        format!("Deleted {count} widgets \u{2014} press {undo_sc} to undo")
    }
}

impl CanvasState {
    // ── Zoom Operations ────────────────────────────────────────────────

    /// Zoom in one discrete step around the center of the canvas viewport.
    pub fn zoom_in(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        apply_zoom_at(
            &self.zoom,
            &self.pan_x,
            &self.pan_y,
            vw / 2.0,
            vh / 2.0,
            1.15,
            true,
        );
    }

    /// Zoom out one discrete step around the center of the canvas viewport.
    pub fn zoom_out(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        apply_zoom_at(
            &self.zoom,
            &self.pan_x,
            &self.pan_y,
            vw / 2.0,
            vh / 2.0,
            1.0 / 1.15,
            true,
        );
    }

    /// Reset zoom to 100% and re-center artboards in the viewport.
    pub fn zoom_to_100(&self) {
        let [vw, vh] = self.viewport_size.get_untracked();
        self.zoom.set(1.0);
        if vw > 0.0 && vh > 0.0 {
            self.center_in_viewport(vw, vh);
        } else {
            self.pan_x.set(0.0);
            self.pan_y.set(0.0);
        }
    }

    /// Selects all unlocked, visible non-root widgets on the active screen or component.
    pub fn select_all(&self) {
        let proj = self.project.get_untracked();
        let Some(root) = self.active_root(&proj) else {
            return;
        };
        let mut ids = std::collections::HashSet::new();
        fn collect(node: &WidgetNode, is_root: bool, out: &mut std::collections::HashSet<String>) {
            if !is_root && !node.hidden && !node.locked {
                out.insert(node.id.0.clone());
            }
            if !node.hidden {
                for child in &node.children {
                    collect(child, false, out);
                }
            }
        }
        collect(root, true, &mut ids);
        if !ids.is_empty() {
            self.selection.set(ids);
        }
    }

    /// Zoom to fit: fits all artboards for the active screen or component inside the viewport
    /// (capped at the user's configured default zoom, 100% by default) and centers them.
    pub fn zoom_to_fit(&self) {
        let default_zoom = self.default_zoom.get_untracked().clamp(MIN_ZOOM, MAX_ZOOM);
        let [vw, vh] = self.viewport_size.get_untracked();
        if vw > 0.0 && vh > 0.0 {
            let proj = self.project.get_untracked();
            let artboards = if let Some(comp) = self.active_component_def(&proj) {
                vec![crate::description::Artboard {
                    id: format!("component-{}", comp.id.0),
                    name: comp.name.clone(),
                    width: comp.width,
                    height: comp.height,
                    show_bezel: false,
                    position: None,
                }]
            } else {
                let idx = self.active_screen.get_untracked();
                proj.effective_artboards(idx)
            };
            let layout = compute_artboard_layout(&artboards, proj.artboard_gap);
            let total_w = layout.bounds.width;
            let total_h = layout.bounds.height;
            let target_zoom = if total_w > 0.0 && total_h > 0.0 {
                let pad = 64.0;
                let fit_w = (vw - pad).max(1.0) / total_w;
                let fit_h = (vh - pad).max(1.0) / total_h;
                fit_w.min(fit_h).min(default_zoom).clamp(MIN_ZOOM, MAX_ZOOM)
            } else {
                default_zoom
            };
            self.zoom.set(target_zoom);
            self.center_in_viewport(vw, vh);
        } else {
            // No viewport dimensions known yet — reset to default zoom at origin
            self.zoom.set(default_zoom);
            self.pan_x.set(0.0);
            self.pan_y.set(0.0);
        }
    }

    /// Zoom to selection: frames the selected node(s)' rendered bounds in the
    /// viewport (or resets to 100% centered if bounds haven't been measured yet).
    pub fn zoom_to_selection(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let [vw, vh] = self.viewport_size.get_untracked();
        let bounds_map = self.last_node_bounds.borrow();
        let mut union: Option<(f32, f32, f32, f32)> = None;
        for id in &sel {
            if let Some(r) = bounds_map.get(id)
                && (r.width > 0.0 || r.height > 0.0)
            {
                union = Some(match union {
                    None => (r.x, r.y, r.x + r.width, r.y + r.height),
                    Some((x0, y0, x1, y1)) => (
                        x0.min(r.x),
                        y0.min(r.y),
                        x1.max(r.x + r.width),
                        y1.max(r.y + r.height),
                    ),
                });
            }
        }
        drop(bounds_map);

        if let Some((vx0, vy0, vx1, vy1)) = union
            && vw > 80.0
            && vh > 80.0
        {
            let cur_zoom = self.zoom.get_untracked().max(0.05);
            let cur_pan_x = self.pan_x.get_untracked();
            let cur_pan_y = self.pan_y.get_untracked();
            // Convert viewport-local selection box back into unzoomed world space.
            let wx = (vx0 - cur_pan_x) / cur_zoom;
            let wy = (vy0 - cur_pan_y) / cur_zoom;
            let ww = ((vx1 - vx0) / cur_zoom).max(16.0);
            let wh = ((vy1 - vy0) / cur_zoom).max(16.0);

            let pad = 64.0;
            let fit_z = ((vw - pad * 2.0) / ww)
                .min((vh - pad * 2.0) / wh)
                .clamp(0.25, 2.0);
            let target_pan_x = vw * 0.5 - (wx + ww * 0.5) * fit_z;
            let target_pan_y = vh * 0.5 - (wy + wh * 0.5) * fit_z;
            self.zoom.set(fit_z);
            self.pan_x.set(target_pan_x);
            self.pan_y.set(target_pan_y);
            return;
        }

        self.zoom.set(1.0);
        self.recenter();
    }

    // ── Alignment Operations ──────────────────────────────────────────

    /// Returns whether alignment tools should be enabled:
    /// at least one node selected, and its parent is a flow container.
    pub fn can_align(&self) -> bool {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return false;
        }
        let proj = self.project.get_untracked();
        let Some(root) = self.active_root(&proj) else {
            return false;
        };
        let first_id = sel.iter().next().cloned();
        let Some(first_id) = first_id else {
            return false;
        };
        // Check if parent is a flow container (HStack or VStack).
        root.find_parent_of(&first_id).is_some_and(|(parent, _)| {
            matches!(parent.widget, Widget::VStack { .. } | Widget::HStack { .. })
        })
    }

    /// Applies an alignment action to the parent container of the selected nodes.
    ///
    /// Alignment sets the parent's `align_items` or `justify_content` based on:
    /// - The requested direction (horizontal or vertical)
    /// - The parent's axis (HStack = row, VStack = column)
    pub fn align_selected(&self, align: AlignAction) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let first_id = match sel.iter().next() {
            Some(id) => id.clone(),
            None => return,
        };

        // Find parent and determine its axis. Alignment only makes sense on
        // flow containers (HStack / VStack); other parents (ZStack, Panel,
        // etc.) don't have a main axis to align along, so this is a no-op
        // rather than pushing a misleading undo snapshot.
        let proj = self.project.get_untracked();
        let Some(root) = self.active_root(&proj) else {
            return;
        };
        let Some((parent, _)) = root.find_parent_of(&first_id) else {
            return;
        };

        let is_row = match parent.widget {
            Widget::HStack { .. } => true,
            Widget::VStack { .. } => false,
            _ => return,
        };

        // Determine which property to set.
        let (property, value) = align.resolve(is_row);

        // Apply to the parent node's style.
        let parent_id = parent.id.0.clone();
        self.edit_active_root(|root| {
            let Some(parent_node) = root.find_node_mut(&parent_id) else {
                return;
            };
            match property {
                AlignProperty::AlignItems => {
                    parent_node.style.align_items = Some(value.into_align_items());
                }
                AlignProperty::JustifyContent => {
                    parent_node.style.justify_content = Some(value.into_justify_content());
                }
            }
        });
    }

    // ── Canvas Operations ──────────────────────────────────────────────

    /// Applies an edit to the project as one undoable step. Returns `false`,
    /// having told the user why, if the project it would leave is invalid.
    fn edit(&self, f: impl FnOnce(&mut Project)) -> bool {
        edit::commit(&self.project, &self.undo, &self.toasts, f)
    }

    /// [`edit`](Self::edit), on the active screen's or active component's root tree.
    pub(super) fn edit_active_root(&self, f: impl FnOnce(&mut WidgetNode)) -> bool {
        let comp_id = self.active_component.get_untracked();
        let idx = self.active_screen.get_untracked();
        self.edit(move |proj| {
            if let Some(cid) = comp_id
                && let Some(comp) = proj.component_by_id_mut(&cid)
            {
                f(&mut comp.root);
            } else if let Some(screen) = proj.screens.get_mut(idx) {
                f(&mut screen.root);
            }
        })
    }

    /// Delete all selected nodes (skipping locked ones). Clears selection.
    pub fn delete_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }

        // Collect IDs to delete (skip root and locked nodes)
        let proj = self.project.get();
        let Some(root) = self.active_root(&proj) else {
            return;
        };
        let mut deleted_names: Vec<String> = Vec::new();
        let ids_to_delete: Vec<String> = sel
            .iter()
            .filter_map(|id| {
                if *id == root.id.0 || root.find_state_root_owner(id).is_some() {
                    return None;
                }
                let node = root.find_node(id)?;
                if node.locked {
                    return None;
                }
                deleted_names.push(node.display_name().to_string());
                Some(id.clone())
            })
            .collect();

        if ids_to_delete.is_empty()
            && sel
                .iter()
                .any(|id| root.find_state_root_owner(id).is_some())
        {
            self.toasts
                .info("Remove a state variant from the Inspector's States section");
            return;
        }

        if !ids_to_delete.is_empty()
            && self.edit_active_root(|root| {
                for id in &ids_to_delete {
                    root.remove_node(id);
                }
            })
        {
            self.prune_active_states();
            self.toasts
                .info(format_delete_undo_toast(&deleted_names, &self.actions));
        }
        self.selection.update(|s| s.clear());
    }

    /// Copy selected nodes to the internal clipboard.
    pub fn copy_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let proj = self.project.get();
        let Some(root) = self.active_root(&proj) else {
            return;
        };
        let nodes: Vec<WidgetNode> = sel
            .iter()
            .filter_map(|id| root.find_node(id).cloned())
            .collect();
        self.clipboard.set(BuilderClipboard { nodes });
    }

    /// Paste from clipboard into the selected container (or root), selecting the pasted nodes.
    pub fn paste(&self) {
        let cb = self.clipboard.get();
        if cb.nodes.is_empty() {
            return;
        }
        let sel = self.selection.get_untracked();
        let target_id = sel.iter().next().cloned();
        let target_accepts_children = target_id.as_ref().is_some_and(|tid| {
            let proj = self.project.get_untracked();
            self.active_root(&proj)
                .and_then(|r| r.find_node(tid))
                .is_some_and(|n| proj.node_accepts_children(n))
        });
        let pasted_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let pasted_ids_mut = pasted_ids.clone();

        let committed = self.edit_active_root(|root| {
            let cloned: Vec<WidgetNode> = cb.nodes.iter().map(|n| n.deep_clone()).collect();
            let new_ids: Vec<String> = cloned.iter().map(|n| n.id.0.clone()).collect();
            // Try to paste into selected container or slotted ComponentInstance
            if let Some(ref tid) = target_id {
                if target_accepts_children && let Some(node) = root.find_node_mut(tid) {
                    node.children.extend(cloned);
                    *pasted_ids_mut.borrow_mut() = new_ids;
                    return;
                }
                // State isolation: if the selection lives inside a state variant,
                // fall back to that variant's root container rather than escaping
                // to the screen root.
                if let Some((owner, state_name)) = root.find_state_owner(tid) {
                    let owner_id = owner.id.0.clone();
                    let state_name = state_name.to_string();
                    if let Some(owner_mut) = root.find_node_mut(&owner_id)
                        && let Some(variant) = owner_mut.states.get_mut(&state_name)
                        && variant.widget.is_container()
                    {
                        variant.children.extend(cloned);
                        *pasted_ids_mut.borrow_mut() = new_ids;
                        return;
                    }
                    return;
                }
            }
            // Fallback: paste into root
            root.children.extend(cloned);
            *pasted_ids_mut.borrow_mut() = new_ids;
        });
        let ids = pasted_ids.borrow();
        if committed && !ids.is_empty() {
            self.selection.update(|s| {
                s.clear();
                for id in ids.iter() {
                    s.insert(id.clone());
                }
            });
        }
    }

    /// Duplicate selected nodes (copy + paste as siblings), selecting the new copies.
    pub fn duplicate_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let dup_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let dup_ids_mut = dup_ids.clone();

        let committed = self.edit_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();
            for id in &ids {
                if let Some((children, idx)) = root.find_parent_of_mut(id) {
                    let cloned = children[idx].deep_clone();
                    dup_ids_mut.borrow_mut().push(cloned.id.0.clone());
                    children.insert(idx + 1, cloned);
                }
            }
        });
        let ids = dup_ids.borrow();
        if committed && !ids.is_empty() {
            self.selection.update(|s| {
                s.clear();
                for id in ids.iter() {
                    s.insert(id.clone());
                }
            });
        }
    }

    /// Cut selected nodes (copy + delete).
    pub fn cut_selected(&self) {
        self.copy_selected();
        self.delete_selected();
    }

    /// Toggle locked state on a specific node.
    pub fn toggle_lock(&self, node_id: &str) {
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.locked = !node.locked;
            }
        });
    }

    /// Toggle hidden state on a specific node.
    pub fn toggle_hide(&self, node_id: &str) {
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.hidden = !node.hidden;
            }
        });
    }

    /// Toggle locked state across all currently selected nodes (locks if any is unlocked).
    pub fn toggle_lock_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        self.edit_active_root(|root| {
            let any_unlocked = sel
                .iter()
                .any(|id| root.find_node(id).is_some_and(|n| !n.locked));
            for id in &sel {
                if let Some(node) = root.find_node_mut(id) {
                    node.locked = any_unlocked;
                }
            }
        });
    }

    /// Toggle hidden state across all currently selected nodes (hides if any is visible).
    pub fn toggle_hide_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        self.edit_active_root(|root| {
            let any_visible = sel
                .iter()
                .any(|id| root.find_node(id).is_some_and(|n| !n.hidden));
            for id in &sel {
                if let Some(node) = root.find_node_mut(id) {
                    node.hidden = any_visible;
                }
            }
        });
    }

    /// Toggle repeater binding on a container node (no-op on non-containers).
    pub fn toggle_repeater(&self, node_id: &str) {
        let is_container = {
            let proj = self.project.get_untracked();
            self.active_root(&proj)
                .and_then(|r| r.find_node(node_id))
                .is_some_and(|n| n.widget.is_container())
        };
        if !is_container {
            return;
        }
        let id = node_id.to_string();
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.repeater = if node.repeater.is_some() {
                    None
                } else {
                    Some(RepeaterBinding::default())
                };
            }
        });
    }

    /// Rename a node. Empty or whitespace-only names clear the custom name
    /// (the node falls back to its widget type name in the layers tree and
    /// inspector). Trims surrounding whitespace.
    pub fn rename_node(&self, node_id: &str, new_name: &str) {
        let trimmed = new_name.trim();
        let id = node_id.to_string();
        // Read current name first to skip no-op renames — avoids polluting
        // undo history with dozens of identical snapshots when the user
        // opens and cancels an inline rename without typing.
        let current = {
            let proj = self.project.get_untracked();
            self.active_root(&proj)
                .and_then(|r| r.find_node(&id))
                .and_then(|n| n.name.clone())
        };
        let next: Option<String> = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        if current == next {
            return;
        }
        self.edit_active_root(|root| {
            if let Some(node) = root.find_node_mut(&id) {
                node.name = next;
            }
        });
    }

    /// Move a node to the end of another screen's root. Undoable. No-op if
    /// either the target screen doesn't exist or the node can't be found.
    /// The moved node becomes the new selection and the target screen
    /// becomes active, mirroring Finder "Move to Folder" behavior.
    pub fn move_node_to_screen(&self, node_id: &str, target_screen_idx: usize) {
        let id = node_id.to_string();
        let source_idx = self.active_screen.get_untracked();
        if source_idx == target_screen_idx {
            return;
        }

        // Pre-flight: both screens exist, and the node is reachable from the
        // source screen's root. Avoids pushing undo for a no-op.
        {
            let proj = self.project.get_untracked();
            if proj.screens.get(target_screen_idx).is_none() {
                return;
            }
            let Some(source) = proj.screens.get(source_idx) else {
                return;
            };
            if source.root.find_node(&id).is_none() {
                return;
            }
        }

        let moved = self.edit(|proj| {
            // Remove from source, then push into target. The two indices are
            // read fresh here so the update closure doesn't capture stale
            // references.
            let removed = proj
                .screens
                .get_mut(source_idx)
                .and_then(|s| s.root.remove_node(&id));
            if let Some(node) = removed
                && let Some(target) = proj.screens.get_mut(target_screen_idx)
            {
                target.root.children.push(node);
            }
        });
        if !moved {
            return;
        }
        self.active_screen.set(target_screen_idx);
        self.selection.update(|s| {
            s.clear();
            s.insert(id);
        });
    }

    /// Wrap selected nodes in a specific container widget and select the new wrapper.
    pub fn wrap_selected_in(&self, container: Widget) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let wrapper_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let wrapper_id_mut = wrapper_id.clone();

        let wrapped = self.edit_active_root(|root| {
            let ids: Vec<String> = sel.iter().cloned().collect();

            let Some(first_id) = ids.first() else {
                return;
            };
            let Some((parent_children, first_idx)) = root.find_parent_of_mut(first_id) else {
                return;
            };

            let mut indices: Vec<usize> = Vec::new();
            for (i, child) in parent_children.iter().enumerate() {
                if ids.contains(&child.id.0) {
                    indices.push(i);
                }
            }
            indices.sort();

            let mut removed: Vec<WidgetNode> = Vec::new();
            for &i in indices.iter().rev() {
                removed.push(parent_children.remove(i));
            }
            removed.reverse();

            let wrapper = WidgetNode::new(container.clone()).with_children(removed);
            *wrapper_id_mut.borrow_mut() = Some(wrapper.id.0.clone());
            let insert_at = first_idx.min(parent_children.len());
            parent_children.insert(insert_at, wrapper);
        });

        if wrapped {
            let next_id = wrapper_id.borrow().clone();
            self.selection.update(|s| {
                s.clear();
                if let Some(id) = next_id {
                    s.insert(id);
                }
            });
        }
    }

    /// Wrap selected nodes in a VStack container.
    pub fn wrap_selected(&self) {
        self.wrap_selected_in(Widget::VStack { gap: Some(8.0) });
    }

    /// Unwrap selected container — replace it with its children and select them.
    pub fn unwrap_selected(&self) {
        let sel = self.selection.get_untracked();
        if sel.len() != 1 {
            return;
        }
        let id = sel.iter().next().cloned();
        let Some(id) = id else { return };
        let child_ids: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let child_ids_mut = child_ids.clone();

        let committed = self.edit_active_root(|root| {
            // Check if the node is a container with children
            let is_container_with_children = root
                .find_node(&id)
                .map(|n| n.widget.is_container() && !n.children.is_empty())
                .unwrap_or(false);

            if !is_container_with_children {
                return;
            }

            let Some((parent_children, idx)) = root.find_parent_of_mut(&id) else {
                return;
            };

            let removed = parent_children.remove(idx);
            let mut promoted = Vec::with_capacity(removed.children.len());
            // Insert removed node's children at the same position
            for (i, child) in removed.children.into_iter().enumerate() {
                promoted.push(child.id.0.clone());
                parent_children.insert(idx + i, child);
            }
            *child_ids_mut.borrow_mut() = promoted;
        });

        if committed {
            let promoted = child_ids.borrow();
            self.selection.update(|s| {
                s.clear();
                for cid in promoted.iter() {
                    s.insert(cid.clone());
                }
            });
        }
    }

    // ── Reusable Component Operations ──────────────────────────────────

    /// Extracts the selected non-root widget (or multi-selected siblings wrapped in
    /// a `VStack`) into a new [`ComponentDef`] and replaces it in-place with a
    /// [`Widget::ComponentInstance`].
    pub fn create_component_from_selection(&self) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            return;
        }
        let comp_id = self.active_component.get_untracked();
        let screen_idx = self.active_screen.get_untracked();

        // Pre-check that at least one selected node has a parent (cannot extract artboard root).
        let can_extract = {
            let proj = self.project.get_untracked();
            self.active_root(&proj)
                .and_then(|root| sel.iter().next().and_then(|id| root.find_parent_of(id)))
                .is_some()
        };
        if !can_extract {
            self.toasts
                .info("Select a widget inside the screen or component to create a component");
            return;
        }

        let new_inst_id: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let new_comp_name: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let inst_id_mut = new_inst_id.clone();
        let comp_name_mut = new_comp_name.clone();

        let committed = self.edit(move |proj| {
            let ids: Vec<String> = sel.iter().cloned().collect();
            let Some(first_id) = ids.first() else {
                return;
            };
            // Determine parent ID and candidate base name first before mutating.
            let (parent_id, base_name) = {
                let root = if let Some(ref cid) = comp_id {
                    proj.component_by_id(cid).map(|c| &c.root)
                } else {
                    proj.screens.get(screen_idx).map(|s| &s.root)
                };
                let Some(root) = root else {
                    return;
                };
                let Some((parent, _)) = root.find_parent_of(first_id) else {
                    return;
                };
                let name = if ids.len() == 1 {
                    root.find_node(first_id)
                        .map(|n| n.display_name().to_string())
                        .unwrap_or_else(|| "Component".to_string())
                } else {
                    "Component".to_string()
                };
                (parent.id.0.clone(), name)
            };

            let comp_name = proj.unique_component_name(&base_name);

            let root = if let Some(ref cid) = comp_id {
                proj.component_by_id_mut(cid).map(|c| &mut c.root)
            } else {
                proj.screens.get_mut(screen_idx).map(|s| &mut s.root)
            };
            let Some(root) = root else {
                return;
            };
            let Some(parent_node) = root.find_node_mut(&parent_id) else {
                return;
            };

            let mut indices: Vec<usize> = Vec::new();
            for (i, child) in parent_node.children.iter().enumerate() {
                if ids.contains(&child.id.0) {
                    indices.push(i);
                }
            }
            if indices.is_empty() {
                return;
            }
            indices.sort();
            let first_idx = indices[0];

            let mut extracted: Vec<WidgetNode> = Vec::new();
            for &i in indices.iter().rev() {
                extracted.push(parent_node.children.remove(i));
            }
            extracted.reverse();

            // Single selection keeps that node as master root; multi-selection wraps in VStack.
            let (mut master_root, outer_style) = if extracted.len() == 1 {
                let mut node = extracted.remove(0);
                // Keep outer placement overrides on the instance so the master stays reusable.
                let outer = NodeStyle {
                    margin: node.style.margin.take(),
                    flex_grow: node.style.flex_grow.take(),
                    flex_shrink: node.style.flex_shrink.take(),
                    flex_basis: node.style.flex_basis.take(),
                    ..Default::default()
                };
                (node, outer)
            } else {
                let wrap =
                    WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_children(extracted);
                (wrap, NodeStyle::default())
            };
            master_root.locked = false;
            master_root.hidden = false;

            let comp_def = ComponentDef::from_root(comp_name.clone(), master_root);
            let mut instance = comp_def.instantiate();
            instance.style = outer_style;
            *inst_id_mut.borrow_mut() = Some(instance.id.0.clone());
            *comp_name_mut.borrow_mut() = Some(comp_name);

            let insert_at = first_idx.min(parent_node.children.len());
            parent_node.children.insert(insert_at, instance);
            proj.components.push(comp_def);
        });

        if committed {
            if let Some(id) = new_inst_id.borrow().clone() {
                self.selection.update(|s| {
                    s.clear();
                    s.insert(id);
                });
            }
            if let Some(name) = new_comp_name.borrow().clone() {
                self.toasts
                    .info(format!("Created component \u{201C}{name}\u{201D}"));
            }
        }
    }

    /// Replaces a [`Widget::ComponentInstance`] in-place with its resolved, detached
    /// widget tree and selects the detached root.
    pub fn detach_instance(&self, node_id: &str) {
        let target_id = node_id.to_string();
        let comp_id = self.active_component.get_untracked();
        let screen_idx = self.active_screen.get_untracked();
        let new_id_cell: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let new_id_mut = new_id_cell.clone();

        let committed = self.edit(move |proj| {
            let snapshot = proj.clone();
            let root = if let Some(ref cid) = comp_id {
                proj.component_by_id_mut(cid).map(|c| &mut c.root)
            } else {
                proj.screens.get_mut(screen_idx).map(|s| &mut s.root)
            };
            let Some(root) = root else {
                return;
            };
            let Some(node) = root.find_node_mut(&target_id) else {
                return;
            };
            let Some(materialized) = materialize_component_instance(&snapshot, node) else {
                return;
            };
            *new_id_mut.borrow_mut() = Some(materialized.id.0.clone());
            *node = materialized;
        });

        if committed && let Some(new_id) = new_id_cell.borrow().clone() {
            self.selection.update(|s| {
                s.clear();
                s.insert(new_id);
            });
        }
    }

    /// Reorders or reparents `dragged_id` relative to `target_id` in the active
    /// screen or component tree (used by Layers panel drag-and-drop).
    ///
    /// - When `target_id` accepts children (a container or slotted component
    ///   instance), reparents `dragged_id` as the last child of `target_id`.
    /// - Otherwise, moves `dragged_id` into `target_id`'s parent at `target_id`'s
    ///   slot (above `target_id` when moving up or from another parent, below
    ///   `target_id` when moving down among siblings).
    ///
    /// Rejects self-drops, root drags, locked nodes, cycles, and cross-state
    /// boundary moves without pushing an undo snapshot. Returns `true` when the
    /// tree changed.
    pub fn move_node_in_tree(&self, dragged_id: &str, target_id: &str) -> bool {
        if dragged_id == target_id {
            return false;
        }

        // Pre-flight validation before `edit` so rejected/no-op drops never
        // push empty entries onto the undo stack.
        let (target_accepts_children, same_parent_noop) = {
            let proj = self.project.get_untracked();
            let Some(root) = self.active_root(&proj) else {
                return false;
            };
            if root.id.0 == dragged_id {
                return false;
            }
            if root.find_state_root_owner(dragged_id).is_some() {
                return false;
            }
            let Some(dragged) = root.find_node(dragged_id) else {
                return false;
            };
            if dragged.locked || dragged.is_ancestor_of(target_id) {
                return false;
            }
            let Some(target) = root.find_node(target_id) else {
                return false;
            };

            let dragged_scope: Vec<(String, String)> = root
                .state_ancestry(dragged_id)
                .into_iter()
                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                .collect();
            let target_scope: Vec<(String, String)> = root
                .state_ancestry(target_id)
                .into_iter()
                .map(|(o, s)| (o.id.0.clone(), s.to_string()))
                .collect();
            if dragged_scope != target_scope {
                return false;
            }

            let accepts = proj.node_accepts_children(target);
            let noop = if accepts {
                target
                    .children
                    .last()
                    .is_some_and(|last| last.id.0 == dragged_id)
            } else {
                // Leaf target must have a parent to reorder into.
                if root.find_parent_of(target_id).is_none() {
                    return false;
                }
                false
            };
            (accepts, noop)
        };

        if same_parent_noop {
            return false;
        }

        let dragged_owned = dragged_id.to_string();
        let target_owned = target_id.to_string();
        let changed = Rc::new(RefCell::new(false));
        let changed_mut = changed.clone();

        let committed = self.edit_active_root(move |root| {
            if target_accepts_children {
                let Some(removed) = root.remove_node(&dragged_owned) else {
                    return;
                };
                if let Some(target) = root.find_node_mut(&target_owned) {
                    target.children.push(removed);
                    *changed_mut.borrow_mut() = true;
                }
            } else {
                // Capture target's current parent ID and slot index BEFORE removal
                // so dragging downward onto a later sibling lands at target's former
                // index (directly after target) and dragging upward lands directly
                // before target.
                let Some((target_parent, target_idx)) = root.find_parent_of(&target_owned) else {
                    return;
                };
                let target_parent_id = target_parent.id.0.clone();
                let same_parent = root
                    .find_parent_of(&dragged_owned)
                    .is_some_and(|(p, _)| p.id.0 == target_parent_id);

                let Some(removed) = root.remove_node(&dragged_owned) else {
                    return;
                };
                if let Some(parent_mut) = root.find_node_mut(&target_parent_id) {
                    let insert_idx = if same_parent {
                        target_idx.min(parent_mut.children.len())
                    } else {
                        parent_mut
                            .children
                            .iter()
                            .position(|c| c.id.0 == target_owned)
                            .unwrap_or(parent_mut.children.len())
                    };
                    parent_mut.children.insert(insert_idx, removed);
                    *changed_mut.borrow_mut() = true;
                }
            }
        });

        if committed && *changed.borrow() {
            self.selection.update(|s| {
                s.clear();
                s.insert(dragged_id.to_string());
            });
            true
        } else {
            false
        }
    }

    /// Inserts a Palette widget dropped onto a Layers row: appends into
    /// `target_id` when it accepts children, or inserts right after `target_id`
    /// in its parent container when `target_id` is a leaf.
    pub fn insert_palette_widget_at_node(
        &self,
        target_id: &str,
        payload: &super::PaletteDragPayload,
    ) -> bool {
        let target_accepts_children = {
            let proj = self.project.get_untracked();
            let Some(root) = self.active_root(&proj) else {
                return false;
            };
            let Some(target) = root.find_node(target_id) else {
                return false;
            };
            proj.node_accepts_children(target)
        };

        let new_node = payload.to_node();
        let new_id = new_node.id.0.clone();
        let target_owned = target_id.to_string();
        let inserted = Rc::new(RefCell::new(false));
        let inserted_mut = inserted.clone();

        let committed = self.edit_active_root(move |root| {
            if target_accepts_children {
                if let Some(target) = root.find_node_mut(&target_owned) {
                    target.children.push(new_node);
                    *inserted_mut.borrow_mut() = true;
                }
            } else if let Some((siblings, idx)) = root.find_parent_of_mut(&target_owned) {
                siblings.insert(idx + 1, new_node);
                *inserted_mut.borrow_mut() = true;
            } else {
                root.children.push(new_node);
                *inserted_mut.borrow_mut() = true;
            }
        });

        if committed && *inserted.borrow() {
            self.selection.update(|s| {
                s.clear();
                s.insert(new_id);
            });
            true
        } else {
            false
        }
    }

    /// Detaches any selected [`Widget::ComponentInstance`] nodes in-place.
    pub fn detach_selected_instances(&self) {
        let sel = self.selection.get_untracked();
        if sel.len() == 1
            && let Some(id) = sel.iter().next()
        {
            self.detach_instance(id);
        }
    }

    /// Clears all prop overrides on a [`Widget::ComponentInstance`], restoring master defaults.
    pub fn reset_instance_overrides(&self, node_id: &str) {
        let id = node_id.to_string();
        self.edit_active_root(move |root| {
            if let Some(node) = root.find_node_mut(&id)
                && let Widget::ComponentInstance { overrides, .. } = &mut node.widget
            {
                overrides.clear();
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::theme::StudioTheme;
    use crate::undo::UndoStack;
    use lumina::Signal;
    use lumina_ui::theme::ThemeContext;
    use lumina_ui::widgets::ToastHost;

    #[test]
    fn delete_selected_emits_undo_toast_for_single_and_multi_and_skips_locked() {
        let theme = StudioTheme::light();
        ThemeContext::set_current(ThemeContext::new(theme.clone(), theme));

        let mut proj = Project::new("Delete Toast");
        let n1 = WidgetNode::new(Widget::Label {
            text: "First".into(),
        })
        .with_name("Primary Title");
        let n2 = WidgetNode::new(Widget::Label {
            text: "Second".into(),
        });
        let n3 = WidgetNode::new(Widget::Label {
            text: "Third".into(),
        });
        let mut locked = WidgetNode::new(Widget::Label {
            text: "Locked".into(),
        });
        locked.locked = true;
        let id1 = n1.id.0.clone();
        let id2 = n2.id.0.clone();
        let id3 = n3.id.0.clone();
        let locked_id = locked.id.0.clone();
        proj.screens[0].root.children.extend([n1, n2, n3, locked]);

        let toasts = ToastHost::new();
        let canvas = CanvasState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            toasts.clone(),
        );

        // Locked-only selection must not delete or emit an undo toast.
        canvas.selection.update(|s| {
            s.insert(locked_id.clone());
        });
        canvas.delete_selected();
        assert_eq!(toasts.visible_count(), 0);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&locked_id)
                .is_some()
        );

        // Single delete emits named undo toast.
        canvas.selection.update(|s| {
            s.insert(id1.clone());
        });
        canvas.delete_selected();
        assert_eq!(toasts.visible_count(), 1);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&id1)
                .is_none()
        );

        // Multi-delete emits count undo toast.
        canvas.selection.update(|s| {
            s.insert(id2.clone());
            s.insert(id3.clone());
        });
        canvas.delete_selected();
        assert_eq!(toasts.visible_count(), 2);
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&id2)
                .is_none()
        );
        assert!(
            canvas.project.get_untracked().screens[0]
                .root
                .find_node(&id3)
                .is_none()
        );

        // Undo toast message reflects registry binding or default undo shortcut.
        let undo_sc = crate::shortcuts::undo().display();
        let single_msg = format_delete_undo_toast(&["Primary Title".into()], &canvas.actions);
        assert!(
            single_msg.contains("Deleted \"Primary Title\"") && single_msg.contains(&undo_sc),
            "unexpected single toast message: {single_msg}"
        );
        let multi_msg =
            format_delete_undo_toast(&["Second".into(), "Third".into()], &canvas.actions);
        assert!(
            multi_msg.contains("Deleted 2 widgets") && multi_msg.contains(&undo_sc),
            "unexpected multi toast message: {multi_msg}"
        );
    }

    #[test]
    fn move_node_in_tree_reorders_reparents_rejects_invalid_and_undoes() {
        let mut proj = Project::new("Layers Drag");
        let a = WidgetNode::new(Widget::Label { text: "A".into() }).with_name("A");
        let b = WidgetNode::new(Widget::Label { text: "B".into() }).with_name("B");
        let c = WidgetNode::new(Widget::Label { text: "C".into() }).with_name("C");
        let mut locked = WidgetNode::new(Widget::Label {
            text: "Locked".into(),
        })
        .with_name("Locked");
        locked.locked = true;
        let container = WidgetNode::new(Widget::Panel { glass: None }).with_name("Box");
        let nested_child = WidgetNode::new(Widget::Label {
            text: "Inner".into(),
        })
        .with_name("Inner");
        let nested_id = nested_child.id.0.clone();
        let container = container.with_child(nested_child);

        let root_id = proj.screens[0].root.id.0.clone();
        let id_a = a.id.0.clone();
        let id_b = b.id.0.clone();
        let id_c = c.id.0.clone();
        let id_locked = locked.id.0.clone();
        let id_box = container.id.0.clone();
        proj.screens[0]
            .root
            .children
            .extend([a, b, c, locked, container]);

        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let canvas = CanvasState::new(
            Signal::new(proj),
            Signal::new(0),
            undo.clone(),
            ToastHost::new(),
        );

        let child_ids = |c: &CanvasState| -> Vec<String> {
            c.project.get_untracked().screens[0]
                .root
                .children
                .iter()
                .map(|n| n.id.0.clone())
                .collect()
        };

        // Self-drop, root drag, locked drag, and cycle drop are rejected cleanly without pushing undo.
        assert!(!canvas.move_node_in_tree(&id_a, &id_a));
        assert!(!canvas.move_node_in_tree(&root_id, &id_a));
        assert!(!canvas.move_node_in_tree(&id_locked, &id_a));
        assert!(!canvas.move_node_in_tree(&id_box, &nested_id));
        assert!(!undo.borrow().can_undo());

        // Reorder sibling downward: drag A (idx 0) onto C (idx 2) -> [B, C, A, Locked, Box].
        assert!(canvas.move_node_in_tree(&id_a, &id_c));
        assert_eq!(
            child_ids(&canvas),
            vec![
                id_b.clone(),
                id_c.clone(),
                id_a.clone(),
                id_locked.clone(),
                id_box.clone()
            ]
        );
        assert!(canvas.selection.get_untracked().contains(&id_a));

        // Reorder sibling upward: drag A (idx 2) onto B (idx 0) -> [A, B, C, Locked, Box].
        assert!(canvas.move_node_in_tree(&id_a, &id_b));
        assert_eq!(
            child_ids(&canvas),
            vec![
                id_a.clone(),
                id_b.clone(),
                id_c.clone(),
                id_locked.clone(),
                id_box.clone()
            ]
        );

        // Reparent into container: drag A onto Box -> A becomes last child of Box.
        assert!(canvas.move_node_in_tree(&id_a, &id_box));
        assert_eq!(
            child_ids(&canvas),
            vec![
                id_b.clone(),
                id_c.clone(),
                id_locked.clone(),
                id_box.clone()
            ]
        );
        let box_children: Vec<String> = canvas.project.get_untracked().screens[0]
            .root
            .find_node(&id_box)
            .expect("box")
            .children
            .iter()
            .map(|n| n.id.0.clone())
            .collect();
        assert_eq!(box_children, vec![nested_id.clone(), id_a.clone()]);

        // Dropping A onto Box again is a no-op because it is already last child.
        assert!(!canvas.move_node_in_tree(&id_a, &id_box));

        // Dragging A from Box back onto leaf C moves it into root before C.
        assert!(canvas.move_node_in_tree(&id_a, &id_c));
        assert_eq!(
            child_ids(&canvas),
            vec![
                id_b.clone(),
                id_a.clone(),
                id_c.clone(),
                id_locked.clone(),
                id_box.clone()
            ]
        );
    }

    #[test]
    fn insert_palette_widget_at_node_inserts_into_container_or_after_leaf() {
        let mut proj = Project::new("Palette Layer Drop");
        let leaf = WidgetNode::new(Widget::Label {
            text: "First".into(),
        });
        let box_node = WidgetNode::new(Widget::Panel { glass: None });
        let leaf_id = leaf.id.0.clone();
        let box_id = box_node.id.0.clone();
        proj.screens[0].root.children.extend([leaf, box_node]);

        let canvas = CanvasState::new(
            Signal::new(proj),
            Signal::new(0),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );
        let payload = super::super::PaletteDragPayload {
            widget: Widget::Badge {
                text: "New".into(),
                variant: crate::description::BadgeVariant::Success,
            },
            name: Some("Inserted Badge".into()),
            repeater: None,
        };

        // Drop onto leaf inserts immediately after leaf in parent.
        assert!(canvas.insert_palette_widget_at_node(&leaf_id, &payload));
        let root_children = &canvas.project.get_untracked().screens[0].root.children;
        assert_eq!(root_children.len(), 3);
        assert_eq!(root_children[1].name.as_deref(), Some("Inserted Badge"));

        // Drop onto container appends as child of that container.
        assert!(canvas.insert_palette_widget_at_node(&box_id, &payload));
        let p = canvas.project.get_untracked();
        let panel = p.screens[0].root.find_node(&box_id).expect("panel");
        assert_eq!(panel.children.len(), 1);
        assert_eq!(panel.children[0].name.as_deref(), Some("Inserted Badge"));
    }
}
