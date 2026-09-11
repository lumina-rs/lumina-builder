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

use std::fmt::Write as _;

use crate::description::{EventAction, NavMode, Project, WidgetNode};

use super::ExportError;
use super::idents::IdentMap;

/// The three generated source files.
pub(super) struct RenderedFiles {
    pub(super) ui_rs: String,
    pub(super) app_rs: String,
    pub(super) main_rs: String,
}

/// Resolves every screen's events, then emits all three files. The single entry
/// point [`super::generate`] calls.
pub(super) fn render(project: &Project, idents: &IdentMap) -> Result<RenderedFiles, ExportError> {
    let resolved = resolve_screens(project, idents)?;
    Ok(RenderedFiles {
        ui_rs: ui_rs(&resolved),
        app_rs: app_rs(idents),
        main_rs: main_rs(project),
    })
}

/// One wired event, lowered to the pieces of its generated `on_click` closure.
///
/// The placeholder widget-tree renders each as a button; real per-widget codegen
/// (a separate task) will attach the same `binding` + `body` to the actual
/// widget and event.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LoweredEvent {
    /// The button label, already escaped for a Rust string literal.
    label: String,
    /// The closure's capture line, e.g. `let nav = state.nav.clone();`.
    binding: String,
    /// The closure body, e.g. `move || nav.push(Screen::Settings)`.
    body: String,
}

/// A screen resolved to everything the emitters need: its identifiers and its
/// lowered events. Screens with no events take `_state` and stay warning-clean.
#[derive(Debug, Clone)]
struct ResolvedScreen {
    /// The screen's display name (for `screen_label`), escaped at emit time.
    name: String,
    /// The `Screen` enum variant.
    variant: String,
    /// The `{snake}_view` function name.
    view_fn: String,
    /// The screen's lowered events, in pre-order.
    events: Vec<LoweredEvent>,
}

impl ResolvedScreen {
    fn uses_state(&self) -> bool {
        !self.events.is_empty()
    }
}

/// Lowers every screen's events, in project order. Fails on the first broken
/// navigation reference or unregistered handler (both carry the source screen
/// and event for a clear diagnostic).
fn resolve_screens(
    project: &Project,
    idents: &IdentMap,
) -> Result<Vec<ResolvedScreen>, ExportError> {
    let mut resolved = Vec::with_capacity(project.screens.len());
    for (screen, ident) in project.screens.iter().zip(idents.screens()) {
        let mut events = Vec::new();
        lower_tree(&screen.root, &screen.name, idents, &mut events)?;
        resolved.push(ResolvedScreen {
            name: screen.name.clone(),
            variant: ident.variant.clone(),
            view_fn: ident.view_fn.clone(),
            events,
        });
    }
    Ok(resolved)
}

/// Walks a widget subtree pre-order, lowering each event (in `BTreeMap` key
/// order per node) into `out`.
fn lower_tree(
    node: &WidgetNode,
    source_screen: &str,
    idents: &IdentMap,
    out: &mut Vec<LoweredEvent>,
) -> Result<(), ExportError> {
    for (event_name, action) in &node.events {
        out.push(lower_event(action, source_screen, event_name, idents)?);
    }
    for child in &node.children {
        lower_tree(child, source_screen, idents, out)?;
    }
    Ok(())
}

/// Lowers one event action to its closure pieces (design §4.4).
///
/// Navigation lowers to a direct `state.nav.*` call chosen by [`NavMode`]; a
/// named event lowers to a call to its user-owned handler in `app.rs`. The
/// button label reuses the action's `Display`, so the placeholder reads as what
/// it does.
fn lower_event(
    action: &EventAction,
    source_screen: &str,
    event_name: &str,
    idents: &IdentMap,
) -> Result<LoweredEvent, ExportError> {
    let label = escape_str(&action.to_string());
    match action {
        EventAction::NavigateTo { screen, mode } => {
            let target = idents
                .route_variant(screen)
                .ok_or_else(|| ExportError::BrokenNavRef {
                    source_screen: source_screen.to_string(),
                    event_name: event_name.to_string(),
                    target_screen: screen.clone(),
                })?;
            let method = match mode {
                NavMode::Push => "push",
                NavMode::Replace => "replace_top",
                NavMode::Reset => "set_root",
            };
            Ok(LoweredEvent {
                label,
                binding: "let nav = state.nav.clone();".to_string(),
                body: format!("move || nav.{method}(Screen::{target})"),
            })
        }
        EventAction::Handler { name } => {
            let handler =
                idents
                    .handler_fn(name)
                    .ok_or_else(|| ExportError::UnresolvedHandler {
                        source_screen: source_screen.to_string(),
                        event_name: event_name.to_string(),
                        action_name: name.clone(),
                    })?;
            Ok(LoweredEvent {
                label,
                binding: "let state = state.clone();".to_string(),
                body: format!("move || crate::app::{handler}(&state)"),
            })
        }
    }
}

/// Escapes a string for a Rust string literal. Quotes, backslashes, and the
/// common whitespace controls are escaped; every other control or non-ASCII
/// character becomes `\u{..}`, so generated literals are pure ASCII.
fn escape_str(s: &str) -> String {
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

use lumina_ui::prelude::*;

use crate::app::AppState;
";

/// Emits `ui.rs`: the `Screen` enum, the `view` stack, `screen_label`, and one
/// `{name}_view` per screen.
fn ui_rs(resolved: &[ResolvedScreen]) -> String {
    let mut out = String::new();
    out.push_str(UI_HEADER);
    out.push('\n');

    // Screen enum.
    out.push_str("/// The app's screens - the route type driving `NavPath` and\n");
    out.push_str("/// `NavigationStack`. One unit variant per screen.\n");
    out.push_str("#[derive(Clone, PartialEq, Eq)]\n");
    out.push_str("pub enum Screen {\n");
    for screen in resolved {
        let _ = writeln!(out, "    {},", screen.variant);
    }
    out.push_str("}\n\n");

    // view().
    out.push_str("/// The app's root view: the navigation stack over the screens.\n");
    out.push_str("pub fn view(state: &AppState) -> View {\n");
    out.push_str("    NavigationStack::new(&state.nav)\n");
    out.push_str("        .destination({\n");
    out.push_str("            let state = state.clone();\n");
    out.push_str("            move |route, _scope| match route {\n");
    for screen in resolved {
        let _ = writeln!(
            out,
            "                Screen::{} => {}(&state),",
            screen.variant, screen.view_fn
        );
    }
    out.push_str("            }\n");
    out.push_str("        })\n");
    out.push_str("        .screen_label(screen_label)\n");
    out.push_str("        .build()\n");
    out.push_str("    // Overlay presentations (sheets, drawers, modals) attach here when you\n");
    out.push_str("    // add them.\n");
    out.push_str("}\n\n");

    // screen_label().
    out.push_str("/// Maps each route to its display name for the screen-change\n");
    out.push_str("/// announcement read by assistive technology.\n");
    out.push_str("fn screen_label(route: &Screen) -> String {\n");
    out.push_str("    match route {\n");
    for screen in resolved {
        let _ = writeln!(
            out,
            "        Screen::{} => \"{}\".to_string(),",
            screen.variant,
            escape_str(&screen.name)
        );
    }
    out.push_str("    }\n");
    out.push_str("}\n");

    // Per-screen view functions.
    for screen in resolved {
        out.push('\n');
        emit_screen_view(&mut out, screen);
    }

    out
}

/// Emits one `{name}_view` function: a placeholder body whose wired events are
/// rendered as buttons carrying the lowered closures.
fn emit_screen_view(out: &mut String, screen: &ResolvedScreen) {
    let state_param = if screen.uses_state() {
        "state"
    } else {
        "_state"
    };
    let _ = writeln!(
        out,
        "fn {}({state_param}: &AppState) -> View {{",
        screen.view_fn
    );
    let label = escape_str(&screen.name);
    if screen.events.is_empty() {
        out.push_str(
            "    // Placeholder body. Full widget-layout export is not implemented yet.\n",
        );
        // rustfmt collapses a single-element vstack to one line.
        let _ = writeln!(
            out,
            "    vstack(vec![label(\"{label}\").build()]).gap(Space::Lg).build()"
        );
    } else {
        out.push_str("    // Placeholder body: this screen's wired events, shown as buttons.\n");
        out.push_str("    // Full widget-layout export is not implemented yet.\n");
        out.push_str("    vstack(vec![\n");
        let _ = writeln!(out, "        label(\"{label}\").build(),");
        for event in &screen.events {
            let _ = writeln!(
                out,
                "        button(\"{}\").build().on_click({{",
                event.label
            );
            let _ = writeln!(out, "            {}", event.binding);
            let _ = writeln!(out, "            {}", event.body);
            out.push_str("        }),\n");
        }
        out.push_str("    ])\n");
        out.push_str("    .gap(Space::Lg)\n");
        out.push_str("    .build()\n");
    }
    out.push_str("}\n");
}

// =============================================================================
// app.rs
// =============================================================================

/// Emits the `app.rs` scaffold (written only on the first export): `AppState`,
/// its `new` constructor seeding the start screen, and one stub handler function
/// per named event.
fn app_rs(idents: &IdentMap) -> String {
    let start_variant = idents.start().map(|s| s.variant.as_str()).unwrap_or("");

    let mut out = String::new();
    out.push_str("//! Application state and event handlers - scaffolded once, yours to edit.\n");
    out.push_str("//!\n");
    out.push_str("//! Lumina Builder generates this file on the first export and never\n");
    out.push_str("//! overwrites it. Add fields to `AppState`, seed them in `AppState::new`,\n");
    out.push_str("//! and fill in the event handlers below. On re-export the builder only\n");
    out.push_str("//! reports changes here (new or removed events, a moved start screen); it\n");
    out.push_str("//! never edits your code.\n\n");
    out.push_str("use lumina_ui::NavPath;\n\n");
    out.push_str("use crate::ui::Screen;\n\n");

    out.push_str("/// The application state. Every field is a cheap, cloneable handle (a\n");
    out.push_str("/// `Signal`, `NavPath`, or `Rc`-backed type), so `AppState` is `Clone` and\n");
    out.push_str("/// the build closure holds a clone that observes the same reactive cells.\n");
    out.push_str("/// Handlers mutate these handles and the view rebuilds reactively.\n");
    out.push_str("#[derive(Clone)]\n");
    out.push_str("pub struct AppState {\n");
    out.push_str("    /// The navigation history. The visible screen is its top entry.\n");
    out.push_str("    pub nav: NavPath<Screen>,\n");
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
    out.push_str("        }\n");
    out.push_str("    }\n");
    out.push_str("}\n");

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
            let _ = writeln!(out, "/// Handles the `{}` event.", handler.name);
            let _ = writeln!(out, "pub fn {}(_state: &AppState) {{", handler.fn_name);
            let _ = writeln!(out, "    // TODO: handle {}", handler.name);
            out.push_str("}\n");
        }
    }

    out
}

// =============================================================================
// main.rs
// =============================================================================

/// Emits `main.rs`: the module declarations and the `app(..).build(..).run()`
/// glue, with Escape wired explicitly to navigation back (design §6).
fn main_rs(project: &Project) -> String {
    let title = escape_str(&project.metadata.name);
    let (width, height) = window_size(project);

    let mut out = String::new();
    out.push_str("//! Generated entry point - do not edit.\n");
    out.push_str("//!\n");
    out.push_str("//! Regenerated on every export. The window title and size come from the\n");
    out.push_str("//! project; Escape is wired to navigation back.\n\n");
    out.push_str("mod app;\n");
    out.push_str("mod ui;\n\n");
    out.push_str("use lumina_ui::prelude::*;\n\n");
    out.push_str("use crate::app::AppState;\n");
    out.push_str("use crate::ui::view;\n\n");

    out.push_str("fn main() {\n");
    out.push_str("    let state = AppState::new();\n");
    let _ = writeln!(out, "    lumina_ui::app(\"{title}\")");
    let _ = writeln!(out, "        .size({width}, {height})");
    out.push_str("        .global_shortcut(Shortcut::key_only(Key::Escape), \"Back\", {\n");
    out.push_str("            let nav = state.nav.clone();\n");
    out.push_str("            move || {\n");
    out.push_str("                if nav.can_pop() {\n");
    out.push_str("                    nav.system_back();\n");
    out.push_str("                }\n");
    out.push_str("            }\n");
    out.push_str("        })\n");
    out.push_str("        .build({\n");
    out.push_str("            let state = state.clone();\n");
    out.push_str("            move |_cx| view(&state)\n");
    out.push_str("        })\n");
    out.push_str("        .run()\n");
    out.push_str("        .expect(\"failed to run app\");\n");
    out.push_str("}\n");

    out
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{Screen, Widget, WidgetNode};

    fn button_node(text: &str, event: &str, action: EventAction) -> WidgetNode {
        let mut node = WidgetNode::new(Widget::Button {
            text: text.to_string(),
            variant: Default::default(),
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

        let push = lower_event(
            &EventAction::navigate_to("Next"),
            "Home",
            "on_click",
            &idents,
        )
        .unwrap();
        assert_eq!(push.body, "move || nav.push(Screen::Next)");
        assert_eq!(push.binding, "let nav = state.nav.clone();");

        let replace = lower_event(
            &EventAction::navigate_to_with_mode("Next", NavMode::Replace),
            "Home",
            "on_click",
            &idents,
        )
        .unwrap();
        assert_eq!(replace.body, "move || nav.replace_top(Screen::Next)");

        let reset = lower_event(
            &EventAction::navigate_to_with_mode("Next", NavMode::Reset),
            "Home",
            "on_click",
            &idents,
        )
        .unwrap();
        assert_eq!(reset.body, "move || nav.set_root(Screen::Next)");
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

        let handled =
            lower_event(&EventAction::handler("Saved"), "Home", "on_click", &idents).unwrap();
        assert_eq!(handled.binding, "let state = state.clone();");
        assert_eq!(handled.body, "move || crate::app::saved(&state)");
    }

    #[test]
    fn lower_broken_nav_ref_errors_with_context() {
        let mut project = Project::new("T");
        project.screens = vec![Screen::new("Home")];
        let idents = IdentMap::build(&project);
        let err = lower_event(
            &EventAction::navigate_to("Ghost"),
            "Home",
            "on_click",
            &idents,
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
        let err =
            lower_event(&EventAction::handler("Saved"), "Home", "on_click", &idents).unwrap_err();
        assert!(matches!(err, ExportError::UnresolvedHandler { .. }));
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
}
