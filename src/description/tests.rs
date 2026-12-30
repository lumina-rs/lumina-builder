use std::collections::{BTreeMap, BTreeSet, HashSet};

use super::*;

// ── NodeId ──────────────────────────────────────────────────────────

#[test]
fn node_id_generates_unique_ids() {
    let a = NodeId::new();
    let b = NodeId::new();
    assert_ne!(a, b);
    assert!(!a.0.is_empty());
}

#[test]
fn node_id_roundtrips_json() {
    let id = NodeId::new();
    let json = serde_json::to_string(&id).unwrap();
    let restored: NodeId = serde_json::from_str(&json).unwrap();
    assert_eq!(id, restored);
}

// ── ColorValue ──────────────────────────────────────────────────────

#[test]
fn color_value_hex_parses() {
    let c = ColorValue::hex("#FF0000");
    assert!(c.is_hex());
    let color = c.to_color().unwrap();
    assert!((color.linear_r() - 1.0).abs() < 0.01);
    assert!(color.linear_g().abs() < 0.01);
    assert!(color.linear_b().abs() < 0.01);
}

#[test]
fn color_value_hex_with_alpha() {
    let c = ColorValue::hex("#FF550080");
    let color = c.to_color().unwrap();
    assert!((color.alpha() - 0.502).abs() < 0.01);
}

#[test]
fn color_value_from_color_preserves_alpha() {
    let opaque = ColorValue::from_color(lumina::Color::hex(0xFF5500));
    assert_eq!(opaque.0, "#FF5500");

    let half = ColorValue::from_color(lumina::Color::hex(0xFF5500).with_alpha(128.0 / 255.0));
    assert_eq!(half.0, "#FF550080");
    let roundtripped = half.to_color().expect("8-digit hex parses back");
    assert_eq!(roundtripped.to_rgba8(), [0xFF, 0x55, 0x00, 0x80]);

    let clear = ColorValue::from_color(lumina::Color::hex(0x336699).with_alpha(0.0));
    assert_eq!(clear.0, "#33669900");
    assert_eq!(
        clear.to_color().unwrap().to_rgba8(),
        [0x33, 0x66, 0x99, 0x00]
    );
}

#[test]
fn color_value_token_returns_none() {
    let c = ColorValue::token("primary");
    assert!(!c.is_hex());
    assert!(c.to_color().is_none());
}

#[test]
fn color_value_invalid_hex_returns_none() {
    assert!(ColorValue::hex("#GGG").to_color().is_none());
    assert!(ColorValue::hex("#12345").to_color().is_none());
}

#[test]
fn color_value_of_the_right_length_but_not_hex_returns_none() {
    // Nine bytes, with a two-byte character across the split between
    // colour and alpha.
    assert!(ColorValue::hex("#12345é0").to_color().is_none());
    assert!(ColorValue::hex("#é12345").to_color().is_none());
    assert!(ColorValue::hex("#+12345").to_color().is_none());
}

// ── Dimension & Edges ───────────────────────────────────────────────

#[test]
fn dimension_roundtrips() {
    for dim in [
        Dimension::Px(100.0),
        Dimension::Percent(50.0),
        Dimension::Auto,
    ] {
        let json = serde_json::to_string(&dim).unwrap();
        let restored: Dimension = serde_json::from_str(&json).unwrap();
        assert_eq!(dim, restored);
    }
}

#[test]
fn edges_uniform_roundtrips() {
    let edges = Edges::Uniform(8.0);
    let json = serde_json::to_string(&edges).unwrap();
    let restored: Edges = serde_json::from_str(&json).unwrap();
    assert_eq!(edges, restored);
    assert_eq!(edges.to_array(), [8.0, 8.0, 8.0, 8.0]);
}

#[test]
fn edges_individual_roundtrips() {
    let edges = Edges::Individual {
        top: 4.0,
        right: 8.0,
        bottom: 4.0,
        left: 8.0,
    };
    let json = serde_json::to_string(&edges).unwrap();
    let restored: Edges = serde_json::from_str(&json).unwrap();
    assert_eq!(edges, restored);
    assert_eq!(edges.to_array(), [4.0, 8.0, 4.0, 8.0]);
}

// ── Widget serde ────────────────────────────────────────────────────

#[test]
fn widget_label_roundtrips() {
    let w = Widget::Label {
        text: "Hello".to_string(),
    };
    let json = serde_json::to_string(&w).unwrap();
    assert!(json.contains(r#""type":"Label""#));
    let restored: Widget = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.type_name(), "Label");
}

#[test]
fn widget_button_roundtrips() {
    let w = Widget::Button {
        text: "Save".to_string(),
        variant: ButtonVariant::Primary,
        icon: None,
    };
    let json = serde_json::to_string(&w).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();
    if let Widget::Button {
        text,
        variant,
        icon,
    } = restored
    {
        assert_eq!(text, "Save");
        assert_eq!(variant, ButtonVariant::Primary);
        assert_eq!(icon, None);
    } else {
        panic!("Expected Button");
    }
}

#[test]
fn widget_button_defaults_variant() {
    let json = r#"{"type":"Button","text":"OK"}"#;
    let w: Widget = serde_json::from_str(json).unwrap();
    if let Widget::Button { variant, .. } = w {
        assert_eq!(variant, ButtonVariant::Primary);
    } else {
        panic!("Expected Button");
    }
}

#[test]
fn widget_vstack_roundtrips() {
    let w = Widget::VStack { gap: Some(12.0) };
    let json = serde_json::to_string(&w).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();
    if let Widget::VStack { gap } = restored {
        assert_eq!(gap, Some(12.0));
    } else {
        panic!("Expected VStack");
    }
}

#[test]
fn widget_vstack_defaults_gap() {
    let json = r#"{"type":"VStack"}"#;
    let w: Widget = serde_json::from_str(json).unwrap();
    if let Widget::VStack { gap } = w {
        assert_eq!(gap, None);
    } else {
        panic!("Expected VStack");
    }
}

#[test]
fn unit_variants_roundtrip() {
    for json in [
        r#"{"type":"ZStack"}"#,
        r#"{"type":"ScrollView"}"#,
        r#"{"type":"ColorPicker"}"#,
        r#"{"type":"Toolbar"}"#,
        r#"{"type":"StatusBar"}"#,
    ] {
        let w: Widget = serde_json::from_str(json).unwrap();
        let out = serde_json::to_string(&w).unwrap();
        let w2: Widget = serde_json::from_str(&out).unwrap();
        assert_eq!(w.type_name(), w2.type_name());
    }
}

#[test]
fn widget_slider_defaults() {
    let json = r#"{"type":"Slider"}"#;
    let w: Widget = serde_json::from_str(json).unwrap();
    if let Widget::Slider {
        min,
        max,
        value,
        step,
    } = w
    {
        assert_eq!(min, 0.0);
        assert_eq!(max, 100.0);
        assert_eq!(value, 0.0);
        assert_eq!(step, None);
    } else {
        panic!("Expected Slider");
    }
}

#[test]
fn widget_select_roundtrips() {
    let w = Widget::Select {
        options: vec!["A".into(), "B".into(), "C".into()],
        selected: Some(1),
        placeholder: "Choose...".into(),
    };
    let json = serde_json::to_string(&w).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();
    if let Widget::Select {
        options,
        selected,
        placeholder,
    } = restored
    {
        assert_eq!(options, vec!["A", "B", "C"]);
        assert_eq!(selected, Some(1));
        assert_eq!(placeholder, "Choose...");
    } else {
        panic!("Expected Select");
    }
}

#[test]
fn widget_split_view_defaults() {
    let json = r#"{"type":"SplitView"}"#;
    let w: Widget = serde_json::from_str(json).unwrap();
    if let Widget::SplitView { ratio, vertical } = w {
        assert_eq!(ratio, 0.5);
        assert!(!vertical);
    } else {
        panic!("Expected SplitView");
    }
}

#[test]
fn widget_date_picker_defaults_and_roundtrip() {
    let min_json = r#"{"type":"DatePicker"}"#;
    let w: Widget = serde_json::from_str(min_json).unwrap();
    if let Widget::DatePicker {
        value,
        placeholder,
        editable,
        clearable,
        show_today,
        monday_first,
        calendar_system,
        min_date,
        max_date,
    } = w
    {
        assert_eq!(value, None);
        assert_eq!(placeholder, "");
        assert!(editable);
        assert!(!clearable);
        assert!(show_today);
        assert!(!monday_first);
        assert_eq!(calendar_system, None);
        assert_eq!(min_date, None);
        assert_eq!(max_date, None);
    } else {
        panic!("Expected DatePicker");
    }

    let full = Widget::DatePicker {
        value: Some("2026-12-25".into()),
        placeholder: "Pick a date".into(),
        editable: false,
        clearable: true,
        show_today: false,
        monday_first: true,
        calendar_system: Some(BuilderCalendarSystem::Japanese),
        min_date: Some("2026-01-01".into()),
        max_date: Some("2026-12-31".into()),
    };
    let json = serde_json::to_string(&full).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();
    assert_eq!(full, restored);
}

#[test]
fn widget_calendar_defaults_and_roundtrip() {
    let min_json = r#"{"type":"Calendar"}"#;
    let w: Widget = serde_json::from_str(min_json).unwrap();
    if let Widget::Calendar {
        value,
        range_mode,
        range_end,
        show_today,
        show_clear,
        monday_first,
        calendar_system,
        min_date,
        max_date,
    } = w
    {
        assert_eq!(value, None);
        assert!(!range_mode);
        assert_eq!(range_end, None);
        assert!(!show_today);
        assert!(!show_clear);
        assert!(!monday_first);
        assert_eq!(calendar_system, None);
        assert_eq!(min_date, None);
        assert_eq!(max_date, None);
    } else {
        panic!("Expected Calendar");
    }

    let full = Widget::Calendar {
        value: Some("2026-06-10".into()),
        range_mode: true,
        range_end: Some("2026-06-18".into()),
        show_today: true,
        show_clear: true,
        monday_first: true,
        calendar_system: Some(BuilderCalendarSystem::Hebrew),
        min_date: Some("2026-06-01".into()),
        max_date: Some("2026-06-30".into()),
    };
    let json = serde_json::to_string(&full).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();
    assert_eq!(full, restored);
}

#[test]
fn project_i18n_roundtrip_direction_and_bindings() {
    let mut proj = Project::new("GlobalApp");
    proj.i18n.default_locale = Some("ar-SA-u-ca-islamic-umalqura".into());
    proj.i18n.fluent_enabled = true;
    proj.i18n
        .locales
        .insert("en-US".into(), "greeting = Hello World\n".into());
    proj.i18n
        .locales
        .insert("ar-SA".into(), "greeting = مرحبا بالعالم\n".into());
    let mut lbl = WidgetNode::new(Widget::Label {
        text: "Fallback".into(),
    });
    lbl.bindings
        .insert("text".into(), format_i18n_binding("greeting"));
    proj.screens[0].root.children.push(lbl.clone());

    let json = serde_json::to_string(&proj).unwrap();
    let restored: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.i18n, proj.i18n);
    assert!(restored.uses_i18n_bindings());
    assert_eq!(
        restored.resolved_direction_for_locale(false, None),
        lumina::ResolvedDirection::Rtl,
        "Arabic default locale should resolve to RTL when direction is unset"
    );
    assert_eq!(
        restored.resolved_direction_for_locale(false, Some("de-DE")),
        lumina::ResolvedDirection::Ltr,
        "German preview locale should override to LTR"
    );

    let cat = restored
        .i18n
        .build_preview_catalog()
        .expect("fluent catalog");
    let ar_loc = lumina_ui::i18n::LocaleTag::parse("ar-SA").unwrap();
    let resolved = lumina_ui::i18n::with_locale_scope(ar_loc, || {
        lumina_ui::i18n::with_catalog(cat, || {
            resolve_widget_i18n_and_pseudo(&lbl, &lbl.widget, false)
        })
    })
    .expect("i18n binding resolved");
    match resolved {
        Widget::Label { text } => assert_eq!(text, "مرحبا بالعالم"),
        other => panic!("unexpected widget: {other:?}"),
    }

    let plain = WidgetNode::new(Widget::Button {
        text: "Save".into(),
        variant: Default::default(),
        icon: None,
    });
    let pseudo = resolve_widget_i18n_and_pseudo(&plain, &plain.widget, true)
        .expect("pseudolocalize transforms static button text");
    match pseudo {
        Widget::Button { text, .. } => {
            assert!(text.starts_with('[') && text.ends_with(']'), "got: {text}");
            assert!(text.chars().count() > "Save".chars().count());
        }
        other => panic!("unexpected widget: {other:?}"),
    }
}

#[test]
fn all_27_type_names_unique() {
    let widgets: Vec<Widget> = vec![
        Widget::VStack { gap: None },
        Widget::HStack { gap: None },
        Widget::ZStack,
        Widget::Spacer { min_size: None },
        Widget::Divider {
            vertical: false,
            thickness: None,
            color: None,
        },
        Widget::ScrollView,
        Widget::SplitView {
            ratio: 0.5,
            vertical: false,
        },
        Widget::Panel { glass: None },
        Widget::Button {
            text: String::new(),
            variant: ButtonVariant::Primary,
            icon: None,
        },
        Widget::Checkbox {
            label: String::new(),
            checked: false,
        },
        Widget::Toggle {
            label: String::new(),
            on: false,
        },
        Widget::RadioGroup {
            options: vec![],
            selected: 0,
        },
        Widget::Slider {
            min: 0.0,
            max: 100.0,
            value: 0.0,
            step: None,
        },
        Widget::TextInput {
            placeholder: String::new(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        },
        Widget::TextArea {
            placeholder: String::new(),
            value: String::new(),
            rows: None,
            spellcheck: false,
        },
        Widget::NumberInput {
            value: 0.0,
            min: None,
            max: None,
            step: None,
            precision: None,
        },
        Widget::ColorPicker,
        Widget::Select {
            options: vec![],
            selected: None,
            placeholder: String::new(),
        },
        Widget::Label {
            text: String::new(),
        },
        Widget::Image {
            source: String::new(),
            fit: None,
            alt: String::new(),
            tint: None,
            corner_radius: None,
            playing: true,
            loop_mode: None,
        },
        Widget::Icon {
            name: String::new(),
            size: None,
            color: None,
        },
        Widget::Tabs {
            labels: vec![],
            active: 0,
        },
        Widget::ProgressBar {
            value: 0.0,
            label: None,
            indeterminate: false,
        },
        Widget::Badge {
            text: String::new(),
            variant: BadgeVariant::Default,
        },
        Widget::Chip {
            text: String::new(),
            selected: false,
        },
        Widget::Toolbar,
        Widget::StatusBar,
    ];
    assert_eq!(widgets.len(), 27);
    let mut names: Vec<&str> = widgets.iter().map(|w| w.type_name()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 27);
}

// ── WidgetNode ──────────────────────────────────────────────────────

#[test]
fn widget_node_roundtrips() {
    let node = WidgetNode::new(Widget::Button {
        text: "Click me".to_string(),
        variant: ButtonVariant::Danger,
        icon: None,
    })
    .with_event("on_click", "ButtonClicked")
    .with_navigation("on_submit", "Dashboard");

    let json = serde_json::to_string_pretty(&node).unwrap();
    let restored: WidgetNode = serde_json::from_str(&json).unwrap();

    assert_eq!(node.id, restored.id);
    assert_eq!(
        restored.events.get("on_click"),
        Some(&EventAction::handler("ButtonClicked"))
    );
    assert_eq!(
        restored.events.get("on_submit"),
        Some(&EventAction::navigate_to("Dashboard"))
    );
}

#[test]
fn widget_node_with_style_roundtrips() {
    let style = NodeStyle {
        width: Some(Dimension::Px(200.0)),
        padding: Some(Edges::Uniform(16.0)),
        background: Some(ColorValue::hex("#FF0000")),
        ..Default::default()
    };
    let node = WidgetNode::new(Widget::Panel { glass: None }).with_style(style);

    let json = serde_json::to_string(&node).unwrap();
    let restored: WidgetNode = serde_json::from_str(&json).unwrap();
    assert!(restored.style.width.is_some());
    assert!(restored.style.padding.is_some());
    assert!(restored.style.background.is_some());
}

#[test]
fn widget_node_empty_style_omitted() {
    let node = WidgetNode::new(Widget::Label {
        text: "Hello".to_string(),
    });
    let json = serde_json::to_string(&node).unwrap();
    assert!(!json.contains("style"));
    assert!(!json.contains("events"));
    assert!(!json.contains("children"));
}

#[test]
fn widget_node_tree_structure() {
    let tree = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_child(WidgetNode::new(Widget::Label {
            text: "Title".to_string(),
        }))
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(4.0) })
                .with_child(WidgetNode::new(Widget::Button {
                    text: "OK".to_string(),
                    variant: ButtonVariant::Primary,
                    icon: None,
                }))
                .with_child(WidgetNode::new(Widget::Button {
                    text: "Cancel".to_string(),
                    variant: ButtonVariant::Ghost,
                    icon: None,
                })),
        );

    assert_eq!(tree.children.len(), 2);
    assert_eq!(tree.children[1].children.len(), 2);

    let json = serde_json::to_string_pretty(&tree).unwrap();
    let restored: WidgetNode = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.children.len(), 2);
    assert_eq!(restored.children[1].children.len(), 2);
}

// ── Project ─────────────────────────────────────────────────────────

#[test]
fn project_roundtrips() {
    let mut project = Project::new("My App");
    project.metadata.description = "A test project".to_string();
    project.metadata.authors = vec!["Alice".to_string()];
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(16.0) }).with_child(
        WidgetNode::new(Widget::Label {
            text: "Welcome".to_string(),
        }),
    );

    let json = serde_json::to_string_pretty(&project).unwrap();
    let restored: Project = serde_json::from_str(&json).unwrap();

    assert_eq!(restored.version, SCHEMA_VERSION);
    assert_eq!(restored.metadata.name, "My App");
    assert_eq!(restored.metadata.description, "A test project");
    assert_eq!(restored.metadata.authors, vec!["Alice"]);
    assert_eq!(restored.metadata.app_version, "0.1.0");
    assert_eq!(restored.screens.len(), 1);
    assert_eq!(restored.screens[0].name, "Main");
    assert!(restored.screens[0].is_start);
    assert_eq!(restored.start_screen().unwrap().root.children.len(), 1);
}

#[test]
fn project_defaults_missing_fields() {
    let json = r#"{
        "metadata": { "name": "Minimal" },
        "screens": [{
            "name": "Home",
            "root": {
                "id": "test-id",
                "widget": { "type": "VStack" }
            }
        }]
    }"#;
    let p: Project = serde_json::from_str(json).unwrap();
    assert_eq!(p.version, 2);
    assert_eq!(p.metadata.name, "Minimal");
    assert_eq!(p.metadata.app_version, "0.1.0");
    assert!(p.metadata.authors.is_empty());
    assert_eq!(p.screens.len(), 1);
    assert!(!p.screens[0].is_start); // default is false
    assert!(p.screens[0].root.children.is_empty());
    assert!(p.export.is_empty());
}

#[test]
fn project_export_settings_omitted_when_empty_and_roundtrips_when_set() {
    let mut project = Project::new("App");
    let empty_json = serde_json::to_string(&project).unwrap();
    assert!(
        !empty_json.contains("\"export\""),
        "empty export settings should be omitted from JSON"
    );

    project.export.directory = Some("export/app".to_string());
    let json = serde_json::to_string_pretty(&project).unwrap();
    let restored: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.export.directory.as_deref(), Some("export/app"));
}

// ── Screens & Navigation ────────────────────────────────────────

#[test]
fn screen_start_screen_returns_marked() {
    let mut project = Project::new("App");
    project.screens.push(Screen::new("Settings"));
    assert_eq!(project.start_screen().unwrap().name, "Main");
}

#[test]
fn screen_start_screen_falls_back_to_first() {
    let project = Project {
        version: 2,
        metadata: ProjectMetadata {
            name: "App".to_string(),
            description: String::new(),
            authors: vec![],
            app_version: "0.1.0".to_string(),
        },
        screens: vec![Screen::new("Only")],
        components: Vec::new(),
        app_theme: AppTheme::default(),
        appearance_mode: AppearanceMode::Single,
        dark_app_theme: None,
        custom_theme: None,
        high_contrast_mode: HighContrastMode::BuiltIn,
        high_contrast_theme: None,
        direction: None,
        i18n: ProjectI18n::default(),
        transparent_window: false,
        window_chrome: WindowChrome::default(),
        follow_system_accent: false,
        follow_system_text_scale: true,
        close_policy: ProjectClosePolicy::default(),
        export: ExportSettings::default(),
        ship: ShipSettings::default(),
        materials: BTreeMap::new(),
        tokens: crate::description::ProjectTokens::default(),
        default_transition: NavTransitionKind::SlidePush,
        toast_reactions: BTreeMap::new(),
        confirmation_guards: BTreeMap::new(),
        keyboard_shortcuts: Vec::new(),
        icon_dirs: Vec::new(),
        breakpoints: ProjectBreakpoints::default(),
        artboards: Vec::new(),
        artboard_gap: DEFAULT_ARTBOARD_GAP,
        custom_presets: Vec::new(),
        min_window_size: None,
        suppressed_lints: BTreeSet::new(),
    };
    // "Only" has is_start=false, but it's the first screen
    assert_eq!(project.start_screen().unwrap().name, "Only");
}

#[test]
fn rename_screen_updates_nav_refs() {
    let mut project = Project::new("App");
    project.screens.push(Screen::new("OldName"));
    // Add a button on Main that navigates to OldName
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(
        WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_navigation("on_click", "OldName"),
    );

    assert!(project.rename_screen("OldName", "NewName"));
    assert_eq!(project.screens[1].name, "NewName");

    // The NavigateTo reference should be updated
    let btn = &project.screens[0].root.children[0];
    assert_eq!(
        btn.events.get("on_click"),
        Some(&EventAction::navigate_to("NewName"))
    );
}

#[test]
fn rename_screen_returns_false_for_missing() {
    let mut project = Project::new("App");
    assert!(!project.rename_screen("Nonexistent", "Whatever"));
}

#[test]
fn broken_nav_refs_detects_missing_screen() {
    let mut project = Project::new("App");
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(
        WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_navigation("on_click", "Deleted"),
    );

    let broken = project.broken_nav_refs();
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].target_screen, "Deleted");
    assert_eq!(broken[0].source_screen, "Main");
}

#[test]
fn broken_nav_refs_empty_when_valid() {
    let mut project = Project::new("App");
    project.screens.push(Screen::new("Settings"));
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(
        WidgetNode::new(Widget::Button {
            text: "Go".to_string(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_navigation("on_click", "Settings"),
    );

    assert!(project.broken_nav_refs().is_empty());
}

#[test]
fn searchable_text_includes_button_label() {
    let w = Widget::Button {
        text: "Save Changes".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    };
    assert_eq!(w.searchable_text(), "Save Changes");
}

#[test]
fn searchable_text_joins_radio_options() {
    let w = Widget::RadioGroup {
        options: vec!["Yes".into(), "No".into()],
        selected: 0,
    };
    assert_eq!(w.searchable_text(), "Yes No");
}

#[test]
fn searchable_text_empty_for_structural_widgets() {
    assert!(Widget::VStack { gap: None }.searchable_text().is_empty());
    assert!(Widget::ZStack.searchable_text().is_empty());
    assert!(Widget::Panel { glass: None }.searchable_text().is_empty());
}

#[test]
fn project_search_empty_query_returns_empty() {
    let project = Project::new("App");
    assert!(project.search("").is_empty());
    assert!(project.search("   ").is_empty());
}

#[test]
fn project_search_matches_display_name() {
    let mut project = Project::new("App");
    let mut node = WidgetNode::new(Widget::Label { text: "Hi".into() });
    node.name = Some("Hero Title".into());
    project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(node);

    let hits = project.search("hero");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].display_name, "Hero Title");
    assert!(
        hits[0].snippet.is_none(),
        "display-name match has no snippet"
    );
}

#[test]
fn project_search_matches_widget_type() {
    let mut project = Project::new("App");
    project.screens[0].root =
        WidgetNode::new(Widget::VStack { gap: None }).with_child(WidgetNode::new(Widget::Button {
            text: "Click".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        }));
    let hits = project.search("button");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].type_name, "Button");
}

#[test]
fn project_search_matches_button_text_with_snippet() {
    let mut project = Project::new("App");
    project.screens[0].root =
        WidgetNode::new(Widget::VStack { gap: None }).with_child(WidgetNode::new(Widget::Button {
            text: "Save Changes".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        }));
    let hits = project.search("save");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.as_ref().is_some_and(|s| s.contains("Save")));
}

#[test]
fn project_search_spans_multiple_screens() {
    let mut project = Project::new("App");
    let mut screen2 = Screen::new("Settings");
    screen2.root = WidgetNode::new(Widget::Label {
        text: "Settings".into(),
    });
    project.screens.push(screen2);

    let hits = project.search("settings");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].screen_idx, 1);
    assert_eq!(hits[0].screen_name, "Settings");
}

#[test]
fn project_search_is_case_insensitive() {
    let mut project = Project::new("App");
    project.screens[0].root = WidgetNode::new(Widget::Label {
        text: "HELLO".into(),
    });
    assert_eq!(project.search("hello").len(), 1);
    assert_eq!(project.search("HELLO").len(), 1);
    assert_eq!(project.search("Hello").len(), 1);
}

#[test]
fn event_action_roundtrips() {
    let msg = EventAction::handler("Save");
    let json = serde_json::to_string(&msg).unwrap();
    let restored: EventAction = serde_json::from_str(&json).unwrap();
    assert_eq!(msg, restored);

    let nav = EventAction::navigate_to("Dashboard");
    let json = serde_json::to_string(&nav).unwrap();
    let restored: EventAction = serde_json::from_str(&json).unwrap();
    assert_eq!(nav, restored);

    // Non-default nav modes round-trip.
    for mode in [NavMode::Replace, NavMode::Reset] {
        let nav = EventAction::navigate_to_with_mode("Settings", mode);
        let json = serde_json::to_string(&nav).unwrap();
        let restored: EventAction = serde_json::from_str(&json).unwrap();
        assert_eq!(nav, restored);
    }
}

#[test]
fn nav_mode_defaults_to_push_when_absent() {
    // v2 projects predate `mode`; a NavigateTo without it must read as Push.
    let json = r#"{"type":"navigate_to","screen":"Dashboard"}"#;
    let action: EventAction = serde_json::from_str(json).unwrap();
    assert_eq!(action, EventAction::navigate_to("Dashboard"));
    assert_eq!(
        action,
        EventAction::navigate_to_with_mode("Dashboard", NavMode::Push)
    );
}

#[test]
fn nav_mode_push_is_skipped_but_others_serialize() {
    // The default mode is omitted so v2 files stay byte-stable…
    let json = serde_json::to_string(&EventAction::navigate_to("Dashboard")).unwrap();
    assert!(
        !json.contains("mode"),
        "default mode should be skipped: {json}"
    );

    // …while an explicit non-default mode is written out.
    let json = serde_json::to_string(&EventAction::navigate_to_with_mode(
        "Dashboard",
        NavMode::Replace,
    ))
    .unwrap();
    assert!(
        json.contains("replace"),
        "non-default mode must serialize: {json}"
    );
}

#[test]
fn event_action_display() {
    assert_eq!(EventAction::handler("Save").to_string(), "Save");
    assert_eq!(
        EventAction::navigate_to("Dashboard").to_string(),
        "\u{2192} Dashboard"
    );
    // Non-default modes are annotated so the inspector/tree read truthfully.
    assert_eq!(
        EventAction::navigate_to_with_mode("Home", NavMode::Replace).to_string(),
        "\u{2192} Home (replace)"
    );
    assert_eq!(
        EventAction::navigate_to_with_mode("Home", NavMode::Reset).to_string(),
        "\u{2192} Home (reset)"
    );
}

// ── NodeStyle ───────────────────────────────────────────────────────

// ── Tree traversal ────────────────────────────────────────────────

#[test]
fn find_node_returns_self() {
    let node = WidgetNode::new(Widget::Label {
        text: "Hello".to_string(),
    });
    let id = node.id.0.clone();
    assert!(node.find_node(&id).is_some());
}

#[test]
fn find_node_returns_nested_child() {
    let inner = WidgetNode::new(Widget::Button {
        text: "OK".to_string(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    let inner_id = inner.id.0.clone();
    let tree = WidgetNode::new(Widget::VStack { gap: None }).with_child(inner);
    assert!(tree.find_node(&inner_id).is_some());
    assert!(tree.find_node("nonexistent").is_none());
}

#[test]
fn find_node_mut_modifies_nested() {
    let inner = WidgetNode::new(Widget::Label {
        text: "Before".to_string(),
    });
    let inner_id = inner.id.0.clone();
    let mut tree = WidgetNode::new(Widget::VStack { gap: None }).with_child(inner);

    if let Some(node) = tree.find_node_mut(&inner_id)
        && let Widget::Label { text } = &mut node.widget
    {
        *text = "After".to_string();
    }

    let found = tree.find_node(&inner_id).unwrap();
    if let Widget::Label { text } = &found.widget {
        assert_eq!(text, "After");
    } else {
        panic!("Expected Label");
    }
}

// ── Widget helpers ───────────────────────────────────────────────

#[test]
fn is_container_correct() {
    assert!(Widget::VStack { gap: None }.is_container());
    assert!(Widget::HStack { gap: None }.is_container());
    assert!(Widget::Panel { glass: None }.is_container());
    assert!(
        !Widget::Label {
            text: String::new()
        }
        .is_container()
    );
    assert!(
        !Widget::Button {
            text: String::new(),
            variant: ButtonVariant::Primary,
            icon: None,
        }
        .is_container()
    );
}

#[test]
fn default_for_type_all_27() {
    let types = [
        "VStack",
        "HStack",
        "ZStack",
        "Spacer",
        "Divider",
        "ScrollView",
        "SplitView",
        "Panel",
        "Button",
        "Checkbox",
        "Toggle",
        "RadioGroup",
        "Slider",
        "TextInput",
        "TextArea",
        "NumberInput",
        "ColorPicker",
        "DatePicker",
        "Calendar",
        "Select",
        "Label",
        "Image",
        "Icon",
        "Tabs",
        "ProgressBar",
        "Badge",
        "Chip",
        "Toolbar",
        "StatusBar",
    ];
    for t in types {
        assert!(
            Widget::default_for_type(t).is_some(),
            "default_for_type({t}) returned None"
        );
    }
    assert!(Widget::default_for_type("Nonexistent").is_none());
}

// ── NodeStyle ───────────────────────────────────────────────────

#[test]
fn node_style_default_is_empty() {
    assert!(NodeStyle::default().is_empty());
}

#[test]
fn node_style_with_any_field_is_not_empty() {
    let style = NodeStyle {
        opacity: Some(0.5),
        ..Default::default()
    };
    assert!(!style.is_empty());
}

#[test]
fn node_style_roundtrips() {
    let style = NodeStyle {
        width: Some(Dimension::Percent(50.0)),
        height: Some(Dimension::Px(100.0)),
        padding: Some(Edges::Individual {
            top: 8.0,
            right: 16.0,
            bottom: 8.0,
            left: 16.0,
        }),
        background: Some(ColorValue::hex("#336699")),
        corner_radius: Some(8.0),
        text_tier: Some(TextTier::Callout),
        font_size: Some(14.0),
        disabled: Some(true),
        ..Default::default()
    };
    let json = serde_json::to_string(&style).unwrap();
    assert!(json.contains("\"text_tier\":\"Callout\""));
    let restored: NodeStyle = serde_json::from_str(&json).unwrap();
    assert_eq!(style, restored);
}

// ── WidgetNode new fields ──────────────────────────────────────

#[test]
fn widget_node_name_hidden_locked_defaults() {
    let node = WidgetNode::new(Widget::Label {
        text: "Test".to_string(),
    });
    assert!(node.name.is_none());
    assert!(!node.locked);
    assert!(!node.hidden);
}

#[test]
fn widget_node_name_hidden_locked_roundtrip() {
    let node = WidgetNode::new(Widget::Label {
        text: "Test".to_string(),
    })
    .with_name("My Label")
    .with_locked(true)
    .with_hidden(true);

    let json = serde_json::to_string(&node).unwrap();
    assert!(json.contains("\"name\":\"My Label\""));
    assert!(json.contains("\"locked\":true"));
    assert!(json.contains("\"hidden\":true"));

    let restored: WidgetNode = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.name.as_deref(), Some("My Label"));
    assert!(restored.locked);
    assert!(restored.hidden);
}

#[test]
fn widget_node_name_hidden_locked_skip_defaults() {
    let node = WidgetNode::new(Widget::Label {
        text: "Test".to_string(),
    });
    let json = serde_json::to_string(&node).unwrap();
    assert!(!json.contains("name"));
    assert!(!json.contains("locked"));
    assert!(!json.contains("hidden"));
}

#[test]
fn display_name_returns_custom_name() {
    let node = WidgetNode::new(Widget::Label {
        text: "Test".to_string(),
    })
    .with_name("Title");
    assert_eq!(node.display_name(), "Title");
}

#[test]
fn display_name_returns_type_name_when_unnamed() {
    let node = WidgetNode::new(Widget::Button {
        text: "OK".to_string(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    assert_eq!(node.display_name(), "Button");
}

// ── Custom widget ──────────────────────────────────────────────

#[test]
fn custom_widget_roundtrips() {
    let mut props = BTreeMap::new();
    props.insert("color".to_string(), serde_json::json!("#FF0000"));
    props.insert("size".to_string(), serde_json::json!(42));

    let w = Widget::Custom {
        type_name: "MyWidget".to_string(),
        properties: props,
    };
    let json = serde_json::to_string(&w).unwrap();
    let restored: Widget = serde_json::from_str(&json).unwrap();

    if let Widget::Custom {
        type_name,
        properties,
    } = restored
    {
        assert_eq!(type_name, "MyWidget");
        assert_eq!(properties.len(), 2);
        assert_eq!(properties["size"], serde_json::json!(42));
    } else {
        panic!("Expected Custom");
    }
}

#[test]
fn custom_widget_is_not_container() {
    let w = Widget::Custom {
        type_name: "Test".to_string(),
        properties: BTreeMap::new(),
    };
    assert!(!w.is_container());
}

#[test]
fn custom_widget_type_name() {
    let w = Widget::Custom {
        type_name: "MyWidget".to_string(),
        properties: BTreeMap::new(),
    };
    assert_eq!(w.type_name(), "Custom");
}

#[test]
fn default_for_type_custom() {
    let w = Widget::default_for_type("Custom").unwrap();
    assert_eq!(w.type_name(), "Custom");
}

// ── Tree mutation helpers ──────────────────────────────────────

#[test]
fn find_parent_of_returns_parent() {
    let child = WidgetNode::new(Widget::Label {
        text: "Child".to_string(),
    });
    let child_id = child.id.0.clone();
    let tree = WidgetNode::new(Widget::VStack { gap: None }).with_child(child);

    let (parent, idx) = tree.find_parent_of(&child_id).unwrap();
    assert_eq!(parent.id, tree.id);
    assert_eq!(idx, 0);
}

#[test]
fn find_parent_of_nested() {
    let grandchild = WidgetNode::new(Widget::Label {
        text: "GC".to_string(),
    });
    let gc_id = grandchild.id.0.clone();
    let inner = WidgetNode::new(Widget::HStack { gap: None }).with_child(grandchild);
    let inner_id = inner.id.0.clone();
    let tree = WidgetNode::new(Widget::VStack { gap: None }).with_child(inner);

    let (parent, idx) = tree.find_parent_of(&gc_id).unwrap();
    assert_eq!(parent.id.0, inner_id);
    assert_eq!(idx, 0);
}

#[test]
fn find_parent_of_root_returns_none() {
    let tree = WidgetNode::new(Widget::VStack { gap: None });
    assert!(tree.find_parent_of(&tree.id.0).is_none());
}

#[test]
fn remove_node_removes_child() {
    let child = WidgetNode::new(Widget::Label {
        text: "Remove me".to_string(),
    });
    let child_id = child.id.0.clone();
    let mut tree = WidgetNode::new(Widget::VStack { gap: None })
        .with_child(child)
        .with_child(WidgetNode::new(Widget::Label {
            text: "Stay".to_string(),
        }));

    assert_eq!(tree.children.len(), 2);
    let removed = tree.remove_node(&child_id).unwrap();
    assert_eq!(removed.id.0, child_id);
    assert_eq!(tree.children.len(), 1);
}

#[test]
fn remove_node_nonexistent_returns_none() {
    let mut tree = WidgetNode::new(Widget::VStack { gap: None });
    assert!(tree.remove_node("nonexistent").is_none());
}

#[test]
fn deep_clone_gets_fresh_ids() {
    let original = WidgetNode::new(Widget::VStack { gap: None })
        .with_child(WidgetNode::new(Widget::Label {
            text: "A".to_string(),
        }))
        .with_child(WidgetNode::new(Widget::Label {
            text: "B".to_string(),
        }));

    let cloned = original.deep_clone();
    assert_ne!(cloned.id, original.id);
    assert_ne!(cloned.children[0].id, original.children[0].id);
    assert_ne!(cloned.children[1].id, original.children[1].id);

    // Content should be the same
    if let Widget::Label { text } = &cloned.children[0].widget {
        assert_eq!(text, "A");
    } else {
        panic!("Expected Label");
    }
}

#[test]
fn all_ids_collects_subtree() {
    let tree = WidgetNode::new(Widget::VStack { gap: None })
        .with_child(WidgetNode::new(Widget::Label {
            text: "A".to_string(),
        }))
        .with_child(
            WidgetNode::new(Widget::HStack { gap: None }).with_child(WidgetNode::new(
                Widget::Label {
                    text: "B".to_string(),
                },
            )),
        );

    let ids = tree.all_ids();
    assert_eq!(ids.len(), 4); // root + 2 children + 1 grandchild
}

#[test]
fn is_ancestor_of_detects_descendant() {
    let grandchild = WidgetNode::new(Widget::Label {
        text: "GC".to_string(),
    });
    let gc_id = grandchild.id.0.clone();
    let tree = WidgetNode::new(Widget::VStack { gap: None })
        .with_child(WidgetNode::new(Widget::HStack { gap: None }).with_child(grandchild));

    assert!(tree.is_ancestor_of(&gc_id));
    assert!(!tree.is_ancestor_of(&tree.id.0));
    assert!(!tree.is_ancestor_of("nonexistent"));
}

#[test]
fn tooltip_and_validation_serde_roundtrip() {
    let node = WidgetNode::new(Widget::TextInput {
        placeholder: "Email".into(),
        value: String::new(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    })
    .with_tooltip(TooltipConfig {
        text: "Enter your work email".into(),
        shortcut: Some("⌘E".into()),
        placement: TooltipPlacement::Below,
    })
    .with_validation(vec![
        ValidationRule::new(ValidationType::Required, "Email is required"),
        ValidationRule::new(ValidationType::Email, "Invalid email"),
        ValidationRule::new(
            ValidationType::Pattern {
                pattern: r"@acme\.com$".into(),
            },
            "Must be an Acme address",
        ),
        ValidationRule::new(ValidationType::MinLength { min: 5 }, "Too short"),
        ValidationRule::new(ValidationType::MaxLength { max: 80 }, "Too long"),
        ValidationRule::new(ValidationType::Url, "Invalid URL"),
        ValidationRule::new(
            ValidationType::Range {
                min: 1.0,
                max: 10.0,
            },
            "Out of range",
        ),
    ])
    .with_validation_trigger(ValidationTrigger::OnChange);

    let json = serde_json::to_string(&node).expect("serialize");
    let parsed: WidgetNode = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(parsed, node);
    assert!(parsed.has_tooltip());
    assert!(parsed.has_validation());

    // Plain node omits tooltip/validation/validation_trigger keys cleanly.
    let plain = WidgetNode::new(Widget::Label { text: "Hi".into() });
    let plain_json = serde_json::to_string(&plain).expect("serialize plain");
    assert!(!plain_json.contains("tooltip"));
    assert!(!plain_json.contains("validation"));
}

#[test]
fn reactions_and_shortcuts_serde_roundtrip_and_omit_when_empty() {
    let empty = Project::new("Clean");
    let empty_json = serde_json::to_string(&empty).expect("serialize empty");
    assert!(!empty_json.contains("toast_reactions"));
    assert!(!empty_json.contains("confirmation_guards"));
    assert!(!empty_json.contains("keyboard_shortcuts"));

    let mut proj = Project::new("ReactApp");
    proj.toast_reactions.insert(
        "DeleteItem".into(),
        ToastReaction {
            text: "Item deleted".into(),
            variant: ToastVariant::Info,
            duration_secs: 5.0,
            action: Some(ToastActionConfig {
                label: "Undo".into(),
                event: "UndoDelete".into(),
            }),
        },
    );
    proj.confirmation_guards.insert(
        "DeleteItem".into(),
        ConfirmationGuard {
            title: "Delete Item".into(),
            message: "This cannot be undone.".into(),
            variant: GuardVariant::Confirm,
            confirm_label: Some("Delete".into()),
            cancel_label: None,
            destructive: true,
            cancel_event: Some("DeleteCancelled".into()),
        },
    );
    proj.keyboard_shortcuts.push(KeyboardShortcut::new(
        "Delete",
        vec![ShortcutModifier::Cmd],
        "DeleteItem",
    ));

    let json = serde_json::to_string(&proj).expect("serialize reactions");
    let parsed: Project = serde_json::from_str(&json).expect("deserialize reactions");
    assert_eq!(parsed, proj);
}

#[test]
fn shortcut_key_parsing_and_lints() {
    assert_eq!(parse_shortcut_key("s"), Some((lumina::Key::S, "S")));
    assert_eq!(parse_shortcut_key("ArrowUp"), Some((lumina::Key::Up, "Up")));
    assert_eq!(
        parse_shortcut_key("Delete"),
        Some((lumina::Key::Delete, "Delete"))
    );
    assert_eq!(parse_shortcut_key("NopeKey"), None);

    let mut proj = Project::new("Lints");
    let mut del_btn = WidgetNode::new(Widget::Button {
        text: "Delete".into(),
        variant: ButtonVariant::Danger,
        icon: None,
    });
    del_btn
        .events
        .insert("on_click".into(), EventAction::handler("DeleteItem"));
    proj.screens[0].root.children.push(del_btn);

    // Duplicate Cmd+S + OS conflict Cmd+Q + orphaned toast
    proj.keyboard_shortcuts.push(KeyboardShortcut::new(
        "s",
        vec![ShortcutModifier::Cmd],
        "Save",
    ));
    proj.keyboard_shortcuts.push(KeyboardShortcut::new(
        "S",
        vec![ShortcutModifier::Cmd],
        "SaveCopy",
    ));
    proj.keyboard_shortcuts.push(KeyboardShortcut::new(
        "q",
        vec![ShortcutModifier::Cmd],
        "QuitApp",
    ));
    proj.toast_reactions
        .insert("GhostEvent".into(), ToastReaction::new("Ghost"));

    let lints = proj.reaction_lints();
    assert!(
        lints
            .iter()
            .any(|l| l.severity == ReactionLintSeverity::Error
                && l.message.contains("Duplicate shortcut")),
        "expected duplicate shortcut error: {lints:?}"
    );
    assert!(
        lints.iter().any(|l| l.message.contains("OS Quit")),
        "expected Cmd+Q platform conflict warning: {lints:?}"
    );
    assert!(
        lints
            .iter()
            .any(|l| l.event == "GhostEvent" && l.message.contains("no trigger")),
        "expected orphan toast warning: {lints:?}"
    );
    assert!(
        lints
            .iter()
            .any(|l| l.event == "DeleteItem" && l.message.contains("no confirmation guard")),
        "expected unguarded destructive event info: {lints:?}"
    );
}

#[test]
fn screen_presentation_and_overlay_actions_serde_roundtrip() {
    // Default Replace screen omits overlay fields from JSON (v2 byte stability).
    let page = Screen::start("Home");
    let page_json = serde_json::to_string(&page).unwrap();
    assert!(!page_json.contains("presentation"));
    assert!(!page_json.contains("dismiss_on_backdrop"));
    assert!(!page_json.contains("preview_underneath"));

    // Every presentation variant round-trips cleanly.
    let variants = [
        ScreenPresentation::Replace,
        ScreenPresentation::modal(),
        ScreenPresentation::Modal {
            max_width: Some(420.0),
            max_height: Some(360.0),
        },
        ScreenPresentation::sheet(),
        ScreenPresentation::Sheet {
            detent: Some(SheetDetent::Fraction(0.65)),
            grabber: false,
        },
        ScreenPresentation::Sheet {
            detent: Some(SheetDetent::Height(320.0)),
            grabber: true,
        },
        ScreenPresentation::drawer(DrawerEdgeKind::Trailing, 300.0),
        ScreenPresentation::Fullscreen,
    ];
    for pres in variants {
        let json = serde_json::to_string(&pres).unwrap();
        let back: ScreenPresentation = serde_json::from_str(&json).unwrap();
        assert_eq!(back, pres);
    }

    // New EventAction variants round-trip and format cleanly.
    let actions = [
        EventAction::navigate_back(),
        EventAction::present_overlay("SettingsSheet"),
        EventAction::present_overlay_as(
            "Details",
            Some(ScreenPresentation::drawer(DrawerEdgeKind::Leading, 280.0)),
        ),
        EventAction::dismiss_overlay(),
    ];
    for act in actions {
        let json = serde_json::to_string(&act).unwrap();
        let back: EventAction = serde_json::from_str(&json).unwrap();
        assert_eq!(back, act);
    }
    assert_eq!(EventAction::navigate_back().to_string(), "\u{2190} Back");
    assert_eq!(
        EventAction::present_overlay("Filters").to_string(),
        "\u{229E} Filters"
    );
    assert_eq!(
        EventAction::dismiss_overlay().to_string(),
        "\u{2715} Dismiss Overlay"
    );
}

#[test]
fn overlay_refs_rename_underneath_and_dismiss_lint() {
    let mut proj = Project::new("Overlays");
    let mut home = Screen::start("Home");
    let mut open_btn = WidgetNode::new(Widget::Button {
        text: "Open Sheet".to_string(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    open_btn
        .events
        .insert("on_click".into(), EventAction::present_overlay("Filters"));
    let mut broken_btn = WidgetNode::new(Widget::Button {
        text: "Ghost".to_string(),
        variant: ButtonVariant::Ghost,
        icon: None,
    });
    broken_btn
        .events
        .insert("on_click".into(), EventAction::present_overlay("Missing"));
    home.root.children.push(open_btn);
    home.root.children.push(broken_btn);

    let mut sheet = Screen::new_overlay("Filters", ScreenPresentation::sheet());
    sheet.preview_underneath = Some("Home".to_string());

    // Fullscreen overlay without backdrop dismiss and without DismissOverlay button → flagged.
    let mut locked = Screen::new("Onboarding");
    locked.presentation = ScreenPresentation::Fullscreen;

    proj.screens = vec![home, sheet, locked];

    // Overlay refs + broken refs
    let refs = proj.overlay_refs();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].target_screen_idx, Some(1));
    assert_eq!(refs[1].target_screen_idx, None);
    let broken = proj.broken_overlay_refs();
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].target_screen, "Missing");

    // Design lint catches Onboarding (no dismiss path) but not Filters (has Close button + backdrop).
    assert_eq!(
        proj.overlay_screens_without_dismiss(),
        vec!["Onboarding".to_string()]
    );

    // Renaming Filters updates PresentOverlay; renaming Home updates preview_underneath.
    assert!(proj.rename_screen("Filters", "FilterSheet"));
    assert!(proj.rename_screen("Home", "Dashboard"));
    assert_eq!(
        proj.screens[0].root.children[0].events.get("on_click"),
        Some(&EventAction::present_overlay("FilterSheet"))
    );
    assert_eq!(
        proj.screens[1].preview_underneath.as_deref(),
        Some("Dashboard")
    );
    assert_eq!(proj.resolve_preview_underneath(1), Some(0));
}

#[test]
fn node_states_serde_traversal_validation_and_helpers() {
    // State name validation
    assert!(validate_state_name("loading").is_ok());
    assert!(validate_state_name("empty_list").is_ok());
    assert!(validate_state_name("error404").is_ok());
    assert!(validate_state_name("").is_err());
    assert!(validate_state_name("_").is_err());
    assert!(validate_state_name("123bad").is_err());
    assert!(validate_state_name("default").is_err());
    assert!(validate_state_name("Default").is_err());
    assert!(validate_state_name("match").is_err());
    assert!(validate_state_name("has-dash").is_err());
    assert_eq!(state_variant_name("empty_list"), "EmptyList");
    assert_eq!(state_variant_name("loading"), "Loading");

    // Empty states are omitted from serialized JSON
    let plain = WidgetNode::new(Widget::Label {
        text: "Plain".into(),
    });
    let plain_json = serde_json::to_string(&plain).unwrap();
    assert!(!plain_json.contains("\"states\""));

    // Stateful node with cloned variant + modified variant
    let mut card = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Task Card")
        .with_child(WidgetNode::new(Widget::Label {
            text: "Loaded".into(),
        }));
    let card_id = card.id.0.clone();

    let loading = card.clone_as_state_variant();
    let loading_id = loading.id.0.clone();
    assert_ne!(loading_id, card_id);
    assert!(loading.states.is_empty());
    card.states.insert("loading".to_string(), loading);
    assert!(
        !card.is_state_modified("loading"),
        "fresh clone should match default"
    );

    let retry_btn = WidgetNode::new(Widget::Button {
        text: "Retry".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    })
    .with_event("on_click", "RetryTasks")
    .with_navigation("on_submit", "Details");
    let retry_id = retry_btn.id.0.clone();
    let error_variant = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Task Card")
        .with_child(retry_btn);
    let error_id = error_variant.id.0.clone();
    card.states.insert("error".to_string(), error_variant);
    assert!(card.is_state_modified("error"));

    // Round-trip JSON
    let json = serde_json::to_string(&card).unwrap();
    assert!(json.contains("\"states\""));
    let decoded: WidgetNode = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, card);

    // Traversal across states
    let mut proj = Project::new("StatesTest");
    proj.screens.push(Screen::new("Details"));
    proj.screens[0].root.children.push(card);

    assert!(proj.find_node(&loading_id).is_some());
    assert!(proj.find_node(&retry_id).is_some());
    assert!(proj.find_node_mut(&retry_id).is_some());
    assert!(proj.screens[0].root.all_ids().contains(&retry_id));
    assert!(proj.screens[0].root.is_ancestor_of(&retry_id));
    assert_eq!(
        proj.screens[0]
            .root
            .find_state_root_owner(&error_id)
            .map(|(o, s)| (o.id.0.as_str(), s)),
        Some((card_id.as_str(), "error"))
    );
    assert_eq!(
        proj.screens[0]
            .root
            .find_state_owner(&retry_id)
            .map(|(o, s)| (o.id.0.as_str(), s)),
        Some((card_id.as_str(), "error"))
    );
    assert_eq!(proj.screens[0].root.state_nesting_depth(&retry_id), 1);

    // Project-level queries traverse state variants
    assert!(proj.widget_fired_events().contains("RetryTasks"));
    assert_eq!(proj.nav_edges().len(), 1);
    assert!(proj.search("Retry").iter().any(|h| h.node_id == retry_id));

    assert!(proj.rename_screen("Details", "TaskDetails"));
    assert!(proj.broken_nav_refs().is_empty());
    assert_eq!(
        proj.find_node(&retry_id).unwrap().events.get("on_submit"),
        Some(&EventAction::navigate_to("TaskDetails"))
    );

    // Deep clone assigns fresh IDs across states too
    let cloned_root = proj.screens[0].root.deep_clone();
    let orig_ids: HashSet<String> = proj.screens[0].root.all_ids().into_iter().collect();
    for id in cloned_root.all_ids() {
        assert!(!orig_ids.contains(&id), "cloned ID {id} collided");
    }
}

#[test]
fn responsive_breakpoints_overrides_and_artboards_roundtrip() {
    let bp = ProjectBreakpoints::default();
    assert!(bp.is_default());
    assert_eq!(bp.classify(390.0), ResponsiveSizeClass::Compact);
    assert_eq!(bp.classify(599.9), ResponsiveSizeClass::Compact);
    assert_eq!(bp.classify(600.0), ResponsiveSizeClass::Regular);
    assert_eq!(bp.classify(880.0), ResponsiveSizeClass::Regular);
    assert_eq!(bp.classify(1023.9), ResponsiveSizeClass::Regular);
    assert_eq!(bp.classify(1024.0), ResponsiveSizeClass::Expanded);
    assert_eq!(bp.classify(1280.0), ResponsiveSizeClass::Expanded);

    // Default project omits all §1.10 keys for clean JSON
    let clean = Project::new("Clean");
    let clean_json = serde_json::to_string(&clean).unwrap();
    assert!(!clean_json.contains("breakpoints"));
    assert!(!clean_json.contains("artboards"));
    assert!(!clean_json.contains("responsive"));

    // Sparse responsive overrides resolve cleanly and prune when cleared
    let mut row = WidgetNode::new(Widget::HStack { gap: Some(16.0) });
    row.style.padding = Some(Edges::Uniform(24.0));
    row.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
        ov.direction = Some(StackDirection::Vertical);
        ov.gap = Some(8.0);
        ov.style.padding = Some(Edges::Uniform(12.0));
    });
    assert!(row.has_responsive_overrides());
    assert!(row.has_override_for(ResponsiveSizeClass::Compact));
    assert!(!row.has_override_for(ResponsiveSizeClass::Expanded));
    assert_eq!(
        row.effective_widget(ResponsiveSizeClass::Compact).as_ref(),
        &Widget::VStack { gap: Some(8.0) }
    );
    assert_eq!(
        row.effective_widget(ResponsiveSizeClass::Regular).as_ref(),
        &Widget::HStack { gap: Some(16.0) }
    );
    assert_eq!(
        row.effective_style(ResponsiveSizeClass::Compact).padding,
        Some(Edges::Uniform(12.0))
    );
    assert_eq!(
        row.effective_style(ResponsiveSizeClass::Regular).padding,
        Some(Edges::Uniform(24.0))
    );

    // Visibility varies responsively
    let mut sidebar = WidgetNode::new(Widget::Label { text: "Nav".into() });
    sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
        ov.hidden = Some(true);
    });
    assert!(sidebar.is_hidden_at(ResponsiveSizeClass::Compact));
    assert!(!sidebar.is_hidden_at(ResponsiveSizeClass::Regular));
    assert!(sidebar.visibility_varies_responsively());
    assert!(!sidebar.is_hidden_everywhere());

    // Pruning empty overrides keeps the map empty
    sidebar.edit_responsive_override(ResponsiveSizeClass::Compact, |ov| {
        ov.hidden = None;
    });
    assert!(!sidebar.has_responsive_overrides());

    // Multi-artboards, custom presets, custom breakpoints, min window size round-trip
    let mut proj = Project::new("ResponsiveApp");
    proj.breakpoints = ProjectBreakpoints {
        compact: 540.0,
        expanded: 1120.0,
    };
    proj.min_window_size = Some([320.0, 480.0]);
    proj.custom_presets.push(CustomPreset {
        name: "Kiosk".into(),
        width: 1080.0,
        height: 1920.0,
    });
    proj.materialize_artboards(0);
    proj.artboards
        .push(Artboard::new("iPhone 16", 393.0, 852.0));
    proj.screens[0].root.children.push(row);

    let encoded = serde_json::to_string(&proj).unwrap();
    let decoded: Project = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, proj);

    // Preset matching + snapping to breakpoint & preset within 8px
    assert_eq!(
        proj.match_preset_name(852.0, 393.0).as_deref(),
        Some("iPhone 16 (Landscape)")
    );
    assert_eq!(
        proj.match_preset_name(1080.0, 1920.0).as_deref(),
        Some("Kiosk")
    );
    let (snapped_bp, bp_lbl) = proj.snap_artboard_width(545.0, 8.0);
    assert_eq!(snapped_bp, 540.0);
    assert!(bp_lbl.unwrap().contains("Compact"));
    let (snapped_dev, dev_lbl) = proj.snap_artboard_width(396.0, 8.0);
    assert_eq!(snapped_dev, 393.0);
    assert_eq!(dev_lbl.as_deref(), Some("iPhone 16"));
}

#[test]
fn repeater_sample_data_and_binding_resolution() {
    let lbl = WidgetNode::new(Widget::Label {
        text: "Static".into(),
    })
    .with_binding("text", "item.meta.title");
    let lbl_id = lbl.id.0.clone();

    let rep_node = WidgetNode::new(Widget::VStack { gap: Some(8.0) })
        .with_repeater(RepeaterBinding {
            collection: "state.rows".into(),
            item_var: "item".into(),
            key: Some("id".into()),
            sample_data: Some(vec![
                serde_json::json!({ "id": "r1", "meta": { "title": "First" } }),
                serde_json::json!({ "id": "r2", "meta": { "title": "Second" } }),
            ]),
            sample_count: 5,
        })
        .with_child(lbl.clone());
    let rep_id = rep_node.id.0.clone();

    let rep = rep_node.repeater.as_ref().unwrap();
    assert_eq!(rep.preview_len(), 5);
    assert_eq!(rep.sample_field_names(), vec!["id", "meta"]);
    assert!(rep_node.ancestor_repeater(&rep_id).is_none());
    assert_eq!(
        rep_node
            .ancestor_repeater(&lbl_id)
            .map(|r| r.item_var.as_str()),
        Some("item")
    );

    let resolved_sample = resolve_bound_widget(&lbl, "item", rep.sample_item(1), 1).expect("bound");
    assert_eq!(
        resolved_sample,
        Widget::Label {
            text: "Second".into()
        }
    );

    let resolved_placeholder = resolve_bound_widget(&lbl, "item", None, 2).expect("placeholder");
    assert_eq!(
        resolved_placeholder,
        Widget::Label {
            text: "Item 3".into()
        }
    );

    // Round-trip serialization preserves sample_data, bindings, and item_args.
    let mut btn = WidgetNode::new(Widget::Button {
        text: "Go".into(),
        variant: ButtonVariant::Primary,
        icon: None,
    });
    btn.events.insert(
        "on_click".into(),
        EventAction::handler_with_args("SelectRow", vec!["item.id".into()]),
    );
    let root = rep_node.with_child(btn);
    let json = serde_json::to_string(&root).unwrap();
    let back: WidgetNode = serde_json::from_str(&json).unwrap();
    assert_eq!(back, root);
}

#[test]
fn node_style_borders_preserve_legacy_uniform_json_and_roundtrip_per_edge() {
    // Legacy project JSON with bare scalar border_width and bare string border_color.
    let legacy_json = r##"{"border_width":1.0,"border_color":"#D0D0D8"}"##;
    let legacy: NodeStyle = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(legacy.border_width, Some(Edges::Uniform(1.0)));
    assert_eq!(
        legacy.border_color,
        Some(BorderColors::Uniform(ColorValue::hex("#D0D0D8")))
    );
    // Re-serializing uniform borders keeps the exact legacy compact format.
    assert_eq!(serde_json::to_string(&legacy).unwrap(), legacy_json);

    // Per-edge widths and colors round-trip cleanly.
    let per_edge = NodeStyle {
        border_width: Some(Edges::Individual {
            top: 1.0,
            right: 0.0,
            bottom: 0.0,
            left: 5.0,
        }),
        border_color: Some(BorderColors::Individual {
            top: Some(ColorValue::hex("#D0D0D8")),
            right: None,
            bottom: None,
            left: Some(ColorValue::hex("#3B82F6")),
        }),
        ..NodeStyle::default()
    };
    let encoded = serde_json::to_string(&per_edge).unwrap();
    let decoded: NodeStyle = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, per_edge);
}

#[test]
fn node_style_control_size_roundtrips_and_merges() {
    let base = NodeStyle {
        control_size: Some(ControlSize::Small),
        ..NodeStyle::default()
    };
    let json = serde_json::to_string(&base).unwrap();
    assert_eq!(json, r#"{"control_size":"small"}"#);
    let back: NodeStyle = serde_json::from_str(&json).unwrap();
    assert_eq!(back, base);

    let ov = NodeStyle {
        control_size: Some(ControlSize::Large),
        ..NodeStyle::default()
    };
    assert_eq!(base.merged_with(&ov).control_size, Some(ControlSize::Large));
    assert_eq!(
        base.merged_with(&NodeStyle::default()).control_size,
        Some(ControlSize::Small)
    );
}

#[test]
fn image_animation_fields_are_backwards_compatible_and_omit_defaults() {
    // Legacy Widget::Image JSON without `playing` or `loop_mode` still loads with defaults.
    let legacy = r#"{"type":"Image","source":"assets/hero.png","alt":"Hero"}"#;
    let decoded: Widget = serde_json::from_str(legacy).unwrap();
    assert_eq!(
        decoded,
        Widget::Image {
            source: "assets/hero.png".into(),
            fit: None,
            alt: "Hero".into(),
            tint: None,
            corner_radius: None,
            playing: true,
            loop_mode: None,
        }
    );
    let reserialized = serde_json::to_string(&decoded).unwrap();
    assert!(
        !reserialized.contains("playing") && !reserialized.contains("loop_mode"),
        "default playback fields should be omitted from JSON: {reserialized}"
    );

    // Non-default animation settings round-trip cleanly.
    let custom = Widget::Image {
        source: "assets/loader.gif".into(),
        fit: Some(ImageFit::Contain),
        alt: "Loading".into(),
        tint: None,
        corner_radius: None,
        playing: false,
        loop_mode: Some(ImageLoopMode::Repeat(3)),
    };
    let json = serde_json::to_string(&custom).unwrap();
    assert!(json.contains("\"playing\":false"));
    let back: Widget = serde_json::from_str(&json).unwrap();
    assert_eq!(back, custom);
}

#[test]
fn texture_mask_style_round_trips_omits_defaults_and_merges() {
    // NodeStyle with no texture_mask omits the field entirely.
    let empty = NodeStyle::default();
    let empty_json = serde_json::to_string(&empty).unwrap();
    assert!(!empty_json.contains("texture_mask"));

    // Default TextureMaskStyle omits fit/mode/offset/invert/blur_radius.
    let minimal = NodeStyle {
        texture_mask: Some(TextureMaskStyle::new("assets/circle.png")),
        ..NodeStyle::default()
    };
    let min_json = serde_json::to_string(&minimal).unwrap();
    assert!(min_json.contains("\"texture_mask\""));
    assert!(min_json.contains("\"source\":\"assets/circle.png\""));
    assert!(!min_json.contains("\"fit\""));
    assert!(!min_json.contains("\"mode\""));
    assert!(!min_json.contains("\"offset\""));
    assert!(!min_json.contains("\"invert\""));
    assert!(!min_json.contains("\"blur_radius\""));
    let decoded_min: NodeStyle = serde_json::from_str(&min_json).unwrap();
    assert_eq!(decoded_min, minimal);
    assert!(
        decoded_min
            .texture_mask
            .as_ref()
            .unwrap()
            .is_default_config()
    );

    // Full non-default TextureMaskStyle round-trips and overrides in merged_with.
    let custom = TextureMaskStyle {
        source: "assets/fade.png".into(),
        fit: TextureMaskFit::Contain,
        mode: TextureMaskMode::Luminance,
        offset: [12.0, -8.0],
        invert: true,
        blur_radius: 10.0,
    };
    assert!(!custom.is_default_config());
    let styled = NodeStyle {
        texture_mask: Some(custom.clone()),
        ..NodeStyle::default()
    };
    let full_json = serde_json::to_string(&styled).unwrap();
    let decoded_full: NodeStyle = serde_json::from_str(&full_json).unwrap();
    assert_eq!(decoded_full, styled);

    let merged = minimal.merged_with(&styled);
    assert_eq!(merged.texture_mask, Some(custom));
    let keep_base = styled.merged_with(&NodeStyle::default());
    assert_eq!(keep_base.texture_mask, styled.texture_mask);

    // Validation catches out-of-range blur_radius (> MAX_MASK_BLUR_RADIUS).
    let mut bad_project = Project::new("Mask Validation");
    bad_project.screens[0].root.style.texture_mask = Some(TextureMaskStyle {
        source: "assets/fade.png".into(),
        blur_radius: lumina::MAX_MASK_BLUR_RADIUS + 1.0,
        ..TextureMaskStyle::default()
    });
    let err = crate::validation::validate(&bad_project).unwrap_err();
    assert!(
        err.problems
            .iter()
            .any(|p| p.issue.contains("texture_mask.blur_radius")),
        "expected blur_radius validation error: {:?}",
        err.problems
    );
}

#[test]
fn window_chrome_and_system_prefs_round_trip_omit_defaults_and_validate() {
    use crate::description::{
        DEFAULT_TRAFFIC_LIGHT_INSET, ScreenPresentation, WindowBackdrop, WindowChrome,
    };

    // Default Project omits window_chrome, follow_system_accent, and follow_system_text_scale.
    let default_proj = Project::new("Clean Defaults");
    assert!(default_proj.window_chrome.is_default());
    assert!(!default_proj.follow_system_accent);
    assert!(default_proj.follow_system_text_scale);
    assert!(default_proj.window_chrome.to_macos_chrome().is_none());
    let default_json = serde_json::to_string(&default_proj).unwrap();
    assert!(
        !default_json.contains("window_chrome"),
        "default project JSON must omit window_chrome: {default_json}"
    );
    assert!(
        !default_json.contains("follow_system_accent"),
        "default project JSON must omit follow_system_accent: {default_json}"
    );
    assert!(
        !default_json.contains("follow_system_text_scale"),
        "default project JSON must omit follow_system_text_scale: {default_json}"
    );

    // Default secondary Window screen omits `chrome`.
    let default_win = ScreenPresentation::window();
    let default_win_json = serde_json::to_string(&default_win).unwrap();
    assert!(
        !default_win_json.contains("\"chrome\""),
        "default Window presentation must omit chrome: {default_win_json}"
    );

    // Non-default primary + secondary chrome & system preferences round-trip cleanly.
    let mut custom = Project::new("Chrome & Prefs");
    custom.window_chrome = WindowChrome {
        unified_titlebar: true,
        traffic_light_inset: Some([18.0, 16.0]),
        backdrop: WindowBackdrop::Sidebar,
        floating_utility: false,
    };
    custom.follow_system_accent = true;
    custom.follow_system_text_scale = false;
    assert!(custom.is_primary_window_transparent());

    let mut utility = Screen::new("Inspector");
    utility.use_shell = false;
    utility.presentation = ScreenPresentation::Window {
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
            traffic_light_inset: None,
            backdrop: WindowBackdrop::Hud,
            floating_utility: true,
        },
    };
    assert!(utility.presentation.is_transparent_window());
    custom.screens.push(utility);

    let json = serde_json::to_string_pretty(&custom).unwrap();
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(back, custom);
    assert!(crate::validation::validate(&back).is_ok());

    // `to_macos_chrome` maps titlebar, inset, vibrancy, and floating utility accurately.
    let primary_mc = back
        .window_chrome
        .to_macos_chrome()
        .expect("primary chrome");
    assert_eq!(
        primary_mc
            .titlebar
            .as_ref()
            .and_then(|t| t.traffic_light_inset),
        Some([18.0, 16.0])
    );
    assert_eq!(
        primary_mc.vibrancy.map(|v| v.material),
        Some(lumina::MacosVibrancyMaterial::Sidebar)
    );
    assert!(primary_mc.utility.is_none());

    let sec_chrome = back.screens[1]
        .presentation
        .window_chrome()
        .expect("window chrome");
    assert_eq!(
        sec_chrome.effective_traffic_light_inset(),
        DEFAULT_TRAFFIC_LIGHT_INSET
    );
    let sec_mc = sec_chrome.to_macos_chrome().expect("secondary chrome");
    assert!(
        sec_mc
            .titlebar
            .as_ref()
            .is_some_and(|t| t.full_size_content)
    );
    assert_eq!(
        sec_mc.vibrancy.map(|v| v.material),
        Some(lumina::MacosVibrancyMaterial::HudWindow)
    );
    assert_eq!(
        sec_mc.utility.map(|u| u.level),
        Some(lumina::MacosWindowLevel::Floating)
    );

    // Validation catches negative / non-finite / out-of-range traffic-light insets.
    let mut bad = Project::new("Bad Inset");
    bad.window_chrome.unified_titlebar = true;
    bad.window_chrome.traffic_light_inset = Some([-2.0, 600.0]);
    let err = crate::validation::validate(&bad).unwrap_err();
    assert!(
        err.problems
            .iter()
            .any(|p| p.issue.contains("window_chrome.traffic_light_inset.x")),
        "expected x inset validation error: {:?}",
        err.problems
    );
    assert!(
        err.problems
            .iter()
            .any(|p| p.issue.contains("window_chrome.traffic_light_inset.y")),
        "expected y inset validation error: {:?}",
        err.problems
    );
}
