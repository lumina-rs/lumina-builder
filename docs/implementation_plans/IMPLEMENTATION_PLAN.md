# Lumina Builder Implementation Plan

This document lays out the full roadmap for Lumina Builder, from foundational infrastructure through the long-term vision. Phases are roughly sequential but overlap where dependencies allow.

**Last updated:** 2026-12-15

---

## Phase 0: Prerequisites (lumina-ui & lumina) ✅

All upstream prerequisites are complete. Builder development is fully unblocked.

| Prerequisite | Crate | Status |
|---|---|---|
| Menu system (menu bar, nested dropdowns, context menus) | lumina-ui | ✅ Complete (Phase 3.10) |
| Icons & images (View::image(), SVG, Icon widget, IconSet) | lumina-ui | ✅ Complete (Phase 3.11) |
| Core widgets (toggle, radio, progress, text area, number input) | lumina-ui | ✅ Complete (Phase 3.12) |
| Compound widgets (split view, table, dialog) | lumina-ui | ✅ Complete (Phase 3.13) |
| Drag-and-drop (events, hit-test, visual feedback, lumina-ui layer) | lumina + lumina-ui | ✅ Complete (Phase 4) |

### Available lumina-ui widgets (33+ total)

Every widget the builder needs to both *use* in its chrome and *offer* on the palette is implemented:

**Layout:** vstack, hstack, zstack, spacer, divider, label, section, field
**Inputs:** button, checkbox, toggle, radio_group, slider, text_input, text_area, number_input, color_picker, select
**Display:** panel, tabs, toast, rich_label, image, icon, progress_bar, spinner, table, tree_view, list_view, badge, chip
**Chrome:** toolbar, status_bar, breadcrumb, shortcut_label, shortcut_overlay
**Compound:** split_view, dialog (confirm/alert/input), menu, menu_bar, context_menu
**Infrastructure:** scroll_view, validation, draggable, drop_zone, drag_preview, overlay (tooltip/dropdown/modal)

### Available lumina engine features

- Drag-and-drop state machine with type-safe payloads, pointer capture, escape-to-cancel
- Hit testing with render transform support
- Pointer capture preserved across ViewTree rebuilds
- OS file drop (separate from view-to-view drag)
- Spring-based animations with transition presets
- Full text editing: IME, clipboard, undo/redo, selection, platform-aware shortcuts
- Accessibility: AccessKit integration, ARIA for WASM
- Focus management: tab order, focus groups, focusable override
- Composable material system: backdrop blur (Gaussian/Kawase/DualFilter), vibrancy, tint, noise, refractive displacement (convex/concave lens, ripple, heat haze, swirl), specular/fresnel lighting, surface effects (shimmer/pulse/ripple), inset shadows, corner smoothing (squircle), gradients, 15+ presets

---

## Current State

**Phases 0–3, Phase 4 (§4.1–4.4), and Phase 5 Live Connect (§5.1–5.3) are complete.** Every core builder subsystem (§1.1–1.21), Phase 2 Asset Management (§2.1–2.3), Phase 3 Design Tokens & Reactive Theming (§3.1–3.3), Phase 4 Accessibility Auditing, Simulation, Reports, and Headless CI (§4.1–4.4), and Phase 5 Live Connect runtime inspection and live editing (§5.1–5.3) is implemented.

- **Five workspaces + Live Connect:** `Screens` (artboards, responsive breakpoints, App Shell with `RouteOutlet` and dimmed shell frame, drag/drop canvas with export-parity widget previews, Inspector, Layers, Palette/Icons/Assets/Tokens), `Flow` (screen graph & transitions), `Theme` (16 built-in themes incl. Windows 11 Light/Dark, DNA/Tokens/Widgets editor, paired Light/Dark poles, WCAG AA contrast health), `Materials` (GPU optical surface studio), `Distribute` (`cargo-ship` native & Web/PWA packaging), and **Live Connect** (3-pane runtime widget tree, scaled layout wireframe map, and live-editing inspector over WebSocket with bidirectional F12 picking and "Copy Rust" export).
- **Signal-native export & safety:** Full crate codegen (`ui.rs`, `main.rs`, `app.rs`, `slots.rs`, `assets/`, custom `.theme.toml`/`.json`, `.lumina-export-manifest.json`), Design Lint panel & export warnings, autosave & crash recovery (desktop + web), version history, custom remappable keybindings, and headless `lumina-builder audit`.
- **Remaining roadmap:** §4.5 AI Accessibility Assistant (depends on AI infrastructure in `VISION.md`), §5.3b complex nested live style editors (`MaterialConfig`, gradients, shadows, CSS Grid, 3D transforms), and Phase 6 Hot Reload & Scripting.

### Resolved Upstream Primitives

#### ~~1. Canvas zoom has no visual effect — `scale_3d` does not cascade to children (lumina)~~ ✅ RESOLVED

**Resolved:** 2026-03-20. Lumina now has `Style::subtree_scale(f32)` — a cascading paint-phase scale that transforms all descendant positions, sizes, corner radii, border widths, and hit-test bounds without affecting Taffy layout.

**Text scaling strategy:** Font size is *not* scaled by `subtree_scale` — cosmic-text shapes at the base font size so the glyph atlas stays stable during zoom (no re-shaping, no atlas exhaustion). Instead, a `text_scale` field on `PositionedText` carries the accumulated scale through the compositor, where glyph quad positions and sizes are scaled relative to the text origin. This gives smooth zoom performance with correctly sized text at any zoom level. Text is slightly soft when zoomed (GPU-stretched glyph textures) but correctly laid out within containers.

**Builder integration:** Replace `Style::scale_uniform(zoom)` on the canvas surface with `.subtree_scale(zoom)`. The existing `apply_zoom_at()` math, `on_magnify`/`on_scroll` handlers, and zoom signals work unchanged.

---

## Phase 1: Core Builder Infrastructure ✅

The minimum to load, edit, and export a UI design. Complete across §1.1–1.21.

### 1.1 Description Format

The serializable UI tree that is the source of truth for every design.

- [x] Define `WidgetNode` enum covering 27 core lumina-ui widget types
- [x] Each variant stores the widget's configurable properties (text, colors, spacing, constraints, theme overrides)
- [x] Tree structure: nodes have ordered children, layout containers (row, column, stack, spacer) are node types
- [x] Serde JSON round-trip: `WidgetNode` <-> JSON <-> live `View` tree
- [x] Schema versioning from day one (version field in project files, migration path for format changes)
- [x] Named event bindings stored per-node (widget + event name -> action: a named event that maps to a handler, or a navigation)
- [x] Tree traversal: `find_node` / `find_node_mut` by ID, `Widget::is_container`, `Widget::default_for_type`
- [x] `PartialEq` on `Widget` / `WidgetNode` for signal change detection
- [x] **Widget naming**: optional `name: Option<String>` on `WidgetNode` — user-facing label for the tree panel, generated code identifiers, and accessibility. `display_name()` returns name if set, otherwise type name. Builder methods: `with_name()`, `with_locked()`, `with_hidden()`.
- [x] **Lock / hide flags**: `locked: bool`, `hidden: bool` on `WidgetNode` — locked widgets can't be selected or edited on canvas, hidden widgets don't render on canvas (both still export). Serde skip-if-default.
- [x] **Custom widget variant**: `Widget::Custom { type_name, properties }` — stores manifest name and configured property values as `BTreeMap<String, serde_json::Value>` (see §1.12). Canvas renders placeholder, inspector shows properties read-only.
- [x] **Tree mutation helpers**: `find_parent_of` / `find_parent_of_mut`, `remove_node`, `deep_clone` (fresh IDs), `all_ids`, `is_ancestor_of` — used by canvas operations (delete, copy/paste, wrap/unwrap)
- [x] **Missing widget variants**: the following lumina-ui widgets exist but are not yet in the `Widget` enum or palette:
  - [x] `RichLabel` — styled text with inline formatting spans (bold, italic, color, size). Unlike `Label` which is plain text, this covers any UI that mixes styles within a single text block (prices with strikethrough, inline code, etc.)
  - [x] `IconButton` — icon-only button with variant/size. Extremely common in toolbars, list item actions, close/dismiss buttons. Currently the builder has no way to represent a button without text.
  - [x] `Spinner` — animated loading indicator with optional label. Used in loading states, async operations, skeleton screens.
  - [x] `Table` — data grid with typed columns (`TableColumn`), header row, sort direction indicators. Needed for any data-heavy UI (admin panels, settings lists, log viewers).
  - [x] `TreeView` — hierarchical collapsible tree with disclosure arrows. File browsers, nested settings, org charts.
  - [x] `ListView` — scrollable list with selection state, item click handling, and optional virtualization. Chat messages, search results, notification feeds.
  - [x] `Breadcrumb` — navigation path with clickable segments and separator. File paths, wizard steps, hierarchical navigation.
  - [ ] ~~`Toast`~~ — **removed from Widget enum**. Toasts are ephemeral, event-driven notifications — not canvas widgets. They are configured as reactions to named events at the project level (see §1.17 Toast Reactions).
  - [ ] ~~`Dialog`~~ — **removed from Widget enum**. Standard confirm/alert dialogs are ephemeral, event-driven UI — not canvas widgets. Confirm dialogs are configured as confirmation guards on named events; alerts as acknowledgment reactions (see §1.18 Confirmation Guards). Custom-content modals use overlay screens (§1.14).
  - [x] `Menu` — popup menu with items, sections, separators, keyboard shortcuts. Context menus, action menus on buttons.
  - [x] `MenuBar` — horizontal menu bar with dropdown menus. App-level navigation for desktop UIs.
- [x] **Node states**: `states: BTreeMap<String, WidgetNode>` on `WidgetNode` — named visual variants that replace the node's subtree at runtime based on application state. The node itself is the default state; named states are complete alternate subtrees (e.g., "loading", "error", "empty"). Empty by default, `serde(skip_serializing_if = "BTreeMap::is_empty")`. See §1.16 for the full design.
- [x] **Repeater binding**: `repeater: RepeaterBinding` on container nodes — marks the container as iterating over a named collection (see §1.13). `serde(skip_serializing_if)` when unset.
- [x] **Property binding**: `PropertyValue` enum — `Static(value)` or `Bound(item_path)` — allows widget properties inside a repeater template to reference fields on the loop variable (e.g., `item.name`, `item.value`)

#### Screens & Navigation

A project contains one or more **screens** — each screen is a named `WidgetNode` root representing a distinct page/view of the app (Login, Dashboard, Settings, etc.). The project's source of truth is `Vec<Screen>`, not a single root.

- [x] `Screen` struct: `name: String`, `root: WidgetNode`, `is_start: bool` (which screen shows on app launch)
- [x] Project holds `Vec<Screen>` instead of a single `root: WidgetNode` (schema version bumped to 2)
- [x] `EventAction` enum: `Handler { name }` | `NavigateTo { screen }` — replaces plain string event values
- [x] `NavMode` enum on `NavigateTo`, named by effect on the back history: `Push` (default — adds to history, gains a Back path) | `Replace` (swaps the current page, history depth unchanged) | `Reset` (clears history so this becomes the only screen — tab/section switches). Field added as `NavigateTo { screen, mode: NavMode, transition: Option<NavTransitionKind> }` with `#[serde(default, skip_serializing_if = ...)]` so existing v2 projects deserialize cleanly and re-serialize byte-stable. Maps onto `lumina-ui`'s `NavPath` operations (`push` / `replace_top` / `set_root`, and `*_with_transition` when same-pair bindings disagree). Inspector `select` controls for Target Screen, Mode, and Transition are live in `inspector.rs` and `flow_view.rs`.
- [x] `NavTransitionKind` (`SlidePush` | `Fade` | `None`) on `Project::default_transition` and per-binding `NavigateTo::transition`, lowering cleanly to `.transition(...)`, `.transition_for(...)`, or `*_with_transition` in `export/codegen.rs`, plus `Screen::flow_position` and the visual `WorkspaceMode::Flow` graph (`src/flow_view.rs`).
- [x] `EventAction::NavigateBack` — pops the navigation stack (lowers to `state.nav.back()`, guard-aware, not raw `pop()`). Lets a widget event wire a Back action, not just app-drawn chrome. One variant + an inspector entry; lands with the event-wiring inspector work. (Decided in `docs/completed/export-navigation-codegen.md`.)
- [x] `Project::rename_screen()` updates all `NavigateTo` references across the project
- [x] `Project::broken_nav_refs()` detects references to non-existent screens
- [x] `Project::start_screen()` / `start_screen_mut()` with fallback to first screen
- [x] Shared layouts (e.g., a persistent nav bar across screens) via a designated shared layout **Shell screen** (`Screen::is_shell`, `Screen::use_shell`) and `Widget::RouteOutlet` slot that wraps `NavigationStack` in Live Preview and Export without remounting shell chrome across route transitions. Reusable component instances (`ComponentDef` / `ComponentInstance`, see `VISION.md`) remain a separate future feature.

#### Overlay Screens

Screens can be **presented as overlays** — layered on top of the current screen rather than replacing it. This covers modals with custom content, bottom sheets, drawers, and full-screen overlays with translucent backdrops. See §1.14 for the full design.

- [x] `ScreenPresentation` enum on `Screen`: `Replace` (default — full page navigation), `Modal` (centered overlay with backdrop), `Sheet` (bottom sheet sliding up), `Drawer { edge: DrawerEdgeKind, size }` (side panel sliding in — `DrawerEdgeKind` maps 1:1 to lumina-ui's *logical* `DrawerEdge` `Leading`/`Trailing`/`Top`/`Bottom`, resolved LTR to a physical `Edge`, not a physical `Edge` directly), `Fullscreen` (full-screen overlay with translucent backdrop)
- [x] `EventAction::PresentOverlay { screen, presentation }` — presents the target screen as an overlay. If the screen has a `ScreenPresentation` set, that's used as default; the action can override it.
- [x] `EventAction::DismissOverlay` — dismisses the topmost overlay, returning to the underlying screen
- [x] `Screen::dismiss_on_backdrop: Option<bool>` (defaults per style: true for Modal/Sheet/Drawer, false for Fullscreen) — whether tapping the backdrop auto-dismisses
- [x] `Project::overlay_refs()` — finds all `PresentOverlay` references across the project, analogous to `broken_nav_refs()` for navigation

### 1.2 Canvas

The central workspace where widgets are placed and arranged.

- [x] Pannable, zoomable surface (scroll + pinch/cmd-scroll) with custom zoom — zoom input handling and visual zoom via `Style::subtree_scale()` complete
- [x] Render the live `View` tree from the description format — not a proxy representation, the actual Lumina views
- [x] Selection: click to select, shift-click for multi-select
- [x] Theme-aware canvas background and label text color (readable in all scheme variants)
- [x] **Renders the active screen's widget tree** — switching screens in the screen list swaps the canvas content
- [x] **Marquee selection**: pointer-drag on canvas background draws a selection rectangle (semi-transparent blue overlay). Tracks `on_pointer_down`/`on_pointer_move`/`on_pointer_up` on the viewport with `buttons_down` tracking. Shift+drag preserves existing selection. `MarqueeState` stores start/current/active/additive. Node-bounds hit-testing deferred until `ViewTree::get_bounds()` is wired into canvas (currently visual-only).
- [x] **Selection handles**: four corner handles (6px blue squares, pointer-events-none) at selection boundary when a single widget is selected. Visual-only — constraint editing is done in the inspector. Snap guides deferred to future iteration.
- [x] **Drag to reorder/reparent**: each `render_node()` wrapper has `View::draggable()` with `CanvasDragPayload`. Containers are `drop_zone()` accepting both `CanvasDragPayload` and `PaletteDragPayload`. Drop handler removes from source, inserts into target. Ancestry check prevents dropping into descendants. Locked nodes not draggable. Click-to-select works alongside drag (drag threshold suppresses click).
- [x] **Drop zone highlighting**: `highlight_style()` with themed border + tinted background. Palette items draggable with `PaletteDragPayload` — drag onto canvas containers to create new widgets.

> **No freeform positioning.** Unlike Figma, dragging on the canvas does not apply pixel offsets. Lumina uses flexbox-style layout — widget position is determined by container type (VStack/HStack/ZStack), child order, and spacing. Drag operations modify tree structure (reorder, reparent), not coordinates. This is intentional: freeform positioning produces designs that break at different window sizes. Position adjustments are made via margin/padding in the inspector.
- [x] **Zoom to fit** (Cmd+0): resets zoom to 1.0 and pan to origin. Shortcut wired + View menu enabled.
- [x] **Zoom to selection** (Cmd+1): resets zoom to 1.0 when selection exists (no-op if empty).
- [x] **Delete selected widgets** (Backspace/Delete): remove selected nodes from the document tree — skips locked nodes, clears selection
- [x] **Copy / paste / duplicate** (Cmd+C/V/D): internal clipboard with `deep_clone()` for fresh IDs — paste into selected container or root, duplicate inserts as adjacent sibling
- [x] **Wrap in container** (Cmd+G): wrap selected widget(s) in a new VStack — **unwrap** (Cmd+Shift+G) replaces the container with its children
- [x] **Hidden nodes**: skip rendering on canvas (still present in description for export)
- [x] **Style overrides on canvas**: NodeStyle fields (corner_radius, border, background, opacity, flex_grow) applied visually to rendered widgets
- [x] **Pan uses layout positioning**: absolute left/top so click targets move with panned content
- [x] **App theme for canvas content**: `render_widget()` accepts `&dyn Theme` and passes it to every widget via `.theme()`. `AppTheme` enum (`Frosted`, `Obsidian`, `HighContrast`) on `Project`, resolved to concrete theme via `resolve_app_theme()`. Canvas background also uses the app theme. Theme picker select in the status bar.
- [x] **App theme hot-switch**: changing the app theme in the status bar select updates `project.app_theme` via signal, which triggers canvas rebuild with the new theme immediately
- [x] **Zoom toward cursor**: zoom anchors on the pointer position so the point under the cursor stays fixed. `apply_zoom_at()` adjusts pan via `new_pan = cursor * (1 - ratio) + pan * ratio`. Cursor tracked in viewport-local coordinates via `cursor_local` signal updated on `on_pointer_move`.
- [x] **Trackpad pinch-to-zoom**: `on_magnify` handler receives `MagnifyEvent` from lumina (winit `PinchGesture`). Incremental delta applied as `factor = 1.0 + delta`, snap on `GesturePhase::Ended`.
- [x] **Proportional scroll-zoom factor**: trackpad (`precise=true`) scales by `1.0 - delta_y * 0.004` for smooth proportional zoom; mouse wheel uses discrete 5% steps.
- [x] **Zoom step snapping**: `snap_zoom()` snaps to round levels (10%, 25%, 50%, 75%, 100%, 150%, 200%, 300%, 400%, 500%) within 2% threshold. Applied on discrete mouse wheel and magnify gesture end, not during continuous trackpad input.
- [x] **Empty container placeholders**: editor-only visual affordances for containers with no children. Empty stacks (VStack, HStack, ZStack) and chrome containers (Toolbar, StatusBar) collapse to 0×0 under flexbox layout, making them invisible and impossible to interact with. The canvas renders placeholder representations so users can see, select, and drag content into empty containers.
  - [x] **Minimum editor size**: empty containers render with a minimum bounding box (44×44pt) on canvas, even though the runtime container would be zero-sized. Purely a design-time affordance — does not affect the description format or exported code.
  - [x] **Placeholder visual**: dashed border outline (via `StrokePattern::dashed`) with the container type label centered inside. Subdued, editor-chrome style that clearly reads as scaffolding rather than designed content.
  - [x] **Enlarged drop hit area**: the placeholder's `width_fill()` + `min_width/min_height(44)` ensures the drop zone is always a generous target. Active drop target highlights with the standard drop zone style.
  - [x] **Disappears when filled**: `render_node()` checks `children.is_empty()` — as soon as a child is added (via palette drag, paste, or click-to-add), the placeholder is replaced by the real child layout. The placeholder reappears if all children are removed.

  > **Canvas overlay, not description-level.** These placeholders are rendered by the canvas `render_node()` path when `children.is_empty()` on a container widget. They do not exist in the description format, are not serialized, and do not appear in exported code. The description format remains a faithful representation of the user's design — the canvas is an editing environment, not a pixel-accurate preview.

### 1.3 Inspector

Typed property editing for the selected widget.

- [x] Typed editors for all 27 widget types: `text_input` for strings, `number_input` for numbers, `select` for enums, `checkbox` for booleans
- [x] Per-selection `EditorCache` — persistent `TextFieldState`, `Signal<f32>`, `Signal<Option<usize>>`, `Signal<bool>` across rebuilds, invalidated on selection change
- [x] Built as a `scroll_view` containing `panel` sections with `vstack` form layouts
- [x] Changes write back to the description format and the canvas updates in real time
- [x] Read-only events display
- [x] `slider` + `number_input` paired rows for ranges (opacity, corner radius, border width, flex grow) — unique keys per slider, values update live
- [x] `color_picker` for color properties (background, border_color, text_color)
- [x] **Widget name editor**: `text_input` at the top of the inspector with live `on_change` updates — drives tree panel label, generated code identifiers, and accessibility labels
- [x] **Event wiring section**: lists bound events with remove button, shows add buttons for available unbound events per widget type (on_click, on_change, on_submit per widget). Events default to Message type.
- [x] **Style override section**: slider+number_input rows for opacity, corner_radius, border_width, flex_grow; number_input for font_size; checkbox for disabled — values write to NodeStyle and render live on canvas
- [x] **Full theme override section**: per-widget style overrides for all 23 NodeStyle fields organized into subsections (Dimensions, Spacing, Flex, Visual, Text, Alignment, Interaction). Editor types: dimension (Auto/Px/% select + number input), edges (uniform/individual), color (color_picker + clear), enum select (`select_items` with per-item `on_select` — no index mapping). Canvas `apply_node_style` renders all fields. Uses lumina's `Dimension`/`AlignItems`/`JustifyContent` directly via `serde` feature gate.

### 1.4 Palette

Widget catalog sidebar.

- [x] Categorized widget list (Layout, Containers, Input, Display, Chrome) — 27 core types
- [x] Expand palette with remaining lumina-ui widgets (Layout, Containers, Input, Display, Chrome, Data, Navigation, Feedback, Compound) — target 38 types total (see §1.1 missing widget variants)
- [x] `text_input` search/filter bar
- [x] Click to add widget to selected container or document root
- [x] Collapsible categories with expand/collapse disclosure chevrons — click to toggle, all expanded by default, auto-expanded during search
- [x] `draggable()` items — drag from palette onto canvas to instantiate with default properties. Click uses `on_click` (pointer up), drag uses `draggable()` with `PaletteDragPayload` — no overlap thanks to drag threshold suppressing `on_click`.
- [x] `tooltip` preview on hover with widget description — delay-grouped for fast browsing between items

### 1.5 Export / Code Generation

Template-based Rust code generation.

> **Navigation and presentation are lumina-ui primitives, not generated code.** The exported app uses `NavigationStack<Screen>` for page history and the `.sheet()/.drawer()/.fullscreen_cover()/.modal()` presentation modifiers for overlays — both defined in lumina-ui (`../lumina-ui/docs/completed/NAVIGATION_PLAN.md`). The builder generates *calls* into these primitives and never synthesizes a stack, backdrop, transition, or dismiss-gesture implementation itself. This is the same rule as everywhere else: a behavior every lumina-ui app needs belongs in the engine, not special-cased in builder output. The detailed navigation-core codegen design — route enum, screen dispatch, `EventAction` lowering, and the `app.rs`/`main.rs` scaffold — is in `docs/completed/export-navigation-codegen.md`.

- [x] Generate `ui.rs`:
  - A `Screen` enum (the route type) with one variant per screen in the project
  - A top-level `view(state: &AppState) -> View` that returns a `NavigationStack::new(&state.nav).destination(|route, _scope| …).build()` — the destination closure is `Fn(&Screen, &EntryScope) -> View` (the builder's screens are stateless, so the `EntryScope` is ignored, hence `_scope`); it matches the route and dispatches to per-screen view functions — with one presentation modifier chained per overlay screen
  - A per-screen `{name}_view(state: &AppState) -> View` function for each screen, constructing its widget tree
  - Event lowering inside each `{name}_view`: every wired event lowers in place — navigation to a direct `state.nav.push`/`replace_top`/`set_root` call (per `NavMode`) or `nav.back()`; a named event to a call to its user-owned handler `crate::app::{handler}(&state)`; overlay present/dismiss to a direct `state.<screen>_visible.set(..)`. There is **no `Message` enum and no `update()` reducer** — the generated code is signal-native, like every lumina-ui app (handlers mutate signals; the view rebuilds reactively). See `docs/completed/export-navigation-codegen.md` and `../lumina-ui/examples/navigation_demo.rs`.
- [x] Generate `app.rs` (first export only): scaffold with `AppState` holding `nav: NavPath<Screen>` initialized to the start screen and one `Signal<bool>` visibility cell per overlay-presentable screen (the presentation primitive + overlay z-ordering own stacking — no manual `overlay_stack: Vec<Screen>`), plus a stub `pub fn {handler}(state: &AppState)` per named event for the user to fill in (mutating signals). **No `update()` and no dispatch** — navigation and overlay present/dismiss are wired directly at the widget closures (`nav.push`/`replace_top`/`set_root` per `NavMode`; `nav.back()`; `state.<s>_visible.set(true/false)`); a handler can also call `state.nav.*()` for logic-driven navigation. The generated `main.rs` wires Escape→`nav.system_back()` **explicitly** (it is *not* automatic: `NavigationStack` owns the back gesture/animation, the app owns the key binding).
- [x] **Widget-tree, style, and typography export**: each `{name}_view` emits its real `WidgetNode` tree as the builder calls the canvas makes, with `NodeStyle` overrides as `.with_style(..)` and a node's `text_tier` as `.tier(TextTier::..)` (labels) or the resolved `text_style` size and weight (controls). All 37 `Widget` variants lower; gaps resolve back to the named `Space` step that produced them. Stateful widgets keep their value in a generated `UiState` (the reactions design's struct, brought forward), and generated `main.rs` installs the project's `AppTheme` so tiers and steps resolve as the canvas showed them. Deferred with their own slices: images, icons, custom widgets (labelled placeholders today), repeaters, and theme-token colors. See `docs/completed/export-widget-tree-codegen.md`.
- [x] On re-export: regenerate `ui.rs` and `main.rs`, detect new/removed named events and screens, and **report** the `app.rs` changes needed (add/remove handler fns, stale start-screen seed) — never edit user code
- [x] **Custom widget export**: manifested widgets export as builder-pattern calls with configured properties; slots export as `slots::name(state)` calls to a user-owned `slots.rs` (see §1.12)
- [x] **Repeater export**: containers with `RepeaterBinding` export as `for` loops over the bound collection. Bound properties resolve to `item.field` expressions. Named events inside repeaters pass the item identity to their handler (see §1.13)
- [x] **Node state export**: nodes with states export as `match` expressions on a generated state enum (`pub enum <Node>State` with `Default` first) driven by `Signal<<Node>State>` in `UiState`. Each state variant renders the alternate subtree designed for that state; user handlers transition states via `state.ui.<node>_state.set(..)`, and re-export diffs report added/removed/changed state enums (see §1.16).
- [x] **Reaction export (toasts, guards, shortcuts)**: a named event with a reaction lowers to a generated per-event wrapper `fire_<event>` that composes the reaction around the handler call, so it fires everywhere the event is wired. Reaction state (guard visibility signals, the toast host) lives in a **generated** `UiState` embedded in `AppState` as `state.ui` — *not* a `ToastManager`/`DialogManager` in user-owned `app.rs`. See §1.17/§1.18/§1.19 and `docs/completed/export-reactions-codegen.md`.
  - Toast: the wrapper calls `state.ui.toasts.show(..)` after the handler via `lumina-ui`'s `ToastHost` primitive
  - Confirmation guard: the wrapper opens a declarative `.modal(&state.ui.<event>_guard, || confirm_dialog(..))`; confirm runs the handler, cancel does nothing (presentation is declarative — no interceptor)
  - Keyboard shortcut: each combo lowers to one `.shortcut(..)` call in `main.rs` routing through `fire_<event>`, so it inherits the event's guard/toast for free
- [x] **Tooltip export**: widgets with tooltips export wrapped in `Tooltip::new("text")` with optional `.shortcut("⌘S")` and non-default `.placement(Alignment::…)` (see §1.20)
- [x] **Validation export**: input widgets with validation rules export with `.validation(state.ui.validation.result(…))`, `.on_change`/`.on_blur` trigger wiring, `ValidationState` in `UiState`, per-field `FieldRule` helpers, and screen-level `validate_<screen>()` (see §1.21)
- [x] Generated code must be idiomatic, readable, and `cargo fmt`-clean
- [x] `include_bytes!` embedding for project assets

### 1.6 Workspace Shell

The top-level application layout.

- [x] `split_view` layout: palette (left) | canvas (center) | inspector (right) — nested splits, collapsible dividers
- [x] `menu_bar` with File (new, open, save, export), Edit (undo, redo), View (zoom, theme switching) — full keyboard navigation via lumina-ui's armed-mode hover switching
- [x] `status_bar` with selection count and zoom %
- [x] Sample design document for initial content
- [x] **Toolbar**: lumina-ui `toolbar()` widget with tool-mode toggles (Selection/Hand with active highlight, V/H shortcuts), zoom controls (in/out/fit/selection using WidgetIcons), and alignment/distribution tools (8 custom SVG icons, disabled when selection is not in a flow container). Custom cursor, hand, and alignment SVGs in `src/icons/`. `ToolMode` enum on `CanvasState` — persistent pan mode coexists with Space-to-pan (temporary override). Remaining: theme switcher, export button (blocked on respective features)
- [x] **Screen list**: panel above the palette showing all screens — click to switch active screen, add-screen button, start screen indicator (primary-colored dot + "start" text hint for screen readers). Workspace uses `Signal<Project>` + `Signal<usize>` shared across canvas/inspector/palette.
- [x] **Screen list enhancements**: right-click context menu (Rename, Duplicate, Set as Start Screen, Move Up / Move Down, Delete), drag to reorder (via `ScreenDragPayload` + drop_zone on each row), inline rename via text_input with Enter-to-commit / Escape-to-cancel / blur-to-commit. All operations go through new undoable Workspace methods (`add_screen`, `rename_screen`, `duplicate_screen`, `delete_screen` with last-screen guard + start-screen promotion, `move_screen`, `set_start_screen`) that keep `active_screen` pointed at the same logical screen through reorders and deletes.
- [x] **Widget tree panel** ("Layers"): hierarchical `tree_view` of the active screen's widget tree — click to select, eye icon to toggle visibility, lock icon to prevent edits, shows widget name (or type if unnamed). Uses lumina-ui `tree_view` with `trailing_actions` for eye/lock toggles, 17 custom SVG type icons via `EmbeddedIconSet`, pinned header above scrolling content. Remaining: drag to reorder/reparent, double-click to rename
- [x] **Context menus** (canvas): right-click on canvas nodes — Cut, Copy, Paste, Duplicate, Delete, Wrap in Container (HStack/VStack/ZStack/Panel), Unwrap, Lock/Unlock, Hide/Show. Right-click on empty canvas — Paste. Single shared ContextMenuRegistration with per-item `.action()` callbacks and stable menu IDs for hover state.
- [x] **Context menus** (tree panel): right-click on any layer row — shares the canvas menu's edit actions plus **Rename…** (inline text_input in-row, commits on Enter or blur, cancels on Escape) and a **Move to Screen** submenu listing every other screen. Required adding `on_context_menu` as an upstream primitive on `lumina_ui::widgets::tree_view` (previously missing — row-level callbacks weren't exposed) with its own unit tests. New `CanvasState::rename_node` and `CanvasState::move_node_to_screen` methods back the corresponding menu items and are individually tested.
- [x] **Alignment & distribution tools**: toolbar icon buttons for align left/center/right/top/middle/bottom and distribute horizontal/vertical (shown contextually when the selection is alignable). `AlignAction` enum resolves to `align_items` or `justify_content` on the parent container based on axis (HStack vs VStack). Undoable. 8 custom Lucide-style SVGs. Keyboard shortcuts: Cmd+Alt+← / → / ↑ / ↓ for align left/right/top/bottom, Cmd+Alt+C for center horizontal (moved off Cmd+Alt+H to avoid macOS Hide Others), Cmd+Alt+M for center vertical ("middle"). `align_selected` guards against non-flow parents internally so both the toolbar and the shortcut are safe without caller-side gating.
- [x] **Undo/redo**: snapshot-based `UndoStack` (200-level depth, `Rc<RefCell>` shared across components) — every project mutation snapshots before applying. Cmd+Z / Cmd+Shift+Z wired as app shortcuts and Edit menu items with dynamic enable/disable. Canvas, palette, inspector, screen management, and tree panel operations all undoable.
- [x] **Keyboard shortcuts for editing** (partial): Delete/Backspace (delete), Cmd+X/C/V/D (cut/copy/paste/duplicate), Cmd+G/Shift+Cmd+G (wrap/unwrap)
- [x] **Keyboard shortcuts for editing** (zoom): Cmd+0 (zoom to fit), Cmd+1 (zoom to selection)
- Arrow-key widget-tree navigation (previous/next sibling, select parent) belongs in the layers panel's `tree_view` focus handling, not as global editing shortcuts — struck from this list. The original "nudge in tree order" item was pixel-canvas muscle memory that doesn't map onto a constraint-layout tool; sibling reorder is a drag gesture in the layers panel (see above).
- [x] **Search in project**: Cmd+F opens a floating search palette anchored near the top of the main area. Live-filters widgets across every screen by display name, widget type, and embedded text content (`Widget::searchable_text` covers all text-bearing variants). Results show display name plus a subtitle of `type • screen • snippet`, are clickable (jumps to the right screen, selects the widget, zooms to selection, closes the palette), and cap at 50 visible rows with an overflow hint. Enter picks the first hit, Escape dismisses.
- [x] **Welcome screen**: shown on launch — quick start (New / Open / Sample) and recent projects list. Modal overlay; dismissable via Escape or "Continue without a project". Re-summonable via File > Welcome. Recent projects also exposed via File > Open Recent submenu.
- [x] **Project save/load**: JSON serialization of the full description tree + metadata via `.lumina` files. Atomic writes (staged temp file + rename), File menu wired (New / Open / Save / Save As) with Cmd+N/O/S/Shift+S shortcuts. Dirty state tracked by comparing current project to last-saved snapshot; surfaces in window title and status bar. Confirm-discard guards on destructive actions. Recent projects bookkeeping. **Note**: template picker for "New Project" not yet implemented (templates are a Phase 1.7 follow-up).
- [x] **Version history**: persistent timestamped snapshots stored in a sidecar `<project>.lumina.history/` directory next to the file. Written automatically on every save, capped at 50 entries per project, copied along on Save As. Browse / restore via File > Version History dialog with metadata details (project name, screen count, widget count, snapshot size). Restore is undoable.

### 1.7 User Preferences

Persistent settings that survive across sessions. The builder should feel like yours after the first launch.

#### Storage

- [x] Platform-appropriate config directory via `dirs` crate (macOS / Linux XDG / Windows)
- [x] `settings.json` — human-readable, manually editable as a fallback
- [x] Schema-versioned from day one (same migration strategy as the description format)
- [x] Defaults baked into the binary — missing keys resolve to defaults, not errors

#### Appearance

- [x] **Theme scheme**: Light, Dark, True Black, High Contrast, or System (follows OS preference)
- [x] **Size preset**: Compact, Default, Large, Extra Large
- [x] Changes apply instantly via signal propagation — no restart required
- [x] **Accent color override**: UI and settings wired (toggle + hex input); contrast checks against surface levels not yet enforced
- [x] **Canvas background**: ThemeDefault / SystemWindow / Custom hex — setting and UI complete

#### Projects

- [x] **Default save directory**: where new projects are created (cross-platform via `dirs::document_dir` → `home_dir` → `.` fallback chain, defaults to `Documents/Lumina Projects`)
- [x] **Recent projects list**: ordered by last-opened timestamp, capped at 10. Updated on save and open. Surfaced in the welcome screen's right column and in `File > Open Recent`. Stored in `settings.json`. Self-heals — entries that 404 when clicked are dropped from the list.
- [x] **Auto-save & crash recovery**: on by default, 5s settle debounce with configurable periodic cap (default 60s, range 10–600s) in Preferences > Projects; on desktop writes validated atomic JSON drafts into `<data_local_dir>/lumina-builder/recovery/` with OS file locks (`File::try_lock`) covering both saved and untitled projects without polluting user folders or overwriting `.lumina` files; on web (`wasm32`) persists drafts and settings in browser `localStorage` with `sessionStorage` reload-handoff, `pagehide` cleanup, and multi-tab heartbeat exclusion; surfaces a startup Recovery dialog (and `File > Recover Unsaved Work…` plus open-time detection for matching saved files)
- [x] **Project templates**: remember the last-used built-in theme and canvas size for new projects (`ProjectSettings::remember_project_template` + `last_project_template`)

#### Editor

- [x] **Grid**: visible toggle and configurable spacing (default 8px) — setting and UI complete
- [x] **Snap to grid**: on by default — setting and UI complete; hold-modifier bypass not yet wired to canvas
- [x] **Rulers**: visible toggle — setting and UI complete
- [x] **Default zoom**: 100% — setting and UI complete; per-project memory not yet implemented
- [x] **Pan inertia**: on/off — setting and UI complete

#### Keyboard Shortcuts

- [x] Rebindable shortcuts stored in `keybindings.json` alongside `settings.json` (and browser `localStorage` on web) — see [`../completed/custom-keybindings.md`](../completed/custom-keybindings.md)
- [x] Ship sensible defaults that match common design tools (Figma/Sketch muscle memory where possible)
- [x] Conflict detection: warn if a new binding collides with an existing one (with Swap/Cancel, OS-reserved denial, text-editing shadow warning, and modifier-subset hints)

#### Preferences UI

- [x] Accessible via menu bar (Edit > Preferences) and Cmd+,
- [x] Modal dialog with fixed sidebar categories: Appearance, Projects, Editor (scrollable content, density-scaled)
- [x] Save/Cancel buttons with snapshot-on-open revert; "Reset all to defaults" button
- [x] Keyboard navigation (arrow keys) and accessibility (Role::Dialog, Tab, TabPanel, Navigation)
- [x] Per-field "Reset to default" buttons (shown inline whenever a preference differs from its factory default)
- [x] Interactive shortcut customization modal (Help > Keyboard Shortcuts… / Cmd+/, `src/keyboard_directory.rs`, reading/writing the live `ActionRegistry`)

### 1.8 Design Linting

Real-time design quality feedback that catches common mistakes as users build — not after the fact. Amateur UI designers won't read WCAG guidelines, so the builder should gently surface problems the moment they appear.

#### Contrast Checker

- Compute contrast ratios for every text/background pair in the widget tree using the [WCAG 2.1 relative luminance formula](https://www.w3.org/TR/WCAG21/#dfn-relative-luminance)
- Classify results against WCAG AA (4.5:1 body text, 3:1 large text / UI components) and AAA (7:1 / 4.5:1)
- **Inline warnings in the color picker**: when the user picks a foreground color, show the computed contrast ratio against the current background in real time, with a pass/fail badge — green check for AA+, amber warning for AA-fail, red for below 3:1
- **Canvas warning badges**: small amber triangle icon on any widget whose text fails AA contrast — unobtrusive but visible, click to see details
- Check both light and dark theme variants simultaneously — a palette that works in dark mode may fail in light mode

#### Theme Health

- When editing themes (Phase 3), show a **theme health card**: a summary of how many token combinations pass/fail contrast across all surface levels
- Flag problematic pairings: e.g., "`text-secondary` on `surface-3` fails AA at 3.8:1 — consider darkening `text-secondary` or lightening `surface-3`"
- Provide a one-click "fix" that suggests the nearest color adjustment to reach the threshold
- Score the theme overall: "14/16 pairings pass AA, 10/16 pass AAA"

#### Layout Warnings

- Flag text that will be clipped or truncated based on container constraints and font metrics
- Warn when interactive elements are smaller than the minimum touch target (44x44pt mobile, 24x24px desktop)
- Detect overlapping widgets that may obscure content

#### Readability Hints

- Warn when body text is below 11px or above 24px (outside typical readable range)
- Flag line lengths exceeding ~80 characters (measure width / font size) — long lines are hard to read
- Suggest spacing improvements when text is crammed against container edges (padding < 4px)

#### Lint Panel

- Dedicated **Design Lint** panel in the workspace (collapsible, like a compiler warnings panel)
- Each issue shows: severity (error/warning/info), affected widget, description, and a "Fix" or "Show me" action
- "Show me" navigates the canvas to the affected widget and selects it
- Filter by severity, category (contrast, layout, readability), or widget
- Issues update live as the user edits — no manual "run lint" step
- Option to suppress individual warnings per widget (with a "suppressed" count in the panel header)

#### Export Gate

- Before export, show a summary of unresolved lint issues
- Errors (e.g., text completely unreadable at 1.2:1 contrast) block export with a clear explanation
- Warnings are shown but don't block — the user can proceed with acknowledgment
- Export report includes a lint summary section so stakeholders can see the design quality status

### 1.9 Build & Distribute

Package exported projects into distributable artifacts without leaving the builder.

This phase integrates [cargo-ship](../cargo-ship) (`cargo_ship` crate) as a library dependency. cargo-ship is a framework-agnostic Rust packaging tool that handles the full compile -> icons -> bundle -> sign -> package pipeline. The builder wraps its programmatic API to provide a GUI-driven distribution workflow.

> The as-built design — the on-disk crate scaffold export has to write first, the eight primitives cargo-ship and lumina are missing (streamed and cancellable subprocesses, binary-vs-display name, optional icons, host preflight, the web pipeline, Linux config mapping, reveal-in-file-manager), the threading model, and the sequencing against widget-tree codegen — is in [`../completed/build-and-distribute.md`](../completed/build-and-distribute.md). Where the sketch below differs, that document is canonical.

#### Dependency

```toml
# In lumina-builder's Cargo.toml
[dependencies]
cargo-ship = { path = "../cargo-ship" }
```

#### Integration Architecture

```
Builder project state          cargo-ship library API
---------------------          ----------------------
app name, version        -->   ShipConfig (constructed in code, no Ship.toml needed)
icon from asset manager  -->   IconConfig.source
target platform checkboxes --> Platform enum
                               |
                               v
                         ShipPipeline::new(config)
                           .project_dir(exported_project_path)
                           .on_progress(|event| update_builder_ui(event))
                           .run(platform)
                               |
                               v
                         Vec<PackageOutput> { path, format, platform, size_bytes }
                               |
                               v
                         Builder shows "Done! MyApp.dmg (42 MB)" with Open / Reveal actions
```

#### Distribute Panel

- **Target selector**: `checkbox` per platform (macOS, Windows, Linux, Web) — disabled targets show what's missing
- **Platform options**: `toggle` for macOS universal binary, `select` for Linux format (deb/AppImage), Windows installer type (NSIS/MSI)
- **Signing section**: `text_input` fields for signing identity, Apple ID, certificate path — values stored in project settings
- **Hooks section**: optional pre/post-build scripts (exposes cargo-ship's `[hooks]` config through the UI)
- **Build button**: `button` (Primary) triggers `ShipPipeline::run()`, shows progress

#### Progress UI

- **Stage `progress_bar`**: driven by `PipelineEvent::StageStarted` / `StageCompleted` — shows "Compiling... -> Generating icons... -> Bundling... -> Signing... -> Packaging..."
- **Log panel**: collapsible `scroll_view` with `text_area`, streams `PipelineEvent::Output` lines
- **Hook indicators**: shows user hook names and pass/fail status via `toast` notifications
- **Error `dialog`**: on `ShipError`, shows the structured error with actionable context
- **Cancel button**: aborts the pipeline (graceful: waits for current subprocess to finish)

#### Output Actions

- **Reveal in Finder/Explorer**: open the directory containing the built artifact
- **Open**: launch the built `.app` / run the installer (macOS/Windows only)
- **Upload**: future integration point for GitHub Releases, S3, itch.io, etc.
- **Build history**: `list_view` of recent builds with timestamps, sizes, and output paths

#### Config Mapping

The builder constructs `ShipConfig` from its own project state — the user never writes TOML:

```rust
use cargo_ship::config::*;
use cargo_ship::pipeline::ShipPipeline;

fn build_for_distribution(project: &BuilderProject, platform: Platform) -> Result<()> {
    let config = ShipConfig {
        package: PackageConfig {
            name: project.name.clone(),
            version: project.version.clone(),
            identifier: Some(project.bundle_identifier()),
            description: project.description.clone(),
            authors: project.authors.clone(),
            license: project.license.clone(),
            homepage: project.homepage.clone(),
            universal_binary: project.macos_universal,
            formats: project.selected_formats(),
        },
        icons: IconConfig {
            source: project.icon_source_path(),
            ..Default::default()
        },
        macos: project.macos_config(),
        windows: project.windows_config(),
        linux: project.linux_config(),
        web: project.web_config(),
        assets: Some(AssetConfig {
            files: project.asset_globs(),
        }),
        hooks: project.hooks_config(),
    };

    let pipeline = ShipPipeline::new(config)
        .project_dir(&project.export_directory);

    // Wire progress into builder UI
    let ui_handle = ui.distribute_panel.progress_handle();
    let pipeline = pipeline.on_progress(move |event| {
        ui_handle.update(event);
    });

    let outputs = pipeline.run(platform)?;
    ui.distribute_panel.show_results(outputs);
    Ok(())
}
```

#### What cargo-ship provides vs what the builder adds

| Concern | cargo-ship | Builder |
|---|---|---|
| Compilation | `cargo build` orchestration | Triggers it, shows progress |
| Icon generation | PNG -> .icns/.ico/hicolor | Provides source PNG from asset manager |
| Bundling | cargo-packager integration | Shows format options, platform selector |
| Signing | codesign/signtool invocation | UI for credential entry, env var hints |
| Hooks | Shell execution with env vars | Optional UI for configuring hooks |
| Config | `ShipConfig` struct | Constructs programmatically from project state |
| Progress | `PipelineEvent` callback | Drives progress bar, log panel, status text |
| Errors | Structured `ShipError` enum | Shows actionable error dialogs |

#### Prerequisites

- Phase 1.5 (Export) must be complete — on-disk crate export (`Cargo.toml`, `src/`, `index.html`) shipped as Slice A of [`../completed/build-and-distribute.md`](../completed/build-and-distribute.md).
- cargo-ship Phase 8 (Library API) and all builder primitives (streamed output, cancellation, binary-vs-display name, optional icons, Linux config mapping, and Web/PWA packaging) shipped in [`../completed/build-and-distribute.md`](../completed/build-and-distribute.md) §3.

### 1.10 Artboards & Device Framing ✅

Design within realistic device constraints. The canvas is infinite, but real UIs ship at specific dimensions — artboards make layout decisions visible at the sizes that matter.

#### Artboard Concept

- [x] Fixed-size artboard frame on the canvas representing a target viewport (`width × height` in logical points)
- [x] Root widget tree lays out within artboard bounds — flex, min/max constraints, and overflow resolve against artboard dimensions
- [x] Visible artboard frame with header (artboard name, dimensions, active `SizeClass` pill), subtle border, and optional device bezel chrome (`show_bezel`)
- [x] Configurable canvas pasteboard background outside the artboard (§1.7)

#### Device Presets

- [x] Quick size buttons (**Desktop** `880×620`, **Wide** `1280×800`, **Mobile** `390×844`) plus categorized device presets (`DEVICE_PRESETS`):
  - **Phone**: Mobile (`390×844`), iPhone 16 (`393×852`), iPhone 16 Pro Max (`440×956`), Pixel 9 (`412×924`), Galaxy S25 (`360×780`)
  - **Tablet**: Pixel Tablet (`800×1280`), iPad (`820×1180`), iPad Pro 13″ (`1032×1376`)
  - **Desktop**: Desktop (`880×620`), Wide (`1280×800`), 1366×768, MacBook Air 13″ (`1470×956`), 1920×1080, 2560×1440
  - **Custom**: user-entered name + dimensions persisted per project (`Project::custom_presets`)

#### Orientation & Resize

- [x] Orientation flip (`Portrait ↔ Landscape`, swaps width ↔ height) in Inspector, View menu, Preview HUD, and `Cmd+Shift+R`
- [x] Drag artboard right/bottom edges and bottom-right corner on canvas to resize freeform — snaps within 8px to device presets and project breakpoint thresholds with a live snap-guide pill
- [x] Current artboard dimensions and active `SizeClass` shown in the status bar alongside zoom % (clickable to cycle presets)
- [x] Keyboard shortcut to cycle through presets (`Shift+R`)

#### Multiple Artboards

- [x] Projects support multiple named artboards side by side (`Project::artboards`) rendering the active screen simultaneously at each artboard's own dimensions and `SizeClass`
- [x] Artboards manager in Inspector: list/focus artboards, add from presets (`+ Mobile`, `+ Tablet`, `+ Wide`), duplicate, remove, configure horizontal `artboard_gap`, or drag artboard headers to free-position with one-click Auto-Arrange

#### Responsive Breakpoints

- [x] Project-level `ProjectBreakpoints` (`compact` / `expanded` thresholds, default `600 / 1024` logical px) aligned with `lumina_ui::SizeClass` (`Compact`, `Regular`, `Expanded`)
- [x] Per-node sparse `ResponsiveOverride` (`WidgetNode::responsive`) covering visibility (`hidden`), layout axis (`VStack` ↔ `HStack`, `SplitView`/`Divider` orientation), `gap`, `split_ratio`, and all 23 `NodeStyle` fields, with a segmented `All | Compact | Regular | Expanded` scope bar in the Inspector and override badges in the Layers tree
- [x] Each canvas artboard and Live Preview viewport resolves its own `SizeClass` live (Preview HUD includes quick viewport preset buttons and orientation flip)
- [x] Rust export emits `.breakpoints(compact, expanded)` (when non-default), `.min_size(w, h)` (when configured), and rustfmt-clean `width_class()` / `SizeClass` expressions without duplicating child subtrees

#### Inspector Integration

- [x] Artboard settings, multi-artboard manager, and project breakpoints editable in the Inspector when no widget is selected (plus View menu actions)
- [x] **Fit Content** button shrink-wraps/expands the active artboard height to match laid-out content

#### Interactions with Other Phases

- **§1.5 Export**: Start screen dimensions emit `.size(w, h)`, optional `Project::min_window_size` emits `.min_size(w, h)`, and custom `Project::breakpoints` emit `.breakpoints(compact, expanded)`
- **§1.8 Design Linting**: touch target validation (44×44pt) activates when artboard category is phone/tablet; desktop artboards use the 24×24px threshold *(implemented in `src/design_lint.rs`)*

### 1.11 Live Preview

Interactive prototype mode — press Play and use the design as if it were the running app. The canvas is a static design surface; live preview is where users verify that their navigation, scroll views, and event wiring actually work before exporting.

- [x] **Preview mode toggle**: toolbar button (`▶ Preview`), View menu, or `Cmd+P` switches from design mode to artboard-framed Live Preview (`src/preview.rs`). Design chrome hides; the bounded artboard centers on the stage.
- [x] **Full widget interactivity**: scroll views scroll, buttons are clickable, checkboxes/toggles flip, text/number inputs edit, sliders drag, selects/tabs/radios switch, and repeaters expand sample copies with real `lumina-ui` behavior.
- [x] **Navigation works**: clicking a widget with a `NavigateTo` event animates to the target screen inside the artboard via `NavigationStack::clip_to_bounds(true)` (using `lumina::ScreenTransition::region` clipping). A Back button or Escape pops back; current screen trail is shown in the HUD, with a Replay Transition button when launched from Flow view.
- [x] **Named events fire visually**: clicking a widget with a named `EventAction::Handler` fires any configured confirmation guard (§1.18) and toast reaction (§1.17), falling back to an info toast (`Event fired: <name>`) when unconfigured; `ToggleColorScheme` flips the preview pole in Adaptive mode.
- [x] **Keyboard shortcuts active**: project-level keyboard shortcuts (§1.19) fire their bound events in preview mode (inheriting guards and toasts), with a `Cmd+/` / HUD Shortcuts overlay.
- [x] **Tooltips visible on hover**: widgets with tooltips (§1.20) show them on hover in preview mode.
- [x] **Validation feedback**: input widgets with validation rules (§1.21) show real-time error states in preview — type invalid input and see the error message appear, plus HUD `Validate Form` and Primary submit-button validation.
- [x] **Device frame**: preview renders inside the active screen's artboard dimensions with rounded border chrome (`Preview artboard`).
- [x] **Restart / reset**: HUD `Restart` button clears runtime widget state and returns to the initial preview screen.
- [x] **Exit to design**: `Exit Preview` (or Escape at nav root) restores the prior workspace mode, active screen, selection, and canvas pan/zoom.

#### Interactions with Other Phases

- **§1.2 Canvas**: preview mode reuses the same canvas view but swaps the render path — design mode uses `pointer_events_none` wrappers with selection handlers; preview mode renders widgets normally with full interactivity.
- **§1.5 Export**: if preview works, export should produce equivalent behavior. Preview is the verification step before export.
- **§1.10 Artboards**: preview uses the artboard dimensions as the viewport size.

### 1.12 Custom Widgets

Users bring their own widgets into the builder. A custom widget with a manifest is a first-class citizen (typed properties, inspector editing, clean code generation). A custom widget without a manifest is a slot — a named placeholder that exports as a function call.

#### Widget Manifest

A JSON manifest declares the widget's name, typed properties, preview, and constructor:

```json
{
  "name": "CandlestickChart",
  "properties": {
    "height": { "type": "f32", "default": 300.0 },
    "theme": { "type": "enum", "options": ["light", "dark"], "default": "dark" },
    "show_volume": { "type": "bool", "default": true }
  },
  "preview": "assets/chart_preview.png",
  "constructor": "my_chart_lib::candlestick"
}
```

Manifests live in the project directory (e.g., `widgets/CandlestickChart.json`). The builder watches for changes and reloads.

#### Builder Integration

- [x] **Manifest loader**: scan project `widgets/` directory for `.json` manifests, parse into a custom widget registry
- [x] **Palette integration**: custom widgets appear in a "Custom" category in the palette, alongside the 27 built-in types
- [x] **Inspector integration**: properties from the manifest get typed editors automatically — `f32` → number_input, `bool` → checkbox, `enum` → select, `String` → text_input. Same editor infrastructure as built-in widgets.
- [x] **Canvas preview**: renders the manifest's `preview` image (or a sized placeholder with the widget name if no preview is provided)
- [x] **Description format**: `Widget::Custom { type_name, properties: BTreeMap<String, serde_json::Value> }` variant — stores the manifest name and configured property values

#### Export

- [x] Custom widgets with manifests export as builder-pattern calls using the declared constructor:
  ```rust
  my_chart_lib::candlestick(&state.prices)
      .height(300.0)
      .theme(ChartTheme::Dark)
      .show_volume(true)
      .build()
  ```
- [x] Custom widgets without manifests (slots) export as function calls to a `slots` module:
  ```rust
  slots::candlestick_chart(state)
  ```
  The `slots.rs` file is user-owned (never overwritten on re-export), same as `app.rs`.

#### Slot as Degenerate Case

A custom widget with no manifest is a **slot** — a named opaque placeholder. No typed properties, gray box on canvas, exports as a bare function call. Users create slots from the palette ("Custom > Slot") and name them in the inspector. This is the escape hatch for truly opaque integrations (WebView, GPU surfaces, C bindings) where the builder can't meaningfully manage properties.

### 1.13 Repeaters & Data Binding

Visual design is static, but real apps are data-driven — a settings screen with N sliders from an API, a chat with M message bubbles, a dashboard with K metric cards. A visual builder that can't express "this part repeats over a collection" forces users to drop into code for the most common UI pattern. Repeaters bridge that gap: design the template visually, bind it to data, see realistic previews, export clean loops.

#### Core Concept

A **repeater** is a property on any container node (VStack, HStack, ScrollView) that says "stamp out my child subtree once per item in a collection." The children become a **template** — designed once, instantiated N times at runtime.

At design time the canvas shows the template repeated with sample data. At export time it generates an idiomatic loop:

```rust
// Exported from a VStack with repeater bound to `state.parameters`
vstack(
    state.parameters.iter().map(|param| {
        hstack(vec![
            label(&param.name).build(),
            slider(&param.value)
                .range(param.min, param.max)
                .on_change(move |v| crate::app::parameter_changed(&state, param.id, v))
                .build(),
        ]).gap(8.0).build()
    }).collect()
).gap(12.0).build()
```

#### Description Format

- [x] `RepeaterBinding` struct: `collection: String` (path on AppState, e.g., `state.parameters`), `item_var: String` (loop variable name, default `item`), `key: Option<String>` (unique identity field for efficient diffing, e.g., `id`), `sample_data: Option<Vec<serde_json::Value>>` (design-time preview data), `sample_count: usize` (fallback preview count when no sample data, default 3)
- [x] Container nodes gain `repeater: RepeaterBinding` — default is unbound, `serde(skip_serializing_if)` when unset
- [x] `PropertyValue` enum on widget properties: `Static(serde_json::Value)` for literal values, `Bound(String)` for item field paths (e.g., `item.name`). Static is the default; bound only available inside repeater templates.

#### Canvas

- [x] **Template preview**: when a container has a `RepeaterBinding`, the canvas renders its children N times using sample data. If `sample_data` is provided, each instance resolves bound properties from the corresponding sample item. If not, uses `sample_count` copies with placeholder text (e.g., "Item 1", "Item 2").
- [x] **Visual indicator**: repeater containers show a subtle loop icon or "×N" badge on their selection frame so the designer knows which containers are data-driven vs static.
- [x] **Template boundary**: the first instance renders normally; subsequent instances render with reduced opacity (e.g., 60%) to visually distinguish "this is the template" from "these are previews." Clicking any instance selects the template.

#### Inspector

- [x] **Repeater toggle**: when a container is selected, a "Repeats over collection" toggle appears. Enabling it reveals: `text_input` for collection path, `text_input` for item variable name, `number_input` for preview count.
- [x] **Sample data editor**: collapsible JSON editor for providing realistic preview data. Optional — placeholder data is generated if empty.
- [x] **Bound property mode**: inside a repeater template, each property editor gains a bind toggle (chain-link icon). When bound, the field switches from a value editor to a path editor (e.g., type `item.name` instead of `"Volume"`). Bound fields show a distinct visual treatment in the inspector.
- [x] **Item-identity events**: when wiring events inside a repeater template, the event editor shows an "Include from item" option — the user picks which item fields to pass to the event's handler as arguments (e.g., the handler is called `parameter_changed(state, item.id, value)`). This extends `EventAction::Handler` with optional payload bindings.

#### Export

- [x] Repeater containers export as `.iter().map(|var| { ... }).collect()` wrapped in the container's layout builder
- [x] Bound properties resolve to `var.field` expressions in the generated code
- [x] Named events inside repeaters pass the item-identity bindings to their handler as arguments
- [x] Static children outside the repeater template export normally (no loop)

#### Interactions with Other Sections

- **§1.11 Live Preview**: repeaters in preview mode iterate over sample data with full interactivity — scroll through 10 items, click individual ones, fire per-item events
- **§1.12 Custom Widgets**: a custom widget inside a repeater can have bound properties like any built-in widget — the manifest's typed properties support `Bound` values
- **§1.8 Design Linting**: lint checks run once against the template, not per-instance — but contrast checks use sample data values since bound text may differ per item

#### Prerequisites

- §1.1 Description Format core must be complete (the repeater extends it)
- §1.5 Export must handle static trees before adding loop generation
- §1.3 Inspector property editors must exist before adding the bind toggle

### 1.14 Overlay Screens

Real apps layer UI on top of other UI — confirmation dialogs, settings sheets, navigation drawers, onboarding overlays. The builder's screen model (§1.1) handles page-to-page navigation, but has no way to express "present this screen on top of the current one." Overlay screens fill that gap: design the overlay content as a full screen, configure its presentation style, and see it composited over the underlying screen on the canvas.

This is distinct from standard confirm/alert dialogs (§1.18 — event reactions, not canvas widgets) or toast notifications (§1.17 — also event reactions). An overlay screen is a **full custom screen** (its own widget tree, its own layout) that happens to be presented modally rather than as a page replacement. Think: a settings sheet with a complex form, a media viewer overlay, a multi-step wizard modal, a slide-in filter drawer.

#### Presentation Styles

Each overlay screen has a `ScreenPresentation` that controls how it appears and dismisses:

- **`Modal`** — centered overlay (configurable max width/height) with a dimmed backdrop. Standard for confirmations, forms, detail views. Backdrop click dismisses by default.
- **`Sheet`** — slides up from the bottom edge, resting at a configurable detent height (e.g., half-screen, near-full). Natural for mobile-style selection, filters, auxiliary content. Swipe-down to dismiss.
- **`Drawer { edge }`** — slides in from a screen edge (left, right, top, bottom). Navigation drawers, filter panels, inspector sidebars. Swipe or backdrop click to dismiss.
- **`Fullscreen`** — fills the viewport with a translucent backdrop visible at the edges/behind. Onboarding flows, media viewers, immersive experiences. Explicit dismiss action required (close button or gesture).

#### Canvas

- [x] **Overlay editing context**: when the active screen has a non-`Replace` presentation, the canvas composites it over the screen that would be underneath. The underlying screen renders read-only and dimmed (e.g., 40% opacity with a dark scrim), providing visual context. The overlay screen renders at full fidelity and is the editable target.
- [x] **Underlying screen selection**: the inspector lets the user choose which screen appears underneath for context — defaults to the start screen. Stored as `Screen::preview_underneath: Option<String>` (not exported, design-time only).
- [x] **Presentation chrome**: the canvas renders the presentation style's visual affordances — backdrop dim for Modal, bottom-anchored card with drag handle for Sheet, edge-anchored panel for Drawer. These are non-editable chrome that show the user what the overlay will look like at runtime.
- [x] **Resize handles for overlay bounds**: Modal, Sheet, and Drawer overlays have draggable edges to set max width/height, detent height, or drawer size. Values write to the screen's presentation properties in the description format.

#### Inspector

- [x] **Screen presentation editor**: when a screen is selected in the screen list (not a widget), the inspector shows a `select` for `ScreenPresentation` (Replace/Modal/Sheet/Drawer/Fullscreen). Changing it updates the canvas compositing immediately.
- [x] **Presentation-specific properties**: Modal shows max width/height inputs. Sheet shows detent height (fraction or px) and grab-handle toggle. Drawer shows edge selector and size. All presentations show `dismiss_on_backdrop` toggle.
- [x] **Preview-underneath picker**: `select` listing all other screens — which screen renders dimmed behind this overlay on the canvas.

#### Screen List

- [x] **Overlay indicator**: screens with non-Replace presentation show a distinct icon in the screen list (layered-rectangles icon for Modal, bottom-sheet icon for Sheet, edge-panel icon for Drawer, corners icon for Fullscreen) so the user can distinguish pages from overlays at a glance.
- [x] **"Add Overlay Screen" action**: the screen list offers both `+ Screen` (Replace) and `+ Overlay` (defaults to Modal, plus context-menu "Add Overlay Screen"). Sets `ScreenPresentation` and provides a sensible default root with title label and Close button wired to `DismissOverlay`.

#### Event Wiring

- [x] **PresentOverlay action**: in the event wiring inspector, when an event is bound, the user can choose `Present Overlay` as the action type (alongside `Handler`, `Navigate to Screen`, `Navigate Back`, and `Dismiss Overlay`). Shows a `select` listing overlay screens first (and all project screens). The presentation style comes from the target screen's `ScreenPresentation` and can be overridden per-action.
- [x] **DismissOverlay action**: a separate action type that pops the topmost overlay. Typically wired to a close button or cancel action inside the overlay screen.
- [x] **Dismiss-on-backdrop**: overlay screens with `dismiss_on_backdrop: true` auto-dismiss when the backdrop is tapped — no explicit event wiring needed.

#### Live Preview (§1.11 integration)

- [x] **Overlay stack**: preview mode maintains an overlay stack. `PresentOverlay` pushes; `DismissOverlay` and backdrop tap pop. Multiple overlays can stack (e.g., a confirmation modal over a settings sheet).
- [x] **Presentation animations**: overlays animate in/out — fade + scale for Modal, slide-up for Sheet, slide-from-edge for Drawer, fade for Fullscreen. Uses lumina's spring-based `ChildAnimation` + `ViewTransition` system.
- [x] **Backdrop interaction**: tapping the dimmed backdrop dismisses the overlay (if `dismiss_on_backdrop` is true). Sheet and Drawer support swipe-to-dismiss gestures.

#### Export (§1.5 integration)

Overlays compile down to lumina-ui's presentation primitives (`../lumina-ui/docs/completed/NAVIGATION_PLAN.md`) — the builder's `ScreenPresentation` maps 1:1 onto lumina-ui's `Presentation`. None of the backdrop, transition, stacking, or dismiss-gesture logic is generated; the builder only emits the modifier calls and the visibility state they bind to.

- [x] **Overlay state in `UiState`**: each overlay-presentable screen gets a `Signal<bool>` visibility cell in `UiState` (e.g. `state.ui.settings_sheet_visible: Signal<bool>`), and an optional `Signal<Presentation>` when a `PresentOverlay` action overrides its presentation style. Stacking multiple overlays is handled by the presentation layer's overlay z-ordering, not a generated `Vec<Screen>`.
- [x] **Overlay rendering**: exported `view()` chains one presentation modifier onto the `NavigationStack` content per overlay screen, bound to that screen's visibility signal and content `{name}_view`. Sugar modifiers (`.modal`, `.sheet`, `.fullscreen_cover`, `.drawer`) emit when style defaults match; custom presentation properties emit `.present(&state.ui.<vis>, Presentation::…, || {name}_view(&state))`; non-default `dismiss_on_backdrop` emits `.child(Presented::new(…).dismiss_on_backdrop(…).build())`. Pure overlay screens are omitted from `enum Screen` so exported crates stay free of dead-code warnings.
- [x] **PresentOverlay / DismissOverlay wiring**: lower to direct `vis.set(true)` / `vis.set(false)` calls in the triggering widget's event closure (plus `pres.set(…)` when overriding presentation). Backdrop-tap, Escape, and swipe dismiss are handled natively by `lumina-ui`'s presentation layer.
- [x] **Presentation-specific export**: `ScreenPresentation` maps directly to lumina-ui `Presentation` — Modal→`Presentation::Modal { max_width, max_height }`, Sheet→`Presentation::Sheet { detents, initial, grabber }`, `Drawer { edge, size }`→`Presentation::drawer(DrawerEdge::…, size)`, Fullscreen→`Presentation::Fullscreen`.

#### Interactions with Other Sections

- **§1.8 Design Linting**: lint rules apply inside overlay screens the same as regular screens. Additionally: warn if an overlay screen has no dismiss path (no `DismissOverlay` event wired and `dismiss_on_backdrop` is false).
- **§1.10 Artboards**: overlay screens respect artboard dimensions — a Sheet on a phone artboard looks different from a Sheet on a desktop artboard.
- **§1.12 Custom Widgets**: custom widgets inside overlay screens work identically to those in regular screens.
- **§1.13 Repeaters**: repeaters inside overlay screens work identically — e.g., a list of selectable items in a bottom sheet.

#### Prerequisites

- §1.1 Screens & Navigation must be complete (overlay screens extend the screen model)
- §1.2 Canvas compositing is required (rendering overlay + underlying screen)
- §1.11 Live Preview benefits from this but is not required — overlay screens are useful even without preview

### 1.15 Material Editor

Lumina's engine has a full composable material system — backdrop blur with configurable algorithm/vibrancy/tint, specular highlights, fresnel, bevel shading, refractive displacement, surface effects, gradients, corner smoothing, and 15+ presets. None of this is surfaceable to builder users today (`Panel`'s `glass: Option<f32>` is a single blur radius).

The material editor lives **inside `lumina-builder`** — not as a separate app — so named materials live in the project file, update live across every screen, and export straight into `ui.rs` with zero handoff gap. A **"Copy Rust"** action in the Materials view gives hand-coders (including WASM users on `lumina-website`) the standalone material-playground workflow without maintaining a second tool. `lumina-ui/examples/glass_workshop.rs` stays an interactive engine/widget diagnostic example, not a competing product.

#### What a Material Captures

Rather than maintaining a second hand-synced copy of `lumina::Material` in `lumina-builder`, prefer a canonical serializable material definition in `lumina` (behind its existing `serde` feature) wrapped by `MaterialRef` in `lumina-builder`. The editor exposes what is visually meaningful for UI design:

**Backdrop Blur** — the foundation of glass effects:
- `blur_radius: f32` (0–50) — blur strength
- `algorithm: BlurAlgorithm` (Gaussian / Kawase / DualFilter) — quality vs. performance
- `vibrancy: f32` (0–2.0) — selective saturation boost
- `brightness: f32` (-1.0–1.0) — lighten or darken the blurred backdrop
- `tint: Color` — overlay color blended with the blurred backdrop
- `noise_intensity: f32` (0–0.15) — film grain for anti-banding on gradients

**Displacement** — refractive lens and distortion effects:
- `displacement_shape: DisplacementShape` (None / ConvexLens / ConcaveLens / Ripple / HeatHaze / Swirl)
- `displacement_strength: f32` (0–1.0) — how much the backdrop distorts
- `displacement_ior: f32` (1.0–3.0) — index of refraction (glass ≈ 1.5)
- `glass_fill: Color` — semi-opaque base blended over the blurred backdrop
- `glass_tint: Color` — tint applied after all processing

**Surface & Lighting** — specular highlights, bevel shading, and animated overlays:
- `specular_intensity: f32` (0–1.0) — highlight brightness
- `specular_power: f32` (1–64) — highlight sharpness (tight vs. diffuse)
- `fresnel_intensity: f32` (0–2.0) — edge glow vs. center highlight balance
- `light_position: [f32; 2]` — light source direction
- `bevel_intensity: f32` (0–1.0), `bevel_spread: f32` (0–32px), `bevel_color: Color` — directional light-driven edge shading
- `surface_effect: SurfaceEffect` (None / Shimmer / Pulse / Ripple) and `surface_effect_intensity: f32` (0–1.0)

**Shape** — corner treatment:
- `corner_smoothing: f32` (0–1.0) — standard rounded rect (0) to squircle (0.6) to superellipse (1.0)

#### Description Format

- [x] Canonical serializable material config (in `lumina` behind `serde`, wrapped by `MaterialDef` in `lumina-builder`). Stored as JSON, round-trips cleanly.
- [x] **Named materials**: `Project` holds `materials: BTreeMap<String, MaterialDef>` — reusable named materials ("Frosted Sidebar", "Vibrant Title Bar", "Card Glass").
- [x] **Material references**: `MaterialRef` enum — `Named(String)` | `Preset(MaterialPreset)` | `Inline(MaterialDef)`. `NodeStyle::material` stores `Option<MaterialRef>` so any widget can bind to a material, replacing the Panel-specific `glass: Option<f32>` (which stays backward-compatible sugar).

#### Material Presets

The engine ships 15+ presets as starting points — pick one, then customize:

- [x] **Glass family**: Glass Regular, Glass Clear, Glass Menu, Glass Tooltip, Frosted Glass, Vibrant Dark, Ultra Thin, Thick Glass, Refractive Glass, Glass Lens, Glass Subtle
- [x] **Specialty**: Holographic, Machined Metal, Chrome Bar, Energy Field, Recessed Display
- [x] **Functional**: Modal Panel, Touch Surface, Live Data Indicator
- [x] Presets are read-only — customizing a preset copies it into the project as a named material and records which preset it started from.

#### Workspace UI — Dedicated Materials View + Lightweight Inspector

Optical materials (blur, refraction, fresnel, vibrancy) cannot be judged cleanly on a tiny swatch or flat canvas, and 20+ material sliders do not belong in every widget's layout inspector. Split the UX into two surfaces:

**1. Widget Inspector (stays minimal):**
- [x] Single `Material` row when a widget is selected: pick None, a built-in Preset, or a Named Project Material.
- [x] Quick actions: **"Edit in Materials"** (jumps to the Materials view with that material selected) and **"Detach"** (copies to an inline one-off if needed).

**2. Dedicated Materials View (top-level workspace mode alongside Screens):**
- [x] **Left pane (Materials & Presets):** list of named project materials (create from preset/blank, duplicate, inline rename, delete with unused-reference check, usage count with jump-to-widget) plus built-in preset browser.
- [x] **Center stage (`glass_workshop`-style interactive preview):** live draggable/rotatable preview card (reusing `lumina-ui`'s `draggable` and `rotatable` primitives) over a switchable test backdrop — the user's **current app screen**, photo, high-contrast text/stripes, or light/dark surface — rendered through lumina's real compositor pipeline.
- [x] **Right pane (Grouped Controls + Copy Rust):** grouped disclosures for Backdrop Blur, Displacement, Surface & Lighting, Bevel & Border, and Shape & Shadows, updating live on both the preview stage and every widget using that material across the project.
- [x] **"Copy Rust" action:** copies a standalone `Material::new()...build()` snippet for the active material directly to the clipboard.

#### Canvas

- [x] **Live material rendering**: materials render on the canvas using lumina's full compositor pipeline — what the designer sees is exactly what the exported app produces.
- [x] **Material on any widget**: because materials live in `NodeStyle`, they work on Panels, ZStacks, ScrollViews, and other containers.

#### Export

- [x] **Named materials export as functions**: each named material generates a `fn material_name() -> Material { ... }` function in `ui.rs`.
- [x] **Widget material application**: widgets export with `.material(material_name())` or inline `.material(...)` in their builder chain.
- [x] **Panel glass backward compatibility**: `Widget::Panel { glass: Some(20.0) }` without a full material still exports as `.glass(20.0)`.

#### Upstream Prerequisites

- [x] **Engine Milestone 1 & scroll-backdrop fix (lumina):** clipped backdrops inside scroll containers landed on `main` so glass renders accurately inside real builder screens and scroll viewports.
- [x] **Canonical `serde` material config (lumina):** serialize `Material` / `BackdropConfig` via `MaterialConfig` from `lumina` so the builder does not maintain a duplicate hand-synced schema.
- [x] **`Panel::material(...)` and container forwarding (lumina-ui):** `Panel` accepts a full `Material` and non-Panel containers forward via `Style::with_material`.

#### Interactions with Other Sections

- **§1.3 Inspector**: keeps only the lightweight `MaterialRef` picker and jump-to-Materials action; full tuning lives in the dedicated Materials view.
- **§3.1 Design Tokens**: named materials behave like reusable design tokens and can unify with Phase 3 token propagation later.
- **§1.5 Export**: named materials become functions in `ui.rs` and also back the Materials view's "Copy Rust" button.
- **§1.8 Design Linting**: can warn about expensive material stacks (multiple overlapping backdrop blurs) or unsupported target features.
- **§1.10 Artboards**: materials render identically across artboard sizes (SDF rendering).

#### Prerequisites

- Engine Milestones 1–2 (scroll-container backdrop fix, `compositor.rs` consolidation)
- §1.1 Description Format `NodeStyle::material` and `Project::materials`
- Upstream `lumina` `serde` material config and `lumina-ui` `Panel::material(...)`

### 1.16 Node States

Real UIs have runtime states — a card that shows a skeleton while data loads, an empty state when there are no results, an error state when a request fails, a logged-out view vs a logged-in view. A visual builder that can't express these forces users to drop to code for one of the most common UI patterns. Node states let designers visually design every variant of a component and have export generate the conditional rendering automatically.

#### Core Concept

Any `WidgetNode` can have **named states** — alternate visual subtrees that replace the node's default rendering at runtime. The node itself is the default state. Named states (e.g., "loading", "error", "empty") are complete `WidgetNode` subtrees designed independently. At export time, the node generates a `match` expression on a state signal; at runtime, the user's event handlers transition between states (e.g. `state.task_list_state.set(TaskListState::Loaded)`), and the view rebuilds reactively.

This is deliberately general. Loading/loaded/error is the motivating case, but the same mechanism handles:
- **Empty states**: a list with no items shows a placeholder illustration
- **Auth-gated content**: logged-in users see the dashboard, logged-out users see a login prompt
- **Expanded/collapsed**: a card that toggles between summary and detail views
- **Feature flags**: a section that shows different content based on plan tier
- **Skeleton screens**: the loading state subtree uses skeleton rects instead of real content

#### Description Format

- [x] `WidgetNode` gains `states: BTreeMap<String, WidgetNode>` — empty by default, `serde(skip_serializing_if = "BTreeMap::is_empty")`. Keys are state names (lowercase, user-defined). Values are complete `WidgetNode` subtrees with their own children, styles, and events.
- [x] State subtrees have independent `NodeId`s — `deep_clone` and tree traversal operate across all states. `all_ids()` includes IDs from every state subtree.
- [x] State subtrees can themselves have states (nested state machines), though the inspector should discourage more than one level of nesting in practice.
- [x] `Project::find_node()` and `find_node_mut()` search across all state subtrees — a selected node inside a state variant is still reachable.
- [x] **State name validation**: state names must be valid Rust identifiers (enforced in the inspector) since they become enum variants in export.

#### Canvas

- [x] **State switcher**: when a node with states is selected, the canvas toolbar (or a floating pill above the selection) shows a segmented control with the state names. The default state is always first. Clicking a state name switches the canvas to render that state's subtree in place of the default.
- [x] **Active state indicator**: nodes with states show a small state icon (e.g., a diamond or layered-squares badge) on their selection frame, visible even when the state switcher isn't open. Distinguishes stateful nodes from static ones at a glance.
- [x] **State isolation**: when editing a state variant, only that state's subtree is editable. The rest of the screen renders normally. Canvas operations (delete, copy/paste, drag) apply within the active state's subtree.
- [x] **Default state editing**: selecting "Default" in the state switcher returns to the node's own subtree — the `WidgetNode` itself, not a states entry. This is the normal editing mode.

#### Inspector

- [x] **States section**: when a node is selected, a collapsible "States" section appears in the inspector (below events, above style overrides). Shows the list of named states with the active state highlighted.
- [x] **Add state**: button at the bottom of the states list. Prompts for a name (validated as a Rust identifier). Creates a new state with a deep clone of the default subtree as a starting point — the designer then modifies it.
- [x] **Remove state**: each state has a delete button. Removing a state deletes its subtree. Confirmation dialog if the subtree has been modified from the default.
- [x] **Rename state**: inline rename in the states list. Updates all references (canvas switcher, export enum variants).
- [x] **State-specific property editing**: when a non-default state is active, the inspector edits that state's subtree properties. The section header shows which state is being edited (e.g., "Inspector — loading state").

#### Export

- [x] **State enum generation**: for each node with states, export generates a state enum in `ui.rs`:
  ```rust
  pub enum TaskListState { Default, Loading, Error, Empty }
  ```
  The variant names are derived from the state keys (title-cased). `Default` is always first and represents the node's own subtree.
- [x] **Match expression in view**: the node's position in the view tree becomes a `match` on the state field (`state.ui.task_list_state.get()`):
  ```rust
  match state.ui.task_list_state.get() {
      TaskListState::Default => { /* default subtree */ },
      TaskListState::Loading => { /* loading subtree */ },
      TaskListState::Error => { /* error subtree */ },
      TaskListState::Empty => { /* empty subtree */ },
  }
  ```
- [x] **UiState integration**: node state signals live on the generated `UiState` (`pub task_list_state: Signal<TaskListState>` initialized to `TaskListState::Default`), matching overlays, stateful widgets, guards, and validation so adding/removing states regenerates `ui.rs` without touching user-owned `app.rs`. The user transitions states in their handlers (`state.ui.task_list_state.set(..)`); the view rebuilds reactively.
- [x] **Re-export**: adding or removing states updates the enum, `UiState` field, and match arms in `ui.rs`, and `ExportManifest` diffing reports `NodeStateAdded` / `NodeStateRemoved` / `NodeStateVariantsChanged` (plus `ReactionStateIntroduced` if `UiState` was newly added). Existing user logic in `app.rs` is never touched.

#### Live Preview (§1.11 integration)

- [x] **State cycling**: in preview mode, stateful nodes show a floating control (and `Alt+S` keyboard shortcut) that cycles through states. This lets the designer verify all visual variants without writing handler logic.
- [x] **Event-driven transitions**: if the designer has wired events that match state transition patterns (e.g., a "Retry" button in the error state that fires `RetryLoadTasks`), preview mode shows a toast naming the event — the same as non-stateful named events.

#### Interactions with Other Sections

- **§1.1 Description Format**: node states extend `WidgetNode` with the `states` field. Tree traversal, serialization, and deep clone all account for state subtrees.
- **§1.2 Canvas**: the state switcher is canvas chrome, similar to the selection handles. State isolation reuses the existing selection/edit boundary logic.
- **§1.3 Inspector**: the states section follows the same collapsible pattern as events and style overrides.
- **§1.5 Export**: state enums and match expressions are new generated code structures, alongside the existing Screen enum.
- **§1.8 Design Linting**: lint rules apply independently to each state subtree — a contrast violation in the error state is flagged even if the default state passes. Lint panel shows which state the issue is in.
- **§1.13 Repeaters**: a repeater container can have states (e.g., "loading" shows skeleton rows, "loaded" shows the repeater template, "empty" shows a placeholder). States and repeaters compose naturally — the state match wraps the repeater loop in the generated code.
- **§1.14 Overlay Screens**: overlay screen content can contain stateful nodes — e.g., a settings sheet with a "saving" state that shows a spinner.

#### Prerequisites

- §1.1 Description Format core must be complete (node states extend WidgetNode)
- §1.2 Canvas selection/editing infrastructure must be functional (state switcher builds on it)
- §1.3 Inspector must be functional (states section lives in the inspector)
- §1.5 Export must handle static trees before adding state enum generation

### 1.17 Toast Reactions

Toasts are ephemeral, fire-and-forget notifications — "Document saved", "Connection lost", "Item deleted (Undo)". They float above all content, auto-dismiss, and have no spatial relationship to the widget tree. A toast is not a widget you place on a canvas; it's a **reaction to a named event firing**.

> **Signal-native re-derivation — resolved.** This subsystem was originally designed on the message/`update()` bus, which §1.5 replaced with direct handler calls. The codegen mechanism is settled and implemented in [`docs/completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md): toast reactions, confirmation guards (§1.18), and keyboard shortcuts (§1.19) share **one model** — a configured reaction composes into a generated per-event wrapper `fire_<event>` (the "generated wrapper" fork, chosen over "handler-invokes-API"), keyed to the **named event**, the build-time seam. The `toast_for_message(&Message)` / `ToastManager`-checked-after-`update()` mechanics below are **superseded** (the Export subsection is rewritten accordingly); the inspector, linting, and preview intent is unchanged. All three slices have landed, including `lumina-ui`'s `ToastHost` primitive.

#### Core Concept

Toast reactions are configured at the **project level**, keyed to **named events**. When a named event fires, the generated code shows any toast configured for it (composed at the event's handler-call site). This is the same conceptual layer as `NavigateTo`: a reaction to an event, not something that occupies layout space.

**Why project-level, not per-widget?** Named events are the seam between visual design and user logic. Multiple widgets across multiple screens can wire the same named event. The toast is a property of "the `SaveCompleted` event fired", not of "this particular button was clicked." Configure once, works everywhere.

**Why not a new `EventAction` variant?** A toast pairs with a named event: a "Save" button's `Saved` event runs its handler, which may fire a follow-on `SaveCompleted` event whose toast then shows. The toast reacts to the *outcome*, not the *intent*. Keeping reactions keyed to named events (not new widget-event variants) means they compose with handler logic, and `EventAction` stays unchanged (no schema migration).

#### Description Format

- [x] `Project` gains `toast_reactions: BTreeMap<String, ToastReaction>` — event name → toast configuration. Empty by default, `serde(skip_serializing_if = "BTreeMap::is_empty")`. Additive change, no schema version bump needed.
- [x] `ToastReaction` struct:
  ```rust
  pub struct ToastReaction {
      pub text: String,                         // Toast message text
      pub variant: ToastVariant,                // Info / Success / Warning / Error
      pub duration_secs: f32,                   // Auto-dismiss delay (0 = manual dismiss only)
      pub action: Option<ToastActionConfig>,    // Optional action button
  }

  pub struct ToastActionConfig {
      pub label: String,                        // "Undo", "Retry", "View"
      pub event: String,                        // Named event to fire when tapped
  }
  ```
  (Canonical, signal-native field shapes — including the `message` → `event` rename — are in [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md) §6.)
- [x] `ToastVariant` already exists in the description format and is reused as-is.
- [x] **`Widget::Toast` is already absent** from the Widget enum (it was never added), so nothing needs removing — a toast is not a canvas widget. The lumina-ui `toast()` function (wrapped by the `ToastHost` primitive) is what generated code calls; the builder never places one in a layout tree.

#### Inspector

- [x] **Toast section on messages**: when a widget event is bound to a `Handler` action, the inspector shows a "Toast" section below the handler name field. Toggle: "Show toast when event fires."
- [x] **Toast configuration**: when enabled, the section expands to show:
  - Text field for the toast message
  - Variant picker (Info / Success / Warning / Error)
  - Duration input (0.5s–10s) with a "Sticky (manual dismiss)" toggle for 0
  - Optional action button: label text field + follow-on event name field
- [x] **Inline toast preview**: the inspector renders a live preview of the configured toast below the configuration fields, using the actual lumina-ui `toast()` widget with the app theme. The user sees exactly what it will look like without it appearing on the canvas.
- [x] **Project-level toast list**: a "Toast Reactions" section in the Screen/Project inspector shows all configured toast reactions across the project — useful for auditing which events have toasts, adding/removing them in one place, and catching orphaned reactions.

#### Export (signal-native — see [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md))

- [x] **No `toast_for_message(&Message)`** — there is no message enum to match on. A toast composes into the named event's generated wrapper `fire_<event>` in `ui.rs`: after the handler runs (or in a guard's `on_confirm`), the wrapper calls `state.ui.toasts.show(toast("…").variant(…), Duration::from_secs_f32(…))` (or `Duration::ZERO` when sticky). See that doc §4.4/§4.6.
- [x] **No `ToastManager` in user-owned `app.rs`.** The toast host lives in a **generated** `UiState` struct (in `ui.rs`) embedded in `AppState` as `state.ui` (doc §4.2); the seam is introduced lazily and reported once on re-export (`ExportChange::ReactionStateIntroduced`, §4.3, §8). The user's `app.rs` handler bodies stay clean.
- [x] **Toast rendering is a lumina-ui primitive, not generated layout.** `view()` attaches one `.toasts(&state.ui.toasts)` site against the landed `ToastHost` primitive.
- [x] **Toast action button** firing a follow-on event lowers like any trigger: `.on_action(move || fire_<event>(&state))`, or `crate::app::<handler>(&state)` if that event has no reactions. The follow-on becomes a named event needing a scaffolded handler (doc §7).
- [x] **Code-driven toasts** (runtime-conditional, e.g. only on save failure) are user-handler code calling the same `state.ui.toasts.show(..)` API; builder-configured reactions handle the unconditional common case.

#### Live Preview (§1.11 integration)

- [x] **Configured toast display**: when an event with a toast reaction fires in preview mode, show the actual configured toast (real styling, real variant, real duration) instead of the generic debug notification.
- [x] **Unconfigured message fallback**: events without toast reactions still show the debug notification (`Event fired: <name>`) as described in §1.11.
- [x] **Action button works in preview**: if a toast has an action button, tapping it fires the action's event — which may itself have a toast reaction or guard, triggering a chain.

#### Design Linting (§1.8 integration)

- [x] **Orphaned toast reactions**: warn if a toast reaction references an event name that no trigger currently fires (`Project::reaction_lints`, project inspector, and `ExportChange::OrphanedReaction`).
- [x] **Missing toast for destructive actions**: optional lint (`Project::reaction_lints`) — if an event name matches destructive patterns (Delete, Remove, Clear, Reset) and has no toast reaction with an undo action, flag it.

#### Interactions with Other Sections

- **§1.1 Description Format**: toast reactions extend `Project` with the `toast_reactions` field. `ToastVariant` is reused; `Widget::Toast` was never present (nothing to remove).
- **§1.3 Inspector**: the toast section follows the same collapsible pattern as events and style overrides.
- **§1.5 Export**: a toast lowers into the event's generated `fire_<event>` wrapper (no `toast_for_message`); the toast host lives in the generated `UiState` (`state.ui.toasts`) using `lumina-ui`'s `ToastHost` primitive — `../completed/export-reactions-codegen.md` §11.
- **§1.11 Live Preview**: preview mode uses configured toast reactions for visual feedback, falling back to debug notifications for unconfigured messages.
- **§1.13 Repeaters**: message events inside repeaters include item-identity payloads — toast reactions on those messages can use the same text regardless of which item triggered them (the toast is about the action, not the item).
- **§1.16 Node States**: state transitions in preview mode can trigger toast reactions if the transition is message-driven.
- **§1.18 Confirmation Guards**: toasts and guards are both message reactions. A message can have both a guard and a toast — the guard fires first, and if confirmed, the toast shows after the message proceeds.

#### Prerequisites

- §1.1 Description Format core must be complete (toast reactions extend Project)
- §1.3 Inspector event wiring must be functional (toast section builds on the message binding UI)
- §1.5 Export must handle messages before adding toast handler generation

### 1.18 Confirmation Guards

Standard confirm/alert dialogs have the same problem as toasts (§1.17): they're ephemeral, event-driven UI that doesn't belong on a canvas. A "Delete this item?" confirmation appears in response to an action and either proceeds or cancels — it has no persistent layout position. `Widget::Dialog` is removed from the Widget enum; standard dialogs become **reactions to named events**.

> **Signal-native re-derivation — resolved.** Like §1.17, this was designed on the message/`update()` bus that §1.5 replaced. The mechanism is settled and implemented in [`docs/completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md): a guard composes into the named event's generated wrapper `fire_<event>`, which presents a `confirm_dialog`/`alert_dialog` **declaratively** via `.modal(&state.ui.<event>_guard, …)` (the as-built lumina-ui overlay model — `navigation_demo.rs` already hand-writes exactly this guard). On confirm the dialog runs `crate::app::<handler>` (and any toast-after); on cancel it does nothing. The `guard_for_message(&Message)` / `DialogManager`-intercepts-messages mechanics below are **superseded** (Export subsection rewritten); inspector/linting/preview intent is unchanged. **Guards need no new primitive and are independent of §1.14** (doc §12).

#### Core Concept

A confirmation guard **wraps a guarded event's handler call**. When the guarded event fires, the generated code shows a confirm dialog first; on confirm it invokes the handler, on cancel it does nothing. This is transparent to the handler — by the time `delete_item` runs, the user has already confirmed.

This covers two patterns:

- **Confirm guard**: "Are you sure you want to delete?" — Confirm proceeds, Cancel swallows. The handler only runs for confirmed events.
- **Alert reaction**: "Error: could not save" — Acknowledge-only dialog (OK button), no branching. The handler has already run; the dialog is informational. Like a blocking toast.

Custom-content modals (a settings form, a multi-step wizard, a media viewer) are **overlay screens** (§1.14) — they have their own widget tree and are designed visually. Confirmation guards handle the standard chrome case that doesn't warrant designing a full screen.

#### Description Format

- [x] `Project` gains `confirmation_guards: BTreeMap<String, ConfirmationGuard>` — event name → guard configuration. Empty by default, `serde(skip_serializing_if = "BTreeMap::is_empty")`.
- [x] `ConfirmationGuard` struct:
  ```rust
  pub struct ConfirmationGuard {
      pub title: String,                        // Dialog title ("Delete Item")
      pub message: String,                      // Body text ("This cannot be undone.")
      pub variant: GuardVariant,                // Confirm or Alert
      pub confirm_label: Option<String>,        // Default: "OK" / "Confirm"
      pub cancel_label: Option<String>,         // Default: "Cancel" (Confirm only)
      pub destructive: bool,                    // Style confirm button as destructive (red)
      pub cancel_event: Option<String>,         // Optional: named event to fire on cancel
  }

  pub enum GuardVariant {
      Confirm,    // Confirm / Cancel — handler proceeds only on confirm
      Alert,      // OK only — handler already ran, dialog is informational
  }
  ```
  (Canonical signal-native shapes — including `cancel_message` → `cancel_event` — are in [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md) §6.)
- [x] **`Widget::Dialog` is already absent** from the Widget enum (never added), so nothing needs removing; `GuardVariant` is net-new. Generated code calls lumina-ui's `confirm_dialog()`/`alert_dialog()` (both exist today).

#### Inspector

- [x] **Guard section on messages**: when a widget event is bound to a `Handler` action, the inspector shows a "Require confirmation" toggle below the toast section (§1.17).
- [x] **Guard configuration**: when enabled, the section expands to show:
  - Variant picker (Confirm / Alert)
  - Title text field
  - Body message text field
  - Confirm button label (default: "OK" for Alert, "Confirm" for Confirm)
  - Cancel button label (Confirm variant only, default: "Cancel")
  - Destructive toggle (styles confirm button red — for delete/remove/clear actions)
  - Optional cancel event field (fires a different event on cancel, e.g., `DeleteCancelled`)
- [x] **Inline dialog preview**: the inspector renders a miniature preview of the configured dialog below the configuration fields, using the actual lumina-ui `confirm_dialog()`/`alert_dialog()` widget with the app theme.
- [x] **Project-level guard list**: a "Confirmation Guards" section in the Screen/Project inspector shows all configured guards, flags orphaned guards, and offers one-click "Add Guard" suggestions for unguarded destructive events.

#### Export (signal-native — see [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md))

- [x] **No `guard_for_message(&Message)`** — no message enum to match. A guarded event's wrapper `fire_<event>` simply opens the dialog: `state.ui.<event>_guard.set(true)`. The dialog itself is attached **declaratively** in `view()`: `.modal(&state.ui.<event>_guard, || confirm_dialog(title, body).danger(destructive).on_confirm(run handler + toast, then close).on_cancel(close).build())`. Doc §4.5.
- [x] **No `DialogManager` interceptor.** Presentation is declarative (lumina-ui has no imperative present/intercept API); the guard's `Signal<bool>` visibility cell lives in the generated `UiState` (`state.ui.<event>_guard`, doc §4.2), not in user-owned `app.rs`. Confirm runs `crate::app::<handler>`; cancel does nothing (or fires `cancel_event`). Backdrop-tap and Escape auto-close (silent cancel).
- [x] **`Confirm` gates, `Alert` informs.** `Confirm` defers the handler into `on_confirm` (cancel ⇒ handler never runs). `Alert` runs the handler first, then shows an acknowledge-only `alert_dialog` (doc §4.4).
- [x] **Dialog rendering** uses lumina-ui's existing `confirm_dialog()`/`alert_dialog()` + `.modal(&vis, …)` overlay modifier — **no new primitive, no dependence on §1.14** (doc §12). `navigation_demo.rs` already demonstrates the full pattern.
- [x] **Guard + toast ordering**: if an event has both, the guard fires first; the toast shows inside `on_confirm`, after the handler runs (preserved from the original intent).

#### Live Preview (§1.11 integration)

- [x] **Configured guard display**: when a guarded event fires in preview mode, show the actual configured dialog. Confirm proceeds (which may also trigger a toast). Cancel swallows or fires the cancel event.
- [x] **Alert display**: alert-variant guards show the dialog with a single OK button. The underlying event has already been processed.

#### Design Linting (§1.8 integration)

- [x] **Unguarded destructive actions**: optional lint (`Project::reaction_lints` + one-click "Add Guard" in project inspector) — if an event name matches destructive patterns (Delete, Remove, Clear, Reset) and has no confirmation guard, suggest adding one.
- [x] **Orphaned guards**: warn if a guard references an event name that no trigger fires.

#### Interactions with Other Sections

- **§1.1 Description Format**: confirmation guards extend `Project` with the `confirmation_guards` field. `Widget::Dialog` was never present (nothing to remove); `GuardVariant` is net-new.
- **§1.3 Inspector**: the guard section follows the same collapsible pattern as toast reactions.
- **§1.5 Export**: a guard lowers into the event's generated `fire_<event>` wrapper, presenting a declarative `.modal` dialog (no `guard_for_message`, no `DialogManager`); visibility lives in the generated `UiState`. `../completed/export-reactions-codegen.md` §4.5.
- **§1.11 Live Preview**: preview mode shows actual configured dialogs for guarded messages.
- **§1.14 Overlay Screens**: overlay screens are for custom-content modals; confirmation guards are for standard chrome confirm/alert dialogs.
- **§1.17 Toast Reactions**: a message can have both a guard and a toast. The guard fires first; the toast shows after confirmation.

#### Prerequisites

- §1.1 Description Format core must be complete (guards extend Project)
- §1.3 Inspector event wiring must be functional (guard section builds on the message binding UI)
- §1.5 Export must handle named events before adding guard generation
- §1.17 Toast Reactions should be designed first (guards build on the same event-reaction pattern)

### 1.19 Keyboard Shortcuts (User's App)

The builder has its own keybindings (§1.7), but there's no way for users to configure keyboard shortcuts in their exported app. Real desktop applications have extensive shortcut systems — Cmd+S to save, Cmd+Z to undo, Escape to cancel, arrow keys to navigate. These are **app-level key bindings that fire named events**, not widget events. Like toast reactions and confirmation guards, they're project-level metadata keyed to named events.

> **Signal-native re-derivation — resolved.** Like §1.17/§1.18, this was designed on the message/dispatch bus that §1.5 replaced. The mechanism is settled and implemented in [`docs/completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md): each shortcut lowers to one `.shortcut(Shortcut::…, "…", move || fire_<event>(&state))` call in the generated `main.rs` (or `crate::app::<handler>` if the event has no reactions), so a shortcut **inherits the event's guard and toast automatically** — Cmd+Delete opens the same dialog the button does. The `app.shortcut(.., || Message::…)` registration mechanics below are **superseded** (Export subsection rewritten); inspector/linting/preview intent is unchanged. **Shortcuts need no new primitive** (lumina's `Shortcut`/`Key`/`Modifier` + `AppBuilder::shortcut` all exist).

#### Core Concept

A keyboard shortcut maps a key combination to a named event. When the user presses Cmd+S in the running app, it fires `SaveDocument` — the same event a "Save" button's `on_click` might fire, running the same handler. Shortcuts and widget events are equivalent event sources. This means shortcuts automatically get any toast reactions, confirmation guards, or other event-level behavior configured in the builder.

#### Description Format

- [x] `Project` gains `keyboard_shortcuts: Vec<KeyboardShortcut>` — ordered list of app-level shortcuts. Empty by default, `serde(skip_serializing_if = "Vec::is_empty")`.
- [x] `KeyboardShortcut` struct:
  ```rust
  pub struct KeyboardShortcut {
      pub key: String,                      // "s", "z", "Delete", "Escape", "ArrowUp", etc.
      pub modifiers: Vec<ShortcutModifier>, // Platform-aware modifier keys
      pub event: String,                    // Named event to fire
  }

  pub enum ShortcutModifier {
      Cmd,    // Cmd on macOS, Ctrl on Windows/Linux (platform-mapped)
      Shift,
      Alt,    // Option on macOS
      Ctrl,   // Always Ctrl, even on macOS (rare, for terminal-style bindings)
  }
  ```
  (Canonical signal-native shapes — including `message` → `event` and the `ShortcutModifier` name — are in [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md) §6.)
- [x] `ShortcutModifier` is a small serializable description type mapped to lumina's `Modifier` at codegen: `Cmd → Modifier::Primary` (platform-mapped — Cmd on macOS, Ctrl elsewhere, matching "Cmd+S" = "the primary modifier + S"), `Ctrl → Modifier::Ctrl`, `Shift → Shift`, `Alt → Alt`. The format does not depend on lumina's `Modifier` being serializable (mirrors how `NavMode` maps to `NavPath` calls).

#### Inspector

- [x] **Shortcut field on messages**: when a widget event is bound to a `Handler` action, the inspector shows an optional "Shortcut" recorder below the handler name. Click to record a key combo (press the keys, the field captures them). Shows the formatted shortcut (e.g., "⌘S", "⇧⌘Z").
- [x] **Shortcut conflict detection**: if the recorded combo conflicts with an existing shortcut in the project (or an OS-reserved shortcut), show an inline warning naming the conflict.
- [x] **Project-level shortcut list**: a "Keyboard Shortcuts" section in the Screen/Project inspector shows all configured shortcuts — key combo (click to re-record), event name, which widget(s) also fire that event, filterable and editable.

#### Export (signal-native — see [`../completed/export-reactions-codegen.md`](../completed/export-reactions-codegen.md))

- [x] **No `Message`-producing registration.** Each `KeyboardShortcut` lowers to one `.shortcut(..)` call in the generated `main.rs` glue (after the existing Escape→back `global_shortcut`, before `.build`), routing through the same trigger path as widgets:
  ```rust
  .shortcut(Shortcut::new(Modifier::Primary, Key::S), "Save Document", {
      let state = state.clone();
      move || crate::ui::fire_save_document(&state) // ← reacting event ⇒ wrapper; else crate::app::<handler>
  })
  ```
  Construction: no modifiers → `Shortcut::key_only(Key::X)`; one → `Shortcut::new(Modifier::_, Key::X)`; many → `Shortcut::with_modifiers([..], Key::X)`. The `key: String` maps to a `Key::` variant via a known table (unknown key ⇒ `ExportError::UnknownShortcutKey`). Default `.shortcut` (text-input-aware); `.global_shortcut` opt-in is a later refinement. Doc §4.7.
- [x] **Shortcuts inherit reactions for free** — because they call `fire_<event>`, a shortcut on a guarded/toasted event gets the same dialog/toast a widget firing that event would (doc §4.8).
- [x] **Shortcut labels in UI**: widgets whose events also have keyboard shortcuts can optionally display the shortcut hint via `WidgetNode::show_shortcut_hint` (toggle in the Inspector Event card). Canvas, Live Preview, and Export render platform-aware hints via `Button::shortcut(Shortcut)` / `MenuItem::shortcut(Shortcut)`.

#### Live Preview (§1.11 integration)

- [x] **Shortcuts active in preview**: all configured keyboard shortcuts fire their bound events in preview mode (via `AppBuilder::on_shortcut_key` in `lumina-ui`). The user presses Cmd+S and sees the same toast/guard behavior as clicking the Save button.
- [x] **Shortcut overlay**: a floating `shortcut_overlay` modal (toggled via `Cmd+/` or the Preview HUD `Shortcuts (N)` button) shows all active shortcuts in preview.

#### Design Linting (§1.8 integration)

- [x] **Duplicate shortcuts**: error (`ReactionLintSeverity::Error`) if two shortcuts use the same key combo.
- [x] **Platform conflicts**: warn if a shortcut conflicts with common OS-level shortcuts (`Cmd+Q`, `Cmd+H`, `Cmd+Tab`, `Alt+F4`).
- [x] **Orphaned shortcuts**: warn if a shortcut fires an event that no widget event also fires.

#### Interactions with Other Sections

- **§1.1 Description Format**: keyboard shortcuts extend `Project` with the `keyboard_shortcuts` field.
- **§1.5 Export**: shortcut registration is generated code, plus automatic `shortcut_label()` on matching menu items/buttons.
- **§1.7 User Preferences**: the builder's own shortcuts (§1.7) and the user's app shortcuts (§1.19) are completely separate systems. The builder's shortcuts are for the builder UI; the user's app shortcuts are part of the design and get exported.
- **§1.11 Live Preview**: shortcuts are active in preview mode.
- **§1.17 Toast Reactions**: shortcuts fire messages, which trigger toast reactions normally.
- **§1.18 Confirmation Guards**: shortcuts fire messages, which trigger confirmation guards normally.
- **§1.20 Tooltips**: tooltip shortcut hints auto-populate from configured shortcuts.

#### Prerequisites

- §1.1 Description Format core must be complete (shortcuts extend Project)
- §1.5 Export must handle messages (shortcuts are another message source)
- lumina must support programmatic shortcut registration (verify API exists)

### 1.20 Tooltips

lumina-ui has tooltip infrastructure, and the builder uses it internally (palette item tooltips). But there's no way for users to add tooltips to widgets in their designs. Tooltips are ephemeral and hover-triggered — they're a **property of a widget**, not a separate widget placed on the canvas.

#### Core Concept

Any widget can have a tooltip. The user configures it in the inspector: text, optional keyboard shortcut hint, placement preference. The tooltip renders on hover at runtime using lumina-ui's tooltip system. On the canvas, tooltips are invisible (they'd fire constantly while designing); they're visible in preview mode.

#### Description Format

- [x] `WidgetNode` gains `tooltip: Option<TooltipConfig>` — default `None`, `serde(skip_serializing_if = "Option::is_none")`.
- [x] `TooltipConfig` struct:
  ```rust
  pub struct TooltipConfig {
      pub text: String,                         // Tooltip text
      pub shortcut: Option<String>,             // Optional shortcut hint (e.g., "⌘S")
      pub placement: TooltipPlacement,          // Preferred position relative to widget
  }

  pub enum TooltipPlacement {
      Above,     // Default
      Below,
      Left,
      Right,
  }
  ```
- [x] **Auto-shortcut hint**: if the widget's event also has a keyboard shortcut (§1.19), the tooltip's `shortcut` field auto-populates with the formatted key combo (when adding a tooltip or recording a shortcut on a widget with an unset hint, plus a one-click `Use <combo>` button). The user can override or clear it.

#### Inspector

- [x] **Tooltip section**: a collapsible "Tooltip" section in the inspector, available on any widget. Shows a text field for the tooltip message, a shortcut hint field, a placement picker, and a Clear action.
- [x] **Inline preview**: a small tooltip preview renders below the configuration via `Tooltip::preview_view`, showing the styled tooltip in the project's theme as it will appear at runtime.

#### Canvas

- [x] **Tooltip indicator**: widgets with tooltips show a small tooltip icon (speech bubble badge) on their selection frame — unobtrusive, visible when selected. This lets the designer see which widgets have tooltips without hovering.
- [x] **No tooltip rendering on canvas**: tooltips do NOT render on hover during design mode. They would fire constantly while selecting and editing widgets, which would be distracting. Tooltips are verified in preview mode.

#### Export

- [x] **Tooltip builder calls**: widgets with tooltips export wrapped in `lumina-ui`'s native `Tooltip::new("text")` with optional `.shortcut("⌘S")` and `.trigger(...).build()` (`Tooltip::build()` also wraps triggers that already carry an `OverlayRegistration` such as `Select` so dropdowns are preserved).
- [x] **Placement**: non-default placement exports as `.placement(Alignment::Bottom | Alignment::Start | Alignment::End)`.

#### Live Preview (§1.11 integration)

- [x] **Tooltips visible on hover**: in preview mode, hovering over a widget with a tooltip shows it with real styling, shortcut hint, delay, and placement — identical to the exported app behavior.

#### Design Linting (§1.8 integration)

- [x] **Missing tooltips on icon buttons**: optional lint (`LintRuleId::IconButtonMissingTooltip` + one-click "Add Tooltip" fix) — `IconButton` widgets without tooltips are flagged.
- [x] **Tooltip contrast**: verifies tooltip text passes contrast checks against the tooltip background across active theme poles (`LintRuleId::TooltipContrast`).

#### Interactions with Other Sections

- **§1.1 Description Format**: tooltips extend `WidgetNode` with the `tooltip` field.
- **§1.3 Inspector**: the tooltip section follows the same collapsible pattern as style overrides.
- **§1.5 Export**: tooltip builder calls are appended to widget builder chains.
- **§1.11 Live Preview**: tooltips render on hover in preview mode only.
- **§1.19 Keyboard Shortcuts**: shortcut hints auto-populate from configured shortcuts.
- **Phase 4 Accessibility**: tooltips improve accessibility — screen readers announce tooltip text as the widget's description.

#### Prerequisites

- §1.1 Description Format core must be complete (tooltips extend WidgetNode)
- §1.3 Inspector must be functional
- lumina-ui tooltip widget must support the builder pattern (`.tooltip()` on any view)

### 1.21 Form Validation

Every form in every app validates user input — required fields, email format, minimum length, numeric ranges. Without builder support, users drop to code for the most basic input checking. Validation rules are **properties of input widgets**, not separate canvas elements. Error states are reactive and conditional — a red border and error message appear when validation fails, not as permanent layout residents.

#### Core Concept

Input widgets (TextInput, TextArea, NumberInput, Select) can have **validation rules** configured in the inspector. Each rule specifies a condition and an error message. At runtime, validation runs on input change (or on blur/submit, configurable) and shows error feedback using lumina-ui's validation infrastructure. On the canvas, the designer sees a preview of the error state; in preview mode, validation runs live.

#### Description Format

- [x] `WidgetNode` gains `validation: Vec<ValidationRule>` (meaningful on `TextInput`, `TextArea`, `NumberInput`, `Select` — mirroring `repeater`) — empty by default, `serde(skip_serializing_if = "Vec::is_empty")`.
- [x] `ValidationRule` struct & `ValidationType` enum (`Required`, `MinLength`, `MaxLength`, `Pattern` backed by `regex-lite`, `Email`, `Url`, `Range { min, max }`), with finite/ordered range bounds enforced in `src/validation.rs`.
- [x] **Validation trigger**: `validation_trigger: ValidationTrigger` (`OnChange`, `OnBlur` default, `OnSubmit`), `serde(skip_serializing_if = "is_default_validation_trigger")`.

#### Inspector

- [x] **Validation section**: when an input widget (`TextInput`, `TextArea`, `NumberInput`, `Select`) is selected, a collapsible "Validation" section appears in the inspector with add/remove rule controls.
- [x] **Rule editors**: each rule card has a `select` for type, a `text_input` for the error message, and type-specific parameter editors (`number_input` for min/max length, `text_input` with live regex syntax validation for pattern, min/max `number_input` pair for range).
- [x] **Trigger picker**: `select` for validation trigger (On Change / On Blur / On Submit) below the rules list.
- [x] **Error state preview**: a `"Preview error state"` toggle in the validation section shows the widget in its error state on the canvas — red border, error message below.

#### Canvas

- [x] **Error state preview**: when the inspector's error preview toggle is on, `TextInput`, `TextArea`, `NumberInput`, and `Select` render with their error styling (red border + inline error text below from `lumina-ui`'s validation system).
- [x] **Validation badge**: input widgets with validation rules show a small shield-check icon pill on their selection frame, indicating that validation is configured.

#### Export

- [x] **Validation rules on widgets**: validated inputs export with `.validation(state.ui.validation.result(…))` plus trigger-appropriate `.on_change`/`.on_blur` wiring and per-field `Vec<FieldRule>` helpers (backed by `lumina-ui`'s `FieldRule`, `ValidationTrigger`, and `ValidationState`).
- [x] **Validation state in `UiState`**: `UiState` (embedded on `AppState` as `state.ui`) claims `pub validation: ValidationState` whenever any input has validation rules.
- [x] **Form-level validation**: screens with validated inputs emit `pub fn validate_<screen>(state: &AppState) -> bool` running all rules on that screen and returning the combined result.

#### Live Preview (§1.11 integration)

- [x] **Live validation**: in preview mode, `TextInput`, `TextArea`, `NumberInput`, and `Select` validate live according to their `ValidationTrigger` (`OnChange`, `OnBlur`, `OnSubmit`) and show real error borders/messages.
- [x] **Submit validation**: Preview HUD shows a `"Validate Form"` button on screens with validated inputs, and clicking a Primary handler button validates all inputs on the active screen before firing.

#### Design Linting (§1.8 integration)

- [x] **Unvalidated required fields**: optional lint (`LintRuleId::UnvalidatedRequiredInput` + one-click "Add Validation" fix) — flags inputs whose name/placeholder suggests required data (`email`, `password`, `name`, `url`, `phone`, etc.) with no validation rules.
- [x] **Error message contrast**: verifies validation error text passes WCAG AA contrast against surface across active theme poles (`LintRuleId::ValidationErrorContrast`).
- [x] **Error text clipping**: warns when an input's fixed height or its parent container's fixed height would clip the inline validation message (`LintRuleId::ValidationErrorClipped`).

#### Interactions with Other Sections

- **§1.1 Description Format**: validation rules extend input widget variants with the `validation` field.
- **§1.3 Inspector**: the validation section follows the same collapsible pattern as style overrides and events.
- **§1.5 Export**: validation builder calls and `ValidationState` scaffolding are new generated code.
- **§1.11 Live Preview**: validation runs live in preview mode.
- **§1.13 Repeaters**: input widgets inside repeaters can have validation rules — each repeated instance validates independently. Export generates per-item validation state.
- **§1.16 Node States**: a form container could use node states for form-level states (editing / submitting / submitted), with validation gating the transition from editing to submitting.
- **§1.18 Confirmation Guards**: form submission can combine validation (all fields pass?) with a confirmation guard (are you sure?) — validation runs first, guard fires only if validation passes.

#### Prerequisites

- §1.1 Description Format input widget variants must exist
- §1.3 Inspector must be functional
- lumina-ui validation infrastructure must support the builder pattern (`.validation()` on input widgets)

---

## Phase 2: Asset Management

First-class support for images and icons in designs.

### 2.1 Image Support

- [x] Drag images from the system file browser onto the canvas (PNG, JPEG, SVG, WebP, GIF, BMP, TIFF, ICO) — uses lumina's OS file drop (`FileDropHandler` + `App::on_file_drop`) with a live canvas drop-target overlay
- [x] Image properties in inspector: `select` for fit mode (contain, cover, fill, scale-down), `color_picker` for tint (`ColorMatrix`), `number_input` for corner radius, `text_input` for alt text, plus Browse/Re-link file picker
- [x] Images stored as project-relative paths in the description format (external dropped/browsed files copy into `<project_dir>/assets/` with byte-identical deduplication)
- [x] Thumbnail preview in inspector and live rendering on canvas & Live Preview via `lumina-ui`'s `image_bytes()` and `View::svg_image()`

### 2.2 Icon Browsing

- [x] Icon picker panel (`Icons` tab in left sidebar): set selector + `text_input` search + `list_view` browse from registered `IconSet`s (`lumina-ui`'s `EmbeddedIconSet`)
- [x] `draggable` icons — drag onto canvas containers to insert `Widget::Icon`, or drop onto / click while selecting `Button`, `IconButton`, `Icon`, `Menu`, or `TreeView` to assign icon slots
- [x] Icon properties in inspector: live preview, `"Icons"` quick jump, `number_input` for size, `color_picker` for tint, plus per-item icon slots on `Menu` and `TreeView`
- [x] Bundled **Lucide** (71 stroke icons) and **Material** (40 filled icons) sets plus user-provided SVG directories (`Project::icon_dirs`) with folder picker and hot-reload

### 2.3 Project Asset Sidebar

- [x] `tree_view` (`Assets` tab in left sidebar) listing all images and icons used in the current project with usage counts, click-to-reveal widget navigation, and draggable image entries
- [x] Broken reference detection (warning count on tab + sidebar banner + broken canvas/inspector placeholders) with a `dialog_shell` Re-link modal updating all usages in one undoable edit
- [x] Asset deduplication: same image or icon referenced from multiple widgets shares one `const ASSET_*: &[u8] = include_bytes!("../assets/...");` in exported `src/ui.rs`
- [x] Export produces an `assets/` directory alongside generated code (`src/ui.rs`, `src/app.rs`, `src/main.rs`) and wires project-relative resolution from both Export to Rust and Build & Distribute

---

## Phase 3: Design Tokens & Reactive Theming

Themes aren't static files — they're reactive signals that propagate across the entire design.

### 3.1 Token System

- [x] Define a design token vocabulary (`src/tokens.rs`): colors (19 semantic roles + `$palette`), spacing (`xs..xxl` + custom `ProjectTokens::spacing`), radii (`none..full` + custom `ProjectTokens::radii`), typography (all 10 `TextTier` ramp tokens), shadows (`ShadowToken` `none..xl` resolved via `theme.shadow_preset`), opacity (`opaque..ghost` + custom `ProjectTokens::opacity`), plus unified listing of named project materials
- [x] Tokens are named (`primary`, `surface-radius`, `body-text`, `shadow-md`, `muted`) and resolved live through the active theme & `ProjectTokens` across Canvas, Live Preview, Inspector, Design Lint, and Rust codegen (`theme.colors().*`, `Space::*`, `Radius::*`, `theme.shadow_preset(ShadowLevel::*)`, `TOKEN_*` constants)
- [x] Widgets reference tokens, not raw values — Inspector binds Colors, Padding, Margin, Gap, Corner Radius, Shadow, Opacity, Typography, and Materials to named tokens; changing any token updates every consumer across every screen
- [x] Token inspector (`src/token_inspector.rs`, `Tokens` tab in left sidebar): `tree_view` of all tokens in the active theme with visual preview chips, consumer usage sub-rows with click-to-reveal navigation, pinned inline editors + quick-bind actions, custom token creation/deletion, and live canvas propagation outlining

### 3.2 Custom Theme Builder

- [x] **Live theme runtime & export foundation** (`lumina-ui` `ed390ff`, `lumina-builder` `0b3cc7c`, `8a7de9b`): `ThemeConfig` / `CustomTheme` TOML & JSON serialization with sparse `base` inheritance, `$palette`/`$material` refs, `ProjectCustomTheme` on `Project`, live builder-chrome and canvas theming, and `src/theme.toml`/`json` crate export.
- [x] **Perceptual token derivation & cascade (`lumina-ui` `a8f18ba`)**: OKLCH color math + WCAG contrast helpers, optional `[seed]` macro parameters, and semantic-to-widget sub-theme cascading so editing core tokens updates un-overridden widget sub-themes automatically.
- [x] **Dedicated Theme Editor MVP (`WorkspaceMode::Theme`, Slice 1)**: 3-pane studio view with **DNA** macro controls, **Tokens** paired surface/ink matrix with 8-pair Contrast Health Header + auto-fix, composed 4-zone **Specimen** + **Current Screen** + live TOML/JSON drawer, and sparse export/copy.
- [x] **Theme Editor Deep Polish (Slice 2)**: targeted **Widgets** override tab with `$materials` linkage to §1.15, bidirectional specimen cross-highlighting, `split_view` Side-by-Side Diff, `$palette` manager, and live builder-chrome preview toggle.
- [x] **Paired Light/Dark Themes & Contrast Health (Slice 3)**: optional `ProjectCustomTheme::dark_source` exporting `ThemeContext::new(light, dark)` + dark `index.html` media query, Light/Dark pole switcher & `Paired Pole` Split Diff, and status-bar contrast warning pill jumping directly to the contrast audit.

See [`../completed/theme-editor.md`](../completed/theme-editor.md) for the full architecture, cascade map, UX spec, and completed slices (Slices 0–3).

### 3.3 Reactive Propagation

- [x] Token values are `Signal<T>` under the hood (`ReactiveTokenStore` with per-category reactive signals + monotonic revision) — changes propagate instantaneously without rebuilding unrelated domains
- [x] Designer tweaks a corner radius, spacing, color, shadow, type size, or opacity token and every widget using that token updates immediately across every screen and artboard
- [x] Batch token edits (`BatchEditOp` in `src/tokens.rs` + collapsible Batch drawer in `src/token_inspector.rs`): "Borders −1px / +1px", "Radii ±2px", "Space ×0.85 / ×1.15", "Type ±1px", "Alpha −10%", and one-click "Tokenize Matching Raw Values" — each as a single undoable operation with live impact counts
- [x] Theme switching and token updates animate smoothly between visual token values using Lumina's native cross-rebuild `View::style_transition(...)` (`BaseStyleTransition`), driven by the project theme's `motion_profile().transition()` and respecting `reduced_motion`

---

## Phase 4: Accessibility Auditing

Built-in, live, visual accessibility verification. A design tool that doesn't help you ship accessible UIs is shipping a footgun — this belongs right after the core tool is functional, not as an afterthought. Builds naturally on Phase 3's token system (contrast and theme health checks need token-level awareness).

### 4.1 Live Overlay

- [x] Toggle an accessibility overlay on the canvas (`View > Show Keyboard Navigation Overlay`, toolbar button, shortcut)
- [x] Shows focus order as numbered badges on focusable widgets (`src/focus_overlay.rs`)
- [x] Visualizes focus ring paths between widgets (directional arrows, reading-order backtrack warnings, overlay focus-trap banners)
- [x] Screen reader announcement preview: see what a screen reader would say for each widget (on-canvas selected callout, floating HUD announcement readout strip, and Inspector Accessibility live preview)

### 4.2 Automated Checks

Builds on the design linting foundation from [§1.8](#18-design-linting) with deeper, accessibility-specific analysis:

- [x] Missing role or label detection (flagged live as you place widgets in `src/design_lint.rs`: `MissingAccessibleLabel`, `MissingAccessibleRole`, `IconButtonMissingTooltip`, `UnvalidatedRequiredInput`, with one-click fixes)
- [x] Color contrast checking against WCAG AA/AAA thresholds (`TextContrast`, `TextContrastAaa`, `ColorBlindContrast` with linear-RGB deuteranopia, protanopia, and tritanopia simulation + one-click nudges)
- [x] Touch target size validation (`TouchTargetTooSmall`: 44×44pt on phone/tablet/mobile artboards, 24×24px on desktop, with one-click resize fix)
- [x] Keyboard navigation completeness: flag widgets reachable by mouse but not by keyboard (`MouseOnlyInteraction` + `FocusOrderBacktrack`, with one-click `MakeKeyboardFocusable` fix)

### 4.3 Simulation Modes

- [x] Screen reader simulation: keyboard-only navigation in Live Preview (`Tab`/`Shift+Tab`/`Enter`/`Space`/`Esc`, pointer shield, VoiceOver-style caption panel, announcement history log, and opt-in desktop OS TTS audio)
- [x] Reduced motion preview: disables screen transitions, overlay entrance/exit animations, spinner animation, and sets `MotionPreference::Reduce`
- [x] High contrast preview: applies `HighContrastTheme` (light/dark) in Live Preview and Canvas
- [x] Large text preview: scales theme typography and explicit `font_size` overrides to 200% (`WCAG 1.4.4`) in Live Preview and Canvas (plus GPU `ColorMatrix` Deuteranopia/Protanopia/Tritanopia vision simulation)

### 4.4 Audit Reports

- [x] Generate an accessibility audit report for the current design (`src/a11y_audit.rs` + `src/a11y_report_dialog.rs`)
- [x] Per-widget pass/fail/warning with WCAG criterion tags, screen reader announcements, CVD contrast ratios, and specific remediation steps
- [x] Export report as standalone HTML5, standards-compliant PDF 1.4, or JSON for stakeholder review
- [x] CI integration: headless `lumina-builder audit <path> [--level aa|aaa] [--fail-on fail|warning] [--format text|json|html|pdf] [--output <path>] [--baseline <report.json>]` with headless layout measurement and regression exit codes

### 4.5 AI Accessibility Assistant

Extends the rule-based checks above with AI-powered contextual understanding (depends on AI integration infrastructure — see `VISION.md`):

- AI reviews the widget tree and flags accessibility issues: missing labels, broken focus order, insufficient contrast
- Suggests fixes: "This button has no label — based on its position and icon, suggest 'Close dialog'"
- Batch-fix mode: apply all suggested accessibility improvements in one action

---

## Phase 5: Live Connect (§5.1–5.3 ✅)

Inspect and edit running Lumina applications from the builder.

### 5.1 Inspector Protocol ✅

- [x] `WidgetSnapshot`: serialized widget tree from a running app (with `ViewId`, role, label, text, value, bounds, padding, margin, and state flags)
- [x] `InspectorCommand` & `ProtocolMessage::SelectionChanged`: builder ↔ app highlight, select, clear selection, request snapshot, and bidirectional selection sync
- [x] WebSocket transport via `lumina-devtools` crate with configurable ports (`AppBuilder::devtools_port`, `LUMINA_DEVTOOLS_PORT`, default `9229`) and automatic highlight cleanup on disconnect

### 5.2 Runtime Inspection ✅

- [x] Connect to running app via toolbar **Connect** dialog (`ws://localhost:9229` or custom host/port); active `Live :<port>` pill persists while switching freely across design workspaces
- [x] Dedicated 3-pane Live Connect view (`Live Widget Tree | Live Layout Wireframe Map | Live Inspector`) leaving the design canvas and project untouched
- [x] Live Widget Tree with search filtering, animated expand/collapse, two-axis scrolling for deeply nested hierarchies, `focus` badges, and structural-path tracking across `ViewId` rebuild churn
- [x] Bidirectional picking: hover/click in Builder's tree or wireframe map draws the remote box-model highlight overlay in the running app; `F12` pick in the running app selects the widget and expands its ancestors in Builder
- [x] Live Inspector showing Identity + breadcrumb, Box Model diagram, Layout geometry, and Content & Accessibility state

### 5.3 Live Editing ✅

- [x] Typed `LiveProperty` / `LiveStyleSnapshot` protocol, `#[non_exhaustive]` wire types, and `RequestNodeStyle` / `SetProperty` / `ClearProperty` / `ClearAllProperties` commands in `lumina` + `lumina-devtools`
- [x] Keyed runtime style/text override patching in `lumina::ViewTree` (survives `set_root` & `patch_subtree`, restores tokens/base values on clear, auto-clears on disconnect in `lumina-ui`)
- [x] Builder Live Inspector editing UI, diff/reset controls, and "Copy Rust" snippet export (Slice B)

See [live-connect.md](../completed/live-connect.md) for the architecture, workflow, and Slice A / Slice B details.

---

## Phase 6: Hot Reload & Scripting

Rapid iteration on behavior without full recompilation.

### 6.1 Callback Scripting Layer

- Embed a lightweight scripting runtime (Rhai or Lua) for callback prototyping
- Write callbacks in script during development — instant feedback, no compile wait
- Full access to app state and widget signals from script
- "Promote to Rust" button: export script callback as a native Rust match arm

### 6.2 Hot Reload Pipeline

- Watch `app.rs` for changes, recompile incrementally, hot-swap the changed event handlers
- Visual diff: highlight which widgets' behavior changed after a reload
- Error overlay: compilation errors shown inline on the canvas near the affected widget
- Fallback: if hot reload fails, graceful restart with state preservation

---

> **Phases 7–11** (AI wiring, state machines, collaboration, marketplace, multi-target export) have been moved to [`VISION.md`](VISION.md). They inform architectural decisions but are not part of the active roadmap.

## Upstream Dependencies (lumina-ui Phase 5)

Widgets and features from lumina-ui Phase 5 that the builder can adopt. Completed items have Studio theme overrides in `StudioTheme`.

| Feature | lumina-ui Phase | Status | Builder Impact |
|---|---|---|---|
| Toolbar widget | 5.3 | ✅ Available | `toolbar()` with `ToolbarItem` enum — replaces `hstack` + `icon_button` workaround |
| Status bar widget | 5.3 | ✅ Available | `status_bar()` with left/center/right sections — replaces manual `hstack` + `label` |
| Breadcrumb widget | 5.3 | ✅ Available | `breadcrumb()` for project path display |
| Badge / Chip widget | 5.3 | ✅ Available | `badge()` for lint issue counts, `chip()` for filter tags |
| Shortcut label / overlay | 5.3 | ✅ Available | `shortcut_label()` for keybinding display, `shortcut_overlay()` for cheat sheet |
| Drag-and-drop widgets | — | ✅ Available | `draggable()`, `drop_zone()`, `drag_preview()` — themed DnD for palette-to-canvas |
| Shadow & elevation presets | 5.2 | ✅ Available | `ShadowLevel` / `ShadowPreset` system — StudioTheme overrides zero shadows for True Black/High Contrast |
| Tooltip enhancements (rich, interactive, arrows) | 5.6 | ✅ Available | Interactive tooltips with grace period, callout arrows, theme-driven styling |
| Dialog theme | — | ✅ Available | `DialogTheme` for styled confirm/alert/input dialogs |
| High Contrast theme (upstream) | — | ✅ Available | `HighContrastTheme` in lumina-ui; builder has its own Studio High Contrast variant |
| Shared element transitions | 5.4 | Not yet | Would improve canvas-to-inspector navigation feel; not blocking |

All available features have Studio theme overrides implemented. Shared element transitions remain the only unshipped item.

---

## Milestones Summary

| Phase | Name | Key Deliverable | Status |
|-------|------|----------------|--------|
| 0 | Prerequisites | lumina-ui widgets + lumina drag-and-drop | ✅ Complete |
| 1 | Core Builder | Description format, canvas, inspector, palette, export, workspace shell, editing operations, user preferences, design linting, build & distribute, artboards, repeaters & data binding, overlay screens, material editor, toast reactions, confirmation guards, keyboard shortcuts, tooltips, form validation | ✅ Complete |
| 2 | Assets | Image/icon management, project asset sidebar | ✅ Complete |
| 3 | Design Tokens | Reactive theming, custom theme builder, signal-driven tokens | ✅ Complete |
| 4 | Accessibility | Live auditing overlay, simulation modes, audit reports & headless CI (§4.1–4.4 complete; §4.5 AI assistant deferred) | ✅ §4.1–4.4 Complete |
| 5 | Live Connect | Runtime inspection, live style editing, and Trace Scope | ✅ Complete |
| 6 | Hot Reload | Scripting layer, incremental recompilation | Not started |

Phases 7–11 (AI wiring, state machines, collaboration, marketplace, multi-target export) are documented in [`VISION.md`](VISION.md).
