# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Theme Editor `SegmentedControlTheme` & `SegmentedControlStyle::Joined` parity (`theme_editor`, `theme_view`):**
  - Added **Segmented Control** (`segmented_control`) to the Theme Editor's **Widgets** tab with a **Layout Style** (`Track (Sliding Pill)` / `Joined (Flush Capsule)`) picker plus track/active color and spacing/border token overrides, and added a live interactive `SegmentedControl` to the Theme Editor Specimen stage with click-to-inspect provenance.
- **Screen-reader labels across Builder's own panels (`editor_ui`, `preferences_dialog`, `inspector`, `token_inspector`, `ship`, `theme_view`):**
  - Adopted `lumina-ui 0.4.4`'s `.label(...)` and `.a11y_label(...)` builders across shared row helpers (`slider_num_row`, `toggle_row`, `select_row`), Preferences, the Property/Style/Section Inspectors, the Token Inspector, Build & Distribute, and the Theme Editor so two-column and stacked controls publish explicit accessible names to screen readers.

### Fixed
- **Validated form-input accessibility labels in exported codegen, Live Preview, and Canvas (`export`, `preview`, `canvas`, `widget_render`, `Cargo.toml`):**
  - Updated Rust export codegen, Live Preview, and Canvas builders to emit/apply `.label(...)` before `.build()` on `TextInput`, `TextArea`, `NumberInput`, `Select`, `Combobox`, `DatePicker`, `Calendar`, `Slider`, `RadioGroup`, `Tabs`, and `SegmentedControl` — and `.a11y_label(...)` before `.build()` on `Toggle` and `Checkbox` — so accessible names attach directly to the inner semantic control (`Role::TextField` / `Role::ComboBox` / `Role::Switch` / `Role::Checkbox`) even when validation wraps the input in an error-drawer container, without emitting duplicate post-`.build()` `.label(...)` calls.
  - Bumped `lumina-builder`'s `lumina-ui` dependency and exported `Cargo.toml` version floor to `0.4.4`.

## [0.4.3] - 2026-12-30

### Added
- **Intrinsic sizing keywords and Flexbox line wrapping (`description`, `canvas`, `preview`, `inspector`, `export`, `live_connect`):**
  - Added **Fit Content**, **Min Content**, and **Max Content** (`Dimension::{FitContent, MinContent, MaxContent}`) options to the **Width**, **Height**, and **Flex Basis** editors in both the Style Inspector and Live Connect Inspector, with full Canvas/Preview rendering and Rust codegen parity.
  - Added `NodeStyle::flex_wrap` (**Wrap**: `No Wrap`, `Wrap`, `Wrap Reverse`, `Balance`, `Balance Reverse`) under the Inspector's **Flex** section for container nodes, applied live on Canvas & Preview and exported as `.flex_wrap(FlexWrap::...)` with automatic `lumina::FlexWrap` imports.

## [0.4.2] - 2026-12-30

### Added
- **Unified `Cmd+K` / `Ctrl+K` Command Palette (`workspace`, `workspace/chrome`, `keybindings`, `shortcuts`, `lib`):**
  - Added a remappable `APP_COMMAND_PALETTE` (`Cmd+K` / `Ctrl+K`) shortcut and **View → Command Palette…** menu entry backed by `lumina_ui::widgets::command_palette`, `CommandItem::from_registry`, and `lumina_ui::dispatch_action`.
  - Fuzzy-searches every registered Builder action (with live remapped shortcut badges and recent-command memory), active project screens (**Go to Screen**), **Starter Templates**, and every widget in the catalog (**Insert Widget**), with 2-step `Escape` (clears filter first, then dismisses) and zero idle rebuild cost when closed.
- **Layers Panel drag-to-reorder, container reparenting, and Palette-to-Layer drop (`tree_panel`, `canvas/actions`):**
  - Built on `lumina_ui::widgets::TreeView::decorate_row` and `CanvasState::{move_node_in_tree, insert_palette_widget_at_node}`: drag any unlocked non-root layer row onto a sibling to reorder in place, drag onto a container (or slotted component instance) to reparent and auto-expand it, or drag a widget straight from the Palette onto any Layers row.
  - Enforces root, locked-node, cycle, and state-variant boundary isolation guards without pushing empty undo entries, and records every valid move/insert as a single undoable edit.
- **Curated Starter Project Templates (`templates`, `welcome`, `workspace/io`, `workspace/chrome`):**
  - Added four responsive, accessible, multi-pattern starter templates — **Desktop Sidebar App**, **Settings & Preferences**, **Sign In & Onboarding**, and **Data Dashboard** — accessible from the Welcome dialog's **Starter Templates** grid, **File → New from Template**, and the `Cmd+K` Command Palette.
- **Content-pattern widgets (`Alert`, `EmptyState`, `ErrorState`, `Skeleton`) across all Builder layers (`description`, `palette`, `icons`, `widget_render`, `canvas`, `preview`, `inspector`, `validation`, `a11y_audit`, `export`):**
  - Added `Widget::Alert` (`Info`/`Success`/`Warning`/`Error` variants with optional title), `Widget::EmptyState` (title, description, icon, primary action + `on_click`), `Widget::ErrorState` (title, description, retry label + `on_click`), and `Widget::Skeleton` (`Lines`/`Block`/`Circle` shapes and line count) with full Palette, Canvas, Interactive Preview, Inspector, Accessibility Audit, Validation, Component Overrides, and standalone Rust export parity.
- **`0.4.1` / `0.4.2` widget property parity (`description`, `widget_render`, `canvas`, `preview`, `inspector`, `export`):**
  - `SegmentedControl`: per-option icon names (`option_icons`) and `icon_only` toggle (exporting `.icons(...)` and `.icon_only(true)`).
  - `TextInput`: `password`, `reveal_toggle`, `clearable`, and `leading_icon` controls (exporting `ImeContentKind::Password`, reactive reveal state + eye/eye-off toggle, `.clearable(true)`, and `.leading_icon(...)`).
  - `ProgressBar`: `indeterminate` toggle (exporting `.indeterminate(true)`).
  - `Table`: table-level `striped` toggle and per-column `sortable` & `resizable` toggles (exporting `.striped(true)`, `.sortable(true)`, and `.resizable(true)`).

### Fixed
- **Migrated all desktop native file and confirmation dialogs to non-blocking `FileDialog::present_*` APIs (`workspace`, `preferences_dialog`, `export_dialog`, `pdf_export_dialog`, `a11y_report_dialog`, `i18n_dialog`, `theme_view`, `materials_view`, `ship`, `icon_browser`, `asset_sidebar`, `inspector`, `version_history_dialog`, `live_connect`):** replaced every synchronous `FileDialog::open_file`, `open_directory`, `save_file`, `yes_no`, and `error` call (including quit confirmation via `request_close()`) with non-blocking `lumina::FileDialog::present_*` sheets/dialogs, eliminating the macOS `winit#3992` `runModal()` event-handler re-entrancy abort and keeping the Builder UI responsive across macOS, Linux, and Windows while native dialogs are open.

## [0.4.1] - 2026-12-29

### Added
- **Pure-Rust Vector PDF 1.7 Prototype Deck Export (`File → Export Vector PDF…`, `lumina-builder export-pdf`, Desktop + WebAssembly):**
  - Added a dedicated **Export Vector PDF** modal (`src/pdf_export.rs`, `src/pdf_export_dialog.rs`) powered by `lumina::pdf::PdfDocument` (zero GPU, `unsafe_code = "forbid"`) supporting **All Screens** or **Current Screen**, **Artboard Size (1:1)** / **US Letter** / **A4** + landscape orientation, optional screen title headers & page numbers, and Light/Dark appearance selection — saving via native file dialog on desktop and triggering instant browser Blob downloads on WebAssembly.
  - Added the headless `lumina-builder export-pdf <project.lumina> --output <deck.pdf> [--screen <name>] [--page <auto|letter|a4>] [--landscape] [--headers] [--dark]` CLI subcommand for zero-GPU CI prototype deck generation.
- **Migrated Accessibility Audit PDF reports onto `lumina::pdf` (`src/a11y_audit.rs`, `src/a11y_report_dialog.rs`):**
  - Replaced the legacy WinAnsi-only uncompressed PDF 1.4 writer with `PdfDocument::add_paginated_view_tree` for full Unicode support, `FlateDecode` compression, vector glyph outlines, and searchable text across desktop, CLI (`lumina-builder audit --format pdf`), and WebAssembly (**Download PDF** in the Accessibility Audit Report dialog).
- **Spell Check toggle for `TextInput` and `TextArea` (`description`, `inspector`, `preview`, `export`):** added backwards-compatible `spellcheck: bool` (omitted from `.lumina` JSON when `false`), a plain-language **Spell Check** checkbox in the Properties inspector, live `.spellcheck(true)` preview wiring, and `.spellcheck(true)` Rust export codegen with zero default boilerplate.
- **Variable Font Axes authoring (`description`, `validation`, `inspector`, `widget_render`, `canvas`, `preview`, `export`):** added `NodeStyle::font_variations: Option<BTreeMap<String, f32>>` (validated for 4-byte ASCII tags and finite axis values, merged tag-by-tag across responsive breakpoints, omitted from JSON when unset), a plain-language **Variable Font Axes** editor in the Style Inspector (`Weight`, `Width`, `Slant`, `Optical Size`, `Grade`), live WYSIWYG rendering across Canvas and Live Preview, and `rustfmt`-clean `.font_variations(FontVariations::new()...)` codegen on `Label`, `RichLabel`, `TextInput`, and `TextArea`.

## [0.4.0] - 2026-12-28

### Added
- **Linux `.rpm` packaging in Distribute (`ship`):** bumped `cargo-ship-cli` to `0.2.3` and added `.rpm` as a selectable Linux format pill alongside `.deb`, `AppImage`, and `pacman` in the Distribute workspace (pure-Rust packaging, no `rpmbuild` or icon required).
- **Cross-platform Window Chrome authoring, Canvas clearance guide, Live Preview, and codegen (`description`, `validation`, `inspector`, `canvas`, `preview`, `workspace`, `export`):**
  - Added serializable `WindowBackdrop` (`None`, `UnderWindow`, `Sidebar`, `Hud`) and `WindowChrome` (`unified_titlebar`, `traffic_light_inset`, `backdrop`, `floating_utility`) on `Project::window_chrome` and `ScreenPresentation::Window::chrome` (omitted from `.lumina` JSON when default, with finite non-negative `TRAFFIC_LIGHT_INSET` validation).
  - Added plain-language **Window Chrome** controls (`Unified Titlebar`, conditional `Traffic-Light Inset` X/Y inputs, `Window Backdrop`, plus `Floating Utility Window` for secondary windows) in the Screen Inspector, a non-interactive Canvas traffic-light clearance guide when `Unified Titlebar` is active, automatic transparency checkerboard when a backdrop is selected, live `.macos_chrome(...)` wiring on desktop secondary and popped-out Live Preview windows, and `rustfmt`-clean `.macos_chrome(MacosWindowChrome::build(|c| { ... }))` export codegen with zero default boilerplate.
- **System Accent & Text Scale preferences and live simulation (`description`, `theme_view`, `a11y_audit`, `workspace`, `preview`, `export`):**
  - Added `Project::follow_system_accent` (default `false`) and `Project::follow_system_text_scale` (default `true`, both omitted from `.lumina` JSON when default), an undoable **System Preferences** card in the Theme workspace (`Follow System Accent` and `Follow System Text Scale`), and `rustfmt`-clean `.follow_system_accent(true)` / `.follow_system_text_scale(false)` codegen on `ThemeContext` in exported `main.rs`.
  - Expanded the Accessibility Simulation popover and Live Preview simulation bar with live **Text Scale** presets (`85%`, `100%`, `125%`, `150%`, `200%` via `TypeScale::scaled`) and **System Accent** preview presets (`Theme Default`, `Blue`, `Purple`, `Pink`, `Orange`, `Green`, `Graphite`, preserving High Contrast palettes under High Contrast mode) with toolbar status summaries and one-click **Reset**.

### Changed
- **Bumped MSRV from Rust `1.94` to `1.96`** (matching `lumina-engine 0.4` / `lumina-ui 0.4`).
- **Exported Rust codegen uses `0.4.0` `#[non_exhaustive]` builders (`export`, `materials`):** updated single-mode app export (`src/export/codegen.rs`) to construct `lumina::PreferenceOverrides` via `PreferenceOverrides::new().with_color_scheme(...)` and updated backdrop material codegen (`src/materials.rs`) to emit `AdaptiveVibrancyConfig::build(|a| ...)` instead of struct literals.
- **Adapted `lumina-builder` to Wave 3 `#[non_exhaustive]` SemVer boundaries (`theme`, `theme_view`, `theme_editor`, `tokens`, `live_connect`):** migrated `StudioTheme`, design tokens, `ThemeSeed`, `TraceScopeCallbacks`, and trace capture test fixtures to `::build(|...| ...)` / `.with(|...| ...)` / `::new(...)` constructors.

## [0.3.4] - 2026-12-27

### Added
- **Multi-window desktop authoring, Live Preview windows, and signal-native codegen (`description`, `inspector`, `tree_panel`, `canvas`, `flow_view`, `preview`, `design_lint`, `export`):**
  - Added `ScreenPresentation::Window { title, open_on_launch, allow_multiple, resizable, decorations, transparent, min_width, min_height, max_width, max_height }` and `Project::close_policy: ProjectClosePolicy` (`ExitOnPrimaryClose` / `ExitWhenAllClosed`), omitted from `.lumina` JSON when unset for backwards compatibility.
  - Added plain-language **Window** presentation controls in the Screen Inspector (`Window Title`, `Open on Launch`, `Allow Multiple Copies`, `Resizable`, `Show Titlebar`, `Transparent Background`, `Minimum Size` / `Maximum Size`) and project **Close Behavior**, `Window` badges in the Screens sidebar, Canvas artboard header, and Flow View cards, plus dashed `"Opens window"` edges in Flow View.
  - Wired Live Preview on desktop to spawn real native OS windows (`lumina_ui::WindowManager`) for secondary `Window` screens — including automatic launch of `open_on_launch: true` windows on enter and restart, single-instance focus deduplication vs. multi-instance spawning, and `NavigateBack` closing the secondary window — with a floating preview-frame fallback on WebAssembly and headless tests.
  - Added Design Lint rule `UnreachableSecondaryWindow` (with one-click **Enable Open on Launch** fix) and updated standalone Rust codegen to emit `ClosePolicy`, `.with_window(...)` for `open_on_launch` windows, `cx.open_window(...)` / `cx.focus_window(...)` / `cx.close_window(...)` with per-window `Signal<Option<WindowId>>` tracking on `UiState`, and zero multi-window boilerplate when unused.
- **Live Connect multi-window targeting (`live_connect`):**
  - Added `ListWindows` / `SelectWindow` protocol handling (`WindowList`, `WindowSelected`, `WindowSelectFailed`) and a toolbar **Window Switcher** (`Select` dropdown showing window title, `Main` tag, and logical dimensions) that appears automatically whenever the connected app has more than one open OS window and resets selection/wireframe state cleanly across window switches.
- **Pop-Out / Dock Back desktop windows for Live Preview and Live Connect (`workspace`, `preview`, `live_connect`, `icons`):**
  - Added Lucide-style `pop_out.svg`, `dock_back.svg`, and `overlay_window.svg` icons and one-click **Pop Out** / **Dock Back** desktop window controls on Live Preview and Live Connect so users can edit the Canvas side-by-side with a live detached Preview or Live Connect inspector window, with live toolbar status indicators and clean docking on OS window close.
- **Scoped `preserve-3d` & Perspective authoring (`description`, `inspector`, `canvas`, `preview`, `design_lint`, `export`, `validation`):**
  - Added serializable 3D style fields on `NodeStyle` (`perspective`, `perspective_origin`, `transform_style: TransformStyleKind`, `rotation_x_deg`, `rotation_y_deg`, `rotation_z_deg`, `translate_z`, `backface_visibility: BackfaceVisibilityKind`), omitted from `.lumina` JSON when unset.
  - Added a collapsed-by-default **3D & Perspective** section in the Style Inspector (`Perspective Depth` presets + custom distance, `Perspective Origin` X/Y, `Keep Children in 3D`, `Tilt X` / `Turn Y` / `Spin Z` / `Depth Offset`, `Hide Back Face`, and `Reset 3D`), live WYSIWYG 3D rendering across Canvas (propagating `preserve_3d` through editor selection wrappers) and Live Preview with a compact **`3D`** selection pill badge, signal-native codegen emitting `.perspective(...)`, `.perspective_origin(...)`, `.preserve_3d()`, `.rotation_3d(Rotation3D::euler(...))`, `.translate_z(...)`, and `.backface_hidden()`, and two Design Lint rules (`Transform3dWithoutPerspective`, `Nested3dFlattenedByParent`) with one-click quick-fixes.

### Changed
- Bumped dependency floors (and exported `Cargo.toml` template floors) to `lumina-engine 0.3.5`, `lumina-devtools 0.3.1`, and `lumina-ui 0.3.5` (including the macOS multi-window DevTools wake-hook deadlock fix).

## [0.3.3] - 2026-12-26

### Added
- **Third-party notices on export & Distribute (`export`, `export_dialog`, `ship`):** added `THIRD_PARTY_NOTICES.md` for bundled Google Material Icons and Feather/Lucide-derived SVGs, updated standalone Rust export (`GeneratedProject::third_party_notices` / `write_to_dir` / Export Dialog preview) to emit a root `THIRD_PARTY_NOTICES.md` on every export covering the embedded **Inter** font family (SIL Open Font License 1.1) plus Feather/Lucide and/or Google Material Icons notices whenever bundled `lucide:*` or `material:*` icons are exported, and wired `THIRD_PARTY_NOTICES.md` into `ShipConfig::assets` and Distribute Web / Windows portable outputs so packaged apps include the notice file automatically.

### Changed
- **Self-managed `scroll_view` export codegen (`export`):** simplified exported `Widget::ScrollView` nodes to emit self-managed `scroll_view(content)` without cluttering `UiState` with unused `Signal<ScrollState>` fields (emitting `.key_prefix(...)` only when conditional sibling scroll views share a scope).

### Fixed
- **Non-interactive canvas `ScrollView` previews (`canvas`):** switched artboard `Widget::ScrollView` rendering from `lumina_ui::widgets::scroll_view` to `scroll_view_static` so design-canvas previews preserve scrollbar gutter and content padding without registering live `ScrollController`s in `scroll_registry` or stealing pointer wheel and keyboard events (while Live Preview remains interactively scrollable).

## [0.3.2] - 2026-12-25

### Fixed
- **Design Lint shadow-clip gutter parity (`design_lint`):** aligned `ShadowClipped` scroll-viewport clearance with `lumina-ui`'s `ScrollbarGutter::Auto` default, subtracting the `inline-end` scrollbar lane only for persistent-scrollbar themes (`auto_hide: false`) instead of auto-hiding overlay themes.
- **UI polish, plain-language copy hygiene, SVG icon parity, modal/Escape safety, and destructive-action confirmation (`inspector`, `lint_panel`, `asset_sidebar`, `token_inspector`, `tree_panel`, `palette`, `materials_view`, `preview`, `live_connect`, `workspace`, `modals`, `theme_view`, `flow_view`, `ship`, `icon_browser`, `focus_overlay`, `canvas/overlays`, `canvas/actions`, `copy_hygiene`):**
  - Fixed Screen Inspector `"Flip to Portrait/Landscape"` clipping `"Fit Content"` off-screen (`inspector/screen.rs`) by removing `.fill_width()` from the tooltipped trigger and bounding both buttons inside the inspector width with `ROTATE_ORIENTATION_ICON`; added headless bounds tests at narrow and standard inspector widths.
  - Replaced remaining developer/code leaks (`AppBuilder::transparent`, `toggle_color_scheme()`, `nav.back()`, `slots::`, `LSUIElement`, `enum variant`, `tnum`, `Alpha`, `.lumina`, Markdown backticks, raw locale tags in Screen Inspector summary, snake_case field names) across Inspector, Design Lint, Palette, Token Inspector, Materials, Live Connect, Preferences, Export, Recovery, and Ship modals with plain-language copy.
  - Replaced raw Unicode and emoji fallback glyphs (`⇄`, `▶`, `✕`, `⚠`, `●`, `◇`, `🔗`, `↺`, `▸`, `×` close labels, and `"+ "` button prefixes) and hardcoded `"Shift+Tab"` strings across Inspector, Design Lint, Asset Sidebar, Token Inspector, Icon Browser, Materials, Canvas lint/focus overlays, Component Edit Banner, Ship, and Live Preview with `WidgetIcons` / `crate::icons` SVG icons and dynamic `Shortcut::display()`, standardized `"Dup"` → `"Duplicate"` and `"Px"` → `"Pixels"`, replaced hardcoded Screen Reader caption bar hex colors with Studio theme tokens, and added tooltips on compact badges, disabled controls, and icon-only actions.
  - Added two-step confirmation for deleting named materials (`materials_view`), custom design tokens (`token_inspector`), discarding crash-recovery drafts (`recovery_dialog`), and resetting all shortcuts (`keyboard_directory`), staged destructive maintenance actions in `preferences_dialog`, wired live `ActionRegistry` undo shortcut toast feedback for destructive deletes (`inspector`, `canvas/actions`, `materials_view`, `token_inspector`), tightened `AssetSidebar` long-filename truncation and Re-link modal focus/validation (`builder_modal` + disabled empty/unchanged confirm), made `materials_view` stage bar horizontally scrollable without layout-lint warnings at narrow 960 px windows, and expanded `tests/copy_hygiene.rs` (including brace-matched `#[cfg(test)]` stripping, expanded widget helpers, and `\u{...}` / `\x..` escape decoding) to mechanically enforce all banned jargon, fallback glyphs, and hardcoded shortcut strings.
  - Fixed Workspace Search 2-step Escape (`Escape` clears query before closing) and overlay stacking above the app-shell banner (`z_index(200.0)`), unified top-most modal Escape dismissal and shortcut gating while typing/recording across dialogs, fixed `a11y_audit` contrast AA pass/fail grading and `a11y_report_dialog` screen filter pill wrapping, wrapped `export_dialog` `"User-owned"` indicators, balanced `keyboard_directory` columns, widened `preferences_dialog` layout, and expanded `tests/copy_hygiene.rs` (including `\u{...}` / `\x..` escape decoding) to mechanically enforce all banned jargon, fallback glyphs, and hardcoded shortcut strings.

### Added
- **Internationalization authoring, live locale/pseudoloc simulation, and Fluent export (`description`, `inspector`, `workspace/chrome.rs`, `canvas`, `preview`, `export`, `export_dialog`):**
  - Added serializable `ProjectI18n` (`default_locale`, `fluent_enabled`, `locales: BTreeMap<String, String>`) on `Project` (omitted from `.lumina` JSON when unset), `BuilderCalendarSystem` (all 15 ICU4X calendar systems) on `Widget::DatePicker` and `Widget::Calendar`, and `"i18n:<key>"` message bindings resolved live against the project's Fluent catalog across Canvas and Live Preview.
  - Added **Default Locale**, **Localization & Translations**, **Edit Translations…**, and bulk **Extract Untranslated Strings** controls in the Screen Inspector (seeding a starter `en-US` `.ftl` bundle when enabled) plus a `File › Localization & Translations…` menu entry, a `code_editor`-backed **Localization & Translations** modal (`i18n_dialog`) with Fluent syntax highlighting, a toggleable side-by-side read-only **Source Reference** pane when translating non-primary locales, locale add/remove presets with undo feedback, CLDR LTR/RTL badges, live parse diagnostics, one-click `Copy Missing` syncing, and `.ftl` folder **Import / Export** for agent and translator workflows, a vector globe **Localize** button (`Localized` / `Edit` when bound) with clean key input, live preview, and a full project key selector in `bindable_prop`, a **Calendar System** selector on `DatePicker` and `Calendar` in the Widget Inspector, and **Preview Locale** (including dynamic project-defined locales and automatic CLDR RTL direction flipping for Arabic, Hebrew, and Persian) + **Pseudolocalize (+35%)** toggles in the Accessibility Simulation popover (expanding both `"i18n:<key>"` catalog strings and unbound static/component copy live on the Canvas and in Live Preview).
  - Added three Design Lint rules for localization (`InvalidFluentSyntax`, `MissingTranslation` powered by `lumina_ui::i18n::audit_catalog`, and `UnresolvedI18nKey`) with `LintTarget::Locale` `"Edit Translations"` jump-to-editor support and one-click `Copy Missing Keys` / `Add Translation Key` fixes.
  - Updated standalone Rust codegen (`export` and Export Dialog preview) to stay lean when i18n is unused, emit `"i18n"` or `"fluent"` in `Cargo.toml` only when needed, emit `.locale("...")` / `.system_locale()` and `build_catalog()` + `.catalog(build_catalog())` in `src/main.rs`, emit `.calendar_system(...)` and `&lumina_ui::i18n::t("...")` in `src/ui.rs`, and scaffold user-owned `locales/<tag>.ftl` files preserved across re-exports.

## [0.3.1] - 2026-12-23

### Added
- **Texture mask authoring & export (`NodeStyle::texture_mask`, `TextureMaskStyle`, Visual Inspector, Asset Sidebar, Canvas/Preview, and `export`):**
  - Added serializable `NodeStyle::texture_mask: Option<TextureMaskStyle>` (`source`, `fit`: `Fill`/`Cover`/`Contain`/`None`, `mode`: `Alpha`/`Luminance`, `offset: [f32; 2]`, `invert`, `blur_radius` in `0.0..=64.0`), omitted from `.lumina` JSON when unset and validated via `validation::MASK_BLUR_RADIUS`, so any widget or container subtree can carry a GPU raster texture mask.
  - Added **Texture Mask** controls in the Inspector **Visual** section (compact `Browse…` / `Set Path` when unset; centered thumbnail preview, raster-only file dialog filter, SVG inline warning, `Mask Source`, `Mask Fit`, `Mask Mode`, `Invert Mask`, `Mask Blur`, and `Offset X` / `Offset Y` when configured) and integrated mask references (including responsive overrides) into the Asset Sidebar scanner (`texture_mask` slot) and Re-link modal.
  - Wired live GPU masking on the Canvas and interactive Live Preview via `View::texture_mask_image_config`, and standalone Rust codegen emitting `.texture_mask_image(ASSET_IMG_...)` or `.texture_mask_image_config(ASSET_IMG_..., TextureMaskConfig::default()...)` with deduplicated `include_bytes!` assets, responsive `width_class()` support, and lean `"raster-images"` Cargo feature detection.
- **Animated image authoring & export (`Widget::Image::{playing, loop_mode}`, `ImageLoopMode`, `LoadedImage::is_animated`, Inspector, Asset Sidebar, Canvas/Preview, and `export`):**
  - Detects animated raster assets (GIF, APNG, animated WebP) via `lumina::is_animated_image`, surfacing `"Animated"` metadata in the Inspector thumbnail and Asset Sidebar while keeping sidebar thumbnails paused (`ImagePlayback::PAUSED`) and honoring live playback in the Canvas, Live Preview, and Inspector preview.
  - Added backwards-compatible `playing` (default `true`, omitted from JSON when true) and `loop_mode: Option<ImageLoopMode>` (`Loop`, `PingPong`, `Once`, `OnceAndHold`, `Repeat(u32)`) on `Widget::Image`, with conditional **Playing**, **Loop Mode**, and **Repeat Count** Inspector controls (shown automatically for animated or overridden images so static photos stay uncluttered), repeater/component `playing` prop binding, and standalone Rust codegen emitting `.playing(...)`, `.loop_mode(LoopMode::...)`, `lumina::LoopMode` imports, and lean `"raster-images"` (no longer pulling `"raster-images-extra"` for `.gif` files).
- **Granular `component()` codegen for Repeaters and App Shell chrome (`export`):** repeater items exported from screens and overlays are now automatically wrapped in `lumina_ui::component(...)` with deterministic, globally unique keys (`<screen>.<item>.<key>` when `RepeaterBinding::key` is set, `<screen>.<item>.{idx}` when unkeyed, `<screen>.<item>.<key>-<child>` for multi-child templates, and composed outer+inner keys for nested repeaters), using `.get().into_iter()` for single-child `Signal<Vec<Item>>` repeaters, minimal per-closure captures, inner `ThemeContext::current_theme()` lookups, and responsive repeater container support. Reactive non-outlet App Shell chrome subtrees (such as sidebars, nav bars, and status bars reading `state`) are wrapped in `component("shell.<name>", ...)` alongside `NavigationStack`'s per-entry screen `component(...)` and `StandardResolver`'s per-overlay `Effect` isolation, so per-row or shell-chrome signal updates patch only the affected subtree via `ViewTree::patch_subtree` without rebuilding sibling rows, the active screen, or `view()`.
- **Native macOS menu bar & responder-chain Edit commands (`AppBuilder::menu_bar`, `AppBuilder::on_command`, `workspace/chrome.rs`):** migrated Builder's `File`, `Edit`, `View`, and `Help` menus onto `lumina_ui::AppBuilder::menu_bar` so macOS shows a native screen-top menu bar (merged with the standard App and Window menus, keyed Open Recent diffing, native `.checked(...)` toggles, and live accelerator suppression while recording shortcuts in Keyboard Directory or Inspector) while Windows, Linux, and web keep the pinned drawn menu bar. Standard Edit commands (`Undo`, `Redo`, `Cut`, `Copy`, `Paste`, `Select All`) now route through `dispatch_command` so focused text fields in the Inspector, Search, and modals handle editing first before falling back to canvas actions via `AppBuilder::on_command`, eliminating ~390 lines of duplicate shortcut registrations.
- **Exported `app::on_setup` hook (`export`, `ship`):** generated `src/main.rs` now wires `.on_setup({ let state = state.clone(); move |ctx| crate::app::on_setup(&state, ctx) })` before `.build(...)`, newly exported `src/app.rs` scaffolds `pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}` (importing `lumina_ui::SetupContext`) for registering foreign textures, `on_pre_render` callbacks, custom fonts, or GPU resources without touching regenerated `main.rs`, `idents` reserves `on_setup` against user event-name collisions, `ExportManifest` / `ExportChange::SetupHookIntroduced` flags legacy re-exports whose `app.rs` predates the hook, and `sync_app_rs_scaffolding` backfills it automatically before Distribute builds.
- **Theme Studio typography & OpenType controls (`theme_editor`, `theme_view`):** added `ThemeDocument::monospace_font_family` and `ThemeDocument::font_features` (round-tripping to `.theme.toml` / `.theme.json`, preserved across companion dark/light synthesis, and counted in overrides/reset), **Monospace Family**, **Slashed Zero (`zero`)**, **Standard Ligatures (`liga`)**, and **Extra OpenType Tags** controls under **DNA → Rhythm & Typography**, and a live **Numerals (`tnum`)** + **Mono** specimen strip alongside per-tier tracking labels in Zone D.
- **Token Inspector Typography inline editing (`tokens`, `token_inspector`):** added **Line Height** (`0.8–2.5`) and **Letter Spacing** (`-4.0–16.0 px`) inline editors alongside **Size (px)** for all 10 `TextTier` tokens, with non-zero tracking surfaced in the Typography tree rows.
- **Per-widget tracking, monospace, and tabular numerals (`description`, `inspector`, `widget_render`, `export`):** added `NodeStyle::{letter_spacing, monospace, tabular_nums}` (omitted from `.lumina` JSON when unset), wired controls in the Inspector **Text** section (**Letter Spacing (px)**, **Monospace**, **Tabular Nums (`tnum`)**), live Canvas & Preview rendering on `Label`, `RichLabel`, `TextInput`, and `TextArea`, and standalone Rust codegen emitting `.letter_spacing(...)`, `.monospace()`, and `.tabular_nums()`.

### Changed
- **Studio theme 1 px panel dividers (`StudioTheme::split_view`):** updated Studio Light and Studio Dark `SplitViewTheme` to `1.0` px hairlines (`show_handle: false`, translucent amber hover bloom, solid amber drag highlight) matching `DESIGN_SYSTEM.md`, backed by `lumina-ui`'s decoupled `8.0` px pointer reaction zone so panes sit flush while remaining easy to grab.
- **Export modal code preview migrated to `lumina_ui::widgets::code_editor` (`export_dialog`):** replaced the hand-rolled `Rc<[ListItem<String>]>` + `virtual_list` code preview with read-only virtualized `CodeEditor` instances carrying Rust/TOML syntax highlighting, line numbers, cross-line text selection & copy, and per-file scroll state.

## [0.3.0] - 2026-12-22

### Added
- **Live Connect Trace Scope tab (`live_connect`):** embedded `lumina_ui::tools::TraceScopePanel` alongside the 3-pane `Inspect` tab, supporting remote flight-recorder capture (`Record Trace` / `Stop & Pull Trace` / `Dump Ring`), offline **Open `.lumina-trace`…** + window drag-and-drop `.lumina-trace` loading, **Compare Baseline…** A/B regression diffing, redacted save/Perfetto JSON export dialogs, and click-through from Spatial Heatmap boxes to Live Inspector.
- **Exported crate tracing features (`Cargo.toml` codegen):** generated `Cargo.toml` manifests now declare `devtools = ["lumina-ui/devtools", "lumina-ui/trace-capture"]`, `trace-capture = ["lumina-ui/trace-capture"]`, and `trace-viewer = ["lumina-ui/trace-viewer"]`, so exported apps work out of the box with Live Connect **Trace Scope**, `lumina-mcp` `capture_trace`, and the in-app `F10` Trace Scope overlay with zero impact on default or release builds.
- **Transparent window authoring & export (`Project::transparent_window`):** added a **Transparent window** toggle in the Screen Inspector, subtle transparency checkerboard artboards in Canvas and Live Preview when enabled, `.transparent(true)` emission on `lumina_ui::app(...)` in generated `main.rs`, and `background: transparent;` in generated `index.html`.
- **`SegmentedControl` widget:** added `Widget::SegmentedControl` (`options`, `selected`, `full_width`, `label`, `on_change`) across the Palette (`Input` category), Canvas rendering (`segmented_control_static`), Inspector property/event editors, interactive Live Preview, Accessibility Audit, Design Lint, Focus Map (`CompositeHorizontal`), and standalone Rust codegen (`segmented_control(...)` + `Signal<usize>` on `UiState`, zero extra `lumina-ui` features).
- **macOS Distribute UI parity for `cargo-ship 0.2`:** added non-secret **API Key ID** and **API Issuer UUID** fields (with Preferences → Developer defaults and an inline warning when `SHIP_APPLE_API_KEY_PATH` is unset) for App Store Connect API Key notarization and a **Background app (`LSUIElement`)** toggle in **Distribute → macOS**, wired directly into `cargo_ship::config::MacosConfig`, and fixed Preferences → Developer signing/author defaults so both Dry Run and Ship actually merge them when project fields are blank.

### Changed
- Adapted `lumina-builder` to `lumina-engine` `0.3` core API hygiene (`Color` linear field accessors `alpha()` / `linear_{r,g,b}()` / `to_linear_rgba()` and CSS-inherited `View::text_color`).

## [0.2.3] - 2026-12-21

### Changed
- Updated `lumina-engine` and `lumina-ui` dependency floors to `0.2.2`, picking up the `PublishedNodeId` AccessKit collision fix, `SceneCache` `parent_z` and `ContentCacheQuiescence` fixes, scroll container eviction and overscroll glow key fixes, and GPU staging/VRAM reductions.
- Updated `cargo-ship-cli` dependency from `0.1` to `0.2`, bringing App Store Connect API Key notarization (`SHIP_APPLE_API_KEY_PATH`, `SHIP_APPLE_API_KEY_ID`, `SHIP_APPLE_API_ISSUER`), automatic default macOS hardened-runtime entitlements, `.cargo/config.toml` `build.target-dir` resolution via `cargo metadata`, Windows ARM64 host-architecture detection, and macOS env-var resolution even when `[macos]` is omitted.

## [0.2.2] - 2026-12-21

### Added
- **End-to-end CPU `TestHarness` suites (`src/test_harness_e2e.rs`):** drives real Builder Inspector, Preferences, and shortcut flows through `lumina_ui::testing::TestHarness` pointer and keyboard input on CPU.
- **Project-file fuzz target & stable corpus replay (`fuzz/fuzz_targets/fuzz_project_file.rs`, `tests/fuzz_corpus_replay.rs`, `.github/workflows/fuzz.yml`):** isolated `cargo-fuzz` target (excluded from crates.io tarballs) exercising `.lumina` JSON deserialization and `validation::validate`, checked-in seed corpus replayed on stable CI, and nightly ASan fuzz workflow.
- **Stateful `Project` & codegen `proptest` suite (`proptest_project`):** drives randomized widget-tree mutations, screen additions, renames, and `UndoStack` undo/redo sequences through `validation::validate`, `.lumina` JSON round-tripping, and deterministic `export::generate`, plus structured rejection of invalid dimensions and schema versions (configurable via `PROPTEST_CASES`).

### Fixed
- Made Design Lint, Accessibility Audit reports, Focus Order overlay, and headless CLI audit measurement respect RTL layout direction (`Project::direction`, per-node `NodeStyle::direction`, and live `RTL Layout` preview): `FocusOrderBacktrack` now checks horizontal reading order along each transition's lowest common ancestor direction (avoiding false positives on RTL rows and leaf LTR overrides while catching true left-to-right jumps in RTL), and `ScrollView` `ShadowClipped` now accounts for `ScrollbarGutter::Stable` shifting to the physical left edge in RTL.

## [0.2.1] - 2026-12-19

### Added
- Exposed a minimal library entry point (`lumina_builder::run()`) while keeping internal editor modules private, allowing WebAssembly hosts such as `lumina-website/builder-app` to depend on `lumina-builder` directly from crates.io without a sibling git checkout.

## [0.2.0] - 2026-12-19

### Changed
- Updated `lumina-engine`, `lumina-ui`, and `lumina-devtools` dependencies (and exported project `Cargo.toml` dependency requirements) to `0.2` (lockstep core stack `0.2` release).

### Added
- **`Combobox` widget (single- and multi-select):** Added `Widget::Combobox` (searchable dropdown with live fuzzy filtering, optional multi-select token/chip mode with `+N` overflow collapse or wrapping, optional custom value entry, inline clear button, form validation rules, `on_change`, and `on_query_change`) across the Palette (`Input` category), Canvas rendering (`combobox_static` / `multi_combobox_static`), live Inspector, artboard Live Preview, Accessibility Audit, Design Lint, Focus Map, and standalone Rust codegen (automatically enabling `lumina-ui/overlays` and emitting `ComboboxState` / `MultiComboboxState` on `UiState`).
- **`DatePicker` and `Calendar` widgets:** Added `Widget::DatePicker` (direct-entry or read-only button trigger with anchored calendar popover, form validation rules, `clearable`, `show_today`, `monday_first`, `min_date`/`max_date`, and `on_change`) and `Widget::Calendar` (inline single-date and start–end date-range grid with `show_today`, `show_clear`, `monday_first`, `min_date`/`max_date`, `on_change`, and `on_range_change`) across the Palette (`Input` category), Canvas rendering, live Inspector (with interactive `date_picker` property editors), artboard Live Preview, Accessibility Audit, project validation, and standalone Rust codegen (automatically enabling `lumina-ui/overlays` for `DatePicker` while keeping standalone `Calendar` overlay-free).
- **Live Connect Browser Listener (WASM reverse-connect):** Added a `Connect to App | Listen for Browser` mode switcher to the Live Connect modal, toolbar/status-bar `Listening` indicators, and a persistent local WebSocket listener (`127.0.0.1:9229` by default) that accepts incoming browser (WASM) Lumina apps built with `--features devtools` and seamlessly re-attaches across page reloads.
- **Reusable Components (`ComponentDef` / `ComponentInstance`):** Define reusable, parameterized UI components with typed exposed props (`String`, `Bool`, `F32`, `Color`, `Icon`, `Image`, `Enum`), exposed events (`EventAction::ComponentEvent`), and a single `ComponentSlot` for caller-supplied children.
  - Authoring UX: `Screens | Components` switcher in the top-left sidebar, violet-framed Edit-in-Canvas master editing (with floating back banner and double-click instance to open master), one-click `Create Component` (`Cmd+Alt+K`) / `Detach Instance` (`Cmd+Alt+B`) / `Reset Overrides` across Canvas, Layers, and Edit menus, dynamic `Components` category in the Widget Palette, and one-click `◇ Expose as Prop` bindings in the Inspector.
  - Live Preview: Deterministic instance-scoped expansion isolates `StateStore` state across multiple instances and repeater rows, fires instance-wired exposed events, splices `ComponentSlot` children interactively, and integrates with form validation, visual states, and Screen Reader focus simulation.
  - Standalone Rust Export: Emits idiomatic, `rustfmt`-clean reusable `fn <component>(...) -> View` functions in `src/ui.rs` (omitting `state: &AppState` when unused, emitting companion `pub struct <Name>State` structs only for stateful components, hoisting `Rc::new` only for multi-use/repeater callbacks, and splicing `children: Vec<View>` for slots) with topological ordering and full repeater/nested-component support.
  - Validation & Project Integration: Acyclic DAG cycle detection, single-slot and identifier validation, expanded preview widget budgets, plus component-aware Design Lint, Accessibility Audit, Focus Map, Flow edges, overlay dismiss checks, and project-wide material/asset/token edits.
  - TaskFlow Sample Project: Converted Dashboard's three KPI metric tiles into instances of a reusable `KPI Card` component (`caption`, `metric`, `progress`, and conditional `show_progress` props).
- **Right-to-Left (RTL) design, preview, and export support:**
  - Added optional `LayoutDirection` (`ltr` / `rtl` / `auto`) to `NodeStyle::direction` and `Project::direction` plus `ExportSettings::logical_edges` (all `serde(default)` and omitted when unset for full backward compatibility with existing `.lumina` files).
  - Added a live **RTL Layout** toggle to the Accessibility Simulation toolbar popover and View menu, flipping canvas artboards and Live Preview without mutating the project.
  - Added node-level **Direction** selector in the Style Inspector (`Interaction` section) and project-level **Layout Direction** + **Export logical inline edges (RTL-ready)** controls in the Screen Inspector.
  - Updated Rust codegen to emit `AppBuilder::direction(...)` in `main.rs`, `Style::direction(...)` and `with_direction(...)` in `ui.rs`, and logical inline/block edge setters (`padding_inline_start`/`end`, `margin_inline_start`/`end`, `border_inline_start`/`end`) when `logical_edges` is enabled.

## [0.1.3] - 2026-12-18

### Added
- Exported `Cargo.toml` manifests now include an opt-in `[features] devtools = ["lumina-ui/devtools"]` stanza so exported apps work out of the box with `lumina-mcp` and Builder Live Connect (`cargo run --features devtools`) with zero overhead in default and release builds.

### Changed
- Updated dependency floors to `lumina-engine 0.1.3` and `lumina-ui 0.1.2` (picking up `virtual_list`-backed `table` and `tree_view` with `RowExtent::Estimated`, `FocusRingTheme::keyboard_only`, `FocusIndicatorStyle::Underline` fixes, WCAG 3:1 High Contrast track contrast, and compositor overlay/cache fixes) and updated canvas and Live Connect `table`/`tree_view` closures to capture owned `Color` values.

## [0.1.2] - 2026-12-18

### Fixed
- Fixed typing into the Widgets palette search bar, Icons browser search bar, and Materials inline rename field (Escape handlers moved to non-focusable wrapper views and blur callback moved onto `TextInput::on_blur` so `text_input`'s built-in handlers are no longer overwritten).
- Updated dependency floors to `lumina-engine 0.1.2` and `lumina-ui 0.1.1` (picking up double/triple-click text selection, auto-measured variable-height virtualized lists, and chained key/focus handlers).

## [0.1.1] - 2026-12-18

### Fixed
- Generated `Cargo.toml` files in exported projects now declare crates.io version requirements (`lumina-engine = "0.1"` and `lumina-ui = "0.1"`) instead of pre-publish relative `../lumina` / `../lumina-ui` paths, so exported crates build standalone out of the box.
- Legacy pre-`0.1.1` exports with broken relative `../lumina` / `../lumina-ui` paths now auto-upgrade to crates.io version requirements during Build & Distribute when no local sibling workspace is present.
- Standalone source builds and tests no longer require sibling `lumina` / `lumina-ui` checkouts beside `lumina-builder`.

## [0.1.0] - 2026-12-17

### Added
- Visual application builder for `lumina-ui` and `lumina-engine`, running natively on desktop and in the browser via WebGPU/WASM.
- Multi-screen canvas editor with interactive layout, resizing, alignment guides, repeaters/states, screen transitions, `Flow` graph view, and artboard-framed Live Preview.
- Theme Studio with live editing across built-in themes (including Glass, Frosted, Obsidian, Solstice, Ember, Aqua, Vista, Win11, Breeze, Adwaita, and High Contrast) and Materials Studio with canonical `serde` `MaterialConfig` editing and Rust code export.
- Design Linting panel with inline Inspector contrast checks, clickable canvas lint badges, and Export Gate summaries.
- Live Connect inspector over `lumina-devtools` WebSocket for inspecting and live-editing running Lumina apps.
- Standalone Rust project export with lean release profiles, project-scoped `lumina-ui` feature selection, and integrated desktop/web packaging via `cargo-ship`.
- Autosave and crash recovery (OS file locking on desktop; `localStorage`/`sessionStorage` on web) and macOS app menu quit/unsaved-changes guards.
