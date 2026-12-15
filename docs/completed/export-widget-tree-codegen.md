# Export Codegen — Widget Trees, Styles, and the Type Ramp (§1.5)

**Status:** implemented. Scope: generating each screen's
real widget tree from its `WidgetNode`s — the widget calls, the `NodeStyle`
overrides on them, and the typography a node names through the type ramp.
This is the "per-widget-tree codegen" that
[`export-navigation-codegen.md`](export-navigation-codegen.md) §10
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
| The widget tree (37 `Widget` variants, containers with children) | `WidgetNode` | nothing |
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

The generated *crate* does gain a direct `lumina` dependency, though:
`Dimension`, `AlignItems`, `JustifyContent`, `FontWeight`, and `RichText` are
not in `lumina_ui::prelude`, so `ui.rs` imports them from `lumina` and the
Cargo.toml generator must list it when that lands.

## 8. Scope boundaries & deferred

- **Theme tokens as colors.** `ColorValue` is a hex literal today; emitting
  `theme.colors().surface` for a token-bound color waits on §3.1 Token System.
  A token-valued field emits nothing, so the theme's own value stands.
- **Images, icons, and custom widgets.** An image needs bytes in the generated
  crate (the on-disk crate writer), an icon needs a name → `IconSource` mapping
  (the icon-set browser), and a custom widget has no type to instantiate. All
  three export as a labelled `panel()` holding their place in the layout, which
  is what the canvas draws for them too.
- **A colour for `ColorPicker`.** The description carries none, so the exported
  picker opens on white. Adding an initial colour is a description change and
  belongs with the inspector editor for it.
- **Custom widgets, repeaters, node states, tooltips, validation** each have
  their own §1.5 bullet and lower through the same emitter once their
  description types exist.
- **Density.** The scaffold does not expose `Density.text`; a project-level
  compact/comfortable choice would lower to the theme's `density()` and
  belongs with §3.2 Custom Theme Builder.

## 9. Decisions

Settled:

1. **Where stateful nodes keep their signals — `UiState`.** The minimal form of
   the reactions design's §4.2 struct ships with this slice rather than waiting
   for it: nine widget kinds hold a value, and deferring them would have exported
   a form-shaped screen with no working controls. `UiState` is generated into
   `ui.rs`, `AppState` holds it as one `ui` field, and it appears only when the
   design has at least one stateful widget — so reactions codegen widens the
   trigger to "a stateful widget *or* a reaction" and adds its guard signals and
   toast host to the same struct. No second home; nothing to migrate.

   One field per stateful node, named `{screen}_{node}` from the node's own name
   (or its widget type where the designer never named it), deduplicated the way
   handler identifiers are. A `Select` claims two — its selection and its open
   flag, both of which `select()` requires.

2. **`Label::tier` for labels.** As recommended: it reads as intent, keeps the
   ratio leading under a size override, and needs no theme binding. Note that
   the canvas uses `typography(resolved_text(..))` instead, and is *right* to —
   it renders the designed app inside the Studio's own ambient theme, so it has
   to pass the design's theme explicitly. In an exported app the designed theme
   *is* the ambient one, which is what makes the tier name sufficient; generated
   `main.rs` installs it through `ThemeContext` before the first build.

   Controls (`Button`, `Badge`, `Chip`) take a size and weight rather than a
   tier, so they resolve through one `let theme = ThemeContext::current_theme();`
   per screen and a `let ts = theme.text_style(TextTier::X);` per control. A
   `tier()` on those builders would read better and is worth proposing upstream;
   it is not needed for this slice.

---

## 10. As built

Three things the design did not anticipate, all visible in the goldens
(`examples/export_fixture/`, `examples/export_minimal/`):

**The emitter builds an expression, not a string.** Whether
`vstack(vec![..]).gap(..).build()` fits on one line depends on how deep it sits
and on how its children rendered, so `src/export/expr.rs` holds a small builder-
call IR and a printer that reproduces `rustfmt`'s own line-breaking. That is what
keeps `generated_code_is_rustfmt_clean` passing for arbitrary nesting; the rules
it implements were measured against `rustfmt` rather than assumed.

**Two callbacks were missing downstream.** `Toggle` and `RadioGroup` drove their
bound signal but let no one observe the change, unlike every other control, so an
`on_change` designed on either had nowhere to attach. Added in lumina-ui
(`bbe124e`) with tests. In the other direction, the inspector offered `on_submit`
on a text area and a number input, neither of which has one — a text area's
Return inserts a newline and a number input commits through `on_change` — so
`available_events` no longer offers it, and `ExportError::UnsupportedEvent`
guards a design saved before that.

**Where the canvas is not yet the spec.** The design treats `render_widget` as
the executable reference, and it mostly is. At initial ship, these arms were
simplified there and lowered properly in export:

| Widget | Canvas (initial ship) | Export |
|---|---|---|
| `ScrollView` | a plain `vstack` | `scroll_view(..).scroll(&state.ui.*)` |
| `SplitView` | a `vstack`/`hstack` of all children | `split_view(first, second).initial_ratio(..)` |
| `Toolbar` / `StatusBar` | an `hstack` with a gap | `toolbar(..)` / `status_bar().left(..)` |
| `Divider` | `vertical`, `thickness`, `color` dropped | all three emitted |
| `ColorPicker` | a fixed orange swatch | `color_picker(&state.ui.*)` |
| a disabled control | half opacity | the widget's own `.disabled(true)` |

> **Update (2026-12-14):** `ScrollView`, `SplitView`, `Toolbar`, `StatusBar`,
> `Divider`, and `ColorPicker` now render the real `lumina-ui` widgets in
> `src/canvas/widgets.rs` (`scroll_view`, `split_view` with `initial_ratio` and
> `resizable(false)`, `toolbar`, `status_bar`, themed `Divider`, and
> `color_picker_static(Color::WHITE)`), matching export layout and theme chrome.

`Image`, `Icon`, and `Custom` go the other way: neither the canvas nor the
exporter can draw them, so both show a labelled placeholder and the generated
header says so. Icons wait on an icon-set browser (there is no name → source
mapping to lower), images on the asset pipeline, custom widgets on §8.

Also as built: a hidden node exports nothing — and, so that no orphan handler is
scaffolded for it, contributes no event names either. A `repeater` binding is
still ignored (§8).

