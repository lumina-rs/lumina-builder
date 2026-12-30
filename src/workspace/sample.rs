//! Built-in Taskflow sample project shown on first launch and via File -> Open Sample.

use std::collections::BTreeMap;

use lumina::{Color, Material, Shadow};

use crate::description::{
    AlignItems, AppTheme, AppearanceMode, BadgeVariant, ButtonVariant, ComponentDef, ComponentId,
    ComponentPropDef, ComponentPropKind, ComponentPropValue, ConfirmationGuard, Dimension, Edges,
    EventAction, FontWeight, GuardVariant, JustifyContent, KeyboardShortcut, NavMode,
    NavTransitionKind, NodeStyle, Project, RepeaterBinding, ResponsiveOverride,
    ResponsiveSizeClass, Screen, ScreenPresentation, ShortcutModifier, StackDirection,
    TextTier as DescTextTier, ToastReaction, ToastVariant as DescToastVariant, TooltipConfig,
    TooltipPlacement, ValidationRule, ValidationTrigger, ValidationType, Widget, WidgetNode,
};
use crate::materials::{MaterialDef, MaterialPreset, MaterialRef};

// =============================================================================
// Sample Design
// =============================================================================

/// Default desktop artboard dimensions for the built-in Taskflow sample.
pub(super) const SAMPLE_SCREEN_WIDTH: f32 = 880.0;
pub(super) const SAMPLE_SCREEN_HEIGHT: f32 = 620.0;

/// Creates the built-in flagship Taskflow sample project — a responsive
/// multi-screen task manager (`Dashboard`, `Tasks`, `Settings`, plus the
/// `New Task` modal overlay) showcasing reusable components, adaptive theming,
/// materials, responsive breakpoints, named widget states, repeaters, tooltips,
/// validation, toast reactions, confirmation guards, and keyboard shortcuts.
pub fn sample_project() -> Project {
    let mut project = Project::new("Taskflow");
    project.metadata.description =
        "Responsive multi-screen task manager showcasing Lumina Builder features.".into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);

    // Reusable scheme-neutral card surface referenced by Taskflow list panels.
    // Opaque (no backdrop blur or fill gradient) so Panel::material preserves
    // the active light/dark theme surface without spending backdrop passes.
    let surface_card = Material::new()
        .border(1.0, Color::srgba(0.50, 0.56, 0.68, 0.20))
        .box_shadow(vec![
            Shadow {
                offset: [0.0, 1.0],
                blur: 3.0,
                spread: 0.0,
                color: Color::BLACK.with_alpha(0.10),
                inset: false,
            },
            Shadow {
                offset: [0.0, 8.0],
                blur: 20.0,
                spread: 0.0,
                color: Color::BLACK.with_alpha(0.12),
                inset: false,
            },
        ]);
    project.materials.insert(
        "Surface Card".into(),
        MaterialDef {
            config: surface_card.to_config(),
            base_preset: Some(MaterialPreset::ElevatedCard),
        },
    );

    // Project-level toast reactions.
    project.toast_reactions.insert(
        "create_task".into(),
        ToastReaction {
            text: "Task added to Sprint 14".into(),
            variant: DescToastVariant::Success,
            duration_secs: 3.5,
            action: None,
        },
    );
    project.toast_reactions.insert(
        "toggle_task".into(),
        ToastReaction {
            text: "Task status updated".into(),
            variant: DescToastVariant::Info,
            duration_secs: 2.5,
            action: None,
        },
    );
    project.toast_reactions.insert(
        "save_settings".into(),
        ToastReaction {
            text: "Settings saved".into(),
            variant: DescToastVariant::Success,
            duration_secs: 3.5,
            action: None,
        },
    );
    project.toast_reactions.insert(
        "reset_preferences".into(),
        ToastReaction {
            text: "Preferences reset to defaults".into(),
            variant: DescToastVariant::Warning,
            duration_secs: 4.0,
            action: None,
        },
    );

    // Destructive confirmation guard for resetting preferences.
    project.confirmation_guards.insert(
        "reset_preferences".into(),
        ConfirmationGuard {
            title: "Reset Preferences?".into(),
            message:
                "Restore all Taskflow preferences and notification settings to their defaults."
                    .into(),
            variant: GuardVariant::Confirm,
            confirm_label: Some("Reset".into()),
            cancel_label: Some("Cancel".into()),
            destructive: true,
            cancel_event: None,
        },
    );

    // App-level keyboard shortcuts.
    project.keyboard_shortcuts.push(KeyboardShortcut::new(
        "n",
        vec![ShortcutModifier::Cmd],
        "create_task",
    ));
    project.keyboard_shortcuts.push(KeyboardShortcut::new(
        "s",
        vec![ShortcutModifier::Cmd],
        "save_settings",
    ));

    let kpi_comp = kpi_card_component();
    let kpi_comp_id = kpi_comp.id.clone();
    project.components.push(kpi_comp);

    project.screens[0].name = "Dashboard".into();
    project.screens[0].is_start = true;
    project.screens[0].width = SAMPLE_SCREEN_WIDTH;
    project.screens[0].height = SAMPLE_SCREEN_HEIGHT;
    project.screens[0].root = dashboard_screen(&kpi_comp_id);

    let mut tasks = Screen::new("Tasks");
    tasks.width = SAMPLE_SCREEN_WIDTH;
    tasks.height = SAMPLE_SCREEN_HEIGHT;
    tasks.root = tasks_screen();
    project.screens.push(tasks);

    let mut settings = Screen::new("Settings");
    settings.width = SAMPLE_SCREEN_WIDTH;
    settings.height = SAMPLE_SCREEN_HEIGHT;
    settings.root = settings_screen();
    project.screens.push(settings);

    let mut new_task = Screen::new_overlay("New Task", ScreenPresentation::modal());
    new_task.width = SAMPLE_SCREEN_WIDTH;
    new_task.height = SAMPLE_SCREEN_HEIGHT;
    new_task.dismiss_on_backdrop = Some(true);
    new_task.preview_underneath = Some("Dashboard".into());
    new_task.root = new_task_overlay_screen();
    project.screens.push(new_task);

    // Responsive shared layout shell: slim sidebar on Regular/Expanded viewports,
    // collapsing to a compact bottom icon bar on Compact (mobile) viewports (§1.1).
    let mut shell = Screen::new("App Shell");
    shell.is_shell = true;
    shell.use_shell = false;
    shell.width = SAMPLE_SCREEN_WIDTH;
    shell.height = SAMPLE_SCREEN_HEIGHT;
    shell.root = app_shell_screen();
    project.screens.push(shell);

    project
}

// ── Sample screen builders ──────────────────────────────────────────────
//
// These build flat widget trees — exactly what the user would produce by
// dragging widgets onto the canvas and setting properties in the inspector.

fn with_nav(mut node: WidgetNode, event: &str, screen: &str, mode: NavMode) -> WidgetNode {
    // Sidebar tab resets cross-fade rather than sliding, showcasing per-edge transitions.
    let transition = match mode {
        NavMode::Reset => Some(NavTransitionKind::Fade),
        NavMode::Push | NavMode::Replace => None,
    };
    node.events.insert(
        event.to_string(),
        EventAction::navigate_to_configured(screen, mode, transition),
    );
    node
}

fn with_overlay(mut node: WidgetNode, event: &str, screen: &str) -> WidgetNode {
    node.events
        .insert(event.to_string(), EventAction::present_overlay(screen));
    node
}

fn with_dismiss(mut node: WidgetNode, event: &str) -> WidgetNode {
    node.events
        .insert(event.to_string(), EventAction::dismiss_overlay());
    node
}

fn compact_hidden() -> ResponsiveOverride {
    ResponsiveOverride {
        hidden: Some(true),
        ..Default::default()
    }
}

fn compact_visible() -> ResponsiveOverride {
    ResponsiveOverride {
        hidden: Some(false),
        ..Default::default()
    }
}

fn compact_full_width() -> ResponsiveOverride {
    ResponsiveOverride {
        style: NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            flex_grow: Some(0.0),
            flex_basis: Some(Dimension::Auto),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn kpi_card_component() -> ComponentDef {
    let mut comp = ComponentDef::new("KPI Card");
    comp.id = ComponentId("taskflow-kpi-card".into());
    comp.description =
        "Metric card with caption, headline value, and optional progress bar.".into();
    comp.width = 260.0;
    comp.height = 120.0;
    comp.props = vec![
        ComponentPropDef::string("caption", "Metric"),
        ComponentPropDef::string("metric", "0"),
        ComponentPropDef {
            name: "progress".into(),
            kind: ComponentPropKind::F32 {
                default: 0.5,
                min: Some(0.0),
                max: Some(1.0),
                step: Some(0.05),
            },
        },
        ComponentPropDef::bool("show_progress", true),
    ];
    comp.root = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("KPI Card")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(14.0)),
            material: Some(MaterialRef::Preset(MaterialPreset::ElevatedCard)),
            ..Default::default()
        })
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(6.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Metric".into(),
                    })
                    .with_binding("text", "props.caption")
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::Label { text: "0".into() })
                        .with_binding("text", "props.metric")
                        .with_style(NodeStyle {
                            text_tier: Some(DescTextTier::Title),
                            font_weight: Some(FontWeight::Bold),
                            ..Default::default()
                        }),
                )
                .with_child(
                    WidgetNode::new(Widget::ProgressBar {
                        value: 0.5,
                        label: None,
                        indeterminate: false,
                    })
                    .with_binding("value", "props.progress")
                    .with_binding("visible", "props.show_progress"),
                ),
        );
    comp
}

fn kpi_card_instance(
    component_id: &ComponentId,
    name: &str,
    caption: &str,
    metric: &str,
    progress: f32,
) -> WidgetNode {
    WidgetNode::new(Widget::ComponentInstance {
        component_id: component_id.clone(),
        overrides: BTreeMap::from([
            (
                "caption".into(),
                ComponentPropValue::String(caption.to_string()),
            ),
            (
                "metric".into(),
                ComponentPropValue::String(metric.to_string()),
            ),
            ("progress".into(), ComponentPropValue::F32(progress)),
        ]),
    })
    .with_name(name)
    .with_style(NodeStyle {
        flex_grow: Some(1.0),
        flex_basis: Some(Dimension::Px(0.0)),
        min_width: Some(Dimension::Px(0.0)),
        ..Default::default()
    })
    .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
}

fn dashboard_task_row(
    title: &str,
    checked: bool,
    status: &str,
    status_variant: BadgeVariant,
    tag: &str,
) -> WidgetNode {
    WidgetNode::new(Widget::HStack { gap: Some(10.0) })
        .with_name(title)
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            align_items: Some(AlignItems::Center),
            ..Default::default()
        })
        .with_child(
            WidgetNode::new(Widget::Checkbox {
                label: title.into(),
                checked,
            })
            .with_event("on_change", "toggle_dashboard_task"),
        )
        .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
        .with_child(WidgetNode::new(Widget::Badge {
            text: status.into(),
            variant: status_variant,
        }))
        .with_child(
            WidgetNode::new(Widget::Chip {
                text: tag.into(),
                selected: false,
            })
            .with_responsive(ResponsiveSizeClass::Compact, compact_hidden()),
        )
}

fn dashboard_screen(kpi_card_id: &ComponentId) -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(0.0) })
        .with_name("Dashboard")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        // ── Header ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    padding: Some(Edges::Individual {
                        top: 24.0,
                        right: 24.0,
                        bottom: 4.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 16.0,
                                right: 16.0,
                                bottom: 4.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Taskflow".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Title),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    }),
                )
                .with_child(WidgetNode::new(Widget::Badge {
                    text: "Pro".into(),
                    variant: BadgeVariant::Success,
                }))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Alex Chen".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    })
                    .with_responsive(ResponsiveSizeClass::Compact, compact_hidden()),
                )
                .with_child(
                    WidgetNode::new(Widget::Button {
                        text: "Settings".into(),
                        variant: ButtonVariant::Secondary,
                        icon: Some("lucide:settings".into()),
                    })
                    .with_navigation("on_click", "Settings")
                    .with_tooltip(TooltipConfig {
                        text: "Open workspace settings".into(),
                        shortcut: None,
                        placement: TooltipPlacement::Below,
                    }),
                ),
        )
        // ── Scrollable Body (Stats + Recent Tasks) ──────────────
        .with_child(
            WidgetNode::new(Widget::ScrollView)
                .with_name("Dashboard Scroll")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    flex_grow: Some(1.0),
                    min_height: Some(Dimension::Px(0.0)),
                    padding: Some(Edges::Individual {
                        top: 12.0,
                        right: 24.0,
                        bottom: 24.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 8.0,
                                right: 16.0,
                                bottom: 16.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(16.0) })
                        .with_name("Dashboard Body")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        })
                        .with_responsive(
                            ResponsiveSizeClass::Compact,
                            ResponsiveOverride {
                                gap: Some(12.0),
                                ..Default::default()
                            },
                        )
                        // ── KPI Stats Row ───────────────────────
                        .with_child(
                            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                                .with_name("Stats")
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    ..Default::default()
                                })
                                .with_responsive(
                                    ResponsiveSizeClass::Compact,
                                    ResponsiveOverride {
                                        direction: Some(StackDirection::Vertical),
                                        gap: Some(8.0),
                                        style: NodeStyle {
                                            align_items: Some(AlignItems::Stretch),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    },
                                )
                                .with_child(kpi_card_instance(
                                    kpi_card_id,
                                    "Completed",
                                    "Tasks Completed",
                                    "12 / 18",
                                    0.67,
                                ))
                                .with_child(kpi_card_instance(
                                    kpi_card_id,
                                    "Sprint Progress",
                                    "Sprint Progress",
                                    "73%",
                                    0.73,
                                ))
                                .with_child(kpi_card_instance(
                                    kpi_card_id,
                                    "Milestones",
                                    "On Track",
                                    "5 / 6",
                                    0.83,
                                )),
                        )
                        // ── Divider ─────────────────────────────
                        .with_child(WidgetNode::new(Widget::Divider {
                            vertical: false,
                            thickness: None,
                            color: None,
                        }))
                        // ── Recent Tasks ────────────────────────
                        .with_child(
                            WidgetNode::new(Widget::VStack { gap: Some(10.0) })
                                .with_name("Recent Tasks")
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    ..Default::default()
                                })
                                .with_child(
                                    WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                                        .with_name("Recent Tasks Header")
                                        .with_style(NodeStyle {
                                            width: Some(Dimension::Percent(100.0)),
                                            align_items: Some(AlignItems::Center),
                                            ..Default::default()
                                        })
                                        .with_child(
                                            WidgetNode::new(Widget::Label {
                                                text: "Recent Tasks".into(),
                                            })
                                            .with_style(NodeStyle {
                                                text_tier: Some(DescTextTier::Subheading),
                                                font_weight: Some(FontWeight::Bold),
                                                ..Default::default()
                                            }),
                                        )
                                        .with_child(WidgetNode::new(Widget::Spacer {
                                            min_size: None,
                                        }))
                                        .with_child(
                                            WidgetNode::new(Widget::Button {
                                                text: "View All".into(),
                                                variant: ButtonVariant::Ghost,
                                                icon: Some("lucide:arrow-right".into()),
                                            })
                                            .with_navigation("on_click", "Tasks"),
                                        ),
                                )
                                .with_child(
                                    WidgetNode::new(Widget::Panel { glass: None })
                                        .with_name("Task List")
                                        .with_style(NodeStyle {
                                            width: Some(Dimension::Percent(100.0)),
                                            padding: Some(Edges::Uniform(14.0)),
                                            material: Some(MaterialRef::Named(
                                                "Surface Card".into(),
                                            )),
                                            ..Default::default()
                                        })
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(10.0) })
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(dashboard_task_row(
                                                    "Design system tokens",
                                                    false,
                                                    "In Progress",
                                                    BadgeVariant::Warning,
                                                    "Design",
                                                ))
                                                .with_child(dashboard_task_row(
                                                    "API authentication flow",
                                                    true,
                                                    "Done",
                                                    BadgeVariant::Success,
                                                    "Backend",
                                                ))
                                                .with_child(dashboard_task_row(
                                                    "Dashboard analytics",
                                                    false,
                                                    "Review",
                                                    BadgeVariant::Default,
                                                    "Frontend",
                                                ))
                                                .with_child(dashboard_task_row(
                                                    "Database migration",
                                                    false,
                                                    "Blocked",
                                                    BadgeVariant::Error,
                                                    "Infra",
                                                )),
                                        ),
                                ),
                        ),
                ),
        )
        // ── Action bar ──────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Action Bar")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    padding: Some(Edges::Individual {
                        top: 12.0,
                        right: 24.0,
                        bottom: 24.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 8.0,
                                right: 16.0,
                                bottom: 16.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    with_overlay(
                        WidgetNode::new(Widget::Button {
                            text: "New Task".into(),
                            variant: ButtonVariant::Primary,
                            icon: Some("lucide:plus".into()),
                        }),
                        "on_click",
                        "New Task",
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Create a new task".into(),
                        shortcut: Some("⌘N".into()),
                        placement: TooltipPlacement::Above,
                    }),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Sprint 14 · 4 days left".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                ),
        )
}

fn tasks_empty_state() -> WidgetNode {
    WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Task List")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            flex_grow: Some(1.0),
            min_height: Some(Dimension::Px(0.0)),
            padding: Some(Edges::Uniform(24.0)),
            material: Some(MaterialRef::Named("Surface Card".into())),
            ..Default::default()
        })
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(10.0) })
                .with_name("Empty State")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    height: Some(Dimension::Percent(100.0)),
                    justify_content: Some(JustifyContent::Center),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "No tasks match your filter".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Subheading),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Adjust your search or create a new task to get started.".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(with_overlay(
                    WidgetNode::new(Widget::Button {
                        text: "New Task".into(),
                        variant: ButtonVariant::Primary,
                        icon: Some("lucide:plus".into()),
                    }),
                    "on_click",
                    "New Task",
                )),
        )
}

fn tasks_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(14.0) })
        .with_name("Tasks")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                gap: Some(10.0),
                style: NodeStyle {
                    padding: Some(Edges::Uniform(16.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        // ── Header ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        gap: Some(8.0),
                        ..Default::default()
                    },
                )
                .with_child(
                    with_nav(
                        WidgetNode::new(Widget::IconButton {
                            icon: "lucide:arrow-left".into(),
                            label: "Back to Dashboard".into(),
                            size: Some(18.0),
                        })
                        .with_name("Back"),
                        "on_click",
                        "Dashboard",
                        NavMode::Reset,
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Back to Dashboard".into(),
                        shortcut: None,
                        placement: TooltipPlacement::Below,
                    }),
                )
                .with_child(
                    with_nav(
                        WidgetNode::new(Widget::Breadcrumb {
                            segments: vec!["Dashboard".into(), "All Tasks".into()],
                            separator: None,
                        })
                        .with_name("Breadcrumb"),
                        "on_navigate",
                        "Dashboard",
                        NavMode::Reset,
                    )
                    .with_responsive(ResponsiveSizeClass::Compact, compact_hidden()),
                )
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Tasks".into(),
                    })
                    .with_name("Compact Title")
                    .with_hidden(true)
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Title),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    })
                    .with_responsive(ResponsiveSizeClass::Compact, compact_visible()),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    with_overlay(
                        WidgetNode::new(Widget::Button {
                            text: "New Task".into(),
                            variant: ButtonVariant::Primary,
                            icon: Some("lucide:plus".into()),
                        }),
                        "on_click",
                        "New Task",
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Create a new task".into(),
                        shortcut: Some("⌘N".into()),
                        placement: TooltipPlacement::Below,
                    }),
                ),
        )
        // ── Filter bar ──────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_name("Filter Bar")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        direction: Some(StackDirection::Vertical),
                        gap: Some(8.0),
                        style: NodeStyle {
                            align_items: Some(AlignItems::Stretch),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::TextInput {
                        placeholder: "Filter tasks...".into(),
                        value: String::new(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: true,
                        leading_icon: Some("lucide:search".into()),
                    })
                    .with_style(NodeStyle {
                        flex_grow: Some(1.0),
                        min_width: Some(Dimension::Px(0.0)),
                        ..Default::default()
                    })
                    .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                    .with_event("on_change", "filter_tasks"),
                )
                .with_child(
                    WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                        .with_name("Filter Controls")
                        .with_style(NodeStyle {
                            align_items: Some(AlignItems::Center),
                            ..Default::default()
                        })
                        .with_responsive(
                            ResponsiveSizeClass::Compact,
                            ResponsiveOverride {
                                direction: Some(StackDirection::Vertical),
                                gap: Some(8.0),
                                style: NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    align_items: Some(AlignItems::Stretch),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        )
                        .with_child(
                            WidgetNode::new(Widget::HStack { gap: Some(6.0) })
                                .with_name("Filter Chips")
                                .with_style(NodeStyle {
                                    align_items: Some(AlignItems::Center),
                                    ..Default::default()
                                })
                                .with_child(
                                    WidgetNode::new(Widget::Chip {
                                        text: "All".into(),
                                        selected: true,
                                    })
                                    .with_event("on_click", "filter_all"),
                                )
                                .with_child(
                                    WidgetNode::new(Widget::Chip {
                                        text: "Active".into(),
                                        selected: false,
                                    })
                                    .with_event("on_click", "filter_active"),
                                )
                                .with_child(
                                    WidgetNode::new(Widget::Chip {
                                        text: "Blocked".into(),
                                        selected: false,
                                    })
                                    .with_event("on_click", "filter_blocked"),
                                ),
                        )
                        .with_child(
                            WidgetNode::new(Widget::Select {
                                options: vec![
                                    "Due Date".into(),
                                    "Priority".into(),
                                    "Status".into(),
                                ],
                                selected: Some(0),
                                placeholder: "Sort by".into(),
                            })
                            .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                            .with_event("on_change", "sort_tasks"),
                        ),
                ),
        )
        // ── Scrollable repeater task list (with Empty state) ────
        .with_child(
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Task List")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    flex_grow: Some(1.0),
                    min_height: Some(Dimension::Px(0.0)),
                    padding: Some(Edges::Uniform(14.0)),
                    material: Some(MaterialRef::Named("Surface Card".into())),
                    ..Default::default()
                })
                .with_state("Empty", tasks_empty_state())
                .with_child(
                    WidgetNode::new(Widget::ScrollView)
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            flex_grow: Some(1.0),
                            min_height: Some(Dimension::Px(0.0)),
                            ..Default::default()
                        })
                        .with_child(
                            WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                                .with_name("Tasks Repeater")
                                .with_repeater(RepeaterBinding {
                                    collection: "state.tasks".into(),
                                    item_var: "task".into(),
                                    key: Some("id".into()),
                                    sample_data: Some(vec![
                                        serde_json::json!({
                                            "id": "t1",
                                            "title": "Finalize design tokens",
                                            "done": false,
                                            "assignee": "Alex Chen",
                                            "status": "In Progress",
                                            "tag": "Design"
                                        }),
                                        serde_json::json!({
                                            "id": "t2",
                                            "title": "Wire repeater data bindings",
                                            "done": true,
                                            "assignee": "Sam Patel",
                                            "status": "Done",
                                            "tag": "Builder"
                                        }),
                                        serde_json::json!({
                                            "id": "t3",
                                            "title": "Audit keyboard shortcuts",
                                            "done": false,
                                            "assignee": "Maya Lin",
                                            "status": "Review",
                                            "tag": "UX"
                                        }),
                                        serde_json::json!({
                                            "id": "t4",
                                            "title": "Ship custom widget manifests",
                                            "done": false,
                                            "assignee": "Jordan Wu",
                                            "status": "Queued",
                                            "tag": "Export"
                                        }),
                                        serde_json::json!({
                                            "id": "t5",
                                            "title": "Verify dark-theme contrast",
                                            "done": true,
                                            "assignee": "Alex Chen",
                                            "status": "Done",
                                            "tag": "A11y"
                                        }),
                                    ]),
                                    sample_count: 5,
                                })
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    ..Default::default()
                                })
                                .with_child(
                                    WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                                        .with_name("Task Row Template")
                                        .with_style(NodeStyle {
                                            width: Some(Dimension::Percent(100.0)),
                                            align_items: Some(AlignItems::Center),
                                            ..Default::default()
                                        })
                                        .with_responsive(
                                            ResponsiveSizeClass::Compact,
                                            ResponsiveOverride {
                                                direction: Some(StackDirection::Vertical),
                                                gap: Some(6.0),
                                                style: NodeStyle {
                                                    align_items: Some(AlignItems::Start),
                                                    ..Default::default()
                                                },
                                                ..Default::default()
                                            },
                                        )
                                        .with_child({
                                            let mut cb = WidgetNode::new(Widget::Checkbox {
                                                label: "Finalize design tokens".into(),
                                                checked: false,
                                            })
                                            .with_binding("label", "task.title")
                                            .with_binding("checked", "task.done");
                                            cb.events.insert(
                                                "on_change".into(),
                                                EventAction::handler_with_args(
                                                    "toggle_task",
                                                    vec!["task.id".into()],
                                                ),
                                            );
                                            cb
                                        })
                                        .with_child(
                                            WidgetNode::new(Widget::Spacer { min_size: None })
                                                .with_responsive(
                                                    ResponsiveSizeClass::Compact,
                                                    compact_hidden(),
                                                ),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                                                .with_name("Task Metadata")
                                                .with_style(NodeStyle {
                                                    align_items: Some(AlignItems::Center),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Alex Chen".into(),
                                                    })
                                                    .with_binding("text", "task.assignee")
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    })
                                                    .with_responsive(
                                                        ResponsiveSizeClass::Compact,
                                                        compact_hidden(),
                                                    ),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::Badge {
                                                        text: "In Progress".into(),
                                                        variant: BadgeVariant::Warning,
                                                    })
                                                    .with_binding("text", "task.status"),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::Chip {
                                                        text: "Design".into(),
                                                        selected: false,
                                                    })
                                                    .with_binding("text", "task.tag"),
                                                ),
                                        ),
                                ),
                        ),
                ),
        )
        // ── Footer ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Footer")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "5 tasks · Sprint 14".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    WidgetNode::new(Widget::Button {
                        text: "Settings".into(),
                        variant: ButtonVariant::Secondary,
                        icon: Some("lucide:settings".into()),
                    })
                    .with_navigation("on_click", "Settings"),
                ),
        )
}

fn settings_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(0.0) })
        .with_name("Settings")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        // ── Header ──────────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    padding: Some(Edges::Individual {
                        top: 24.0,
                        right: 24.0,
                        bottom: 4.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 16.0,
                                right: 16.0,
                                bottom: 4.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    with_nav(
                        WidgetNode::new(Widget::IconButton {
                            icon: "lucide:arrow-left".into(),
                            label: "Back to Dashboard".into(),
                            size: Some(18.0),
                        })
                        .with_name("Back"),
                        "on_click",
                        "Dashboard",
                        NavMode::Reset,
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Back to Dashboard".into(),
                        shortcut: None,
                        placement: TooltipPlacement::Below,
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Settings".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Title),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    }),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    WidgetNode::new(Widget::Badge {
                        text: "Synced".into(),
                        variant: BadgeVariant::Success,
                    })
                    .with_tooltip(TooltipConfig {
                        text: "All workspace settings are synced".into(),
                        shortcut: None,
                        placement: TooltipPlacement::Below,
                    }),
                ),
        )
        // ── Scrollable two-column form layout ───────────────────
        .with_child(
            WidgetNode::new(Widget::ScrollView)
                .with_name("Settings Scroll")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    flex_grow: Some(1.0),
                    min_height: Some(Dimension::Px(0.0)),
                    padding: Some(Edges::Individual {
                        top: 12.0,
                        right: 24.0,
                        bottom: 24.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 8.0,
                                right: 16.0,
                                bottom: 16.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::HStack { gap: Some(16.0) })
                        .with_name("Settings Columns")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            align_items: Some(AlignItems::Stretch),
                            ..Default::default()
                        })
                        .with_responsive(
                            ResponsiveSizeClass::Compact,
                            ResponsiveOverride {
                                direction: Some(StackDirection::Vertical),
                                gap: Some(12.0),
                                style: NodeStyle {
                                    align_items: Some(AlignItems::Stretch),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        )
                        // ── Left column: Profile ────────────────
                        .with_child(
                            WidgetNode::new(Widget::Panel { glass: None })
                                .with_name("Profile")
                                .with_style(NodeStyle {
                                    flex_grow: Some(1.0),
                                    flex_basis: Some(Dimension::Px(0.0)),
                                    min_width: Some(Dimension::Px(0.0)),
                                    padding: Some(Edges::Uniform(16.0)),
                                    ..Default::default()
                                })
                                .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                                .with_child(
                                    WidgetNode::new(Widget::VStack { gap: Some(10.0) })
                                        .with_style(NodeStyle {
                                            width: Some(Dimension::Percent(100.0)),
                                            ..Default::default()
                                        })
                                        .with_child(
                                            WidgetNode::new(Widget::Label {
                                                text: "Profile".into(),
                                            })
                                            .with_style(NodeStyle {
                                                text_tier: Some(DescTextTier::Subheading),
                                                font_weight: Some(FontWeight::Bold),
                                                ..Default::default()
                                            }),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Display Name Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Display Name".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::TextInput {
                                                        placeholder: "Your name".into(),
                                                        value: "Alex Chen".into(),
                                                        spellcheck: false,
                                                        password: false,
                                                        reveal_toggle: false,
                                                        clearable: false,
                                                        leading_icon: None,
                                                    })
                                                    .with_style(NodeStyle {
                                                        width: Some(Dimension::Percent(100.0)),
                                                        ..Default::default()
                                                    })
                                                    .with_validation(vec![ValidationRule::new(
                                                        ValidationType::Required,
                                                        "Display name is required",
                                                    )])
                                                    .with_validation_trigger(
                                                        ValidationTrigger::OnBlur,
                                                    )
                                                    .with_event("on_change", "update_display_name"),
                                                ),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Email Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Email".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::TextInput {
                                                        placeholder: "you@company.com".into(),
                                                        value: "alex@taskflow.io".into(),
                                                        spellcheck: false,
                                                        password: false,
                                                        reveal_toggle: false,
                                                        clearable: false,
                                                        leading_icon: None,
                                                    })
                                                    .with_style(NodeStyle {
                                                        width: Some(Dimension::Percent(100.0)),
                                                        ..Default::default()
                                                    })
                                                    .with_validation(vec![
                                                        ValidationRule::new(
                                                            ValidationType::Required,
                                                            "Email address is required",
                                                        ),
                                                        ValidationRule::new(
                                                            ValidationType::Email,
                                                            "Enter a valid email address",
                                                        ),
                                                    ])
                                                    .with_validation_trigger(
                                                        ValidationTrigger::OnBlur,
                                                    )
                                                    .with_event("on_change", "update_email"),
                                                ),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Bio Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Bio".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::TextArea {
                                                        placeholder:
                                                            "Tell your team what you focus on..."
                                                                .into(),
                                                        value: String::new(),
                                                        rows: Some(3),
                                                        spellcheck: false,
                                                    })
                                                    .with_style(NodeStyle {
                                                        width: Some(Dimension::Percent(100.0)),
                                                        ..Default::default()
                                                    })
                                                    .with_event("on_change", "update_bio"),
                                                ),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Role Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Role".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::Select {
                                                        options: vec![
                                                            "Admin".into(),
                                                            "Editor".into(),
                                                            "Viewer".into(),
                                                        ],
                                                        selected: Some(0),
                                                        placeholder: "Select role...".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        width: Some(Dimension::Percent(100.0)),
                                                        ..Default::default()
                                                    })
                                                    .with_event("on_change", "update_role"),
                                                ),
                                        ),
                                ),
                        )
                        // ── Right column: Preferences & Notifications ───
                        .with_child(
                            WidgetNode::new(Widget::Panel { glass: None })
                                .with_name("Preferences")
                                .with_style(NodeStyle {
                                    flex_grow: Some(1.0),
                                    flex_basis: Some(Dimension::Px(0.0)),
                                    min_width: Some(Dimension::Px(0.0)),
                                    padding: Some(Edges::Uniform(16.0)),
                                    ..Default::default()
                                })
                                .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                                .with_child(
                                    WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                                        .with_style(NodeStyle {
                                            width: Some(Dimension::Percent(100.0)),
                                            ..Default::default()
                                        })
                                        .with_child(
                                            WidgetNode::new(Widget::Label {
                                                text: "Preferences".into(),
                                            })
                                            .with_style(NodeStyle {
                                                text_tier: Some(DescTextTier::Subheading),
                                                font_weight: Some(FontWeight::Bold),
                                                ..Default::default()
                                            }),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Appearance Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Appearance".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::RadioGroup {
                                                        options: vec![
                                                            "System (Adaptive)".into(),
                                                            "Light (Frosted)".into(),
                                                            "Dark (Obsidian)".into(),
                                                        ],
                                                        selected: 0,
                                                    })
                                                    .with_event("on_change", "select_theme"),
                                                ),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                                                .with_name("Scale Field")
                                                .with_style(NodeStyle {
                                                    width: Some(Dimension::Percent(100.0)),
                                                    ..Default::default()
                                                })
                                                .with_child(
                                                    WidgetNode::new(Widget::Label {
                                                        text: "Interface Scale".into(),
                                                    })
                                                    .with_style(NodeStyle {
                                                        text_tier: Some(DescTextTier::Caption),
                                                        opacity: Some(0.86),
                                                        ..Default::default()
                                                    }),
                                                )
                                                .with_child(
                                                    WidgetNode::new(Widget::Slider {
                                                        min: 80.0,
                                                        max: 140.0,
                                                        value: 100.0,
                                                        step: Some(5.0),
                                                    })
                                                    .with_style(NodeStyle {
                                                        width: Some(Dimension::Percent(100.0)),
                                                        ..Default::default()
                                                    })
                                                    .with_event("on_change", "set_ui_scale"),
                                                ),
                                        )
                                        .with_child(WidgetNode::new(Widget::Divider {
                                            vertical: false,
                                            thickness: None,
                                            color: None,
                                        }))
                                        .with_child(
                                            WidgetNode::new(Widget::Label {
                                                text: "Notifications".into(),
                                            })
                                            .with_style(NodeStyle {
                                                text_tier: Some(DescTextTier::Subheading),
                                                font_weight: Some(FontWeight::Bold),
                                                ..Default::default()
                                            }),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::Toggle {
                                                label: "Email digests".into(),
                                                on: true,
                                            })
                                            .with_event("on_change", "toggle_email_digests"),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::Toggle {
                                                label: "Desktop reminders".into(),
                                                on: true,
                                            })
                                            .with_event("on_change", "toggle_desktop_reminders"),
                                        )
                                        .with_child(
                                            WidgetNode::new(Widget::Toggle {
                                                label: "Mention alerts".into(),
                                                on: false,
                                            })
                                            .with_event("on_change", "toggle_mention_alerts"),
                                        ),
                                ),
                        ),
                ),
        )
        // ── Action bar ──────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Action Bar")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    padding: Some(Edges::Individual {
                        top: 12.0,
                        right: 24.0,
                        bottom: 24.0,
                        left: 24.0,
                    }),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        style: NodeStyle {
                            padding: Some(Edges::Individual {
                                top: 8.0,
                                right: 16.0,
                                bottom: 16.0,
                                left: 16.0,
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::Button {
                        text: "Reset".into(),
                        variant: ButtonVariant::Ghost,
                        icon: Some("lucide:refresh".into()),
                    })
                    .with_event("on_click", "reset_preferences")
                    .with_tooltip(TooltipConfig {
                        text: "Restore default workspace preferences".into(),
                        shortcut: None,
                        placement: TooltipPlacement::Above,
                    }),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(with_nav(
                    WidgetNode::new(Widget::Button {
                        text: "Cancel".into(),
                        variant: ButtonVariant::Secondary,
                        icon: None,
                    }),
                    "on_click",
                    "Dashboard",
                    NavMode::Reset,
                ))
                .with_child(
                    WidgetNode::new(Widget::Button {
                        text: "Save".into(),
                        variant: ButtonVariant::Primary,
                        icon: Some("lucide:checkmark".into()),
                    })
                    .with_event("on_click", "save_settings")
                    .with_show_shortcut_hint(true)
                    .with_tooltip(TooltipConfig {
                        text: "Save settings".into(),
                        shortcut: Some("⌘S".into()),
                        placement: TooltipPlacement::Above,
                    }),
                ),
        )
}

fn new_task_overlay_screen() -> WidgetNode {
    let form = WidgetNode::new(Widget::VStack { gap: Some(14.0) })
        .with_name("New Task Form")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                gap: Some(12.0),
                ..Default::default()
            },
        )
        // ── Modal Header ────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_name("Modal Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "New Task".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Subheading),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    }),
                )
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    with_dismiss(
                        WidgetNode::new(Widget::IconButton {
                            icon: "lucide:close".into(),
                            label: "Close".into(),
                            size: Some(16.0),
                        })
                        .with_name("Close Modal"),
                        "on_click",
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Close dialog".into(),
                        shortcut: Some("Esc".into()),
                        placement: TooltipPlacement::Below,
                    }),
                ),
        )
        .with_child(WidgetNode::new(Widget::Divider {
            vertical: false,
            thickness: None,
            color: None,
        }))
        // ── Title Field ─────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                .with_name("Task Title Field")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Title".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::TextInput {
                        placeholder: "e.g. Ship responsive layouts".into(),
                        value: String::new(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: false,
                        leading_icon: None,
                    })
                    .with_name("Title")
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        ..Default::default()
                    })
                    .with_validation(vec![
                        ValidationRule::new(ValidationType::Required, "Task title is required"),
                        ValidationRule::new(
                            ValidationType::MinLength { min: 3 },
                            "Title must be at least 3 characters",
                        ),
                    ])
                    .with_validation_trigger(ValidationTrigger::OnBlur)
                    .with_event("on_change", "update_task_title"),
                ),
        )
        // ── Notes Field ─────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                .with_name("Task Notes Field")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: "Notes".into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::TextArea {
                        placeholder: "Add context or acceptance criteria...".into(),
                        value: String::new(),
                        rows: Some(3),
                        spellcheck: false,
                    })
                    .with_name("Notes")
                    .with_style(NodeStyle {
                        width: Some(Dimension::Percent(100.0)),
                        ..Default::default()
                    })
                    .with_event("on_change", "update_task_notes"),
                ),
        )
        // ── Priority + Tag Row ──────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Task Meta Row")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_responsive(
                    ResponsiveSizeClass::Compact,
                    ResponsiveOverride {
                        direction: Some(StackDirection::Vertical),
                        gap: Some(10.0),
                        style: NodeStyle {
                            align_items: Some(AlignItems::Stretch),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                        .with_name("Priority Field")
                        .with_style(NodeStyle {
                            flex_grow: Some(1.0),
                            flex_basis: Some(Dimension::Px(0.0)),
                            min_width: Some(Dimension::Px(0.0)),
                            ..Default::default()
                        })
                        .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                        .with_child(
                            WidgetNode::new(Widget::Label {
                                text: "Priority".into(),
                            })
                            .with_style(NodeStyle {
                                text_tier: Some(DescTextTier::Caption),
                                opacity: Some(0.86),
                                ..Default::default()
                            }),
                        )
                        .with_child(
                            WidgetNode::new(Widget::Select {
                                options: vec!["High".into(), "Medium".into(), "Low".into()],
                                selected: Some(1),
                                placeholder: "Priority".into(),
                            })
                            .with_name("Priority")
                            .with_style(NodeStyle {
                                width: Some(Dimension::Percent(100.0)),
                                ..Default::default()
                            })
                            .with_event("on_change", "select_task_priority"),
                        ),
                )
                .with_child(
                    WidgetNode::new(Widget::VStack { gap: Some(4.0) })
                        .with_name("Tag Field")
                        .with_style(NodeStyle {
                            flex_grow: Some(1.0),
                            flex_basis: Some(Dimension::Px(0.0)),
                            min_width: Some(Dimension::Px(0.0)),
                            ..Default::default()
                        })
                        .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
                        .with_child(
                            WidgetNode::new(Widget::Label { text: "Tag".into() }).with_style(
                                NodeStyle {
                                    text_tier: Some(DescTextTier::Caption),
                                    opacity: Some(0.86),
                                    ..Default::default()
                                },
                            ),
                        )
                        .with_child(
                            WidgetNode::new(Widget::Select {
                                options: vec![
                                    "Design".into(),
                                    "Frontend".into(),
                                    "Backend".into(),
                                    "Infra".into(),
                                ],
                                selected: Some(0),
                                placeholder: "Tag".into(),
                            })
                            .with_name("Tag")
                            .with_style(NodeStyle {
                                width: Some(Dimension::Percent(100.0)),
                                ..Default::default()
                            })
                            .with_event("on_change", "select_task_tag"),
                        ),
                ),
        )
        // ── Modal Footer ────────────────────────────────────────
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(10.0) })
                .with_name("Modal Footer")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(with_dismiss(
                    WidgetNode::new(Widget::Button {
                        text: "Cancel".into(),
                        variant: ButtonVariant::Secondary,
                        icon: None,
                    }),
                    "on_click",
                ))
                .with_child(
                    WidgetNode::new(Widget::Button {
                        text: "Create Task".into(),
                        variant: ButtonVariant::Primary,
                        icon: Some("lucide:plus".into()),
                    })
                    .with_event("on_click", "create_task"),
                ),
        );

    WidgetNode::new(Widget::Panel { glass: None })
        .with_name("New Task Modal")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(20.0)),
            corner_radius: Some(12.0),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                style: NodeStyle {
                    padding: Some(Edges::Uniform(16.0)),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .with_child(form)
}

/// Shared responsive application shell (§1.1):
///
/// - **Regular / Expanded (≥ 600px):** persistent left navigation rail (`164px`)
///   with brand header, active-route-highlighted nav buttons, and a `+ New Task` CTA.
/// - **Compact (< 600px, mobile):** hides the sidebar and switches to a slim
///   bottom icon bar (`52px`) so full viewport width stays free for content.
fn app_shell_screen() -> WidgetNode {
    let nav_btn = |text: &str, icon: &str, target: &str| {
        with_nav(
            WidgetNode::new(Widget::Button {
                text: text.into(),
                variant: ButtonVariant::Ghost,
                icon: Some(icon.into()),
            })
            .with_name(&format!("Nav {text}"))
            .with_highlight_active_route(true)
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                justify_content: Some(JustifyContent::Start),
                ..Default::default()
            }),
            "on_click",
            target,
            NavMode::Reset,
        )
    };

    let desktop_sidebar = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Desktop Sidebar")
        .with_style(NodeStyle {
            width: Some(Dimension::Px(164.0)),
            height: Some(Dimension::Percent(100.0)),
            flex_shrink: Some(0.0),
            padding: Some(Edges::Uniform(12.0)),
            corner_radius: Some(0.0),
            ..Default::default()
        })
        .with_responsive(ResponsiveSizeClass::Compact, compact_hidden())
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(6.0) })
                .with_name("Sidebar Content")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    height: Some(Dimension::Percent(100.0)),
                    flex_grow: Some(1.0),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::HStack { gap: Some(6.0) })
                        .with_name("Shell Brand")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            align_items: Some(AlignItems::Center),
                            padding: Some(Edges::Individual {
                                top: 2.0,
                                right: 4.0,
                                bottom: 6.0,
                                left: 4.0,
                            }),
                            ..Default::default()
                        })
                        .with_child(
                            WidgetNode::new(Widget::Label {
                                text: "Taskflow".into(),
                            })
                            .with_style(NodeStyle {
                                text_tier: Some(DescTextTier::Subheading),
                                font_weight: Some(FontWeight::Bold),
                                ..Default::default()
                            }),
                        )
                        .with_child(WidgetNode::new(Widget::Badge {
                            text: "Pro".into(),
                            variant: BadgeVariant::Success,
                        })),
                )
                .with_child(WidgetNode::new(Widget::Divider {
                    vertical: false,
                    thickness: None,
                    color: None,
                }))
                .with_child(nav_btn("Dashboard", "lucide:home", "Dashboard"))
                .with_child(nav_btn("Tasks", "lucide:checkmark", "Tasks"))
                .with_child(nav_btn("Settings", "lucide:settings", "Settings"))
                .with_child(WidgetNode::new(Widget::Spacer { min_size: None }))
                .with_child(
                    with_overlay(
                        WidgetNode::new(Widget::Button {
                            text: "New Task".into(),
                            variant: ButtonVariant::Secondary,
                            icon: Some("lucide:plus".into()),
                        })
                        .with_name("Sidebar New Task")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        }),
                        "on_click",
                        "New Task",
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Create a new task".into(),
                        shortcut: Some("⌘N".into()),
                        placement: TooltipPlacement::Right,
                    }),
                ),
        );

    let outlet = WidgetNode::new(Widget::RouteOutlet)
        .with_name("Route Content")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            flex_grow: Some(1.0),
            min_width: Some(Dimension::Px(0.0)),
            min_height: Some(Dimension::Px(0.0)),
            ..Default::default()
        });

    let mobile_nav_icon = |icon: &str, lbl: &str, target: &str| {
        with_nav(
            WidgetNode::new(Widget::IconButton {
                icon: icon.into(),
                label: lbl.into(),
                size: Some(22.0),
            })
            .with_name(&format!("Tab {lbl}"))
            .with_highlight_active_route(true),
            "on_click",
            target,
            NavMode::Reset,
        )
        .with_tooltip(TooltipConfig {
            text: lbl.into(),
            shortcut: None,
            placement: TooltipPlacement::Above,
        })
    };

    let mobile_bottom_bar = WidgetNode::new(Widget::Panel { glass: None })
        .with_name("Mobile Nav Bar")
        .with_hidden(true)
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Px(52.0)),
            flex_shrink: Some(0.0),
            padding: Some(Edges::Individual {
                top: 6.0,
                right: 12.0,
                bottom: 6.0,
                left: 12.0,
            }),
            corner_radius: Some(0.0),
            ..Default::default()
        })
        .with_responsive(ResponsiveSizeClass::Compact, compact_visible())
        .with_child(
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_name("Mobile Tab Row")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    height: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceAround),
                    ..Default::default()
                })
                .with_child(mobile_nav_icon("lucide:home", "Dashboard", "Dashboard"))
                .with_child(mobile_nav_icon("lucide:checkmark", "Tasks", "Tasks"))
                .with_child(mobile_nav_icon("lucide:settings", "Settings", "Settings"))
                .with_child(
                    with_overlay(
                        WidgetNode::new(Widget::IconButton {
                            icon: "lucide:plus".into(),
                            label: "New Task".into(),
                            size: Some(22.0),
                        })
                        .with_name("Tab New Task"),
                        "on_click",
                        "New Task",
                    )
                    .with_tooltip(TooltipConfig {
                        text: "Create a new task".into(),
                        shortcut: Some("⌘N".into()),
                        placement: TooltipPlacement::Above,
                    }),
                ),
        );

    WidgetNode::new(Widget::HStack { gap: Some(0.0) })
        .with_name("App Shell")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                direction: Some(StackDirection::Vertical),
                ..Default::default()
            },
        )
        .with_child(desktop_sidebar)
        .with_child(outlet)
        .with_child(mobile_bottom_bar)
}
