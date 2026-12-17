//! Autosave and crash recovery — non-destructive recovery drafts across
//! desktop (macOS, Linux, Windows) and web (`wasm32`).
//!
//! # Storage backends
//!
//! - **Desktop (`#[cfg(not(target_arch = "wasm32"))]`)**: centralized platform
//!   data directory (`<data_local_dir>/lumina-builder/recovery/`). Each active
//!   session holds an exclusive non-blocking OS lock (`File::try_lock`) on
//!   `<session_id>.lock` and atomically writes (`*.tmp` + rename) its validated
//!   [`RecoveryEnvelope`] to `<session_id>.recovery.json`.
//! - **Web (`#[cfg(target_arch = "wasm32")]`)**: browser `localStorage` under
//!   `lumina_builder.recovery.v1.<session_id>` with companion heartbeat keys
//!   (`lumina_builder.recovery.hb.<session_id>`), `pagehide` heartbeat cleanup,
//!   and `sessionStorage` reload-handoff so refreshing a tab (`Cmd+R` / `F5`),
//!   closing and reopening a tab, or crashing recovers immediately while two
//!   simultaneous live tabs never claim each other's active drafts.
//!
//! # Trigger cadence
//!
//! [`AutosaveController`] combines a 5-second idle debounce (so edits flush
//! shortly after the user pauses, without writing mid-drag) with a
//! configurable maximum interval cap (default 60s) for continuous editing.
//! Writes are skipped whenever the project is clean or unchanged since the
//! previous autosave.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

use crate::description::{Project, WidgetNode};
use crate::validation::{InvalidProject, validate};

/// Schema version for on-disk / browser recovery envelopes.
pub const RECOVERY_SCHEMA_VERSION: u32 = 1;

/// Idle settle time after the last edit before writing an autosave draft.
pub const DEBOUNCE_DELAY: Duration = Duration::from_secs(5);

#[cfg(not(target_arch = "wasm32"))]
/// Filename suffix for desktop recovery draft payloads.
pub const RECOVERY_FILE_SUFFIX: &str = ".recovery.json";

#[cfg(not(target_arch = "wasm32"))]
/// Filename suffix for desktop companion OS session locks.
pub const LOCK_FILE_SUFFIX: &str = ".lock";

/// Returns the default platform recovery directory on desktop:
/// `<data_local_dir>/lumina-builder/recovery` (falling back to `config_dir`
/// or `.` if unavailable).
#[cfg(not(target_arch = "wasm32"))]
pub fn default_recovery_dir() -> PathBuf {
    let mut path = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    path.push("lumina-builder");
    path.push("recovery");
    path
}

// =============================================================================
// Errors
// =============================================================================

/// Errors that can occur when reading or writing a recovery draft.
#[derive(Debug)]
pub enum AutosaveError {
    /// Desktop filesystem I/O failure.
    #[cfg(not(target_arch = "wasm32"))]
    Io(std::io::Error),
    /// Browser storage failure (e.g. `QuotaExceededError` or disabled storage).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Storage(String),
    /// JSON serialization or parse failure.
    Parse(serde_json::Error),
    /// The project failed builder invariants (`crate::validation`).
    Invalid(InvalidProject),
    /// Envelope schema version is unsupported by this build.
    UnsupportedSchema(u32),
}

impl std::fmt::Display for AutosaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Io(e) => write!(f, "{e}"),
            Self::Storage(msg) => write!(f, "{msg}"),
            Self::Parse(e) => write!(f, "{e}"),
            Self::Invalid(e) => write!(f, "{e}"),
            Self::UnsupportedSchema(v) => write!(f, "unsupported recovery schema version {v}"),
        }
    }
}

impl std::error::Error for AutosaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Io(e) => Some(e),
            Self::Storage(_) | Self::UnsupportedSchema(_) => None,
            Self::Parse(e) => Some(e),
            Self::Invalid(e) => Some(e),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<std::io::Error> for AutosaveError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<serde_json::Error> for AutosaveError {
    fn from(e: serde_json::Error) -> Self {
        Self::Parse(e)
    }
}

impl From<InvalidProject> for AutosaveError {
    fn from(e: InvalidProject) -> Self {
        Self::Invalid(e)
    }
}

// =============================================================================
// Envelope & Metadata
// =============================================================================

/// Serialized recovery draft stored on disk or in browser `localStorage`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveryEnvelope {
    /// Envelope schema version.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Unique identifier of the session that wrote this draft.
    pub session_id: String,
    /// Path of the original `.lumina` file, or `None` for untitled/web drafts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_path: Option<PathBuf>,
    /// Unix timestamp (seconds) when this draft was written.
    pub saved_at: u64,
    /// Full project snapshot.
    pub project: Project,
}

fn default_schema_version() -> u32 {
    RECOVERY_SCHEMA_VERSION
}

/// Parses and validates a [`RecoveryEnvelope`] from JSON bytes.
pub fn parse_envelope(bytes: &[u8]) -> Result<RecoveryEnvelope, AutosaveError> {
    let envelope: RecoveryEnvelope = serde_json::from_slice(bytes)?;
    if envelope.schema_version != RECOVERY_SCHEMA_VERSION {
        return Err(AutosaveError::UnsupportedSchema(envelope.schema_version));
    }
    validate(&envelope.project)?;
    Ok(envelope)
}

/// Summary metadata for a recoverable crash draft discovered in storage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// Session identifier of the interrupted session.
    pub session_id: String,
    /// Path to the `.recovery.json` payload on desktop.
    #[cfg(not(target_arch = "wasm32"))]
    pub path: PathBuf,
    /// Path to the companion `.lock` file on desktop.
    #[cfg(not(target_arch = "wasm32"))]
    pub lock_path: PathBuf,
    /// Original `.lumina` file path if the project had been saved before.
    pub original_path: Option<PathBuf>,
    /// Unix timestamp (seconds) when the draft was autosaved.
    pub saved_at: u64,
    /// Display name derived from the original filename or project metadata.
    pub project_name: String,
    /// Number of screens in the draft.
    pub screen_count: usize,
    /// Total widgets across all screens in the draft.
    pub widget_count: usize,
    /// Serialized draft size in bytes.
    pub size_bytes: u64,
    /// `true` when `original_path` exists on disk with a modification time
    /// strictly newer than `saved_at` (always `false` on web).
    pub original_modified_after_draft: bool,
}

fn project_display_name(original_path: Option<&Path>, project: &Project) -> String {
    original_path
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| project.metadata.name.clone())
}

// =============================================================================
// Desktop Filesystem Recovery Store
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::fs::{File, OpenOptions, TryLockError};
    use std::path::{Path, PathBuf};

    use uuid::Uuid;

    use super::{
        AutosaveError, LOCK_FILE_SUFFIX, RECOVERY_FILE_SUFFIX, RECOVERY_SCHEMA_VERSION,
        RecoveryEntry, RecoveryEnvelope, count_project_widgets, default_recovery_dir,
        file_modified_after, now_unix_seconds, parse_envelope, project_display_name,
    };
    use crate::description::Project;
    use crate::validation::validate;

    /// Reads and validates a [`RecoveryEnvelope`] from `path`.
    pub fn read_envelope(path: &Path) -> Result<RecoveryEnvelope, AutosaveError> {
        let bytes = std::fs::read(path)?;
        parse_envelope(&bytes)
    }

    /// Atomically writes a [`RecoveryEnvelope`] to `path` via a sibling `.tmp`
    /// file and rename.
    fn write_envelope_atomic(
        path: &Path,
        envelope: &RecoveryEnvelope,
    ) -> Result<(), AutosaveError> {
        validate(&envelope.project)?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(envelope)?;

        let mut tmp_name = path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_else(|| std::ffi::OsString::from("draft"));
        tmp_name.push(".tmp");
        let tmp = path.with_file_name(tmp_name);

        std::fs::write(&tmp, json)?;
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(AutosaveError::Io(e));
        }
        Ok(())
    }

    /// Manages on-disk recovery files and the current session's OS lock inside
    /// a recovery directory.
    pub struct RecoveryStore {
        dir: PathBuf,
        session_id: String,
        lock_file: Option<File>,
        has_draft_on_disk: bool,
    }

    impl RecoveryStore {
        /// Creates a store rooted at the platform recovery directory with a
        /// fresh session ID. No directory or files are created until first write.
        pub fn default_location() -> Self {
            Self::new(default_recovery_dir())
        }

        /// Creates a store rooted at `dir` with a fresh session ID.
        pub fn new(dir: PathBuf) -> Self {
            Self {
                dir,
                session_id: Uuid::new_v4().to_string(),
                lock_file: None,
                has_draft_on_disk: false,
            }
        }

        /// Returns the recovery directory path.
        #[cfg(test)]
        pub fn dir(&self) -> &Path {
            &self.dir
        }

        /// Returns this session's unique identifier.
        #[cfg(test)]
        pub fn session_id(&self) -> &str {
            &self.session_id
        }

        /// Returns `true` when this session currently has a persisted draft.
        pub fn has_draft(&self) -> bool {
            self.has_draft_on_disk
        }

        /// Path to this session's `.recovery.json` payload.
        pub fn session_draft_path(&self) -> PathBuf {
            self.dir
                .join(format!("{}{RECOVERY_FILE_SUFFIX}", self.session_id))
        }

        /// Path to this session's `.lock` file.
        pub fn session_lock_path(&self) -> PathBuf {
            self.dir
                .join(format!("{}{LOCK_FILE_SUFFIX}", self.session_id))
        }

        fn ensure_session_lock(&mut self) -> Result<(), std::io::Error> {
            if self.lock_file.is_some() {
                return Ok(());
            }
            std::fs::create_dir_all(&self.dir)?;
            let lock_path = self.session_lock_path();
            let file = OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&lock_path)?;
            file.try_lock().map_err(|err| match err {
                TryLockError::WouldBlock => {
                    std::io::Error::new(std::io::ErrorKind::WouldBlock, "session lock already held")
                }
                TryLockError::Error(e) => e,
            })?;
            self.lock_file = Some(file);
            Ok(())
        }

        /// Writes `project` as this session's recovery draft, returning the
        /// Unix timestamp recorded in the envelope.
        pub fn write_draft(
            &mut self,
            project: &Project,
            original_path: Option<&Path>,
        ) -> Result<u64, AutosaveError> {
            self.write_draft_at(project, original_path, now_unix_seconds())
        }

        /// Writes `project` with an explicit Unix timestamp.
        pub fn write_draft_at(
            &mut self,
            project: &Project,
            original_path: Option<&Path>,
            saved_at: u64,
        ) -> Result<u64, AutosaveError> {
            self.ensure_session_lock()?;
            let envelope = RecoveryEnvelope {
                schema_version: RECOVERY_SCHEMA_VERSION,
                session_id: self.session_id.clone(),
                original_path: original_path.map(Path::to_path_buf),
                saved_at,
                project: project.clone(),
            };
            let path = self.session_draft_path();
            write_envelope_atomic(&path, &envelope)?;
            self.has_draft_on_disk = true;
            Ok(saved_at)
        }

        /// No-op on desktop — the kernel holds the OS lock file automatically.
        pub fn touch_heartbeat(&mut self, _now_secs: u64) {}

        /// Removes this session's recovery draft from disk (if present).
        pub fn clear_current_draft(&mut self) {
            if self.has_draft_on_disk {
                let _ = std::fs::remove_file(self.session_draft_path());
                self.has_draft_on_disk = false;
            }
        }

        /// Loads and validates the full envelope for `entry`.
        pub fn load_entry(&self, entry: &RecoveryEntry) -> Result<RecoveryEnvelope, AutosaveError> {
            read_envelope(&entry.path)
        }

        /// Lists all valid, unlocked recovery drafts from other (crashed or
        /// interrupted) sessions, sorted newest-first.
        pub fn list_recoverable(&self) -> Vec<RecoveryEntry> {
            let entries = match std::fs::read_dir(&self.dir) {
                Ok(e) => e,
                Err(_) => return Vec::new(),
            };

            let mut recovered = Vec::new();
            for dir_entry in entries.flatten() {
                let path = dir_entry.path();
                let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some(session_id) = file_name.strip_suffix(RECOVERY_FILE_SUFFIX) else {
                    continue;
                };
                if session_id.is_empty() || session_id == self.session_id {
                    continue;
                }

                let lock_path = self.dir.join(format!("{session_id}{LOCK_FILE_SUFFIX}"));
                if is_session_locked(&lock_path) {
                    continue;
                }

                let envelope = match read_envelope(&path) {
                    Ok(env) => env,
                    Err(e) => {
                        eprintln!("Skipping unreadable recovery draft {}: {e}", path.display());
                        continue;
                    }
                };

                let size_bytes = dir_entry.metadata().map(|m| m.len()).unwrap_or(0);
                let project_name =
                    project_display_name(envelope.original_path.as_deref(), &envelope.project);
                let screen_count = envelope.project.screens.len();
                let widget_count = count_project_widgets(&envelope.project);
                let original_modified_after_draft = envelope
                    .original_path
                    .as_deref()
                    .is_some_and(|orig| file_modified_after(orig, envelope.saved_at));

                recovered.push(RecoveryEntry {
                    session_id: session_id.to_string(),
                    path,
                    lock_path,
                    original_path: envelope.original_path,
                    saved_at: envelope.saved_at,
                    project_name,
                    screen_count,
                    widget_count,
                    size_bytes,
                    original_modified_after_draft,
                });
            }

            recovered.sort_by(|a, b| {
                b.saved_at
                    .cmp(&a.saved_at)
                    .then_with(|| a.session_id.cmp(&b.session_id))
            });
            recovered
        }

        /// Finds the newest recoverable crash draft targeting `project_path`.
        pub fn find_recoverable_for_path(&self, project_path: &Path) -> Option<RecoveryEntry> {
            let target_canon = std::fs::canonicalize(project_path).ok();
            self.list_recoverable().into_iter().find(|entry| {
                let Some(orig) = entry.original_path.as_deref() else {
                    return false;
                };
                if orig == project_path {
                    return true;
                }
                if let (Some(tc), Ok(oc)) = (&target_canon, std::fs::canonicalize(orig)) {
                    return tc == &oc;
                }
                false
            })
        }

        /// Permanently deletes a crashed session's draft and lock file.
        pub fn discard_entry(&self, entry: &RecoveryEntry) {
            let _ = std::fs::remove_file(&entry.path);
            let _ = std::fs::remove_file(&entry.lock_path);
        }

        /// Permanently deletes all listed recovery drafts.
        pub fn discard_all(&self, entries: &[RecoveryEntry]) {
            for entry in entries {
                self.discard_entry(entry);
            }
        }
    }

    impl Drop for RecoveryStore {
        fn drop(&mut self) {
            // Release the OS lock handle before unlinking the lock file (required
            // on Windows where open files cannot be unlinked).
            let had_lock = self.lock_file.take().is_some();
            if had_lock && !self.has_draft_on_disk {
                let _ = std::fs::remove_file(self.session_lock_path());
            }
        }
    }

    fn is_session_locked(lock_path: &Path) -> bool {
        let Ok(file) = OpenOptions::new().read(true).write(true).open(lock_path) else {
            return false;
        };
        match file.try_lock() {
            Ok(()) => false,
            Err(TryLockError::WouldBlock) => true,
            Err(TryLockError::Error(_)) => false,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::RecoveryStore;

// =============================================================================
// Key-Value Recovery Store (backs Web `localStorage`, unit-tested natively)
// =============================================================================

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) mod kv {
    use std::path::Path;

    use uuid::Uuid;

    use super::{
        AutosaveError, RECOVERY_SCHEMA_VERSION, RecoveryEntry, RecoveryEnvelope,
        count_project_widgets, now_unix_seconds, parse_envelope, project_display_name,
    };
    use crate::description::Project;
    use crate::validation::validate;

    /// Prefix for serialized draft envelopes in `localStorage`.
    pub const DRAFT_KEY_PREFIX: &str = "lumina_builder.recovery.v1.";

    /// Prefix for live-tab heartbeat timestamps in `localStorage`.
    pub const HEARTBEAT_KEY_PREFIX: &str = "lumina_builder.recovery.hb.";

    /// Per-tab key in `sessionStorage` so a reloaded tab (`Cmd+R` / `F5`)
    /// recognizes its own pre-reload draft immediately without waiting for the
    /// heartbeat TTL to expire.
    pub const SESSION_PREV_ID_KEY: &str = "lumina_builder.recovery.session_id";

    /// Maximum age (seconds) of a heartbeat before another tab is treated as
    /// crashed/closed. Live tabs refresh every [`HEARTBEAT_REFRESH_SECS`].
    pub const HEARTBEAT_TTL_SECS: u64 = 10;

    /// Minimum interval (seconds) between heartbeat refreshes for an active draft.
    pub const HEARTBEAT_REFRESH_SECS: u64 = 2;

    /// Abstract browser storage pair (`localStorage` + `sessionStorage`) so
    /// the web recovery protocol can be unit-tested natively without a browser.
    pub trait KvBackend {
        fn local_get(&self, key: &str) -> Result<Option<String>, String>;
        fn local_set(&self, key: &str, value: &str) -> Result<(), String>;
        fn local_remove(&self, key: &str);
        fn local_keys(&self) -> Vec<String>;
        fn session_get(&self, key: &str) -> Option<String>;
        fn session_set(&self, key: &str, value: &str);
    }

    /// Key-value recovery store implementing reload handoff, multi-tab
    /// heartbeat exclusion, and quota-safe draft persistence.
    pub struct KvRecoveryStore<B: KvBackend> {
        backend: B,
        session_id: String,
        reloaded_session_id: Option<String>,
        has_draft: bool,
        last_heartbeat_at: u64,
    }

    impl<B: KvBackend> KvRecoveryStore<B> {
        /// Creates a store for the current tab, claiming any pre-reload
        /// `sessionStorage` session ID so page refreshes recover immediately.
        pub fn new(backend: B) -> Self {
            let reloaded_session_id = backend.session_get(SESSION_PREV_ID_KEY);
            let session_id = Uuid::new_v4().to_string();
            backend.session_set(SESSION_PREV_ID_KEY, &session_id);
            if let Some(prev) = reloaded_session_id.as_deref() {
                // This tab just reloaded — clear the pre-reload heartbeat so
                // the previous draft is immediately eligible for recovery.
                backend.local_remove(&heartbeat_key(prev));
            }
            Self {
                backend,
                session_id,
                reloaded_session_id,
                has_draft: false,
                last_heartbeat_at: 0,
            }
        }

        pub fn session_id(&self) -> &str {
            &self.session_id
        }

        pub fn has_draft(&self) -> bool {
            self.has_draft
        }

        pub fn write_draft(
            &mut self,
            project: &Project,
            original_path: Option<&Path>,
        ) -> Result<u64, AutosaveError> {
            self.write_draft_at(project, original_path, now_unix_seconds())
        }

        pub fn write_draft_at(
            &mut self,
            project: &Project,
            original_path: Option<&Path>,
            saved_at: u64,
        ) -> Result<u64, AutosaveError> {
            validate(project)?;
            let envelope = RecoveryEnvelope {
                schema_version: RECOVERY_SCHEMA_VERSION,
                session_id: self.session_id.clone(),
                original_path: original_path.map(Path::to_path_buf),
                saved_at,
                project: project.clone(),
            };
            // Compact JSON conserves browser localStorage quota (~5 MB).
            let json = serde_json::to_string(&envelope)?;
            self.backend
                .local_set(&draft_key(&self.session_id), &json)
                .map_err(AutosaveError::Storage)?;
            let _ = self
                .backend
                .local_set(&heartbeat_key(&self.session_id), &saved_at.to_string());
            self.has_draft = true;
            self.last_heartbeat_at = saved_at;
            Ok(saved_at)
        }

        /// Refreshes this tab's heartbeat while it holds an active draft so
        /// concurrent tabs do not treat it as crashed.
        pub fn touch_heartbeat(&mut self, now_secs: u64) {
            if !self.has_draft {
                return;
            }
            if now_secs.saturating_sub(self.last_heartbeat_at) >= HEARTBEAT_REFRESH_SECS {
                let _ = self
                    .backend
                    .local_set(&heartbeat_key(&self.session_id), &now_secs.to_string());
                self.last_heartbeat_at = now_secs;
            }
        }

        pub fn clear_current_draft(&mut self) {
            if self.has_draft {
                self.backend.local_remove(&draft_key(&self.session_id));
                self.backend.local_remove(&heartbeat_key(&self.session_id));
                self.has_draft = false;
            }
        }

        pub fn load_entry(&self, entry: &RecoveryEntry) -> Result<RecoveryEnvelope, AutosaveError> {
            let key = draft_key(&entry.session_id);
            let raw = self
                .backend
                .local_get(&key)
                .map_err(AutosaveError::Storage)?
                .ok_or_else(|| {
                    AutosaveError::Storage(format!(
                        "recovery draft \"{}\" not found",
                        entry.session_id
                    ))
                })?;
            parse_envelope(raw.as_bytes())
        }

        pub fn list_recoverable(&self) -> Vec<RecoveryEntry> {
            self.list_recoverable_at(now_unix_seconds())
        }

        pub fn list_recoverable_at(&self, now_secs: u64) -> Vec<RecoveryEntry> {
            let mut recovered = Vec::new();
            for key in self.backend.local_keys() {
                let Some(session_id) = key.strip_prefix(DRAFT_KEY_PREFIX) else {
                    continue;
                };
                if session_id.is_empty() || session_id == self.session_id {
                    continue;
                }

                let is_reloaded_self = self.reloaded_session_id.as_deref() == Some(session_id);
                if !is_reloaded_self && self.is_heartbeat_live(session_id, now_secs) {
                    continue;
                }

                let raw = match self.backend.local_get(&key) {
                    Ok(Some(v)) => v,
                    _ => continue,
                };
                let envelope = match parse_envelope(raw.as_bytes()) {
                    Ok(env) => env,
                    Err(_) => continue,
                };

                let project_name =
                    project_display_name(envelope.original_path.as_deref(), &envelope.project);
                let screen_count = envelope.project.screens.len();
                let widget_count = count_project_widgets(&envelope.project);

                recovered.push(RecoveryEntry {
                    session_id: session_id.to_string(),
                    #[cfg(not(target_arch = "wasm32"))]
                    path: std::path::PathBuf::new(),
                    #[cfg(not(target_arch = "wasm32"))]
                    lock_path: std::path::PathBuf::new(),
                    original_path: envelope.original_path,
                    saved_at: envelope.saved_at,
                    project_name,
                    screen_count,
                    widget_count,
                    size_bytes: raw.len() as u64,
                    original_modified_after_draft: false,
                });
            }

            recovered.sort_by(|a, b| {
                b.saved_at
                    .cmp(&a.saved_at)
                    .then_with(|| a.session_id.cmp(&b.session_id))
            });
            recovered
        }

        pub fn discard_entry(&self, entry: &RecoveryEntry) {
            self.backend.local_remove(&draft_key(&entry.session_id));
            self.backend.local_remove(&heartbeat_key(&entry.session_id));
        }

        pub fn discard_all(&self, entries: &[RecoveryEntry]) {
            for entry in entries {
                self.discard_entry(entry);
            }
        }

        fn is_heartbeat_live(&self, session_id: &str, now_secs: u64) -> bool {
            let Ok(Some(val)) = self.backend.local_get(&heartbeat_key(session_id)) else {
                return false;
            };
            let Ok(hb_secs) = val.trim().parse::<u64>() else {
                return false;
            };
            now_secs.saturating_sub(hb_secs) < HEARTBEAT_TTL_SECS
        }
    }

    pub fn draft_key(session_id: &str) -> String {
        format!("{DRAFT_KEY_PREFIX}{session_id}")
    }

    pub fn heartbeat_key(session_id: &str) -> String {
        format!("{HEARTBEAT_KEY_PREFIX}{session_id}")
    }
}

// =============================================================================
// Web `localStorage` Adapter (`wasm32` only)
// =============================================================================

#[cfg(target_arch = "wasm32")]
mod web {
    use std::path::Path;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    use super::kv::{KvBackend, KvRecoveryStore, heartbeat_key};
    use super::{AutosaveError, RecoveryEntry, RecoveryEnvelope};
    use crate::description::Project;

    struct BrowserKvBackend;

    impl BrowserKvBackend {
        fn local_storage() -> Result<web_sys::Storage, String> {
            let window =
                web_sys::window().ok_or_else(|| "browser window unavailable".to_string())?;
            window
                .local_storage()
                .map_err(|_| "browser storage is unavailable in this environment".to_string())?
                .ok_or_else(|| "browser storage is unavailable in this environment".to_string())
        }

        fn session_storage() -> Option<web_sys::Storage> {
            web_sys::window()?.session_storage().ok().flatten()
        }
    }

    impl KvBackend for BrowserKvBackend {
        fn local_get(&self, key: &str) -> Result<Option<String>, String> {
            Self::local_storage()?
                .get_item(key)
                .map_err(|_| "could not read saved draft from browser storage".to_string())
        }

        fn local_set(&self, key: &str, value: &str) -> Result<(), String> {
            Self::local_storage()?.set_item(key, value).map_err(|_| {
                "browser storage write failed (storage may be full or restricted)".to_string()
            })
        }

        fn local_remove(&self, key: &str) {
            if let Ok(storage) = Self::local_storage() {
                let _ = storage.remove_item(key);
            }
        }

        fn local_keys(&self) -> Vec<String> {
            let Ok(storage) = Self::local_storage() else {
                return Vec::new();
            };
            let len = storage.length().unwrap_or(0);
            let mut keys = Vec::with_capacity(len as usize);
            for i in 0..len {
                if let Ok(Some(k)) = storage.key(i) {
                    keys.push(k);
                }
            }
            keys
        }

        fn session_get(&self, key: &str) -> Option<String> {
            Self::session_storage()?.get_item(key).ok().flatten()
        }

        fn session_set(&self, key: &str, value: &str) {
            if let Some(storage) = Self::session_storage() {
                let _ = storage.set_item(key, value);
            }
        }
    }

    /// Web recovery store backed by browser `localStorage` and `sessionStorage`.
    pub struct RecoveryStore {
        inner: KvRecoveryStore<BrowserKvBackend>,
    }

    impl RecoveryStore {
        /// Creates a browser-backed store and registers a `pagehide` handler so
        /// closing a tab clears its live heartbeat immediately.
        pub fn default_location() -> Self {
            let inner = KvRecoveryStore::new(BrowserKvBackend);
            register_pagehide_heartbeat_cleanup(inner.session_id().to_string());
            Self { inner }
        }

        pub fn has_draft(&self) -> bool {
            self.inner.has_draft()
        }

        pub fn write_draft(
            &mut self,
            project: &Project,
            original_path: Option<&Path>,
        ) -> Result<u64, AutosaveError> {
            self.inner.write_draft(project, original_path)
        }

        pub fn touch_heartbeat(&mut self, now_secs: u64) {
            self.inner.touch_heartbeat(now_secs);
        }

        pub fn clear_current_draft(&mut self) {
            self.inner.clear_current_draft();
        }

        pub fn load_entry(&self, entry: &RecoveryEntry) -> Result<RecoveryEnvelope, AutosaveError> {
            self.inner.load_entry(entry)
        }

        pub fn list_recoverable(&self) -> Vec<RecoveryEntry> {
            self.inner.list_recoverable()
        }

        pub fn discard_entry(&self, entry: &RecoveryEntry) {
            self.inner.discard_entry(entry);
        }

        pub fn discard_all(&self, entries: &[RecoveryEntry]) {
            self.inner.discard_all(entries);
        }
    }

    fn register_pagehide_heartbeat_cleanup(session_id: String) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let hb_key = heartbeat_key(&session_id);
        let closure = Closure::<dyn FnMut()>::new(move || {
            if let Some(win) = web_sys::window()
                && let Ok(Some(storage)) = win.local_storage()
            {
                let _ = storage.remove_item(&hb_key);
            }
        });
        let _ =
            window.add_event_listener_with_callback("pagehide", closure.as_ref().unchecked_ref());
        // Single app-lifetime listener for the SPA window.
        closure.forget();
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::RecoveryStore;

// =============================================================================
// Autosave Controller (debounce + periodic cap)
// =============================================================================

/// Result of a single [`AutosaveController::tick`] evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutosaveTickOutcome {
    /// No storage operation needed this tick.
    Idle,
    /// A new recovery draft was persisted.
    Saved { saved_at: u64 },
    /// The session's recovery draft was removed because the project returned
    /// to a clean state or autosave was disabled.
    Cleaned,
    /// Writing the recovery draft failed. `first_failure` is `true` on the
    /// first error in a streak so the UI can toast once without spamming.
    Failed { error: String, first_failure: bool },
}

/// Schedules non-destructive recovery writes using a 5-second settle debounce
/// capped by a configurable maximum interval.
pub struct AutosaveController {
    store: RecoveryStore,
    last_seen_project: Option<Project>,
    last_autosaved_project: Option<Project>,
    last_autosaved_path: Option<PathBuf>,
    first_unsaved_edit_at: Option<Instant>,
    last_edit_at: Option<Instant>,
    last_error_notified: bool,
}

impl AutosaveController {
    /// Creates a controller backed by `store`.
    pub fn new(store: RecoveryStore) -> Self {
        Self {
            store,
            last_seen_project: None,
            last_autosaved_project: None,
            last_autosaved_path: None,
            first_unsaved_edit_at: None,
            last_edit_at: None,
            last_error_notified: false,
        }
    }

    /// Exposes the underlying [`RecoveryStore`] for listing, loading, and
    /// discarding crashed drafts.
    pub fn store(&self) -> &RecoveryStore {
        &self.store
    }

    /// Discards any recoverable crash drafts older than `retention_days` days.
    /// Does nothing when `retention_days == 0` (keep forever).
    pub fn prune_expired_drafts(&self, retention_days: u32) -> usize {
        if retention_days == 0 {
            return 0;
        }
        let now = now_unix_seconds();
        let cutoff = now.saturating_sub(u64::from(retention_days) * 86_400);
        let mut pruned = 0;
        for entry in self.store.list_recoverable() {
            if entry.saved_at > 0 && entry.saved_at < cutoff {
                self.store.discard_entry(&entry);
                pruned += 1;
            }
        }
        pruned
    }

    /// Advances the autosave state machine at `now`.
    ///
    /// Called on a 1-second interval from the app loop. Changes to `enabled`
    /// and `interval` take effect immediately on the next tick.
    pub fn tick(
        &mut self,
        now: Instant,
        enabled: bool,
        interval: Duration,
        is_dirty: bool,
        current: &Project,
        original_path: Option<&Path>,
    ) -> AutosaveTickOutcome {
        if !enabled || !is_dirty {
            let had_draft = self.store.has_draft();
            self.clear_current_draft();
            return if had_draft {
                AutosaveTickOutcome::Cleaned
            } else {
                AutosaveTickOutcome::Idle
            };
        }

        // Keep browser live-tab heartbeats fresh while this session owns a draft.
        self.store.touch_heartbeat(now_unix_seconds());

        let path_matches = self.last_autosaved_path.as_deref() == original_path;
        if path_matches && self.last_autosaved_project.as_ref() == Some(current) {
            self.first_unsaved_edit_at = None;
            self.last_edit_at = None;
            self.last_seen_project = Some(current.clone());
            return AutosaveTickOutcome::Idle;
        }

        if self.last_seen_project.as_ref() != Some(current) || self.first_unsaved_edit_at.is_none()
        {
            self.last_seen_project = Some(current.clone());
            self.last_edit_at = Some(now);
            if self.first_unsaved_edit_at.is_none() {
                self.first_unsaved_edit_at = Some(now);
            }
        }

        let settled = self
            .last_edit_at
            .is_some_and(|t| now.saturating_duration_since(t) >= DEBOUNCE_DELAY);
        let cap_reached = self
            .first_unsaved_edit_at
            .is_some_and(|t| now.saturating_duration_since(t) >= interval);

        if !settled && !cap_reached {
            return AutosaveTickOutcome::Idle;
        }

        match self.store.write_draft(current, original_path) {
            Ok(saved_at) => {
                self.last_autosaved_project = Some(current.clone());
                self.last_autosaved_path = original_path.map(Path::to_path_buf);
                self.first_unsaved_edit_at = None;
                self.last_edit_at = None;
                self.last_error_notified = false;
                AutosaveTickOutcome::Saved { saved_at }
            }
            Err(e) => {
                // Back off until the next debounce/interval cycle rather than
                // retrying every second on a full disk or storage quota error.
                self.first_unsaved_edit_at = Some(now);
                self.last_edit_at = Some(now);
                let first_failure = !self.last_error_notified;
                self.last_error_notified = true;
                AutosaveTickOutcome::Failed {
                    error: e.to_string(),
                    first_failure,
                }
            }
        }
    }

    /// Immediately writes a recovery draft for `project` (used right after
    /// recovering a crashed draft so the active session protects it before the
    /// old crashed draft is removed).
    pub fn write_immediate(
        &mut self,
        project: &Project,
        original_path: Option<&Path>,
    ) -> Result<u64, AutosaveError> {
        let saved_at = self.store.write_draft(project, original_path)?;
        self.last_seen_project = Some(project.clone());
        self.last_autosaved_project = Some(project.clone());
        self.last_autosaved_path = original_path.map(Path::to_path_buf);
        self.first_unsaved_edit_at = None;
        self.last_edit_at = None;
        self.last_error_notified = false;
        Ok(saved_at)
    }

    /// Clears this session's persisted draft and resets scheduler timers.
    pub fn clear_current_draft(&mut self) {
        self.store.clear_current_draft();
        self.last_seen_project = None;
        self.last_autosaved_project = None;
        self.last_autosaved_path = None;
        self.first_unsaved_edit_at = None;
        self.last_edit_at = None;
    }
}

// =============================================================================
// Cross-platform Time & Tree Helpers
// =============================================================================

#[cfg(not(target_arch = "wasm32"))]
static LOCAL_UTC_OFFSET_SECS: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(i32::MIN);

/// Captures the process's local UTC offset while the process is still
/// single-threaded (call once at startup in `main()` before spawning threads).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn init_local_utc_offset() {
    if let Ok(offset) = time::UtcOffset::current_local_offset() {
        LOCAL_UTC_OFFSET_SECS.store(offset.whole_seconds(), std::sync::atomic::Ordering::Relaxed);
    }
}

pub(crate) fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats Unix seconds as a human-readable UTC timestamp (`YYYY-MM-DD  HH:MM:SS`).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn format_utc_timestamp(secs: u64) -> String {
    format_shifted_timestamp(secs as i64)
}

/// Formats Unix seconds in the user's local timezone when available
/// (`YYYY-MM-DD  HH:MM:SS`), falling back to `YYYY-MM-DD  HH:MM:SS UTC` when
/// no local offset was captured (e.g. headless unit tests).
pub(crate) fn format_local_timestamp(secs: u64) -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64((secs as f64) * 1000.0));
        let year = date.get_full_year();
        let month = date.get_month() + 1;
        let day = date.get_date();
        let hours = date.get_hours();
        let minutes = date.get_minutes();
        let seconds = date.get_seconds();
        format!("{year:04}-{month:02}-{day:02}  {hours:02}:{minutes:02}:{seconds:02}")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let offset = LOCAL_UTC_OFFSET_SECS.load(std::sync::atomic::Ordering::Relaxed);
        if offset == i32::MIN {
            format!("{} UTC", format_utc_timestamp(secs))
        } else {
            format_shifted_timestamp(secs as i64 + i64::from(offset))
        }
    }
}

/// Formats a concise relative age for `secs` against the current wall clock
/// (e.g. `"Just now"`, `"5m ago"`, `"3h ago"`, `"2d ago"`).
pub(crate) fn format_relative_age(secs: u64) -> String {
    let now = now_unix_seconds();
    if secs == 0 || now == 0 || secs > now {
        return String::new();
    }
    let delta = now - secs;
    if delta < 60 {
        "Just now".to_string()
    } else if delta < 3_600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86_400 {
        format!("{}h ago", delta / 3_600)
    } else if delta < 86_400 * 30 {
        format!("{}d ago", delta / 86_400)
    } else {
        String::new()
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn format_shifted_timestamp(shifted_secs: i64) -> String {
    let days = shifted_secs.div_euclid(86_400);
    let time_of_day = shifted_secs.rem_euclid(86_400) as u64;
    let hours = time_of_day / 3600;
    let minutes = (time_of_day % 3600) / 60;
    let seconds = time_of_day % 60;
    let (year, month, day) = days_to_ymd(days);
    format!("{year:04}-{month:02}-{day:02}  {hours:02}:{minutes:02}:{seconds:02}")
}

/// Converts days since 1970-01-01 to `(year, month, day)` using Howard
/// Hinnant's `civil_from_days` algorithm.
#[cfg(any(not(target_arch = "wasm32"), test))]
fn days_to_ymd(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m, d)
}

#[cfg(not(target_arch = "wasm32"))]
fn file_modified_after(path: &Path, saved_at: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) else {
        return false;
    };
    dur.as_secs() > saved_at
}

fn count_project_widgets(project: &Project) -> usize {
    project
        .screens
        .iter()
        .map(|screen| count_widgets(&screen.root))
        .sum()
}

fn count_widgets(node: &WidgetNode) -> usize {
    let mut total = 0;
    let mut stack = vec![node];
    while let Some(cur) = stack.pop() {
        total += 1;
        for child in &cur.children {
            stack.push(child);
        }
    }
    total
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use super::*;
    use crate::description::{Widget, WidgetNode};

    fn project_with_label(name: &str, text: &str) -> Project {
        let mut p = Project::new(name);
        p.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(
            WidgetNode::new(Widget::Label {
                text: text.to_string(),
            }),
        );
        p
    }

    // ── Desktop filesystem tests ────────────────────────────────────────────

    #[cfg(not(target_arch = "wasm32"))]
    mod desktop_tests {
        use uuid::Uuid;

        use super::*;

        fn unique_dir(stem: &str) -> PathBuf {
            let mut p = std::env::temp_dir();
            let id = Uuid::new_v4();
            p.push(format!("lumina-autosave-test-{stem}-{id}"));
            std::fs::create_dir_all(&p).unwrap();
            p
        }

        fn cleanup(dir: &Path) {
            let _ = std::fs::remove_dir_all(dir);
        }

        #[test]
        fn write_and_discover_crashed_session_round_trips() {
            let dir = unique_dir("roundtrip");
            let original_path = dir.join("MyApp.lumina");
            let draft_project = project_with_label("MyApp", "unsaved edits");

            let crashed_id = {
                let mut crashed = RecoveryStore::new(dir.clone());
                crashed
                    .write_draft_at(&draft_project, Some(&original_path), 1_750_000_000)
                    .unwrap();
                crashed.session_id().to_string()
            };

            let fresh = RecoveryStore::new(dir.clone());
            let entries = fresh.list_recoverable();
            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            assert_eq!(entry.session_id, crashed_id);
            assert_eq!(
                entry.original_path.as_deref(),
                Some(original_path.as_path())
            );
            assert_eq!(entry.project_name, "MyApp");
            assert_eq!(entry.screen_count, 1);
            assert_eq!(entry.widget_count, 2);
            assert!(!entry.original_modified_after_draft);

            let loaded = fresh.load_entry(entry).unwrap();
            assert_eq!(loaded.project, draft_project);
            assert_eq!(loaded.saved_at, 1_750_000_000);

            fresh.discard_entry(entry);
            assert!(fresh.list_recoverable().is_empty());
            assert!(!entry.path.exists());
            assert!(!entry.lock_path.exists());

            cleanup(&dir);
        }

        #[test]
        fn live_session_lock_prevents_other_instance_from_listing_it() {
            let dir = unique_dir("live-lock");
            let mut active = RecoveryStore::new(dir.clone());
            let p = project_with_label("Active", "live");
            active.write_draft(&p, None).unwrap();

            let observer = RecoveryStore::new(dir.clone());
            assert!(observer.list_recoverable().is_empty());

            drop(active);
            let entries = observer.list_recoverable();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].project_name, "Active");
            assert!(entries[0].original_path.is_none());

            cleanup(&dir);
        }

        #[test]
        fn clean_exit_removes_draft_and_lock_file() {
            let dir = unique_dir("clean-exit");
            let draft_path;
            let lock_path;
            {
                let mut store = RecoveryStore::new(dir.clone());
                draft_path = store.session_draft_path();
                lock_path = store.session_lock_path();
                store.write_draft(&Project::new("Clean"), None).unwrap();
                assert!(draft_path.exists());
                assert!(lock_path.exists());
                store.clear_current_draft();
                assert!(!draft_path.exists());
            }
            assert!(
                !lock_path.exists(),
                "lock file should be removed after clean drop with no active draft"
            );
            cleanup(&dir);
        }

        #[test]
        fn corrupt_and_temp_files_are_skipped_without_failing() {
            let dir = unique_dir("corrupt");
            std::fs::write(dir.join("bad.recovery.json"), b"{corrupt json").unwrap();
            std::fs::write(dir.join("partial.recovery.json.tmp"), b"{partial").unwrap();
            std::fs::write(
                dir.join("future.recovery.json"),
                r#"{"schema_version":99,"session_id":"future","saved_at":1,"project":{"metadata":{"name":"X"},"screens":[]}}"#,
            )
            .unwrap();

            {
                let mut crashed = RecoveryStore::new(dir.clone());
                crashed
                    .write_draft_at(&Project::new("Survivor"), None, 1_750_000_001)
                    .unwrap();
            }

            let scanner = RecoveryStore::new(dir.clone());
            let entries = scanner.list_recoverable();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].project_name, "Survivor");

            cleanup(&dir);
        }

        #[test]
        fn detects_when_original_file_is_newer_than_draft() {
            let dir = unique_dir("newer-orig");
            let orig = dir.join("Design.lumina");
            let p = Project::new("Design");
            crate::project_file::write_project(&orig, &p).unwrap();

            {
                let mut crashed = RecoveryStore::new(dir.clone());
                crashed.write_draft_at(&p, Some(&orig), 1_000_000).unwrap();
            }

            let scanner = RecoveryStore::new(dir.clone());
            let entries = scanner.list_recoverable();
            assert_eq!(entries.len(), 1);
            assert!(entries[0].original_modified_after_draft);

            let found = scanner.find_recoverable_for_path(&orig);
            assert!(found.is_some());

            cleanup(&dir);
        }

        #[test]
        fn controller_debounces_after_pause_and_skips_redundant_writes() {
            let dir = unique_dir("debounce");
            let mut ctrl = AutosaveController::new(RecoveryStore::new(dir.clone()));
            let t0 = Instant::now();
            let interval = Duration::from_secs(60);
            let p1 = project_with_label("App", "v1");
            let p2 = project_with_label("App", "v2");

            assert_eq!(
                ctrl.tick(t0, true, interval, false, &p1, None),
                AutosaveTickOutcome::Idle
            );
            assert_eq!(
                ctrl.tick(t0 + Duration::from_secs(1), true, interval, true, &p1, None),
                AutosaveTickOutcome::Idle
            );
            assert_eq!(
                ctrl.tick(t0 + Duration::from_secs(4), true, interval, true, &p2, None),
                AutosaveTickOutcome::Idle
            );
            assert_eq!(
                ctrl.tick(t0 + Duration::from_secs(8), true, interval, true, &p2, None),
                AutosaveTickOutcome::Idle
            );
            assert!(matches!(
                ctrl.tick(t0 + Duration::from_secs(9), true, interval, true, &p2, None),
                AutosaveTickOutcome::Saved { .. }
            ));
            assert_eq!(
                ctrl.tick(
                    t0 + Duration::from_secs(120),
                    true,
                    interval,
                    true,
                    &p2,
                    None
                ),
                AutosaveTickOutcome::Idle
            );
            assert_eq!(
                ctrl.tick(
                    t0 + Duration::from_secs(121),
                    true,
                    interval,
                    false,
                    &p2,
                    None
                ),
                AutosaveTickOutcome::Cleaned
            );
            assert!(!ctrl.store().session_draft_path().exists());

            cleanup(&dir);
        }

        #[test]
        fn controller_enforces_periodic_cap_during_continuous_editing() {
            let dir = unique_dir("periodic-cap");
            let mut ctrl = AutosaveController::new(RecoveryStore::new(dir.clone()));
            let t0 = Instant::now();
            let interval = Duration::from_secs(20);

            let mut saved_count = 0;
            for step in 0..=10u64 {
                let now = t0 + Duration::from_secs(step * 2);
                let proj = project_with_label("App", &format!("edit-{step}"));
                match ctrl.tick(now, true, interval, true, &proj, None) {
                    AutosaveTickOutcome::Saved { .. } => {
                        assert_eq!(step * 2, 20, "periodic cap should fire at 20s");
                        saved_count += 1;
                    }
                    AutosaveTickOutcome::Idle => {}
                    other => panic!("unexpected outcome at step {step}: {other:?}"),
                }
            }
            assert_eq!(saved_count, 1);

            assert_eq!(
                ctrl.tick(
                    t0 + Duration::from_secs(22),
                    false,
                    interval,
                    true,
                    &project_with_label("App", "edit-10"),
                    None
                ),
                AutosaveTickOutcome::Cleaned
            );

            cleanup(&dir);
        }
    }

    // ── Web localStorage protocol tests (run natively via InMemoryKv) ───────

    #[derive(Clone)]
    struct InMemoryKv {
        local: Rc<RefCell<HashMap<String, String>>>,
        session: Rc<RefCell<HashMap<String, String>>>,
        fail_writes: Rc<RefCell<bool>>,
    }

    impl InMemoryKv {
        fn new_browser() -> Rc<RefCell<HashMap<String, String>>> {
            Rc::new(RefCell::new(HashMap::new()))
        }

        fn new_tab(local: Rc<RefCell<HashMap<String, String>>>) -> Self {
            Self {
                local,
                session: Rc::new(RefCell::new(HashMap::new())),
                fail_writes: Rc::new(RefCell::new(false)),
            }
        }

        /// Simulates reloading the same tab: preserves `sessionStorage` and
        /// shares `localStorage`.
        fn reload_same_tab(&self) -> Self {
            Self {
                local: self.local.clone(),
                session: self.session.clone(),
                fail_writes: self.fail_writes.clone(),
            }
        }
    }

    impl kv::KvBackend for InMemoryKv {
        fn local_get(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.local.borrow().get(key).cloned())
        }

        fn local_set(&self, key: &str, value: &str) -> Result<(), String> {
            if *self.fail_writes.borrow() {
                return Err("QuotaExceededError".to_string());
            }
            self.local
                .borrow_mut()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }

        fn local_remove(&self, key: &str) {
            self.local.borrow_mut().remove(key);
        }

        fn local_keys(&self) -> Vec<String> {
            self.local.borrow().keys().cloned().collect()
        }

        fn session_get(&self, key: &str) -> Option<String> {
            self.session.borrow().get(key).cloned()
        }

        fn session_set(&self, key: &str, value: &str) {
            self.session
                .borrow_mut()
                .insert(key.to_string(), value.to_string());
        }
    }

    #[test]
    fn web_kv_same_tab_reload_recovers_immediately_without_waiting_for_ttl() {
        let local = InMemoryKv::new_browser();
        let tab_before = InMemoryKv::new_tab(local);
        let tab_reloaded = tab_before.reload_same_tab();

        let mut store1 = kv::KvRecoveryStore::new(tab_before);
        let p = project_with_label("WebApp", "before reload");
        store1.write_draft_at(&p, None, 1_750_000_100).unwrap();

        // Reload 1 second later (well inside HEARTBEAT_TTL_SECS).
        let store2 = kv::KvRecoveryStore::new(tab_reloaded);
        let entries = store2.list_recoverable_at(1_750_000_101);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].project_name, "WebApp");
        let loaded = store2.load_entry(&entries[0]).unwrap();
        assert_eq!(loaded.project, p);
    }

    #[test]
    fn web_kv_live_sibling_tab_is_excluded_until_heartbeat_expires() {
        let local = InMemoryKv::new_browser();
        let mut tab_a = kv::KvRecoveryStore::new(InMemoryKv::new_tab(local.clone()));
        let tab_b = kv::KvRecoveryStore::new(InMemoryKv::new_tab(local));

        let p = project_with_label("TabA", "active");
        tab_a.write_draft_at(&p, None, 1_750_000_100).unwrap();

        // Within heartbeat TTL, Tab B must not claim Tab A's live draft.
        assert!(tab_b.list_recoverable_at(1_750_000_105).is_empty());

        // Refreshing heartbeat keeps Tab A protected.
        tab_a.touch_heartbeat(1_750_000_108);
        assert!(tab_b.list_recoverable_at(1_750_000_115).is_empty());

        // Once Tab A stops heartbeating past TTL, Tab B discovers the draft.
        let entries = tab_b.list_recoverable_at(1_750_000_118);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].project_name, "TabA");
    }

    #[test]
    fn web_kv_quota_error_surfaces_and_corrupt_entries_are_skipped() {
        let local = InMemoryKv::new_browser();
        local.borrow_mut().insert(
            kv::draft_key("corrupt-session"),
            "{not valid json".to_string(),
        );
        let tab = InMemoryKv::new_tab(local);
        *tab.fail_writes.borrow_mut() = true;

        let mut store = kv::KvRecoveryStore::new(tab);
        let err = store
            .write_draft_at(&Project::new("Quota"), None, 1_750_000_200)
            .unwrap_err();
        assert!(matches!(err, AutosaveError::Storage(_)));
        assert!(store.list_recoverable_at(1_750_000_300).is_empty());
    }

    #[test]
    fn utc_timestamp_formatter_matches_expected_date() {
        // 2026-04-09 00:00:00 UTC
        assert_eq!(format_utc_timestamp(1_775_692_800), "2026-04-09  00:00:00");
    }
}
