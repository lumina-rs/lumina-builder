//! Cross-cutting project reactions: toasts, confirmation guards, and keyboard shortcuts.

use serde::{Deserialize, Serialize};

use super::{ToastVariant, is_false};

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
        _ => "",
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
