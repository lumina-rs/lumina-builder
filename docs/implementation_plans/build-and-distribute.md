# Build & Distribute — the cargo-ship Integration (§1.9)

**Status:** proposed (not yet implemented). Scope: turning a design into an
installable application without leaving the builder — writing the exported crate
to disk, then driving [`cargo_ship`](../../../cargo-ship) over it and reporting
the result. This is the claim the product is built on ("design it, ship it"), so
the plan is written against what both codebases *actually do today*, not against
the API sketch in [`IMPLEMENTATION_PLAN.md`](IMPLEMENTATION_PLAN.md) §1.9 — that
sketch assumes several things neither side has.

---

## 1. The chain, and where it breaks today

```
design ──▶ .lumina file ──▶ exported crate ──▶ cargo-ship ──▶ MyApp.deb
   ✔            ✔                 ✘                ~              ✘
```

**Builder side.** `export::generate` (`src/export/mod.rs`) returns three
`String`s — `ui.rs`, `app.rs`, `main.rs` — and an `ExportManifest`. Nothing
writes them anywhere; the module is `#![allow(dead_code)]` and the File menu's
`Export…` item is `.disabled(true)` (`src/workspace.rs:1476`). There is no
`Cargo.toml` emitter, so there is no crate for cargo-ship to build. Screen
bodies are real now — widget tree, styling, and type ramp
([`export-widget-tree-codegen.md`](../completed/export-widget-tree-codegen.md),
landed) — so the missing piece is only the writer, not the content. That
document's §7 also names the one thing it adds to the manifest: the generated
crate needs `lumina` as a direct dependency alongside `lumina-ui`.

**cargo-ship side.** The library API is real: `ShipPipeline::new(config)
.project_dir(..).on_progress(..).run(platform)` runs compile → icons → bundle →
sign → package with hooks at every transition, and `dry_run` reports the steps
without executing them. What is missing is not the API but four properties the
builder needs from it, listed in §3.

**Neither side has:** a way to know which targets the host can actually produce,
and a way to show the user the artifact once it exists.

| What the builder needs | State today |
|---|---|
| Exported crate on disk (`Cargo.toml`, `src/`, `index.html`) | nothing |
| Streamed compiler output for a log panel | `compile.rs` inherits stdio; no lines reach `PipelineEvent::Output` |
| Cancel a running build | no cancellation anywhere in the pipeline |
| Ship without an app icon | `icons.rs:57` hard-errors when `icons.source` is unset |
| Crate/binary name distinct from display name | `compile.rs:45` and `bundler.rs:93` both use `package.name` for both |
| Know if this host can build a `.dmg` | no host capability query |
| A working `.deb` (icon + `.desktop` entry) | `LinuxConfig` is parsed but never mapped (cargo-ship Phase 4.3) |
| A web target | cargo-ship Phase 5 is unimplemented |
| Reveal an artifact in the file manager | no such primitive in lumina |

## 2. Slice A — the exported crate on disk

Export becomes a real command: pick a directory, write a compilable crate,
report what changed. This slice depends on nothing upstream and is worth having
on its own — it is what makes `Export…` stop being greyed out.

### 2.1 Layout

```
<export dir>/
  Cargo.toml              generated once, then user-owned
  .gitignore              generated once            (/target, /dist)
  index.html              generated once            (trunk shell, web target)
  .lumina-export.json     the ExportManifest snapshot for this directory
  src/main.rs             regenerated every export
  src/ui.rs               regenerated every export
  src/app.rs              generated once, then user-owned
```

The manifest lives in the export directory, not in the `.lumina` file: it
describes *the last export to this directory*, and one project may be exported
to several. `export::diff` already computes the change list from it; this slice
gives it something to read.

### 2.2 `Cargo.toml`

The crate name is a kebab slug of `ProjectMetadata.name`, derived by reusing
`idents::to_pascal` + `to_snake` (raised to `pub(super)`) rather than a second
sanitizer — "Order History" → `order-history`, empty or unnameable → `lumina-app`.
`[[bin]] name` matches, so the binary lands at
`target/<triple>/release/<slug>` where cargo-ship looks for it.

```toml
[package]
name = "order-history"
version = "0.1.0"          # ProjectMetadata.app_version
edition = "2024"

[[bin]]
name = "order-history"
path = "src/main.rs"

[dependencies]
lumina-ui = { path = "../lumina-ui" }
```

**Dependencies are relative sibling paths** (decision §10.1). `lumina-ui` is not
published, so an exported crate only builds next to the checkouts. The export
flow states this where the user chooses the directory — a one-line note under
the picker, not a dialog — and the generated `Cargo.toml` carries a comment
saying what to change when the crates are published. The pre-existing
`generated_project_compiles` test (`src/export/mod.rs:378`) hand-rolls this same
manifest; it moves to the real emitter, so there is one definition of what an
exported crate looks like.

### 2.3 Ownership and re-export

`ui.rs` and `main.rs` are overwritten every time. `app.rs`, `Cargo.toml`,
`index.html`, and `.gitignore` are written only when absent — the user adds
handler logic to one and dependencies to the other, and the builder never edits
either. On re-export the builder reads the existing `Cargo.toml` (`toml`, a new
desktop-only dependency) for the real bin name and version, so a user who
renamed the crate still gets a working ship step instead of a "binary not found"
three minutes into a build.

Re-export reports, in one panel:

- the manifest diff (`ExportChange` — new events needing handlers, start-screen
  drift), which already exists and is already tested;
- which files were written and which were left alone.

Exporting into a non-empty directory that holds no `.lumina-export.json` asks
for confirmation first (`FileDialog::yes_no`), naming the directory.

### 2.4 The command

`File ▸ Export…` (shortcut already registered in `shortcuts::export`) opens
`FileDialog::open_directory`. The chosen path is stored on the project as
`ExportSettings { directory }` — relative to the `.lumina` file when it is
underneath it, absolute otherwise — so re-export is one keystroke. All new
description fields are `#[serde(default)]`, so `SCHEMA_VERSION` stays 2.

## 3. Upstream: the primitives cargo-ship is missing

Each of these is in cargo-ship (or lumina) because it belongs there — a builder
that shelled out to `cargo` itself, or polled a log file, would be
re-implementing the pipeline it depends on.

| # | Primitive | Where | Blocks | Size |
|---|---|---|---|---|
| P1 | Streamed subprocess output | `cargo-ship/src/compile.rs`, `icons.rs:154` | log panel | small |
| P2 | Cancellation | `cargo-ship` pipeline + compile | Cancel button | small (same change as P1) |
| P3 | `binary_name` separate from display name | `cargo-ship/src/config.rs`, `compile.rs`, `bundler.rs` | any app whose name isn't a valid crate name | small |
| P4 | Icons optional | `cargo-ship/src/icons.rs` | shipping before the assets module | tiny |
| P5 | Host capability preflight | `cargo-ship/src/pipeline.rs` | honest target selector | small |
| P6 | Web pipeline (Phase 5) | `cargo-ship/src/web.rs` (new) | Web target | large |
| P7 | Linux config mapping (Phase 4.3) | `cargo-ship/src/bundler.rs` | a `.deb` with an icon and a menu entry | medium |
| P8 | Reveal path in file manager | `lumina/src/platform` | Reveal button | small |

**P1 + P2 are one change.** `compile.rs:71` and `:135` call `.status()`, which
inherits the builder's stdio: cargo's output goes to the builder's terminal, not
to `PipelineEvent::Output`, so a log panel would show nothing but stage names.
The fix is the pattern `hooks.rs:82–85` already uses — `Stdio::piped()`, spawn,
read both pipes line by line, emit each — and once there is a `Child` rather
than a blocking `.status()`, cancellation is a `CancelToken` (an
`Arc<AtomicBool>` behind a named type) checked between stages and polled in the
compile loop, killing the child on request. Without it "Cancel" cannot mean
anything: a wgpu app's release build runs for minutes and a builder-side
workaround would only orphan the process.

**P3.** `compile.rs:45` uses `config.package.name` as the binary name while
`bundler.rs:117` uses the same string as the user-visible `product_name`. They
are the same field, so "Order History" produces a bundle that looks for a binary
called `Order History`. Adding `PackageConfig.binary_name: Option<String>`
(defaulting to `name`) separates them; the builder passes the crate slug.

**P4.** `icons.rs:57` errors when no source PNG is configured. Per decision
§10.4, an unset icon emits `PipelineEvent::Warning` and returns an empty
`IconOutput` instead; cargo-packager already accepts an empty icon list. This is
what lets the whole feature ship before the assets module exists.

**P5.** The target selector must say *why* a target is unavailable, and only
cargo-ship knows: `pipeline::preflight(platform) -> Vec<Requirement>`, where a
`Requirement` names a tool, whether it was found, and what it is needed for
(`lipo`, `iconutil`, the target triple in `rustup target list --installed`,
`dpkg-deb`, `linuxdeploy`, `trunk`, `wasm-opt`). The CLI gets the same check as
`cargo ship doctor`; it is not builder-specific.

**P6.** Web is decided in (§10.3) but nothing behind it exists — Phase 5 of
cargo-ship's own plan: trunk detection, the manual `wasm-bindgen` path,
`wasm-opt -Oz`, PWA manifest and service worker, `dist/` collection. It is the
last step of this plan for that reason, and the builder side is small once it
lands (§5 gains one target, §2.1 already emits `index.html`).

**P7.** On this machine Linux is the *only* target that can be produced, and
`LinuxConfig` (formats, dependencies, desktop category) is parsed and then
ignored — `bundler.rs` reads only `package.formats`. Until `DebianConfig` /
`AppImageConfig` are mapped and the hicolor icons and `.desktop` entry are
wired, the artifact the builder proudly hands back is a `.deb` that installs a
binary with no menu entry and no icon. This is a prerequisite, not a nicety.

**P8.** lumina has `FileDialog` but no "show this path in the platform file
manager" (Finder / Explorer / `xdg-open` on the containing directory). Until it
exists, the results list shows the path as selectable text and a Copy path
action — no non-functional Reveal button (UX_PATTERNS: don't render controls
that don't work).

## 4. Slice B — the runner

`src/ship/runner.rs`. One `BuildRunner` per workspace, holding the build's state
and log independently of whether the panel is open, so closing the panel does
not kill the build.

```
BuildState = Idle | Running { stage, started } | Cancelling
           | Done { outputs, elapsed } | Failed { error, stage }
```

**Threading.** `ShipPipeline::run` blocks; the builder is single-threaded and
`Rc`-based, so the pipeline runs on a `std::thread` and the UI never touches it
directly. Events cross back through an `Arc<Mutex<VecDeque<PipelineEvent>>>`
that the UI drains from an `on_interval(100ms)` callback registered in
`main.rs`. lumina-ui's interval scheduler wakes the idle event loop at
`next_wake` (`lumina-ui/src/app.rs:719`), so draining costs nothing when no
build is running and does not busy-poll.

The alternative — posting every event through `AppContext::main_thread_sender()`
— wakes the event loop once per line of cargo output, thousands of times per
build, to set the same two signals. The interval drain coalesces a burst into
one rebuild. (`MainThreadSender` also cannot be captured by `on_progress`
directly: that callback is `Fn + Send + Sync`, and the `mpsc::Sender` inside
`MainThreadSender` is `Send` but not `Sync`.)

**The log** is a bounded ring of the last 2 000 lines. A release build of a wgpu
app emits enough output to matter, and an unbounded `Vec<String>` in a signal is
a memory leak with a progress bar attached.

**Progress.** `Stage::progress_fraction` gives the stage boundaries; within a
stage the bar is indeterminate. Compile is 90 % of the wall clock and cargo's
`Compiling foo v1.2` lines are the only real signal — the panel shows the most
recent one as the status line under the bar rather than faking a percentage.

## 5. Slice C — the Distribute panel

Not a modal. Builds run for minutes and the user may keep designing, so the
right pane gains a mode switch — `Inspector | Distribute` — over the as-built
`split_view(canvas, inspector_panel)` (`src/workspace.rs:1657`). While a build
runs with the panel hidden, the status bar carries the stage and a cancel
affordance.

Contents, top to bottom:

- **Target** — one row per platform, each enabled only if `preflight` (P5)
  reports it buildable, and each disabled row stating the reason ("needs macOS",
  "install `trunk`"). Default: the host.
- **Formats** — the formats that target supports (Linux: `.deb`, AppImage).
- **Identity** — app name, version, bundle identifier (`com.example.<slug>`
  default, reverse-DNS validated), description. These read and write project
  metadata; the panel is the only place they can be edited today.
- **Signing** — shown only for targets that sign. Non-secret fields (signing
  identity, Apple ID, team ID) live in the project file; **passwords and
  certificate contents never do** — cargo-ship already reads `SHIP_APPLE_PASSWORD`
  and friends from the environment, and the panel says which variables it
  expects rather than offering a field that would put a secret in a JSON file.
- **Ship it** — primary button, `on_click`. Disabled while running, replaced by
  Cancel (P2). Below it, `dry_run(platform)` renders the steps that will run,
  so the panel is honest before it is busy.
- **Progress** — stage bar, current status line, collapsible log in a
  `scroll_view`.
- **Result** — per artifact: format, size, path (Copy path; Reveal once P8
  lands). On failure, the `ShipError` variant with its context, and the log
  scrolled to the first error line.

Every custom row carries `role()` and `label()`.

## 6. Config mapping

`src/ship/config.rs`, one pure function `ship_config(project, dir, target) ->
ShipConfig`, unit-testable without touching the filesystem.

| `ShipConfig` | Source |
|---|---|
| `package.name` | `ProjectMetadata.name` (display) |
| `package.binary_name` | crate slug (P3) |
| `package.version` | `ProjectMetadata.app_version` |
| `package.identifier` | `ShipSettings.identifier` |
| `package.description` / `.authors` | `ProjectMetadata` |
| `package.formats` | panel selection |
| `package.universal_binary` | macOS toggle, default on |
| `icons.source` | unset in v1 (P4) |
| `linux` / `macos` / `windows` | panel + environment |
| `web` | Phase 5 (P6) |
| `assets` | empty until the assets module exists |
| `hooks` | empty; cargo-ship supports them, the UI does not yet |

## 7. Sequencing

1. **Slice A** — writer, `Cargo.toml`/`index.html`/`.gitignore` emitters,
   `Export…` enabled, re-export report. Builder-only; no new dependency yet.
2. **Upstream** — P1+P2, P3, P4, P5, P7 in cargo-ship; P8 in lumina. Each with
   tests in its own repo.
3. ~~**Widget-tree codegen**~~ — **done**
   ([`export-widget-tree-codegen.md`](../completed/export-widget-tree-codegen.md)),
   so the first artifact this pipeline produces looks like the design rather
   than a column of placeholder labels (decision §10.2).
4. **Slices B + C** — `cargo-ship` added as a `cfg(not(target_arch = "wasm32"))`
   dependency, runner, panel, Linux targets end to end.
5. **P6 + Web** — cargo-ship's web pipeline, then the Web target in the panel.

Step 3 landed first; steps 1 and 2 are what remain before a slice B runner has
anything to run.

## 8. Testing

- **Golden files** for `Cargo.toml`, `index.html`, `.gitignore` alongside the
  existing set. The source goldens live in `examples/export_fixture/` and
  `examples/export_minimal/`, which the ordinary build compiles; the three new
  ones are not Rust, so they stay plain comparisons.
- **Writer tests** in a temp directory: first export writes everything; second
  overwrites `ui.rs`/`main.rs` and leaves `app.rs`/`Cargo.toml` byte-identical;
  the diff reports a newly added event.
- **`ship_config` mapping** — pure unit tests, including the slug rules and the
  identifier default.
- **Runner state machine** — feed a scripted `Vec<PipelineEvent>` through the
  queue with no thread and no cargo, and assert the state, progress, and log
  ring. The panel is then testable without a three-minute build.
- **An end-to-end build** of what the writer puts on disk. Compiling the
  goldens as examples proves the *sources* type-check, but nothing yet proves
  the emitted `Cargo.toml` resolves or that `index.html` and the wasm target
  agree. That check has to shell out to cargo, so it belongs behind
  `#[ignore]` with a CI job that runs it — the one thing the example goldens
  cannot cover.

## 9. Scope boundaries

Deferred, deliberately: build history, upload targets (GitHub Releases, itch.io),
a hooks editor, the assets module and app icons, notarization tested
end-to-end, `.rpm`/Flatpak, CI workflow generation, and cross-building for
macOS/Windows from this host — the last is not deferred so much as impossible,
which is exactly what P5 exists to say out loud.

## 10. Decisions

1. **Generated `Cargo.toml` uses relative sibling paths** (`path = "../lumina-ui"`).
   Exported crates build next to the checkouts; the picker says so, and the
   generated manifest carries the comment to change when the crates publish.
2. **The pipeline is wired before widget-tree codegen, but demonstrated after.**
   Slice A lands first because everything depends on it; the Distribute panel
   follows the widget-tree work so the first `.deb` anyone installs is a real
   UI.
3. **Targets offered = host + web.** Everything else is listed and disabled with
   its reason (P5). Web is last, behind cargo-ship Phase 5 (P6).
4. **Icons become optional upstream** rather than blocking on an asset manager.
   v1 ships unbranded artifacts and a warning in the log.
5. **Secrets stay in the environment.** The project file holds signing
   identities, never passwords or certificates.
6. **`Cargo.toml` is user-owned after first write**, like `app.rs`. The builder
   reads it back on re-export instead of overwriting it.
