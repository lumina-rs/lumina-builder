//! Project file I/O — read, write, and dirty tracking for `.lumina` files.
//!
//! The on-disk format is the [`Project`] struct serialized as pretty-printed
//! JSON. Pretty-printing is intentional: project files round-trip cleanly
//! through git, diffs are human-readable, and a user inspecting a corrupted
//! file in a text editor can recover from it.
//!
//! Dirty tracking compares the current project to a snapshot taken at the
//! last successful save or open. Cheap (one structural equality check on
//! rebuild) and free of out-of-band bookkeeping — every mutation path is
//! captured automatically without each call site needing to remember to
//! flip a flag.

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

#[cfg(not(target_arch = "wasm32"))]
use lumina::FileFilter;

use crate::description::Project;
#[cfg(not(target_arch = "wasm32"))]
use crate::validation::{InvalidProject, validate};

/// Extension used for Lumina project files.
#[cfg(not(target_arch = "wasm32"))]
pub const FILE_EXTENSION: &str = "lumina";

/// File filter for open/save dialogs.
#[cfg(not(target_arch = "wasm32"))]
pub const FILE_FILTER: FileFilter = FileFilter::new("Lumina Project", &["lumina"]);

// =============================================================================
// Errors
// =============================================================================

/// Errors that can occur when reading or writing a project file.
#[derive(Debug)]
#[cfg(not(target_arch = "wasm32"))]
pub enum ProjectFileError {
    /// Filesystem I/O failure (missing file, permission denied, disk full).
    Io(std::io::Error),
    /// JSON parse / serialize failure (corrupted file, schema mismatch).
    Parse(serde_json::Error),
    /// The JSON is a project, with values the builder cannot hold.
    Invalid(InvalidProject),
}

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Display for ProjectFileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "{e}"),
            Self::Parse(e) => write!(f, "{e}"),
            Self::Invalid(e) => write!(f, "{e}"),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::error::Error for ProjectFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Parse(e) => Some(e),
            Self::Invalid(e) => Some(e),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<std::io::Error> for ProjectFileError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<serde_json::Error> for ProjectFileError {
    fn from(e: serde_json::Error) -> Self {
        Self::Parse(e)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<InvalidProject> for ProjectFileError {
    fn from(e: InvalidProject) -> Self {
        Self::Invalid(e)
    }
}

// =============================================================================
// Pure I/O
// =============================================================================

/// Reads a project from disk. A file whose JSON is a project but whose
/// values the builder cannot hold is an error naming each of them.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_project(path: &Path) -> Result<Project, ProjectFileError> {
    let bytes = std::fs::read(path)?;
    let mut project: Project = serde_json::from_slice(&bytes)?;
    // Legacy `.lumina` files that predate `appearance_mode` stored pairing
    // solely via `custom_theme.dark_source`. Promote those to Adaptive so
    // existing paired projects keep following OS appearance on open.
    if project.appearance_mode == crate::description::AppearanceMode::Single
        && project.app_theme == crate::description::AppTheme::Custom
        && project
            .custom_theme
            .as_ref()
            .is_some_and(|ct| ct.dark_source.is_some())
        && let Ok(serde_json::Value::Object(map)) =
            serde_json::from_slice::<serde_json::Value>(&bytes)
        && !map.contains_key("appearance_mode")
    {
        project.appearance_mode = crate::description::AppearanceMode::Adaptive;
    }
    validate(&project)?;
    Ok(project)
}

/// Serializes and writes a project to disk as pretty-printed JSON.
///
/// Creates parent directories if they don't exist. Writes via a temporary
/// sibling file and atomic rename so a crash mid-write can't corrupt an
/// existing project file — readers either see the previous version or the
/// new one, never a half-written tree.
///
/// A project [`read_project`] would refuse is not written: a file is only
/// worth having if it opens again.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_project(path: &Path, project: &Project) -> Result<(), ProjectFileError> {
    validate(project)?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(project)?;

    // Atomic write: stage to a sibling temp file, then rename into place.
    // `rename` is atomic on POSIX and on Windows when staying within the
    // same volume, which is the case here because the temp file lives next
    // to the target.
    let tmp = tmp_sibling(path);
    std::fs::write(&tmp, json)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        // Best-effort cleanup of the staging file.
        let _ = std::fs::remove_file(&tmp);
        return Err(ProjectFileError::Io(e));
    }
    Ok(())
}

/// Finds `.lumina` project files directly inside `dir`, sorted by path.
#[cfg(not(target_arch = "wasm32"))]
pub fn find_projects_in_dir(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(FILE_EXTENSION))
        {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// Returns a sibling path with `.tmp` appended for atomic-write staging.
#[cfg(not(target_arch = "wasm32"))]
fn tmp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("project"));
    name.push(".tmp");
    path.with_file_name(name)
}

// =============================================================================
// Project File State
// =============================================================================

/// Tracks the current project's on-disk identity and dirty state.
///
/// `clean_state` is the project as it existed at the last successful save
/// or open. The dirty flag is derived by comparing the current project to
/// this snapshot, which keeps every mutation path automatically tracked
/// without needing to instrument call sites.
#[derive(Debug, Clone)]
pub struct ProjectFile {
    /// Path on disk, or `None` for an unsaved project.
    #[cfg(not(target_arch = "wasm32"))]
    pub path: Option<PathBuf>,

    /// Project state at last save / open — used for dirty comparison.
    pub clean_state: Project,

    /// Forces the document to report dirty until explicitly saved (used when
    /// recovering an untitled crash draft or a draft whose original file is
    /// missing on disk).
    force_dirty: bool,
}

impl ProjectFile {
    /// Creates a new file state for a freshly-opened project that has not
    /// yet been saved to disk.
    pub fn untitled(project: &Project) -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            path: None,
            clean_state: project.clone(),
            force_dirty: false,
        }
    }

    /// Creates a file state for a project that was just loaded from `path`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn loaded(path: PathBuf, project: &Project) -> Self {
        Self {
            path: Some(path),
            clean_state: project.clone(),
            force_dirty: false,
        }
    }

    /// Creates a file state for a project restored from a crash-recovery draft.
    ///
    /// When `on_disk_baseline` is provided (the original `.lumina` file was
    /// readable on disk), dirty tracking compares against that baseline so
    /// Cmd+S saves over `path` and undoing back to the saved state clears the
    /// dirty flag. Otherwise (untitled/web draft or missing original file),
    /// the document stays dirty until explicitly saved.
    pub fn recovered(
        #[cfg(not(target_arch = "wasm32"))] path: Option<PathBuf>,
        on_disk_baseline: Option<Project>,
        current: &Project,
    ) -> Self {
        match on_disk_baseline {
            Some(baseline) => Self {
                #[cfg(not(target_arch = "wasm32"))]
                path,
                clean_state: baseline,
                force_dirty: false,
            },
            None => Self {
                #[cfg(not(target_arch = "wasm32"))]
                path,
                clean_state: current.clone(),
                force_dirty: true,
            },
        }
    }

    /// Returns `true` if the current project differs from the last saved
    /// or loaded snapshot.
    pub fn is_dirty(&self, current: &Project) -> bool {
        self.force_dirty || &self.clean_state != current
    }

    /// Marks the given project state as the new clean baseline.
    #[cfg(any(not(target_arch = "wasm32"), test))]
    pub fn mark_clean(&mut self, project: &Project) {
        self.clean_state = project.clone();
        self.force_dirty = false;
    }

    /// Returns the file's display name: the file stem (without extension)
    /// if it has been saved, otherwise the project metadata name.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn display_name(&self, project: &Project) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| project.metadata.name.clone())
    }

    /// On wasm where there is no filesystem, the display name is always
    /// the project metadata name.
    #[cfg(target_arch = "wasm32")]
    pub fn display_name(&self, project: &Project) -> String {
        project.metadata.name.clone()
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{Widget, WidgetNode};

    /// Returns a unique test path under the system temp directory so the
    /// suite can run in parallel without stomping on shared state.
    fn temp_path(stem: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        p.push(format!(
            "lumina-builder-test-{stem}-{nanos}.{FILE_EXTENSION}"
        ));
        p
    }

    /// Removes the file at `path` if it exists, ignoring "not found" errors.
    fn cleanup(path: &Path) {
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn write_then_read_round_trips() {
        let path = temp_path("roundtrip");
        let mut original = Project::new("Roundtrip");
        original.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(12.0) }).with_child(
            WidgetNode::new(Widget::Label {
                text: "hello".to_string(),
            }),
        );

        write_project(&path, &original).unwrap();
        let restored = read_project(&path).unwrap();
        assert_eq!(restored, original);

        cleanup(&path);
    }

    #[test]
    fn read_missing_file_returns_io_error() {
        let path = temp_path("missing");
        let err = read_project(&path).unwrap_err();
        assert!(matches!(err, ProjectFileError::Io(_)));
    }

    #[test]
    fn read_invalid_json_returns_parse_error() {
        let path = temp_path("invalid");
        std::fs::write(&path, b"{not valid json").unwrap();
        let err = read_project(&path).unwrap_err();
        assert!(matches!(err, ProjectFileError::Parse(_)));
        cleanup(&path);
    }

    /// Writes `json` to a fresh file and reads it as a project.
    fn read_json(stem: &str, json: &str) -> Result<Project, ProjectFileError> {
        let path = temp_path(stem);
        std::fs::write(&path, json).unwrap();
        let result = read_project(&path);
        cleanup(&path);
        result
    }

    /// A project file holding `widget` under its root, with `screen` fields
    /// beside the root.
    fn file_with(screen: &str, widget: &str) -> String {
        format!(
            r#"{{"metadata":{{"name":"Hostile"}},"screens":[{{"name":"Main"{screen},"root":
               {{"id":"root","widget":{{"type":"ZStack"}},"children":[
               {{"id":"child","widget":{widget}}}]}}}}]}}"#
        )
    }

    #[test]
    fn a_file_whose_values_would_break_the_builder_is_an_error_naming_them() {
        let label = r#"{"type":"Label","text":"x"}"#;
        for (stem, json, named) in [
            (
                "negative-screen",
                file_with(r#","width":-480"#, label),
                "Screen \u{201C}Main\u{201D}: width is -480",
            ),
            (
                "overflowing-screen",
                file_with(r#","height":1e39"#, label),
                "height is inf",
            ),
            (
                "table-rows",
                file_with(
                    "",
                    r#"{"type":"Table","columns":[],"row_count":18446744073709551615}"#,
                ),
                "row_count is 18446744073709551615",
            ),
            (
                "precision",
                file_with("", r#"{"type":"NumberInput","precision":70000}"#),
                "precision is 70000",
            ),
            (
                "slider",
                file_with("", r#"{"type":"Slider","min":10,"max":0}"#),
                "min must be below max",
            ),
            (
                "future",
                file_with("", label).replacen('{', r#"{"version":99,"#, 1),
                "written by a newer Lumina Builder",
            ),
        ] {
            match read_json(stem, &json) {
                Err(ProjectFileError::Invalid(invalid)) => {
                    let message = invalid.to_string();
                    assert!(message.contains(named), "{stem}: {message}");
                }
                other => panic!("{stem}: expected an invalid project, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_file_with_a_colour_that_is_not_one_is_an_error_not_a_panic() {
        let json = file_with("", r#"{"type":"Label","text":"x"}"#).replace(
            r#""id":"child","#,
            r##""id":"child","style":{"text_color":"#12345é0"},"##,
        );
        let err = read_json("colour", &json).unwrap_err();
        assert!(err.to_string().contains("text_color"), "{err}");
    }

    #[test]
    fn a_project_that_would_not_load_back_is_not_written() {
        let path = temp_path("unloadable");
        let mut project = Project::new("Unloadable");
        // serde_json writes a non-finite number as `null`, which does not
        // read back as a number.
        project.screens[0].root = WidgetNode::new(Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: f32::INFINITY,
            step: None,
        });
        let err = write_project(&path, &project).unwrap_err();
        assert!(matches!(err, ProjectFileError::Invalid(_)), "{err}");
        assert!(!path.exists());
    }

    #[test]
    fn write_creates_parent_directories() {
        let mut dir = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        dir.push(format!("lumina-builder-test-nested-{nanos}"));
        dir.push("subdir");
        let path = dir.join(format!("project.{FILE_EXTENSION}"));

        let project = Project::new("Nested");
        write_project(&path, &project).unwrap();
        assert!(path.exists());

        // Cleanup the whole nested tree.
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn write_is_atomic_no_temp_file_left_behind() {
        let path = temp_path("atomic");
        let project = Project::new("Atomic");
        write_project(&path, &project).unwrap();

        let tmp = tmp_sibling(&path);
        assert!(
            !tmp.exists(),
            "temp staging file should not survive a successful write"
        );
        assert!(path.exists());

        cleanup(&path);
    }

    #[test]
    fn untitled_starts_clean_against_self() {
        let project = Project::new("Untitled");
        let file = ProjectFile::untitled(&project);
        assert!(!file.is_dirty(&project));
    }

    #[test]
    fn mutation_marks_dirty() {
        let project = Project::new("App");
        let file = ProjectFile::untitled(&project);

        let mut mutated = project.clone();
        mutated.metadata.name = "App!".to_string();

        assert!(file.is_dirty(&mutated));
    }

    #[test]
    fn mark_clean_resets_dirty() {
        let project = Project::new("App");
        let mut file = ProjectFile::untitled(&project);

        let mut mutated = project.clone();
        mutated.metadata.name = "App!".to_string();
        assert!(file.is_dirty(&mutated));

        file.mark_clean(&mutated);
        assert!(!file.is_dirty(&mutated));

        // And the new state is the new baseline.
        let mut mutated_again = mutated.clone();
        mutated_again.metadata.name = "App!!".to_string();
        assert!(file.is_dirty(&mutated_again));
    }

    #[test]
    fn display_name_uses_file_stem_when_loaded() {
        let project = Project::new("ignored");
        let path = PathBuf::from("/tmp/MyDesign.lumina");
        let file = ProjectFile::loaded(path, &project);
        assert_eq!(file.display_name(&project), "MyDesign");
    }

    #[test]
    fn display_name_falls_back_to_metadata_when_untitled() {
        let project = Project::new("Untitled Project");
        let file = ProjectFile::untitled(&project);
        assert_eq!(file.display_name(&project), "Untitled Project");
    }

    #[test]
    fn legacy_project_without_appearance_mode_migrates_cleanly() {
        use crate::description::{AppTheme, AppearanceMode, ProjectCustomTheme, ThemeFileFormat};

        // 1. Legacy single-theme file (no appearance_mode, no dark_source) stays Single.
        let mut legacy_single = Project::new("LegacySingle");
        legacy_single.app_theme = AppTheme::Frosted;
        let mut val = serde_json::to_value(&legacy_single).unwrap();
        val.as_object_mut().unwrap().remove("appearance_mode");
        let path1 = temp_path("legacy_single");
        std::fs::write(&path1, serde_json::to_vec_pretty(&val).unwrap()).unwrap();
        let loaded1 = read_project(&path1).unwrap();
        assert_eq!(loaded1.appearance_mode, AppearanceMode::Single);
        cleanup(&path1);

        // 2. Legacy paired custom file (no appearance_mode, dark_source present) promotes to Adaptive.
        let mut legacy_paired = Project::new("LegacyPaired");
        legacy_paired.app_theme = AppTheme::Custom;
        legacy_paired.custom_theme = Some(ProjectCustomTheme {
            name: "Paired".to_string(),
            format: ThemeFileFormat::Toml,
            source: "name = \"Paired\"\nbase = \"frosted\"\n".to_string(),
            dark_source: Some("name = \"Paired\"\nbase = \"obsidian\"\n".to_string()),
        });
        let mut val2 = serde_json::to_value(&legacy_paired).unwrap();
        val2.as_object_mut().unwrap().remove("appearance_mode");
        let path2 = temp_path("legacy_paired");
        std::fs::write(&path2, serde_json::to_vec_pretty(&val2).unwrap()).unwrap();
        let loaded2 = read_project(&path2).unwrap();
        assert_eq!(loaded2.appearance_mode, AppearanceMode::Adaptive);
        cleanup(&path2);

        // 3. Explicit Single with cached dark_source stays Single on reload.
        legacy_paired.appearance_mode = AppearanceMode::Single;
        let path3 = temp_path("explicit_single_cached");
        write_project(&path3, &legacy_paired).unwrap();
        let loaded3 = read_project(&path3).unwrap();
        assert_eq!(loaded3.appearance_mode, AppearanceMode::Single);
        assert!(loaded3.custom_theme.as_ref().unwrap().dark_source.is_some());
        cleanup(&path3);
    }

    #[test]
    fn recovered_without_baseline_stays_dirty_until_mark_clean() {
        let project = Project::new("Recovered Untitled");
        let mut file = ProjectFile::recovered(None, None, &project);
        assert!(file.is_dirty(&project));

        file.mark_clean(&project);
        assert!(!file.is_dirty(&project));
    }

    #[test]
    fn recovered_with_baseline_tracks_diff_against_disk_file() {
        let on_disk = Project::new("Saved");
        let mut draft = on_disk.clone();
        draft.metadata.name = "Edited".to_string();

        let file = ProjectFile::recovered(
            Some(PathBuf::from("/tmp/Saved.lumina")),
            Some(on_disk.clone()),
            &draft,
        );
        assert!(file.is_dirty(&draft));
        assert!(!file.is_dirty(&on_disk));
    }

    #[test]
    fn find_projects_in_dir_returns_sorted_lumina_files_only() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lumina-find-dir-{nanos}"));
        std::fs::create_dir_all(dir.join("app.lumina.history")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
        std::fs::write(dir.join("z_design.lumina"), "{}").unwrap();
        std::fs::write(dir.join("a_design.lumina"), "{}").unwrap();

        let found = find_projects_in_dir(&dir).unwrap();
        assert_eq!(
            found,
            vec![dir.join("a_design.lumina"), dir.join("z_design.lumina")]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
