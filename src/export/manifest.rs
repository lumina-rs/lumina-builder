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

use super::idents::IdentMap;

/// A named event that maps to a user-owned handler function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportEvent {
    /// The user-facing event name (what the diff reports).
    pub name: String,
    /// The generated handler function (`crate::app::{handler_fn}`) the user owns.
    pub handler_fn: String,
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
}

impl ExportManifest {
    /// Derives the manifest from a project's resolved identifiers.
    pub(super) fn from_idents(idents: &IdentMap) -> Self {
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
        }
    }

    /// Whether this change calls for the user to edit `app.rs` (vs. purely
    /// informational), so the UI can rank or filter what it shows.
    pub fn needs_action(&self) -> bool {
        matches!(
            self,
            ExportChange::StartScreenChanged { .. }
                | ExportChange::EventAdded { .. }
                | ExportChange::EventRemoved { .. }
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
}
