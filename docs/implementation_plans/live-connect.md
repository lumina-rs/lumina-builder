# Live Connect: Inspecting Running Lumina Apps from the Builder

**Status:** §5.1 Inspector Protocol and §5.2 Runtime Inspection **shipped on `main`** (2026-12-15). §5.3 Live Editing (`SetProperty` runtime style patching in `lumina`) is **deferred**.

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

1. Run your Lumina app with `devtools` enabled:
   ```bash
   cargo run --features devtools
   # Or on a custom port when running multiple apps alongside Builder:
   LUMINA_DEVTOOLS_PORT=9230 cargo run --features devtools
   ```
2. Open Lumina Builder on desktop and click **Connect** in the toolbar.
3. Enter the target address (`localhost:9229`, `127.0.0.1:9230`, or `ws://...`) and click **Connect**.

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
| `src/live_connect/mod.rs` | `LiveConnectState`, URL normalization, background WebSocket worker thread, snapshot coalescing, `ViewId` churn fingerprinting, and ancestor path expansion |
| `src/live_connect/dialog.rs` | Toolbar **Connect / Disconnect** modal dialog with inline connection error banners |
| `src/live_connect/view.rs` | 3-pane Live Connect workspace (`Live Widget Tree`, `Live Layout Wireframe`, `Live Inspector`) |
| `src/live_connect/tests.rs` | Unit, loopback WebSocket round-trip, closed-port error, and headless 3-pane / deep-tree horizontal-overflow layout tests |
| `src/workspace.rs` & `src/workspace/chrome.rs` | Toolbar **Connect** / `Live :<port>` pill, status bar indicator, and non-destructive switching between Live Connect and the five design workspaces |

## Deferred Work: §5.3 Live Editing

Runtime property mutation from Builder back into a running app remains intentionally deferred:

- Editing layout/style properties in the Live Inspector and emitting `InspectorCommand::SetProperty`
- Runtime style-override patching in `lumina::ViewTree` (keyed overrides that survive view rebuilds without restarting the target app)
- Explicit reset / revert controls and diff indicator for live-patched properties
