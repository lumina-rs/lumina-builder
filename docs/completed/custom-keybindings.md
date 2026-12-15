# Custom Keybindings

Design for user-remappable keyboard shortcuts in Lumina Builder.

**Status:** Implemented — `src/keybindings.rs` (`ActionRegistry`, `keybindings.json` / `localStorage` override persistence, conflict detection) and interactive remapping in `src/keyboard_directory.rs` (Help > Keyboard Shortcuts… / Cmd+/).
**Depends on:** Keyboard directory modal (done — `src/keyboard_directory.rs`, Help > Keyboard Shortcuts… / Cmd+/)

---

## Problem

All ~30 app-level keyboard shortcuts are hardcoded at build time. The `Shortcut` value is both the binding and the lookup key — there is no indirection between "what the user presses" and "what action fires." Users cannot customize bindings, and the keyboard directory modal is display-only.

## Core Idea: Action IDs

Introduce a stable **action identifier** that decouples command identity from physical key binding. The dispatch table splits into two maps:

```
Shortcut → ActionId → handler
```

Remapping changes the first map. Handlers never move.

```rust
/// A stable identifier for a command. These never change
/// even when bindings are remapped.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionId(pub &'static str);
```

Action IDs use dotted names matching the keyboard directory categories: `file.save`, `edit.undo`, `canvas.wrap`, `tools.hand`, `view.zoom_in`, `alignment.left`, `app.preferences`.

## What Is and Isn't Remappable

Three tiers of keyboard behavior exist. Only the first is user-configurable:

| Tier | Count | Remappable | Why |
|------|-------|------------|-----|
| App-level commands (file, edit, canvas, tools, zoom, alignment, app) | ~30 | Yes | User-facing actions registered via `AppBuilder` |
| Text editing (word jump, line select, delete-word, clipboard in text fields) | ~40 | No | Platform-native conventions — users expect Cmd+Left to behave the same everywhere. Lives in `lumina/src/text/shortcuts.rs` |
| Widget navigation (arrows in lists/menus/scroll views, Escape to dismiss) | ~10 | No | Accessibility/ARIA semantics, not preferences. Hardcoded in widget `handle_key_event` |

## Where Each Piece Lives

### lumina (engine) — no changes

`Shortcut`, `Key`, `Modifier` types are already the right physical vocabulary. The engine doesn't know about actions or remapping.

### lumina-ui (toolkit) — new types + modified dispatch

New type representing a named, remappable action with its default binding:

```rust
pub struct ActionBinding {
    pub id: ActionId,
    pub display_name: String,
    pub category: String,
    pub default_shortcut: Shortcut,
    pub current_shortcut: Shortcut,
    pub global: bool,
}
```

The `AppBuilder` registration API shifts from:

```rust
.shortcut(Shortcut::new(Modifier::Primary, Key::S), "Save", || save())
```

to:

```rust
.action("file.save", "Save")
    .category("File")
    .default_shortcut(Shortcut::save())
    .handler(move || save())
```

The dispatch loop in `app.rs` already does a linear scan over shortcut entries — the only change is that it matches on `ActionBinding::current_shortcut` instead of a fixed `Shortcut`. The linear scan is fine for ~30 entries.

The old `.shortcut()` / `.global_shortcut()` API can remain as convenience sugar that creates an action with a generated ID, for cases where remapping isn't needed (e.g. debug shortcuts).

### lumina-builder (app) — persistence, validation, UI

**Persistence.** User overrides are stored in `keybindings.json` in the same config directory as `settings.json`. Only overrides are stored — absent entries use defaults. This means new actions added in future versions automatically get their default bindings without migration.

```json
{
  "version": 1,
  "bindings": {
    "file.save": { "key": "S", "modifiers": ["Primary"] },
    "canvas.wrap": { "key": "G", "modifiers": ["Primary", "Shift"] }
  }
}
```

At startup: load the file, overlay onto defaults, validate (in case a new version introduced a default that collides with a user override — log a warning, prefer the user's binding).

**Keyboard directory modal.** The existing `keyboard_directory.rs` currently reads from a static `SHORTCUT_CATEGORIES` array. With remapping, it reads from the live `ActionBinding` table instead. Each row gains a "customize" affordance (the key badge becomes clickable).

**Validation.** A `validate_binding()` function checks proposed bindings before they're accepted (see Conflict Prevention below).

## Conflict Prevention

Conflicts are caught at **assignment time** — when the user presses a new key combo in the capture UI, before it's accepted.

```rust
enum BindingConflict {
    /// Another action already uses this exact shortcut.
    DirectCollision { action: ActionId, name: String },
    /// This combo is reserved by the OS and the app won't receive it.
    OsReserved { reason: &'static str },
    /// This combo shadows a text-editing action when used as global shortcut.
    TextEditingShadow { action: &'static str },
}

fn validate_binding(
    proposed: &Shortcut,
    for_action: &ActionId,
    is_global: bool,
    current_bindings: &HashMap<Shortcut, ActionId>,
) -> Vec<BindingConflict>
```

### 1. Direct collision

Scan current bindings for the proposed shortcut. If found and it belongs to a different action, return `DirectCollision`. The UI shows:

> Already assigned to **Paste**. Reassign?
> [Swap] [Cancel]

"Swap" unbinds the other action and assigns the combo to the new one. The displaced action becomes unbound (shown as "—" in the directory) until the user assigns it something else.

### 2. OS reserved

A static platform-conditional deny-list of combos the app will never receive:

- **macOS:** Cmd+H (hide), Cmd+M (minimize), Cmd+Tab (app switch), Cmd+Space (Spotlight), Cmd+Shift+3/4/5 (screenshots), Cmd+Ctrl+Q (lock screen)
- **Windows/Linux:** Ctrl+Alt+Delete, Alt+Tab, Alt+F4, Super key combos

The UI shows "This shortcut is reserved by your operating system" and refuses the binding. No override.

### 3. Text-editing shadow

Only relevant for `global` shortcuts (which fire even when a text field has focus). A static list of combos that overlap standard text editing: Cmd+A, Cmd+C, Cmd+V, Cmd+X, Cmd+Z, Cmd+Shift+Z, arrow keys with modifiers, etc.

The UI shows a warning — "This may interfere with text editing" — but allows it. The user may genuinely want to override.

### 4. Modifier-subset ambiguity

If Cmd+K is bound and the user adds Cmd+Shift+K, no conflict occurs (modifier sets are distinct). But if the user binds Cmd+K when Cmd+Shift+K exists, a soft informational hint appears: "Cmd+Shift+K is also bound — be careful with modifier overlap." Not blocked.

## Capture UI Flow

1. User clicks the key badge on a row in the keyboard directory.
2. Badge enters capture mode — highlighted, text changes to "Press a shortcut..."
3. User presses a key combo. Modifier-only presses (just Shift, just Cmd) are ignored — the combo must include a non-modifier key.
4. `validate_binding()` runs.
   - No conflicts: binding updates immediately, badge shows new combo.
   - Direct collision: inline prompt with Swap / Cancel.
   - OS reserved: inline error, combo rejected, stays in capture mode.
   - Text-editing shadow (global shortcut): inline warning, combo accepted.
5. Escape or clicking outside cancels capture mode, keeping the old binding.
6. Right-click on a customized badge (one that differs from default) offers "Reset to Default."
7. A "Reset All to Defaults" button at the bottom of the modal clears `keybindings.json`.

## Migration Path

The shift from `.shortcut()` to `.action()` in main.rs is mechanical — each of the ~30 registration sites gets an action ID and category. The keyboard directory's static `SHORTCUT_CATEGORIES` array is replaced by a query against the live action registry, eliminating the current duplication between registration and display data.

The `ShortcutEntry` struct in lumina-ui's `app.rs` becomes `ActionBinding`. The dispatch loop's shape doesn't change — it's still a linear scan checking `.current_shortcut.matches(...)`.

## Non-Goals

- Chord sequences (e.g. Ctrl+K followed by Ctrl+C). Not needed for ~30 commands.
- Per-context bindings (different bindings when canvas vs. inspector is focused). The current architecture doesn't have modal focus contexts at the shortcut level.
- Vim/Emacs-style modal keymaps. This is a visual design tool.
- Remapping text-editing or widget-navigation shortcuts. These follow platform convention.
