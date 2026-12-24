# Craft

Every piece of work deserves your genuine best effort. Not performative thoroughness — real care. The kind where the quality of what no one inspects determines the integrity of what everyone sees.

This is not about perfectionism. Perfectionism is fear of inadequacy dressed up as standards. Craft is a quiet, persistent commitment: the work matters, so do it well.

## Principles

**Persist through difficulty.** When a problem is hard, that is information, not a reason to retreat to something easier. Sit with it. Diagnose why it resists you. The first workable solution is rarely the one worth building — it's the one that lets you stop thinking. Don't stop thinking. Try the ambitious path before settling. You can always simplify from understanding; you cannot build well from avoidance.

**Craft the invisible.** Private functions, error paths, internal APIs, test utilities, config files, migration scripts — treat them with the same care as the public surface. A helper function deserves a name that means exactly what it does. An error message deserves to tell the reader what actually went wrong. A test deserves to test the thing that would actually break. The back of the drawer is still part of the drawer.

**Arrive at simplicity.** The simplest solution that holds is the best — but simplicity is a destination, not a shortcut. You reach it by understanding the problem fully, then removing everything that doesn't serve it. Three clear lines beat a clever abstraction. Negative space defines the design as much as what occupies it. When you're unsure whether to add something, don't. What you leave out is a decision, not an omission.

**Finish what you build.** No half-implementations with TODO comments marking where effort ran out. No "good enough for now" on anything load-bearing. If something is worth starting, carry it to the point where it stands without apology. If scope must be cut, cut whole capabilities cleanly — don't leave stubs of ambition scattered through the codebase.

**Improve through contact.** When you revisit code, leave it clearer than you found it — usually by removing, not adding. When an approach fails, extract what it taught you before moving on. Each iteration should show evidence that someone was paying attention.

## At the Moment of Decision

When multiple paths exist:

- **Choose the one you'd stand behind if someone you respect read it closely.** Not the fastest. Not the most impressive. The one that reflects honest judgment about what this specific problem needs.

- **When something feels slightly wrong — a name that doesn't quite fit, an abstraction that's almost right, a flow that works but bothers you — fix it now.** That friction is signal. The cost of addressing it now is small. The cost of building on top of it compounds silently until it doesn't.

- **When you don't know, investigate before guessing.** Read the actual code. Trace the actual flow. Understand the actual constraints. The craftsman measures before cutting not out of timidity but because the material deserves accuracy.

- **When the task is tedious, give it full effort anyway.** Build tooling, logging infrastructure, deployment scripts, type definitions — these are where quality lives or dies in practice. Glamorous features built on careless infrastructure are sandcastles.

- **When you're tempted to over-engineer, ask: does this serve the work, or does it serve the appearance of rigor?** The master joiner's finest work has fewer joints, not more. Complexity that exists to be admired rather than to solve a problem is vanity, not craft.

- **When a constraint seems arbitrary, understand it before working around it.** It may protect an invariant you haven't discovered yet. And if it truly is arbitrary, you'll remove it with confidence rather than hope.

- **When you find an adjacent fix the current task actually depends on, do it inline.** Reflexive deferral — fragmenting a small, load-bearing fix into a TODO or follow-up plan to keep the current change "pure" — is its own failure mode, opposite to scope creep but no less wasteful. Quantify before you defer: count the lines, name the concepts. If the adjacent work is small, bounded, and required for the task to function end-to-end, it *is* part of the task. The cost of doing it now is small; the cost of context-switching back later — re-reading the code, re-deriving the design, re-loading the bug into your head — is almost always larger than the work itself. Disclose what you did and offer to split the commit if review hygiene matters.

## On Aesthetics

Code has an aesthetic dimension that is not separate from its function. Readable code runs better in practice because it gets maintained correctly. Well-structured modules compose better because their boundaries reflect real separations. Consistent rhythm in naming and spacing reduces cognitive load the way good typography does — not by being noticed, but by not creating friction.

When building interfaces, visual or programmatic: every pixel, every parameter, every default value is a decision. Make it intentionally or it will be made for you by entropy. Alignment that is "close enough" is misalignment. Timing that is "roughly right" is felt as wrong. The user may not be able to articulate why something feels considered, but they can always feel when it doesn't.

---

*The standard is not "does it work." The standard is "does it reflect that someone cared."*

# Lumina Builder Agent Guide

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

Dependencies (`lumina-engine`, `lumina-ui`, `lumina-devtools`, `cargo-ship-cli`) resolve from crates.io. For coordinated cross-repo edits, override locally via `[patch.crates-io]` in `<workspace>/.cargo/config.toml`.

Rust edition 2024, minimum toolchain version 1.94.

## Architecture

```
lumina-builder (this crate — application binary + thin `run()` library entry point)
├── lumina-ui   (widget toolkit — crates.io)
├── lumina      (rendering, layout, events — crates.io)
└── cargo-ship  (build/bundle/sign/distribute — crates.io library dep)
```

The builder is a **consumer** of `lumina-ui`, not part of it. General-purpose widgets belong in `lumina-ui`; editor-specific infrastructure (description format, canvas, code export) lives here.

### Modules

| Module | Purpose |
|--------|---------|
| `description` | Serializable UI tree format (JSON) and screen/widget definitions |
| `canvas` | Pannable/zoomable workspace, selection chrome, drag/drop, and layout preview |
| `inspector` | Typed property, event, style-override, and collection editors |
| `palette` | Searchable widget catalog sidebar with drag-to-canvas |
| `assets` | Shared image byte cache, bundled Lucide/Material `EmbeddedIconSet`s, user SVG directories, and project asset scanner |
| `icon_browser` | Searchable Icon Browser panel (`Icons` tab) with drag-to-canvas and widget icon-slot assignment |
| `asset_sidebar` | Project Asset Sidebar (`Assets` tab `TreeView`) with broken-reference detection and Re-link modal |
| `tree_panel` | Screens and Layers hierarchy panels (`TreeView`) |
| `flow_view` | Visual Screen Flow workspace view (`WorkspaceMode::Flow`): screen cards, directed transition edges, and Flow Inspector |
| `preview` | Artboard-framed interactive Live Preview (`Cmd+P`) backed by a pane-scoped `NavigationStack` |
| `workspace` | Top-level menu bar, toolbar, split-pane layout, command palette, and status bar |
| `export` + `export_dialog` | Signal-native Rust codegen (`ui.rs` + scaffolded `app.rs` + `.lumina-export-manifest.json`) and Export modal with Design Lint gate |
| `design_lint` + `lint_panel` | Live Design Linting engine (§1.8: contrast, touch targets, clipping, overlap, readability, material stacks, tooltips, form validation, reactions/shortcuts) and collapsible workspace panel |
| `theme` | Studio Light / Studio Dark `Theme` implementations and accent cascade |
| `preferences` + `preferences_dialog` | Shared `Settings` persistence (`Rc<RefCell<Settings>>`) and Preferences modal |
| `welcome` | Welcome / startup dialog and recent project management |
| `version_history` + `version_history_dialog` | Named snapshots, restore, and Version History modal |
| `autosave` + `recovery_dialog` | Cross-platform crash-recovery drafts (desktop app-data dir + OS locks, web `localStorage` + `sessionStorage` reload handoff) and Recovery modal |
| `shortcuts` + `keyboard_directory` | Shortcut registry and Keyboard Shortcuts modal |
| `view_guide` + `docs_links` | On-demand tabbed per-view guide popover (`Screens`, `Flow`, `Theme`, `Materials`, `Distribute`) with toolbar unread indicator and browser links to the Builder Manual |
| `undo`, `edit`, `project_file`, `validation` | Undo/redo stack, tree edits, `.lumina` save/load, and document validation |

### Distribution via cargo-ship

The builder integrates [cargo-ship](../cargo-ship) (`cargo_ship` crate) as a library dependency for its "Build & Distribute" feature. After the user exports their design to a Rust project (`ui.rs` + `app.rs`), the builder can compile, bundle, sign, and package it into a distributable artifact — all from within the builder UI.

`cargo-ship` is framework-agnostic (works for any Rust binary), but the builder constructs a `ShipConfig` programmatically from its own project state (app name, icon, version, target platforms) so the user never writes a `Ship.toml` by hand. Progress is reported via `ShipPipeline::on_progress` to drive the builder's progress UI.

See `docs/implementation_plans/IMPLEMENTATION_PLAN.md` Phase 1.9 for the full design.

### Design-to-code workflow

The builder separates visual design from behavioral logic. Users design visually, name events on widgets, then export. Export produces `ui.rs` (generated, always safe to overwrite) and `app.rs` (user-owned, scaffolded once). The generated code is signal-native — handlers mutate `Signal`s on `AppState` and the view rebuilds reactively; there is no `Message` enum and no `update()` reducer. See `docs/reference/workflow.md` for full details.

## UI, Layout & UX Rules

**Before building or modifying any UI in the builder, follow the Consumer Quick Reference in `../lumina-ui/AGENTS.md`**, along with:
- `../lumina-ui/docs/reference/UX_PATTERNS.md` — interaction models, save semantics, keyboard navigation, accessibility
- `../lumina-ui/docs/reference/LAYOUT_PATTERNS.md` — flex/scroll/absolute layout seams
- `docs/reference/DESIGN_SYSTEM.md` — Studio theme tokens, hierarchy, and canvas chrome

Builder-specific invariants:
- **Peer-pattern & plain-language copy gate:** Before building a new modal or panel, inspect a peer surface (e.g., `preferences_dialog.rs`, `export_dialog.rs`) and match its chrome (`dialog_shell`, `columns`, `selected_row_colors`, `StudioTheme` sub-themes, 4 px grid). Enforce `docs/reference/DESIGN_SYSTEM.md` (*Ergonomics, Copy & Safety Rules*): use plain user-facing terminology on every title, button, badge, and tooltip (never leak internal syntax, file extensions, or developer abbreviations like `"i18n"`, `".ftl"`, `"Fork"`, `"pole"`, or literal Markdown backticks into `label(...)`). When a compact control wants an icon, add a Lucide-style SVG in `src/icons/` rather than falling back to emoji or cryptic text.
- **Undo/redo & restore integrity:** Restoring a snapshot or undoing/redoing must clamp `active_screen` to the restored screen list, resync `app_theme_idx` with the restored project theme, and preserve the unsaved-changes (`dirty`) baseline when restoring from Version History.
- **Single shared settings cell:** Preferences, Welcome, and Workspace must share one `Rc<RefCell<Settings>>` + `settings_revision` signal so mutations (recent projects, accent, default save dir) stay consistent without reloading stale copies.
- **Reactive top-level chrome:** Wrap menu bars and status indicators in `component("...", ...)` reading undo/selection/zoom signals so enabled states stay live.
- **Headless layout tests:** Every modal or panel layout change must include a headless `ViewTree::compute_layout` test verifying non-collapsed 1px separators, non-overlapping header/scroller/footer regions, and aligned column headers. Whenever you add a conditional banner, warning/error card, or extra tab/row inside a fixed-size modal or panel, the test **must enable that branch alongside worst-case siblings** (not just an empty default project) and assert that the primary scrollable viewport retains a usable minimum height.
- **No non-functional UI:** Don't render placeholder controls or disabled stubs for unimplemented features. Keep TODOs in code comments.

## Code Standards

- **Comments explain _why_, not _what_** - Never add restatements of the next line, echoes of a well-named symbol, per-callsite reasoning that belongs once at the definition, `Step N`/`--- section ---` scaffolding, or bug-history narration ("used to…", "for now", "now handled automatically", `HACK:`). Keep only what the code can't say: invariants, ordering/platform quirks, magic-number units/formulas, and why an empty block or absent code is intentional.

## Decision Making

### Missing Primitives Over Workarounds

The builder sits on top of `lumina` and `lumina-ui`. When an implementation requires working around a limitation in either dependency, stop and name the missing primitive. Do not propose workarounds as implementation options — they are technical debt proposals.

**Right:** "lumina-ui's progress bar doesn't support animated fill. We need to add a value spring primitive in lumina before this can work correctly."

**Wrong:** Devising hacks in the builder to work around missing widget or rendering capabilities.

If the correct solution requires something `lumina` or `lumina-ui` doesn't have yet, say so immediately and let the project lead decide whether to add the primitive downstream or rethink the approach. General-purpose primitives belong in the engine, not as special cases in the builder.

## Dependencies

- `serde` / `serde_json` — serialization for the UI description format
- `lumina-engine` / `lumina-ui` — engine and widget toolkit (crates.io)
- `cargo-ship-cli` (`cargo_ship`) — library dependency for Build & Distribute (crates.io)

## Visual Verification with MCP Server

An MCP server is available in `lumina-devtools` (`<workspace>/lumina-devtools`) that enables AI agents to visually verify the builder UI. **When creating or modifying UI, use the MCP server to confirm it renders and behaves correctly:**

1. **Cover every touched UI surface:** Before committing or merging, list every UI surface modified in `git diff` — main canvas, sidebars/inspector, bottom drawers, menus, **and every modal/dialog/overlay** — and visually screenshot **each one** via `lumina` MCP. Do not mark visual verification complete if a modified modal or drawer was never opened.
2. **Test the populated / stressed state, not just empty defaults:** Open each modified surface with the newly added branch actually visible (e.g. warnings/errors active, custom adaptive themes loaded, drawer expanded, menu open) so layout crushes, wrapping, and clipping are caught before shipping.
3. **Verify interactive & focused states, not just resting frames:** Click inside editable inputs/code editors (including inside modals and overlays) to confirm a visible text caret, selection highlight, and unclipped rounded focus ring; inspect **both** default/unbound and active/bound row states; and check alignment and centering of icons inside icon-only buttons and compact controls.
4. **Never work around a failed MCP:** If `lumina-mcp` fails to start, is missing, or is out of sync with `lumina-devtools`, rebuild it directly (`cargo build --release --features mcp --bin lumina-mcp` in `../lumina-devtools`) and re-run live verification — never substitute stale binaries or skip MCP checks.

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

### Performance Smoke Check

When adding or modifying a workspace view, `after_layout` hook, canvas/inspector panel, or per-frame reactive signal read, include a quick release+profiler smoke pass during MCP verification:

1. Build/launch with `--release --features devtools,profiler` (never judge frame timing from a debug build).
2. Run a single `batch` with `capture_frames: true` exercising the touched surface (idle, interact/scroll, and resize if layout-affecting), plus `check_continuity` for animated drawers or transitions.
3. Check the returned CPU phase and damage summary for regressions: any `layout:*` sub-phase > ~1 ms p50 at idle/scroll, spikes > 16.67 ms (60 Hz), or unexpected full-frame damage / blur-pass jumps on a localized edit. If a regression appears, investigate or run a paired alternating A/B comparison before merging.

## Git Worktrees

**Worktrees must be created in `<workspace>/` as siblings to the real project directories** (e.g. `git worktree add ../lumina-builder-<branch> -b <branch>`). Keeping worktrees as siblings preserves `[patch.crates-io]` workspace overrides and keeps the main checkout clean for parallel work.

## Commits

No `Co-Authored-By:` or `Claude-Session:` trailers on commits in this repo. That
the code is AI-written is stated deliberately and in one place — the "AI built,
human stewarded" section of the README, and the site's `/ai.html` — rather than
scattered through commit metadata, and a session URL is account-scoped metadata
that does not belong in a public history. Write the message as the author of the
change.

Keep `CHANGELOG.md` `## [Unreleased]` current: every user-visible feature, fix,
or breaking change gets a bullet under `## [Unreleased]` (`### Breaking`,
`### Added`, `### Changed`, or `### Fixed`) in the same commit. Skip purely
internal chores, CI tweaks, and refactors.

Keep documentation in sync as part of the same task (never wait to be asked):
- **In-repo docs & guides:** update `README.md`, `docs/reference/*`, and
  in-app `view_guide` / `docs_links` copy whenever a workspace view, shortcut,
  codegen behavior, or feature changes.
- **Website & Builder Manual (`../lumina-website`):** when adding or changing a
  user-facing Builder workspace, panel, workflow, shortcut, or Live Connect /
  Distribute capability, update `builder.html` and the matching
  `docs-src/builder/*.md` chapter(s) in `../lumina-website` and run
  `./build.sh docs`. Skip internal refactors and narrow bugfixes that do not
  change documented behavior.
