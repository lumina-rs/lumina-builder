//! Live Connect (§5): inspect and live-edit running desktop or browser Lumina apps over WebSocket.
//!
//! Supports two connection directions sharing the same JSON [`ProtocolMessage`] loop:
//! - **Connect (`ConnectMode::Connect`):** dials out to a desktop Lumina app's
//!   `lumina-devtools` WebSocket server (e.g. `ws://localhost:9229`).
//! - **Listen (`ConnectMode::Listen`):** binds a local WebSocket listener (e.g.
//!   `127.0.0.1:9229`) so browser-hosted (`wasm32`) Lumina apps built with
//!   `--features devtools` can dial in via `WasmDevToolsClient`, staying bound
//!   across browser page reloads to re-attach automatically.
//!
//! Once connected, streams `WidgetSnapshot` frames, renders a 3-pane inspection
//! view (Live Tree | Live Layout Wireframe | Live Inspector), live-edits styles
//! and leaf text (`RequestNodeStyle`, `SetProperty`, `ClearProperty`,
//! `ClearAllProperties`), and syncs element highlights and F12 picking
//! bidirectionally (`Highlight`, `Select`, `ClearSelection` ↔ `SelectionChanged`).

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use base64::Engine as _;
use lumina::{FileDialog, FileDialogConfig, FileFilter, Signal, clone};
use lumina_devtools::{
    InspectorCommand, LiveProperty, LivePropertyField, LiveStyleSnapshot, ProtocolMessage,
    WidgetSnapshot, WindowSummary,
};
use lumina_ui::tools::{TraceScopeCallbacks, TraceScopePanel};
use lumina_ui::widgets::{SelectState, TextFieldState, ToastHost};
use lumina_ui::{MainThreadSender, ScrollController, StateStore};
use tungstenite::{Error as WsError, Message};

mod dialog;
mod inspector;
mod snippet;
mod view;

#[cfg(test)]
mod tests;

pub use snippet::format_live_overrides_rust;

/// Default address pre-filled in the Connect dialog.
pub const DEFAULT_ADDRESS: &str = "localhost:9229";

/// Default local bind address pre-filled in Listen (browser) mode.
pub const DEFAULT_LISTEN_ADDRESS: &str = "127.0.0.1:9229";

/// Active workspace tab inside Live Connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveConnectTab {
    /// 3-pane live widget tree, layout wireframe, and style inspector.
    #[default]
    Inspect,
    /// 5-lens binary flight-recorder Trace Scope (remote pull or offline `.lumina-trace`).
    Trace,
}

/// Connection direction selected in the Live Connect dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnectMode {
    /// Dial out to a native desktop Lumina app listening on WebSocket.
    #[default]
    Connect,
    /// Bind a local WebSocket listener so a browser (WASM) Lumina app can dial in.
    Listen,
}

/// Connection timeout for the initial TCP handshake so an unreachable port
/// reports an error promptly instead of blocking the worker thread.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

// =============================================================================
// Main-thread wake registry
// =============================================================================
//
// `MainThreadSender::send` requires a `Send` closure, whereas `LiveConnectState`
// owns main-thread `Signal`s (`!Send`). Registering a `thread_local!` drain hook
// lets the background WebSocket thread wake the idle winit event loop immediately
// and drain events on the main thread before that frame's rebuild check.

thread_local! {
    static MAIN_THREAD_DRAIN: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

fn invoke_main_thread_drain() {
    MAIN_THREAD_DRAIN.with(|slot| {
        if let Some(drain) = slot.borrow().as_ref() {
            drain();
        }
    });
}

// =============================================================================
// Status & Events
// =============================================================================

/// Current WebSocket connection lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ConnectionStatus {
    /// Not connected to any app.
    #[default]
    Disconnected,
    /// Opening TCP + WebSocket handshake with `address`.
    Connecting { address: String },
    /// Bound locally on `address`, waiting for a browser (WASM) Lumina app to dial in.
    Listening { address: String },
    /// Actively connected to `address`.
    Connected { address: String },
    /// Connection failed or dropped with a human-readable message.
    Error { address: String, message: String },
}

impl ConnectionStatus {
    /// Short display label for the connected target (stripping `ws://` prefix).
    pub fn short_address(&self) -> Option<&str> {
        let raw = match self {
            Self::Connecting { address }
            | Self::Listening { address }
            | Self::Connected { address }
            | Self::Error { address, .. } => address.as_str(),
            Self::Disconnected => return None,
        };
        Some(raw.strip_prefix("ws://").unwrap_or(raw))
    }

    /// Compact port label for toolbar pills (e.g. `:9230`), falling back to
    /// the short address when no port segment is present.
    pub fn pill_label(&self) -> String {
        match self.short_address() {
            Some(addr) => match addr.rsplit_once(':') {
                Some(("localhost" | "127.0.0.1", port)) => format!(":{port}"),
                _ => addr.to_string(),
            },
            None => String::new(),
        }
    }
}

/// Non-snapshot events pushed from the WebSocket worker thread to the UI.
#[derive(Debug, Clone)]
enum LiveEvent {
    Listening {
        session: u64,
        address: String,
    },
    Connected {
        session: u64,
        address: String,
    },
    SelectionChanged {
        session: u64,
        id: Option<u64>,
    },
    NodeStyle {
        session: u64,
        style: LiveStyleSnapshot,
    },
    NodeStyleNotFound {
        session: u64,
        id: u64,
    },
    TraceCaptureStarted {
        session: u64,
    },
    TraceDump {
        session: u64,
        trace_base64: String,
        frames: u64,
        dropped_records: u64,
    },
    TraceDumpFailed {
        session: u64,
        reason: String,
    },
    WindowList {
        session: u64,
        windows: Vec<WindowSummary>,
        selected_window_id: Option<String>,
    },
    WindowSelected {
        session: u64,
        window_id: String,
    },
    WindowSelectFailed {
        session: u64,
        reason: String,
    },
    Disconnected {
        session: u64,
    },
    Error {
        session: u64,
        address: String,
        message: String,
    },
}

/// Coalescing queue between the WebSocket thread and the main UI thread.
///
/// Consecutive `Snapshot` frames overwrite `latest_snapshot` so a fast-animating
/// target app never builds an unbounded backlog if the builder skips a frame.
#[derive(Default)]
struct EventQueue {
    latest_snapshot: Option<(u64, WidgetSnapshot)>,
    events: VecDeque<LiveEvent>,
}

/// Structural fingerprint used to keep selection stable across target app
/// rebuilds, which assign fresh `ViewId`s on every rebuild.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NodeFingerprint {
    path: Vec<usize>,
    type_name: String,
    label: Option<String>,
    text: Option<String>,
}

#[derive(Default)]
struct ClientRuntime {
    session_id: u64,
    cmd_tx: Option<mpsc::Sender<InspectorCommand>>,
    stop_flag: Option<Arc<AtomicBool>>,
    main_sender: Option<MainThreadSender>,
    selected_fingerprint: Option<NodeFingerprint>,
    last_revealed_path: Option<u64>,
    last_sent_hover: Option<u64>,
    auto_expanded_initial: bool,
}

// =============================================================================
// LiveConnectState
// =============================================================================

/// Reactive state and WebSocket connection manager for Live Connect.
#[derive(Clone)]
pub struct LiveConnectState {
    /// Current connection status.
    pub status: Signal<ConnectionStatus>,
    /// Whether the 3-pane Live Connect workspace body is currently active in the main window.
    pub view_active: Signal<bool>,
    /// Whether Live Connect is currently popped out into a secondary desktop window.
    pub detached: Signal<bool>,
    /// Whether the Connect / Disconnect modal dialog is open.
    pub dialog_open: Signal<bool>,
    /// Selected connection mode in the Live Connect modal (`Connect` vs `Listen`).
    pub mode: Signal<ConnectMode>,
    /// Target address input field (`localhost:9229`).
    pub address_input: TextFieldState,
    /// Local listen address input field (`127.0.0.1:9229`) for browser apps.
    pub listen_input: TextFieldState,
    /// Latest live widget tree snapshot received from the connected app.
    pub snapshot: Signal<Option<WidgetSnapshot>>,
    /// Currently selected live widget ID (`ViewId.0`).
    pub selected_id: Signal<Option<u64>>,
    /// Currently hovered live widget ID (`ViewId.0`).
    pub hovered_id: Signal<Option<u64>>,
    /// Authored editable style and active live-override state for the currently
    /// selected widget, populated via `RequestNodeStyle` / `NodeStyle`.
    pub node_style: Signal<Option<LiveStyleSnapshot>>,
    /// Set to `Some(node_id)` when the target app replied `NodeStyleNotFound`
    /// so the inspector shows an unavailable state instead of spinning forever.
    pub node_style_unavailable: Signal<Option<u64>>,
    /// Total active live property overrides across the connected app.
    pub total_override_count: Signal<usize>,
    /// Two-step confirmation guard for `"Reset All"` in Live Inspector.
    pub reset_all_armed: Signal<bool>,
    /// Search/filter query for the Live Tree panel.
    pub search_query: TextFieldState,
    /// Expanded tree nodes, keyed by stable structural-path hash so expansion
    /// survives `ViewId` churn across target app rebuilds.
    pub expanded_paths: Signal<HashSet<u64>>,
    /// Scroll controller for the Live Tree pane.
    pub tree_scroll: ScrollController,
    /// Scroll controller for the Live Inspector pane.
    pub inspector_scroll: ScrollController,
    /// Width of the left Live Tree split pane.
    pub left_width: Signal<f32>,
    /// Width of the right Live Inspector split pane.
    pub right_width: Signal<f32>,
    /// Active tab inside Live Connect (`Inspect` vs `Trace`).
    pub active_tab: Signal<LiveConnectTab>,
    /// Whether the connected app's remote trace flight recorder is actively recording.
    pub trace_recording: Signal<bool>,
    /// Open windows reported by the connected multi-window app via `ListWindows`.
    pub remote_windows: Signal<Vec<WindowSummary>>,
    /// Stable ID of the currently targeted remote window, if known.
    pub selected_window_id: Signal<Option<String>>,
    /// Toolbar window switcher dropdown state.
    pub(super) window_select: SelectState,
    /// Embedded reusable 5-lens Trace Scope panel from `lumina-ui`.
    pub(crate) trace_panel: Rc<RefCell<TraceScopePanel>>,
    /// Per-selected-node UI editor state cache (inputs, popovers, disclosures).
    editor_cache: StateStore,
    /// Toast host used for clipboard feedback ("Copy Rust").
    toasts: ToastHost,
    /// Shared queue populated by the WebSocket worker thread.
    events: Arc<Mutex<EventQueue>>,
    /// Non-reactive client handles (session, channels, wake sender).
    runtime: Rc<RefCell<ClientRuntime>>,
}

impl LiveConnectState {
    /// Creates a new disconnected Live Connect manager.
    pub fn new() -> Self {
        Self {
            status: Signal::new(ConnectionStatus::Disconnected),
            view_active: Signal::new(false),
            detached: Signal::new(false),
            dialog_open: Signal::new(false),
            mode: Signal::new(ConnectMode::Connect),
            address_input: TextFieldState::new(DEFAULT_ADDRESS),
            listen_input: TextFieldState::new(DEFAULT_LISTEN_ADDRESS),
            snapshot: Signal::new(None),
            selected_id: Signal::new(None),
            hovered_id: Signal::new(None),
            node_style: Signal::new(None),
            node_style_unavailable: Signal::new(None),
            total_override_count: Signal::new(0),
            reset_all_armed: Signal::new(false),
            search_query: TextFieldState::new(""),
            expanded_paths: Signal::new(HashSet::new()),
            tree_scroll: ScrollController::both(0.0, 0.0, 0.0, 0.0).key_prefix("live-tree"),
            inspector_scroll: ScrollController::new(0.0, 0.0).key_prefix("live-inspector"),
            left_width: Signal::new(280.0),
            right_width: Signal::new(320.0),
            active_tab: Signal::new(LiveConnectTab::Inspect),
            trace_recording: Signal::new(false),
            remote_windows: Signal::new(Vec::new()),
            selected_window_id: Signal::new(None),
            window_select: SelectState::new(Some(0)),
            trace_panel: Rc::new(RefCell::new(TraceScopePanel::new())),
            editor_cache: StateStore::new(),
            toasts: ToastHost::new(),
            events: Arc::new(Mutex::new(EventQueue::default())),
            runtime: Rc::new(RefCell::new(ClientRuntime::default())),
        }
    }

    /// Attaches the workspace's shared [`ToastHost`] for clipboard and live-edit notifications.
    pub fn with_toasts(mut self, toasts: ToastHost) -> Self {
        self.toasts = toasts;
        self
    }

    /// Registers the app runner's `MainThreadSender` once so inbound WebSocket
    /// snapshots and `SelectionChanged` events wake an idle builder loop
    /// immediately without polling timers.
    pub fn install_main_thread_sender(&self, sender: MainThreadSender) {
        let mut rt = self.runtime.borrow_mut();
        if rt.main_sender.is_some() {
            return;
        }
        rt.main_sender = Some(sender);
        drop(rt);

        MAIN_THREAD_DRAIN.with(clone!([self => state], move |slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                state.poll_events();
            }));
        }));
    }

    /// Opens the Live Connect modal dialog.
    pub fn open_dialog(&self) {
        self.dialog_open.set(true);
    }

    /// Closes the Live Connect modal dialog.
    pub fn close_dialog(&self) {
        self.dialog_open.set(false);
    }

    /// Whether a live WebSocket session is currently established.
    pub fn is_connected(&self) -> bool {
        matches!(
            self.status.get_untracked(),
            ConnectionStatus::Connected { .. }
        )
    }

    /// Connects to the address currently entered in `address_input`.
    pub fn connect_from_input(&self) {
        let raw = self.address_input.get();
        self.connect(&raw);
    }

    /// Starts listening for incoming browser (WASM) Lumina apps on the address
    /// currently entered in `listen_input`.
    pub fn listen_from_input(&self) {
        let raw = self.listen_input.get();
        self.listen(&raw);
    }

    /// Binds a local WebSocket server and waits for a browser (WASM) Lumina app
    /// built with `--features devtools` to connect in.
    ///
    /// When a connected browser tab reloads or closes, the listener stays bound
    /// and returns to [`ConnectionStatus::Listening`] so the reloaded tab
    /// re-attaches automatically.
    pub fn listen(&self, raw_address: &str) {
        let bind_addr = match normalize_listen_addr(raw_address) {
            Ok(addr) => addr,
            Err(message) => {
                self.status.set(ConnectionStatus::Error {
                    address: raw_address.trim().to_string(),
                    message,
                });
                return;
            }
        };

        self.stop_worker(false);

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (session_id, main_sender) = {
            let mut rt = self.runtime.borrow_mut();
            rt.session_id = rt.session_id.wrapping_add(1).max(1);
            rt.cmd_tx = Some(cmd_tx);
            rt.stop_flag = Some(Arc::clone(&stop_flag));
            rt.selected_fingerprint = None;
            rt.last_revealed_path = None;
            rt.last_sent_hover = None;
            rt.auto_expanded_initial = false;
            (rt.session_id, rt.main_sender.clone())
        };

        if let Ok(mut q) = self.events.lock() {
            q.latest_snapshot = None;
            q.events.clear();
        }
        self.snapshot.set_unchecked(None);
        self.selected_id.set(None);
        self.hovered_id.set(None);
        self.node_style.set(None);
        self.node_style_unavailable.set(None);
        self.total_override_count.set(0);
        self.remote_windows.set(Vec::new());
        self.selected_window_id.set(None);
        self.editor_cache.clear();
        self.expanded_paths.set(HashSet::new());
        let initial_url = format!("ws://{bind_addr}");
        self.status.set(ConnectionStatus::Listening {
            address: initial_url.clone(),
        });

        let spawn_result = thread::Builder::new()
            .name("lumina-builder-live-listen".into())
            .spawn(clone!(
                [self.events => events, bind_addr => thread_bind],
                move || {
                    run_ws_listener(
                        session_id,
                        thread_bind,
                        cmd_rx,
                        stop_flag,
                        events,
                        main_sender,
                    );
                }
            ));

        if let Err(err) = spawn_result {
            self.status.set(ConnectionStatus::Error {
                address: initial_url,
                message: format!("Failed to start listener thread: {err}"),
            });
        }
    }

    /// Connects to a running Lumina app's devtools WebSocket server.
    pub fn connect(&self, raw_address: &str) {
        let url = match normalize_ws_url(raw_address) {
            Ok(url) => url,
            Err(message) => {
                self.status.set(ConnectionStatus::Error {
                    address: raw_address.trim().to_string(),
                    message,
                });
                return;
            }
        };

        self.stop_worker(false);

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (session_id, main_sender) = {
            let mut rt = self.runtime.borrow_mut();
            rt.session_id = rt.session_id.wrapping_add(1).max(1);
            rt.cmd_tx = Some(cmd_tx);
            rt.stop_flag = Some(Arc::clone(&stop_flag));
            rt.selected_fingerprint = None;
            rt.last_revealed_path = None;
            rt.last_sent_hover = None;
            rt.auto_expanded_initial = false;
            (rt.session_id, rt.main_sender.clone())
        };

        if let Ok(mut q) = self.events.lock() {
            q.latest_snapshot = None;
            q.events.clear();
        }
        self.snapshot.set_unchecked(None);
        self.selected_id.set(None);
        self.hovered_id.set(None);
        self.node_style.set(None);
        self.total_override_count.set(0);
        self.remote_windows.set(Vec::new());
        self.selected_window_id.set(None);
        self.editor_cache.clear();
        self.expanded_paths.set(HashSet::new());
        self.status.set(ConnectionStatus::Connecting {
            address: url.clone(),
        });

        let spawn_result = thread::Builder::new()
            .name("lumina-builder-live-connect".into())
            .spawn(clone!(
                [self.events => events, url => thread_url],
                move || {
                    run_ws_client(
                        session_id,
                        thread_url,
                        cmd_rx,
                        stop_flag,
                        events,
                        main_sender,
                    );
                }
            ));

        if let Err(err) = spawn_result {
            self.status.set(ConnectionStatus::Error {
                address: url,
                message: format!("Failed to start connection thread: {err}"),
            });
        }
    }

    /// Disconnects the active WebSocket session (clearing remote highlights)
    /// and returns to the user's design workspace.
    pub fn disconnect(&self) {
        self.stop_worker(true);
        if let Ok(mut q) = self.events.lock() {
            q.latest_snapshot = None;
            q.events.clear();
        }
        self.status.set(ConnectionStatus::Disconnected);
        self.snapshot.set_unchecked(None);
        self.selected_id.set(None);
        self.hovered_id.set(None);
        self.node_style.set(None);
        self.total_override_count.set(0);
        self.remote_windows.set(Vec::new());
        self.selected_window_id.set(None);
        self.editor_cache.clear();
        self.view_active.set(false);
    }

    /// Selects a live widget node (or clears selection when `None`), sends
    /// `Select` / `ClearSelection`, and requests editable styles for the node.
    pub fn select_node(&self, id: Option<u64>) {
        self.reset_all_armed.set(false);
        let changed = self.selected_id.get_untracked() != id;
        self.selected_id.set(id);
        let (fingerprint, ancestor_hashes) = match id {
            Some(target) => self.snapshot.with_untracked(|snap| {
                let Some(root) = snap.as_ref() else {
                    return (None, Vec::new());
                };
                (
                    fingerprint_of(root, target),
                    ancestor_path_hashes(root, target),
                )
            }),
            None => (None, Vec::new()),
        };
        {
            let mut rt = self.runtime.borrow_mut();
            rt.selected_fingerprint = fingerprint;
            if id.is_none() {
                rt.last_sent_hover = None;
            }
        }
        if !ancestor_hashes.is_empty() {
            self.expanded_paths.update(|set| {
                for hash in ancestor_hashes {
                    set.insert(hash);
                }
            });
        }
        match id {
            Some(node_id) => {
                if changed {
                    self.node_style_unavailable.set(None);
                    if self
                        .node_style
                        .with_untracked(|s| s.as_ref().is_some_and(|st| st.id != node_id))
                    {
                        self.node_style.set(None);
                    }
                }
                self.send_command(InspectorCommand::Select { id: node_id });
                self.send_command(InspectorCommand::RequestNodeStyle { id: node_id });
            }
            None => {
                self.hovered_id.set(None);
                self.node_style.set(None);
                self.node_style_unavailable.set(None);
                self.send_command(InspectorCommand::ClearSelection);
            }
        }
    }

    /// Applies a typed live property override on `id`, updating local style
    /// state optimistically so consecutive edits do not race the WebSocket round-trip.
    pub fn set_live_property(&self, id: u64, property: LiveProperty) {
        let mut updated_total = None;
        self.node_style.update(|slot| {
            if let Some(style) = slot.as_mut()
                && style.id == id
            {
                apply_optimistic_property(style, &property);
                updated_total = Some(style.total_override_count);
            }
        });
        if let Some(total) = updated_total {
            self.total_override_count.set(total);
        }
        self.send_command(InspectorCommand::SetProperty { id, property });
    }

    /// Clears a single live property override on `id`, restoring its base value.
    pub fn clear_live_property(&self, id: u64, field: LivePropertyField) {
        self.send_command(InspectorCommand::ClearProperty { id, field });
    }

    /// Clears every active live override on the currently selected widget.
    pub fn reset_selected_node(&self) {
        let target = self
            .node_style
            .with_untracked(|slot| slot.as_ref().map(|s| (s.id, s.overridden_fields.clone())));
        let Some((id, fields)) = target else {
            return;
        };
        for field in fields {
            self.send_command(InspectorCommand::ClearProperty { id, field });
        }
    }

    /// Clears every active live property override across the connected app.
    pub fn clear_all_properties(&self) {
        self.reset_all_armed.set(false);
        self.total_override_count.set(0);
        self.send_command(InspectorCommand::ClearAllProperties);
        if let Some(sel) = self.selected_id.get_untracked() {
            self.send_command(InspectorCommand::RequestNodeStyle { id: sel });
        }
    }

    /// Formats the selected node's active live overrides as a Rust snippet and
    /// copies it to the system clipboard.
    pub fn copy_rust_snippet(&self) {
        let snippet = self
            .node_style
            .with_untracked(|slot| slot.as_ref().and_then(format_live_overrides_rust));
        let Some(code) = snippet else {
            return;
        };
        crate::editor_ui::copy_to_clipboard(
            code,
            &self.toasts,
            "Copied live overrides as Rust snippet",
        );
    }

    /// Stable cache identity for the currently selected node so editor widget
    /// state survives `ViewId` churn on the same node across target rebuilds.
    pub(super) fn selected_cache_key(&self, id: u64) -> String {
        if let Some(ref fp) = self.runtime.borrow().selected_fingerprint {
            return format!("{:?}:{}", fp.path, fp.type_name);
        }
        format!("id:{id}")
    }

    /// Scrolls the Live Widget Tree so the selected row is visible when
    /// selection moves to a new structural path.
    ///
    /// Latched on the node's structural path hash (not raw `ViewId`) so target
    /// app rebuilds and unrelated edits never yank the user's scroll position.
    /// Does not latch until the scroll viewport has been measured (> 0 px), so
    /// a selection made on the very first frame still reveals on the next frame.
    pub(super) fn reveal_selected_tree_row<T: Clone>(
        &self,
        nodes: &[lumina_ui::widgets::TreeNode<T>],
        selected_hash: Option<u64>,
        item_height: f32,
        indent_width: f32,
    ) {
        let Some(target_hash) = selected_hash else {
            self.runtime.borrow_mut().last_revealed_path = None;
            return;
        };
        if self.runtime.borrow().last_revealed_path == Some(target_hash) {
            return;
        }

        // Ensure ancestors along the rendered tree are expanded (guards against
        // selections set directly or before the first snapshot arrived).
        let mut ancestors = Vec::new();
        if find_tree_node_ancestors(nodes, target_hash, &mut ancestors) && !ancestors.is_empty() {
            let needs_expand = self
                .expanded_paths
                .with_untracked(|set| ancestors.iter().any(|h| !set.contains(h)));
            if needs_expand {
                self.expanded_paths.update(|set| {
                    set.extend(ancestors);
                });
            }
        }

        let signal = self.tree_scroll.scroll_signal();
        let mut scroll = signal.get_untracked();
        let viewport_h = scroll.viewport_height();
        if viewport_h <= 0.0 {
            return;
        }

        let expanded = self.expanded_paths.get_untracked();
        let Some((row_index, depth)) = find_visible_tree_row(nodes, &expanded, target_hash) else {
            return;
        };

        scroll.scroll_to_item_ex(row_index, item_height, viewport_h, true);
        let viewport_w = scroll.viewport_width();
        if viewport_w > 0.0 {
            let indent_x = depth as f32 * indent_width;
            let cur_x = scroll.offset_x();
            if indent_x < cur_x {
                scroll.scroll_to_x((indent_x - 8.0).max(0.0), true);
            } else if indent_x + 120.0 > cur_x + viewport_w {
                scroll.scroll_to_x((indent_x + 120.0 - viewport_w).max(0.0), true);
            }
        }
        signal.set_quiet(scroll);
        self.runtime.borrow_mut().last_revealed_path = Some(target_hash);
    }

    /// Updates hovered live widget state and sends `Highlight` to the running app.
    pub fn hover_node(&self, id: Option<u64>) {
        if self.hovered_id.get_untracked() != id {
            self.hovered_id.set(id);
        }
        let should_send = {
            let mut rt = self.runtime.borrow_mut();
            match id {
                Some(node_id) if rt.last_sent_hover != Some(node_id) => {
                    rt.last_sent_hover = Some(node_id);
                    true
                }
                None => {
                    rt.last_sent_hover = None;
                    false
                }
                _ => false,
            }
        };
        if should_send && let Some(node_id) = id {
            self.send_command(InspectorCommand::Highlight { id: node_id });
        }
    }

    /// Requests a fresh widget tree snapshot (and selected node style, if any)
    /// from the running app, and refreshes the remote window list.
    pub fn request_snapshot(&self) {
        self.send_command(InspectorCommand::ListWindows);
        self.send_command(InspectorCommand::RequestSnapshot);
        if let Some(sel) = self.selected_id.get_untracked() {
            self.send_command(InspectorCommand::RequestNodeStyle { id: sel });
        }
    }

    /// Requests the current open window list from the connected app.
    pub fn refresh_windows(&self) {
        self.send_command(InspectorCommand::ListWindows);
    }

    /// Switches the remote devtools inspection target to `window_id`.
    pub fn select_window(&self, window_id: impl Into<String>) {
        let window_id = window_id.into();
        if self.selected_window_id.get_untracked().as_deref() == Some(window_id.as_str()) {
            return;
        }
        self.send_command(InspectorCommand::SelectWindow { window_id });
    }

    /// Starts a fresh binary flight-recorder trace capture on the connected app.
    pub fn start_trace_capture(&self) {
        self.send_command(InspectorCommand::StartTraceCapture);
    }

    /// Stops remote trace recording and pulls the frozen `.lumina-trace` dump.
    pub fn stop_trace_capture(&self) {
        self.send_command(InspectorCommand::StopTraceCapture);
    }

    /// Pulls a snapshot of the connected app's current flight-recorder ring buffer
    /// without clearing or disarming it.
    pub fn dump_trace_ring(&self) {
        self.send_command(InspectorCommand::DumpTraceRing);
    }

    /// Opens a non-blocking native file dialog to load an offline `.lumina-trace` capture.
    pub fn open_trace_file_dialog(&self) {
        let cfg = FileDialogConfig::new()
            .title("Open Lumina Trace Capture")
            .filter(FileFilter::new("Lumina Trace", &["lumina-trace"]));
        let state = self.clone();
        FileDialog::present_open_file(cfg, move |path| {
            if let Some(path) = path {
                state.load_trace_file(&path);
            }
        });
    }

    /// Opens a non-blocking native file dialog to pick a second `.lumina-trace`
    /// capture as the A/B comparison baseline.
    pub fn open_baseline_trace_file_dialog(&self) {
        let cfg = FileDialogConfig::new()
            .title("Compare Against Baseline Trace Capture")
            .filter(FileFilter::new("Lumina Trace", &["lumina-trace"]));
        let state = self.clone();
        FileDialog::present_open_file(cfg, move |path| {
            if let Some(path) = path {
                state.load_baseline_trace_file(&path);
            }
        });
    }

    /// Loads a baseline `.lumina-trace` file for A/B diffing against the active capture.
    pub fn load_baseline_trace_file(&self, path: &std::path::Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                let res = {
                    let mut panel = self.trace_panel.borrow_mut();
                    panel.set_baseline_bytes(&bytes)
                };
                match res {
                    Ok(()) => {
                        self.toasts
                            .success(format!("Comparing against baseline: {}", path.display()));
                    }
                    Err(err) => {
                        self.toasts
                            .error(format!("Invalid baseline trace capture: {err}"));
                    }
                }
            }
            Err(err) => {
                self.toasts
                    .error(format!("Failed to read {}: {err}", path.display()));
            }
        }
    }

    /// Returns whether a trace capture is currently loaded in the Trace Scope tab.
    pub fn has_trace_session(&self) -> bool {
        self.trace_panel.borrow().has_session()
    }

    /// Loads an offline `.lumina-trace` capture from `path` into the Trace Scope tab.
    pub fn load_trace_file(&self, path: &std::path::Path) {
        match std::fs::read(path) {
            Ok(bytes) => self.load_trace_bytes(&bytes, Some(path.display().to_string())),
            Err(err) => {
                self.toasts
                    .error(format!("Failed to read {}: {err}", path.display()));
            }
        }
    }

    /// Decodes `.lumina-trace` bytes into the embedded `TraceScopePanel` and switches
    /// Live Connect to the `Trace` tab.
    pub fn load_trace_bytes(&self, bytes: &[u8], source_label: Option<String>) {
        self.configure_trace_panel_callbacks();
        // Drop the RefMut guard before updating reactive signals (which may
        // synchronously rebuild the Live Connect workspace and borrow `trace_panel`).
        let decode_result = {
            let mut panel = self.trace_panel.borrow_mut();
            panel.load_bytes(bytes)
        };
        match decode_result {
            Ok(()) => {
                self.active_tab.set(LiveConnectTab::Trace);
                self.view_active.set(true);
                let msg = match source_label {
                    Some(src) => format!("Loaded trace: {src}"),
                    None => format!("Loaded remote trace ({} bytes)", bytes.len()),
                };
                self.toasts.success(msg);
            }
            Err(err) => {
                self.toasts.error(format!("Invalid trace capture: {err}"));
            }
        }
    }

    fn configure_trace_panel_callbacks(&self) {
        let state = self.clone();
        self.trace_panel
            .borrow()
            .set_callbacks(TraceScopeCallbacks::build(|cb| {
                let toasts_save = state.toasts.clone();
                cb.on_save_trace = Some(Rc::new(move |bytes| {
                    let bytes = bytes.to_vec();
                    let toasts = toasts_save.clone();
                    let cfg = FileDialogConfig::new()
                        .title("Save Lumina Trace Capture")
                        .default_name("capture.lumina-trace")
                        .filter(FileFilter::new("Lumina Trace", &["lumina-trace"]));
                    FileDialog::present_save_file(cfg, move |path| {
                        let Some(path) = path else {
                            return;
                        };
                        match std::fs::write(&path, bytes) {
                            Ok(()) => {
                                toasts.success(format!("Saved {}", path.display()));
                            }
                            Err(e) => {
                                toasts.error(format!("Failed to save trace: {e}"));
                            }
                        }
                    });
                    Ok(String::from("Choose a save location\u{2026}"))
                }));
                let toasts_export = state.toasts.clone();
                cb.on_export_json = Some(Rc::new(move |json| {
                    let bytes = json.as_bytes().to_vec();
                    let toasts = toasts_export.clone();
                    let cfg = FileDialogConfig::new()
                        .title("Export Perfetto / Chrome Trace JSON")
                        .default_name("lumina-trace.json")
                        .filter(FileFilter::new("JSON Trace", &["json"]));
                    FileDialog::present_save_file(cfg, move |path| {
                        let Some(path) = path else {
                            return;
                        };
                        match std::fs::write(&path, bytes) {
                            Ok(()) => {
                                toasts.success(format!("Exported {}", path.display()));
                            }
                            Err(e) => {
                                toasts.error(format!("Failed to export JSON trace: {e}"));
                            }
                        }
                    });
                    Ok(String::from("Choose an export location\u{2026}"))
                }));
                cb.on_select_view = Some(Rc::new(move |view_id| {
                    if state.is_connected() {
                        state.select_node(Some(view_id));
                        state.active_tab.set(LiveConnectTab::Inspect);
                    }
                }));
            }));
    }

    /// Drains queued events and the latest coalesced snapshot from the worker
    /// thread into reactive signals.
    pub fn poll_events(&self) {
        let (latest_snapshot, drained) = match self.events.lock() {
            Ok(mut q) => (
                q.latest_snapshot.take(),
                q.events.drain(..).collect::<Vec<_>>(),
            ),
            Err(_) => return,
        };

        let active_session = self.runtime.borrow().session_id;

        for event in drained {
            match event {
                LiveEvent::Listening { session, address } if session == active_session => {
                    {
                        let mut rt = self.runtime.borrow_mut();
                        rt.selected_fingerprint = None;
                        rt.last_revealed_path = None;
                        rt.last_sent_hover = None;
                        rt.auto_expanded_initial = false;
                    }
                    self.status.set(ConnectionStatus::Listening { address });
                    self.snapshot.set_unchecked(None);
                    self.selected_id.set(None);
                    self.hovered_id.set(None);
                    self.node_style.set(None);
                    self.node_style_unavailable.set(None);
                    self.total_override_count.set(0);
                    self.remote_windows.set(Vec::new());
                    self.selected_window_id.set(None);
                    self.editor_cache.clear();
                }
                LiveEvent::Connected { session, address } if session == active_session => {
                    self.status.set(ConnectionStatus::Connected { address });
                    self.dialog_open.set(false);
                    // Preserve the user's main workspace mode if Live Connect is already popped out.
                    if !self.detached.get_untracked() {
                        self.view_active.set(true);
                    }
                }
                LiveEvent::SelectionChanged { session, id } if session == active_session => {
                    self.apply_remote_selection(id);
                }
                LiveEvent::NodeStyle { session, style } if session == active_session => {
                    self.total_override_count.set(style.total_override_count);
                    if self.selected_id.get_untracked() == Some(style.id) {
                        self.node_style_unavailable.set(None);
                        self.node_style.set(Some(style));
                    }
                }
                LiveEvent::NodeStyleNotFound { session, id } if session == active_session => {
                    if self.selected_id.get_untracked() == Some(id) {
                        self.node_style.set(None);
                        self.node_style_unavailable.set(Some(id));
                    }
                }
                LiveEvent::TraceCaptureStarted { session } if session == active_session => {
                    self.trace_recording.set(true);
                    self.toasts.info("Trace flight recorder armed");
                }
                LiveEvent::TraceDump {
                    session,
                    trace_base64,
                    frames,
                    dropped_records,
                } if session == active_session => {
                    self.trace_recording.set(false);
                    match base64::engine::general_purpose::STANDARD.decode(&trace_base64) {
                        Ok(bytes) => {
                            let note = if dropped_records > 0 {
                                format!("{frames} frames ({dropped_records} dropped)")
                            } else {
                                format!("{frames} frames")
                            };
                            self.load_trace_bytes(&bytes, Some(note));
                        }
                        Err(err) => {
                            self.toasts
                                .error(format!("Failed to decode remote trace base64: {err}"));
                        }
                    }
                }
                LiveEvent::TraceDumpFailed { session, reason } if session == active_session => {
                    self.trace_recording.set(false);
                    self.toasts.error(format!("Trace dump failed: {reason}"));
                }
                LiveEvent::WindowList {
                    session,
                    windows,
                    selected_window_id,
                } if session == active_session => {
                    self.remote_windows.set(windows);
                    self.selected_window_id.set(selected_window_id);
                }
                LiveEvent::WindowSelected { session, window_id } if session == active_session => {
                    self.selected_window_id.set(Some(window_id));
                    self.selected_id.set(None);
                    self.hovered_id.set(None);
                    self.node_style.set(None);
                    self.node_style_unavailable.set(None);
                    self.editor_cache.clear();
                    self.expanded_paths.set(HashSet::new());
                    {
                        let mut rt = self.runtime.borrow_mut();
                        rt.selected_fingerprint = None;
                        rt.last_revealed_path = None;
                        rt.last_sent_hover = None;
                        rt.auto_expanded_initial = false;
                    }
                    self.send_command(InspectorCommand::RequestSnapshot);
                }
                LiveEvent::WindowSelectFailed { session, reason } if session == active_session => {
                    let detail = reason.trim();
                    if detail.is_empty() {
                        self.toasts
                            .warning("The selected window is no longer open.");
                    } else {
                        self.toasts
                            .warning(format!("Could not switch inspected window: {detail}"));
                    }
                    self.refresh_windows();
                }
                LiveEvent::Disconnected { session } if session == active_session => {
                    self.clear_runtime_handles();
                    self.status.set(ConnectionStatus::Disconnected);
                    self.view_active.set(false);
                    self.snapshot.set_unchecked(None);
                    self.selected_id.set(None);
                    self.hovered_id.set(None);
                    self.node_style.set(None);
                    self.node_style_unavailable.set(None);
                    self.total_override_count.set(0);
                    self.remote_windows.set(Vec::new());
                    self.selected_window_id.set(None);
                    self.editor_cache.clear();
                }
                LiveEvent::Error {
                    session,
                    address,
                    message,
                } if session == active_session => {
                    self.clear_runtime_handles();
                    self.status
                        .set(ConnectionStatus::Error { address, message });
                    self.dialog_open.set(true);
                }
                _ => {}
            }
        }

        if let Some((session, root)) = latest_snapshot
            && session == active_session
        {
            self.apply_snapshot(root);
        }
    }

    fn apply_snapshot(&self, root: WidgetSnapshot) {
        let should_auto_expand = {
            let mut rt = self.runtime.borrow_mut();
            if !rt.auto_expanded_initial {
                rt.auto_expanded_initial = true;
                true
            } else {
                false
            }
        };

        if should_auto_expand {
            let mut initial = HashSet::new();
            collect_initial_expanded_paths(&root, &mut Vec::new(), 0, 2, &mut initial);
            self.expanded_paths.set(initial);
        }

        // Preserve selection across target app rebuilds (which assign fresh ViewIds).
        let current_sel = self.selected_id.get_untracked();
        if let Some(sel_id) = current_sel {
            if find_node_by_id(&root, sel_id).is_some() {
                let fp = fingerprint_of(&root, sel_id);
                self.runtime.borrow_mut().selected_fingerprint = fp;
            } else {
                let fp = self.runtime.borrow().selected_fingerprint.clone();
                let remapped = fp.as_ref().and_then(|f| resolve_fingerprint(&root, f));
                if let Some(new_id) = remapped {
                    self.selected_id.set(Some(new_id));
                    self.runtime.borrow_mut().selected_fingerprint = fingerprint_of(&root, new_id);
                    self.send_command(InspectorCommand::RequestNodeStyle { id: new_id });
                } else {
                    self.selected_id.set(None);
                    self.node_style.set(None);
                    self.runtime.borrow_mut().selected_fingerprint = None;
                }
            }
        }

        self.snapshot.set_unchecked(Some(root));
    }

    fn apply_remote_selection(&self, id: Option<u64>) {
        let changed = self.selected_id.get_untracked() != id;
        self.selected_id.set(id);
        let Some(target_id) = id else {
            self.node_style.set(None);
            self.runtime.borrow_mut().selected_fingerprint = None;
            return;
        };

        let (fp, ancestor_hashes) = self.snapshot.with_untracked(|snap| {
            let Some(root) = snap.as_ref() else {
                return (None, Vec::new());
            };
            let fp = fingerprint_of(root, target_id);
            let ancestors = ancestor_path_hashes(root, target_id);
            (fp, ancestors)
        });

        self.runtime.borrow_mut().selected_fingerprint = fp;
        if !ancestor_hashes.is_empty() {
            self.expanded_paths.update(|set| {
                for hash in ancestor_hashes {
                    set.insert(hash);
                }
            });
        }
        if changed
            && self
                .node_style
                .with_untracked(|s| s.as_ref().is_some_and(|st| st.id != target_id))
        {
            self.node_style.set(None);
        }
        self.send_command(InspectorCommand::RequestNodeStyle { id: target_id });
    }

    fn send_command(&self, cmd: InspectorCommand) {
        if let Some(tx) = self.runtime.borrow().cmd_tx.as_ref() {
            let _ = tx.send(cmd);
        }
    }

    fn stop_worker(&self, send_clear: bool) {
        let mut rt = self.runtime.borrow_mut();
        if send_clear && let Some(tx) = rt.cmd_tx.as_ref() {
            let _ = tx.send(InspectorCommand::ClearSelection);
        }
        if let Some(flag) = rt.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        rt.cmd_tx = None;
        rt.selected_fingerprint = None;
        rt.last_revealed_path = None;
        rt.last_sent_hover = None;
    }

    fn clear_runtime_handles(&self) {
        let mut rt = self.runtime.borrow_mut();
        rt.cmd_tx = None;
        rt.stop_flag = None;
        rt.last_revealed_path = None;
        rt.last_sent_hover = None;
    }
}

impl Default for LiveConnectState {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// WebSocket Client Thread
// =============================================================================

/// Normalizes user-entered target addresses into a `ws://` URL.
pub fn normalize_ws_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a target address such as localhost:9229.".to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("ws://") {
        if rest.is_empty() || rest.contains(char::is_whitespace) {
            return Err("WebSocket URL is incomplete or contains spaces.".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("wss://") {
        if rest.is_empty() || rest.contains(char::is_whitespace) {
            return Err("WebSocket URL is incomplete or contains spaces.".to_string());
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.contains("://") {
        return Err("Only ws:// and wss:// addresses are supported.".to_string());
    }
    if trimmed.contains(char::is_whitespace) {
        return Err("Target address cannot contain spaces.".to_string());
    }
    if let Some(port) = trimmed.strip_prefix(':') {
        if port.parse::<u16>().is_ok() {
            return Ok(format!("ws://127.0.0.1:{port}"));
        }
        return Err("Port must be a number between 1 and 65535.".to_string());
    }
    if trimmed.parse::<u16>().is_ok() {
        return Ok(format!("ws://127.0.0.1:{trimmed}"));
    }
    Ok(format!("ws://{trimmed}"))
}

/// Normalizes a user-entered listen address into a `host:port` TCP bind address.
///
/// Bare ports (`9229`, `:9229`) and `localhost:<port>` bind to `127.0.0.1:<port>`
/// so the unauthenticated inspector stays loopback-only by default.
pub fn normalize_listen_addr(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a listen port or address such as 127.0.0.1:9229.".to_string());
    }
    if trimmed.contains(char::is_whitespace) {
        return Err("Listen address cannot contain spaces.".to_string());
    }
    let stripped = if let Some(rest) = trimmed.strip_prefix("ws://") {
        rest.split('/').next().unwrap_or("")
    } else if trimmed.contains("://") {
        return Err("Only host:port or ws:// addresses are supported for listening.".to_string());
    } else {
        trimmed
    };
    if stripped.is_empty() {
        return Err("Listen address is incomplete.".to_string());
    }
    if let Some(port_str) = stripped.strip_prefix(':') {
        let port: u16 = port_str
            .parse()
            .map_err(|_| "Port must be a number between 0 and 65535.".to_string())?;
        return Ok(format!("127.0.0.1:{port}"));
    }
    if let Ok(port) = stripped.parse::<u16>() {
        return Ok(format!("127.0.0.1:{port}"));
    }
    let Some((host, port_str)) = stripped.rsplit_once(':') else {
        return Err("Include a port such as 127.0.0.1:9229 or 9229.".to_string());
    };
    let port: u16 = port_str
        .parse()
        .map_err(|_| "Port must be a number between 0 and 65535.".to_string())?;
    let host = if host.eq_ignore_ascii_case("localhost") {
        "127.0.0.1"
    } else {
        host
    };
    if host.is_empty() {
        return Err("Listen host cannot be empty.".to_string());
    }
    Ok(format!("{host}:{port}"))
}

fn host_port_from_ws_url(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("wss://"))?;
    Some(rest.split('/').next().unwrap_or(rest))
}

fn wake_main_thread(sender: &Option<MainThreadSender>) {
    if let Some(s) = sender {
        s.send(invoke_main_thread_drain);
    }
}

fn push_event(
    events: &Arc<Mutex<EventQueue>>,
    sender: &Option<MainThreadSender>,
    event: LiveEvent,
) {
    if let Ok(mut q) = events.lock() {
        q.events.push_back(event);
    }
    wake_main_thread(sender);
}

fn run_ws_client(
    session: u64,
    url: String,
    cmd_rx: mpsc::Receiver<InspectorCommand>,
    stop_flag: Arc<AtomicBool>,
    events: Arc<Mutex<EventQueue>>,
    main_sender: Option<MainThreadSender>,
) {
    let connect_result = (|| -> Result<tungstenite::WebSocket<TcpStream>, String> {
        let host_port =
            host_port_from_ws_url(&url).ok_or_else(|| format!("Invalid WebSocket URL: {url}"))?;
        let addrs: Vec<_> = host_port
            .to_socket_addrs()
            .map_err(|e| format!("Could not resolve {host_port}: {e}"))?
            .collect();
        let mut last_err = None;
        let mut stream = None;
        for addr in addrs {
            match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        let stream = match stream {
            Some(s) => s,
            None => {
                let reason = last_err
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "no resolved addresses".to_string());
                return Err(format!("Could not connect to {url}: {reason}"));
            }
        };
        let _ = stream.set_read_timeout(Some(CONNECT_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));

        let (ws, _response) = tungstenite::client(url.as_str(), stream)
            .map_err(|e| format!("WebSocket handshake failed for {url}: {e}"))?;
        let _ = ws.get_ref().set_read_timeout(None);
        let _ = ws.get_ref().set_write_timeout(None);
        ws.get_ref()
            .set_nonblocking(true)
            .map_err(|e| format!("Failed to configure socket: {e}"))?;
        Ok(ws)
    })();

    let mut ws = match connect_result {
        Ok(ws) => ws,
        Err(message) => {
            if !stop_flag.load(Ordering::Relaxed) {
                push_event(
                    &events,
                    &main_sender,
                    LiveEvent::Error {
                        session,
                        address: url,
                        message,
                    },
                );
            }
            return;
        }
    };

    push_event(
        &events,
        &main_sender,
        LiveEvent::Connected {
            session,
            address: url.clone(),
        },
    );

    match drive_ws_session(session, &mut ws, &cmd_rx, &stop_flag, &events, &main_sender) {
        SessionEnd::Stopped => {}
        SessionEnd::PeerClosed => {
            push_event(&events, &main_sender, LiveEvent::Disconnected { session });
        }
        SessionEnd::Error(message) => {
            push_event(
                &events,
                &main_sender,
                LiveEvent::Error {
                    session,
                    address: url,
                    message,
                },
            );
        }
    }
}

enum SessionEnd {
    Stopped,
    PeerClosed,
    Error(String),
}

fn run_ws_listener(
    session: u64,
    bind_addr: String,
    cmd_rx: mpsc::Receiver<InspectorCommand>,
    stop_flag: Arc<AtomicBool>,
    events: Arc<Mutex<EventQueue>>,
    main_sender: Option<MainThreadSender>,
) {
    let listener = match TcpListener::bind(&bind_addr) {
        Ok(l) => l,
        Err(err) => {
            if !stop_flag.load(Ordering::Relaxed) {
                push_event(
                    &events,
                    &main_sender,
                    LiveEvent::Error {
                        session,
                        address: format!("ws://{bind_addr}"),
                        message: format!("Could not bind {bind_addr}: {err}"),
                    },
                );
            }
            return;
        }
    };

    let listen_url = listener
        .local_addr()
        .map(|addr| format!("ws://{addr}"))
        .unwrap_or_else(|_| format!("ws://{bind_addr}"));

    if let Err(err) = listener.set_nonblocking(true) {
        if !stop_flag.load(Ordering::Relaxed) {
            push_event(
                &events,
                &main_sender,
                LiveEvent::Error {
                    session,
                    address: listen_url,
                    message: format!("Failed to configure listener socket: {err}"),
                },
            );
        }
        return;
    }

    push_event(
        &events,
        &main_sender,
        LiveEvent::Listening {
            session,
            address: listen_url.clone(),
        },
    );

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            return;
        }

        // Discard stale outbound commands queued while no browser app is connected.
        while cmd_rx.try_recv().is_ok() {}

        match listener.accept() {
            Ok((stream, _peer)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(CONNECT_TIMEOUT));
                let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));

                let mut ws = match tungstenite::accept(stream) {
                    Ok(ws) => ws,
                    Err(_) => continue,
                };
                let _ = ws.get_ref().set_read_timeout(None);
                let _ = ws.get_ref().set_write_timeout(None);
                if ws.get_ref().set_nonblocking(true).is_err() {
                    continue;
                }

                push_event(
                    &events,
                    &main_sender,
                    LiveEvent::Connected {
                        session,
                        address: listen_url.clone(),
                    },
                );

                match drive_ws_session(session, &mut ws, &cmd_rx, &stop_flag, &events, &main_sender)
                {
                    SessionEnd::Stopped => return,
                    SessionEnd::PeerClosed | SessionEnd::Error(_) => {
                        if stop_flag.load(Ordering::Relaxed) {
                            return;
                        }
                        if let Ok(mut q) = events.lock() {
                            q.latest_snapshot = None;
                        }
                        push_event(
                            &events,
                            &main_sender,
                            LiveEvent::Listening {
                                session,
                                address: listen_url.clone(),
                            },
                        );
                    }
                }
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(err) => {
                if !stop_flag.load(Ordering::Relaxed) {
                    push_event(
                        &events,
                        &main_sender,
                        LiveEvent::Error {
                            session,
                            address: listen_url,
                            message: format!("Listener error: {err}"),
                        },
                    );
                }
                return;
            }
        }
    }
}

fn drive_ws_session(
    session: u64,
    ws: &mut tungstenite::WebSocket<TcpStream>,
    cmd_rx: &mpsc::Receiver<InspectorCommand>,
    stop_flag: &Arc<AtomicBool>,
    events: &Arc<Mutex<EventQueue>>,
    main_sender: &Option<MainThreadSender>,
) -> SessionEnd {
    // Ask immediately for an initial frame (kept first for protocol compatibility)
    // and the remote window list so multi-window targets populate the switcher.
    let _ = send_ws_command(ws, InspectorCommand::RequestSnapshot);
    let _ = send_ws_command(ws, InspectorCommand::ListWindows);

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            while let Ok(cmd) = cmd_rx.try_recv() {
                let _ = send_ws_command(ws, cmd);
            }
            let _ = ws.close(None);
            let _ = ws.flush();
            return SessionEnd::Stopped;
        }

        // Send outbound commands.
        let mut send_failed = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if !send_ws_command(ws, cmd) {
                send_failed = true;
                break;
            }
        }
        if !flush_ws(ws) {
            send_failed = true;
        }
        if send_failed {
            return if stop_flag.load(Ordering::Relaxed) {
                SessionEnd::Stopped
            } else {
                SessionEnd::PeerClosed
            };
        }

        // Read all available inbound frames.
        let mut snapshot_updated = false;
        loop {
            match ws.read() {
                Ok(Message::Text(text)) => {
                    if let Ok(msg) = serde_json::from_str::<ProtocolMessage>(&text) {
                        match msg {
                            ProtocolMessage::Snapshot { root } => {
                                if let Ok(mut q) = events.lock() {
                                    q.latest_snapshot = Some((session, root));
                                }
                                snapshot_updated = true;
                            }
                            ProtocolMessage::SelectionChanged { id } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::SelectionChanged { session, id },
                                );
                            }
                            ProtocolMessage::NodeStyle { style } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::NodeStyle { session, style },
                                );
                            }
                            ProtocolMessage::NodeStyleNotFound { id } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::NodeStyleNotFound { session, id },
                                );
                            }
                            ProtocolMessage::TraceCaptureStarted => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::TraceCaptureStarted { session },
                                );
                            }
                            ProtocolMessage::TraceDump {
                                trace_base64,
                                frames,
                                dropped_records,
                            } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::TraceDump {
                                        session,
                                        trace_base64,
                                        frames,
                                        dropped_records,
                                    },
                                );
                            }
                            ProtocolMessage::TraceDumpFailed { reason } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::TraceDumpFailed { session, reason },
                                );
                            }
                            ProtocolMessage::WindowList {
                                windows,
                                selected_window_id,
                            } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::WindowList {
                                        session,
                                        windows,
                                        selected_window_id,
                                    },
                                );
                            }
                            ProtocolMessage::WindowSelected { window_id } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::WindowSelected { session, window_id },
                                );
                            }
                            ProtocolMessage::WindowSelectFailed { reason, .. } => {
                                push_event(
                                    events,
                                    main_sender,
                                    LiveEvent::WindowSelectFailed { session, reason },
                                );
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Message::Ping(payload)) => {
                    let _ = ws.send(Message::Pong(payload));
                }
                Ok(Message::Close(_)) => {
                    return if stop_flag.load(Ordering::Relaxed) {
                        SessionEnd::Stopped
                    } else {
                        SessionEnd::PeerClosed
                    };
                }
                Ok(_) => {}
                Err(WsError::Io(ref e)) if e.kind() == ErrorKind::WouldBlock => break,
                Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => {
                    return if stop_flag.load(Ordering::Relaxed) {
                        SessionEnd::Stopped
                    } else {
                        SessionEnd::PeerClosed
                    };
                }
                Err(err) => {
                    return if stop_flag.load(Ordering::Relaxed) {
                        SessionEnd::Stopped
                    } else {
                        SessionEnd::Error(format!("Connection lost: {err}"))
                    };
                }
            }
        }

        if snapshot_updated {
            wake_main_thread(main_sender);
        }

        thread::sleep(Duration::from_millis(5));
    }
}

fn send_ws_command(ws: &mut tungstenite::WebSocket<TcpStream>, cmd: InspectorCommand) -> bool {
    let Ok(json) = serde_json::to_string(&ProtocolMessage::Command(cmd)) else {
        return true;
    };
    match ws.send(Message::Text(json.into())) {
        Ok(()) => true,
        Err(WsError::Io(ref e)) if e.kind() == ErrorKind::WouldBlock => true,
        Err(_) => false,
    }
}

fn flush_ws(ws: &mut tungstenite::WebSocket<TcpStream>) -> bool {
    match ws.flush() {
        Ok(()) => true,
        Err(WsError::Io(ref e)) if e.kind() == ErrorKind::WouldBlock => true,
        Err(_) => false,
    }
}

// =============================================================================
// Tree & Structural-Path Helpers
// =============================================================================

/// Stable `u64` hash for a structural child-index path (`&[usize]`).
pub(super) fn hash_path(path: &[usize]) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

/// Counts total widgets in `root`.
pub fn count_nodes(root: &WidgetSnapshot) -> usize {
    1 + root.children.iter().map(count_nodes).sum::<usize>()
}

/// Finds a widget node by its current `ViewId`.
pub(super) fn find_node_by_id(root: &WidgetSnapshot, id: u64) -> Option<&WidgetSnapshot> {
    if root.id == id {
        return Some(root);
    }
    root.children.iter().find_map(|c| find_node_by_id(c, id))
}

/// Returns breadcrumb labels from `root` down to `target_id`.
pub(super) fn breadcrumb_for_id(root: &WidgetSnapshot, target_id: u64) -> Vec<String> {
    fn walk(node: &WidgetSnapshot, target_id: u64, out: &mut Vec<String>) -> bool {
        out.push(node_short_name(node));
        if node.id == target_id {
            return true;
        }
        for child in &node.children {
            if walk(child, target_id, out) {
                return true;
            }
        }
        out.pop();
        false
    }
    let mut path = Vec::new();
    walk(root, target_id, &mut path);
    path
}

/// Concise human-readable label for a live `WidgetSnapshot` node.
pub(super) fn node_short_name(node: &WidgetSnapshot) -> String {
    if let Some(ref lbl) = node.label
        && !lbl.is_empty()
    {
        return format!("{} \"{}\"", node.type_name, truncate_label(lbl, 28));
    }
    if let Some(ref txt) = node.text
        && !txt.is_empty()
    {
        return format!("{} \"{}\"", node.type_name, truncate_label(txt, 28));
    }
    if !node.display_label.is_empty() && node.display_label != node.type_name {
        return format!(
            "{} · {}",
            node.type_name,
            truncate_label(&node.display_label, 24)
        );
    }
    node.type_name.clone()
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let single_line: String = s
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    if single_line.chars().count() <= max_chars {
        return single_line;
    }
    let mut out: String = single_line
        .chars()
        .take(max_chars.saturating_sub(1))
        .collect();
    out.push('\u{2026}');
    out
}

fn fingerprint_of(root: &WidgetSnapshot, target_id: u64) -> Option<NodeFingerprint> {
    fn walk(
        node: &WidgetSnapshot,
        target_id: u64,
        path: &mut Vec<usize>,
    ) -> Option<NodeFingerprint> {
        if node.id == target_id {
            return Some(NodeFingerprint {
                path: path.clone(),
                type_name: node.type_name.clone(),
                label: node.label.clone(),
                text: node.text.clone(),
            });
        }
        for (i, child) in node.children.iter().enumerate() {
            path.push(i);
            if let Some(fp) = walk(child, target_id, path) {
                return Some(fp);
            }
            path.pop();
        }
        None
    }
    walk(root, target_id, &mut Vec::new())
}

fn resolve_fingerprint(root: &WidgetSnapshot, fp: &NodeFingerprint) -> Option<u64> {
    // 1. Exact structural child-index path with matching widget type.
    let mut cur = root;
    let mut path_valid = true;
    for &idx in &fp.path {
        if let Some(child) = cur.children.get(idx) {
            cur = child;
        } else {
            path_valid = false;
            break;
        }
    }
    if path_valid && cur.type_name == fp.type_name && cur.label == fp.label {
        return Some(cur.id);
    }

    // 2. Fallback: first node with identical (type_name, label, text) when labeled.
    if fp.label.is_some() || fp.text.is_some() {
        return find_by_identity(root, fp);
    }

    None
}

fn find_by_identity(node: &WidgetSnapshot, fp: &NodeFingerprint) -> Option<u64> {
    if node.type_name == fp.type_name && node.label == fp.label && node.text == fp.text {
        return Some(node.id);
    }
    node.children.iter().find_map(|c| find_by_identity(c, fp))
}

fn ancestor_path_hashes(root: &WidgetSnapshot, target_id: u64) -> Vec<u64> {
    fn walk(
        node: &WidgetSnapshot,
        target_id: u64,
        path: &mut Vec<usize>,
        out: &mut Vec<u64>,
    ) -> bool {
        if node.id == target_id {
            return true;
        }
        let here = hash_path(path);
        for (i, child) in node.children.iter().enumerate() {
            path.push(i);
            if walk(child, target_id, path, out) {
                out.push(here);
                path.pop();
                return true;
            }
            path.pop();
        }
        false
    }
    let mut out = Vec::new();
    walk(root, target_id, &mut Vec::new(), &mut out);
    out
}

fn apply_optimistic_property(style: &mut LiveStyleSnapshot, property: &LiveProperty) {
    match property {
        LiveProperty::Padding(v) => {
            style.padding = [v[0].max(0.0), v[1].max(0.0), v[2].max(0.0), v[3].max(0.0)];
        }
        LiveProperty::Margin(v) => style.margin = *v,
        LiveProperty::Gap(v) => style.gap = v.max(0.0),
        LiveProperty::Width(d) => style.width = *d,
        LiveProperty::Height(d) => style.height = *d,
        LiveProperty::MinWidth(d) => style.min_width = *d,
        LiveProperty::MinHeight(d) => style.min_height = *d,
        LiveProperty::MaxWidth(d) => style.max_width = *d,
        LiveProperty::MaxHeight(d) => style.max_height = *d,
        LiveProperty::FlexDirection(d) => style.flex_direction = *d,
        LiveProperty::JustifyContent(j) => style.justify_content = *j,
        LiveProperty::AlignItems(a) => style.align_items = *a,
        LiveProperty::FlexGrow(v) => style.flex_grow = v.max(0.0),
        LiveProperty::FlexShrink(v) => style.flex_shrink = v.max(0.0),
        LiveProperty::Background(c) => style.background = *c,
        LiveProperty::BorderWidth(w) => {
            let w = w.max(0.0);
            style.border_width = w;
            if w <= 0.0 {
                style.border_color = [0.0; 4];
            } else if style.border_color[3] <= 0.0 {
                style.border_color = [1.0, 1.0, 1.0, 1.0];
            }
        }
        LiveProperty::BorderColor(c) => {
            style.border_color = *c;
            if style.border_width <= 0.0 {
                style.border_width = 1.0;
            }
        }
        LiveProperty::CornerRadius(v) => {
            style.corner_radius = [v[0].max(0.0), v[1].max(0.0), v[2].max(0.0), v[3].max(0.0)];
        }
        LiveProperty::Opacity(v) => style.opacity = v.clamp(0.0, 1.0),
        LiveProperty::Text(t) => {
            if style.text.is_some() {
                style.text = Some(t.clone());
            } else {
                return;
            }
        }
        LiveProperty::FontSize(sz) => {
            if style.font_size.is_some() && *sz > 0.0 {
                style.font_size = Some(*sz);
            } else {
                return;
            }
        }
        LiveProperty::TextColor(c) => style.text_color = Some(*c),
        _ => return,
    }
    let field = property.field();
    if !style.overridden_fields.contains(&field) {
        style.overridden_fields.push(field);
        style.total_override_count = style.total_override_count.saturating_add(1);
    }
}

fn find_tree_node_ancestors<T: Clone>(
    nodes: &[lumina_ui::widgets::TreeNode<T>],
    target_id: u64,
    out: &mut Vec<u64>,
) -> bool {
    for node in nodes {
        if node.id == target_id {
            return true;
        }
        if !node.children.is_empty() {
            out.push(node.id);
            if find_tree_node_ancestors(&node.children, target_id, out) {
                return true;
            }
            out.pop();
        }
    }
    false
}

/// Returns `(visible_row_index, depth)` for `target_id` in the flattened
/// visible rows of `nodes` given `expanded`.
fn find_visible_tree_row<T: Clone>(
    nodes: &[lumina_ui::widgets::TreeNode<T>],
    expanded: &HashSet<u64>,
    target_id: u64,
) -> Option<(usize, usize)> {
    fn walk<T: Clone>(
        nodes: &[lumina_ui::widgets::TreeNode<T>],
        expanded: &HashSet<u64>,
        target_id: u64,
        depth: usize,
        row: &mut usize,
    ) -> Option<(usize, usize)> {
        for node in nodes {
            let current = *row;
            *row += 1;
            if node.id == target_id {
                return Some((current, depth));
            }
            if !node.children.is_empty()
                && expanded.contains(&node.id)
                && let Some(found) = walk(&node.children, expanded, target_id, depth + 1, row)
            {
                return Some(found);
            }
        }
        None
    }
    let mut row = 0usize;
    walk(nodes, expanded, target_id, 0, &mut row)
}

fn collect_initial_expanded_paths(
    node: &WidgetSnapshot,
    path: &mut Vec<usize>,
    depth: usize,
    max_depth: usize,
    out: &mut HashSet<u64>,
) {
    if depth >= max_depth || node.children.is_empty() {
        return;
    }
    out.insert(hash_path(path));
    for (i, child) in node.children.iter().enumerate() {
        path.push(i);
        collect_initial_expanded_paths(child, path, depth + 1, max_depth, out);
        path.pop();
    }
}
