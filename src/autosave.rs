//! Autosave and crash recovery — non-destructive recovery drafts for both
//! saved and untitled projects.
//!
//! # Storage layout
//!
//! Drafts live in a centralized platform data directory
//! (`<data_local_dir>/lumina-builder/recovery/`) rather than next to `.lumina`
//! files. That keeps user directories and git working trees clean, covers
//! untitled projects uniformly, and lets startup scan one known folder.
//!
//! Each running session owns a UUID `<session_id>` with two files created
//! lazily on the first autosave write:
//! - `<session_id>.lock` — held under an exclusive non-blocking OS lock
//!   (`File::try_lock`) for the lifetime of the session. The kernel releases
//!   the lock automatically if the process crashes or is killed, so another
//!   instance scanning the directory can distinguish live sessions from
//!   crashed ones without PID guessing or `unsafe`.
//! - `<session_id>.recovery.json` — atomically written (`*.tmp` + rename)
//!   envelope containing the validated [`Project`] and source metadata.
//!   Holding the lock on the sibling `.lock` file avoids POSIX inode-replace
//!   and Windows locked-rename conflicts during atomic updates.
//!
//! # Trigger cadence
//!
//! [`AutosaveController`] combines a 5-second idle debounce (so edits are
//! backed up shortly after the user pauses, without writing mid-drag) with a
//! configurable maximum interval cap (default 60s) for continuous editing.
//! Writes are skipped whenever the project is clean or unchanged since the
//! previous autosave.

#![cfg(not(target_arch = "wasm32"))]

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::description::{Project, WidgetNode};
use crate::project_file::ProjectFileError;
use crate::validation::validate;

/// Schema version for on-disk recovery envelopes.
pub const RECOVERY_SCHEMA_VERSION: u32 = 1;

/// Filename suffix for recovery draft payloads.
pub const RECOVERY_FILE_SUFFIX: &str = ".recovery.json";

/// Filename suffix for companion OS session locks.
pub const LOCK_FILE_SUFFIX: &str = ".lock";

/// Idle settle time after the last edit before writing an autosave draft.
pub const DEBOUNCE_DELAY: Duration = Duration::from_secs(5);

/// Returns the default platform recovery directory:
/// `<data_local_dir>/lumina-builder/recovery` (falling back to `config_dir`
/// or `.` if unavailable).
pub fn default_recovery_dir() -> PathBuf {
    let mut path = dirs::data_local_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    path.push("lumina-builder");
    path.push("recovery");
    path
}

// =============================================================================
// On-disk envelope & metadata
// =============================================================================

/// Serialized recovery draft stored on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveryEnvelope {
    /// Envelope schema version.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Unique identifier of the session that wrote this draft.
    pub session_id: String,
    /// Path of the original `.lumina` file, or `None` for untitled projects.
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

/// Summary metadata for a recoverable crash draft discovered on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryEntry {
    /// Session identifier of the crashed process.
    pub session_id: String,
    /// Path to the `.recovery.json` payload on disk.
    pub path: PathBuf,
    /// Path to the companion `.lock` file.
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
    /// strictly newer than `saved_at`.
    pub original_modified_after_draft: bool,
}

impl RecoveryEntry {
    /// Reads and validates the full [`RecoveryEnvelope`] from disk.
    pub fn load(&self) -> Result<RecoveryEnvelope, ProjectFileError> {
        read_envelope(&self.path)
    }
}

/// Reads and validates a [`RecoveryEnvelope`] from `path`.
pub fn read_envelope(path: &Path) -> Result<RecoveryEnvelope, ProjectFileError> {
    let bytes = std::fs::read(path)?;
    let envelope: RecoveryEnvelope = serde_json::from_slice(&bytes)?;
    if envelope.schema_version != RECOVERY_SCHEMA_VERSION {
        return Err(ProjectFileError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "unsupported recovery schema version {}",
                envelope.schema_version
            ),
        )));
    }
    validate(&envelope.project)?;
    Ok(envelope)
}

/// Atomically writes a [`RecoveryEnvelope`] to `path` via a sibling `.tmp`
/// file and rename.
fn write_envelope_atomic(path: &Path, envelope: &RecoveryEnvelope) -> Result<(), ProjectFileError> {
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
        return Err(ProjectFileError::Io(e));
    }
    Ok(())
}

// =============================================================================
// Recovery Store
// =============================================================================

/// Manages on-disk recovery files and the current session's OS lock inside a
/// recovery directory.
pub struct RecoveryStore {
    dir: PathBuf,
    session_id: String,
    lock_file: Option<File>,
    has_draft_on_disk: bool,
}

impl RecoveryStore {
    /// Creates a store rooted at the platform recovery directory with a fresh
    /// session ID. No directory or files are created until the first write.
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

    /// Acquires the exclusive OS lock for this session if not already held.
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

    /// Writes `project` as this session's recovery draft, returning the Unix
    /// timestamp recorded in the envelope.
    pub fn write_draft(
        &mut self,
        project: &Project,
        original_path: Option<&Path>,
    ) -> Result<u64, ProjectFileError> {
        self.write_draft_at(project, original_path, now_unix_seconds())
    }

    /// Writes `project` with an explicit Unix timestamp (used by tests to
    /// exercise ordering and newer-original detection deterministically).
    pub fn write_draft_at(
        &mut self,
        project: &Project,
        original_path: Option<&Path>,
        saved_at: u64,
    ) -> Result<u64, ProjectFileError> {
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

    /// Removes this session's recovery draft from disk (if present). Keeps the
    /// session lock until the store is dropped.
    pub fn clear_current_draft(&mut self) {
        if self.has_draft_on_disk {
            let _ = std::fs::remove_file(self.session_draft_path());
            self.has_draft_on_disk = false;
        }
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
            let project_name = envelope
                .original_path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|s| s.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| envelope.project.metadata.name.clone());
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

    /// Finds the newest recoverable crash draft targeting `project_path`, if any.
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

    /// Permanently deletes a crashed session's draft and its companion lock file.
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

/// Returns `true` if `lock_path` exists and is currently held by another live
/// process.
fn is_session_locked(lock_path: &Path) -> bool {
    let Ok(file) = OpenOptions::new().read(true).write(true).open(lock_path) else {
        return false;
    };
    match file.try_lock() {
        Ok(()) => {
            // Lock acquired — no live owner; dropping `file` immediately unlocks it.
            false
        }
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(_)) => false,
    }
}

// =============================================================================
// Autosave Controller (debounce + periodic cap)
// =============================================================================

/// Result of a single [`AutosaveController::tick`] evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutosaveTickOutcome {
    /// No disk operation needed this tick.
    Idle,
    /// A new recovery draft was written to disk.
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
    /// Creates a controller backed by a custom [`RecoveryStore`].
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

    /// Exposes the underlying [`RecoveryStore`] for listing and discarding
    /// crashed drafts.
    pub fn store(&self) -> &RecoveryStore {
        &self.store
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
            let had_draft = self.store.has_draft_on_disk;
            self.clear_current_draft();
            return if had_draft {
                AutosaveTickOutcome::Cleaned
            } else {
                AutosaveTickOutcome::Idle
            };
        }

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
                // retrying every second on a full disk or permission error.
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
    /// old crashed draft file is removed).
    pub fn write_immediate(
        &mut self,
        project: &Project,
        original_path: Option<&Path>,
    ) -> Result<u64, ProjectFileError> {
        let saved_at = self.store.write_draft(project, original_path)?;
        self.last_seen_project = Some(project.clone());
        self.last_autosaved_project = Some(project.clone());
        self.last_autosaved_path = original_path.map(Path::to_path_buf);
        self.first_unsaved_edit_at = None;
        self.last_edit_at = None;
        self.last_error_notified = false;
        Ok(saved_at)
    }

    /// Clears this session's on-disk draft and resets scheduler timers.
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
// Helpers
// =============================================================================

fn now_unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file_modified_after(path: &Path, saved_at: u64) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let Ok(dur) = modified.duration_since(UNIX_EPOCH) else {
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
    use super::*;
    use crate::description::{Widget, WidgetNode};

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

    fn project_with_label(name: &str, text: &str) -> Project {
        let mut p = Project::new(name);
        p.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(
            WidgetNode::new(Widget::Label {
                text: text.to_string(),
            }),
        );
        p
    }

    #[test]
    fn write_and_discover_crashed_session_round_trips() {
        let dir = unique_dir("roundtrip");
        let original_path = dir.join("MyApp.lumina");
        let draft_project = project_with_label("MyApp", "unsaved edits");

        // Simulate a previous session that wrote a draft and died without
        // calling `clear_current_draft` (its OS lock is released on drop).
        let crashed_id = {
            let mut crashed = RecoveryStore::new(dir.clone());
            crashed
                .write_draft_at(&draft_project, Some(&original_path), 1_750_000_000)
                .unwrap();
            crashed.session_id().to_string()
        };

        // A fresh session starts up and scans the same recovery directory.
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

        let loaded = entry.load().unwrap();
        assert_eq!(loaded.project, draft_project);
        assert_eq!(loaded.saved_at, 1_750_000_000);

        // Discard removes both payload and lock file.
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

        // While `active` is still alive and holding its lock, another instance
        // must NOT treat `active`'s draft as crashed.
        let observer = RecoveryStore::new(dir.clone());
        assert!(observer.list_recoverable().is_empty());

        // Once `active` drops (simulating crash / OS releasing lock), observer
        // immediately sees the recoverable draft.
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

        // One valid crashed draft alongside the junk files.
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

        // Draft timestamped far in the past so the on-disk file is strictly newer.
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

        // Clean project never writes.
        assert_eq!(
            ctrl.tick(t0, true, interval, false, &p1, None),
            AutosaveTickOutcome::Idle
        );

        // Edit at t=1s: starts debounce timer, does not write yet.
        assert_eq!(
            ctrl.tick(t0 + Duration::from_secs(1), true, interval, true, &p1, None),
            AutosaveTickOutcome::Idle
        );

        // Further edit at t=4s resets the 5s debounce window.
        assert_eq!(
            ctrl.tick(t0 + Duration::from_secs(4), true, interval, true, &p2, None),
            AutosaveTickOutcome::Idle
        );
        assert_eq!(
            ctrl.tick(t0 + Duration::from_secs(8), true, interval, true, &p2, None),
            AutosaveTickOutcome::Idle
        );

        // At t=9s (5s after t=4s edit), draft is written.
        assert!(matches!(
            ctrl.tick(t0 + Duration::from_secs(9), true, interval, true, &p2, None),
            AutosaveTickOutcome::Saved { .. }
        ));

        // Subsequent ticks with unchanged project do nothing.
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

        // Returning to clean (e.g. undo back to baseline) removes the draft.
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

        // Continuous edits every 2s never allow the 5s debounce to expire,
        // so the 20s periodic cap must trigger a save at t=20s.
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

        // Disabling autosave cleans up the active draft.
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
