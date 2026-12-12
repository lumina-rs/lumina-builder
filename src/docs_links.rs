//! Browser links into the Lumina Builder Manual.
//!
//! On WebAssembly, opens root-relative `/docs/builder/...` paths on the current
//! site origin so links work identically on local dev servers, GitHub Pages, or
//! any custom host. On desktop, resolves against `LUMINA_DOCS_URL` when set and
//! otherwise [`DEFAULT_DOCS_BASE_URL`].

use crate::materials_view::WorkspaceMode;

/// Default public base URL for the hosted Lumina Builder Manual on desktop.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub const DEFAULT_DOCS_BASE_URL: &str = "https://lumina-rs.github.io/docs/builder";

/// Environment variable overriding [`DEFAULT_DOCS_BASE_URL`] on desktop.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub const DOCS_BASE_URL_ENV: &str = "LUMINA_DOCS_URL";

/// Relative HTML filename inside `/docs/builder/` for each workspace mode.
pub const fn chapter_file_for(mode: WorkspaceMode) -> &'static str {
    match mode {
        WorkspaceMode::Screens => "screens-and-layout.html",
        WorkspaceMode::Flow => "flow-and-navigation.html",
        WorkspaceMode::Theme => "theme-studio.html",
        WorkspaceMode::Materials => "materials.html",
        WorkspaceMode::Distribute => "distribute.html",
    }
}

/// Returns the manual overview URL (`/docs/builder/`).
pub fn manual_home_url() -> String {
    join_base_and_page(&resolved_base_url(), "")
}

/// Returns the manual chapter URL matching `mode`.
pub fn manual_url_for(mode: WorkspaceMode) -> String {
    join_base_and_page(&resolved_base_url(), chapter_file_for(mode))
}

fn resolved_base_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        "/docs/builder".to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var(DOCS_BASE_URL_ENV)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_DOCS_BASE_URL.to_string())
    }
}

fn join_base_and_page(base: &str, page: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if page.is_empty() {
        format!("{trimmed}/")
    } else {
        format!("{trimmed}/{}", page.trim_start_matches('/'))
    }
}

/// Validates that `url` is an `http://`, `https://`, or root-relative `/` URL
/// with no whitespace or control characters that could confuse OS launchers.
fn validate_url(url: &str) -> Result<(), String> {
    let valid_scheme =
        url.starts_with("https://") || url.starts_with("http://") || url.starts_with('/');
    if !valid_scheme {
        return Err(format!("unsupported documentation URL scheme: {url}"));
    }
    if url
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '"' | '\''))
    {
        return Err("documentation URL contains invalid characters".to_string());
    }
    Ok(())
}

/// Opens the Lumina Builder Manual home page in the user's browser.
pub fn open_manual_home() -> Result<(), String> {
    open_url(&manual_home_url())
}

/// Opens the Lumina Builder Manual chapter for `mode` in the user's browser.
pub fn open_mode_manual(mode: WorkspaceMode) -> Result<(), String> {
    open_url(&manual_url_for(mode))
}

/// Opens `url` in the system browser (desktop) or a new browser tab (WebAssembly).
pub fn open_url(url: &str) -> Result<(), String> {
    validate_url(url)?;

    #[cfg(target_arch = "wasm32")]
    {
        let window = web_sys::window().ok_or_else(|| "browser window unavailable".to_string())?;
        window
            .open_with_url_and_target_and_features(url, "_blank", "noopener,noreferrer")
            .map_err(|_| format!("browser blocked opening {url}"))?;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(format!("desktop URL must use http:// or https://: {url}"));
        }
        spawn_desktop_browser(url)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_desktop_browser(url: &str) -> Result<(), String> {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(url);
        c
    };

    #[cfg(target_os = "windows")]
    let mut cmd = {
        // Avoid `cmd /C start` shell metacharacter parsing; rundll32 hands the
        // URL straight to ShellExecute's default browser handler.
        let mut c = Command::new("rundll32.exe");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        c
    };

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to open browser for {url}: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_workspace_mode_maps_to_distinct_manual_chapter() {
        let mut seen = std::collections::HashSet::new();
        for mode in WorkspaceMode::ALL {
            let file = chapter_file_for(mode);
            assert!(
                file.ends_with(".html"),
                "expected .html chapter for {mode:?}"
            );
            assert!(seen.insert(file), "duplicate chapter filename {file}");
        }
        assert_eq!(seen.len(), WorkspaceMode::ALL.len());
    }

    #[test]
    fn join_base_and_page_normalizes_slashes() {
        assert_eq!(
            join_base_and_page("https://lumina-rs.github.io/docs/builder/", ""),
            "https://lumina-rs.github.io/docs/builder/"
        );
        assert_eq!(
            join_base_and_page("https://lumina-rs.github.io/docs/builder", "materials.html"),
            "https://lumina-rs.github.io/docs/builder/materials.html"
        );
        assert_eq!(
            join_base_and_page("/docs/builder/", "/distribute.html"),
            "/docs/builder/distribute.html"
        );
    }

    #[test]
    fn validate_url_allows_safe_links_and_rejects_unsafe_schemes_or_chars() {
        assert!(validate_url("https://lumina-rs.github.io/docs/builder/").is_ok());
        assert!(validate_url("http://127.0.0.1:8889/docs/builder/materials.html").is_ok());
        assert!(validate_url("/docs/builder/screens-and-layout.html").is_ok());

        for bad in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://example.com/a b",
            "https://example.com/a\"b",
            "https://example.com/a\nb",
        ] {
            assert!(validate_url(bad).is_err(), "expected rejection for {bad:?}");
        }
    }
}
