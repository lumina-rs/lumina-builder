# Lumina Builder Workflow

This document describes the design-to-code workflow in Lumina Builder.

## Overview

Lumina Builder separates **visual design** from **behavioral logic**. You design your UI visually in the builder, wire up events by naming them, export to code, then implement your logic in a file the builder never overwrites. This gives you a safe round-trip: re-export as many times as you want without losing your code.

The generated code is **signal-native** — it looks like a hand-written lumina-ui app. State lives in `Signal`s on an `AppState` struct; events mutate those signals (or the navigation stack) and the view rebuilds reactively. There is no message enum and no central `update()` reducer — that is an MVU pattern from other toolkits (Iced/Elm), and lumina-ui is a fine-grained reactive toolkit (the Leptos/SwiftUI family), so the builder generates against *its* model.

## The Five Steps

### 1. Design

Drag widgets from the palette onto the canvas. Arrange layout with containers (rows, columns, stacks). Set properties in the inspector — text, colors, spacing, constraints. Pick a theme (Frosted, Obsidian, or custom) — the canvas renders widgets under the chosen app theme so they look exactly as they will at runtime, while the builder's own chrome stays on the Studio theme.

Everything you do here is stored in the **description format**, a JSON UI tree that serves as the single source of truth for your design.

### 2. Name & Wire Events

Select a widget and declare what events it emits from a list appropriate to that widget type. For example:

- A button offers `on_click`
- A text input offers `on_change`, `on_submit`
- A select offers `on_select`

Each event is wired to one of two things:

- **A navigation** — go to another screen. This needs *no code*: it lowers directly to a `state.nav` call (push / replace / reset, per the chosen mode).
- **A named action** — e.g., the "Save" button's click becomes `Saved`, the filename input's submit becomes `FilenameSubmitted`. Each name becomes a **handler function** you implement in `app.rs`.

The builder shows a live sidebar of all wired events across your design.

### 3. Export

The builder generates code with a clean separation between generated and user-owned files:

```
src/
├── ui.rs          # GENERATED — regenerated on every export
│   ├── enum Screen   # the route type (one variant per screen)
│   └── view()        # the navigation stack + per-screen widget trees
│
├── app.rs         # USER-OWNED — scaffolded once, never overwritten
│   ├── struct AppState   # your nav + Signal fields
│   └── fn saved(state)   # one handler per named event, you fill in
│
└── main.rs        # GENERATED glue — window, Escape→back, run loop
```

- `ui.rs` is always safe to overwrite — it contains no user logic. Its event closures call your handlers (`crate::app::saved(&state)`) and make navigation calls directly.
- `app.rs` is scaffolded once with stub handler functions. On re-export the builder adds nothing and overwrites nothing — it *reports* what changed (new or removed events, a moved start screen) so you can reconcile it.

### 4. Implement Logic

Open `app.rs` and fill in each handler. A handler takes `&AppState` and mutates its signals (or `state.nav`); the view rebuilds reactively:

```rust
pub fn saved(state: &AppState) {
    state.saved.set(true);
    state.nav.push(Screen::Confirmation);
}

pub fn filename_submitted(state: &AppState, value: String) {
    state.filename.set(value);
}
```

You can export and run with zero logic first — every handler is an empty no-op — then add behavior one handler at a time.

### 5. Iterate

Go back to the builder, add widgets, wire new events, re-export. `ui.rs` is regenerated from the description format. The builder detects that `app.rs` exists and, rather than touch it, prints a summary:

- *"New event `ThemeToggled` — add `pub fn theme_toggled(state: &AppState)` to app.rs"* (the regenerated `ui.rs` now calls it), or
- *"Event `Saved` removed — its handler `fn saved` in app.rs is now unused."*

Your existing logic is never touched.

## Design Principles

**Signal-native, not message-routed.** Events handle the way every lumina-ui app handles them: a closure mutates a `Signal` (or the `NavPath`), and the reactive system rebuilds what changed. There is no `Message` enum and no `update()` reducer to route through. This keeps the generated code idiomatic — it reads like a hand-written lumina-ui app — and lets value-bearing events (a text field's new contents, a slider's value) flow straight into their handler as an argument, which a payloadless message variant could not express.

**Navigation is structural, not behavioral.** Moving between screens is wired visually and lowers to a direct `state.nav` call — it needs no handler and no user code. Logic-driven navigation is still available: any handler can call `state.nav.push(..)`.

**Clean separation.** Generated code and user code never share a file after the initial scaffold. `ui.rs` is a derived artifact from the description format; `app.rs` (your `AppState` and handlers) is yours.

**Readable output.** The generated `ui.rs` is idiomatic Lumina UI Rust code. You can read it, learn from it, and eventually graduate to writing UI code by hand if you choose.

**Round-trip safety.** The description format (JSON) is the source of truth. `ui.rs` is regenerated from it. `app.rs` is user-owned. There is no conflict.
