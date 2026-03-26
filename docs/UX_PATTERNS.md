# UX Patterns Guide

How features in Lumina Builder should **behave** — interaction models, event handling, state management, accessibility, and structural conventions. This is the behavioral counterpart to `DESIGN_SYSTEM.md` (which covers how things look).

Every rule here exists because the wrong choice was made at least once.

---

## 1. Event Handling

### Use `on_click`, not `on_pointer_down`

Buttons, tabs, menu items, and any element where the user performs a discrete action must use `on_click()`. Never `on_pointer_down()` for these.

**Why:** `on_click` fires on pointer-up after a pointer-down on the same element. This lets users press, drag away, and release to cancel — standard across every OS and toolkit. `on_pointer_down` fires immediately on press with no escape hatch. It also means keyboard activation (Enter/Space on a focused button) won't work.

**When `on_pointer_down` is correct:**
- Drag initiation (canvas items, palette drag-to-canvas)
- Press-and-hold interactions (long press to reveal)
- Capturing pointer state before drag threshold is evaluated

```rust
// Correct: button action
widgets::button("Save").build().on_click(|| save())

// Correct: drag initiation
view.on_pointer_down(|e| { start_drag(e); EventResult::Consume })
```

### EventResult: Consume vs Propagate

- **Consume** when you handled the event and nothing else should react to it (button clicked, key handled, drag started).
- **Propagate** when the event isn't relevant to this handler (unrecognized key, event outside your concern).

Never consume events you didn't handle — it silently breaks parent handlers.

---

## 2. Save Models

There are two valid save models. Pick one per context; never mix them.

### Model A: Apply Immediately (no save button)

Changes take effect as the user makes them. No Save/Cancel buttons. Closing the UI is not destructive.

**Use for:** settings that are cheap to change and easy to undo (theme switching, toggle preferences, canvas grid visibility).

**Example:** macOS System Settings, VS Code settings.

### Model B: Explicit Save/Cancel with Snapshot

Changes are previewed live but not persisted until the user explicitly saves. Cancel reverts to the state when the dialog opened.

**Use for:** settings that write to disk, affect project state, or are tedious to undo manually.

**Implementation pattern:**
1. Snapshot current state when the dialog opens.
2. Signal changes apply immediately (live preview).
3. **Save** persists to disk and closes.
4. **Cancel** reverts all signals to the snapshot and closes.
5. **Any other close path** (Escape, click outside, keyboard shortcut) acts as Cancel.

```rust
// On open
self.open_snapshot.set(Some(self.to_settings()));

// On Cancel / close
if let Some(snapshot) = self.open_snapshot.get() {
    self.apply_settings(&snapshot);
}
self.visible.set(false);
```

### What's never valid

- **Save on close with no cancel path.** If the user can't undo, they need an explicit choice.
- **"Done" as the only button.** "Done" is ambiguous — does it save or just close? Use "Save" when persisting, "Close" when not.
- **Persisting on every signal change.** Disk I/O on every keystroke is wasteful and makes cancel impossible.

---

## 3. Dialogs and Modals

### Every modal needs a cancel path

If a modal changes state, the user must be able to back out. This means:
- A visible Cancel button (or Close/X for non-destructive modals).
- Escape key dismisses (Modal handles this automatically).
- Clicking outside dismisses (acts as Cancel if state was changed).

### Dialog structure

```
+-- Header (title + action buttons) --------+
|  Separator                                 |
+-- Body ------------------------------------+
|  Content (scrollable if needed)            |
+-- Separator --------------------------------+
+-- Footer (secondary actions) ---------------+
```

- **Title** is a noun or noun phrase ("Preferences", "Export Settings"), not a verb.
- **Primary action** (Save, Export, Confirm) is a Primary button, placed trailing (right side).
- **Cancel** is a Ghost button, placed before the primary action.
- **Destructive actions** (Delete, Reset All) go in the footer, separated from the primary flow.

### Fixed layout, not resizable

Preference dialogs, confirmation dialogs, and settings panels use fixed dimensions scaled by theme density. Don't use `split_view` for fixed navigation — it implies resizability that adds complexity for zero benefit. Use `hstack` with a fixed-width sidebar.

```rust
// Wrong: resizable divider for 3 static items
split_view(sidebar, content).ratio(&signal).build()

// Right: fixed sidebar
hstack(vec![sidebar, divider, content]).build()
```

### Scale with density

Dialog dimensions must respect the theme's density scale. A 600x480 dialog at Compact density should grow proportionally at Large/ExtraLarge.

```rust
let density = theme.density().scale;
let dialog_w = (600.0 * density).round();
let dialog_h = (480.0 * density).round();
```

---

## 4. Widget Selection

### Choose the right widget for the structure

| Content | Widget | Not this |
|---------|--------|----------|
| 3-5 fixed navigation items | `hstack`/`vstack` with click handlers | `split_view`, `tabs` |
| Resizable panes with meaningful content on both sides | `split_view` | Fixed-width hstack |
| Scrollable list of items | `scroll_view` wrapping a `vstack` | `overflow(Hidden)` (clips without scroll) |
| User text entry | `text_input` | Raw view with key handlers |
| On/off toggle | `toggle` | Checkbox (use for multi-select) |
| Choose one from 3-7 options | `select` dropdown | Radio group (use for always-visible choices) |
| Choose one from 2-3 always-visible options | Radio group | Select (overkill, hides options) |

### Don't ship non-functional UI

If a feature isn't implemented, don't render its UI. A search bar that doesn't filter is worse than no search bar — it looks broken, not incomplete. Keep the TODO in code comments or the implementation plan, not in the rendered interface.

```rust
// Wrong: renders UI that does nothing
let search = text_input(&self.search).placeholder("Search...").build();

// Right: add it when the filtering logic exists
// TODO: search/filter (§1.7 in IMPLEMENTATION_PLAN.md)
```

---

## 5. Scrolling and Overflow

### Content that might overflow must scroll

If a container has bounded height and variable content, wrap the content in `scroll_view`. `overflow(Hidden)` clips without scrolling — content below the fold becomes unreachable.

This is especially important for:
- Dialog content panels (content grows with density)
- Inspector property lists
- Any vstack inside a fixed-height container

```rust
// Wrong: clips content
let panel = vstack(items).build()
    .with_style(|s| s.overflow(Overflow::Hidden));

// Right: scrollable
let panel = scroll_view(vstack(items).build())
    .key_prefix("panel-scroll")
    .build();
```

---

## 6. Keyboard Navigation

### Arrow keys for linear navigation

Any list of items that the user navigates (sidebar categories, tree nodes, list items) must support arrow key navigation:

- **Up/Down** (or Left/Right for horizontal layouts) to move between items.
- Movement wraps or clamps at boundaries (don't silently do nothing).
- The active item updates immediately — no confirmation step needed.

```rust
.on_key_down({
    let selected = signal.clone();
    move |e: &KeyEvent| {
        let Some(key) = e.key() else {
            return EventResult::Propagate;
        };
        match key {
            Key::Down => { /* advance */ EventResult::Consume }
            Key::Up => { /* retreat */ EventResult::Consume }
            _ => EventResult::Propagate,
        }
    }
})
```

### Tab for focus movement

Don't override Tab for navigation within a component. Tab moves focus between components (text inputs, buttons, controls). Arrow keys navigate within a component (list items, tabs, menu items).

---

## 7. Accessibility

### Minimum requirements for every interactive element

Every interactive view needs:
1. **`role()`** — what kind of element it is.
2. **`label()`** — what it represents, as text a screen reader would speak.

| Element | Role | Label |
|---------|------|-------|
| Modal/dialog container | `Role::Dialog` | Dialog title ("Preferences") |
| Navigation sidebar | `Role::Navigation` | Purpose ("Settings categories") |
| Tab/category item | `Role::Tab` | Tab name ("Appearance") |
| Tab content area | `Role::TabPanel` | Active tab name |
| Button | Set by `widgets::button` | Set by button label |
| Toggle | Set by `widgets::toggle` | Set by toggle label |
| Text input | Set by `widgets::text_input` | Set by placeholder/label |

Widgets from `lumina-ui` (button, toggle, text_input, select, etc.) set their own roles and labels. You only need to add them manually for **custom interactive views** — containers with click handlers, category sidebars, custom controls.

### Labels describe function, not appearance

```rust
// Wrong
.label("blue rectangle")

// Right
.label("Color scheme selector")
```

---

## 8. Form Layout

### Label + control rows

Use a consistent layout for labeled form controls:

```rust
fn pref_row(label_text: &str, control: View, ...) -> View {
    hstack(vec![
        label(label_text).build()
            .with_style(|s| s.min_width(120.0).flex_shrink(0.0)),
        control.with_style(|s| s.flex_grow(1.0)),
    ])
    .gap(8.0)
    .build()
    .with_style(|s| s.width_percent(100.0).align(AlignItems::Center))
}
```

Key rules:
- Labels use `min_width` + `flex_shrink(0)`, not fixed `width`. This prevents clipping at larger densities or with longer text.
- Controls use `flex_grow(1.0)` to fill remaining space.
- Vertically center-align so labels and controls line up regardless of height differences.
- Group related controls under section headings with consistent spacing.

### Section headings

```rust
fn section_heading(text: &str, color: Color, font_size: f32) -> View {
    label(text)
        .font_size(font_size)
        .color(color)
        .weight(FontWeight::Bold)
        .build()
        .with_style(|s| s.padding_top(4.0))
}
```

Use section headings to group related controls (e.g., "Grid", "Rulers", "Zoom" in the Editor panel). Don't use them for single items.

---

## 9. State Deduplication

### Single source of truth for enum-index mappings

When an enum maps to a select widget index, put the conversion on the enum itself:

```rust
impl SchemePreference {
    pub fn to_index(&self) -> usize { ... }
    pub fn from_index(idx: usize) -> Self { ... }
}
```

Never duplicate this mapping in `new()`, `to_settings()`, and `apply_settings()` separately. If you add a variant, you should only need to update one place.

---

## 10. Checklist

Before considering a feature complete, verify:

- [ ] All buttons/tabs use `on_click`, not `on_pointer_down`
- [ ] Save model is consistent (no hybrid save/close ambiguity)
- [ ] Cancel path exists and reverts state
- [ ] Content that can overflow is scrollable
- [ ] Dimensions scale with theme density
- [ ] Arrow key navigation works for lists/tabs
- [ ] All custom interactive views have `role()` and `label()`
- [ ] No non-functional UI is rendered (search bars that don't search, etc.)
- [ ] Enum-index mappings have a single source of truth
