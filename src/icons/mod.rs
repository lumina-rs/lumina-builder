//! Tree panel icons — SVG icons for widget type indicators.
//!
//! Loaded during app startup via the renderer, stored as TextureIds.
//! Uses the same Lucide-style stroke aesthetic as lumina-ui's WidgetIcons.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lumina::TextureId;
use lumina_ui::widgets::{EmbeddedIconSet, IconSet, IconSource};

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

/// Loaded tree panel icons, mapping category names to texture IDs.
#[derive(Clone)]
pub struct TreeIcons {
    textures: Rc<HashMap<&'static str, TextureId>>,
}

impl TreeIcons {
    /// Registers, rasterizes, and returns the tree icon set.
    ///
    /// Call during `on_setup` when the renderer is available.
    pub fn load(renderer: &mut lumina::Renderer) -> Option<Self> {
        let mut set = EmbeddedIconSet::new(16);
        set.register("stack_v", STACK_V_SVG)
            .register("stack_h", STACK_H_SVG)
            .register("stack_z", STACK_Z_SVG)
            .register("container", CONTAINER_SVG)
            .register("text", TEXT_SVG)
            .register("input", INPUT_SVG)
            .register("button", BUTTON_SVG)
            .register("toggle", TOGGLE_SVG)
            .register("select", SELECT_SVG)
            .register("list", LIST_SVG)
            .register("badge", BADGE_SVG)
            .register("progress", PROGRESS_SVG)
            .register("spacer", SPACER_SVG)
            .register("divider", DIVIDER_SVG)
            .register("image", IMAGE_SVG)
            .register("nav", NAV_SVG)
            .register("custom", CUSTOM_SVG);

        let loaded = set.load(renderer);
        if loaded == 0 {
            return None;
        }

        // Extract TextureIds from the EmbeddedIconSet into our own map.
        let names = [
            "stack_v",
            "stack_h",
            "stack_z",
            "container",
            "text",
            "input",
            "button",
            "toggle",
            "select",
            "list",
            "badge",
            "progress",
            "spacer",
            "divider",
            "image",
            "nav",
            "custom",
        ];
        let mut textures = HashMap::new();
        for name in names {
            if let Some(IconSource::Texture(id)) = set.get(name) {
                textures.insert(name, id);
            }
        }

        Some(Self {
            textures: Rc::new(textures),
        })
    }

    /// Returns the icon source for a widget type name.
    pub fn for_widget_type(&self, type_name: &str) -> Option<IconSource> {
        let key = match type_name {
            "VStack" => "stack_v",
            "HStack" => "stack_h",
            "ZStack" => "stack_z",

            "Panel" | "ScrollView" | "SplitView" => "container",

            "Spacer" => "spacer",
            "Divider" => "divider",

            "Label" | "RichLabel" => "text",

            "TextInput" | "TextArea" | "NumberInput" | "ColorPicker" => "input",

            "Button" | "IconButton" => "button",

            "Checkbox" | "Toggle" | "RadioGroup" | "Slider" => "toggle",

            "Select" | "Tabs" | "Breadcrumb" => "select",

            "Table" | "TreeView" | "ListView" => "list",

            "Badge" | "Chip" | "Spinner" => "badge",

            "ProgressBar" => "progress",

            "Image" | "Icon" => "image",

            "Menu" | "MenuBar" | "Toolbar" | "StatusBar" => "nav",

            "Custom" => "custom",

            _ => "container",
        };
        self.textures.get(key).copied().map(IconSource::Texture)
    }
}

// =============================================================================
// Toolbar Icons
// =============================================================================

/// Loaded toolbar icons for tool-mode and alignment buttons.
#[derive(Clone, Copy)]
pub struct ToolbarIcons {
    pub cursor: TextureId,
    pub hand: TextureId,
    pub align_left: TextureId,
    pub align_center_h: TextureId,
    pub align_right: TextureId,
    pub align_top: TextureId,
    pub align_center_v: TextureId,
    pub align_bottom: TextureId,
    pub distribute_h: TextureId,
    pub distribute_v: TextureId,
}

impl ToolbarIcons {
    /// Registers, rasterizes, and returns the toolbar icon set.
    pub fn load(renderer: &mut lumina::Renderer) -> Option<Self> {
        let mut set = EmbeddedIconSet::new(16);
        set.register("cursor", CURSOR_SVG)
            .register("hand", HAND_SVG)
            .register("align_left", ALIGN_LEFT_SVG)
            .register("align_center_h", ALIGN_CENTER_H_SVG)
            .register("align_right", ALIGN_RIGHT_SVG)
            .register("align_top", ALIGN_TOP_SVG)
            .register("align_center_v", ALIGN_CENTER_V_SVG)
            .register("align_bottom", ALIGN_BOTTOM_SVG)
            .register("distribute_h", DISTRIBUTE_H_SVG)
            .register("distribute_v", DISTRIBUTE_V_SVG);

        let loaded = set.load(renderer);
        if loaded == 0 {
            return None;
        }

        let tex = |name: &str| -> Option<TextureId> {
            match set.get(name) {
                Some(IconSource::Texture(id)) => Some(id),
                _ => None,
            }
        };

        Some(Self {
            cursor: tex("cursor")?,
            hand: tex("hand")?,
            align_left: tex("align_left")?,
            align_center_h: tex("align_center_h")?,
            align_right: tex("align_right")?,
            align_top: tex("align_top")?,
            align_center_v: tex("align_center_v")?,
            align_bottom: tex("align_bottom")?,
            distribute_h: tex("distribute_h")?,
            distribute_v: tex("distribute_v")?,
        })
    }
}

// =============================================================================
// Thread-local ambient state
// =============================================================================

thread_local! {
    static CURRENT: RefCell<Option<TreeIcons>> = const { RefCell::new(None) };
    static CURRENT_TOOLBAR: std::cell::Cell<Option<ToolbarIcons>> = const { std::cell::Cell::new(None) };
}

impl TreeIcons {
    /// Sets the current tree icons (call once after loading).
    pub fn set_current(icons: TreeIcons) {
        CURRENT.with(|c| *c.borrow_mut() = Some(icons));
    }

    /// Returns the current tree icons, if loaded.
    pub fn current() -> Option<TreeIcons> {
        CURRENT.with(|c| c.borrow().clone())
    }
}

impl ToolbarIcons {
    /// Sets the current toolbar icons (call once after loading).
    pub fn set_current(icons: ToolbarIcons) {
        CURRENT_TOOLBAR.with(|c| c.set(Some(icons)));
    }

    /// Returns the current toolbar icons, if loaded.
    pub fn current() -> Option<ToolbarIcons> {
        CURRENT_TOOLBAR.with(|c| c.get())
    }
}
