# Theme Editor — Parametric Live Theming Workspace (§3.2)

**Status:** complete — foundation (`lumina-ui` `ed390ff`, `lumina-builder` `0b3cc7c` + `8a7de9b`), Slice 0 (`lumina-ui` `a8f18ba`), Slice 1 MVP (`19e7c57`), Slice 2 Deep Polish (`9984980`), and Slice 3 (paired Light/Dark project themes & status-bar contrast health integration) have landed.
**Scope:** a dedicated visual Theme Editor inside `lumina-builder` (`WorkspaceMode::Theme`) backed by a perceptual token-derivation layer in `lumina-ui`, allowing users to design, stress-test, diff, and export cohesive themes without manually editing 400+ flat widget fields.

This plan is written against what `lumina`, `lumina-ui`, and `lumina-builder` actually implement today. It supersedes the 4-bullet placeholder under [`IMPLEMENTATION_PLAN.md`](../implementation_plans/IMPLEMENTATION_PLAN.md) §3.2 while leaving §3.1/§3.3 (per-widget custom token bindings on `NodeStyle`) orthogonally scoped for later.

---

## 1. Current State & The Architectural Hinge

### What already exists

| Layer | Status | Implementation |
|---|---|---|
| Serializable theme schema | **Done** (`ed390ff`) | `lumina_ui::ThemeConfig` + `CustomTheme` (`lumina-ui/src/theme/config.rs`): TOML/JSON load & export, sparse `base = "..."` inheritance over all 14 built-in themes, `$palette` color refs, `$material` refs to `MaterialConfig`. |
| Project storage & live canvas | **Done** (`0b3cc7c`) | `ProjectCustomTheme { name, format, source }` on `Project` (`src/description.rs`), `canvas::resolve_project_theme()` live canvas rendering, `Project::active_color_scheme()`. |
| Builder chrome live theming | **Done** (`0b3cc7c`, `8a7de9b`) | Custom `.theme.toml`/`.theme.json` loading in `src/preferences.rs` & `src/preferences_dialog.rs`, UI Size preset scaling across built-in and custom themes (`src/theme.rs`). |
| Crate export | **Done** (`0b3cc7c`) | `export::codegen` writes `src/theme.toml` or `src/theme.json`, adds `lumina-ui` `serde` feature to `Cargo.toml`, emits `CustomTheme::from_toml(include_str!("theme.toml"))` in `src/main.rs`, and sets `index.html` background. |
| Linear RGB luminance | **Done** | `lumina::Color` stores linear RGBA and exposes `Color::luminance()` (Rec. 709 / WCAG 2.1 relative luminance), `to_srgba()`, and `lerp()`. |
| Material Editor precedent | **Done** (`0611c15`) | `WorkspaceMode::Materials` (`src/materials_view.rs`, ~2,780 LOC + `src/materials.rs`, ~1,025 LOC) establishes the 3-pane studio workspace shell, interactive stage, `CurrentScreen` backdrop preview, and `Project::materials` registry. |

### The hinge problem: flat baked sub-themes

`ThemeConfig` captures **36 structs and ~420 public fields** across core tokens (`ThemeColors`, `SpacingScale`, `RadiusScale`, `TypeScale`, `ShadowScale`, `ThemeTiming`, `FocusRingTheme`), 10 platform abstraction enums/structs, and 29 widget sub-themes.

Today, built-in themes bake concrete `palette::*` colors directly into their widget sub-themes. For example, in `lumina-ui/src/theme/obsidian.rs`, `palette::ACCENT` (`#0A84FF`) is written into `button.primary_background`, `button.secondary_text`, `text_input.focus_border_color`, `text_input.cursor_color`, `checkbox.checked_background`, `slider.track_fill`, `list.selected_background`, `menu.hover_background`, `menu.selected_background`, `tabs.indicator_color`, `tabs.active_text`, `toggle.on_color`, `radio.checked_border`, `progress.fill_color`, `progress.spinner_color`, `split_view.divider_drag_color`, and `focus_ring.color` (which is why `ObsidianTheme::with_accent` manually re-stamps them).

Because `ThemeConfig::from_json_value` snapshots the base theme and deep-merges the overlay on top, changing `[colors] primary = "#F1CF88"` in a sparse TOML overlay **does not cascade** to those ~20 widget sub-theme fields — buttons, toggles, checkboxes, tabs, and focus rings remain Obsidian Blue unless every field is overridden individually.

**Consequence:** building a visual editor directly on top of raw `ThemeConfig` would either feel broken (changing Accent doesn't recolor buttons) or force users through a 420-field spreadsheet. Solving token derivation upstream in `lumina-ui` (Slice 0) is a prerequisite that cuts the builder editor's complexity in half and makes hand-authored sparse `.theme.toml` files work as expected.

---

## 2. Design Philosophy: Holistic Theme Authoring

A theme is not 420 independent values; it is a small set of perceptual relationships — polarity, neutral warmth, surface depth, accent weight, geometry, rhythm, and tactility — whose interaction creates visual hierarchy.

The editor is structured around five UX principles:

1. **Three zoom levels (DNA → Semantic Roles → Component Overrides).**
   - **DNA (~10 macro controls)** sets the whole theme's character in seconds (85–90% of typical authoring).
   - **Semantic Roles (~25 tokens)** refines the derived `ThemeColors` and scales, shown as *paired foreground-on-surface relationships*, never isolated swatches.
   - **Widget Overrides (escape hatch, on demand)** exposes per-widget sub-themes only when a user drills into a specific widget — keeping 95% of the schema out of sight until needed.
2. **Perceptual color space (OKLCH) with live contrast guardrails.**
   - Hue and warmth shifts run in OKLCH so rotating accent hue from blue to amber preserves perceptual brightness instead of collapsing contrast.
   - Real foreground/background pairs show live WCAG 2.1 contrast ratios (`AA` / `AAA` / `Fail`, computed after alpha-compositing translucent layers over their backing surface).
3. **Composed stress-test specimen, not a sterile widget grid.**
   - Hierarchy, nesting, elevation stepping, and interaction states only make sense when viewed together. The center stage defaults to a composed miniature app specimen with **pinned states** (Idle / Hover / Pressed / Focused / Disabled visible simultaneously) and one-click switching to the user's **Current Screen** or a **Side-by-Side Diff** (`split_view`).
4. **Bidirectional cross-highlighting ("click what looks wrong").**
   - Clicking an element on the specimen highlights its driving semantic token and shows its provenance (*"Driven by `colors.border` (14 widgets) — Edit token, or Override `panel.border_color`"*).
   - Hovering a token in the right rail outlines its consuming surfaces on the specimen so blast radius is visible before dragging.
5. **Sparse, diffable authored output.**
   - The editor edits a sparse overlay (`ThemeDocument`) rather than flattening 420 fields. Saved `.theme.toml` files stay ~20–60 lines with `base`, optional `[seed]`, `$palette`, `$materials`, and explicit overrides — lossless peers to hand-edited files.

---

## 3. Slice 0 — Upstream `lumina-ui`: Perceptual Color Math & Token Cascade

**Repo:** `lumina-ui` (`src/theme/color_math.rs`, `src/theme/config.rs`, `src/lib.rs`)
**Estimated size:** ~450–700 LOC (zero new external dependencies).

### 3.1 Perceptual Color Math (`lumina-ui/src/theme/color_math.rs`)

Because `lumina::Color` already stores linear sRGB `[r, g, b, a]`, OKLab/OKLCH conversion requires no sRGB gamma transfer step on input and is ~60 lines of pure Rust (Björn Ottosson's canonical linear-sRGB ↔ LMS ↔ OKLab matrices):

```rust
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness in `[0.0, 1.0]`.
    pub l: f32,
    /// Perceptual chroma (`>= 0.0`, typically `0.0..=0.33` in sRGB).
    pub c: f32,
    /// Hue angle in degrees `[0.0, 360.0)`.
    pub h: f32,
}
```

Required helpers:
- `Oklch::from_color(color: Color) -> Oklch` and `Oklch::to_color_clamped(self, alpha: f32) -> Color` (bisects chroma toward `0.0` while holding `L` and `H` fixed whenever an OKLCH triple falls outside the sRGB gamut — never clips channels independently, which shifts hue).
- `composite_over(fg: Color, bg: Color) -> Color` (standard Porter-Duff `source-over` in linear RGB so translucent borders, overlays, and tinted glass surfaces get accurate contrast readings).
- `contrast_ratio(fg: Color, bg: Color) -> f32` using `(l_hi + 0.05) / (l_lo + 0.05)` over `Color::luminance()`, after compositing `fg` over `bg` when `fg.a < 1.0`.
- `ContrastGrade` (`Fail`, `AaLarge` >= 3.0, `Aa` >= 4.5, `Aaa` >= 7.0) and `best_ink(bg: Color) -> Color` (picks highest-contrast near-white or near-black ink, guaranteeing readable `on_primary` text on bright accents like amber/lime).
- State & ramp generators:
  - `derive_hover(base: Color, is_dark: bool) -> Color` (+0.045 `L` on dark / −0.045 `L` on light in OKLCH)
  - `derive_pressed(base: Color, is_dark: bool) -> Color` (−0.055 `L` on dark / −0.09 `L` on light in OKLCH)
  - `derive_surface_ramp(polarity, neutral_hue, neutral_chroma, contrast_step) -> SurfaceRamp` producing `{ background, surface, surface_elevated, text, text_secondary, text_tertiary, border, divider, disabled, hover_overlay, press_overlay, row_stripe }`

### 3.2 Parametric `ThemeSeed` (Optional `[seed]` Table)

Add an optional `seed: Option<ThemeSeed>` field to `ThemeConfig` (`#[serde(skip_serializing_if = "Option::is_none")]`):

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePolarity {
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSeed {
    /// Light or dark polarity (drives surface ramp & hover/press direction).
    pub polarity: ThemePolarity,
    /// OKLCH hue (0..360) for neutral surfaces/text. Ignored when `neutral_chroma == 0`.
    pub neutral_hue: f32,
    /// OKLCH chroma (0.0..=0.04) tinting neutral grays (0.0 = pure achromatic, ~0.015 = cool slate / warm stone).
    pub neutral_chroma: f32,
    /// Step separation between background, surface, and elevated surface (`0.5..=2.0`, default `1.0`).
    pub surface_contrast: f32,
    /// Primary brand/accent color (serialized via `theme_color`).
    #[serde(with = "theme_color")]
    pub accent: Color,
    /// Optional explicit semantic hues; when `None`, harmonized to `accent`'s lightness/chroma.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "theme_color::opt")]
    pub success: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "theme_color::opt")]
    pub warning: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "theme_color::opt")]
    pub error: Option<Color>,
    /// Multiplier applied to the base `RadiusScale` (`0.0..=2.5`, default `1.0`).
    pub radius_scale: f32,
    /// Multiplier applied to the base `SpacingScale` (`0.75..=1.5`, default `1.0`).
    pub spacing_scale: f32,
    /// Base body font size multiplier (`0.8..=1.35`, default `1.0`).
    pub type_scale_factor: f32,
}
```

`ThemeSeed::from_theme(theme: &dyn Theme) -> Self` infers a seed from any existing theme (polarity from `colors.background.luminance() < 0.18`, neutral hue/chroma from `colors.surface`, `accent` from `colors.primary`, etc.) so starting from any built-in theme populates the DNA controls immediately with sensible values.

### 3.3 Resolution & Cascade Semantics (`ThemeConfig::from_json_value`)

Change `ThemeConfig::from_json_value` from a naive 2-step merge into a **5-stage deterministic pipeline** that tracks which JSON paths were explicitly authored in the overlay:

1. **Base snapshot:** Resolve `base` (defaulting to `DefaultTheme` when omitted) into `base_cfg: ThemeConfig`.
2. **Seed synthesis (if `overlay` contains `"seed"`):** Apply `ThemeSeed::apply_to_tokens(&mut working_cfg)` to synthesize `colors`, `radii`, `spacing`, `type_scale`, and derived `focus_ring` / `shadows` polarity.
3. **Explicit core-token merge:** Deep-merge any explicitly authored top-level core sections (`font_family`, `colors`, `spacing`, `radii`, `timing`, `focus_ring`, `shadows`, and the 10 platform abstractions) from `overlay` onto `working_cfg`.
4. **Semantic → widget cascade (`cascade_tokens_to_sub_themes`):** For every widget sub-theme field that maps to a semantic role (accent, surface, elevated surface, text, secondary text, border, divider, selection, hover overlay, disabled, radii, spacing):
   - **Only update fields NOT explicitly present in `overlay`** (checked via a `HashSet<String>` of dotted paths collected from `overlay`, e.g. `"button.primary_background"`).
   - **Diff-guarded:** only cascade a role when that semantic token actually changed relative to `base_cfg` (or `[seed]` is present). This guarantees that an unmodified `base = "obsidian"` round-trips bit-for-bit identically, and that changing *only* `colors.primary` recolors all accent-bearing slots while leaving `ObsidianTheme`'s carefully tuned dark surface tints untouched.
   - **Surface-rich themes (`AquaTheme`, `VistaTheme`):** when `colors.primary` changes on a theme with `button.primary_surface: Some(ButtonSurface { .. })`, shift the surface's gradient stops and focus halo hue in OKLCH unless `button.primary_surface` was explicitly set in `overlay`.
5. **Explicit widget overrides & reference expansion:** Deep-merge explicit widget sub-theme fields from `overlay`, then run `resolve_references` (`$palette`, `$colors`, `$materials`).

#### Cascade Map (Semantic Role → Sub-Theme Fields)

| Semantic Token | Derived Sub-Theme Fields (when not explicitly overridden) |
|---|---|
| `colors.primary` | `button.{primary_background, primary_hover, primary_pressed, primary_text (best_ink), secondary_text}`, `text_input.{focus_border_color, cursor_color}`, `checkbox.{checked_background, check_color (best_ink)}`, `slider.track_fill`, `list.{selected_background, selected_text (best_ink)}`, `menu.{hover_background, selected_background, selected_text (best_ink)}`, `tabs.{indicator_color, active_text}`, `toggle.on_color`, `radio.checked_border`, `progress.{fill_color, spinner_color}`, `split_view.{divider_hover_color (@0.3a), divider_drag_color}`, `table.resize_handle_color (@0.4a)`, `focus_ring.color (@0.7a)`, `colors.selection (@0.3a, if un-overridden)` |
| `colors.background` / `surface` / `surface_elevated` | `panel.background` (preserving base alpha), `menu.background`, `menu_bar.background` (preserving alpha), `toast.background`, `popover.background`, `dialog.background`, `table.header_background`, `checkbox.unchecked_background`, `text_input.background` (nudged +1 step on dark / white on light) |
| `colors.text` / `text_secondary` / `text_tertiary` | `label.{color, secondary_color}`, `text_input.{text_color, placeholder_color}`, `menu.{shortcut_color, chevron_color, section_color}`, `menu_bar.{title_color, active_text}`, `tabs.inactive_text`, `toast.text_color`, `table.{header_text_color, sort_indicator_color}`, `split_view.handle_color` |
| `colors.border` / `divider` | `panel.border_color`, `text_input.border_color`, `menu.{border_color, separator_color}`, `menu_bar.border_color`, `tabs.border_bottom`, `split_view.divider_color`, `table.border_color` |
| `colors.error` | `focus_ring.danger_color (@0.5a)`, `button.{danger_background, danger_hover, danger_pressed, danger_text (best_ink)}` |
| `colors.hover_overlay` / `disabled` | `button.{ghost_hover_background, disabled_background}`, `checkbox.hover_background`, `list.hover_background`, `menu_bar.hover_background`, `tabs.hover_background` |
| `radii` / `control_shape` | `button.corner_radius`, `text_input.corner_radius`, `panel.corner_radius`, `menu.corner_radius`, `toast.corner_radius`, `dialog.corner_radius`, `tooltip.corner_radius`, `badge.corner_radius` |

### 3.4 Provenance Inspection API (`ThemeConfig::field_provenance`)

Expose a lightweight query on `ThemeConfig` (or a sibling helper `TokenUsage`) mapping each semantic role (`ThemeColorRole` enum — no stringly-typed guesses!) to the list of sub-theme fields it feeds. The builder uses this exact table for:
- Hover-highlighting affected widgets on the specimen
- Showing *"affects 14 widgets"* provenance copy when clicking an element
- Rendering derived-vs-overridden indicator dots accurately.

---

## 4. Builder Data Model — Sparse `ThemeDocument`

**Repo:** `lumina-builder` (`src/theme_editor.rs` for pure data/serialization/diagnostics, `src/theme_view.rs` for workspace UI)

To avoid flattening a theme into 420 keys on the first slider drag, the Theme Editor operates on an in-memory sparse representation (`ThemeDocument`) synchronized to `Project::custom_theme`:

```rust
pub struct ThemeDocument {
    pub name: String,
    pub base: String,                              // canonical BUILTIN_THEME_NAMES entry
    pub format: ThemeFileFormat,                   // Toml (default) or Json
    pub seed: Option<ThemeSeed>,                   // present when macro DNA controls are active
    pub palette: BTreeMap<String, Color>,          // named $palette entries
    pub material_refs: BTreeMap<String, String>,   // e.g. "panel" -> project material name
    pub font_family: Option<String>,
    /// Explicit sparse overrides stored as a JSON object tree mirroring ThemeConfig
    /// (only keys the user intentionally changed from base/seed).
    pub overrides: serde_json::Map<String, serde_json::Value>,
}
```

Key invariants:
- **Single source of truth:** `ThemeDocument::to_source()` emits canonical, clean TOML/JSON (`name`, `base`, optional `[seed]`, `[palette]`, referenced `[materials.*]` copied from `Project::materials`, and only the keys in `overrides`). `ThemeDocument::from_source(&str)` parses any existing `ProjectCustomTheme` back into `ThemeDocument` without losing hand-authored overrides.
- **Project material linkage:** When a theme binds `panel.material`, `menu.material`, or `tooltip.material` to a named `Project::materials` entry (from §1.15), editing that material in `WorkspaceMode::Materials` updates the theme preview and exported `src/theme.toml` automatically.
- **Auto-fork on first edit:** Just like `Materials` presets, selecting any built-in `AppTheme` (e.g. `Obsidian`) lets you inspect it read-only; dragging any DNA slider or editing a token forks it into `Project::custom_theme` with `base = "obsidian"` and switches `project.app_theme = AppTheme::Custom` inside one undoable transaction.
- **Undo/redo integrity:** Every committed edit pushes onto `UndoStack` (coalescing continuous slider/color-picker drags into one undo step on pointer-up, matching `materials_view.rs`). Undoing back before the fork restores the prior `AppTheme` and resyncs `app_theme_idx` + `active_color_scheme()`.

---

## 5. Workspace UI — `WorkspaceMode::Theme`

Add `Theme` to `WorkspaceMode` (`Screens | Theme | Materials | Distribute`) in the top workspace mode bar (`src/workspace.rs`, menu `View ▸ Theme`, shortcut `⌘3` / `Ctrl+3` or next available mode chord, and command palette entry).

The view reuses `lumina-ui`'s `split_view` in the same 3-pane studio geometry as `WorkspaceMode::Materials`:

```
┌──────────────────┬───────────────────────────────────────────────┬──────────────────────┐
│  LEFT PANE       │  CENTER STAGE                                 │  RIGHT PANE          │
│  (~230px)        │  (flex 1)                                     │  (~310px)            │
│                  │  ┌─────────────────────────────────────────┐  │  [Contrast: 8/8 AA✓] │
│  Project Theme   │  │ [Specimen] [Current Screen] [Split Diff]│  │  [DNA][Tokens][Wdgt] │
│  • Name + Base   │  │                     [Bg] [Chrome Live]  │  │                      │
│  • Fork / Reset  │  ├─────────────────────────────────────────┤  │  ▸ Polarity & Neutral│
│  • Import/Export │  │                                         │  │    Light / Dark      │
│                  │  │   Composed Miniature App Specimen       │  │    Warmth • Chroma   │
│  Built-in Bases  │  │   ┌─ A. Nested Elevation Stack ──────┐  │  │    Surface Depth     │
│  • Frosted       │  │   │  bg → toolbar → card → menu      │  │  │  ▸ Accent & Semantics│
│  • Obsidian      │  │   └──────────────────────────────────┘  │  │    OKLCH Accent      │
│  • Glass         │  │   ┌─ B. Pinned State Strip ──────────┐  │  │    Auto-Harmonize ✓  │
│  • Ember ...     │  │   │  Idle | Hover | Press | Focus|Dis│  │  │  ▸ Geometry          │
│                  │  │   └──────────────────────────────────┘  │  │    Shape + Radius ×  │
│  Palette ($refs) │  │   ┌─ C. Dense Form + Data + Toasts ──┐  │  │  ▸ Rhythm & Type     │
│  • + Add swatch  │  │   └──────────────────────────────────┘  │  │    Font, Density, ×  │
│                  │  │   ┌─ D. Type Ramp + Spacing Ruler ───┐  │  │  ▸ Tactile & Motion  │
│  Linked Materials│  │   └──────────────────────────────────┘  │  │    Elevation, Spring │
│  • Panel → ...   │  │                                         │  ├──────────────────────┤
│  • Edit in Mats↗ │  │  (Optional collapsible TOML drawer)     │  │ [Copy TOML] [Save…]  │
└──────────────────┴──┴─────────────────────────────────────────┴──┴──────────────────────┘
```

### 5.1 Left Pane — Theme Library, Palette & Materials

- **Active Theme header:** editable theme `name`, `base` dropdown (all 14 built-in themes), **Reset Overrides** (with confirmation when overrides > 0), **Import `.toml`/`.json`**, and **Save to Builder Themes** (registers the theme in `Settings` so it appears in Preferences).
- **Built-in Themes browser:** compact swatch-preview list of the 14 built-in themes (showing 4-dot mini palette: `background`, `surface`, `primary`, `text`). Clicking previews read-only; editing forks into the project with `base` set to that theme.
- **Named Palette (`$palette`):** add/rename/delete reusable color tokens (e.g. `$brand`, `$brand_muted`) that can be picked in the Tokens/Widgets tabs so multiple slots share one source color.
- **Linked Optical Materials (`$materials`):** shows the 3 material slots (`panel`, `menu`, `tooltip`) bound to `Project::materials` (or None), with an **"Edit in Materials"** button that switches to `WorkspaceMode::Materials` with that material selected.
- **Overrides Summary badge:** `"Modified (7)"` filter chip jumping directly to every non-inherited field.

### 5.2 Center Stage — Holistic Specimen & Comparative Views

All specimen widgets render through the resolved `CustomTheme` directly (never through builder chrome's `StudioTheme`), so what the user sees is 1:1 with the real `lumina-ui` render pipeline.

#### Stage Top Bar
- **Mode switcher:** `Specimen` | `Current Screen` | `Split Diff`
- **Diff target picker** (visible in `Split Diff`): compare active theme against its `base`, any built-in reference (`Frosted`, `Obsidian`, `High Contrast`), or an inverted-polarity preview.
- **Live Chrome toggle:** `"Preview on Builder"` — temporarily routes the builder's own chrome through the edited theme (with a visible banner + `Esc` / toggle to revert immediately, never mutating saved preferences unless the user clicks *Save to Builder Themes*).
- **Source Drawer toggle:** `</> TOML` button opens a bottom split showing the live generated sparse TOML/JSON (editable on apply, with inline `ThemeError` diagnostics).

#### Specimen View (Default — 4 Simultaneous Zones)
1. **Zone A — Nested Elevation Stack:** A miniature window frame containing a top `toolbar` + `menu_bar`, a left `list_view` sidebar with one active selection, a main `panel` card with a header + `divider`, a floating `menu` / `popover` preview layered above it, and a compact `dialog` preview. Immediately exposes whether `background → surface → surface_elevated`, borders, shadows, and glass blur separate cleanly.
2. **Zone B — Pinned State Strip:** Real `lumina-ui` `button` (Primary & Secondary), `text_input`, `checkbox`, `toggle`, and `tabs` rendered across **Idle | Hover | Pressed | Focused | Disabled** simultaneously (using each widget's preview/state APIs or theme-resolved state styles), so hover deltas, focus-ring contrast, and disabled legibility are judged in one glance without chasing states with the pointer.
3. **Zone C — Dense Form, Data & Feedback Cluster:** A tight form row (`text_input` with placeholder, focused input, error-state input, `select`, `slider`, `radio`), a 4-row `table` with zebra `row_stripe` and one selected row, `badge` / `chip` tags, and stacked `toast` previews (Info / Success / Warning / Error). Tests visual noise and semantic color balance at real app density.
4. **Zone D — Type Ramp & Spacing/Radius Ruler:** Live samples of key `TypeScale` tiers (`display`, `title`, `headline`, `body`, `caption`, `overline`) next to labeled `SpacingScale` bars and `RadiusScale` rounded squares so rhythm and geometry changes read quantitatively.

#### Current Screen View
Reuses `canvas::render_screen_backdrop(&project, active_screen)` (with a screen selector pill when the project has multiple screens) so designers immediately verify their theme against their actual layout before returning to `Screens`.

#### Split Diff View
Uses `lumina-ui`'s `split_view` (or a clipped dual-render wipe divider) rendering the **same Specimen or Current Screen** on both sides: left = reference/base theme, right = edited theme. Makes subtle changes (radius +2px, warm vs. cool neutral, shadow weight, density) unmistakable.

#### Bidirectional Cross-Highlighting (Slice 2)
- Each specimen region carries a `ThemeInspectTarget { primary_role: ThemeColorRole, widget_section: WidgetThemeSection }` click handler. Clicking a region shows a compact provenance popover/banner at the top of the right rail (*"Button Primary — driven by `colors.primary` (14 widgets)"*) with two direct actions: **Edit `colors.primary`** (focuses Tokens tab) or **Override `button`** (focuses Widgets tab scrolled to Button).
- Hovering any semantic token row in the Right Pane sets a `Signal<Option<ThemeColorRole>>` that draws a subtle dashed highlight around consuming regions in the Specimen.

### 5.3 Right Pane — 3-Zoom Control Rail

#### Sticky Contrast Health Header
Always visible above the tabs. Evaluates 8 load-bearing foreground/background pairs via `color_math::contrast_ratio` (with alpha compositing):
1. `text` on `background` (target >= 4.5:1 AA; 7:1 AAA)
2. `text` on `surface` (>= 4.5:1)
3. `text_secondary` on `surface` (>= 4.5:1)
4. `text_tertiary` on `surface` (>= 3.0:1 large/muted)
5. `button.primary_text` on `button.primary_background` (>= 4.5:1)
6. `list.selected_text` on `list.selected_background` (>= 4.5:1)
7. `border` (composited) on `surface` (non-text UI cue >= 1.5:1 subtle / 3.0:1 strong)
8. `focus_ring` (composited) on `surface` (>= 3.0:1 WCAG 1.4.11)

Displays a compact badge (`8/8 AA` in green, or `2 warnings` in amber). Clicking expands the failing rows with one-click **"Auto-fix lightness"** (nudges OKLCH `L` minimally until the target ratio passes).

#### Tab 1: DNA (Macro Controls)
Collapsible `disclosure_group` sections:
- **Polarity & Neutrals:** `Light / Dark` toggle, Neutral Hue slider (`0°–360°` with quick presets: Pure, Cool Slate, Warm Stone, Match Accent), Neutral Chroma slider (`0.000–0.035`), Surface Depth slider (`0.5×–2.0×`).
- **Accent & Semantics:** `color_swatch` + OKLCH hue/chroma/lightness controls for `accent`, plus an `"Auto-harmonize semantics"` toggle (derives `success`, `warning`, `error` at matched perceptual lightness/chroma; uncheck to pick individually).
- **Geometry:** `ControlShape` picker (`Rounded`, `Pill`, `Sharp`, `Squircle`), Corner Radius scale slider (`0.0×–2.5×`).
- **Rhythm & Type:** Font family input/picker (System Inter + installed/custom family name), `Density` picker (`Compact`, `Regular`, `Comfortable`), Spacing multiplier (`0.75×–1.5×`), Type scale factor (`0.8×–1.35×`).
- **Tactile & Motion:** `ElevationStyle`, `InteractionFeedback`, `SeparatorStyle`, `TextFieldVariant`, `ButtonOrder`, `MotionProfile` (`spring_duration` ms + `spring_bounce` + quick presets: Crisp / Balanced / Bouncy / Reduced).

#### Tab 2: Tokens (Semantic Roles & Scales)
- **Surface & Ink Matrix:** Three layered preview cards (`background`, `surface`, `surface_elevated`) showing `text`, `text_secondary`, `text_tertiary`, `border`, and `divider` *on top of each surface* with inline contrast ratio pills (`13.2:1 AAA`). Clicking any swatch opens `color_picker` or lets you bind a `$palette` reference.
- **Interactive & Status Colors:** `primary`, `secondary`, `selection`, `focus_ring`, `hover_overlay`, `press_overlay`, `disabled`, `row_stripe`, `success`, `warning`, `error`.
- **Scales:** `SpacingScale` (`xs`..`xxl`), `RadiusScale` (`none`..`full`), `ShadowScale` (`xs`..`xl` offset/blur/alpha), `ThemeTiming` (ms), `FocusRingTheme` (width, offset, style), and `TypeScale` tiers.
- Every field shows a **dot** when explicitly overridden from base/seed and a subtle reset icon (`↺`) to return it to derived.

#### Tab 3: Widgets (Targeted Sub-Theme Overrides)
- Filter input + category selector (`Actions`, `Inputs`, `Containers`, `Navigation`, `Overlays`, `Data`, `Feedback`) + `"Modified only"` toggle.
- Renders grouped controls for the **selected widget sub-theme only** (avoiding 420 simultaneous inputs in the layout tree).
- Inherited/derived values render muted; editing writes a sparse override into `ThemeDocument.overrides` and lights the override dot.
- `Panel`, `Menu`, and `Tooltip` sections include a **Material** dropdown binding to `Project::materials` (`$material_name`) plus *"Edit in Materials"*.

#### Sticky Footer
- **"Copy TOML"** (or JSON, matching `ThemeDocument.format`) — copies the clean sparse document to clipboard with a toast confirmation.
- **"Export File…"** — native save dialog writing `<name>.theme.toml` / `.theme.json` (on WASM: triggers download / clipboard copy).

---

## 6. Phased Delivery Plan

Each slice leaves both repos building, formatted, linted, and tested with no placeholder UI.

### Slice 0 — `lumina-ui`: OKLCH Math, `ThemeSeed`, & Token Cascade (~450–700 LOC) ✅
- [x] Add `lumina-ui/src/theme/color_math.rs` (`Oklch`, gamut-preserving clamping, `composite_over`, `contrast_ratio`, `ContrastGrade`, `best_ink`, `derive_hover`/`derive_pressed`, `derive_surface_ramp`).
- [x] Add `ThemePolarity`, `ThemeSeed`, and `ThemeConfig::seed` behind the existing `serde` feature in `lumina-ui/src/theme/config.rs`.
- [x] Implement 5-stage resolution + `cascade_tokens_to_sub_themes` in `ThemeConfig::from_json_value` so sparse `[seed]` and `[colors]`/`[radii]`/`[spacing]` edits cascade cleanly to un-overridden widget sub-themes while preserving explicit overrides and exact built-in round-trips.
- [x] Add `ThemeColorRole` + `ThemeConfig::role_consumers(role)` provenance table.
- [x] Unit tests: OKLCH round-trip & gamut clamping, WCAG contrast pairs (incl. translucent compositing), cascade precedence (`base < seed < semantic < widget override`), and regression test verifying all 14 built-in themes still round-trip unchanged.

### Slice 1 — `lumina-builder`: Theme Editor MVP (`WorkspaceMode::Theme`) (~1,800–2,400 LOC) ✅
- [x] Add `src/theme_editor.rs`: `ThemeDocument` sparse model, bidirectional sync with `ProjectCustomTheme`, `ContrastAudit` (8 pairs + auto-fix lightness), and undo-friendly edit helpers.
- [x] Add `WorkspaceMode::Theme` to `src/materials_view.rs` / `src/workspace.rs` (mode pill bar, `View ▸ Theme Workspace` menu item).
- [x] Build `src/theme_view.rs`:
  - Left pane: Active Theme header (name, base, reset, import/export) + 14 Built-in Bases browser.
  - Center stage: **Specimen** (all 4 zones: Elevation Stack, Pinned State Strip, Dense Form/Data/Toasts, Type/Spacing/Radius Ruler) + **Current Screen** view + collapsible live TOML/JSON drawer.
  - Right pane: Sticky Contrast Health Header + **DNA** tab (~10 macro controls) + **Tokens** tab (Surface & Ink Matrix, Interactive/Status colors, Scales) + sticky Copy/Export footer.
- [x] Headless `ViewTree::compute_layout` tests verifying the 3-pane layout, non-overlapping header/scroll/footer regions, and non-collapsed separators.

### Slice 2 — `lumina-builder`: Deep Polish, Overrides, Diff & Cross-Highlighting (~1,200–1,600 LOC) ✅
- [x] **Widgets tab** in the right pane: category-scoped sub-theme override editors with derived-vs-overridden indicators, per-field/per-widget reset, and `$materials` linkage to `WorkspaceMode::Materials`.
- [x] **Bidirectional cross-highlighting:** click specimen element → inspect provenance & jump to token/widget; hover token → highlight consuming specimen regions.
- [x] **Side-by-Side Split Diff** mode on the center stage (`Active vs. Base`, `Active vs. Built-in`, `Light vs. Dark`).
- [x] **Named `$palette` manager** in the left pane + palette-ref picker in color editors.
- [x] **"Preview on Builder" live chrome toggle** + **"Apply to Builder"** action writing into `Settings`.

### Slice 3 — Paired Light/Dark Project Themes & Contrast Health Unification ✅
- [x] Optional `ProjectCustomTheme::dark_source` (backward-compatible with single `ProjectCustomTheme`) exporting `src/theme.*` + `src/theme_dark.*`, `ThemeContext::new(light, dark)` in `src/main.rs`, and `@media (prefers-color-scheme: dark)` in `index.html`, with Light/Dark pole authoring and `DiffTarget::PairedPole` inside `WorkspaceMode::Theme`.
- [x] Surface `ContrastAudit` warnings across both poles in the builder's main workspace status bar with one-click jump to the expanded Contrast Health Header.

---

## 7. Interactions & Non-Goals

- **§1.15 Material Editor:** Optical materials stay authored in `WorkspaceMode::Materials`. The Theme Editor binds named project materials into `panel.material`, `menu.material`, and `tooltip.material` and jumps to Materials to tune optical parameters — no duplicate blur/refraction sliders.
- **§3.1 / §3.3 Node-Level Custom Tokens:** Binding arbitrary custom tokens onto individual canvas nodes (`NodeStyle`) is separate and builds cleanly on top of `$palette` and `ThemeDocument` later.
- **§1.5 Export:** No breaking change to `src/theme.toml` / `src/theme.json` export; Slice 0's `[seed]` and cascade run inside `lumina_ui::CustomTheme::from_toml`, so exported apps automatically inherit the exact same resolution with zero extra codegen.
- **No `unsafe`, no new crates:** OKLCH math and WCAG contrast live in ~100 lines of pure Rust inside `lumina-ui`.

---

## 8. Verification Checklist

- `lumina-ui`: `cargo test --features serde` (OKLCH, contrast, cascade precedence, all 14 built-in round-trips), `cargo clippy --all-features --all-targets`, `cargo fmt --check`.
- `lumina-builder`: `cargo test` (including `ThemeDocument` sparse round-trip, undo/redo + `active_color_scheme` sync, custom-theme export compilation test, headless `ViewTree::compute_layout` layout tests for `theme_view`), `cargo clippy --all-targets`, `cargo fmt --check`, and `cargo check --target wasm32-unknown-unknown`.
- Visual check via `lumina` MCP or native run: verify Specimen states, live accent cascade across all 4 specimen zones, `Current Screen` live update, `Split Diff`, and dark/light contrast readability.
