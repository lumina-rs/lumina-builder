//! Event actions, navigation modes, and screen presentation styles.

use serde::{Deserialize, Serialize};

use super::{default_true, is_false, is_true};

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

/// Default modal max width in logical pixels.
///
/// Stored explicitly on `ScreenPresentation::modal()` so Canvas, Live Preview,
/// Inspector, and exported `Presentation::Modal` all use one source of truth
/// instead of preview/canvas inventing an implicit cap when `max_width` is `None`.
pub const DEFAULT_MODAL_MAX_WIDTH: f32 = 420.0;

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
    /// Secondary desktop OS window (`lumina_ui::WindowSpec` / `WindowManager`).
    Window {
        /// Optional OS window title (`None` falls back to the screen name).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// Whether this secondary window opens automatically at app launch.
        #[serde(default, skip_serializing_if = "is_false")]
        open_on_launch: bool,
        /// When `true`, navigating to this screen opens a new copy instead of
        /// focusing an already-open instance.
        #[serde(default, skip_serializing_if = "is_false")]
        allow_multiple: bool,
        /// Whether the OS window can be resized (default `true`).
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        resizable: bool,
        /// Whether native OS window decorations (titlebar and frame) are shown (default `true`).
        #[serde(default = "default_true", skip_serializing_if = "is_true")]
        decorations: bool,
        /// Whether the window surface is transparent (default `false`).
        #[serde(default, skip_serializing_if = "is_false")]
        transparent: bool,
        /// Optional minimum window width in logical pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_width: Option<f32>,
        /// Optional minimum window height in logical pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_height: Option<f32>,
        /// Optional maximum window width in logical pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_width: Option<f32>,
        /// Optional maximum window height in logical pixels.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_height: Option<f32>,
        /// Cross-platform window chrome overrides for this secondary desktop
        /// window (unified titlebar, inset, behind-window backdrop, floating utility).
        #[serde(default, skip_serializing_if = "super::WindowChrome::is_default")]
        chrome: super::WindowChrome,
    },
}

impl ScreenPresentation {
    pub fn modal() -> Self {
        Self::Modal {
            max_width: Some(DEFAULT_MODAL_MAX_WIDTH),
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

    /// Creates a secondary desktop window presentation with standard defaults.
    pub fn window() -> Self {
        Self::Window {
            title: None,
            open_on_launch: false,
            allow_multiple: false,
            resizable: true,
            decorations: true,
            transparent: false,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            chrome: super::WindowChrome::default(),
        }
    }

    pub fn is_replace(&self) -> bool {
        matches!(self, Self::Replace)
    }

    /// Returns `true` when this screen is presented as a secondary desktop window.
    pub fn is_window(&self) -> bool {
        matches!(self, Self::Window { .. })
    }

    /// Returns `true` when this screen is a transparent secondary desktop window
    /// (either explicitly transparent or using a behind-window backdrop).
    pub fn is_transparent_window(&self) -> bool {
        matches!(
            self,
            Self::Window { transparent, chrome, .. }
                if *transparent || chrome.requires_transparency()
        )
    }

    /// Returns the window chrome configuration when this screen is a secondary
    /// desktop window.
    pub fn window_chrome(&self) -> Option<&super::WindowChrome> {
        match self {
            Self::Window { chrome, .. } => Some(chrome),
            _ => None,
        }
    }

    pub fn is_overlay(&self) -> bool {
        !self.is_replace() && !self.is_window()
    }

    /// Whether this overlay floats as an elevated panel surface (`PanelVariant::Elevated`)
    /// over the underlying screen (modals, sheets, and drawers).
    pub fn uses_elevated_panel(&self) -> bool {
        matches!(
            self,
            Self::Modal { .. } | Self::Sheet { .. } | Self::Drawer { .. }
        )
    }

    pub fn style_index(&self) -> usize {
        match self {
            Self::Replace => 0,
            Self::Modal { .. } => 1,
            Self::Sheet { .. } => 2,
            Self::Drawer { .. } => 3,
            Self::Fullscreen => 4,
            Self::Window { .. } => 5,
        }
    }

    pub fn style_label(&self) -> &'static str {
        match self {
            Self::Replace => "Page (Replace)",
            Self::Modal { .. } => "Modal",
            Self::Sheet { .. } => "Sheet",
            Self::Drawer { .. } => "Drawer",
            Self::Fullscreen => "Fullscreen",
            Self::Window { .. } => "Window",
        }
    }

    pub fn short_badge(&self) -> Option<&'static str> {
        match self {
            Self::Replace => None,
            Self::Modal { .. } => Some("Modal"),
            Self::Sheet { .. } => Some("Sheet"),
            Self::Drawer { .. } => Some("Drawer"),
            Self::Fullscreen => Some("Full"),
            Self::Window { .. } => Some("Window"),
        }
    }

    /// Style-default backdrop dismiss behavior (matches `lumina_ui::Presentation`).
    pub fn default_dismiss_on_backdrop(&self) -> bool {
        !matches!(self, Self::Replace | Self::Fullscreen | Self::Window { .. })
    }

    /// Scrim opacity matching `lumina_ui::Presentation::default_backdrop`.
    pub fn backdrop_scrim_alpha(&self) -> f32 {
        match self {
            Self::Replace | Self::Window { .. } => 0.0,
            Self::Modal { .. } => 0.5,
            Self::Sheet { .. } | Self::Drawer { .. } => 0.4,
            Self::Fullscreen => 0.2,
        }
    }

    /// Whether this overlay presentation uses lumina-ui's exact sugar-modifier
    /// defaults (`.modal`, `.sheet`, `.drawer`, `.fullscreen_cover`).
    pub fn uses_sugar_defaults(&self) -> bool {
        match self {
            Self::Replace | Self::Window { .. } => false,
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
    /// `Replace` and `Window` fall back to `Presentation::modal()`.
    pub fn to_ui(&self) -> lumina_ui::Presentation {
        match self {
            Self::Replace | Self::Window { .. } => lumina_ui::Presentation::modal(),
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
            | Self::Window { .. }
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

    /// Forwards an internal widget event inside a [`ComponentDef`](super::ComponentDef)
    /// to an exposed callback parameter on every [`Widget::ComponentInstance`](super::Widget::ComponentInstance).
    ComponentEvent { name: String },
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

    /// Convenience constructor for forwarding an event to a component's exposed callback.
    pub fn component_event(name: &str) -> Self {
        Self::ComponentEvent {
            name: name.to_string(),
        }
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
            EventAction::ComponentEvent { name } => write!(f, "\u{25C7} {name}"),
        }
    }
}
