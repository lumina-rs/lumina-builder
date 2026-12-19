# Live Connect: Inspecting Running Lumina Apps from the Builder

**Status:** §5.1 Inspector Protocol, §5.2 Runtime Inspection, and §5.3 Live Editing (Slice A protocol/runtime + Slice B Builder Live Inspector editing UI) **complete** (2026-12-15). Follow-up §5.3b (complex nested style editors like `MaterialConfig`, `GradientDefinition`, `BoxShadow`, CSS Grid tracks, 3D transforms) remains deferred.

## Overview

Lumina Builder acts as a **runtime inspector** for any running Lumina application over a local WebSocket connection. **Live Connect** lets you attach to a live desktop app and inspect its actual widget tree, scaled layout bounds, and computed box model & accessibility state — without modifying or disturbing your open `.lumina` design project.

## Architecture

```text
┌────────────────────────────────────┐      WebSocket       ┌──────────────────────┐
│           Lumina Builder           │  ◄────────────────►  │     Running App      │
│                                    │                      │                      │
│  Live Tree      ← WidgetSnapshot   │                      │ lumina-devtools      │
│  Wireframe Map  ← SelectionChanged │                      │  WebSocket server    │
│  Live Inspector → Highlight/Select │                      │ lumina-ui app runner │
│                   ClearSelection   │                      │  highlight overlay   │
└────────────────────────────────────┘                      └──────────────────────┘
```

1. The running app enables `lumina-ui`'s `devtools` feature and starts its WebSocket server on port `9229` by default (override with `LUMINA_DEVTOOLS_PORT=<port>` or `AppBuilder::devtools_port(port)`).
2. In Lumina Builder (desktop builds), click **Connect** in the top-right toolbar and enter the app's host and port (defaults to `localhost:9229`).
3. A background WebSocket worker thread (`tungstenite`) receives `ProtocolMessage::Snapshot` and `ProtocolMessage::SelectionChanged` frames, coalesces snapshots onto a shared queue, and wakes the idle Builder UI loop via `MainThreadSender`.
4. Builder opens a dedicated **3-pane Live Connect workspace** (`Live Widget Tree | Live Layout Wireframe | Live Inspector`) while keeping the design project and workspace modes (`Screens`, `Flow`, `Theme`, `Materials`, `Distribute`) intact — clicking any workspace tab switches back without dropping the live connection, and clicking the green `Live :<port>` toolbar pill returns to the Live Connect view.
5. Interactions in Builder send `InspectorCommand::Highlight`, `Select`, `ClearSelection`, and `RequestSnapshot` back to the running app, where `lumina-ui`'s `DevToolsHighlightState` renders a geometry-cached box-model overlay (`__devtools_highlight`) and clears it automatically on disconnect.

## Shipped User Workflow (§5.1 + §5.2)

### Connecting

#### Desktop apps (Connect to App)

1. Run your Lumina app with `devtools` enabled:
   ```bash
   cargo run --features devtools
   # Or on a custom port when running multiple apps alongside Builder:
   LUMINA_DEVTOOLS_PORT=9230 cargo run --features devtools
   ```
2. Open Lumina Builder on desktop and click **Connect** in the toolbar.
3. Select **Connect to App**, enter the target address (`localhost:9229`, `127.0.0.1:9230`, or `ws://...`), and click **Connect**.

#### Browser / WASM apps (Listen for Browser)

Browsers cannot bind a listening TCP socket, so the connection direction is reversed:

1. In Lumina Builder, click **Connect**, switch to **Listen for Browser**, enter a local bind address (`127.0.0.1:9229` by default), and click **Start Listening**.
2. Run your web app with `devtools` enabled (e.g. `trunk serve --features devtools`). On `wasm32`, `lumina-ui` wires `lumina-devtools::WasmDevToolsClient`, which dials `ws://127.0.0.1:9229` automatically with reconnect backoff (override via `?devtools=9230`, `?devtools=wss://...`, or disable with `?devtools=off`).
3. Reloading the browser tab returns Builder to **Listening** and automatically re-attaches when the reloaded page connects.

### Inspecting

- **Live Widget Tree (left pane):** Filterable hierarchy with animated expand/collapse drawers, two-axis scrolling for deeply nested trees, `focus` badges, and `#ViewId` tags. Expanded paths and selection are tracked by structural path/fingerprint so they survive `ViewId` churn across target app rebuilds.
- **Live Layout Wireframe (center pane):** Auto-fitted scaled wireframe of the running app's bounding boxes (sorted largest-behind-smallest so deep interactive controls stay clickable). Hovering highlights in the running app; clicking selects in both Builder and the app and expands the widget's ancestors in the Live Tree.
- **Live Inspector (right pane):** Displays the selected node's Identity card (type badge, `#ViewId`, short name, compact ancestor breadcrumb, child count), Box Model diagram (margin/padding/content), Layout geometry (`Position`, `Size`, `Padding`, `Margin`), and Content & Accessibility fields (`Role`, `Label`, `Text`, `Value`, `Disabled`, `Expanded`, `Selected`, `Checked`, `Focused`).
- **Bidirectional F12 picking:** Press `F12` in the running app (either via `lumina-ui`'s full `inspector` panel or lightweight one-shot F12 picking under `devtools` alone) and click any widget — the app broadcasts `ProtocolMessage::SelectionChanged`, and Builder immediately selects the widget and expands all of its ancestors in the Live Tree.

## Dependencies

- **`lumina`**: Serializable `WidgetSnapshot` and `InspectorCommand` types (`src/tools/`).
- **`lumina-devtools`**: WebSocket server (`DevToolsServer`), `ProtocolMessage::SelectionChanged`, inspector command queue (`drain_inspector_commands`), and wire format documented in `lumina-devtools/docs/protocol.md`.
- **`lumina-ui`**: Configurable devtools port (`AppBuilder::devtools_port` / `LUMINA_DEVTOOLS_PORT`), remote `__devtools_highlight` box-model overlay, and F12 picking / `SelectionChanged` sync.
- **`lumina-builder`**: Live Connect client runtime, Connect dialog, and 3-pane workspace UI.

## Builder Modules Involved

| Module | Role |
|---|---|
| `src/live_connect/mod.rs` | `LiveConnectState`, URL normalization, background WebSocket worker thread, snapshot coalescing, `NodeStyle` sync, optimistic live-edit commands, `ViewId` churn fingerprinting, and ancestor path expansion |
| `src/live_connect/dialog.rs` | Toolbar **Connect / Disconnect** modal dialog with inline connection error banners |
| `src/live_connect/view.rs` | 3-pane Live Connect workspace shell (`Live Widget Tree`, `Live Layout Wireframe`) |
| `src/live_connect/inspector.rs` | Right-hand **Live Inspector** pane: key-stability badge, computed box model, inline style & leaf-text editors, per-field/node/app reset controls, and sticky override action footer |
| `src/live_connect/snippet.rs` | sRGBA ↔ hex conversion and **"Copy Rust"** snippet generator (`.text(...)` / `.font_size(...)` / `.with_style(|s| ...)`) |
| `src/live_connect/tests.rs` | Unit, hex/snippet, loopback WebSocket live-edit/reset/churn round-trip, closed-port error, and headless 3-pane / populated-inspector / deep-tree layout tests |
| `src/workspace.rs` & `src/workspace/chrome.rs` | Toolbar **Connect** / `Live :<port>` pill, status bar indicator, and non-destructive switching between Live Connect and the five design workspaces |

## §5.3 Live Editing (Shipped)

**Design model:** Chrome DevTools Styles pane — live-patch a curated, typed subset of `View::style` (and leaf text properties) on a running app, with immediate visual feedback, rebuild persistence, diff/reset controls, and "Copy Rust" snippet export.

### Non-Goals (Out of Scope for §5.3)

- **No source-file or `.lumina` write-back:** an arbitrary connected Rust app has no runtime view-to-source map. Use **"Copy Rust"** (emitting `.with_style(|s| ...)`) instead.
- **No composite widget / `Signal` mutation:** `lumina` sees the lowered `View` tree, not Rust widget builder arguments (`ButtonVariant`, `Slider` value, `ScrollAxis`, app signals).
- **No complex nested style editors in v1:** `MaterialConfig`, `GradientDefinition`, `FilterChain`, `BoxShadow` lists, CSS Grid tracks, and 3D transforms are deferred to a follow-up (§5.3b).
- **No interactive state-override editing (`:hover` / `:pressed`) in v1:** live edits target base `Style` only.

### Architecture & Key Mechanics

1. **Selected-node style readback (keep `WidgetSnapshot` lean):**
   - `WidgetSnapshot` is rebuilt and broadcast in full on every rendered frame and intentionally carries only layout bounds, padding/margin, text, and accessibility metadata.
   - Add an on-demand `InspectorCommand::RequestNodeStyle { id }` → `ProtocolMessage::NodeStyle(LiveStyleSnapshot)` query for the *selected* node only (refreshed on selection change, after applied edits, and when a rebuild changes the selected node).
   - `LiveStyleSnapshot` returns the node's authored values for the editable property set, whether it has a text leaf, its key stability (`explicit` vs positional auto-key), and the set of currently overridden `LivePropertyField`s.

2. **Rebuild persistence on `ViewTree` (`lumina`):**
   - Because `ViewTree::set_root` (and `patch_subtree`) allocates fresh `ViewId`s on every rebuild, mutating `View.style` in place alone is lost on the next reactive update.
   - Store `live_overrides: HashMap<Cow<'static, str>, LiveOverrideSet>` on `ViewTree`, keyed by the same stable `key_to_id` table (explicit `.key(...)` or positional auto-key `__...`) already used for `scroll_offsets` and `node_transforms`.
   - **Immediate path:** when a patch arrives on an idle app, resolve `ViewId` → stable key, record the override, mutate the live `View`'s style/text in place, mark Taffy layout dirty (when layout-affecting), invalidate `SceneCache` / damage, and request a redraw — no app-side `Signal` rebuild required.
   - **Rebuild path:** inside `set_root` and `patch_subtree`, re-apply `live_overrides` after `resolve_design_tokens` and before `build_layout_tree` / `record_visual_hashes`. Guard with `if !self.live_overrides.is_empty()` so normal frames pay zero overhead.
   - **Disconnect cleanup:** clear all live overrides automatically when `connected_clients() == 0` (matching `__devtools_highlight`) so disconnecting never leaves the target app mutated.

3. **Typed, SemVer-safe wire protocol (`lumina` + `lumina-devtools`):**
   - Replace stringly-typed `SetProperty { id, key: String, value: String }` with a closed, typed `LiveProperty` enum and `LivePropertyField` discriminant:
     - `InspectorCommand::RequestNodeStyle { id: u64 }`
     - `InspectorCommand::SetProperty { id: u64, property: LiveProperty }`
     - `InspectorCommand::ClearProperty { id: u64, field: LivePropertyField }`
     - `InspectorCommand::ClearAllProperties`
     - `ProtocolMessage::NodeStyle { id: u64, style: LiveStyleSnapshot }` (or `NodeStyleNotFound { id: u64 }` when `id` went stale)
   - Mark `InspectorCommand`, `ProtocolMessage`, `LiveProperty`, `LivePropertyField`, and `LiveStyleSnapshot` `#[non_exhaustive]` before `0.1.0` so future §5.3b properties (`BoxShadow`, `MaterialConfig`, etc.) remain SemVer-compatible patch/minor additions rather than forcing a `0.2` bump.

### Editable Property Surface (v1)

| Group | Properties |
|---|---|
| **Box & Spacing** | `padding` (`[f32; 4]`), `margin` (`[f32; 4]`), `gap` (`f32`) |
| **Layout & Sizing** | `width`, `height`, `min_width`, `min_height`, `max_width`, `max_height` (`Auto` / `Px` / `Percent`), `flex_direction`, `justify_content`, `align_items`, `flex_grow`, `flex_shrink` |
| **Appearance** | `background` (`Color`), `border_width` (`f32`), `border_color` (`Color`), `corner_radius` (`[f32; 4]`), `opacity` (`f32`) |
| **Leaf Text** *(only when `text_content().is_some()`)* | `text` (`String`), `font_size` (`f32`), `text_color` (`Color`) |

### Builder UI (`lumina-builder`)

- Upgrade the right-hand **Live Inspector** pane from read-only rows to inline editors (numeric scrub/input, `Auto`/`Px`/`%` unit picker, color swatch + hex input, enum dropdowns, text field) driven by `NodeStyle`.
- Show key-stability indicator (`keyed` vs `positional`) so sibling-insertion shifts on unkeyed views are transparent.
- Show an accent dot on overridden fields, a per-field **Reset** button, a node-level **Reset Node** action, a header badge with total active overrides + **Reset All**, and **Copy Rust** (formats active overrides as a `.with_style(|s| ...)` snippet).

### Delivery Slices (0.1 SemVer Split)

- **Slice A — Protocol + Runtime (`lumina`, `lumina-devtools`, `lumina-ui`) ✅ Shipped on `main` (2026-12-15):** `#[non_exhaustive]` audit on inspector wire types, typed `SetProperty` / `ClearProperty` / `ClearAllProperties` / `RequestNodeStyle` / `NodeStyle`, `ViewTree` `live_overrides` persistence + immediate invalidation, `lumina-ui` command handling + disconnect cleanup, and unit/rebuild-persistence tests (`lumina` `649ef60b`, `lumina-devtools` `7218db5`, `lumina-ui` `ba819fd`, `lumina-builder` `a3e1309`). Eliminates immediate `0.1 → 0.2` wire/API churn.
- **Slice B — Live Inspector Editing UI (`lumina-builder`) ✅ Complete (2026-12-15):** inline property editors across Box & Spacing, Layout & Sizing (with collapsible Min/Max Constraints), Appearance, and Leaf Text, key-stability badge (`keyed` vs `positional`), per-field accent dots & reset buttons, header total-override count + **Reset All**, sticky bottom override footer with **"Copy Rust"** snippet export and **Reset Node**, status-bar live edit pill, and unit/layout/loopback WebSocket round-trip tests.
