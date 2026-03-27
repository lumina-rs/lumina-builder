# Sidebar Panels UX Review

Review of the three sidebar panels (palette, inspector, screen list) and workspace layout. Conducted 2026-03-26 against the UX patterns guide (`../lumina-ui/docs/UX_PATTERNS.md`).

---

## What's Good

**Palette** is the strongest panel. Category expand/collapse uses `on_click` correctly. Widget items are both clickable (click-to-add) and draggable, using the right event type for each. Search filtering auto-expands matching categories. Tooltips use a shared delay group. Scroll is properly implemented with `flex_grow(1.0)` + `min_height(0.0)`.

**Inspector** state caching is well-designed — `EditorCache` keyed by node ID prevents text fields from resetting on unrelated reactive rebuilds. The scroll setup matches the palette pattern. Empty/multi-selection states have clear messaging.

**Layout** constraints on the split views are reasonable — min/max bounds prevent either sidebar from collapsing to uselessness or dominating the canvas.

---

## Issues

### 1. `on_pointer_down` throughout the inspector and screen list

**Severity:** High — breaks keyboard activation, breaks press-drag-cancel
**Effort:** Low
**UX rule violated:** Use `on_click` for discrete actions (`UX_PATTERNS.md` §1)

The inspector has 7 `on_pointer_down` handlers for things that should be `on_click`:
- Toggling booleans (`inspector.rs:1178`)
- Cycling dimensions (`inspector.rs:1520, 1579`)
- Adding edges (`inspector.rs:1654`)
- Adding/removing events (`inspector.rs:1937, 1983, 2189, 2217`)

The screen list uses `on_pointer_down` for:
- Screen selection (`workspace.rs:631`)
- "+ Screen" button (`workspace.rs:649`)

None of these are drag operations. Users cannot press, drag away, and release to cancel. Keyboard activation (Enter/Space on focused element) won't fire these handlers.

**Fix:** Replace all with `on_click` or `on_click_event` (where `EventResult` is needed).

---

### 2. Zero accessibility across all three panels

**Severity:** High — panels are invisible to assistive technology
**Effort:** Medium

Not a single `role()` or `label()` in `workspace.rs`, `palette.rs`, or `inspector.rs`. Specifically:

- Screen list items are interactive views with no `Role::ListItem` or labels
- Screen list container has no `Role::List`
- Palette category headers are clickable with no `Role::Button`
- Palette widget items have no role or label
- Inspector section headers ("Properties", "Style Overrides", "Events") are visual only — no `Role::Heading`
- Inspector property editors have no label association
- No panel-level `Role::Navigation` or `Role::Region` on any sidebar

**Fix:** Systematic pass adding roles and labels to all interactive and structural elements.

---

### 3. No keyboard navigation in the screen list

**Severity:** Medium — keyboard users can't switch screens
**Effort:** Medium
**UX rule violated:** Arrow keys for linear navigation (`UX_PATTERNS.md` §7)

The screen list is a vertical list of clickable items with no `on_key_down` handler. Users cannot press Up/Down to navigate between screens. The palette also has no keyboard navigation between categories or widget items.

**Fix:** Add `on_key_down` handler with Up/Down arrow support, matching the pattern used in the preferences dialog sidebar.

---

### 4. Screen list is fixed at 200px

**Severity:** Low — works for typical projects
**Effort:** Low

Hardcoded `height(200.0)` at `workspace.rs:674`. A project with 2 screens wastes vertical space that could go to the widget palette. A project with 15 screens can't show them all without scrolling through a small viewport. This height doesn't scale with theme density.

**Fix:** Either make it a proportion of the sidebar height, make it collapsible, or at minimum scale with density (`200.0 * density`).

---

### 5. Screen items aren't clearly interactive

**Severity:** Medium — items look like static text
**Effort:** Low

Screen list items are `label()` views with a pointer handler but:
- No `cursor(CursorStyle::Pointer)` — the cursor doesn't change on hover
- No hover state — no background change or text color shift on hover
- Only the active screen gets a highlight (`primary.with_alpha(0.1)`)

Compare to palette widget items which have `cursor(CursorStyle::Pointer)` and clear visual feedback. Screen items look like static text until clicked.

**Fix:** Add `cursor(CursorStyle::Pointer)`, `hover_style` with subtle background, and consistent styling with the palette's interactive items.

---

### 6. Inspector doesn't scroll to top on selection change

**Severity:** Medium — disorienting after switching selection
**Effort:** Low

When the user clicks a different widget on the canvas, the inspector rebuilds with new content but the scroll position persists from the previous selection. If the user was scrolled to the Events section of a complex widget and then selects a simple Label, they see empty space below the short property list. They have to manually scroll up to see the widget name and properties.

**Fix:** Reset scroll offset to 0 in `InspectorState::build()` when the selected node ID changes (detectable via the cache invalidation check).

---

### 7. No feedback when palette click-to-add targets a container

**Severity:** Low — power user issue
**Effort:** Medium

`add_widget_to_project()` in `palette.rs` silently adds to the first selected container, or falls back to the root. The user gets no indication of where the widget landed. If two containers are selected, it picks the first one found — which may not be the one the user intended.

**Fix:** Flash or briefly highlight the target container on the canvas after insertion. For ambiguous multi-selection, either add to the most recently selected container or show a disambiguation prompt.

---

## Summary

| # | Issue | Severity | Effort | Files |
|---|-------|----------|--------|-------|
| 1 | `on_pointer_down` → `on_click` | High | Low | `inspector.rs`, `workspace.rs` |
| 2 | No accessibility roles/labels | High | Medium | `workspace.rs`, `palette.rs`, `inspector.rs` |
| 3 | No keyboard nav in screen list | Medium | Medium | `workspace.rs` |
| 4 | Fixed 200px screen list | Low | Low | `workspace.rs` |
| 5 | Screen items not visually interactive | Medium | Low | `workspace.rs` |
| 6 | Inspector scroll not reset on selection | Medium | Low | `inspector.rs` |
| 7 | No add-to-container feedback | Low | Medium | `palette.rs`, `canvas.rs` |
