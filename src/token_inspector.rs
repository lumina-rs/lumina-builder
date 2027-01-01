//! Token Inspector Sidebar & Batch Token Editor (§3.1 & §3.3).
//!
//! Renders a `tree_view` of every design token in the active theme and project
//! across all six token domains (**Colors**, **Spacing**, **Radii**,
//! **Typography**, **Shadows**, **Opacity**) plus named **Materials**, with:
//! - Live visual preview chips, resolved values, and cross-screen consumer counts
//! - Expandable consumer rows that jump to and select each referencing widget
//! - Live canvas propagation outline when a token is selected
//! - Pinned inline token editors + quick-bind actions for the active selection
//! - Single-operation undoable **Batch Edits** (borders, radii, spacing, type,
//!   opacity, and one-click "Tokenize Raw Values").

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, EventResult, FontWeight, Overflow, Role, Signal, Style,
    StyleOverride, View, clone,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    ButtonVariant, ColorSwatchState, ControlSize, NumberInputState, TextFieldState, ToastHost,
    TreeNode, button, collapsible, color_swatch, icon_button, number_input, scroll_view,
    segmented_control_controlled, text_input, tree_view, with_control_size,
};
use lumina_ui::{
    Alignment as OverlayAlignment, Radius, ScrollController, ThemeColorRole, Tooltip, best_ink,
};

use crate::description::{
    AppTheme, ColorValue, MaterialRef, Project, ShadowToken, TextTier as DescTextTier, Widget,
};
use crate::edit;
use crate::theme_editor::{ThemePole, format_color_hex};
use crate::tokens::{
    BatchEditOp, OpacityTokenSlot, RadiusTokenSlot, ReactiveTokenStore, ResolvedTokens,
    SpacingTokenSlot, TokenCategory, TokenRef, TokenUsage, apply_batch_edit, color_token_name,
    mutate_project_theme_doc, preview_batch_edit, scan_token_usages, set_doc_shadow_preset,
    set_doc_type_tier_letter_spacing, set_doc_type_tier_line_height, set_doc_type_tier_size,
    typography_token_name,
};
use crate::undo::UndoStack;
use crate::validation::{FONT_SIZE, NON_NEGATIVE, UNIT};

fn supports_text_tier(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Label { .. } | Widget::Button { .. } | Widget::Badge { .. } | Widget::Chip { .. }
    )
}

type RevealNodeCallback = Rc<dyn Fn(usize, String)>;
type OpenThemeCallback = Rc<dyn Fn()>;
type OpenMaterialCallback = Rc<dyn Fn(&str)>;

/// Data attached to each node of the Token Inspector `TreeView`.
#[derive(Clone)]
enum TokenTreeItem {
    Category {
        category: TokenCategory,
        token_count: usize,
        usage_count: usize,
    },
    Token {
        token_ref: TokenRef,
        preview: TokenPreview,
        value_text: String,
        usage_count: usize,
    },
    Usage(TokenUsage),
}

#[derive(Clone)]
enum TokenPreview {
    Color(Color),
    Spacing(f32),
    Radius(f32),
    Typography,
    Shadow(f32),
    Opacity(f32),
    Material,
}

/// Persistent state for the Token Inspector sidebar tab (`LeftBottomTab::Tokens`).
#[derive(Clone)]
pub struct TokenInspectorState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    active_pole: Signal<ThemePole>,
    app_theme_idx: Signal<Option<usize>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    pub actions: lumina_ui::ActionRegistry,
    pub store: ReactiveTokenStore,

    search: TextFieldState,
    expanded: Signal<HashSet<u64>>,
    selected_token: Signal<Option<TokenRef>>,
    pending_delete_token: Signal<Option<String>>,
    scroll: ScrollController,

    // Collapsible drawers
    show_batch: Signal<bool>,
    show_add_token: Signal<bool>,
    /// 0 = Color ($palette), 1 = Spacing, 2 = Radius, 3 = Opacity
    new_token_kind: Signal<usize>,
    new_token_name: TextFieldState,
    new_token_num: NumberInputState,
    new_token_swatch: ColorSwatchState,

    // Inline editor states synced when the selected token changes
    edit_color: ColorSwatchState,
    edit_scalar: NumberInputState,
    edit_line_height: NumberInputState,
    edit_letter_spacing: NumberInputState,
    edit_shadow_blur: NumberInputState,
    edit_shadow_y: NumberInputState,

    on_reveal_node: Option<RevealNodeCallback>,
    on_open_theme: Option<OpenThemeCallback>,
    on_open_material: Option<OpenMaterialCallback>,
}

fn stable_token_node_id(tag: u8, key: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(tag);
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h | (1u64 << 63)
}

impl TokenInspectorState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        active_pole: Signal<ThemePole>,
        app_theme_idx: Signal<Option<usize>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        store: ReactiveTokenStore,
    ) -> Self {
        let mut expanded = HashSet::new();
        expanded.insert(TokenCategory::Colors.tree_node_id());
        expanded.insert(TokenCategory::Spacing.tree_node_id());
        expanded.insert(TokenCategory::Radii.tree_node_id());
        Self {
            project,
            active_screen,
            selection,
            active_pole,
            app_theme_idx,
            undo,
            toasts,
            actions: crate::keybindings::default_registry(),
            store,
            search: TextFieldState::new(""),
            expanded: Signal::new(expanded),
            selected_token: Signal::new(None),
            pending_delete_token: Signal::new(None),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("token-inspector"),
            show_batch: Signal::new(false),
            show_add_token: Signal::new(false),
            new_token_kind: Signal::new(2),
            new_token_name: TextFieldState::new(""),
            new_token_num: NumberInputState::new(12.0),
            new_token_swatch: ColorSwatchState::new(Color::hex(0x3B82F6)),
            edit_color: ColorSwatchState::new(Color::hex(0x0070E8)),
            edit_scalar: NumberInputState::new(8.0),
            edit_line_height: NumberInputState::new(1.3),
            edit_letter_spacing: NumberInputState::new(0.0),
            edit_shadow_blur: NumberInputState::new(8.0),
            edit_shadow_y: NumberInputState::new(4.0),
            on_reveal_node: None,
            on_open_theme: None,
            on_open_material: None,
        }
    }

    /// Connects clicking a consumer usage row to reveal & select that widget.
    pub fn with_reveal_node(mut self, f: impl Fn(usize, String) + 'static) -> Self {
        self.on_reveal_node = Some(Rc::new(f));
        self
    }

    /// Connects the "Theme" jump button to open `WorkspaceMode::Theme`.
    pub fn with_open_theme(mut self, f: impl Fn() + 'static) -> Self {
        self.on_open_theme = Some(Rc::new(f));
        self
    }

    /// Connects a material token row's edit button to `WorkspaceMode::Materials`.
    pub fn with_open_material(mut self, f: impl Fn(&str) + 'static) -> Self {
        self.on_open_material = Some(Rc::new(f));
        self
    }

    /// Connects the Token Inspector to the shared live `ActionRegistry` for dynamic shortcut hints.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
    }

    /// Selects a token, updates the canvas live-propagation highlight, and syncs
    /// the inline editor widgets to the token's current value.
    pub fn select_token(&self, token: Option<TokenRef>) {
        self.pending_delete_token.set(None);
        self.selected_token.set(token.clone());
        self.store.highlighted_token.set(token.clone());
        if let Some(ref tok) = token {
            let proj = self.project.get_untracked();
            let pole = self.active_pole.get_untracked();
            let resolved = ResolvedTokens::from_project(&proj, pole);
            self.sync_editor_controls(tok, &resolved);
        }
    }

    fn sync_editor_controls(&self, tok: &TokenRef, resolved: &ResolvedTokens) {
        match tok.category {
            TokenCategory::Colors => {
                if let Some(col) = resolved.resolve_color(&ColorValue::token(&tok.name)) {
                    self.edit_color.seed(col);
                }
            }
            TokenCategory::Spacing => {
                if let Some(px) = resolved.resolve_spacing(&tok.name) {
                    self.edit_scalar.sync(px);
                }
            }
            TokenCategory::Radii => {
                if let Some(px) = resolved.resolve_radius(&tok.name) {
                    self.edit_scalar.sync(px);
                }
            }
            TokenCategory::Typography => {
                if let Some(&tier) = DescTextTier::ALL
                    .iter()
                    .find(|&&t| typography_token_name(t) == tok.name)
                {
                    let metrics = resolved.resolve_typography(tier);
                    let lh_ratio = if metrics.size > 0.0 {
                        metrics.line_height / metrics.size
                    } else {
                        1.2
                    };
                    self.edit_scalar.sync(metrics.size);
                    self.edit_line_height.sync(lh_ratio);
                    self.edit_letter_spacing.sync(metrics.letter_spacing);
                }
            }
            TokenCategory::Shadows => {
                if let Some(lvl) = ShadowToken::parse(&tok.name) {
                    let preset = resolved.resolve_shadow(lvl);
                    self.edit_shadow_blur.sync(preset.softness);
                    self.edit_shadow_y.sync(preset.offset[1]);
                }
            }
            TokenCategory::Opacity => {
                if let Some(o) = resolved.resolve_opacity(&tok.name) {
                    self.edit_scalar.sync(o);
                }
            }
            TokenCategory::Materials => {}
        }
    }

    fn sync_store_after_edit(&self) {
        let proj = self.project.get_untracked();
        let pole = self.active_pole.get_untracked();
        self.store.sync(&proj, pole);
        if proj.app_theme == AppTheme::Custom {
            self.app_theme_idx.set(Some(AppTheme::Custom.index()));
        }
    }

    fn run_batch(&self, op: BatchEditOp) {
        let pole = self.active_pole.get_untracked();
        let summary_slot = Rc::new(RefCell::new(crate::tokens::BatchEditSummary::default()));
        let ok = edit::commit(
            &self.project,
            &self.undo,
            &self.toasts,
            clone!([summary_slot => slot], move |proj| {
                *slot.borrow_mut() = apply_batch_edit(proj, pole, op);
            }),
        );
        if ok {
            self.sync_store_after_edit();
            let summary = *summary_slot.borrow();
            if summary.affected_count > 0 {
                self.toasts.success(op.toast_message(summary));
            } else {
                self.toasts.info(op.toast_message(summary));
            }
        }
    }

    fn commit_add_custom_token(&self) {
        let kind = self.new_token_kind.get_untracked();
        let raw_name = self.new_token_name.get_untracked();
        if raw_name.trim().is_empty() {
            return;
        }
        let pole = self.active_pole.get_untracked();
        let num_val = self.new_token_num.get_untracked();
        let swatch_col = self.new_token_swatch.color();
        let created_ref: Rc<RefCell<Option<TokenRef>>> = Rc::new(RefCell::new(None));
        let ok = edit::commit(
            &self.project,
            &self.undo,
            &self.toasts,
            clone!([created_ref => created_slot, raw_name => raw_c], move |proj| match kind {
                0 => {
                    let _ = mutate_project_theme_doc(proj, pole, |doc, _| {
                        if let Some(key) = doc.set_palette_entry(&raw_c, swatch_col) {
                            *created_slot.borrow_mut() =
                                Some(TokenRef::new(TokenCategory::Colors, format!("${key}")));
                        }
                    });
                }
                1 => {
                    if let Some(key) = proj.tokens.set_spacing(&raw_c, num_val.max(0.0)) {
                        *created_slot.borrow_mut() =
                            Some(TokenRef::new(TokenCategory::Spacing, key));
                    }
                }
                2 => {
                    if let Some(key) = proj.tokens.set_radius(&raw_c, num_val.max(0.0)) {
                        *created_slot.borrow_mut() = Some(TokenRef::new(TokenCategory::Radii, key));
                    }
                }
                _ => {
                    if let Some(key) = proj.tokens.set_opacity(&raw_c, num_val.clamp(0.0, 1.0)) {
                        *created_slot.borrow_mut() =
                            Some(TokenRef::new(TokenCategory::Opacity, key));
                    }
                }
            }),
        );
        if ok {
            self.sync_store_after_edit();
            if let Some(tok) = created_ref.borrow_mut().take() {
                self.new_token_name.set("");
                self.expanded.update(|set| {
                    set.insert(tok.category.tree_node_id());
                });
                self.select_token(Some(tok.clone()));
                self.toasts.success(format!("Added token \"{}\"", tok.name));
            } else {
                self.toasts
                    .warning("Token name is invalid or reserved by a built-in scale");
            }
        }
    }

    fn apply_selected_token_to_selection(&self, tok: &TokenRef, target: &'static str) {
        let sel = self.selection.get_untracked();
        if sel.is_empty() {
            self.toasts
                .info("Select a widget on the canvas to bind this token");
            return;
        }
        let screen_idx = self.active_screen.get_untracked();
        let applied_count = Rc::new(RefCell::new(0usize));
        let ok = edit::commit(
            &self.project,
            &self.undo,
            &self.toasts,
            clone!([tok, applied_count => count_slot], move |proj| {
                let Some(screen) = proj.screens.get_mut(screen_idx) else {
                    return;
                };
                for id in &sel {
                    if let Some(node) = screen.root.find_node_mut(id) {
                        match (tok.category, target) {
                            (TokenCategory::Colors, "background") => {
                                node.style.background = Some(ColorValue::token(&tok.name));
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Colors, "text") => {
                                node.style.text_color = Some(ColorValue::token(&tok.name));
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Colors, "border") => {
                                node.style.border_color = Some(ColorValue::token(&tok.name).into());
                                if node.style.border_width.is_none() {
                                    node.style.border_width =
                                        Some(crate::description::Edges::Uniform(1.0));
                                }
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Spacing, "padding") => {
                                node.style.tokens.padding = Some(tok.name.clone());
                                node.style.padding = None;
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Spacing, "gap") => {
                                node.style.tokens.gap = Some(tok.name.clone());
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Radii, "radius") => {
                                node.style.tokens.corner_radius = Some(tok.name.clone());
                                node.style.corner_radius = None;
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Typography, "tier") => {
                                if supports_text_tier(&node.widget)
                                    && let Some(&tier) = DescTextTier::ALL
                                        .iter()
                                        .find(|&&t| typography_token_name(t) == tok.name)
                                {
                                    node.style.text_tier = Some(tier);
                                    node.style.font_size = None;
                                    *count_slot.borrow_mut() += 1;
                                }
                            }
                            (TokenCategory::Shadows, "shadow") => {
                                if let Some(lvl) = ShadowToken::parse(&tok.name) {
                                    node.style.shadow = Some(lvl);
                                    *count_slot.borrow_mut() += 1;
                                }
                            }
                            (TokenCategory::Opacity, "opacity") => {
                                node.style.tokens.opacity = Some(tok.name.clone());
                                node.style.opacity = None;
                                *count_slot.borrow_mut() += 1;
                            }
                            (TokenCategory::Materials, "material") => {
                                node.style.material = Some(MaterialRef::Named(tok.name.clone()));
                                *count_slot.borrow_mut() += 1;
                            }
                            _ => {}
                        }
                    }
                }
            }),
        );
        if ok {
            let n = *applied_count.borrow();
            if n > 0 {
                self.toasts.success(format!(
                    "Bound \"{}\" to {n} widget{}",
                    tok.name,
                    if n == 1 { "" } else { "s" }
                ));
            }
        }
    }

    /// Builds the complete Token Inspector panel for the left sidebar.
    pub fn build(&self) -> View {
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let proj = self.project.get();
        let pole = self.active_pole.get();
        let _ = self.store.revision.get();
        let resolved = ResolvedTokens::from_project(&proj, pole);
        let usage_index = scan_token_usages(&proj);
        let query = self.search.get().trim().to_ascii_lowercase();
        let selected = self.selected_token.get();
        let batch_open = self.show_batch.get();
        let add_open = self.show_add_token.get();

        // ── Sticky Header & Search Bar ──────────────────────────────────
        let search_box = text_input(&self.search)
            .label("Filter tokens")
            .key("token-inspector-search")
            .placeholder("Filter tokens\u{2026}")
            .build()
            .flex_fill();

        let batch_btn = Tooltip::new(
            "Toggle batch token edits (adjust all borders, radii, spacing, type, opacity, or tokenize raw values in 1 undo step)",
        )
        .key("token-inspector-batch-toggle-tip")
        .placement(OverlayAlignment::Bottom)
        .delay_group("token-inspector")
        .trigger(
            button("Batch")
                .key("token-inspector-batch-toggle")
                .variant(ButtonVariant::Secondary)
                .active(batch_open)
                .on_click(clone!(
                    [self.show_batch => sig, self.show_add_token => add_sig],
                    move || {
                        let next = !sig.get_untracked();
                        sig.set(next);
                        if next {
                            add_sig.set(false);
                        }
                    }
                ))
                .build(),
        )
        .build()
        .flex_fill();

        let add_btn = Tooltip::new(
            "Create a new project design token ($palette color, spacing, corner radius, or opacity)",
        )
        .key("token-inspector-add-toggle-tip")
        .placement(OverlayAlignment::Bottom)
        .delay_group("token-inspector")
        .trigger(
            button("Token")
                .key("token-inspector-add-toggle")
                .icon(lumina_ui::WidgetIcons::builtin().plus)
                .variant(ButtonVariant::Secondary)
                .active(add_open)
                .build()
                .label("Add custom design token")
                .on_click(clone!(
                    [self.show_add_token => sig, self.show_batch => batch_sig],
                    move || {
                        let next = !sig.get_untracked();
                        sig.set(next);
                        if next {
                            batch_sig.set(false);
                        }
                    }
                )),
        )
        .build()
        .flex_fill();

        let mut action_row = vec![add_btn, batch_btn];
        if let Some(ref on_theme) = self.on_open_theme {
            action_row.push(
                Tooltip::new("Open the full Theme Editor workspace")
                    .key("token-inspector-open-theme-tip")
                    .placement(OverlayAlignment::Bottom)
                    .delay_group("token-inspector")
                    .trigger(
                        button("Theme")
                            .key("token-inspector-open-theme")
                            .variant(ButtonVariant::Ghost)
                            .on_click(clone!([on_theme => cb], move || cb()))
                            .build(),
                    )
                    .build(),
            );
        }

        let header = vstack([
            search_box.fill_width(),
            hstack(action_row).gap(Space::Xs).build().fill_width(),
        ])
        .gap(Space::Xs)
        .padding_edges(Space::Sm, Space::Sm, Space::Sm, Space::Sm)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .background(tc.surface)
        });

        // ── Collapsible Batch Token Edits Drawer (§3.3) ─────────────────
        let batch_drawer = collapsible(batch_open, self.build_batch_drawer(&proj, pole))
            .key("token-inspector-batch-drawer")
            .build();

        // ── Collapsible Add Custom Token Drawer ─────────────────────────
        let add_drawer = collapsible(add_open, self.build_add_token_drawer())
            .key("token-inspector-add-drawer")
            .build();

        // ── Token TreeView (§3.1) ───────────────────────────────────────
        let tree_roots = self.build_tree_nodes(&proj, &resolved, &usage_index, &query);
        let tree = tree_view(
            &tree_roots,
            clone!([self => st, selected], move |data, _depth, _selected| {
                st.render_tree_row(data, selected.as_ref())
            }),
        )
        .a11y_label(|item| match item {
            TokenTreeItem::Category {
                category,
                token_count,
                ..
            } => format!("{} ({token_count})", category.label()),
            TokenTreeItem::Token {
                token_ref,
                value_text,
                ..
            } => format!("{}: {value_text}", token_ref.name),
            TokenTreeItem::Usage(u) => {
                format!(
                    "{} \u{203a} {} ({})",
                    u.screen_name, u.node_name, u.property
                )
            }
        })
        .node_icon(|item, _has_children| match item {
            TokenTreeItem::Category { .. } => Some(lumina_ui::WidgetIcons::builtin().folder),
            TokenTreeItem::Token { .. } | TokenTreeItem::Usage(_) => None,
        })
        .expanded_signal(self.expanded.clone())
        .indent_width(12.0)
        .horizontal_overflow(true)
        .build()
        .key("token-inspector-tree")
        .fill_width();

        let tree_scroll = scroll_view(tree)
            .controller(&self.scroll)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
            });

        let mut children = vec![
            header,
            divider().build(),
            batch_drawer,
            add_drawer,
            tree_scroll,
        ];

        // ── Pinned Inline Editor Card for the Selected Token ────────────
        if let Some(ref tok) = selected {
            children.push(divider().build());
            children.push(self.build_inline_editor(tok, &proj, &resolved, &usage_index));
        } else {
            let total_bindings: usize = usage_index.by_token.values().map(Vec::len).sum();
            let footer_hint = hstack([
                label(format!(
                    "{total_bindings} binding{}",
                    if total_bindings == 1 { "" } else { "s" }
                ))
                .caption()
                .truncate()
                .build()
                .with_style(|s| s.min_width(0.0)),
                spacer().into(),
                label("Click to edit")
                    .caption()
                    .tertiary()
                    .truncate()
                    .build()
                    .no_shrink(),
            ])
            .padding_edges(Space::Xs, Space::Sm, Space::Xs, Space::Sm)
            .build()
            .with_style(move |s| {
                s.width_percent(100.0)
                    .flex_shrink(0.0)
                    .background(tc.surface)
            });
            children.push(divider().build());
            children.push(footer_hint);
        }

        vstack(children)
            .gap(Space::None)
            .build()
            .key("token-inspector-root")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height_percent(100.0)
                    .flex_grow(1.0)
                    .min_width(0.0)
                    .min_height(0.0)
                    .overflow(Overflow::Hidden)
                    .background(tc.surface)
            })
    }

    fn build_batch_drawer(&self, proj: &Project, pole: ThemePole) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        let border_thin_summary =
            preview_batch_edit(proj, pole, BatchEditOp::AdjustAllBorders { delta_px: -1.0 });
        let border_thick_summary =
            preview_batch_edit(proj, pole, BatchEditOp::AdjustAllBorders { delta_px: 1.0 });
        let tokenize_summary = preview_batch_edit(proj, pole, BatchEditOp::TokenizeRawValues);

        let step_btn =
            |lbl: &'static str, key: &'static str, tip: String, op: BatchEditOp| -> View {
                Tooltip::new(tip)
                    .key(format!("{key}-tip"))
                    .placement(OverlayAlignment::Top)
                    .delay_group("token-inspector")
                    .trigger(
                        button(lbl)
                            .key(key)
                            .variant(ButtonVariant::Secondary)
                            .on_click(clone!([self => st], move || st.run_batch(op)))
                            .build(),
                    )
                    .build()
                    .flex_fill()
            };

        let stepper_row = |title: &'static str, left: View, right: View| -> View {
            hstack([
                label(title)
                    .caption()
                    .truncate()
                    .build()
                    .with_style(|s| s.width(56.0).flex_shrink(0.0)),
                left,
                right,
            ])
            .gap(Space::Xs)
            .build()
            .fill_width()
        };

        let border_thin_count = border_thin_summary.affected_count;
        let border_thick_count = border_thick_summary.affected_count;
        let tokenize_count = tokenize_summary.affected_count;
        let tokenize_btn = Tooltip::new(format!(
            "Bind {tokenize_count} matching raw color, spacing, gap, corner radius, and opacity values across all screens to design tokens (1 undo step)"
        ))
        .key("batch-tokenize-raw-tip")
        .placement(OverlayAlignment::Top)
        .delay_group("token-inspector")
        .trigger(
            button(format!("Tokenize Raw Values ({tokenize_count})"))
                .key("batch-tokenize-raw")
                .variant(ButtonVariant::Secondary)
                .on_click(clone!([self => st], move || {
                    st.run_batch(BatchEditOp::TokenizeRawValues)
                }))
                .build()
                .fill_width(),
        )
        .build()
        .fill_width();

        let body = vstack([
            label("BATCH EDITS (1 UNDO STEP)").caption()
                .weight(FontWeight::SemiBold)
                .build(),
            stepper_row(
                "Borders",
                step_btn(
                    "\u{2212}1px",
                    "batch-borders-minus",
                    format!(
                        "Make all borders 1px thinner across the project ({border_thin_count} affected) — 1 undo step"
                    ),
                    BatchEditOp::AdjustAllBorders { delta_px: -1.0 },
                ),
                step_btn(
                    "+1px",
                    "batch-borders-plus",
                    format!(
                        "Make all borders 1px thicker across the project ({border_thick_count} affected) — 1 undo step"
                    ),
                    BatchEditOp::AdjustAllBorders { delta_px: 1.0 },
                ),
            ),
            stepper_row(
                "Radii",
                step_btn(
                    "\u{2212}2px",
                    "batch-radii-minus",
                    "Decrease all theme and custom corner radius tokens by 2px — 1 undo step"
                        .to_string(),
                    BatchEditOp::AdjustAllRadii { delta_px: -2.0 },
                ),
                step_btn(
                    "+2px",
                    "batch-radii-plus",
                    "Increase all theme and custom corner radius tokens by 2px — 1 undo step"
                        .to_string(),
                    BatchEditOp::AdjustAllRadii { delta_px: 2.0 },
                ),
            ),
            stepper_row(
                "Spacing",
                step_btn(
                    "\u{00D7}0.85",
                    "batch-space-tight",
                    "Tighten all theme and custom spacing tokens by 15% — 1 undo step".to_string(),
                    BatchEditOp::ScaleAllSpacing { factor: 0.85 },
                ),
                step_btn(
                    "\u{00D7}1.15",
                    "batch-space-roomy",
                    "Expand all theme and custom spacing tokens by 15% — 1 undo step".to_string(),
                    BatchEditOp::ScaleAllSpacing { factor: 1.15 },
                ),
            ),
            stepper_row(
                "Type",
                step_btn(
                    "\u{2212}1px",
                    "batch-type-minus",
                    "Decrease all typography tier sizes by 1px — 1 undo step".to_string(),
                    BatchEditOp::AdjustAllTypeSizes { delta_px: -1.0 },
                ),
                step_btn(
                    "+1px",
                    "batch-type-plus",
                    "Increase all typography tier sizes by 1px — 1 undo step".to_string(),
                    BatchEditOp::AdjustAllTypeSizes { delta_px: 1.0 },
                ),
            ),
            stepper_row(
                "Opacity",
                step_btn(
                    "\u{2212}10%",
                    "batch-opacity-minus",
                    "Decrease all non-opaque opacity tokens by 10% — 1 undo step".to_string(),
                    BatchEditOp::AdjustAllOpacities { delta: -0.10 },
                ),
                step_btn(
                    "+10%",
                    "batch-opacity-plus",
                    "Increase all non-opaque opacity tokens by 10% — 1 undo step".to_string(),
                    BatchEditOp::AdjustAllOpacities { delta: 0.10 },
                ),
            ),
            tokenize_btn,
        ])
        .gap(Space::Px(6.0))
        .padding(Space::Sm)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .background(tc.surface_elevated)
        });

        vstack([body, divider().build()])
            .gap(Space::None)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
    }

    fn build_add_token_drawer(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let kind = self.new_token_kind.get();

        let seg = segmented_control_controlled(
            &["Color", "Space", "Radius", "Opacity"],
            Some(kind),
            clone!(
                [self.new_token_kind => kind_sig, self.new_token_num => num_sig],
                move |idx| {
                    kind_sig.set(idx);
                    match idx {
                        1 => num_sig.set(16.0),
                        2 => num_sig.set(10.0),
                        3 => num_sig.set(0.75),
                        _ => {}
                    }
                }
            ),
        )
        .key("token-add-kind-seg")
        .label("New token category")
        .build();

        let placeholder = match kind {
            0 => "brand_accent",
            1 => "card-pad",
            2 => "surface-radius",
            _ => "overlay-dim",
        };
        let name_input = text_input(&self.new_token_name)
            .label("New token name")
            .key("token-add-name-input")
            .placeholder(placeholder)
            .on_submit(clone!([self => st], move |_| st.commit_add_custom_token()))
            .build()
            .flex_fill();

        let val_control: View = if kind == 0 {
            color_swatch(&self.new_token_swatch)
                .label("New palette token color")
                .build()
        } else if kind == 3 {
            number_input(&self.new_token_num)
                .label("New token opacity")
                .range(0.0, 1.0)
                .step(0.05)
                .precision(2)
                .build()
                .with_style(|s| s.width(68.0).flex_shrink(0.0))
        } else {
            number_input(&self.new_token_num)
                .label("New token pixels")
                .range(0.0, 256.0)
                .step(1.0)
                .precision(0)
                .build()
                .with_style(|s| s.width(68.0).flex_shrink(0.0))
        };

        let add_confirm = button("Add")
            .key("token-add-confirm-btn")
            .variant(ButtonVariant::Primary)
            .on_click(clone!([self => st], move || st.commit_add_custom_token()))
            .build();

        let body = vstack([
            label("NEW CUSTOM TOKEN").caption().build(),
            seg,
            hstack([name_input, val_control, add_confirm])
                .gap(Space::Xs)
                .build()
                .fill_width(),
        ])
        .gap(Space::Xs)
        .padding(Space::Sm)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .background(tc.surface_elevated)
        });

        vstack([body, divider().build()])
            .gap(Space::None)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_shrink(0.0))
    }

    fn build_tree_nodes(
        &self,
        proj: &Project,
        resolved: &ResolvedTokens,
        usage_index: &crate::tokens::TokenUsageIndex,
        query: &str,
    ) -> Vec<TreeNode<TokenTreeItem>> {
        let matches_query = |cat: TokenCategory, name: &str| -> bool {
            query.is_empty()
                || name.to_ascii_lowercase().contains(query)
                || cat.label().to_ascii_lowercase().contains(query)
        };

        let make_token_node = |tag: u8,
                               tok_ref: TokenRef,
                               preview: TokenPreview,
                               value_text: String|
         -> TreeNode<TokenTreeItem> {
            let usages = usage_index.usages(&tok_ref);
            let usage_children: Vec<TreeNode<TokenTreeItem>> = usages
                .iter()
                .enumerate()
                .map(|(i, u)| {
                    TreeNode::leaf(
                        stable_token_node_id(
                            tag.wrapping_add(100),
                            &format!("{}:{}:{}:{}", tok_ref.name, u.node_id, u.property, i),
                        ),
                        TokenTreeItem::Usage(u.clone()),
                    )
                })
                .collect();
            let id = stable_token_node_id(tag, &tok_ref.name);
            let item = TokenTreeItem::Token {
                token_ref: tok_ref,
                preview,
                value_text,
                usage_count: usages.len(),
            };
            if usage_children.is_empty() {
                TreeNode::leaf(id, item)
            } else {
                TreeNode::new(id, item).children(usage_children)
            }
        };

        let mut roots = Vec::new();

        // 1. Colors (semantic roles + $palette)
        let mut color_nodes = Vec::new();
        let mut color_usages = 0usize;
        for &role in ThemeColorRole::ALL {
            let name = color_token_name(role);
            if !matches_query(TokenCategory::Colors, name) {
                continue;
            }
            let col = resolved
                .colors
                .get(name)
                .copied()
                .unwrap_or(Color::TRANSPARENT);
            let tok_ref = TokenRef::new(TokenCategory::Colors, name);
            color_usages += usage_index.count(&tok_ref);
            color_nodes.push(make_token_node(
                1,
                tok_ref,
                TokenPreview::Color(col),
                format_color_hex(col),
            ));
        }
        for pal in &resolved.palette_names {
            let name = format!("${pal}");
            if !matches_query(TokenCategory::Colors, &name) {
                continue;
            }
            let col = resolved
                .colors
                .get(&name)
                .copied()
                .unwrap_or(Color::TRANSPARENT);
            let tok_ref = TokenRef::new(TokenCategory::Colors, name);
            color_usages += usage_index.count(&tok_ref);
            color_nodes.push(make_token_node(
                1,
                tok_ref,
                TokenPreview::Color(col),
                format_color_hex(col),
            ));
        }
        if !color_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Colors.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Colors,
                        token_count: color_nodes.len(),
                        usage_count: color_usages,
                    },
                )
                .children(color_nodes),
            );
        }

        // 2. Spacing (xs..xxl + custom)
        let mut space_nodes = Vec::new();
        let mut space_usages = 0usize;
        for name in resolved.spacing_names() {
            if !matches_query(TokenCategory::Spacing, &name) {
                continue;
            }
            let px = resolved.spacing.get(&name).copied().unwrap_or(0.0);
            let tok_ref = TokenRef::new(TokenCategory::Spacing, name);
            space_usages += usage_index.count(&tok_ref);
            space_nodes.push(make_token_node(
                2,
                tok_ref,
                TokenPreview::Spacing(px),
                format!("{px:.0} px"),
            ));
        }
        if !space_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Spacing.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Spacing,
                        token_count: space_nodes.len(),
                        usage_count: space_usages,
                    },
                )
                .children(space_nodes),
            );
        }

        // 3. Radii (none..full + custom)
        let mut radii_nodes = Vec::new();
        let mut radii_usages = 0usize;
        for name in resolved.radius_names() {
            if !matches_query(TokenCategory::Radii, &name) {
                continue;
            }
            let px = resolved.radii.get(&name).copied().unwrap_or(0.0);
            let tok_ref = TokenRef::new(TokenCategory::Radii, name);
            radii_usages += usage_index.count(&tok_ref);
            let val_str = if px >= 999.0 {
                "pill".to_string()
            } else {
                format!("{px:.0} px")
            };
            radii_nodes.push(make_token_node(
                3,
                tok_ref,
                TokenPreview::Radius(px),
                val_str,
            ));
        }
        if !radii_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Radii.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Radii,
                        token_count: radii_nodes.len(),
                        usage_count: radii_usages,
                    },
                )
                .children(radii_nodes),
            );
        }

        // 4. Typography (10 TextTier tokens)
        let mut type_nodes = Vec::new();
        let mut type_usages = 0usize;
        for &tier in DescTextTier::ALL {
            let name = typography_token_name(tier);
            if !matches_query(TokenCategory::Typography, name) {
                continue;
            }
            let metrics = resolved.resolve_typography(tier);
            let tok_ref = TokenRef::new(TokenCategory::Typography, name);
            type_usages += usage_index.count(&tok_ref);
            let summary = if metrics.letter_spacing.abs() >= 0.01 {
                format!("{:.0} px · {:+.2}", metrics.size, metrics.letter_spacing)
            } else {
                format!("{:.0} px", metrics.size)
            };
            type_nodes.push(make_token_node(
                4,
                tok_ref,
                TokenPreview::Typography,
                summary,
            ));
        }
        if !type_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Typography.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Typography,
                        token_count: type_nodes.len(),
                        usage_count: type_usages,
                    },
                )
                .children(type_nodes),
            );
        }

        // 5. Shadows (6 ShadowToken levels)
        let mut shadow_nodes = Vec::new();
        let mut shadow_usages = 0usize;
        for &lvl in ShadowToken::ALL {
            let name = lvl.token_name();
            if !matches_query(TokenCategory::Shadows, name) {
                continue;
            }
            let preset = resolved.resolve_shadow(lvl);
            let tok_ref = TokenRef::new(TokenCategory::Shadows, name);
            shadow_usages += usage_index.count(&tok_ref);
            let val_str = if preset.softness <= 0.01 && preset.color.alpha() <= 0.01 {
                "flat".to_string()
            } else {
                format!("{:.0}px / y{:.0}", preset.softness, preset.offset[1])
            };
            shadow_nodes.push(make_token_node(
                5,
                tok_ref,
                TokenPreview::Shadow(preset.softness),
                val_str,
            ));
        }
        if !shadow_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Shadows.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Shadows,
                        token_count: shadow_nodes.len(),
                        usage_count: shadow_usages,
                    },
                )
                .children(shadow_nodes),
            );
        }

        // 6. Opacity (built-in + custom)
        let mut opacity_nodes = Vec::new();
        let mut opacity_usages = 0usize;
        for name in resolved.opacity_names() {
            if !matches_query(TokenCategory::Opacity, &name) {
                continue;
            }
            let val = resolved.opacity.get(&name).copied().unwrap_or(1.0);
            let tok_ref = TokenRef::new(TokenCategory::Opacity, name);
            opacity_usages += usage_index.count(&tok_ref);
            opacity_nodes.push(make_token_node(
                6,
                tok_ref,
                TokenPreview::Opacity(val),
                format!("{:.0}%", val * 100.0),
            ));
        }
        if !opacity_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Opacity.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Opacity,
                        token_count: opacity_nodes.len(),
                        usage_count: opacity_usages,
                    },
                )
                .children(opacity_nodes),
            );
        }

        // 7. Materials (unified view of Project::materials)
        let mut mat_nodes = Vec::new();
        let mut mat_usages = 0usize;
        for name in proj.materials.keys() {
            if !matches_query(TokenCategory::Materials, name) {
                continue;
            }
            let tok_ref = TokenRef::new(TokenCategory::Materials, name.clone());
            mat_usages += usage_index.count(&tok_ref);
            mat_nodes.push(make_token_node(
                7,
                tok_ref,
                TokenPreview::Material,
                "material".to_string(),
            ));
        }
        if !mat_nodes.is_empty() {
            roots.push(
                TreeNode::new(
                    TokenCategory::Materials.tree_node_id(),
                    TokenTreeItem::Category {
                        category: TokenCategory::Materials,
                        token_count: mat_nodes.len(),
                        usage_count: mat_usages,
                    },
                )
                .children(mat_nodes),
            );
        }

        roots
    }

    fn render_tree_row(&self, item: &TokenTreeItem, selected: Option<&TokenRef>) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();

        match item {
            TokenTreeItem::Category {
                category,
                token_count,
                usage_count,
            } => {
                let mut row = vec![
                    label(category.label())
                        .tier(TextTier::Caption)
                        .weight(FontWeight::SemiBold)
                        .build(),
                    label(format!("({token_count})"))
                        .caption()
                        .tertiary()
                        .build(),
                    spacer().into(),
                ];
                if *usage_count > 0 {
                    let (bg, fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.14);
                    row.push(
                        View::new()
                            .style(
                                Style::new()
                                    .padding_vh(Space::Px(1.0), Space::Px(5.0))
                                    .corner_radius(Radius::Sm)
                                    .background(bg)
                                    .flex_shrink(0.0),
                            )
                            .child(
                                label(format!("{usage_count} used"))
                                    .tier(TextTier::Footnote)
                                    .color(fg)
                                    .build(),
                            ),
                    );
                }
                hstack(row).gap(Space::Xs).build().fill_width()
            }

            TokenTreeItem::Token {
                token_ref,
                preview,
                value_text,
                usage_count,
                ..
            } => {
                let is_selected = selected.is_some_and(|s| s == token_ref);
                let chip = self.render_preview_chip(preview, tc);

                let mut row_items = vec![
                    chip,
                    label(&token_ref.name)
                        .tier(TextTier::Caption)
                        .weight(if is_selected {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Normal
                        })
                        .truncate()
                        .build()
                        .flex_fill(),
                    label(value_text).caption().tertiary().build().no_shrink(),
                ];
                if *usage_count > 0 {
                    let (bg, fg) = crate::theme::accent_pill(tc.primary, tc.surface, 0.16);
                    row_items.push(
                        View::new()
                            .style(
                                Style::new()
                                    .padding_vh(Space::Px(0.5), Space::Px(4.0))
                                    .corner_radius(Radius::Full)
                                    .background(bg)
                                    .flex_shrink(0.0),
                            )
                            .child(
                                label(usage_count.to_string())
                                    .tier(TextTier::Footnote)
                                    .color(fg)
                                    .build(),
                            ),
                    );
                }

                let row_bg = if is_selected {
                    tc.selection
                } else {
                    Color::TRANSPARENT
                };
                let focus_ring_border = tc.focus_ring;
                hstack(row_items)
                    .gap(Space::Xs)
                    .padding_edges(Space::Px(2.0), Space::Xs, Space::Px(2.0), Space::Xs)
                    .build()
                    .with_style(move |s| {
                        s.width_percent(100.0)
                            .background(row_bg)
                            .corner_radius(Radius::Sm)
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(if is_selected {
                        tc.selection
                    } else {
                        tc.hover_overlay
                    }))
                    .focused_style(StyleOverride::new().border(1.0, focus_ring_border))
                    .role(Role::Button)
                    .focusable(true)
                    .label(format!("Edit token {}", token_ref.name))
                    .on_click_event(clone!([self => st, token_ref => tok], move |_| {
                        let next = if is_selected { None } else { Some(tok.clone()) };
                        st.select_token(next);
                        EventResult::Consume
                    }))
            }

            TokenTreeItem::Usage(usage) => {
                let sc_idx = usage.screen_idx;
                let focus_ring_border = tc.focus_ring;
                hstack([
                    label(format!("{} \u{00B7} {}", usage.node_name, usage.property))
                        .caption()
                        .truncate()
                        .build()
                        .flex_fill(),
                    label(&usage.screen_name)
                        .caption()
                        .tertiary()
                        .build()
                        .no_shrink(),
                ])
                .gap(Space::Xs)
                .padding_edges(Space::Px(1.0), Space::Xs, Space::Px(1.0), Space::Xs)
                .build()
                .with_style(|s| {
                    s.width_percent(100.0)
                        .corner_radius(Radius::Sm)
                        .cursor(CursorStyle::Pointer)
                })
                .hover_style(StyleOverride::new().background(tc.hover_overlay))
                .focused_style(StyleOverride::new().border(1.0, focus_ring_border))
                .role(Role::Button)
                .focusable(true)
                .label(format!(
                    "Reveal {} ({}) on {}",
                    usage.node_name, usage.property, usage.screen_name
                ))
                .on_click_event(clone!(
                    [self.on_reveal_node => on_reveal, usage.node_id => node_id],
                    move |_| {
                        if let Some(ref cb) = on_reveal {
                            cb(sc_idx, node_id.clone());
                        }
                        EventResult::Consume
                    }
                ))
            }
        }
    }

    fn render_preview_chip(
        &self,
        preview: &TokenPreview,
        tc: &lumina_ui::theme::ThemeColors,
    ) -> View {
        match *preview {
            TokenPreview::Color(col) => View::new().style(
                Style::new()
                    .size(12.0, 12.0)
                    .corner_radius(Radius::Sm)
                    .background(col)
                    .border(1.0, tc.border.with_alpha(0.75))
                    .flex_shrink(0.0),
            ),
            TokenPreview::Spacing(px) => {
                let bar_w = (px * 0.45).clamp(2.0, 14.0);
                View::new()
                    .style(
                        Style::new()
                            .size(16.0, 12.0)
                            .align(AlignItems::Center)
                            .flex_shrink(0.0),
                    )
                    .child(
                        View::new().style(
                            Style::new()
                                .width(bar_w)
                                .height(4.0)
                                .corner_radius(Radius::Px(1.5))
                                .background(tc.primary),
                        ),
                    )
            }
            TokenPreview::Radius(px) => View::new().style(
                Style::new()
                    .size(12.0, 12.0)
                    .corner_radius(Radius::Px(px.min(6.0)))
                    .background(tc.surface_elevated)
                    .border(1.0, tc.primary)
                    .flex_shrink(0.0),
            ),
            TokenPreview::Typography => View::new()
                .style(Style::new().size(16.0, 12.0).center().flex_shrink(0.0))
                .child(
                    label("Aa")
                        .tier(TextTier::Footnote)
                        .weight(FontWeight::SemiBold)
                        .color(tc.primary)
                        .build(),
                ),
            TokenPreview::Shadow(soft) => View::new().style(
                Style::new()
                    .size(12.0, 12.0)
                    .corner_radius(Radius::Px(3.0))
                    .background(tc.surface_elevated)
                    .border(1.0, tc.border.with_alpha(0.75))
                    .shadow(
                        soft.clamp(0.0, 4.0),
                        Color::BLACK.with_alpha(if soft > 0.1 { 0.35 } else { 0.0 }),
                        [0.0, 1.0],
                    )
                    .flex_shrink(0.0),
            ),
            TokenPreview::Opacity(alpha) => View::new().style(
                Style::new()
                    .size(12.0, 12.0)
                    .corner_radius(Radius::Full)
                    .background(tc.primary.with_alpha(alpha.clamp(0.05, 1.0)))
                    .border(1.0, tc.border.with_alpha(0.75))
                    .flex_shrink(0.0),
            ),
            TokenPreview::Material => View::new().style(
                Style::new()
                    .size(12.0, 12.0)
                    .corner_radius(Radius::Full)
                    .background(tc.secondary.with_alpha(0.65))
                    .border(1.0, tc.border)
                    .flex_shrink(0.0),
            ),
        }
    }

    /// Pinned inline editor card for the currently selected token, with live
    /// value mutation, propagation badge, and one-click binding to the active selection.
    fn build_inline_editor(
        &self,
        tok: &TokenRef,
        proj: &Project,
        resolved: &ResolvedTokens,
        usage_index: &crate::tokens::TokenUsageIndex,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let consumers = usage_index.count(tok);
        let sel_ids = self.selection.get();
        let has_selection = !sel_ids.is_empty();
        let selection_has_text_widget = {
            let screen_idx = self.active_screen.get_untracked();
            proj.screens.get(screen_idx).is_some_and(|scr| {
                sel_ids.iter().any(|id| {
                    scr.root
                        .find_node(id)
                        .is_some_and(|n| supports_text_tier(&n.widget))
                })
            })
        };

        // Sync editor control values to latest resolved token state without triggering callbacks.
        self.sync_editor_controls(tok, resolved);

        let header = hstack([
            label(&tok.name)
                .tier(TextTier::Caption)
                .weight(FontWeight::SemiBold)
                .truncate()
                .build()
                .flex_fill(),
            label(format!(
                "{consumers} consumer{}",
                if consumers == 1 { "" } else { "s" }
            ))
            .caption()
            .build()
            .no_shrink(),
            icon_button(
                lumina_ui::WidgetIcons::builtin().close,
                "Close token editor",
            )
            .size(12.0)
            .color(tc.text_secondary)
            .on_click(clone!([self => st], move || st.select_token(None)))
            .build(),
        ])
        .gap(Space::Xs)
        .build()
        .fill_width();

        let mut rows: Vec<View> = vec![header];

        match tok.category {
            TokenCategory::Colors => {
                let is_palette = tok.name.starts_with('$');
                let col_hex = resolved
                    .resolve_color(&ColorValue::token(&tok.name))
                    .map(format_color_hex)
                    .unwrap_or_default();
                let mut edit_row = vec![
                    color_swatch(&self.edit_color)
                        .key("token-inline-color-swatch")
                        .label(format!("Edit color token {}", tok.name))
                        .on_change(clone!([self => st, tok.name => name], move |c: Color| {
                            let pole = st.active_pole.get_untracked();
                            let ok = edit::commit(
                                &st.project,
                                &st.undo,
                                &st.toasts,
                                clone!([name], move |p| {
                                    let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                        if let Some(pal) = name.strip_prefix('$') {
                                            doc.set_palette_entry(pal, c);
                                        } else if let Some(role) =
                                            crate::tokens::color_role_from_token_name(&name)
                                        {
                                            doc.set_color_override(role, c);
                                        }
                                    });
                                }),
                            );
                            if ok {
                                st.sync_store_after_edit();
                            }
                        }))
                        .build(),
                    label(col_hex).caption().build(),
                    spacer().into(),
                ];
                if is_palette {
                    let pal_key = tok.name.trim_start_matches('$').to_string();
                    let confirming =
                        self.pending_delete_token.get().as_deref() == Some(tok.name.as_str());
                    if confirming {
                        edit_row.push(
                            button("Confirm Delete")
                                .variant(ButtonVariant::Danger)
                                .on_click(clone!([self => st, tok.name => tok_name], move || {
                                    let pole = st.active_pole.get_untracked();
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        clone!([pal_key => k], move |p| {
                                            let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                                doc.remove_palette_entry(&k);
                                            });
                                        }),
                                    ) {
                                        st.pending_delete_token.set(None);
                                        st.sync_store_after_edit();
                                        st.select_token(None);
                                        let undo_sc = st
                                            .actions
                                            .shortcut_display(crate::keybindings::EDIT_UNDO)
                                            .unwrap_or_else(|| crate::shortcuts::undo().display());
                                        st.toasts.info(format!(
                                            "Deleted token \"{tok_name}\" — press {undo_sc} to undo"
                                        ));
                                    }
                                }))
                                .build(),
                        );
                        edit_row.push(
                            button("Cancel")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!([self.pending_delete_token => p], move || {
                                    p.set(None);
                                }))
                                .build(),
                        );
                    } else {
                        edit_row.push(
                            button("Delete")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!(
                                    [self.pending_delete_token => p, tok.name => tok_name],
                                    move || p.set(Some(tok_name.clone()))
                                ))
                                .build(),
                        );
                    }
                }
                rows.push(hstack(edit_row).gap(Space::Xs).build().fill_width());
                if has_selection {
                    let bind = |lbl: &'static str, target: &'static str, tip: String| {
                        Tooltip::new(tip)
                            .key(format!("token-bind-color-{target}-tip"))
                            .placement(OverlayAlignment::Top)
                            .delay_group("token-inspector")
                            .trigger(
                                button(lbl)
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(clone!([self => st, tok => t], move || {
                                        st.apply_selected_token_to_selection(&t, target)
                                    }))
                                    .build(),
                            )
                            .build()
                            .flex_fill()
                    };
                    rows.push(
                        hstack([
                            bind(
                                "Set Fill",
                                "background",
                                format!(
                                    "Bind '{}' to the selected widget's background fill",
                                    tok.name
                                ),
                            ),
                            bind(
                                "Set Text",
                                "text",
                                format!("Bind '{}' to the selected widget's text color", tok.name),
                            ),
                            bind(
                                "Set Border",
                                "border",
                                format!(
                                    "Bind '{}' to the selected widget's border color (adds a 1px border if none)",
                                    tok.name
                                ),
                            ),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                }
            }

            TokenCategory::Spacing => {
                let is_custom = SpacingTokenSlot::parse(&tok.name).is_none();
                let mut edit_row = vec![
                    label("Pixels").caption().build(),
                    number_input(&self.edit_scalar)
                        .label("Spacing pixels")
                        .key("token-inline-spacing-input")
                        .range(NON_NEGATIVE.min, 256.0)
                        .step(1.0)
                        .precision(1)
                        .on_change(clone!([self => st, tok.name => name], move |val: f32| {
                            let pole = st.active_pole.get_untracked();
                            let ok = edit::commit(
                                &st.project,
                                &st.undo,
                                &st.toasts,
                                clone!([name], move |p| {
                                    if let Some(slot) = SpacingTokenSlot::parse(&name) {
                                        let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                            doc.set_nested_field(
                                                "spacing",
                                                slot.theme_field(),
                                                serde_json::json!(val.max(0.0)),
                                            );
                                        });
                                    } else {
                                        p.tokens.spacing.insert(name, val.max(0.0));
                                    }
                                }),
                            );
                            if ok {
                                st.sync_store_after_edit();
                            }
                        }))
                        .build()
                        .flex_fill(),
                ];
                if is_custom {
                    let confirming =
                        self.pending_delete_token.get().as_deref() == Some(tok.name.as_str());
                    if confirming {
                        edit_row.push(
                            button("Confirm Delete")
                                .variant(ButtonVariant::Danger)
                                .on_click(clone!([self => st, tok.name => k], move || {
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        clone!([k], move |p| {
                                            p.tokens.spacing.remove(&k);
                                        }),
                                    ) {
                                        st.pending_delete_token.set(None);
                                        st.sync_store_after_edit();
                                        st.select_token(None);
                                        let undo_sc = st
                                            .actions
                                            .shortcut_display(crate::keybindings::EDIT_UNDO)
                                            .unwrap_or_else(|| crate::shortcuts::undo().display());
                                        st.toasts.info(format!(
                                            "Deleted token \"{k}\" — press {undo_sc} to undo"
                                        ));
                                    }
                                }))
                                .build(),
                        );
                        edit_row.push(
                            button("Cancel")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!([self.pending_delete_token => p], move || {
                                    p.set(None);
                                }))
                                .build(),
                        );
                    } else {
                        edit_row.push(
                            button("Delete")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!(
                                    [self.pending_delete_token => p, tok.name => k],
                                    move || p.set(Some(k.clone()))
                                ))
                                .build(),
                        );
                    }
                }
                rows.push(hstack(edit_row).gap(Space::Xs).build().fill_width());
                if has_selection {
                    let px_str = resolved
                        .resolve_spacing(&tok.name)
                        .map(|v| format!("{v:.0}px"))
                        .unwrap_or_default();
                    rows.push(
                        hstack([
                            Tooltip::new(format!(
                                "Bind '{}' ({px_str}) as uniform padding on the selected widget (clears custom padding)",
                                tok.name
                            ))
                            .key("token-bind-padding-tip")
                            .placement(OverlayAlignment::Top)
                            .delay_group("token-inspector")
                            .trigger(
                                button("Set Padding")
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(clone!([self => st, tok => t], move || {
                                        st.apply_selected_token_to_selection(&t, "padding")
                                    }))
                                    .build(),
                            )
                            .build()
                            .flex_fill(),
                            Tooltip::new(format!(
                                "Bind '{}' ({px_str}) as the child spacing gap on the selected stack container",
                                tok.name
                            ))
                            .key("token-bind-gap-tip")
                            .placement(OverlayAlignment::Top)
                            .delay_group("token-inspector")
                            .trigger(
                                button("Set Gap")
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(clone!([self => st, tok => t], move || {
                                        st.apply_selected_token_to_selection(&t, "gap")
                                    }))
                                    .build(),
                            )
                            .build()
                            .flex_fill(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                }
            }

            TokenCategory::Radii => {
                let is_custom = RadiusTokenSlot::parse(&tok.name).is_none();
                let mut edit_row = vec![
                    label("Radius (px)").caption().build(),
                    number_input(&self.edit_scalar)
                        .label("Corner radius pixels")
                        .key("token-inline-radius-input")
                        .range(NON_NEGATIVE.min, 9999.0)
                        .step(1.0)
                        .precision(1)
                        .on_change(clone!([self => st, tok.name => name], move |val: f32| {
                            let pole = st.active_pole.get_untracked();
                            let ok = edit::commit(
                                &st.project,
                                &st.undo,
                                &st.toasts,
                                clone!([name], move |p| {
                                    if let Some(slot) = RadiusTokenSlot::parse(&name) {
                                        let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                            doc.set_nested_field(
                                                "radii",
                                                slot.name(),
                                                serde_json::json!(val.max(0.0)),
                                            );
                                        });
                                    } else {
                                        p.tokens.radii.insert(name, val.max(0.0));
                                    }
                                }),
                            );
                            if ok {
                                st.sync_store_after_edit();
                            }
                        }))
                        .build()
                        .flex_fill(),
                ];
                if is_custom {
                    let confirming =
                        self.pending_delete_token.get().as_deref() == Some(tok.name.as_str());
                    if confirming {
                        edit_row.push(
                            button("Confirm Delete")
                                .variant(ButtonVariant::Danger)
                                .on_click(clone!([self => st, tok.name => k], move || {
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        clone!([k], move |p| {
                                            p.tokens.radii.remove(&k);
                                        }),
                                    ) {
                                        st.pending_delete_token.set(None);
                                        st.sync_store_after_edit();
                                        st.select_token(None);
                                        let undo_sc = st
                                            .actions
                                            .shortcut_display(crate::keybindings::EDIT_UNDO)
                                            .unwrap_or_else(|| crate::shortcuts::undo().display());
                                        st.toasts.info(format!(
                                            "Deleted token \"{k}\" — press {undo_sc} to undo"
                                        ));
                                    }
                                }))
                                .build(),
                        );
                        edit_row.push(
                            button("Cancel")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!([self.pending_delete_token => p], move || {
                                    p.set(None);
                                }))
                                .build(),
                        );
                    } else {
                        edit_row.push(
                            button("Delete")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!(
                                    [self.pending_delete_token => p, tok.name => k],
                                    move || p.set(Some(k.clone()))
                                ))
                                .build(),
                        );
                    }
                }
                rows.push(hstack(edit_row).gap(Space::Xs).build().fill_width());
                if has_selection {
                    let r_str = resolved
                        .resolve_radius(&tok.name)
                        .map(|v| format!("{v:.0}px"))
                        .unwrap_or_default();
                    rows.push(
                        Tooltip::new(format!(
                            "Bind '{}' ({r_str}) to the selected widget's corner radius (clears custom radius)",
                            tok.name
                        ))
                        .key("token-bind-radius-tip")
                        .placement(OverlayAlignment::Top)
                        .delay_group("token-inspector")
                        .trigger(
                            button("Apply Radius to Selection")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!([self => st, tok => t], move || {
                                    st.apply_selected_token_to_selection(&t, "radius")
                                }))
                                .build()
                                .fill_width(),
                        )
                        .build()
                        .fill_width(),
                    );
                }
            }

            TokenCategory::Typography => {
                if let Some(&tier) = DescTextTier::ALL
                    .iter()
                    .find(|&&t| typography_token_name(t) == tok.name)
                {
                    rows.push(
                        hstack([
                            label("Size (px)").caption().build(),
                            number_input(&self.edit_scalar)
                                .label("Font size (px)")
                                .key("token-inline-type-input")
                                .range(FONT_SIZE.min, FONT_SIZE.max)
                                .step(1.0)
                                .precision(1)
                                .on_change(clone!([self => st], move |val: f32| {
                                    let pole = st.active_pole.get_untracked();
                                    let ok = edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        move |p| {
                                            let _ =
                                                mutate_project_theme_doc(p, pole, |doc, res| {
                                                    set_doc_type_tier_size(doc, res, tier, val);
                                                });
                                        },
                                    );
                                    if ok {
                                        st.sync_store_after_edit();
                                    }
                                }))
                                .build()
                                .flex_fill(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                    rows.push(
                        hstack([
                            label("Line Height").caption().build(),
                            number_input(&self.edit_line_height)
                                .label("Line Height")
                                .key("token-inline-type-lh")
                                .range(0.8, 2.5)
                                .step(0.05)
                                .precision(2)
                                .on_change(clone!([self => st], move |val: f32| {
                                    let pole = st.active_pole.get_untracked();
                                    let ok = edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        move |p| {
                                            let _ =
                                                mutate_project_theme_doc(p, pole, |doc, res| {
                                                    set_doc_type_tier_line_height(
                                                        doc, res, tier, val,
                                                    );
                                                });
                                        },
                                    );
                                    if ok {
                                        st.sync_store_after_edit();
                                    }
                                }))
                                .build()
                                .flex_fill(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                    rows.push(
                        hstack([
                            label("Letter Spacing").caption().build(),
                            number_input(&self.edit_letter_spacing)
                                .label("Letter Spacing")
                                .key("token-inline-type-tracking")
                                .range(-4.0, 16.0)
                                .step(0.1)
                                .precision(2)
                                .on_change(clone!([self => st], move |val: f32| {
                                    let pole = st.active_pole.get_untracked();
                                    let ok = edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        move |p| {
                                            let _ =
                                                mutate_project_theme_doc(p, pole, |doc, res| {
                                                    set_doc_type_tier_letter_spacing(
                                                        doc, res, tier, val,
                                                    );
                                                });
                                        },
                                    );
                                    if ok {
                                        st.sync_store_after_edit();
                                    }
                                }))
                                .build()
                                .flex_fill(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                    if has_selection {
                        let size_px = resolved.resolve_typography(tier).size;
                        let tip = if selection_has_text_widget {
                            format!(
                                "Set the selected widget's text tier to '{}' ({size_px:.0}px) and clear any custom font size so it scales reactively with this token",
                                tok.name
                            )
                        } else {
                            format!(
                                "Select a Label, Button, Badge, or Chip on the canvas to apply the '{}' typography tier",
                                tok.name
                            )
                        };
                        let mut btn = button(format!("Apply \"{}\" to Selection", tok.name))
                            .variant(ButtonVariant::Secondary)
                            .disabled(!selection_has_text_widget)
                            .build()
                            .fill_width();
                        if selection_has_text_widget {
                            btn = btn.on_click(clone!([self => st, tok => t], move || {
                                st.apply_selected_token_to_selection(&t, "tier")
                            }));
                        }
                        rows.push(
                            Tooltip::new(tip)
                                .key("token-bind-tier-tip")
                                .placement(OverlayAlignment::Top)
                                .delay_group("token-inspector")
                                .trigger(btn)
                                .build()
                                .fill_width(),
                        );
                    }
                }
            }

            TokenCategory::Shadows => {
                if let Some(lvl) = ShadowToken::parse(&tok.name) {
                    let cur_preset = resolved.resolve_shadow(lvl);
                    rows.push(
                        hstack([
                            label("Blur").caption().build(),
                            number_input(&self.edit_shadow_blur)
                                .label("Shadow blur")
                                .key("token-inline-shadow-blur")
                                .range(0.0, 64.0)
                                .step(1.0)
                                .precision(1)
                                .on_change(clone!([self => st], move |blur: f32| {
                                    let pole = st.active_pole.get_untracked();
                                    let mut next = cur_preset;
                                    next.softness = blur.max(0.0);
                                    if next.softness > 0.0 && next.color.alpha() <= 0.01 {
                                        next.color = Color::BLACK.with_alpha(0.18);
                                    }
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        move |p| {
                                            let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                                set_doc_shadow_preset(doc, lvl, next);
                                            });
                                        },
                                    ) {
                                        st.sync_store_after_edit();
                                    }
                                }))
                                .build()
                                .flex_fill(),
                            label("Y").caption().build(),
                            number_input(&self.edit_shadow_y)
                                .label("Shadow Y offset")
                                .key("token-inline-shadow-y")
                                .range(-32.0, 48.0)
                                .step(1.0)
                                .precision(1)
                                .on_change(clone!([self => st], move |y: f32| {
                                    let pole = st.active_pole.get_untracked();
                                    let mut next = cur_preset;
                                    next.offset[1] = y;
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        move |p| {
                                            let _ = mutate_project_theme_doc(p, pole, |doc, _| {
                                                set_doc_shadow_preset(doc, lvl, next);
                                            });
                                        },
                                    ) {
                                        st.sync_store_after_edit();
                                    }
                                }))
                                .build()
                                .flex_fill(),
                        ])
                        .gap(Space::Xs)
                        .build()
                        .fill_width(),
                    );
                    if has_selection {
                        rows.push(
                            Tooltip::new(format!(
                                "Bind the '{}' elevation shadow preset to the selected widget",
                                tok.name
                            ))
                            .key("token-bind-shadow-tip")
                            .placement(OverlayAlignment::Top)
                            .delay_group("token-inspector")
                            .trigger(
                                button("Apply Shadow to Selection")
                                    .variant(ButtonVariant::Secondary)
                                    .on_click(clone!([self => st, tok => t], move || {
                                        st.apply_selected_token_to_selection(&t, "shadow")
                                    }))
                                    .build()
                                    .fill_width(),
                            )
                            .build()
                            .fill_width(),
                        );
                    }
                }
            }

            TokenCategory::Opacity => {
                let is_custom = OpacityTokenSlot::parse(&tok.name).is_none();
                let mut edit_row = vec![
                    label("Opacity").caption().build(),
                    number_input(&self.edit_scalar)
                        .label("Opacity")
                        .key("token-inline-opacity-input")
                        .range(UNIT.min, UNIT.max)
                        .step(0.05)
                        .precision(2)
                        .on_change(clone!([self => st, tok.name => name], move |val: f32| {
                            let ok = edit::commit(
                                &st.project,
                                &st.undo,
                                &st.toasts,
                                clone!([name], move |p| {
                                    p.tokens.opacity.insert(name, val.clamp(0.0, 1.0));
                                }),
                            );
                            if ok {
                                st.sync_store_after_edit();
                            }
                        }))
                        .build()
                        .flex_fill(),
                ];
                if is_custom {
                    let confirming =
                        self.pending_delete_token.get().as_deref() == Some(tok.name.as_str());
                    if confirming {
                        edit_row.push(
                            button("Confirm Delete")
                                .variant(ButtonVariant::Danger)
                                .on_click(clone!([self => st, tok.name => k], move || {
                                    if edit::commit(
                                        &st.project,
                                        &st.undo,
                                        &st.toasts,
                                        clone!([k], move |p| {
                                            p.tokens.opacity.remove(&k);
                                        }),
                                    ) {
                                        st.pending_delete_token.set(None);
                                        st.sync_store_after_edit();
                                        st.select_token(None);
                                        let undo_sc = st
                                            .actions
                                            .shortcut_display(crate::keybindings::EDIT_UNDO)
                                            .unwrap_or_else(|| crate::shortcuts::undo().display());
                                        st.toasts.info(format!(
                                            "Deleted token \"{k}\" — press {undo_sc} to undo"
                                        ));
                                    }
                                }))
                                .build(),
                        );
                        edit_row.push(
                            button("Cancel")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!([self.pending_delete_token => p], move || {
                                    p.set(None);
                                }))
                                .build(),
                        );
                    } else {
                        edit_row.push(
                            button("Delete")
                                .variant(ButtonVariant::Ghost)
                                .on_click(clone!(
                                    [self.pending_delete_token => p, tok.name => k],
                                    move || p.set(Some(k.clone()))
                                ))
                                .build(),
                        );
                    }
                }
                rows.push(hstack(edit_row).gap(Space::Xs).build().fill_width());
                if has_selection {
                    let pct = resolved
                        .resolve_opacity(&tok.name)
                        .map(|v| format!("{:.0}%", v * 100.0))
                        .unwrap_or_default();
                    rows.push(
                        Tooltip::new(format!(
                            "Bind '{}' ({pct}) to the selected widget's opacity (clears custom opacity)",
                            tok.name
                        ))
                        .key("token-bind-opacity-tip")
                        .placement(OverlayAlignment::Top)
                        .delay_group("token-inspector")
                        .trigger(
                            button("Apply Opacity to Selection")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!([self => st, tok => t], move || {
                                    st.apply_selected_token_to_selection(&t, "opacity")
                                }))
                                .build()
                                .fill_width(),
                        )
                        .build()
                        .fill_width(),
                    );
                }
            }

            TokenCategory::Materials => {
                let mut btns = Vec::new();
                if let Some(ref on_mat) = self.on_open_material {
                    btns.push(
                        Tooltip::new(format!(
                            "Open '{}' in the Materials Studio editor",
                            tok.name
                        ))
                        .key("token-open-material-tip")
                        .placement(OverlayAlignment::Top)
                        .delay_group("token-inspector")
                        .trigger(
                            button("Edit in Materials")
                                .variant(ButtonVariant::Secondary)
                                .on_click(clone!([on_mat => cb, tok.name => name], move || {
                                    cb(&name)
                                }))
                                .build(),
                        )
                        .build()
                        .flex_fill(),
                    );
                }
                if has_selection && proj.materials.contains_key(&tok.name) {
                    btns.push(
                        Tooltip::new(format!(
                            "Apply the '{}' material preset to the selected widget",
                            tok.name
                        ))
                        .key("token-bind-material-tip")
                        .placement(OverlayAlignment::Top)
                        .delay_group("token-inspector")
                        .trigger(
                            button("Apply Material")
                                .variant(ButtonVariant::Primary)
                                .on_click(clone!([self => st, tok => t], move || {
                                    st.apply_selected_token_to_selection(&t, "material")
                                }))
                                .build(),
                        )
                        .build()
                        .flex_fill(),
                    );
                }
                if !btns.is_empty() {
                    rows.push(hstack(btns).gap(Space::Xs).build().fill_width());
                }
            }
        }

        // Propagation preview indicator
        let highlight_color = Color::hex(0xF59E0B);
        let badge_fg = best_ink(highlight_color);
        rows.push(
            hstack([
                View::new()
                    .style(
                        Style::new()
                            .padding_vh(Space::Px(1.0), Space::Px(5.0))
                            .corner_radius(Radius::Sm)
                            .background(highlight_color)
                            .flex_shrink(0.0),
                    )
                    .child(
                        label("LIVE")
                            .tier(TextTier::Footnote)
                            .weight(FontWeight::Bold)
                            .color(badge_fg)
                            .build(),
                    ),
                label("Consumers outlined on canvas")
                    .caption()
                    .tertiary()
                    .truncate()
                    .build()
                    .flex_fill(),
            ])
            .gap(Space::Xs)
            .build()
            .fill_width(),
        );

        vstack(rows)
            .gap(Space::Xs)
            .padding(Space::Sm)
            .build()
            .key("token-inspector-inline-editor")
            .with_style(move |s| {
                s.width_percent(100.0)
                    .flex_shrink(0.0)
                    .background(tc.surface_elevated)
            })
    }
}

// =============================================================================
// Headless Layout Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};
    use lumina::ViewTree;

    #[test]
    fn token_inspector_layout_preserves_scroller_under_worst_case_drawers() {
        let mut proj = Project::new("Tokens Layout");
        let mut card = WidgetNode::new(Widget::Panel { glass: None });
        card.style.background = Some(ColorValue::token("surface"));
        card.style.tokens.corner_radius = Some("md".into());
        card.style.border_width = Some(crate::description::Edges::Uniform(2.0));
        let card_id = card.id.0.clone();
        proj.screens[0].root.children.push(card);

        let proj_sig = Signal::new(proj.clone());
        let active_screen = Signal::new(0usize);
        let selection = Signal::new(HashSet::from([card_id]));
        let pole = Signal::new(ThemePole::Light);
        let theme_idx = Signal::new(Some(0usize));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let store = ReactiveTokenStore::new(&proj, ThemePole::Light);

        let inspector = TokenInspectorState::new(
            proj_sig,
            active_screen,
            selection,
            pole,
            theme_idx,
            undo,
            toasts,
            store,
        )
        .with_open_theme(|| {});

        // Stress test: Batch drawer open + inline color editor active simultaneously.
        inspector.show_batch.set(true);
        inspector.select_token(Some(TokenRef::new(TokenCategory::Colors, "surface")));

        let view = inspector.build();
        let mut tree = ViewTree::new(view).expect("token inspector view tree");
        tree.compute_layout(260.0, 560.0).expect("layout");

        let bounds = |key: &str| {
            let id = tree
                .find_view_by_key(key)
                .unwrap_or_else(|| panic!("missing key {key}"));
            tree.get_bounds(id).expect("bounds")
        };

        let root_b = bounds("token-inspector-root");
        let batch_b = bounds("token-inspector-batch-drawer");
        let editor_b = bounds("token-inspector-inline-editor");
        let tree_b = bounds("token-inspector-tree");

        // Header action buttons (+ Token, Batch, Theme) must sit side-by-side inside the sidebar.
        let add_btn_b = bounds("token-inspector-add-toggle-tip");
        let batch_btn_b = bounds("token-inspector-batch-toggle-tip");
        let theme_btn_b = bounds("token-inspector-open-theme-tip");
        assert!(
            add_btn_b.x + add_btn_b.width <= batch_btn_b.x + 1.0,
            "Token ({add_btn_b:?}) must sit left of Batch ({batch_btn_b:?})"
        );
        assert!(
            batch_btn_b.x + batch_btn_b.width <= theme_btn_b.x + 1.0,
            "Batch ({batch_btn_b:?}) must sit left of Theme ({theme_btn_b:?})"
        );
        assert!(
            theme_btn_b.x + theme_btn_b.width <= root_b.x + root_b.width + 1.0,
            "Theme ({theme_btn_b:?}) must stay within sidebar width ({root_b:?})"
        );

        // Batch stepper buttons (-1px, +1px) must sit side-by-side inside the drawer.
        let b_minus = bounds("batch-borders-minus-tip");
        let b_plus = bounds("batch-borders-plus-tip");
        assert!(
            b_minus.x + b_minus.width <= b_plus.x + 1.0
                && b_plus.x + b_plus.width <= root_b.x + root_b.width + 1.0,
            "Batch border stepper buttons must sit side-by-side within sidebar: {b_minus:?}, {b_plus:?}"
        );

        // Inline color quick-bind buttons (Set Fill, Set Text, Set Border) must sit side-by-side.
        let fill_b = bounds("token-bind-color-background-tip");
        let text_b = bounds("token-bind-color-text-tip");
        let border_b = bounds("token-bind-color-border-tip");
        assert!(
            fill_b.x + fill_b.width <= text_b.x + 1.0
                && text_b.x + text_b.width <= border_b.x + 1.0
                && border_b.x + border_b.width <= root_b.x + root_b.width + 1.0,
            "Inline color bind buttons must fit side-by-side: {fill_b:?}, {text_b:?}, {border_b:?}"
        );

        assert!(batch_b.height > 80.0, "batch drawer should expand");
        assert!(editor_b.height > 60.0, "inline editor should render");
        assert!(
            tree_b.y >= batch_b.y + batch_b.height - 1.0,
            "tree viewport must not overlap batch drawer"
        );
        assert!(
            editor_b.y + editor_b.height <= root_b.y + root_b.height + 1.0,
            "inline editor must stay within panel bounds"
        );
        // Primary scrollable tree viewport retains usable height even with both drawers open.
        let scroller_h = editor_b.y - (batch_b.y + batch_b.height);
        assert!(
            scroller_h >= 120.0,
            "primary token tree viewport should keep >=120px height, got {scroller_h}"
        );
    }

    #[test]
    fn typography_inline_editor_lays_out_size_line_height_and_tracking() {
        let proj = Project::new("TypeEditor");
        let proj_sig = Signal::new(proj.clone());
        let active_screen = Signal::new(0usize);
        let selection = Signal::new(HashSet::new());
        let pole = Signal::new(ThemePole::Light);
        let theme_idx = Signal::new(Some(0usize));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let store = ReactiveTokenStore::new(&proj, ThemePole::Light);

        let inspector = TokenInspectorState::new(
            proj_sig,
            active_screen,
            selection,
            pole,
            theme_idx,
            undo,
            toasts,
            store,
        );
        inspector.select_token(Some(TokenRef::new(TokenCategory::Typography, "title-text")));

        let view = inspector.build();
        let mut tree = ViewTree::new(view).expect("token inspector view tree");
        tree.compute_layout(260.0, 640.0).expect("layout");

        let bounds = |key: &str| {
            let id = tree
                .find_view_by_key(key)
                .unwrap_or_else(|| panic!("missing key {key}"));
            tree.get_bounds(id).expect("bounds")
        };
        let root_b = bounds("token-inspector-root");
        let editor_b = bounds("token-inspector-inline-editor");
        let size_b = bounds("token-inline-type-input");
        let lh_b = bounds("token-inline-type-lh");
        let track_b = bounds("token-inline-type-tracking");

        assert!(
            editor_b.height >= 120.0,
            "typography inline editor with size, line height, and letter spacing should expand, got {editor_b:?}"
        );
        assert!(
            size_b.height >= 20.0 && lh_b.height >= 20.0 && track_b.height >= 20.0,
            "all three typography inputs must have usable height: {size_b:?}, {lh_b:?}, {track_b:?}"
        );
        assert!(
            size_b.y + size_b.height <= lh_b.y + 1.0 && lh_b.y + lh_b.height <= track_b.y + 1.0,
            "size, line height, and letter spacing inputs must stack without overlap"
        );
        assert!(
            editor_b.y + editor_b.height <= root_b.y + root_b.height + 1.0,
            "typography inline editor must stay within panel bounds"
        );
    }
}
