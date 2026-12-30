# Lumina Builder

**The art of writing callbacks.**

Lumina Builder is a visual application builder for the [Lumina](https://github.com/lumina-rs/lumina) ecosystem. It unifies the designer's experience with the programmer's — the designer builds the real UI, not a mockup, and the developer wires up behavior. Nothing gets lost in translation because there is no translation.

Built entirely with [Lumina UI](https://github.com/lumina-rs/lumina-ui), the builder is also the flagship showcase of the toolkit: every panel, canvas, tree view, and inspector widget is a `lumina-ui` component.

## The Idea

Traditional tools create a handoff gap. Designers produce mockups in one tool; developers reimplement the vision in another. The mockup drifts from reality. Details are lost. Time is wasted.

Lumina Builder eliminates the gap. The designer's canvas produces the actual `View` tree that ships. The developer's job is to fill in the logic — one handler function per named interaction. The visual artifact is the production UI.

## Five Workspaces

Every `.lumina` project file feeds five specialized workspaces:

- **Screens** — Compose flexbox widget trees (`VStack`, `HStack`, `ZStack`, `ScrollView`, `SplitView`, `Panel`, and 45+ built-in widgets including `Alert`, `EmptyState`, `ErrorState`, `Skeleton`, `SegmentedControl` with icons, `Combobox`, `DatePicker`, and `Calendar` with 15 ICU4X non-Gregorian calendar systems), drag-to-reorder and reparent layers in the **Layers** tree, start from 4 curated **Starter Templates**, jump anywhere with the `Cmd+K` **Command Palette**, configure artboards, transparent windows (`AppBuilder::transparent`), RTL direction, Project **Default Locale** / **Fluent (`.ftl`)** localization (with live **Preview Locale** and **Pseudolocalize (+35%)** simulation), and `Compact`/`Regular`/`Expanded` responsive overrides, apply GPU raster **Texture Masks** (`NodeStyle::texture_mask`) to any widget or container subtree, manage Icons and Assets (including animated GIF/APNG/WebP playback controls and broken-asset Re-link), author Repeaters, Node States, Form Validation rules, Tooltips, and Custom Widgets (`widgets/*.json` manifests or `src/slots.rs` slots).
- **Flow** — Inspect and edit multi-screen navigation as a pannable graph (`Push`/`Replace`/`Reset`, per-edge transitions, broken-link warnings) and configure Overlay Screens (`Modal`, `Sheet` with detents, `Drawer`, `Fullscreen`).
- **Theme** — Customize any of 19 built-in themes progressively (`DNA → Tokens → Widgets`) with Single vs. Follow OS appearance, Built-in/Custom/Off High Contrast modes, live Specimen and Split Diff previews, WCAG AA/AAA Contrast Health + Auto-Fix, and `.theme.toml`/`.json` export.
- **Materials** — Author reusable optical surfaces (backdrop blur, vibrancy, refractive displacement, specular lighting, bevels, shadows) across 17 presets on a live GPU stage, bind them by name, or copy standalone Rust code.
- **Distribute** — Run host preflight checks, compile release builds, and bundle native installers (`.app`/`.dmg`, `.deb`/`.rpm`/AppImage/pacman, Portable `.exe`/NSIS) or Web/PWA packages via integrated [cargo-ship](https://github.com/lumina-rs/cargo-ship) (WiX `.msi` remains available via the `cargo-ship` CLI).

Press `Cmd+P` (`Ctrl+P`) from any workspace for an artboard-framed **Live Preview** with working navigation transitions, overlays, validation, toast reactions, confirmation guards, and state cycling (`Alt+S`). On desktop, click **Connect** in the toolbar to attach **Live Connect** to any running desktop or browser (`wasm32`) `lumina-ui` app (`--features devtools`) over WebSocket — either dialing a desktop app (**Connect to App**) or binding a local listener for browser apps (**Listen for Browser**) — for a 3-pane runtime widget tree, scaled layout wireframe map, live style/text editing with **Copy Rust**, and bidirectional `F12` element picking.

## Documentation

- **Builder Manual (15 chapters):** Complete user guide at [lumina-rs.org/docs/builder/](https://lumina-rs.org/docs/builder/) covering all five workspaces, Live Connect, Repeaters & Node States, Custom Widget manifests, Accessibility auditing, round-trip codegen, `SHIP_*` signing variables, and shortcuts — source lives in [lumina-website/docs-src/builder](https://github.com/lumina-rs/lumina-website/tree/main/docs-src/builder) and is linked directly from Builder's **View Guide** (`F1`) and **Help** menu.
- **Workflow overview:** [docs/reference/workflow.md](https://github.com/lumina-rs/lumina-builder/blob/main/docs/reference/workflow.md) — concise summary of the `ui.rs` / `app.rs` codegen contract.
- **Studio Design System:** [docs/reference/DESIGN_SYSTEM.md](https://github.com/lumina-rs/lumina-builder/blob/main/docs/reference/DESIGN_SYSTEM.md) — Builder's own warm stone & amber chrome specification.

## Workflow

Lumina Builder separates **visual design** from **behavioral logic**:

1. **Design** — arrange widgets on the canvas, configure themes, optical materials, responsive overrides, and states
2. **Name & Wire** — wire navigation and overlays directly, or name events (`SaveClicked`, `FilenameSubmitted`) with optional toast reactions and confirmation guards
3. **Export** — generate `src/ui.rs` and `src/main.rs` (regenerated every export) alongside user-owned `src/app.rs`, `src/slots.rs`, and `Cargo.toml` (scaffolded once, never overwritten), co-locating `<crate-slug>.lumina` in the crate folder for unsaved projects
4. **Implement** — fill in the scaffolded handlers in `src/app.rs`: read or mutate `Signal`s on `AppState` (including signal-native repeater collections `Signal<Vec<Item>>`) and `UiState`, and the view rebuilds reactively
5. **Iterate & Ship** — reopen the `.lumina` file or crate folder (**File → Open Folder…** or CLI path), re-export safely with `.lumina-export-manifest.json` drift reporting, and package native installers in **Distribute**

## Architecture

```
lumina-builder (this crate — application binary)
├── lumina-ui       (widget toolkit — buttons, inputs, panels, tabs, trees, ...)
├── lumina-engine   (rendering, layout, events, accessibility; library name `lumina`)
├── lumina-devtools (WebSocket inspection protocol for Live Connect — desktop only)
└── cargo-ship-cli  (build, bundle, sign, and package pipeline; library `cargo_ship` — desktop only)
```

The builder is a **consumer** of `lumina-ui`, not part of it. General-purpose widgets and primitives belong in `lumina-ui` and `lumina`; editor-specific infrastructure lives here.

### Modules

| Module | Purpose |
|--------|---------|
| `description` | Serializable `.lumina` UI tree format (JSON), screens, artboards, responsive overrides, repeaters, reactions, validation |
| `canvas` | Pannable/zoomable flexbox artboard workspace, selection chrome, drag/drop, live theme preview |
| `inspector` | Context-sensitive property, layout, style override, material, validation, state, and event editors |
| `palette` | Searchable widget catalog sidebar with drag-to-canvas |
| `icon_browser` + `asset_sidebar` + `assets` | Bundled Lucide/Material SVG icons, user SVG folders, image cache, and broken-asset Re-link |
| `tree_panel` | Screens list and Layers hierarchy tree with drag-to-reorder, reparenting, and Palette-to-Layer drops |
| `templates` | Four curated starter project templates (Desktop Sidebar App, Settings, Sign In & Onboarding, Data Dashboard) |
| `flow_view` | Visual navigation graph (`WorkspaceMode::Flow`) and Flow Inspector |
| `theme_view` + `theme_editor` | Progressive Theme Studio (`WorkspaceMode::Theme`), Contrast Health, Split Diff, High Contrast, `.theme.toml`/`.json` |
| `tokens` + `token_inspector` | Design token palette, custom tokens, and token bindings |
| `materials` + `materials_view` | Optical material presets, live GPU stage (`WorkspaceMode::Materials`), and Copy Rust |
| `ship` | Integrated `cargo-ship` packaging workspace (`WorkspaceMode::Distribute`) |
| `live_connect` | 3-pane runtime inspector, layout wireframe map, live style/text editing, desktop WebSocket client, and browser (WASM) listener (desktop only) |
| `a11y_audit` + `a11y_report_dialog` + `focus_overlay` | WCAG contrast/a11y auditing, focus-order overlay, and CLI `audit` subcommand |
| `design_lint` + `lint_panel` | Live Design Lint engine (30 rules), canvas badges, collapsible panel, and Export lint gate |
| `preview` | Artboard-framed interactive Live Preview (`Cmd+P`) |
| `export` + `export_dialog` | Signal-native Rust codegen (`ui.rs`, `main.rs`, `app.rs`, `slots.rs`, `.lumina-export-manifest.json`) |
| `custom_widgets` | Hot-reloading `<project>/widgets/*.json` manifest registry and Slot support |
| `view_guide` + `docs_links` | On-demand per-view guide popover (`F1`) and browser links into the Builder Manual |
| `autosave` + `recovery_dialog` + `version_history` | Crash recovery (desktop OS locks & web `localStorage`) and sidecar `.lumina.history/` snapshots |
| `workspace`, `welcome`, `preferences`, `keybindings`, `keyboard_directory`, `validation`, `undo` | Application shell, `Cmd+K` Command Palette, startup dialog, settings, 60 remappable shortcuts, invariant validation, undo/redo |

## Installing & Building

```bash
cargo install lumina-builder
```

From a standalone source checkout:

```bash
cargo run          # build and run natively (macOS, Linux, Windows)
trunk serve        # build and serve WebGPU build at localhost:8080
```

Dependencies (`lumina-engine`, `lumina-ui`, `lumina-devtools`, and `cargo-ship-cli`) resolve from crates.io. For local cross-repo development against sibling checkouts, add a `[patch.crates-io]` section in a parent `.cargo/config.toml` (see `lumina/RELEASING.md`).

## Contributing

Bug reports and feature requests are welcome without a patch — open an [issue](https://github.com/lumina-rs/lumina-builder/issues). See [CONTRIBUTING.md](CONTRIBUTING.md) for what makes a report actionable, where code belongs between the builder and `lumina-ui`, the UX conventions, and the checks CI runs.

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

### Third-party notices

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for attribution notices covering the bundled Google Material Icons (`src/icons/material/`), Feather/Lucide-derived chrome icons (`src/icons/`), and transitive bundled assets. Every exported crate automatically includes a root `THIRD_PARTY_NOTICES.md` covering the embedded Inter font family (SIL Open Font License 1.1) plus Feather/Lucide and/or Google Material Icons attribution whenever bundled `lucide:*` or `material:*` icons are exported.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
