//! Palette — widget catalog sidebar.
//!
//! Categorized list of all 41 widget types with collapsible categories,
//! search/filter, drag-to-canvas, and tooltip previews.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use lumina::{
    AlignItems, CursorStyle, DragData, EventResult, Key, KeyEvent, Role, Signal, Style,
    StyleOverride, View, clone,
};
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::Tooltip;
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::widgets::{
    ControlSize, TextFieldState, ToastHost, disclosure_group_controlled, draggable, icon, panel,
    scroll_view, text_input, with_control_size,
};
use lumina_ui::{Radius, ScrollController};

use crate::canvas::PaletteDragPayload;
use crate::description::{
    ComponentDef, ComponentId, Dimension, NodeStyle, Project, RepeaterBinding, Widget, WidgetNode,
};
use crate::edit;
use crate::icons::TreeIcons;
use crate::undo::UndoStack;

// =============================================================================
// Widget Catalog
// =============================================================================

struct WidgetEntry {
    name: &'static str,
    description: &'static str,
}

struct WidgetCategory {
    name: &'static str,
    widgets: &'static [WidgetEntry],
}

const CATEGORIES: &[WidgetCategory] = &[
    WidgetCategory {
        name: "Layout",
        widgets: &[
            WidgetEntry {
                name: "VStack",
                description: "Vertical stack \u{2014} arranges children top to bottom",
            },
            WidgetEntry {
                name: "HStack",
                description: "Horizontal stack \u{2014} arranges children left to right",
            },
            WidgetEntry {
                name: "ZStack",
                description: "Z-axis stack \u{2014} layers children on top of each other",
            },
            WidgetEntry {
                name: "Spacer",
                description: "Flexible space that pushes siblings apart",
            },
            WidgetEntry {
                name: "Divider",
                description: "Thin line separating content sections",
            },
            WidgetEntry {
                name: "RouteOutlet",
                description: "Content slot inside a Shell screen where routed pages mount",
            },
            WidgetEntry {
                name: "ComponentSlot",
                description: "Content slot inside a reusable Component where instance children mount",
            },
        ],
    },
    WidgetCategory {
        name: "Containers",
        widgets: &[
            WidgetEntry {
                name: "ScrollView",
                description: "Scrollable container for overflowing content",
            },
            WidgetEntry {
                name: "SplitView",
                description: "Resizable split pane with a draggable divider",
            },
            WidgetEntry {
                name: "Panel",
                description: "Grouped content area with a subtle background",
            },
        ],
    },
    WidgetCategory {
        name: "Input",
        widgets: &[
            WidgetEntry {
                name: "Button",
                description: "Clickable button with text label",
            },
            WidgetEntry {
                name: "Checkbox",
                description: "Boolean toggle with a label",
            },
            WidgetEntry {
                name: "Toggle",
                description: "On/off switch control",
            },
            WidgetEntry {
                name: "RadioGroup",
                description: "Mutually exclusive option set",
            },
            WidgetEntry {
                name: "SegmentedControl",
                description: "Compact horizontal segmented option picker",
            },
            WidgetEntry {
                name: "Slider",
                description: "Drag handle for numeric range input",
            },
            WidgetEntry {
                name: "TextInput",
                description: "Single-line text entry field",
            },
            WidgetEntry {
                name: "TextArea",
                description: "Multi-line text entry field",
            },
            WidgetEntry {
                name: "NumberInput",
                description: "Numeric input with increment/decrement",
            },
            WidgetEntry {
                name: "ColorPicker",
                description: "Color selection control",
            },
            WidgetEntry {
                name: "DatePicker",
                description: "Date input with popover calendar",
            },
            WidgetEntry {
                name: "Calendar",
                description: "Inline single-date or date-range calendar grid",
            },
            WidgetEntry {
                name: "Select",
                description: "Dropdown menu for choosing one option",
            },
            WidgetEntry {
                name: "Combobox",
                description: "Searchable dropdown with live filtering and optional custom entry",
            },
        ],
    },
    WidgetCategory {
        name: "Display",
        widgets: &[
            WidgetEntry {
                name: "Label",
                description: "Static text display",
            },
            WidgetEntry {
                name: "Image",
                description: "Raster or vector image display",
            },
            WidgetEntry {
                name: "Icon",
                description: "Small symbolic glyph",
            },
            WidgetEntry {
                name: "Tabs",
                description: "Tabbed content switcher",
            },
            WidgetEntry {
                name: "ProgressBar",
                description: "Determinate progress indicator",
            },
            WidgetEntry {
                name: "Badge",
                description: "Compact status label (success, warning, error)",
            },
            WidgetEntry {
                name: "Chip",
                description: "Selectable tag or filter token",
            },
        ],
    },
    WidgetCategory {
        name: "Data",
        widgets: &[
            WidgetEntry {
                name: "Repeater",
                description: "Stack container that repeats its children once per collection item",
            },
            WidgetEntry {
                name: "Table",
                description: "Data grid with typed columns and sortable headers",
            },
            WidgetEntry {
                name: "TreeView",
                description: "Hierarchical collapsible tree with disclosure arrows",
            },
            WidgetEntry {
                name: "ListView",
                description: "Scrollable list with selection and item click handling",
            },
        ],
    },
    WidgetCategory {
        name: "Navigation",
        widgets: &[
            WidgetEntry {
                name: "Breadcrumb",
                description: "Clickable path segments showing navigation hierarchy",
            },
            WidgetEntry {
                name: "MenuBar",
                description: "Horizontal menu bar with dropdown menus",
            },
        ],
    },
    WidgetCategory {
        name: "Feedback",
        widgets: &[
            WidgetEntry {
                name: "Spinner",
                description: "Animated loading indicator with optional label",
            },
            WidgetEntry {
                name: "Alert",
                description: "Inline status banner for info, success, warning, or error messages",
            },
            WidgetEntry {
                name: "EmptyState",
                description: "Centered placeholder when a list or view has no content yet",
            },
            WidgetEntry {
                name: "ErrorState",
                description: "Recoverable error screen with message and retry action",
            },
            WidgetEntry {
                name: "Skeleton",
                description: "Animated loading placeholder shapes matching upcoming content",
            },
        ],
    },
    WidgetCategory {
        name: "Compound",
        widgets: &[
            WidgetEntry {
                name: "RichLabel",
                description: "Styled text with inline formatting spans",
            },
            WidgetEntry {
                name: "IconButton",
                description: "Icon-only button for toolbars and compact actions",
            },
            WidgetEntry {
                name: "Menu",
                description: "Popup menu with items, sections, and separators",
            },
        ],
    },
    WidgetCategory {
        name: "Chrome",
        widgets: &[
            WidgetEntry {
                name: "Toolbar",
                description: "Horizontal bar for action buttons and controls",
            },
            WidgetEntry {
                name: "StatusBar",
                description: "Bottom bar for contextual information",
            },
        ],
    },
];

/// Every catalog entry `(category, name, description)` offered by the palette.
pub(crate) fn catalog_entries() -> impl Iterator<Item = (&'static str, &'static str, &'static str)>
{
    CATEGORIES.iter().flat_map(|category| {
        category
            .widgets
            .iter()
            .map(move |entry| (category.name, entry.name, entry.description))
    })
}

/// Every raw widget type name the palette offers (excludes compound presets
/// like `"Repeater"` which instantiate a configured container).
#[cfg(test)]
pub(crate) fn widget_type_names() -> impl Iterator<Item = &'static str> {
    CATEGORIES.iter().flat_map(|category| {
        category
            .widgets
            .iter()
            .filter(|entry| entry.name != "Repeater")
            .map(|widget| widget.name)
    })
}

/// Builds the drag payload for a palette entry.
fn palette_drag_payload(entry_name: &str) -> PaletteDragPayload {
    if entry_name == "Repeater" {
        return PaletteDragPayload {
            widget: Widget::VStack { gap: Some(8.0) },
            name: Some("Repeater".into()),
            repeater: Some(RepeaterBinding::default()),
        };
    }
    PaletteDragPayload {
        widget: Widget::default_for_type(entry_name).unwrap_or(Widget::Label {
            text: entry_name.to_string(),
        }),
        name: None,
        repeater: None,
    }
}

/// Builds a fresh `WidgetNode` for a palette entry (click-to-add).
fn build_palette_node(entry_name: &str) -> Option<WidgetNode> {
    if entry_name == "Repeater" {
        return Some(
            WidgetNode::new(Widget::VStack { gap: Some(8.0) })
                .with_name("Repeater")
                .with_repeater(RepeaterBinding::default())
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                }),
        );
    }
    Widget::default_for_type(entry_name).map(WidgetNode::new)
}

// =============================================================================
// Palette State
// =============================================================================

/// Builds a fresh `WidgetNode` for a custom widget manifest (or an opaque Slot
/// when `manifest` is `None`).
fn build_custom_palette_node(
    manifest: Option<&crate::custom_widgets::CustomWidgetManifest>,
) -> WidgetNode {
    match manifest {
        Some(m) => WidgetNode::new(Widget::Custom {
            type_name: m.name.clone(),
            properties: m.default_properties(),
        }),
        None => WidgetNode::new(Widget::Custom {
            type_name: "MySlot".to_string(),
            properties: std::collections::BTreeMap::new(),
        }),
    }
}

/// Builds the drag payload for a custom widget manifest (or opaque Slot).
fn custom_drag_payload(
    manifest: Option<&crate::custom_widgets::CustomWidgetManifest>,
) -> PaletteDragPayload {
    match manifest {
        Some(m) => PaletteDragPayload {
            widget: Widget::Custom {
                type_name: m.name.clone(),
                properties: m.default_properties(),
            },
            name: None,
            repeater: None,
        },
        None => PaletteDragPayload {
            widget: Widget::Custom {
                type_name: "MySlot".to_string(),
                properties: std::collections::BTreeMap::new(),
            },
            name: None,
            repeater: None,
        },
    }
}

/// Palette state — owns the search filter and references to document/selection.
#[derive(Clone)]
pub struct PaletteState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    active_component: Signal<Option<ComponentId>>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    search: TextFieldState,
    /// Which categories are expanded (by name). All expanded by default.
    expanded: Signal<HashSet<&'static str>>,
    /// Scroll state for the palette content.
    pub scroll: ScrollController,
    custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
    custom_widgets_revision: Signal<u64>,
}

impl PaletteState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        let mut all_expanded: HashSet<&'static str> = CATEGORIES.iter().map(|c| c.name).collect();
        all_expanded.insert("Components");
        all_expanded.insert("Custom");
        Self {
            project,
            active_screen,
            active_component: Signal::new(None),
            selection,
            undo,
            toasts,
            search: TextFieldState::new(""),
            expanded: Signal::new(all_expanded),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("palette"),
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
            custom_widgets_revision: Signal::new(0),
        }
    }

    /// Connects the palette to the workspace's shared active-component signal.
    pub fn with_active_component(mut self, active_component: Signal<Option<ComponentId>>) -> Self {
        self.active_component = active_component;
        self
    }

    /// Connects the palette to the workspace's shared custom widget registry (§1.12).
    pub fn with_custom_widgets(
        mut self,
        custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,
        custom_widgets_revision: Signal<u64>,
    ) -> Self {
        self.custom_widgets = custom_widgets;
        self.custom_widgets_revision = custom_widgets_revision;
        self
    }

    /// Inserts a built-in palette widget by type name into the active screen or
    /// component (used by both the palette click-to-add and the Command Palette).
    pub fn add_widget(&self, type_name: &str) {
        add_widget_to_project(
            &self.project,
            &self.active_screen,
            &self.active_component,
            &self.selection,
            &self.undo,
            &self.toasts,
            type_name,
        );
    }

    /// Builds the palette panel view.
    pub fn build(&self) -> View {
        with_control_size(ControlSize::Small, || self.build_inner())
    }

    fn build_inner(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);

        let search_text = self.search.get();
        let filter = search_text.trim().to_lowercase();
        let is_searching = !filter.is_empty();

        // Compute the first matching widget (reusable component, built-in, Slot, or custom manifest)
        // so Enter in search inserts it directly.
        let project_components: Vec<ComponentDef> = self.project.get().components;
        enum TopPaletteMatch {
            Component(ComponentId),
            Builtin(&'static str),
            CustomSlot,
            CustomManifest(crate::custom_widgets::CustomWidgetManifest),
        }
        let top_match: Option<TopPaletteMatch> = if is_searching {
            project_components
                .iter()
                .find(|c| {
                    c.name.to_lowercase().contains(&filter)
                        || c.description.to_lowercase().contains(&filter)
                })
                .map(|c| TopPaletteMatch::Component(c.id.clone()))
                .or_else(|| {
                    CATEGORIES
                        .iter()
                        .flat_map(|c| c.widgets.iter())
                        .find(|w| {
                            w.name.to_lowercase().contains(&filter)
                                || w.description.to_lowercase().contains(&filter)
                        })
                        .map(|w| TopPaletteMatch::Builtin(w.name))
                })
                .or_else(|| {
                    if "slot".contains(&filter) || "custom".contains(&filter) {
                        Some(TopPaletteMatch::CustomSlot)
                    } else {
                        self.custom_widgets
                            .borrow()
                            .iter()
                            .find(|m| {
                                m.name.to_lowercase().contains(&filter)
                                    || m.constructor.to_lowercase().contains(&filter)
                            })
                            .cloned()
                            .map(TopPaletteMatch::CustomManifest)
                    }
                })
        } else {
            None
        };

        let search_input = text_input(&self.search)
            .key("palette-search")
            .placeholder("Search widgets\u{2026}")
            .on_submit(clone!([self => pal], move |_| {
                match &top_match {
                    Some(TopPaletteMatch::Component(cid)) => {
                        let node = WidgetNode::new(Widget::ComponentInstance {
                            component_id: cid.clone(),
                            overrides: std::collections::BTreeMap::new(),
                        });
                        insert_palette_node(
                            &pal.project,
                            &pal.active_screen,
                            &pal.active_component,
                            &pal.selection,
                            &pal.undo,
                            &pal.toasts,
                            node,
                        );
                        pal.search.set("");
                    }
                    Some(TopPaletteMatch::Builtin(name)) => {
                        add_widget_to_project(
                            &pal.project,
                            &pal.active_screen,
                            &pal.active_component,
                            &pal.selection,
                            &pal.undo,
                            &pal.toasts,
                            name,
                        );
                        pal.search.set("");
                    }
                    Some(TopPaletteMatch::CustomSlot) => {
                        let node = build_custom_palette_node(None);
                        insert_palette_node(
                            &pal.project,
                            &pal.active_screen,
                            &pal.active_component,
                            &pal.selection,
                            &pal.undo,
                            &pal.toasts,
                            node,
                        );
                        pal.search.set("");
                    }
                    Some(TopPaletteMatch::CustomManifest(manifest)) => {
                        let node = build_custom_palette_node(Some(manifest));
                        insert_palette_node(
                            &pal.project,
                            &pal.active_screen,
                            &pal.active_component,
                            &pal.selection,
                            &pal.undo,
                            &pal.toasts,
                            node,
                        );
                        pal.search.set("");
                    }
                    None => {}
                }
            }))
            .build()
            .flex_fill();
        let search_bar = if search_text.is_empty() {
            search_input.fill_width()
        } else {
            let clear_btn = lumina_ui::widgets::icon_button(
                lumina_ui::WidgetIcons::builtin().close,
                "Clear widget search",
            )
            .size(12.0)
            .color(tc.text_secondary)
            .build()
            .on_click_event(clone!([self.search => search], move |_| {
                search.set("");
                EventResult::Consume
            }));
            hstack(vec![search_input, clear_btn])
                .gap(Space::Xs)
                .build()
                .fill_width()
        };

        let header_block = View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_shrink(0.0)
                    .padding_edges(Space::Sm, Space::Px(10.0), Space::Sm, Space::Px(10.0)),
            )
            .focusable(false)
            .on_key_down(clone!([self.search => search], move |evt| {
                if matches!(
                    evt,
                    KeyEvent::Down {
                        key: Key::Escape,
                        ..
                    }
                ) && !search.get_untracked().is_empty()
                {
                    search.set("");
                    return EventResult::Consume;
                }
                EventResult::Propagate
            }))
            .child(search_bar);

        let expanded = self.expanded.get();
        let _ = self.custom_widgets_revision.get();

        let mut items: Vec<View> = Vec::new();

        // Reusable Components category at top whenever the project defines any.
        if !project_components.is_empty() {
            let matching_comps: Vec<&ComponentDef> = project_components
                .iter()
                .filter(|c| {
                    filter.is_empty()
                        || c.name.to_lowercase().contains(&filter)
                        || c.description.to_lowercase().contains(&filter)
                })
                .collect();
            if !matching_comps.is_empty() {
                let is_expanded = is_searching || expanded.contains("Components");
                let rows: Vec<View> = matching_comps
                    .into_iter()
                    .map(|comp| {
                        self.build_component_palette_item(comp, body, tc.text, tc.hover_overlay)
                    })
                    .collect();
                let body_view = vstack(rows).gap(Space::Px(2.0)).build();
                items.push(
                    disclosure_group_controlled(
                        "Components",
                        is_expanded,
                        clone!([self.expanded => expanded_sig], move || {
                            expanded_sig.update(|set| {
                                if set.contains("Components") {
                                    set.remove("Components");
                                } else {
                                    set.insert("Components");
                                }
                            });
                        }),
                        move || body_view,
                    )
                    .theme(&*theme)
                    .build(),
                );
            }
        }

        for category in CATEGORIES {
            let matching: Vec<&WidgetEntry> = category
                .widgets
                .iter()
                .filter(|w| {
                    filter.is_empty()
                        || w.name.to_lowercase().contains(&filter)
                        || w.description.to_lowercase().contains(&filter)
                })
                .collect();

            if matching.is_empty() {
                continue;
            }

            let is_expanded = is_searching || expanded.contains(category.name);
            let cat_name = category.name;
            let rows: Vec<View> = matching
                .into_iter()
                .map(|entry| {
                    self.build_widget_item(
                        entry,
                        body,
                        tc.text,
                        tc.text_secondary,
                        tc.hover_overlay,
                    )
                })
                .collect();
            let body_view = vstack(rows).gap(Space::Px(2.0)).build();
            items.push(
                disclosure_group_controlled(
                    cat_name,
                    is_expanded,
                    clone!([self.expanded => expanded_sig], move || {
                        expanded_sig.update(|set| {
                            if set.contains(cat_name) {
                                set.remove(cat_name);
                            } else {
                                set.insert(cat_name);
                            }
                        });
                    }),
                    move || body_view,
                )
                .theme(&*theme)
                .build(),
            );
        }

        // Custom category (§1.12): always offers "Custom Widget" plus any manifested widgets
        // loaded from `<project_dir>/widgets/*.json`.
        {
            let mut custom_rows: Vec<(
                String,
                String,
                Option<crate::custom_widgets::CustomWidgetManifest>,
            )> = Vec::new();
            let slot_desc = "Placeholder widget implemented in your project code".to_string();
            if filter.is_empty()
                || "slot".contains(&filter)
                || "custom".contains(&filter)
                || slot_desc.to_lowercase().contains(&filter)
            {
                custom_rows.push(("Custom Widget".to_string(), slot_desc, None));
            }
            for manifest in self.custom_widgets.borrow().iter() {
                let desc = format!("Custom widget: {}", manifest.name);
                if filter.is_empty()
                    || manifest.name.to_lowercase().contains(&filter)
                    || manifest.constructor.to_lowercase().contains(&filter)
                    || "custom".contains(&filter)
                {
                    custom_rows.push((manifest.name.clone(), desc, Some(manifest.clone())));
                }
            }
            if !custom_rows.is_empty() {
                let cat_name: &'static str = "Custom";
                let is_expanded = is_searching || expanded.contains(cat_name);
                let rows: Vec<View> = custom_rows
                    .into_iter()
                    .map(|(label_text, desc, manifest)| {
                        self.build_custom_widget_item(
                            &label_text,
                            &desc,
                            manifest.as_ref(),
                            body,
                            tc.text,
                            tc.text_secondary,
                            tc.hover_overlay,
                        )
                    })
                    .collect();
                let body_view = vstack(rows).gap(Space::Px(2.0)).build();
                items.push(
                    disclosure_group_controlled(
                        cat_name,
                        is_expanded,
                        clone!([self.expanded => expanded_sig], move || {
                            expanded_sig.update(|set| {
                                if set.contains(cat_name) {
                                    set.remove(cat_name);
                                } else {
                                    set.insert(cat_name);
                                }
                            });
                        }),
                        move || body_view,
                    )
                    .theme(&*theme)
                    .build(),
                );
            }
        }

        if items.is_empty() && is_searching {
            items.push(
                label("No matching widgets.")
                    .caption()
                    .tertiary()
                    .build()
                    .with_style(|s| s.padding_vh(Space::Px(12.0), Space::Px(4.0))),
            );
        }

        let content = vstack(items).gap(Space::Sm).build().with_style(|s| {
            s.width_percent(100.0)
                .padding_edges(Space::Sm, Space::Sm, Space::Md, Space::Px(12.0))
        });
        let scrollable = scroll_view(content).controller(&self.scroll).build();

        // Shares the sidebar evenly with the layers panel; a percent height
        // here would claim the whole column.
        panel()
            .corner_radius(Radius::None)
            .flush()
            .build(vec![header_block, scrollable])
            .fill_pane()
            .role(Role::Navigation)
            .label("Widget palette")
    }

    /// Builds a single widget item row — draggable, with full-row hover + tooltip, and click-to-add.
    fn build_widget_item(
        &self,
        entry: &WidgetEntry,
        style: TextMetrics,
        text_color: lumina::Color,
        icon_color: lumina::Color,
        hover_bg: lumina::Color,
    ) -> View {
        let widget_name = entry.name;
        let description = entry.description;

        let mut row_children: Vec<View> = Vec::with_capacity(2);
        if let Some(src) = TreeIcons.for_widget_type(widget_name) {
            row_children.push(
                icon(src)
                    .size(14.0)
                    .color(icon_color)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0).pointer_events(false)),
            );
        }
        row_children.push(
            label(widget_name)
                .typography(style)
                .color(text_color)
                .truncate()
                .build()
                .flex_fill(),
        );

        let item_row = View::new()
            .style(
                Style::new()
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_edges(Space::Px(4.0), Space::Sm, Space::Px(4.0), Space::Px(12.0))
                    .corner_radius(Radius::Sm)
                    .width_fill()
                    .cursor(CursorStyle::Pointer),
            )
            .hover_style(StyleOverride::new().background(hover_bg))
            .children(row_children)
            .role(Role::ListItem)
            .label(widget_name)
            .on_click(clone!([self => pal], move || {
                add_widget_to_project(
                    &pal.project,
                    &pal.active_screen,
                    &pal.active_component,
                    &pal.selection,
                    &pal.undo,
                    &pal.toasts,
                    widget_name,
                );
            }));

        let with_tooltip = Tooltip::new(description)
            .trigger(item_row)
            .delay_group("palette")
            .build()
            .fill_width();

        let drag_data = DragData::new(palette_drag_payload(widget_name));
        draggable(with_tooltip, drag_data).build().fill_width()
    }

    /// Builds a draggable/clickable row for a custom widget manifest or opaque Slot (§1.12).
    #[allow(clippy::too_many_arguments)]
    fn build_custom_widget_item(
        &self,
        display_name: &str,
        description: &str,
        manifest: Option<&crate::custom_widgets::CustomWidgetManifest>,
        style: TextMetrics,
        text_color: lumina::Color,
        icon_color: lumina::Color,
        hover_bg: lumina::Color,
    ) -> View {
        let manifest_cloned = manifest.cloned();

        let mut row_children: Vec<View> = Vec::with_capacity(2);
        if let Some(src) = TreeIcons.for_widget_type("Custom") {
            row_children.push(
                icon(src)
                    .size(14.0)
                    .color(icon_color)
                    .build()
                    .with_style(|s| s.flex_shrink(0.0).pointer_events(false)),
            );
        }
        row_children.push(
            label(display_name)
                .typography(style)
                .color(text_color)
                .truncate()
                .build()
                .flex_fill(),
        );

        let item_row = View::new()
            .style(
                Style::new()
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_edges(Space::Px(4.0), Space::Sm, Space::Px(4.0), Space::Px(12.0))
                    .corner_radius(Radius::Sm)
                    .width_fill()
                    .cursor(CursorStyle::Pointer),
            )
            .hover_style(StyleOverride::new().background(hover_bg))
            .children(row_children)
            .role(Role::ListItem)
            .label(display_name)
            .on_click(clone!([self => pal], move || {
                let node = build_custom_palette_node(manifest_cloned.as_ref());
                insert_palette_node(
                    &pal.project,
                    &pal.active_screen,
                    &pal.active_component,
                    &pal.selection,
                    &pal.undo,
                    &pal.toasts,
                    node,
                );
            }));

        let with_tooltip = Tooltip::new(description)
            .trigger(item_row)
            .delay_group("palette")
            .build()
            .fill_width();

        let drag_data = DragData::new(custom_drag_payload(manifest));
        draggable(with_tooltip, drag_data).build().fill_width()
    }

    /// Builds a draggable/clickable row for a project-level reusable [`ComponentDef`].
    fn build_component_palette_item(
        &self,
        comp: &ComponentDef,
        style: TextMetrics,
        text_color: lumina::Color,
        hover_bg: lumina::Color,
    ) -> View {
        let comp_id = comp.id.clone();
        let display_name = comp.name.clone();
        let tooltip = if comp.description.trim().is_empty() {
            format!(
                "Reusable component \u{201C}{}\u{201D} ({} prop{})",
                comp.name,
                comp.props.len(),
                if comp.props.len() == 1 { "" } else { "s" }
            )
        } else {
            comp.description.clone()
        };

        let row_children = vec![
            icon(crate::icons::COMPONENT_ICON)
                .size(14.0)
                .color(crate::widget_render::COMPONENT_ACCENT)
                .build()
                .with_style(|s| s.flex_shrink(0.0).pointer_events(false)),
            label(&display_name)
                .typography(style)
                .color(text_color)
                .truncate()
                .build()
                .flex_fill(),
        ];

        let item_row = View::new()
            .style(
                Style::new()
                    .row()
                    .align(AlignItems::Center)
                    .gap(Space::Sm)
                    .padding_edges(Space::Px(4.0), Space::Sm, Space::Px(4.0), Space::Px(12.0))
                    .corner_radius(Radius::Sm)
                    .width_fill()
                    .cursor(CursorStyle::Pointer),
            )
            .hover_style(StyleOverride::new().background(hover_bg))
            .children(row_children)
            .role(Role::ListItem)
            .label(&display_name)
            .on_click(clone!([self => pal, comp_id], move || {
                let node = WidgetNode::new(Widget::ComponentInstance {
                    component_id: comp_id.clone(),
                    overrides: std::collections::BTreeMap::new(),
                });
                insert_palette_node(
                    &pal.project,
                    &pal.active_screen,
                    &pal.active_component,
                    &pal.selection,
                    &pal.undo,
                    &pal.toasts,
                    node,
                );
            }));

        let with_tooltip = Tooltip::new(tooltip)
            .trigger(item_row)
            .delay_group("palette")
            .build()
            .fill_width();

        let drag_data = DragData::new(PaletteDragPayload {
            widget: Widget::ComponentInstance {
                component_id: comp.id.clone(),
                overrides: std::collections::BTreeMap::new(),
            },
            name: None,
            repeater: None,
        });
        draggable(with_tooltip, drag_data).build().fill_width()
    }
}

/// Inserts an already-constructed `WidgetNode` into the active screen or component
/// using the same container-targeting rules as built-in palette items.
fn insert_palette_node(
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    active_component: &Signal<Option<ComponentId>>,
    sel: &Signal<HashSet<String>>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
    node: WidgetNode,
) {
    let sel_ids = sel.get_untracked();
    let comp_id = active_component.get_untracked();
    let idx = active_screen.get_untracked();
    let new_id = node.id.0.clone();

    let ok = edit::commit(project, undo, toasts, |proj| {
        let accepts_selected = if sel_ids.len() == 1
            && let Some(id) = sel_ids.iter().next()
        {
            let root_ref = if let Some(ref cid) = comp_id {
                proj.component_by_id(cid).map(|c| &c.root)
            } else {
                proj.screens.get(idx).map(|s| &s.root)
            };
            root_ref
                .and_then(|r| r.find_node(id))
                .is_some_and(|n| proj.node_accepts_children(n))
        } else {
            false
        };

        let root = if let Some(ref cid) = comp_id {
            proj.component_by_id_mut(cid).map(|c| &mut c.root)
        } else {
            proj.screens.get_mut(idx).map(|s| &mut s.root)
        };
        let Some(root) = root else {
            return;
        };
        if sel_ids.len() == 1
            && let Some(id) = sel_ids.iter().next()
        {
            if accepts_selected && let Some(parent) = root.find_node_mut(id) {
                parent.children.push(node.clone());
                return;
            }
            if let Some((owner, state_name)) = root.find_state_owner(id) {
                let owner_id = owner.id.0.clone();
                let state_name = state_name.to_string();
                if let Some(owner_mut) = root.find_node_mut(&owner_id)
                    && let Some(variant) = owner_mut.states.get_mut(&state_name)
                    && variant.widget.is_container()
                {
                    variant.children.push(node.clone());
                    return;
                }
            }
            if let Some((parent_children, idx)) = root.find_parent_of_mut(id) {
                parent_children.insert(idx + 1, node.clone());
                return;
            }
        }
        root.children.push(node.clone());
    });
    if ok {
        sel.set(HashSet::from([new_id]));
    }
}

// =============================================================================
// Add Widget
// =============================================================================

/// Adds a new widget to the project's active screen or active component.
///
/// When exactly one selected node accepts children, inserts into it.
/// Otherwise (no selection, multi-selection, or leaf selection) inserts at root.
/// Selects the newly added widget so the user sees where it landed.
fn add_widget_to_project(
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    active_component: &Signal<Option<ComponentId>>,
    sel: &Signal<HashSet<String>>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
    type_name: &str,
) {
    let type_name = type_name.to_string();
    let sel_ids = sel.get_untracked();
    let comp_id = active_component.get_untracked();
    let idx = active_screen.get_untracked();

    let new_id: std::cell::Cell<Option<String>> = std::cell::Cell::new(None);

    edit::commit(project, undo, toasts, |proj| {
        let accepts_selected = if sel_ids.len() == 1
            && let Some(id) = sel_ids.iter().next()
        {
            let root_ref = if let Some(ref cid) = comp_id {
                proj.component_by_id(cid).map(|c| &c.root)
            } else {
                proj.screens.get(idx).map(|s| &s.root)
            };
            root_ref
                .and_then(|r| r.find_node(id))
                .is_some_and(|n| proj.node_accepts_children(n))
        } else {
            false
        };

        let root = if let Some(ref cid) = comp_id {
            proj.component_by_id_mut(cid).map(|c| &mut c.root)
        } else {
            proj.screens.get_mut(idx).map(|s| &mut s.root)
        };
        let Some(root) = root else {
            return;
        };
        let Some(node) = build_palette_node(&type_name) else {
            return;
        };
        new_id.set(Some(node.id.0.clone()));

        // Insert into the sole selected container or slotted component instance, if unambiguous
        if sel_ids.len() == 1 {
            let Some(id) = sel_ids.iter().next() else {
                root.children.push(node);
                return;
            };
            if accepts_selected && let Some(parent) = root.find_node_mut(id) {
                parent.children.push(node);
                return;
            }
            // State isolation: if the selected leaf sits inside a state variant,
            // insert into that variant's root container rather than escaping to
            // the screen root.
            if let Some((owner, state_name)) = root.find_state_owner(id) {
                let owner_id = owner.id.0.clone();
                let state_name = state_name.to_string();
                if let Some(owner_mut) = root.find_node_mut(&owner_id)
                    && let Some(variant) = owner_mut.states.get_mut(&state_name)
                    && variant.widget.is_container()
                {
                    variant.children.push(node);
                    return;
                }
                new_id.set(None);
                return;
            }
            // If a leaf widget is selected, insert right after it inside its parent container.
            if let Some((parent_children, idx)) = root.find_parent_of_mut(id) {
                parent_children.insert(idx + 1, node);
                return;
            }
        }

        // Fall back: add to root
        root.children.push(node);
    });

    // Select the new widget so the user sees where it landed
    if let Some(id) = new_id.into_inner() {
        sel.set(HashSet::from([id]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::Project;
    use lumina::{InteractionContext, PointerEvent, PointerEventKind, ViewTree};

    struct FlatMeasurer;
    impl lumina::TextMeasurer for FlatMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            _: Option<f32>,
            _: Option<u16>,
            _: Option<&str>,
        ) -> (f32, f32) {
            (text.len() as f32 * font_size * 0.6, line_height)
        }
    }

    /// A widget's name carries its description tooltip, so it is interactive
    /// for hover. A click on the name must still reach the row and add the
    /// widget, as a click on the row's padding does.
    #[test]
    fn a_click_on_a_widget_name_adds_the_widget() {
        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let palette = PaletteState::new(
            project.clone(),
            Signal::new(0),
            Signal::new(HashSet::new()),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );
        let root = View::new()
            .style(Style::new().width(320.0).height(8000.0))
            .child(palette.build());
        let mut tree = ViewTree::new(root).expect("palette");
        tree.compute_layout_with_text(320.0, 8000.0, &mut FlatMeasurer)
            .expect("layout");

        let mut row = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::ListItem && v.a11y().label.as_deref() == Some("Button") {
                row = Some(v.id());
            }
        });
        let row = row.expect("a palette row for Button");
        let bounds = tree.get_bounds(row).expect("row bounds");
        // Just inside the name, past the row's leading padding and 14px icon.
        let (x, y) = (bounds.x + 40.0, bounds.y + bounds.height / 2.0);
        assert_ne!(
            tree.node_at(x, y),
            Some(row),
            "the point must be on the name"
        );

        let children_before = project.get_untracked().screens[0].root.children.len();
        let mut ctx = InteractionContext::new();
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, PointerEvent::new(x, y), PointerEventKind::Up);

        assert_eq!(
            project.get_untracked().screens[0].root.children.len(),
            children_before + 1
        );
    }

    #[test]
    fn palette_header_and_search_stay_pinned_above_scroll_view() {
        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let palette = PaletteState::new(
            project,
            Signal::new(0),
            Signal::new(HashSet::new()),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );

        let root = View::new()
            .style(Style::new().width(240.0).height(300.0))
            .child(palette.build());
        let mut tree = ViewTree::new(root).expect("palette");
        tree.compute_layout_with_text(240.0, 300.0, &mut FlatMeasurer)
            .expect("layout");

        let mut search_rect = None;
        let mut first_item_rect = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField {
                search_rect = tree.get_bounds(v.id());
            } else if first_item_rect.is_none() && v.a11y().role == Role::ListItem {
                first_item_rect = tree.get_bounds(v.id());
            }
        });
        let search_before = search_rect.expect("Palette search");
        let _ = first_item_rect.expect("Palette item");

        // Scroll the palette list down; search must stay outside the scroll
        // content (its laid-out position doesn't shift with scroll offset).
        let mut scroll = palette.scroll.scroll_signal().get_untracked();
        scroll.set_vertical_bounds(800.0, 180.0);
        scroll.set_offset(120.0);
        palette.scroll.scroll_signal().set(scroll);

        let root = View::new()
            .style(Style::new().width(240.0).height(300.0))
            .child(palette.build());
        let mut tree = ViewTree::new(root).expect("palette scrolled");
        tree.compute_layout_with_text(240.0, 300.0, &mut FlatMeasurer)
            .expect("layout scrolled");

        let mut search_after = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField {
                search_after = tree.get_bounds(v.id());
            }
        });
        assert_eq!(search_after.expect("search after").y, search_before.y);
        // Verify heading is a direct child of the panel's header block, not
        // inside the scroll viewport.
        let viewport_id = tree
            .find_view_by_key("palette-scroll-viewport")
            .expect("palette scroll viewport");
        let viewport_rect = tree.get_bounds(viewport_id).expect("viewport bounds");
        assert!(
            search_before.y + search_before.height <= viewport_rect.y + 0.5,
            "search bar bottom ({}) must sit above scroll viewport top ({})",
            search_before.y + search_before.height,
            viewport_rect.y
        );
    }

    #[test]
    fn palette_repeater_entry_inserts_configured_repeater_container() {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();

        let active_component = Signal::new(None);
        add_widget_to_project(
            &project,
            &active_screen,
            &active_component,
            &selection,
            &undo,
            &toasts,
            "Repeater",
        );

        let proj = project.get_untracked();
        let added = proj.screens[0]
            .root
            .children
            .last()
            .expect("repeater added");
        assert!(matches!(added.widget, Widget::VStack { .. }));
        assert_eq!(added.name.as_deref(), Some("Repeater"));
        assert!(added.repeater.is_some());
    }

    #[test]
    fn palette_search_matches_widget_descriptions_and_shows_empty_state() {
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let palette = PaletteState::new(project, active_screen, selection, undo, toasts);

        // Searching "dropdown" should match Select via its description.
        palette.search.set("dropdown");
        let tree = ViewTree::new(palette.build()).expect("palette view");
        let mut labels = Vec::new();
        tree.for_each_view(|v| {
            if let Some(lbl) = &v.a11y().label {
                labels.push(lbl.clone());
            }
        });
        assert!(
            labels.iter().any(|l| l == "Select"),
            "expected Select when searching 'dropdown', got: {labels:?}"
        );

        // Unmatched query should show empty-state message instead of blank space.
        palette.search.set("zzzz-no-such-widget");
        let tree = ViewTree::new(palette.build()).expect("empty palette view");
        let mut texts = Vec::new();
        tree.for_each_view(|v| {
            if let Some(tc) = v.text_content() {
                texts.push(tc.text.clone());
            }
        });
        assert!(
            texts.iter().any(|t| t.contains("No matching widgets")),
            "expected empty-state message, got: {texts:?}"
        );
    }

    #[test]
    fn palette_categories_use_disclosure_triangles_and_toggle_on_click() {
        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let palette = PaletteState::new(
            project,
            Signal::new(0),
            Signal::new(HashSet::new()),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );
        assert!(palette.expanded.get_untracked().contains("Layout"));

        let root = View::new()
            .style(Style::new().width(240.0).height(800.0))
            .child(palette.build());
        let mut tree = ViewTree::new(root).expect("palette view");
        tree.compute_layout_with_text(240.0, 800.0, &mut FlatMeasurer)
            .expect("layout");

        let mut layout_header = None;
        let mut expanded_state = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::DisclosureTriangle
                && v.a11y().label.as_deref() == Some("Layout")
            {
                layout_header = tree.get_bounds(v.id());
                expanded_state = v.a11y().expanded;
            }
        });
        assert_eq!(expanded_state, Some(true));
        let b = layout_header.expect("Layout disclosure header");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(b.x + 12.0, b.y + b.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

        assert!(
            !palette.expanded.get_untracked().contains("Layout"),
            "clicking Layout disclosure header should collapse the category"
        );
    }

    #[test]
    fn palette_search_accepts_typing_and_clears_on_escape() {
        use lumina::{Key, KeyEvent, Modifiers};

        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let palette = PaletteState::new(
            project,
            Signal::new(0),
            Signal::new(HashSet::new()),
            Rc::new(RefCell::new(UndoStack::new())),
            ToastHost::new(),
        );

        let root = View::new()
            .style(Style::new().width(240.0).height(600.0))
            .child(palette.build());
        let mut tree = ViewTree::new(root).expect("palette view");
        tree.compute_layout(240.0, 600.0).expect("layout");

        let (_, sb) = tree.view_by_key("palette-search").expect("search input");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(sb.x + 12.0, sb.y + sb.height / 2.0);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

        for ch in ['b', 't', 'n'] {
            tree.handle_key_event(&mut ctx, KeyEvent::char(ch, Modifiers::default()));
        }
        assert_eq!(palette.search.get_untracked(), "btn");

        tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Escape, Modifiers::default()));
        assert_eq!(palette.search.get_untracked(), "");
    }
}
