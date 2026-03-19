//! Palette — widget catalog sidebar.
//!
//! Categorized list of all 27 widget types with search/filter.
//! Click an item to add it to the selected container (or the document root).

use std::collections::HashSet;

use lumina::{DragData, EventResult, FontWeight, Signal, View};
use lumina_ui::layout::{label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{TextFieldState, draggable, panel, scroll_view, text_input};

use crate::canvas::PaletteDragPayload;
use crate::description::{Project, Widget, WidgetNode};

// =============================================================================
// Widget Catalog
// =============================================================================

struct WidgetCategory {
    name: &'static str,
    widgets: &'static [&'static str],
}

const CATEGORIES: &[WidgetCategory] = &[
    WidgetCategory {
        name: "Layout",
        widgets: &["VStack", "HStack", "ZStack", "Spacer", "Divider"],
    },
    WidgetCategory {
        name: "Containers",
        widgets: &["ScrollView", "SplitView", "Panel"],
    },
    WidgetCategory {
        name: "Input",
        widgets: &[
            "Button",
            "Checkbox",
            "Toggle",
            "RadioGroup",
            "Slider",
            "TextInput",
            "TextArea",
            "NumberInput",
            "ColorPicker",
            "Select",
        ],
    },
    WidgetCategory {
        name: "Display",
        widgets: &[
            "Label",
            "Image",
            "Icon",
            "Tabs",
            "ProgressBar",
            "Badge",
            "Chip",
        ],
    },
    WidgetCategory {
        name: "Chrome",
        widgets: &["Toolbar", "StatusBar"],
    },
];

// =============================================================================
// Palette State
// =============================================================================

/// Palette state — owns the search filter and references to document/selection.
#[derive(Clone)]
pub struct PaletteState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    search: TextFieldState,
}

impl PaletteState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
    ) -> Self {
        Self {
            project,
            active_screen,
            selection,
            search: TextFieldState::new(""),
        }
    }

    /// Builds the palette panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.font_size();
        let small = theme.small_size();

        let header = label("Palette").font_size(body).color(tc.text).build();

        let search_bar = text_input(&self.search)
            .placeholder("Search widgets\u{2026}")
            .build();

        let filter = self.search.get().to_lowercase();

        let mut items: Vec<View> = vec![header, search_bar];

        for category in CATEGORIES {
            let matching: Vec<&str> = category
                .widgets
                .iter()
                .filter(|w| filter.is_empty() || w.to_lowercase().contains(&filter))
                .copied()
                .collect();

            if matching.is_empty() {
                continue;
            }

            // Category header
            items.push(
                label(category.name)
                    .font_size(small)
                    .color(tc.text_secondary)
                    .weight(FontWeight::Medium)
                    .build(),
            );

            // Widget items (clickable + draggable to canvas)
            for widget_name in matching {
                let project = self.project.clone();
                let active_screen = self.active_screen.clone();
                let sel = self.selection.clone();
                let name = widget_name.to_string();

                let item_view = label(format!("  {widget_name}"))
                    .font_size(body)
                    .color(tc.text)
                    .build()
                    .on_click(move || {
                        add_widget_to_project(&project, &active_screen, &sel, &name);
                    });

                // Make draggable with PaletteDragPayload
                let drag_widget = Widget::default_for_type(widget_name).unwrap_or(Widget::Label {
                    text: widget_name.to_string(),
                });
                let drag_data = DragData::new(PaletteDragPayload {
                    widget: drag_widget,
                });
                items.push(draggable(item_view, drag_data).build());
            }
        }

        let content = vstack(items).gap(4.0).build();
        let scrollable = scroll_view(content)
            .build()
            .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));

        panel()
            .corner_radius(0.0)
            .build(vec![scrollable])
            .with_style(|s| s.width_percent(100.0).height_percent(100.0))
    }
}

// =============================================================================
// Add Widget
// =============================================================================

/// Adds a new widget to the project's active screen. Targets the selected container, or root.
fn add_widget_to_project(
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    sel: &Signal<HashSet<String>>,
    type_name: &str,
) {
    let type_name = type_name.to_string();
    let sel_ids = sel.get_untracked();
    let idx = active_screen.get_untracked();

    project.update(move |proj| {
        let Some(screen) = proj.screens.get_mut(idx) else {
            return;
        };
        let root = &mut screen.root;
        let Some(widget) = Widget::default_for_type(&type_name) else {
            return;
        };
        let new_node = WidgetNode::new(widget);

        // Try to add to the first selected container
        for id in &sel_ids {
            if let Some(parent) = root.find_node_mut(id)
                && parent.widget.is_container()
            {
                parent.children.push(new_node);
                return;
            }
        }

        // Fall back: add to root
        root.children.push(new_node);
    });
}
