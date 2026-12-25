//! Connect / Disconnect modal dialog for Live Connect.

use lumina::{FontWeight, Overflow, View, clone};
use lumina_ui::layout::{label, vstack};
use lumina_ui::theme::{Space, TextTier, ThemeContext};
use lumina_ui::widgets::{
    self, AlertVariant, ButtonVariant, ControlSize, alert, dialog_shell, scroll_view,
    segmented_control_controlled, text_input, with_control_size,
};

use super::{ConnectMode, ConnectionStatus, LiveConnectState};

impl LiveConnectState {
    /// Builds the Live Connect modal overlay (controlled by `self.dialog_open`).
    pub fn build_connect_modal(&self) -> View {
        crate::editor_ui::builder_modal(&self.dialog_open, "live-connect-modal")
            .on_cancel(clone!([self => st], move || st.close_dialog()))
            .content(clone!(
                [self => state],
                move || build_connect_dialog_content(&state)
            ))
            .dismiss_on_escape(true)
            .dismiss_on_outside(true)
            .build()
    }
}

/// Builds the inner `dialog_shell` content for Live Connect.
///
/// Exposed `pub(super)` so headless layout tests can assert non-overlapping
/// header/body/footer geometry with worst-case error banners active.
pub(super) fn build_connect_dialog_content(state: &LiveConnectState) -> View {
    with_control_size(ControlSize::Small, || {
        build_connect_dialog_content_inner(state)
    })
}

fn build_connect_dialog_content_inner(state: &LiveConnectState) -> View {
    let theme = ThemeContext::current_theme();
    let status = state.status.get();
    let mode = state.mode.get();

    let is_connecting = matches!(status, ConnectionStatus::Connecting { .. });
    let is_listening = matches!(status, ConnectionStatus::Listening { .. });
    let is_connected = matches!(status, ConnectionStatus::Connected { .. });

    let mut body_items: Vec<View> = Vec::new();

    let mode_picker = segmented_control_controlled(
        &["Connect to App", "Listen for Browser"],
        Some(usize::from(mode == ConnectMode::Listen)),
        clone!([state.mode => mode_sig], move |idx| {
            mode_sig.set(if idx == 1 {
                ConnectMode::Listen
            } else {
                ConnectMode::Connect
            });
        }),
    )
    .key("live-connect-mode-picker")
    .label("Connection mode")
    .full_width(true)
    .build()
    .no_shrink();

    body_items.push(mode_picker);

    match mode {
        ConnectMode::Connect => {
            body_items.push(
                label(
                    "Connect to a running desktop Lumina app built with --features devtools to inspect its live widget tree, layout bounds, and properties.",
                )
                .body()
                .secondary()
                .build()
                .fill_width(),
            );

            let field_label = label("Target address")
                .tier(TextTier::Caption)
                .weight(FontWeight::SemiBold)
                .build();

            let addr_input = text_input(&state.address_input)
                .placeholder("localhost:9229")
                .request_focus()
                .on_submit(clone!([state], move |_| state.connect_from_input()))
                .build()
                .fill_width();

            let hint = label(
                "Enter host:port (e.g. localhost:9229). Target apps listen on 9229 by default, or LUMINA_DEVTOOLS_PORT at launch.",
            )
            .caption()
            .tertiary()
            .build()
            .fill_width();

            body_items.push(
                vstack([field_label, addr_input, hint])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
            );
        }
        ConnectMode::Listen => {
            body_items.push(
                label(
                    "Listen locally for a browser (WASM) Lumina app built with --features devtools to attach for live inspection and editing.",
                )
                .body()
                .secondary()
                .build()
                .fill_width(),
            );

            let field_label = label("Listen address")
                .tier(TextTier::Caption)
                .weight(FontWeight::SemiBold)
                .build();

            let listen_input = text_input(&state.listen_input)
                .placeholder("127.0.0.1:9229")
                .request_focus()
                .on_submit(clone!([state], move |_| state.listen_from_input()))
                .build()
                .fill_width();

            let hint = label(
                "Run your web app with --features devtools (e.g. trunk serve --features devtools). Override the target with ?devtools=9229.",
            )
            .caption()
            .tertiary()
            .build()
            .fill_width();

            body_items.push(
                vstack([field_label, listen_input, hint])
                    .gap(Space::Xs)
                    .build()
                    .fill_width(),
            );
        }
    }

    match &status {
        ConnectionStatus::Connected { address } => {
            body_items.push(
                alert("Connected")
                    .variant(AlertVariant::Success)
                    .detail(format!("Streaming live snapshots from {address}."))
                    .build()
                    .no_shrink(),
            );
        }
        ConnectionStatus::Listening { address } => {
            body_items.push(
                alert("Listening for browser\u{2026}")
                    .variant(AlertVariant::Info)
                    .detail(format!(
                        "Waiting on {address}. Open or reload your Lumina web app to attach."
                    ))
                    .build()
                    .no_shrink(),
            );
        }
        ConnectionStatus::Connecting { address } => {
            body_items.push(
                alert("Connecting\u{2026}")
                    .variant(AlertVariant::Info)
                    .detail(format!("Opening WebSocket connection to {address}."))
                    .build()
                    .no_shrink(),
            );
        }
        ConnectionStatus::Error { address, message } => {
            let detail = if address.is_empty() {
                message.clone()
            } else {
                format!("{message} ({address})")
            };
            body_items.push(
                alert("Connection failed")
                    .variant(AlertVariant::Error)
                    .detail(detail)
                    .build()
                    .no_shrink(),
            );
        }
        ConnectionStatus::Disconnected => {}
    }

    let body = scroll_view(
        vstack(body_items)
            .gap(Space::Md)
            .build()
            .with_style(|s| s.width_percent(100.0).padding(Space::Lg)),
    )
    .key_prefix("live-connect-dialog")
    .build()
    .with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
    });

    let density = theme.density().scale;
    let dlg_w = 500.0_f32.min(560.0 / density);
    let dlg_h = if matches!(status, ConnectionStatus::Disconnected) {
        336.0_f32.min(380.0 / density)
    } else {
        412.0_f32.min(460.0 / density)
    };

    let confirm_label = match mode {
        ConnectMode::Connect => {
            if is_connecting {
                "Connecting\u{2026}"
            } else if is_connected {
                "Reconnect"
            } else {
                "Connect"
            }
        }
        ConnectMode::Listen => {
            if is_listening || is_connected {
                "Restart Listener"
            } else {
                "Start Listening"
            }
        }
    };

    let mut shell = dialog_shell("Live Connect", body)
        .subtitle("Inspect a running desktop or browser Lumina application")
        .size(dlg_w, dlg_h)
        .cancel_label("Close")
        .on_cancel(clone!([state], move || state.close_dialog()))
        .confirm_label(confirm_label)
        .confirm_disabled(is_connecting)
        .on_confirm(clone!([state], move || match state.mode.get_untracked() {
            ConnectMode::Connect => state.connect_from_input(),
            ConnectMode::Listen => state.listen_from_input(),
        }));

    if is_connected || is_listening {
        let stop_label = if is_listening {
            "Stop Listening"
        } else {
            "Disconnect"
        };
        let disconnect_btn = widgets::button(stop_label)
            .variant(ButtonVariant::Danger)
            .on_click(clone!([state], move || {
                state.disconnect();
                state.close_dialog();
            }))
            .build();
        shell = shell.footer_leading(disconnect_btn);
    }

    shell.build()
}
