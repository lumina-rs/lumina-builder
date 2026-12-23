//! The export manifest and re-export diffing.
//!
//! `ui.rs` and `main.rs` are regenerated wholesale on every export, but `app.rs`
//! is user-owned and never edited. To keep the user informed without touching
//! their code, the builder records a small [`ExportManifest`] of what it last
//! generated and, on re-export, [`diff`]s it against the new one to surface the
//! changes that need attention in `app.rs` (design §8).
//!
//! Because navigation is wired directly (not routed through a handler), screen
//! changes never strand a handler — only the start-screen seed in
//! `AppState::new`, or the handler set, can drift, and that is what the diff
//! flags.

use serde::{Deserialize, Serialize};

use crate::description::Project;

use super::idents::IdentMap;

/// A named event that maps to a user-owned handler function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportEvent {
    /// The user-facing event name (what the diff reports).
    pub name: String,
    /// The generated handler function (`crate::app::{handler_fn}`) the user owns.
    pub handler_fn: String,
}

/// One stateful node's generated enum and `UiState` signal field (§1.16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportNodeState {
    /// The node's display name.
    pub node_label: String,
    /// The generated enum type in `ui.rs` (e.g. `TaskListState`).
    pub enum_name: String,
    /// The `Signal<Enum>` field name on `UiState` (e.g. `task_list_state`).
    pub field_name: String,
    /// Named enum variants excluding `Default` (e.g. `["Empty", "Error", "Loading"]`).
    pub variants: Vec<String>,
}

/// One custom widget slot recorded in the manifest (`src/slots.rs`, §1.12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSlot {
    /// The slot's display/type name (`Widget::Custom::type_name`).
    pub name: String,
    /// The snake_case function name in `slots.rs`.
    pub slot_fn: String,
}

/// A snapshot of the user-facing surface of one export: the screens, which one
/// is the start screen, and the named events. Stored alongside the exported
/// project and compared on re-export.
///
/// Screens and events are keyed by display name (not generated ident) because
/// that is what the user sees and what the diff messages reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportManifest {
    /// Screen display names, in project order.
    pub screens: Vec<String>,
    /// The start screen's display name, or `None` for an empty project.
    pub start_screen: Option<String>,
    /// Named events (each with its handler fn), in first-use order.
    pub events: Vec<ExportEvent>,
    /// Whether `UiState` (and `AppState::ui`) is present in this export.
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_reaction_state: bool,
    /// Whether generated `main.rs` delegates `.on_setup(...)` to `app::on_setup`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_setup_hook: bool,
    /// Reachable events that have a configured toast reaction.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toasted_events: Vec<String>,
    /// Reachable events that have a configured confirmation guard.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guarded_events: Vec<String>,
    /// Display strings (`"combo → event"`) for configured app keyboard shortcuts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shortcuts: Vec<String>,
    /// Reaction event names configured on the project that no trigger reaches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orphaned_reactions: Vec<String>,
    /// Stateful widget nodes with generated state enums and `UiState` signals (§1.16).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub node_states: Vec<ExportNodeState>,
    /// Unmanifested custom widget slots backed by `src/slots.rs` (§1.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<ExportSlot>,
    /// Design lint quality summary recorded at export time (§1.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lint_summary: Option<crate::design_lint::ExportLintSummary>,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl ExportManifest {
    /// Derives the manifest from a project, its resolved identifiers, and
    /// whether the export emitted `UiState`.
    pub(super) fn from_project(
        project: &Project,
        idents: &IdentMap,
        has_ui_state: bool,
        node_state_fields: &std::collections::HashMap<String, String>,
    ) -> Self {
        let mut toasted_events = Vec::new();
        let mut guarded_events = Vec::new();
        let mut orphaned_reactions = Vec::new();

        for event in project.toast_reactions.keys() {
            if idents.has_handler(event) {
                toasted_events.push(event.clone());
            } else if !orphaned_reactions.contains(event) {
                orphaned_reactions.push(event.clone());
            }
        }
        for event in project.confirmation_guards.keys() {
            if idents.has_handler(event) {
                guarded_events.push(event.clone());
            } else if !orphaned_reactions.contains(event) {
                orphaned_reactions.push(event.clone());
            }
        }
        let shortcuts = project
            .keyboard_shortcuts
            .iter()
            .map(|sc| format!("{} \u{2192} {}", sc.display_string(), sc.event))
            .collect();
        let node_states = idents
            .node_states()
            .iter()
            .map(|ns| ExportNodeState {
                node_label: ns.node_label.clone(),
                enum_name: ns.enum_name.clone(),
                field_name: node_state_fields
                    .get(&ns.node_id)
                    .cloned()
                    .unwrap_or_else(|| ns.field_base.clone()),
                variants: ns.variants.iter().map(|(_, v)| v.clone()).collect(),
            })
            .collect();

        let slots = idents
            .slots()
            .iter()
            .map(|s| ExportSlot {
                name: s.type_name.clone(),
                slot_fn: s.fn_name.clone(),
            })
            .collect();

        Self {
            screens: idents.screens().iter().map(|s| s.name.clone()).collect(),
            start_screen: idents.start().map(|s| s.name.clone()),
            events: idents
                .handlers()
                .iter()
                .map(|h| ExportEvent {
                    name: h.name.clone(),
                    handler_fn: h.fn_name.clone(),
                })
                .collect(),
            has_reaction_state: has_ui_state,
            has_setup_hook: true,
            toasted_events,
            guarded_events,
            shortcuts,
            orphaned_reactions,
            node_states,
            slots,
            lint_summary: Some(
                crate::design_lint::evaluate_project(project, None).export_summary(),
            ),
        }
    }
}

/// A single change between two exports, surfaced to the user on re-export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportChange {
    /// A screen was added. The `view` match is regenerated, so no user action is
    /// needed unless it became the start screen (see [`StartScreenChanged`]).
    ///
    /// [`StartScreenChanged`]: ExportChange::StartScreenChanged
    ScreenAdded(String),
    /// A screen was removed.
    ScreenRemoved(String),
    /// The start screen changed (added, removed, or moved). The seed in
    /// `AppState::new` is user-owned and may need updating.
    StartScreenChanged {
        /// The previous start screen, if any.
        previous: Option<String>,
        /// The new start screen, if any.
        current: Option<String>,
    },
    /// A named event was added — its handler must be added to `app.rs` or the
    /// regenerated `ui.rs` will not compile.
    EventAdded {
        /// The event's display name.
        name: String,
        /// The handler function `ui.rs` now calls.
        handler_fn: String,
    },
    /// A named event was removed — its handler in `app.rs` is now unused.
    EventRemoved {
        /// The event's display name.
        name: String,
        /// The handler function that is now dead.
        handler_fn: String,
    },
    /// `UiState` was introduced to a project previously exported without it.
    /// The user must add `pub ui: UiState` to `AppState` in `app.rs` once.
    ReactionStateIntroduced,
    /// `app::on_setup` was introduced to a project previously exported before
    /// `main.rs` wired `.on_setup(...)`. The user must add `pub fn on_setup`
    /// to `app.rs` once.
    SetupHookIntroduced,
    /// A toast reaction was added for an event (regenerated in `ui.rs`).
    ToastReactionAdded(String),
    /// A toast reaction was removed for an event (regenerated in `ui.rs`).
    ToastReactionRemoved(String),
    /// A confirmation guard was added for an event (regenerated in `ui.rs`).
    GuardAdded(String),
    /// A confirmation guard was removed for an event (regenerated in `ui.rs`).
    GuardRemoved(String),
    /// A keyboard shortcut was added (regenerated in `main.rs`).
    ShortcutAdded(String),
    /// A keyboard shortcut was removed (regenerated in `main.rs`).
    ShortcutRemoved(String),
    /// A reaction is keyed to an event that no widget, shortcut, or reaction
    /// triggers.
    OrphanedReaction {
        /// The unreachable event name.
        event: String,
    },
    /// A stateful node enum + `UiState` signal was added (§1.16).
    NodeStateAdded {
        enum_name: String,
        field_name: String,
    },
    /// A stateful node enum + `UiState` signal was removed (§1.16).
    NodeStateRemoved {
        enum_name: String,
        field_name: String,
    },
    /// The set of variants on a stateful node enum changed (§1.16).
    NodeStateVariantsChanged {
        enum_name: String,
        variants: Vec<String>,
    },
    /// A custom widget slot was added — its function must be added to `slots.rs` (§1.12).
    SlotAdded { name: String, slot_fn: String },
    /// A custom widget slot was removed — its function in `slots.rs` is now unused (§1.12).
    SlotRemoved { name: String, slot_fn: String },
}

impl ExportChange {
    /// A human-readable, actionable description (design §8).
    pub fn message(&self) -> String {
        match self {
            ExportChange::ScreenAdded(name) => {
                format!("Screen `{name}` added - its arm in `view` is generated automatically.")
            }
            ExportChange::ScreenRemoved(name) => format!("Screen `{name}` removed."),
            ExportChange::StartScreenChanged { previous, current } => match (previous, current) {
                (Some(prev), Some(cur)) => format!(
                    "Start screen is now `{cur}` (was `{prev}`) - update `AppState::new` in app.rs."
                ),
                (None, Some(cur)) => {
                    format!("Start screen is now `{cur}` - update `AppState::new` in app.rs.")
                }
                (Some(prev), None) => format!(
                    "Start screen `{prev}` no longer exists - update `AppState::new` in app.rs."
                ),
                (None, None) => "Start screen changed.".to_string(),
            },
            ExportChange::EventAdded { name, handler_fn } => format!(
                "New event `{name}` - add `pub fn {handler_fn}(state: &AppState)` to app.rs."
            ),
            ExportChange::EventRemoved { name, handler_fn } => format!(
                "Event `{name}` removed - its handler `fn {handler_fn}` in app.rs is now unused."
            ),
            ExportChange::ReactionStateIntroduced => {
                "UI/reaction state added - add `pub ui: UiState` to `AppState` and `ui: UiState::new()` to `AppState::new` in app.rs.".to_string()
            }
            ExportChange::SetupHookIntroduced => {
                "Setup hook added - add `use lumina_ui::SetupContext;` and `pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}` to app.rs.".to_string()
            }
            ExportChange::ToastReactionAdded(event) => {
                format!("Toast reaction added for `{event}` (regenerated in ui.rs).")
            }
            ExportChange::ToastReactionRemoved(event) => {
                format!("Toast reaction removed for `{event}` (regenerated in ui.rs).")
            }
            ExportChange::GuardAdded(event) => {
                format!("Confirmation guard added for `{event}` (regenerated in ui.rs).")
            }
            ExportChange::GuardRemoved(event) => {
                format!("Confirmation guard removed for `{event}` (regenerated in ui.rs).")
            }
            ExportChange::ShortcutAdded(desc) => {
                format!("Shortcut added: {desc} (regenerated in main.rs).")
            }
            ExportChange::ShortcutRemoved(desc) => {
                format!("Shortcut removed: {desc} (regenerated in main.rs).")
            }
            ExportChange::OrphanedReaction { event } => {
                format!("Reaction for `{event}` has no trigger (unused in ui.rs).")
            }
            ExportChange::NodeStateAdded {
                enum_name,
                field_name,
            } => format!(
                "Node state `{enum_name}` added - transition via `state.ui.{field_name}.set({enum_name}::...)` in app.rs."
            ),
            ExportChange::NodeStateRemoved {
                enum_name,
                field_name,
            } => format!(
                "Node state `{enum_name}` removed - `state.ui.{field_name}` was removed from ui.rs."
            ),
            ExportChange::NodeStateVariantsChanged {
                enum_name,
                variants,
            } => {
                if variants.is_empty() {
                    format!("Node state `{enum_name}` variants updated (Default) in ui.rs.")
                } else {
                    format!(
                        "Node state `{enum_name}` variants updated (Default, {}) in ui.rs.",
                        variants.join(", ")
                    )
                }
            }
            ExportChange::SlotAdded { name, slot_fn } => format!(
                "New custom slot `{name}` - add `pub fn {slot_fn}(state: &AppState) -> View` to slots.rs."
            ),
            ExportChange::SlotRemoved { name, slot_fn } => format!(
                "Custom slot `{name}` removed - `fn {slot_fn}` in slots.rs is now unused."
            ),
        }
    }

    /// Whether this change calls for the user to edit `app.rs` or `slots.rs`
    /// (vs. purely informational), so the UI can rank or filter what it shows.
    pub fn needs_action(&self) -> bool {
        matches!(
            self,
            ExportChange::StartScreenChanged { .. }
                | ExportChange::EventAdded { .. }
                | ExportChange::EventRemoved { .. }
                | ExportChange::ReactionStateIntroduced
                | ExportChange::SetupHookIntroduced
                | ExportChange::NodeStateRemoved { .. }
                | ExportChange::SlotAdded { .. }
                | ExportChange::SlotRemoved { .. }
        )
    }
}

/// Diffs a previous export against the current one, producing the changes worth
/// reporting. The order is stable — screens (added then removed), the start
/// screen, then events (added then removed) — so callers can render it directly.
/// Events are matched by name.
pub fn diff(previous: &ExportManifest, current: &ExportManifest) -> Vec<ExportChange> {
    let mut changes = Vec::new();

    for name in &current.screens {
        if !previous.screens.contains(name) {
            changes.push(ExportChange::ScreenAdded(name.clone()));
        }
    }
    for name in &previous.screens {
        if !current.screens.contains(name) {
            changes.push(ExportChange::ScreenRemoved(name.clone()));
        }
    }

    if previous.start_screen != current.start_screen {
        changes.push(ExportChange::StartScreenChanged {
            previous: previous.start_screen.clone(),
            current: current.start_screen.clone(),
        });
    }

    for event in &current.events {
        if !previous.events.iter().any(|e| e.name == event.name) {
            changes.push(ExportChange::EventAdded {
                name: event.name.clone(),
                handler_fn: event.handler_fn.clone(),
            });
        }
    }
    for event in &previous.events {
        if !current.events.iter().any(|e| e.name == event.name) {
            changes.push(ExportChange::EventRemoved {
                name: event.name.clone(),
                handler_fn: event.handler_fn.clone(),
            });
        }
    }

    if !previous.has_reaction_state && current.has_reaction_state {
        changes.push(ExportChange::ReactionStateIntroduced);
    }
    if !previous.has_setup_hook && current.has_setup_hook {
        changes.push(ExportChange::SetupHookIntroduced);
    }

    for event in &current.toasted_events {
        if !previous.toasted_events.contains(event) {
            changes.push(ExportChange::ToastReactionAdded(event.clone()));
        }
    }
    for event in &previous.toasted_events {
        if !current.toasted_events.contains(event) {
            changes.push(ExportChange::ToastReactionRemoved(event.clone()));
        }
    }

    for event in &current.guarded_events {
        if !previous.guarded_events.contains(event) {
            changes.push(ExportChange::GuardAdded(event.clone()));
        }
    }
    for event in &previous.guarded_events {
        if !current.guarded_events.contains(event) {
            changes.push(ExportChange::GuardRemoved(event.clone()));
        }
    }

    for sc in &current.shortcuts {
        if !previous.shortcuts.contains(sc) {
            changes.push(ExportChange::ShortcutAdded(sc.clone()));
        }
    }
    for sc in &previous.shortcuts {
        if !current.shortcuts.contains(sc) {
            changes.push(ExportChange::ShortcutRemoved(sc.clone()));
        }
    }

    for event in &current.orphaned_reactions {
        changes.push(ExportChange::OrphanedReaction {
            event: event.clone(),
        });
    }

    for ns in &current.node_states {
        match previous
            .node_states
            .iter()
            .find(|p| p.enum_name == ns.enum_name)
        {
            None => changes.push(ExportChange::NodeStateAdded {
                enum_name: ns.enum_name.clone(),
                field_name: ns.field_name.clone(),
            }),
            Some(prev) if prev.variants != ns.variants => {
                changes.push(ExportChange::NodeStateVariantsChanged {
                    enum_name: ns.enum_name.clone(),
                    variants: ns.variants.clone(),
                });
            }
            Some(_) => {}
        }
    }
    for prev in &previous.node_states {
        if !current
            .node_states
            .iter()
            .any(|ns| ns.enum_name == prev.enum_name)
        {
            changes.push(ExportChange::NodeStateRemoved {
                enum_name: prev.enum_name.clone(),
                field_name: prev.field_name.clone(),
            });
        }
    }

    for slot in &current.slots {
        if !previous.slots.iter().any(|p| p.name == slot.name) {
            changes.push(ExportChange::SlotAdded {
                name: slot.name.clone(),
                slot_fn: slot.slot_fn.clone(),
            });
        }
    }
    for prev in &previous.slots {
        if !current.slots.iter().any(|s| s.name == prev.name) {
            changes.push(ExportChange::SlotRemoved {
                name: prev.name.clone(),
                slot_fn: prev.slot_fn.clone(),
            });
        }
    }

    changes
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn event(name: &str, handler_fn: &str) -> ExportEvent {
        ExportEvent {
            name: name.to_string(),
            handler_fn: handler_fn.to_string(),
        }
    }

    fn manifest(screens: &[&str], start: Option<&str>, events: Vec<ExportEvent>) -> ExportManifest {
        ExportManifest {
            screens: screens.iter().map(|s| s.to_string()).collect(),
            start_screen: start.map(|s| s.to_string()),
            events,
            has_reaction_state: false,
            has_setup_hook: true,
            toasted_events: Vec::new(),
            guarded_events: Vec::new(),
            shortcuts: Vec::new(),
            orphaned_reactions: Vec::new(),
            node_states: Vec::new(),
            slots: Vec::new(),
            lint_summary: None,
        }
    }

    #[test]
    fn identical_manifests_have_no_changes() {
        let m = manifest(
            &["Home", "Settings"],
            Some("Home"),
            vec![event("Saved", "saved")],
        );
        assert!(diff(&m, &m).is_empty());
    }

    #[test]
    fn detects_added_and_removed_screens() {
        let prev = manifest(&["Home", "Settings"], Some("Home"), vec![]);
        let next = manifest(&["Home", "Profile"], Some("Home"), vec![]);
        let changes = diff(&prev, &next);
        assert_eq!(
            changes,
            vec![
                ExportChange::ScreenAdded("Profile".to_string()),
                ExportChange::ScreenRemoved("Settings".to_string()),
            ]
        );
        assert!(!changes[0].needs_action());
    }

    #[test]
    fn detects_event_changes_with_actionable_text() {
        let prev = manifest(&["Home"], Some("Home"), vec![event("Saved", "saved")]);
        let next = manifest(
            &["Home"],
            Some("Home"),
            vec![event("Submitted", "submitted")],
        );
        let changes = diff(&prev, &next);
        assert_eq!(
            changes,
            vec![
                ExportChange::EventAdded {
                    name: "Submitted".to_string(),
                    handler_fn: "submitted".to_string(),
                },
                ExportChange::EventRemoved {
                    name: "Saved".to_string(),
                    handler_fn: "saved".to_string(),
                },
            ]
        );
        assert!(changes[0].needs_action());
        assert_eq!(
            changes[0].message(),
            "New event `Submitted` - add `pub fn submitted(state: &AppState)` to app.rs."
        );
        assert_eq!(
            changes[1].message(),
            "Event `Saved` removed - its handler `fn saved` in app.rs is now unused."
        );
    }

    #[test]
    fn flags_stale_start_screen_seed() {
        let prev = manifest(&["Home", "Settings"], Some("Home"), vec![]);
        let next = manifest(&["Settings"], Some("Settings"), vec![]);
        let changes = diff(&prev, &next);
        assert!(changes.contains(&ExportChange::StartScreenChanged {
            previous: Some("Home".to_string()),
            current: Some("Settings".to_string()),
        }));
        let start_change = changes
            .iter()
            .find(|c| matches!(c, ExportChange::StartScreenChanged { .. }))
            .expect("start change present");
        assert!(start_change.needs_action());
        assert_eq!(
            start_change.message(),
            "Start screen is now `Settings` (was `Home`) - update `AppState::new` in app.rs."
        );
    }

    #[test]
    fn detects_reaction_state_introduction_and_reaction_diffs() {
        let prev = manifest(
            &["Home"],
            Some("Home"),
            vec![event("DeleteItem", "delete_item")],
        );
        let mut next = prev.clone();
        next.has_reaction_state = true;
        next.toasted_events.push("DeleteItem".to_string());
        next.guarded_events.push("DeleteItem".to_string());
        next.shortcuts.push("⌘Delete → DeleteItem".to_string());
        next.orphaned_reactions.push("Stale".to_string());

        let changes = diff(&prev, &next);
        assert!(changes.contains(&ExportChange::ReactionStateIntroduced));
        assert!(ExportChange::ReactionStateIntroduced.needs_action());
        assert!(changes.contains(&ExportChange::ToastReactionAdded("DeleteItem".to_string())));
        assert!(!ExportChange::ToastReactionAdded("DeleteItem".to_string()).needs_action());
        assert!(changes.contains(&ExportChange::GuardAdded("DeleteItem".to_string())));
        assert!(changes.contains(&ExportChange::ShortcutAdded(
            "⌘Delete → DeleteItem".to_string()
        )));
        assert!(changes.contains(&ExportChange::OrphanedReaction {
            event: "Stale".to_string()
        }));
    }

    #[test]
    fn detects_setup_hook_introduction_from_legacy_manifest() {
        let mut prev = manifest(&["Home"], Some("Home"), vec![]);
        prev.has_setup_hook = false;
        let next = manifest(&["Home"], Some("Home"), vec![]);
        let changes = diff(&prev, &next);
        assert_eq!(changes, vec![ExportChange::SetupHookIntroduced]);
        assert!(ExportChange::SetupHookIntroduced.needs_action());
        assert!(changes[0].message().contains("pub fn on_setup"));
    }
}
