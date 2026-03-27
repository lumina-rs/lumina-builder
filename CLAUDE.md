# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

Lumina Builder is a visual UI builder for the Lumina ecosystem — a drag-and-drop design tool where every UI element is itself a Lumina UI widget. It is the flagship consumer of `lumina-ui` and `lumina` (the rendering/layout engine).

## Build & Run

```bash
cargo run          # build and run the app (native)
cargo build        # build only (native)
cargo test         # run tests
cargo clippy       # lint
cargo fmt --check  # check formatting
trunk serve        # build and serve for web (wasm32) at localhost:8080
trunk build        # web production build to dist/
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

## UX Patterns

**Before building any user-facing feature, read `../lumina-ui/docs/UX_PATTERNS.md`.** It covers interaction models (event handling, save semantics, keyboard navigation), widget selection, accessibility requirements, and structural conventions. Every rule exists because the wrong choice was made at least once.

Key points that are easy to get wrong:
- Use `on_click` for buttons and tabs, never `on_pointer_down` (breaks press-drag-cancel and keyboard activation).
- Every modal needs a cancel path with snapshot/revert. "Done" is not a valid save button label.
- Content that can overflow must be in a `scroll_view`, not just `overflow(Hidden)`.
- Don't render non-functional UI (placeholder search bars, "coming soon" controls). Keep TODOs in code comments.
- All custom interactive views need `role()` and `label()` for accessibility.

Visual design rules remain in `docs/DESIGN_SYSTEM.md`.

## Decision Making

### Missing Primitives Over Workarounds

The builder sits on top of lumina and lumina-ui. When an implementation requires working around a limitation in either dependency, stop and name the missing primitive. Do not propose workarounds as implementation options — they are technical debt proposals.

**Right:** "lumina-ui's progress bar doesn't support animated fill. We need to add a value spring primitive in lumina before this can work correctly."

**Wrong:** Devising hacks in the builder to work around missing widget or rendering capabilities.

If the correct solution requires something lumina or lumina-ui doesn't have yet, say so immediately and let the project lead decide whether to add the primitive downstream or rethink the approach. General-purpose primitives belong in the engine, not as special cases in the builder.

## Dependencies

- `serde` / `serde_json` — serialization for the UI description format
- `lumina` / `lumina-ui` — local path dependencies (not from crates.io)
- `cargo-ship` (`cargo_ship`) — library dependency for Build & Distribute (path dep `../cargo-ship`)

## Visual Verification with MCP Server

An MCP server is available in `lumina-devtools` (`<workspace>/lumina-devtools`) that enables AI agents to visually verify the builder UI. **When creating or modifying UI, use the MCP server to confirm it renders and behaves correctly.**

### Setup

Add to your MCP configuration:
```json
{
  "mcpServers": {
    "lumina": {
      "command": "cargo",
      "args": ["run", "--features", "mcp", "--bin", "lumina-mcp"],
      "cwd": "<workspace>/lumina-devtools"
    }
  }
}
```

### Workflow

1. **`launch`** — start the builder or an example
2. **`screenshot`** — capture what's on screen and visually inspect it
3. **`list_elements`** — get the widget tree with IDs, types, labels, and bounds
4. **`click`/`hover`/`type_text`/`press_key`/`scroll`** — interact with the UI by element ID, label, or coordinates
5. **`wait_for_idle`** — wait for animations to settle before taking screenshots
6. **`screenshot`** again — verify the result after interaction

### Screenshot Discipline

**Screenshots consume significant context window space.** Each image is thousands of tokens. Follow these rules to avoid exhausting context:

- **Use `list_elements` first** for structural verification (layout, widget tree, bounds). It's text and nearly free.
- **Limit screenshots to 2–3 per task.** One to verify initial state, one after changes. Not every interaction needs a screenshot.
- **Use default settings** — the tool defaults to window-only capture at 800px/JPEG 75, which is compact. Only request `format: "png"` or `max_width: 0` when you genuinely need pixel-level detail.
- **Never screenshot in a loop.** If iterating on visual tweaks, use `list_elements` between screenshots to check structure, and only screenshot at milestones.
- **Describe what you see immediately** after viewing a screenshot, then move on. Don't take another screenshot to "double-check" unless something was ambiguous.

## Git Worktrees

**Worktrees must be created in `<workspace>/` as siblings to the real project directories.** The lumina projects (`lumina`, `lumina-ui`, `lumina-devtools`, `lumina-bevy`, `lumina-builder`, `lumina-orbital`, etc.) depend on each other via relative `path = "../lumina"` style paths in their `Cargo.toml` files. If a worktree is created in a nested or unrelated directory, these relative paths will break and the project won't compile.
