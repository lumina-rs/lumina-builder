use lumina::Style;

use crate::description::{
    BorderColors, ButtonVariant, ColorValue, ConfirmationGuard, Dimension, Edges, EventAction,
    StackDirection, TableColumnDef, ToastReaction, TooltipConfig, TooltipPlacement, ValidationRule,
    ValidationType, Widget,
};
use crate::validation::NUMBER;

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
            active_component: Signal::new(None),
            undo: self.undo.clone(),
            toasts: self.toasts.clone(),
            assets: Rc::new(RefCell::new(crate::assets::AssetStore::new())),
            assets_revision: Signal::new(0),
            project_file: None,
            on_open_icon_browser: None,
            style_scope: None,
            custom_widgets: Rc::new(RefCell::new(
                crate::custom_widgets::CustomWidgetRegistry::new(),
            )),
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
        let press = PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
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
        striped: false,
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

#[test]
fn empty_selection_inspects_active_screen_and_presets_resize_artboard() {
    lumina_ui::reset_build_ids();
    let project = Signal::new(Project::new("Test"));
    let active_screen = Signal::new(0);
    let selection = Signal::new(HashSet::new());
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let inspector = InspectorState::new(project.clone(), active_screen, selection, undo, toasts);

    let root = View::new()
        .style(Style::new().width(300.0).height(800.0))
        .child(inspector.build());
    let mut tree = ViewTree::new(root).expect("screen inspector view");
    tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
        .expect("layout");

    // Click the "Mobile" preset segment (390×844)
    let mut mobile_bounds = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::RadioButton && v.a11y().label.as_deref() == Some("Mobile") {
            mobile_bounds = tree.get_bounds(v.id());
        }
    });
    let btn = mobile_bounds.expect("Mobile preset button");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    let screen = project.get_untracked().screens[0].clone();
    assert_eq!(screen.width, 390.0);
    assert_eq!(screen.height, 844.0);
}

#[test]
fn screen_inspector_apply_size_to_all_screens_syncs_mismatched_screens() {
    lumina_ui::reset_build_ids();
    let mut proj = crate::workspace::sample_project();
    proj.screens[0].width = 390.0;
    proj.screens[0].height = 844.0;
    let project = Signal::new(proj);
    let active_screen = Signal::new(0);
    let selection = Signal::new(HashSet::new());
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let inspector = InspectorState::new(project.clone(), active_screen, selection, undo, toasts);

    let root = View::new()
        .style(Style::new().width(300.0).height(1000.0))
        .child(inspector.build());
    let mut tree = ViewTree::new(root).expect("screen inspector view");
    tree.compute_layout_with_text(300.0, 1000.0, &mut FlatMeasurer)
        .expect("layout");

    let (_, btn) = tree
        .view_by_key("inspector-apply-size-all-screens")
        .expect("Apply size to all screens button should show when screens differ");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    let synced = project.get_untracked();
    for s in &synced.screens {
        assert_eq!(
            (s.width, s.height),
            (390.0, 844.0),
            "screen '{}' should match Mobile size",
            s.name
        );
    }

    // Once all screens share the same size, the button hides cleanly.
    let rebuilt = View::new()
        .style(Style::new().width(300.0).height(1000.0))
        .child(inspector.build());
    let tree_after = ViewTree::new(rebuilt).expect("rebuilt inspector view");
    assert!(
        tree_after
            .find_view_by_key("inspector-apply-size-all-screens")
            .is_none(),
        "button should hide once every screen has the same dimensions"
    );
}

#[test]
fn events_section_allows_editing_handler_name_and_removing_binding() {
    let btn = WidgetNode::new(Widget::Button {
        text: "Go".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    })
    .with_event("on_click", "old_action");

    let inspecting = Inspecting::new(btn.widget.clone());
    inspecting.project.update(|p| {
        p.screens[0].root.children[0].events = btn.events.clone();
    });

    let root = View::new()
        .style(Style::new().width(320.0).height(4000.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("view");
    tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
        .expect("layout");
    let in_inert_drawer = |t: &ViewTree, mut id: lumina::ViewId| -> bool {
        while let Some(up) = t.find_parent(id) {
            if t.get_style(up).is_some_and(|s| s.inert) {
                return true;
            }
            id = up;
        }
        false
    };
    let mut fields = Vec::new();
    let mut remove_btn = None;
    tree.for_each_view(|v| {
        if in_inert_drawer(&tree, v.id()) {
            return;
        }
        if v.a11y().role == Role::TextField
            && let Some(bounds) = tree.get_bounds(v.id())
        {
            fields.push(bounds);
        } else if v.a11y().role == Role::Button
            && v.a11y().label.as_deref() == Some("Remove on_click")
        {
            remove_btn = tree.get_bounds(v.id());
        }
    });
    fields.sort_by(|a, b| a.y.total_cmp(&b.y));
    assert_eq!(fields.len(), 4, "expected Name, Text, Icon, Handler fields");

    // Focus Handler field (index 3) and replace "old_action" -> "save_item"
    let field = fields[3];
    let mut ctx = InteractionContext::new();
    let press = PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
    tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
    tree.handle_ime_event(
        &ctx,
        ImeEvent::ReplaceRange {
            range: (0, "old_action".len()),
            text: "save_item".to_string(),
        },
    );
    let ev = inspecting.project.get_untracked().screens[0].root.children[0]
        .events
        .get("on_click")
        .cloned();
    assert_eq!(ev, Some(EventAction::handler("save_item")));

    // Clicking × removes the binding
    let rb = remove_btn.expect("remove button");
    let click = PointerEvent::new(rb.x + rb.width / 2.0, rb.y + rb.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .events
            .is_empty(),
        "clicking × should remove the event binding"
    );
}

#[test]
fn style_sections_filter_by_widget_and_auto_expand_overrides() {
    // VStack (non-text container) with padding override:
    // - Alignment is present, Text is hidden, Spacing starts expanded.
    let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
    inspecting.project.update(|p| {
        p.screens[0].root.children[0].style.padding = Some(Edges::Uniform(12.0));
    });
    let root = View::new()
        .style(Style::new().width(300.0).height(1600.0))
        .child(inspecting.inspector.build());
    let tree = ViewTree::new(root).expect("vstack inspector");

    let mut disclosure_labels = Vec::new();
    tree.for_each_view(|v| {
        if v.a11y().role == Role::DisclosureTriangle
            && let Some(lbl) = v.a11y().label.as_deref()
        {
            disclosure_labels.push(lbl.to_string());
        }
    });
    assert!(disclosure_labels.iter().any(|l| l == "Alignment"));
    assert!(!disclosure_labels.iter().any(|l| l == "Text"));
    assert!(
        inspecting
            .inspector
            .expanded_style_sections
            .get_untracked()
            .contains("Spacing"),
        "Spacing should auto-expand when padding is overridden"
    );
    assert!(
        !inspecting
            .inspector
            .expanded_style_sections
            .get_untracked()
            .contains("Visual"),
        "Visual should stay collapsed when unset"
    );

    // Leaf Label without overrides: Text is present, Alignment is hidden.
    let leaf = Inspecting::new(Widget::Label { text: "Hi".into() });
    let root = View::new()
        .style(Style::new().width(300.0).height(1600.0))
        .child(leaf.inspector.build());
    let tree = ViewTree::new(root).expect("label inspector");
    let mut leaf_disclosures = Vec::new();
    tree.for_each_view(|v| {
        if v.a11y().role == Role::DisclosureTriangle
            && let Some(lbl) = v.a11y().label.as_deref()
        {
            leaf_disclosures.push(lbl.to_string());
        }
    });
    assert!(leaf_disclosures.iter().any(|l| l == "Text"));
    assert!(!leaf_disclosures.iter().any(|l| l == "Alignment"));
}

#[test]
fn individual_edges_checkbox_works_from_zero() {
    let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
    // Prime initial build (auto-expands overridden sections), then expand Spacing.
    let _ = inspecting.inspector.build();
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Spacing");
    });
    let root = View::new()
        .style(Style::new().width(300.0).height(1600.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("spacing view");
    tree.compute_layout_with_text(300.0, 1600.0, &mut FlatMeasurer)
        .expect("layout");

    // First "Per Side" checkbox belongs to Padding (currently None / 0).
    let mut checkbox_bounds = None;
    tree.for_each_view(|v| {
        if checkbox_bounds.is_none()
            && v.a11y().role == Role::Checkbox
            && v.a11y().label.as_deref() == Some("Per Side")
        {
            checkbox_bounds = tree.get_bounds(v.id());
        }
    });
    let cb = checkbox_bounds.expect("Padding Per Side checkbox");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    let padding = inspecting.project.get_untracked().screens[0].root.children[0]
        .style
        .padding
        .clone();
    assert_eq!(
        padding,
        Some(Edges::Individual {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        }),
        "checking Individual at 0 must open Individual mode instead of snapping back to None"
    );
}

#[test]
fn dimension_editor_hides_numeric_input_when_default_or_auto() {
    let inspecting = Inspecting::new(Widget::VStack { gap: Some(8.0) });
    // Prime cache and expand Dimensions (all 6 dimensions are Default = None)
    let _ = inspecting.inspector.build();
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Dimensions");
    });

    let count_text_fields = || {
        let root = View::new()
            .style(Style::new().width(300.0).height(1600.0))
            .child(inspecting.inspector.build());
        let tree = ViewTree::new(root).expect("dims view");
        let mut n = 0usize;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField {
                let mut cur = v.id();
                while let Some(up) = tree.find_parent(cur) {
                    if tree.get_style(up).is_some_and(|s| s.inert) {
                        return;
                    }
                    cur = up;
                }
                n += 1;
            }
        });
        n
    };

    // Name + Gap = 2 text fields (0 numeric dimension inputs while all are Default).
    assert_eq!(count_text_fields(), 2);

    // Setting Width to Px adds exactly 1 numeric input.
    inspecting.project.update(|p| {
        p.screens[0].root.children[0].style.width = Some(Dimension::Px(240.0));
    });
    assert_eq!(count_text_fields(), 3);
}

#[test]
fn optional_properties_starting_as_none_can_be_set_and_cleared() {
    let inspecting = Inspecting::new(Widget::Panel { glass: None });
    let root = View::new()
        .style(Style::new().width(300.0).height(800.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("panel view");
    tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
        .expect("layout");

    let mut set_btn = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Set") {
            set_btn = tree.get_bounds(v.id());
        }
    });
    let b = set_btn.expect("Set button for Panel.glass");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + b.width / 2.0, b.y + b.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert_eq!(inspecting.widget(), Widget::Panel { glass: Some(12.0) });

    // Rebuild and click × to clear back to None
    let root = View::new()
        .style(Style::new().width(300.0).height(800.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("panel set view");
    tree.compute_layout_with_text(300.0, 800.0, &mut FlatMeasurer)
        .expect("layout");
    let mut clear_btn = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Clear Glass Blur") {
            clear_btn = tree.get_bounds(v.id());
        }
    });
    let cb = clear_btn.expect("× reset button for Panel.glass");
    let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert_eq!(inspecting.widget(), Widget::Panel { glass: None });
}

#[test]
fn select_options_and_table_columns_can_be_added_in_inspector() {
    // Select: click "Add Option"
    let sel = Inspecting::new(Widget::Select {
        options: vec!["Admin".into()],
        selected: Some(0),
        placeholder: String::new(),
    });
    let root = View::new()
        .style(Style::new().width(300.0).height(1200.0))
        .child(sel.inspector.build());
    let mut tree = ViewTree::new(root).expect("select view");
    tree.compute_layout_with_text(300.0, 1200.0, &mut FlatMeasurer)
        .expect("layout");
    let mut add_opt = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Add Option") {
            add_opt = tree.get_bounds(v.id());
        }
    });
    let b = add_opt.expect("Add Option button");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + b.width / 2.0, b.y + b.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert_eq!(
        sel.widget(),
        Widget::Select {
            options: vec!["Admin".into(), "Option 2".into()],
            selected: Some(0),
            placeholder: String::new(),
        }
    );

    // Table: click "Add Column"
    let tbl = Inspecting::new(table(4));
    let root = View::new()
        .style(Style::new().width(300.0).height(1200.0))
        .child(tbl.inspector.build());
    let mut tree = ViewTree::new(root).expect("table view");
    tree.compute_layout_with_text(300.0, 1200.0, &mut FlatMeasurer)
        .expect("layout");
    let mut add_col = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some("Add Column") {
            add_col = tree.get_bounds(v.id());
        }
    });
    let cb = add_col.expect("Add Column button");
    let click = PointerEvent::new(cb.x + cb.width / 2.0, cb.y + cb.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert_eq!(
        tbl.widget(),
        Widget::Table {
            columns: vec![TableColumnDef::new("Column 1", 120.0)],
            row_count: 4,
            striped: false,
        }
    );
}

#[test]
fn multi_selection_inspector_supports_hide_lock_wrap_and_delete() {
    lumina_ui::reset_build_ids();
    let a = WidgetNode::new(Widget::Label { text: "A".into() });
    let b = WidgetNode::new(Widget::Label { text: "B".into() });
    let id_a = a.id.0.clone();
    let id_b = b.id.0.clone();
    let mut project = Project::new("Test");
    project.screens[0].root.children.push(a);
    project.screens[0].root.children.push(b);

    let project = Signal::new(project);
    let selection = Signal::new(HashSet::from([id_a.clone(), id_b.clone()]));
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let toasts = ToastHost::new();
    let inspector = InspectorState::new(
        project.clone(),
        Signal::new(0),
        selection.clone(),
        undo,
        toasts,
    );

    let click_button = |label_name: &str| {
        let root = View::new()
            .style(Style::new().width(300.0).height(1000.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("multi view");
        tree.compute_layout_with_text(300.0, 1000.0, &mut FlatMeasurer)
            .expect("layout");
        let mut rect = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some(label_name) {
                rect = tree.get_bounds(v.id());
            }
        });
        let r = rect.unwrap_or_else(|| panic!("missing button '{label_name}'"));
        let mut ctx = InteractionContext::new();
        let p = PointerEvent::new(r.x + r.width / 2.0, r.y + r.height / 2.0);
        tree.handle_pointer_event(&mut ctx, p, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, p, PointerEventKind::Up);
    };

    // Hide All -> both hidden; button flips to Show All
    click_button("Hide All");
    let root_after = project.get_untracked().screens[0].root.clone();
    assert!(root_after.find_node(&id_a).unwrap().hidden);
    assert!(root_after.find_node(&id_b).unwrap().hidden);

    // Lock All -> both locked
    click_button("Lock All");
    let root_after = project.get_untracked().screens[0].root.clone();
    assert!(root_after.find_node(&id_a).unwrap().locked);
    assert!(root_after.find_node(&id_b).unwrap().locked);

    // Wrap in HStack -> both wrapped in one HStack and wrapper becomes selection
    click_button("HStack");
    let root_after = project.get_untracked().screens[0].root.clone();
    assert_eq!(root_after.children.len(), 1);
    assert!(matches!(
        root_after.children[0].widget,
        Widget::HStack { .. }
    ));
    assert_eq!(root_after.children[0].children.len(), 2);
    assert_eq!(selection.get_untracked().len(), 1);
}

#[test]
fn top_level_inspector_sections_use_disclosure_groups_and_collapse() {
    let inspecting = Inspecting::new(Widget::Button {
        text: "Go".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(2000.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("inspector view");
    tree.compute_layout_with_text(320.0, 2000.0, &mut FlatMeasurer)
        .expect("layout");

    let mut props_header = None;
    let mut disclosure_labels = Vec::new();
    tree.for_each_view(|v| {
        if v.a11y().role == Role::DisclosureTriangle
            && let Some(lbl) = v.a11y().label.as_deref()
        {
            disclosure_labels.push((lbl.to_string(), v.a11y().expanded));
            if lbl == "Properties" {
                props_header = tree.get_bounds(v.id());
            }
        }
    });
    assert!(
        disclosure_labels
            .iter()
            .any(|(l, exp)| l == "Properties" && *exp == Some(true)),
        "Properties should be an expanded disclosure group, got {disclosure_labels:?}"
    );
    assert!(
        disclosure_labels
            .iter()
            .any(|(l, exp)| l == "Events" && *exp == Some(false)),
        "Events should start collapsed when empty, got {disclosure_labels:?}"
    );

    let b = props_header.expect("Properties header bounds");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + 12.0, b.y + b.height / 2.0);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    assert!(
        !inspecting.inspector.sec_properties.get_untracked(),
        "clicking Properties disclosure header should collapse it"
    );
}

#[test]
fn inspector_scrollbar_sits_flush_at_panel_edge_without_overlapping_inputs() {
    use lumina_ui::theme::{FrostedTheme, ThemeContext, VistaTheme};

    struct ThemeReset;
    impl Drop for ThemeReset {
        fn drop(&mut self) {
            ThemeContext::set_current(ThemeContext::system());
        }
    }
    let _guard = ThemeReset;

    // 1. Overlay theme (auto_hide: true): scrollbar floats flush at the panel edge
    //    and inputs use the full padded panel width with no phantom right gutter.
    let frosted = FrostedTheme::new();
    ThemeContext::set_current(ThemeContext::new(frosted.clone(), frosted));
    let inspecting_overlay = Inspecting::new(Widget::Label { text: "73%".into() });
    let _ = inspecting_overlay.inspector.build();
    inspecting_overlay
        .inspector
        .scroll
        .scroll_signal()
        .update(|s| {
            s.set_vertical_bounds(1200.0, 400.0);
        });
    inspecting_overlay
        .inspector
        .scroll
        .scrollbar_signal()
        .update(|b| {
            b.opacity = 1.0;
        });

    let root_overlay = View::new()
        .style(Style::new().width(280.0).height(400.0))
        .child(inspecting_overlay.inspector.build());
    let mut tree_overlay = ViewTree::new(root_overlay).expect("inspector view");
    tree_overlay
        .compute_layout_with_text(280.0, 400.0, &mut FlatMeasurer)
        .expect("layout");

    let (_, overlay_bar) = tree_overlay
        .view_by_key("inspector-scrollbar")
        .expect("inspector scrollbar");
    assert!(
        (overlay_bar.x + overlay_bar.width - 280.0).abs() <= 2.0,
        "overlay scrollbar right ({}) should sit flush against the 280px panel edge",
        overlay_bar.x + overlay_bar.width
    );

    let mut overlay_field_right = 0.0_f32;
    let mut overlay_fields = 0usize;
    tree_overlay.for_each_view(|v| {
        if v.a11y().role == Role::TextField
            && let Some(bounds) = tree_overlay.get_bounds(v.id())
        {
            overlay_fields += 1;
            overlay_field_right = overlay_field_right.max(bounds.x + bounds.width);
            assert!(
                bounds.x + bounds.width <= 280.0,
                "text field right ({}) must stay inside 280px panel",
                bounds.x + bounds.width
            );
        }
    });
    assert!(overlay_fields >= 2, "expected Name and Text fields");

    // 2. Persistent-scrollbar theme (Vista, auto_hide: false): Auto reserves a
    //    dedicated trailing rail so text fields never overlap the visible bar.
    let vista = VistaTheme::new();
    ThemeContext::set_current(ThemeContext::new(vista.clone(), vista));
    let inspecting_classic = Inspecting::new(Widget::Label { text: "73%".into() });
    let _ = inspecting_classic.inspector.build();
    inspecting_classic
        .inspector
        .scroll
        .scroll_signal()
        .update(|s| {
            s.set_vertical_bounds(1200.0, 400.0);
        });
    inspecting_classic
        .inspector
        .scroll
        .scrollbar_signal()
        .update(|b| {
            b.opacity = 1.0;
        });

    let root_classic = View::new()
        .style(Style::new().width(280.0).height(400.0))
        .child(inspecting_classic.inspector.build());
    let mut tree_classic = ViewTree::new(root_classic).expect("inspector view");
    tree_classic
        .compute_layout_with_text(280.0, 400.0, &mut FlatMeasurer)
        .expect("layout");

    let (_, classic_bar) = tree_classic
        .view_by_key("inspector-scrollbar")
        .expect("inspector scrollbar");
    assert!(
        (classic_bar.x + classic_bar.width - 280.0).abs() <= 2.0,
        "classic scrollbar right ({}) should sit flush against the 280px panel edge",
        classic_bar.x + classic_bar.width
    );

    let mut classic_fields = 0usize;
    let mut classic_field_right = 0.0_f32;
    tree_classic.for_each_view(|v| {
        if v.a11y().role == Role::TextField
            && let Some(bounds) = tree_classic.get_bounds(v.id())
        {
            classic_fields += 1;
            classic_field_right = classic_field_right.max(bounds.x + bounds.width);
            assert!(
                bounds.x + bounds.width <= classic_bar.x + 0.5,
                "classic text field right ({}) must not overlap scrollbar left ({})",
                bounds.x + bounds.width,
                classic_bar.x
            );
        }
    });
    assert!(classic_fields >= 2, "expected Name and Text fields");
    assert!(
        overlay_field_right > classic_field_right + 8.0,
        "overlay theme should reclaim scrollbar rail width vs classic theme ({overlay_field_right} vs {classic_field_right})"
    );
}

#[test]
fn tooltip_and_validation_sections_render_and_preview_cleanly() {
    let inspecting = Inspecting::new(Widget::TextInput {
        placeholder: "you@example.com".into(),
        value: String::new(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    });
    let node_id = inspecting.id.clone();
    inspecting.project.update(|proj| {
        if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
            node.tooltip = Some(TooltipConfig {
                text: "Work email".into(),
                shortcut: Some("\u{2318}E".into()),
                placement: TooltipPlacement::Below,
            });
            node.validation = vec![
                ValidationRule::new(ValidationType::Required, "Email required"),
                ValidationRule::new(ValidationType::Email, "Invalid email"),
            ];
        }
    });
    inspecting.inspector.sec_tooltip.set(true);
    inspecting.inspector.sec_validation.set(true);

    let root = View::new()
        .style(Style::new().width(320.0).height(2400.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("inspector view");
    tree.compute_layout_with_text(320.0, 2400.0, &mut FlatMeasurer)
        .expect("layout");

    let mut labels = Vec::new();
    tree.for_each_view(|v| {
        if v.a11y().role == Role::DisclosureTriangle
            && let Some(lbl) = v.a11y().label.as_deref()
        {
            labels.push(lbl.to_string());
        }
    });
    assert!(
        labels.iter().any(|l| l == "Tooltip"),
        "missing Tooltip section: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "Validation"),
        "missing Validation section: {labels:?}"
    );
    assert!(
        tree.view_by_key("inspector-tooltip-preview").is_some(),
        "tooltip inline preview should render when tooltip text is non-empty"
    );
    assert!(
        tree.view_by_key("inspector-validation-error-preview")
            .is_some(),
        "error preview toggle should render when validation rules exist"
    );
}

#[test]
fn reactions_and_shortcuts_render_in_event_and_project_inspectors() {
    let inspecting = Inspecting::new(Widget::Button {
        text: "Delete".into(),
        variant: ButtonVariant::Danger,
        icon: None,
    });
    let node_id = inspecting.id.clone();
    inspecting.project.update(|proj| {
        if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
            node.events
                .insert("on_click".into(), EventAction::handler("DeleteItem"));
        }
        proj.toast_reactions
            .insert("DeleteItem".into(), ToastReaction::new("Item deleted"));
        proj.confirmation_guards.insert(
            "DeleteItem".into(),
            ConfirmationGuard::new("Delete Item", "This cannot be undone."),
        );
        proj.keyboard_shortcuts.push(KeyboardShortcut::new(
            "Delete",
            vec![crate::description::ShortcutModifier::Cmd],
            "DeleteItem",
        ));
    });
    inspecting.inspector.sec_events.set(true);

    // Single-selection Event inspector with inline toast + guard previews + shortcut recorder
    let root = View::new()
        .style(Style::new().width(320.0).height(2600.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("event inspector view");
    tree.compute_layout_with_text(320.0, 2600.0, &mut FlatMeasurer)
        .expect("layout");
    assert!(
        tree.view_by_key("inspector-shortcut-record-on_click")
            .is_some(),
        "shortcut recorder button should render"
    );
    assert!(
        tree.view_by_key("inspector-toast-preview-on_click")
            .is_some(),
        "inline toast preview should render"
    );
    assert!(
        tree.view_by_key("inspector-guard-preview-on_click")
            .is_some(),
        "inline guard dialog preview should render"
    );

    // Recording a shortcut commits to project and auto-populates tooltip hint when present
    inspecting.project.update(|proj| {
        if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
            node.tooltip = Some(TooltipConfig {
                text: "Delete this item".into(),
                shortcut: None,
                placement: TooltipPlacement::Above,
            });
        }
    });
    inspecting
        .inspector
        .recording_shortcut
        .set(Some(ShortcutRecordTarget::ForEvent {
            event: "DeleteItem".into(),
            node_id: Some(node_id.clone()),
        }));
    let claimed = inspecting.inspector.commit_recorded_shortcut(
        lumina::Key::Backspace,
        lumina::Modifiers {
            meta: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            shift: false,
            alt: false,
        },
    );
    assert!(claimed);
    assert!(
        inspecting
            .inspector
            .recording_shortcut
            .get_untracked()
            .is_none()
    );
    let proj_after = inspecting.project.get_untracked();
    assert_eq!(proj_after.keyboard_shortcuts[0].key, "Backspace");
    assert!(
        proj_after.screens[0]
            .root
            .find_node(&node_id)
            .and_then(|n| n.tooltip.as_ref())
            .and_then(|t| t.shortcut.as_ref())
            .is_some(),
        "recording a shortcut should auto-populate unset tooltip shortcut hint"
    );

    // Project-level Screen inspector (no selection) shows all three overview sections
    inspecting.inspector.selection.set(HashSet::new());
    inspecting.inspector.sec_toast_reactions.set(true);
    inspecting.inspector.sec_confirmation_guards.set(true);
    inspecting.inspector.sec_keyboard_shortcuts.set(true);
    let proj_root = View::new()
        .style(Style::new().width(320.0).height(2600.0))
        .child(inspecting.inspector.build());
    let mut proj_tree = ViewTree::new(proj_root).expect("project inspector view");
    proj_tree
        .compute_layout_with_text(320.0, 2600.0, &mut FlatMeasurer)
        .expect("layout");
    let mut sections = Vec::new();
    proj_tree.for_each_view(|v| {
        if v.a11y().role == Role::DisclosureTriangle
            && let Some(lbl) = v.a11y().label.as_deref()
        {
            sections.push(lbl.to_string());
        }
    });
    assert!(
        sections.iter().any(|s| s.starts_with("Toast Reactions")),
        "missing Toast Reactions section: {sections:?}"
    );
    assert!(
        sections
            .iter()
            .any(|s| s.starts_with("Confirmation Guards")),
        "missing Confirmation Guards section: {sections:?}"
    );
    assert!(
        sections.iter().any(|s| s.starts_with("Keyboard Shortcuts")),
        "missing Keyboard Shortcuts section: {sections:?}"
    );
}

#[test]
fn event_remove_and_shortcut_clear_buttons_have_distinct_keys_and_hover() {
    lumina_ui::reset_build_ids();
    let inspecting = Inspecting::new(Widget::Button {
        text: "Action".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let node_id = inspecting.id.clone();
    inspecting.project.update(|proj| {
        if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
            node.events
                .insert("on_click".into(), EventAction::handler("Action"));
        }
        proj.keyboard_shortcuts.push(KeyboardShortcut::new(
            "n",
            vec![crate::description::ShortcutModifier::Cmd],
            "Action",
        ));
    });
    inspecting.inspector.sec_events.set(true);

    let root = View::new()
        .style(Style::new().width(320.0).height(1200.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("event inspector view");
    tree.compute_layout_with_text(320.0, 1200.0, &mut FlatMeasurer)
        .expect("layout");

    let mut remove_btn = None;
    let mut clear_btn = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Button {
            match v.a11y().label.as_deref() {
                Some("Remove on_click") => {
                    remove_btn = Some((v.id(), v.get_key().expect("keyed").to_string()));
                }
                Some("Clear shortcut") => {
                    clear_btn = Some((v.id(), v.get_key().expect("keyed").to_string()));
                }
                _ => {}
            }
        }
    });
    let (remove_id, remove_key) = remove_btn.expect("Remove on_click button");
    let (clear_id, clear_key) = clear_btn.expect("Clear shortcut button");
    assert_ne!(
        remove_key, clear_key,
        "the two × buttons must not share a key"
    );

    let rb = tree.get_bounds(remove_id).expect("remove bounds");
    let _cb = tree.get_bounds(clear_id).expect("clear bounds");
    let mut ctx = InteractionContext::new();
    let rx = rb.x + rb.width * 0.5;
    let ry = rb.y + rb.height * 0.5;
    tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Move);
    assert!(
        ctx.is_hovered(&remove_key),
        "Remove on_click should be hovered"
    );
    assert!(
        !ctx.is_hovered(&clear_key),
        "Clear shortcut must not steal hover from Remove on_click"
    );

    tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, PointerEvent::new(rx, ry), PointerEventKind::Up);
    let proj = inspecting.project.get_untracked();
    assert!(
        proj.screens[0]
            .root
            .find_node(&node_id)
            .unwrap()
            .events
            .is_empty(),
        "clicking Remove on_click must remove the event binding"
    );
    assert_eq!(
        proj.keyboard_shortcuts.len(),
        1,
        "clicking Remove on_click must not clear the shortcut"
    );
}

#[test]
fn inspector_states_section_header_add_rename_and_layout() {
    let mut proj = Project::new("InspStates");
    let card = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Order Card")
        .with_child(WidgetNode::new(Widget::Label {
            text: "Orders".into(),
        }));
    let card_id = card.id.0.clone();
    proj.screens[0].root.children.push(card);

    let project = Signal::new(proj);
    let active_screen = Signal::new(0);
    let selection = Signal::new(HashSet::from([card_id.clone()]));
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let active_states = Signal::new(BTreeMap::new());
    let insp = InspectorState::new(
        project.clone(),
        active_screen,
        selection.clone(),
        undo,
        ToastHost::new(),
    )
    .with_active_states(active_states.clone());

    // Invalid state name rejected, valid name accepted and activates new state.
    assert!(insp.add_node_state(&card_id, "default").is_err());
    assert!(insp.add_node_state(&card_id, "loading").is_ok());
    assert_eq!(
        active_states
            .get_untracked()
            .get(&card_id)
            .map(String::as_str),
        Some("loading")
    );

    // Inspector build shows the state-specific header and state rows cleanly.
    let mut tree = ViewTree::new(insp.build()).expect("inspector states tree");
    tree.compute_layout(300.0, 800.0).expect("inspector layout");
    assert!(
        tree.find_view_by_key("inspector-state-row-default")
            .is_some()
    );
    assert!(
        tree.find_view_by_key("inspector-state-row-loading")
            .is_some()
    );
    assert!(tree.find_view_by_key("inspector-add-state-btn").is_some());
    let row_bounds = tree
        .get_bounds(
            tree.find_view_by_key("inspector-state-row-loading")
                .unwrap(),
        )
        .expect("loading row bounds");
    assert!(
        row_bounds.width > 40.0 && row_bounds.height >= 20.0,
        "unexpected state row bounds: {row_bounds:?}"
    );

    // Rename and remove work cleanly.
    assert!(insp.rename_node_state(&card_id, "loading", "empty").is_ok());
    assert_eq!(
        active_states
            .get_untracked()
            .get(&card_id)
            .map(String::as_str),
        Some("empty")
    );
    insp.remove_node_state(&card_id, "empty");
    assert!(active_states.get_untracked().is_empty());
    assert!(selection.get_untracked().contains(&card_id));
}

#[test]
fn style_slider_rows_accept_large_values_full_radius_and_explicit_zero() {
    let inspecting = Inspecting::new(Widget::Panel { glass: None });
    let _ = inspecting.inspector.build();
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Flex");
        s.insert("Visual");
    });

    // Helper: find the TextField sharing the same row as a keyed slider and type `text`.
    let type_next_to_slider = |slider_key: &str, text: &str| {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let slider_id = tree.find_view_by_key(slider_key).expect("slider key");
        let sb = tree.get_bounds(slider_id).expect("slider bounds");
        let mut target = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(b) = tree.get_bounds(v.id())
                && (b.y + b.height * 0.5 - (sb.y + sb.height * 0.5)).abs() < 12.0
                && b.x > sb.x
            {
                target = Some(b);
            }
        });
        let field = target.expect("paired number input");
        assert!(
            field.x >= sb.x + sb.width - 0.5,
            "slider and number input must not overlap"
        );
        let mut ctx = InteractionContext::new();
        let press = PointerEvent::new(field.x + field.width * 0.5, field.y + field.height * 0.5);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
        tree.handle_ime_event(
            &ctx,
            ImeEvent::ReplaceRange {
                range: (0, usize::MAX),
                text: text.to_string(),
            },
        );
    };

    // Corner radius past the slider's 64px soft track persists unclamped.
    type_next_to_slider("style-corner-radius", "200");
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .corner_radius,
        Some(200.0)
    );
    // Rebuilding the inspector keeps the large value intact.
    let _ = inspecting.inspector.build();
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .corner_radius,
        Some(200.0)
    );

    // Border width and Flex Grow past their 10px/10x soft tracks persist unclamped.
    type_next_to_slider("style-border-width", "24");
    type_next_to_slider("style-flex-grow", "12");
    let style = inspecting.project.get_untracked().screens[0].root.children[0]
        .style
        .clone();
    assert_eq!(style.border_width, Some(Edges::Uniform(24.0)));
    assert_eq!(style.flex_grow, Some(12.0));

    // Clicking the Full button sets Radius::Full (9999.0) and exports Radius::Full.
    let click_button = |key_or_label: &str, by_key: bool| {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let bounds = if by_key {
            let id = tree.find_view_by_key(key_or_label).expect("button by key");
            tree.get_bounds(id).expect("button bounds")
        } else {
            let mut found = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::Button && v.a11y().label.as_deref() == Some(key_or_label)
                {
                    found = tree.get_bounds(v.id());
                }
            });
            found.expect("button by label")
        };
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(
            bounds.x + bounds.width * 0.5,
            bounds.y + bounds.height * 0.5,
        );
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    };

    let full_radius = Radius::Full.resolve(&lumina::RadiusScale::default());
    click_button("style-corner-radius-full", true);
    let proj_full = inspecting.project.get_untracked();
    assert_eq!(
        proj_full.screens[0].root.children[0].style.corner_radius,
        Some(full_radius)
    );
    let exported = crate::export::generate(&proj_full).expect("export");
    assert!(
        exported.ui_rs.contains("Radius::Full"),
        "Full corner radius must emit Radius::Full"
    );

    // Full button and Clear Corner Radius button sit cleanly side by side without overlap.
    {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let full_b = tree
            .get_bounds(tree.find_view_by_key("style-corner-radius-full").unwrap())
            .expect("full bounds");
        let mut clear_b = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::Button
                && v.a11y().label.as_deref() == Some("Clear Corner Radius")
            {
                clear_b = tree.get_bounds(v.id());
            }
        });
        let clear_b = clear_b.expect("Clear Corner Radius button");
        assert!(
            clear_b.x >= full_b.x + full_b.width - 0.5,
            "Full ({full_b:?}) and Clear ({clear_b:?}) must not overlap"
        );
    }

    // Explicitly typing 0 stores Some(0.0) (sharp corners), distinct from None.
    type_next_to_slider("style-corner-radius", "0");
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .corner_radius,
        Some(0.0)
    );

    // Clicking Clear Corner Radius resets back to None (theme default).
    click_button("Clear Corner Radius", false);
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .corner_radius,
        None
    );
    assert_eq!(validate(&inspecting.project.get_untracked()), Ok(()));
}

#[test]
fn inspector_breakpoint_scope_edits_responsive_overrides_without_touching_base() {
    let inspecting = Inspecting::new(Widget::HStack { gap: Some(16.0) });

    // Prime the inspector cache for this node, then switch breakpoint scope to Compact
    // and expand Visual so the Full corner radius button is visible.
    let _ = inspecting.inspector.build();
    inspecting
        .inspector
        .active_breakpoint_scope
        .set(Some(ResponsiveSizeClass::Compact));
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Visual");
    });

    let click_key = |key: &str| {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let vid = tree.find_view_by_key(key).expect(key);
        let b = tree.get_bounds(vid).expect("bounds");
        let cx = b.x + b.width * 0.5;
        let cy = b.y + b.height * 0.5;
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(cx, cy);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    };

    click_key("inspector-bp-dir-1");
    click_key("inspector-bp-vis-2");
    click_key("style-corner-radius-full");

    let proj = inspecting.project.get_untracked();
    let node = &proj.screens[0].root.children[0];
    // Base properties remain completely untouched
    assert_eq!(node.widget, Widget::HStack { gap: Some(16.0) });
    assert!(!node.hidden);
    assert_eq!(node.style.corner_radius, None);

    // Compact override holds all three edits
    let ov = node
        .responsive_override(ResponsiveSizeClass::Compact)
        .expect("compact override");
    assert_eq!(ov.direction, Some(StackDirection::Vertical));
    assert_eq!(ov.hidden, Some(true));
    assert!(ov.style.corner_radius.is_some());

    // Clear removes the entire Compact override cleanly
    click_key("inspector-bp-clear-override");
    let proj_after = inspecting.project.get_untracked();
    let node_after = &proj_after.screens[0].root.children[0];
    assert!(!node_after.has_responsive_overrides());
}

#[test]
fn inspector_per_edge_border_editor_toggles_and_updates_individual_edges() {
    let inspecting = Inspecting::new(Widget::Panel { glass: None });
    inspecting.project.update(|p| {
        let s = &mut p.screens[0].root.children[0].style;
        s.border_width = Some(Edges::Uniform(1.0));
        s.border_color = Some(BorderColors::Uniform(ColorValue::hex("#3B82F6")));
    });
    let _ = inspecting.inspector.build();
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Visual");
    });

    let click_key = |key: &str| {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let vid = tree.find_view_by_key(key).expect(key);
        let b = tree.get_bounds(vid).expect("bounds");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
    };

    // Switch to Per Edge mode — uniform 1px becomes Individual { 1, 1, 1, 1 }.
    click_key("style-border-mode-bar-1");
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .border_width,
        Some(Edges::Individual {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 1.0,
        })
    );

    // Edit Left border width to 5px via the Left number input.
    {
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        let left_id = tree
            .find_view_by_key("style-border-left-w")
            .expect("left border number input");
        let lb = tree.get_bounds(left_id).expect("bounds");
        let mut field = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(b) = tree.get_bounds(v.id())
                && b.x >= lb.x - 1.0
                && b.x + b.width <= lb.x + lb.width + 1.0
                && b.y >= lb.y - 1.0
                && b.y + b.height <= lb.y + lb.height + 1.0
            {
                field = Some(b);
            }
        });
        let fb = field.expect("left border text field");
        let mut ctx = InteractionContext::new();
        let click = PointerEvent::new(fb.x + fb.width * 0.5, fb.y + fb.height * 0.5);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        tree.handle_ime_event(
            &ctx,
            ImeEvent::ReplaceRange {
                range: (0, usize::MAX),
                text: "5".to_string(),
            },
        );
    }

    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .border_width,
        Some(Edges::Individual {
            top: 1.0,
            right: 1.0,
            bottom: 1.0,
            left: 5.0,
        })
    );

    // Switching back to All collapses to the prominent edge (5px).
    click_key("style-border-mode-bar-0");
    assert_eq!(
        inspecting.project.get_untracked().screens[0].root.children[0]
            .style
            .border_width,
        Some(Edges::Uniform(5.0))
    );
}

#[test]
fn inspector_color_well_alpha_slider_persists_across_rebuild() {
    use lumina::OverlayResolver;
    use lumina_ui::overlay::StandardResolver;

    let inspecting = Inspecting::new(Widget::VStack { gap: None });
    // First build primes the node cache (which resets expanded sections).
    let _ = inspecting.inspector.build();
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Visual");
    });

    let build_tree = || {
        let root = View::new()
            .style(Style::new().width(360.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(360.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        tree
    };

    // Click the Background color well to open its popover.
    let mut tree = build_tree();
    let well_id = tree
        .find_view_by_key("__style_Background__")
        .expect("Background color well");
    let well_b = tree.get_bounds(well_id).expect("well bounds");
    let mut ctx = InteractionContext::new();
    let well_pt = PointerEvent::new(
        well_b.x + well_b.width * 0.5,
        well_b.y + well_b.height * 0.5,
    );
    tree.handle_pointer_event(&mut ctx, well_pt, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, well_pt, PointerEventKind::Up);

    // Resolve the open popover and find the alpha slider bar.
    let resolver = StandardResolver::new();
    let mut layers = resolver.resolve(&tree, &mut FlatMeasurer, (360.0, 4000.0));
    assert_eq!(layers.len(), 1, "Background swatch opens one popover");
    let mut pop_tree = layers.pop().unwrap().tree;

    let find_alpha_bar = |t: &ViewTree| -> (lumina::ViewId, String) {
        t.view_node_pairs()
            .map(|(id, _)| *id)
            .find_map(|id| {
                let a = t.get_a11y(id)?;
                let lbl = a.label.as_deref()?;
                (a.role == Role::Slider && lbl.starts_with("Opacity:"))
                    .then(|| (id, lbl.to_string()))
            })
            .expect("Opacity slider in color picker popover")
    };

    let (alpha_id, initial_lbl) = find_alpha_bar(&pop_tree);
    assert_eq!(initial_lbl, "Opacity: 100%");

    // Click at 25% along the alpha bar (in window coordinates — pop_tree
    // applies its own RenderTransform offset during hit-testing).
    let alpha_b = pop_tree.get_bounds(alpha_id).expect("alpha bar bounds");
    let origin = pop_tree.transform().map_or((0.0, 0.0), |t| t.offset);
    let click_x = origin.0 + alpha_b.x + alpha_b.width * 0.25;
    let click_y = origin.1 + alpha_b.y + alpha_b.height * 0.5;
    let mut pop_ctx = InteractionContext::new();
    let click = PointerEvent::new(click_x, click_y);
    pop_tree.handle_pointer_event(&mut pop_ctx, click, PointerEventKind::Down);
    pop_tree.handle_pointer_event(&mut pop_ctx, click, PointerEventKind::Up);

    // The document must record an 8-digit #RRGGBBAA hex with ~25% alpha.
    let proj = inspecting.project.get_untracked();
    let bg = proj.screens[0].root.children[0]
        .style
        .background
        .as_ref()
        .expect("background color written");
    assert_eq!(
        bg.0.len(),
        9,
        "translucent color serializes as #RRGGBBAA: {}",
        bg.0
    );
    let parsed = bg.to_color().expect("valid #RRGGBBAA");
    assert!(
        (parsed.alpha() - 0.25).abs() < 0.03,
        "stored alpha should be ~0.25, got {} ({})",
        parsed.alpha(),
        bg.0
    );
    assert_eq!(validate(&proj), Ok(()));

    // Rebuild the inspector (simulating the reactive rebuild after edit)
    // and re-resolve the popover: swatch_state::seed must NOT reset alpha
    // back to 100%.
    let rebuilt = build_tree();
    let layers_after = resolver.resolve(&rebuilt, &mut FlatMeasurer, (360.0, 4000.0));
    assert_eq!(layers_after.len(), 1, "popover stays open after rebuild");
    let (_, after_lbl) = find_alpha_bar(&layers_after[0].tree);
    assert_ne!(
        after_lbl, "Opacity: 100%",
        "alpha must not snap back to 100% on rebuild"
    );
    assert!(
        after_lbl == "Opacity: 25%" || after_lbl == "Opacity: 24%" || after_lbl == "Opacity: 26%",
        "expected ~25% opacity after rebuild, got {after_lbl}"
    );
}

#[test]
fn clicking_breakpoint_scope_auto_expands_responsive_layout_section() {
    let inspecting = Inspecting::new(Widget::HStack { gap: Some(12.0) });
    assert!(
        !inspecting
            .inspector
            .expanded_style_sections
            .get_untracked()
            .contains("Responsive Layout"),
        "Responsive Layout starts collapsed before picking a breakpoint"
    );

    let root = View::new()
        .style(Style::new().width(320.0).height(4000.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("inspector view");
    tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
        .expect("layout");

    // Click the "Compact" segment (index 1 of All | Compact | Regular | Expanded).
    let compact_id = tree
        .find_view_by_key("inspector-bp-scope-1")
        .expect("Compact segment button");
    let b = tree.get_bounds(compact_id).expect("Compact segment bounds");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    assert_eq!(
        inspecting.inspector.active_breakpoint_scope.get_untracked(),
        Some(ResponsiveSizeClass::Compact)
    );
    assert!(
        inspecting
            .inspector
            .expanded_style_sections
            .get_untracked()
            .contains("Responsive Layout"),
        "switching to a breakpoint scope should auto-expand Responsive Layout"
    );
}

#[test]
fn screen_inspector_edit_shell_button_jumps_to_shell_screen() {
    let project = Signal::new(crate::workspace::sample_project());
    let active_screen = Signal::new(0);
    let selection = Signal::new(HashSet::new());
    let undo = Rc::new(RefCell::new(UndoStack::new()));
    let inspector = InspectorState::new(
        project.clone(),
        active_screen.clone(),
        selection.clone(),
        undo,
        ToastHost::new(),
    );

    let root = View::new()
        .style(Style::new().width(320.0).height(4000.0))
        .child(inspector.build());
    let mut tree = ViewTree::new(root).expect("screen inspector view");
    tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
        .expect("layout");

    let edit_id = tree
        .find_view_by_key("inspector-edit-shell-screen")
        .expect("Edit shell button");
    let b = tree.get_bounds(edit_id).expect("Edit shell bounds");
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    assert_eq!(
        active_screen.get_untracked(),
        project
            .get_untracked()
            .shell_screen_index()
            .expect("Taskflow has App Shell"),
        "clicking Edit next to Wrap in shell should switch to the shell screen"
    );
}

#[test]
fn inspector_dropdown_stays_open_across_reactive_rebuild() {
    use lumina_ui::overlay::OverlayRegistration;

    let inspecting = Inspecting::new(Widget::Button {
        text: "Save".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });

    let build_tree = || {
        lumina_ui::reset_build_ids();
        let root = View::new()
            .style(Style::new().width(320.0).height(4000.0))
            .child(inspecting.inspector.build());
        let mut tree = ViewTree::new(root).expect("inspector view");
        tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
            .expect("layout");
        tree
    };

    let mut tree = build_tree();
    // Locate the first ComboBox (Button Variant select) and click it.
    let mut combos = Vec::new();
    tree.for_each_view(|v| {
        if v.a11y().role == Role::ComboBox
            && let Some(bounds) = tree.get_bounds(v.id())
        {
            combos.push((bounds, v.a11y().expanded));
        }
    });
    combos.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
    assert!(
        !combos.is_empty(),
        "Button inspector must contain a Variant select"
    );
    assert_eq!(combos[0].1, Some(false), "dropdown starts closed");

    let b = combos[0].0;
    let mut ctx = InteractionContext::new();
    let click = PointerEvent::new(b.x + b.width * 0.5, b.y + b.height * 0.5);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
    tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);

    // Rebuild the inspector, simulating the reactive rebuild triggered by
    // Select::build's tracked `open.get()` read.
    let rebuilt = build_tree();
    let mut open_dropdowns = 0usize;
    for (_, _, reg, _) in rebuilt.query_user_data::<OverlayRegistration>() {
        if let OverlayRegistration::Dropdown(d) = reg
            && d.visible.get_untracked()
        {
            open_dropdowns += 1;
        }
    }
    assert_eq!(
        open_dropdowns, 1,
        "clicked inspector dropdown must remain open after reactive rebuild"
    );

    let mut expanded_after = Vec::new();
    rebuilt.for_each_view(|v| {
        if v.a11y().role == Role::ComboBox
            && let Some(bounds) = rebuilt.get_bounds(v.id())
        {
            expanded_after.push((bounds.y, v.a11y().expanded));
        }
    });
    expanded_after.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        expanded_after[0].1,
        Some(true),
        "rebuilt ComboBox must report a11y expanded = true"
    );
}

#[test]
fn inspector_text_section_exposes_tracking_monospace_and_tabular_nums() {
    let inspecting = Inspecting::new(Widget::Label {
        text: "Revenue: $12,345.67".into(),
    });
    // Ensure the "Text" style section is expanded.
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Text");
    });

    let root = View::new()
        .style(Style::new().width(320.0).height(4000.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("inspector view");
    tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
        .expect("layout");

    let mut labels = Vec::new();
    let mut checkboxes = Vec::new();
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            labels.push(t.text.clone());
        }
        if v.a11y().role == Role::Checkbox
            && let Some(bounds) = tree.get_bounds(v.id())
        {
            checkboxes.push((v.a11y().label.clone().unwrap_or_default(), bounds));
        }
    });

    assert!(
        labels.iter().any(|t| t == "Letter Spacing (px)"),
        "Text section should render Letter Spacing (px) label: {labels:?}"
    );
    assert!(
        checkboxes
            .iter()
            .any(|(lbl, b)| lbl.contains("Monospace") && b.height > 12.0),
        "Text section should render Monospace checkbox: {checkboxes:?}"
    );
    assert!(
        checkboxes
            .iter()
            .any(|(lbl, b)| lbl.contains("Tabular Numbers") && b.height > 12.0),
        "Text section should render Tabular Numbers checkbox: {checkboxes:?}"
    );
    assert!(
        labels.iter().any(|t| t == "Variable Font Axes"),
        "Text section should render Variable Font Axes header: {labels:?}"
    );
}

#[test]
fn inspector_exposes_spellcheck_and_populated_variable_font_axes_layout() {
    let inspecting = Inspecting::new(Widget::TextInput {
        placeholder: "Write notes".into(),
        value: String::new(),
        spellcheck: true,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    });
    let node_id = inspecting.id.clone();
    inspecting.project.update(|proj| {
        if let Some(node) = proj.screens[0].root.find_node_mut(&node_id) {
            node.style.font_variations = Some(std::collections::BTreeMap::from([
                ("wght".to_string(), 560.0),
                ("wdth".to_string(), 92.0),
            ]));
        }
    });
    inspecting.inspector.expanded_style_sections.update(|s| {
        s.insert("Text");
    });

    let root = View::new()
        .style(Style::new().width(320.0).height(4000.0))
        .child(inspecting.inspector.build());
    let mut tree = ViewTree::new(root).expect("inspector view");
    tree.compute_layout_with_text(320.0, 4000.0, &mut FlatMeasurer)
        .expect("layout");

    let mut labels = Vec::new();
    let mut checkboxes = Vec::new();
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            labels.push(t.text.clone());
        }
        if v.a11y().role == Role::Checkbox
            && let Some(bounds) = tree.get_bounds(v.id())
        {
            checkboxes.push((v.a11y().label.clone().unwrap_or_default(), bounds));
        }
    });

    assert!(
        checkboxes
            .iter()
            .any(|(lbl, b)| lbl == "Spell Check" && b.height > 12.0),
        "TextInput Properties should render Spell Check checkbox: {checkboxes:?}"
    );
    assert!(
        labels.iter().any(|t| t == "Weight") && labels.iter().any(|t| t == "Width"),
        "Populated variable font axes should render plain-language Weight and Width rows: {labels:?}"
    );
}

#[test]
fn inspector_image_shows_animation_controls_for_animated_or_overridden_images() {
    // 1. Default static/empty image hides animation controls so static photos stay uncluttered.
    let static_img = Inspecting::new(Widget::Image {
        source: String::new(),
        fit: None,
        alt: "Photo".into(),
        tint: None,
        corner_radius: None,
        playing: true,
        loop_mode: None,
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(2400.0))
        .child(static_img.inspector.build());
    let mut tree = ViewTree::new(root).expect("static inspector view");
    tree.compute_layout_with_text(320.0, 2400.0, &mut FlatMeasurer)
        .expect("static layout");
    let mut static_labels = Vec::new();
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            static_labels.push(t.text.clone());
        }
    });
    assert!(
        !static_labels.iter().any(|t| t == "Loop Mode"),
        "static image inspector should not show Loop Mode: {static_labels:?}"
    );

    // 2. Overridden / animated image surfaces Playing, Loop Mode, and Repeat Count cleanly.
    let anim_img = Inspecting::new(Widget::Image {
        source: "assets/spinner.gif".into(),
        fit: Some(crate::description::ImageFit::Contain),
        alt: "Spinner".into(),
        tint: Some(ColorValue::hex("#3B82F6")),
        corner_radius: Some(8.0),
        playing: false,
        loop_mode: Some(crate::description::ImageLoopMode::Repeat(3)),
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(2400.0))
        .child(anim_img.inspector.build());
    let mut tree = ViewTree::new(root).expect("animated inspector view");
    tree.compute_layout_with_text(320.0, 2400.0, &mut FlatMeasurer)
        .expect("animated layout");

    let mut anim_labels = Vec::new();
    let mut anim_checkboxes = Vec::new();
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            anim_labels.push(t.text.clone());
        }
        if v.a11y().role == Role::Checkbox
            && let Some(bounds) = tree.get_bounds(v.id())
        {
            anim_checkboxes.push((v.a11y().label.clone().unwrap_or_default(), bounds));
        }
    });
    assert!(
        anim_checkboxes
            .iter()
            .any(|(lbl, b)| lbl.contains("Playing") && b.height > 12.0),
        "animated image inspector should render Playing checkbox: {anim_checkboxes:?}"
    );
    assert!(
        anim_labels.iter().any(|t| t == "Loop Mode"),
        "animated image inspector should render Loop Mode label: {anim_labels:?}"
    );
    assert!(
        anim_labels.iter().any(|t| t == "Repeat Count"),
        "Repeat loop mode should render Repeat Count editor: {anim_labels:?}"
    );

    // 3. Loaded image preview fills the inspector column width so ImageFit::Contain centers cleanly.
    let tmp = std::env::temp_dir().join(format!(
        "lumina_builder_inspector_thumb_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let img_path = tmp.join("square.png");
    std::fs::write(
        &img_path,
        [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();
    let loaded_img = Inspecting::new(Widget::Image {
        source: img_path.to_string_lossy().into_owned(),
        fit: Some(crate::description::ImageFit::Contain),
        alt: "Square".into(),
        tint: None,
        corner_radius: None,
        playing: true,
        loop_mode: None,
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(2400.0))
        .child(loaded_img.inspector.build());
    let mut tree = ViewTree::new(root).expect("loaded image inspector view");
    tree.compute_layout_with_text(320.0, 2400.0, &mut FlatMeasurer)
        .expect("loaded image layout");
    let mut img_bounds = None;
    let mut first_input_bounds = None;
    tree.for_each_view(|v| {
        if v.a11y().role == Role::Image && img_bounds.is_none() {
            img_bounds = tree.get_bounds(v.id());
        }
        if v.a11y().role == Role::TextField && first_input_bounds.is_none() {
            first_input_bounds = tree.get_bounds(v.id());
        }
    });
    let img_b = img_bounds.expect("loaded image preview Role::Image");
    let field_b = first_input_bounds.expect("inspector text field");
    let img_center = img_b.x + img_b.width / 2.0;
    let field_center = field_b.x + field_b.width / 2.0;
    assert!(
        (img_center - field_center).abs() <= 1.0,
        "image preview center ({img_center}) must align with inspector field center ({field_center}); img={img_b:?}, field={field_b:?}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn inspector_visual_section_renders_texture_mask_controls_and_counts_override() {
    use crate::description::{TextureMaskFit, TextureMaskMode, TextureMaskStyle};

    let tmp = std::env::temp_dir().join(format!(
        "lumina_builder_inspector_mask_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let png_path = tmp.join("mask.png");
    std::fs::write(
        &png_path,
        [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();
    let svg_path = tmp.join("vector.svg");
    std::fs::write(&svg_path, b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><circle cx=\"8\" cy=\"8\" r=\"6\"/></svg>").unwrap();

    // 1. style_override_counts counts texture_mask under Visual.
    let style_with_mask = NodeStyle {
        texture_mask: Some(TextureMaskStyle {
            source: png_path.to_string_lossy().into_owned(),
            fit: TextureMaskFit::Contain,
            mode: TextureMaskMode::Luminance,
            offset: [4.0, -2.0],
            invert: true,
            blur_radius: 6.0,
        }),
        ..NodeStyle::default()
    };
    let counts = super::style::style_override_counts(&style_with_mask);
    let visual_count = counts
        .iter()
        .find(|(n, _)| *n == "Visual")
        .map_or(0, |&(_, c)| c);
    assert_eq!(visual_count, 1);

    // 2. Populated Visual section renders Texture Mask controls cleanly with centered preview.
    let h = Inspecting::new(Widget::Panel { glass: None });
    h.project.update(|p| {
        p.screens[0].root.children[0].style = style_with_mask.clone();
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(3000.0))
        .child(h.inspector.build());
    let mut tree = ViewTree::new(root).expect("mask inspector view");
    tree.compute_layout_with_text(320.0, 3000.0, &mut FlatMeasurer)
        .expect("mask inspector layout");

    let mut labels = Vec::new();
    let mut invert_box = None;
    let mut img_bounds = None;
    let mut field_bounds = None;
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            labels.push(t.text.clone());
        }
        if v.a11y().role == Role::Checkbox
            && v.a11y()
                .label
                .as_deref()
                .is_some_and(|l| l.contains("Invert Mask"))
        {
            invert_box = tree.get_bounds(v.id());
        }
        if v.a11y().role == Role::Image && img_bounds.is_none() {
            img_bounds = tree.get_bounds(v.id());
        }
        if v.a11y().role == Role::TextField && field_bounds.is_none() {
            field_bounds = tree.get_bounds(v.id());
        }
    });
    for expected in [
        "Texture Mask",
        "Mask Source",
        "Mask Fit",
        "Mask Mode",
        "Mask Blur",
        "Offset X",
        "Offset Y",
    ] {
        assert!(
            labels.iter().any(|t| t == expected),
            "expected Texture Mask control label '{expected}' in {labels:?}"
        );
    }
    let inv = invert_box.expect("Invert Mask checkbox bounds");
    assert!(
        inv.height > 12.0 && inv.width > 40.0,
        "invert checkbox={inv:?}"
    );
    let img_b = img_bounds.expect("mask thumbnail Role::Image");
    let field_b = field_bounds.expect("inspector text field");
    assert!(
        ((img_b.x + img_b.width / 2.0) - (field_b.x + field_b.width / 2.0)).abs() <= 1.0,
        "mask thumbnail should center horizontally with inspector fields: img={img_b:?}, field={field_b:?}"
    );

    // 3. SVG mask path surfaces an inline raster-only warning.
    h.project.update(|p| {
        p.screens[0].root.children[0].style.texture_mask = Some(TextureMaskStyle::new(
            svg_path.to_string_lossy().into_owned(),
        ));
    });
    let root = View::new()
        .style(Style::new().width(320.0).height(3000.0))
        .child(h.inspector.build());
    let mut tree = ViewTree::new(root).expect("svg warning inspector view");
    tree.compute_layout_with_text(320.0, 3000.0, &mut FlatMeasurer)
        .expect("svg warning layout");
    let mut svg_labels = Vec::new();
    tree.for_each_view(|v| {
        if let Some(t) = v.text_content() {
            svg_labels.push(t.text.clone());
        }
    });
    assert!(
        svg_labels
            .iter()
            .any(|t| t.contains("SVG is not supported")),
        "SVG mask path should surface inline warning: {svg_labels:?}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn screen_inspector_flip_and_fit_content_stay_within_inspector_bounds() {
    for inspector_width in [240.0_f32, 300.0_f32, 336.0_f32] {
        lumina_ui::reset_build_ids();
        let project = Signal::new(Project::new("Test"));
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector = InspectorState::new(project, active_screen, selection, undo, toasts)
            .with_fit_content(|| {});

        let root = View::new()
            .style(Style::new().width(inspector_width).height(1200.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("screen inspector view");
        tree.compute_layout_with_text(inspector_width, 1200.0, &mut FlatMeasurer)
            .expect("layout");

        let (_, flip_b) = tree
            .view_by_key("inspector-flip-orientation")
            .expect("Flip button");
        let (_, fit_b) = tree
            .view_by_key("inspector-fit-content")
            .expect("Fit Content button");

        assert!(
            flip_b.width > 40.0 && flip_b.height > 16.0,
            "width={inspector_width}: Flip bounds collapsed: {flip_b:?}"
        );
        assert!(
            fit_b.width > 40.0 && fit_b.height > 16.0,
            "width={inspector_width}: Fit Content bounds collapsed: {fit_b:?}"
        );
        assert!(
            flip_b.x + flip_b.width <= fit_b.x + 0.5,
            "width={inspector_width}: Flip ({flip_b:?}) must not overlap Fit Content ({fit_b:?})"
        );
        assert!(
            fit_b.x + fit_b.width <= inspector_width + 0.5,
            "width={inspector_width}: Fit Content ({fit_b:?}) overflowed inspector right edge"
        );
    }
}

#[test]
fn screen_inspector_window_presentation_and_close_behavior_layout_cleanly() {
    use crate::description::{ProjectClosePolicy, Screen, ScreenPresentation};

    for inspector_width in [260.0_f32, 300.0_f32] {
        lumina_ui::reset_build_ids();
        let mut proj = Project::new("Multi-Window App");
        proj.close_policy = ProjectClosePolicy::ExitWhenAllClosed;
        let mut win_screen = Screen::new("Inspector");
        win_screen.width = 480.0;
        win_screen.height = 640.0;
        win_screen.presentation = ScreenPresentation::Window {
            title: Some("Properties Inspector".into()),
            open_on_launch: true,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: true,
            min_width: Some(320.0),
            min_height: Some(240.0),
            max_width: Some(960.0),
            max_height: Some(800.0),
            chrome: crate::description::WindowChrome::default(),
        };
        proj.screens.push(win_screen);

        let project = Signal::new(proj);
        let active_screen = Signal::new(1);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector = InspectorState::new(project, active_screen, selection, undo, toasts);

        let root = View::new()
            .style(Style::new().width(inspector_width).height(2400.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("window screen inspector view");
        tree.compute_layout_with_text(inspector_width, 2400.0, &mut FlatMeasurer)
            .expect("window screen inspector layout");

        let mut labels = Vec::new();
        let mut control_count = 0usize;
        tree.for_each_view(|v| {
            if let Some(t) = v.text_content() {
                labels.push(t.text.clone());
            }
            if matches!(
                v.a11y().role,
                Role::TextField | Role::Checkbox | Role::Switch | Role::ComboBox
            ) {
                control_count += 1;
                let b = tree.get_bounds(v.id()).expect("control bounds");
                assert!(
                    b.width > 12.0 && b.height >= 12.0,
                    "width={inspector_width}: collapsed control {:?} ({:?}): {b:?}",
                    v.a11y().role,
                    v.a11y().label
                );
                assert!(
                    b.x >= -0.5 && b.x + b.width <= inspector_width + 1.0,
                    "width={inspector_width}: control {:?} ({:?}) overflowed inspector bounds: {b:?}",
                    v.a11y().role,
                    v.a11y().label
                );
            }
        });
        assert!(
            control_count >= 10,
            "expected Window + Close Behavior controls to render, got {control_count}"
        );
        for expected in [
            "Window Title",
            "Open on Launch",
            "Allow Multiple Copies",
            "Resizable",
            "Show Titlebar",
            "Transparent Background",
            "Minimum Size",
            "Maximum Size",
            "Close Behavior",
        ] {
            assert!(
                labels.iter().any(|t| t == expected),
                "width={inspector_width}: missing plain-language label '{expected}' in {labels:?}"
            );
        }
    }
}

#[test]
fn style_inspector_3d_perspective_section_collapsed_by_default_and_layouts_cleanly() {
    use crate::description::{BackfaceVisibilityKind, Dimension, NodeStyle, TransformStyleKind};

    // 1. Unused 3D fields keep the section collapsed by default with 0 override count.
    let empty_counts = super::style::style_override_counts(&NodeStyle::default());
    assert_eq!(
        empty_counts
            .iter()
            .find(|(n, _)| *n == "3D & Perspective")
            .map(|&(_, c)| c),
        Some(0)
    );
    assert!(
        !super::style::initial_expanded_style_sections(&NodeStyle::default())
            .contains("3D & Perspective")
    );

    // Flex wrap counts under the Flex section and round-trips through JSON cleanly.
    let wrapped_style = NodeStyle {
        width: Some(Dimension::FitContent),
        flex_wrap: Some(crate::description::FlexWrap::Balance),
        ..NodeStyle::default()
    };
    let wrapped_counts = super::style::style_override_counts(&wrapped_style);
    assert_eq!(
        wrapped_counts
            .iter()
            .find(|(n, _)| *n == "Flex")
            .map(|&(_, c)| c),
        Some(1)
    );
    let json = serde_json::to_string(&wrapped_style).expect("serialize");
    let decoded: NodeStyle = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded, wrapped_style);

    // 2. Populated container widget with all 3D controls + sibling Dimensions/Visual overrides
    //    lays out cleanly with zero collapsed controls or horizontal overflow at 260px and 300px.
    for inspector_width in [260.0_f32, 300.0_f32] {
        lumina_ui::reset_build_ids();
        let mut proj = Project::new("3D Inspector Test");
        let mut card = WidgetNode::new(Widget::Panel { glass: Some(10.0) }).with_style(NodeStyle {
            width: Some(Dimension::Px(320.0)),
            corner_radius: Some(12.0),
            perspective: Some(800.0),
            perspective_origin: Some([0.35, 0.65]),
            transform_style: Some(TransformStyleKind::Preserve3d),
            rotation_x_deg: Some(12.0),
            rotation_y_deg: Some(-18.0),
            rotation_z_deg: Some(4.0),
            translate_z: Some(24.0),
            backface_visibility: Some(BackfaceVisibilityKind::Hidden),
            ..NodeStyle::default()
        });
        card.children.push(WidgetNode::new(Widget::Label {
            text: "Front".into(),
        }));
        let card_id = card.id.0.clone();
        proj.screens[0].root.children.push(card);

        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::from([card_id]));
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector = InspectorState::new(project, active_screen, selection, undo, toasts);

        let root = View::new()
            .style(Style::new().width(inspector_width).height(4000.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("3d style inspector view");
        tree.compute_layout_with_text(inspector_width, 4000.0, &mut FlatMeasurer)
            .expect("3d style inspector layout");

        let mut labels = Vec::new();
        tree.for_each_view(|v| {
            if let Some(t) = v.text_content() {
                labels.push(t.text.clone());
            }
        });
        for expected in [
            "3D & Perspective",
            "Container Camera",
            "Perspective Depth",
            "Pixels",
            "Vanishing Point",
            "Horizontal %",
            "Vertical %",
            "Keep Children in 3D",
            "3D Transform",
            "Tilt X",
            "Turn Y",
            "Spin Z",
            "Depth Offset",
            "Hide Back Face",
            "Reset 3D",
        ] {
            assert!(
                labels.iter().any(|t| t == expected),
                "width={inspector_width}: missing expected 3D label '{expected}' in {labels:?}"
            );
        }

        // Check every keyed 3D control for non-collapse and bounds containment,
        // and verify paired side-by-side inputs do not overlap horizontally.
        for key in [
            "style-3d-perspective-preset",
            "style-3d-perspective-px",
            "style-3d-origin-x",
            "style-3d-origin-y",
            "style-3d-preserve",
            "style-3d-rot-x",
            "style-3d-rot-y",
            "style-3d-rot-z",
            "style-3d-translate-z",
            "style-3d-backface",
            "style-3d-reset",
        ] {
            let (_, b) = tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("width={inspector_width}: missing key '{key}'"));
            assert!(
                b.width > 16.0 && b.height >= 16.0,
                "width={inspector_width}: control '{key}' collapsed: {b:?}"
            );
            assert!(
                b.x >= -0.5 && b.x + b.width <= inspector_width + 1.0,
                "width={inspector_width}: control '{key}' overflowed inspector width: {b:?}"
            );
        }

        for (left_key, right_key) in [
            ("style-3d-origin-x", "style-3d-origin-y"),
            ("style-3d-rot-x", "style-3d-rot-y"),
            ("style-3d-rot-z", "style-3d-translate-z"),
        ] {
            let (_, lb) = tree.view_by_key(left_key).expect(left_key);
            let (_, rb) = tree.view_by_key(right_key).expect(right_key);
            assert!(
                lb.x + lb.width <= rb.x + 0.5,
                "width={inspector_width}: '{left_key}' ({lb:?}) overlapped '{right_key}' ({rb:?})"
            );
        }
    }
}

#[test]
fn window_chrome_inspector_controls_render_cleanly_on_primary_and_secondary_screens() {
    use crate::description::{Screen, ScreenPresentation, WindowBackdrop, WindowChrome};

    struct FlatMeasurer;
    impl lumina::TextMeasurer for FlatMeasurer {
        fn measure_text(
            &mut self,
            text: &str,
            font_size: f32,
            line_height: f32,
            max_width: Option<f32>,
            _font_weight: Option<u16>,
            _font_family: Option<&str>,
        ) -> (f32, f32) {
            let w = (text.chars().count() as f32) * font_size * 0.55;
            let lh = line_height.max(font_size * 1.3);
            if let Some(mw) = max_width
                && w > mw
                && mw > 1.0
            {
                let lines = (w / mw).ceil().max(1.0);
                (mw, lines * lh)
            } else {
                (w, lh)
            }
        }
    }

    for inspector_width in [260.0_f32, 300.0_f32] {
        // 1. Primary screen with Window Chrome enabled (unified titlebar + inset + backdrop).
        lumina_ui::reset_build_ids();
        let mut proj = Project::new("Chrome App");
        proj.window_chrome = WindowChrome {
            unified_titlebar: true,
            traffic_light_inset: Some([16.0, 14.0]),
            backdrop: WindowBackdrop::UnderWindow,
            floating_utility: false,
        };
        let mut win_screen = Screen::new("Utility");
        win_screen.use_shell = false;
        win_screen.presentation = ScreenPresentation::Window {
            title: Some("Inspector".into()),
            open_on_launch: true,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: WindowChrome {
                unified_titlebar: true,
                traffic_light_inset: Some([12.0, 12.0]),
                backdrop: WindowBackdrop::Hud,
                floating_utility: true,
            },
        };
        proj.screens.push(win_screen);

        let project = Signal::new(proj);
        let active_screen = Signal::new(0);
        let selection = Signal::new(HashSet::new());
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let inspector = InspectorState::new(
            project.clone(),
            active_screen.clone(),
            selection.clone(),
            undo.clone(),
            toasts.clone(),
        );

        let root = View::new()
            .style(Style::new().width(inspector_width).height(3000.0))
            .child(inspector.build());
        let mut tree = ViewTree::new(root).expect("primary chrome inspector view");
        tree.compute_layout_with_text(inspector_width, 3000.0, &mut FlatMeasurer)
            .expect("primary chrome layout");

        for key in [
            "inspector-window-chrome-unified",
            "inspector-window-chrome-inset-x",
            "inspector-window-chrome-inset-y",
            "inspector-window-chrome-backdrop",
        ] {
            let (_, b) = tree
                .view_by_key(key)
                .unwrap_or_else(|| panic!("width={inspector_width}: missing '{key}'"));
            assert!(
                b.width > 16.0 && b.height >= 16.0,
                "width={inspector_width}: '{key}' collapsed: {b:?}"
            );
            assert!(
                b.x >= -0.5 && b.x + b.width <= inspector_width + 1.0,
                "width={inspector_width}: '{key}' overflowed: {b:?}"
            );
        }
        let (_, ix_b) = tree.view_by_key("inspector-window-chrome-inset-x").unwrap();
        let (_, iy_b) = tree.view_by_key("inspector-window-chrome-inset-y").unwrap();
        assert!(
            ix_b.x + ix_b.width <= iy_b.x + 0.5,
            "width={inspector_width}: primary inset X ({ix_b:?}) overlapped Y ({iy_b:?})"
        );

        // 2. Secondary Window screen controls including Floating Utility Window.
        lumina_ui::reset_build_ids();
        active_screen.set(1);
        let root2 = View::new()
            .style(Style::new().width(inspector_width).height(3000.0))
            .child(inspector.build());
        let mut tree2 = ViewTree::new(root2).expect("secondary chrome inspector view");
        tree2
            .compute_layout_with_text(inspector_width, 3000.0, &mut FlatMeasurer)
            .expect("secondary chrome layout");

        for key in [
            "inspector-window-unified-titlebar",
            "inspector-window-inset-x",
            "inspector-window-inset-y",
            "inspector-window-backdrop",
            "inspector-window-floating-utility",
        ] {
            let (_, b) = tree2
                .view_by_key(key)
                .unwrap_or_else(|| panic!("width={inspector_width}: missing '{key}'"));
            assert!(
                b.width > 16.0 && b.height >= 16.0,
                "width={inspector_width}: '{key}' collapsed: {b:?}"
            );
            assert!(
                b.x >= -0.5 && b.x + b.width <= inspector_width + 1.0,
                "width={inspector_width}: '{key}' overflowed: {b:?}"
            );
        }
        let (_, wix_b) = tree2.view_by_key("inspector-window-inset-x").unwrap();
        let (_, wiy_b) = tree2.view_by_key("inspector-window-inset-y").unwrap();
        assert!(
            wix_b.x + wix_b.width <= wiy_b.x + 0.5,
            "width={inspector_width}: secondary inset X ({wix_b:?}) overlapped Y ({wiy_b:?})"
        );
    }
}
