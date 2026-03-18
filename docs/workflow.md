# Lumina Builder Workflow

This document describes the design-to-code workflow in Lumina Builder.

## Overview

Lumina Builder separates **visual design** from **behavioral logic**. You design your UI visually in the builder, wire up events by naming them, export to code, then implement your logic in a separate file the builder never overwrites. This gives you a safe round-trip: re-export as many times as you want without losing your code.

## The Five Steps

### 1. Design

Drag widgets from the palette onto the canvas. Arrange layout with containers (rows, columns, stacks). Set properties in the inspector — text, colors, spacing, constraints. Pick a theme (Frosted, Obsidian, or custom) — the canvas renders widgets under the chosen app theme so they look exactly as they will at runtime, while the builder's own chrome stays on the Studio theme.

Everything you do here is stored in the **description format**, a JSON UI tree that serves as the single source of truth for your design.

### 2. Name & Wire Events

Select a widget and declare what events it emits from a list appropriate to that widget type. For example:

- A button offers `on_click`
- A text input offers `on_change`, `on_submit`
- A select offers `on_select`

Each event gets a **semantic name** you choose — e.g., the "Save" button's click becomes `SaveClicked`, the filename input's submit becomes `FilenameSubmitted`. These names build the **message enum** automatically.

The builder shows a live sidebar of all wired events across your design.

### 3. Export

The builder generates code with a clean separation between generated and user-owned files:

```
src/
├── ui.rs          # GENERATED — regenerated on every export
│   ├── view()     # returns the widget tree
│   └── Message    # enum { SaveClicked, FilenameSubmitted, ... }
│
├── app.rs         # USER-OWNED — scaffolded once, never overwritten
│   └── update()   # match on Message, you fill in the arms
│
└── main.rs        # glue
```

- `ui.rs` is always safe to overwrite — it contains no user logic.
- `app.rs` is scaffolded once with empty match arms. On re-export, the builder appends new variants or warns about changes, but never touches existing match arms.

### 4. Implement Logic

Open `app.rs` and write the body of each match arm:

```rust
fn update(state: &mut AppState, message: Message) {
    match message {
        Message::SaveClicked => {
            state.save_to_disk(&state.filename);
        }
        Message::FilenameSubmitted(name) => {
            state.filename = name;
        }
    }
}
```

You can export and run with zero logic first — everything is a no-op — then add behavior one handler at a time.

### 5. Iterate

Go back to the builder, add widgets, wire new events, re-export. `ui.rs` is regenerated from the description format. The builder detects that `app.rs` exists and either:

- Adds a stub match arm for any new message variant, or
- Prints a summary: *"New event `ThemeToggled` — add a handler in `app.rs`"*

Your existing logic is never touched.

## Design Principles

**Message enum pattern.** Events use an Elm-style message enum with a single `update()` function rather than scattered handler callbacks. This is the standard Rust GUI pattern (used by Iced, Druid, Xilem) and keeps all your logic in one place.

**Clean separation.** Generated code and user code never share a file after the initial scaffold. `ui.rs` is a derived artifact from the description format; `app.rs` is yours.

**Readable output.** The generated `ui.rs` is idiomatic Lumina UI Rust code. You can read it, learn from it, and eventually graduate to writing UI code by hand if you choose.

**Round-trip safety.** The description format (JSON) is the source of truth. `ui.rs` is regenerated from it. `app.rs` is user-owned. There is no conflict.
