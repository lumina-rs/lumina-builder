//! Inspector — typed property editing for the selected widget.
//!
//! When a single widget is selected on the canvas, the inspector shows its
//! type-specific properties with appropriate editors. Changes write back
//! to the document signal and the canvas updates in real time.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{Color, EventResult, FontWeight, Role, Signal, View};
use lumina_ui::layout::{divider, hstack, label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextTier};
use lumina_ui::widgets::{
    self, ColorSwatchState, NumberInputState, SelectOption, TextFieldState, ToastHost, panel,
    scroll_view, select_items, select_option, text_input,
};
use lumina_ui::{Radius, ScrollController, ScrollState};

use crate::description::{
    AlignItems, BadgeVariant, ButtonVariant, ColorValue, Dimension, Edges, EventAction,
    FontWeight as DescFontWeight, JustifyContent, NodeStyle, Project, RepeaterBinding,
    TextTier as DescTextTier, Widget, WidgetNode,
};
use crate::edit;
use crate::undo::UndoStack;
use crate::validation::{
    Bounds, FONT_SIZE, NON_NEGATIVE, NUMBER, PRECISION, PREVIEW_COUNT, TABLE_ROWS, TEXT_AREA_ROWS,
    UNIT,
};

// =============================================================================
// Per-Selection State Cache
// =============================================================================

/// Caches interactive widget state (TextFieldState, Signals) across rebuilds.
/// Invalidated when the inspected node changes.
#[derive(Clone, Default)]
struct EditorCache {
    /// The node ID this cache was built for.
    node_id: Option<String>,
    /// Cached TextFieldStates keyed by property name.
    text: HashMap<String, TextFieldState>,
    /// Cached NumberInputState keyed by property name.
    numbers: HashMap<String, NumberInputState>,
    /// Cached enum selection signals keyed by property name.
    enums: HashMap<String, Signal<Option<usize>>>,
    /// Cached open/close signals for select dropdowns keyed by property name.
    bools: HashMap<String, Signal<bool>>,
    /// Cached color-swatch states (popover open flag + picker HSV) keyed by
    /// property name. Persisted so the picker's hue survives rebuilds.
    swatches: HashMap<String, ColorSwatchState>,
}

impl EditorCache {
    /// Ensure the cache is for the given node. Clears if the node changed.
    fn ensure_for(&mut self, node_id: &str) {
        if self.node_id.as_deref() != Some(node_id) {
            self.node_id = Some(node_id.to_string());
            self.text.clear();
            self.numbers.clear();
            self.enums.clear();
            self.bools.clear();
            self.swatches.clear();
        }
    }

    fn text_state(&mut self, key: &str, value: &str) -> TextFieldState {
        let state = self
            .text
            .entry(key.to_string())
            .or_insert_with(|| TextFieldState::new(value));
        if state.get_untracked() != value {
            state.set(value);
        }
        state.clone()
    }

    fn number_state(&mut self, key: &str, value: f32) -> NumberInputState {
        let state = self
            .numbers
            .entry(key.to_string())
            .or_insert_with(|| NumberInputState::new(value));
        if state.get_untracked() != value {
            state.set(value);
        }
        state.clone()
    }

    fn enum_signal(&mut self, key: &str, value: usize) -> Signal<Option<usize>> {
        let sig = self
            .enums
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(Some(value)));
        if sig.get_untracked() != Some(value) {
            sig.set(Some(value));
        }
        sig.clone()
    }

    fn bool_signal(&mut self, key: &str, value: bool) -> Signal<bool> {
        let sig = self
            .bools
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(value));
        if sig.get_untracked() != value {
            sig.set(value);
        }
        sig.clone()
    }

    /// Returns the persistent swatch state for a color property, reseeding it
    /// only on a genuine external change (undo, a different value written
    /// elsewhere). The guard compares in the stored hex domain: while the user
    /// drags, the doc color round-trips to the same hex the swatch already
    /// shows, so we skip the reseed — `ColorSwatchState::seed` would otherwise
    /// snap the hue to zero as the drag passes through gray.
    fn swatch_state(&mut self, key: &str, color: Color) -> ColorSwatchState {
        let state = self
            .swatches
            .entry(key.to_string())
            .or_insert_with(|| ColorSwatchState::new(color));
        if ColorValue::from_color(state.color()) != ColorValue::from_color(color) {
            state.seed(color);
        }
        state.clone()
    }
}

// =============================================================================
// Inspector State
// =============================================================================

/// Inspector state — reads selection and document to show property editors.
/// Owns a per-selection state cache so interactive widgets (text fields,
/// select dropdowns, number inputs) persist across reactive rebuilds.
#[derive(Clone)]
pub struct InspectorState {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    selection: Signal<HashSet<String>>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
    cache: Rc<RefCell<EditorCache>>,
    /// Scroll state for the inspector panel.
    pub scroll: ScrollController,
}

impl InspectorState {
    pub fn new(
        project: Signal<Project>,
        active_screen: Signal<usize>,
        selection: Signal<HashSet<String>>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
    ) -> Self {
        Self {
            project,
            active_screen,
            selection,
            undo,
            toasts,
            cache: Rc::new(RefCell::new(EditorCache::default())),
            scroll: ScrollController::new(0.0, 0.0).key_prefix("inspector"),
        }
    }

    /// Builds the inspector panel view.
    pub fn build(&self) -> View {
        #[cfg(feature = "profiler")]
        let build_start = Instant::now();

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        let header = label("Inspector")
            .typography(body)
            .color(tc.text)
            .build()
            .role(Role::Heading { level: 2 });
        let sel = self.selection.get();
        let proj = self.project.get();
        let idx = self.active_screen.get();
        let Some(screen) = proj.screens.get(idx) else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let doc = &screen.root;
        let edits = DocRef {
            project: self.project.clone(),
            active_screen: self.active_screen.clone(),
            undo: self.undo.clone(),
            toasts: self.toasts.clone(),
        };

        // No selection
        if sel.is_empty() {
            return build_panel(
                header,
                vec![
                    label("Select a widget to inspect its properties.")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ],
                &self.scroll,
            );
        }

        // Multi-selection
        if sel.len() > 1 {
            return build_panel(
                header,
                vec![
                    label(format!("{} widgets selected", sel.len()))
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ],
                &self.scroll,
            );
        }

        // Single selection
        let Some(id) = sel.iter().next() else {
            return build_panel(header, Vec::new(), &self.scroll);
        };
        let Some(node) = doc.find_node(id) else {
            return build_panel(
                header,
                vec![
                    label("Widget not found.")
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                ],
                &self.scroll,
            );
        };

        // Ensure cache is for the current node; reset scroll if selection changed
        #[cfg(feature = "profiler")]
        let cache_start = Instant::now();

        {
            let mut cache = self.cache.borrow_mut();
            let node_changed = cache.node_id.as_deref() != Some(id);
            cache.ensure_for(id);
            if node_changed {
                self.scroll.scroll_signal().set(ScrollState::new());
            }
        }

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:cache_invalidation", cache_start.elapsed());

        let mut items: Vec<View> = Vec::new();

        // Widget type label
        items.push(
            label(node.widget.type_name())
                .typography(body)
                .color(tc.text)
                .build(),
        );

        // Name editor
        items.push(name_editor(
            &edits,
            &self.cache,
            id,
            node.name.as_deref().unwrap_or(""),
            &*theme,
        ));

        // Properties section
        #[cfg(feature = "profiler")]
        let props_start = Instant::now();

        let props = build_property_editors(&edits, &self.cache, id, &node.widget, &*theme);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:property_editors", props_start.elapsed());

        if !props.is_empty() {
            items.push(divider().build());
            items.push(
                label("Properties")
                    .typography(small)
                    .color(tc.text)
                    .weight(FontWeight::Medium)
                    .build(),
            );
            items.extend(props);
        } else {
            items.push(
                label("No editable properties.")
                    .typography(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }

        // Repeater section (containers only) — placed directly below widget
        // properties so container repeaters are discoverable without scrolling
        // past all style overrides.
        if node.widget.is_container() {
            items.push(divider().build());
            items.push(
                label("Repeater")
                    .typography(small)
                    .color(tc.text)
                    .weight(FontWeight::Medium)
                    .build(),
            );
            items.extend(build_repeater_editors(
                &edits,
                &self.cache,
                id,
                node.repeater.as_ref(),
                &*theme,
            ));
        }

        // Style overrides section
        #[cfg(feature = "profiler")]
        let style_start = Instant::now();

        items.push(divider().build());
        items.push(
            label("Style Overrides")
                .typography(small)
                .color(tc.text)
                .weight(FontWeight::Medium)
                .build(),
        );
        items.extend(build_style_editors(
            &edits,
            &self.cache,
            id,
            &node.style,
            &*theme,
        ));

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:style_editors", style_start.elapsed());

        // Events section
        items.push(divider().build());
        items.push(
            label("Events")
                .typography(small)
                .color(tc.text)
                .weight(FontWeight::Medium)
                .build(),
        );
        items.extend(build_event_editors(
            &edits,
            &self.cache,
            id,
            &node.events,
            &node.widget,
            &*theme,
        ));

        let result = build_panel(header, items, &self.scroll);

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("inspector:build", build_start.elapsed());

        result
    }
}

// =============================================================================
// Panel Helper
// =============================================================================

fn build_panel(header: View, items: Vec<View>, scroll: &ScrollController) -> View {
    let header = header.with_style(|s| s.flex_shrink(0.0));
    let content = vstack(items).gap(Space::Md).build().with_style(|s| {
        s.width_percent(100.0)
            .padding_vh(Space::Px(4.0), Space::Px(8.0))
    });
    let scrollable = scroll_view(content).controller(scroll).fill().build();

    panel()
        .corner_radius(Radius::None)
        .build(vec![header, scrollable])
        .with_style(|s| s.width_percent(100.0).height_percent(100.0))
        .role(Role::Group)
        .label("Inspector")
}

// =============================================================================
// Property Editors per Widget Type
// =============================================================================

fn build_property_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    widget: &Widget,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    match widget {
        // ── Layout ──────────────────────────────────────────────────────
        Widget::VStack { gap } | Widget::HStack { gap } => {
            let mut v = Vec::new();
            if let Some(g) = gap {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Gap",
                    *g,
                    NUMBER,
                    theme,
                    |w, val| match w {
                        Widget::VStack { gap } | Widget::HStack { gap } => *gap = Some(val),
                        _ => {}
                    },
                ));
            }
            v
        }
        Widget::Spacer { min_size } => {
            let mut v = Vec::new();
            if let Some(ms) = min_size {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Min Size",
                    *ms,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::Spacer { min_size } = w {
                            *min_size = Some(val);
                        }
                    },
                ));
            }
            v
        }
        Widget::Divider { vertical, .. } => {
            vec![bool_editor(
                doc,
                node_id,
                "Vertical",
                *vertical,
                theme,
                |w, val| {
                    if let Widget::Divider { vertical, .. } = w {
                        *vertical = val;
                    }
                },
            )]
        }

        // ── Containers ──────────────────────────────────────────────────
        Widget::SplitView { ratio, vertical } => {
            vec![
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Ratio",
                    *ratio,
                    UNIT,
                    theme,
                    |w, val| {
                        if let Widget::SplitView { ratio, .. } = w {
                            *ratio = val;
                        }
                    },
                ),
                bool_editor(doc, node_id, "Vertical", *vertical, theme, |w, val| {
                    if let Widget::SplitView { vertical, .. } = w {
                        *vertical = val;
                    }
                }),
            ]
        }
        Widget::Panel { glass } => {
            let mut v = Vec::new();
            if let Some(g) = glass {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Glass",
                    *g,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::Panel { glass } = w {
                            *glass = Some(val);
                        }
                    },
                ));
            }
            v
        }

        // ── Input ───────────────────────────────────────────────────────
        Widget::Button { text, variant } => {
            let vi = match variant {
                ButtonVariant::Primary => 0usize,
                ButtonVariant::Secondary => 1,
                ButtonVariant::Ghost => 2,
                ButtonVariant::Danger => 3,
            };
            vec![
                text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                    if let Widget::Button { text, .. } = w {
                        *text = val;
                    }
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Primary", "Secondary", "Ghost", "Danger"],
                    vi,
                    theme,
                    |w, idx| {
                        if let Widget::Button { variant, .. } = w {
                            *variant = match idx {
                                0 => ButtonVariant::Primary,
                                1 => ButtonVariant::Secondary,
                                2 => ButtonVariant::Ghost,
                                _ => ButtonVariant::Danger,
                            };
                        }
                    },
                ),
            ]
        }
        Widget::Checkbox {
            label: lbl,
            checked,
        } => {
            vec![
                text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                    if let Widget::Checkbox { label, .. } = w {
                        *label = val;
                    }
                }),
                bool_editor(doc, node_id, "Checked", *checked, theme, |w, val| {
                    if let Widget::Checkbox { checked, .. } = w {
                        *checked = val;
                    }
                }),
            ]
        }
        Widget::Toggle { label: lbl, on } => {
            vec![
                text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                    if let Widget::Toggle { label, .. } = w {
                        *label = val;
                    }
                }),
                bool_editor(doc, node_id, "On", *on, theme, |w, val| {
                    if let Widget::Toggle { on, .. } = w {
                        *on = val;
                    }
                }),
            ]
        }
        Widget::RadioGroup { options, selected } => {
            let items_text = options.join(", ");
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Options: {items_text}"))
                    .typography(small)
                    .color(tc.text)
                    .build(),
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    *selected as f32,
                    NON_NEGATIVE,
                    theme,
                    |w, val| {
                        if let Widget::RadioGroup { selected, .. } = w {
                            *selected = val as usize;
                        }
                    },
                ),
            ]
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            let mut v = vec![
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Value",
                    *value,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::Slider { value, .. } = w {
                            *value = val;
                        }
                    },
                ),
                number_editor(doc, cache, node_id, "Min", *min, NUMBER, theme, |w, val| {
                    if let Widget::Slider { min, .. } = w {
                        *min = val;
                    }
                }),
                number_editor(doc, cache, node_id, "Max", *max, NUMBER, theme, |w, val| {
                    if let Widget::Slider { max, .. } = w {
                        *max = val;
                    }
                }),
            ];
            if let Some(s) = step {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Step",
                    *s,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::Slider { step, .. } = w {
                            *step = Some(val);
                        }
                    },
                ));
            }
            v
        }
        Widget::TextInput { placeholder, value } => {
            vec![
                text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                    if let Widget::TextInput { value, .. } = w {
                        *value = val;
                    }
                }),
                text_editor(
                    doc,
                    cache,
                    node_id,
                    "Placeholder",
                    placeholder,
                    theme,
                    |w, val| {
                        if let Widget::TextInput { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    },
                ),
            ]
        }
        Widget::TextArea {
            placeholder,
            value,
            rows,
        } => {
            let mut v = vec![
                text_editor(doc, cache, node_id, "Value", value, theme, |w, val| {
                    if let Widget::TextArea { value, .. } = w {
                        *value = val;
                    }
                }),
                text_editor(
                    doc,
                    cache,
                    node_id,
                    "Placeholder",
                    placeholder,
                    theme,
                    |w, val| {
                        if let Widget::TextArea { placeholder, .. } = w {
                            *placeholder = val;
                        }
                    },
                ),
            ];
            if let Some(r) = rows {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    *r as f32,
                    TEXT_AREA_ROWS,
                    theme,
                    |w, val| {
                        if let Widget::TextArea { rows, .. } = w {
                            *rows = Some(val as usize);
                        }
                    },
                ));
            }
            v
        }
        Widget::NumberInput {
            value,
            step,
            precision,
            ..
        } => {
            let mut v = vec![number_editor(
                doc,
                cache,
                node_id,
                "Value",
                *value,
                NUMBER,
                theme,
                |w, val| {
                    if let Widget::NumberInput { value, .. } = w {
                        *value = val;
                    }
                },
            )];
            if let Some(s) = step {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Step",
                    *s,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::NumberInput { step, .. } = w {
                            *step = Some(val);
                        }
                    },
                ));
            }
            if let Some(p) = precision {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Precision",
                    *p as f32,
                    PRECISION,
                    theme,
                    |w, val| {
                        if let Widget::NumberInput { precision, .. } = w {
                            *precision = Some(val as usize);
                        }
                    },
                ));
            }
            v
        }
        Widget::Select { placeholder, .. } => {
            vec![text_editor(
                doc,
                cache,
                node_id,
                "Placeholder",
                placeholder,
                theme,
                |w, val| {
                    if let Widget::Select { placeholder, .. } = w {
                        *placeholder = val;
                    }
                },
            )]
        }

        // ── Display ─────────────────────────────────────────────────────
        Widget::Label { text } => {
            vec![text_editor(
                doc,
                cache,
                node_id,
                "Text",
                text,
                theme,
                |w, val| {
                    if let Widget::Label { text } = w {
                        *text = val;
                    }
                },
            )]
        }
        Widget::Image { source, alt, .. } => {
            vec![
                text_editor(doc, cache, node_id, "Source", source, theme, |w, val| {
                    if let Widget::Image { source, .. } = w {
                        *source = val;
                    }
                }),
                text_editor(doc, cache, node_id, "Alt Text", alt, theme, |w, val| {
                    if let Widget::Image { alt, .. } = w {
                        *alt = val;
                    }
                }),
            ]
        }
        Widget::Icon { name, size, .. } => {
            let mut v = vec![text_editor(
                doc,
                cache,
                node_id,
                "Name",
                name,
                theme,
                |w, val| {
                    if let Widget::Icon { name, .. } = w {
                        *name = val;
                    }
                },
            )];
            if let Some(s) = size {
                v.push(number_editor(
                    doc,
                    cache,
                    node_id,
                    "Size",
                    *s,
                    NUMBER,
                    theme,
                    |w, val| {
                        if let Widget::Icon { size, .. } = w {
                            *size = Some(val);
                        }
                    },
                ));
            }
            v
        }
        Widget::Tabs { labels, active } => {
            let items_text = labels.join(", ");
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Tabs: {items_text}"))
                    .typography(small)
                    .color(tc.text)
                    .build(),
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Active",
                    *active as f32,
                    NON_NEGATIVE,
                    theme,
                    |w, val| {
                        if let Widget::Tabs { active, .. } = w {
                            *active = val as usize;
                        }
                    },
                ),
            ]
        }
        Widget::ProgressBar { value, label: lbl } => {
            let mut v = vec![number_editor(
                doc,
                cache,
                node_id,
                "Value",
                *value,
                UNIT,
                theme,
                |w, val| {
                    if let Widget::ProgressBar { value, .. } = w {
                        *value = val;
                    }
                },
            )];
            if let Some(l) = lbl {
                v.push(text_editor(
                    doc,
                    cache,
                    node_id,
                    "Label",
                    l,
                    theme,
                    |w, val| {
                        if let Widget::ProgressBar { label, .. } = w {
                            *label = Some(val);
                        }
                    },
                ));
            }
            v
        }
        Widget::Badge { text, variant } => {
            let vi = match variant {
                BadgeVariant::Default => 0usize,
                BadgeVariant::Success => 1,
                BadgeVariant::Warning => 2,
                BadgeVariant::Error => 3,
            };
            vec![
                text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                    if let Widget::Badge { text, .. } = w {
                        *text = val;
                    }
                }),
                enum_editor(
                    doc,
                    cache,
                    node_id,
                    "Variant",
                    &["Default", "Success", "Warning", "Error"],
                    vi,
                    theme,
                    |w, idx| {
                        if let Widget::Badge { variant, .. } = w {
                            *variant = match idx {
                                0 => BadgeVariant::Default,
                                1 => BadgeVariant::Success,
                                2 => BadgeVariant::Warning,
                                _ => BadgeVariant::Error,
                            };
                        }
                    },
                ),
            ]
        }
        Widget::Chip { text, selected } => {
            vec![
                text_editor(doc, cache, node_id, "Text", text, theme, |w, val| {
                    if let Widget::Chip { text, .. } = w {
                        *text = val;
                    }
                }),
                bool_editor(doc, node_id, "Selected", *selected, theme, |w, val| {
                    if let Widget::Chip { selected, .. } = w {
                        *selected = val;
                    }
                }),
            ]
        }

        // ── Custom ───────────────────────────────────────────────────────
        Widget::Custom {
            type_name,
            properties,
        } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            let mut v = vec![
                label(format!("Type: {type_name}"))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ];
            // Show custom properties read-only
            for (key, val) in properties {
                v.push(
                    label(format!("{key}: {val}"))
                        .typography(small)
                        .color(tc.text_secondary)
                        .build(),
                );
            }
            v
        }

        // ── Data ────────────────────────────────────────────────────────
        Widget::Table { columns, row_count } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            let headers: String = columns
                .iter()
                .map(|c| c.header.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            vec![
                label(format!("Columns: {headers}"))
                    .typography(small)
                    .color(tc.text)
                    .build(),
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Rows",
                    *row_count as f32,
                    TABLE_ROWS.at_least(1.0),
                    theme,
                    |w, val| {
                        if let Widget::Table { row_count, .. } = w {
                            *row_count = val as usize;
                        }
                    },
                ),
            ]
        }
        Widget::TreeView { items } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Items: {}", items.len()))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]
        }
        Widget::ListView { items } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Items: {}", items.len()))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]
        }

        // ── Navigation ─────────────────────────────────────────────────────
        Widget::Breadcrumb { segments, .. } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Segments: {}", segments.join(" / ")))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]
        }
        Widget::MenuBar { labels } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Menus: {}", labels.join(", ")))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]
        }

        // ── Feedback ───────────────────────────────────────────────────────
        Widget::Spinner { label: lbl, .. } => {
            let mut v = Vec::new();
            if let Some(l) = lbl {
                v.push(text_editor(
                    doc,
                    cache,
                    node_id,
                    "Label",
                    l,
                    theme,
                    |w, val| {
                        if let Widget::Spinner { label, .. } = w {
                            *label = Some(val);
                        }
                    },
                ));
            }
            v
        }
        // ── Compound ───────────────────────────────────────────────────────
        Widget::RichLabel { text } => {
            vec![text_editor(
                doc,
                cache,
                node_id,
                "Text",
                text,
                theme,
                |w, val| {
                    if let Widget::RichLabel { text } = w {
                        *text = val;
                    }
                },
            )]
        }
        Widget::IconButton {
            icon: icon_name,
            label: lbl,
            ..
        } => {
            vec![
                text_editor(doc, cache, node_id, "Icon", icon_name, theme, |w, val| {
                    if let Widget::IconButton { icon, .. } = w {
                        *icon = val;
                    }
                }),
                text_editor(doc, cache, node_id, "Label", lbl, theme, |w, val| {
                    if let Widget::IconButton { label, .. } = w {
                        *label = val;
                    }
                }),
            ]
        }
        Widget::Menu { items } => {
            let tc = theme.colors();
            let small = theme.text_style(TextTier::Caption);
            vec![
                label(format!("Items: {}", items.join(", ")))
                    .typography(small)
                    .color(tc.text)
                    .build(),
            ]
        }

        // ── No editable properties ──────────────────────────────────────
        Widget::ZStack
        | Widget::ScrollView
        | Widget::ColorPicker
        | Widget::Toolbar
        | Widget::StatusBar => vec![],
    }
}

// =============================================================================
// DocRef Helper
// =============================================================================

/// What an editor needs to change the inspected widget: the project, the
/// screen it is on, the undo history, and where a refused edit is reported.
#[derive(Clone)]
struct DocRef {
    project: Signal<Project>,
    active_screen: Signal<usize>,
    undo: Rc<RefCell<UndoStack>>,
    toasts: ToastHost,
}

impl DocRef {
    /// Edits the widget `id` as one undoable step. An edit that would leave
    /// the project invalid is not made, and the user is told why.
    fn update_node(&self, id: &str, f: impl FnOnce(&mut WidgetNode) + 'static) {
        let idx = self.active_screen.get_untracked();
        let id = id.to_string();
        edit::commit(&self.project, &self.undo, &self.toasts, move |proj| {
            if let Some(screen) = proj.screens.get_mut(idx)
                && let Some(node) = screen.root.find_node_mut(&id)
            {
                f(node);
            }
        });
    }
}

// =============================================================================
// Editor Helpers
// =============================================================================

/// Text property editor — uses cached TextFieldState so focus persists.
fn text_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &str,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, String),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let state = cache.borrow_mut().text_state(label_text, value);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_text: &str| {
                let text = new_text.to_string();
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, text.clone());
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Numeric property editor — uses cached NumberInputState so value persists.
/// The field clamps what is typed to `bounds`, the range the project may
/// hold for this property.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn number_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: f32,
    bounds: Bounds,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, f32),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let state = cache.borrow_mut().number_state(label_text, value);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let input = widgets::number_input(&state)
        .range(bounds.min, bounds.max)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_val: f32| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, new_val);
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

/// Enum property editor — uses cached Signal for select dropdown state.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn enum_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    options: &[&str],
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, usize),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let sig = cache.borrow_mut().enum_signal(label_text, current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("{label_text}_open"), false);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let sel = widgets::select(options, &sig, &open)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |idx: usize, _label: &str| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, idx);
                });
            }
        })
        .build();

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Boolean property editor — real checkbox widget with click-to-toggle.
fn bool_editor(
    doc: &DocRef,
    node_id: &str,
    label_text: &str,
    value: bool,
    _theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, bool),
) -> View {
    widgets::checkbox(value, label_text)
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            let new_val = !value;
            move |_| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.widget, new_val);
                });
                EventResult::Consume
            }
        })
}

// =============================================================================
// Name Editor
// =============================================================================

/// Widget name editor — text input at the top of the inspector.
fn name_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    current_name: &str,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let state = cache.borrow_mut().text_state("__name__", current_name);

    let lbl = label("Name")
        .typography(body)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .placeholder("(unnamed)")
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_text: &str| {
                let name = if new_text.is_empty() {
                    None
                } else {
                    Some(new_text.to_string())
                };
                doc.update_node(&id, move |node| node.name = name);
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(Space::Xs).build()
}

// =============================================================================
// Style Override Editors
// =============================================================================

/// Builds a slider+number_input row for a style property.
///
/// Shows label, then a horizontal row of slider + compact number input.
/// Both the slider and input are bound to the same signal and write back
/// to the description via `updater`.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn slider_row(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    cache_key: &str,
    slider_key: &str,
    value: f32,
    min: f32,
    max: f32,
    precision: usize,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, f32),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let num = cache.borrow_mut().number_state(cache_key, value);
    let sig = num.signal();

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    let s = widgets::slider(&sig)
        .key(slider_key)
        .range(min, max)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                doc.update_node(&id, move |node| {
                    updater(&mut node.style, val);
                });
            }
        })
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = widgets::number_input(&num)
        .step(if precision == 0 {
            1.0
        } else {
            0.1_f32.powi(precision as i32)
        })
        .precision(precision)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |val: f32| {
                let val = val.clamp(min, max);
                doc.update_node(&id, move |node| {
                    updater(&mut node.style, val);
                });
            }
        })
        .build()
        .with_style(|s| s.width(64.0).flex_shrink(0.0));

    let row = hstack(vec![s, ni])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Dimension editor — mode select (Default/Auto/Px/%) + number input for value.
///
/// Uses `select_items` with per-item `on_select` closures so each option
/// carries its own write action. No index mapping.
fn dimension_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Dimension>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Dimension>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();

    let (mode_idx, num_val) = match value {
        None => (0usize, 0.0),
        Some(Dimension::Auto) => (1, 0.0),
        Some(Dimension::Px(v)) => (2, *v),
        Some(Dimension::Percent(v)) => (3, *v),
    };

    let mode_sig = cache
        .borrow_mut()
        .enum_signal(&format!("__dim_mode_{label_text}__"), mode_idx);
    let open_sig = cache
        .borrow_mut()
        .bool_signal(&format!("__dim_open_{label_text}__"), false);
    let val_num = cache
        .borrow_mut()
        .number_state(&format!("__dim_val_{label_text}__"), num_val);
    let val_sig = val_num.signal();

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    // Build per-item on_select actions — each captures the val_sig to read
    // the current number when switching to Px or %.
    let make_option = |name: &str, dim_fn: fn(f32) -> Option<Dimension>| -> SelectOption {
        select_option(name).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            let vs = val_sig.clone();
            move || {
                let v = vs.get_untracked();
                let dim = dim_fn(v);
                let id = id.clone();
                doc.update_node(&id, move |node| updater(&mut node.style, dim));
            }
        })
    };

    let options = vec![
        select_option("Default").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_node(&id, move |node| updater(&mut node.style, None));
            }
        }),
        select_option("Auto").on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_node(&id, move |node| {
                    updater(&mut node.style, Some(Dimension::Auto));
                });
            }
        }),
        make_option("Px", |v| Some(Dimension::Px(v))),
        make_option("%", |v| Some(Dimension::Percent(v))),
    ];

    let mode_select = select_items(&options, &mode_sig, &open_sig)
        .theme(theme)
        .build()
        .with_style(|s| s.flex_grow(1.0).min_width(0.0));

    let ni = widgets::number_input(&val_num)
        .range(NUMBER.min, NUMBER.max)
        .step(1.0)
        .precision(0)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            let mode_sig = mode_sig.clone();
            move |val: f32| {
                let mode = mode_sig.get_untracked().unwrap_or(0);
                let dim = match mode {
                    2 => Some(Dimension::Px(val)),
                    3 => Some(Dimension::Percent(val)),
                    _ => return, // Default/Auto don't use the number
                };
                doc.update_node(&id, move |node| updater(&mut node.style, dim));
            }
        })
        .build()
        .with_style(|s| s.width(56.0).flex_shrink(0.0));

    let row = hstack(vec![mode_select, ni])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));
    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Edges editor — uniform or individual (T/R/B/L) number inputs for padding/margin.
fn edges_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<Edges>,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<Edges>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();

    let [top, right, bottom, left] = match value {
        Some(edges) => edges.to_array(),
        None => [0.0; 4],
    };
    let is_individual = matches!(value, Some(Edges::Individual { .. }));

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    if is_individual {
        // Four individual inputs
        let names = ["T", "R", "B", "L"];
        let vals = [top, right, bottom, left];
        let mut row_items = Vec::new();
        for (i, (name, &val)) in names.iter().zip(vals.iter()).enumerate() {
            let num = cache
                .borrow_mut()
                .number_state(&format!("__edges_{label_text}_{i}__"), val);
            let ni = widgets::number_input(&num)
                .range(NUMBER.min, NUMBER.max)
                .step(1.0)
                .precision(0)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let cache_ref = cache.clone();
                    let label_t = label_text.to_string();
                    move |_val: f32| {
                        let c = cache_ref.borrow();
                        let t = c
                            .numbers
                            .get(&format!("__edges_{label_t}_0__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let r = c
                            .numbers
                            .get(&format!("__edges_{label_t}_1__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let b = c
                            .numbers
                            .get(&format!("__edges_{label_t}_2__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        let l = c
                            .numbers
                            .get(&format!("__edges_{label_t}_3__"))
                            .map(|s| s.get_untracked())
                            .unwrap_or(0.0);
                        drop(c);
                        let all_zero = t.abs() < 0.001
                            && r.abs() < 0.001
                            && b.abs() < 0.001
                            && l.abs() < 0.001;
                        doc.update_node(&id, move |node| {
                            updater(
                                &mut node.style,
                                if all_zero {
                                    None
                                } else {
                                    Some(Edges::Individual {
                                        top: t,
                                        right: r,
                                        bottom: b,
                                        left: l,
                                    })
                                },
                            );
                        });
                    }
                })
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let name_lbl = label(*name)
                .typography(body)
                .color(tc.text_secondary)
                .build();
            row_items.push(vstack(vec![name_lbl, ni]).gap(Space::Px(1.0)).build());
        }

        // Toggle back to uniform (using the current top value from cache)
        let toggle = widgets::checkbox(true, "Individual")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let cache_ref = cache.clone();
                let label_t = label_text.to_string();
                move |_| {
                    let v = cache_ref
                        .borrow()
                        .numbers
                        .get(&format!("__edges_{label_t}_0__"))
                        .map(|s| s.get_untracked())
                        .unwrap_or(0.0);
                    doc.update_node(&id, move |node| {
                        updater(
                            &mut node.style,
                            if v.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(v))
                            },
                        );
                    });
                    EventResult::Consume
                }
            });

        let grid = hstack(row_items)
            .gap(Space::Sm)
            .build()
            .with_style(|s| s.width_percent(100.0));
        vstack(vec![lbl, toggle, grid]).gap(Space::Xs).build()
    } else {
        // Uniform: single number input
        let num = cache
            .borrow_mut()
            .number_state(&format!("__edges_{label_text}_uniform__"), top);
        let ni = widgets::number_input(&num)
            .range(NUMBER.min, NUMBER.max)
            .step(1.0)
            .precision(0)
            .on_change({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |val: f32| {
                    doc.update_node(&id, move |node| {
                        updater(
                            &mut node.style,
                            if val.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Uniform(val))
                            },
                        );
                    });
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0));

        // Toggle to individual (expanding uniform to all four sides)
        let toggle = widgets::checkbox(false, "Individual")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let v = top;
                move |_| {
                    doc.update_node(&id, move |node| {
                        updater(
                            &mut node.style,
                            if v.abs() < 0.001 {
                                None
                            } else {
                                Some(Edges::Individual {
                                    top: v,
                                    right: v,
                                    bottom: v,
                                    left: v,
                                })
                            },
                        );
                    });
                    EventResult::Consume
                }
            });

        vstack(vec![lbl, ni, toggle]).gap(Space::Xs).build()
    }
}

/// Color editor — color picker swatch + Clear button.
// Internal property-editor builder: each argument is a distinct piece of
// row configuration; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn color_editor(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &Option<ColorValue>,
    default: Color,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut NodeStyle, Option<ColorValue>),
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();

    let color = value.as_ref().and_then(|c| c.to_color()).unwrap_or(default);

    let key = format!("__style_{label_text}__");
    let swatch_state = cache.borrow_mut().swatch_state(&key, color);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    let picker = widgets::color_swatch(&swatch_state)
        .label(label_text)
        .key(key)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |color: Color| {
                let cv = ColorValue::from_color(color);
                doc.update_node(&id, move |node| {
                    updater(&mut node.style, Some(cv.clone()));
                });
            }
        })
        .build();

    let clear = widgets::button("Clear")
        .variant(lumina_ui::widgets::ButtonVariant::Ghost)
        .theme(theme)
        .build()
        .on_click_event({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |_| {
                doc.update_node(&id, move |node| updater(&mut node.style, None));
                EventResult::Consume
            }
        });

    let row = hstack(vec![picker, clear])
        .gap(Space::Sm)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, row]).gap(Space::Xs).build()
}

/// Select editor for NodeStyle enums — each option carries its own on_select action.
fn style_select_editor(
    cache: &Rc<RefCell<EditorCache>>,
    label_text: &str,
    options: Vec<SelectOption>,
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
) -> View {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();

    let sig = cache
        .borrow_mut()
        .enum_signal(&format!("__style_{label_text}__"), current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("__style_{label_text}_open__"), false);

    let lbl = label(label_text)
        .typography(body)
        .color(tc.text_secondary)
        .build();

    let sel = select_items(&options, &sig, &open)
        .theme(theme)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack(vec![lbl, sel]).gap(Space::Xs).build()
}

/// Section label helper for subsection headers.
fn section_label(text: &str, theme: &dyn lumina_ui::theme::Theme) -> View {
    let tc = theme.colors();
    let small = theme.text_style(TextTier::Caption);
    label(text)
        .typography(small)
        .color(tc.text_secondary)
        .build()
        .with_style(|s| s.padding_top(Space::Px(4.0)))
        .role(Role::Heading { level: 3 })
}

/// Builds a Vec of SelectOption with on_select closures for an `Option<T>` NodeStyle field.
///
/// First option is always "Default" (sets field to None). Remaining options map
/// to specific enum variants.
fn make_enum_options<T: Copy + 'static>(
    doc: &DocRef,
    node_id: &str,
    variants: &[(&str, T)],
    updater: fn(&mut NodeStyle, Option<T>),
) -> Vec<SelectOption> {
    let mut opts = vec![select_option("Default").on_select({
        let doc = doc.clone();
        let id = node_id.to_string();
        move || {
            let id = id.clone();
            doc.update_node(&id, move |node| updater(&mut node.style, None));
        }
    })];
    for &(name, value) in variants {
        opts.push(select_option(name).on_select({
            let doc = doc.clone();
            let id = node_id.to_string();
            move || {
                let id = id.clone();
                doc.update_node(&id, move |node| updater(&mut node.style, Some(value)));
            }
        }));
    }
    opts
}

fn build_style_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    style: &NodeStyle,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let mut items = Vec::new();

    // ── Dimensions ──────────────────────────────────────────────────────
    items.push(section_label("Dimensions", theme));
    for (name, value, updater) in [
        (
            "Width",
            &style.width,
            NodeStyle::set_width as fn(&mut NodeStyle, Option<Dimension>),
        ),
        ("Height", &style.height, NodeStyle::set_height as _),
        ("Min Width", &style.min_width, NodeStyle::set_min_width as _),
        (
            "Min Height",
            &style.min_height,
            NodeStyle::set_min_height as _,
        ),
        ("Max Width", &style.max_width, NodeStyle::set_max_width as _),
        (
            "Max Height",
            &style.max_height,
            NodeStyle::set_max_height as _,
        ),
    ] {
        items.push(dimension_editor(
            doc, cache, node_id, name, value, theme, updater,
        ));
    }

    // ── Spacing ─────────────────────────────────────────────────────────
    items.push(section_label("Spacing", theme));
    items.push(edges_editor(
        doc,
        cache,
        node_id,
        "Padding",
        &style.padding,
        theme,
        |s, v| s.padding = v,
    ));
    items.push(edges_editor(
        doc,
        cache,
        node_id,
        "Margin",
        &style.margin,
        theme,
        |s, v| s.margin = v,
    ));

    // ── Flex ────────────────────────────────────────────────────────────
    items.push(section_label("Flex", theme));
    items.push(slider_row(
        doc,
        cache,
        node_id,
        "Flex Grow",
        "__style_flex_grow__",
        "style-flex-grow",
        style.flex_grow.unwrap_or(0.0),
        0.0,
        10.0,
        1,
        theme,
        |s, v| s.flex_grow = if v.abs() < 0.001 { None } else { Some(v) },
    ));
    items.push(slider_row(
        doc,
        cache,
        node_id,
        "Flex Shrink",
        "__style_flex_shrink__",
        "style-flex-shrink",
        style.flex_shrink.unwrap_or(1.0),
        0.0,
        10.0,
        1,
        theme,
        |s, v| {
            s.flex_shrink = if (v - 1.0).abs() < 0.001 {
                None
            } else {
                Some(v)
            }
        },
    ));

    // ── Visual ──────────────────────────────────────────────────────────
    items.push(section_label("Visual", theme));
    items.push(slider_row(
        doc,
        cache,
        node_id,
        "Opacity",
        "__style_opacity__",
        "style-opacity",
        style.opacity.unwrap_or(1.0),
        0.0,
        1.0,
        2,
        theme,
        |s, v| {
            s.opacity = if (v - 1.0).abs() < 0.001 {
                None
            } else {
                Some(v)
            }
        },
    ));
    items.push(slider_row(
        doc,
        cache,
        node_id,
        "Corner Radius",
        "__style_corner_radius__",
        "style-corner-radius",
        style.corner_radius.unwrap_or(0.0),
        0.0,
        32.0,
        1,
        theme,
        |s, v| s.corner_radius = if v.abs() < 0.001 { None } else { Some(v) },
    ));
    items.push(slider_row(
        doc,
        cache,
        node_id,
        "Border Width",
        "__style_border_width__",
        "style-border-width",
        style.border_width.unwrap_or(0.0),
        0.0,
        10.0,
        1,
        theme,
        |s, v| s.border_width = if v.abs() < 0.001 { None } else { Some(v) },
    ));
    items.push(color_editor(
        doc,
        cache,
        node_id,
        "Background",
        &style.background,
        tc.surface,
        theme,
        |s, v| s.background = v,
    ));
    items.push(color_editor(
        doc,
        cache,
        node_id,
        "Border Color",
        &style.border_color,
        tc.border,
        theme,
        |s, v| s.border_color = v,
    ));

    // ── Text ────────────────────────────────────────────────────────────
    items.push(section_label("Text", theme));
    let tier_variants: Vec<(&str, DescTextTier)> =
        DescTextTier::ALL.iter().map(|&t| (t.label(), t)).collect();
    items.push(style_select_editor(
        cache,
        "Text Tier",
        make_enum_options(doc, node_id, &tier_variants, |s, v| s.text_tier = v),
        style
            .text_tier
            .and_then(|t| DescTextTier::ALL.iter().position(|&c| c == t))
            .map_or(0, |i| i + 1),
        theme,
    ));
    // The size field shows the tier's size and clears back to it, so the
    // override only survives while it differs from the ramp.
    let tier_size = style
        .text_tier
        .map_or(14.0, |t| theme.text_style(t.into()).size);
    let fs_val = style.font_size.unwrap_or(tier_size);
    let fs_num = cache
        .borrow_mut()
        .number_state("__style_font_size__", fs_val);
    items.push(
        vstack(vec![
            label("Font Size")
                .typography(body)
                .color(tc.text_secondary)
                .build(),
            widgets::number_input(&fs_num)
                .range(FONT_SIZE.min, FONT_SIZE.max)
                .on_change({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    move |val: f32| {
                        doc.update_node(&id, move |node| {
                            node.style.font_size = if (val - tier_size).abs() < 0.001 {
                                None
                            } else {
                                Some(val)
                            };
                        });
                    }
                })
                .build(),
        ])
        .gap(Space::Xs)
        .build(),
    );
    items.push(color_editor(
        doc,
        cache,
        node_id,
        "Text Color",
        &style.text_color,
        tc.text,
        theme,
        |s, v| s.text_color = v,
    ));
    items.push(style_select_editor(
        cache,
        "Font Weight",
        make_enum_options(
            doc,
            node_id,
            &[
                ("Normal", DescFontWeight::Normal),
                ("Bold", DescFontWeight::Bold),
            ],
            |s, v| s.font_weight = v,
        ),
        match &style.font_weight {
            None => 0,
            Some(DescFontWeight::Normal) => 1,
            Some(DescFontWeight::Bold) => 2,
        },
        theme,
    ));

    // ── Alignment ───────────────────────────────────────────────────────
    items.push(section_label("Alignment", theme));
    items.push(style_select_editor(
        cache,
        "Align Items",
        make_enum_options(
            doc,
            node_id,
            &[
                ("Start", AlignItems::Start),
                ("Center", AlignItems::Center),
                ("End", AlignItems::End),
                ("Stretch", AlignItems::Stretch),
            ],
            |s, v| s.align_items = v,
        ),
        match &style.align_items {
            None => 0,
            Some(AlignItems::Start) => 1,
            Some(AlignItems::Center) => 2,
            Some(AlignItems::End) => 3,
            Some(AlignItems::Stretch) => 4,
        },
        theme,
    ));
    items.push(style_select_editor(
        cache,
        "Justify Content",
        make_enum_options(
            doc,
            node_id,
            &[
                ("Start", JustifyContent::Start),
                ("Center", JustifyContent::Center),
                ("End", JustifyContent::End),
                ("Space Between", JustifyContent::SpaceBetween),
                ("Space Around", JustifyContent::SpaceAround),
                ("Space Evenly", JustifyContent::SpaceEvenly),
            ],
            |s, v| s.justify_content = v,
        ),
        match &style.justify_content {
            None => 0,
            Some(JustifyContent::Start) => 1,
            Some(JustifyContent::Center) => 2,
            Some(JustifyContent::End) => 3,
            Some(JustifyContent::SpaceBetween) => 4,
            Some(JustifyContent::SpaceAround) => 5,
            Some(JustifyContent::SpaceEvenly) => 6,
        },
        theme,
    ));

    // ── Interaction ─────────────────────────────────────────────────────
    items.push(section_label("Interaction", theme));
    let disabled_val = style.disabled.unwrap_or(false);
    items.push(
        widgets::checkbox(disabled_val, "Disabled")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                let new_val = !disabled_val;
                move |_| {
                    doc.update_node(&id, move |node| {
                        node.style.disabled = if new_val { Some(true) } else { None };
                    });
                    EventResult::Consume
                }
            }),
    );

    items
}

// =============================================================================
// Repeater Editors
// =============================================================================

fn build_repeater_editors(
    doc: &DocRef,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    repeater: Option<&RepeaterBinding>,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let tc = theme.colors();
    let mut items = Vec::new();

    let enabled = repeater.is_some();

    // Toggle: "Repeats over collection"
    items.push(
        widgets::checkbox(enabled, "Repeats over collection")
            .build()
            .on_click_event({
                let doc = doc.clone();
                let id = node_id.to_string();
                move |_| {
                    let new_val = !enabled;
                    doc.update_node(&id, move |node| {
                        node.repeater = if new_val {
                            Some(RepeaterBinding::default())
                        } else {
                            None
                        };
                    });
                    EventResult::Consume
                }
            }),
    );

    // When enabled, show the binding fields
    if let Some(binding) = repeater {
        // Collection path
        let coll_state = cache
            .borrow_mut()
            .text_state("__repeater_collection__", &binding.collection);
        items.push(
            vstack(vec![
                label("Collection")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&coll_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.collection = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Item variable name
        let var_state = cache
            .borrow_mut()
            .text_state("__repeater_item_var__", &binding.item_var);
        items.push(
            vstack(vec![
                label("Item Variable")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&var_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.item_var = text.clone();
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Preview count
        let count_num = cache
            .borrow_mut()
            .number_state("__repeater_sample_count__", binding.sample_count as f32);
        items.push(
            vstack(vec![
                label("Preview Count")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                widgets::number_input(&count_num)
                    .range(1.0, PREVIEW_COUNT.max)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |val: f32| {
                            let count = val as usize;
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.sample_count = count;
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );

        // Key field (optional)
        let key_state = cache
            .borrow_mut()
            .text_state("__repeater_key__", binding.key.as_deref().unwrap_or(""));
        items.push(
            vstack(vec![
                label("Key Field (optional)")
                    .typography(body)
                    .color(tc.text_secondary)
                    .build(),
                text_input(&key_state)
                    .on_change({
                        let doc = doc.clone();
                        let id = node_id.to_string();
                        move |new_text: &str| {
                            let text = new_text.to_string();
                            doc.update_node(&id, move |node| {
                                if let Some(r) = &mut node.repeater {
                                    r.key = if text.is_empty() {
                                        None
                                    } else {
                                        Some(text.clone())
                                    };
                                }
                            });
                        }
                    })
                    .build(),
            ])
            .gap(Space::Xs)
            .build(),
        );
    }

    items
}

// =============================================================================
// Event Editors
// =============================================================================

/// Available event names per widget type.
fn available_events(widget: &Widget) -> &'static [&'static str] {
    match widget {
        Widget::Button { .. } | Widget::Chip { .. } | Widget::IconButton { .. } => &["on_click"],
        Widget::Checkbox { .. } | Widget::Toggle { .. } | Widget::RadioGroup { .. } => {
            &["on_change"]
        }
        Widget::Select { .. } => &["on_change"],
        // Only the single-line field has a submit: a text area's Return inserts
        // a newline, and a number input commits through `on_change`.
        Widget::TextInput { .. } => &["on_submit", "on_change"],
        Widget::TextArea { .. } | Widget::NumberInput { .. } => &["on_change"],
        Widget::Tabs { .. } => &["on_change"],
        Widget::Slider { .. } => &["on_change"],
        Widget::Breadcrumb { .. } => &["on_navigate"],
        Widget::ListView { .. } | Widget::TreeView { .. } | Widget::Table { .. } => &["on_select"],
        Widget::Menu { .. } => &["on_select"],
        _ => &[],
    }
}

// Internal event-editor builder: each argument is a distinct piece of
// per-widget context; bundling them would only move the list into a struct.
#[allow(clippy::too_many_arguments)]
fn build_event_editors(
    doc: &DocRef,
    _cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    events: &std::collections::BTreeMap<String, EventAction>,
    widget: &Widget,
    theme: &dyn lumina_ui::theme::Theme,
) -> Vec<View> {
    let body = theme.text_style(TextTier::Body);
    let small = theme.text_style(TextTier::Caption);
    let tc = theme.colors();
    let mut items = Vec::new();
    let avail = available_events(widget);

    // Show existing event bindings
    for (event_name, action) in events {
        let action_text = match action {
            EventAction::Handler { name } => format!("Handler: {name}"),
            EventAction::NavigateTo { screen, .. } => format!("Navigate: {screen}"),
        };

        let row = lumina_ui::layout::hstack(vec![
            label(event_name).typography(body).color(tc.text).build(),
            lumina_ui::layout::spacer().into(),
            label(&action_text)
                .typography(small)
                .color(tc.text_secondary)
                .build(),
            // Remove button
            widgets::button("x")
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = event_name.clone();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_node(&id, move |node| {
                            node.events.remove(&ev);
                        });
                        EventResult::Consume
                    }
                }),
        ])
        .gap(Space::Sm)
        .build();
        items.push(row);
    }

    // Show available events that haven't been bound yet
    for &ev_name in avail {
        if events.contains_key(ev_name) {
            continue;
        }
        // Add button for unbound event
        items.push(
            widgets::button(format!("+ {ev_name}"))
                .variant(widgets::ButtonVariant::Ghost)
                .build()
                .on_click_event({
                    let doc = doc.clone();
                    let id = node_id.to_string();
                    let ev = ev_name.to_string();
                    move |_| {
                        let ev = ev.clone();
                        doc.update_node(&id, move |node| {
                            node.events
                                .insert(ev.clone(), EventAction::handler("Action"));
                        });
                        EventResult::Consume
                    }
                }),
        );
    }

    if items.is_empty() {
        items.push(
            label("No events available")
                .typography(small)
                .color(tc.text_secondary)
                .build(),
        );
    }

    items
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::{MAX_TABLE_ROWS, validate};
    use lumina::{ImeEvent, InteractionContext, PointerEvent, PointerEventKind, ViewTree};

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

    /// An inspector on a project whose one widget, `widget`, is selected.
    struct Inspecting {
        inspector: InspectorState,
        project: Signal<Project>,
        undo: Rc<RefCell<UndoStack>>,
        toasts: ToastHost,
        id: String,
    }

    impl Inspecting {
        fn new(widget: Widget) -> Self {
            lumina_ui::reset_build_ids();
            let node = WidgetNode::new(widget);
            let id = node.id.0.clone();
            let mut project = Project::new("Test");
            project.screens[0].root.children.push(node);
            let project = Signal::new(project);
            let undo = Rc::new(RefCell::new(UndoStack::new()));
            let toasts = ToastHost::new();
            let inspector = InspectorState::new(
                project.clone(),
                Signal::new(0),
                Signal::new(HashSet::from([id.clone()])),
                undo.clone(),
                toasts.clone(),
            );
            Self {
                inspector,
                project,
                undo,
                toasts,
                id,
            }
        }

        fn doc(&self) -> DocRef {
            DocRef {
                project: self.project.clone(),
                active_screen: Signal::new(0),
                undo: self.undo.clone(),
                toasts: self.toasts.clone(),
            }
        }

        fn widget(&self) -> Widget {
            self.project.get_untracked().screens[0].root.children[0]
                .widget
                .clone()
        }

        /// Focuses the inspector's `nth` text field from the top (the name
        /// field is the first) and replaces what it holds with `text`, as a
        /// platform edit or a screen reader's set-value does.
        fn type_into_field(&self, nth: usize, text: &str) {
            let root = View::new()
                .style(lumina::Style::new().width(320.0).height(4000.0))
                .child(self.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
                .expect("layout");
            let mut fields = Vec::new();
            tree.for_each_view(|v| {
                if v.a11y().role == Role::TextField
                    && let Some(bounds) = tree.get_bounds(v.id())
                {
                    fields.push(bounds);
                }
            });
            fields.sort_by(|a, b| a.y.total_cmp(&b.y));
            let field = fields.get(nth).expect("the field");

            let mut ctx = InteractionContext::new();
            let press =
                PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
            tree.handle_ime_event(
                &ctx,
                ImeEvent::ReplaceRange {
                    range: (0, usize::MAX),
                    text: text.to_string(),
                },
            );
        }
    }

    fn table(row_count: usize) -> Widget {
        Widget::Table {
            columns: vec![],
            row_count,
        }
    }

    /// The Rows field is the second text field: the name comes first.
    const FIRST_PROPERTY: usize = 1;

    #[test]
    fn the_rows_field_takes_a_number_within_the_bound() {
        let inspecting = Inspecting::new(table(3));
        inspecting.type_into_field(FIRST_PROPERTY, "25");
        assert_eq!(inspecting.widget(), table(25));
    }

    #[test]
    fn the_rows_field_clamps_a_number_past_the_bound() {
        let inspecting = Inspecting::new(table(3));
        inspecting.type_into_field(FIRST_PROPERTY, "4000000000");
        assert_eq!(inspecting.widget(), table(MAX_TABLE_ROWS));
        assert_eq!(inspecting.toasts.visible_count(), 0, "clamped, not refused");
    }

    #[test]
    fn a_number_too_long_to_be_finite_is_clamped() {
        let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
        // Forty digits: more than an f32 holds, so it parses as infinity.
        inspecting.type_into_field(FIRST_PROPERTY, &"9".repeat(40));
        assert_eq!(
            inspecting.widget(),
            Widget::VStack {
                gap: Some(NUMBER.max)
            }
        );
        assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
    }

    #[test]
    fn a_sliders_minimum_cannot_be_typed_above_its_maximum() {
        let slider = Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: None,
        };
        let inspecting = Inspecting::new(slider.clone());
        // Value, then Min.
        inspecting.type_into_field(FIRST_PROPERTY + 1, "200");
        assert_eq!(inspecting.widget(), slider);
        assert_eq!(
            inspecting.toasts.visible_count(),
            1,
            "refused, with the reason"
        );
        assert_eq!(inspecting.undo.borrow().undo_depth(), 0);
    }

    #[test]
    fn an_editor_cannot_commit_what_the_project_cannot_hold() {
        let inspecting = Inspecting::new(table(3));
        inspecting.doc().update_node(&inspecting.id, |node| {
            node.widget = table(usize::MAX);
        });
        assert_eq!(inspecting.widget(), table(3));
        assert_eq!(inspecting.toasts.visible_count(), 1);

        inspecting.doc().update_node(&inspecting.id, |node| {
            node.style.font_size = Some(0.0);
        });
        assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
        assert_eq!(inspecting.undo.borrow().undo_depth(), 0);
    }
}
