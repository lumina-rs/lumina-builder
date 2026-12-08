#![allow(dead_code)] // Public export API; wired into the workspace UI in a later slice.

//! Export — Rust source generation from the description format.
//!
//! [`generate`] turns a [`Project`](crate::description::Project) into the three
//! source files of an exported app:
//!
//! - **`ui.rs`** — generated, overwritten every export: the `Screen` route enum,
//!   the `UiState` holding the designed controls' values, and the `view` /
//!   `screen_label` / per-screen functions, each a screen's widget tree.
//! - **`app.rs`** — user-owned, scaffolded once: `AppState`, `AppState::new`
//!   (seeds the start screen and `UiState`), and one handler per named event.
//! - **`main.rs`** — generated glue: the `app(..).build(..).run()` runner, the
//!   designed theme installed before the first build, and Escape bound to back.
//!
//! The model is signal-native: a `NavigateTo` lowers to a direct `state.nav.push`
//! / `replace_top` / `set_root` call (per [`NavMode`](crate::description::NavMode));
//! a named event lowers to a call to a user-owned handler in `app.rs`. There is
//! no message enum or dispatch loop — handlers mutate signals, the way every
//! lumina-ui app does. The full design is in `docs/completed/export-navigation-codegen.md`,
//! and the widget-tree lowering in
//! `docs/completed/export-widget-tree-codegen.md`.
//!
//! Overlay presentation, cross-cutting reactions, and asset embedding are
//! separate, later slices.

mod codegen;
mod expr;
mod idents;
mod manifest;
mod tree;

#[allow(unused_imports)] // Public re-exports for callers; not yet used within this bin crate.
pub use manifest::{ExportChange, ExportEvent, ExportManifest, diff};

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use idents::IdentMap;

use crate::description::Project;

/// Filename for the export manifest stored alongside exported Rust sources so
/// subsequent re-exports can diff screens and event handlers.
#[cfg(not(target_arch = "wasm32"))]
pub const MANIFEST_FILENAME: &str = ".lumina-export-manifest.json";

/// Summary returned after writing generated Rust files to disk.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportWriteReport {
    /// Directory where `ui.rs`, `main.rs`, and `app.rs` were written.
    pub output_dir: PathBuf,
    /// `true` when `app.rs` was created (first export); `false` when an
    /// existing user-owned `app.rs` was preserved untouched.
    pub wrote_app: bool,
    /// `true` if a prior export manifest or `app.rs` already existed.
    pub is_reexport: bool,
    /// Structural changes relative to the previous export manifest, if any.
    pub changes: Vec<ExportChange>,
}

/// Reads an existing export manifest from `dir`, returning `None` if this
/// directory has not been exported to before (or the file cannot be parsed).
#[cfg(not(target_arch = "wasm32"))]
pub fn read_manifest(dir: &Path) -> Option<ExportManifest> {
    let bytes = std::fs::read(dir.join(MANIFEST_FILENAME)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Writes generated Rust files into `dir`, creating it if necessary.
///
/// Always overwrites `ui.rs` and `main.rs`. Writes `app.rs` **only** if it does
/// not already exist so user-written handler logic is never clobbered. Persists
/// [`MANIFEST_FILENAME`] and returns the diff against any prior manifest.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_to_dir(
    dir: &Path,
    generated: &GeneratedProject,
) -> std::io::Result<ExportWriteReport> {
    std::fs::create_dir_all(dir)?;

    let prev_manifest = read_manifest(dir);
    let app_path = dir.join("app.rs");
    let app_existed = app_path.exists();
    let is_reexport = prev_manifest.is_some() || app_existed;

    std::fs::write(dir.join("ui.rs"), &generated.ui_rs)?;
    std::fs::write(dir.join("main.rs"), &generated.main_rs)?;

    let wrote_app = if app_existed {
        false
    } else {
        std::fs::write(&app_path, &generated.app_rs)?;
        true
    };

    let manifest_json =
        serde_json::to_string_pretty(&generated.manifest).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(MANIFEST_FILENAME), manifest_json)?;

    let changes = prev_manifest
        .as_ref()
        .map(|prev| diff(prev, &generated.manifest))
        .unwrap_or_default();

    Ok(ExportWriteReport {
        output_dir: dir.to_path_buf(),
        wrote_app,
        is_reexport,
        changes,
    })
}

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
    /// A widget carries an event its lumina-ui builder has nowhere to attach —
    /// an `on_submit` on a text area, say. Emitting the widget without the
    /// binding would drop behaviour the design asked for, so the export stops
    /// and names it. The inspector only offers events that lower, so this
    /// reports a design saved before that list was corrected.
    UnsupportedEvent {
        /// The screen containing the event.
        source_screen: String,
        /// The event binding (e.g. `on_submit`).
        event_name: String,
        /// The widget type that cannot carry it.
        widget: String,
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
            ExportError::UnsupportedEvent {
                source_screen,
                event_name,
                widget,
            } => write!(
                f,
                "screen {source_screen:?}: a {widget} has no {event_name} to attach to; remove the binding or move it to a widget that does"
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
    use crate::description::{
        AlignItems, BadgeVariant, ButtonVariant, ColorValue, Dimension, Edges, EventAction,
        FontWeight, JustifyContent, NavMode, NodeStyle, Screen, TableColumnDef, TextTier, Widget,
        WidgetNode,
    };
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

    /// A node with no name, style, or events.
    fn node(widget: Widget) -> WidgetNode {
        WidgetNode::new(widget)
    }

    /// A node the designer named — the name its `UiState` field is built from.
    fn named(name: &str, widget: Widget) -> WidgetNode {
        let mut n = WidgetNode::new(widget);
        n.name = Some(name.to_string());
        n
    }

    /// A node carrying one wired event.
    fn wired(mut n: WidgetNode, event: &str, action: EventAction) -> WidgetNode {
        n.events.insert(event.to_string(), action);
        n
    }

    /// A container node with children.
    fn parent(mut n: WidgetNode, children: Vec<WidgetNode>) -> WidgetNode {
        n.children = children;
        n
    }

    /// A node whose text names a ramp tier.
    fn tiered(mut n: WidgetNode, tier: TextTier) -> WidgetNode {
        n.style.text_tier = Some(tier);
        n
    }

    /// Three screens covering every `Widget` variant, every `NodeStyle` field,
    /// the type ramp on both a label and a control, every `NavMode`, and two
    /// named events. The goldens this produces are compiled by the ordinary
    /// build, so the whole emitter is checked against the real lumina-ui.
    fn fixture_project() -> Project {
        let mut project = Project::new("Demo App");
        project.screens = vec![
            screen_with("Home", true, home_children()),
            screen_with("Settings", false, settings_children()),
            screen_with("Profile", false, profile_children()),
        ];
        project
    }

    /// Layout, display, styling, and typography.
    fn home_children() -> Vec<WidgetNode> {
        let mut title = tiered(
            named(
                "Title",
                Widget::Label {
                    text: "Demo App".to_string(),
                },
            ),
            TextTier::Title,
        );
        title.style.text_color = Some(ColorValue::hex("#1A1A1A"));
        title.style.font_weight = Some(FontWeight::Bold);

        let mut lead = tiered(
            node(Widget::Label {
                text: "A tour of \u{201c}every\u{201d} widget.".to_string(),
            }),
            TextTier::Body,
        );
        lead.style.font_size = Some(15.0);

        // Every `NodeStyle` field at once, on a container.
        let mut card = parent(
            node(Widget::Panel { glass: Some(12.0) }),
            vec![
                node(Widget::Badge {
                    text: "New".to_string(),
                    variant: BadgeVariant::Success,
                }),
                tiered(
                    node(Widget::Chip {
                        text: "Filter".to_string(),
                        selected: true,
                    }),
                    TextTier::Footnote,
                ),
                node(Widget::ProgressBar {
                    value: 0.4,
                    label: Some("Syncing".to_string()),
                }),
                node(Widget::Spinner {
                    size: Some(20.0),
                    label: None,
                }),
            ],
        );
        card.style = NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Px(180.0)),
            min_width: Some(Dimension::Px(240.0)),
            min_height: Some(Dimension::Auto),
            max_width: Some(Dimension::Px(640.0)),
            max_height: Some(Dimension::Percent(80.0)),
            padding: Some(Edges::Uniform(16.0)),
            margin: Some(Edges::Individual {
                top: 0.0,
                right: 8.0,
                bottom: 12.0,
                left: 8.0,
            }),
            flex_grow: Some(1.0),
            flex_shrink: Some(0.0),
            background: Some(ColorValue::hex("#F5F5F7")),
            corner_radius: Some(10.0),
            border_width: Some(1.0),
            border_color: Some(ColorValue::hex("#D0D0D8")),
            opacity: Some(0.95),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::SpaceBetween),
            ..NodeStyle::default()
        };

        // A gap the scale has no step for, and a border colour left to the
        // fallback because the design names a token the theme still owns.
        let mut row = parent(
            node(Widget::HStack { gap: Some(13.0) }),
            vec![
                node(Widget::Icon {
                    name: "save".to_string(),
                    size: Some(18.0),
                    color: Some(ColorValue::hex("#3B82F6")),
                }),
                node(Widget::RichLabel {
                    text: "Formatted text".to_string(),
                }),
                node(Widget::Spacer {
                    min_size: Some(24.0),
                }),
                node(Widget::Divider {
                    vertical: true,
                    thickness: Some(2.0),
                    color: None,
                }),
            ],
        );
        row.style.border_width = Some(1.0);
        row.style.border_color = Some(ColorValue::token("surface-border"));

        // A container marked disabled has no disabled state of its own, so it
        // dims and goes inert.
        let mut muted = parent(
            node(Widget::ZStack),
            vec![node(Widget::Label {
                text: "Layered".to_string(),
            })],
        );
        muted.style.disabled = Some(true);

        let mut hidden = node(Widget::Label {
            text: "Never exported".to_string(),
        });
        hidden.hidden = true;

        vec![
            title,
            lead,
            card,
            row,
            muted,
            hidden,
            node(Widget::Divider {
                vertical: false,
                thickness: None,
                color: Some(ColorValue::hex("#E0E0E080")),
            }),
            wired(
                button("on_click", EventAction::navigate_to("Settings")),
                "on_click",
                EventAction::navigate_to("Settings"),
            ),
            button("on_click", EventAction::handler("Saved")),
        ]
    }

    /// Every widget that holds a value, so every `UiState` field type appears.
    fn settings_children() -> Vec<WidgetNode> {
        let mut disabled_field = named(
            "Api Key",
            Widget::TextInput {
                placeholder: "sk-\u{2026}".to_string(),
                value: String::new(),
            },
        );
        disabled_field.style.disabled = Some(true);

        vec![
            wired(
                named(
                    "Notifications",
                    Widget::Checkbox {
                        label: "Email me".to_string(),
                        checked: true,
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            node(Widget::Checkbox {
                label: "Also SMS".to_string(),
                checked: false,
            }),
            wired(
                named(
                    "Dark Mode",
                    Widget::Toggle {
                        label: "Dark mode".to_string(),
                        on: false,
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            named(
                "Size",
                Widget::RadioGroup {
                    options: vec![
                        "Small".to_string(),
                        "Medium".to_string(),
                        "Large".to_string(),
                    ],
                    selected: 1,
                },
            ),
            wired(
                named(
                    "Volume",
                    Widget::Slider {
                        min: 0.0,
                        max: 11.0,
                        value: 7.5,
                        step: Some(0.5),
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            wired(
                named(
                    "Search",
                    Widget::TextInput {
                        placeholder: "Search".to_string(),
                        value: "draft".to_string(),
                    },
                ),
                "on_submit",
                EventAction::handler("Saved"),
            ),
            disabled_field,
            named(
                "Notes",
                Widget::TextArea {
                    placeholder: "Anything else?".to_string(),
                    value: String::new(),
                    rows: Some(4),
                },
            ),
            named(
                "Retries",
                Widget::NumberInput {
                    value: 3.0,
                    min: Some(0.0),
                    max: Some(10.0),
                    step: Some(1.0),
                    precision: Some(0),
                },
            ),
            named("Accent", Widget::ColorPicker),
            wired(
                named(
                    "Region",
                    Widget::Select {
                        options: vec!["EU".to_string(), "US".to_string()],
                        selected: Some(0),
                        placeholder: "Pick one".to_string(),
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            named(
                "Section",
                Widget::Tabs {
                    labels: vec!["General".to_string(), "Advanced".to_string()],
                    active: 0,
                },
            ),
            button(
                "on_click",
                EventAction::navigate_to_with_mode("Profile", NavMode::Replace),
            ),
            button(
                "on_click",
                EventAction::navigate_to_with_mode("Home", NavMode::Reset),
            ),
        ]
    }

    /// Data, navigation, chrome, containers, and the widgets that have no
    /// crate-side form yet.
    fn profile_children() -> Vec<WidgetNode> {
        let mut heading = tiered(
            node(Widget::Button {
                text: "Sign out".to_string(),
                variant: ButtonVariant::Danger,
            }),
            TextTier::Control,
        );
        heading.style.disabled = Some(true);

        vec![
            node(Widget::Breadcrumb {
                segments: vec!["Home".to_string(), "Profile".to_string()],
                separator: Some("/".to_string()),
            }),
            node(Widget::MenuBar {
                labels: vec!["File".to_string(), "Edit".to_string()],
            }),
            parent(
                node(Widget::Toolbar),
                vec![wired(
                    node(Widget::IconButton {
                        icon: "\u{2699}".to_string(),
                        label: "Settings".to_string(),
                        size: Some(16.0),
                    }),
                    "on_click",
                    EventAction::navigate_to("Settings"),
                )],
            ),
            wired(
                node(Widget::Menu {
                    items: vec!["Rename".to_string(), "Delete".to_string()],
                }),
                "on_select",
                EventAction::handler("LoggedOut"),
            ),
            wired(
                node(Widget::Table {
                    columns: vec![
                        TableColumnDef::new("Name", 160.0),
                        TableColumnDef::new("Size", 80.0),
                    ],
                    row_count: 3,
                }),
                "on_select",
                EventAction::handler("LoggedOut"),
            ),
            node(Widget::TreeView {
                items: vec!["Documents".to_string(), "Pictures".to_string()],
            }),
            named(
                "Recent",
                Widget::ListView {
                    items: vec!["Report".to_string(), "Invoice".to_string()],
                },
            ),
            parent(
                named("Body", Widget::ScrollView),
                vec![node(Widget::Label {
                    text: "Scrolls".to_string(),
                })],
            ),
            parent(
                node(Widget::SplitView {
                    ratio: 0.35,
                    vertical: false,
                }),
                vec![
                    node(Widget::Label {
                        text: "Sidebar".to_string(),
                    }),
                    node(Widget::Label {
                        text: "Detail".to_string(),
                    }),
                ],
            ),
            node(Widget::Image {
                source: "assets/avatar.png".to_string(),
                fit: None,
                alt: "Profile photo".to_string(),
            }),
            node(Widget::Custom {
                type_name: "SparkLine".to_string(),
                properties: Default::default(),
            }),
            parent(
                node(Widget::StatusBar),
                vec![node(Widget::Label {
                    text: "Ready".to_string(),
                })],
            ),
            heading,
            button("on_click", EventAction::handler("LoggedOut")),
        ]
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

    /// The goldens live under `examples/` as two real example crates, so
    /// `cargo check --all-targets` compiles the generator's own output against
    /// lumina-ui on every build, sharing the workspace's artifacts. Together
    /// with the equality asserted here, that is what proves a generated
    /// project still compiles: output matches the golden, and the golden
    /// builds.
    fn golden_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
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
        check_golden("export_fixture/ui.rs", &generated.ui_rs);
        check_golden("export_fixture/app.rs", &generated.app_rs);
        check_golden("export_fixture/main.rs", &generated.main_rs);
    }

    #[test]
    fn golden_minimal() {
        let generated = generate(&minimal_project()).unwrap();
        check_golden("export_minimal/ui.rs", &generated.ui_rs);
        check_golden("export_minimal/app.rs", &generated.app_rs);
        check_golden("export_minimal/main.rs", &generated.main_rs);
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

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn write_to_dir_creates_files_and_preserves_app_rs_on_reexport() {
        let dir =
            std::env::temp_dir().join(format!("lumina-builder-export-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        // First export: writes ui.rs, main.rs, app.rs, and manifest.
        let mut project = minimal_project();
        let first_gen = generate(&project).unwrap();
        let first_report = write_to_dir(&dir, &first_gen).unwrap();
        assert!(first_report.wrote_app);
        assert!(!first_report.is_reexport);
        assert!(first_report.changes.is_empty());
        assert!(dir.join("ui.rs").exists());
        assert!(dir.join("main.rs").exists());
        assert!(dir.join("app.rs").exists());
        assert!(dir.join(MANIFEST_FILENAME).exists());

        // Simulate user edits to app.rs.
        let custom_app = "// user-owned handler code\n";
        std::fs::write(dir.join("app.rs"), custom_app).unwrap();

        // Add a new screen and named event, then re-export.
        let mut second_screen = Screen::new("Settings");
        second_screen
            .root
            .children
            .push(button("on_click", EventAction::handler("save_prefs")));
        project.screens.push(second_screen);

        let second_gen = generate(&project).unwrap();
        let second_report = write_to_dir(&dir, &second_gen).unwrap();
        assert!(!second_report.wrote_app, "app.rs must not be overwritten");
        assert!(second_report.is_reexport);
        assert_eq!(
            std::fs::read_to_string(dir.join("app.rs")).unwrap(),
            custom_app
        );
        assert!(
            second_report
                .changes
                .contains(&ExportChange::ScreenAdded("Settings".to_string()))
        );
        assert!(second_report.changes.iter().any(|c| matches!(
            c,
            ExportChange::EventAdded { name, .. } if name == "save_prefs"
        )));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
