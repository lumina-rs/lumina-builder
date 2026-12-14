#![allow(dead_code)] // Infrastructure for Phase 1.2+ — used by canvas, inspector, export.

//! Description Format — the serializable UI tree at the heart of every design.
//!
//! This module defines [`WidgetNode`], the tree structure that is the source
//! of truth for all designs in Lumina Builder. Every node is a widget with
//! type-specific properties, common style overrides, named event bindings,
//! and ordered children.
//!
//! The format supports lossless JSON round-tripping with schema versioning
//! for forward compatibility.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

pub use crate::materials::{MaterialDef, MaterialPreset, MaterialPresetCategory, MaterialRef};

// =============================================================================
// Node Identity
// =============================================================================

/// Unique identifier for a widget node, generated as a UUID v4.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeId(pub String);

impl NodeId {
    /// Generates a new unique node ID.
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }
}

// =============================================================================
// Color Values
// =============================================================================

/// A color value — either a hex string (`#RRGGBB` / `#RRGGBBAA`) or a
/// design token name (resolved in Phase 3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorValue(pub String);

impl ColorValue {
    /// Creates a hex color value (e.g., `"#FF5500"`).
    pub fn hex(hex: &str) -> Self {
        Self(hex.to_string())
    }

    /// Creates a design token reference (e.g., `"primary"`).
    pub fn token(name: &str) -> Self {
        Self(name.to_string())
    }

    /// Creates a hex color value from a `Color` (`#RRGGBB` when opaque,
    /// `#RRGGBBAA` when translucent, in sRGB).
    pub fn from_color(color: lumina::Color) -> Self {
        let [r, g, b, a] = color.to_rgba8();
        if a == 255 {
            Self(format!("#{r:02X}{g:02X}{b:02X}"))
        } else {
            Self(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
        }
    }

    /// Returns `true` if this is a hex color (starts with `#`).
    pub fn is_hex(&self) -> bool {
        self.0.starts_with('#')
    }

    /// Attempts to parse this value as an RGBA color.
    ///
    /// Returns `None` for token references (resolved at theme level)
    /// or malformed hex strings.
    pub fn to_color(&self) -> Option<lumina::Color> {
        // No `#`: a design token, resolved by the theme.
        let digits = self.0.strip_prefix('#')?;
        // `from_str_radix` alone would take a leading `+`.
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(lumina::Color::hex(value)),
            8 => {
                let alpha = (value & 0xFF) as f32 / 255.0;
                Some(lumina::Color::hex(value >> 8).with_alpha(alpha))
            }
            _ => None,
        }
    }
}

// =============================================================================
// Supporting Enums
// =============================================================================

/// Button visual variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Badge visual variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BadgeVariant {
    #[default]
    Default,
    Success,
    Warning,
    Error,
}

/// Toast / notification variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ToastVariant {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl ToastVariant {
    pub const ALL: &'static [ToastVariant] = &[
        ToastVariant::Info,
        ToastVariant::Success,
        ToastVariant::Warning,
        ToastVariant::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ToastVariant::Info => "Info",
            ToastVariant::Success => "Success",
            ToastVariant::Warning => "Warning",
            ToastVariant::Error => "Error",
        }
    }

    pub fn to_ui(self) -> lumina_ui::widgets::ToastVariant {
        match self {
            ToastVariant::Info => lumina_ui::widgets::ToastVariant::Info,
            ToastVariant::Success => lumina_ui::widgets::ToastVariant::Success,
            ToastVariant::Warning => lumina_ui::widgets::ToastVariant::Warning,
            ToastVariant::Error => lumina_ui::widgets::ToastVariant::Error,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            ToastVariant::Info => "ToastVariant::Info",
            ToastVariant::Success => "ToastVariant::Success",
            ToastVariant::Warning => "ToastVariant::Warning",
            ToastVariant::Error => "ToastVariant::Error",
        }
    }
}

// =============================================================================
// Cross-Cutting Reactions (§1.17, §1.18, §1.19)
// =============================================================================

pub fn default_toast_duration() -> f32 {
    3.0
}

/// Optional action button displayed on a toast notification (§1.17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToastActionConfig {
    /// Button label (e.g. `"Undo"`, `"Retry"`).
    pub label: String,
    /// Named event fired when the action button is clicked.
    pub event: String,
}

/// Project-level toast notification triggered when a named event fires (§1.17).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToastReaction {
    /// Notification message text.
    pub text: String,
    /// Visual variant (`Info`, `Success`, `Warning`, `Error`).
    #[serde(default)]
    pub variant: ToastVariant,
    /// Auto-dismiss duration in seconds (`0.0` = sticky / manual dismiss only).
    #[serde(default = "default_toast_duration")]
    pub duration_secs: f32,
    /// Optional action button that fires a follow-on named event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ToastActionConfig>,
}

impl ToastReaction {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            variant: ToastVariant::Info,
            duration_secs: default_toast_duration(),
            action: None,
        }
    }

    /// Returns `true` when the toast does not auto-dismiss.
    pub fn is_sticky(&self) -> bool {
        self.duration_secs <= 0.0
    }
}

/// Whether a confirmation guard gates the handler (`Confirm`) or acknowledges
/// after it runs (`Alert`) (§1.18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuardVariant {
    #[default]
    Confirm,
    Alert,
}

impl GuardVariant {
    pub const ALL: &'static [GuardVariant] = &[GuardVariant::Confirm, GuardVariant::Alert];

    pub fn label(self) -> &'static str {
        match self {
            GuardVariant::Confirm => "Confirm (Confirm / Cancel)",
            GuardVariant::Alert => "Alert (OK only)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            GuardVariant::Confirm => "Confirm",
            GuardVariant::Alert => "Alert",
        }
    }
}

/// Project-level confirmation or alert dialog keyed to a named event (§1.18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmationGuard {
    /// Dialog title (e.g. `"Delete Item"`).
    pub title: String,
    /// Dialog body message (e.g. `"This cannot be undone."`).
    pub message: String,
    /// `Confirm` gates the handler; `Alert` informs after the handler runs.
    #[serde(default)]
    pub variant: GuardVariant,
    /// Optional override for the confirm / OK button label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_label: Option<String>,
    /// Optional override for the cancel button label (`Confirm` variant only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_label: Option<String>,
    /// Styles the confirm button as destructive (`danger(true)`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub destructive: bool,
    /// Optional named event fired when the user clicks Cancel (`Confirm` only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_event: Option<String>,
}

impl ConfirmationGuard {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            variant: GuardVariant::Confirm,
            confirm_label: None,
            cancel_label: None,
            destructive: false,
            cancel_event: None,
        }
    }
}

/// Platform-aware modifier key stored in `.lumina` app shortcuts (§1.19).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutModifier {
    /// Primary platform modifier (`Cmd` on macOS, `Ctrl` on Windows/Linux).
    Cmd,
    Shift,
    Alt,
    /// Always physical `Ctrl`, even on macOS.
    Ctrl,
}

impl ShortcutModifier {
    pub fn to_lumina(self) -> lumina::Modifier {
        match self {
            ShortcutModifier::Cmd => lumina::Modifier::Primary,
            ShortcutModifier::Shift => lumina::Modifier::Shift,
            ShortcutModifier::Alt => lumina::Modifier::Alt,
            ShortcutModifier::Ctrl => lumina::Modifier::Ctrl,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            ShortcutModifier::Cmd => "Modifier::Primary",
            ShortcutModifier::Shift => "Modifier::Shift",
            ShortcutModifier::Alt => "Modifier::Alt",
            ShortcutModifier::Ctrl => "Modifier::Ctrl",
        }
    }
}

/// App-level keyboard shortcut bound to a named event (§1.19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardShortcut {
    /// Key name (e.g. `"s"`, `"Delete"`, `"ArrowUp"`, `"Escape"`).
    pub key: String,
    /// Modifier keys required alongside `key`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modifiers: Vec<ShortcutModifier>,
    /// Named event fired when the shortcut triggers.
    pub event: String,
}

impl KeyboardShortcut {
    pub fn new(
        key: impl Into<String>,
        modifiers: Vec<ShortcutModifier>,
        event: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            modifiers,
            event: event.into(),
        }
    }

    /// Constructs a serializable shortcut from a live key press.
    ///
    /// Maps the host platform's primary modifier (`meta` on macOS, `ctrl`
    /// elsewhere) to [`ShortcutModifier::Cmd`] so recorded shortcuts are
    /// cross-platform by default.
    pub fn from_key_and_modifiers(
        key: lumina::Key,
        mods: lumina::Modifiers,
        event: impl Into<String>,
    ) -> Self {
        let mac = cfg!(target_os = "macos");
        let mut modifiers = Vec::new();
        if (mac && mods.meta) || (!mac && mods.ctrl) {
            modifiers.push(ShortcutModifier::Cmd);
        }
        if mac && mods.ctrl {
            modifiers.push(ShortcutModifier::Ctrl);
        }
        if mods.alt {
            modifiers.push(ShortcutModifier::Alt);
        }
        if mods.shift {
            modifiers.push(ShortcutModifier::Shift);
        }
        Self {
            key: canonical_key_name(key).to_string(),
            modifiers,
            event: event.into(),
        }
    }

    /// Resolves this shortcut's key string to a `lumina::Key` and its Rust
    /// variant identifier (e.g. `("s")` → `(Key::S, "S")`).
    pub fn resolve_key(&self) -> Option<(lumina::Key, &'static str)> {
        parse_shortcut_key(&self.key)
    }

    /// Converts to a runtime `lumina::Shortcut` for matching and display.
    pub fn to_lumina_shortcut(&self) -> Option<lumina::Shortcut> {
        let (key, _) = self.resolve_key()?;
        let mods: Vec<lumina::Modifier> = self.modifiers.iter().map(|m| m.to_lumina()).collect();
        Some(match mods.len() {
            0 => lumina::Shortcut::key_only(key),
            1 => lumina::Shortcut::new(mods[0], key),
            _ => lumina::Shortcut::with_modifiers(mods, key),
        })
    }

    /// Platform-aware formatted shortcut string (e.g. `"⌘S"`, `"⇧⌘Z"`).
    pub fn display_string(&self) -> String {
        if let Some(sc) = self.to_lumina_shortcut() {
            return sc.display();
        }
        let mut parts: Vec<String> = self
            .modifiers
            .iter()
            .map(|m| m.to_lumina().display().to_string())
            .collect();
        parts.push(self.key.clone());
        parts.join("+")
    }

    /// Canonical `(sorted deduped modifiers, canonical key)` key for conflict detection.
    pub fn canonical_combo(&self) -> (Vec<ShortcutModifier>, String) {
        let mut mods = self.modifiers.clone();
        mods.sort();
        mods.dedup();
        let key = self
            .resolve_key()
            .map(|(k, _)| canonical_key_name(k).to_string())
            .unwrap_or_else(|| self.key.trim().to_lowercase());
        (mods, key)
    }

    /// Returns a warning reason if this shortcut conflicts with a standard
    /// OS-reserved shortcut (e.g. `Cmd+Q`, `Cmd+H`, `Cmd+Tab`).
    pub fn platform_conflict_warning(&self) -> Option<&'static str> {
        let (mods, key) = self.canonical_combo();
        if mods.as_slice() == [ShortcutModifier::Cmd] {
            match key.as_str() {
                "q" => return Some("Conflicts with OS Quit (Cmd+Q / Ctrl+Q)"),
                "h" => return Some("Conflicts with macOS Hide App (Cmd+H)"),
                "Tab" => return Some("Conflicts with OS App Switcher (Cmd+Tab)"),
                _ => {}
            }
        }
        if mods.as_slice() == [ShortcutModifier::Alt] && key == "F4" {
            return Some("Conflicts with Windows/Linux Close Window (Alt+F4)");
        }
        None
    }
}

/// Parses a `.lumina` shortcut key string into `(lumina::Key, variant_name)`.
pub fn parse_shortcut_key(raw: &str) -> Option<(lumina::Key, &'static str)> {
    use lumina::Key;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.len() == 1 {
        let b = trimmed.as_bytes()[0];
        return Some(match b.to_ascii_uppercase() {
            b'A' => (Key::A, "A"),
            b'B' => (Key::B, "B"),
            b'C' => (Key::C, "C"),
            b'D' => (Key::D, "D"),
            b'E' => (Key::E, "E"),
            b'F' => (Key::F, "F"),
            b'G' => (Key::G, "G"),
            b'H' => (Key::H, "H"),
            b'I' => (Key::I, "I"),
            b'J' => (Key::J, "J"),
            b'K' => (Key::K, "K"),
            b'L' => (Key::L, "L"),
            b'M' => (Key::M, "M"),
            b'N' => (Key::N, "N"),
            b'O' => (Key::O, "O"),
            b'P' => (Key::P, "P"),
            b'Q' => (Key::Q, "Q"),
            b'R' => (Key::R, "R"),
            b'S' => (Key::S, "S"),
            b'T' => (Key::T, "T"),
            b'U' => (Key::U, "U"),
            b'V' => (Key::V, "V"),
            b'W' => (Key::W, "W"),
            b'X' => (Key::X, "X"),
            b'Y' => (Key::Y, "Y"),
            b'Z' => (Key::Z, "Z"),
            b'0' => (Key::Num0, "Num0"),
            b'1' => (Key::Num1, "Num1"),
            b'2' => (Key::Num2, "Num2"),
            b'3' => (Key::Num3, "Num3"),
            b'4' => (Key::Num4, "Num4"),
            b'5' => (Key::Num5, "Num5"),
            b'6' => (Key::Num6, "Num6"),
            b'7' => (Key::Num7, "Num7"),
            b'8' => (Key::Num8, "Num8"),
            b'9' => (Key::Num9, "Num9"),
            b'+' => (Key::Plus, "Plus"),
            b'-' => (Key::Minus, "Minus"),
            b',' => (Key::Comma, "Comma"),
            b'.' => (Key::Period, "Period"),
            b'/' => (Key::Slash, "Slash"),
            b'\\' => (Key::Backslash, "Backslash"),
            b';' => (Key::Semicolon, "Semicolon"),
            b'\'' => (Key::Quote, "Quote"),
            b'`' => (Key::Backtick, "Backtick"),
            b'[' => (Key::BracketLeft, "BracketLeft"),
            b']' => (Key::BracketRight, "BracketRight"),
            b'=' => (Key::Equal, "Equal"),
            b' ' => (Key::Space, "Space"),
            _ => return None,
        });
    }
    Some(match trimmed.to_ascii_lowercase().as_str() {
        "num0" | "digit0" => (Key::Num0, "Num0"),
        "num1" | "digit1" => (Key::Num1, "Num1"),
        "num2" | "digit2" => (Key::Num2, "Num2"),
        "num3" | "digit3" => (Key::Num3, "Num3"),
        "num4" | "digit4" => (Key::Num4, "Num4"),
        "num5" | "digit5" => (Key::Num5, "Num5"),
        "num6" | "digit6" => (Key::Num6, "Num6"),
        "num7" | "digit7" => (Key::Num7, "Num7"),
        "num8" | "digit8" => (Key::Num8, "Num8"),
        "num9" | "digit9" => (Key::Num9, "Num9"),
        "f1" => (Key::F1, "F1"),
        "f2" => (Key::F2, "F2"),
        "f3" => (Key::F3, "F3"),
        "f4" => (Key::F4, "F4"),
        "f5" => (Key::F5, "F5"),
        "f6" => (Key::F6, "F6"),
        "f7" => (Key::F7, "F7"),
        "f8" => (Key::F8, "F8"),
        "f9" => (Key::F9, "F9"),
        "f10" => (Key::F10, "F10"),
        "f11" => (Key::F11, "F11"),
        "f12" => (Key::F12, "F12"),
        "escape" | "esc" => (Key::Escape, "Escape"),
        "tab" => (Key::Tab, "Tab"),
        "space" | "spacebar" => (Key::Space, "Space"),
        "enter" | "return" => (Key::Enter, "Enter"),
        "backspace" => (Key::Backspace, "Backspace"),
        "delete" | "del" => (Key::Delete, "Delete"),
        "up" | "arrowup" => (Key::Up, "Up"),
        "down" | "arrowdown" => (Key::Down, "Down"),
        "left" | "arrowleft" => (Key::Left, "Left"),
        "right" | "arrowright" => (Key::Right, "Right"),
        "home" => (Key::Home, "Home"),
        "end" => (Key::End, "End"),
        "pageup" => (Key::PageUp, "PageUp"),
        "pagedown" => (Key::PageDown, "PageDown"),
        "plus" => (Key::Plus, "Plus"),
        "minus" => (Key::Minus, "Minus"),
        "comma" => (Key::Comma, "Comma"),
        "period" => (Key::Period, "Period"),
        "slash" => (Key::Slash, "Slash"),
        "backslash" => (Key::Backslash, "Backslash"),
        "semicolon" => (Key::Semicolon, "Semicolon"),
        "quote" => (Key::Quote, "Quote"),
        "backtick" | "backquote" => (Key::Backtick, "Backtick"),
        "bracketleft" => (Key::BracketLeft, "BracketLeft"),
        "bracketright" => (Key::BracketRight, "BracketRight"),
        "equal" | "equals" => (Key::Equal, "Equal"),
        _ => return None,
    })
}

/// Canonical description string for a `lumina::Key` (saved into `.lumina` files).
pub fn canonical_key_name(key: lumina::Key) -> &'static str {
    use lumina::Key;
    match key {
        Key::A => "a",
        Key::B => "b",
        Key::C => "c",
        Key::D => "d",
        Key::E => "e",
        Key::F => "f",
        Key::G => "g",
        Key::H => "h",
        Key::I => "i",
        Key::J => "j",
        Key::K => "k",
        Key::L => "l",
        Key::M => "m",
        Key::N => "n",
        Key::O => "o",
        Key::P => "p",
        Key::Q => "q",
        Key::R => "r",
        Key::S => "s",
        Key::T => "t",
        Key::U => "u",
        Key::V => "v",
        Key::W => "w",
        Key::X => "x",
        Key::Y => "y",
        Key::Z => "z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Space => "Space",
        Key::Enter => "Enter",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Plus => "+",
        Key::Minus => "-",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::BracketLeft => "[",
        Key::BracketRight => "]",
        Key::Equal => "=",
    }
}

/// Severity of a reaction / shortcut design lint finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReactionLintSeverity {
    Error,
    Warning,
    Info,
}

/// A single design lint finding across toast reactions, confirmation guards,
/// and keyboard shortcuts (§1.17–§1.19).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionLint {
    pub severity: ReactionLintSeverity,
    pub event: String,
    pub message: String,
}

/// Returns `true` when an event name suggests a destructive action (delete,
/// remove, clear, reset, destroy, purge).
pub fn is_destructive_event_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["delete", "remove", "clear", "reset", "destroy", "purge"]
        .iter()
        .any(|kw| lower.contains(kw))
}

/// Image object-fit mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ImageFit {
    #[default]
    Contain,
    Cover,
    Fill,
    ScaleDown,
}

/// Font weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FontWeight {
    #[default]
    Normal,
    Bold,
}

/// A role in the app theme's type ramp; the text takes that tier's size,
/// weight, leading, and tracking. Mirrors `lumina_ui::theme::TextTier` so
/// a design file names the role rather than a size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextTier {
    Display,
    Title,
    Subtitle,
    Heading,
    Subheading,
    Body,
    Control,
    Callout,
    Caption,
    Footnote,
}

impl TextTier {
    /// Every tier, largest first — the order the inspector lists them.
    pub const ALL: &'static [TextTier] = &[
        TextTier::Display,
        TextTier::Title,
        TextTier::Subtitle,
        TextTier::Heading,
        TextTier::Subheading,
        TextTier::Body,
        TextTier::Control,
        TextTier::Callout,
        TextTier::Caption,
        TextTier::Footnote,
    ];

    /// The tier's display name.
    pub fn label(self) -> &'static str {
        match self {
            TextTier::Display => "Display",
            TextTier::Title => "Title",
            TextTier::Subtitle => "Subtitle",
            TextTier::Heading => "Heading",
            TextTier::Subheading => "Subheading",
            TextTier::Body => "Body",
            TextTier::Control => "Control",
            TextTier::Callout => "Callout",
            TextTier::Caption => "Caption",
            TextTier::Footnote => "Footnote",
        }
    }
}

impl From<TextTier> for lumina_ui::theme::TextTier {
    fn from(tier: TextTier) -> Self {
        match tier {
            TextTier::Display => Self::Display,
            TextTier::Title => Self::Title,
            TextTier::Subtitle => Self::Subtitle,
            TextTier::Heading => Self::Heading,
            TextTier::Subheading => Self::Subheading,
            TextTier::Body => Self::Body,
            TextTier::Control => Self::Control,
            TextTier::Callout => Self::Callout,
            TextTier::Caption => Self::Caption,
            TextTier::Footnote => Self::Footnote,
        }
    }
}

// AlignItems and JustifyContent are re-exported from lumina (with serde
// derives behind the "serde" feature gate).
pub use lumina::{AlignItems, JustifyContent};

// =============================================================================
// Event Actions
// =============================================================================

/// How a [`NavigateTo`](EventAction::NavigateTo) action affects the navigation
/// back history, named by its effect on the stack rather than the mechanism.
///
/// Each mode lowers directly to one `lumina_ui::NavPath` operation in the
/// exported app (see `docs/implementation_plans/IMPLEMENTATION_PLAN.md` §1.5):
///
/// | Mode | Back-history effect | Exported `NavPath` call |
/// |------|---------------------|-------------------------|
/// | [`Push`](NavMode::Push) | Adds an entry; the target gains a Back path | `push` |
/// | [`Replace`](NavMode::Replace) | Swaps the current page; depth unchanged | `replace_top` |
/// | [`Reset`](NavMode::Reset) | Clears history; the target becomes the only screen | `set_root` |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavMode {
    /// Adds the target to the back history (default). The target gains a Back
    /// path and the source stays reachable by going back.
    #[default]
    Push,
    /// Swaps the current page in place. History depth is unchanged, so the
    /// replaced page is *not* reachable by going back.
    Replace,
    /// Clears the back history so the target becomes the only screen — used for
    /// tab/section switches and post-logout resets.
    Reset,
}

impl NavMode {
    /// Whether this is the default [`Push`](NavMode::Push) mode.
    ///
    /// Drives `skip_serializing_if` on the [`NavigateTo`](EventAction::NavigateTo)
    /// `mode` field so v2 project files stay byte-stable across this addition.
    pub fn is_push(&self) -> bool {
        matches!(self, NavMode::Push)
    }
}

/// Visual animation style between screens on navigation.
///
/// Maps 1:1 to `lumina_ui::NavTransition` in both live preview and exported
/// Rust code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavTransitionKind {
    /// Incoming slides in from the trailing edge; outgoing parallaxes out (default).
    #[default]
    SlidePush,
    /// Cross-fade between screens.
    Fade,
    /// Instant swap with no animation.
    None,
}

impl NavTransitionKind {
    /// All selectable transition styles in UI order.
    pub const ALL: &'static [Self] = &[Self::SlidePush, Self::Fade, Self::None];

    /// Whether this is the default [`SlidePush`](Self::SlidePush) transition.
    pub fn is_default(&self) -> bool {
        matches!(self, Self::SlidePush)
    }

    /// Descriptive label for dropdowns.
    pub fn label(self) -> &'static str {
        match self {
            Self::SlidePush => "Slide",
            Self::Fade => "Fade",
            Self::None => "None (instant)",
        }
    }

    /// Concise label for pills and summary badges.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::SlidePush => "Slide",
            Self::Fade => "Fade",
            Self::None => "None",
        }
    }

    /// Index into [`ALL`](Self::ALL).
    pub fn index(self) -> usize {
        match self {
            Self::SlidePush => 0,
            Self::Fade => 1,
            Self::None => 2,
        }
    }

    /// Converts to `lumina_ui::NavTransition` for live preview.
    pub fn to_nav_transition(self) -> lumina_ui::NavTransition {
        match self {
            Self::SlidePush => lumina_ui::NavTransition::SlidePush,
            Self::Fade => lumina_ui::NavTransition::Fade,
            Self::None => lumina_ui::NavTransition::None,
        }
    }

    /// Rust source expression emitted by export codegen.
    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::SlidePush => "NavTransition::SlidePush",
            Self::Fade => "NavTransition::Fade",
            Self::None => "NavTransition::None",
        }
    }
}

/// The logical edge a [`ScreenPresentation::Drawer`] slides in from.
///
/// Maps 1:1 to `lumina_ui::DrawerEdge`. `Leading` / `Trailing` resolve to
/// left / right in LTR layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawerEdgeKind {
    #[default]
    Leading,
    Trailing,
    Top,
    Bottom,
}

impl DrawerEdgeKind {
    pub const ALL: [Self; 4] = [Self::Leading, Self::Trailing, Self::Top, Self::Bottom];

    pub fn index(self) -> usize {
        match self {
            Self::Leading => 0,
            Self::Trailing => 1,
            Self::Top => 2,
            Self::Bottom => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Leading => "Leading (Left)",
            Self::Trailing => "Trailing (Right)",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Leading => "Leading",
            Self::Trailing => "Trailing",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    pub fn is_horizontal(self) -> bool {
        matches!(self, Self::Leading | Self::Trailing)
    }

    pub fn to_ui(self) -> lumina_ui::DrawerEdge {
        match self {
            Self::Leading => lumina_ui::DrawerEdge::Leading,
            Self::Trailing => lumina_ui::DrawerEdge::Trailing,
            Self::Top => lumina_ui::DrawerEdge::Top,
            Self::Bottom => lumina_ui::DrawerEdge::Bottom,
        }
    }

    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::Leading => "DrawerEdge::Leading",
            Self::Trailing => "DrawerEdge::Trailing",
            Self::Top => "DrawerEdge::Top",
            Self::Bottom => "DrawerEdge::Bottom",
        }
    }
}

/// Rest height for a [`ScreenPresentation::Sheet`], measured from the bottom.
///
/// Maps 1:1 to `lumina_ui::Detent`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum SheetDetent {
    /// Fraction of the viewport height in `(0.0, 1.0]`.
    Fraction(f32),
    /// Fixed height in logical pixels.
    Height(f32),
}

impl SheetDetent {
    pub fn resolve(self, viewport_height: f32) -> f32 {
        match self {
            Self::Fraction(f) => f.clamp(0.0, 1.0) * viewport_height,
            Self::Height(h) => h.min(viewport_height).max(0.0),
        }
    }

    pub fn to_ui(self) -> lumina_ui::Detent {
        match self {
            Self::Fraction(f) => lumina_ui::Detent::Fraction(f),
            Self::Height(h) => lumina_ui::Detent::Height(h),
        }
    }

    pub fn rust_expr(self) -> String {
        match self {
            Self::Fraction(f) => format!("Detent::Fraction({f:?})"),
            Self::Height(h) => format!("Detent::Height({h:?})"),
        }
    }
}

/// Default drawer thickness in logical pixels (matches `lumina-ui`).
pub const DEFAULT_DRAWER_SIZE: f32 = 280.0;

fn default_drawer_size() -> f32 {
    DEFAULT_DRAWER_SIZE
}

/// How a screen is presented at runtime — full-page navigation (`Replace`) or
/// an overlay layered over the active screen (§1.14).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "style", rename_all = "snake_case")]
pub enum ScreenPresentation {
    /// Full-page navigation (default).
    #[default]
    Replace,
    /// Centered overlay card with a dimmed backdrop.
    Modal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height: Option<f32>,
    },
    /// Bottom sheet sliding up from the bottom edge.
    Sheet {
        /// Optional custom detent height; `None` uses lumina-ui's default
        /// two-detent sheet (Medium 50% / Large 92%).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detent: Option<SheetDetent>,
        /// Whether to draw the top grab handle (default `true`).
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        grabber: bool,
    },
    /// Side panel sliding in from a logical screen edge.
    Drawer {
        #[serde(default)]
        edge: DrawerEdgeKind,
        /// Drawer thickness in logical pixels (width for Leading/Trailing,
        /// height for Top/Bottom).
        #[serde(default = "default_drawer_size")]
        size: f32,
    },
    /// Full-viewport overlay with a translucent backdrop (explicit dismiss by default).
    Fullscreen,
}

impl ScreenPresentation {
    pub fn modal() -> Self {
        Self::Modal {
            max_width: None,
            max_height: None,
        }
    }

    pub fn sheet() -> Self {
        Self::Sheet {
            detent: None,
            grabber: true,
        }
    }

    pub fn drawer(edge: DrawerEdgeKind, size: f32) -> Self {
        Self::Drawer { edge, size }
    }

    pub fn is_replace(&self) -> bool {
        matches!(self, Self::Replace)
    }

    pub fn is_overlay(&self) -> bool {
        !self.is_replace()
    }

    pub fn style_index(&self) -> usize {
        match self {
            Self::Replace => 0,
            Self::Modal { .. } => 1,
            Self::Sheet { .. } => 2,
            Self::Drawer { .. } => 3,
            Self::Fullscreen => 4,
        }
    }

    pub fn style_label(&self) -> &'static str {
        match self {
            Self::Replace => "Page (Replace)",
            Self::Modal { .. } => "Modal",
            Self::Sheet { .. } => "Sheet",
            Self::Drawer { .. } => "Drawer",
            Self::Fullscreen => "Fullscreen",
        }
    }

    pub fn short_badge(&self) -> Option<&'static str> {
        match self {
            Self::Replace => None,
            Self::Modal { .. } => Some("Modal"),
            Self::Sheet { .. } => Some("Sheet"),
            Self::Drawer { .. } => Some("Drawer"),
            Self::Fullscreen => Some("Full"),
        }
    }

    /// Style-default backdrop dismiss behavior (matches `lumina_ui::Presentation`).
    pub fn default_dismiss_on_backdrop(&self) -> bool {
        !matches!(self, Self::Replace | Self::Fullscreen)
    }

    /// Scrim opacity matching `lumina_ui::Presentation::default_backdrop`.
    pub fn backdrop_scrim_alpha(&self) -> f32 {
        match self {
            Self::Replace => 0.0,
            Self::Modal { .. } => 0.5,
            Self::Sheet { .. } | Self::Drawer { .. } => 0.4,
            Self::Fullscreen => 0.2,
        }
    }

    /// Whether this overlay presentation uses lumina-ui's exact sugar-modifier
    /// defaults (`.modal`, `.sheet`, `.drawer`, `.fullscreen_cover`).
    pub fn uses_sugar_defaults(&self) -> bool {
        match self {
            Self::Replace => false,
            Self::Modal {
                max_width,
                max_height,
            } => max_width.is_none() && max_height.is_none(),
            Self::Sheet { detent, grabber } => detent.is_none() && *grabber,
            Self::Drawer { size, .. } => (*size - DEFAULT_DRAWER_SIZE).abs() < 0.01,
            Self::Fullscreen => true,
        }
    }

    /// Converts an overlay presentation to `lumina_ui::Presentation`.
    /// `Replace` falls back to `Presentation::modal()`.
    pub fn to_ui(&self) -> lumina_ui::Presentation {
        match self {
            Self::Replace => lumina_ui::Presentation::modal(),
            Self::Modal {
                max_width,
                max_height,
            } => lumina_ui::Presentation::Modal {
                max_width: *max_width,
                max_height: *max_height,
            },
            Self::Sheet { detent, grabber } => match detent {
                None if *grabber => lumina_ui::Presentation::sheet(),
                None => lumina_ui::Presentation::Sheet {
                    detents: vec![lumina_ui::Detent::MEDIUM, lumina_ui::Detent::LARGE],
                    initial: 0,
                    grabber: false,
                },
                Some(d) => lumina_ui::Presentation::Sheet {
                    detents: vec![d.to_ui()],
                    initial: 0,
                    grabber: *grabber,
                },
            },
            Self::Drawer { edge, size } => lumina_ui::Presentation::Drawer {
                edge: edge.to_ui(),
                size: *size,
            },
            Self::Fullscreen => lumina_ui::Presentation::Fullscreen,
        }
    }

    /// Rust source expression constructing the equivalent `lumina_ui::Presentation`.
    pub fn rust_expr(&self) -> String {
        match self {
            Self::Replace
            | Self::Modal {
                max_width: None,
                max_height: None,
            } => "Presentation::modal()".to_string(),
            Self::Modal {
                max_width,
                max_height,
            } => {
                let mw = match max_width {
                    Some(v) => format!("Some({v:?})"),
                    None => "None".to_string(),
                };
                let mh = match max_height {
                    Some(v) => format!("Some({v:?})"),
                    None => "None".to_string(),
                };
                format!("Presentation::Modal {{ max_width: {mw}, max_height: {mh} }}")
            }
            Self::Sheet {
                detent: None,
                grabber: true,
            } => "Presentation::sheet()".to_string(),
            Self::Sheet { detent, grabber } => {
                let detents = match detent {
                    None => "vec![Detent::MEDIUM, Detent::LARGE]".to_string(),
                    Some(d) => format!("vec![{}]", d.rust_expr()),
                };
                format!(
                    "Presentation::Sheet {{ detents: {detents}, initial: 0, grabber: {grabber} }}"
                )
            }
            Self::Drawer { edge, size } => {
                format!("Presentation::drawer({}, {size:?})", edge.rust_expr())
            }
            Self::Fullscreen => "Presentation::Fullscreen".to_string(),
        }
    }
}

/// What happens when a widget event fires.
///
/// Each widget can bind events (e.g., `on_click`) to a **named handler**,
/// a **screen navigation** (`NavigateTo` / `NavigateBack`), an **overlay
/// presentation** (`PresentOverlay` / `DismissOverlay`), or a theme toggle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EventAction {
    /// Invokes a user-defined handler. `name` becomes a handler function
    /// `crate::app::{name}` (snake-cased) in the exported app, whose body the
    /// user writes — typically mutating a `Signal` on `AppState`.
    ///
    /// When the widget lives inside a repeater template (§1.13), `item_args`
    /// lists item field expressions (e.g., `["item.id"]`) forwarded as extra
    /// arguments after `&state`.
    Handler {
        name: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        item_args: Vec<String>,
    },

    /// Navigates to another screen in the project.
    ///
    /// `screen` is the target screen's name. Validated against the
    /// project's screen list — broken references are flagged. `mode` controls
    /// the effect on the back history (see [`NavMode`]); it defaults to
    /// [`Push`](NavMode::Push) and is omitted from JSON in that common case.
    NavigateTo {
        screen: String,
        #[serde(default, skip_serializing_if = "NavMode::is_push")]
        mode: NavMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transition: Option<NavTransitionKind>,
    },

    /// Pops the navigation stack (guard-aware `state.nav.back()`).
    NavigateBack,

    /// Presents a target screen as an overlay (§1.14).
    ///
    /// When `presentation` is `None`, uses the target screen's configured
    /// [`ScreenPresentation`] (falling back to `Modal` if the target is
    /// `Replace`). When `Some`, overrides the presentation style for this
    /// trigger.
    PresentOverlay {
        screen: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        presentation: Option<ScreenPresentation>,
    },

    /// Dismisses the active/topmost overlay screen (§1.14).
    DismissOverlay,

    /// Toggles the exported app between its Light and Dark themes via
    /// `lumina_ui::toggle_color_scheme()`. Only active when the project's
    /// [`AppearanceMode`] is [`AppearanceMode::Adaptive`].
    ToggleColorScheme,
}

impl EventAction {
    /// Convenience constructor for a named-handler event.
    pub fn handler(name: &str) -> Self {
        Self::Handler {
            name: name.to_string(),
            item_args: Vec::new(),
        }
    }

    /// Convenience constructor for a named-handler event with item-identity
    /// payload arguments (§1.13).
    pub fn handler_with_args(name: &str, item_args: Vec<String>) -> Self {
        Self::Handler {
            name: name.to_string(),
            item_args,
        }
    }

    /// Convenience constructor for a navigation event using the default
    /// [`Push`](NavMode::Push) mode.
    pub fn navigate_to(screen: &str) -> Self {
        Self::NavigateTo {
            screen: screen.to_string(),
            mode: NavMode::Push,
            transition: None,
        }
    }

    /// Convenience constructor for a navigation event with an explicit
    /// [`NavMode`].
    pub fn navigate_to_with_mode(screen: &str, mode: NavMode) -> Self {
        Self::NavigateTo {
            screen: screen.to_string(),
            mode,
            transition: None,
        }
    }

    /// Convenience constructor for a navigation event with explicit [`NavMode`]
    /// and optional per-binding [`NavTransitionKind`] override.
    pub fn navigate_to_configured(
        screen: &str,
        mode: NavMode,
        transition: Option<NavTransitionKind>,
    ) -> Self {
        Self::NavigateTo {
            screen: screen.to_string(),
            mode,
            transition,
        }
    }

    /// Convenience constructor for a guard-aware navigation back action.
    pub fn navigate_back() -> Self {
        Self::NavigateBack
    }

    /// Convenience constructor for presenting a screen as an overlay using its
    /// configured [`ScreenPresentation`].
    pub fn present_overlay(screen: &str) -> Self {
        Self::PresentOverlay {
            screen: screen.to_string(),
            presentation: None,
        }
    }

    /// Convenience constructor for presenting a screen as an overlay with an
    /// explicit presentation style override.
    pub fn present_overlay_as(screen: &str, presentation: Option<ScreenPresentation>) -> Self {
        Self::PresentOverlay {
            screen: screen.to_string(),
            presentation,
        }
    }

    /// Convenience constructor for dismissing the topmost overlay.
    pub fn dismiss_overlay() -> Self {
        Self::DismissOverlay
    }

    /// Convenience constructor for a Light/Dark scheme toggle action.
    pub fn toggle_color_scheme() -> Self {
        Self::ToggleColorScheme
    }
}

impl std::fmt::Display for EventAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EventAction::Handler { name, item_args } => {
                if item_args.is_empty() {
                    write!(f, "{name}")
                } else {
                    write!(f, "{name}({})", item_args.join(", "))
                }
            }
            EventAction::NavigateTo {
                screen,
                mode,
                transition,
            } => {
                let mut qualifiers: Vec<&str> = Vec::new();
                match mode {
                    NavMode::Push => {}
                    NavMode::Replace => qualifiers.push("replace"),
                    NavMode::Reset => qualifiers.push("reset"),
                }
                if let Some(t) = transition {
                    qualifiers.push(match t {
                        NavTransitionKind::SlidePush => "slide",
                        NavTransitionKind::Fade => "fade",
                        NavTransitionKind::None => "none",
                    });
                }
                if qualifiers.is_empty() {
                    write!(f, "\u{2192} {screen}")
                } else {
                    write!(f, "\u{2192} {screen} ({})", qualifiers.join(", "))
                }
            }
            EventAction::NavigateBack => write!(f, "\u{2190} Back"),
            EventAction::PresentOverlay {
                screen,
                presentation,
            } => match presentation
                .as_ref()
                .and_then(ScreenPresentation::short_badge)
            {
                Some(badge) => write!(f, "\u{229E} {screen} ({badge})"),
                None => write!(f, "\u{229E} {screen}"),
            },
            EventAction::DismissOverlay => write!(f, "\u{2715} Dismiss Overlay"),
            EventAction::ToggleColorScheme => write!(f, "Toggle Light / Dark"),
        }
    }
}

// =============================================================================
// Repeater Binding
// =============================================================================

/// Marks a container as iterating over a named collection at runtime.
///
/// Children of a repeater container become a **template** — designed once,
/// stamped out once per item in the collection at export time. At design
/// time the canvas previews the template repeated `sample_count` times.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepeaterBinding {
    /// Path on AppState to the collection (e.g., `state.parameters`).
    pub collection: String,

    /// Loop variable name (e.g., `item`). Used in bound property paths
    /// and generated code: `collection.iter().map(|item_var| { ... })`.
    #[serde(default = "default_item_var")]
    pub item_var: String,

    /// Optional unique identity field for efficient diffing (e.g., `id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,

    /// Optional design-time preview items (§1.13). When present and non-empty,
    /// its length drives the preview count and each item resolves bound
    /// properties on template descendants.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_data: Option<Vec<serde_json::Value>>,

    /// How many template copies to show on the canvas when no sample data
    /// is provided.
    #[serde(default = "default_sample_count")]
    pub sample_count: usize,
}

impl RepeaterBinding {
    /// Number of instances to render in canvas/preview, governed by
    /// `sample_count` (clamped to at least 1). When `sample_data` is present,
    /// each copy `i` reads `sample_item(i)` and falls back to numbered
    /// placeholders if `sample_count` exceeds `sample_data.len()`.
    pub fn preview_len(&self) -> usize {
        self.sample_count.max(1)
    }

    /// Returns the sample JSON value for instance `index`, if `sample_data` is
    /// populated and contains an entry at `index`.
    pub fn sample_item(&self, index: usize) -> Option<&serde_json::Value> {
        self.sample_data.as_ref().and_then(|items| items.get(index))
    }

    /// Sorted, deduplicated top-level field names observed across object
    /// entries in `sample_data` (plus `key` if configured).
    pub fn sample_field_names(&self) -> Vec<String> {
        let mut keys = BTreeSet::new();
        if let Some(k) = self.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            keys.insert(k.to_string());
        }
        if let Some(items) = &self.sample_data {
            for item in items {
                if let Some(obj) = item.as_object() {
                    for k in obj.keys() {
                        keys.insert(k.clone());
                    }
                }
            }
        }
        keys.into_iter().collect()
    }
}

fn default_item_var() -> String {
    "item".to_string()
}

fn default_sample_count() -> usize {
    3
}

impl Default for RepeaterBinding {
    fn default() -> Self {
        Self {
            collection: String::new(),
            item_var: default_item_var(),
            key: None,
            sample_data: None,
            sample_count: default_sample_count(),
        }
    }
}

/// Resolves a binding expression (e.g. `"item.name"`, `"item.meta.count"`,
/// or bare `"name"`) against one sample JSON item for a repeater whose loop
/// variable is `item_var`.
pub fn resolve_binding_value<'a>(
    expr: &str,
    item_var: &str,
    sample: &'a serde_json::Value,
) -> Option<&'a serde_json::Value> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return None;
    }
    let var = item_var.trim();
    if !var.is_empty() && trimmed == var {
        return Some(sample);
    }
    let rel = if !var.is_empty() {
        trimmed
            .strip_prefix(var)
            .and_then(|rest| rest.strip_prefix('.'))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let mut cur = sample;
    for seg in rel.split('.') {
        let seg = seg.trim();
        if seg.is_empty() {
            return None;
        }
        cur = match cur {
            serde_json::Value::Object(map) => map.get(seg)?,
            serde_json::Value::Array(arr) => arr.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Formats a resolved JSON sample value for display in a text-bearing widget
/// or preview event log.
pub fn json_value_to_display_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// Generates a design-time placeholder string for a bound text property when
/// no `sample_data` entry resolves it (e.g. `"Item 1"`, `"Subtitle 2"`).
fn binding_placeholder_string(expr: &str, copy_index: usize) -> String {
    let leaf = expr.trim().rsplit('.').next().unwrap_or("").trim();
    let n = copy_index + 1;
    if leaf.is_empty() || matches!(leaf, "name" | "title" | "label" | "text" | "item") {
        format!("Item {n}")
    } else {
        let mut chars = leaf.chars();
        let prefix = match chars.next() {
            Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
            None => "Item".to_string(),
        };
        format!("{prefix} {n}")
    }
}

/// Produces a [`Widget`] with any `node.bindings` resolved against `sample`
/// (or numbered placeholders when `sample` is `None`). Returns `None` when the
/// node has no bindings so callers can borrow `&node.widget` with zero clones.
pub fn resolve_bound_widget(
    node: &WidgetNode,
    item_var: &str,
    sample: Option<&serde_json::Value>,
    copy_index: usize,
) -> Option<Widget> {
    if node.bindings.is_empty() {
        return None;
    }
    let mut widget = node.widget.clone();
    let resolve_str = |key: &str| -> Option<String> {
        let expr = node.bindings.get(key)?.trim();
        if expr.is_empty() {
            return None;
        }
        if let Some(item) = sample
            && let Some(v) = resolve_binding_value(expr, item_var, item)
            && let Some(s) = json_value_to_display_string(v)
        {
            return Some(s);
        }
        Some(binding_placeholder_string(expr, copy_index))
    };
    let resolve_f32 = |key: &str| -> Option<f32> {
        let expr = node.bindings.get(key)?.trim();
        let item = sample?;
        let val = resolve_binding_value(expr, item_var, item)?.as_f64()? as f32;
        val.is_finite().then_some(val)
    };
    let resolve_bool = |key: &str| -> Option<bool> {
        let expr = node.bindings.get(key)?.trim();
        let item = sample?;
        resolve_binding_value(expr, item_var, item)?.as_bool()
    };

    match &mut widget {
        Widget::Label { text } | Widget::RichLabel { text } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
        }
        Widget::Button { text, icon, .. } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
            if let Some(s) = resolve_str("icon") {
                *icon = Some(s);
            }
        }
        Widget::Checkbox { label, checked } => {
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(b) = resolve_bool("checked") {
                *checked = b;
            }
        }
        Widget::Toggle { label, on } => {
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(b) = resolve_bool("on") {
                *on = b;
            }
        }
        Widget::Slider {
            min,
            max,
            value,
            step,
        } => {
            if let Some(v) = resolve_f32("min") {
                *min = v;
            }
            if let Some(v) = resolve_f32("max") {
                *max = v;
            }
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(v) = resolve_f32("step") {
                *step = Some(v);
            }
        }
        Widget::TextInput { placeholder, value }
        | Widget::TextArea {
            placeholder, value, ..
        } => {
            if let Some(s) = resolve_str("value") {
                *value = s;
            }
            if let Some(s) = resolve_str("placeholder") {
                *placeholder = s;
            }
        }
        Widget::NumberInput {
            value,
            min,
            max,
            step,
            ..
        } => {
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(v) = resolve_f32("min") {
                *min = Some(v);
            }
            if let Some(v) = resolve_f32("max") {
                *max = Some(v);
            }
            if let Some(v) = resolve_f32("step") {
                *step = Some(v);
            }
        }
        Widget::Select { placeholder, .. } => {
            if let Some(s) = resolve_str("placeholder") {
                *placeholder = s;
            }
        }
        Widget::ProgressBar { value, label } => {
            if let Some(v) = resolve_f32("value") {
                *value = v;
            }
            if let Some(s) = resolve_str("label") {
                *label = Some(s);
            }
        }
        Widget::Badge { text, .. } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
        }
        Widget::Chip { text, selected } => {
            if let Some(s) = resolve_str("text") {
                *text = s;
            }
            if let Some(b) = resolve_bool("selected") {
                *selected = b;
            }
        }
        Widget::Icon { name, size, color } => {
            if let Some(s) = resolve_str("name") {
                *name = s;
            }
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
            if let Some(s) = resolve_str("color") {
                *color = Some(ColorValue(s));
            }
        }
        Widget::IconButton { icon, label, size } => {
            if let Some(s) = resolve_str("icon") {
                *icon = s;
            }
            if let Some(s) = resolve_str("label") {
                *label = s;
            }
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
        }
        Widget::Image { source, alt, .. } => {
            if let Some(s) = resolve_str("source") {
                *source = s;
            }
            if let Some(s) = resolve_str("alt") {
                *alt = s;
            }
        }
        Widget::Spinner { size, label } => {
            if let Some(v) = resolve_f32("size") {
                *size = Some(v);
            }
            if let Some(s) = resolve_str("label") {
                *label = Some(s);
            }
        }
        Widget::Custom { properties, .. } => {
            for (prop_key, expr) in &node.bindings {
                let expr = expr.trim();
                if expr.is_empty() {
                    continue;
                }
                if let Some(item) = sample
                    && let Some(val) = resolve_binding_value(expr, item_var, item)
                {
                    properties.insert(prop_key.clone(), val.clone());
                } else {
                    properties.insert(
                        prop_key.clone(),
                        serde_json::Value::String(binding_placeholder_string(expr, copy_index)),
                    );
                }
            }
        }
        _ => {}
    }

    Some(widget)
}

// =============================================================================
// Dimension & Edges
// =============================================================================

// Dimension is re-exported from lumina (with serde derives behind the
// "serde" feature gate).
pub use lumina::Dimension;

/// Edge insets (padding or margin). Either uniform or per-side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Edges {
    /// Same value on all four sides.
    Uniform(f32),
    /// Individual values for each side.
    Individual {
        top: f32,
        right: f32,
        bottom: f32,
        left: f32,
    },
}

impl Edges {
    /// Returns `[top, right, bottom, left]`.
    pub fn to_array(&self) -> [f32; 4] {
        match self {
            Edges::Uniform(v) => [*v, *v, *v, *v],
            Edges::Individual {
                top,
                right,
                bottom,
                left,
            } => [*top, *right, *bottom, *left],
        }
    }

    /// Returns the widest edge value (useful when collapsing per-edge borders to uniform).
    pub fn prominent_value(&self) -> f32 {
        match self {
            Edges::Uniform(v) => *v,
            Edges::Individual {
                top,
                right,
                bottom,
                left,
            } => [*top, *right, *bottom, *left]
                .into_iter()
                .fold(0.0_f32, f32::max),
        }
    }

    /// Returns the index (`0=top, 1=right, 2=bottom, 3=left`) of the widest edge.
    pub fn prominent_index(&self) -> usize {
        let arr = self.to_array();
        let mut best_idx = 0;
        let mut best = arr[0];
        for (i, &v) in arr.iter().enumerate().skip(1) {
            if v > best {
                best = v;
                best_idx = i;
            }
        }
        best_idx
    }
}

/// Border color override — either uniform across all four edges or per-side.
///
/// Serializes identically to [`ColorValue`] when uniform (`"#RRGGBB"`), so
/// existing project files deserialize without migration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BorderColors {
    /// Same color on all four edges.
    Uniform(ColorValue),
    /// Individual colors per edge (`None` falls back to the default border color).
    Individual {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        right: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom: Option<ColorValue>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<ColorValue>,
    },
}

impl From<ColorValue> for BorderColors {
    fn from(value: ColorValue) -> Self {
        Self::Uniform(value)
    }
}

impl BorderColors {
    /// Returns `[top, right, bottom, left]`.
    pub fn to_array(&self) -> [Option<&ColorValue>; 4] {
        match self {
            Self::Uniform(c) => [Some(c), Some(c), Some(c), Some(c)],
            Self::Individual {
                top,
                right,
                bottom,
                left,
            } => [top.as_ref(), right.as_ref(), bottom.as_ref(), left.as_ref()],
        }
    }

    /// Returns the color for a single edge (`0=top, 1=right, 2=bottom, 3=left`).
    pub fn edge(&self, idx: usize) -> Option<&ColorValue> {
        self.to_array().get(idx).copied().flatten()
    }

    /// Returns the first set color in clockwise order.
    pub fn first_color(&self) -> Option<&ColorValue> {
        self.to_array().into_iter().flatten().next()
    }

    /// Returns a copy with `idx` (`0=top, 1=right, 2=bottom, 3=left`) updated,
    /// switching to `Individual` form.
    pub fn with_edge(
        existing: Option<&Self>,
        idx: usize,
        color: Option<ColorValue>,
    ) -> Option<Self> {
        let mut slots: [Option<ColorValue>; 4] = match existing {
            Some(Self::Uniform(c)) => [
                Some(c.clone()),
                Some(c.clone()),
                Some(c.clone()),
                Some(c.clone()),
            ],
            Some(Self::Individual {
                top,
                right,
                bottom,
                left,
            }) => [top.clone(), right.clone(), bottom.clone(), left.clone()],
            None => [None, None, None, None],
        };
        if let Some(slot) = slots.get_mut(idx) {
            *slot = color;
        }
        if slots.iter().all(Option::is_none) {
            return None;
        }
        let [top, right, bottom, left] = slots;
        Some(Self::Individual {
            top,
            right,
            bottom,
            left,
        })
    }
}

// =============================================================================
// Node Style (common overrides)
// =============================================================================

/// Common visual and layout properties that any widget node can override.
///
/// All fields are optional — `None` means "use the widget's default" or
/// "use the theme's default". This keeps the serialized JSON minimal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeStyle {
    // ── Dimensions ──────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_height: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<Dimension>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<Dimension>,

    // ── Spacing ─────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Edges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin: Option<Edges>,

    // ── Flex ────────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_grow: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_shrink: Option<f32>,

    // ── Visual ──────────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ColorValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<Edges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<BorderColors>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    /// Composable optical material reference (named project material, built-in
    /// engine preset, or one-off inline definition).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<MaterialRef>,

    // ── Text ────────────────────────────────────────────────────────────
    /// Ramp tier the text is set in. `font_size` overrides the tier's size
    /// and keeps its leading ratio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_tier: Option<TextTier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<ColorValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<FontWeight>,

    // ── Container alignment ─────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_items: Option<AlignItems>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify_content: Option<JustifyContent>,

    // ── Interaction ─────────────────────────────────────────────────────
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

impl NodeStyle {
    /// Returns `true` if all fields are `None` (no overrides).
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Returns a copy of `self` with every `Some(...)` field from `override_style`
    /// layered on top.
    pub fn merged_with(&self, override_style: &NodeStyle) -> NodeStyle {
        NodeStyle {
            width: override_style.width.or(self.width),
            height: override_style.height.or(self.height),
            min_width: override_style.min_width.or(self.min_width),
            min_height: override_style.min_height.or(self.min_height),
            max_width: override_style.max_width.or(self.max_width),
            max_height: override_style.max_height.or(self.max_height),
            padding: override_style
                .padding
                .clone()
                .or_else(|| self.padding.clone()),
            margin: override_style
                .margin
                .clone()
                .or_else(|| self.margin.clone()),
            flex_grow: override_style.flex_grow.or(self.flex_grow),
            flex_shrink: override_style.flex_shrink.or(self.flex_shrink),
            background: override_style
                .background
                .clone()
                .or_else(|| self.background.clone()),
            corner_radius: override_style.corner_radius.or(self.corner_radius),
            border_width: override_style
                .border_width
                .clone()
                .or_else(|| self.border_width.clone()),
            border_color: override_style
                .border_color
                .clone()
                .or_else(|| self.border_color.clone()),
            opacity: override_style.opacity.or(self.opacity),
            material: override_style
                .material
                .clone()
                .or_else(|| self.material.clone()),
            text_tier: override_style.text_tier.or(self.text_tier),
            font_size: override_style.font_size.or(self.font_size),
            text_color: override_style
                .text_color
                .clone()
                .or_else(|| self.text_color.clone()),
            font_weight: override_style.font_weight.or(self.font_weight),
            align_items: override_style.align_items.or(self.align_items),
            justify_content: override_style.justify_content.or(self.justify_content),
            disabled: override_style.disabled.or(self.disabled),
        }
    }

    // Dimension setters — used by the inspector's dimension editor loop.
    pub fn set_width(&mut self, v: Option<Dimension>) {
        self.width = v;
    }
    pub fn set_height(&mut self, v: Option<Dimension>) {
        self.height = v;
    }
    pub fn set_min_width(&mut self, v: Option<Dimension>) {
        self.min_width = v;
    }
    pub fn set_min_height(&mut self, v: Option<Dimension>) {
        self.min_height = v;
    }
    pub fn set_max_width(&mut self, v: Option<Dimension>) {
        self.max_width = v;
    }
    pub fn set_max_height(&mut self, v: Option<Dimension>) {
        self.max_height = v;
    }
}

// =============================================================================
// Widget Enum (27 types)
// =============================================================================

/// Widget type with type-specific properties.
///
/// Each variant stores only the content/behavior properties unique to that
/// widget type. Visual/layout overrides go in [`NodeStyle`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Widget {
    // ── Layout (5) ──────────────────────────────────────────────────────
    /// Vertical stack layout.
    VStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
    },
    /// Horizontal stack layout.
    HStack {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gap: Option<f32>,
    },
    /// Z-axis stack (layers children on top of each other).
    ZStack,
    /// Flexible spacer that fills available space.
    Spacer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_size: Option<f32>,
    },
    /// Horizontal or vertical divider line.
    Divider {
        #[serde(default)]
        vertical: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thickness: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<ColorValue>,
    },

    // ── Containers (3) ──────────────────────────────────────────────────
    /// Scrollable container.
    ScrollView,
    /// Resizable split pane.
    SplitView {
        /// Split ratio (0.0–1.0), default 0.5.
        #[serde(default = "default_split_ratio")]
        ratio: f32,
        /// If true, split vertically (top/bottom) instead of horizontally.
        #[serde(default)]
        vertical: bool,
    },
    /// Styled container panel.
    Panel {
        /// Glassmorphism blur amount (0.0 = none).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        glass: Option<f32>,
    },

    // ── Input (10) ──────────────────────────────────────────────────────
    /// Clickable button.
    Button {
        text: String,
        #[serde(default)]
        variant: ButtonVariant,
        /// Optional leading icon name from a registered icon set.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
    },
    /// Checkbox with label.
    Checkbox {
        label: String,
        #[serde(default)]
        checked: bool,
    },
    /// On/off toggle switch.
    Toggle {
        label: String,
        #[serde(default)]
        on: bool,
    },
    /// Group of radio buttons.
    RadioGroup {
        options: Vec<String>,
        #[serde(default)]
        selected: usize,
    },
    /// Range slider.
    Slider {
        #[serde(default)]
        min: f32,
        #[serde(default = "default_slider_max")]
        max: f32,
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
    },
    /// Single-line text input.
    TextInput {
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        value: String,
    },
    /// Multi-line text area.
    TextArea {
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rows: Option<usize>,
    },
    /// Numeric input with stepper.
    NumberInput {
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        precision: Option<usize>,
    },
    /// Color selection widget.
    ColorPicker,
    /// Dropdown selector.
    Select {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<usize>,
        #[serde(default)]
        placeholder: String,
    },

    // ── Display (7) ─────────────────────────────────────────────────────
    /// Text label.
    Label { text: String },
    /// Image display.
    Image {
        /// Asset path relative to the project.
        source: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit: Option<ImageFit>,
        #[serde(default)]
        alt: String,
        /// Optional tint color applied to the image.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tint: Option<ColorValue>,
        /// Optional corner radius (px) for rounded image display.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        corner_radius: Option<f32>,
    },
    /// Icon from an icon set.
    Icon {
        /// Icon name (e.g., `"chevron-down"`, `"save"`).
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<ColorValue>,
    },
    /// Tab bar.
    Tabs {
        labels: Vec<String>,
        #[serde(default)]
        active: usize,
    },
    /// Progress indicator.
    ProgressBar {
        /// Progress value (0.0–1.0).
        #[serde(default)]
        value: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Status badge.
    Badge {
        text: String,
        #[serde(default)]
        variant: BadgeVariant,
    },
    /// Selectable chip/tag.
    Chip {
        text: String,
        #[serde(default)]
        selected: bool,
    },

    // ── Data (3) ────────────────────────────────────────────────────────
    /// Data table with typed columns.
    Table {
        /// Column definitions (header + width).
        columns: Vec<TableColumnDef>,
        /// Number of placeholder rows to show on canvas.
        #[serde(default = "default_table_rows")]
        row_count: usize,
    },
    /// Hierarchical collapsible tree.
    TreeView {
        /// Placeholder item labels for canvas preview.
        items: Vec<String>,
        /// Optional per-item icon names parallel to `items`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        item_icons: Vec<Option<String>>,
    },
    /// Scrollable list with selection.
    ListView {
        /// Placeholder item labels for canvas preview.
        items: Vec<String>,
    },

    // ── Navigation (2) ─────────────────────────────────────────────────
    /// Navigation breadcrumb trail.
    Breadcrumb {
        /// Path segments.
        segments: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        separator: Option<String>,
    },
    /// Horizontal menu bar with dropdown menus.
    MenuBar {
        /// Top-level menu labels.
        labels: Vec<String>,
    },

    // ── Feedback (3) ────────────────────────────────────────────────────
    /// Animated loading spinner.
    Spinner {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    // ── Compound (3) ────────────────────────────────────────────────────
    /// Styled text with inline formatting spans.
    RichLabel {
        /// Plain text content (spans are a design-time concept; stored as plain text).
        text: String,
    },
    /// Icon-only button.
    IconButton {
        /// Icon name.
        icon: String,
        /// Accessible label (not displayed, used for tooltips and screen readers).
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
    },
    /// Popup menu with items.
    Menu {
        /// Menu item labels.
        items: Vec<String>,
        /// Optional per-item icon names parallel to `items`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        item_icons: Vec<Option<String>>,
    },

    // ── Chrome (2) ──────────────────────────────────────────────────────
    /// Top toolbar container.
    Toolbar,
    /// Bottom status bar container.
    StatusBar,

    // ── Custom (1) ─────────────────────────────────────────────────
    /// A user-defined custom widget type.
    Custom {
        /// The custom widget's type name.
        type_name: String,
        /// Arbitrary properties as key-value pairs.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        properties: BTreeMap<String, serde_json::Value>,
    },
}

/// A column definition for the Table widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableColumnDef {
    pub header: String,
    #[serde(default = "default_column_width")]
    pub width: f32,
}

impl TableColumnDef {
    pub fn new(header: &str, width: f32) -> Self {
        Self {
            header: header.to_string(),
            width,
        }
    }
}

fn default_column_width() -> f32 {
    120.0
}

fn default_table_rows() -> usize {
    3
}

fn default_split_ratio() -> f32 {
    0.5
}

fn default_slider_max() -> f32 {
    100.0
}

impl Widget {
    /// Returns `true` if this widget type can contain children.
    pub fn is_container(&self) -> bool {
        matches!(
            self,
            Widget::VStack { .. }
                | Widget::HStack { .. }
                | Widget::ZStack
                | Widget::ScrollView
                | Widget::SplitView { .. }
                | Widget::Panel { .. }
                | Widget::Toolbar
                | Widget::StatusBar
        )
        // Custom widgets are not containers by default
    }

    /// Returns true if this widget is a form input that supports validation
    /// rules (§1.21): `TextInput`, `TextArea`, `NumberInput`, or `Select`.
    pub fn supports_validation(&self) -> bool {
        matches!(
            self,
            Widget::TextInput { .. }
                | Widget::TextArea { .. }
                | Widget::NumberInput { .. }
                | Widget::Select { .. }
        )
    }

    /// Creates a default widget instance for the given type name.
    pub fn default_for_type(type_name: &str) -> Option<Widget> {
        Some(match type_name {
            "VStack" => Widget::VStack { gap: Some(8.0) },
            "HStack" => Widget::HStack { gap: Some(8.0) },
            "ZStack" => Widget::ZStack,
            "Spacer" => Widget::Spacer { min_size: None },
            "Divider" => Widget::Divider {
                vertical: false,
                thickness: None,
                color: None,
            },
            "ScrollView" => Widget::ScrollView,
            "SplitView" => Widget::SplitView {
                ratio: 0.5,
                vertical: false,
            },
            "Panel" => Widget::Panel { glass: None },
            "Button" => Widget::Button {
                text: "Button".to_string(),
                variant: ButtonVariant::Primary,
                icon: None,
            },
            "Checkbox" => Widget::Checkbox {
                label: "Checkbox".to_string(),
                checked: false,
            },
            "Toggle" => Widget::Toggle {
                label: "Toggle".to_string(),
                on: false,
            },
            "RadioGroup" => Widget::RadioGroup {
                options: vec!["Option 1".into(), "Option 2".into()],
                selected: 0,
            },
            "Slider" => Widget::Slider {
                min: 0.0,
                max: 100.0,
                value: 50.0,
                step: None,
            },
            "TextInput" => Widget::TextInput {
                placeholder: "Enter text\u{2026}".to_string(),
                value: String::new(),
            },
            "TextArea" => Widget::TextArea {
                placeholder: "Enter text\u{2026}".to_string(),
                value: String::new(),
                rows: Some(3),
            },
            "NumberInput" => Widget::NumberInput {
                value: 0.0,
                min: None,
                max: None,
                step: None,
                precision: None,
            },
            "ColorPicker" => Widget::ColorPicker,
            "Select" => Widget::Select {
                options: vec!["Option 1".into(), "Option 2".into()],
                selected: None,
                placeholder: "Select\u{2026}".into(),
            },
            "Label" => Widget::Label {
                text: "Label".to_string(),
            },
            "Image" => Widget::Image {
                source: String::new(),
                fit: None,
                alt: "Image".to_string(),
                tint: None,
                corner_radius: None,
            },
            "Icon" => Widget::Icon {
                name: "star".to_string(),
                size: None,
                color: None,
            },
            "Tabs" => Widget::Tabs {
                labels: vec!["Tab 1".into(), "Tab 2".into()],
                active: 0,
            },
            "ProgressBar" => Widget::ProgressBar {
                value: 0.5,
                label: None,
            },
            "Badge" => Widget::Badge {
                text: "Badge".to_string(),
                variant: BadgeVariant::Default,
            },
            "Chip" => Widget::Chip {
                text: "Chip".to_string(),
                selected: false,
            },
            "Table" => Widget::Table {
                columns: vec![
                    TableColumnDef::new("Name", 120.0),
                    TableColumnDef::new("Value", 120.0),
                ],
                row_count: 3,
            },
            "TreeView" => Widget::TreeView {
                items: vec!["Root".into(), "  Child 1".into(), "  Child 2".into()],
                item_icons: Vec::new(),
            },
            "ListView" => Widget::ListView {
                items: vec!["Item 1".into(), "Item 2".into(), "Item 3".into()],
            },
            "Breadcrumb" => Widget::Breadcrumb {
                segments: vec!["Home".into(), "Section".into(), "Page".into()],
                separator: None,
            },
            "MenuBar" => Widget::MenuBar {
                labels: vec!["File".into(), "Edit".into(), "View".into()],
            },
            "Spinner" => Widget::Spinner {
                size: None,
                label: None,
            },
            "RichLabel" => Widget::RichLabel {
                text: "Rich text".to_string(),
            },
            "IconButton" => Widget::IconButton {
                icon: "plus".to_string(),
                label: "Add".to_string(),
                size: None,
            },
            "Menu" => Widget::Menu {
                items: vec!["Action 1".into(), "Action 2".into()],
                item_icons: Vec::new(),
            },
            "Toolbar" => Widget::Toolbar,
            "StatusBar" => Widget::StatusBar,
            "Custom" => Widget::Custom {
                type_name: "Custom".to_string(),
                properties: BTreeMap::new(),
            },
            _ => return None,
        })
    }

    /// Returns the human-readable type name for this widget.
    pub fn type_name(&self) -> &'static str {
        match self {
            Widget::VStack { .. } => "VStack",
            Widget::HStack { .. } => "HStack",
            Widget::ZStack => "ZStack",
            Widget::Spacer { .. } => "Spacer",
            Widget::Divider { .. } => "Divider",
            Widget::ScrollView => "ScrollView",
            Widget::SplitView { .. } => "SplitView",
            Widget::Panel { .. } => "Panel",
            Widget::Button { .. } => "Button",
            Widget::Checkbox { .. } => "Checkbox",
            Widget::Toggle { .. } => "Toggle",
            Widget::RadioGroup { .. } => "RadioGroup",
            Widget::Slider { .. } => "Slider",
            Widget::TextInput { .. } => "TextInput",
            Widget::TextArea { .. } => "TextArea",
            Widget::NumberInput { .. } => "NumberInput",
            Widget::ColorPicker => "ColorPicker",
            Widget::Select { .. } => "Select",
            Widget::Label { .. } => "Label",
            Widget::Image { .. } => "Image",
            Widget::Icon { .. } => "Icon",
            Widget::Tabs { .. } => "Tabs",
            Widget::ProgressBar { .. } => "ProgressBar",
            Widget::Badge { .. } => "Badge",
            Widget::Chip { .. } => "Chip",
            Widget::Table { .. } => "Table",
            Widget::TreeView { .. } => "TreeView",
            Widget::ListView { .. } => "ListView",
            Widget::Breadcrumb { .. } => "Breadcrumb",
            Widget::MenuBar { .. } => "MenuBar",
            Widget::Spinner { .. } => "Spinner",
            Widget::RichLabel { .. } => "RichLabel",
            Widget::IconButton { .. } => "IconButton",
            Widget::Menu { .. } => "Menu",
            Widget::Toolbar => "Toolbar",
            Widget::StatusBar => "StatusBar",
            Widget::Custom { .. } => "Custom",
        }
    }

    /// Returns any user-visible text embedded in this widget's properties,
    /// joined with spaces. Used by project-wide search to match against
    /// the content a user would see on screen. Returns an empty string for
    /// container widgets and widgets without any text props.
    ///
    /// The output is stable enough for substring matching; it isn't
    /// intended to be rendered directly. Callers should lowercase it
    /// themselves if doing a case-insensitive compare.
    pub fn searchable_text(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        match self {
            Widget::Button { text, .. } => parts.push(text),
            Widget::Checkbox { label, .. } => parts.push(label),
            Widget::Toggle { label, .. } => parts.push(label),
            Widget::RadioGroup { options, .. } => {
                for o in options {
                    parts.push(o);
                }
            }
            Widget::TextInput { placeholder, value } => {
                parts.push(placeholder);
                parts.push(value);
            }
            Widget::TextArea {
                placeholder, value, ..
            } => {
                parts.push(placeholder);
                parts.push(value);
            }
            Widget::Select {
                options,
                placeholder,
                ..
            } => {
                parts.push(placeholder);
                for o in options {
                    parts.push(o);
                }
            }
            Widget::Label { text } => parts.push(text),
            Widget::Image { alt, .. } => parts.push(alt),
            Widget::Icon { name, .. } => parts.push(name),
            Widget::Tabs { labels, .. } => {
                for l in labels {
                    parts.push(l);
                }
            }
            Widget::ProgressBar { label, .. } => {
                if let Some(l) = label {
                    parts.push(l);
                }
            }
            Widget::Badge { text, .. } => parts.push(text),
            Widget::Chip { text, .. } => parts.push(text),
            Widget::TreeView { items, .. } | Widget::ListView { items } => {
                for i in items {
                    parts.push(i);
                }
            }
            Widget::Breadcrumb { segments, .. } => {
                for s in segments {
                    parts.push(s);
                }
            }
            Widget::MenuBar { labels } => {
                for l in labels {
                    parts.push(l);
                }
            }
            Widget::Spinner { label, .. } => {
                if let Some(l) = label {
                    parts.push(l);
                }
            }
            Widget::RichLabel { text } => parts.push(text),
            Widget::IconButton { icon, label, .. } => {
                parts.push(icon);
                parts.push(label);
            }
            Widget::Menu { items, .. } => {
                for i in items {
                    parts.push(i);
                }
            }
            Widget::Custom { type_name, .. } => parts.push(type_name),
            // Structural widgets with no user-facing text.
            Widget::VStack { .. }
            | Widget::HStack { .. }
            | Widget::ZStack
            | Widget::Spacer { .. }
            | Widget::Divider { .. }
            | Widget::ScrollView
            | Widget::SplitView { .. }
            | Widget::Panel { .. }
            | Widget::Slider { .. }
            | Widget::NumberInput { .. }
            | Widget::ColorPicker
            | Widget::Table { .. }
            | Widget::Toolbar
            | Widget::StatusBar => {}
        }
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// =============================================================================
// Tooltips (§1.20) & Form Validation (§1.21)
// =============================================================================

/// Preferred position of a widget's hover tooltip relative to the widget (§1.20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TooltipPlacement {
    #[default]
    Above,
    Below,
    Left,
    Right,
}

impl TooltipPlacement {
    /// All placements in UI picker order.
    pub const ALL: &'static [TooltipPlacement] = &[
        TooltipPlacement::Above,
        TooltipPlacement::Below,
        TooltipPlacement::Left,
        TooltipPlacement::Right,
    ];

    /// Human-readable label shown in the inspector picker.
    pub fn label(self) -> &'static str {
        match self {
            Self::Above => "Above",
            Self::Below => "Below",
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }

    /// Maps to `lumina_ui::overlay::Alignment` for Live Preview.
    pub fn to_alignment(self) -> lumina_ui::overlay::Alignment {
        match self {
            Self::Above => lumina_ui::overlay::Alignment::Top,
            Self::Below => lumina_ui::overlay::Alignment::Bottom,
            Self::Left => lumina_ui::overlay::Alignment::Start,
            Self::Right => lumina_ui::overlay::Alignment::End,
        }
    }

    /// Rust expression emitted in exported code.
    pub fn alignment_expr(self) -> &'static str {
        match self {
            Self::Above => "Alignment::Top",
            Self::Below => "Alignment::Bottom",
            Self::Left => "Alignment::Start",
            Self::Right => "Alignment::End",
        }
    }
}

fn is_default_tooltip_placement(p: &TooltipPlacement) -> bool {
    *p == TooltipPlacement::Above
}

/// Hover tooltip configuration attached to any widget node (§1.20).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TooltipConfig {
    /// Tooltip message text.
    pub text: String,
    /// Optional keyboard shortcut hint (e.g., `"⌘S"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// Preferred placement relative to the widget.
    #[serde(default, skip_serializing_if = "is_default_tooltip_placement")]
    pub placement: TooltipPlacement,
}

impl TooltipConfig {
    /// Creates a tooltip with default `Above` placement and no shortcut hint.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            shortcut: None,
            placement: TooltipPlacement::Above,
        }
    }

    /// Returns `true` when the tooltip carries non-blank message text.
    pub fn is_active(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

/// When an input widget runs its validation rules (§1.21).
#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationTrigger {
    OnChange,
    #[default]
    OnBlur,
    OnSubmit,
}

impl ValidationTrigger {
    /// All triggers in inspector picker order.
    pub const ALL: &'static [ValidationTrigger] = &[
        ValidationTrigger::OnChange,
        ValidationTrigger::OnBlur,
        ValidationTrigger::OnSubmit,
    ];

    /// Human-readable label shown in the inspector picker.
    pub fn label(self) -> &'static str {
        match self {
            Self::OnChange => "On Change",
            Self::OnBlur => "On Blur",
            Self::OnSubmit => "On Submit",
        }
    }

    /// Maps to `lumina_ui::ValidationTrigger` for Live Preview.
    pub fn to_ui(self) -> lumina_ui::ValidationTrigger {
        match self {
            Self::OnChange => lumina_ui::ValidationTrigger::OnChange,
            Self::OnBlur => lumina_ui::ValidationTrigger::OnBlur,
            Self::OnSubmit => lumina_ui::ValidationTrigger::OnSubmit,
        }
    }

    /// Rust expression emitted in exported code.
    pub fn rust_expr(self) -> &'static str {
        match self {
            Self::OnChange => "ValidationTrigger::OnChange",
            Self::OnBlur => "ValidationTrigger::OnBlur",
            Self::OnSubmit => "ValidationTrigger::OnSubmit",
        }
    }
}

fn is_default_validation_trigger(t: &ValidationTrigger) -> bool {
    *t == ValidationTrigger::OnBlur
}

/// Condition evaluated by a [`ValidationRule`] (§1.21).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ValidationType {
    /// Field must not be empty.
    Required,
    /// Minimum character count.
    MinLength { min: usize },
    /// Maximum character count.
    MaxLength { max: usize },
    /// Regular expression pattern (validated via `regex-lite`).
    Pattern { pattern: String },
    /// Built-in email format check.
    Email,
    /// Built-in HTTP/HTTPS URL format check.
    Url,
    /// Inclusive numeric range (typically for `NumberInput`).
    Range { min: f64, max: f64 },
}

impl ValidationType {
    /// Picker labels in display order (matches [`Self::from_picker_index`]).
    pub const PICKER_LABELS: &'static [&'static str] = &[
        "Required",
        "Min Length",
        "Max Length",
        "Pattern (Regex)",
        "Email",
        "URL",
        "Range",
    ];

    /// Index into [`Self::PICKER_LABELS`].
    pub fn picker_index(&self) -> usize {
        match self {
            Self::Required => 0,
            Self::MinLength { .. } => 1,
            Self::MaxLength { .. } => 2,
            Self::Pattern { .. } => 3,
            Self::Email => 4,
            Self::Url => 5,
            Self::Range { .. } => 6,
        }
    }

    /// Constructs a default variant for the given picker index.
    pub fn from_picker_index(idx: usize) -> Self {
        match idx {
            0 => Self::Required,
            1 => Self::MinLength { min: 3 },
            2 => Self::MaxLength { max: 100 },
            3 => Self::Pattern {
                pattern: String::new(),
            },
            4 => Self::Email,
            5 => Self::Url,
            6 => Self::Range {
                min: 0.0,
                max: 100.0,
            },
            _ => Self::Required,
        }
    }

    /// Sensible default error message when a designer adds a new rule of this kind.
    pub fn default_message(&self) -> String {
        match self {
            Self::Required => "This field is required".to_string(),
            Self::MinLength { min } => format!(
                "Must be at least {min} character{}",
                if *min == 1 { "" } else { "s" }
            ),
            Self::MaxLength { max } => format!(
                "Must be at most {max} character{}",
                if *max == 1 { "" } else { "s" }
            ),
            Self::Pattern { .. } => "Does not match required format".to_string(),
            Self::Email => "Please enter a valid email address".to_string(),
            Self::Url => "Please enter a valid URL".to_string(),
            Self::Range { min, max } => format!("Must be between {min} and {max}"),
        }
    }
}

/// A single form validation rule attached to an input widget (§1.21).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationRule {
    pub rule: ValidationType,
    pub message: String,
}

impl ValidationRule {
    /// Creates a rule with the given condition and custom error message.
    pub fn new(rule: ValidationType, message: impl Into<String>) -> Self {
        Self {
            rule,
            message: message.into(),
        }
    }

    /// Creates a rule with the condition's default error message.
    pub fn with_default_message(rule: ValidationType) -> Self {
        let message = rule.default_message();
        Self { rule, message }
    }

    /// Converts into `lumina_ui::FieldRule` for live evaluation.
    pub fn to_field_rule(&self) -> lumina_ui::FieldRule {
        match &self.rule {
            ValidationType::Required => lumina_ui::FieldRule::required(&self.message),
            ValidationType::MinLength { min } => {
                lumina_ui::FieldRule::min_length(*min, &self.message)
            }
            ValidationType::MaxLength { max } => {
                lumina_ui::FieldRule::max_length(*max, &self.message)
            }
            ValidationType::Pattern { pattern } => {
                lumina_ui::FieldRule::pattern(pattern, &self.message)
            }
            ValidationType::Email => lumina_ui::FieldRule::email(&self.message),
            ValidationType::Url => lumina_ui::FieldRule::url(&self.message),
            ValidationType::Range { min, max } => {
                lumina_ui::FieldRule::range(*min, *max, &self.message)
            }
        }
    }
}

// =============================================================================
// Accessibility Metadata (Phase 4)
// =============================================================================

/// Explicit semantic accessibility role override authored on a widget node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibleRole {
    Button,
    Link,
    Heading1,
    Heading2,
    Heading3,
    Group,
    Navigation,
    Main,
    Search,
    Alert,
    Status,
    Image,
    List,
    Dialog,
}

impl AccessibleRole {
    pub const ALL: [Self; 14] = [
        Self::Button,
        Self::Link,
        Self::Heading1,
        Self::Heading2,
        Self::Heading3,
        Self::Group,
        Self::Navigation,
        Self::Main,
        Self::Search,
        Self::Alert,
        Self::Status,
        Self::Image,
        Self::List,
        Self::Dialog,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Button => "Button",
            Self::Link => "Link",
            Self::Heading1 => "Heading (H1)",
            Self::Heading2 => "Heading (H2)",
            Self::Heading3 => "Heading (H3)",
            Self::Group => "Group / Region",
            Self::Navigation => "Navigation",
            Self::Main => "Main",
            Self::Search => "Search",
            Self::Alert => "Alert",
            Self::Status => "Status",
            Self::Image => "Image",
            Self::List => "List",
            Self::Dialog => "Dialog",
        }
    }

    pub const fn spoken_name(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Link => "link",
            Self::Heading1 => "heading level 1",
            Self::Heading2 => "heading level 2",
            Self::Heading3 => "heading level 3",
            Self::Group => "group",
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Search => "search",
            Self::Alert => "alert",
            Self::Status => "status",
            Self::Image => "image",
            Self::List => "list",
            Self::Dialog => "dialog",
        }
    }

    pub const fn to_lumina_role(self) -> lumina::Role {
        match self {
            Self::Button => lumina::Role::Button,
            Self::Link => lumina::Role::Link,
            Self::Heading1 => lumina::Role::Heading { level: 1 },
            Self::Heading2 => lumina::Role::Heading { level: 2 },
            Self::Heading3 => lumina::Role::Heading { level: 3 },
            Self::Group => lumina::Role::Group,
            Self::Navigation => lumina::Role::Navigation,
            Self::Main => lumina::Role::Main,
            Self::Search => lumina::Role::Search,
            Self::Alert => lumina::Role::Alert,
            Self::Status => lumina::Role::Status,
            Self::Image => lumina::Role::Image,
            Self::List => lumina::Role::List,
            Self::Dialog => lumina::Role::Dialog,
        }
    }

    pub const fn rust_expr(self) -> &'static str {
        match self {
            Self::Button => "lumina::Role::Button",
            Self::Link => "lumina::Role::Link",
            Self::Heading1 => "lumina::Role::Heading { level: 1 }",
            Self::Heading2 => "lumina::Role::Heading { level: 2 }",
            Self::Heading3 => "lumina::Role::Heading { level: 3 }",
            Self::Group => "lumina::Role::Group",
            Self::Navigation => "lumina::Role::Navigation",
            Self::Main => "lumina::Role::Main",
            Self::Search => "lumina::Role::Search",
            Self::Alert => "lumina::Role::Alert",
            Self::Status => "lumina::Role::Status",
            Self::Image => "lumina::Role::Image",
            Self::List => "lumina::Role::List",
            Self::Dialog => "lumina::Role::Dialog",
        }
    }

    /// Whether this role represents an interactive control that should be reachable by keyboard.
    pub const fn is_interactive(self) -> bool {
        matches!(self, Self::Button | Self::Link)
    }
}

/// Optional accessibility attributes authored on a [`WidgetNode`].
///
/// Serialized sparsely (`skip_serializing_if = "AccessibilityConfig::is_empty"`)
/// so untouched widgets add zero bytes to `.lumina` files and zero tokens to
/// generated Rust code.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessibilityConfig {
    /// Accessible name read by screen readers (overrides inferred label).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Extended description read after the role and state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Explicit semantic role override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AccessibleRole>,
    /// Hide decorative elements from the accessibility tree.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// Opt a non-natively-focusable element (e.g. a clickable card) into Tab order.
    #[serde(default, skip_serializing_if = "is_false")]
    pub focusable: bool,
}

impl AccessibilityConfig {
    pub fn is_empty(&self) -> bool {
        self.label.as_deref().is_none_or(|s| s.trim().is_empty())
            && self
                .description
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
            && self.role.is_none()
            && !self.hidden
            && !self.focusable
    }

    pub fn effective_label(&self) -> Option<&str> {
        self.label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub fn effective_description(&self) -> Option<&str> {
        self.description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

// =============================================================================
// Widget Node
// =============================================================================

/// A node in the widget tree. The fundamental building block of every design.
///
/// Each node has a unique ID, a widget type with its properties, optional
/// style overrides, named event bindings, and ordered children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WidgetNode {
    /// Unique identifier for this node.
    pub id: NodeId,

    /// Widget type and type-specific properties.
    pub widget: Widget,

    /// Optional user-assigned name for this node (shown in tree/inspector).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,

    /// Whether this node is locked (cannot be moved/resized on canvas).
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,

    /// Whether this node is hidden (not rendered on canvas).
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,

    /// Common style overrides (dimensions, colors, spacing, etc.).
    #[serde(default, skip_serializing_if = "NodeStyle::is_empty")]
    pub style: NodeStyle,

    /// Repeater binding — marks this container as iterating over a collection.
    ///
    /// When set, children are treated as a template stamped out once per item.
    /// Only meaningful on container widgets (VStack, HStack, ScrollView, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeater: Option<RepeaterBinding>,

    /// Data-bound property expressions (§1.13): property key (e.g. `"text"`,
    /// `"value"`, `"checked"`) mapped to an item field expression (e.g.
    /// `"item.name"`). Only meaningful inside a repeater template; unbound
    /// properties fall back to the static fields on `widget`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,

    /// Optional hover tooltip configuration (§1.20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<TooltipConfig>,

    /// Explicit accessibility role, label, description, and focusability (Phase 4).
    #[serde(default, skip_serializing_if = "AccessibilityConfig::is_empty")]
    pub accessibility: AccessibilityConfig,

    /// Form validation rules (§1.21). Only meaningful on input widgets
    /// (`TextInput`, `TextArea`, `NumberInput`, `Select`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub validation: Vec<ValidationRule>,

    /// When validation rules run for this input (§1.21). Defaults to `OnBlur`.
    #[serde(default, skip_serializing_if = "is_default_validation_trigger")]
    pub validation_trigger: ValidationTrigger,

    /// Named event bindings: event name -> action (a named handler or navigation).
    ///
    /// For example: `{ "on_click": { "type": "handler", "name": "SaveClicked" } }`
    /// maps this widget's click event to the `crate::app::save_clicked` handler in
    /// generated code. Or: `{ "on_click": { "type": "navigate_to", "screen": "Dashboard" } }`
    /// navigates to the Dashboard screen.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, EventAction>,

    /// Ordered child nodes (for containers like VStack, Panel, etc.).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<WidgetNode>,

    /// Named visual states — complete alternate subtrees that replace this node
    /// at runtime based on application state (§1.16). The node itself is the
    /// implicit `Default` state.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, WidgetNode>,

    /// Per-size-class sparse responsive overrides (`Compact` / `Regular` /
    /// `Expanded`, §1.10). Layered on top of this node's base properties.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub responsive: BTreeMap<ResponsiveSizeClass, ResponsiveOverride>,
}

// =============================================================================
// Responsive Breakpoints, Overrides & Artboards (§1.10)
// =============================================================================

/// Horizontal viewport size class aligned with `lumina_ui::SizeClass` (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResponsiveSizeClass {
    /// Narrow viewport (phone portrait, narrow window). Below `compact` px.
    Compact,
    /// Medium viewport (tablet, half-screen, standard desktop). `compact..expanded`.
    Regular,
    /// Wide viewport (full desktop). At or above `expanded` px.
    Expanded,
}

impl ResponsiveSizeClass {
    /// All three size classes in ascending width order.
    pub const ALL: [Self; 3] = [Self::Compact, Self::Regular, Self::Expanded];

    /// Human-readable label shown in the Inspector, Canvas, and Preview.
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Regular => "Regular",
            Self::Expanded => "Expanded",
        }
    }

    /// Short compact badge label for narrow pills and layers badges.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Regular => "Regular",
            Self::Expanded => "Expanded",
        }
    }

    /// Rust `lumina_ui::SizeClass` variant path emitted by codegen.
    pub fn rust_variant(self) -> &'static str {
        match self {
            Self::Compact => "SizeClass::Compact",
            Self::Regular => "SizeClass::Regular",
            Self::Expanded => "SizeClass::Expanded",
        }
    }

    /// Converts to `lumina_ui::SizeClass`.
    pub fn to_lumina_size_class(self) -> lumina_ui::SizeClass {
        match self {
            Self::Compact => lumina_ui::SizeClass::Compact,
            Self::Regular => lumina_ui::SizeClass::Regular,
            Self::Expanded => lumina_ui::SizeClass::Expanded,
        }
    }
}

/// Project-level responsive breakpoint thresholds in logical pixels (§1.10).
///
/// Mirrors `lumina_ui::Breakpoints` (`compact: 600.0`, `expanded: 1024.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ProjectBreakpoints {
    /// Width strictly below which layout is [`ResponsiveSizeClass::Compact`].
    #[serde(default = "default_compact_breakpoint")]
    pub compact: f32,
    /// Width at or above which layout is [`ResponsiveSizeClass::Expanded`].
    #[serde(default = "default_expanded_breakpoint")]
    pub expanded: f32,
}

fn default_compact_breakpoint() -> f32 {
    ProjectBreakpoints::DEFAULT_COMPACT
}

fn default_expanded_breakpoint() -> f32 {
    ProjectBreakpoints::DEFAULT_EXPANDED
}

impl Default for ProjectBreakpoints {
    fn default() -> Self {
        Self {
            compact: Self::DEFAULT_COMPACT,
            expanded: Self::DEFAULT_EXPANDED,
        }
    }
}

impl ProjectBreakpoints {
    /// Default `Compact` upper threshold (matches `lumina_ui::Breakpoints::default()`).
    pub const DEFAULT_COMPACT: f32 = 600.0;
    /// Default `Expanded` lower threshold (matches `lumina_ui::Breakpoints::default()`).
    pub const DEFAULT_EXPANDED: f32 = 1024.0;

    /// Returns `true` when thresholds equal `lumina-ui`'s built-in defaults (600 / 1024).
    pub fn is_default(&self) -> bool {
        (self.compact - Self::DEFAULT_COMPACT).abs() <= f32::EPSILON
            && (self.expanded - Self::DEFAULT_EXPANDED).abs() <= f32::EPSILON
    }

    /// Classifies a logical viewport width into its [`ResponsiveSizeClass`].
    pub fn classify(&self, width: f32) -> ResponsiveSizeClass {
        if width < self.compact {
            ResponsiveSizeClass::Compact
        } else if width >= self.expanded {
            ResponsiveSizeClass::Expanded
        } else {
            ResponsiveSizeClass::Regular
        }
    }

    /// Human-readable pixel range label for `class` (e.g. `"< 600px"`).
    pub fn range_label(&self, class: ResponsiveSizeClass) -> String {
        let c = self.compact.round() as i32;
        let e = self.expanded.round() as i32;
        match class {
            ResponsiveSizeClass::Compact => format!("< {c}px"),
            ResponsiveSizeClass::Regular => format!("{c}\u{2013}{}px", e.saturating_sub(1)),
            ResponsiveSizeClass::Expanded => format!("\u{2265} {e}px"),
        }
    }
}

/// Stack / container orientation override for responsive layouts (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StackDirection {
    Vertical,
    Horizontal,
}

impl StackDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Vertical => "Vertical",
            Self::Horizontal => "Horizontal",
        }
    }
}

/// Sparse per-size-class overrides applied on top of a [`WidgetNode`]'s base properties (§1.10).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ResponsiveOverride {
    /// Override visibility at this size class (`Some(true)` hides, `Some(false)` forces visible).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Override layout axis (`VStack` ↔ `HStack`, or `vertical` on `SplitView` / `Divider`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<StackDirection>,
    /// Override stack gap (`VStack` / `HStack`) in logical pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<f32>,
    /// Override `SplitView` split ratio (0.0–1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_ratio: Option<f32>,
    /// Sparse `NodeStyle` fields overriding the base style at this size class.
    #[serde(default, skip_serializing_if = "NodeStyle::is_empty")]
    pub style: NodeStyle,
}

impl ResponsiveOverride {
    /// Returns `true` when no field in this override is set.
    pub fn is_empty(&self) -> bool {
        self.hidden.is_none()
            && self.direction.is_none()
            && self.gap.is_none()
            && self.split_ratio.is_none()
            && self.style.is_empty()
    }

    /// Returns `true` when any structural layout property (`direction`, `gap`, `split_ratio`) is overridden.
    pub fn has_layout_override(&self) -> bool {
        self.direction.is_some() || self.gap.is_some() || self.split_ratio.is_some()
    }
}

/// Category for built-in and custom device artboard presets (§1.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceCategory {
    Phone,
    Tablet,
    Desktop,
    Custom,
}

impl DeviceCategory {
    pub const BUILTIN: [Self; 3] = [Self::Phone, Self::Tablet, Self::Desktop];

    pub fn label(self) -> &'static str {
        match self {
            Self::Phone => "Phone",
            Self::Tablet => "Tablet",
            Self::Desktop => "Desktop",
            Self::Custom => "Custom",
        }
    }
}

/// A built-in device viewport preset in logical points (§1.10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DevicePreset {
    pub name: &'static str,
    pub category: DeviceCategory,
    pub width: f32,
    pub height: f32,
}

/// The three quick-access artboard size presets shown directly in the Inspector.
pub const QUICK_SCREEN_PRESETS: &[DevicePreset] = &[
    DevicePreset {
        name: "Desktop",
        category: DeviceCategory::Desktop,
        width: 880.0,
        height: 620.0,
    },
    DevicePreset {
        name: "Wide",
        category: DeviceCategory::Desktop,
        width: 1280.0,
        height: 800.0,
    },
    DevicePreset {
        name: "Mobile",
        category: DeviceCategory::Phone,
        width: 390.0,
        height: 844.0,
    },
];

/// Full catalog of built-in device presets organized by category (§1.10).
pub const DEVICE_PRESETS: &[DevicePreset] = &[
    // Phone
    DevicePreset {
        name: "Mobile",
        category: DeviceCategory::Phone,
        width: 390.0,
        height: 844.0,
    },
    DevicePreset {
        name: "iPhone 16",
        category: DeviceCategory::Phone,
        width: 393.0,
        height: 852.0,
    },
    DevicePreset {
        name: "iPhone 16 Pro Max",
        category: DeviceCategory::Phone,
        width: 440.0,
        height: 956.0,
    },
    DevicePreset {
        name: "Pixel 9",
        category: DeviceCategory::Phone,
        width: 412.0,
        height: 924.0,
    },
    DevicePreset {
        name: "Galaxy S25",
        category: DeviceCategory::Phone,
        width: 360.0,
        height: 780.0,
    },
    // Tablet
    DevicePreset {
        name: "Pixel Tablet",
        category: DeviceCategory::Tablet,
        width: 800.0,
        height: 1280.0,
    },
    DevicePreset {
        name: "iPad",
        category: DeviceCategory::Tablet,
        width: 820.0,
        height: 1180.0,
    },
    DevicePreset {
        name: "iPad Pro 13\"",
        category: DeviceCategory::Tablet,
        width: 1032.0,
        height: 1376.0,
    },
    // Desktop
    DevicePreset {
        name: "Desktop",
        category: DeviceCategory::Desktop,
        width: 880.0,
        height: 620.0,
    },
    DevicePreset {
        name: "Wide",
        category: DeviceCategory::Desktop,
        width: 1280.0,
        height: 800.0,
    },
    DevicePreset {
        name: "1366\u{00D7}768",
        category: DeviceCategory::Desktop,
        width: 1366.0,
        height: 768.0,
    },
    DevicePreset {
        name: "MacBook Air 13\"",
        category: DeviceCategory::Desktop,
        width: 1470.0,
        height: 956.0,
    },
    DevicePreset {
        name: "1920\u{00D7}1080",
        category: DeviceCategory::Desktop,
        width: 1920.0,
        height: 1080.0,
    },
    DevicePreset {
        name: "2560\u{00D7}1440",
        category: DeviceCategory::Desktop,
        width: 2560.0,
        height: 1440.0,
    },
];

/// User-defined custom device preset persisted per project (§1.10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomPreset {
    pub name: String,
    pub width: f32,
    pub height: f32,
}

/// A named viewport artboard rendered on the Design canvas (§1.10).
///
/// Multiple artboards render the same active screen simultaneously at different
/// dimensions, each resolving its own [`ResponsiveSizeClass`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Artboard {
    /// Stable unique identifier for this artboard.
    pub id: String,
    /// Display name shown above the artboard frame (e.g. `"iPhone 16"`, `"Desktop"`).
    pub name: String,
    /// Viewport width in logical points.
    pub width: f32,
    /// Viewport height in logical points.
    pub height: f32,
    /// Optional subtle device bezel chrome around the artboard frame.
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_bezel: bool,
    /// Optional manually dragged `[x, y]` world position on the canvas.
    /// `None` uses horizontal row auto-arrangement with `Project::artboard_gap`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
}

impl Artboard {
    /// Creates a new artboard with a fresh unique ID.
    pub fn new(name: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            width,
            height,
            show_bezel: false,
            position: None,
        }
    }

    /// Creates an artboard from a built-in [`DevicePreset`].
    pub fn from_preset(preset: &DevicePreset) -> Self {
        let mut ab = Self::new(preset.name, preset.width, preset.height);
        ab.show_bezel = preset.category == DeviceCategory::Phone;
        ab
    }

    /// Swaps width and height (portrait ↔ landscape).
    pub fn flip_orientation(&mut self) {
        std::mem::swap(&mut self.width, &mut self.height);
    }

    /// Returns `true` when width exceeds height.
    pub fn is_landscape(&self) -> bool {
        self.width > self.height
    }
}

/// Default horizontal gap between side-by-side artboards on the canvas (logical px).
pub const DEFAULT_ARTBOARD_GAP: f32 = 64.0;

fn default_artboard_gap() -> f32 {
    DEFAULT_ARTBOARD_GAP
}

fn is_default_artboard_gap(v: &f32) -> bool {
    (*v - DEFAULT_ARTBOARD_GAP).abs() <= f32::EPSILON
}

/// Rust strict and reserved keywords (2024 edition) disallowed as node state names.
const STATE_NAME_KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn",
    "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref",
    "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe",
    "use", "where", "while", "async", "await", "abstract", "become", "box", "do", "final", "gen",
    "macro", "override", "priv", "try", "typeof", "unsized", "virtual", "yield",
];

/// Validates a node state key (§1.16).
///
/// State names become Rust enum variants in exported code, so they must be
/// valid ASCII Rust identifiers, not a Rust keyword, and not `"default"`
/// (reserved for the node's own base subtree).
pub fn validate_state_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("State name cannot be empty");
    }
    if name == "_" {
        return Err("State name cannot be `_`");
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("State name cannot be empty");
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err("State name must start with a letter or `_`");
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("State name may only contain ASCII letters, digits, and `_`");
    }
    if name.eq_ignore_ascii_case("default") {
        return Err("`default` is reserved for the node's base state");
    }
    if STATE_NAME_KEYWORDS.contains(&name) {
        return Err("State name cannot be a Rust keyword");
    }
    Ok(())
}

/// Converts a validated state key (e.g. `"loading"`, `"empty_list"`) to its
/// PascalCase Rust enum variant name (`"Loading"`, `"EmptyList"`).
pub fn state_variant_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut cap_next = true;
    let mut prev_lower_or_digit = false;
    for ch in name.chars() {
        if ch == '_' {
            cap_next = true;
            prev_lower_or_digit = false;
            continue;
        }
        if cap_next || (prev_lower_or_digit && ch.is_ascii_uppercase()) {
            out.push(ch.to_ascii_uppercase());
            cap_next = false;
        } else {
            out.push(ch.to_ascii_lowercase());
        }
        prev_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
    }
    out
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl WidgetNode {
    /// Creates a new node with the given widget type and a fresh ID.
    pub fn new(widget: Widget) -> Self {
        Self {
            id: NodeId::new(),
            widget,
            name: None,
            locked: false,
            hidden: false,
            style: NodeStyle::default(),
            repeater: None,
            bindings: BTreeMap::new(),
            tooltip: None,
            accessibility: AccessibilityConfig::default(),
            validation: Vec::new(),
            validation_trigger: ValidationTrigger::default(),
            events: BTreeMap::new(),
            children: Vec::new(),
            states: BTreeMap::new(),
            responsive: BTreeMap::new(),
        }
    }

    /// Returns the display name: user-assigned name if set, otherwise the widget type name
    /// (or custom `type_name` for unnamed `Widget::Custom` nodes).
    pub fn display_name(&self) -> &str {
        if let Some(name) = self.name.as_deref() {
            return name;
        }
        if let Widget::Custom { type_name, .. } = &self.widget
            && !type_name.trim().is_empty()
        {
            return type_name.as_str();
        }
        self.widget.type_name()
    }

    /// Finds a node by ID in the tree (immutable), searching children and state subtrees.
    pub fn find_node(&self, id: &str) -> Option<&WidgetNode> {
        if self.id.0 == id {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.find_node(id))
            .or_else(|| {
                self.states
                    .values()
                    .find_map(|variant| variant.find_node(id))
            })
    }

    /// Finds a node by ID in the tree (mutable), searching children and state subtrees.
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        if self.id.0 == id {
            return Some(self);
        }
        if let Some(found) = self
            .children
            .iter_mut()
            .find_map(|child| child.find_node_mut(id))
        {
            return Some(found);
        }
        self.states
            .values_mut()
            .find_map(|variant| variant.find_node_mut(id))
    }

    /// Finds the parent of a node by ID. Returns the parent node and the child's index.
    /// Searches inside state variant subtrees as well; returns `None` for a state variant's
    /// own root node (which lives in its owner's `states` map, not a `children` vec).
    pub fn find_parent_of(&self, id: &str) -> Option<(&WidgetNode, usize)> {
        for (i, child) in self.children.iter().enumerate() {
            if child.id.0 == id {
                return Some((self, i));
            }
            if let Some(result) = child.find_parent_of(id) {
                return Some(result);
            }
        }
        for variant in self.states.values() {
            if let Some(result) = variant.find_parent_of(id) {
                return Some(result);
            }
        }
        None
    }

    /// Finds the parent's children vec and child index for mutation, searching
    /// across children and state variant subtrees.
    pub fn find_parent_of_mut(&mut self, id: &str) -> Option<(&mut Vec<WidgetNode>, usize)> {
        // Check direct children first
        for (i, child) in self.children.iter().enumerate() {
            if child.id.0 == id {
                return Some((&mut self.children, i));
            }
        }
        // Recurse into children
        for child in &mut self.children {
            if let Some(result) = child.find_parent_of_mut(id) {
                return Some(result);
            }
        }
        // Recurse into state variant subtrees
        for variant in self.states.values_mut() {
            if let Some(result) = variant.find_parent_of_mut(id) {
                return Some(result);
            }
        }
        None
    }

    /// Removes a node by ID from the tree and returns it.
    pub fn remove_node(&mut self, id: &str) -> Option<WidgetNode> {
        if let Some((children, idx)) = self.find_parent_of_mut(id) {
            return Some(children.remove(idx));
        }
        None
    }

    /// Deep clones this subtree with fresh IDs on every node (including state subtrees).
    pub fn deep_clone(&self) -> WidgetNode {
        let mut cloned = self.clone();
        assign_fresh_ids(&mut cloned);
        cloned
    }

    /// Creates a deep clone of this node's default subtree suitable for use as a
    /// new named state variant: fresh IDs everywhere, and `states` cleared on
    /// the variant root so sibling states are not duplicated inside it.
    pub fn clone_as_state_variant(&self) -> WidgetNode {
        let mut cloned = self.clone();
        cloned.states.clear();
        assign_fresh_ids(&mut cloned);
        cloned
    }

    /// Collects all node IDs in this subtree, including every state variant subtree.
    pub fn all_ids(&self) -> Vec<String> {
        let mut ids = vec![self.id.0.clone()];
        for child in &self.children {
            ids.extend(child.all_ids());
        }
        for variant in self.states.values() {
            ids.extend(variant.all_ids());
        }
        ids
    }

    /// Returns true if the node with `id` is a descendant of this node (via
    /// children or state variant subtrees).
    pub fn is_ancestor_of(&self, id: &str) -> bool {
        for child in &self.children {
            if child.id.0 == id || child.is_ancestor_of(id) {
                return true;
            }
        }
        for variant in self.states.values() {
            if variant.id.0 == id || variant.is_ancestor_of(id) {
                return true;
            }
        }
        false
    }

    /// Returns `true` when this node has one or more named state variants (§1.16).
    pub fn has_states(&self) -> bool {
        !self.states.is_empty()
    }

    /// Returns `true` when this node defines at least one non-empty responsive override (§1.10).
    pub fn has_responsive_overrides(&self) -> bool {
        self.responsive.values().any(|ov| !ov.is_empty())
    }

    /// Returns `true` when this node has a non-empty responsive override for `class`.
    pub fn has_override_for(&self, class: ResponsiveSizeClass) -> bool {
        self.responsive.get(&class).is_some_and(|ov| !ov.is_empty())
    }

    /// Returns the responsive override for `class` if present and non-empty.
    pub fn responsive_override(&self, class: ResponsiveSizeClass) -> Option<&ResponsiveOverride> {
        self.responsive.get(&class).filter(|ov| !ov.is_empty())
    }

    /// Mutates the responsive override for `class`, inserting a default entry if
    /// absent and pruning it automatically if the closure leaves it empty.
    pub fn edit_responsive_override(
        &mut self,
        class: ResponsiveSizeClass,
        f: impl FnOnce(&mut ResponsiveOverride),
    ) {
        let entry = self.responsive.entry(class).or_default();
        f(entry);
        if entry.is_empty() {
            self.responsive.remove(&class);
        }
    }

    /// Removes all responsive overrides for `class`.
    pub fn clear_responsive_override(&mut self, class: ResponsiveSizeClass) {
        self.responsive.remove(&class);
    }

    /// Builder helper to attach a responsive override for `class`.
    pub fn with_responsive(mut self, class: ResponsiveSizeClass, ov: ResponsiveOverride) -> Self {
        if !ov.is_empty() {
            self.responsive.insert(class, ov);
        }
        self
    }

    /// Returns whether this node is hidden at `class`.
    pub fn is_hidden_at(&self, class: ResponsiveSizeClass) -> bool {
        self.responsive
            .get(&class)
            .and_then(|ov| ov.hidden)
            .unwrap_or(self.hidden)
    }

    /// Returns `true` when visibility differs across at least two size classes.
    pub fn visibility_varies_responsively(&self) -> bool {
        let c = self.is_hidden_at(ResponsiveSizeClass::Compact);
        let r = self.is_hidden_at(ResponsiveSizeClass::Regular);
        let e = self.is_hidden_at(ResponsiveSizeClass::Expanded);
        !(c == r && r == e)
    }

    /// Returns `true` when this node is hidden at all three size classes.
    pub fn is_hidden_everywhere(&self) -> bool {
        ResponsiveSizeClass::ALL
            .iter()
            .all(|&c| self.is_hidden_at(c))
    }

    /// Returns whether this node's widget supports a responsive axis override
    /// (`VStack`, `HStack`, `SplitView`, or `Divider`).
    pub fn supports_direction_override(&self) -> bool {
        matches!(
            self.widget,
            Widget::VStack { .. }
                | Widget::HStack { .. }
                | Widget::SplitView { .. }
                | Widget::Divider { .. }
        )
    }

    /// Returns whether this node's widget supports a responsive gap override (`VStack`, `HStack`).
    pub fn supports_gap_override(&self) -> bool {
        matches!(self.widget, Widget::VStack { .. } | Widget::HStack { .. })
    }

    /// Returns whether this node's widget supports a responsive split ratio override (`SplitView`).
    pub fn supports_split_ratio_override(&self) -> bool {
        matches!(self.widget, Widget::SplitView { .. })
    }

    /// Base orientation of this widget when applicable.
    pub fn base_direction(&self) -> Option<StackDirection> {
        match self.widget {
            Widget::VStack { .. } => Some(StackDirection::Vertical),
            Widget::HStack { .. } => Some(StackDirection::Horizontal),
            Widget::SplitView { vertical, .. } | Widget::Divider { vertical, .. } => {
                Some(if vertical {
                    StackDirection::Vertical
                } else {
                    StackDirection::Horizontal
                })
            }
            _ => None,
        }
    }

    /// Effective orientation at `class` when applicable.
    pub fn effective_direction(&self, class: ResponsiveSizeClass) -> Option<StackDirection> {
        let base = self.base_direction()?;
        Some(
            self.responsive
                .get(&class)
                .and_then(|ov| ov.direction)
                .unwrap_or(base),
        )
    }

    /// Effective stack gap at `class` for `VStack` / `HStack`.
    pub fn effective_gap(&self, class: ResponsiveSizeClass) -> Option<f32> {
        let base = match self.widget {
            Widget::VStack { gap } | Widget::HStack { gap } => gap,
            _ => return None,
        };
        self.responsive.get(&class).and_then(|ov| ov.gap).or(base)
    }

    /// Effective split ratio at `class` for `SplitView`.
    pub fn effective_split_ratio(&self, class: ResponsiveSizeClass) -> Option<f32> {
        let base = match self.widget {
            Widget::SplitView { ratio, .. } => ratio,
            _ => return None,
        };
        Some(
            self.responsive
                .get(&class)
                .and_then(|ov| ov.split_ratio)
                .unwrap_or(base),
        )
    }

    /// Effective [`NodeStyle`] at `class`, borrowing when no style override applies.
    pub fn effective_style(&self, class: ResponsiveSizeClass) -> std::borrow::Cow<'_, NodeStyle> {
        match self.responsive.get(&class) {
            Some(ov) if !ov.style.is_empty() => {
                std::borrow::Cow::Owned(self.style.merged_with(&ov.style))
            }
            _ => std::borrow::Cow::Borrowed(&self.style),
        }
    }

    /// Effective [`Widget`] at `class`, borrowing when no layout override applies.
    pub fn effective_widget(&self, class: ResponsiveSizeClass) -> std::borrow::Cow<'_, Widget> {
        let Some(ov) = self.responsive.get(&class) else {
            return std::borrow::Cow::Borrowed(&self.widget);
        };
        if !ov.has_layout_override() {
            return std::borrow::Cow::Borrowed(&self.widget);
        }
        match &self.widget {
            Widget::VStack { gap } => {
                let eff_gap = ov.gap.or(*gap);
                match ov.direction {
                    Some(StackDirection::Horizontal) => {
                        std::borrow::Cow::Owned(Widget::HStack { gap: eff_gap })
                    }
                    _ if ov.gap.is_some() => {
                        std::borrow::Cow::Owned(Widget::VStack { gap: eff_gap })
                    }
                    _ => std::borrow::Cow::Borrowed(&self.widget),
                }
            }
            Widget::HStack { gap } => {
                let eff_gap = ov.gap.or(*gap);
                match ov.direction {
                    Some(StackDirection::Vertical) => {
                        std::borrow::Cow::Owned(Widget::VStack { gap: eff_gap })
                    }
                    _ if ov.gap.is_some() => {
                        std::borrow::Cow::Owned(Widget::HStack { gap: eff_gap })
                    }
                    _ => std::borrow::Cow::Borrowed(&self.widget),
                }
            }
            Widget::SplitView { ratio, vertical } => {
                let eff_ratio = ov.split_ratio.unwrap_or(*ratio);
                let eff_vertical = match ov.direction {
                    Some(StackDirection::Vertical) => true,
                    Some(StackDirection::Horizontal) => false,
                    None => *vertical,
                };
                std::borrow::Cow::Owned(Widget::SplitView {
                    ratio: eff_ratio,
                    vertical: eff_vertical,
                })
            }
            Widget::Divider {
                vertical,
                thickness,
                color,
            } => {
                let eff_vertical = match ov.direction {
                    Some(StackDirection::Vertical) => true,
                    Some(StackDirection::Horizontal) => false,
                    None => *vertical,
                };
                if eff_vertical == *vertical {
                    std::borrow::Cow::Borrowed(&self.widget)
                } else {
                    std::borrow::Cow::Owned(Widget::Divider {
                        vertical: eff_vertical,
                        thickness: *thickness,
                        color: color.clone(),
                    })
                }
            }
            _ => std::borrow::Cow::Borrowed(&self.widget),
        }
    }

    /// Returns `true` if this node or any descendant (including state variants)
    /// carries at least one responsive override.
    pub fn subtree_has_responsive_overrides(&self) -> bool {
        if self.has_responsive_overrides() {
            return true;
        }
        self.children
            .iter()
            .any(WidgetNode::subtree_has_responsive_overrides)
            || self
                .states
                .values()
                .any(WidgetNode::subtree_has_responsive_overrides)
    }

    /// Resolves the active subtree for this node given `active_states` (mapping
    /// `owner_node_id -> state_name`). Returns `self` when the default state is active.
    pub fn resolve_active<'a>(
        &'a self,
        active_states: &BTreeMap<String, String>,
    ) -> &'a WidgetNode {
        if let Some(state_name) = active_states.get(&self.id.0)
            && let Some(variant) = self.states.get(state_name)
        {
            return variant;
        }
        self
    }

    /// Compares two subtrees structurally while ignoring `NodeId` values.
    /// When `ignore_root_states` is true, the root nodes' `states` maps are
    /// ignored (used to detect whether a state variant was modified from default).
    pub fn structurally_eq_ignoring_ids(
        &self,
        other: &WidgetNode,
        ignore_root_states: bool,
    ) -> bool {
        if self.widget != other.widget
            || self.name != other.name
            || self.locked != other.locked
            || self.hidden != other.hidden
            || self.style != other.style
            || self.repeater != other.repeater
            || self.bindings != other.bindings
            || self.tooltip != other.tooltip
            || self.validation != other.validation
            || self.validation_trigger != other.validation_trigger
            || self.events != other.events
            || self.responsive != other.responsive
            || self.children.len() != other.children.len()
        {
            return false;
        }
        if !ignore_root_states {
            if self.states.len() != other.states.len() {
                return false;
            }
            for ((k1, v1), (k2, v2)) in self.states.iter().zip(other.states.iter()) {
                if k1 != k2 || !v1.structurally_eq_ignoring_ids(v2, false) {
                    return false;
                }
            }
        }
        self.children
            .iter()
            .zip(other.children.iter())
            .all(|(a, b)| a.structurally_eq_ignoring_ids(b, false))
    }

    /// Returns `true` if the named state variant differs structurally from this
    /// node's default subtree (ignoring `NodeId`s and the owner's `states` map).
    pub fn is_state_modified(&self, state_name: &str) -> bool {
        self.states
            .get(state_name)
            .is_some_and(|variant| !self.structurally_eq_ignoring_ids(variant, true))
    }

    /// If `id` is the root of one of a node's named states, returns `(owner, state_name)`.
    pub fn find_state_root_owner(&self, id: &str) -> Option<(&WidgetNode, &str)> {
        for (name, variant) in &self.states {
            if variant.id.0 == id {
                return Some((self, name.as_str()));
            }
            if let Some(found) = variant.find_state_root_owner(id) {
                return Some(found);
            }
        }
        for child in &self.children {
            if let Some(found) = child.find_state_root_owner(id) {
                return Some(found);
            }
        }
        None
    }

    /// Returns the outer-to-inner chain of `(owner_node, state_name)` state
    /// boundaries that enclose `id` (including when `id` is a state variant root).
    pub fn state_ancestry(&self, id: &str) -> Vec<(&WidgetNode, &str)> {
        let mut chain = Vec::new();
        self.collect_state_ancestry(id, &mut chain);
        chain
    }

    fn collect_state_ancestry<'a>(
        &'a self,
        id: &str,
        chain: &mut Vec<(&'a WidgetNode, &'a str)>,
    ) -> bool {
        if self.id.0 == id {
            return true;
        }
        for child in &self.children {
            if child.collect_state_ancestry(id, chain) {
                return true;
            }
        }
        for (name, variant) in &self.states {
            let start = chain.len();
            chain.push((self, name.as_str()));
            if variant.collect_state_ancestry(id, chain) {
                return true;
            }
            chain.truncate(start);
        }
        false
    }

    /// Returns the innermost `(owner_node, state_name)` containing `id`, if `id`
    /// lives inside a named state variant (either as its root or as a descendant).
    pub fn find_state_owner(&self, id: &str) -> Option<(&WidgetNode, &str)> {
        self.state_ancestry(id).pop()
    }

    /// Returns how many state-variant boundaries enclose `id` (`0` = default tree).
    pub fn state_nesting_depth(&self, id: &str) -> usize {
        self.state_ancestry(id).len()
    }

    /// Attaches a named state variant subtree (§1.16).
    pub fn with_state(mut self, name: impl Into<String>, subtree: WidgetNode) -> Self {
        self.states.insert(name.into(), subtree);
        self
    }

    // ── Builder methods ────────────────────────────────────────────────

    /// Sets a user-assigned name.
    pub fn with_name(mut self, name: &str) -> Self {
        self.name = Some(name.to_string());
        self
    }

    /// Sets the locked flag.
    pub fn with_locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// Sets the hidden flag.
    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    /// Appends a child node.
    pub fn with_child(mut self, child: WidgetNode) -> Self {
        self.children.push(child);
        self
    }

    /// Sets the children.
    pub fn with_children(mut self, children: Vec<WidgetNode>) -> Self {
        self.children = children;
        self
    }

    /// Sets a repeater binding on this container node.
    pub fn with_repeater(mut self, repeater: RepeaterBinding) -> Self {
        self.repeater = Some(repeater);
        self
    }

    /// Binds a widget property key (e.g., `"text"`, `"value"`) to an item
    /// expression (e.g., `"item.name"`) inside a repeater template (§1.13).
    pub fn with_binding(mut self, prop: impl Into<String>, expr: impl Into<String>) -> Self {
        self.bindings.insert(prop.into(), expr.into());
        self
    }

    /// Returns the innermost enclosing ancestor's [`RepeaterBinding`] for
    /// `target_id` (excluding `target_id` itself, since a repeater container is
    /// not inside its own template).
    pub fn ancestor_repeater(&self, target_id: &str) -> Option<&RepeaterBinding> {
        self.find_ancestor_repeater(target_id, None)
    }

    fn find_ancestor_repeater<'a>(
        &'a self,
        target_id: &str,
        current: Option<&'a RepeaterBinding>,
    ) -> Option<&'a RepeaterBinding> {
        if self.id.0 == target_id {
            return current;
        }
        let next = self.repeater.as_ref().or(current);
        for child in &self.children {
            if let Some(found) = child.find_ancestor_repeater(target_id, next) {
                return Some(found);
            }
        }
        for variant in self.states.values() {
            if let Some(found) = variant.find_ancestor_repeater(target_id, current) {
                return Some(found);
            }
        }
        None
    }

    /// Adds a named-handler event binding.
    pub fn with_event(mut self, event: &str, handler: &str) -> Self {
        self.events
            .insert(event.to_string(), EventAction::handler(handler));
        self
    }

    /// Adds a navigation event binding.
    pub fn with_navigation(mut self, event: &str, screen: &str) -> Self {
        self.events
            .insert(event.to_string(), EventAction::navigate_to(screen));
        self
    }

    /// Sets style overrides.
    pub fn with_style(mut self, style: NodeStyle) -> Self {
        self.style = style;
        self
    }

    /// Attaches a hover tooltip configuration (§1.20).
    pub fn with_tooltip(mut self, tooltip: TooltipConfig) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Attaches form validation rules (§1.21).
    pub fn with_validation(mut self, rules: Vec<ValidationRule>) -> Self {
        self.validation = rules;
        self
    }

    /// Sets the form validation trigger (§1.21).
    pub fn with_validation_trigger(mut self, trigger: ValidationTrigger) -> Self {
        self.validation_trigger = trigger;
        self
    }

    /// Returns `true` if this node has an active (non-blank) tooltip.
    pub fn has_tooltip(&self) -> bool {
        self.tooltip.as_ref().is_some_and(TooltipConfig::is_active)
    }

    /// Returns `true` if this node has any explicit accessibility overrides.
    pub fn has_accessibility(&self) -> bool {
        !self.accessibility.is_empty()
    }

    /// Sets an explicit accessible label on this node (Phase 4).
    pub fn with_a11y_label(mut self, label: impl Into<String>) -> Self {
        self.accessibility.label = Some(label.into());
        self
    }

    /// Sets an explicit semantic accessibility role on this node (Phase 4).
    pub fn with_a11y_role(mut self, role: AccessibleRole) -> Self {
        self.accessibility.role = Some(role);
        self
    }

    /// Sets an explicit accessibility description on this node (Phase 4).
    pub fn with_a11y_description(mut self, description: impl Into<String>) -> Self {
        self.accessibility.description = Some(description.into());
        self
    }

    /// Marks this node as decorative / hidden from assistive technology (Phase 4).
    pub fn with_a11y_hidden(mut self, hidden: bool) -> Self {
        self.accessibility.hidden = hidden;
        self
    }

    /// Opts a non-natively-focusable node into keyboard Tab traversal (Phase 4).
    pub fn with_a11y_focusable(mut self, focusable: bool) -> Self {
        self.accessibility.focusable = focusable;
        self
    }

    /// Returns `true` if this node is a validatable input with at least one rule.
    pub fn has_validation(&self) -> bool {
        self.widget.supports_validation() && !self.validation.is_empty()
    }
}

/// Recursively assigns fresh IDs to every node in the subtree (including state subtrees).
fn assign_fresh_ids(node: &mut WidgetNode) {
    node.id = NodeId::new();
    for child in &mut node.children {
        assign_fresh_ids(child);
    }
    for variant in node.states.values_mut() {
        assign_fresh_ids(variant);
    }
}

// =============================================================================
// Screen
// =============================================================================

/// A named screen in the project — one page/view of the app.
///
/// Each screen has its own widget tree root. The project contains one or more
/// screens, and navigation events (`EventAction::NavigateTo`) switch between them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// Screen name (used in navigation references and generated code).
    pub name: String,

    /// The root widget tree for this screen.
    pub root: WidgetNode,

    /// Whether this is the start screen (shown on app launch).
    #[serde(default)]
    pub is_start: bool,

    /// Viewport width in logical pixels.
    #[serde(default = "default_screen_width")]
    pub width: f32,

    /// Viewport height in logical pixels.
    #[serde(default = "default_screen_height")]
    pub height: f32,

    /// Optional manually dragged card position `[x, y]` in the Flow graph view.
    /// `None` uses the deterministic BFS auto-layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_position: Option<[f32; 2]>,

    /// Presentation style for this screen (`Replace` = full page, others = overlay §1.14).
    #[serde(default, skip_serializing_if = "ScreenPresentation::is_replace")]
    pub presentation: ScreenPresentation,

    /// Whether tapping the dimmed backdrop dismisses this overlay screen.
    /// `None` uses the presentation style's default (`true` for Modal/Sheet/Drawer,
    /// `false` for Fullscreen).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dismiss_on_backdrop: Option<bool>,

    /// Design-time only: which screen renders dimmed underneath this overlay on
    /// the canvas. `None` defaults to the project's start screen. Not exported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_underneath: Option<String>,
}

fn default_screen_width() -> f32 {
    480.0
}

fn default_screen_height() -> f32 {
    720.0
}

impl Screen {
    /// Creates a new screen with the given name and an empty VStack root.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            root: WidgetNode::new(Widget::VStack { gap: Some(8.0) }),
            is_start: false,
            width: default_screen_width(),
            height: default_screen_height(),
            flow_position: None,
            presentation: ScreenPresentation::Replace,
            dismiss_on_backdrop: None,
            preview_underneath: None,
        }
    }

    /// Creates a new start screen.
    pub fn start(name: &str) -> Self {
        Self {
            is_start: true,
            ..Self::new(name)
        }
    }

    /// Creates a new overlay screen with the given [`ScreenPresentation`] and a
    /// sensible starter widget tree (header with title + Dismiss button + body).
    pub fn new_overlay(name: &str, presentation: ScreenPresentation) -> Self {
        let mut close_btn = WidgetNode::new(Widget::Button {
            text: "Close".to_string(),
            variant: ButtonVariant::Ghost,
            icon: None,
        })
        .with_name("Close Button");
        close_btn
            .events
            .insert("on_click".to_string(), EventAction::dismiss_overlay());

        let header = WidgetNode::new(Widget::HStack { gap: Some(8.0) })
            .with_name("Overlay Header")
            .with_style(NodeStyle {
                width: Some(Dimension::Percent(100.0)),
                ..Default::default()
            })
            .with_children(vec![
                WidgetNode::new(Widget::Label {
                    text: name.to_string(),
                })
                .with_name("Title")
                .with_style(NodeStyle {
                    font_weight: Some(FontWeight::Bold),
                    text_tier: Some(TextTier::Subheading),
                    ..Default::default()
                }),
                WidgetNode::new(Widget::Spacer { min_size: None }),
                close_btn,
            ]);

        let body = WidgetNode::new(Widget::Label {
            text: "Add overlay content here.".to_string(),
        })
        .with_name("Description")
        .with_style(NodeStyle {
            text_tier: Some(TextTier::Body),
            ..Default::default()
        });

        let root = match &presentation {
            ScreenPresentation::Sheet { .. } => WidgetNode::new(Widget::VStack { gap: Some(12.0) })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Uniform(16.0)),
                    ..Default::default()
                })
                .with_children(vec![header, body]),
            _ => WidgetNode::new(Widget::Panel { glass: None })
                .with_style(NodeStyle {
                    width: Some(Dimension::Percent(100.0)),
                    padding: Some(Edges::Uniform(16.0)),
                    corner_radius: Some(12.0),
                    ..Default::default()
                })
                .with_children(vec![header, body]),
        };

        Self {
            name: name.to_string(),
            root,
            is_start: false,
            width: default_screen_width(),
            height: default_screen_height(),
            flow_position: None,
            presentation,
            dismiss_on_backdrop: None,
            preview_underneath: None,
        }
    }

    /// Whether this screen is presented as an overlay (non-`Replace`).
    pub fn is_overlay(&self) -> bool {
        self.presentation.is_overlay()
    }

    /// Effective backdrop-tap dismiss policy: explicit override if set,
    /// otherwise the presentation style's default.
    pub fn effective_dismiss_on_backdrop(&self) -> bool {
        self.dismiss_on_backdrop
            .unwrap_or_else(|| self.presentation.default_dismiss_on_backdrop())
    }
}

// =============================================================================
// App Theme
// =============================================================================

/// The theme used to render canvas content (the user's app, not the builder chrome).
///
/// Controls how widgets on the canvas look — a button renders in the project's
/// chosen `lumina-ui` theme, not the builder's Studio theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    /// Frosted — light mode with glassmorphism effects.
    #[default]
    Frosted,
    /// Obsidian — dark mode with vibrancy and depth.
    Obsidian,
    /// Glass — dark mode with backdrop-blurred glass surfaces.
    Glass,
    /// Default — clean, neutral light baseline theme.
    Default,
    /// Ember — warm dark mode with tonal depth and amber accent.
    Ember,
    /// Solstice — deep indigo dark mode with sharp geometric borders.
    Solstice,
    /// Aqua — glossy blue gel controls over pinstriped light gray.
    Aqua,
    /// Aqua Graphite — desaturated graphite variant of Aqua.
    AquaGraphite,
    /// Vista — Aero glass chrome over two-tone glossy light controls.
    Vista,
    /// Vista Graphite — slate-tinted graphite variant of Vista.
    VistaGraphite,
    /// Breeze Light — KDE Plasma's flat light control language.
    BreezeLight,
    /// Breeze Dark — KDE Plasma's flat dark control language.
    BreezeDark,
    /// High Contrast — light WCAG AAA (7:1+) accessible theme.
    HighContrast,
    /// High Contrast Dark — dark WCAG AAA (7:1+) accessible theme.
    HighContrastDark,
    /// Custom theme loaded from a `.theme.toml` or `.theme.json` file stored on
    /// [`Project::custom_theme`].
    Custom,
}

/// How the exported app responds to OS light/dark appearance preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    /// Fixed to a single theme (ignores OS light/dark preference and pins the
    /// renderer's `ColorScheme` override to match).
    #[default]
    Single,
    /// Follows OS light/dark preference using paired Light and Dark themes
    /// (`ThemeContext::new(light, dark)`).
    Adaptive,
}

/// Serialization format of a custom theme file embedded in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeFileFormat {
    /// TOML document (`.theme.toml` / `.toml`).
    #[default]
    Toml,
    /// JSON document (`.theme.json` / `.json`).
    Json,
}

impl ThemeFileFormat {
    /// File extension without leading dot (`"toml"` or `"json"`).
    pub const fn ext(self) -> &'static str {
        match self {
            Self::Toml => "toml",
            Self::Json => "json",
        }
    }

    /// Relative path written inside an exported Cargo crate (`src/theme.*`).
    pub const fn export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme.toml",
            Self::Json => "src/theme.json",
        }
    }

    /// Relative path for a paired dark companion theme (`src/theme_dark.*`).
    pub const fn dark_export_rel_path(self) -> &'static str {
        match self {
            Self::Toml => "src/theme_dark.toml",
            Self::Json => "src/theme_dark.json",
        }
    }

    /// File name included from `src/main.rs` via `include_str!(...)`.
    pub const fn include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme.toml",
            Self::Json => "theme.json",
        }
    }

    /// Companion dark file name included from `src/main.rs` via `include_str!(...)`.
    pub const fn dark_include_filename(self) -> &'static str {
        match self {
            Self::Toml => "theme_dark.toml",
            Self::Json => "theme_dark.json",
        }
    }

    /// Infers format from a path extension or content prefix.
    pub fn detect(content: &str, path_hint: Option<&str>) -> Self {
        let is_json = path_hint
            .and_then(|p| p.rsplit('.').next())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            || content.trim_start().starts_with('{');
        if is_json { Self::Json } else { Self::Toml }
    }
}

/// A custom `.theme.toml` or `.theme.json` theme stored inside a project file.
///
/// Storing the authored source text preserves sparse `base = "..."` inheritance,
/// `$palette`/`$material` references, comments, and `Project: PartialEq` while
/// exporting cleanly as `src/theme.toml` or `src/theme.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectCustomTheme {
    /// Display name shown in the status bar picker.
    pub name: String,
    /// Whether [`source`](Self::source) is TOML or JSON.
    #[serde(default)]
    pub format: ThemeFileFormat,
    /// Raw TOML or JSON theme document (primary theme, or Light pole when paired).
    pub source: String,
    /// Optional paired dark-mode TOML or JSON document. When present, exported
    /// crates bundle both `src/theme.*` and `src/theme_dark.*` and wire them
    /// into `ThemeContext::new(light, dark)` so the app follows the OS scheme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_source: Option<String>,
}

impl AppTheme {
    /// All built-in app themes, in display order.
    pub const ALL: &'static [AppTheme] = &[
        AppTheme::Frosted,
        AppTheme::Obsidian,
        AppTheme::Glass,
        AppTheme::Default,
        AppTheme::Ember,
        AppTheme::Solstice,
        AppTheme::Aqua,
        AppTheme::AquaGraphite,
        AppTheme::Vista,
        AppTheme::VistaGraphite,
        AppTheme::BreezeLight,
        AppTheme::BreezeDark,
        AppTheme::HighContrast,
        AppTheme::HighContrastDark,
    ];

    /// Human-readable name for display.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Frosted => "Frosted",
            Self::Obsidian => "Obsidian",
            Self::Glass => "Glass",
            Self::Default => "Default",
            Self::Ember => "Ember",
            Self::Solstice => "Solstice",
            Self::Aqua => "Aqua",
            Self::AquaGraphite => "Aqua Graphite",
            Self::Vista => "Vista",
            Self::VistaGraphite => "Vista Graphite",
            Self::BreezeLight => "Breeze Light",
            Self::BreezeDark => "Breeze Dark",
            Self::HighContrast => "High Contrast",
            Self::HighContrastDark => "High Contrast Dark",
            Self::Custom => "Custom Theme",
        }
    }

    /// Index into [`ALL`] (or `ALL.len()` for [`Custom`](Self::Custom)).
    pub fn index(&self) -> usize {
        match self {
            Self::Custom => Self::ALL.len(),
            other => Self::ALL.iter().position(|t| t == other).unwrap_or(0),
        }
    }

    /// The light/dark color scheme corresponding to this app theme.
    pub const fn color_scheme(&self) -> lumina::ColorScheme {
        match self {
            Self::Obsidian
            | Self::Glass
            | Self::Ember
            | Self::Solstice
            | Self::BreezeDark
            | Self::HighContrastDark => lumina::ColorScheme::Dark,
            Self::Frosted
            | Self::Default
            | Self::Aqua
            | Self::AquaGraphite
            | Self::Vista
            | Self::VistaGraphite
            | Self::BreezeLight
            | Self::HighContrast
            | Self::Custom => lumina::ColorScheme::Light,
        }
    }

    /// Creates an `AppTheme` from an index into [`ALL`].
    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).cloned().unwrap_or_default()
    }

    /// Creates an `AppTheme` from a status-bar picker index, accepting index
    /// `ALL.len()` as [`AppTheme::Custom`] when `has_custom` is true.
    pub fn from_picker_index(i: usize, has_custom: bool) -> Self {
        if has_custom && i == Self::ALL.len() {
            Self::Custom
        } else {
            Self::from_index(i)
        }
    }

    /// Natural dark-mode built-in companion for this theme.
    pub fn default_dark_companion(&self) -> Self {
        match self {
            Self::BreezeLight => Self::BreezeDark,
            Self::HighContrast => Self::HighContrastDark,
            Self::Obsidian
            | Self::Glass
            | Self::Ember
            | Self::Solstice
            | Self::BreezeDark
            | Self::HighContrastDark => self.clone(),
            _ => Self::Obsidian,
        }
    }

    /// Natural light-mode built-in companion for this theme.
    pub fn default_light_companion(&self) -> Self {
        match self {
            Self::BreezeDark => Self::BreezeLight,
            Self::HighContrastDark => Self::HighContrast,
            Self::Frosted
            | Self::Default
            | Self::Aqua
            | Self::AquaGraphite
            | Self::Vista
            | Self::VistaGraphite
            | Self::BreezeLight
            | Self::HighContrast => self.clone(),
            _ => Self::Frosted,
        }
    }
}

// =============================================================================
// Project
// =============================================================================

/// Schema version for the current description format.
pub const SCHEMA_VERSION: u32 = 2;

/// A complete project file containing the UI design.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    /// Schema version for migration support.
    #[serde(default = "default_version")]
    pub version: u32,

    /// Project metadata.
    pub metadata: ProjectMetadata,

    /// The screens that make up this project.
    pub screens: Vec<Screen>,

    /// The theme used to render canvas widgets (not the builder chrome).
    /// When [`appearance_mode`](Self::appearance_mode) is
    /// [`AppearanceMode::Adaptive`] and this is a built-in theme, this is the
    /// Light slot; [`dark_app_theme`](Self::dark_app_theme) holds the Dark slot.
    #[serde(default)]
    pub app_theme: AppTheme,

    /// How the exported app responds to OS light/dark appearance.
    ///
    /// New projects start as [`AppearanceMode::Adaptive`] (`Frosted` +
    /// `Obsidian`). Legacy `.lumina` files omitting this key deserialize as
    /// [`AppearanceMode::Single`] (and `read_project` promotes legacy paired
    /// custom themes with `dark_source: Some(...)` to `Adaptive`).
    #[serde(default)]
    pub appearance_mode: AppearanceMode,

    /// Optional dark-mode built-in theme paired with [`app_theme`](Self::app_theme)
    /// when [`appearance_mode`](Self::appearance_mode) is
    /// [`AppearanceMode::Adaptive`] and `app_theme != AppTheme::Custom`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark_app_theme: Option<AppTheme>,

    /// Optional custom `.theme.toml` / `.theme.json` theme bundled with the
    /// project. Active when [`app_theme`](Self::app_theme) is [`AppTheme::Custom`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_theme: Option<ProjectCustomTheme>,

    /// Remembered export settings (output crate directory).
    #[serde(default, skip_serializing_if = "ExportSettings::is_empty")]
    pub export: ExportSettings,

    /// Persisted Build & Distribute settings (bundle ID, formats, non-secret signing metadata).
    #[serde(default, skip_serializing_if = "ShipSettings::is_empty")]
    pub ship: ShipSettings,

    /// Reusable named materials authored in the Materials view.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, MaterialDef>,

    /// Default screen-to-screen transition animation for the app's
    /// `NavigationStack`. Per-binding `NavigateTo::transition` overrides take
    /// precedence.
    #[serde(default, skip_serializing_if = "NavTransitionKind::is_default")]
    pub default_transition: NavTransitionKind,

    /// Project-level toast notifications keyed by named event (§1.17).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toast_reactions: BTreeMap<String, ToastReaction>,

    /// Project-level confirmation / alert guards keyed by named event (§1.18).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub confirmation_guards: BTreeMap<String, ConfirmationGuard>,

    /// Project-level keyboard shortcuts firing named events (§1.19).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyboard_shortcuts: Vec<KeyboardShortcut>,

    /// User-provided SVG icon directories (Phase 2.2), stored relative to the
    /// project directory when under it or absolute otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icon_dirs: Vec<String>,

    /// Project-level responsive breakpoint thresholds (§1.10).
    /// Defaults to `lumina-ui`'s 600 / 1024 logical px (`Compact` / `Regular` / `Expanded`).
    #[serde(default, skip_serializing_if = "ProjectBreakpoints::is_default")]
    pub breakpoints: ProjectBreakpoints,

    /// Named canvas artboards rendered side-by-side for the active screen (§1.10).
    /// Empty means single-artboard mode driven by each screen's own `width`/`height`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artboards: Vec<Artboard>,

    /// Horizontal gap between auto-arranged artboards on the canvas (logical px, §1.10).
    #[serde(
        default = "default_artboard_gap",
        skip_serializing_if = "is_default_artboard_gap"
    )]
    pub artboard_gap: f32,

    /// Project-saved custom device presets (§1.10).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_presets: Vec<CustomPreset>,

    /// Optional minimum window size `[width, height]` emitted via `.min_size(w, h)` on export (§1.10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_window_size: Option<[f32; 2]>,

    /// Suppressed design lint issue IDs (§1.8), persisted per project.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub suppressed_lints: BTreeSet<String>,
}

/// Persisted Build & Distribute configuration stored on a `.lumina` project file.
///
/// Holds only non-secret packaging metadata (identifiers, formats, signing
/// identities/thumbprints). Passwords and certificates stay in `SHIP_*`
/// environment variables and are never serialized to project files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipSettings {
    /// Reverse-DNS bundle identifier (e.g. `"com.example.order-history"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,

    /// Source PNG path for the application icon (1024x1024 square PNG recommended).
    /// Stored relative to the `.lumina` file's parent directory when underneath it,
    /// or absolute otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,

    /// Selected output formats keyed by platform (`"macos"`, `"linux"`, `"windows"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub formats: BTreeMap<String, Vec<String>>,

    /// Build a macOS universal binary (`arm64` + `x86_64` via `lipo`).
    /// Defaults to `false` so single-arch macOS hosts without the secondary
    /// target installed are immediately ready to ship.
    #[serde(default, skip_serializing_if = "is_false")]
    pub universal_binary: bool,

    /// Freedesktop / macOS category for Linux desktop entries (e.g. `"Utility"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_category: Option<String>,

    /// Generate a `.desktop` menu entry on Linux.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub linux_desktop_entry: bool,

    /// Non-secret macOS code-signing identity name (or `"-"` for ad-hoc).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_signing_identity: Option<String>,

    /// Non-secret Apple ID email for notarization (password stays in `SHIP_APPLE_PASSWORD`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_apple_id: Option<String>,

    /// Non-secret Apple Developer Team ID for notarization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macos_team_id: Option<String>,

    /// Non-secret Windows signing certificate thumbprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_certificate_thumbprint: Option<String>,

    /// Non-secret Windows RFC 3161 timestamp server URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_timestamp_url: Option<String>,

    /// Optimize WebAssembly output with `wasm-opt -Oz` when available.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub web_optimize: bool,

    /// Generate a cache-first offline service worker (`sw.js`) for Web builds.
    #[serde(default, skip_serializing_if = "is_false")]
    pub web_service_worker: bool,

    /// PWA `display` mode in `manifest.json` (defaults to `"standalone"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_display_mode: Option<String>,
}

fn default_true() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl Default for ShipSettings {
    fn default() -> Self {
        Self {
            identifier: None,
            icon: None,
            formats: BTreeMap::new(),
            universal_binary: false,
            linux_category: None,
            linux_desktop_entry: true,
            macos_signing_identity: None,
            macos_apple_id: None,
            macos_team_id: None,
            windows_certificate_thumbprint: None,
            windows_timestamp_url: None,
            web_optimize: true,
            web_service_worker: false,
            web_display_mode: None,
        }
    }
}

impl ShipSettings {
    /// Returns `true` when every field matches its default so clean project
    /// files omit the `ship` key entirely.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Persisted export configuration stored on a `.lumina` project file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// Last exported Cargo crate directory. Stored as `"."` when co-located
    /// with the `.lumina` file, relative when underneath its parent directory,
    /// or absolute otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

impl ExportSettings {
    /// Returns `true` when no export settings have been persisted yet.
    pub fn is_empty(&self) -> bool {
        self.directory.is_none()
    }
}

/// Project metadata (name, description, authors, version).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMetadata {
    /// Project name (used as the exported crate/binary name).
    pub name: String,

    /// Short description of the project.
    #[serde(default)]
    pub description: String,

    /// Project authors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,

    /// Application version string.
    #[serde(default = "default_app_version")]
    pub app_version: String,
}

fn default_version() -> u32 {
    2
}

fn default_app_version() -> String {
    "0.1.0".to_string()
}

impl Project {
    /// Creates a new project with a single start screen.
    ///
    /// Starts in [`AppearanceMode::Adaptive`] (`Frosted` light + `Obsidian`
    /// dark), matching `lumina_ui::ThemeContext::system()`.
    pub fn new(name: &str) -> Self {
        Self {
            version: SCHEMA_VERSION,
            metadata: ProjectMetadata {
                name: name.to_string(),
                description: String::new(),
                authors: Vec::new(),
                app_version: default_app_version(),
            },
            screens: vec![Screen::start("Main")],
            app_theme: AppTheme::Frosted,
            appearance_mode: AppearanceMode::Adaptive,
            dark_app_theme: Some(AppTheme::Obsidian),
            custom_theme: None,
            export: ExportSettings::default(),
            ship: ShipSettings::default(),
            materials: BTreeMap::new(),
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
        }
    }

    /// Returns `true` when any screen (or state variant) contains responsive overrides (§1.10).
    pub fn has_responsive_overrides(&self) -> bool {
        self.screens
            .iter()
            .any(|s| s.root.subtree_has_responsive_overrides())
    }

    /// Matches `(width, height)` against built-in [`DEVICE_PRESETS`] and `custom_presets`
    /// (including rotated landscape orientation), returning the matching preset label.
    pub fn match_preset_name(&self, width: f32, height: f32) -> Option<String> {
        let eq = |a: f32, b: f32| (a - b).abs() < 1.0;
        for preset in DEVICE_PRESETS {
            if eq(width, preset.width) && eq(height, preset.height) {
                return Some(preset.name.to_string());
            }
        }
        for cp in &self.custom_presets {
            if eq(width, cp.width) && eq(height, cp.height) {
                return Some(cp.name.clone());
            }
        }
        for preset in DEVICE_PRESETS {
            if eq(width, preset.height)
                && eq(height, preset.width)
                && !eq(preset.width, preset.height)
            {
                return Some(format!("{} (Landscape)", preset.name));
            }
        }
        for cp in &self.custom_presets {
            if eq(width, cp.height) && eq(height, cp.width) && !eq(cp.width, cp.height) {
                return Some(format!("{} (Landscape)", cp.name));
            }
        }
        None
    }

    /// Returns the effective list of artboards to display on the canvas for `screen_idx`.
    /// When `self.artboards` is empty, synthesizes a single primary artboard from the
    /// screen's `width` and `height`.
    pub fn effective_artboards(&self, screen_idx: usize) -> Vec<Artboard> {
        if !self.artboards.is_empty() {
            return self.artboards.clone();
        }
        let Some(screen) = self.screens.get(screen_idx) else {
            return Vec::new();
        };
        let name = self
            .match_preset_name(screen.width, screen.height)
            .unwrap_or_else(|| screen.name.clone());
        vec![Artboard {
            id: "primary".to_string(),
            name,
            width: screen.width,
            height: screen.height,
            show_bezel: false,
            position: None,
        }]
    }

    /// Ensures `self.artboards` contains at least the primary artboard seeded from
    /// `screen_idx`, before adding/duplicating/mutating multi-artboard entries.
    pub fn materialize_artboards(&mut self, screen_idx: usize) {
        if !self.artboards.is_empty() {
            return;
        }
        if let Some(screen) = self.screens.get(screen_idx) {
            let name = self
                .match_preset_name(screen.width, screen.height)
                .unwrap_or_else(|| screen.name.clone());
            self.artboards
                .push(Artboard::new(name, screen.width, screen.height));
        }
    }

    /// Snaps a dragged artboard width to the nearest preset or breakpoint threshold
    /// within `threshold` logical pixels, returning `(snapped_width, snap_label)`.
    pub fn snap_artboard_width(&self, raw_w: f32, threshold: f32) -> (f32, Option<String>) {
        let mut best: Option<(f32, f32, String)> = None;
        let mut consider = |target: f32, label: String| {
            let dist = (raw_w - target).abs();
            if dist <= threshold && best.as_ref().is_none_or(|b| dist < b.0) {
                best = Some((dist, target, label));
            }
        };
        consider(
            self.breakpoints.compact,
            format!("Compact ({}px)", self.breakpoints.compact.round() as i32),
        );
        consider(
            self.breakpoints.expanded,
            format!("Expanded ({}px)", self.breakpoints.expanded.round() as i32),
        );
        for p in DEVICE_PRESETS {
            consider(p.width, p.name.to_string());
            consider(p.height, format!("{} (Landscape)", p.name));
        }
        for cp in &self.custom_presets {
            consider(cp.width, cp.name.clone());
            consider(cp.height, format!("{} (Landscape)", cp.name));
        }
        match best {
            Some((_, w, lbl)) => (w, Some(lbl)),
            None => (raw_w.round(), None),
        }
    }

    /// Snaps a dragged artboard height to the nearest preset height within `threshold`
    /// logical pixels, returning `(snapped_height, snap_label)`.
    pub fn snap_artboard_height(&self, raw_h: f32, threshold: f32) -> (f32, Option<String>) {
        let mut best: Option<(f32, f32, String)> = None;
        let mut consider = |target: f32, label: String| {
            let dist = (raw_h - target).abs();
            if dist <= threshold && best.as_ref().is_none_or(|b| dist < b.0) {
                best = Some((dist, target, label));
            }
        };
        for p in DEVICE_PRESETS {
            consider(p.height, p.name.to_string());
            consider(p.width, format!("{} (Landscape)", p.name));
        }
        for cp in &self.custom_presets {
            consider(cp.height, cp.name.clone());
            consider(cp.width, format!("{} (Landscape)", cp.name));
        }
        match best {
            Some((_, h, lbl)) => (h, Some(lbl)),
            None => (raw_h.round(), None),
        }
    }

    /// Returns `true` when the exported app adapts to OS light/dark appearance.
    pub fn is_adaptive(&self) -> bool {
        self.appearance_mode == AppearanceMode::Adaptive
    }

    /// Returns the effective built-in dark theme for [`AppearanceMode::Adaptive`]
    /// when `app_theme != AppTheme::Custom` (never returns [`AppTheme::Custom`]).
    pub fn effective_dark_app_theme(&self) -> AppTheme {
        match &self.dark_app_theme {
            Some(t) if *t != AppTheme::Custom => t.clone(),
            _ => self.app_theme.default_dark_companion(),
        }
    }

    /// Classifies a custom theme source string's background luminance as
    /// Light or Dark.
    pub fn classify_custom_source_scheme(
        source: &str,
        format: ThemeFileFormat,
    ) -> lumina::ColorScheme {
        if let Ok(theme) = lumina_ui::CustomTheme::from_str_auto(source, Some(format.ext())) {
            use lumina_ui::theme::Theme as _;
            let bg = theme.colors().background;
            let lum = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
            return if lum < 0.25 {
                lumina::ColorScheme::Dark
            } else {
                lumina::ColorScheme::Light
            };
        }
        lumina::ColorScheme::Light
    }

    /// Effective light/dark color scheme for this project's active canvas theme
    /// (primary / light pole).
    ///
    /// For [`AppTheme::Custom`], parses the embedded custom theme and classifies
    /// its background luminance so scheme-aware materials adapt automatically.
    pub fn active_color_scheme(&self) -> lumina::ColorScheme {
        self.color_scheme_for_preview(false)
    }

    /// Effective light/dark color scheme when previewing either the Light pole
    /// (`preview_dark == false`) or Dark pole (`preview_dark == true`).
    ///
    /// In [`AppearanceMode::Single`], `preview_dark` is ignored and the single
    /// active theme's scheme is always returned.
    pub fn color_scheme_for_preview(&self, preview_dark: bool) -> lumina::ColorScheme {
        let dark_pole = self.is_adaptive() && preview_dark;
        if self.app_theme == AppTheme::Custom
            && let Some(ref ct) = self.custom_theme
        {
            let src = if dark_pole {
                ct.dark_source.as_deref().unwrap_or(&ct.source)
            } else {
                &ct.source
            };
            return Self::classify_custom_source_scheme(src, ct.format);
        }
        if dark_pole {
            return self.effective_dark_app_theme().color_scheme();
        }
        self.app_theme.color_scheme()
    }

    /// Concise human-readable appearance summary for status bars and dialogs
    /// (e.g. `"Follows OS (Frosted / Obsidian)"`, `"Light only"`, `"Dark only"`).
    pub fn appearance_summary(&self) -> String {
        if self.is_adaptive() {
            if self.app_theme == AppTheme::Custom {
                let name = self
                    .custom_theme
                    .as_ref()
                    .map(|ct| ct.name.as_str())
                    .unwrap_or("Custom");
                format!("Follows OS ({name} · Light + Dark)")
            } else {
                format!(
                    "Follows OS ({} / {})",
                    self.app_theme.name(),
                    self.effective_dark_app_theme().name()
                )
            }
        } else {
            let polarity = match self.active_color_scheme() {
                lumina::ColorScheme::Light => "Light only",
                lumina::ColorScheme::Dark => "Dark only",
            };
            let name = if self.app_theme == AppTheme::Custom {
                self.custom_theme
                    .as_ref()
                    .map(|ct| ct.name.as_str())
                    .unwrap_or("Custom")
            } else {
                self.app_theme.name()
            };
            format!("{name} ({polarity})")
        }
    }

    /// Returns the start screen (or the first screen as fallback).
    pub fn start_screen(&self) -> Option<&Screen> {
        self.screens
            .iter()
            .find(|s| s.is_start)
            .or(self.screens.first())
    }

    /// Returns the start screen mutably.
    pub fn start_screen_mut(&mut self) -> Option<&mut Screen> {
        // Check for is_start first, fall back to first screen.
        let has_start = self.screens.iter().any(|s| s.is_start);
        if has_start {
            self.screens.iter_mut().find(|s| s.is_start)
        } else {
            self.screens.first_mut()
        }
    }

    /// Finds a screen by name.
    pub fn screen(&self, name: &str) -> Option<&Screen> {
        self.screens.iter().find(|s| s.name == name)
    }

    /// Finds a node by ID across all screens and all state subtrees.
    pub fn find_node(&self, id: &str) -> Option<&WidgetNode> {
        self.screens.iter().find_map(|s| s.root.find_node(id))
    }

    /// Finds a node by ID mutably across all screens and all state subtrees.
    pub fn find_node_mut(&mut self, id: &str) -> Option<&mut WidgetNode> {
        self.screens
            .iter_mut()
            .find_map(|s| s.root.find_node_mut(id))
    }

    /// Renames a screen and updates all `NavigateTo`, `PresentOverlay`, and
    /// `preview_underneath` references across the project.
    /// Returns `false` if the old name wasn't found.
    pub fn rename_screen(&mut self, old_name: &str, new_name: &str) -> bool {
        let found = self.screens.iter_mut().any(|s| {
            if s.name == old_name {
                s.name = new_name.to_string();
                true
            } else {
                false
            }
        });
        if !found {
            return false;
        }
        // Update all NavigateTo / PresentOverlay / preview_underneath references
        for screen in &mut self.screens {
            if screen.preview_underneath.as_deref() == Some(old_name) {
                screen.preview_underneath = Some(new_name.to_string());
            }
            update_nav_refs(&mut screen.root, old_name, new_name);
        }
        true
    }

    /// Returns all navigation references (`NavigateTo`) that point to non-existent screens.
    pub fn broken_nav_refs(&self) -> Vec<BrokenNavRef> {
        let screen_names: HashSet<&str> = self.screens.iter().map(|s| s.name.as_str()).collect();
        let mut broken = Vec::new();
        for screen in &self.screens {
            collect_broken_refs(&screen.name, &screen.root, &screen_names, &mut broken);
        }
        broken
    }

    /// Returns all `EventAction::PresentOverlay` references across the project
    /// in deterministic tree order, analogous to [`nav_edges`](Self::nav_edges)
    /// and [`broken_nav_refs`](Self::broken_nav_refs).
    pub fn overlay_refs(&self) -> Vec<OverlayRef> {
        let mut refs = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_overlay_refs(
                screen_idx,
                &screen.name,
                &screen.root,
                &self.screens,
                &mut refs,
            );
        }
        refs
    }

    /// Returns all `PresentOverlay` references that target a non-existent screen.
    pub fn broken_overlay_refs(&self) -> Vec<BrokenNavRef> {
        self.overlay_refs()
            .into_iter()
            .filter(|r| r.target_screen_idx.is_none())
            .map(|r| BrokenNavRef {
                source_screen: r.source_screen_name,
                node_id: r.source_node_id,
                event_name: r.event_name,
                target_screen: r.target_screen_name,
            })
            .collect()
    }

    /// Design lint (§1.8 / §1.14): returns names of overlay screens that have
    /// no dismiss path (`effective_dismiss_on_backdrop() == false` and no
    /// visible `EventAction::DismissOverlay` wired inside them).
    pub fn overlay_screens_without_dismiss(&self) -> Vec<String> {
        self.screens
            .iter()
            .filter(|s| {
                s.is_overlay()
                    && !s.effective_dismiss_on_backdrop()
                    && !subtree_has_visible_dismiss(&s.root)
            })
            .map(|s| s.name.clone())
            .collect()
    }

    /// Resolves which screen index should render dimmed underneath the overlay
    /// screen at `screen_idx` on the canvas (or as the base page when launching
    /// Live Preview directly on an overlay screen).
    ///
    /// Order: explicit `preview_underneath` (if present and != `screen_idx`) →
    /// project's start screen (if != `screen_idx`) → first non-overlay screen
    /// != `screen_idx` → first other screen != `screen_idx`.
    pub fn resolve_preview_underneath(&self, screen_idx: usize) -> Option<usize> {
        let screen = self.screens.get(screen_idx)?;
        if let Some(ref name) = screen.preview_underneath
            && let Some(idx) = self.screens.iter().position(|s| s.name == *name)
            && idx != screen_idx
        {
            return Some(idx);
        }
        if let Some(start_idx) = self.screens.iter().position(|s| s.is_start)
            && start_idx != screen_idx
        {
            return Some(start_idx);
        }
        if let Some(page_idx) = self
            .screens
            .iter()
            .enumerate()
            .find(|&(i, s)| i != screen_idx && !s.is_overlay())
            .map(|(i, _)| i)
        {
            return Some(page_idx);
        }
        self.screens
            .iter()
            .enumerate()
            .find(|&(i, _)| i != screen_idx)
            .map(|(i, _)| i)
    }

    /// Returns `(screen_name, node_name, event_name)` for any widget carrying
    /// [`EventAction::ToggleColorScheme`] while the project is in
    /// [`AppearanceMode::Single`] (where toggling has no effect).
    pub fn inactive_color_scheme_toggles(&self) -> Vec<(String, String, String)> {
        if self.is_adaptive() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for screen in &self.screens {
            collect_color_scheme_toggles(&screen.name, &screen.root, &mut out);
        }
        out
    }

    /// Performs a case-insensitive substring search across every widget
    /// in every screen. Matches against the widget's display name (custom
    /// `name` or fallback type name), its type, and any embedded text
    /// content returned by [`Widget::searchable_text`].
    ///
    /// Returns results in tree order, screen by screen. An empty query
    /// returns an empty vector — search is opt-in, not "show everything".
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let needle = trimmed.to_lowercase();
        let mut hits = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_hits(&needle, screen_idx, &screen.name, &screen.root, &mut hits);
        }
        hits
    }

    /// Collects every `EventAction::NavigateTo` binding across all screens in
    /// deterministic tree order. Shared by the Inspector, Flow view, Live
    /// Preview, and export codegen.
    pub fn nav_edges(&self) -> Vec<NavEdge> {
        let mut edges = Vec::new();
        for (screen_idx, screen) in self.screens.iter().enumerate() {
            collect_nav_edges(
                screen_idx,
                &screen.name,
                &screen.root,
                &self.screens,
                self.default_transition,
                &mut edges,
            );
        }
        edges
    }

    /// Every distinct `EventAction::Handler` name wired on visible widgets
    /// across all screens.
    pub fn widget_fired_events(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for screen in &self.screens {
            collect_visible_handler_events(&screen.root, &mut out);
        }
        out
    }

    /// Every distinct named event triggered by any visible widget, keyboard
    /// shortcut, toast action button, or confirmation guard cancel event.
    pub fn triggered_events(&self) -> BTreeSet<String> {
        let mut out = self.widget_fired_events();
        for sc in &self.keyboard_shortcuts {
            if !sc.event.trim().is_empty() {
                out.insert(sc.event.clone());
            }
        }
        for toast in self.toast_reactions.values() {
            if let Some(ref action) = toast.action
                && !action.event.trim().is_empty()
            {
                out.insert(action.event.clone());
            }
        }
        for guard in self.confirmation_guards.values() {
            if let Some(ref cancel_event) = guard.cancel_event
                && !cancel_event.trim().is_empty()
            {
                out.insert(cancel_event.clone());
            }
        }
        out
    }

    /// Returns `(screen_name, widget_display_name)` for every visible widget
    /// that fires the named event `event`.
    pub fn widgets_firing_event(&self, event: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for screen in &self.screens {
            collect_widgets_firing_event(&screen.name, &screen.root, event, &mut out);
        }
        out
    }

    /// Returns the first configured app shortcut bound to `event`, if any.
    pub fn shortcut_for_event(&self, event: &str) -> Option<&KeyboardShortcut> {
        self.keyboard_shortcuts.iter().find(|sc| sc.event == event)
    }

    /// Returns the first configured app shortcut for any `Handler` event on
    /// `node`, formatted for display (used to auto-populate §1.20 tooltips).
    pub fn auto_shortcut_hint_for_node(&self, node: &WidgetNode) -> Option<String> {
        for action in node.events.values() {
            if let EventAction::Handler { name, .. } = action
                && let Some(sc) = self.shortcut_for_event(name)
            {
                return Some(sc.display_string());
            }
        }
        None
    }

    /// Returns all design lints across toast reactions, confirmation guards,
    /// and keyboard shortcuts (§1.17–§1.19).
    pub fn reaction_lints(&self) -> Vec<ReactionLint> {
        let mut lints = Vec::new();
        let widget_events = self.widget_fired_events();
        let triggered = self.triggered_events();

        // Duplicate keyboard shortcuts (Error) & platform conflicts (Warning) &
        // orphaned shortcuts (Warning).
        let mut seen_combos: BTreeMap<(Vec<ShortcutModifier>, String), Vec<String>> =
            BTreeMap::new();
        for sc in &self.keyboard_shortcuts {
            seen_combos
                .entry(sc.canonical_combo())
                .or_default()
                .push(sc.event.clone());
            if let Some(reason) = sc.platform_conflict_warning() {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: sc.event.clone(),
                    message: format!("{}: {reason}", sc.display_string()),
                });
            }
            if !sc.event.trim().is_empty() && !widget_events.contains(&sc.event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: sc.event.clone(),
                    message: format!(
                        "Shortcut {} fires `{}` which no widget triggers",
                        sc.display_string(),
                        sc.event
                    ),
                });
            }
        }
        for ((mods, key), events) in seen_combos {
            if events.len() > 1 {
                let sample = KeyboardShortcut::new(key, mods, "");
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Error,
                    event: events[0].clone(),
                    message: format!(
                        "Duplicate shortcut {} bound to {}",
                        sample.display_string(),
                        events.join(", ")
                    ),
                });
            }
        }

        // Orphaned toast reactions & confirmation guards.
        for event in self.toast_reactions.keys() {
            if !triggered.contains(event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: event.clone(),
                    message: format!("Toast reaction for `{event}` has no trigger"),
                });
            }
        }
        for event in self.confirmation_guards.keys() {
            if !triggered.contains(event) {
                lints.push(ReactionLint {
                    severity: ReactionLintSeverity::Warning,
                    event: event.clone(),
                    message: format!("Confirmation guard for `{event}` has no trigger"),
                });
            }
        }

        // Unguarded destructive events & destructive events without undo toast.
        for event in &widget_events {
            if is_destructive_event_name(event) {
                if !self.confirmation_guards.contains_key(event) {
                    lints.push(ReactionLint {
                        severity: ReactionLintSeverity::Info,
                        event: event.clone(),
                        message: format!("Destructive event `{event}` has no confirmation guard"),
                    });
                }
                let has_undo_toast = self
                    .toast_reactions
                    .get(event)
                    .is_some_and(|t| t.action.is_some());
                if !has_undo_toast {
                    lints.push(ReactionLint {
                        severity: ReactionLintSeverity::Info,
                        event: event.clone(),
                        message: format!(
                            "Destructive event `{event}` has no toast with an undo action"
                        ),
                    });
                }
            }
        }

        lints
    }
}

fn collect_visible_handler_events(node: &WidgetNode, out: &mut BTreeSet<String>) {
    if node.hidden {
        return;
    }
    for action in node.events.values() {
        if let EventAction::Handler { name, .. } = action
            && !name.trim().is_empty()
        {
            out.insert(name.clone());
        }
    }
    for child in &node.children {
        collect_visible_handler_events(child, out);
    }
    for variant in node.states.values() {
        collect_visible_handler_events(variant, out);
    }
}

fn collect_widgets_firing_event(
    screen_name: &str,
    node: &WidgetNode,
    event: &str,
    out: &mut Vec<(String, String)>,
) {
    if node.hidden {
        return;
    }
    if node
        .events
        .values()
        .any(|a| matches!(a, EventAction::Handler { name, .. } if name == event))
    {
        out.push((screen_name.to_string(), node.display_name().to_string()));
    }
    for child in &node.children {
        collect_widgets_firing_event(screen_name, child, event, out);
    }
    for variant in node.states.values() {
        collect_widgets_firing_event(screen_name, variant, event, out);
    }
}

/// One `EventAction::NavigateTo` binding projected as a directed screen edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavEdge {
    pub source_screen_idx: usize,
    pub source_screen_name: String,
    pub source_node_id: String,
    pub source_widget_label: String,
    pub event_name: String,
    pub target_screen_name: String,
    pub target_screen_idx: Option<usize>,
    pub mode: NavMode,
    pub transition_override: Option<NavTransitionKind>,
    pub effective_transition: NavTransitionKind,
}

fn collect_nav_edges(
    source_screen_idx: usize,
    source_screen_name: &str,
    node: &WidgetNode,
    screens: &[Screen],
    default_transition: NavTransitionKind,
    out: &mut Vec<NavEdge>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::NavigateTo {
            screen,
            mode,
            transition,
        } = action
        {
            let target_screen_idx = screens.iter().position(|s| s.name == *screen);
            let searchable = node.widget.searchable_text();
            let widget_label = node
                .name
                .clone()
                .or_else(|| {
                    let t = searchable.trim();
                    (!t.is_empty()).then(|| t.to_string())
                })
                .unwrap_or_else(|| node.widget.type_name().to_string());
            out.push(NavEdge {
                source_screen_idx,
                source_screen_name: source_screen_name.to_string(),
                source_node_id: node.id.0.clone(),
                source_widget_label: widget_label,
                event_name: event_name.clone(),
                target_screen_name: screen.clone(),
                target_screen_idx,
                mode: *mode,
                transition_override: *transition,
                effective_transition: transition.unwrap_or(default_transition),
            });
        }
    }
    for child in &node.children {
        collect_nav_edges(
            source_screen_idx,
            source_screen_name,
            child,
            screens,
            default_transition,
            out,
        );
    }
    for variant in node.states.values() {
        collect_nav_edges(
            source_screen_idx,
            source_screen_name,
            variant,
            screens,
            default_transition,
            out,
        );
    }
}

/// A single match returned by [`Project::search`].
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    /// Index of the screen that contains the match.
    pub screen_idx: usize,
    /// Name of that screen (for display in result rows).
    pub screen_name: String,
    /// The matching node's ID — navigation target.
    pub node_id: String,
    /// The node's display name (custom name or widget type fallback).
    pub display_name: String,
    /// The widget type name (e.g., "Button").
    pub type_name: &'static str,
    /// A short excerpt of the matched text content, if it was the text
    /// (not the display name or type) that matched. `None` if the match
    /// came from the display name or type alone.
    pub snippet: Option<String>,
}

/// Walks a widget subtree collecting search hits. `needle` must already
/// be lowercased by the caller.
fn collect_hits(
    needle: &str,
    screen_idx: usize,
    screen_name: &str,
    node: &WidgetNode,
    hits: &mut Vec<SearchHit>,
) {
    let display = node.display_name().to_string();
    let type_name = node.widget.type_name();
    let searchable = node.widget.searchable_text();

    let name_match = display.to_lowercase().contains(needle);
    let type_match = type_name.to_lowercase().contains(needle);
    let text_match = !searchable.is_empty() && searchable.to_lowercase().contains(needle);

    if name_match || type_match || text_match {
        let snippet = if text_match && !name_match {
            Some(excerpt_around(&searchable, needle, 40))
        } else {
            None
        };
        hits.push(SearchHit {
            screen_idx,
            screen_name: screen_name.to_string(),
            node_id: node.id.0.clone(),
            display_name: display,
            type_name,
            snippet,
        });
    }

    for child in &node.children {
        collect_hits(needle, screen_idx, screen_name, child, hits);
    }
    for variant in node.states.values() {
        collect_hits(needle, screen_idx, screen_name, variant, hits);
    }
}

/// Extracts a short window of text around the first occurrence of `needle`
/// (case-insensitive) in `haystack`, so the result row can show context
/// without wrapping. Falls back to the trimmed full string if `needle`
/// doesn't occur (should only happen in boundary / unicode edge cases).
fn excerpt_around(haystack: &str, needle: &str, max_len: usize) -> String {
    let lower = haystack.to_lowercase();
    let Some(pos) = lower.find(needle) else {
        return haystack.chars().take(max_len).collect();
    };
    // Convert byte positions to char boundaries. Widget text is typically
    // short enough that this quick pass is fine.
    let chars: Vec<(usize, char)> = haystack.char_indices().collect();
    let start_char = chars.iter().rposition(|(i, _)| *i <= pos).unwrap_or(0);
    let half = max_len / 2;
    let from = start_char.saturating_sub(half);
    let to = (start_char + half).min(chars.len());
    let mut out: String = chars[from..to].iter().map(|(_, c)| *c).collect();
    if from > 0 {
        out.insert(0, '\u{2026}');
    }
    if to < chars.len() {
        out.push('\u{2026}');
    }
    out
}

/// A navigation reference that points to a screen that doesn't exist.
#[derive(Debug, Clone, PartialEq)]
pub struct BrokenNavRef {
    /// The screen containing the broken reference.
    pub source_screen: String,
    /// The node ID with the broken event binding.
    pub node_id: String,
    /// The event name (e.g., "on_click").
    pub event_name: String,
    /// The target screen name that doesn't exist.
    pub target_screen: String,
}

/// One `EventAction::PresentOverlay` binding projected as a directed reference.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayRef {
    pub source_screen_idx: usize,
    pub source_screen_name: String,
    pub source_node_id: String,
    pub source_widget_label: String,
    pub event_name: String,
    pub target_screen_name: String,
    pub target_screen_idx: Option<usize>,
    pub presentation_override: Option<ScreenPresentation>,
    pub effective_presentation: ScreenPresentation,
}

fn collect_overlay_refs(
    source_screen_idx: usize,
    source_screen_name: &str,
    node: &WidgetNode,
    screens: &[Screen],
    out: &mut Vec<OverlayRef>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::PresentOverlay {
            screen,
            presentation,
        } = action
        {
            let target_screen_idx = screens.iter().position(|s| s.name == *screen);
            let target_pres = target_screen_idx
                .and_then(|i| screens.get(i))
                .map(|s| s.presentation.clone())
                .filter(ScreenPresentation::is_overlay)
                .unwrap_or_else(ScreenPresentation::modal);
            let effective_presentation = presentation
                .clone()
                .filter(ScreenPresentation::is_overlay)
                .unwrap_or(target_pres);
            let searchable = node.widget.searchable_text();
            let widget_label = node
                .name
                .clone()
                .or_else(|| {
                    let t = searchable.trim();
                    (!t.is_empty()).then(|| t.to_string())
                })
                .unwrap_or_else(|| node.widget.type_name().to_string());
            out.push(OverlayRef {
                source_screen_idx,
                source_screen_name: source_screen_name.to_string(),
                source_node_id: node.id.0.clone(),
                source_widget_label: widget_label,
                event_name: event_name.clone(),
                target_screen_name: screen.clone(),
                target_screen_idx,
                presentation_override: presentation.clone(),
                effective_presentation,
            });
        }
    }
    for child in &node.children {
        collect_overlay_refs(source_screen_idx, source_screen_name, child, screens, out);
    }
    for variant in node.states.values() {
        collect_overlay_refs(source_screen_idx, source_screen_name, variant, screens, out);
    }
}

fn subtree_has_visible_dismiss(node: &WidgetNode) -> bool {
    if node.hidden {
        return false;
    }
    if node
        .events
        .values()
        .any(|a| matches!(a, EventAction::DismissOverlay))
    {
        return true;
    }
    node.children.iter().any(subtree_has_visible_dismiss)
}

/// Recursively updates `NavigateTo` and `PresentOverlay` references in a widget tree.
fn update_nav_refs(node: &mut WidgetNode, old_name: &str, new_name: &str) {
    for action in node.events.values_mut() {
        match action {
            EventAction::NavigateTo { screen, .. } | EventAction::PresentOverlay { screen, .. }
                if screen == old_name =>
            {
                *screen = new_name.to_string();
            }
            _ => {}
        }
    }
    for child in &mut node.children {
        update_nav_refs(child, old_name, new_name);
    }
    for variant in node.states.values_mut() {
        update_nav_refs(variant, old_name, new_name);
    }
}

/// Recursively collects broken navigation references.
fn collect_broken_refs(
    source_screen: &str,
    node: &WidgetNode,
    valid_screens: &HashSet<&str>,
    broken: &mut Vec<BrokenNavRef>,
) {
    for (event_name, action) in &node.events {
        if let EventAction::NavigateTo { screen, .. } = action
            && !valid_screens.contains(screen.as_str())
        {
            broken.push(BrokenNavRef {
                source_screen: source_screen.to_string(),
                node_id: node.id.0.clone(),
                event_name: event_name.clone(),
                target_screen: screen.clone(),
            });
        }
    }
    for child in &node.children {
        collect_broken_refs(source_screen, child, valid_screens, broken);
    }
    for variant in node.states.values() {
        collect_broken_refs(source_screen, variant, valid_screens, broken);
    }
}

/// Recursively collects widgets carrying [`EventAction::ToggleColorScheme`].
fn collect_color_scheme_toggles(
    source_screen: &str,
    node: &WidgetNode,
    out: &mut Vec<(String, String, String)>,
) {
    for (event_name, action) in &node.events {
        if matches!(action, EventAction::ToggleColorScheme) {
            out.push((
                source_screen.to_string(),
                node.display_name().to_string(),
                event_name.clone(),
            ));
        }
    }
    for child in &node.children {
        collect_color_scheme_toggles(source_screen, child, out);
    }
    for variant in node.states.values() {
        collect_color_scheme_toggles(source_screen, variant, out);
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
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
        assert!((color.r - 1.0).abs() < 0.01);
        assert!(color.g.abs() < 0.01);
        assert!(color.b.abs() < 0.01);
    }

    #[test]
    fn color_value_hex_with_alpha() {
        let c = ColorValue::hex("#FF550080");
        let color = c.to_color().unwrap();
        assert!((color.a - 0.502).abs() < 0.01);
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
            },
            Widget::TextArea {
                placeholder: String::new(),
                value: String::new(),
                rows: None,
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
            app_theme: AppTheme::default(),
            appearance_mode: AppearanceMode::Single,
            dark_app_theme: None,
            custom_theme: None,
            export: ExportSettings::default(),
            ship: ShipSettings::default(),
            materials: BTreeMap::new(),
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
        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(
            WidgetNode::new(Widget::Button {
                text: "Click".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            }),
        );
        let hits = project.search("button");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].type_name, "Button");
    }

    #[test]
    fn project_search_matches_button_text_with_snippet() {
        let mut project = Project::new("App");
        project.screens[0].root = WidgetNode::new(Widget::VStack { gap: None }).with_child(
            WidgetNode::new(Widget::Button {
                text: "Save Changes".into(),
                variant: ButtonVariant::Primary,
                icon: None,
            }),
        );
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
        let tree =
            WidgetNode::new(Widget::VStack { gap: None })
                .with_child(WidgetNode::new(Widget::Label {
                    text: "A".to_string(),
                }))
                .with_child(WidgetNode::new(Widget::HStack { gap: None }).with_child(
                    WidgetNode::new(Widget::Label {
                        text: "B".to_string(),
                    }),
                ));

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

        let resolved_sample =
            resolve_bound_widget(&lbl, "item", rep.sample_item(1), 1).expect("bound");
        assert_eq!(
            resolved_sample,
            Widget::Label {
                text: "Second".into()
            }
        );

        let resolved_placeholder =
            resolve_bound_widget(&lbl, "item", None, 2).expect("placeholder");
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
}
