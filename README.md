# Lumina Builder

**The art of writing callbacks.**

Lumina Builder is a visual application builder for the [Lumina](https://github.com/lumina-rs/lumina) ecosystem. It unifies the designer's experience with the programmer's — the designer builds the real UI, not a mockup, and the developer wires up behavior. Nothing gets lost in translation because there is no translation.

Built entirely with [Lumina UI](https://github.com/lumina-rs/lumina-ui), the builder is also the flagship proof of the toolkit: every panel, canvas, and inspector widget is a Lumina UI component.

## The Idea

Traditional tools create a handoff gap. Designers produce mockups in one tool; developers reimplement the vision in another. The mockup drifts from reality. Details are lost. Time is wasted.

Lumina Builder eliminates the gap. The designer's canvas produces the actual `View` tree that ships. The developer's only job is to fill in the logic — one handler function per named interaction. The visual artifact IS the production UI.

App building becomes the art of writing callbacks.

## What It Does

### Today (Foundation)

- Design UIs visually with drag-and-drop widget placement
- Edit properties (colors, spacing, text, enums) in a live inspector
- Preview in real time — the canvas IS Lumina rendering, there's no separate "preview mode"
- Switch between Frosted, Obsidian, and custom themes instantly
- Export clean, idiomatic Lumina UI Rust code from any design
- Save and load projects as portable JSON files

### Tomorrow (Vision)

- **Live collaboration** — designer and developer on the same tree simultaneously
- **Design tokens as reactive signals** — tweak a corner radius, every widget updates live
- **AI-assisted wiring** — select a button, describe what it should do, get the callback
- **Visual state machine editor** — draw interaction flows, fill in transition logic
- **Component marketplace** — `lumina add datepicker` for themed, accessible, ready-to-use widgets
- **Target-agnostic export** — same design outputs to native Lumina, SwiftUI, Compose, or HTML
- **Built-in accessibility auditing** — live overlay showing focus order, screen reader output, missing labels
- **Live Connect** — inspect and edit running Lumina apps like browser DevTools

## Workflow

Lumina Builder separates **visual design** from **behavioral logic**:

1. **Design** — drag widgets onto the canvas, arrange layout, set properties, pick a theme
2. **Name & Wire** — select widgets and name the events they emit (e.g., `SaveClicked`, `FilenameSubmitted`), or point them at another screen to wire navigation directly
3. **Export** — generate `ui.rs` and `main.rs` (regenerated every export) and `app.rs` (scaffolded once, never overwritten)
4. **Implement** — fill in the handler `app.rs` scaffolds for each named event: mutate a `Signal` on `AppState` and the view rebuilds reactively
5. **Iterate** — modify the design, re-export; your logic is never touched

See [docs/reference/workflow.md](docs/reference/workflow.md) for the full workflow documentation.

## Architecture

```
lumina-builder (this crate — application binary)
├── lumina-ui   (widget toolkit — buttons, inputs, panels, tabs, trees, ...)
└── lumina      (rendering, layout, events, accessibility)
```

The builder is a **consumer** of lumina-ui, not part of it. General-purpose widgets live in lumina-ui; editor-specific infrastructure (description format, canvas, code export) lives here.

### Modules (planned)

| Module | Purpose |
|--------|---------|
| `description` | Serializable UI tree format (JSON), round-trips to live Views |
| `canvas` | Pannable/zoomable workspace for placing and arranging widgets |
| `inspector` | Typed property editors bound to the description format |
| `palette` | Widget catalog sidebar with drag-to-canvas |
| `assets` | Image and icon asset management for projects |
| `export` | Template-based Rust code generation |
| `collaboration` | Real-time multi-user editing via CRDT |
| `marketplace` | Component registry browsing and installation |
| `ai` | Context-aware callback generation and design assistance |
| `workspace` | Top-level split-pane layout tying everything together |

## Design Language

The builder has its own visual identity called **Studio** — warm stone neutrals with an amber accent that echoes the "Lumina" name (light). Studio is independently designed for light and dark modes, not a vendor imitation, and optimized for the density and long-session comfort a design tool demands.

See [docs/reference/DESIGN_SYSTEM.md](docs/reference/DESIGN_SYSTEM.md) for the full design system specification.

## Status

Early development. See [docs/implementation_plans/IMPLEMENTATION_PLAN.md](docs/implementation_plans/IMPLEMENTATION_PLAN.md) for the full roadmap.

Core widget prerequisites in lumina-ui are in progress:

- **Phase 3.10**: Menu system (menu bar, nested dropdowns, context menus)
- **Phase 3.11**: Icons & images (View::image(), SVG, Icon widget, IconSet)
- **Phase 3.12**: Core widgets (toggle, radio, progress, text area, number input)
- **Phase 3.13**: Compound widgets (split view, table, dialog)
- **Lumina**: Drag-and-drop primitive (events, hit-test, visual feedback)

## Building

```bash
cargo run
```

Requires sibling checkouts of `lumina` and `lumina-ui` at `../lumina` and `../lumina-ui`.

## Contributing

Bug reports and feature requests are welcome without a patch — open an [issue](https://github.com/lumina-rs/lumina-builder/issues). See [CONTRIBUTING.md](CONTRIBUTING.md) for what makes a report actionable, where code belongs between the builder and lumina-ui, the UX conventions, and the checks CI runs.

## AI built, human stewarded

Lumina Builder is written with AI, and stewarded by a person. Direction, architecture,
review, and the decision to merge anything are human, and someone who can say
why the code is there answers for it when it turns out to be wrong.

That is said here rather than left to be inferred from the commit history.
Judge it the way you would judge any dependency you are thinking of taking on:
read the source, run the tests, point it at the thing you actually need to
build. Where it falls short, [open an issue](https://github.com/lumina-rs/lumina-builder/issues)
and it gets fixed.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or
  <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
