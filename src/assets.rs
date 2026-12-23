//! Asset Management — image loading/caching, icon sets, and project asset scanning.
//!
//! Shared by Canvas, Preview, Inspector, Icon Browser, Asset Sidebar, and Export.
//! Holds:
//! - [`IconRegistry`]: bundled **Lucide** (via `lumina_ui::icons`) and **Material**
//!   `EmbeddedIconSet`s plus optional user-provided SVG directories on desktop.
//! - [`AssetStore`]: project-relative image path resolution, stamp-checked byte
//!   caching (`Arc<[u8]>`), and file import helpers.
//! - [`render_image_view`] & [`render_icon_view`]: unified rendering for canvas,
//!   live preview, and inspector thumbnails.
//! - [`scan_project_assets`]: walks all screens (including state variants) for the
//!   Project Asset Sidebar, broken-reference detection, and deduplicated export.

use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::SystemTime;

use lumina::{
    AlignItems, Color, ColorMatrix, Filter, ImageFit as LuminaImageFit, JustifyContent,
    LoopMode as LuminaLoopMode, Overflow, Radius, Role, Style, View,
};
use lumina_ui::icons as ui_icons;
#[cfg(not(target_arch = "wasm32"))]
use lumina_ui::layout::hstack;
use lumina_ui::layout::{label, vstack};
use lumina_ui::theme::{Space, StyledText, TextTier, Theme};
use lumina_ui::widgets::{EmbeddedIconSet, IconSet, IconSource, icon, image_bytes};

use crate::description::{ColorValue, ImageFit, ImageLoopMode, Project, Widget, WidgetNode};

// =============================================================================
// Constants & Drag Payloads
// =============================================================================

/// Image extensions accepted by OS file drop and file dialogs (raster + SVG).
#[cfg(not(target_arch = "wasm32"))]
pub const SUPPORTED_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "svg", "webp", "gif", "bmp", "tif", "tiff", "ico",
];

/// Drag payload for dragging an icon from the Icon Browser onto the canvas or
/// onto a widget's icon slot (`Button`, `IconButton`, `Icon`, `Menu`, `TreeView`).
#[derive(Debug, Clone)]
pub struct IconDragPayload {
    /// Canonical or short icon reference (e.g. `"lucide:search"`, `"material:home"`).
    pub icon_name: String,
}

/// Drag payload for dragging an image asset from the Project Asset Sidebar onto
/// the canvas (creates an `Image` widget or updates an existing `Image`'s source).
#[derive(Debug, Clone)]
pub struct ImageDragPayload {
    /// Project-relative (or absolute if unsaved) image source path.
    pub source: String,
}

/// Returns `true` when `path` has a supported image file extension (case-insensitive).
#[cfg(not(target_arch = "wasm32"))]
pub fn is_supported_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_IMAGE_EXTENSIONS.iter().any(|&s| s == lower)
        })
}

/// Returns `true` when `source` names an SVG file by extension.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_svg_source(source: &str) -> bool {
    source
        .rsplit('.')
        .next()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}

/// Returns `true` when raw file bytes look like an SVG document.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_svg_bytes(bytes: &[u8]) -> bool {
    let Ok(prefix) = std::str::from_utf8(&bytes[..bytes.len().min(512)]) else {
        return false;
    };
    let trimmed = prefix.trim_start_matches('\u{feff}').trim_start();
    trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
}

/// Maps builder [`ImageFit`] to engine [`LuminaImageFit`].
pub fn to_lumina_fit(fit: Option<ImageFit>) -> LuminaImageFit {
    match fit {
        None | Some(ImageFit::Cover) => LuminaImageFit::Cover,
        Some(ImageFit::Contain) => LuminaImageFit::Contain,
        Some(ImageFit::Fill) => LuminaImageFit::Fill,
        Some(ImageFit::ScaleDown) => LuminaImageFit::ScaleDown,
    }
}

/// Maps builder [`ImageLoopMode`] to engine [`LuminaLoopMode`].
pub fn to_lumina_loop_mode(mode: ImageLoopMode) -> LuminaLoopMode {
    match mode {
        ImageLoopMode::Loop => LuminaLoopMode::Loop,
        ImageLoopMode::PingPong => LuminaLoopMode::PingPong,
        ImageLoopMode::Once => LuminaLoopMode::Once,
        ImageLoopMode::OnceAndHold => LuminaLoopMode::OnceAndHold,
        ImageLoopMode::Repeat(n) => LuminaLoopMode::Repeat(n),
    }
}

/// Playback settings forwarded to animated raster images (`GIF`, `APNG`, `WebP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImagePlayback {
    pub playing: bool,
    pub loop_mode: Option<ImageLoopMode>,
}

impl ImagePlayback {
    /// Holds frame 0 without scheduling animation wakeups (used for sidebar thumbnails).
    pub const PAUSED: Self = Self {
        playing: false,
        loop_mode: None,
    };
}

impl Default for ImagePlayback {
    fn default() -> Self {
        Self {
            playing: true,
            loop_mode: None,
        }
    }
}

/// Builds a multiplicative tint [`ColorMatrix`] blended by `color.a`.
///
/// Full-alpha white (`#FFFFFF`) and zero-alpha colors both yield the identity
/// matrix so untouched images remain unchanged.
pub fn tint_color_matrix(color: Color) -> ColorMatrix {
    let a = color.alpha().clamp(0.0, 1.0);
    let r = 1.0 - a + color.linear_r() * a;
    let g = 1.0 - a + color.linear_g() * a;
    let b = 1.0 - a + color.linear_b() * a;
    ColorMatrix {
        matrix: [
            [r, 0.0, 0.0, 0.0],
            [0.0, g, 0.0, 0.0],
            [0.0, 0.0, b, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
        offset: [0.0; 4],
    }
}

/// Replaces `currentColor` with `#ffffff` so an SVG rasterizes as a white
/// stencil tinted by the view's background color.
#[cfg(not(target_arch = "wasm32"))]
pub fn white_filled_svg(svg: &[u8]) -> Vec<u8> {
    match std::str::from_utf8(svg) {
        Ok(s) => s.replace("currentColor", "#ffffff").into_bytes(),
        Err(_) => svg.to_vec(),
    }
}

/// Formats a byte count compactly for thumbnails and sidebar metadata.
pub fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

// =============================================================================
// Bundled Icon Sets (Lucide + Material)
// =============================================================================

struct StaticIconMeta {
    name: &'static str,
    category: &'static str,
    svg: &'static [u8],
}

/// Lucide-style stroke icons bundled with `lumina-ui`.
const LUCIDE_ICONS: &[StaticIconMeta] = &[
    // Actions
    StaticIconMeta {
        name: "search",
        category: "Actions",
        svg: ui_icons::SEARCH_SVG,
    },
    StaticIconMeta {
        name: "plus",
        category: "Actions",
        svg: ui_icons::PLUS_SVG,
    },
    StaticIconMeta {
        name: "minus",
        category: "Actions",
        svg: ui_icons::MINUS_SVG,
    },
    StaticIconMeta {
        name: "close",
        category: "Actions",
        svg: ui_icons::CLOSE_SVG,
    },
    StaticIconMeta {
        name: "checkmark",
        category: "Actions",
        svg: ui_icons::CHECKMARK_SVG,
    },
    StaticIconMeta {
        name: "undo",
        category: "Actions",
        svg: ui_icons::UNDO_SVG,
    },
    StaticIconMeta {
        name: "redo",
        category: "Actions",
        svg: ui_icons::REDO_SVG,
    },
    StaticIconMeta {
        name: "copy",
        category: "Actions",
        svg: ui_icons::COPY_SVG,
    },
    StaticIconMeta {
        name: "cut",
        category: "Actions",
        svg: ui_icons::CUT_SVG,
    },
    StaticIconMeta {
        name: "paste",
        category: "Actions",
        svg: ui_icons::PASTE_SVG,
    },
    StaticIconMeta {
        name: "trash",
        category: "Actions",
        svg: ui_icons::TRASH_SVG,
    },
    StaticIconMeta {
        name: "refresh",
        category: "Actions",
        svg: ui_icons::REFRESH_SVG,
    },
    StaticIconMeta {
        name: "settings",
        category: "Actions",
        svg: ui_icons::SETTINGS_SVG,
    },
    StaticIconMeta {
        name: "filter",
        category: "Actions",
        svg: ui_icons::FILTER_SVG,
    },
    // Navigation
    StaticIconMeta {
        name: "home",
        category: "Navigation",
        svg: ui_icons::HOME_SVG,
    },
    StaticIconMeta {
        name: "arrow-left",
        category: "Navigation",
        svg: ui_icons::ARROW_LEFT_SVG,
    },
    StaticIconMeta {
        name: "arrow-right",
        category: "Navigation",
        svg: ui_icons::ARROW_RIGHT_SVG,
    },
    StaticIconMeta {
        name: "arrow-up",
        category: "Navigation",
        svg: ui_icons::ARROW_UP_SVG,
    },
    StaticIconMeta {
        name: "arrow-down",
        category: "Navigation",
        svg: ui_icons::ARROW_DOWN_SVG,
    },
    StaticIconMeta {
        name: "chevron-left",
        category: "Navigation",
        svg: ui_icons::CHEVRON_LEFT_SVG,
    },
    StaticIconMeta {
        name: "chevron-right",
        category: "Navigation",
        svg: ui_icons::CHEVRON_RIGHT_SVG,
    },
    StaticIconMeta {
        name: "chevron-up",
        category: "Navigation",
        svg: ui_icons::CHEVRON_UP_SVG,
    },
    StaticIconMeta {
        name: "chevron-down",
        category: "Navigation",
        svg: ui_icons::CHEVRON_DOWN_SVG,
    },
    StaticIconMeta {
        name: "disclosure-right",
        category: "Navigation",
        svg: ui_icons::DISCLOSURE_RIGHT_SVG,
    },
    StaticIconMeta {
        name: "disclosure-down",
        category: "Navigation",
        svg: ui_icons::DISCLOSURE_DOWN_SVG,
    },
    StaticIconMeta {
        name: "sort-asc",
        category: "Navigation",
        svg: ui_icons::SORT_ASC_SVG,
    },
    StaticIconMeta {
        name: "sort-desc",
        category: "Navigation",
        svg: ui_icons::SORT_DESC_SVG,
    },
    StaticIconMeta {
        name: "fullscreen",
        category: "Navigation",
        svg: ui_icons::FULLSCREEN_SVG,
    },
    StaticIconMeta {
        name: "fullscreen-exit",
        category: "Navigation",
        svg: ui_icons::FULLSCREEN_EXIT_SVG,
    },
    StaticIconMeta {
        name: "zoom-in",
        category: "Navigation",
        svg: ui_icons::ZOOM_IN_SVG,
    },
    StaticIconMeta {
        name: "zoom-out",
        category: "Navigation",
        svg: ui_icons::ZOOM_OUT_SVG,
    },
    // File
    StaticIconMeta {
        name: "document",
        category: "File",
        svg: ui_icons::DOCUMENT_SVG,
    },
    StaticIconMeta {
        name: "document-new",
        category: "File",
        svg: ui_icons::DOCUMENT_NEW_SVG,
    },
    StaticIconMeta {
        name: "folder",
        category: "File",
        svg: ui_icons::FOLDER_SVG,
    },
    StaticIconMeta {
        name: "folder-open",
        category: "File",
        svg: ui_icons::FOLDER_OPEN_SVG,
    },
    StaticIconMeta {
        name: "save",
        category: "File",
        svg: ui_icons::SAVE_SVG,
    },
    StaticIconMeta {
        name: "download",
        category: "File",
        svg: ui_icons::DOWNLOAD_SVG,
    },
    StaticIconMeta {
        name: "upload",
        category: "File",
        svg: ui_icons::UPLOAD_SVG,
    },
    // View
    StaticIconMeta {
        name: "eye",
        category: "View",
        svg: ui_icons::EYE_SVG,
    },
    StaticIconMeta {
        name: "eye-off",
        category: "View",
        svg: ui_icons::EYE_OFF_SVG,
    },
    StaticIconMeta {
        name: "palette",
        category: "View",
        svg: ui_icons::PALETTE_SVG,
    },
    StaticIconMeta {
        name: "menu",
        category: "View",
        svg: ui_icons::MENU_SVG,
    },
    StaticIconMeta {
        name: "more-horizontal",
        category: "View",
        svg: ui_icons::MORE_HORIZONTAL_SVG,
    },
    StaticIconMeta {
        name: "grid-view",
        category: "View",
        svg: ui_icons::GRID_VIEW_SVG,
    },
    StaticIconMeta {
        name: "list-view",
        category: "View",
        svg: ui_icons::LIST_VIEW_SVG,
    },
    StaticIconMeta {
        name: "sidebar",
        category: "View",
        svg: ui_icons::SIDEBAR_SVG,
    },
    // Status
    StaticIconMeta {
        name: "info",
        category: "Status",
        svg: ui_icons::INFO_SVG,
    },
    StaticIconMeta {
        name: "warning",
        category: "Status",
        svg: ui_icons::WARNING_SVG,
    },
    StaticIconMeta {
        name: "error",
        category: "Status",
        svg: ui_icons::ERROR_SVG,
    },
    // Media
    StaticIconMeta {
        name: "play",
        category: "Media",
        svg: ui_icons::PLAY_SVG,
    },
    StaticIconMeta {
        name: "pause",
        category: "Media",
        svg: ui_icons::PAUSE_SVG,
    },
    StaticIconMeta {
        name: "stop",
        category: "Media",
        svg: ui_icons::STOP_SVG,
    },
    StaticIconMeta {
        name: "skip-forward",
        category: "Media",
        svg: ui_icons::SKIP_FORWARD_SVG,
    },
    StaticIconMeta {
        name: "skip-back",
        category: "Media",
        svg: ui_icons::SKIP_BACK_SVG,
    },
    // Text
    StaticIconMeta {
        name: "bold",
        category: "Text",
        svg: ui_icons::BOLD_SVG,
    },
    StaticIconMeta {
        name: "italic",
        category: "Text",
        svg: ui_icons::ITALIC_SVG,
    },
    StaticIconMeta {
        name: "underline",
        category: "Text",
        svg: ui_icons::UNDERLINE_SVG,
    },
    StaticIconMeta {
        name: "align-left",
        category: "Text",
        svg: ui_icons::ALIGN_LEFT_SVG,
    },
    StaticIconMeta {
        name: "align-center",
        category: "Text",
        svg: ui_icons::ALIGN_CENTER_SVG,
    },
    StaticIconMeta {
        name: "align-right",
        category: "Text",
        svg: ui_icons::ALIGN_RIGHT_SVG,
    },
    // Misc
    StaticIconMeta {
        name: "star",
        category: "Misc",
        svg: ui_icons::STAR_SVG,
    },
    StaticIconMeta {
        name: "star-filled",
        category: "Misc",
        svg: ui_icons::STAR_FILLED_SVG,
    },
    StaticIconMeta {
        name: "link",
        category: "Misc",
        svg: ui_icons::LINK_SVG,
    },
    StaticIconMeta {
        name: "external-link",
        category: "Misc",
        svg: ui_icons::EXTERNAL_LINK_SVG,
    },
    StaticIconMeta {
        name: "drag-handle",
        category: "Misc",
        svg: ui_icons::DRAG_HANDLE_SVG,
    },
    StaticIconMeta {
        name: "user",
        category: "Misc",
        svg: ui_icons::USER_SVG,
    },
    StaticIconMeta {
        name: "lock",
        category: "Misc",
        svg: ui_icons::LOCK_SVG,
    },
    StaticIconMeta {
        name: "unlock",
        category: "Misc",
        svg: ui_icons::UNLOCK_SVG,
    },
    StaticIconMeta {
        name: "calendar",
        category: "Misc",
        svg: ui_icons::CALENDAR_SVG,
    },
    StaticIconMeta {
        name: "clock",
        category: "Misc",
        svg: ui_icons::CLOCK_SVG,
    },
    StaticIconMeta {
        name: "pin",
        category: "Misc",
        svg: ui_icons::PIN_SVG,
    },
];

/// Filled Material-style icons embedded in the builder.
const MATERIAL_ICONS: &[StaticIconMeta] = &[
    // Navigation
    StaticIconMeta {
        name: "home",
        category: "Navigation",
        svg: include_bytes!("icons/material/home.svg"),
    },
    StaticIconMeta {
        name: "menu",
        category: "Navigation",
        svg: include_bytes!("icons/material/menu.svg"),
    },
    StaticIconMeta {
        name: "arrow-back",
        category: "Navigation",
        svg: include_bytes!("icons/material/arrow_back.svg"),
    },
    StaticIconMeta {
        name: "arrow-forward",
        category: "Navigation",
        svg: include_bytes!("icons/material/arrow_forward.svg"),
    },
    StaticIconMeta {
        name: "chevron-right",
        category: "Navigation",
        svg: include_bytes!("icons/material/chevron_right.svg"),
    },
    StaticIconMeta {
        name: "expand-more",
        category: "Navigation",
        svg: include_bytes!("icons/material/expand_more.svg"),
    },
    StaticIconMeta {
        name: "more-vert",
        category: "Navigation",
        svg: include_bytes!("icons/material/more_vert.svg"),
    },
    StaticIconMeta {
        name: "refresh",
        category: "Navigation",
        svg: include_bytes!("icons/material/refresh.svg"),
    },
    // Actions
    StaticIconMeta {
        name: "search",
        category: "Actions",
        svg: include_bytes!("icons/material/search.svg"),
    },
    StaticIconMeta {
        name: "add",
        category: "Actions",
        svg: include_bytes!("icons/material/add.svg"),
    },
    StaticIconMeta {
        name: "remove",
        category: "Actions",
        svg: include_bytes!("icons/material/remove.svg"),
    },
    StaticIconMeta {
        name: "close",
        category: "Actions",
        svg: include_bytes!("icons/material/close.svg"),
    },
    StaticIconMeta {
        name: "check",
        category: "Actions",
        svg: include_bytes!("icons/material/check.svg"),
    },
    StaticIconMeta {
        name: "edit",
        category: "Actions",
        svg: include_bytes!("icons/material/edit.svg"),
    },
    StaticIconMeta {
        name: "delete",
        category: "Actions",
        svg: include_bytes!("icons/material/delete.svg"),
    },
    StaticIconMeta {
        name: "share",
        category: "Actions",
        svg: include_bytes!("icons/material/share.svg"),
    },
    StaticIconMeta {
        name: "bookmark",
        category: "Actions",
        svg: include_bytes!("icons/material/bookmark.svg"),
    },
    StaticIconMeta {
        name: "favorite",
        category: "Actions",
        svg: include_bytes!("icons/material/favorite.svg"),
    },
    StaticIconMeta {
        name: "star",
        category: "Actions",
        svg: include_bytes!("icons/material/star.svg"),
    },
    StaticIconMeta {
        name: "settings",
        category: "Actions",
        svg: include_bytes!("icons/material/settings.svg"),
    },
    // File & Media
    StaticIconMeta {
        name: "folder",
        category: "File",
        svg: include_bytes!("icons/material/folder.svg"),
    },
    StaticIconMeta {
        name: "description",
        category: "File",
        svg: include_bytes!("icons/material/description.svg"),
    },
    StaticIconMeta {
        name: "download",
        category: "File",
        svg: include_bytes!("icons/material/download.svg"),
    },
    StaticIconMeta {
        name: "upload",
        category: "File",
        svg: include_bytes!("icons/material/upload.svg"),
    },
    StaticIconMeta {
        name: "image",
        category: "Media",
        svg: include_bytes!("icons/material/image.svg"),
    },
    StaticIconMeta {
        name: "camera",
        category: "Media",
        svg: include_bytes!("icons/material/camera.svg"),
    },
    StaticIconMeta {
        name: "play-arrow",
        category: "Media",
        svg: include_bytes!("icons/material/play_arrow.svg"),
    },
    StaticIconMeta {
        name: "pause",
        category: "Media",
        svg: include_bytes!("icons/material/pause.svg"),
    },
    StaticIconMeta {
        name: "stop",
        category: "Media",
        svg: include_bytes!("icons/material/stop.svg"),
    },
    // Communication & Status
    StaticIconMeta {
        name: "person",
        category: "Social",
        svg: include_bytes!("icons/material/person.svg"),
    },
    StaticIconMeta {
        name: "mail",
        category: "Social",
        svg: include_bytes!("icons/material/mail.svg"),
    },
    StaticIconMeta {
        name: "notifications",
        category: "Social",
        svg: include_bytes!("icons/material/notifications.svg"),
    },
    StaticIconMeta {
        name: "lock",
        category: "Status",
        svg: include_bytes!("icons/material/lock.svg"),
    },
    StaticIconMeta {
        name: "visibility",
        category: "View",
        svg: include_bytes!("icons/material/visibility.svg"),
    },
    StaticIconMeta {
        name: "info",
        category: "Status",
        svg: include_bytes!("icons/material/info.svg"),
    },
    StaticIconMeta {
        name: "warning",
        category: "Status",
        svg: include_bytes!("icons/material/warning.svg"),
    },
    StaticIconMeta {
        name: "error",
        category: "Status",
        svg: include_bytes!("icons/material/error.svg"),
    },
    StaticIconMeta {
        name: "calendar-today",
        category: "Misc",
        svg: include_bytes!("icons/material/calendar_today.svg"),
    },
    StaticIconMeta {
        name: "schedule",
        category: "Misc",
        svg: include_bytes!("icons/material/schedule.svg"),
    },
    StaticIconMeta {
        name: "shopping-cart",
        category: "Misc",
        svg: include_bytes!("icons/material/shopping_cart.svg"),
    },
];

// =============================================================================
// Resolved Icon & Icon Registry
// =============================================================================

/// A resolved SVG icon from either a bundled [`EmbeddedIconSet`] or a
/// user-provided SVG directory on disk.
#[derive(Debug, Clone)]
pub enum ResolvedIcon {
    /// Static SVG bytes embedded in the binary (Lucide or Material).
    StaticSvg {
        set: &'static str,
        name: &'static str,
        bytes: &'static [u8],
    },
    /// Runtime SVG loaded from a user-provided directory on desktop.
    #[cfg(not(target_arch = "wasm32"))]
    DynamicSvg {
        dir_label: String,
        name: String,
        bytes: Arc<[u8]>,
    },
}

impl ResolvedIcon {
    /// Returns an [`IconSource`] when backed by static SVG bytes.
    pub fn as_icon_source(&self) -> Option<IconSource> {
        match self {
            Self::StaticSvg { bytes, .. } => Some(IconSource::Svg(bytes)),
            #[cfg(not(target_arch = "wasm32"))]
            Self::DynamicSvg { .. } => None,
        }
    }

    /// Returns the raw SVG bytes (used for export to `assets/icons/`).
    pub fn svg_bytes(&self) -> &[u8] {
        match self {
            Self::StaticSvg { bytes, .. } => bytes,
            #[cfg(not(target_arch = "wasm32"))]
            Self::DynamicSvg { bytes, .. } => bytes.as_ref(),
        }
    }

    /// Returns the icon set label (e.g. `"Lucide"`, `"Material"`, or folder name).
    pub fn set_label(&self) -> &str {
        match self {
            Self::StaticSvg { set, .. } => set,
            #[cfg(not(target_arch = "wasm32"))]
            Self::DynamicSvg { dir_label, .. } => dir_label,
        }
    }

    /// Canonical stable identifier for deduplication and export filenames.
    pub fn canonical_id(&self) -> String {
        match self {
            Self::StaticSvg { set, name, .. } => {
                format!("{}_{}", set.to_ascii_lowercase(), name.replace('-', "_"))
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::DynamicSvg {
                dir_label, name, ..
            } => format!(
                "custom_{}_{}",
                dir_label.to_ascii_lowercase(),
                name.replace('-', "_")
            ),
        }
    }
}

/// One browsable entry in the Icon Browser.
#[derive(Debug, Clone)]
pub struct IconEntry {
    /// Reference string stored on widgets (e.g. `"lucide:search"`, `"material:home"`).
    pub reference: String,
    /// Human-readable icon name (e.g. `"search"`, `"arrow-back"`).
    pub display_name: String,
    /// Display name of the owning icon set (`"Lucide"`, `"Material"`, folder name).
    pub set_label: String,
    /// Resolved icon data for live rendering.
    pub resolved: ResolvedIcon,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
struct UserSvgIcon {
    name: String,
    bytes: Arc<[u8]>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
struct UserIconDir {
    /// Path string as configured in `Project::icon_dirs`.
    configured: String,
    /// Display label (directory basename).
    label: String,
    /// Sorted list of discovered `.svg` icons.
    icons: Vec<UserSvgIcon>,
    /// Error message if the directory is missing or unreadable.
    error: Option<String>,
}

/// Registry of bundled (`Lucide`, `Material`) and user-provided SVG icon sets.
pub struct IconRegistry {
    lucide: EmbeddedIconSet,
    material: EmbeddedIconSet,
    #[cfg(not(target_arch = "wasm32"))]
    user_dirs: Vec<UserIconDir>,
    #[cfg(not(target_arch = "wasm32"))]
    synced_dirs: Vec<String>,
    #[cfg(not(target_arch = "wasm32"))]
    synced_project_dir: Option<PathBuf>,
}

impl Default for IconRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl IconRegistry {
    /// Creates a registry pre-populated with the bundled Lucide and Material
    /// [`EmbeddedIconSet`]s.
    pub fn new() -> Self {
        let mut lucide = EmbeddedIconSet::new();
        for item in LUCIDE_ICONS {
            lucide.register(item.name, item.svg);
        }
        let mut material = EmbeddedIconSet::new();
        for item in MATERIAL_ICONS {
            material.register(item.name, item.svg);
        }
        Self {
            lucide,
            material,
            #[cfg(not(target_arch = "wasm32"))]
            user_dirs: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            synced_dirs: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            synced_project_dir: None,
        }
    }

    /// Synchronizes user-provided SVG directories with `Project::icon_dirs`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_user_dirs(&mut self, dirs: &[String], project_dir: Option<&Path>) {
        let proj_owned = project_dir.map(Path::to_path_buf);
        if self.synced_dirs == dirs && self.synced_project_dir == proj_owned {
            return;
        }
        self.reload_user_dirs(dirs, project_dir);
    }

    /// Forces a reload of all configured user SVG directories from disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reload_user_dirs(&mut self, dirs: &[String], project_dir: Option<&Path>) {
        self.synced_dirs = dirs.to_vec();
        self.synced_project_dir = project_dir.map(Path::to_path_buf);
        self.user_dirs = dirs
            .iter()
            .map(|configured| load_user_icon_dir(configured, project_dir))
            .collect();
    }

    /// Lists available icon set filter choices `(set_id, label)`.
    pub fn set_options(&self) -> Vec<(String, String)> {
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let mut opts = vec![
            ("all".to_string(), "All Sets".to_string()),
            (
                "lucide".to_string(),
                format!("Lucide ({})", LUCIDE_ICONS.len()),
            ),
            (
                "material".to_string(),
                format!("Material ({})", MATERIAL_ICONS.len()),
            ),
        ];
        #[cfg(not(target_arch = "wasm32"))]
        for (idx, dir) in self.user_dirs.iter().enumerate() {
            let suffix = if dir.error.is_some() {
                "missing".to_string()
            } else {
                dir.icons.len().to_string()
            };
            opts.push((format!("dir:{idx}"), format!("{} ({suffix})", dir.label)));
        }
        opts
    }

    /// Resolves an icon reference string against all registered sets.
    ///
    /// Supported forms:
    /// - `"lucide:search"` or `"lucide:chevron_down"` (explicit Lucide set)
    /// - `"material:home"` or `"material:play_arrow"` (explicit Material set)
    /// - `"custom:<folder>/<name>"` (explicit user SVG directory)
    /// - `"search"` (unqualified: checks Lucide, then Material, then user dirs)
    pub fn resolve(&self, icon_ref: &str) -> Option<ResolvedIcon> {
        let trimmed = icon_ref.trim();
        if trimmed.is_empty() {
            return None;
        }

        if let Some(rest) = trimmed.strip_prefix("lucide:") {
            return self.resolve_lucide(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("material:") {
            return self.resolve_material(rest);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rest) = trimmed.strip_prefix("custom:") {
            return self.resolve_custom(rest);
        }

        // Unqualified lookup: Lucide -> Material -> user directories.
        if let Some(hit) = self.resolve_lucide(trimmed) {
            return Some(hit);
        }
        if let Some(hit) = self.resolve_material(trimmed) {
            return Some(hit);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(hit) = self.resolve_custom(trimmed) {
            return Some(hit);
        }
        None
    }

    fn resolve_lucide(&self, name: &str) -> Option<ResolvedIcon> {
        let norm = normalize_icon_name(name);
        if let Some(IconSource::Svg(bytes)) = self.lucide.get(&norm) {
            let canonical = LUCIDE_ICONS
                .iter()
                .find(|m| m.name == norm)
                .map_or("icon", |m| m.name);
            return Some(ResolvedIcon::StaticSvg {
                set: "Lucide",
                name: canonical,
                bytes,
            });
        }
        None
    }

    fn resolve_material(&self, name: &str) -> Option<ResolvedIcon> {
        let norm = normalize_icon_name(name);
        if let Some(IconSource::Svg(bytes)) = self.material.get(&norm) {
            let canonical = MATERIAL_ICONS
                .iter()
                .find(|m| m.name == norm)
                .map_or("icon", |m| m.name);
            return Some(ResolvedIcon::StaticSvg {
                set: "Material",
                name: canonical,
                bytes,
            });
        }
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_custom(&self, spec: &str) -> Option<ResolvedIcon> {
        if let Some((dir_part, icon_part)) = spec.split_once('/') {
            let norm = normalize_icon_name(icon_part);
            for dir in &self.user_dirs {
                if dir.label.eq_ignore_ascii_case(dir_part)
                    && let Some(found) = dir
                        .icons
                        .iter()
                        .find(|i| normalize_icon_name(&i.name) == norm)
                {
                    return Some(ResolvedIcon::DynamicSvg {
                        dir_label: dir.label.clone(),
                        name: found.name.clone(),
                        bytes: found.bytes.clone(),
                    });
                }
            }
            return None;
        }
        let norm = normalize_icon_name(spec);
        for dir in &self.user_dirs {
            if let Some(found) = dir
                .icons
                .iter()
                .find(|i| normalize_icon_name(&i.name) == norm)
            {
                return Some(ResolvedIcon::DynamicSvg {
                    dir_label: dir.label.clone(),
                    name: found.name.clone(),
                    bytes: found.bytes.clone(),
                });
            }
        }
        None
    }

    /// Searches registered icon sets with an optional set filter and substring query.
    pub fn search(&self, set_filter: &str, query: &str) -> Vec<IconEntry> {
        let q = query.trim().to_ascii_lowercase();
        let q_norm = q.replace('_', "-");
        let mut results = Vec::new();

        let matches_query = |name: &str, category: &str, set_label: &str| -> bool {
            if q.is_empty() {
                return true;
            }
            let lower_name = name.to_ascii_lowercase();
            lower_name.contains(&q)
                || lower_name.contains(&q_norm)
                || category.to_ascii_lowercase().contains(&q)
                || set_label.to_ascii_lowercase().contains(&q)
        };

        if set_filter == "all" || set_filter == "lucide" {
            for item in LUCIDE_ICONS {
                if matches_query(item.name, item.category, "Lucide") {
                    results.push(IconEntry {
                        reference: format!("lucide:{}", item.name),
                        display_name: item.name.to_string(),
                        set_label: "Lucide".to_string(),
                        resolved: ResolvedIcon::StaticSvg {
                            set: "Lucide",
                            name: item.name,
                            bytes: item.svg,
                        },
                    });
                }
            }
        }

        if set_filter == "all" || set_filter == "material" {
            for item in MATERIAL_ICONS {
                if matches_query(item.name, item.category, "Material") {
                    results.push(IconEntry {
                        reference: format!("material:{}", item.name),
                        display_name: item.name.to_string(),
                        set_label: "Material".to_string(),
                        resolved: ResolvedIcon::StaticSvg {
                            set: "Material",
                            name: item.name,
                            bytes: item.svg,
                        },
                    });
                }
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        for (idx, dir) in self.user_dirs.iter().enumerate() {
            let id = format!("dir:{idx}");
            if set_filter != "all" && set_filter != id {
                continue;
            }
            for item in &dir.icons {
                if matches_query(&item.name, "Custom", &dir.label) {
                    results.push(IconEntry {
                        reference: format!("custom:{}/{}", dir.label, item.name),
                        display_name: item.name.clone(),
                        set_label: dir.label.clone(),
                        resolved: ResolvedIcon::DynamicSvg {
                            dir_label: dir.label.clone(),
                            name: item.name.clone(),
                            bytes: item.bytes.clone(),
                        },
                    });
                }
            }
        }

        results
    }

    /// Returns user directory summaries `(configured_path, label, icon_count, error)`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn user_dir_summaries(&self) -> Vec<(String, String, usize, Option<String>)> {
        self.user_dirs
            .iter()
            .map(|d| {
                (
                    d.configured.clone(),
                    d.label.clone(),
                    d.icons.len(),
                    d.error.clone(),
                )
            })
            .collect()
    }
}

fn normalize_icon_name(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace('_', "-")
}

#[cfg(not(target_arch = "wasm32"))]
fn load_user_icon_dir(configured: &str, project_dir: Option<&Path>) -> UserIconDir {
    let resolved = resolve_asset_path(configured, project_dir);
    let label = Path::new(configured)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("custom")
        .to_string();

    let Some(dir_path) = resolved else {
        return UserIconDir {
            configured: configured.to_string(),
            label,
            icons: Vec::new(),
            error: Some("Save project to resolve relative directory".to_string()),
        };
    };

    let entries = match std::fs::read_dir(&dir_path) {
        Ok(rd) => rd,
        Err(e) => {
            return UserIconDir {
                configured: configured.to_string(),
                label,
                icons: Vec::new(),
                error: Some(format!("Cannot read folder: {e}")),
            };
        }
    };

    let mut icons = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_svg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        if !is_svg {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if let Ok(bytes) = std::fs::read(&path) {
            icons.push(UserSvgIcon {
                name: stem.to_string(),
                bytes: Arc::from(bytes),
            });
        }
    }
    icons.sort_by(|a, b| a.name.cmp(&b.name));

    UserIconDir {
        configured: configured.to_string(),
        label,
        icons,
        error: None,
    }
}

// =============================================================================
// Image Asset Cache & Store
// =============================================================================

/// Whether a loaded image is raster (PNG/JPEG/WebP/etc.) or vector (SVG).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub enum ImageKind {
    Raster,
    Svg,
}

impl ImageKind {
    /// Short uppercase label for metadata chips.
    pub fn label(self) -> &'static str {
        match self {
            Self::Raster => "Image",
            Self::Svg => "SVG",
        }
    }
}

/// Decoded/cached image bytes ready to pass to `image_bytes()` or `View::svg_image()`.
#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub bytes: Arc<[u8]>,
    pub kind: ImageKind,
    pub byte_len: usize,
    pub dimensions: Option<(u32, u32)>,
    /// True when raster bytes decode as a multi-frame animation (GIF, APNG, animated WebP).
    pub is_animated: bool,
}

/// Resolution status of a `Widget::Image` source path.
#[derive(Debug, Clone)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub enum ImageAssetStatus {
    /// `source` is empty (no file assigned yet).
    Empty,
    /// File was found and loaded.
    Loaded(LoadedImage),
    /// Path could not be resolved or read from disk.
    Missing { reason: String },
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
struct CachedImage {
    stamp: FileStamp,
    image: LoadedImage,
}

/// Shared asset cache and icon registry for a workspace.
pub struct AssetStore {
    pub icons: IconRegistry,
    #[cfg(not(target_arch = "wasm32"))]
    images: HashMap<PathBuf, CachedImage>,
}

impl Default for AssetStore {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetStore {
    /// Creates an empty asset store with bundled icon sets ready to browse.
    pub fn new() -> Self {
        Self {
            icons: IconRegistry::new(),
            #[cfg(not(target_arch = "wasm32"))]
            images: HashMap::new(),
        }
    }

    /// Clears cached images so subsequent lookups re-read from disk.
    pub fn clear_image_cache(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.images.clear();
    }

    /// Synchronizes user icon directories from `project.icon_dirs`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn sync_project(&mut self, project: &Project, project_dir: Option<&Path>) {
        self.icons.sync_user_dirs(&project.icon_dirs, project_dir);
    }

    /// Loads (or returns cached) image bytes for `source` relative to `project_dir`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_image(&mut self, source: &str, project_dir: Option<&Path>) -> ImageAssetStatus {
        let trimmed = source.trim();
        if trimmed.is_empty() {
            return ImageAssetStatus::Empty;
        }
        let Some(path) = resolve_asset_path(trimmed, project_dir) else {
            return ImageAssetStatus::Missing {
                reason: "Save project to resolve relative asset path".to_string(),
            };
        };

        let meta = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => {
                self.images.remove(&path);
                return ImageAssetStatus::Missing {
                    reason: format!("Path is not a file: {}", path.display()),
                };
            }
            Err(_) => {
                self.images.remove(&path);
                return ImageAssetStatus::Missing {
                    reason: format!("File not found: {}", trimmed),
                };
            }
        };

        let stamp = FileStamp {
            modified: meta.modified().ok(),
            len: meta.len(),
        };

        if let Some(cached) = self.images.get(&path)
            && cached.stamp == stamp
        {
            return ImageAssetStatus::Loaded(cached.image.clone());
        }

        match std::fs::read(&path) {
            Ok(raw) => {
                let kind = if is_svg_source(trimmed) || is_svg_bytes(&raw) {
                    ImageKind::Svg
                } else {
                    ImageKind::Raster
                };
                let byte_len = raw.len();
                let dimensions = parse_image_dimensions(&raw, kind);
                let is_animated = kind == ImageKind::Raster && lumina::is_animated_image(&raw);
                let loaded = LoadedImage {
                    bytes: Arc::from(raw),
                    kind,
                    byte_len,
                    dimensions,
                    is_animated,
                };
                self.images.insert(
                    path,
                    CachedImage {
                        stamp,
                        image: loaded.clone(),
                    },
                );
                ImageAssetStatus::Loaded(loaded)
            }
            Err(e) => {
                self.images.remove(&path);
                ImageAssetStatus::Missing {
                    reason: format!("Failed to read {trimmed}: {e}"),
                }
            }
        }
    }

    /// On wasm32 (no host filesystem), reports non-empty image paths as unavailable.
    #[cfg(target_arch = "wasm32")]
    pub fn load_image(&mut self, source: &str) -> ImageAssetStatus {
        if source.trim().is_empty() {
            ImageAssetStatus::Empty
        } else {
            ImageAssetStatus::Missing {
                reason: "Local filesystem assets require the desktop app".to_string(),
            }
        }
    }
}

/// Resolves a stored asset path (project-relative or absolute) against `project_dir`.
#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_asset_path(source: &str, project_dir: Option<&Path>) -> Option<PathBuf> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        project_dir.map(|dir| dir.join(p))
    }
}

/// Formats `path` relative to `project_dir` using forward slashes when `path`
/// lives underneath `project_dir`; otherwise returns the normalized absolute path.
#[cfg(not(target_arch = "wasm32"))]
pub fn make_project_relative(path: &Path, project_dir: Option<&Path>) -> String {
    if let Some(dir) = project_dir {
        let canon_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        let canon_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Ok(rel) = canon_path.strip_prefix(&canon_dir) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    path.to_string_lossy().replace('\\', "/")
}

/// Imports an external image file into a saved project's `assets/` folder when
/// the file lives outside `project_dir`, returning the project-relative path to
/// store in `Widget::Image::source`.
///
/// - If `project_dir` is `None` (unsaved project), returns `source_path` directly.
/// - If `source_path` is already under `project_dir`, returns its relative path
///   without copying.
/// - If `source_path` is outside `project_dir`, copies into `<project_dir>/assets/`
///   (reusing an existing file if its bytes are identical, or appending `-2`, `-3`,
///   etc. on name collision) and returns `"assets/<filename>"`.
#[cfg(not(target_arch = "wasm32"))]
pub fn import_image_into_project(
    source_path: &Path,
    project_dir: Option<&Path>,
) -> Result<String, String> {
    if !source_path.is_file() {
        return Err(format!("Image file not found: {}", source_path.display()));
    }
    let Some(proj_dir) = project_dir else {
        return Ok(source_path.to_string_lossy().replace('\\', "/"));
    };

    let canon_dir = std::fs::canonicalize(proj_dir).unwrap_or_else(|_| proj_dir.to_path_buf());
    let canon_src =
        std::fs::canonicalize(source_path).unwrap_or_else(|_| source_path.to_path_buf());
    if let Ok(rel) = canon_src.strip_prefix(&canon_dir) {
        return Ok(rel.to_string_lossy().replace('\\', "/"));
    }

    let src_bytes = std::fs::read(&canon_src)
        .map_err(|e| format!("Failed to read {}: {e}", source_path.display()))?;

    let assets_dir = canon_dir.join("assets");
    std::fs::create_dir_all(&assets_dir)
        .map_err(|e| format!("Failed to create assets directory: {e}"))?;

    let stem = source_path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("image");
    let ext = source_path
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty());

    let mut suffix = 1usize;
    loop {
        let filename = match (suffix, ext) {
            (1, Some(e)) => format!("{stem}.{e}"),
            (1, None) => stem.to_string(),
            (n, Some(e)) => format!("{stem}-{n}.{e}"),
            (n, None) => format!("{stem}-{n}"),
        };
        let dest = assets_dir.join(&filename);
        if dest.exists() {
            if let Ok(existing) = std::fs::read(&dest)
                && existing == src_bytes
            {
                return Ok(format!("assets/{filename}"));
            }
            suffix += 1;
            continue;
        }
        std::fs::write(&dest, &src_bytes)
            .map_err(|e| format!("Failed to copy asset to {}: {e}", dest.display()))?;
        return Ok(format!("assets/{filename}"));
    }
}

// =============================================================================
// Shared Image & Icon Rendering
// =============================================================================

/// Renders a resolved [`ResolvedIcon`] at `size` logical pixels tinted with `color`.
pub fn render_resolved_icon(resolved: &ResolvedIcon, size: f32, color: Color) -> View {
    match resolved {
        ResolvedIcon::StaticSvg { bytes, .. } => {
            icon(IconSource::Svg(bytes)).size(size).color(color).build()
        }
        #[cfg(not(target_arch = "wasm32"))]
        ResolvedIcon::DynamicSvg { bytes, .. } => View::new()
            .svg_image(white_filled_svg(bytes), true)
            .with_style(|s| s.width(size).height(size).background(color)),
    }
}

/// Renders an icon by reference name using `registry`, falling back to a single
/// Unicode glyph if the name is not in any registered set.
pub fn render_icon_by_name(registry: &IconRegistry, name: &str, size: f32, color: Color) -> View {
    if let Some(resolved) = registry.resolve(name) {
        return render_resolved_icon(&resolved, size, color);
    }
    let ch = name.chars().next().unwrap_or('?');
    icon(IconSource::glyph(ch)).size(size).color(color).build()
}

/// Reads the intrinsic `(width, height)` in pixels from an image file on disk.
#[cfg(not(target_arch = "wasm32"))]
pub fn image_dimensions_from_file(path: &Path) -> Option<(u32, u32)> {
    let raw = std::fs::read(path).ok()?;
    let kind = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        || is_svg_bytes(&raw)
    {
        ImageKind::Svg
    } else {
        ImageKind::Raster
    };
    parse_image_dimensions(&raw, kind)
}

/// Computes initial widget dimensions from an image's intrinsic pixel size,
/// keeping exact dimensions when within `max_extent` and scaling proportionally
/// (preserving aspect ratio) when larger.
pub fn image_initial_dimensions(
    dimensions: Option<(u32, u32)>,
    max_extent: (f32, f32),
) -> (f32, f32) {
    let Some((iw, ih)) = dimensions.filter(|&(w, h)| w > 0 && h > 0) else {
        return (160.0, 110.0);
    };
    let (w, h) = (iw as f32, ih as f32);
    let max_w = max_extent.0.max(1.0);
    let max_h = max_extent.1.max(1.0);
    if w <= max_w && h <= max_h {
        (w, h)
    } else {
        let scale = (max_w / w).min(max_h / h);
        ((w * scale).round().max(1.0), (h * scale).round().max(1.0))
    }
}

/// Parses intrinsic `(width, height)` pixel dimensions from common raster formats
/// (PNG, JPEG, GIF, WebP, BMP, ICO) and SVG `viewBox` / `width`+`height` headers.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_image_dimensions(bytes: &[u8], kind: ImageKind) -> Option<(u32, u32)> {
    match kind {
        ImageKind::Svg => parse_svg_dimensions(bytes),
        ImageKind::Raster => parse_png_dimensions(bytes)
            .or_else(|| parse_gif_dimensions(bytes))
            .or_else(|| parse_webp_dimensions(bytes))
            .or_else(|| parse_jpeg_dimensions(bytes))
            .or_else(|| parse_bmp_dimensions(bytes))
            .or_else(|| parse_ico_dimensions(bytes)),
    }
}

/// Parses `(width, height)` from a PNG header (`\x89PNG` signature + `IHDR` chunk).
/// Returns `None` if `bytes` does not start with a valid PNG header.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_gif_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 10 || (&bytes[..6] != b"GIF87a" && &bytes[..6] != b"GIF89a") {
        return None;
    }
    let w = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let h = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_bmp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 26 || &bytes[..2] != b"BM" {
        return None;
    }
    let w = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]).unsigned_abs();
    let h = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]).unsigned_abs();
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_ico_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 22 || &bytes[..4] != b"\x00\x00\x01\x00" {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    let mut best: Option<(u32, u32)> = None;
    for idx in 0..count {
        let base = 6 + idx * 16;
        if base + 2 > bytes.len() {
            break;
        }
        let w = if bytes[base] == 0 {
            256
        } else {
            u32::from(bytes[base])
        };
        let h = if bytes[base + 1] == 0 {
            256
        } else {
            u32::from(bytes[base + 1])
        };
        if best.is_none_or(|(bw, bh)| w * h > bw * bh) {
            best = Some((w, h));
        }
    }
    best
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_webp_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    match &bytes[12..16] {
        b"VP8X" => {
            let w = 1
                + (u32::from(bytes[24])
                    | (u32::from(bytes[25]) << 8)
                    | (u32::from(bytes[26]) << 16));
            let h = 1
                + (u32::from(bytes[27])
                    | (u32::from(bytes[28]) << 8)
                    | (u32::from(bytes[29]) << 16));
            Some((w, h))
        }
        b"VP8 " => {
            if bytes.len() < 30 || &bytes[23..26] != b"\x9d\x01\x2a" {
                return None;
            }
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            (w > 0 && h > 0).then_some((w, h))
        }
        b"VP8L" => {
            if bytes.len() < 25 || bytes[20] != 0x2F {
                return None;
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3FFF) + 1;
            let h = ((bits >> 14) & 0x3FFF) + 1;
            Some((w, h))
        }
        _ => None,
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        // Standalone markers without length payloads.
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 && i + 7 <= bytes.len() {
            let h = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let w = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            if w > 0 && h > 0 {
                return Some((w, h));
            }
        }
        i += seg_len;
    }
    None
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_svg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let lower = text.to_ascii_lowercase();
    let svg_start = lower.find("<svg")?;
    let svg_end = lower[svg_start..].find('>')? + svg_start;
    let tag = &text[svg_start..=svg_end];

    let width = extract_svg_attr(tag, "width").and_then(parse_svg_number);
    let height = extract_svg_attr(tag, "height").and_then(parse_svg_number);
    if let (Some(w), Some(h)) = (width, height)
        && w > 0.0
        && h > 0.0
    {
        return Some((w.round().max(1.0) as u32, h.round().max(1.0) as u32));
    }

    if let Some(vb) = extract_svg_attr(tag, "viewBox").or_else(|| extract_svg_attr(tag, "viewbox"))
    {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            return Some((
                nums[2].round().max(1.0) as u32,
                nums[3].round().max(1.0) as u32,
            ));
        }
    }
    None
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn extract_svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{name}=").to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let pos = search_from + rel;
        let boundary_ok = pos == 0
            || tag.as_bytes()[pos - 1].is_ascii_whitespace()
            || tag.as_bytes()[pos - 1] == b'<';
        let after = pos + needle.len();
        if boundary_ok && after < tag.len() {
            let quote = tag.as_bytes()[after];
            if quote == b'"' || quote == b'\'' {
                let start = after + 1;
                if let Some(end_rel) = tag[start..].find(quote as char) {
                    return Some(&tag[start..start + end_rel]);
                }
            }
        }
        search_from = after;
    }
    None
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_svg_number(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.ends_with('%') {
        return None;
    }
    let num = trimmed.trim_end_matches("px").trim();
    num.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0)
}

/// How [`render_image_view`] sizes its returned `View` on each axis.
#[derive(Debug, Clone, Copy)]
pub struct ImageBoxSizing {
    pub width: lumina::Dimension,
    pub height: lumina::Dimension,
}

impl ImageBoxSizing {
    /// Fixed pixel box (thumbnails in Inspector and Asset Sidebar).
    pub fn fixed(width: f32, height: f32) -> Self {
        Self {
            width: lumina::Dimension::Px(width),
            height: lumina::Dimension::Px(height),
        }
    }

    /// Sizing for a canvas `Widget::Image` rendered inside its outer selection
    /// wrapper (which carries `style.width`, `style.height`, and `flex_grow`).
    ///
    /// Axes controlled by the wrapper fill `100%` so resizing the widget in the
    /// Inspector immediately resizes the image and re-applies `ImageFit`.
    pub fn for_canvas_node(
        style: &crate::description::NodeStyle,
        status: &ImageAssetStatus,
    ) -> Self {
        let dims = match status {
            ImageAssetStatus::Loaded(loaded) => loaded.dimensions,
            _ => None,
        };
        let (nat_w, nat_h) = image_initial_dimensions(dims, (360.0, 360.0));
        let grows = style.flex_grow.is_some_and(|g| g > 0.0);

        let width = if style.width.is_some() || grows {
            lumina::Dimension::Percent(100.0)
        } else if let Some(lumina::Dimension::Px(h)) = style.height {
            lumina::Dimension::Px((h * nat_w / nat_h).round().max(1.0))
        } else {
            lumina::Dimension::Px(nat_w)
        };

        let height = if style.height.is_some() || grows {
            lumina::Dimension::Percent(100.0)
        } else if let Some(lumina::Dimension::Px(w)) = style.width {
            lumina::Dimension::Px((w * nat_h / nat_w).round().max(1.0))
        } else {
            lumina::Dimension::Px(nat_h)
        };

        Self { width, height }
    }

    /// Intrinsic fallback dimensions for Live Preview, where `apply_outer_layout_style`
    /// overwrites explicit `style.width` / `style.height` directly on the image view.
    pub fn for_preview_node(
        style: &crate::description::NodeStyle,
        status: &ImageAssetStatus,
    ) -> Self {
        let dims = match status {
            ImageAssetStatus::Loaded(loaded) => loaded.dimensions,
            _ => None,
        };
        let (nat_w, nat_h) = image_initial_dimensions(dims, (360.0, 360.0));
        let w = match (style.width, style.height) {
            (Some(w), _) => w,
            (None, Some(lumina::Dimension::Px(h))) => {
                lumina::Dimension::Px((h * nat_w / nat_h).round().max(1.0))
            }
            (None, _) => lumina::Dimension::Px(nat_w),
        };
        let h = match (style.width, style.height) {
            (_, Some(h)) => h,
            (Some(lumina::Dimension::Px(w)), None) => {
                lumina::Dimension::Px((w * nat_h / nat_w).round().max(1.0))
            }
            (_, None) => lumina::Dimension::Px(nat_h),
        };
        Self {
            width: w,
            height: h,
        }
    }
}

/// Renders a `Widget::Image` (or thumbnail preview) from its [`ImageAssetStatus`].
#[allow(clippy::too_many_arguments)]
pub fn render_image_view(
    status: &ImageAssetStatus,
    source: &str,
    alt: &str,
    fit: Option<ImageFit>,
    tint: Option<&ColorValue>,
    corner_radius: Option<f32>,
    playback: ImagePlayback,
    sizing: ImageBoxSizing,
    theme: &dyn Theme,
) -> View {
    render_image_view_with_tokens(
        status,
        source,
        alt,
        fit,
        tint,
        corner_radius,
        playback,
        sizing,
        theme,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_image_view_with_tokens(
    status: &ImageAssetStatus,
    source: &str,
    alt: &str,
    fit: Option<ImageFit>,
    tint: Option<&ColorValue>,
    corner_radius: Option<f32>,
    playback: ImagePlayback,
    sizing: ImageBoxSizing,
    theme: &dyn Theme,
    tokens: Option<&crate::tokens::ResolvedTokens>,
) -> View {
    let tc = theme.colors();
    let radius = corner_radius.map(Radius::Px).unwrap_or(Radius::Px(4.0));
    let resolved_tint = tint.and_then(|cv| match tokens {
        Some(t) => cv.resolve(t),
        None => cv.to_color(),
    });
    let lumina_fit = to_lumina_fit(fit);

    let apply_sizing = move |mut s: Style| -> Style {
        s.width = sizing.width;
        s.height = sizing.height;
        s.min_width = lumina::Dimension::Px(0.0);
        s.min_height = lumina::Dimension::Px(0.0);
        s
    };

    match status {
        ImageAssetStatus::Loaded(loaded) => {
            let mut view = match loaded.kind {
                ImageKind::Raster => {
                    let mut img = image_bytes(loaded.bytes.clone())
                        .fit(lumina_fit)
                        .corner_radius(radius)
                        .playing(playback.playing);
                    if let Some(mode) = playback.loop_mode {
                        img = img.loop_mode(to_lumina_loop_mode(mode));
                    }
                    if !alt.is_empty() {
                        img = img.alt(alt);
                    }
                    img.build().with_style(apply_sizing)
                }
                ImageKind::Svg => {
                    let mut v = View::new()
                        .svg_image(loaded.bytes.clone(), false)
                        .image_fit(lumina_fit)
                        .role(Role::Image)
                        .with_style(|s| apply_sizing(s).corner_radius(radius));
                    if !alt.is_empty() {
                        v = v.label(alt);
                    }
                    v
                }
            };
            if let Some(tint_color) = resolved_tint {
                view = view
                    .with_style(|s| s.filter(Filter::ColorMatrix(tint_color_matrix(tint_color))));
            }
            view
        }
        ImageAssetStatus::Missing { .. } => {
            let caption = if !source.is_empty() {
                source
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(source)
                    .to_string()
            } else {
                "Missing image".to_string()
            };
            let tint = lumina_ui::theme::tinted_surface(tc.error, tc.surface, 0.08, 0.6);
            View::new()
                .style(
                    apply_sizing(Style::new())
                        .background(tint.background)
                        .border(1.0, tint.border)
                        .corner_radius(radius)
                        .column()
                        .justify(JustifyContent::Center)
                        .align(AlignItems::Center)
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .overflow(Overflow::Hidden),
                )
                .children(vec![
                    icon(IconSource::Svg(ui_icons::WARNING_SVG))
                        .size(18.0)
                        .color(tint.ink)
                        .build(),
                    label(format!("Missing: {caption}"))
                        .typography(theme.text_style(TextTier::Caption))
                        .color(tint.ink)
                        .build(),
                ])
        }
        ImageAssetStatus::Empty => {
            let caption = if alt.is_empty() { "Image" } else { alt };
            View::new()
                .style(
                    apply_sizing(Style::new())
                        .background(tc.surface)
                        .border(1.0, tc.border)
                        .corner_radius(radius)
                        .column()
                        .justify(JustifyContent::Center)
                        .align(AlignItems::Center)
                        .gap(Space::Xs)
                        .padding(Space::Sm)
                        .overflow(Overflow::Hidden),
                )
                .children(vec![
                    icon(IconSource::Svg(ui_icons::DOCUMENT_SVG))
                        .size(18.0)
                        .color(tc.text_secondary)
                        .build(),
                    label(caption)
                        .typography(theme.text_style(TextTier::Caption))
                        .color(tc.text_secondary)
                        .build(),
                ])
        }
    }
}

/// Renders a compact leading-icon + text row (used when a `Button` or `TreeView`
/// row carries a runtime user-directory SVG icon that cannot be passed through
/// `&'static [u8]` `IconSource`).
#[cfg(not(target_arch = "wasm32"))]
pub fn render_button_with_dynamic_icon(
    text: &str,
    resolved: &ResolvedIcon,
    text_color: Color,
    font_size: f32,
) -> View {
    hstack(vec![
        render_resolved_icon(resolved, font_size, text_color)
            .with_style(|s| s.pointer_events(false)),
        label(text)
            .font_size(font_size)
            .color(text_color)
            .build()
            .with_style(|s| s.pointer_events(false)),
    ])
    .gap(Space::Xs)
    .build()
}

/// Renders a clean full-width thumbnail preview + metadata strip for Inspector
/// and Re-link modal.
#[allow(clippy::too_many_arguments)]
pub fn render_image_thumbnail(
    status: &ImageAssetStatus,
    source: &str,
    fit: Option<ImageFit>,
    tint: Option<&ColorValue>,
    corner_radius: Option<f32>,
    playback: ImagePlayback,
    height: f32,
    theme: &dyn Theme,
) -> View {
    let tc = theme.colors();
    let preview = render_image_view(
        status,
        source,
        "",
        fit,
        tint,
        corner_radius,
        playback,
        ImageBoxSizing {
            width: lumina::Dimension::Percent(100.0),
            height: lumina::Dimension::Px(height),
        },
        theme,
    );
    let preview = if matches!(status, ImageAssetStatus::Loaded(_)) {
        View::new()
            .style(
                Style::new()
                    .width_percent(100.0)
                    .padding(Space::Xs)
                    .background(tc.surface)
                    .border(1.0, tc.border)
                    .corner_radius(Radius::Md)
                    .justify(JustifyContent::Center)
                    .align(AlignItems::Center),
            )
            .child(preview)
    } else {
        preview
    };
    let meta_text = match status {
        ImageAssetStatus::Loaded(loaded) => {
            let kind_label = if loaded.is_animated {
                "Animated"
            } else {
                loaded.kind.label()
            };
            match loaded.dimensions {
                Some((w, h)) => format!(
                    "{kind_label} \u{00b7} {w}\u{00d7}{h} \u{00b7} {}",
                    format_bytes(loaded.byte_len)
                ),
                None => format!("{kind_label} \u{00b7} {}", format_bytes(loaded.byte_len)),
            }
        }
        ImageAssetStatus::Missing { reason } => reason.clone(),
        ImageAssetStatus::Empty => "No image selected — drop a file or browse".to_string(),
    };
    let meta_color = match status {
        ImageAssetStatus::Missing { .. } => tc.error,
        _ => tc.text_secondary,
    };
    vstack(vec![
        preview,
        label(&meta_text)
            .typography(theme.text_style(TextTier::Caption))
            .color(meta_color)
            .build(),
    ])
    .gap(Space::Xs)
    .build()
    .fill_width()
}

/// Applies `style.texture_mask` to `view` when a raster mask asset resolves.
///
/// Non-raster (SVG) and missing mask sources leave `view` unmodified; the
/// Inspector and Asset Sidebar surface inline diagnostics for those states.
pub fn apply_node_texture_mask(
    view: View,
    style: &crate::description::NodeStyle,
    assets: &std::cell::RefCell<AssetStore>,
    #[cfg(not(target_arch = "wasm32"))] project_dir: Option<&Path>,
) -> View {
    let Some(mask) = style.texture_mask.as_ref() else {
        return view;
    };
    let trimmed = mask.source.trim();
    if trimmed.is_empty() {
        return view;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let status = assets.borrow_mut().load_image(trimmed, project_dir);
    #[cfg(target_arch = "wasm32")]
    let status = assets.borrow_mut().load_image(trimmed);
    if let ImageAssetStatus::Loaded(loaded) = status
        && loaded.kind == ImageKind::Raster
    {
        view.texture_mask_image_config(loaded.bytes, mask.to_lumina_config())
    } else {
        view
    }
}

// =============================================================================
// Project Asset Scanner & Mutations
// =============================================================================

/// One widget slot referencing an image or icon asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetUsage {
    pub screen_idx: usize,
    pub screen_name: String,
    pub node_id: String,
    pub node_label: String,
    pub widget_type: &'static str,
    pub slot: String,
}

/// Health of an image asset reference in the project.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub enum ImageAssetHealth {
    Ok {
        kind: ImageKind,
        byte_len: usize,
        is_animated: bool,
    },
    Missing {
        reason: String,
    },
}

/// One deduplicated image asset referenced by one or more widgets in a project.
#[derive(Debug, Clone)]
pub struct ImageAssetEntry {
    pub source: String,
    pub usages: Vec<AssetUsage>,
    pub health: ImageAssetHealth,
}

/// One deduplicated icon asset referenced by one or more widgets in a project.
#[derive(Debug, Clone)]
pub struct IconAssetEntry {
    pub name: String,
    pub usages: Vec<AssetUsage>,
    /// Set name if resolved (`"Lucide"`, `"Material"`, or custom folder name),
    /// or `None` if unresolved (falls back to glyph).
    pub resolved_set: Option<String>,
}

/// Full inventory of images and icons referenced across a [`Project`].
#[derive(Debug, Clone, Default)]
pub struct ProjectAssetsReport {
    pub images: Vec<ImageAssetEntry>,
    pub icons: Vec<IconAssetEntry>,
}

impl ProjectAssetsReport {
    /// Number of broken image references (missing files on disk).
    pub fn broken_image_count(&self) -> usize {
        self.images
            .iter()
            .filter(|img| matches!(img.health, ImageAssetHealth::Missing { .. }))
            .count()
    }

    /// Number of unresolved icon references (not found in any registered icon set).
    pub fn unresolved_icon_count(&self) -> usize {
        self.icons
            .iter()
            .filter(|i| i.resolved_set.is_none())
            .count()
    }

    /// Returns all broken image entries.
    pub fn broken_images(&self) -> Vec<&ImageAssetEntry> {
        self.images
            .iter()
            .filter(|img| matches!(img.health, ImageAssetHealth::Missing { .. }))
            .collect()
    }
}

/// Scans every screen (and state variant) in `project` to build a deduplicated
/// inventory of all referenced images and icons with health status.
#[cfg(not(target_arch = "wasm32"))]
pub fn scan_project_assets(
    project: &Project,
    store: &mut AssetStore,
    project_dir: Option<&Path>,
) -> ProjectAssetsReport {
    store.sync_project(project, project_dir);
    let mut image_map: BTreeMap<String, Vec<AssetUsage>> = BTreeMap::new();
    let mut icon_map: BTreeMap<String, Vec<AssetUsage>> = BTreeMap::new();

    for (screen_idx, screen) in project.screens.iter().enumerate() {
        collect_node_assets(
            &screen.root,
            screen_idx,
            &screen.name,
            &mut image_map,
            &mut icon_map,
        );
    }

    let images = image_map
        .into_iter()
        .map(|(source, usages)| {
            let health = match store.load_image(&source, project_dir) {
                ImageAssetStatus::Loaded(loaded) => ImageAssetHealth::Ok {
                    kind: loaded.kind,
                    byte_len: loaded.byte_len,
                    is_animated: loaded.is_animated,
                },
                ImageAssetStatus::Missing { reason } => ImageAssetHealth::Missing { reason },
                ImageAssetStatus::Empty => ImageAssetHealth::Missing {
                    reason: "Empty image path".to_string(),
                },
            };
            ImageAssetEntry {
                source,
                usages,
                health,
            }
        })
        .collect();

    let icons = icon_map
        .into_iter()
        .map(|(name, usages)| {
            let resolved_set = store
                .icons
                .resolve(&name)
                .map(|r| r.set_label().to_string());
            IconAssetEntry {
                name,
                usages,
                resolved_set,
            }
        })
        .collect();

    ProjectAssetsReport { images, icons }
}

/// Web (`wasm32`) variant of [`scan_project_assets`].
#[cfg(target_arch = "wasm32")]
pub fn scan_project_assets(project: &Project, store: &mut AssetStore) -> ProjectAssetsReport {
    let mut image_map: BTreeMap<String, Vec<AssetUsage>> = BTreeMap::new();
    let mut icon_map: BTreeMap<String, Vec<AssetUsage>> = BTreeMap::new();

    for (screen_idx, screen) in project.screens.iter().enumerate() {
        collect_node_assets(
            &screen.root,
            screen_idx,
            &screen.name,
            &mut image_map,
            &mut icon_map,
        );
    }

    let images = image_map
        .into_iter()
        .map(|(source, usages)| ImageAssetEntry {
            source,
            usages,
            health: ImageAssetHealth::Missing {
                reason: "Local files require desktop".to_string(),
            },
        })
        .collect();

    let icons = icon_map
        .into_iter()
        .map(|(name, usages)| {
            let resolved_set = store
                .icons
                .resolve(&name)
                .map(|r| r.set_label().to_string());
            IconAssetEntry {
                name,
                usages,
                resolved_set,
            }
        })
        .collect();

    ProjectAssetsReport { images, icons }
}

fn collect_node_assets(
    node: &WidgetNode,
    screen_idx: usize,
    screen_name: &str,
    images: &mut BTreeMap<String, Vec<AssetUsage>>,
    icons: &mut BTreeMap<String, Vec<AssetUsage>>,
) {
    let make_usage = |slot: String| AssetUsage {
        screen_idx,
        screen_name: screen_name.to_string(),
        node_id: node.id.0.clone(),
        node_label: node.display_name().to_string(),
        widget_type: node.widget.type_name(),
        slot,
    };

    match &node.widget {
        Widget::Image { source, .. } => {
            let trimmed = source.trim();
            if !trimmed.is_empty() {
                images
                    .entry(trimmed.to_string())
                    .or_default()
                    .push(make_usage("source".to_string()));
            }
        }
        Widget::Icon { name, .. } => {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                icons
                    .entry(trimmed.to_string())
                    .or_default()
                    .push(make_usage("icon".to_string()));
            }
        }
        Widget::IconButton { icon, .. } => {
            let trimmed = icon.trim();
            if !trimmed.is_empty() {
                icons
                    .entry(trimmed.to_string())
                    .or_default()
                    .push(make_usage("icon".to_string()));
            }
        }
        Widget::Button {
            icon: Some(icon_name),
            ..
        } => {
            let trimmed = icon_name.trim();
            if !trimmed.is_empty() {
                icons
                    .entry(trimmed.to_string())
                    .or_default()
                    .push(make_usage("icon".to_string()));
            }
        }
        Widget::Menu { items, item_icons } => {
            for (idx, icon_opt) in item_icons.iter().enumerate() {
                if let Some(icon_name) = icon_opt {
                    let trimmed = icon_name.trim();
                    if !trimmed.is_empty() {
                        let item_label = items.get(idx).map(String::as_str).unwrap_or("item");
                        icons
                            .entry(trimmed.to_string())
                            .or_default()
                            .push(make_usage(format!("item[{idx}] ({item_label})")));
                    }
                }
            }
        }
        Widget::TreeView { items, item_icons } => {
            for (idx, icon_opt) in item_icons.iter().enumerate() {
                if let Some(icon_name) = icon_opt {
                    let trimmed = icon_name.trim();
                    if !trimmed.is_empty() {
                        let item_label = items.get(idx).map(String::as_str).unwrap_or("node");
                        icons
                            .entry(trimmed.to_string())
                            .or_default()
                            .push(make_usage(format!("node[{idx}] ({item_label})")));
                    }
                }
            }
        }
        _ => {}
    }

    if let Some(mask) = &node.style.texture_mask {
        let trimmed = mask.source.trim();
        if !trimmed.is_empty() {
            images
                .entry(trimmed.to_string())
                .or_default()
                .push(make_usage("texture_mask".to_string()));
        }
    }
    for (class, ov) in &node.responsive {
        if let Some(mask) = &ov.style.texture_mask {
            let trimmed = mask.source.trim();
            if !trimmed.is_empty() {
                images
                    .entry(trimmed.to_string())
                    .or_default()
                    .push(make_usage(format!("texture_mask ({})", class.label())));
            }
        }
    }

    for child in &node.children {
        collect_node_assets(child, screen_idx, screen_name, images, icons);
    }
    for variant in node.states.values() {
        collect_node_assets(variant, screen_idx, screen_name, images, icons);
    }
}

/// Rewrites every image asset reference (`Widget::Image::source` and
/// `NodeStyle::texture_mask.source`, including responsive overrides) matching
/// `old_source` to `new_source` across all screens, components, and state
/// variants. Returns the count updated.
pub fn relink_image_source(project: &mut Project, old_source: &str, new_source: &str) -> usize {
    fn walk(node: &mut WidgetNode, old_source: &str, new_source: &str) -> usize {
        let mut count = 0;
        let old_trimmed = old_source.trim();
        if let Widget::Image { source, .. } = &mut node.widget
            && source.trim() == old_trimmed
        {
            *source = new_source.to_string();
            count += 1;
        }
        if let Some(mask) = &mut node.style.texture_mask
            && mask.source.trim() == old_trimmed
        {
            mask.source = new_source.to_string();
            count += 1;
        }
        for ov in node.responsive.values_mut() {
            if let Some(mask) = &mut ov.style.texture_mask
                && mask.source.trim() == old_trimmed
            {
                mask.source = new_source.to_string();
                count += 1;
            }
        }
        for child in &mut node.children {
            count += walk(child, old_source, new_source);
        }
        for variant in node.states.values_mut() {
            count += walk(variant, old_source, new_source);
        }
        count
    }

    let mut total = 0;
    for screen in &mut project.screens {
        total += walk(&mut screen.root, old_source, new_source);
    }
    for comp in &mut project.components {
        total += walk(&mut comp.root, old_source, new_source);
    }
    total
}

/// Returns `true` if `widget` has an icon slot that accepts a dropped icon.
pub fn widget_accepts_icon_slot(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Icon { .. }
            | Widget::IconButton { .. }
            | Widget::Button { .. }
            | Widget::Menu { .. }
            | Widget::TreeView { .. }
    )
}

/// Assigns `icon_name` to `widget`'s icon slot. Returns `true` if the widget
/// had a slot and was updated.
pub fn assign_icon_to_widget(widget: &mut Widget, icon_name: &str) -> bool {
    match widget {
        Widget::Icon { name, .. } => {
            *name = icon_name.to_string();
            true
        }
        Widget::IconButton { icon, .. } => {
            *icon = icon_name.to_string();
            true
        }
        Widget::Button { icon, .. } => {
            *icon = Some(icon_name.to_string());
            true
        }
        Widget::Menu { items, item_icons } | Widget::TreeView { items, item_icons } => {
            if items.is_empty() {
                return false;
            }
            if item_icons.len() < items.len() {
                item_icons.resize(items.len(), None);
            }
            // Assign to the first slot without an icon, or overwrite slot 0 if all filled.
            let target_idx = item_icons
                .iter()
                .position(|slot| slot.as_deref().is_none_or(|s| s.trim().is_empty()))
                .unwrap_or(0);
            item_icons[target_idx] = Some(icon_name.to_string());
            true
        }
        _ => false,
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::description::ButtonVariant;

    #[test]
    fn bundled_sets_are_valid_utf8_and_current_color() {
        assert_eq!(LUCIDE_ICONS.len(), 71);
        assert_eq!(MATERIAL_ICONS.len(), 40);
        for item in LUCIDE_ICONS.iter().chain(MATERIAL_ICONS.iter()) {
            let text = std::str::from_utf8(item.svg).expect("valid utf8 svg");
            assert!(
                text.contains("<svg"),
                "bundled icon {} missing <svg tag",
                item.name
            );
            assert!(
                text.contains("currentColor"),
                "bundled icon {} missing currentColor for template tinting",
                item.name
            );
        }
    }

    #[test]
    fn icon_registry_resolves_qualified_unqualified_and_underscores() {
        let reg = IconRegistry::new();
        let lucide_search = reg.resolve("lucide:search").expect("lucide search");
        assert_eq!(lucide_search.set_label(), "Lucide");

        let mat_home = reg.resolve("material:home").expect("material home");
        assert_eq!(mat_home.set_label(), "Material");

        // Underscores normalize to hyphens.
        let mat_play = reg.resolve("material:play_arrow").expect("material play");
        assert_eq!(mat_play.set_label(), "Material");

        // Bare name checks Lucide first, then Material.
        let bare_save = reg.resolve("save").expect("bare save");
        assert_eq!(bare_save.set_label(), "Lucide");
        let bare_cart = reg.resolve("shopping-cart").expect("bare cart");
        assert_eq!(bare_cart.set_label(), "Material");

        assert!(reg.resolve("nonexistent-icon-xyz").is_none());
    }

    #[test]
    fn icon_registry_search_filters_by_set_and_query() {
        let reg = IconRegistry::new();
        let all = reg.search("all", "");
        assert_eq!(all.len(), LUCIDE_ICONS.len() + MATERIAL_ICONS.len());

        let mat_only = reg.search("material", "home");
        assert_eq!(mat_only.len(), 1);
        assert_eq!(mat_only[0].reference, "material:home");

        let lucide_arrows = reg.search("lucide", "arrow");
        assert!(lucide_arrows.len() >= 4);
    }

    #[test]
    fn tint_color_matrix_white_and_zero_alpha_are_identity() {
        assert_eq!(tint_color_matrix(Color::WHITE), ColorMatrix::identity());
        assert_eq!(
            tint_color_matrix(Color::RED.with_alpha(0.0)),
            ColorMatrix::identity()
        );
        let half_red = tint_color_matrix(Color::RED.with_alpha(0.5));
        let out = half_red.apply([0.8, 0.6, 0.4, 1.0]);
        assert!((out[0] - 0.8).abs() < 1e-5);
        assert!((out[1] - 0.3).abs() < 1e-5);
        assert!((out[2] - 0.2).abs() < 1e-5);
        assert!((out[3] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn assign_icon_to_slots_covers_button_icon_menu_tree() {
        let mut btn = Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: None,
        };
        assert!(assign_icon_to_widget(&mut btn, "lucide:save"));
        assert!(matches!(
            btn,
            Widget::Button {
                icon: Some(ref s),
                ..
            } if s == "lucide:save"
        ));

        let mut menu = Widget::Menu {
            items: vec!["Copy".into(), "Paste".into()],
            item_icons: vec![],
        };
        assert!(assign_icon_to_widget(&mut menu, "lucide:copy"));
        assert!(assign_icon_to_widget(&mut menu, "lucide:paste"));
        if let Widget::Menu { item_icons, .. } = menu {
            assert_eq!(
                item_icons,
                vec![
                    Some("lucide:copy".to_string()),
                    Some("lucide:paste".to_string())
                ]
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scan_and_relink_assets_across_screens_and_states() {
        let tmp = std::env::temp_dir().join(format!(
            "lumina-builder-assets-test-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(tmp.join("assets")).unwrap();
        let svg_path = tmp.join("assets/logo.svg");
        std::fs::write(
            &svg_path,
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><rect width=\"16\" height=\"16\" fill=\"#fff\"/></svg>",
        )
        .unwrap();

        let mut project = Project::new("AssetTest");
        let img_ok = WidgetNode::new(Widget::Image {
            source: "assets/logo.svg".into(),
            fit: Some(ImageFit::Contain),
            alt: "Logo".into(),
            tint: None,
            corner_radius: Some(6.0),
            playing: true,
            loop_mode: None,
        });
        let img_missing = WidgetNode::new(Widget::Image {
            source: "assets/missing.png".into(),
            fit: None,
            alt: "Missing".into(),
            tint: None,
            corner_radius: None,
            playing: true,
            loop_mode: None,
        });
        let btn = WidgetNode::new(Widget::Button {
            text: "Save".into(),
            variant: ButtonVariant::Primary,
            icon: Some("lucide:save".into()),
        });
        project.screens[0]
            .root
            .children
            .extend([img_ok, img_missing, btn]);

        let mut store = AssetStore::new();
        let report = scan_project_assets(&project, &mut store, Some(&tmp));
        assert_eq!(report.images.len(), 2);
        assert_eq!(report.broken_image_count(), 1);
        assert_eq!(report.icons.len(), 1);
        assert_eq!(report.icons[0].resolved_set.as_deref(), Some("Lucide"));

        let changed = relink_image_source(&mut project, "assets/missing.png", "assets/logo.svg");
        assert_eq!(changed, 1);

        let report2 = scan_project_assets(&project, &mut store, Some(&tmp));
        assert_eq!(report2.images.len(), 1);
        assert_eq!(report2.images[0].usages.len(), 2);
        assert_eq!(report2.broken_image_count(), 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn scan_and_relink_cover_node_style_texture_mask_and_responsive_overrides() {
        use crate::description::{ResponsiveOverride, ResponsiveSizeClass, TextureMaskStyle};

        let tmp = std::env::temp_dir().join(format!(
            "lumina-builder-mask-asset-test-{}",
            uuid::Uuid::new_v4()
        ));
        let assets_dir = tmp.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        std::fs::write(
            assets_dir.join("circle.png"),
            [
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
                0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
                0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
            ],
        )
        .unwrap();

        let mut project = Project::new("Mask Assets");
        let mut card = WidgetNode::new(Widget::Panel { glass: None });
        card.style.texture_mask = Some(TextureMaskStyle::new("assets/missing-mask.png"));
        let mut compact_ov = ResponsiveOverride::default();
        compact_ov.style.texture_mask = Some(TextureMaskStyle::new("assets/missing-mask.png"));
        card.responsive
            .insert(ResponsiveSizeClass::Compact, compact_ov);
        project.screens[0].root.children.push(card);

        let mut store = AssetStore::new();
        let report = scan_project_assets(&project, &mut store, Some(&tmp));
        assert_eq!(report.images.len(), 1);
        assert_eq!(report.images[0].usages.len(), 2);
        assert!(
            report.images[0]
                .usages
                .iter()
                .any(|u| u.slot == "texture_mask")
        );
        assert!(
            report.images[0]
                .usages
                .iter()
                .any(|u| u.slot == "texture_mask (Compact)")
        );
        assert_eq!(report.broken_image_count(), 1);

        let changed =
            relink_image_source(&mut project, "assets/missing-mask.png", "assets/circle.png");
        assert_eq!(changed, 2);

        let report2 = scan_project_assets(&project, &mut store, Some(&tmp));
        assert_eq!(report2.images.len(), 1);
        assert_eq!(report2.images[0].source, "assets/circle.png");
        assert_eq!(report2.broken_image_count(), 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn user_svg_directory_loads_and_resolves_icons() {
        let tmp = std::env::temp_dir().join(format!(
            "lumina-builder-icondir-test-{}",
            uuid::Uuid::new_v4()
        ));
        let custom_dir = tmp.join("my_icons");
        std::fs::create_dir_all(&custom_dir).unwrap();
        std::fs::write(
            custom_dir.join("rocket.svg"),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"currentColor\"><circle cx=\"12\" cy=\"12\" r=\"8\"/></svg>",
        )
        .unwrap();

        let mut reg = IconRegistry::new();
        reg.sync_user_dirs(&["my_icons".to_string()], Some(&tmp));
        let found = reg.resolve("custom:my_icons/rocket").expect("custom icon");
        assert_eq!(found.set_label(), "my_icons");
        assert!(reg.resolve("rocket").is_some());

        let search = reg.search("dir:0", "rock");
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].reference, "custom:my_icons/rocket");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn import_image_copies_external_file_and_deduplicates_identical_bytes() {
        let tmp = std::env::temp_dir().join(format!(
            "lumina-builder-import-test-{}",
            uuid::Uuid::new_v4()
        ));
        let proj = tmp.join("project");
        let external = tmp.join("external");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::create_dir_all(&external).unwrap();

        let src = external.join("banner.svg");
        std::fs::write(&src, b"<svg/>").unwrap();

        let rel1 = import_image_into_project(&src, Some(&proj)).unwrap();
        assert_eq!(rel1, "assets/banner.svg");
        // Re-importing identical file reuses the same asset without duplicating.
        let rel2 = import_image_into_project(&src, Some(&proj)).unwrap();
        assert_eq!(rel2, "assets/banner.svg");

        // Different bytes with the same filename gets a `-2` suffix.
        std::fs::write(&src, b"<svg><rect/></svg>").unwrap();
        let rel3 = import_image_into_project(&src, Some(&proj)).unwrap();
        assert_eq!(rel3, "assets/banner-2.svg");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_image_dimensions_handles_png_gif_bmp_webp_jpeg_and_svg() {
        // Minimal PNG header (320x180).
        let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR"[..]);
        png.extend_from_slice(&320u32.to_be_bytes());
        png.extend_from_slice(&180u32.to_be_bytes());
        assert_eq!(
            parse_image_dimensions(&png, ImageKind::Raster),
            Some((320, 180))
        );

        // Minimal GIF89a header (64x48).
        let mut gif = Vec::from(&b"GIF89a"[..]);
        gif.extend_from_slice(&64u16.to_le_bytes());
        gif.extend_from_slice(&48u16.to_le_bytes());
        assert_eq!(
            parse_image_dimensions(&gif, ImageKind::Raster),
            Some((64, 48))
        );

        // Minimal JPEG SOF0 (640x400).
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x01, 0x90, 0x02, 0x80, 0x01, 0x01, 0x11,
            0x00, 0xFF, 0xD9,
        ];
        assert_eq!(
            parse_image_dimensions(&jpeg, ImageKind::Raster),
            Some((640, 400))
        );

        // SVG with viewBox only and SVG with explicit px width/height.
        let svg_vb = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 240 120\"></svg>";
        assert_eq!(
            parse_image_dimensions(svg_vb, ImageKind::Svg),
            Some((240, 120))
        );
        let svg_wh = b"<svg width=\"96px\" height=\"48px\"></svg>";
        assert_eq!(
            parse_image_dimensions(svg_wh, ImageKind::Svg),
            Some((96, 48))
        );

        // Initial sizing keeps small images exact and scales oversized ones proportionally.
        assert_eq!(
            image_initial_dimensions(Some((240, 120)), (360.0, 360.0)),
            (240.0, 120.0)
        );
        assert_eq!(
            image_initial_dimensions(Some((1920, 1080)), (360.0, 360.0)),
            (360.0, 203.0)
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn load_image_detects_animated_gif_and_static_png() {
        // Minimal valid 2-frame 1x1 red/green animated GIF89a.
        const ANIMATED_GIF: &[u8] = &[
            b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 255, 0, 0x21,
            0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
            0x01, 0, 0, 0, 0x21, 0xF9, 0x04, 0, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2,
            0x44, 0x01, 0, 0x21, 0xF9, 0x04, 0, 5, 0, 0, 0, 0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2,
            0x4C, 0x01, 0, 0x3B,
        ];
        const STATIC_PNG: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];

        let tmp =
            std::env::temp_dir().join(format!("lumina_builder_anim_detect_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("spinner.gif"), ANIMATED_GIF).unwrap();
        std::fs::write(tmp.join("static.png"), STATIC_PNG).unwrap();

        let mut store = AssetStore::new();
        match store.load_image("spinner.gif", Some(&tmp)) {
            ImageAssetStatus::Loaded(img) => {
                assert!(img.is_animated, "2-frame GIF must report is_animated");
                assert_eq!(img.dimensions, Some((1, 1)));
            }
            other => panic!("expected Loaded GIF, got {other:?}"),
        }
        match store.load_image("static.png", Some(&tmp)) {
            ImageAssetStatus::Loaded(img) => {
                assert!(!img.is_animated, "static PNG must not report is_animated");
            }
            other => panic!("expected Loaded PNG, got {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
