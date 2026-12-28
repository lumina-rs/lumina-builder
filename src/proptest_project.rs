//! Stateful property tests for `lumina-builder`'s `Project` model, validation,
//! undo/redo history, `.lumina` JSON round-tripping, and deterministic Rust
//! export codegen.

use proptest::prelude::*;

use crate::description::{
    BackfaceVisibilityKind, ButtonVariant, NodeStyle, Project, ProjectClosePolicy,
    ResponsiveOverride, ResponsiveSizeClass, Screen, ScreenPresentation, TransformStyleKind,
    Widget, WidgetNode,
};
use crate::export;
use crate::undo::UndoStack;
use crate::validation::validate;

fn proptest_config(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(default_cases);
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

#[derive(Debug, Clone)]
enum ProjectOp {
    AddButton {
        text: String,
        variant_idx: u8,
    },
    AddLabel {
        text: String,
    },
    AddToggle {
        label: String,
        on: bool,
    },
    AddNestedPanel {
        title: String,
    },
    AddScreen {
        name: String,
    },
    AddWindowScreen {
        name: String,
        open_on_launch: bool,
        allow_multiple: bool,
    },
    Add3dCard {
        perspective: Option<f32>,
        origin_x: f32,
        origin_y: f32,
        preserve_3d: bool,
        rx: f32,
        ry: f32,
        rz: f32,
        tz: f32,
        backface_hidden: bool,
    },
    ToggleClosePolicy,
    RenameProject(String),
    RemoveLastWidget,
    Undo,
    Redo,
}

fn safe_text() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("Save".to_owned()),
        Just("Cancel".to_owned()),
        Just("Hello \"World\" \\ line".to_owned()),
        Just("日本語ラベル".to_owned()),
        "[A-Za-z0-9 _-]{1,20}",
    ]
}

fn project_op_strategy() -> impl Strategy<Value = ProjectOp> {
    prop_oneof![
        4 => (safe_text(), 0u8..4).prop_map(|(text, variant_idx)| ProjectOp::AddButton {
            text,
            variant_idx,
        }),
        4 => safe_text().prop_map(|text| ProjectOp::AddLabel { text }),
        3 => (safe_text(), any::<bool>()).prop_map(|(label, on)| ProjectOp::AddToggle { label, on }),
        3 => safe_text().prop_map(|title| ProjectOp::AddNestedPanel { title }),
        2 => "[A-Z][a-zA-Z0-9]{1,12}".prop_map(|name| ProjectOp::AddScreen { name }),
        2 => (
            "[A-Z][a-zA-Z0-9]{1,10}",
            any::<bool>(),
            any::<bool>(),
        )
            .prop_map(|(name, open_on_launch, allow_multiple)| {
                ProjectOp::AddWindowScreen {
                    name,
                    open_on_launch,
                    allow_multiple,
                }
            }),
        2 => (
            prop::option::of(prop_oneof![Just(500.0f32), Just(800.0f32), Just(1200.0f32)]),
            0u8..=10,
            0u8..=10,
            any::<bool>(),
            -90i16..=90,
            -180i16..=180,
            -90i16..=90,
            -120i16..=120,
            any::<bool>(),
        )
            .prop_map(
                |(perspective, ox, oy, preserve_3d, rx, ry, rz, tz, backface_hidden)| {
                    ProjectOp::Add3dCard {
                        perspective,
                        origin_x: f32::from(ox) / 10.0,
                        origin_y: f32::from(oy) / 10.0,
                        preserve_3d,
                        rx: f32::from(rx),
                        ry: f32::from(ry),
                        rz: f32::from(rz),
                        tz: f32::from(tz),
                        backface_hidden,
                    }
                },
            ),
        1 => Just(ProjectOp::ToggleClosePolicy),
        2 => "[A-Za-z][A-Za-z0-9 _-]{1,16}".prop_map(ProjectOp::RenameProject),
        3 => Just(ProjectOp::RemoveLastWidget),
        3 => Just(ProjectOp::Undo),
        3 => Just(ProjectOp::Redo),
    ]
}

fn variant_from_idx(idx: u8) -> ButtonVariant {
    match idx % 4 {
        0 => ButtonVariant::Primary,
        1 => ButtonVariant::Secondary,
        2 => ButtonVariant::Ghost,
        _ => ButtonVariant::Danger,
    }
}

proptest! {
    #![proptest_config(proptest_config(96))]

    /// 1. Randomized valid project mutations + undo/redo preserve validation,
    ///    lossless `.lumina` JSON round-trip, and deterministic Rust codegen.
    #[test]
    fn project_mutations_round_trip_and_export_deterministically(
        ops in prop::collection::vec(project_op_strategy(), 1..25)
    ) {
        let mut project = Project::new("PropTestApp");
        let mut undo = UndoStack::new();

        for op in ops {
            match op {
                ProjectOp::AddButton { text, variant_idx } => {
                    undo.push(project.clone());
                    let node = WidgetNode::new(Widget::Button {
                        text,
                        variant: variant_from_idx(variant_idx),
                        icon: None,
                    });
                    if let Some(screen) = project.screens.first_mut() {
                        screen.root.children.push(node);
                    }
                }
                ProjectOp::AddLabel { text } => {
                    undo.push(project.clone());
                    let node = WidgetNode::new(Widget::Label { text });
                    if let Some(screen) = project.screens.first_mut() {
                        screen.root.children.push(node);
                    }
                }
                ProjectOp::AddToggle { label, on } => {
                    undo.push(project.clone());
                    let node = WidgetNode::new(Widget::Toggle { label, on });
                    if let Some(screen) = project.screens.first_mut() {
                        screen.root.children.push(node);
                    }
                }
                ProjectOp::AddNestedPanel { title } => {
                    undo.push(project.clone());
                    let mut panel = WidgetNode::new(Widget::Panel { glass: Some(8.0) });
                    panel.children.push(WidgetNode::new(Widget::Label { text: title }));
                    if let Some(screen) = project.screens.first_mut() {
                        screen.root.children.push(panel);
                    }
                }
                ProjectOp::AddScreen { name } => {
                    // Keep screen names unique as the builder requires.
                    if project.screens.len() < 6
                        && !project.screens.iter().any(|s| s.name == name)
                    {
                        undo.push(project.clone());
                        project.screens.push(Screen::new(&name));
                    }
                }
                ProjectOp::AddWindowScreen {
                    name,
                    open_on_launch,
                    allow_multiple,
                } => {
                    if project.screens.len() < 6
                        && !project.screens.iter().any(|s| s.name == name)
                    {
                        undo.push(project.clone());
                        let mut screen = Screen::new(&name);
                        screen.use_shell = false;
                        screen.presentation = ScreenPresentation::Window {
                            title: Some(format!("{name} Window")),
                            open_on_launch,
                            allow_multiple,
                            resizable: true,
                            decorations: true,
                            transparent: false,
                            min_width: Some(320.0),
                            min_height: Some(240.0),
                            max_width: None,
                            max_height: None,
                            chrome: crate::description::WindowChrome::default(),
                        };
                        project.screens.push(screen);
                    }
                }
                ProjectOp::Add3dCard {
                    perspective,
                    origin_x,
                    origin_y,
                    preserve_3d,
                    rx,
                    ry,
                    rz,
                    tz,
                    backface_hidden,
                } => {
                    undo.push(project.clone());
                    let mut card = WidgetNode::new(Widget::Panel { glass: Some(12.0) });
                    card.style = NodeStyle {
                        perspective,
                        perspective_origin: perspective.map(|_| [origin_x, origin_y]),
                        transform_style: preserve_3d.then_some(TransformStyleKind::Preserve3d),
                        rotation_y_deg: (ry != 0.0).then_some(ry),
                        ..NodeStyle::default()
                    };
                    let mut badge = WidgetNode::new(Widget::Label {
                        text: "3D Layer".into(),
                    });
                    badge.style = NodeStyle {
                        rotation_x_deg: (rx != 0.0).then_some(rx),
                        rotation_z_deg: (rz != 0.0).then_some(rz),
                        translate_z: (tz != 0.0).then_some(tz),
                        backface_visibility: backface_hidden
                            .then_some(BackfaceVisibilityKind::Hidden),
                        ..NodeStyle::default()
                    };
                    badge = badge.with_responsive(
                        ResponsiveSizeClass::Compact,
                        ResponsiveOverride {
                            style: NodeStyle {
                                translate_z: Some(0.0),
                                ..NodeStyle::default()
                            },
                            ..ResponsiveOverride::default()
                        },
                    );
                    card.children.push(badge);
                    if let Some(screen) = project.screens.first_mut() {
                        screen.root.children.push(card);
                    }
                }
                ProjectOp::ToggleClosePolicy => {
                    undo.push(project.clone());
                    project.close_policy = match project.close_policy {
                        ProjectClosePolicy::ExitOnPrimaryClose => {
                            ProjectClosePolicy::ExitWhenAllClosed
                        }
                        ProjectClosePolicy::ExitWhenAllClosed => {
                            ProjectClosePolicy::ExitOnPrimaryClose
                        }
                    };
                }
                ProjectOp::RenameProject(name) => {
                    undo.push(project.clone());
                    project.metadata.name = name;
                }
                ProjectOp::RemoveLastWidget => {
                    let can_pop = project
                        .screens
                        .first()
                        .is_some_and(|s| !s.root.children.is_empty());
                    if can_pop {
                        undo.push(project.clone());
                        if let Some(screen) = project.screens.first_mut() {
                            screen.root.children.pop();
                        }
                    }
                }
                ProjectOp::Undo => {
                    if let Some(prev) = undo.undo(project.clone()) {
                        project = prev;
                    }
                }
                ProjectOp::Redo => {
                    if let Some(next) = undo.redo(project.clone()) {
                        project = next;
                    }
                }
            }

            // Every valid editor state must pass `validate()`.
            prop_assert!(
                validate(&project).is_ok(),
                "valid project mutation failed validation: {:?}",
                validate(&project)
            );
        }

        // Lossless `.lumina` JSON round-trip.
        let json = serde_json::to_string_pretty(&project).expect("serialize project");
        let parsed: Project = serde_json::from_str(&json).expect("deserialize project");
        prop_assert_eq!(&parsed, &project);
        prop_assert!(validate(&parsed).is_ok());

        // Deterministic Rust codegen: generating twice produces identical files.
        let export1 = export::generate(&project).expect("first export");
        let export2 = export::generate(&parsed).expect("second export");
        prop_assert_eq!(export1.crate_name, export2.crate_name);
        prop_assert_eq!(export1.cargo_toml, export2.cargo_toml);
        prop_assert_eq!(export1.index_html, export2.index_html);
        prop_assert_eq!(export1.gitignore, export2.gitignore);
        prop_assert_eq!(export1.ui_rs, export2.ui_rs);
        prop_assert_eq!(export1.app_rs, export2.app_rs);
        prop_assert_eq!(export1.main_rs, export2.main_rs);
        prop_assert_eq!(export1.slots_rs, export2.slots_rs);
        prop_assert_eq!(export1.required_ui_features, export2.required_ui_features);
    }

    /// 2. Corrupted / out-of-bounds projects (negative screen dimensions,
    ///    non-finite values, absurd schema versions) are always rejected with
    ///    structured `InvalidProject` errors — zero panics.
    #[test]
    fn invalid_projects_are_rejected_without_panic(
        bad_width in prop_oneof![
            Just(-10.0f32),
            Just(0.0f32),
            Just(f32::NAN),
            Just(f32::INFINITY),
            Just(1e12f32),
        ],
        bad_schema in prop_oneof![Just(0u32), Just(999u32)],
    ) {
        let mut p1 = Project::new("BadSize");
        p1.screens[0].width = bad_width;
        prop_assert!(validate(&p1).is_err(), "expected invalid screen width {bad_width} to fail validate");

        let mut p2 = Project::new("BadSchema");
        p2.version = bad_schema;
        prop_assert!(validate(&p2).is_err(), "expected invalid version {bad_schema} to fail validate");
    }
}
