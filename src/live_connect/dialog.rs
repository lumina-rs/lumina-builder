//! Connect / Disconnect modal dialog for Live Connect.

use lumina::{AlignItems, Color, FontWeight, Overflow, Style, View};
use lumina_ui::Radius;
use lumina_ui::layout::{hstack, label, vstack};
use lumina_ui::overlay::{Modal, ModalBackdrop};
use lumina_ui::theme::{Space, StyledText, TextMetrics, TextTier, ThemeContext};
use lumina_ui::widgets::{self, ButtonVariant, ControlSize, dialog_shell, text_input};

use super::{ConnectionStatus, LiveConnectState};

impl LiveConnectState {
    /// Builds the Live Connect modal overlay (controlled by `self.dialog_open`).
    pub fn build_connect_modal(&self) -> View {
        let state = self.clone();
        let cancel_state = self.clone();
        Modal::new(&self.dialog_open)
            .key("live-connect-modal")
            .on_cancel(move || cancel_state.close_dialog())
            .content(move || build_connect_dialog_content(&state))
            .backdrop(ModalBackdrop::Blur {
                radius: 4.0,
                tint: Some(Color::BLACK.with_alpha(0.45)),
            })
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
    let theme = ThemeContext::current_theme();
    let tc = theme.colors();
    let body_typo = theme.text_style(TextTier::Body);
    let caption = theme.text_style(TextTier::Caption);
    let status = state.status.get();

    let is_connecting = matches!(status, ConnectionStatus::Connecting { .. });
    let is_connected = matches!(status, ConnectionStatus::Connected { .. });

    let mut body_items: Vec<View> = Vec::new();

    body_items.push(
        label(
            "Connect to a running Lumina app built with --features devtools to inspect its live widget tree, layout bounds, and properties.",
        )
        .typography(body_typo)
        .color(tc.text_secondary)
        .build()
        .with_style(|s| s.width_percent(100.0)),
    );

    let field_label = label("Target address")
        .typography(caption)
        .color(tc.text)
        .weight(FontWeight::SemiBold)
        .build();

    let submit_state = state.clone();
    let addr_input = text_input(&state.address_input)
        .placeholder("localhost:9229")
        .request_focus()
        .on_submit(move |_| submit_state.connect_from_input())
        .build()
        .with_style(|s| s.width_percent(100.0));

    let hint = label(
        "Enter host:port (e.g. localhost:9230). Target apps listen on 9229 by default, or LUMINA_DEVTOOLS_PORT at launch.",
    )
    .typography(caption)
    .color(tc.text_tertiary)
    .build()
    .with_style(|s| s.width_percent(100.0));

    body_items.push(
        vstack([field_label, addr_input, hint])
            .gap(Space::Xs)
            .build()
            .with_style(|s| s.width_percent(100.0)),
    );

    match &status {
        ConnectionStatus::Connected { address } => {
            body_items.push(build_status_banner(
                "Connected",
                &format!("Streaming live snapshots from {address}."),
                tc.success,
                caption,
            ));
        }
        ConnectionStatus::Connecting { address } => {
            body_items.push(build_status_banner(
                "Connecting\u{2026}",
                &format!("Opening WebSocket connection to {address}."),
                tc.primary,
                caption,
            ));
        }
        ConnectionStatus::Error { address, message } => {
            let detail = if address.is_empty() {
                message.clone()
            } else {
                format!("{message} ({address})")
            };
            body_items.push(build_status_banner(
                "Connection failed",
                &detail,
                tc.error,
                caption,
            ));
        }
        ConnectionStatus::Disconnected => {}
    }

    let body = vstack(body_items).gap(Space::Md).build().with_style(|s| {
        s.width_percent(100.0)
            .flex_grow(1.0)
            .min_height(0.0)
            .overflow(Overflow::Hidden)
            .padding(Space::Lg)
    });

    let density = theme.density().scale;
    let dlg_w = 480.0_f32.min(540.0 / density);
    let dlg_h = if matches!(status, ConnectionStatus::Disconnected) {
        284.0_f32.min(326.0 / density)
    } else {
        356.0_f32.min(406.0 / density)
    };

    let cancel_state = state.clone();
    let confirm_state = state.clone();
    let confirm_label = if is_connecting {
        "Connecting\u{2026}"
    } else if is_connected {
        "Reconnect"
    } else {
        "Connect"
    };

    let mut shell = dialog_shell("Live Connect", body)
        .subtitle("Inspect a running Lumina application")
        .size(dlg_w, dlg_h)
        .cancel_label("Close")
        .on_cancel(move || cancel_state.close_dialog())
        .confirm_label(confirm_label)
        .confirm_disabled(is_connecting)
        .on_confirm(move || confirm_state.connect_from_input());

    if is_connected {
        let disconnect_state = state.clone();
        let disconnect_btn = widgets::button("Disconnect")
            .variant(ButtonVariant::Danger)
            .size(ControlSize::Small)
            .build()
            .on_click(move || {
                disconnect_state.disconnect();
                disconnect_state.close_dialog();
            });
        shell = shell.footer_leading(disconnect_btn);
    }

    shell.build()
}

fn build_status_banner(title: &str, detail: &str, accent: Color, caption: TextMetrics) -> View {
    let dot = View::new().style(
        Style::new()
            .width(8.0)
            .height(8.0)
            .corner_radius(Radius::Full)
            .background(accent)
            .flex_shrink(0.0),
    );
    let title_view = label(title)
        .typography(caption)
        .color(accent)
        .weight(FontWeight::SemiBold)
        .build();
    let header = hstack([dot, title_view])
        .gap(Space::Xs)
        .align(AlignItems::Center)
        .build();
    let detail_view = label(detail)
        .typography(caption)
        .color(accent)
        .build()
        .with_style(|s| s.width_percent(100.0));

    vstack([header, detail_view])
        .gap(Space::Xs)
        .build()
        .with_style(move |s| {
            s.width_percent(100.0)
                .padding(Space::Sm)
                .background(accent.with_alpha(0.10))
                .border(1.0, accent.with_alpha(0.35))
                .corner_radius(Radius::Px(6.0))
                .flex_shrink(0.0)
        })
}
