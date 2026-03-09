# Live Connect: Inspecting Running Lumina Apps from the Builder

## Overview

Lumina Builder can act as a **runtime inspector** for any running Lumina application, not just a static design tool. "Live Connect" lets you connect to a running app and see its live widget tree, inspect properties, and highlight elements — like Chrome DevTools for Lumina.

## How It Works

```
┌──────────────────┐        WebSocket         ┌──────────────────┐
│  Lumina Builder   │  ◄──────────────────►    │  Running App     │
│                   │                          │                  │
│  Tree View panel  │  ← WidgetSnapshot        │  lumina-devtools │
│  Inspector panel  │  ← InspectorEvent        │  WebSocket server│
│  Highlight cmd  → │  → InspectorCommand      │  Inspector API   │
└──────────────────┘                          └──────────────────┘
```

1. The running app includes `lumina-devtools` and starts its WebSocket server (e.g., `ws://localhost:9229`)
2. Lumina Builder connects to the app via a "Connect" dialog
3. The app sends a full `WidgetSnapshot` (the serialized widget tree)
4. The builder displays this in its existing tree view panel
5. As the app's UI changes, `InspectorEvent` diffs keep the builder synchronized
6. User interactions in the builder send `InspectorCommand`s back to the app

## User Workflow

### Connecting

1. Run your Lumina app with devtools enabled: `cargo run --features dev-tools`
2. Open Lumina Builder
3. Click **Connect** and enter the app's address (defaults to `localhost:9229`)
4. The builder's tree view switches to show the live app's widget tree

### Inspecting

- **Select in builder, highlight in app**: Click a node in the builder's tree view. The running app highlights that element with the inspector overlay.
- **Select in app, highlight in builder**: With the app's inspector active (F12), click an element. The builder scrolls to and highlights that node in its tree view.
- **Property inspection**: The builder's inspector panel shows the selected node's bounds, padding, margin, display label, and accessibility role — pulled from the live app.

### Live Editing (Future)

- Edit a property value in the builder's inspector panel
- The change is sent as an `InspectorCommand::SetProperty` to the running app
- The app applies the change and the UI updates in real time

## Dependencies

This feature requires:

- **`lumina`**: The serializable `WidgetSnapshot`, `InspectorEvent`, and `InspectorCommand` types (see `lumina/docs/INSPECTOR_PROTOCOL.md`)
- **`lumina-devtools`**: The WebSocket transport adapter that bridges the protocol over the network
- **`lumina-builder`**: A connection manager and UI for the live tree view

## Builder Modules Involved

| Module | Role |
|--------|------|
| `workspace` | Adds "Connect" action to the toolbar, manages connection state |
| `inspector` | Displays live property data from the connected app (reuses the same panel used for static designs) |
| `canvas` | (Future) Could overlay live layout bounds from the connected app |
