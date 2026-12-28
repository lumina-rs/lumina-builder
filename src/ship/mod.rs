//! Build & Distribute — `cargo-ship` integration (§1.9).
//!
//! Turns a designed project into native distributable packages (`.app`/`.dmg`,
//! `.deb`/`.rpm`/AppImage/pacman, NSIS/WiX) without leaving the builder:
//!
//! - [`config`] — pure `Project` → `cargo_ship::config::ShipConfig` mapping and
//!   user-owned `Cargo.toml` metadata reader (desktop only).
//! - [`runner`] — background-thread `ShipPipeline` executor with bounded log
//!   ring and `on_interval` event draining (desktop only).
//! - [`view`] — full-width two-column `WorkspaceMode::Distribute` UI (desktop
//!   active, informative fallback on `wasm32`).

#[cfg(not(target_arch = "wasm32"))]
pub mod config;
#[cfg(not(target_arch = "wasm32"))]
pub mod runner;
pub mod view;

#[cfg(not(target_arch = "wasm32"))]
pub use runner::{BuildRunner, BuildState};
pub use view::{DistributeActions, DistributeViewState};
