//! Widget tree nodes, node state variants, and screens.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{
    AccessibilityConfig, AccessibleRole, ButtonVariant, Dimension, Edges, EventAction, FontWeight,
    NodeId, NodeStyle, RepeaterBinding, ResponsiveOverride, ResponsiveSizeClass,
    ScreenPresentation, StackDirection, TextTier, TooltipConfig, ValidationRule, ValidationTrigger,
    Widget, default_true, is_default_validation_trigger, is_false, is_true,
};

// =============================================================================
// Widget Node
// =============================================================================

/// A node in the widget tree. The fundamental building block of every design.
///
/// Each node has a unique ID, a widget type with its properties, optional
/// style overrides, named event bindings, and ordered children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetNode {
    /// Unique identifier for this node.
    pub id: NodeId,

    /// Widget type and type-specific properties.
    pub widget: Widget,

    /// Optional user-assigned name for this node (shown in tree/inspector).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    /// Whether this node is locked (cannot be moved/resized on canvas).
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,

    /// Whether this node is hidden (not rendered on canvas).
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,

    /// Common style overrides (dimensions, colors, spacing, etc.).
    #[serde(default, skip_serializing_if = "NodeStyle::is_empty")]
    pub style: NodeStyle,

    /// Repeater binding — marks this container as iterating over a collection.
    ///
    /// When set, children are treated as a template stamped out once per item.
    /// Only meaningful on container widgets (VStack, HStack, ScrollView, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeater: Option<RepeaterBinding>,

    /// Data-bound property expressions (§1.13): property key (e.g. `"text"`,
    /// `"value"`, `"checked"`) mapped to an item field expression (e.g.
    /// `"item.name"`). Only meaningful inside a repeater template; unbound
    /// properties fall back to the static fields on `widget`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,

    /// Optional hover tooltip configuration (§1.20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<TooltipConfig>,

    /// When `true` and a project keyboard shortcut is bound to one of this
    /// node's handler events, render the platform-aware shortcut hint inline
    /// on supported widgets (`Button`, `Menu`, §1.19).
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_shortcut_hint: bool,

    /// When `true` and this node has an [`EventAction::NavigateTo`] binding,
    /// apply active-route styling whenever the target screen is the active
    /// route (e.g. persistent nav links inside a shared layout shell, §1.1).
    #[serde(default, skip_serializing_if = "is_false")]
    pub highlight_active_route: bool,

    /// Explicit accessibility role, label, description, and focusability (Phase 4).
    #[serde(default, skip_serializing_if = "AccessibilityConfig::is_empty")]
    pub accessibility: AccessibilityConfig,

    /// Form validation rules (§1.21). Only meaningful on input widgets
    /// (`TextInput`, `TextArea`, `NumberInput`, `Select`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub validation: Vec<ValidationRule>,

    /// When validation rules run for this input (§1.21). Defaults to `OnBlur`.
    #[serde(default, skip_serializing_if = "is_default_validation_trigger")]
    pub validation_trigger: ValidationTrigger,

    /// Named event bindings: event name -> action (a named handler or navigation).
    ///
    /// For example: `{ "on_click": { "type": "handler", "name": "SaveClicked" } }`
    /// maps this widget's click event to the `crate::app::save_clicked` handler in
    /// generated code. Or: `{ "on_click": { "type": "navigate_to", "screen": "Dashboard" } }`
    /// navigates to the Dashboard screen.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, EventAction>,

    /// Ordered child nodes (for containers like VStack, Panel, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WidgetNode>,

    /// Named visual states — complete alternate subtrees that replace this node
    /// at runtime based on application state (§1.16). The node itself is the
    /// implicit `Default` state.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, WidgetNode>,

    /// Per-size-class sparse responsive overrides (`Compact` / `Regular` /
    /// `Expanded`, §1.10). Layered on top of this node's base properties.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub responsive: BTreeMap<ResponsiveSizeClass, ResponsiveOverride>,
}

/// Rust strict and reserved keywords (2024 edition) disallowed as node state names.
const STATE_NAME_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "abstract", "become", "box", "do", "final", "gen",
    "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
];

/// Validates a node state key (§1.16).
///
/// State names become Rust enum variants in exported code, so they must be
/// valid ASCII Rust identifiers, not a Rust keyword, and not `"default"`
/// (reserved for the node's own base subtree).
pub fn validate_state_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("State name cannot be empty");
    }
    if name == "_" {
        return Err("State name cannot be `_`");
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("State name cannot be empty");
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err("State name must start with a letter or `_`");
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("State name may only contain ASCII letters, digits, and `_`");
    }
    if name.eq_ignore_ascii_case("default") {
        return Err("`default` is reserved for the node's base state");
    }
    if STATE_NAME_KEYWORDS.contains(&name) {
        return Err("State name cannot be a Rust keyword");
    }
    Ok(())
}

/// Converts a validated state key (e.g. `"loading"`, `"empty_list"`) to its
/// PascalCase Rust enum variant name (`"Loading"`, `"EmptyList"`).
pub fn state_variant_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut cap_next = true;
    let mut prev_lower_or_digit = false;
    for ch in name.chars() {
        if ch == '_' {
            cap_next = true;
            prev_lower_or_digit = false;
            continue;
        }
        if cap_next || (prev_lower_or_digit && ch.is_ascii_uppercase()) {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch.to_ascii_lowercase());
        }
        prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
    }
    out
}

impl WidgetNode {
    /// Creates a new node with the given widget type and a fresh ID.
    pub fn new(widget: Widget) -> Self {
        Self {
            id: NodeId::new(),
            widget,
            name: None,
            locked: false,
            hidden: false,
            style: NodeStyle::default(),
            repeater: None,
            bindings: BTreeMap::new(),
            tooltip: None,
            show_shortcut_hint: false,
            highlight_active_route: false,
            accessibility: AccessibilityConfig::default(),
            validation: Vec::new(),
            validation_trigger: ValidationTrigger::default(),
            events: BTreeMap::new(),
            children: Vec::new(),
            states: BTreeMap::new(),
            responsive: BTreeMap::new(),
        }
    }

    /// Returns the display name: user-assigned name if set, otherwise the widget type name
    /// (or custom `type_name` for unnamed `Widget::Custom` nodes).
    pub fn display_name(&self) -> &str {
        if let Some(name) = self.name.as_deref() {
            return name;
        }
        if let Widget::Custom { type_name, .. } = &self.widget
            && !type_name.trim().is_empty()
        {
            return type_name.as_str();
        }
        self.widget.type_name()
    }

    /// Finds a node by ID in the tree (immutable), searching children and state subtrees.
    pub fn find_node(&self, id: &str) -> Option<&WidgetNode> {
        if self.id.0 == id {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.find_node(id))
            .or_else(|| {
                self.states
                    .values()
                    .find_map(|variant| variant.find_node(id))
            })
    }

    /// Finds a node by ID in the tree (mutable), searching children and state subtrees.
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        if self.id.0 == id {
            return Some(self);
        }
        if let Some(found) = self
            .children
            .iter_mut()
            .find_map(|child| child.find_node_mut(id))
        {
            return Some(found);
        }
        self.states
            .values_mut()
            .find_map(|variant| variant.find_node_mut(id))
    }

    /// Finds the parent of a node by ID. Returns the parent node and the child's index.
    /// Searches inside state variant subtrees as well; returns `None` for a state variant's
    /// own root node (which lives in its owner's `states` map, not a `children` vec).
    pub fn find_parent_of(&self, id: &str) -> Option<(&WidgetNode, usize)> {
        for (i, child) in self.children.iter().enumerate() {
            if child.id.0 == id {
                return Some((self, i));
            }
            if let Some(result) = child.find_parent_of(id) {
                return Some(result);
            }
        }
        for variant in self.states.values() {
            if let Some(result) = variant.find_parent_of(id) {
                return Some(result);
            }
        }
        None
    }

    /// Finds the parent's children vec and child index for mutation, searching
    /// across children and state variant subtrees.
    pub fn find_parent_of_mut(&mut self, id: &str) -> Option<(&mut Vec<WidgetNode>, usize)> {
        // Check direct children first
        for (i, child) in self.children.iter().enumerate() {
            if child.id.0 == id {
                return Some((&mut self.children, i));
            }
        }
        // Recurse into children
        for child in &mut self.children {
            if let Some(result) = child.find_parent_of_mut(id) {
                return Some(result);
            }
        }
        // Recurse into state variant subtrees
        for variant in self.states.values_mut() {
            if let Some(result) = variant.find_parent_of_mut(id) {
                return Some(result);
            }
        }
        None
    }

    /// Removes a node by ID from the tree and returns it.
    pub fn remove_node(&mut self, id: &str) -> Option<WidgetNode> {
        if let Some((children, idx)) = self.find_parent_of_mut(id) {
            return Some(children.remove(idx));
        }
        None
    }

    /// Deep clones this subtree with fresh IDs on every node (including state subtrees).
    pub fn deep_clone(&self) -> WidgetNode {
        let mut cloned = self.clone();
        assign_fresh_ids(&mut cloned);
        cloned
    }

    /// Creates a deep clone of this node's default subtree suitable for use as a
    /// new named state variant: fresh IDs everywhere, and `states` cleared on
    /// the variant root so sibling states are not duplicated inside it.
    pub fn clone_as_state_variant(&self) -> WidgetNode {
        let mut cloned = self.clone();
        cloned.states.clear();
        assign_fresh_ids(&mut cloned);
        cloned
    }

    /// Collects all node IDs in this subtree, including every state variant subtree.
    pub fn all_ids(&self) -> Vec<String> {
        let mut ids = vec![self.id.0.clone()];
        for child in &self.children {
            ids.extend(child.all_ids());
        }
        for variant in self.states.values() {
            ids.extend(variant.all_ids());
        }
        ids
    }

    /// Returns true if the node with `id` is a descendant of this node (via
    /// children or state variant subtrees).
    pub fn is_ancestor_of(&self, id: &str) -> bool {
        for child in &self.children {
            if child.id.0 == id || child.is_ancestor_of(id) {
                return true;
            }
        }
        for variant in self.states.values() {
            if variant.id.0 == id || variant.is_ancestor_of(id) {
                return true;
            }
        }
        false
    }

    /// Returns `true` when this node has one or more named state variants (§1.16).
    pub fn has_states(&self) -> bool {
        !self.states.is_empty()
    }

    /// Returns `true` when this node defines at least one non-empty responsive override (§1.10).
    pub fn has_responsive_overrides(&self) -> bool {
        self.responsive.values().any(|ov| !ov.is_empty())
    }

    /// Returns `true` when this node has a non-empty responsive override for `class`.
    pub fn has_override_for(&self, class: ResponsiveSizeClass) -> bool {
        self.responsive.get(&class).is_some_and(|ov| !ov.is_empty())
    }

    /// Returns the responsive override for `class` if present and non-empty.
    pub fn responsive_override(&self, class: ResponsiveSizeClass) -> Option<&ResponsiveOverride> {
        self.responsive.get(&class).filter(|ov| !ov.is_empty())
    }

    /// Mutates the responsive override for `class`, inserting a default entry if
    /// absent and pruning it automatically if the closure leaves it empty.
    pub fn edit_responsive_override(
        &mut self,
        class: ResponsiveSizeClass,
        f: impl FnOnce(&mut ResponsiveOverride),
    ) {
        let entry = self.responsive.entry(class).or_default();
        f(entry);
        if entry.is_empty() {
            self.responsive.remove(&class);
        }
    }

    /// Removes all responsive overrides for `class`.
    pub fn clear_responsive_override(&mut self, class: ResponsiveSizeClass) {
        self.responsive.remove(&class);
    }

    /// Builder helper to attach a responsive override for `class`.
    pub fn with_responsive(mut self, class: ResponsiveSizeClass, ov: ResponsiveOverride) -> Self {
        if !ov.is_empty() {
            self.responsive.insert(class, ov);
        }
        self
    }

    /// Returns whether this node is hidden at `class`.
    pub fn is_hidden_at(&self, class: ResponsiveSizeClass) -> bool {
        self.responsive
            .get(&class)
            .and_then(|ov| ov.hidden)
            .unwrap_or(self.hidden)
    }

    /// Returns `true` when visibility differs across at least two size classes.
    pub fn visibility_varies_responsively(&self) -> bool {
        let c = self.is_hidden_at(ResponsiveSizeClass::Compact);
        let r = self.is_hidden_at(ResponsiveSizeClass::Regular);
        let e = self.is_hidden_at(ResponsiveSizeClass::Expanded);
        !(c == r && r == e)
    }

    /// Returns `true` when this node is hidden at all three size classes.
    pub fn is_hidden_everywhere(&self) -> bool {
        ResponsiveSizeClass::ALL
            .iter()
            .all(|&c| self.is_hidden_at(c))
    }

    /// Returns whether this node's widget supports a responsive axis override
    /// (`VStack`, `HStack`, `SplitView`, or `Divider`).
    pub fn supports_direction_override(&self) -> bool {
        matches!(
            self.widget,
            Widget::VStack { .. }
                | Widget::HStack { .. }
                | Widget::SplitView { .. }
                | Widget::Divider { .. }
        )
    }

    /// Returns whether this node's widget supports a responsive gap override (`VStack`, `HStack`).
    pub fn supports_gap_override(&self) -> bool {
        matches!(self.widget, Widget::VStack { .. } | Widget::HStack { .. })
    }

    /// Returns whether this node's widget supports a responsive split ratio override (`SplitView`).
    pub fn supports_split_ratio_override(&self) -> bool {
        matches!(self.widget, Widget::SplitView { .. })
    }

    /// Base orientation of this widget when applicable.
    pub fn base_direction(&self) -> Option<StackDirection> {
        match self.widget {
            Widget::VStack { .. } => Some(StackDirection::Vertical),
            Widget::HStack { .. } => Some(StackDirection::Horizontal),
            Widget::SplitView { vertical, .. } | Widget::Divider { vertical, .. } => {
                Some(if vertical {
                    StackDirection::Vertical
                } else {
                    StackDirection::Horizontal
                })
            }
            _ => None,
        }
    }

    /// Effective orientation at `class` when applicable.
    pub fn effective_direction(&self, class: ResponsiveSizeClass) -> Option<StackDirection> {
        let base = self.base_direction()?;
        Some(
            self.responsive
                .get(&class)
                .and_then(|ov| ov.direction)
                .unwrap_or(base),
        )
    }

    /// Effective stack gap at `class` for `VStack` / `HStack`.
    pub fn effective_gap(&self, class: ResponsiveSizeClass) -> Option<f32> {
        let base = match self.widget {
            Widget::VStack { gap } | Widget::HStack { gap } => gap,
            _ => return None,
        };
        self.responsive.get(&class).and_then(|ov| ov.gap).or(base)
    }

    /// Effective split ratio at `class` for `SplitView`.
    pub fn effective_split_ratio(&self, class: ResponsiveSizeClass) -> Option<f32> {
        let base = match self.widget {
            Widget::SplitView { ratio, .. } => ratio,
            _ => return None,
        };
        Some(
            self.responsive
                .get(&class)
                .and_then(|ov| ov.split_ratio)
                .unwrap_or(base),
        )
    }

    /// Effective [`NodeStyle`] at `class`, borrowing when no style override applies.
    pub fn effective_style(&self, class: ResponsiveSizeClass) -> std::borrow::Cow<'_, NodeStyle> {
        match self.responsive.get(&class) {
            Some(ov) if !ov.style.is_empty() => {
                std::borrow::Cow::Owned(self.style.merged_with(&ov.style))
            }
            _ => std::borrow::Cow::Borrowed(&self.style),
        }
    }

    /// Effective [`Widget`] at `class`, borrowing when no layout override applies.
    pub fn effective_widget(&self, class: ResponsiveSizeClass) -> std::borrow::Cow<'_, Widget> {
        let Some(ov) = self.responsive.get(&class) else {
            return std::borrow::Cow::Borrowed(&self.widget);
        };
        if !ov.has_layout_override() {
            return std::borrow::Cow::Borrowed(&self.widget);
        }
        match &self.widget {
            Widget::VStack { gap } => {
                let eff_gap = ov.gap.or(*gap);
                match ov.direction {
                    Some(StackDirection::Horizontal) => {
                        std::borrow::Cow::Owned(Widget::HStack { gap: eff_gap })
                    }
                    _ if ov.gap.is_some() => {
                        std::borrow::Cow::Owned(Widget::VStack { gap: eff_gap })
                    }
                    _ => std::borrow::Cow::Borrowed(&self.widget),
                }
            }
            Widget::HStack { gap } => {
                let eff_gap = ov.gap.or(*gap);
                match ov.direction {
                    Some(StackDirection::Vertical) => {
                        std::borrow::Cow::Owned(Widget::VStack { gap: eff_gap })
                    }
                    _ if ov.gap.is_some() => {
                        std::borrow::Cow::Owned(Widget::HStack { gap: eff_gap })
                    }
                    _ => std::borrow::Cow::Borrowed(&self.widget),
                }
            }
            Widget::SplitView { ratio, vertical } => {
                let eff_ratio = ov.split_ratio.unwrap_or(*ratio);
                let eff_vertical = match ov.direction {
                    Some(StackDirection::Vertical) => true,
                    Some(StackDirection::Horizontal) => false,
                    None => *vertical,
                };
                std::borrow::Cow::Owned(Widget::SplitView {
                    ratio: eff_ratio,
                    vertical: eff_vertical,
                })
            }
            Widget::Divider {
                vertical,
                thickness,
                color,
            } => {
                let eff_vertical = match ov.direction {
                    Some(StackDirection::Vertical) => true,
                    Some(StackDirection::Horizontal) => false,
                    None => *vertical,
                };
                if eff_vertical == *vertical {
                    std::borrow::Cow::Borrowed(&self.widget)
                } else {
                    std::borrow::Cow::Owned(Widget::Divider {
                        vertical: eff_vertical,
                        thickness: *thickness,
                        color: color.clone(),
                    })
                }
            }
            _ => std::borrow::Cow::Borrowed(&self.widget),
        }
    }

    /// Returns `true` if this node or any descendant (including state variants)
    /// carries at least one responsive override.
    pub fn subtree_has_responsive_overrides(&self) -> bool {
        if self.has_responsive_overrides() {
            return true;
        }
        self.children
            .iter()
            .any(WidgetNode::subtree_has_responsive_overrides)
            || self
                .states
                .values()
                .any(WidgetNode::subtree_has_responsive_overrides)
    }

    /// Resolves the active subtree for this node given `active_states` (mapping
    /// `owner_node_id -> state_name`). Returns `self` when the default state is active.
    pub fn resolve_active<'a>(
        &'a self,
        active_states: &BTreeMap<String, String>,
    ) -> &'a WidgetNode {
        if let Some(state_name) = active_states.get(&self.id.0)
            && let Some(variant) = self.states.get(state_name)
        {
            return variant;
        }
        self
    }

    /// Compares two subtrees structurally while ignoring `NodeId` values.
    /// When `ignore_root_states` is true, the root nodes' `states` maps are
    /// ignored (used to detect whether a state variant was modified from default).
    pub fn structurally_eq_ignoring_ids(
        &self,
        other: &WidgetNode,
        ignore_root_states: bool,
    ) -> bool {
        if self.widget != other.widget
            || self.name != other.name
            || self.locked != other.locked
            || self.hidden != other.hidden
            || self.style != other.style
            || self.repeater != other.repeater
            || self.bindings != other.bindings
            || self.tooltip != other.tooltip
            || self.validation != other.validation
            || self.validation_trigger != other.validation_trigger
            || self.events != other.events
            || self.responsive != other.responsive
            || self.children.len() != other.children.len()
        {
            return false;
        }
        if !ignore_root_states {
            if self.states.len() != other.states.len() {
                return false;
            }
            for ((k1, v1), (k2, v2)) in self.states.iter().zip(other.states.iter()) {
                if k1 != k2 || !v1.structurally_eq_ignoring_ids(v2, false) {
                    return false;
                }
            }
        }
        self.children
            .iter()
            .zip(other.children.iter())
            .all(|(a, b)| a.structurally_eq_ignoring_ids(b, false))
    }

    /// Returns `true` if the named state variant differs structurally from this
    /// node's default subtree (ignoring `NodeId`s and the owner's `states` map).
    pub fn is_state_modified(&self, state_name: &str) -> bool {
        self.states
            .get(state_name)
            .is_some_and(|variant| !self.structurally_eq_ignoring_ids(variant, true))
    }

    /// If `id` is the root of one of a node's named states, returns `(owner, state_name)`.
    pub fn find_state_root_owner(&self, id: &str) -> Option<(&WidgetNode, &str)> {
        for (name, variant) in &self.states {
            if variant.id.0 == id {
                return Some((self, name.as_str()));
            }
            if let Some(found) = variant.find_state_root_owner(id) {
                return Some(found);
            }
        }
        for child in &self.children {
            if let Some(found) = child.find_state_root_owner(id) {
                return Some(found);
            }
        }
        None
    }

    /// Returns the outer-to-inner chain of `(owner_node, state_name)` state
    /// boundaries that enclose `id` (including when `id` is a state variant root).
    pub fn state_ancestry(&self, id: &str) -> Vec<(&WidgetNode, &str)> {
        let mut chain = Vec::new();
        self.collect_state_ancestry(id, &mut chain);
        chain
    }

    fn collect_state_ancestry<'a>(
        &'a self,
        id: &str,
        chain: &mut Vec<(&'a WidgetNode, &'a str)>,
    ) -> bool {
        if self.id.0 == id {
            return true;
        }
        for child in &self.children {
            if child.collect_state_ancestry(id, chain) {
                return true;
            }
        }
        for (name, variant) in &self.states {
            let start = chain.len();
            chain.push((self, name.as_str()));
            if variant.collect_state_ancestry(id, chain) {
                return true;
            }
            chain.truncate(start);
        }
        false
    }

    /// Returns the innermost `(owner_node, state_name)` containing `id`, if `id`
    /// lives inside a named state variant (either as its root or as a descendant).
    pub fn find_state_owner(&self, id: &str) -> Option<(&WidgetNode, &str)> {
        self.state_ancestry(id).pop()
    }

    /// Returns how many state-variant boundaries enclose `id` (`0` = default tree).
    pub fn state_nesting_depth(&self, id: &str) -> usize {
        self.state_ancestry(id).len()
    }

    /// Attaches a named state variant subtree (§1.16).
    pub fn with_state(mut self, name: impl Into<String>, subtree: WidgetNode) -> Self {
        self.states.insert(name.into(), subtree);
        self
    }

    // ── Builder methods ────────────────────────────────────────────────

    /// Sets a user-assigned name.
    pub fn with_name(mut self, name: &str) -> Self {
        self.name = Some(name.to_string());
        self
    }

    /// Sets the locked flag.
    pub fn with_locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Sets the hidden flag.
    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    /// Appends a child node.
    pub fn with_child(mut self, child: WidgetNode) -> Self {
        self.children.push(child);
        self
    }

    /// Sets the children.
    pub fn with_children(mut self, children: Vec<WidgetNode>) -> Self {
        self.children = children;
        self
    }

    /// Sets a repeater binding on this container node.
    pub fn with_repeater(mut self, repeater: RepeaterBinding) -> Self {
        self.repeater = Some(repeater);
        self
    }

    /// Binds a widget property key (e.g., `"text"`, `"value"`) to an item
    /// expression (e.g., `"item.name"`) inside a repeater template (§1.13).
    pub fn with_binding(mut self, prop: impl Into<String>, expr: impl Into<String>) -> Self {
        self.bindings.insert(prop.into(), expr.into());
        self
    }

    /// Returns the innermost enclosing ancestor's [`RepeaterBinding`] for
    /// `target_id` (excluding `target_id` itself, since a repeater container is
    /// not inside its own template).
    pub fn ancestor_repeater(&self, target_id: &str) -> Option<&RepeaterBinding> {
        self.find_ancestor_repeater(target_id, None)
    }

    fn find_ancestor_repeater<'a>(
        &'a self,
        target_id: &str,
        current: Option<&'a RepeaterBinding>,
    ) -> Option<&'a RepeaterBinding> {
        if self.id.0 == target_id {
            return current;
        }
        let next = self.repeater.as_ref().or(current);
        for child in &self.children {
            if let Some(found) = child.find_ancestor_repeater(target_id, next) {
                return Some(found);
            }
        }
        for variant in self.states.values() {
            if let Some(found) = variant.find_ancestor_repeater(target_id, current) {
                return Some(found);
            }
        }
        None
    }

    /// Adds a named-handler event binding.
    pub fn with_event(mut self, event: &str, handler: &str) -> Self {
        self.events
            .insert(event.to_string(), EventAction::handler(handler));
        self
    }

    /// Adds a navigation event binding.
    pub fn with_navigation(mut self, event: &str, screen: &str) -> Self {
        self.events
            .insert(event.to_string(), EventAction::navigate_to(screen));
        self
    }

    /// Sets style overrides.
    pub fn with_style(mut self, style: NodeStyle) -> Self {
        self.style = style;
        self
    }

    /// Attaches a hover tooltip configuration (§1.20).
    pub fn with_tooltip(mut self, tooltip: TooltipConfig) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Opts this widget into showing its bound keyboard shortcut hint inline (§1.19).
    pub fn with_show_shortcut_hint(mut self, show: bool) -> Self {
        self.show_shortcut_hint = show;
        self
    }

    /// Opts this navigation widget into active-route highlighting when its
    /// `NavigateTo` target screen is currently active (§1.1).
    pub fn with_highlight_active_route(mut self, highlight: bool) -> Self {
        self.highlight_active_route = highlight;
        self
    }

    /// Returns the target screen name if this node has `highlight_active_route`
    /// enabled and an [`EventAction::NavigateTo`] binding.
    pub fn active_route_target(&self) -> Option<&str> {
        if !self.highlight_active_route {
            return None;
        }
        self.events.values().find_map(|action| match action {
            EventAction::NavigateTo { screen, .. } if !screen.is_empty() => Some(screen.as_str()),
            _ => None,
        })
    }

    /// Attaches form validation rules (§1.21).
    pub fn with_validation(mut self, rules: Vec<ValidationRule>) -> Self {
        self.validation = rules;
        self
    }

    /// Sets the form validation trigger (§1.21).
    pub fn with_validation_trigger(mut self, trigger: ValidationTrigger) -> Self {
        self.validation_trigger = trigger;
        self
    }

    /// Returns `true` if this node has an active (non-blank) tooltip.
    pub fn has_tooltip(&self) -> bool {
        self.tooltip.as_ref().is_some_and(TooltipConfig::is_active)
    }

    /// Returns `true` if this node has any explicit accessibility overrides.
    pub fn has_accessibility(&self) -> bool {
        !self.accessibility.is_empty()
    }

    /// Sets an explicit accessible label on this node (Phase 4).
    pub fn with_a11y_label(mut self, label: impl Into<String>) -> Self {
        self.accessibility.label = Some(label.into());
        self
    }

    /// Sets an explicit semantic accessibility role on this node (Phase 4).
    pub fn with_a11y_role(mut self, role: AccessibleRole) -> Self {
        self.accessibility.role = Some(role);
        self
    }

    /// Sets an explicit accessibility description on this node (Phase 4).
    pub fn with_a11y_description(mut self, description: impl Into<String>) -> Self {
        self.accessibility.description = Some(description.into());
        self
    }

    /// Marks this node as decorative / hidden from assistive technology (Phase 4).
    pub fn with_a11y_hidden(mut self, hidden: bool) -> Self {
        self.accessibility.hidden = hidden;
        self
    }

    /// Opts a non-natively-focusable node into keyboard Tab traversal (Phase 4).
    pub fn with_a11y_focusable(mut self, focusable: bool) -> Self {
        self.accessibility.focusable = focusable;
        self
    }

    /// Returns `true` if this node is a validatable input with at least one rule.
    pub fn has_validation(&self) -> bool {
        self.widget.supports_validation() && !self.validation.is_empty()
    }

    /// Returns `true` if this subtree contains at least one [`Widget::RouteOutlet`] node (§1.1).
    pub fn contains_route_outlet(&self) -> bool {
        matches!(self.widget, Widget::RouteOutlet)
            || self.children.iter().any(Self::contains_route_outlet)
            || self.states.values().any(Self::contains_route_outlet)
    }
}

/// Recursively assigns fresh IDs to every node in the subtree (including state subtrees).
fn assign_fresh_ids(node: &mut WidgetNode) {
    node.id = NodeId::new();
    for child in &mut node.children {
        assign_fresh_ids(child);
    }
    for variant in node.states.values_mut() {
        assign_fresh_ids(variant);
    }
}

// =============================================================================
// Screen
// =============================================================================

/// A named screen in the project — one page/view of the app.
///
/// Each screen has its own widget tree root. The project contains one or more
/// screens, and navigation events (`EventAction::NavigateTo`) switch between them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// Screen name (used in navigation references and generated code).
    pub name: String,

    /// The root widget tree for this screen.
    pub root: WidgetNode,

    /// Whether this is the start screen (shown on app launch).
    #[serde(default)]
    pub is_start: bool,

    /// Whether this screen is the project's shared layout shell (§1.1).
    ///
    /// A shell screen wraps routed full-page screens around its
    /// [`Widget::RouteOutlet`] slot so persistent chrome (nav bars, sidebars,
    /// status bars) stays mounted across navigation transitions.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_shell: bool,

    /// Whether this full-page screen renders inside the project's shared shell
    /// when one exists (defaults to `true`; set `false` for standalone routes
    /// like Login or Onboarding, §1.1).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub use_shell: bool,

    /// Viewport width in logical pixels.
    #[serde(default = "default_screen_width")]
    pub width: f32,

    /// Viewport height in logical pixels.
    #[serde(default = "default_screen_height")]
    pub height: f32,

    /// Optional manually dragged card position `[x, y]` in the Flow graph view.
    /// `None` uses the deterministic BFS auto-layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_position: Option<[f32; 2]>,

    /// Presentation style for this screen (`Replace` = full page, others = overlay §1.14).
    #[serde(default, skip_serializing_if = "ScreenPresentation::is_replace")]
    pub presentation: ScreenPresentation,

    /// Whether tapping the dimmed backdrop dismisses this overlay screen.
    /// `None` uses the presentation style's default (`true` for Modal/Sheet/Drawer,
    /// `false` for Fullscreen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dismiss_on_backdrop: Option<bool>,

    /// Design-time only: which screen renders dimmed underneath this overlay on
    /// the canvas. `None` defaults to the project's start screen. Not exported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_underneath: Option<String>,
}

fn default_screen_width() -> f32 {
    480.0
}

fn default_screen_height() -> f32 {
    720.0
}

impl Screen {
    /// Creates a new screen with the given name and an empty VStack root.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            root: WidgetNode::new(Widget::VStack { gap: Some(8.0) }),
            is_start: false,
            is_shell: false,
            use_shell: true,
            width: default_screen_width(),
            height: default_screen_height(),
            flow_position: None,
            presentation: ScreenPresentation::Replace,
            dismiss_on_backdrop: None,
            preview_underneath: None,
        }
    }

    /// Creates a new start screen.
    pub fn start(name: &str) -> Self {
        Self {
            is_start: true,
            ..Self::new(name)
        }
    }

    /// Creates a new shared layout shell screen pre-populated with a persistent
    /// header bar and a [`Widget::RouteOutlet`] slot (§1.1).
    pub fn new_shell(name: &str) -> Self {
        let header = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_name("Shell Nav Bar")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                padding: Some(Edges::Individual {
                    top: 8.0,
                    right: 12.0,
                    bottom: 8.0,
                    left: 12.0,
                }),
                ..Default::default()
            })
            .with_children(vec![
                WidgetNode::new(Widget::Label {
                    text: "App".to_string(),
                })
                .with_name("App Title")
                .with_style(NodeStyle {
                    font_weight: Some(FontWeight::Bold),
                    text_tier: Some(TextTier::Subheading),
                    ..Default::default()
                }),
                WidgetNode::new(Widget::Spacer { min_size: None }),
            ]);

        let outlet = WidgetNode::new(Widget::RouteOutlet)
            .with_name("Route Content")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                flex_grow: Some(1.0),
                ..Default::default()
            });

        let root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
            .with_name("Shell Root")
            .with_children(vec![header, outlet]);

        Self {
            name: name.to_string(),
            root,
            is_start: false,
            is_shell: true,
            use_shell: false,
            ..Self::new(name)
        }
    }

    /// Returns `true` if this screen's widget tree contains a [`Widget::RouteOutlet`].
    pub fn has_route_outlet(&self) -> bool {
        self.root.contains_route_outlet()
    }

    /// Creates a new overlay screen with the given [`ScreenPresentation`] and a
    /// sensible starter widget tree (header with title + Dismiss button + body).
    pub fn new_overlay(name: &str, presentation: ScreenPresentation) -> Self {
        let mut close_btn = WidgetNode::new(Widget::Button {
            text: "Close".to_string(),
            variant: ButtonVariant::Ghost,
            icon: None,
        })
        .with_name("Close Button");
        close_btn
            .events
            .insert("on_click".to_string(), EventAction::dismiss_overlay());

        let header = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_name("Overlay Header")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                ..Default::default()
            })
            .with_children(vec![
                WidgetNode::new(Widget::Label {
                    text: name.to_string(),
                })
                .with_name("Title")
                .with_style(NodeStyle {
                    font_weight: Some(FontWeight::Bold),
                    text_tier: Some(TextTier::Subheading),
                    ..Default::default()
                }),
                WidgetNode::new(Widget::Spacer { min_size: None }),
                close_btn,
            ]);

        let body = WidgetNode::new(Widget::Label {
            text: "Add overlay content here.".to_string(),
        })
        .with_name("Description")
        .with_style(NodeStyle {
            text_tier: Some(TextTier::Body),
            ..Default::default()
        });

        let root = match &presentation {
            ScreenPresentation::Sheet { .. } => WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Uniform(16.0)),
                    ..Default::default()
                })
                .with_children(vec![header, body]),
            ScreenPresentation::Drawer { .. } | ScreenPresentation::Fullscreen => {
                WidgetNode::new(Widget::Panel { glass: None })
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        height: Some(Dimension::Percent(100.0)),
                        padding: Some(Edges::Uniform(16.0)),
                        ..Default::default()
                    })
                    .with_children(vec![header, body])
            }
            _ => WidgetNode::new(Widget::Panel { glass: None })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Uniform(16.0)),
                    corner_radius: Some(12.0),
                    ..Default::default()
                })
                .with_children(vec![header, body]),
        };

        Self {
            name: name.to_string(),
            root,
            is_start: false,
            is_shell: false,
            use_shell: false,
            width: default_screen_width(),
            height: default_screen_height(),
            flow_position: None,
            presentation,
            dismiss_on_backdrop: None,
            preview_underneath: None,
        }
    }

    /// Whether this screen is presented as an overlay (Modal / Sheet / Drawer / Fullscreen).
    pub fn is_overlay(&self) -> bool {
        self.presentation.is_overlay()
    }

    /// Whether this screen is presented as a secondary desktop OS window.
    pub fn is_window(&self) -> bool {
        self.presentation.is_window()
    }

    /// Resolved title for a secondary window screen: the explicit window title
    /// when non-blank, otherwise the screen name.
    pub fn effective_window_title(&self) -> &str {
        if let ScreenPresentation::Window { title: Some(t), .. } = &self.presentation {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
        &self.name
    }

    /// Effective backdrop-tap dismiss policy: explicit override if set,
    /// otherwise the presentation style's default.
    pub fn effective_dismiss_on_backdrop(&self) -> bool {
        self.dismiss_on_backdrop
            .unwrap_or_else(|| self.presentation.default_dismiss_on_backdrop())
    }
}
