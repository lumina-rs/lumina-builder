//! Identifier generation — turning user-facing screen and event names into
//! valid, unique, keyword-safe Rust identifiers.
//!
//! A project yields two identifier namespaces:
//!
//! - **route idents** — the PascalCase `Screen` enum variants, each paired with
//!   a `{snake}_view` function name, keyed by screen name;
//! - **handler idents** — the snake_case handler function names (one per named
//!   event), keyed by the user's event name.
//!
//! Both are deterministic functions of project order, so a given project always
//! exports byte-identical code (golden-testable) and the name → ident map stays
//! consistent across the `view` / `screen_label` / `{name}_view` emitters that
//! all reference it (design §9).
//!
//! Screen names are the project's de-facto stable identity today: navigation
//! references target screens by name, [`Project::rename_screen`] rewrites those
//! references, and [`Project::broken_nav_refs`] validates them. The map is
//! therefore keyed on the name; if screens gain a separate stable id later, only
//! the key changes.
//!
//! [`Project::rename_screen`]: crate::description::Project::rename_screen
//! [`Project::broken_nav_refs`]: crate::description::Project::broken_nav_refs

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::custom_widgets::CustomWidgetRegistry;
use crate::description::{
    ComponentId, ComponentPropKind, EventAction, Project, RepeaterBinding, Widget, WidgetNode,
};

/// Rust keywords (2024 edition): strict, reserved, and the reserved-for-future
/// set worth guarding against. A generated identifier equal to any of these is
/// suffixed with `_` to keep it usable (e.g. `Self` → `Self_`, `match` →
/// `match_`).
const KEYWORDS: &[&str] = &[
    // strict
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", // reserved for future use
    "abstract", "become", "box", "do", "final", "gen", "macro", "override", "priv", "try",
    "typeof", "unsized", "virtual", "yield",
];

/// One screen's resolved identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenIdent {
    /// The screen's display name — the map key and the source of truth.
    pub name: String,
    /// The PascalCase `Screen` enum variant.
    pub variant: String,
    /// The `{snake}_view` (or `build_{snake}` for Window screens) function name.
    pub view_fn: String,
    /// Whether this is the start screen.
    pub is_start: bool,
    /// Whether this screen is emitted as a `Screen` enum variant (false for
    /// shared layout shells, secondary windows, and pure overlay screens).
    pub is_route: bool,
    /// Whether this screen is presented as a secondary desktop OS window.
    pub is_window: bool,
    /// Helper function name `open_{snake}_window` for secondary window screens.
    pub open_fn: Option<String>,
    /// Spec helper function name `{snake}_window_spec` for secondary window screens.
    pub spec_fn: Option<String>,
}

/// One item-identity parameter passed to a repeater-scoped event handler (§1.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandlerParam {
    /// Sanitized Rust parameter name (e.g., `task_id` or `id`).
    pub param_name: String,
    /// Inferred Rust type for `app.rs` scaffolding (e.g., `String`, `f32`, `bool`).
    pub ty: String,
}

/// One named event's resolved identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandlerIdent {
    /// The user's event name — the map key and what the diff reports.
    pub name: String,
    /// The snake_case handler function (`crate::app::{fn_name}`) the generated
    /// view calls and the user owns in `app.rs`.
    pub fn_name: String,
    /// Generated per-event wrapper (`fire_{fn_name}`) in `ui.rs` when this
    /// event has a configured toast reaction or confirmation guard; `None`
    /// when the event has no reactions (zero-overhead direct lowering).
    pub wrapper_fn: Option<String>,
    /// Extra item-identity parameters carried by this handler when wired
    /// inside a repeater template (§1.13).
    pub params: Vec<HandlerParam>,
}

/// One field inferred on a repeater item struct for `app.rs` scaffolding (§1.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeaterFieldScaffold {
    pub name: String,
    pub ty: String,
}

/// One `state.<collection>` repeater inferred for `app.rs` scaffolding (§1.13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeaterCollectionScaffold {
    /// Field name on `AppState` (e.g., `tasks`).
    pub field_name: String,
    /// Generated PascalCase item struct name (e.g., `TaskItem`).
    pub struct_name: String,
    /// Inferred public fields on the item struct.
    pub fields: Vec<RepeaterFieldScaffold>,
}

/// One named material's resolved Rust function identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialIdent {
    /// The material's display name (key in `Project::materials`).
    pub name: String,
    /// The snake_case constructor function name in `ui.rs` (e.g. `frosted_sidebar_material`).
    pub fn_name: String,
}

/// One stateful node's resolved Rust enum and `UiState` field identifiers (§1.16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeStateIdent {
    /// The owning `WidgetNode`'s ID.
    pub node_id: String,
    /// The node's user-facing display name (for comments and manifest diffs).
    pub node_label: String,
    /// The PascalCase state enum name in `ui.rs` (e.g. `TaskListState`).
    pub enum_name: String,
    /// The snake_case base field name on `UiState` (e.g. `task_list_state`).
    pub field_base: String,
    /// Named states in `BTreeMap` key order: `(state_key, PascalVariant)`.
    /// `Default` is always emitted first implicitly.
    pub variants: Vec<(String, String)>,
}

/// One unmanifested custom widget slot resolved to its `slots.rs` function (§1.12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotIdent {
    /// The slot's display/type name (`Widget::Custom::type_name`).
    pub type_name: String,
    /// The snake_case function name in `src/slots.rs` (`crate::slots::{fn_name}`).
    pub fn_name: String,
}

/// One reusable component's resolved Rust function and companion state struct identifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentIdent {
    /// Stable component UUID.
    pub id: ComponentId,
    /// Display name from `ComponentDef::name`.
    pub name: String,
    /// Snake-case function name in `ui.rs` (e.g. `stat_card`).
    pub fn_name: String,
    /// PascalCase companion state struct name in `ui.rs` (e.g. `StatCardState`),
    /// emitted only when the component contains stateful widgets or visual states.
    pub state_struct: String,
}

/// The resolved identifier maps for a whole project: screens (route + view fn),
/// event handlers, named materials, node state enums, reusable components, and
/// custom widget slots, plus name → ident lookups used during lowering.
#[derive(Debug, Clone)]
pub struct IdentMap {
    screens: Vec<ScreenIdent>,
    route_by_name: HashMap<String, usize>,
    handlers: Vec<HandlerIdent>,
    handler_by_name: HashMap<String, usize>,
    materials: Vec<MaterialIdent>,
    material_by_name: HashMap<String, usize>,
    node_states: Vec<NodeStateIdent>,
    node_state_by_id: HashMap<String, usize>,
    repeater_scaffolds: Vec<RepeaterCollectionScaffold>,
    slots: Vec<SlotIdent>,
    slot_by_name: HashMap<String, usize>,
    components: Vec<ComponentIdent>,
    component_by_id: HashMap<ComponentId, usize>,
}

impl IdentMap {
    /// Builds the identifier maps from a project.
    ///
    /// Screens are processed in project order; handlers are collected in
    /// first-use order across a pre-order walk of every screen's widget tree (so
    /// the generated handler stubs read in the order events were wired). Caller
    /// is responsible for rejecting duplicate screen names before this runs (see
    /// [`generate`](crate::export::generate)); on a duplicate the later screen's
    /// name silently shadows the earlier in the lookup map.
    pub fn build(project: &Project) -> Self {
        Self::build_with_custom_widgets(project, &CustomWidgetRegistry::new())
    }

    /// Builds the identifier maps from a project using `custom_widgets` to
    /// distinguish manifested custom widgets from opaque slots (§1.12).
    pub fn build_with_custom_widgets(
        project: &Project,
        custom_widgets: &CustomWidgetRegistry,
    ) -> Self {
        let mut nav_targets: HashSet<String> = HashSet::new();
        for screen in &project.screens {
            collect_visible_nav_targets(&screen.root, &mut nav_targets);
        }
        for comp in &project.components {
            collect_visible_nav_targets(&comp.root, &mut nav_targets);
        }
        let start_name = project.start_screen().map(|s| s.name.as_str());

        let mut variant_dedup = Deduper::new();
        let mut view_fn_dedup = Deduper::new();
        let mut screens = Vec::with_capacity(project.screens.len());
        let mut route_by_name = HashMap::new();

        for screen in &project.screens {
            let variant = variant_dedup.unique(&sanitize_variant(&screen.name, "Screen"));
            let snake = to_snake(&variant);
            let is_window = screen.is_window();
            let view_fn = if is_window {
                view_fn_dedup.unique(&format!("build_{snake}"))
            } else {
                view_fn_dedup.unique(&format!("{snake}_view"))
            };
            let is_route = !screen.is_shell
                && !is_window
                && (!screen.is_overlay()
                    || start_name == Some(screen.name.as_str())
                    || nav_targets.contains(&screen.name));
            route_by_name.insert(screen.name.clone(), screens.len());
            screens.push(ScreenIdent {
                name: screen.name.clone(),
                variant,
                view_fn,
                is_start: screen.is_start,
                is_route,
                is_window,
                open_fn: None,
                spec_fn: None,
            });
        }

        // Collect distinct event names in first-use order:
        // 1. Visible widget handlers across all screens
        // 2. Project keyboard shortcuts
        // 3. Transitive toast-action and guard-cancel follow-on events
        let mut ordered_names: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut handler_arg_specs: HashMap<String, Vec<HandlerParam>> = HashMap::new();
        for screen in &project.screens {
            collect_event_names(
                &screen.root,
                None,
                &mut ordered_names,
                &mut seen,
                &mut handler_arg_specs,
            );
        }
        for comp in &project.components {
            collect_event_names(
                &comp.root,
                None,
                &mut ordered_names,
                &mut seen,
                &mut handler_arg_specs,
            );
        }
        for shortcut in &project.keyboard_shortcuts {
            if !shortcut.event.trim().is_empty() && seen.insert(shortcut.event.clone()) {
                ordered_names.push(shortcut.event.clone());
            }
        }
        let mut cursor = 0;
        while cursor < ordered_names.len() {
            let ev = ordered_names[cursor].clone();
            cursor += 1;
            if let Some(toast) = project.toast_reactions.get(&ev)
                && let Some(ref action) = toast.action
                && !action.event.trim().is_empty()
                && seen.insert(action.event.clone())
            {
                ordered_names.push(action.event.clone());
            }
            if let Some(guard) = project.confirmation_guards.get(&ev)
                && let Some(ref cancel_event) = guard.cancel_event
                && !cancel_event.trim().is_empty()
                && seen.insert(cancel_event.clone())
            {
                ordered_names.push(cancel_event.clone());
            }
        }

        let mut material_dedup = Deduper::new();
        let mut materials = Vec::with_capacity(project.materials.len());
        let mut material_by_name = HashMap::new();
        for name in project.materials.keys() {
            let base = format!("{}_material", sanitize_handler(name));
            let fn_name = material_dedup.unique(&base);
            material_by_name.insert(name.clone(), materials.len());
            materials.push(MaterialIdent {
                name: name.clone(),
                fn_name,
            });
        }

        // Value-namespace deduper for generated `ui.rs` wrapper fns so a
        // `fire_<h>` wrapper can never collide with fixed fns, screen views,
        // or material constructors (§7).
        let mut wrapper_dedup = Deduper::new();
        wrapper_dedup.unique("view");
        wrapper_dedup.unique("screen_label");
        wrapper_dedup.unique("tint_filter");
        for s in &screens {
            wrapper_dedup.unique(&s.view_fn);
        }
        for s in &mut screens {
            if s.is_window {
                let snake = to_snake(&s.variant);
                s.open_fn = Some(wrapper_dedup.unique(&format!("open_{snake}_window")));
                s.spec_fn = Some(wrapper_dedup.unique(&format!("{snake}_window_spec")));
            }
        }
        for m in &materials {
            wrapper_dedup.unique(&m.fn_name);
        }

        let mut handler_dedup = Deduper::new();
        // Reserved for the generated `app::on_setup(&AppState, &mut SetupContext)` hook.
        handler_dedup.unique("on_setup");
        let mut handlers = Vec::with_capacity(ordered_names.len());
        let mut handler_by_name = HashMap::new();
        for name in ordered_names {
            let fn_name = handler_dedup.unique(&sanitize_handler(&name));
            let reacts = project.toast_reactions.contains_key(&name)
                || project.confirmation_guards.contains_key(&name);
            let wrapper_fn = reacts.then(|| wrapper_dedup.unique(&format!("fire_{fn_name}")));
            let params = handler_arg_specs.remove(&name).unwrap_or_default();
            handler_by_name.insert(name.clone(), handlers.len());
            handlers.push(HandlerIdent {
                name,
                fn_name,
                wrapper_fn,
                params,
            });
        }

        let mut state_enum_dedup = Deduper::new();
        state_enum_dedup.unique("Screen");
        state_enum_dedup.unique("UiState");
        state_enum_dedup.unique("AppState");
        let mut node_states = Vec::new();
        let mut node_state_by_id = HashMap::new();
        for screen in &project.screens {
            collect_node_states(
                &screen.root,
                &mut state_enum_dedup,
                &mut node_states,
                &mut node_state_by_id,
            );
        }
        for comp in &project.components {
            collect_node_states(
                &comp.root,
                &mut state_enum_dedup,
                &mut node_states,
                &mut node_state_by_id,
            );
        }

        let mut components = Vec::with_capacity(project.components.len());
        let mut component_by_id = HashMap::new();
        for comp in &project.components {
            let fn_name = wrapper_dedup.unique(&sanitize_handler(&comp.name));
            let state_base = sanitize_variant(&comp.name, "Component");
            let state_stem = if state_base.ends_with("State") {
                state_base
            } else {
                format!("{state_base}State")
            };
            let state_struct = state_enum_dedup.unique(&state_stem);
            component_by_id.insert(comp.id.clone(), components.len());
            components.push(ComponentIdent {
                id: comp.id.clone(),
                name: comp.name.clone(),
                fn_name,
                state_struct,
            });
        }

        let repeater_scaffolds = collect_repeater_scaffolds(project);

        let mut slot_names: Vec<String> = Vec::new();
        let mut seen_slots: HashSet<String> = HashSet::new();
        for screen in &project.screens {
            collect_slot_names(
                &screen.root,
                custom_widgets,
                &mut slot_names,
                &mut seen_slots,
            );
        }
        for comp in &project.components {
            collect_slot_names(&comp.root, custom_widgets, &mut slot_names, &mut seen_slots);
        }
        let mut slot_dedup = Deduper::new();
        let mut slots = Vec::with_capacity(slot_names.len());
        let mut slot_by_name = HashMap::new();
        for type_name in slot_names {
            let fn_name = slot_dedup.unique(&sanitize_handler(&type_name));
            slot_by_name.insert(type_name.clone(), slots.len());
            slots.push(SlotIdent { type_name, fn_name });
        }

        Self {
            screens,
            route_by_name,
            handlers,
            handler_by_name,
            materials,
            material_by_name,
            node_states,
            node_state_by_id,
            repeater_scaffolds,
            slots,
            slot_by_name,
            components,
            component_by_id,
        }
    }

    /// The resolved reusable components, in project order.
    pub fn components(&self) -> &[ComponentIdent] {
        &self.components
    }

    /// The resolved identifiers for a component by its stable [`ComponentId`].
    pub fn component(&self, id: &ComponentId) -> Option<&ComponentIdent> {
        self.component_by_id.get(id).map(|&i| &self.components[i])
    }

    /// The resolved unmanifested custom widget slots (`src/slots.rs`, §1.12).
    pub fn slots(&self) -> &[SlotIdent] {
        &self.slots
    }

    /// The `crate::slots::<fn_name>` identifier for an unmanifested custom slot.
    pub fn slot_fn(&self, type_name: &str) -> Option<&str> {
        self.slot_by_name
            .get(type_name)
            .map(|&i| self.slots[i].fn_name.as_str())
    }

    /// Repeater collection structs and fields to scaffold in `app.rs` (§1.13).
    pub fn repeater_scaffolds(&self) -> &[RepeaterCollectionScaffold] {
        &self.repeater_scaffolds
    }

    /// Extra item-identity parameters for a named event handler (§1.13).
    pub fn handler_params(&self, event_name: &str) -> &[HandlerParam] {
        self.handler_by_name
            .get(event_name)
            .map_or(&[], |&i| self.handlers[i].params.as_slice())
    }

    /// The resolved node-state enums, in deterministic screen/tree order (§1.16).
    pub fn node_states(&self) -> &[NodeStateIdent] {
        &self.node_states
    }

    /// The resolved node-state identifiers for a stateful node ID.
    pub fn node_state(&self, node_id: &str) -> Option<&NodeStateIdent> {
        self.node_state_by_id
            .get(node_id)
            .map(|&i| &self.node_states[i])
    }

    /// The resolved named materials, in `BTreeMap` key order.
    pub fn materials(&self) -> &[MaterialIdent] {
        &self.materials
    }

    /// The constructor function name in `ui.rs` for a named material.
    pub fn material_fn(&self, material_name: &str) -> Option<&str> {
        self.material_by_name
            .get(material_name)
            .map(|&i| self.materials[i].fn_name.as_str())
    }

    /// The resolved screens, in project order.
    pub fn screens(&self) -> &[ScreenIdent] {
        &self.screens
    }

    /// The resolved event handlers, in first-use order.
    pub fn handlers(&self) -> &[HandlerIdent] {
        &self.handlers
    }

    /// The `Screen` variant for a routed screen name, or `None` if no such
    /// screen exists or the screen is not a route (e.g. a layout shell or pure
    /// overlay screen that has no variant on `enum Screen`).
    pub fn route_variant(&self, screen_name: &str) -> Option<&str> {
        self.route_by_name.get(screen_name).and_then(|&i| {
            self.screens[i]
                .is_route
                .then_some(self.screens[i].variant.as_str())
        })
    }

    /// The handler function name for an event name. Present for every named
    /// event reachable from a screen tree, shortcut, or reaction follow-on.
    pub fn handler_fn(&self, event_name: &str) -> Option<&str> {
        self.handler_by_name
            .get(event_name)
            .map(|&i| self.handlers[i].fn_name.as_str())
    }

    /// The generated wrapper function (`fire_<h>`) in `ui.rs` for an event that
    /// carries a toast reaction or confirmation guard, or `None` if it lowers
    /// directly to `crate::app::<h>`.
    pub fn wrapper_fn(&self, event_name: &str) -> Option<&str> {
        self.handler_by_name
            .get(event_name)
            .and_then(|&i| self.handlers[i].wrapper_fn.as_deref())
    }

    /// Whether `event_name` is reachable from any widget, shortcut, or reaction.
    pub fn has_handler(&self, event_name: &str) -> bool {
        self.handler_by_name.contains_key(event_name)
    }

    /// The start screen — the first `is_start` screen, else the first screen,
    /// mirroring [`Project::start_screen`](crate::description::Project::start_screen).
    pub fn start(&self) -> Option<&ScreenIdent> {
        self.screens
            .iter()
            .find(|s| s.is_start)
            .or_else(|| self.screens.first())
    }
}

/// Collects every screen name targeted by a visible `NavigateTo` action.
fn collect_visible_nav_targets(node: &WidgetNode, out: &mut HashSet<String>) {
    if node.hidden {
        return;
    }
    for action in node.events.values() {
        if let EventAction::NavigateTo { screen, .. } = action {
            out.insert(screen.clone());
        }
    }
    for child in &node.children {
        collect_visible_nav_targets(child, out);
    }
    for variant in node.states.values() {
        collect_visible_nav_targets(variant, out);
    }
}

/// Walks a widget subtree pre-order, appending each distinct named-event name in
/// first-use order. Event order within a node follows the `BTreeMap`'s sorted
/// keys, keeping the result deterministic. Navigation events carry no name and
/// are skipped, as does a hidden node's subtree — it reaches neither the canvas
/// nor the exported tree, so nothing there can fire.
fn collect_event_names(
    node: &WidgetNode,
    repeater: Option<&RepeaterBinding>,
    ordered: &mut Vec<String>,
    seen: &mut HashSet<String>,
    arg_specs: &mut HashMap<String, Vec<HandlerParam>>,
) {
    for action in node.events.values() {
        if let EventAction::Handler { name, item_args } = action {
            if seen.insert(name.clone()) {
                ordered.push(name.clone());
            }
            if !item_args.is_empty() && !arg_specs.contains_key(name) {
                let params = build_handler_params(item_args, repeater);
                arg_specs.insert(name.clone(), params);
            }
        }
    }
    let child_repeater = node.repeater.as_ref().or(repeater);
    for child in &node.children {
        if !child.hidden {
            collect_event_names(child, child_repeater, ordered, seen, arg_specs);
        }
    }
    for variant in node.states.values() {
        if !variant.hidden {
            collect_event_names(variant, repeater, ordered, seen, arg_specs);
        }
    }
}

/// Turns raw item argument expressions (e.g. `["task.id", "task.count"]`) into
/// unique Rust parameter names and inferred types.
pub(super) fn build_handler_params(
    item_args: &[String],
    repeater: Option<&RepeaterBinding>,
) -> Vec<HandlerParam> {
    let mut dedup = Deduper::new();
    dedup.unique("state");
    item_args
        .iter()
        .filter(|expr| !expr.trim().is_empty())
        .map(|expr| {
            let trimmed = expr.trim();
            let leaf = trimmed.rsplit('.').next().unwrap_or("arg");
            let param_name = dedup.unique(&field_ident(leaf));
            let ty = infer_expr_type_from_sample(trimmed, repeater).unwrap_or("String".to_string());
            HandlerParam { param_name, ty }
        })
        .collect()
}

/// Derives unique local capture identifiers for `item_args` inside a generated
/// closure capture block (kept identical to [`build_handler_params`] naming).
pub(super) fn item_arg_capture_names(item_args: &[String]) -> Vec<String> {
    let mut dedup = Deduper::new();
    dedup.unique("state");
    item_args
        .iter()
        .filter(|expr| !expr.trim().is_empty())
        .map(|expr| {
            let leaf = expr.trim().rsplit('.').next().unwrap_or("arg");
            dedup.unique(&field_ident(leaf))
        })
        .collect()
}

fn infer_expr_type_from_sample(expr: &str, repeater: Option<&RepeaterBinding>) -> Option<String> {
    let rep = repeater?;
    let sample = rep.sample_item(0)?;
    let val = crate::description::resolve_binding_value(expr, &rep.item_var, sample)?;
    Some(match val {
        serde_json::Value::Bool(_) => "bool".to_string(),
        serde_json::Value::Number(n) if n.is_i64() || n.is_u64() => "i64".to_string(),
        serde_json::Value::Number(_) => "f32".to_string(),
        _ => "String".to_string(),
    })
}

/// Extracts `<field>` when a repeater collection targets `state.<field>` with
/// a plain Rust identifier — the exact shape `app.rs` scaffolds as
/// `Signal<Vec<Item>>` and `ui.rs` reads via `.get().iter()`.
pub(super) fn state_repeater_field(collection: &str) -> Option<&str> {
    let field = collection.trim().strip_prefix("state.")?;
    is_simple_rust_ident(field).then_some(field)
}

/// Collects `state.<field>` repeaters across visible trees so `app.rs` can
/// scaffold compiling item structs and `Signal<Vec<Item>>` fields on `AppState`.
fn collect_repeater_scaffolds(project: &Project) -> Vec<RepeaterCollectionScaffold> {
    let mut order: Vec<String> = Vec::new();
    let mut fields_by_coll: HashMap<String, (String, BTreeMap<String, String>)> = HashMap::new();

    for screen in &project.screens {
        collect_repeater_scaffolds_node(project, &screen.root, &mut order, &mut fields_by_coll);
    }
    for comp in &project.components {
        collect_repeater_scaffolds_node(project, &comp.root, &mut order, &mut fields_by_coll);
    }

    let mut struct_dedup = Deduper::new();
    struct_dedup.unique("AppState");
    struct_dedup.unique("UiState");
    struct_dedup.unique("Screen");

    order
        .into_iter()
        .filter_map(|field_name| {
            let (item_var, field_map) = fields_by_coll.remove(&field_name)?;
            let stem = sanitize_variant(
                if item_var.trim().is_empty() || item_var.trim() == "item" {
                    &field_name
                } else {
                    item_var.trim()
                },
                "Item",
            );
            let struct_base = if stem.ends_with("Item") {
                stem
            } else {
                format!("{stem}Item")
            };
            let struct_name = struct_dedup.unique(&struct_base);
            let fields = field_map
                .into_iter()
                .map(|(name, ty)| RepeaterFieldScaffold { name, ty })
                .collect();
            Some(RepeaterCollectionScaffold {
                field_name,
                struct_name,
                fields,
            })
        })
        .collect()
}

fn collect_repeater_scaffolds_node(
    project: &Project,
    node: &WidgetNode,
    order: &mut Vec<String>,
    fields_by_coll: &mut HashMap<String, (String, BTreeMap<String, String>)>,
) {
    if node.hidden {
        return;
    }
    if let Some(rep) = &node.repeater
        && let Some(field_name) = state_repeater_field(&rep.collection)
    {
        if !fields_by_coll.contains_key(field_name) {
            order.push(field_name.to_string());
            fields_by_coll.insert(
                field_name.to_string(),
                (rep.item_var.clone(), BTreeMap::new()),
            );
        }
        if let Some((_, field_map)) = fields_by_coll.get_mut(field_name) {
            if let Some(key) = rep
                .key
                .as_deref()
                .map(str::trim)
                .filter(|k| is_simple_rust_ident(k))
            {
                let key_ty = infer_expr_type_from_sample(key, Some(rep))
                    .unwrap_or_else(|| "String".to_string());
                field_map.entry(key.to_string()).or_insert(key_ty);
            }
            for child in &node.children {
                if !child.hidden {
                    collect_template_item_fields(project, child, rep, field_map);
                }
            }
        }
    }
    for child in &node.children {
        collect_repeater_scaffolds_node(project, child, order, fields_by_coll);
    }
    for variant in node.states.values() {
        collect_repeater_scaffolds_node(project, variant, order, fields_by_coll);
    }
}

fn collect_template_item_fields(
    project: &Project,
    node: &WidgetNode,
    rep: &RepeaterBinding,
    field_map: &mut BTreeMap<String, String>,
) {
    if node.hidden {
        return;
    }
    let var_prefix = format!("{}.", rep.item_var.trim());
    for (prop, expr) in &node.bindings {
        if let Some(field) = expr.trim().strip_prefix(&var_prefix)
            && is_simple_rust_ident(field)
        {
            let ty = infer_bound_prop_rust_type(project, &node.widget, prop, expr, rep);
            field_map.entry(field.to_string()).or_insert(ty);
        }
    }
    for action in node.events.values() {
        if let EventAction::Handler { item_args, .. } = action {
            for arg in item_args {
                if let Some(field) = arg.trim().strip_prefix(&var_prefix)
                    && is_simple_rust_ident(field)
                {
                    let ty = infer_expr_type_from_sample(arg, Some(rep))
                        .unwrap_or_else(|| "String".to_string());
                    field_map.entry(field.to_string()).or_insert(ty);
                }
            }
        }
    }
    // Stop descending into a nested repeater's children (those belong to the inner item).
    if node.repeater.is_none() {
        for child in &node.children {
            collect_template_item_fields(project, child, rep, field_map);
        }
    }
    for variant in node.states.values() {
        collect_template_item_fields(project, variant, rep, field_map);
    }
}

fn infer_bound_prop_rust_type(
    project: &Project,
    widget: &Widget,
    prop: &str,
    expr: &str,
    rep: &RepeaterBinding,
) -> String {
    if let Widget::ComponentInstance { component_id, .. } = widget
        && let Some(def) = project.component_by_id(component_id)
        && let Some(prop_def) = def.props.iter().find(|p| p.name == prop)
    {
        return match prop_def.kind {
            ComponentPropKind::Bool { .. } => "bool".to_string(),
            ComponentPropKind::F32 { .. } => "f32".to_string(),
            ComponentPropKind::Color { .. } => "Color".to_string(),
            ComponentPropKind::String { .. }
            | ComponentPropKind::Icon { .. }
            | ComponentPropKind::Image { .. }
            | ComponentPropKind::Enum { .. } => "String".to_string(),
        };
    }
    match (widget, prop) {
        (Widget::Slider { .. }, "value") => "Signal<f32>".to_string(),
        (Widget::Toggle { .. }, "on") => "Signal<bool>".to_string(),
        (Widget::TextInput { .. } | Widget::TextArea { .. }, "value") => {
            "TextFieldState".to_string()
        }
        (Widget::NumberInput { .. }, "value") => "NumberInputState".to_string(),
        (Widget::DatePicker { .. }, "value") => "DatePickerState".to_string(),
        (Widget::Calendar { .. }, "value") => "CalendarState".to_string(),
        (Widget::Checkbox { .. }, "checked") | (Widget::Chip { .. }, "selected") => {
            "bool".to_string()
        }
        (Widget::Slider { .. }, "min" | "max" | "step")
        | (Widget::NumberInput { .. }, "min" | "max" | "step")
        | (Widget::ProgressBar { .. }, "value")
        | (Widget::Icon { .. } | Widget::IconButton { .. } | Widget::Spinner { .. }, "size") => {
            "f32".to_string()
        }
        (Widget::Custom { .. }, _) => {
            infer_expr_type_from_sample(expr, Some(rep)).unwrap_or_else(|| "String".to_string())
        }
        _ => "String".to_string(),
    }
}

pub(super) fn is_simple_rust_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&s)
}

/// Walks a visible widget subtree pre-order, collecting distinct `type_name`s
/// for `Widget::Custom` nodes that have no manifest in `custom_widgets` (§1.12).
fn collect_slot_names(
    node: &WidgetNode,
    custom_widgets: &CustomWidgetRegistry,
    ordered: &mut Vec<String>,
    seen: &mut HashSet<String>,
) {
    if node.hidden {
        return;
    }
    if let Widget::Custom { type_name, .. } = &node.widget
        && custom_widgets.get(type_name).is_none()
        && seen.insert(type_name.clone())
    {
        ordered.push(type_name.clone());
    }
    for child in &node.children {
        collect_slot_names(child, custom_widgets, ordered, seen);
    }
    for variant in node.states.values() {
        collect_slot_names(variant, custom_widgets, ordered, seen);
    }
}

/// Walks a visible widget subtree pre-order, allocating a unique PascalCase
/// state enum and variant set for every node that carries named states (§1.16).
fn collect_node_states(
    node: &WidgetNode,
    enum_dedup: &mut Deduper,
    out: &mut Vec<NodeStateIdent>,
    by_id: &mut HashMap<String, usize>,
) {
    if node.hidden {
        return;
    }
    if !node.states.is_empty() {
        let base_label = node.display_name();
        let pascal_base = sanitize_variant(base_label, "Node");
        let enum_base = if pascal_base.ends_with("State") {
            pascal_base.clone()
        } else {
            format!("{pascal_base}State")
        };
        let enum_name = enum_dedup.unique(&enum_base);
        let snake_base = to_snake(&pascal_base);
        let field_base = if snake_base.ends_with("_state") {
            snake_base
        } else if snake_base.is_empty() {
            "node_state".to_string()
        } else {
            format!("{snake_base}_state")
        };
        let mut variant_dedup = Deduper::new();
        variant_dedup.unique("Default");
        let variants: Vec<(String, String)> = node
            .states
            .keys()
            .map(|key| {
                let var = variant_dedup.unique(&sanitize_variant(key, "State"));
                (key.clone(), var)
            })
            .collect();
        by_id.insert(node.id.0.clone(), out.len());
        out.push(NodeStateIdent {
            node_id: node.id.0.clone(),
            node_label: base_label.to_string(),
            enum_name,
            field_base,
            variants,
        });
    }
    for child in &node.children {
        collect_node_states(child, enum_dedup, out, by_id);
    }
    for variant in node.states.values() {
        collect_node_states(variant, enum_dedup, out, by_id);
    }
}

/// Converts a display name to a PascalCase identifier, prefixing `fallback` if
/// the result is empty or starts with a digit, and suffixing `_` if it collides
/// with a Rust keyword.
fn sanitize_variant(name: &str, fallback: &str) -> String {
    let mut ident = to_pascal(name);
    if ident.is_empty() {
        ident = fallback.to_string();
    }
    if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        ident = format!("{fallback}{ident}");
    }
    if KEYWORDS.contains(&ident.as_str()) {
        ident.push('_');
    }
    ident
}

/// Converts an event name to a snake_case handler function identifier, prefixing
/// `handler_` if it is empty or starts with a digit, and suffixing `_` if it
/// collides with a Rust keyword (`match` → `match_`).
fn sanitize_handler(name: &str) -> String {
    let mut ident = to_snake(&to_pascal(name));
    if ident.is_empty() {
        ident = "handler".to_string();
    } else if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        ident = format!("handler_{ident}");
    }
    if KEYWORDS.contains(&ident.as_str()) {
        ident.push('_');
    }
    ident
}

/// Converts an arbitrary string to a PascalCase root.
///
/// Word boundaries are runs of ASCII alphanumerics; a lower/digit → upper
/// transition inside a run also splits (`orderHistory` → `Order`, `History`).
/// Each word is capitalized with the remainder lower-cased (`HOME` → `Home`).
/// Characters that are not ASCII alphanumerics are separators and are dropped;
/// an input with none yields an empty string for the caller to substitute.
fn to_pascal(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut prev_was_lower_or_digit = false;

    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if prev_was_lower_or_digit && ch.is_ascii_uppercase() && !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            current.push(ch);
            prev_was_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_was_lower_or_digit = false;
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    let mut out = String::new();
    for word in words {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            for c in chars {
                out.extend(c.to_lowercase());
            }
        }
    }
    out
}

/// Converts a PascalCase identifier to snake_case by inserting `_` before each
/// non-initial uppercase letter and lower-casing. Because [`to_pascal`] only
/// capitalizes word starts, this round-trips word boundaries cleanly
/// (`OrderHistory` → `order_history`).
fn to_snake(pascal: &str) -> String {
    let mut out = String::with_capacity(pascal.len());
    for (i, ch) in pascal.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i != 0 {
                out.push('_');
            }
            out.extend(ch.to_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Converts a display name to a snake_case field identifier for the generated
/// `UiState`, following the same rules as a handler name.
pub(super) fn field_ident(name: &str) -> String {
    let mut ident = to_snake(&to_pascal(name));
    if ident.is_empty() {
        ident = "field".to_string();
    } else if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        ident = format!("field_{ident}");
    }
    if KEYWORDS.contains(&ident.as_str()) {
        ident.push('_');
    }
    ident
}

/// Cargo/Windows-reserved package names that Cargo rejects even though they are
/// not Rust keywords.
const RESERVED_CRATE_NAMES: &[&str] = &[
    "test", "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7",
    "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Converts a project display name to a valid kebab-case Cargo crate and binary
/// name (`"Order History"` → `"order-history"`, empty → `"lumina-app"`).
///
/// Reuses [`to_pascal`] and [`to_snake`] so word boundaries match the rest of
/// the code generator. Guarantees a leading ASCII letter and avoids Rust
/// keywords and Windows/Cargo-reserved package names.
pub fn crate_slug(name: &str) -> String {
    let snake = to_snake(&to_pascal(name));
    if snake.is_empty() {
        return "lumina-app".to_string();
    }
    let slug = snake.replace('_', "-");
    if slug.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return format!("lumina-{slug}");
    }
    if KEYWORDS.contains(&snake.as_str()) || RESERVED_CRATE_NAMES.contains(&slug.as_str()) {
        return format!("{slug}-app");
    }
    slug
}

/// Hands out unique identifiers: returns the requested base if free, otherwise
/// appends the smallest numeric suffix that is (`base2`, `base3`, …, design §9).
pub(super) struct Deduper {
    used: HashSet<String>,
}

impl Deduper {
    pub(super) fn new() -> Self {
        Self {
            used: HashSet::new(),
        }
    }

    pub(super) fn unique(&mut self, base: &str) -> String {
        if self.used.insert(base.to_string()) {
            return base.to_string();
        }
        let mut n = 2u32;
        loop {
            let candidate = format!("{base}{n}");
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
            n += 1;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{Screen, Widget, WidgetNode};

    #[test]
    fn pascal_handles_separators_and_case() {
        assert_eq!(to_pascal("home"), "Home");
        assert_eq!(to_pascal("Order History"), "OrderHistory");
        assert_eq!(to_pascal("order-history"), "OrderHistory");
        assert_eq!(to_pascal("order_history"), "OrderHistory");
        assert_eq!(to_pascal("orderHistory"), "OrderHistory");
        assert_eq!(to_pascal("HOME"), "Home");
        assert_eq!(to_pascal("OrderHistory"), "OrderHistory", "idempotent");
    }

    #[test]
    fn pascal_empty_for_no_usable_chars() {
        assert_eq!(to_pascal(""), "");
        assert_eq!(to_pascal("   "), "");
        assert_eq!(to_pascal("日本"), "", "non-ascii dropped");
    }

    #[test]
    fn snake_round_trips_word_boundaries() {
        assert_eq!(to_snake("Home"), "home");
        assert_eq!(to_snake("OrderHistory"), "order_history");
        assert_eq!(to_snake("Home2"), "home2");
    }

    #[test]
    fn sanitize_variant_prefixes_leading_digit() {
        assert_eq!(sanitize_variant("2nd Screen", "Screen"), "Screen2ndScreen");
        assert_eq!(sanitize_variant("3", "Msg"), "Msg3");
    }

    #[test]
    fn sanitize_variant_falls_back_when_empty() {
        assert_eq!(sanitize_variant("", "Screen"), "Screen");
        assert_eq!(sanitize_variant("---", "Msg"), "Msg");
    }

    #[test]
    fn sanitize_variant_guards_keywords() {
        // PascalCase("self") == "Self", which is itself the keyword → suffixed.
        assert_eq!(sanitize_variant("self", "Screen"), "Self_");
        assert_eq!(sanitize_variant("Self", "Screen"), "Self_");
        assert_eq!(
            sanitize_variant("match", "Screen"),
            "Match",
            "not a keyword"
        );
    }

    #[test]
    fn sanitize_handler_produces_snake_idents() {
        assert_eq!(sanitize_handler("Saved"), "saved");
        assert_eq!(sanitize_handler("Logged Out"), "logged_out");
        assert_eq!(sanitize_handler("save-now"), "save_now");
        // snake_case "match" *is* a keyword (unlike PascalCase "Match").
        assert_eq!(sanitize_handler("match"), "match_");
        assert_eq!(sanitize_handler("2nd alarm"), "handler_2nd_alarm");
        assert_eq!(sanitize_handler("---"), "handler");
    }

    #[test]
    fn deduper_appends_numeric_suffixes() {
        let mut d = Deduper::new();
        assert_eq!(d.unique("Home"), "Home");
        assert_eq!(d.unique("Home"), "Home2");
        assert_eq!(d.unique("Home"), "Home3");
        assert_eq!(d.unique("Settings"), "Settings");
    }

    fn screen_with_event(name: &str, event: &str, action: EventAction) -> Screen {
        let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        let mut child = WidgetNode::new(Widget::Button {
            text: "x".to_string(),
            variant: Default::default(),
            icon: None,
        });
        child.events.insert(event.to_string(), action);
        root.children.push(child);
        let mut s = Screen::new(name);
        s.root = root;
        s
    }

    #[test]
    fn build_maps_screens_and_handlers() {
        let mut project = Project::new("Test");
        project.screens = vec![
            {
                let mut s = screen_with_event("Home", "on_click", EventAction::handler("Saved"));
                s.is_start = true;
                s
            },
            screen_with_event(
                "Order History",
                "on_click",
                EventAction::handler("Refreshed"),
            ),
        ];

        let map = IdentMap::build(&project);

        assert_eq!(map.screens()[0].variant, "Home");
        assert_eq!(map.screens()[0].view_fn, "home_view");
        assert!(map.screens()[0].is_start);
        assert_eq!(map.screens()[1].variant, "OrderHistory");
        assert_eq!(map.screens()[1].view_fn, "order_history_view");

        assert_eq!(map.route_variant("Home"), Some("Home"));
        assert_eq!(map.route_variant("Order History"), Some("OrderHistory"));
        assert_eq!(map.route_variant("Ghost"), None);

        assert_eq!(map.handler_fn("Saved"), Some("saved"));
        assert_eq!(map.handler_fn("Refreshed"), Some("refreshed"));
        assert_eq!(map.start().unwrap().variant, "Home");
    }

    #[test]
    fn duplicate_screen_names_dedupe_variants() {
        let mut project = Project::new("Test");
        project.screens = vec![Screen::new("Home"), Screen::new("Home")];
        let map = IdentMap::build(&project);
        assert_eq!(map.screens()[0].variant, "Home");
        assert_eq!(map.screens()[1].variant, "Home2");
        assert_eq!(map.screens()[1].view_fn, "home2_view");
    }

    #[test]
    fn handler_fns_dedupe_on_collision() {
        // Two distinct names that sanitize to the same handler fn.
        let mut project = Project::new("Test");
        project.screens = vec![{
            let mut root = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
            for (i, name) in ["Save Now", "save-now"].iter().enumerate() {
                let mut child = WidgetNode::new(Widget::Button {
                    text: i.to_string(),
                    variant: Default::default(),
                    icon: None,
                });
                child
                    .events
                    .insert("on_click".to_string(), EventAction::handler(name));
                root.children.push(child);
            }
            let mut s = Screen::new("Main");
            s.root = root;
            s
        }];
        let map = IdentMap::build(&project);
        assert_eq!(map.handler_fn("Save Now"), Some("save_now"));
        assert_eq!(map.handler_fn("save-now"), Some("save_now2"));
    }

    #[test]
    fn crate_slug_produces_valid_kebab_package_names() {
        assert_eq!(crate_slug("Order History"), "order-history");
        assert_eq!(crate_slug("Demo App"), "demo-app");
        assert_eq!(crate_slug("Minimal"), "minimal");
        assert_eq!(crate_slug("orderHistory"), "order-history");
        assert_eq!(crate_slug("My_CoolApp2"), "my-cool-app2");
        assert_eq!(crate_slug(""), "lumina-app");
        assert_eq!(crate_slug("   ---   "), "lumina-app");
        assert_eq!(crate_slug("日本"), "lumina-app");
        assert_eq!(crate_slug("2nd App"), "lumina-2nd-app");
        assert_eq!(crate_slug("match"), "match-app");
        assert_eq!(crate_slug("self"), "self-app");
        assert_eq!(crate_slug("test"), "test-app");
        assert_eq!(crate_slug("CON"), "con-app");
    }
}
