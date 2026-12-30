//! Reusable component definitions, typed props, exposed events, and instance expansion.
//!
//! A [`ComponentDef`] lives on [`Project::components`] and holds a master [`WidgetNode`]
//! subtree alongside its public interface: typed [`ComponentPropDef`] parameters,
//! [`ComponentEventDef`] callbacks, and an optional [`Widget::ComponentSlot`] for child
//! content. [`Widget::ComponentInstance`] nodes reference a definition by its stable
//! [`ComponentId`] so renaming a component never invalidates instances.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use super::{
    ColorValue, EventAction, NodeId, NodeStyle, Project, Widget, WidgetNode,
    json_value_to_display_string, resolve_binding_value,
};

// =============================================================================
// Constants & Identity
// =============================================================================

/// Default artboard width (logical px) when editing a component in isolation.
pub const DEFAULT_COMPONENT_WIDTH: f32 = 400.0;

/// Default artboard height (logical px) when editing a component in isolation.
pub const DEFAULT_COMPONENT_HEIGHT: f32 = 300.0;

/// Hard expansion depth cap guarding canvas, preview, and materialization against
/// runaway recursion (validation also forbids cycles statically).
pub const MAX_COMPONENT_NESTING_DEPTH: usize = 32;

fn default_component_width() -> f32 {
    DEFAULT_COMPONENT_WIDTH
}

fn default_component_height() -> f32 {
    DEFAULT_COMPONENT_HEIGHT
}

/// Stable unique identifier for a [`ComponentDef`], generated as a UUID v4.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ComponentId(pub String);

impl ComponentId {
    /// Generates a new unique component ID.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }
}

impl Default for ComponentId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for ComponentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ComponentId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for ComponentId {
    fn from(s: String) -> Self {
        Self(s)
    }
}

impl From<&str> for ComponentId {
    fn from(s: &str) -> Self {
        Self(s.to_string())
    }
}

// =============================================================================
// Typed Props & Values
// =============================================================================

/// Type and default configuration for a parameter exposed by a [`ComponentDef`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ComponentPropKind {
    /// Plain text string (`&str` in exported Rust).
    String {
        #[serde(default)]
        default: String,
    },
    /// Boolean flag (`bool` in exported Rust). Also drives conditional `"visible"` bindings.
    Bool {
        #[serde(default)]
        default: bool,
    },
    /// Numeric value (`f32` in exported Rust) with optional inspector bounds.
    F32 {
        #[serde(default)]
        default: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
    },
    /// Color value — hex literal or design token name (`Color` in exported Rust).
    Color {
        #[serde(default = "default_prop_color")]
        default: ColorValue,
    },
    /// Icon identifier from bundled or project icon sets (`&str` in exported Rust).
    Icon {
        #[serde(default)]
        default: String,
    },
    /// Project image asset path (`&str` in exported Rust).
    Image {
        #[serde(default)]
        default: String,
    },
    /// Constrained string choice from a declared list of options (`&str` in exported Rust).
    Enum {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
}

fn default_prop_color() -> ColorValue {
    ColorValue::token("primary")
}

impl ComponentPropKind {
    /// Short human-readable type label shown in the Inspector and prop editor.
    pub const fn type_label(&self) -> &'static str {
        match self {
            Self::String { .. } => "Text",
            Self::Bool { .. } => "Bool",
            Self::F32 { .. } => "Number",
            Self::Color { .. } => "Color",
            Self::Icon { .. } => "Icon",
            Self::Image { .. } => "Image",
            Self::Enum { .. } => "Enum",
        }
    }

    /// All selectable prop type labels in Inspector picker order.
    pub const TYPE_LABELS: &'static [&'static str] =
        &["Text", "Bool", "Number", "Color", "Icon", "Image", "Enum"];

    /// Index into [`Self::TYPE_LABELS`].
    pub const fn type_index(&self) -> usize {
        match self {
            Self::String { .. } => 0,
            Self::Bool { .. } => 1,
            Self::F32 { .. } => 2,
            Self::Color { .. } => 3,
            Self::Icon { .. } => 4,
            Self::Image { .. } => 5,
            Self::Enum { .. } => 6,
        }
    }

    /// Creates a default `ComponentPropKind` for an index into [`Self::TYPE_LABELS`].
    pub fn default_for_type_index(idx: usize) -> Self {
        match idx {
            1 => Self::Bool { default: false },
            2 => Self::F32 {
                default: 0.0,
                min: None,
                max: None,
                step: None,
            },
            3 => Self::Color {
                default: default_prop_color(),
            },
            4 => Self::Icon {
                default: "star".to_string(),
            },
            5 => Self::Image {
                default: String::new(),
            },
            6 => Self::Enum {
                options: vec!["Option 1".to_string(), "Option 2".to_string()],
                default: Some("Option 1".to_string()),
            },
            _ => Self::String {
                default: String::new(),
            },
        }
    }

    /// Returns the default [`ComponentPropValue`] for this prop kind.
    pub fn default_value(&self) -> ComponentPropValue {
        match self {
            Self::String { default } | Self::Icon { default } | Self::Image { default } => {
                ComponentPropValue::String(default.clone())
            }
            Self::Bool { default } => ComponentPropValue::Bool(*default),
            Self::F32 { default, .. } => ComponentPropValue::F32(*default),
            Self::Color { default } => ComponentPropValue::String(default.0.clone()),
            Self::Enum { options, default } => {
                let val = default
                    .as_deref()
                    .filter(|d| options.is_empty() || options.iter().any(|o| o == d))
                    .or_else(|| options.first().map(String::as_str))
                    .unwrap_or("");
                ComponentPropValue::String(val.to_string())
            }
        }
    }

    /// Returns `true` when `val` has a compatible runtime representation for this kind.
    pub fn accepts(&self, val: &ComponentPropValue) -> bool {
        match (self, val) {
            (
                Self::String { .. }
                | Self::Color { .. }
                | Self::Icon { .. }
                | Self::Image { .. }
                | Self::Enum { .. },
                ComponentPropValue::String(_),
            ) => true,
            (Self::Bool { .. }, ComponentPropValue::Bool(_)) => true,
            (Self::F32 { .. }, ComponentPropValue::F32(v)) => v.is_finite(),
            _ => false,
        }
    }
}

/// A concrete prop value stored in [`Widget::ComponentInstance::overrides`].
///
/// Untagged JSON serialization stays compact (`"Revenue"`, `true`, `0.75`) because
/// JSON booleans, numbers, and strings are mutually disjoint types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ComponentPropValue {
    Bool(bool),
    F32(f32),
    String(String),
}

impl ComponentPropValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Self::F32(v) if v.is_finite() => Some(*v),
            _ => None,
        }
    }

    /// Formats any variant as display text (for binding a numeric/bool prop onto a label).
    pub fn to_display_string(&self) -> String {
        match self {
            Self::String(s) => s.clone(),
            Self::Bool(b) => b.to_string(),
            Self::F32(v) => {
                if v.fract() == 0.0 && v.abs() < 1e9 {
                    format!("{}", *v as i64)
                } else {
                    format!("{v}")
                }
            }
        }
    }

    /// Converts a JSON value (e.g. from repeater `sample_data`) to a typed value matching `kind`.
    pub fn from_json_for_kind(val: &serde_json::Value, kind: &ComponentPropKind) -> Option<Self> {
        match kind {
            ComponentPropKind::Bool { .. } => val.as_bool().map(Self::Bool),
            ComponentPropKind::F32 { .. } => {
                let v = val.as_f64()? as f32;
                v.is_finite().then_some(Self::F32(v))
            }
            ComponentPropKind::String { .. }
            | ComponentPropKind::Color { .. }
            | ComponentPropKind::Icon { .. }
            | ComponentPropKind::Image { .. }
            | ComponentPropKind::Enum { .. } => json_value_to_display_string(val).map(Self::String),
        }
    }
}

/// One typed parameter declared on a [`ComponentDef`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentPropDef {
    /// Valid ASCII Rust identifier (e.g. `"title"`, `"show_badge"`).
    pub name: String,
    /// Parameter type and default value.
    #[serde(flatten)]
    pub kind: ComponentPropKind,
}

impl ComponentPropDef {
    pub fn string(name: impl Into<String>, default: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::String {
                default: default.into(),
            },
        }
    }

    pub fn bool(name: impl Into<String>, default: bool) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::Bool { default },
        }
    }

    pub fn f32(name: impl Into<String>, default: f32) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::F32 {
                default,
                min: None,
                max: None,
                step: None,
            },
        }
    }

    pub fn color(name: impl Into<String>, default: ColorValue) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::Color { default },
        }
    }

    pub fn icon(name: impl Into<String>, default: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::Icon {
                default: default.into(),
            },
        }
    }

    pub fn image(name: impl Into<String>, default: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::Image {
                default: default.into(),
            },
        }
    }

    pub fn enum_prop(
        name: impl Into<String>,
        options: Vec<String>,
        default: Option<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind: ComponentPropKind::Enum { options, default },
        }
    }
}

/// One exposed callback event declared on a [`ComponentDef`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentEventDef {
    /// Valid ASCII Rust identifier (e.g. `"on_action"`, `"on_delete"`).
    pub name: String,
}

impl ComponentEventDef {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

// =============================================================================
// Component Definition
// =============================================================================

/// A reusable UI component definition stored at the project level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentDef {
    /// Stable UUID referenced by [`Widget::ComponentInstance::component_id`].
    pub id: ComponentId,
    /// Human-readable display name (e.g. `"Stat Card"`). Also drives the
    /// exported Rust function name (`stat_card`).
    pub name: String,
    /// Optional documentation string shown in the Palette tooltip and emitted
    /// as a Rust doc comment on export.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Artboard preview width (logical px) when editing this component in isolation.
    #[serde(default = "default_component_width")]
    pub width: f32,
    /// Artboard preview height (logical px) when editing this component in isolation.
    #[serde(default = "default_component_height")]
    pub height: f32,
    /// Declared typed parameters that instances may override or bind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<ComponentPropDef>,
    /// Declared exposed events that instances may wire to actions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ComponentEventDef>,
    /// Master widget tree.
    pub root: WidgetNode,
}

impl ComponentDef {
    /// Creates a new empty component with a default `VStack` root.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: ComponentId::new(),
            name: name.into(),
            description: String::new(),
            width: DEFAULT_COMPONENT_WIDTH,
            height: DEFAULT_COMPONENT_HEIGHT,
            props: Vec::new(),
            events: Vec::new(),
            root: WidgetNode::new(Widget::VStack { gap: Some(8.0) }),
        }
    }

    /// Creates a component wrapping an existing widget subtree (used by "Create Component").
    pub fn from_root(name: impl Into<String>, root: WidgetNode) -> Self {
        Self {
            id: ComponentId::new(),
            name: name.into(),
            description: String::new(),
            width: DEFAULT_COMPONENT_WIDTH,
            height: DEFAULT_COMPONENT_HEIGHT,
            props: Vec::new(),
            events: Vec::new(),
            root,
        }
    }

    /// Returns `true` if this component's master tree contains a [`Widget::ComponentSlot`].
    pub fn has_slot(&self) -> bool {
        component_contains_slot(&self.root)
    }

    /// Looks up a declared prop by name.
    pub fn prop(&self, name: &str) -> Option<&ComponentPropDef> {
        self.props.iter().find(|p| p.name == name)
    }

    /// Looks up a declared event by name.
    pub fn event(&self, name: &str) -> Option<&ComponentEventDef> {
        self.events.iter().find(|e| e.name == name)
    }

    /// Returns a fresh [`WidgetNode`] instantiating this component with default prop values.
    pub fn instantiate(&self) -> WidgetNode {
        WidgetNode::new(Widget::ComponentInstance {
            component_id: self.id.clone(),
            overrides: BTreeMap::new(),
        })
    }

    /// Returns the union of declared events and any `EventAction::ComponentEvent` names
    /// wired inside `self.root`, in deterministic order without duplicates.
    pub fn all_exposed_event_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        for ev in &self.events {
            if !ev.name.trim().is_empty() && seen.insert(ev.name.clone()) {
                names.push(ev.name.clone());
            }
        }
        collect_component_event_names(&self.root, &mut seen, &mut names);
        names
    }
}

fn collect_component_event_names(
    node: &WidgetNode,
    seen: &mut HashSet<String>,
    out: &mut Vec<String>,
) {
    for action in node.events.values() {
        if let EventAction::ComponentEvent { name } = action
            && !name.trim().is_empty()
            && seen.insert(name.clone())
        {
            out.push(name.clone());
        }
    }
    for child in &node.children {
        collect_component_event_names(child, seen, out);
    }
    for variant in node.states.values() {
        collect_component_event_names(variant, seen, out);
    }
}

// =============================================================================
// Identifier Validation & Prop Binding Parsing
// =============================================================================

/// Rust 2024 strict & reserved keywords disallowed as prop/event identifiers.
const COMPONENT_IDENT_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "abstract", "become", "box", "do", "final", "gen",
    "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
];

/// Validates a component prop or event identifier (ASCII Rust ident, non-keyword).
pub fn validate_component_ident(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("name cannot be empty");
    }
    if name == "_" {
        return Err("name cannot be `_`");
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("name cannot be empty");
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err("name must start with an ASCII letter or `_`");
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("name may only contain ASCII letters, digits, and `_`");
    }
    if COMPONENT_IDENT_KEYWORDS.contains(&name) {
        return Err("name cannot be a Rust keyword");
    }
    Ok(())
}

/// Converts an arbitrary user label into a clean snake_case component prop/event identifier.
pub fn sanitize_component_ident(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && !out.is_empty() && !prev_underscore {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !out.is_empty() && !prev_underscore {
            out.push('_');
            prev_underscore = true;
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    let mut candidate = if trimmed.is_empty() {
        fallback.to_string()
    } else if trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("_{trimmed}")
    } else {
        trimmed
    };
    if COMPONENT_IDENT_KEYWORDS.contains(&candidate.as_str()) || candidate == "_" {
        candidate.push_str("_prop");
    }
    candidate
}

/// Prefix used in `WidgetNode::bindings` to reference a component prop (`"props.<name>"`).
pub const PROP_BINDING_PREFIX: &str = "props.";

/// Extracts `<name>` from a component prop binding expression `"props.<name>"`.
pub fn parse_prop_binding(expr: &str) -> Option<&str> {
    let trimmed = expr.trim();
    let rest = trimmed.strip_prefix(PROP_BINDING_PREFIX)?;
    let name = rest.trim();
    if name.is_empty() || name.contains('.') {
        None
    } else {
        Some(name)
    }
}

/// Formats a component prop name as a binding expression (`"props.<name>"`).
pub fn format_prop_binding(prop_name: &str) -> String {
    format!("{PROP_BINDING_PREFIX}{prop_name}")
}

// =============================================================================
// Slot & Graph Analysis
// =============================================================================

/// Returns `true` if `node` or any descendant (including state variants) is a [`Widget::ComponentSlot`].
pub fn component_contains_slot(node: &WidgetNode) -> bool {
    count_component_slots(node) > 0
}

/// Counts [`Widget::ComponentSlot`] nodes in `node` and its descendants (including state variants).
pub fn count_component_slots(node: &WidgetNode) -> usize {
    let mut count = usize::from(matches!(node.widget, Widget::ComponentSlot));
    for child in &node.children {
        count += count_component_slots(child);
    }
    for variant in node.states.values() {
        count += count_component_slots(variant);
    }
    count
}

/// Collects every `ComponentId` referenced by [`Widget::ComponentInstance`] nodes in `node`'s subtree.
pub fn collect_component_refs(node: &WidgetNode, out: &mut Vec<ComponentId>) {
    if let Widget::ComponentInstance { component_id, .. } = &node.widget {
        out.push(component_id.clone());
    }
    for child in &node.children {
        collect_component_refs(child, out);
    }
    for variant in node.states.values() {
        collect_component_refs(variant, out);
    }
}

/// Checks whether `components` form a valid DAG. Returns the display-name path of the first
/// cycle discovered (e.g. `["Card", "Header", "Card"]`), or `None` when acyclic.
pub fn detect_component_cycle(components: &[ComponentDef]) -> Option<Vec<String>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Color {
        White,
        Gray,
        Black,
    }

    let index_by_id: HashMap<&str, usize> = components
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.0.as_str(), i))
        .collect();

    let mut adj: Vec<Vec<usize>> = Vec::with_capacity(components.len());
    for comp in components {
        let mut refs = Vec::new();
        collect_component_refs(&comp.root, &mut refs);
        let mut edges = Vec::new();
        for cid in refs {
            if let Some(&target_idx) = index_by_id.get(cid.0.as_str()) {
                edges.push(target_idx);
            }
        }
        adj.push(edges);
    }

    let mut colors = vec![Color::White; components.len()];
    let mut stack: Vec<usize> = Vec::new();

    fn dfs(
        u: usize,
        adj: &[Vec<usize>],
        colors: &mut [Color],
        stack: &mut Vec<usize>,
        components: &[ComponentDef],
    ) -> Option<Vec<String>> {
        colors[u] = Color::Gray;
        stack.push(u);
        for &v in &adj[u] {
            match colors[v] {
                Color::Gray => {
                    if let Some(pos) = stack.iter().position(|&idx| idx == v) {
                        let mut cycle: Vec<String> = stack[pos..]
                            .iter()
                            .map(|&idx| components[idx].name.clone())
                            .collect();
                        cycle.push(components[v].name.clone());
                        return Some(cycle);
                    }
                }
                Color::White => {
                    if let Some(cycle) = dfs(v, adj, colors, stack, components) {
                        return Some(cycle);
                    }
                }
                Color::Black => {}
            }
        }
        stack.pop();
        colors[u] = Color::Black;
        None
    }

    for i in 0..components.len() {
        if colors[i] == Color::White
            && let Some(cycle) = dfs(i, &adj, &mut colors, &mut stack, components)
        {
            return Some(cycle);
        }
    }
    None
}

/// Computes the expanded preview widget count for each component definition (DAG bottom-up).
///
/// Used by `validation.rs` to enforce `MAX_PREVIEW_WIDGETS` across nested components and repeaters.
/// Assumes `components` is acyclic; if a cycle is present, recursive back-edges contribute `1`.
pub fn component_expanded_widget_counts(
    components: &[ComponentDef],
) -> HashMap<ComponentId, usize> {
    let by_id: HashMap<&str, &ComponentDef> =
        components.iter().map(|c| (c.id.0.as_str(), c)).collect();
    let mut memo: HashMap<ComponentId, usize> = HashMap::new();
    let mut active: HashSet<String> = HashSet::new();

    fn count_node(
        node: &WidgetNode,
        by_id: &HashMap<&str, &ComponentDef>,
        memo: &mut HashMap<ComponentId, usize>,
        active: &mut HashSet<String>,
    ) -> usize {
        let mut total: usize = 1;
        if let Widget::ComponentInstance { component_id, .. } = &node.widget {
            let sub = count_component(component_id, by_id, memo, active);
            total = total.saturating_add(sub);
        }
        let mult = node.repeater.as_ref().map_or(1, |r| r.preview_len().max(1));
        for child in &node.children {
            let child_count = count_node(child, by_id, memo, active);
            total = total.saturating_add(child_count.saturating_mul(mult));
        }
        for variant in node.states.values() {
            total = total.saturating_add(count_node(variant, by_id, memo, active));
        }
        total
    }

    fn count_component(
        id: &ComponentId,
        by_id: &HashMap<&str, &ComponentDef>,
        memo: &mut HashMap<ComponentId, usize>,
        active: &mut HashSet<String>,
    ) -> usize {
        if let Some(&cached) = memo.get(id) {
            return cached;
        }
        let Some(def) = by_id.get(id.0.as_str()) else {
            return 1;
        };
        if !active.insert(id.0.clone()) {
            return 1;
        }
        let count = count_node(&def.root, by_id, memo, active);
        active.remove(&id.0);
        memo.insert(id.clone(), count);
        count
    }

    for comp in components {
        let _ = count_component(&comp.id, &by_id, &mut memo, &mut active);
    }
    memo
}

// =============================================================================
// Prop Resolution & Instance Materialization
// =============================================================================

/// Computes the effective prop values for `instance` against `def`, layering:
/// 1. `def.props` defaults
/// 2. `instance.overrides` (matching declared prop kinds)
/// 3. `instance.bindings` resolved from `outer_props` (`props.*`) or `repeater_ctx` (`item.*`)
pub fn resolve_instance_props(
    def: &ComponentDef,
    instance: &WidgetNode,
    outer_props: Option<&BTreeMap<String, ComponentPropValue>>,
    repeater_ctx: Option<(&str, Option<&serde_json::Value>, usize)>,
) -> BTreeMap<String, ComponentPropValue> {
    let overrides = match &instance.widget {
        Widget::ComponentInstance { overrides, .. } => Some(overrides),
        _ => None,
    };

    let mut resolved = BTreeMap::new();
    for prop in &def.props {
        let mut val = prop.kind.default_value();
        if let Some(ov) = overrides.and_then(|map| map.get(&prop.name))
            && prop.kind.accepts(ov)
        {
            val = ov.clone();
        }
        if let Some(expr) = instance.bindings.get(&prop.name) {
            let trimmed = expr.trim();
            if !trimmed.is_empty() {
                if let Some(outer_name) = parse_prop_binding(trimmed) {
                    if let Some(outer_val) = outer_props.and_then(|m| m.get(outer_name))
                        && prop.kind.accepts(outer_val)
                    {
                        val = outer_val.clone();
                    }
                } else if let Some((item_var, sample, copy_index)) = repeater_ctx {
                    if let Some(sample_val) = sample {
                        if let Some(raw) = resolve_binding_value(trimmed, item_var, sample_val)
                            && let Some(converted) =
                                ComponentPropValue::from_json_for_kind(raw, &prop.kind)
                        {
                            val = converted;
                        }
                    } else if matches!(prop.kind, ComponentPropKind::String { .. }) {
                        let leaf = trimmed.rsplit('.').next().unwrap_or("Item").trim();
                        let n = copy_index + 1;
                        let prefix = if leaf.is_empty() {
                            "Item".to_string()
                        } else {
                            let mut chars = leaf.chars();
                            match chars.next() {
                                Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                                None => "Item".to_string(),
                            }
                        };
                        val = ComponentPropValue::String(format!("{prefix} {n}"));
                    }
                }
            }
        }
        resolved.insert(prop.name.clone(), val);
    }
    resolved
}

/// Applies `props.*` bindings on `node` against `props`, returning:
/// - `visible`: `false` when `bindings["visible"]` resolves to `Bool(false)`
/// - `widget`: `Some(resolved_widget)` if any widget property was updated
/// - `style`: `Some(resolved_style)` if any `style.*` property was updated
pub fn apply_prop_bindings(
    node: &WidgetNode,
    props: &BTreeMap<String, ComponentPropValue>,
) -> (bool, Option<Widget>, Option<NodeStyle>) {
    if node.bindings.is_empty() || props.is_empty() {
        return (true, None, None);
    }

    let lookup = |key: &str| -> Option<&ComponentPropValue> {
        let expr = node.bindings.get(key)?;
        let prop_name = parse_prop_binding(expr)?;
        props.get(prop_name)
    };

    if let Some(vis) = lookup("visible").and_then(ComponentPropValue::as_bool)
        && !vis
    {
        return (false, None, None);
    }

    let lookup_str =
        |key: &str| -> Option<String> { lookup(key).map(ComponentPropValue::to_display_string) };
    let lookup_f32 =
        |key: &str| -> Option<f32> { lookup(key).and_then(ComponentPropValue::as_f32) };
    let lookup_bool =
        |key: &str| -> Option<bool> { lookup(key).and_then(ComponentPropValue::as_bool) };

    let mut widget_mut: Option<Widget> = None;
    macro_rules! ensure_widget {
        () => {
            widget_mut.get_or_insert_with(|| node.widget.clone())
        };
    }

    match &node.widget {
        Widget::Label { .. } | Widget::RichLabel { .. } => {
            if let Some(s) = lookup_str("text") {
                match ensure_widget!() {
                    Widget::Label { text } | Widget::RichLabel { text } => *text = s,
                    _ => {}
                }
            }
        }
        Widget::Button { .. } => {
            if let Some(s) = lookup_str("text")
                && let Widget::Button { text, .. } = ensure_widget!()
            {
                *text = s;
            }
            if let Some(s) = lookup_str("icon")
                && let Widget::Button { icon, .. } = ensure_widget!()
            {
                *icon = if s.is_empty() { None } else { Some(s) };
            }
        }
        Widget::Checkbox { .. } => {
            if let Some(s) = lookup_str("label")
                && let Widget::Checkbox { label, .. } = ensure_widget!()
            {
                *label = s;
            }
            if let Some(b) = lookup_bool("checked")
                && let Widget::Checkbox { checked, .. } = ensure_widget!()
            {
                *checked = b;
            }
        }
        Widget::Toggle { .. } => {
            if let Some(s) = lookup_str("label")
                && let Widget::Toggle { label, .. } = ensure_widget!()
            {
                *label = s;
            }
            if let Some(b) = lookup_bool("on")
                && let Widget::Toggle { on, .. } = ensure_widget!()
            {
                *on = b;
            }
        }
        Widget::Slider { .. } => {
            if let Some(v) = lookup_f32("min")
                && let Widget::Slider { min, .. } = ensure_widget!()
            {
                *min = v;
            }
            if let Some(v) = lookup_f32("max")
                && let Widget::Slider { max, .. } = ensure_widget!()
            {
                *max = v;
            }
            if let Some(v) = lookup_f32("value")
                && let Widget::Slider { value, .. } = ensure_widget!()
            {
                *value = v;
            }
            if let Some(v) = lookup_f32("step")
                && let Widget::Slider { step, .. } = ensure_widget!()
            {
                *step = Some(v);
            }
        }
        Widget::TextInput { .. } | Widget::TextArea { .. } => {
            if let Some(s) = lookup_str("value") {
                match ensure_widget!() {
                    Widget::TextInput { value, .. } | Widget::TextArea { value, .. } => *value = s,
                    _ => {}
                }
            }
            if let Some(s) = lookup_str("placeholder") {
                match ensure_widget!() {
                    Widget::TextInput { placeholder, .. }
                    | Widget::TextArea { placeholder, .. } => *placeholder = s,
                    _ => {}
                }
            }
        }
        Widget::NumberInput { .. } => {
            if let Some(v) = lookup_f32("value")
                && let Widget::NumberInput { value, .. } = ensure_widget!()
            {
                *value = v;
            }
            if let Some(v) = lookup_f32("min")
                && let Widget::NumberInput { min, .. } = ensure_widget!()
            {
                *min = Some(v);
            }
            if let Some(v) = lookup_f32("max")
                && let Widget::NumberInput { max, .. } = ensure_widget!()
            {
                *max = Some(v);
            }
            if let Some(v) = lookup_f32("step")
                && let Widget::NumberInput { step, .. } = ensure_widget!()
            {
                *step = Some(v);
            }
        }
        Widget::Select { .. } => {
            if let Some(s) = lookup_str("placeholder")
                && let Widget::Select { placeholder, .. } = ensure_widget!()
            {
                *placeholder = s;
            }
        }
        Widget::Combobox { .. } => {
            if let Some(s) = lookup_str("placeholder")
                && let Widget::Combobox { placeholder, .. } = ensure_widget!()
            {
                *placeholder = s;
            }
        }
        Widget::ProgressBar { .. } => {
            if let Some(v) = lookup_f32("value")
                && let Widget::ProgressBar { value, .. } = ensure_widget!()
            {
                *value = v;
            }
            if let Some(s) = lookup_str("label")
                && let Widget::ProgressBar { label, .. } = ensure_widget!()
            {
                *label = if s.is_empty() { None } else { Some(s) };
            }
        }
        Widget::Badge { .. } => {
            if let Some(s) = lookup_str("text")
                && let Widget::Badge { text, .. } = ensure_widget!()
            {
                *text = s;
            }
        }
        Widget::Chip { .. } => {
            if let Some(s) = lookup_str("text")
                && let Widget::Chip { text, .. } = ensure_widget!()
            {
                *text = s;
            }
            if let Some(b) = lookup_bool("selected")
                && let Widget::Chip { selected, .. } = ensure_widget!()
            {
                *selected = b;
            }
        }
        Widget::Icon { .. } => {
            if let Some(s) = lookup_str("name")
                && let Widget::Icon { name, .. } = ensure_widget!()
            {
                *name = s;
            }
            if let Some(v) = lookup_f32("size")
                && let Widget::Icon { size, .. } = ensure_widget!()
            {
                *size = Some(v);
            }
            if let Some(s) = lookup_str("color")
                && let Widget::Icon { color, .. } = ensure_widget!()
            {
                *color = if s.is_empty() {
                    None
                } else {
                    Some(ColorValue(s))
                };
            }
        }
        Widget::IconButton { .. } => {
            if let Some(s) = lookup_str("icon")
                && let Widget::IconButton { icon, .. } = ensure_widget!()
            {
                *icon = s;
            }
            if let Some(s) = lookup_str("label")
                && let Widget::IconButton { label, .. } = ensure_widget!()
            {
                *label = s;
            }
            if let Some(v) = lookup_f32("size")
                && let Widget::IconButton { size, .. } = ensure_widget!()
            {
                *size = Some(v);
            }
        }
        Widget::Image { .. } => {
            if let Some(s) = lookup_str("source")
                && let Widget::Image { source, .. } = ensure_widget!()
            {
                *source = s;
            }
            if let Some(s) = lookup_str("alt")
                && let Widget::Image { alt, .. } = ensure_widget!()
            {
                *alt = s;
            }
            if let Some(b) = lookup_bool("playing")
                && let Widget::Image { playing, .. } = ensure_widget!()
            {
                *playing = b;
            }
        }
        Widget::Spinner { .. } => {
            if let Some(v) = lookup_f32("size")
                && let Widget::Spinner { size, .. } = ensure_widget!()
            {
                *size = Some(v);
            }
            if let Some(s) = lookup_str("label")
                && let Widget::Spinner { label, .. } = ensure_widget!()
            {
                *label = if s.is_empty() { None } else { Some(s) };
            }
        }
        Widget::Alert { .. } => {
            if let Some(s) = lookup_str("title")
                && let Widget::Alert { title, .. } = ensure_widget!()
            {
                *title = if s.is_empty() { None } else { Some(s) };
            }
            if let Some(s) = lookup_str("message")
                && let Widget::Alert { message, .. } = ensure_widget!()
            {
                *message = s;
            }
        }
        Widget::EmptyState { .. } => {
            if let Some(s) = lookup_str("title")
                && let Widget::EmptyState { title, .. } = ensure_widget!()
            {
                *title = s;
            }
            if let Some(s) = lookup_str("description")
                && let Widget::EmptyState { description, .. } = ensure_widget!()
            {
                *description = if s.is_empty() { None } else { Some(s) };
            }
            if let Some(s) = lookup_str("action_label")
                && let Widget::EmptyState { action_label, .. } = ensure_widget!()
            {
                *action_label = if s.is_empty() { None } else { Some(s) };
            }
        }
        Widget::ErrorState { .. } => {
            if let Some(s) = lookup_str("title")
                && let Widget::ErrorState { title, .. } = ensure_widget!()
            {
                *title = s;
            }
            if let Some(s) = lookup_str("description")
                && let Widget::ErrorState { description, .. } = ensure_widget!()
            {
                *description = if s.is_empty() { None } else { Some(s) };
            }
            if let Some(s) = lookup_str("retry_label")
                && let Widget::ErrorState { retry_label, .. } = ensure_widget!()
            {
                *retry_label = if s.is_empty() { None } else { Some(s) };
            }
        }
        Widget::Divider { .. } => {
            if let Some(s) = lookup_str("color")
                && let Widget::Divider { color, .. } = ensure_widget!()
            {
                *color = if s.is_empty() {
                    None
                } else {
                    Some(ColorValue(s))
                };
            }
            if let Some(v) = lookup_f32("thickness")
                && let Widget::Divider { thickness, .. } = ensure_widget!()
            {
                *thickness = Some(v);
            }
        }
        Widget::Custom { .. } => {
            for (key, expr) in &node.bindings {
                if let Some(prop_name) = parse_prop_binding(expr)
                    && let Some(val) = props.get(prop_name)
                    && let Widget::Custom { properties, .. } = ensure_widget!()
                {
                    let json_val = match val {
                        ComponentPropValue::Bool(b) => serde_json::Value::Bool(*b),
                        ComponentPropValue::F32(f) => serde_json::json!(*f),
                        ComponentPropValue::String(s) => serde_json::Value::String(s.clone()),
                    };
                    properties.insert(key.clone(), json_val);
                }
            }
        }
        _ => {}
    }

    let mut style_mut: Option<NodeStyle> = None;
    macro_rules! ensure_style {
        () => {
            style_mut.get_or_insert_with(|| node.style.clone())
        };
    }

    if let Some(s) = lookup_str("style.background") {
        ensure_style!().background = if s.is_empty() {
            None
        } else {
            Some(ColorValue(s))
        };
    }
    if let Some(s) = lookup_str("style.text_color") {
        ensure_style!().text_color = if s.is_empty() {
            None
        } else {
            Some(ColorValue(s))
        };
    }
    if let Some(s) = lookup_str("style.border_color") {
        ensure_style!().border_color = if s.is_empty() {
            None
        } else {
            Some(super::BorderColors::Uniform(ColorValue(s)))
        };
    }
    if let Some(v) = lookup_f32("style.opacity") {
        ensure_style!().opacity = Some(v.clamp(0.0, 1.0));
    }
    if let Some(v) = lookup_f32("style.corner_radius") {
        ensure_style!().corner_radius = Some(v.max(0.0));
    }

    (true, widget_mut, style_mut)
}

#[derive(Clone, Copy)]
enum IdStrategy<'a> {
    /// Generates fresh random UUIDs for every expanded node (used by Detach Instance).
    FreshUuid,
    /// Assigns deterministic `"{prefix}::{master_node_id}"` IDs so Live Preview
    /// `StateStore` keys, form validation, and focus stops stay stable across rebuilds.
    DeterministicScope(&'a str),
}

impl IdStrategy<'_> {
    fn node_id(&self, master_id: &str) -> NodeId {
        match self {
            Self::FreshUuid => NodeId::new(),
            Self::DeterministicScope(prefix) => NodeId(format!("{prefix}::{master_id}")),
        }
    }
}

/// Expands a [`Widget::ComponentInstance`] node into a standalone resolved [`WidgetNode`]
/// tree with fresh [`NodeId`]s, prop bindings applied, exposed events mapped to the
/// instance's wired actions, and [`Widget::ComponentSlot`] replaced by `instance.children`.
///
/// Used by "Detach Instance". Returns `None` if `instance` is not a `ComponentInstance`
/// or references a missing/cyclic component.
pub fn materialize_component_instance(
    project: &Project,
    instance: &WidgetNode,
) -> Option<WidgetNode> {
    let mut visited = Vec::new();
    materialize_inner(
        project,
        instance,
        None,
        None,
        IdStrategy::FreshUuid,
        &mut visited,
        0,
    )
}

/// Expands a [`Widget::ComponentInstance`] with deterministic scoped [`NodeId`]s
/// (`"{scope_prefix}::{master_node_id}"`) while preserving original [`NodeId`]s on
/// slotted `instance.children`.
///
/// Used by Live Preview (isolated `StateStore` state, validation, and screen-reader focus)
/// and static analysis passes (Focus Map, A11y Audit, Design Lint).
pub fn expand_component_instance_scoped(
    project: &Project,
    instance: &WidgetNode,
    scope_prefix: &str,
    repeater_ctx: Option<(&str, Option<&serde_json::Value>, usize)>,
) -> Option<WidgetNode> {
    let mut visited = Vec::new();
    materialize_inner(
        project,
        instance,
        None,
        repeater_ctx,
        IdStrategy::DeterministicScope(scope_prefix),
        &mut visited,
        0,
    )
}

fn materialize_inner(
    project: &Project,
    instance: &WidgetNode,
    outer_props: Option<&BTreeMap<String, ComponentPropValue>>,
    repeater_ctx: Option<(&str, Option<&serde_json::Value>, usize)>,
    id_strategy: IdStrategy<'_>,
    visited: &mut Vec<ComponentId>,
    depth: usize,
) -> Option<WidgetNode> {
    if depth >= MAX_COMPONENT_NESTING_DEPTH {
        return None;
    }
    let Widget::ComponentInstance { component_id, .. } = &instance.widget else {
        return None;
    };
    if visited.iter().any(|id| id == component_id) {
        return None;
    }
    let def = project.component_by_id(component_id)?;
    let props = resolve_instance_props(def, instance, outer_props, repeater_ctx);

    visited.push(component_id.clone());
    let slot_children: Vec<WidgetNode> = match id_strategy {
        IdStrategy::FreshUuid => instance
            .children
            .iter()
            .map(|c| {
                if matches!(c.widget, Widget::ComponentInstance { .. }) {
                    materialize_inner(
                        project,
                        c,
                        outer_props,
                        repeater_ctx,
                        IdStrategy::FreshUuid,
                        visited,
                        depth + 1,
                    )
                    .unwrap_or_else(|| c.deep_clone())
                } else {
                    c.deep_clone()
                }
            })
            .collect(),
        IdStrategy::DeterministicScope(_) => instance.children.clone(),
    };
    let mut slot_holder = Some(slot_children);
    let mut expanded = expand_master_node(
        project,
        &def.root,
        &props,
        &instance.events,
        &mut slot_holder,
        repeater_ctx,
        id_strategy,
        visited,
        depth + 1,
    );
    visited.pop();

    // Preserve instance-level metadata & outer layout style overrides on the materialized root.
    if let Some(name) = &instance.name {
        expanded.name = Some(name.clone());
    } else if expanded.name.is_none() {
        expanded.name = Some(def.name.clone());
    }
    expanded.locked = instance.locked;
    expanded.hidden = instance.hidden || expanded.hidden;
    if instance.tooltip.is_some() {
        expanded.tooltip = instance.tooltip.clone();
    }
    if !instance.accessibility.is_empty() {
        expanded.accessibility = instance.accessibility.clone();
    }
    expanded.style = expanded.style.merged_with(&instance.style);
    for (cls, ov) in &instance.responsive {
        expanded.responsive.insert(*cls, ov.clone());
    }
    Some(expanded)
}

#[allow(clippy::too_many_arguments)]
fn expand_master_node(
    project: &Project,
    node: &WidgetNode,
    props: &BTreeMap<String, ComponentPropValue>,
    instance_events: &BTreeMap<String, EventAction>,
    slot_children: &mut Option<Vec<WidgetNode>>,
    repeater_ctx: Option<(&str, Option<&serde_json::Value>, usize)>,
    id_strategy: IdStrategy<'_>,
    visited: &mut Vec<ComponentId>,
    depth: usize,
) -> WidgetNode {
    // Nested component instance inside a component master: materialize recursively.
    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        let mut forwarded = node.clone();
        // Remap exposed events that forward to the outer component's events.
        let mut remapped_events = BTreeMap::new();
        for (k, action) in &node.events {
            match action {
                EventAction::ComponentEvent { name } => {
                    if let Some(outer_action) = instance_events.get(name) {
                        remapped_events.insert(k.clone(), outer_action.clone());
                    }
                }
                other => {
                    remapped_events.insert(k.clone(), other.clone());
                }
            }
        }
        forwarded.events = remapped_events;
        let nested_scope;
        let nested_strategy = match id_strategy {
            IdStrategy::FreshUuid => IdStrategy::FreshUuid,
            IdStrategy::DeterministicScope(prefix) => {
                nested_scope = format!("{prefix}::{}", node.id.0);
                IdStrategy::DeterministicScope(&nested_scope)
            }
        };
        if let Some(mat) = materialize_inner(
            project,
            &forwarded,
            Some(props),
            repeater_ctx,
            nested_strategy,
            visited,
            depth,
        ) {
            return mat;
        }
    }

    let (visible, widget_override, style_override) = apply_prop_bindings(node, props);

    // If the master root itself is a ComponentSlot, mount slot children in a VStack or take single child.
    if matches!(node.widget, Widget::ComponentSlot) {
        let mut kids = slot_children.take().unwrap_or_default();
        return if kids.len() == 1 {
            kids.remove(0)
        } else {
            let mut stack = WidgetNode::new(Widget::VStack { gap: None });
            stack.id = id_strategy.node_id("slot_wrap");
            stack.children = kids;
            stack
        };
    }

    let mut out = WidgetNode {
        id: id_strategy.node_id(&node.id.0),
        widget: widget_override.unwrap_or_else(|| node.widget.clone()),
        name: node.name.clone(),
        locked: node.locked,
        hidden: node.hidden || !visible,
        style: style_override.unwrap_or_else(|| node.style.clone()),
        repeater: node.repeater.clone(),
        bindings: node
            .bindings
            .iter()
            .filter(|(_, expr)| parse_prop_binding(expr).is_none())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        tooltip: node.tooltip.clone(),
        show_shortcut_hint: node.show_shortcut_hint,
        highlight_active_route: node.highlight_active_route,
        accessibility: node.accessibility.clone(),
        validation: node.validation.clone(),
        validation_trigger: node.validation_trigger,
        events: BTreeMap::new(),
        children: Vec::with_capacity(node.children.len()),
        states: BTreeMap::new(),
        responsive: node.responsive.clone(),
    };

    for (ev_key, action) in &node.events {
        match action {
            EventAction::ComponentEvent { name } => {
                if let Some(mapped) = instance_events.get(name) {
                    out.events.insert(ev_key.clone(), mapped.clone());
                }
            }
            other => {
                out.events.insert(ev_key.clone(), other.clone());
            }
        }
    }

    for child in &node.children {
        if matches!(child.widget, Widget::ComponentSlot) {
            if let Some(kids) = slot_children.take() {
                out.children.extend(kids);
            }
        } else {
            let expanded_child = expand_master_node(
                project,
                child,
                props,
                instance_events,
                slot_children,
                repeater_ctx,
                id_strategy,
                visited,
                depth,
            );
            out.children.push(expanded_child);
        }
    }

    for (state_name, variant) in &node.states {
        let mut dummy_slot = None;
        let expanded_variant = expand_master_node(
            project,
            variant,
            props,
            instance_events,
            &mut dummy_slot,
            repeater_ctx,
            id_strategy,
            visited,
            depth,
        );
        out.states.insert(state_name.clone(), expanded_variant);
    }

    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::description::{BadgeVariant, ButtonVariant, Project, RepeaterBinding};
    use crate::validation::validate;

    fn sample_stat_card() -> ComponentDef {
        let mut comp = ComponentDef::new("Stat Card");
        comp.description = "Metric tile with title, value, optional badge, and action".into();
        comp.props = vec![
            ComponentPropDef::string("title", "Revenue"),
            ComponentPropDef::string("value", "$0"),
            ComponentPropDef::bool("show_badge", true),
            ComponentPropDef::color("accent", ColorValue::token("primary")),
        ];
        comp.events = vec![ComponentEventDef::new("on_open")];
        comp.root = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("CardPanel")
            .with_child(
                WidgetNode::new(Widget::Label {
                    text: "Revenue".into(),
                })
                .with_binding("text", "props.title")
                .with_binding("style.text_color", "props.accent"),
            )
            .with_child(
                WidgetNode::new(Widget::Label { text: "$0".into() })
                    .with_binding("text", "props.value"),
            )
            .with_child(
                WidgetNode::new(Widget::Badge {
                    text: "NEW".into(),
                    variant: BadgeVariant::Default,
                })
                .with_binding("visible", "props.show_badge"),
            )
            .with_child(
                WidgetNode::new(Widget::Button {
                    text: "Open".into(),
                    variant: ButtonVariant::Secondary,
                    icon: None,
                })
                .with_event("on_click", "")
                .with_name("OpenBtn"),
            );
        comp.root.children[3]
            .events
            .insert("on_click".into(), EventAction::component_event("on_open"));
        comp
    }

    #[test]
    fn component_serde_roundtrip_is_lossless_and_compact() {
        let mut project = Project::new("Demo");
        let comp = sample_stat_card();
        let comp_id = comp.id.clone();
        project.components.push(comp);

        let mut inst = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id,
            overrides: BTreeMap::from([
                ("title".into(), ComponentPropValue::String("MRR".into())),
                ("show_badge".into(), ComponentPropValue::Bool(false)),
            ]),
        });
        inst.events
            .insert("on_open".into(), EventAction::handler("OpenMrr"));
        project.screens[0].root.children.push(inst);

        assert!(validate(&project).is_ok());

        let json = serde_json::to_string_pretty(&project).unwrap();
        assert!(json.contains("\"title\": \"MRR\""));
        assert!(json.contains("\"show_badge\": false"));

        let decoded: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, project);
    }

    #[test]
    fn materialize_applies_props_visibility_events_and_splices_slot_children() {
        let mut project = Project::new("Demo");
        let mut comp = sample_stat_card();
        comp.root
            .children
            .push(WidgetNode::new(Widget::ComponentSlot));
        let comp_id = comp.id.clone();
        project.components.push(comp);

        let mut inst = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id,
            overrides: BTreeMap::from([
                ("title".into(), ComponentPropValue::String("ARR".into())),
                ("value".into(), ComponentPropValue::String("$120k".into())),
                ("show_badge".into(), ComponentPropValue::Bool(false)),
                (
                    "accent".into(),
                    ComponentPropValue::String("#10B981".into()),
                ),
            ]),
        })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Slot child 1".into(),
        }))
        .with_child(WidgetNode::new(Widget::Label {
            text: "Slot child 2".into(),
        }));
        inst.events
            .insert("on_open".into(), EventAction::navigate_to("Details"));

        let mat = materialize_component_instance(&project, &inst).unwrap();
        // 4 base children + 2 spliced slot children (slot itself removed)
        assert_eq!(mat.children.len(), 6);
        assert!(matches!(
            &mat.children[0].widget,
            Widget::Label { text } if text == "ARR"
        ));
        assert_eq!(
            mat.children[0].style.text_color,
            Some(ColorValue("#10B981".into()))
        );
        assert!(matches!(
            &mat.children[1].widget,
            Widget::Label { text } if text == "$120k"
        ));
        assert!(mat.children[2].hidden, "show_badge=false must hide badge");
        assert_eq!(
            mat.children[3].events.get("on_click"),
            Some(&EventAction::navigate_to("Details"))
        );
        assert!(matches!(
            &mat.children[4].widget,
            Widget::Label { text } if text == "Slot child 1"
        ));
        assert!(matches!(
            &mat.children[5].widget,
            Widget::Label { text } if text == "Slot child 2"
        ));
    }

    #[test]
    fn validation_rejects_direct_and_indirect_component_cycles() {
        let mut project = Project::new("Cyclic");
        let mut a = ComponentDef::new("CardA");
        let mut b = ComponentDef::new("CardB");
        a.root.children.push(b.instantiate());
        b.root.children.push(a.instantiate());
        project.components.push(a);
        project.components.push(b);

        let err = validate(&project).expect_err("indirect cycle must fail validation");
        assert!(
            err.to_string().contains("circular component reference"),
            "unexpected error: {err}"
        );

        // Self-cycle
        let mut self_proj = Project::new("SelfCyclic");
        let mut c = ComponentDef::new("SelfCard");
        let inst = c.instantiate();
        c.root.children.push(inst);
        self_proj.components.push(c);
        assert!(validate(&self_proj).is_err());
    }

    #[test]
    fn validation_rejects_multiple_slots_and_invalid_prop_idents() {
        let mut project = Project::new("Invalid");
        let mut c = ComponentDef::new("BadCard");
        c.props.push(ComponentPropDef::string("fn", "x"));
        c.root.children.push(WidgetNode::new(Widget::ComponentSlot));
        c.root.children.push(WidgetNode::new(Widget::ComponentSlot));
        project.components.push(c);

        let err = validate(&project).expect_err("invalid prop & double slot must fail");
        let msg = err.to_string();
        assert!(msg.contains("Rust keyword"), "missing keyword error: {msg}");
        assert!(
            msg.contains("at most one ComponentSlot"),
            "missing slot error: {msg}"
        );
    }

    #[test]
    fn resolve_instance_props_layers_defaults_overrides_and_repeater_bindings() {
        let comp = sample_stat_card();
        let mut inst = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp.id.clone(),
            overrides: BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Overridden".into()),
            )]),
        });
        inst.bindings.insert("value".into(), "item.amount".into());
        inst.bindings
            .insert("show_badge".into(), "item.featured".into());

        let rep = RepeaterBinding {
            collection: "state.metrics".into(),
            item_var: "item".into(),
            key: None,
            sample_data: Some(vec![serde_json::json!({
                "amount": "$99",
                "featured": false
            })]),
            sample_count: 1,
        };
        let resolved = resolve_instance_props(
            &comp,
            &inst,
            None,
            Some((&rep.item_var, rep.sample_item(0), 0)),
        );
        assert_eq!(
            resolved.get("title"),
            Some(&ComponentPropValue::String("Overridden".into()))
        );
        assert_eq!(
            resolved.get("value"),
            Some(&ComponentPropValue::String("$99".into()))
        );
        assert_eq!(
            resolved.get("show_badge"),
            Some(&ComponentPropValue::Bool(false))
        );
    }

    #[test]
    fn delete_component_with_detach_preserves_screen_content() {
        let mut project = Project::new("Demo");
        let comp = sample_stat_card();
        let comp_id = comp.id.clone();
        project.components.push(comp);

        let inst = WidgetNode::new(Widget::ComponentInstance {
            component_id: comp_id.clone(),
            overrides: BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Sales".into()),
            )]),
        });
        project.screens[0].root.children.push(inst);
        assert_eq!(project.component_instance_count(&comp_id), 1);

        assert!(project.delete_component(&comp_id, true));
        assert!(project.components.is_empty());
        assert!(matches!(
            project.screens[0].root.children[0].widget,
            Widget::Panel { .. }
        ));
        assert!(matches!(
            &project.screens[0].root.children[0].children[0].widget,
            Widget::Label { text } if text == "Sales"
        ));
        assert!(validate(&project).is_ok());
    }
}
