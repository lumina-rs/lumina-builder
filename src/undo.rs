//! Undo/Redo — snapshot-based command history for the builder.
//!
//! Every user action that mutates the project pushes a snapshot of the
//! previous state onto the undo stack. Undo restores that snapshot (pushing
//! the current state onto the redo stack). Redo reverses an undo.
//!
//! The stack has a bounded depth to cap memory usage — at typical design
//! complexity (~50 widgets, ~20 KB per snapshot), 200 levels is ~4 MB.

use std::time::Duration;
use web_time::Instant;

use crate::description::Project;

/// Default maximum undo depth.
const DEFAULT_MAX_DEPTH: usize = 200;

/// Rapid edits carrying the same coalesce key within this window fold into one undo step.
const COALESCE_WINDOW: Duration = Duration::from_millis(800);

/// Snapshot-based undo/redo stack.
///
/// Stores full `Project` clones. This is simple and correct — operational
/// transforms or structural diffs would save memory but add complexity
/// disproportionate to the data size of a typical design project.
#[derive(Debug, Clone)]
pub struct UndoStack {
    /// Previous states (most recent at the end).
    past: Vec<Project>,

    /// States undone past the current (most recent undo at the end).
    future: Vec<Project>,

    /// Maximum number of undo levels to retain.
    max_depth: usize,

    /// Last coalesced edit key and timestamp (cleared on discrete pushes or undo/redo).
    last_coalesce: Option<(String, Instant)>,
}

impl UndoStack {
    /// Creates a new empty undo stack with the default depth limit.
    pub fn new() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            max_depth: DEFAULT_MAX_DEPTH,
            last_coalesce: None,
        }
    }

    /// Creates a new empty undo stack with a custom depth limit.
    #[cfg(test)]
    pub fn with_max_depth(max_depth: usize) -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            max_depth: max_depth.max(1),
            last_coalesce: None,
        }
    }

    /// Pushes the current project state as a snapshot before a mutation.
    ///
    /// Call this *before* applying the change. The snapshot represents
    /// the state the user can return to via undo.
    ///
    /// Clears the redo stack — once a new action is taken, the undone
    /// future is discarded.
    pub fn push(&mut self, snapshot: Project) {
        self.last_coalesce = None;
        self.future.clear();
        self.past.push(snapshot);

        // Trim oldest entries if we've exceeded the depth limit.
        if self.past.len() > self.max_depth {
            let excess = self.past.len() - self.max_depth;
            self.past.drain(..excess);
        }
    }

    /// Like [`Self::push`], but folds rapid consecutive edits with the same
    /// `key` (e.g. typing in one text field) into a single undo entry.
    pub fn push_coalesced(&mut self, key: &str, snapshot: Project) {
        let now = Instant::now();
        self.future.clear();
        if let Some((ref prev_key, ref mut prev_at)) = self.last_coalesce
            && prev_key == key
            && now.saturating_duration_since(*prev_at) < COALESCE_WINDOW
            && !self.past.is_empty()
        {
            *prev_at = now;
            return;
        }
        self.past.push(snapshot);
        if self.past.len() > self.max_depth {
            let excess = self.past.len() - self.max_depth;
            self.past.drain(..excess);
        }
        self.last_coalesce = Some((key.to_string(), now));
    }

    /// Undoes the last action, returning the restored project state.
    ///
    /// `current` is the project state *before* undoing — it gets pushed
    /// onto the redo stack so the user can redo later.
    ///
    /// Returns `None` if there's nothing to undo.
    pub fn undo(&mut self, current: Project) -> Option<Project> {
        self.last_coalesce = None;
        let restored = self.past.pop()?;
        self.future.push(current);
        Some(restored)
    }

    /// Redoes the last undone action, returning the restored project state.
    ///
    /// `current` is the project state *before* redoing — it gets pushed
    /// onto the undo stack.
    ///
    /// Returns `None` if there's nothing to redo.
    pub fn redo(&mut self, current: Project) -> Option<Project> {
        self.last_coalesce = None;
        let restored = self.future.pop()?;
        self.past.push(current);
        Some(restored)
    }

    /// Returns `true` if there are actions that can be undone.
    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    /// Returns `true` if there are actions that can be redone.
    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Returns the number of undo levels available.
    #[cfg(test)]
    pub fn undo_depth(&self) -> usize {
        self.past.len()
    }

    /// Returns the number of redo levels available.
    #[cfg(test)]
    pub fn redo_depth(&self) -> usize {
        self.future.len()
    }

    /// Clears all undo and redo history.
    pub fn clear(&mut self) {
        self.last_coalesce = None;
        self.past.clear();
        self.future.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::Project;

    fn project(name: &str) -> Project {
        Project::new(name)
    }

    #[test]
    fn empty_stack_cannot_undo_or_redo() {
        let stack = UndoStack::new();
        assert!(!stack.can_undo());
        assert!(!stack.can_redo());
        assert_eq!(stack.undo_depth(), 0);
        assert_eq!(stack.redo_depth(), 0);
    }

    #[test]
    fn push_then_undo_restores_snapshot() {
        let mut stack = UndoStack::new();
        let v1 = project("v1");
        let v2 = project("v2");

        // User is at v1, about to change to v2.
        stack.push(v1.clone());
        // Now the project is v2.

        assert!(stack.can_undo());
        assert!(!stack.can_redo());

        // Undo: pass current state (v2), get back v1.
        let restored = stack.undo(v2.clone()).unwrap();
        assert_eq!(restored.metadata.name, "v1");

        // Now we can redo but not undo.
        assert!(!stack.can_undo());
        assert!(stack.can_redo());
    }

    #[test]
    fn undo_then_redo_restores_forward_state() {
        let mut stack = UndoStack::new();
        let v1 = project("v1");
        let v2 = project("v2");

        stack.push(v1.clone());
        let restored = stack.undo(v2.clone()).unwrap();
        assert_eq!(restored.metadata.name, "v1");

        // Redo: pass current (v1), get back v2.
        let redone = stack.redo(restored).unwrap();
        assert_eq!(redone.metadata.name, "v2");

        assert!(stack.can_undo());
        assert!(!stack.can_redo());
    }

    #[test]
    fn new_action_clears_redo_stack() {
        let mut stack = UndoStack::new();
        let v1 = project("v1");
        let v2 = project("v2");

        stack.push(v1.clone());
        // Undo to v1.
        let _restored = stack.undo(v2.clone()).unwrap();

        // New action from v1. This should clear the redo stack.
        stack.push(project("v1"));

        assert!(!stack.can_redo());
        assert!(stack.can_undo());
    }

    #[test]
    fn max_depth_trims_oldest_entries() {
        let mut stack = UndoStack::with_max_depth(3);

        for i in 0..5 {
            stack.push(project(&format!("v{i}")));
        }

        assert_eq!(stack.undo_depth(), 3);

        // The oldest two (v0, v1) should have been trimmed.
        // Remaining: v2, v3, v4.
        let current = project("v5");
        let r1 = stack.undo(current).unwrap();
        assert_eq!(r1.metadata.name, "v4");

        let r2 = stack.undo(r1).unwrap();
        assert_eq!(r2.metadata.name, "v3");

        let r3 = stack.undo(r2).unwrap();
        assert_eq!(r3.metadata.name, "v2");

        assert!(!stack.can_undo());
    }

    #[test]
    fn multiple_undo_redo_round_trip() {
        let mut stack = UndoStack::new();
        let v1 = project("v1");
        let v2 = project("v2");
        let v3 = project("v3");

        // v1 → v2 → v3
        stack.push(v1.clone());
        stack.push(v2.clone());

        assert_eq!(stack.undo_depth(), 2);

        // Undo twice: v3 → v2 → v1
        let r1 = stack.undo(v3.clone()).unwrap();
        assert_eq!(r1.metadata.name, "v2");

        let r2 = stack.undo(r1).unwrap();
        assert_eq!(r2.metadata.name, "v1");

        assert!(!stack.can_undo());
        assert_eq!(stack.redo_depth(), 2);

        // Redo twice: v1 → v2 → v3
        let r3 = stack.redo(r2).unwrap();
        assert_eq!(r3.metadata.name, "v2");

        let r4 = stack.redo(r3).unwrap();
        assert_eq!(r4.metadata.name, "v3");

        assert!(!stack.can_redo());
        assert_eq!(stack.undo_depth(), 2);
    }

    #[test]
    fn clear_empties_both_stacks() {
        let mut stack = UndoStack::new();
        stack.push(project("v1"));
        stack.push(project("v2"));
        let _ = stack.undo(project("v3"));

        assert!(stack.can_undo());
        assert!(stack.can_redo());

        stack.clear();

        assert!(!stack.can_undo());
        assert!(!stack.can_redo());
        assert_eq!(stack.undo_depth(), 0);
        assert_eq!(stack.redo_depth(), 0);
    }

    #[test]
    fn undo_on_empty_returns_none() {
        let mut stack = UndoStack::new();
        assert!(stack.undo(project("current")).is_none());
    }

    #[test]
    fn redo_on_empty_returns_none() {
        let mut stack = UndoStack::new();
        assert!(stack.redo(project("current")).is_none());
    }

    #[test]
    fn max_depth_of_one() {
        let mut stack = UndoStack::with_max_depth(1);
        stack.push(project("v1"));
        stack.push(project("v2"));

        assert_eq!(stack.undo_depth(), 1);

        let restored = stack.undo(project("v3")).unwrap();
        assert_eq!(restored.metadata.name, "v2");
        assert!(!stack.can_undo());
    }

    #[test]
    fn push_coalesced_folds_rapid_same_key_edits_into_one_undo_step() {
        let mut stack = UndoStack::new();
        stack.push_coalesced("text:node1:Label", project("before"));
        stack.push_coalesced("text:node1:Label", project("b"));
        stack.push_coalesced("text:node1:Label", project("be"));
        assert_eq!(stack.undo_depth(), 1);

        // Switching keys starts a new undo entry.
        stack.push_coalesced("text:node1:Placeholder", project("best"));
        assert_eq!(stack.undo_depth(), 2);

        let r1 = stack.undo(project("final")).unwrap();
        assert_eq!(r1.metadata.name, "best");
        let r2 = stack.undo(r1).unwrap();
        assert_eq!(r2.metadata.name, "before");
    }
}
