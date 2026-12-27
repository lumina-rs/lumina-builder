# Multi-Window & `preserve-3d` Authoring Plan (`lumina-builder 0.3.4`)

**Status:** Planned (queued behind `lumina-engine 0.3.5`, `lumina-devtools 0.3.1`, and `lumina-ui 0.3.4` releases)
**Date:** 2026-12-27

## Prerequisite Release Gate

Do **not** implement against local `[patch.crates-io]` overrides unless testing an urgent fix. Land these published crates in DAG order first so `lumina-builder` consumes real crates.io versions and `lumina-mcp` can verify every secondary window natively:

1. Publish **`lumina-engine 0.3.5`** (`Shape::Path` + `preserve-3d` perspective layers).
2. Publish **`lumina-devtools 0.3.1`** (`WindowSummary`, `ListWindows`, `SelectWindow`, MCP `list_windows` / `select_window` / `screenshot(window_id)`).
3. Wire **`lumina-ui`** to `lumina-devtools 0.3.1` via its existing `RunnerState::window_summaries()` / `select_devtools_target()` seam, then publish **`lumina-ui 0.3.4`** (additive multi-window runner + multi-window DevTools routing).
4. Rebuild `lumina-mcp` (`cargo build --release --features mcp --bin lumina-mcp` in `../lumina-devtools`) so the MCP server debuts live per-window swapchain inspection and screenshots while developing and verifying this plan.
5. Bump `lumina-builder/Cargo.toml` to `lumina-engine = "0.3.5"`, `lumina-devtools = "0.3.1"`, and `lumina-ui = "0.3.4"`, then execute Slices 1–4 below in a sibling worktree (`../lumina-builder-parity-034`).

---

## Slice 1 — Multi-Window Authoring & Signal-Native Codegen

Integrate secondary desktop windows into Builder's existing `Screen` + `Flow` + `Navigation` mental model without introducing a separate top-level "Windows" tree.

### 1.1 Description Model (`src/description/events.rs`, `src/description/project.rs`, `src/description/node.rs`)
- Extend `ScreenPresentation` with a strictly additive variant:
  ```rust
  ScreenPresentation::Window {
      #[serde(default, skip_serializing_if = "Option::is_none")]
      title: Option<String>,
      #[serde(default, skip_serializing_if = "is_false")]
      open_on_launch: bool,
      #[serde(default, skip_serializing_if = "is_false")]
      allow_multiple: bool,
      #[serde(default = "default_true", skip_serializing_if = "is_true")]
      resizable: bool,
      #[serde(default = "default_true", skip_serializing_if = "is_true")]
      decorations: bool,
      #[serde(default, skip_serializing_if = "is_false")]
      transparent: bool,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      min_width: Option<f32>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      min_height: Option<f32>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      max_width: Option<f32>,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      max_height: Option<f32>,
  }
  ```
- Add `Project::close_policy: ProjectClosePolicy` (`ExitOnPrimaryClose` default, `ExitWhenAllClosed`), `#[serde(default, skip_serializing_if = "ProjectClosePolicy::is_default")]` so existing `.lumina` files round-trip unchanged.
- Update `ScreenPresentation::short_badge()` (`Some("Window")`), `is_overlay()` (`false` — secondary windows are peer OS windows, not dimmed overlays), `a11y_audit.rs`, `focus_overlay.rs`, and `validation.rs` (disallow `is_start` or `is_shell` on a `Window` screen; ignore `use_shell` for `Window` screens).

### 1.2 Screen Inspector & Canvas (`src/inspector/screen.rs`, `src/canvas/`)
- Add **Window** to the Screen Inspector's presentation selector alongside Page / Modal / Sheet / Drawer / Fullscreen (disabled or hidden with tooltip only when the screen is marked as Start Screen or Layout Shell).
- Plain-language fields inside the `Presentation` section when `Window` is selected:
  - **Window Title** (placeholder: screen name)
  - **Open on Launch** toggle
  - **Allow Multiple Copies** toggle (tooltip: *"Open a new window each time instead of focusing the existing one"*)
  - **Resizable**, **Show Titlebar**, and **Transparent Background** toggles (transparent window screens render over the existing canvas transparency checkerboard)
  - **Minimum Size** / **Maximum Size** optional width × height inputs
- Under the **PROJECT** section (beside *Transparent Window*): add **Close Behavior** segmented/select control (*"Closing main window quits app"* vs. *"Quit when last window closes"*).

### 1.3 Flow View & Live Preview (`src/flow_view.rs`, `src/preview.rs`)
- **Flow View:** render `Window` screen cards with a distinct window-chrome header badge and dashed `"Opens window"` transition edges for `NavigateTo` bindings pointing at them.
- **Live Preview (`Cmd+P`):**
  - On desktop (`not(target_arch = "wasm32")`), triggering a `NavigateTo` targeting a `Window` screen opens (or focuses, unless `allow_multiple`) a real secondary preview window via `WindowManager::open_window` sharing the same preview `StateStore` and signals. Navigating back / closing inside that window calls `close_window`.
  - On `wasm32`, render a floating preview frame with a plain-language caption noting that secondary native windows open on desktop builds.

### 1.4 Signal-Native Codegen (`src/export/codegen.rs`, `src/export/mod.rs`)
- Emit `AppBuilder::close_policy(ClosePolicy::ExitWhenAllClosed)` when non-default.
- For each `ScreenPresentation::Window` screen:
  - Generate its screen builder function `fn build_<screen>(cx: &AppContext, state: &AppState) -> View` taking `&AppState` directly (shared `Signal`s stay automatically synchronized across windows with zero message plumbing).
  - Emit a typed helper `open_<screen>_window(cx: &AppContext, state: &AppState)` constructing `WindowSpec::new(...)` with size, min/max size, resizable, decorations, transparent, and single-instance focus tracking (`Signal<Option<WindowId>>` on `AppState` when `!allow_multiple`).
  - For screens with `open_on_launch: true`, emit `.with_window(spec, move |cx| build_<screen>(cx, &state))` on `AppBuilder`.
  - Route `EventAction::NavigateTo` targeting a `Window` screen to `open_<screen>_window(cx, &state)` and `NavigateBack` / dismiss inside a `Window` screen to `cx.close_window(cx.window_id())`.
- Add a compile-checked export test verifying a multi-window project generates `rustfmt`-clean, warning-free Rust code.

### 1.5 Design Lint (`src/design_lint.rs`)
- Add `LintRuleId::UnreachableSecondaryWindow` (`Warning`, `Behavior`): flags a `Window` screen with `open_on_launch == false` and zero incoming `NavigateTo` triggers, with 1-click quick-fix *"Enable Open on Launch"*.

---

## Slice 2 — Live Connect Multi-Window Targeting (`lumina-devtools 0.3.1`)

Make Builder's **Live Connect** workspace (`src/live_connect/`) first-class for multi-window apps.

- **Protocol handling (`src/live_connect/mod.rs`):**
  - Track `remote_windows: Signal<Vec<WindowSummary>>` and `selected_window_id: Signal<Option<String>>`.
  - Send `InspectorCommand::ListWindows` on connect (and refresh on `Snapshot` / manual refresh).
  - Handle `ProtocolMessage::WindowList`, `WindowSelected`, and `WindowSelectFailed`:
    - On `WindowSelected`, clear stale selected node / style snapshot and send `InspectorCommand::RequestSnapshot` so the widget tree, wireframe map, and live style inspector immediately switch to the chosen window.
    - On `WindowSelectFailed`, surface a plain-language toast and refresh `ListWindows`.
- **UI (`src/live_connect/view.rs`):**
  - Add a compact **Window switcher** (`Select::in_toolbar()` with Lucide-style window SVG icon + tooltip *"Switch inspected window"*) in the Live Connect top bar, **visible only when `remote_windows.len() > 1`** so single-window apps see zero extra chrome.
  - Display window title + logical dimensions (and `"Main"` badge for `is_primary`).
- **Tests (`src/live_connect/tests.rs`):**
  - Loopback test with `DevToolsServer::set_windows(...)` verifying `ListWindows` population, `SelectWindow` dispatch, snapshot refresh on switch, and clean error handling on closed window IDs.

---

## Slice 3 — Builder Multi-Window Dogfooding (Pop-Out Preview & Live Connect)

Let Builder users detach high-value companion surfaces onto a second monitor using `lumina-ui`'s own `WindowManager`, sharing the exact same reactive `Workspace` signals.

### 3.1 `WindowManager` Wiring (`src/lib.rs`, `src/workspace.rs`)
- Capture `cx.windows()` during `on_setup` (native desktop only; `None` on `wasm32` / headless tests) and store it on `Workspace`.
- Track two reactive detached-window handles on `Workspace`:
  - `preview_window: Signal<Option<WindowId>>`
  - `live_connect_window: Signal<Option<WindowId>>`

### 3.2 Pop-Out Live Preview (`src/preview.rs`, `src/workspace/chrome.rs`)
- Add a **"Pop Out"** icon button (`src/icons/` Lucide-style external-window SVG, tooltip *"Open Live Preview in a separate window"*) in the Live Preview HUD on desktop (hidden on `wasm32` — no disabled stubs).
- Clicking **Pop Out**:
  - Opens a secondary window (`WindowSpec::new(format!("Live Preview — {}", project_name)).size(preview_w + 48, preview_h + 96).min_size(360, 420)`) rendering `PreviewState`'s interactive artboard + compact HUD (including a **"Dock Back"** button).
  - Exits the inline overlay in the main window while keeping `PreviewState` live — edits made on the main Canvas immediately re-render inside the detached Live Preview window!
  - Closing the detached OS window (or clicking **Dock Back**) clears `preview_window` cleanly without affecting the main Studio window or losing navigation state.
- If Live Preview is already popped out, pressing Preview (`Cmd+P` / toolbar button) focuses the detached window instead of opening a duplicate.

### 3.3 Pop-Out Live Connect & Trace Scope (`src/live_connect/view.rs`)
- Add a matching **"Pop Out"** / **"Dock Back"** button in Live Connect's toolbar on desktop (`WindowSpec::new("Live Connect — Lumina Builder").size(1040, 680).min_size(720, 460)`).
- While detached, the main Studio window returns to the user's previous workspace mode (`Screens` / `Flow` / `Theme` / `Materials`) so you can design on one monitor while watching live tree inspection and Trace Scope flamegraphs on the other.
- Closing the detached window clears `live_connect_window` cleanly and keeps the WebSocket connection alive (re-dockable at any time).

### 3.4 Layout Persistence & Safety (`src/preferences.rs`)
- Optionally persist detached window sizes in `Settings` (clamped on load, reset by `View › Reset Panel Layout`).
- Keep `ClosePolicy::ExitOnPrimaryClose` (Builder's default) so closing the main Studio window closes detached helper windows cleanly after the unsaved-changes check.

---

## Slice 4 — Scoped `preserve-3d` & Perspective Authoring

Expose `lumina-engine 0.3.5`'s `preserve-3d` capabilities through progressive disclosure — zero visual noise for 2D screens, full power for 3D cards, tilted glass, and flip interactions.

### 4.1 Description Model (`src/description.rs`)
- Add serde-clean enums (`TransformStyleKind::{Flat, Preserve3d}`, `BackfaceVisibilityKind::{Visible, Hidden}`) and sparse `Option<T>` fields under a new `// ── 3D & Perspective ──` block on `NodeStyle`:
  - `perspective: Option<f32>` (camera distance in logical px, `>= 1.0`)
  - `perspective_origin: Option<[f32; 2]>` (normalized `[0.0..=1.0, 0.0..=1.0]`, default `[0.5, 0.5]`)
  - `transform_style: Option<TransformStyleKind>`
  - `rotation_x_deg: Option<f32>`
  - `rotation_y_deg: Option<f32>`
  - `rotation_z_deg: Option<f32>`
  - `translate_z: Option<f32>`
  - `backface_visibility: Option<BackfaceVisibilityKind>`
- Wire all fields through `NodeStyle::merged_with`, `ResponsiveOverride` (if responsive style overrides cover `NodeStyle` automatically, verify round-trip), and `proptest_project.rs`.

### 4.2 Style Inspector (`src/inspector/style.rs`)
- Add a **collapsed-by-default `"3D & Perspective"`** `collapsible_style_section` after `Visual` (showing active override count badge, taking zero vertical space when unused).
- Plain-language controls (`ControlSize::Small`, 4 px grid, `DESIGN_SYSTEM.md` tokens):
  - **Container Camera** (shown on container widgets):
    - **Perspective Depth** preset selector (`Off`, `Subtle (1200)`, `Medium (800)`, `Strong (500)`, `Custom`) + numeric `Pixels` input
    - **Vanishing Point** (`Horizontal %` / `Vertical %`, shown when Perspective Depth is active)
    - **Keep Children in 3D** toggle (`TransformStyleKind::Preserve3d`, tooltip: *"Keep child layers in shared 3D depth space instead of flattening them"*)
  - **3D Transform** (all widgets):
    - **Tilt X**, **Turn Y**, **Spin Z** (`NumberInput` in degrees, step `1.0`, range `-180.0..=180.0`)
    - **Depth Offset** (`NumberInput` in pixels, step `2.0`, range `-500.0..=500.0`)
    - **Hide Back Face** toggle (`BackfaceVisibilityKind::Hidden`)
  - **Reset 3D** ghost button when any 3D override is set.

### 4.3 Canvas WYSIWYG & Codegen (`src/canvas/render.rs`, `src/widget_render.rs`, `src/export/tree.rs`)
- Map `NodeStyle`'s 3D fields directly onto `lumina::Style` (`perspective`, `perspective_origin`, `transform_style`, `rotation_3d(Rotation3D::from_euler(x.to_radians(), y.to_radians(), z.to_radians()))`, `translate_z`, `backface_visibility`) so Canvas and Live Preview render real projected text, tilted frosted glass, and Newell-sorted 3D hierarchies identically to exported apps.
- Keep selection outlines drawn on the flat layout rect (matching flat pointer hit-testing) and show a small `"3D"` pill in the selection badge when a node carries active 3D tilt/depth.
- In `src/export/tree.rs`, emit clean builder calls (`.perspective(...)`, `.perspective_origin(...)`, `.preserve_3d()`, `.rotation_3d(...)`, `.translate_z(...)`, `.backface_hidden()`), omitting defaults.

### 4.4 Design Lint (`src/design_lint.rs`)
Add two `Warning` rules in `LintCategory::Layout` with 1-click quick-fixes:
1. **`LintRuleId::Transform3dWithoutPerspective`**: fires when a node has non-zero `rotation_x_deg` / `rotation_y_deg` / `translate_z` and no ancestor declares `perspective` → quick-fix: *"Add 800 px perspective to parent"*.
2. **`LintRuleId::Nested3dFlattenedByParent`**: fires when a node with active 3D transform sits inside an ancestor that also has a 3D transform (`rotation_*` or `translate_z`) but `transform_style != Some(Preserve3d)` → quick-fix: *"Enable Keep Children in 3D on parent"*.

---

## Verification & MCP Debut Plan

1. **Automated suites:**
   - `cargo test` (including `proptest_project` JSON + codegen round-trips, `live_connect::tests` multi-window loopback, `design_lint` tests for all 3 new rules + quick-fixes, and export compilation tests).
   - **Headless layout tests** (`ViewTree::compute_layout`) for every modified UI surface in worst-case populated states: Screen Inspector with `Window` + min/max size + project Close Behavior, Style Inspector with `"3D & Perspective"` expanded alongside other overrides, Live Connect toolbar with Window switcher + Pop Out button, and Live Preview HUD with Pop Out button.
   - `cargo lint` (`clippy --all-targets -- -D warnings`) and `cargo lint-web` (`wasm32-unknown-unknown`).
2. **Live MCP multi-window debut (`lumina-devtools 0.3.1` + rebuilt `lumina-mcp`):**
   - Launch Builder (`--release --features devtools,profiler`).
   - Verify **Slice 1 & 4** surfaces via MCP `screenshot`: Screen Inspector (`Window` mode), Flow View (`Window` card + dashed edge), Style Inspector (`"3D & Perspective"` expanded on a tilted frosted-glass card with projected text), Design Lint quick-fix banner, and Export dialog (`ui.rs` preview).
   - Verify **Slice 2 & 3** live using the new multi-window MCP tools:
     - Click **Pop Out** on Live Preview → call `list_windows` (confirm 2 native windows) → `select_window` on the detached Live Preview window → `screenshot` its swapchain directly → edit a widget on the main Canvas → `screenshot` the detached preview window again to confirm real-time sync!
     - Click **Pop Out** on Live Connect → call `list_windows` → `select_window` → `screenshot` the detached Live Connect window (with its remote Window switcher populated).
   - Run `batch(capture_frames: true)` profiler smoke check over canvas interaction + detached preview sync to confirm zero `layout:*` or full-frame damage regressions.
3. **Documentation parity (same PR/task):**
   - Update `lumina-builder/CHANGELOG.md`, `src/view_guide.rs` / `src/docs_links.rs`, and sibling `../lumina-website/builder.html` + `../lumina-website/docs-src/builder/*.md`, then run `./build.sh docs`.
