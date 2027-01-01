//! Artboard-Framed Live Preview (§1.11).
//!
//! Runs the project's screens inside a real `lumina_ui::NavigationStack` with
//! `.clip_to_bounds(true)`, interactive widget state, and real `NavMode` /
//! `NavTransition` animations clipped cleanly inside the artboard frame.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;
use std::rc::Rc;

use lumina::{
    AlignItems, ChildAnimation, Color, ColorScheme, CursorStyle, Dimension, EventResult,
    FontWeight, Key, Modifiers, Overflow, PanAxis, PanGesture, PanPhase, Role, ShortcutRegistry,
    Signal, Style, StyleOverride, View, ViewTransition, clone,
};
use lumina_ui::layout::{divider, hstack, label, spacer, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, Theme, ThemeContext};
use lumina_ui::widgets::{
    self, ButtonVariant as UiButtonVariant, ControlSize, SelectOption, ToastHost, alert_dialog,
    confirm_dialog, scroll_view, select_items, select_items_with_state, select_option,
    shortcut_overlay, with_control_size,
};
use lumina_ui::{
    Alignment as OverlayAlignment, FieldRule, NavPath, NavTransition, NavigationStack, PresentExt,
    Radius, StateStore, ToastLayerExt, Tooltip, ValidationState,
};

use crate::a11y_audit::{
    AccessibilitySimulation, ColorVisionMode, ScreenReaderAnnouncement, SystemAccentPreset,
    TextScalePreset, resolve_simulated_theme, speak_announcement, stop_speech,
};
use crate::canvas::{apply_node_style, resolve_project_theme_for_pole};
use crate::description::{
    ButtonVariant, ConfirmationGuard, DrawerEdgeKind, EventAction, GuardVariant, NavMode,
    NavTransitionKind, NodeStyle, Project, QUICK_SCREEN_PRESETS, ResponsiveSizeClass,
    ScreenPresentation, ValidationRule, Widget, WidgetNode,
};
use crate::widget_render::{self, SharedWidgetCtx, WidgetRenderMode};

const HUD_H: f32 = 44.0;

// =============================================================================
// Runtime State
// =============================================================================

#[derive(Clone, Copy, Debug)]
struct EdgeReplay {
    source_idx: usize,
    target_idx: usize,
    mode: NavMode,
    transition: NavTransitionKind,
}

#[derive(Clone, Debug, PartialEq)]
struct ActivePreviewOverlay {
    id: u64,
    screen_idx: usize,
    presentation: ScreenPresentation,
    dismiss_on_backdrop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ActivePreviewGuard {
    event_name: String,
    guard: ConfirmationGuard,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FloatingPreviewWindow {
    id: u64,
    screen_idx: usize,
}

type WindowCloseCallback = Rc<dyn Fn()>;
type WindowCloseSlot = Rc<RefCell<Option<WindowCloseCallback>>>;

/// Reactive state for the builder's interactive Live Preview.
#[derive(Clone)]
pub struct PreviewState {
    pub active: Signal<bool>,
    pub project: Signal<Project>,
    nav: NavPath<usize>,
    start_screen: Rc<Cell<usize>>,
    initial_overlay: Rc<Cell<Option<usize>>>,
    edge_replay: Rc<RefCell<Option<EdgeReplay>>>,
    pending_edge_fire: Rc<Cell<bool>>,
    widget_state: StateStore,
    validation: ValidationState,
    dark_mode: Signal<bool>,
    /// Shared with `ThemeViewState::active_pole` and `CanvasState::preview_pole`
    /// so opening Live Preview starts on the same Light/Dark pole as the canvas.
    preview_pole: Signal<crate::theme_editor::ThemePole>,
    toasts: ToastHost,
    overlay_stack: Signal<Vec<ActivePreviewOverlay>>,
    next_overlay_id: Rc<Cell<u64>>,
    active_guard: Signal<Option<ActivePreviewGuard>>,
    guard_visible: Signal<bool>,
    shortcut_overlay_visible: Signal<bool>,
    /// Active named state per stateful node during preview (`owner_node_id -> state_name`) (§1.16).
    node_states: Signal<BTreeMap<String, String>>,
    /// Session viewport size `(width, height)`, captured when Preview opens so
    /// navigating between screens never resizes the simulated device frame.
    viewport_size: Signal<(f32, f32)>,
    /// Shared asset store (images + Lucide/Material/user icons).
    assets: Rc<RefCell<crate::assets::AssetStore>>,
    /// Revision signal bumped when assets change.
    assets_revision: Signal<u64>,
    /// Project file handle for resolving project-relative image paths.
    project_file: Option<Rc<RefCell<crate::project_file::ProjectFile>>>,
    /// Shared custom widget manifest registry (§1.12).
    custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    /// Revision signal bumped when custom widget manifests reload.
    custom_widgets_revision: Signal<u64>,
    /// Shared live action registry for user-customizable shortcut matching.
    actions: lumina_ui::ActionRegistry,
    /// Active accessibility simulation modes (§4.3: Screen Reader, Reduced Motion,
    /// High Contrast, 200% Large Text, Color Vision Deficiency).
    pub simulation: Signal<AccessibilitySimulation>,
    /// Whether the Accessibility Simulation toolbar strip is expanded in Preview.
    pub sim_bar_open: Signal<bool>,
    /// Focused stop index (0-based into the current screen's FocusMap) in Screen Reader mode.
    sr_focus_index: Signal<Option<usize>>,
    /// Most recent Screen Reader announcement shown in the VoiceOver-style caption bar.
    sr_current: Signal<Option<ScreenReaderAnnouncement>>,
    /// Chronological Screen Reader announcement history log (newest last, capped at 30).
    sr_log: Signal<Vec<String>>,
    /// Whether the Screen Reader announcement history drawer is expanded.
    sr_log_open: Signal<bool>,
    /// Prior `MotionPreference` override captured before Preview Reduced Motion toggled it.
    prior_motion_override: Rc<Cell<Option<Option<lumina::MotionPreference>>>>,
    /// Whether unbound named events display fallback `"Event fired: …"` toasts.
    fallback_toasts: Signal<bool>,
    /// Desktop OS window manager captured in `on_setup` (None on wasm32/headless).
    #[cfg(not(target_arch = "wasm32"))]
    window_manager: Rc<RefCell<Option<lumina_ui::WindowManager>>>,
    /// Whether Live Preview is currently popped out into a separate desktop window.
    #[cfg(not(target_arch = "wasm32"))]
    pub detached: Signal<bool>,
    /// Tracks single-instance secondary preview OS windows by screen index.
    #[cfg(not(target_arch = "wasm32"))]
    secondary_windows: Rc<RefCell<HashMap<usize, lumina_ui::WindowId>>>,
    /// Tracks all spawned secondary preview OS windows so `close()` / `restart()` can close them.
    #[cfg(not(target_arch = "wasm32"))]
    all_secondary_windows: Rc<RefCell<Vec<lumina_ui::WindowId>>>,
    /// Floating preview frames for secondary `Window` screens on `wasm32` (and headless tests).
    floating_windows: Signal<Vec<FloatingPreviewWindow>>,
    /// Scoped close callback set while building a secondary preview window's subtree.
    current_window_close: WindowCloseSlot,
}

/// Active repeater item context while rendering an interactive preview subtree (§1.13).
struct PreviewRepeaterCtx {
    item_var: String,
    scope_key: String,
    sample: Option<serde_json::Value>,
    copy_index: usize,
}

impl PreviewState {
    pub fn new(project: Signal<Project>) -> Self {
        Self {
            active: Signal::new(false),
            project,
            nav: NavPath::new(0),
            start_screen: Rc::new(Cell::new(0)),
            initial_overlay: Rc::new(Cell::new(None)),
            edge_replay: Rc::new(RefCell::new(None)),
            pending_edge_fire: Rc::new(Cell::new(false)),
            widget_state: StateStore::new(),
            validation: ValidationState::new(),
            dark_mode: Signal::new(false),
            preview_pole: Signal::new(crate::theme_editor::ThemePole::Light),
            toasts: ToastHost::new(),
            overlay_stack: Signal::new(Vec::new()),
            next_overlay_id: Rc::new(Cell::new(1)),
            active_guard: Signal::new(None),
            guard_visible: Signal::new(false),
            shortcut_overlay_visible: Signal::new(false),
            node_states: Signal::new(BTreeMap::new()),
            viewport_size: Signal::new((480.0, 720.0)),
            assets: Rc::new(RefCell::new(crate::assets::AssetStore::new())),
            assets_revision: Signal::new(0),
            project_file: None,
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
            custom_widgets_revision: Signal::new(0),
            actions: crate::keybindings::default_registry(),
            simulation: Signal::new(AccessibilitySimulation::default()),
            sim_bar_open: Signal::new(false),
            sr_focus_index: Signal::new(None),
            sr_current: Signal::new(None),
            sr_log: Signal::new(Vec::new()),
            sr_log_open: Signal::new(false),
            prior_motion_override: Rc::new(Cell::new(None)),
            fallback_toasts: Signal::new(true),
            #[cfg(not(target_arch = "wasm32"))]
            window_manager: Rc::new(RefCell::new(None)),
            #[cfg(not(target_arch = "wasm32"))]
            detached: Signal::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            secondary_windows: Rc::new(RefCell::new(HashMap::new())),
            #[cfg(not(target_arch = "wasm32"))]
            all_secondary_windows: Rc::new(RefCell::new(Vec::new())),
            floating_windows: Signal::new(Vec::new()),
            current_window_close: Rc::new(RefCell::new(None)),
        }
    }

    /// Installs the desktop [`lumina_ui::WindowManager`] so secondary `Window`
    /// screens open as real OS windows during Live Preview.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn set_window_manager(&self, wm: lumina_ui::WindowManager) {
        *self.window_manager.borrow_mut() = Some(wm);
    }

    /// Returns whether Live Preview is currently popped out in a separate desktop window.
    pub fn is_detached(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.detached.get()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Current simulated artboard dimensions `(width, height)` in logical pixels.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub fn viewport_size(&self) -> (f32, f32) {
        self.viewport_size.get_untracked()
    }

    /// Closes all secondary preview OS windows and floating frames.
    pub fn close_secondary_windows(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ids: Vec<lumina_ui::WindowId> =
                self.all_secondary_windows.borrow_mut().drain(..).collect();
            self.secondary_windows.borrow_mut().clear();
            if let Some(wm) = self.window_manager.borrow().as_ref() {
                for id in ids {
                    wm.close_window(id);
                }
            }
        }
        if !self.floating_windows.get_untracked().is_empty() {
            self.floating_windows.set(Vec::new());
        }
    }

    /// Opens (or focuses, when `!allow_multiple`) a secondary preview window
    /// for `target_idx`.
    fn open_secondary_window(&self, target_idx: usize) {
        let proj = self.project.get_untracked();
        let Some(screen) = proj.screens.get(target_idx) else {
            return;
        };
        let (
            allow_multiple,
            resizable,
            decorations,
            transparent,
            min_w,
            min_h,
            max_w,
            max_h,
            chrome,
        ) = match &screen.presentation {
            ScreenPresentation::Window {
                allow_multiple,
                resizable,
                decorations,
                transparent,
                min_width,
                min_height,
                max_width,
                max_height,
                chrome,
                ..
            } => (
                *allow_multiple,
                *resizable,
                *decorations,
                *transparent,
                *min_width,
                *min_height,
                *max_width,
                *max_height,
                *chrome,
            ),
            _ => return,
        };

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(wm) = self.window_manager.borrow().clone() {
            if !allow_multiple
                && let Some(&existing_id) = self.secondary_windows.borrow().get(&target_idx)
                && wm.is_window_open(existing_id)
            {
                wm.focus_window(existing_id);
                return;
            }

            let w = screen.width.max(200.0).round() as u32;
            let h = screen.height.max(160.0).round() as u32;
            let mut spec = lumina_ui::WindowSpec::new(screen.effective_window_title())
                .size(w, h)
                .resizable(resizable)
                .decorations(decorations)
                .transparent(transparent || chrome.requires_transparency());
            if let Some(macos_chrome) = chrome.to_macos_chrome() {
                spec = spec.macos_chrome(macos_chrome);
            }
            if min_w.is_some() || min_h.is_some() {
                let mw = min_w.unwrap_or(160.0).max(1.0).round() as u32;
                let mh = min_h.unwrap_or(120.0).max(1.0).round() as u32;
                spec = spec.min_size(mw, mh);
            }
            if max_w.is_some() || max_h.is_some() {
                let xw = max_w.unwrap_or(16384.0).max(1.0).round() as u32;
                let xh = max_h.unwrap_or(16384.0).max(1.0).round() as u32;
                spec = spec.max_size(xw, xh);
            }

            let id_slot: Rc<Cell<Option<lumina_ui::WindowId>>> = Rc::new(Cell::new(None));
            let sec_map = self.secondary_windows.clone();
            let all_list = self.all_secondary_windows.clone();
            let id_for_close = id_slot.clone();
            spec = spec.on_close(move || {
                if let Some(closed_id) = id_for_close.get() {
                    all_list.borrow_mut().retain(|&id| id != closed_id);
                    let mut map = sec_map.borrow_mut();
                    if map.get(&target_idx) == Some(&closed_id) {
                        map.remove(&target_idx);
                    }
                }
                true
            });

            let st = self.clone();
            let win_id = wm.open_window(spec, move |cx| {
                st.build_secondary_window_view(target_idx, cx.window_id())
            });
            id_slot.set(Some(win_id));
            self.all_secondary_windows.borrow_mut().push(win_id);
            if !allow_multiple {
                self.secondary_windows
                    .borrow_mut()
                    .insert(target_idx, win_id);
            }
            return;
        }

        // Web (`wasm32`) or headless fallback: floating preview frame inside the stage.
        let _ = (
            resizable,
            decorations,
            transparent,
            min_w,
            min_h,
            max_w,
            max_h,
            chrome,
        );
        if !allow_multiple
            && self
                .floating_windows
                .with_untracked(|list| list.iter().any(|w| w.screen_idx == target_idx))
        {
            return;
        }
        let id = self.next_overlay_id.get();
        self.next_overlay_id.set(id.wrapping_add(1));
        self.floating_windows.update(|list| {
            list.push(FloatingPreviewWindow {
                id,
                screen_idx: target_idx,
            });
        });
    }

    fn close_floating_window(&self, id: u64) {
        self.floating_windows
            .update(|list| list.retain(|w| w.id != id));
    }

    /// Renders a secondary desktop preview window sharing this `PreviewState`.
    #[cfg(not(target_arch = "wasm32"))]
    fn build_secondary_window_view(&self, screen_idx: usize, win_id: lumina_ui::WindowId) -> View {
        let proj = self.project.get();
        let dark = self.dark_mode.get();
        let sim = self.simulation.get();
        let app_theme = resolve_simulated_theme(&proj, dark, &sim);
        let app_scheme = proj.color_scheme_for_preview(dark);
        let Some(screen) = proj.screens.get(screen_idx) else {
            return View::new();
        };
        let is_transparent =
            proj.is_primary_window_transparent() || screen.presentation.is_transparent_window();
        let screen_bg = if is_transparent {
            Color::TRANSPARENT
        } else {
            app_theme.colors().background
        };

        let wm_opt = self.window_manager.borrow().clone();
        let close_fn: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(ref wm) = wm_opt {
                wm.close_window(win_id);
            }
        });
        let prev = self.current_window_close.borrow_mut().replace(close_fn);
        let body = self.render_interactive_node(&screen.root, true, &proj, &*app_theme, app_scheme);
        *self.current_window_close.borrow_mut() = prev;

        View::new()
            .key(format!("preview-secondary-window-{screen_idx}"))
            .style(
                Style::new()
                    .column()
                    .fill()
                    .background(screen_bg)
                    .overflow(Overflow::Hidden),
            )
            .child(body)
            .toasts(&self.toasts)
    }

    /// Renders floating secondary preview frames (used on `wasm32` and headless tests).
    fn build_floating_windows_layer(
        &self,
        proj: &Project,
        app_theme: &dyn Theme,
        app_scheme: ColorScheme,
        studio: &dyn Theme,
    ) -> Option<View> {
        let windows = self.floating_windows.get();
        if windows.is_empty() {
            return None;
        }
        let stc = studio.colors();
        let mut cards = Vec::with_capacity(windows.len());
        for (offset_idx, fw) in windows.iter().enumerate() {
            let Some(screen) = proj.screens.get(fw.screen_idx) else {
                continue;
            };
            let fw_id = fw.id;
            let close_fn: Rc<dyn Fn()> = Rc::new(clone!([self => st], move || {
                st.close_floating_window(fw_id);
            }));
            let prev = self
                .current_window_close
                .borrow_mut()
                .replace(close_fn.clone());
            let body =
                self.render_interactive_node(&screen.root, true, proj, app_theme, app_scheme);
            *self.current_window_close.borrow_mut() = prev;

            let is_transparent =
                proj.is_primary_window_transparent() || screen.presentation.is_transparent_window();
            let card_w = screen.width.clamp(240.0, 560.0);
            let card_h = screen.height.clamp(180.0, 440.0);
            let step = (offset_idx as f32) * 20.0;

            let titlebar = hstack(vec![
                widgets::icon(crate::icons::WINDOW_ICON)
                    .size(13.0)
                    .color(stc.text_secondary)
                    .build(),
                label(screen.effective_window_title())
                    .typography(studio.text_style(TextTier::Caption))
                    .color(stc.text)
                    .weight(FontWeight::SemiBold)
                    .truncate()
                    .build()
                    .flex_fill(),
                widgets::icon_button(
                    lumina_ui::WidgetIcons::builtin().close,
                    "Close preview window",
                )
                .size(13.0)
                .color(stc.text_secondary)
                .on_click(move || close_fn())
                .build(),
            ])
            .gap(Space::Xs)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| {
                s.width_percent(100.0)
                    .padding_vh(Space::Xs, Space::Sm)
                    .background(stc.surface_elevated)
                    .flex_shrink(0.0)
            });

            let mut content_children = Vec::new();
            if is_transparent {
                content_children.push(crate::canvas::build_transparent_checkerboard(
                    card_w,
                    card_h,
                    app_scheme == ColorScheme::Dark,
                ));
            }
            content_children.push(body);
            let content_box = View::new()
                .style(
                    Style::new()
                        .column()
                        .width_percent(100.0)
                        .flex_grow(1.0)
                        .min_height(0.0)
                        .background(if is_transparent {
                            Color::TRANSPARENT
                        } else {
                            app_theme.colors().background
                        })
                        .overflow(Overflow::Hidden),
                )
                .children(content_children);

            #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
            let mut frame_rows = vec![titlebar, divider().build().no_shrink(), content_box];
            #[cfg(target_arch = "wasm32")]
            {
                frame_rows.push(divider().build().no_shrink());
                frame_rows.push(
                    View::new()
                        .style(
                            Style::new()
                                .width_percent(100.0)
                                .padding_vh(Space::Px(4.0), Space::Sm)
                                .background(stc.surface)
                                .flex_shrink(0.0),
                        )
                        .child(
                            label("Secondary windows open as separate native windows on desktop builds.")
                                .typography(studio.text_style(TextTier::Caption))
                                .color(stc.text_secondary)
                                .wrap()
                                .build(),
                        ),
                );
            }

            cards.push(
                View::new()
                    .key(format!("preview-floating-window-{fw_id}"))
                    .style(
                        Style::new()
                            .absolute()
                            .right(24.0 + step)
                            .bottom(24.0 + step)
                            .width(card_w)
                            .height(card_h)
                            .column()
                            .corner_radius(Radius::Px(10.0))
                            .border(1.0, stc.border)
                            .background(stc.surface)
                            .overflow(Overflow::Hidden)
                            .z_index(40.0 + offset_idx as f32),
                    )
                    .children(frame_rows),
            );
        }

        Some(
            View::new()
                .key("preview-floating-windows-layer")
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width_percent(100.0)
                        .height_percent(100.0)
                        .z_index(40.0)
                        .pointer_events_none(),
                )
                .children(cards),
        )
    }

    /// Connects Live Preview to the user's preference for showing fallback
    /// `"Event fired: …"` toasts on unbound named events.
    pub fn with_fallback_toasts(mut self, enabled: Signal<bool>) -> Self {
        self.fallback_toasts = enabled;
        self
    }

    /// Connects Live Preview to the workspace's live action registry.
    pub fn with_actions(mut self, actions: lumina_ui::ActionRegistry) -> Self {
        self.actions = actions;
        self
    }

    /// Shares the workspace Light/Dark preview pole signal with Live Preview.
    pub fn with_preview_pole(mut self, pole: Signal<crate::theme_editor::ThemePole>) -> Self {
        self.preview_pole = pole;
        self
    }

    /// Returns whether Live Preview is currently rendering its dark pole.
    #[cfg(test)]
    pub(crate) fn is_dark_mode(&self) -> bool {
        self.dark_mode.get_untracked()
    }

    fn initial_dark_mode(&self, proj: &Project) -> bool {
        if proj.is_adaptive() {
            self.preview_pole.get_untracked() == crate::theme_editor::ThemePole::Dark
        } else {
            proj.active_color_scheme() == ColorScheme::Dark
        }
    }

    /// Connects Live Preview to the workspace's shared custom widget registry (§1.12).
    pub fn with_custom_widgets(
        mut self,
        custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
        custom_widgets_revision: Signal<u64>,
    ) -> Self {
        self.custom_widgets = custom_widgets;
        self.custom_widgets_revision = custom_widgets_revision;
        self
    }

    /// Connects Live Preview to the workspace's shared asset store and project file.
    pub fn with_assets(
        mut self,
        assets: Rc<RefCell<crate::assets::AssetStore>>,
        assets_revision: Signal<u64>,
        project_file: Rc<RefCell<crate::project_file::ProjectFile>>,
    ) -> Self {
        self.assets = assets;
        self.assets_revision = assets_revision;
        self.project_file = Some(project_file);
        self
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn project_dir(&self) -> Option<std::path::PathBuf> {
        self.project_file.as_ref().and_then(|f| {
            f.borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf())
        })
    }

    fn reset_overlays(&self) {
        self.overlay_stack.set(Vec::new());
        self.guard_visible.set(false);
        self.active_guard.set(None);
        self.shortcut_overlay_visible.set(false);
        self.node_states.set(BTreeMap::new());
        self.close_secondary_windows();
    }

    /// Sets the active preview state for a stateful node (`None` = Default) (§1.16).
    pub fn set_node_state(&self, owner_id: &str, state_name: Option<&str>) {
        self.node_states.update(|map| match state_name {
            None => {
                map.remove(owner_id);
            }
            Some(name) => {
                map.insert(owner_id.to_string(), name.to_string());
            }
        });
    }

    /// Advances `owner_id` to its next visual state (`Default → s0 → s1 → … → Default`) (§1.16).
    pub fn cycle_node_state(&self, owner_id: &str) {
        let proj = self.project.get_untracked();
        let Some(owner) = proj.find_node(owner_id).or_else(|| {
            owner_id
                .rsplit("::")
                .next()
                .and_then(|leaf| proj.find_node(leaf))
        }) else {
            return;
        };
        if owner.states.is_empty() {
            return;
        }
        let keys: Vec<&String> = owner.states.keys().collect();
        let current = self.node_states.get_untracked().get(owner_id).cloned();
        let next: Option<String> = match current {
            None => keys.first().map(|s| (*s).clone()),
            Some(cur) => {
                let pos = keys.iter().position(|k| **k == cur);
                match pos {
                    Some(i) if i + 1 < keys.len() => Some(keys[i + 1].clone()),
                    _ => None,
                }
            }
        };
        self.set_node_state(owner_id, next.as_deref());
    }

    /// Cycles the active state of every visible stateful node on the current
    /// preview screen (or topmost overlay screen). Returns `true` if any state changed.
    pub fn cycle_visible_states(&self) -> bool {
        let proj = self.project.get_untracked();
        let active_states = self.node_states.get_untracked();
        let target_screen_idx = self
            .overlay_stack
            .get_untracked()
            .last()
            .map(|o| o.screen_idx)
            .or_else(|| self.nav.top());
        let Some(screen) = target_screen_idx.and_then(|i| proj.screens.get(i)) else {
            return false;
        };
        let mut owners = Vec::new();
        collect_visible_stateful_nodes(&proj, &screen.root, &active_states, &mut owners);
        if owners.is_empty() {
            return false;
        }
        for (owner_id, _, _) in owners {
            self.cycle_node_state(&owner_id);
        }
        true
    }

    fn push_overlay_entry(
        &self,
        screen_idx: usize,
        presentation: ScreenPresentation,
        dismiss_on_backdrop: bool,
    ) {
        let id = self.next_overlay_id.get();
        self.next_overlay_id.set(id.wrapping_add(1));
        self.overlay_stack.update(|stack| {
            stack.push(ActivePreviewOverlay {
                id,
                screen_idx,
                presentation,
                dismiss_on_backdrop,
            });
        });
    }

    /// Presents a target screen as an overlay on top of the preview stack (§1.14).
    pub fn present_overlay(&self, target_name: &str, override_pres: Option<&ScreenPresentation>) {
        let proj = self.project.get_untracked();
        let Some(target_idx) = proj.screens.iter().position(|s| s.name == target_name) else {
            self.toasts
                .warning(format!("Missing overlay screen: {target_name}"));
            return;
        };
        let screen = &proj.screens[target_idx];
        let presentation = override_pres
            .filter(|p| p.is_overlay())
            .cloned()
            .or_else(|| screen.is_overlay().then(|| screen.presentation.clone()))
            .unwrap_or_else(ScreenPresentation::modal);
        let dismiss_on_backdrop = if override_pres.is_some_and(ScreenPresentation::is_overlay) {
            presentation.default_dismiss_on_backdrop()
        } else {
            screen.effective_dismiss_on_backdrop()
        };
        self.push_overlay_entry(target_idx, presentation, dismiss_on_backdrop);
    }

    /// Dismisses the topmost overlay screen on the preview stack (§1.14).
    pub fn dismiss_top_overlay(&self) {
        self.overlay_stack.update(|stack| {
            stack.pop();
        });
    }

    fn dismiss_overlay_by_id(&self, id: u64) {
        self.overlay_stack.update(|stack| {
            if let Some(pos) = stack.iter().rposition(|o| o.id == id) {
                stack.remove(pos);
            }
        });
    }

    /// Current overlay stack depth (primarily for tests/HUD).
    #[cfg(test)]
    pub fn overlay_depth(&self) -> usize {
        self.overlay_stack.get_untracked().len()
    }

    /// Top overlay screen index, if any (primarily for tests).
    #[cfg(test)]
    pub fn top_overlay_screen(&self) -> Option<usize> {
        self.overlay_stack
            .get_untracked()
            .last()
            .map(|o| o.screen_idx)
    }

    /// Resets preview state to `screen_idx` without toggling `active` (used when
    /// retargeting an already-detached Live Preview window).
    pub fn prepare_at(&self, screen_idx: Option<usize>) {
        let proj = self.project.get_untracked();
        let default_start = proj
            .screens
            .iter()
            .position(|s| s.is_start && !s.is_shell && !s.is_window())
            .or_else(|| {
                proj.screens
                    .iter()
                    .position(|s| !s.is_shell && !s.is_window())
            })
            .or_else(|| proj.screens.iter().position(|s| !s.is_shell))
            .unwrap_or(0);
        let requested = screen_idx
            .filter(|&i| i < proj.screens.len())
            .unwrap_or(default_start);
        // Launching Preview while editing the shared shell opens on the start
        // route so the shell wraps live routed content immediately.
        let idx = if proj.screens.get(requested).is_some_and(|s| s.is_shell) {
            default_start
        } else {
            requested
        };
        *self.edge_replay.borrow_mut() = None;
        self.pending_edge_fire.set(false);
        self.widget_state.clear();
        self.validation.clear();
        self.reset_overlays();
        self.dark_mode.set(self.initial_dark_mode(&proj));
        let initial_viewport = proj
            .screens
            .get(idx)
            .map(|s| (s.width, s.height))
            .unwrap_or((480.0, 720.0));
        self.viewport_size.set(initial_viewport);

        if let Some(screen) = proj.screens.get(idx)
            && screen.is_overlay()
            && let Some(base_idx) = proj.resolve_preview_underneath(idx)
        {
            self.start_screen.set(base_idx);
            self.initial_overlay.set(Some(idx));
            self.nav
                .set_root_with_transition(base_idx, NavTransition::None);
            self.push_overlay_entry(
                idx,
                screen.presentation.clone(),
                screen.effective_dismiss_on_backdrop(),
            );
        } else {
            self.start_screen.set(idx);
            self.initial_overlay.set(None);
            self.nav.set_root_with_transition(idx, NavTransition::None);
        }
        self.open_launch_windows(&proj, idx);
    }

    /// Opens secondary `Window` screens configured with `open_on_launch: true`
    /// when starting or restarting Live Preview (skipping `initial_idx` when
    /// previewing a window screen directly).
    fn open_launch_windows(&self, proj: &Project, initial_idx: usize) {
        for (i, screen) in proj.screens.iter().enumerate() {
            if i != initial_idx
                && matches!(
                    screen.presentation,
                    ScreenPresentation::Window {
                        open_on_launch: true,
                        ..
                    }
                )
            {
                self.open_secondary_window(i);
            }
        }
    }

    /// Opens Live Preview starting at `screen_idx` (or the start screen when `None`).
    ///
    /// If the chosen screen is an overlay screen, Preview opens on its
    /// underlying page (`preview_underneath` or start screen) with the overlay
    /// immediately presented on top so it can be tested in context.
    pub fn open_at(&self, screen_idx: Option<usize>) {
        self.prepare_at(screen_idx);
        self.active.set(true);
    }

    /// Prepares an edge transition replay without changing `active` (used when
    /// retargeting an already-detached Live Preview window).
    pub fn prepare_edge_preview(
        &self,
        source_idx: usize,
        target_idx: usize,
        mode: NavMode,
        transition: NavTransitionKind,
    ) {
        let proj = self.project.get_untracked();
        if source_idx >= proj.screens.len() || target_idx >= proj.screens.len() {
            self.prepare_at(None);
            return;
        }
        self.start_screen.set(source_idx);
        *self.edge_replay.borrow_mut() = Some(EdgeReplay {
            source_idx,
            target_idx,
            mode,
            transition,
        });
        self.pending_edge_fire.set(true);
        self.widget_state.clear();
        self.validation.clear();
        self.reset_overlays();
        self.dark_mode.set(self.initial_dark_mode(&proj));
        let initial_viewport = proj
            .screens
            .get(source_idx)
            .map(|s| (s.width, s.height))
            .unwrap_or((480.0, 720.0));
        self.viewport_size.set(initial_viewport);
        self.nav
            .set_root_with_transition(source_idx, NavTransition::None);
    }

    /// Opens Live Preview at `source_idx` and plays the configured transition
    /// to `target_idx` on the first frame after mount.
    pub fn open_edge_preview(
        &self,
        source_idx: usize,
        target_idx: usize,
        mode: NavMode,
        transition: NavTransitionKind,
    ) {
        self.prepare_edge_preview(source_idx, target_idx, mode, transition);
        self.active.set(true);
    }

    /// Replays the active edge preview from `source_idx` → `target_idx`.
    pub fn replay_edge(&self) {
        let Some(replay) = *self.edge_replay.borrow() else {
            return;
        };
        self.widget_state.clear();
        self.validation.clear();
        self.reset_overlays();
        self.pending_edge_fire.set(true);
        self.nav
            .set_root_with_transition(replay.source_idx, NavTransition::None);
    }

    /// Resets widget runtime state and returns to the initial preview screen.
    pub fn restart(&self) {
        self.widget_state.clear();
        self.validation.clear();
        self.reset_overlays();
        self.pending_edge_fire.set(false);
        self.nav
            .set_root_with_transition(self.start_screen.get(), NavTransition::None);
        let proj = self.project.get_untracked();
        let start_idx = self.start_screen.get();
        if let Some(ov_idx) = self.initial_overlay.get()
            && let Some(screen) = proj.screens.get(ov_idx)
            && screen.is_overlay()
        {
            self.push_overlay_entry(
                ov_idx,
                screen.presentation.clone(),
                screen.effective_dismiss_on_backdrop(),
            );
        }
        self.open_launch_windows(&proj, start_idx);
    }

    /// Exits Live Preview back to the prior workspace mode.
    pub fn close(&self) {
        self.pending_edge_fire.set(false);
        self.reset_overlays();
        self.restore_motion_override();
        stop_speech();
        self.active.set(false);
    }

    /// Applies or restores `MotionPreference::Reduce` on `lumina_ui` so engine
    /// transitions and widget animations honor Reduced Motion preview (§4.3).
    fn sync_reduced_motion_override(&self, reduced: bool) {
        if reduced {
            if self.prior_motion_override.get().is_none() {
                let prev = lumina_ui::preference_overrides();
                self.prior_motion_override.set(Some(prev.motion));
            }
            let mut ov = lumina_ui::preference_overrides();
            ov.motion = Some(lumina::MotionPreference::Reduce);
            lumina_ui::set_preference_overrides(ov);
        } else {
            self.restore_motion_override();
        }
    }

    fn restore_motion_override(&self) {
        if let Some(prev_motion) = self.prior_motion_override.take() {
            let mut ov = lumina_ui::preference_overrides();
            ov.motion = prev_motion;
            lumina_ui::set_preference_overrides(ov);
        }
    }

    /// Updates active accessibility simulation modes cleanly (syncing Reduced
    /// Motion preference override and Screen Reader focus state).
    pub fn set_simulation(&self, next: AccessibilitySimulation) {
        let prev = self.simulation.get_untracked();
        self.simulation.set(next.clone());
        if prev.reduced_motion != next.reduced_motion {
            self.sync_reduced_motion_override(next.reduced_motion);
        }
        if next.screen_reader && !prev.screen_reader {
            self.sr_log.set(Vec::new());
            self.sr_announce_active_screen("Screen Reader simulation enabled");
            self.sr_focus_stop(Some(0));
        } else if !next.screen_reader && prev.screen_reader {
            stop_speech();
            self.sr_focus_index.set(None);
            self.sr_current.set(None);
            self.sr_log_open.set(false);
        } else if !next.screen_reader_audio && prev.screen_reader_audio {
            stop_speech();
        }
    }

    /// Returns the currently visible screen index (top overlay if presented, else top nav route).
    fn active_preview_screen_idx(&self) -> usize {
        if let Some(ov) = self.overlay_stack.get_untracked().last() {
            return ov.screen_idx;
        }
        let proj = self.project.get_untracked();
        self.nav
            .top()
            .filter(|&i| i < proj.screens.len())
            .unwrap_or(0)
    }

    /// Computes the live `FocusMap` for the currently active preview screen/overlay.
    fn active_preview_focus_map(&self) -> crate::focus_overlay::FocusMap {
        let proj = self.project.get_untracked();
        let idx = self.active_preview_screen_idx();
        let Some(screen) = proj.screens.get(idx) else {
            return crate::focus_overlay::FocusMap {
                stops: Vec::new(),
                skipped_disabled: Vec::new(),
                is_focus_trapped: false,
                trap_hint: None,
                screen_shortcuts: Vec::new(),
            };
        };
        let (vp_w, _) = self.viewport_size.get_untracked();
        let size_class = proj.breakpoints.classify(vp_w);
        let active_states = self.node_states.get_untracked();
        crate::focus_overlay::analyze_screen_focus(&proj, screen, size_class, &active_states)
    }

    fn sr_push_log(&self, line: String) {
        let sim = self.simulation.get_untracked();
        if !sim.screen_reader {
            return;
        }
        self.sr_log.update(|log| {
            log.push(line.clone());
            if log.len() > 30 {
                let excess = log.len() - 30;
                log.drain(0..excess);
            }
        });
        if sim.screen_reader_audio {
            speak_announcement(&line);
        }
    }

    fn sr_announce_active_screen(&self, prefix: &str) {
        let proj = self.project.get_untracked();
        let idx = self.active_preview_screen_idx();
        let screen_name = proj
            .screens
            .get(idx)
            .map(|s| s.name.as_str())
            .unwrap_or("Screen");
        self.sr_push_log(format!("{prefix}: {screen_name}"));
    }

    /// Moves the Screen Reader focus cursor to `index` (clamped/wrapped) and announces it.
    fn sr_focus_stop(&self, index: Option<usize>) {
        let map = self.active_preview_focus_map();
        if map.stops.is_empty() {
            self.sr_focus_index.set(None);
            let empty_ann = ScreenReaderAnnouncement {
                spoken: "No focusable controls on this screen".to_string(),
                role: "screen".to_string(),
                label: None,
                states: Vec::new(),
                description: None,
                shortcut: None,
                missing_label: false,
                missing_role: false,
                hidden_from_a11y: false,
            };
            self.sr_current.set(Some(empty_ann.clone()));
            self.sr_push_log(empty_ann.spoken);
            return;
        }
        let target = index.unwrap_or(0) % map.stops.len();
        self.sr_focus_index.set(Some(target));
        if let Some(stop) = map.stops.get(target) {
            self.sr_current.set(Some(stop.announcement.clone()));
            self.sr_push_log(stop.announcement.spoken.clone());
        }
    }

    /// Steps the Screen Reader cursor forward (`backward = false`) or backward (`backward = true`).
    pub fn sr_step(&self, backward: bool) {
        let map = self.active_preview_focus_map();
        if map.stops.is_empty() {
            self.sr_focus_stop(None);
            return;
        }
        let len = map.stops.len();
        let next = match self.sr_focus_index.get_untracked() {
            Some(cur) if backward => (cur + len - 1) % len,
            Some(cur) => (cur + 1) % len,
            None if backward => len - 1,
            None => 0,
        };
        self.sr_focus_stop(Some(next));
    }

    /// Activates the currently focused widget in Screen Reader simulation mode (`Enter` / `Space`).
    pub fn sr_activate_current(&self) -> bool {
        let map = self.active_preview_focus_map();
        let Some(cur_idx) = self.sr_focus_index.get_untracked() else {
            return false;
        };
        let Some(stop) = map.stops.get(cur_idx) else {
            return false;
        };
        let proj = self.project.get_untracked();
        let screen_idx = self.active_preview_screen_idx();
        let Some(screen) = proj.screens.get(screen_idx) else {
            return false;
        };
        let Some(node_owned) = find_expanded_node(&proj, &screen.root, &stop.node_id) else {
            return false;
        };
        let node = &node_owned;

        let label = stop
            .announcement
            .label
            .clone()
            .unwrap_or_else(|| stop.display_name.clone());

        // Toggle stateful controls directly so keyboard-only simulation feels live.
        match &node.widget {
            Widget::Checkbox { checked, .. } => {
                let sig = self.widget_state.bool(&node.id.0, *checked);
                let next = !sig.get_untracked();
                sig.set(next);
                self.sr_push_log(format!(
                    "{label}, checkbox, {}",
                    if next { "checked" } else { "unchecked" }
                ));
                if let Some(action) = node.events.get("on_change").cloned() {
                    self.fire_action(&action);
                }
                return true;
            }
            Widget::Toggle { on, .. } => {
                let sig = self.widget_state.bool(&node.id.0, *on);
                let next = !sig.get_untracked();
                sig.set(next);
                self.sr_push_log(format!(
                    "{label}, switch, {}",
                    if next { "on" } else { "off" }
                ));
                if let Some(action) = node.events.get("on_change").cloned() {
                    self.fire_action(&action);
                }
                return true;
            }
            _ => {}
        }

        if let Some(action) = node
            .events
            .get("on_click")
            .or_else(|| node.events.get("on_press"))
            .cloned()
        {
            self.sr_push_log(format!("Activated {label}"));
            let before_screen = self.active_preview_screen_idx();
            self.fire_action(&action);
            let after_screen = self.active_preview_screen_idx();
            if after_screen != before_screen {
                self.sr_announce_active_screen("Navigated to");
                self.sr_focus_stop(Some(0));
            }
            return true;
        }

        self.sr_push_log(format!("Activated {label} (no click action bound)"));
        true
    }

    /// Toggles Live Preview on/off (starting at `fallback_screen` when opening).
    pub fn toggle(&self, fallback_screen: Option<usize>) {
        if self.active.get_untracked() {
            self.close();
        } else {
            self.open_at(fallback_screen);
        }
    }

    /// Escape inside Preview dismisses open guards, shortcut HUD, or topmost
    /// dismissible overlay first, then pops the navigation stack, or exits
    /// Preview at the root screen.
    pub fn handle_escape(&self) {
        if self.guard_visible.get_untracked() {
            self.guard_visible.set(false);
            self.active_guard.set(None);
        } else if self.shortcut_overlay_visible.get_untracked() {
            self.shortcut_overlay_visible.set(false);
        } else if let Some(top) = self.overlay_stack.get_untracked().last().cloned() {
            let dismiss_on_escape = !matches!(top.presentation, ScreenPresentation::Fullscreen)
                || top.dismiss_on_backdrop;
            if dismiss_on_escape {
                self.dismiss_top_overlay();
            }
        } else if self.nav.can_pop() {
            self.nav.system_back();
        } else {
            self.close();
        }
    }

    /// Handles a key press while Live Preview is active (§1.19).
    ///
    /// Fires the matching user-configured app shortcut (inheriting its guard
    /// and toast reactions), or toggles the preview shortcut overlay on `Cmd+/`.
    pub fn handle_shortcut_key(&self, key: Key, mods: Modifiers) -> bool {
        if !self.active.get_untracked() {
            return false;
        }
        if self.guard_visible.get_untracked() {
            return true;
        }
        // Keyboard-only Screen Reader simulation navigation (§4.3).
        if self.simulation.get_untracked().screen_reader {
            match key {
                Key::Tab if !mods.ctrl && !mods.alt && !mods.meta => {
                    self.sr_step(mods.shift);
                    return true;
                }
                Key::Enter | Key::Space if mods.is_empty() => {
                    self.sr_activate_current();
                    return true;
                }
                Key::Down | Key::Right if mods.is_empty() => {
                    self.sr_step(false);
                    return true;
                }
                Key::Up | Key::Left if mods.is_empty() => {
                    self.sr_step(true);
                    return true;
                }
                _ => {}
            }
        }
        let proj = self.project.get_untracked();
        for sc in &proj.keyboard_shortcuts {
            if let Some(lumina_sc) = sc.to_lumina_shortcut()
                && lumina_sc.matches(key, mods.ctrl, mods.shift, mods.alt, mods.meta)
            {
                self.shortcut_overlay_visible.set(false);
                self.fire_named_event(&sc.event);
                return true;
            }
        }
        if self.actions.matches_action(
            crate::keybindings::APP_KEYBOARD_DIRECTORY,
            key,
            mods.ctrl,
            mods.shift,
            mods.alt,
            mods.meta,
        ) {
            if !proj.keyboard_shortcuts.is_empty() || self.shortcut_overlay_visible.get_untracked()
            {
                let next = !self.shortcut_overlay_visible.get_untracked();
                self.shortcut_overlay_visible.set(next);
            }
            return true;
        }
        // Cycle visual states on the visible preview screen (§1.16, default Alt+S / ⌥S).
        if self.actions.matches_action(
            crate::keybindings::PREVIEW_CYCLE_STATES,
            key,
            mods.ctrl,
            mods.shift,
            mods.alt,
            mods.meta,
        ) {
            return self.cycle_visible_states();
        }
        // Flip preview viewport orientation (default Cmd/Ctrl+Shift+R).
        if self.actions.matches_action(
            crate::keybindings::VIEW_FLIP_ARTBOARD_ORIENTATION,
            key,
            mods.ctrl,
            mods.shift,
            mods.alt,
            mods.meta,
        ) {
            self.viewport_size.update(|(w, h)| std::mem::swap(w, h));
            return true;
        }
        // Restart preview from the start screen (Cmd+R / Ctrl+R).
        let primary_down = if lumina::platform::mac_keyboard_conventions() {
            mods.meta && !mods.ctrl
        } else {
            mods.ctrl && !mods.meta
        };
        if key == Key::R && primary_down && !mods.shift && !mods.alt {
            self.restart();
            return true;
        }
        false
    }

    /// Current top screen index in the preview stack (primarily for tests/HUD).
    #[cfg(test)]
    pub fn current_screen(&self) -> Option<usize> {
        self.nav.top()
    }

    /// Current navigation stack depth (primarily for tests/HUD).
    #[cfg(test)]
    pub fn stack_depth(&self) -> usize {
        self.nav.depth()
    }

    fn trigger_nav(
        &self,
        target_name: &str,
        mode: NavMode,
        transition_override: Option<NavTransitionKind>,
    ) {
        let proj = self.project.get_untracked();
        let Some(target_idx) = proj.screens.iter().position(|s| s.name == target_name) else {
            self.toasts
                .warning(format!("Missing target screen: {target_name}"));
            return;
        };
        if proj
            .screens
            .get(target_idx)
            .is_some_and(crate::description::Screen::is_window)
        {
            self.open_secondary_window(target_idx);
            return;
        }
        let effective_transition = if self.simulation.get_untracked().reduced_motion {
            Some(NavTransitionKind::None)
        } else {
            transition_override
        };
        apply_nav_op(&self.nav, target_idx, mode, effective_transition);
    }

    /// Builds the full Live Preview view: minimal HUD bar + centered artboard frame.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub fn build(&self) -> View {
        self.build_inner(false, None, None)
    }

    /// Builds docked Live Preview with a desktop **Pop Out** action wired into the HUD.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build_docked(&self, on_pop_out: impl Fn() + 'static) -> View {
        self.build_inner(false, Some(Rc::new(on_pop_out)), None)
    }

    /// Builds Live Preview inside a detached desktop OS window with a compact HUD
    /// offering **Dock Back** and **Close** controls.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn build_detached(
        &self,
        on_dock_back: impl Fn() + 'static,
        on_close: impl Fn() + 'static,
    ) -> View {
        self.build_inner(true, Some(Rc::new(on_dock_back)), Some(Rc::new(on_close)))
    }

    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    fn build_inner(
        &self,
        detached_chrome: bool,
        on_window_toggle: Option<Rc<dyn Fn()>>,
        on_detached_close: Option<Rc<dyn Fn()>>,
    ) -> View {
        let studio = ThemeContext::current_theme();
        let stc = studio.colors();
        let proj = self.project.get();
        let dark = self.dark_mode.get();
        let sim = self.simulation.get();
        let app_theme = resolve_simulated_theme(&proj, dark, &sim);
        let app_scheme = proj.color_scheme_for_preview(dark);

        // Observe nav stack for HUD breadcrumb; viewport size stays fixed for the
        // session rather than snapping to each destination screen's artboard size.
        let routes = self.nav.routes();
        let current_idx = routes
            .last()
            .copied()
            .filter(|&i| i < proj.screens.len())
            .unwrap_or(0);
        let can_pop = routes.len() > 1;
        let (artboard_w, artboard_h) = self.viewport_size.get();

        // ── Top HUD Bar ─────────────────────────────────────────────────
        let trail: String = routes
            .iter()
            .filter_map(|&i| proj.screens.get(i).map(|s| s.name.as_str()))
            .collect::<Vec<_>>()
            .join(" \u{203A} ");

        let active_node_states = self.node_states.get();
        let _ = self.actions.revision().get();
        let hud_items: Vec<View> = with_control_size(ControlSize::Small, || {
            #[cfg(not(target_arch = "wasm32"))]
            if detached_chrome {
                let back_tip = if can_pop {
                    "Go back to previous screen"
                } else {
                    "At the starting screen"
                };
                let mut detached_items: Vec<View> = vec![
                    widgets::icon_button(lumina_ui::WidgetIcons::builtin().arrow_left, "Back")
                        .tooltip(back_tip)
                        .disabled(!can_pop)
                        .size(15.0)
                        .build()
                        .key("preview-detached-back-btn")
                        .no_shrink()
                        .on_click(clone!([self.nav => nav], move || {
                            if can_pop {
                                nav.back();
                            }
                        })),
                    label(if trail.is_empty() {
                        "Preview".to_string()
                    } else {
                        trail.clone()
                    })
                    .typography(studio.text_style(TextTier::Body))
                    .color(stc.text)
                    .weight(FontWeight::SemiBold)
                    .truncate()
                    .build()
                    .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
                    spacer().into(),
                ];

                if proj.is_adaptive() {
                    detached_items.push(
                        Tooltip::new("Switch between Light and Dark mode for this Follow-OS theme")
                            .key("preview-appearance-pole")
                            .placement(OverlayAlignment::Bottom)
                            .trigger(
                                widgets::segmented_control_controlled(
                                    &["Light", "Dark"],
                                    Some(usize::from(dark)),
                                    clone!([self.dark_mode => dm], move |idx| dm.set(idx == 1)),
                                )
                                .key("preview-appearance-pole")
                                .label("Preview appearance")
                                .theme(&*studio)
                                .build(),
                            )
                            .build()
                            .no_shrink(),
                    );
                }

                detached_items.push(
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().refresh,
                        "Restart preview",
                    )
                    .tooltip("Restart preview")
                    .size(15.0)
                    .build()
                    .key("preview-detached-restart-btn")
                    .no_shrink()
                    .on_click(clone!([self => st], move || st.restart())),
                );
                detached_items.push(
                    View::new().key("preview-detached-sep").style(
                        Style::new()
                            .width(1.0)
                            .height(18.0)
                            .background(stc.border)
                            .flex_shrink(0.0),
                    ),
                );
                let dock_cb = on_window_toggle.clone();
                detached_items.push(
                    Tooltip::new("Dock Live Preview back into the main window")
                        .key("preview-dock-back-btn")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::button("Dock Back")
                                .icon(crate::icons::DOCK_BACK_ICON)
                                .variant(UiButtonVariant::Secondary)
                                .on_click(move || {
                                    if let Some(ref cb) = dock_cb {
                                        cb();
                                    }
                                })
                                .build()
                                .no_shrink(),
                        )
                        .build()
                        .no_shrink(),
                );
                let close_cb = on_detached_close.clone();
                detached_items.push(
                    widgets::icon_button(
                        lumina_ui::WidgetIcons::builtin().close,
                        "Close Live Preview window",
                    )
                    .tooltip("Close Live Preview window")
                    .size(15.0)
                    .build()
                    .key("preview-detached-close-btn")
                    .no_shrink()
                    .on_click(clone!([self => st], move || {
                        if let Some(ref cb) = close_cb {
                            cb();
                        } else {
                            st.close();
                        }
                    })),
                );
                return detached_items;
            }

            let back_tip = if can_pop {
                "Go back to previous screen (Esc)"
            } else {
                "At the starting screen"
            };
            let mut hud_items: Vec<View> = vec![
                Tooltip::new(back_tip)
                    .key("preview-back-tip")
                    .placement(OverlayAlignment::Bottom)
                    .trigger(
                        widgets::button("Back")
                            .icon(lumina_ui::WidgetIcons::builtin().arrow_left)
                            .variant(UiButtonVariant::Secondary)
                            .disabled(!can_pop)
                            .on_click(clone!([self.nav => nav], move || {
                                nav.back();
                            }))
                            .build()
                            .no_shrink(),
                    )
                    .build()
                    .no_shrink(),
                label(if trail.is_empty() {
                    "Preview".to_string()
                } else {
                    trail
                })
                .typography(studio.text_style(TextTier::Body))
                .color(stc.text)
                .weight(FontWeight::SemiBold)
                .truncate()
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
                label(format!(
                    "{}\u{00D7}{} \u{00B7} {} \u{00B7} Transition: {}",
                    artboard_w.round() as i32,
                    artboard_h.round() as i32,
                    proj.breakpoints.classify(artboard_w).label(),
                    proj.default_transition.short_label(),
                ))
                .typography(studio.text_style(TextTier::Caption))
                .color(stc.text_secondary)
                .build()
                .no_shrink(),
                spacer().into(),
            ];

            // Adaptive Light/Dark appearance toggle in Preview HUD
            if proj.is_adaptive() {
                hud_items.push(
                    Tooltip::new("Switch between Light and Dark mode for this Follow-OS theme")
                        .key("preview-appearance-pole")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::segmented_control_controlled(
                                &["Light", "Dark"],
                                Some(usize::from(dark)),
                                clone!([self.dark_mode => dm], move |idx| dm.set(idx == 1)),
                            )
                            .key("preview-appearance-pole")
                            .label("Preview appearance")
                            .theme(&*studio)
                            .build(),
                        )
                        .build(),
                );
            }

            // Live responsive viewport preset buttons + orientation flip (§1.10)
            {
                let mut vp_btns: Vec<View> = QUICK_SCREEN_PRESETS
                    .iter()
                    .map(|preset| {
                        let pw = preset.width;
                        let ph = preset.height;
                        let active = (artboard_w - pw).abs() < 1.0 && (artboard_h - ph).abs() < 1.0;
                        let preset_slug = preset.name.to_ascii_lowercase();
                        let preset_cls = proj.breakpoints.classify(pw).label();
                        let tip = format!(
                            "{} viewport ({}\u{00D7}{} \u{00B7} {preset_cls})",
                            preset.name,
                            pw.round() as i32,
                            ph.round() as i32
                        );
                        Tooltip::new(tip)
                            .key(format!("preview-vp-{preset_slug}"))
                            .placement(OverlayAlignment::Bottom)
                            .trigger(
                                widgets::button(preset.name)
                                    .key(format!("preview-vp-{preset_slug}"))
                                    .variant(UiButtonVariant::Ghost)
                                    .active(active)
                                    .on_click(clone!([self.viewport_size => vp_sig], move || {
                                        vp_sig.set((pw, ph))
                                    }))
                                    .build(),
                            )
                            .build()
                    })
                    .collect();
                let next_orient = if artboard_w > artboard_h {
                    "Portrait"
                } else {
                    "Landscape"
                };
                let flip_tip = format!(
                    "Rotate to {next_orient} ({}\u{00D7}{})",
                    artboard_h.round() as i32,
                    artboard_w.round() as i32
                );
                vp_btns.push(
                    widgets::icon_button(
                        crate::icons::ROTATE_ORIENTATION_ICON,
                        format!("Rotate viewport to {next_orient}"),
                    )
                    .tooltip(flip_tip)
                    .size(15.0)
                    .build()
                    .key("preview-vp-flip")
                    .on_click(
                        clone!([self.viewport_size => vp_flip], move || {
                            let (w, h) = vp_flip.get_untracked();
                            vp_flip.set((h, w));
                        }),
                    ),
                );
                hud_items.push(hstack(vp_btns).gap(Space::Px(2.0)).build().no_shrink());
                // Visual separator between viewport controls and preview session actions.
                hud_items.push(
                    View::new().key("preview-hud-sep").style(
                        Style::new()
                            .width(1.0)
                            .height(18.0)
                            .background(stc.border)
                            .flex_shrink(0.0),
                    ),
                );
            }

            let active_overlays_for_val = self.overlay_stack.get();
            let validation_target_idx = active_overlays_for_val
                .last()
                .map(|ov| ov.screen_idx)
                .unwrap_or(current_idx);
            let current_has_validation = proj
                .screens
                .get(validation_target_idx)
                .is_some_and(|s| subtree_has_validation(&proj, &s.root, &active_node_states));

            if current_has_validation {
                hud_items.push(
                    Tooltip::new("Run validation rules on all fields in the current screen")
                        .key("preview-validate-tip")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::button("Validate Form")
                                .variant(UiButtonVariant::Secondary)
                                .on_click(clone!([self => st], move || {
                                    let (ok, errors) = st.validate_current_screen();
                                    if ok {
                                        st.toasts.success("All fields are valid");
                                    } else {
                                        st.toasts.error(format!(
                                            "{errors} validation error{} found",
                                            if errors == 1 { "" } else { "s" }
                                        ));
                                    }
                                }))
                                .build(),
                        )
                        .build(),
                );
            }

            if !proj.keyboard_shortcuts.is_empty() {
                let count = proj.keyboard_shortcuts.len();
                let sc_tip = crate::keybindings::tooltip_with_shortcut(
                    "Show app keyboard shortcuts",
                    &self.actions,
                    crate::keybindings::APP_KEYBOARD_DIRECTORY,
                );
                hud_items.push(
                    Tooltip::new(sc_tip)
                        .key("preview-shortcuts-btn")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::button(format!("Shortcuts ({count})"))
                                .variant(UiButtonVariant::Secondary)
                                .build()
                                .key("preview-shortcuts-btn")
                                .on_click(clone!([self.shortcut_overlay_visible => vis], move || {
                                    vis.set(!vis.get_untracked());
                                })),
                        )
                        .build(),
                );
            }

            if self.edge_replay.borrow().is_some() {
                hud_items.push(
                    Tooltip::new("Replay the previewed screen transition")
                        .key("preview-replay-tip")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::button("Replay Transition")
                                .icon(lumina_ui::WidgetIcons::builtin().refresh)
                                .variant(UiButtonVariant::Secondary)
                                .on_click(clone!([self => st], move || st.replay_edge()))
                                .build(),
                        )
                        .build(),
                );
            }

            // Accessibility Simulation toggle button in Preview HUD (§4.3)
            {
                let sim_bar_open = self.sim_bar_open.get();
                let sim_any = sim.is_any_active();
                let btn_label = if sim_any {
                    format!("Accessibility \u{00B7} {}", sim.active_summary())
                } else {
                    "Accessibility".to_string()
                };
                let sim_tip = crate::keybindings::tooltip_with_shortcut(
                    "Toggle Accessibility & Color Vision simulation bar",
                    &self.actions,
                    crate::keybindings::VIEW_CYCLE_COLOR_VISION,
                );
                hud_items.push(
                    Tooltip::new(sim_tip)
                        .key("preview-a11y-sim-tip")
                        .placement(OverlayAlignment::Bottom)
                        .trigger(
                            widgets::button(btn_label)
                                .key("preview-a11y-sim-btn")
                                .variant(UiButtonVariant::Secondary)
                                .active(sim_any || sim_bar_open)
                                .on_click(clone!([self.sim_bar_open => open_sig], move || {
                                    open_sig.set(!open_sig.get_untracked());
                                }))
                                .build(),
                        )
                        .build(),
                );
            }

            hud_items.push(
                Tooltip::new("Reset navigation stack, form inputs, overlays, and widget states")
                    .key("preview-restart-tip")
                    .placement(OverlayAlignment::Bottom)
                    .trigger(
                        widgets::button("Restart")
                            .variant(UiButtonVariant::Ghost)
                            .on_click(clone!([self => st], move || st.restart()))
                            .build()
                            .no_shrink(),
                    )
                    .build()
                    .no_shrink(),
            );
            #[cfg(not(target_arch = "wasm32"))]
            {
                let pop_cb = on_window_toggle.clone();
                hud_items.push(
                    widgets::icon_button(crate::icons::POP_OUT_ICON, "Pop out Live Preview")
                        .tooltip("Open Live Preview in a separate window")
                        .size(15.0)
                        .build()
                        .key("preview-pop-out-btn")
                        .no_shrink()
                        .on_click(move || {
                            if let Some(ref cb) = pop_cb {
                                cb();
                            }
                        }),
                );
            }
            let exit_tip = crate::keybindings::tooltip_with_shortcut(
                "Return to design workspace",
                &self.actions,
                crate::keybindings::CANVAS_PREVIEW,
            );
            hud_items.push(
                Tooltip::new(exit_tip)
                    .key("preview-exit-tip")
                    .placement(OverlayAlignment::Bottom)
                    .trigger(
                        widgets::button("Exit Preview")
                            .variant(UiButtonVariant::Secondary)
                            .on_click(clone!([self => st], move || st.close()))
                            .build()
                            .no_shrink(),
                    )
                    .build()
                    .no_shrink(),
            );
            hud_items
        });

        let hud_pad_left = {
            #[cfg(target_os = "macos")]
            {
                if detached_chrome && proj.window_chrome.unified_titlebar {
                    let [ix, _] = proj.window_chrome.effective_traffic_light_inset();
                    (ix + 68.0).max(76.0)
                } else {
                    12.0
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = detached_chrome;
                12.0
            }
        };
        let hud = View::new()
            .key("preview-hud")
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .height(HUD_H)
                    .flex_shrink(0.0)
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_edges(
                        Space::Px(0.0),
                        Space::Px(12.0),
                        Space::Px(0.0),
                        Space::Px(hud_pad_left),
                    )
                    .background(stc.surface),
            )
            .role(Role::Toolbar)
            .label("Preview controls")
            .children(hud_items);

        // ── Real NavigationStack inside the bounded Artboard Frame ──────
        let nav_stack = {
            let screen_names: Vec<String> = proj.screens.iter().map(|s| s.name.clone()).collect();
            let nav_transition = if sim.reduced_motion {
                NavTransition::None
            } else {
                proj.default_transition.to_nav_transition()
            };
            NavigationStack::new(&self.nav)
                .clip_to_bounds(true)
                .transition(nav_transition)
                .destination(clone!([self => preview_state], move |&route_idx, _scope| {
                    let live_proj = preview_state.project.get();
                    let live_dark = preview_state.dark_mode.get();
                    let live_sim = preview_state.simulation.get();
                    let live_theme = resolve_simulated_theme(&live_proj, live_dark, &live_sim);
                    let live_scheme = live_proj.color_scheme_for_preview(live_dark);
                    let screen_bg = if live_proj.is_primary_window_transparent() {
                        Color::TRANSPARENT
                    } else {
                        live_theme.colors().background
                    };
                    let Some(screen) = live_proj.screens.get(route_idx) else {
                        return View::new().style(Style::new().fill().background(screen_bg));
                    };
                    let screen_bg = if screen.presentation.is_transparent_window() {
                        Color::TRANSPARENT
                    } else {
                        screen_bg
                    };
                    let body = preview_state.render_interactive_node(
                        &screen.root,
                        true,
                        &live_proj,
                        &*live_theme,
                        live_scheme,
                    );
                    View::new()
                        .style(
                            Style::new()
                                .column()
                                .fill()
                                .background(screen_bg)
                                .overflow(Overflow::Hidden),
                        )
                        .child(body)
                }))
                .screen_label(move |&route_idx| {
                    screen_names
                        .get(route_idx)
                        .cloned()
                        .unwrap_or_else(|| "Screen".to_string())
                })
                .build()
        };

        // If launched via Flow view's "Preview Transition", fire the edge once
        // the source screen has committed so the real transition animates.
        if self.pending_edge_fire.replace(false)
            && let Some(replay) = *self.edge_replay.borrow()
        {
            lumina_ui::register_post_build(clone!([self.nav => nav], move |_| {
                apply_nav_op(
                    &nav,
                    replay.target_idx,
                    replay.mode,
                    Some(replay.transition),
                );
            }));
        }

        let current_is_transparent = proj.is_primary_window_transparent()
            || proj
                .screens
                .get(current_idx)
                .is_some_and(|s| s.presentation.is_transparent_window());
        let mut frame_style = Style::new()
            .width(artboard_w)
            .height(artboard_h)
            .corner_radius(Radius::Px(10.0))
            .border(1.0, stc.border)
            .overflow(Overflow::Hidden)
            .background(if current_is_transparent {
                Color::TRANSPARENT
            } else {
                app_theme.colors().background
            });
        frame_style.max_width = Dimension::Percent(96.0);
        frame_style.max_height = Dimension::Percent(94.0);
        if let Some(chain) = sim.color_vision.to_filter_chain() {
            frame_style = frame_style.filter(chain);
        }

        let active_overlays = self.overlay_stack.get();
        let overlay_host = self.build_overlay_stack_layer(
            &active_overlays,
            &proj,
            artboard_w,
            artboard_h,
            &*app_theme,
            app_scheme,
        );

        let active_route_uses_shell = proj
            .screens
            .get(current_idx)
            .is_some_and(|s| !s.is_shell && !s.is_overlay() && s.use_shell);
        let root_content = if active_route_uses_shell
            && let Some(shell) = proj.shell_screen()
            && shell.has_route_outlet()
        {
            let outlet_slot = std::cell::RefCell::new(Some(nav_stack));
            self.render_interactive_node_scoped(
                &shell.root,
                true,
                false,
                &proj,
                &*app_theme,
                app_scheme,
                None,
                Some(&outlet_slot),
            )
        } else {
            nav_stack
        };

        let mut frame_children = Vec::with_capacity(if current_is_transparent { 3 } else { 2 });
        if current_is_transparent {
            frame_children.push(crate::canvas::build_transparent_checkerboard(
                artboard_w,
                artboard_h,
                app_scheme == lumina::ColorScheme::Dark,
            ));
        }
        frame_children.push(root_content);
        frame_children.push(overlay_host);
        // Keyboard-only pointer shield while Screen Reader simulation is active (§4.3).
        if sim.screen_reader {
            frame_children.push(
                View::new()
                    .key("preview-sr-pointer-shield")
                    .style(
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .width_percent(100.0)
                            .height_percent(100.0)
                            .z_index(45.0)
                            .background(Color::TRANSPARENT)
                            .pointer_events(true),
                    )
                    .on_pointer_down(clone!([self => st_shield], move |_| {
                        let back_tab = lumina::Shortcut::new(
                            lumina::Modifier::Shift,
                            lumina::Key::Tab,
                        )
                        .display();
                        st_shield.toasts.info(format!(
                            "Screen Reader mode is keyboard-only \u{2014} use Tab, {back_tab}, Arrows, Enter/Space, or Esc"
                        ));
                        EventResult::Consume
                    })),
            );
        }

        let theme_transition = if sim.reduced_motion {
            lumina::Transition::INSTANT
        } else {
            app_theme.motion_profile().transition()
        };
        let artboard_frame = View::new()
            .key("preview-artboard")
            .style(frame_style)
            .style_transition(theme_transition)
            .role(Role::Group)
            .label("Preview artboard")
            .children(frame_children);

        // Mount the state switcher out-of-flow and reserve a fixed top band
        // whenever any screen in the project has states so navigating between
        // stateful and stateless screens never shifts the artboard.
        let project_has_states = proj.screens.iter().any(|s| subtree_has_states(&s.root))
            || proj.components.iter().any(|c| subtree_has_states(&c.root));
        let state_source_idx = active_overlays
            .last()
            .map(|o| o.screen_idx)
            .unwrap_or(current_idx);
        let state_bar = proj.screens.get(state_source_idx).and_then(|s| {
            self.build_preview_state_bar(&proj, &s.root, &active_node_states, &*studio)
        });

        let mut stage_children = Vec::with_capacity(3);
        stage_children.push(artboard_frame);
        if sim.screen_reader {
            stage_children.push(self.build_screen_reader_caption_bar(&*studio));
        }
        if let Some(bar) = state_bar {
            stage_children.push(
                View::new()
                    .key("preview-state-bar-host")
                    .style(
                        Style::new()
                            .absolute()
                            .top(8.0)
                            .left(0.0)
                            .width_percent(100.0)
                            .row()
                            .justify(lumina::JustifyContent::Center)
                            .z_index(15.0)
                            .pointer_events_none(),
                    )
                    .child(bar),
            );
        }
        if let Some(floating_layer) =
            self.build_floating_windows_layer(&proj, &*app_theme, app_scheme, &*studio)
        {
            stage_children.push(floating_layer);
        }

        let stage_top_pad = if project_has_states {
            Space::Px(56.0)
        } else {
            Space::Lg
        };
        let stage = View::new()
            .key("preview-stage")
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .center()
                    .gap(Space::Sm)
                    .padding_edges(stage_top_pad, Space::Lg, Space::Lg, Space::Lg)
                    .background(stc.background)
                    .overflow(Overflow::Hidden),
            )
            .children(stage_children);

        let mut root_children = vec![
            hud,
            View::new().key("preview-sep").style(
                Style::new()
                    .width_percent(100.0)
                    .height(1.0)
                    .flex_shrink(0.0)
                    .background(stc.border),
            ),
        ];
        if self.sim_bar_open.get() || sim.is_any_active() {
            root_children.push(self.build_simulation_toolbar(sim, &*studio));
            root_children.push(
                View::new().key("preview-sim-sep").style(
                    Style::new()
                        .width_percent(100.0)
                        .height(1.0)
                        .flex_shrink(0.0)
                        .background(stc.border),
                ),
            );
        }
        root_children.push(stage);

        let root = View::new()
            .style(
                Style::new()
                    .column()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .background(stc.background),
            )
            .children(root_children);

        root.modal(
            &self.guard_visible,
            clone!([app_theme => guard_theme, self => st_for_guard], move || {
                let Some(active) = st_for_guard.active_guard.get() else {
                    return View::new();
                };
                let g = &active.guard;
                match g.variant {
                    GuardVariant::Confirm => {
                        let mut d = confirm_dialog(&g.title, &g.message)
                            .theme(&*guard_theme)
                            .danger(g.destructive);
                        if let Some(ref lbl) = g.confirm_label {
                            d = d.confirm_label(lbl);
                        }
                        if let Some(ref lbl) = g.cancel_label {
                            d = d.cancel_label(lbl);
                        }
                        d.on_confirm(clone!([st_for_guard => st], move || {
                            st.confirm_active_guard()
                        }))
                        .on_cancel(clone!([st_for_guard => st], move || {
                            st.cancel_active_guard()
                        }))
                        .build()
                    }
                    GuardVariant::Alert => {
                        let mut d = alert_dialog(&g.title, &g.message).theme(&*guard_theme);
                        if let Some(ref lbl) = g.confirm_label {
                            d = d.ok_label(lbl);
                        }
                        d.on_confirm(clone!([st_for_guard => st], move || {
                            st.confirm_active_guard()
                        }))
                        .build()
                    }
                }
            }),
        )
        .modal(
            &self.shortcut_overlay_visible,
            clone!([proj.keyboard_shortcuts => shortcuts_for_overlay], move || {
                let mut reg = ShortcutRegistry::new();
                for sc in &shortcuts_for_overlay {
                    if let Some(lumina_sc) = sc.to_lumina_shortcut() {
                        reg.register(lumina_sc, sc.event.clone());
                    }
                }
                shortcut_overlay(&reg)
                    .title("App Keyboard Shortcuts")
                    .build()
            }),
        )
        .toasts(&self.toasts)
    }

    // =========================================================================
    // Interactive Widget Rendering
    // =========================================================================

    fn fire_action(&self, action: &EventAction) {
        self.fire_action_with_window_close(action, None);
    }

    fn fire_action_with_window_close(
        &self,
        action: &EventAction,
        close_window: Option<&Rc<dyn Fn()>>,
    ) {
        match action {
            EventAction::NavigateTo {
                screen,
                mode,
                transition,
            } => {
                self.trigger_nav(screen, *mode, *transition);
            }
            EventAction::NavigateBack => {
                if let Some(close_fn) = close_window {
                    close_fn();
                } else {
                    self.nav.back();
                }
            }
            EventAction::PresentOverlay {
                screen,
                presentation,
            } => {
                self.present_overlay(screen, presentation.as_ref());
            }
            EventAction::DismissOverlay => {
                if let Some(close_fn) = close_window {
                    close_fn();
                } else {
                    self.dismiss_top_overlay();
                }
            }
            EventAction::Handler { name, .. } => {
                self.fire_named_event(name);
            }
            EventAction::ToggleColorScheme => {
                if self.project.get_untracked().is_adaptive() {
                    let next = !self.dark_mode.get_untracked();
                    self.dark_mode.set(next);
                }
            }
            EventAction::ComponentEvent { .. } => {}
        }
    }

    /// Builds the secondary Accessibility Simulation toolbar strip below the
    /// Preview HUD (§4.3: Screen Reader, Reduced Motion, High Contrast, 200%
    /// Large Text, and Color Vision Deficiency simulation).
    fn build_simulation_toolbar(&self, sim: AccessibilitySimulation, studio: &dyn Theme) -> View {
        with_control_size(ControlSize::Small, || {
            self.build_simulation_toolbar_inner(sim, studio)
        })
    }

    fn build_simulation_toolbar_inner(
        &self,
        sim: AccessibilitySimulation,
        studio: &dyn Theme,
    ) -> View {
        let stc = studio.colors();
        let caption = studio.text_style(TextTier::Caption);
        let (chip_active_bg, chip_active_fg) =
            crate::theme::accent_pill(stc.primary, stc.surface, 0.18);
        let (chip_active_hover_bg, _) = crate::theme::accent_pill(stc.primary, stc.surface, 0.24);
        let chip_active_border = chip_active_fg.with_alpha(0.65);

        let make_chip = |key: &'static str,
                         text: &'static str,
                         tip: &'static str,
                         active: bool,
                         disabled: bool,
                         on_toggle: Box<dyn Fn() + 'static>|
         -> View {
            let effective_active = active && !disabled;
            let bg = if effective_active {
                chip_active_bg
            } else {
                stc.surface_elevated
            };
            let border = if effective_active {
                chip_active_border
            } else {
                stc.border
            };
            let fg = if disabled {
                stc.text_tertiary
            } else if effective_active {
                chip_active_fg
            } else {
                stc.text
            };
            let mut chip = View::new()
                .key(key)
                .role(Role::Button)
                .label(text)
                .a11y_checked(effective_active)
                .style(
                    Style::new()
                        .height(24.0)
                        .padding_vh(Space::Px(0.0), Space::Px(9.0))
                        .background(bg)
                        .border(1.0, border)
                        .corner_radius(Radius::Full)
                        .row()
                        .align(AlignItems::Center)
                        .gap(Space::Px(5.0))
                        .cursor(if disabled {
                            CursorStyle::Default
                        } else {
                            CursorStyle::Pointer
                        })
                        .opacity(if disabled { 0.6 } else { 1.0 })
                        .flex_shrink(0.0),
                )
                .focused_style(StyleOverride::new().border(1.0, stc.focus_ring))
                .children(vec![
                    View::new().style(
                        Style::new()
                            .size(6.0, 6.0)
                            .corner_radius(Radius::Full)
                            .background(if effective_active {
                                chip_active_fg
                            } else {
                                stc.text_tertiary
                            })
                            .pointer_events_none(),
                    ),
                    label(text)
                        .typography(caption)
                        .color(fg)
                        .weight(if effective_active {
                            FontWeight::SemiBold
                        } else {
                            FontWeight::Medium
                        })
                        .build()
                        .with_style(|s| s.pointer_events_none()),
                ]);
            if !disabled {
                chip = chip
                    .focusable(true)
                    .hover_style(StyleOverride::new().background(if effective_active {
                        chip_active_hover_bg
                    } else {
                        stc.hover_on(stc.surface_elevated)
                    }))
                    .on_click(on_toggle);
            }
            Tooltip::new(tip)
                .key(format!("{key}-tip"))
                .placement(OverlayAlignment::Bottom)
                .trigger(chip)
                .build()
        };

        let cvd_idx = ColorVisionMode::ALL
            .iter()
            .position(|m| *m == sim.color_vision)
            .unwrap_or(0);
        let cvd_labels: Vec<&str> = ColorVisionMode::ALL
            .iter()
            .map(|m| m.short_label())
            .collect();
        let hc_mode = self.project.get().high_contrast_mode;
        let hc_off = hc_mode == crate::description::HighContrastMode::Off;

        let scale_preset = sim.effective_text_scale();
        let scale_state = self
            .widget_state
            .select_index("__preview_sim_text_scale__", scale_preset.index());
        let scale_opts: Vec<SelectOption> = TextScalePreset::ALL
            .iter()
            .copied()
            .map(|preset| {
                select_option(preset.label()).on_select(clone!([self => st], move || {
                    let mut next = st.simulation.get_untracked();
                    next.set_text_scale(preset);
                    st.set_simulation(next);
                }))
            })
            .collect();
        let accent_state = self
            .widget_state
            .select_index("__preview_sim_accent__", sim.system_accent.index());
        let accent_opts: Vec<SelectOption> = SystemAccentPreset::ALL
            .iter()
            .copied()
            .map(|preset| {
                select_option(preset.label()).on_select(clone!([self => st], move || {
                    let mut next = st.simulation.get_untracked();
                    next.system_accent = preset;
                    st.set_simulation(next);
                }))
            })
            .collect();

        let mut items = vec![
            label("Accessibility Simulation")
                .typography(caption)
                .color(stc.text_secondary)
                .weight(FontWeight::SemiBold)
                .build()
                .no_shrink(),
            make_chip(
                "preview-sim-screen-reader",
                "Screen Reader",
                "Simulate keyboard-only screen reader navigation and spoken announcements",
                sim.screen_reader,
                false,
                Box::new(clone!([self => st], move || {
                    let mut next = st.simulation.get_untracked();
                    next.screen_reader = !next.screen_reader;
                    st.set_simulation(next);
                })),
            ),
            make_chip(
                "preview-sim-reduced-motion",
                "Reduced Motion",
                "Replace animated transitions and spinners with instant/static equivalents",
                sim.reduced_motion,
                false,
                Box::new(clone!([self => st], move || {
                    let mut next = st.simulation.get_untracked();
                    next.reduced_motion = !next.reduced_motion;
                    st.set_simulation(next);
                })),
            ),
            make_chip(
                "preview-sim-high-contrast",
                match hc_mode {
                    crate::description::HighContrastMode::BuiltIn => "High Contrast",
                    crate::description::HighContrastMode::Custom => "High Contrast (Custom)",
                    crate::description::HighContrastMode::Off => "High Contrast (Off)",
                },
                if hc_off {
                    "High Contrast is set to Off in Theme workspace — switch to Built-in or Custom to simulate"
                } else {
                    "Simulate OS High Contrast theme"
                },
                sim.high_contrast,
                hc_off,
                Box::new(clone!([self => st], move || {
                    let mut next = st.simulation.get_untracked();
                    next.high_contrast = !next.high_contrast;
                    st.set_simulation(next);
                })),
            ),
            label("Text")
                .typography(caption)
                .color(stc.text_secondary)
                .build()
                .no_shrink(),
            select_items_with_state(&scale_opts, &scale_state)
                .in_toolbar()
                .theme(studio)
                .build()
                .key("preview-sim-text-scale")
                .with_style(|s| s.width(74.0).flex_shrink(0.0)),
            label("Accent")
                .typography(caption)
                .color(stc.text_secondary)
                .build()
                .no_shrink(),
            select_items_with_state(&accent_opts, &accent_state)
                .in_toolbar()
                .theme(studio)
                .build()
                .key("preview-sim-accent")
                .with_style(|s| s.width(120.0).flex_shrink(0.0)),
            View::new().style(
                Style::new()
                    .width(1.0)
                    .height(16.0)
                    .background(stc.border)
                    .flex_shrink(0.0),
            ),
            label("Vision")
                .typography(caption)
                .color(stc.text_secondary)
                .build()
                .no_shrink(),
            widgets::segmented_control_controlled(
                &cvd_labels,
                Some(cvd_idx),
                clone!([self => st], move |idx| {
                    let mut next = st.simulation.get_untracked();
                    next.color_vision = ColorVisionMode::ALL
                        .get(idx)
                        .copied()
                        .unwrap_or(ColorVisionMode::Normal);
                    st.set_simulation(next);
                }),
            )
            .key("preview-sim-cvd")
            .label("Color vision simulation")
            .theme(studio)
            .build(),
            spacer().into(),
        ];

        if sim.is_any_active() {
            items.push(
                widgets::button("Reset")
                    .key("preview-sim-reset")
                    .variant(UiButtonVariant::Ghost)
                    .on_click(clone!([self => st], move || {
                        st.set_simulation(AccessibilitySimulation::default());
                    }))
                    .build(),
            );
        }

        View::new()
            .key("preview-a11y-sim-bar")
            .role(Role::Toolbar)
            .label("Accessibility simulation controls")
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .height(36.0)
                    .flex_shrink(0.0)
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_vh(Space::Px(0.0), Space::Px(12.0))
                    .background(stc.surface),
            )
            .children(items)
    }

    /// Builds the VoiceOver-style Screen Reader caption panel anchored below
    /// the Preview artboard when Screen Reader simulation is active (§4.3).
    fn build_screen_reader_caption_bar(&self, studio: &dyn Theme) -> View {
        let stc = studio.colors();
        let caption = studio.text_style(TextTier::Caption);
        let body = studio.text_style(TextTier::Body);
        let current = self.sr_current.get();
        let log = self.sr_log.get();
        let log_open = self.sr_log_open.get();
        let sim = self.simulation.get();

        let bar_bg = stc.surface_elevated;
        let btn_surface = stc.surface;
        let bar_border = stc.border;
        let bar_text = stc.text;
        let bar_muted = stc.text_secondary;
        let accent = crate::theme::accent_ink(stc.primary, bar_bg);
        let warn = stc.error;
        let badge_bg = if current
            .as_ref()
            .is_some_and(|a| a.missing_label || a.missing_role)
        {
            warn
        } else {
            stc.primary
        };
        let badge_fg = lumina_ui::best_ink(badge_bg);

        let spoken_text = current.as_ref().map(|a| a.spoken.as_str()).unwrap_or(
            "Press Tab or Arrow keys to navigate focusable elements, Enter/Space to activate",
        );
        let needs_warn = current
            .as_ref()
            .is_some_and(|a| a.missing_label || a.missing_role);

        let make_sr_btn = |key: &'static str,
                           text: String,
                           leading_icon: Option<widgets::IconSource>,
                           trailing_icon: Option<widgets::IconSource>,
                           tip: &'static str,
                           active: bool,
                           on_click: Box<dyn Fn() + 'static>|
         -> View {
            let mut row_items: Vec<View> = Vec::new();
            let fg = if active { accent } else { bar_text };
            if let Some(src) = leading_icon {
                row_items.push(
                    widgets::icon(src)
                        .size(11.0)
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                );
            }
            row_items.push(
                label(&text)
                    .typography(caption)
                    .color(fg)
                    .weight(FontWeight::Medium)
                    .build()
                    .with_style(|s| s.pointer_events_none()),
            );
            if let Some(src) = trailing_icon {
                row_items.push(
                    widgets::icon(src)
                        .size(11.0)
                        .color(fg)
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                );
            }
            let btn = View::new()
                .key(key)
                .role(Role::Button)
                .label(text)
                .focusable(true)
                .style(
                    Style::new()
                        .row()
                        .align(AlignItems::Center)
                        .gap(Space::Xs)
                        .height(22.0)
                        .padding_vh(Space::Px(0.0), Space::Px(8.0))
                        .background(if active {
                            stc.primary.with_alpha(0.18)
                        } else {
                            btn_surface
                        })
                        .border(
                            1.0,
                            if active {
                                accent.with_alpha(0.7)
                            } else {
                                bar_border
                            },
                        )
                        .corner_radius(Radius::Px(4.0))
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0),
                )
                .hover_style(StyleOverride::new().background(stc.hover_on(btn_surface)))
                .focused_style(StyleOverride::new().border(1.0, stc.focus_ring))
                .children(row_items)
                .on_click(on_click);
            Tooltip::new(tip).trigger(btn).build().no_shrink()
        };

        let icons = lumina_ui::WidgetIcons::builtin();
        let mut badge_items: Vec<View> = vec![
            label("SCREEN READER")
                .typography(caption)
                .color(badge_fg)
                .weight(FontWeight::Bold)
                .build(),
        ];
        if needs_warn {
            badge_items.push(
                widgets::icon(icons.warning)
                    .size(11.0)
                    .color(badge_fg)
                    .build(),
            );
        }

        let header_row = View::new()
            .style(
                Style::new()
                    .row()
                    .width_percent(100.0)
                    .align(AlignItems::Center)
                    .gap(Space::Sm),
            )
            .children(vec![
                View::new()
                    .style(
                        Style::new()
                            .row()
                            .align(AlignItems::Center)
                            .gap(Space::Xs)
                            .height(18.0)
                            .padding_vh(Space::Px(0.0), Space::Px(6.0))
                            .background(badge_bg)
                            .corner_radius(Radius::Px(4.0))
                            .flex_shrink(0.0),
                    )
                    .children(badge_items),
                label({
                    let back_tab =
                        lumina::Shortcut::new(lumina::Modifier::Shift, lumina::Key::Tab).display();
                    format!("Keyboard-only \u{00B7} Tab / {back_tab} / Arrows / Enter / Esc")
                })
                .typography(caption)
                .color(bar_muted)
                .build()
                .with_style(|s| s.flex_shrink(1.0).min_width(0.0)),
                spacer().into(),
                make_sr_btn(
                    "preview-sr-prev",
                    "Prev".to_string(),
                    Some(icons.arrow_left),
                    None,
                    "Move screen reader cursor to previous element",
                    false,
                    Box::new(clone!([self => st], move || st.sr_step(true))),
                ),
                make_sr_btn(
                    "preview-sr-next",
                    "Next".to_string(),
                    None,
                    Some(icons.arrow_right),
                    "Move screen reader cursor to next element",
                    false,
                    Box::new(clone!([self => st], move || st.sr_step(false))),
                ),
                make_sr_btn(
                    "preview-sr-activate",
                    "Activate".to_string(),
                    None,
                    Some(icons.play),
                    "Activate the currently focused element",
                    false,
                    Box::new(clone!([self => st], move || {
                        st.sr_activate_current();
                    })),
                ),
                make_sr_btn(
                    "preview-sr-audio",
                    if sim.screen_reader_audio {
                        "Audio: On".to_string()
                    } else {
                        "Audio: Off".to_string()
                    },
                    None,
                    None,
                    "Toggle spoken audio feedback during screen reader navigation",
                    sim.screen_reader_audio,
                    Box::new(clone!([self => st], move || {
                        let mut next = st.simulation.get_untracked();
                        next.screen_reader_audio = !next.screen_reader_audio;
                        st.set_simulation(next);
                    })),
                ),
                make_sr_btn(
                    "preview-sr-log-toggle",
                    format!("Log ({})", log.len()),
                    None,
                    None,
                    "Show or hide recent screen reader announcements",
                    log_open,
                    Box::new(clone!([self.sr_log_open => log_sig], move || {
                        log_sig.set(!log_sig.get_untracked());
                    })),
                ),
            ]);

        let mut panel_children = vec![
            header_row,
            label(format!("\"{spoken_text}\""))
                .typography(body)
                .color(if needs_warn { warn } else { bar_text })
                .weight(FontWeight::SemiBold)
                .build(),
        ];

        if log_open && !log.is_empty() {
            let log_rows: Vec<View> = log
                .iter()
                .rev()
                .take(6)
                .map(|line| {
                    hstack(vec![
                        View::new().style(
                            Style::new()
                                .size(4.0, 4.0)
                                .corner_radius(Radius::Full)
                                .background(bar_muted)
                                .flex_shrink(0.0),
                        ),
                        label(line)
                            .typography(caption)
                            .color(bar_muted)
                            .truncate()
                            .build()
                            .flex_fill(),
                    ])
                    .gap(Space::Xs)
                    .align(AlignItems::Center)
                    .build()
                })
                .collect();
            panel_children.push(
                View::new()
                    .key("preview-sr-log-list")
                    .style(
                        Style::new()
                            .column()
                            .width_percent(100.0)
                            .gap(Space::Px(2.0))
                            .padding_top(Space::Xs)
                            .border_top(1.0, bar_border),
                    )
                    .children(log_rows),
            );
        }

        let mut bar_style = Style::new()
            .column()
            .width_percent(100.0)
            .gap(Space::Px(6.0))
            .padding_vh(Space::Px(8.0), Space::Px(12.0))
            .background(bar_bg)
            .border(
                1.0,
                if needs_warn {
                    warn
                } else {
                    accent.with_alpha(0.65)
                },
            )
            .corner_radius(Radius::Lg)
            .flex_shrink(0.0);
        bar_style.max_width = Dimension::Px(780.0);

        View::new()
            .key("preview-sr-caption-bar")
            .role(Role::Status)
            .label("Screen reader announcement preview")
            .style(bar_style)
            .children(panel_children)
    }

    /// Renders the artboard-scoped preview overlay stack with spring transitions,
    /// backdrop-tap dismiss, and Sheet/Drawer swipe-to-dismiss gestures (§1.14).
    fn build_overlay_stack_layer(
        &self,
        overlays: &[ActivePreviewOverlay],
        proj: &Project,
        artboard_w: f32,
        artboard_h: f32,
        app_theme: &dyn Theme,
        app_scheme: ColorScheme,
    ) -> View {
        // Lift above underlying screen text and built-in widget chrome (e.g.
        // scrollbars at z=10) so overlay scrims and cards occlude page text.
        let mut host_style = Style::new()
            .absolute()
            .left(0.0)
            .top(0.0)
            .width_percent(100.0)
            .height_percent(100.0)
            .z_index(20.0)
            .overflow(Overflow::Hidden);
        if overlays.is_empty() {
            host_style = host_style.pointer_events_none();
        }

        let border_col = app_theme.colors().border;

        let reduced_motion = self.simulation.get_untracked().reduced_motion;
        let mut host_children = Vec::with_capacity(overlays.len() * 2);
        for (stack_idx, ov) in overlays.iter().enumerate() {
            let Some(screen) = proj.screens.get(ov.screen_idx) else {
                continue;
            };
            let root_owns_surface = widget_render::node_supplies_own_surface(&screen.root);
            let root_owns_drawer_surface =
                widget_render::node_supplies_full_height_surface(&screen.root);
            let body = self.render_interactive_node_scoped(
                &screen.root,
                true,
                ov.presentation.uses_elevated_panel(),
                proj,
                app_theme,
                app_scheme,
                None,
                None,
            );
            let ov_id = ov.id;
            let base_z = (stack_idx as f32) * 20.0;
            let dismiss_on_backdrop = ov.dismiss_on_backdrop;
            let scrim_alpha = ov.presentation.backdrop_scrim_alpha();

            // Scrim and dialog layer are direct siblings of `preview-overlay-host`
            // (the `animate_children` container) so the scrim cross-fades in place
            // while each presentation style drives its own card/sheet/drawer motion.
            let scrim = View::new()
                .key(format!("preview-ov-scrim-{ov_id}"))
                .style(
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width_percent(100.0)
                        .height_percent(100.0)
                        .z_index(base_z + 1.0)
                        .background(Color::BLACK.with_alpha(scrim_alpha)),
                )
                .transition_in(ViewTransition::fade())
                .transition_out(ViewTransition::fade())
                .on_click_event(clone!([self => st], move |_| {
                    if dismiss_on_backdrop {
                        st.dismiss_overlay_by_id(ov_id);
                    }
                    EventResult::Consume
                }));

            let (layer_style, presented_card, enter_transition, exit_transition) = match &ov
                .presentation
            {
                ScreenPresentation::Modal {
                    max_width,
                    max_height,
                } => {
                    // Mirror `lumina_ui::StandardResolver::resolve_presentation`:
                    // optional caps clamp to the artboard; `None` gives the
                    // root the full artboard bounds with no hidden 420px cap.
                    let root_style = screen
                        .root
                        .effective_style(proj.breakpoints.classify(artboard_w));
                    let avail_w = max_width.map(|w| w.min(artboard_w)).unwrap_or(artboard_w);
                    let avail_h = max_height.map(|h| h.min(artboard_h)).unwrap_or(artboard_h);
                    let mut card_style = Style::new()
                        .column()
                        .max_width(avail_w)
                        .max_height(avail_h)
                        .pointer_events(true);
                    if matches!(root_style.width, Some(Dimension::Percent(_))) {
                        card_style = card_style.width(avail_w);
                    }
                    if matches!(root_style.height, Some(Dimension::Percent(_))) {
                        card_style = card_style.height(avail_h);
                    }
                    if !root_owns_surface {
                        card_style =
                            widget_render::apply_overlay_surface(card_style, app_theme, Some(12.0))
                                .overflow(Overflow::Hidden);
                    }
                    let card = View::new()
                        .key(format!("preview-ov-card-{ov_id}"))
                        .style(card_style)
                        .child(body);
                    (
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .width_percent(100.0)
                            .height_percent(100.0)
                            .z_index(base_z + 2.0)
                            .center()
                            .pointer_events_none(),
                        card,
                        ViewTransition::modal(0.97, 0.4),
                        ViewTransition::scale_and_fade(0.97),
                    )
                }

                ScreenPresentation::Sheet { detent, grabber } => {
                    let sheet_h = detent
                        .map(|d| d.resolve(artboard_h))
                        .unwrap_or(0.5 * artboard_h)
                        .clamp(80.0, artboard_h);
                    let mut children = Vec::with_capacity(2);
                    if *grabber {
                        let pill = View::new().style(
                            Style::new()
                                .width(36.0)
                                .height(4.0)
                                .corner_radius(Radius::Px(2.0))
                                .background(border_col),
                        );
                        children.push(
                            View::new()
                                .style(
                                    Style::new()
                                        .width_percent(100.0)
                                        .height(20.0)
                                        .flex_shrink(0.0)
                                        .center(),
                                )
                                .child(pill),
                        );
                    }
                    children.push(
                        View::new()
                            .style(
                                Style::new()
                                    .column()
                                    .width_percent(100.0)
                                    .flex_grow(1.0)
                                    .min_height(0.0),
                            )
                            .child(body),
                    );
                    let sheet_style = widget_render::apply_overlay_surface(
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .bottom(0.0)
                            .width_percent(100.0)
                            .height(sheet_h)
                            .column()
                            .corner_radii([
                                Radius::Px(14.0),
                                Radius::Px(14.0),
                                Radius::None,
                                Radius::None,
                            ])
                            .overflow(Overflow::Hidden)
                            .pointer_events(true),
                        app_theme,
                        None,
                    );

                    let sheet = View::new()
                        .key(format!("preview-ov-card-{ov_id}"))
                        .style(sheet_style)
                        .on_pan(
                            PanGesture::new(PanAxis::Vertical),
                            clone!([self => st_swipe], move |phase| match phase {
                                PanPhase::End {
                                    translation_y,
                                    velocity_y,
                                    ..
                                } => {
                                    if translation_y > 60.0 || velocity_y > 400.0 {
                                        st_swipe.dismiss_overlay_by_id(ov_id);
                                    }
                                    EventResult::Release
                                }
                                PanPhase::Begin { .. } | PanPhase::Update { .. } => {
                                    EventResult::Consume
                                }
                                PanPhase::Cancel => EventResult::Release,
                            }),
                        )
                        .children(children);
                    (
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .width_percent(100.0)
                            .height_percent(100.0)
                            .z_index(base_z + 2.0)
                            .pointer_events_none(),
                        sheet,
                        ViewTransition::offset(0.0, sheet_h),
                        ViewTransition::offset(0.0, sheet_h),
                    )
                }

                ScreenPresentation::Drawer { edge, size } => {
                    let axis_len = if edge.is_horizontal() {
                        artboard_w
                    } else {
                        artboard_h
                    };
                    let clamped = size.clamp(120.0, axis_len);
                    let (mut style, slide, pan_axis, dismiss_sign) = match edge {
                        DrawerEdgeKind::Leading => (
                            Style::new()
                                .absolute()
                                .left(0.0)
                                .top(0.0)
                                .width(clamped)
                                .height_percent(100.0),
                            ViewTransition::offset(-clamped, 0.0),
                            PanAxis::Horizontal,
                            -1.0_f32,
                        ),
                        DrawerEdgeKind::Trailing => (
                            Style::new()
                                .absolute()
                                .right(0.0)
                                .top(0.0)
                                .width(clamped)
                                .height_percent(100.0),
                            ViewTransition::offset(clamped, 0.0),
                            PanAxis::Horizontal,
                            1.0_f32,
                        ),
                        DrawerEdgeKind::Top => (
                            Style::new()
                                .absolute()
                                .left(0.0)
                                .top(0.0)
                                .width_percent(100.0)
                                .height(clamped),
                            ViewTransition::offset(0.0, -clamped),
                            PanAxis::Vertical,
                            -1.0_f32,
                        ),
                        DrawerEdgeKind::Bottom => (
                            Style::new()
                                .absolute()
                                .left(0.0)
                                .bottom(0.0)
                                .width_percent(100.0)
                                .height(clamped),
                            ViewTransition::offset(0.0, clamped),
                            PanAxis::Vertical,
                            1.0_f32,
                        ),
                    };
                    style = style
                        .column()
                        .overflow(Overflow::Hidden)
                        .pointer_events(true);
                    if !root_owns_drawer_surface {
                        style = widget_render::apply_overlay_surface(style, app_theme, None);
                    }

                    let drawer = View::new()
                        .key(format!("preview-ov-card-{ov_id}"))
                        .style(style)
                        .on_pan(
                            PanGesture::new(pan_axis),
                            clone!([self => st_swipe], move |phase| match phase {
                                PanPhase::End {
                                    translation_x,
                                    translation_y,
                                    velocity_x,
                                    velocity_y,
                                    ..
                                } => {
                                    let (t, v) = match pan_axis {
                                        PanAxis::Horizontal => (translation_x, velocity_x),
                                        PanAxis::Vertical => (translation_y, velocity_y),
                                    };
                                    if t * dismiss_sign > 60.0 || v * dismiss_sign > 400.0 {
                                        st_swipe.dismiss_overlay_by_id(ov_id);
                                    }
                                    EventResult::Release
                                }
                                PanPhase::Begin { .. } | PanPhase::Update { .. } => {
                                    EventResult::Consume
                                }
                                PanPhase::Cancel => EventResult::Release,
                            }),
                        )
                        .child(body);
                    (
                        Style::new()
                            .absolute()
                            .left(0.0)
                            .top(0.0)
                            .width_percent(100.0)
                            .height_percent(100.0)
                            .z_index(base_z + 2.0)
                            .pointer_events_none(),
                        drawer,
                        slide.clone(),
                        slide,
                    )
                }

                ScreenPresentation::Fullscreen
                | ScreenPresentation::Replace
                | ScreenPresentation::Window { .. } => (
                    Style::new()
                        .absolute()
                        .left(0.0)
                        .top(0.0)
                        .width_percent(100.0)
                        .height_percent(100.0)
                        .z_index(base_z + 2.0),
                    View::new()
                        .key(format!("preview-ov-card-{ov_id}"))
                        .style(
                            Style::new()
                                .absolute()
                                .left(0.0)
                                .top(0.0)
                                .width_percent(100.0)
                                .height_percent(100.0)
                                .column()
                                .background(app_theme.colors().background)
                                .overflow(Overflow::Hidden)
                                .pointer_events(true),
                        )
                        .child(body),
                    ViewTransition::fade(),
                    ViewTransition::fade(),
                ),
            };

            let layer = View::new()
                .key(format!("preview-ov-{ov_id}"))
                .style(layer_style)
                .transition_in(enter_transition)
                .transition_out(exit_transition)
                .role(Role::Dialog)
                .label(&screen.name)
                .child(presented_card);
            host_children.push(scrim);
            host_children.push(layer);
        }

        let mut host = View::new()
            .key("preview-overlay-host")
            .style(host_style)
            .children(host_children);
        if !reduced_motion {
            // Match `lumina_ui::StandardResolver`'s critically-damped theme spring.
            let spring =
                lumina::Transition::spring(app_theme.motion_profile().transition().duration(), 0.0);
            host = host.animate_children(ChildAnimation::new().layout(false).spring(spring));
        }
        host
    }

    /// Fires a named event with optional formatted item-identity arguments
    /// resolved from a repeater sample item (§1.13).
    fn fire_named_event_with_detail(&self, event_name: &str, detail: Option<&str>) {
        let proj = self.project.get_untracked();
        if let Some(guard) = proj.confirmation_guards.get(event_name).cloned() {
            match guard.variant {
                GuardVariant::Confirm => {
                    self.active_guard.set(Some(ActivePreviewGuard {
                        event_name: event_name.to_string(),
                        guard,
                    }));
                    self.guard_visible.set(true);
                    return;
                }
                GuardVariant::Alert => {
                    self.show_event_toast_with_detail(event_name, detail, &proj, false);
                    self.active_guard.set(Some(ActivePreviewGuard {
                        event_name: event_name.to_string(),
                        guard,
                    }));
                    self.guard_visible.set(true);
                    return;
                }
            }
        }
        self.show_event_toast_with_detail(event_name, detail, &proj, true);
    }

    /// Fires a named event through the project's configured confirmation guard
    /// (§1.18) and toast reaction (§1.17), falling back to a debug info toast
    /// when unconfigured.
    pub fn fire_named_event(&self, event_name: &str) {
        self.fire_named_event_with_detail(event_name, None);
    }

    fn confirm_active_guard(&self) {
        let active = self.active_guard.get_untracked();
        self.guard_visible.set(false);
        self.active_guard.set(None);
        if let Some(ag) = active
            && ag.guard.variant == GuardVariant::Confirm
        {
            let proj = self.project.get_untracked();
            self.show_event_toast(&ag.event_name, &proj, true);
        }
    }

    fn cancel_active_guard(&self) {
        let active = self.active_guard.get_untracked();
        self.guard_visible.set(false);
        self.active_guard.set(None);
        if let Some(ag) = active
            && ag.guard.variant == GuardVariant::Confirm
            && let Some(ref cancel_event) = ag.guard.cancel_event
            && !cancel_event.trim().is_empty()
        {
            self.fire_named_event(cancel_event);
        }
    }

    fn show_event_toast(&self, event_name: &str, proj: &Project, fallback_debug: bool) {
        self.show_event_toast_with_detail(event_name, None, proj, fallback_debug);
    }

    fn show_event_toast_with_detail(
        &self,
        event_name: &str,
        detail: Option<&str>,
        proj: &Project,
        fallback_debug: bool,
    ) {
        if let Some(reaction) = proj.toast_reactions.get(event_name) {
            let dark = self.dark_mode.get_untracked();
            let app_theme = resolve_project_theme_for_pole(proj, dark);
            let mut card = widgets::toast(&reaction.text)
                .variant(reaction.variant.to_ui())
                .theme(&*app_theme);
            if let Some(ref action) = reaction.action
                && !action.label.trim().is_empty()
                && !action.event.trim().is_empty()
            {
                card = card.action(&action.label).on_action(clone!(
                    [self => st, action.event => follow_on],
                    move || st.fire_named_event(&follow_on)
                ));
            }
            let duration = if reaction.is_sticky() {
                std::time::Duration::ZERO
            } else {
                std::time::Duration::from_secs_f32(reaction.duration_secs)
            };
            self.toasts.show(card, duration);
        } else if fallback_debug && self.fallback_toasts.get_untracked() {
            let msg = match detail {
                Some(args) if !args.is_empty() => format!("Event fired: {event_name}({args})"),
                _ => format!("Event fired: {event_name}"),
            };
            self.toasts.info(msg);
        }
    }

    /// Runs all validation rules across visible input widgets on the active
    /// preview screen (or topmost open overlay screen). Returns `(all_valid, error_count)`.
    pub fn validate_current_screen(&self) -> (bool, usize) {
        let proj = self.project.get_untracked();
        let screen_idx = self
            .overlay_stack
            .get_untracked()
            .last()
            .map(|ov| ov.screen_idx)
            .or_else(|| self.nav.top());
        let Some(screen_idx) = screen_idx else {
            return (true, 0);
        };
        let Some(screen) = proj.screens.get(screen_idx) else {
            return (true, 0);
        };
        let active_states = self.node_states.get_untracked();
        let size_class = proj
            .breakpoints
            .classify(self.viewport_size.get_untracked().0);
        let mut errors = 0usize;
        self.validate_subtree(
            &proj,
            &screen.root,
            &active_states,
            size_class,
            None,
            &mut errors,
        );
        (errors == 0, errors)
    }

    fn validate_subtree(
        &self,
        proj: &Project,
        raw_node: &WidgetNode,
        active_states: &BTreeMap<String, String>,
        size_class: ResponsiveSizeClass,
        scope_key: Option<&str>,
        errors: &mut usize,
    ) {
        if raw_node.is_hidden_at(size_class) {
            return;
        }
        let node = raw_node.resolve_active(active_states);
        if node.is_hidden_at(size_class) {
            return;
        }
        if matches!(node.widget, Widget::ComponentInstance { .. }) {
            if let Some(expanded) =
                crate::description::expand_component_instance_scoped(proj, node, &node.id.0, None)
            {
                self.validate_subtree(
                    proj,
                    &expanded,
                    active_states,
                    size_class,
                    scope_key,
                    errors,
                );
            }
            return;
        }
        let field_id = match scope_key {
            Some(sk) => format!("{}#{sk}", node.id.0),
            None => node.id.0.clone(),
        };
        if node.has_validation() {
            let value = self.current_input_value(node, &field_id);
            let rules: Vec<FieldRule> = node
                .validation
                .iter()
                .map(ValidationRule::to_field_rule)
                .collect();
            if !self.validation.validate_field(&field_id, &value, &rules) {
                *errors += 1;
            }
        }
        if let Some(rep) = &node.repeater {
            let count = rep.preview_len().clamp(1, 50);
            for idx in 0..count {
                let next_scope = match scope_key {
                    Some(prev) => format!("{prev}/{idx}"),
                    None => idx.to_string(),
                };
                for child in &node.children {
                    self.validate_subtree(
                        proj,
                        child,
                        active_states,
                        size_class,
                        Some(&next_scope),
                        errors,
                    );
                }
            }
        } else {
            for child in &node.children {
                self.validate_subtree(proj, child, active_states, size_class, scope_key, errors);
            }
        }
    }

    fn current_input_value(&self, node: &WidgetNode, id: &str) -> String {
        match &node.widget {
            Widget::TextInput { value, .. } | Widget::TextArea { value, .. } => {
                self.widget_state.text_draft(id, value).get_untracked()
            }
            Widget::NumberInput { value, .. } => self
                .widget_state
                .number_draft(id, *value)
                .get_untracked()
                .to_string(),
            Widget::DatePicker { value, .. } => {
                let initial = widget_render::parse_optional_date(value.as_deref());
                self.widget_state
                    .date_picker_draft(id, initial)
                    .get_untracked()
                    .map(widgets::CivilDate::format_iso)
                    .unwrap_or_default()
            }
            Widget::Select {
                options, selected, ..
            } => {
                let idx = self.widget_state.opt_usize(id, *selected).get_untracked();
                idx.and_then(|i| options.get(i))
                    .cloned()
                    .unwrap_or_default()
            }
            Widget::Combobox {
                selected,
                multiple,
                selected_indices,
                ..
            } => {
                if *multiple {
                    self.widget_state
                        .multi_combobox_draft(id, selected_indices)
                        .values_untracked()
                        .join(", ")
                } else {
                    self.widget_state
                        .combobox_draft(id, *selected)
                        .value_untracked()
                }
            }
            _ => String::new(),
        }
    }

    fn make_event_callback(
        &self,
        node: &WidgetNode,
        event_name: &str,
        item_ctx: Option<&PreviewRepeaterCtx>,
    ) -> Option<Rc<dyn Fn()>> {
        let action = node.events.get(event_name)?;
        if let EventAction::Handler {
            ref name,
            ref item_args,
        } = *action
            && !item_args.is_empty()
        {
            let detail = item_args
                .iter()
                .filter(|expr| !expr.trim().is_empty())
                .map(|expr| {
                    let expr = expr.trim();
                    if let Some(ctx) = item_ctx
                        && let Some(sample) = ctx.sample.as_ref()
                        && let Some(val) =
                            crate::description::resolve_binding_value(expr, &ctx.item_var, sample)
                        && let Some(s) = crate::description::json_value_to_display_string(val)
                    {
                        s
                    } else if let Some(ctx) = item_ctx {
                        format!("#{}", ctx.copy_index + 1)
                    } else {
                        expr.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Some(clone!([self => st, name], Rc::new(move || {
                st.fire_named_event_with_detail(&name, Some(&detail));
            })));
        }
        let close_cb = self.current_window_close.borrow().clone();
        Some(clone!([self => st, action, close_cb], Rc::new(move || {
            st.fire_action_with_window_close(&action, close_cb.as_ref());
        })))
    }

    #[inline(never)]
    fn render_interactive_node(
        &self,
        raw_node: &WidgetNode,
        is_root: bool,
        proj: &Project,
        theme: &dyn Theme,
        scheme: ColorScheme,
    ) -> View {
        self.render_interactive_node_scoped(
            raw_node, is_root, false, proj, theme, scheme, None, None,
        )
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_interactive_node_scoped(
        &self,
        raw_node: &WidgetNode,
        is_root: bool,
        elevated_overlay_root: bool,
        proj: &Project,
        theme: &dyn Theme,
        scheme: ColorScheme,
        item_ctx: Option<&PreviewRepeaterCtx>,
        outlet_slot: Option<&std::cell::RefCell<Option<View>>>,
    ) -> View {
        let size_class = proj.breakpoints.classify(self.viewport_size.get().0);
        if raw_node.is_hidden_at(size_class) {
            return View::new();
        }
        let active_states = self.node_states.get();
        let node = raw_node.resolve_active(&active_states);
        if node.is_hidden_at(size_class) {
            return View::new();
        }
        if matches!(node.widget, Widget::ComponentInstance { .. }) {
            let rep_ctx = item_ctx.map(|c| (c.item_var.as_str(), c.sample.as_ref(), c.copy_index));
            if let Some(expanded) = crate::description::expand_component_instance_scoped(
                proj, node, &node.id.0, rep_ctx,
            ) {
                return self.render_interactive_node_scoped(
                    &expanded,
                    is_root,
                    elevated_overlay_root,
                    proj,
                    theme,
                    scheme,
                    item_ctx,
                    outlet_slot,
                );
            }
        }

        let eff_style = node.effective_style(size_class);
        let scoped_size = eff_style
            .control_size
            .map_or_else(lumina_ui::current_control_size, |c| c.to_ui());
        let sim = self.simulation.get_untracked();
        let preview_locale = proj.effective_preview_locale(sim.preview_locale.as_deref());
        let preview_catalog = if is_root {
            proj.i18n.build_preview_catalog().map(|cat| {
                if sim.pseudolocalize {
                    std::sync::Arc::new(lumina_ui::i18n::PseudoCatalog::new(cat))
                        as std::sync::Arc<dyn lumina_ui::i18n::MessageCatalog>
                } else {
                    cat
                }
            })
        } else {
            None
        };
        let inherited_dir = if is_root {
            proj.resolved_direction_for_locale(sim.rtl_preview, sim.preview_locale.as_deref())
        } else {
            lumina_ui::current_direction()
        };
        let scoped_dir = eff_style
            .direction
            .map_or(inherited_dir, |d| d.resolve_with(inherited_dir));
        let render_scoped = || {
            lumina_ui::with_resolved_direction(scoped_dir, || {
                with_control_size(scoped_size, || {
                    self.render_interactive_node_body(
                        node,
                        is_root,
                        elevated_overlay_root,
                        size_class,
                        proj,
                        theme,
                        scheme,
                        item_ctx,
                        outlet_slot,
                    )
                })
            })
        };
        let render_with_catalog = || {
            if let Some(cat) = preview_catalog {
                lumina_ui::i18n::with_catalog(cat, render_scoped)
            } else {
                render_scoped()
            }
        };
        let view = if is_root && let Some(loc) = preview_locale {
            lumina_ui::i18n::with_locale_scope(loc, render_with_catalog)
        } else {
            render_with_catalog()
        };
        if is_root && eff_style.direction.is_none() {
            let root_dir = if sim.rtl_preview {
                Some(lumina::Direction::Rtl)
            } else if let Some(d) = proj.direction {
                Some(d.to_lumina())
            } else if scoped_dir.is_rtl() {
                Some(lumina::Direction::Rtl)
            } else {
                None
            };
            if let Some(dir) = root_dir {
                return view.with_style(|s| {
                    if s.direction.is_none() {
                        s.direction(dir)
                    } else {
                        s
                    }
                });
            }
        }
        view
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_interactive_node_body(
        &self,
        node: &WidgetNode,
        is_root: bool,
        elevated_overlay_root: bool,
        size_class: crate::description::ResponsiveSizeClass,
        proj: &Project,
        theme: &dyn Theme,
        scheme: ColorScheme,
        item_ctx: Option<&PreviewRepeaterCtx>,
        outlet_slot: Option<&std::cell::RefCell<Option<View>>>,
    ) -> View {
        let children: Vec<View> = if let Some(rep) = &node.repeater {
            let count = rep.preview_len().clamp(1, 50);
            let mut out = Vec::with_capacity(node.children.len() * count);
            for idx in 0..count {
                let scope_key = match item_ctx {
                    Some(parent) => format!("{}/{idx}", parent.scope_key),
                    None => idx.to_string(),
                };
                let child_ctx = PreviewRepeaterCtx {
                    item_var: rep.item_var.clone(),
                    scope_key,
                    sample: rep.sample_item(idx).cloned(),
                    copy_index: idx,
                };
                for child in &node.children {
                    if !child.is_hidden_at(size_class) {
                        out.push(self.render_interactive_node_scoped(
                            child,
                            false,
                            false,
                            proj,
                            theme,
                            scheme,
                            Some(&child_ctx),
                            outlet_slot,
                        ));
                    }
                }
            }
            out
        } else {
            node.children
                .iter()
                .filter(|c| !c.is_hidden_at(size_class))
                .map(|c| {
                    self.render_interactive_node_scoped(
                        c,
                        false,
                        false,
                        proj,
                        theme,
                        scheme,
                        item_ctx,
                        outlet_slot,
                    )
                })
                .collect()
        };

        let eff_widget = node.effective_widget(size_class);
        let mut eff_style = node.effective_style(size_class);
        let sim = self.simulation.get();
        if (sim.font_scale() - 1.0).abs() > 0.001
            && let Some(sz) = eff_style.font_size
        {
            eff_style.to_mut().font_size = Some(sz * sim.font_scale());
        }

        let pole = if scheme == ColorScheme::Dark {
            crate::theme_editor::ThemePole::Dark
        } else {
            crate::theme_editor::ThemePole::Light
        };
        let resolved_tokens =
            crate::tokens::ResolvedTokens::from_project_with_theme(proj, theme, pole);
        let theme_transition = if sim.reduced_motion {
            lumina::Transition::INSTANT
        } else {
            theme.motion_profile().transition()
        };

        let resolved_material = eff_style
            .material
            .as_ref()
            .and_then(|r| r.resolve(&proj.materials, scheme));

        let had_outlet_slot = matches!(eff_widget.as_ref(), Widget::RouteOutlet)
            && outlet_slot.is_some_and(|s| s.borrow().is_some());
        let view = self.render_widget(
            node,
            &eff_widget,
            &eff_style,
            children,
            theme,
            &resolved_tokens,
            resolved_material.as_ref(),
            elevated_overlay_root,
            item_ctx,
            outlet_slot,
        );

        let apply_material = if matches!(eff_widget.as_ref(), Widget::Panel { .. }) {
            None
        } else {
            resolved_material
        };
        let apply_padding = !matches!(eff_widget.as_ref(), Widget::ScrollView);
        let view = apply_node_style(
            view,
            &eff_style,
            apply_material,
            apply_padding,
            &resolved_tokens,
        );
        let view = if eff_style.texture_mask.is_some() {
            let _ = self.assets_revision.get();
            #[cfg(not(target_arch = "wasm32"))]
            let proj_dir = self.project_dir();
            crate::assets::apply_node_texture_mask(
                view,
                &eff_style,
                &self.assets,
                #[cfg(not(target_arch = "wasm32"))]
                proj_dir.as_deref(),
            )
        } else {
            view
        };
        let mut view = widget_render::apply_outer_layout_style(
            view,
            &eff_widget,
            &eff_style,
            is_root,
            &resolved_tokens,
        );
        if had_outlet_slot {
            let min_h = eff_style.min_height.unwrap_or(Dimension::Px(0.0));
            view = view.with_style(move |mut s| {
                s.min_height = min_h;
                s.overflow = Overflow::Hidden;
                s
            });
        }
        if view.get_key().is_none() {
            let scoped_key = match item_ctx {
                Some(ctx) => format!("pv-{}#{}", node.id.0, ctx.scope_key),
                None => format!("pv-{}", node.id.0),
            };
            view = view.key(scoped_key);
        }
        view = view.style_transition(theme_transition);
        if node.highlight_active_route
            && !matches!(
                eff_widget.as_ref(),
                Widget::Button { .. } | Widget::IconButton { .. }
            )
            && node.active_route_target().is_some_and(|target| {
                self.nav
                    .top()
                    .and_then(|idx| proj.screens.get(idx))
                    .is_some_and(|s| s.name == target)
            })
        {
            let active_bg = theme.colors().primary.with_alpha(0.14);
            view = view
                .with_style(move |s| s.background(active_bg))
                .a11y_checked(true);
        }

        // Apply explicit accessibility metadata authored on the node (Phase 4).
        if let Some(role) = node.accessibility.role {
            view = view.role(role.to_lumina_role());
        }
        if !widget_render::widget_consumes_a11y_label(&eff_widget)
            && let Some(lbl) = node.accessibility.effective_label()
        {
            view = view.label(lbl);
        }
        if let Some(desc) = node.accessibility.effective_description() {
            view = view.a11y_description(desc);
        }
        if node.accessibility.hidden {
            view = view.a11y_hidden(true);
        }
        if node.accessibility.focusable
            || node
                .accessibility
                .role
                .is_some_and(crate::description::AccessibleRole::is_interactive)
        {
            view = view.focusable(true);
        }

        // Highlight the active Screen Reader focus target with a crisp ring (§4.3).
        if sim.screen_reader {
            let map = self.active_preview_focus_map();
            let focused_id = self
                .sr_focus_index
                .get()
                .and_then(|i| map.stops.get(i))
                .map(|s| s.node_id.as_str());
            if focused_id == Some(node.id.0.as_str()) {
                view =
                    view.with_style(|s| s.outline(3.0, Color::hex(0xF59E0B)).outline_offset(2.0));
            }
        }
        let tooltip_key = match item_ctx {
            Some(ctx) => format!("preview-tooltip-{}#{}", node.id.0, ctx.scope_key),
            None => format!("preview-tooltip-{}", node.id.0),
        };
        if let Some(cfg) = node.tooltip.as_ref().filter(|t| t.is_active()) {
            let mut tt = Tooltip::new(&cfg.text)
                .key(tooltip_key)
                .placement(cfg.placement.to_alignment())
                .trigger(view);
            if let Some(sc) = cfg.shortcut.as_deref().filter(|s| !s.is_empty()) {
                tt = tt.shortcut(sc);
            }
            tt.build()
        } else {
            view
        }
    }

    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn render_widget(
        &self,
        node: &WidgetNode,
        widget: &Widget,
        style: &NodeStyle,
        children: Vec<View>,
        theme: &dyn Theme,
        tokens: &crate::tokens::ResolvedTokens,
        material: Option<&lumina::Material>,
        elevated_overlay_root: bool,
        item_ctx: Option<&PreviewRepeaterCtx>,
        outlet_slot: Option<&std::cell::RefCell<Option<View>>>,
    ) -> View {
        let scoped_id = match item_ctx {
            Some(ctx) => format!("{}#{}", node.id.0, ctx.scope_key),
            None => node.id.0.clone(),
        };
        let id = &scoped_id;
        let tc = theme.colors();
        let bound_widget = item_ctx.and_then(|ctx| {
            crate::description::resolve_bound_widget(
                node,
                &ctx.item_var,
                ctx.sample.as_ref(),
                ctx.copy_index,
            )
        });
        let base_widget = bound_widget.as_ref().unwrap_or(widget);
        let pseudo = self.simulation.get_untracked().pseudolocalize;
        let i18n_widget =
            crate::description::resolve_widget_i18n_and_pseudo(node, base_widget, pseudo);
        let effective_widget = i18n_widget.as_ref().unwrap_or(base_widget);
        let is_active_route = node.active_route_target().is_some_and(|target| {
            let proj = self.project.get_untracked();
            self.nav
                .top()
                .and_then(|idx| proj.screens.get(idx))
                .is_some_and(|s| s.name == target)
        });
        let inline_shortcut = if node.show_shortcut_hint {
            self.project
                .get_untracked()
                .shortcut_for_node(node)
                .and_then(crate::description::KeyboardShortcut::to_lumina_shortcut)
        } else {
            None
        };

        #[cfg(not(target_arch = "wasm32"))]
        let proj_dir = self.project_dir();
        let shared = SharedWidgetCtx {
            theme,
            tokens,
            assets: &self.assets,
            custom_widgets: Some(&self.custom_widgets),
            #[cfg(not(target_arch = "wasm32"))]
            project_dir: proj_dir.as_deref(),
            mode: WidgetRenderMode::LivePreview,
        };

        match effective_widget {
            // ── Layout ──────────────────────────────────────────────────
            Widget::VStack { gap } => widget_render::render_vstack(children, *gap, style, tokens),
            Widget::HStack { gap } => widget_render::render_hstack(children, *gap, style, tokens),
            Widget::ZStack => widget_render::render_zstack(children),
            Widget::Spacer { min_size } => widget_render::render_spacer(*min_size),
            Widget::RouteOutlet => {
                if let Some(outlet_view) = outlet_slot.and_then(|slot| slot.borrow_mut().take()) {
                    View::new()
                        .style(
                            Style::new()
                                .flex_grow(1.0)
                                .width_percent(100.0)
                                .min_width(0.0)
                                .min_height(0.0)
                                .overflow(Overflow::Hidden),
                        )
                        .child(outlet_view)
                } else {
                    widget_render::render_route_outlet_placeholder(theme)
                }
            }
            Widget::ComponentSlot => widget_render::render_component_slot_placeholder(theme),
            Widget::ComponentInstance { component_id, .. } => {
                widget_render::render_missing_component_placeholder(theme, &component_id.0)
            }
            Widget::Divider {
                vertical,
                thickness,
                color,
            } => {
                widget_render::render_divider(*vertical, *thickness, color.as_ref(), theme, tokens)
            }
            Widget::ScrollView => {
                let ctrl = self.widget_state.scroll(id, format!("preview-{id}"));
                let inner = vstack(children).build();
                let mut sv = scroll_view(inner).controller(&ctrl);
                if let Some([top, right, bottom, left]) = tokens.effective_padding(style) {
                    sv = sv.content_padding_edges(
                        Space::Px(top),
                        Space::Px(right),
                        Space::Px(bottom),
                        Space::Px(left),
                    );
                }
                sv.build()
            }
            Widget::SplitView { ratio, vertical } => {
                widget_render::render_split_view(children, *ratio, *vertical, true, theme)
            }
            Widget::Panel { glass } => widget_render::render_panel_with_variant(
                children,
                *glass,
                material,
                elevated_overlay_root,
                theme,
            ),
            Widget::Toolbar => widget_render::render_toolbar(children, theme),
            Widget::StatusBar => widget_render::render_status_bar(children, theme),

            // ── Interactive Input & Action Controls ─────────────────────
            Widget::Button {
                text,
                variant,
                icon: icon_name,
            } => {
                let v = widget_render::render_button(
                    text,
                    *variant,
                    icon_name.as_deref(),
                    style,
                    &shared,
                    inline_shortcut,
                    is_active_route,
                );
                if matches!(style.disabled, Some(true)) {
                    v
                } else if let Some(cb) = self.make_event_callback(node, "on_click", item_ctx) {
                    let is_primary_handler = matches!(variant, ButtonVariant::Primary)
                        && matches!(
                            node.events.get("on_click"),
                            Some(EventAction::Handler { .. })
                        );
                    if is_primary_handler {
                        v.on_click(clone!([self => st], move || {
                            let (ok, errors) = st.validate_current_screen();
                            if ok {
                                cb();
                            } else {
                                st.toasts.error(format!(
                                    "Fix {errors} validation error{} before submitting",
                                    if errors == 1 { "" } else { "s" }
                                ));
                            }
                        }))
                    } else {
                        v.on_click(move || cb())
                    }
                } else {
                    v
                }
            }
            Widget::IconButton {
                icon: icon_name,
                label: lbl,
                size,
            } => {
                let v = widget_render::render_icon_button(
                    icon_name,
                    lbl,
                    *size,
                    &shared,
                    is_active_route,
                    node.has_tooltip(),
                );
                if matches!(style.disabled, Some(true)) {
                    v
                } else if let Some(cb) = self.make_event_callback(node, "on_click", item_ctx) {
                    v.on_click(move || cb())
                } else {
                    v
                }
            }
            Widget::Chip { text, selected } => {
                let mut c = widget_render::render_chip(text, *selected, style, theme);
                if let Some(cb) = self.make_event_callback(node, "on_click", item_ctx) {
                    c = c.on_click_event(move |_| {
                        cb();
                        EventResult::Consume
                    });
                }
                c
            }
            Widget::Checkbox {
                label: lbl,
                checked,
            } => {
                let sig = self.widget_state.bool(id, *checked);
                let is_checked = sig.get();
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let mut w = widgets::checkbox(is_checked, lbl).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    w = w.a11y_label(a11y);
                }
                w.build().on_click_event(move |_| {
                    sig.set(!sig.get_untracked());
                    if let Some(ref f) = cb {
                        f();
                    }
                    EventResult::Consume
                })
            }
            Widget::Toggle { label: lbl, on } => {
                let sig = self.widget_state.bool(id, *on);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let mut t = widgets::toggle(&sig, lbl).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    t = t.a11y_label(a11y);
                }
                if let Some(f) = cb {
                    t = t.on_change(move |_| f());
                }
                t.build()
            }
            Widget::RadioGroup { options, selected } => {
                let sig = self.widget_state.usize(id, *selected);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
                let mut rg = widgets::radio_group(&refs, &sig).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    rg = rg.label(a11y);
                }
                if let Some(f) = cb {
                    rg = rg.on_change(move |_| f());
                }
                rg.build()
            }
            Widget::SegmentedControl {
                options,
                selected,
                full_width,
                label,
                option_icons,
                icon_only,
            } => {
                let clamped = if options.is_empty() {
                    0
                } else {
                    (*selected).min(options.len() - 1)
                };
                let sig = self.widget_state.usize(id, clamped);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let refs: Vec<&str> = options.iter().map(|s| s.as_str()).collect();
                let mut sc = widgets::segmented_control(&refs, &sig)
                    .full_width(*full_width)
                    .icon_only(*icon_only)
                    .disabled(matches!(style.disabled, Some(true)))
                    .theme(theme);
                if option_icons
                    .iter()
                    .any(|o| o.as_deref().is_some_and(|s| !s.trim().is_empty()))
                {
                    let resolved: Vec<Option<widgets::IconSource>> = (0..options.len())
                        .map(|i| {
                            option_icons
                                .get(i)
                                .and_then(|o| o.as_deref())
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .and_then(|name| widget_render::resolve_icon_source(name, &shared))
                        })
                        .collect();
                    sc = sc.icons(resolved);
                }
                if let Some(lbl) = node
                    .accessibility
                    .effective_label()
                    .or_else(|| label.as_deref().map(str::trim).filter(|s| !s.is_empty()))
                {
                    sc = sc.label(lbl);
                }
                if let Some(f) = cb {
                    sc = sc.on_change(move |_| f());
                }
                sc.build()
            }
            Widget::Slider {
                min,
                max,
                value,
                step,
            } => {
                let sig = self.widget_state.f32(id, *value);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let mut s = widgets::slider(&sig).range(*min, *max).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    s = s.label(a11y);
                }
                if let Some(st) = step {
                    s = s.step(*st);
                }
                if let Some(f) = cb {
                    s = s.on_change(move |_| f());
                }
                s.build()
            }
            Widget::TextInput {
                placeholder,
                value,
                spellcheck,
                password,
                reveal_toggle,
                clearable,
                leading_icon,
            } => {
                let state = self.widget_state.text_draft(id, value);
                let mut ti = widgets::text_input(&state).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    ti = ti.label(a11y);
                }
                if !placeholder.is_empty() {
                    ti = ti.placeholder(placeholder);
                }
                if *password {
                    ti = ti.content_type(lumina::ImeContentType::new(
                        lumina::ImeContentKind::Password,
                    ));
                    if *reveal_toggle {
                        let rev_sig = self.widget_state.bool(&format!("{id}::reveal"), false);
                        let revealed = rev_sig.get();
                        ti = ti.reveal(revealed);
                        let eye_src = if revealed {
                            lumina_ui::icons::WidgetIcons::pick_or(|i| i.eye_off, '•')
                        } else {
                            lumina_ui::icons::WidgetIcons::pick_or(|i| i.eye, '•')
                        };
                        let action_label = if revealed {
                            "Hide password"
                        } else {
                            "Show password"
                        };
                        ti = ti
                            .trailing_icon(eye_src)
                            .on_trailing_icon(action_label, move || {
                                rev_sig.set(!rev_sig.get_untracked());
                            });
                    }
                }
                if *clearable {
                    ti = ti.clearable(true);
                }
                if let Some(name) = leading_icon
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    && let Some(src) = widget_render::resolve_icon_source(name, &shared)
                {
                    ti = ti.leading_icon(src);
                }
                if style.monospace == Some(true) {
                    ti = ti.monospace();
                }
                if let Some(vars) = style.resolved_font_variations() {
                    ti = ti.font_variations(vars);
                }
                if *spellcheck {
                    ti = ti.spellcheck(true);
                }
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                if has_val {
                    ti = ti.validation(self.validation.result(id));
                }
                let change_cb = self.make_event_callback(node, "on_change", item_ctx);
                if has_val || change_cb.is_some() {
                    ti = ti.on_change(clone!(
                        [self.validation => val_state, id => fid, rules],
                        move |v: &str| {
                            if has_val {
                                val_state.on_change(&fid, trigger, v, &rules);
                            }
                            if let Some(ref f) = change_cb {
                                f();
                            }
                        }
                    ));
                }
                if has_val {
                    ti = ti.on_blur(clone!(
                        [self.validation => val_state, id => fid, rules, state => st],
                        move || {
                            let current = st.get_untracked();
                            val_state.on_blur(&fid, trigger, &current, &rules);
                        }
                    ));
                }
                let submit_cb = self.make_event_callback(node, "on_submit", item_ctx);
                if has_val || submit_cb.is_some() {
                    ti = ti.on_submit(clone!(
                        [self.validation => val_state, id => fid, rules],
                        move |v: &str| {
                            let ok = if has_val {
                                val_state.validate_field(&fid, v, &rules)
                            } else {
                                true
                            };
                            if ok && let Some(ref f) = submit_cb {
                                f();
                            }
                        }
                    ));
                }
                ti.build()
            }
            Widget::TextArea {
                placeholder,
                value,
                rows,
                spellcheck,
            } => {
                let state = self.widget_state.text_draft(id, value);
                let mut ta = widgets::text_area(&state).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    ta = ta.label(a11y);
                }
                if !placeholder.is_empty() {
                    ta = ta.placeholder(placeholder);
                }
                if let Some(r) = rows {
                    ta = ta.rows(*r);
                }
                if style.monospace == Some(true) {
                    ta = ta.monospace();
                }
                if let Some(vars) = style.resolved_font_variations() {
                    ta = ta.font_variations(vars);
                }
                if *spellcheck {
                    ta = ta.spellcheck(true);
                }
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                if has_val {
                    ta = ta.validation(self.validation.result(id));
                }
                let change_cb = self.make_event_callback(node, "on_change", item_ctx);
                if has_val || change_cb.is_some() {
                    ta = ta.on_change(clone!(
                        [self.validation => val_state, id => fid, rules],
                        move |v: &str| {
                            if has_val {
                                val_state.on_change(&fid, trigger, v, &rules);
                            }
                            if let Some(ref f) = change_cb {
                                f();
                            }
                        }
                    ));
                }
                if has_val {
                    ta = ta.on_blur(clone!(
                        [self.validation => val_state, id => fid, rules, state => st],
                        move || {
                            let current = st.get_untracked();
                            val_state.on_blur(&fid, trigger, &current, &rules);
                        }
                    ));
                }
                ta.build()
            }
            Widget::NumberInput {
                value,
                min,
                max,
                step,
                precision,
            } => {
                let state = self.widget_state.number_draft(id, *value);
                let mut ni = widgets::number_input(&state).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    ni = ni.label(a11y);
                }
                if let (Some(lo), Some(hi)) = (min, max) {
                    ni = ni.range(*lo, *hi);
                }
                if let Some(st) = step {
                    ni = ni.step(*st);
                }
                if let Some(p) = precision {
                    ni = ni.precision(*p);
                }
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                if has_val {
                    ni = ni.validation(self.validation.result(id));
                }
                let change_cb = self.make_event_callback(node, "on_change", item_ctx);
                if has_val || change_cb.is_some() {
                    ni = ni.on_change(clone!(
                        [self.validation => val_state, id => fid, rules],
                        move |v: f32| {
                            if has_val {
                                val_state.on_change(&fid, trigger, &v.to_string(), &rules);
                            }
                            if let Some(ref f) = change_cb {
                                f();
                            }
                        }
                    ));
                }
                if has_val {
                    ni = ni.on_blur(clone!(
                        [self.validation => val_state, id => fid, rules, state => st],
                        move || {
                            let current = st.get_untracked().to_string();
                            val_state.on_blur(&fid, trigger, &current, &rules);
                        }
                    ));
                }
                ni.build()
            }
            Widget::Select {
                options,
                selected,
                placeholder,
            } => {
                let sig = self.widget_state.opt_usize(id, *selected);
                let open = self.widget_state.bool(&format!("{id}:open"), false);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                let opts: Vec<SelectOption> = options
                    .iter()
                    .map(|opt| {
                        let mut so = select_option(opt);
                        if has_val || cb.is_some() {
                            so = so.on_select(clone!(
                                [cb, self.validation => val_state, id => fid, rules, opt => opt_text],
                                move || {
                                    if has_val {
                                        val_state.on_change(&fid, trigger, &opt_text, &rules);
                                    }
                                    if let Some(ref f) = cb {
                                        f();
                                    }
                                }
                            ));
                        }
                        so
                    })
                    .collect();
                let mut sel = select_items(&opts, &sig, &open).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    sel = sel.label(a11y);
                }
                if !placeholder.is_empty() {
                    sel = sel.placeholder(placeholder);
                }
                if has_val {
                    sel = sel.validation(self.validation.result(id)).on_blur(clone!(
                        [self.validation => val_state, id => fid, rules, sig => sig_blur, options => options_blur],
                        move || {
                            let current = sig_blur
                                .get_untracked()
                                .and_then(|i| options_blur.get(i))
                                .map(String::as_str)
                                .unwrap_or("");
                            val_state.on_blur(&fid, trigger, current, &rules);
                        }
                    ));
                }
                sel.build()
            }
            Widget::Combobox {
                options,
                selected,
                placeholder,
                allow_custom,
                clearable,
                multiple,
                selected_indices,
                chip_wrap,
                max_visible_chips,
            } => {
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let query_cb = self.make_event_callback(node, "on_query_change", item_ctx);
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                let option_refs: Vec<&str> = options.iter().map(String::as_str).collect();
                let explicit_width = match style.width {
                    Some(crate::description::Dimension::Px(px)) => Some(px),
                    _ => None,
                };

                if *multiple {
                    let state = self.widget_state.multi_combobox_draft(id, selected_indices);
                    let chip_mode = if *chip_wrap {
                        widgets::MultiComboboxChipMode::Wrap
                    } else {
                        widgets::MultiComboboxChipMode::SingleLineOverflow
                    };
                    let mut w = widgets::multi_combobox(&option_refs, &state)
                        .key(format!("preview-mcb-{id}"))
                        .chip_mode(chip_mode)
                        .max_visible_chips(*max_visible_chips)
                        .allow_custom(*allow_custom)
                        .clearable(*clearable)
                        .theme(theme);
                    if let Some(a11y) = node.accessibility.effective_label() {
                        w = w.label(a11y);
                    }
                    if let Some(px) = explicit_width {
                        w = w.width(px);
                    }
                    if !placeholder.is_empty() {
                        w = w.placeholder(placeholder);
                    }
                    if has_val || cb.is_some() {
                        w = w.on_change(clone!(
                            [cb, self.validation => val_state, id => fid, rules],
                            move |_indices, vals| {
                                if has_val {
                                    let joined = vals.join(", ");
                                    val_state.on_change(&fid, trigger, &joined, &rules);
                                }
                                if let Some(ref f) = cb {
                                    f();
                                }
                            }
                        ));
                    }
                    if let Some(f) = query_cb {
                        w = w.on_query_change(move |_| f());
                    }
                    if has_val {
                        w = w.validation(self.validation.result(id)).on_blur(clone!(
                            [self.validation => val_state, id => fid, rules, state => st],
                            move || {
                                let current = st.values_untracked().join(", ");
                                val_state.on_blur(&fid, trigger, &current, &rules);
                            }
                        ));
                    }
                    w.build()
                } else {
                    let state = self.widget_state.combobox_draft(id, *selected);
                    let mut w = widgets::combobox(&option_refs, &state)
                        .key(format!("preview-cb-{id}"))
                        .allow_custom(*allow_custom)
                        .clearable(*clearable)
                        .theme(theme);
                    if let Some(a11y) = node.accessibility.effective_label() {
                        w = w.label(a11y);
                    }
                    if let Some(px) = explicit_width {
                        w = w.width(px);
                    }
                    if !placeholder.is_empty() {
                        w = w.placeholder(placeholder);
                    }
                    if has_val || cb.is_some() {
                        w = w.on_change(clone!(
                            [cb, self.validation => val_state, id => fid, rules],
                            move |_idx, val| {
                                if has_val {
                                    val_state.on_change(&fid, trigger, val, &rules);
                                }
                                if let Some(ref f) = cb {
                                    f();
                                }
                            }
                        ));
                    }
                    if let Some(f) = query_cb {
                        w = w.on_query_change(move |_| f());
                    }
                    if has_val {
                        w = w.validation(self.validation.result(id)).on_blur(clone!(
                            [self.validation => val_state, id => fid, rules, state => st],
                            move || {
                                let current = st.value_untracked();
                                val_state.on_blur(&fid, trigger, &current, &rules);
                            }
                        ));
                    }
                    w.build()
                }
            }
            Widget::Tabs { labels, active } => {
                let sig = self.widget_state.usize(id, *active);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                let mut t = widgets::tabs(&refs, &sig).theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    t = t.label(a11y);
                }
                if let Some(f) = cb {
                    t = t.on_tab_change(move |_| f());
                }
                t.build()
            }
            Widget::Breadcrumb { segments, .. } => {
                let refs: Vec<&str> = segments.iter().map(|s| s.as_str()).collect();
                let cb = self.make_event_callback(node, "on_navigate", item_ctx);
                let mut bc = widgets::breadcrumb(&refs).theme(theme);
                if let Some(f) = cb {
                    bc = bc.on_navigate(move |_| f());
                }
                bc.build()
            }

            // ── Display & Data ──────────────────────────────────────────
            Widget::Label { text } => widget_render::render_label(text, style, theme, tokens),
            Widget::Badge { text, variant } => {
                widget_render::render_badge(text, *variant, style, theme)
            }
            Widget::ProgressBar {
                value,
                label: lbl,
                indeterminate,
            } => widget_render::render_progress_bar(*value, lbl.as_deref(), *indeterminate, theme),
            Widget::Alert {
                message,
                title,
                variant,
            } => widget_render::render_alert(message, title.as_deref(), *variant, theme),
            Widget::EmptyState {
                title,
                description,
                icon,
                action_label,
            } => {
                let cb = self.make_event_callback(node, "on_click", item_ctx);
                widget_render::render_empty_state(
                    title,
                    description.as_deref(),
                    icon.as_deref(),
                    action_label.as_deref(),
                    &shared,
                    cb,
                )
            }
            Widget::ErrorState {
                title,
                description,
                retry_label,
            } => {
                let cb = self.make_event_callback(node, "on_click", item_ctx);
                widget_render::render_error_state(
                    title,
                    description.as_deref(),
                    retry_label.as_deref(),
                    theme,
                    cb,
                )
            }
            Widget::Skeleton { lines, shape } => {
                widget_render::render_skeleton(*lines, *shape, theme)
            }
            Widget::Spinner { label: lbl, size } => {
                if self.simulation.get_untracked().reduced_motion {
                    let text = lbl.as_deref().unwrap_or("Loading\u{2026}");
                    return View::new()
                        .role(Role::Status)
                        .label(text)
                        .style(
                            Style::new()
                                .row()
                                .align(AlignItems::Center)
                                .gap(Space::Xs)
                                .padding_vh(Space::Px(4.0), Space::Px(8.0))
                                .background(tc.surface_elevated)
                                .border(1.0, tc.border)
                                .corner_radius(Radius::Full),
                        )
                        .child(
                            hstack(vec![
                                View::new().style(
                                    Style::new()
                                        .size(6.0, 6.0)
                                        .corner_radius(Radius::Full)
                                        .background(tc.text_secondary)
                                        .flex_shrink(0.0),
                                ),
                                label(format!("{text} (static)"))
                                    .typography(theme.text_style(TextTier::Caption))
                                    .color(tc.text_secondary)
                                    .build(),
                            ])
                            .gap(Space::Xs)
                            .align(AlignItems::Center)
                            .build(),
                        );
                }
                widget_render::render_spinner(*size, lbl.as_deref(), theme)
            }
            Widget::RichLabel { text } => {
                widget_render::render_rich_label(text, style, theme, tokens)
            }
            Widget::Image {
                source,
                fit,
                alt,
                tint,
                corner_radius,
                playing,
                loop_mode,
            } => {
                let _ = self.assets_revision.get();
                widget_render::render_image(
                    source,
                    *fit,
                    alt,
                    tint.as_ref(),
                    *corner_radius,
                    crate::assets::ImagePlayback {
                        playing: *playing,
                        loop_mode: *loop_mode,
                    },
                    style,
                    &shared,
                )
            }
            Widget::Icon { name, size, color } => {
                let _ = self.assets_revision.get();
                widget_render::render_icon(name, *size, color.as_ref(), &shared)
            }
            Widget::ColorPicker => {
                let sig = self.widget_state.hsv(id, widgets::Hsv::new(0.0, 0.0, 1.0));
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                widget_render::render_color_picker(Some(&sig), cb, theme)
            }
            Widget::DatePicker {
                value,
                placeholder,
                editable,
                clearable,
                show_today,
                monday_first,
                calendar_system,
                min_date,
                max_date,
            } => {
                let initial = widget_render::parse_optional_date(value.as_deref());
                let state = self.widget_state.date_picker_draft(id, initial);
                let cb = self.make_event_callback(node, "on_change", item_ctx);
                let has_val = node.has_validation();
                let rules: Rc<Vec<FieldRule>> = Rc::new(
                    node.validation
                        .iter()
                        .map(ValidationRule::to_field_rule)
                        .collect(),
                );
                let trigger = node.validation_trigger.to_ui();
                let mut dp = widgets::date_picker(&state)
                    .key(format!("preview-dp-{id}"))
                    .editable(*editable)
                    .clearable(*clearable)
                    .show_today(*show_today)
                    .theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    dp = dp.label(a11y);
                }
                if !placeholder.is_empty() {
                    dp = dp.placeholder(placeholder);
                }
                if *monday_first {
                    dp = dp.week_start(widgets::Weekday::Monday);
                }
                if let Some(sys) = calendar_system {
                    dp = dp.calendar_system(sys.to_ui());
                }
                if let Some(min) = widget_render::parse_optional_date(min_date.as_deref()) {
                    dp = dp.min_date(min);
                }
                if let Some(max) = widget_render::parse_optional_date(max_date.as_deref()) {
                    dp = dp.max_date(max);
                }
                if has_val {
                    dp = dp.validation(self.validation.result(id)).on_blur(clone!(
                        [self.validation => val_state, id => fid, rules, state => dp_blur],
                        move || {
                            let current = dp_blur
                                .get_untracked()
                                .map(widgets::CivilDate::format_iso)
                                .unwrap_or_default();
                            val_state.on_blur(&fid, trigger, &current, &rules);
                        }
                    ));
                }
                if has_val || cb.is_some() {
                    dp = dp.on_change(clone!(
                        [cb, self.validation => val_state, id => fid, rules],
                        move |picked| {
                            if has_val {
                                let text = picked
                                    .map(widgets::CivilDate::format_iso)
                                    .unwrap_or_default();
                                val_state.on_change(&fid, trigger, &text, &rules);
                            }
                            if let Some(ref f) = cb {
                                f();
                            }
                        }
                    ));
                }
                dp.build()
            }
            Widget::Calendar {
                value,
                range_mode,
                range_end,
                show_today,
                show_clear,
                monday_first,
                calendar_system,
                min_date,
                max_date,
            } => {
                let start = widget_render::parse_optional_date(value.as_deref());
                let end = widget_render::parse_optional_date(range_end.as_deref());
                let state = if *range_mode {
                    self.widget_state
                        .calendar_range_draft(&format!("{id}:range"), start, end)
                } else {
                    self.widget_state.calendar_draft(id, start)
                };
                let cb_change = self.make_event_callback(node, "on_change", item_ctx);
                let cb_range = self.make_event_callback(node, "on_range_change", item_ctx);
                let mut cal = widgets::calendar(&state)
                    .key(format!("preview-cal-{id}"))
                    .show_today(*show_today)
                    .show_clear(*show_clear)
                    .theme(theme);
                if let Some(a11y) = node.accessibility.effective_label() {
                    cal = cal.label(a11y);
                }
                if *monday_first {
                    cal = cal.week_start(widgets::Weekday::Monday);
                }
                if let Some(sys) = calendar_system {
                    cal = cal.calendar_system(sys.to_ui());
                }
                if let Some(min) = widget_render::parse_optional_date(min_date.as_deref()) {
                    cal = cal.min_date(min);
                }
                if let Some(max) = widget_render::parse_optional_date(max_date.as_deref()) {
                    cal = cal.max_date(max);
                }
                if let Some(f) = cb_change {
                    cal = cal.on_change(move |_| f());
                }
                if let Some(f) = cb_range {
                    cal = cal.on_range_change(move |_| f());
                }
                cal.build()
            }
            Widget::Menu { items, item_icons } => {
                let cb = self.make_event_callback(node, "on_select", item_ctx);
                widget_render::render_menu(items, item_icons, &shared, inline_shortcut, cb)
            }
            Widget::MenuBar { labels } => widget_render::render_menu_bar(labels, theme),
            Widget::Custom { type_name, .. } => {
                let _ = self.custom_widgets_revision.get();
                widget_render::render_custom(type_name, style, &shared)
            }
            Widget::ListView { items } => {
                let cb = self.make_event_callback(node, "on_select", item_ctx);
                let rows: Vec<View> = items
                    .iter()
                    .map(|item| {
                        View::new()
                            .style(
                                Style::new()
                                    .width_percent(100.0)
                                    .padding_vh(Space::Px(6.0), Space::Px(10.0))
                                    .corner_radius(Radius::Px(4.0))
                                    .background(tc.surface),
                            )
                            .on_click_event(clone!([cb], move |_| {
                                if let Some(ref f) = cb {
                                    f();
                                }
                                EventResult::Consume
                            }))
                            .child(
                                label(item)
                                    .typography(theme.text_style(TextTier::Body))
                                    .color(tc.text)
                                    .build(),
                            )
                    })
                    .collect();
                vstack(rows).gap(Space::Xs).build()
            }
            Widget::TreeView { items, item_icons } => {
                let cb = self.make_event_callback(node, "on_select", item_ctx);
                let store = self.assets.borrow();
                let rows: Vec<View> = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| {
                        let lbl = label(item)
                            .typography(theme.text_style(TextTier::Body))
                            .color(tc.text)
                            .build();
                        let row_content = if let Some(icon_name) = item_icons
                            .get(i)
                            .and_then(|o| o.as_deref())
                            .filter(|s| !s.trim().is_empty())
                        {
                            hstack(vec![
                                crate::assets::render_icon_by_name(
                                    &store.icons,
                                    icon_name,
                                    14.0,
                                    tc.text_secondary,
                                ),
                                lbl,
                            ])
                            .gap(Space::Xs)
                            .build()
                        } else {
                            lbl
                        };
                        View::new()
                            .style(
                                Style::new()
                                    .width_percent(100.0)
                                    .padding_vh(Space::Px(4.0), Space::Px(8.0)),
                            )
                            .on_click_event(clone!([cb], move |_| {
                                if let Some(ref f) = cb {
                                    f();
                                }
                                EventResult::Consume
                            }))
                            .child(row_content)
                    })
                    .collect();
                vstack(rows).gap(Space::Px(2.0)).build()
            }
            Widget::Table {
                columns,
                row_count,
                striped,
            } => {
                let col_defs: Vec<widgets::TableColumn> = columns
                    .iter()
                    .map(|c| {
                        widgets::TableColumn::new(&c.header, c.width)
                            .sortable(c.sortable)
                            .resizable(c.resizable)
                    })
                    .collect();
                let row_data: Vec<usize> = (0..(*row_count).min(32)).collect();
                let cb = self.make_event_callback(node, "on_select", item_ctx);
                let col_headers: Rc<Vec<String>> =
                    Rc::new(columns.iter().map(|c| c.header.clone()).collect());
                let text_col = tc.text;
                let caption_font = theme.text_style(TextTier::Caption);
                let mut tbl = widgets::table(&col_defs, &row_data, move |row_idx, col_idx, _| {
                    let hdr = col_headers
                        .get(col_idx)
                        .map(String::as_str)
                        .unwrap_or("Col");
                    label(format!("{hdr} {}", row_idx + 1))
                        .typography(caption_font)
                        .color(text_col)
                        .build()
                })
                .striped(*striped)
                .theme(theme);
                if let Some(f) = cb {
                    tbl = tbl.on_activate(move |_| f());
                }
                tbl.build()
            }
        }
    }
    /// Builds the compact floating state switcher/cycler bar shown above the
    /// preview artboard whenever the visible screen contains stateful nodes (§1.16).
    fn build_preview_state_bar(
        &self,
        proj: &Project,
        root: &WidgetNode,
        active_states: &BTreeMap<String, String>,
        studio: &dyn Theme,
    ) -> Option<View> {
        with_control_size(ControlSize::Small, || {
            self.build_preview_state_bar_inner(proj, root, active_states, studio)
        })
    }

    fn build_preview_state_bar_inner(
        &self,
        proj: &Project,
        root: &WidgetNode,
        active_states: &BTreeMap<String, String>,
        studio: &dyn Theme,
    ) -> Option<View> {
        let mut stateful = Vec::new();
        collect_visible_stateful_nodes(proj, root, active_states, &mut stateful);
        if stateful.is_empty() {
            return None;
        }
        let stc = studio.colors();
        let caption = studio.text_style(TextTier::Caption);

        let mut bar_items: Vec<View> = Vec::new();
        bar_items.push(
            hstack(vec![
                widgets::icon(crate::icons::STATES_BADGE_ICON)
                    .size(12.0)
                    .color(crate::theme::accent_ink(stc.primary, stc.surface))
                    .build(),
                label("States")
                    .typography(caption)
                    .color(stc.text_secondary)
                    .weight(FontWeight::Medium)
                    .build(),
            ])
            .gap(Space::Xs)
            .build()
            .no_shrink(),
        );

        if stateful.len() == 1 {
            let (owner_id, owner_label, state_names) = &stateful[0];
            let current = active_states.get(owner_id).map(String::as_str);
            bar_items.push(
                label(owner_label)
                    .typography(caption)
                    .color(stc.text)
                    .weight(FontWeight::SemiBold)
                    .build(),
            );
            let make_seg = |key: String, text: String, is_active: bool, target: Option<String>| {
                View::new()
                    .key(key)
                    .role(Role::Tab)
                    .a11y_selected(is_active)
                    .focusable(true)
                    .label(format!("Preview state {text}"))
                    .style(
                        Style::new()
                            .row()
                            .align(AlignItems::Center)
                            .min_height(22.0)
                            .padding_vh(Space::Px(3.0), Space::Px(8.0))
                            .corner_radius(Radius::Md)
                            .background(if is_active {
                                stc.primary
                            } else {
                                Color::TRANSPARENT
                            })
                            .cursor(CursorStyle::Pointer)
                            .flex_shrink(0.0),
                    )
                    .hover_style(StyleOverride::new().background(if is_active {
                        stc.primary
                    } else {
                        stc.hover_overlay
                    }))
                    .focused_style(StyleOverride::new().border(1.0, stc.focus_ring))
                    .child(
                        label(&text)
                            .typography(caption)
                            .color(if is_active {
                                studio.button().primary_text.unwrap_or(Color::WHITE)
                            } else {
                                stc.text
                            })
                            .weight(if is_active {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Normal
                            })
                            .build(),
                    )
                    .on_click(clone!([self => st, owner_id => oid], move || {
                        st.set_node_state(&oid, target.as_deref())
                    }))
            };
            bar_items.push(make_seg(
                "preview-state-pill-default".to_string(),
                "Default".to_string(),
                current.is_none(),
                None,
            ));
            for name in state_names {
                bar_items.push(make_seg(
                    format!("preview-state-pill-{name}"),
                    name.clone(),
                    current == Some(name.as_str()),
                    Some(name.clone()),
                ));
            }
        } else {
            for (owner_id, owner_label, _) in &stateful {
                let current_label = active_states
                    .get(owner_id)
                    .map(String::as_str)
                    .unwrap_or("Default");
                bar_items.push(
                    Tooltip::new(format!("Cycle visual state on {owner_label}"))
                        .trigger(
                            widgets::button(format!("{owner_label}: {current_label}"))
                                .icon(lumina_ui::WidgetIcons::builtin().disclosure_right)
                                .variant(UiButtonVariant::Secondary)
                                .build()
                                .key(format!("preview-cycle-state-{owner_id}"))
                                .on_click(clone!([self => st, owner_id => oid], move || {
                                    st.cycle_node_state(&oid)
                                })),
                        )
                        .build()
                        .no_shrink(),
                );
            }
        }

        let _ = self.actions.revision().get();
        let cycle_tip = crate::keybindings::tooltip_with_shortcut(
            "Cycle visual states",
            &self.actions,
            crate::keybindings::PREVIEW_CYCLE_STATES,
        );
        bar_items.push(
            Tooltip::new(cycle_tip)
                .key("preview-cycle-all-tooltip")
                .trigger(
                    widgets::button("Cycle")
                        .variant(UiButtonVariant::Ghost)
                        .build()
                        .key("preview-cycle-states-btn")
                        .on_click(clone!([self => st_cycle], move || {
                            st_cycle.cycle_visible_states();
                        })),
                )
                .build(),
        );

        Some(
            View::new()
                .key("preview-state-bar")
                .role(Role::Toolbar)
                .label("Preview node states")
                .style(
                    Style::new()
                        .row()
                        .flex_shrink(0.0)
                        .align(AlignItems::Center)
                        .gap(Space::Xs)
                        .padding_vh(Space::Xs, Space::Sm)
                        .background(stc.surface)
                        .border(1.0, stc.border)
                        .corner_radius(Radius::Lg)
                        .pointer_events(true),
                )
                .children(bar_items),
        )
    }
}

fn subtree_has_states(node: &WidgetNode) -> bool {
    node.has_states()
        || node.children.iter().any(subtree_has_states)
        || node.states.values().any(subtree_has_states)
}

fn find_expanded_node(proj: &Project, node: &WidgetNode, target_id: &str) -> Option<WidgetNode> {
    if node.id.0 == target_id {
        return Some(node.clone());
    }
    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        if let Some(expanded) =
            crate::description::expand_component_instance_scoped(proj, node, &node.id.0, None)
        {
            return find_expanded_node(proj, &expanded, target_id);
        }
        return None;
    }
    for child in &node.children {
        if let Some(found) = find_expanded_node(proj, child, target_id) {
            return Some(found);
        }
    }
    for variant in node.states.values() {
        if let Some(found) = find_expanded_node(proj, variant, target_id) {
            return Some(found);
        }
    }
    None
}

fn collect_visible_stateful_nodes(
    proj: &Project,
    raw_node: &WidgetNode,
    active_states: &BTreeMap<String, String>,
    out: &mut Vec<(String, String, Vec<String>)>,
) {
    if raw_node.hidden {
        return;
    }
    if raw_node.has_states() {
        out.push((
            raw_node.id.0.clone(),
            raw_node.display_name().to_string(),
            raw_node.states.keys().cloned().collect(),
        ));
    }
    let effective = raw_node.resolve_active(active_states);
    if effective.hidden {
        return;
    }
    if matches!(effective.widget, Widget::ComponentInstance { .. }) {
        if let Some(expanded) = crate::description::expand_component_instance_scoped(
            proj,
            effective,
            &effective.id.0,
            None,
        ) {
            collect_visible_stateful_nodes(proj, &expanded, active_states, out);
        }
        return;
    }
    for child in &effective.children {
        collect_visible_stateful_nodes(proj, child, active_states, out);
    }
}

fn subtree_has_validation(
    proj: &Project,
    raw_node: &WidgetNode,
    active_states: &BTreeMap<String, String>,
) -> bool {
    if raw_node.hidden {
        return false;
    }
    let node = raw_node.resolve_active(active_states);
    if node.hidden {
        return false;
    }
    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        return crate::description::expand_component_instance_scoped(proj, node, &node.id.0, None)
            .is_some_and(|expanded| subtree_has_validation(proj, &expanded, active_states));
    }
    node.has_validation()
        || node
            .children
            .iter()
            .any(|c| subtree_has_validation(proj, c, active_states))
}

fn apply_nav_op(
    nav: &NavPath<usize>,
    target_idx: usize,
    mode: NavMode,
    transition_override: Option<NavTransitionKind>,
) {
    match (mode, transition_override) {
        (NavMode::Push, Some(tr)) => nav.push_with_transition(target_idx, tr.to_nav_transition()),
        (NavMode::Push, None) => nav.push(target_idx),
        (NavMode::Replace, Some(tr)) => {
            nav.replace_top_with_transition(target_idx, tr.to_nav_transition())
        }
        (NavMode::Replace, None) => nav.replace_top(target_idx),
        (NavMode::Reset, Some(tr)) => {
            nav.set_root_with_transition(target_idx, tr.to_nav_transition())
        }
        (NavMode::Reset, None) => nav.set_root(target_idx),
    }
}

// Suppress unused imports in minimal configurations.
const _: fn(Color, &NodeStyle) = |_, _| {};

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::Screen;
    use lumina::ViewTree;

    #[test]
    fn preview_navigation_push_replace_reset_and_escape_work() {
        let mut proj = Project::new("App");
        proj.screens = vec![
            Screen::start("Home"),
            Screen::new("Tasks"),
            Screen::new("Settings"),
        ];
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        assert!(preview.active.get_untracked());
        assert_eq!(preview.current_screen(), Some(0));
        assert_eq!(preview.stack_depth(), 1);

        preview.fire_action(&EventAction::navigate_to_configured(
            "Tasks",
            NavMode::Push,
            Some(NavTransitionKind::Fade),
        ));
        assert_eq!(preview.current_screen(), Some(1));
        assert_eq!(preview.stack_depth(), 2);

        preview.fire_action(&EventAction::navigate_to_with_mode(
            "Settings",
            NavMode::Replace,
        ));
        assert_eq!(preview.current_screen(), Some(2));
        assert_eq!(preview.stack_depth(), 2);

        // Escape pops back to Home.
        preview.handle_escape();
        assert_eq!(preview.current_screen(), Some(0));
        assert_eq!(preview.stack_depth(), 1);
        assert!(preview.active.get_untracked());

        // Escape at root exits Preview.
        preview.handle_escape();
        assert!(!preview.active.get_untracked());
    }

    #[test]
    fn preview_keeps_opening_viewport_size_across_screen_transitions() {
        let mut proj = crate::workspace::sample_project();
        // Switch only the first screen to Mobile (390x844); Tasks and Settings
        // stay at Desktop (880x620).
        proj.screens[0].width = 390.0;
        proj.screens[0].height = 844.0;

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        assert_eq!(preview.viewport_size(), (390.0, 844.0));

        let measure_artboard = |p: &PreviewState| {
            let root = View::new()
                .style(Style::new().column().width(1280.0).height(1200.0))
                .child(p.build());
            let mut tree = ViewTree::new(root).expect("preview tree");
            tree.compute_layout(1280.0, 1200.0).expect("layout");
            let id = tree.find_view_by_key("preview-artboard").expect("artboard");
            tree.get_bounds(id).expect("artboard bounds")
        };

        let before = measure_artboard(&preview);
        assert!(
            (before.width - 390.0).abs() < 1.0 && (before.height - 844.0).abs() < 1.0,
            "initial preview artboard should match Mobile: {before:?}"
        );

        // Navigating to a Desktop-sized screen via Push, Replace, or Reset must
        // keep the Mobile preview frame steady.
        preview.fire_action(&EventAction::navigate_to_with_mode("Tasks", NavMode::Push));
        assert_eq!(preview.current_screen(), Some(1));
        assert_eq!(preview.viewport_size(), (390.0, 844.0));
        let after_push = measure_artboard(&preview);
        assert!(
            (after_push.width - 390.0).abs() < 1.0 && (after_push.height - 844.0).abs() < 1.0,
            "artboard snapped away from Mobile after Push: {after_push:?}"
        );

        preview.fire_action(&EventAction::navigate_to_with_mode(
            "Settings",
            NavMode::Reset,
        ));
        assert_eq!(preview.current_screen(), Some(2));
        let after_reset = measure_artboard(&preview);
        assert!(
            (after_reset.width - 390.0).abs() < 1.0 && (after_reset.height - 844.0).abs() < 1.0,
            "artboard snapped away from Mobile after Reset: {after_reset:?}"
        );

        // Edge preview from a Mobile source to a Desktop target also holds the
        // source screen's dimensions.
        preview.open_edge_preview(0, 1, NavMode::Push, NavTransitionKind::SlidePush);
        assert_eq!(preview.viewport_size(), (390.0, 844.0));
    }

    #[test]
    fn preview_layout_has_hud_1px_divider_and_bounded_artboard() {
        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        let root = preview.build();

        let mut tree = ViewTree::new(root).expect("preview tree");
        tree.compute_layout(1280.0, 800.0).expect("layout");

        let hud_id = tree.find_view_by_key("preview-hud").expect("hud");
        let sep_id = tree.find_view_by_key("preview-sep").expect("sep");
        let stage_id = tree.find_view_by_key("preview-stage").expect("stage");
        let artboard_id = tree.find_view_by_key("preview-artboard").expect("artboard");

        let hud_b = tree.get_bounds(hud_id).expect("hud bounds");
        let sep_b = tree.get_bounds(sep_id).expect("sep bounds");
        let stage_b = tree.get_bounds(stage_id).expect("stage bounds");
        let artboard_b = tree.get_bounds(artboard_id).expect("artboard bounds");

        assert!((hud_b.height - HUD_H).abs() < 1.0);
        assert!((sep_b.height - 1.0).abs() < 0.1);
        assert!(
            (sep_b.y - hud_b.bottom()).abs() < 0.5,
            "preview HUD must sit flush against its separator (gap = {})",
            sep_b.y - hud_b.bottom()
        );
        assert!(
            (stage_b.y - sep_b.bottom()).abs() < 0.5,
            "preview stage must sit flush below its separator (gap = {})",
            stage_b.y - sep_b.bottom()
        );
        assert!(artboard_b.width > 300.0 && artboard_b.width <= stage_b.width);
        assert!(artboard_b.height > 300.0 && artboard_b.height <= stage_b.height);

        // With the secondary Accessibility Simulation toolbar open, every bar
        // and hairline must remain flush too.
        preview.sim_bar_open.set(true);
        let sim_tree = {
            let mut t = ViewTree::new(preview.build()).expect("preview sim tree");
            t.compute_layout(1280.0, 800.0).expect("sim layout");
            t
        };
        let sim_hud_b = sim_tree
            .get_bounds(sim_tree.find_view_by_key("preview-hud").expect("hud"))
            .expect("hud bounds");
        let sim_sep1_b = sim_tree
            .get_bounds(sim_tree.find_view_by_key("preview-sep").expect("sep"))
            .expect("sep bounds");
        let sim_bar_b = sim_tree
            .get_bounds(
                sim_tree
                    .find_view_by_key("preview-a11y-sim-bar")
                    .expect("sim bar"),
            )
            .expect("sim bar bounds");
        let sim_sep2_b = sim_tree
            .get_bounds(
                sim_tree
                    .find_view_by_key("preview-sim-sep")
                    .expect("sim sep"),
            )
            .expect("sim sep bounds");
        let sim_stage_b = sim_tree
            .get_bounds(sim_tree.find_view_by_key("preview-stage").expect("stage"))
            .expect("stage bounds");
        assert!((sim_sep1_b.y - sim_hud_b.bottom()).abs() < 0.5);
        assert!((sim_bar_b.y - sim_sep1_b.bottom()).abs() < 0.5);
        assert!((sim_sep2_b.y - sim_bar_b.bottom()).abs() < 0.5);
        assert!((sim_stage_b.y - sim_sep2_b.bottom()).abs() < 0.5);
    }

    #[test]
    fn preview_attaches_tooltips_and_runs_form_validation() {
        use crate::description::{
            TooltipConfig, TooltipPlacement, ValidationRule, ValidationTrigger, ValidationType,
        };

        let email = WidgetNode::new(Widget::TextInput {
            placeholder: "you@example.com".into(),
            value: "bad".into(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_tooltip(TooltipConfig {
            text: "Work email".into(),
            shortcut: Some("\u{2318}E".into()),
            placement: TooltipPlacement::Below,
        })
        .with_validation(vec![
            ValidationRule::new(ValidationType::Required, "Email required"),
            ValidationRule::new(ValidationType::Email, "Enter a valid email"),
        ])
        .with_validation_trigger(ValidationTrigger::OnBlur);
        let email_id = email.id.0.clone();

        let mut proj = Project::new("FormApp");
        proj.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(email);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // Build tree and confirm tooltip registration is attached in Preview mode.
        let tree = ViewTree::new(preview.build()).expect("preview tree");
        let tt_reg = tree
            .query_user_data::<lumina_ui::overlay::OverlayRegistration>()
            .find_map(|(_, _, r, _)| match r {
                lumina_ui::overlay::OverlayRegistration::Tooltip(t)
                    if matches!(
                        &t.content,
                        lumina_ui::overlay::TooltipContent::Text(s) if s == "Work email"
                    ) =>
                {
                    Some(t.clone())
                }
                _ => None,
            })
            .expect("tooltip registration should be present in preview");
        assert_eq!(tt_reg.shortcut.as_deref(), Some("\u{2318}E"));
        assert_eq!(tt_reg.placement, lumina_ui::overlay::Alignment::Bottom);

        // Validate screen fails on invalid email and surfaces error text on rebuild.
        let (ok, count) = preview.validate_current_screen();
        assert!(!ok);
        assert_eq!(count, 1);
        assert_eq!(
            preview.validation.result_untracked(&email_id).message(),
            Some("Enter a valid email")
        );

        let err_tree = ViewTree::new(preview.build()).expect("err preview tree");
        let mut saw_error = false;
        err_tree.for_each_view(|v| {
            if v.text_content()
                .is_some_and(|t| t.text == "Enter a valid email")
            {
                saw_error = true;
            }
        });
        assert!(saw_error, "preview should render validation error message");

        // Fixing the field value and re-validating clears the error.
        preview
            .widget_state
            .text_draft(&email_id, "")
            .set("alice@example.com");
        let (ok2, count2) = preview.validate_current_screen();
        assert!(ok2);
        assert_eq!(count2, 0);
        assert!(preview.validation.result_untracked(&email_id).is_valid());
    }

    #[test]
    fn preview_runs_guards_toasts_and_app_shortcuts() {
        use crate::description::{
            KeyboardShortcut, ShortcutModifier, ToastActionConfig, ToastReaction, ToastVariant,
        };

        let mut proj = Project::new("ReactPreview");
        proj.confirmation_guards.insert(
            "DeleteItem".into(),
            ConfirmationGuard {
                title: "Delete Item".into(),
                message: "This cannot be undone.".into(),
                variant: GuardVariant::Confirm,
                confirm_label: Some("Delete".into()),
                cancel_label: None,
                destructive: true,
                cancel_event: Some("DeleteCancelled".into()),
            },
        );
        proj.toast_reactions.insert(
            "DeleteItem".into(),
            ToastReaction {
                text: "Item deleted".into(),
                variant: ToastVariant::Info,
                duration_secs: 5.0,
                action: Some(ToastActionConfig {
                    label: "Undo".into(),
                    event: "UndoDelete".into(),
                }),
            },
        );
        proj.toast_reactions.insert(
            "DeleteCancelled".into(),
            ToastReaction::new("Deletion cancelled"),
        );
        proj.confirmation_guards.insert(
            "SaveFailed".into(),
            ConfirmationGuard {
                title: "Save Failed".into(),
                message: "Offline".into(),
                variant: GuardVariant::Alert,
                confirm_label: Some("OK".into()),
                cancel_label: None,
                destructive: false,
                cancel_event: None,
            },
        );
        proj.keyboard_shortcuts.push(KeyboardShortcut::new(
            "Delete",
            vec![ShortcutModifier::Cmd],
            "DeleteItem",
        ));

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // HUD exposes Shortcuts button when app shortcuts exist.
        let tree = ViewTree::new(preview.build()).expect("preview tree");
        assert!(
            tree.find_view_by_key("preview-shortcuts-btn").is_some(),
            "Shortcuts button should appear in HUD"
        );

        // Pressing Cmd+Delete fires DeleteItem → opens Confirm guard (does NOT toast yet).
        let primary_mods = Modifiers {
            meta: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            shift: false,
            alt: false,
        };
        assert!(preview.handle_shortcut_key(Key::Delete, primary_mods));
        assert!(preview.guard_visible.get_untracked());
        assert_eq!(
            preview.active_guard.get_untracked().map(|g| g.event_name),
            Some("DeleteItem".to_string())
        );

        // Cancel closes guard and chains cancel_event (`DeleteCancelled`).
        preview.cancel_active_guard();
        assert!(!preview.guard_visible.get_untracked());

        // Confirm closes guard and shows configured toast.
        preview.fire_named_event("DeleteItem");
        assert!(preview.guard_visible.get_untracked());
        preview.confirm_active_guard();
        assert!(!preview.guard_visible.get_untracked());

        // Alert guard opens and dismisses cleanly on Escape.
        preview.fire_named_event("SaveFailed");
        assert!(preview.guard_visible.get_untracked());
        preview.handle_escape();
        assert!(!preview.guard_visible.get_untracked());
        assert!(preview.active.get_untracked());

        // Cmd+/ toggles shortcut overlay and Escape closes it without exiting preview.
        assert!(preview.handle_shortcut_key(Key::Slash, primary_mods));
        assert!(preview.shortcut_overlay_visible.get_untracked());
        preview.handle_escape();
        assert!(!preview.shortcut_overlay_visible.get_untracked());
        assert!(preview.active.get_untracked());
    }

    #[test]
    fn preview_navigate_back_and_stacked_overlay_lifecycle() {
        let mut proj = Project::new("OverlayPreview");
        proj.screens = vec![
            Screen::start("Home"),
            Screen::new("Detail"),
            Screen::new_overlay("SettingsSheet", ScreenPresentation::sheet()),
            Screen::new_overlay("ConfirmModal", ScreenPresentation::modal()),
            Screen::new_overlay("Onboarding", ScreenPresentation::Fullscreen),
        ];

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        assert_eq!(preview.current_screen(), Some(0));
        assert_eq!(preview.overlay_depth(), 0);

        // NavigateTo pushes Detail, NavigateBack pops back to Home.
        preview.fire_action(&EventAction::navigate_to("Detail"));
        assert_eq!(preview.current_screen(), Some(1));
        assert_eq!(preview.stack_depth(), 2);
        preview.fire_action(&EventAction::navigate_back());
        assert_eq!(preview.current_screen(), Some(0));
        assert_eq!(preview.stack_depth(), 1);

        // Stack two overlays (Sheet, then Modal on top) and pop LIFO.
        preview.fire_action(&EventAction::present_overlay("SettingsSheet"));
        preview.fire_action(&EventAction::present_overlay("ConfirmModal"));
        assert_eq!(preview.overlay_depth(), 2);
        assert_eq!(preview.top_overlay_screen(), Some(3));

        // Headless layout verifies overlay stack mounts inside preview-artboard
        // and lifts scrim/cards strictly above underlying screen text.
        let mut tree = ViewTree::new(preview.build()).expect("preview overlay tree");
        tree.compute_layout(900.0, 800.0).expect("layout");
        let host_id = tree
            .find_view_by_key("preview-overlay-host")
            .expect("preview-overlay-host");
        let host_z = tree.get_style(host_id).expect("host style").z_index;
        assert!(
            host_z > 10.0,
            "overlay host must lift above underlying screen widgets: {host_z}"
        );
        let layer0_id = tree.find_view_by_key("preview-ov-1").expect("layer 0");
        let layer1_id = tree.find_view_by_key("preview-ov-2").expect("layer 1");
        let layer0_z = tree.get_style(layer0_id).expect("layer 0 style").z_index;
        let layer1_z = tree.get_style(layer1_id).expect("layer 1 style").z_index;
        assert!(
            layer1_z > layer0_z + 10.0,
            "stacked overlays must clear earlier overlay chrome: {layer0_z} vs {layer1_z}"
        );

        // DismissOverlay pops ConfirmModal, leaving SettingsSheet.
        preview.fire_action(&EventAction::dismiss_overlay());
        assert_eq!(preview.overlay_depth(), 1);
        assert_eq!(preview.top_overlay_screen(), Some(2));

        // Escape dismisses SettingsSheet without exiting preview.
        preview.handle_escape();
        assert_eq!(preview.overlay_depth(), 0);
        assert!(preview.active.get_untracked());

        // Fullscreen overlay is explicit-dismiss only — Escape does NOT dismiss it.
        preview.fire_action(&EventAction::present_overlay("Onboarding"));
        assert_eq!(preview.overlay_depth(), 1);
        preview.handle_escape();
        assert_eq!(preview.overlay_depth(), 1);
        preview.fire_action(&EventAction::dismiss_overlay());
        assert_eq!(preview.overlay_depth(), 0);

        // Launching Preview directly on an overlay screen opens underlying page + overlay.
        preview.open_at(Some(2));
        assert_eq!(preview.current_screen(), Some(0));
        assert_eq!(preview.top_overlay_screen(), Some(2));
        preview.fire_action(&EventAction::dismiss_overlay());
        assert_eq!(preview.overlay_depth(), 0);
        preview.restart();
        assert_eq!(preview.top_overlay_screen(), Some(2));
    }

    #[test]
    fn preview_cycles_node_states_and_renders_state_bar() {
        let mut proj = Project::new("PreviewStates");
        let card = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Feed")
            .with_child(WidgetNode::new(Widget::Label {
                text: "Feed items".into(),
            }))
            .with_state(
                "loading",
                WidgetNode::new(Widget::Spinner {
                    label: Some("Loading...".into()),
                    size: None,
                }),
            )
            .with_state(
                "error",
                WidgetNode::new(Widget::Button {
                    text: "Retry".into(),
                    variant: ButtonVariant::Primary,
                    icon: None,
                })
                .with_event("on_click", "RetryFeed"),
            );
        let card_id = card.id.0.clone();
        proj.screens[0].root.children.push(card);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // Floating state bar mounts with Default, error, loading pills.
        let mut tree = ViewTree::new(preview.build()).expect("preview states tree");
        tree.compute_layout(900.0, 800.0).expect("layout");
        assert!(tree.find_view_by_key("preview-state-bar").is_some());
        assert!(
            tree.find_view_by_key("preview-state-pill-default")
                .is_some()
        );
        assert!(tree.find_view_by_key("preview-state-pill-error").is_some());
        assert!(
            tree.find_view_by_key("preview-state-pill-loading")
                .is_some()
        );

        // Alt+S cycles Default -> error -> loading -> Default (BTreeMap order).
        let alt_mods = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        assert!(preview.handle_shortcut_key(Key::S, alt_mods));
        assert_eq!(
            preview
                .node_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("error")
        );
        assert!(preview.handle_shortcut_key(Key::S, alt_mods));
        assert_eq!(
            preview
                .node_states
                .get_untracked()
                .get(&card_id)
                .map(String::as_str),
            Some("loading")
        );
        assert!(preview.handle_shortcut_key(Key::S, alt_mods));
        assert!(preview.node_states.get_untracked().is_empty());

        // Restart resets node states to Default.
        preview.set_node_state(&card_id, Some("error"));
        preview.restart();
        assert!(preview.node_states.get_untracked().is_empty());
    }

    #[test]
    fn preview_viewport_switcher_resolves_responsive_overrides_live() {
        let mut proj = Project::new("PreviewResponsive");
        proj.screens[0].width = 880.0;
        proj.screens[0].height = 620.0;

        let mut sidebar = WidgetNode::new(Widget::Button {
            text: "Sidebar".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.hidden = Some(true);
        });
        let main_btn = WidgetNode::new(Widget::Button {
            text: "Content".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        proj.screens[0].root = WidgetNode::new(Widget::HStack { gap: Some(12.0) })
            .with_child(sidebar)
            .with_child(main_btn);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // Starts at Desktop (880x620 -> Regular): Sidebar is rendered and HUD has preset buttons.
        let mut tree = ViewTree::new(preview.build()).expect("preview desktop tree");
        tree.compute_layout(1280.0, 900.0).expect("desktop layout");
        assert!(tree.find_view_by_key("preview-vp-mobile").is_some());
        assert!(tree.find_view_by_key("preview-vp-flip").is_some());
        let mut saw_sidebar = false;
        tree.for_each_view(|v| {
            if v.a11y().label.as_deref() == Some("Sidebar") {
                saw_sidebar = true;
            }
        });
        assert!(saw_sidebar, "Sidebar should be visible at Desktop width");

        // Switch viewport to Mobile (390x844 -> Compact): Sidebar disappears.
        preview.viewport_size.set((390.0, 844.0));
        let mut mobile_tree = ViewTree::new(preview.build()).expect("preview mobile tree");
        mobile_tree
            .compute_layout(1280.0, 1000.0)
            .expect("mobile layout");
        let mut saw_sidebar_mobile = false;
        let mut saw_content_mobile = false;
        mobile_tree.for_each_view(|v| {
            if v.a11y().label.as_deref() == Some("Sidebar") {
                saw_sidebar_mobile = true;
            }
            if v.a11y().label.as_deref() == Some("Content") {
                saw_content_mobile = true;
            }
        });
        assert!(
            !saw_sidebar_mobile,
            "Compact-hidden Sidebar must disappear at Mobile viewport"
        );
        assert!(
            saw_content_mobile,
            "Content should remain visible on Mobile"
        );
    }

    #[test]
    fn icon_button_with_node_tooltip_registers_single_tooltip() {
        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(1)); // Tasks screen (has Back IconButton with Below tooltip)

        let tree = ViewTree::new(preview.build()).expect("preview tree");
        let back_tooltips: Vec<_> = tree
            .query_user_data::<lumina_ui::overlay::OverlayRegistration>()
            .filter_map(|(_, _, r, _)| match r {
                lumina_ui::overlay::OverlayRegistration::Tooltip(t)
                    if matches!(
                        &t.content,
                        lumina_ui::overlay::TooltipContent::Text(s) if s == "Back to Dashboard"
                    ) =>
                {
                    Some(t.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            back_tooltips.len(),
            1,
            "IconButton with an explicit node tooltip must not duplicate its built-in tooltip"
        );
        assert_eq!(
            back_tooltips[0].placement,
            lumina_ui::overlay::Alignment::Bottom
        );
    }

    #[test]
    fn preview_modal_over_task_list_is_hittable_and_above_scroll_container() {
        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(1)); // Tasks screen with Task List + ScrollView
        preview.fire_action(&EventAction::present_overlay("New Task"));

        let root = View::new()
            .style(Style::new().column().width(1280.0).height(900.0))
            .child(preview.build());
        let mut tree = ViewTree::new(root).expect("preview modal tree");
        tree.compute_layout(1280.0, 900.0).expect("layout");

        let card_id = tree
            .find_view_by_key("preview-ov-card-1")
            .expect("New Task modal card");
        let card_bounds = tree.get_bounds(card_id).expect("card bounds");
        assert!(
            card_bounds.width >= 300.0 && card_bounds.height >= 200.0,
            "modal card should lay out with full form dimensions: {card_bounds:?}"
        );

        // Clicking the center of the modal card must hit inside the modal card,
        // never falling through to the Task List or scrim behind it.
        let cx = card_bounds.x + card_bounds.width * 0.5;
        let cy = card_bounds.y + card_bounds.height * 0.5;
        let hit = tree.node_at(cx, cy).expect("modal center must hit a view");
        let mut cur = Some(hit);
        let mut inside_card = false;
        while let Some(id) = cur {
            if id == card_id {
                inside_card = true;
                break;
            }
            cur = tree.find_parent(id);
        }
        assert!(
            inside_card,
            "pointer hit at modal center ({cx}, {cy}) must land inside preview-ov-card-1"
        );
    }

    #[test]
    fn preview_toggle_updates_track_color_after_navigation_patch() {
        use lumina_ui::component::{self, process_partial_updates, sync_components};

        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0)); // Start on Dashboard

        let preview_for_comp = preview.clone();
        let root = component::component("live_preview_test", move || preview_for_comp.build());
        let mut tree = ViewTree::new(root).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("initial layout");
        sync_components(&tree);

        // Navigate to Settings via partial component update (mirrors live app).
        preview.fire_action(&EventAction::navigate_to_with_mode(
            "Settings",
            NavMode::Push,
        ));
        let nav_patched = process_partial_updates(&mut tree, |k, e| {
            panic!("nav patch {k} failed: {e}");
        });
        assert!(
            nav_patched >= 1,
            "navigation should patch live_preview_test"
        );
        tree.compute_layout(1280.0, 900.0).expect("settings layout");

        let mut ctx = lumina::InteractionContext::new();
        let track_bg = |t: &ViewTree, ctx: &mut lumina::InteractionContext| -> lumina::Color {
            lumina_ui::run_post_build(ctx);
            ctx.init_animations_from_tree(t, lumina::Transition::SMOOTH);
            ctx.settle_animations();
            let mut switch_id = None;
            t.for_each_view(|v| {
                if v.a11y().role == Role::Switch
                    && v.a11y().label.as_deref() == Some("Email digests")
                {
                    switch_id = Some(v.id());
                }
            });
            let sid = switch_id.expect("Email digests switch");
            let mut found = None;
            t.for_each_view(|v| {
                if found.is_none()
                    && t.find_parent(v.id()) == Some(sid)
                    && v.text_content().is_none()
                {
                    let mut s = t.get_style(v.id()).expect("track style").clone();
                    if let Some(interactive) = v.interactive_styles()
                        && let Some(key) = v.get_key()
                        && let Some(anim) = ctx.get_animation(key)
                        && let Some(sel) = interactive.selected().as_ref()
                        && anim.selected().position() > 0.0
                    {
                        s = s.apply_override(sel, anim.selected().position());
                    }
                    found = Some(s.background);
                }
            });
            found.expect("Email digests toggle track")
        };

        let before = track_bg(&tree, &mut ctx);
        // Find the Email digests node id from Settings and flip its preview signal.
        fn find_toggle_id(node: &WidgetNode, label: &str) -> Option<String> {
            if matches!(&node.widget, Widget::Toggle { label: l, .. } if l == label) {
                return Some(node.id.0.clone());
            }
            node.children.iter().find_map(|c| find_toggle_id(c, label))
        }
        let email_id = find_toggle_id(
            &preview.project.get_untracked().screens[2].root,
            "Email digests",
        )
        .expect("Email digests node");
        let toggle_sig = preview.widget_state.bool(&email_id, false);
        assert!(
            toggle_sig.get_untracked(),
            "Email digests bool signal should already be seeded as true"
        );
        toggle_sig.set(false);

        let toggle_patched = process_partial_updates(&mut tree, |k, e| {
            panic!("toggle patch {k} failed: {e}");
        });
        assert!(
            toggle_patched >= 1,
            "nested NavigationStack screen component must patch after parent patch"
        );
        let after = track_bg(&tree, &mut ctx);
        assert_ne!(
            before, after,
            "toggling Email digests must update the track fill color, not only the knob"
        );
    }

    #[test]
    fn phase4_simulation_modes_render_screen_reader_reduced_motion_hc_large_text_and_cvd() {
        let mut proj = Project::new("SimTest");
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Checkbox {
                label: "Agree".into(),
                checked: false,
            })
            .with_name("AgreeCheck"),
        );
        proj.screens[0]
            .root
            .children
            .push(WidgetNode::new(Widget::Spinner {
                size: Some(24.0),
                label: Some("Syncing".into()),
            }));
        proj.screens[0].root.children.push(
            WidgetNode::new(Widget::Button {
                text: "Continue".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            })
            .with_event("on_click", "ContinueClicked"),
        );

        let project = Signal::new(proj);
        let preview = PreviewState::new(project);
        preview.open_at(Some(0));

        // Enable all §4.3 simulation modes together.
        preview.set_simulation(AccessibilitySimulation {
            screen_reader: true,
            screen_reader_audio: false,
            reduced_motion: true,
            high_contrast: true,
            large_text: true,
            color_vision: ColorVisionMode::Deuteranopia,
            rtl_preview: false,
            preview_locale: None,
            pseudolocalize: false,
            ..AccessibilitySimulation::default()
        });

        assert_eq!(
            lumina_ui::preference_overrides().motion,
            Some(lumina::MotionPreference::Reduce)
        );
        assert!(preview.sr_current.get_untracked().is_some());

        // Step with Tab and activate checkbox with Space.
        assert!(preview.handle_shortcut_key(Key::Space, Modifiers::default()));
        assert!(preview.handle_shortcut_key(Key::Tab, Modifiers::default()));
        let current = preview.sr_current.get_untracked().expect("second stop");
        assert!(current.spoken.contains("Continue"));

        // Build full Preview view and verify layout with simulation bar + SR caption panel + pointer shield.
        let view = preview.build();
        let mut tree = lumina::ViewTree::new(view).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("preview layout");
        assert!(tree.find_view_by_key("preview-a11y-sim-bar").is_some());
        assert!(tree.find_view_by_key("preview-sr-caption-bar").is_some());
        assert!(tree.find_view_by_key("preview-sr-pointer-shield").is_some());

        // Closing Preview restores prior MotionPreference override cleanly.
        preview.close();
        assert_eq!(lumina_ui::preference_overrides().motion, None);
    }

    #[test]
    fn preview_wraps_routes_in_shared_shell_and_respects_opt_out() {
        let mut proj = Project::new("ShellPreview");
        let mut home = Screen::start("Home");
        home.root.children.push(WidgetNode::new(Widget::Label {
            text: "Home Body Content".into(),
        }));
        let mut login = Screen::new("Login");
        login.use_shell = false;
        login.root.children.push(WidgetNode::new(Widget::Label {
            text: "Standalone Login".into(),
        }));
        let mut shell = Screen::new_shell("App Shell");
        shell.root.children[0]
            .children
            .push(WidgetNode::new(Widget::Label {
                text: "Persistent Shell Banner".into(),
            }));
        proj.screens = vec![home, login, shell];

        let preview = PreviewState::new(Signal::new(proj));
        // Opening preview while editing the shell jumps to the start route (Home)
        // wrapped inside App Shell.
        preview.open_at(Some(2));
        assert_eq!(preview.nav.top(), Some(0));

        let collect_texts = |tree: &lumina::ViewTree| -> Vec<String> {
            let mut out = Vec::new();
            tree.for_each_view(|v| {
                if let Some(t) = v.text_content() {
                    out.push(t.text.clone());
                }
            });
            out
        };

        let home_tree = lumina::ViewTree::new(preview.build()).expect("home preview");
        let home_texts = collect_texts(&home_tree);
        assert!(
            home_texts.iter().any(|t| t == "Persistent Shell Banner"),
            "shell chrome should render around Home: {home_texts:?}"
        );
        assert!(
            home_texts.iter().any(|t| t == "Home Body Content"),
            "Home route content should mount inside RouteOutlet: {home_texts:?}"
        );

        // Navigating to Login (use_shell = false) omits the shell chrome.
        preview.nav.push_with_transition(1, NavTransition::None);
        let login_tree = lumina::ViewTree::new(preview.build()).expect("login preview");
        let login_texts = collect_texts(&login_tree);
        assert!(
            !login_texts.iter().any(|t| t == "Persistent Shell Banner"),
            "standalone Login must not render shell chrome: {login_texts:?}"
        );
        assert!(
            login_texts.iter().any(|t| t == "Standalone Login"),
            "Login content should render directly: {login_texts:?}"
        );
    }

    #[test]
    fn taskflow_shell_highlights_active_route_on_desktop_and_mobile() {
        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0)); // Dashboard (Desktop 880×620)

        let checked_buttons = |tree: &lumina::ViewTree| -> Vec<String> {
            let mut out = Vec::new();
            tree.for_each_view(|v| {
                if v.a11y().role == lumina::Role::Button
                    && v.a11y().checked == Some(true)
                    && let Some(lbl) = v.a11y().label.as_deref()
                    && matches!(lbl, "Dashboard" | "Tasks" | "Settings")
                {
                    out.push(lbl.to_string());
                }
            });
            out
        };

        // Desktop: Dashboard sidebar button is checked/highlighted.
        let dash_tree = lumina::ViewTree::new(preview.build()).expect("dash preview");
        assert_eq!(checked_buttons(&dash_tree), vec!["Dashboard"]);

        // Navigate to Tasks: Tasks sidebar button becomes highlighted, Dashboard clears.
        preview.nav.set_root_with_transition(1, NavTransition::None);
        let tasks_tree = lumina::ViewTree::new(preview.build()).expect("tasks preview");
        assert_eq!(checked_buttons(&tasks_tree), vec!["Tasks"]);

        // Switch viewport to Mobile (390×844 Compact): mobile bottom tab bar
        // IconButton for Tasks is highlighted via IconButton::active(true).
        preview.viewport_size.set((390.0, 844.0));
        let mobile_tasks_tree = lumina::ViewTree::new(preview.build()).expect("mobile tasks");
        assert_eq!(checked_buttons(&mobile_tasks_tree), vec!["Tasks"]);

        // Navigate to Settings on Mobile: Settings bottom tab lights up.
        preview.nav.set_root_with_transition(2, NavTransition::None);
        let mobile_settings_tree = lumina::ViewTree::new(preview.build()).expect("mobile settings");
        assert_eq!(checked_buttons(&mobile_settings_tree), vec!["Settings"]);
    }

    #[test]
    fn preview_overlay_transitions_drive_scrim_and_card_independently() {
        const DT: f32 = 1.0 / 60.0;
        let mut proj = Project::new("OverlayMotion");
        proj.screens = vec![
            Screen::new("Home"),
            Screen::new_overlay("ConfirmModal", ScreenPresentation::modal()),
            Screen::new_overlay("FilterSheet", ScreenPresentation::sheet()),
            Screen::new_overlay(
                "NavDrawer",
                ScreenPresentation::drawer(DrawerEdgeKind::Leading, 260.0),
            ),
        ];

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // 1. Modal: scrim fades without scaling; dialog layer scales + fades.
        preview.fire_action(&EventAction::present_overlay("ConfirmModal"));
        let mut tree = ViewTree::new(preview.build()).expect("modal tree");
        tree.compute_layout(900.0, 800.0).expect("modal layout");
        let mut ctx = lumina::InteractionContext::new();
        ctx.update_presence_animations(&mut tree, DT);

        let scrim_id = tree.find_view_by_key("preview-ov-scrim-1").expect("scrim");
        let modal_id = tree.find_view_by_key("preview-ov-1").expect("modal layer");
        let scrim_nt = tree
            .get_node_transform(scrim_id)
            .expect("scrim fades on enter");
        let modal_nt = tree
            .get_node_transform(modal_id)
            .expect("modal scales+fades on enter");
        assert!(scrim_nt.opacity < 1.0, "scrim should fade in");
        assert!(
            (scrim_nt.scale - 1.0).abs() < 1e-4,
            "scrim must not scale: {}",
            scrim_nt.scale
        );
        assert!(
            modal_nt.opacity >= 0.4 && modal_nt.opacity < 1.0,
            "modal should fade in from 0.4 like StandardResolver: {}",
            modal_nt.opacity
        );
        assert!(
            modal_nt.scale < 0.999,
            "modal layer must scale in from 0.97: {}",
            modal_nt.scale
        );

        // Backdrop outside the modal card still hits the scrim; the card itself
        // stays hittable through the pointer_events_none dialog wrapper.
        let scrim_bounds = tree.get_bounds(scrim_id).expect("scrim bounds");
        assert_eq!(
            tree.node_at(scrim_bounds.x + 8.0, scrim_bounds.y + 8.0),
            Some(scrim_id)
        );

        // 2. Sheet: slides vertically while its scrim stays stationary and fades.
        preview.fire_action(&EventAction::dismiss_overlay());
        preview.fire_action(&EventAction::present_overlay("FilterSheet"));
        tree.set_root(preview.build()).expect("sheet root");
        tree.compute_layout(900.0, 800.0).expect("sheet layout");
        ctx.update_presence_animations(&mut tree, DT);

        let sheet_scrim_id = tree
            .find_view_by_key("preview-ov-scrim-2")
            .expect("sheet scrim");
        let sheet_id = tree.find_view_by_key("preview-ov-2").expect("sheet layer");
        let sheet_card_id = tree
            .find_view_by_key("preview-ov-card-2")
            .expect("sheet card");
        let sheet_scrim_nt = tree
            .get_node_transform(sheet_scrim_id)
            .expect("sheet scrim fades");
        let sheet_nt = tree.get_node_transform(sheet_id).expect("sheet slides");
        assert!(
            sheet_scrim_nt.offset.1.abs() < 1e-3,
            "sheet scrim must not slide: {:?}",
            sheet_scrim_nt.offset
        );
        assert!(
            sheet_nt.offset.1 > 10.0,
            "sheet must slide up from bottom: {:?}",
            sheet_nt.offset
        );
        // Settle the slide-in so the sheet rests at its layout bounds before
        // hit-testing its center (mid-slide hit-testing follows the rendered offset).
        while ctx.update_presence_animations(&mut tree, DT) {}
        let sheet_card_bounds = tree.get_bounds(sheet_card_id).expect("sheet card bounds");
        let sheet_hit = tree
            .node_at(
                sheet_card_bounds.x + sheet_card_bounds.width * 0.5,
                sheet_card_bounds.y + sheet_card_bounds.height * 0.5,
            )
            .expect("sheet card must be hittable");
        assert!(
            std::iter::successors(Some(sheet_hit), |&id| tree.find_parent(id))
                .any(|id| id == sheet_card_id),
            "hit on sheet surface must land inside preview-ov-card-2"
        );

        // 3. Leading Drawer: slides in horizontally from the left edge.
        preview.fire_action(&EventAction::dismiss_overlay());
        preview.fire_action(&EventAction::present_overlay("NavDrawer"));
        tree.set_root(preview.build()).expect("drawer root");
        tree.compute_layout(900.0, 800.0).expect("drawer layout");
        ctx.update_presence_animations(&mut tree, DT);

        let drawer_id = tree.find_view_by_key("preview-ov-3").expect("drawer layer");
        let drawer_nt = tree.get_node_transform(drawer_id).expect("drawer slides");
        assert!(
            drawer_nt.offset.0 < -10.0,
            "leading drawer must slide in from the left: {:?}",
            drawer_nt.offset
        );

        // 4. Simulated reduced motion disables overlay presence animations.
        preview.fire_action(&EventAction::dismiss_overlay());
        let mut sim = preview.simulation.get_untracked();
        sim.reduced_motion = true;
        preview.set_simulation(sim);
        preview.fire_action(&EventAction::present_overlay("ConfirmModal"));

        let mut rm_tree = ViewTree::new(preview.build()).expect("reduced-motion tree");
        rm_tree.compute_layout(900.0, 800.0).expect("rm layout");
        let mut rm_ctx = lumina::InteractionContext::new();
        rm_ctx.update_presence_animations(&mut rm_tree, DT);
        let rm_scrim_id = rm_tree
            .find_view_by_key("preview-ov-scrim-4")
            .expect("rm scrim");
        let rm_modal_id = rm_tree
            .find_view_by_key("preview-ov-4")
            .expect("rm modal layer");
        assert!(
            rm_tree.get_node_transform(rm_scrim_id).is_none(),
            "reduced-motion preview scrim must snap without animating"
        );
        assert!(
            rm_tree.get_node_transform(rm_modal_id).is_none(),
            "reduced-motion preview modal must snap without animating"
        );
    }

    #[test]
    fn preview_new_task_modal_fades_out_on_cancel() {
        use lumina_ui::component::{self, process_partial_updates, sync_components};
        const DT: f32 = 1.0 / 60.0;

        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        let preview_for_comp = preview.clone();
        let root =
            component::component("live_preview_modal_exit", move || preview_for_comp.build());
        let mut tree = ViewTree::new(root).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("initial layout");
        sync_components(&tree);

        let mut ctx = lumina::InteractionContext::new();
        // Open TaskFlow's New Task modal via the component patch path.
        preview.fire_action(&EventAction::present_overlay("New Task"));
        assert!(
            process_partial_updates(&mut tree, |k, e| panic!("open patch {k} failed: {e}")) >= 1
        );
        tree.compute_layout(1280.0, 900.0).expect("open layout");
        while ctx.update_presence_animations(&mut tree, DT) {}
        // Render one frame so scene_cache holds the modal's and scrim's fragments.
        let _ = tree.generate_clipped_scene(&ctx, 1.0);

        // Cancel dismisses the overlay via patch_subtree; exit ghosts must keep
        // animating for multiple frames before idling.
        preview.fire_action(&EventAction::dismiss_overlay());
        assert!(
            process_partial_updates(&mut tree, |k, e| panic!("cancel patch {k} failed: {e}")) >= 1
        );
        tree.compute_layout(1280.0, 900.0).expect("cancel layout");

        assert!(
            tree.has_active_presence(&ctx),
            "cancelling New Task modal must start an exit animation instead of snapping"
        );
        let mut exit_frames = 0;
        while ctx.update_presence_animations(&mut tree, DT) {
            exit_frames += 1;
            assert!(exit_frames < 600, "modal exit did not settle in 10s");
        }
        assert!(
            exit_frames >= 2,
            "modal exit should animate over multiple frames, got {exit_frames}"
        );
        assert!(!tree.has_active_presence(&ctx));
    }

    #[test]
    fn preview_color_picker_renders_real_widget_not_placeholder() {
        use lumina::ViewTree;

        let mut project = Project::new("ColorPickerPreview");
        let picker_node = WidgetNode::new(Widget::ColorPicker);
        let picker_key = format!("pv-{}", picker_node.id.0);
        project.screens[0].root.children.push(picker_node);

        let proj_sig = Signal::new(project);
        let preview = PreviewState::new(proj_sig);
        preview.open_at(Some(0));

        let mut tree = ViewTree::new(preview.build()).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("layout");

        let mut saw_placeholder = false;
        let mut picker_id = None;
        tree.for_each_view(|v| {
            if v.text_content().is_some_and(|t| t.text == "Color Picker") {
                saw_placeholder = true;
            }
            if v.get_key() == Some(picker_key.as_str()) {
                picker_id = Some(v.id());
            }
        });

        assert!(
            !saw_placeholder,
            "Preview must render a real ColorPicker widget, not a placeholder box"
        );
        let pid = picker_id.expect("expected ColorPicker view in preview tree");
        let picker_style = tree.get_style(pid).expect("picker style");
        assert_eq!(
            picker_style.width,
            Dimension::Percent(100.0),
            "ColorPicker in Preview should share Canvas's 100% default width fill"
        );
        let mut picker_child_count = 0usize;
        tree.for_each_view(|v| {
            if tree.find_parent(v.id()) == Some(pid) {
                picker_child_count += 1;
            }
        });
        assert!(
            picker_child_count >= 2,
            "real ColorPicker should have multiple interactive child controls, got {picker_child_count}"
        );
    }

    #[test]
    fn preview_date_picker_and_calendar_are_live_and_validated() {
        use lumina::ViewTree;

        let mut project = Project::new("DatePreview");
        let dp_node = WidgetNode::new(Widget::DatePicker {
            value: Some("2026-12-19".into()),
            placeholder: "Pick a date".into(),
            editable: true,
            clearable: true,
            show_today: true,
            monday_first: false,
            calendar_system: None,
            min_date: Some("2026-12-01".into()),
            max_date: Some("2026-12-31".into()),
        })
        .with_validation(vec![crate::description::ValidationRule::new(
            crate::description::ValidationType::Required,
            "Date required",
        )]);
        let dp_id = dp_node.id.0.clone();
        let cal_node = WidgetNode::new(Widget::Calendar {
            value: Some("2026-12-10".into()),
            range_mode: true,
            range_end: Some("2026-12-18".into()),
            show_today: true,
            show_clear: true,
            monday_first: true,
            calendar_system: None,
            min_date: None,
            max_date: None,
        });
        let cal_id = cal_node.id.0.clone();
        project.screens[0].root.children.push(dp_node);
        project.screens[0].root.children.push(cal_node);

        let preview = PreviewState::new(Signal::new(project));
        preview.open_at(Some(0));

        let mut tree = ViewTree::new(preview.build()).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("layout");

        assert!(
            tree.find_view_by_key(&format!("preview-dp-{dp_id}"))
                .is_some(),
            "expected live DatePicker in preview tree"
        );
        assert!(
            tree.find_view_by_key(&format!("preview-cal-{cal_id}"))
                .is_some(),
            "expected live Calendar in preview tree"
        );

        let mut saw_month = false;
        tree.for_each_view(|v| {
            if v.text_content().is_some_and(|t| t.text == "December 2026") {
                saw_month = true;
            }
        });
        assert!(saw_month, "expected December 2026 header in live Calendar");

        let dp_node_ref = preview.project.get_untracked().screens[0].root.children[0].clone();
        assert_eq!(
            preview.current_input_value(&dp_node_ref, &dp_id),
            "2026-12-19",
            "current_input_value must read live DatePicker ISO value for validation"
        );
    }

    #[test]
    fn preview_respects_shared_preview_pole_on_open() {
        use lumina::ViewTree;
        use lumina_ui::theme::{EmberTheme, SolsticeTheme, Theme as _};

        use crate::description::{AppTheme, AppearanceMode};
        use crate::theme_editor::ThemePole;

        let artboard_bg = |preview: &PreviewState| -> Color {
            let tree = ViewTree::new(preview.build()).expect("preview tree");
            let id = tree
                .find_view_by_key("preview-artboard")
                .expect("preview-artboard");
            tree.get_style(id).expect("artboard style").background
        };

        // 1. Adaptive project with Ember in Dark slot, opened from Dark pole -> Ember.
        let mut proj = crate::workspace::sample_project();
        proj.dark_app_theme = Some(AppTheme::Ember);
        let pole = Signal::new(ThemePole::Dark);
        let preview = PreviewState::new(Signal::new(proj)).with_preview_pole(pole.clone());
        preview.open_at(Some(0));
        assert!(preview.is_dark_mode());
        assert_eq!(artboard_bg(&preview), EmberTheme::new().colors().background);

        // 2. Adaptive project with a dark theme placed in the Light slot, opened from
        //    Light pole -> stays on Light pole (Ember) instead of jumping to Obsidian.
        let mut legacy = crate::workspace::sample_project();
        legacy.app_theme = AppTheme::Ember;
        legacy.dark_app_theme = Some(AppTheme::Obsidian);
        pole.set(ThemePole::Light);
        let legacy_preview = PreviewState::new(Signal::new(legacy)).with_preview_pole(pole.clone());
        legacy_preview.open_at(Some(0));
        assert!(!legacy_preview.is_dark_mode());
        assert_eq!(
            artboard_bg(&legacy_preview),
            EmberTheme::new().colors().background
        );

        // 3. Single-mode dark theme ignores Light pole and opens in Solstice.
        let mut single = crate::workspace::sample_project();
        single.appearance_mode = AppearanceMode::Single;
        single.app_theme = AppTheme::Solstice;
        pole.set(ThemePole::Light);
        let single_preview = PreviewState::new(Signal::new(single)).with_preview_pole(pole);
        single_preview.open_at(Some(0));
        assert!(single_preview.is_dark_mode());
        assert_eq!(
            artboard_bg(&single_preview),
            SolsticeTheme::new().colors().background
        );
    }

    #[test]
    fn preview_glass_light_and_dark_overlays_blur_without_double_stacking() {
        use lumina::ViewTree;

        use crate::description::{AppTheme, AppearanceMode, DrawerEdgeKind, ScreenPresentation};

        for app_theme in [AppTheme::GlassLight, AppTheme::GlassDark] {
            let mut proj = crate::workspace::sample_project();
            proj.appearance_mode = AppearanceMode::Single;
            proj.app_theme = app_theme.clone();

            let bare_modal = Screen {
                name: "BareModal".to_string(),
                root: WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Bare body".to_string(),
                    }),
                ),
                presentation: ScreenPresentation::modal(),
                ..Screen::new("BareModal")
            };
            let filter_sheet = Screen::new_overlay("FilterSheet", ScreenPresentation::sheet());
            let nav_drawer = Screen::new_overlay(
                "NavDrawer",
                ScreenPresentation::drawer(DrawerEdgeKind::Leading, 260.0),
            );
            let new_task_root_key = format!("pv-{}", proj.screens[3].root.id.0);
            let drawer_root_key = format!("pv-{}", nav_drawer.root.id.0);
            proj.screens.extend([bare_modal, filter_sheet, nav_drawer]);

            let preview = PreviewState::new(Signal::new(proj));
            preview.open_at(Some(0));

            let has_blur = |tree: &ViewTree, key: &str| -> bool {
                let id = tree
                    .find_view_by_key(key)
                    .unwrap_or_else(|| panic!("{app_theme:?}: missing view {key}"));
                tree.get_style(id)
                    .and_then(|s| s.inline_material.as_deref())
                    .is_some_and(|m| m.quad().backdrop_blur_enabled())
            };

            // 1. Panel-rooted modal (TaskFlow's New Task): card wrapper stays
            //    surface-free while the root Panel owns the single glass blur.
            preview.fire_action(&EventAction::present_overlay("New Task"));
            let mut tree = ViewTree::new(preview.build()).expect("new task modal tree");
            tree.compute_layout(1280.0, 900.0).expect("new task layout");
            let card_style = tree
                .get_style(tree.find_view_by_key("preview-ov-card-1").expect("card 1"))
                .expect("card 1 style");
            assert!(
                card_style.background.alpha() == 0.0 && card_style.inline_material.is_none(),
                "{app_theme:?}: Panel-rooted modal wrapper must not double-wrap with a second surface"
            );
            assert!(
                has_blur(&tree, &new_task_root_key),
                "{app_theme:?}: New Task modal root Panel must carry backdrop blur"
            );
            preview.fire_action(&EventAction::dismiss_overlay());

            // 2. Bare VStack-rooted modal: fallback chrome applies GlassTheme's
            //    dialog material with backdrop blur over transparent fill.
            preview.fire_action(&EventAction::present_overlay("BareModal"));
            let mut tree = ViewTree::new(preview.build()).expect("bare modal tree");
            tree.compute_layout(1280.0, 900.0)
                .expect("bare modal layout");
            let bare_style = tree
                .get_style(tree.find_view_by_key("preview-ov-card-2").expect("card 2"))
                .expect("card 2 style");
            assert_eq!(
                bare_style.background,
                Color::TRANSPARENT,
                "{app_theme:?}: glass fallback modal must clear background so blur shows through"
            );
            assert!(
                has_blur(&tree, "preview-ov-card-2"),
                "{app_theme:?}: bare modal fallback surface must carry backdrop blur"
            );
            preview.fire_action(&EventAction::dismiss_overlay());

            // 3. Sheet overlay: outer sheet chrome carries backdrop blur behind
            //    both the grabber bar and the VStack body.
            preview.fire_action(&EventAction::present_overlay("FilterSheet"));
            let mut tree = ViewTree::new(preview.build()).expect("sheet tree");
            tree.compute_layout(1280.0, 900.0).expect("sheet layout");
            let sheet_style = tree
                .get_style(tree.find_view_by_key("preview-ov-card-3").expect("card 3"))
                .expect("card 3 style");
            assert_eq!(sheet_style.background, Color::TRANSPARENT);
            assert!(
                has_blur(&tree, "preview-ov-card-3"),
                "{app_theme:?}: sheet overlay surface must carry backdrop blur"
            );
            preview.fire_action(&EventAction::dismiss_overlay());

            // 4. Full-height Panel drawer: outer wrapper skips duplicate surface
            //    while the root Panel provides the blurred glass.
            preview.fire_action(&EventAction::present_overlay("NavDrawer"));
            let mut tree = ViewTree::new(preview.build()).expect("drawer tree");
            tree.compute_layout(1280.0, 900.0).expect("drawer layout");
            let drawer_style = tree
                .get_style(tree.find_view_by_key("preview-ov-card-4").expect("card 4"))
                .expect("card 4 style");
            assert!(
                drawer_style.background.alpha() == 0.0 && drawer_style.inline_material.is_none(),
                "{app_theme:?}: full-height Panel drawer wrapper must not stack glass-on-glass"
            );
            assert!(
                has_blur(&tree, &drawer_root_key),
                "{app_theme:?}: drawer root Panel must carry backdrop blur"
            );
        }
    }

    #[test]
    fn preview_state_bar_does_not_shift_or_overlap_artboard_across_screens() {
        use lumina::ViewTree;

        let proj = crate::workspace::sample_project();
        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        for (vw, vh) in [(1280.0, 800.0), (1280.0, 680.0)] {
            // 1. Dashboard (no states)
            preview.trigger_nav("Dashboard", NavMode::Reset, None);
            let mut dash_tree = ViewTree::new(preview.build()).expect("dashboard tree");
            dash_tree.compute_layout(vw, vh).expect("dashboard layout");
            assert!(
                dash_tree.find_view_by_key("preview-state-bar").is_none(),
                "Dashboard has no stateful nodes"
            );
            let dash_artboard = dash_tree
                .get_bounds(
                    dash_tree
                        .find_view_by_key("preview-artboard")
                        .expect("dashboard artboard"),
                )
                .expect("dashboard artboard bounds");

            // 2. Tasks (has stateful nodes -> state bar appears above stage)
            preview.trigger_nav("Tasks", NavMode::Reset, None);
            let mut tasks_tree = ViewTree::new(preview.build()).expect("tasks tree");
            tasks_tree.compute_layout(vw, vh).expect("tasks layout");
            let tasks_artboard = tasks_tree
                .get_bounds(
                    tasks_tree
                        .find_view_by_key("preview-artboard")
                        .expect("tasks artboard"),
                )
                .expect("tasks artboard bounds");
            let bar_id = tasks_tree
                .find_view_by_key("preview-state-bar")
                .expect("Tasks screen must render preview-state-bar");
            let bar_bounds = tasks_tree
                .get_bounds(bar_id)
                .expect("preview-state-bar bounds");

            assert!(
                (dash_artboard.x - tasks_artboard.x).abs() < 0.01
                    && (dash_artboard.y - tasks_artboard.y).abs() < 0.01
                    && (dash_artboard.width - tasks_artboard.width).abs() < 0.01
                    && (dash_artboard.height - tasks_artboard.height).abs() < 0.01,
                "artboard shifted at {vw}x{vh}: dashboard={dash_artboard:?}, tasks={tasks_artboard:?}"
            );
            assert!(
                bar_bounds.height > 10.0 && bar_bounds.bottom() <= tasks_artboard.y,
                "state bar must sit cleanly above artboard at {vw}x{vh}: bar={bar_bounds:?}, artboard={tasks_artboard:?}"
            );

            // State bar itself must remain hittable despite pointer_events_none on its host.
            let hit = tasks_tree
                .node_at(
                    bar_bounds.x + bar_bounds.width * 0.5,
                    bar_bounds.y + bar_bounds.height * 0.5,
                )
                .expect("state bar center must hit a view");
            let mut cur = Some(hit);
            let mut inside_bar = false;
            while let Some(id) = cur {
                if id == bar_id {
                    inside_bar = true;
                    break;
                }
                cur = tasks_tree.find_parent(id);
            }
            assert!(
                inside_bar,
                "pointer hit at state bar center must land inside preview-state-bar"
            );
        }
    }

    #[test]
    fn modal_width_and_elevated_overlay_panel_match_presentation() {
        use crate::description::{AppTheme, DEFAULT_MODAL_MAX_WIDTH};
        use lumina::ViewTree;

        // 1. Sample project's New Task modal uses explicit DEFAULT_MODAL_MAX_WIDTH
        //    and elevates its root Panel so ObsidianTheme also blurs it.
        let mut proj = crate::workspace::sample_project();
        let new_task_screen = proj
            .screens
            .iter()
            .find(|s| s.name == "New Task")
            .expect("New Task overlay screen");
        assert_eq!(
            new_task_screen.presentation,
            ScreenPresentation::Modal {
                max_width: Some(DEFAULT_MODAL_MAX_WIDTH),
                max_height: None,
            }
        );
        let new_task_root_key = format!("pv-{}", new_task_screen.root.id.0);

        proj.set_adaptive_builtin_theme(AppTheme::Obsidian);
        let preview = PreviewState::new(Signal::new(proj.clone()));
        preview.dark_mode.set(true);
        preview.open_at(Some(0));
        preview.fire_action(&EventAction::present_overlay("New Task"));

        let mut tree = ViewTree::new(preview.build()).expect("modal tree");
        tree.compute_layout(1280.0, 900.0).expect("modal layout");
        let card_bounds = tree
            .get_bounds(tree.find_view_by_key("preview-ov-card-1").expect("card 1"))
            .expect("card 1 bounds");
        assert!(
            (card_bounds.width - DEFAULT_MODAL_MAX_WIDTH).abs() < 1.0,
            "default modal must lay out at DEFAULT_MODAL_MAX_WIDTH ({DEFAULT_MODAL_MAX_WIDTH}), got {}",
            card_bounds.width
        );
        let root_style = tree
            .get_style(
                tree.find_view_by_key(&new_task_root_key)
                    .expect("New Task root Panel"),
            )
            .expect("New Task root style");
        assert!(
            root_style.backdrop_blur > 0.0
                || root_style
                    .inline_material
                    .as_ref()
                    .and_then(|m| m.to_config().backdrop)
                    .is_some_and(|b| b.blur_radius > 0.0),
            "elevated overlay root Panel must carry blur on ObsidianTheme"
        );

        // 2. When max_width is explicitly None, Preview must NOT invent a hidden
        //    420px cap: a `width: 100%` modal stretches to the artboard width,
        //    matching `lumina_ui::Presentation::Modal { max_width: None }` 1:1.
        let mut unbounded_proj = proj;
        if let Some(s) = unbounded_proj
            .screens
            .iter_mut()
            .find(|s| s.name == "New Task")
        {
            s.presentation = ScreenPresentation::Modal {
                max_width: None,
                max_height: None,
            };
        }
        let artboard_w = unbounded_proj.screens[0].width;
        let unbounded_preview = PreviewState::new(Signal::new(unbounded_proj));
        unbounded_preview.open_at(Some(0));
        unbounded_preview.fire_action(&EventAction::present_overlay("New Task"));
        let mut unbounded_tree = ViewTree::new(unbounded_preview.build()).expect("unbounded tree");
        unbounded_tree
            .compute_layout(1280.0, 900.0)
            .expect("unbounded layout");
        let unbounded_bounds = unbounded_tree
            .get_bounds(
                unbounded_tree
                    .find_view_by_key("preview-ov-card-1")
                    .expect("unbounded card 1"),
            )
            .expect("unbounded card bounds");
        // Artboard frame has a 1px border on each side, so inner width is artboard_w - 2.
        let inner_artboard_w = artboard_w - 2.0;
        assert!(
            (unbounded_bounds.width - inner_artboard_w).abs() < 1.0,
            "unbounded modal with width: 100% must span inner artboard ({inner_artboard_w}), got {}",
            unbounded_bounds.width
        );
    }

    #[test]
    fn preview_reusable_components_isolate_state_fire_events_and_splice_slots() {
        use crate::description::{
            ComponentDef, ComponentEventDef, ComponentPropDef, ComponentPropValue, RepeaterBinding,
            Screen,
        };

        // Build a reusable Card component with:
        // - `title` prop bound to a Label
        // - `checked` stateful Checkbox
        // - `on_open` exposed ComponentEvent on a Button
        // - `ComponentSlot` for caller-supplied children
        let mut comp = ComponentDef::new("Task Card");
        comp.props = vec![ComponentPropDef::string("title", "Default Title")];
        comp.events = vec![ComponentEventDef::new("on_open")];

        let cb_node = WidgetNode::new(Widget::Checkbox {
            label: "Done".into(),
            checked: false,
        })
        .with_name("DoneBox");
        let cb_master_id = cb_node.id.0.clone();

        let mut btn_node = WidgetNode::new(Widget::Button {
            text: "Open".into(),
            variant: crate::description::ButtonVariant::Primary,
            icon: None,
        })
        .with_name("OpenBtn");
        btn_node
            .events
            .insert("on_click".into(), EventAction::component_event("on_open"));
        let btn_master_id = btn_node.id.0.clone();

        let slot_node = WidgetNode::new(Widget::ComponentSlot);
        comp.root = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_child(
                WidgetNode::new(Widget::Label {
                    text: "Default Title".into(),
                })
                .with_binding("text", "props.title"),
            )
            .with_child(cb_node)
            .with_child(btn_node)
            .with_child(slot_node);
        let comp_id = comp.id.clone();

        // Instance 1: wired to navigate to "Detail", with a slotted child Label
        let slot_child = WidgetNode::new(Widget::Label {
            text: "Extra slot content".into(),
        });
        let slot_child_id = slot_child.id.0.clone();

        let mut inst1 = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id.clone(),
            overrides: BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Alpha".into()),
            )]),
        })
        .with_child(slot_child);
        inst1
            .events
            .insert("on_open".into(), EventAction::navigate_to("Detail"));
        let inst1_id = inst1.id.0.clone();

        // Instance 2: no event, different title override
        let inst2 = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id.clone(),
            overrides: BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Beta".into()),
            )]),
        });
        let inst2_id = inst2.id.0.clone();

        // Instance 3 inside a Repeater with 2 items
        let mut rep_inst = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id,
            overrides: BTreeMap::new(),
        })
        .with_binding("title", "row.name");
        let rep_inst_id = rep_inst.id.0.clone();
        rep_inst.name = Some("RowCard".into());
        inst1.name = Some("AlphaCard".into());

        let rep_container = WidgetNode::new(Widget::VStack { gap: Some(4.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.rows".into(),
                item_var: "row".into(),
                key: Some("id".into()),
                sample_count: 2,
                sample_data: Some(vec![
                    serde_json::json!({ "id": 1, "name": "Row One" }),
                    serde_json::json!({ "id": 2, "name": "Row Two" }),
                ]),
            })
            .with_child(rep_inst);

        let mut home = Screen::new("Home");
        home.width = 800.0;
        home.height = 600.0;
        home.is_start = true;
        home.root = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_child(inst1)
            .with_child(inst2)
            .with_child(rep_container);

        let mut detail = Screen::new("Detail");
        detail.width = 800.0;
        detail.height = 600.0;

        let mut proj = Project::new("Component Preview");
        proj.components.push(comp);
        proj.screens = vec![home, detail];

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        let mut tree = ViewTree::new(preview.build()).expect("component preview tree");
        tree.compute_layout(1200.0, 800.0)
            .expect("component preview layout");

        // Slot child retains its own `pv-<slot_child_id>` view key.
        assert!(
            tree.find_view_by_key(&format!("pv-{slot_child_id}"))
                .is_some(),
            "slotted child must render with its own view key"
        );

        // Verify resolved prop text labels rendered for inst1 ("Alpha"), inst2 ("Beta"),
        // and both repeater rows ("Row One", "Row Two").
        let mut rendered_texts = Vec::new();
        tree.for_each_view(|v| {
            if let Some(t) = v.text_content() {
                rendered_texts.push(t.text.clone());
            }
        });
        for expected in ["Alpha", "Beta", "Row One", "Row Two", "Extra slot content"] {
            assert!(
                rendered_texts.iter().any(|t| t == expected),
                "expected `{expected}` in rendered preview texts, got: {rendered_texts:?}"
            );
        }

        // Master checkboxes under inst1, inst2, and both repeater rows all have distinct keys.
        let cb1_key = format!("{inst1_id}::{cb_master_id}");
        let cb2_key = format!("{inst2_id}::{cb_master_id}");
        let rep_cb0_key = format!("{rep_inst_id}::{cb_master_id}#0");
        let rep_cb1_key = format!("{rep_inst_id}::{cb_master_id}#1");

        // Flip inst1's checkbox state and verify inst2 + repeater rows stay false.
        preview.widget_state.bool(&cb1_key, false).set(true);
        assert!(preview.widget_state.bool(&cb1_key, false).get_untracked());
        assert!(!preview.widget_state.bool(&cb2_key, false).get_untracked());
        assert!(
            !preview
                .widget_state
                .bool(&rep_cb0_key, false)
                .get_untracked()
        );
        assert!(
            !preview
                .widget_state
                .bool(&rep_cb1_key, false)
                .get_untracked()
        );

        // Clicking inst1's exposed button navigates to "Detail" (screen index 1).
        let _ = btn_master_id;
        let mut first_open_btn = None;
        tree.for_each_view(|v| {
            if first_open_btn.is_none()
                && v.a11y().role == Role::Button
                && v.a11y().label.as_deref() == Some("Open")
            {
                first_open_btn = Some(v.id());
            }
        });
        let btn1_id = first_open_btn.expect("inst1 Open button must render");
        assert!(
            tree.dispatch_click(btn1_id),
            "dispatch_click on inst1 exposed button should invoke handler"
        );
        assert_eq!(
            preview.current_screen(),
            Some(1),
            "clicking exposed ComponentEvent button on inst1 should navigate to Detail"
        );
    }

    #[test]
    fn preview_secondary_window_respects_single_and_multi_instance_and_closes_on_back() {
        let mut proj = Project::new("MultiWinPreview");
        let mut inspector = Screen::new("Inspector");
        inspector.presentation = ScreenPresentation::window();
        let close_btn = WidgetNode::new(Widget::Button {
            text: "Done".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        })
        .with_style(NodeStyle::default());
        let mut close_btn = close_btn;
        close_btn
            .events
            .insert("on_click".into(), EventAction::navigate_back());
        inspector.root.children.push(close_btn);

        let mut notes = Screen::new("Notes");
        notes.presentation = ScreenPresentation::Window {
            title: Some("Scratchpad".into()),
            open_on_launch: false,
            allow_multiple: true,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: crate::description::WindowChrome::default(),
        };
        proj.screens.extend([inspector, notes]);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // Single-instance window opens once and deduplicates repeat triggers.
        preview.fire_action(&EventAction::navigate_to("Inspector"));
        assert_eq!(preview.floating_windows.get_untracked().len(), 1);
        assert_eq!(preview.current_screen(), Some(0));
        preview.fire_action(&EventAction::navigate_to("Inspector"));
        assert_eq!(
            preview.floating_windows.get_untracked().len(),
            1,
            "single-instance window must not open duplicates"
        );

        // Multi-instance window opens a new frame on each trigger.
        preview.fire_action(&EventAction::navigate_to("Notes"));
        preview.fire_action(&EventAction::navigate_to("Notes"));
        assert_eq!(preview.floating_windows.get_untracked().len(), 3);

        // Building the preview tree wires NavigateBack inside the Inspector window to close it.
        let mut tree = lumina::ViewTree::new(preview.build()).expect("preview tree");
        tree.compute_layout(1200.0, 800.0).expect("preview layout");
        let mut done_btn_id = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Done") {
                done_btn_id = Some(v.id());
            }
        });
        let btn_id = done_btn_id.expect("Done button inside secondary preview window must render");
        assert!(tree.dispatch_click(btn_id));
        assert_eq!(
            preview.floating_windows.get_untracked().len(),
            2,
            "NavigateBack inside secondary preview window must close that window"
        );

        preview.close();
        assert!(
            preview.floating_windows.get_untracked().is_empty(),
            "closing preview must clear all secondary preview windows"
        );
    }

    #[test]
    fn preview_open_on_launch_windows_auto_open_and_reopen_on_restart() {
        let mut proj = Project::new("LaunchWindows");
        let mut tool = Screen::new("Inspector");
        tool.presentation = ScreenPresentation::Window {
            title: Some("Layer Inspector".into()),
            open_on_launch: true,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: crate::description::WindowChrome::default(),
        };
        let mut manual = Screen::new("Manual");
        manual.presentation = ScreenPresentation::window();
        proj.screens.extend([tool, manual]);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        assert_eq!(
            preview.floating_windows.get_untracked().len(),
            1,
            "open_on_launch window must open automatically when entering Live Preview"
        );
        assert_eq!(preview.floating_windows.get_untracked()[0].screen_idx, 1);

        // Restarting closes and re-opens launch windows cleanly.
        preview.restart();
        assert_eq!(preview.floating_windows.get_untracked().len(), 1);
        assert_eq!(preview.floating_windows.get_untracked()[0].screen_idx, 1);

        preview.close();
        assert!(preview.floating_windows.get_untracked().is_empty());
    }

    #[test]
    fn preview_hud_with_pop_out_and_detached_dock_back_lays_out_cleanly() {
        use crate::description::{AppearanceMode, KeyboardShortcut, ShortcutModifier};
        use lumina::layout::TextMeasurer;

        struct FixedCharMeasurer;
        impl TextMeasurer for FixedCharMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (
                    text.chars().count() as f32 * (font_size * 0.55),
                    line_height,
                )
            }
        }

        let mut proj = Project::new("HUD Layout");
        proj.appearance_mode = AppearanceMode::Adaptive;
        proj.keyboard_shortcuts.push(KeyboardShortcut::new(
            "k",
            vec![ShortcutModifier::Cmd],
            "open_search",
        ));
        proj.screens.push(Screen::new("Detail"));

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));
        preview.fire_action(&EventAction::navigate_to("Detail"));

        // 1. Docked Live Preview HUD in worst-case populated state at 1280x800.
        {
            lumina_ui::reset_build_ids();
            #[cfg(not(target_arch = "wasm32"))]
            let view = preview.build_docked(|| {});
            #[cfg(target_arch = "wasm32")]
            let view = preview.build();

            let mut tree = lumina::ViewTree::new(view).expect("docked preview tree");
            tree.compute_layout_with_text(1280.0, 800.0, &mut FixedCharMeasurer)
                .expect("docked preview layout");

            let (hud_id, hud_b) = tree.view_by_key("preview-hud").expect("preview-hud");
            assert!(
                hud_b.width >= 1279.0 && hud_b.height >= 40.0,
                "docked HUD collapsed: {hud_b:?}"
            );
            let (_, sep_b) = tree.view_by_key("preview-sep").expect("preview-sep");
            assert!(
                sep_b.width >= 1279.0 && sep_b.height >= 1.0,
                "horizontal HUD separator collapsed: {sep_b:?}"
            );
            let (_, vsep_b) = tree
                .view_by_key("preview-hud-sep")
                .expect("preview-hud-sep");
            assert!(
                vsep_b.width >= 1.0 && vsep_b.height >= 14.0,
                "vertical HUD separator collapsed: {vsep_b:?}"
            );

            #[cfg(not(target_arch = "wasm32"))]
            {
                let (_, pop_b) = tree
                    .view_by_key("preview-pop-out-btn")
                    .expect("preview-pop-out-btn");
                assert!(
                    pop_b.width >= 20.0 && pop_b.height >= 20.0,
                    "Pop Out button collapsed: {pop_b:?}"
                );
            }

            let mut child_ids = Vec::new();
            tree.for_each_view(|v| {
                if v.id() == hud_id {
                    child_ids = v.child_views().iter().map(|c| c.id()).collect();
                }
            });
            assert!(!child_ids.is_empty(), "docked HUD must have child items");
            let mut prev_right: Option<f32> = None;
            for cid in child_ids {
                let cb = tree.get_bounds(cid).expect("hud child bounds");
                if let Some(pr) = prev_right {
                    assert!(
                        cb.x >= pr - 0.5,
                        "docked HUD child overlap: prev_right={pr}, next={cb:?}"
                    );
                }
                assert!(
                    cb.x + cb.width <= 1280.5,
                    "docked HUD child overflowed 1280px: {cb:?}"
                );
                prev_right = Some(cb.x + cb.width);
            }
        }

        // 2. Detached Live Preview compact HUD at minimum OS window size (360x420) and 480x640.
        #[cfg(not(target_arch = "wasm32"))]
        for (w, h) in [(360.0_f32, 420.0_f32), (480.0_f32, 640.0_f32)] {
            lumina_ui::reset_build_ids();
            let view = preview.build_detached(|| {}, || {});
            let mut tree = lumina::ViewTree::new(view).expect("detached preview tree");
            tree.compute_layout_with_text(w, h, &mut FixedCharMeasurer)
                .expect("detached preview layout");

            let (hud_id, hud_b) = tree.view_by_key("preview-hud").expect("detached HUD");
            assert!(
                hud_b.width >= w - 1.0 && hud_b.height >= 40.0,
                "{w}x{h}: detached HUD collapsed: {hud_b:?}"
            );
            let (_, sep_b) = tree
                .view_by_key("preview-detached-sep")
                .expect("preview-detached-sep");
            assert!(
                sep_b.width >= 1.0 && sep_b.height >= 14.0,
                "{w}x{h}: detached vertical separator collapsed: {sep_b:?}"
            );
            let (_, dock_b) = tree
                .view_by_key("preview-dock-back-btn")
                .expect("preview-dock-back-btn");
            assert!(
                dock_b.width >= 50.0 && dock_b.height >= 20.0,
                "{w}x{h}: Dock Back button collapsed: {dock_b:?}"
            );
            let (_, close_b) = tree
                .view_by_key("preview-detached-close-btn")
                .expect("preview-detached-close-btn");
            assert!(
                close_b.width >= 20.0 && close_b.height >= 20.0,
                "{w}x{h}: Close button collapsed: {close_b:?}"
            );

            let mut child_ids = Vec::new();
            tree.for_each_view(|v| {
                if v.id() == hud_id {
                    child_ids = v.child_views().iter().map(|c| c.id()).collect();
                }
            });
            assert!(!child_ids.is_empty(), "detached HUD must have child items");
            let mut prev_right: Option<f32> = None;
            for cid in child_ids {
                let cb = tree.get_bounds(cid).expect("detached child bounds");
                if let Some(pr) = prev_right {
                    assert!(
                        cb.x >= pr - 0.5,
                        "{w}x{h}: detached HUD child overlap: prev_right={pr}, next={cb:?}"
                    );
                }
                assert!(
                    cb.x + cb.width <= w + 0.5,
                    "{w}x{h}: detached HUD child overflowed {w}px: {cb:?}"
                );
                prev_right = Some(cb.x + cb.width);
            }
        }
    }

    #[test]
    fn validated_form_controls_attach_a11y_label_to_inner_control_in_preview() {
        use crate::description::{ValidationRule, ValidationType};
        use lumina::Role;

        let req = || {
            vec![ValidationRule::with_default_message(
                ValidationType::Required,
            )]
        };

        let email = WidgetNode::new(Widget::TextInput {
            placeholder: "you@example.com".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_a11y_label("Email address")
        .with_validation(req());
        let email_id = email.id.0.clone();

        let bio = WidgetNode::new(Widget::TextArea {
            placeholder: "Bio".into(),
            value: String::new(),
            rows: Some(3),
            spellcheck: false,
        })
        .with_a11y_label("Biography")
        .with_validation(req());
        let bio_id = bio.id.0.clone();

        let port = WidgetNode::new(Widget::NumberInput {
            value: 8080.0,
            min: Some(1.0),
            max: Some(65535.0),
            step: Some(1.0),
            precision: Some(0),
        })
        .with_a11y_label("Listen port")
        .with_validation(vec![ValidationRule::with_default_message(
            ValidationType::Range {
                min: 1.0,
                max: 1024.0,
            },
        )]);
        let port_id = port.id.0.clone();

        let region = WidgetNode::new(Widget::Select {
            options: vec!["US East".into(), "EU West".into()],
            selected: None,
            placeholder: "Choose region".into(),
        })
        .with_a11y_label("Deploy region")
        .with_validation(req());
        let region_id = region.id.0.clone();

        let toggle_node = WidgetNode::new(Widget::Toggle {
            label: String::new(),
            on: true,
        })
        .with_a11y_label("Auto-update");

        let checkbox_node = WidgetNode::new(Widget::Checkbox {
            label: String::new(),
            checked: false,
        })
        .with_a11y_label("Accept terms");

        let mut proj = Project::new("PreviewA11y");
        proj.screens[0].root.children.extend([
            email,
            bio,
            port,
            region,
            toggle_node,
            checkbox_node,
        ]);

        let preview = PreviewState::new(Signal::new(proj));
        preview.open_at(Some(0));

        // Force validation errors so lumina-ui wraps each validated control in an
        // outer error-drawer column (Role::GenericContainer).
        let req_rules =
            vec![ValidationRule::with_default_message(ValidationType::Required).to_field_rule()];
        let range_rules = vec![
            ValidationRule::with_default_message(ValidationType::Range {
                min: 1.0,
                max: 1024.0,
            })
            .to_field_rule(),
        ];
        assert!(!preview.validation.validate_field(&email_id, "", &req_rules));
        assert!(!preview.validation.validate_field(&bio_id, "", &req_rules));
        assert!(
            !preview
                .validation
                .validate_field(&port_id, "8080", &range_rules)
        );
        assert!(
            !preview
                .validation
                .validate_field(&region_id, "", &req_rules)
        );

        let mut tree = lumina::ViewTree::new(preview.build()).expect("preview tree");
        tree.compute_layout(1280.0, 900.0).expect("layout");

        let mut text_field_labels = Vec::new();
        let mut combobox_labels = Vec::new();
        let mut button_labels = Vec::new();
        let mut switch_info = Vec::new();
        let mut checkbox_info = Vec::new();
        let mut generic_with_control_label = Vec::new();

        tree.for_each_view(|v| {
            let a11y = v.a11y();
            match a11y.role {
                Role::TextField => {
                    if let Some(l) = a11y.label.as_deref() {
                        text_field_labels.push(l.to_string());
                    }
                }
                Role::ComboBox => {
                    if let Some(l) = a11y.label.as_deref() {
                        combobox_labels.push(l.to_string());
                    }
                }
                Role::Button => {
                    if let Some(l) = a11y.label.as_deref() {
                        button_labels.push(l.to_string());
                    }
                }
                Role::Switch => {
                    if let Some(l) = a11y.label.as_deref() {
                        switch_info.push((l.to_string(), v.child_views().len()));
                    }
                }
                Role::Checkbox => {
                    if let Some(l) = a11y.label.as_deref() {
                        checkbox_info.push((l.to_string(), v.child_views().len()));
                    }
                }
                Role::GenericContainer => {
                    if let Some(l) = a11y.label.as_deref()
                        && matches!(
                            l,
                            "Email address" | "Biography" | "Listen port" | "Deploy region"
                        )
                    {
                        generic_with_control_label.push(l.to_string());
                    }
                }
                _ => {}
            }
        });

        for expected in ["Email address", "Biography", "Listen port"] {
            assert!(
                text_field_labels.iter().any(|l| l == expected),
                "expected inner Role::TextField labeled {expected:?}, found {text_field_labels:?}"
            );
        }
        assert!(
            button_labels.iter().any(|l| l == "Increase Listen port")
                && button_labels.iter().any(|l| l == "Decrease Listen port"),
            "expected contextual NumberInput stepper labels, found {button_labels:?}"
        );
        assert!(
            combobox_labels.iter().any(|l| l == "Deploy region"),
            "expected inner Role::ComboBox labeled \"Deploy region\", found {combobox_labels:?}"
        );
        assert!(
            generic_with_control_label.is_empty(),
            "outer validation wrapper must not steal control labels: {generic_with_control_label:?}"
        );
        assert!(
            switch_info
                .iter()
                .any(|(l, n)| l == "Auto-update" && *n == 1),
            "captionless Toggle should name Role::Switch without empty label child: {switch_info:?}"
        );
        assert!(
            checkbox_info
                .iter()
                .any(|(l, n)| l == "Accept terms" && *n == 1),
            "captionless Checkbox should name Role::Checkbox without empty label child: {checkbox_info:?}"
        );
    }
}
