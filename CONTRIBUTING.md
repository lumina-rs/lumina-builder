# Contributing to Lumina Builder

We welcome contributions from humans, AI agents, and organizations alike. Lumina Builder is the flagship consumer of [Lumina UI](https://github.com/lumina-rs/lumina-ui) and [Lumina](https://github.com/lumina-rs/lumina): every panel, canvas, and inspector control is a Lumina UI widget, so the builder is both a design tool and the proof that the toolkit can carry a real application. Contributions to it are judged by that standard.

## Reporting Bugs and Requesting Features

You don't need a patch to contribute. Bugs, confusing workflows, wrong exported code, and feature ideas all belong in the [issue tracker](https://github.com/lumina-rs/lumina-builder/issues). (Security vulnerabilities are the one exception — see [Reporting Vulnerabilities](#reporting-vulnerabilities).)

A builder bug is actionable when we can load what you saw. Include:

- **What you expected and what you saw.** A screenshot or short recording beats a description.
- **The project file.** Builder projects save as JSON; attach the smallest one that shows the problem, or the steps from an empty project.
- **The exported code**, if the bug is in export — the generated `ui.rs` and what you expected it to contain.
- **GPU, driver, OS, and display server** for rendering or input problems. The builder is a Lumina app, so a glitch on the canvas may be a Lumina bug we will move downstream.

Feature requests should describe the design or wiring task you were trying to do and where the builder stopped you. The workflow problem is more useful to us than a proposed panel.

## Where Things Belong

The builder is a **consumer** of lumina-ui, not part of it. Before adding code, decide which crate owns it:

| It is about… | It goes in |
|--------------|-----------|
| How pixels reach the screen, layout, events, accessibility | `lumina` |
| A widget any application could use | `lumina-ui` |
| The description format, canvas, inspector, palette, export, project files | this crate |

When a feature needs something lumina or lumina-ui doesn't have, say so in the issue or PR and name the missing primitive. Don't work around it inside the builder — a hack here becomes a special case that every other consumer of the toolkit lacks, and it gets harder to remove with each release. General-purpose primitives belong in the engine; we would rather land them there first.

## UX Conventions

Before building any user-facing feature, read [`UX_PATTERNS.md`](https://github.com/lumina-rs/lumina-ui/blob/main/docs/reference/UX_PATTERNS.md) in lumina-ui. It covers interaction models, save semantics, keyboard navigation, widget selection, and accessibility. Every rule exists because the wrong choice was made at least once. The ones that are easiest to get wrong:

- Buttons and tabs use `on_click`, never `on_pointer_down` — pointer-down breaks press-drag-cancel and keyboard activation.
- Every modal has a cancel path that reverts to a snapshot. "Done" is not a save button label.
- Content that can overflow lives in a scroll view, not behind `overflow(Hidden)`.
- Don't ship non-functional UI — no placeholder search bars or "coming soon" controls.
- Every custom interactive view sets a `role()` and a `label()`.

Visual decisions follow the **Studio** design language in [`docs/reference/DESIGN_SYSTEM.md`](docs/reference/DESIGN_SYSTEM.md): warm stone neutrals with an amber accent, designed independently for light and dark, tuned for the density and long-session comfort a design tool needs. New surfaces use its tokens rather than introducing colours or spacing of their own.

## Code Standards

- `#![deny(unsafe_code)]` — the builder has no reason to touch unsafe Rust.
- **No panics outside tests.** `clippy::unwrap_used` and `clippy::expect_used` are denied in non-test builds; use `Result`, `Option`, and `?`. A corrupt project file or a failed export must produce an error the user can read, never a crash that loses their work.
- **Comments explain why, not what.** Keep invariants, ordering quirks, and magic-number units. Don't narrate the next line or the bug history.
- **No unused code** — delete it, don't comment it out.
- **Tests cover the logic, not the pixels.** Description round-trips, export templates, undo, and project-file loading are all pure and should be unit tested. Verify visual changes by running the builder.

## Before You Open a PR

CI runs check, clippy, and fmt on native and wasm32 plus `cargo deny`; tests run locally. Run all of it first so the review is about the change, not the build:

```bash
cargo test
cargo clippy -- -D warnings
cargo check  --target wasm32-unknown-unknown
cargo clippy --target wasm32-unknown-unknown -- -D warnings
cargo fmt --check
cargo deny check
```

`cargo deny` is a separate install (`cargo install cargo-deny`). The wasm32 pass matters: the web build is what `trunk serve` ships, and nothing native exercises code behind `cfg(target_arch = "wasm32")`.

Building requires sibling checkouts of `lumina` and `lumina-ui` at `../lumina` and `../lumina-ui`, and cargo also needs `../fontdf` and `../lumina-devtools` present to resolve their optional dependencies. If your change depends on an unreleased change in a sibling crate, open that PR first and link it.

You don't need to edit `CHANGELOG.md` in your PR (concurrent PRs conflict on it); summarize any user-visible change in your PR description and a maintainer will update `## [Unreleased]` on merge.

## Reporting Vulnerabilities

If you find a security issue, please report it privately via GitHub Security Advisories on the repository. Do not open a public issue for security vulnerabilities.

## AI-assisted contributions

Using AI to write a patch is welcome here, and needs no apology or disclaimer in
the pull request — it is how most of this codebase was written. What does not
change: you own what you submit, you can explain why it works, and it meets the
same bar as everything else in this repo. A patch nobody can explain is the
problem, whatever wrote it.

## License

By contributing, you agree that your contributions will be dual-licensed under MIT and Apache 2.0, at the user's option.
