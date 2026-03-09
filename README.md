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
| `assets` | Image and icon asset management for projects |
| `export` | Template-based Rust code generation |
| `workspace` | Top-level split-pane layout tying everything together |

### Asset management (planned)

The builder needs to let users work with images and icons as first-class design elements, built on lumina-ui's `Icon`, `Image`, and `IconSet` infrastructure.

**Image placement:**
- Drag images from the system file browser onto the canvas (PNG, JPEG, SVG)
- Image properties in the inspector: fit mode (contain, cover, fill, scale-down), tint, corner radius, alt text
- Images stored as project-relative paths in the description format; embedded as `include_bytes!` in exported code
- Thumbnail preview in the inspector and on the canvas

**Icon browsing:**
- Icon picker panel — search and browse from registered `IconSet`s
- Drag icons onto the canvas or assign to widget icon slots (menu items, buttons, tree nodes)
- Icon properties in the inspector: size, color/tint
- Support for bundled sets (e.g., Material Icons, Lucide) and user-provided SVG directories

**Project asset management:**
- Asset sidebar listing all images and icons used in the current project
- Detect broken references (missing files) and offer re-link
- Asset deduplication — same file referenced from multiple widgets shares one `include_bytes!` in export
- Export produces an `assets/` directory alongside generated code with referenced files

## Status

Early development. Core widget prerequisites in lumina-ui are complete (tabs, tree view, select, color picker, overlays). Remaining prerequisites before builder infrastructure begins:

- **lumina-ui Phase 3.10**: Menu system (menu bar, nested dropdowns, context menus)
- **lumina-ui Phase 3.11**: Icons & images (View::image(), SVG, Icon widget, IconSet)
- **lumina-ui Phase 3.12**: Core widgets (toggle, radio, progress, text area, number input)
- **lumina-ui Phase 3.13**: Compound widgets (split view, table, dialog)
- **lumina**: Drag-and-drop primitive (events, hit-test, visual feedback)

See `../lumina-ui/docs/IMPLEMENTATION_PLAN.md` for details on each phase.

## Building

```bash
cargo run
```

Requires sibling checkouts of `lumina` and `lumina-ui` at `../lumina` and `../lumina-ui`.

## License

MIT OR Apache-2.0
