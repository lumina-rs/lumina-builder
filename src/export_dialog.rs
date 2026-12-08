//! Export to Rust dialog — modal UI for inspecting generated code and writing
//! `ui.rs`, `main.rs`, and (first-export only) `app.rs` to disk.
//!
//! Opened via File > Export… or Cmd+Shift+E. Uses [`crate::export::generate`]
//! live so validation errors (broken navigation targets, duplicate screen names,
//! unsupported events) surface before anything touches disk, and compares
//! against any existing `.lumina-export-manifest.json` in the target folder so
//! re-exports show exact `app.rs` action items without overwriting user code.

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::rc::Rc;

use lumina::{
    AlignItems, Color, CursorStyle, FontWeight, Overflow, Role, Signal, Style, StyleOverride, View,
};
#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, ThemeColors, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, TextFieldState, scroll_view};
use lumina_ui::{Modal, ModalBackdrop, Radius, ScrollState};

use crate::description::Project;
#[cfg(not(target_arch = "wasm32"))]
use crate::export::{ExportChange, ExportWriteReport, diff, read_manifest, write_to_dir};
use crate::export::{GeneratedProject, generate};

// =============================================================================
// State
// =============================================================================

/// Reactive state for the Export to Rust dialog.
#[derive(Clone)]
pub struct ExportDialogState {
    /// Whether the modal is shown.
    pub visible: Signal<bool>,
    /// Target directory path for exported `.rs` files.
    pub output_dir: TextFieldState,
    /// Active code preview tab (0 = ui.rs, 1 = app.rs, 2 = main.rs).
    preview_tab: Signal<usize>,
    /// Scroll state for the generated code preview pane.
    code_scroll: Signal<ScrollState>,
    /// Last successful write report (shown inline after clicking Export).
    #[cfg(not(target_arch = "wasm32"))]
    last_report: Signal<Option<ExportWriteReport>>,
    /// Last filesystem I/O error, if writing failed.
    #[cfg(not(target_arch = "wasm32"))]
    last_io_error: Signal<Option<String>>,
}

impl ExportDialogState {
    pub fn new() -> Self {
        Self {
            visible: Signal::new(false),
            output_dir: TextFieldState::new(""),
            preview_tab: Signal::new(0),
            code_scroll: Signal::new(ScrollState::new()),
            #[cfg(not(target_arch = "wasm32"))]
            last_report: Signal::new(None),
            #[cfg(not(target_arch = "wasm32"))]
            last_io_error: Signal::new(None),
        }
    }

    /// Opens the dialog, optionally seeding `output_dir` if it is currently blank.
    pub fn open(&self, default_dir: Option<&str>) {
        if self.output_dir.get_untracked().trim().is_empty()
            && let Some(dir) = default_dir
        {
            self.output_dir.set(dir);
        }
        self.code_scroll.set(ScrollState::new());
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.last_report.set(None);
            self.last_io_error.set(None);
        }
        self.visible.set(true);
    }
}

impl Default for ExportDialogState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// Build
// =============================================================================

/// Builds the Export to Rust modal overlay. Reads the current project live via
/// `get_project` whenever the modal opens or rebuilds.
pub fn build_export_dialog(
    state: &ExportDialogState,
    get_project: Rc<dyn Fn() -> Project>,
) -> View {
    let state = state.clone();
    Modal::new(&state.visible)
        .key("export-modal")
        .content(move || {
            let project = get_project();
            build_dialog(&state, &project)
        })
        .backdrop(ModalBackdrop::Blur {
            radius: 4.0,
            tint: Some(Color::BLACK.with_alpha(0.45)),
        })
        .dismiss_on_escape(true)
        .dismiss_on_outside(true)
        .build()
}

fn build_dialog(state: &ExportDialogState, project: &Project) -> View {
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let density = theme.density().scale;
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);

    let generation = generate(project);

    // ── Header ──────────────────────────────────────────────────────────
    let title = label("Export to Rust")
        .typography(theme.text_style(TextTier::Subtitle))
        .color(tc.text)
        .build();

    let summary_text = match &generation {
        Ok(gen_proj) => {
            let s = gen_proj.manifest.screens.len();
            let e = gen_proj.manifest.events.len();
            format!(
                "{}  \u{00B7}  {} screen{}  \u{00B7}  {} event handler{}",
                project.metadata.name,
                s,
                if s == 1 { "" } else { "s" },
                e,
                if e == 1 { "" } else { "s" },
            )
        }
        Err(_) => format!(
            "{}  \u{00B7}  fix export errors before writing files",
            project.metadata.name
        ),
    };
    let subtitle = label(&summary_text)
        .typography(small)
        .color(tc.text_secondary)
        .build();

    let header = vstack(vec![title, subtitle])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(16.0), Space::Px(20.0))
                .flex_shrink(0.0)
        })
        .key("export-header");

    // ── Body ────────────────────────────────────────────────────────────
    let mut body_items: Vec<View> = Vec::new();

    // Target directory selector (desktop only)
    #[cfg(not(target_arch = "wasm32"))]
    let raw_dir = state.output_dir.get();
    #[cfg(not(target_arch = "wasm32"))]
    let target_dir = expand_tilde_path(&raw_dir);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir_label = label("Output directory")
            .typography(small)
            .color(tc.text_secondary)
            .weight(FontWeight::Medium)
            .build();

        let dir_input = widgets::text_input(&state.output_dir)
            .key("export-output-dir")
            .placeholder("/path/to/my-app/src")
            .on_change({
                let report = state.last_report.clone();
                let err = state.last_io_error.clone();
                move |_| {
                    report.set(None);
                    err.set(None);
                }
            })
            .build()
            .with_style(|s| s.flex_grow(1.0).min_width(0.0));

        let browse_btn = widgets::button("Browse\u{2026}")
            .variant(ButtonVariant::Secondary)
            .build()
            .with_style(|s| s.flex_shrink(0.0))
            .on_click({
                let output_dir = state.output_dir.clone();
                let report = state.last_report.clone();
                let err = state.last_io_error.clone();
                move || {
                    let mut config = FileDialogConfig::new().title("Choose Export Directory");
                    let cur = expand_tilde_path(&output_dir.get_untracked());
                    if let Some(existing) = existing_dir_or_parent(&cur) {
                        config = config.directory(existing);
                    }
                    if let Some(chosen) = FileDialog::open_directory(config) {
                        output_dir.set(&chosen.to_string_lossy());
                        report.set(None);
                        err.set(None);
                    }
                }
            });

        let dir_row = hstack(vec![dir_input, browse_btn])
            .gap(Space::Sm)
            .align(AlignItems::Center)
            .build()
            .with_style(|s| s.width_percent(100.0));

        body_items.push(
            vstack(vec![dir_label, dir_row])
                .gap(Space::Xs)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_shrink(0.0)),
        );
    }

    match &generation {
        Err(err) => {
            let err_title = label("Cannot export this project yet")
                .typography(body)
                .color(tc.error)
                .weight(FontWeight::SemiBold)
                .build();
            let err_msg = label(err.to_string())
                .typography(small)
                .color(tc.text)
                .build();
            body_items.push(
                vstack(vec![err_title, err_msg])
                    .gap(Space::Xs)
                    .build()
                    .with_style(|s| {
                        s.width_percent(100.0)
                            .padding(Space::Px(12.0))
                            .background(tc.error.with_alpha(0.10))
                            .border(1.0, tc.error.with_alpha(0.45))
                            .corner_radius(Radius::Px(6.0))
                    })
                    .key("export-error-banner"),
            );
        }
        Ok(generated) => {
            // File plan pills + preflight re-export diff (desktop)
            #[cfg(not(target_arch = "wasm32"))]
            {
                let app_exists = !raw_dir.trim().is_empty() && target_dir.join("app.rs").exists();
                let ui_exists = !raw_dir.trim().is_empty() && target_dir.join("ui.rs").exists();
                let main_exists = !raw_dir.trim().is_empty() && target_dir.join("main.rs").exists();

                let pills = hstack(vec![
                    file_status_pill(
                        "ui.rs",
                        if ui_exists { "Overwrite" } else { "Create" },
                        false,
                        tc,
                        small,
                    ),
                    file_status_pill(
                        "main.rs",
                        if main_exists { "Overwrite" } else { "Create" },
                        false,
                        tc,
                        small,
                    ),
                    file_status_pill(
                        "app.rs",
                        if app_exists {
                            "Preserve (user-owned)"
                        } else {
                            "Create scaffold"
                        },
                        app_exists,
                        tc,
                        small,
                    ),
                ])
                .gap(Space::Sm)
                .align(AlignItems::Center)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));
                body_items.push(pills);

                // Show either the post-export report banner or preflight diff
                if let Some(io_err) = state.last_io_error.get() {
                    body_items.push(
                        label(format!("Export failed: {io_err}"))
                            .typography(small)
                            .color(tc.error)
                            .build()
                            .with_style(|s| {
                                s.width_percent(100.0)
                                    .padding_vh(Space::Px(8.0), Space::Px(10.0))
                                    .background(tc.error.with_alpha(0.10))
                                    .border(1.0, tc.error.with_alpha(0.45))
                                    .corner_radius(Radius::Px(6.0))
                                    .flex_shrink(0.0)
                            }),
                    );
                } else if let Some(report) = state.last_report.get() {
                    body_items.push(build_report_banner(&report, tc, small));
                } else if !raw_dir.trim().is_empty()
                    && let Some(prev) = read_manifest(&target_dir)
                {
                    let changes = diff(&prev, &generated.manifest);
                    if !changes.is_empty() {
                        body_items.push(build_changes_box(
                            "Changes since last export",
                            &changes,
                            tc,
                            small,
                        ));
                    }
                }
            }

            // Code preview tabs + scrollable source box
            body_items.push(build_code_preview(state, generated, tc, small));
        }
    }

    let body_view = vstack(body_items).gap(Space::Md).build().with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .padding_vh(Space::Px(14.0), Space::Px(20.0))
    });

    // ── Footer ──────────────────────────────────────────────────────────
    let foot_note = label("app.rs is preserved automatically on re-export.")
        .typography(small)
        .color(tc.text_tertiary)
        .build();

    let close_btn = widgets::button("Close")
        .variant(ButtonVariant::Ghost)
        .build()
        .with_style(|s| s.flex_shrink(0.0))
        .on_click({
            let visible = state.visible.clone();
            move || visible.set(false)
        });

    let mut footer_items = vec![
        foot_note,
        View::new().with_style(|s| s.flex_grow(1.0)),
        close_btn,
    ];

    #[cfg(not(target_arch = "wasm32"))]
    {
        let can_export = generation.is_ok() && !raw_dir.trim().is_empty();
        let btn_label = if state.last_report.get().is_some() {
            "Export Again"
        } else {
            "Export Files"
        };
        let export_btn = if let Ok(generated) = generation
            && can_export
        {
            widgets::button(btn_label)
                .variant(ButtonVariant::Primary)
                .build()
                .with_style(|s| s.flex_shrink(0.0))
                .on_click({
                    let output_dir = state.output_dir.clone();
                    let last_report = state.last_report.clone();
                    let last_io_error = state.last_io_error.clone();
                    move || {
                        let dir = expand_tilde_path(&output_dir.get_untracked());
                        match write_to_dir(&dir, &generated) {
                            Ok(report) => {
                                last_io_error.set(None);
                                last_report.set(Some(report));
                            }
                            Err(e) => {
                                last_report.set(None);
                                last_io_error.set(Some(e.to_string()));
                            }
                        }
                    }
                })
        } else {
            widgets::button(btn_label)
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .build()
                .with_style(|s| s.flex_shrink(0.0))
        };
        footer_items.push(export_btn);
    }

    let footer = hstack(footer_items)
        .gap(Space::Sm)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .padding_vh(Space::Px(12.0), Space::Px(20.0))
                .flex_shrink(0.0)
        })
        .key("export-footer");

    // ── Container ───────────────────────────────────────────────────────
    let dialog_w = (720.0 * density).round().min(860.0);
    let dialog_h = (560.0 * density).round().min(660.0);

    View::new()
        .style(
            Style::new()
                .width(dialog_w)
                .height(dialog_h)
                .background(tc.surface_elevated)
                .corner_radius(Radius::Px(12.0))
                .border(1.0, tc.border)
                .overflow(Overflow::Hidden)
                .column()
                .gap(Space::Px(0.0)),
        )
        .children(vec![
            header,
            separator(tc).key("export-top-sep"),
            body_view,
            separator(tc).key("export-bottom-sep"),
            footer,
        ])
        .role(Role::Dialog)
        .label("Export to Rust")
}

// =============================================================================
// Helpers
// =============================================================================

fn separator(tc: &ThemeColors) -> View {
    View::new().style(
        Style::new()
            .width_percent(100.0)
            .height(1.0)
            .flex_shrink(0.0)
            .background(tc.border),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn file_status_pill(
    filename: &str,
    status: &str,
    preserved: bool,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let name_view = label(filename)
        .typography(small)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build();
    let badge_color = if preserved {
        tc.success
    } else {
        tc.text_secondary
    };
    let status_view = label(status).typography(small).color(badge_color).build();
    hstack(vec![name_view, status_view])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(move |s| {
            s.padding_vh(Space::Px(4.0), Space::Px(8.0))
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(6.0))
        })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_report_banner(
    report: &ExportWriteReport,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let headline = if report.wrote_app {
        format!(
            "Exported ui.rs, main.rs, and app.rs to {}",
            report.output_dir.display()
        )
    } else {
        format!(
            "Re-exported ui.rs and main.rs to {} (preserved existing app.rs)",
            report.output_dir.display()
        )
    };
    let mut rows = vec![
        label(&headline)
            .typography(small)
            .color(tc.success)
            .weight(FontWeight::SemiBold)
            .build(),
    ];
    for change in report.changes.iter().take(4) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        rows.push(
            label(format!("\u{2022} {}", change.message()))
                .typography(small)
                .color(color)
                .build(),
        );
    }
    if report.changes.len() > 4 {
        rows.push(
            label(format!("… and {} more changes", report.changes.len() - 4))
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }
    vstack(rows).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(10.0))
            .background(tc.success.with_alpha(0.08))
            .border(1.0, tc.success.with_alpha(0.40))
            .corner_radius(Radius::Px(6.0))
            .flex_shrink(0.0)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn build_changes_box(
    title: &str,
    changes: &[ExportChange],
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let mut rows = vec![
        label(title)
            .typography(small)
            .color(tc.text)
            .weight(FontWeight::SemiBold)
            .build(),
    ];
    for change in changes.iter().take(4) {
        let color = if change.needs_action() {
            tc.warning
        } else {
            tc.text_secondary
        };
        rows.push(
            label(format!("\u{2022} {}", change.message()))
                .typography(small)
                .color(color)
                .build(),
        );
    }
    if changes.len() > 4 {
        rows.push(
            label(format!("… and {} more changes", changes.len() - 4))
                .typography(small)
                .color(tc.text_tertiary)
                .build(),
        );
    }
    vstack(rows).gap(Space::Xs).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(8.0), Space::Px(10.0))
            .background(tc.surface)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(6.0))
            .flex_shrink(0.0)
    })
}

fn build_code_preview(
    state: &ExportDialogState,
    generated: &GeneratedProject,
    tc: &ThemeColors,
    small: lumina_ui::theme::TextMetrics,
) -> View {
    let active_tab = state.preview_tab.get().min(2);
    let files = [
        ("ui.rs", generated.ui_rs.as_str()),
        ("app.rs", generated.app_rs.as_str()),
        ("main.rs", generated.main_rs.as_str()),
    ];

    let tab_buttons: Vec<View> = files
        .iter()
        .enumerate()
        .map(|(i, (name, _))| {
            let active = active_tab == i;
            let text_color = if active {
                tc.primary
            } else {
                tc.text_secondary
            };
            let bg = if active {
                tc.primary.with_alpha(0.12)
            } else {
                Color::TRANSPARENT
            };
            label(*name)
                .typography(small)
                .color(text_color)
                .weight(if active {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Normal
                })
                .build()
                .with_style(move |s| {
                    s.padding_vh(Space::Px(4.0), Space::Px(10.0))
                        .background(bg)
                        .corner_radius(Radius::Px(4.0))
                        .cursor(CursorStyle::Pointer)
                        .flex_shrink(0.0)
                })
                .hover_style(StyleOverride::new().background(tc.hover_overlay))
                .role(Role::Tab)
                .label(*name)
                .on_click({
                    let tab = state.preview_tab.clone();
                    let scroll = state.code_scroll.clone();
                    move || {
                        if tab.get_untracked() != i {
                            scroll.set(ScrollState::new());
                            tab.set(i);
                        }
                    }
                })
        })
        .collect();

    let source = files[active_tab].1;
    let line_count = source.lines().count();
    let lines_lbl = label(format!("{line_count} lines"))
        .typography(small)
        .color(tc.text_tertiary)
        .build()
        .with_style(|s| s.flex_shrink(0.0));

    let mut tab_row_items = tab_buttons;
    tab_row_items.push(View::new().with_style(|s| s.flex_grow(1.0)));
    tab_row_items.push(lines_lbl);

    let tab_bar = hstack(tab_row_items)
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build()
        .with_style(|s| s.width_percent(100.0).flex_shrink(0.0));

    let code_view = label(source)
        .typography(small)
        .color(tc.text)
        .build()
        .with_style(|s| s.width_percent(100.0).padding(Space::Px(12.0)));

    let scroller = scroll_view(code_view)
        .fill()
        .scroll(&state.code_scroll)
        .key_prefix("export-preview")
        .build();

    let code_box = View::new()
        .style(
            Style::new()
                .width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .column()
                .overflow(Overflow::Hidden)
                .background(tc.surface)
                .border(1.0, tc.border)
                .corner_radius(Radius::Px(6.0)),
        )
        .child(scroller);

    vstack(vec![tab_bar, code_box])
        .gap(Space::Xs)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_grow(1.0)
                .min_height(0.0)
                .overflow(Overflow::Hidden)
        })
}

#[cfg(not(target_arch = "wasm32"))]
fn expand_tilde_path(raw: &str) -> PathBuf {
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

#[cfg(not(target_arch = "wasm32"))]
fn existing_dir_or_parent(path: &std::path::Path) -> Option<PathBuf> {
    if path.is_dir() {
        Some(path.to_path_buf())
    } else {
        path.parent()
            .filter(|p| p.is_dir())
            .map(std::path::Path::to_path_buf)
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::description::{EventAction, Widget, WidgetNode};
    use lumina::ViewTree;

    #[test]
    fn export_dialog_starts_hidden_and_seeds_default_dir_on_open() {
        let state = ExportDialogState::new();
        assert!(!state.visible.get_untracked());
        state.open(Some("/tmp/demo/src"));
        assert!(state.visible.get_untracked());
        assert_eq!(state.output_dir.get_untracked(), "/tmp/demo/src");
    }

    #[test]
    fn export_dialog_layout_keeps_separators_and_bounds_preview() {
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-preview"));
        let project = Project::new("Demo App");

        let mut tree = ViewTree::new(build_dialog(&state, &project)).expect("dialog");
        tree.compute_layout(1400.0, 900.0).expect("layout");

        let (_, top_sep) = tree.view_by_key("export-top-sep").expect("top sep");
        let (_, bottom_sep) = tree.view_by_key("export-bottom-sep").expect("bottom sep");
        let (_, header) = tree.view_by_key("export-header").expect("header");
        let (_, footer) = tree.view_by_key("export-footer").expect("footer");
        let (_, preview) = tree
            .view_by_key("export-preview-scroll-viewport")
            .expect("preview scroller");

        assert!(top_sep.height >= 1.0, "top sep collapsed: {top_sep:?}");
        assert!(
            bottom_sep.height >= 1.0,
            "bottom sep collapsed: {bottom_sep:?}"
        );
        assert!(
            preview.y >= header.y + header.height,
            "preview ({}) overlapped header ({})",
            preview.y,
            header.y + header.height
        );
        assert!(
            preview.y + preview.height <= footer.y + 0.5,
            "preview bottom ({}) overlapped footer ({})",
            preview.y + preview.height,
            footer.y
        );
    }

    #[test]
    fn export_dialog_surfaces_broken_nav_error_banner() {
        let state = ExportDialogState::new();
        state.open(Some("/tmp/lumina-export-error"));
        let mut project = Project::new("Broken");
        let mut btn = WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: Default::default(),
        });
        btn.events.insert(
            "on_click".to_string(),
            EventAction::navigate_to("NonExistentScreen"),
        );
        project.screens[0].root.children.push(btn);

        let tree = ViewTree::new(build_dialog(&state, &project)).expect("dialog");
        assert!(
            tree.find_view_by_key("export-error-banner").is_some(),
            "expected broken navigation error banner"
        );
    }
}
