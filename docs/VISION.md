# Lumina Builder — Long-Term Vision

These are stretch goals and future directions for the builder. They are not part of the active roadmap (see `IMPLEMENTATION_PLAN.md` for Phases 1–6) but inform architectural decisions made today.

---

## AI-Assisted Wiring

Context-aware code generation for callbacks, leveraging the builder's complete knowledge of the widget tree.

### Contextual Callback Generation

- Select a widget and describe intent in natural language: "submit the form"
- The AI has full context: every widget, every signal, every named field, all type information
- Generates a complete event-handler body — not speculative AI, but constrained code generation with full type information
- Diff preview before accepting: see exactly what will be inserted into `app.rs`

### Design-from-Description

- Describe a screen in natural language: "a settings page with a theme picker, font size slider, and save button"
- AI generates the description format nodes, placed and styled appropriately
- User refines visually — AI gets you 80%, you polish the last 20%

### Integration Model

- Local-first: runs against a local model or API with the project context
- No data leaves the machine unless the user explicitly opts into a cloud model
- Context window contains: description format JSON, the `AppState` and handler signatures, existing `app.rs` logic, theme token definitions
- Model-agnostic: works with any LLM that supports structured output (tool use / function calling)

---

## Visual State Machine Editor

Complex interactions as drawable state machines. Basic screen-to-screen navigation is handled in Phase 1 (screens + `NavigateTo` events). This phase adds visual flow editing, conditional guards, intra-screen state changes, and animated transitions — the jump from "click button, go to page" to "design complex interactive flows visually."

### State Machine Graph

- Node-and-edge editor: states are nodes, transitions are directed edges
- Each state maps to a visual configuration (which widgets are visible, what values they display, which theme variant)
- Each transition maps to an event (the trigger) and a handler (the logic)
- Supports guards: conditional transitions based on app state

### Multi-Step Flow Design

- Wizard/form flows: define step order, validation gates, back/forward navigation
- Each step is a state with its own widget visibility and layout
- Designer configures per-step visuals; developer fills in validation and submission logic
- Progress indicator auto-generated from the state count

### Animation Choreography

- Transitions between states can define animation sequences
- Timeline editor: which properties animate, with what easing, in what order
- Staggered animations: "these three cards enter one after another with 100ms delay"
- Uses Lumina's `Transition` system under the hood — no custom animation runtime

### Code Generation

- State machine exports as an `enum State` + transition function
- Each state variant stores its associated data
- Integrates with the event handlers: a handler advances the state (e.g. `state.flow.set(State::Next)`) and the view reacts
- Generated code is readable and editable — not a black box runtime

---

## Live Collaboration

Real-time multi-user editing on the same design.

### CRDT Foundation

- Represent the description format as a CRDT (conflict-free replicated data type)
- Each node and property is an individually addressable CRDT register
- Tree structure operations (insert child, move node, delete node) use a tree-aware CRDT algorithm
- Local-first: all edits are instant, sync happens in the background

### Presence & Awareness

- Cursor sharing: see other users' selections and cursor positions on the canvas
- Colored selection rings per collaborator
- Avatar indicators on nodes being edited by others
- Viewport sharing: "follow" another user's view

### Transport

- Peer-to-peer for local network (mDNS discovery)
- Relay server for remote collaboration
- Offline support: edits queue locally and merge when reconnected
- Conflict resolution is automatic (CRDT guarantee) — no manual merge required

### Designer + Developer Workflow

The core use case: designer and developer working simultaneously.

- Designer drags a panel, developer sees it appear in real time
- Developer wires an event name, designer sees the interaction indicator appear
- Split roles: design-mode (full canvas editing) and wire-mode (event naming + preview only)
- Activity feed: "Alex added a Save button", "Jordan wired SaveClicked"

---

## Component Marketplace

Shareable, themed, accessible widget packages.

### Package Format

- A component is a description format subtree + optional Rust logic module
- Metadata: name, version, author, description, preview image, supported themes
- Components declare their theme token dependencies (not hardcoded colors)
- Distributed as `.lumina-component` archives (JSON + assets + optional `.rs`)

### Registry

- Central registry: browse, search, and install components
- `lumina add datepicker` from the command line
- In-builder marketplace panel: search, preview, one-click install
- Versioning and dependency resolution

### Community Ecosystem

- Publish from the builder: right-click a subtree -> "Publish as component"
- Automatic theme adaptation: components use tokens, so they work with any theme
- Accessibility requirements enforced: components must pass the accessibility audit to publish
- Rating and review system

---

## Target-Agnostic Export

Same design, native output per platform.

### Export Target Abstraction

- The description format is the universal intermediate representation
- Each export target is a code generator plugin
- Core target: Lumina/Rust (the primary, highest-fidelity target)
- Export targets can declare unsupported features (graceful degradation, not silent breakage)

### Web Target (HTML/CSS/JS)

- Generate semantic HTML with CSS custom properties mapped from theme tokens
- Event wiring generates JavaScript event listeners or framework bindings (React, Svelte, Vue)
- Responsive layout mapped from Lumina's flexbox model
- Accessibility attributes (ARIA) generated from the description format's roles and labels

### Native Mobile Targets

- **SwiftUI**: generate `View` structs, `@State` properties, theme mapped to SwiftUI modifiers
- **Jetpack Compose**: generate `@Composable` functions, `MutableState`, Material theme mapping
- Both targets respect platform conventions (navigation patterns, system UI integration)

### Fidelity Reporting

- Before export, show a fidelity report: which features map 1:1, which degrade, which are unsupported
- Per-widget compatibility matrix across targets
- Suggested alternatives for unsupported features
