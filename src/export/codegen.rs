//! Source emission — turning a resolved project into `ui.rs`, `app.rs`, and
//! `main.rs` as formatted Rust source strings.
//!
//! The flow is two-phase:
//!
//! 1. [`resolve_screens`] walks each screen's widget tree and lowers every wired
//!    event to a [`LoweredEvent`] (the §4.4 table). This is the *fallible* phase:
//!    a navigation reference to a missing screen, or an unregistered handler,
//!    surfaces here as an [`ExportError`].
//! 2. [`render`] assembles the source from the resolved data via the
//!    `ui_rs`/`app_rs`/`main_rs` emitters. These are *infallible* — pure string
//!    interpolation over identifiers resolution already proved valid — so
//!    emission can never reference a screen or handler that does not exist.
//!
//! The model is signal-native (no message enum, no dispatch loop): navigation
//! lowers to direct `state.nav.*` calls, and a named event lowers to a call to a
//! user-owned handler function in `app.rs`. That matches how every lumina-ui app
//! handles events — mutate a signal in the closure.
//!
//! Output is hand-emitted to be `rustfmt`-clean; [`super`]'s
//! `generated_code_is_rustfmt_clean` test verifies that by re-running `rustfmt`
//! over it. All generated string literals are ASCII (non-ASCII is
//! `\u{..}`-escaped), and generated comments are user-facing.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use crate::description::{
    AppTheme, EventAction, GuardVariant, HighContrastMode, NavMode, NavTransitionKind, Project,
    ScreenPresentation, ThemeFileFormat, ToastVariant, WidgetNode, WindowChrome,
};

use super::ExportError;
use super::expr::Expr;
use super::idents::{
    HandlerIdent, HandlerParam, IdentMap, NodeStateIdent, RepeaterCollectionScaffold, crate_slug,
    item_arg_capture_names,
};
use super::tree::{
    ExportAssetEntry, LoweredComponent, LoweredTree, Lowerer, UiField, ValidatedField,
    ValidatedInputKind,
};

/// The generated files that make up a standalone Cargo crate.
pub(super) struct RenderedFiles {
    pub(super) crate_name: String,
    pub(super) cargo_toml: String,
    pub(super) index_html: String,
    pub(super) gitignore: String,
    pub(super) ui_rs: String,
    pub(super) app_rs: String,
    pub(super) handler_stubs: Vec<(String, String)>,
    pub(super) repeater_scaffolds: Vec<RepeaterCollectionScaffold>,
    pub(super) slots_rs: Option<String>,
    pub(super) main_rs: String,
    pub(super) theme_file: Option<(String, String)>,
    pub(super) dark_theme_file: Option<(String, String)>,
    pub(super) hc_theme_file: Option<(String, String)>,
    pub(super) hc_dark_theme_file: Option<(String, String)>,
    /// Bundled Fluent locale files (`("locales/<tag>.ftl", content)`).
    pub(super) locale_files: Vec<(String, String)>,
    /// Deduplicated embedded asset files (`("assets/...", bytes)`).
    pub(super) assets: Vec<(String, Vec<u8>)>,
    /// Sorted `lumina-ui` features required by the emitted crate (used both to
    /// generate `Cargo.toml` and to patch preserved manifests on re-export).
    pub(super) required_ui_features: Vec<&'static str>,
    pub(super) has_ui_state: bool,
    pub(super) node_state_fields: std::collections::HashMap<String, String>,
}

/// Resolves every screen's events, then emits every file of the exported crate.
/// The single entry point [`super::generate`] calls.
pub(super) fn render(
    project: &Project,
    idents: &IdentMap,
    custom_widgets: &crate::custom_widgets::CustomWidgetRegistry,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
) -> Result<RenderedFiles, ExportError> {
    let resolved = resolve_screens(
        project,
        idents,
        custom_widgets,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    )?;
    let crate_name = crate_slug(&project.metadata.name);
    let (theme_file, dark_theme_file) = if project.app_theme == AppTheme::Custom {
        match project.custom_theme.as_ref() {
            Some(ct) => (
                Some((ct.format.export_rel_path().to_string(), ct.source.clone())),
                if project.is_adaptive() {
                    ct.dark_source
                        .as_ref()
                        .map(|ds| (ct.format.dark_export_rel_path().to_string(), ds.clone()))
                } else {
                    None
                },
            ),
            None => (None, None),
        }
    } else {
        (None, None)
    };
    let (hc_theme_file, hc_dark_theme_file) =
        if project.high_contrast_mode == HighContrastMode::Custom {
            match project.high_contrast_theme.as_ref() {
                Some(hc) => (
                    Some((
                        hc.format.hc_export_rel_path().to_string(),
                        hc.source.clone(),
                    )),
                    if project.is_adaptive() {
                        hc.dark_source
                            .as_ref()
                            .map(|ds| (hc.format.hc_dark_export_rel_path().to_string(), ds.clone()))
                    } else {
                        None
                    },
                ),
                None => (None, None),
            }
        } else {
            (None, None)
        };
    let has_ui_state = !resolved.ui_fields.is_empty();
    let has_multi_window = !resolved.windows.is_empty() || !project.close_policy.is_default();
    let view_uses_cx = resolved.view_uses_cx();
    let ui_rs_src = ui_rs(&resolved);
    let uses_preserve_3d = ui_rs_src.contains(".preserve_3d()")
        || ui_rs_src.contains(".translate_z(")
        || ui_rs_src.contains(".backface_hidden()")
        || ui_rs_src.contains(".transform_style(")
        || ui_rs_src.contains(".backface_visibility(");
    let assets: Vec<(String, Vec<u8>)> = resolved
        .assets
        .iter()
        .map(|a| (a.rel_path.clone(), a.bytes.clone()))
        .collect();
    let uses_fluent = project.i18n.fluent_enabled || project.uses_i18n_bindings();
    let locale_files = build_locale_files(project, uses_fluent);
    let required_ui_features = required_ui_features(
        project,
        &resolved,
        &ui_rs_src,
        &assets,
        theme_file.is_some() || hc_theme_file.is_some(),
        uses_fluent,
    );
    let node_state_fields = resolved.node_state_fields;
    let has_slots = !idents.slots().is_empty();
    let slots_rs_src = has_slots.then(|| slots_rs(idents));
    Ok(RenderedFiles {
        cargo_toml: cargo_toml(
            project,
            &crate_name,
            &required_ui_features,
            has_multi_window,
            uses_preserve_3d,
        ),
        index_html: index_html(project, &crate_name),
        gitignore: gitignore(),
        crate_name,
        ui_rs: ui_rs_src,
        app_rs: app_rs(idents, has_ui_state),
        handler_stubs: idents
            .handlers()
            .iter()
            .map(|h| (h.fn_name.clone(), format_handler_stub(h)))
            .collect(),
        repeater_scaffolds: idents.repeater_scaffolds().to_vec(),
        slots_rs: slots_rs_src,
        main_rs: main_rs(
            project,
            &resolved.shortcuts,
            &resolved.windows,
            view_uses_cx,
            has_slots,
            &locale_files,
        ),
        theme_file,
        dark_theme_file,
        hc_theme_file,
        hc_dark_theme_file,
        locale_files,
        assets,
        required_ui_features,
        has_ui_state,
        node_state_fields,
    })
}

/// One wired event, lowered to the pieces of the closure the widget carries.
///
/// The widget decides the closure's parameters — a button's `on_click` takes
/// none, a slider's `on_change` takes the value — so the lowering stops at the
/// capture line and the call they wrap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LoweredEvent {
    /// Capture lines before the closure, e.g. `let nav = state.nav.clone();`.
    /// Empty when the action needs no state capture (e.g. `ToggleColorScheme`).
    pub(super) bindings: Vec<String>,
    /// Statements inside the closure block before `call` (empty for single-expression closures).
    pub(super) pre_stmts: Vec<String>,
    /// The call the closure makes, e.g. `nav.push(Screen::Settings)` or `nav.back();`.
    pub(super) call: String,
    /// When true, wrap the closure body in `{ ... }` even if `pre_stmts` is empty
    /// (needed for `nav.back();` whose return type is `Option<Screen>`, not `()`).
    pub(super) block_body: bool,
}

/// One secondary desktop OS window screen resolved to its builder, opener,
/// spec helper, and optional single-instance tracking signal.
#[derive(Debug, Clone)]
pub(super) struct ResolvedWindow {
    pub(super) screen_name: String,
    pub(super) view_fn: String,
    pub(super) open_fn: String,
    pub(super) spec_fn: String,
    pub(super) id_field: Option<String>,
    pub(super) title: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) open_on_launch: bool,
    pub(super) allow_multiple: bool,
    pub(super) resizable: bool,
    pub(super) decorations: bool,
    pub(super) transparent: bool,
    pub(super) min_size: Option<(u32, u32)>,
    pub(super) max_size: Option<(u32, u32)>,
    pub(super) chrome: WindowChrome,
}

/// Secondary window plan for the whole project.
#[derive(Debug, Default)]
pub(super) struct WindowPlan {
    pub(super) windows: Vec<ResolvedWindow>,
    by_screen: BTreeMap<String, usize>,
}

impl WindowPlan {
    pub(super) fn get(&self, screen_name: &str) -> Option<&ResolvedWindow> {
        self.by_screen.get(screen_name).map(|&i| &self.windows[i])
    }

    pub(super) fn is_window(&self, screen_name: &str) -> bool {
        self.by_screen.contains_key(screen_name)
    }
}

/// One overlay-presentable screen resolved to its `UiState` signal(s) and presentation (§1.14).
#[derive(Debug, Clone)]
pub(super) struct ResolvedOverlay {
    pub(super) screen_name: String,
    pub(super) view_fn: String,
    pub(super) vis_field: String,
    pub(super) pres_field: Option<String>,
    pub(super) default_presentation: ScreenPresentation,
    pub(super) dismiss_override: Option<bool>,
}

/// Overlay presentation plan for the whole project.
///
/// Maps overlay screen names to their `UiState` visibility (and optional
/// dynamic presentation-override) signals so `lower_event` can lower
/// `PresentOverlay` / `DismissOverlay` without mutating state.
#[derive(Debug, Default)]
pub(super) struct OverlayPlan {
    pub(super) overlays: Vec<ResolvedOverlay>,
    by_screen: BTreeMap<String, usize>,
}

impl OverlayPlan {
    pub(super) fn get(&self, screen_name: &str) -> Option<&ResolvedOverlay> {
        self.by_screen.get(screen_name).map(|&i| &self.overlays[i])
    }

    pub(super) fn is_empty(&self) -> bool {
        self.overlays.is_empty()
    }
}

fn collect_visible_overlay_targets(
    node: &WidgetNode,
    out: &mut BTreeMap<String, Vec<Option<ScreenPresentation>>>,
) {
    if node.hidden {
        return;
    }
    for action in node.events.values() {
        if let EventAction::PresentOverlay {
            screen,
            presentation,
        } = action
        {
            out.entry(screen.clone())
                .or_default()
                .push(presentation.clone());
        }
    }
    for child in &node.children {
        collect_visible_overlay_targets(child, out);
    }
    for variant in node.states.values() {
        collect_visible_overlay_targets(variant, out);
    }
}

/// A screen resolved to everything the emitters need: its identifiers and its
/// lowered widget tree. A screen whose body never reads `state` takes `_state`
/// and stays warning-clean.
#[derive(Debug, Clone)]
struct ResolvedScreen {
    /// The screen's display name (for `screen_label`), escaped at emit time.
    name: String,
    /// The `Screen` enum variant.
    variant: String,
    /// The `{snake}_view` function name.
    view_fn: String,
    /// Whether this screen is a `NavigationStack` route (all `Replace` pages,
    /// the start screen, and any screen explicitly targeted by `NavigateTo`).
    /// Pure overlay and shell screens omit a route variant so generated apps
    /// stay free of dead-code warnings.
    is_route: bool,
    /// Whether this screen is the project's shared layout shell (§1.1).
    is_shell: bool,
    /// Whether this screen is presented as a secondary desktop OS window.
    is_window: bool,
    /// Whether this route screen wraps itself in the project's shared shell (§1.1).
    use_shell: bool,
    /// The lowered widget tree and what its function must bind.
    body: LoweredTree,
}

/// One named material resolved to its function name and source expression.
struct ResolvedMaterial {
    fn_name: String,
    expr: String,
}

/// One resolved confirmation/alert guard for a reacting event (§1.18).
struct ResolvedGuard {
    signal_field: String,
    args_field: Option<String>,
    title: String,
    message: String,
    variant: GuardVariant,
    confirm_label: Option<String>,
    cancel_label: Option<String>,
    destructive: bool,
    cancel_call: Option<String>,
}

/// One resolved toast notification for a reacting event (§1.17).
struct ResolvedToast {
    text: String,
    variant: ToastVariant,
    duration_secs: f32,
    action: Option<(String, String)>,
}

/// One reacting named event lowered to its `fire_<h>` wrapper + optional guard/toast.
struct ResolvedReaction {
    event_name: String,
    handler_fn: String,
    wrapper_fn: String,
    params: Vec<HandlerParam>,
    guard: Option<ResolvedGuard>,
    toast: Option<ResolvedToast>,
}

/// One resolved app keyboard shortcut for `main.rs` (§1.19).
struct ResolvedShortcut {
    shortcut_expr: String,
    label: String,
    target_call: String,
}

/// Transition lowering plan for a project.
///
/// Unambiguous non-default `(from_screen, to_screen)` pairs between routed
/// screens lower cleanly into `NavigationStack::transition_for(...)` so widget
/// closures stay terse (`nav.push(Screen::Target)`). Pairs where multiple
/// bindings on the same screen disagree, or where the source is a non-route
/// screen (shell or pure overlay) with no `Screen` variant, go in
/// `per_call_pairs` and emit per-call `*_with_transition` calls instead.
pub(super) struct TransitionPlan {
    pub(super) default: NavTransitionKind,
    /// `(source_variant, target_variant) -> transition` for `.transition_for`.
    pub(super) pair_overrides: Vec<(String, String, NavTransitionKind)>,
    /// `(source_screen_name, target_screen_name)` pairs that must emit per-call
    /// `*_with_transition` calls.
    pub(super) per_call_pairs: HashSet<(String, String)>,
}

impl TransitionPlan {
    pub(super) fn build(project: &Project, idents: &IdentMap) -> Self {
        let mut by_pair: BTreeMap<(String, String), Vec<NavTransitionKind>> = BTreeMap::new();
        for screen in &project.screens {
            collect_visible_nav_transitions(
                &screen.name,
                &screen.root,
                project.default_transition,
                &mut by_pair,
            );
        }
        for comp in &project.components {
            collect_visible_nav_transitions(
                &comp.name,
                &comp.root,
                project.default_transition,
                &mut by_pair,
            );
        }

        let mut pair_overrides = Vec::new();
        let mut per_call_pairs = HashSet::new();
        let mut non_route_sources: Vec<(String, String, String, Vec<NavTransitionKind>)> =
            Vec::new();

        for ((from, to), kinds) in by_pair {
            let Some(&first) = kinds.first() else {
                continue;
            };
            let Some(to_var) = idents.route_variant(&to) else {
                continue;
            };
            if let Some(from_var) = idents.route_variant(&from) {
                let all_same = kinds.iter().all(|&k| k == first);
                if !all_same {
                    per_call_pairs.insert((from, to));
                } else if first != project.default_transition {
                    pair_overrides.push((from_var.to_string(), to_var.to_string(), first));
                }
            } else {
                non_route_sources.push((from, to, to_var.to_string(), kinds));
            }
        }

        for (from, to, to_var, kinds) in non_route_sources {
            let needs_per_call = kinds.iter().any(|&k| k != project.default_transition)
                || pair_overrides.iter().any(|(_, ov_to, ov_kind)| {
                    *ov_to == to_var && kinds.iter().any(|&k| k != *ov_kind)
                });
            if needs_per_call {
                per_call_pairs.insert((from, to));
            }
        }

        Self {
            default: project.default_transition,
            pair_overrides,
            per_call_pairs,
        }
    }

    pub(super) fn uses_per_call(&self, from: &str, to: &str) -> bool {
        self.per_call_pairs
            .contains(&(from.to_string(), to.to_string()))
    }
}

fn collect_visible_nav_transitions(
    source_screen: &str,
    node: &WidgetNode,
    default_transition: NavTransitionKind,
    out: &mut BTreeMap<(String, String), Vec<NavTransitionKind>>,
) {
    if node.hidden {
        return;
    }
    for action in node.events.values() {
        if let EventAction::NavigateTo {
            screen, transition, ..
        } = action
        {
            out.entry((source_screen.to_string(), screen.clone()))
                .or_default()
                .push(transition.unwrap_or(default_transition));
        }
    }
    for child in &node.children {
        collect_visible_nav_transitions(source_screen, child, default_transition, out);
    }
    for variant in node.states.values() {
        collect_visible_nav_transitions(source_screen, variant, default_transition, out);
    }
}

/// Every screen resolved, plus the `UiState` the stateful widgets and
/// reactions among them claimed, any named project materials, and app shortcuts.
struct ResolvedProject {
    screens: Vec<ResolvedScreen>,
    components: Vec<LoweredComponent>,
    referenced_components: HashSet<crate::description::ComponentId>,
    overlays: Vec<ResolvedOverlay>,
    windows: Vec<ResolvedWindow>,
    node_states: Vec<NodeStateIdent>,
    node_state_fields: std::collections::HashMap<String, String>,
    ui_fields: Vec<UiField>,
    validated_fields: Vec<ValidatedField>,
    materials: Vec<ResolvedMaterial>,
    reactions: Vec<ResolvedReaction>,
    toast_host_field: Option<String>,
    shortcuts: Vec<ResolvedShortcut>,
    /// Whether any widget lowered to a stand-in (design §8).
    placeholders: bool,
    transitions: TransitionPlan,
    assets: Vec<ExportAssetEntry>,
    needs_tint_helper: bool,
    token_consts: BTreeMap<String, (String, String)>,
}

impl ResolvedProject {
    fn view_uses_cx(&self) -> bool {
        self.screens.iter().any(|s| !s.is_window && s.body.uses_cx)
    }
}

/// Lowers every screen's widget tree, in project order. Fails on the first
/// broken navigation reference, unregistered handler, unknown shortcut key, or
/// event the widget has nowhere to attach.
fn resolve_screens(
    project: &Project,
    idents: &IdentMap,
    custom_widgets: &crate::custom_widgets::CustomWidgetRegistry,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&std::path::Path>,
) -> Result<ResolvedProject, ExportError> {
    let transitions = TransitionPlan::build(project, idents);

    // Pre-scan visible PresentOverlay actions so we know every overlay screen
    // and whether any action overrides its presentation style.
    let mut overlay_targets: BTreeMap<String, Vec<Option<ScreenPresentation>>> = BTreeMap::new();
    for screen in &project.screens {
        collect_visible_overlay_targets(&screen.root, &mut overlay_targets);
    }
    for comp in &project.components {
        collect_visible_overlay_targets(&comp.root, &mut overlay_targets);
    }

    let mut lowerer = Lowerer::new(
        project,
        idents,
        &transitions,
        custom_widgets,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    );
    let mut overlay_plan = OverlayPlan::default();
    for (screen, ident) in project.screens.iter().zip(idents.screens()) {
        let targeted = overlay_targets.get(&screen.name);
        if !screen.is_overlay() && targeted.is_none() {
            continue;
        }
        let default_presentation = if screen.is_overlay() {
            screen.presentation.clone()
        } else {
            ScreenPresentation::modal()
        };
        let has_override = targeted.is_some_and(|list| {
            list.iter().any(|ov| {
                ov.as_ref()
                    .is_some_and(|p| p.is_overlay() && *p != default_presentation)
            })
        });
        let base = ident
            .view_fn
            .strip_suffix("_view")
            .unwrap_or(&ident.view_fn);
        let vis_field = lowerer.claim_reaction_field(
            &format!("{base}_visible"),
            "Signal<bool>",
            "Signal::new(false)",
        );
        let pres_field = has_override.then(|| {
            let init = format!(
                "Signal::new({})",
                presentation_expr_indented(&default_presentation, 12)
            );
            lowerer.claim_reaction_field(
                &format!("{base}_presentation"),
                "Signal<Presentation>",
                &init,
            )
        });
        let dismiss_override = if screen.effective_dismiss_on_backdrop()
            != default_presentation.default_dismiss_on_backdrop()
        {
            Some(screen.effective_dismiss_on_backdrop())
        } else {
            None
        };
        let idx = overlay_plan.overlays.len();
        overlay_plan.by_screen.insert(screen.name.clone(), idx);
        overlay_plan.overlays.push(ResolvedOverlay {
            screen_name: screen.name.clone(),
            view_fn: ident.view_fn.clone(),
            vis_field,
            pres_field,
            default_presentation,
            dismiss_override,
        });
    }

    let mut window_plan = WindowPlan::default();
    for (screen, ident) in project.screens.iter().zip(idents.screens()) {
        let ScreenPresentation::Window {
            open_on_launch,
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
        } = &screen.presentation
        else {
            continue;
        };
        let open_fn = ident
            .open_fn
            .clone()
            .unwrap_or_else(|| format!("open_{}_window", ident.view_fn));
        let spec_fn = ident
            .spec_fn
            .clone()
            .unwrap_or_else(|| format!("{}_window_spec", ident.view_fn));
        let base = ident
            .view_fn
            .strip_prefix("build_")
            .unwrap_or(&ident.view_fn);
        let id_field = (!*allow_multiple).then(|| {
            lowerer.claim_reaction_field(
                &format!("{base}_window_id"),
                "Signal<Option<WindowId>>",
                "Signal::new(None)",
            )
        });
        let min_size = if min_width.is_some() || min_height.is_some() {
            Some((
                min_width.unwrap_or(160.0).max(1.0).round() as u32,
                min_height.unwrap_or(120.0).max(1.0).round() as u32,
            ))
        } else {
            None
        };
        let max_size = if max_width.is_some() || max_height.is_some() {
            Some((
                max_width.unwrap_or(16384.0).max(1.0).round() as u32,
                max_height.unwrap_or(16384.0).max(1.0).round() as u32,
            ))
        } else {
            None
        };
        let idx = window_plan.windows.len();
        window_plan.by_screen.insert(screen.name.clone(), idx);
        window_plan.windows.push(ResolvedWindow {
            screen_name: screen.name.clone(),
            view_fn: ident.view_fn.clone(),
            open_fn,
            spec_fn,
            id_field,
            title: screen.effective_window_title().to_string(),
            width: screen.width.max(200.0).round() as u32,
            height: screen.height.max(160.0).round() as u32,
            open_on_launch: *open_on_launch,
            allow_multiple: *allow_multiple,
            resizable: *resizable,
            decorations: *decorations,
            transparent: *transparent,
            min_size,
            max_size,
            chrome: *chrome,
        });
    }
    lowerer.set_windows(window_plan);

    // Lower reusable components in topological order (leaves first) so nested
    // instances and screens can read each callee's finalized signature.
    for comp in topo_sort_components(&project.components) {
        lowerer.component(comp, &overlay_plan)?;
    }

    let mut screens = Vec::with_capacity(project.screens.len());
    for (screen_idx, (screen, ident)) in project.screens.iter().zip(idents.screens()).enumerate() {
        screens.push(ResolvedScreen {
            name: screen.name.clone(),
            variant: ident.variant.clone(),
            view_fn: ident.view_fn.clone(),
            is_route: ident.is_route,
            is_shell: screen.is_shell,
            is_window: ident.is_window,
            use_shell: screen.use_shell,
            body: lowerer.screen(screen_idx, screen, &overlay_plan)?,
        });
    }
    let mut materials: Vec<ResolvedMaterial> = idents
        .materials()
        .iter()
        .filter_map(|m| {
            project.materials.get(&m.name).map(|def| ResolvedMaterial {
                fn_name: m.fn_name.clone(),
                expr: crate::materials::emit_material_expr(&def.config),
            })
        })
        .collect();
    for (fn_name, expr) in lowerer.preset_materials() {
        materials.push(ResolvedMaterial {
            fn_name: fn_name.to_string(),
            expr: expr.to_string(),
        });
    }

    // Resolve reactions for every reachable named event that has a wrapper.
    let mut reactions = Vec::new();
    let mut any_toast = false;
    for h in idents.handlers() {
        let Some(ref wrapper_fn) = h.wrapper_fn else {
            continue;
        };
        let guard = project.confirmation_guards.get(&h.name).map(|g| {
            let signal_field = lowerer.claim_reaction_field(
                &format!("{}_guard", h.fn_name),
                "Signal<bool>",
                "Signal::new(false)",
            );
            let args_field =
                (g.variant == GuardVariant::Confirm && !h.params.is_empty()).then(|| {
                    let tuple_ty = if h.params.len() == 1 {
                        h.params[0].ty.clone()
                    } else {
                        format!(
                            "({})",
                            h.params
                                .iter()
                                .map(|p| p.ty.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    lowerer.claim_reaction_field(
                        &format!("{}_guard_args", h.fn_name),
                        &format!("Signal<Option<{tuple_ty}>>"),
                        "Signal::new(None)",
                    )
                });
            let cancel_call = g
                .cancel_event
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .and_then(|ev| event_call_in_ui(idents, ev));
            ResolvedGuard {
                signal_field,
                args_field,
                title: g.title.clone(),
                message: g.message.clone(),
                variant: g.variant,
                confirm_label: g
                    .confirm_label
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string),
                cancel_label: g
                    .cancel_label
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string),
                destructive: g.destructive,
                cancel_call,
            }
        });
        let toast = project.toast_reactions.get(&h.name).map(|t| {
            any_toast = true;
            let action = t.action.as_ref().and_then(|a| {
                if a.label.trim().is_empty() || a.event.trim().is_empty() {
                    return None;
                }
                event_call_in_ui(idents, &a.event).map(|call| (a.label.clone(), call))
            });
            ResolvedToast {
                text: t.text.clone(),
                variant: t.variant,
                duration_secs: t.duration_secs,
                action,
            }
        });
        if guard.is_some() || toast.is_some() {
            reactions.push(ResolvedReaction {
                event_name: h.name.clone(),
                handler_fn: h.fn_name.clone(),
                wrapper_fn: wrapper_fn.clone(),
                params: h.params.clone(),
                guard,
                toast,
            });
        }
    }

    let toast_host_field =
        any_toast.then(|| lowerer.claim_reaction_field("toasts", "ToastHost", "ToastHost::new()"));

    // Resolve app keyboard shortcuts for `main.rs`.
    let mut shortcuts = Vec::with_capacity(project.keyboard_shortcuts.len());
    for sc in &project.keyboard_shortcuts {
        let Some(shortcut_expr) = shortcut_rust_expr(sc) else {
            return Err(ExportError::UnknownShortcutKey {
                key: sc.key.clone(),
                event: sc.event.clone(),
            });
        };
        let target_call = if let Some(wrapper) = idents.wrapper_fn(&sc.event) {
            format!("crate::ui::{wrapper}(&state)")
        } else if let Some(handler) = idents.handler_fn(&sc.event) {
            format!("crate::app::{handler}(&state)")
        } else {
            return Err(ExportError::UnresolvedHandler {
                source_screen: "Keyboard Shortcuts".to_string(),
                event_name: sc.display_string(),
                action_name: sc.event.clone(),
            });
        };
        shortcuts.push(ResolvedShortcut {
            shortcut_expr,
            label: sc.event.clone(),
            target_call,
        });
    }

    let mut referenced_components = HashSet::new();
    for screen in &project.screens {
        collect_visible_component_refs(&screen.root, &mut referenced_components);
    }
    for comp in &project.components {
        collect_visible_component_refs(&comp.root, &mut referenced_components);
    }

    let components = lowerer.lowered_components().to_vec();
    let node_state_fields = lowerer.node_state_fields().clone();
    let ui_fields = lowerer.fields().to_vec();
    let validated_fields = lowerer.validated_fields().to_vec();
    let placeholders = lowerer.has_placeholders();
    let assets = lowerer.assets().to_vec();
    let needs_tint_helper = lowerer.needs_tint_helper();
    let token_consts = lowerer.token_consts().clone();
    let windows = lowerer.into_windows();

    Ok(ResolvedProject {
        screens,
        components,
        referenced_components,
        overlays: overlay_plan.overlays,
        windows,
        node_states: idents.node_states().to_vec(),
        node_state_fields,
        ui_fields,
        validated_fields,
        materials,
        reactions,
        toast_host_field,
        shortcuts,
        placeholders,
        transitions,
        assets,
        needs_tint_helper,
        token_consts,
    })
}

/// Returns the call expression inside `ui.rs` to trigger `event_name`
/// (`fire_<h>(&state)` if reacting, else `crate::app::<h>(&state)`).
fn event_call_in_ui(idents: &IdentMap, event_name: &str) -> Option<String> {
    if let Some(wrapper) = idents.wrapper_fn(event_name) {
        Some(format!("{wrapper}(&state)"))
    } else {
        idents
            .handler_fn(event_name)
            .map(|h| format!("crate::app::{h}(&state)"))
    }
}

/// Lowers one event action to its closure pieces (design §4.4).
///
/// Navigation lowers to a direct `state.nav.*` call chosen by [`NavMode`]; a
/// named event lowers to a call to its user-owned handler in `app.rs`;
/// `ToggleColorScheme` lowers to `toggle_color_scheme()` in Adaptive mode (or a
/// safe no-op in Single mode so locked preferences are never flipped).
#[allow(clippy::too_many_arguments)]
pub(super) fn lower_event(
    action: &EventAction,
    source_screen: &str,
    event_name: &str,
    idents: &IdentMap,
    is_adaptive: bool,
    transitions: &TransitionPlan,
    overlays: &OverlayPlan,
    windows: &WindowPlan,
) -> Result<LoweredEvent, ExportError> {
    match action {
        EventAction::NavigateTo {
            screen,
            mode,
            transition,
        } => {
            if let Some(win) = windows.get(screen) {
                return Ok(LoweredEvent {
                    bindings: vec![
                        "let cx = cx.clone();".to_string(),
                        "let state = state.clone();".to_string(),
                    ],
                    pre_stmts: Vec::new(),
                    call: format!("{}(&cx, &state)", win.open_fn),
                    block_body: false,
                });
            }
            let target = idents
                .route_variant(screen)
                .ok_or_else(|| ExportError::BrokenNavRef {
                    source_screen: source_screen.to_string(),
                    event_name: event_name.to_string(),
                    target_screen: screen.clone(),
                })?;
            let call = if transitions.uses_per_call(source_screen, screen) {
                let effective = transition.unwrap_or(transitions.default);
                let method = match mode {
                    NavMode::Push => "push_with_transition",
                    NavMode::Replace => "replace_top_with_transition",
                    NavMode::Reset => "set_root_with_transition",
                };
                format!("nav.{method}(Screen::{target}, {})", effective.rust_expr())
            } else {
                let method = match mode {
                    NavMode::Push => "push",
                    NavMode::Replace => "replace_top",
                    NavMode::Reset => "set_root",
                };
                format!("nav.{method}(Screen::{target})")
            };
            Ok(LoweredEvent {
                bindings: vec!["let nav = state.nav.clone();".to_string()],
                pre_stmts: Vec::new(),
                call,
                block_body: false,
            })
        }
        EventAction::NavigateBack => {
            if windows.is_window(source_screen) {
                Ok(LoweredEvent {
                    bindings: vec!["let cx = cx.clone();".to_string()],
                    pre_stmts: Vec::new(),
                    call: "cx.close_window(cx.window_id())".to_string(),
                    block_body: false,
                })
            } else {
                Ok(LoweredEvent {
                    bindings: vec!["let nav = state.nav.clone();".to_string()],
                    pre_stmts: Vec::new(),
                    call: "nav.back();".to_string(),
                    block_body: true,
                })
            }
        }
        EventAction::PresentOverlay {
            screen,
            presentation,
        } => {
            let ov = overlays
                .get(screen)
                .ok_or_else(|| ExportError::BrokenNavRef {
                    source_screen: source_screen.to_string(),
                    event_name: event_name.to_string(),
                    target_screen: screen.clone(),
                })?;
            if let Some(ref pf) = ov.pres_field {
                let effective = presentation
                    .as_ref()
                    .filter(|p| p.is_overlay())
                    .unwrap_or(&ov.default_presentation);
                Ok(LoweredEvent {
                    bindings: vec![
                        format!("let vis = state.ui.{}.clone();", ov.vis_field),
                        format!("let pres = state.ui.{pf}.clone();"),
                    ],
                    pre_stmts: vec![format!("pres.set({});", effective.rust_expr())],
                    call: "vis.set(true)".to_string(),
                    block_body: true,
                })
            } else {
                Ok(LoweredEvent {
                    bindings: vec![format!("let vis = state.ui.{}.clone();", ov.vis_field)],
                    pre_stmts: Vec::new(),
                    call: "vis.set(true)".to_string(),
                    block_body: false,
                })
            }
        }
        EventAction::DismissOverlay => {
            if windows.is_window(source_screen) {
                Ok(LoweredEvent {
                    bindings: vec!["let cx = cx.clone();".to_string()],
                    pre_stmts: Vec::new(),
                    call: "cx.close_window(cx.window_id())".to_string(),
                    block_body: false,
                })
            } else if let Some(ov) = overlays.get(source_screen) {
                Ok(LoweredEvent {
                    bindings: vec![format!("let vis = state.ui.{}.clone();", ov.vis_field)],
                    pre_stmts: Vec::new(),
                    call: "vis.set(false)".to_string(),
                    block_body: false,
                })
            } else if overlays.is_empty() {
                Ok(LoweredEvent {
                    bindings: Vec::new(),
                    pre_stmts: Vec::new(),
                    call: "()".to_string(),
                    block_body: false,
                })
            } else if overlays.overlays.len() == 1 {
                let ov = &overlays.overlays[0];
                Ok(LoweredEvent {
                    bindings: vec![format!("let vis = state.ui.{}.clone();", ov.vis_field)],
                    pre_stmts: Vec::new(),
                    call: "vis.set(false)".to_string(),
                    block_body: false,
                })
            } else {
                let mut pre_stmts: Vec<String> = overlays
                    .overlays
                    .iter()
                    .take(overlays.overlays.len() - 1)
                    .map(|ov| format!("state.ui.{}.set(false);", ov.vis_field))
                    .collect();
                let last = &overlays.overlays[overlays.overlays.len() - 1];
                let call = format!("state.ui.{}.set(false)", last.vis_field);
                let _ = &mut pre_stmts;
                Ok(LoweredEvent {
                    bindings: vec!["let state = state.clone();".to_string()],
                    pre_stmts,
                    call,
                    block_body: true,
                })
            }
        }
        EventAction::Handler { name, item_args } => {
            let mut bindings = vec!["let state = state.clone();".to_string()];
            let non_empty_args: Vec<&str> = item_args
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            let capture_names = item_arg_capture_names(item_args);
            for (cap, expr) in capture_names.iter().zip(non_empty_args.iter()) {
                bindings.push(format!("let {cap} = {expr}.clone();"));
            }
            let call_args = if capture_names.is_empty() {
                "&state".to_string()
            } else {
                format!(
                    "&state, {}",
                    capture_names
                        .iter()
                        .map(|c| format!("{c}.clone()"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let call = if let Some(wrapper) = idents.wrapper_fn(name) {
                format!("{wrapper}({call_args})")
            } else {
                let handler =
                    idents
                        .handler_fn(name)
                        .ok_or_else(|| ExportError::UnresolvedHandler {
                            source_screen: source_screen.to_string(),
                            event_name: event_name.to_string(),
                            action_name: name.clone(),
                        })?;
                format!("crate::app::{handler}({call_args})")
            };
            Ok(LoweredEvent {
                bindings,
                pre_stmts: Vec::new(),
                call,
                block_body: false,
            })
        }
        EventAction::ToggleColorScheme => Ok(LoweredEvent {
            bindings: Vec::new(),
            pre_stmts: Vec::new(),
            call: if is_adaptive {
                "toggle_color_scheme()".to_string()
            } else {
                "()".to_string()
            },
            block_body: false,
        }),
        EventAction::ComponentEvent { name } => Ok(LoweredEvent {
            bindings: Vec::new(),
            pre_stmts: Vec::new(),
            call: format!("{name}()"),
            block_body: false,
        }),
    }
}

/// Escapes a string for a Rust string literal. Quotes, backslashes, and the
/// common whitespace controls are escaped; every other control or non-ASCII
/// character becomes `\u{..}`, so generated literals are pure ASCII.
pub(super) fn escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(ch),
            c => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
        }
    }
    out
}

// =============================================================================
// ui.rs
// =============================================================================

const UI_HEADER: &str = "\
//! Generated UI - do not edit.
//!
//! Regenerated on every export from your Lumina Builder design. Your state and
//! event handlers live in `app.rs`, which is never overwritten. Navigation is
//! wired directly to `state.nav`; named events call your handlers in `app.rs`.
";

/// The extra line the header carries when some node could not be lowered.
const UI_HEADER_PLACEHOLDERS: &str = "\
//!
//! Images, icons, and custom widgets have no crate-side form yet, so they
//! export as a labelled panel holding their place in the layout, exactly as
//! the canvas draws them.
";

/// Symbols the emitted bodies may reach for that `lumina_ui::prelude` does not
/// re-export, paired with the module they come from. The import list is built
/// by looking for them in the emitted source, so it can never name something
/// the bodies stopped using.
const EXTRA_IMPORTS: [(&str, &str); 32] = [
    ("lumina", "AdaptiveVibrancyConfig"),
    ("lumina", "AlignItems"),
    ("lumina", "BackdropConfig"),
    ("lumina", "BackfaceVisibility"),
    ("lumina", "BlendSpace"),
    ("lumina", "BlurAlgorithm"),
    ("lumina", "BlurRamp"),
    ("lumina", "ColorMatrix"),
    ("lumina", "ColorScheme"),
    ("lumina", "Dimension"),
    ("lumina", "DisplacementShape"),
    ("lumina", "FlexWrap"),
    ("lumina", "FontWeight"),
    ("lumina", "GlassVariant"),
    ("lumina", "ImageFit"),
    ("lumina", "JustifyContent"),
    ("lumina", "Key"),
    ("lumina", "LightingMode"),
    ("lumina", "LoopMode"),
    ("lumina", "Material"),
    ("lumina", "Modifier"),
    ("lumina", "RichText"),
    ("lumina", "Role"),
    ("lumina", "Rotation3D"),
    ("lumina", "Shadow"),
    ("lumina", "ShadowMode"),
    ("lumina", "Shortcut"),
    ("lumina", "SurfaceEffect"),
    ("lumina", "TransformStyle"),
    ("lumina", "VibrancyBlendMode"),
    ("lumina_ui::theme", "ShadowLevel"),
    ("lumina_ui::theme", "TextTier"),
];

/// Formats a project [`KeyboardShortcut`] as a `lumina::Shortcut` constructor
/// expression (`Shortcut::key_only`, `Shortcut::new`, or `Shortcut::with_modifiers`).
pub(super) fn shortcut_rust_expr(sc: &crate::description::KeyboardShortcut) -> Option<String> {
    let (_, key_variant) = sc.resolve_key()?;
    Some(match sc.modifiers.as_slice() {
        [] => format!("Shortcut::key_only(Key::{key_variant})"),
        [m] => format!("Shortcut::new({}, Key::{key_variant})", m.rust_expr()),
        many => {
            let list = many
                .iter()
                .map(|m| m.rust_expr())
                .collect::<Vec<_>>()
                .join(", ");
            format!("Shortcut::with_modifiers([{list}], Key::{key_variant})")
        }
    })
}

/// The `use` lines `body` needs beyond the prelude: the `lumina` line and the
/// `lumina_ui::theme` line, either of which may be empty.
fn extra_imports(body: &str) -> (String, String) {
    let line = |module: &str| {
        let used: Vec<&str> = EXTRA_IMPORTS
            .iter()
            .filter(|(m, symbol)| {
                *m == module
                    && (body.contains(&format!("{symbol}::"))
                        || body.contains(&format!("{symbol} {{"))
                        || body.contains(&format!("-> {symbol}")))
            })
            .map(|(_, symbol)| *symbol)
            .collect();
        match used.len() {
            0 => String::new(),
            1 => format!("use {module}::{};\n", used[0]),
            _ => format!("use {module}::{{{}}};\n", used.join(", ")),
        }
    };
    (line("lumina"), line("lumina_ui::theme"))
}

const TINT_MATRIX_FN: &str = "\n/// Multiplicative tint colour filter blended by the tint alpha.\nfn tint_filter(color: Color) -> Filter {\n    let a = color.a.clamp(0.0, 1.0);\n    let r = 1.0 - a + color.r * a;\n    let g = 1.0 - a + color.g * a;\n    let b = 1.0 - a + color.b * a;\n    Filter::ColorMatrix(ColorMatrix {\n        matrix: [\n            [r, 0.0, 0.0, 0.0],\n            [0.0, g, 0.0, 0.0],\n            [0.0, 0.0, b, 0.0],\n            [0.0, 0.0, 0.0, 1.0],\n        ],\n        offset: [0.0; 4],\n    })\n}\n";

fn emit_token_consts(out: &mut String, consts: &BTreeMap<String, (String, String)>) {
    if consts.is_empty() {
        return;
    }
    for (name, (ty, expr)) in consts {
        let _ = writeln!(out, "const {name}: {ty} = {expr};");
    }
    out.push('\n');
}

fn emit_asset_consts(out: &mut String, assets: &[ExportAssetEntry]) {
    if assets.is_empty() {
        return;
    }
    for asset in assets {
        let include_path = format!("../{}", escape_str(&asset.rel_path));
        let single_line = format!(
            "const {}: &[u8] = include_bytes!(\"{include_path}\");",
            asset.const_name
        );
        if single_line.len() <= 100 {
            let _ = writeln!(out, "{single_line}");
        } else {
            let _ = writeln!(out, "const {}: &[u8] =", asset.const_name);
            let _ = writeln!(out, "    include_bytes!(\"{include_path}\");");
        }
    }
    out.push('\n');
}

/// Emits `ui.rs`: the `Screen` enum, `UiState`, the `view` stack,
/// `screen_label`, named material constructors, and one `{name}_view` per screen.
fn ui_rs(resolved: &ResolvedProject) -> String {
    let mut bodies = reaction_wrapper_fns(resolved);
    bodies.push_str(&material_fns(resolved));
    if resolved.needs_tint_helper {
        bodies.push_str(TINT_MATRIX_FN);
    }
    bodies.push_str(&component_views(resolved));
    bodies.push_str(&window_helper_fns(resolved));
    bodies.push_str(&screen_views(resolved));
    bodies.push_str(&validation_fns(resolved));

    let mut out = String::new();
    out.push_str(UI_HEADER);
    if resolved.placeholders {
        out.push_str(UI_HEADER_PLACEHOLDERS);
    }
    out.push('\n');
    if resolved.toast_host_field.is_some() {
        out.push_str("use std::time::Duration;\n\n");
    }
    // Sorted the way `rustfmt` sorts a contiguous run of imports: `lumina`
    // before `lumina_ui`, and `prelude` before `theme` before `widgets` within it.
    let (lumina, lumina_ui_theme) = extra_imports(&bodies);
    out.push_str(&lumina);
    out.push_str("use lumina_ui::prelude::*;\n");
    out.push_str(&lumina_ui_theme);
    if bodies.contains("image_bytes(") {
        out.push_str("use lumina_ui::widgets::image_bytes;\n");
    }
    out.push_str("\nuse crate::app::AppState;\n");
    out.push('\n');

    emit_asset_consts(&mut out, &resolved.assets);
    emit_token_consts(&mut out, &resolved.token_consts);

    let screens = &resolved.screens;
    let route_screens: Vec<&ResolvedScreen> = screens.iter().filter(|s| s.is_route).collect();

    // Screen enum.
    out.push_str("/// The app's screens - the route type driving `NavPath` and\n");
    out.push_str("/// `NavigationStack`. One unit variant per screen.\n");
    out.push_str("#[derive(Clone, PartialEq, Eq)]\n");
    out.push_str("pub enum Screen {\n");
    for screen in &route_screens {
        let _ = writeln!(out, "    {},", screen.variant);
    }
    out.push_str("}\n\n");

    emit_node_state_enums(&mut out, &resolved.node_states);

    emit_component_state_structs(
        &mut out,
        &resolved.components,
        &resolved.referenced_components,
    );

    emit_ui_state(&mut out, &resolved.ui_fields);

    // view().
    let active_shell = screens
        .iter()
        .find(|s| s.is_shell)
        .filter(|_| route_screens.iter().any(|r| r.use_shell));
    let has_overlays = !resolved.overlays.is_empty();
    let has_guards = resolved.reactions.iter().any(|r| r.guard.is_some());
    let has_attachments = has_overlays || has_guards || resolved.toast_host_field.is_some();
    let view_uses_cx = resolved.view_uses_cx();
    let any_route_uses_cx = route_screens.iter().any(|s| s.body.uses_cx);

    out.push_str("/// The app's root view: the navigation stack over the screens.\n");
    if view_uses_cx {
        out.push_str("pub fn view(cx: &AppContext, state: &AppState) -> View {\n");
    } else {
        out.push_str("pub fn view(state: &AppState) -> View {\n");
    }
    if let Some(shell) = active_shell {
        out.push_str("    let nav = NavigationStack::new(&state.nav)\n");
        out.push_str("        .destination({\n");
        if any_route_uses_cx {
            out.push_str("            let cx = cx.clone();\n");
        }
        out.push_str("            let state = state.clone();\n");
        out.push_str("            move |route, _scope| match route {\n");
        for screen in &route_screens {
            if screen.body.uses_cx {
                let _ = writeln!(
                    out,
                    "                Screen::{} => {}(&cx, &state),",
                    screen.variant, screen.view_fn
                );
            } else {
                let _ = writeln!(
                    out,
                    "                Screen::{} => {}(&state),",
                    screen.variant, screen.view_fn
                );
            }
        }
        out.push_str("            }\n");
        out.push_str("        })\n");
        if !resolved.transitions.pair_overrides.is_empty() {
            out.push_str("        .transition_for(|from, to| match (from, to) {\n");
            for (from_var, to_var, kind) in &resolved.transitions.pair_overrides {
                let _ = writeln!(
                    out,
                    "            (Screen::{from_var}, Screen::{to_var}) => {},",
                    kind.rust_expr()
                );
            }
            let _ = writeln!(
                out,
                "            _ => {},",
                resolved.transitions.default.rust_expr()
            );
            out.push_str("        })\n");
        } else if !resolved.transitions.default.is_default() {
            let _ = writeln!(
                out,
                "        .transition({})",
                resolved.transitions.default.rust_expr()
            );
        }
        out.push_str("        .screen_label(screen_label)\n");
        // Clip navigation transition snapshots to the shell's RouteOutlet bounds
        // so page transitions do not paint over the App Shell chrome.
        out.push_str("        .clip_to_bounds(true)\n");
        out.push_str("        .build();\n");

        let shell_call = if shell.body.uses_cx {
            format!("{}(cx, state, nav)", shell.view_fn)
        } else {
            format!("{}(state, nav)", shell.view_fn)
        };
        let opt_out_variants: Vec<&str> = route_screens
            .iter()
            .filter(|r| !r.use_shell)
            .map(|r| r.variant.as_str())
            .collect();
        if opt_out_variants.is_empty() {
            let _ = writeln!(out, "    {shell_call}");
        } else {
            let pat = opt_out_variants
                .iter()
                .map(|v| format!("Screen::{v}"))
                .collect::<Vec<_>>()
                .join(" | ");
            if has_attachments {
                out.push_str("    let root = match state.nav.top() {\n");
                let _ = writeln!(out, "        Some({pat}) => nav,");
                let _ = writeln!(out, "        _ => {shell_call},");
                out.push_str("    };\n");
                out.push_str("    root\n");
            } else {
                out.push_str("    match state.nav.top() {\n");
                let _ = writeln!(out, "        Some({pat}) => nav,");
                let _ = writeln!(out, "        _ => {shell_call},");
                out.push_str("    }\n");
            }
        }
    } else {
        out.push_str("    NavigationStack::new(&state.nav)\n");
        out.push_str("        .destination({\n");
        if any_route_uses_cx {
            out.push_str("            let cx = cx.clone();\n");
        }
        out.push_str("            let state = state.clone();\n");
        out.push_str("            move |route, _scope| match route {\n");
        for screen in &route_screens {
            if screen.body.uses_cx {
                let _ = writeln!(
                    out,
                    "                Screen::{} => {}(&cx, &state),",
                    screen.variant, screen.view_fn
                );
            } else {
                let _ = writeln!(
                    out,
                    "                Screen::{} => {}(&state),",
                    screen.variant, screen.view_fn
                );
            }
        }
        out.push_str("            }\n");
        out.push_str("        })\n");
        if !resolved.transitions.pair_overrides.is_empty() {
            out.push_str("        .transition_for(|from, to| match (from, to) {\n");
            for (from_var, to_var, kind) in &resolved.transitions.pair_overrides {
                let _ = writeln!(
                    out,
                    "            (Screen::{from_var}, Screen::{to_var}) => {},",
                    kind.rust_expr()
                );
            }
            let _ = writeln!(
                out,
                "            _ => {},",
                resolved.transitions.default.rust_expr()
            );
            out.push_str("        })\n");
        } else if !resolved.transitions.default.is_default() {
            let _ = writeln!(
                out,
                "        .transition({})",
                resolved.transitions.default.rust_expr()
            );
        }
        out.push_str("        .screen_label(screen_label)\n");
        out.push_str("        .build()\n");
    }
    if has_attachments {
        for ov in &resolved.overlays {
            let ov_uses_cx = resolved
                .screens
                .iter()
                .find(|s| s.name == ov.screen_name)
                .is_some_and(|s| s.body.uses_cx);
            emit_overlay_presentation(&mut out, ov, ov_uses_cx);
        }
        for reaction in &resolved.reactions {
            if let Some(ref guard) = reaction.guard {
                emit_guard_modal(
                    &mut out,
                    reaction,
                    guard,
                    resolved.toast_host_field.as_deref(),
                );
            }
        }
        if let Some(ref toast_field) = resolved.toast_host_field {
            let _ = writeln!(out, "        .toasts(&state.ui.{toast_field})");
        }
    } else if active_shell.is_none() {
        out.push_str(
            "    // Overlay presentations (sheets, drawers, modals) attach here when you\n",
        );
        out.push_str("    // add them.\n");
    }
    out.push_str("}\n\n");

    // screen_label().
    out.push_str("/// Maps each route to its display name for the screen-change\n");
    out.push_str("/// announcement read by assistive technology.\n");
    out.push_str("fn screen_label(route: &Screen) -> String {\n");
    out.push_str("    match route {\n");
    for screen in &route_screens {
        let _ = writeln!(
            out,
            "        Screen::{} => \"{}\".to_string(),",
            screen.variant,
            escape_str(&screen.name)
        );
    }
    out.push_str("    }\n");
    out.push_str("}\n");

    out.push_str(&bodies);
    out
}

/// Emits one `pub enum <Name>State` per stateful widget node (§1.16).
///
/// Variants are transitioned from user handlers in `app.rs` (e.g.
/// `state.ui.task_list_state.set(TaskListState::Loading)`), so `#[allow(dead_code)]`
/// keeps freshly exported apps warning-clean before handlers are written.
fn emit_node_state_enums(out: &mut String, node_states: &[NodeStateIdent]) {
    for st in node_states {
        let _ = writeln!(
            out,
            "/// Visual states for `{}`.",
            escape_str(&st.node_label)
        );
        out.push_str("#[allow(dead_code)]\n");
        out.push_str("#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]\n");
        let _ = writeln!(out, "pub enum {} {{", st.enum_name);
        out.push_str("    #[default]\n");
        out.push_str("    Default,\n");
        for (_, variant) in &st.variants {
            let _ = writeln!(out, "    {variant},");
        }
        out.push_str("}\n\n");
    }
}

/// Emits `UiState` — one field per stateful widget in the design — and its
/// constructor, seeded from the values the designer set. It is generated, so
/// adding a control grows this struct rather than the user's `app.rs`, which
/// holds it as one stable `ui` field. A design with no stateful widget emits
/// nothing at all.
fn emit_state_init_field(out: &mut String, name: &str, init: &str) {
    let single = format!("            {name}: {init},");
    if single.len() <= 100 {
        let _ = writeln!(out, "{single}");
        return;
    }
    if let Some((callee, rest)) = init.split_once('(')
        && let Some(inner) = rest.strip_suffix(')')
        && callee.ends_with("CalendarState::range")
    {
        let mut depth = 0usize;
        let mut split_at = None;
        for (idx, ch) in inner.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    split_at = Some(idx);
                    break;
                }
                _ => {}
            }
        }
        if let Some(idx) = split_at {
            let a = inner[..idx].trim();
            let b = inner[idx + 1..].trim();
            let _ = writeln!(out, "            {name}: {callee}(");
            let _ = writeln!(out, "                {a},");
            let _ = writeln!(out, "                {b},");
            let _ = writeln!(out, "            ),");
            return;
        }
    }
    let _ = writeln!(out, "{single}");
}

fn emit_ui_state(out: &mut String, fields: &[UiField]) {
    if fields.is_empty() {
        return;
    }
    out.push_str("/// The widget state the generated view owns: one field per control that\n");
    out.push_str("/// holds a value. Every field is a cheap, cloneable handle, so `UiState`\n");
    out.push_str("/// is `Clone` and every clone observes the same cells. Read them from your\n");
    out.push_str("/// handlers as `state.ui.<field>`.\n");
    out.push_str("#[derive(Clone)]\n");
    out.push_str("pub struct UiState {\n");
    for field in fields {
        let _ = writeln!(out, "    pub {}: {},", field.name, field.ty);
    }
    out.push_str("}\n\n");

    out.push_str("impl UiState {\n");
    out.push_str("    /// Creates the widget state, seeded from the design.\n");
    out.push_str("    pub fn new() -> Self {\n");
    out.push_str("        Self {\n");
    for field in fields {
        emit_state_init_field(out, &field.name, &field.init);
    }
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
}

/// Emits one `pub fn fire_<h>(state: &AppState, ...)` wrapper per reacting event.
fn reaction_wrapper_fns(resolved: &ResolvedProject) -> String {
    let mut out = String::new();
    let toast_field = resolved.toast_host_field.as_deref();
    for r in &resolved.reactions {
        out.push('\n');
        let _ = writeln!(
            out,
            "/// Fires the `{}` event with its configured reactions.",
            escape_str(&r.event_name)
        );
        let sig_params = if r.params.is_empty() {
            "state: &AppState".to_string()
        } else {
            format!(
                "state: &AppState, {}",
                r.params
                    .iter()
                    .map(|p| format!("{}: {}", p.param_name, p.ty))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let forward_args = if r.params.is_empty() {
            "state".to_string()
        } else {
            format!(
                "state, {}",
                r.params
                    .iter()
                    .map(|p| p.param_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let _ = writeln!(out, "pub fn {}({sig_params}) {{", r.wrapper_fn);
        match r.guard.as_ref() {
            Some(g) if g.variant == GuardVariant::Confirm => {
                if let Some(ref af) = g.args_field {
                    let tuple_val = if r.params.len() == 1 {
                        r.params[0].param_name.clone()
                    } else {
                        format!(
                            "({})",
                            r.params
                                .iter()
                                .map(|p| p.param_name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    let _ = writeln!(out, "    state.ui.{af}.set(Some({tuple_val}));");
                }
                let _ = writeln!(out, "    state.ui.{}.set(true);", g.signal_field);
            }
            Some(g) => {
                // Alert guard: handler (and any toast) runs first, then alert opens.
                let _ = writeln!(out, "    crate::app::{}({forward_args});", r.handler_fn);
                if let (Some(t), Some(tf)) = (r.toast.as_ref(), toast_field) {
                    let show = toast_show_expr(tf, t, "state");
                    let _ = writeln!(out, "    {};", show.render(4));
                }
                let _ = writeln!(out, "    state.ui.{}.set(true);", g.signal_field);
            }
            None => {
                let _ = writeln!(out, "    crate::app::{}({forward_args});", r.handler_fn);
                if let (Some(t), Some(tf)) = (r.toast.as_ref(), toast_field) {
                    let show = toast_show_expr(tf, t, "state");
                    let _ = writeln!(out, "    {};", show.render(4));
                }
            }
        }
        out.push_str("}\n");
    }
    out
}

/// Renders a [`ScreenPresentation`] as a `rustfmt`-clean `Presentation` expression
/// at the given base indentation (`indent` spaces on continuation lines).
fn presentation_expr_indented(pres: &ScreenPresentation, indent: usize) -> String {
    let pad_outer = " ".repeat(indent);
    let pad_inner = " ".repeat(indent + 4);
    match pres {
        ScreenPresentation::Replace
        | ScreenPresentation::Window { .. }
        | ScreenPresentation::Modal {
            max_width: None,
            max_height: None,
        } => "Presentation::modal()".to_string(),
        ScreenPresentation::Modal {
            max_width,
            max_height,
        } => {
            let mw = match max_width {
                Some(v) => format!("Some({v:?})"),
                None => "None".to_string(),
            };
            let mh = match max_height {
                Some(v) => format!("Some({v:?})"),
                None => "None".to_string(),
            };
            format!(
                "Presentation::Modal {{\n{pad_inner}max_width: {mw},\n{pad_inner}max_height: {mh},\n{pad_outer}}}"
            )
        }
        ScreenPresentation::Sheet {
            detent: None,
            grabber: true,
        } => "Presentation::sheet()".to_string(),
        ScreenPresentation::Sheet { detent, grabber } => {
            let detents = match detent {
                None => "vec![Detent::MEDIUM, Detent::LARGE]".to_string(),
                Some(d) => format!("vec![{}]", d.rust_expr()),
            };
            format!(
                "Presentation::Sheet {{\n{pad_inner}detents: {detents},\n{pad_inner}initial: 0,\n{pad_inner}grabber: {grabber},\n{pad_outer}}}"
            )
        }
        ScreenPresentation::Drawer { edge, size } => {
            format!("Presentation::drawer({}, {size:?})", edge.rust_expr())
        }
        ScreenPresentation::Fullscreen => "Presentation::Fullscreen".to_string(),
    }
}

/// Emits one overlay presentation attachment in `view()` (§1.14).
///
/// Uses the ergonomic sugar modifiers (`.modal`, `.sheet`, `.drawer`,
/// `.fullscreen_cover`) when the screen uses style defaults and has no
/// per-action override or backdrop-dismiss override. Falls back to `.present`
/// for custom presentation properties or dynamic override signals, and to
/// `.child(Presented::new(...).dismiss_on_backdrop(...).build())` when
/// `dismiss_on_backdrop` diverges from the style default.
fn emit_overlay_presentation(out: &mut String, ov: &ResolvedOverlay, ov_uses_cx: bool) {
    let mut stmts = Vec::new();
    let mut args = Vec::new();
    if ov_uses_cx {
        stmts.push("let cx = cx.clone();".to_string());
        args.push(Expr::atom("&cx"));
    }
    stmts.push("let state = state.clone();".to_string());
    args.push(Expr::atom("&state"));
    let view_block = Expr::Block {
        stmts,
        tail: Box::new(Expr::Closure {
            params: "move ||".to_string(),
            body: Box::new(Expr::call(ov.view_fn.clone(), args)),
        }),
    };
    let vis_ref = format!("&state.ui.{}", ov.vis_field);

    // Explicit dismiss_on_backdrop override requires `Presented::new(...)`.
    if let Some(dismiss_backdrop) = ov.dismiss_override {
        let pres_expr = match ov.pres_field.as_ref() {
            Some(pf) => format!("state.ui.{pf}.get()"),
            None => presentation_expr_indented(&ov.default_presentation, 16),
        };
        let _ = writeln!(out, "        .child(");
        let _ = writeln!(out, "            Presented::new({vis_ref})");
        let _ = writeln!(out, "                .presentation({pres_expr})");
        let _ = writeln!(
            out,
            "                .dismiss_on_backdrop({dismiss_backdrop})"
        );
        let _ = writeln!(out, "                .content({})", view_block.render(16));
        let _ = writeln!(out, "                .build(),");
        out.push_str("        )\n");
        return;
    }

    // Dynamic presentation override via `Signal<Presentation>`.
    if let Some(ref pf) = ov.pres_field {
        let pres_arg = format!("state.ui.{pf}.get()");
        let args_opening = format!("{vis_ref}, {pres_arg}, {{");
        let head = format!("        .present({vis_ref}, {pres_arg}, ");
        if args_opening.len() <= 60 && head.len() < 100 {
            let _ = writeln!(out, "{head}{})", view_block.render(8));
        } else {
            let _ = writeln!(out, "        .present(");
            let _ = writeln!(out, "            {vis_ref},");
            let _ = writeln!(out, "            {pres_arg},");
            let _ = writeln!(out, "            {},", view_block.render(12));
            out.push_str("        )\n");
        }
        return;
    }

    // Sugar modifiers when the screen uses lumina-ui's per-style defaults.
    if ov.default_presentation.uses_sugar_defaults() {
        let (method, args_opening, head) = match &ov.default_presentation {
            ScreenPresentation::Modal { .. }
            | ScreenPresentation::Replace
            | ScreenPresentation::Window { .. } => (
                "modal",
                format!("{vis_ref}, {{"),
                format!("        .modal({vis_ref}, "),
            ),
            ScreenPresentation::Sheet { .. } => (
                "sheet",
                format!("{vis_ref}, {{"),
                format!("        .sheet({vis_ref}, "),
            ),
            ScreenPresentation::Drawer { edge, .. } => (
                "drawer",
                format!("{}, {vis_ref}, {{", edge.rust_expr()),
                format!("        .drawer({}, {vis_ref}, ", edge.rust_expr()),
            ),
            ScreenPresentation::Fullscreen => (
                "fullscreen_cover",
                format!("{vis_ref}, {{"),
                format!("        .fullscreen_cover({vis_ref}, "),
            ),
        };
        if args_opening.len() <= 60 && head.len() < 100 {
            let _ = writeln!(out, "{head}{})", view_block.render(8));
        } else {
            let _ = writeln!(out, "        .{method}(");
            if let ScreenPresentation::Drawer { edge, .. } = &ov.default_presentation {
                let _ = writeln!(out, "            {},", edge.rust_expr());
            }
            let _ = writeln!(out, "            {vis_ref},");
            let _ = writeln!(out, "            {},", view_block.render(12));
            out.push_str("        )\n");
        }
        return;
    }

    // Custom presentation properties → `.present(&state.ui.<vis>, Presentation::..., { ... })`.
    let pres_inline = presentation_expr_indented(&ov.default_presentation, 8);
    let args_opening = format!("{vis_ref}, {pres_inline}, {{");
    let head = format!("        .present({vis_ref}, {pres_inline}, ");
    if !pres_inline.contains('\n') && args_opening.len() <= 60 && head.len() < 100 {
        let _ = writeln!(out, "{head}{})", view_block.render(8));
    } else {
        let pres_multiline = presentation_expr_indented(&ov.default_presentation, 12);
        let _ = writeln!(out, "        .present(");
        let _ = writeln!(out, "            {vis_ref},");
        let _ = writeln!(out, "            {pres_multiline},");
        let _ = writeln!(out, "            {},", view_block.render(12));
        out.push_str("        )\n");
    }
}

/// Emits one `.modal(&state.ui.<field>, { ... })` attachment in `view()`.
fn emit_guard_modal(
    out: &mut String,
    reaction: &ResolvedReaction,
    guard: &ResolvedGuard,
    toast_host_field: Option<&str>,
) {
    let ctor = match guard.variant {
        GuardVariant::Confirm => "confirm_dialog",
        GuardVariant::Alert => "alert_dialog",
    };
    let mut dialog = Expr::call(
        ctor,
        vec![
            Expr::atom(format!("\"{}\"", escape_str(&guard.title))),
            Expr::atom(format!("\"{}\"", escape_str(&guard.message))),
        ],
    );

    match guard.variant {
        GuardVariant::Confirm => {
            if guard.destructive {
                dialog = dialog.method("danger", vec![Expr::atom("true")]);
            }
            if let Some(ref lbl) = guard.confirm_label {
                dialog = dialog.method(
                    "confirm_label",
                    vec![Expr::atom(format!("\"{}\"", escape_str(lbl)))],
                );
            }
            if let Some(ref lbl) = guard.cancel_label {
                dialog = dialog.method(
                    "cancel_label",
                    vec![Expr::atom(format!("\"{}\"", escape_str(lbl)))],
                );
            }
            let mut confirm_stmts = if let Some(ref af) = guard.args_field {
                let pat = if reaction.params.len() == 1 {
                    reaction.params[0].param_name.clone()
                } else {
                    format!(
                        "({})",
                        reaction
                            .params
                            .iter()
                            .map(|p| p.param_name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                let args = reaction
                    .params
                    .iter()
                    .map(|p| p.param_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                vec![format!(
                    "if let Some({pat}) = state.ui.{af}.get_untracked() {{\n    crate::app::{}(&state, {args});\n}}",
                    reaction.handler_fn
                )]
            } else {
                vec![format!("crate::app::{}(&state);", reaction.handler_fn)]
            };
            if let (Some(t), Some(tf)) = (reaction.toast.as_ref(), toast_host_field) {
                let show_expr = toast_show_expr(tf, t, "state");
                // Render at the inner `on_confirm` block's true column (28) so
                // width wrapping matches rustfmt, then strip the leading indent
                // on continuation lines because `Expr::Block` prepends it.
                let rendered = format!("{};", strip_continuation_indent(&show_expr.render(28), 28));
                confirm_stmts.push(rendered);
            }
            let confirm_body = Expr::Block {
                stmts: confirm_stmts,
                tail: Box::new(Expr::atom(format!(
                    "state.ui.{}.set(false)",
                    guard.signal_field
                ))),
            };
            dialog = dialog.method(
                "on_confirm",
                vec![Expr::Block {
                    stmts: vec!["let state = state.clone();".to_string()],
                    tail: Box::new(Expr::Closure {
                        params: "move ||".to_string(),
                        body: Box::new(confirm_body),
                    }),
                }],
            );

            let cancel_body = if let Some(ref cancel_call) = guard.cancel_call {
                Expr::Block {
                    stmts: vec![format!("{cancel_call};")],
                    tail: Box::new(Expr::atom(format!(
                        "state.ui.{}.set(false)",
                        guard.signal_field
                    ))),
                }
            } else {
                Expr::atom(format!("state.ui.{}.set(false)", guard.signal_field))
            };
            dialog = dialog.method(
                "on_cancel",
                vec![Expr::Block {
                    stmts: vec!["let state = state.clone();".to_string()],
                    tail: Box::new(Expr::Closure {
                        params: "move ||".to_string(),
                        body: Box::new(cancel_body),
                    }),
                }],
            );
        }
        GuardVariant::Alert => {
            if let Some(ref lbl) = guard.confirm_label {
                dialog = dialog.method(
                    "ok_label",
                    vec![Expr::atom(format!("\"{}\"", escape_str(lbl)))],
                );
            }
            dialog = dialog.method(
                "on_confirm",
                vec![Expr::Block {
                    stmts: vec!["let state = state.clone();".to_string()],
                    tail: Box::new(Expr::Closure {
                        params: "move ||".to_string(),
                        body: Box::new(Expr::atom(format!(
                            "state.ui.{}.set(false)",
                            guard.signal_field
                        ))),
                    }),
                }],
            );
        }
    }

    dialog = dialog.method0("build");
    let modal_arg = Expr::Block {
        stmts: vec!["let state = state.clone();".to_string()],
        tail: Box::new(Expr::Closure {
            params: "move ||".to_string(),
            body: Box::new(dialog),
        }),
    };
    let head = format!("        .modal(&state.ui.{}, ", guard.signal_field);
    if head.len() < 100 {
        let _ = writeln!(out, "{head}{})", modal_arg.render(8));
    } else {
        let _ = writeln!(out, "        .modal(");
        let _ = writeln!(out, "            &state.ui.{},", guard.signal_field);
        let _ = writeln!(out, "            {},", modal_arg.render(12));
        out.push_str("        )\n");
    }
}

/// Builds a `state.ui.<toasts>.show(toast(...), Duration::...)` expression.
fn toast_show_expr(toast_host_field: &str, t: &ResolvedToast, state_ident: &str) -> Expr {
    let mut card = Expr::call(
        "toast",
        vec![Expr::atom(format!("\"{}\"", escape_str(&t.text)))],
    )
    .method("variant", vec![Expr::atom(t.variant.rust_expr())]);

    if let Some((ref label, ref action_call)) = t.action {
        card = card
            .method(
                "action",
                vec![Expr::atom(format!("\"{}\"", escape_str(label)))],
            )
            .method(
                "on_action",
                vec![Expr::Block {
                    stmts: vec!["let state = state.clone();".to_string()],
                    tail: Box::new(Expr::Closure {
                        params: "move ||".to_string(),
                        body: Box::new(Expr::atom(action_call.clone())),
                    }),
                }],
            );
    }

    let duration = if t.duration_secs <= 0.0 {
        Expr::atom("Duration::ZERO")
    } else {
        Expr::call(
            "Duration::from_secs_f32",
            vec![Expr::atom(format_f32_literal(t.duration_secs))],
        )
    };

    Expr::call(
        format!("{state_ident}.ui.{toast_host_field}.show"),
        vec![card, duration],
    )
}

fn format_f32_literal(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn strip_continuation_indent(rendered: &str, indent: usize) -> String {
    let prefix = " ".repeat(indent);
    rendered
        .lines()
        .enumerate()
        .map(|(i, line)| {
            if i == 0 {
                line
            } else {
                line.strip_prefix(&prefix).unwrap_or(line)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Emits one constructor function per named material in `Project::materials`.
fn material_fns(resolved: &ResolvedProject) -> String {
    let mut out = String::new();
    for mat in &resolved.materials {
        let _ = writeln!(out, "\nfn {}() -> Material {{", mat.fn_name);
        for line in mat.expr.lines() {
            let _ = writeln!(out, "    {line}");
        }
        out.push_str("}\n");
    }
    out
}

/// Emits companion state structs (`pub struct <Name>State`) for stateful reusable components.
fn emit_component_state_structs(
    out: &mut String,
    components: &[LoweredComponent],
    referenced: &HashSet<crate::description::ComponentId>,
) {
    for comp in components {
        if comp.state_fields.is_empty() {
            continue;
        }
        let is_used = referenced.contains(&comp.id);
        let _ = writeln!(
            out,
            "/// Widget state owned by one instance of `{}`.",
            escape_str(&comp.name)
        );
        if !is_used {
            out.push_str("#[allow(dead_code)]\n");
        }
        out.push_str("#[derive(Clone)]\n");
        let _ = writeln!(out, "pub struct {} {{", comp.state_struct);
        for field in &comp.state_fields {
            let _ = writeln!(out, "    pub {}: {},", field.name, field.ty);
        }
        out.push_str("}\n\n");

        let _ = writeln!(out, "impl {} {{", comp.state_struct);
        if !is_used {
            out.push_str("    #[allow(dead_code)]\n");
        }
        out.push_str("    pub fn new() -> Self {\n");
        out.push_str("        Self {\n");
        for field in &comp.state_fields {
            emit_state_init_field(out, &field.name, &field.init);
        }
        out.push_str("        }\n");
        out.push_str("    }\n");
        out.push_str("}\n\n");
    }
}

/// Emits every reusable component function, separated by a blank line.
fn component_views(resolved: &ResolvedProject) -> String {
    let mut out = String::new();
    for comp in &resolved.components {
        out.push('\n');
        emit_component_fn(
            &mut out,
            comp,
            resolved.referenced_components.contains(&comp.id),
        );
    }
    out
}

fn emit_component_fn(out: &mut String, comp: &LoweredComponent, is_used: bool) {
    if !comp.description.trim().is_empty() {
        for line in comp.description.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                out.push_str("///\n");
            } else {
                let _ = writeln!(out, "/// {}", escape_str(trimmed));
            }
        }
    }

    let mut params: Vec<String> = Vec::new();
    if comp.uses_cx {
        params.push("cx: &AppContext".to_string());
    }
    if comp.uses_state {
        params.push("state: &AppState".to_string());
    }
    if !comp.state_fields.is_empty() {
        params.push(format!("comp_state: &{}", comp.state_struct));
    }
    for (_, param_ident, ty, used) in &comp.props {
        let name = if *used {
            param_ident.clone()
        } else {
            format!("_{param_ident}")
        };
        params.push(format!("{name}: {ty}"));
    }
    for (_, param_ident, _, used) in &comp.events {
        let name = if *used {
            param_ident.clone()
        } else {
            format!("_{param_ident}")
        };
        params.push(format!("{name}: impl Fn() + 'static"));
    }
    if let Some(ref slot_param) = comp.slot_param {
        params.push(format!("{slot_param}: Vec<View>"));
    }

    if !is_used {
        out.push_str("#[allow(dead_code)]\n");
    }
    if params.len() > 7 {
        out.push_str("#[allow(clippy::too_many_arguments)]\n");
    }

    let single_line = format!("fn {}({}) -> View {{", comp.fn_name, params.join(", "));
    if single_line.len() <= 100 {
        let _ = writeln!(out, "{single_line}");
    } else {
        let _ = writeln!(out, "fn {}(", comp.fn_name);
        for p in &params {
            let _ = writeln!(out, "    {p},");
        }
        out.push_str(") -> View {\n");
    }

    if comp.needs_theme {
        out.push_str("    let theme = ThemeContext::current_theme();\n");
    }
    for (_, param_ident, needs_rc, used) in &comp.events {
        if *needs_rc && *used {
            let _ = writeln!(
                out,
                "    let {param_ident} = std::rc::Rc::new({param_ident});"
            );
        }
    }
    const BODY_INDENT: usize = 4;
    let _ = writeln!(out, "    {}", comp.view.render(BODY_INDENT));
    out.push_str("}\n");
}

/// Returns components in topological order (dependencies before dependents).
fn topo_sort_components<'a>(
    components: &'a [crate::description::ComponentDef],
) -> Vec<&'a crate::description::ComponentDef> {
    let by_id: std::collections::HashMap<&str, &'a crate::description::ComponentDef> =
        components.iter().map(|c| (c.id.0.as_str(), c)).collect();
    let mut visited: HashSet<String> = HashSet::new();
    let mut visiting: HashSet<String> = HashSet::new();
    let mut order: Vec<&'a crate::description::ComponentDef> = Vec::with_capacity(components.len());

    fn visit<'a>(
        comp: &'a crate::description::ComponentDef,
        by_id: &std::collections::HashMap<&str, &'a crate::description::ComponentDef>,
        visited: &mut HashSet<String>,
        visiting: &mut HashSet<String>,
        order: &mut Vec<&'a crate::description::ComponentDef>,
    ) {
        if visited.contains(&comp.id.0) || !visiting.insert(comp.id.0.clone()) {
            return;
        }
        let mut deps = Vec::new();
        crate::description::collect_component_refs(&comp.root, &mut deps);
        for dep_id in deps {
            if let Some(&dep) = by_id.get(dep_id.0.as_str()) {
                visit(dep, by_id, visited, visiting, order);
            }
        }
        visiting.remove(&comp.id.0);
        visited.insert(comp.id.0.clone());
        order.push(comp);
    }

    for comp in components {
        visit(comp, &by_id, &mut visited, &mut visiting, &mut order);
    }
    order
}

fn collect_visible_component_refs(
    node: &WidgetNode,
    out: &mut HashSet<crate::description::ComponentId>,
) {
    if node.is_hidden_everywhere() {
        return;
    }
    if let crate::description::Widget::ComponentInstance { component_id, .. } = &node.widget {
        out.insert(component_id.clone());
    }
    for child in &node.children {
        collect_visible_component_refs(child, out);
    }
    for variant in node.states.values() {
        collect_visible_component_refs(variant, out);
    }
}

/// Emits `WindowSpec` constructors and typed `open_<screen>_window` helpers
/// for every secondary desktop window screen.
fn window_helper_fns(resolved: &ResolvedProject) -> String {
    if resolved.windows.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for win in &resolved.windows {
        out.push('\n');
        let _ = writeln!(
            out,
            "/// Window specification for the `{}` secondary window.",
            escape_str(&win.screen_name)
        );
        out.push_str("#[allow(dead_code)]\n");
        let _ = writeln!(out, "pub fn {}() -> WindowSpec {{", win.spec_fn);
        let _ = writeln!(out, "    WindowSpec::new(\"{}\")", escape_str(&win.title));
        let _ = writeln!(out, "        .size({}, {})", win.width, win.height);
        if let Some((mw, mh)) = win.min_size {
            let _ = writeln!(out, "        .min_size({mw}, {mh})");
        }
        if let Some((xw, xh)) = win.max_size {
            let _ = writeln!(out, "        .max_size({xw}, {xh})");
        }
        if !win.resizable {
            out.push_str("        .resizable(false)\n");
        }
        if !win.decorations {
            out.push_str("        .decorations(false)\n");
        }
        if win.transparent || win.chrome.requires_transparency() {
            out.push_str("        .transparent(true)\n");
        }
        emit_macos_chrome_call(&mut out, &win.chrome, 8);
        out.push_str("}\n");

        out.push('\n');
        let _ = writeln!(
            out,
            "/// Opens (or focuses) the `{}` secondary window.",
            escape_str(&win.screen_name)
        );
        out.push_str("#[allow(dead_code)]\n");
        let _ = writeln!(
            out,
            "pub fn {}(cx: &AppContext, state: &AppState) {{",
            win.open_fn
        );
        if let Some(ref id_field) = win.id_field {
            let _ = writeln!(
                out,
                "    if let Some(id) = state.ui.{id_field}.get_untracked()"
            );
            out.push_str("        && cx.is_window_open(id)\n");
            out.push_str("    {\n");
            out.push_str("        cx.focus_window(id);\n");
            out.push_str("        return;\n");
            out.push_str("    }\n");
        }
        let _ = writeln!(out, "    let spec = {}();", win.spec_fn);
        out.push_str("    let state_for_window = state.clone();\n");
        let open_stmt_prefix = if win.id_field.is_some() {
            "    let id = "
        } else {
            "    "
        };
        let single_open = format!(
            "{open_stmt_prefix}cx.open_window(spec, move |cx| {}(cx, &state_for_window));",
            win.view_fn
        );
        if single_open.len() <= 100 {
            let _ = writeln!(out, "{single_open}");
        } else {
            let _ = writeln!(out, "{open_stmt_prefix}cx.open_window(spec, move |cx| {{");
            let _ = writeln!(out, "        {}(cx, &state_for_window)", win.view_fn);
            out.push_str("    });\n");
        }
        if let Some(ref id_field) = win.id_field {
            let _ = writeln!(out, "    state.ui.{id_field}.set(Some(id));");
        }
        out.push_str("}\n");
    }
    out
}

/// Emits every `{name}_view` function, separated by a blank line and preceded
/// by one, in the order the screens are declared.
fn screen_views(resolved: &ResolvedProject) -> String {
    let any_route_uses_shell = resolved.screens.iter().any(|s| s.is_route && s.use_shell);
    let mut out = String::new();
    for screen in &resolved.screens {
        out.push('\n');
        emit_screen_view(&mut out, screen, any_route_uses_shell);
    }
    out
}

/// Emits one `{name}_view` (or `pub fn build_{name}` for secondary windows)
/// function: the screen's widget tree, preceded by the bindings its body reaches for.
fn emit_screen_view(out: &mut String, screen: &ResolvedScreen, any_route_uses_shell: bool) {
    let state_param = if screen.body.uses_state {
        "state"
    } else {
        "_state"
    };
    if screen.is_window {
        let cx_param = if screen.body.uses_cx { "cx" } else { "_cx" };
        out.push_str("#[allow(dead_code)]\n");
        let _ = writeln!(
            out,
            "pub fn {}({cx_param}: &AppContext, {state_param}: &AppState) -> View {{",
            screen.view_fn
        );
    } else if screen.is_shell {
        if !any_route_uses_shell {
            out.push_str("#[allow(dead_code)]\n");
        }
        let outlet_param = if screen.body.uses_outlet {
            "outlet"
        } else {
            "_outlet"
        };
        if screen.body.uses_cx {
            let _ = writeln!(
                out,
                "fn {}(cx: &AppContext, {state_param}: &AppState, {outlet_param}: View) -> View {{",
                screen.view_fn
            );
        } else {
            let _ = writeln!(
                out,
                "fn {}({state_param}: &AppState, {outlet_param}: View) -> View {{",
                screen.view_fn
            );
        }
    } else if screen.body.uses_cx {
        let _ = writeln!(
            out,
            "fn {}(cx: &AppContext, {state_param}: &AppState) -> View {{",
            screen.view_fn
        );
    } else {
        let _ = writeln!(
            out,
            "fn {}({state_param}: &AppState) -> View {{",
            screen.view_fn
        );
    }
    if screen.body.needs_theme {
        out.push_str("    let theme = ThemeContext::current_theme();\n");
    }
    // One step inside the function.
    const BODY_INDENT: usize = 4;
    let _ = writeln!(out, "    {}", screen.body.view.render(BODY_INDENT));
    out.push_str("}\n");
}

/// Emits screen-level `validate_<screen>()` functions plus per-field rule and
/// change/blur helpers when any screen contains validated inputs (§1.21).
fn validation_fns(resolved: &ResolvedProject) -> String {
    if resolved.validated_fields.is_empty() {
        return String::new();
    }
    let mut out = String::new();

    // Screen-level validators for every screen that has validated inputs.
    for (screen_idx, screen) in resolved.screens.iter().enumerate() {
        let fields: Vec<&ValidatedField> = resolved
            .validated_fields
            .iter()
            .filter(|f| f.screen_idx == screen_idx)
            .collect();
        if fields.is_empty() {
            continue;
        }
        let stem = screen
            .view_fn
            .strip_suffix("_view")
            .unwrap_or(&screen.view_fn);
        let _ = writeln!(
            out,
            "\n/// Validates every input on the `{}` screen and returns `true` when all pass.",
            escape_str(&screen.name)
        );
        out.push_str("#[allow(dead_code)]\n");
        let _ = writeln!(out, "pub fn validate_{stem}(state: &AppState) -> bool {{");
        let state_field = &fields[0].state_field;
        let _ = writeln!(out, "    let validation = &state.ui.{state_field};");
        out.push_str("    let mut valid = true;\n");
        for f in fields {
            let val_expr = emit_read_value_stmt(&mut out, f, &format!("{}_val", f.field_key));
            let arg0 = format!("\"{}\"", escape_str(&f.field_key));
            let arg2 = format!("&{}_rules()", f.field_key);
            let flat_args = format!("{arg0}, {val_expr}, {arg2}");
            let flat_line = format!("    valid &= validation.validate_field({flat_args});");
            if flat_args.len() <= 60 && flat_line.len() <= 100 {
                let _ = writeln!(out, "{flat_line}");
            } else {
                out.push_str("    valid &= validation.validate_field(\n");
                let _ = writeln!(out, "        {arg0},");
                let _ = writeln!(out, "        {val_expr},");
                let _ = writeln!(out, "        {arg2},");
                out.push_str("    );\n");
            }
        }
        out.push_str("    valid\n");
        out.push_str("}\n");
    }

    // Per-field rules + change/blur helpers.
    for f in &resolved.validated_fields {
        let _ = writeln!(out, "\nfn {}_rules() -> Vec<FieldRule> {{", f.field_key);
        let _ = writeln!(out, "    {}", Expr::Vector(f.rules.clone()).render(4));
        out.push_str("}\n");

        if f.trigger != crate::description::ValidationTrigger::OnSubmit {
            let (param_ty, val_arg) = match f.kind {
                ValidatedInputKind::Number { .. } => ("f32", "&value.to_string()"),
                ValidatedInputKind::Date { .. } => (
                    "Option<CivilDate>",
                    "&value.map(CivilDate::format_iso).unwrap_or_default()",
                ),
                ValidatedInputKind::Text { .. }
                | ValidatedInputKind::Select { .. }
                | ValidatedInputKind::Combobox { .. } => ("&str", "value"),
                ValidatedInputKind::MultiCombobox { .. } => ("&[String]", "&value.join(\", \")"),
            };
            let _ = writeln!(
                out,
                "\nfn validate_{}_change(state: &AppState, value: {param_ty}) {{",
                f.field_key
            );
            let call = Expr::call(
                format!("state.ui.{}.on_change", f.state_field),
                vec![
                    Expr::atom(format!("\"{}\"", escape_str(&f.field_key))),
                    Expr::atom(f.trigger.rust_expr()),
                    Expr::atom(val_arg),
                    Expr::atom(format!("&{}_rules()", f.field_key)),
                ],
            );
            let _ = writeln!(out, "    {};", call.render(4));
            if let Some(ref ev) = f.on_change_event {
                for binding in &ev.bindings {
                    if binding != "let state = state.clone();" {
                        let _ = writeln!(out, "    {binding}");
                    }
                }
                for stmt in &ev.pre_stmts {
                    let _ = writeln!(out, "    {stmt}");
                }
                let ev_call = ev.call.replace("(&state)", "(state)");
                if ev_call.ends_with(';') {
                    let _ = writeln!(out, "    {ev_call}");
                } else {
                    let _ = writeln!(out, "    {ev_call};");
                }
            }
            out.push_str("}\n");
        }

        if f.trigger == crate::description::ValidationTrigger::OnBlur {
            let _ = writeln!(
                out,
                "\nfn validate_{}_blur(state: &AppState) {{",
                f.field_key
            );
            let val_expr = emit_read_value_stmt(&mut out, f, "value");
            let call = Expr::call(
                format!("state.ui.{}.on_blur", f.state_field),
                vec![
                    Expr::atom(format!("\"{}\"", escape_str(&f.field_key))),
                    Expr::atom(f.trigger.rust_expr()),
                    Expr::atom(val_expr),
                    Expr::atom(format!("&{}_rules()", f.field_key)),
                ],
            );
            let _ = writeln!(out, "    {};", call.render(4));
            out.push_str("}\n");
        }
    }

    out
}

/// Emits a `let <var> = …;` binding that reads a validated input's current
/// value as a string, returning the `&str` expression to pass to validation.
fn emit_read_value_stmt(out: &mut String, f: &ValidatedField, var: &str) -> String {
    match &f.kind {
        ValidatedInputKind::Text { field_path } => {
            let _ = writeln!(out, "    let {var} = {field_path}.get_untracked();");
            format!("&{var}")
        }
        ValidatedInputKind::Number { field_path } => {
            let _ = writeln!(
                out,
                "    let {var} = {field_path}.get_untracked().to_string();"
            );
            format!("&{var}")
        }
        ValidatedInputKind::Date { field_path } => {
            let _ = writeln!(out, "    let {var}_date = {field_path}.get_untracked();");
            let rhs = format!("{var}_date.map(CivilDate::format_iso).unwrap_or_default()");
            let single = format!("    let {var} = {rhs};");
            if rhs.len() <= 60 && single.len() <= 100 {
                let _ = writeln!(out, "{single}");
            } else {
                let _ = writeln!(out, "    let {var} = {var}_date");
                let _ = writeln!(out, "        .map(CivilDate::format_iso)");
                let _ = writeln!(out, "        .unwrap_or_default();");
            }
            format!("&{var}")
        }
        ValidatedInputKind::Select {
            field_path,
            options,
        } => {
            let opts: Vec<Expr> = options
                .iter()
                .map(|o| Expr::atom(format!("\"{}\"", escape_str(o))))
                .collect();
            let _ = writeln!(out, "    let {var}_opts = {};", Expr::Slice(opts).render(4));
            let _ = writeln!(out, "    let {var}_idx = {field_path}.get_untracked();");
            let _ = writeln!(out, "    let {var} = {var}_idx");
            let _ = writeln!(out, "        .and_then(|i| {var}_opts.get(i).copied())");
            let _ = writeln!(out, "        .unwrap_or(\"\");");
            var.to_string()
        }
        ValidatedInputKind::Combobox { field_path } => {
            let _ = writeln!(out, "    let {var} = {field_path}.value_untracked();");
            format!("&{var}")
        }
        ValidatedInputKind::MultiCombobox { field_path } => {
            let _ = writeln!(
                out,
                "    let {var} = {field_path}.values_untracked().join(\", \");"
            );
            format!("&{var}")
        }
    }
}

// =============================================================================
// app.rs
// =============================================================================

/// Emits the `app.rs` scaffold (written only on the first export): `AppState`,
/// its `new` constructor seeding the start screen, and one stub handler function
/// per named event.
///
/// `has_ui_state` adds the `ui` field that holds the generated `UiState`. It is
/// the one seam between the two files: a design that grows another control
/// grows `UiState` in `ui.rs` and leaves this scaffold alone.
fn app_rs(idents: &IdentMap, has_ui_state: bool) -> String {
    let start_variant = idents.start().map(|s| s.variant.as_str()).unwrap_or("");
    let repeaters = idents.repeater_scaffolds();
    let needs_prelude = repeaters.iter().any(|r| {
        r.fields.iter().any(|f| {
            f.ty == "TextFieldState"
                || f.ty == "NumberInputState"
                || f.ty == "DatePickerState"
                || f.ty == "CalendarState"
                || f.ty == "ComboboxState"
                || f.ty == "MultiComboboxState"
                || f.ty == "Color"
        })
    });
    let needs_signal = !repeaters.is_empty();

    let mut out = String::new();
    out.push_str("//! Application state and event handlers - scaffolded once, yours to edit.\n");
    out.push_str("//!\n");
    out.push_str("//! Lumina Builder generates this file on the first export and never\n");
    out.push_str("//! overwrites it. Add fields to `AppState`, seed them in `AppState::new`,\n");
    out.push_str("//! and fill in the event handlers below. On re-export the builder only\n");
    out.push_str("//! reports changes here (new or removed events, a moved start screen); it\n");
    out.push_str("//! never edits your code.\n\n");
    if needs_prelude {
        out.push_str("use lumina_ui::prelude::*;\n");
        out.push_str("use lumina_ui::{NavPath, SetupContext};\n\n");
    } else if needs_signal {
        out.push_str("use lumina::Signal;\n");
        out.push_str("use lumina_ui::{NavPath, SetupContext};\n\n");
    } else {
        out.push_str("use lumina_ui::{NavPath, SetupContext};\n\n");
    }
    if has_ui_state {
        out.push_str("use crate::ui::{Screen, UiState};\n\n");
    } else {
        out.push_str("use crate::ui::Screen;\n\n");
    }

    for rep in repeaters {
        let _ = writeln!(out, "/// One item in `AppState::{}`.", rep.field_name);
        // Derive `PartialEq` whenever all fields are plain values so handlers can
        // call `state.<collection>.update(...)` and `.set(...)` directly.
        let derives_partial_eq = !rep.fields.iter().any(|f| {
            f.ty.starts_with("Signal<")
                || f.ty == "TextFieldState"
                || f.ty == "NumberInputState"
                || f.ty == "DatePickerState"
                || f.ty == "CalendarState"
                || f.ty == "ComboboxState"
                || f.ty == "MultiComboboxState"
        });
        if derives_partial_eq {
            out.push_str("#[derive(Clone, PartialEq)]\n");
        } else {
            out.push_str("#[derive(Clone)]\n");
        }
        if rep.fields.is_empty() {
            let _ = writeln!(out, "pub struct {} {{}}\n", rep.struct_name);
        } else {
            let _ = writeln!(out, "pub struct {} {{", rep.struct_name);
            for f in &rep.fields {
                let _ = writeln!(out, "    pub {}: {},", f.name, f.ty);
            }
            out.push_str("}\n\n");
        }
    }

    out.push_str("/// The application state. Every field is a cheap, cloneable handle (a\n");
    out.push_str("/// `Signal`, `NavPath`, or `Rc`-backed type), so `AppState` is `Clone` and\n");
    out.push_str("/// the build closure holds a clone that observes the same reactive cells.\n");
    out.push_str("/// Handlers mutate these handles and the view rebuilds reactively.\n");
    out.push_str("#[derive(Clone)]\n");
    out.push_str("pub struct AppState {\n");
    out.push_str("    /// The navigation history. The visible screen is its top entry.\n");
    out.push_str("    pub nav: NavPath<Screen>,\n");
    if has_ui_state {
        out.push_str("    /// The designed controls' values, generated from the design. Read\n");
        out.push_str("    /// them here; the builder regenerates the struct, never this field.\n");
        out.push_str("    pub ui: UiState,\n");
    }
    for rep in repeaters {
        let _ = writeln!(
            out,
            "    /// Reactive collection backing the `{}` repeater.",
            rep.field_name
        );
        let _ = writeln!(
            out,
            "    pub {}: Signal<Vec<{}>>,",
            rep.field_name, rep.struct_name
        );
    }
    out.push_str("    // Your fields go below (use `Signal<T>` for reactive state); re-export\n");
    out.push_str("    // never touches them.\n");
    out.push_str("}\n\n");

    out.push_str("impl AppState {\n");
    out.push_str("    /// Creates the initial state, seeded to the start screen.\n");
    out.push_str("    pub fn new() -> Self {\n");
    out.push_str("        Self {\n");
    let _ = writeln!(
        out,
        "            nav: NavPath::new(Screen::{start_variant}),"
    );
    if has_ui_state {
        out.push_str("            ui: UiState::new(),\n");
    }
    for rep in repeaters {
        let _ = writeln!(
            out,
            "            {}: Signal::new(Vec::new()),",
            rep.field_name
        );
    }
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
    out.push_str(setup_hook_stub());

    let handlers = idents.handlers();
    if !handlers.is_empty() {
        out.push('\n');
        out.push_str("// Event handlers: one per named event, called from the generated view.\n");
        out.push_str(
            "// Mutate `state` (its signals or `state.nav`) and the view rebuilds; drop\n",
        );
        out.push_str("// the underscore from `_state` when you reach for it.\n");
        for handler in handlers {
            out.push('\n');
            out.push_str(&format_handler_stub(handler));
        }
    }

    out
}

/// Formats the `src/app.rs` startup setup hook stub (`app::on_setup`).
pub(super) fn setup_hook_stub() -> &'static str {
    concat!(
        "/// Runs once when the window and GPU device are ready, before the first frame.\n",
        "///\n",
        "/// Use `ctx` to register foreign textures, attach `on_pre_render` callbacks,\n",
        "/// load custom fonts, or initialize GPU resources on `state`.\n",
        "pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}\n",
    )
}

/// Formats one `src/app.rs` event handler stub function (doc comment + empty body).
fn format_handler_stub(handler: &HandlerIdent) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "/// Handles the `{}` event.", handler.name);
    let params_str = if handler.params.is_empty() {
        "_state: &AppState".to_string()
    } else {
        format!(
            "_state: &AppState, {}",
            handler
                .params
                .iter()
                .map(|p| format!("_{}: {}", p.param_name, p.ty))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let _ = writeln!(out, "pub fn {}({params_str}) {{", handler.fn_name);
    let _ = writeln!(out, "    // TODO: handle {}", handler.name);
    out.push_str("}\n");
    out
}

// =============================================================================
// slots.rs
// =============================================================================

/// Emits `slots.rs` — the user-owned file implementing unmanifested custom
/// widget slots (§1.12). Scaffolded once and never overwritten on re-export.
fn slots_rs(idents: &IdentMap) -> String {
    let mut out = String::new();
    out.push_str("//! Custom widget slots - scaffolded once, yours to edit.\n");
    out.push_str("//!\n");
    out.push_str("//! Lumina Builder generates this file on the first export containing custom\n");
    out.push_str(
        "//! widget slots and never overwrites it. Implement each slot function below to\n",
    );
    out.push_str("//! return your custom `View`.\n\n");
    out.push_str("use lumina_ui::prelude::*;\n\n");
    out.push_str("use crate::app::AppState;\n");

    for slot in idents.slots() {
        out.push('\n');
        let _ = writeln!(
            out,
            "/// Renders the `{}` slot.",
            escape_str(&slot.type_name)
        );
        let _ = writeln!(out, "pub fn {}(_state: &AppState) -> View {{", slot.fn_name);
        let body = Expr::call0("panel").method(
            "build",
            vec![Expr::Vector(vec![
                Expr::call(
                    "label",
                    vec![Expr::atom(format!("\"{}\"", escape_str(&slot.type_name)))],
                )
                .method0("build"),
            ])],
        );
        let _ = writeln!(out, "    {}", body.render(4));
        out.push_str("}\n");
    }

    out
}

// =============================================================================
// main.rs
// =============================================================================

/// Emits `main.rs`: the module declarations and the `app(..).build(..).run()`
/// glue, with Escape wired explicitly to navigation back (design §6).
fn sanitize_locale_filename(tag: &str) -> String {
    let cleaned: String = tag
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "en-US".to_string()
    } else {
        cleaned
    }
}

fn build_locale_files(project: &Project, uses_fluent: bool) -> Vec<(String, String)> {
    if !uses_fluent {
        return Vec::new();
    }
    if project.i18n.locales.is_empty() {
        let app_name = project.metadata.name.trim();
        let title = if app_name.is_empty() {
            "My App"
        } else {
            app_name
        };
        return vec![(
            "locales/en-US.ftl".to_string(),
            format!("app-title = {title}\nwelcome = Welcome to {title}\n"),
        )];
    }
    project
        .i18n
        .locales
        .iter()
        .map(|(tag, content)| {
            let safe = sanitize_locale_filename(tag);
            (format!("locales/{safe}.ftl"), content.clone())
        })
        .collect()
}

fn main_rs(
    project: &Project,
    shortcuts: &[ResolvedShortcut],
    windows: &[ResolvedWindow],
    view_uses_cx: bool,
    has_slots: bool,
    locale_files: &[(String, String)],
) -> String {
    let title = escape_str(&project.metadata.name);
    let (width, height) = window_size(project);
    let theme_ctor = theme_constructor(&project.app_theme);

    let is_adaptive_custom = project.is_adaptive()
        && project.app_theme == AppTheme::Custom
        && project
            .custom_theme
            .as_ref()
            .is_some_and(|ct| ct.dark_source.is_some());
    let is_adaptive_builtin = project.is_adaptive() && project.app_theme != AppTheme::Custom;
    let is_locked_single = !(is_adaptive_custom || is_adaptive_builtin);

    let mut out = String::new();
    out.push_str("//! Generated entry point - do not edit.\n");
    out.push_str("//!\n");
    out.push_str("//! Regenerated on every export. The window title, size, and theme come\n");
    out.push_str("//! from the project; Escape is wired to navigation back.\n\n");
    out.push_str("#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\n");
    out.push_str("mod app;\n");
    if has_slots {
        out.push_str("mod slots;\n");
    }
    out.push_str("mod ui;\n\n");
    if is_locked_single {
        out.push_str("use lumina::{ColorScheme, PreferenceOverrides};\n");
    }
    out.push_str("use lumina_ui::prelude::*;\n\n");
    out.push_str("use crate::app::AppState;\n");
    out.push_str("use crate::ui::view;\n\n");

    out.push_str("fn main() -> Result<(), Box<dyn std::error::Error>> {\n");
    // The design's tiers and spacing steps are names; they only resolve to the
    // sizes the canvas showed once the designed theme is the ambient one.
    let ctx_new_expr = if project.app_theme == AppTheme::Custom
        && let Some(ref ct) = project.custom_theme
    {
        let loader = match ct.format {
            ThemeFileFormat::Toml => "from_toml",
            ThemeFileFormat::Json => "from_json",
        };
        let filename = ct.format.include_filename();
        if is_adaptive_custom {
            let dark_filename = ct.format.dark_include_filename();
            let _ = writeln!(
                out,
                "    let light =\n        CustomTheme::{loader}(include_str!(\"{filename}\")).expect(\"valid bundled light theme\");"
            );
            let _ = writeln!(
                out,
                "    let dark =\n        CustomTheme::{loader}(include_str!(\"{dark_filename}\")).expect(\"valid bundled dark theme\");"
            );
            "ThemeContext::new(light, dark)"
        } else {
            let _ = writeln!(
                out,
                "    let theme = CustomTheme::{loader}(include_str!(\"{filename}\")).expect(\"valid bundled theme\");"
            );
            "ThemeContext::new(theme.clone(), theme)"
        }
    } else if is_adaptive_builtin {
        let dark_ctor = theme_constructor(&project.effective_dark_app_theme());
        let _ = writeln!(out, "    let light = {theme_ctor};");
        let _ = writeln!(out, "    let dark = {dark_ctor};");
        "ThemeContext::new(light, dark)"
    } else {
        let _ = writeln!(out, "    let theme = {theme_ctor};");
        "ThemeContext::new(theme.clone(), theme)"
    };

    let hc_call: Option<&'static str> = match project.high_contrast_mode {
        HighContrastMode::Off => None,
        HighContrastMode::BuiltIn => {
            if project.is_primary_builtin_high_contrast() {
                None
            } else if is_locked_single {
                let hc_ctor = match project.active_color_scheme() {
                    lumina::ColorScheme::Dark => "HighContrastTheme::dark()",
                    lumina::ColorScheme::Light => "HighContrastTheme::new()",
                };
                let _ = writeln!(out, "    let hc = {hc_ctor};");
                Some(".with_high_contrast(hc.clone(), hc)")
            } else {
                Some(".with_high_contrast(HighContrastTheme::new(), HighContrastTheme::dark())")
            }
        }
        HighContrastMode::Custom => {
            if let Some(ref hc) = project.high_contrast_theme {
                let hc_loader = match hc.format {
                    ThemeFileFormat::Toml => "from_toml",
                    ThemeFileFormat::Json => "from_json",
                };
                let hc_filename = hc.format.hc_include_filename();
                if !is_locked_single && hc.dark_source.is_some() {
                    let hc_dark_filename = hc.format.hc_dark_include_filename();
                    let _ = writeln!(
                        out,
                        "    let hc_light = CustomTheme::{hc_loader}(include_str!(\"{hc_filename}\"))\n        .expect(\"valid bundled high-contrast light theme\");"
                    );
                    let _ = writeln!(
                        out,
                        "    let hc_dark = CustomTheme::{hc_loader}(include_str!(\"{hc_dark_filename}\"))\n        .expect(\"valid bundled high-contrast dark theme\");"
                    );
                    Some(".with_high_contrast(hc_light, hc_dark)")
                } else {
                    let _ = writeln!(
                        out,
                        "    let hc = CustomTheme::{hc_loader}(include_str!(\"{hc_filename}\"))\n        .expect(\"valid bundled high-contrast theme\");"
                    );
                    Some(".with_high_contrast(hc.clone(), hc)")
                }
            } else if project.is_primary_builtin_high_contrast() {
                None
            } else if is_locked_single {
                let hc_ctor = match project.active_color_scheme() {
                    lumina::ColorScheme::Dark => "HighContrastTheme::dark()",
                    lumina::ColorScheme::Light => "HighContrastTheme::new()",
                };
                let _ = writeln!(out, "    let hc = {hc_ctor};");
                Some(".with_high_contrast(hc.clone(), hc)")
            } else {
                Some(".with_high_contrast(HighContrastTheme::new(), HighContrastTheme::dark())")
            }
        }
    };
    emit_theme_context_setup(&mut out, ctx_new_expr, hc_call, project);
    if is_locked_single {
        let scheme = match project.active_color_scheme() {
            lumina::ColorScheme::Dark => "ColorScheme::Dark",
            lumina::ColorScheme::Light => "ColorScheme::Light",
        };
        let _ = writeln!(
            out,
            "    set_preference_overrides(PreferenceOverrides::new().with_color_scheme({scheme}));"
        );
    }
    out.push_str("    let state = AppState::new();\n");
    let _ = writeln!(out, "    lumina_ui::app(\"{title}\")");
    let _ = writeln!(out, "        .size({width}, {height})");
    if let Some([mw, mh]) = project.min_window_size {
        let min_w = mw.max(200.0).round() as u32;
        let min_h = mh.max(200.0).round() as u32;
        let _ = writeln!(out, "        .min_size({min_w}, {min_h})");
    }
    if !project.breakpoints.is_default() {
        let compact = fmt_bp_f32(project.breakpoints.compact);
        let expanded = fmt_bp_f32(project.breakpoints.expanded);
        let _ = writeln!(out, "        .breakpoints({compact}, {expanded})");
    }
    if let Some(dir) = project.direction {
        let _ = writeln!(out, "        .direction({})", dir.rust_expr());
    }
    if let Some(raw_locale) = project
        .i18n
        .default_locale
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if raw_locale.eq_ignore_ascii_case("system") {
            out.push_str("        .system_locale()\n");
        } else {
            let escaped = escape_str(raw_locale);
            let _ = writeln!(out, "        .locale(\"{escaped}\")");
        }
    }
    if !locale_files.is_empty() {
        out.push_str("        .catalog(build_catalog())\n");
    }
    if project.is_primary_window_transparent() {
        out.push_str("        .transparent(true)\n");
    }
    emit_macos_chrome_call(&mut out, &project.window_chrome, 8);
    if !project.close_policy.is_default() {
        let _ = writeln!(
            out,
            "        .close_policy({})",
            project.close_policy.rust_expr()
        );
    }
    for win in windows.iter().filter(|w| w.open_on_launch) {
        if let Some(ref id_field) = win.id_field {
            out.push_str("        .with_window(\n");
            let _ = writeln!(out, "            crate::ui::{}().on_setup({{", win.spec_fn);
            let _ = writeln!(
                out,
                "                let id_sig = state.ui.{id_field}.clone();"
            );
            out.push_str("                move |setup| id_sig.set(Some(setup.window_id()))\n");
            out.push_str("            }),\n");
            out.push_str("            {\n");
            out.push_str("                let state = state.clone();\n");
            let _ = writeln!(
                out,
                "                move |cx| crate::ui::{}(cx, &state)",
                win.view_fn
            );
            out.push_str("            },\n");
            out.push_str("        )\n");
        } else {
            let _ = writeln!(out, "        .with_window(crate::ui::{}(), {{", win.spec_fn);
            out.push_str("            let state = state.clone();\n");
            let _ = writeln!(
                out,
                "            move |cx| crate::ui::{}(cx, &state)",
                win.view_fn
            );
            out.push_str("        })\n");
        }
    }
    out.push_str("        .global_shortcut(Shortcut::key_only(Key::Escape), \"Back\", {\n");
    out.push_str("            let nav = state.nav.clone();\n");
    out.push_str("            move || {\n");
    out.push_str("                if nav.can_pop() {\n");
    out.push_str("                    nav.system_back();\n");
    out.push_str("                }\n");
    out.push_str("            }\n");
    out.push_str("        })\n");
    for sc in shortcuts {
        let label_lit = format!("\"{}\"", escape_str(&sc.label));
        let block = Expr::Block {
            stmts: vec!["let state = state.clone();".to_string()],
            tail: Box::new(Expr::Closure {
                params: "move ||".to_string(),
                body: Box::new(Expr::atom(sc.target_call.clone())),
            }),
        };
        let head = format!("        .shortcut({}, {label_lit}, ", sc.shortcut_expr);
        // Matches rustfmt's `fn_call_width` (60) for the argument prefix before the
        // trailing block, and `max_width` (100) for the opening line.
        let args_prefix_len = sc.shortcut_expr.len() + 2 + label_lit.len() + 3;
        if args_prefix_len <= 60 && head.len() < 100 {
            let _ = writeln!(out, "{head}{})", block.render(8));
        } else {
            out.push_str("        .shortcut(\n");
            let _ = writeln!(out, "            {},", sc.shortcut_expr);
            let _ = writeln!(out, "            {label_lit},");
            let _ = writeln!(out, "            {},", block.render(12));
            out.push_str("        )\n");
        }
    }
    out.push_str("        .on_setup({\n");
    out.push_str("            let state = state.clone();\n");
    out.push_str("            move |ctx| crate::app::on_setup(&state, ctx)\n");
    out.push_str("        })\n");
    out.push_str("        .build({\n");
    out.push_str("            let state = state.clone();\n");
    if view_uses_cx {
        out.push_str("            move |cx| view(cx, &state)\n");
    } else {
        out.push_str("            move |_cx| view(&state)\n");
    }
    out.push_str("        })\n");
    out.push_str("        .run()?;\n");
    out.push_str("    Ok(())\n");
    out.push_str("}\n");

    if !locale_files.is_empty() {
        out.push_str(
            "\nfn build_catalog() -> std::sync::Arc<dyn lumina_ui::i18n::MessageCatalog> {\n",
        );
        out.push_str("    let mut catalog = lumina_ui::i18n::FluentCatalog::new();\n");
        if project.i18n.locales.is_empty() {
            out.push_str(
                "    let _ = catalog.add_ftl(\"en-US\", include_str!(\"../locales/en-US.ftl\"));\n",
            );
        } else {
            for tag in project.i18n.locales.keys() {
                let safe = sanitize_locale_filename(tag);
                let escaped_tag = escape_str(tag);
                let line = format!(
                    "    let _ = catalog.add_ftl(\"{escaped_tag}\", include_str!(\"../locales/{safe}.ftl\"));"
                );
                if line.len() <= 100 {
                    out.push_str(&line);
                    out.push('\n');
                } else {
                    out.push_str("    let _ = catalog.add_ftl(\n");
                    let _ = writeln!(out, "        \"{escaped_tag}\",");
                    let _ = writeln!(out, "        include_str!(\"../locales/{safe}.ftl\"),");
                    out.push_str("    );\n");
                }
            }
        }
        out.push_str("    std::sync::Arc::new(catalog)\n");
        out.push_str("}\n");
    }

    out
}

/// The lumina-ui theme constructor expression for the project's designed theme
/// — the same mapping the canvas renders through (`canvas::resolve_app_theme`),
/// so the exported app resolves every named step and tier the way the canvas did.
///
/// Themes re-exported by `lumina_ui::prelude` emit unqualified names; the rest
/// qualify through `lumina_ui::theme::` so generated `main.rs` needs no extra imports.
fn theme_constructor(app_theme: &AppTheme) -> &'static str {
    match app_theme {
        AppTheme::Frosted => "FrostedTheme::new()",
        AppTheme::Obsidian => "ObsidianTheme::new()",
        AppTheme::GlassLight => "GlassTheme::light()",
        AppTheme::GlassDark => "GlassTheme::dark()",
        AppTheme::Default => "lumina_ui::theme::DefaultTheme::new()",
        AppTheme::Ember => "lumina_ui::theme::EmberTheme::new()",
        AppTheme::Solstice => "lumina_ui::theme::SolsticeTheme::new()",
        AppTheme::Aqua => "lumina_ui::theme::AquaTheme::new()",
        AppTheme::AquaGraphite => "lumina_ui::theme::AquaTheme::graphite()",
        AppTheme::Vista => "lumina_ui::theme::VistaTheme::new()",
        AppTheme::VistaGraphite => "lumina_ui::theme::VistaTheme::graphite()",
        AppTheme::Win11Light => "lumina_ui::theme::Win11Theme::new()",
        AppTheme::Win11Dark => "lumina_ui::theme::Win11Theme::dark()",
        AppTheme::BreezeLight => "lumina_ui::theme::BreezeTheme::new()",
        AppTheme::BreezeDark => "lumina_ui::theme::BreezeTheme::dark()",
        AppTheme::AdwaitaLight => "lumina_ui::theme::AdwaitaTheme::new()",
        AppTheme::AdwaitaDark => "lumina_ui::theme::AdwaitaTheme::dark()",
        AppTheme::HighContrast => "HighContrastTheme::new()",
        AppTheme::HighContrastDark => "HighContrastTheme::dark()",
        AppTheme::Custom => "FrostedTheme::new()",
    }
}

/// The window size for the generated app: the start screen's dimensions, which
/// is what launches. Clamped to a sane floor so a zero-sized design still opens
/// a usable window. (Artboard-driven min-size arrives with §1.10.)
fn window_size(project: &Project) -> (u32, u32) {
    const FLOOR: f32 = 200.0;
    let dim = |v: f32| v.max(FLOOR).round() as u32;
    match project.start_screen() {
        Some(s) => (dim(s.width), dim(s.height)),
        None => (dim(0.0), dim(0.0)),
    }
}

/// Formats a breakpoint threshold as a Rust `f32` literal (e.g. `600.0`, `1024.0`).
fn fmt_bp_f32(v: f32) -> String {
    let s = format!("{v}");
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// Emits `ThemeContext::set_current(...)` with optional `.with_high_contrast`,
/// `.follow_system_accent(true)`, and `.follow_system_text_scale(false)`
/// chains, formatted to match `rustfmt` defaults (100-column max width).
fn emit_theme_context_setup(
    out: &mut String,
    ctx_new_expr: &str,
    hc_call: Option<&'static str>,
    project: &Project,
) {
    let mut calls: Vec<&'static str> = Vec::with_capacity(3);
    if let Some(hc) = hc_call {
        calls.push(hc);
    }
    if project.follow_system_accent {
        calls.push(".follow_system_accent(true)");
    }
    if !project.follow_system_text_scale {
        calls.push(".follow_system_text_scale(false)");
    }

    match calls.as_slice() {
        [] => {
            let _ = writeln!(out, "    ThemeContext::set_current({ctx_new_expr});");
        }
        [only] => {
            let single = format!("    let ctx = {ctx_new_expr}{only};");
            if single.len() <= 100 {
                let _ = writeln!(out, "{single}");
            } else {
                let _ = writeln!(out, "    let ctx = {ctx_new_expr}");
                let _ = writeln!(out, "        {only};");
            }
            out.push_str("    ThemeContext::set_current(ctx);\n");
        }
        many => {
            let _ = writeln!(out, "    let ctx = {ctx_new_expr}");
            for (idx, call) in many.iter().enumerate() {
                let semi = if idx + 1 == many.len() { ";" } else { "" };
                let _ = writeln!(out, "        {call}{semi}");
            }
            out.push_str("    ThemeContext::set_current(ctx);\n");
        }
    }
}

/// Emits `.macos_chrome(MacosWindowChrome::build(|c| { ... }))` when `chrome`
/// has any active window-chrome override, emitting nothing when default.
fn emit_macos_chrome_call(out: &mut String, chrome: &WindowChrome, indent: usize) {
    if chrome.to_macos_chrome().is_none() {
        return;
    }
    let pad = " ".repeat(indent);
    let inner = " ".repeat(indent + 4);
    let _ = writeln!(out, "{pad}.macos_chrome(MacosWindowChrome::build(|c| {{");
    if chrome.unified_titlebar {
        if let Some([x, y]) = chrome.traffic_light_inset {
            let xs = fmt_bp_f32(x);
            let ys = fmt_bp_f32(y);
            let single = format!(
                "{inner}c.titlebar = Some(MacosTitlebarStyle::unified().with_traffic_light_inset({xs}, {ys}));"
            );
            let wrapped_rhs = format!(
                "{inner}    Some(MacosTitlebarStyle::unified().with_traffic_light_inset({xs}, {ys}));"
            );
            if single.len() <= 100 {
                let _ = writeln!(out, "{single}");
            } else if wrapped_rhs.len() <= 100 {
                let _ = writeln!(out, "{inner}c.titlebar =");
                let _ = writeln!(out, "{wrapped_rhs}");
            } else {
                let _ = writeln!(out, "{inner}c.titlebar = Some(");
                let _ = writeln!(
                    out,
                    "{inner}    MacosTitlebarStyle::unified().with_traffic_light_inset({xs}, {ys}),"
                );
                let _ = writeln!(out, "{inner});");
            }
        } else {
            let _ = writeln!(
                out,
                "{inner}c.titlebar = Some(MacosTitlebarStyle::unified());"
            );
        }
    }
    if let Some(mat_expr) = chrome.backdrop.macos_material_rust_expr() {
        let single = format!("{inner}c.vibrancy = Some(MacosVibrancy::new({mat_expr}));");
        let call_len = "MacosVibrancy::new()".len() + mat_expr.len();
        if single.len() <= 100 && call_len <= 60 {
            let _ = writeln!(out, "{single}");
        } else {
            let _ = writeln!(out, "{inner}c.vibrancy = Some(MacosVibrancy::new(");
            let _ = writeln!(out, "{inner}    {mat_expr},");
            let _ = writeln!(out, "{inner}));");
        }
    }
    if chrome.floating_utility {
        let _ = writeln!(
            out,
            "{inner}c.utility = Some(MacosUtilityWindow::floating());"
        );
    }
    let _ = writeln!(out, "{pad}}}))");
}

// =============================================================================
// Cargo.toml, index.html, .gitignore
// =============================================================================

/// Escapes a string for a TOML basic string (`"..."`). Preserves valid UTF-8
/// directly and escapes quotes, backslashes, and control characters using TOML
/// `\uXXXX` escapes.
fn escape_toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Returns `version` trimmed if it is a valid Cargo SemVer string
/// (`MAJOR.MINOR.PATCH` with optional `-pre` / `+build`), otherwise `"0.1.0"`.
fn sanitize_semver(raw: &str) -> &str {
    let s = raw.trim();
    let (core, rest) = match s.find(['-', '+']) {
        Some(idx) => (&s[..idx], &s[idx..]),
        None => (s, ""),
    };
    let mut parts = core.split('.');
    let valid_num = |p: Option<&str>| -> bool {
        let Some(p) = p else { return false };
        !p.is_empty()
            && p.bytes().all(|b| b.is_ascii_digit())
            && (p.len() == 1 || !p.starts_with('0'))
    };
    let core_ok = valid_num(parts.next())
        && valid_num(parts.next())
        && valid_num(parts.next())
        && parts.next().is_none();
    if !core_ok {
        return "0.1.0";
    }
    // Validate optional `-prerelease` and `+build` segments so Cargo's manifest
    // parser cannot reject the version.
    if !rest.is_empty() {
        let valid_ident = |seg: &str| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        let (pre, build) = if let Some(after_dash) = rest.strip_prefix('-') {
            match after_dash.split_once('+') {
                Some((p, b)) => (Some(p), Some(b)),
                None => (Some(after_dash), None),
            }
        } else if let Some(after_plus) = rest.strip_prefix('+') {
            (None, Some(after_plus))
        } else {
            return "0.1.0";
        };
        if let Some(p) = pre
            && !p.split('.').all(valid_ident)
        {
            return "0.1.0";
        }
        if let Some(b) = build
            && !b.split('.').all(valid_ident)
        {
            return "0.1.0";
        }
    }
    s
}

/// Computes the minimal sorted `lumina-ui` feature set required by the
/// exported crate. Engine features (`a11y`, `clipboard`, `default-fonts`,
/// `svg`, `raster-images`, `raster-images-extra`, `serde`) flow through
/// `lumina-ui` via Cargo feature unification so `lumina` only needs
/// `default-features = false`.
fn required_ui_features(
    project: &Project,
    resolved: &ResolvedProject,
    ui_rs_src: &str,
    assets: &[(String, Vec<u8>)],
    has_custom_theme: bool,
    uses_fluent: bool,
) -> Vec<&'static str> {
    let mut features = vec!["a11y", "app-runner", "clipboard", "default-fonts"];

    let has_toast = resolved.toast_host_field.is_some();
    let uses_overlay_widgets = [
        "select(",
        "select_",
        "combobox(",
        "multi_combobox(",
        "menu_bar(",
        "menu_button(",
        "toolbar(",
        "sidebar_layout(",
        "color_swatch(",
        "date_picker(",
        "tooltip(",
        ".modal(",
        ".drawer(",
        ".popover(",
        ".dropdown(",
        ".present_with(",
    ]
    .iter()
    .any(|needle| ui_rs_src.contains(needle));

    if !resolved.overlays.is_empty() || has_toast || uses_overlay_widgets {
        features.push("overlays");
    }
    if has_toast {
        features.push("toast");
    }
    if ui_rs_src.contains("IconSource::Svg") || ui_rs_src.contains(".svg_image(") {
        features.push("svg");
    }
    if ui_rs_src.contains("image_bytes(")
        || ui_rs_src.contains(".raster_image(")
        || ui_rs_src.contains(".texture_mask_image")
    {
        let needs_extra = assets.iter().any(|(rel, _)| {
            let ext = rel
                .rsplit_once('.')
                .map(|(_, e)| e.to_ascii_lowercase())
                .unwrap_or_default();
            !matches!(
                ext.as_str(),
                "" | "svg" | "png" | "jpg" | "jpeg" | "webp" | "gif"
            )
        });
        features.push(if needs_extra {
            "raster-images-extra"
        } else {
            "raster-images"
        });
    }
    if has_custom_theme {
        features.push("serde");
    }
    if uses_fluent {
        features.push("fluent");
    } else if project.i18n.default_locale.is_some()
        || project.uses_calendar_system()
        || ui_rs_src.contains("lumina_ui::i18n::")
    {
        features.push("i18n");
    }

    features.sort_unstable();
    features.dedup();
    features
}

/// Returns the Cargo SemVer requirement for lockstep `lumina-engine` /
/// `lumina-ui` dependencies derived from this crate's own version
/// (`"0.1"` for `0.1.x`, `"0.2"` for `0.2.x`, `"1"` for `1.x.y`).
pub(super) fn lumina_dep_version_req() -> String {
    lumina_dep_version_req_for(
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
    )
}

/// Returns the minimum Cargo SemVer requirement for exported `lumina-ui`
/// dependencies (raised to `"0.4.4"` on the `0.4` line because exported form
/// controls use `0.4.4`'s pre-`.build()` `.label(...)` and `.a11y_label(...)`
/// builders).
pub(super) fn lumina_ui_dep_version_req() -> String {
    let dep = lumina_dep_version_req();
    if dep == "0.4" {
        "0.4.4".to_string()
    } else {
        dep
    }
}

fn lumina_dep_version_req_for(major: &str, minor: &str) -> String {
    if major == "0" {
        format!("0.{minor}")
    } else {
        major.to_string()
    }
}

/// Emits `Cargo.toml` for the exported standalone crate (scaffolded once, then
/// user-owned). Declares both `lumina` (`lumina-engine`) and `lumina-ui` as
/// direct dependencies because `ui.rs` imports core types not re-exported by
/// `lumina_ui::prelude`, with `default-features = false` and only the exact
/// `lumina-ui` capabilities this project uses.
fn cargo_toml(
    project: &Project,
    crate_name: &str,
    ui_features: &[&str],
    has_multi_window: bool,
    uses_preserve_3d: bool,
) -> String {
    let version = sanitize_semver(&project.metadata.app_version);
    let dep_version = lumina_dep_version_req();
    let engine_dep_version = if uses_preserve_3d && dep_version == "0.3" {
        "0.3.5".to_string()
    } else {
        dep_version.clone()
    };
    let ui_dep_version = if dep_version == "0.4" {
        lumina_ui_dep_version_req()
    } else if (has_multi_window || uses_preserve_3d) && dep_version == "0.3" {
        "0.3.5".to_string()
    } else {
        dep_version.clone()
    };
    let mut out = String::new();
    out.push_str("[package]\n");
    let _ = writeln!(out, "name = \"{crate_name}\"");
    let _ = writeln!(out, "version = \"{version}\"");
    out.push_str("edition = \"2024\"\n");

    let desc = project.metadata.description.trim();
    if !desc.is_empty() {
        let _ = writeln!(out, "description = \"{}\"", escape_toml_str(desc));
    }

    let authors: Vec<String> = project
        .metadata
        .authors
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(|a| format!("\"{}\"", escape_toml_str(a)))
        .collect();
    if !authors.is_empty() {
        let _ = writeln!(out, "authors = [{}]", authors.join(", "));
    }

    out.push('\n');
    out.push_str("# Standalone crate; prevents Cargo from joining an enclosing workspace.\n");
    out.push_str("[workspace]\n\n");
    out.push_str("[[bin]]\n");
    let _ = writeln!(out, "name = \"{crate_name}\"");
    out.push_str("path = \"src/main.rs\"\n\n");
    out.push_str("[dependencies]\n");
    let _ = writeln!(
        out,
        "lumina = {{ package = \"lumina-engine\", version = \"{engine_dep_version}\", default-features = false }}"
    );
    let feat_list = ui_features
        .iter()
        .map(|f| format!("\"{f}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let _ = writeln!(
        out,
        "lumina-ui = {{ version = \"{ui_dep_version}\", default-features = false, features = [{feat_list}] }}"
    );

    out.push('\n');
    out.push_str("# Opt-in live inspection, flight-recorder tracing, and AI-agent automation\n");
    out.push_str(
        "# (`lumina-mcp` / Builder Live Connect / in-app F10 Trace Scope). Omitted from\n",
    );
    out.push_str("# default and release builds to keep release binaries lean.\n");
    out.push_str("[features]\n");
    out.push_str("devtools = [\"lumina-ui/devtools\", \"lumina-ui/trace-capture\"]\n");
    out.push_str("trace-capture = [\"lumina-ui/trace-capture\"]\n");
    out.push_str("trace-viewer = [\"lumina-ui/trace-viewer\"]\n");

    out.push('\n');
    out.push_str(
        "# Cargo ignores [profile.release] in dependencies, so every app crate sets its\n",
    );
    out.push_str("# own flags for lean native and WebAssembly release bundles.\n");
    out.push_str("[profile.release]\n");
    out.push_str("opt-level = \"z\"\n");
    out.push_str("lto = \"fat\"\n");
    out.push_str("codegen-units = 1\n");
    out.push_str("panic = \"abort\"\n");
    out.push_str("strip = \"symbols\"\n");
    out
}

/// Escapes text for HTML element content (`<title>...</title>`).
fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Fallback background hex for a built-in `AppTheme` used in `index.html`.
fn app_theme_bg_hex(theme: &AppTheme) -> &'static str {
    match theme {
        AppTheme::Frosted | AppTheme::Custom => "#f5f5f7",
        AppTheme::Obsidian => "#1a1a1a",
        AppTheme::GlassLight => "#eceff4",
        AppTheme::GlassDark => "#0e0e13",
        AppTheme::Default => "#fafafa",
        AppTheme::Ember => "#1a1614",
        AppTheme::Solstice => "#0c0e1a",
        AppTheme::Aqua | AppTheme::AquaGraphite => "#ececec",
        AppTheme::Vista | AppTheme::VistaGraphite => "#f0f0f0",
        AppTheme::Win11Light => "#f3f3f3",
        AppTheme::Win11Dark => "#202020",
        AppTheme::BreezeLight => "#eff0f1",
        AppTheme::BreezeDark => "#202326",
        AppTheme::AdwaitaLight => "#fafafb",
        AppTheme::AdwaitaDark => "#222226",
        AppTheme::HighContrast => "#ffffff",
        AppTheme::HighContrastDark => "#000000",
    }
}

/// Emits `index.html` — the Trunk shell for `trunk serve` / `trunk build`
/// (wasm32 target). Background color matches the project's designed theme to
/// avoid a flash before the canvas mounts.
fn index_html(project: &Project, fallback_title: &str) -> String {
    let raw_title = project.metadata.name.trim();
    let title = escape_html(if raw_title.is_empty() {
        fallback_title
    } else {
        raw_title
    });
    let custom_bg: Option<String> = if project.app_theme == AppTheme::Custom {
        let resolved = crate::canvas::resolve_project_theme(project);
        let s = resolved.colors().background.to_srgba();
        let r = (s[0].clamp(0.0, 1.0) * 255.0).round() as u8;
        let g = (s[1].clamp(0.0, 1.0) * 255.0).round() as u8;
        let b = (s[2].clamp(0.0, 1.0) * 255.0).round() as u8;
        Some(format!("#{r:02x}{g:02x}{b:02x}"))
    } else {
        None
    };
    let (bg, dark_bg_rule, hc_bg_rules) = if project.is_primary_window_transparent() {
        ("transparent", String::new(), String::new())
    } else {
        let bg = custom_bg
            .as_deref()
            .unwrap_or(app_theme_bg_hex(&project.app_theme));
        let dark_bg_rule: String = if project.is_adaptive() {
            if project.app_theme == AppTheme::Custom
                && let Some(ref ct) = project.custom_theme
                && let Some(ref dark_src) = ct.dark_source
                && let Some(hex) = custom_source_bg_hex(dark_src, ct.format)
            {
                format!(
                    "\n        @media (prefers-color-scheme: dark) {{ html, body {{ background: {hex}; }} }}"
                )
            } else if project.app_theme != AppTheme::Custom {
                let dark_hex = app_theme_bg_hex(&project.effective_dark_app_theme());
                format!(
                    "\n        @media (prefers-color-scheme: dark) {{ html, body {{ background: {dark_hex}; }} }}"
                )
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let hc_bg_rules: String = match project.high_contrast_mode {
            HighContrastMode::Off => String::new(),
            HighContrastMode::BuiltIn => {
                if project.is_primary_builtin_high_contrast() {
                    String::new()
                } else if project.is_adaptive() {
                    "\n        @media (prefers-contrast: more) { html, body { background: #ffffff; } }\
                     \n        @media (prefers-contrast: more) and (prefers-color-scheme: dark) { html, body { background: #000000; } }"
                        .to_string()
                } else {
                    let hc_hex = match project.active_color_scheme() {
                        lumina::ColorScheme::Dark => "#000000",
                        lumina::ColorScheme::Light => "#ffffff",
                    };
                    format!(
                        "\n        @media (prefers-contrast: more) {{ html, body {{ background: {hc_hex}; }} }}"
                    )
                }
            }
            HighContrastMode::Custom => {
                if let Some(ref hc) = project.high_contrast_theme {
                    let mut rules = String::new();
                    if let Some(hex) = custom_source_bg_hex(&hc.source, hc.format) {
                        let _ = write!(
                            rules,
                            "\n        @media (prefers-contrast: more) {{ html, body {{ background: {hex}; }} }}"
                        );
                    }
                    if project.is_adaptive()
                        && let Some(ref dark_src) = hc.dark_source
                        && let Some(hex) = custom_source_bg_hex(dark_src, hc.format)
                    {
                        let _ = write!(
                            rules,
                            "\n        @media (prefers-contrast: more) and (prefers-color-scheme: dark) {{ html, body {{ background: {hex}; }} }}"
                        );
                    }
                    rules
                } else {
                    String::new()
                }
            }
        };
        (bg, dark_bg_rule, hc_bg_rules)
    };
    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         \x20   <meta charset=\"utf-8\">\n\
         \x20   <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
         \x20   <title>{title}</title>\n\
         \x20   <style>\n\
         \x20       * {{ margin: 0; padding: 0; box-sizing: border-box; }}\n\
         \x20       html, body {{ width: 100%; height: 100%; overflow: hidden; background: {bg}; }}{dark_bg_rule}{hc_bg_rules}\n\
         \x20   </style>\n\
         </head>\n\
         <body>\n\
         \x20   <link data-trunk rel=\"rust\" data-wasm-opt=\"z\" data-wasm-opt-params=\"--enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-mutable-globals\" />\n\
         </body>\n\
         </html>\n"
    )
}

fn custom_source_bg_hex(src: &str, format: ThemeFileFormat) -> Option<String> {
    let theme = lumina_ui::CustomTheme::from_str_auto(src, Some(format.ext())).ok()?;
    let s = theme.config().colors.background.to_srgba();
    let r = (s[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (s[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (s[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Emits `.gitignore` for the exported crate.
fn gitignore() -> String {
    "/target\n/dist\n*.lumina.history/\n".to_string()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{Screen, Widget, WidgetNode};

    fn button_node(text: &str, event: &str, action: EventAction) -> WidgetNode {
        let mut node = WidgetNode::new(Widget::Button {
            text: text.to_string(),
            variant: Default::default(),
            icon: None,
        });
        node.events.insert(event.to_string(), action);
        node
    }

    #[test]
    fn escape_handles_quotes_controls_and_unicode() {
        assert_eq!(escape_str("plain"), "plain");
        assert_eq!(escape_str("say \"hi\""), "say \\\"hi\\\"");
        assert_eq!(escape_str("a\tb\nc"), "a\\tb\\nc");
        // Non-ASCII is escaped so generated literals stay pure ASCII.
        assert_eq!(escape_str("\u{2192} Settings"), "\\u{2192} Settings");
    }

    #[test]
    fn lower_navigate_picks_method_per_mode() {
        let mut project = Project::new("T");
        project.screens = vec![Screen::new("Home"), Screen::new("Next")];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let overlays = OverlayPlan::default();
        let windows = WindowPlan::default();

        let push = lower_event(
            &EventAction::navigate_to("Next"),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert_eq!(push.call, "nav.push(Screen::Next)");
        assert_eq!(push.bindings, vec!["let nav = state.nav.clone();"]);

        let replace = lower_event(
            &EventAction::navigate_to_with_mode("Next", NavMode::Replace),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert_eq!(replace.call, "nav.replace_top(Screen::Next)");

        let reset = lower_event(
            &EventAction::navigate_to_with_mode("Next", NavMode::Reset),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert_eq!(reset.call, "nav.set_root(Screen::Next)");
    }

    #[test]
    fn lower_named_event_calls_handler() {
        let mut project = Project::new("T");
        let mut home = Screen::start("Home");
        home.root
            .children
            .push(button_node("a", "on_click", EventAction::handler("Saved")));
        project.screens = vec![home];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let overlays = OverlayPlan::default();
        let windows = WindowPlan::default();

        let handled = lower_event(
            &EventAction::handler("Saved"),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert_eq!(handled.bindings, vec!["let state = state.clone();"]);
        assert_eq!(handled.call, "crate::app::saved(&state)");
    }

    #[test]
    fn lower_toggle_color_scheme_adapts_to_appearance_mode() {
        let project = Project::new("T");
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let overlays = OverlayPlan::default();
        let windows = WindowPlan::default();
        let adaptive = lower_event(
            &EventAction::toggle_color_scheme(),
            "Main",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert!(adaptive.bindings.is_empty());
        assert_eq!(adaptive.call, "toggle_color_scheme()");

        let single = lower_event(
            &EventAction::toggle_color_scheme(),
            "Main",
            "on_click",
            &idents,
            false,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap();
        assert!(single.bindings.is_empty());
        assert_eq!(single.call, "()");
    }

    #[test]
    fn lower_broken_nav_ref_errors_with_context() {
        let mut project = Project::new("T");
        project.screens = vec![Screen::new("Home")];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let overlays = OverlayPlan::default();
        let windows = WindowPlan::default();
        let err = lower_event(
            &EventAction::navigate_to("Ghost"),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap_err();
        assert!(
            matches!(&err, ExportError::BrokenNavRef { source_screen, event_name, target_screen }
                if source_screen == "Home" && event_name == "on_click" && target_screen == "Ghost"),
            "expected BrokenNavRef with context, got {err:?}"
        );
    }

    #[test]
    fn lower_unregistered_handler_errors() {
        // An IdentMap built from a project with no events cannot resolve a
        // handler - the defensive guard fires.
        let mut project = Project::new("T");
        project.screens = vec![Screen::new("Home")];
        let idents = IdentMap::build(&project);
        let transitions = TransitionPlan::build(&project, &idents);
        let overlays = OverlayPlan::default();
        let windows = WindowPlan::default();
        let err = lower_event(
            &EventAction::handler("Saved"),
            "Home",
            "on_click",
            &idents,
            true,
            &transitions,
            &overlays,
            &windows,
        )
        .unwrap_err();
        assert!(matches!(err, ExportError::UnresolvedHandler { .. }));
    }

    #[test]
    fn transition_lowering_handles_default_pair_and_colliding_overrides() {
        // 1. Project default Fade emits `.transition(NavTransition::Fade)`.
        let mut proj = Project::new("App");
        proj.default_transition = NavTransitionKind::Fade;
        proj.screens = vec![Screen::start("Home"), Screen::new("Next")];
        let files = render(
            &proj,
            &IdentMap::build(&proj),
            &crate::custom_widgets::CustomWidgetRegistry::new(),
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .unwrap();
        assert!(files.ui_rs.contains(".transition(NavTransition::Fade)"));
        assert!(!files.ui_rs.contains(".transition_for("));

        // 2. Unambiguous pair override lowers cleanly into `.transition_for(...)`.
        let mut proj = Project::new("App");
        let mut home = Screen::start("Home");
        home.root.children.push(button_node(
            "Go",
            "on_click",
            EventAction::navigate_to_configured(
                "Settings",
                NavMode::Reset,
                Some(NavTransitionKind::Fade),
            ),
        ));
        proj.screens = vec![home, Screen::new("Settings")];
        let files = render(
            &proj,
            &IdentMap::build(&proj),
            &crate::custom_widgets::CustomWidgetRegistry::new(),
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .unwrap();
        assert!(
            files
                .ui_rs
                .contains(".transition_for(|from, to| match (from, to) {")
        );
        assert!(
            files
                .ui_rs
                .contains("(Screen::Home, Screen::Settings) => NavTransition::Fade,")
        );
        assert!(files.ui_rs.contains("nav.set_root(Screen::Settings)"));

        // 3. Colliding pair overrides lower to per-call `*_with_transition`.
        let mut proj = Project::new("App");
        let mut home = Screen::start("Home");
        home.root.children.push(button_node(
            "Slide",
            "on_click",
            EventAction::navigate_to_configured(
                "Detail",
                NavMode::Push,
                Some(NavTransitionKind::SlidePush),
            ),
        ));
        home.root.children.push(button_node(
            "Fade",
            "on_click",
            EventAction::navigate_to_configured(
                "Detail",
                NavMode::Replace,
                Some(NavTransitionKind::Fade),
            ),
        ));
        proj.screens = vec![home, Screen::new("Detail")];
        let files = render(
            &proj,
            &IdentMap::build(&proj),
            &crate::custom_widgets::CustomWidgetRegistry::new(),
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .unwrap();
        assert!(!files.ui_rs.contains(".transition_for("));
        assert!(
            files
                .ui_rs
                .contains("nav.push_with_transition(Screen::Detail, NavTransition::SlidePush)")
        );
        assert!(
            files
                .ui_rs
                .contains("nav.replace_top_with_transition(Screen::Detail, NavTransition::Fade)")
        );
    }

    #[test]
    fn non_route_shell_and_overlay_transitions_emit_per_call_overrides() {
        let mut proj = Project::new("ShellApp");
        let mut shell = Screen::new("App Shell");
        shell.is_shell = true;
        shell.root.children.push(button_node(
            "Tasks",
            "on_click",
            EventAction::navigate_to_configured(
                "Tasks",
                NavMode::Reset,
                Some(NavTransitionKind::Fade),
            ),
        ));
        shell.root.children.push(button_node(
            "Home Default",
            "on_click",
            EventAction::navigate_to_configured("Dashboard", NavMode::Reset, None),
        ));

        let mut tasks = Screen::new("Tasks");
        tasks.root.children.push(button_node(
            "Back",
            "on_click",
            EventAction::navigate_to_configured(
                "Dashboard",
                NavMode::Reset,
                Some(NavTransitionKind::Fade),
            ),
        ));

        let mut modal = Screen::new_overlay("Quick Modal", ScreenPresentation::modal());
        modal.root.children.push(button_node(
            "Go Tasks",
            "on_click",
            EventAction::navigate_to_configured(
                "Tasks",
                NavMode::Push,
                Some(NavTransitionKind::Fade),
            ),
        ));

        proj.screens = vec![Screen::start("Dashboard"), tasks, modal, shell];
        let idents = IdentMap::build(&proj);
        assert_eq!(idents.route_variant("App Shell"), None);
        assert_eq!(idents.route_variant("Quick Modal"), None);
        assert_eq!(idents.route_variant("Dashboard"), Some("Dashboard"));

        let files = render(
            &proj,
            &idents,
            &crate::custom_widgets::CustomWidgetRegistry::new(),
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .unwrap();

        assert!(!files.ui_rs.contains("Screen::AppShell"));
        assert!(!files.ui_rs.contains("Screen::QuickModal"));
        assert!(
            files
                .ui_rs
                .contains("(Screen::Tasks, Screen::Dashboard) => NavTransition::Fade,")
        );
        assert!(
            files
                .ui_rs
                .contains("nav.set_root_with_transition(Screen::Tasks, NavTransition::Fade)")
        );
        // Shell's default SlidePush to Dashboard conflicts with `(Tasks, Dashboard) => Fade`,
        // so it must emit an explicit per-call override too.
        assert!(
            files.ui_rs.contains(
                "nav.set_root_with_transition(Screen::Dashboard, NavTransition::SlidePush)"
            )
        );
        assert!(
            files
                .ui_rs
                .contains("nav.push_with_transition(Screen::Tasks, NavTransition::Fade)")
        );
    }

    #[test]
    fn window_size_clamps_to_floor() {
        let mut project = Project::new("T");
        let mut s = Screen::start("Home");
        s.width = 50.0;
        s.height = 1000.0;
        project.screens = vec![s];
        assert_eq!(window_size(&project), (200, 1000));
    }

    #[test]
    fn sanitize_semver_accepts_valid_and_falls_back_on_invalid() {
        assert_eq!(sanitize_semver("0.1.0"), "0.1.0");
        assert_eq!(
            sanitize_semver(" 1.2.3-rc.1+build.4 "),
            "1.2.3-rc.1+build.4"
        );
        assert_eq!(sanitize_semver(""), "0.1.0");
        assert_eq!(sanitize_semver("1.0"), "0.1.0");
        assert_eq!(sanitize_semver("01.2.3"), "0.1.0");
        assert_eq!(sanitize_semver("1.2.3-"), "0.1.0");
        assert_eq!(sanitize_semver("1.2.3+"), "0.1.0");
        assert_eq!(sanitize_semver("v1.2.3"), "0.1.0");
    }

    #[test]
    fn cargo_toml_includes_optional_metadata_when_present() {
        let mut project = Project::new("Order History");
        project.metadata.app_version = "1.4.2".to_string();
        project.metadata.description = "Tracks \"all\" orders".to_string();
        project.metadata.authors = vec!["Ada <ada@example.com>".to_string()];

        let toml = cargo_toml(
            &project,
            "order-history",
            &["a11y", "app-runner", "clipboard", "default-fonts"],
            false,
            false,
        );
        assert!(toml.contains("name = \"order-history\""));
        assert!(toml.contains("version = \"1.4.2\""));
        assert!(toml.contains("description = \"Tracks \\\"all\\\" orders\""));
        assert!(toml.contains("authors = [\"Ada <ada@example.com>\"]"));
        assert!(toml.contains("[workspace]"));
        let ver = lumina_dep_version_req();
        let ui_ver = lumina_ui_dep_version_req();
        assert!(toml.contains(&format!(
            "lumina = {{ package = \"lumina-engine\", version = \"{ver}\", default-features = false }}"
        )));
        assert!(toml.contains(&format!(
            "lumina-ui = {{ version = \"{ui_ver}\", default-features = false, features = [\"a11y\", \"app-runner\", \"clipboard\", \"default-fonts\"] }}"
        )));
        assert!(toml.contains(
            "[features]\ndevtools = [\"lumina-ui/devtools\", \"lumina-ui/trace-capture\"]\ntrace-capture = [\"lumina-ui/trace-capture\"]\ntrace-viewer = [\"lumina-ui/trace-viewer\"]"
        ));
        assert!(toml.contains("opt-level = \"z\""));
    }

    #[test]
    fn lumina_dep_version_req_tracks_lockstep_breaking_boundary() {
        assert_eq!(lumina_dep_version_req_for("0", "1"), "0.1");
        assert_eq!(lumina_dep_version_req_for("0", "2"), "0.2");
        assert_eq!(lumina_dep_version_req_for("1", "0"), "1");
        assert_eq!(lumina_dep_version_req_for("2", "5"), "2");
    }

    #[test]
    fn index_html_escapes_title_and_tracks_theme_background() {
        let mut project = Project::new("A & B <App>");
        project.app_theme = AppTheme::Obsidian;
        let html = index_html(&project, "a-b-app");
        assert!(html.contains("<title>A &amp; B &lt;App&gt;</title>"));
        assert!(html.contains("background: #1a1a1a;"));
    }

    #[test]
    fn main_rs_and_index_html_cover_every_app_theme() {
        for theme in AppTheme::ALL {
            let mut project = Project::new("ThemeTest");
            project.appearance_mode = crate::description::AppearanceMode::Single;
            project.app_theme = theme.clone();
            let main = main_rs(&project, &[], &[], false, false, &[]);
            assert!(
                main.contains(
                    "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]"
                ),
                "main.rs must suppress the Windows console window in release builds"
            );
            let ctor = theme_constructor(theme);
            assert!(
                main.contains(&format!("let theme = {ctor};")),
                "main.rs missing constructor for {}",
                theme.name()
            );
            assert!(
                main.contains(
                    "set_preference_overrides(PreferenceOverrides::new().with_color_scheme("
                ),
                "single-mode main.rs must pin renderer ColorScheme override for {}",
                theme.name()
            );
            let html = index_html(&project, "theme-test");
            assert!(html.contains("background: #"));
            assert!(!html.contains("@media (prefers-color-scheme: dark)"));
        }
    }
}
