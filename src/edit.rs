//! Committing an edit to the project.
//!
//! Every change the user makes to a project goes through [`commit`], which
//! applies it only if the project it leaves is one the builder can hold
//! (`crate::validation`). That is what keeps the project in memory one that
//! draws, saves, and loads back, whichever editor or gesture the change came
//! from.

use std::cell::RefCell;
use std::time::Duration;

use lumina::Signal;
use lumina_ui::widgets::{ToastHost, ToastVariant, toast};

use crate::description::Project;
use crate::undo::UndoStack;
use crate::validation::{InvalidProject, validate};

/// How long the reason for a refused edit stays on screen: it names a place
/// and a rule, about twenty-five words, eight seconds at an easy reading pace.
const REFUSAL_SHOWN_FOR: Duration = Duration::from_secs(8);

/// Applies `edit` to the project as one undoable step.
///
/// If the edit would leave a project the builder cannot hold, nothing
/// changes: the reason is shown as a toast, and this returns `false`.
pub fn commit(
    project: &Signal<Project>,
    undo: &RefCell<UndoStack>,
    toasts: &ToastHost,
    edit: impl FnOnce(&mut Project),
) -> bool {
    commit_inner(project, undo, toasts, None, edit)
}

/// Applies `edit` like [`commit`], coalescing rapid consecutive edits sharing
/// `coalesce_key` (such as typing characters in one text input) into a single
/// undo step.
pub fn commit_coalesced(
    project: &Signal<Project>,
    undo: &RefCell<UndoStack>,
    toasts: &ToastHost,
    coalesce_key: &str,
    edit: impl FnOnce(&mut Project),
) -> bool {
    commit_inner(project, undo, toasts, Some(coalesce_key), edit)
}

fn commit_inner(
    project: &Signal<Project>,
    undo: &RefCell<UndoStack>,
    toasts: &ToastHost,
    coalesce_key: Option<&str>,
    edit: impl FnOnce(&mut Project),
) -> bool {
    let before = project.get_untracked();
    let mut after = before.clone();
    edit(&mut after);
    match validate(&after) {
        Ok(()) => {
            if let Some(key) = coalesce_key {
                undo.borrow_mut().push_coalesced(key, before);
            } else {
                undo.borrow_mut().push(before);
            }
            project.set(after);
            true
        }
        Err(invalid) => {
            // An editor may be showing the value that was refused. Observers
            // rebuild from the unchanged project and show what it holds.
            project.set_unchecked(before);
            toasts.show(
                toast(refusal(&invalid)).variant(ToastVariant::Error),
                REFUSAL_SHOWN_FOR,
            );
            false
        }
    }
}

/// What to tell the user about an edit that was not made.
fn refusal(invalid: &InvalidProject) -> String {
    let Some(first) = invalid.problems.first() else {
        return "That change was not made.".to_string();
    };
    match invalid.problems.len() - 1 {
        0 => format!("Not changed. {}.", first.in_brief()),
        more => format!("Not changed. {}, and {more} more.", first.in_brief()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};
    use crate::validation::MAX_TABLE_ROWS;

    fn table(row_count: usize) -> WidgetNode {
        WidgetNode::new(Widget::Table {
            columns: vec![],
            row_count,
            striped: false,
        })
    }

    #[test]
    fn a_valid_edit_is_applied_as_one_undoable_step() {
        let project = Signal::new(Project::new("Test"));
        let undo = RefCell::new(UndoStack::new());
        let toasts = ToastHost::new();

        let committed = commit(&project, &undo, &toasts, |p| {
            p.screens[0].root.children.push(table(3));
        });

        assert!(committed);
        assert_eq!(project.get_untracked().screens[0].root.children.len(), 1);
        assert_eq!(undo.borrow().undo_depth(), 1);
        assert_eq!(toasts.visible_count(), 0);
    }

    #[test]
    fn an_edit_that_would_leave_an_invalid_project_changes_nothing_and_says_why() {
        let original = Project::new("Test");
        let project = Signal::new(original.clone());
        let undo = RefCell::new(UndoStack::new());
        let toasts = ToastHost::new();

        let committed = commit(&project, &undo, &toasts, |p| {
            p.screens[0].root.children.push(table(MAX_TABLE_ROWS + 1));
        });

        assert!(!committed);
        assert_eq!(project.get_untracked(), original);
        assert_eq!(undo.borrow().undo_depth(), 0);
        assert_eq!(toasts.visible_count(), 1);
    }

    #[test]
    fn a_refusal_names_the_place_and_the_rule_without_the_id() {
        let mut project = Project::new("Test");
        project.screens[0]
            .root
            .children
            .push(table(MAX_TABLE_ROWS + 1));
        project.screens[0].width = -1.0;
        let invalid = validate(&project).expect_err("the project is invalid");
        assert_eq!(
            refusal(&invalid),
            "Not changed. Screen \u{201C}Main\u{201D}: width is -1; it must be from 1 to 3355443.3, and 1 more."
        );
    }
}
