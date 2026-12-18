# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-17

### Added
- Visual application builder for `lumina-ui` and `lumina-engine`, running natively on desktop and in the browser via WebGPU/WASM.
- Multi-screen canvas editor with interactive layout, resizing, alignment guides, repeaters/states, screen transitions, `Flow` graph view, and artboard-framed Live Preview.
- Theme Studio with live editing across built-in themes (including Glass, Frosted, Obsidian, Solstice, Ember, Aqua, Vista, Win11, Breeze, Adwaita, and High Contrast) and Materials Studio with canonical `serde` `MaterialConfig` editing and Rust code export.
- Design Linting panel with inline Inspector contrast checks, clickable canvas lint badges, and Export Gate summaries.
- Live Connect inspector over `lumina-devtools` WebSocket for inspecting and live-editing running Lumina apps.
- Standalone Rust project export with lean release profiles, project-scoped `lumina-ui` feature selection, and integrated desktop/web packaging via `cargo-ship`.
- Autosave and crash recovery (OS file locking on desktop; `localStorage`/`sessionStorage` on web) and macOS app menu quit/unsaved-changes guards.
