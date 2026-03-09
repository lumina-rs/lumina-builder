# Lumina Builder

A visual UI builder for [Lumina](https://github.com/example/lumina), built entirely with [Lumina UI](https://github.com/example/lumina-ui).

Lumina Builder is the flagship application for the Lumina ecosystem. It proves the toolkit by being the most complex thing built with it — a fully interactive design tool where every panel, button, and canvas is a Lumina UI widget.

## What it does

- Design UIs visually with drag-and-drop widget placement
- Edit properties (colors, spacing, text, enums) in a live inspector
- Preview designs in real time — there's no separate "preview mode" because the canvas IS Lumina rendering
- Switch between Frosted, Obsidian, and custom themes instantly
- Export clean, idiomatic Lumina UI Rust code from any design
- Save and load projects as portable JSON files

## Workflow

Lumina Builder separates **visual design** from **behavioral logic** with a five-step workflow:

1. **Design** — drag widgets onto the canvas, arrange layout, set properties, pick a theme
2. **Name & Wire** — select widgets and name the events they emit (e.g., `SaveClicked`, `FilenameSubmitted`), building a message enum automatically
3. **Export** — generate two files: `ui.rs` (regenerated every export, contains the view tree and message enum) and `app.rs` (scaffolded once, never overwritten, contains your logic)
4. **Implement** — write handler logic in `app.rs` as match arms on the message enum
5. **Iterate** — modify the design, re-export safely; your logic in `app.rs` is never touched

Generated code uses the Elm-style message enum pattern (`Message` enum + `update()` function), keeping all logic in one place. The generated `ui.rs` is readable, idiomatic Lumina UI code.

See [docs/workflow.md](docs/workflow.md) for the full workflow documentation.

## Architecture

```
lumina-builder (this crate — application binary)
├── lumina-ui   (widget toolkit — buttons, inputs, panels, tabs, trees, …)
└── lumina      (rendering, layout, events, accessibility)
```

The builder is a **consumer** of lumina-ui, not part of it. General-purpose widgets live in lumina-ui; editor-specific infrastructure (description format, canvas, code export) lives here.

### Key modules (planned)

| Module | Purpose |
|--------|---------|
| `description` | Serializable UI tree format (JSON), round-trips to live Views |
| `canvas` | Pannable/zoomable workspace for placing and arranging widgets |
| `inspector` | Typed property editors bound to the description format |
| `palette` | Widget catalog sidebar with drag-to-canvas |
| `export` | Template-based Rust code generation |
| `workspace` | Top-level split-pane layout tying everything together |

## Status

Early development. The prerequisite widget set in lumina-ui is complete (tabs, tree view, select, color picker, overlays). Next steps are drag-and-drop support in Lumina and context menus in lumina-ui, then builder infrastructure begins here.

## Building

```bash
cargo run
```

Requires sibling checkouts of `lumina` and `lumina-ui` at `../lumina` and `../lumina-ui`.

## License

MIT OR Apache-2.0
