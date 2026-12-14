//! Workspace Shell — the top-level application layout.
//!
//! Ties together palette (left), canvas (center), and inspector (right)
//! in a split-pane layout with toolbar and status bar.

use std::cell::RefCell;
use std::rc::Rc;

#[cfg(feature = "profiler")]
use web_time::Instant;

use lumina::{
    BackdropConfig, Color, CursorStyle, DragData, EventResult, Key, KeyEvent, Material, Role,
    Signal, Style, StyleOverride, View,
};
use lumina_ui::{Radius, ScrollController};

use crate::keybindings;
use lumina_ui::component;
use lumina_ui::icons::WidgetIcons;
use lumina_ui::layout::{divider, label, vstack};
use lumina_ui::overlay::{
    Alignment as OverlayAlignment, ContextMenuRegistration, OverlayRegistration, ToastLayerExt,
    Tooltip,
};
use lumina_ui::theme::ThemeContext;
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier};
use lumina_ui::widgets::{
    self, IconSource, MenuEntry, TextFieldState, ToastHost, ToolbarItem, drop_zone, icon, menu,
    menu_bar, menu_bar_item, menu_item, menu_separator, panel, scroll_view, split_view, status_bar,
    text_input, toolbar,
};

use crate::canvas::{AlignAction, CanvasState, ToolMode};
use crate::description::{
    AlignItems, AppTheme, AppearanceMode, BadgeVariant, ButtonVariant, ConfirmationGuard,
    Dimension, Edges, EventAction, FontWeight, GuardVariant, JustifyContent, KeyboardShortcut,
    NavMode, NavTransitionKind, NodeStyle, Project, RepeaterBinding, ResponsiveOverride,
    ResponsiveSizeClass, Screen, ScreenPresentation, ShortcutModifier, StackDirection,
    TextTier as DescTextTier, ToastReaction, ToastVariant as DescToastVariant, TooltipConfig,
    TooltipPlacement, ValidationRule, ValidationTrigger, ValidationType, Widget, WidgetNode,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::description::{ProjectCustomTheme, ThemeFileFormat};
use crate::edit;
use crate::flow_view::{FlowActions, FlowViewState};
use crate::icons::ToolbarIcons;
use crate::inspector::InspectorState;
use crate::keyboard_directory::KeyboardDirectoryState;
use crate::materials::{MaterialDef, MaterialPreset, MaterialRef};
use crate::materials_view::{MaterialsViewState, WorkspaceMode};
use crate::palette::PaletteState;
use crate::preferences_dialog::PreferencesState;
use crate::preview::PreviewState;
use crate::project_file::ProjectFile;
#[cfg(not(target_arch = "wasm32"))]
use crate::project_file::{self, FILE_EXTENSION, FILE_FILTER};
use crate::theme_view::ThemeViewState;
use crate::tree_panel::TreePanelState;
use crate::undo::UndoStack;
use crate::view_guide::ViewGuideState;

#[cfg(not(target_arch = "wasm32"))]
use lumina::{FileDialog, FileDialogConfig};

// =============================================================================
// Screen naming helpers
// =============================================================================

/// Finds the lowest-numbered name of the form `"{base}"`, `"{base} 2"`,
/// `"{base} 3"`, ... that isn't already taken by an existing screen. Used
/// by Add Screen / Duplicate Screen to keep names unique without making
/// the user type one by hand.
fn unique_screen_name(project: &Project, base: &str) -> String {
    let taken: std::collections::HashSet<&str> =
        project.screens.iter().map(|s| s.name.as_str()).collect();
    if !taken.contains(base) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base} {n}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

// =============================================================================
// Sample Design
// =============================================================================

/// Default desktop artboard dimensions for the built-in Taskflow sample.
const SAMPLE_SCREEN_WIDTH: f32 = 880.0;
const SAMPLE_SCREEN_HEIGHT: f32 = 620.0;

/// Creates the built-in flagship Taskflow sample project — a responsive
/// multi-screen task manager (`Dashboard`, `Tasks`, `Settings`, plus the
/// `New Task` modal overlay) showcasing adaptive theming, materials,
/// responsive breakpoints, named widget states, repeaters, tooltips,
/// validation, toast reactions, confirmation guards, and keyboard shortcuts.
pub fn sample_project() -> Project {
    let mut project = Project::new("Taskflow");
    project.metadata.description =
        "Responsive multi-screen task manager showcasing Lumina Builder features.".into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);

    // Reusable scheme-neutral frosted surface referenced by Taskflow panels.
    let surface_glass = Material::new()
        .backdrop_blur(BackdropConfig::default().blur_radius(18.0).vibrancy(1.15))
        .border(1.0, Color::srgba(0.50, 0.56, 0.68, 0.22));
    project.materials.insert(
        "Surface Glass".into(),
        MaterialDef {
            config: surface_glass.to_config(),
            base_preset: Some(MaterialPreset::GlassClear),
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

    project.screens[0].name = "Dashboard".into();
    project.screens[0].is_start = true;
    project.screens[0].width = SAMPLE_SCREEN_WIDTH;
    project.screens[0].height = SAMPLE_SCREEN_HEIGHT;
    project.screens[0].root = dashboard_screen();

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

    let mut new_task = Screen::new_overlay(
        "New Task",
        ScreenPresentation::Modal {
            max_width: None,
            max_height: None,
        },
    );
    new_task.width = SAMPLE_SCREEN_WIDTH;
    new_task.height = SAMPLE_SCREEN_HEIGHT;
    new_task.dismiss_on_backdrop = Some(true);
    new_task.preview_underneath = Some("Dashboard".into());
    new_task.root = new_task_overlay_screen();
    project.screens.push(new_task);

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
            ..Default::default()
        },
        ..Default::default()
    }
}

fn kpi_card(name: &str, caption: &str, metric: &str, progress: f32) -> WidgetNode {
    WidgetNode::new(Widget::Panel { glass: None })
        .with_name(name)
        .with_style(NodeStyle {
            flex_grow: Some(1.0),
            min_width: Some(Dimension::Px(0.0)),
            padding: Some(Edges::Uniform(14.0)),
            material: Some(MaterialRef::Preset(MaterialPreset::ElevatedCard)),
            ..Default::default()
        })
        .with_responsive(ResponsiveSizeClass::Compact, compact_full_width())
        .with_child(
            WidgetNode::new(Widget::VStack { gap: Some(6.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: caption.into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Caption),
                        opacity: Some(0.86),
                        ..Default::default()
                    }),
                )
                .with_child(
                    WidgetNode::new(Widget::Label {
                        text: metric.into(),
                    })
                    .with_style(NodeStyle {
                        text_tier: Some(DescTextTier::Title),
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    }),
                )
                .with_child(WidgetNode::new(Widget::ProgressBar {
                    value: progress,
                    label: None,
                })),
        )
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

fn dashboard_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Dashboard")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                gap: Some(12.0),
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
                    ..Default::default()
                })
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
                                .with_child(kpi_card(
                                    "Completed",
                                    "Tasks Completed",
                                    "12 / 18",
                                    0.67,
                                ))
                                .with_child(kpi_card(
                                    "Sprint Progress",
                                    "Sprint Progress",
                                    "73%",
                                    0.73,
                                ))
                                .with_child(kpi_card("Milestones", "On Track", "5 / 6", 0.83)),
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
                                                "Surface Glass".into(),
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
                    ..Default::default()
                })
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
            material: Some(MaterialRef::Named("Surface Glass".into())),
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
                    material: Some(MaterialRef::Named("Surface Glass".into())),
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
    WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Settings")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                gap: Some(12.0),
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
                    ..Default::default()
                })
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
                    ..Default::default()
                })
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
                    .with_tooltip(TooltipConfig {
                        text: "Save settings".into(),
                        shortcut: Some("⌘S".into()),
                        placement: TooltipPlacement::Above,
                    }),
                ),
        )
}

fn new_task_overlay_screen() -> WidgetNode {
    WidgetNode::new(Widget::VStack { gap: Some(14.0) })
        .with_name("New Task Modal")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(20.0)),
            ..Default::default()
        })
        .with_responsive(
            ResponsiveSizeClass::Compact,
            ResponsiveOverride {
                gap: Some(12.0),
                style: NodeStyle {
                    padding: Some(Edges::Uniform(16.0)),
                    ..Default::default()
                },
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
        )
}

// =============================================================================
// Filename Sanitization
// =============================================================================

/// Replaces characters that are invalid or awkward in filenames on common
/// filesystems with `_`. Conservative — strips anything outside the safe
/// ASCII set rather than trying to enumerate every disallowed character.
#[cfg(not(target_arch = "wasm32"))]
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed
    }
}

// =============================================================================
// Workspace
// =============================================================================

/// Active tab in the lower half of the left sidebar (below Screens & Layers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftBottomTab {
    Widgets,
    Icons,
    Assets,
}

/// Workspace state — owns the canvas, palette, inspector, and project.
#[derive(Clone)]
pub struct Workspace {
    /// The project being edited.
    pub project: Signal<Project>,

    /// Index of the active screen.
    pub active_screen: Signal<usize>,

    /// Canvas state (pan, zoom, selection).
    pub canvas: CanvasState,

    /// Palette sidebar state.
    pub palette: PaletteState,

    /// Searchable Icon Browser panel state (§2.2).
    pub icon_browser: crate::icon_browser::IconBrowserState,

    /// Project Asset Sidebar & Re-link modal state (§2.3).
    pub asset_sidebar: crate::asset_sidebar::AssetSidebarState,

    /// Active tab in the left sidebar's bottom pane (`Widgets` | `Icons` | `Assets`).
    pub left_bottom_tab: Signal<LeftBottomTab>,

    /// Inspector sidebar state.
    pub inspector: InspectorState,

    /// Layers tree panel state.
    pub tree_panel: TreePanelState,

    /// Top-level workspace mode (Screens, Flow, Theme, Materials, or Distribute).
    pub mode: Signal<WorkspaceMode>,

    /// Dedicated visual Screen Flow workspace view state.
    pub flow_view: FlowViewState,

    /// Artboard-framed interactive Live Preview state.
    pub preview: PreviewState,

    /// Dedicated Theme Editor workspace view state.
    pub theme_view: ThemeViewState,

    /// Dedicated Materials workspace view state.
    pub materials_view: MaterialsViewState,

    /// Workspace-owned `cargo-ship` build runner (survives view switches).
    #[cfg(not(target_arch = "wasm32"))]
    pub build_runner: crate::ship::BuildRunner,

    /// Dedicated Build & Distribute workspace view state.
    pub distribute_view: crate::ship::DistributeViewState,

    /// Collapsible Design Lint panel state (§1.8).
    pub lint_panel: crate::lint_panel::LintPanelState,

    /// Split ratio for palette (left) vs content (right).
    outer_ratio: Signal<f32>,

    /// Split ratio for canvas (left) vs inspector (right).
    inner_ratio: Signal<f32>,

    /// App theme selection index (persistent signal for the select widget).
    app_theme_idx: Signal<Option<usize>>,

    /// App theme dropdown open state.
    app_theme_open: Signal<bool>,

    /// On-disk path of the most recently imported custom app theme file, if any,
    /// so saving edits to that file hot-reloads the canvas automatically.
    #[cfg(not(target_arch = "wasm32"))]
    app_theme_file: Rc<RefCell<Option<std::path::PathBuf>>>,

    /// Preferences dialog state.
    pub prefs: PreferencesState,

    /// Keyboard shortcut directory modal state.
    pub keyboard_directory: KeyboardDirectoryState,

    /// Collapsible per-view explanatory guide state (backed by shared settings).
    pub view_guide: ViewGuideState,

    /// Export to Rust modal state.
    pub export_dialog: crate::export_dialog::ExportDialogState,
    pub a11y_report_dialog: crate::a11y_report_dialog::A11yReportDialogState,

    /// Undo/redo history stack (not reactive — internal bookkeeping).
    pub undo: Rc<RefCell<UndoStack>>,

    /// The window's toasts. A refused edit says why here.
    toasts: ToastHost,

    /// On-disk identity (path) and dirty-tracking baseline for the project.
    ///
    /// Lives in a `RefCell` because it's mutated from menu/shortcut callbacks
    /// without going through the project signal — the file state changes when
    /// the user saves or opens, which doesn't (and shouldn't) modify the
    /// project tree itself.
    pub file: Rc<RefCell<ProjectFile>>,

    /// Monotonic counter bumped on save/open/new so the workspace rebuild
    /// reacts to file-state changes the same way it reacts to project changes.
    /// Without this, the dirty indicator would only refresh when the project
    /// tree changes — saving a clean baseline would not trigger a redraw.
    pub file_revision: Signal<u64>,

    /// User settings — held as a shared mutable cell because both the
    /// preferences dialog and the workspace's file operations (recent
    /// projects bookkeeping) need to read and write the same on-disk file.
    pub settings: Rc<RefCell<crate::preferences::Settings>>,

    /// Revision signal shared with [`PreferencesState`], bumped when settings
    /// or recent projects change so reactive views (Welcome, Open Recent) update.
    pub settings_revision: Signal<u64>,

    /// Welcome screen state. Initial visibility honors the user's
    /// `show_welcome_on_startup` preference.
    pub welcome: crate::welcome::WelcomeState,

    /// Version history dialog state. Browsing snapshots stored alongside
    /// the project file.
    #[cfg(not(target_arch = "wasm32"))]
    pub version_history: crate::version_history_dialog::VersionHistoryState,

    /// Background autosave & crash recovery controller (desktop filesystem
    /// or web `localStorage`).
    pub autosave: Rc<RefCell<crate::autosave::AutosaveController>>,

    /// Unix timestamp of the latest autosave draft written for the active
    /// dirty project (`None` when clean or not yet autosaved).
    pub autosave_saved_at: Signal<Option<u64>>,

    /// Crash recovery modal state. Shown on launch when interrupted-session
    /// drafts are discovered, or re-opened via File > Recover Unsaved Work….
    pub recovery_dialog: crate::recovery_dialog::RecoveryDialogState,

    /// Count of currently recoverable crashed-session drafts (drives the
    /// reactive File > Recover Unsaved Work… menu entry).
    pub recoverable_count: Signal<usize>,

    /// Scroll state for the screen list.
    pub screen_list_scroll: ScrollController,

    // ── Screen list context menu + rename state ────────────────────────────
    /// Whether the screen list context menu is visible.
    screen_ctx_visible: Signal<bool>,
    /// Window-space position for the context menu anchor.
    screen_ctx_position: Signal<(f32, f32)>,
    /// Index of the screen the context menu was opened for.
    screen_ctx_target: Signal<Option<usize>>,
    /// Index of the screen currently being inline-renamed (None = idle).
    pub screen_rename_target: Signal<Option<usize>>,
    /// Editable buffer backing the screen rename input.
    screen_rename_buffer: TextFieldState,

    // ── Project search (Cmd+F) ─────────────────────────────────────────────
    /// Whether the search palette is visible.
    pub search_visible: Signal<bool>,
    /// Editable buffer for the search query. Changes trigger a rebuild and
    /// refilter of the results list.
    pub search_query: TextFieldState,
    /// Highlighted result index for keyboard (Up/Down/Enter) navigation.
    search_selected_idx: Signal<usize>,
    /// Scroll state for the search results list.
    search_results_scroll: ScrollController,

    /// Shared asset cache and icon registry (Lucide, Material, user SVG folders).
    pub assets: Rc<RefCell<crate::assets::AssetStore>>,

    /// Bumped whenever images are imported/re-linked or icon folders change.
    pub assets_revision: Signal<u64>,

    /// Shared custom widget manifest registry loaded from `<project_dir>/widgets/*.json` (§1.12).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub custom_widgets: Rc<RefCell<crate::custom_widgets::CustomWidgetRegistry>>,

    /// Bumped whenever custom widget manifests are added, edited, or removed.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub custom_widgets_revision: Signal<u64>,
}

impl Workspace {
    /// Creates a new workspace with the given project and user settings.
    pub fn new(
        project: Project,
        prefs: PreferencesState,
        keyboard_directory: KeyboardDirectoryState,
        settings: crate::preferences::Settings,
    ) -> Self {
        Self::new_with_recovery_store(
            project,
            prefs,
            keyboard_directory,
            settings,
            crate::autosave::RecoveryStore::default_location(),
        )
    }

    pub(crate) fn new_with_recovery_store(
        project: Project,
        prefs: PreferencesState,
        keyboard_directory: KeyboardDirectoryState,
        _settings: crate::preferences::Settings,
        recovery_store: crate::autosave::RecoveryStore,
    ) -> Self {
        let file = Rc::new(RefCell::new(ProjectFile::untitled(&project)));
        // Share the exact Settings cell and revision counter with PreferencesState
        // so recent-project bookkeeping and preferences saves never clobber each other.
        let settings = prefs.shared_settings();
        let settings_revision = prefs.settings_revision();
        let actions = keyboard_directory.actions.clone();
        let view_guide = ViewGuideState::new(settings.clone(), settings_revision.clone())
            .with_actions(actions.clone());
        let show_welcome = settings.borrow().project.show_welcome_on_startup;

        let autosave_ctrl = crate::autosave::AutosaveController::new(recovery_store);
        let recoverable = autosave_ctrl.store().list_recoverable();
        let recoverable_count = Signal::new(recoverable.len());
        let recovery_dialog = crate::recovery_dialog::RecoveryDialogState::new();
        let welcome = if !recoverable.is_empty() {
            // Surface crash recovery before Welcome so two startup modals never stack.
            recovery_dialog.open_with(recoverable, show_welcome);
            crate::welcome::WelcomeState::with_visible(false)
        } else {
            crate::welcome::WelcomeState::with_visible(show_welcome)
        };
        let autosave = Rc::new(RefCell::new(autosave_ctrl));
        let autosave_saved_at = Signal::new(None);

        let project = Signal::new(project);
        let active_screen = Signal::new(0);
        let undo = Rc::new(RefCell::new(UndoStack::new()));
        let toasts = ToastHost::new();
        let assets = Rc::new(RefCell::new(crate::assets::AssetStore::new()));
        let assets_revision = Signal::new(0u64);
        let custom_widgets = Rc::new(RefCell::new(
            crate::custom_widgets::CustomWidgetRegistry::new(),
        ));
        let custom_widgets_revision = Signal::new(0u64);
        let canvas = CanvasState::new(
            project.clone(),
            active_screen.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_live_appearance(prefs.live())
        .with_assets(assets.clone(), assets_revision.clone(), file.clone())
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
        .with_actions(actions.clone());
        let palette = PaletteState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone());
        let mode = Signal::new(WorkspaceMode::Screens);
        let flow_view = FlowViewState::new(project.clone(), active_screen.clone(), undo.clone());
        let preview = PreviewState::new(project.clone())
            .with_assets(assets.clone(), assets_revision.clone(), file.clone())
            .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
            .with_actions(actions);
        let materials_view = MaterialsViewState::new(
            project.clone(),
            active_screen.clone(),
            mode.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let build_runner = crate::ship::BuildRunner::new();
        #[cfg(not(target_arch = "wasm32"))]
        let distribute_view = crate::ship::DistributeViewState::new(
            project.clone(),
            undo.clone(),
            toasts.clone(),
            build_runner.clone(),
            assets.clone(),
            assets_revision.clone(),
        );
        #[cfg(target_arch = "wasm32")]
        let distribute_view =
            crate::ship::DistributeViewState::new(project.clone(), undo.clone(), toasts.clone());
        let left_bottom_tab = Signal::new(LeftBottomTab::Widgets);
        let icon_browser = crate::icon_browser::IconBrowserState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
            assets.clone(),
            assets_revision.clone(),
            file.clone(),
        );
        let asset_sidebar = crate::asset_sidebar::AssetSidebarState::new(
            project.clone(),
            undo.clone(),
            toasts.clone(),
            assets.clone(),
            assets_revision.clone(),
            file.clone(),
        )
        .with_reveal_node({
            let active_screen = active_screen.clone();
            let selection = canvas.selection.clone();
            let mode = mode.clone();
            move |screen_idx, node_id| {
                active_screen.set(screen_idx);
                selection.update(|s| {
                    s.clear();
                    s.insert(node_id);
                });
                if mode.get_untracked() != WorkspaceMode::Screens {
                    mode.set(WorkspaceMode::Screens);
                }
            }
        });
        #[cfg(not(target_arch = "wasm32"))]
        let asset_sidebar = asset_sidebar.with_import_images({
            let project = project.clone();
            let active_screen = active_screen.clone();
            let selection = canvas.selection.clone();
            let undo = undo.clone();
            let toasts = toasts.clone();
            let file = file.clone();
            let assets_revision = assets_revision.clone();
            move |paths| {
                import_images_into_screen(
                    &project,
                    &active_screen,
                    &selection,
                    &undo,
                    &toasts,
                    &file,
                    &assets_revision,
                    paths,
                );
            }
        });
        let inspector = InspectorState::new(
            project.clone(),
            active_screen.clone(),
            canvas.selection.clone(),
            undo.clone(),
            toasts.clone(),
        )
        .with_error_preview(canvas.error_preview_nodes.clone())
        .with_active_states(canvas.active_states.clone())
        .with_assets(assets.clone(), assets_revision.clone(), file.clone())
        .with_custom_widgets(custom_widgets.clone(), custom_widgets_revision.clone())
        .with_open_icon_browser({
            let left_bottom_tab = left_bottom_tab.clone();
            let mode = mode.clone();
            move || {
                if mode.get_untracked() != WorkspaceMode::Screens {
                    mode.set(WorkspaceMode::Screens);
                }
                left_bottom_tab.set(LeftBottomTab::Icons);
            }
        })
        .with_edit_material({
            let mv = materials_view.clone();
            move |mat_ref, screen_idx, node_id| {
                mv.open_for_ref(mat_ref, screen_idx, node_id);
            }
        })
        .with_active_artboard(canvas.active_artboard.clone())
        .with_fit_canvas({
            let canvas = canvas.clone();
            move || canvas.zoom_to_fit()
        })
        .with_fit_content({
            let canvas = canvas.clone();
            move || canvas.fit_active_artboard_to_content()
        });
        let tree_panel = TreePanelState::new(canvas.clone());
        let app_theme_idx = Signal::new(Some(project.get_untracked().app_theme.index()));
        let theme_view = ThemeViewState::new(
            project.clone(),
            active_screen.clone(),
            app_theme_idx.clone(),
            undo.clone(),
            toasts.clone(),
            prefs.live().clone(),
            prefs.shared_settings(),
            prefs.settings_revision(),
        )
        .with_edit_material({
            let mv = materials_view.clone();
            move |mat_name| {
                mv.open_for_ref(
                    &crate::description::MaterialRef::Named(mat_name.to_string()),
                    0,
                    "",
                );
            }
        });
        let canvas = canvas.with_preview_pole(theme_view.active_pole.clone());
        let inspector = inspector.with_preview_pole(theme_view.active_pole.clone());
        let lint_panel = crate::lint_panel::LintPanelState::new(
            project.clone(),
            active_screen.clone(),
            undo.clone(),
            toasts.clone(),
            canvas.last_design_bounds.clone(),
            canvas.layout_bounds_revision.clone(),
        )
        .with_badges_toggle(
            canvas.lint_badges_visible.clone(),
            keyboard_directory.actions.clone(),
            {
                let badges_sig = canvas.lint_badges_visible.clone();
                let shared_settings = prefs.shared_settings();
                let settings_rev = prefs.settings_revision();
                move || {
                    let next = !badges_sig.get_untracked();
                    badges_sig.set(next);
                    {
                        let mut settings = shared_settings.borrow_mut();
                        settings.editor.lint_badges_visible = next;
                        if let Err(e) = settings.save() {
                            eprintln!("Failed to save preferences: {e}");
                        }
                    }
                    settings_rev.update(|r| *r = r.wrapping_add(1));
                }
            },
        )
        .with_on_reveal({
            let project = project.clone();
            let active_screen = active_screen.clone();
            let canvas = canvas.clone();
            let mode = mode.clone();
            let theme_view = theme_view.clone();
            move |target| match target {
                crate::design_lint::LintTarget::Node {
                    screen_idx,
                    node_id,
                    state_name,
                    ..
                } => {
                    active_screen.set(*screen_idx);
                    if let Some(state) = state_name {
                        let proj = project.get_untracked();
                        if let Some(owner_id) = proj
                            .screens
                            .get(*screen_idx)
                            .and_then(|s| s.root.find_state_root_owner(node_id))
                            .map(|owner| owner.0.id.0.clone())
                        {
                            canvas.active_states.update(|m| {
                                m.insert(owner_id, state.clone());
                            });
                        }
                    }
                    canvas.selection.update(|s| {
                        s.clear();
                        s.insert(node_id.clone());
                    });
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                    canvas.zoom_to_selection();
                }
                crate::design_lint::LintTarget::Screen { screen_idx, .. } => {
                    active_screen.set(*screen_idx);
                    canvas.selection.update(|s| s.clear());
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                }
                crate::design_lint::LintTarget::Theme { .. } => {
                    theme_view.open_contrast_audit();
                    mode.set(WorkspaceMode::Theme);
                }
                crate::design_lint::LintTarget::Event { .. } => {
                    canvas.selection.update(|s| s.clear());
                    if mode.get_untracked() != WorkspaceMode::Screens {
                        mode.set(WorkspaceMode::Screens);
                    }
                }
            }
        });
        let a11y_report_dialog = crate::a11y_report_dialog::A11yReportDialogState::new();
        let lint_panel = lint_panel.with_on_open_audit_report({
            let dlg = a11y_report_dialog.clone();
            move || dlg.open()
        });
        let canvas = canvas
            .with_on_lint_badge_click({
                let lp = lint_panel.clone();
                move |node_id| lp.open_for_node(node_id)
            })
            .with_on_open_audit_report({
                let dlg = a11y_report_dialog.clone();
                move || dlg.open()
            });
        Self {
            project,
            active_screen,
            canvas,
            palette,
            icon_browser,
            asset_sidebar,
            left_bottom_tab,
            inspector,
            tree_panel,
            mode,
            flow_view,
            preview,
            theme_view,
            materials_view,
            #[cfg(not(target_arch = "wasm32"))]
            build_runner,
            distribute_view,
            lint_panel,
            outer_ratio: Signal::new(0.18),
            inner_ratio: Signal::new(0.75),
            app_theme_idx,
            app_theme_open: Signal::new(false),
            #[cfg(not(target_arch = "wasm32"))]
            app_theme_file: Rc::new(RefCell::new(None)),
            prefs,
            keyboard_directory,
            view_guide,
            export_dialog: crate::export_dialog::ExportDialogState::new(),
            a11y_report_dialog,
            undo,
            toasts,
            file,
            file_revision: Signal::new(0),
            settings,
            settings_revision,
            welcome,
            #[cfg(not(target_arch = "wasm32"))]
            version_history: crate::version_history_dialog::VersionHistoryState::new(),
            autosave,
            autosave_saved_at,
            recovery_dialog,
            recoverable_count,
            screen_list_scroll: ScrollController::new(0.0, 0.0).key_prefix("screens"),
            screen_ctx_visible: Signal::new(false),
            screen_ctx_position: Signal::new((0.0, 0.0)),
            screen_ctx_target: Signal::new(None),
            screen_rename_target: Signal::new(None),
            screen_rename_buffer: TextFieldState::new(""),
            search_visible: Signal::new(false),
            search_query: TextFieldState::new(""),
            search_selected_idx: Signal::new(0),
            search_results_scroll: ScrollController::new(0.0, 0.0).key_prefix("search-results"),
            assets,
            assets_revision,
            custom_widgets,
            custom_widgets_revision,
        }
    }

    /// Rescans `<project_dir>/widgets/*.json` for custom widget manifests (§1.12),
    /// bumping `custom_widgets_revision` when anything changes on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_custom_widgets(&self) {
        let proj_dir = self
            .file
            .borrow()
            .path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf);
        let changed = self
            .custom_widgets
            .borrow_mut()
            .sync_project_dir(proj_dir.as_deref());
        if changed {
            self.custom_widgets_revision
                .update(|r| *r = r.wrapping_add(1));
            for (file, err) in self.custom_widgets.borrow().load_errors() {
                self.show_error_toast(&format!("Custom widget manifest `{file}`: {err}"));
            }
        }
    }

    /// Bumps the shared asset revision signal so canvas, preview, inspector,
    /// and asset sidebars re-evaluate cached images and icon folders.
    pub fn bump_assets(&self) {
        self.assets_revision.update(|r| *r = r.wrapping_add(1));
    }

    /// Handles OS image files dropped onto the builder window (§2.1).
    ///
    /// Imports each file into the project (copying external files into
    /// `<project_dir>/assets/` when saved so paths remain project-relative)
    /// and inserts `Widget::Image` nodes into the active screen's selected
    /// container (or root) as a single undoable edit.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn handle_dropped_images(&self, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.mode.get_untracked() == WorkspaceMode::Distribute {
            let proj_dir = self
                .file
                .borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            if let Some(first) = paths.first() {
                self.distribute_view
                    .set_app_icon_from_path(first, proj_dir.as_deref());
            }
            return;
        }
        if self.mode.get_untracked() != WorkspaceMode::Screens {
            self.switch_mode(WorkspaceMode::Screens);
        }
        import_images_into_screen(
            &self.project,
            &self.active_screen,
            &self.canvas.selection,
            &self.undo,
            &self.toasts,
            &self.file,
            &self.assets_revision,
            paths,
        );
    }

    /// Snapshots the current project and applies a mutation (undoable).
    ///
    /// Use this for mutations that originate outside the canvas (palette clicks,
    /// screen management, inspector edits) to ensure they're captured in the
    /// undo history.
    pub fn do_action(&self, f: impl FnOnce(&mut Project)) {
        let was_clean = !self.file.borrow().is_dirty(&self.project.get_untracked());
        if !edit::commit(&self.project, &self.undo, &self.toasts, f) {
            return;
        }
        // First edit after save: bump file_revision so the window title
        // picks up the dirty indicator without a full parent rebuild.
        if was_clean {
            self.file_revision.update(|r| *r += 1);
            self.bump_assets();
        }
    }

    /// Undoes the last action, restoring the previous project state.
    pub fn undo(&self) {
        let current = self.project.get_untracked();
        let old_dims = current
            .screens
            .get(self.active_screen.get_untracked())
            .map(|s| (s.width, s.height));
        let was_dirty = self.file.borrow().is_dirty(&current);
        // Borrow must be dropped before project.set() triggers a rebuild.
        let restored = self.undo.borrow_mut().undo(current);
        if let Some(restored) = restored {
            let now_dirty = self.file.borrow().is_dirty(&restored);
            let theme_idx = restored.app_theme.index();
            self.project.set(restored);
            self.app_theme_idx.set(Some(theme_idx));
            self.validate_selection();
            let new_dims = self
                .project
                .get_untracked()
                .screens
                .get(self.active_screen.get_untracked())
                .map(|s| (s.width, s.height));
            if old_dims != new_dims {
                self.canvas.zoom_to_fit();
            }
            // Dirty-state changed (e.g. undid back to saved baseline, or
            // re-dirtied after a save): bump file_revision for the title bar.
            if was_dirty != now_dirty {
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
            }
        }
    }

    /// Redoes the last undone action.
    pub fn redo(&self) {
        let current = self.project.get_untracked();
        let old_dims = current
            .screens
            .get(self.active_screen.get_untracked())
            .map(|s| (s.width, s.height));
        let was_dirty = self.file.borrow().is_dirty(&current);
        let restored = self.undo.borrow_mut().redo(current);
        if let Some(restored) = restored {
            let now_dirty = self.file.borrow().is_dirty(&restored);
            let theme_idx = restored.app_theme.index();
            self.project.set(restored);
            self.app_theme_idx.set(Some(theme_idx));
            self.validate_selection();
            let new_dims = self
                .project
                .get_untracked()
                .screens
                .get(self.active_screen.get_untracked())
                .map(|s| (s.width, s.height));
            if old_dims != new_dims {
                self.canvas.zoom_to_fit();
            }
            if was_dirty != now_dirty {
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
            }
        }
    }

    // ── Screen operations ──────────────────────────────────────────────────
    //
    // All screen ops go through `do_action` so they land in one undo history
    // alongside canvas edits. They keep `active_screen` in sync: when a
    // screen is deleted, inserted, or reordered, the active index is
    // adjusted so the same screen stays selected (or a reasonable neighbor
    // takes over if the active one was removed).

    /// Appends a new blank screen named "Screen N" (next unused N) and
    /// switches the active index to it.
    pub fn add_screen(&self) {
        self.add_screen_at(None);
    }

    /// Appends a new blank screen, optionally pinned to a specific Flow graph
    /// world position, sized to match the active screen's artboard, and
    /// switches the active index to it.
    pub fn add_screen_at(&self, flow_position: Option<[f32; 2]>) {
        let (next_idx, base_w, base_h) = {
            let proj = self.project.get_untracked();
            let active = self.active_screen.get_untracked();
            let (w, h) = proj
                .screens
                .get(active)
                .or_else(|| proj.start_screen())
                .map(|s| (s.width, s.height))
                .unwrap_or((480.0, 720.0));
            (proj.screens.len(), w, h)
        };
        self.do_action(move |proj| {
            let name = unique_screen_name(proj, "Screen");
            let mut screen = Screen::new(&name);
            screen.width = base_w;
            screen.height = base_h;
            screen.flow_position = flow_position;
            proj.screens.push(screen);
        });
        self.active_screen.set_unchecked(next_idx);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Appends a new overlay screen (defaulting to Modal unless another
    /// presentation is supplied), sized to match the active screen's artboard,
    /// and switches the active index to it (§1.14).
    pub fn add_overlay_screen(&self, presentation: crate::description::ScreenPresentation) {
        let (next_idx, base_w, base_h) = {
            let proj = self.project.get_untracked();
            let active = self.active_screen.get_untracked();
            let (w, h) = proj
                .screens
                .get(active)
                .or_else(|| proj.start_screen())
                .map(|s| (s.width, s.height))
                .unwrap_or((480.0, 720.0));
            (proj.screens.len(), w, h)
        };
        let prefix = match &presentation {
            crate::description::ScreenPresentation::Modal { .. } => "Modal",
            crate::description::ScreenPresentation::Sheet { .. } => "Sheet",
            crate::description::ScreenPresentation::Drawer { .. } => "Drawer",
            crate::description::ScreenPresentation::Fullscreen => "Overlay",
            crate::description::ScreenPresentation::Replace => "Overlay",
        };
        self.do_action(move |proj| {
            let name = unique_screen_name(proj, prefix);
            let mut screen = Screen::new_overlay(&name, presentation);
            screen.width = base_w;
            screen.height = base_h;
            proj.screens.push(screen);
        });
        self.active_screen.set_unchecked(next_idx);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Renames the screen at `idx`. Trims surrounding whitespace and no-ops
    /// on empty or unchanged names. Updates all navigation references.
    pub fn rename_screen(&self, idx: usize, new_name: &str) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let old_name = {
            let proj = self.project.get_untracked();
            proj.screens.get(idx).map(|s| s.name.clone())
        };
        let Some(old_name) = old_name else { return };
        if old_name == trimmed {
            return;
        }
        // Prevent collision: if another screen already owns this name, skip
        // silently — the inline rename UI should have shown a warning first
        // rather than land here, but the invariant is worth enforcing.
        let already_taken = {
            let proj = self.project.get_untracked();
            proj.screens
                .iter()
                .enumerate()
                .any(|(i, s)| i != idx && s.name == trimmed)
        };
        if already_taken {
            return;
        }
        let new_name = trimmed.to_string();
        self.do_action(move |proj| {
            proj.rename_screen(&old_name, &new_name);
        });
    }

    /// Duplicates the screen at `idx`, inserting the copy right after it
    /// with a disambiguated name ("Name Copy", or "Name Copy 2" if taken).
    /// The duplicate becomes the active screen.
    pub fn duplicate_screen(&self, idx: usize) {
        let (name, screen) = {
            let proj = self.project.get_untracked();
            let Some(screen) = proj.screens.get(idx) else {
                return;
            };
            (screen.name.clone(), screen.clone())
        };
        let copy_name = unique_screen_name(&self.project.get_untracked(), &format!("{name} Copy"));
        self.do_action(move |proj| {
            let mut copy = screen.clone();
            copy.name = copy_name;
            // A duplicated screen is never the start screen — the original
            // keeps that role to avoid two "start" screens in the project.
            copy.is_start = false;
            // Refresh node IDs inside the cloned tree so selection/undo
            // don't collide with the source screen.
            copy.root = copy.root.deep_clone();
            // Offset any pinned Flow graph position so the copy doesn't sit
            // directly on top of the source card.
            if let Some([x, y]) = copy.flow_position {
                copy.flow_position = Some([x + 28.0, y + 28.0]);
            }
            let insert_at = (idx + 1).min(proj.screens.len());
            proj.screens.insert(insert_at, copy);
        });
        self.active_screen.set_unchecked(idx + 1);
        self.canvas.selection.update(|s| s.clear());
    }

    /// Deletes the screen at `idx`. Refuses to delete the last remaining
    /// screen so the project always has at least one. If the deleted screen
    /// was the active one, the neighbor to its left takes over (or right,
    /// if it was at index 0).
    pub fn delete_screen(&self, idx: usize) {
        let screen_count = self.project.get_untracked().screens.len();
        if screen_count <= 1 {
            return;
        }
        let was_start = self
            .project
            .get_untracked()
            .screens
            .get(idx)
            .map(|s| s.is_start)
            .unwrap_or(false);
        self.do_action(move |proj| {
            if idx >= proj.screens.len() {
                return;
            }
            proj.screens.remove(idx);
            // If the removed screen was the start screen, promote the first
            // remaining screen so the project still has a designated entry.
            if was_start && !proj.screens.is_empty() {
                proj.screens[0].is_start = true;
            }
        });
        // Clamp active screen and clear selection since the active tree
        // may have changed.
        let active = self.active_screen.get_untracked();
        let new_len = self.project.get_untracked().screens.len();
        if new_len > 0 && active >= new_len {
            self.active_screen.set_unchecked(new_len - 1);
        } else if active > idx {
            self.active_screen.set_unchecked(active - 1);
        } else if active == idx {
            // Stay put — the screen that was to the right of the deleted
            // one now occupies the same index, unless we ran off the end.
            let clamped = active.min(new_len.saturating_sub(1));
            self.active_screen.set_unchecked(clamped);
        }
        self.canvas.selection.update(|s| s.clear());
    }

    /// Moves a screen from `from` to `to`, keeping the currently active
    /// screen in view even if its index shifts as a result of the move.
    pub fn move_screen(&self, from: usize, to: usize) {
        let screen_count = self.project.get_untracked().screens.len();
        if from == to || from >= screen_count || to >= screen_count {
            return;
        }
        let active_before = self.active_screen.get_untracked();
        self.do_action(move |proj| {
            let screen = proj.screens.remove(from);
            let insert_at = to.min(proj.screens.len());
            proj.screens.insert(insert_at, screen);
        });
        // Recompute the active index so the same screen stays selected.
        let new_active = if active_before == from {
            to
        } else if from < active_before && to >= active_before {
            active_before - 1
        } else if from > active_before && to <= active_before {
            active_before + 1
        } else {
            active_before
        };
        self.active_screen.set_unchecked(new_active);
    }

    /// Marks the screen at `idx` as the start screen, unsetting the flag on
    /// any other screen that previously held it. A project always has
    /// exactly one start screen.
    pub fn set_start_screen(&self, idx: usize) {
        let already_start = self
            .project
            .get_untracked()
            .screens
            .get(idx)
            .map(|s| s.is_start)
            .unwrap_or(false);
        if already_start {
            return;
        }
        self.do_action(move |proj| {
            for (i, screen) in proj.screens.iter_mut().enumerate() {
                screen.is_start = i == idx;
            }
        });
    }

    /// Removes selected node IDs that no longer exist in the project.
    fn validate_selection(&self) {
        let proj = self.project.get_untracked();
        if proj.screens.is_empty() {
            self.canvas.selection.update(|s| s.clear());
            return;
        }
        let mut idx = self.active_screen.get_untracked();
        // Clamp active screen index FIRST if screens were removed (e.g., undo
        // of Add Screen while viewing the added screen).
        if idx >= proj.screens.len() {
            idx = proj.screens.len() - 1;
            self.active_screen.set(idx);
        }
        if let Some(screen) = proj.screens.get(idx) {
            self.canvas.selection.update(|sel| {
                sel.retain(|id| screen.root.find_node(id).is_some());
            });
        }
        self.canvas.prune_active_states();
    }

    // ── File operations ────────────────────────────────────────────────────

    /// Returns `true` if the project differs from the last saved/opened state.
    pub fn is_dirty(&self) -> bool {
        // Subscribe to both signals so build() rebuilds whenever either changes.
        let _ = self.file_revision.get();
        let project = self.project.get();
        self.file.borrow().is_dirty(&project)
    }

    /// Returns `true` if the project differs from the last saved/opened state
    /// without subscribing to reactive signals (safe inside DOM callbacks).
    pub fn is_dirty_untracked(&self) -> bool {
        let project = self.project.get_untracked();
        self.file.borrow().is_dirty(&project)
    }

    /// Browser `beforeunload` decision: prompts while unsaved edits exist
    /// without mutating state (the browser never reports Stay vs. Leave).
    pub fn before_unload_decision(&self) -> lumina_ui::UnloadDecision {
        if self.is_dirty_untracked() {
            lumina_ui::UnloadDecision::Prompt
        } else {
            lumina_ui::UnloadDecision::Allow
        }
    }

    /// Returns the title that should appear in the window title bar:
    /// `"Project Name • Lumina Builder"` (with `•` prefix when dirty).
    ///
    /// Uses untracked reads so the caller controls which signals drive
    /// title refreshes (typically `file_revision` only, not every project edit).
    pub fn window_title(&self) -> String {
        let project = self.project.get_untracked();
        let dirty = self.file.borrow().is_dirty(&project);
        let name = self.file.borrow().display_name(&project);
        if dirty {
            format!("\u{2022} {name} \u{2014} Lumina Builder")
        } else {
            format!("{name} \u{2014} Lumina Builder")
        }
    }

    /// Shows an informational toast notification.
    pub fn show_info_toast(&self, msg: &str) {
        self.toasts.show(
            widgets::toast(msg).variant(widgets::ToastVariant::Info),
            std::time::Duration::from_secs(3),
        );
    }

    /// Shows an error toast notification.
    pub fn show_error_toast(&self, msg: &str) {
        self.toasts.show(
            widgets::toast(msg).variant(widgets::ToastVariant::Error),
            std::time::Duration::from_secs(5),
        );
    }

    /// Returns the disk path of the currently watched custom app theme file, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn app_theme_source_path(&self) -> Option<std::path::PathBuf> {
        self.app_theme_file.borrow().clone()
    }

    /// Imports a `.theme.toml` or `.theme.json` file as the active canvas theme
    /// for the current project, and starts watching it for live reload.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn import_app_theme(&self) {
        let cfg =
            FileDialogConfig::new()
                .title("Import App Theme")
                .filter(lumina::FileFilter::new(
                    "Lumina Theme (TOML / JSON)",
                    &["toml", "json"],
                ));
        let Some(path) = FileDialog::open_file(cfg) else {
            return;
        };
        self.load_app_theme_from_path(&path, true);
    }

    /// Reloads an already-imported custom app theme file when modified on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload_app_theme_from_path(&self, path: &std::path::Path) {
        self.load_app_theme_from_path(path, false);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_app_theme_from_path(&self, path: &std::path::Path, record_undo: bool) {
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) => {
                self.show_error_toast(&format!("Failed to read theme file: {e}"));
                return;
            }
        };
        let hint = path.to_str();
        let parsed = match lumina_ui::CustomTheme::from_str_auto(&content, hint) {
            Ok(t) => t,
            Err(e) => {
                self.show_error_toast(&format!("Invalid theme file: {e}"));
                return;
            }
        };
        let name = parsed
            .name()
            .map(str::to_string)
            .or_else(|| {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.strip_suffix(".theme").unwrap_or(s).to_string())
            })
            .unwrap_or_else(|| "Custom".to_string());
        let format = ThemeFileFormat::detect(&content, hint);
        let custom = ProjectCustomTheme {
            name: name.clone(),
            format,
            source: content,
            dark_source: None,
        };
        *self.app_theme_file.borrow_mut() = Some(path.to_path_buf());
        if record_undo {
            self.do_action(|p| {
                p.custom_theme = Some(custom);
                p.app_theme = AppTheme::Custom;
            });
            self.app_theme_idx.set(Some(AppTheme::Custom.index()));
            self.toasts.show(
                widgets::toast(format!("Loaded app theme \"{name}\""))
                    .variant(widgets::ToastVariant::Success),
                std::time::Duration::from_secs(3),
            );
        } else {
            self.project.update(|p| {
                p.custom_theme = Some(custom);
                p.app_theme = AppTheme::Custom;
            });
            self.app_theme_idx.set(Some(AppTheme::Custom.index()));
            self.show_info_toast(&format!("Reloaded app theme \"{name}\""));
        }
    }

    /// Exports the project's currently active canvas theme to a `.theme.toml`
    /// or `.theme.json` file on disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn export_app_theme(&self) {
        let proj = self.project.get_untracked();
        let slug = match &proj.app_theme {
            AppTheme::Custom => proj
                .custom_theme
                .as_ref()
                .map_or("custom", |ct| ct.name.as_str()),
            other => other.name(),
        }
        .to_ascii_lowercase()
        .replace(' ', "-");
        let cfg = FileDialogConfig::new()
            .title("Export App Theme")
            .default_name(format!("{slug}.theme.toml"))
            .filter(lumina::FileFilter::new("TOML Theme", &["toml"]))
            .filter(lumina::FileFilter::new("JSON Theme", &["json"]));
        let Some(path) = FileDialog::save_file(cfg) else {
            return;
        };
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        let theme = crate::canvas::resolve_project_theme(&proj);
        let mut theme_cfg = lumina_ui::ThemeConfig::from_theme(theme.as_ref());
        if theme_cfg.name.is_none() {
            theme_cfg.name = Some(proj.app_theme.name().to_string());
        }
        let serialized = if is_json {
            theme_cfg.to_json()
        } else {
            theme_cfg.to_toml()
        };
        match serialized {
            Ok(text) => match std::fs::write(&path, text) {
                Ok(()) => {
                    self.toasts.show(
                        widgets::toast(format!("Exported theme to {}", path.display()))
                            .variant(widgets::ToastVariant::Success),
                        std::time::Duration::from_secs(3),
                    );
                }
                Err(e) => self.show_error_toast(&format!("Failed to write theme: {e}")),
            },
            Err(e) => self.show_error_toast(&format!("Failed to serialize theme: {e}")),
        }
    }

    /// Replaces the current project entirely. Clears undo history, selection,
    /// and resets the active screen — used by both new-project and open-project
    /// flows so they leave the workspace in a consistent baseline state.
    ///
    /// Resets canvas zoom/pan via [`CanvasState::zoom_to_fit`] so the new
    /// design lands centered at 100% instead of inheriting whatever frame
    /// the previous project happened to be viewed at.
    fn replace_project(&self, new_project: Project, new_file: ProjectFile) {
        // Sync the app theme picker to whatever the new project specifies.
        let theme_idx = new_project.app_theme.index();
        self.project.set(new_project);
        self.app_theme_idx.set(Some(theme_idx));
        self.active_screen.set(0);
        self.canvas.selection.update(|s| s.clear());
        self.canvas.zoom_to_fit();
        self.undo.borrow_mut().clear();
        self.export_dialog.reset_for_project();
        self.flow_view.reset_for_project();
        self.preview.close();
        #[cfg(not(target_arch = "wasm32"))]
        {
            *self.app_theme_file.borrow_mut() = None;
        }
        self.autosave.borrow_mut().clear_current_draft();
        self.autosave_saved_at.set(None);
        *self.file.borrow_mut() = new_file;
        let resolved_export = self.resolve_export_directory_string();
        self.distribute_view
            .reset_for_project(resolved_export.as_deref());
        self.file_revision.update(|r| *r += 1);
    }

    /// Creates a new untitled project, replacing the current one.
    /// Prompts to discard unsaved changes if the current project is dirty.
    /// Returns `true` if a new project was created, `false` if cancelled.
    pub fn new_project(&self) -> bool {
        if !self.confirm_discard_unsaved("New Project") {
            return false;
        }
        let project = Project::new("Untitled");
        let file = ProjectFile::untitled(&project);
        self.replace_project(project, file);
        true
    }

    /// Opens a project from disk via a native file picker.
    /// Prompts to discard unsaved changes if the current project is dirty.
    /// On error, surfaces a message dialog and leaves the workspace untouched.
    /// Returns `true` if a project was opened, `false` if cancelled or failed.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_project(&self) -> bool {
        if !self.confirm_discard_unsaved("Open Project") {
            return false;
        }
        let mut config = FileDialogConfig::new()
            .title("Open Lumina Project")
            .filter(FILE_FILTER);
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let Some(path) = FileDialog::open_file(config) else {
            return false; // user cancelled
        };
        self.open_path_confirmed(&path)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn open_project(&self) -> bool {
        // No filesystem access on web — open is a no-op until we add a
        // file-input fallback in the welcome screen.
        false
    }

    /// Opens a `.lumina` project by selecting a folder (for example, an exported
    /// Cargo crate directory containing `<name>.lumina`). If the folder holds
    /// exactly one `.lumina` file it opens directly; if it holds several, opens
    /// a file picker in that folder; if it holds none, reports an error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_folder(&self) -> bool {
        if !self.confirm_discard_unsaved("Open Project Folder") {
            return false;
        }
        let mut config = FileDialogConfig::new().title("Open Project Folder");
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let Some(dir) = FileDialog::open_directory(config) else {
            return false;
        };
        self.open_folder_confirmed(&dir)
    }

    /// Opens either a `.lumina` file or a directory containing one (used by CLI
    /// startup arguments). Confirms discarding unsaved changes first.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path_or_folder(&self, path: &std::path::Path) -> bool {
        if path.is_dir() {
            if !self.confirm_discard_unsaved("Open Project Folder") {
                return false;
            }
            self.open_folder_confirmed(path)
        } else {
            self.open_path(path)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_folder_confirmed(&self, dir: &std::path::Path) -> bool {
        match project_file::find_projects_in_dir(dir) {
            Ok(mut files) if files.len() == 1 => self.open_path_confirmed(&files.remove(0)),
            Ok(files) if files.len() > 1 => {
                let config = FileDialogConfig::new()
                    .title("Choose Lumina Project")
                    .directory(dir.to_path_buf())
                    .filter(FILE_FILTER);
                let Some(chosen) = FileDialog::open_file(config) else {
                    return false;
                };
                self.open_path_confirmed(&chosen)
            }
            Ok(_) => {
                FileDialog::error(
                    "No Lumina Project Found",
                    &format!(
                        "\"{}\" does not contain a .lumina project file.\n\n\
                         Lumina Builder opens .lumina design files (exported crates cannot be \
                         reverse-engineered from Rust source alone).",
                        dir.display()
                    ),
                );
                false
            }
            Err(e) => {
                FileDialog::error("Failed to Open Folder", &e.to_string());
                false
            }
        }
    }

    /// Opens a project at the given path. Used by both the welcome screen's
    /// recent-projects list and File > Open Recent. Confirms discarding
    /// unsaved changes first.
    ///
    /// On read failure, surfaces an error dialog. If the file is missing,
    /// also forgets the entry from recent-projects so the welcome list
    /// self-heals after broken entries are clicked.
    /// Returns `true` if the project loaded, `false` on cancel or error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_path(&self, path: &std::path::Path) -> bool {
        if !self.confirm_discard_unsaved("Open Project") {
            return false;
        }
        self.open_path_confirmed(path)
    }

    /// Opens `path` after any unsaved-changes confirmation has already passed.
    /// If an unrecovered crash draft targets `path`, offers to recover it
    /// instead of loading the older on-disk file.
    #[cfg(not(target_arch = "wasm32"))]
    fn open_path_confirmed(&self, path: &std::path::Path) -> bool {
        let matching_draft = self
            .autosave
            .borrow()
            .store()
            .find_recoverable_for_path(path);
        if let Some(draft) = matching_draft {
            let when = crate::welcome::format_relative_time(draft.saved_at);
            let when_clause = if when.is_empty() {
                String::new()
            } else {
                format!(" ({when})")
            };
            let recover_instead = FileDialog::yes_no(
                "Recover Unsaved Changes?",
                &format!(
                    "An autosaved crash-recovery draft was found for \"{}\"{when_clause}.\n\nRecover the unsaved draft instead of opening the last saved file?",
                    draft.project_name
                ),
            );
            if recover_instead {
                return self.recover_entry_confirmed(draft);
            }
        }

        match project_file::read_project(path) {
            Ok(project) => {
                let file = ProjectFile::loaded(path.to_path_buf(), &project);
                self.replace_project(project, file);
                self.touch_recent(path);
                true
            }
            Err(e) => {
                // If the file is missing on disk, drop it from the recent
                // list so the welcome screen self-heals on the next open.
                if let project_file::ProjectFileError::Io(io) = &e
                    && io.kind() == std::io::ErrorKind::NotFound
                {
                    self.forget_recent(path);
                }
                FileDialog::error("Failed to Open Project", &e.to_string());
                false
            }
        }
    }

    /// Loads the bundled sample design — used by the welcome screen's
    /// "Try Taskflow Sample" action. Returns `true` if loaded, `false` if cancelled.
    pub fn open_sample(&self) -> bool {
        if !self.confirm_discard_unsaved("Open Sample") {
            return false;
        }
        let project = sample_project();
        let file = ProjectFile::untitled(&project);
        self.replace_project(project, file);
        true
    }

    /// Saves to the current path, or falls through to [`save_as`] if the
    /// project has never been saved before. Returns `true` on success.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self) -> bool {
        let path = self.file.borrow().path.clone();
        match path {
            Some(path) => self.write_to(&path),
            None => self.save_as(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save(&self) -> bool {
        false
    }

    /// Prompts for a destination via a native save dialog and writes the
    /// project there. Returns `true` on success, `false` on cancel or error.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_as(&self) -> bool {
        let project = self.project.get_untracked();
        let default_name = format!(
            "{}.{FILE_EXTENSION}",
            sanitize_filename(&project.metadata.name)
        );

        let mut config = FileDialogConfig::new()
            .title("Save Lumina Project")
            .default_name(default_name)
            .filter(FILE_FILTER);
        if let Some(dir) = self.last_used_directory() {
            config = config.directory(dir);
        }
        let Some(mut path) = FileDialog::save_file(config) else {
            return false;
        };
        // Ensure the path ends with our extension — some platforms (and some
        // users) don't append it automatically when typing a filename.
        if path.extension().and_then(|e| e.to_str()) != Some(FILE_EXTENSION) {
            path.set_extension(FILE_EXTENSION);
        }
        self.write_to(&path)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save_as(&self) -> bool {
        false
    }

    /// Writes the current project to `path` and updates the file state on
    /// success. Surfaces a message dialog on failure.
    ///
    /// On success, also writes a snapshot to the project's version history
    /// directory. Snapshot failures are non-fatal — the primary save has
    /// already succeeded; failing to remember a history entry is logged
    /// but not surfaced as an error.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_to(&self, path: &std::path::Path) -> bool {
        let project = self.project.get_untracked();
        match project_file::write_project(path, &project) {
            Ok(()) => {
                // If this is a "Save As" to a new path, copy the existing
                // history directory along so the timeline survives the move.
                let prev_path = self.file.borrow().path.clone();
                if let Some(prev) = prev_path.as_ref()
                    && prev != path
                {
                    let _ = crate::version_history::copy_history_dir(prev, path);
                }

                let mut file = self.file.borrow_mut();
                file.path = Some(path.to_path_buf());
                file.mark_clean(&project);
                drop(file);
                self.autosave.borrow_mut().clear_current_draft();
                self.autosave_saved_at.set(None);
                self.file_revision.update(|r| *r += 1);
                self.bump_assets();
                self.touch_recent(path);

                // Snapshot the just-saved state into version history.
                if let Err(e) = crate::version_history::write_snapshot(path, &project) {
                    eprintln!("Failed to write history snapshot: {e}");
                }

                true
            }
            Err(e) => {
                FileDialog::error("Failed to Save Project", &e.to_string());
                false
            }
        }
    }

    /// Promotes `path` to the front of the recent-projects list and persists
    /// settings. Errors are logged but do not block the user — failing to
    /// remember a recent project should not break the operation that just
    /// succeeded.
    #[cfg(not(target_arch = "wasm32"))]
    fn touch_recent(&self, path: &std::path::Path) {
        let path_str = path.to_string_lossy().into_owned();
        self.settings.borrow_mut().project.touch_recent(path_str);
        self.persist_settings();
        self.settings_revision.update(|r| *r += 1);
    }

    /// Removes `path` from the recent-projects list and persists settings.
    #[cfg(not(target_arch = "wasm32"))]
    fn forget_recent(&self, path: &std::path::Path) {
        let path_str = path.to_string_lossy().into_owned();
        self.settings.borrow_mut().project.forget_recent(&path_str);
        self.persist_settings();
        self.settings_revision.update(|r| *r += 1);
    }

    /// Updates the `show_welcome_on_startup` preference and persists settings.
    fn set_show_welcome_on_startup(&self, show: bool) {
        self.settings.borrow_mut().project.show_welcome_on_startup = show;
        self.persist_settings();
        self.settings_revision.update(|r| *r += 1);
    }

    /// Writes the current settings to disk (desktop) or `localStorage` (web).
    /// Failure is logged but non-fatal.
    fn persist_settings(&self) {
        #[cfg(not(test))]
        if let Err(e) = self.settings.borrow().save() {
            eprintln!("Failed to persist settings: {e}");
        }
    }

    /// Returns the directory to seed file dialogs with: the parent of the
    /// current file path if the project has been saved, otherwise the user's
    /// configured `default_save_dir` (or its existing parent) if valid.
    #[cfg(not(target_arch = "wasm32"))]
    fn last_used_directory(&self) -> Option<std::path::PathBuf> {
        if let Some(parent) = self
            .file
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        {
            return Some(parent);
        }
        let configured = self.settings.borrow().project.default_save_dir.clone();
        let trimmed = configured.trim();
        if trimmed.is_empty() {
            return None;
        }
        let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
            dirs::home_dir()
                .map(|h| h.join(rest))
                .unwrap_or_else(|| std::path::PathBuf::from(trimmed))
        } else if trimmed == "~" {
            dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from(trimmed))
        } else {
            std::path::PathBuf::from(trimmed)
        };
        if expanded.is_dir() {
            Some(expanded)
        } else {
            expanded
                .parent()
                .filter(|p| p.is_dir())
                .map(std::path::Path::to_path_buf)
        }
    }

    /// Cross-platform yes/no confirmation (native dialog on desktop,
    /// `window.confirm` on web).
    fn confirm_yes_no(&self, title: &str, message: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            FileDialog::yes_no(title, message)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = title;
            web_sys::window()
                .and_then(|w| w.confirm_with_message(message).ok())
                .unwrap_or(false)
        }
    }

    /// If the project has unsaved changes, asks the user whether to discard
    /// them. Returns `true` if it's safe to proceed (clean, or user said yes).
    fn confirm_discard_unsaved(&self, action: &str) -> bool {
        if !self.is_dirty() {
            return true;
        }
        self.confirm_yes_no(
            action,
            "You have unsaved changes that will be lost.\n\nDiscard them?",
        )
    }

    /// Switch the top-level workspace mode, syncing Distribute fields and host
    /// capability preflight lazily on entry.
    pub fn switch_mode(&self, target: WorkspaceMode) {
        self.flow_view.dismiss_context_menu();
        self.theme_view.dismiss_context_menu();
        self.materials_view.dismiss_context_menu();
        self.distribute_view.dismiss_context_menu();
        self.screen_ctx_visible.set(false);
        if target != WorkspaceMode::Theme {
            self.theme_view.stop_chrome_preview();
        }
        if target == WorkspaceMode::Distribute {
            let resolved = self.resolve_export_directory_string();
            self.distribute_view.on_enter(resolved.as_deref());
        }
        self.mode.set(target);
    }

    /// Drain background `cargo-ship` build events (called at 10 Hz from `main.rs`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn drain_build_runner(&self) {
        self.build_runner.drain();
    }

    /// Advances the autosave debounce/interval scheduler (called at 1 Hz from
    /// `main.rs` on both desktop and web).
    pub fn tick_autosave(&self) {
        self.tick_autosave_at(web_time::Instant::now());
    }

    pub(crate) fn tick_autosave_at(&self, now: web_time::Instant) {
        let (enabled, interval_secs) = {
            let settings = self.settings.borrow();
            (
                settings.project.autosave_enabled,
                settings.project.effective_autosave_interval_secs(),
            )
        };
        let project = self.project.get_untracked();
        let (is_dirty, original_path) = {
            let file = self.file.borrow();
            #[cfg(not(target_arch = "wasm32"))]
            let path = file.path.clone();
            #[cfg(target_arch = "wasm32")]
            let path: Option<std::path::PathBuf> = None;
            (file.is_dirty(&project), path)
        };
        let outcome = self.autosave.borrow_mut().tick(
            now,
            enabled,
            std::time::Duration::from_secs(u64::from(interval_secs)),
            is_dirty,
            &project,
            original_path.as_deref(),
        );
        match outcome {
            crate::autosave::AutosaveTickOutcome::Saved { saved_at } => {
                self.autosave_saved_at.set(Some(saved_at));
            }
            crate::autosave::AutosaveTickOutcome::Cleaned => {
                self.autosave_saved_at.set(None);
            }
            crate::autosave::AutosaveTickOutcome::Failed {
                error,
                first_failure,
            } => {
                if first_failure {
                    self.show_error_toast(&format!("Autosave failed: {error}"));
                }
            }
            crate::autosave::AutosaveTickOutcome::Idle => {}
        }
    }

    /// Resolve the current project's remembered export directory (or default
    /// sibling folder) as a display path string.
    fn resolve_export_directory_string(&self) -> Option<String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let project = self.project.get_untracked();
            if let Some(stored) = project.export.directory.as_deref() {
                let stored_path = std::path::Path::new(stored);
                let resolved = if stored_path.is_relative() {
                    self.file
                        .borrow()
                        .path
                        .as_ref()
                        .and_then(|p| p.parent())
                        .map(|parent| {
                            if stored_path == std::path::Path::new(".") {
                                parent.to_path_buf()
                            } else {
                                parent.join(stored_path)
                            }
                        })
                        .unwrap_or_else(|| stored_path.to_path_buf())
                } else {
                    stored_path.to_path_buf()
                };
                Some(resolved.to_string_lossy().into_owned())
            } else {
                let slug = crate::export::crate_slug(&project.metadata.name);
                self.last_used_directory()
                    .map(|base| base.join(&slug).to_string_lossy().into_owned())
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Returns `true` when any blocking modal dialog or search overlay is open,
    /// so app-level shortcuts cannot mutate the canvas or stack modals behind it.
    pub fn has_open_modal(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        let version_history_open = self.version_history.visible.get_untracked();
        #[cfg(target_arch = "wasm32")]
        let version_history_open = false;

        self.welcome.visible.get_untracked()
            || self.prefs.visible.get_untracked()
            || self.keyboard_directory.visible.get_untracked()
            || self.recovery_dialog.visible.get_untracked()
            || version_history_open
            || self.export_dialog.visible.get_untracked()
            || self.a11y_report_dialog.visible.get_untracked()
            || self.asset_sidebar.relink_visible.get_untracked()
            || self.inspector.delete_state_modal_visible.get_untracked()
            || self.search_visible.get_untracked()
    }

    /// Whether the app may quit: asks first when quitting would interrupt an
    /// active build or lose unsaved changes.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn confirm_quit(&self) -> bool {
        // Confirm unsaved changes BEFORE cancelling any running build so
        // declining the unsaved prompt never aborts an active build.
        if !self.confirm_discard_unsaved("Quit Lumina Builder") {
            return false;
        }
        if self.build_runner.is_active() {
            let cancel_ok = FileDialog::yes_no(
                "Cancel Active Build?",
                "A Build & Distribute job is currently running. Cancel it and quit Lumina Builder?",
            );
            if !cancel_ok {
                return false;
            }
            self.build_runner.cancel();
        }
        self.autosave.borrow_mut().clear_current_draft();
        self.autosave_saved_at.set(None);
        true
    }

    /// Re-scans the recovery store and updates reactive recovery state.
    fn refresh_recoverable(&self) -> Vec<crate::autosave::RecoveryEntry> {
        let entries = self.autosave.borrow().store().list_recoverable();
        self.recoverable_count.set(entries.len());
        self.recovery_dialog.set_entries(entries.clone());
        entries
    }

    /// Opens the crash recovery dialog populated with any available drafts.
    pub fn show_recovery_dialog(&self) {
        let entries = self.refresh_recoverable();
        if entries.is_empty() {
            self.show_info_toast("No unsaved recovery drafts found.");
            return;
        }
        self.recovery_dialog.open_with(entries, false);
    }

    /// Recovers a crashed session draft into the workspace, prompting first if
    /// the current workspace has unsaved edits.
    pub fn recover_entry(&self, entry: crate::autosave::RecoveryEntry) -> bool {
        if !self.confirm_discard_unsaved("Recover Unsaved Work") {
            return false;
        }
        self.recover_entry_confirmed(entry)
    }

    /// Loads `entry` into the workspace after any discard confirmation has
    /// passed, immediately re-protects it under the current session, and only
    /// then removes the old crashed draft.
    pub(crate) fn recover_entry_confirmed(&self, entry: crate::autosave::RecoveryEntry) -> bool {
        let loaded = self.autosave.borrow().store().load_entry(&entry);
        let envelope = match loaded {
            Ok(env) => env,
            Err(e) => {
                #[cfg(not(target_arch = "wasm32"))]
                FileDialog::error("Failed to Recover Draft", &e.to_string());
                #[cfg(target_arch = "wasm32")]
                self.show_error_toast(&format!("Failed to recover draft: {e}"));
                return false;
            }
        };

        #[cfg(not(target_arch = "wasm32"))]
        let file = {
            let on_disk_baseline = envelope
                .original_path
                .as_deref()
                .and_then(|p| project_file::read_project(p).ok());
            ProjectFile::recovered(
                envelope.original_path.clone(),
                on_disk_baseline,
                &envelope.project,
            )
        };
        #[cfg(target_arch = "wasm32")]
        let file = ProjectFile::recovered(None, &envelope.project);

        self.replace_project(envelope.project.clone(), file);

        // Immediately write the recovered project under the active session so
        // a second crash/reload cannot lose the recovered work. Only unlink
        // the old crashed draft once the active session copy succeeds.
        let reprotect = self
            .autosave
            .borrow_mut()
            .write_immediate(&envelope.project, envelope.original_path.as_deref());
        match reprotect {
            Ok(saved_at) => {
                self.autosave_saved_at.set(Some(saved_at));
                self.autosave.borrow().store().discard_entry(&entry);
                let _ = self.refresh_recoverable();
            }
            Err(e) => {
                self.show_error_toast(&format!("Could not re-protect recovered draft: {e}"));
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        if let Some(orig) = envelope.original_path.as_deref()
            && orig.exists()
        {
            self.touch_recent(orig);
        }

        self.show_info_toast(&format!(
            "Recovered unsaved work for \"{}\"",
            entry.project_name
        ));
        true
    }

    /// Permanently discards a single crashed draft after user confirmation and refreshes the modal.
    fn discard_recovery_entry(&self, entry: crate::autosave::RecoveryEntry) {
        let confirmed = self.confirm_yes_no(
            "Discard Recovery Draft?",
            &format!(
                "Permanently delete the unsaved recovery draft for \"{}\"? This cannot be undone.",
                entry.project_name
            ),
        );
        if !confirmed {
            return;
        }
        self.autosave.borrow().store().discard_entry(&entry);
        let remaining = self.refresh_recoverable();
        if remaining.is_empty() {
            self.recovery_dialog.visible.set(false);
            if self.recovery_dialog.take_open_welcome_on_close() {
                self.welcome.visible.set(true);
            }
        }
    }

    /// Permanently discards all crashed drafts after user confirmation.
    fn discard_all_recovery(&self) {
        let entries = self.recovery_dialog.entries.get_untracked();
        if entries.is_empty() {
            return;
        }
        let confirmed = self.confirm_yes_no(
            "Discard All Recovery Drafts?",
            "Permanently delete all unsaved recovery drafts? This cannot be undone.",
        );
        if !confirmed {
            return;
        }
        self.autosave.borrow().store().discard_all(&entries);
        let _ = self.refresh_recoverable();
        self.recovery_dialog.visible.set(false);
        if self.recovery_dialog.take_open_welcome_on_close() {
            self.welcome.visible.set(true);
        }
    }

    /// Builds the crash recovery modal overlay.
    fn build_recovery_modal(&self) -> View {
        use crate::recovery_dialog::{RecoveryDialogActions, build_recovery_dialog};

        let ws_recover = self.clone();
        let ws_discard = self.clone();
        let ws_discard_all = self.clone();
        let ws_dismiss = self.clone();
        let actions = RecoveryDialogActions {
            recover: Rc::new(move |entry| ws_recover.recover_entry(entry)),
            discard_entry: Rc::new(move |entry| ws_discard.discard_recovery_entry(entry)),
            discard_all: Rc::new(move || ws_discard_all.discard_all_recovery()),
            on_dismiss: Rc::new(move || {
                if ws_dismiss.recovery_dialog.take_open_welcome_on_close() {
                    ws_dismiss.welcome.visible.set(true);
                }
            }),
        };
        build_recovery_dialog(&self.recovery_dialog, &actions)
    }

    /// Restores a project state previously loaded from a version-history
    /// snapshot. Confirms discard of unsaved changes first.
    ///
    /// Keeps the current file path AND its on-disk clean baseline so the
    /// restored older snapshot registers as dirty until the user explicitly
    /// saves it over the newer file on disk. Returns `true` if restored.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn restore_snapshot(&self, project: Project) -> bool {
        if !self.confirm_discard_unsaved("Restore Snapshot") {
            return false;
        }
        let file = self.file.borrow().clone();
        self.replace_project(project, file);
        true
    }

    /// Opens the version history dialog. No-op if the project hasn't been
    /// saved yet (no path → no history dir).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_version_history(&self) {
        if self.file.borrow().path.is_none() {
            FileDialog::message(
                "Version History",
                "Save the project first to start a history.",
            );
            return;
        }
        self.version_history.open();
    }

    /// Builds the version history modal, reading snapshots dynamically on open
    /// from the workspace's active project file path.
    #[cfg(not(target_arch = "wasm32"))]
    fn build_version_history_modal(&self) -> View {
        use crate::version_history_dialog::{VersionHistoryActions, build_version_history};

        let restore_ws = self.clone();
        let list_file = self.file.clone();
        let actions = VersionHistoryActions {
            restore: Rc::new(move |project: Project| restore_ws.restore_snapshot(project)),
            list_snapshots: Rc::new(move || match list_file.borrow().path.as_ref() {
                Some(p) => crate::version_history::list_snapshots(p),
                None => Vec::new(),
            }),
        };

        build_version_history(&self.version_history, &actions)
    }

    /// Builds the welcome screen modal. Pulls the current recent-projects
    /// list reactively from shared settings and wires action callbacks back
    /// into workspace methods (`new_project`, `open_project`, `open_path`,
    /// `forget_recent`, `open_sample`, `set_show_welcome_on_startup`).
    fn build_welcome_modal(&self) -> View {
        use crate::welcome::{self, WelcomeActions};

        let new_ws = self.clone();
        let sample_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let open_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let path_ws = self.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let forget_ws = self.clone();
        let recent_settings = self.settings.clone();
        let startup_settings = self.settings.clone();
        let set_startup_ws = self.clone();

        let actions = WelcomeActions {
            new_project: Rc::new(move || new_ws.new_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_project: Rc::new(move || open_ws.open_project()),
            #[cfg(not(target_arch = "wasm32"))]
            open_path: Rc::new(move |p: std::path::PathBuf| path_ws.open_path(&p)),
            #[cfg(not(target_arch = "wasm32"))]
            forget_recent: Rc::new(move |p: std::path::PathBuf| forget_ws.forget_recent(&p)),
            open_sample: Rc::new(move || sample_ws.open_sample()),
            recent_projects: Rc::new(move || {
                recent_settings.borrow().project.recent_projects.clone()
            }),
            show_on_startup: Rc::new(move || {
                startup_settings.borrow().project.show_welcome_on_startup
            }),
            set_show_on_startup: Rc::new(move |show| {
                set_startup_ws.set_show_welcome_on_startup(show);
            }),
            settings_revision: self.settings_revision.clone(),
        };

        welcome::build_welcome(&self.welcome, &actions)
    }

    /// Builds the keyboard shortcut directory modal.
    fn build_keyboard_directory_modal(&self) -> View {
        crate::keyboard_directory::build_keyboard_directory(&self.keyboard_directory)
    }

    /// Opens the Export Crate dialog, seeding the output folder from the
    /// project's remembered `export.directory` if set, otherwise from the
    /// project's directory (or configured default save directory) plus the
    /// crate slug.
    pub fn open_export(&self) {
        let default_dir = self.resolve_export_directory_string();
        self.export_dialog.open(default_dir.as_deref());
    }

    /// Persists the last exported crate directory on the project (`"."` when
    /// co-located with the `.lumina` file, relative when underneath its parent,
    /// absolute otherwise).
    #[cfg(not(target_arch = "wasm32"))]
    fn remember_export_directory(&self, exported_dir: &str) {
        let exported_path = std::path::Path::new(exported_dir);
        let stored = self
            .file
            .borrow()
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .and_then(|parent| exported_path.strip_prefix(parent).ok())
            .map(|rel| {
                if rel.as_os_str().is_empty() {
                    ".".to_string()
                } else {
                    rel.to_string_lossy().into_owned()
                }
            })
            .unwrap_or_else(|| exported_dir.to_string());

        let unchanged =
            self.project.get_untracked().export.directory.as_deref() == Some(stored.as_str());
        if !unchanged {
            self.project.update(|p| {
                p.export.directory = Some(stored);
            });
            self.file_revision.update(|r| *r += 1);
            self.bump_assets();
        }
    }

    /// Finalizes a crate export into `exported_dir`. When `save_project_in_dir`
    /// is true and the project has never been saved, writes `<crate-slug>.lumina`
    /// into `exported_dir` with `export.directory = "."` so the exported repo is
    /// self-contained and immediately reopenable in Builder.
    #[cfg(not(target_arch = "wasm32"))]
    fn complete_export(
        &self,
        exported_dir: &str,
        save_project_in_dir: bool,
    ) -> Option<std::path::PathBuf> {
        if save_project_in_dir && self.file.borrow().path.is_none() {
            let slug = crate::export::crate_slug(&self.project.get_untracked().metadata.name);
            let lumina_path =
                std::path::Path::new(exported_dir).join(format!("{slug}.{FILE_EXTENSION}"));
            self.project.update(|p| {
                p.export.directory = Some(".".to_string());
            });
            if self.write_to(&lumina_path) {
                return Some(lumina_path);
            }
        }
        self.remember_export_directory(exported_dir);
        None
    }

    /// Builds the Export Crate modal overlay.
    fn build_export_modal(&self) -> View {
        let proj = self.project.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let file = self.file.clone();
        let ws = self.clone();
        let lp = self.lint_panel.clone();
        crate::export_dialog::build_export_dialog(
            &self.export_dialog,
            Rc::new(move || proj.get_untracked()),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(move || {
                file.borrow()
                    .path
                    .as_deref()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_path_buf())
            }),
            #[cfg(not(target_arch = "wasm32"))]
            Rc::new(move |dir, save_in_dir| ws.complete_export(dir, save_in_dir)),
            #[cfg(target_arch = "wasm32")]
            Rc::new(move |dir| {
                let _ = (&ws, dir);
            }),
            Rc::new(move |errors_only| {
                if errors_only {
                    lp.open_errors();
                } else {
                    lp.open_all();
                }
            }),
        )
    }

    /// Builds the reactive menu bar (File, Edit, View, Help).
    fn build_menu_bar(&self) -> View {
        #[cfg(feature = "profiler")]
        let menu_start = Instant::now();

        // Subscribe to project, selection, clipboard, file, and settings
        // revisions so Edit > Undo/Redo/Cut/Copy/Paste/Delete and Open Recent
        // stay live-updated.
        let _ = self.project.get();
        let has_selection = !self.canvas.selection.get().is_empty();
        let has_clipboard = !self.canvas.clipboard.get().nodes.is_empty();
        let _ = self.file_revision.get();
        let _ = self.settings_revision.get();
        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let recoverable_count = self.recoverable_count.get();

        let mb = menu_bar(vec![
            menu_bar_item("File", {
                let ws_new = self.clone();
                let ws_open = self.clone();
                #[cfg(not(target_arch = "wasm32"))]
                let ws_open_folder = self.clone();
                let ws_save = self.clone();
                let ws_save_as = self.clone();
                let ws_export = self.clone();
                let welcome_visible = self.welcome.visible.clone();

                let recent_entries: Vec<MenuEntry> = {
                    let recent = self.settings.borrow().project.recent_projects.clone();
                    if recent.is_empty() {
                        vec![menu_item("(no recent projects)").disabled(true).into()]
                    } else {
                        recent
                            .iter()
                            .map(|entry| {
                                let path = entry.path.clone();
                                let label = std::path::Path::new(&path)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(&path)
                                    .to_string();
                                let ws = self.clone();
                                menu_item(&label)
                                    .action(move || {
                                        #[cfg(not(target_arch = "wasm32"))]
                                        {
                                            ws.open_path(std::path::Path::new(&path));
                                        }
                                        #[cfg(target_arch = "wasm32")]
                                        let _ = (&ws, &path);
                                    })
                                    .into()
                            })
                            .collect()
                    }
                };

                #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
                let mut file_entries = vec![
                    menu_item("New")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_NEW))
                        .action(move || {
                            ws_new.new_project();
                        })
                        .into(),
                    menu_item("Open\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_OPEN))
                        .action(move || {
                            ws_open.open_project();
                        })
                        .into(),
                ];
                #[cfg(not(target_arch = "wasm32"))]
                file_entries.push(
                    menu_item("Open Folder\u{2026}")
                        .action(move || {
                            ws_open_folder.open_folder();
                        })
                        .into(),
                );
                file_entries.extend([
                    menu_item("Open Recent").submenu(recent_entries).into(),
                    menu_separator(),
                    menu_item("Save")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_SAVE))
                        .action(move || {
                            ws_save.save();
                        })
                        .into(),
                    menu_item("Save As\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_SAVE_AS))
                        .action(move || {
                            ws_save_as.save_as();
                        })
                        .into(),
                    menu_separator(),
                    {
                        let ws_history = self.clone();
                        menu_item("Version History\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_history.show_version_history();
                                // Suppress unused warning on wasm.
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_history;
                            })
                            .into()
                    },
                    {
                        let ws_recover = self.clone();
                        let recover_label = if recoverable_count > 0 {
                            format!("Recover Unsaved Work ({recoverable_count})\u{2026}")
                        } else {
                            "Recover Unsaved Work\u{2026}".to_string()
                        };
                        menu_item(&recover_label)
                            .disabled(recoverable_count == 0)
                            .action(move || ws_recover.show_recovery_dialog())
                            .into()
                    },
                    menu_item("Welcome\u{2026}")
                        .action(move || welcome_visible.set(true))
                        .into(),
                    menu_separator(),
                    {
                        let ws_import_theme = self.clone();
                        menu_item("Import App Theme\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_import_theme.import_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_import_theme;
                            })
                            .into()
                    },
                    {
                        let ws_export_theme = self.clone();
                        menu_item("Export App Theme\u{2026}")
                            .action(move || {
                                #[cfg(not(target_arch = "wasm32"))]
                                ws_export_theme.export_app_theme();
                                #[cfg(target_arch = "wasm32")]
                                let _ = &ws_export_theme;
                            })
                            .into()
                    },
                    menu_separator(),
                    menu_item("Export\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::FILE_EXPORT))
                        .action(move || ws_export.open_export())
                        .into(),
                ]);
                file_entries
            }),
            menu_bar_item("Edit", {
                let can_undo = self.undo.borrow().can_undo();
                let can_redo = self.undo.borrow().can_redo();
                let ws_undo = self.clone();
                let ws_redo = self.clone();
                let ws_find = self.clone();
                let canvas_cut = self.canvas.clone();
                let canvas_copy = self.canvas.clone();
                let canvas_paste = self.canvas.clone();
                let canvas_dup = self.canvas.clone();
                let canvas_del = self.canvas.clone();
                let canvas_wrap = self.canvas.clone();
                let canvas_unwrap = self.canvas.clone();
                vec![
                    menu_item("Undo")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_UNDO))
                        .disabled(!can_undo)
                        .action(move || ws_undo.undo())
                        .into(),
                    menu_item("Redo")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_REDO))
                        .disabled(!can_redo)
                        .action(move || ws_redo.redo())
                        .into(),
                    menu_separator(),
                    menu_item("Cut")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_CUT))
                        .disabled(!has_selection)
                        .action(move || canvas_cut.cut_selected())
                        .into(),
                    menu_item("Copy")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_COPY))
                        .disabled(!has_selection)
                        .action(move || canvas_copy.copy_selected())
                        .into(),
                    menu_item("Paste")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_PASTE))
                        .disabled(!has_clipboard)
                        .action(move || canvas_paste.paste())
                        .into(),
                    menu_item("Duplicate")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_DUPLICATE))
                        .disabled(!has_selection)
                        .action(move || canvas_dup.duplicate_selected())
                        .into(),
                    menu_item("Delete")
                        .shortcut_opt(actions.shortcut(keybindings::EDIT_DELETE))
                        .disabled(!has_selection)
                        .action(move || canvas_del.delete_selected())
                        .into(),
                    menu_separator(),
                    menu_item("Wrap in VStack")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_WRAP))
                        .disabled(!has_selection)
                        .action(move || canvas_wrap.wrap_selected())
                        .into(),
                    menu_item("Unwrap")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_UNWRAP))
                        .disabled(!has_selection)
                        .action(move || canvas_unwrap.unwrap_selected())
                        .into(),
                    menu_separator(),
                    menu_item("Find\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_SEARCH))
                        .action(move || ws_find.open_search())
                        .into(),
                    menu_separator(),
                    menu_item("Preferences\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::APP_PREFERENCES))
                        .action({
                            let visible = self.prefs.visible.clone();
                            move || visible.set(true)
                        })
                        .into(),
                ]
            }),
            menu_bar_item("View", {
                let c_in = self.canvas.clone();
                let c_out = self.canvas.clone();
                let c_fit = self.canvas.clone();
                let c_sel = self.canvas.clone();
                let c_focus = self.canvas.clone();
                let focus_on = self.canvas.focus_overlay.get();
                let focus_menu_label = if focus_on {
                    "Hide Keyboard Navigation Overlay"
                } else {
                    "Show Keyboard Navigation Overlay"
                };
                let ws_screens = self.clone();
                let ws_flow = self.clone();
                let ws_theme = self.clone();
                let ws_materials = self.clone();
                let ws_distribute = self.clone();
                let ws_preview = self.clone();
                let active_mode = self.mode.get();
                let not_screens = active_mode != WorkspaceMode::Screens;
                vec![
                    menu_item("Screens Workspace")
                        .disabled(active_mode == WorkspaceMode::Screens)
                        .action(move || ws_screens.switch_mode(WorkspaceMode::Screens))
                        .into(),
                    menu_item("Flow Workspace")
                        .disabled(active_mode == WorkspaceMode::Flow)
                        .action(move || ws_flow.switch_mode(WorkspaceMode::Flow))
                        .into(),
                    menu_item("Theme Workspace")
                        .disabled(active_mode == WorkspaceMode::Theme)
                        .action(move || ws_theme.switch_mode(WorkspaceMode::Theme))
                        .into(),
                    menu_item("Materials Workspace")
                        .disabled(active_mode == WorkspaceMode::Materials)
                        .action(move || ws_materials.switch_mode(WorkspaceMode::Materials))
                        .into(),
                    menu_item("Distribute Workspace")
                        .disabled(active_mode == WorkspaceMode::Distribute)
                        .action(move || ws_distribute.switch_mode(WorkspaceMode::Distribute))
                        .into(),
                    menu_separator(),
                    menu_item("Live Preview")
                        .shortcut_opt(actions.shortcut(keybindings::CANVAS_PREVIEW))
                        .action(move || ws_preview.toggle_preview())
                        .into(),
                    menu_item(focus_menu_label)
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_FOCUS_OVERLAY))
                        .disabled(not_screens)
                        .action(move || c_focus.toggle_focus_overlay())
                        .into(),
                    menu_item(if self.lint_panel.open.get() {
                        "Hide Design Lint"
                    } else {
                        "Design Lint"
                    })
                    .shortcut_opt(actions.shortcut(keybindings::VIEW_DESIGN_LINT))
                    .action({
                        let lp = self.lint_panel.clone();
                        move || lp.toggle()
                    })
                    .into(),
                    menu_item(if self.canvas.lint_badges_visible.get() {
                        "Hide Canvas Lint Badges"
                    } else {
                        "Show Canvas Lint Badges"
                    })
                    .shortcut_opt(actions.shortcut(keybindings::VIEW_LINT_BADGES))
                    .disabled(not_screens)
                    .action({
                        let ws_badges = self.clone();
                        move || ws_badges.toggle_lint_badges()
                    })
                    .into(),
                    menu_item("Accessibility Audit Report\u{2026}")
                        .action({
                            let dlg = self.a11y_report_dialog.clone();
                            move || dlg.open()
                        })
                        .into(),
                    menu_separator(),
                    menu_item(if self.canvas.a11y_simulation.get().high_contrast {
                        "\u{2713} Simulate High Contrast"
                    } else {
                        "Simulate High Contrast"
                    })
                    .disabled(not_screens)
                    .action({
                        let sim_sig = self.canvas.a11y_simulation.clone();
                        move || {
                            sim_sig.update(|s| s.high_contrast = !s.high_contrast);
                        }
                    })
                    .into(),
                    menu_item(if self.canvas.a11y_simulation.get().large_text {
                        "\u{2713} Simulate Large Text (200%)"
                    } else {
                        "Simulate Large Text (200%)"
                    })
                    .disabled(not_screens)
                    .action({
                        let sim_sig = self.canvas.a11y_simulation.clone();
                        move || {
                            sim_sig.update(|s| s.large_text = !s.large_text);
                        }
                    })
                    .into(),
                    menu_item({
                        let cvd = self.canvas.a11y_simulation.get().color_vision;
                        format!("Color Vision: {} (Cycle)", cvd.label())
                    })
                    .disabled(not_screens)
                    .action({
                        let sim_sig = self.canvas.a11y_simulation.clone();
                        move || {
                            sim_sig.update(|s| {
                                let all = crate::a11y_audit::ColorVisionMode::ALL;
                                let idx =
                                    all.iter().position(|m| *m == s.color_vision).unwrap_or(0);
                                s.color_vision = all[(idx + 1) % all.len()];
                            });
                        }
                    })
                    .into(),
                    menu_separator(),
                    menu_item("Zoom In")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_IN))
                        .disabled(not_screens)
                        .action(move || c_in.zoom_in())
                        .into(),
                    menu_item("Zoom Out")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_OUT))
                        .disabled(not_screens)
                        .action(move || c_out.zoom_out())
                        .into(),
                    menu_separator(),
                    menu_item("Zoom to Fit")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_FIT))
                        .disabled(not_screens)
                        .action(move || c_fit.zoom_to_fit())
                        .into(),
                    menu_item("Zoom to Selection")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_ZOOM_SELECTION))
                        .disabled(not_screens || !has_selection)
                        .action(move || c_sel.zoom_to_selection())
                        .into(),
                    menu_separator(),
                    menu_item("Cycle Artboard Size Preset")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_CYCLE_ARTBOARD_PRESET))
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.cycle_preset()
                        })
                        .into(),
                    menu_item("Flip Artboard Orientation")
                        .shortcut_opt(actions.shortcut(keybindings::VIEW_FLIP_ARTBOARD_ORIENTATION))
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.flip_active_artboard_orientation()
                        })
                        .into(),
                    menu_item("Fit Artboard to Content")
                        .disabled(not_screens)
                        .action({
                            let c = self.canvas.clone();
                            move || c.fit_active_artboard_to_content()
                        })
                        .into(),
                ]
            }),
            menu_bar_item("Help", {
                let kbd = self.keyboard_directory.clone();
                let active_mode = self.mode.get();
                let guide_open = self.view_guide.is_open();
                let vg_toggle = self.view_guide.clone();
                let ws_mode_docs = self.clone();
                let ws_home_docs = self.clone();
                let toggle_label = if guide_open {
                    format!("Hide {} Guide", active_mode.label())
                } else {
                    format!("Show {} Guide", active_mode.label())
                };
                let mode_manual_label = format!("Open {} Manual\u{2026}", active_mode.label());
                vec![
                    menu_item(&toggle_label)
                        .shortcut_opt(actions.shortcut(keybindings::APP_VIEW_GUIDE))
                        .action(move || vg_toggle.toggle(active_mode))
                        .into(),
                    menu_item(&mode_manual_label)
                        .action(move || ws_mode_docs.open_manual_for(Some(active_mode)))
                        .into(),
                    menu_item("Builder Manual\u{2026}")
                        .action(move || ws_home_docs.open_manual_for(None))
                        .into(),
                    menu_separator(),
                    menu_item("Keyboard Shortcuts\u{2026}")
                        .shortcut_opt(actions.shortcut(keybindings::APP_KEYBOARD_DIRECTORY))
                        .action(move || kbd.open())
                        .into(),
                ]
            }),
        ])
        .build();

        #[cfg(feature = "profiler")]
        lumina_ui::record_build_phase("workspace:menu_bar", menu_start.elapsed());

        mb
    }

    /// Builds the full workspace view.
    ///
    /// Sub-panels are assembled in out-of-line helpers and pushed straight into
    /// the root `Vec<View>` so unoptimized debug builds do not hold every
    /// top-level panel's `View` local on the stack at once while building the
    /// canvas.
    pub fn toggle_preview(&self) {
        let active = self.active_screen.get_untracked();
        self.preview.toggle(Some(active));
    }

    /// Toggles the explanatory View Guide drawer for the currently active workspace mode.
    pub fn toggle_active_view_guide(&self) {
        let active = self.mode.get_untracked();
        self.view_guide.toggle(active);
    }

    /// Toggles on-canvas Design Lint badges and persists the preference.
    pub fn toggle_lint_badges(&self) {
        let next = !self.canvas.lint_badges_visible.get_untracked();
        self.canvas.lint_badges_visible.set(next);
        {
            let shared = self.prefs.shared_settings();
            let mut settings = shared.borrow_mut();
            settings.editor.lint_badges_visible = next;
            if let Err(e) = settings.save() {
                eprintln!("Failed to save preferences: {e}");
            }
        }
        self.prefs
            .settings_revision()
            .update(|r| *r = r.wrapping_add(1));
    }

    /// Opens the hosted Lumina Builder Manual (either the chapter for `mode` or
    /// the overview when `None`) in the user's browser, surfacing launch errors
    /// via a toast.
    pub fn open_manual_for(&self, mode: Option<WorkspaceMode>) {
        let res = match mode {
            Some(m) => crate::docs_links::open_mode_manual(m),
            None => crate::docs_links::open_manual_home(),
        };
        if let Err(err) = res {
            self.show_error_toast(&format!("Could not open manual: {err}"));
        }
    }

    pub fn build(&self) -> View {
        // When Live Preview is active, replace design chrome with the bounded
        // interactive preview stage and minimal HUD; exiting restores the exact
        // prior workspace mode, selection, and canvas pan/zoom.
        if self.preview.active.get() {
            return component("live_preview", {
                let preview = self.preview.clone();
                move || preview.build()
            });
        }

        let mut children = Vec::with_capacity(10);

        // ── Menu bar (reactive component so Edit/View enabled states stay live)
        children.push(component("menu_bar", {
            let ws = self.clone();
            move || ws.build_menu_bar()
        }));

        // ── Toolbar ──────────────────────────────────────────────────────
        children.push(component("toolbar", {
            let ws = self.clone();
            move || {
                // Track selection, project, and workspace mode so toolbar items
                // stay live across Screens and Materials modes.
                let _ = ws.canvas.selection.get();
                let _ = ws.project.get();
                let _ = ws.mode.get();
                ws.build_toolbar()
            }
        }));

        // Switch top-level workspace mode directly in the root build rather
        // than wrapping `build_main_area` in an outer `component(...)`, so the
        // per-pane components (`canvas`, `inspector`, `layers`, `palette`,
        // `materials_view`) are always registered as top-level installed
        // components after a mode toggle.
        let mode_body = match self.mode.get() {
            WorkspaceMode::Screens => self.build_main_area(),
            WorkspaceMode::Flow => {
                let actions = FlowActions {
                    edit_screen: {
                        let ws = self.clone();
                        Rc::new(move |idx: usize| {
                            ws.active_screen.set(idx);
                            ws.canvas.selection.update(|s| s.clear());
                            ws.switch_mode(WorkspaceMode::Screens);
                        })
                    },
                    jump_to_widget: {
                        let ws = self.clone();
                        Rc::new(move |idx: usize, node_id: String| {
                            ws.active_screen.set(idx);
                            ws.canvas.selection.update(|s| {
                                s.clear();
                                s.insert(node_id.clone());
                            });
                            ws.switch_mode(WorkspaceMode::Screens);
                        })
                    },
                    add_screen: {
                        let ws = self.clone();
                        Rc::new(move || ws.add_screen())
                    },
                    add_screen_at: {
                        let ws = self.clone();
                        Rc::new(move |pos: [f32; 2]| ws.add_screen_at(Some(pos)))
                    },
                    duplicate_screen: {
                        let ws = self.clone();
                        Rc::new(move |idx: usize| ws.duplicate_screen(idx))
                    },
                    delete_screen: {
                        let ws = self.clone();
                        Rc::new(move |idx: usize| ws.delete_screen(idx))
                    },
                    set_start_screen: {
                        let ws = self.clone();
                        Rc::new(move |idx: usize| ws.set_start_screen(idx))
                    },
                    preview_screen: {
                        let preview = self.preview.clone();
                        Rc::new(move |idx: usize| preview.open_at(Some(idx)))
                    },
                    preview_edge: {
                        let preview = self.preview.clone();
                        Rc::new(
                            move |src: usize, dst: usize, mode: NavMode, tr: NavTransitionKind| {
                                preview.open_edge_preview(src, dst, mode, tr);
                            },
                        )
                    },
                };
                component("flow_view", {
                    let fv = self.flow_view.clone();
                    move || fv.build(&actions)
                })
            }
            WorkspaceMode::Theme => component("theme_view", {
                let tv = self.theme_view.clone();
                move || tv.build()
            }),
            WorkspaceMode::Materials => component("materials_view", {
                let mv = self.materials_view.clone();
                move || mv.build()
            }),
            WorkspaceMode::Distribute => {
                let actions = crate::ship::DistributeActions {
                    #[cfg(not(target_arch = "wasm32"))]
                    remember_export_dir: {
                        let ws = self.clone();
                        Rc::new(move |dir: &str| {
                            let slug = crate::export::crate_slug(
                                &ws.project.get_untracked().metadata.name,
                            );
                            let lumina_path =
                                std::path::Path::new(dir).join(format!("{slug}.{FILE_EXTENSION}"));
                            // Co-locate `<slug>.lumina` when shipping an unsaved
                            // project into a folder that doesn't already have one.
                            let save_in_dir = !lumina_path.exists();
                            ws.complete_export(dir, save_in_dir);
                        })
                    },
                    #[cfg(not(target_arch = "wasm32"))]
                    resolve_export_dir: {
                        let ws = self.clone();
                        Rc::new(move || ws.resolve_export_directory_string())
                    },
                    #[cfg(not(target_arch = "wasm32"))]
                    project_dir: {
                        let file = self.file.clone();
                        Rc::new(move || {
                            file.borrow()
                                .path
                                .as_deref()
                                .and_then(|p| p.parent())
                                .map(|p| p.to_path_buf())
                        })
                    },
                    #[cfg(target_arch = "wasm32")]
                    open_export: {
                        let ws = self.clone();
                        Rc::new(move || ws.open_export())
                    },
                };
                component("distribute_view", {
                    let dv = self.distribute_view.clone();
                    move || dv.build(&actions)
                })
            }
        };

        let lint_drawer = component("lint_panel", {
            let lp = self.lint_panel.clone();
            move || lp.build()
        });
        let lint_open = self.lint_panel.open.get();
        children.push(
            split_view(mode_body, lint_drawer)
                .vertical()
                .second_size(&self.lint_panel.drawer_height)
                .second_collapsed(!lint_open)
                .min_first(220.0)
                .min_second(130.0)
                .max_second(420.0)
                .build()
                .with_style(|s| s.width_percent(100.0).flex_grow(1.0).min_height(0.0)),
        );

        // ── Status bar ──────────────────────────────────────────────────
        children.push(component("status_bar", {
            let ws = self.clone();
            move || {
                #[cfg(feature = "profiler")]
                let start = Instant::now();
                let v = ws.build_status_bar();
                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("workspace:status_bar", start.elapsed());
                v
            }
        }));

        // Search palette floats above the canvas when Cmd+F is active.
        children.push(component("search", {
            let ws = self.clone();
            move || ws.build_search_palette()
        }));

        // Preferences modal (headless — controlled by signal)
        children.push(self.prefs.build());

        // Welcome modal (visible on launch, dismissed on action)
        children.push(self.build_welcome_modal());

        // Crash recovery modal (shown on launch if crashed drafts exist, or
        // opened via File > Recover Unsaved Work…)
        children.push(self.build_recovery_modal());

        // Version history modal (hidden until opened from File menu)
        #[cfg(not(target_arch = "wasm32"))]
        children.push(self.build_version_history_modal());
        #[cfg(target_arch = "wasm32")]
        children.push(View::new());

        // Keyboard shortcut directory modal
        children.push(self.build_keyboard_directory_modal());

        // Export to Rust modal
        children.push(self.build_export_modal());

        // Accessibility Audit Report modal (§4.4)
        children.push(crate::a11y_report_dialog::build_a11y_report_dialog(
            &self.a11y_report_dialog,
            &self.project,
            &self.active_screen,
            &self.canvas.last_design_bounds,
            &self.canvas.layout_bounds_revision,
            &self.toasts,
            Some(Rc::new({
                let ws = self.clone();
                move |screen_idx, node_id| {
                    ws.switch_mode(WorkspaceMode::Screens);
                    ws.active_screen.set(screen_idx);
                    let mut set = std::collections::HashSet::new();
                    set.insert(node_id.to_string());
                    ws.canvas.selection.set(set);
                    ws.canvas.zoom_to_selection();
                }
            })),
        ));

        // Broken asset re-link modal (§2.3)
        children.push(component("relink_asset_modal", {
            let sidebar = self.asset_sidebar.clone();
            move || sidebar.build_relink_modal()
        }));

        // Root container fills the entire window
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .height_percent(100.0)
                    .column()
                    .gap(Space::Px(0.0)),
            )
            .children(children)
            .toasts(&self.toasts)
    }

    #[inline(never)]
    fn build_left_sidebar(&self) -> View {
        let mut sidebar_children = Vec::with_capacity(4);
        sidebar_children.push(component("screen_list", {
            let ws = self.clone();
            move || {
                #[cfg(feature = "profiler")]
                let start = Instant::now();
                let v = ws.build_screen_list();
                #[cfg(feature = "profiler")]
                lumina_ui::record_build_phase("workspace:screen_list", start.elapsed());
                v
            }
        }));
        sidebar_children.push(divider().build());
        sidebar_children.push(component("layers", {
            let tree_panel = self.tree_panel.clone();
            move || tree_panel.build()
        }));
        sidebar_children.push(self.build_left_bottom_panel());
        vstack(sidebar_children)
            .gap(Space::Px(0.0))
            .build()
            .with_style(|mut s| {
                s.width = lumina::Dimension::Percent(100.0);
                s.height = lumina::Dimension::Percent(100.0);
                s
            })
    }

    #[inline(never)]
    fn build_left_bottom_panel(&self) -> View {
        // Switch the active lower-sidebar tab directly in the root build
        // (matching `self.mode.get()` in `build`) so any child `component(...)`
        // inside a tab — notably `list_view`'s `virtual_list` component in the
        // Icons tab — is registered at root-build time and marked installed by
        // `sync_components`.
        let active_tab = self.left_bottom_tab.get();

        let tab_bar = component("left_bottom_tabs", {
            let ws = self.clone();
            move || ws.build_left_bottom_tabs()
        });

        let body = match active_tab {
            LeftBottomTab::Widgets => component("palette_widgets", {
                let palette = self.palette.clone();
                move || palette.build()
            }),
            LeftBottomTab::Icons => self.icon_browser.build(),
            LeftBottomTab::Assets => component("asset_sidebar", {
                let asset_sidebar = self.asset_sidebar.clone();
                move || asset_sidebar.build()
            }),
        };

        vstack(vec![divider().build(), tab_bar, divider().build(), body])
            .gap(Space::Px(0.0))
            .build()
            .key("palette")
            .with_style(|s| {
                s.width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .overflow(lumina::Overflow::Hidden)
            })
    }

    #[inline(never)]
    fn build_left_bottom_tabs(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let caption = theme.text_style(TextTier::Caption);
        let active_tab = self.left_bottom_tab.get();

        // Track project + asset revision so the broken-asset count indicator stays live.
        let proj = self.project.get();
        let _ = self.assets_revision.get();
        let broken_count = {
            #[cfg(not(target_arch = "wasm32"))]
            let dir = self
                .file
                .borrow()
                .path
                .as_deref()
                .and_then(|p| p.parent())
                .map(|p| p.to_path_buf());
            let mut store = self.assets.borrow_mut();
            #[cfg(not(target_arch = "wasm32"))]
            let report = crate::assets::scan_project_assets(&proj, &mut store, dir.as_deref());
            #[cfg(target_arch = "wasm32")]
            let report = crate::assets::scan_project_assets(&proj, &mut store);
            report.broken_image_count()
        };

        let make_tab = |tab: LeftBottomTab, text: String, warn: bool| -> View {
            let is_active = active_tab == tab;
            let sig = self.left_bottom_tab.clone();
            let text_col = if is_active {
                tc.text
            } else if warn {
                tc.error
            } else {
                tc.text_secondary
            };
            let bg = if is_active {
                tc.primary.with_alpha(0.14)
            } else {
                lumina::Color::TRANSPARENT
            };
            let key = match tab {
                LeftBottomTab::Widgets => "left-bottom-tab-widgets",
                LeftBottomTab::Icons => "left-bottom-tab-icons",
                LeftBottomTab::Assets => "left-bottom-tab-assets",
            };
            View::new()
                .key(key)
                .role(Role::Tab)
                .label(&text)
                .style(
                    Style::new()
                        .flex_grow(1.0)
                        .min_width(0.0)
                        .padding_vh(Space::Px(5.0), Space::Px(4.0))
                        .background(bg)
                        .corner_radius(Radius::Sm)
                        .justify(lumina::JustifyContent::Center)
                        .align(AlignItems::Center)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    bg
                } else {
                    tc.hover_overlay
                }))
                .child(
                    label(&text)
                        .typography(caption)
                        .color(text_col)
                        .truncate()
                        .build()
                        .with_style(|s| s.pointer_events(false)),
                )
                .on_click(move || sig.set(tab))
        };

        let assets_label = if broken_count > 0 {
            format!("Assets ({broken_count}!)")
        } else {
            "Assets".to_string()
        };

        lumina_ui::layout::hstack(vec![
            make_tab(LeftBottomTab::Widgets, "Widgets".to_string(), false),
            make_tab(LeftBottomTab::Icons, "Icons".to_string(), false),
            make_tab(LeftBottomTab::Assets, assets_label, broken_count > 0),
        ])
        .gap(Space::Px(2.0))
        .align(AlignItems::Center)
        .build()
        .with_style(|s| {
            s.width_percent(100.0)
                .flex_shrink(0.0)
                .padding_vh(Space::Px(4.0), Space::Px(6.0))
                .background(tc.surface)
        })
    }

    #[inline(never)]
    fn build_main_area(&self) -> View {
        let left_sidebar = self.build_left_sidebar();
        let canvas_view = component("canvas", {
            let canvas = self.canvas.clone();
            move || {
                // Track selection so the canvas rebuilds with updated
                // highlights when nodes are selected from the tree panel.
                // render_node reads selection via get_untracked, so without
                // this explicit read the canvas Effect wouldn't subscribe.
                let _ = canvas.selection.get();
                canvas.build_active()
            }
        });
        let inspector_panel = component("inspector", {
            let inspector = self.inspector.clone();
            move || inspector.build()
        });

        let inner_split = split_view(canvas_view, inspector_panel)
            .ratio(&self.inner_ratio)
            .min_first(200.0)
            .min_second(220.0)
            .max_second(380.0)
            .build();

        let outer_split = split_view(left_sidebar, inner_split)
            .ratio(&self.outer_ratio)
            .min_first(180.0)
            .max_first(360.0)
            .min_second(400.0)
            .build();

        // Main area fills all remaining vertical space
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .flex_grow(1.0)
                    .min_height(0.0),
            )
            .child(outer_split)
    }

    /// Builds the toolbar: tool-mode toggles + zoom controls.
    fn build_toolbar(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let active_mode = self.canvas.tool_mode.get();
        let widget_icons = WidgetIcons::current();
        let toolbar_icons = ToolbarIcons::builtin();

        // Active tool highlight color.
        let active_bg = tc.primary.with_alpha(0.15);
        let focus = theme.focus_ring();
        let icon_size = theme.toolbar().icon_size;
        let btn_size = theme.toolbar().height - 8.0;
        let btn_radius = theme.toolbar().item_radius;

        // ── Tool-mode toggle buttons (custom views for active state) ────
        let tool_btn = |source: IconSource,
                        lbl: &str,
                        tip: &str,
                        is_active: bool,
                        mode: ToolMode|
         -> ToolbarItem {
            let color = tc.text;
            let icon_view = icon(source).size(icon_size).color(color).build();

            let bg = if is_active {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };

            let btn = View::new()
                .style(
                    Style::new()
                        .width(btn_size)
                        .height(btn_size)
                        .center()
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_active {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .child(icon_view)
                .role(Role::Button)
                .label(lbl)
                .on_click({
                    let tool_mode = self.canvas.tool_mode.clone();
                    move || tool_mode.set(mode)
                });

            let wrapped = Tooltip::new(tip)
                .key(format!("tb-{lbl}"))
                .trigger(btn)
                .placement(OverlayAlignment::Bottom)
                .build();

            ToolbarItem::custom(wrapped)
        };

        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();

        let cursor_source = toolbar_icons.cursor;
        let hand_source = toolbar_icons.hand;

        let select_tip = keybindings::tooltip_with_shortcut(
            "Selection tool",
            actions,
            keybindings::TOOLS_SELECT,
        );
        let hand_tip =
            keybindings::tooltip_with_shortcut("Hand tool", actions, keybindings::TOOLS_HAND);

        let select_btn = tool_btn(
            cursor_source,
            "Selection tool",
            &select_tip,
            active_mode == ToolMode::Select,
            ToolMode::Select,
        );
        let pan_btn = tool_btn(
            hand_source,
            "Hand tool",
            &hand_tip,
            active_mode == ToolMode::Pan,
            ToolMode::Pan,
        );

        let active_ws_mode = self.mode.get();
        let mode_pill = |lbl: &str, tip: &str, target: WorkspaceMode| -> View {
            let is_on = active_ws_mode == target;
            let bg = if is_on {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };
            let fg = if is_on { tc.text } else { tc.text_secondary };
            let ws_switch = self.clone();
            let slug = target.label().to_lowercase();
            let pill = View::new()
                .key(format!("tb-mode-{slug}"))
                .style(
                    Style::new()
                        .height(btn_size)
                        .padding_edges(Space::Px(0.0), Space::Sm, Space::Px(0.0), Space::Sm)
                        .center()
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if is_on {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .child(
                    label(lbl)
                        .typography(theme.text_style(TextTier::Caption))
                        .color(fg)
                        .weight(if is_on {
                            lumina::FontWeight::SemiBold
                        } else {
                            lumina::FontWeight::Normal
                        })
                        .build(),
                )
                .role(Role::Button)
                .label(format!("{lbl} workspace"))
                .on_click(move || ws_switch.switch_mode(target));
            Tooltip::new(tip)
                .key(format!("tb-mode-tip-{slug}"))
                .trigger(pill)
                .placement(OverlayAlignment::Bottom)
                .build()
        };

        let mode_switcher = ToolbarItem::custom(
            lumina_ui::layout::hstack([
                mode_pill(
                    "Screens",
                    "Visual canvas, layers, and inspector",
                    WorkspaceMode::Screens,
                ),
                mode_pill(
                    "Flow",
                    "Screen navigation graph and transitions",
                    WorkspaceMode::Flow,
                ),
                mode_pill(
                    "Theme",
                    "Colors, typography, and contrast audit",
                    WorkspaceMode::Theme,
                ),
                mode_pill(
                    "Materials",
                    "Reusable surfaces, borders, and elevation",
                    WorkspaceMode::Materials,
                ),
                mode_pill(
                    "Distribute",
                    "Package and export standalone builds",
                    WorkspaceMode::Distribute,
                ),
            ])
            .gap(Space::Px(2.0))
            .align(AlignItems::Center)
            .build(),
        );

        let guide_btn = ToolbarItem::custom(crate::view_guide::build_guide_toolbar_button(
            &self.view_guide,
            self.mode.clone(),
            crate::view_guide::GuideButtonStyle {
                height: btn_size,
                radius: btn_radius,
                active_bg,
            },
            crate::view_guide::GuideActions {
                switch_mode: {
                    let ws_switch = self.clone();
                    Rc::new(move |next| ws_switch.switch_mode(next))
                },
                open_shortcuts: {
                    let kbd = self.keyboard_directory.clone();
                    Rc::new(move || kbd.open())
                },
                open_docs: {
                    let ws_docs = self.clone();
                    Rc::new(move |mode| ws_docs.open_manual_for(Some(mode)))
                },
            },
        ));

        let preview_tip = keybindings::tooltip_with_shortcut(
            "Toggle live preview",
            actions,
            keybindings::CANVAS_PREVIEW,
        );
        let preview_btn = ToolbarItem::custom(
            Tooltip::new(&preview_tip)
                .key("tb-preview")
                .trigger(
                    widgets::button("\u{25B6} Preview")
                        .variant(widgets::ButtonVariant::Secondary)
                        .size(widgets::ControlSize::Small)
                        .build()
                        .on_click({
                            let ws = self.clone();
                            move || ws.toggle_preview()
                        }),
                )
                .placement(OverlayAlignment::Bottom)
                .build(),
        );

        if active_ws_mode != WorkspaceMode::Screens {
            return toolbar(vec![
                mode_switcher,
                ToolbarItem::Spacer,
                guide_btn,
                ToolbarItem::Separator,
                preview_btn,
            ])
            .build();
        }

        // ── Zoom controls ───────────────────────────────────────────────
        let mut items = vec![
            mode_switcher,
            ToolbarItem::Separator,
            select_btn,
            pan_btn,
            ToolbarItem::Separator,
        ];

        if let Some(wi) = widget_icons {
            items.push(
                ToolbarItem::icon(wi.zoom_in, "Zoom in", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_in()
                })
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom in",
                    actions,
                    keybindings::VIEW_ZOOM_IN,
                )),
            );
            items.push(
                ToolbarItem::icon(wi.zoom_out, "Zoom out", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_out()
                })
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom out",
                    actions,
                    keybindings::VIEW_ZOOM_OUT,
                )),
            );
            items.push(
                ToolbarItem::icon(wi.fullscreen, "Zoom to fit", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_fit()
                })
                .with_tooltip(keybindings::tooltip_with_shortcut(
                    "Zoom to fit",
                    actions,
                    keybindings::VIEW_ZOOM_FIT,
                )),
            );
            let has_selection = !self.canvas.selection.get().is_empty();
            let zoom_sel_tip = keybindings::tooltip_with_shortcut(
                "Zoom to selection",
                actions,
                keybindings::VIEW_ZOOM_SELECTION,
            );
            items.push(if has_selection {
                ToolbarItem::icon(wi.fullscreen_exit, "Zoom to selection", {
                    let canvas = self.canvas.clone();
                    move || canvas.zoom_to_selection()
                })
                .with_tooltip(zoom_sel_tip)
            } else {
                ToolbarItem::icon_disabled(wi.fullscreen_exit, "Zoom to selection")
                    .with_tooltip(zoom_sel_tip)
            });
        }

        // ── Alignment & distribution (contextual when selection is alignable) ──
        if self.canvas.can_align() {
            let ti = toolbar_icons;

            items.push(ToolbarItem::Separator);

            let align_btn =
                |source: IconSource, lbl: &str, tip: &str, action: AlignAction| -> ToolbarItem {
                    ToolbarItem::icon(source, lbl, {
                        let canvas = self.canvas.clone();
                        move || canvas.align_selected(action)
                    })
                    .with_tooltip(tip)
                };

            items.push(align_btn(
                ti.align_left,
                "Align left",
                &keybindings::tooltip_with_shortcut("Align left", actions, keybindings::ALIGN_LEFT),
                AlignAction::Left,
            ));
            items.push(align_btn(
                ti.align_center_h,
                "Align center horizontal",
                &keybindings::tooltip_with_shortcut(
                    "Align center",
                    actions,
                    keybindings::ALIGN_CENTER_H,
                ),
                AlignAction::CenterH,
            ));
            items.push(align_btn(
                ti.align_right,
                "Align right",
                &keybindings::tooltip_with_shortcut(
                    "Align right",
                    actions,
                    keybindings::ALIGN_RIGHT,
                ),
                AlignAction::Right,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                ti.align_top,
                "Align top",
                &keybindings::tooltip_with_shortcut("Align top", actions, keybindings::ALIGN_TOP),
                AlignAction::Top,
            ));
            items.push(align_btn(
                ti.align_center_v,
                "Align center vertical",
                &keybindings::tooltip_with_shortcut(
                    "Align middle",
                    actions,
                    keybindings::ALIGN_CENTER_V,
                ),
                AlignAction::CenterV,
            ));
            items.push(align_btn(
                ti.align_bottom,
                "Align bottom",
                &keybindings::tooltip_with_shortcut(
                    "Align bottom",
                    actions,
                    keybindings::ALIGN_BOTTOM,
                ),
                AlignAction::Bottom,
            ));

            items.push(ToolbarItem::Separator);

            items.push(align_btn(
                ti.distribute_h,
                "Distribute horizontal",
                "Distribute horizontally",
                AlignAction::DistributeH,
            ));
            items.push(align_btn(
                ti.distribute_v,
                "Distribute vertical",
                "Distribute vertically",
                AlignAction::DistributeV,
            ));
        }

        let focus_on = self.canvas.focus_overlay.get();
        let focus_tip = keybindings::tooltip_with_shortcut(
            "Keyboard navigation overlay",
            actions,
            keybindings::VIEW_FOCUS_OVERLAY,
        );
        let focus_overlay_btn = {
            let color = if focus_on { tc.primary } else { tc.text };
            let bg = if focus_on {
                active_bg
            } else {
                lumina::Color::TRANSPARENT
            };
            let icon_view = icon(crate::icons::FOCUS_ORDER_ICON)
                .size(icon_size)
                .color(color)
                .build();
            let canvas = self.canvas.clone();
            let btn = View::new()
                .key("tb-focus-overlay-btn")
                .style(
                    Style::new()
                        .width(btn_size)
                        .height(btn_size)
                        .center()
                        .corner_radius(Radius::Px(btn_radius))
                        .background(bg)
                        .cursor(CursorStyle::Pointer),
                )
                .hover_style(StyleOverride::new().background(if focus_on {
                    active_bg
                } else {
                    tc.hover_overlay
                }))
                .focused_style(
                    StyleOverride::new()
                        .outline(focus.width, tc.focus_ring)
                        .outline_offset(focus.offset),
                )
                .child(icon_view)
                .role(Role::Button)
                .label("Keyboard navigation overlay")
                .a11y_checked(focus_on)
                .on_click(move || canvas.toggle_focus_overlay());
            ToolbarItem::custom(
                Tooltip::new(&focus_tip)
                    .key("tb-focus-overlay")
                    .trigger(btn)
                    .placement(OverlayAlignment::Bottom)
                    .build(),
            )
        };

        items.push(ToolbarItem::Spacer);
        items.push(focus_overlay_btn);
        items.push(ToolbarItem::Separator);
        items.push(guide_btn);
        items.push(ToolbarItem::Separator);
        items.push(preview_btn);

        toolbar(items).build()
    }

    /// Builds the status bar: file state, selection count, screen name,
    /// zoom level, and the app theme picker.
    fn build_status_bar(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let small = theme.text_style(TextTier::Caption);

        let zoom_pct = (self.canvas.zoom.get() * 100.0) as u32;
        let sel_count = self.canvas.selection.get().len();
        let proj = self.project.get();
        let screen_name = proj
            .screens
            .get(self.active_screen.get())
            .map(|s| s.name.as_str())
            .unwrap_or("\u{2014}");
        let sel_text = if sel_count > 0 {
            format!("{sel_count} selected")
        } else {
            "No selection".to_string()
        };
        // File indicator: leading "• " marks unsaved changes (matches the
        // standard TextEdit / Xcode / VS Code dirty-document convention).
        // Reading both signals here (via is_dirty) keeps the status bar in
        // lockstep with file_revision and project changes.
        let dirty = self.is_dirty();
        let file_label = self.file.borrow().display_name(&proj);
        let file_text = if dirty {
            format!("\u{2022} {file_label}")
        } else {
            file_label
        };

        // App theme picker (select in status bar right section).
        // Signal lives on Workspace so the select's open/closed state survives rebuilds.
        let custom_label = proj
            .custom_theme
            .as_ref()
            .map(|ct| format!("Custom: {}", ct.name));
        let has_custom = custom_label.is_some();
        let mut theme_names: Vec<&str> = AppTheme::ALL.iter().map(|t| t.name()).collect();
        if let Some(ref lbl) = custom_label {
            theme_names.push(lbl.as_str());
        }
        let theme_select = widgets::select(&theme_names, &self.app_theme_idx, &self.app_theme_open)
            .in_status_bar()
            .on_change({
                let project = self.project.clone();
                let idx_sig = self.app_theme_idx.clone();
                let undo = self.undo.clone();
                let toasts = self.toasts.clone();
                move |idx: usize, _label: &str| {
                    idx_sig.set(Some(idx));
                    edit::commit(&project, &undo, &toasts, |p| {
                        p.app_theme = AppTheme::from_picker_index(idx, has_custom);
                    });
                }
            })
            .build();

        let actions = &self.keyboard_directory.actions;
        let _ = actions.revision().get();
        let zoom_tip =
            keybindings::tooltip_with_shortcut("Zoom to fit", actions, keybindings::VIEW_ZOOM_FIT);
        let zoom_readout = Tooltip::new(&zoom_tip)
            .key("sb-zoom-tip")
            .trigger(
                label(format!("{zoom_pct}%"))
                    .typography(small)
                    .color(tc.text_secondary)
                    .build()
                    .with_style(|s| {
                        s.padding_vh(Space::Px(1.0), Space::Px(4.0))
                            .corner_radius(Radius::Px(3.0))
                            .cursor(CursorStyle::Pointer)
                    })
                    .hover_style(StyleOverride::new().background(tc.hover_overlay))
                    .role(Role::Button)
                    .label(format!("Zoom {zoom_pct}% — click to fit"))
                    .on_click({
                        let canvas = self.canvas.clone();
                        move || canvas.zoom_to_fit()
                    }),
            )
            .placement(OverlayAlignment::Top)
            .build();

        // File label uses primary color when dirty so the bullet glyph reads
        // as a state indicator, not just punctuation.
        let file_color = if dirty { tc.primary } else { tc.text_secondary };

        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut center_items = vec![label(screen_name).typography(small).build()];

        #[cfg(not(target_arch = "wasm32"))]
        {
            match self.build_runner.state.get() {
                crate::ship::BuildState::Running { stage, .. } => {
                    let ws_open = self.clone();
                    let status_pill = label(format!("Building: {stage}\u{2026}"))
                        .typography(small)
                        .color(tc.primary)
                        .weight(lumina::FontWeight::SemiBold)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(tc.primary.with_alpha(0.12))
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.primary.with_alpha(0.20)))
                        .role(Role::Button)
                        .label("Open Distribute build progress")
                        .on_click(move || ws_open.switch_mode(WorkspaceMode::Distribute));

                    let runner_cancel = self.build_runner.clone();
                    let cancel_pill = label("Cancel")
                        .typography(small)
                        .color(tc.error)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .background(tc.error.with_alpha(0.12))
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.error.with_alpha(0.20)))
                        .role(Role::Button)
                        .label("Cancel active build")
                        .on_click(move || runner_cancel.cancel());

                    center_items.push(
                        lumina_ui::layout::hstack([status_pill, cancel_pill])
                            .gap(Space::Px(4.0))
                            .align(AlignItems::Center)
                            .build(),
                    );
                }
                crate::ship::BuildState::Cancelling { .. } => {
                    center_items.push(
                        label("Cancelling build\u{2026}")
                            .typography(small)
                            .color(tc.warning)
                            .build(),
                    );
                }
                _ => {}
            }
        }

        let mut right_items: Vec<View> = Vec::new();
        {
            let sim = self.canvas.a11y_simulation.get();
            if sim.is_canvas_simulation_active() {
                let sim_sig = self.canvas.a11y_simulation.clone();
                let summary = sim.active_summary();
                right_items.push(
                    Tooltip::new("Canvas accessibility simulation active — click to reset")
                        .key("sb-a11y-sim-tip")
                        .trigger(
                            label(format!("A11y Sim: {summary} \u{00D7}"))
                                .typography(small)
                                .color(tc.primary)
                                .weight(lumina::FontWeight::SemiBold)
                                .build()
                                .key("sb-a11y-sim-pill")
                                .with_style(|s| {
                                    s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                        .background(tc.primary.with_alpha(0.16))
                                        .corner_radius(Radius::Px(4.0))
                                        .cursor(CursorStyle::Pointer)
                                })
                                .hover_style(
                                    StyleOverride::new().background(tc.primary.with_alpha(0.24)),
                                )
                                .on_click(move || {
                                    sim_sig
                                        .set(crate::a11y_audit::AccessibilitySimulation::default());
                                }),
                        )
                        .build(),
                );
            }
        }
        {
            let lint_report = self.lint_panel.evaluate_live();
            let errs = lint_report.error_count();
            let warns = lint_report.warning_count();
            let infos = lint_report.info_count();
            let lint_open = self.lint_panel.open.get();
            let (pill_text, pill_color, pill_bg) = if errs > 0 {
                (
                    if warns > 0 {
                        format!("\u{2715} {errs} \u{00B7} \u{26A0} {warns}")
                    } else {
                        format!("\u{2715} {errs} lint")
                    },
                    tc.error,
                    tc.error.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if warns > 0 {
                (
                    format!("\u{26A0} {warns} lint"),
                    tc.warning,
                    tc.warning.with_alpha(if lint_open { 0.24 } else { 0.14 }),
                )
            } else if infos > 0 {
                (
                    format!("Lint \u{00B7} {infos}"),
                    tc.text_secondary,
                    if lint_open {
                        tc.primary.with_alpha(0.16)
                    } else {
                        lumina::Color::TRANSPARENT
                    },
                )
            } else {
                (
                    "\u{2713} Lint".to_string(),
                    tc.success,
                    if lint_open {
                        tc.success.with_alpha(0.18)
                    } else {
                        lumina::Color::TRANSPARENT
                    },
                )
            };
            let lint_tip = keybindings::tooltip_with_shortcut(
                "Toggle Design Lint panel",
                &self.keyboard_directory.actions,
                keybindings::VIEW_DESIGN_LINT,
            );
            let lp_toggle = self.lint_panel.clone();
            right_items.push(
                Tooltip::new(&lint_tip)
                    .key("sb-lint-tip")
                    .trigger(
                        label(&pill_text)
                            .typography(small)
                            .color(pill_color)
                            .weight(if errs > 0 || warns > 0 {
                                lumina::FontWeight::SemiBold
                            } else {
                                lumina::FontWeight::Normal
                            })
                            .build()
                            .key("sb-lint-pill")
                            .with_style(|s| {
                                s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                    .background(pill_bg)
                                    .corner_radius(Radius::Px(4.0))
                                    .cursor(CursorStyle::Pointer)
                            })
                            .hover_style(StyleOverride::new().background(if errs > 0 {
                                tc.error.with_alpha(0.24)
                            } else if warns > 0 {
                                tc.warning.with_alpha(0.24)
                            } else {
                                tc.hover_overlay
                            }))
                            .role(Role::Button)
                            .label("Toggle Design Lint panel")
                            .on_click(move || lp_toggle.toggle()),
                    )
                    .placement(OverlayAlignment::Top)
                    .build(),
            );
        }
        // Appearance mode badge + Design canvas Light/Dark preview toggle.
        let appearance_pill = if proj.is_adaptive() {
            let pole = self.theme_view.active_pole.get();
            let is_dark = pole == crate::theme_editor::ThemePole::Dark;
            let pill_text = if is_dark {
                "Follow OS: Dark"
            } else {
                "Follow OS: Light"
            };
            let next_pole = if is_dark {
                crate::theme_editor::ThemePole::Light
            } else {
                crate::theme_editor::ThemePole::Dark
            };
            let tip_text = if is_dark {
                "Preview Light mode on canvas"
            } else {
                "Preview Dark mode on canvas"
            };
            let pole_sig = self.theme_view.active_pole.clone();
            Tooltip::new(tip_text)
                .key("sb-appearance-tip")
                .trigger(
                    label(pill_text)
                        .typography(small)
                        .color(tc.primary)
                        .weight(lumina::FontWeight::Medium)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(tc.primary.with_alpha(0.12))
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.primary.with_alpha(0.20)))
                        .role(Role::Button)
                        .label(tip_text)
                        .on_click(move || pole_sig.set(next_pole)),
                )
                .placement(OverlayAlignment::Top)
                .build()
        } else {
            let pill_text = match proj.active_color_scheme() {
                lumina::ColorScheme::Dark => "Dark only",
                lumina::ColorScheme::Light => "Light only",
            };
            let ws_theme = self.clone();
            Tooltip::new("Open Theme workspace to configure app appearance")
                .key("sb-appearance-tip")
                .trigger(
                    label(pill_text)
                        .typography(small)
                        .color(tc.text_secondary)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(6.0))
                                .background(tc.surface_elevated)
                                .border(0.75, tc.border)
                                .corner_radius(Radius::Px(4.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.hover_overlay))
                        .role(Role::Button)
                        .label("Open Theme workspace to configure app appearance")
                        .on_click(move || ws_theme.switch_mode(WorkspaceMode::Theme)),
                )
                .placement(OverlayAlignment::Top)
                .build()
        };
        let active_screen_idx = self.active_screen.get();
        let artboards = proj.effective_artboards(active_screen_idx);
        let active_ab_idx = self
            .canvas
            .active_artboard
            .get()
            .min(artboards.len().saturating_sub(1));
        if let Some(ab) = artboards.get(active_ab_idx) {
            let cls = proj.breakpoints.classify(ab.width);
            let ab_text = if artboards.len() > 1 {
                format!(
                    "{} \u{00B7} {}\u{00D7}{} \u{00B7} {} ({}/{})",
                    ab.name,
                    ab.width.round() as i32,
                    ab.height.round() as i32,
                    cls.label(),
                    active_ab_idx + 1,
                    artboards.len()
                )
            } else {
                format!(
                    "{}\u{00D7}{} \u{00B7} {}",
                    ab.width.round() as i32,
                    ab.height.round() as i32,
                    cls.label()
                )
            };
            let ab_tip = keybindings::tooltip_with_shortcut(
                "Cycle artboard size preset",
                actions,
                keybindings::VIEW_CYCLE_ARTBOARD_PRESET,
            );
            let ab_readout = Tooltip::new(&ab_tip)
                .key("sb-artboard-tip")
                .trigger(
                    label(ab_text)
                        .typography(small)
                        .color(tc.text_secondary)
                        .build()
                        .with_style(|s| {
                            s.padding_vh(Space::Px(1.0), Space::Px(5.0))
                                .corner_radius(Radius::Px(3.0))
                                .cursor(CursorStyle::Pointer)
                        })
                        .hover_style(StyleOverride::new().background(tc.hover_overlay))
                        .role(Role::Button)
                        .label("Artboard dimensions and size class — click to cycle size preset")
                        .on_click({
                            let canvas = self.canvas.clone();
                            move || canvas.cycle_preset()
                        }),
                )
                .placement(OverlayAlignment::Top)
                .build();
            right_items.push(ab_readout);
        }
        right_items.push(appearance_pill);
        right_items.push(theme_select);
        right_items.push(zoom_readout);

        let mut left_items = vec![
            label(&file_text)
                .typography(small)
                .color(file_color)
                .build(),
        ];
        if dirty && self.autosave_saved_at.get().is_some() {
            left_items.push(
                label("Draft saved")
                    .typography(small)
                    .color(tc.text_tertiary)
                    .build(),
            );
        }
        left_items.push(label(&sel_text).typography(small).build());

        status_bar()
            .left(left_items)
            .center(center_items)
            .right(right_items)
            .build()
    }

    /// Builds the screen list panel — header, draggable rows with inline
    /// rename + context menu, and an Add Screen button.
    ///
    /// Each row is both draggable (`ScreenDragPayload` carrying the source
    /// index) and a drop_zone that accepts the same payload. Dropping on
    /// a row inserts the dragged screen at that index. Right-click opens
    /// a single shared ContextMenuRegistration registered on the outer
    /// panel; menu actions dispatch to [`Workspace::rename_screen`] and
    /// friends so they share one undo history with canvas edits.
    fn build_screen_list(&self) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let proj = self.project.get();
        let active_idx = self.active_screen.get();
        let screen_count = proj.screens.len();
        let rename_target = self.screen_rename_target.get();

        let header = label("Screens")
            .typography(theme.text_style(TextTier::Subheading))
            .color(tc.text)
            .build()
            .with_style(|s| {
                s.flex_shrink(0.0).padding_edges(
                    Space::Md,
                    Space::Px(12.0),
                    Space::Sm,
                    Space::Px(12.0),
                )
            })
            .role(Role::Heading { level: 2 });

        let mut items: Vec<View> = Vec::new();

        for (i, screen) in proj.screens.iter().enumerate() {
            items.push(self.build_screen_row(i, screen, active_idx == i, rename_target == Some(i)));
        }

        // Add screen & overlay screen buttons
        items.push(
            lumina_ui::layout::hstack(vec![
                widgets::button("+ Screen")
                    .variant(widgets::ButtonVariant::Ghost)
                    .size(widgets::ControlSize::Small)
                    .build()
                    .on_click_event({
                        let ws = self.clone();
                        move |_| {
                            ws.add_screen();
                            EventResult::Consume
                        }
                    })
                    .with_style(|s| s.flex_grow(1.0)),
                widgets::button("+ Overlay")
                    .variant(widgets::ButtonVariant::Ghost)
                    .size(widgets::ControlSize::Small)
                    .build()
                    .key("add-overlay-screen-btn")
                    .on_click_event({
                        let ws = self.clone();
                        move |_| {
                            ws.add_overlay_screen(crate::description::ScreenPresentation::modal());
                            EventResult::Consume
                        }
                    })
                    .with_style(|s| s.flex_grow(1.0)),
            ])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
        );

        let content = vstack(items)
            .gap(Space::Sm)
            .build()
            .with_style(|s| {
                s.width_percent(100.0).padding_edges(
                    Space::Xs,
                    Space::Sm,
                    Space::Md,
                    Space::Px(12.0),
                )
            })
            .role(Role::List)
            .label("Screens");
        let scrollable = scroll_view(content)
            .controller(&self.screen_list_scroll)
            .build()
            .on_key_down({
                let active = self.active_screen.clone();
                let selection = self.canvas.selection.clone();
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    let current = active.get();
                    match key {
                        Key::Down => {
                            if current + 1 < screen_count {
                                active.set(current + 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        Key::Up => {
                            if current > 0 {
                                active.set(current - 1);
                                selection.update(|s| s.clear());
                            }
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            });

        let ctx_registration = self.build_screen_context_menu_registration();

        let screen_panel_h = (48.0 + (screen_count.clamp(1, 4) as f32) * 28.0 + 36.0).min(180.0)
            * theme.density().scale;
        panel()
            .corner_radius(Radius::None)
            .padding(Space::Px(0.0))
            .gap(Space::Px(0.0))
            .build(vec![header, scrollable])
            .with_style(move |s| {
                s.width_percent(100.0)
                    .height(screen_panel_h)
                    .flex_shrink(0.0)
            })
            .user_data(ctx_registration)
            .role(Role::Navigation)
            .label("Screen list")
    }

    /// Builds a single screen list row — either a label (with start-screen
    /// dot, drag + drop, right-click) or an inline text_input when the row
    /// is currently being renamed.
    fn build_screen_row(
        &self,
        i: usize,
        screen: &Screen,
        is_active: bool,
        is_renaming: bool,
    ) -> View {
        let theme = ThemeContext::current_theme();
        let tc = theme.colors().clone();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);
        let text_color = if is_active { tc.primary } else { tc.text };
        let bg = if is_active {
            tc.primary.with_alpha(0.1)
        } else {
            lumina::Color::TRANSPARENT
        };
        let hover_bg = tc.text.with_alpha(0.06);
        let a11y_label = screen.name.clone();

        // Body content: either an inline text_input (rename mode) or a
        // label (optionally prefixed with the start-screen indicator dot).
        let content: View = if is_renaming {
            let ws = self.clone();
            text_input(&self.screen_rename_buffer)
                .request_focus()
                .on_submit({
                    let ws = ws.clone();
                    move |_| ws.commit_screen_rename()
                })
                .on_blur({
                    let ws = ws.clone();
                    move || ws.commit_screen_rename()
                })
                .build()
                .with_style(|s| s.width_percent(100.0).flex_grow(1.0))
        } else if screen.is_start {
            // Start screen gets a primary-colored dot as an affordance —
            // same visual language as the dirty-file bullet in the status
            // bar, so the two "state markers" feel consistent.
            let dot = View::new().style(
                Style::new()
                    .width(6.0)
                    .height(6.0)
                    .flex_shrink(0.0)
                    .corner_radius(Radius::Px(3.0))
                    .background(tc.primary),
            );
            let lbl = label(&screen.name)
                .typography(body)
                .color(text_color)
                .truncate()
                .build();
            // Narrow accessibility hint appended to the name so assistive
            // technology conveys the indicator's meaning without leaning
            // on the visual dot.
            let hint = label("start")
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.flex_shrink(0.0));
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(vec![dot, lbl, hint])
        } else if let Some(overlay_icon) =
            crate::icons::overlay_presentation_icon(&screen.presentation)
        {
            let icon_view = widgets::icon(overlay_icon)
                .size(13.0)
                .color(if is_active {
                    tc.primary
                } else {
                    tc.text_secondary
                })
                .build()
                .with_style(|s| s.flex_shrink(0.0));
            let lbl = label(&screen.name)
                .typography(body)
                .color(text_color)
                .truncate()
                .build()
                .with_style(|s| s.flex_grow(1.0).min_width(0.0));
            let mut row_children = vec![icon_view, lbl];
            if let Some(badge) = screen.presentation.short_badge() {
                row_children.push(
                    label(badge)
                        .typography(small)
                        .color(tc.text_secondary)
                        .build()
                        .with_style(|s| s.flex_shrink(0.0)),
                );
            }
            View::new()
                .style(
                    Style::new()
                        .row()
                        .gap(Space::Px(6.0))
                        .align(lumina::AlignItems::Center)
                        .width_percent(100.0),
                )
                .children(row_children)
        } else {
            label(&screen.name)
                .typography(body)
                .color(text_color)
                .truncate()
                .build()
                .with_style(|s| s.flex_grow(1.0))
        };

        let mut row = View::new()
            .style(
                Style::new()
                    .row()
                    .align(lumina::AlignItems::Center)
                    .padding_vh(Space::Px(4.0), Space::Px(8.0))
                    .width_percent(100.0)
                    .background(bg)
                    .corner_radius(Radius::Px(4.0))
                    .cursor(CursorStyle::Pointer),
            )
            .child(content)
            .role(Role::ListItem)
            .label(&a11y_label);

        // Hover affordance only applies when not in rename mode — an
        // actively edited row shouldn't flicker under the cursor.
        if !is_renaming {
            row = row.hover_style(StyleOverride::new().background(hover_bg));
        }

        // Click to activate (not applicable in rename mode — the text_input
        // captures its own clicks).
        if !is_renaming {
            row = row.on_click_event({
                let active = self.active_screen.clone();
                let selection = self.canvas.selection.clone();
                move |_| {
                    active.set(i);
                    selection.update(|s| s.clear());
                    EventResult::Consume
                }
            });

            // Right-click: open the shared context menu anchored at the
            // click position with this row's index as the target.
            row = row.on_context_menu({
                let ctx_visible = self.screen_ctx_visible.clone();
                let ctx_pos = self.screen_ctx_position.clone();
                let ctx_target = self.screen_ctx_target.clone();
                let active = self.active_screen.clone();
                let selection = self.canvas.selection.clone();
                move |e| {
                    // Mirror Finder/VS Code: right-click selects the row.
                    active.set(i);
                    selection.update(|s| s.clear());
                    ctx_target.set(Some(i));
                    ctx_pos.set((e.x, e.y));
                    ctx_visible.set(true);
                    EventResult::Consume
                }
            });
        }

        // Draggable + drop zone for reorder. Wrap before draggable so the
        // drop_zone sees the drag payload before the draggable handler.
        let drop_highlight = StyleOverride::new()
            .border(1.5, tc.primary.with_alpha(0.7))
            .background(tc.primary.with_alpha(0.08));
        let mut row = drop_zone(row)
            .accepts_fn(|data| data.get::<ScreenDragPayload>().is_some())
            .on_drop({
                let ws = self.clone();
                move |data, _x, _y| {
                    if let Some(payload) = data.get::<ScreenDragPayload>() {
                        ws.move_screen(payload.from_index, i);
                        return EventResult::Consume;
                    }
                    EventResult::Propagate
                }
            })
            .highlight_style(drop_highlight)
            .build();

        // Make the row draggable (unless we're actively renaming it — in
        // that case the text_input owns the interactions).
        if !is_renaming {
            row = row.draggable(DragData::new(ScreenDragPayload { from_index: i }));
        }

        row
    }

    /// Builds the ContextMenuRegistration for the screen list — shared
    /// across all rows so there's only one overlay to position and dismiss.
    fn build_screen_context_menu_registration(&self) -> OverlayRegistration {
        let content: Rc<dyn Fn() -> View> = {
            let ws = self.clone();
            Rc::new(move || ws.build_screen_context_menu_content())
        };
        OverlayRegistration::ContextMenu(ContextMenuRegistration {
            visible: self.screen_ctx_visible.clone(),
            position: self.screen_ctx_position.clone(),
            content,
            placement: OverlayAlignment::BottomStart,
            offset: 0.0,
            flip: true,
            dismiss_on_outside: true,
        })
    }

    fn build_screen_context_menu_content(&self) -> View {
        let close_signal = self.screen_ctx_visible.clone();
        let target = self.screen_ctx_target.get_untracked();

        let items: Vec<MenuEntry> = if let Some(idx) = target {
            let proj = self.project.get_untracked();
            let screen_count = proj.screens.len();
            let is_start = proj.screens.get(idx).is_some_and(|s| s.is_start);
            let is_overlay = proj.screens.get(idx).is_some_and(|s| s.is_overlay());
            let is_only = screen_count <= 1;
            let is_first = idx == 0;
            let is_last = idx + 1 >= screen_count;

            let rename_ws = self.clone();
            let dup_ws = self.clone();
            let start_ws = self.clone();
            let up_ws = self.clone();
            let down_ws = self.clone();
            let del_ws = self.clone();

            vec![
                menu_item("Rename\u{2026}")
                    .action(move || rename_ws.begin_screen_rename(idx))
                    .into(),
                menu_item("Duplicate")
                    .action(move || dup_ws.duplicate_screen(idx))
                    .into(),
                menu_separator(),
                menu_item("Set as Start Screen")
                    .disabled(is_start || is_overlay)
                    .action(move || start_ws.set_start_screen(idx))
                    .into(),
                menu_separator(),
                menu_item("Move Up")
                    .disabled(is_first)
                    .action(move || up_ws.move_screen(idx, idx.saturating_sub(1)))
                    .into(),
                menu_item("Move Down")
                    .disabled(is_last)
                    .action(move || down_ws.move_screen(idx, idx + 1))
                    .into(),
                menu_separator(),
                menu_item("Delete")
                    .disabled(is_only)
                    .action(move || del_ws.delete_screen(idx))
                    .into(),
            ]
        } else {
            // Nothing targeted — fall back to Add Screen / Add Overlay Screen.
            let add_ws = self.clone();
            let add_overlay_ws = self.clone();
            vec![
                menu_item("Add Screen")
                    .action(move || add_ws.add_screen())
                    .into(),
                menu_item("Add Overlay Screen")
                    .action(move || {
                        add_overlay_ws
                            .add_overlay_screen(crate::description::ScreenPresentation::modal())
                    })
                    .into(),
            ]
        };

        menu(items).close_signal(&close_signal).build()
    }

    /// Begins an inline rename for the screen at `idx`. Seeds the rename
    /// buffer with the screen's current name.
    pub fn begin_screen_rename(&self, idx: usize) {
        let name = self
            .project
            .get_untracked()
            .screens
            .get(idx)
            .map(|s| s.name.clone())
            .unwrap_or_default();
        self.screen_rename_buffer.set(&name);
        self.screen_rename_target.set(Some(idx));
    }

    /// Commits any pending screen rename. No-op if none in progress.
    pub fn commit_screen_rename(&self) {
        if let Some(idx) = self.screen_rename_target.get_untracked() {
            let value = self.screen_rename_buffer.get();
            self.rename_screen(idx, &value);
            self.screen_rename_target.set(None);
        }
    }

    /// Cancels any pending screen rename without committing.
    pub fn cancel_screen_rename(&self) {
        self.screen_rename_target.set(None);
    }

    // ── Project search (Cmd+F) ─────────────────────────────────────────────

    /// Toggles the search palette. When opening, the query is cleared so
    /// Cmd+F always starts fresh rather than resuming a previous search.
    /// The text_input auto-focuses via its `.focused(true)` flag during the
    /// next build pass.
    pub fn toggle_search(&self) {
        let visible = self.search_visible.get_untracked();
        if visible {
            self.close_search();
        } else {
            self.open_search();
        }
    }

    /// Opens the search palette and resets the query and highlight index.
    pub fn open_search(&self) {
        self.search_query.set("");
        self.search_selected_idx.set(0);
        self.search_visible.set(true);
    }

    /// Closes the search palette without selecting anything.
    pub fn close_search(&self) {
        self.search_visible.set(false);
    }

    /// Jumps to a search hit: activates its screen, selects the node,
    /// zooms-to-selection so it lands in view, and closes the palette.
    fn pick_search_hit(&self, hit: &crate::description::SearchHit) {
        let proj = self.project.get_untracked();
        let Some(screen) = proj.screens.get(hit.screen_idx) else {
            // Result stale — refuse rather than panic.
            return;
        };
        self.active_screen.set_unchecked(hit.screen_idx);
        if self.mode.get_untracked() != WorkspaceMode::Screens {
            self.mode.set(WorkspaceMode::Screens);
        }
        self.canvas.activate_states_for_node(screen, &hit.node_id);
        let mut sel = std::collections::HashSet::new();
        sel.insert(hit.node_id.clone());
        self.canvas.selection.set(sel);
        self.canvas.zoom_to_selection();
        self.close_search();
    }

    /// Builds the search palette — a floating card positioned near the top
    /// of the main area that shows the query input plus a scrollable result
    /// list with Up/Down/Enter keyboard navigation and click-outside dismiss.
    fn build_search_palette(&self) -> View {
        if !self.search_visible.get() {
            return View::new().style(Style::new().absolute().width(0.0).height(0.0));
        }

        let theme = ThemeContext::current_theme();
        let tc = theme.colors();
        let body = theme.text_style(TextTier::Body);
        let small = theme.text_style(TextTier::Caption);

        // Results list. Live-filtered against the query. We cap the visible
        // set to something reasonable so a 1-char query on a huge project
        // can't bog the build down.
        let query = self.search_query.get();
        let proj = self.project.get();
        let hits = proj.search(&query);
        let result_count = hits.len();
        const MAX_VISIBLE_RESULTS: usize = 50;
        let visible_count = result_count.min(MAX_VISIBLE_RESULTS);
        let selected_idx = if visible_count == 0 {
            0
        } else {
            self.search_selected_idx.get().min(visible_count - 1)
        };

        // Query input — autofocuses on open so the user can start typing
        // immediately. Up/Down moves selection; Enter picks the highlighted hit.
        let ws_submit = self.clone();
        let input = text_input(&self.search_query)
            .placeholder("Search widgets by name, type, or text\u{2026}")
            .request_focus()
            .consume_vertical_arrows(false)
            .on_change({
                let sel = self.search_selected_idx.clone();
                move |_| sel.set(0)
            })
            .on_submit(move |_| {
                let proj = ws_submit.project.get_untracked();
                let hits = proj.search(&ws_submit.search_query.get());
                let idx = ws_submit
                    .search_selected_idx
                    .get_untracked()
                    .min(hits.len().saturating_sub(1));
                if let Some(hit) = hits.get(idx) {
                    ws_submit.pick_search_hit(hit);
                }
            })
            .build()
            .with_style(|s| s.width_percent(100.0));

        let header = View::new()
            .style(
                Style::new()
                    .row()
                    .gap(Space::Px(8.0))
                    .align(lumina::AlignItems::Center)
                    .padding(Space::Px(12.0))
                    .width_percent(100.0)
                    .flex_shrink(0.0),
            )
            .child(input);

        let results_view: View = if query.trim().is_empty() {
            label("Start typing to search widgets across all screens.")
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding(Space::Px(12.0)))
        } else if hits.is_empty() {
            label("No widgets match your search.")
                .typography(small)
                .color(tc.text_secondary)
                .build()
                .with_style(|s| s.padding(Space::Px(12.0)))
        } else {
            let mut rows: Vec<View> = Vec::new();
            for (i, hit) in hits.iter().take(MAX_VISIBLE_RESULTS).enumerate() {
                rows.push(self.build_search_result_row(hit, i == selected_idx, tc, body, small));
            }
            if result_count > MAX_VISIBLE_RESULTS {
                rows.push(
                    label(format!(
                        "\u{2026} and {} more (refine your search)",
                        result_count - MAX_VISIBLE_RESULTS
                    ))
                    .typography(small)
                    .color(tc.text_secondary)
                    .build()
                    .with_style(|s| s.padding(Space::Px(8.0))),
                );
            }
            scroll_view(
                vstack(rows)
                    .gap(Space::Px(0.0))
                    .build()
                    .with_style(|s| s.width_percent(100.0)),
            )
            .controller(&self.search_results_scroll)
            .external_bounds()
            .build()
            .with_style(|s| s.width_percent(100.0).max_height(360.0))
        };

        let card = panel()
            .flush()
            .elevation(lumina_ui::ShadowLevel::Lg)
            .background(tc.surface_elevated)
            .border(1.0, tc.border)
            .corner_radius(Radius::Px(10.0))
            .shadow(32.0)
            .shadow_color(lumina::Color::BLACK.with_alpha(0.25))
            .build(vec![header, divider().build(), results_view])
            .with_style(|s| s.width(520.0).overflow(lumina::Overflow::Hidden))
            .role(Role::Dialog)
            .label("Search project")
            .on_click_event(|_| EventResult::Consume)
            .on_key_down({
                let sel = self.search_selected_idx.clone();
                move |e: &KeyEvent| {
                    let Some(key) = e.key() else {
                        return EventResult::Propagate;
                    };
                    if visible_count == 0 {
                        return EventResult::Propagate;
                    }
                    let current = sel.get_untracked().min(visible_count - 1);
                    match key {
                        Key::Down => {
                            sel.set((current + 1).min(visible_count - 1));
                            EventResult::Consume
                        }
                        Key::Up => {
                            sel.set(current.saturating_sub(1));
                            EventResult::Consume
                        }
                        _ => EventResult::Propagate,
                    }
                }
            });

        // Full-window transparent click-outside backdrop hosting the card.
        View::new()
            .style(
                Style::new()
                    .absolute()
                    .left(0.0)
                    .right(0.0)
                    .top(0.0)
                    .bottom(0.0)
                    .padding_top(Space::Px(80.0))
                    .row()
                    .justify(lumina::JustifyContent::Center)
                    .align(lumina::AlignItems::Start),
            )
            .on_click_event({
                let ws = self.clone();
                move |_| {
                    ws.close_search();
                    EventResult::Consume
                }
            })
            .child(card)
    }

    /// Builds one clickable row in the search results list.
    fn build_search_result_row(
        &self,
        hit: &crate::description::SearchHit,
        is_selected: bool,
        tc: &lumina_ui::theme::ThemeColors,
        body: TextMetrics,
        small: TextMetrics,
    ) -> View {
        let display = hit.display_name.clone();
        let subtitle = match &hit.snippet {
            Some(snippet) => format!(
                "{} \u{2022} {} \u{2022} {}",
                hit.type_name, hit.screen_name, snippet
            ),
            None => format!("{} \u{2022} {}", hit.type_name, hit.screen_name),
        };

        let main_line = label(&display).typography(body).color(tc.text).build();
        let sub_line = label(&subtitle)
            .typography(small)
            .color(tc.text_secondary)
            .build();

        let content = vstack(vec![main_line, sub_line])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0));

        let bg = if is_selected {
            tc.primary.with_alpha(0.14)
        } else {
            lumina::Color::TRANSPARENT
        };
        let hover_bg = if is_selected {
            tc.primary.with_alpha(0.18)
        } else {
            tc.text.with_alpha(0.06)
        };

        View::new()
            .style(
                Style::new()
                    .row()
                    .align(lumina::AlignItems::Center)
                    .width_percent(100.0)
                    .padding_vh(Space::Px(8.0), Space::Px(12.0))
                    .background(bg)
                    .cursor(CursorStyle::Pointer),
            )
            .child(content)
            .hover_style(StyleOverride::new().background(hover_bg))
            .on_click_event({
                let ws = self.clone();
                let hit = hit.clone();
                move |_| {
                    ws.pick_search_hit(&hit);
                    EventResult::Consume
                }
            })
            .role(Role::ListItem)
            .label(&hit.display_name)
    }
}

/// Imports one or more image files into the project (copying external files
/// into `<project_dir>/assets/` when saved) and inserts `Widget::Image` nodes
/// into the active screen's selected container (or root) as one undoable edit.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn import_images_into_screen(
    project: &Signal<Project>,
    active_screen: &Signal<usize>,
    selection: &Signal<std::collections::HashSet<String>>,
    undo: &Rc<RefCell<UndoStack>>,
    toasts: &ToastHost,
    file: &Rc<RefCell<ProjectFile>>,
    assets_revision: &Signal<u64>,
    paths: Vec<std::path::PathBuf>,
) {
    if paths.is_empty() {
        return;
    }
    let project_dir = file
        .borrow()
        .path
        .as_deref()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());

    let screen_idx = active_screen.get_untracked();
    let max_extent = project
        .get_untracked()
        .screens
        .get(screen_idx)
        .map(|s| {
            (
                (s.width - 48.0).clamp(120.0, 360.0),
                (s.height - 48.0).clamp(120.0, 360.0),
            )
        })
        .unwrap_or((360.0, 360.0));

    let mut imported: Vec<(String, String, (f32, f32))> = Vec::new();
    for path in paths {
        if !crate::assets::is_supported_image_path(&path) {
            continue;
        }
        let dims = crate::assets::image_dimensions_from_file(&path);
        let initial_size = crate::assets::image_initial_dimensions(dims, max_extent);
        match crate::assets::import_image_into_project(&path, project_dir.as_deref()) {
            Ok(rel_source) => {
                let alt = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Image")
                    .to_string();
                imported.push((rel_source, alt, initial_size));
            }
            Err(err) => {
                toasts.show(
                    lumina_ui::widgets::toast(err).variant(lumina_ui::widgets::ToastVariant::Error),
                    std::time::Duration::from_secs(4),
                );
            }
        }
    }
    if imported.is_empty() {
        return;
    }

    let selected_id = selection.get_untracked().iter().next().cloned();
    let mut new_ids: Vec<String> = Vec::with_capacity(imported.len());
    let nodes: Vec<WidgetNode> = imported
        .iter()
        .map(|(source, alt, (init_w, init_h))| {
            let node = WidgetNode::new(Widget::Image {
                source: source.clone(),
                fit: Some(crate::description::ImageFit::Contain),
                alt: alt.clone(),
                tint: None,
                corner_radius: None,
            })
            .with_style(crate::description::NodeStyle {
                width: Some(crate::description::Dimension::Px(*init_w)),
                height: Some(crate::description::Dimension::Px(*init_h)),
                ..Default::default()
            });
            new_ids.push(node.id.0.clone());
            node
        })
        .collect();

    let count = nodes.len();
    if edit::commit(project, undo, toasts, move |proj| {
        let Some(screen) = proj.screens.get_mut(screen_idx) else {
            return;
        };
        let target_id = selected_id.as_deref().and_then(|sel| {
            if screen
                .root
                .find_node(sel)
                .is_some_and(|n| n.widget.is_container())
            {
                Some(sel.to_string())
            } else {
                screen.root.find_parent_of(sel).map(|p| p.0.id.0.clone())
            }
        });
        if let Some(target) = target_id
            .as_deref()
            .and_then(|tid| screen.root.find_node_mut(tid))
        {
            target.children.extend(nodes);
        } else {
            screen.root.children.extend(nodes);
        }
    }) {
        selection.update(|sel| {
            sel.clear();
            for id in new_ids {
                sel.insert(id);
            }
        });
        assets_revision.update(|r| *r = r.wrapping_add(1));
        let msg = if count == 1 {
            format!("Added image \"{}\"", imported[0].0)
        } else {
            format!("Added {count} images")
        };
        toasts.show(
            lumina_ui::widgets::toast(msg).variant(lumina_ui::widgets::ToastVariant::Success),
            std::time::Duration::from_secs(3),
        );
    }
}

/// Drag payload for reordering screens in the screen list. Carries the
/// source index so the drop handler can compute the new ordering.
#[derive(Clone, Debug)]
struct ScreenDragPayload {
    from_index: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard_directory::KeyboardDirectoryState;
    use crate::preferences::{LiveAppearance, Settings};
    use crate::preferences_dialog::PreferencesState;

    fn test_workspace() -> Workspace {
        let project = Project::new("Test");
        let settings = Settings::default();
        let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let kbd = KeyboardDirectoryState::new();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = std::env::temp_dir()
                .join(format!("lumina-ws-test-recovery-{}", uuid::Uuid::new_v4()));
            Workspace::new_with_recovery_store(
                project,
                prefs,
                kbd,
                settings,
                crate::autosave::RecoveryStore::new(dir),
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            Workspace::new(project, prefs, kbd, settings)
        }
    }

    fn names(ws: &Workspace) -> Vec<String> {
        ws.project
            .get_untracked()
            .screens
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }

    /// Quitting asks only when there is something to lose. Asking here would
    /// open a native dialog and the test would never return.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn quitting_with_nothing_unsaved_does_not_ask() {
        let ws = test_workspace();

        assert!(!ws.is_dirty());
        assert!(ws.confirm_quit());
    }

    #[test]
    fn before_unload_prompts_only_when_dirty_and_does_not_mutate_state() {
        let ws = test_workspace();

        assert_eq!(
            ws.before_unload_decision(),
            lumina_ui::UnloadDecision::Allow
        );

        ws.do_action(|p| {
            p.metadata.name = "Edited".to_string();
        });
        assert_eq!(
            ws.before_unload_decision(),
            lumina_ui::UnloadDecision::Prompt
        );
        // Repeated checks remain dirty: the browser does not report whether the
        // user clicked Stay or Leave, so beforeunload must never clear state.
        assert!(ws.is_dirty_untracked());

        ws.undo();
        assert_eq!(
            ws.before_unload_decision(),
            lumina_ui::UnloadDecision::Allow
        );
    }

    /// The left sidebar is a shrink contest between the screen list, the
    /// layers panel, and the palette. The screen list keeps its fixed height
    /// and the two growing panels split the rest, so neither collapses to its
    /// floor.
    #[test]
    fn left_sidebar_shares_height_between_layers_and_palette() {
        use lumina::ViewTree;

        let ws = test_workspace();
        let (w, h) = (1400.0, 900.0);
        let mut tree = ViewTree::new(ws.build()).expect("workspace view");
        tree.compute_layout(w, h).expect("layout");
        let height = |key: &str| {
            let id = tree
                .find_view_by_key(key)
                .unwrap_or_else(|| panic!("{key} view"));
            tree.get_bounds(id).expect("bounds").height
        };

        let layers = height("layers");
        let palette = height("palette");
        assert!(layers > 150.0, "layers panel squeezed to {layers} px");
        assert!(palette > 150.0, "palette squeezed to {palette} px");
        assert!(
            (layers - palette).abs() < layers.max(palette) * 0.5,
            "panels should share the sidebar, got layers {layers} px and palette {palette} px"
        );
    }

    #[test]
    fn icons_tab_virtual_list_rebuilds_rows_on_scroll() {
        use lumina::ViewTree;

        let ws = test_workspace();
        ws.left_bottom_tab.set(LeftBottomTab::Icons);
        let mut tree = ViewTree::new(ws.build()).expect("workspace view");
        lumina_ui::sync_components(&tree);
        tree.compute_layout(1400.0, 900.0).expect("layout");

        // Initially row 0 is built and deep rows (e.g. index 85, Material set) are virtualized out.
        assert!(
            tree.id_for_key("icon-browser-list-rows-row-0").is_some(),
            "first icon row should be built"
        );
        assert!(
            tree.id_for_key("icon-browser-list-rows-row-85").is_none(),
            "row 85 should start outside the initial virtual window"
        );

        // Scroll deep into the list (111 items × 30px = 3330px; offset 2550px puts row 85 at top).
        ws.icon_browser.list_state.rows.scroll_to_index(85, false);
        let patched = lumina_ui::process_partial_updates(&mut tree, |k, e| {
            panic!("partial update for {k} failed: {e}");
        });
        assert!(
            patched >= 1,
            "scrolling icon browser must patch its virtual_list component"
        );
        assert!(
            tree.id_for_key("icon-browser-list-rows-row-85").is_some(),
            "scrolling down must materialize row 85 instead of empty spacer"
        );
    }

    #[test]
    fn chrome_bars_are_flush_and_status_bar_contains_theme_select() {
        use lumina::{Role, ViewTree};

        let ws = test_workspace();
        let (w, h) = (1400.0, 900.0);
        let mut tree = ViewTree::new(ws.build()).expect("workspace view");
        tree.compute_layout(w, h).expect("layout");

        let rect = |key: &str| {
            let id = tree
                .find_view_by_key(key)
                .unwrap_or_else(|| panic!("{key} view"));
            tree.get_bounds(id).expect("bounds")
        };

        let tb = rect("toolbar");
        let sb = rect("status_bar");
        let screens = rect("screen_list");
        let layers = rect("layers");
        let palette = rect("palette");

        assert!(
            (sb.y + sb.height - h).abs() < 1.0,
            "status bar bottom ({}) should sit flush at window bottom ({h})",
            sb.y + sb.height
        );
        assert!(
            (layers.y - (screens.y + screens.height) - 1.0).abs() < 1.0,
            "layers top ({}) should sit below screens ({}) separated by a 1px divider",
            layers.y,
            screens.y + screens.height
        );
        assert!(
            (palette.y - (layers.y + layers.height)).abs() < 1.0,
            "palette top ({}) should sit flush below layers ({})",
            palette.y,
            layers.y + layers.height
        );
        assert!(
            (screens.y - (tb.y + tb.height)).abs() < 1.0,
            "main area top ({}) should sit flush below toolbar ({}) with popover guide closed",
            screens.y,
            tb.y + tb.height
        );
        assert!(
            !ws.view_guide.is_open(),
            "view guide popover should start closed on launch"
        );
        assert!(
            tree.find_view_by_key("tb-view-guide-dot").is_some(),
            "unseen Screens guide should show the toolbar unread dot"
        );

        let mut combo_rect = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::ComboBox {
                combo_rect = tree.get_bounds(v.id());
            }
        });
        let combo = combo_rect.expect("theme select combobox in status bar");
        assert!(
            combo.y >= sb.y && combo.y + combo.height <= sb.y + sb.height,
            "theme select ({}, h={}) must fit inside status bar ({}, h={})",
            combo.y,
            combo.height,
            sb.y,
            sb.height
        );

        // Opening the guide popover marks Screens seen without shifting the workspace layout.
        ws.toggle_active_view_guide();
        assert!(ws.view_guide.is_open());
        let mut open_tree = ViewTree::new(ws.build()).expect("open guide workspace view");
        open_tree.compute_layout(w, h).expect("layout");
        let o_tb = open_tree.view_by_key("toolbar").expect("toolbar").1;
        let o_screens = open_tree.view_by_key("screen_list").expect("screen_list").1;
        assert!(
            (o_screens.y - (o_tb.y + o_tb.height)).abs() < 1.0,
            "opening guide popover must not push main area ({}) away from toolbar ({})",
            o_screens.y,
            o_tb.y + o_tb.height
        );
        assert!(
            open_tree.find_view_by_key("tb-view-guide-dot").is_none(),
            "unread dot should clear once Screens guide is opened"
        );
    }

    /// The screen list moves between screens on Up and Down. While a screen
    /// is being renamed its field has focus, and the same keys move the caret
    /// instead of switching screens under the rename.
    #[test]
    fn up_and_down_in_a_screen_rename_stay_in_the_field() {
        use lumina::{
            InteractionContext, Key, KeyEvent, Modifiers, PointerEvent, PointerEventKind,
        };
        use lumina::{Role, ViewTree};

        let ws = test_workspace();
        ws.add_screen();
        ws.add_screen();
        ws.active_screen.set(1);
        ws.begin_screen_rename(1);

        let mut tree = ViewTree::new(ws.build()).expect("workspace view");
        tree.compute_layout(1400.0, 900.0).expect("layout");
        let mut list = None;
        tree.for_each_view(|v| {
            if v.a11y().label.as_deref() == Some("Screen list") {
                list = Some(v.id());
            }
        });
        let list = tree
            .get_bounds(list.expect("the screen list"))
            .expect("list bounds");
        let mut field = None;
        tree.for_each_view(|v| {
            if v.a11y().role == Role::TextField
                && let Some(b) = tree.get_bounds(v.id())
                && list.contains(b.x + 1.0, b.y + 1.0)
            {
                field = Some(b);
            }
        });
        let field = field.expect("the rename field inside the screen list");

        let mut ctx = InteractionContext::new();
        let press = PointerEvent::new(field.x + field.width / 2.0, field.y + field.height / 2.0);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Down);
        tree.handle_pointer_event(&mut ctx, press, PointerEventKind::Up);
        let none = Modifiers::default();
        tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Up, none));
        assert_eq!(
            ws.active_screen.get_untracked(),
            1,
            "Up leaves the screen put"
        );
        tree.handle_key_event(&mut ctx, KeyEvent::down(Key::Down, none));
        assert_eq!(
            ws.active_screen.get_untracked(),
            1,
            "Down leaves the screen put"
        );
        assert_eq!(ws.screen_rename_target.get_untracked(), Some(1));
    }

    #[test]
    fn unique_screen_name_respects_existing() {
        let mut project = Project::new("P");
        project.screens[0].name = "Screen".into();
        project.screens.push(Screen::new("Screen 2"));
        assert_eq!(unique_screen_name(&project, "Screen"), "Screen 3");
        assert_eq!(unique_screen_name(&project, "Other"), "Other");
    }

    #[test]
    fn add_screen_appends_and_activates() {
        let ws = test_workspace();
        ws.project.update(|p| {
            p.screens[0].width = 390.0;
            p.screens[0].height = 844.0;
        });
        let before = ws.project.get_untracked().screens.len();

        ws.add_screen();

        let proj = ws.project.get_untracked();
        let after = proj.screens.len();
        assert_eq!(after, before + 1);
        assert_eq!(ws.active_screen.get_untracked(), after - 1);
        assert_eq!(proj.screens[after - 1].width, 390.0);
        assert_eq!(proj.screens[after - 1].height, 844.0);
        assert!(ws.undo.borrow().can_undo(), "add_screen must be undoable");
    }

    #[test]
    fn add_screen_picks_unique_name() {
        let ws = test_workspace();
        // Rename the initial screen to "Screen" so the next add should
        // pick "Screen 2" — verifying the unique-name helper is plumbed.
        ws.project.update(|p| p.screens[0].name = "Screen".into());
        ws.add_screen();
        let n = names(&ws);
        assert_eq!(n, vec!["Screen", "Screen 2"]);
    }

    #[test]
    fn rename_screen_commits_trimmed_name() {
        let ws = test_workspace();
        ws.rename_screen(0, "  Hero  ");
        assert_eq!(ws.project.get_untracked().screens[0].name, "Hero");
    }

    #[test]
    fn rename_screen_rejects_duplicate() {
        let ws = test_workspace();
        ws.add_screen(); // project now has 2 screens
        ws.project.update(|p| p.screens[1].name = "Taken".into());
        ws.rename_screen(0, "Taken");
        // Index 0 must not have been renamed because index 1 already owns
        // that name — silent rejection, not a panic.
        assert_ne!(ws.project.get_untracked().screens[0].name, "Taken");
    }

    #[test]
    fn rename_screen_empty_is_noop() {
        let ws = test_workspace();
        let before = ws.project.get_untracked().screens[0].name.clone();
        ws.rename_screen(0, "   ");
        assert_eq!(ws.project.get_untracked().screens[0].name, before);
        assert!(!ws.undo.borrow().can_undo());
    }

    #[test]
    fn duplicate_screen_inserts_after_with_copy_suffix() {
        let ws = test_workspace();
        ws.project
            .update(|p| p.screens[0].name = "Dashboard".into());
        ws.duplicate_screen(0);
        let n = names(&ws);
        assert_eq!(n, vec!["Dashboard", "Dashboard Copy"]);
        assert_eq!(ws.active_screen.get_untracked(), 1);
    }

    #[test]
    fn duplicate_screen_bumps_copy_name_when_colliding() {
        let ws = test_workspace();
        ws.project.update(|p| {
            p.screens[0].name = "A".into();
            p.screens.push(Screen::new("A Copy"));
        });
        ws.duplicate_screen(0);
        let n = names(&ws);
        assert_eq!(n, vec!["A", "A Copy 2", "A Copy"]);
    }

    #[test]
    fn delete_screen_refuses_last_one() {
        let ws = test_workspace();
        assert_eq!(ws.project.get_untracked().screens.len(), 1);
        ws.delete_screen(0);
        assert_eq!(
            ws.project.get_untracked().screens.len(),
            1,
            "last screen must survive"
        );
    }

    #[test]
    fn delete_screen_promotes_new_start_if_needed() {
        let ws = test_workspace();
        // Make screen 0 the start, add two more. Delete screen 0 and
        // check that screen 1 (now at index 0) inherits the start flag.
        ws.project.update(|p| p.screens[0].is_start = true);
        ws.add_screen();
        ws.add_screen();
        ws.delete_screen(0);
        assert!(ws.project.get_untracked().screens[0].is_start);
    }

    #[test]
    fn delete_screen_updates_active_index() {
        let ws = test_workspace();
        ws.add_screen();
        ws.add_screen();
        assert_eq!(ws.project.get_untracked().screens.len(), 3);
        ws.active_screen.set_unchecked(2);
        ws.delete_screen(0);
        // Active should shift left by one since a lower-indexed screen was removed.
        assert_eq!(ws.active_screen.get_untracked(), 1);
    }

    #[test]
    fn move_screen_reorders() {
        let ws = test_workspace();
        ws.project.update(|p| p.screens[0].name = "A".into());
        ws.add_screen();
        ws.add_screen();
        ws.project.update(|p| {
            p.screens[1].name = "B".into();
            p.screens[2].name = "C".into();
        });
        ws.move_screen(0, 2);
        assert_eq!(names(&ws), vec!["B", "C", "A"]);
    }

    #[test]
    fn move_screen_keeps_active_in_view() {
        let ws = test_workspace();
        ws.add_screen();
        ws.add_screen();
        // Active = screen at index 1. Moving index 0 → 2 should shift
        // active to index 0 (since the screen at 1 now sits at 0).
        ws.active_screen.set_unchecked(1);
        ws.move_screen(0, 2);
        assert_eq!(ws.active_screen.get_untracked(), 0);
    }

    #[test]
    fn set_start_screen_unsets_others() {
        let ws = test_workspace();
        ws.add_screen();
        ws.add_screen();
        ws.project.update(|p| p.screens[0].is_start = true);

        ws.set_start_screen(2);

        let proj = ws.project.get_untracked();
        assert!(!proj.screens[0].is_start);
        assert!(!proj.screens[1].is_start);
        assert!(proj.screens[2].is_start);
    }

    #[test]
    fn screen_rename_flow_commits_buffer() {
        let ws = test_workspace();
        ws.begin_screen_rename(0);
        ws.screen_rename_buffer.set("Renamed");
        ws.commit_screen_rename();
        assert!(ws.screen_rename_target.get_untracked().is_none());
        assert_eq!(ws.project.get_untracked().screens[0].name, "Renamed");
    }

    #[test]
    fn screen_rename_cancel_discards_buffer() {
        let ws = test_workspace();
        let before = ws.project.get_untracked().screens[0].name.clone();
        ws.begin_screen_rename(0);
        ws.screen_rename_buffer.set("Junk");
        ws.cancel_screen_rename();
        assert!(ws.screen_rename_target.get_untracked().is_none());
        assert_eq!(ws.project.get_untracked().screens[0].name, before);
    }

    // ── Search ─────────────────────────────────────────────────────────
    #[test]
    fn toggle_search_flips_visibility_and_resets_query() {
        let ws = test_workspace();
        ws.search_query.set("stale");
        ws.toggle_search();
        assert!(ws.search_visible.get_untracked());
        assert_eq!(ws.search_query.get(), "", "open must reset the query");
        ws.toggle_search();
        assert!(!ws.search_visible.get_untracked());
    }

    #[test]
    fn pick_search_hit_jumps_to_screen_and_selects_node() {
        let ws = test_workspace();
        // Project: screen 0 has a label, screen 1 has a button named "Save".
        ws.add_screen();
        let save_node = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: crate::description::ButtonVariant::Primary,
            icon: None,
        });
        let save_id = save_node.id.0.clone();
        ws.project.update(|p| {
            p.screens[1].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(save_node);
        });

        // Search for "Save" and pick the first hit.
        let hits = ws.project.get_untracked().search("Save");
        assert_eq!(hits.len(), 1);
        ws.open_search();
        ws.pick_search_hit(&hits[0]);

        assert_eq!(ws.active_screen.get_untracked(), 1, "jumps to screen 1");
        assert!(
            ws.canvas.selection.get_untracked().contains(&save_id),
            "selects the matched node"
        );
        assert!(!ws.search_visible.get_untracked(), "closes the palette");
    }

    #[test]
    fn pick_search_hit_noop_for_stale_screen_index() {
        let ws = test_workspace();
        // Hand-build a hit pointing at a screen that doesn't exist —
        // simulates what would happen if the project changed between
        // search and pick without the palette being dismissed.
        let hit = crate::description::SearchHit {
            screen_idx: 99,
            screen_name: "Ghost".into(),
            node_id: "phantom".into(),
            display_name: "Phantom".into(),
            type_name: "Label",
            snippet: None,
        };
        let active_before = ws.active_screen.get_untracked();
        ws.open_search();
        ws.pick_search_hit(&hit);
        assert_eq!(ws.active_screen.get_untracked(), active_before);
        assert!(
            ws.search_visible.get_untracked(),
            "stale hits must not close the palette",
        );
    }

    // ── Sample project ──────────────────────────────────────────────────

    #[test]
    fn sample_project_exports_cleanly_with_navigation_and_handlers() {
        let project = sample_project();
        assert_eq!(project.screens.len(), 4);
        assert_eq!(project.screens[0].name, "Dashboard");
        assert!(project.screens[0].is_start);
        assert_eq!(project.screens[1].name, "Tasks");
        assert_eq!(project.screens[2].name, "Settings");
        assert_eq!(project.screens[3].name, "New Task");
        assert!(project.screens[3].presentation.is_overlay());

        assert_eq!(project.appearance_mode, AppearanceMode::Adaptive);
        assert_eq!(project.app_theme, AppTheme::Frosted);
        assert_eq!(project.dark_app_theme, Some(AppTheme::Obsidian));
        assert!(project.materials.contains_key("Surface Glass"));
        assert!(project.toast_reactions.contains_key("create_task"));
        assert!(project.toast_reactions.contains_key("save_settings"));
        assert!(
            project
                .confirmation_guards
                .contains_key("reset_preferences")
        );
        assert_eq!(project.keyboard_shortcuts.len(), 2);

        let generated = crate::export::generate(&project).expect("sample project must export");
        assert!(
            generated.ui_rs.contains("Screen::Dashboard")
                && generated.ui_rs.contains("Screen::Tasks")
                && generated.ui_rs.contains("Screen::Settings"),
            "all main screens must appear in generated ui.rs"
        );
        assert!(
            generated.ui_rs.contains("nav.push(Screen::Settings)"),
            "Dashboard should push Settings"
        );
        assert!(
            generated.ui_rs.contains("nav.push(Screen::Tasks)"),
            "Dashboard should push Tasks"
        );
        assert!(
            generated.ui_rs.contains("nav.set_root(Screen::Dashboard)"),
            "subscreens should reset back to Dashboard"
        );
        assert!(
            generated.ui_rs.contains("TextTier::Title"),
            "semantic TextTier typography should lower to theme tiers"
        );
        assert!(
            generated.app_rs.contains("pub fn create_task(")
                && generated.app_rs.contains("pub fn save_settings(")
                && generated.app_rs.contains("pub fn reset_preferences(")
                && generated
                    .app_rs
                    .contains("pub fn toggle_task(_state: &AppState, _id: String)")
                && generated
                    .app_rs
                    .contains("pub fn toggle_dashboard_task(_state: &AppState)"),
            "wired handlers should generate typed stubs in app.rs"
        );
        assert!(
            generated
                .app_rs
                .contains("#[derive(Clone, PartialEq)]\npub struct TaskItem")
                && generated
                    .app_rs
                    .contains("pub tasks: Signal<Vec<TaskItem>>")
                && generated.app_rs.contains("tasks: Signal::new(Vec::new())"),
            "Taskflow repeater collection should be signal-native with PartialEq item struct"
        );
        let normalized_ui: String = generated
            .ui_rs
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert!(
            normalized_ui.contains("state.tasks.get().iter()"),
            "Taskflow repeater should read state.tasks reactively"
        );
        assert!(
            generated
                .ui_rs
                .contains("pub new_task_title: TextFieldState")
                && generated
                    .ui_rs
                    .contains("pub new_task_notes: TextFieldState")
                && generated
                    .ui_rs
                    .contains("pub new_task_priority: Signal<Option<usize>>")
                && generated
                    .ui_rs
                    .contains("pub new_task_tag: Signal<Option<usize>>"),
            "New Task modal inputs should expose readable UiState field names"
        );
        assert_eq!(generated.crate_name, "taskflow");
        assert!(generated.cargo_toml.contains("name = \"taskflow\""));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn export_directory_remembers_colocated_relative_and_absolute_paths() {
        let ws = test_workspace();
        let project = Project::new("Order History");
        let file = ProjectFile::loaded(
            std::path::PathBuf::from("/tmp/studio/order-history.lumina"),
            &project,
        );
        ws.replace_project(project, file);

        // Exporting into the same directory as the `.lumina` file stores `"."`
        // and resolves back to the clean directory path (no trailing `/.`).
        ws.remember_export_directory("/tmp/studio");
        assert_eq!(
            ws.project.get_untracked().export.directory.as_deref(),
            Some(".")
        );
        ws.export_dialog.reset_for_project();
        ws.open_export();
        assert_eq!(ws.export_dialog.output_dir.get_untracked(), "/tmp/studio");

        // Exporting underneath the project file's parent stores a relative path.
        ws.remember_export_directory("/tmp/studio/crates/order-history");
        assert_eq!(
            ws.project.get_untracked().export.directory.as_deref(),
            Some("crates/order-history")
        );
        ws.export_dialog.reset_for_project();
        ws.open_export();
        assert_eq!(
            ws.export_dialog.output_dir.get_untracked(),
            "/tmp/studio/crates/order-history"
        );

        // Exporting outside the project file's parent stores the absolute path.
        ws.remember_export_directory("/tmp/other-root/order-history");
        assert_eq!(
            ws.project.get_untracked().export.directory.as_deref(),
            Some("/tmp/other-root/order-history")
        );
        ws.export_dialog.reset_for_project();
        ws.open_export();
        assert_eq!(
            ws.export_dialog.output_dir.get_untracked(),
            "/tmp/other-root/order-history"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn complete_export_colocates_unsaved_project_and_reopens_by_folder() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("lumina-colocate-test-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();

        let ws = test_workspace();
        let sample = sample_project();
        ws.replace_project(sample.clone(), ProjectFile::untitled(&sample));
        assert!(ws.file.borrow().path.is_none());

        let saved = ws
            .complete_export(&dir.to_string_lossy(), true)
            .expect("unsaved project should be saved into crate folder");
        assert_eq!(saved, dir.join("taskflow.lumina"));
        assert!(saved.is_file());
        assert!(
            !ws.is_dirty(),
            "co-located save should leave workspace clean"
        );
        assert_eq!(
            ws.project.get_untracked().export.directory.as_deref(),
            Some(".")
        );

        // A fresh workspace can reopen the crate folder directly and remembers
        // the crate folder as its export target.
        let ws2 = test_workspace();
        assert!(ws2.open_path_or_folder(&dir));
        assert_eq!(ws2.project.get_untracked().metadata.name, "Taskflow");
        assert_eq!(ws2.file.borrow().path.as_deref(), Some(saved.as_path()));
        ws2.open_export();
        assert_eq!(
            ws2.export_dialog.output_dir.get_untracked(),
            dir.to_string_lossy()
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sample_project_screens_fit_within_their_artboards() {
        use lumina::{TextMeasurer, ViewTree};
        use lumina_ui::theme::ObsidianTheme;

        struct CharMeasurer;
        impl TextMeasurer for CharMeasurer {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                let char_w = font_size * 0.55;
                let natural_w = text.chars().count() as f32 * char_w;
                match max_width {
                    Some(max_w) if max_w > 0.0 && natural_w > max_w => {
                        let lines = (natural_w / max_w).ceil().max(1.0);
                        (max_w, lines * line_height)
                    }
                    _ => (natural_w, line_height),
                }
            }
        }

        let viewports: &[(&str, f32, f32)] = &[
            ("Desktop", SAMPLE_SCREEN_WIDTH, SAMPLE_SCREEN_HEIGHT),
            ("Wide", 1280.0, 800.0),
            ("Mobile", 390.0, 844.0),
        ];

        let project = sample_project();
        let settings = Settings::default();
        let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let kbd = KeyboardDirectoryState::new();
        let ws = Workspace::new(project.clone(), prefs, kbd, settings);
        let theme = ObsidianTheme::new();

        for &(vp_name, vp_w, vp_h) in viewports {
            for (idx, screen) in project.screens.iter().enumerate() {
                ws.active_screen.set_unchecked(idx);
                let view = if screen.presentation.is_overlay() {
                    ws.project.update(|p| {
                        p.screens[idx].width = vp_w;
                        p.screens[idx].height = vp_h;
                    });
                    ws.canvas.build_active()
                } else {
                    ws.canvas.build(&screen.root, vp_w, vp_h, &theme)
                };
                let mut tree = ViewTree::new(view).expect("canvas tree");
                tree.compute_layout_with_text(1600.0, 1200.0, &mut CharMeasurer)
                    .expect("layout");

                let artboard_id = tree.find_view_by_key("artboard").expect("artboard");
                let ab = tree.get_bounds(artboard_id).expect("artboard bounds");
                assert!(
                    (ab.width - vp_w).abs() < 1.0 && (ab.height - vp_h).abs() < 1.0,
                    "screen '{}' ({vp_name}) artboard size mismatch: got {}x{}",
                    screen.name,
                    ab.width,
                    ab.height
                );

                // Controls inside a ScrollView may scroll vertically below the viewport;
                // every control must still fit horizontally inside the artboard, and
                // non-scrollable controls must fit vertically too.
                let mut scroll_ids = Vec::new();
                tree.for_each_view(|v| {
                    if v.a11y().role == Role::ScrollView {
                        scroll_ids.push(v.id());
                    }
                });
                let is_inside_scroll = |mut id: lumina::ViewId| -> bool {
                    while let Some(parent) = tree.find_parent(id) {
                        if scroll_ids.contains(&parent) {
                            return true;
                        }
                        id = parent;
                    }
                    false
                };

                let mut saw_breadcrumb = false;
                tree.for_each_view(|v| {
                    let role = v.a11y().role;
                    if role == Role::Navigation {
                        saw_breadcrumb = true;
                    }
                    if matches!(
                        role,
                        Role::Button
                            | Role::Checkbox
                            | Role::Switch
                            | Role::TextField
                            | Role::Slider
                            | Role::ComboBox
                            | Role::RadioButton
                            | Role::Link
                            | Role::Navigation
                    ) {
                        let b = tree.get_bounds(v.id()).expect("control bounds");
                        assert!(
                            b.x >= ab.x - 1.0 && b.x + b.width <= ab.x + ab.width + 1.0,
                            "screen '{}' ({vp_name}) control {:?} ({:?}) overflows artboard horizontally {:?}: got {:?}",
                            screen.name,
                            role,
                            v.a11y().label,
                            ab,
                            b
                        );
                        if !is_inside_scroll(v.id()) {
                            assert!(
                                b.y >= ab.y - 1.0 && b.y + b.height <= ab.y + ab.height + 1.0,
                                "screen '{}' ({vp_name}) control {:?} ({:?}) overflows artboard vertically {:?}: got {:?}",
                                screen.name,
                                role,
                                v.a11y().label,
                                ab,
                                b
                            );
                        }
                    }
                });

                if screen.name == "Tasks" {
                    if vp_name == "Mobile" {
                        assert!(
                            !saw_breadcrumb,
                            "Tasks breadcrumb must hide on Mobile to avoid clipping"
                        );
                    } else {
                        assert!(
                            saw_breadcrumb,
                            "Tasks breadcrumb should be visible on {vp_name}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn undo_after_add_screen_clamps_active_screen() {
        let ws = test_workspace();
        let initial_screens = ws.project.get_untracked().screens.len();
        ws.add_screen();
        assert_eq!(
            ws.project.get_untracked().screens.len(),
            initial_screens + 1
        );
        assert_eq!(ws.active_screen.get_untracked(), initial_screens);

        ws.undo();
        assert_eq!(ws.project.get_untracked().screens.len(), initial_screens);
        assert_eq!(
            ws.active_screen.get_untracked(),
            initial_screens - 1,
            "active_screen must clamp back into range after undoing Add Screen"
        );
    }

    #[test]
    fn undo_resyncs_app_theme_dropdown_index() {
        let ws = test_workspace();
        let original = ws.project.get_untracked().app_theme.index();
        let next = (original + 1) % AppTheme::ALL.len();
        ws.do_action(|p| {
            p.app_theme = AppTheme::from_index(next);
        });
        ws.app_theme_idx.set(Some(next));

        ws.undo();
        assert_eq!(ws.app_theme_idx.get_untracked(), Some(original));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn restore_snapshot_keeps_disk_baseline_dirty() {
        let ws = test_workspace();
        assert!(!ws.is_dirty());

        let older = Project::new("Older Snapshot");
        assert!(ws.restore_snapshot(older));
        assert!(
            ws.is_dirty(),
            "restoring an older snapshot must register as dirty until saved"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn startup_discovers_crashed_draft_supersedes_welcome_and_recovers() {
        let recovery_dir =
            std::env::temp_dir().join(format!("lumina-ws-recovery-e2e-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&recovery_dir).unwrap();

        // Simulate a crashed session with an unsaved untitled project.
        let mut crashed_project = Project::new("Crashed Draft");
        crashed_project.screens[0].name = "Recovered Home".to_string();
        {
            let mut crashed = crate::autosave::RecoveryStore::new(recovery_dir.clone());
            crashed.write_draft(&crashed_project, None).unwrap();
        }

        // Launch a new workspace pointing at the same recovery dir.
        let settings = Settings::default();
        let prefs = PreferencesState::new(&settings, LiveAppearance::from_settings(&settings));
        let ws = Workspace::new_with_recovery_store(
            Project::new("Untitled"),
            prefs,
            KeyboardDirectoryState::new(),
            settings,
            crate::autosave::RecoveryStore::new(recovery_dir.clone()),
        );

        assert!(ws.recovery_dialog.visible.get_untracked());
        assert!(
            !ws.welcome.visible.get_untracked(),
            "Welcome should stay suppressed while recovery dialog is open"
        );
        assert_eq!(ws.recoverable_count.get_untracked(), 1);

        let entry = ws.recovery_dialog.entries.get_untracked()[0].clone();
        assert!(ws.recover_entry_confirmed(entry.clone()));
        assert_eq!(ws.project.get_untracked().metadata.name, "Crashed Draft");
        assert_eq!(ws.project.get_untracked().screens[0].name, "Recovered Home");
        assert!(
            ws.is_dirty(),
            "recovered untitled project must stay dirty until saved"
        );
        assert!(
            ws.autosave_saved_at.get_untracked().is_some(),
            "active session must immediately re-protect recovered work"
        );
        assert!(
            !entry.path.exists(),
            "old crashed draft should be removed once active session protects it"
        );
        assert_eq!(ws.recoverable_count.get_untracked(), 0);

        // Saving to disk clears the active session's draft and dirty indicator.
        let save_path = recovery_dir.join("SavedRecovered.lumina");
        assert!(ws.write_to(&save_path));
        assert!(!ws.is_dirty());
        assert!(ws.autosave_saved_at.get_untracked().is_none());
        assert!(!ws.autosave.borrow().store().session_draft_path().exists());

        let _ = std::fs::remove_dir_all(&recovery_dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn autosave_tick_writes_after_debounce_and_clears_on_undo_to_clean() {
        let ws = test_workspace();
        let t0 = web_time::Instant::now();

        // Mutate the project via an undoable edit.
        ws.do_action(|p| {
            p.metadata.name = "Edited".to_string();
        });
        assert!(ws.is_dirty());

        // First tick observes the edit; 4s later still debouncing; 5s later flushes.
        ws.tick_autosave_at(t0);
        assert!(ws.autosave_saved_at.get_untracked().is_none());
        ws.tick_autosave_at(t0 + std::time::Duration::from_secs(4));
        assert!(ws.autosave_saved_at.get_untracked().is_none());
        ws.tick_autosave_at(t0 + std::time::Duration::from_secs(5));
        assert!(ws.autosave_saved_at.get_untracked().is_some());
        let draft_path = ws.autosave.borrow().store().session_draft_path();
        assert!(draft_path.exists());

        // Undo back to clean baseline removes the draft on next tick.
        ws.undo();
        assert!(!ws.is_dirty());
        ws.tick_autosave_at(t0 + std::time::Duration::from_secs(6));
        assert!(ws.autosave_saved_at.get_untracked().is_none());
        assert!(!draft_path.exists());

        let _ = std::fs::remove_dir_all(ws.autosave.borrow().store().dir());
    }

    #[test]
    fn add_overlay_screen_appends_activates_and_is_undoable() {
        let ws = test_workspace();
        let initial_len = ws.project.get_untracked().screens.len();
        ws.add_overlay_screen(crate::description::ScreenPresentation::sheet());
        let proj = ws.project.get_untracked();
        assert_eq!(proj.screens.len(), initial_len + 1);
        let added = proj.screens.last().unwrap();
        assert!(added.is_overlay());
        assert!(matches!(
            added.presentation,
            crate::description::ScreenPresentation::Sheet { .. }
        ));
        assert_eq!(ws.active_screen.get_untracked(), initial_len);
        assert!(ws.undo.borrow().can_undo());

        ws.undo();
        assert_eq!(ws.project.get_untracked().screens.len(), initial_len);
    }

    #[test]
    fn switching_screen_presets_fits_and_centers_canvas_and_undo_restores() {
        use lumina::{InteractionContext, PointerEvent, PointerEventKind, Role, ViewTree};

        lumina_ui::reset_build_ids();
        let ws = test_workspace();
        let (vw, vh) = (1000.0, 800.0);
        ws.canvas.center_in_viewport(vw, vh);

        let expected_fit = |w: f32, h: f32| -> (f32, f32, f32) {
            let z = ((vw - 64.0) / w).min((vh - 64.0) / h).min(1.0);
            (z, (vw - w * z) / 2.0, (vh - h * z) / 2.0)
        };
        let assert_fitted = |w: f32, h: f32| {
            let (ez, ex, ey) = expected_fit(w, h);
            assert!(
                (ws.canvas.zoom.get_untracked() - ez).abs() < 0.001,
                "expected zoom {ez}, got {}",
                ws.canvas.zoom.get_untracked()
            );
            assert!((ws.canvas.pan_x.get_untracked() - ex).abs() < 0.01);
            assert!((ws.canvas.pan_y.get_untracked() - ey).abs() < 0.01);
        };

        let click_preset = |name: &str| {
            let root = View::new()
                .style(Style::new().width(300.0).height(900.0))
                .child(ws.inspector.build());
            let mut tree = ViewTree::new(root).expect("inspector view");
            tree.compute_layout(300.0, 900.0).expect("layout");
            let mut btn_bounds = None;
            tree.for_each_view(|v| {
                if v.a11y().role == Role::RadioButton && v.a11y().label.as_deref() == Some(name) {
                    btn_bounds = tree.get_bounds(v.id());
                }
            });
            let btn = btn_bounds.unwrap_or_else(|| panic!("{name} preset button"));
            let mut ctx = InteractionContext::new();
            let click = PointerEvent::new(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Down);
            tree.handle_pointer_event(&mut ctx, click, PointerEventKind::Up);
        };

        // Switch to Mobile (390×844) — fits vertically in 800px viewport and centers.
        ws.canvas.zoom.set(1.5);
        ws.canvas.pan_x.set(10.0);
        ws.canvas.pan_y.set(10.0);
        click_preset("Mobile");
        assert_fitted(390.0, 844.0);

        // Switch to Wide (1280×800) — fits horizontally in 1000px viewport and centers.
        click_preset("Wide");
        assert_fitted(1280.0, 800.0);

        // Pan/zoom away and click already-active Wide — re-fits & centers without adding an undo step.
        let depth_before = ws.undo.borrow().undo_depth();
        ws.canvas.zoom.set(1.5);
        ws.canvas.pan_x.set(123.0);
        ws.canvas.pan_y.set(-45.0);
        click_preset("Wide");
        assert_eq!(ws.undo.borrow().undo_depth(), depth_before);
        assert_fitted(1280.0, 800.0);

        // Switch to Desktop (880×620) — fits at 100% and centers.
        click_preset("Desktop");
        assert_fitted(880.0, 620.0);

        // Undo back to Wide — fits and centers Wide.
        ws.undo();
        assert_fitted(1280.0, 800.0);

        // Redo back to Desktop — fits and centers Desktop.
        ws.redo();
        assert_fitted(880.0, 620.0);

        // Undoing a non-resize edit preserves zoom and pan.
        ws.do_action(|p| {
            p.metadata.name = "Renamed".into();
        });
        ws.canvas.zoom.set(1.25);
        ws.canvas.pan_x.set(77.0);
        ws.canvas.pan_y.set(33.0);
        ws.undo();
        assert_eq!(ws.canvas.zoom.get_untracked(), 1.25);
        assert_eq!(ws.canvas.pan_x.get_untracked(), 77.0);
        assert_eq!(ws.canvas.pan_y.get_untracked(), 33.0);
    }

    #[test]
    fn toggling_design_lint_panel_animates_vertical_split_smoothly() {
        use lumina::InteractionContext;

        struct ApproxText;
        impl lumina::TextMeasurer for ApproxText {
            fn measure_text(
                &mut self,
                text: &str,
                font_size: f32,
                line_height: f32,
                _max_width: Option<f32>,
                _font_weight: Option<u16>,
                _font_family: Option<&str>,
            ) -> (f32, f32) {
                (
                    text.len() as f32 * font_size * 0.5,
                    line_height.max(font_size),
                )
            }
        }

        let ws = test_workspace();
        let build_root = || {
            lumina_ui::reset_build_ids();
            View::new()
                .style(Style::new().size(1280.0, 800.0).column())
                .child(ws.build())
        };

        let slot_key = format!("__split_second_px2_{:?}", ws.lint_panel.drawer_height.id());
        let mut ctx = InteractionContext::new();
        let mut tree = lumina::ViewTree::new(build_root()).expect("workspace tree");
        let dt = 1.0 / 60.0;
        ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
            .expect("initial");

        let slot_height = |tree: &lumina::ViewTree| {
            tree.get_bounds(tree.find_view_by_key(&slot_key).expect("lint split slot"))
                .expect("slot bounds")
                .height
        };
        assert_eq!(
            slot_height(&tree),
            0.0,
            "lint panel starts collapsed at 0px"
        );
        assert!(
            tree.get_style(tree.find_view_by_key(&slot_key).unwrap())
                .unwrap()
                .inert,
            "collapsed lint slot must be inert"
        );

        // Open the Design Lint drawer and step frames: height must interpolate smoothly.
        ws.lint_panel.open.set(true);
        tree.set_root(build_root()).expect("update open");
        let mut heights = Vec::new();
        for _ in 0..45 {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("step open");
            heights.push(slot_height(&tree));
        }
        assert!(
            heights.iter().any(|&h| h > 10.0 && h < 200.0),
            "expected intermediate animated heights while opening, got: {heights:?}"
        );
        let settled_open = *heights.last().unwrap();
        assert!(
            (settled_open - 220.0).abs() < 4.0,
            "expected open drawer to settle near 220px, got {settled_open}"
        );

        // Close the drawer and step frames: height must spring smoothly back to 0px.
        ws.lint_panel.open.set(false);
        tree.set_root(build_root()).expect("update close");
        let mut close_heights = Vec::new();
        for _ in 0..45 {
            ctx.layout_frame(&mut tree, 1280.0, 800.0, dt, &mut ApproxText)
                .expect("step close");
            close_heights.push(slot_height(&tree));
        }
        assert!(
            close_heights.iter().any(|&h| h > 10.0 && h < 200.0),
            "expected intermediate animated heights while closing, got: {close_heights:?}"
        );
        let settled_closed = *close_heights.last().unwrap();
        assert!(
            settled_closed < 1.0,
            "expected closed drawer to settle at 0px, got {settled_closed}"
        );
    }
}
