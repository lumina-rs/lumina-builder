# Lumina Builder Workflow

This document summarizes the design-to-code workflow in Lumina Builder. For the full multi-chapter user manual covering all five workspaces (`Screens`, `Flow`, `Theme`, `Materials`, `Distribute`), Repeaters, Node States, Custom Widget manifests, and `cargo-ship` signing, see the [Builder Manual](https://github.com/lumina-rs/lumina-website/tree/main/docs-src/builder).

## Overview

Lumina Builder separates **visual design** from **behavioral logic**. You design your UI visually in the builder, wire navigation, overlays, and named events, export a standalone Cargo crate, and implement your logic in files the builder never overwrites. Re-exporting regenerates the UI layer safely without touching your code.

The generated code is **signal-native** — it looks like a hand-written `lumina-ui` app. Control values and node states live in `Signal<T>` fields on a generated `UiState` struct held by `AppState`; handlers mutate signals (or `state.nav`) and the view rebuilds reactively. There is no message enum and no central `update()` reducer.

## The Five Steps

### 1. Design

Arrange flexbox containers (`VStack`, `HStack`, `ZStack`, `ScrollView`, `SplitView`, `Panel`) and widgets in **Screens**, map multi-screen transitions and overlays in **Flow**, tune themes in **Theme**, and author optical surfaces in **Materials**. Everything is stored in a single portable JSON project file (`.lumina`).

### 2. Name & Wire Events

Select a widget and configure its events in the Inspector:

- **Navigation & Overlays** (`NavigateTo`, `NavigateBack`, `PresentOverlay`, `DismissOverlay`) — lower directly to `state.nav` and overlay stack calls with no Rust boilerplate.
- **Named Actions** (`Handler { name }`) — lower to plain Rust functions in `src/app.rs` (for example, `SaveClicked` → `crate::app::save_clicked(&state)`), optionally paired with project-level **Toast Reactions**, **Confirmation Guards**, or repeater `item_args`.

Press `Cmd+P` (`Ctrl+P`) anytime to test navigation, overlays, validation rules, toasts, and guards in **Live Preview**.

### 3. Export

Press `Cmd+Shift+E` (`Ctrl+Shift+E`) or open **File → Export** to generate or update a standalone Cargo crate:

```text
my-app/
├── my-app.lumina                # DESIGN SOURCE — saved here on first export of an unsaved project
├── Cargo.toml                   # USER-OWNED — scaffolded once
├── index.html                   # USER-OWNED — Trunk web shell, scaffolded once
├── .gitignore                   # USER-OWNED — scaffolded once (/target, /dist, *.lumina.history/)
├── .lumina-export-manifest.json # GENERATED — structural baseline for re-export diffs
├── THIRD_PARTY_NOTICES.md       # GENERATED — Inter SIL OFL 1.1 + bundled icon license notices
├── assets/                      # Copied project image/SVG assets
└── src/
    ├── ui.rs                    # GENERATED — overwritten on every export
    │   ├── enum Screen          # route enum (one variant per screen)
    │   ├── struct UiState       # Signal fields for inputs & Node State enums
    │   └── fn view(&AppState)   # navigation stack, overlays, and screen trees
    ├── main.rs                  # GENERATED — window setup, theme, shortcuts, on_setup, run loop
    ├── theme.toml / theme.json  # GENERATED — written when using a custom theme
    ├── app.rs                   # USER-OWNED — scaffolded once, never overwritten
    └── slots.rs                 # USER-OWNED — scaffolded once when custom slots exist
```

When exporting an unsaved project (including the built-in Taskflow sample), Builder defaults to saving `<crate-slug>.lumina` in the crate folder with `export.directory = "."` so one repository holds both your visual design and Rust code. Already-saved `.lumina` files stay where you put them (`export.directory` stores `"."` when co-located, a relative path underneath the `.lumina` folder, or an absolute path otherwise).

### 4. Implement Logic

Open `src/app.rs` and fill in `on_setup` (called once when the window and GPU device are ready, for registering foreign textures, `on_pre_render` hooks, custom fonts, or GPU resources) and each scaffolded handler. Handlers take `&AppState` (plus value or repeater `item_args` arguments) and read/write signals on `state.ui`, scaffolded repeater collections (`pub tasks: Signal<Vec<TaskItem>>`), or your own fields:

```rust
pub fn create_task(state: &AppState) {
    let title = state.ui.new_task_title.get();
    if title.trim().is_empty() {
        return;
    }
    state.tasks.update(|tasks| {
        tasks.push(TaskItem {
            id: format!("t{}", tasks.len() + 1),
            title,
            done: false,
            assignee: "You".into(),
            status: "Queued".into(),
            tag: "Design".into(),
        });
    });
    state.nav.dismiss_overlay();
}
```

### 5. Reopen, Iterate & Distribute

Codegen is one-way (`.lumina` → Rust); Builder reopens `.lumina` design files rather than parsing Rust sources back in. To revisit your design, open `<my-app>.lumina` via **File → Open…**, point **File → Open Folder…** at the exported crate directory, or pass the file or crate folder path on the CLI (`cargo run -- ./my-app`).

When you re-export, `src/ui.rs` and `src/main.rs` regenerate cleanly while `src/app.rs`, `src/slots.rs`, and `Cargo.toml` remain untouched. Builder diffs against `.lumina-export-manifest.json` and reports any added/removed handlers, changed start screen, updated Node State enums, added/removed slots, or orphaned reactions.

When ready to ship native installers (`.app`/`.dmg`, `.deb`/`.rpm`/AppImage/pacman, Portable `.exe`/NSIS) or Web/PWA bundles, switch to the **Distribute** workspace (`cargo-ship`). WiX `.msi` packages remain available via the `cargo-ship` CLI (`Ship.toml`).

## Design Principles

- **Signal-native, not message-routed:** Generated code matches idiomatic hand-written `lumina-ui` apps, with value-bearing and repeater arguments passed directly to handlers.
- **Granular rebuilds by default:** Route screens are isolated by `NavigationStack`'s per-entry `component(...)`, overlay screens by `StandardResolver`'s per-presentation `Effect`, reactive App Shell chrome regions by `component("shell.<name>", ...)`, and repeater items by `component("<screen>.<item>.<key>", ...)` (falling back to loop index when `key` is unset) — so mutating one row's signal or a shell status indicator patches only that subtree instead of rebuilding the screen.
- **Navigation is structural:** Screen routing and overlays need no user handler code unless driven conditionally from logic.
- **Clean file boundary:** Generated code (`ui.rs`, `main.rs`) and user code (`app.rs`, `slots.rs`, `Cargo.toml`) never share a file after the initial scaffold.
- **Zero lock-in:** Output is `rustfmt`-clean Rust with no proprietary runtime; you can stop re-exporting and maintain the crate by hand at any point.
