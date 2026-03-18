//! Inspector — typed property editing for the selected widget.
//!
//! When a single widget is selected on the canvas, the inspector shows its
//! type-specific properties with appropriate editors. Changes write back
//! to the document signal and the canvas updates in real time.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use lumina::{EventResult, Signal, View};
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::theme::ThemeContext;
use lumina_ui::widgets::{self, TextFieldState, panel, scroll_view, text_input};

use crate::description::{BadgeVariant, ButtonVariant, Widget, WidgetNode};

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
    /// Cached f32 signals keyed by property name.
    floats: HashMap<String, Signal<f32>>,
    /// Cached enum selection signals keyed by property name.
    enums: HashMap<String, Signal<Option<usize>>>,
    /// Cached open/close signals for select dropdowns keyed by property name.
    bools: HashMap<String, Signal<bool>>,
}

impl EditorCache {
    /// Ensure the cache is for the given node. Clears if the node changed.
    fn ensure_for(&mut self, node_id: &str) {
        if self.node_id.as_deref() != Some(node_id) {
            self.node_id = Some(node_id.to_string());
            self.text.clear();
            self.floats.clear();
            self.enums.clear();
            self.bools.clear();
        }
    }

    fn text_state(&mut self, key: &str, value: &str) -> TextFieldState {
        self.text
            .entry(key.to_string())
            .or_insert_with(|| TextFieldState::new(value))
            .clone()
    }

    fn float_signal(&mut self, key: &str, value: f32) -> Signal<f32> {
        self.floats
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(value))
            .clone()
    }

    fn enum_signal(&mut self, key: &str, value: usize) -> Signal<Option<usize>> {
        self.enums
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(Some(value)))
            .clone()
    }

    fn bool_signal(&mut self, key: &str, value: bool) -> Signal<bool> {
        self.bools
            .entry(key.to_string())
            .or_insert_with(|| Signal::new(value))
            .clone()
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
    document: Signal<WidgetNode>,
    selection: Signal<HashSet<String>>,
    cache: Rc<RefCell<EditorCache>>,
}

impl InspectorState {
    pub fn new(document: Signal<WidgetNode>, selection: Signal<HashSet<String>>) -> Self {
        Self {
            document,
            selection,
            cache: Rc::new(RefCell::new(EditorCache::default())),
        }
    }

    /// Builds the inspector panel view.
    pub fn build(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.font_size();
        let small = theme.small_size();

        let header = label("Inspector").font_size(body).color(tc.text).build();
        let sel = self.selection.get();
        let doc = self.document.get();

        // No selection
        if sel.is_empty() {
            return build_panel(vec![
                header,
                label("Select a widget to inspect its properties.")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            ]);
        }

        // Multi-selection
        if sel.len() > 1 {
            return build_panel(vec![
                header,
                label(format!("{} widgets selected", sel.len()))
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            ]);
        }

        // Single selection
        let Some(id) = sel.iter().next() else {
            return build_panel(vec![header]);
        };
        let Some(node) = doc.find_node(id) else {
            return build_panel(vec![
                header,
                label("Widget not found.")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            ]);
        };

        // Ensure cache is for the current node
        self.cache.borrow_mut().ensure_for(id);

        let mut items = vec![header];

        // Widget type
        items.push(
            label(node.widget.type_name())
                .font_size(body)
                .color(tc.text)
                .build(),
        );

        // Properties section
        let props = build_property_editors(&self.document, &self.cache, id, &node.widget, &*theme);
        if !props.is_empty() {
            items.push(divider().build());
            items.push(
                label("Properties")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            );
            items.extend(props);
        } else {
            items.push(
                label("No editable properties.")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            );
        }

        // Events section (read-only display)
        if !node.events.is_empty() {
            items.push(divider().build());
            items.push(
                label("Events")
                    .font_size(small)
                    .color(tc.text_secondary)
                    .build(),
            );
            for (event, message) in &node.events {
                items.push(
                    label(format!("{event} \u{2192} {message}"))
                        .font_size(small)
                        .color(tc.text)
                        .build(),
                );
            }
        }

        build_panel(items)
    }
}

// =============================================================================
// Panel Helper
// =============================================================================

fn build_panel(items: Vec<View>) -> View {
    let content = vstack(items).gap(8.0).build();
    let scrollable = scroll_view(content)
        .build()
        .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0));

    panel()
        .corner_radius(0.0)
        .build(vec![scrollable])
        .with_style(|s| s.width_percent(100.0).height_percent(100.0))
}

// =============================================================================
// Property Editors per Widget Type
// =============================================================================

fn build_property_editors(
    doc: &Signal<WidgetNode>,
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
                number_editor(doc, cache, node_id, "Ratio", *ratio, theme, |w, val| {
                    if let Widget::SplitView { ratio, .. } = w {
                        *ratio = val.clamp(0.0, 1.0);
                    }
                }),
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
            let small = theme.small_size();
            vec![
                label(format!("Options: {items_text}"))
                    .font_size(small)
                    .color(tc.text)
                    .build(),
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Selected",
                    *selected as f32,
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
                number_editor(doc, cache, node_id, "Value", *value, theme, |w, val| {
                    if let Widget::Slider { value, .. } = w {
                        *value = val;
                    }
                }),
                number_editor(doc, cache, node_id, "Min", *min, theme, |w, val| {
                    if let Widget::Slider { min, .. } = w {
                        *min = val;
                    }
                }),
                number_editor(doc, cache, node_id, "Max", *max, theme, |w, val| {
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
            let small = theme.small_size();
            vec![
                label(format!("Tabs: {items_text}"))
                    .font_size(small)
                    .color(tc.text)
                    .build(),
                number_editor(
                    doc,
                    cache,
                    node_id,
                    "Active",
                    *active as f32,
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
                theme,
                |w, val| {
                    if let Widget::ProgressBar { value, .. } = w {
                        *value = val.clamp(0.0, 1.0);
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

        // ── No editable properties ──────────────────────────────────────
        Widget::ZStack
        | Widget::ScrollView
        | Widget::ColorPicker
        | Widget::Toolbar
        | Widget::StatusBar => vec![],
    }
}

// =============================================================================
// Editor Helpers
// =============================================================================

/// Text property editor — uses cached TextFieldState so focus persists.
fn text_editor(
    doc: &Signal<WidgetNode>,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: &str,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, String),
) -> View {
    let body = theme.font_size();
    let tc = theme.colors();
    let state = cache.borrow_mut().text_state(label_text, value);

    let lbl = label(label_text)
        .font_size(body)
        .color(tc.text_secondary)
        .build();
    let input = text_input(&state)
        .on_submit({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_text: &str| {
                let text = new_text.to_string();
                let id = id.clone();
                doc.update(move |root| {
                    if let Some(node) = root.find_node_mut(&id) {
                        updater(&mut node.widget, text.clone());
                    }
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(2.0).build()
}

/// Numeric property editor — uses cached Signal<f32> so value persists.
fn number_editor(
    doc: &Signal<WidgetNode>,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    value: f32,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, f32),
) -> View {
    let body = theme.font_size();
    let tc = theme.colors();
    let sig = cache.borrow_mut().float_signal(label_text, value);

    let lbl = label(label_text)
        .font_size(body)
        .color(tc.text_secondary)
        .build();
    let input = widgets::number_input(&sig)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |new_val: f32| {
                let id = id.clone();
                doc.update(move |root| {
                    if let Some(node) = root.find_node_mut(&id) {
                        updater(&mut node.widget, new_val);
                    }
                });
            }
        })
        .build();

    vstack(vec![lbl, input]).gap(2.0).build()
}

/// Enum property editor — uses cached Signal for select dropdown state.
fn enum_editor(
    doc: &Signal<WidgetNode>,
    cache: &Rc<RefCell<EditorCache>>,
    node_id: &str,
    label_text: &str,
    options: &[&str],
    current: usize,
    theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, usize),
) -> View {
    let body = theme.font_size();
    let tc = theme.colors();
    let sig = cache.borrow_mut().enum_signal(label_text, current);
    let open = cache
        .borrow_mut()
        .bool_signal(&format!("{label_text}_open"), false);

    let lbl = label(label_text)
        .font_size(body)
        .color(tc.text_secondary)
        .build();
    let sel = widgets::select(options, &sig)
        .open_signal(&open)
        .on_change({
            let doc = doc.clone();
            let id = node_id.to_string();
            move |idx: usize| {
                let id = id.clone();
                doc.update(move |root| {
                    if let Some(node) = root.find_node_mut(&id) {
                        updater(&mut node.widget, idx);
                    }
                });
            }
        })
        .build();

    vstack(vec![lbl, sel]).gap(2.0).build()
}

/// Boolean property editor — real checkbox widget with click-to-toggle.
fn bool_editor(
    doc: &Signal<WidgetNode>,
    node_id: &str,
    label_text: &str,
    value: bool,
    _theme: &dyn lumina_ui::theme::Theme,
    updater: fn(&mut Widget, bool),
) -> View {
    let cb = widgets::checkbox(value, label_text)
        .build()
        .with_style(|s| s.pointer_events_none());

    View::new().child(cb).on_pointer_down({
        let doc = doc.clone();
        let id = node_id.to_string();
        let new_val = !value;
        move |_| {
            let id = id.clone();
            doc.update(move |root| {
                if let Some(node) = root.find_node_mut(&id) {
                    updater(&mut node.widget, new_val);
                }
            });
            EventResult::Consume
        }
    })
}
