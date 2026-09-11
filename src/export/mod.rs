#![allow(dead_code)] // Public export API; wired into the workspace UI in a later slice.

//! Export — Rust source generation from the description format.
//!
//! [`generate`] turns a [`Project`](crate::description::Project) into the three
//! source files of an exported app:
//!
//! - **`ui.rs`** — generated, overwritten every export: the `Screen` route enum
//!   and the `view` / `screen_label` / per-screen functions.
//! - **`app.rs`** — user-owned, scaffolded once: `AppState`, `AppState::new`
//!   (seeds the start screen), and one handler function per named event.
//! - **`main.rs`** — generated glue: the `app(..).build(..).run()` runner with
//!   Escape bound to navigation back.
//!
//! The model is signal-native: a `NavigateTo` lowers to a direct `state.nav.push`
//! / `replace_top` / `set_root` call (per [`NavMode`](crate::description::NavMode));
//! a named event lowers to a call to a user-owned handler in `app.rs`. There is
//! no message enum or dispatch loop — handlers mutate signals, the way every
//! lumina-ui app does. The full design is in `docs/completed/export-navigation-codegen.md`.
//!
//! This is the *navigation core*. Per-widget layout codegen (screen bodies are
//! placeholders today), overlay presentation, and asset embedding are separate,
//! later slices.

mod codegen;
mod idents;
mod manifest;

#[allow(unused_imports)] // Public re-exports for callers; not yet used within this bin crate.
pub use manifest::{ExportChange, ExportEvent, ExportManifest, diff};

use idents::IdentMap;

use crate::description::Project;

/// The generated source files for one export, plus the manifest describing what
/// was generated (persist it to drive re-export diffing via [`diff`]).
#[derive(Debug, Clone)]
pub struct GeneratedProject {
    /// `ui.rs` — always safe to overwrite.
    pub ui_rs: String,
    /// `app.rs` — write only if it does not already exist (user-owned).
    pub app_rs: String,
    /// `main.rs` — regenerated glue.
    pub main_rs: String,
    /// The manifest snapshot for this export.
    pub manifest: ExportManifest,
}

/// Why an export could not be generated. All variants are reported to the user
/// before any file is written; none leaves partial output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The project has no screens, so there is no start screen or route enum.
    NoScreens,
    /// Two screens share a display name. Names must be unique — navigation
    /// targets screens by name, and distinct routes need distinct identities.
    DuplicateScreenName(String),
    /// A `NavigateTo` event targets a screen that does not exist. The builder's
    /// lint pass ([`Project::broken_nav_refs`]) surfaces the complete set before
    /// export; this is the export-time guard against emitting a dangling route.
    ///
    /// [`Project::broken_nav_refs`]: crate::description::Project::broken_nav_refs
    BrokenNavRef {
        /// The screen containing the broken reference.
        source_screen: String,
        /// The event name (e.g. `on_click`).
        event_name: String,
        /// The target screen name that does not exist.
        target_screen: String,
    },
    /// A named event could not be matched to a generated handler function.
    /// Indicates an internal inconsistency between identifier collection and
    /// emission; should be unreachable.
    UnresolvedHandler {
        /// The screen containing the event.
        source_screen: String,
        /// The event binding (e.g. `on_click`).
        event_name: String,
        /// The event name that was not registered as a handler.
        action_name: String,
    },
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::NoScreens => write!(f, "the project has no screens to export"),
            ExportError::DuplicateScreenName(name) => write!(
                f,
                "duplicate screen name {name:?}: screen names must be unique to generate distinct routes"
            ),
            ExportError::BrokenNavRef {
                source_screen,
                event_name,
                target_screen,
            } => write!(
                f,
                "screen {source_screen:?} ({event_name}) navigates to {target_screen:?}, which does not exist"
            ),
            ExportError::UnresolvedHandler {
                source_screen,
                event_name,
                action_name,
            } => write!(
                f,
                "screen {source_screen:?} ({event_name}) references event {action_name:?}, which has no handler"
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// Generates the source files for `project`.
///
/// Validates up front (non-empty, unique screen names), resolves identifiers and
/// events (failing on a broken navigation reference), then emits the three
/// files. The returned [`GeneratedProject::app_rs`] is the *first-export*
/// scaffold; callers must not overwrite an existing user-owned `app.rs` — diff
/// the returned [`GeneratedProject::manifest`] against the stored one and report
/// changes instead (see [`diff`]).
pub fn generate(project: &Project) -> Result<GeneratedProject, ExportError> {
    if project.screens.is_empty() {
        return Err(ExportError::NoScreens);
    }

    let mut seen = std::collections::HashSet::new();
    for screen in &project.screens {
        if !seen.insert(screen.name.as_str()) {
            return Err(ExportError::DuplicateScreenName(screen.name.clone()));
        }
    }

    let idents = IdentMap::build(project);
    let files = codegen::render(project, &idents)?;
    let manifest = ExportManifest::from_idents(&idents);

    Ok(GeneratedProject {
        ui_rs: files.ui_rs,
        app_rs: files.app_rs,
        main_rs: files.main_rs,
        manifest,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{EventAction, NavMode, Screen, Widget, WidgetNode};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A button node carrying a single event binding.
    fn button(event: &str, action: EventAction) -> WidgetNode {
        let mut node = WidgetNode::new(Widget::Button {
            text: "x".to_string(),
            variant: Default::default(),
        });
        node.events.insert(event.to_string(), action);
        node
    }

    fn screen_with(name: &str, start: bool, children: Vec<WidgetNode>) -> Screen {
        let mut s = if start {
            Screen::start(name)
        } else {
            Screen::new(name)
        };
        s.root.children = children;
        s
    }

    /// Three screens exercising every `NavMode` and two named events.
    fn fixture_project() -> Project {
        let mut project = Project::new("Demo App");
        project.screens = vec![
            screen_with(
                "Home",
                true,
                vec![
                    button("on_click", EventAction::navigate_to("Settings")),
                    button("on_click", EventAction::handler("Saved")),
                ],
            ),
            screen_with(
                "Settings",
                false,
                vec![
                    button(
                        "on_click",
                        EventAction::navigate_to_with_mode("Profile", NavMode::Replace),
                    ),
                    button(
                        "on_click",
                        EventAction::navigate_to_with_mode("Home", NavMode::Reset),
                    ),
                ],
            ),
            screen_with(
                "Profile",
                false,
                vec![button("on_click", EventAction::handler("LoggedOut"))],
            ),
        ];
        project
    }

    /// A single screen with no events — covers the no-handler path, the
    /// `_state` parameter, and the no-event screen body.
    fn minimal_project() -> Project {
        let mut project = Project::new("Minimal");
        project.screens = vec![Screen::start("Main")];
        project
    }

    // ── Validation ──────────────────────────────────────────────────────────

    #[test]
    fn empty_project_errors() {
        let mut project = Project::new("Empty");
        project.screens.clear();
        assert_eq!(generate(&project).unwrap_err(), ExportError::NoScreens);
    }

    #[test]
    fn duplicate_screen_names_error() {
        let mut project = Project::new("Dup");
        project.screens = vec![Screen::new("Home"), Screen::new("Home")];
        assert_eq!(
            generate(&project).unwrap_err(),
            ExportError::DuplicateScreenName("Home".to_string())
        );
    }

    #[test]
    fn broken_nav_ref_errors() {
        let mut project = Project::new("Broken");
        project.screens = vec![screen_with(
            "Home",
            true,
            vec![button("on_click", EventAction::navigate_to("Ghost"))],
        )];
        let err = generate(&project).unwrap_err();
        assert_eq!(
            err,
            ExportError::BrokenNavRef {
                source_screen: "Home".to_string(),
                event_name: "on_click".to_string(),
                target_screen: "Ghost".to_string(),
            }
        );
    }

    #[test]
    fn manifest_reflects_screens_and_events() {
        let generated = generate(&fixture_project()).unwrap();
        assert_eq!(
            generated.manifest.screens,
            vec!["Home", "Settings", "Profile"]
        );
        assert_eq!(generated.manifest.start_screen, Some("Home".to_string()));
        assert_eq!(
            generated.manifest.events,
            vec![
                ExportEvent {
                    name: "Saved".to_string(),
                    handler_fn: "saved".to_string(),
                },
                ExportEvent {
                    name: "LoggedOut".to_string(),
                    handler_fn: "logged_out".to_string(),
                },
            ]
        );
    }

    // ── Golden files ──────────────────────────────────────────────────────────

    fn golden_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/export/golden")
            .join(name)
    }

    /// Asserts `actual` matches the committed golden, or rewrites it when run
    /// with `BLESS=1` (then inspect the diff before committing).
    fn check_golden(name: &str, actual: &str) {
        let path = golden_path(name);
        if std::env::var("BLESS").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, actual).unwrap();
            return;
        }
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("missing golden {name}: {e}; run tests with BLESS=1"));
        assert_eq!(
            actual, expected,
            "golden mismatch for {name}; re-run with BLESS=1 to update"
        );
    }

    #[test]
    fn golden_fixture() {
        let generated = generate(&fixture_project()).unwrap();
        check_golden("fixture_ui.rs", &generated.ui_rs);
        check_golden("fixture_app.rs", &generated.app_rs);
        check_golden("fixture_main.rs", &generated.main_rs);
    }

    #[test]
    fn golden_minimal() {
        let generated = generate(&minimal_project()).unwrap();
        check_golden("minimal_ui.rs", &generated.ui_rs);
        check_golden("minimal_app.rs", &generated.app_rs);
        check_golden("minimal_main.rs", &generated.main_rs);
    }

    // ── Formatting ──────────────────────────────────────────────────────────

    /// Runs `rustfmt` over `src`, returning the formatted text, or `None` if
    /// `rustfmt` is unavailable or errored (so the test can skip rather than
    /// fail on a machine without the component).
    fn rustfmt(src: &str) -> Option<String> {
        use std::io::Write;
        use std::process::Stdio;

        let mut child = Command::new("rustfmt")
            .args(["--edition", "2024", "--emit", "stdout"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        {
            let mut stdin = child.stdin.take()?;
            stdin.write_all(src.as_bytes()).ok()?;
        }
        let output = child.wait_with_output().ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8(output.stdout).ok()
    }

    #[test]
    fn generated_code_is_rustfmt_clean() {
        for project in [fixture_project(), minimal_project()] {
            let generated = generate(&project).unwrap();
            for (name, src) in [
                ("ui.rs", &generated.ui_rs),
                ("app.rs", &generated.app_rs),
                ("main.rs", &generated.main_rs),
            ] {
                let Some(formatted) = rustfmt(src) else {
                    eprintln!("skipping rustfmt check: rustfmt unavailable");
                    return;
                };
                assert_eq!(
                    src, &formatted,
                    "{name} is not rustfmt-clean; the emitter must match rustfmt's output"
                );
            }
        }
    }

    // ── Compilation ───────────────────────────────────────────────────────────

    /// Assembles a throwaway crate from the generated files and compiles it
    /// against the real `lumina-ui`, proving the output is valid Rust that
    /// type-checks against the navigation primitives.
    ///
    /// Ignored by default: it checks `lumina-ui` (and `wgpu`/`winit`) into a
    /// dedicated target dir, so the first run on a machine is slow (~25s).
    /// Every run after that is a couple of seconds. CI runs it with
    /// `cargo test -- --include-ignored`.
    #[test]
    #[ignore = "slow: compiles a generated crate against lumina-ui"]
    fn generated_project_compiles() {
        let generated = generate(&fixture_project()).unwrap();

        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let crate_dir = manifest_dir.join("target/export-check/fixture");
        let src_dir = crate_dir.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(src_dir.join("ui.rs"), &generated.ui_rs).unwrap();
        std::fs::write(src_dir.join("app.rs"), &generated.app_rs).unwrap();
        std::fs::write(src_dir.join("main.rs"), &generated.main_rs).unwrap();

        let lumina_ui = manifest_dir.parent().unwrap().join("lumina-ui");
        let cargo_toml = format!(
            "[package]\n\
             name = \"export-check\"\n\
             version = \"0.0.0\"\n\
             edition = \"2024\"\n\n\
             [[bin]]\n\
             name = \"export-check\"\n\
             path = \"src/main.rs\"\n\n\
             [dependencies]\n\
             lumina-ui = {{ path = {lumina_ui:?} }}\n\n\
             [workspace]\n"
        );
        std::fs::write(crate_dir.join("Cargo.toml"), cargo_toml).unwrap();

        // A separate target dir avoids deadlocking on the parent `cargo test`'s
        // lock on this crate's target.
        //
        // RUSTFLAGS is dropped rather than inherited: this crate stands in for
        // a user's exported project, and our `-D warnings` is not their lint
        // policy. The scaffolded handlers take a `state` they have yet to use,
        // so inheriting it would fail the check on warnings that are correct.
        let status = Command::new("cargo")
            .args(["check", "--quiet"])
            .current_dir(&crate_dir)
            .env(
                "CARGO_TARGET_DIR",
                manifest_dir.join("target/export-check/build"),
            )
            .env_remove("RUSTFLAGS")
            .status()
            .expect("run cargo check on generated crate");
        assert!(status.success(), "generated project failed to compile");
    }
}
