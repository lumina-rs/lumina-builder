//! Live Connect (§5): inspect running Lumina applications over WebSocket.
//!
//! Connects to a running Lumina app's `lumina-devtools` WebSocket server (e.g.
//! `ws://localhost:9229`), streams `WidgetSnapshot` frames, renders a 3-pane
//! inspection view (Live Tree | Live Layout Wireframe | Live Inspector), and
//! syncs element highlights and selection bidirectionally (`Highlight`,
//! `Select`, `ClearSelection` ↔ `SelectionChanged`).

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use lumina::Signal;
use lumina_devtools::{InspectorCommand, ProtocolMessage, WidgetSnapshot};
use lumina_ui::widgets::TextFieldState;
use lumina_ui::{MainThreadSender, ScrollController};
use tungstenite::{Error as WsError, Message};

mod dialog;
mod view;

#[cfg(test)]
mod tests;

/// Default address pre-filled in the Connect dialog.
pub const DEFAULT_ADDRESS: &str = "localhost:9229";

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
    Connected {
        session: u64,
        address: String,
    },
    SelectionChanged {
        session: u64,
        id: Option<u64>,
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
    /// Whether the 3-pane Live Connect workspace body is currently active.
    pub view_active: Signal<bool>,
    /// Whether the Connect / Disconnect modal dialog is open.
    pub dialog_open: Signal<bool>,
    /// Target address input field (`localhost:9229`).
    pub address_input: TextFieldState,
    /// Latest live widget tree snapshot received from the connected app.
    pub snapshot: Signal<Option<WidgetSnapshot>>,
    /// Currently selected live widget ID (`ViewId.0`).
    pub selected_id: Signal<Option<u64>>,
    /// Currently hovered live widget ID (`ViewId.0`).
    pub hovered_id: Signal<Option<u64>>,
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
            dialog_open: Signal::new(false),
            address_input: TextFieldState::new(DEFAULT_ADDRESS),
            snapshot: Signal::new(None),
            selected_id: Signal::new(None),
            hovered_id: Signal::new(None),
            search_query: TextFieldState::new(""),
            expanded_paths: Signal::new(HashSet::new()),
            tree_scroll: ScrollController::both(0.0, 0.0, 0.0, 0.0).key_prefix("live-tree"),
            inspector_scroll: ScrollController::new(0.0, 0.0).key_prefix("live-inspector"),
            left_width: Signal::new(280.0),
            right_width: Signal::new(300.0),
            events: Arc::new(Mutex::new(EventQueue::default())),
            runtime: Rc::new(RefCell::new(ClientRuntime::default())),
        }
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

        let state = self.clone();
        MAIN_THREAD_DRAIN.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                state.poll_events();
            }));
        });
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
        self.expanded_paths.set(HashSet::new());
        self.status.set(ConnectionStatus::Connecting {
            address: url.clone(),
        });

        let events = Arc::clone(&self.events);
        let thread_url = url.clone();
        let spawn_result = thread::Builder::new()
            .name("lumina-builder-live-connect".into())
            .spawn(move || {
                run_ws_client(
                    session_id,
                    thread_url,
                    cmd_rx,
                    stop_flag,
                    events,
                    main_sender,
                );
            });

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
        self.view_active.set(false);
    }

    /// Selects a live widget node (or clears selection when `None`) and sends
    /// `Select` / `ClearSelection` to the running app.
    pub fn select_node(&self, id: Option<u64>) {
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
            Some(node_id) => self.send_command(InspectorCommand::Select { id: node_id }),
            None => {
                self.hovered_id.set(None);
                self.send_command(InspectorCommand::ClearSelection);
            }
        }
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

    /// Requests a fresh widget tree snapshot from the running app.
    pub fn request_snapshot(&self) {
        self.send_command(InspectorCommand::RequestSnapshot);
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
                LiveEvent::Connected { session, address } if session == active_session => {
                    self.status.set(ConnectionStatus::Connected { address });
                    self.dialog_open.set(false);
                    self.view_active.set(true);
                }
                LiveEvent::SelectionChanged { session, id } if session == active_session => {
                    self.apply_remote_selection(id);
                }
                LiveEvent::Disconnected { session } if session == active_session => {
                    self.clear_runtime_handles();
                    self.status.set(ConnectionStatus::Disconnected);
                    self.view_active.set(false);
                    self.snapshot.set_unchecked(None);
                    self.selected_id.set(None);
                    self.hovered_id.set(None);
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
                } else {
                    self.selected_id.set(None);
                    self.runtime.borrow_mut().selected_fingerprint = None;
                }
            }
        }

        self.snapshot.set_unchecked(Some(root));
    }

    fn apply_remote_selection(&self, id: Option<u64>) {
        self.selected_id.set(id);
        let Some(target_id) = id else {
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
        rt.last_sent_hover = None;
    }

    fn clear_runtime_handles(&self) {
        let mut rt = self.runtime.borrow_mut();
        rt.cmd_tx = None;
        rt.stop_flag = None;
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

    // Ask immediately for an initial frame in case the target app is idle.
    let _ = send_ws_command(&mut ws, InspectorCommand::RequestSnapshot);

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            while let Ok(cmd) = cmd_rx.try_recv() {
                let _ = send_ws_command(&mut ws, cmd);
            }
            let _ = ws.close(None);
            let _ = ws.flush();
            return;
        }

        // Send outbound commands.
        let mut send_failed = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            if !send_ws_command(&mut ws, cmd) {
                send_failed = true;
                break;
            }
        }
        if !flush_ws(&mut ws) {
            send_failed = true;
        }
        if send_failed {
            if !stop_flag.load(Ordering::Relaxed) {
                push_event(&events, &main_sender, LiveEvent::Disconnected { session });
            }
            return;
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
                                    &events,
                                    &main_sender,
                                    LiveEvent::SelectionChanged { session, id },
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
                    if !stop_flag.load(Ordering::Relaxed) {
                        push_event(&events, &main_sender, LiveEvent::Disconnected { session });
                    }
                    return;
                }
                Ok(_) => {}
                Err(WsError::Io(ref e)) if e.kind() == ErrorKind::WouldBlock => break,
                Err(WsError::ConnectionClosed | WsError::AlreadyClosed) => {
                    if !stop_flag.load(Ordering::Relaxed) {
                        push_event(&events, &main_sender, LiveEvent::Disconnected { session });
                    }
                    return;
                }
                Err(err) => {
                    if !stop_flag.load(Ordering::Relaxed) {
                        push_event(
                            &events,
                            &main_sender,
                            LiveEvent::Error {
                                session,
                                address: url,
                                message: format!("Connection lost: {err}"),
                            },
                        );
                    }
                    return;
                }
            }
        }

        if snapshot_updated {
            wake_main_thread(&main_sender);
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
