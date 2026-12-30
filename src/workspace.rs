//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

#[cfg(not(target_arch = "wasm32"))]
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

#[cfg(not(target_arch = "wasm32"))]
use lumina::FileDialog;
use lumina::{Signal, Style, View, clone};
use lumina_ui::ScrollController;
use lumina_ui::component;
use lumina_ui::overlay::ToastLayerExt;
use lumina_ui::widgets::{self, TextFieldState, ToastHost, split_view};

use crate::canvas::CanvasState;
use crate::description::{
    AppTheme, ComponentDef, ComponentId, NavMode, NavTransitionKind, Project, Screen,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::description::{Widget, WidgetNode};
use crate::edit;
use crate::flow_view::{FlowActions, FlowViewState};
use crate::inspector::InspectorState;
use crate::keyboard_directory::KeyboardDirectoryState;
use crate::materials_view::{MaterialsViewState, WorkspaceMode};
use crate::palette::PaletteState;
use crate::preferences_dialog::PreferencesState;
use crate::preview::PreviewState;
#[cfg(not(target_arch = "wasm32"))]
use crate::project_file::FILE_EXTENSION;
use crate::project_file::ProjectFile;
use crate::theme_view::ThemeViewState;
use crate::tree_panel::TreePanelState;
use crate::undo::UndoStack;
use crate::view_guide::ViewGuideState;

mod chrome;
mod io;
mod panels;
mod sample;
#[cfg(test)]
mod tests;

pub use sample::sample_project;

// =============================================================================
// Screen naming helpers
// =============================================================================

/// Finds the lowest-numbered name of the form `"{base}"`, `"{base} 2"`,
/// `"{base} 3"`, ... that isn't already taken by an existing screen. Used
/// by Add Screen / Duplicate Screen to keep names unique without making
/// the user type one by hand.
fn unique_screen_name(project: &Project, base: &str) -> String {
    let taken: std::collections::HashSet<&str> =
        project.screens.iter().map(|s| s.name.as_str()).collect();
    if !taken.contains(base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base} {n}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

// =============================================================================
// Filename Sanitization
// =============================================================================

/// Replaces characters that are invalid or awkward in filenames on common
/// filesystems with `_`. Conservative — strips anything outside the safe
/// ASCII set rather than trying to enumerate every disallowed character.
#[cfg(not(target_arch = "wasm32"))]
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed
    }
}

// =============================================================================
// Workspace
// =============================================================================

/// Active tab in the top pane of the left sidebar (`Screens` | `Components`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftTopTab {
    Screens,
    Components,
}

/// Active tab in the lower half of the left sidebar (below Screens & Layers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftBottomTab {
    Widgets,
    Icons,
    Assets,
    Tokens,
}

/// Workspace state — owns the canvas, palette, inspector, and project.
#[derive(Clone)]
pub struct Workspace {
    /// The project being edited.
    pub project: Signal<Project>,

    /// Index of the active screen.
    pub active_screen: Signal<usize>,

    /// When `Some`, the Design workspace is editing this reusable component's master tree.
    pub active_component: Signal<Option<ComponentId>>,

    /// Active tab in the top-left pane (`Screens` | `Components`).
    pub left_top_tab: Signal<LeftTopTab>,

    /// Canvas state (pan, zoom, selection).
    pub canvas: CanvasState,

    /// Palette sidebar state.
    pub palette: PaletteState,

    /// Searchable Icon Browser panel state (§2.2).
    pub icon_browser: crate::icon_browser::IconBrowserState,

    /// Project Asset Sidebar & Re-link modal state (§2.3).
    pub asset_sidebar: crate::asset_sidebar::AssetSidebarState,

    /// Design Token Inspector & Batch Editor sidebar state (§3.1 & §3.3).
    pub token_inspector: crate::token_inspector::TokenInspectorState,

    /// Active tab in the left sidebar's bottom pane (`Widgets` | `Icons` | `Assets` | `Tokens`).
    pub left_bottom_tab: Signal<LeftBottomTab>,

    /// Inspector sidebar state.
    pub inspector: InspectorState,

    /// Layers tree panel state.
    pub tree_panel: TreePanelState,

    /// Top-level workspace mode (Screens, Flow, Theme, Materials, or Distribute).
    pub mode: Signal<WorkspaceMode>,

    /// Dedicated visual Screen Flow workspace view state.
    pub flow_view: FlowViewState,

    /// Artboard-framed interactive Live Preview state.
    pub preview: PreviewState,

    /// Dedicated Theme Editor workspace view state.
    pub theme_view: ThemeViewState,

    /// Dedicated Materials workspace view state.
    pub materials_view: MaterialsViewState,

    /// Live Connect runtime inspector state (§5, desktop-only).
    #[cfg(not(target_arch = "wasm32"))]
    pub live_connect: crate::live_connect::LiveConnectState,

    /// Desktop OS window manager captured in `on_setup` (`None` on `wasm32` / headless).
    #[cfg(not(target_arch = "wasm32"))]
    window_manager: Rc<RefCell<Option<lumina_ui::WindowManager>>>,

    /// Handle of the detached Live Preview OS window, if currently popped out.
    #[cfg(not(target_arch = "wasm32"))]
    pub preview_window: Signal<Option<lumina_ui::WindowId>>,

    /// Handle of the detached Live Connect OS window, if currently popped out.
    #[cfg(not(target_arch = "wasm32"))]
    pub live_connect_window: Signal<Option<lumina_ui::WindowId>>,

    /// Distinguishes an intentional "Dock Back" close from the user closing the
    /// detached Live Preview OS window directly.
    #[cfg(not(target_arch = "wasm32"))]
    preview_docking_back: Rc<Cell<bool>>,

    /// Workspace-owned `cargo-ship` build runner (survives view switches).
    #[cfg(not(target_arch = "wasm32"))]
    pub build_runner: crate::ship::BuildRunner,

    /// Dedicated Build & Distribute workspace view state.
    pub distribute_view: crate::ship::DistributeViewState,

    /// Collapsible Design Lint panel state (§1.8).
    pub lint_panel: crate::lint_panel::LintPanelState,

    /// Split ratio for palette (left) vs content (right).
    outer_ratio: Signal<f32>,

    /// Split ratio for canvas (left) vs inspector (right).
    inner_ratio: Signal<f32>,

    /// Height (px) of the Screens list pane at the top of the left sidebar.
    pub left_screens_height: Signal<f32>,

    /// Split ratio between Layers (top) and Widgets/Icons/Assets/Tokens (bottom)
    /// inside the lower portion of the left sidebar.
    pub left_layers_ratio: Signal<f32>,

    /// App theme dropdown state in the status bar.
    app_theme: widgets::SelectState,

    /// Set once the user has confirmed quitting (unsaved changes / active build)
    /// so the follow-up `request_close()` passes `on_close` without re-prompting.
    #[cfg(not(target_arch = "wasm32"))]
    quit_confirmed: Rc<Cell<bool>>,

    /// Prevents stacking duplicate quit confirmation dialogs if close is
    /// triggered again while a confirmation sheet is already open.
    #[cfg(not(target_arch = "wasm32"))]
    quit_prompt_open: Rc<Cell<bool>>,

    /// On-disk path of the most recently imported custom app theme file, if any,
    /// so saving edits to that file hot-reloads the canvas automatically.
    #[cfg(not(target_arch = "wasm32"))]
    app_theme_file: Rc<RefCell<Option<std::path::PathBuf>>>,

    /// Preferences dialog state.
    pub prefs: PreferencesState,

    /// Keyboard shortcut directory modal state.
    pub keyboard_directory: KeyboardDirectoryState,

    /// Collapsible per-view explanatory guide state (backed by shared settings).
    pub view_guide: ViewGuideState,

    /// Whether the toolbar Accessibility & Color Vision simulation popover is open.
    pub a11y_sim_popover_open: Signal<bool>,

    /// Export to Rust modal state.
    pub export_dialog: crate::export_dialog::ExportDialogState,
    /// Export Vector PDF Deck modal state.
    pub pdf_export_dialog: crate::pdf_export_dialog::PdfExportDialogState,
    pub a11y_report_dialog: crate::a11y_report_dialog::A11yReportDialogState,
    pub i18n_dialog: crate::i18n_dialog::I18nDialogState,

    /// Undo/redo history stack (not reactive — internal bookkeeping).
    pub undo: Rc<RefCell<UndoStack>>,

    /// The window's toasts. A refused edit says why here.
    toasts: ToastHost,

    /// On-disk identity (path) and dirty-tracking baseline for the project.
    ///
    /// Lives in a `RefCell` because it's mutated from menu/shortcut callbacks
    /// without going through the project signal — the file state changes when
    /// the user saves or opens, which doesn't (and shouldn't) modify the
    /// project tree itself.
    pub file: Rc<RefCell<ProjectFile>>,

    /// Monotonic counter bumped on save/open/new so the workspace rebuild
    /// reacts to file-state changes the same way it reacts to project changes.
    /// Without this, the dirty indicator would only refresh when the project
    /// tree changes — saving a clean baseline would not trigger a redraw.
    pub file_revision: Signal<u64>,

    /// User settings — held as a shared mutable cell because both the
    /// preferences dialog and the workspace's file operations (recent
    /// projects bookkeeping) need to read and write the same on-disk file.
    pub settings: Rc<RefCell<crate::preferences::Settings>>,

    /// Revision signal shared with [`PreferencesState`], bumped when settings
    /// or recent projects change so reactive views (Welcome, Open Recent) update.
    pub settings_revision: Signal<u64>,

    /// Welcome screen state. Initial visibility honors the user's
    /// `show_welcome_on_startup` preference.
    pub welcome: crate::welcome::WelcomeState,

    /// Version history dialog state. Browsing snapshots stored alongside
    /// the project file.
    #[cfg(not(target_arch = "wasm32"))]
    pub version_history: crate::version_history_dialog::VersionHistoryState,

    /// Background autosave & crash recovery controller (desktop filesystem
    /// or web `localStorage`).
    pub autosave: Rc<RefCell<crate::autosave::AutosaveController>>,

    /// Unix timestamp of the latest autosave draft written for the active
    /// dirty project (`None` when clean or not yet autosaved).
    pub autosave_saved_at: Signal<Option<u64>>,

    /// Crash recovery modal state. Shown on launch when interrupted-session
    /// drafts are discovered, or re-opened via File > Recover Unsaved Work….
    pub recovery_dialog: crate::recovery_dialog::RecoveryDialogState,

    /// Count of currently recoverable crashed-session drafts (drives the
    /// reactive File > Recover Unsaved Work… menu entry).
    pub recoverable_count: Signal<usize>,

    /// Scroll state for the screen list.
    pub screen_list_scroll: ScrollController,

    // ── Screen list context menu + rename state ────────────────────────────
    /// Whether the screen list context menu is visible.
    screen_ctx_visible: Signal<bool>,
    /// Window-space position for the context menu anchor.
    screen_ctx_position: Signal<(f32, f32)>,
    /// Index of the screen the context menu was opened for.
    screen_ctx_target: Signal<Option<usize>>,
    /// Index of the screen currently being inline-renamed (None = idle).
    pub screen_rename_target: Signal<Option<usize>>,
    /// Editable buffer backing the screen rename input.
    screen_rename_buffer: TextFieldState,

    // ── Components list context menu + rename state ────────────────────────
    component_ctx_visible: Signal<bool>,
    component_ctx_position: Signal<(f32, f32)>,
    component_ctx_target: Signal<Option<ComponentId>>,
    pub component_rename_target: Signal<Option<ComponentId>>,
    component_rename_buffer: TextFieldState,

    // ── Project search (Cmd+F) ─────────────────────────────────────────────
    /// Whether the search palette is visible.
    pub search_visible: Signal<bool>,
    /// Editable buffer for the search query. Changes trigger a rebuild and
    /// refilter of the results list.
    pub search_query: TextFieldState,
    /// Highlighted result index for keyboard (Up/Down/Enter) navigation.
    search_selected_idx: Signal<usize>,
    /// Scroll state for the search results list.
    search_results_scroll: ScrollController,

    // ── Unified Command Palette (Cmd+K) ────────────────────────────────────
    /// Whether the unified Command Palette overlay is visible.
    pub command_palette_visible: Signal<bool>,
    /// Persistent state for the unified Command Palette (query, highlight, recents).
    pub command_palette_state: widgets::CommandPaletteState,

    /// Shared asset cache and icon registry (Lucide, Material, user SVG folders).
    pub assets: Rc<RefCell<crate::assets::AssetStore>>,

    /// Bumped whenever images are imported/re-linked or icon folders change.
    pub assets_revision: Signal<u64>,

    /// Shared custom widget manifest registry loaded from `<project_dir>/widgets/*.json` (§1.12).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,

    /// Bumped whenever custom widget manifests are added, edited, or removed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub custom_widgets_revision: Signal<u64>,
}

impl Workspace {
    /// Creates a new workspace with the given project and user settings.
    pub fn new(
        project: Project,
        prefs: PreferencesState,
        keyboard_directory: KeyboardDirectoryState,
        settings: crate::preferences::Settings,
    ) -> Self {
        Self::new_with_recovery_store(
            project,
            prefs,
            keyboard_directory,
            settings,
            crate::autosave::RecoveryStore::default_location(),
        )
    }

    pub(crate) fn new_with_recovery_store(
        project: Project,
        prefs: PreferencesState,
        keyboard_directory: KeyboardDirectoryState,
        _settings: crate::preferences::Settings,
        recovery_store: crate::autosave::RecoveryStore,
    ) -> Self {
        let file = Rc::new(RefCell::new(ProjectFile::untitled(&project)));
        // Share the exact Settings cell and revision counter with PreferencesState
        // so recent-project bookkeeping and preferences saves never clobber each other.
        let settings = prefs.shared_settings();
        let settings_revision = prefs.settings_revision();
        let actions = keyboard_directory.actions.clone();
        let view_guide = ViewGuideState::new(settings.clone(), settings_revision.clone())
            .with_actions(actions.clone());
        let show_welcome = settings.borrow().project.show_welcome_on_startup;
        let retention_days = settings
            .borrow()
            .project
            .effective_recovery_retention_days();

        let autosave_ctrl = crate::autosave::AutosaveController::new(recovery_store);
        autosave_ctrl.prune_expired_drafts(retention_days);
        let recoverable = autosave_ctrl.store().list_recoverable();
        let recoverable_count = Signal::new(recoverable.len());
        let recovery_dialog = crate::recovery_dialog::RecoveryDialogState::new();
        let welcome = if !recoverable.is_empty() {
            // Surface crash recovery before Welcome so two startup modals never stack.
            recovery_dialog.open_with(recoverable, show_welcome);
            crate::welcome::WelcomeState::with_visible(false)
        } else {
            crate::welcome::WelcomeState::with_visible(show_welcome)
        };
        let autosave = Rc::new(RefCell::new(autosave_ctrl));
        let autosave_saved_at = Signal::new(None);

        let project = Signal::new(project);
        let active_screen = Signal::new(0);
        let active_component: Signal<Option<ComponentId>> = Signal::new(None);
        let left_top_tab = Signal::new(LeftTopTab::Screens);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let assets = Rc::new(RefCell::new(crate::assets::AssetStore::new()));
        let assets_revision = Signal::new(0u64);
        let custom_widgets = Rc::new(RefCell::new(
            crate::custom_widgets::CustomWidgetRegistry::new(),
        ));
        let custom_widgets_revision = Signal::new(0u64);
        let canvas = CanvasState::new(
            project.clone(),
            active_screen.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_active_component(active_component.clone())
        .with_live_appearance(prefs.live())
        .with_assets(assets.clone(), assets_revision.clone(), file.clone())
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
        .with_actions(actions.clone());
        let palette = PaletteState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_active_component(active_component.clone())
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone());
        let mode = Signal::new(WorkspaceMode::Screens);
        let flow_view = FlowViewState::new(project.clone(), active_screen.clone(), undo.clone());
        let preview = PreviewState::new(project.clone())
            .with_assets(assets.clone(), assets_revision.clone(), file.clone())
            .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
            .with_actions(actions.clone())
            .with_fallback_toasts(prefs.live().preview_fallback_toasts.clone());
        let materials_view = MaterialsViewState::new(
            project.clone(),
            active_screen.clone(),
            mode.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_actions(actions.clone());
        #[cfg(not(target_arch = "wasm32"))]
        let build_runner = crate::ship::BuildRunner::new();
        #[cfg(not(target_arch = "wasm32"))]
        let distribute_view = crate::ship::DistributeViewState::new(
            project.clone(),
            undo.clone(),
            toasts.clone(),
            build_runner.clone(),
            assets.clone(),
            assets_revision.clone(),
        )
        .with_bundle_prefix(clone!([settings], move || {
            settings
                .borrow()
                .project
                .effective_bundle_id_prefix()
                .to_string()
        }))
        .with_signing_defaults(clone!([settings], move || {
            let p = &settings.borrow().project;
            crate::ship::view::DistributeSigningDefaults {
                author: p.default_author.clone(),
                macos_signing_identity: p.default_macos_signing_identity.clone(),
                macos_apple_id: p.default_macos_apple_id.clone(),
                macos_team_id: p.default_macos_team_id.clone(),
                macos_api_key_id: p.default_macos_api_key_id.clone(),
                macos_api_issuer: p.default_macos_api_issuer.clone(),
                windows_timestamp_url: p.default_windows_timestamp_url.clone(),
            }
        }));
        #[cfg(target_arch = "wasm32")]
        let distribute_view =
            crate::ship::DistributeViewState::new(project.clone(), undo.clone(), toasts.clone());
        let left_bottom_tab = Signal::new(LeftBottomTab::Widgets);
        let icon_browser = crate::icon_browser::IconBrowserState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
            assets.clone(),
            assets_revision.clone(),
            file.clone(),
        );
        let asset_sidebar = crate::asset_sidebar::AssetSidebarState::new(
            project.clone(),
            undo.clone(),
            toasts.clone(),
            assets.clone(),
            assets_revision.clone(),
            file.clone(),
        )
        .with_reveal_node(clone!(
            [active_screen, canvas.selection => selection, mode],
            move |screen_idx, node_id| {
                active_screen.set(screen_idx);
                selection.update(|s| {
                    s.clear();
                    s.insert(node_id);
                });
                if mode.get_untracked() != WorkspaceMode::Screens {
                    mode.set(WorkspaceMode::Screens);
                }
            }
        ));
        #[cfg(not(target_arch = "wasm32"))]
        let asset_sidebar = asset_sidebar.with_import_images(clone!(
            [
                project,
                active_screen,
                canvas.selection => selection,
                undo,
                toasts,
                file,
                assets_revision,
            ],
            move |paths| {
                import_images_into_screen(
                    &project,
                    &active_screen,
                    &selection,
                    &undo,
                    &toasts,
                    &file,
                    &assets_revision,
                    paths,
                );
            }
        ));
        let i18n_dialog = crate::i18n_dialog::I18nDialogState::new();
        let inspector = InspectorState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_actions(actions.clone())
        .with_open_i18n_editor(
            clone!([i18n_dialog => dlg, project => proj_sig], move |loc| {
                let proj = proj_sig.get_untracked();
                dlg.open_for(&proj, loc.as_deref());
            }),
        )
        .with_component_editing(
            active_component.clone(),
            clone!([canvas, left_top_tab], move |cid| {
                left_top_tab.set(LeftTopTab::Components);
                canvas.edit_component(cid);
            }),
            clone!([canvas], move || canvas.exit_component_edit()),
            clone!([canvas], move |nid| canvas.detach_instance(&nid)),
        )
        .with_error_preview(canvas.error_preview_nodes.clone())
        .with_active_states(canvas.active_states.clone())
        .with_assets(assets.clone(), assets_revision.clone(), file.clone())
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
        .with_open_icon_browser(clone!([left_bottom_tab, mode], move || {
            if mode.get_untracked() != WorkspaceMode::Screens {
                mode.set(WorkspaceMode::Screens);
            }
            left_bottom_tab.set(LeftBottomTab::Icons);
        }))
        .with_edit_material(clone!(
            [materials_view => mv],
            move |mat_ref, screen_idx, node_id| {
                mv.open_for_ref(mat_ref, screen_idx, node_id);
            }
        ))
        .with_active_artboard(canvas.active_artboard.clone())
        .with_fit_canvas(clone!([canvas], move || canvas.zoom_to_fit()))
        .with_fit_content(clone!([canvas], move || {
            canvas.fit_active_artboard_to_content()
        }));
        let tree_panel = TreePanelState::new(canvas.clone())
            .with_on_inspect_responsive(clone!([inspector], move |class| inspector
                .inspect_responsive_class(class)));
        let app_theme = widgets::SelectState::new(Some(project.get_untracked().app_theme.index()));
        let app_theme_idx = app_theme.selected_signal();
        let theme_view = ThemeViewState::new(
            project.clone(),
            active_screen.clone(),
            app_theme_idx.clone(),
            undo.clone(),
            toasts.clone(),
            prefs.live().clone(),
            prefs.shared_settings(),
            prefs.settings_revision(),
        )
        .with_edit_material(clone!([materials_view => mv], move |mat_name| {
            mv.open_for_ref(
                &crate::description::MaterialRef::Named(mat_name.to_string()),
                0,
                "",
            );
        }));
        let token_store = crate::tokens::ReactiveTokenStore::new(
            &project.get_untracked(),
            theme_view.active_pole.get_untracked(),
        );
        let token_inspector = crate::token_inspector::TokenInspectorState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            theme_view.active_pole.clone(),
            app_theme_idx.clone(),
            undo.clone(),
            toasts.clone(),
            token_store.clone(),
        )
        .with_actions(actions)
        .with_reveal_node(clone!(
            [active_screen, canvas.selection => selection, canvas => canvas_zoom, mode],
            move |screen_idx, node_id| {
                active_screen.set(screen_idx);
                selection.update(|s| {
                    s.clear();
                    s.insert(node_id);
                });
                if mode.get_untracked() != WorkspaceMode::Screens {
                    mode.set(WorkspaceMode::Screens);
                }
                canvas_zoom.zoom_to_selection();
            }
        ))
        .with_open_theme(clone!([mode], move || mode.set(WorkspaceMode::Theme)))
        .with_open_material(clone!([materials_view => mv], move |mat_name| {
            mv.open_for_ref(
                &crate::description::MaterialRef::Named(mat_name.to_string()),
                0,
                "",
            );
        }));
        let canvas = canvas
            .with_preview_pole(theme_view.active_pole.clone())
            .with_highlighted_token(token_store.highlighted_token.clone());
        let inspector = inspector.with_preview_pole(theme_view.active_pole.clone());
        let preview = preview.with_preview_pole(theme_view.active_pole.clone());
        let lint_panel = crate::lint_panel::LintPanelState::new(
            project.clone(),
            active_screen.clone(),
            undo.clone(),
            toasts.clone(),
            canvas.last_design_bounds.clone(),
            canvas.layout_bounds_revision.clone(),
        )
        .with_badges_toggle(
            canvas.lint_badges_visible.clone(),
            keyboard_directory.actions.clone(),
            clone!(
                [
                    canvas.lint_badges_visible => badges_sig,
                    prefs.shared_settings() => shared_settings,
                    prefs.settings_revision() => settings_rev,
                ],
                move || {
                    let next = !badges_sig.get_untracked();
                    badges_sig.set(next);
                    {
                        let mut settings = shared_settings.borrow_mut();
                        settings.editor.lint_badges_visible = next;
                        if let Err(e) = settings.save() {
                            eprintln!("Failed to save preferences: {e}");
                        }
                    }
                    settings_rev.update(|r| *r = r.wrapping_add(1));
                }
            ),
        )
        .with_on_reveal(clone!(
            [project, active_screen, canvas, mode, theme_view, i18n_dialog => i18n_dlg],
            move |target| match target {
                crate::design_lint::LintTarget::Node {
                    screen_idx,
                    node_id,
                    state_name,
                    ..
                } => {
                    active_screen.set(*screen_idx);
                    if let Some(state) = state_name {
                        let proj = project.get_untracked();
                        if let Some(owner_id) = proj
                            .screens
                            .get(*screen_idx)
                            .and_then(|s| s.root.find_state_root_owner(node_id))
                            .map(|owner| owner.0.id.0.clone())
                        {
                            canvas.active_states.update(|m| {
                                m.insert(owner_id, state.clone());
                            });
                        }
                    }
                    canvas.selection.update(|s| {
                        s.clear();
                        s.insert(node_id.clone());
                    });
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                    canvas.zoom_to_selection();
                }
                crate::design_lint::LintTarget::Screen { screen_idx, .. } => {
                    active_screen.set(*screen_idx);
                    canvas.selection.update(|s| s.clear());
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                }
                crate::design_lint::LintTarget::Theme { pole, layer, .. } => {
                    theme_view.open_contrast_audit_for(*pole, *layer);
                    mode.set(WorkspaceMode::Theme);
                }
                crate::design_lint::LintTarget::Event { .. } => {
                    canvas.selection.update(|s| s.clear());
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                }
                crate::design_lint::LintTarget::Locale { locale } => {
                    let proj = project.get_untracked();
                    i18n_dlg.open_for(&proj, Some(locale));
                }
            }
        ));
        let a11y_report_dialog = crate::a11y_report_dialog::A11yReportDialogState::new();
        let open_audit_report = clone!(
            [a11y_report_dialog => dlg, settings => audit_settings],
            move || {
                dlg.wcag_level
                    .set(audit_settings.borrow().editor.default_wcag_level);
                dlg.open();
            }
        );
        let lint_panel = lint_panel
            .with_on_open_audit_report(open_audit_report.clone())
            .with_a11y_simulation(canvas.a11y_simulation.clone());
        let canvas = canvas
            .with_on_lint_badge_click(clone!([lint_panel => lp], move |node_id| {
                lp.open_for_node(node_id)
            }))
            .with_on_open_audit_report(open_audit_report);
        let saved_layout = settings.borrow().layout.clamped();
        lint_panel
            .drawer_height
            .set(saved_layout.lint_drawer_height);
        theme_view.left_width.set(saved_layout.theme_left_width);
        theme_view.right_width.set(saved_layout.theme_right_width);
        materials_view
            .outer_ratio
            .set(saved_layout.materials_outer_ratio);
        materials_view
            .inner_ratio
            .set(saved_layout.materials_inner_ratio);
        #[cfg(not(target_arch = "wasm32"))]
        let live_connect = {
            let lc = crate::live_connect::LiveConnectState::new().with_toasts(toasts.clone());
            lc.address_input
                .set(settings.borrow().project.effective_live_connect_address());
            lc.left_width.set(saved_layout.live_connect_left_width);
            lc.right_width.set(saved_layout.live_connect_right_width);
            lc
        };
        Self {
            project,
            active_screen,
            canvas,
            palette,
            icon_browser,
            asset_sidebar,
            token_inspector,
            left_bottom_tab,
            inspector,
            tree_panel,
            mode,
            flow_view,
            preview,
            theme_view,
            materials_view,
            #[cfg(not(target_arch = "wasm32"))]
            live_connect,
            #[cfg(not(target_arch = "wasm32"))]
            window_manager: Rc::new(RefCell::new(None)),
            #[cfg(not(target_arch = "wasm32"))]
            preview_window: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            live_connect_window: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            preview_docking_back: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            build_runner,
            distribute_view,
            lint_panel,
            outer_ratio: Signal::new(saved_layout.outer_ratio),
            inner_ratio: Signal::new(saved_layout.inner_ratio),
            left_screens_height: Signal::new(saved_layout.left_screens_height),
            left_layers_ratio: Signal::new(saved_layout.left_layers_ratio),
            app_theme,
            #[cfg(not(target_arch = "wasm32"))]
            quit_confirmed: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            quit_prompt_open: Rc::new(Cell::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            app_theme_file: Rc::new(RefCell::new(None)),
            prefs,
            keyboard_directory,
            view_guide,
            a11y_sim_popover_open: Signal::new(false),
            export_dialog: crate::export_dialog::ExportDialogState::new(),
            pdf_export_dialog: crate::pdf_export_dialog::PdfExportDialogState::new(),
            a11y_report_dialog,
            i18n_dialog,
            undo,
            toasts,
            file,
            file_revision: Signal::new(0),
            settings,
            settings_revision,
            welcome,
            #[cfg(not(target_arch = "wasm32"))]
            version_history: crate::version_history_dialog::VersionHistoryState::new(),
            autosave,
            autosave_saved_at,
            recovery_dialog,
            recoverable_count,
            screen_list_scroll: ScrollController::new(0.0, 0.0).key_prefix("screens"),
            screen_ctx_visible: Signal::new(false),
            screen_ctx_position: Signal::new((0.0, 0.0)),
            screen_ctx_target: Signal::new(None),
            screen_rename_target: Signal::new(None),
            screen_rename_buffer: TextFieldState::new(""),
            component_ctx_visible: Signal::new(false),
            component_ctx_position: Signal::new((0.0, 0.0)),
            component_ctx_target: Signal::new(None),
            component_rename_target: Signal::new(None),
            component_rename_buffer: TextFieldState::new(""),
            active_component,
            left_top_tab,
            search_visible: Signal::new(false),
            search_query: TextFieldState::new(""),
            search_selected_idx: Signal::new(0),
            search_results_scroll: ScrollController::new(0.0, 0.0).key_prefix("search-results"),
            command_palette_visible: Signal::new(false),
            command_palette_state: widgets::CommandPaletteState::new(),
            assets,
            assets_revision,
            custom_widgets,
            custom_widgets_revision,
        }
    }

    /// Rescans `<project_dir>/widgets/*.json` for custom widget manifests (§1.12),
    /// bumping `custom_widgets_revision` when anything changes on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_custom_widgets(&self) {
        let proj_dir = self
            .file
            .borrow()
            .path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf);
        let changed = self
            .custom_widgets
            .borrow_mut()
            .sync_project_dir(proj_dir.as_deref());
        if changed {
            self.custom_widgets_revision
                .update(|r| *r = r.wrapping_add(1));
            for (file, err) in self.custom_widgets.borrow().load_errors() {
                self.show_error_toast(&format!("Custom widget manifest \"{file}\": {err}"));
            }
        }
    }

    /// Bumps the shared asset revision signal so canvas, preview, inspector,
    /// and asset sidebars re-evaluate cached images and icon folders.
    pub fn bump_assets(&self) {
        self.assets_revision.update(|r| *r = r.wrapping_add(1));
    }

    /// Handles OS image files dropped onto the builder window (§2.1).
    ///
    /// Imports each file into the project (copying external files into
    /// `<project_dir>/assets/` when saved so paths remain project-relative)
    /// and inserts `Widget::Image` nodes into the active screen's selected
    /// container (or root) as a single undoable edit.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn handle_dropped_images(&self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.mode.get_untracked() == WorkspaceMode::Distribute {
            let proj_dir = self
                .file
                .borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            if let Some(first) = paths.first() {
                self.distribute_view
                    .set_app_icon_from_path(first, proj_dir.as_deref());
            }
            return;
        }
        if self.mode.get_untracked() != WorkspaceMode::Screens {
            self.switch_mode(WorkspaceMode::Screens);
        }
        import_images_into_screen(
            &self.project,
            &self.active_screen,
            &self.canvas.selection,
            &self.undo,
            &self.toasts,
            &self.file,
            &self.assets_revision,
            paths,
        );
    }

    /// Snapshots the current project and applies a mutation (undoable).
    ///
    /// Use this for mutations that originate outside the canvas (palette clicks,
    /// screen management, inspector edits) to ensure they're captured in the
    /// undo history.
    pub fn do_action(&self, f: impl FnOnce(&mut Project)) {
        let was_clean = !self.file.borrow().is_dirty(&self.project.get_untracked());
        if !edit::commit(&self.project, &self.undo, &self.toasts, f) {
            return;
        }
        // First edit after save: bump file_revision so the window title
        // picks up the dirty indicator without a full parent rebuild.
        if was_clean {
            self.file_revision.update(|r| *r += 1);
            self.bump_assets();
        }
    }

    /// Syncs the status-bar theme picker index to the active pole's theme.
    pub(super) fn sync_app_theme_picker(&self) {
        let proj = self.project.get_untracked();
        let dark_pole =
            self.theme_view.active_pole.get_untracked() == crate::theme_editor::ThemePole::Dark;
        let idx = proj.active_app_theme_for_pole(dark_pole).index();
        self.app_theme.sync(Some(idx));
    }

    /// Applies a selection from the status-bar theme dropdown.
    ///
    /// In [`AppearanceMode::Adaptive`], built-in dark themes are written to
    /// `dark_app_theme` (switching the active preview pole to Dark) and light
    /// themes to `app_theme` (switching to Light) so picking a dark theme never
    /// traps it in the Light slot behind the default dark companion.
    pub(super) fn select_status_bar_theme(&self, idx: usize, has_custom: bool) {
        let chosen = AppTheme::from_picker_index(idx, has_custom);
        let proj = self.project.get_untracked();
        if proj.is_adaptive() && chosen != AppTheme::Custom {
            let is_dark_choice = chosen.color_scheme() == lumina::ColorScheme::Dark;
            let target_pole = if is_dark_choice {
                crate::theme_editor::ThemePole::Dark
            } else {
                crate::theme_editor::ThemePole::Light
            };
            let prev_light = proj.app_theme.clone();
            let prev_dark = proj.effective_dark_app_theme();
            let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
                p.set_adaptive_builtin_theme(chosen.clone());
            });
            if committed {
                self.theme_view.active_pole.set(target_pole);
                self.sync_app_theme_picker();
                self.theme_view.refresh_chrome_preview();
                let updated = self.project.get_untracked();
                let new_light = updated.app_theme.clone();
                let new_dark = updated.effective_dark_app_theme();
                if new_light != prev_light && new_dark != prev_dark {
                    self.show_info_toast(&format!(
                        "Paired theme: {} / {}",
                        new_light.name(),
                        new_dark.name()
                    ));
                }
                self.record_project_template(&updated, self.active_screen.get_untracked());
            } else {
                self.sync_app_theme_picker();
            }
            return;
        }
        let committed = edit::commit(&self.project, &self.undo, &self.toasts, |p| {
            p.app_theme = chosen.clone();
        });
        if committed {
            self.sync_app_theme_picker();
            self.theme_view.refresh_chrome_preview();
            let updated = self.project.get_untracked();
            self.record_project_template(&updated, self.active_screen.get_untracked());
        } else {
            self.sync_app_theme_picker();
        }
    }

    /// Undoes the last action, restoring the previous project state.
    pub fn undo(&self) {
        let current = self.project.get_untracked();
        let old_dims = current
            .screens
            .get(self.active_screen.get_untracked())
            .map(|s| (s.width, s.height));
        let was_dirty = self.file.borrow().is_dirty(&current);
        // Borrow must be dropped before project.set() triggers a rebuild.
        let restored = self.undo.borrow_mut().undo(current);
        if let Some(restored) = restored {
            let now_dirty = self.file.borrow().is_dirty(&restored);
            self.project.set(restored);
            self.sync_app_theme_picker();
            self.validate_selection();
            let new_dims = self
                .project
                .get_untracked()
                .screens
                .get(self.active_screen.get_untracked())
                .map(|s| (s.width, s.height));
            if old_dims != new_dims {
                self.canvas.zoom_to_fit();
            }
            // Dirty-state changed (e.g. undid back to saved baseline, or
            // re-dirtied after a save): bump file_revision for the title bar.
            if was_dirty != now_dirty {
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
            }
        }
    }

    /// Redoes the last undone action.
    pub fn redo(&self) {
        let current = self.project.get_untracked();
        let old_dims = current
            .screens
            .get(self.active_screen.get_untracked())
            .map(|s| (s.width, s.height));
        let was_dirty = self.file.borrow().is_dirty(&current);
        let restored = self.undo.borrow_mut().redo(current);
        if let Some(restored) = restored {
            let now_dirty = self.file.borrow().is_dirty(&restored);
            self.project.set(restored);
            self.sync_app_theme_picker();
            self.validate_selection();
            let new_dims = self
                .project
                .get_untracked()
                .screens
                .get(self.active_screen.get_untracked())
                .map(|s| (s.width, s.height));
            if old_dims != new_dims {
                self.canvas.zoom_to_fit();
            }
            if was_dirty != now_dirty {
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
            }
        }
    }

    // ── Screen operations ──────────────────────────────────────────────────
    //
    // All screen ops go through `do_action` so they land in one undo history
    // alongside canvas edits. They keep `active_screen` in sync: when a
    // screen is deleted, inserted, or reordered, the active index is
    // adjusted so the same screen stays selected (or a reasonable neighbor
    // takes over if the active one was removed).

    /// Appends a new blank screen named "Screen N" (next unused N) and
    /// switches the active index to it.
    pub fn add_screen(&self) {
        self.add_screen_at(None);
    }

    /// Appends a new blank screen, optionally pinned to a specific Flow graph
    /// world position, sized to match the active screen's artboard, and
    /// switches the active index to it.
    pub fn add_screen_at(&self, flow_position: Option<[f32; 2]>) {
        let (next_idx, base_w, base_h) = {
            let proj = self.project.get_untracked();
            let active = self.active_screen.get_untracked();
            let (w, h) = proj
                .screens
                .get(active)
                .or_else(|| proj.start_screen())
                .map(|s| (s.width, s.height))
                .unwrap_or((480.0, 720.0));
            (proj.screens.len(), w, h)
        };
        self.do_action(move |proj| {
            let name = unique_screen_name(proj, "Screen");
            let mut screen = Screen::new(&name);
            screen.width = base_w;
            screen.height = base_h;
            screen.flow_position = flow_position;
            proj.screens.push(screen);
        });
        self.active_screen.set_unchecked(next_idx);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Appends a new overlay screen (defaulting to Modal unless another
    /// presentation is supplied), sized to match the active screen's artboard,
    /// and switches the active index to it (§1.14).
    pub fn add_overlay_screen(&self, presentation: crate::description::ScreenPresentation) {
        let (next_idx, base_w, base_h) = {
            let proj = self.project.get_untracked();
            let active = self.active_screen.get_untracked();
            let (w, h) = proj
                .screens
                .get(active)
                .or_else(|| proj.start_screen())
                .map(|s| (s.width, s.height))
                .unwrap_or((480.0, 720.0));
            (proj.screens.len(), w, h)
        };
        let prefix = match &presentation {
            crate::description::ScreenPresentation::Modal { .. } => "Modal",
            crate::description::ScreenPresentation::Sheet { .. } => "Sheet",
            crate::description::ScreenPresentation::Drawer { .. } => "Drawer",
            crate::description::ScreenPresentation::Fullscreen => "Overlay",
            crate::description::ScreenPresentation::Replace => "Overlay",
            crate::description::ScreenPresentation::Window { .. } => "Window",
        };
        self.do_action(move |proj| {
            let name = unique_screen_name(proj, prefix);
            let mut screen = Screen::new_overlay(&name, presentation);
            screen.width = base_w;
            screen.height = base_h;
            proj.screens.push(screen);
        });
        self.active_screen.set_unchecked(next_idx);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Adds a new designated shared layout shell screen (§1.1) containing a
    /// persistent header bar and a [`Widget::RouteOutlet`] content slot.
    pub fn add_shell_screen(&self) {
        let (next_idx, base_w, base_h) = {
            let proj = self.project.get_untracked();
            let active = self.active_screen.get_untracked();
            let (w, h) = proj
                .screens
                .get(active)
                .or_else(|| proj.screens.first())
                .map(|s| (s.width, s.height))
                .unwrap_or((480.0, 720.0));
            (proj.screens.len(), w, h)
        };
        self.do_action(move |proj| {
            for s in &mut proj.screens {
                s.is_shell = false;
            }
            let name = unique_screen_name(proj, "App Shell");
            let mut screen = Screen::new_shell(&name);
            screen.width = base_w;
            screen.height = base_h;
            proj.screens.push(screen);
        });
        self.active_screen.set_unchecked(next_idx);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Designates the screen at `idx` as the project's shared layout shell (§1.1).
    pub fn set_shell_screen(&self, idx: usize) {
        self.do_action(move |proj| {
            proj.set_shell_screen(idx);
        });
    }

    /// Converts the shell screen at `idx` back into a normal full-page screen (§1.1).
    pub fn unset_shell_screen(&self, idx: usize) {
        self.do_action(move |proj| {
            proj.unset_shell_screen(idx);
        });
    }

    /// Renames the screen at `idx`. Trims surrounding whitespace and no-ops
    /// on empty or unchanged names. Updates all navigation references.
    pub fn rename_screen(&self, idx: usize, new_name: &str) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let old_name = {
            let proj = self.project.get_untracked();
            proj.screens.get(idx).map(|s| s.name.clone())
        };
        let Some(old_name) = old_name else { return };
        if old_name == trimmed {
            return;
        }
        // Prevent collision: if another screen already owns this name, skip
        // silently — the inline rename UI should have shown a warning first
        // rather than land here, but the invariant is worth enforcing.
        let already_taken = {
            let proj = self.project.get_untracked();
            proj.screens
                .iter()
                .enumerate()
                .any(|(i, s)| i != idx && s.name == trimmed)
        };
        if already_taken {
            return;
        }
        let new_name = trimmed.to_string();
        self.do_action(move |proj| {
            proj.rename_screen(&old_name, &new_name);
        });
    }

    /// Duplicates the screen at `idx`, inserting the copy right after it
    /// with a disambiguated name ("Name Copy", or "Name Copy 2" if taken).
    /// The duplicate becomes the active screen.
    pub fn duplicate_screen(&self, idx: usize) {
        let (name, screen) = {
            let proj = self.project.get_untracked();
            let Some(screen) = proj.screens.get(idx) else {
                return;
            };
            (screen.name.clone(), screen.clone())
        };
        let copy_name = unique_screen_name(&self.project.get_untracked(), &format!("{name} Copy"));
        self.do_action(move |proj| {
            let mut copy = screen.clone();
            copy.name = copy_name;
            // A duplicated screen is never the start or shell screen — the
            // original keeps that role to avoid duplicate roles in the project.
            copy.is_start = false;
            copy.is_shell = false;
            // Refresh node IDs inside the cloned tree so selection/undo
            // don't collide with the source screen.
            copy.root = copy.root.deep_clone();
            // Offset any pinned Flow graph position so the copy doesn't sit
            // directly on top of the source card.
            if let Some([x, y]) = copy.flow_position {
                copy.flow_position = Some([x + 28.0, y + 28.0]);
            }
            let insert_at = (idx + 1).min(proj.screens.len());
            proj.screens.insert(insert_at, copy);
        });
        self.active_screen.set_unchecked(idx + 1);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Deletes the screen at `idx`. Refuses to delete the last remaining
    /// screen so the project always has at least one. If the deleted screen
    /// was the active one, the neighbor to its left takes over (or right,
    /// if it was at index 0).
    pub fn delete_screen(&self, idx: usize) {
        let proj_snap = self.project.get_untracked();
        if proj_snap.screens.len() <= 1 {
            return;
        }
        let Some(screen) = proj_snap.screens.get(idx) else {
            return;
        };
        let deleted_name = screen.name.clone();
        let was_start = screen.is_start;
        self.do_action(move |proj| {
            if idx >= proj.screens.len() {
                return;
            }
            proj.screens.remove(idx);
            // If the removed screen was the start screen, promote the first
            // remaining non-shell screen so the project still has a designated entry.
            if was_start && !proj.screens.is_empty() {
                let target = proj
                    .screens
                    .iter()
                    .position(|s| !s.is_shell && !s.is_overlay())
                    .or_else(|| proj.screens.iter().position(|s| !s.is_shell))
                    .unwrap_or(0);
                proj.screens[target].is_start = true;
            }
        });
        // Clamp active screen and clear selection since the active tree
        // may have changed.
        let active = self.active_screen.get_untracked();
        let new_len = self.project.get_untracked().screens.len();
        if new_len > 0 && active >= new_len {
            self.active_screen.set_unchecked(new_len - 1);
        } else if active > idx {
            self.active_screen.set_unchecked(active - 1);
        } else if active == idx {
            // Stay put — the screen that was to the right of the deleted
            // one now occupies the same index, unless we ran off the end.
            let clamped = active.min(new_len.saturating_sub(1));
            self.active_screen.set_unchecked(clamped);
        }
        self.canvas.selection.update(|s| s.clear());
        let undo_hint = crate::keybindings::tooltip_with_shortcut(
            "Undo",
            &self.keyboard_directory.actions,
            crate::keybindings::EDIT_UNDO,
        );
        self.show_info_toast(&format!(
            "Deleted screen \u{201C}{deleted_name}\u{201D} \u{2014} {undo_hint} to restore."
        ));
    }

    /// Moves a screen from `from` to `to`, keeping the currently active
    /// screen in view even if its index shifts as a result of the move.
    pub fn move_screen(&self, from: usize, to: usize) {
        let screen_count = self.project.get_untracked().screens.len();
        if from == to || from >= screen_count || to >= screen_count {
            return;
        }
        let active_before = self.active_screen.get_untracked();
        self.do_action(move |proj| {
            let screen = proj.screens.remove(from);
            let insert_at = to.min(proj.screens.len());
            proj.screens.insert(insert_at, screen);
        });
        // Recompute the active index so the same screen stays selected.
        let new_active = if active_before == from {
            to
        } else if from < active_before && to >= active_before {
            active_before - 1
        } else if from > active_before && to <= active_before {
            active_before + 1
        } else {
            active_before
        };
        self.active_screen.set_unchecked(new_active);
    }

    /// Marks the screen at `idx` as the start screen, unsetting the flag on
    /// any other screen that previously held it. A project always has
    /// exactly one start screen.
    pub fn set_start_screen(&self, idx: usize) {
        let already_start = self
            .project
            .get_untracked()
            .screens
            .get(idx)
            .map(|s| s.is_start)
            .unwrap_or(false);
        if already_start {
            return;
        }
        self.do_action(move |proj| {
            for (i, screen) in proj.screens.iter_mut().enumerate() {
                screen.is_start = i == idx;
            }
        });
    }

    // ── Reusable component operations ──────────────────────────────────────

    /// Creates a new empty [`ComponentDef`], switches to the Components tab, and opens it for editing.
    pub fn add_component(&self) {
        let new_id: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
        let id_mut = new_id.clone();
        self.do_action(move |proj| {
            let name = proj.unique_component_name("Component");
            let comp = ComponentDef::new(name);
            *id_mut.borrow_mut() = Some(comp.id.clone());
            proj.components.push(comp);
        });
        if let Some(cid) = new_id.borrow().clone() {
            self.left_top_tab.set(LeftTopTab::Components);
            self.canvas.edit_component(cid);
        }
    }

    /// Renames component `id` (trimmed, non-empty).
    pub fn rename_component(&self, id: &ComponentId, new_name: &str) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let unchanged = self
            .project
            .get_untracked()
            .component_by_id(id)
            .is_some_and(|c| c.name == trimmed);
        if unchanged {
            return;
        }
        let cid = id.clone();
        let next = trimmed.to_string();
        self.do_action(move |proj| {
            if let Some(comp) = proj.component_by_id_mut(&cid) {
                comp.name = next;
            }
        });
    }

    /// Duplicates component `id` with fresh node IDs and opens the copy for editing.
    pub fn duplicate_component(&self, id: &ComponentId) {
        let new_id: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
        let id_mut = new_id.clone();
        let source_id = id.clone();
        self.do_action(move |proj| {
            let Some(src) = proj.component_by_id(&source_id).cloned() else {
                return;
            };
            let copy_name = proj.unique_component_name(&format!("{} Copy", src.name));
            let copy = ComponentDef {
                id: ComponentId::new(),
                name: copy_name,
                description: src.description,
                width: src.width,
                height: src.height,
                props: src.props,
                events: src.events,
                root: src.root.deep_clone(),
            };
            *id_mut.borrow_mut() = Some(copy.id.clone());
            proj.components.push(copy);
        });
        if let Some(cid) = new_id.borrow().clone() {
            self.left_top_tab.set(LeftTopTab::Components);
            self.canvas.edit_component(cid);
        }
    }

    /// Deletes component `id`, optionally detaching all existing instances in-place.
    pub fn delete_component(&self, id: &ComponentId, detach_instances: bool) {
        let deleted_name = self
            .project
            .get_untracked()
            .component_by_id(id)
            .map(|c| c.name.clone());
        let cid = id.clone();
        self.do_action(move |proj| {
            proj.delete_component(&cid, detach_instances);
        });
        if self.active_component.get_untracked().as_ref() == Some(id) {
            self.canvas.exit_component_edit();
        }
        self.validate_selection();
        if let Some(name) = deleted_name {
            let undo_hint = crate::keybindings::tooltip_with_shortcut(
                "Undo",
                &self.keyboard_directory.actions,
                crate::keybindings::EDIT_UNDO,
            );
            self.show_info_toast(&format!(
                "Deleted component \u{201C}{name}\u{201D} \u{2014} {undo_hint} to restore."
            ));
        }
    }

    /// Removes selected node IDs that no longer exist in the project.
    fn validate_selection(&self) {
        let proj = self.project.get_untracked();
        if let Some(cid) = self.active_component.get_untracked()
            && proj.component_by_id(&cid).is_none()
        {
            self.active_component.set(None);
        }
        if proj.screens.is_empty() {
            self.canvas.selection.update(|s| s.clear());
            return;
        }
        let mut idx = self.active_screen.get_untracked();
        // Clamp active screen index FIRST if screens were removed (e.g., undo
        // of Add Screen while viewing the added screen).
        if idx >= proj.screens.len() {
            idx = proj.screens.len() - 1;
            self.active_screen.set(idx);
        }
        if let Some(root) = self.canvas.active_root(&proj) {
            self.canvas.selection.update(|sel| {
                sel.retain(|id| root.find_node(id).is_some());
            });
        }
        self.canvas.prune_active_states();
    }

    // ── File operations ────────────────────────────────────────────────────

    /// Returns `true` if the project differs from the last saved/opened state.
    pub fn is_dirty(&self) -> bool {
        // Subscribe to both signals so build() rebuilds whenever either changes.
        let _ = self.file_revision.get();
        let project = self.project.get();
        self.file.borrow().is_dirty(&project)
    }

    /// Returns `true` if the project differs from the last saved/opened state
    /// without subscribing to reactive signals (safe inside DOM callbacks).
    pub fn is_dirty_untracked(&self) -> bool {
        let project = self.project.get_untracked();
        self.file.borrow().is_dirty(&project)
    }

    /// Browser `beforeunload` decision: prompts while unsaved edits exist
    /// without mutating state (the browser never reports Stay vs. Leave).
    pub fn before_unload_decision(&self) -> lumina_ui::UnloadDecision {
        if self.is_dirty_untracked() {
            lumina_ui::UnloadDecision::Prompt
        } else {
            lumina_ui::UnloadDecision::Allow
        }
    }

    /// Returns the title that should appear in the window title bar:
    /// `"Project Name • Lumina Builder"` (with `•` prefix when dirty).
    ///
    /// Uses untracked reads so the caller controls which signals drive
    /// title refreshes (typically `file_revision` only, not every project edit).
    pub fn window_title(&self) -> String {
        let project = self.project.get_untracked();
        let dirty = self.file.borrow().is_dirty(&project);
        let name = self.file.borrow().display_name(&project);
        if dirty {
            format!("\u{2022} {name} \u{2014} Lumina Builder")
        } else {
            format!("{name} \u{2014} Lumina Builder")
        }
    }

    /// Shows an informational toast notification.
    pub fn show_info_toast(&self, msg: &str) {
        self.toasts.info(msg);
    }

    /// Shows an error toast notification.
    pub fn show_error_toast(&self, msg: &str) {
        self.toasts.error(msg);
    }

    /// Switch the top-level workspace mode, syncing Distribute fields and host
    /// capability preflight lazily on entry.
    pub fn switch_mode(&self, target: WorkspaceMode) {
        self.flow_view.dismiss_context_menu();
        self.theme_view.dismiss_context_menu();
        self.materials_view.dismiss_context_menu();
        self.distribute_view.dismiss_context_menu();
        self.screen_ctx_visible.set(false);
        if target != WorkspaceMode::Theme {
            self.theme_view.stop_chrome_preview();
        }
        if target == WorkspaceMode::Distribute {
            let resolved = self.resolve_export_directory_string();
            self.distribute_view.on_enter(resolved.as_deref());
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.live_connect.view_active.set(false);
        self.mode.set(target);
    }

    /// Drain background `cargo-ship` build events (called at 10 Hz from `main.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn drain_build_runner(&self) {
        self.build_runner.drain();
    }

    /// Advances the autosave debounce/interval scheduler (called at 1 Hz from
    /// `main.rs` on both desktop and web).
    pub fn tick_autosave(&self) {
        self.tick_autosave_at(web_time::Instant::now());
    }

    pub(crate) fn tick_autosave_at(&self, now: web_time::Instant) {
        let (enabled, interval_secs) = {
            let settings = self.settings.borrow();
            (
                settings.project.autosave_enabled,
                settings.project.effective_autosave_interval_secs(),
            )
        };
        let project = self.project.get_untracked();
        let (is_dirty, original_path) = {
            let file = self.file.borrow();
            #[cfg(not(target_arch = "wasm32"))]
            let path = file.path.clone();
            #[cfg(target_arch = "wasm32")]
            let path: Option<std::path::PathBuf> = None;
            (file.is_dirty(&project), path)
        };
        let outcome = self.autosave.borrow_mut().tick(
            now,
            enabled,
            std::time::Duration::from_secs(u64::from(interval_secs)),
            is_dirty,
            &project,
            original_path.as_deref(),
        );
        match outcome {
            crate::autosave::AutosaveTickOutcome::Saved { saved_at } => {
                self.autosave_saved_at.set(Some(saved_at));
            }
            crate::autosave::AutosaveTickOutcome::Cleaned => {
                self.autosave_saved_at.set(None);
            }
            crate::autosave::AutosaveTickOutcome::Failed {
                error,
                first_failure,
            } => {
                if first_failure {
                    self.show_error_toast(&format!("Autosave failed: {error}"));
                }
            }
            crate::autosave::AutosaveTickOutcome::Idle => {}
        }
    }

    /// Returns `true` when the desktop Live Connect 3-pane workspace is active.
    pub fn is_live_connect_active(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.live_connect.view_active.get_untracked()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Returns `true` when the `Screens` design canvas is the active visible
    /// workspace (not covered by Live Connect or another workspace mode).
    pub fn is_screens_canvas_active(&self) -> bool {
        !self.is_live_connect_active() && self.mode.get_untracked() == WorkspaceMode::Screens
    }

    /// Returns `true` when any blocking modal dialog or search overlay OTHER
    /// than the Welcome modal is open.
    fn has_non_welcome_modal(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let version_history_open = self.version_history.visible.get_untracked();
        #[cfg(target_arch = "wasm32")]
        let version_history_open = false;

        #[cfg(not(target_arch = "wasm32"))]
        let live_connect_open = self.live_connect.dialog_open.get_untracked();
        #[cfg(target_arch = "wasm32")]
        let live_connect_open = false;

        self.prefs.visible.get_untracked()
            || self.keyboard_directory.visible.get_untracked()
            || self.recovery_dialog.visible.get_untracked()
            || version_history_open
            || live_connect_open
            || self.export_dialog.visible.get_untracked()
            || self.pdf_export_dialog.visible.get_untracked()
            || self.a11y_report_dialog.visible.get_untracked()
            || self.i18n_dialog.visible.get_untracked()
            || self.asset_sidebar.relink_visible.get_untracked()
            || self.inspector.delete_state_modal_visible.get_untracked()
            || self.search_visible.get_untracked()
            || self.command_palette_visible.get_untracked()
    }

    /// Returns `true` when any blocking modal dialog or search overlay is open,
    /// so app-level shortcuts cannot mutate the canvas or stack modals behind it.
    pub fn has_open_modal(&self) -> bool {
        self.welcome.visible.get_untracked() || self.has_non_welcome_modal()
    }

    /// Dismisses whichever modal dialog is currently active via its own
    /// cancel/revert path, returning `true` if an open modal was handled.
    ///
    /// Note: `search_visible` is handled separately before this call so Escape
    /// can clear a non-empty search query before closing the palette.
    pub fn dismiss_active_modal(&self) -> bool {
        if self.export_dialog.visible.get_untracked() {
            self.export_dialog.visible.set(false);
            return true;
        }
        if self.pdf_export_dialog.visible.get_untracked() {
            self.pdf_export_dialog.visible.set(false);
            return true;
        }
        if self.a11y_report_dialog.visible.get_untracked() {
            self.a11y_report_dialog.visible.set(false);
            return true;
        }
        if self.prefs.visible.get_untracked() {
            self.prefs.cancel();
            return true;
        }
        if self.keyboard_directory.visible.get_untracked() {
            if !self
                .keyboard_directory
                .search
                .get_untracked()
                .trim()
                .is_empty()
            {
                self.keyboard_directory.search.set("");
            } else {
                self.keyboard_directory.close();
            }
            return true;
        }
        if self.recovery_dialog.visible.get_untracked() {
            if self
                .recovery_dialog
                .pending_discard
                .get_untracked()
                .is_some()
            {
                self.recovery_dialog.cancel_confirm();
            } else {
                self.recovery_dialog.visible.set(false);
                if self.recovery_dialog.take_open_welcome_on_close() {
                    self.welcome.visible.set(true);
                }
            }
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.version_history.visible.get_untracked() {
            self.version_history.selected.set(None);
            self.version_history.visible.set(false);
            return true;
        }
        if self.i18n_dialog.visible.get_untracked() {
            self.i18n_dialog.visible.set(false);
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.live_connect.dialog_open.get_untracked() {
            self.live_connect.close_dialog();
            return true;
        }
        if self.asset_sidebar.relink_visible.get_untracked() {
            self.asset_sidebar.close_relink();
            return true;
        }
        if self.inspector.delete_state_modal_visible.get_untracked() {
            self.inspector.cancel_delete_state();
            return true;
        }
        if self.command_palette_visible.get_untracked() {
            self.command_palette_visible.set(false);
            return true;
        }
        if self.welcome.visible.get_untracked() {
            self.welcome.visible.set(false);
            return true;
        }
        false
    }

    /// Returns `true` when the Welcome screen is the only open modal (so launch
    /// shortcuts like New Project and Open Project remain usable from Welcome).
    pub fn is_only_welcome_modal_open(&self) -> bool {
        self.welcome.visible.get_untracked() && !self.has_non_welcome_modal()
    }

    /// Whether the app may quit immediately: returns `true` when clean and idle
    /// (or after async quit confirmation succeeded). Otherwise presents
    /// non-blocking confirmation dialog(s) and re-triggers `request_close()`
    /// once approved.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn confirm_quit(&self) -> bool {
        if self.quit_confirmed.get() || (!self.is_dirty() && !self.build_runner.is_active()) {
            self.autosave.borrow_mut().clear_current_draft();
            self.autosave_saved_at.set(None);
            return true;
        }
        if self.quit_prompt_open.get() {
            return false;
        }
        self.quit_prompt_open.set(true);

        let ws = self.clone();
        let finish_or_ask_build = move || {
            if ws.build_runner.is_active() {
                let ws_inner = ws.clone();
                FileDialog::present_yes_no(
                    "Cancel Active Build?",
                    "A Build & Distribute job is currently running. Cancel it and quit Lumina Builder?",
                    move |cancel_ok| {
                        ws_inner.quit_prompt_open.set(false);
                        if cancel_ok {
                            ws_inner.build_runner.cancel();
                            ws_inner.quit_confirmed.set(true);
                            lumina_ui::request_close();
                        }
                    },
                );
            } else {
                ws.quit_prompt_open.set(false);
                ws.quit_confirmed.set(true);
                lumina_ui::request_close();
            }
        };

        // Confirm unsaved changes BEFORE cancelling any running build so
        // declining the unsaved prompt never aborts an active build.
        if self.is_dirty() {
            let prompt_open = Rc::clone(&self.quit_prompt_open);
            FileDialog::present_yes_no(
                "Quit Lumina Builder",
                "You have unsaved changes that will be lost.\n\nDiscard them?",
                move |discard_ok| {
                    if discard_ok {
                        finish_or_ask_build();
                    } else {
                        prompt_open.set(false);
                    }
                },
            );
        } else {
            finish_or_ask_build();
        }
        false
    }

    /// Persists the current window geometry and workspace split-pane ratios
    /// into `settings.layout` so the next launch restores the user's layout.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn persist_layout_settings(&self, win_w: u32, win_h: u32, maximized: bool) {
        let mut s = self.settings.borrow_mut();
        s.layout.window_maximized = maximized;
        if !maximized && win_w >= 800 && win_h >= 500 {
            s.layout.window_width = win_w;
            s.layout.window_height = win_h;
        }
        s.layout.outer_ratio = self.outer_ratio.get_untracked();
        s.layout.inner_ratio = self.inner_ratio.get_untracked();
        s.layout.left_screens_height = self.left_screens_height.get_untracked();
        s.layout.left_layers_ratio = self.left_layers_ratio.get_untracked();
        s.layout.lint_drawer_height = self.lint_panel.drawer_height.get_untracked();
        s.layout.theme_left_width = self.theme_view.left_width.get_untracked();
        s.layout.theme_right_width = self.theme_view.right_width.get_untracked();
        s.layout.materials_outer_ratio = self.materials_view.outer_ratio.get_untracked();
        s.layout.materials_inner_ratio = self.materials_view.inner_ratio.get_untracked();
        s.layout.live_connect_left_width = self.live_connect.left_width.get_untracked();
        s.layout.live_connect_right_width = self.live_connect.right_width.get_untracked();
        s.layout = s.layout.clamped();
        if let Err(e) = s.save() {
            eprintln!("Failed to save layout settings: {e}");
        }
    }

    /// Resets all workspace split-pane ratios back to factory defaults immediately.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn reset_panel_layout(&self) {
        let def = crate::preferences::LayoutSettings::default();
        self.outer_ratio.set(def.outer_ratio);
        self.inner_ratio.set(def.inner_ratio);
        self.left_screens_height.set(def.left_screens_height);
        self.left_layers_ratio.set(def.left_layers_ratio);
        self.lint_panel.drawer_height.set(def.lint_drawer_height);
        self.theme_view.left_width.set(def.theme_left_width);
        self.theme_view.right_width.set(def.theme_right_width);
        self.materials_view
            .outer_ratio
            .set(def.materials_outer_ratio);
        self.materials_view
            .inner_ratio
            .set(def.materials_inner_ratio);
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.live_connect
                .left_width
                .set(def.live_connect_left_width);
            self.live_connect
                .right_width
                .set(def.live_connect_right_width);
        }
        {
            let mut s = self.settings.borrow_mut();
            s.layout = def;
            if let Err(e) = s.save() {
                eprintln!("Failed to save reset layout settings: {e}");
            }
        }
        self.show_info_toast("Reset window and panel layout to defaults");
    }

    /// Installs the desktop [`lumina_ui::WindowManager`] captured during `on_setup`
    /// so Live Preview (secondary screens + Pop Out) and Live Connect (Pop Out)
    /// can spawn native companion windows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_window_manager(&self, wm: lumina_ui::WindowManager) {
        *self.window_manager.borrow_mut() = Some(wm.clone());
        self.preview.set_window_manager(wm);
    }

    /// Pops Live Preview out into a separate desktop OS window sharing the exact
    /// same reactive `PreviewState` and `Project` signals so edits on the main
    /// Canvas immediately update the detached preview.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn pop_out_preview(&self) {
        let Some(wm) = self.window_manager.borrow().clone() else {
            return;
        };
        if let Some(existing) = self.preview_window.get_untracked() {
            if wm.is_window_open(existing) {
                self.preview.active.set(false);
                self.preview.detached.set(true);
                wm.focus_window(existing);
                return;
            }
            self.preview_window.set(None);
        }

        let (vp_w, vp_h) = self.preview.viewport_size();
        let win_w = (vp_w.max(320.0).round() as u32).saturating_add(48).max(360);
        let win_h = (vp_h.max(320.0).round() as u32).saturating_add(96).max(420);
        let proj = self.project.get_untracked();
        let proj_name = proj.metadata.name.clone();
        let title = if proj_name.trim().is_empty() {
            "Live Preview \u{2014} Untitled".to_string()
        } else {
            format!("Live Preview \u{2014} {}", proj_name.trim())
        };

        self.preview_docking_back.set(false);
        self.preview.detached.set(true);
        // Exit the inline overlay in the main Studio window without resetting
        // navigation or interactive widget state.
        self.preview.active.set(false);

        let ws_close = self.clone();
        let mut spec = lumina_ui::WindowSpec::new(title)
            .size(win_w, win_h)
            .min_size(360, 420)
            .transparent(proj.is_primary_window_transparent())
            .on_close(move || {
                ws_close.preview_window.set(None);
                ws_close.preview.detached.set(false);
                if !ws_close.preview_docking_back.replace(false) {
                    ws_close.preview.close();
                }
                true
            });
        if let Some(macos_chrome) = proj.window_chrome.to_macos_chrome() {
            spec = spec.macos_chrome(macos_chrome);
        }

        let ws_win = self.clone();
        let win_id = wm.open_window(spec, move |_cx| {
            let ws_dock = ws_win.clone();
            let ws_exit = ws_win.clone();
            ws_win.preview.build_detached(
                move || ws_dock.dock_back_preview(),
                move || ws_exit.close_detached_preview(),
            )
        });
        self.preview_window.set(Some(win_id));
    }

    /// Docks a popped-out Live Preview window back into the main Studio window
    /// without losing navigation or interactive widget state.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn dock_back_preview(&self) {
        self.preview_docking_back.set(true);
        self.preview.detached.set(false);
        self.preview.active.set(true);
        if let Some(id) = self.preview_window.get_untracked() {
            self.preview_window.set(None);
            if let Some(wm) = self.window_manager.borrow().as_ref() {
                wm.close_window(id);
            }
        }
    }

    /// Closes a popped-out Live Preview window and resets preview overlays/secondary windows.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn close_detached_preview(&self) {
        self.preview_docking_back.set(false);
        self.preview.detached.set(false);
        self.preview.close();
        if let Some(id) = self.preview_window.get_untracked() {
            self.preview_window.set(None);
            if let Some(wm) = self.window_manager.borrow().as_ref() {
                wm.close_window(id);
            }
        }
    }

    /// Closes Live Preview whether it is docked inline or popped out in a separate window.
    pub fn close_preview(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.preview_window.get_untracked().is_some() {
            self.close_detached_preview();
            return;
        }
        self.preview.close();
    }

    /// Opens Live Preview at `screen_idx` (retargeting and focusing the detached
    /// preview window if Live Preview is already popped out).
    pub fn open_preview_at(&self, screen_idx: usize) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = self.preview_window.get_untracked() {
            if let Some(wm) = self.window_manager.borrow().as_ref()
                && wm.is_window_open(id)
            {
                self.preview.prepare_at(Some(screen_idx));
                wm.focus_window(id);
                return;
            }
            self.preview_window.set(None);
            self.preview.detached.set(false);
        }
        self.preview.open_at(Some(screen_idx));
    }

    /// Plays an edge transition preview (retargeting and focusing the detached
    /// preview window if Live Preview is already popped out).
    pub fn open_edge_preview(
        &self,
        source_idx: usize,
        target_idx: usize,
        mode: NavMode,
        transition: NavTransitionKind,
    ) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = self.preview_window.get_untracked() {
            if let Some(wm) = self.window_manager.borrow().as_ref()
                && wm.is_window_open(id)
            {
                self.preview
                    .prepare_edge_preview(source_idx, target_idx, mode, transition);
                wm.focus_window(id);
                return;
            }
            self.preview_window.set(None);
            self.preview.detached.set(false);
        }
        self.preview
            .open_edge_preview(source_idx, target_idx, mode, transition);
    }

    /// Pops Live Connect & Trace Scope out into a separate desktop OS window while
    /// returning the main Studio window to the user's previous workspace mode.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn pop_out_live_connect(&self) {
        let Some(wm) = self.window_manager.borrow().clone() else {
            return;
        };
        if let Some(existing) = self.live_connect_window.get_untracked() {
            if wm.is_window_open(existing) {
                self.live_connect.detached.set(true);
                self.live_connect.view_active.set(false);
                wm.focus_window(existing);
                return;
            }
            self.live_connect_window.set(None);
        }

        self.live_connect.detached.set(true);
        self.live_connect.view_active.set(false);

        let ws_close = self.clone();
        let spec = lumina_ui::WindowSpec::new("Live Connect \u{2014} Lumina Builder")
            .size(1040, 680)
            .min_size(720, 460)
            .on_close(move || {
                ws_close.live_connect_window.set(None);
                ws_close.live_connect.detached.set(false);
                // Keep the WebSocket session alive so the user can re-open or re-dock anytime.
                true
            });

        let ws_win = self.clone();
        let win_id = wm.open_window(spec, move |_cx| {
            let ws_dock = ws_win.clone();
            let body = ws_win
                .live_connect
                .build_workspace_view_with_window_action(Some(Rc::new(move || {
                    ws_dock.dock_back_live_connect()
                })));
            let status_bar = component(
                "detached_live_connect_status_bar",
                clone!([ws_win], move || {
                    let theme = lumina_ui::theme::ThemeContext::current_theme();
                    ws_win.build_live_connect_status_bar(theme.colors())
                }),
            );
            View::new()
                .style(Style::new().column().fill())
                .children(vec![body, status_bar])
                .toasts(&ws_win.toasts)
        });
        self.live_connect_window.set(Some(win_id));
    }

    /// Docks a popped-out Live Connect window back into the main Studio window
    /// while keeping the active WebSocket connection alive.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn dock_back_live_connect(&self) {
        self.live_connect.detached.set(false);
        self.live_connect.view_active.set(true);
        if let Some(id) = self.live_connect_window.get_untracked() {
            self.live_connect_window.set(None);
            if let Some(wm) = self.window_manager.borrow().as_ref() {
                wm.close_window(id);
            }
        }
    }

    /// Focuses the detached Live Connect window if popped out, otherwise opens
    /// Live Connect docked inside the main Studio window.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_or_focus_live_connect(&self) {
        if let Some(id) = self.live_connect_window.get_untracked() {
            if let Some(wm) = self.window_manager.borrow().as_ref()
                && wm.is_window_open(id)
            {
                wm.focus_window(id);
                return;
            }
            self.live_connect_window.set(None);
            self.live_connect.detached.set(false);
        }
        self.live_connect.view_active.set(true);
    }

    /// Builds the full workspace view.
    ///
    /// Sub-panels are assembled in out-of-line helpers and pushed straight into
    /// the root `Vec<View>` so unoptimized debug builds do not hold every
    /// top-level panel's `View` local on the stack at once while building the
    /// canvas.
    /// Toggles the unified `Cmd+K` / `Ctrl+K` Command Palette.
    pub fn toggle_command_palette(&self) {
        if self.command_palette_visible.get_untracked() {
            self.command_palette_visible.set(false);
        } else {
            self.search_visible.set(false);
            self.command_palette_state.reset();
            self.command_palette_visible.set(true);
        }
    }

    /// Two-step Escape handling for the Command Palette: clears a non-empty
    /// filter query first, then closes the palette on a second Escape.
    pub fn handle_command_palette_escape(&self) {
        if !self
            .command_palette_state
            .query()
            .get_untracked()
            .is_empty()
        {
            self.command_palette_state.query().set("");
        } else {
            self.command_palette_visible.set(false);
        }
    }

    /// Dispatches a Builder [`lumina_ui::ActionId`] from the Command Palette.
    ///
    /// Menu-owned workspace actions run directly on `self`; actions registered
    /// via `AppBuilder::action` (theme cycling, UI scale, tools, alignment,
    /// quit, focus stops) dispatch through [`lumina_ui::dispatch_action`].
    pub fn execute_action(&self, id: lumina_ui::ActionId) {
        use crate::keybindings as kb;
        match id.0 {
            x if x == kb::FILE_NEW.0 => {
                let _ = self.new_project();
            }
            x if x == kb::FILE_OPEN.0 => {
                let _ = self.open_project();
            }
            x if x == kb::FILE_SAVE.0 => {
                let _ = self.save();
            }
            x if x == kb::FILE_SAVE_AS.0 => {
                let _ = self.save_as();
            }
            x if x == kb::FILE_EXPORT.0 => self.open_export(),
            x if x == kb::FILE_EXPORT_PDF.0 => self.open_pdf_export(),
            x if x == kb::FILE_VERSION_HISTORY.0 => {
                #[cfg(not(target_arch = "wasm32"))]
                self.show_version_history();
            }
            x if x == kb::EDIT_UNDO.0 => self.undo(),
            x if x == kb::EDIT_REDO.0 => self.redo(),
            x if x == kb::EDIT_CUT.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.cut_selected();
                }
            }
            x if x == kb::EDIT_COPY.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.copy_selected();
                }
            }
            x if x == kb::EDIT_PASTE.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.paste();
                }
            }
            x if x == kb::EDIT_DUPLICATE.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.duplicate_selected(),
                WorkspaceMode::Flow => {
                    if let crate::flow_view::FlowSelection::Screen(idx) =
                        self.flow_view.selection.get_untracked()
                    {
                        self.duplicate_screen(idx);
                    }
                }
                WorkspaceMode::Materials => self.materials_view.duplicate_selected(),
                _ => {}
            },
            x if x == kb::EDIT_DELETE.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.delete_selected(),
                WorkspaceMode::Flow => {
                    if !self.flow_view.delete_selected_edge()
                        && let crate::flow_view::FlowSelection::Screen(idx) =
                            self.flow_view.selection.get_untracked()
                    {
                        self.delete_screen(idx);
                        self.flow_view
                            .selection
                            .set(crate::flow_view::FlowSelection::None);
                    }
                }
                WorkspaceMode::Materials => self.materials_view.delete_selected(),
                _ => {}
            },
            x if x == kb::EDIT_SELECT_ALL.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.select_all();
                }
            }
            x if x == kb::EDIT_TOGGLE_LOCK.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.toggle_lock_selected();
                }
            }
            x if x == kb::EDIT_TOGGLE_HIDE.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.toggle_hide_selected();
                }
            }
            x if x == kb::CANVAS_WRAP.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.wrap_selected();
                }
            }
            x if x == kb::CANVAS_UNWRAP.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.unwrap_selected();
                }
            }
            x if x == kb::CANVAS_CREATE_COMPONENT.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.create_component_from_selection();
                }
            }
            x if x == kb::CANVAS_DETACH_INSTANCE.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.detach_selected_instances();
                }
            }
            x if x == kb::CANVAS_SEARCH.0 => self.toggle_search(),
            x if x == kb::CANVAS_PREVIEW.0 => self.toggle_preview(),
            x if x == kb::WORKSPACE_SCREENS.0 => self.switch_mode(WorkspaceMode::Screens),
            x if x == kb::WORKSPACE_FLOW.0 => self.switch_mode(WorkspaceMode::Flow),
            x if x == kb::WORKSPACE_THEME.0 => self.switch_mode(WorkspaceMode::Theme),
            x if x == kb::WORKSPACE_MATERIALS.0 => self.switch_mode(WorkspaceMode::Materials),
            x if x == kb::WORKSPACE_DISTRIBUTE.0 => self.switch_mode(WorkspaceMode::Distribute),
            x if x == kb::VIEW_ZOOM_IN.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.zoom_in(),
                WorkspaceMode::Flow => self.flow_view.zoom_in(),
                _ => {}
            },
            x if x == kb::VIEW_ZOOM_OUT.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.zoom_out(),
                WorkspaceMode::Flow => self.flow_view.zoom_out(),
                _ => {}
            },
            x if x == kb::VIEW_ZOOM_FIT.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.zoom_to_fit(),
                WorkspaceMode::Flow => self.flow_view.fit_view(),
                _ => {}
            },
            x if x == kb::VIEW_ZOOM_100.0 => match self.mode.get_untracked() {
                WorkspaceMode::Screens => self.canvas.zoom_to_100(),
                WorkspaceMode::Flow => self.flow_view.zoom_to_100(),
                _ => {}
            },
            x if x == kb::VIEW_ZOOM_SELECTION.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.zoom_to_selection();
                }
            }
            x if x == kb::VIEW_CYCLE_ARTBOARD_PRESET.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.cycle_preset();
                }
            }
            x if x == kb::VIEW_FLIP_ARTBOARD_ORIENTATION.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.flip_active_artboard_orientation();
                }
            }
            x if x == kb::VIEW_FOCUS_OVERLAY.0 => {
                if self.is_screens_canvas_active() {
                    self.canvas.toggle_focus_overlay();
                }
            }
            x if x == kb::VIEW_CYCLE_COLOR_VISION.0 => self.cycle_color_vision(),
            x if x == kb::VIEW_A11Y_REPORT.0 => self.open_a11y_report(),
            x if x == kb::VIEW_DESIGN_LINT.0 => self.lint_panel.toggle(),
            x if x == kb::VIEW_LINT_BADGES.0 => self.toggle_lint_badges(),
            x if x == kb::VIEW_CANVAS_GRID.0 => self.toggle_canvas_grid(),
            x if x == kb::APP_PREFERENCES.0 => self.prefs.visible.set(true),
            x if x == kb::APP_KEYBOARD_DIRECTORY.0 => self.keyboard_directory.open(),
            x if x == kb::APP_VIEW_GUIDE.0 => self.toggle_active_view_guide(),
            _ => {
                // AppBuilder::action()-registered handlers (theme cycle, UI scale,
                // tools, alignment, focus stops, preview state cycle, quit).
                lumina_ui::dispatch_action(id);
            }
        }
    }

    /// Executes an item selected from the unified Command Palette by its ID.
    pub fn execute_command_palette_id(&self, id: &str) {
        if let Some(rest) = id.strip_prefix("screen:") {
            if let Ok(idx) = rest.parse::<usize>()
                && idx < self.project.get_untracked().screens.len()
            {
                self.active_component.set(None);
                self.active_screen.set(idx);
                self.canvas.selection.update(|s| s.clear());
                if self.mode.get_untracked() != WorkspaceMode::Screens {
                    self.switch_mode(WorkspaceMode::Screens);
                }
            }
            return;
        }
        if let Some(tpl_id) = id.strip_prefix("template:") {
            let _ = self.open_template(tpl_id);
            return;
        }
        if let Some(widget_name) = id.strip_prefix("insert:") {
            if self.mode.get_untracked() != WorkspaceMode::Screens {
                self.switch_mode(WorkspaceMode::Screens);
            }
            self.palette.add_widget(widget_name);
            return;
        }
        if let Some(&action_id) = crate::keybindings::ALL_ACTION_IDS
            .iter()
            .find(|a| a.0 == id)
        {
            self.execute_action(action_id);
        }
    }

    /// Builds the unified `Cmd+K` Command Palette using `lumina_ui::widgets::command_palette`.
    ///
    /// Returns an empty sentinel view when closed so project edits incur zero
    /// palette rebuild cost while the overlay is hidden.
    fn build_command_palette(&self) -> View {
        if !self.command_palette_visible.get() {
            return View::new().key("command-palette-closed");
        }

        // 1. All registered Builder actions (carrying live remapped shortcuts).
        let mut items: Vec<widgets::CommandItem> =
            widgets::CommandItem::from_registry(&self.keyboard_directory.actions)
                .into_iter()
                .filter(|item| {
                    item.id != crate::keybindings::CANVAS_DISMISS.0
                        && item.id != crate::keybindings::APP_COMMAND_PALETTE.0
                })
                .collect();

        // 2. Dynamic Screen switching.
        let proj = self.project.get();
        let active_idx = self.active_screen.get();
        for (idx, screen) in proj.screens.iter().enumerate() {
            let subtitle = if idx == active_idx {
                "Active screen"
            } else {
                "Switch active screen"
            };
            items.push(
                widgets::CommandItem::new(
                    format!("screen:{idx}"),
                    format!("Go to Screen: {}", screen.name),
                )
                .category("Screens")
                .subtitle(subtitle)
                .keywords(["screen", "page", "switch", screen.name.as_str()]),
            );
        }

        // 3. Starter Project Templates.
        for tpl in crate::templates::TEMPLATES {
            let tpl_id = tpl.id;
            items.push(
                widgets::CommandItem::new(
                    format!("template:{tpl_id}"),
                    format!("New from Template: {}", tpl.name),
                )
                .category("Templates")
                .subtitle(tpl.summary)
                .keywords(["template", "starter", "new", tpl.name]),
            );
        }

        // 4. Quick Insert Widget entries from the full catalog.
        for (cat, name, desc) in crate::palette::catalog_entries() {
            items.push(
                widgets::CommandItem::new(format!("insert:{name}"), format!("Insert {name}"))
                    .category("Insert Widget")
                    .subtitle(desc)
                    .keywords(["insert", "add", "widget", cat, name]),
            );
        }

        widgets::command_palette(&self.command_palette_visible, items)
            .state(&self.command_palette_state)
            .placeholder("Type a command, screen, template, or widget\u{2026}")
            .empty_message("No matching commands or widgets")
            .show_recent(true)
            .width(560.0)
            .max_height(440.0)
            .on_select(clone!([self => ws], move |id: &str| {
                ws.execute_command_palette_id(id);
            }))
            .build()
    }

    pub fn toggle_preview(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(id) = self.preview_window.get_untracked() {
            if let Some(wm) = self.window_manager.borrow().as_ref()
                && wm.is_window_open(id)
            {
                wm.focus_window(id);
                return;
            }
            self.preview_window.set(None);
            self.preview.detached.set(false);
        }
        let active = self.active_screen.get_untracked();
        self.preview.toggle(Some(active));
    }

    /// Toggles the explanatory View Guide drawer for the currently active workspace mode.
    pub fn toggle_active_view_guide(&self) {
        let active = self.mode.get_untracked();
        self.view_guide.toggle(active);
    }

    /// Toggles on-canvas Design Lint badges and persists the preference.
    pub fn toggle_lint_badges(&self) {
        let next = !self.canvas.lint_badges_visible.get_untracked();
        self.canvas.lint_badges_visible.set(next);
        {
            let shared = self.prefs.shared_settings();
            let mut settings = shared.borrow_mut();
            settings.editor.lint_badges_visible = next;
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.prefs
            .settings_revision()
            .update(|r| *r = r.wrapping_add(1));
    }

    /// Toggles the canvas pasteboard grid and persists the preference.
    pub fn toggle_canvas_grid(&self) {
        let next = !self.canvas.grid_visible.get_untracked();
        self.canvas.grid_visible.set(next);
        {
            let shared = self.prefs.shared_settings();
            let mut settings = shared.borrow_mut();
            settings.editor.grid_visible = next;
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.prefs
            .settings_revision()
            .update(|r| *r = r.wrapping_add(1));
    }

    /// Opens the Accessibility Audit Report seeded with the user's preferred WCAG level.
    pub fn open_a11y_report(&self) {
        self.a11y_report_dialog
            .wcag_level
            .set(self.settings.borrow().editor.default_wcag_level);
        self.a11y_report_dialog.open();
    }

    /// Advances the active color-vision deficiency simulation profile
    /// (`Normal -> Deuteranopia -> Protanopia -> Tritanopia -> Normal`).
    ///
    /// Operates on Live Preview when preview is open, and on the Design Canvas
    /// otherwise.
    pub fn cycle_color_vision(&self) {
        if self.preview.active.get_untracked() {
            let mut next = self.preview.simulation.get_untracked();
            next.color_vision = next.color_vision.next();
            self.preview.set_simulation(next);
        } else {
            self.canvas.a11y_simulation.update(|s| {
                s.color_vision = s.color_vision.next();
            });
        }
    }

    /// Opens the hosted Lumina Builder Manual (either the chapter for `mode` or
    /// the overview when `None`) in the user's browser, surfacing launch errors
    /// via a toast.
    pub fn open_manual_for(&self, mode: Option<WorkspaceMode>) {
        let res = match mode {
            Some(m) => crate::docs_links::open_mode_manual(m),
            None => crate::docs_links::open_manual_home(),
        };
        if let Err(err) = res {
            self.show_error_toast(&format!("Could not open manual: {err}"));
        }
    }

    pub fn build(&self) -> View {
        // When Live Preview is active, replace design chrome with the bounded
        // interactive preview stage and minimal HUD; exiting restores the exact
        // prior workspace mode, selection, and canvas pan/zoom.
        if self.preview.active.get() {
            #[cfg(not(target_arch = "wasm32"))]
            {
                return component(
                    "live_preview",
                    clone!([self => ws], move || {
                        let ws_pop = ws.clone();
                        ws.preview.build_docked(move || ws_pop.pop_out_preview())
                    }),
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                return component(
                    "live_preview",
                    clone!([self.preview => preview], move || preview.build()),
                );
            }
        }

        let mut children = Vec::with_capacity(9);

        // ── Toolbar ──────────────────────────────────────────────────────
        children.push(component(
            "toolbar",
            clone!([self => ws], move || {
                // Track selection, project, workspace mode, detached preview, and Live Connect
                // state so toolbar items stay live across all modes.
                let _ = ws.canvas.selection.get();
                let _ = ws.project.get();
                let _ = ws.mode.get();
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let _ = ws.preview.detached.get();
                    let _ = ws.live_connect.status.get();
                    let _ = ws.live_connect.view_active.get();
                    let _ = ws.live_connect.detached.get();
                }
                ws.build_toolbar()
            }),
        ));

        #[cfg(not(target_arch = "wasm32"))]
        let live_active = self.live_connect.view_active.get();
        #[cfg(target_arch = "wasm32")]
        let live_active = false;

        let mode_body = component(
            "workspace_mode_body",
            clone!([self => ws], move || {
                #[cfg(not(target_arch = "wasm32"))]
                let live_active = ws.live_connect.view_active.get();
                #[cfg(target_arch = "wasm32")]
                let live_active = false;

                let inner_mode_view = if live_active {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let ws_pop = ws.clone();
                        ws.live_connect
                            .build_workspace_view_with_window_action(Some(Rc::new(move || {
                                ws_pop.pop_out_live_connect()
                            })))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        View::new()
                    }
                } else {
                    match ws.mode.get() {
                        WorkspaceMode::Screens => ws.build_main_area(),
                        WorkspaceMode::Flow => {
                            let actions = FlowActions {
                                edit_screen: Rc::new(clone!([ws], move |idx: usize| {
                                    ws.active_screen.set(idx);
                                    ws.canvas.selection.update(|s| s.clear());
                                    ws.switch_mode(WorkspaceMode::Screens);
                                })),
                                jump_to_widget: Rc::new(clone!(
                                    [ws],
                                    move |idx: usize, node_id: String| {
                                        ws.active_screen.set(idx);
                                        ws.canvas.selection.update(|s| {
                                            s.clear();
                                            s.insert(node_id.clone());
                                        });
                                        ws.switch_mode(WorkspaceMode::Screens);
                                    }
                                )),
                                add_screen: Rc::new(clone!([ws], move || ws.add_screen())),
                                add_screen_at: Rc::new(clone!([ws], move |pos: [f32; 2]| {
                                    ws.add_screen_at(Some(pos))
                                })),
                                duplicate_screen: Rc::new(clone!([ws], move |idx: usize| {
                                    ws.duplicate_screen(idx)
                                })),
                                delete_screen: Rc::new(clone!([ws], move |idx: usize| {
                                    ws.delete_screen(idx)
                                })),
                                set_start_screen: Rc::new(clone!([ws], move |idx: usize| {
                                    ws.set_start_screen(idx)
                                })),
                                preview_screen: Rc::new(clone!(
                                    [ws],
                                    move |idx: usize| ws.open_preview_at(idx)
                                )),
                                preview_edge: Rc::new(clone!(
                                    [ws],
                                    move |src: usize,
                                          dst: usize,
                                          mode: NavMode,
                                          tr: NavTransitionKind| {
                                        ws.open_edge_preview(src, dst, mode, tr);
                                    }
                                )),
                            };
                            component(
                                "flow_view",
                                clone!([ws.flow_view => fv], move || fv.build(&actions)),
                            )
                        }
                        WorkspaceMode::Theme => component(
                            "theme_view",
                            clone!([ws.theme_view => tv], move || tv.build()),
                        ),
                        WorkspaceMode::Materials => component(
                            "materials_view",
                            clone!([ws.materials_view => mv], move || mv.build()),
                        ),
                        WorkspaceMode::Distribute => {
                            let actions = crate::ship::DistributeActions {
                                #[cfg(not(target_arch = "wasm32"))]
                                remember_export_dir: Rc::new(clone!([ws], move |dir: &str| {
                                    let slug = crate::export::crate_slug(
                                        &ws.project.get_untracked().metadata.name,
                                    );
                                    let lumina_path = std::path::Path::new(dir)
                                        .join(format!("{slug}.{FILE_EXTENSION}"));
                                    // Co-locate `<slug>.lumina` when shipping an unsaved
                                    // project into a folder that doesn't already have one.
                                    let save_in_dir = !lumina_path.exists();
                                    ws.complete_export(dir, save_in_dir);
                                })),
                                #[cfg(not(target_arch = "wasm32"))]
                                resolve_export_dir: Rc::new(clone!([ws], move || {
                                    ws.resolve_export_directory_string()
                                })),
                                #[cfg(not(target_arch = "wasm32"))]
                                project_dir: Rc::new(clone!([ws.file => file], move || {
                                    file.borrow()
                                        .path
                                        .as_deref()
                                        .and_then(|p| p.parent())
                                        .map(|p| p.to_path_buf())
                                })),
                                #[cfg(target_arch = "wasm32")]
                                open_export: Rc::new(clone!([ws], move || ws.open_export())),
                            };
                            component(
                                "distribute_view",
                                clone!([ws.distribute_view => dv], move || dv.build(&actions)),
                            )
                        }
                    }
                };

                // Wrap the active mode view in a dedicated flex-fill container so
                // `component("workspace_mode_body", ...)` keys the outer wrapper
                // rather than clobbering inner component keys (`"theme_view"`, etc.).
                View::new()
                    .style(
                        Style::new()
                            .width_percent(100.0)
                            .height_percent(100.0)
                            .flex_grow(1.0)
                            .min_width(0.0)
                            .min_height(0.0)
                            .column(),
                    )
                    .child(inner_mode_view)
            }),
        );

        let lint_drawer = component(
            "lint_panel",
            clone!([self.lint_panel => lp], move || {
                if !lp.open.get() {
                    return View::new().key("lint-panel-closed");
                }
                lp.build()
            }),
        );
        let lint_open = !live_active && self.lint_panel.open.get();
        children.push(
            split_view(mode_body, lint_drawer)
                .vertical()
                .second_size(&self.lint_panel.drawer_height)
                .second_collapsed(!lint_open)
                .min_first(220.0)
                .min_second(130.0)
                .max_second(420.0)
                .build()
                .fill_pane(),
        );

        // ── Status bar ──────────────────────────────────────────────────
        children.push(component(
            "status_bar",
            clone!([self => ws], move || {
                #[cfg(feature = "profiler")]
                let start = Instant::now();
                let v = ws.build_status_bar();
                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("workspace:status_bar", start.elapsed());
                v
            }),
        ));

        // Search palette floats above the canvas when Cmd+F is active.
        children.push(component(
            "search",
            clone!([self => ws], move || ws.build_search_palette()),
        ));

        // Unified Command Palette floats above the workspace when Cmd+K is active.
        children.push(component(
            "command_palette",
            clone!([self => ws], move || ws.build_command_palette()),
        ));

        // Preferences modal (headless — controlled by signal)
        children.push(self.prefs.build());

        // Welcome modal (visible on launch, dismissed on action)
        children.push(self.build_welcome_modal());

        // Crash recovery modal (shown on launch if crashed drafts exist, or
        // opened via File > Recover Unsaved Work…)
        children.push(self.build_recovery_modal());

        // Version history modal (hidden until opened from File menu)
        #[cfg(not(target_arch = "wasm32"))]
        children.push(self.build_version_history_modal());
        #[cfg(target_arch = "wasm32")]
        children.push(View::new());

        // Keyboard shortcut directory modal
        children.push(self.build_keyboard_directory_modal());

        // Export to Rust modal
        children.push(self.build_export_modal());

        // Export Vector PDF Deck modal
        children.push(self.build_pdf_export_modal());

        // Accessibility Audit Report modal (§4.4)
        children.push(crate::a11y_report_dialog::build_a11y_report_dialog(
            &self.a11y_report_dialog,
            &self.project,
            &self.active_screen,
            &self.canvas.last_design_bounds,
            &self.canvas.layout_bounds_revision,
            &self.canvas.a11y_simulation,
            &self.toasts,
            Some(Rc::new(clone!([self => ws], move |screen_idx, node_id| {
                ws.switch_mode(WorkspaceMode::Screens);
                ws.active_screen.set(screen_idx);
                let mut set = std::collections::HashSet::new();
                set.insert(node_id.to_string());
                ws.canvas.selection.set(set);
                ws.canvas.zoom_to_selection();
            }))),
        ));

        // Localization & Fluent Strings (.ftl) editor modal
        children.push(crate::i18n_dialog::build_i18n_dialog(
            &self.i18n_dialog,
            &self.project,
            &self.undo,
            &self.toasts,
        ));

        // Broken asset re-link modal (§2.3)
        children.push(component(
            "relink_asset_modal",
            clone!([self.asset_sidebar => sidebar], move || {
                sidebar.build_relink_modal()
            }),
        ));

        // Live Connect modal (§5, desktop-only)
        #[cfg(not(target_arch = "wasm32"))]
        children.push(self.live_connect.build_connect_modal());
        #[cfg(target_arch = "wasm32")]
        children.push(View::new());

        // Root container fills the entire window
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .column(),
            )
            .children(children)
            .toasts(&self.toasts)
    }
}

/// Imports one or more image files into the project (copying external files
/// into `<project_dir>/assets/` when saved) and inserts `Widget::Image` nodes
/// into the active screen's selected container (or root) as one undoable edit.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn import_images_into_screen(
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    selection: &Signal<std::collections::HashSet<String>>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
    file: &Rc<RefCell<ProjectFile>>,
    assets_revision: &Signal<u64>,
    paths: Vec<std::path::PathBuf>,
) {
    if paths.is_empty() {
        return;
    }
    let project_dir = file
        .borrow()
        .path
        .as_deref()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());

    let screen_idx = active_screen.get_untracked();
    let max_extent = project
        .get_untracked()
        .screens
        .get(screen_idx)
        .map(|s| {
            (
                (s.width - 48.0).clamp(120.0, 360.0),
                (s.height - 48.0).clamp(120.0, 360.0),
            )
        })
        .unwrap_or((360.0, 360.0));

    let mut imported: Vec<(String, String, (f32, f32))> = Vec::new();
    for path in paths {
        if !crate::assets::is_supported_image_path(&path) {
            continue;
        }
        let dims = crate::assets::image_dimensions_from_file(&path);
        let initial_size = crate::assets::image_initial_dimensions(dims, max_extent);
        match crate::assets::import_image_into_project(&path, project_dir.as_deref()) {
            Ok(rel_source) => {
                let alt = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Image")
                    .to_string();
                imported.push((rel_source, alt, initial_size));
            }
            Err(err) => {
                toasts.error(err);
            }
        }
    }
    if imported.is_empty() {
        return;
    }

    let selected_id = selection.get_untracked().iter().next().cloned();
    let mut new_ids: Vec<String> = Vec::with_capacity(imported.len());
    let nodes: Vec<WidgetNode> = imported
        .iter()
        .map(|(source, alt, (init_w, init_h))| {
            let node = WidgetNode::new(Widget::Image {
                source: source.clone(),
                fit: Some(crate::description::ImageFit::Contain),
                alt: alt.clone(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            })
            .with_style(crate::description::NodeStyle {
                width: Some(crate::description::Dimension::Px(*init_w)),
                height: Some(crate::description::Dimension::Px(*init_h)),
                ..Default::default()
            });
            new_ids.push(node.id.0.clone());
            node
        })
        .collect();

    let count = nodes.len();
    if edit::commit(project, undo, toasts, move |proj| {
        let Some(screen) = proj.screens.get_mut(screen_idx) else {
            return;
        };
        let target_id = selected_id.as_deref().and_then(|sel| {
            if screen
                .root
                .find_node(sel)
                .is_some_and(|n| n.widget.is_container())
            {
                Some(sel.to_string())
            } else {
                screen.root.find_parent_of(sel).map(|p| p.0.id.0.clone())
            }
        });
        if let Some(target) = target_id
            .as_deref()
            .and_then(|tid| screen.root.find_node_mut(tid))
        {
            target.children.extend(nodes);
        } else {
            screen.root.children.extend(nodes);
        }
    }) {
        selection.update(|sel| {
            sel.clear();
            for id in new_ids {
                sel.insert(id);
            }
        });
        assets_revision.update(|r| *r = r.wrapping_add(1));
        let msg = if count == 1 {
            format!("Added image \"{}\"", imported[0].0)
        } else {
            format!("Added {count} images")
        };
        toasts.success(msg);
    }
}

/// Drag payload for reordering screens in the screen list. Carries the
/// source index so the drop handler can compute the new ordering.
#[derive(Clone, Debug)]
struct ScreenDragPayload {
    from_index: usize,
}
