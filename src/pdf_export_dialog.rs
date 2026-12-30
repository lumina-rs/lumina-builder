//! Export Vector PDF Deck modal dialog.
//!
//! Lets designers export one or all screens as a pure-Rust, zero-GPU vector
//! PDF 1.7 document on both desktop (native save dialog) and WebAssembly
//! (instant browser Blob download).

use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

use lumina::{AlignItems, FontFeatures, Signal, Style, View, clone};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    AlertVariant, ButtonVariant, ToastHost, alert, button, checkbox, dialog_shell, scroll_view,
    select_items_with_state, select_option, with_control_size,
};
use lumina_ui::{ControlSize, SelectState};

use crate::assets::AssetStore;
use crate::custom_widgets::CustomWidgetRegistry;
use crate::description::Project;
use crate::pdf_export::{
    PdfDeckOptions, PdfDeckPagePreset, PdfDeckScope, export_project_to_pdf, sanitize_pdf_filename,
};

/// Reactive state for the Export Vector PDF dialog.
#[derive(Clone)]
pub struct PdfExportDialogState {
    /// Whether the dialog is open.
    pub visible: Signal<bool>,
    /// `true` = export all screens; `false` = active screen only.
    pub scope_all: Signal<bool>,
    /// Selected page-size preset index into `PdfDeckPagePreset::ALL`.
    pub page_preset_select: SelectState,
    /// Landscape orientation toggle (applies to US Letter and A4).
    pub landscape: Signal<bool>,
    /// Whether to wrap each screen with a title header and page-number footer.
    pub include_headers: Signal<bool>,
    /// Whether to export using the project's Dark theme pole.
    pub dark_mode: Signal<bool>,
    /// Error message surfaced inside the modal if writing fails.
    pub error_message: Signal<Option<String>>,
}

impl PdfExportDialogState {
    /// Creates a closed dialog state with default Artboard-size settings.
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            scope_all: Signal::new(true),
            page_preset_select: SelectState::new(Some(0)),
            landscape: Signal::new(false),
            include_headers: Signal::new(false),
            dark_mode: Signal::new(false),
            error_message: Signal::new(None),
        }
    }

    /// Opens the dialog seeded with the canvas's active Light/Dark preview pole.
    pub fn open(&self, preview_dark: bool) {
        self.dark_mode.set(preview_dark);
        self.error_message.set(None);
        self.visible.set(true);
    }

    fn current_preset(&self) -> PdfDeckPagePreset {
        let idx = self.page_preset_select.get().unwrap_or(0);
        PdfDeckPagePreset::ALL
            .get(idx)
            .copied()
            .unwrap_or(PdfDeckPagePreset::ArtboardSize)
    }

    fn current_options(&self, active_screen_idx: usize) -> PdfDeckOptions {
        let scope = if self.scope_all.get_untracked() {
            PdfDeckScope::AllScreens
        } else {
            PdfDeckScope::CurrentScreen(active_screen_idx)
        };
        let preset_idx = self.page_preset_select.get_untracked().unwrap_or(0);
        let page_preset = PdfDeckPagePreset::ALL
            .get(preset_idx)
            .copied()
            .unwrap_or(PdfDeckPagePreset::ArtboardSize);
        PdfDeckOptions {
            scope,
            page_preset,
            landscape: self.landscape.get_untracked(),
            include_screen_headers: self.include_headers.get_untracked(),
            dark_mode: self.dark_mode.get_untracked(),
        }
    }
}

/// Builds the Export Vector PDF modal overlay.
#[allow(clippy::too_many_arguments)]
pub fn build_pdf_export_dialog(
    state: &PdfExportDialogState,
    project: Signal<Project>,
    active_screen: Signal<usize>,
    assets: Rc<RefCell<AssetStore>>,
    custom_widgets: Rc<RefCell<CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))] get_project_dir: Rc<dyn Fn() -> Option<PathBuf>>,
    toasts: ToastHost,
) -> View {
    #[cfg(not(target_arch = "wasm32"))]
    let get_project_dir_cb = get_project_dir.clone();
    crate::editor_ui::builder_modal(&state.visible, "pdf-export-modal")
        .content(clone!(
            [
                state => state_clone,
                project,
                active_screen,
                assets,
                custom_widgets,
                toasts
            ],
            move || {
                build_pdf_export_dialog_content(
                    &state_clone,
                    project.clone(),
                    active_screen.clone(),
                    assets.clone(),
                    custom_widgets.clone(),
                    #[cfg(not(target_arch = "wasm32"))]
                    get_project_dir_cb.clone(),
                    toasts.clone(),
                )
            }
        ))
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

#[allow(clippy::too_many_arguments)]
fn build_pdf_export_dialog_content(
    state_clone: &PdfExportDialogState,
    project: Signal<Project>,
    active_screen: Signal<usize>,
    assets: Rc<RefCell<AssetStore>>,
    custom_widgets: Rc<RefCell<CustomWidgetRegistry>>,
    #[cfg(not(target_arch = "wasm32"))] get_project_dir: Rc<dyn Fn() -> Option<PathBuf>>,
    toasts: ToastHost,
) -> View {
    let proj = project.get();
    let screen_count = proj.screens.len();
    let current_idx = active_screen.get().min(screen_count.saturating_sub(1));
    let current_screen_name = proj
        .screens
        .get(current_idx)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "Current Screen".to_string());

    let scope_all = state_clone.scope_all.get();
    let preset = state_clone.current_preset();
    let landscape = state_clone.landscape.get();
    let include_headers = state_clone.include_headers.get();
    let dark_mode = state_clone.dark_mode.get();
    let error_msg = state_clone.error_message.get();

    let page_count = if scope_all {
        screen_count
    } else {
        usize::from(screen_count > 0)
    };
    let theme_label = if proj.is_adaptive() {
        if dark_mode {
            format!("{} (Dark)", proj.effective_dark_app_theme().name())
        } else {
            format!("{} (Light)", proj.app_theme.name())
        }
    } else {
        proj.app_theme.name().to_string()
    };
    let orientation_suffix = if preset.supports_orientation() && landscape {
        " Landscape"
    } else {
        ""
    };
    let page_word = if page_count == 1 { "page" } else { "pages" };
    let summary_text = format!(
        "{page_count} vector {page_word}  \u{00B7}  {}{orientation_suffix}  \u{00B7}  {theme_label}",
        preset.label()
    );

    let theme = ThemeContext::current_theme();
    let colors = theme.colors();

    let mut sections: Vec<View> = Vec::new();

    if let Some(err) = error_msg {
        sections.push(alert(&err).variant(AlertVariant::Error).build());
    }

    // Scope selector
    let all_label = format!("All Screens ({screen_count})");
    let cur_label = format!("Current Screen ({current_screen_name})");
    sections.push(
        vstack([
            label("Screens").tier(TextTier::Subheading).build(),
            with_control_size(ControlSize::Small, || {
                hstack([
                    button(&all_label)
                        .key("pdf-scope-all")
                        .variant(if scope_all {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        })
                        .on_click(clone!([state_clone.scope_all => sig], move || sig.set(true)))
                        .build(),
                    button(&cur_label)
                        .key("pdf-scope-current")
                        .variant(if !scope_all {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        })
                        .truncate()
                        .on_click(clone!([state_clone.scope_all => sig], move || sig.set(false)))
                        .build(),
                ])
                .gap(Space::Sm)
                .build()
            }),
        ])
        .gap(Space::Xs)
        .build(),
    );

    // Page size selector
    let preset_options: Vec<_> = PdfDeckPagePreset::ALL
        .iter()
        .map(|p| select_option(p.label()))
        .collect();
    let mut page_section_children = vec![
        label("Page Size").tier(TextTier::Subheading).build(),
        with_control_size(ControlSize::Small, || {
            select_items_with_state(&preset_options, &state_clone.page_preset_select)
                .build()
                .key("pdf-page-size-select")
        }),
    ];
    if preset.supports_orientation() {
        page_section_children.push(with_control_size(ControlSize::Small, || {
            checkbox(landscape, "Landscape orientation")
                .build()
                .key("pdf-landscape-toggle")
                .on_click(clone!([state_clone.landscape => sig], move || {
                    sig.set(!sig.get_untracked());
                }))
        }));
    }
    sections.push(vstack(page_section_children).gap(Space::Xs).build());

    // Deck options
    let mut opt_children = vec![
        label("Options").tier(TextTier::Subheading).build(),
        with_control_size(ControlSize::Small, || {
            checkbox(
                include_headers,
                "Include screen title header & page numbers",
            )
            .build()
            .key("pdf-headers-toggle")
            .on_click(clone!([state_clone.include_headers => sig], move || {
                sig.set(!sig.get_untracked());
            }))
        }),
    ];
    if proj.is_adaptive() {
        opt_children.push(with_control_size(ControlSize::Small, || {
            checkbox(dark_mode, "Export using Dark appearance")
                .build()
                .key("pdf-dark-mode-toggle")
                .on_click(clone!([state_clone.dark_mode => sig], move || {
                    sig.set(!sig.get_untracked());
                }))
        }));
    }
    sections.push(vstack(opt_children).gap(Space::Xs).build());

    // Live summary strip
    let summary_card = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .padding_vh(lumina::Space::Px(10.0), lumina::Space::Px(12.0))
                .corner_radius(lumina::Radius::Px(6.0))
                .background(colors.surface_elevated)
                .border(1.0, colors.border)
                .column()
                .gap(lumina::Space::Px(4.0)),
        )
        .child(
            View::new()
                .text(summary_text)
                .font_size(12.0)
                .font_features(FontFeatures::new().tabular_figures())
                .text_color(colors.text),
        )
        .child(
            label(if include_headers {
                "Pure vector paths, gradients, and searchable text with slide headers."
            } else {
                "Pure vector paths, gradients, and searchable text — resolution-independent."
            })
            .tier(TextTier::Caption)
            .secondary()
            .build(),
        );
    sections.push(summary_card);

    let body_content = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .column()
                .gap(lumina::Space::Px(14.0))
                .padding(lumina::Space::Px(16.0))
                .align(AlignItems::Stretch),
        )
        .children(sections);

    let body_scroller = scroll_view(body_content)
        .key_prefix("pdf-export-body")
        .build();

    let on_close = clone!([state_clone.visible => vis], move || vis.set(false));

    #[cfg(not(target_arch = "wasm32"))]
    let confirm_label = "Export PDF\u{2026}";
    #[cfg(target_arch = "wasm32")]
    let confirm_label = "Download PDF";

    #[cfg(not(target_arch = "wasm32"))]
    let get_project_dir_cb = get_project_dir.clone();
    let on_export = clone!(
        [
            state_clone => st,
            project,
            active_screen,
            assets,
            custom_widgets,
            toasts
        ],
        move || {
            let proj = project.get_untracked();
            let active_idx = active_screen.get_untracked();
            let opts = st.current_options(active_idx);
            let default_name =
                format!("{}-deck.pdf", sanitize_pdf_filename(&proj.metadata.name));

            #[cfg(not(target_arch = "wasm32"))]
            {
                let proj_dir = get_project_dir_cb();
                let mut cfg = lumina::FileDialogConfig::new()
                    .title("Export Vector PDF Deck")
                    .default_name(&default_name)
                    .filter(lumina::FileFilter::new("PDF Document", &["pdf"]));
                if let Some(ref dir) = proj_dir {
                    cfg = cfg.directory(dir);
                }
                let st_cb = st.clone();
                let toasts_cb = toasts.clone();
                let assets_cb = assets.clone();
                let custom_widgets_cb = custom_widgets.clone();
                lumina::FileDialog::present_save_file(cfg, move |path| {
                    let Some(mut path) = path else {
                        return;
                    };
                    if path.extension().and_then(|e| e.to_str()) != Some("pdf") {
                        path.set_extension("pdf");
                    }
                    match export_project_to_pdf(
                        &proj,
                        &opts,
                        &assets_cb,
                        Some(&custom_widgets_cb),
                        proj_dir.as_deref(),
                    ) {
                        Ok((bytes, summary)) => match std::fs::write(&path, bytes) {
                            Ok(()) => {
                                st_cb.error_message.set(None);
                                st_cb.visible.set(false);
                                let kb = (summary.byte_len as f64 / 1024.0).max(0.1);
                                let word = if summary.page_count == 1 {
                                    "page"
                                } else {
                                    "pages"
                                };
                                toasts_cb.success(format!(
                                    "Exported {} vector {word} ({kb:.1} KB) to {}",
                                    summary.page_count,
                                    path.display()
                                ));
                            }
                            Err(e) => {
                                st_cb
                                    .error_message
                                    .set(Some(format!("Could not write PDF file: {e}")));
                            }
                        },
                        Err(e) => {
                            st_cb
                                .error_message
                                .set(Some(format!("Could not generate PDF: {e}")));
                        }
                    }
                });
            }

            #[cfg(target_arch = "wasm32")]
            {
                match export_project_to_pdf(&proj, &opts, &assets, Some(&custom_widgets)) {
                    Ok((bytes, summary)) => {
                        match crate::pdf_export::trigger_browser_download_pdf(
                            &default_name,
                            &bytes,
                        ) {
                            Ok(()) => {
                                st.error_message.set(None);
                                st.visible.set(false);
                                let kb = (summary.byte_len as f64 / 1024.0).max(0.1);
                                let word = if summary.page_count == 1 {
                                    "page"
                                } else {
                                    "pages"
                                };
                                toasts.success(format!(
                                    "Downloaded {default_name} ({} {word}, {kb:.1} KB)",
                                    summary.page_count
                                ));
                            }
                            Err(e) => {
                                st.error_message
                                    .set(Some(format!("Could not download PDF: {e}")));
                            }
                        }
                    }
                    Err(e) => {
                        st.error_message
                            .set(Some(format!("Could not generate PDF: {e}")));
                    }
                }
            }
        }
    );

    dialog_shell("Export Vector PDF", body_scroller)
        .size(520.0, 440.0)
        .subtitle("Export artboards as a resolution-independent vector PDF 1.7 deck")
        .cancel_label("Cancel")
        .confirm_label(confirm_label)
        .confirm_disabled(screen_count == 0)
        .on_cancel(on_close)
        .on_confirm(on_export)
        .build()
        .with_style(|mut s| {
            s.max_width = lumina::Dimension::Percent(94.0);
            s.max_height = lumina::Dimension::Percent(92.0);
            s.min_width = lumina::Dimension::Px(0.0);
            s
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina::ViewTree;
    use lumina_ui::theme::ThemeContext;

    fn assert_dialog_layout_healthy(state: &PdfExportDialogState) {
        let studio = crate::theme::StudioTheme::light();
        ThemeContext::set_current(ThemeContext::new(studio.clone(), studio));

        let proj = Signal::new(crate::workspace::sample_project());
        let active_screen = Signal::new(0usize);
        let assets = Rc::new(RefCell::new(AssetStore::new()));
        let custom_widgets = Rc::new(RefCell::new(CustomWidgetRegistry::new()));
        let toasts = ToastHost::new();

        let view = build_pdf_export_dialog_content(
            state,
            proj,
            active_screen,
            assets,
            custom_widgets,
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(|| None),
            toasts,
        );

        let mut tree = ViewTree::new(view).expect("dialog tree");
        tree.compute_layout(1280.0, 800.0).expect("dialog layout");

        let (_, scope_all_rect) = tree
            .view_by_key("pdf-scope-all")
            .expect("All Screens button present");
        let (_, page_select_rect) = tree
            .view_by_key("pdf-page-size-select")
            .expect("Page size selector present");
        let (_, headers_rect) = tree
            .view_by_key("pdf-headers-toggle")
            .expect("Headers checkbox present");

        assert!(scope_all_rect.height >= 20.0);
        assert!(page_select_rect.height >= 20.0);
        assert!(headers_rect.height >= 16.0);
        assert!(
            page_select_rect.y > scope_all_rect.y + scope_all_rect.height,
            "Page size row must not overlap Scope row"
        );
        assert!(
            headers_rect.y > page_select_rect.y + page_select_rect.height,
            "Options row must not overlap Page size row"
        );
    }

    #[test]
    fn pdf_export_dialog_default_and_stressed_layout_stay_clean() {
        // Default Artboard Size branch
        let state = PdfExportDialogState::new();
        state.open(false);
        assert_dialog_layout_healthy(&state);

        // Worst-case stressed branch: US Letter + Landscape + Dark mode + Error banner active
        let stressed = PdfExportDialogState::new();
        stressed.open(true);
        stressed.page_preset_select.set(Some(1));
        stressed.landscape.set(true);
        stressed.include_headers.set(true);
        stressed.error_message.set(Some(
            "Permission denied writing to read-only directory.".into(),
        ));
        assert_dialog_layout_healthy(&stressed);
    }
}
