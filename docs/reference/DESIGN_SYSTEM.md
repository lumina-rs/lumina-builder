# Lumina Builder Design System

The visual language of the builder application itself — not the widgets it produces, but the tool you work in.

---

## Philosophy

Lumina Builder is a workshop. The chrome is the workbench; the canvas is the work surface. Three principles guide every visual decision:

1. **The canvas is the hero.** The builder's job is to disappear. Chrome should be quiet and recessive so the user's design commands attention. When you're looking at the builder, you should be looking at your work, not at the tool.

2. **Precision without coldness.** Design tools need density — inspectors, tree views, palettes pack a lot of information into tight spaces. But density doesn't have to feel clinical. Warm neutrals, considered spacing, and subtle material effects make it feel crafted rather than sterile.

3. **Long sessions, low fatigue.** Designers and developers spend hours in this tool. Every surface, contrast ratio, and animation duration is chosen for sustained comfort, not screenshot impact.

---

## Identity

### Name

The builder's own theme is called **Studio** — as in an artist's studio, a workshop, a place where things are made. Studio Light and Studio Dark.

### Signature

The word "Lumina" means light. The builder's accent color is **amber** — warm, golden light. It appears sparingly: the selected tab underline, the primary action button, a focused input ring, the active tool indicator. Everything else stays neutral. The amber is the beacon; the rest is the workbench.

---

## Color

### Palette

The builder uses **warm stone neutrals** — not the blue-gray that every developer tool defaults to, and not pure gray which feels flat. A subtle warm undertone (stone/sand) makes the chrome feel intentional and crafted.

#### Studio Light

| Token | Value | Usage |
|-------|-------|-------|
| `canvas` | `#FFFFFF` | The design canvas — pure white, clean work surface |
| `surface-0` | `#F7F6F5` | Top-level chrome background (toolbar, status bar) |
| `surface-1` | `#FEFDFC` | Panel backgrounds — lifted with shadow above surface-0 |
| `surface-2` | `#F0EEEA` | Recessed areas (input fields, wells, code blocks) |
| `surface-3` | `#E8E6E1` | Hover backgrounds, subtle highlights |
| `border` | `#D8D5CF` | Panel dividers |
| `border-subtle` | `#E8E6E1` | Lighter borders within panels |
| `control-border` | `#8A867E` | Interactive control rims (inputs, checkboxes, radios, toggle off-track) — 3.1:1+ |
| `text-primary` | `#1C1B19` | Headlines, labels, primary content |
| `text-secondary` | `#63605A` | Descriptions, secondary labels — 5.0:1+ even on hover |
| `text-tertiary` | `#76726C` | Placeholders, hints — 4.1:1+ on inputs |
| `accent` | `#E2BA5A` | Primary button fills, active state fills |
| `accent-hover` | `#D4AD4F` | Hovered accent elements |
| `accent-subtle` | `#F3E2B5` | Accent background tint (selected sidebar item, active tab bg) |
| `accent-text` | `#1C1B19` | Text on accent-colored backgrounds — dark for AA contrast on amber |
| `accent-ui` | `#9C7100` | Non-text UI indicators (focus rings, carets, tab bars, sliders) — 3.5:1+ |
| `danger` | `#B93B25` | Destructive actions, error states |
| `danger-subtle` | `#FEF8F7` | Error background tint |
| `success` | `#3D7C3F` | Validation passed, success states |
| `success-subtle` | `#F7FBF7` | Success background tint |
| `warning` | `#8E6400` | Warnings, caution states — 5.1:1+ on light surfaces |
| `warning-subtle` | `#FEFBF3` | Warning background tint |

#### Studio Dark

| Token | Value | Usage |
|-------|-------|-------|
| `canvas` | `#302E2A` | The design canvas — deep warm charcoal, slightly lighter than chrome |
| `surface-0` | `#2A2825` | Top-level chrome background — darkest surface |
| `surface-1` | `#33312D` | Panel backgrounds |
| `surface-2` | `#3D3B36` | Recessed areas, input fields |
| `surface-3` | `#48453F` | Hover backgrounds |
| `border` | `#504D47` | Panel dividers |
| `border-subtle` | `#3D3B36` | Lighter borders within panels |
| `text-primary` | `#EDECE9` | Primary content — warm off-white, not pure white |
| `text-secondary` | `#B8B6B0` | Secondary labels — 4.7:1+ even on hover |
| `text-tertiary` | `#8C8881` | Placeholders, hints — 3.1:1+ on inputs |
| `accent` | `#F1CF88` | Primary actions, selected states, focus rings |
| `accent-hover` | `#F6DBA0` | Hovered accent elements |
| `accent-subtle` | `#4F452B` | Accent background tint — amber-tinted dark surface |
| `accent-text` | `#171613` | Text on accent-colored backgrounds |
| `danger` | `#F1A18C` | Destructive actions, error states |
| `danger-subtle` | `#382824` | Error background tint |
| `success` | `#A2CFA4` | Success states |
| `success-subtle` | `#263228` | Success background tint |
| `warning` | `#EBCF55` | Warnings |
| `warning-subtle` | `#383020` | Warning background tint |

### Chrome vs Canvas

The most important color distinction in the builder: the canvas (where the user's design lives) is visually separated from the chrome (palette, inspector, toolbar). In light mode the canvas is pure white while the chrome is warm off-white. In dark mode the canvas is slightly warmer and lighter than the chrome. This separation is always perceptible without being jarring — you should always know where the tool ends and the work begins.

### Accent Usage Rules

Amber is used **sparingly** and only for interactive states:
- Active/selected tab or sidebar item
- Primary action buttons (Export, Save)
- Focus rings on inputs and widgets
- Toggle/switch active state
- The cursor position indicator on the canvas

Never use amber for decoration, illustrations, or large background areas. Its power comes from scarcity.

---

## Typography

### Font Stack

| Role | Font | Fallback |
|------|------|----------|
| UI | Inter | system-ui, sans-serif |
| Code | JetBrains Mono | ui-monospace, monospace |

Inter is already bundled with Lumina via the `default-fonts` feature. It was designed for computer interfaces and is highly legible at small sizes — exactly what a dense builder UI needs.

Monospace (`code` tier) is used for code previews (Export dialog) and build logs (Distribute workspace), requesting `"monospace"` so cosmic-text resolves the platform's monospace face.

### Type Scale

Builder UIs are dense. The type scale is compact, using pixel-snapped sizes for sharpness on screen.

| Token | Size | Weight | Line Height | Usage |
|-------|------|--------|-------------|-------|
| `heading-lg` | 18px | 600 | 24px | Panel titles (rare — the builder is mostly chrome, not content) |
| `heading-sm` | 13px | 600 | 18px | Section headings in inspector, palette categories |
| `body` | 12px | 400 | 18px | Inspector labels, tree view items, palette entries |
| `body-strong` | 12px | 600 | 18px | Selected tree items, active labels |
| `caption` | 11px | 400 | 16px | Metadata, dimensions, coordinates, keyboard shortcuts |
| `code` | 12px | 400 | 18px | Code preview, property values with code semantics |

### Type Rules

- All text is `text-primary` or `text-secondary`. Never use raw gray values.
- Stacked field labels in dense inspectors use `caption` at `text-secondary` above `ControlSize::Small` controls (`Space::Xs` = 4px gap). Inline labels beside controls use `body` at `text-secondary`. Input values use `text-primary`.
- Panel headers use `heading-sm` at `text-primary`; uppercase sub-group headings (e.g. `STYLE & LAYOUT`, `PROJECT`) use `caption` SemiBold.
- No text larger than 18px anywhere in the builder chrome. The canvas content can be any size — that's the user's design.

---

## Spacing

### Base Unit

**4px.** Every margin, padding, gap, and dimension is a multiple of 4.

### Scale

| Token | Value | Usage |
|-------|-------|-------|
| `space-1` | 4px | Tight gaps (icon-to-label in compact buttons) |
| `space-2` | 8px | Standard inline spacing, input padding |
| `space-3` | 12px | Panel internal padding, gap between form fields |
| `space-4` | 16px | Section spacing within panels |
| `space-5` | 20px | Gap between major sections |
| `space-6` | 24px | Panel outer margin |
| `space-8` | 32px | Large section breaks |
| `space-10` | 40px | Toolbar height, major gutters |

### Density

The builder is denser than a consumer app but less dense than a code editor. Specific guidelines:

- **Tree view items**: 28px row height, `space-2` indent per level
- **Inspector fields**: `ControlSize::Small` controls (`text_input`, `number_input`, `select`, `button`, `segmented_control`), `toggle` for instant on/off switches; `space-1` (4px) label→control, `space-2` (8px) between sibling fields, `space-3` (12px) panel horizontal padding
- **Palette items**: compact full-row hover targets with 14px widget icons and full-row tooltips
- **Toolbar buttons**: 32px square, `space-2` gap; alignment/distribution buttons appear contextually when the selection is alignable
- **Panel dividers**: 1px border, 0px margin (panels sit flush against dividers)

---

## Layout

### Panel Structure

```
┌─────────────────────────────────────────────────────────────────┐
│  Menu Bar + Toolbar (surface-0)                          [  ]   │
├──────────┬────────────────────────────────────────┬─────────────┤
│ Screens  │                                        │             │
│ Layers   │                Canvas                  │  Inspector  │
│ Palette  │              (flexible)                │             │
│ surface-1│                canvas                  │  surface-1  │
├──────────┴────────────────────────────────────────┴─────────────┤
│  Status Bar (surface-0, 24px)                                   │
└─────────────────────────────────────────────────────────────────┘
```

- **Left Sidebar**: Resizable (`180–360px`, default 18%), left edge; hosts **Screens**, a 1px divider, **Layers** (`TreeView` with horizontal overflow), and the tabbed **Widgets | Icons | Assets** browser at the bottom (no duplicate subheadings under the tabs).
- **Canvas**: Flexible center, fills remaining space. Has its own background color distinct from chrome (configurable in Preferences) and an optional **Keyboard Navigation Focus Overlay** (`Tab` stop badges, reading-order backtrack warnings, and bottom-center step HUD).
- **Inspector**: Resizable (`220–380px`), right edge. Scrollable sections — **Properties** and **Style & Layout** first, progressive disclosure for **Repeater** / **Events** / **States**; Screen Inspector cleanly separates Screen properties (`Artboard`, `Presentation`) from **PROJECT** settings.
- **Menu Bar & Toolbar**: Full width across the top. File/Edit/View/Help menus plus the 5 workspace mode pills (`Screens`, `Flow`, `Theme`, `Materials`, `Distribute`), tool/zoom controls, contextual alignment controls, Focus Overlay toggle, Guide popover, and Preview.
- **Status bar**: Full width, 24px height. Dirty-file indicator, selection count, screen name / active build status, contrast warnings, artboard size-class readout, appearance pole toggle, target app theme selector (`Select::in_status_bar()`), and zoom level — all with hover states and tooltips.

Panel dividers are draggable for resize.

### Canvas Chrome

The canvas itself has minimal chrome:

- **Artboard label** above each artboard/screen in `caption`, contrast-resolved against the actual **pasteboard** color (`accessible_ink(stc.text_secondary, pasteboard, 4.5)` and `accent_pill(..., pasteboard, ...)` — never raw chrome `text_secondary` over a light pasteboard)
- **Selection chrome** rendered above canvas content without clipping against sibling container bounds
- **Pasteboard grid** optional GPU-native repeating-gradient reference grid (`Shift+G`, configurable spacing in Preferences) that adapts to pasteboard luminance and scales by powers of 2 with zoom
- **Zoom level** displayed and controlled via the status bar and `View` menu shortcuts (`⌘0` Fit, `⌘⌥0` 100%, `⌘⌥F` Selection)

---

## Elevation & Layering

The builder uses **tonal elevation plus soft shadows**. Panels are lifted above the page with a subtle drop shadow (6px blur, 8% black in light mode; 8px blur, 25% black in dark mode) combined with a lighter surface color. The shadow provides the depth cue that pure tonal shifts can't deliver at close values. Heavier shadows are reserved for floating elements (popovers, modals).

### Layers

| Layer | Z-order | Shadow | Example |
|-------|---------|--------|---------|
| Base chrome | 0 | Soft shadow (0 2px 6px, 8% black) | Panels, toolbar, status bar |
| Canvas content | 0 | None | The user's design |
| Popovers | 1 | Soft shadow (0 4px 16px, 12% black) | Color picker, dropdown menus |
| Tooltips | 2 | Subtle shadow (0 2px 8px, 8% black) | Hover hints, keyboard shortcut labels |
| Modals | 3 | Strong shadow (0 8px 32px, 20% black) + backdrop dim | Export dialog, project settings |
| Toasts | 4 | Soft shadow | Notifications, auto-save confirmations |

### Panel Separation

Panels are separated by 1px borders (`border` color), not shadows or gaps. This keeps the layout tight and avoids wasting space on visual separation.

---

## Borders & Radii

| Token | Value | Usage |
|-------|-------|-------|
| `radius-sm` | 4px | Input fields, small buttons, tags |
| `radius-md` | 6px | Panels, cards, dialogs |
| `radius-lg` | 8px | Modals, large popovers |
| `radius-full` | 9999px | Circular buttons, avatar badges, pills |

Border width is always 1px. No 2px borders in the chrome. The focus ring (amber accent) is 2px with a 1px offset.

---

## Iconography

### Style

- **Outlined**, 1.5px stroke weight
- **20px** optical size for toolbar and palette icons
- **16px** optical size for inline icons (inspector, tree view)
- **Rounded** line caps and joins
- Drawn on a 24px grid (20px content area + 2px padding per side)

### Color Rules

- Default state: `text-secondary`
- Hover: `text-primary`
- Active/selected: `accent`
- Disabled: `text-tertiary`

Icons never carry meaning alone — always paired with a label or tooltip.

---

## Interactive States

### Buttons

#### Primary (accent-colored, used sparingly — one per visible context)

| State | Background | Text | Border |
|-------|-----------|------|--------|
| Default | `accent` | `accent-text` | none |
| Hover | `accent-hover` | `accent-text` | none |
| Pressed | `accent-hover`, 1px inward shift | `accent-text` | none |
| Disabled | `accent` at 40% opacity | `accent-text` at 40% opacity | none |

#### Secondary (most buttons in the builder)

| State | Background | Text | Border |
|-------|-----------|------|--------|
| Default | `surface-2` | `text-primary` | `border` |
| Hover | `surface-3` | `text-primary` | `border` |
| Pressed | `surface-2` | `text-primary` | `border` |
| Disabled | `surface-2` at 40% opacity | `text-tertiary` | `border` at 40% opacity |

#### Ghost (toolbar buttons, inline actions)

| State | Background | Text | Border |
|-------|-----------|------|--------|
| Default | transparent | `text-secondary` | none |
| Hover | `surface-3` | `text-primary` | none |
| Pressed | `surface-2` | `text-primary` | none |

### Inputs

| State | Background | Border | Ring |
|-------|-----------|--------|------|
| Default | `surface-2` | `border` | none |
| Hover | `surface-2` | `text-tertiary` | none |
| Focused | `surface-2` | `accent` | 2px `accent` at 30% opacity |
| Error | `surface-2` | `danger` | 2px `danger` at 30% opacity |

### Selection

| Context | Style |
|---------|-------|
| Tree view item (hover) | `surface-3` background, full row |
| Tree view item (selected) | `accent-subtle` background, full row, `text-primary` text |
| Sidebar item (active) | `accent-subtle` background, `accent` left edge indicator (2px) |
| Canvas widget (selected) | Blue selection ring (`SELECTION_COLOR`, distinct from Studio amber chrome and warm user designs) |
| Canvas widget (hover, not selected) | Subtle blue hover outline (`SELECTION_COLOR` at 45% opacity) |

---

## Motion

### Principles

- **Functional, not decorative.** Every animation communicates something — a panel expanding, a value changing, a state transitioning. No animation exists purely for delight.
- **Fast.** Most transitions are 120-150ms. Nothing exceeds 300ms. This is a productivity tool.
- **Interruptible.** All animations can be interrupted by user input without visual glitching.

### Durations

| Token | Value | Usage |
|-------|-------|-------|
| `duration-instant` | 80ms | Hover highlights, button press feedback |
| `duration-fast` | 120ms | Input focus rings, tab switches, tooltip appearance |
| `duration-normal` | 180ms | Panel collapse/expand, popover open/close |
| `duration-slow` | 300ms | Modal entrance, canvas zoom animation |

### Easing

- **Entrances**: ease-out (fast start, gentle stop) — elements arrive and settle
- **Exits**: ease-in (gentle start, fast finish) — elements leave without lingering
- **State changes**: ease-in-out — smooth for things that transform in place (color, size)

### What Doesn't Animate

- Text content changes (labels, values) — instant swap
- Selection state in tree views — instant highlight
- Canvas widget position during drag — follows cursor with no interpolation
- Typing in input fields — zero latency between keypress and character

---

## The Canvas

The canvas deserves special attention because it's the interface between the builder's design language and the user's design language.

### Visual Boundary

The canvas area has a clearly distinct background from the chrome panels. A 1px border separates canvas from panel on each edge. This is the most important visual boundary in the entire application — the user must always know "am I looking at my work or at the tool?"

### Canvas Background

- Light mode: `#FFFFFF` (pure white) by default, customizable in Preferences
- Dark mode: `#302E2A` (deep warm charcoal) by default, customizable in Preferences
- The canvas background is always uniform — no gradients, no textures

### Selection & Guides

Canvas selection uses a dedicated blue `SELECTION_COLOR` so it remains visually distinct from both the Studio amber chrome and warm user designs.

### Zoom

The canvas zooms in discrete steps (`View > Zoom In` / `Zoom Out` / `Zoom to Fit` / `Zoom to Selection`, plus Preferences default zoom). The active zoom level is shown in the status bar.

---

## Dark Mode Specifics

Studio Dark is not an inversion of Studio Light. It's independently designed.

- **Contrast**: Dark mode uses warm off-white text (`#EDECE9`) rather than pure white, reducing eye strain in dim environments while maintaining strong contrast (~14.5:1 against `surface-0`).
- **Accent**: Amber stays the same warm family (`#F1CF88`) and pops even harder against the deeper surfaces.
- **Borders**: Borders (`#504D47`) provide visible separation against the dark surfaces. On very dark backgrounds, borders and surface elevation carry more of the structural weight than shadows.
- **Canvas**: The dark canvas (`#302E2A`) is slightly warmer and lighter than the chrome (`#2A2825`), maintaining the "work surface vs workbench" distinction.
- **Shadows**: Floating elements use stronger shadow opacity (20-30%) in dark mode since subtle shadows disappear against dark backgrounds.

### System Preference

Studio respects the system color scheme preference by default. Users can override to lock light or dark mode in builder preferences (see [IMPLEMENTATION_PLAN.md §1.7](../implementation_plans/IMPLEMENTATION_PLAN.md#17-user-preferences) for the full preferences spec).

---

## Accessibility

The Studio design language is built to be accessible, not retrofitted.

- All text meets WCAG AA contrast ratios (4.5:1 for body text, 3:1 for large text) in both light and dark modes
- Focus rings are always visible and never obscured — 2px amber ring with 1px offset
- No information is conveyed by color alone — icons, labels, or patterns accompany every color signal
- Interactive targets are minimum 24x24px (builder chrome) — smaller than consumer apps but appropriate for precision tools used with a mouse
- Keyboard navigation follows a logical panel order: toolbar -> palette -> canvas -> inspector
- All panels, actions, and controls have accessible labels

---

### Ergonomics, Copy & Safety Rules

Builder UI follows `lumina-ui`'s `UX_PATTERNS.md` plus these builder-specific standards:

- **Tooltips everywhere meaning isn't explicit:** Every icon-only button, compact pill (`C`/`R`/`E`, `N×`, lint badges), truncated path/summary, disabled button with a precondition, and shortcut-backed control carries a `Tooltip` showing live `ActionRegistry` shortcuts (never hardcoded `"⌘"`, `"Ctrl+"`, `"Alt+"`, `"Shift+"`, or `"⇧"` strings). Use Lucide-style vector SVG icons (`WidgetIcons` / `crate::icons`) instead of emoji or raw Unicode fallback glyphs (`▶`, `✕`, `⚠`, `●`, `☰`, `⇄`, `⋮⋮`, `◇`, `🔗`, `"+ "` prefixes, `"×"`).
- **Consistent plain-language terminology:** Use `"Focus Order Overlay"`, `"Follow OS"` (with `"Light mode"` / `"Dark mode"` instead of internal `"pole"` / `"slot"` / `"Polarity"`), `"Customize in Project"` (never Git jargon `"Fork"`), `"Per Side"` (never mixing `"Individual"` / `"Per Edge"`), `"Re-link…"`, `"Pixels"` (not `"Px"`), `"Duplicate"` (not `"Dup"`), `"Opacity"` (not `"Alpha"`), and `"Accessibility"` (spell out on headers/buttons). Never leak internal Rust APIs (`AppBuilder::`, `toggle_color_scheme()`, `slots::`, `nav.back()`, `enum variant`), OpenType tags (`tnum`), raw file extensions (`".lumina"` -> `"project file"` / `"trace capture"`), `{e:?}` debug formatting, snake_case layout fields, or literal Markdown backticks into user-facing UI text.
- **Local time + relative age:** Version History and Crash Recovery format timestamps in the user's local timezone alongside relative age, and explicitly reassure users that restoring loads into the editor without overwriting the project file until `Save`.
- **Two-step or modal confirmation for destructive wipes & undo feedback:** Any single-click reset or deletion of accumulated work (Theme `Reset`, Materials `Delete`, Token `Delete`, Live Connect `Reset All`, Keyboard Shortcuts `Reset All to Defaults`, Recovery `Discard`) requires confirmation and proportional `Danger` styling, and destructive deletes surface undo shortcut feedback via toasts.
- **Session layout persistence:** Window geometry and workspace split-pane ratios persist automatically on close (clamped on load) with `View › Reset Panel Layout` to restore defaults.

---

## Implementation Notes

### As a Lumina-UI Theme

Studio Light and Studio Dark are implemented as custom `Theme` trait implementations in `src/theme.rs`, following the same pattern as `FrostedTheme` and `ObsidianTheme` but with the builder's own palette and metrics. They are not intended for use outside the builder.

```rust
pub struct StudioTheme {
    scheme: ColorScheme, // Light or Dark
}

impl Theme for StudioTheme {
    fn button(&self) -> ButtonTheme { /* Studio button styling */ }
    fn slider(&self) -> SliderTheme { /* ... */ }
    // ... all widget sub-themes use Studio tokens
}
```

### Token Resolution

All color values in this document are specified as tokens (`surface-1`, `text-primary`, `accent`). These map to `Signal`-backed values in the Studio theme, enabling:

- Instant switching between Studio Light and Studio Dark
- User customization via preferences (accent color override, size preset, contrast adjustment — see [IMPLEMENTATION_PLAN.md §1.7](../implementation_plans/IMPLEMENTATION_PLAN.md#17-user-preferences))
- Design token tooling eating its own cooking — the builder's tokens work the same way as the tokens it helps users create
