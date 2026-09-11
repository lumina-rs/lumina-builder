# Export Codegen — Navigation Core (§1.5)

**Status:** implemented (navigation core, signal-native event model). Scope: the
route type, the screen dispatch, per-screen view functions, event wiring (both
navigation and named handlers), and the `AppState`/`main.rs` plumbing that makes
them run. **Out of scope here** (tracked separately): overlay presentation
(§1.14), per-widget-tree codegen for individual widgets (landed since — see
[`export-widget-tree-codegen.md`](export-widget-tree-codegen.md)), and asset
embedding.

This design is grounded on the *as-built* lumina-ui runtime
(`../lumina-ui/docs/completed/NAVIGATION_PLAN.md`, `src/nav/`, `src/overlay/`) and on the
canonical end-to-end usage in `../lumina-ui/examples/navigation_demo.rs`, which
is the reference we generate *toward*.

---

## 1. Runtime model we target

lumina-ui is **signal-based**, not MVU. `AppBuilder` (`lumina_ui::app(..)`) has
no `.state()/.update()/.dispatch()` — the build closure simply re-runs when a
captured `Signal` changes:

```rust
lumina_ui::app("My App")
    .size(900, 640)
    .global_shortcut(Shortcut::key_only(Key::Escape), "Back / Quit", { /* … */ })
    .build(move |_cx| app_view(&state))   // re-runs reactively
    .run();
```

State and navigation ride on cheap-`Clone` reactive cells:

- `Signal<T>` — reactive state. Reading one in the build closure subscribes it;
  setting one schedules a rebuild.
- `NavPath<R>` — the history. `new(root)`, `push`, `replace_top`, `set_root`,
  `pop`, `back`, `system_back`, `can_pop`, `top() -> Option<R>` (`src/nav/path.rs`).
- `NavigationStack::new(&nav).destination(|route, scope| …).build()` — renders
  the top route as live content and owns transitions/back (`src/nav/stack.rs`).
  The destination closure is **`Fn(&R, &EntryScope) -> View`** — two args.

The whole `navigation_demo` "App" is one `#[derive(Clone)]` struct of signals +
`NavPath`, cloned into the build closure. Every event handler is an inline
closure that mutates one of those handles (`taps.update(..)`, `nav.push(..)`).
**Our generated code follows the same shape.**

---

## 2. Key decision: the event model is signal-native, not message-routed

§1.5's early text imagined an Elm-style `Message` enum with a central
`update(&mut AppState, Message)` reducer, and `NavigateTo`/`NavigateBack` as
message variants. That is an MVU pattern (Iced/Elm); **lumina-ui is a
fine-grained reactive toolkit** (the Leptos/SwiftUI family) with no message or
dispatch concept. Synthesizing an MVU loop on top of signals — a `Dispatch`
handle, a late-bound `update` cycle — is a workaround for a paradigm the engine
doesn't have, not a design. We generate against lumina-ui's actual model.

Every wired event lowers to a direct closure, exactly as the reference app does:

```rust
// navigation_demo.rs — navigation and state, all direct
.on_click({ let nav = app.nav.clone(); move || nav.push(Route::Item(n)) })
.on_click({ let nav = app.nav.clone(); move || nav.set_root(Route::Library) })
.on_click({ let taps = taps.clone(); move || taps.update(|t| *t += 1) })
```

**Decision (approved): generate signal-native code — no `Message` enum, no
`Dispatch`, no `update()` reducer.** A wired event is one of two things:

- **Navigation** → a direct `state.nav.*()` call chosen by [`NavMode`](#44-event-wiring--the-lowering-table). Needs *no user code*.
- **A named event** → a call to a user-owned **handler function** in `app.rs`
  (`crate::app::{handler}(&state)`). The user implements the body — mutating
  signals on `state`.

| | MVU — `Message` + `update()` | **Signal-native — direct + handlers (chosen)** |
|---|---|---|
| Matches lumina-ui | no (Iced/Elm model) | **yes (Leptos/SwiftUI model)** |
| Navigation | message variant → `update` arm → `nav.push` (3 hops) | widget closure → `nav.push` (1 hop) |
| Named event | `Message::X` → `update` arm | widget closure → `crate::app::x(&state)` |
| Value-bearing events (`on_change(value)`) | payloadless `Message{name}` **can't carry the value** | handler takes the value as an argument |
| Bridge cost | a synthesized `Dispatch` cycle over signals | none |
| Reads like hand-written lumina-ui | no | **yes** |

The one thing MVU appears to buy — *navigating from logic* ("after save, go to
Dashboard") — signal-native gives for free: a handler is plain code and can call
`state.nav.push(Screen::Dashboard)` directly. So nothing is lost.

The same treatment extends to overlay present/dismiss (direct `Signal<bool>`
sets, not messages — §1.14).

---

## 3. File layout & ownership

```
src/
├── ui.rs     GENERATED (overwritten every export)
│   ├── enum Screen                       // the route type
│   ├── fn view(state: &AppState) -> View // NavigationStack over Screen
│   ├── fn screen_label(&Screen) -> String
│   └── fn {screen}_view(state) -> View   // one per screen
│
├── app.rs    USER-OWNED (scaffolded once, never overwritten)
│   ├── struct AppState { nav, /* user Signal fields */ }
│   ├── impl AppState { fn new() -> Self } // seeds nav to the start screen
│   └── fn {handler}(state: &AppState)     // one per named event; user fills body
│
└── main.rs   GENERATED glue (regenerated; carries no user logic)
    └── app(..).global_shortcut(Escape → back).build(|_| view(&state)).run()
```

`Screen` and `view`/`screen_label`/`{screen}_view` are pure functions of the
description format → `ui.rs`. `AppState` and the handler bodies live in `app.rs`
because the user owns them; the builder only *scaffolds* `app.rs` once and, on
re-export, **reports** changes rather than editing (§8).

---

## 4. Generated `ui.rs`

### 4.1 `Screen` enum

One unit variant per screen, in project order. Parameterless (the builder's
screens carry no route data today). Start screen is not special in the type —
it's chosen by `AppState::new`.

```rust
#[derive(Clone, PartialEq, Eq)]
pub enum Screen {
    Home,
    Settings,
}
```

- Derives: `Clone + PartialEq` are required by `NavPath<R: Clone + PartialEq>`.
  `Eq` is free and enables `match`/`HashSet` ergonomics. Behind a future flag,
  `Serialize, Deserialize` join when we wire state restoration (`NavPath::from`).
- Variant identifier = screen name → `PascalCase`, sanitized, de-duplicated
  (§9). The screen's display name is preserved separately for `screen_label`.

### 4.2 `view()` — the stack

```rust
pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route {
                Screen::Home => home_view(&state),
                Screen::Settings => settings_view(&state),
            }
        })
        .screen_label(screen_label)
        .build()
    // Overlay presentations (sheets, drawers, modals) attach here — §1.14, deferred.
}

fn screen_label(route: &Screen) -> String {
    match route {
        Screen::Home => "Home".to_string(),
        Screen::Settings => "Settings".to_string(),
    }
}
```

- `_scope` is ignored: the builder's screens are stateless (no per-entry scoped
  signals). We still take the two-arg closure the API requires.
- `screen_label` feeds the navigation a11y announcement; it maps each route to
  its **display name** (not the enum ident), so "Order History" stays human.
- Transition: default `SlidePush` (omit `.transition(..)`). A per-project or
  per-edge transition selector (`transition_for`) is a later refinement.

### 4.3 Per-screen view functions

```rust
fn home_view(state: &AppState) -> View {
    // … widget tree from the screen's WidgetNode root …
}
```

Each takes `&AppState` so its event closures can capture `state.nav` / `state`.
The body is the general widget-tree codegen (a separate task); the nav core
emits a **placeholder** body that renders the screen's wired events as buttons,
so the navigation skeleton compiles and runs end to end. A screen with no events
takes `_state` and stays warning-clean.

### 4.4 Event wiring — the lowering table

Every `EventAction` on a widget lowers at the `on_click`/`on_change`/… call:

| `EventAction` | Generated closure |
|---|---|
| `NavigateTo { screen, mode: Push }` | `{ let nav = state.nav.clone(); move \|\| nav.push(Screen::T) }` |
| `NavigateTo { screen, mode: Replace }` | `{ let nav = state.nav.clone(); move \|\| nav.replace_top(Screen::T) }` |
| `NavigateTo { screen, mode: Reset }` | `{ let nav = state.nav.clone(); move \|\| nav.set_root(Screen::T) }` |
| *(back affordance)* | `{ let nav = state.nav.clone(); move \|\| { nav.back(); } }` |
| `Handler { name }` | `{ let state = state.clone(); move \|\| crate::app::{handler}(&state) }` |

Notes:
- **`back()` not `pop()`.** Back routes through the pop guard (so a future
  "discard changes?" guard catches it). Raw `pop()` would bypass it.
- The `Handler { name }` action lowers to a call to its handler
  `crate::app::{handler}(&state)`; the user implements
  `pub fn {handler}(state: &AppState)` in `app.rs`. Value-bearing events will
  pass the value as an argument once per-widget codegen knows each event's
  signature.
- **`EventAction::NavigateBack`** — planned (§1.1) — lands with the event-wiring
  inspector work, lowering to `nav.back()` so a Back button can be a wired widget
  event. Until then, back is app-chrome only.

---

## 5. Generated `app.rs` scaffold (first export only)

```rust
pub struct AppState {
    pub nav: NavPath<Screen>,
    // ── your fields go below (use `Signal<T>` for reactive state) ──
}

impl AppState {
    pub fn new() -> Self {
        Self {
            nav: NavPath::new(Screen::Home),   // ← the project's start screen
        }
    }
}

/// Handles the `Saved` event.
pub fn saved(state: &AppState) {
    // TODO: handle Saved  — e.g. state.saved.set(true);
}
```

- `NavPath::new(Screen::Home)` seeds the **start screen** (`Project::start_screen`).
  If the start screen is later renamed/deleted, this line is stale — re-export
  **reports** it (it can't safely rewrite user-owned `app.rs`); see §8.
- `AppState` is `Clone` because every field is a cheap handle (`NavPath`,
  `Signal`, `Rc`). The build closure holds a clone that observes the same cells,
  so a handler's `state.<signal>.set(..)` triggers a rebuild. **Use signal-typed
  fields for reactive state** — a handler takes `&AppState`, so mutation happens
  through the shared handles, not through `&mut`.
- One stub handler per named event. Empty = a no-op, so the app exports and runs
  before any logic is written.

---

## 6. `main.rs` glue

```rust
fn main() {
    let state = AppState::new();
    lumina_ui::app("My App")
        .size(1024, 768)
        .global_shortcut(Shortcut::key_only(Key::Escape), "Back", {
            let nav = state.nav.clone();
            move || { if nav.can_pop() { nav.system_back(); } }
        })
        .build({
            let state = state.clone();
            move |_cx| view(&state)
        })
        .run();
}
```

- **Escape→back is wired explicitly here** — it is *not* automatic.
  `NavigationStack` owns the *gesture/animation*; the key binding is the app's
  (NAVIGATION_PLAN §6: "app wires the key, no engine auto-back hook yet").
  Overlays still self-dismiss on Escape *before* this shortcut runs, so the order
  composes (open sheet → Esc closes sheet; no overlay → Esc goes back).
- Window title/size come from project metadata and the start screen's
  dimensions; artboard-driven min-size lands with §1.10.

---

## 7. Worked example

**Project:** two screens. `Home` (start) has a "Settings ›" button
(`on_click → NavigateTo { Settings, Push }`) and a "Save" button
(`on_click → Handler "Saved"`). `Settings` has a "Back" affordance.

`ui.rs` (generated):

```rust
use lumina_ui::prelude::*;

use crate::app::AppState;

#[derive(Clone, PartialEq, Eq)]
pub enum Screen {
    Home,
    Settings,
}

pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route {
                Screen::Home => home_view(&state),
                Screen::Settings => settings_view(&state),
            }
        })
        .screen_label(screen_label)
        .build()
}

fn home_view(state: &AppState) -> View {
    vstack(vec![
        label("Home").build(),
        button("\u{2192} Settings").build().on_click({
            let nav = state.nav.clone();
            move || nav.push(Screen::Settings)
        }),
        button("Saved").build().on_click({
            let state = state.clone();
            move || crate::app::saved(&state)
        }),
    ])
    .gap(12.0)
    .build()
}

// settings_view, screen_label … omitted
```

`app.rs` (scaffolded once): `AppState { nav, /* your signals */ }`,
`AppState::new` seeding `NavPath::new(Screen::Home)`, and a stub
`pub fn saved(state: &AppState)` handler for the user to fill in.

---

## 8. Re-export & diffing

On re-export, `ui.rs` and `main.rs` are regenerated wholesale (no user content).
`app.rs` is preserved; the builder computes a diff against the previous export
manifest and **reports** (never edits user code):

- **Screens.** Added → no action needed (the `match` in `view` is regenerated).
  Removed/renamed start screen → report: "Start screen `Home` no longer exists —
  update `AppState::new`."
- **Named events.** Added → "New event `Saved` — add `pub fn saved(state:
  &AppState)` to app.rs." (the regenerated `ui.rs` now calls it, so the project
  won't compile until the handler exists). Removed → "Event `Saved` removed — its
  handler `fn saved` in app.rs is now unused."

Because navigation isn't a handler, screen changes never strand a handler — only
the start-screen seed or the handler set can drift. `Project::broken_nav_refs`
already catches dangling `NavigateTo` targets *before* export.

---

## 9. Identifier rules

- **Screen → enum variant:** display name → `PascalCase`, strip non-XID chars,
  prefix `Screen` if it starts with a digit, suffix `_` for keyword collisions
  (`Self` → `Self_`). De-dupe with a numeric suffix (`Home`, `Home2`).
- **Screen → view fn:** same root → `snake_case` + `_view`.
- **Event → handler fn:** event name → `snake_case`, prefix `handler_` if empty
  or digit-leading, suffix `_` for keyword collisions (`match` → `match_`),
  de-duped independently.
- Maintain a name → ident map for the whole export so `view()`, `{screen}_view`,
  `screen_label`, and the handler calls agree. The map is keyed on the screen /
  event name (the de-facto stable identity today — navigation targets screens by
  name; if screens gain a separate id later, only the key changes).

---

## 10. Scope boundaries & deferred

- **Per-widget-tree codegen.** Landed as a separate task since
  ([`export-widget-tree-codegen.md`](export-widget-tree-codegen.md)): screen
  bodies are the real `WidgetNode` tree, and a value-bearing event lowers to
  `move |_| crate::app::<h>(&state)` with the value read back from the generated
  `UiState`, rather than widening the handler signature.
- **Overlays (§1.14).** `view()` will append one `.sheet/.drawer/.modal/`
  `.fullscreen_cover` (or `.present(..)`) per overlay screen, and present/dismiss
  will lower to direct `Signal<bool>` sets (the signal-native treatment, like
  navigation). Blocked on the description-format types (`ScreenPresentation`,
  `PresentOverlay`/`DismissOverlay`) — none exist yet. This design leaves the
  single insertion point commented in `view()`.
- **Per-entry scope, result channel, pop guard, custom transitions.** All
  available on the primitives but unused by the first cut (`_scope` ignored, no
  `block_pop`, default `SlidePush`). Natural follow-ups once authoring affordances
  exist (e.g. a per-screen "confirm before leaving" toggle → `block_pop`).

---

## 11. Decisions

Resolved:

1. **The event model is signal-native** (§2). No `Message` enum, no `Dispatch`,
   no `update()` reducer. Navigation lowers to direct `state.nav.*()` calls; a
   named event lowers to a call to a user-owned handler `crate::app::{handler}
   (&state)`. Overlay present/dismiss get the same treatment (direct `Signal<bool>`
   sets). This supersedes §1.5's earlier MVU framing, which imported a pattern
   from toolkits (Iced/Elm) that don't share lumina-ui's reactive model.
2. **`EventAction::NavigateBack` will be added** — one variant + inspector entry +
   a `nav.back()` lowering — with the event-wiring inspector work.
3. **Back lowers to `nav.back()`** (guard-aware), never raw `nav.pop()`.
4. **`main.rs` is regenerated every export.** It carries no user logic — title,
   size, and the Escape→back shortcut all derive from project state; custom
   startup belongs in `app.rs`/`AppState::new`.
5. **Handlers take `&AppState`, not `&mut`.** Mutation happens through shared
   signal handles, matching the reference app; a `&mut` reducer would be an MVU
   artifact and would not actually propagate to the live view.
