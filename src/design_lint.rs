//! Real-time Design Linting engine (§1.8 and cross-section integrations).
//!
//! Evaluates a [`Project`] across contrast, layout, readability, accessibility,
//! and behavior rules — including adaptive light/dark theme poles, per-state
//! subtrees (§1.16), repeater sample data (§1.13), overlay dismissability
//! (§1.14), artboard-aware touch targets (§1.10), material backdrop blur stacks
//! (§1.15), reaction/shortcut lints (§1.17–§1.19), icon button tooltips &
//! tooltip contrast (§1.20), and form validation checks (§1.21).

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use lumina::{Color, ColorScheme, Dimension, Rect, ResolvedDirection};
use lumina_ui::theme::{
    ContrastGrade, TextTier as UiTextTier, ThemeConfig, best_ink, contrast_ratio,
    nudge_lightness_for_contrast,
};

use crate::a11y_audit::{
    ColorVisionMode, infer_adjacent_label, node_has_pointer_event, node_is_keyboard_focusable,
    synthesize_announcement,
};
use crate::description::{
    AccessibleRole, AppearanceMode, BadgeVariant, ButtonVariant, ColorValue, ConfirmationGuard,
    DEVICE_PRESETS, DeviceCategory, Edges, FontWeight, GuardVariant, HighContrastMode, Project,
    RepeaterBinding, ResponsiveSizeClass, Screen, TextTier as DescTextTier, TooltipConfig,
    TooltipPlacement, TransformStyleKind, ValidationRule, ValidationType, Widget, WidgetNode,
    resolve_binding_value,
};
use crate::focus_overlay::{analyze_screen_focus_with_direction, is_reading_order_backtrack};
use crate::theme_editor::{ContrastAudit, ThemeDocument, ThemeLayer, ThemePole};

// =============================================================================
// Core Lint Types
// =============================================================================

/// Severity of a design lint finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LintSeverity {
    /// Blocks export (e.g. unreadable contrast < 3.0:1, duplicate shortcuts).
    Error,
    /// Surfaced prominently and included in the export summary without blocking.
    Warning,
    /// Advisory readability or UX suggestion.
    Info,
}

impl LintSeverity {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Warning => "Warning",
            Self::Info => "Info",
        }
    }

    pub fn icon_source(self) -> lumina_ui::widgets::IconSource {
        let icons = lumina_ui::WidgetIcons::builtin();
        match self {
            Self::Error => icons.error,
            Self::Warning => icons.warning,
            Self::Info => icons.info,
        }
    }
}

/// Functional category for filtering in the Design Lint panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LintCategory {
    Contrast,
    Layout,
    Readability,
    Accessibility,
    Behavior,
}

impl LintCategory {
    pub const ALL: [Self; 5] = [
        Self::Contrast,
        Self::Layout,
        Self::Readability,
        Self::Accessibility,
        Self::Behavior,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Contrast => "Contrast",
            Self::Layout => "Layout",
            Self::Readability => "Readability",
            Self::Accessibility => "Accessibility",
            Self::Behavior => "Behavior",
        }
    }
}

/// Stable identifier for each lint rule (used for deterministic suppression keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LintRuleId {
    TextContrast,
    TextContrastAaa,
    ColorBlindContrast,
    TooltipContrast,
    ValidationErrorContrast,
    ThemeContrast,
    TouchTargetTooSmall,
    TextClipped,
    ShadowClipped,
    OverlappingWidgets,
    ValidationErrorClipped,
    ExpensiveMaterialStack,
    Transform3dWithoutPerspective,
    Nested3dFlattenedByParent,
    BodyFontSizeRange,
    LineLengthTooLong,
    CrampedTextPadding,
    MissingAccessibleLabel,
    MissingAccessibleRole,
    MouseOnlyInteraction,
    FocusOrderBacktrack,
    IconButtonMissingTooltip,
    UnvalidatedRequiredInput,
    OverlayNoDismissPath,
    UnreachableSecondaryWindow,
    InactiveColorSchemeToggle,
    DuplicateShortcut,
    PlatformShortcutConflict,
    OrphanedShortcut,
    OrphanedToastReaction,
    OrphanedConfirmationGuard,
    UnguardedDestructiveEvent,
    DestructiveEventMissingUndoToast,
    InvalidFluentSyntax,
    MissingTranslation,
    UnresolvedI18nKey,
}

impl LintRuleId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TextContrast => "contrast.text",
            Self::TextContrastAaa => "contrast.text_aaa",
            Self::ColorBlindContrast => "contrast.color_blind",
            Self::TooltipContrast => "contrast.tooltip",
            Self::ValidationErrorContrast => "contrast.validation_error",
            Self::ThemeContrast => "contrast.theme",
            Self::TouchTargetTooSmall => "layout.touch_target",
            Self::TextClipped => "layout.text_clipped",
            Self::ShadowClipped => "layout.shadow_clipped",
            Self::OverlappingWidgets => "layout.overlapping_widgets",
            Self::ValidationErrorClipped => "layout.validation_error_clipped",
            Self::ExpensiveMaterialStack => "layout.expensive_material_stack",
            Self::Transform3dWithoutPerspective => "layout.transform_3d_without_perspective",
            Self::Nested3dFlattenedByParent => "layout.nested_3d_flattened",
            Self::BodyFontSizeRange => "readability.body_font_size",
            Self::LineLengthTooLong => "readability.line_length",
            Self::CrampedTextPadding => "readability.cramped_padding",
            Self::MissingAccessibleLabel => "a11y.missing_label",
            Self::MissingAccessibleRole => "a11y.missing_role",
            Self::MouseOnlyInteraction => "a11y.mouse_only",
            Self::FocusOrderBacktrack => "a11y.focus_order_backtrack",
            Self::IconButtonMissingTooltip => "a11y.icon_button_tooltip",
            Self::UnvalidatedRequiredInput => "a11y.unvalidated_required_input",
            Self::OverlayNoDismissPath => "behavior.overlay_no_dismiss",
            Self::UnreachableSecondaryWindow => "behavior.unreachable_secondary_window",
            Self::InactiveColorSchemeToggle => "behavior.inactive_scheme_toggle",
            Self::DuplicateShortcut => "behavior.duplicate_shortcut",
            Self::PlatformShortcutConflict => "behavior.platform_shortcut_conflict",
            Self::OrphanedShortcut => "behavior.orphaned_shortcut",
            Self::OrphanedToastReaction => "behavior.orphaned_toast",
            Self::OrphanedConfirmationGuard => "behavior.orphaned_guard",
            Self::UnguardedDestructiveEvent => "behavior.unguarded_destructive",
            Self::DestructiveEventMissingUndoToast => "behavior.destructive_no_undo_toast",
            Self::InvalidFluentSyntax => "i18n.invalid_fluent_syntax",
            Self::MissingTranslation => "i18n.missing_translation",
            Self::UnresolvedI18nKey => "i18n.unresolved_key",
        }
    }
}

/// Entity affected by a [`LintIssue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LintTarget {
    /// A specific widget node on a screen (optionally inside a named state variant).
    Node {
        screen_idx: usize,
        screen_name: String,
        node_id: String,
        node_name: String,
        state_name: Option<String>,
    },
    /// A screen-level issue (e.g. undismissable overlay screen).
    Screen {
        screen_idx: usize,
        screen_name: String,
    },
    /// A failing contrast pair in the project's custom theme (standard or high contrast).
    Theme {
        pole: ThemePole,
        layer: ThemeLayer,
        check_idx: usize,
        pair_label: String,
    },
    /// A project-level named event / reaction / shortcut issue.
    Event { event: String },
    /// A project-level Fluent locale bundle issue (`locales/<locale>.ftl`).
    Locale { locale: String },
}

impl LintTarget {
    /// Short location label displayed on a lint row.
    pub fn display_location(&self) -> String {
        match self {
            Self::Node {
                screen_name,
                node_name,
                state_name,
                ..
            } => match state_name {
                Some(state) => format!("{screen_name} \u{203A} {node_name} [{state}]"),
                None => format!("{screen_name} \u{203A} {node_name}"),
            },
            Self::Screen { screen_name, .. } => format!("Screen: {screen_name}"),
            Self::Theme {
                pole,
                layer,
                pair_label,
                ..
            } => {
                let pole_str = match pole {
                    ThemePole::Light => "Light",
                    ThemePole::Dark => "Dark",
                };
                match layer {
                    ThemeLayer::Standard => format!("Theme ({pole_str}) \u{203A} {pair_label}"),
                    ThemeLayer::HighContrast => {
                        format!("High Contrast ({pole_str}) \u{203A} {pair_label}")
                    }
                }
            }
            Self::Event { event } => format!("Event \"{event}\""),
            Self::Locale { locale } => format!("Translations ({locale})"),
        }
    }

    /// Node ID if this issue targets a specific widget node.
    pub fn node_id(&self) -> Option<&str> {
        match self {
            Self::Node { node_id, .. } => Some(node_id.as_str()),
            _ => None,
        }
    }
}

/// Automated one-click remediation that mutates a [`Project`] directly.
#[derive(Debug, Clone, PartialEq)]
pub enum LintFix {
    /// Adjust `node.style.text_color` to reach the target WCAG contrast ratio.
    NudgeTextColor {
        screen_idx: usize,
        node_id: String,
        target_color: ColorValue,
    },
    /// Raise `node.style.opacity` so inherited theme ink reaches WCAG AA contrast.
    RaiseOpacityForContrast {
        screen_idx: usize,
        node_id: String,
        opacity: f32,
    },
    /// Clear explicit `node.style.text_color` so the widget inherits the theme default.
    ClearTextColor { screen_idx: usize, node_id: String },
    /// Run `ContrastAudit::auto_fix` on the specified custom theme pole, layer, and check.
    AutoFixThemeContrast {
        pole: ThemePole,
        layer: ThemeLayer,
        check_idx: usize,
    },
    /// Ensure explicit min width/height meets the artboard's minimum touch target.
    EnsureMinTouchTarget {
        screen_idx: usize,
        node_id: String,
        min_size: f32,
    },
    /// Clamp an out-of-range explicit body font size into the readable range.
    ClampFontSize {
        screen_idx: usize,
        node_id: String,
        size: f32,
    },
    /// Add comfortable inner padding to a cramped text container.
    SetContainerPadding {
        screen_idx: usize,
        node_id: String,
        padding: f32,
    },
    /// Add a tooltip to an `IconButton`.
    AddIconButtonTooltip {
        screen_idx: usize,
        node_id: String,
        text: String,
    },
    /// Set an accessible label (or `Image.alt` / `IconButton.label`) on a widget (§4.2).
    SetAccessibleLabel {
        screen_idx: usize,
        node_id: String,
        label: String,
    },
    /// Assign an explicit semantic accessibility role to a clickable container (§4.2).
    SetAccessibleRole {
        screen_idx: usize,
        node_id: String,
        role: AccessibleRole,
    },
    /// Make a mouse-only clickable widget keyboard-focusable with an interactive role (§4.2).
    MakeKeyboardFocusable { screen_idx: usize, node_id: String },
    /// Add `Required` (and format) validation rules to an unvalidated required-looking input.
    AddRequiredValidation {
        screen_idx: usize,
        node_id: String,
        include_email: bool,
        include_url: bool,
    },
    /// Enable `dismiss_on_backdrop = true` on an undismissable overlay screen.
    EnableOverlayBackdropDismiss { screen_idx: usize },
    /// Enable `open_on_launch = true` on an unreachable secondary window screen.
    EnableWindowOpenOnLaunch { screen_idx: usize },
    /// Set `perspective = Some(distance)` on the nearest parent container of a 3D node.
    AddParentPerspective {
        screen_idx: usize,
        node_id: String,
        distance: f32,
    },
    /// Enable `TransformStyleKind::Preserve3d` on an ancestor container that flattens nested 3D.
    EnablePreserve3d { screen_idx: usize, node_id: String },
    /// Add a default destructive confirmation guard for a destructive event.
    AddConfirmationGuard { event: String },
    /// Remove an orphaned toast reaction.
    RemoveOrphanedToast { event: String },
    /// Remove an orphaned confirmation guard.
    RemoveOrphanedGuard { event: String },
    /// Remove an orphaned keyboard shortcut.
    RemoveOrphanedShortcut { event: String },
    /// Switch project appearance mode from Single to Adaptive so `ToggleColorScheme` works.
    SwitchToAdaptiveAppearance,
    /// Copy missing Fluent keys from the primary locale into `locale`.
    SeedMissingTranslations { locale: String },
    /// Add a missing Fluent key referenced by an `"i18n:<key>"` binding into `locale`.
    AddMissingI18nKey {
        locale: String,
        key: String,
        fallback_text: String,
    },
}

impl LintFix {
    /// Short button caption for this fix.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::NudgeTextColor { .. } => "Fix Contrast",
            Self::RaiseOpacityForContrast { .. } => "Raise Opacity",
            Self::ClearTextColor { .. } => "Use Theme Text Color",
            Self::AutoFixThemeContrast { .. } => "Auto-Fix Theme",
            Self::EnsureMinTouchTarget { .. } => "Resize Target",
            Self::ClampFontSize { .. } => "Fix Size",
            Self::SetContainerPadding { .. } => "Add Padding",
            Self::AddIconButtonTooltip { .. } => "Add Tooltip",
            Self::SetAccessibleLabel { .. } => "Set Label",
            Self::SetAccessibleRole { .. } => "Set Role",
            Self::MakeKeyboardFocusable { .. } => "Make Focusable",
            Self::AddRequiredValidation { .. } => "Add Validation",
            Self::EnableOverlayBackdropDismiss { .. } => "Allow Backdrop Dismiss",
            Self::EnableWindowOpenOnLaunch { .. } => "Enable Open on Launch",
            Self::AddParentPerspective { .. } => "Add 800 pixel perspective to parent",
            Self::EnablePreserve3d { .. } => "Enable Keep Children in 3D on parent",
            Self::AddConfirmationGuard { .. } => "Add Guard",
            Self::RemoveOrphanedToast { .. }
            | Self::RemoveOrphanedGuard { .. }
            | Self::RemoveOrphanedShortcut { .. } => "Remove",
            Self::SwitchToAdaptiveAppearance => "Enable Follow OS",
            Self::SeedMissingTranslations { .. } => "Copy Missing Keys",
            Self::AddMissingI18nKey { .. } => "Add Translation Key",
        }
    }

    /// Applies this fix to `project`. Returns `true` when `project` was modified.
    pub fn apply(&self, project: &mut Project) -> bool {
        match self {
            Self::NudgeTextColor {
                screen_idx,
                node_id,
                target_color,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.style.text_color = Some(target_color.clone());
                    return true;
                }
                false
            }
            Self::RaiseOpacityForContrast {
                screen_idx,
                node_id,
                opacity,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.style.opacity = if (*opacity - 1.0).abs() < 0.01 {
                        None
                    } else {
                        Some((*opacity * 100.0).ceil() / 100.0)
                    };
                    return true;
                }
                false
            }
            Self::ClearTextColor {
                screen_idx,
                node_id,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                    && node.style.text_color.is_some()
                {
                    node.style.text_color = None;
                    return true;
                }
                false
            }
            Self::AutoFixThemeContrast {
                pole,
                layer,
                check_idx,
            } => {
                let (mut doc, is_custom, _) =
                    ThemeDocument::from_project_slot(project, *pole, *layer);
                if !is_custom {
                    return false;
                }
                let Ok(resolved) = doc.resolve() else {
                    return false;
                };
                let audit = ContrastAudit::evaluate_for_layer(&resolved, *layer);
                if !audit.auto_fix(&mut doc, *check_idx) {
                    return false;
                }
                let target_slot = match layer {
                    ThemeLayer::Standard => project.custom_theme.as_mut(),
                    ThemeLayer::HighContrast => project.high_contrast_theme.as_mut(),
                };
                if let Ok(serialized) = doc.to_source()
                    && let Some(ct) = target_slot
                {
                    match pole {
                        ThemePole::Light => ct.source = serialized,
                        ThemePole::Dark => ct.dark_source = Some(serialized),
                    }
                    return true;
                }
                false
            }
            Self::EnsureMinTouchTarget {
                screen_idx,
                node_id,
                min_size,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    if let Widget::IconButton { size, .. } = &mut node.widget
                        && size.is_some_and(|s| s < *min_size)
                    {
                        *size = Some(*min_size);
                    }
                    if matches!(node.style.width, Some(Dimension::Px(w)) if w < *min_size) {
                        node.style.width = Some(Dimension::Px(*min_size));
                    } else {
                        let cur_min_w = match node.style.min_width {
                            Some(Dimension::Px(w)) => w,
                            _ => 0.0,
                        };
                        if cur_min_w < *min_size {
                            node.style.min_width = Some(Dimension::Px(*min_size));
                        }
                    }
                    if matches!(node.style.height, Some(Dimension::Px(h)) if h < *min_size) {
                        node.style.height = Some(Dimension::Px(*min_size));
                    } else {
                        let cur_min_h = match node.style.min_height {
                            Some(Dimension::Px(h)) => h,
                            _ => 0.0,
                        };
                        if cur_min_h < *min_size {
                            node.style.min_height = Some(Dimension::Px(*min_size));
                        }
                    }
                    return true;
                }
                false
            }
            Self::ClampFontSize {
                screen_idx,
                node_id,
                size,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.style.font_size = Some(*size);
                    return true;
                }
                false
            }
            Self::SetContainerPadding {
                screen_idx,
                node_id,
                padding,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.style.padding = Some(Edges::Uniform(*padding));
                    return true;
                }
                false
            }
            Self::AddIconButtonTooltip {
                screen_idx,
                node_id,
                text,
            } => {
                let shortcut = project
                    .screens
                    .get(*screen_idx)
                    .and_then(|s| s.root.find_node(node_id))
                    .and_then(|n| project.auto_shortcut_hint_for_node(n));
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.tooltip = Some(TooltipConfig {
                        text: text.clone(),
                        shortcut,
                        placement: TooltipPlacement::Above,
                    });
                    return true;
                }
                false
            }
            Self::AddRequiredValidation {
                screen_idx,
                node_id,
                include_email,
                include_url,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    if !node
                        .validation
                        .iter()
                        .any(|r| r.rule == ValidationType::Required)
                    {
                        node.validation.push(ValidationRule::with_default_message(
                            ValidationType::Required,
                        ));
                    }
                    if *include_email
                        && !node
                            .validation
                            .iter()
                            .any(|r| r.rule == ValidationType::Email)
                    {
                        node.validation
                            .push(ValidationRule::with_default_message(ValidationType::Email));
                    }
                    if *include_url
                        && !node
                            .validation
                            .iter()
                            .any(|r| r.rule == ValidationType::Url)
                    {
                        node.validation
                            .push(ValidationRule::with_default_message(ValidationType::Url));
                    }
                    return true;
                }
                false
            }
            Self::EnableOverlayBackdropDismiss { screen_idx } => {
                if let Some(screen) = project.screens.get_mut(*screen_idx) {
                    screen.dismiss_on_backdrop = Some(true);
                    return true;
                }
                false
            }
            Self::EnableWindowOpenOnLaunch { screen_idx } => {
                if let Some(screen) = project.screens.get_mut(*screen_idx)
                    && let crate::description::ScreenPresentation::Window { open_on_launch, .. } =
                        &mut screen.presentation
                    && !*open_on_launch
                {
                    *open_on_launch = true;
                    return true;
                }
                false
            }
            Self::AddParentPerspective {
                screen_idx,
                node_id,
                distance,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                    && node.style.perspective.is_none()
                {
                    node.style.perspective = Some(*distance);
                    return true;
                }
                false
            }
            Self::EnablePreserve3d {
                screen_idx,
                node_id,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                    && node.style.transform_style != Some(TransformStyleKind::Preserve3d)
                {
                    node.style.transform_style = Some(TransformStyleKind::Preserve3d);
                    return true;
                }
                false
            }
            Self::AddConfirmationGuard { event } => {
                project
                    .confirmation_guards
                    .entry(event.clone())
                    .or_insert_with(|| ConfirmationGuard {
                        title: format!("Confirm {event}"),
                        message: "Are you sure you want to continue? This action cannot be undone."
                            .to_string(),
                        variant: GuardVariant::Confirm,
                        confirm_label: Some("Confirm".to_string()),
                        cancel_label: Some("Cancel".to_string()),
                        destructive: true,
                        cancel_event: None,
                    });
                true
            }
            Self::RemoveOrphanedToast { event } => project.toast_reactions.remove(event).is_some(),
            Self::RemoveOrphanedGuard { event } => {
                project.confirmation_guards.remove(event).is_some()
            }
            Self::RemoveOrphanedShortcut { event } => {
                let before = project.keyboard_shortcuts.len();
                project.keyboard_shortcuts.retain(|sc| sc.event != *event);
                project.keyboard_shortcuts.len() != before
            }
            Self::SwitchToAdaptiveAppearance => {
                if !project.is_adaptive() {
                    project.appearance_mode = AppearanceMode::Adaptive;
                    return true;
                }
                false
            }
            Self::SeedMissingTranslations { locale } => {
                project.i18n.seed_missing_keys_from_primary(locale) > 0
            }
            Self::AddMissingI18nKey {
                locale,
                key,
                fallback_text,
            } => {
                let src = project.i18n.locales.entry(locale.clone()).or_default();
                let already = crate::description::ProjectI18n::parse_ftl_entries(src)
                    .iter()
                    .any(|(k, _)| k == key);
                if already {
                    return false;
                }
                if !src.is_empty() && !src.ends_with('\n') {
                    src.push('\n');
                }
                let val = if fallback_text.trim().is_empty() {
                    key.as_str()
                } else {
                    fallback_text.trim()
                };
                src.push_str(&crate::description::ProjectI18n::format_ftl_entry(key, val));
                true
            }
            Self::SetAccessibleLabel {
                screen_idx,
                node_id,
                label,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    match &mut node.widget {
                        Widget::IconButton { label: l, .. } if l.trim().is_empty() => {
                            *l = label.clone();
                        }
                        Widget::Image { alt, .. } if alt.trim().is_empty() => {
                            *alt = label.clone();
                        }
                        _ => {
                            node.accessibility.label = Some(label.clone());
                        }
                    }
                    return true;
                }
                false
            }
            Self::SetAccessibleRole {
                screen_idx,
                node_id,
                role,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.accessibility.role = Some(*role);
                    return true;
                }
                false
            }
            Self::MakeKeyboardFocusable {
                screen_idx,
                node_id,
            } => {
                if let Some(node) = project
                    .screens
                    .get_mut(*screen_idx)
                    .and_then(|s| s.root.find_node_mut(node_id))
                {
                    node.accessibility.focusable = true;
                    if node.accessibility.role.is_none() {
                        node.accessibility.role = Some(AccessibleRole::Button);
                    }
                    return true;
                }
                false
            }
        }
    }
}

/// A single design lint issue produced by [`evaluate_project`].
#[derive(Debug, Clone, PartialEq)]
pub struct LintIssue {
    /// Deterministic key persisted in `Project::suppressed_lints` when suppressed.
    pub id: String,
    pub rule: LintRuleId,
    pub severity: LintSeverity,
    pub category: LintCategory,
    pub target: LintTarget,
    /// Short headline describing the problem.
    pub summary: String,
    /// Detailed explanation including measured metrics and guidance.
    pub detail: String,
    /// Optional one-click fix.
    pub fix: Option<LintFix>,
    /// Whether this issue is currently suppressed in `Project::suppressed_lints`.
    pub suppressed: bool,
}

/// Complete design lint report for a [`Project`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LintReport {
    pub issues: Vec<LintIssue>,
}

/// Compact lint summary stored on [`crate::export::ExportManifest`] and
/// rendered in the Export dialog report banner.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportLintSummary {
    pub errors: usize,
    pub warnings: usize,
    pub info: usize,
    pub suppressed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warning_headlines: Vec<String>,
}

impl LintReport {
    /// Active (non-suppressed) issues.
    pub fn active_issues(&self) -> impl Iterator<Item = &LintIssue> {
        self.issues.iter().filter(|i| !i.suppressed)
    }

    /// Suppressed issues.
    pub fn suppressed_issues(&self) -> impl Iterator<Item = &LintIssue> {
        self.issues.iter().filter(|i| i.suppressed)
    }

    /// Number of active blocking errors.
    pub fn error_count(&self) -> usize {
        self.active_issues()
            .filter(|i| i.severity == LintSeverity::Error)
            .count()
    }

    /// Number of active warnings.
    pub fn warning_count(&self) -> usize {
        self.active_issues()
            .filter(|i| i.severity == LintSeverity::Warning)
            .count()
    }

    /// Number of active info hints.
    pub fn info_count(&self) -> usize {
        self.active_issues()
            .filter(|i| i.severity == LintSeverity::Info)
            .count()
    }

    /// Number of suppressed issues currently matching this project.
    pub fn suppressed_count(&self) -> usize {
        self.suppressed_issues().count()
    }

    /// Total active issues across all severities.
    pub fn active_count(&self) -> usize {
        self.active_issues().count()
    }

    /// Returns `true` when export should be blocked due to unresolved errors.
    pub fn has_blocking_errors(&self) -> bool {
        self.error_count() > 0
    }

    /// Worst active severity and count per node ID on `screen_idx` (Errors and
    /// Warnings only, so info hints do not clutter the canvas with badges).
    pub fn canvas_badges_for_screen(
        &self,
        screen_idx: usize,
    ) -> HashMap<String, (LintSeverity, usize)> {
        let mut out: HashMap<String, (LintSeverity, usize)> = HashMap::new();
        for issue in self.active_issues() {
            if issue.severity == LintSeverity::Info {
                continue;
            }
            if let LintTarget::Node {
                screen_idx: s_idx,
                node_id,
                ..
            } = &issue.target
                && *s_idx == screen_idx
            {
                let entry = out.entry(node_id.clone()).or_insert((issue.severity, 0));
                if issue.severity < entry.0 {
                    entry.0 = issue.severity;
                }
                entry.1 += 1;
            }
        }
        out
    }

    /// Builds a compact [`ExportLintSummary`] for export reports.
    pub fn export_summary(&self) -> ExportLintSummary {
        let warning_headlines = self
            .active_issues()
            .filter(|i| i.severity == LintSeverity::Warning)
            .take(5)
            .map(|i| format!("{} — {}", i.target.display_location(), i.summary))
            .collect();
        ExportLintSummary {
            errors: self.error_count(),
            warnings: self.warning_count(),
            info: self.info_count(),
            suppressed: self.suppressed_count(),
            warning_headlines,
        }
    }

    /// Renders a human-readable summary string for stakeholder export reports.
    pub fn summary_line(&self) -> String {
        let e = self.error_count();
        let w = self.warning_count();
        let i = self.info_count();
        let s = self.suppressed_count();
        if e == 0 && w == 0 && i == 0 {
            if s > 0 {
                format!("Design Lint: Passed ({s} suppressed)")
            } else {
                "Design Lint: Passed (0 issues)".to_string()
            }
        } else {
            let mut parts = Vec::new();
            if e > 0 {
                parts.push(format!("{e} error{}", if e == 1 { "" } else { "s" }));
            }
            if w > 0 {
                parts.push(format!("{w} warning{}", if w == 1 { "" } else { "s" }));
            }
            if i > 0 {
                parts.push(format!("{i} hint{}", if i == 1 { "" } else { "s" }));
            }
            if s > 0 {
                parts.push(format!("{s} suppressed"));
            }
            format!("Design Lint: {}", parts.join(" \u{00B7} "))
        }
    }
}

/// Optional layout geometry snapshot captured from the active canvas artboard.
#[derive(Debug, Clone)]
pub struct LayoutGeometry<'a> {
    /// Index of the screen whose laid-out bounds are present in `design_bounds`.
    pub active_screen: usize,
    /// Unzoomed logical-pixel bounds per node ID on `active_screen`.
    pub design_bounds: &'a HashMap<String, Rect>,
    /// Whether live RTL layout simulation (`a11y_simulation.rtl_preview`) is
    /// currently overriding the active artboard's base direction.
    pub rtl_preview: bool,
}

// =============================================================================
// Inspector Real-Time Contrast Helper
// =============================================================================

/// Live contrast readout for the Inspector's Text Color and Background editors.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineContrastInfo {
    /// Effective foreground color on the active theme pole.
    pub fg: Color,
    /// Effective background color on the active theme pole.
    pub bg: Color,
    /// WCAG 2.1 contrast ratio (`1.0..=21.0`).
    pub ratio: f32,
    /// Required WCAG AA threshold (`3.0` for large text, `4.5` for normal text).
    pub target_aa: f32,
    /// Conformance grade for `ratio`.
    pub grade: ContrastGrade,
    /// `true` when `ratio >= target_aa`.
    pub passes_aa: bool,
    /// Optional failing ratio on the opposite light/dark pole when adaptive.
    pub other_pole_fail: Option<(ThemePole, f32)>,
    /// Adaptive-safe one-click remediation, if one can improve contrast across all active poles.
    pub fix: Option<LintFix>,
}

/// Resolves the active app theme colors for `project` at `active_pole` so the
/// Inspector's default color swatches match what the canvas actually renders
/// rather than the builder chrome's Studio theme.
pub fn project_active_theme_colors(
    project: &Project,
    active_pole: ThemePole,
) -> lumina_ui::theme::ThemeColors {
    let poles = resolve_project_theme_poles(project);
    poles
        .iter()
        .find(|(p, _)| *p == active_pole)
        .or_else(|| poles.first())
        .map(|(_, cfg)| cfg.colors.clone())
        .unwrap_or_else(|| ThemeConfig::default().colors)
}

/// Computes live WCAG 2.1 contrast for `node_id` on `screen_idx` so the
/// Inspector color picker matches [`evaluate_project`] identically.
pub fn evaluate_node_contrast(
    project: &Project,
    screen_idx: usize,
    node_id: &str,
    active_pole: ThemePole,
) -> Option<InlineContrastInfo> {
    let screen = project.screens.get(screen_idx)?;
    let poles = resolve_project_theme_poles(project);
    let primary_pole = poles
        .iter()
        .find(|(p, _)| *p == active_pole)
        .or_else(|| poles.first())?;

    let (fg, bg, is_large, has_explicit_fg) =
        find_node_colors_in_tree(project, &screen.root, node_id, &primary_pole.1)?;
    let target_aa = if is_large { 3.0 } else { 4.5 };
    let ratio = contrast_ratio(fg, bg);
    let passes_aa = ratio + 0.01 >= target_aa;

    let mut other_pole_fail = None;
    let mut pole_pairs: Vec<(ThemePole, Color, Color, f32)> =
        vec![(primary_pole.0, fg, bg, target_aa)];
    for (pole, cfg) in &poles {
        if *pole == primary_pole.0 {
            continue;
        }
        if let Some((o_fg, o_bg, o_large, _)) =
            find_node_colors_in_tree(project, &screen.root, node_id, cfg)
        {
            let o_target = if o_large { 3.0 } else { 4.5 };
            let o_ratio = contrast_ratio(o_fg, o_bg);
            if o_ratio + 0.01 < o_target {
                other_pole_fail = Some((*pole, o_ratio));
            }
            pole_pairs.push((*pole, o_fg, o_bg, o_target));
        }
    }

    let fix = if !passes_aa || other_pole_fail.is_some() {
        let mut default_passes_all = has_explicit_fg;
        if has_explicit_fg {
            let mut cleared_screen = screen.clone();
            if let Some(n) = cleared_screen.root.find_node_mut(node_id) {
                n.style.text_color = None;
            }
            for (_, cfg) in &poles {
                if let Some((d_fg, d_bg, d_large, _)) =
                    find_node_colors_in_tree(project, &cleared_screen.root, node_id, cfg)
                {
                    let d_target = if d_large { 3.0 } else { 4.5 };
                    if contrast_ratio(d_fg, d_bg) + 0.01 < d_target {
                        default_passes_all = false;
                    }
                }
            }
        }
        if default_passes_all {
            Some(LintFix::ClearTextColor {
                screen_idx,
                node_id: node_id.to_string(),
            })
        } else if !has_explicit_fg
            && screen
                .root
                .find_node(node_id)
                .and_then(|n| n.style.opacity)
                .is_some_and(|o| o < 0.99)
        {
            // Opacity dimmed the inherited theme ink below AA — find the minimum
            // opacity that passes across all active theme poles.
            let cur_opacity = screen
                .root
                .find_node(node_id)
                .and_then(|n| n.style.opacity)
                .unwrap_or(0.5);
            let passes_at = |cand: f32| {
                pole_pairs.iter().all(|(_, p_fg, p_bg, p_target)| {
                    contrast_ratio(p_fg.with_alpha(cand), *p_bg) + 0.01 >= *p_target
                })
            };
            if passes_at(1.0) {
                let mut lo = cur_opacity;
                let mut hi = 1.0_f32;
                for _ in 0..10 {
                    let mid = (lo + hi) * 0.5;
                    if passes_at(mid) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                Some(LintFix::RaiseOpacityForContrast {
                    screen_idx,
                    node_id: node_id.to_string(),
                    opacity: hi.clamp(0.0, 1.0),
                })
            } else {
                None
            }
        } else if !passes_aa {
            let nudged = nudge_lightness_for_contrast(fg.with_alpha(1.0), bg, target_aa);
            let breaks_other = pole_pairs.iter().any(|(pole, _, p_bg, p_target)| {
                *pole != primary_pole.0 && contrast_ratio(nudged, *p_bg) + 0.01 < *p_target
            });
            (!breaks_other).then(|| LintFix::NudgeTextColor {
                screen_idx,
                node_id: node_id.to_string(),
                target_color: ColorValue::from_color(nudged),
            })
        } else {
            None
        }
    } else {
        None
    };

    Some(InlineContrastInfo {
        fg,
        bg,
        ratio,
        target_aa,
        grade: ContrastGrade::from_ratio(ratio),
        passes_aa,
        other_pole_fail,
        fix,
    })
}

// =============================================================================
// Main Evaluation Entry Point
// =============================================================================

/// Evaluates all design lint rules against `project` with optional laid-out
/// geometry from the live canvas.
pub fn evaluate_project(project: &Project, geometry: Option<LayoutGeometry<'_>>) -> LintReport {
    evaluate_project_inner(
        project,
        |screen_idx| {
            geometry
                .as_ref()
                .filter(|g| g.active_screen == screen_idx)
                .map(|g| g.design_bounds)
        },
        |screen_idx| {
            geometry
                .as_ref()
                .is_some_and(|g| g.active_screen == screen_idx && g.rtl_preview)
        },
    )
}

/// Evaluates all design lint rules against `project` using per-screen headless
/// layout bounds measured across every screen (used by CLI CI audits §4.4).
#[cfg(not(target_arch = "wasm32"))]
pub fn evaluate_project_with_screen_bounds(
    project: &Project,
    bounds_by_screen: &HashMap<usize, HashMap<String, Rect>>,
) -> LintReport {
    evaluate_project_inner(
        project,
        |screen_idx| bounds_by_screen.get(&screen_idx),
        |_| false,
    )
}

fn evaluate_project_inner<'a>(
    project: &Project,
    bounds_for_screen: impl Fn(usize) -> Option<&'a HashMap<String, Rect>>,
    rtl_preview_for_screen: impl Fn(usize) -> bool,
) -> LintReport {
    let mut issues = Vec::new();
    let poles = resolve_project_theme_poles(project);

    // 1. Theme Health contrast checks (custom themes, light + dark poles)
    evaluate_theme_health(project, &poles, &mut issues);

    // 2. Per-screen widget tree evaluation (contrast, layout, readability, a11y, materials)
    let mut any_tooltip = false;
    let mut any_validation = false;
    for (screen_idx, screen) in project.screens.iter().enumerate() {
        let screen_bounds = bounds_for_screen(screen_idx);
        let size_class = project.breakpoints.classify(screen.width);
        let base_direction = project.resolved_direction(rtl_preview_for_screen(screen_idx));
        let (min_touch, touch_kind) = screen_touch_target_min(project, screen);
        let mut blur_count = 0usize;

        let initial_bgs: Vec<(ThemePole, Color)> = poles
            .iter()
            .map(|(pole, cfg)| {
                let bg = if screen.is_overlay() {
                    cfg.colors.surface_elevated
                } else {
                    cfg.colors.background
                };
                (*pole, bg)
            })
            .collect();

        let mut ctx = WalkContext {
            project,
            screen_idx,
            screen,
            size_class,
            poles: &poles,
            bounds: screen_bounds,
            min_touch,
            touch_kind,
            blur_count: &mut blur_count,
            any_tooltip: &mut any_tooltip,
            any_validation: &mut any_validation,
            issues: &mut issues,
        };

        walk_node(
            &screen.root,
            &initial_bgs,
            1.0,
            0,
            None,
            None,
            None,
            None,
            None,
            base_direction,
            Ancestor3dContext::default(),
            &mut ctx,
        );

        if let Some(bounds) = screen_bounds {
            check_focus_order_backtracks(
                project,
                screen_idx,
                screen,
                bounds,
                base_direction,
                &mut issues,
            );
        }

        if blur_count >= 4 {
            push_issue(
                project,
                &mut issues,
                LintRuleId::ExpensiveMaterialStack,
                LintSeverity::Warning,
                LintCategory::Layout,
                LintTarget::Screen {
                    screen_idx,
                    screen_name: screen.name.clone(),
                },
                format!("screen-blur-count::{screen_idx}"),
                format!("{blur_count} backdrop-blur layers on \"{}\"", screen.name),
                "Multiple simultaneous backdrop-blur surfaces increase GPU fill-rate cost on modest hardware. Consider using opaque or tinted surfaces for secondary cards.".to_string(),
                None,
            );
        }
    }

    // 3. Tooltip contrast (§1.20) when tooltips are used
    if any_tooltip {
        evaluate_tooltip_contrast(project, &poles, &mut issues);
    }

    // 4. Validation error text contrast (§1.21) when form validation is used
    if any_validation {
        evaluate_validation_error_contrast(project, &poles, &mut issues);
    }

    // 5. Overlay screen dismiss paths (§1.14) and unreachable secondary windows
    let nav_edges = project.nav_edges();
    for (screen_idx, screen) in project.screens.iter().enumerate() {
        if screen.is_overlay()
            && !screen.effective_dismiss_on_backdrop()
            && !subtree_has_visible_dismiss(project, &screen.root)
        {
            push_issue(
                project,
                &mut issues,
                LintRuleId::OverlayNoDismissPath,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Screen {
                    screen_idx,
                    screen_name: screen.name.clone(),
                },
                format!("overlay::{screen_idx}"),
                format!("Overlay \"{}\" has no dismiss path", screen.name),
                "Backdrop dismiss is disabled and no visible widget triggers Dismiss Overlay — users could become trapped.".to_string(),
                Some(LintFix::EnableOverlayBackdropDismiss { screen_idx }),
            );
        } else if let crate::description::ScreenPresentation::Window {
            open_on_launch: false,
            ..
        } = &screen.presentation
        {
            let has_incoming = nav_edges
                .iter()
                .any(|e| e.target_screen_idx == Some(screen_idx))
                || project
                    .components
                    .iter()
                    .any(|c| subtree_navigates_to(&c.root, &screen.name));
            if !has_incoming {
                push_issue(
                    project,
                    &mut issues,
                    LintRuleId::UnreachableSecondaryWindow,
                    LintSeverity::Warning,
                    LintCategory::Behavior,
                    LintTarget::Screen {
                        screen_idx,
                        screen_name: screen.name.clone(),
                    },
                    format!("window::{screen_idx}"),
                    format!("Window \"{}\" is never opened", screen.name),
                    "Open on Launch is off and no widget navigates to this secondary window — users cannot reach it.".to_string(),
                    Some(LintFix::EnableWindowOpenOnLaunch { screen_idx }),
                );
            }
        }
    }

    // 6. Inactive color scheme toggles in Single appearance mode
    if !project.is_adaptive() {
        for (screen_idx, screen) in project.screens.iter().enumerate() {
            collect_inactive_scheme_toggles(project, screen_idx, screen, &screen.root, &mut issues);
        }
    }

    // 7. Reactions & Shortcuts (§1.17–§1.19)
    evaluate_reaction_and_shortcut_lints(project, &mut issues);

    // 8. Internationalization & Fluent catalog completeness
    evaluate_i18n_lints(project, &mut issues);

    // Deterministic ordering: Errors first, then Warnings, then Info; active before suppressed.
    issues.sort_by(|a, b| {
        a.suppressed
            .cmp(&b.suppressed)
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| a.category.cmp(&b.category))
            .then_with(|| a.id.cmp(&b.id))
    });

    LintReport { issues }
}

// =============================================================================
// Theme Resolution & Contrast Checks
// =============================================================================

fn resolve_project_theme_poles(project: &Project) -> Vec<(ThemePole, ThemeConfig)> {
    let mut poles = Vec::new();
    let (light_doc, _, is_adaptive) = ThemeDocument::from_project_pole(project, ThemePole::Light);
    if let Ok(cfg) = light_doc.resolve() {
        poles.push((ThemePole::Light, cfg));
    }
    if is_adaptive {
        let (dark_doc, _, _) = ThemeDocument::from_project_pole(project, ThemePole::Dark);
        if let Ok(cfg) = dark_doc.resolve() {
            poles.push((ThemePole::Dark, cfg));
        }
    }
    if poles.is_empty() {
        poles.push((ThemePole::Light, ThemeConfig::default()));
    }
    poles
}

fn evaluate_theme_health(
    project: &Project,
    poles: &[(ThemePole, ThemeConfig)],
    issues: &mut Vec<LintIssue>,
) {
    let (_, is_custom, _) = ThemeDocument::from_project_pole(project, ThemePole::Light);
    if is_custom {
        for (pole, cfg) in poles {
            push_theme_contrast_issues(project, *pole, ThemeLayer::Standard, cfg, issues);
        }
    }
    if project.high_contrast_mode == HighContrastMode::Custom
        && project.high_contrast_theme.is_some()
    {
        let (hc_light, _, is_adaptive) =
            ThemeDocument::from_project_slot(project, ThemePole::Light, ThemeLayer::HighContrast);
        if let Ok(cfg) = hc_light.resolve() {
            push_theme_contrast_issues(
                project,
                ThemePole::Light,
                ThemeLayer::HighContrast,
                &cfg,
                issues,
            );
        }
        if is_adaptive {
            let (hc_dark, _, _) = ThemeDocument::from_project_slot(
                project,
                ThemePole::Dark,
                ThemeLayer::HighContrast,
            );
            if let Ok(cfg) = hc_dark.resolve() {
                push_theme_contrast_issues(
                    project,
                    ThemePole::Dark,
                    ThemeLayer::HighContrast,
                    &cfg,
                    issues,
                );
            }
        }
    }
}

fn push_theme_contrast_issues(
    project: &Project,
    pole: ThemePole,
    layer: ThemeLayer,
    cfg: &ThemeConfig,
    issues: &mut Vec<LintIssue>,
) {
    let audit = ContrastAudit::evaluate_for_layer(cfg, layer);
    let pole_tag = match pole {
        ThemePole::Light => "light",
        ThemePole::Dark => "dark",
    };
    let pole_label = match pole {
        ThemePole::Light => "Light",
        ThemePole::Dark => "Dark",
    };
    let (id_prefix, scope_label) = match layer {
        ThemeLayer::Standard => ("theme", format!("{pole_label} theme")),
        ThemeLayer::HighContrast => ("theme-hc", format!("High Contrast {pole_label} theme")),
    };
    for (check_idx, check) in audit.checks.iter().enumerate() {
        if check.passes {
            continue;
        }
        let severity = if check.target >= 4.5 && check.ratio < 2.0 {
            LintSeverity::Error
        } else {
            LintSeverity::Warning
        };
        push_issue(
            project,
            issues,
            LintRuleId::ThemeContrast,
            severity,
            LintCategory::Contrast,
            LintTarget::Theme {
                pole,
                layer,
                check_idx,
                pair_label: check.label.to_string(),
            },
            format!("{id_prefix}::{pole_tag}::{check_idx}"),
            format!("{} fails contrast ({:.2}:1)", check.label, check.ratio),
            format!(
                "{scope_label} pair \"{}\" measures {:.2}:1 (minimum target {:.1}:1).",
                check.label, check.ratio, check.target
            ),
            Some(LintFix::AutoFixThemeContrast {
                pole,
                layer,
                check_idx,
            }),
        );
    }
}

fn evaluate_tooltip_contrast(
    project: &Project,
    poles: &[(ThemePole, ThemeConfig)],
    issues: &mut Vec<LintIssue>,
) {
    for (pole, cfg) in poles {
        let bg = cfg
            .tooltip
            .background
            .unwrap_or(cfg.colors.surface_elevated);
        let fg = cfg.tooltip.text_color.unwrap_or(cfg.colors.text);
        let ratio = contrast_ratio(fg, bg);
        if ratio + 0.01 < 4.5 {
            let severity = if ratio < 2.0 {
                LintSeverity::Error
            } else {
                LintSeverity::Warning
            };
            let pole_tag = match pole {
                ThemePole::Light => "light",
                ThemePole::Dark => "dark",
            };
            let pole_label = match pole {
                ThemePole::Light => "Light",
                ThemePole::Dark => "Dark",
            };
            push_issue(
                project,
                issues,
                LintRuleId::TooltipContrast,
                severity,
                LintCategory::Contrast,
                LintTarget::Theme {
                    pole: *pole,
                    layer: ThemeLayer::Standard,
                    check_idx: 0,
                    pair_label: "Tooltip Text / Background".to_string(),
                },
                format!("tooltip::{pole_tag}"),
                format!("Tooltip text fails WCAG AA ({ratio:.2}:1)"),
                format!(
                    "{pole_label} theme tooltip text measures {ratio:.2}:1 against its tooltip background (WCAG AA requires 4.5:1)."
                ),
                None,
            );
        }
    }
}

fn evaluate_validation_error_contrast(
    project: &Project,
    poles: &[(ThemePole, ThemeConfig)],
    issues: &mut Vec<LintIssue>,
) {
    for (pole, cfg) in poles {
        let bg = cfg.colors.surface;
        let fg = cfg.colors.error;
        let ratio = contrast_ratio(fg, bg);
        if ratio + 0.01 < 4.5 {
            let severity = if ratio < 2.0 {
                LintSeverity::Error
            } else {
                LintSeverity::Warning
            };
            let pole_tag = match pole {
                ThemePole::Light => "light",
                ThemePole::Dark => "dark",
            };
            let pole_label = match pole {
                ThemePole::Light => "Light",
                ThemePole::Dark => "Dark",
            };
            push_issue(
                project,
                issues,
                LintRuleId::ValidationErrorContrast,
                severity,
                LintCategory::Contrast,
                LintTarget::Theme {
                    pole: *pole,
                    layer: ThemeLayer::Standard,
                    check_idx: 0,
                    pair_label: "Validation Error / Surface".to_string(),
                },
                format!("validation-error::{pole_tag}"),
                format!("Validation error text fails WCAG AA ({ratio:.2}:1)"),
                format!(
                    "{pole_label} theme error text color measures {ratio:.2}:1 on surface (WCAG AA requires 4.5:1)."
                ),
                None,
            );
        }
    }
}

// =============================================================================
// Recursive Tree Walker
// =============================================================================

struct WalkContext<'a> {
    project: &'a Project,
    screen_idx: usize,
    screen: &'a Screen,
    size_class: ResponsiveSizeClass,
    poles: &'a [(ThemePole, ThemeConfig)],
    bounds: Option<&'a HashMap<String, Rect>>,
    min_touch: f32,
    touch_kind: &'static str,
    blur_count: &'a mut usize,
    any_tooltip: &'a mut bool,
    any_validation: &'a mut bool,
    issues: &'a mut Vec<LintIssue>,
}

/// Nearest enclosing `Widget::ScrollView` tracked while walking a screen tree
/// so shadowed descendants can check whether their outer shadow clips against
/// the scroll viewport.
#[derive(Clone)]
struct ScrollClipAncestor {
    scroll_id: String,
    scroll_name: String,
    /// Accumulated `[top, right, bottom, left]` clearance from the scroll view's
    /// content padding and intermediate containers' padding/margins (used when
    /// live layout `bounds` are unavailable).
    inset: [f32; 4],
    flush_left: bool,
    flush_right: bool,
    flush_top: bool,
    /// Resolved layout direction of the enclosing `ScrollView` (controls which
    /// horizontal edge reserves a gutter under persistent-scrollbar themes).
    direction: ResolvedDirection,
}

#[derive(Clone, Copy, Default)]
struct Ancestor3dContext<'a> {
    has_perspective: bool,
    nearest_container_id: Option<&'a str>,
    flattening_3d_ancestor: Option<(&'a str, &'a str)>,
}

#[allow(clippy::too_many_arguments)]
fn walk_node(
    node: &WidgetNode,
    parent_bgs: &[(ThemePole, Color)],
    parent_opacity: f32,
    blur_depth: usize,
    state_name: Option<&str>,
    active_repeater: Option<&RepeaterBinding>,
    parent_explicit_height: Option<f32>,
    adjacent_label: Option<&str>,
    scroll_ancestor: Option<&ScrollClipAncestor>,
    parent_direction: ResolvedDirection,
    anc_3d: Ancestor3dContext<'_>,
    ctx: &mut WalkContext<'_>,
) {
    if node.hidden {
        return;
    }

    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        let rep_ctx = active_repeater.map(|r| (r.item_var.as_str(), r.sample_item(0), 0usize));
        if let Some(expanded) = crate::description::expand_component_instance_scoped(
            ctx.project,
            node,
            &node.id.0,
            rep_ctx,
        ) {
            walk_node(
                &expanded,
                parent_bgs,
                parent_opacity,
                blur_depth,
                state_name,
                active_repeater,
                parent_explicit_height,
                adjacent_label,
                scroll_ancestor,
                parent_direction,
                anc_3d,
                ctx,
            );
        }
        return;
    }

    let node_direction = node
        .effective_style(ctx.size_class)
        .direction
        .map_or(parent_direction, |d| d.resolve_with(parent_direction));

    let is_disabled = node.style.disabled.unwrap_or(false);
    let node_opacity = parent_opacity * lint_resolve_opacity(&node.style, ctx.project);
    let node_name = node_display_name(node);

    if node.has_tooltip() {
        *ctx.any_tooltip = true;
    }
    if node.has_validation() {
        *ctx.any_validation = true;
    }

    // Effective container backgrounds per theme pole for this node and its children.
    let node_bgs: Vec<(ThemePole, Color)> = ctx
        .poles
        .iter()
        .zip(parent_bgs.iter())
        .map(|((pole, cfg), (_, p_bg))| {
            let bg = resolve_node_surface_bg(node, *p_bg, cfg, ctx.project);
            (*pole, bg)
        })
        .collect();

    // Active repeater template context (linted once with sample data[0], §1.13).
    let child_repeater = node.repeater.as_ref().or(active_repeater);

    // ── Material backdrop blur depth (§1.15) ────────────────────────────
    let node_has_blur = node_has_backdrop_blur(node, ctx.project);
    let next_blur_depth = if node_has_blur {
        if state_name.is_none() {
            *ctx.blur_count += 1;
        }
        if blur_depth >= 1 {
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::ExpensiveMaterialStack,
                LintSeverity::Warning,
                LintCategory::Layout,
                node_target(ctx, node, &node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Nested backdrop blur on \"{node_name}\""),
                format!(
                    "\"{node_name}\" applies a backdrop blur inside {} ancestor backdrop blur layer{}. Nested blurs compound GPU pass cost and reduce legibility.",
                    blur_depth,
                    if blur_depth == 1 { "" } else { "s" }
                ),
                None,
            );
        }
        blur_depth + 1
    } else {
        blur_depth
    };

    // ── 3D & Perspective hierarchy lints ────────────────────────────────
    let eff_3d_style = node.effective_style(ctx.size_class);
    if eff_3d_style.has_foreshortened_3d() && !anc_3d.has_perspective {
        let fix = anc_3d
            .nearest_container_id
            .map(|parent_id| LintFix::AddParentPerspective {
                screen_idx: ctx.screen_idx,
                node_id: parent_id.to_string(),
                distance: 800.0,
            });
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::Transform3dWithoutPerspective,
            LintSeverity::Warning,
            LintCategory::Layout,
            node_target(ctx, node, &node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("3D transform on \"{node_name}\" has no perspective camera"),
            format!(
                "\"{node_name}\" uses 3D tilt or depth offset without an ancestor perspective distance, so foreshortening will appear flat. Add a perspective depth to its parent container."
            ),
            fix,
        );
    }
    if eff_3d_style.has_3d_transform()
        && let Some((ancestor_id, ancestor_name)) = anc_3d.flattening_3d_ancestor
    {
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::Nested3dFlattenedByParent,
            LintSeverity::Warning,
            LintCategory::Layout,
            node_target(ctx, node, &node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("Nested 3D transform on \"{node_name}\" is flattened by \"{ancestor_name}\""),
            format!(
                "\"{node_name}\" sits inside \"{ancestor_name}\", which also uses a 3D transform without Keep Children in 3D enabled. Enable Keep Children in 3D on \"{ancestor_name}\" so nested depth composes properly."
            ),
            Some(LintFix::EnablePreserve3d {
                screen_idx: ctx.screen_idx,
                node_id: ancestor_id.to_string(),
            }),
        );
    }

    // ── Text contrast across all active theme poles (§1.8) ──────────────
    if !is_disabled {
        check_node_text_contrast(
            node,
            &node_name,
            parent_bgs,
            node_opacity,
            state_name,
            child_repeater,
            ctx,
        );
    }

    // ── Touch target minimum size (§1.8 + §1.10) ────────────────────────
    if !is_disabled && is_interactive_widget(node) {
        check_touch_target(node, &node_name, state_name, ctx);
    }

    // ── Text clipping (§1.8) ────────────────────────────────────────────
    check_text_clipping(node, &node_name, state_name, child_repeater, ctx);

    // ── Outer drop-shadow clipping against enclosing ScrollView ─────────
    if let Some(anc) = scroll_ancestor {
        check_shadow_clipping(node, &node_name, state_name, anc, ctx);
    }

    // ── Readability hints (§1.8) ────────────────────────────────────────
    check_readability(node, &node_name, state_name, child_repeater, ctx);

    // ── IconButton missing tooltip (§1.20) ──────────────────────────────
    if let Widget::IconButton { icon, label, .. } = &node.widget {
        let has_tip = node
            .tooltip
            .as_ref()
            .is_some_and(|t| !t.text.trim().is_empty());
        if !has_tip {
            let suggested = if !label.trim().is_empty() {
                label.trim().to_string()
            } else if let Some(n) = node.name.as_deref().filter(|s| !s.trim().is_empty()) {
                n.trim().to_string()
            } else {
                prettify_icon_name(icon)
            };
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::IconButtonMissingTooltip,
                LintSeverity::Warning,
                LintCategory::Accessibility,
                node_target(ctx, node, &node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Icon button \"{node_name}\" has no tooltip"),
                "Icon-only buttons without a hover tooltip lack a visible cue for sighted pointer users and weaken discoverability.".to_string(),
                Some(LintFix::AddIconButtonTooltip {
                    screen_idx: ctx.screen_idx,
                    node_id: node.id.0.clone(),
                    text: suggested,
                }),
            );
        }
    }

    // ── Form validation checks (§1.21) ──────────────────────────────────
    check_form_validation(node, &node_name, state_name, parent_explicit_height, ctx);

    // ── Accessibility role, label, and keyboard completeness (§4.2) ─────
    if !is_disabled {
        check_accessibility_semantics(node, &node_name, adjacent_label, state_name, ctx);
    }

    // ── Overlapping sibling widgets on laid-out active screen (§1.8) ────
    if state_name.is_none() && !matches!(node.widget, Widget::ZStack) && node.children.len() > 1 {
        check_overlapping_children(node, ctx);
    }

    // ── Recurse into children ───────────────────────────────────────────
    let my_explicit_h = match node.style.height {
        Some(Dimension::Px(h)) => Some(h),
        _ => None,
    };
    let own_padding = lint_resolve_edges(
        node.style.padding.as_ref(),
        node.style.tokens.padding.as_deref(),
        ctx.project,
        ctx.poles.first().map(|(_, cfg)| cfg),
    );
    let visible_indices: Vec<usize> = node
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.hidden)
        .map(|(i, _)| i)
        .collect();
    let first_visible = visible_indices.first().copied();
    let last_visible = visible_indices.last().copied();
    let child_scroll_base: Option<ScrollClipAncestor> = if matches!(node.widget, Widget::ScrollView)
    {
        Some(ScrollClipAncestor {
            scroll_id: node.id.0.clone(),
            scroll_name: node_name.clone(),
            inset: own_padding,
            flush_left: true,
            flush_right: true,
            flush_top: true,
            direction: node_direction,
        })
    } else {
        scroll_ancestor.map(|anc| {
            let mut next = anc.clone();
            let own_margin = lint_resolve_edges(
                node.style.margin.as_ref(),
                node.style.tokens.margin.as_deref(),
                ctx.project,
                ctx.poles.first().map(|(_, cfg)| cfg),
            );
            for i in 0..4 {
                next.inset[i] += own_padding[i] + own_margin[i];
            }
            next
        })
    };
    let child_anc_3d = Ancestor3dContext {
        has_perspective: anc_3d.has_perspective || eff_3d_style.perspective.is_some(),
        nearest_container_id: if node.widget.is_container() {
            Some(node.id.0.as_str())
        } else {
            anc_3d.nearest_container_id
        },
        flattening_3d_ancestor: if eff_3d_style.has_3d_transform()
            && eff_3d_style.transform_style != Some(TransformStyleKind::Preserve3d)
        {
            Some((node.id.0.as_str(), node_name.as_str()))
        } else {
            anc_3d.flattening_3d_ancestor
        },
    };
    for (child_idx, child) in node.children.iter().enumerate() {
        let adj = infer_adjacent_label(&node.children, child_idx);
        let child_anc = child_scroll_base.as_ref().map(|base| {
            let mut a = base.clone();
            match node.widget {
                Widget::HStack { .. } => {
                    if node_direction.is_rtl() {
                        a.flush_right &= Some(child_idx) == first_visible;
                        a.flush_left &= Some(child_idx) == last_visible;
                    } else {
                        a.flush_left &= Some(child_idx) == first_visible;
                        a.flush_right &= Some(child_idx) == last_visible;
                    }
                }
                Widget::VStack { .. } => {
                    a.flush_top &= Some(child_idx) == first_visible;
                }
                _ => {}
            }
            a
        });
        walk_node(
            child,
            &node_bgs,
            node_opacity,
            next_blur_depth,
            state_name,
            child_repeater,
            my_explicit_h,
            adj.as_deref(),
            child_anc.as_ref(),
            node_direction,
            child_anc_3d,
            ctx,
        );
    }

    // ── Recurse into named state subtrees (§1.16) ───────────────────────
    for (variant_name, variant_root) in &node.states {
        walk_node(
            variant_root,
            parent_bgs,
            parent_opacity,
            blur_depth,
            Some(variant_name.as_str()),
            active_repeater,
            parent_explicit_height,
            adjacent_label,
            scroll_ancestor,
            parent_direction,
            anc_3d,
            ctx,
        );
    }
}

// =============================================================================
// Individual Rule Implementations
// =============================================================================

fn check_node_text_contrast(
    node: &WidgetNode,
    node_name: &str,
    parent_bgs: &[(ThemePole, Color)],
    effective_opacity: f32,
    state_name: Option<&str>,
    repeater: Option<&RepeaterBinding>,
    ctx: &mut WalkContext<'_>,
) {
    let Some(sample_text) = extract_widget_text(node, repeater) else {
        return;
    };
    if sample_text.trim().is_empty() {
        return;
    }

    // Built-in themes are pre-calibrated; skip untouched built-in chrome controls
    // (Button/Chip) when the user has not overridden their text color, background,
    // or opacity so built-in defaults never nudge users into hardcoding hex colors.
    let is_custom_theme = ctx.project.app_theme == crate::description::AppTheme::Custom;
    if !is_custom_theme
        && matches!(node.widget, Widget::Button { .. } | Widget::Chip { .. })
        && node.style.text_color.is_none()
        && node.style.background.is_none()
        && effective_opacity >= 0.99
    {
        return;
    }

    let mut worst_ratio = f32::INFINITY;
    let mut worst_target = 4.5_f32;
    let mut failing_poles: Vec<(ThemePole, f32, f32, Color, Color)> = Vec::new();
    let mut default_passes_all = true;

    for ((pole, cfg), (_, p_bg)) in ctx.poles.iter().zip(parent_bgs.iter()) {
        let Some((fg, bg, is_large, has_explicit_fg)) =
            resolve_widget_text_pair(node, *p_bg, effective_opacity, cfg, ctx.project)
        else {
            continue;
        };
        let target = if is_large { 3.0 } else { 4.5 };
        let ratio = contrast_ratio(fg, bg);
        if ratio + 0.01 < target {
            if ratio < worst_ratio {
                worst_ratio = ratio;
                worst_target = target;
            }
            failing_poles.push((*pole, ratio, target, fg, bg));
        }

        if has_explicit_fg {
            // Check whether clearing `text_color` back to theme default passes on this pole.
            let mut cleared = node.clone();
            cleared.style.text_color = None;
            if let Some((d_fg, d_bg, d_large, _)) =
                resolve_widget_text_pair(&cleared, *p_bg, effective_opacity, cfg, ctx.project)
            {
                let d_target = if d_large { 3.0 } else { 4.5 };
                if contrast_ratio(d_fg, d_bg) + 0.01 < d_target {
                    default_passes_all = false;
                }
            }
        } else {
            default_passes_all = false;
        }
    }

    if failing_poles.is_empty() {
        // Normal-vision WCAG AA passed: check Color Vision Deficiency AA and WCAG AAA (§4.2).
        let mut worst_cvd: Option<(ColorVisionMode, ThemePole, f32, f32, Color, Color)> = None;
        let mut cvd_failures: Vec<String> = Vec::new();
        let mut worst_aaa: Option<(ThemePole, f32, f32, Color, Color)> = None;

        for ((pole, cfg), (_, p_bg)) in ctx.poles.iter().zip(parent_bgs.iter()) {
            let Some((fg, bg, is_large, _)) =
                resolve_widget_text_pair(node, *p_bg, effective_opacity, cfg, ctx.project)
            else {
                continue;
            };
            let aa_target = if is_large { 3.0 } else { 4.5 };
            let aaa_target = if is_large { 4.5 } else { 7.0 };

            let normal_ratio = contrast_ratio(fg, bg);
            if normal_ratio + 0.01 < aaa_target
                && worst_aaa.as_ref().is_none_or(|w| normal_ratio < w.1)
            {
                worst_aaa = Some((*pole, normal_ratio, aaa_target, fg, bg));
            }

            for mode in ColorVisionMode::DEFICIENCIES {
                let sim_ratio = mode.simulated_contrast_ratio(fg, bg);
                if sim_ratio + 0.01 < aa_target {
                    cvd_failures.push(format!("{} {:.2}:1", mode.label(), sim_ratio));
                    if worst_cvd.as_ref().is_none_or(|w| sim_ratio < w.2) {
                        worst_cvd = Some((mode, *pole, sim_ratio, aa_target, fg, bg));
                    }
                }
            }
        }

        if let Some((mode, _, sim_ratio, target, fg, bg)) = worst_cvd {
            let nudged = nudge_lightness_for_contrast(fg.with_alpha(1.0), bg, target + 0.8);
            let fix = (ColorVisionMode::DEFICIENCIES
                .iter()
                .all(|m| m.simulated_contrast_ratio(nudged, bg) + 0.01 >= target)
                && contrast_ratio(nudged, bg) + 0.01 >= target)
                .then(|| LintFix::NudgeTextColor {
                    screen_idx: ctx.screen_idx,
                    node_id: node.id.0.clone(),
                    target_color: ColorValue::from_color(nudged),
                });
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::ColorBlindContrast,
                LintSeverity::Warning,
                LintCategory::Contrast,
                node_target(ctx, node, node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!(
                    "Low {} contrast ({sim_ratio:.2}:1) on \"{node_name}\"",
                    mode.label()
                ),
                format!(
                    "Simulated contrast drops below WCAG AA ({target:.1}:1): {}.",
                    cvd_failures.join(", ")
                ),
                fix,
            );
        }

        if let Some((pole, ratio, aaa_target, fg, bg)) = worst_aaa {
            let pole_str = match pole {
                ThemePole::Light => "Light",
                ThemePole::Dark => "Dark",
            };
            let nudged = nudge_lightness_for_contrast(fg.with_alpha(1.0), bg, aaa_target);
            let fix = (contrast_ratio(nudged, bg) + 0.01 >= aaa_target).then(|| {
                LintFix::NudgeTextColor {
                    screen_idx: ctx.screen_idx,
                    node_id: node.id.0.clone(),
                    target_color: ColorValue::from_color(nudged),
                }
            });
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::TextContrastAaa,
                LintSeverity::Info,
                LintCategory::Contrast,
                node_target(ctx, node, node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Below WCAG AAA contrast ({ratio:.2}:1) on \"{node_name}\""),
                format!(
                    "{pole_str} mode measures {ratio:.2}:1 (WCAG AAA recommends {aaa_target:.1}:1)."
                ),
                fix,
            );
        }

        return;
    }

    // Error when completely unreadable (< 2.0:1, blocks export); Warning when below WCAG AA.
    let severity = if worst_ratio < 2.0 {
        LintSeverity::Error
    } else {
        LintSeverity::Warning
    };

    let pole_details: Vec<String> = failing_poles
        .iter()
        .map(|(pole, ratio, _, _, _)| {
            let p = match pole {
                ThemePole::Light => "Light",
                ThemePole::Dark => "Dark",
            };
            format!("{p} {ratio:.2}:1")
        })
        .collect();

    let summary = if severity == LintSeverity::Error {
        format!("Unreadable contrast ({worst_ratio:.2}:1) on \"{node_name}\"")
    } else {
        format!("Low text contrast ({worst_ratio:.2}:1) on \"{node_name}\"")
    };
    let detail = format!(
        "Measured {} (WCAG AA requires {:.1}:1 for {}).",
        pole_details.join(", "),
        worst_target,
        if worst_target <= 3.0 {
            "large text"
        } else {
            "body text"
        }
    );

    let fix = if node.style.text_color.is_some() && default_passes_all {
        Some(LintFix::ClearTextColor {
            screen_idx: ctx.screen_idx,
            node_id: node.id.0.clone(),
        })
    } else if node.style.text_color.is_none() && node.style.opacity.is_some_and(|o| o < 0.99) {
        let cur_opacity = node.style.opacity.unwrap_or(0.5);
        let passes_at = |cand: f32| {
            ctx.poles
                .iter()
                .zip(parent_bgs.iter())
                .all(|((_, cfg), (_, p_bg))| {
                    let Some((p_fg, p_bg_eff, p_large, _)) =
                        resolve_widget_text_pair(node, *p_bg, cand, cfg, ctx.project)
                    else {
                        return true;
                    };
                    let p_target = if p_large { 3.0 } else { 4.5 };
                    contrast_ratio(p_fg, p_bg_eff) + 0.01 >= p_target
                })
        };
        if passes_at(1.0) {
            let mut lo = cur_opacity;
            let mut hi = 1.0_f32;
            for _ in 0..10 {
                let mid = (lo + hi) * 0.5;
                if passes_at(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            Some(LintFix::RaiseOpacityForContrast {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
                opacity: hi.clamp(0.0, 1.0),
            })
        } else {
            None
        }
    } else {
        failing_poles.first().and_then(|(_, _, target, fg, bg)| {
            let nudged = nudge_lightness_for_contrast(fg.with_alpha(1.0), *bg, *target);
            let passes_all_poles =
                ctx.poles
                    .iter()
                    .zip(parent_bgs.iter())
                    .all(|((_, cfg), (_, p_bg))| {
                        let Some((_, pole_bg, pole_large, _)) = resolve_widget_text_pair(
                            node,
                            *p_bg,
                            effective_opacity,
                            cfg,
                            ctx.project,
                        ) else {
                            return true;
                        };
                        let pole_target = if pole_large { 3.0 } else { 4.5 };
                        contrast_ratio(nudged, pole_bg) + 0.01 >= pole_target
                    });
            passes_all_poles.then(|| LintFix::NudgeTextColor {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
                target_color: ColorValue::from_color(nudged),
            })
        })
    };

    push_issue(
        ctx.project,
        ctx.issues,
        LintRuleId::TextContrast,
        severity,
        LintCategory::Contrast,
        node_target(ctx, node, node_name, state_name),
        node_key(ctx.screen_idx, &node.id.0, state_name),
        summary,
        detail,
        fix,
    );
}

fn check_touch_target(
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
    ctx: &mut WalkContext<'_>,
) {
    let min_size = ctx.min_touch;

    // Prefer real laid-out bounds when available for the active screen's default state;
    // otherwise inspect explicit pixel dimensions on the node.
    let measured = if state_name.is_none()
        && let Some(rect) = ctx.bounds.and_then(|b| b.get(&node.id.0))
        && rect.width > 0.0
        && rect.height > 0.0
    {
        Some((rect.width, rect.height))
    } else {
        explicit_widget_size(node)
    };

    let Some((w, h)) = measured else {
        return;
    };

    // Allow 1px rounding tolerance.
    if w + 1.0 < min_size || h + 1.0 < min_size {
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::TouchTargetTooSmall,
            LintSeverity::Warning,
            LintCategory::Layout,
            node_target(ctx, node, node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!(
                "Touch target too small ({:.0}\u{00D7}{:.0}px) on \"{node_name}\"",
                w, h
            ),
            format!(
                "Interactive control measures {:.0}\u{00D7}{:.0}px; minimum target for {} artboards is {:.0}\u{00D7}{:.0}px.",
                w, h, ctx.touch_kind, min_size, min_size
            ),
            Some(LintFix::EnsureMinTouchTarget {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
                min_size,
            }),
        );
    }
}

fn check_accessibility_semantics(
    node: &WidgetNode,
    node_name: &str,
    adjacent_label: Option<&str>,
    state_name: Option<&str>,
    ctx: &mut WalkContext<'_>,
) {
    if node.accessibility.hidden {
        return;
    }

    let ann = synthesize_announcement(node, &node.widget, &node.style, None, None, adjacent_label);

    if ann.missing_label {
        let suggested = match &node.widget {
            Widget::IconButton { icon, .. } => prettify_icon_name(icon),
            Widget::Image { source, .. } => {
                let stem = std::path::Path::new(source)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(prettify_icon_name);
                stem.or_else(|| node.name.clone())
                    .unwrap_or_else(|| "Image description".to_string())
            }
            _ => node
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| node.widget.type_name().to_string()),
        };
        let detail = match &node.widget {
            Widget::Image { .. } => {
                "Images without alt text or an accessible label cannot be described by screen readers (or mark decorative images as Hidden from Screen Readers)."
                    .to_string()
            }
            _ => format!(
                "Screen readers will announce \"{}\" with no accessible name. Add an accessible label or visible text.",
                ann.spoken
            ),
        };
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::MissingAccessibleLabel,
            LintSeverity::Warning,
            LintCategory::Accessibility,
            node_target(ctx, node, node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("\"{node_name}\" is missing an accessible label"),
            detail,
            Some(LintFix::SetAccessibleLabel {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
                label: suggested,
            }),
        );
    }

    if ann.missing_role {
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::MissingAccessibleRole,
            LintSeverity::Warning,
            LintCategory::Accessibility,
            node_target(ctx, node, node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("Interactive \"{node_name}\" has no semantic role"),
            format!(
                "{} binds pointer events without an interactive accessibility role (e.g. Button or Link), so assistive technology treats it as static content.",
                node.widget.type_name()
            ),
            Some(LintFix::SetAccessibleRole {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
                role: AccessibleRole::Button,
            }),
        );
    }

    if node_has_pointer_event(node) && !node_is_keyboard_focusable(node, &node.widget) {
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::MouseOnlyInteraction,
            LintSeverity::Warning,
            LintCategory::Accessibility,
            node_target(ctx, node, node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("\"{node_name}\" is clickable by mouse but not reachable by keyboard"),
            format!(
                "{} handles pointer events but is excluded from keyboard Tab traversal. Enable Keyboard Focusable or use a Button widget.",
                node.widget.type_name()
            ),
            Some(LintFix::MakeKeyboardFocusable {
                screen_idx: ctx.screen_idx,
                node_id: node.id.0.clone(),
            }),
        );
    }
}

fn check_focus_order_backtracks(
    project: &Project,
    screen_idx: usize,
    screen: &Screen,
    bounds: &HashMap<String, Rect>,
    base_direction: ResolvedDirection,
    issues: &mut Vec<LintIssue>,
) {
    let size_class = project.breakpoints.classify(screen.width);
    let focus_map = analyze_screen_focus_with_direction(
        project,
        screen,
        size_class,
        &BTreeMap::new(),
        base_direction,
    );
    let resolved: Vec<(&crate::focus_overlay::FocusStop, Rect)> = focus_map
        .stops
        .iter()
        .filter_map(|stop| bounds.get(&stop.node_id).map(|rect| (stop, *rect)))
        .collect();

    for pair in resolved.windows(2) {
        let (from, from_rect) = pair[0];
        let (to, to_rect) = pair[1];
        if is_reading_order_backtrack(from_rect, to_rect, to.reading_direction) {
            let backward_inline = match to.reading_direction {
                ResolvedDirection::Ltr => "right-to-left",
                ResolvedDirection::Rtl => "left-to-right",
            };
            push_issue(
                project,
                issues,
                LintRuleId::FocusOrderBacktrack,
                LintSeverity::Warning,
                LintCategory::Accessibility,
                LintTarget::Node {
                    screen_idx,
                    screen_name: screen.name.clone(),
                    node_id: to.node_id.clone(),
                    node_name: to.display_name.clone(),
                    state_name: None,
                },
                format!("focus-backtrack::{screen_idx}::{}", to.node_id),
                format!(
                    "Focus order jumps backward (#{} \u{2192} #{}) at \"{}\"",
                    from.order, to.order, to.display_name
                ),
                format!(
                    "Tabbing from \"{}\" (#{}) to \"{}\" (#{}) moves upward or {backward_inline} against visual reading order.",
                    from.display_name, from.order, to.display_name, to.order
                ),
                None,
            );
        }
    }
}

fn check_text_clipping(
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
    repeater: Option<&RepeaterBinding>,
    ctx: &mut WalkContext<'_>,
) {
    let Some(text) = extract_widget_text(node, repeater) else {
        return;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }

    let cfg = &ctx.poles[0].1;
    let (font_size, _) = resolve_font_metrics(node, cfg);
    let char_count = trimmed.chars().count() as f32;
    let est_text_w = char_count * font_size * 0.56;
    let line_h = font_size * 1.35;

    let (avail_w, avail_h, single_line) = match &node.widget {
        Widget::Button { .. } => {
            let w = match node.style.width {
                Some(Dimension::Px(px)) => Some((px - 16.0).max(0.0)),
                _ => state_name
                    .is_none()
                    .then(|| {
                        ctx.bounds
                            .and_then(|b| b.get(&node.id.0))
                            .map(|r| (r.width - 16.0).max(0.0))
                    })
                    .flatten(),
            };
            let h = match node.style.height {
                Some(Dimension::Px(px)) => Some(px),
                _ => None,
            };
            (w, h, true)
        }
        Widget::Label { .. } | Widget::RichLabel { .. } => {
            let w = match node.style.width {
                Some(Dimension::Px(px)) => Some(px),
                _ => match node.style.max_width {
                    Some(Dimension::Px(px)) => Some(px),
                    _ => None,
                },
            };
            let h = match node.style.height {
                Some(Dimension::Px(px)) => Some(px),
                _ => match node.style.max_height {
                    Some(Dimension::Px(px)) => Some(px),
                    _ => None,
                },
            };
            (w, h, false)
        }
        _ => return,
    };

    let mut clipped_reason = None;
    if single_line {
        if let Some(w) = avail_w
            && w > 0.0
            && est_text_w > w * 1.15
        {
            clipped_reason = Some(format!(
                "Text (~{est_text_w:.0}px) exceeds available width ({w:.0}px) and will clip or truncate."
            ));
        }
        if clipped_reason.is_none()
            && let Some(h) = avail_h
            && h > 0.0
            && h + 1.0 < font_size * 1.15
        {
            clipped_reason = Some(format!(
                "Fixed height ({h:.0}px) is smaller than font line height ({line_h:.0}px)."
            ));
        }
    } else if let Some(h) = avail_h
        && h > 0.0
    {
        let est_lines = if let Some(w) = avail_w
            && w > 1.0
        {
            (est_text_w / w).ceil().max(1.0)
        } else {
            trimmed.lines().count().max(1) as f32
        };
        let needed_h = est_lines * line_h;
        if needed_h > h * 1.12 {
            clipped_reason = Some(format!(
                "Estimated text height (~{needed_h:.0}px for {:.0} line{}) exceeds constrained height ({h:.0}px).",
                est_lines,
                if est_lines <= 1.0 { "" } else { "s" }
            ));
        }
    }

    if let Some(detail) = clipped_reason {
        push_issue(
            ctx.project,
            ctx.issues,
            LintRuleId::TextClipped,
            LintSeverity::Warning,
            LintCategory::Layout,
            node_target(ctx, node, node_name, state_name),
            node_key(ctx.screen_idx, &node.id.0, state_name),
            format!("Text may clip on \"{node_name}\""),
            detail,
            None,
        );
    }
}

fn check_readability(
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
    repeater: Option<&RepeaterBinding>,
    ctx: &mut WalkContext<'_>,
) {
    let cfg = &ctx.poles[0].1;

    // 1. Body text size outside 11..=24px
    if matches!(node.widget, Widget::Label { .. } | Widget::RichLabel { .. }) {
        let is_body_tier = matches!(
            node.style.text_tier,
            None | Some(DescTextTier::Body | DescTextTier::Control | DescTextTier::Callout)
        );
        if is_body_tier && let Some(sz) = node.style.font_size {
            if sz < 11.0 {
                push_issue(
                    ctx.project,
                    ctx.issues,
                    LintRuleId::BodyFontSizeRange,
                    LintSeverity::Info,
                    LintCategory::Readability,
                    node_target(ctx, node, node_name, state_name),
                    node_key(ctx.screen_idx, &node.id.0, state_name),
                    format!("Small body text ({sz:.0}px) on \"{node_name}\""),
                    "Body text below 11px is difficult to read on standard displays. Consider 12–16px or an explicit Caption tier.".to_string(),
                    Some(LintFix::ClampFontSize {
                        screen_idx: ctx.screen_idx,
                        node_id: node.id.0.clone(),
                        size: 12.0,
                    }),
                );
            } else if sz > 24.0 {
                push_issue(
                    ctx.project,
                    ctx.issues,
                    LintRuleId::BodyFontSizeRange,
                    LintSeverity::Info,
                    LintCategory::Readability,
                    node_target(ctx, node, node_name, state_name),
                    node_key(ctx.screen_idx, &node.id.0, state_name),
                    format!("Oversized body text ({sz:.0}px) on \"{node_name}\""),
                    "Body text above 24px is outside the typical readable range; assign a Heading/Title/Display text tier or reduce font size.".to_string(),
                    Some(LintFix::ClampFontSize {
                        screen_idx: ctx.screen_idx,
                        node_id: node.id.0.clone(),
                        size: 20.0,
                    }),
                );
            }
        }

        // 2. Line length exceeding ~80 characters
        if let Some(text) = extract_widget_text(node, repeater) {
            let char_len = text.trim().chars().count();
            if char_len > 80 {
                let (font_size, _) = resolve_font_metrics(node, cfg);
                let width = match node.style.max_width.or(node.style.width) {
                    Some(Dimension::Px(px)) => Some(px),
                    _ => state_name
                        .is_none()
                        .then(|| ctx.bounds.and_then(|b| b.get(&node.id.0)).map(|r| r.width))
                        .flatten(),
                };
                if let Some(w) = width {
                    let est_chars_per_line = w / (font_size * 0.52).max(1.0);
                    if est_chars_per_line > 85.0 {
                        push_issue(
                            ctx.project,
                            ctx.issues,
                            LintRuleId::LineLengthTooLong,
                            LintSeverity::Info,
                            LintCategory::Readability,
                            node_target(ctx, node, node_name, state_name),
                            node_key(ctx.screen_idx, &node.id.0, state_name),
                            format!("Long line length (~{est_chars_per_line:.0} chars) on \"{node_name}\""),
                            "Lines wider than ~80 characters slow reading. Consider setting a max width (e.g. 560–680px).".to_string(),
                            None,
                        );
                    }
                }
            }
        }
    }

    // 3. Cramped text padding (< 4px on bordered/filled container with direct text children)
    if matches!(
        node.widget,
        Widget::Panel { .. } | Widget::VStack { .. } | Widget::HStack { .. }
    ) {
        let has_visual_box = node.style.background.is_some()
            || node.style.material.is_some()
            || node
                .style
                .border_width
                .as_ref()
                .is_some_and(|e| e.prominent_value() > 0.0)
            || matches!(node.widget, Widget::Panel { .. });

        let has_direct_text_child = node.children.iter().any(|c| {
            !c.hidden && matches!(c.widget, Widget::Label { .. } | Widget::RichLabel { .. })
        });

        if has_visual_box && has_direct_text_child {
            let min_edge = match &node.style.padding {
                Some(Edges::Uniform(v)) => Some(*v),
                Some(Edges::Individual {
                    top,
                    right,
                    bottom,
                    left,
                }) => Some(top.min(*right).min(*bottom).min(*left)),
                None => {
                    // Panel inherits theme panel.padding (>= 12px); VStack/HStack default to 0px.
                    if matches!(node.widget, Widget::Panel { .. }) {
                        None
                    } else {
                        Some(0.0)
                    }
                }
            };
            if let Some(p) = min_edge
                && p < 4.0
            {
                push_issue(
                    ctx.project,
                    ctx.issues,
                    LintRuleId::CrampedTextPadding,
                    LintSeverity::Info,
                    LintCategory::Readability,
                    node_target(ctx, node, node_name, state_name),
                    node_key(ctx.screen_idx, &node.id.0, state_name),
                    format!("Cramped text padding ({p:.0}px) in \"{node_name}\""),
                    "Text sits within 4px of a styled container edge. Adding at least 8px padding improves legibility.".to_string(),
                    Some(LintFix::SetContainerPadding {
                        screen_idx: ctx.screen_idx,
                        node_id: node.id.0.clone(),
                        padding: 8.0,
                    }),
                );
            }
        }
    }
}

fn check_form_validation(
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
    parent_explicit_height: Option<f32>,
    ctx: &mut WalkContext<'_>,
) {
    let is_input = matches!(
        node.widget,
        Widget::TextInput { .. }
            | Widget::TextArea { .. }
            | Widget::NumberInput { .. }
            | Widget::Select { .. }
            | Widget::Combobox { .. }
    );
    if !is_input {
        return;
    }

    // 1. Unvalidated likely-required input (§1.21)
    if node.validation.is_empty() {
        let placeholder = match &node.widget {
            Widget::TextInput { placeholder, .. }
            | Widget::TextArea { placeholder, .. }
            | Widget::Select { placeholder, .. }
            | Widget::Combobox { placeholder, .. } => placeholder.as_str(),
            _ => "",
        };
        let combined =
            format!("{} {}", node.name.as_deref().unwrap_or(""), placeholder).to_ascii_lowercase();

        let looks_email = combined.contains("email") || combined.contains("e-mail");
        let looks_url = combined.contains("url") || combined.contains("website");
        let looks_required = looks_email
            || looks_url
            || [
                "password",
                "passcode",
                "username",
                "full name",
                "first name",
                "last name",
                "phone",
                "address",
            ]
            .iter()
            .any(|kw| combined.contains(kw))
            || node
                .name
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case("name"));

        if looks_required {
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::UnvalidatedRequiredInput,
                LintSeverity::Info,
                LintCategory::Accessibility,
                node_target(ctx, node, node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Input \"{node_name}\" has no validation rules"),
                "Field name or placeholder suggests required user data. Consider adding a Required (or format) validation rule.".to_string(),
                Some(LintFix::AddRequiredValidation {
                    screen_idx: ctx.screen_idx,
                    node_id: node.id.0.clone(),
                    include_email: looks_email,
                    include_url: looks_url,
                }),
            );
        }
    } else {
        // 2. Error text clipping check (§1.21): input needs ~18px beneath it for the error caption.
        let control_h = node.widget.validation_control_height();
        let needed_with_error = control_h + 18.0;
        if let Some(Dimension::Px(h)) = node.style.height
            && h < needed_with_error
        {
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::ValidationErrorClipped,
                LintSeverity::Warning,
                LintCategory::Layout,
                node_target(ctx, node, node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Validation error may clip on \"{node_name}\""),
                format!(
                    "Fixed height ({h:.0}px) leaves insufficient room below the control for its inline validation message (needs ~{needed_with_error:.0}px or auto height)."
                ),
                None,
            );
        } else if let Some(ph) = parent_explicit_height
            && ph < needed_with_error
        {
            push_issue(
                ctx.project,
                ctx.issues,
                LintRuleId::ValidationErrorClipped,
                LintSeverity::Warning,
                LintCategory::Layout,
                node_target(ctx, node, node_name, state_name),
                node_key(ctx.screen_idx, &node.id.0, state_name),
                format!("Parent height may clip validation error on \"{node_name}\""),
                format!(
                    "Parent container has fixed height ({ph:.0}px), which may clip the inline validation message below \"{node_name}\"."
                ),
                None,
            );
        }
    }
}

fn check_overlapping_children(parent: &WidgetNode, ctx: &mut WalkContext<'_>) {
    let Some(bounds) = ctx.bounds else {
        return;
    };
    let visible: Vec<(&WidgetNode, Rect)> = parent
        .children
        .iter()
        .filter(|c| !c.hidden)
        .filter_map(|c| {
            let r = bounds.get(&c.id.0).copied()?;
            if r.width > 1.0 && r.height > 1.0 {
                Some((c, r))
            } else {
                None
            }
        })
        .collect();

    for i in 0..visible.len() {
        for j in (i + 1)..visible.len() {
            let (a, ra) = visible[i];
            let (b, rb) = visible[j];
            let overlap_x = (ra.x + ra.width).min(rb.x + rb.width) - ra.x.max(rb.x);
            let overlap_y = (ra.y + ra.height).min(rb.y + rb.height) - ra.y.max(rb.y);
            if overlap_x > 4.0 && overlap_y > 4.0 {
                let a_name = node_display_name(a);
                let b_name = node_display_name(b);
                push_issue(
                    ctx.project,
                    ctx.issues,
                    LintRuleId::OverlappingWidgets,
                    LintSeverity::Warning,
                    LintCategory::Layout,
                    node_target(ctx, b, &b_name, None),
                    format!("overlap::{}::{}::{}", ctx.screen_idx, a.id.0, b.id.0),
                    format!("\"{a_name}\" overlaps \"{b_name}\""),
                    format!(
                        "Sibling widgets overlap by {:.0}\u{00D7}{:.0}px in layout, which may obscure content.",
                        overlap_x, overlap_y
                    ),
                    None,
                );
            }
        }
    }
}

fn collect_inactive_scheme_toggles(
    project: &Project,
    screen_idx: usize,
    screen: &Screen,
    node: &WidgetNode,
    issues: &mut Vec<LintIssue>,
) {
    if node.hidden {
        return;
    }
    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        if let Some(expanded) =
            crate::description::expand_component_instance_scoped(project, node, &node.id.0, None)
        {
            collect_inactive_scheme_toggles(project, screen_idx, screen, &expanded, issues);
        }
        return;
    }
    let has_toggle = node
        .events
        .values()
        .any(|a| matches!(a, crate::description::EventAction::ToggleColorScheme));
    if has_toggle {
        let node_name = node_display_name(node);
        push_issue(
            project,
            issues,
            LintRuleId::InactiveColorSchemeToggle,
            LintSeverity::Warning,
            LintCategory::Behavior,
            LintTarget::Node {
                screen_idx,
                screen_name: screen.name.clone(),
                node_id: node.id.0.clone(),
                node_name: node_name.clone(),
                state_name: None,
            },
            format!("scheme-toggle::{screen_idx}::{}", node.id.0),
            format!("Color-scheme toggle on \"{node_name}\" is inactive"),
            "Project appearance mode is set to Single, so Toggle Light / Dark has no effect at runtime. Switch to Follow OS mode or remove the binding.".to_string(),
            Some(LintFix::SwitchToAdaptiveAppearance),
        );
    }
    for child in &node.children {
        collect_inactive_scheme_toggles(project, screen_idx, screen, child, issues);
    }
    for variant in node.states.values() {
        collect_inactive_scheme_toggles(project, screen_idx, screen, variant, issues);
    }
}

fn evaluate_reaction_and_shortcut_lints(project: &Project, issues: &mut Vec<LintIssue>) {
    let widget_events = project.widget_fired_events();
    let triggered = project.triggered_events();

    let mut seen_combos: BTreeMap<
        (Vec<crate::description::ShortcutModifier>, String),
        Vec<String>,
    > = BTreeMap::new();
    for sc in &project.keyboard_shortcuts {
        seen_combos
            .entry(sc.canonical_combo())
            .or_default()
            .push(sc.event.clone());
        if let Some(reason) = sc.platform_conflict_warning() {
            push_issue(
                project,
                issues,
                LintRuleId::PlatformShortcutConflict,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Event {
                    event: sc.event.clone(),
                },
                format!("shortcut-os::{}::{}", sc.display_string(), sc.event),
                format!("Shortcut {} conflicts with OS binding", sc.display_string()),
                format!("{} ({reason})", sc.display_string()),
                None,
            );
        }
        if !sc.event.trim().is_empty() && !widget_events.contains(&sc.event) {
            push_issue(
                project,
                issues,
                LintRuleId::OrphanedShortcut,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Event {
                    event: sc.event.clone(),
                },
                format!("shortcut-orphan::{}", sc.event),
                format!(
                    "Shortcut {} fires shortcut-only event \"{}\"",
                    sc.display_string(),
                    sc.event
                ),
                format!(
                    "No visible widget fires \"{}\". Bind a widget event or remove the shortcut.",
                    sc.event
                ),
                Some(LintFix::RemoveOrphanedShortcut {
                    event: sc.event.clone(),
                }),
            );
        }
    }
    for ((mods, key), events) in seen_combos {
        if events.len() > 1 {
            let sample = crate::description::KeyboardShortcut::new(key, mods, "");
            push_issue(
                project,
                issues,
                LintRuleId::DuplicateShortcut,
                LintSeverity::Error,
                LintCategory::Behavior,
                LintTarget::Event {
                    event: events[0].clone(),
                },
                format!("shortcut-dup::{}", sample.display_string()),
                format!("Duplicate shortcut {}", sample.display_string()),
                format!(
                    "Shortcut {} is bound to multiple events: {}.",
                    sample.display_string(),
                    events.join(", ")
                ),
                None,
            );
        }
    }

    for event in project.toast_reactions.keys() {
        if !triggered.contains(event) {
            push_issue(
                project,
                issues,
                LintRuleId::OrphanedToastReaction,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Event {
                    event: event.clone(),
                },
                format!("toast-orphan::{event}"),
                format!("Orphaned toast reaction for \"{event}\""),
                format!("No widget, shortcut, or reaction triggers \"{event}\"."),
                Some(LintFix::RemoveOrphanedToast {
                    event: event.clone(),
                }),
            );
        }
    }

    for event in project.confirmation_guards.keys() {
        if !triggered.contains(event) {
            push_issue(
                project,
                issues,
                LintRuleId::OrphanedConfirmationGuard,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Event {
                    event: event.clone(),
                },
                format!("guard-orphan::{event}"),
                format!("Orphaned confirmation guard for \"{event}\""),
                format!("No widget, shortcut, or reaction triggers \"{event}\"."),
                Some(LintFix::RemoveOrphanedGuard {
                    event: event.clone(),
                }),
            );
        }
    }

    for event in &widget_events {
        if crate::description::is_destructive_event_name(event) {
            if !project.confirmation_guards.contains_key(event) {
                push_issue(
                    project,
                    issues,
                    LintRuleId::UnguardedDestructiveEvent,
                    LintSeverity::Info,
                    LintCategory::Behavior,
                    LintTarget::Event {
                        event: event.clone(),
                    },
                    format!("destructive-guard::{event}"),
                    format!("Destructive event \"{event}\" has no confirmation guard"),
                    "Adding a confirmation guard prevents accidental data loss.".to_string(),
                    Some(LintFix::AddConfirmationGuard {
                        event: event.clone(),
                    }),
                );
            }
            let has_undo_toast = project
                .toast_reactions
                .get(event)
                .is_some_and(|t| t.action.is_some());
            if !has_undo_toast {
                push_issue(
                    project,
                    issues,
                    LintRuleId::DestructiveEventMissingUndoToast,
                    LintSeverity::Info,
                    LintCategory::Behavior,
                    LintTarget::Event {
                        event: event.clone(),
                    },
                    format!("destructive-toast::{event}"),
                    format!("Destructive event \"{event}\" has no undo toast"),
                    "Consider attaching a toast reaction with an Undo action button.".to_string(),
                    None,
                );
            }
        }
    }
}

fn evaluate_i18n_lints(project: &Project, issues: &mut Vec<LintIssue>) {
    if !project.i18n.fluent_enabled
        && project.i18n.locales.is_empty()
        && !project.uses_i18n_bindings()
    {
        return;
    }

    // 1. Fluent syntax / locale-tag errors per locale bundle.
    for (tag, diagnostics) in project.i18n.validate_locales() {
        push_issue(
            project,
            issues,
            LintRuleId::InvalidFluentSyntax,
            LintSeverity::Warning,
            LintCategory::Behavior,
            LintTarget::Locale {
                locale: tag.clone(),
            },
            format!("i18n-syntax::{tag}"),
            format!("Translation syntax error in {tag}"),
            diagnostics.join(" · "),
            None,
        );
    }

    // 2. Missing translations across target locales (powered by `lumina_ui::i18n::audit_catalog`).
    let primary_tag = project.i18n.primary_locale_tag();
    if let Some(audit) = project.i18n.audit_missing_translations() {
        for (tag, loc_audit) in &audit.locales {
            if loc_audit.missing_keys.is_empty() {
                continue;
            }
            let count = loc_audit.missing_keys.len();
            let preview: Vec<&str> = loc_audit
                .missing_keys
                .iter()
                .take(4)
                .map(String::as_str)
                .collect();
            let suffix = if count > 4 {
                format!(" (+{} more)", count - 4)
            } else {
                String::new()
            };
            push_issue(
                project,
                issues,
                LintRuleId::MissingTranslation,
                LintSeverity::Warning,
                LintCategory::Behavior,
                LintTarget::Locale {
                    locale: tag.clone(),
                },
                format!("i18n-missing::{tag}"),
                format!(
                    "{tag} is missing {count} {} from {primary_tag}",
                    if count == 1 { "key" } else { "keys" }
                ),
                format!("Missing: {}{suffix}", preview.join(", ")),
                Some(LintFix::SeedMissingTranslations {
                    locale: tag.clone(),
                }),
            );
        }
    }

    // 3. Unresolved `"i18n:<key>"` widget bindings against the primary locale.
    let known_primary_keys: std::collections::HashSet<String> = project
        .i18n
        .locales
        .get(&primary_tag)
        .map(|src| {
            crate::description::ProjectI18n::parse_ftl_entries(src)
                .into_iter()
                .map(|(k, _)| k)
                .collect()
        })
        .unwrap_or_default();

    fn walk_i18n_bindings(
        project: &Project,
        screen_idx: usize,
        screen_name: &str,
        node: &WidgetNode,
        primary_tag: &str,
        known_keys: &std::collections::HashSet<String>,
        issues: &mut Vec<LintIssue>,
    ) {
        if node.hidden {
            return;
        }
        for (prop_key, expr) in &node.bindings {
            if let Some(msg_id) = crate::description::parse_i18n_binding(expr)
                && !known_keys.contains(msg_id)
            {
                let fallback = match (&node.widget, prop_key.as_str()) {
                    (Widget::Label { text } | Widget::RichLabel { text }, "text") => text.clone(),
                    (Widget::Button { text, .. }, "text") => text.clone(),
                    (Widget::Checkbox { label, .. } | Widget::Toggle { label, .. }, "label") => {
                        label.clone()
                    }
                    (
                        Widget::TextInput { placeholder, .. }
                        | Widget::TextArea { placeholder, .. }
                        | Widget::Select { placeholder, .. }
                        | Widget::Combobox { placeholder, .. }
                        | Widget::DatePicker { placeholder, .. },
                        "placeholder",
                    ) => placeholder.clone(),
                    (Widget::Badge { text, .. } | Widget::Chip { text, .. }, "text") => {
                        text.clone()
                    }
                    _ => msg_id.to_string(),
                };
                push_issue(
                    project,
                    issues,
                    LintRuleId::UnresolvedI18nKey,
                    LintSeverity::Warning,
                    LintCategory::Behavior,
                    LintTarget::Node {
                        screen_idx,
                        screen_name: screen_name.to_string(),
                        node_id: node.id.0.clone(),
                        node_name: node.display_name().to_string(),
                        state_name: None,
                    },
                    format!("i18n-unresolved::{}::{prop_key}::{msg_id}", node.id.0),
                    format!(
                        "Missing translation key \"{msg_id}\" on \"{}\"",
                        node.display_name()
                    ),
                    format!(
                        "Property \"{prop_key}\" references translation key \"{msg_id}\", which is not defined in {primary_tag}."
                    ),
                    Some(LintFix::AddMissingI18nKey {
                        locale: primary_tag.to_string(),
                        key: msg_id.to_string(),
                        fallback_text: fallback,
                    }),
                );
            }
        }
        for child in &node.children {
            walk_i18n_bindings(
                project,
                screen_idx,
                screen_name,
                child,
                primary_tag,
                known_keys,
                issues,
            );
        }
    }

    for (screen_idx, screen) in project.screens.iter().enumerate() {
        walk_i18n_bindings(
            project,
            screen_idx,
            &screen.name,
            &screen.root,
            &primary_tag,
            &known_primary_keys,
            issues,
        );
    }
}

// =============================================================================
// Color, Typography & Geometry Helpers
// =============================================================================

fn composite_over(fg: Color, bg: Color) -> Color {
    let a = fg.alpha().clamp(0.0, 1.0);
    if a >= 0.999 {
        return fg;
    }
    let inv = 1.0 - a;
    let out_a = a + bg.alpha() * inv;
    if out_a <= 1e-6 {
        return Color::TRANSPARENT;
    }
    Color::linear(
        (fg.linear_r() * a + bg.linear_r() * bg.alpha() * inv) / out_a,
        (fg.linear_g() * a + bg.linear_g() * bg.alpha() * inv) / out_a,
        (fg.linear_b() * a + bg.linear_b() * bg.alpha() * inv) / out_a,
        out_a,
    )
}

fn lint_resolve_color(cv: &ColorValue, cfg: &ThemeConfig) -> Option<Color> {
    if cv.is_hex() {
        return cv.to_color();
    }
    let raw = cv.0.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(stripped) = raw.strip_prefix('$') {
        if let Some(&c) = cfg.palette.get(stripped) {
            return Some(c);
        }
        return crate::tokens::color_role_from_token_name(stripped).map(|r| r.get(&cfg.colors));
    }
    if let Some(role) = crate::tokens::color_role_from_token_name(raw) {
        return Some(role.get(&cfg.colors));
    }
    cfg.palette.get(raw).copied()
}

fn lint_resolve_opacity(style: &crate::description::NodeStyle, project: &Project) -> f32 {
    if let Some(ref tok) = style.tokens.opacity {
        if let Some(&v) = project.tokens.opacity.get(tok) {
            return v.clamp(0.0, 1.0);
        }
        if let Some(slot) = crate::tokens::OpacityTokenSlot::parse(tok) {
            return project
                .tokens
                .opacity
                .get(slot.name())
                .copied()
                .unwrap_or_else(|| slot.default_value())
                .clamp(0.0, 1.0);
        }
    }
    style.opacity.unwrap_or(1.0).clamp(0.0, 1.0)
}

fn resolve_node_surface_bg(
    node: &WidgetNode,
    parent_bg: Color,
    cfg: &ThemeConfig,
    project: &Project,
) -> Color {
    // `lumina::Style::opacity` fades this node's own painted box (background/border),
    // not text or descendants.
    let box_opacity = lint_resolve_opacity(&node.style, project);
    if let Some(bg) = node
        .style
        .background
        .as_ref()
        .and_then(|cv| lint_resolve_color(cv, cfg))
    {
        return composite_over(bg.with_alpha(bg.alpha() * box_opacity), parent_bg);
    }
    if let Some(mat_ref) = &node.style.material {
        let scheme = if cfg.colors.background.luminance() < 0.5 {
            ColorScheme::Dark
        } else {
            ColorScheme::Light
        };
        if let Some(mcfg) = mat_ref.resolve_config(&project.materials, scheme)
            && let Some(backdrop) = mcfg.backdrop
            && backdrop.tint.alpha() > 0.01
        {
            return composite_over(backdrop.tint, parent_bg);
        }
    }
    match node.widget {
        Widget::Panel { .. } => cfg.panel.background.unwrap_or(cfg.colors.surface),
        _ => parent_bg,
    }
}

/// Returns `(effective_fg, effective_bg, is_large_text, has_explicit_text_color)`.
fn resolve_widget_text_pair(
    node: &WidgetNode,
    parent_bg: Color,
    effective_opacity: f32,
    cfg: &ThemeConfig,
    project: &Project,
) -> Option<(Color, Color, bool, bool)> {
    let c = &cfg.colors;
    let surface_bg = resolve_node_surface_bg(node, parent_bg, cfg, project);
    let explicit_fg = node
        .style
        .text_color
        .as_ref()
        .and_then(|cv| lint_resolve_color(cv, cfg));
    let has_explicit_fg = explicit_fg.is_some();

    let (raw_fg, bg) = match node.widget.text_contrast_model() {
        crate::description::WidgetTextContrastModel::Button(variant) => {
            let default_bg = match variant {
                ButtonVariant::Primary => cfg.button.primary_background.unwrap_or(c.primary),
                ButtonVariant::Secondary => cfg.button.secondary_background.unwrap_or(c.surface),
                ButtonVariant::Ghost => parent_bg,
                ButtonVariant::Danger => c.error,
            };
            let bg = node
                .style
                .background
                .as_ref()
                .and_then(|cv| lint_resolve_color(cv, cfg))
                .map_or(default_bg, |b| composite_over(b, parent_bg));
            let default_fg = match variant {
                ButtonVariant::Primary => cfg.button.primary_text.unwrap_or_else(|| best_ink(bg)),
                ButtonVariant::Secondary => cfg.button.secondary_text.unwrap_or(c.text),
                ButtonVariant::Ghost => c.text,
                ButtonVariant::Danger => best_ink(bg),
            };
            (explicit_fg.unwrap_or(default_fg), bg)
        }
        crate::description::WidgetTextContrastModel::Badge(variant) => {
            let tint = match variant {
                BadgeVariant::Default => c.surface,
                BadgeVariant::Success => c.success.with_alpha(0.18),
                BadgeVariant::Warning => c.warning.with_alpha(0.18),
                BadgeVariant::Error => c.error.with_alpha(0.18),
            };
            let default_bg = composite_over(tint, parent_bg);
            let bg = node
                .style
                .background
                .as_ref()
                .and_then(|cv| lint_resolve_color(cv, cfg))
                .map_or(default_bg, |b| composite_over(b, parent_bg));
            let default_fg = match variant {
                BadgeVariant::Default => c.text,
                BadgeVariant::Success => c.success,
                BadgeVariant::Warning => c.warning,
                BadgeVariant::Error => c.error,
            };
            // Only flag built-in badge variants when explicit colors were overridden,
            // since theme semantic badge tints follow lumina-ui's widget palette.
            if !has_explicit_fg && node.style.background.is_none() {
                return None;
            }
            (explicit_fg.unwrap_or(default_fg), bg)
        }
        crate::description::WidgetTextContrastModel::Chip { selected } => {
            let default_bg = if selected { c.primary } else { c.surface };
            let bg = node
                .style
                .background
                .as_ref()
                .and_then(|cv| lint_resolve_color(cv, cfg))
                .map_or(default_bg, |b| composite_over(b, parent_bg));
            let default_fg = if selected { best_ink(bg) } else { c.text };
            (explicit_fg.unwrap_or(default_fg), bg)
        }
        crate::description::WidgetTextContrastModel::InputWell => {
            let default_bg = cfg.text_input.background.unwrap_or(c.surface);
            let bg = node
                .style
                .background
                .as_ref()
                .and_then(|cv| lint_resolve_color(cv, cfg))
                .map_or(default_bg, |b| composite_over(b, parent_bg));
            (explicit_fg.unwrap_or(c.text), bg)
        }
        crate::description::WidgetTextContrastModel::SurfaceText => {
            (explicit_fg.unwrap_or(c.text), surface_bg)
        }
        crate::description::WidgetTextContrastModel::None => return None,
    };

    // `NodeStyle.opacity` lowers to `lumina::Style::subtree_opacity`, which
    // fades the entire element including text glyphs and descendants.
    let fg = raw_fg.with_alpha(raw_fg.alpha() * effective_opacity);
    let (font_size, is_bold) = resolve_font_metrics(node, cfg);
    // WCAG 2.1 Large Text: >= 18pt (~24px) regular or >= 14pt (~18.66px) bold.
    let is_large = font_size >= 24.0 || (is_bold && font_size >= 18.66);
    Some((fg, bg, is_large, has_explicit_fg))
}

fn find_node_colors_in_tree(
    project: &Project,
    root: &WidgetNode,
    target_id: &str,
    cfg: &ThemeConfig,
) -> Option<(Color, Color, bool, bool)> {
    fn search(
        project: &Project,
        node: &WidgetNode,
        target_id: &str,
        parent_bg: Color,
        parent_opacity: f32,
        cfg: &ThemeConfig,
    ) -> Option<(Color, Color, bool, bool)> {
        let opacity = parent_opacity * lint_resolve_opacity(&node.style, project);
        if node.id.0 == target_id {
            if let Some(pair) = resolve_widget_text_pair(node, parent_bg, opacity, cfg, project) {
                return Some(pair);
            }
            // Fallback for container background edits: inspect theme primary text on this surface.
            let bg = resolve_node_surface_bg(node, parent_bg, cfg, project);
            let fg = node
                .style
                .text_color
                .as_ref()
                .and_then(|cv| lint_resolve_color(cv, cfg))
                .unwrap_or(cfg.colors.text);
            return Some((fg, bg, false, node.style.text_color.is_some()));
        }
        let next_bg = resolve_node_surface_bg(node, parent_bg, cfg, project);
        for child in &node.children {
            if let Some(found) = search(project, child, target_id, next_bg, opacity, cfg) {
                return Some(found);
            }
        }
        for variant in node.states.values() {
            if let Some(found) = search(project, variant, target_id, parent_bg, parent_opacity, cfg)
            {
                return Some(found);
            }
        }
        None
    }

    search(project, root, target_id, cfg.colors.background, 1.0, cfg)
}

fn resolve_font_metrics(node: &WidgetNode, cfg: &ThemeConfig) -> (f32, bool) {
    let tier: UiTextTier = node
        .style
        .text_tier
        .map(Into::into)
        .unwrap_or(UiTextTier::Body);
    let ts = cfg.type_scale.ramp[tier];
    let size = node.style.font_size.unwrap_or(ts.size);
    let bold = match node.style.font_weight {
        Some(FontWeight::Bold) => true,
        Some(FontWeight::Normal) => false,
        None => matches!(
            tier,
            UiTextTier::Display | UiTextTier::Title | UiTextTier::Heading | UiTextTier::Subheading
        ),
    };
    (size, bold)
}

fn extract_widget_text(node: &WidgetNode, repeater: Option<&RepeaterBinding>) -> Option<String> {
    if let Some(rep) = repeater
        && let Some(sample) = rep.sample_item(0)
    {
        for key in ["text", "label", "placeholder"] {
            if let Some(expr) = node.bindings.get(key)
                && let Some(val) = resolve_binding_value(expr, &rep.item_var, sample)
            {
                let s = match val {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                if !s.trim().is_empty() {
                    return Some(s);
                }
            }
        }
    }
    match &node.widget {
        Widget::Label { text }
        | Widget::RichLabel { text }
        | Widget::Button { text, .. }
        | Widget::Badge { text, .. }
        | Widget::Chip { text, .. } => Some(text.clone()),
        Widget::Checkbox { label, .. } | Widget::Toggle { label, .. } => Some(label.clone()),
        Widget::TextInput {
            value, placeholder, ..
        }
        | Widget::TextArea {
            value, placeholder, ..
        } => {
            if !value.trim().is_empty() {
                Some(value.clone())
            } else {
                Some(placeholder.clone())
            }
        }
        Widget::Select {
            options,
            selected,
            placeholder,
        }
        | Widget::Combobox {
            options,
            selected,
            placeholder,
            ..
        } => selected
            .and_then(|i| options.get(i).cloned())
            .or_else(|| Some(placeholder.clone())),
        Widget::NumberInput { value, .. } => Some(format!("{value}")),
        Widget::RadioGroup { options, .. } | Widget::SegmentedControl { options, .. } => {
            options.first().cloned()
        }
        Widget::Tabs { labels, .. } | Widget::MenuBar { labels } => labels.first().cloned(),
        Widget::Breadcrumb { segments, .. } => segments.first().cloned(),
        Widget::Menu { items, .. }
        | Widget::TreeView { items, .. }
        | Widget::ListView { items } => items.first().cloned(),
        Widget::Table { columns, .. } => columns.first().map(|c| c.header.clone()),
        Widget::ProgressBar { label, .. } | Widget::Spinner { label, .. } => label.clone(),
        _ => None,
    }
}

fn screen_touch_target_min(project: &Project, screen: &Screen) -> (f32, &'static str) {
    if !project.artboards.is_empty() {
        let has_touch_artboard = project.artboards.iter().any(|ab| {
            let preset_touch = DEVICE_PRESETS.iter().any(|p| {
                p.name == ab.name
                    && matches!(p.category, DeviceCategory::Phone | DeviceCategory::Tablet)
            });
            preset_touch || ab.show_bezel || ab.width < project.breakpoints.compact
        });
        if has_touch_artboard {
            return (44.0, "phone/tablet");
        }
        return (24.0, "desktop");
    }
    if screen.width < project.breakpoints.compact {
        (44.0, "mobile")
    } else {
        (24.0, "desktop")
    }
}

fn is_interactive_widget(node: &WidgetNode) -> bool {
    node.widget.is_interactive_control() || node.events.contains_key("on_click")
}

fn explicit_widget_size(node: &WidgetNode) -> Option<(f32, f32)> {
    let w = match node.style.width {
        Some(Dimension::Px(v)) if v > 0.0 => Some(v),
        _ => None,
    };
    let h = match node.style.height {
        Some(Dimension::Px(v)) if v > 0.0 => Some(v),
        _ => None,
    };
    if let Widget::IconButton { size: Some(sz), .. } = node.widget {
        return Some((w.unwrap_or(sz), h.unwrap_or(sz)));
    }
    match (w, h) {
        (Some(w), Some(h)) => Some((w, h)),
        (Some(w), None) => Some((w, 32.0)),
        (None, Some(h)) => Some((48.0, h)),
        (None, None) => None,
    }
}

fn check_shadow_clipping(
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
    anc: &ScrollClipAncestor,
    ctx: &mut WalkContext<'_>,
) {
    let [reach_top, reach_right, _reach_bottom, reach_left] =
        node_outer_shadow_visible_reach(node, ctx.project, ctx.poles);
    if reach_top <= 0.5 && reach_right <= 0.5 && reach_left <= 0.5 {
        return;
    }

    let (clip_left, clip_right, clip_top) = if let Some(bounds) = ctx.bounds
        && let (Some(node_rect), Some(scroll_rect)) =
            (bounds.get(&node.id.0), bounds.get(&anc.scroll_id))
    {
        // `ScrollView` defaults to `ScrollbarGutter::Auto`: auto-hiding themes
        // float scrollbars with zero layout inset, while persistent-scrollbar
        // themes reserve the themed scrollbar lane on `inline-end` (physical
        // right in LTR, left in RTL).
        let gutter = ctx
            .poles
            .first()
            .filter(|(_, cfg)| !cfg.scroll_view.auto_hide)
            .map(|(_, cfg)| {
                cfg.scroll_view.scrollbar_width
                    + lumina_ui::widgets::ScrollbarConfig::default().padding * 2.0
            })
            .unwrap_or(0.0);
        let (left_gutter, right_gutter) = if anc.direction.is_rtl() {
            (gutter, 0.0)
        } else {
            (0.0, gutter)
        };
        let clear_left = node_rect.x - (scroll_rect.x + left_gutter);
        let clear_right =
            (scroll_rect.x + scroll_rect.width - right_gutter) - (node_rect.x + node_rect.width);
        let clear_top = node_rect.y - scroll_rect.y;
        let top_in_view =
            node_rect.y >= scroll_rect.y - 0.5 && node_rect.y < scroll_rect.y + scroll_rect.height;
        (
            reach_left > 0.5 && clear_left + 0.5 < reach_left,
            reach_right > 0.5 && clear_right + 0.5 < reach_right,
            top_in_view && reach_top > 0.5 && clear_top + 0.5 < reach_top,
        )
    } else {
        let own_margin = lint_resolve_edges(
            node.style.margin.as_ref(),
            node.style.tokens.margin.as_deref(),
            ctx.project,
            ctx.poles.first().map(|(_, cfg)| cfg),
        );
        let clear_left = anc.inset[3] + own_margin[3];
        let clear_right = anc.inset[1] + own_margin[1];
        let clear_top = anc.inset[0] + own_margin[0];
        (
            anc.flush_left && reach_left > 0.5 && clear_left + 0.5 < reach_left,
            anc.flush_right && reach_right > 0.5 && clear_right + 0.5 < reach_right,
            anc.flush_top && reach_top > 0.5 && clear_top + 0.5 < reach_top,
        )
    };

    if !(clip_left || clip_right || clip_top) {
        return;
    }

    let mut edges = Vec::new();
    let mut needed = 0.0_f32;
    if clip_left {
        edges.push("left");
        needed = needed.max(reach_left);
    }
    if clip_right {
        edges.push("right");
        needed = needed.max(reach_right);
    }
    if clip_top {
        edges.push("top");
        needed = needed.max(reach_top);
    }
    let edge_desc = match edges.as_slice() {
        [a] => (*a).to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b}, and {c}"),
        _ => String::new(),
    };
    let suggested = ((needed / 4.0).ceil() * 4.0).clamp(8.0, 24.0);

    let fix = state_name.is_none().then(|| LintFix::SetContainerPadding {
        screen_idx: ctx.screen_idx,
        node_id: anc.scroll_id.clone(),
        padding: suggested,
    });

    push_issue(
        ctx.project,
        ctx.issues,
        LintRuleId::ShadowClipped,
        LintSeverity::Warning,
        LintCategory::Layout,
        node_target(ctx, node, node_name, state_name),
        format!(
            "{}::scroll-shadow-clip::{}",
            node_key(ctx.screen_idx, &node.id.0, state_name),
            anc.scroll_id
        ),
        format!(
            "Shadow on \"{node_name}\" clips at the {edge_desc} of \"{}\"",
            anc.scroll_name
        ),
        format!(
            "\"{node_name}\" casts an outer shadow that extends past the {edge_desc} clip edge of \"{}\". Add at least {suggested:.0}px padding to \"{}\" (or move screen padding inside it) so shadows have room inside the scroll viewport.",
            anc.scroll_name, anc.scroll_name
        ),
        fix,
    );
}

/// Visible outer drop-shadow reach `[top, right, bottom, left]` in logical px
/// across active theme poles (`1.5σ = 0.75 * blur + spread` shifted by offset,
/// matching where a hard clip creates a visibly abrupt edge cut).
fn node_outer_shadow_visible_reach(
    node: &WidgetNode,
    project: &Project,
    poles: &[(ThemePole, ThemeConfig)],
) -> [f32; 4] {
    let mut reach = [0.0_f32; 4];
    let mut include = |blur: f32, spread: f32, offset: [f32; 2], alpha: f32| {
        if alpha <= 0.01 || (blur <= 0.0 && spread <= 0.0) {
            return;
        }
        let r = 0.75 * blur.max(0.0) + spread.max(0.0);
        reach[0] = reach[0].max((r - offset[1]).max(0.0));
        reach[1] = reach[1].max((r + offset[0]).max(0.0));
        reach[2] = reach[2].max((r + offset[1]).max(0.0));
        reach[3] = reach[3].max((r - offset[0]).max(0.0));
    };

    if let Some(mat_ref) = &node.style.material {
        for (pole, _) in poles {
            let scheme = match pole {
                ThemePole::Light => ColorScheme::Light,
                ThemePole::Dark => ColorScheme::Dark,
            };
            if let Some(mcfg) = mat_ref.resolve_config(&project.materials, scheme) {
                for s in &mcfg.shadows {
                    if !s.inset {
                        include(s.blur, s.spread, s.offset, s.color.alpha());
                    }
                }
            }
        }
        return reach;
    }

    if let Some(lvl) = node.style.shadow {
        if lvl == crate::description::ShadowToken::None {
            return reach;
        }
        for (_, cfg) in poles {
            let p = match lvl {
                crate::description::ShadowToken::None => cfg.shadows.none,
                crate::description::ShadowToken::Xs => cfg.shadows.xs,
                crate::description::ShadowToken::Sm => cfg.shadows.sm,
                crate::description::ShadowToken::Md => cfg.shadows.md,
                crate::description::ShadowToken::Lg => cfg.shadows.lg,
                crate::description::ShadowToken::Xl => cfg.shadows.xl,
            };
            include(p.softness, 0.0, p.offset, p.color.alpha());
        }
        return reach;
    }

    if matches!(node.widget, Widget::Panel { glass: None }) {
        for (_, cfg) in poles {
            if matches!(
                cfg.elevation_style,
                lumina_ui::theme::ElevationStyle::Shadow
            ) && cfg.panel.shadow > 0.0
            {
                let alpha = cfg.panel.shadow_color.map_or(0.1, |c| c.alpha());
                include(cfg.panel.shadow, 0.0, [0.0, cfg.panel.shadow / 4.0], alpha);
            }
        }
    }

    reach
}

fn lint_resolve_edges(
    edges: Option<&Edges>,
    token: Option<&str>,
    project: &Project,
    cfg: Option<&ThemeConfig>,
) -> [f32; 4] {
    if let Some(tok) = token {
        if let Some(&px) = project.tokens.spacing.get(tok) {
            return [px; 4];
        }
        if let Some(slot) = crate::tokens::SpacingTokenSlot::parse(tok) {
            let sp = cfg.map(|c| c.spacing).unwrap_or_default();
            let px = match slot {
                crate::tokens::SpacingTokenSlot::Xs => sp.xs,
                crate::tokens::SpacingTokenSlot::Sm => sp.sm,
                crate::tokens::SpacingTokenSlot::Md => sp.md,
                crate::tokens::SpacingTokenSlot::Lg => sp.lg,
                crate::tokens::SpacingTokenSlot::Xl => sp.xl,
                crate::tokens::SpacingTokenSlot::Xxl => sp.xxl,
            };
            return [px; 4];
        }
    }
    edges.map_or([0.0; 4], Edges::to_array)
}

fn node_has_backdrop_blur(node: &WidgetNode, project: &Project) -> bool {
    if matches!(node.widget, Widget::Panel { glass: Some(r) } if r > 0.0) {
        return true;
    }
    if let Some(mat_ref) = &node.style.material
        && let Some(mcfg) = mat_ref.resolve_config(&project.materials, ColorScheme::Light)
        && mcfg.backdrop.is_some()
    {
        return true;
    }
    false
}

fn subtree_navigates_to(node: &WidgetNode, target_name: &str) -> bool {
    if node.hidden {
        return false;
    }
    if node.events.values().any(|a| {
        matches!(
            a,
            crate::description::EventAction::NavigateTo { screen, .. } if screen == target_name
        )
    }) {
        return true;
    }
    node.children
        .iter()
        .any(|c| subtree_navigates_to(c, target_name))
        || node
            .states
            .values()
            .any(|v| subtree_navigates_to(v, target_name))
}

fn subtree_has_visible_dismiss(project: &Project, node: &WidgetNode) -> bool {
    if node.hidden {
        return false;
    }
    if matches!(node.widget, Widget::ComponentInstance { .. }) {
        return crate::description::expand_component_instance_scoped(
            project, node, &node.id.0, None,
        )
        .is_some_and(|exp| subtree_has_visible_dismiss(project, &exp));
    }
    if node
        .events
        .values()
        .any(|a| matches!(a, crate::description::EventAction::DismissOverlay))
    {
        return true;
    }
    node.children
        .iter()
        .any(|c| subtree_has_visible_dismiss(project, c))
        || node
            .states
            .values()
            .any(|v| subtree_has_visible_dismiss(project, v))
}

fn node_display_name(node: &WidgetNode) -> String {
    if let Some(ref name) = node.name
        && !name.trim().is_empty()
    {
        return name.trim().to_string();
    }
    node.widget.type_name().to_string()
}

fn prettify_icon_name(icon: &str) -> String {
    let raw = icon.split(':').next_back().unwrap_or(icon);
    let words: Vec<String> = raw
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        "Action".to_string()
    } else {
        words.join(" ")
    }
}

fn node_target(
    ctx: &WalkContext<'_>,
    node: &WidgetNode,
    node_name: &str,
    state_name: Option<&str>,
) -> LintTarget {
    LintTarget::Node {
        screen_idx: ctx.screen_idx,
        screen_name: ctx.screen.name.clone(),
        node_id: node.id.0.clone(),
        node_name: node_name.to_string(),
        state_name: state_name.map(str::to_string),
    }
}

fn node_key(screen_idx: usize, node_id: &str, state_name: Option<&str>) -> String {
    match state_name {
        Some(s) => format!("{screen_idx}::{node_id}::state:{s}"),
        None => format!("{screen_idx}::{node_id}"),
    }
}

#[allow(clippy::too_many_arguments)]
fn push_issue(
    project: &Project,
    issues: &mut Vec<LintIssue>,
    rule: LintRuleId,
    severity: LintSeverity,
    category: LintCategory,
    target: LintTarget,
    target_key: String,
    summary: String,
    detail: String,
    fix: Option<LintFix>,
) {
    let id = format!("{}::{target_key}", rule.as_str());
    let suppressed = project.suppressed_lints.contains(&id);
    issues.push(LintIssue {
        id,
        rule,
        severity,
        category,
        target,
        summary,
        detail,
        fix,
        suppressed,
    });
}

// =============================================================================
// Unit Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description::{
        Artboard, KeyboardShortcut, MaterialRef, NodeStyle, ScreenPresentation, ShortcutModifier,
        ToastReaction,
    };
    use crate::materials::MaterialPreset;

    #[test]
    fn unreadable_text_contrast_is_blocking_error_and_fix_resolves_it() {
        let mut project = Project::new("ContrastTest");
        project.appearance_mode = AppearanceMode::Single;
        let bad_label = WidgetNode::new(Widget::Label {
            text: "Invisible".into(),
        })
        .with_name("Faint Label")
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#F2F2F2".into())),
            background: Some(ColorValue("#FFFFFF".into())),
            ..Default::default()
        });
        let bad_id = bad_label.id.0.clone();
        project.screens[0].root.children.push(bad_label);

        let report = evaluate_project(&project, None);
        assert!(report.has_blocking_errors());
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::TextContrast && i.target.node_id() == Some(&bad_id))
            .expect("expected contrast error");
        assert_eq!(issue.severity, LintSeverity::Error);

        let fix = issue.fix.clone().expect("expected one-click fix");
        assert!(fix.apply(&mut project));

        let after = evaluate_project(&project, None);
        assert!(
            !after.has_blocking_errors(),
            "expected fix to clear contrast error, got: {:?}",
            after.issues
        );
    }

    #[test]
    fn adaptive_contrast_flags_dark_pole_failure_even_when_light_passes() {
        let mut project = Project::new("AdaptiveContrast");
        project.appearance_mode = AppearanceMode::Adaptive;
        // Dark ink passes on Light background (~16:1) but fails on Dark Obsidian background.
        let label = WidgetNode::new(Widget::Label {
            text: "Hardcoded dark ink".into(),
        })
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#1A1A1A".into())),
            ..Default::default()
        });
        let id = label.id.0.clone();
        project.screens[0].root.children.push(label);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::TextContrast && i.target.node_id() == Some(&id))
            .expect("dark pole contrast failure should be caught");
        assert!(issue.detail.contains("Dark"), "detail: {}", issue.detail);
        assert!(matches!(issue.fix, Some(LintFix::ClearTextColor { .. })));
    }

    #[test]
    fn artboard_aware_touch_target_uses_44px_for_mobile_and_24px_for_desktop() {
        let mut project = Project::new("TouchTargets");
        let btn = WidgetNode::new(Widget::Button {
            text: "OK".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_style(NodeStyle {
            width: Some(Dimension::Px(32.0)),
            height: Some(Dimension::Px(32.0)),
            ..Default::default()
        });
        let btn_id = btn.id.0.clone();
        project.screens[0].root.children.push(btn);

        // Desktop artboard (880x620): 32x32 passes 24px threshold.
        project.screens[0].width = 880.0;
        let desktop_report = evaluate_project(&project, None);
        assert!(
            !desktop_report
                .active_issues()
                .any(|i| i.rule == LintRuleId::TouchTargetTooSmall)
        );

        // Add a phone artboard: 32x32 fails 44px threshold.
        project.artboards.push(Artboard::from_preset(
            DEVICE_PRESETS
                .iter()
                .find(|p| p.category == DeviceCategory::Phone)
                .unwrap(),
        ));
        let mobile_report = evaluate_project(&project, None);
        let issue = mobile_report
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::TouchTargetTooSmall && i.target.node_id() == Some(&btn_id)
            })
            .expect("32x32 button should fail 44px phone touch target");
        let fix = issue.fix.clone().expect("touch target fix");
        assert!(fix.apply(&mut project));

        let fixed_report = evaluate_project(&project, None);
        assert!(
            !fixed_report
                .active_issues()
                .any(|i| i.rule == LintRuleId::TouchTargetTooSmall)
        );
    }

    #[test]
    fn state_subtree_issues_are_flagged_with_state_name() {
        let mut project = Project::new("StatesLint");
        project.appearance_mode = AppearanceMode::Single;
        let mut host = WidgetNode::new(Widget::Panel { glass: None }).with_name("Card");
        let error_label = WidgetNode::new(Widget::Label {
            text: "Broken error state".into(),
        })
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#F0F0F0".into())),
            background: Some(ColorValue("#FFFFFF".into())),
            ..Default::default()
        });
        host.states.insert("error".into(), error_label);
        project.screens[0].root.children.push(host);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::TextContrast)
            .expect("error state contrast violation should be flagged");
        match &issue.target {
            LintTarget::Node { state_name, .. } => {
                assert_eq!(state_name.as_deref(), Some("error"));
            }
            other => panic!("expected Node target, got {other:?}"),
        }
    }

    #[test]
    fn repeater_lints_once_using_sample_data() {
        let mut project = Project::new("RepeaterLint");
        project.appearance_mode = AppearanceMode::Single;
        let mut list = WidgetNode::new(Widget::VStack { gap: Some(8.0) });
        list.repeater = Some(RepeaterBinding {
            collection: "state.items".into(),
            item_var: "item".into(),
            key: None,
            sample_data: Some(vec![
                serde_json::json!({ "title": "Bound Sample Text" }),
                serde_json::json!({ "title": "Second Item" }),
            ]),
            sample_count: 5,
        });
        let mut item_label =
            WidgetNode::new(Widget::Label { text: "".into() }).with_style(NodeStyle {
                text_color: Some(ColorValue("#F2F2F2".into())),
                background: Some(ColorValue("#FFFFFF".into())),
                ..Default::default()
            });
        item_label
            .bindings
            .insert("text".into(), "item.title".into());
        list.children.push(item_label);
        project.screens[0].root.children.push(list);

        let report = evaluate_project(&project, None);
        let contrast_issues: Vec<_> = report
            .active_issues()
            .filter(|i| i.rule == LintRuleId::TextContrast)
            .collect();
        // Evaluated once against the template using sample_data[0], not 5× per instance.
        assert_eq!(contrast_issues.len(), 1);
    }

    #[test]
    fn icon_button_tooltip_unvalidated_input_material_stack_and_overlay_dismiss_lints() {
        let mut project = Project::new("CrossSectionLints");
        project.appearance_mode = AppearanceMode::Single;

        // IconButton without tooltip (§1.20)
        let icon_btn = WidgetNode::new(Widget::IconButton {
            icon: "lucide:trash-2".into(),
            label: "Delete Item".into(),
            size: Some(32.0),
        });
        // Unvalidated email input (§1.21)
        let email_input = WidgetNode::new(Widget::TextInput {
            placeholder: "Enter your email".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_name("Email Field");
        // Nested backdrop blur (§1.15)
        let inner_glass = WidgetNode::new(Widget::Panel { glass: Some(12.0) }).with_name("Inner");
        let outer_glass = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Outer")
            .with_style(NodeStyle {
                material: Some(MaterialRef::Preset(MaterialPreset::SmokedGlass)),
                ..Default::default()
            })
            .with_child(inner_glass);

        project.screens[0].root.children = vec![icon_btn, email_input, outer_glass];

        // Undismissable overlay (§1.14)
        let mut overlay = Screen::new("Locked Modal");
        overlay.presentation = ScreenPresentation::Modal {
            max_width: None,
            max_height: None,
        };
        overlay.dismiss_on_backdrop = Some(false);
        project.screens.push(overlay);

        // Duplicate shortcut (§1.19) + orphaned toast (§1.17)
        project.keyboard_shortcuts.push(KeyboardShortcut::new(
            "s",
            vec![ShortcutModifier::Cmd],
            "SaveA",
        ));
        project.keyboard_shortcuts.push(KeyboardShortcut::new(
            "s",
            vec![ShortcutModifier::Cmd],
            "SaveB",
        ));
        project
            .toast_reactions
            .insert("GhostEvent".into(), ToastReaction::new("Saved"));

        let report = evaluate_project(&project, None);
        let rules: Vec<LintRuleId> = report.active_issues().map(|i| i.rule).collect();
        assert!(rules.contains(&LintRuleId::IconButtonMissingTooltip));
        assert!(rules.contains(&LintRuleId::UnvalidatedRequiredInput));
        assert!(rules.contains(&LintRuleId::ExpensiveMaterialStack));
        assert!(rules.contains(&LintRuleId::OverlayNoDismissPath));
        assert!(rules.contains(&LintRuleId::DuplicateShortcut));
        assert!(rules.contains(&LintRuleId::OrphanedToastReaction));

        // Suppression hides an issue and tracks suppressed_count.
        let tip_id = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::IconButtonMissingTooltip)
            .unwrap()
            .id
            .clone();
        project.suppressed_lints.insert(tip_id);
        let after_suppress = evaluate_project(&project, None);
        assert_eq!(after_suppress.suppressed_count(), 1);
        assert!(
            !after_suppress
                .active_issues()
                .any(|i| i.rule == LintRuleId::IconButtonMissingTooltip)
        );
    }

    #[test]
    fn overlapping_siblings_detected_from_layout_geometry() {
        let mut project = Project::new("OverlapTest");
        let a = WidgetNode::new(Widget::Label { text: "A".into() }).with_name("A");
        let b = WidgetNode::new(Widget::Label { text: "B".into() }).with_name("B");
        let a_id = a.id.0.clone();
        let b_id = b.id.0.clone();
        project.screens[0].root.children = vec![a, b];

        let mut bounds = HashMap::new();
        bounds.insert(
            a_id,
            Rect {
                x: 10.0,
                y: 10.0,
                width: 100.0,
                height: 40.0,
            },
        );
        bounds.insert(
            b_id,
            Rect {
                x: 50.0,
                y: 20.0,
                width: 100.0,
                height: 40.0,
            },
        );

        let report = evaluate_project(
            &project,
            Some(LayoutGeometry {
                active_screen: 0,
                design_bounds: &bounds,
                rtl_preview: false,
            }),
        );
        assert!(
            report
                .active_issues()
                .any(|i| i.rule == LintRuleId::OverlappingWidgets)
        );
    }

    #[test]
    fn sample_project_has_no_blocking_lint_errors() {
        let project = crate::workspace::sample_project();
        let report = evaluate_project(&project, None);
        assert!(
            !report.has_blocking_errors(),
            "shipped Taskflow sample should have 0 blocking lint errors, found: {:?}",
            report
                .active_issues()
                .filter(|i| i.severity == LintSeverity::Error)
                .collect::<Vec<_>>()
        );
        // Taskflow's subdued captions use opacity 0.86 (subtree_opacity) so they
        // stay visibly muted while comfortably clearing WCAG AA in both Light & Dark.
        let contrast_issues: Vec<_> = report
            .active_issues()
            .filter(|i| i.rule == LintRuleId::TextContrast)
            .collect();
        assert!(
            contrast_issues.is_empty(),
            "Taskflow captions should pass WCAG AA contrast, found: {contrast_issues:?}"
        );
    }

    #[test]
    fn low_subtree_opacity_flags_contrast_and_raise_opacity_fix_resolves_both_poles() {
        let mut project = Project::new("OpacityContrast");
        project.appearance_mode = AppearanceMode::Adaptive;
        let lbl = WidgetNode::new(Widget::Label {
            text: "Too faint".into(),
        })
        .with_style(NodeStyle {
            opacity: Some(0.55),
            ..Default::default()
        });
        let id = lbl.id.0.clone();
        project.screens[0].root.children.push(lbl);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::TextContrast && i.target.node_id() == Some(&id))
            .expect("0.55 subtree_opacity should fail AA on light surface");
        assert!(matches!(
            issue.fix,
            Some(LintFix::RaiseOpacityForContrast { .. })
        ));
        let inline =
            evaluate_node_contrast(&project, 0, &id, ThemePole::Light).expect("inline contrast");
        assert!(!inline.passes_aa);
        assert!(matches!(
            inline.fix,
            Some(LintFix::RaiseOpacityForContrast { .. })
        ));

        assert!(inline.fix.unwrap().apply(&mut project));
        let after = evaluate_project(&project, None);
        assert!(
            !after
                .active_issues()
                .any(|i| i.rule == LintRuleId::TextContrast && i.target.node_id() == Some(&id)),
            "raising opacity should pass both Light and Dark poles"
        );
    }

    #[test]
    fn inline_contrast_uses_app_theme_and_offers_adaptive_safe_clear_fix() {
        let mut project = Project::new("AdaptiveFix");
        project.appearance_mode = AppearanceMode::Adaptive;
        // Hardcoded dark ink passes Light (~16:1) but fails Dark (~1.1:1).
        let lbl = WidgetNode::new(Widget::Label {
            text: "Hardcoded".into(),
        })
        .with_style(NodeStyle {
            text_color: Some(ColorValue("#1D1D1F".into())),
            ..Default::default()
        });
        let id = lbl.id.0.clone();
        project.screens[0].root.children.push(lbl);

        // App theme colors at Light pole are dark text on light surface (not Studio Dark chrome).
        let light_colors = project_active_theme_colors(&project, ThemePole::Light);
        assert!(
            light_colors.text.luminance() < 0.2,
            "Frosted light text should be dark, got lum={}",
            light_colors.text.luminance()
        );

        let info =
            evaluate_node_contrast(&project, 0, &id, ThemePole::Light).expect("contrast info");
        assert!(info.passes_aa);
        assert!(info.other_pole_fail.is_some());
        assert_eq!(
            info.fix,
            Some(LintFix::ClearTextColor {
                screen_idx: 0,
                node_id: id.clone(),
            })
        );
        assert!(info.fix.unwrap().apply(&mut project));
        let after = evaluate_node_contrast(&project, 0, &id, ThemePole::Light).expect("after fix");
        assert!(after.passes_aa);
        assert!(after.other_pole_fail.is_none());
        assert!(after.fix.is_none());
    }

    #[test]
    fn phase4_a11y_rules_flag_missing_label_role_mouse_only_and_fixes_resolve_them() {
        let mut project = Project::new("A11yChecks");
        let unlabeled_img = WidgetNode::new(Widget::Image {
            source: "hero.png".into(),
            fit: None,
            alt: String::new(),
            tint: None,
            corner_radius: None,
            playing: true,
            loop_mode: None,
        });
        let img_id = unlabeled_img.id.0.clone();

        let clickable_panel = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("ClickableCard")
            .with_event("on_click", "OpenCard");
        let panel_id = clickable_panel.id.0.clone();

        project.screens[0].root.children.push(unlabeled_img);
        project.screens[0].root.children.push(clickable_panel);

        let report = evaluate_project(&project, None);
        let img_issue = report
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::MissingAccessibleLabel && i.target.node_id() == Some(&img_id)
            })
            .expect("image missing alt should trigger MissingAccessibleLabel");
        assert!(img_issue.fix.as_ref().unwrap().apply(&mut project));

        let mouse_issue = report
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::MouseOnlyInteraction && i.target.node_id() == Some(&panel_id)
            })
            .expect("clickable panel should trigger MouseOnlyInteraction");
        assert!(
            report.active_issues().any(|i| {
                i.rule == LintRuleId::MissingAccessibleRole && i.target.node_id() == Some(&panel_id)
            }),
            "clickable panel should trigger MissingAccessibleRole"
        );
        assert!(mouse_issue.fix.as_ref().unwrap().apply(&mut project));

        let after = evaluate_project(&project, None);
        assert!(
            !after.active_issues().any(|i| {
                i.rule == LintRuleId::MissingAccessibleLabel && i.target.node_id() == Some(&img_id)
            }),
            "setting image alt via one-click fix should resolve MissingAccessibleLabel"
        );
        assert!(
            !after.active_issues().any(|i| {
                matches!(
                    i.rule,
                    LintRuleId::MouseOnlyInteraction | LintRuleId::MissingAccessibleRole
                ) && i.target.node_id() == Some(&panel_id)
            }),
            "MakeKeyboardFocusable fix should resolve both MouseOnlyInteraction and MissingAccessibleRole"
        );
    }

    #[test]
    fn phase4_cvd_contrast_and_focus_backtrack_rules_fire() {
        let mut project = Project::new("CvdAndBacktrack");
        // Pure red ink on dark charcoal passes normal AA (~4.7:1) but collapses under protanopia (~1.6:1).
        let red_lbl = WidgetNode::new(Widget::Label {
            text: "Alert status".into(),
        })
        .with_style(NodeStyle {
            text_color: Some(ColorValue::hex("#FF3B30")),
            background: Some(ColorValue::hex("#1C1C1E")),
            ..Default::default()
        });
        let red_id = red_lbl.id.0.clone();

        let btn_a = WidgetNode::new(Widget::Button {
            text: "First".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let btn_b = WidgetNode::new(Widget::Button {
            text: "Second".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        let id_a = btn_a.id.0.clone();
        let id_b = btn_b.id.0.clone();

        project.screens[0].root.children.push(red_lbl);
        project.screens[0].root.children.push(btn_a);
        project.screens[0].root.children.push(btn_b);

        // Provide bounds where stop #2 sits visibly above stop #1 (reading-order backtrack).
        let mut bounds = HashMap::new();
        bounds.insert(id_a, Rect::new(40.0, 200.0, 120.0, 36.0));
        bounds.insert(id_b.clone(), Rect::new(40.0, 60.0, 120.0, 36.0));

        let report = evaluate_project(
            &project,
            Some(LayoutGeometry {
                active_screen: 0,
                design_bounds: &bounds,
                rtl_preview: false,
            }),
        );
        assert!(
            report.active_issues().any(|i| {
                i.rule == LintRuleId::ColorBlindContrast && i.target.node_id() == Some(&red_id)
            }),
            "red-on-dark should fail simulated protanopia contrast while passing normal vision"
        );
        assert!(
            report.active_issues().any(|i| {
                i.rule == LintRuleId::FocusOrderBacktrack && i.target.node_id() == Some(&id_b)
            }),
            "upward focus jump should emit FocusOrderBacktrack"
        );
    }

    #[test]
    fn shadow_clipped_flags_flush_card_in_scroll_view_and_fix_resolves_it() {
        use crate::materials::{MaterialPreset, MaterialRef};

        let mut project = Project::new("ShadowClip");
        let card = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Task Card")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                height: Some(Dimension::Px(120.0)),
                material: Some(MaterialRef::Preset(MaterialPreset::ElevatedCard)),
                ..Default::default()
            });
        let card_id = card.id.0.clone();

        let scroll = WidgetNode::new(Widget::ScrollView)
            .with_name("Body Scroll")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                flex_grow: Some(1.0),
                ..Default::default()
            })
            .with_child(card);
        let scroll_id = scroll.id.0.clone();

        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                height: Some(Dimension::Percent(100.0)),
                ..Default::default()
            })
            .with_child(scroll);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::ShadowClipped && i.target.node_id() == Some(&card_id))
            .expect("flush ElevatedCard inside unpadded ScrollView must trigger ShadowClipped");

        let fix = issue
            .fix
            .as_ref()
            .expect("ShadowClipped should offer SetContainerPadding on the enclosing ScrollView");
        assert!(
            matches!(fix, LintFix::SetContainerPadding { node_id, padding, .. } if node_id == &scroll_id && *padding >= 16.0),
            "unexpected fix: {fix:?}"
        );

        assert!(fix.apply(&mut project), "applying fix must modify project");
        let after = evaluate_project(&project, None);
        assert!(
            !after
                .active_issues()
                .any(|i| i.rule == LintRuleId::ShadowClipped),
            "ShadowClipped must clear after applying SetContainerPadding: {:?}",
            after.active_issues().collect::<Vec<_>>()
        );
    }

    #[test]
    fn sample_taskflow_has_no_clipped_shadows_with_measured_bounds() {
        let project = crate::workspace::sample_project();
        let static_report = evaluate_project(&project, None);
        let static_clips: Vec<_> = static_report
            .active_issues()
            .filter(|i| i.rule == LintRuleId::ShadowClipped)
            .collect();
        assert!(
            static_clips.is_empty(),
            "Taskflow sample should have no static ShadowClipped warnings: {static_clips:#?}"
        );

        for screen_idx in 0..project.screens.len() {
            let bounds = crate::canvas::measure_screen_bounds_headless(&project, screen_idx);
            let report = evaluate_project(
                &project,
                Some(LayoutGeometry {
                    active_screen: screen_idx,
                    design_bounds: &bounds,
                    rtl_preview: false,
                }),
            );
            let clips: Vec<_> = report
                .active_issues()
                .filter(|i| i.rule == LintRuleId::ShadowClipped)
                .collect();
            assert!(
                clips.is_empty(),
                "Taskflow screen {} ({}) should have no measured ShadowClipped warnings: {clips:#?}",
                screen_idx,
                project.screens[screen_idx].name
            );
        }
    }

    #[test]
    fn sample_taskflow_in_rtl_adds_no_new_lints_compared_to_ltr() {
        let ltr_project = crate::workspace::sample_project();
        let mut rtl_project = ltr_project.clone();
        rtl_project.direction = Some(crate::description::LayoutDirection::Rtl);

        let static_report = evaluate_project(&rtl_project, None);
        let static_clips: Vec<_> = static_report
            .active_issues()
            .filter(|i| i.rule == LintRuleId::ShadowClipped)
            .collect();
        assert!(
            static_clips.is_empty(),
            "RTL Taskflow sample should have no static ShadowClipped warnings: {static_clips:#?}"
        );

        for screen_idx in 0..ltr_project.screens.len() {
            let ltr_bounds =
                crate::canvas::measure_screen_bounds_headless(&ltr_project, screen_idx);
            let rtl_bounds =
                crate::canvas::measure_screen_bounds_headless(&rtl_project, screen_idx);

            let ltr_report = evaluate_project(
                &ltr_project,
                Some(LayoutGeometry {
                    active_screen: screen_idx,
                    design_bounds: &ltr_bounds,
                    rtl_preview: false,
                }),
            );
            let rtl_report = evaluate_project(
                &rtl_project,
                Some(LayoutGeometry {
                    active_screen: screen_idx,
                    design_bounds: &rtl_bounds,
                    rtl_preview: false,
                }),
            );

            let rtl_clips: Vec<_> = rtl_report
                .active_issues()
                .filter(|i| i.rule == LintRuleId::ShadowClipped)
                .collect();
            assert!(
                rtl_clips.is_empty(),
                "RTL Taskflow screen {} ({}) should have no measured ShadowClipped warnings: {rtl_clips:#?}",
                screen_idx,
                rtl_project.screens[screen_idx].name
            );

            let ltr_backtrack_ids: Vec<String> = ltr_report
                .active_issues()
                .filter(|i| i.rule == LintRuleId::FocusOrderBacktrack)
                .map(|i| i.id.clone())
                .collect();
            let rtl_backtrack_ids: Vec<String> = rtl_report
                .active_issues()
                .filter(|i| i.rule == LintRuleId::FocusOrderBacktrack)
                .map(|i| i.id.clone())
                .collect();
            assert_eq!(
                rtl_backtrack_ids, ltr_backtrack_ids,
                "switching Taskflow screen {} ({}) to RTL must not introduce new FocusOrderBacktrack lints",
                screen_idx, rtl_project.screens[screen_idx].name
            );

            // Dashboard and Tasks have purely top-down/inline rows and must have 0 backtracks in RTL.
            if matches!(
                rtl_project.screens[screen_idx].name.as_str(),
                "Dashboard" | "Tasks"
            ) {
                assert!(
                    rtl_backtrack_ids.is_empty(),
                    "RTL Taskflow {} screen should have 0 FocusOrderBacktrack warnings: {rtl_backtrack_ids:#?}",
                    rtl_project.screens[screen_idx].name
                );
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let ltr_audit = crate::a11y_audit::generate_audit_report_headless(
                &ltr_project,
                crate::a11y_audit::AuditReportOptions::default(),
            );
            let rtl_audit = crate::a11y_audit::generate_audit_report_headless(
                &rtl_project,
                crate::a11y_audit::AuditReportOptions::default(),
            );
            for (ltr_s, rtl_s) in ltr_audit.screens.iter().zip(rtl_audit.screens.iter()) {
                assert_eq!(
                    rtl_s.backtrack_count, ltr_s.backtrack_count,
                    "RTL audit backtrack count for screen {} must match LTR baseline",
                    rtl_s.screen_name
                );
            }
        }
    }

    #[test]
    fn rtl_focus_order_respects_rtl_preview_lca_islands_and_flags_true_rtl_backtracks() {
        use crate::description::LayoutDirection;

        // 1. RTL HStack with an LTR leaf (e.g. phone/email field) followed by a sibling button:
        //    the LCA is the RTL HStack, so right-to-left placement is forward (no backtrack),
        //    while left-to-right placement IS a true RTL backtrack.
        let mut project = Project::new("RtlFocusLca");
        project.direction = Some(LayoutDirection::Rtl);

        let phone_input = WidgetNode::new(Widget::TextInput {
            placeholder: "+1 555-0100".into(),
            value: String::new(),
            spellcheck: false,
            password: false,
            reveal_toggle: false,
            clearable: false,
            leading_icon: None,
        })
        .with_name("Phone")
        .with_style(NodeStyle {
            direction: Some(LayoutDirection::Ltr),
            width: Some(Dimension::Px(180.0)),
            ..Default::default()
        });
        let phone_id = phone_input.id.0.clone();

        let save_btn = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let save_id = save_btn.id.0.clone();

        let ltr_first = WidgetNode::new(Widget::Button {
            text: "Prev".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        let ltr_first_id = ltr_first.id.0.clone();
        let ltr_second = WidgetNode::new(Widget::Button {
            text: "Next".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        let ltr_second_id = ltr_second.id.0.clone();

        let ltr_island = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_style(NodeStyle {
                direction: Some(LayoutDirection::Ltr),
                ..Default::default()
            })
            .with_child(ltr_first)
            .with_child(ltr_second);

        let rtl_row = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_child(phone_input)
            .with_child(save_btn);

        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(16.0) })
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                height: Some(Dimension::Percent(100.0)),
                ..Default::default()
            })
            .with_child(rtl_row)
            .with_child(ltr_island);

        let measured = crate::canvas::measure_screen_bounds_headless(&project, 0);
        // Confirm headless layout actually flipped the RTL row and kept the LTR island left-to-right.
        assert!(
            measured[&phone_id].x > measured[&save_id].x,
            "RTL row must lay out Phone right of Save: phone={:?}, save={:?}",
            measured[&phone_id],
            measured[&save_id]
        );
        assert!(
            measured[&ltr_first_id].x < measured[&ltr_second_id].x,
            "LTR island must lay out Prev left of Next: prev={:?}, next={:?}",
            measured[&ltr_first_id],
            measured[&ltr_second_id]
        );

        let clean = evaluate_project(
            &project,
            Some(LayoutGeometry {
                active_screen: 0,
                design_bounds: &measured,
                rtl_preview: false,
            }),
        );
        assert!(
            !clean
                .active_issues()
                .any(|i| i.rule == LintRuleId::FocusOrderBacktrack),
            "valid RTL row + LTR island should produce 0 FocusOrderBacktrack issues: {:?}",
            clean
                .active_issues()
                .filter(|i| i.rule == LintRuleId::FocusOrderBacktrack)
                .collect::<Vec<_>>()
        );

        // Now place Save to the RIGHT of Phone on the same row: that's a true RTL backtrack.
        let mut bad_bounds = measured.clone();
        bad_bounds.insert(phone_id.clone(), Rect::new(80.0, 20.0, 120.0, 36.0));
        bad_bounds.insert(save_id.clone(), Rect::new(260.0, 20.0, 100.0, 36.0));
        let bad = evaluate_project(
            &project,
            Some(LayoutGeometry {
                active_screen: 0,
                design_bounds: &bad_bounds,
                rtl_preview: false,
            }),
        );
        let issue = bad
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::FocusOrderBacktrack && i.target.node_id() == Some(&save_id)
            })
            .expect("left-to-right jump on an RTL row must emit FocusOrderBacktrack");
        assert!(
            issue.detail.contains("left-to-right"),
            "RTL backtrack message should describe left-to-right movement, got: {}",
            issue.detail
        );

        // 2. Live rtl_preview override on an LTR project (project.direction = None) must
        //    also accept right-to-left visual bounds without false positives.
        let mut ltr_proj = Project::new("RtlPreview");
        let b1 = WidgetNode::new(Widget::Button {
            text: "First".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        });
        let b2 = WidgetNode::new(Widget::Button {
            text: "Second".into(),
            variant: ButtonVariant::Secondary,
            icon: None,
        });
        let b1_id = b1.id.0.clone();
        let b2_id = b2.id.0.clone();
        ltr_proj.screens[0].root = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_child(b1)
            .with_child(b2);
        let mut rtl_sim_bounds = HashMap::new();
        rtl_sim_bounds.insert(b1_id, Rect::new(260.0, 20.0, 100.0, 36.0));
        rtl_sim_bounds.insert(b2_id, Rect::new(120.0, 20.0, 100.0, 36.0));

        let with_preview = evaluate_project(
            &ltr_proj,
            Some(LayoutGeometry {
                active_screen: 0,
                design_bounds: &rtl_sim_bounds,
                rtl_preview: true,
            }),
        );
        assert!(
            !with_preview
                .active_issues()
                .any(|i| i.rule == LintRuleId::FocusOrderBacktrack),
            "rtl_preview=true must suppress false backtracks for RTL-laid-out bounds"
        );
    }

    #[test]
    fn rtl_scroll_view_shadow_clipping_respects_inline_end_gutter_on_left() {
        use crate::description::{AppTheme, AppearanceMode, LayoutDirection};
        use crate::materials::{MaterialPreset, MaterialRef};

        for (label, theme, mode) in [
            (
                "overlay (Frosted)",
                AppTheme::Frosted,
                AppearanceMode::Single,
            ),
            (
                "persistent (Vista)",
                AppTheme::Vista,
                AppearanceMode::Single,
            ),
        ] {
            let mut project = Project::new("RtlShadowClip");
            project.direction = Some(LayoutDirection::Rtl);
            project.app_theme = theme;
            project.appearance_mode = mode;

            let card = WidgetNode::new(Widget::Panel { glass: None })
                .with_name("RTL Card")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    height: Some(Dimension::Px(120.0)),
                    material: Some(MaterialRef::Preset(MaterialPreset::ElevatedCard)),
                    ..Default::default()
                });
            let card_id = card.id.0.clone();

            let scroll = WidgetNode::new(Widget::ScrollView)
                .with_name("RTL Scroll")
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    flex_grow: Some(1.0),
                    padding: Some(Edges::Uniform(24.0)),
                    ..Default::default()
                })
                .with_child(card);
            let scroll_id = scroll.id.0.clone();

            project.screens[0].root = WidgetNode::new(Widget::VStack { gap: Some(0.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    height: Some(Dimension::Percent(100.0)),
                    ..Default::default()
                })
                .with_child(scroll);

            // With 24px uniform padding inside an RTL ScrollView, both overlay themes
            // (0px gutter) and persistent-scrollbar themes (inline-end gutter on the
            // left) give the card 24px clearance on both sides without false-positives.
            let padded_bounds = crate::canvas::measure_screen_bounds_headless(&project, 0);
            let padded_report = evaluate_project(
                &project,
                Some(LayoutGeometry {
                    active_screen: 0,
                    design_bounds: &padded_bounds,
                    rtl_preview: false,
                }),
            );
            assert!(
                !padded_report
                    .active_issues()
                    .any(|i| i.rule == LintRuleId::ShadowClipped
                        && i.target.node_id() == Some(&card_id)),
                "{label}: 24px-padded RTL ScrollView must not false-positive ShadowClipped: {:?}",
                padded_report
                    .active_issues()
                    .filter(|i| i.rule == LintRuleId::ShadowClipped)
                    .collect::<Vec<_>>()
            );

            // Removing padding makes the card flush against both clip edges.
            project.screens[0]
                .root
                .find_node_mut(&scroll_id)
                .expect("scroll")
                .style
                .padding = None;
            let flush_bounds = crate::canvas::measure_screen_bounds_headless(&project, 0);
            let flush_report = evaluate_project(
                &project,
                Some(LayoutGeometry {
                    active_screen: 0,
                    design_bounds: &flush_bounds,
                    rtl_preview: false,
                }),
            );
            let clip_issue = flush_report
                .active_issues()
                .find(|i| {
                    i.rule == LintRuleId::ShadowClipped && i.target.node_id() == Some(&card_id)
                })
                .expect("unpadded RTL ScrollView must still flag ShadowClipped");
            assert!(
                clip_issue.summary.contains("left") && clip_issue.summary.contains("right"),
                "{label}: flush RTL card should report both left and right clip edges, got: {}",
                clip_issue.summary
            );
        }
    }

    #[test]
    fn i18n_lints_flag_missing_translations_syntax_errors_and_unresolved_keys_with_fixes() {
        let mut project = Project::new("GlobalApp");
        project.i18n.fluent_enabled = true;
        project.i18n.locales.insert(
            "en-US".into(),
            "app-title = Global App\nsave-btn = Save Changes\n".into(),
        );
        project
            .i18n
            .locales
            .insert("de-DE".into(), "app-title = Globale App\n".into());
        project
            .i18n
            .locales
            .insert("fr-FR".into(), "broken == = {{\n".into());

        let mut lbl = WidgetNode::new(Widget::Label {
            text: "Hello World".into(),
        })
        .with_name("Hero Title");
        lbl.bindings
            .insert("text".into(), "i18n:hero-heading".into());
        project.screens[0].root.children.push(lbl);

        let report = evaluate_project(&project, None);
        let syntax = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::InvalidFluentSyntax)
            .expect("must flag InvalidFluentSyntax for fr-FR");
        assert!(syntax.summary.contains("fr-FR"));

        let missing = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::MissingTranslation)
            .expect("must flag MissingTranslation for de-DE");
        assert!(missing.detail.contains("save-btn"));
        let seed_fix = missing.fix.clone().expect("SeedMissingTranslations fix");

        let unresolved = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::UnresolvedI18nKey)
            .expect("must flag UnresolvedI18nKey for hero-heading");
        assert!(unresolved.summary.contains("hero-heading"));
        let add_fix = unresolved.fix.clone().expect("AddMissingI18nKey fix");

        // Applying both fixes clears MissingTranslation (after re-seeding) and UnresolvedI18nKey!
        assert!(add_fix.apply(&mut project));
        assert!(seed_fix.apply(&mut project));
        let re_report = evaluate_project(&project, None);
        assert!(
            re_report
                .active_issues()
                .all(|i| i.rule != LintRuleId::UnresolvedI18nKey),
            "AddMissingI18nKey must resolve UnresolvedI18nKey"
        );
        // de-DE now only misses the newly added `hero-heading`, which a second seed clears.
        if let Some(m2) = re_report
            .active_issues()
            .find(|i| i.rule == LintRuleId::MissingTranslation)
            && let Some(fix2) = m2.fix.clone()
        {
            assert!(fix2.apply(&mut project));
        }
        let clean = evaluate_project(&project, None);
        assert!(
            clean
                .active_issues()
                .all(|i| i.rule != LintRuleId::MissingTranslation),
            "SeedMissingTranslations must clear MissingTranslation for de-DE"
        );
    }

    #[test]
    fn unreachable_secondary_window_lint_and_quick_fix() {
        let mut project = Project::new("WindowLint");
        let mut inspector = Screen::new("Inspector");
        inspector.presentation = crate::description::ScreenPresentation::window();
        project.screens.push(inspector);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| i.rule == LintRuleId::UnreachableSecondaryWindow)
            .expect("unreachable secondary window must trigger warning");
        assert_eq!(issue.severity, LintSeverity::Warning);
        assert_eq!(issue.category, LintCategory::Behavior);
        let fix = issue
            .fix
            .clone()
            .expect("must offer Enable Open on Launch fix");
        assert_eq!(fix.label(), "Enable Open on Launch");

        // Applying quick-fix sets `open_on_launch = true` and clears the warning.
        assert!(fix.apply(&mut project));
        assert!(matches!(
            project.screens[1].presentation,
            crate::description::ScreenPresentation::Window {
                open_on_launch: true,
                ..
            }
        ));
        let after_fix = evaluate_project(&project, None);
        assert!(
            after_fix
                .active_issues()
                .all(|i| i.rule != LintRuleId::UnreachableSecondaryWindow),
            "enabling open_on_launch must clear UnreachableSecondaryWindow"
        );

        // Turning open_on_launch back off but wiring a NavigateTo button also clears it.
        if let crate::description::ScreenPresentation::Window { open_on_launch, .. } =
            &mut project.screens[1].presentation
        {
            *open_on_launch = false;
        }
        let open_btn = WidgetNode::new(Widget::Button {
            text: "Open Inspector".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        })
        .with_navigation("on_click", "Inspector");
        project.screens[0].root.children.push(open_btn);
        let with_nav = evaluate_project(&project, None);
        assert!(
            with_nav
                .active_issues()
                .all(|i| i.rule != LintRuleId::UnreachableSecondaryWindow),
            "incoming NavigateTo trigger must clear UnreachableSecondaryWindow"
        );
    }

    #[test]
    fn transform_3d_without_perspective_warns_and_quick_fix_adds_parent_perspective() {
        let mut project = Project::new("3D Perspective Lint");
        let root_id = project.screens[0].root.id.0.clone();

        // Direct child with Y tilt and no ancestor perspective -> warns with fix on screen root.
        let tilted_card = WidgetNode::new(Widget::Panel { glass: None })
            .with_name("Hero Card")
            .with_style(NodeStyle {
                rotation_y_deg: Some(25.0),
                ..NodeStyle::default()
            });
        let card_id = tilted_card.id.0.clone();
        project.screens[0].root.children.push(tilted_card);

        // Pure Z spin does NOT require perspective.
        let flat_spin = WidgetNode::new(Widget::Label {
            text: "Flat Spin".into(),
        })
        .with_style(NodeStyle {
            rotation_z_deg: Some(15.0),
            ..NodeStyle::default()
        });
        let spin_id = flat_spin.id.0.clone();
        project.screens[0].root.children.push(flat_spin);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::Transform3dWithoutPerspective
                    && i.target.node_id() == Some(&card_id)
            })
            .expect("tilted card without ancestor perspective must warn");
        assert_eq!(issue.severity, LintSeverity::Warning);
        assert_eq!(issue.category, LintCategory::Layout);
        assert!(
            report.active_issues().all(|i| {
                !(i.rule == LintRuleId::Transform3dWithoutPerspective
                    && i.target.node_id() == Some(&spin_id))
            }),
            "pure Z rotation should not trigger Transform3dWithoutPerspective"
        );

        let fix = issue
            .fix
            .clone()
            .expect("Transform3dWithoutPerspective must offer a parent perspective quick-fix");
        assert_eq!(fix.label(), "Add 800 pixel perspective to parent");
        assert!(fix.apply(&mut project));
        assert_eq!(
            project.screens[0]
                .root
                .find_node(&root_id)
                .expect("root")
                .style
                .perspective,
            Some(800.0)
        );

        let after_fix = evaluate_project(&project, None);
        assert!(
            after_fix
                .active_issues()
                .all(|i| i.rule != LintRuleId::Transform3dWithoutPerspective),
            "applying parent perspective quick-fix must resolve warning"
        );
    }

    #[test]
    fn nested_3d_flattened_by_parent_warns_and_quick_fix_enables_preserve_3d() {
        let mut project = Project::new("Nested 3D Lint");
        project.screens[0].root.style.perspective = Some(800.0);

        let mut card = WidgetNode::new(Widget::Panel { glass: Some(10.0) })
            .with_name("Tilted Card")
            .with_style(NodeStyle {
                rotation_y_deg: Some(20.0),
                ..NodeStyle::default()
            });
        let card_id = card.id.0.clone();

        let floating = WidgetNode::new(Widget::Label {
            text: "Elevated".into(),
        })
        .with_name("Elevated Badge")
        .with_style(NodeStyle {
            translate_z: Some(32.0),
            ..NodeStyle::default()
        });
        let floating_id = floating.id.0.clone();
        card.children.push(floating);
        project.screens[0].root.children.push(card);

        let report = evaluate_project(&project, None);
        let issue = report
            .active_issues()
            .find(|i| {
                i.rule == LintRuleId::Nested3dFlattenedByParent
                    && i.target.node_id() == Some(&floating_id)
            })
            .expect("nested 3D child inside flat 3D parent must warn");
        assert_eq!(issue.severity, LintSeverity::Warning);
        assert_eq!(issue.category, LintCategory::Layout);

        let fix = issue
            .fix
            .clone()
            .expect("Nested3dFlattenedByParent must offer preserve-3d quick-fix");
        assert_eq!(fix.label(), "Enable Keep Children in 3D on parent");
        assert!(fix.apply(&mut project));
        assert_eq!(
            project.screens[0]
                .root
                .find_node(&card_id)
                .expect("card")
                .style
                .transform_style,
            Some(TransformStyleKind::Preserve3d)
        );

        let after_fix = evaluate_project(&project, None);
        assert!(
            after_fix
                .active_issues()
                .all(|i| i.rule != LintRuleId::Nested3dFlattenedByParent),
            "enabling preserve-3d on parent must resolve Nested3dFlattenedByParent"
        );
    }
}
