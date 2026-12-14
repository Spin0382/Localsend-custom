//! Receive tab: the device identity, the local addresses, the pending
//! request and the progress of the running receive.

use gpui::{AnimationExt, App, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::app::State;
use crate::icons;
use crate::logo;
use crate::network::{Answer, format_bytes};
use crate::theme::text;
use crate::widgets::{self, Theme};

/// The rotating logo of the Receive tab.
pub fn logo_with_spin(theme: Theme) -> impl IntoElement {
    div()
        .size(px(200.))
        .child(gpui::svg().data(logo::LOGO_BYTES).with_animation(
            "logo-spin",
            gpui::Animation::new(std::time::Duration::from_secs(15)).repeat(),
            |el, delta| {
                el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                    delta * std::f32::consts::TAU,
                )))
            },
        ))
        .text_color(theme.colors.primary)
}

/// A progress bar: the filled fraction of the total.
fn progress_bar(theme: &Theme, fraction: f32) -> impl IntoElement {
    let colors = theme.colors;
    div()
        .w_full()
        .h(px(6.))
        .rounded(px(3.))
        .bg(colors.surface_container_high)
        .child(
            div()
                .h_full()
                .rounded(px(3.))
                .bg(colors.primary)
                .w(gpui::relative(fraction.clamp(0.0, 1.0))),
        )
}

/// The whole tab.
pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let colors = theme.colors;
    let theme = &theme;
    let alias = snapshot.alias();
    let running = snapshot.running;
    let port = snapshot.port;
    let ips = snapshot.local_ips.join("  ");
    let pending = snapshot.pending.clone();
    let receive = snapshot.receive.clone();
    let error = snapshot.error.clone();

    let state_for_accept = state.clone();
    let state_for_pair = state.clone();
    let state_for_decline = state.clone();
    let state_for_cancel = state.clone();

    div()
        .flex()
        .flex_col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .p_4()
        .child(logo_with_spin(theme.clone()))
        .child(
            div()
                .text_size(px(text::DISPLAY_SMALL))
                .text_color(colors.on_surface)
                .child(alias),
        )
        .child(
            div()
                .text_size(px(text::HEADLINE_SMALL))
                .text_color(colors.on_surface_variant)
                .child(if running { ips } else { "offline".to_string() }),
        )
        .child(
            div()
                .text_size(px(text::BODY_SMALL))
                .text_color(colors.on_surface_variant)
                .child(subtitle(running, port)),
        )
        .when_some(pending, |el, request| {
            let mut card = theme.card().flex_col().p_4().gap(px(6.)).child(
                div()
                    .text_size(px(text::TITLE_MEDIUM))
                    .text_color(colors.on_surface)
                    .child(format!(
                        "{} wants to send {} file(s) ({})",
                        request.alias,
                        request.files.len(),
                        format_bytes(request.size)
                    )),
            );
            for (_, file) in request.files.iter().take(6) {
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(theme.icon(
                            icons::file_icon(Some(&file.file_type)),
                            colors.on_surface_variant,
                            18.,
                        ))
                        .child(
                            div()
                                .text_size(px(text::BODY_SMALL))
                                .text_color(colors.on_surface)
                                .child(file.file_name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(text::BODY_SMALL))
                                .text_color(colors.on_surface_variant)
                                .child(format_bytes(file.size)),
                        ),
                );
            }
            if request.files.len() > 6 {
                card = card.child(
                    div()
                        .text_size(px(text::BODY_SMALL))
                        .text_color(colors.on_surface_variant)
                        .child(format!("and {} more", request.files.len() - 6)),
                );
            }
            let verified = request.verified;
            let mut buttons = div()
                .flex()
                .gap(px(8.))
                .pt(px(6.))
                .child(widgets::filled_button(theme, "accept", "Accept", {
                    let state_handle = state_for_accept.clone();
                    move |_, _, cx| {
                        state_handle.update(cx, |this, cx| {
                            this.answer(this.accept_all(), cx);
                        });
                    }
                }))
                .child(widgets::text_button(theme, "decline", "Decline", {
                    let state_handle = state_for_decline.clone();
                    move |_, _, cx| {
                        state_handle.update(cx, |this, cx| {
                            this.answer(Answer::Decline, cx);
                        });
                    }
                }));
            if verified {
                buttons = buttons.child(widgets::outlined_button(
                    theme,
                    "accept-pair",
                    "Accept and pair",
                    {
                        let state_handle = state_for_pair.clone();
                        move |_, _, cx| {
                            state_handle.update(cx, |this, cx| {
                                this.answer(Answer::AcceptAndPair, cx);
                            });
                        }
                    },
                ));
            }
            card = card.child(buttons);
            el.child(card)
        })
        .when_some(receive, |el, transfer| {
            let fraction = if transfer.total > 0 {
                transfer.transferred as f32 / transfer.total as f32
            } else {
                0.0
            };
            el.child(
                theme
                    .card()
                    .flex_col()
                    .p_4()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(text::TITLE_MEDIUM))
                            .text_color(colors.on_surface)
                            .child(format!(
                                "Receiving from {} — {} of {}",
                                transfer.alias,
                                format_bytes(transfer.transferred),
                                format_bytes(transfer.total)
                            )),
                    )
                    .child(progress_bar(theme, fraction))
                    .child(div().flex().gap(px(8.)).child(widgets::text_button(
                        theme,
                        "cancel-receive",
                        "Cancel",
                        {
                            let state_handle = state_for_cancel.clone();
                            move |_, _, cx| {
                                state_handle.update(cx, |this, cx| {
                                    this.cancel_receive(cx);
                                });
                            }
                        },
                    ))),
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
