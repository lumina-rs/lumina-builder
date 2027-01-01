#![allow(dead_code)] // Public export API; wired into the workspace UI in a later slice.

//! Export — standalone Cargo crate generation from the description format.
//!
//! [`generate`] turns a [`Project`](crate::description::Project) into every
//! file of a compilable Cargo crate:
//!
//! - **`Cargo.toml`** — user-owned, scaffolded once: standalone `[workspace]`
//!   crate declaring `lumina` (`lumina-engine`) and `lumina-ui`.
//! - **`index.html`** — user-owned, scaffolded once: Trunk shell for web builds.
//! - **`.gitignore`** — user-owned, scaffolded once (`/target`, `/dist`, `*.lumina.history/`).
//! - **`src/ui.rs`** — generated, overwritten every export: the `Screen` route
//!   enum, the `UiState` holding the designed controls' values, and the `view` /
//!   `screen_label` / per-screen functions, each a screen's widget tree.
//! - **`src/app.rs`** — user-owned, scaffolded once: `AppState`, `AppState::new`
//!   (seeds the start screen and `UiState`), and one handler per named event.
//! - **`src/main.rs`** — generated glue: the `app(..).build(..).run()` runner,
//!   the designed theme installed before the first build, and Escape bound to
//!   back.
//!
//! The model is signal-native: a `NavigateTo` lowers to a direct `state.nav.push`
//! / `replace_top` / `set_root` call (per [`NavMode`](crate::description::NavMode));
//! a named event lowers to a call to a user-owned handler in `src/app.rs`. There
//! is no message enum or dispatch loop — handlers mutate signals, the way every
//! lumina-ui app does. The full design is in `docs/completed/export-navigation-codegen.md`,
//! and the widget-tree lowering in
//! `docs/completed/export-widget-tree-codegen.md`.
//!
//! Overlay presentation, cross-cutting reactions, and asset embedding are
//! separate, later slices.

mod codegen;
mod expr;
mod idents;
mod manifest;
mod notices;
mod tree;

#[allow(unused_imports)] // Public re-exports for callers; not yet used on wasm32.
pub use idents::crate_slug;
#[allow(unused_imports)] // Public re-exports for callers; not yet used on wasm32.
pub use manifest::{ExportChange, ExportEvent, ExportManifest, diff};
#[allow(unused_imports)]
// Public re-export for callers inspecting exported third-party notices.
pub use notices::THIRD_PARTY_NOTICES_REL_PATH;

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use idents::IdentMap;

use crate::description::Project;

/// Filename for the export manifest stored at the crate root alongside exported
/// files so subsequent re-exports can diff screens and event handlers.
#[cfg(not(target_arch = "wasm32"))]
pub const MANIFEST_FILENAME: &str = ".lumina-export-manifest.json";

/// What [`write_to_dir`] did to a single file inside the exported crate.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileWriteAction {
    /// File did not exist and was created.
    Created,
    /// Generated file already existed and was overwritten.
    Overwritten,
    /// User-owned file already existed and was preserved untouched.
    Preserved,
}

/// Outcome for one file written or preserved by [`write_to_dir`].
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFileOutcome {
    /// Path relative to the crate root (e.g. `"Cargo.toml"`, `"src/ui.rs"`, `"assets/hero.png"`).
    pub path: String,
    /// Whether the file was created, overwritten, or preserved.
    pub action: FileWriteAction,
}

/// Summary returned after writing a generated Cargo crate to disk.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportWriteReport {
    /// Root directory of the exported Cargo crate.
    pub output_dir: PathBuf,
    /// Per-file outcomes in deterministic order.
    pub files: Vec<ExportFileOutcome>,
    /// `true` if a prior export manifest or any crate file already existed.
    pub is_reexport: bool,
    /// Structural changes relative to the previous export manifest, if any.
    pub changes: Vec<ExportChange>,
}

#[cfg(not(target_arch = "wasm32"))]
impl ExportWriteReport {
    /// Returns the recorded action for `rel_path` (e.g. `"src/app.rs"`).
    pub fn action_for(&self, rel_path: &str) -> Option<FileWriteAction> {
        self.files
            .iter()
            .find(|f| f.path == rel_path)
            .map(|f| f.action)
    }

    /// Relative paths of files that were created or overwritten.
    pub fn written_paths(&self) -> Vec<&str> {
        self.files
            .iter()
            .filter(|f| f.action != FileWriteAction::Preserved)
            .map(|f| f.path.as_str())
            .collect()
    }

    /// Relative paths of user-owned files that already existed and were kept.
    pub fn preserved_paths(&self) -> Vec<&str> {
        self.files
            .iter()
            .filter(|f| f.action == FileWriteAction::Preserved)
            .map(|f| f.path.as_str())
            .collect()
    }
}

/// Reads an existing export manifest from `dir`, returning `None` if this
/// directory has not been exported to before (or the file cannot be parsed).
#[cfg(not(target_arch = "wasm32"))]
pub fn read_manifest(dir: &Path) -> Option<ExportManifest> {
    let bytes = std::fs::read(dir.join(MANIFEST_FILENAME)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Returns `true` when `dir` already exists, contains at least one entry, and
/// does not hold a prior [`MANIFEST_FILENAME`]. Callers should confirm with the
/// user before writing a crate into an unrelated non-empty directory.
#[cfg(not(target_arch = "wasm32"))]
pub fn needs_overwrite_confirmation(dir: &Path) -> bool {
    if !dir.is_dir() || dir.join(MANIFEST_FILENAME).exists() {
        return false;
    }
    std::fs::read_dir(dir)
        .ok()
        .and_then(|mut entries| entries.next())
        .is_some()
}

/// Resolves the directory containing the local `lumina` and `lumina-ui`
/// checkouts so crates exported outside the workspace (e.g. `~/Documents/my-app`)
/// still get compilable relative `path = "..."` entries before the crates are
/// published to crates.io.
#[cfg(not(target_arch = "wasm32"))]
fn locate_lumina_workspace_dir() -> Option<PathBuf> {
    let has_siblings = |dir: &Path| {
        dir.join("lumina/Cargo.toml").is_file() && dir.join("lumina-ui/Cargo.toml").is_file()
    };

    if let Some(env_dir) = std::env::var_os("LUMINA_WORKSPACE_DIR") {
        let candidate = PathBuf::from(env_dir);
        if has_siblings(&candidate) {
            return Some(candidate);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            if has_siblings(ancestor) {
                return Some(ancestor.to_path_buf());
            }
        }
    }

    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?;
    has_siblings(manifest_parent).then(|| manifest_parent.to_path_buf())
}

/// Computes a forward-slash relative path from `from_dir` to `to_dir`,
/// falling back to `to_dir` when the two paths share no common root (for
/// example, different drive letters on Windows).
#[cfg(not(target_arch = "wasm32"))]
fn relative_path_between(from_dir: &Path, to_dir: &Path) -> String {
    use std::path::Component;

    let from_comps: Vec<Component<'_>> = from_dir.components().collect();
    let to_comps: Vec<Component<'_>> = to_dir.components().collect();

    let common = from_comps
        .iter()
        .zip(to_comps.iter())
        .take_while(|(a, b)| a == b)
        .count();

    if common == 0 {
        return to_dir.to_string_lossy().replace('\\', "/");
    }

    let mut parts: Vec<String> = Vec::new();
    for comp in &from_comps[common..] {
        if matches!(comp, Component::Normal(_)) {
            parts.push("..".to_string());
        }
    }
    for comp in &to_comps[common..] {
        if let Component::Normal(seg) = comp {
            parts.push(seg.to_string_lossy().into_owned());
        }
    }

    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

/// Rewrites legacy `path = "../lumina"` and `path = "../lumina-ui"` entries
/// in `cargo_toml` when `dir` is not a direct sibling of those checkouts:
/// points at a discovered local workspace when available, otherwise upgrades
/// them to crates.io version requirements.
#[cfg(not(target_arch = "wasm32"))]
fn resolve_cargo_toml_for_dir_with_ws(dir: &Path, cargo_toml: &str, ws: Option<&Path>) -> String {
    let sibling_lumina = dir.join("../lumina/Cargo.toml").is_file();
    let sibling_ui = dir.join("../lumina-ui/Cargo.toml").is_file();
    if sibling_lumina && sibling_ui {
        return cargo_toml.to_string();
    }

    let Some(ws) = ws else {
        let dep_version = codegen::lumina_dep_version_req();
        return cargo_toml
            .replace(
                "path = \"../lumina\"",
                &format!("version = \"{dep_version}\""),
            )
            .replace(
                "path = \"../lumina-ui\"",
                &format!("version = \"{dep_version}\""),
            );
    };
    let canon_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let canon_ws = std::fs::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());

    let lumina_rel = relative_path_between(&canon_dir, &canon_ws.join("lumina"))
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let ui_rel = relative_path_between(&canon_dir, &canon_ws.join("lumina-ui"))
        .replace('\\', "\\\\")
        .replace('"', "\\\"");

    cargo_toml
        .replace("path = \"../lumina\"", &format!("path = \"{lumina_rel}\""))
        .replace("path = \"../lumina-ui\"", &format!("path = \"{ui_rel}\""))
}

/// Repairs unresolved legacy `path = "../lumina"` / `path = "../lumina-ui"`
/// entries in an existing exported `Cargo.toml` by pointing them at discovered
/// local checkouts or upgrading them to crates.io version requirements. Returns
/// `Ok(true)` if `Cargo.toml` was updated.
#[cfg(not(target_arch = "wasm32"))]
pub fn repair_broken_sibling_paths(dir: &Path) -> std::io::Result<bool> {
    let ws = locate_lumina_workspace_dir();
    repair_broken_sibling_paths_with_ws(dir, ws.as_deref())
}

#[cfg(not(target_arch = "wasm32"))]
fn repair_broken_sibling_paths_with_ws(dir: &Path, ws: Option<&Path>) -> std::io::Result<bool> {
    let cargo_path = dir.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Ok(false);
    }
    let existing = std::fs::read_to_string(&cargo_path)?;
    if !existing.contains("path = \"../lumina\"") && !existing.contains("path = \"../lumina-ui\"") {
        return Ok(false);
    }
    let updated = resolve_cargo_toml_for_dir_with_ws(dir, &existing, ws);
    if updated == existing {
        return Ok(false);
    }
    std::fs::write(&cargo_path, updated)?;
    Ok(true)
}

/// Features enabled by `lumina-ui`'s `default` feature set. Used so patching a
/// preserved `Cargo.toml` that leaves `default-features = true` does not
/// redundantly append features that are already active by default.
#[cfg(not(target_arch = "wasm32"))]
const LUMINA_UI_DEFAULT_FEATURES: &[&str] = &[
    "overlays",
    "toast",
    "a11y",
    "svg",
    "raster-images",
    "app-runner",
    "clipboard",
    "default-fonts",
];

/// Inspects a parsed `Cargo.toml` for a `[dependencies]` entry targeting
/// `lumina-ui` (either directly or renamed via `package = "lumina-ui"`).
///
/// Returns `Some((dep_key, has_feature))` when found, or `None` if `cargo_toml`
/// is not valid TOML or declares no `lumina-ui` dependency.
#[cfg(not(target_arch = "wasm32"))]
fn inspect_lumina_ui_dep(cargo_toml: &str, feature: &str) -> Option<(String, bool)> {
    let doc: toml::Value = toml::from_str(cargo_toml).ok()?;
    let deps = doc.get("dependencies")?.as_table()?;
    let (key, val) = if let Some(val) = deps.get("lumina-ui") {
        ("lumina-ui".to_string(), val)
    } else {
        deps.iter()
            .find(|(_, v)| {
                v.as_table()
                    .and_then(|t| t.get("package"))
                    .and_then(|p| p.as_str())
                    == Some("lumina-ui")
            })
            .map(|(k, v)| (k.clone(), v))?
    };
    let default_features = val
        .as_table()
        .and_then(|t| t.get("default-features"))
        .and_then(toml::Value::as_bool)
        .unwrap_or(true);
    let explicitly_enabled = val
        .as_table()
        .and_then(|t| t.get("features"))
        .and_then(|f| f.as_array())
        .is_some_and(|arr| {
            arr.iter().any(|v| {
                v.as_str() == Some(feature)
                    || (feature == "raster-images" && v.as_str() == Some("raster-images-extra"))
                    || (feature == "overlays" && v.as_str() == Some("toast"))
                    || (feature == "i18n" && v.as_str() == Some("fluent"))
            })
        });
    let implicitly_enabled = default_features && LUMINA_UI_DEFAULT_FEATURES.contains(&feature);
    Some((key, explicitly_enabled || implicitly_enabled))
}

#[cfg(not(target_arch = "wasm32"))]
fn split_line_eol(line: &str) -> (&str, &str) {
    if let Some(body) = line.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = line.strip_suffix('\n') {
        (body, "\n")
    } else {
        (line, "")
    }
}

/// Splits a single TOML line (without trailing newline) into `(code, comment)`
/// at the first `#` outside single- or double-quoted strings.
#[cfg(not(target_arch = "wasm32"))]
fn split_toml_comment(line: &str) -> (&str, &str) {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return (&line[..idx], &line[idx..]),
                _ => {}
            }
        }
    }
    (line, "")
}

/// Parses a TOML `[section.header]` line, returning normalized dot-separated
/// segment names (or `Some(String::new())` for `[[array.tables]]` so callers
/// know the preceding table section ended).
#[cfg(not(target_arch = "wasm32"))]
fn parse_toml_section_header(code: &str) -> Option<String> {
    let trimmed = code.trim();
    if trimmed.starts_with("[[") && trimmed.ends_with("]]") {
        return Some(String::new());
    }
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return None;
    }
    let normalized = inner
        .split('.')
        .map(|seg| {
            let s = seg.trim();
            s.strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(s)
        })
        .collect::<Vec<_>>()
        .join(".");
    Some(normalized)
}

/// Strips optional surrounding `"` or `'` quotes from a TOML bare/quoted key.
#[cfg(not(target_arch = "wasm32"))]
fn unquote_toml_key(key: &str) -> &str {
    let s = key.trim();
    s.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(s)
}

/// Finds the byte index of the matching closing delimiter (`]` or `}`) for an
/// opening delimiter at byte index `open_idx` (respecting TOML string quotes).
#[cfg(not(target_arch = "wasm32"))]
fn find_matching_delim(s: &str, open_idx: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (rel, ch) in s[open_idx..].char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                c if c == open => depth += 1,
                c if c == close => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(open_idx + rel);
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Appends `feature` to a single-line TOML array literal `[...]`.
#[cfg(not(target_arch = "wasm32"))]
fn append_feature_to_inline_array(array_src: &str, feature: &str) -> Option<String> {
    let inner = array_src.strip_prefix('[')?.strip_suffix(']')?;
    if inner.trim().is_empty() {
        return Some(format!("[\"{feature}\"]"));
    }
    let trimmed_end = inner.trim_end();
    let insert_at = trimmed_end.len();
    let suffix = &inner[insert_at..];
    let addition = if trimmed_end.ends_with(',') {
        format!(" \"{feature}\"")
    } else {
        format!(", \"{feature}\"")
    };
    Some(format!("[{trimmed_end}{addition}{suffix}]"))
}

/// Adds `feature` to a single-line TOML inline table `{ ... }` (either by
/// appending to an existing `features = [...]` entry or adding
/// `features = ["<feature>"]`).
#[cfg(not(target_arch = "wasm32"))]
fn add_feature_to_inline_table(table_src: &str, feature: &str) -> Option<String> {
    let inner = table_src.strip_prefix('{')?.strip_suffix('}')?;

    // Scan top-level key/value entries inside `{ ... }` for an existing `features` key.
    let mut start = 0usize;
    let mut depth_brace = 0usize;
    let mut depth_bracket = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (idx, ch) in inner.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '{' => depth_brace += 1,
                '}' => depth_brace = depth_brace.saturating_sub(1),
                '[' => depth_bracket += 1,
                ']' => depth_bracket = depth_bracket.saturating_sub(1),
                ',' if depth_brace == 0 && depth_bracket == 0 => {
                    spans.push((start, idx));
                    start = idx + 1;
                }
                _ => {}
            }
        }
    }
    spans.push((start, inner.len()));

    for (seg_start, seg_end) in spans {
        let seg = &inner[seg_start..seg_end];
        let Some(eq_rel) = seg.find('=') else {
            continue;
        };
        if unquote_toml_key(&seg[..eq_rel]) == "features" {
            let rhs_start = seg_start + eq_rel + 1;
            let rhs = &inner[rhs_start..seg_end];
            let arr_rel = rhs.find('[')?;
            let arr_start = rhs_start + arr_rel;
            let arr_end = find_matching_delim(inner, arr_start, '[', ']')?;
            let new_arr = append_feature_to_inline_array(&inner[arr_start..=arr_end], feature)?;
            let mut rebuilt = String::with_capacity(inner.len() + feature.len() + 8);
            rebuilt.push('{');
            rebuilt.push_str(&inner[..arr_start]);
            rebuilt.push_str(&new_arr);
            rebuilt.push_str(&inner[arr_end + 1..]);
            rebuilt.push('}');
            return Some(rebuilt);
        }
    }

    if inner.trim().is_empty() {
        return Some(format!("{{ features = [\"{feature}\"] }}"));
    }
    let trimmed_end = inner.trim_end();
    let suffix = &inner[trimmed_end.len()..];
    let addition = if trimmed_end.ends_with(',') {
        format!(" features = [\"{feature}\"]")
    } else {
        format!(", features = [\"{feature}\"]")
    };
    Some(format!("{{{trimmed_end}{addition}{suffix}}}"))
}

/// Surgically enables `feature` on `lumina-ui` in an existing `Cargo.toml`
/// string while preserving all user comments, ordering, and other
/// dependencies. Returns `None` if `feature` is already enabled (explicitly or
/// via default features), `lumina-ui` is absent, or the edit cannot be
/// validated by the TOML parser.
#[cfg(not(target_arch = "wasm32"))]
fn enable_lumina_ui_feature(cargo_toml: &str, feature: &str) -> Option<String> {
    let (dep_key, has_feature) = inspect_lumina_ui_dep(cargo_toml, feature)?;
    if has_feature {
        return None;
    }

    let mut lines: Vec<String> = cargo_toml
        .split_inclusive('\n')
        .map(str::to_string)
        .collect();
    if lines.is_empty() {
        return None;
    }

    let dep_table_section = format!("dependencies.{dep_key}");
    let mut current_section: Option<String> = None;
    let mut edited = false;

    // Track dotted `lumina-ui.*` lines under `[dependencies]` and table lines
    // under `[dependencies.lumina-ui]` in case no `features` line exists yet.
    let mut last_dotted_dep_line: Option<usize> = None;
    let mut table_section_range: Option<(usize, usize)> = None;

    for idx in 0..lines.len() {
        let (body, eol) = split_line_eol(&lines[idx]);
        let (code, comment) = split_toml_comment(body);

        if let Some(sec) = parse_toml_section_header(code) {
            if current_section.as_deref() == Some(dep_table_section.as_str())
                && let Some((start, _)) = table_section_range
            {
                table_section_range = Some((start, idx));
            }
            if sec == dep_table_section {
                table_section_range = Some((idx + 1, lines.len()));
            }
            current_section = Some(sec);
            continue;
        }

        if current_section.as_deref() != Some("dependencies") {
            continue;
        }

        let Some(eq_pos) = code.find('=') else {
            continue;
        };
        let lhs = code[..eq_pos].trim();
        let rhs_raw = &code[eq_pos + 1..];
        let rhs_trimmed = rhs_raw.trim();

        // Direct assignment: `lumina-ui = ...`
        if unquote_toml_key(lhs) == dep_key {
            let leading_ws = &rhs_raw[..rhs_raw.len() - rhs_raw.trim_start().len()];
            let trailing_ws = &rhs_raw[rhs_raw.trim_end().len()..];
            let replacement = if (rhs_trimmed.starts_with('"') && rhs_trimmed.ends_with('"'))
                || (rhs_trimmed.starts_with('\'') && rhs_trimmed.ends_with('\''))
            {
                Some(format!(
                    "{{ version = {rhs_trimmed}, features = [\"{feature}\"] }}"
                ))
            } else if rhs_trimmed.starts_with('{') && rhs_trimmed.ends_with('}') {
                add_feature_to_inline_table(rhs_trimmed, feature)
            } else {
                None
            };

            if let Some(new_rhs) = replacement {
                lines[idx] = format!(
                    "{}={leading_ws}{new_rhs}{trailing_ws}{comment}{eol}",
                    &code[..eq_pos]
                );
                edited = true;
                break;
            }
        }

        // Dotted assignment under `[dependencies]`: `lumina-ui.path = ...` / `lumina-ui.features = [...]`
        if let Some((first_seg, rest_seg)) = lhs.split_once('.')
            && unquote_toml_key(first_seg) == dep_key
        {
            last_dotted_dep_line = Some(idx);
            if unquote_toml_key(rest_seg) == "features"
                && rhs_trimmed.starts_with('[')
                && rhs_trimmed.ends_with(']')
                && let Some(new_arr) = append_feature_to_inline_array(rhs_trimmed, feature)
            {
                let leading_ws = &rhs_raw[..rhs_raw.len() - rhs_raw.trim_start().len()];
                let trailing_ws = &rhs_raw[rhs_raw.trim_end().len()..];
                lines[idx] = format!(
                    "{}={leading_ws}{new_arr}{trailing_ws}{comment}{eol}",
                    &code[..eq_pos]
                );
                edited = true;
                break;
            }
        }
    }

    // If `[dependencies]` used dotted `lumina-ui.*` keys without `features`, add one.
    if !edited && let Some(last_idx) = last_dotted_dep_line {
        let eol = if cargo_toml.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        if !lines[last_idx].ends_with('\n') {
            lines[last_idx].push_str(eol);
        }
        lines.insert(
            last_idx + 1,
            format!("{dep_key}.features = [\"{feature}\"]{eol}"),
        );
        edited = true;
    }

    // Handle `[dependencies.lumina-ui]` table form.
    if !edited && let Some((sec_start, sec_end)) = table_section_range {
        let mut features_multiline_start: Option<usize> = None;
        for (idx, line) in lines.iter_mut().enumerate().take(sec_end).skip(sec_start) {
            let (body, eol) = split_line_eol(line);
            let (code, comment) = split_toml_comment(body);
            if let Some(eq_pos) = code.find('=')
                && unquote_toml_key(&code[..eq_pos]) == "features"
            {
                let rhs_raw = &code[eq_pos + 1..];
                let rhs_trimmed = rhs_raw.trim();
                if rhs_trimmed.starts_with('[') && rhs_trimmed.ends_with(']') {
                    if let Some(new_arr) = append_feature_to_inline_array(rhs_trimmed, feature) {
                        let leading_ws = &rhs_raw[..rhs_raw.len() - rhs_raw.trim_start().len()];
                        let trailing_ws = &rhs_raw[rhs_raw.trim_end().len()..];
                        *line = format!(
                            "{}={leading_ws}{new_arr}{trailing_ws}{comment}{eol}",
                            &code[..eq_pos]
                        );
                        edited = true;
                        break;
                    }
                } else if rhs_trimmed.starts_with('[') {
                    features_multiline_start = Some(idx);
                    break;
                }
            }
        }

        if !edited && let Some(ml_start) = features_multiline_start {
            let eol = if cargo_toml.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            for idx in (ml_start + 1)..sec_end {
                let indent = {
                    let (body, _) = split_line_eol(&lines[idx]);
                    let (code, _) = split_toml_comment(body);
                    code.find(']').map(|close_pos| {
                        if close_pos > 0 {
                            format!("{}    ", code[..close_pos].trim_end())
                        } else {
                            "    ".to_string()
                        }
                    })
                };
                if let Some(indent) = indent {
                    // Ensure the preceding non-blank element line ends with a comma.
                    for prev in (ml_start..idx).rev() {
                        let (p_body, p_eol) = split_line_eol(&lines[prev]);
                        let (p_code, p_comment) = split_toml_comment(p_body);
                        let p_trim = p_code.trim_end();
                        if p_trim.is_empty() || p_trim.ends_with('[') {
                            continue;
                        }
                        if !p_trim.ends_with(',') {
                            let trailing = &p_code[p_trim.len()..];
                            lines[prev] = format!("{p_trim},{trailing}{p_comment}{p_eol}");
                        }
                        break;
                    }
                    lines.insert(idx, format!("{indent}\"{feature}\",{eol}"));
                    edited = true;
                    break;
                }
            }
        }

        if !edited {
            let eol = if cargo_toml.contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            let mut insert_at = sec_end;
            while insert_at > sec_start && lines[insert_at - 1].trim().is_empty() {
                insert_at -= 1;
            }
            if insert_at > 0 && !lines[insert_at - 1].ends_with('\n') {
                lines[insert_at - 1].push_str(eol);
            }
            lines.insert(insert_at, format!("features = [\"{feature}\"]{eol}"));
            edited = true;
        }
    }

    if !edited {
        return None;
    }

    let updated: String = lines.concat();
    match inspect_lumina_ui_dep(&updated, feature) {
        Some((_, true)) => Some(updated),
        _ => None,
    }
}

/// Ensures an existing preserved `Cargo.toml` enables every `lumina-ui`
/// feature the re-exported project now requires (`serde` for a custom theme,
/// `svg`, `raster-images` / `raster-images-extra`, `overlays`, `toast`, etc.)
/// without clobbering user comments or edits.
///
/// Returns the list of newly enabled features (empty if `Cargo.toml` was
/// already up to date).
#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_required_lumina_ui_features(
    dir: &Path,
    generated: &GeneratedProject,
) -> std::io::Result<Vec<&'static str>> {
    let cargo_path = dir.join("Cargo.toml");
    if !cargo_path.is_file() {
        return Ok(Vec::new());
    }
    let mut content = std::fs::read_to_string(&cargo_path)?;
    let mut added = Vec::new();
    for &feature in &generated.required_ui_features {
        if let Some(updated) = enable_lumina_ui_feature(&content, feature) {
            content = updated;
            added.push(feature);
        }
    }
    if !added.is_empty() {
        std::fs::write(&cargo_path, content)?;
    }
    Ok(added)
}

/// Returns `true` when `source` already declares a function named `fn_name`
/// (ignoring `//` line comments).
#[cfg(not(target_arch = "wasm32"))]
fn rust_source_defines_fn(source: &str, fn_name: &str) -> bool {
    let needle = format!("fn {fn_name}");
    for raw_line in source.lines() {
        let code = raw_line.split("//").next().unwrap_or("");
        let mut rest = code;
        while let Some(idx) = rest.find(&needle) {
            let before_ok = idx == 0
                || !rest[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let after = &rest[idx + needle.len()..];
            let after_trimmed = after.trim_start();
            let after_ok = after_trimmed.starts_with('(') || after_trimmed.starts_with('<');
            if before_ok && after_ok {
                return true;
            }
            rest = after;
        }
    }
    false
}

/// Summary of non-destructive scaffolding updates applied to a preserved
/// `src/app.rs` before Distribute compiles it.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AppRsSyncReport {
    /// Newly appended event handler stubs.
    pub added_handlers: Vec<String>,
    /// Existing untouched `// TODO:` stubs whose parameter list was updated.
    pub updated_handler_stubs: Vec<String>,
    /// Newly added repeater collections inserted into `AppState`.
    pub added_repeaters: Vec<String>,
    /// Whether `pub fn on_setup(&AppState, &mut SetupContext)` was added.
    pub added_setup_hook: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl AppRsSyncReport {
    /// Returns `true` when no edits were needed.
    pub fn is_empty(&self) -> bool {
        self.added_handlers.is_empty()
            && self.updated_handler_stubs.is_empty()
            && self.added_repeaters.is_empty()
            && !self.added_setup_hook
    }
}

/// Returns `true` when `source` already declares `struct <name>` outside comments.
#[cfg(not(target_arch = "wasm32"))]
fn rust_source_defines_struct(source: &str, struct_name: &str) -> bool {
    let needle = format!("struct {struct_name}");
    for raw_line in source.lines() {
        let code = raw_line.split("//").next().unwrap_or("");
        let mut rest = code;
        while let Some(idx) = rest.find(&needle) {
            let before_ok = idx == 0
                || !rest[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let after = &rest[idx + needle.len()..];
            let next_is_ident = after
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if before_ok && !next_is_ident {
                return true;
            }
            rest = after;
        }
    }
    false
}

/// Finds the line range `[open_idx, close_idx]` (inclusive) of a top-level
/// brace-delimited block whose opening line matches `predicate`.
#[cfg(not(target_arch = "wasm32"))]
fn find_brace_block(lines: &[String], predicate: impl Fn(&str) -> bool) -> Option<(usize, usize)> {
    let open_idx = lines.iter().position(|line| {
        let code = line.split("//").next().unwrap_or("");
        predicate(code) && code.contains('{')
    })?;
    let mut depth = 0isize;
    for (idx, line) in lines.iter().enumerate().skip(open_idx) {
        let code = line.split("//").next().unwrap_or("");
        for ch in code.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((open_idx, idx));
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// Ensures `src/app.rs` imports `lumina::Signal` (or `lumina_ui::prelude::*`
/// when repeater item structs need widget state types).
#[cfg(not(target_arch = "wasm32"))]
fn ensure_app_rs_import(source: &mut String, needs_prelude: bool) {
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    if needs_prelude {
        if source.contains("use lumina_ui::prelude::*;") {
            return;
        }
        let target_brace = format!("use lumina_ui::{{NavPath, SetupContext}};{eol}");
        if let Some(pos) = source.find(&target_brace) {
            source.insert_str(pos, &format!("use lumina_ui::prelude::*;{eol}"));
            return;
        }
        let target = format!("use lumina_ui::NavPath;{eol}");
        if let Some(pos) = source.find(&target) {
            let insert_at = pos + target.len();
            source.insert_str(insert_at, &format!("use lumina_ui::prelude::*;{eol}"));
            return;
        }
    } else {
        if source.contains("use lumina::Signal;") || source.contains("use lumina_ui::prelude::*;") {
            return;
        }
        for target in [
            format!("use lumina_ui::{{NavPath, SetupContext}};{eol}"),
            format!("use lumina_ui::NavPath;{eol}"),
        ] {
            if let Some(pos) = source.find(&target) {
                source.insert_str(pos, &format!("use lumina::Signal;{eol}"));
                return;
            }
        }
    }

    let import_line = if needs_prelude {
        format!("use lumina_ui::prelude::*;{eol}")
    } else {
        format!("use lumina::Signal;{eol}")
    };
    if let Some(pos) = source.find("use ") {
        source.insert_str(pos, &import_line);
    } else {
        source.insert_str(0, &import_line);
    }
}

/// Ensures `src/app.rs` brings `lumina_ui::SetupContext` into scope when
/// scaffolding `pub fn on_setup` into a pre-existing `app.rs`.
#[cfg(not(target_arch = "wasm32"))]
fn ensure_app_rs_setup_context_import(source: &mut String) {
    if source.contains("SetupContext") {
        return;
    }
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let nav_only = format!("use lumina_ui::NavPath;{eol}");
    if let Some(pos) = source.find(&nav_only) {
        let replacement = format!("use lumina_ui::{{NavPath, SetupContext}};{eol}");
        source.replace_range(pos..pos + nav_only.len(), &replacement);
        return;
    }
    let import_line = format!("use lumina_ui::SetupContext;{eol}");
    if let Some(pos) = source.find("use ") {
        source.insert_str(pos, &import_line);
    } else {
        source.insert_str(0, &import_line);
    }
}

/// If `source` defines `fn_name` as an untouched `// TODO:` scaffold whose
/// signature no longer matches `new_stub`, updates only its signature line.
#[cfg(not(target_arch = "wasm32"))]
fn update_untouched_handler_stub(source: &str, fn_name: &str, new_stub: &str) -> Option<String> {
    let new_sig = new_stub
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("pub fn {fn_name}(")))?
        .trim();
    let mut lines: Vec<String> = source.split_inclusive('\n').map(str::to_string).collect();
    let prefix = format!("pub fn {fn_name}(");
    let open_idx = lines.iter().position(|line| {
        let trimmed = line.trim();
        trimmed.starts_with(&prefix) && trimmed.ends_with('{')
    })?;
    let mut close_idx = None;
    for (idx, line) in lines.iter().enumerate().skip(open_idx + 1) {
        let trimmed = line.trim();
        if trimmed == "}" {
            close_idx = Some(idx);
            break;
        }
        if !trimmed.is_empty() && !trimmed.starts_with("// TODO:") {
            return None;
        }
    }
    close_idx?;
    let (body, eol) = split_line_eol(&lines[open_idx]);
    if body.trim() == new_sig {
        return None;
    }
    let indent_len = body.len() - body.trim_start().len();
    let indent = &body[..indent_len];
    lines[open_idx] = format!("{indent}{new_sig}{eol}");
    Some(lines.concat())
}

/// Surgically inserts a newly added repeater collection (`struct <Item>`,
/// `AppState` field, and `AppState::new` initializer) into `source` when absent.
#[cfg(not(target_arch = "wasm32"))]
fn insert_missing_repeater_collection(
    source: &mut String,
    rep: &idents::RepeaterCollectionScaffold,
) -> bool {
    let derives_partial_eq = !rep.fields.iter().any(|f| {
        f.ty.starts_with("Signal<")
            || f.ty == "TextFieldState"
            || f.ty == "NumberInputState"
            || f.ty == "DatePickerState"
            || f.ty == "CalendarState"
            || f.ty == "ComboboxState"
            || f.ty == "MultiComboboxState"
    });
    let needs_prelude = rep.fields.iter().any(|f| {
        f.ty == "TextFieldState"
            || f.ty == "NumberInputState"
            || f.ty == "DatePickerState"
            || f.ty == "CalendarState"
            || f.ty == "ComboboxState"
            || f.ty == "MultiComboboxState"
    });
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };

    let reactive_field = format!("pub {}: Signal<Vec<{}>>,", rep.field_name, rep.struct_name);
    let reactive_init = format!("{}: Signal::new(Vec::new()),", rep.field_name);

    let mut lines: Vec<String> = source.split_inclusive('\n').map(str::to_string).collect();
    let Some((app_start, app_end)) = find_brace_block(&lines, |code| {
        code.trim_start().starts_with("pub struct AppState")
    }) else {
        return false;
    };
    let field_prefix = format!("{}:", rep.field_name);
    let pub_field_prefix = format!("pub {}:", rep.field_name);
    let already_has_field = lines[app_start + 1..app_end].iter().any(|line| {
        let trimmed = line.split("//").next().unwrap_or("").trim();
        trimmed.starts_with(&pub_field_prefix) || trimmed.starts_with(&field_prefix)
    });
    if already_has_field {
        return false;
    }

    let Some((impl_start, impl_end)) = find_brace_block(&lines, |code| {
        code.trim_start().starts_with("impl AppState")
    }) else {
        return false;
    };
    let Some((self_rel_start, self_rel_end)) =
        find_brace_block(&lines[impl_start..=impl_end], |code| {
            code.trim_start().starts_with("Self")
        })
    else {
        return false;
    };
    let self_end = impl_start + self_rel_end;
    let _ = self_rel_start;

    // Insert the field initializer into `AppState::new`'s `Self { ... }` first
    // (higher line index so earlier indices stay valid).
    lines.insert(self_end, format!("            {reactive_init}{eol}"));

    // Insert the field into `pub struct AppState { ... }` before the user-fields
    // comment (if present) or closing brace.
    let field_insert_at = lines[app_start + 1..app_end]
        .iter()
        .position(|line| line.trim_start().starts_with("// Your fields go below"))
        .map_or(app_end, |rel| app_start + 1 + rel);
    lines.insert(
        field_insert_at,
        format!(
            "    /// Reactive collection backing the `{}` repeater.{eol}    {reactive_field}{eol}",
            rep.field_name
        ),
    );

    // Insert the item struct right above `pub struct AppState` (above its docs/derives).
    if !rust_source_defines_struct(source, &rep.struct_name) {
        let mut struct_insert_at = app_start;
        while struct_insert_at > 0 {
            let trimmed = lines[struct_insert_at - 1].trim_start();
            if trimmed.starts_with("///") || trimmed.starts_with("#[") {
                struct_insert_at -= 1;
            } else {
                break;
            }
        }
        let mut item_src = String::new();
        item_src.push_str(&format!(
            "/// One item in `AppState::{}`.{eol}",
            rep.field_name
        ));
        if derives_partial_eq {
            item_src.push_str(&format!("#[derive(Clone, PartialEq)]{eol}"));
        } else {
            item_src.push_str(&format!("#[derive(Clone)]{eol}"));
        }
        item_src.push_str(&format!("pub struct {} {{{eol}", rep.struct_name));
        for f in &rep.fields {
            item_src.push_str(&format!("    pub {}: {},{eol}", f.name, f.ty));
        }
        item_src.push_str(&format!("}}{eol}{eol}"));
        lines.insert(struct_insert_at, item_src);
    }

    *source = lines.concat();
    ensure_app_rs_import(source, needs_prelude);
    true
}

/// Non-destructively brings a preserved `src/app.rs` in sync with the latest
/// exported `src/ui.rs` before Distribute compiles it:
///
/// - inserts newly added repeater collections into `AppState`;
/// - updates untouched `// TODO:` handler stubs whose parameter list changed
///   (e.g. when a repeater item argument was added);
/// - appends stub definitions for any newly added event handlers.
///
/// Every user-implemented handler body and custom `AppState` field is left
/// untouched.
#[cfg(not(target_arch = "wasm32"))]
pub fn sync_app_rs_scaffolding(
    dir: &Path,
    generated: &GeneratedProject,
) -> std::io::Result<AppRsSyncReport> {
    let app_path = dir.join("src/app.rs");
    if !app_path.is_file() {
        return Ok(AppRsSyncReport::default());
    }
    let mut existing = std::fs::read_to_string(&app_path)?;
    let mut report = AppRsSyncReport::default();

    for rep in &generated.repeater_scaffolds {
        if insert_missing_repeater_collection(&mut existing, rep) {
            report.added_repeaters.push(rep.field_name.clone());
        }
    }

    if !rust_source_defines_fn(&existing, "on_setup") {
        ensure_app_rs_setup_context_import(&mut existing);
        if !existing.ends_with('\n') {
            existing.push('\n');
        }
        existing.push('\n');
        existing.push_str(codegen::setup_hook_stub());
        report.added_setup_hook = true;
    }

    for (fn_name, stub) in &generated.handler_stubs {
        if !rust_source_defines_fn(&existing, fn_name) {
            if !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push('\n');
            existing.push_str(stub);
            report.added_handlers.push(fn_name.clone());
        } else if let Some(updated) = update_untouched_handler_stub(&existing, fn_name, stub) {
            existing = updated;
            report.updated_handler_stubs.push(fn_name.clone());
        }
    }

    if !report.is_empty() {
        std::fs::write(&app_path, existing)?;
    }
    Ok(report)
}

/// Appends stub definitions to an existing user-owned `src/app.rs` for any
/// generated handler functions that are not yet declared there.
///
/// Leaves all existing user code untouched and returns the names of the newly
/// appended functions.
#[cfg(not(target_arch = "wasm32"))]
pub fn append_missing_handler_stubs(
    dir: &Path,
    generated: &GeneratedProject,
) -> std::io::Result<Vec<String>> {
    let app_path = dir.join("src/app.rs");
    if !app_path.is_file() || generated.handler_stubs.is_empty() {
        return Ok(Vec::new());
    }
    let mut existing = std::fs::read_to_string(&app_path)?;
    let mut added = Vec::new();
    for (fn_name, stub) in &generated.handler_stubs {
        if !rust_source_defines_fn(&existing, fn_name) {
            if !existing.ends_with('\n') {
                existing.push('\n');
            }
            existing.push('\n');
            existing.push_str(stub);
            added.push(fn_name.clone());
        }
    }
    if !added.is_empty() {
        std::fs::write(&app_path, existing)?;
    }
    Ok(added)
}

/// Writes a complete, compilable Cargo crate into `dir`, creating `dir` and
/// `dir/src` if necessary.
///
/// Always overwrites `src/ui.rs` and `src/main.rs`. Writes `src/app.rs`,
/// `Cargo.toml`, `index.html`, and `.gitignore` **only** if absent so
/// user-written logic, dependencies, and web shell customizations are never
/// clobbered. Persists [`MANIFEST_FILENAME`] at the crate root and returns
/// per-file outcomes plus the diff against any prior manifest.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_to_dir(
    dir: &Path,
    generated: &GeneratedProject,
) -> std::io::Result<ExportWriteReport> {
    let src_dir = dir.join("src");
    std::fs::create_dir_all(&src_dir)?;

    let prev_manifest = read_manifest(dir);

    let mut generated_files: Vec<(&'static str, &str)> = vec![
        ("src/ui.rs", &generated.ui_rs),
        ("src/main.rs", &generated.main_rs),
        (THIRD_PARTY_NOTICES_REL_PATH, &generated.third_party_notices),
    ];
    if let Some((rel, content)) = &generated.theme_file {
        let rel_static = if rel == "src/theme.json" {
            "src/theme.json"
        } else {
            "src/theme.toml"
        };
        generated_files.push((rel_static, content.as_str()));
    }
    if let Some((rel, content)) = &generated.dark_theme_file {
        let rel_static = if rel == "src/theme_dark.json" {
            "src/theme_dark.json"
        } else {
            "src/theme_dark.toml"
        };
        generated_files.push((rel_static, content.as_str()));
    }
    if let Some((rel, content)) = &generated.hc_theme_file {
        let rel_static = if rel == "src/theme_hc.json" {
            "src/theme_hc.json"
        } else {
            "src/theme_hc.toml"
        };
        generated_files.push((rel_static, content.as_str()));
    }
    if let Some((rel, content)) = &generated.hc_dark_theme_file {
        let rel_static = if rel == "src/theme_hc_dark.json" {
            "src/theme_hc_dark.json"
        } else {
            "src/theme_hc_dark.toml"
        };
        generated_files.push((rel_static, content.as_str()));
    }
    let mut user_owned_files: Vec<(&'static str, &str)> = vec![
        ("src/app.rs", &generated.app_rs),
        ("Cargo.toml", &generated.cargo_toml),
        ("index.html", &generated.index_html),
        (".gitignore", &generated.gitignore),
    ];
    if let Some(ref slots_src) = generated.slots_rs {
        user_owned_files.insert(1, ("src/slots.rs", slots_src.as_str()));
    }

    let any_existed = generated_files
        .iter()
        .chain(user_owned_files.iter())
        .any(|(rel, _)| dir.join(rel).exists());
    let is_reexport = prev_manifest.is_some() || any_existed;

    let mut files = Vec::with_capacity(
        generated_files.len()
            + user_owned_files.len()
            + generated.assets.len()
            + generated.locale_files.len(),
    );

    for (rel, content) in generated_files {
        let path = dir.join(rel);
        let existed = path.exists();
        std::fs::write(&path, content)?;
        files.push(ExportFileOutcome {
            path: rel.to_string(),
            action: if existed {
                FileWriteAction::Overwritten
            } else {
                FileWriteAction::Created
            },
        });
    }

    for (rel, bytes) in &generated.assets {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existed = path.exists();
        std::fs::write(&path, bytes)?;
        files.push(ExportFileOutcome {
            path: rel.clone(),
            action: if existed {
                FileWriteAction::Overwritten
            } else {
                FileWriteAction::Created
            },
        });
    }

    for (rel, content) in user_owned_files {
        let path = dir.join(rel);
        let action = if path.exists() {
            FileWriteAction::Preserved
        } else {
            std::fs::write(&path, content)?;
            FileWriteAction::Created
        };
        files.push(ExportFileOutcome {
            path: rel.to_string(),
            action,
        });
    }

    for (rel, content) in &generated.locale_files {
        let path = dir.join(rel);
        let action = if path.exists() {
            FileWriteAction::Preserved
        } else {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
            FileWriteAction::Created
        };
        files.push(ExportFileOutcome {
            path: rel.clone(),
            action,
        });
    }

    let manifest_json =
        serde_json::to_string_pretty(&generated.manifest).map_err(std::io::Error::other)?;
    std::fs::write(dir.join(MANIFEST_FILENAME), manifest_json)?;

    let changes = prev_manifest
        .as_ref()
        .map(|prev| diff(prev, &generated.manifest))
        .unwrap_or_default();

    Ok(ExportWriteReport {
        output_dir: dir.to_path_buf(),
        files,
        is_reexport,
        changes,
    })
}

/// The generated files for one exported Cargo crate, plus the manifest
/// describing what was generated (persist it to drive re-export diffing via
/// [`diff`]).
#[derive(Debug, Clone)]
pub struct GeneratedProject {
    /// Sanitized kebab-case Cargo package and binary name.
    pub crate_name: String,
    /// `Cargo.toml` — write only if absent (user-owned).
    pub cargo_toml: String,
    /// `index.html` — Trunk web shell; write only if absent (user-owned).
    pub index_html: String,
    /// `.gitignore` — write only if absent (user-owned).
    pub gitignore: String,
    /// `src/ui.rs` — always safe to overwrite.
    pub ui_rs: String,
    /// `src/app.rs` — write only if absent (user-owned).
    pub app_rs: String,
    /// Per-handler `(fn_name, stub_source)` pairs matching `app_rs`, used to
    /// append or sync untouched stubs when shipping over an existing `src/app.rs`.
    pub handler_stubs: Vec<(String, String)>,
    /// Repeater collections inferred for `AppState`, used to insert newly added
    /// collections when shipping over an existing `src/app.rs`.
    pub(crate) repeater_scaffolds: Vec<idents::RepeaterCollectionScaffold>,
    /// `src/slots.rs` — user-owned custom widget slot stubs (§1.12); write only if absent.
    pub slots_rs: Option<String>,
    /// `src/main.rs` — regenerated glue.
    pub main_rs: String,
    /// Optional bundled custom theme file (`("src/theme.toml", ...)` or
    /// `("src/theme.json", ...)`), overwritten on every export when present.
    pub theme_file: Option<(String, String)>,
    /// Optional paired dark companion theme file (`("src/theme_dark.toml", ...)`
    /// or `("src/theme_dark.json", ...)`), overwritten on every export when present.
    pub dark_theme_file: Option<(String, String)>,
    /// Optional bundled custom high-contrast theme file (`("src/theme_hc.toml", ...)`
    /// or `("src/theme_hc.json", ...)`), overwritten on every export when present.
    pub hc_theme_file: Option<(String, String)>,
    /// Optional paired dark custom high-contrast companion file
    /// (`("src/theme_hc_dark.toml", ...)` or `("src/theme_hc_dark.json", ...)`).
    pub hc_dark_theme_file: Option<(String, String)>,
    /// Bundled Fluent locale files (`("locales/<tag>.ftl", content)`),
    /// scaffolded once (preserved on re-export so translator edits are kept).
    pub locale_files: Vec<(String, String)>,
    /// Deduplicated embedded asset files (`("assets/...", bytes)`), written to
    /// `<export_dir>/assets/` alongside the generated crate (§2.3).
    pub assets: Vec<(String, Vec<u8>)>,
    /// `THIRD_PARTY_NOTICES.md` at the crate root covering the embedded Inter
    /// font (SIL OFL 1.1) plus any exported bundled `lucide:*` / `material:*`
    /// SVG icons; overwritten on every export.
    pub third_party_notices: String,
    /// Minimal sorted `lumina-ui` feature set required by this exported crate.
    pub required_ui_features: Vec<&'static str>,
    /// The manifest snapshot for this export.
    pub manifest: ExportManifest,
}

/// Why an export could not be generated. All variants are reported to the user
/// before any file is written; none leaves partial output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The project has no screens, so there is no start screen or route enum.
    NoScreens,
    /// Two screens share a display name. Names must be unique — navigation
    /// targets screens by name, and distinct routes need distinct identities.
    DuplicateScreenName(String),
    /// A `NavigateTo` event targets a screen that does not exist. The builder's
    /// lint pass ([`Project::broken_nav_refs`]) surfaces the complete set before
    /// export; this is the export-time guard against emitting a dangling route.
    ///
    /// [`Project::broken_nav_refs`]: crate::description::Project::broken_nav_refs
    BrokenNavRef {
        /// The screen containing the broken reference.
        source_screen: String,
        /// The event name (e.g. `on_click`).
        event_name: String,
        /// The target screen name that does not exist.
        target_screen: String,
    },
    /// A named event could not be matched to a generated handler function.
    /// Indicates an internal inconsistency between identifier collection and
    /// emission; should be unreachable.
    UnresolvedHandler {
        /// The screen containing the event.
        source_screen: String,
        /// The event binding (e.g. `on_click`).
        event_name: String,
        /// The event name that was not registered as a handler.
        action_name: String,
    },
    /// A widget carries an event its lumina-ui builder has nowhere to attach —
    /// an `on_submit` on a text area, say. Emitting the widget without the
    /// binding would drop behaviour the design asked for, so the export stops
    /// and names it. The inspector only offers events that lower, so this
    /// reports a design saved before that list was corrected.
    UnsupportedEvent {
        /// The screen containing the event.
        source_screen: String,
        /// The event binding (e.g. `on_submit`).
        event_name: String,
        /// The widget type that cannot carry it.
        widget: String,
    },
    /// A project keyboard shortcut names a key that does not map to a
    /// `lumina::Key` variant (§1.19).
    UnknownShortcutKey {
        /// The unrecognized key string from the project file.
        key: String,
        /// The event name the shortcut targets.
        event: String,
    },
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::NoScreens => write!(f, "the project has no screens to export"),
            ExportError::DuplicateScreenName(name) => write!(
                f,
                "duplicate screen name {name:?}: screen names must be unique to generate distinct routes"
            ),
            ExportError::BrokenNavRef {
                source_screen,
                event_name,
                target_screen,
            } => write!(
                f,
                "screen {source_screen:?} ({event_name}) navigates to {target_screen:?}, which does not exist"
            ),
            ExportError::UnresolvedHandler {
                source_screen,
                event_name,
                action_name,
            } => write!(
                f,
                "screen {source_screen:?} ({event_name}) references event {action_name:?}, which has no handler"
            ),
            ExportError::UnsupportedEvent {
                source_screen,
                event_name,
                widget,
            } => {
                let article = if matches!(
                    widget.as_bytes().first().map(u8::to_ascii_lowercase),
                    Some(b'a' | b'e' | b'i' | b'o' | b'u')
                ) {
                    "an"
                } else {
                    "a"
                };
                write!(
                    f,
                    "screen {source_screen:?}: {article} {widget} has no {event_name} to attach to; remove the binding or move it to a widget that does"
                )
            }
            ExportError::UnknownShortcutKey { key, event } => write!(
                f,
                "keyboard shortcut for event {event:?} uses unrecognized key {key:?}"
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// Generates the source files for `project`.
///
/// Validates up front (non-empty, unique screen names), resolves identifiers and
/// events (failing on a broken navigation reference), then emits the three
/// files. The returned [`GeneratedProject::app_rs`] is the *first-export*
/// scaffold; callers must not overwrite an existing user-owned `app.rs` — diff
/// the returned [`GeneratedProject::manifest`] against the stored one and report
/// changes instead (see [`diff`]).
pub fn generate(project: &Project) -> Result<GeneratedProject, ExportError> {
    generate_with_assets(
        project,
        #[cfg(not(target_arch = "wasm32"))]
        None,
    )
}

/// Generates a standalone Cargo crate, resolving project-relative image files
/// and custom SVG icon folders against `project_dir` and bundling all
/// deduplicated assets under `assets/` (§2.3).
pub fn generate_with_assets(
    project: &Project,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&Path>,
) -> Result<GeneratedProject, ExportError> {
    #[cfg(not(target_arch = "wasm32"))]
    let custom_widgets = project_dir
        .map(crate::custom_widgets::CustomWidgetRegistry::load_from_project_dir)
        .unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let custom_widgets = crate::custom_widgets::CustomWidgetRegistry::new();

    generate_with_custom_widgets(
        project,
        &custom_widgets,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    )
}

/// Generates a standalone Cargo crate using an explicit [`CustomWidgetRegistry`]
/// for manifested custom widgets and slots (§1.12).
pub fn generate_with_custom_widgets(
    project: &Project,
    custom_widgets: &crate::custom_widgets::CustomWidgetRegistry,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&Path>,
) -> Result<GeneratedProject, ExportError> {
    if project.screens.is_empty() {
        return Err(ExportError::NoScreens);
    }

    let mut seen = std::collections::HashSet::new();
    for screen in &project.screens {
        if !seen.insert(screen.name.as_str()) {
            return Err(ExportError::DuplicateScreenName(screen.name.clone()));
        }
    }

    let idents = IdentMap::build_with_custom_widgets(project, custom_widgets);
    let files = codegen::render(
        project,
        &idents,
        custom_widgets,
        #[cfg(not(target_arch = "wasm32"))]
        project_dir,
    )?;
    let manifest = ExportManifest::from_project(
        project,
        &idents,
        files.has_ui_state,
        &files.node_state_fields,
    );

    let third_party_notices = notices::render_third_party_notices(&files.assets);

    Ok(GeneratedProject {
        crate_name: files.crate_name,
        cargo_toml: files.cargo_toml,
        index_html: files.index_html,
        gitignore: files.gitignore,
        ui_rs: files.ui_rs,
        app_rs: files.app_rs,
        handler_stubs: files.handler_stubs,
        repeater_scaffolds: files.repeater_scaffolds,
        slots_rs: files.slots_rs,
        main_rs: files.main_rs,
        theme_file: files.theme_file,
        dark_theme_file: files.dark_theme_file,
        hc_theme_file: files.hc_theme_file,
        hc_dark_theme_file: files.hc_dark_theme_file,
        locale_files: files.locale_files,
        assets: files.assets,
        third_party_notices,
        required_ui_features: files.required_ui_features,
        manifest,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::description::{
        AlignItems, BadgeVariant, ButtonVariant, ColorValue, Dimension, Edges, EventAction,
        FontWeight, JustifyContent, NavMode, NodeStyle, Screen, TableColumnDef, TextTier, Widget,
        WidgetNode,
    };
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A button node carrying a single event binding.
    fn button(event: &str, action: EventAction) -> WidgetNode {
        let mut node = WidgetNode::new(Widget::Button {
            text: "x".to_string(),
            variant: Default::default(),
            icon: None,
        });
        node.events.insert(event.to_string(), action);
        node
    }

    fn screen_with(name: &str, start: bool, children: Vec<WidgetNode>) -> Screen {
        let mut s = if start {
            Screen::start(name)
        } else {
            Screen::new(name)
        };
        s.root.children = children;
        s
    }

    /// A node with no name, style, or events.
    fn node(widget: Widget) -> WidgetNode {
        WidgetNode::new(widget)
    }

    /// A node the designer named — the name its `UiState` field is built from.
    fn named(name: &str, widget: Widget) -> WidgetNode {
        let mut n = WidgetNode::new(widget);
        n.name = Some(name.to_string());
        n
    }

    /// A node carrying one wired event.
    fn wired(mut n: WidgetNode, event: &str, action: EventAction) -> WidgetNode {
        n.events.insert(event.to_string(), action);
        n
    }

    /// A container node with children.
    fn parent(mut n: WidgetNode, children: Vec<WidgetNode>) -> WidgetNode {
        n.children = children;
        n
    }

    /// A node whose text names a ramp tier.
    fn tiered(mut n: WidgetNode, tier: TextTier) -> WidgetNode {
        n.style.text_tier = Some(tier);
        n
    }

    /// Three screens covering every `Widget` variant, every `NodeStyle` field,
    /// the type ramp on both a label and a control, every `NavMode`, and two
    /// named events. The goldens this produces are compiled by the ordinary
    /// build, so the whole emitter is checked against the real lumina-ui.
    fn fixture_project() -> Project {
        use crate::description::{DrawerEdgeKind, ScreenPresentation, SheetDetent};

        let mut project = Project::new("Demo App");
        let filter_sheet = Screen::new_overlay(
            "FilterSheet",
            ScreenPresentation::Sheet {
                detent: Some(SheetDetent::Fraction(0.6)),
                grabber: true,
            },
        );
        let mut quick_modal = Screen::new_overlay("QuickModal", ScreenPresentation::modal());
        quick_modal.dismiss_on_backdrop = Some(false);
        let nav_drawer = Screen::new_overlay(
            "NavDrawer",
            ScreenPresentation::drawer(DrawerEdgeKind::Leading, 280.0),
        );
        project.screens = vec![
            screen_with("Home", true, home_children()),
            screen_with("Settings", false, settings_children()),
            screen_with("Profile", false, profile_children()),
            filter_sheet,
            quick_modal,
            nav_drawer,
        ];
        project
    }

    /// Layout, display, styling, and typography.
    fn home_children() -> Vec<WidgetNode> {
        let mut title = tiered(
            named(
                "Title",
                Widget::Label {
                    text: "Demo App".to_string(),
                },
            ),
            TextTier::Title,
        );
        title.style.text_color = Some(ColorValue::hex("#1A1A1A"));
        title.style.font_weight = Some(FontWeight::Bold);

        let mut lead = tiered(
            node(Widget::Label {
                text: "A tour of \u{201c}every\u{201d} widget.".to_string(),
            }),
            TextTier::Body,
        );
        lead.style.font_size = Some(15.0);

        // Every `NodeStyle` field at once, on a container.
        let mut card = parent(
            node(Widget::Panel { glass: Some(12.0) }),
            vec![
                node(Widget::Badge {
                    text: "New".to_string(),
                    variant: BadgeVariant::Success,
                }),
                tiered(
                    node(Widget::Chip {
                        text: "Filter".to_string(),
                        selected: true,
                    }),
                    TextTier::Footnote,
                ),
                node(Widget::ProgressBar {
                    value: 0.4,
                    label: Some("Syncing".to_string()),
                    indeterminate: false,
                }),
                node(Widget::Spinner {
                    size: Some(20.0),
                    label: None,
                }),
            ],
        );
        card.style = NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Px(180.0)),
            min_width: Some(Dimension::Px(240.0)),
            min_height: Some(Dimension::Auto),
            max_width: Some(Dimension::Px(640.0)),
            max_height: Some(Dimension::Percent(80.0)),
            padding: Some(Edges::Uniform(16.0)),
            margin: Some(Edges::Individual {
                top: 0.0,
                right: 8.0,
                bottom: 12.0,
                left: 8.0,
            }),
            flex_grow: Some(1.0),
            flex_shrink: Some(0.0),
            background: Some(ColorValue::hex("#F5F5F7")),
            corner_radius: Some(10.0),
            border_width: Some(Edges::Uniform(1.0)),
            border_color: Some(ColorValue::hex("#D0D0D8").into()),
            opacity: Some(0.95),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::SpaceBetween),
            ..NodeStyle::default()
        };

        // A gap the scale has no step for, and a border colour left to the
        // fallback because the design names a token the theme still owns.
        let mut row = parent(
            node(Widget::HStack { gap: Some(13.0) }),
            vec![
                node(Widget::Icon {
                    name: "save".to_string(),
                    size: Some(18.0),
                    color: Some(ColorValue::hex("#3B82F6")),
                }),
                node(Widget::RichLabel {
                    text: "Formatted text".to_string(),
                }),
                node(Widget::Spacer {
                    min_size: Some(24.0),
                }),
                node(Widget::Divider {
                    vertical: true,
                    thickness: Some(2.0),
                    color: None,
                }),
            ],
        );
        row.style.border_width = Some(Edges::Uniform(1.0));
        row.style.border_color = Some(ColorValue::token("surface-border").into());

        // A container marked disabled has no disabled state of its own, so it
        // dims and goes inert.
        let mut muted = parent(
            node(Widget::ZStack),
            vec![node(Widget::Label {
                text: "Layered".to_string(),
            })],
        );
        muted.style.disabled = Some(true);

        let mut hidden = node(Widget::Label {
            text: "Never exported".to_string(),
        });
        hidden.hidden = true;

        vec![
            title,
            lead,
            card,
            row,
            muted,
            hidden,
            node(Widget::Divider {
                vertical: false,
                thickness: None,
                color: Some(ColorValue::hex("#E0E0E080")),
            }),
            wired(
                button("on_click", EventAction::navigate_to("Settings")),
                "on_click",
                EventAction::navigate_to("Settings"),
            ),
            button("on_click", EventAction::handler("Saved")),
        ]
    }

    /// Every widget that holds a value, so every `UiState` field type appears.
    fn settings_children() -> Vec<WidgetNode> {
        let mut disabled_field = named(
            "Api Key",
            Widget::TextInput {
                placeholder: "sk-\u{2026}".to_string(),
                value: String::new(),
                spellcheck: false,
                password: false,
                reveal_toggle: false,
                clearable: false,
                leading_icon: None,
            },
        );
        disabled_field.style.disabled = Some(true);

        vec![
            wired(
                named(
                    "Notifications",
                    Widget::Checkbox {
                        label: "Email me".to_string(),
                        checked: true,
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            node(Widget::Checkbox {
                label: "Also SMS".to_string(),
                checked: false,
            }),
            wired(
                named(
                    "Dark Mode",
                    Widget::Toggle {
                        label: "Dark mode".to_string(),
                        on: false,
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            named(
                "Size",
                Widget::RadioGroup {
                    options: vec![
                        "Small".to_string(),
                        "Medium".to_string(),
                        "Large".to_string(),
                    ],
                    selected: 1,
                },
            ),
            named(
                "Range",
                Widget::SegmentedControl {
                    options: vec!["Day".to_string(), "Week".to_string(), "Month".to_string()],
                    selected: 1,
                    full_width: true,
                    label: Some("Time range".to_string()),
                    option_icons: Vec::new(),
                    icon_only: false,
                },
            ),
            wired(
                named(
                    "Volume",
                    Widget::Slider {
                        min: 0.0,
                        max: 11.0,
                        value: 7.5,
                        step: Some(0.5),
                    },
                ),
                "on_change",
                EventAction::handler("Saved"),
            ),
            wired(
                named(
                    "Search",
                    Widget::TextInput {
                        placeholder: "Search".to_string(),
                        value: "draft".to_string(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: false,
                        leading_icon: None,
                    },
                )
                .with_tooltip(crate::description::TooltipConfig {
                    text: "Filter settings".to_string(),
                    shortcut: Some("/".to_string()),
                    placement: crate::description::TooltipPlacement::Above,
                })
                .with_validation(vec![
                    crate::description::ValidationRule::new(
                        crate::description::ValidationType::Required,
                        "Query is required",
                    ),
                    crate::description::ValidationRule::new(
                        crate::description::ValidationType::MinLength { min: 2 },
                        "At least 2 characters",
                    ),
                ]),
                "on_submit",
                EventAction::handler("Saved"),
            ),
            disabled_field,
            named(
                "Notes",
                Widget::TextArea {
                    placeholder: "Anything else?".to_string(),
                    value: String::new(),
                    rows: Some(4),
                    spellcheck: false,
                },
            )
            .with_validation(vec![crate::description::ValidationRule::new(
                crate::description::ValidationType::MaxLength { max: 200 },
                "Keep notes concise",
            )])
            .with_validation_trigger(crate::description::ValidationTrigger::OnChange),
            named(
                "Retries",
                Widget::NumberInput {
                    value: 3.0,
                    min: Some(0.0),
                    max: Some(10.0),
                    step: Some(1.0),
                    precision: Some(0),
                },
            )
            .with_validation(vec![crate::description::ValidationRule::new(
                crate::description::ValidationType::Range {
                    min: 0.0,
                    max: 10.0,
                },
                "Must be 0 to 10",
            )])
            .with_validation_trigger(crate::description::ValidationTrigger::OnSubmit),
            named("Accent", Widget::ColorPicker),
            wired(
                named(
                    "Region",
                    Widget::Select {
                        options: vec!["EU".to_string(), "US".to_string()],
                        selected: Some(0),
                        placeholder: "Pick one".to_string(),
                    },
                )
                .with_tooltip(crate::description::TooltipConfig {
                    text: "Hosting region".to_string(),
                    shortcut: None,
                    placement: crate::description::TooltipPlacement::Below,
                })
                .with_validation(vec![crate::description::ValidationRule::new(
                    crate::description::ValidationType::Required,
                    "Choose a region",
                )]),
                "on_change",
                EventAction::handler("Saved"),
            ),
            named(
                "Section",
                Widget::Tabs {
                    labels: vec!["General".to_string(), "Advanced".to_string()],
                    active: 0,
                },
            ),
            button(
                "on_click",
                EventAction::navigate_to_with_mode("Profile", NavMode::Replace),
            ),
            button(
                "on_click",
                EventAction::navigate_to_with_mode("Home", NavMode::Reset),
            ),
            button("on_click", EventAction::navigate_back()),
            button("on_click", EventAction::present_overlay("FilterSheet")),
            button("on_click", EventAction::present_overlay("QuickModal")),
            button("on_click", EventAction::present_overlay("NavDrawer")),
        ]
    }

    /// Data, navigation, chrome, containers, and the widgets that have no
    /// crate-side form yet.
    fn profile_children() -> Vec<WidgetNode> {
        let mut heading = tiered(
            node(Widget::Button {
                text: "Sign out".to_string(),
                variant: ButtonVariant::Danger,
                icon: None,
            }),
            TextTier::Control,
        );
        heading.style.disabled = Some(true);

        let activity_card = parent(
            named("Activity Card", Widget::Panel { glass: None }),
            vec![node(Widget::Label {
                text: "All caught up".to_string(),
            })],
        )
        .with_state(
            "loading",
            parent(
                named("Activity Card", Widget::Panel { glass: None }),
                vec![node(Widget::Spinner {
                    label: Some("Loading activity...".to_string()),
                    size: None,
                })],
            ),
        )
        .with_state(
            "error",
            parent(
                named("Activity Card", Widget::Panel { glass: None }),
                vec![
                    node(Widget::Label {
                        text: "Failed to load activity".to_string(),
                    }),
                    wired(
                        node(Widget::Button {
                            text: "Retry".to_string(),
                            variant: ButtonVariant::Secondary,
                            icon: None,
                        }),
                        "on_click",
                        EventAction::handler("RetryLoad"),
                    ),
                ],
            ),
        );

        vec![
            node(Widget::Breadcrumb {
                segments: vec!["Home".to_string(), "Profile".to_string()],
                separator: Some("/".to_string()),
            }),
            node(Widget::MenuBar {
                labels: vec!["File".to_string(), "Edit".to_string()],
            }),
            parent(
                node(Widget::Toolbar),
                vec![wired(
                    node(Widget::IconButton {
                        icon: "\u{2699}".to_string(),
                        label: "Settings".to_string(),
                        size: Some(16.0),
                    }),
                    "on_click",
                    EventAction::navigate_to("Settings"),
                )],
            ),
            wired(
                node(Widget::Menu {
                    items: vec!["Rename".to_string(), "Delete".to_string()],
                    item_icons: Vec::new(),
                }),
                "on_select",
                EventAction::handler("LoggedOut"),
            ),
            wired(
                node(Widget::Table {
                    columns: vec![
                        TableColumnDef::new("Name", 160.0),
                        TableColumnDef::new("Size", 80.0),
                    ],
                    row_count: 3,
                    striped: false,
                }),
                "on_select",
                EventAction::handler("LoggedOut"),
            ),
            node(Widget::TreeView {
                items: vec!["Documents".to_string(), "Pictures".to_string()],
                item_icons: Vec::new(),
            }),
            named(
                "Recent",
                Widget::ListView {
                    items: vec!["Report".to_string(), "Invoice".to_string()],
                },
            ),
            parent(
                named("Body", Widget::ScrollView),
                vec![node(Widget::Label {
                    text: "Scrolls".to_string(),
                })],
            ),
            parent(
                node(Widget::SplitView {
                    ratio: 0.35,
                    vertical: false,
                }),
                vec![
                    node(Widget::Label {
                        text: "Sidebar".to_string(),
                    }),
                    node(Widget::Label {
                        text: "Detail".to_string(),
                    }),
                ],
            ),
            node(Widget::Image {
                source: "assets/avatar.png".to_string(),
                fit: None,
                alt: "Profile photo".to_string(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }),
            node(Widget::Custom {
                type_name: "SparkLine".to_string(),
                properties: Default::default(),
            }),
            parent(
                node(Widget::StatusBar),
                vec![node(Widget::Label {
                    text: "Ready".to_string(),
                })],
            ),
            activity_card,
            heading,
            button("on_click", EventAction::handler("LoggedOut")),
        ]
    }

    /// A single screen with no events — covers the no-handler path, the
    /// `_state` parameter, and the no-event screen body.
    fn minimal_project() -> Project {
        let mut project = Project::new("Minimal");
        project.screens = vec![Screen::start("Main")];
        project
    }

    // ── Validation ──────────────────────────────────────────────────────────

    #[test]
    fn empty_project_errors() {
        let mut project = Project::new("Empty");
        project.screens.clear();
        assert_eq!(generate(&project).unwrap_err(), ExportError::NoScreens);
    }

    #[test]
    fn duplicate_screen_names_error() {
        let mut project = Project::new("Dup");
        project.screens = vec![Screen::new("Home"), Screen::new("Home")];
        assert_eq!(
            generate(&project).unwrap_err(),
            ExportError::DuplicateScreenName("Home".to_string())
        );
    }

    #[test]
    fn broken_nav_ref_errors() {
        let mut project = Project::new("Broken");
        project.screens = vec![screen_with(
            "Home",
            true,
            vec![button("on_click", EventAction::navigate_to("Ghost"))],
        )];
        let err = generate(&project).unwrap_err();
        assert_eq!(
            err,
            ExportError::BrokenNavRef {
                source_screen: "Home".to_string(),
                event_name: "on_click".to_string(),
                target_screen: "Ghost".to_string(),
            }
        );
    }

    #[test]
    fn manifest_reflects_screens_and_events() {
        let generated = generate(&fixture_project()).unwrap();
        assert_eq!(
            generated.manifest.screens,
            vec![
                "Home",
                "Settings",
                "Profile",
                "FilterSheet",
                "QuickModal",
                "NavDrawer"
            ]
        );
        assert_eq!(generated.manifest.start_screen, Some("Home".to_string()));
        assert_eq!(
            generated.manifest.events,
            vec![
                ExportEvent {
                    name: "Saved".to_string(),
                    handler_fn: "saved".to_string(),
                },
                ExportEvent {
                    name: "LoggedOut".to_string(),
                    handler_fn: "logged_out".to_string(),
                },
                ExportEvent {
                    name: "RetryLoad".to_string(),
                    handler_fn: "retry_load".to_string(),
                },
            ]
        );
    }

    // ── Golden files ──────────────────────────────────────────────────────────

    /// The goldens live under `examples/` as two real example crates, so
    /// `cargo check --all-targets` compiles the generator's own output against
    /// lumina-ui on every build, sharing the workspace's artifacts. Together
    /// with the equality asserted here, that is what proves a generated
    /// project still compiles: output matches the golden, and the golden
    /// builds.
    fn golden_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(name)
    }

    /// Asserts `actual` matches the committed golden, or rewrites it when run
    /// with `BLESS=1` (then inspect the diff before committing).
    fn check_golden(name: &str, actual: &str) {
        let path = golden_path(name);
        if std::env::var("BLESS").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, actual).unwrap();
            return;
        }
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("missing golden {name}: {e}; run tests with BLESS=1"));
        assert_eq!(
            actual, expected,
            "golden mismatch for {name}; re-run with BLESS=1 to update"
        );
    }

    fn check_golden_bytes(name: &str, actual: &[u8]) {
        let path = golden_path(name);
        if std::env::var("BLESS").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, actual).unwrap();
            return;
        }
        let expected = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("missing golden asset {name}: {e}; run tests with BLESS=1"));
        assert_eq!(
            actual,
            expected.as_slice(),
            "golden asset mismatch for {name}; re-run with BLESS=1 to update"
        );
    }

    #[test]
    fn golden_fixture() {
        let generated = generate(&fixture_project()).unwrap();
        check_golden("export_fixture/src/ui.rs", &generated.ui_rs);
        check_golden("export_fixture/src/app.rs", &generated.app_rs);
        if let Some(ref slots_src) = generated.slots_rs {
            check_golden("export_fixture/src/slots.rs", slots_src);
        }
        check_golden("export_fixture/src/main.rs", &generated.main_rs);
        for (rel, bytes) in &generated.assets {
            check_golden_bytes(&format!("export_fixture/{rel}"), bytes);
        }
        // Non-Rust goldens carry a `.golden` suffix so Cargo does not treat
        // `examples/export_fixture/` as a nested package and skip compiling
        // the example target during `cargo check --all-targets`.
        check_golden("export_fixture/Cargo.toml.golden", &generated.cargo_toml);
        check_golden("export_fixture/index.html.golden", &generated.index_html);
        check_golden("export_fixture/gitignore.golden", &generated.gitignore);
        check_golden(
            "export_fixture/THIRD_PARTY_NOTICES.md",
            &generated.third_party_notices,
        );
    }

    #[test]
    fn golden_minimal() {
        let generated = generate(&minimal_project()).unwrap();
        check_golden("export_minimal/ui.rs", &generated.ui_rs);
        check_golden("export_minimal/app.rs", &generated.app_rs);
        check_golden("export_minimal/main.rs", &generated.main_rs);
        check_golden("export_minimal/Cargo.toml.golden", &generated.cargo_toml);
        check_golden("export_minimal/index.html.golden", &generated.index_html);
        check_golden("export_minimal/gitignore.golden", &generated.gitignore);
        check_golden(
            "export_minimal/THIRD_PARTY_NOTICES.md",
            &generated.third_party_notices,
        );
    }

    // ── Formatting ──────────────────────────────────────────────────────────

    /// Runs `rustfmt` over `src`, returning the formatted text, or `None` if
    /// `rustfmt` is unavailable or errored (so the test can skip rather than
    /// fail on a machine without the component).
    fn rustfmt(src: &str) -> Option<String> {
        use std::io::Write;
        use std::process::Stdio;

        let mut child = Command::new("rustfmt")
            .args(["--edition", "2024", "--emit", "stdout"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        {
            let mut stdin = child.stdin.take()?;
            stdin.write_all(src.as_bytes()).ok()?;
        }
        let output = child.wait_with_output().ok()?;
        if !output.status.success() {
            return None;
        }
        String::from_utf8(output.stdout).ok()
    }

    #[test]
    fn generated_code_is_rustfmt_clean() {
        for project in [fixture_project(), minimal_project()] {
            let generated = generate(&project).unwrap();
            let mut sources: Vec<(&str, &str)> = vec![
                ("ui.rs", &generated.ui_rs),
                ("app.rs", &generated.app_rs),
                ("main.rs", &generated.main_rs),
            ];
            if let Some(ref slots_src) = generated.slots_rs {
                sources.push(("slots.rs", slots_src.as_str()));
            }
            for (name, src) in sources {
                let Some(formatted) = rustfmt(src) else {
                    eprintln!("skipping rustfmt check: rustfmt unavailable");
                    return;
                };
                assert_eq!(
                    src, &formatted,
                    "{name} is not rustfmt-clean; the emitter must match rustfmt's output"
                );
            }
        }

        // Every AppTheme variant's emitted main.rs must also stay rustfmt-clean.
        for theme in crate::description::AppTheme::ALL {
            let mut project = minimal_project();
            project.app_theme = theme.clone();
            let generated = generate(&project).unwrap();
            let Some(formatted) = rustfmt(&generated.main_rs) else {
                return;
            };
            assert_eq!(
                &generated.main_rs,
                &formatted,
                "main.rs for {} is not rustfmt-clean",
                theme.name()
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn write_to_dir_creates_crate_and_preserves_user_owned_files_on_reexport() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-export-crate-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        // First export: writes full crate layout and manifest.
        let mut project = minimal_project();
        let first_gen = generate(&project).unwrap();
        let first_report = write_to_dir(&dir, &first_gen).unwrap();
        assert!(!first_report.is_reexport);
        assert!(first_report.changes.is_empty());
        for rel in [
            "src/ui.rs",
            "src/main.rs",
            "src/app.rs",
            "Cargo.toml",
            "index.html",
            ".gitignore",
        ] {
            assert_eq!(
                first_report.action_for(rel),
                Some(FileWriteAction::Created),
                "{rel} should be created on first export"
            );
            assert!(dir.join(rel).exists(), "{rel} missing on disk");
        }
        assert!(dir.join(MANIFEST_FILENAME).exists());
        assert!(first_report.preserved_paths().is_empty());

        // Simulate user edits to every user-owned file.
        let custom_app = "// user-owned handler code\n";
        let custom_cargo = "# user-edited Cargo.toml\n";
        let custom_html = "<!-- custom shell -->\n";
        let custom_ignore = "/target\n/dist\n/.env\n";
        std::fs::write(dir.join("src/app.rs"), custom_app).unwrap();
        std::fs::write(dir.join("Cargo.toml"), custom_cargo).unwrap();
        std::fs::write(dir.join("index.html"), custom_html).unwrap();
        std::fs::write(dir.join(".gitignore"), custom_ignore).unwrap();

        // Add a new screen and named event, then re-export.
        let mut second_screen = Screen::new("Settings");
        second_screen
            .root
            .children
            .push(button("on_click", EventAction::handler("save_prefs")));
        project.screens.push(second_screen);

        let second_gen = generate(&project).unwrap();
        let second_report = write_to_dir(&dir, &second_gen).unwrap();
        assert!(second_report.is_reexport);
        assert_eq!(
            second_report.action_for("src/ui.rs"),
            Some(FileWriteAction::Overwritten)
        );
        assert_eq!(
            second_report.action_for("src/main.rs"),
            Some(FileWriteAction::Overwritten)
        );
        for (rel, expected) in [
            ("src/app.rs", custom_app),
            ("Cargo.toml", custom_cargo),
            ("index.html", custom_html),
            (".gitignore", custom_ignore),
        ] {
            assert_eq!(
                second_report.action_for(rel),
                Some(FileWriteAction::Preserved),
                "{rel} must not be overwritten"
            );
            assert_eq!(std::fs::read_to_string(dir.join(rel)).unwrap(), expected);
        }
        assert_eq!(
            std::fs::read_to_string(dir.join("src/ui.rs")).unwrap(),
            second_gen.ui_rs
        );
        assert!(
            second_report
                .changes
                .contains(&ExportChange::ScreenAdded("Settings".to_string()))
        );
        assert!(second_report.changes.iter().any(|c| matches!(
            c,
            ExportChange::EventAdded { name, .. } if name == "save_prefs"
        )));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn append_missing_handler_stubs_preserves_user_code_and_appends_new_handlers() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-append-stubs-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let mut project = minimal_project();
        project.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("save_item")));
        let first_gen = generate(&project).unwrap();
        write_to_dir(&dir, &first_gen).unwrap();

        // Customize an existing handler body in src/app.rs.
        let app_path = dir.join("src/app.rs");
        let customized = std::fs::read_to_string(&app_path)
            .unwrap()
            .replace("// TODO: handle save_item", "let _custom_user_logic = 42;");
        std::fs::write(&app_path, &customized).unwrap();

        // Add two new handlers (including one whose name is a prefix of save_item).
        project.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("save")));
        project.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("delete_item")));
        let second_gen = generate(&project).unwrap();
        write_to_dir(&dir, &second_gen).unwrap();

        // write_to_dir itself preserved user-owned src/app.rs untouched.
        assert_eq!(std::fs::read_to_string(&app_path).unwrap(), customized);

        // append_missing_handler_stubs appends only the missing handlers while
        // keeping every byte of user code intact.
        let added = append_missing_handler_stubs(&dir, &second_gen).unwrap();
        assert_eq!(added, vec!["save".to_string(), "delete_item".to_string()]);
        let updated = std::fs::read_to_string(&app_path).unwrap();
        assert!(updated.contains("let _custom_user_logic = 42;"));
        assert!(updated.contains("pub fn save(_state: &AppState)"));
        assert!(updated.contains("pub fn delete_item(_state: &AppState)"));
        assert_eq!(
            updated.matches("pub fn save_item(").count(),
            1,
            "existing handler must not be duplicated"
        );

        // Running a second time is a no-op.
        assert!(
            append_missing_handler_stubs(&dir, &second_gen)
                .unwrap()
                .is_empty()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sync_app_rs_scaffolding_inserts_repeaters_and_updates_untouched_stubs_safely() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-sync-app-rs-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();

        // Start from a minimal exported crate with a 0-arg handler (`toggle_task`)
        // and a user-implemented handler (`create_task`).
        let mut initial = minimal_project();
        initial.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("toggle_task")));
        initial.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("create_task")));
        let initial_gen = generate(&initial).unwrap();
        write_to_dir(&dir, &initial_gen).unwrap();

        let app_path = dir.join("src/app.rs");
        let customized = std::fs::read_to_string(&app_path)
            .unwrap()
            .replace("// TODO: handle create_task", "let _user_kept = 99;");
        std::fs::write(&app_path, &customized).unwrap();

        // Now add a repeater (`state.notes`) and give `toggle_task` an item arg,
        // plus add a brand-new handler (`archive_note`).
        let mut note_row = node(Widget::Label {
            text: "Note".to_string(),
        });
        note_row
            .bindings
            .insert("text".to_string(), "note.body".to_string());
        let mut toggle_btn = node(Widget::Button {
            text: "Toggle".to_string(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        toggle_btn.events.insert(
            "on_click".to_string(),
            EventAction::handler_with_args("toggle_task", vec!["note.id".to_string()]),
        );
        let mut notes_list = parent(
            node(Widget::VStack { gap: Some(4.0) }),
            vec![note_row, toggle_btn],
        );
        notes_list.repeater = Some(crate::description::RepeaterBinding {
            collection: "state.notes".to_string(),
            item_var: "note".to_string(),
            key: Some("id".to_string()),
            sample_count: 1,
            sample_data: Some(vec![serde_json::json!({ "id": "n1", "body": "Hello" })]),
        });
        let mut updated_proj = minimal_project();
        updated_proj.screens[0].root.children.push(notes_list);
        updated_proj.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("create_task")));
        updated_proj.screens[0]
            .root
            .children
            .push(button("on_click", EventAction::handler("archive_note")));

        let next_gen = generate(&updated_proj).unwrap();
        write_to_dir(&dir, &next_gen).unwrap();

        let report = sync_app_rs_scaffolding(&dir, &next_gen).unwrap();
        assert_eq!(report.added_repeaters, vec!["notes".to_string()]);
        assert_eq!(
            report.updated_handler_stubs,
            vec!["toggle_task".to_string()]
        );
        assert_eq!(report.added_handlers, vec!["archive_note".to_string()]);

        let synced = std::fs::read_to_string(&app_path).unwrap();
        assert!(synced.contains("use lumina::Signal;"));
        assert!(synced.contains("#[derive(Clone, PartialEq)]\npub struct NoteItem {"));
        assert!(synced.contains("pub notes: Signal<Vec<NoteItem>>,"));
        assert!(synced.contains("notes: Signal::new(Vec::new()),"));
        assert!(synced.contains("pub fn toggle_task(_state: &AppState, _id: String) {"));
        assert!(synced.contains("pub fn archive_note(_state: &AppState) {"));
        assert!(
            synced.contains("let _user_kept = 99;"),
            "user-implemented handler body must stay untouched"
        );

        // Idempotent on second call.
        assert!(sync_app_rs_scaffolding(&dir, &next_gen).unwrap().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn enable_lumina_ui_feature_handles_common_cargo_toml_forms() {
        // 1. Default exported inline table without features, preserving comments.
        let basic = "[package]\nname = \"taskflow\"\nversion = \"0.1.0\"\n\n[dependencies]\n# keep me\nlumina = { package = \"lumina-engine\", path = \"../../workspace/lumina\" }\nlumina-ui = { path = \"../../workspace/lumina-ui\" } # local checkout\n";
        let updated = enable_lumina_ui_feature(basic, "serde").expect("adds serde feature");
        assert!(updated.contains(
            "lumina-ui = { path = \"../../workspace/lumina-ui\", features = [\"serde\"] } # local checkout"
        ));
        assert!(updated.contains("# keep me"));
        assert_eq!(enable_lumina_ui_feature(&updated, "serde"), None);
        // Default features already include `svg`, so patching `svg` on a default-features dep is a no-op.
        assert_eq!(enable_lumina_ui_feature(basic, "svg"), None);

        // 2. Inline table with existing features (non-empty and empty) + default-features = false.
        let with_other = "[dependencies]\nlumina-ui = { path = \"../lumina-ui\", default-features = false, features = [\"app-runner\"] }\n";
        let updated = enable_lumina_ui_feature(with_other, "svg").expect("appends svg");
        assert!(updated.contains(
            "lumina-ui = { path = \"../lumina-ui\", default-features = false, features = [\"app-runner\", \"svg\"] }"
        ));

        let with_empty = "[dependencies]\nlumina-ui = { path = \"../lumina-ui\", features = [] }\n";
        let updated = enable_lumina_ui_feature(with_empty, "serde").expect("fills empty features");
        assert!(
            updated.contains("lumina-ui = { path = \"../lumina-ui\", features = [\"serde\"] }")
        );

        // Already has serde -> no-op.
        let already = "[dependencies]\nlumina-ui = { path = \"../lumina-ui\", features = [\"devtools\", \"serde\"] }\n";
        assert_eq!(enable_lumina_ui_feature(already, "serde"), None);

        // 3. Simple version string.
        let version_str = "[dependencies]\nlumina-ui = \"0.1\" # crates.io\n";
        let updated = enable_lumina_ui_feature(version_str, "serde").expect("converts to table");
        assert!(
            updated
                .contains("lumina-ui = { version = \"0.1\", features = [\"serde\"] } # crates.io")
        );

        // 4. Dotted key syntax under [dependencies].
        let dotted = "[dependencies]\nlumina-ui.path = \"../lumina-ui\"\n";
        let updated = enable_lumina_ui_feature(dotted, "serde").expect("adds dotted features");
        assert!(updated.contains("lumina-ui.features = [\"serde\"]"));

        // 5. Table header [dependencies.lumina-ui] without features, single-line, and multi-line.
        let table_no_feat = "[dependencies.lumina-ui]\npath = \"../lumina-ui\"\n\n[profile.release]\nlto = \"fat\"\n";
        let updated =
            enable_lumina_ui_feature(table_no_feat, "serde").expect("adds table features");
        assert!(
            updated
                .contains("path = \"../lumina-ui\"\nfeatures = [\"serde\"]\n\n[profile.release]")
        );

        let table_multiline = "[dependencies.lumina-ui]\npath = \"../lumina-ui\"\nfeatures = [\n    \"devtools\"\n]\n";
        let updated = enable_lumina_ui_feature(table_multiline, "serde")
            .expect("appends to multiline features");
        assert!(updated.contains("\"devtools\",\n    \"serde\",\n]"));

        // 6. Renamed package (`package = "lumina-ui"`).
        let renamed = "[dependencies]\nui = { package = \"lumina-ui\", path = \"../lumina-ui\" }\n";
        let updated = enable_lumina_ui_feature(renamed, "serde").expect("updates renamed dep");
        assert!(updated.contains(
            "ui = { package = \"lumina-ui\", path = \"../lumina-ui\", features = [\"serde\"] }"
        ));

        // 7. Ignores [dev-dependencies] when [dependencies] has no lumina-ui.
        let dev_only = "[dev-dependencies]\nlumina-ui = { path = \"../lumina-ui\" }\n";
        assert_eq!(enable_lumina_ui_feature(dev_only, "serde"), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ensure_required_lumina_ui_features_upgrades_preserved_cargo_toml() {
        use crate::description::{AppTheme, ProjectCustomTheme, ThemeFileFormat};

        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-serde-upgrade-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        // First export with built-in theme (no `serde` feature on `lumina-ui`).
        let mut project = minimal_project();
        let builtin_gen = generate(&project).unwrap();
        write_to_dir(&dir, &builtin_gen).unwrap();
        assert!(
            ensure_required_lumina_ui_features(&dir, &builtin_gen)
                .unwrap()
                .is_empty()
        );

        let cargo_path = dir.join("Cargo.toml");
        let mut custom_cargo = std::fs::read_to_string(&cargo_path).unwrap();
        custom_cargo.push_str("\n# user comment must survive\n");
        std::fs::write(&cargo_path, &custom_cargo).unwrap();

        // Switch project to a custom theme and re-export.
        project.app_theme = AppTheme::Custom;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Custom Frosted".to_string(),
            format: ThemeFileFormat::Toml,
            source:
                "name = \"Custom Frosted\"\nbase = \"frosted\"\n[colors]\nprimary = \"#4F46E5\"\n"
                    .to_string(),
            dark_source: None,
        });
        let custom_gen = generate(&project).unwrap();
        let report = write_to_dir(&dir, &custom_gen).unwrap();
        assert_eq!(
            report.action_for("Cargo.toml"),
            Some(FileWriteAction::Preserved)
        );
        assert_eq!(std::fs::read_to_string(&cargo_path).unwrap(), custom_cargo);

        // Upgrading Cargo.toml adds `"serde"` while keeping user comments.
        assert_eq!(
            ensure_required_lumina_ui_features(&dir, &custom_gen).unwrap(),
            vec!["serde"]
        );
        let upgraded = std::fs::read_to_string(&cargo_path).unwrap();
        assert!(upgraded.contains("\"serde\""));
        assert!(upgraded.contains("# user comment must survive"));

        // Running a second time is a no-op.
        assert!(
            ensure_required_lumina_ui_features(&dir, &custom_gen)
                .unwrap()
                .is_empty()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn needs_overwrite_confirmation_flags_unrelated_non_empty_dirs() {
        let base = std::env::temp_dir().join(format!(
            "lumina-builder-confirm-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);

        // Non-existent directory: no confirmation needed.
        assert!(!needs_overwrite_confirmation(&base));

        // Empty directory: no confirmation needed.
        std::fs::create_dir_all(&base).unwrap();
        assert!(!needs_overwrite_confirmation(&base));

        // Non-empty directory with no export manifest: confirm first.
        std::fs::write(base.join("README.md"), "hello").unwrap();
        assert!(needs_overwrite_confirmation(&base));

        // Once exported (manifest present): re-exports do not re-prompt.
        let generated = generate(&minimal_project()).unwrap();
        write_to_dir(&base, &generated).unwrap();
        assert!(!needs_overwrite_confirmation(&base));

        let _ = std::fs::remove_dir_all(&base);
    }

    /// End-to-end verification that the emitted Cargo crate (manifest, layout,
    /// and sources) resolves `lumina-engine` and `lumina-ui` from crates.io
    /// and compiles cleanly with `-D warnings`. Marked `#[ignore]` so ordinary
    /// `cargo test` stays fast; run with `cargo test exported_crates_compile -- --ignored`.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore]
    fn exported_crates_compile_cleanly() {
        let stage =
            std::env::temp_dir().join(format!("lumina-builder-compile-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage).unwrap();

        let mut custom_theme_project = minimal_project();
        custom_theme_project.metadata.name = "Custom Theme App".to_string();
        custom_theme_project.app_theme = crate::description::AppTheme::Custom;
        custom_theme_project.custom_theme = Some(crate::description::ProjectCustomTheme {
            name: "Custom Frosted".to_string(),
            format: crate::description::ThemeFileFormat::Toml,
            source:
                "name = \"Custom Frosted\"\nbase = \"frosted\"\n[colors]\nprimary = \"#4F46E5\"\n"
                    .to_string(),
            dark_source: Some(
                "name = \"Custom Frosted\"\nbase = \"obsidian\"\n[colors]\nprimary = \"#818CF8\"\n"
                    .to_string(),
            ),
        });

        let target_dir = stage.join("shared-target");
        for (label, project) in [
            ("fixture", fixture_project()),
            ("minimal", minimal_project()),
            ("reactions", reactions_project()),
            ("sample", crate::workspace::sample_project()),
            ("custom-theme", custom_theme_project),
            ("reusable-components", reusable_components_project()),
        ] {
            let generated = generate(&project).unwrap();
            let crate_dir = stage.join(&generated.crate_name);
            write_to_dir(&crate_dir, &generated).unwrap();

            let output = Command::new("cargo")
                .arg("check")
                .current_dir(&crate_dir)
                .env("CARGO_TARGET_DIR", &target_dir)
                .env("RUSTFLAGS", "-D warnings")
                .output()
                .expect("failed to invoke cargo");

            assert!(
                output.status.success(),
                "exported {label} crate failed `cargo check`:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            );
        }

        // Verify re-exporting over user edits preserves Cargo.toml and src/app.rs
        // while keeping the crate compilable.
        let mut edited = minimal_project();
        edited.screens[0].root.children.push(node(Widget::Label {
            text: "Updated screen".to_string(),
        }));
        let re_gen = generate(&edited).unwrap();
        let minimal_dir = stage.join(&re_gen.crate_name);
        let cargo_path = minimal_dir.join("Cargo.toml");
        let mut custom_cargo = std::fs::read_to_string(&cargo_path).unwrap();
        custom_cargo.push_str("\n# user comment preserved on re-export\n");
        std::fs::write(&cargo_path, &custom_cargo).unwrap();

        let report = write_to_dir(&minimal_dir, &re_gen).unwrap();
        assert_eq!(
            report.action_for("Cargo.toml"),
            Some(FileWriteAction::Preserved)
        );
        assert_eq!(
            report.action_for("src/ui.rs"),
            Some(FileWriteAction::Overwritten)
        );
        assert_eq!(std::fs::read_to_string(&cargo_path).unwrap(), custom_cargo);

        let recheck = Command::new("cargo")
            .arg("check")
            .current_dir(&minimal_dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("RUSTFLAGS", "-D warnings")
            .output()
            .expect("failed to invoke cargo on re-export");
        assert!(
            recheck.status.success(),
            "re-exported minimal crate failed `cargo check`:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&recheck.stdout),
            String::from_utf8_lossy(&recheck.stderr),
        );

        // Verify switching an already-exported built-in-theme crate to a custom
        // theme upgrades `Cargo.toml` with `lumina-ui`'s `serde` feature while
        // preserving user comments, and compiles cleanly with `-D warnings`.
        edited.app_theme = crate::description::AppTheme::Custom;
        edited.custom_theme = Some(crate::description::ProjectCustomTheme {
            name: "Custom Minimal".to_string(),
            format: crate::description::ThemeFileFormat::Toml,
            source:
                "name = \"Custom Minimal\"\nbase = \"frosted\"\n[colors]\nprimary = \"#2563EB\"\n"
                    .to_string(),
            dark_source: None,
        });
        let custom_re_gen = generate(&edited).unwrap();
        write_to_dir(&minimal_dir, &custom_re_gen).unwrap();
        assert_eq!(
            ensure_required_lumina_ui_features(&minimal_dir, &custom_re_gen).unwrap(),
            vec!["serde"]
        );
        let upgraded_cargo = std::fs::read_to_string(&cargo_path).unwrap();
        assert!(upgraded_cargo.contains("# user comment preserved on re-export"));
        assert_eq!(
            inspect_lumina_ui_dep(&upgraded_cargo, "serde"),
            Some(("lumina-ui".to_string(), true))
        );

        let custom_recheck = Command::new("cargo")
            .arg("check")
            .current_dir(&minimal_dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("RUSTFLAGS", "-D warnings")
            .output()
            .expect("failed to invoke cargo on custom-theme re-export");
        assert!(
            custom_recheck.status.success(),
            "custom-theme re-exported crate failed `cargo check`:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&custom_recheck.stdout),
            String::from_utf8_lossy(&custom_recheck.stderr),
        );

        let _ = std::fs::remove_dir_all(&stage);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "shells out to cargo check --target wasm32-unknown-unknown on exported crates"]
    fn exported_crates_compile_for_wasm32() {
        let stage =
            std::env::temp_dir().join(format!("lumina-builder-wasm32-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage).unwrap();

        let mut custom_theme_project = minimal_project();
        custom_theme_project.metadata.name = "Custom Theme App".to_string();
        custom_theme_project.app_theme = crate::description::AppTheme::Custom;
        custom_theme_project.custom_theme = Some(crate::description::ProjectCustomTheme {
            name: "Custom Frosted".to_string(),
            format: crate::description::ThemeFileFormat::Toml,
            source:
                "name = \"Custom Frosted\"\nbase = \"frosted\"\n[colors]\nprimary = \"#4F46E5\"\n"
                    .to_string(),
            dark_source: Some(
                "name = \"Custom Frosted\"\nbase = \"obsidian\"\n[colors]\nprimary = \"#818CF8\"\n"
                    .to_string(),
            ),
        });

        let target_dir = stage.join("shared-target");
        for (label, project) in [
            ("fixture", fixture_project()),
            ("minimal", minimal_project()),
            ("reactions", reactions_project()),
            ("sample", crate::workspace::sample_project()),
            ("custom-theme", custom_theme_project),
            ("reusable-components", reusable_components_project()),
        ] {
            let generated = generate(&project).unwrap();
            let crate_dir = stage.join(&generated.crate_name);
            write_to_dir(&crate_dir, &generated).unwrap();

            let output = Command::new("cargo")
                .args(["check", "--target", "wasm32-unknown-unknown"])
                .current_dir(&crate_dir)
                .env("CARGO_TARGET_DIR", &target_dir)
                .env("RUSTFLAGS", "-D warnings")
                .output()
                .expect("failed to invoke cargo");

            assert!(
                output.status.success(),
                "exported {label} crate failed `cargo check --target wasm32-unknown-unknown`:\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            );
        }

        let _ = std::fs::remove_dir_all(&stage);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn relative_path_between_computes_clean_relative_paths() {
        assert_eq!(
            relative_path_between(
                Path::new("/Users/user/Documents/taskflow"),
                Path::new("/Users/user/workspace/lumina"),
            ),
            "../../workspace/lumina"
        );
        assert_eq!(
            relative_path_between(
                Path::new("/Users/user/workspace/taskflow"),
                Path::new("/Users/user/workspace/lumina"),
            ),
            "../lumina"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn repair_broken_sibling_paths_updates_non_sibling_cargo_toml() {
        let root = std::env::temp_dir().join(format!(
            "lumina-builder-repair-paths-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let ws = root.join("workspace");
        let dir = root.join("elsewhere/demo");
        std::fs::create_dir_all(ws.join("lumina")).unwrap();
        std::fs::create_dir_all(ws.join("lumina-ui")).unwrap();
        std::fs::write(
            ws.join("lumina/Cargo.toml"),
            "[package]\nname = \"lumina-engine\"\n",
        )
        .unwrap();
        std::fs::write(
            ws.join("lumina-ui/Cargo.toml"),
            "[package]\nname = \"lumina-ui\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(&dir).unwrap();

        let original = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[dependencies]\nlumina = { package = \"lumina-engine\", path = \"../lumina\" }\nlumina-ui = { path = \"../lumina-ui\" }\n";
        std::fs::write(dir.join("Cargo.toml"), original).unwrap();

        let repaired = repair_broken_sibling_paths_with_ws(&dir, Some(&ws)).unwrap();
        assert!(repaired, "should rewrite unresolved ../lumina paths");
        let after = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
        assert!(!after.contains("path = \"../lumina\""));
        assert!(!after.contains("path = \"../lumina-ui\""));
        assert!(after.contains("path = \"../../workspace/lumina\""));
        assert!(after.contains("path = \"../../workspace/lumina-ui\""));
        // Calling a second time is a no-op.
        assert!(!repair_broken_sibling_paths_with_ws(&dir, Some(&ws)).unwrap());

        // Without a discoverable workspace, legacy ../lumina paths upgrade to
        // crates.io version requirements.
        let standalone = root.join("standalone/demo");
        std::fs::create_dir_all(&standalone).unwrap();
        std::fs::write(standalone.join("Cargo.toml"), original).unwrap();
        assert!(repair_broken_sibling_paths_with_ws(&standalone, None).unwrap());
        let upgraded = std::fs::read_to_string(standalone.join("Cargo.toml")).unwrap();
        assert!(upgraded.contains(&format!(
            "lumina = {{ package = \"lumina-engine\", version = \"{}\" }}",
            codegen::lumina_dep_version_req()
        )));
        assert!(upgraded.contains(&format!(
            "lumina-ui = {{ version = \"{}\" }}",
            codegen::lumina_dep_version_req()
        )));
        assert!(!repair_broken_sibling_paths_with_ws(&standalone, None).unwrap());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn materials_export_emits_named_preset_inline_and_legacy_glass() {
        use crate::description::{MaterialDef, MaterialPreset, MaterialRef};

        let mut project = Project::new("GlassDemo");
        let sidebar_def = MaterialPreset::GlassRegular.to_def(lumina::ColorScheme::Light);
        project
            .materials
            .insert("Frosted Sidebar".to_string(), sidebar_def);

        let mut inline_def = MaterialDef::default();
        inline_def.config.corner_smoothing = 0.6;
        inline_def.config.specular_intensity = 0.4;

        let panel_named = WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
            material: Some(MaterialRef::Named("Frosted Sidebar".to_string())),
            ..Default::default()
        });
        let stack_preset = WidgetNode::new(Widget::VStack { gap: None }).with_style(NodeStyle {
            material: Some(MaterialRef::Preset(MaterialPreset::RefractiveLens)),
            ..Default::default()
        });
        let panel_inline = WidgetNode::new(Widget::Panel { glass: None }).with_style(NodeStyle {
            material: Some(MaterialRef::Inline(Box::new(inline_def))),
            ..Default::default()
        });
        let panel_legacy = WidgetNode::new(Widget::Panel { glass: Some(20.0) });

        project.screens = vec![screen_with(
            "Main",
            true,
            vec![panel_named, stack_preset, panel_inline, panel_legacy],
        )];

        let generated = generate(&project).expect("generate with materials");
        let ui = &generated.ui_rs;
        assert!(
            ui.contains("fn frosted_sidebar_material() -> Material"),
            "missing named material fn:\n{ui}"
        );
        assert!(
            ui.contains(".material(frosted_sidebar_material())"),
            "missing named panel material call:\n{ui}"
        );
        assert!(
            ui.contains("s = s.with_material(Material::refractive_glass());"),
            "missing preset stack material call:\n{ui}"
        );
        assert!(
            ui.contains(".glass(20.0)"),
            "legacy panel glass broken:\n{ui}"
        );
        assert!(
            ui.contains("use lumina::{"),
            "missing lumina material imports:\n{ui}"
        );
        // Verify emitted ui.rs parses cleanly with rustfmt (syntax-valid Rust).
        let mut child = std::process::Command::new("rustfmt")
            .args(["--edition", "2024", "--emit", "stdout"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn rustfmt");
        {
            use std::io::Write as _;
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(ui.as_bytes())
                .unwrap();
        }
        let output = child.wait_with_output().expect("wait rustfmt");
        assert!(
            output.status.success(),
            "generated ui.rs failed rustfmt:\n{}\n--- ui.rs ---\n{ui}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn custom_theme_export_emits_theme_file_serde_dep_and_rustfmt_clean_main() {
        use crate::description::{AppTheme, ProjectCustomTheme, ThemeFileFormat};

        let toml_source = "name = \"Midnight\"\nbase = \"obsidian\"\n[colors]\nbackground = \"#101218\"\nprimary = \"#F1CF88\"\n";
        let json_source = r##"{"name":"Paper","base":"frosted","colors":{"background":"#F4F2EE","primary":"#2244AA"}}"##;

        for (format, source, expected_rel, expected_loader, expected_bg) in [
            (
                ThemeFileFormat::Toml,
                toml_source,
                "src/theme.toml",
                "CustomTheme::from_toml(include_str!(\"theme.toml\"))",
                "background: #101218;",
            ),
            (
                ThemeFileFormat::Json,
                json_source,
                "src/theme.json",
                "CustomTheme::from_json(include_str!(\"theme.json\"))",
                "background: #f4f2ee;",
            ),
        ] {
            let mut project = minimal_project();
            project.app_theme = AppTheme::Custom;
            project.custom_theme = Some(ProjectCustomTheme {
                name: "Test".to_string(),
                format,
                source: source.to_string(),
                dark_source: None,
            });

            let generated = generate(&project).unwrap();
            assert_eq!(
                generated.theme_file,
                Some((expected_rel.to_string(), source.to_string()))
            );
            let expected_dep = format!(
                "lumina-ui = {{ version = \"{}\", default-features = false, features = [\"a11y\", \"app-runner\", \"clipboard\", \"default-fonts\", \"serde\"] }}",
                codegen::lumina_ui_dep_version_req()
            );
            assert!(
                generated.cargo_toml.contains(&expected_dep),
                "unexpected Cargo.toml:\n{}",
                generated.cargo_toml
            );
            assert!(generated.main_rs.contains(expected_loader));
            assert!(generated.index_html.contains(expected_bg));

            if let Some(formatted) = rustfmt(&generated.main_rs) {
                assert_eq!(
                    generated.main_rs, formatted,
                    "custom-theme main.rs must be rustfmt-clean"
                );
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                let dir = std::env::temp_dir().join(format!(
                    "lumina-builder-custom-theme-{}-{}",
                    format.ext(),
                    std::process::id()
                ));
                let _ = std::fs::remove_dir_all(&dir);
                write_to_dir(&dir, &generated).unwrap();
                assert_eq!(
                    std::fs::read_to_string(dir.join(expected_rel)).unwrap(),
                    source
                );
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }

    #[test]
    fn paired_light_dark_custom_theme_exports_both_files_and_rustfmt_clean_main() {
        use crate::description::{AppTheme, ProjectCustomTheme, ThemeFileFormat};

        let light_toml = "name = \"Dual\"\nbase = \"frosted\"\n[colors]\nbackground = \"#F7F7FA\"\nprimary = \"#4F46E5\"\n";
        let dark_toml = "name = \"Dual\"\nbase = \"obsidian\"\n[colors]\nbackground = \"#12131A\"\nprimary = \"#818CF8\"\n";

        let mut project = minimal_project();
        project.app_theme = AppTheme::Custom;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Dual".to_string(),
            format: ThemeFileFormat::Toml,
            source: light_toml.to_string(),
            dark_source: Some(dark_toml.to_string()),
        });

        let generated = generate(&project).expect("paired theme export succeeds");
        assert_eq!(
            generated.theme_file,
            Some(("src/theme.toml".to_string(), light_toml.to_string()))
        );
        assert_eq!(
            generated.dark_theme_file,
            Some(("src/theme_dark.toml".to_string(), dark_toml.to_string()))
        );
        assert!(generated.main_rs.contains("include_str!(\"theme.toml\")"));
        assert!(
            generated
                .main_rs
                .contains("include_str!(\"theme_dark.toml\")")
        );
        assert!(
            generated.main_rs.contains(
                "let ctx = ThemeContext::new(light, dark)\n        .with_high_contrast(HighContrastTheme::new(), HighContrastTheme::dark());"
            )
        );
        assert!(
            generated
                .main_rs
                .contains("ThemeContext::set_current(ctx);")
        );
        assert!(generated.index_html.contains("background: #f7f7fa;"));
        assert!(
            generated
                .index_html
                .contains("@media (prefers-color-scheme: dark)")
        );
        assert!(generated.index_html.contains("background: #12131a;"));

        if let Some(formatted) = rustfmt(&generated.main_rs) {
            assert_eq!(
                generated.main_rs, formatted,
                "paired custom-theme main.rs must be rustfmt-clean"
            );
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = std::env::temp_dir().join(format!(
                "lumina-builder-paired-theme-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            write_to_dir(&dir, &generated).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join("src/theme.toml")).unwrap(),
                light_toml
            );
            assert_eq!(
                std::fs::read_to_string(dir.join("src/theme_dark.toml")).unwrap(),
                dark_toml
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn builtin_adaptive_exports_light_dark_pair_and_media_query() {
        use crate::description::{AppTheme, AppearanceMode};

        let mut project = minimal_project();
        project.appearance_mode = AppearanceMode::Adaptive;
        project.app_theme = AppTheme::BreezeLight;
        project.dark_app_theme = Some(AppTheme::BreezeDark);

        let generated = generate(&project).expect("builtin adaptive export succeeds");
        assert!(generated.theme_file.is_none());
        assert!(generated.dark_theme_file.is_none());
        assert!(
            generated
                .main_rs
                .contains("let light = lumina_ui::theme::BreezeTheme::new();")
        );
        assert!(
            generated
                .main_rs
                .contains("let dark = lumina_ui::theme::BreezeTheme::dark();")
        );
        assert!(
            generated.main_rs.contains(
                "let ctx = ThemeContext::new(light, dark)\n        .with_high_contrast(HighContrastTheme::new(), HighContrastTheme::dark());"
            )
        );
        assert!(
            generated
                .main_rs
                .contains("ThemeContext::set_current(ctx);")
        );
        assert!(!generated.main_rs.contains("set_preference_overrides"));
        assert!(generated.index_html.contains("background: #eff0f1;"));
        assert!(
            generated
                .index_html
                .contains("@media (prefers-color-scheme: dark)")
        );
        assert!(generated.index_html.contains("background: #202326;"));

        if let Some(formatted) = rustfmt(&generated.main_rs) {
            assert_eq!(
                generated.main_rs, formatted,
                "builtin adaptive main.rs must be rustfmt-clean"
            );
        }

        // Glass Light automatically pairs with Glass Dark in adaptive mode.
        let mut glass_project = minimal_project();
        glass_project.appearance_mode = AppearanceMode::Adaptive;
        glass_project.app_theme = AppTheme::GlassLight;
        glass_project.dark_app_theme = None;

        let glass_gen = generate(&glass_project).expect("adaptive Glass export succeeds");
        assert!(
            glass_gen
                .main_rs
                .contains("let light = GlassTheme::light();")
        );
        assert!(glass_gen.main_rs.contains("let dark = GlassTheme::dark();"));
        assert!(glass_gen.index_html.contains("background: #eceff4;"));
        assert!(glass_gen.index_html.contains("background: #0e0e13;"));
    }

    #[test]
    fn single_mode_pins_color_scheme_and_suppresses_cached_dark_source() {
        use crate::description::{AppTheme, AppearanceMode, ProjectCustomTheme, ThemeFileFormat};

        let light_toml =
            "name = \"Brand\"\nbase = \"frosted\"\n[colors]\nbackground = \"#F7F7FA\"\n";
        let dark_toml =
            "name = \"Brand\"\nbase = \"obsidian\"\n[colors]\nbackground = \"#12131A\"\n";

        let mut project = minimal_project();
        project.appearance_mode = AppearanceMode::Single;
        project.app_theme = AppTheme::Custom;
        project.custom_theme = Some(ProjectCustomTheme {
            name: "Brand".to_string(),
            format: ThemeFileFormat::Toml,
            source: light_toml.to_string(),
            // Non-destructively cached dark pole must NOT be exported in Single mode.
            dark_source: Some(dark_toml.to_string()),
        });

        let generated = generate(&project).expect("single mode export succeeds");
        assert!(generated.theme_file.is_some());
        assert!(generated.dark_theme_file.is_none());
        assert!(
            generated
                .main_rs
                .contains("let hc = HighContrastTheme::new();")
        );
        assert!(generated.main_rs.contains(
            "let ctx = ThemeContext::new(theme.clone(), theme).with_high_contrast(hc.clone(), hc);"
        ));
        assert!(
            generated
                .main_rs
                .contains("ThemeContext::set_current(ctx);")
        );
        assert!(generated.main_rs.contains(
            "set_preference_overrides(PreferenceOverrides::new().with_color_scheme(ColorScheme::Light));"
        ));
        assert!(
            !generated
                .index_html
                .contains("@media (prefers-color-scheme: dark)")
        );

        if let Some(formatted) = rustfmt(&generated.main_rs) {
            assert_eq!(
                generated.main_rs, formatted,
                "single-mode main.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn high_contrast_modes_export_matrix_and_rustfmt_clean() {
        use crate::description::{
            AppTheme, AppearanceMode, HighContrastMode, ProjectCustomTheme, ThemeFileFormat,
        };

        let hc_light_toml = "name = \"Brand HC\"\nbase = \"high_contrast\"\n[colors]\nbackground = \"#FFFFFF\"\nprimary = \"#0000AA\"\n";
        let hc_dark_toml = "name = \"Brand HC\"\nbase = \"high_contrast_dark\"\n[colors]\nbackground = \"#000000\"\nprimary = \"#AADDFF\"\n";

        // 1. Built-in primary + Custom paired HC (Adaptive): bundles both HC files & enables `serde`.
        let mut custom_hc_proj = minimal_project();
        custom_hc_proj.appearance_mode = AppearanceMode::Adaptive;
        custom_hc_proj.app_theme = AppTheme::Frosted;
        custom_hc_proj.dark_app_theme = Some(AppTheme::Obsidian);
        custom_hc_proj.high_contrast_mode = HighContrastMode::Custom;
        custom_hc_proj.high_contrast_theme = Some(ProjectCustomTheme {
            name: "Brand HC".to_string(),
            format: ThemeFileFormat::Toml,
            source: hc_light_toml.to_string(),
            dark_source: Some(hc_dark_toml.to_string()),
        });
        let gen_custom = generate(&custom_hc_proj).expect("custom HC export succeeds");
        assert!(gen_custom.theme_file.is_none());
        assert_eq!(
            gen_custom.hc_theme_file,
            Some(("src/theme_hc.toml".to_string(), hc_light_toml.to_string()))
        );
        assert_eq!(
            gen_custom.hc_dark_theme_file,
            Some((
                "src/theme_hc_dark.toml".to_string(),
                hc_dark_toml.to_string()
            ))
        );
        assert!(
            gen_custom.required_ui_features.contains(&"serde"),
            "custom HC theme with built-in primary must still enable serde feature"
        );
        assert!(
            gen_custom
                .main_rs
                .contains("include_str!(\"theme_hc.toml\")")
        );
        assert!(
            gen_custom
                .main_rs
                .contains("include_str!(\"theme_hc_dark.toml\")")
        );
        assert!(
            gen_custom
                .main_rs
                .contains("ThemeContext::new(light, dark).with_high_contrast(hc_light, hc_dark);")
        );
        assert!(
            gen_custom
                .index_html
                .contains("@media (prefers-contrast: more)")
        );
        assert!(
            gen_custom
                .index_html
                .contains("@media (prefers-contrast: more) and (prefers-color-scheme: dark)")
        );
        if let Some(formatted) = rustfmt(&gen_custom.main_rs) {
            assert_eq!(
                gen_custom.main_rs, formatted,
                "custom paired HC main.rs must be rustfmt-clean"
            );
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = std::env::temp_dir()
                .join(format!("lumina-builder-hc-theme-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            write_to_dir(&dir, &gen_custom).unwrap();
            assert_eq!(
                std::fs::read_to_string(dir.join("src/theme_hc.toml")).unwrap(),
                hc_light_toml
            );
            assert_eq!(
                std::fs::read_to_string(dir.join("src/theme_hc_dark.toml")).unwrap(),
                hc_dark_toml
            );
            let _ = std::fs::remove_dir_all(&dir);
        }

        // 2. Single mode + Custom HC: suppresses cached dark_source and passes single HC to both slots.
        let mut single_hc_proj = custom_hc_proj.clone();
        single_hc_proj.appearance_mode = AppearanceMode::Single;
        single_hc_proj.app_theme = AppTheme::Obsidian;
        let gen_single_hc = generate(&single_hc_proj).expect("single custom HC succeeds");
        assert!(gen_single_hc.hc_theme_file.is_some());
        assert!(gen_single_hc.hc_dark_theme_file.is_none());
        assert!(gen_single_hc.main_rs.contains(
            "ThemeContext::new(theme.clone(), theme).with_high_contrast(hc.clone(), hc);"
        ));
        if let Some(formatted) = rustfmt(&gen_single_hc.main_rs) {
            assert_eq!(
                gen_single_hc.main_rs, formatted,
                "single custom HC main.rs must be rustfmt-clean"
            );
        }

        // 3. Off mode: emits bare ThemeContext::new(...) with no HC override or files.
        let mut off_proj = custom_hc_proj.clone();
        off_proj.high_contrast_mode = HighContrastMode::Off;
        let gen_off = generate(&off_proj).expect("off HC export succeeds");
        assert!(gen_off.hc_theme_file.is_none());
        assert!(gen_off.hc_dark_theme_file.is_none());
        assert!(!gen_off.main_rs.contains("with_high_contrast"));
        assert!(!gen_off.index_html.contains("prefers-contrast: more"));
        assert!(
            gen_off
                .main_rs
                .contains("ThemeContext::set_current(ThemeContext::new(light, dark));")
        );
        if let Some(formatted) = rustfmt(&gen_off.main_rs) {
            assert_eq!(
                gen_off.main_rs, formatted,
                "off HC main.rs must be rustfmt-clean"
            );
        }

        // 4. Primary theme is already HighContrast / HighContrastDark + BuiltIn: no redundant .with_high_contrast.
        let mut primary_hc_proj = minimal_project();
        primary_hc_proj.appearance_mode = AppearanceMode::Adaptive;
        primary_hc_proj.app_theme = AppTheme::HighContrast;
        primary_hc_proj.dark_app_theme = Some(AppTheme::HighContrastDark);
        primary_hc_proj.high_contrast_mode = HighContrastMode::BuiltIn;
        let gen_primary_hc = generate(&primary_hc_proj).expect("primary HC export succeeds");
        assert!(!gen_primary_hc.main_rs.contains("with_high_contrast"));
        assert!(!gen_primary_hc.index_html.contains("prefers-contrast: more"));
        if let Some(formatted) = rustfmt(&gen_primary_hc.main_rs) {
            assert_eq!(
                gen_primary_hc.main_rs, formatted,
                "primary HC main.rs must be rustfmt-clean"
            );
        }

        // 5. Single dark built-in + BuiltIn HC: wires HighContrastTheme::dark() for both slots.
        let mut dark_single = minimal_project();
        dark_single.appearance_mode = AppearanceMode::Single;
        dark_single.app_theme = AppTheme::Obsidian;
        dark_single.high_contrast_mode = HighContrastMode::BuiltIn;
        let gen_dark_single = generate(&dark_single).expect("dark single built-in HC succeeds");
        assert!(
            gen_dark_single
                .main_rs
                .contains("let hc = HighContrastTheme::dark();")
        );
        assert!(
            gen_dark_single.index_html.contains(
                "@media (prefers-contrast: more) { html, body { background: #000000; } }"
            )
        );
        if let Some(formatted) = rustfmt(&gen_dark_single.main_rs) {
            assert_eq!(
                gen_dark_single.main_rs, formatted,
                "single dark built-in HC main.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn toggle_color_scheme_action_exports_cleanly_on_button_checkbox_and_toggle() {
        use crate::description::{AppearanceMode, EventAction, Widget, WidgetNode};

        let mut project = minimal_project();
        project.appearance_mode = AppearanceMode::Adaptive;

        let mut btn = WidgetNode::new(Widget::Button {
            text: "Theme".to_string(),
            variant: Default::default(),
            icon: None,
        });
        btn.events
            .insert("on_click".to_string(), EventAction::toggle_color_scheme());

        let mut cb = WidgetNode::new(Widget::Checkbox {
            label: "Dark".to_string(),
            checked: false,
        });
        cb.events
            .insert("on_change".to_string(), EventAction::toggle_color_scheme());

        let mut sw = WidgetNode::new(Widget::Toggle {
            label: "Dark Mode".to_string(),
            on: false,
        });
        sw.events
            .insert("on_change".to_string(), EventAction::toggle_color_scheme());

        project.screens[0].root.children = vec![btn, cb, sw];
        assert!(project.inactive_color_scheme_toggles().is_empty());

        let generated = generate(&project).expect("toggle action export succeeds");
        assert!(
            generated
                .ui_rs
                .contains(".on_click(move || toggle_color_scheme())")
        );
        assert!(
            generated
                .ui_rs
                .contains("checkbox(preferences().color_scheme.is_dark(), \"Dark\")")
        );
        assert!(
            generated
                .ui_rs
                .contains("let is_dark = preferences().color_scheme.is_dark();")
        );
        assert!(
            generated
                .ui_rs
                .contains(".on_change(move |_| toggle_color_scheme())")
        );
        if let Some(formatted) = rustfmt(&generated.ui_rs) {
            assert_eq!(
                generated.ui_rs, formatted,
                "toggle_color_scheme ui.rs must be rustfmt-clean"
            );
        }

        // Switching to Single mode flags the leftover toggles and lowers them to no-ops.
        project.appearance_mode = AppearanceMode::Single;
        assert_eq!(project.inactive_color_scheme_toggles().len(), 3);
        let single_gen = generate(&project).expect("single mode export with leftover toggles");
        assert!(!single_gen.ui_rs.contains("toggle_color_scheme()"));
        if let Some(formatted) = rustfmt(&single_gen.ui_rs) {
            assert_eq!(
                single_gen.ui_rs, formatted,
                "single-mode fallback ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn tooltips_and_form_validation_export_rustfmt_clean() {
        use crate::description::{
            TooltipConfig, TooltipPlacement, ValidationRule, ValidationTrigger, ValidationType,
        };

        let mut project = Project::new("Signup");
        project.screens[0].root = parent(
            node(Widget::VStack { gap: Some(8.0) }),
            vec![
                named(
                    "Email",
                    Widget::TextInput {
                        placeholder: "you@example.com".into(),
                        value: String::new(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: false,
                        leading_icon: None,
                    },
                )
                .with_tooltip(TooltipConfig {
                    text: "Work email".into(),
                    shortcut: Some("E".into()),
                    placement: TooltipPlacement::Right,
                })
                .with_validation(vec![
                    ValidationRule::new(ValidationType::Required, "Email is required"),
                    ValidationRule::new(ValidationType::Email, "Enter a valid email"),
                    ValidationRule::new(
                        ValidationType::Pattern {
                            pattern: r"@acme\.com$".into(),
                        },
                        "Acme only",
                    ),
                ])
                .with_validation_trigger(ValidationTrigger::OnBlur),
                named(
                    "Website",
                    Widget::TextInput {
                        placeholder: "https://".into(),
                        value: String::new(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: false,
                        leading_icon: None,
                    },
                )
                .with_validation(vec![ValidationRule::new(
                    ValidationType::Url,
                    "Invalid URL",
                )])
                .with_validation_trigger(ValidationTrigger::OnChange),
            ],
        );

        let generated = generate(&project).expect("export");
        assert!(generated.ui_rs.contains("pub validation: ValidationState,"));
        assert!(generated.ui_rs.contains("Tooltip::new(\"Work email\")"));
        assert!(generated.ui_rs.contains(".shortcut(\"E\")"));
        assert!(generated.ui_rs.contains(".placement(Alignment::End)"));
        assert!(
            generated
                .ui_rs
                .contains("pub fn validate_main(state: &AppState) -> bool")
        );
        assert!(
            generated
                .ui_rs
                .contains("FieldRule::email(\"Enter a valid email\")")
        );
        assert!(generated.ui_rs.contains("FieldRule::url(\"Invalid URL\")"));
        assert!(generated.ui_rs.contains("ValidationTrigger::OnBlur"));
        assert!(generated.ui_rs.contains("ValidationTrigger::OnChange"));
        if let Some(formatted) = rustfmt(&generated.ui_rs) {
            assert_eq!(
                generated.ui_rs, formatted,
                "tooltips + validation ui.rs must be rustfmt-clean"
            );
        }
    }

    fn reactions_project() -> Project {
        use crate::description::{
            ConfirmationGuard, GuardVariant, KeyboardShortcut, ShortcutModifier, ToastActionConfig,
            ToastReaction, ToastVariant,
        };

        let mut project = Project::new("Inventory");
        project.screens[0].name = "Inventory".into();
        let btn = |text: &str, variant: ButtonVariant, event: &str| {
            let mut n = node(Widget::Button {
                text: text.into(),
                variant,
                icon: None,
            });
            n.events
                .insert("on_click".into(), EventAction::handler(event));
            n
        };
        project.screens[0].root = parent(
            node(Widget::VStack { gap: Some(12.0) }),
            vec![
                node(Widget::Label {
                    text: "Inventory".into(),
                }),
                btn("Delete Item", ButtonVariant::Danger, "DeleteItem"),
                btn("Save", ButtonVariant::Primary, "Saved"),
                btn("Report Error", ButtonVariant::Secondary, "SaveFailed"),
            ],
        );

        // Confirm guard + toast with Undo action (worked example §9)
        project.confirmation_guards.insert(
            "DeleteItem".into(),
            ConfirmationGuard {
                title: "Delete Item".into(),
                message: "This cannot be undone.".into(),
                variant: GuardVariant::Confirm,
                confirm_label: Some("Delete".into()),
                cancel_label: Some("Keep".into()),
                destructive: true,
                cancel_event: Some("DeleteCancelled".into()),
            },
        );
        project.toast_reactions.insert(
            "DeleteItem".into(),
            ToastReaction {
                text: "Item deleted".into(),
                variant: ToastVariant::Info,
                duration_secs: 5.0,
                action: Some(ToastActionConfig {
                    label: "Undo".into(),
                    event: "UndoDelete".into(),
                }),
            },
        );
        // Toast-only sticky reaction
        project.toast_reactions.insert(
            "Saved".into(),
            ToastReaction {
                text: "Document saved".into(),
                variant: ToastVariant::Success,
                duration_secs: 0.0,
                action: None,
            },
        );
        // Alert guard
        project.confirmation_guards.insert(
            "SaveFailed".into(),
            ConfirmationGuard {
                title: "Save Failed".into(),
                message: "Check your connection.".into(),
                variant: GuardVariant::Alert,
                confirm_label: Some("Dismiss".into()),
                cancel_label: None,
                destructive: false,
                cancel_event: None,
            },
        );
        // Shortcuts: single mod, multi mod, key-only (shortcut-only event!)
        project.keyboard_shortcuts.push(KeyboardShortcut::new(
            "Delete",
            vec![ShortcutModifier::Cmd],
            "DeleteItem",
        ));
        project.keyboard_shortcuts.push(KeyboardShortcut::new(
            "z",
            vec![ShortcutModifier::Cmd, ShortcutModifier::Shift],
            "UndoDelete",
        ));
        project
            .keyboard_shortcuts
            .push(KeyboardShortcut::new("F5", vec![], "RefreshAll"));
        // Orphaned reaction — must not emit dead code in ui.rs, reported in manifest
        project
            .toast_reactions
            .insert("UnusedEvent".into(), ToastReaction::new("Never fires"));

        project
    }

    #[test]
    fn reactions_guards_and_shortcuts_export_rustfmt_clean() {
        let project = reactions_project();
        let generated = generate(&project).expect("export reactions");

        // ui.rs assertions
        assert!(generated.ui_rs.contains("use std::time::Duration;"));
        assert!(
            generated
                .ui_rs
                .contains("pub delete_item_guard: Signal<bool>,")
        );
        assert!(
            generated
                .ui_rs
                .contains("pub save_failed_guard: Signal<bool>,")
        );
        assert!(generated.ui_rs.contains("pub toasts: ToastHost,"));
        assert!(
            generated
                .ui_rs
                .contains("pub fn fire_delete_item(state: &AppState)")
        );
        assert!(
            generated
                .ui_rs
                .contains("pub fn fire_saved(state: &AppState)")
        );
        assert!(
            generated
                .ui_rs
                .contains("pub fn fire_save_failed(state: &AppState)")
        );
        assert!(
            generated
                .ui_rs
                .contains("confirm_dialog(\"Delete Item\", \"This cannot be undone.\")")
        );
        assert!(generated.ui_rs.contains(".danger(true)"));
        assert!(generated.ui_rs.contains(".confirm_label(\"Delete\")"));
        assert!(generated.ui_rs.contains(".cancel_label(\"Keep\")"));
        assert!(
            generated
                .ui_rs
                .contains("crate::app::delete_cancelled(&state);")
        );
        assert!(
            generated
                .ui_rs
                .contains("alert_dialog(\"Save Failed\", \"Check your connection.\")")
        );
        assert!(generated.ui_rs.contains(".ok_label(\"Dismiss\")"));
        assert!(generated.ui_rs.contains("Duration::ZERO"));
        assert!(generated.ui_rs.contains("Duration::from_secs_f32(5.0)"));
        assert!(generated.ui_rs.contains(".toasts(&state.ui.toasts)"));
        assert!(!generated.ui_rs.contains("unused_event"));

        // app.rs assertions — unioned event set includes UndoDelete, DeleteCancelled, RefreshAll
        assert!(generated.app_rs.contains("pub ui: UiState,"));
        assert!(
            generated
                .app_rs
                .contains("pub fn delete_item(_state: &AppState)")
        );
        assert!(
            generated
                .app_rs
                .contains("pub fn undo_delete(_state: &AppState)")
        );
        assert!(
            generated
                .app_rs
                .contains("pub fn delete_cancelled(_state: &AppState)")
        );
        assert!(
            generated
                .app_rs
                .contains("pub fn refresh_all(_state: &AppState)")
        );

        // main.rs assertions
        assert!(
            generated
                .main_rs
                .contains("Shortcut::new(Modifier::Primary, Key::Delete)")
        );
        assert!(
            generated
                .main_rs
                .contains("crate::ui::fire_delete_item(&state)")
        );
        assert!(
            generated
                .main_rs
                .contains("Shortcut::with_modifiers([Modifier::Primary, Modifier::Shift], Key::Z)")
        );
        assert!(
            generated
                .main_rs
                .contains("crate::app::undo_delete(&state)")
        );
        assert!(generated.main_rs.contains("Shortcut::key_only(Key::F5)"));
        assert!(
            generated
                .main_rs
                .contains("crate::app::refresh_all(&state)")
        );

        // Manifest assertions
        assert!(generated.manifest.has_reaction_state);
        assert_eq!(
            generated.manifest.orphaned_reactions,
            vec!["UnusedEvent".to_string()]
        );

        // rustfmt cleanliness on all three generated Rust files
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "reactions {name} must be rustfmt-clean");
            }
        }
    }

    #[test]
    fn unknown_shortcut_key_is_export_error() {
        use crate::description::KeyboardShortcut;

        let mut project = Project::new("BadKey");
        project
            .keyboard_shortcuts
            .push(KeyboardShortcut::new("MysteryKey", vec![], "DoThing"));
        let err = generate(&project).expect_err("unknown shortcut key must fail export");
        assert!(matches!(err, ExportError::UnknownShortcutKey { .. }));
    }

    #[test]
    fn widget_shortcut_hint_exports_when_enabled_and_stays_rustfmt_clean() {
        use crate::description::{KeyboardShortcut, ShortcutModifier};

        let mut project = Project::new("ShortcutHintApp");
        let mut save_btn = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_show_shortcut_hint(true);
        save_btn
            .events
            .insert("on_click".into(), EventAction::handler("SaveDoc"));

        let mut quiet_btn = WidgetNode::new(Widget::Button {
            text: "Quiet Save".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        quiet_btn
            .events
            .insert("on_click".into(), EventAction::handler("SaveDoc"));

        project.screens[0].root.children.push(save_btn);
        project.screens[0].root.children.push(quiet_btn);
        project.keyboard_shortcuts.push(KeyboardShortcut::new(
            "s",
            vec![ShortcutModifier::Cmd],
            "SaveDoc",
        ));

        let generated = generate(&project).expect("export succeeds");
        assert!(
            generated
                .ui_rs
                .contains(".shortcut(Shortcut::new(Modifier::Primary, Key::S))"),
            "enabled button should emit .shortcut(..), got:\n{}",
            generated.ui_rs
        );
        assert_eq!(
            generated
                .ui_rs
                .matches(".shortcut(Shortcut::new(Modifier::Primary, Key::S))")
                .count(),
            1,
            "only the opted-in button should emit .shortcut(..)"
        );
        assert!(
            generated
                .ui_rs
                .contains("use lumina::{Key, Modifier, Shortcut};"),
            "ui.rs should import Key, Modifier, Shortcut when used, got:\n{}",
            generated.ui_rs
        );
        if let Some(formatted) = rustfmt(&generated.ui_rs) {
            assert_eq!(
                generated.ui_rs, formatted,
                "shortcut-hint ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn shared_shell_screen_and_route_outlet_export_rustfmt_clean() {
        let mut project = Project::new("ShellApp");
        let mut home = Screen::start("Home");
        home.root.children.push(WidgetNode::new(Widget::Label {
            text: "Home Page".into(),
        }));
        let mut settings = Screen::new("Settings");
        settings.root.children.push(WidgetNode::new(Widget::Label {
            text: "Settings Page".into(),
        }));
        let mut shell = Screen::new_shell("App Shell");
        // Wire a persistent nav button in the shell header.
        let nav_btn = button("on_click", EventAction::navigate_to("Settings"));
        shell.root.children[0].children.push(nav_btn);

        project.screens = vec![home, settings, shell];

        // Case 1: all route screens use the shared shell.
        let generated = generate(&project).expect("all-shell export succeeds");
        assert!(
            !generated.ui_rs.contains("Screen::AppShell"),
            "shell screen must not become a Screen route variant:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("fn app_shell_view(state: &AppState, outlet: View) -> View"),
            "shell should lower to (state, outlet) function:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("app_shell_view(state, nav)"),
            "view() should wrap NavigationStack inside the shell:\n{}",
            generated.ui_rs
        );
        if let Some(formatted) = rustfmt(&generated.ui_rs) {
            assert_eq!(
                generated.ui_rs, formatted,
                "all-shell ui.rs must be rustfmt-clean"
            );
        }

        // Case 2: Login opts out of the shared shell (use_shell = false).
        let mut login = Screen::new("Login");
        login.use_shell = false;
        login.root.children.push(WidgetNode::new(Widget::Label {
            text: "Sign In".into(),
        }));
        project.screens.push(login);

        let mixed = generate(&project).expect("mixed-shell export succeeds");
        assert!(
            mixed.ui_rs.contains("match state.nav.top()"),
            "mixed shell/standalone project should branch on state.nav.top():\n{}",
            mixed.ui_rs
        );
        assert!(
            mixed.ui_rs.contains("Some(Screen::Login) => nav,"),
            "opt-out route should bypass shell:\n{}",
            mixed.ui_rs
        );
        if let Some(formatted) = rustfmt(&mixed.ui_rs) {
            assert_eq!(
                mixed.ui_rs, formatted,
                "mixed-shell ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn overlay_screens_and_navigate_back_export_is_rustfmt_clean() {
        use crate::description::{DrawerEdgeKind, ScreenPresentation, SheetDetent};

        let mut project = Project::new("OverlayApp");

        // Start screen with buttons triggering NavigateTo, PresentOverlay (sugar + override)
        let mut home = Screen::start("Home");
        home.root.children.extend([
            button("on_click", EventAction::navigate_to("Detail")),
            button("on_click", EventAction::present_overlay("QuickModal")),
            button("on_click", EventAction::present_overlay("FilterSheet")),
            button("on_click", EventAction::present_overlay("NavDrawer")),
            button("on_click", EventAction::present_overlay("Onboarding")),
            button("on_click", EventAction::present_overlay("CustomModal")),
            button("on_click", EventAction::present_overlay("CustomSheet")),
            button("on_click", EventAction::present_overlay("CustomDrawer")),
            button("on_click", EventAction::present_overlay("StrictModal")),
            button(
                "on_click",
                EventAction::present_overlay_as("FlexOverlay", Some(ScreenPresentation::sheet())),
            ),
        ]);

        // Detail page with NavigateBack button
        let mut detail = Screen::new("Detail");
        detail
            .root
            .children
            .push(button("on_click", EventAction::navigate_back()));

        // 4 sugar overlays (lumina-ui sugar defaults + default dismiss_on_backdrop)
        let quick_modal = Screen::new_overlay(
            "QuickModal",
            ScreenPresentation::Modal {
                max_width: None,
                max_height: None,
            },
        );
        let filter_sheet = Screen::new_overlay("FilterSheet", ScreenPresentation::sheet());
        let nav_drawer = Screen::new_overlay(
            "NavDrawer",
            ScreenPresentation::drawer(DrawerEdgeKind::Leading, 280.0),
        );
        let onboarding = Screen::new_overlay("Onboarding", ScreenPresentation::Fullscreen);

        // 3 non-default overlays → `.present(&state.ui.<vis>, Presentation::..., ...)`
        let custom_modal = Screen::new_overlay(
            "CustomModal",
            ScreenPresentation::Modal {
                max_width: Some(420.0),
                max_height: Some(360.0),
            },
        );
        let custom_sheet = Screen::new_overlay(
            "CustomSheet",
            ScreenPresentation::Sheet {
                detent: Some(SheetDetent::Fraction(0.6)),
                grabber: false,
            },
        );
        let custom_drawer = Screen::new_overlay(
            "CustomDrawer",
            ScreenPresentation::drawer(DrawerEdgeKind::Trailing, 340.0),
        );

        // Explicit dismiss_on_backdrop override → `Presented::new(...).dismiss_on_backdrop(false)`
        let mut strict_modal = Screen::new_overlay("StrictModal", ScreenPresentation::modal());
        strict_modal.dismiss_on_backdrop = Some(false);

        // Dynamic per-action presentation override → `Signal<Presentation>`
        let flex_overlay = Screen::new_overlay("FlexOverlay", ScreenPresentation::modal());

        project.screens = vec![
            home,
            detail,
            quick_modal,
            filter_sheet,
            nav_drawer,
            onboarding,
            custom_modal,
            custom_sheet,
            custom_drawer,
            strict_modal,
            flex_overlay,
        ];

        let generated = generate(&project).expect("overlay project must export");

        // NavigateBack lowers to guard-aware `nav.back();`
        assert!(generated.ui_rs.contains("nav.back();"));

        // UiState owns visibility signals and dynamic presentation signal
        assert!(
            generated
                .ui_rs
                .contains("pub quick_modal_visible: Signal<bool>,")
        );
        assert!(
            generated
                .ui_rs
                .contains("pub filter_sheet_visible: Signal<bool>,")
        );
        assert!(
            generated
                .ui_rs
                .contains("pub flex_overlay_presentation: Signal<Presentation>,")
        );

        // Sugar modifiers
        assert!(
            generated
                .ui_rs
                .contains(".modal(&state.ui.quick_modal_visible,")
        );
        assert!(
            generated
                .ui_rs
                .contains(".sheet(&state.ui.filter_sheet_visible,")
        );
        assert!(
            generated
                .ui_rs
                .contains(".drawer(DrawerEdge::Leading, &state.ui.nav_drawer_visible,")
        );
        assert!(
            generated
                .ui_rs
                .contains(".fullscreen_cover(&state.ui.onboarding_visible,")
        );

        // General `.present` for non-default properties
        assert!(generated.ui_rs.contains("Presentation::Modal {"));
        assert!(generated.ui_rs.contains("Presentation::Sheet {"));
        assert!(
            generated
                .ui_rs
                .contains("Presentation::drawer(DrawerEdge::Trailing, 340.0)")
        );

        // Explicit dismiss_on_backdrop override uses `Presented::new`
        assert!(
            generated
                .ui_rs
                .contains("Presented::new(&state.ui.strict_modal_visible)")
        );
        assert!(generated.ui_rs.contains(".dismiss_on_backdrop(false)"));

        // DismissOverlay inside overlay lowers to `vis.set(false)`
        assert!(generated.ui_rs.contains("vis.set(true)"));
        assert!(generated.ui_rs.contains("vis.set(false)"));

        // Every generated file must be rustfmt-clean!
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "overlay {name} must be rustfmt-clean");
            }
        }
    }

    #[test]
    fn broken_present_overlay_ref_is_export_error() {
        let mut project = Project::new("BrokenOv");
        project.screens[0].root.children.push(button(
            "on_click",
            EventAction::present_overlay("NoSuchOverlay"),
        ));
        let err = generate(&project).expect_err("dangling PresentOverlay must fail export");
        assert!(matches!(err, ExportError::BrokenNavRef { .. }));
    }

    #[test]
    fn node_states_export_enum_match_manifest_and_rustfmt() {
        let mut project = Project::new("StatesDemo");
        let task_list = parent(
            named("Task List", Widget::VStack { gap: Some(8.0) }),
            vec![node(Widget::Label {
                text: "3 tasks".to_string(),
            })],
        )
        .with_state(
            "loading",
            node(Widget::Spinner {
                label: Some("Loading...".to_string()),
                size: None,
            }),
        )
        .with_state(
            "empty",
            node(Widget::Label {
                text: "No tasks yet".to_string(),
            }),
        )
        .with_state(
            "error",
            parent(
                node(Widget::VStack { gap: Some(4.0) }),
                vec![
                    node(Widget::Label {
                        text: "Something went wrong".to_string(),
                    }),
                    wired(
                        node(Widget::Button {
                            text: "Retry".to_string(),
                            variant: ButtonVariant::Primary,
                            icon: None,
                        }),
                        "on_click",
                        EventAction::handler("RetryLoadTasks"),
                    ),
                ],
            ),
        );
        project.screens[0].root.children.push(task_list);

        let generated = generate(&project).expect("node states export must succeed");
        assert!(generated.ui_rs.contains("pub enum TaskListState {"));
        assert!(generated.ui_rs.contains("Default,"));
        assert!(generated.ui_rs.contains("Empty,"));
        assert!(generated.ui_rs.contains("Error,"));
        assert!(generated.ui_rs.contains("Loading,"));
        assert!(
            generated
                .ui_rs
                .contains("pub task_list_state: Signal<TaskListState>,")
        );
        assert!(
            generated
                .ui_rs
                .contains("task_list_state: Signal::new(TaskListState::Default),")
        );
        assert!(
            generated
                .ui_rs
                .contains("match state.ui.task_list_state.get() {")
        );
        assert!(generated.ui_rs.contains("TaskListState::Default =>"));
        assert!(generated.ui_rs.contains("TaskListState::Loading =>"));
        assert!(generated.ui_rs.contains("TaskListState::Error =>"));
        assert!(generated.ui_rs.contains("TaskListState::Empty =>"));
        assert!(
            generated
                .ui_rs
                .contains("crate::app::retry_load_tasks(&state)")
        );
        assert!(
            generated
                .app_rs
                .contains("pub fn retry_load_tasks(_state: &AppState)")
        );

        assert_eq!(generated.manifest.node_states.len(), 1);
        assert_eq!(generated.manifest.node_states[0].enum_name, "TaskListState");
        assert_eq!(
            generated.manifest.node_states[0].field_name,
            "task_list_state"
        );
        assert_eq!(
            generated.manifest.node_states[0].variants,
            vec!["Empty", "Error", "Loading"]
        );

        // Re-export diff detects variant change and state removal.
        let mut updated_project = project.clone();
        updated_project.screens[0].root.children[0]
            .states
            .remove("empty");
        let updated = generate(&updated_project).unwrap();
        let changes = diff(&generated.manifest, &updated.manifest);
        assert!(changes.iter().any(|c| matches!(
            c,
            ExportChange::NodeStateVariantsChanged { enum_name, variants }
                if enum_name == "TaskListState" && variants == &["Error", "Loading"]
        )));

        let mut cleared_project = project.clone();
        cleared_project.screens[0].root.children[0].states.clear();
        let cleared = generate(&cleared_project).unwrap();
        let removed_changes = diff(&generated.manifest, &cleared.manifest);
        assert!(removed_changes.iter().any(|c| matches!(
            c,
            ExportChange::NodeStateRemoved { enum_name, field_name }
                if enum_name == "TaskListState" && field_name == "task_list_state"
        )));

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "node-states {name} must be rustfmt-clean");
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn assets_export_deduplicates_images_and_icons_and_writes_assets_dir() {
        let proj_dir = std::env::temp_dir().join(format!(
            "lumina-builder-export-assets-src-{}",
            uuid::Uuid::new_v4()
        ));
        let export_dir = std::env::temp_dir().join(format!(
            "lumina-builder-export-assets-out-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(proj_dir.join("assets")).unwrap();
        // Minimal 1x1 PNG bytes.
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        std::fs::write(proj_dir.join("assets/hero.png"), png_bytes).unwrap();
        std::fs::write(
            proj_dir.join("assets/logo.svg"),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><rect width=\"16\" height=\"16\" fill=\"#fff\"/></svg>",
        )
        .unwrap();

        let mut project = Project::new("Asset Showcase");
        project.screens[0].root.children.extend([
            // Two images sharing the exact same source -> one include_bytes!
            node(Widget::Image {
                source: "assets/hero.png".into(),
                fit: Some(crate::description::ImageFit::Contain),
                alt: "Hero 1".into(),
                tint: Some(ColorValue::hex("#3B82F6")),
                corner_radius: Some(8.0),
                playing: true,
                loop_mode: None,
            }),
            node(Widget::Image {
                source: "assets/hero.png".into(),
                fit: Some(crate::description::ImageFit::Cover),
                alt: "Hero 2".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }),
            // SVG image
            node(Widget::Image {
                source: "assets/logo.svg".into(),
                fit: Some(crate::description::ImageFit::Contain),
                alt: "Logo".into(),
                tint: None,
                corner_radius: Some(4.0),
                playing: true,
                loop_mode: None,
            }),
            // Multiple widgets sharing the same bundled icon -> one include_bytes!
            node(Widget::Icon {
                name: "lucide:save".into(),
                size: Some(20.0),
                color: Some(ColorValue::hex("#2563EB")),
            }),
            node(Widget::Button {
                text: "Save".into(),
                variant: ButtonVariant::Primary,
                icon: Some("save".into()),
            }),
            node(Widget::IconButton {
                icon: "material:home".into(),
                label: "Home".into(),
                size: Some(18.0),
            }),
            node(Widget::Menu {
                items: vec!["Copy".into(), "Paste".into()],
                item_icons: vec![Some("lucide:copy".into()), None],
            }),
        ]);

        let generated = generate_with_assets(&project, Some(&proj_dir)).unwrap();
        // Expect 2 images (hero.png, logo.svg) + 3 icons (lucide_save, material_home, lucide_copy) = 5 deduplicated assets.
        assert_eq!(
            generated.assets.len(),
            5,
            "assets: {:?}",
            generated.assets.iter().map(|(p, _)| p).collect::<Vec<_>>()
        );
        assert_eq!(
            generated
                .ui_rs
                .matches("include_bytes!(\"../assets/hero.png\")")
                .count(),
            1,
            "duplicate image references must share one include_bytes!"
        );
        assert_eq!(
            generated
                .ui_rs
                .matches("include_bytes!(\"../assets/icons/lucide_save.svg\")")
                .count(),
            1,
            "duplicate icon references must share one include_bytes!"
        );
        assert!(generated.ui_rs.contains("image_bytes(ASSET_IMG_HERO)"));
        assert!(generated.ui_rs.contains("fn tint_filter("));
        assert!(generated.ui_rs.contains("svg_image(ASSET_IMG_LOGO, false)"));
        assert!(
            generated
                .ui_rs
                .contains("IconSource::Svg(ASSET_ICON_LUCIDE_SAVE)")
        );
        assert!(
            generated
                .ui_rs
                .contains("IconSource::Svg(ASSET_ICON_MATERIAL_HOME)")
        );

        // Verify rustfmt-cleanliness.
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "asset export {name} must be rustfmt-clean");
            }
        }

        // Verify write_to_dir writes all files into `<export_dir>/assets/`.
        let report = write_to_dir(&export_dir, &generated).unwrap();
        assert!(export_dir.join("assets/hero.png").is_file());
        assert!(export_dir.join("assets/logo.svg").is_file());
        assert!(export_dir.join("assets/icons/lucide_save.svg").is_file());
        assert!(export_dir.join("assets/icons/material_home.svg").is_file());
        assert!(export_dir.join("assets/icons/lucide_copy.svg").is_file());
        let notices_path = export_dir.join(THIRD_PARTY_NOTICES_REL_PATH);
        assert!(notices_path.is_file());
        let notices = std::fs::read_to_string(&notices_path).unwrap();
        assert!(notices.contains("Inter Font Family (SIL Open Font License 1.1)"));
        assert!(notices.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
        assert!(notices.contains("Feather Icons (MIT License)"));
        assert!(notices.contains("Lucide Icons (ISC License)"));
        assert!(notices.contains("Google Material Icons"));
        assert_eq!(
            report.action_for(THIRD_PARTY_NOTICES_REL_PATH),
            Some(FileWriteAction::Created)
        );
        assert_eq!(
            report.action_for("assets/hero.png"),
            Some(FileWriteAction::Created)
        );

        let _ = std::fs::remove_dir_all(&proj_dir);
        let _ = std::fs::remove_dir_all(&export_dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn write_to_dir_emits_and_updates_third_party_notices_across_reexports() {
        let export_dir = std::env::temp_dir().join(format!(
            "lumina_builder_notices_reexport_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&export_dir);

        // First export: no bundled icons -> Inter SIL OFL 1.1 only.
        let mut project = minimal_project();
        let first_gen = generate(&project).unwrap();
        let first_report = write_to_dir(&export_dir, &first_gen).unwrap();
        assert!(!first_report.is_reexport);
        assert_eq!(
            first_report.action_for(THIRD_PARTY_NOTICES_REL_PATH),
            Some(FileWriteAction::Created)
        );
        let notices_path = export_dir.join(THIRD_PARTY_NOTICES_REL_PATH);
        let first_text = std::fs::read_to_string(&notices_path).unwrap();
        assert!(first_text.contains("Inter Font Family (SIL Open Font License 1.1)"));
        assert!(first_text.contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007"));
        assert!(!first_text.contains("Feather Icons"));
        assert!(!first_text.contains("Google Material Icons"));
        assert!(export_dir.join(MANIFEST_FILENAME).is_file());

        // Re-export after adding bundled lucide + material icons -> notice file
        // is overwritten with all three sections and manifest tracks cleanly.
        project.screens[0].root.children.push(node(Widget::Icon {
            name: "lucide:save".into(),
            size: Some(16.0),
            color: None,
        }));
        project.screens[0].root.children.push(node(Widget::Icon {
            name: "material:home".into(),
            size: Some(16.0),
            color: None,
        }));
        let second_gen = generate(&project).unwrap();
        let second_report = write_to_dir(&export_dir, &second_gen).unwrap();
        assert!(second_report.is_reexport);
        assert_eq!(
            second_report.action_for(THIRD_PARTY_NOTICES_REL_PATH),
            Some(FileWriteAction::Overwritten)
        );
        assert_eq!(
            second_report.action_for("src/app.rs"),
            Some(FileWriteAction::Preserved)
        );
        let second_text = std::fs::read_to_string(&notices_path).unwrap();
        assert!(second_text.contains("Inter Font Family (SIL Open Font License 1.1)"));
        assert!(second_text.contains("Feather Icons (MIT License)"));
        assert!(second_text.contains("Lucide Icons (ISC License)"));
        assert!(second_text.contains("Google Material Icons"));

        let _ = std::fs::remove_dir_all(&export_dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn animated_gif_export_uses_lean_raster_images_and_emits_playback_overrides() {
        use crate::description::{ImageFit, ImageLoopMode};

        let tmp =
            std::env::temp_dir().join(format!("lumina_builder_anim_export_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("assets")).unwrap();
        std::fs::write(tmp.join("assets/loader.gif"), b"GIF89a").unwrap();

        let mut project = Project::new("Anim Export");
        project.screens[0].root.children.extend([
            // Default auto-playing GIF: omits `.playing(...)` and `.loop_mode(...)`.
            node(Widget::Image {
                source: "assets/loader.gif".into(),
                fit: Some(ImageFit::Contain),
                alt: "Auto Spinner".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: None,
            }),
            // Paused GIF with explicit PingPong loop mode.
            node(Widget::Image {
                source: "assets/loader.gif".into(),
                fit: Some(ImageFit::Cover),
                alt: "Paused Bounce".into(),
                tint: None,
                corner_radius: None,
                playing: false,
                loop_mode: Some(ImageLoopMode::PingPong),
            }),
            // Finite repeat count.
            node(Widget::Image {
                source: "assets/loader.gif".into(),
                fit: None,
                alt: "Three Loops".into(),
                tint: None,
                corner_radius: None,
                playing: true,
                loop_mode: Some(ImageLoopMode::Repeat(3)),
            }),
        ]);

        let generated = generate_with_assets(&project, Some(&tmp)).unwrap();

        assert!(
            generated.cargo_toml.contains("\"raster-images\""),
            "GIF export should enable lean raster-images: {}",
            generated.cargo_toml
        );
        assert!(
            !generated.cargo_toml.contains("\"raster-images-extra\""),
            "GIF export must not pull raster-images-extra: {}",
            generated.cargo_toml
        );
        assert!(
            generated.ui_rs.contains("LoopMode"),
            "ui.rs should import LoopMode when loop_mode overrides are emitted"
        );
        assert_eq!(
            generated.ui_rs.matches(".playing(false)").count(),
            1,
            "only paused image should emit .playing(false): {}",
            generated.ui_rs
        );
        assert!(generated.ui_rs.contains(".loop_mode(LoopMode::PingPong)"));
        assert!(generated.ui_rs.contains(".loop_mode(LoopMode::Repeat(3))"));

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    src, &formatted,
                    "animated export {name} must be rustfmt-clean"
                );
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn texture_mask_export_emits_shorthand_config_and_enables_raster_images() {
        use crate::description::{TextureMaskFit, TextureMaskMode, TextureMaskStyle};

        let tmp =
            std::env::temp_dir().join(format!("lumina_builder_mask_export_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("assets")).unwrap();
        let png_bytes = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        std::fs::write(tmp.join("assets/circle_mask.png"), png_bytes).unwrap();

        let mut project = Project::new("Mask Export");
        // No Widget::Image anywhere — only NodeStyle::texture_mask on Panels!
        let mut simple_card = node(Widget::Panel { glass: None });
        simple_card.style.texture_mask = Some(TextureMaskStyle::new("assets/circle_mask.png"));

        let mut custom_card = node(Widget::Panel { glass: None });
        custom_card.style.texture_mask = Some(TextureMaskStyle {
            source: "assets/circle_mask.png".into(),
            fit: TextureMaskFit::Contain,
            mode: TextureMaskMode::Luminance,
            offset: [8.0, -4.0],
            invert: true,
            blur_radius: 12.0,
        });

        project.screens[0]
            .root
            .children
            .extend([simple_card, custom_card]);

        let generated = generate_with_assets(&project, Some(&tmp)).unwrap();

        assert!(
            generated.cargo_toml.contains("\"raster-images\""),
            "texture mask export should enable raster-images even without Widget::Image: {}",
            generated.cargo_toml
        );
        assert!(
            !generated.cargo_toml.contains("\"raster-images-extra\""),
            "PNG texture mask must not pull raster-images-extra: {}",
            generated.cargo_toml
        );
        assert_eq!(
            generated.assets.len(),
            1,
            "shared mask PNG should be deduplicated to a single embedded asset"
        );
        assert!(
            generated
                .ui_rs
                .contains(".texture_mask_image(ASSET_IMG_CIRCLE_MASK)"),
            "default mask should emit concise .texture_mask_image(...): {}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains(".texture_mask_image_config("),
            "configured mask should emit .texture_mask_image_config(...): {}",
            generated.ui_rs
        );
        assert!(generated.ui_rs.contains("TextureMaskConfig::default()"));
        assert!(generated.ui_rs.contains(".fit(MaskFit::Contain)"));
        assert!(generated.ui_rs.contains(".luminance()"));
        assert!(generated.ui_rs.contains(".offset(8.0, -4.0)"));
        assert!(generated.ui_rs.contains(".invert()"));
        assert!(generated.ui_rs.contains(".blur(12.0)"));

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    src, &formatted,
                    "texture mask export {name} must be rustfmt-clean"
                );
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn responsive_breakpoints_and_overrides_export_rustfmt_clean() {
        use crate::description::{
            Dimension, Edges, ProjectBreakpoints, ResponsiveSizeClass, StackDirection,
        };

        let mut project = Project::new("ResponsiveExport");
        project.breakpoints = ProjectBreakpoints {
            compact: 540.0,
            expanded: 1120.0,
        };
        project.min_window_size = Some([320.0, 480.0]);

        // Sidebar hidden on Compact
        let mut sidebar = named(
            "Sidebar",
            Widget::Label {
                text: "Navigation".into(),
            },
        );
        sidebar.style.width = Some(Dimension::Px(220.0));
        sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.hidden = Some(true);
        });

        // Heading scales tier down on Compact
        let mut heading = named(
            "Heading",
            Widget::Label {
                text: "Dashboard".into(),
            },
        );
        heading.style.text_tier = Some(TextTier::Title);
        heading.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.style.text_tier = Some(TextTier::Subheading);
        });

        // Main shell flips HStack → VStack on Compact and tightens gap + padding
        let mut shell = parent(
            named("Shell", Widget::HStack { gap: Some(24.0) }),
            vec![sidebar, heading],
        );
        shell.style.padding = Some(Edges::Uniform(24.0));
        shell.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.direction = Some(StackDirection::Vertical);
            ov.gap = Some(8.0);
            ov.style.padding = Some(Edges::Uniform(12.0));
        });
        project.screens[0].root = shell;

        let generated = generate(&project).expect("responsive export succeeds");

        // main.rs emits custom breakpoints and min_size
        assert!(
            generated.main_rs.contains(".min_size(320, 480)"),
            "main.rs:\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains(".breakpoints(540.0, 1120.0)"),
            "main.rs:\n{}",
            generated.main_rs
        );

        // ui.rs emits width_class() for child visibility, layout direction, style, and label tier
        assert!(
            generated
                .ui_rs
                .contains("if width_class() != SizeClass::Compact"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("match width_class()"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("vstack(children)"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("hstack(children)"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("TextTier::Subheading"),
            "ui.rs:\n{}",
            generated.ui_rs
        );

        // Every generated file must be rustfmt-clean
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    src, &formatted,
                    "responsive export {name} must be rustfmt-clean"
                );
            }
        }
    }

    #[test]
    fn repeater_export_with_bindings_item_args_and_rustfmt() {
        use crate::description::{
            ButtonVariant, ConfirmationGuard, EventAction, GuardVariant, RepeaterBinding,
            ToastReaction, ToastVariant, Widget, WidgetNode,
        };

        let mut project = Project::new("RepeaterApp");
        let row = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_name("Param Row")
            .with_child(
                WidgetNode::new(Widget::Label {
                    text: "Label".into(),
                })
                .with_binding("text", "param.name"),
            )
            .with_child(
                WidgetNode::new(Widget::Slider {
                    min: 0.0,
                    max: 1.0,
                    value: 0.5,
                    step: None,
                })
                .with_binding("value", "param.value")
                .with_binding("min", "param.min")
                .with_binding("max", "param.max")
                .with_event("on_change", "ParamChanged"),
            )
            .with_child(
                WidgetNode::new(Widget::Checkbox {
                    label: "Active".into(),
                    checked: false,
                })
                .with_binding("label", "param.name")
                .with_binding("checked", "param.enabled"),
            )
            .with_child({
                let mut btn = WidgetNode::new(Widget::Button {
                    text: "Delete".into(),
                    variant: ButtonVariant::Danger,
                    icon: None,
                });
                btn.events.insert(
                    "on_click".into(),
                    EventAction::handler_with_args("DeleteParam", vec!["param.id".into()]),
                );
                btn
            });

        let repeater = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_name("Parameters")
            .with_repeater(RepeaterBinding {
                collection: "state.parameters".into(),
                item_var: "param".into(),
                key: Some("id".into()),
                sample_data: Some(vec![
                    serde_json::json!({
                        "id": "p1",
                        "name": "Gain",
                        "value": 0.75,
                        "min": 0.0,
                        "max": 1.0,
                        "enabled": true
                    }),
                    serde_json::json!({
                        "id": "p2",
                        "name": "Cutoff",
                        "value": 0.3,
                        "min": 0.0,
                        "max": 1.0,
                        "enabled": false
                    }),
                ]),
                sample_count: 3,
            })
            .with_child(row);

        project.screens[0].root =
            WidgetNode::new(Widget::VStack { gap: Some(16.0) }).with_child(repeater);
        project.confirmation_guards.insert(
            "DeleteParam".into(),
            ConfirmationGuard {
                title: "Delete parameter?".into(),
                message: "This cannot be undone.".into(),
                variant: GuardVariant::Confirm,
                confirm_label: Some("Delete".into()),
                cancel_label: None,
                destructive: true,
                cancel_event: None,
            },
        );
        project.toast_reactions.insert(
            "DeleteParam".into(),
            ToastReaction {
                text: "Parameter removed".into(),
                variant: ToastVariant::Info,
                duration_secs: 3.0,
                action: None,
            },
        );

        let generated = generate(&project).unwrap();
        assert!(generated.ui_rs.contains(".parameters"));
        assert!(generated.ui_rs.contains(".get()"));
        assert!(generated.ui_rs.contains(".into_iter()"));
        assert!(generated.ui_rs.contains(".map(|param|"));
        assert!(generated.ui_rs.contains(".collect::<Vec<_>>()"));
        assert!(
            generated
                .ui_rs
                .contains("component(format!(\"main.param.{}\", param.id),")
        );
        assert!(generated.ui_rs.contains("label(&param.name)"));
        assert!(generated.ui_rs.contains("slider(&param.value)"));
        assert!(generated.ui_rs.contains(".range(param.min, param.max)"));
        assert!(
            generated
                .ui_rs
                .contains("checkbox(param.enabled, &param.name)")
        );
        assert!(generated.ui_rs.contains("let id = param.id.clone();"));
        assert!(
            generated
                .ui_rs
                .contains("fire_delete_param(&state, id.clone())")
        );
        assert!(generated.app_rs.contains("pub struct ParamItem"));
        assert!(
            generated
                .app_rs
                .contains("pub parameters: Signal<Vec<ParamItem>>")
        );
        assert!(
            generated
                .app_rs
                .contains("parameters: Signal::new(Vec::new())")
        );
        assert!(
            generated
                .app_rs
                .contains("pub fn delete_param(_state: &AppState, _id: String)")
        );

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    src, &formatted,
                    "repeater export {name} must be rustfmt-clean"
                );
            }
        }
    }

    #[test]
    fn custom_widget_manifest_and_slot_export_is_rustfmt_clean() {
        use std::collections::BTreeMap;

        use crate::custom_widgets::{CustomPropDef, CustomWidgetManifest, CustomWidgetRegistry};
        use crate::description::{RepeaterBinding, Widget, WidgetNode};

        let mut registry = CustomWidgetRegistry::new();
        let mut prop_defs = BTreeMap::new();
        prop_defs.insert(
            "height".into(),
            CustomPropDef::F32 {
                default: 300.0,
                min: Some(100.0),
                max: Some(800.0),
                step: Some(10.0),
            },
        );
        prop_defs.insert(
            "theme".into(),
            CustomPropDef::Enum {
                options: vec!["light".into(), "dark".into()],
                default: Some("dark".into()),
                rust_type: Some("ChartTheme".into()),
            },
        );
        prop_defs.insert("show_volume".into(), CustomPropDef::Bool { default: true });
        prop_defs.insert(
            "symbol".into(),
            CustomPropDef::String {
                default: "BTC-USD".into(),
            },
        );
        registry.insert(CustomWidgetManifest {
            name: "CandlestickChart".into(),
            properties: prop_defs,
            preview: None,
            constructor: "my_chart_lib::candlestick".into(),
            constructor_args: vec!["&state.prices".into()],
        });

        let mut props = BTreeMap::new();
        props.insert("height".into(), serde_json::json!(320.0));
        props.insert("theme".into(), serde_json::json!("dark"));
        props.insert("show_volume".into(), serde_json::json!(true));

        let chart_in_repeater = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.charts".into(),
                item_var: "chart".into(),
                key: None,
                sample_data: None,
                sample_count: 2,
            })
            .with_child(
                WidgetNode::new(Widget::Custom {
                    type_name: "CandlestickChart".into(),
                    properties: props,
                })
                .with_binding("symbol", "chart.symbol"),
            );
        let slot_node = WidgetNode::new(Widget::Custom {
            type_name: "VideoSurface".into(),
            properties: BTreeMap::new(),
        });

        let mut project = Project::new("CustomWidgetsApp");
        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_child(chart_in_repeater)
            .with_child(slot_node);

        let generated = generate_with_custom_widgets(
            &project,
            &registry,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .unwrap();
        assert!(
            generated
                .ui_rs
                .contains("my_chart_lib::candlestick(&state.prices)")
        );
        assert!(generated.ui_rs.contains(".height(320.0)"));
        assert!(generated.ui_rs.contains(".show_volume(true)"));
        assert!(generated.ui_rs.contains(".symbol(&chart.symbol)"));
        assert!(generated.ui_rs.contains(".theme(ChartTheme::Dark)"));
        assert!(
            generated
                .ui_rs
                .contains("crate::slots::video_surface(state)")
        );
        assert!(generated.main_rs.contains("mod slots;"));
        let slots_src = generated.slots_rs.as_deref().expect("slots.rs generated");
        assert!(slots_src.contains("pub fn video_surface(_state: &AppState) -> View"));

        for (name, src) in [
            ("ui.rs", generated.ui_rs.as_str()),
            ("app.rs", generated.app_rs.as_str()),
            ("slots.rs", slots_src),
            ("main.rs", generated.main_rs.as_str()),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    src, &formatted,
                    "custom widget export {name} must be rustfmt-clean"
                );
            }
        }

        // Verify write_to_dir writes src/slots.rs on first export and preserves user edits on re-export.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let out_dir = std::env::temp_dir().join(format!(
                "lumina-builder-slots-export-{}",
                uuid::Uuid::new_v4()
            ));
            let first = write_to_dir(&out_dir, &generated).unwrap();
            assert_eq!(
                first.action_for("src/slots.rs"),
                Some(FileWriteAction::Created)
            );
            std::fs::write(out_dir.join("src/slots.rs"), "// user custom slot code\n").unwrap();
            let second = write_to_dir(&out_dir, &generated).unwrap();
            assert_eq!(
                second.action_for("src/slots.rs"),
                Some(FileWriteAction::Preserved)
            );
            assert_eq!(
                std::fs::read_to_string(out_dir.join("src/slots.rs")).unwrap(),
                "// user custom slot code\n"
            );
            let _ = std::fs::remove_dir_all(&out_dir);
        }
    }

    #[test]
    fn control_size_export_emits_with_control_size_static_and_responsive_rustfmt_clean() {
        use crate::description::{
            ButtonVariant, ControlSize, ResponsiveSizeClass, Widget, WidgetNode,
        };

        let mut container = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        container.style.control_size = Some(ControlSize::Small);
        container.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
            ov.style.control_size = Some(ControlSize::Large);
        });

        let mut cta = WidgetNode::new(Widget::Button {
            text: "Continue".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        cta.style.control_size = Some(ControlSize::Large);

        let root = container.with_child(cta);
        let mut proj = Project::new("Size Export");
        proj.screens[0].root = root;

        let generated = generate(&proj).expect("control_size export succeeds");
        assert!(
            generated.ui_rs.contains("with_control_size("),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("ControlSize::Small"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("ControlSize::Large"),
            "ui.rs:\n{}",
            generated.ui_rs
        );
        if let Some(formatted) = rustfmt(&generated.ui_rs) {
            assert_eq!(
                generated.ui_rs, formatted,
                "control_size export ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn taskflow_glass_adaptive_export_pairs_themes_clips_shell_elevates_modal_and_adapts_presets() {
        use crate::description::{AppTheme, MaterialPreset, MaterialRef, Widget, WidgetNode};

        let mut proj = crate::workspace::sample_project();
        proj.set_adaptive_builtin_theme(AppTheme::GlassLight);
        // Also exercise a GlassRegular preset in an adaptive project.
        let mut glass_badge_host = WidgetNode::new(Widget::Panel { glass: None });
        glass_badge_host.style.material = Some(MaterialRef::Preset(MaterialPreset::GlassRegular));
        proj.screens[0].root.children.push(glass_badge_host);

        let generated = generate(&proj).expect("TaskFlow adaptive glass export succeeds");

        // 1. Adaptive theme pairs GlassTheme::light() and GlassTheme::dark() (not ObsidianTheme).
        assert!(
            generated.main_rs.contains("GlassTheme::light()")
                && generated.main_rs.contains("GlassTheme::dark()"),
            "main.rs must pair Glass Light & Dark:\n{}",
            generated.main_rs
        );
        assert!(
            !generated.main_rs.contains("ObsidianTheme"),
            "main.rs must not leave ObsidianTheme paired:\n{}",
            generated.main_rs
        );

        // 2. Shell-scoped NavigationStack clips page transitions to the RouteOutlet bounds.
        assert!(
            generated.ui_rs.contains(".clip_to_bounds(true)"),
            "shell-wrapped NavigationStack must set .clip_to_bounds(true)"
        );

        // 3. New Task modal exports explicit max_width: Some(420.0) and elevates its root panel.
        assert!(
            generated.ui_rs.contains("max_width: Some(420.0),"),
            "New Task modal must export explicit 420px max_width"
        );
        let new_task_fn_start = generated
            .ui_rs
            .find("fn new_task_view(")
            .expect("new_task_view emitted");
        let new_task_fn = &generated.ui_rs[new_task_fn_start..];
        let new_task_fn_end = new_task_fn.find("\nfn ").unwrap_or(new_task_fn.len());
        let new_task_body = &new_task_fn[..new_task_fn_end];
        assert!(
            new_task_body.contains(".variant(PanelVariant::Elevated)"),
            "new_task_view root panel must use PanelVariant::Elevated:\n{new_task_body}"
        );

        // 4. Adaptive presets resolve at runtime via preferences().color_scheme.
        assert!(
            generated
                .ui_rs
                .contains("fn preset_elevated_card_material() -> Material"),
            "adaptive ElevatedCard must emit a deduplicated helper fn"
        );
        assert!(
            generated
                .ui_rs
                .contains("if preferences().color_scheme.is_dark()"),
            "adaptive preset helper must branch on preferences().color_scheme.is_dark()"
        );
        assert!(
            generated
                .ui_rs
                .contains("Material::glass(GlassVariant::Regular, preferences().color_scheme)"),
            "adaptive GlassRegular must pass preferences().color_scheme"
        );

        // 5. Generated main.rs must be rustfmt-clean and ui.rs must parse cleanly in rustfmt.
        if let Some(formatted_main) = rustfmt(&generated.main_rs) {
            assert_eq!(
                generated.main_rs, formatted_main,
                "TaskFlow adaptive glass main.rs must be rustfmt-clean"
            );
            assert!(
                rustfmt(&generated.ui_rs).is_some(),
                "TaskFlow adaptive glass ui.rs must be syntactically valid Rust"
            );
        }
    }

    fn reusable_components_project() -> Project {
        use crate::description::{
            BadgeVariant, ButtonVariant, ColorValue, ComponentDef, ComponentEventDef,
            ComponentPropDef, ComponentPropValue, EventAction, RepeaterBinding, Screen, Widget,
            WidgetNode,
        };

        // 1. Stateless component with String, Bool (visible), F32, Color, Icon props + single-use event.
        let mut badge_tile = ComponentDef::new("Metric Badge");
        badge_tile.description = "Stateless KPI badge with optional alert pill".into();
        badge_tile.props = vec![
            ComponentPropDef::string("label", "Metric"),
            ComponentPropDef::bool("show_pill", true),
            ComponentPropDef::f32("progress", 0.5),
            ComponentPropDef::color("accent", ColorValue::token("primary")),
            ComponentPropDef::icon("glyph", "star"),
        ];
        badge_tile.events = vec![ComponentEventDef::new("on_inspect")];
        let mut inspect_btn = WidgetNode::new(Widget::Button {
            text: "Inspect".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        inspect_btn.events.insert(
            "on_click".into(),
            EventAction::component_event("on_inspect"),
        );
        badge_tile.root = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_binding("style.background", "props.accent")
            .with_child(
                WidgetNode::new(Widget::Icon {
                    name: "star".into(),
                    size: Some(16.0),
                    color: None,
                })
                .with_binding("name", "props.glyph"),
            )
            .with_child(
                WidgetNode::new(Widget::Label {
                    text: "Metric".into(),
                })
                .with_binding("text", "props.label"),
            )
            .with_child(
                WidgetNode::new(Widget::Badge {
                    text: "LIVE".into(),
                    variant: BadgeVariant::Default,
                })
                .with_binding("visible", "props.show_pill"),
            )
            .with_child(
                WidgetNode::new(Widget::ProgressBar {
                    value: 0.5,
                    label: None,
                    indeterminate: false,
                })
                .with_binding("value", "props.progress"),
            )
            .with_child(inspect_btn);
        let badge_tile_id = badge_tile.id.clone();

        // 2. Stateful slotted component with multi-use exposed event + nested Metric Badge!
        let mut task_card = ComponentDef::new("Task Card");
        task_card.description = "Reusable stateful card with slot and nested badge".into();
        task_card.props = vec![
            ComponentPropDef::string("title", "Untitled"),
            ComponentPropDef::bool("urgent", false),
            ComponentPropDef::color("tint", ColorValue::hex("#3B82F6")),
        ];
        task_card.events = vec![ComponentEventDef::new("on_open")];

        let mut btn_a = WidgetNode::new(Widget::Button {
            text: "Open".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        btn_a
            .events
            .insert("on_click".into(), EventAction::component_event("on_open"));
        let mut btn_b = WidgetNode::new(Widget::Button {
            text: "Quick View".into(),
            variant: ButtonVariant::Ghost,
            icon: None,
        });
        btn_b
            .events
            .insert("on_click".into(), EventAction::component_event("on_open"));

        let mut nested_badge = WidgetNode::new(Widget::ComponentInstance {
            component_id: badge_tile_id.clone(),
            overrides: std::collections::BTreeMap::new(),
        })
        .with_binding("label", "props.title")
        .with_binding("show_pill", "props.urgent")
        .with_binding("accent", "props.tint");
        nested_badge
            .events
            .insert("on_inspect".into(), EventAction::component_event("on_open"));

        task_card.root = WidgetNode::new(Widget::Panel { glass: None }).with_child(
            WidgetNode::new(Widget::VStack { gap: Some(8.0) })
                .with_child(nested_badge)
                .with_child(
                    WidgetNode::new(Widget::Checkbox {
                        label: "Done".into(),
                        checked: false,
                    })
                    .with_name("DoneToggle"),
                )
                .with_child(WidgetNode::new(Widget::ComponentSlot))
                .with_child(btn_a)
                .with_child(btn_b),
        );
        let task_card_id = task_card.id.clone();

        // Screen with two instances of Task Card + a Repeater instantiating Task Card.
        let mut card_one = WidgetNode::new(Widget::ComponentInstance {
            component_id: task_card_id.clone(),
            overrides: std::collections::BTreeMap::from([
                ("title".into(), ComponentPropValue::String("Alpha".into())),
                ("urgent".into(), ComponentPropValue::Bool(true)),
            ]),
        })
        .with_name("AlphaCard")
        .with_child(WidgetNode::new(Widget::Label {
            text: "Slotted note".into(),
        }));
        card_one
            .events
            .insert("on_open".into(), EventAction::navigate_to("Detail"));

        let mut card_two = WidgetNode::new(Widget::ComponentInstance {
            component_id: task_card_id.clone(),
            overrides: std::collections::BTreeMap::from([(
                "title".into(),
                ComponentPropValue::String("Beta".into()),
            )]),
        })
        .with_name("BetaCard");
        card_two
            .events
            .insert("on_open".into(), EventAction::handler("OpenTask"));

        let row_card = WidgetNode::new(Widget::ComponentInstance {
            component_id: task_card_id,
            overrides: std::collections::BTreeMap::new(),
        })
        .with_binding("title", "task.name")
        .with_binding("urgent", "task.urgent")
        .with_binding("tint", "task.tint");

        let repeater = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.tasks".into(),
                item_var: "task".into(),
                key: Some("id".into()),
                sample_count: 2,
                sample_data: Some(vec![
                    serde_json::json!({ "id": 1, "name": "One", "urgent": true }),
                    serde_json::json!({ "id": 2, "name": "Two", "urgent": false }),
                ]),
            })
            .with_child(row_card);

        let mut home = Screen::new("Home");
        home.is_start = true;
        home.root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_child(card_one)
            .with_child(card_two)
            .with_child(repeater);

        let detail = Screen::new("Detail");

        let mut proj = Project::new("Reusable Components App");
        // Intentionally insert dependent (task_card) before dependency (badge_tile)
        // to exercise topological sorting.
        proj.components = vec![task_card, badge_tile];
        proj.screens = vec![home, detail];
        proj
    }

    #[test]
    fn reusable_components_export_emits_typed_fns_state_structs_slots_events_and_is_rustfmt_clean()
    {
        let proj = reusable_components_project();
        let generated = generate(&proj).expect("reusable components export succeeds");

        // Stateless component emits no state struct and takes no AppState.
        assert!(
            !generated.ui_rs.contains("pub struct MetricBadgeState"),
            "stateless Metric Badge must not emit a state struct:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("fn metric_badge("),
            "metric_badge function must be emitted:\n{}",
            generated.ui_rs
        );
        let metric_start = generated.ui_rs.find("fn metric_badge(").unwrap();
        let task_start = generated.ui_rs.find("fn task_card(").unwrap();
        assert!(
            metric_start < task_start,
            "topological order must emit dependency `metric_badge` before `task_card`"
        );
        let metric_sig = &generated.ui_rs
            [metric_start..generated.ui_rs[metric_start..].find('{').unwrap() + metric_start];
        assert!(
            !metric_sig.contains("AppState") && !metric_sig.contains("MetricBadgeState"),
            "stateless metric_badge signature must omit AppState and state struct: {metric_sig}"
        );
        assert!(
            metric_sig.contains("accent: Color")
                && metric_sig.contains("glyph: IconSource")
                && metric_sig.contains("on_inspect: impl Fn() + 'static"),
            "metric_badge must expose typed props and event callback: {metric_sig}"
        );

        // Stateful slotted component emits companion struct, two UiState fields,
        // Rc::new hoisting for multi-use event, and slot splicing.
        assert!(
            generated.ui_rs.contains("pub struct TaskCardState"),
            "stateful Task Card must emit companion TaskCardState:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("pub home_alpha_card: TaskCardState")
                && generated
                    .ui_rs
                    .contains("pub home_beta_card: TaskCardState"),
            "each non-repeater TaskCard instance must own its own TaskCardState field on UiState:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("let on_open = std::rc::Rc::new(on_open);"),
            "multi-use exposed event on_open must hoist std::rc::Rc::new:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("child_views.extend(children);"),
            "ComponentSlot alongside siblings must splice children via extend:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("&TaskCardState::new()"),
            "stateful component inside repeater must allocate per-row TaskCardState:\n{}",
            generated.ui_rs
        );

        // Repeater item struct in app.rs infers Color / bool / String fields and imports Color.
        assert!(
            generated.app_rs.contains("pub tint: Color,")
                && generated.app_rs.contains("pub urgent: bool,")
                && generated.app_rs.contains("pub name: String,")
                && generated.app_rs.contains("use lumina_ui::prelude::*;"),
            "app.rs repeater scaffold must infer typed component prop fields:\n{}",
            generated.app_rs
        );

        // All generated Rust files must be syntactically valid and rustfmt-clean.
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(
                    *src, formatted,
                    "reusable components exported `{name}` must be rustfmt-clean"
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "shells out to cargo check -D warnings on exported reusable-components crate"]
    fn reusable_components_exported_crate_compiles_with_deny_warnings() {
        let stage = std::env::temp_dir().join(format!(
            "lumina-builder-reusable-comp-check-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage).unwrap();

        let proj = reusable_components_project();
        let generated = generate(&proj).unwrap();
        let crate_dir = stage.join(&generated.crate_name);
        write_to_dir(&crate_dir, &generated).unwrap();

        // Reuse the builder's own target dir deps cache if available for speed, or a dedicated target dir.
        let target_dir = stage.join("target");
        let output = Command::new("cargo")
            .args(["check", "--offline"])
            .current_dir(&crate_dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("RUSTC_WRAPPER", "")
            .env("CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE", "allow")
            .env("RUSTFLAGS", "-D warnings")
            .output()
            .expect("failed to invoke cargo check");

        let ok = output.status.success();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let _ = std::fs::remove_dir_all(&stage);

        assert!(
            ok,
            "exported reusable-components crate failed `cargo check -D warnings`:\n--- ui.rs ---\n{}\n--- app.rs ---\n{}\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
            generated.ui_rs, generated.app_rs,
        );
    }

    #[test]
    fn date_picker_and_calendar_export_codegen_and_feature_selection() {
        let mut dp_proj = Project::new("DateApp");
        dp_proj.screens[0].root.children.push(wired(
            named(
                "Due Date",
                Widget::DatePicker {
                    value: Some("2026-12-19".into()),
                    placeholder: "Pick a date".into(),
                    editable: false,
                    clearable: true,
                    show_today: false,
                    monday_first: true,
                    calendar_system: None,
                    min_date: Some("2026-01-01".into()),
                    max_date: Some("2026-12-31".into()),
                },
            )
            .with_validation(vec![crate::description::ValidationRule::new(
                crate::description::ValidationType::Required,
                "Choose a due date",
            )]),
            "on_change",
            EventAction::handler("DueChanged"),
        ));
        let dp_gen = generate(&dp_proj).expect("date picker export succeeds");
        assert!(
            dp_gen
                .ui_rs
                .contains("DatePickerState::new(CivilDate::new(2026, 12, 19))"),
            "ui.rs:\n{}",
            dp_gen.ui_rs
        );
        assert!(
            dp_gen
                .ui_rs
                .contains("date_picker(&state.ui.main_due_date)"),
            "ui.rs:\n{}",
            dp_gen.ui_rs
        );
        assert!(dp_gen.ui_rs.contains(".editable(false)"));
        assert!(dp_gen.ui_rs.contains(".clearable(true)"));
        assert!(dp_gen.ui_rs.contains(".show_today(false)"));
        assert!(dp_gen.ui_rs.contains(".week_start(Weekday::Monday)"));
        assert!(
            dp_gen
                .ui_rs
                .contains(".min_date(CivilDate::new(2026, 1, 1)")
        );
        assert!(
            dp_gen
                .ui_rs
                .contains(".max_date(CivilDate::new(2026, 12, 31)")
        );
        assert!(dp_gen.ui_rs.contains("validate_main_due_date_change"));
        assert!(
            dp_gen.cargo_toml.contains("\"overlays\""),
            "DatePicker must enable lumina-ui overlays feature:\n{}",
            dp_gen.cargo_toml
        );
        if let Some(formatted) = rustfmt(&dp_gen.ui_rs) {
            assert_eq!(
                dp_gen.ui_rs, formatted,
                "DatePicker ui.rs must be rustfmt-clean"
            );
        }

        let mut cal_proj = Project::new("CalendarOnlyApp");
        cal_proj.screens[0].root.children.push(wired(
            named(
                "Trip Dates",
                Widget::Calendar {
                    value: Some("2026-06-10".into()),
                    range_mode: true,
                    range_end: Some("2026-06-18".into()),
                    show_today: true,
                    show_clear: true,
                    monday_first: true,
                    calendar_system: None,
                    min_date: Some("2026-06-01".into()),
                    max_date: Some("2026-06-30".into()),
                },
            ),
            "on_range_change",
            EventAction::handler("RangePicked"),
        ));
        let cal_gen = generate(&cal_proj).expect("calendar export succeeds");
        assert!(
            cal_gen.ui_rs.contains("CalendarState::range(")
                && cal_gen.ui_rs.contains("CivilDate::new(2026, 6, 10)")
                && cal_gen.ui_rs.contains("CivilDate::new(2026, 6, 18)"),
            "ui.rs:\n{}",
            cal_gen.ui_rs
        );
        assert!(
            cal_gen
                .ui_rs
                .contains("calendar(&state.ui.main_trip_dates)")
        );
        assert!(cal_gen.ui_rs.contains(".show_today(true)"));
        assert!(cal_gen.ui_rs.contains(".show_clear(true)"));
        assert!(cal_gen.ui_rs.contains(".week_start(Weekday::Monday)"));
        assert!(cal_gen.ui_rs.contains(".on_range_change("));
        assert!(
            !cal_gen.cargo_toml.contains("\"overlays\""),
            "Standalone Calendar should NOT force the overlays feature:\n{}",
            cal_gen.cargo_toml
        );
        if let Some(formatted) = rustfmt(&cal_gen.ui_rs) {
            assert_eq!(
                cal_gen.ui_rs, formatted,
                "Calendar ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn combobox_export_codegen_and_feature_selection() {
        let mut proj = Project::new("ComboApp");
        proj.screens[0].root.children.push(wired(
            named(
                "Country",
                Widget::Combobox {
                    options: vec!["Japan".into(), "Germany".into(), "Brazil".into()],
                    selected: Some(0),
                    placeholder: "Search country...".into(),
                    allow_custom: true,
                    clearable: true,
                    multiple: false,
                    selected_indices: Vec::new(),
                    chip_wrap: false,
                    max_visible_chips: None,
                },
            )
            .with_validation(vec![crate::description::ValidationRule::new(
                crate::description::ValidationType::Required,
                "Choose a country",
            )]),
            "on_change",
            EventAction::handler("CountryChanged"),
        ));
        let cb_gen = generate(&proj).expect("combobox export succeeds");
        assert!(
            cb_gen.ui_rs.contains("ComboboxState::new(Some(0))"),
            "ui.rs:\n{}",
            cb_gen.ui_rs
        );
        assert!(
            cb_gen.ui_rs.contains(
                "combobox(&[\"Japan\", \"Germany\", \"Brazil\"], &state.ui.main_country)"
            ),
            "ui.rs:\n{}",
            cb_gen.ui_rs
        );
        assert!(cb_gen.ui_rs.contains(".placeholder(\"Search country...\")"));
        assert!(cb_gen.ui_rs.contains(".allow_custom(true)"));
        assert!(cb_gen.ui_rs.contains(".clearable(true)"));
        assert!(cb_gen.ui_rs.contains("validate_main_country_change"));
        assert!(
            cb_gen
                .ui_rs
                .contains("state.ui.main_country.value_untracked()")
        );
        assert!(
            cb_gen.cargo_toml.contains("\"overlays\""),
            "Combobox must enable lumina-ui overlays feature:\n{}",
            cb_gen.cargo_toml
        );
        if let Some(formatted) = rustfmt(&cb_gen.ui_rs) {
            assert_eq!(
                cb_gen.ui_rs, formatted,
                "Combobox ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn multi_combobox_export_codegen_and_feature_selection() {
        let mut proj = Project::new("SkillsApp");
        proj.screens[0].root.children.push(wired(
            named(
                "Skills",
                Widget::Combobox {
                    options: vec![".NET MAUI".into(), "Blazor".into(), "Rust".into()],
                    selected: None,
                    placeholder: "Add skills...".into(),
                    allow_custom: true,
                    clearable: true,
                    multiple: true,
                    selected_indices: vec![0, 1],
                    chip_wrap: true,
                    max_visible_chips: None,
                },
            )
            .with_validation(vec![crate::description::ValidationRule::new(
                crate::description::ValidationType::Required,
                "Pick at least one skill",
            )]),
            "on_change",
            EventAction::handler("SkillsChanged"),
        ));
        let mcb_gen = generate(&proj).expect("multi-combobox export succeeds");
        assert!(
            mcb_gen.ui_rs.contains("MultiComboboxState::new([0, 1])"),
            "ui.rs:\n{}",
            mcb_gen.ui_rs
        );
        assert!(
            mcb_gen.ui_rs.contains(
                "multi_combobox(&[\".NET MAUI\", \"Blazor\", \"Rust\"], &state.ui.main_skills)"
            ),
            "ui.rs:\n{}",
            mcb_gen.ui_rs
        );
        assert!(
            mcb_gen
                .ui_rs
                .contains(".chip_mode(MultiComboboxChipMode::Wrap)")
        );
        assert!(mcb_gen.ui_rs.contains(".allow_custom(true)"));
        assert!(
            mcb_gen
                .ui_rs
                .contains("state.ui.main_skills.values_untracked().join(\", \")")
        );
        assert!(
            mcb_gen.cargo_toml.contains("\"overlays\""),
            "MultiCombobox must enable lumina-ui overlays feature:\n{}",
            mcb_gen.cargo_toml
        );
        if let Some(formatted) = rustfmt(&mcb_gen.ui_rs) {
            assert_eq!(
                mcb_gen.ui_rs, formatted,
                "MultiCombobox ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn transparent_window_project_round_trips_and_exports_rustfmt_clean() {
        let mut proj = Project::new("GlassHUD");
        let default_json = serde_json::to_string(&proj).expect("serialize default");
        assert!(
            !default_json.contains("transparent_window"),
            "default project JSON must omit transparent_window when false"
        );

        proj.transparent_window = true;
        let json = serde_json::to_string(&proj).expect("serialize transparent");
        let round_trip: Project = serde_json::from_str(&json).expect("deserialize transparent");
        assert!(round_trip.transparent_window);

        let gen_proj = generate(&round_trip).expect("transparent export succeeds");
        assert!(
            gen_proj.main_rs.contains(".transparent(true)"),
            "main.rs must emit AppBuilder::transparent(true):\n{}",
            gen_proj.main_rs
        );
        assert!(
            gen_proj.index_html.contains("background: transparent;"),
            "index.html must use transparent background:\n{}",
            gen_proj.index_html
        );
        assert!(
            !gen_proj.index_html.contains("prefers-color-scheme: dark"),
            "transparent index.html must not force an opaque dark-mode background:\n{}",
            gen_proj.index_html
        );
        if let Some(formatted) = rustfmt(&gen_proj.main_rs) {
            assert_eq!(
                gen_proj.main_rs, formatted,
                "transparent main.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn segmented_control_export_codegen_and_feature_selection() {
        let mut proj = Project::new("SegmentApp");
        proj.screens[0].root.children.push(wired(
            named(
                "ViewMode",
                Widget::SegmentedControl {
                    options: vec!["List".into(), "Grid".into(), "Board".into()],
                    selected: 2,
                    full_width: true,
                    label: Some("View mode".into()),
                    option_icons: Vec::new(),
                    icon_only: false,
                },
            )
            .with_style(NodeStyle {
                disabled: Some(true),
                ..Default::default()
            }),
            "on_change",
            EventAction::handler("ViewModeChanged"),
        ));
        let sc_gen = generate(&proj).expect("segmented_control export succeeds");
        assert!(
            sc_gen.ui_rs.contains("pub main_view_mode: Signal<usize>"),
            "ui.rs:\n{}",
            sc_gen.ui_rs
        );
        assert!(
            sc_gen.ui_rs.contains("main_view_mode: Signal::new(2)"),
            "ui.rs:\n{}",
            sc_gen.ui_rs
        );
        assert!(
            sc_gen.ui_rs.contains(
                "segmented_control(&[\"List\", \"Grid\", \"Board\"], &state.ui.main_view_mode)"
            ),
            "ui.rs:\n{}",
            sc_gen.ui_rs
        );
        assert!(sc_gen.ui_rs.contains(".full_width(true)"));
        assert!(sc_gen.ui_rs.contains(".label(\"View mode\")"));
        assert!(sc_gen.ui_rs.contains(".disabled(true)"));
        assert!(sc_gen.ui_rs.contains("crate::app::view_mode_changed"));
        assert!(
            !sc_gen.cargo_toml.contains("\"overlays\""),
            "SegmentedControl must not pull in overlays feature:\n{}",
            sc_gen.cargo_toml
        );
        if let Some(formatted) = rustfmt(&sc_gen.ui_rs) {
            assert_eq!(
                sc_gen.ui_rs, formatted,
                "SegmentedControl ui.rs must be rustfmt-clean"
            );
        }
    }

    #[test]
    fn on_setup_hook_exported_rustfmt_clean_and_avoids_event_name_collision() {
        let mut proj = Project::new("ViewportHost");
        proj.screens[0].root.children.push(wired(
            node(Widget::Button {
                text: "Run".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            }),
            "on_click",
            EventAction::handler("On Setup"),
        ));

        let gen_proj = generate(&proj).expect("export succeeds");
        assert!(gen_proj.manifest.has_setup_hook);
        assert!(
            gen_proj
                .main_rs
                .contains(".on_setup({\n            let state = state.clone();\n            move |ctx| crate::app::on_setup(&state, ctx)\n        })"),
            "main.rs must wire app::on_setup:\n{}",
            gen_proj.main_rs
        );
        assert!(
            gen_proj
                .app_rs
                .contains("use lumina_ui::{NavPath, SetupContext};"),
            "app.rs must import SetupContext:\n{}",
            gen_proj.app_rs
        );
        assert!(
            gen_proj
                .app_rs
                .contains("pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}"),
            "app.rs must scaffold on_setup:\n{}",
            gen_proj.app_rs
        );
        assert!(
            gen_proj
                .app_rs
                .contains("pub fn on_setup2(_state: &AppState)"),
            "event named 'On Setup' must deduplicate away from reserved on_setup:\n{}",
            gen_proj.app_rs
        );
        assert!(
            gen_proj.ui_rs.contains("crate::app::on_setup2(&state)"),
            "ui.rs must call deduplicated handler:\n{}",
            gen_proj.ui_rs
        );
        for (name, src) in [("main.rs", &gen_proj.main_rs), ("app.rs", &gen_proj.app_rs)] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "{name} must be rustfmt-clean");
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn sync_app_rs_scaffolding_backfills_on_setup_for_legacy_exports() {
        let dir = std::env::temp_dir().join(format!(
            "lumina-builder-sync-legacy-on-setup-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = minimal_project();
        let gen_proj = generate(&proj).expect("export succeeds");

        write_to_dir(&dir, &gen_proj).expect("initial write");

        // Simulate a pre-on_setup crate: legacy app.rs without on_setup/SetupContext
        // and a manifest lacking `has_setup_hook`.
        let legacy_app = "\
use lumina_ui::NavPath;

use crate::ui::Screen;

#[derive(Clone)]
pub struct AppState {
    pub nav: NavPath<Screen>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            nav: NavPath::new(Screen::Main),
        }
    }
}

// user helper must stay intact
pub fn custom_helper() -> usize {
    42
}
";
        std::fs::write(dir.join("src/app.rs"), legacy_app).expect("write legacy app.rs");
        let legacy_manifest = serde_json::json!({
            "screens": ["Main"],
            "start_screen": "Main",
            "events": []
        });
        std::fs::write(
            dir.join(MANIFEST_FILENAME),
            serde_json::to_string_pretty(&legacy_manifest).unwrap(),
        )
        .expect("write legacy manifest");

        let reexport = write_to_dir(&dir, &gen_proj).expect("re-export");
        assert!(
            reexport
                .changes
                .contains(&ExportChange::SetupHookIntroduced),
            "re-export over legacy manifest must flag SetupHookIntroduced: {:?}",
            reexport.changes
        );

        let sync = sync_app_rs_scaffolding(&dir, &gen_proj).expect("sync legacy app.rs");
        assert!(sync.added_setup_hook);
        let synced = std::fs::read_to_string(dir.join("src/app.rs")).expect("read synced app.rs");
        assert!(
            synced.contains("use lumina_ui::{NavPath, SetupContext};"),
            "SetupContext import missing:\n{synced}"
        );
        assert!(
            synced.contains("pub fn on_setup(_state: &AppState, _ctx: &mut SetupContext) {}"),
            "on_setup stub missing:\n{synced}"
        );
        assert!(
            synced.contains("pub fn custom_helper() -> usize"),
            "user helper must be preserved:\n{synced}"
        );
        if let Some(formatted) = rustfmt(&synced) {
            assert_eq!(synced, formatted, "synced app.rs must be rustfmt-clean");
        }
        assert!(
            sync_app_rs_scaffolding(&dir, &gen_proj)
                .expect("second sync")
                .is_empty(),
            "second sync pass must be a no-op"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn repeater_component_wrapping_edge_cases_and_rustfmt() {
        use crate::description::{
            RepeaterBinding, ResponsiveOverride, ResponsiveSizeClass, Screen, ScreenPresentation,
            StackDirection, TextTier as DescTextTier, Widget, WidgetNode,
        };

        let mut project = Project::new("RepeaterEdgeCases");

        // 1. Unkeyed repeater where item_var == "idx" (index var must deduplicate to `idx2`)
        //    and child does not reference `idx` (must prefix `_idx`).
        let static_unkeyed = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.slots".into(),
                item_var: "idx".into(),
                key: None,
                sample_data: None,
                sample_count: 2,
            })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Static card".into(),
            }));

        // 2. Multi-child repeater (`flat_map`) with a bound row + static Divider
        //    (Divider must not capture unused `row` or `state`).
        let multi_child = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.rows".into(),
                item_var: "row".into(),
                key: Some("id".into()),
                sample_data: Some(vec![serde_json::json!({ "id": "r1", "label": "Alpha" })]),
                sample_count: 2,
            })
            .with_child(
                WidgetNode::new(Widget::Chip {
                    text: "Tag".into(),
                    selected: false,
                })
                .with_binding("text", "row.label")
                .with_style(crate::description::NodeStyle {
                    text_tier: Some(DescTextTier::Footnote),
                    ..Default::default()
                }),
            )
            .with_child(WidgetNode::new(Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            }));

        // 3. Two repeaters on the same screen with the same `item_var = "item"`
        //    must get distinct component key prefixes (`main.item.` vs `main.item2.`).
        let dup_a = WidgetNode::new(Widget::VStack { gap: Some(4.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.primary_items".into(),
                item_var: "item".into(),
                key: Some("id".into()),
                sample_data: Some(vec![serde_json::json!({ "id": "1", "name": "A" })]),
                sample_count: 1,
            })
            .with_child(
                WidgetNode::new(Widget::Label { text: "A".into() })
                    .with_binding("text", "item.name"),
            );
        let dup_b = WidgetNode::new(Widget::VStack { gap: Some(4.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.secondary_items".into(),
                item_var: "item".into(),
                key: Some("id".into()),
                sample_data: Some(vec![serde_json::json!({ "id": "1", "name": "B" })]),
                sample_count: 1,
            })
            .with_child(
                WidgetNode::new(Widget::Label { text: "B".into() })
                    .with_binding("text", "item.name"),
            );

        // 4. Nested repeaters (`state.groups` -> `group.entries`) referencing outer
        //    `group.title` and inner `entry.name` inside the inner component closure.
        let inner_rep = WidgetNode::new(Widget::VStack { gap: Some(4.0) })
            .with_repeater(RepeaterBinding {
                collection: "group.entries".into(),
                item_var: "entry".into(),
                key: Some("id".into()),
                sample_data: None,
                sample_count: 1,
            })
            .with_child(
                WidgetNode::new(Widget::HStack { gap: Some(4.0) })
                    .with_child(
                        WidgetNode::new(Widget::Label { text: "G".into() })
                            .with_binding("text", "group.title"),
                    )
                    .with_child(
                        WidgetNode::new(Widget::Label { text: "E".into() })
                            .with_binding("text", "entry.name"),
                    ),
            );
        let outer_rep = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.groups".into(),
                item_var: "group".into(),
                key: Some("id".into()),
                sample_data: None,
                sample_count: 1,
            })
            .with_child(inner_rep);

        // 5. Responsive repeater container (switches direction on Compact).
        let responsive_rep = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_responsive(
                ResponsiveSizeClass::Compact,
                ResponsiveOverride {
                    direction: Some(StackDirection::Vertical),
                    ..Default::default()
                },
            )
            .with_repeater(RepeaterBinding {
                collection: "state.cards".into(),
                item_var: "card".into(),
                key: None,
                sample_data: Some(vec![serde_json::json!({ "title": "Card" })]),
                sample_count: 2,
            })
            .with_child(
                WidgetNode::new(Widget::Label { text: "C".into() })
                    .with_binding("text", "card.title"),
            );

        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_child(static_unkeyed)
            .with_child(multi_child)
            .with_child(dup_a)
            .with_child(dup_b)
            .with_child(outer_rep)
            .with_child(responsive_rep);

        // 6. Overlay screen with its own repeater gets overlay-namespaced keys.
        let mut sheet = Screen::new_overlay("Filter Sheet", ScreenPresentation::sheet());
        sheet.root = WidgetNode::new(Widget::VStack { gap: Some(6.0) })
            .with_repeater(RepeaterBinding {
                collection: "state.filters".into(),
                item_var: "item".into(),
                key: Some("id".into()),
                sample_data: Some(vec![serde_json::json!({ "id": "f1", "label": "Open" })]),
                sample_count: 1,
            })
            .with_child(
                WidgetNode::new(Widget::Label { text: "F".into() })
                    .with_binding("text", "item.label"),
            );
        project.screens.push(sheet);

        let generated = generate(&project).expect("edge-case repeater export succeeds");
        let ui = &generated.ui_rs;

        // Deduplicated index var & unused item prefix.
        assert!(
            ui.contains(".map(|(idx2, _idx)|")
                && ui.contains("component(format!(\"main.idx.{idx2}\"),"),
            "expected idx2 + _idx:\n{ui}"
        );
        // Multi-child keyed format + inner theme lookup (outer main_view must NOT bind unused theme).
        assert!(
            ui.contains("component(format!(\"main.row.{}-0\", row.id),"),
            "expected multi-child key -0:\n{ui}"
        );
        assert!(
            ui.contains("component(format!(\"main.row.{}-1\", row.id), move ||"),
            "static Divider sibling must not emit unnecessary capture block:\n{ui}"
        );
        assert!(
            ui.contains("let theme = ThemeContext::current_theme();"),
            "themed repeater child must bind theme inside component closure:\n{ui}"
        );
        let main_fn_start = ui.find("fn main_view(").expect("main_view emitted");
        let after_main_sig = &ui[main_fn_start..main_fn_start + 120];
        assert!(
            !after_main_sig.contains("let theme ="),
            "outer main_view must not emit unused `let theme` when only repeater child needs it:\n{after_main_sig}"
        );
        // Distinct prefixes for two repeaters sharing item_var = "item".
        assert!(
            ui.contains("format!(\"main.item.{}\", item.id)")
                && ui.contains("format!(\"main.item2.{}\", item.id)"),
            "two repeaters on same screen must deduplicate key prefix:\n{ui}"
        );
        // Nested repeater composite key + outer `group` clone.
        assert!(
            ui.contains("format!(\"main.group.{}.entry.{}\", group.id, entry.id)"),
            "nested repeater must compose outer + inner keys:\n{ui}"
        );
        assert!(
            ui.contains("let group = group.clone();"),
            "inner repeater child referencing outer item must clone outer item:\n{ui}"
        );
        // Responsive repeater container hoists iterator into `children`.
        assert!(
            ui.contains("let children = state") && ui.contains("format!(\"main.card.{idx}\")"),
            "responsive repeater container must lower repeater children:\n{ui}"
        );
        // Overlay screen repeater uses overlay screen slug.
        assert!(
            ui.contains("format!(\"filter_sheet.item.{}\", item.id)"),
            "overlay repeater must namespace keys by overlay screen slug:\n{ui}"
        );

        // Re-export key stability: renaming a repeater container node must not
        // change item component keys.
        let mut renamed = project.clone();
        renamed.screens[0].root.children[2].name = Some("Renamed Primary List".into());
        let regenerated = generate(&renamed).expect("re-export succeeds");
        assert!(
            regenerated
                .ui_rs
                .contains("format!(\"main.item.{}\", item.id)"),
            "renaming repeater container must preserve stable component key"
        );

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "edge-case {name} must be rustfmt-clean");
            }
        }
    }

    #[test]
    fn app_shell_chrome_wraps_reactive_siblings_and_passes_borrowed_state_to_slots() {
        use std::collections::BTreeMap;

        use crate::description::{Screen, Widget, WidgetNode};

        let mut project = Project::new("ShellChromeApp");
        let mut home = Screen::start("Home");
        home.root = WidgetNode::new(Widget::VStack { gap: Some(8.0) }).with_child(WidgetNode::new(
            Widget::Label {
                text: "Home".into(),
            },
        ));

        let mut shell = Screen::new_shell("App Shell");
        shell.root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
            .with_child(WidgetNode::new(Widget::Label {
                text: "Static Header".into(),
            }))
            .with_child(WidgetNode::new(Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            }))
            .with_child(WidgetNode::new(Widget::RouteOutlet))
            .with_child(
                WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                    .with_name("Status Bar")
                    .with_child(WidgetNode::new(Widget::Custom {
                        type_name: "LiveClock".into(),
                        properties: BTreeMap::new(),
                    })),
            );
        project.screens = vec![home, shell];

        let generated = generate(&project).expect("shell chrome export succeeds");
        let ui = &generated.ui_rs;

        assert!(
            ui.contains("component(\"shell.status_bar\", {"),
            "reactive shell chrome with custom slot must wrap in component():\n{ui}"
        );
        assert!(
            ui.contains("crate::slots::live_clock(&state)"),
            "slot inside owned-state component closure must pass `&state`:\n{ui}"
        );
        assert!(
            !ui.contains("component(\"shell.label\""),
            "static shell header must not get redundant component() wrapper:\n{ui}"
        );
        assert!(
            !ui.contains("component(\"shell.divider\""),
            "static shell divider must not get component() wrapper:\n{ui}"
        );
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            if let Some(formatted) = rustfmt(src) {
                assert_eq!(src, &formatted, "shell chrome {name} must be rustfmt-clean");
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "exports a real crate, compiles it in release mode, and verifies granular rebuild counts and O(1) latency"]
    fn exported_granular_rebuild_runtime_and_benchmark() {
        use std::collections::BTreeMap;

        use crate::description::{RepeaterBinding, Screen, Widget, WidgetNode};

        let mut project = Project::new("GranularBench");
        let mut tasks = Screen::start("Tasks");
        tasks.root = WidgetNode::new(Widget::VStack { gap: Some(12.0) })
            .with_child(
                WidgetNode::new(Widget::Checkbox {
                    label: "Show All".into(),
                    checked: false,
                })
                .with_name("Show All"),
            )
            .with_child(
                WidgetNode::new(Widget::VStack { gap: Some(8.0) })
                    .with_name("Param List")
                    .with_repeater(RepeaterBinding {
                        collection: "state.params".into(),
                        item_var: "param".into(),
                        key: Some("id".into()),
                        sample_data: Some(vec![serde_json::json!({
                            "id": "p0",
                            "name": "Gain",
                            "enabled": true
                        })]),
                        sample_count: 3,
                    })
                    .with_child(
                        WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                            .with_child(
                                WidgetNode::new(Widget::Label {
                                    text: "Param".into(),
                                })
                                .with_binding("text", "param.name"),
                            )
                            .with_child(
                                WidgetNode::new(Widget::Toggle {
                                    label: "Active".into(),
                                    on: true,
                                })
                                .with_binding("label", "param.name")
                                .with_binding("on", "param.enabled"),
                            ),
                    ),
            );

        let mut shell = Screen::new_shell("App Shell");
        shell.root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
            .with_child(WidgetNode::new(Widget::RouteOutlet))
            .with_child(
                WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                    .with_name("Status Bar")
                    .with_child(WidgetNode::new(Widget::Custom {
                        type_name: "LiveClock".into(),
                        properties: BTreeMap::new(),
                    })),
            );
        project.screens = vec![tasks, shell];

        let generated = generate(&project).expect("generate GranularBench");
        let stage = std::env::temp_dir().join(format!(
            "lumina-builder-granular-bench-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&stage);
        let crate_dir = stage.join(&generated.crate_name);
        write_to_dir(&crate_dir, &generated).expect("write exported crate");

        // Expose generated modules as a library target so the integration test
        // drives the untouched generated `src/ui.rs` verbatim.
        std::fs::write(
            crate_dir.join("src/lib.rs"),
            "pub mod app;\npub mod slots;\npub mod ui;\n",
        )
        .expect("write src/lib.rs");

        // Extend user-owned `src/app.rs` with a live clock signal + build counter.
        let mut app_rs = std::fs::read_to_string(crate_dir.join("src/app.rs")).unwrap();
        app_rs = app_rs.replace(
            "pub params: Signal<Vec<ParamItem>>,",
            "pub params: Signal<Vec<ParamItem>>,\n    pub clock: Signal<u32>,\n    pub clock_builds: std::rc::Rc<std::cell::Cell<u32>>,",
        );
        app_rs = app_rs.replace(
            "params: Signal::new(Vec::new()),",
            "params: Signal::new(Vec::new()),\n            clock: Signal::new(0),\n            clock_builds: std::rc::Rc::new(std::cell::Cell::new(0)),",
        );
        std::fs::write(crate_dir.join("src/app.rs"), app_rs).expect("update src/app.rs");

        // Implement the user-owned live clock slot reading `state.clock`.
        std::fs::write(
            crate_dir.join("src/slots.rs"),
            "use lumina_ui::prelude::*;\nuse crate::app::AppState;\n\npub fn live_clock(state: &AppState) -> View {\n    state.clock_builds.set(state.clock_builds.get() + 1);\n    label(&format!(\"Tick {}\", state.clock.get())).build()\n}\n",
        )
        .expect("write src/slots.rs");

        // Integration test driving exported `ui::view(&state)` through a real
        // `ViewTree`, `Effect`, `sync_components`, and `process_partial_updates`.
        let test_src = r#"
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use granular_bench::app::{AppState, ParamItem};
use granular_bench::ui;
use lumina::{Effect, Signal, View, ViewTree};
use lumina_ui::component::{process_partial_updates, sync_components};
use lumina_ui::theme::{FrostedTheme, ObsidianTheme, ThemeContext};

fn make_params(n: usize) -> Vec<ParamItem> {
    (0..n)
        .map(|i| ParamItem {
            enabled: Signal::new(true),
            id: format!("p{i}"),
            name: format!("Param {i}"),
        })
        .collect()
}

fn measure_row_updates(row_count: usize) -> (u32, u32, usize, f64) {
    ThemeContext::set_current(ThemeContext::new(FrostedTheme::new(), ObsidianTheme::new()));
    let state = AppState::new();
    let items = make_params(row_count);
    let target_signal = items[row_count / 2].enabled.clone();
    state.params.set_unchecked(items);

    let root_builds = Rc::new(Cell::new(0u32));
    let pending: Rc<RefCell<Option<View>>> = Rc::new(RefCell::new(None));
    let _root_effect = {
        let state = state.clone();
        let root_builds = root_builds.clone();
        let pending = pending.clone();
        Effect::new(move || {
            root_builds.set(root_builds.get() + 1);
            *pending.borrow_mut() = Some(ui::view(&state));
        })
    };

    let initial_view = pending.borrow_mut().take().expect("initial root view");
    let mut tree = ViewTree::new(initial_view).expect("initial ViewTree");
    sync_components(&tree);
    tree.compute_layout(960.0, 640.0).expect("initial layout");
    tree.clear_scene_cache_dirty();

    assert_eq!(root_builds.get(), 1, "initial root build count");
    assert_eq!(state.clock_builds.get(), 1, "initial shell clock build count");
    let target_key = format!("tasks.param.p{}", row_count / 2);
    assert!(
        tree.id_for_key(&target_key).is_some(),
        "repeater row component key `{target_key}` must be mounted in ViewTree"
    );
    assert!(
        tree.id_for_key("shell.status_bar").is_some(),
        "shell chrome component key `shell.status_bar` must be mounted in ViewTree"
    );

    // Warmup + 100 timed single-row mutations.
    let mut total_patched = 0usize;
    let mut samples_us = Vec::with_capacity(100);
    for iter in 0..110usize {
        let start = Instant::now();
        target_signal.set(iter % 2 == 0);
        let patched = process_partial_updates(&mut tree, |k, e| {
            panic!("patch_subtree({k}) failed: {e}");
        });
        tree.clear_scene_cache_dirty();
        let elapsed_us = start.elapsed().as_secs_f64() * 1_000_000.0;
        if iter >= 10 {
            total_patched += patched;
            samples_us.push(elapsed_us);
        }
    }
    samples_us.sort_by(|a, b| a.total_cmp(b));
    let median_us = samples_us[samples_us.len() / 2];

    // Shell live clock tick: must patch ONLY `shell.status_bar`, zero root rebuilds.
    let clock_before = state.clock_builds.get();
    state.clock.set(1);
    let clock_patched = process_partial_updates(&mut tree, |k, e| {
        panic!("clock patch_subtree({k}) failed: {e}");
    });
    assert_eq!(clock_patched, 1, "shell clock tick must patch exactly 1 component");
    assert_eq!(state.clock_builds.get(), clock_before + 1);
    assert_eq!(root_builds.get(), 1, "shell clock tick must not rebuild root view()");

    // Screen-level UiState change: must patch ONLY NavigationStack's screen entry,
    // zero root rebuilds, zero shell clock rebuilds.
    let clock_before_screen = state.clock_builds.get();
    state.ui.tasks_show_all.set(true);
    let screen_patched = process_partial_updates(&mut tree, |k, e| {
        panic!("screen patch_subtree({k}) failed: {e}");
    });
    assert_eq!(screen_patched, 1, "screen UiState edit must patch only the screen entry");
    assert_eq!(root_builds.get(), 1, "screen edit must not rebuild root view()");
    assert_eq!(
        state.clock_builds.get(),
        clock_before_screen,
        "screen edit must not rebuild shell chrome"
    );

    (root_builds.get(), state.clock_builds.get(), total_patched, median_us)
}

#[test]
fn granular_rebuild_isolation_and_scaling() {
    let (roots_5, clocks_5, patched_5, med_5) = measure_row_updates(5);
    let (roots_50, clocks_50, patched_50, med_50) = measure_row_updates(50);

    eprintln!(
        "exported granular bench: 5 rows median={med_5:.1}µs, 50 rows median={med_50:.1}µs (ratio={:.2}x)",
        med_50 / med_5.max(0.1)
    );

    assert_eq!(roots_5, 1, "5-row run must never trigger root rebuild");
    assert_eq!(roots_50, 1, "50-row run must never trigger root rebuild");
    assert_eq!(clocks_5, 2, "5-row run: 1 initial + 1 explicit clock tick");
    assert_eq!(clocks_50, 2, "50-row run: 1 initial + 1 explicit clock tick");
    assert_eq!(patched_5, 100, "each of 100 row mutations must patch exactly 1 component");
    assert_eq!(patched_50, 100, "each of 100 row mutations must patch exactly 1 component");
}
"#;
        std::fs::create_dir_all(crate_dir.join("tests")).expect("create tests/");
        std::fs::write(crate_dir.join("tests/granular_rebuild.rs"), test_src)
            .expect("write tests/granular_rebuild.rs");

        let target_dir = stage.join("target");
        let output = Command::new("cargo")
            .args([
                "test",
                "--release",
                "--config",
                "profile.release.lto=\"off\"",
                "--config",
                "profile.release.codegen-units=16",
                "--test",
                "granular_rebuild",
                "--",
                "--nocapture",
            ])
            .current_dir(&crate_dir)
            .env("CARGO_TARGET_DIR", &target_dir)
            .env("RUSTFLAGS", "-D warnings")
            .output()
            .expect("failed to invoke cargo test on exported crate");

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "exported granular rebuild test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stderr.contains("exported granular bench:"),
            "expected benchmark measurement output:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        for line in stderr.lines() {
            if line.contains("exported granular bench:") {
                eprintln!("{line}");
            }
        }

        let _ = std::fs::remove_dir_all(&stage);
    }

    #[test]
    fn i18n_and_fluent_export_codegen_feature_gating_and_preservation() {
        // 1. Default project without i18n keeps Cargo.toml lean (no i18n/fluent).
        let plain = Project::new("PlainApp");
        let plain_gen = generate(&plain).expect("plain export succeeds");
        assert!(
            !plain_gen.required_ui_features.contains(&"i18n")
                && !plain_gen.required_ui_features.contains(&"fluent"),
            "plain app should not enable i18n/fluent: {:?}",
            plain_gen.required_ui_features
        );
        assert!(plain_gen.locale_files.is_empty());

        // 2. Locale + non-Gregorian CalendarSystem enables `"i18n"` (not `"fluent"`).
        let mut cal_proj = Project::new("HebrewCalApp");
        cal_proj.i18n.default_locale = Some("he-IL-u-ca-hebrew".into());
        cal_proj.screens[0].root.children.push(named(
            "Event Date",
            Widget::Calendar {
                value: Some("2024-03-15".into()),
                range_mode: false,
                range_end: None,
                show_today: true,
                show_clear: false,
                monday_first: false,
                calendar_system: Some(crate::description::BuilderCalendarSystem::Hebrew),
                min_date: None,
                max_date: None,
            },
        ));
        let cal_gen = generate(&cal_proj).expect("i18n export succeeds");
        assert!(cal_gen.required_ui_features.contains(&"i18n"));
        assert!(!cal_gen.required_ui_features.contains(&"fluent"));
        assert!(cal_gen.main_rs.contains(".locale(\"he-IL-u-ca-hebrew\")"));
        assert!(
            cal_gen
                .ui_rs
                .contains(".calendar_system(lumina_ui::i18n::CalendarSystem::Hebrew)")
        );
        if let Some(formatted) = rustfmt(&cal_gen.main_rs) {
            assert_eq!(
                cal_gen.main_rs, formatted,
                "i18n main.rs must be rustfmt-clean"
            );
        }
        if let Some(formatted) = rustfmt(&cal_gen.ui_rs) {
            assert_eq!(cal_gen.ui_rs, formatted, "i18n ui.rs must be rustfmt-clean");
        }

        // 3. Fluent + `"i18n:<key>"` bindings enables `"fluent"`, emits `.system_locale()`,
        //    `build_catalog()`, `&lumina_ui::i18n::t("...")`, and preserves user edits on re-export.
        let mut fl_proj = Project::new("FluentApp");
        fl_proj.i18n.default_locale = Some("system".into());
        fl_proj.i18n.fluent_enabled = true;
        fl_proj
            .i18n
            .locales
            .insert("en-US".into(), "welcome = Welcome!\n".into());
        fl_proj
            .i18n
            .locales
            .insert("ar-SA".into(), "welcome = أهلاً وسهلاً!\n".into());
        let mut title = WidgetNode::new(Widget::Label {
            text: "Fallback".into(),
        });
        title.bindings.insert("text".into(), "i18n:welcome".into());
        fl_proj.screens[0].root.children.push(title);

        let fl_gen = generate(&fl_proj).expect("fluent export succeeds");
        assert!(fl_gen.required_ui_features.contains(&"fluent"));
        assert!(!fl_gen.required_ui_features.contains(&"i18n"));
        assert!(fl_gen.main_rs.contains(".system_locale()"));
        assert!(fl_gen.main_rs.contains(".catalog(build_catalog())"));
        assert!(fl_gen.main_rs.contains("fn build_catalog()"));
        assert!(
            fl_gen
                .main_rs
                .contains("include_str!(\"../locales/en-US.ftl\")")
        );
        assert!(
            fl_gen
                .main_rs
                .contains("include_str!(\"../locales/ar-SA.ftl\")")
        );
        assert!(fl_gen.ui_rs.contains("&lumina_ui::i18n::t(\"welcome\")"));
        assert_eq!(fl_gen.locale_files.len(), 2);
        if let Some(formatted) = rustfmt(&fl_gen.main_rs) {
            assert_eq!(
                fl_gen.main_rs, formatted,
                "fluent main.rs must be rustfmt-clean"
            );
        }
        if let Some(formatted) = rustfmt(&fl_gen.ui_rs) {
            assert_eq!(
                fl_gen.ui_rs, formatted,
                "fluent ui.rs must be rustfmt-clean"
            );
        }

        // Write to disk and verify `locales/*.ftl` created on first export and preserved on re-export.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let stage = std::env::temp_dir()
                .join(format!("lumina-builder-i18n-test-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&stage);
            std::fs::create_dir_all(&stage).expect("create temp dir");
            let report1 = write_to_dir(&stage, &fl_gen).expect("first write");
            assert_eq!(
                report1.action_for("locales/en-US.ftl"),
                Some(FileWriteAction::Created)
            );
            assert_eq!(
                report1.action_for("locales/ar-SA.ftl"),
                Some(FileWriteAction::Created)
            );
            std::fs::write(
                stage.join("locales/en-US.ftl"),
                "welcome = Custom Translator Edit!\n",
            )
            .expect("custom edit");
            let report2 = write_to_dir(&stage, &fl_gen).expect("second write");
            assert_eq!(
                report2.action_for("locales/en-US.ftl"),
                Some(FileWriteAction::Preserved)
            );
            let kept = std::fs::read_to_string(stage.join("locales/en-US.ftl")).unwrap();
            assert_eq!(kept, "welcome = Custom Translator Edit!\n");
            let _ = std::fs::remove_dir_all(&stage);
        }
    }

    #[test]
    fn multi_window_export_generates_signal_native_rustfmt_clean_code() {
        let mut proj = Project::new("Studio App");
        proj.close_policy = crate::description::ProjectClosePolicy::ExitWhenAllClosed;

        // Primary screen with buttons opening both secondary windows.
        let open_insp = WidgetNode::new(Widget::Button {
            text: "Inspector".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_navigation("on_click", "Inspector");
        let open_notes = WidgetNode::new(Widget::Button {
            text: "New Note".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        })
        .with_navigation("on_click", "Quick Note");
        proj.screens[0]
            .root
            .children
            .extend([open_insp, open_notes]);

        // Single-instance window opened at launch with min/max size and close button.
        let mut inspector = Screen::new("Inspector");
        inspector.width = 400.0;
        inspector.height = 600.0;
        inspector.use_shell = false;
        inspector.presentation = crate::description::ScreenPresentation::Window {
            title: Some("Properties Inspector".into()),
            open_on_launch: true,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: Some(320.0),
            min_height: Some(400.0),
            max_width: Some(640.0),
            max_height: Some(900.0),
            chrome: crate::description::WindowChrome::default(),
        };
        let mut close_btn = WidgetNode::new(Widget::Button {
            text: "Close".into(),
            variant: ButtonVariant::Ghost,
            icon: None,
        });
        close_btn
            .events
            .insert("on_click".into(), EventAction::navigate_back());
        inspector.root.children.push(close_btn);

        // Multi-instance borderless transparent floating window.
        let mut note = Screen::new("Quick Note");
        note.width = 320.0;
        note.height = 240.0;
        note.use_shell = false;
        note.presentation = crate::description::ScreenPresentation::Window {
            title: None,
            open_on_launch: false,
            allow_multiple: true,
            resizable: false,
            decorations: false,
            transparent: true,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: crate::description::WindowChrome::default(),
        };
        let mut dismiss_btn = WidgetNode::new(Widget::Button {
            text: "Dismiss".into(),
            variant: ButtonVariant::Ghost,
            icon: None,
        });
        dismiss_btn
            .events
            .insert("on_click".into(), EventAction::dismiss_overlay());
        note.root.children.push(dismiss_btn);

        proj.screens.extend([inspector, note]);

        let generated = generate(&proj).expect("multi-window export must succeed");

        // Cargo.toml pins lumina-ui >= 0.4 for multi-window APIs.
        assert!(
            generated.cargo_toml.contains("version = \"0.4\""),
            "multi-window export must require lumina-ui 0.4:\n{}",
            generated.cargo_toml
        );

        // main.rs sets close_policy, .with_window for open_on_launch, and passes cx to view().
        assert!(
            generated
                .main_rs
                .contains(".close_policy(ClosePolicy::ExitWhenAllClosed)"),
            "main.rs missing close_policy:\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains(".with_window("),
            "main.rs missing .with_window for open_on_launch:\n{}",
            generated.main_rs
        );
        assert!(
            generated
                .main_rs
                .contains("crate::ui::inspector_window_spec()"),
            "main.rs missing inspector_window_spec:\n{}",
            generated.main_rs
        );
        assert!(
            generated
                .main_rs
                .contains("move |cx| crate::ui::build_inspector(cx, &state)"),
            "main.rs missing build_inspector window callback:\n{}",
            generated.main_rs
        );
        assert!(
            !generated.main_rs.contains("quick_note_window_spec"),
            "main.rs must not emit .with_window for open_on_launch=false:\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains("move |cx| view(cx, &state)"),
            "main.rs must pass cx to view(cx, &state):\n{}",
            generated.main_rs
        );

        // ui.rs has Screen without Window variants, single-instance WindowId tracking,
        // typed openers, WindowSpec properties, and cx.close_window(cx.window_id()).
        assert!(
            !generated.ui_rs.contains("Screen::Inspector"),
            "Window screens must not emit Screen enum route variants:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("pub inspector_window_id: Signal<Option<WindowId>>"),
            "single-instance window must track WindowId on UiState:\n{}",
            generated.ui_rs
        );
        assert!(
            !generated.ui_rs.contains("quick_note_window_id"),
            "allow_multiple window must not track a single WindowId:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("pub fn open_inspector_window(cx: &AppContext, state: &AppState)"),
            "ui.rs missing open_inspector_window:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("pub fn open_quick_note_window(cx: &AppContext, state: &AppState)"),
            "ui.rs missing open_quick_note_window:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains(".min_size(320, 400)")
                && generated.ui_rs.contains(".max_size(640, 900)"),
            "ui.rs missing min/max window size:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains(".resizable(false)")
                && generated.ui_rs.contains(".decorations(false)")
                && generated.ui_rs.contains(".transparent(true)"),
            "ui.rs missing resizable/decorations/transparent window spec calls:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("cx.close_window(cx.window_id())"),
            "ui.rs must lower NavigateBack/DismissOverlay in Window screens to cx.close_window:\n{}",
            generated.ui_rs
        );

        // Generated code must be 100% rustfmt-clean!
        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            let Some(formatted) = rustfmt(src) else {
                return;
            };
            assert_eq!(src, &formatted, "multi-window {name} is not rustfmt-clean");
        }
    }

    #[test]
    fn preserve_3d_perspective_and_backface_codegen_is_clean_and_bumps_floors() {
        use crate::description::{
            BackfaceVisibilityKind, NodeStyle, ResponsiveOverride, ResponsiveSizeClass,
            TransformStyleKind,
        };

        let mut proj = Project::new("Card Studio 3D");

        // Outer perspective stage + preserve-3d glass card with tilted child + backface-hidden flip back
        let mut stage = WidgetNode::new(Widget::VStack { gap: Some(16.0) }).with_style(NodeStyle {
            perspective: Some(800.0),
            perspective_origin: Some([0.3, 0.7]),
            ..NodeStyle::default()
        });

        let mut card = WidgetNode::new(Widget::Panel { glass: Some(12.0) }).with_style(NodeStyle {
            transform_style: Some(TransformStyleKind::Preserve3d),
            rotation_y_deg: Some(25.0),
            ..NodeStyle::default()
        });

        let tilted_badge = WidgetNode::new(Widget::Label {
            text: "Floating Badge".into(),
        })
        .with_style(NodeStyle {
            rotation_x_deg: Some(-12.0),
            rotation_z_deg: Some(4.0),
            translate_z: Some(40.0),
            ..NodeStyle::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                style: NodeStyle {
                    translate_z: Some(0.0),
                    ..NodeStyle::default()
                },
                ..ResponsiveOverride::default()
            },
        );

        let flip_back = WidgetNode::new(Widget::Panel { glass: None })
            .with_style(NodeStyle {
                rotation_y_deg: Some(180.0),
                backface_visibility: Some(BackfaceVisibilityKind::Hidden),
                ..NodeStyle::default()
            })
            .with_children(vec![WidgetNode::new(Widget::Label {
                text: "Back Face".into(),
            })]);

        card.children.extend([tilted_badge, flip_back]);
        stage.children.push(card);
        proj.screens[0].root.children.push(stage);

        let generated = generate(&proj).expect("3D export must succeed");

        // Cargo.toml pins lumina-engine 0.4 and lumina-ui 0.4 for preserve-3d APIs.
        assert!(
            generated.cargo_toml.contains(
                "lumina = { package = \"lumina-engine\", version = \"0.4\", default-features = false }"
            ),
            "preserve-3d export must require lumina-engine 0.4:\n{}",
            generated.cargo_toml
        );
        assert!(
            generated.cargo_toml.contains("version = \"0.4\""),
            "preserve-3d export must require lumina-ui 0.4:\n{}",
            generated.cargo_toml
        );

        // ui.rs imports Rotation3D from lumina and emits clean builder calls.
        assert!(
            generated.ui_rs.contains("use lumina::") && generated.ui_rs.contains("Rotation3D"),
            "ui.rs must import Rotation3D:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("s = s.perspective(800.0);"),
            "ui.rs missing .perspective(800.0):\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("s = s.perspective_origin(0.3, 0.7);"),
            "ui.rs missing .perspective_origin(0.3, 0.7):\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("s = s.preserve_3d();"),
            "ui.rs missing .preserve_3d():\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("s = s.rotation_3d(Rotation3D::euler(0.0, 25.0, 0.0));"),
            "ui.rs missing card yaw rotation_3d:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("s = s.rotation_3d(Rotation3D::euler(-12.0, 0.0, 4.0));"),
            "ui.rs missing tilted child rotation_3d:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("s = s.translate_z(40.0);"),
            "ui.rs missing .translate_z(40.0):\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains("s = s.backface_hidden();"),
            "ui.rs missing .backface_hidden():\n{}",
            generated.ui_rs
        );

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            let Some(formatted) = rustfmt(src) else {
                return;
            };
            assert_eq!(src, &formatted, "3D {name} is not rustfmt-clean");
        }
    }

    #[test]
    fn window_chrome_and_system_prefs_export_rustfmt_clean_with_zero_default_boilerplate() {
        use crate::description::{
            HighContrastMode, Screen, ScreenPresentation, WindowBackdrop, WindowChrome,
        };

        // 1. Default project emits zero window chrome or system preference boilerplate.
        let default_proj = Project::new("DefaultChromeCheck");
        let default_gen = generate(&default_proj).expect("default export succeeds");
        assert!(
            !default_gen.main_rs.contains(".macos_chrome("),
            "default project must not emit .macos_chrome:\n{}",
            default_gen.main_rs
        );
        assert!(
            !default_gen.main_rs.contains(".follow_system_accent("),
            "default project must not emit .follow_system_accent:\n{}",
            default_gen.main_rs
        );
        assert!(
            !default_gen.main_rs.contains(".follow_system_text_scale("),
            "default project must not emit .follow_system_text_scale:\n{}",
            default_gen.main_rs
        );

        // 2. Non-default primary chrome + secondary window chrome + both system preference flags.
        let mut proj = Project::new("ChromeAndPrefsApp");
        proj.window_chrome = WindowChrome {
            unified_titlebar: true,
            traffic_light_inset: Some([18.0, 16.0]),
            backdrop: WindowBackdrop::UnderWindow,
            floating_utility: false,
        };
        proj.follow_system_accent = true;
        proj.follow_system_text_scale = false;

        let mut palette = Screen::new("Inspector");
        palette.width = 360.0;
        palette.height = 540.0;
        palette.use_shell = false;
        palette.presentation = ScreenPresentation::Window {
            title: Some("Inspector".into()),
            open_on_launch: true,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: WindowChrome {
                unified_titlebar: true,
                traffic_light_inset: None,
                backdrop: WindowBackdrop::Hud,
                floating_utility: true,
            },
        };
        proj.screens.push(palette);

        let generated = generate(&proj).expect("chrome + prefs export must succeed");
        assert!(
            generated.main_rs.contains(".follow_system_accent(true)"),
            "main.rs missing .follow_system_accent(true):\n{}",
            generated.main_rs
        );
        assert!(
            generated
                .main_rs
                .contains(".follow_system_text_scale(false)"),
            "main.rs missing .follow_system_text_scale(false):\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains(".transparent(true)"),
            "main.rs must enable .transparent(true) when backdrop is active:\n{}",
            generated.main_rs
        );
        assert!(
            generated
                .main_rs
                .contains(".macos_chrome(MacosWindowChrome::build(|c| {"),
            "main.rs missing .macos_chrome:\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains(
                "c.titlebar = Some(MacosTitlebarStyle::unified().with_traffic_light_inset(18.0, 16.0));"
            ),
            "main.rs missing primary titlebar + inset:\n{}",
            generated.main_rs
        );
        assert!(
            generated.main_rs.contains("MacosVibrancy::new(")
                && generated
                    .main_rs
                    .contains("MacosVibrancyMaterial::UnderWindowBackground"),
            "main.rs missing primary vibrancy:\n{}",
            generated.main_rs
        );
        assert!(
            generated.index_html.contains("background: transparent;"),
            "index.html must use transparent background when backdrop is active:\n{}",
            generated.index_html
        );
        assert!(
            generated.ui_rs.contains(".transparent(true)")
                && generated
                    .ui_rs
                    .contains(".macos_chrome(MacosWindowChrome::build(|c| {"),
            "ui.rs secondary WindowSpec missing transparent/macos_chrome:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("c.titlebar = Some(MacosTitlebarStyle::unified());"),
            "ui.rs secondary WindowSpec missing unified titlebar:\n{}",
            generated.ui_rs
        );
        assert!(
            generated.ui_rs.contains(
                "c.vibrancy = Some(MacosVibrancy::new(MacosVibrancyMaterial::HudWindow));"
            ),
            "ui.rs secondary WindowSpec missing HudWindow vibrancy:\n{}",
            generated.ui_rs
        );
        assert!(
            generated
                .ui_rs
                .contains("c.utility = Some(MacosUtilityWindow::floating());"),
            "ui.rs secondary WindowSpec missing floating utility:\n{}",
            generated.ui_rs
        );

        for (name, src) in [
            ("ui.rs", &generated.ui_rs),
            ("app.rs", &generated.app_rs),
            ("main.rs", &generated.main_rs),
        ] {
            let Some(formatted) = rustfmt(src) else {
                return;
            };
            assert_eq!(src, &formatted, "chrome+prefs {name} is not rustfmt-clean");
        }

        // 3. Single modifier combinations & HighContrastMode::Off + long-decimal inset stay rustfmt-clean.
        for (hc_mode, accent, scale, inset) in [
            (HighContrastMode::Off, true, true, Some([120.25, 110.75])),
            (HighContrastMode::Off, false, false, None),
            (HighContrastMode::Off, true, false, None),
            (HighContrastMode::BuiltIn, true, true, None),
        ] {
            let mut variant = Project::new("PrefsCombo");
            variant.high_contrast_mode = hc_mode;
            variant.follow_system_accent = accent;
            variant.follow_system_text_scale = scale;
            if let Some(xy) = inset {
                variant.window_chrome.unified_titlebar = true;
                variant.window_chrome.traffic_light_inset = Some(xy);
            }
            let out = generate(&variant).expect("variant export succeeds");
            if let Some(formatted) = rustfmt(&out.main_rs) {
                assert_eq!(
                    out.main_rs, formatted,
                    "variant (hc={hc_mode:?}, accent={accent}, scale={scale}, inset={inset:?}) main.rs is not rustfmt-clean"
                );
            }
        }
    }

    #[test]
    fn exports_intrinsic_dimensions_and_flex_wrap_with_imports() {
        let mut project = Project::new("FlexWrapExport");
        let mut chip_row =
            WidgetNode::new(Widget::HStack { gap: Some(8.0) }).with_style(NodeStyle {
                width: Some(Dimension::FitContent),
                height: Some(Dimension::MinContent),
                flex_basis: Some(Dimension::MaxContent),
                flex_wrap: Some(crate::description::FlexWrap::Balance),
                ..NodeStyle::default()
            });
        chip_row
            .children
            .push(WidgetNode::new(Widget::Label { text: "Tag".into() }));
        project.screens[0].root.children.push(chip_row);

        let generated = generate(&project).expect("export succeeds");
        assert!(generated.ui_rs.contains("Dimension::FitContent"));
        assert!(generated.ui_rs.contains("Dimension::MinContent"));
        assert!(generated.ui_rs.contains("Dimension::MaxContent"));
        assert!(
            generated
                .ui_rs
                .contains("s = s.flex_wrap(FlexWrap::Balance);")
        );
        assert!(
            generated.ui_rs.contains("FlexWrap"),
            "ui.rs should import FlexWrap: {}",
            generated.ui_rs
        );
    }
}
