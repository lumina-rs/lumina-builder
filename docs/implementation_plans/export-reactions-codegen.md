# Export Codegen — Cross-Cutting Reactions (§1.17 / §1.18 / §1.19)

**Status:** approved (not yet implemented). Scope: one coherent **reaction model**
spanning **Toast Reactions (§1.17)**, **Confirmation Guards (§1.18)**, and
**Keyboard Shortcuts (§1.19)** — three features that attach behavior to a *named
event* regardless of which widget (or shortcut) fired it. This extends the
signal-native export established in [`export-navigation-codegen.md`](../completed/export-navigation-codegen.md)
(commits `2b68ee6`, `d457670`).

This design is grounded on the *as-built* lumina-ui runtime: the overlay
presentation model in `../lumina-ui/src/overlay/`, the dialog/toast widgets in
`../lumina-ui/src/widgets/`, the shortcut API in `../lumina-ui/src/app.rs`, and —
crucially — the canonical reference `../lumina-ui/examples/navigation_demo.rs`,
which **already hand-writes a confirmation guard** (its "discard changes?" modal).
We generate *toward* that idiom.

**All three slices now compile against today's lumina-ui.** Guards and shortcuts
always did; the `ToastHost` primitive this design required has since **landed in
lumina-ui** (§11) — `ToastHost`, `ToastId`, `ToastPosition`, and the
`.toasts(&host)` root attach, with one deviation from the shape assumed here:
`show` takes the `Toast` *builder*, not a built `View` (the host owns the dismiss
wiring). Examples below reflect the landed API.

---

## 1. The problem: cross-cutting reactions without a bus

All three features are **reactions keyed to a named event**: "when the
`DeleteItem` event fires — from any button, on any screen, or from a keyboard
shortcut — confirm first, then toast the result." Configure once; fires
everywhere it is wired.

In the original MVU framing (§1.5's early text) this was easy: every event was a
`Message` flowing through one `update(&mut State, Message)` reducer, so a
reaction was a match arm at that single choke point — `toast_for_message(&Message)`,
a `DialogManager` that intercepts messages, `app.shortcut(.., || Message::Save)`.

**Signal-native has no choke point.** Per the navigation design, a wired event
lowers *inline* in the widget's closure to one of two direct calls:

```rust
.on_click({ let nav = state.nav.clone(); move || nav.push(Screen::Settings) })   // navigation
.on_click({ let state = state.clone(); move || crate::app::saved(&state) })       // named event
```

There is no `Message` value and no central function to intercept. So the question
this design answers: **where does a configured reaction (show a toast, gate behind
a confirm, bind a shortcut) get composed, when there is nothing to hook?**

The seam is the one the navigation design already established: the **named event**
(`EventAction::Handler { name }`) — a *build-time* wiring point, not a runtime
value. Every reaction and every shortcut keys to it.

---

## 2. The fork

The handover sketched two shapes. Both are evaluated honestly below.

### (B) Handler-invokes-API — rejected

The user's handler body calls the reaction APIs itself:

```rust
// app.rs — user-owned
pub fn delete_item(state: &AppState) {
    state.items.update(|v| v.remove(idx));
    state.toasts.show(toast("Item deleted"), Duration::from_secs(5));
}
```

This fails the locked requirement on three counts:

1. **"Configure once *in the builder*" is lost.** `app.rs` handler bodies are
   user-owned — the builder scaffolds them once and never edits them (nav design
   §5, §8). So a toast configured in the inspector generates *nothing*; the user
   must hand-write it. The builder config becomes documentation, not code. That is
   not a re-derivation of the feature — it is its abandonment.
2. **Guards cannot gate from inside the handler.** A confirm guard must run
   *before* the handler and *prevent* it on cancel. A handler that opens its own
   dialog has already started running — it cannot un-invoke itself. The user would
   have to manually restructure the handler to defer all its work into the
   dialog's `on_confirm` callback, and the builder's "require confirmation" toggle
   would, again, generate nothing.
3. **It pollutes the handler.** The signal-native design prizes handlers that
   "read like hand-written lumina-ui." Folding cross-cutting chrome (a toast, a
   confirm dialog) into domain logic muddies exactly the separation the design was
   built to keep clean.

### (A) Generated per-event wrapper — chosen

For each named event that has a reaction, `ui.rs` generates a thin
`fire_<event>(&state)` function that **composes the configured reactions and then
calls the user's handler**. Every trigger — widget closures and shortcuts — calls
the wrapper instead of the handler directly. Events with *no* reaction lower
directly to the handler exactly as today (zero overhead).

This preserves everything (A) must:

| Requirement | How (A) satisfies it |
|---|---|
| Configure once *in the builder* | The wrapper is generated from project-level reaction config. |
| Fires everywhere it's wired | Every widget closure and shortcut routes through `fire_<event>`. |
| Handlers stay clean | `crate::app::<handler>` is still pure domain logic; chrome lives in the wrapper. |
| Guards can gate | The wrapper calls the handler *inside* the dialog's `on_confirm` — cancel ⇒ handler never runs. |
| `app.rs` untouched | The wrapper lives in regenerable `ui.rs`. |

**This is not the MVU bus the navigation design rejected.** The rejected thing was
a *central* reducer every event funnels through, plus a `Message` enum reifying all
events, plus a `Dispatch` handle. (A) has **none** of those: no enum (events are
never values), no central function (one small fn *per reacting event*), no dispatch
(the caller names the wrapper statically and calls it directly). The wrapper is to
events what the generated `{screen}_view` functions are to screens — many small,
named, directly-called generated functions. The navigation design *already*
treats "what a named event lowers to" as a generated decision (today:
`crate::app::{handler}`). (A) changes that target to `fire_<event>` **only when a
reaction exists**, and the wrapper itself calls `crate::app::{handler}`.

**Decision: (A), emitted per-reacting-event, zero-overhead otherwise.**

---

## 3. Runtime constraints we generate against

The mechanism is shaped by what lumina-ui actually offers today (verified in
source; absence is as load-bearing as presence).

1. **Presentation is declarative, not imperative.** There is no
   `cx.present(view)` / `OverlayLayer::push(..)` / `confirm(..)` service. A dialog
   is shown by attaching `view.modal(&visible, || content)` (`PresentExt`,
   `src/overlay/components.rs`) and flipping a **persistent `Signal<bool>`**.
   `navigation_demo.rs` does exactly this for its discard guard:

   ```rust
   // App state (persistent): show_discard: Signal<bool>
   NavigationStack::new(&app.nav)/* … */.build()
       .modal(&app.show_discard, { let app = app.clone(); move || discard_modal(&app) })
   // discard_modal's "Discard" button: runs the action, then app.show_discard.set(false)
   ```

   Backdrop-tap and Escape auto-set the signal `false` (`src/overlay/resolver.rs`);
   the dialog's own buttons set it `false` themselves.

2. **The toast manager exists now.** `toast(msg) -> Toast` builds the *card*;
   the *system* around it — `ToastHost` in `src/widgets/toast_host.rs`, which owns
   active toasts, stacks them in a corner overlay layer, queues overflow past
   five, and auto-dismisses each on a timer — landed in lumina-ui (§11). At the
   time this design was written it did not exist; the sections below generate
   against the landed API.

3. **State lifetime.** `Signal::new()` inside a view is dropped when the function
   returns — local signals do **not** survive rebuilds. Durable reactive state must
   live in the app struct cloned into the build closure, *or* in
   `EntryScope::state(slot, init)` (`src/nav/scope.rs`), which persists per
   navigation entry and is dropped on pop. The build `cx` (`AppContext`) offers no
   state services.

4. **Cross-cutting guards are app-lifetime.** A guarded event fires from multiple
   widgets across multiple screens *and* from a global shortcut (which belongs to
   no screen). Its dialog must render over whatever is currently on top, and its
   visibility must be reachable from every trigger. So guard state cannot be
   per-screen (`EntryScope` is the right home for §1.14 *overlay screens*, not for
   cross-cutting reactions) — it must be app-lifetime, attached once at the
   `NavigationStack` root, exactly like `navigation_demo`'s `show_discard`.

5. **Shortcuts are clean today.** `AppBuilder::shortcut(Shortcut, &str, FnMut())`
   and `.global_shortcut(..)` exist; the handler captures state by clone (as
   `main.rs` already does for Escape→back). `Shortcut::new(Modifier, Key)`,
   `Shortcut::key_only(Key)`, `Shortcut::with_modifiers(iter, Key)` and
   `Modifier { Primary, Shift, Alt, Ctrl, Cmd }` are re-exported from lumina. No
   new primitive needed.

---

## 4. The mechanism

### 4.1 When a wrapper exists

An event `E` (handler fn `h`) gets a generated `fire_<h>` **iff** it has a toast
reaction or a confirmation guard. A shortcut alone does *not* require a wrapper —
it can call the bare handler. Formally:

- `E` has a reaction (toast or guard) → emit `pub fn fire_<h>(state: &AppState)`;
  all triggers for `E` call `fire_<h>(&state)`.
- `E` has no reaction → all triggers call `crate::app::<h>(&state)` (today's
  lowering, unchanged).

A project with zero reactions generates byte-identical output to today.

### 4.2 Generated reaction state: `UiState`

Guard visibility signals and the toast host are app-lifetime (§3.4) but must live
somewhere the builder can regenerate freely. The user-owned `AppState` is not that
place. The resolution: a **generated** `UiState` struct in `ui.rs`, *embedded* in
`AppState` as one stable field `ui`.

```rust
// ui.rs — GENERATED, regenerated every export
#[derive(Clone)]
pub struct UiState {
    pub settings_volume: Signal<f32>,      // one per stateful widget (already emitted)
    pub delete_item_guard: Signal<bool>,   // one per guarded event
    pub toasts: ToastHost,                  // present iff any toast configured (§4.6)
}
impl UiState {
    pub fn new() -> Self {
        Self { delete_item_guard: Signal::new(false), toasts: ToastHost::new() }
    }
}
```

```rust
// app.rs — USER-OWNED, scaffolded once
pub struct AppState {
    pub nav: NavPath<Screen>,
    pub ui: UiState,            // the reaction-state seam
    // your fields …
}
impl AppState {
    pub fn new() -> Self {
        Self { nav: NavPath::new(Screen::Inventory), ui: UiState::new() }
    }
}
```

Why a sub-struct rather than fields on `AppState` directly: adding a guard adds a
field. If those fields were on `AppState` (user-owned), every new guard would force
an `app.rs` edit. Bundled into the *generated* `UiState`, a new guard grows
`UiState` in `ui.rs` and `app.rs`'s `ui: UiState` field stays stable — **reactions
never touch `app.rs` after the seam exists.** Everything reads uniformly as
`state.ui.*`, with no signature churn to `view`/`{screen}_view`/`fire_*` (all keep
taking `&AppState`), and the seam stays reachable from user handlers for the
code-driven case (`state.ui.toasts.show(..)`).

*Alternative considered:* thread a generated `ui: &UiState` parameter through
`view`/wrappers, born in generated `main.rs`, so `app.rs` is never touched at all.
Rejected: it churns every signature, breaks the uniform `state.*` model, and denies
user handlers the code-driven toast API. The one-time seam edit (§4.3) is the
smaller cost.

### 4.3 The seam is introduced lazily

> **Built already.** Widget-tree codegen
> ([`export-widget-tree-codegen.md`](../completed/export-widget-tree-codegen.md)
> §9) brought `UiState` forward: a stateful widget needs the same home a guard
> signal does, and splitting them would have made the second one a migration.
> The struct, the `ui` field, and the lazy rule below all exist; this design adds
> *fields* to a struct that is already there, and widens the trigger from
> "at least one reaction" to "at least one stateful widget **or** reaction".

`UiState` and the `ui` field appear **only when the project has at least one
stateful widget or reaction**:

- **First export with either present** → the `app.rs` scaffold already includes
  `pub ui: UiState` and `ui: UiState::new()`. No user action.
- **Either added to a project exported earlier without any** → the existing
  user-owned `app.rs` lacks `ui`, and the regenerated `ui.rs` now references
  `state.ui.*`, so it won't compile until the user adds two lines. Re-export
  **reports** this once (§8), the same "your `app.rs` predates this — add it" model
  used for newly-added event handlers. After the field exists, no further edits.
- **Neither** → no `UiState`, no `ui`, byte-identical to the navigation core.

### 4.4 The wrapper `fire_<h>`

The wrapper composes reactions around the handler. Its body depends on the
configured reactions for `E` (toast `T`, guard `G`):

**No guard, toast only** — run the handler, then show the toast:

```rust
pub fn fire_saved(state: &AppState) {
    crate::app::saved(state);
    state.ui.toasts.show(
        toast("Document saved").variant(ToastVariant::Success),
        Duration::from_secs_f32(3.0),
    );
}
```

**Confirm guard (gating)** — the wrapper only *opens* the dialog; the handler (and
any toast-after) runs in the dialog's `on_confirm`, defined where the dialog is
attached (§4.5):

```rust
pub fn fire_delete_item(state: &AppState) {
    state.ui.delete_item_guard.set(true);
}
```

**Alert guard (informational)** — per §1.18 the handler has already conceptually
run; the dialog is an acknowledgment shown after. The wrapper runs the handler then
opens an `alert_dialog`:

```rust
pub fn fire_save_failed(state: &AppState) {
    crate::app::save_failed(state);
    state.ui.save_failed_alert.set(true);
}
```

In every case the wrapper is flat, named, and directly called. No reaction logic is
emitted in two places: the handler-plus-toast core lives in *either* the wrapper
body (no guard) *or* the dialog's `on_confirm` (guard), never both.

### 4.5 Guard presentation (declarative, in `view()`)

Because presentation is declarative (§3.1), each guarded event contributes one
`.modal(&state.ui.<e>_guard, || <dialog>)` chained onto the `NavigationStack` in
`view()`, mirroring `navigation_demo`. `confirm_dialog`/`alert_dialog` and
`.modal` all exist today.

```rust
pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({ let state = state.clone(); move |route, _scope| match route {
            Screen::Inventory => inventory_view(&state),
        }})
        .screen_label(screen_label)
        .build()
        .modal(&state.ui.delete_item_guard, {
            let state = state.clone();
            move || confirm_dialog("Delete Item", "This cannot be undone.")
                .danger(true)
                .confirm_label("Delete")
                .on_confirm({
                    let state = state.clone();
                    move || {
                        crate::app::delete_item(&state);          // the gated handler
                        state.ui.toasts.show(/* toast-after, if configured */);
                        state.ui.delete_item_guard.set(false);
                    }
                })
                .on_cancel({
                    let state = state.clone();
                    move || state.ui.delete_item_guard.set(false) // + cancel_event handler if set
                })
                .build()
        })
        .toasts(&state.ui.toasts)   // toast render site, if any toast configured (§11)
}
```

- `confirm` runs the handler (and toast-after) then closes; `cancel` closes (and
  fires `cancel_event` if configured). `danger(true)` styles the confirm button
  destructively (maps from `ConfirmationGuard::destructive`).
- **Escape composes correctly** with the existing Escape→back: overlays
  self-dismiss on Escape *before* the app shortcut runs (nav design §6), so an open
  guard closes on Escape; with no guard open, Escape goes back.
- **Backdrop/Escape dismissal is a silent cancel** — it sets the signal `false` but
  does not fire `cancel_event` (the `.modal(&vis, ..)` form has no `on_dismiss`
  hook; only the dialog's explicit Cancel button does). If a guard's `cancel_event`
  must fire on *every* dismiss path, codegen would emit the `Modal::new(&vis)
  .content(..).on_dismiss(..).build()` form instead — flagged as a refinement in
  §10 pending verification of the no-trigger `Modal` attachment.

### 4.6 Toast presentation (via the landed `ToastHost`)

With the `ToastHost` primitive (§11, landed), toasts are a one-liner from the
wrapper (or the guard's `on_confirm`). Note `show` takes the **unbuilt `Toast`
builder** — the host wires the ✕/action buttons into its own dismissal, so it
needs the builder, not `.build()`'s `View`:

```rust
state.ui.toasts.show(
    toast("Item deleted")
        .variant(ToastVariant::Info)
        .action("Undo")
        .on_action({ let state = state.clone(); move || crate::app::undo_delete(&state) }),
    Duration::from_secs_f32(5.0),   // Duration::ZERO ⇒ sticky (always dismissible)
);
```

- The host owns stacking, the corner overlay layer, enter/exit animation, and
  per-toast auto-dismiss timers (internally via `lumina::TimerHandle`). The
  generated app supplies only the configured `Toast` and its duration.
- A toast **action button** firing a follow-on named event lowers like any other
  trigger: `fire_<that_event>` if it has reactions, else `crate::app::<handler>`
  (here `undo_delete`, which has none). The follow-on becomes a named event needing
  a handler (§7).

### 4.7 Shortcuts (in `main.rs`)

Each `KeyboardShortcut` becomes one `.shortcut(..)` call in the generated `main.rs`
glue, inserted after the existing Escape→back `global_shortcut`, before `.build`.
The handler closure captures `state` by clone and routes through the same trigger
path as widgets:

```rust
.shortcut(Shortcut::new(Modifier::Primary, Key::Delete), "Delete Item", {
    let state = state.clone();
    move || fire_delete_item(&state)     // reacting event ⇒ wrapper; else crate::app::<h>
})
```

So a shortcut **automatically inherits** the event's guard and toast (§1.19's
promise) — Cmd+Delete opens the same confirm dialog the button does, because both
call `fire_delete_item`.

- **Construction:** zero modifiers → `Shortcut::key_only(Key::X)`; one →
  `Shortcut::new(Modifier::_, Key::X)`; many → `Shortcut::with_modifiers([..], Key::X)`.
- **Modifier mapping:** description `Cmd → Modifier::Primary` (platform-mapped: Cmd
  on macOS, Ctrl elsewhere — the intent of "the primary modifier"); `Ctrl →
  Modifier::Ctrl`; `Shift → Shift`; `Alt → Alt`.
- **Key mapping:** the description's `key: String` (e.g. `"Delete"`, `"s"`,
  `"ArrowUp"`) maps to a `Key::` variant via a known table; an unrecognized key is
  an `ExportError` (a bad recording can never silently emit broken code).
- **`.shortcut` vs `.global_shortcut`:** default to `.shortcut` (suppressed during
  text input — the safe default for app shortcuts that mirror buttons). A
  per-shortcut "global" opt-in is a later refinement (§10).

### 4.8 The shared mechanism

All three subsystems converge on one path: **named event → `fire_<event>` (if it
reacts) → reactions composed → handler.** Widgets and shortcuts are equivalent
trigger sources, both calling the wrapper; toasts and guards are reactions composed
inside it; a guard gates the handler, a toast follows it. They share the mechanism
rather than inventing three.

---

## 5. The lowering table (extends nav design §4.4)

A named event's lowering now depends on whether it reacts:

| Named event `E` (handler `h`) | Trigger lowers to |
|---|---|
| no reaction | `move \|\| crate::app::{h}(&state)` *(unchanged)* |
| has reaction (toast and/or guard) | `move \|\| fire_{h}(&state)` |

`fire_{h}` body, by reaction set:

| Reactions on `E` | `fire_{h}` body |
|---|---|
| toast only | `crate::app::{h}(state); state.ui.toasts.show(..);` |
| guard `Confirm` (± toast) | `state.ui.{e}_guard.set(true);` |
| guard `Alert` (± toast) | `crate::app::{h}(state); state.ui.{e}_guard.set(true);` |

`view()` attachments, per `E`:

| `E` has | `view()` appends |
|---|---|
| guard `Confirm` | `.modal(&state.ui.{e}_guard, \|\| confirm_dialog(..).on_confirm(run h + toast, close).on_cancel(close).build())` |
| guard `Alert` | `.modal(&state.ui.{e}_guard, \|\| alert_dialog(..).on_confirm(close).build())` |
| any toast (project-wide) | a single trailing `.toasts(&state.ui.toasts)` |

`main.rs`, per `KeyboardShortcut { key, modifiers, event }`:
`.shortcut(<Shortcut>, "<event display>", { let state = state.clone(); move || <fire_{h} | crate::app::{h}>(&state) })`.

Navigation (`NavigateTo`) is unaffected — reactions key to *named events*, not to
navigation (guarding a *navigation* is the `NavigationStack` pop-guard's job, §10).

---

## 6. Description format additions

Three additive fields on `Project`; no schema-version bump (each
`skip_serializing_if`-empty, so v2 files stay byte-stable). All keyed by **event
name** — the `name` in `EventAction::Handler { name }`.

```rust
// src/description.rs — on Project
#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
pub toast_reactions: BTreeMap<String, ToastReaction>,
#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
pub confirmation_guards: BTreeMap<String, ConfirmationGuard>,
#[serde(default, skip_serializing_if = "Vec::is_empty")]
pub keyboard_shortcuts: Vec<KeyboardShortcut>,
```

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToastReaction {
    pub text: String,
    #[serde(default)]
    pub variant: ToastVariant,                       // reuses the existing enum
    #[serde(default = "default_toast_duration")]
    pub duration_secs: f32,                           // 0.0 ⇒ sticky
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ToastActionConfig>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToastActionConfig {
    pub label: String,
    pub event: String,                                // named event fired on tap
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfirmationGuard {
    pub title: String,
    pub message: String,
    #[serde(default)]
    pub variant: GuardVariant,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub destructive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_event: Option<String>,                 // named event fired on cancel
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardVariant { #[default] Confirm, Alert }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyboardShortcut {
    pub key: String,                                  // "s", "Delete", "ArrowUp", "Escape"
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<ShortcutModifier>,
    pub event: String,                                // named event fired
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutModifier { Cmd, Shift, Alt, Ctrl }
```

Notes:

- **`message` → `event` rename.** The plan's structs (§1.17/§1.18/§1.19) used
  `message`/`cancel_message` — MVU vestiges. Signal-native has no messages; these
  are *named events*. Renamed throughout for terminology consistency with
  `EventAction::Handler`.
- **`ToastVariant` is reused** (already in `description.rs`, serializes PascalCase).
- **`GuardVariant` is net-new**; `Widget::Toast`/`Widget::Dialog` and
  `DialogVariant` **never existed** in the current `Widget` enum, so the plan's
  "remove them" is already moot (clarified in the reconciliation).
- **`ShortcutModifier`** is a small serializable description type (house style),
  mapped to lumina's `Modifier` at codegen — mirroring how `NavMode` is a
  description type mapped to `NavPath` calls. The format does not depend on lumina's
  `Modifier` being `Serialize`.
- `default_toast_duration() -> f32 { 3.0 }`; `is_false` already exists.

---

## 7. Identifier rules (extend nav design §9)

The set of **named events needing a handler fn** in `app.rs` was previously *only*
the `EventAction::Handler { name }` found in widget trees. Reactions and shortcuts
introduce new trigger sources that can name events no widget fires. The collection
must become the union of, in this order (first-use, then deduped):

1. Every `EventAction::Handler { name }` across all widget trees *(today's set)*.
2. Every `KeyboardShortcut.event`.
3. Every `ToastActionConfig.event` (toast-action follow-ons).
4. Every `ConfirmationGuard.cancel_event`.

This guarantees a handler exists for every event any trigger can fire — without it,
a shortcut-only or undo-only event would have no handler and the project would not
compile. `IdentMap` gains, alongside `handler_fn(name)`:

- `wrapper_fn(name) -> Option<&str>` — the `fire_<h>` ident for a reacting event.
- `guard_signal(name) -> Option<&str>` — the `UiState` field `<e>_guard` for a
  guarded event.
- `has_reactions()` / `has_toasts()` — whether to emit `UiState` / the `ToastHost`
  field + `.toasts(..)` site.

**Identifier allocation order** (all four ui.rs value-namespace items must be
mutually unique; `Screen`/`UiState` share the type namespace):

1. Reserve the fixed generated idents first: type `Screen`, type `UiState`; fns
   `view`, `screen_label`.
2. Allocate `{screen}_view` and `Screen` variants, deduping around the reserved
   names (a screen named "UiState" pushes the *struct* — or the variant — to a
   numeric suffix; the type-namespace deduper owns both).
3. Allocate `fire_<h>` wrapper idents through a deduper **seeded with** `view`,
   `screen_label`, and every `{screen}_view`, so e.g. a screen "Fire X" and an event
   "x view" cannot both claim `fire_x_view`.
4. Allocate `<e>_guard` `UiState` field idents (their own namespace) from the
   handler ident.

These collisions are rare but real; handling them in the `IdentMap` keeps emission
infallible (nav design §codegen two-phase contract).

---

## 8. Re-export & diffing (extend nav design §8)

`ui.rs`/`main.rs` regenerate wholesale; `app.rs` is reported-on, never edited. The
`ExportManifest` snapshot and `diff` extend to cover reactions. New manifest fields
(serialized alongside `screens`/`start_screen`/`events`):

```rust
pub struct ExportManifest {
    pub screens: Vec<String>,
    pub start_screen: Option<String>,
    pub events: Vec<ExportEvent>,        // now the *unioned* set (§7)
    pub has_reaction_state: bool,        // whether the UiState seam is present
    pub toasted_events: Vec<String>,     // events with a toast reaction
    pub guarded_events: Vec<String>,     // events with a confirmation guard
    pub shortcuts: Vec<String>,          // "combo → event" display strings
}
```

New `ExportChange` variants and their report semantics:

- **`ReactionStateIntroduced`** — *needs action.* Fired when `has_reaction_state`
  goes `false → true` against an `app.rs` that already exists without `ui`:
  "Reactions added — add `pub ui: UiState` to `AppState` and `ui: UiState::new()`
  to `AppState::new` in `app.rs`." The only manual edit the model ever requires,
  and only once.
- **`EventAdded`/`EventRemoved`** — *reused, now over the unioned event set.* A
  shortcut or toast-action that introduces a new event reports the same
  "add `pub fn <h>(state: &AppState)`" as a widget would. (The regenerated `ui.rs`
  calls it, so the project won't compile until the handler exists — identical to
  today's contract.)
- **`ToastReactionChanged`/`GuardChanged`/`ShortcutChanged` {added/removed event}**
  — *informational.* Wrappers, dialogs, and `main.rs` regenerate; no `app.rs` edit
  needed. Surfaced so the user can see what changed.
- **`OrphanedReaction { event }`** — *informational/lint.* A toast or guard keyed to
  an event that no trigger (widget, shortcut, action, cancel) fires — harmless but
  stale (the wrapper is never called). Mirrors §1.8's orphan lints.

`needs_action()` is true only for `ReactionStateIntroduced` and `Event*` — the rest
are informational, so the export UI can rank them.

---

## 9. Worked example

**Project:** one screen, `Inventory` (start), with a "Delete Item" button whose
`on_click` is `Handler { name: "DeleteItem" }`. Project config:

```jsonc
"confirmation_guards": {
  "DeleteItem": { "title": "Delete Item", "message": "This cannot be undone.",
                  "variant": "confirm", "destructive": true, "confirm_label": "Delete" }
},
"toast_reactions": {
  "DeleteItem": { "text": "Item deleted", "variant": "Info", "duration_secs": 5.0,
                  "action": { "label": "Undo", "event": "UndoDelete" } }
},
"keyboard_shortcuts": [ { "key": "Delete", "modifiers": ["cmd"], "event": "DeleteItem" } ]
```

So `DeleteItem` is fired by the button **and** by Cmd+Delete; both gate behind the
same confirm dialog; confirming runs the handler and shows an "Item deleted" toast
with an "Undo" action that fires `UndoDelete`. Named events needing handlers:
`DeleteItem` (widget + shortcut) and `UndoDelete` (toast action).

**`ui.rs`** (generated; comments abbreviated):

```rust
use lumina_ui::prelude::*;
use std::time::Duration;

use crate::app::AppState;

#[derive(Clone, PartialEq, Eq)]
pub enum Screen { Inventory }

#[derive(Clone)]
pub struct UiState {
    pub delete_item_guard: Signal<bool>,
    pub toasts: ToastHost,                  // ⟵ the lumina-ui ToastHost (§11)
}
impl UiState {
    pub fn new() -> Self {
        Self { delete_item_guard: Signal::new(false), toasts: ToastHost::new() }
    }
}

pub fn view(state: &AppState) -> View {
    NavigationStack::new(&state.nav)
        .destination({
            let state = state.clone();
            move |route, _scope| match route { Screen::Inventory => inventory_view(&state) }
        })
        .screen_label(screen_label)
        .build()
        .modal(&state.ui.delete_item_guard, {
            let state = state.clone();
            move || confirm_dialog("Delete Item", "This cannot be undone.")
                .danger(true)
                .confirm_label("Delete")
                .on_confirm({
                    let state = state.clone();
                    move || {
                        crate::app::delete_item(&state);
                        state.ui.toasts.show(
                            toast("Item deleted")
                                .variant(ToastVariant::Info)
                                .action("Undo")
                                .on_action({
                                    let state = state.clone();
                                    move || crate::app::undo_delete(&state)
                                }),
                            Duration::from_secs_f32(5.0),
                        );
                        state.ui.delete_item_guard.set(false);
                    }
                })
                .on_cancel({
                    let state = state.clone();
                    move || state.ui.delete_item_guard.set(false)
                })
                .build()
        })
        .toasts(&state.ui.toasts)            // ⟵ ToastHost render site (landed, §11)
}

fn screen_label(route: &Screen) -> String {
    match route { Screen::Inventory => "Inventory".to_string() }
}

/// Fires the `DeleteItem` event: presents its confirmation guard.
pub fn fire_delete_item(state: &AppState) {
    state.ui.delete_item_guard.set(true);
}

fn inventory_view(state: &AppState) -> View {
    vstack(vec![
        label("Inventory").build(),
        button("Delete Item").build().on_click({
            let state = state.clone();
            move || fire_delete_item(&state)
        }),
    ])
    .gap(12.0)
    .build()
}
```

**`app.rs`** (scaffolded once):

```rust
use lumina_ui::NavPath;

use crate::ui::{Screen, UiState};

#[derive(Clone)]
pub struct AppState {
    pub nav: NavPath<Screen>,
    pub ui: UiState,
    // Your fields go below …
}
impl AppState {
    pub fn new() -> Self {
        Self { nav: NavPath::new(Screen::Inventory), ui: UiState::new() }
    }
}

/// Handles the `DeleteItem` event.
pub fn delete_item(state: &AppState) { /* TODO: handle DeleteItem */ }

/// Handles the `UndoDelete` event.
pub fn undo_delete(state: &AppState) { /* TODO: handle UndoDelete */ }
```

**`main.rs`** (generated glue — the shortcut joins the existing Escape→back):

```rust
fn main() {
    let state = AppState::new();
    lumina_ui::app("Inventory")
        .size(480, 720)
        .global_shortcut(Shortcut::key_only(Key::Escape), "Back", {
            let nav = state.nav.clone();
            move || { if nav.can_pop() { nav.system_back(); } }
        })
        .shortcut(Shortcut::new(Modifier::Primary, Key::Delete), "Delete Item", {
            let state = state.clone();
            move || fire_delete_item(&state)
        })
        .build({ let state = state.clone(); move |_cx| view(&state) })
        .run();
}
```

*Everything in this example compiles against today's lumina-ui*: `confirm_dialog`,
`.modal`, `.shortcut`, `Shortcut`/`Key`/`Modifier` all exist (`navigation_demo`
proves the guard pattern), and the `ToastHost` lines (`UiState.toasts`,
`.toasts(..)`, `.show(..)`) compile against the landed primitive (§11).

---

## 10. Scope boundaries & deferred

- **Per-widget codegen attaches `fire_<h>` to the real event.** Landed
  ([`export-widget-tree-codegen.md`](../completed/export-widget-tree-codegen.md)):
  each wired event now lowers onto the widget's own callback, so this design's
  only change there is substituting `fire_<h>` for `crate::app::<h>` at those
  call sites.
- **Value-bearing events.** Widget-tree codegen lowers `on_change` to
  `move |_| crate::app::<h>(&state)` and lets the handler read the new value from
  `state.ui.<field>` — the control has already written it. Threading the value
  through as `fire_<h>(state, value)` instead stays out of scope; it would be a
  second path to the same number.
- **Guarding navigation** is the `NavigationStack` pop-guard's job (`block_pop` /
  `on_pop_blocked`, as `navigation_demo` uses), *not* a reaction. Reactions key to
  named events only. A per-screen "confirm before leaving" toggle → `block_pop` is
  a separate nav-core follow-up.
- **Conditional / code-driven toasts** (show a toast only if a save *failed*) are
  user-handler code: `state.ui.toasts.show(..)` from inside the handler. The
  builder-configured reaction handles the unconditional common case; the API
  handles the rest (§1.17's "code-driven toasts").
- **`.global_shortcut` opt-in** per shortcut (fire even during text input) — a
  future `KeyboardShortcut` flag; default is `.shortcut`.
- **`cancel_event` on backdrop/Escape dismiss** (§4.5) — fires only on explicit
  Cancel today; all-paths firing needs the `Modal::new(..).on_dismiss(..)` form,
  pending verification that a trigger-less `Modal` attaches cleanly.
- **`Cargo.toml` features.** Guards need lumina-ui's `overlays` feature; toasts need
  `toast` (both in `default`). The generated crate's manifest must enable them —
  flagged for whatever emits the project `Cargo.toml`.

---

## 11. The `ToastHost` primitive (landed in lumina-ui)

`toast()` is only a View constructor (§3.2). Generating a toast *system* in builder
output — a `Signal<Vec<ActiveToast>>`, `current_timer()` wiring for per-toast
auto-dismiss, a hand-positioned corner overlay with enter/exit animation and
stacking — would be a substantial runtime synthesized as a special case in
generated code. Per CLAUDE.md ("Missing Primitives Over Workarounds"): a transient
notification host is general-purpose — *every* lumina app wants it — so **it belongs
in lumina-ui, not the builder.** This section originally proposed the primitive
and deferred its final shape to lumina-ui; it has since **landed**
(`lumina-ui/src/widgets/toast_host.rs`, design of record
`lumina-ui/docs/TOAST_HOST_PLAN.md`). The landed API:

```rust
#[derive(Clone)]
pub struct ToastHost { /* Rc-backed: active toasts, overflow queue, timers */ }

impl ToastHost {
    pub fn new() -> Self;
    /// Enqueue a toast; auto-dismiss after `duration` (Duration::ZERO ⇒ sticky,
    /// always rendered dismissible). Max five visible; overflow queues FIFO.
    /// Returns the id for programmatic early dismissal.
    pub fn show(&self, toast: Toast, duration: Duration) -> ToastId;
    pub fn dismiss(&self, id: ToastId);
    pub fn dismiss_all(&self);
    pub fn position(&self, position: ToastPosition);  // default BottomTrailing
}

/// View modifier: render `host`'s toast stack in a corner overlay layer
/// (PresentExt-style), with enter/exit/FLIP animation. Attached once at the root.
pub trait ToastLayerExt { fn toasts(self, host: &ToastHost) -> View; }
```

**One deviation from the shape this doc originally assumed:** `show` takes the
**unbuilt `Toast` builder**, not `.build()`'s `View` — the host forces
`dismissible` on sticky toasts and chains its own dismissal through the ✕ and
action buttons, which happens at build time. Generated calls simply drop one
`.build()` (§4.6). Everything else holds as assumed: cheap-clone handle storable
in `UiState`, imperative `show` from event closures, `Duration::ZERO` ⇒ sticky,
stacking, action buttons preserved (and now auto-dismissing), single root attach.

The host owns lifecycle (stacking, overflow queueing, timers via the ambient
`lumina::TimerHandle`, presence-driven animation, dismiss). The generated app
supplies only the configured `Toast` and a duration, and attaches
`.toasts(&host)` once — exactly the contract §4.6 generates against.

**Shippability:** nothing is blocked. Guards (§1.18), shortcuts (§1.19), and the
toast slice (§1.17) all compile against today's lumina-ui.

---

## 12. Coordination with §1.14 (Overlay Screens)

§1.14 (custom-content overlay *screens* — a settings sheet, a media viewer) is
**blocked** on description-format types (`ScreenPresentation`, `PresentOverlay`)
that do not exist yet (nav design §10). **Confirmation guards are not overlay
screens and are not blocked on §1.14.** A guard is standard chrome — a
`confirm_dialog`/`alert_dialog` presented via the *existing* `.modal(&vis, ..)`
modifier — with no custom widget tree. §1.18 explicitly carved this boundary:
"custom-content modals are overlay screens; guards handle the standard chrome case."

The two share a *pattern*, which is the coherence win: §1.14's per-overlay
visibility cells are the same declarative `Signal<bool>` + `.modal`/`.sheet`/
`.drawer` shape this design uses for guards. When §1.14 lands, its app-lifetime
overlay visibility signals are a natural fit for the same generated `UiState`
(§4.2), and its per-*screen* overlay state can use `EntryScope` (§3.3). They extend
the mechanism rather than diverge from it.

---

## 13. Decisions

Recommended (pending approval):

1. **The reaction mechanism is the generated per-event wrapper (A)**, not
   handler-invokes-API (B). Per-reacting-event, not a central bus; no `Message`
   enum, no dispatch, no reducer. Events with no reaction lower directly to the
   handler as today (zero overhead).
2. **All three subsystems and shortcuts key to the named event** — the build-time
   seam. Widgets and shortcuts are equivalent trigger sources; toasts and guards
   are reactions composed in the wrapper.
3. **Generated reaction state lives in `UiState`** (in `ui.rs`), embedded in
   user-owned `AppState` as `pub ui: UiState`. Introduced lazily; the one-time seam
   addition is reported on re-export. New reactions thereafter never touch `app.rs`.
4. **Guards are declarative** — `.modal(&state.ui.<e>_guard, || confirm_dialog(..))`
   in `view()`; the wrapper opens the dialog; `on_confirm` runs the handler (+toast)
   then closes. Needs no new primitive. Independent of §1.14.
5. **Toasts generate against the landed `ToastHost` lumina-ui primitive** (§11).
   Originally blocked on it; it has since shipped (with `show` taking the
   `Toast` builder — §4.6, §11). Nothing in this design waits on lumina-ui.
6. **Shortcuts lower to `.shortcut(..)` calls in `main.rs`**, routing through
   `fire_<event>` (or the bare handler), so they inherit the event's reactions.
   Default `.shortcut` (text-input-aware).
7. **`message`/`cancel_message` → `event`/`cancel_event`** in the format
   (terminology reconciliation; no messages exist). `ToastVariant` reused;
   `GuardVariant` net-new; `Widget::Toast`/`Widget::Dialog` were never present.
8. **The named-event set is the union** of widget-tree handlers, shortcut targets,
   toast-action events, and guard cancel events — all need a scaffolded handler.

When you implement (later): golden-file + rustfmt-idempotency + ignored real-compile
tests, like the navigation core. No `unwrap`/`expect`/`panic`/`unsafe` outside
`#[cfg(test)]`. `cargo test` / `fmt --check` / `clippy` green.
