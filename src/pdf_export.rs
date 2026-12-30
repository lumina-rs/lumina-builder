//! Pure-Rust, zero-GPU vector PDF 1.7 Prototype Deck exporter.
//!
//! Renders one or all project screens cleanly using `lumina::pdf::PdfDocument`,
//! honoring the project's active theme (Light/Dark pole), design tokens,
//! responsive size class, loaded raster/SVG assets, and variable font axes.
//! Works identically across Desktop GUI, WebAssembly (browser Blob download),
//! and headless CI CLI (`lumina-builder export-pdf`).

use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use lumina::pdf::{
    PdfDocument, PdfExportError, PdfExportOptions, PdfFitMode, PdfMargins, PdfMetadata, PdfPageSize,
};
use lumina::{AlignItems, FontFeatures, FontWeight, JustifyContent, Overflow, Space, Style, View};
use lumina_ui::theme::Theme;

use crate::assets::AssetStore;
use crate::canvas::resolve_project_theme_for_pole;
use crate::custom_widgets::CustomWidgetRegistry;
use crate::description::{Project, Screen};

/// Which screens to include in the exported vector PDF deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfDeckScope {
    /// Every screen in project order.
    AllScreens,
    /// Only the screen at the given index (clamped to valid range).
    CurrentScreen(usize),
}

/// Page-size preset for prototype deck PDF export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfDeckPagePreset {
    /// Each page matches its screen's artboard dimensions at 1:1 points (zero margins).
    #[default]
    ArtboardSize,
    /// Standard US Letter (`8.5 × 11 in`) with printable margins and Fit-to-Page scaling.
    Letter,
    /// Standard ISO A4 (`210 × 297 mm`) with printable margins and Fit-to-Page scaling.
    A4,
}

impl PdfDeckPagePreset {
    /// Plain user-facing label shown in the Export Vector PDF dialog.
    pub fn label(self) -> &'static str {
        match self {
            Self::ArtboardSize => "Artboard Size (1:1)",
            Self::Letter => "US Letter",
            Self::A4 => "A4",
        }
    }

    /// All selectable presets in display order.
    pub const ALL: [Self; 3] = [Self::ArtboardSize, Self::Letter, Self::A4];

    /// Whether this preset uses fixed physical paper dimensions (where landscape applies).
    pub fn supports_orientation(self) -> bool {
        !matches!(self, Self::ArtboardSize)
    }

    /// Resolves to the corresponding [`PdfPageSize`] honoring `landscape`.
    pub fn to_pdf_page_size(self, landscape: bool) -> PdfPageSize {
        let base = match self {
            Self::ArtboardSize => PdfPageSize::Auto,
            Self::Letter => PdfPageSize::Letter,
            Self::A4 => PdfPageSize::A4,
        };
        if landscape && self.supports_orientation() {
            base.landscape()
        } else {
            base
        }
    }
}

/// Configuration for [`export_project_to_pdf`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDeckOptions {
    /// Export all screens or only the active screen.
    pub scope: PdfDeckScope,
    /// Target page sizing (`ArtboardSize`, `Letter`, or `A4`).
    pub page_preset: PdfDeckPagePreset,
    /// Rotate fixed paper sizes (`Letter` / `A4`) to landscape orientation.
    pub landscape: bool,
    /// Include a clean title header and page-number footer around each artboard.
    pub include_screen_headers: bool,
    /// Render screens using the project's Dark theme pole (when adaptive).
    pub dark_mode: bool,
}

impl Default for PdfDeckOptions {
    fn default() -> Self {
        Self {
            scope: PdfDeckScope::AllScreens,
            page_preset: PdfDeckPagePreset::ArtboardSize,
            landscape: false,
            include_screen_headers: false,
            dark_mode: false,
        }
    }
}

/// Summary metadata returned alongside the generated PDF bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfDeckSummary {
    /// Number of pages written to the PDF document.
    pub page_count: usize,
    /// Number of screens rendered.
    pub screen_count: usize,
    /// Compressed PDF byte size.
    pub byte_len: usize,
}

/// Sanitizes a project or screen name into a clean lowercase filename slug.
pub fn sanitize_pdf_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "lumina-prototype".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Exports one or all screens of `project` into a compressed vector PDF 1.7 document.
pub fn export_project_to_pdf(
    project: &Project,
    options: &PdfDeckOptions,
    assets: &RefCell<AssetStore>,
    custom_widgets: Option<&RefCell<CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&Path>,
) -> Result<(Vec<u8>, PdfDeckSummary), PdfExportError> {
    let screen_indices: Vec<usize> = match options.scope {
        PdfDeckScope::AllScreens => (0..project.screens.len()).collect(),
        PdfDeckScope::CurrentScreen(idx) => {
            if project.screens.is_empty() {
                Vec::new()
            } else {
                vec![idx.min(project.screens.len() - 1)]
            }
        }
    };

    if screen_indices.is_empty() {
        return Err(PdfExportError::EmptyDocument);
    }

    #[cfg(not(target_arch = "wasm32"))]
    assets.borrow_mut().sync_project(project, project_dir);

    let theme = resolve_project_theme_for_pole(project, options.dark_mode);
    let scheme = project.color_scheme_for_preview(options.dark_mode);
    let page_bg = theme.colors().background;

    let margins = match options.page_preset {
        PdfDeckPagePreset::ArtboardSize => PdfMargins::none(),
        PdfDeckPagePreset::Letter | PdfDeckPagePreset::A4 => PdfMargins::uniform(24.0),
    };
    let px_to_pt = match options.page_preset {
        PdfDeckPagePreset::ArtboardSize => 1.0,
        PdfDeckPagePreset::Letter | PdfDeckPagePreset::A4 => 0.75,
    };

    let pdf_opts = PdfExportOptions::build(|o| {
        o.page_size = options.page_preset.to_pdf_page_size(options.landscape);
        o.margins = margins;
        o.fit_mode = PdfFitMode::FitToPage;
        o.scale = px_to_pt;
        o.background = Some(page_bg);
        o.compress = true;
        o.searchable_text = true;
        o.metadata = PdfMetadata::build(|m| {
            m.title = Some(project.metadata.name.clone());
            m.subject = Some(format!(
                "Lumina Builder Vector Prototype Deck ({} screens)",
                screen_indices.len()
            ));
            m.creator = Some("Lumina Builder".to_string());
        });
    });

    let mut doc = PdfDocument::new(pdf_opts);
    let total_pages = screen_indices.len();

    for (page_i, &screen_idx) in screen_indices.iter().enumerate() {
        let Some(screen) = project.screens.get(screen_idx) else {
            continue;
        };
        let artboard_w = screen.width.max(1.0);
        let artboard_h = screen.height.max(1.0);

        let screen_view = crate::canvas::render_screen_for_export(
            project,
            screen_idx,
            theme.clone(),
            scheme,
            assets,
            custom_widgets,
            #[cfg(not(target_arch = "wasm32"))]
            project_dir,
        );

        let (page_view, layout_w, layout_h) = if options.include_screen_headers {
            wrap_with_deck_header(
                project,
                screen,
                screen_view,
                theme.as_ref(),
                page_i + 1,
                total_pages,
            )
        } else {
            (screen_view, artboard_w, artboard_h)
        };

        doc.add_page_view(page_view, layout_w, layout_h)?;
    }

    let page_count = doc.page_count();
    let bytes = doc.finish()?;
    let summary = PdfDeckSummary {
        page_count,
        screen_count: screen_indices.len(),
        byte_len: bytes.len(),
    };
    Ok((bytes, summary))
}

/// Wraps an artboard view inside a clean vector slide frame with a screen title
/// header and page-number metadata bar.
fn wrap_with_deck_header(
    project: &Project,
    screen: &Screen,
    artboard_view: View,
    theme: &dyn Theme,
    page_num: usize,
    total_pages: usize,
) -> (View, f32, f32) {
    let header_h = 44.0_f32;
    let footer_h = 28.0_f32;
    let pad = 20.0_f32;
    let art_w = screen.width.max(1.0);
    let art_h = screen.height.max(1.0);
    let total_w = art_w + pad * 2.0;
    let total_h = art_h + header_h + footer_h + pad * 2.0;

    let colors = theme.colors();
    let tnum = FontFeatures::new().tabular_figures();

    let header = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .height(header_h)
                .row()
                .align(AlignItems::Center)
                .justify(JustifyContent::SpaceBetween)
                .padding_vh(Space::Px(0.0), Space::Px(pad))
                .background(colors.surface)
                .border_bottom(1.0, colors.border),
        )
        .child(
            View::new()
                .text(&screen.name)
                .font_size(14.0)
                .style(Style::new().font_weight(FontWeight::SemiBold))
                .text_color(colors.text),
        )
        .child(
            View::new()
                .text(format!(
                    "{} \u{00D7} {} px",
                    art_w.round() as u32,
                    art_h.round() as u32
                ))
                .font_size(11.0)
                .font_features(tnum.clone())
                .text_color(colors.text_secondary),
        );

    let framed_artboard = View::new()
        .style(
            Style::new()
                .width(art_w)
                .height(art_h)
                .border(1.0, colors.border)
                .overflow(Overflow::Hidden),
        )
        .child(artboard_view);

    let body = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .flex_grow(1.0)
                .align(AlignItems::Center)
                .justify(JustifyContent::Center)
                .padding(Space::Px(pad))
                .background(colors.surface_elevated),
        )
        .child(framed_artboard);

    let footer = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .height(footer_h)
                .row()
                .align(AlignItems::Center)
                .justify(JustifyContent::SpaceBetween)
                .padding_vh(Space::Px(0.0), Space::Px(pad))
                .background(colors.surface)
                .border_top(1.0, colors.border),
        )
        .child(
            View::new()
                .text(&project.metadata.name)
                .font_size(10.0)
                .text_color(colors.text_secondary),
        )
        .child(
            View::new()
                .text(format!("Page {page_num} of {total_pages}"))
                .font_size(10.0)
                .font_features(tnum)
                .text_color(colors.text_secondary),
        );

    let page = View::new()
        .style(
            Style::new()
                .width(total_w)
                .height(total_h)
                .column()
                .background(colors.background),
        )
        .child(header)
        .child(body)
        .child(footer);

    (page, total_w, total_h)
}

/// Triggers an instant browser file download for a generated PDF on WebAssembly.
#[cfg(target_arch = "wasm32")]
pub fn trigger_browser_download_pdf(filename: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;

    let window = web_sys::window().ok_or_else(|| "browser window unavailable".to_string())?;
    let document = window
        .document()
        .ok_or_else(|| "browser document unavailable".to_string())?;

    let uint8 = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&uint8.buffer());

    let bag = web_sys::BlobPropertyBag::new();
    bag.set_type("application/pdf");

    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &bag)
        .map_err(|_| "failed to construct PDF Blob".to_string())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "failed to allocate object URL for PDF".to_string())?;

    let anchor_el = document
        .create_element("a")
        .map_err(|_| "failed to create download anchor".to_string())?;
    let anchor: web_sys::HtmlAnchorElement = anchor_el
        .dyn_into()
        .map_err(|_| "created element is not an anchor".to_string())?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    anchor.click();

    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_pdf_filename_handles_unicode_and_symbols() {
        assert_eq!(sanitize_pdf_filename("Taskflow Pro!"), "taskflow-pro");
        assert_eq!(sanitize_pdf_filename("   "), "lumina-prototype");
        assert_eq!(sanitize_pdf_filename("My App v2.0"), "my-app-v2-0");
    }

    #[test]
    fn export_project_to_pdf_all_screens_artboard_and_letter() {
        let project = crate::workspace::sample_project();
        let assets = RefCell::new(AssetStore::new());

        let (bytes, summary) = export_project_to_pdf(
            &project,
            &PdfDeckOptions::default(),
            &assets,
            None,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .expect("export sample project deck");

        assert_eq!(summary.screen_count, project.screens.len());
        assert_eq!(summary.page_count, project.screens.len());
        assert!(bytes.starts_with(b"%PDF-1.7\n"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            text.contains(&format!("/Count {}", project.screens.len())),
            "PDF catalog must list all sample screens"
        );

        // Landscape US Letter with slide headers + dark mode
        let letter_opts = PdfDeckOptions {
            scope: PdfDeckScope::AllScreens,
            page_preset: PdfDeckPagePreset::Letter,
            landscape: true,
            include_screen_headers: true,
            dark_mode: true,
        };
        let (letter_bytes, letter_summary) = export_project_to_pdf(
            &project,
            &letter_opts,
            &assets,
            None,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .expect("export landscape letter deck");
        assert_eq!(letter_summary.page_count, project.screens.len());
        assert!(letter_bytes.starts_with(b"%PDF-1.7\n"));
        let letter_str = String::from_utf8_lossy(&letter_bytes);
        assert!(letter_str.contains("/MediaBox [0 0 792 612]"));
    }

    #[test]
    fn export_project_to_pdf_single_screen_emits_one_page() {
        let project = crate::workspace::sample_project();
        let assets = RefCell::new(AssetStore::new());
        let opts = PdfDeckOptions {
            scope: PdfDeckScope::CurrentScreen(0),
            page_preset: PdfDeckPagePreset::A4,
            landscape: false,
            include_screen_headers: true,
            dark_mode: false,
        };
        let (bytes, summary) = export_project_to_pdf(
            &project,
            &opts,
            &assets,
            None,
            #[cfg(not(target_arch = "wasm32"))]
            None,
        )
        .expect("export single screen");
        assert_eq!(summary.page_count, 1);
        assert_eq!(summary.screen_count, 1);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 1"));
        assert!(
            text.contains("/MediaBox [0 0 595.2756 841.8898]"),
            "expected A4 MediaBox in PDF output"
        );
    }
}
