//! Curated starter project templates for Welcome, `File → New from Template`,
//! and the Command Palette.
//!
//! Each template produces a clean, responsive, accessible [`Project`] ready to
//! customize and export to standalone Rust.

use crate::description::{
    AlertVariant, AlignItems, AppTheme, AppearanceMode, BadgeVariant, ButtonVariant,
    ConfirmationGuard, Dimension, Edges, EventAction, GuardVariant, JustifyContent, NavMode,
    NodeStyle, Project, Screen, ScreenPresentation, SkeletonShape, TableColumnDef, TextTier,
    ToastActionConfig, ToastReaction, ToastVariant, ValidationRule, ValidationTrigger,
    ValidationType, Widget, WidgetNode, WindowBackdrop, WindowChrome,
};

/// Metadata describing a built-in starter project template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectTemplateInfo {
    /// Stable identifier used by `Workspace::open_template` and Command Palette.
    pub id: &'static str,
    /// Plain-language display name shown in Welcome and File menu.
    pub name: &'static str,
    /// Short one-line summary of what the template contains.
    pub summary: &'static str,
}

/// All curated starter templates in display order.
pub const TEMPLATES: &[ProjectTemplateInfo] = &[
    ProjectTemplateInfo {
        id: "desktop-sidebar",
        name: "Desktop Sidebar App",
        summary: "Persistent sidebar shell, unified titlebar, and empty state",
    },
    ProjectTemplateInfo {
        id: "settings",
        name: "Settings & Preferences",
        summary: "Segmented view switcher, toggles, sliders, and status alert",
    },
    ProjectTemplateInfo {
        id: "auth-flow",
        name: "Sign In & Onboarding",
        summary: "Validated password form, recovery modal, and welcome screen",
    },
    ProjectTemplateInfo {
        id: "dashboard",
        name: "Data Dashboard",
        summary: "KPI cards, clearable search bar, sortable table, and loading state",
    },
];

/// Instantiates a fresh [`Project`] for `template_id`, or returns `None` if unknown.
pub fn build_template(template_id: &str) -> Option<Project> {
    match template_id {
        "desktop-sidebar" => Some(desktop_sidebar_template()),
        "settings" => Some(settings_template()),
        "auth-flow" => Some(auth_flow_template()),
        "dashboard" => Some(dashboard_template()),
        _ => None,
    }
}

fn plain_text_input(placeholder: &str, value: &str) -> Widget {
    Widget::TextInput {
        placeholder: placeholder.into(),
        value: value.into(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: false,
        leading_icon: None,
    }
}

fn with_action(mut node: WidgetNode, event: &str, action: EventAction) -> WidgetNode {
    node.events.insert(event.to_string(), action);
    node
}

fn make_screen(name: &str, root: WidgetNode, width: f32, height: f32) -> Screen {
    let mut screen = Screen::new(name);
    screen.root = root;
    screen.width = width;
    screen.height = height;
    screen
}

// =============================================================================
// 1. Desktop Sidebar App
// =============================================================================

fn desktop_sidebar_template() -> Project {
    let mut project = Project::new("Workspace App");
    project.metadata.description =
        "Desktop application shell with persistent sidebar navigation and routed views.".into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);
    project.window_chrome = WindowChrome {
        unified_titlebar: true,
        traffic_light_inset: None,
        backdrop: WindowBackdrop::UnderWindow,
        floating_utility: false,
    };

    // Persistent App Shell with sidebar + RouteOutlet.
    let shell_root = WidgetNode::new(Widget::HStack { gap: Some(0.0) })
        .with_name("App Shell")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Sidebar")
                .with_style(NodeStyle {
                    width: Some(Dimension::Px(220.0)),
                    height: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Individual {
                        top: 44.0,
                        right: 16.0,
                        bottom: 16.0,
                        left: 16.0,
                    }),
                    flex_shrink: Some(0.0),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::VStack { gap: Some(10.0) })
                        .with_name("Sidebar Nav")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            height: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        })
                        .with_children(vec![
                            WidgetNode::new(Widget::Label {
                                text: "Workspace".into(),
                            })
                            .with_name("App Brand")
                            .with_style(NodeStyle {
                                text_tier: Some(TextTier::Subheading),
                                ..Default::default()
                            }),
                            WidgetNode::new(Widget::Divider {
                                vertical: false,
                                thickness: None,
                                color: None,
                            }),
                            with_action(
                                WidgetNode::new(Widget::Button {
                                    text: "Overview".into(),
                                    variant: ButtonVariant::Ghost,
                                    icon: Some("lucide:home".into()),
                                })
                                .with_name("Nav Overview")
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    justify_content: Some(JustifyContent::Start),
                                    ..Default::default()
                                }),
                                "on_click",
                                EventAction::NavigateTo {
                                    screen: "Overview".into(),
                                    mode: NavMode::Reset,
                                    transition: None,
                                },
                            ),
                            with_action(
                                WidgetNode::new(Widget::Button {
                                    text: "Projects".into(),
                                    variant: ButtonVariant::Ghost,
                                    icon: Some("lucide:folder".into()),
                                })
                                .with_name("Nav Projects")
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    justify_content: Some(JustifyContent::Start),
                                    ..Default::default()
                                }),
                                "on_click",
                                EventAction::NavigateTo {
                                    screen: "Projects".into(),
                                    mode: NavMode::Reset,
                                    transition: None,
                                },
                            ),
                            WidgetNode::new(Widget::Spacer { min_size: None }),
                            WidgetNode::new(Widget::Button {
                                text: "New Project".into(),
                                variant: ButtonVariant::Primary,
                                icon: Some("lucide:plus".into()),
                            })
                            .with_name("Create Action")
                            .with_event("on_click", "create_project"),
                        ]),
                ]),
            WidgetNode::new(Widget::RouteOutlet)
                .with_name("Content Outlet")
                .with_style(NodeStyle {
                    flex_grow: Some(1.0),
                    height: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                }),
        ]);
    let mut shell = make_screen("Shell", shell_root, 960.0, 640.0);
    shell.is_shell = true;

    let overview_root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Overview Page")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::Label {
                text: "Overview".into(),
            })
            .with_name("Page Heading")
            .with_style(NodeStyle {
                text_tier: Some(TextTier::Title),
                ..Default::default()
            }),
            WidgetNode::new(Widget::Alert {
                title: Some("Ready to customize".into()),
                message: "Edit this layout, wire events, and export standalone Rust code.".into(),
                variant: AlertVariant::Info,
            })
            .with_name("Welcome Banner"),
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Summary Cards")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_children(vec![
                    metric_card("Active Projects", "12", "Updated today"),
                    metric_card("Open Reviews", "4", "2 awaiting feedback"),
                ]),
        ]);
    let mut overview = make_screen("Overview", overview_root, 960.0, 640.0);
    overview.is_start = true;
    overview.use_shell = true;

    let mut projects_empty = WidgetNode::new(Widget::EmptyState {
        title: "No projects yet".into(),
        description: Some("Create your first project to organize documents and milestones.".into()),
        icon: Some("lucide:folder".into()),
        action_label: Some("Create Project".into()),
    })
    .with_name("Projects Empty")
    .with_event("on_click", "create_project");
    projects_empty.states.insert(
        "loading".into(),
        WidgetNode::new(Widget::Skeleton {
            lines: 4,
            shape: SkeletonShape::Lines,
        })
        .with_name("Projects Loading"),
    );

    let projects_root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Projects Page")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::Label {
                text: "Projects".into(),
            })
            .with_name("Projects Heading")
            .with_style(NodeStyle {
                text_tier: Some(TextTier::Title),
                ..Default::default()
            }),
            projects_empty,
        ]);
    let mut projects = make_screen("Projects", projects_root, 960.0, 640.0);
    projects.use_shell = true;

    project.screens = vec![shell, overview, projects];
    project
}

// =============================================================================
// 2. Settings & Preferences
// =============================================================================

fn settings_template() -> Project {
    let mut project = Project::new("Preferences");
    project.metadata.description =
        "Clean desktop settings screen with appearance controls, toggles, and sliders.".into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);
    project.toast_reactions.insert(
        "reset_preferences".into(),
        ToastReaction {
            text: "Preferences reset to defaults".into(),
            variant: ToastVariant::Warning,
            duration_secs: 4.0,
            action: Some(ToastActionConfig {
                label: "Undo".into(),
                event: "undo_reset_preferences".into(),
            }),
        },
    );
    project.confirmation_guards.insert(
        "reset_preferences".into(),
        ConfirmationGuard {
            title: "Reset Preferences?".into(),
            message: "Restore all settings to their factory defaults.".into(),
            variant: GuardVariant::Confirm,
            confirm_label: Some("Reset".into()),
            cancel_label: Some("Cancel".into()),
            destructive: true,
            cancel_event: None,
        },
    );

    let root = WidgetNode::new(Widget::VStack { gap: Some(20.0) })
        .with_name("Settings Root")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(28.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Settings Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::Label {
                        text: "Preferences".into(),
                    })
                    .with_name("Title")
                    .with_style(NodeStyle {
                        text_tier: Some(TextTier::Title),
                        ..Default::default()
                    }),
                    WidgetNode::new(Widget::SegmentedControl {
                        options: vec!["General".into(), "Appearance".into(), "Sync".into()],
                        selected: 0,
                        full_width: false,
                        label: Some("Settings section".into()),
                        option_icons: vec![
                            Some("lucide:settings".into()),
                            Some("lucide:palette".into()),
                            Some("lucide:refresh".into()),
                        ],
                        icon_only: false,
                    })
                    .with_name("Section Switcher"),
                ]),
            WidgetNode::new(Widget::Alert {
                title: None,
                message: "Preferences save automatically across sessions.".into(),
                variant: AlertVariant::Success,
            })
            .with_name("Sync Notice"),
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("General Card")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Uniform(20.0)),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::VStack { gap: Some(14.0) })
                        .with_name("Settings Fields")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        })
                        .with_children(vec![
                            WidgetNode::new(Widget::Toggle {
                                label: "Launch on system startup".into(),
                                on: true,
                            })
                            .with_name("Startup Toggle"),
                            WidgetNode::new(Widget::Toggle {
                                label: "Check for updates automatically".into(),
                                on: true,
                            })
                            .with_name("Updates Toggle"),
                            WidgetNode::new(Widget::Divider {
                                vertical: false,
                                thickness: None,
                                color: None,
                            }),
                            WidgetNode::new(Widget::Label {
                                text: "Editor Font Size".into(),
                            })
                            .with_name("Font Size Label")
                            .with_style(NodeStyle {
                                text_tier: Some(TextTier::Subheading),
                                ..Default::default()
                            }),
                            WidgetNode::new(Widget::Slider {
                                min: 11.0,
                                max: 22.0,
                                value: 14.0,
                                step: Some(1.0),
                            })
                            .with_name("Font Size Slider")
                            .with_style(NodeStyle {
                                min_height: Some(Dimension::Px(24.0)),
                                ..Default::default()
                            }),
                        ]),
                ]),
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_name("Footer Actions")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    justify_content: Some(JustifyContent::End),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::Button {
                        text: "Reset Defaults".into(),
                        variant: ButtonVariant::Secondary,
                        icon: None,
                    })
                    .with_name("Reset Button")
                    .with_event("on_click", "reset_preferences"),
                    WidgetNode::new(Widget::Button {
                        text: "Done".into(),
                        variant: ButtonVariant::Primary,
                        icon: None,
                    })
                    .with_name("Save Button")
                    .with_event("on_click", "save_preferences"),
                ]),
        ]);

    let mut screen = make_screen("Preferences", root, 760.0, 560.0);
    screen.is_start = true;
    project.screens = vec![screen];
    project
}

// =============================================================================
// 3. Sign In & Onboarding
// =============================================================================

fn auth_flow_template() -> Project {
    let mut project = Project::new("Account Flow");
    project.metadata.description =
        "Validated sign-in form with password reveal, recovery modal, and onboarding screen."
            .into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);

    let mut email_input = WidgetNode::new(Widget::TextInput {
        placeholder: "name@company.com".into(),
        value: String::new(),
        spellcheck: false,
        password: false,
        reveal_toggle: false,
        clearable: true,
        leading_icon: Some("lucide:user".into()),
    })
    .with_name("Email Field");
    email_input.validation = vec![
        ValidationRule {
            rule: ValidationType::Required,
            message: "Enter your email address.".into(),
        },
        ValidationRule {
            rule: ValidationType::Email,
            message: "Enter a valid email address.".into(),
        },
    ];
    email_input.validation_trigger = ValidationTrigger::OnBlur;

    let mut password_input = WidgetNode::new(Widget::TextInput {
        placeholder: "Enter your password".into(),
        value: String::new(),
        spellcheck: false,
        password: true,
        reveal_toggle: true,
        clearable: false,
        leading_icon: Some("lucide:lock".into()),
    })
    .with_name("Password Field");
    password_input.validation = vec![ValidationRule {
        rule: ValidationType::MinLength { min: 8 },
        message: "Password must be at least 8 characters.".into(),
    }];
    password_input.validation_trigger = ValidationTrigger::OnSubmit;

    let sign_in_root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Sign In Root")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            align_items: Some(AlignItems::Center),
            justify_content: Some(JustifyContent::Center),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::Panel { glass: None })
                .with_name("Sign In Card")
                .with_style(NodeStyle {
                    width: Some(Dimension::Px(380.0)),
                    padding: Some(Edges::Uniform(24.0)),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::VStack { gap: Some(14.0) })
                        .with_name("Sign In Form")
                        .with_style(NodeStyle {
                            width: Some(Dimension::Percent(100.0)),
                            ..Default::default()
                        })
                        .with_children(vec![
                            WidgetNode::new(Widget::Label {
                                text: "Sign in to your account".into(),
                            })
                            .with_name("Sign In Heading")
                            .with_style(NodeStyle {
                                text_tier: Some(TextTier::Heading),
                                ..Default::default()
                            }),
                            email_input,
                            password_input,
                            WidgetNode::new(Widget::Checkbox {
                                label: "Keep me signed in".into(),
                                checked: true,
                            })
                            .with_name("Remember Me"),
                            with_action(
                                WidgetNode::new(Widget::Button {
                                    text: "Sign In".into(),
                                    variant: ButtonVariant::Primary,
                                    icon: None,
                                })
                                .with_name("Sign In Button")
                                .with_style(NodeStyle {
                                    width: Some(Dimension::Percent(100.0)),
                                    ..Default::default()
                                }),
                                "on_click",
                                EventAction::NavigateTo {
                                    screen: "Welcome".into(),
                                    mode: NavMode::Replace,
                                    transition: None,
                                },
                            ),
                            with_action(
                                WidgetNode::new(Widget::Button {
                                    text: "Forgot password?".into(),
                                    variant: ButtonVariant::Ghost,
                                    icon: None,
                                })
                                .with_name("Forgot Password Button"),
                                "on_click",
                                EventAction::PresentOverlay {
                                    screen: "Reset Password".into(),
                                    presentation: None,
                                },
                            ),
                        ]),
                ]),
        ]);
    let mut sign_in = make_screen("Sign In", sign_in_root, 840.0, 600.0);
    sign_in.is_start = true;

    let reset_root = WidgetNode::new(Widget::VStack { gap: Some(14.0) })
        .with_name("Reset Modal")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(20.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::Label {
                text: "Reset your password".into(),
            })
            .with_name("Reset Title")
            .with_style(NodeStyle {
                text_tier: Some(TextTier::Heading),
                ..Default::default()
            }),
            WidgetNode::new(plain_text_input("Account email", ""))
                .with_name("Recovery Email")
                .with_validation(vec![
                    ValidationRule {
                        rule: ValidationType::Required,
                        message: "Enter your account email.".into(),
                    },
                    ValidationRule {
                        rule: ValidationType::Email,
                        message: "Enter a valid email address.".into(),
                    },
                ]),
            WidgetNode::new(Widget::HStack { gap: Some(8.0) })
                .with_name("Reset Buttons")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    justify_content: Some(JustifyContent::End),
                    ..Default::default()
                })
                .with_children(vec![
                    with_action(
                        WidgetNode::new(Widget::Button {
                            text: "Cancel".into(),
                            variant: ButtonVariant::Secondary,
                            icon: None,
                        })
                        .with_name("Cancel Reset"),
                        "on_click",
                        EventAction::DismissOverlay,
                    ),
                    with_action(
                        WidgetNode::new(Widget::Button {
                            text: "Send Link".into(),
                            variant: ButtonVariant::Primary,
                            icon: None,
                        })
                        .with_name("Send Reset Link"),
                        "on_click",
                        EventAction::DismissOverlay,
                    ),
                ]),
        ]);
    let mut reset = make_screen("Reset Password", reset_root, 420.0, 220.0);
    reset.presentation = ScreenPresentation::Modal {
        max_width: Some(420.0),
        max_height: None,
    };

    let welcome_root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Onboarding Root")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(32.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::EmptyState {
                title: "Welcome aboard".into(),
                description: Some(
                    "Your workspace is configured and ready. Start exploring right away.".into(),
                ),
                icon: Some("lucide:checkmark".into()),
                action_label: Some("Open Dashboard".into()),
            })
            .with_name("Onboarding Hero")
            .with_event("on_click", "finish_onboarding"),
        ]);
    let welcome = make_screen("Welcome", welcome_root, 840.0, 600.0);

    project.screens = vec![sign_in, reset, welcome];
    project
}

// =============================================================================
// 4. Data Dashboard
// =============================================================================

fn dashboard_template() -> Project {
    let mut project = Project::new("Analytics Dashboard");
    project.metadata.description =
        "Data-focused dashboard with KPI cards, clearable search, sortable table, and loading states."
            .into();
    project.appearance_mode = AppearanceMode::Adaptive;
    project.app_theme = AppTheme::Frosted;
    project.dark_app_theme = Some(AppTheme::Obsidian);

    let mut name_col = TableColumnDef::new("Service", 180.0);
    name_col.sortable = true;
    name_col.resizable = true;
    let mut status_col = TableColumnDef::new("Status", 120.0);
    status_col.sortable = true;
    let mut latency_col = TableColumnDef::new("Latency", 120.0);
    latency_col.sortable = true;
    latency_col.resizable = true;

    let mut table_node = WidgetNode::new(Widget::Table {
        columns: vec![name_col, status_col, latency_col],
        row_count: 5,
        striped: true,
    })
    .with_name("Metrics Table");
    table_node.states.insert(
        "loading".into(),
        WidgetNode::new(Widget::Skeleton {
            lines: 5,
            shape: SkeletonShape::Lines,
        })
        .with_name("Table Loading"),
    );
    table_node.states.insert(
        "error".into(),
        WidgetNode::new(Widget::ErrorState {
            title: "Could not load telemetry".into(),
            description: Some("The metrics endpoint timed out. Retry to reconnect.".into()),
            retry_label: Some("Retry".into()),
        })
        .with_name("Table Error"),
    );

    let root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
        .with_name("Dashboard Root")
        .with_style(NodeStyle {
            width: Some(Dimension::Percent(100.0)),
            height: Some(Dimension::Percent(100.0)),
            padding: Some(Edges::Uniform(24.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Dashboard Header")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    justify_content: Some(JustifyContent::SpaceBetween),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::Label {
                        text: "System Telemetry".into(),
                    })
                    .with_name("Dashboard Title")
                    .with_style(NodeStyle {
                        text_tier: Some(TextTier::Title),
                        ..Default::default()
                    }),
                    WidgetNode::new(Widget::Badge {
                        text: "Live".into(),
                        variant: BadgeVariant::Success,
                    })
                    .with_name("Live Badge"),
                ]),
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("KPI Row")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_children(vec![
                    metric_card("Requests / sec", "14,820", "+6.4% vs last hour"),
                    metric_card("Error Rate", "0.02%", "Within target budget"),
                    metric_card("p95 Latency", "18.4 ms", "All regions healthy"),
                ]),
            WidgetNode::new(Widget::HStack { gap: Some(12.0) })
                .with_name("Filter Bar")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    align_items: Some(AlignItems::Center),
                    ..Default::default()
                })
                .with_children(vec![
                    WidgetNode::new(Widget::TextInput {
                        placeholder: "Filter services\u{2026}".into(),
                        value: String::new(),
                        spellcheck: false,
                        password: false,
                        reveal_toggle: false,
                        clearable: true,
                        leading_icon: Some("lucide:search".into()),
                    })
                    .with_name("Service Search")
                    .with_style(NodeStyle {
                        flex_grow: Some(1.0),
                        ..Default::default()
                    }),
                    WidgetNode::new(Widget::Button {
                        text: "Refresh".into(),
                        variant: ButtonVariant::Secondary,
                        icon: Some("lucide:refresh".into()),
                    })
                    .with_name("Refresh Button")
                    .with_event("on_click", "refresh_metrics"),
                ]),
            WidgetNode::new(Widget::ProgressBar {
                value: 0.0,
                label: Some("Syncing telemetry".into()),
                indeterminate: true,
            })
            .with_name("Sync Progress"),
            table_node,
        ]);

    let mut screen = make_screen("Dashboard", root, 960.0, 680.0);
    screen.is_start = true;
    project.screens = vec![screen];
    project
}

fn metric_card(title: &str, value: &str, footnote: &str) -> WidgetNode {
    WidgetNode::new(Widget::Panel { glass: None })
        .with_name(title)
        .with_style(NodeStyle {
            flex_grow: Some(1.0),
            padding: Some(Edges::Uniform(16.0)),
            ..Default::default()
        })
        .with_children(vec![
            WidgetNode::new(Widget::VStack { gap: Some(6.0) }).with_children(vec![
                WidgetNode::new(Widget::Label { text: title.into() }).with_style(NodeStyle {
                    text_tier: Some(TextTier::Caption),
                    ..Default::default()
                }),
                WidgetNode::new(Widget::Label { text: value.into() }).with_style(NodeStyle {
                    text_tier: Some(TextTier::Heading),
                    ..Default::default()
                }),
                WidgetNode::new(Widget::Label {
                    text: footnote.into(),
                })
                .with_style(NodeStyle {
                    text_tier: Some(TextTier::Caption),
                    ..Default::default()
                }),
            ]),
        ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_starter_templates_validate_and_export_cleanly() {
        for info in TEMPLATES {
            let proj = build_template(info.id).expect("template must exist");
            assert_eq!(
                crate::validation::validate(&proj),
                Ok(()),
                "template '{}' failed validation",
                info.id
            );
            let exported = crate::export::generate(&proj)
                .unwrap_or_else(|e| panic!("template '{}' failed export: {e}", info.id));
            assert!(
                !exported.ui_rs.is_empty() && !exported.main_rs.is_empty(),
                "template '{}' produced empty export",
                info.id
            );
            assert!(
                !exported.ui_rs.contains("IconSource::glyph("),
                "template '{}' referenced an unbundled icon name:\n{}",
                info.id,
                exported.ui_rs
            );
            let lint = crate::design_lint::evaluate_project(&proj, None);
            let problems: Vec<_> = lint
                .active_issues()
                .map(|i| {
                    format!(
                        "{:?}: {} ({})",
                        i.severity,
                        i.summary,
                        i.target.display_location()
                    )
                })
                .collect();
            assert!(
                problems.is_empty(),
                "template '{}' has design lint issues: {problems:#?}",
                info.id
            );
        }
    }

    #[test]
    fn v042_parity_widgets_and_fields_roundtrip_json_and_export_cleanly() {
        // Exercise all four new content-pattern widgets plus every new 0.4.1/0.4.2 control field.
        let mut proj = Project::new("Parity Check");
        let mut col = TableColumnDef::new("Metric", 160.0);
        col.sortable = true;
        col.resizable = true;

        proj.screens[0].root.children = vec![
            WidgetNode::new(Widget::Alert {
                title: Some("Heads up".into()),
                message: "Maintenance tonight.".into(),
                variant: AlertVariant::Warning,
            }),
            WidgetNode::new(Widget::EmptyState {
                title: "Nothing here".into(),
                description: Some("Add your first item.".into()),
                icon: Some("lucide:folder".into()),
                action_label: Some("Add Item".into()),
            })
            .with_event("on_click", "add_item"),
            WidgetNode::new(Widget::ErrorState {
                title: "Sync failed".into(),
                description: Some("Check your connection.".into()),
                retry_label: Some("Try Again".into()),
            })
            .with_event("on_click", "retry_sync"),
            WidgetNode::new(Widget::Skeleton {
                lines: 3,
                shape: SkeletonShape::Block,
            }),
            WidgetNode::new(Widget::SegmentedControl {
                options: vec!["List".into(), "Grid".into()],
                selected: 0,
                full_width: false,
                label: Some("Layout".into()),
                option_icons: vec![
                    Some("lucide:list-view".into()),
                    Some("lucide:grid-view".into()),
                ],
                icon_only: true,
            }),
            WidgetNode::new(Widget::TextInput {
                placeholder: "Secret".into(),
                value: String::new(),
                spellcheck: false,
                password: true,
                reveal_toggle: true,
                clearable: true,
                leading_icon: Some("lucide:lock".into()),
            }),
            WidgetNode::new(Widget::ProgressBar {
                value: 0.0,
                label: Some("Loading".into()),
                indeterminate: true,
            }),
            WidgetNode::new(Widget::Table {
                columns: vec![col],
                row_count: 4,
                striped: true,
            }),
        ];

        // JSON roundtrip preserves every new widget and field.
        let json = serde_json::to_string(&proj).expect("serialize");
        let parsed: Project = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.screens[0].root.children.len(), 8);
        assert_eq!(crate::validation::validate(&parsed), Ok(()));

        // Standalone Rust export emits every new widget and builder method cleanly.
        let exported = crate::export::generate(&parsed).expect("export");
        assert!(
            !exported.ui_rs.contains("IconSource::glyph("),
            "every bundled lucide icon should lower to IconSource::Svg"
        );
        for needle in [
            "alert(\"Heads up\")",
            "empty_state(\"Nothing here\")",
            "error_state(\"Sync failed\")",
            "skeleton_block(",
            ".icon_only(true)",
            "ImeContentKind::Password",
            ".reveal(",
            ".clearable(true)",
            "IconSource::Svg(ASSET_ICON_LUCIDE_LOCK)",
            "IconSource::Svg(ASSET_ICON_LUCIDE_FOLDER)",
            "IconSource::Svg(ASSET_ICON_LUCIDE_LIST_VIEW)",
            ".indeterminate(true)",
            ".striped(true)",
            ".sortable(true)",
            ".resizable(true)",
        ] {
            assert!(
                exported.ui_rs.contains(needle),
                "exported ui.rs missing `{needle}`:\n{}",
                exported.ui_rs
            );
        }
    }
}
