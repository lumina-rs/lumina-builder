//! Version history — persistent timestamped snapshots beyond undo/redo.
//!
//! Each project file has a sidecar history directory `<project>.lumina.history/`
//! containing one JSON file per snapshot. New snapshots are written every
//! time the user saves the project. Old snapshots are trimmed past a fixed
//! cap so the directory doesn't grow without bound.
//!
//! # Why a sidecar directory?
//!
//! - **Survives Save As**: history follows the file via [`copy_history_dir`].
//! - **Git-friendly**: a single `.history/` glob ignores all snapshots.
//! - **Doesn't bloat the project file**: huge designs don't pay a write
//!   amplification penalty for keeping history alongside the data.
//!
//! # Why full snapshots, not diffs?
//!
//! Same reason [`crate::undo::UndoStack`] uses full snapshots — at the data
//! size of typical designs (a few dozen widgets, ~20 KB serialized), the
//! complexity of structural diffing is not justified by the savings.

#![cfg(not(target_arch = "wasm32"))]

use std::path::{Path, PathBuf};

use crate::description::Project;
use crate::project_file::ProjectFileError;

/// Maximum number of snapshots retained per project. Older snapshots are
/// dropped on insert. Conservative cap because each snapshot is a full
/// project clone.
#[cfg(test)]
pub const MAX_SNAPSHOTS: usize = 50;

/// Suffix appended to a project path to compute its history directory.
pub const HISTORY_DIR_SUFFIX: &str = ".history";

// =============================================================================
// History Directory
// =============================================================================

/// Returns the history directory path for a given project file.
///
/// `<dir>/<name>.lumina` → `<dir>/<name>.lumina.history`
pub fn history_dir_for(project_path: &Path) -> PathBuf {
    let mut name = project_path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(HISTORY_DIR_SUFFIX);
    project_path.with_file_name(name)
}

// =============================================================================
// Snapshot Entry
// =============================================================================

/// Metadata about a single snapshot file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotEntry {
    /// Absolute path to the snapshot JSON file.
    pub path: PathBuf,
    /// Snapshot timestamp encoded in the filename, formatted as a sortable
    /// string `YYYY-MM-DDTHHMMSS`. Used for chronological ordering and for
    /// the human-readable label.
    pub timestamp: String,
    /// File size in bytes — shown alongside the timestamp as a coarse
    /// "how complex was this version" indicator.
    pub size_bytes: u64,
}

impl SnapshotEntry {
    /// Loads the snapshot's project content from disk.
    pub fn load(&self) -> Result<Project, ProjectFileError> {
        crate::project_file::read_project(&self.path)
    }
}

// =============================================================================
// Public API
// =============================================================================

/// Lists snapshots for a project, most-recent first. Returns an empty list
/// if the project has no history directory yet (which is normal — the
/// directory is created lazily on first save).
pub fn list_snapshots(project_path: &Path) -> Vec<SnapshotEntry> {
    let dir = history_dir_for(project_path);
    let entries = match std::fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut snapshots: Vec<SnapshotEntry> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let stem = path.file_stem().and_then(|s| s.to_str())?.to_string();
            let metadata = e.metadata().ok()?;
            Some(SnapshotEntry {
                path,
                timestamp: stem,
                size_bytes: metadata.len(),
            })
        })
        .collect();

    // Sort newest-first (the timestamp prefix is naturally sortable
    // because we use ISO-8601-style YYYYMMDDTHHMMSS).
    snapshots.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    snapshots
}

/// Writes a new snapshot of `project` into the history directory for
/// `project_path`. Trims the directory to [`MAX_SNAPSHOTS`] entries on
/// success.
///
/// Failures are returned as `ProjectFileError` so the caller can decide
/// whether to surface them — for the save flow, history failures should
/// be logged but not blocking, since the primary save already succeeded.
#[cfg(test)]
pub fn write_snapshot(
    project_path: &Path,
    project: &Project,
) -> Result<SnapshotEntry, ProjectFileError> {
    write_snapshot_with_limit(project_path, project, MAX_SNAPSHOTS)
}

/// Writes a new snapshot of `project` into the history directory for
/// `project_path`, retaining at most `max_snapshots` entries (at least 1).
pub fn write_snapshot_with_limit(
    project_path: &Path,
    project: &Project,
    max_snapshots: usize,
) -> Result<SnapshotEntry, ProjectFileError> {
    let dir = history_dir_for(project_path);
    std::fs::create_dir_all(&dir)?;

    let timestamp = current_timestamp();
    let snapshot_path = dir.join(format!("{timestamp}.json"));

    crate::project_file::write_project(&snapshot_path, project)?;

    let size_bytes = std::fs::metadata(&snapshot_path)
        .map(|m| m.len())
        .unwrap_or(0);
    let entry = SnapshotEntry {
        path: snapshot_path,
        timestamp,
        size_bytes,
    };

    // Trim oldest entries past the cap. Errors here are non-fatal — we
    // already wrote the new snapshot successfully.
    let _ = trim_oldest(&dir, max_snapshots.max(1));

    Ok(entry)
}

/// Removes the oldest snapshots until the directory contains at most
/// `keep` entries. Errors during enumeration or removal are tolerated —
/// the function makes a best-effort pass and returns the number of
/// entries actually removed.
fn trim_oldest(dir: &Path, keep: usize) -> usize {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return 0,
    };

    let mut all: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let stem = path.file_stem().and_then(|s| s.to_str())?.to_string();
            Some((stem, path))
        })
        .collect();

    if all.len() <= keep {
        return 0;
    }

    // Oldest first, so we can drop from the front.
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let to_remove = all.len() - keep;
    let mut removed = 0;
    for (_, path) in all.into_iter().take(to_remove) {
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Copies the history directory of `from` to `to`. Used when the user
/// performs Save As so the new project keeps its history continuity.
///
/// Best-effort — if the source directory doesn't exist, succeeds silently.
/// If a copy fails partway, leaves any successfully-copied files in place
/// (the destination is still a valid superset of nothing).
pub fn copy_history_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    let src_dir = history_dir_for(from);
    if !src_dir.exists() {
        return Ok(());
    }
    let dst_dir = history_dir_for(to);
    std::fs::create_dir_all(&dst_dir)?;
    for entry in std::fs::read_dir(&src_dir)?.flatten() {
        let src = entry.path();
        if let Some(name) = src.file_name() {
            let dst = dst_dir.join(name);
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Returns a sortable timestamp string for snapshot filenames.
///
/// Format: `YYYYMMDDTHHMMSS` (year-month-day "T" hour-minute-second). The
/// "T" matches ISO 8601 and the absence of separators avoids `:` which is
/// invalid on Windows filesystems.
fn current_timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_seconds(secs)
}

/// Converts Unix seconds to a `YYYYMMDDTHHMMSS` UTC timestamp.
///
/// We avoid pulling in `chrono` for this — it's three multiplications and
/// a Gregorian-calendar conversion that doesn't change. The algorithm is
/// the standard "days since 1970" → year/month/day reduction (Howard
/// Hinnant's date library uses the same approach).
fn format_unix_seconds(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let time_of_day = secs % 86_400;
    let hours = time_of_day / 3600;
    let minutes = (time_of_day % 3600) / 60;
    let seconds = time_of_day % 60;
    let (year, month, day) = days_to_ymd(days);
    format!("{year:04}{month:02}{day:02}T{hours:02}{minutes:02}{seconds:02}")
}

/// Converts days since 1970-01-01 to (year, month, day) using Howard
/// Hinnant's `civil_from_days` algorithm. Tested for any reasonable date
/// in the next several centuries.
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

/// Formats a snapshot timestamp string (`YYYYMMDDTHHMMSS`) for human
/// display. Returns the original string if it doesn't parse — the
/// version-history UI will still show it, just without the prettier form.
pub fn format_timestamp_label(timestamp: &str) -> String {
    // Expected: 8 digits, T, 6 digits.
    let bytes = timestamp.as_bytes();
    if bytes.len() != 15 || bytes[8] != b'T' {
        return timestamp.to_string();
    }
    let take = |start: usize, end: usize| std::str::from_utf8(&bytes[start..end]).ok();
    let (year, month, day, hour, min, sec) = match (
        take(0, 4),
        take(4, 6),
        take(6, 8),
        take(9, 11),
        take(11, 13),
        take(13, 15),
    ) {
        (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) => (y, mo, d, h, mi, s),
        _ => return timestamp.to_string(),
    };
    format!("{year}-{month}-{day}  {hour}:{min}:{sec}")
}

/// Parses a `YYYYMMDDTHHMMSS` UTC snapshot timestamp back into Unix seconds.
pub fn parse_timestamp_unix(timestamp: &str) -> Option<u64> {
    let bytes = timestamp.as_bytes();
    if bytes.len() != 15 || bytes[8] != b'T' {
        return None;
    }
    let parse_u = |start: usize, end: usize| {
        std::str::from_utf8(&bytes[start..end])
            .ok()?
            .parse::<i64>()
            .ok()
    };
    let year = parse_u(0, 4)?;
    let month = parse_u(4, 6)?;
    let day = parse_u(6, 8)?;
    let hour = parse_u(9, 11)?;
    let min = parse_u(11, 13)?;
    let sec = parse_u(13, 15)?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=59).contains(&sec)
    {
        return None;
    }
    let days = ymd_to_days(year, month, day);
    let total = days * 86_400 + hour * 3600 + min * 60 + sec;
    u64::try_from(total).ok()
}

/// Formats a snapshot timestamp in local time (with UTC fallback if no local
/// offset was initialized) and an optional relative age (e.g. `"5m ago"`).
pub fn format_timestamp_local(timestamp: &str) -> (String, String) {
    if let Some(unix) = parse_timestamp_unix(timestamp) {
        let wall = crate::autosave::format_local_timestamp(unix);
        let rel = crate::autosave::format_relative_age(unix);
        (wall, rel)
    } else {
        (format_timestamp_label(timestamp), String::new())
    }
}

/// Inverse of [`days_to_ymd`] using Howard Hinnant's `days_from_civil`.
fn ymd_to_days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};

    fn unique_dir(stem: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!("lumina-history-test-{stem}-{nanos}"));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn cleanup(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn history_dir_appends_suffix() {
        let p = PathBuf::from("/tmp/MyDesign.lumina");
        let h = history_dir_for(&p);
        assert_eq!(h, PathBuf::from("/tmp/MyDesign.lumina.history"));
    }

    #[test]
    fn list_snapshots_returns_empty_when_no_dir() {
        let p = PathBuf::from("/tmp/lumina-nonexistent-12345.lumina");
        let snaps = list_snapshots(&p);
        assert!(snaps.is_empty());
    }

    #[test]
    fn write_snapshot_creates_dir_and_file() {
        let dir = unique_dir("write");
        let project_path = dir.join("test.lumina");
        let project = Project::new("Test");

        let entry = write_snapshot(&project_path, &project).unwrap();
        assert!(entry.path.exists());
        assert!(entry.path.starts_with(history_dir_for(&project_path)));
        assert!(entry.size_bytes > 0);
        cleanup(&dir);
    }

    #[test]
    fn write_then_load_round_trips() {
        let dir = unique_dir("roundtrip");
        let project_path = dir.join("test.lumina");
        let mut project = Project::new("Test");
        project.screens[0].root = WidgetNode::new(Widget::Label {
            text: "snapshot".to_string(),
        });

        let entry = write_snapshot(&project_path, &project).unwrap();
        let loaded = entry.load().unwrap();
        assert_eq!(loaded, project);
        cleanup(&dir);
    }

    #[test]
    fn list_snapshots_returns_newest_first() {
        let dir = unique_dir("ordering");
        let project_path = dir.join("test.lumina");
        let history_dir = history_dir_for(&project_path);
        std::fs::create_dir_all(&history_dir).unwrap();

        // Manually create snapshots with known timestamp prefixes so the
        // test doesn't depend on the system clock having useful resolution.
        let project = Project::new("T");
        for ts in &["20260101T120000", "20260201T120000", "20251231T120000"] {
            let path = history_dir.join(format!("{ts}.json"));
            crate::project_file::write_project(&path, &project).unwrap();
        }

        let snaps = list_snapshots(&project_path);
        assert_eq!(snaps.len(), 3);
        assert_eq!(snaps[0].timestamp, "20260201T120000");
        assert_eq!(snaps[1].timestamp, "20260101T120000");
        assert_eq!(snaps[2].timestamp, "20251231T120000");
        cleanup(&dir);
    }

    #[test]
    fn trim_oldest_keeps_newest_n() {
        let dir = unique_dir("trim");
        let project_path = dir.join("test.lumina");
        let history_dir = history_dir_for(&project_path);
        std::fs::create_dir_all(&history_dir).unwrap();

        let project = Project::new("T");
        for i in 0..10 {
            let ts = format!("2026010{i}T120000");
            let path = history_dir.join(format!("{ts}.json"));
            crate::project_file::write_project(&path, &project).unwrap();
        }

        let removed = trim_oldest(&history_dir, 4);
        assert_eq!(removed, 6);

        let snaps = list_snapshots(&project_path);
        assert_eq!(snaps.len(), 4);
        // The four newest survivors are 6, 7, 8, 9.
        assert!(snaps[0].timestamp.contains("20260109"));
        assert!(snaps[3].timestamp.contains("20260106"));

        cleanup(&dir);
    }

    #[test]
    fn write_snapshot_respects_max_cap() {
        let dir = unique_dir("cap");
        let project_path = dir.join("test.lumina");
        let history_dir = history_dir_for(&project_path);
        std::fs::create_dir_all(&history_dir).unwrap();

        // Pre-fill with MAX_SNAPSHOTS entries.
        let project = Project::new("T");
        for i in 0..MAX_SNAPSHOTS {
            // Use a timestamp older than `current_timestamp` will produce
            // so the new snapshot ranks as newest and the trim drops a
            // pre-existing entry rather than the freshly-written one.
            let ts = format!("2020010{:02}T000000", i);
            let path = history_dir.join(format!("{ts}.json"));
            crate::project_file::write_project(&path, &project).unwrap();
        }
        assert_eq!(list_snapshots(&project_path).len(), MAX_SNAPSHOTS);

        // Writing one more should keep us at MAX_SNAPSHOTS by trimming the
        // oldest pre-existing entry.
        write_snapshot(&project_path, &project).unwrap();
        assert_eq!(list_snapshots(&project_path).len(), MAX_SNAPSHOTS);

        cleanup(&dir);
    }

    #[test]
    fn copy_history_dir_copies_all_snapshots() {
        let src_dir = unique_dir("copy-src");
        let src_project = src_dir.join("from.lumina");
        let project = Project::new("T");
        write_snapshot(&src_project, &project).unwrap();
        write_snapshot(&src_project, &project).unwrap();

        let dst_dir = unique_dir("copy-dst");
        let dst_project = dst_dir.join("to.lumina");
        copy_history_dir(&src_project, &dst_project).unwrap();

        let dst_snaps = list_snapshots(&dst_project);
        assert!(!dst_snaps.is_empty());

        cleanup(&src_dir);
        cleanup(&dst_dir);
    }

    #[test]
    fn copy_history_dir_silent_when_source_missing() {
        let src = PathBuf::from("/tmp/lumina-nonexistent-src-456.lumina");
        let dst_dir = unique_dir("copy-no-src");
        let dst = dst_dir.join("to.lumina");
        // Should succeed even though src doesn't exist.
        copy_history_dir(&src, &dst).unwrap();
        cleanup(&dst_dir);
    }

    #[test]
    fn timestamp_format_is_sortable() {
        let earlier = format_unix_seconds(1_700_000_000);
        let later = format_unix_seconds(1_800_000_000);
        assert!(earlier < later);
        assert_eq!(earlier.len(), 15);
        assert_eq!(&earlier[8..9], "T");
    }

    #[test]
    fn days_to_ymd_known_dates() {
        // 1970-01-01 is day 0
        assert_eq!(days_to_ymd(0), (1970, 1, 1));
        // 2000-01-01: 30 years × 365 + 7 leap days (1972..=1996 stepping by 4) = 10957
        assert_eq!(days_to_ymd(10_957), (2000, 1, 1));
        // 2026-01-01: 10957 + 26 years × 365 + 7 leap days (2000..=2024) = 20454
        assert_eq!(days_to_ymd(20_454), (2026, 1, 1));
        // 2026-04-09 = 20454 + 31 (Jan) + 28 (Feb) + 31 (Mar) + 8 = 20552
        assert_eq!(days_to_ymd(20_552), (2026, 4, 9));
        // Sanity check: round-trip via Unix seconds
        // 2026-04-09 00:00 UTC = 20552 * 86400 = 1775692800
        assert_eq!(format_unix_seconds(1_775_692_800), "20260409T000000");
    }

    #[test]
    fn format_timestamp_label_pretty_prints() {
        assert_eq!(
            format_timestamp_label("20260409T142315"),
            "2026-04-09  14:23:15"
        );
    }

    #[test]
    fn format_timestamp_label_falls_back_for_garbage() {
        assert_eq!(format_timestamp_label("not-a-timestamp"), "not-a-timestamp");
    }
}
