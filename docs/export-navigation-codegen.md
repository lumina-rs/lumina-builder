# Export Codegen — Navigation Core (§1.5 draft)

**Status:** approved (navigation core); ready to implement. Scope: the *navigation* slice of §1.5 — the route
type, the screen dispatch, per-screen view functions, navigation event wiring,
and the `AppState`/`main.rs` plumbing that makes them run. **Out of scope here**
(tracked separately): overlay presentation (§1.14), the message/`update()`
dispatch harness (the rest of §1.5), widget-tree codegen for individual widgets,
and asset embedding.

This draft is grounded on the *as-built* lumina-ui navigation runtime
(`../lumina-ui/docs/NAVIGATION_PLAN.md`, `src/nav/`, `src/overlay/`) and on the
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

Navigation rides on two handles, both cheap-`Clone` reactive cells:

- `NavPath<R>` — the history. `new(root)`, `push`, `replace_top`, `set_root`,
  `pop`, `back`, `system_back`, `can_pop`, `top() -> Option<R>` (`src/nav/path.rs`).
- `NavigationStack::new(&nav).destination(|route, scope| …).build()` — renders
  the top route as live content and owns transitions/back (`src/nav/stack.rs`).
  The destination closure is **`Fn(&R, &EntryScope) -> View`** — two args.

The whole `navigation_demo` "App" is one `#[derive(Clone)]` struct of signals +
`NavPath`, cloned into the build closure. **Our generated `AppState` follows the
same shape.**

---

## 2. Key decision: navigation is *direct*, not message-routed

§1.5's literal text puts `NavigateTo(Screen)` / `NavigateBack` in the `Message`
enum and pre-wires `update()` arms. The reference app does **not** do this —
every navigation is a direct call inside an `on_click` closure:

```rust
// navigation_demo.rs — drilling in, resetting, going back
.on_click({ let nav = app.nav.clone(); move || nav.push(Route::Item(n)) })
.on_click({ let nav = app.nav.clone(); move || nav.set_root(Route::Library) })
.on_click({ let nav = app.nav.clone(); move || { nav.back(); } })
```

**Decision (approved): generate navigation as direct `nav.*()` calls — not message routing.**

| | Option A — `Message::NavigateTo` | **Option B — direct `nav.*()` (recommended)** |
|---|---|---|
| NavMode | must encode `mode` in the variant → `NavigateTo(Screen, Mode)` or 3 variants (awkward) | codegen picks the method per `mode` — trivial |
| Message enum | polluted with structural nav variants | **user events only** |
| Wiring | widget → `dispatch` → `update()` arm → `nav.push` (3 hops) | widget closure → `nav.push` (1 hop) |
| Matches reference app | no | **yes** |
| Nav from user logic | via message | `state.nav.push(..)` directly in any `update()` arm (see below) |

The one thing Option A appears to buy — *navigating from `update()` logic*
("after save, go to Dashboard") — Option B gives for free: `AppState` owns
`nav: NavPath<Screen>`, and `update(state: &mut AppState, …)` can call
`state.nav.push(Screen::Dashboard)` in any arm. So Option B loses nothing.

**Plan reconciled.** §1.5 is updated to match: `NavigateTo`/`NavigateBack` are no
longer generated `Message` variants and the "pre-wired nav arms" bullet is gone.
Navigation needs *no* user code and *no* message variant; logic-driven navigation
uses `state.nav.*()` inside `update()`. The same treatment extends to overlay
present/dismiss (direct `Signal<bool>` sets, not messages — §1.14).

---

## 3. File layout & ownership

```
src/
├── ui.rs     GENERATED (overwritten every export)
│   ├── enum Screen                       // the route type
│   ├── enum Message                      // user event variants only (§ message harness)
│   ├── fn view(state: &AppState) -> View // NavigationStack over Screen
│   └── fn {screen}_view(state) -> View   // one per screen
│
├── app.rs    USER-OWNED (scaffolded once, never overwritten)
│   ├── struct AppState { nav, /* user fields */ }
│   ├── impl AppState { fn new() -> Self } // seeds nav to the start screen
│   └── fn update(state: &mut AppState, msg: Message)  // user fills arms
│
└── main.rs   GENERATED glue (regenerated; carries no user logic)
    └── app(..).global_shortcut(Escape → back).build(|_| view(&state)).run()
```

`Screen` and `view`/`{screen}_view` are pure functions of the description format
→ `ui.rs`. `AppState` lives in `app.rs` because the user extends it; the builder
only *scaffolds* it and, on re-export, **warns** rather than edits (§8).

---

## 4. Generated `ui.rs`

### 4.1 `Screen` enum

One unit variant per screen, in project order. Parameterless (the builder's
screens carry no route data today). Start screen is not special in the type —
it's chosen by `AppState::new`.

```rust
#[derive(Clone, PartialEq)]
pub enum Screen {
    Home,
    Settings,
}
```

- Derives: `Clone + PartialEq` are required by `NavPath<R: Clone + PartialEq>`.
  Add `Eq` (free, enables `match`/`HashSet` ergonomics) and, behind a future
  flag, `Serialize, Deserialize` when we wire state restoration (`NavPath::from`).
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
        .screen_label(screen_label)   // for a11y announce + optional chrome
        .build()
    // .sheet/.drawer/.modal(...) appended here per overlay screen — §1.14, deferred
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

Each takes `&AppState` so its event closures can capture `state.nav` / dispatch.
The body is the general widget-tree codegen (separate task); this draft only
specifies how the **events** on those widgets lower.

### 4.4 Event wiring — the lowering table

Every `EventAction` on a widget lowers at the `on_click`/`on_change`/… call:

| `EventAction` | Generated closure |
|---|---|
| `NavigateTo { screen, mode: Push }` | `{ let nav = state.nav.clone(); move \|\| nav.push(Screen::T) }` |
| `NavigateTo { screen, mode: Replace }` | `{ let nav = state.nav.clone(); move \|\| nav.replace_top(Screen::T) }` |
| `NavigateTo { screen, mode: Reset }` | `{ let nav = state.nav.clone(); move \|\| nav.set_root(Screen::T) }` |
| *(back affordance)* | `{ let nav = state.nav.clone(); move \|\| { nav.back(); } }` |
| `Message { name }` | `{ let d = state.dispatch.clone(); move \|\| d(Message::Name) }` †|

† The `Message` row is the **interface to the dispatch harness** (the other half
of §1.5), shown for completeness — its internals are out of scope here. The nav
rows are fully specified by this draft.

Notes:
- **`back()` not `pop()`.** The reference uses `nav.back()` for back buttons; it
  routes through the pop guard (so a future "discard changes?" guard catches it).
  Raw `pop()` would bypass that. **Decided: emit `back()`** (§1.5 updated; it
  previously said `pop()`).
- **Decided: add `EventAction::NavigateBack`** — one variant + an inspector entry
  + this `nav.back()` lowering — landing with the event-wiring inspector work, so
  a Back button can be a wired widget event. Until it ships, back is app-chrome
  only (the affordance the screen's view draws), not a wireable widget event.

---

## 5. Generated `app.rs` scaffold (first export only)

```rust
pub struct AppState {
    pub nav: NavPath<Screen>,
    pub dispatch: Dispatch,   // from the message harness; see §message-harness
    // ── your fields go below; re-export never touches them ──
}

impl AppState {
    pub fn new() -> Self {
        Self {
            nav: NavPath::new(Screen::Home),   // ← the project's start screen
            dispatch: Dispatch::placeholder(),
        }
    }
}

pub fn update(state: &mut AppState, message: Message) {
    match message {
        // one empty arm per user message variant; you fill these in.
        // navigation is available here too, e.g. state.nav.push(Screen::Home);
    }
}
```

- `NavPath::new(Screen::Home)` seeds the **start screen** (`Project::start_screen`).
  If the start screen is later renamed/deleted, this line is stale — re-export
  **warns** (it can't safely rewrite user-owned `app.rs`); see §8.
- `AppState` is `Clone` in practice because every field is a cheap handle
  (`NavPath`, `Signal`, `Rc`); the build closure clones it. Derive or hand-impl
  `Clone` in the scaffold.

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

- **Escape→back is wired explicitly here** — it is *not* automatic (§1.5's earlier
  "wired by `NavigationStack`" wording is fixed). `NavigationStack` owns the
  *gesture/animation*; the key binding is the app's (NAVIGATION_PLAN §6: "app
  wires the key, no engine auto-back hook yet").
  Overlays still self-dismiss on Escape *before* this shortcut runs, so the order
  composes (open sheet → Esc closes sheet; no overlay → Esc goes back).
- Window title/size come from project metadata; min-size from the artboard once
  §1.10 lands.

---

## 7. Worked example

**Project:** two screens. `Home` (start) has a "Settings ›" button
(`on_click → NavigateTo { Settings, Push }`) and a "Save" button
(`on_click → Message "Saved"`). `Settings` has a "Back" affordance.

`ui.rs` (generated):

```rust
use lumina_ui::prelude::*;
use lumina_ui::{NavPath, NavigationStack};
use crate::app::{AppState, update};   // user-owned

#[derive(Clone, PartialEq, Eq)]
pub enum Screen { Home, Settings }

#[derive(Clone)]
pub enum Message { Saved }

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
        button("Settings ›").build().on_click({
            let nav = state.nav.clone();
            move || nav.push(Screen::Settings)
        }),
        button("Save").variant(ButtonVariant::Primary).build().on_click({
            let d = state.dispatch.clone();
            move || d(Message::Saved)
        }),
    ]).gap(12.0).build()
}

fn settings_view(state: &AppState) -> View {
    vstack(vec![
        button("‹ Back").variant(ButtonVariant::Ghost).build().on_click({
            let nav = state.nav.clone();
            move || { nav.back(); }
        }),
    ]).gap(12.0).build()
}

fn screen_label(route: &Screen) -> String {
    match route {
        Screen::Home => "Home".to_string(),
        Screen::Settings => "Settings".to_string(),
    }
}
```

`app.rs` (scaffolded once): `AppState { nav, dispatch, … }`,
`AppState::new` seeding `NavPath::new(Screen::Home)`, and `update` with one empty
`Message::Saved` arm.

---

## 8. Re-export & diffing

On re-export, `ui.rs` and `main.rs` are regenerated wholesale (no user content).
`app.rs` is preserved; the builder computes two diffs against the previous export
manifest and **reports** (never edits user code):

- **Screens.** Added → no action needed (the `match` in `view` is regenerated;
  `AppState::new`'s start-screen line is user-owned so a *new start screen* is
  surfaced as a warning). Removed/renamed start screen → warn: "Start screen
  `Home` no longer exists — update `AppState::new`."
- **Message variants.** Added → "New event `Saved` — add an arm in `update()`."
  Removed → "Event `Saved` removed — its `update()` arm is now unreachable."
  (Mirrors `workflow.md` step 5.)

Because navigation isn't in `Message`, screen changes never produce dangling
`update()` arms — only the start-screen seed can go stale. `Project::broken_nav_refs`
already catches dangling `NavigateTo` targets *before* export.

---

## 9. Identifier rules

- **Screen → enum variant:** display name → `PascalCase`, strip non-XID chars,
  prefix `Screen` if it starts with a digit, map Rust keywords (`Self`, `Match`)
  by suffixing `_`. De-dupe collisions with a numeric suffix (`Home`, `Home2`).
- **Screen → view fn:** same root → `snake_case` + `_view`.
- Maintain a screen-id → ident map for the whole export so `view()`,
  `{screen}_view`, and `screen_label` agree. The map is keyed on the stable
  screen identity, not the (mutable) display name.

---

## 10. Scope boundaries & deferred

- **Overlays (§1.14).** `view()` will append one `.sheet/.drawer/.modal/`
  `.fullscreen_cover` (or `.present(..)` for non-default configs) per overlay
  screen. Blocked on the description-format types (`ScreenPresentation`,
  `PresentOverlay`/`DismissOverlay`) — none exist yet. This draft leaves the
  single insertion point commented in `view()`.
- **Message/`update()` harness.** How `state.dispatch(Message::X)` actually
  invokes `update(&mut AppState, _)` over lumina-ui's signal model (interior
  mutability + reactive rebuild) is the *other* half of §1.5. This draft only
  consumes its interface (`Dispatch`, `Message`).
- **Per-entry scope, result channel, pop guard, custom transitions.** All
  available on the primitives but unused by the first cut (`_scope` ignored, no
  `block_pop`, default `SlidePush`). Natural follow-ups once authoring affordances
  exist (e.g. a per-screen "confirm before leaving" toggle → `block_pop`).

---

## 11. Decisions

Resolved (approved 2026-06-04):

1. **Navigation is direct, not message-routed** (Option B, §2). `NavigateTo` /
   `NavigateBack` are not `Message` variants; §1.5 reconciled. Overlay
   present/dismiss get the same treatment (direct `Signal<bool>` sets).
2. **`EventAction::NavigateBack` will be added** — one variant + inspector entry +
   the `nav.back()` lowering — with the event-wiring inspector work, so a Back
   button can be a wired widget event.
3. **Back lowers to `nav.back()`** (guard-aware), never raw `nav.pop()`.
4. **`main.rs` is regenerated every export.** It carries no user logic — title,
   size, and the Escape→back shortcut all derive from project state; custom
   startup belongs in `app.rs`/`AppState::new`.

Forward dependency (settled with the message harness, not now):

- **How `dispatch(Message)` invokes `update(&mut AppState, _)`** over lumina-ui's
  signal model — and therefore exactly where `AppState`/`Dispatch` live — is the
  other half of §1.5. The nav core only consumes that interface; the working
  assumption is `AppState` in `app.rs` holding `nav` + `dispatch`.
