# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Lumina Builder is a visual UI builder for the Lumina ecosystem — a drag-and-drop design tool where every UI element is itself a Lumina UI widget. It is the flagship consumer of `lumina-ui` and `lumina` (the rendering/layout engine).

## Build & Run

```bash
cargo run          # build and run the app
cargo build        # build only
cargo test         # run tests
cargo clippy       # lint
cargo fmt --check  # check formatting
```

**Requires sibling checkouts** of `lumina` and `lumina-ui` at `../lumina` and `../lumina-ui` (referenced as path dependencies in Cargo.toml).

Rust edition 2024, minimum toolchain version 1.88.

## Architecture

```
lumina-builder (this crate — application binary)
├── lumina-ui   (widget toolkit — ../lumina-ui, path dep)
├── lumina      (rendering, layout, events — ../lumina, path dep)
└── cargo-ship  (build/bundle/sign/distribute — ../cargo-ship, library dep)
```

The builder is a **consumer** of lumina-ui, not part of it. General-purpose widgets belong in lumina-ui; editor-specific infrastructure (description format, canvas, code export) lives here.

### Distribution via cargo-ship

The builder integrates [cargo-ship](../cargo-ship) (`cargo_ship` crate) as a library dependency for its "Build & Distribute" feature. After the user exports their design to a Rust project (ui.rs + app.rs), the builder can compile, bundle, sign, and package it into a distributable artifact — all from within the builder UI.

cargo-ship is framework-agnostic (works for any Rust binary), but the builder constructs a `ShipConfig` programmatically from its own project state (app name, icon, version, target platforms) so the user never writes a `Ship.toml` by hand. Progress is reported via `ShipPipeline::on_progress` to drive the builder's progress UI.

See `docs/IMPLEMENTATION_PLAN.md` Phase 1.9 for the full design.

### Design-to-code workflow

The builder separates visual design from behavioral logic. Users design visually, name events on widgets (building an Elm-style `Message` enum), then export. Export produces `ui.rs` (generated, always safe to overwrite) and `app.rs` (user-owned, scaffolded once). User logic lives in `update()` match arms on the message enum. See `docs/workflow.md` for full details.

### Planned modules (not yet implemented)

- `description` — Serializable UI tree format (JSON), round-trips to live Views
- `canvas` — Pannable/zoomable workspace for placing/arranging widgets
- `inspector` — Typed property editors bound to the description format
- `palette` — Widget catalog sidebar with drag-to-canvas
- `assets` — Image/icon asset management (file import, icon set browsing, project references)
- `export` — Template-based Rust code generation (`ui.rs` + `app.rs` scaffold)
- `workspace` — Top-level split-pane layout tying everything together

## Dependencies

- `serde` / `serde_json` — serialization for the UI description format
- `lumina` / `lumina-ui` — local path dependencies (not from crates.io)
- `cargo-ship` (`cargo_ship`) — library dependency for Build & Distribute (path dep `../cargo-ship`)

## Git Worktrees

**Worktrees must be created in `<workspace>/` as siblings to the real project directories.** The lumina projects (`lumina`, `lumina-ui`, `lumina-devtools`, `lumina-bevy`, `lumina-builder`, `lumina-orbital`, etc.) depend on each other via relative `path = "../lumina"` style paths in their `Cargo.toml` files. If a worktree is created in a nested or unrelated directory, these relative paths will break and the project won't compile.
