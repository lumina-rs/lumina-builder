//! Pure `Project` → `cargo_ship::config::ShipConfig` mapping and exported
//! `Cargo.toml` metadata reader.
//!
//! Because `Cargo.toml` is user-owned after first export, the user may rename
//! the crate or bump its version by hand. [`read_exported_crate_meta`] reads
//! the live `[[bin]]` / `[package]` name and version back before invoking
//! `cargo-ship` so builds never fail minutes in with "binary not found".

use std::path::Path;

use cargo_ship::config::{
    IconConfig, LinuxConfig, MacosConfig, PackageConfig, Platform, ShipConfig, WebConfig,
    WindowsConfig,
};

use crate::description::Project;
use crate::export::crate_slug;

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
    format!("com.example.{slug}")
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
        Platform::Linux => &["deb", "appimage", "pacman"],
        Platform::Windows => &["exe", "nsis"],
        Platform::Web => &[],
    }
}

/// Default output formats offered when the user has not customized formats for `platform`.
pub fn default_formats_for(platform: Platform) -> Vec<String> {
    match platform {
        Platform::Macos => vec!["app".into(), "dmg".into()],
        Platform::Linux => vec!["deb".into()],
        Platform::Windows => vec!["exe".into()],
        Platform::Web => Vec::new(),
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

/// Pure mapping from a builder [`Project`] (+ optional on-disk `Cargo.toml`
/// metadata) to a [`ShipConfig`] for `platform`.
pub fn build_ship_config(
    project: &Project,
    crate_meta: Option<&ExportedCrateMeta>,
    platform: Platform,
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

    let macos = (platform == Platform::Macos).then(|| MacosConfig {
        minimum_system_version: None,
        signing_identity: non_empty(project.ship.macos_signing_identity.as_deref()),
        entitlements: None,
        category: None,
        apple_id: non_empty(project.ship.macos_apple_id.as_deref()),
        team_id: non_empty(project.ship.macos_team_id.as_deref()),
    });

    let linux = (platform == Platform::Linux).then(|| LinuxConfig {
        formats: formats.clone(),
        dependencies: Vec::new(),
        category: non_empty(project.ship.linux_category.as_deref())
            .or_else(|| Some("Utility".into())),
        desktop_entry: project.ship.linux_desktop_entry,
        deb: None,
        appimage: None,
        pacman: None,
    });

    let windows = (platform == Platform::Windows).then(|| WindowsConfig {
        formats: formats.clone(),
        certificate_thumbprint: non_empty(project.ship.windows_certificate_thumbprint.as_deref()),
        timestamp_url: non_empty(project.ship.windows_timestamp_url.as_deref()),
        digest_algorithm: Some("sha256".into()),
        ..WindowsConfig::default()
    });

    let web = (platform == Platform::Web).then(|| WebConfig {
        use_trunk: None,
        optimize: project.ship.web_optimize,
        display_mode: non_empty(project.ship.web_display_mode.as_deref())
            .or_else(|| Some("standalone".into())),
        theme_color: None,
        service_worker: project.ship.web_service_worker,
    });

    ShipConfig {
        package: PackageConfig {
            name: display_name,
            binary_name: Some(binary_name),
            version,
            identifier: Some(identifier),
            description,
            authors,
            license: None,
            homepage: None,
            universal_binary: project.ship.universal_binary,
            formats,
        },
        build: Default::default(),
        icons: IconConfig::default(),
        macos,
        windows,
        linux,
        web,
        assets: None,
        hooks: Default::default(),
        build: Default::default(),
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

        let cfg = build_ship_config(&project, Some(&meta), Platform::Macos);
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
        project
            .ship
            .formats
            .insert("linux".into(), vec!["deb".into(), "appimage".into()]);

        let cfg = build_ship_config(&project, None, Platform::Linux);
        assert_eq!(cfg.package.name, "Notes Pad");
        assert_eq!(cfg.package.binary_name(), "notes-pad");
        assert_eq!(cfg.package.identifier.as_deref(), Some("io.example.notes"));
        let linux = cfg.linux.expect("linux section");
        assert_eq!(linux.formats, vec!["deb", "appimage"]);
        assert_eq!(linux.category.as_deref(), Some("Development"));
        assert!(!linux.desktop_entry);
    }

    #[test]
    fn build_ship_config_maps_web_options() {
        let mut project = Project::new("Web Counter");
        project.ship.web_optimize = false;
        project.ship.web_service_worker = true;
        project.ship.web_display_mode = Some("minimal-ui".into());

        let cfg = build_ship_config(&project, None, Platform::Web);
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
        let default_cfg = build_ship_config(&project, None, Platform::Windows);
        assert_eq!(default_cfg.package.formats, vec!["exe"]);
        let win_default = default_cfg.windows.expect("windows section");
        assert_eq!(win_default.formats, vec!["exe"]);
        assert_eq!(win_default.digest_algorithm.as_deref(), Some("sha256"));

        project
            .ship
            .formats
            .insert("windows".into(), vec!["exe".into(), "nsis".into()]);
        project.ship.windows_certificate_thumbprint = Some("ABCDEF1234".into());
        let custom_cfg = build_ship_config(&project, None, Platform::Windows);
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
}
