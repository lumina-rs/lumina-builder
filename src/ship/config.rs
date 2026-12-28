//! Pure `Project` → `cargo_ship::config::ShipConfig` mapping and exported
//! `Cargo.toml` metadata reader.
//!
//! Because `Cargo.toml` is user-owned after first export, the user may rename
//! the crate or bump its version by hand. [`read_exported_crate_meta`] reads
//! the live `[[bin]]` / `[package]` name and version back before invoking
//! `cargo-ship` so builds never fail minutes in with "binary not found".

use std::path::{Path, PathBuf};

use cargo_ship::config::{
    AssetConfig, LinuxConfig, MacosConfig, PackageConfig, Platform, ShipConfig, WebConfig,
    WindowsConfig,
};

use crate::assets::{ImageAssetStatus, parse_png_dimensions};
use crate::description::Project;
use crate::export::{THIRD_PARTY_NOTICES_REL_PATH, crate_slug};

/// Freedesktop main categories offered in the Linux desktop entry picker.
pub const LINUX_CATEGORIES: &[&str] = &[
    "Utility",
    "Development",
    "Graphics",
    "Office",
    "AudioVideo",
    "Network",
    "Education",
    "Game",
    "Science",
    "System",
];

/// Binary name and version read back from an existing exported `Cargo.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedCrateMeta {
    /// Compiled Cargo binary name (`[[bin]].name` if present, else `[package].name`).
    pub binary_name: String,
    /// Package version from `[package].version`, if present and non-empty.
    pub version: Option<String>,
}

/// Reads an exported crate's `Cargo.toml` from `dir` to recover the real
/// binary name and version. Returns `None` if the file is absent or unreadable.
pub fn read_exported_crate_meta(dir: &Path) -> Option<ExportedCrateMeta> {
    let contents = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    parse_cargo_toml_meta(&contents)
}

/// Pure parser for [`read_exported_crate_meta`], separated for unit testing.
pub fn parse_cargo_toml_meta(source: &str) -> Option<ExportedCrateMeta> {
    let doc: toml::Table = toml::from_str(source).ok()?;
    let pkg = doc.get("package").and_then(toml::Value::as_table);

    let bin_name = doc
        .get("bin")
        .and_then(toml::Value::as_array)
        .and_then(|bins| {
            bins.iter().find_map(|entry| {
                entry
                    .as_table()
                    .and_then(|t| t.get("name"))
                    .and_then(toml::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
        })
        .or_else(|| {
            pkg.and_then(|p| p.get("name"))
                .and_then(toml::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;

    let version = pkg
        .and_then(|p| p.get("version"))
        .and_then(toml::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    Some(ExportedCrateMeta {
        binary_name: bin_name.to_string(),
        version,
    })
}

/// Default reverse-DNS bundle identifier for a crate slug.
pub fn default_identifier(slug: &str) -> String {
    default_identifier_with_prefix(crate::preferences::DEFAULT_BUNDLE_ID_PREFIX, slug)
}

/// Default reverse-DNS bundle identifier combining a user-configured prefix
/// (e.g. `com.acme`) with `slug`.
pub fn default_identifier_with_prefix(prefix: &str, slug: &str) -> String {
    let cleaned = prefix.trim().trim_matches('.');
    if cleaned.is_empty() {
        format!("{}.{slug}", crate::preferences::DEFAULT_BUNDLE_ID_PREFIX)
    } else {
        format!("{cleaned}.{slug}")
    }
}

/// Validate a reverse-DNS bundle identifier (e.g. `com.example.order-history`).
pub fn validate_identifier(raw: &str) -> Result<(), &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Bundle identifier is required (e.g. com.example.my-app)");
    }
    let segments: Vec<&str> = trimmed.split('.').collect();
    if segments.len() < 2 {
        return Err("Use reverse-DNS notation with at least two segments (e.g. com.example.app)");
    }
    for seg in segments {
        if seg.is_empty() {
            return Err("Identifier segments cannot be empty");
        }
        let mut chars = seg.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_alphanumeric()) {
            return Err("Each segment must start with a letter or digit");
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("Use only ASCII letters, digits, hyphens, underscores, and dots");
        }
    }
    Ok(())
}

/// Output formats exposed in the builder's Distribute UI for `platform`.
///
/// Windows intentionally omits WiX (`.msi`), which remains available via
/// `cargo-ship` CLI / `Ship.toml` for enterprise/IT deployments.
pub fn available_formats_for(platform: Platform) -> &'static [&'static str] {
    match platform {
        Platform::Macos => &["app", "dmg"],
        Platform::Linux => &["deb", "rpm", "appimage", "pacman"],
        Platform::Windows => &["exe", "nsis"],
        _ => &[],
    }
}

/// Default output formats offered when the user has not customized formats for `platform`.
pub fn default_formats_for(platform: Platform) -> Vec<String> {
    match platform {
        Platform::Macos => vec!["app".into(), "dmg".into()],
        Platform::Linux => vec!["deb".into()],
        Platform::Windows => vec!["exe".into()],
        _ => Vec::new(),
    }
}

/// Effective formats selected for `platform` (persisted selection filtered to
/// [`available_formats_for`] if non-empty, otherwise [`default_formats_for`]).
pub fn selected_formats(project: &Project, platform: Platform) -> Vec<String> {
    let allowed = available_formats_for(platform);
    project
        .ship
        .formats
        .get(platform.as_str())
        .map(|v| {
            v.iter()
                .filter(|f| allowed.iter().any(|a| a.eq_ignore_ascii_case(f)))
                .cloned()
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default_formats_for(platform))
}

/// Expands a leading `~` or `~/` to the user's home directory when available.
pub(crate) fn expand_tilde_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if trimmed == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    PathBuf::from(trimmed)
}

/// Resolves `project.ship.icon` (project-relative, `~`-prefixed, or absolute)
/// into a filesystem path suitable for `cargo_ship::config::IconConfig::source`.
///
/// Canonicalizes existing paths so `cargo-ship` resolves the icon identically
/// even when the exported crate lives in a different directory than the
/// `.lumina` project file.
pub fn resolve_icon_path(raw: &str, project_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_tilde_path(trimmed);
    let resolved = if expanded.is_absolute() {
        expanded
    } else {
        project_dir?.join(expanded)
    };
    Some(std::fs::canonicalize(&resolved).unwrap_or(resolved))
}

/// Validation and preview status of the configured application icon for a
/// target `platform` and its active output formats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppIconStatus {
    /// No icon configured; permitted for the active target/formats (packaging
    /// succeeds with a warning).
    UnsetOptional,
    /// No icon configured, and an active format requires one (Linux AppImage).
    UnsetRequired { reason: &'static str },
    /// Configured icon path could not be resolved or read from disk.
    Missing { reason: String },
    /// File exists on disk, but is not a valid PNG image.
    InvalidFormat { reason: &'static str },
    /// Valid PNG ready for `cargo-ship` icon generation, with an optional
    /// non-blocking quality advisory (non-square or below recommended size).
    Ready {
        width: u32,
        height: u32,
        byte_len: usize,
        warning: Option<String>,
    },
}

impl AppIconStatus {
    /// Returns `true` when this icon state will cause `cargo-ship` to fail and
    /// should prevent starting a release build.
    pub fn is_blocker(&self) -> bool {
        matches!(
            self,
            Self::UnsetRequired { .. } | Self::Missing { .. } | Self::InvalidFormat { .. }
        )
    }

    /// Concise error message explaining why shipping is blocked, if any.
    pub fn blocker_message(&self) -> Option<&str> {
        match self {
            Self::UnsetRequired { reason } | Self::InvalidFormat { reason } => Some(reason),
            Self::Missing { reason } => Some(reason.as_str()),
            Self::UnsetOptional | Self::Ready { .. } => None,
        }
    }
}

/// Inspects `project.ship.icon` against the active `platform`, selected
/// formats, and loaded image status so the Distribute view can surface
/// actionable guidance before starting a release compile.
pub fn inspect_app_icon(
    project: &Project,
    platform: Platform,
    loaded: &ImageAssetStatus,
) -> AppIconStatus {
    let configured = non_empty(project.ship.icon.as_deref());
    let Some(_) = configured else {
        let requires_icon = platform == Platform::Linux
            && selected_formats(project, Platform::Linux)
                .iter()
                .any(|f| f.eq_ignore_ascii_case("appimage"));
        return if requires_icon {
            AppIconStatus::UnsetRequired {
                reason: "AppImage requires a square PNG application icon (1024\u{00D7}1024 recommended).",
            }
        } else {
            AppIconStatus::UnsetOptional
        };
    };

    match loaded {
        ImageAssetStatus::Empty => AppIconStatus::Missing {
            reason: "App icon path is empty.".into(),
        },
        ImageAssetStatus::Missing { reason } => AppIconStatus::Missing {
            reason: reason.clone(),
        },
        ImageAssetStatus::Loaded(img) => {
            let Some((width, height)) = parse_png_dimensions(&img.bytes) else {
                return AppIconStatus::InvalidFormat {
                    reason: "App icon must be a valid PNG file (1024\u{00D7}1024 square PNG recommended).",
                };
            };
            let warning = if width != height {
                Some(format!(
                    "Non-square ({width}\u{00D7}{height}) \u{2014} icons will be stretched to square; 1024\u{00D7}1024 PNG recommended."
                ))
            } else if width < 512 {
                Some(format!(
                    "Small icon ({width}\u{00D7}{height}) \u{2014} 1024\u{00D7}1024 PNG recommended for sharp Retina and store icons."
                ))
            } else if platform == Platform::Macos && width < 1024 {
                Some(format!(
                    "{width}\u{00D7}{height} PNG \u{2014} 1024\u{00D7}1024 recommended for macOS Retina (@2x) icons."
                ))
            } else {
                None
            };
            AppIconStatus::Ready {
                width,
                height,
                byte_len: img.byte_len,
                warning,
            }
        }
    }
}

/// Short platform-specific description of the icon artifacts `cargo-ship`
/// generates from the source PNG.
pub fn icon_output_summary(platform: Platform) -> &'static str {
    match platform {
        Platform::Macos => "Generates AppIcon.icns (16\u{2013}1024 px).",
        Platform::Linux => "Generates hicolor PNGs (16\u{2013}512 px).",
        Platform::Windows => "Generates multi-size icon.ico (16\u{2013}256 px).",
        Platform::Web => {
            "Generates PWA icons (192\u{00D7}192, 512\u{00D7}512) and 32\u{00D7}32 favicon."
        }
        _ => "Generates platform application icons.",
    }
}

/// Pure mapping from a builder [`Project`] (+ optional on-disk `Cargo.toml`
/// metadata and `.lumina` project directory) to a [`ShipConfig`] for `platform`.
pub fn build_ship_config(
    project: &Project,
    crate_meta: Option<&ExportedCrateMeta>,
    platform: Platform,
    project_dir: Option<&Path>,
) -> ShipConfig {
    let fallback_slug = crate_slug(&project.metadata.name);
    let binary_name = crate_meta
        .map(|m| m.binary_name.clone())
        .unwrap_or_else(|| fallback_slug.clone());

    let display_name = {
        let trimmed = project.metadata.name.trim();
        if trimmed.is_empty() {
            binary_name.clone()
        } else {
            trimmed.to_string()
        }
    };

    let version = crate_meta
        .and_then(|m| m.version.clone())
        .unwrap_or_else(|| {
            let trimmed = project.metadata.app_version.trim();
            if trimmed.is_empty() {
                "0.1.0".to_string()
            } else {
                trimmed.to_string()
            }
        });

    let identifier = project
        .ship
        .identifier
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| default_identifier(&fallback_slug));

    let description = {
        let trimmed = project.metadata.description.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };

    let authors: Vec<String> = project
        .metadata
        .authors
        .iter()
        .map(|a| a.trim())
        .filter(|a| !a.is_empty())
        .map(String::from)
        .collect();

    let formats = selected_formats(project, platform);

    let macos = (platform == Platform::Macos).then(|| {
        let mut cfg = MacosConfig::default();
        cfg.signing_identity = non_empty(project.ship.macos_signing_identity.as_deref());
        cfg.apple_id = non_empty(project.ship.macos_apple_id.as_deref());
        cfg.team_id = non_empty(project.ship.macos_team_id.as_deref());
        cfg.api_key_id = non_empty(project.ship.macos_api_key_id.as_deref());
        cfg.api_issuer = non_empty(project.ship.macos_api_issuer.as_deref());
        cfg.background_app = project.ship.macos_background_app;
        cfg
    });

    let linux = (platform == Platform::Linux).then(|| {
        let mut cfg = LinuxConfig::default();
        cfg.formats = formats.clone();
        cfg.category =
            non_empty(project.ship.linux_category.as_deref()).or_else(|| Some("Utility".into()));
        cfg.desktop_entry = project.ship.linux_desktop_entry;
        cfg
    });

    let windows = (platform == Platform::Windows).then(|| {
        let mut cfg = WindowsConfig::default();
        cfg.formats = formats.clone();
        cfg.certificate_thumbprint =
            non_empty(project.ship.windows_certificate_thumbprint.as_deref());
        cfg.timestamp_url = non_empty(project.ship.windows_timestamp_url.as_deref());
        cfg.digest_algorithm = Some("sha256".into());
        cfg
    });

    let web = (platform == Platform::Web).then(|| {
        let mut cfg = WebConfig::default();
        cfg.optimize = project.ship.web_optimize;
        cfg.display_mode = non_empty(project.ship.web_display_mode.as_deref())
            .or_else(|| Some("standalone".into()));
        cfg.service_worker = project.ship.web_service_worker;
        cfg
    });

    let mut package = PackageConfig::new(display_name, version);
    package.binary_name = Some(binary_name);
    package.identifier = Some(identifier);
    package.description = description;
    package.authors = authors;
    package.universal_binary = project.ship.universal_binary;
    package.formats = formats;

    let mut assets = AssetConfig::default();
    assets.files.push(THIRD_PARTY_NOTICES_REL_PATH.to_owned());

    let mut config = ShipConfig::new(package);
    config.icons.source = project
        .ship
        .icon
        .as_deref()
        .and_then(|raw| resolve_icon_path(raw, project_dir));
    config.macos = macos;
    config.windows = windows;
    config.linux = linux;
    config.web = web;
    config.assets = Some(assets);
    config
}

/// Resolves relative `[assets].files` entries against `export_dir` before
/// invoking `ShipPipeline`.
///
/// `cargo-packager` evaluates `Resource::Single` patterns relative to the
/// process working directory rather than `project_dir`; resolving present
/// files to absolute paths ensures `cargo-ship 0.2.1` bundles the exported
/// crate's `THIRD_PARTY_NOTICES.md` regardless of the builder's CWD while
/// deduplicating cleanly with `cargo-ship 0.2.2+`.
pub(crate) fn prepare_ship_config_for_export_dir(config: &mut ShipConfig, export_dir: &Path) {
    let Some(assets) = config.assets.as_mut() else {
        return;
    };

    let mut resolved_files = Vec::with_capacity(assets.files.len());
    for entry in &assets.files {
        let path = Path::new(entry);
        if path.is_absolute() {
            resolved_files.push(entry.clone());
            continue;
        }
        let candidate = export_dir.join(path);
        if candidate.is_file() {
            let abs = std::fs::canonicalize(&candidate).unwrap_or(candidate);
            resolved_files.push(abs.to_string_lossy().into_owned());
        } else if entry != THIRD_PARTY_NOTICES_REL_PATH {
            resolved_files.push(entry.clone());
        }
    }

    if resolved_files.is_empty() {
        config.assets = None;
    } else {
        assets.files = resolved_files;
    }
}

fn non_empty(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parse_cargo_toml_prefers_bin_name_over_package_name() {
        let toml = r#"
[package]
name = "order-pkg"
version = "1.4.2"

[[bin]]
name = "order-cli"
path = "src/main.rs"
"#;
        let meta = parse_cargo_toml_meta(toml).expect("valid Cargo.toml");
        assert_eq!(meta.binary_name, "order-cli");
        assert_eq!(meta.version.as_deref(), Some("1.4.2"));
    }

    #[test]
    fn parse_cargo_toml_falls_back_to_package_name() {
        let toml = "[package]\nname = \"solo-app\"\nversion = \"0.3.0\"\n";
        let meta = parse_cargo_toml_meta(toml).expect("valid Cargo.toml");
        assert_eq!(meta.binary_name, "solo-app");
        assert_eq!(meta.version.as_deref(), Some("0.3.0"));
    }

    #[test]
    fn validate_identifier_checks_reverse_dns() {
        assert!(validate_identifier("com.example.order-history").is_ok());
        assert!(validate_identifier("org.lumina_rs.app2").is_ok());
        assert!(validate_identifier("").is_err());
        assert!(validate_identifier("singleword").is_err());
        assert!(validate_identifier("com..app").is_err());
        assert!(validate_identifier("com.-bad.app").is_err());
        assert!(validate_identifier("com.example.my app").is_err());
    }

    #[test]
    fn build_ship_config_separates_display_and_binary_name_and_respects_cargo_meta() {
        let mut project = Project::new("Order History");
        assert!(!project.ship.universal_binary);
        project.metadata.app_version = "0.2.0".into();
        project.metadata.description = "Track customer orders".into();
        project.metadata.authors = vec!["Acme Studio".into()];
        project.ship.universal_binary = true;

        let meta = ExportedCrateMeta {
            binary_name: "custom-orders-bin".into(),
            version: Some("0.9.1".into()),
        };

        let cfg = build_ship_config(&project, Some(&meta), Platform::Macos, None);
        assert_eq!(cfg.package.name, "Order History");
        assert_eq!(cfg.package.binary_name(), "custom-orders-bin");
        assert_eq!(cfg.package.version, "0.9.1");
        assert_eq!(
            cfg.package.identifier.as_deref(),
            Some("com.example.order-history")
        );
        assert_eq!(
            cfg.package.description.as_deref(),
            Some("Track customer orders")
        );
        assert_eq!(cfg.package.authors, vec!["Acme Studio"]);
        assert!(cfg.package.universal_binary);
        assert_eq!(cfg.package.formats, vec!["app", "dmg"]);
        assert!(cfg.icons.source.is_none());
        assert!(cfg.macos.is_some());
        assert!(cfg.linux.is_none());
    }

    #[test]
    fn build_ship_config_maps_linux_defaults_and_custom_formats() {
        let mut project = Project::new("Notes Pad");
        project.ship.identifier = Some("io.example.notes".into());
        project.ship.linux_category = Some("Development".into());
        project.ship.linux_desktop_entry = false;
        project.ship.formats.insert(
            "linux".into(),
            vec!["deb".into(), "rpm".into(), "appimage".into()],
        );

        let cfg = build_ship_config(&project, None, Platform::Linux, None);
        assert_eq!(cfg.package.name, "Notes Pad");
        assert_eq!(cfg.package.binary_name(), "notes-pad");
        assert_eq!(cfg.package.identifier.as_deref(), Some("io.example.notes"));
        let linux = cfg.linux.expect("linux section");
        assert_eq!(linux.formats, vec!["deb", "rpm", "appimage"]);
        assert_eq!(linux.category.as_deref(), Some("Development"));
        assert!(!linux.desktop_entry);

        // RPM alone does not require an app icon (unlike AppImage).
        project
            .ship
            .formats
            .insert("linux".into(), vec!["rpm".into()]);
        assert_eq!(selected_formats(&project, Platform::Linux), vec!["rpm"]);
        assert_eq!(
            inspect_app_icon(&project, Platform::Linux, &ImageAssetStatus::Empty),
            AppIconStatus::UnsetOptional
        );
    }

    #[test]
    fn build_ship_config_maps_web_options() {
        let mut project = Project::new("Web Counter");
        project.ship.web_optimize = false;
        project.ship.web_service_worker = true;
        project.ship.web_display_mode = Some("minimal-ui".into());

        let cfg = build_ship_config(&project, None, Platform::Web, None);
        assert_eq!(cfg.package.name, "Web Counter");
        assert_eq!(cfg.package.binary_name(), "web-counter");
        assert!(cfg.package.formats.is_empty());
        let web = cfg.web.expect("web section");
        assert_eq!(web.use_trunk, None);
        assert!(!web.optimize);
        assert!(web.service_worker);
        assert_eq!(web.display_mode.as_deref(), Some("minimal-ui"));
    }

    #[test]
    fn build_ship_config_maps_windows_portable_default_and_custom_formats() {
        let mut project = Project::new("TaskFlow");
        let default_cfg = build_ship_config(&project, None, Platform::Windows, None);
        assert_eq!(default_cfg.package.formats, vec!["exe"]);
        let win_default = default_cfg.windows.expect("windows section");
        assert_eq!(win_default.formats, vec!["exe"]);
        assert_eq!(win_default.digest_algorithm.as_deref(), Some("sha256"));

        project
            .ship
            .formats
            .insert("windows".into(), vec!["exe".into(), "nsis".into()]);
        project.ship.windows_certificate_thumbprint = Some("ABCDEF1234".into());
        let custom_cfg = build_ship_config(&project, None, Platform::Windows, None);
        let win_custom = custom_cfg.windows.expect("windows section");
        assert_eq!(win_custom.formats, vec!["exe", "nsis"]);
        assert_eq!(
            win_custom.certificate_thumbprint.as_deref(),
            Some("ABCDEF1234")
        );

        // Stale WiX/MSI entries from older project files fall back to Portable (.exe).
        project
            .ship
            .formats
            .insert("windows".into(), vec!["wix".into(), "msi".into()]);
        assert_eq!(available_formats_for(Platform::Windows), &["exe", "nsis"]);
        assert_eq!(selected_formats(&project, Platform::Windows), vec!["exe"]);
    }

    /// Minimal valid PNG header (signature + IHDR chunk) with explicit `(w, h)`.
    fn png_header_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(24);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn build_ship_config_resolves_relative_and_absolute_icon_paths() {
        let mut project = Project::new("IconApp");
        project.ship.icon = Some("assets/app-icon.png".into());

        // Relative path without a saved project_dir cannot be resolved.
        let unresolved = build_ship_config(&project, None, Platform::Macos, None);
        assert!(unresolved.icons.source.is_none());

        // Relative path resolves against project_dir.
        let proj_dir = Path::new("/tmp/lumina-demo-project");
        let resolved = build_ship_config(&project, None, Platform::Macos, Some(proj_dir));
        assert_eq!(
            resolved.icons.source,
            Some(proj_dir.join("assets/app-icon.png"))
        );

        // Absolute path works even without project_dir.
        let abs = std::env::temp_dir().join("lumina-abs-icon.png");
        project.ship.icon = Some(abs.to_string_lossy().into_owned());
        let abs_cfg = build_ship_config(&project, None, Platform::Linux, None);
        assert_eq!(abs_cfg.icons.source, Some(abs));
    }

    #[test]
    fn inspect_app_icon_reports_optional_required_missing_invalid_and_quality() {
        use crate::assets::{ImageKind, LoadedImage};
        use std::sync::Arc;

        let mut project = Project::new("IconAudit");

        // Unset is optional on macOS and Linux .deb, required on Linux AppImage.
        assert_eq!(
            inspect_app_icon(&project, Platform::Macos, &ImageAssetStatus::Empty),
            AppIconStatus::UnsetOptional
        );
        assert_eq!(
            inspect_app_icon(&project, Platform::Linux, &ImageAssetStatus::Empty),
            AppIconStatus::UnsetOptional
        );
        project
            .ship
            .formats
            .insert("linux".into(), vec!["appimage".into()]);
        let req = inspect_app_icon(&project, Platform::Linux, &ImageAssetStatus::Empty);
        assert!(matches!(req, AppIconStatus::UnsetRequired { .. }));
        assert!(req.is_blocker());

        // Missing file blocks Ship.
        project.ship.icon = Some("assets/missing.png".into());
        let missing = inspect_app_icon(
            &project,
            Platform::Macos,
            &ImageAssetStatus::Missing {
                reason: "File not found: assets/missing.png".into(),
            },
        );
        assert!(matches!(missing, AppIconStatus::Missing { .. }));
        assert!(missing.is_blocker());

        // Non-PNG bytes (e.g. SVG or JPEG) block Ship.
        let svg_loaded = ImageAssetStatus::Loaded(LoadedImage {
            bytes: Arc::from(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".as_slice()),
            kind: ImageKind::Svg,
            byte_len: 42,
            dimensions: Some((1024, 1024)),
            is_animated: false,
        });
        let invalid = inspect_app_icon(&project, Platform::Macos, &svg_loaded);
        assert!(matches!(invalid, AppIconStatus::InvalidFormat { .. }));
        assert!(invalid.is_blocker());

        // 1024x1024 square PNG is Ready with no warning on any platform.
        let ideal_bytes = png_header_bytes(1024, 1024);
        let ideal = ImageAssetStatus::Loaded(LoadedImage {
            byte_len: ideal_bytes.len(),
            bytes: Arc::from(ideal_bytes),
            kind: ImageKind::Raster,
            dimensions: Some((1024, 1024)),
            is_animated: false,
        });
        assert_eq!(
            inspect_app_icon(&project, Platform::Macos, &ideal),
            AppIconStatus::Ready {
                width: 1024,
                height: 1024,
                byte_len: 24,
                warning: None,
            }
        );

        // 512x512 square PNG is clean on Linux, soft Retina advisory on macOS.
        let mid_bytes = png_header_bytes(512, 512);
        let mid = ImageAssetStatus::Loaded(LoadedImage {
            byte_len: mid_bytes.len(),
            bytes: Arc::from(mid_bytes),
            kind: ImageKind::Raster,
            dimensions: Some((512, 512)),
            is_animated: false,
        });
        assert_eq!(
            inspect_app_icon(&project, Platform::Linux, &mid),
            AppIconStatus::Ready {
                width: 512,
                height: 512,
                byte_len: 24,
                warning: None,
            }
        );
        let mac_mid = inspect_app_icon(&project, Platform::Macos, &mid);
        assert!(matches!(
            mac_mid,
            AppIconStatus::Ready {
                warning: Some(_),
                ..
            }
        ));
        assert!(!mac_mid.is_blocker());

        // Non-square PNG emits a non-blocking stretch warning.
        let rect_bytes = png_header_bytes(1024, 512);
        let rect = ImageAssetStatus::Loaded(LoadedImage {
            byte_len: rect_bytes.len(),
            bytes: Arc::from(rect_bytes),
            kind: ImageKind::Raster,
            dimensions: Some((1024, 512)),
            is_animated: false,
        });
        match inspect_app_icon(&project, Platform::Linux, &rect) {
            AppIconStatus::Ready {
                warning: Some(w), ..
            } => assert!(w.contains("Non-square")),
            other => panic!("expected non-square warning, got {other:?}"),
        }

        // Small PNG (< 512px) emits a non-blocking small-icon warning.
        let tiny_bytes = png_header_bytes(128, 128);
        let tiny = ImageAssetStatus::Loaded(LoadedImage {
            byte_len: tiny_bytes.len(),
            bytes: Arc::from(tiny_bytes),
            kind: ImageKind::Raster,
            dimensions: Some((128, 128)),
            is_animated: false,
        });
        match inspect_app_icon(&project, Platform::Windows, &tiny) {
            AppIconStatus::Ready {
                warning: Some(w), ..
            } => assert!(w.contains("Small icon")),
            other => panic!("expected small-icon warning, got {other:?}"),
        }
    }

    #[test]
    fn build_ship_config_maps_macos_api_key_notarization_and_background_app() {
        let mut project = Project::new("MenuAgent");
        let default_json = serde_json::to_string(&project).expect("serialize default");
        assert!(
            !default_json.contains("macos_api_key_id")
                && !default_json.contains("macos_api_issuer")
                && !default_json.contains("macos_background_app"),
            "default ShipSettings must omit unset macOS API key / background_app fields"
        );

        project.ship.macos_signing_identity = Some("-".into());
        project.ship.macos_api_key_id = Some("ABC123DEF4".into());
        project.ship.macos_api_issuer = Some("11111111-2222-3333-4444-555555555555".into());
        project.ship.macos_background_app = true;

        let round_trip: Project = serde_json::from_str(
            &serde_json::to_string(&project).expect("serialize macos ship settings"),
        )
        .expect("deserialize macos ship settings");
        assert_eq!(round_trip.ship, project.ship);

        let cfg = build_ship_config(&round_trip, None, Platform::Macos, None);
        let mac = cfg.macos.expect("macos config");
        assert_eq!(mac.signing_identity.as_deref(), Some("-"));
        assert_eq!(mac.api_key_id.as_deref(), Some("ABC123DEF4"));
        assert_eq!(
            mac.api_issuer.as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
        assert!(mac.background_app);
    }

    #[test]
    fn build_ship_config_wires_third_party_notices_into_assets_and_resolves_for_export_dir() {
        let project = Project::new("NoticeDemo");
        for platform in [
            Platform::Macos,
            Platform::Linux,
            Platform::Windows,
            Platform::Web,
        ] {
            let cfg = build_ship_config(&project, None, platform, None);
            let assets = cfg.assets.as_ref().expect("assets should be configured");
            assert_eq!(
                assets.files,
                vec![THIRD_PARTY_NOTICES_REL_PATH.to_owned()],
                "expected THIRD_PARTY_NOTICES.md in ShipConfig::assets for {platform:?}"
            );
        }

        // When THIRD_PARTY_NOTICES.md exists in export_dir, prepare resolves it to an absolute path.
        let root = std::env::temp_dir().join(format!(
            "lumina-builder-ship-config-notices-{}",
            std::process::id()
        ));
        let populated_dir = root.join("populated");
        let empty_dir = root.join("empty");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&populated_dir).unwrap();
        std::fs::create_dir_all(&empty_dir).unwrap();

        let notice_path = populated_dir.join(THIRD_PARTY_NOTICES_REL_PATH);
        std::fs::write(&notice_path, "# Third-Party Notices\n").unwrap();

        let mut cfg = build_ship_config(&project, None, Platform::Macos, None);
        prepare_ship_config_for_export_dir(&mut cfg, &populated_dir);
        let expected = std::fs::canonicalize(&notice_path).unwrap_or(notice_path);
        assert_eq!(
            cfg.assets.as_ref().map(|a| a.files.clone()),
            Some(vec![expected.to_string_lossy().into_owned()])
        );

        // When export_dir lacks THIRD_PARTY_NOTICES.md, prepare drops the missing entry cleanly.
        let mut missing_cfg = build_ship_config(&project, None, Platform::Linux, None);
        prepare_ship_config_for_export_dir(&mut missing_cfg, &empty_dir);
        assert!(missing_cfg.assets.is_none());

        let _ = std::fs::remove_dir_all(&root);
    }
}
