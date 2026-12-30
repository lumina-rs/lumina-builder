//! Builder chrome icons — SVG sources for the tree panel and toolbar.
//!
//! Each icon rasterizes at the size it is laid out at via the engine's
//! resolve pass, so there is no loading step and no renderer access.
//! Uses the same Lucide-style stroke aesthetic as lumina-ui's WidgetIcons.

use lumina_ui::widgets::IconSource;

// SVG bytes embedded at compile time — tree panel icons.
const STACK_V_SVG: &[u8] = include_bytes!("stack_v.svg");
const STACK_H_SVG: &[u8] = include_bytes!("stack_h.svg");
const STACK_Z_SVG: &[u8] = include_bytes!("stack_z.svg");
const CONTAINER_SVG: &[u8] = include_bytes!("container.svg");
const TEXT_SVG: &[u8] = include_bytes!("text.svg");
const INPUT_SVG: &[u8] = include_bytes!("input.svg");
const BUTTON_SVG: &[u8] = include_bytes!("button.svg");
const TOGGLE_SVG: &[u8] = include_bytes!("toggle.svg");
const SELECT_SVG: &[u8] = include_bytes!("select.svg");
const LIST_SVG: &[u8] = include_bytes!("list.svg");
const BADGE_SVG: &[u8] = include_bytes!("badge.svg");
const PROGRESS_SVG: &[u8] = include_bytes!("progress.svg");
const SPACER_SVG: &[u8] = include_bytes!("spacer.svg");
const DIVIDER_SVG: &[u8] = include_bytes!("divider.svg");
const IMAGE_SVG: &[u8] = include_bytes!("image.svg");
const NAV_SVG: &[u8] = include_bytes!("nav.svg");
const CUSTOM_SVG: &[u8] = include_bytes!("custom.svg");
const COMPONENT_SVG: &[u8] = include_bytes!("component.svg");

// SVG bytes embedded at compile time — toolbar icons.
const CURSOR_SVG: &[u8] = include_bytes!("cursor.svg");
const HAND_SVG: &[u8] = include_bytes!("hand.svg");
const ALIGN_LEFT_SVG: &[u8] = include_bytes!("align_left.svg");
const ALIGN_CENTER_H_SVG: &[u8] = include_bytes!("align_center_h.svg");
const ALIGN_RIGHT_SVG: &[u8] = include_bytes!("align_right.svg");
const ALIGN_TOP_SVG: &[u8] = include_bytes!("align_top.svg");
const ALIGN_CENTER_V_SVG: &[u8] = include_bytes!("align_center_v.svg");
const ALIGN_BOTTOM_SVG: &[u8] = include_bytes!("align_bottom.svg");
const DISTRIBUTE_H_SVG: &[u8] = include_bytes!("distribute_h.svg");
const DISTRIBUTE_V_SVG: &[u8] = include_bytes!("distribute_v.svg");
const HELP_SVG: &[u8] = include_bytes!("help.svg");
const TOOLTIP_BADGE_SVG: &[u8] = include_bytes!("tooltip_badge.svg");
const VALIDATION_BADGE_SVG: &[u8] = include_bytes!("validation_badge.svg");
const STATES_BADGE_SVG: &[u8] = include_bytes!("states_badge.svg");
const SIDEBAR_RIGHT_SVG: &[u8] = include_bytes!("sidebar_right.svg");
const OVERLAY_MODAL_SVG: &[u8] = include_bytes!("overlay_modal.svg");
const OVERLAY_SHEET_SVG: &[u8] = include_bytes!("overlay_sheet.svg");
const OVERLAY_DRAWER_SVG: &[u8] = include_bytes!("overlay_drawer.svg");
const OVERLAY_FULLSCREEN_SVG: &[u8] = include_bytes!("overlay_fullscreen.svg");
const OVERLAY_WINDOW_SVG: &[u8] = include_bytes!("overlay_window.svg");
const ROTATE_ORIENTATION_SVG: &[u8] = include_bytes!("rotate_orientation.svg");
const FOCUS_ORDER_SVG: &[u8] = include_bytes!("focus_order.svg");
const COLOR_VISION_SVG: &[u8] = include_bytes!("color_vision.svg");
const GLOBE_SVG: &[u8] = include_bytes!("globe.svg");
const CODE_SVG: &[u8] = include_bytes!("code.svg");
#[cfg(not(target_arch = "wasm32"))]
const POP_OUT_SVG: &[u8] = include_bytes!("pop_out.svg");
#[cfg(not(target_arch = "wasm32"))]
const DOCK_BACK_SVG: &[u8] = include_bytes!("dock_back.svg");

/// Speech-bubble badge icon shown on selected canvas widgets that have a tooltip (§1.20).
pub const TOOLTIP_BADGE_ICON: IconSource = IconSource::Svg(TOOLTIP_BADGE_SVG);

/// Shield-check badge icon shown on selected canvas input widgets with validation rules (§1.21).
pub const VALIDATION_BADGE_ICON: IconSource = IconSource::Svg(VALIDATION_BADGE_SVG);

/// Layered-squares badge icon shown on selected canvas widgets that have named states (§1.16).
pub const STATES_BADGE_ICON: IconSource = IconSource::Svg(STATES_BADGE_SVG);

/// Four-diamond badge icon for reusable component instances & definitions.
pub const COMPONENT_ICON: IconSource = IconSource::Svg(COMPONENT_SVG);

/// Rectangle with right partition — toggles the right inspector panel.
pub const SIDEBAR_RIGHT_ICON: IconSource = IconSource::Svg(SIDEBAR_RIGHT_SVG);

/// Device-rotation icon for flipping artboard orientation (Portrait ↔ Landscape, §1.10).
pub const ROTATE_ORIENTATION_ICON: IconSource = IconSource::Svg(ROTATE_ORIENTATION_SVG);

/// Dual Tab-arrow icon for toggling the canvas keyboard navigation overlay.
pub const FOCUS_ORDER_ICON: IconSource = IconSource::Svg(FOCUS_ORDER_SVG);

/// Eye icon for the canvas accessibility & color-vision simulation popover.
pub const COLOR_VISION_ICON: IconSource = IconSource::Svg(COLOR_VISION_SVG);

/// Globe icon for internationalization / localization extract actions.
pub const GLOBE_ICON: IconSource = IconSource::Svg(GLOBE_SVG);

/// Code angle-brackets icon for live theme source toggles.
pub const CODE_ICON: IconSource = IconSource::Svg(CODE_SVG);

/// Desktop window frame icon for secondary window screens and window switchers.
pub const WINDOW_ICON: IconSource = IconSource::Svg(OVERLAY_WINDOW_SVG);

/// External-window icon for popping Live Preview or Live Connect into a separate desktop window.
#[cfg(not(target_arch = "wasm32"))]
pub const POP_OUT_ICON: IconSource = IconSource::Svg(POP_OUT_SVG);

/// Return-to-window icon for docking a detached companion window back into the main workspace.
#[cfg(not(target_arch = "wasm32"))]
pub const DOCK_BACK_ICON: IconSource = IconSource::Svg(DOCK_BACK_SVG);

/// Presentation style icon for overlay and secondary window screens in the screen list and Flow view (§1.14).
pub fn overlay_presentation_icon(
    presentation: &crate::description::ScreenPresentation,
) -> Option<IconSource> {
    use crate::description::ScreenPresentation;
    match presentation {
        ScreenPresentation::Replace => None,
        ScreenPresentation::Modal { .. } => Some(IconSource::Svg(OVERLAY_MODAL_SVG)),
        ScreenPresentation::Sheet { .. } => Some(IconSource::Svg(OVERLAY_SHEET_SVG)),
        ScreenPresentation::Drawer { .. } => Some(IconSource::Svg(OVERLAY_DRAWER_SVG)),
        ScreenPresentation::Fullscreen => Some(IconSource::Svg(OVERLAY_FULLSCREEN_SVG)),
        ScreenPresentation::Window { .. } => Some(WINDOW_ICON),
    }
}

/// Widget-type icons for the tree panel.
#[derive(Clone, Copy)]
pub struct TreeIcons;

impl TreeIcons {
    /// Returns the icon source for a widget type name.
    pub fn for_widget_type(self, type_name: &str) -> Option<IconSource> {
        let svg: &'static [u8] = match type_name {
            "VStack" => STACK_V_SVG,
            "HStack" => STACK_H_SVG,
            "ZStack" => STACK_Z_SVG,

            "Panel" | "ScrollView" | "SplitView" | "RouteOutlet" | "ComponentSlot" => CONTAINER_SVG,

            "Spacer" => SPACER_SVG,
            "Divider" => DIVIDER_SVG,

            "Label" | "RichLabel" => TEXT_SVG,

            "TextInput" | "TextArea" | "NumberInput" | "ColorPicker" => INPUT_SVG,
            "DatePicker" | "Calendar" => lumina_ui::icons::CALENDAR_SVG,

            "Button" | "IconButton" => BUTTON_SVG,

            "Checkbox" | "Toggle" | "RadioGroup" | "Slider" => TOGGLE_SVG,

            "Select" | "Combobox" | "SegmentedControl" | "Tabs" | "Breadcrumb" => SELECT_SVG,

            "Table" | "TreeView" | "ListView" => LIST_SVG,

            "Badge" | "Chip" | "Spinner" => BADGE_SVG,
            "Alert" => lumina_ui::icons::INFO_SVG,
            "ErrorState" => lumina_ui::icons::ERROR_SVG,
            "EmptyState" => lumina_ui::icons::DOCUMENT_SVG,
            "Skeleton" => PROGRESS_SVG,

            "ProgressBar" => PROGRESS_SVG,

            "Image" | "Icon" => IMAGE_SVG,

            "Menu" | "MenuBar" | "Toolbar" | "StatusBar" => NAV_SVG,

            "Custom" => CUSTOM_SVG,
            "ComponentInstance" => COMPONENT_SVG,

            _ => CONTAINER_SVG,
        };
        Some(IconSource::Svg(svg))
    }
}

// =============================================================================
// Toolbar Icons
// =============================================================================

/// Toolbar icons for tool-mode and alignment buttons.
#[derive(Clone, Copy)]
pub struct ToolbarIcons {
    pub cursor: IconSource,
    pub hand: IconSource,
    pub align_left: IconSource,
    pub align_center_h: IconSource,
    pub align_right: IconSource,
    pub align_top: IconSource,
    pub align_center_v: IconSource,
    pub align_bottom: IconSource,
    pub distribute_h: IconSource,
    pub distribute_v: IconSource,
    pub help: IconSource,
}

impl ToolbarIcons {
    /// The built-in toolbar icon set.
    pub const fn builtin() -> Self {
        Self {
            cursor: IconSource::Svg(CURSOR_SVG),
            hand: IconSource::Svg(HAND_SVG),
            align_left: IconSource::Svg(ALIGN_LEFT_SVG),
            align_center_h: IconSource::Svg(ALIGN_CENTER_H_SVG),
            align_right: IconSource::Svg(ALIGN_RIGHT_SVG),
            align_top: IconSource::Svg(ALIGN_TOP_SVG),
            align_center_v: IconSource::Svg(ALIGN_CENTER_V_SVG),
            align_bottom: IconSource::Svg(ALIGN_BOTTOM_SVG),
            distribute_h: IconSource::Svg(DISTRIBUTE_H_SVG),
            distribute_v: IconSource::Svg(DISTRIBUTE_V_SVG),
            help: IconSource::Svg(HELP_SVG),
        }
    }
}
