# Export Codegen — Widget Trees, Styles, and the Type Ramp (§1.5)

**Status:** proposed (not yet implemented). Scope: generating each screen's
real widget tree from its `WidgetNode`s — the widget calls, the `NodeStyle`
overrides on them, and the typography a node names through the type ramp.
This is the "per-widget-tree codegen" that
[`export-navigation-codegen.md`](../completed/export-navigation-codegen.md) §10
and [`export-reactions-codegen.md`](export-reactions-codegen.md) §10 both defer;
neither mentions that *styling* is part of it, and until this lands a design's
sizes, colors, spacing, and text tiers reach the canvas and the saved `.lumina`
file but never the exported crate.

This design is grounded on the as-built canvas renderer (`src/canvas.rs`:
`render_widget`, `apply_node_style`, `resolved_text`), which is the reference we
generate *toward*: the exported view must lay out and read exactly as the canvas
shows it under the project's `AppTheme`.

---

## 1. What is missing today

`emit_screen_view` writes a placeholder body: the screen's name as a label and
one button per wired event. Three things the builder captures never leave it:

| Captured by the builder | Lives in | Exported as |
|---|---|---|
| The widget tree (30 `Widget` variants, containers with children) | `WidgetNode` | nothing |
| Style overrides: dimensions, spacing, flex, visual, alignment, disabled | `NodeStyle` | nothing |
| Typography: `text_tier`, `font_size`, `font_weight`, `text_color` | `NodeStyle` | nothing |

The typography gap is the one this document exists to name. The builder's
inspector picks a `TextTier` per node and the canvas resolves it through the
designed app's theme (`resolved_text`), so a designer sees "this label is a
Subtitle" render at 18/600/1.25 under Frosted and 17/600/1.25 under Aqua. The
generator has no path for that decision, so a shipped app would fall back to
whatever a bare `label()` defaults to.

## 2. The rule: emit the same calls the canvas makes

The canvas already lowers every description type to lumina-ui builder calls in
Rust; the generator emits the source form of those same calls. There is one
mapping, kept in `render_widget` / `apply_node_style`, and the generator mirrors
it line for line so the canvas is the executable spec for the exporter. Where
the canvas reaches for a lumina-ui primitive, the generated code calls the same
primitive — never an inlined re-implementation.

## 3. Widget lowering

One emitter arm per `Widget` variant, producing the builder chain the canvas
uses, with children recursed in place:

```rust
// VStack { gap: 12.0 } with two children
vstack(vec![
    label("Quarterly review").tier(TextTier::Title).build(),
    button("Save").build().on_click({ /* event lowering, nav design §4.4 */ }),
])
.gap(12.0)
.build()
```

Widgets whose canvas rendering takes a `Signal` (`Checkbox`, `Toggle`,
`Slider`, `TextInput`, `NumberInput`, `Select`, …) need a state cell. The
generated `UiState` from the reactions design (§4) is the home for those:
one field per stateful node, named from the node's identifier (identifier rules
per nav design §9), seeded from the description's initial value. Value-bearing
events (`on_change(value)`) thread the value to the handler exactly as the
reactions design §10 anticipates.

## 4. Style lowering

`NodeStyle` lowers to a `.with_style(|s| …)` closure after the widget's
`.build()`, mirroring `apply_node_style` field for field:

| `NodeStyle` field | Emitted |
|---|---|
| `width`, `height`, `min_*`, `max_*` (`Dimension`) | `s.width = Dimension::Px(200.0)` / `Percent(100.0)` / `Auto` |
| `padding`, `margin` (`Edges`) | `s.padding = [8.0, 16.0, 8.0, 16.0]` |
| `flex_grow`, `flex_shrink` | `s = s.flex_grow(1.0)` |
| `background`, `border_color` (`ColorValue`) | `Color::hex(0x336699)` — the literal the designer chose; theme tokens are §3.1 |
| `corner_radius`, `border_width`, `opacity` | the matching `Style` setters |
| `align_items`, `justify_content` | lumina's enums by name |
| `disabled` | the widget's `.disabled(true)` where it has one |

A node with `NodeStyle::is_empty()` emits no closure. Fields set to `None`
emit nothing, so the theme's defaults apply at runtime just as they do on the
canvas.

## 5. Typography lowering

This is where the type ramp becomes part of the exported design language
rather than a canvas-only preview.

| `NodeStyle` | Label | Button / Badge / Chip |
|---|---|---|
| `text_tier: Some(t)`, no `font_size` | `.tier(TextTier::T)` | `.font_size(ts.size).font_weight(ts.weight)` where `let ts = theme.text_style(TextTier::T);` |
| `text_tier: Some(t)`, `font_size: Some(px)` | `.tier(TextTier::T).font_size(px)` — `Label::tier` keeps the tier's leading ratio under a later size | `.font_size(px).font_weight(ts.weight)` |
| `font_size: Some(px)` only | `.font_size(px)` | `.font_size(px)` |
| `font_weight: Some(Bold)` | `.weight(FontWeight::Bold)`, after the tier so it wins | `.font_weight(FontWeight::Bold)` |
| `text_color` | `.color(Color::hex(..))` | via `.with_style(|s| s.text_color(..))` |

`Label::tier` reads the ambient theme, which the generated `main.rs` installs
through `ThemeContext` before the first build, so the label path needs no
theme binding. The control path resolves through `theme.text_style`, so a
screen view that lowers a tiered control binds
`let theme = ThemeContext::current_theme();` once at the top.

Tiers are emitted by name, never as the size they resolve to under the
project's theme: the exported app is expected to re-theme (`AppTheme` is a
runtime choice in the scaffold), and a name survives that while a number does
not. This is the same reason the canvas resolves the tier at render time
rather than baking a size into the description.

## 6. Re-export & diffing

`ui.rs` is regenerated wholesale (nav design §8), so widget-tree emission
changes nothing about ownership. The only user-facing consequence is that
`ui.rs` diffs now carry design changes as well as event changes, which is the
point of exporting.

## 7. Description format additions

None. `NodeStyle.text_tier` (mirroring `lumina_ui::theme::TextTier`) already
exists; every other field this design lowers is already serialized.

## 8. Scope boundaries & deferred

- **Theme tokens as colors.** `ColorValue` is a hex literal today; emitting
  `theme.colors().surface` for a token-bound color waits on §3.1 Token System.
- **Custom widgets, repeaters, node states, tooltips, validation** each have
  their own §1.5 bullet and lower through the same emitter once their
  description types exist.
- **Density.** The scaffold does not expose `Density.text`; a project-level
  compact/comfortable choice would lower to the theme's `density()` and
  belongs with §3.2 Custom Theme Builder.

## 9. Decisions

Open:

1. **Where stateful nodes keep their signals** — `UiState` (reactions §4) or a
   per-screen struct. Recommendation: `UiState`, because the reaction wrappers
   already reach for `state.ui` and a second home splits the generated state.
2. **Whether `Label::tier` or `typography(theme.text_style(..))` is the emitted
   form for labels.** Recommendation: `.tier(..)` — it is the documented
   authoring path in lumina-ui's design guide, reads as intent, and keeps
   ratio leading under a size override.
