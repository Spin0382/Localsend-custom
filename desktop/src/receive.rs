//! Receive tab: the device identity, the local addresses and the incoming request.

use gpui::{App, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};
use localsend::model::discovery::ProtocolType;

use crate::app::{AppState, State};
use crate::icons;
use crate::logo;
use crate::theme::{self, text};
use crate::widgets::{self, Theme};
use gpui::AnimationExt;

/// The rotating logo of the Receive tab.
pub fn logo_with_spin(theme: Theme) -> impl IntoElement {
    div().size(px(200.)).child(
        gpui::svg().data(logo::LOGO_BYTES).with_animation(
            "logo-spin",
            gpui::Animation::new(std::time::Duration::from_secs(15)).repeat(),
            |el, delta| {
                el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                    delta * std::f32::consts::TAU,
                )))
            },
        ),
    )
    .text_color(theme.colors.primary)
}

/// The whole tab.
pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let colors = theme.colors;
    let theme = &theme;
    let alias = snapshot.alias();
    let running = snapshot.running;
    let port = snapshot.port;
    let ips = snapshot.local_ips.join(" ");
    let incoming = snapshot.incoming.clone();
    let error = snapshot.error.clone();

    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .child(logo_with_spin(theme.clone()))
        .child(div().text_size(px(text::DISPLAY_SMALL)).text_color(colors.on_surface).child(alias))
        .child(
            div()
                .text_size(px(text::HEADLINE_SMALL))
                .text_color(colors.on_surface_variant)
                .child(if running { ips } else { "offline".to_string() }),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(widgets::outlined_button(&theme, "web-share", "Web share", move |_, _, _| {}))
                .child(
                    div()
                        .text_size(px(text::BODY_SMALL))
                        .text_color(colors.on_surface_variant)
                        .child(subtitle(running, port)),
                ),
        )
        .when_some(incoming, |el, transfer| {
            el.child(
                theme
                    .card()
                    .p_4()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(text::TITLE_MEDIUM))
                            .text_color(colors.on_surface)
                            .child(format!("{} wants to send {} file(s)", transfer.sender, transfer.files.len())),
                    )
                    .child(
                        div()
                            .text_size(px(text::BODY_SMALL))
                            .text_color(colors.on_surface_variant)
                            .child(format!("Session {}", transfer.session_id)),
                    )
                    .child(
                        div().flex().gap(px(8.)).child(
                            widgets::filled_button(&theme, "accept", "Accept", |_, _, _| {}),
                        ),
                    ),
            )
        })
        .when_some(error, |el, message| {
            el.child(
                div()
                    .text_size(px(text::BODY_SMALL))
                    .text_color(colors.error)
                    .child(message),
            )
        })
}

fn subtitle(running: bool, port: u16) -> String {
    if running {
        format!("Running on port {port}")
    } else {
        "Starting the server…".to_string()
    }
}

/// The protocol label the info box shows.
pub fn protocol_label(protocol: ProtocolType) -> &'static str {
    match protocol {
        ProtocolType::Http => "HTTP",
        ProtocolType::Https => "HTTPS",
    }
}

#[allow(dead_code)]
fn _keep(_: &Context<AppState>, _: &App) {}