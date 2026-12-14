//! Send tab: the discovered devices and the file selection.

use gpui::{App, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::app::{AppState, Peer, State};
use crate::icons;
use crate::theme::{self, text};
use crate::widgets::{self, Theme};

pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let colors = theme.colors;
    let theme = &theme;
    let peers: Vec<Peer> = snapshot.peers.clone();

    let mut list = div().flex().flex_col().gap(px(8.));
    if peers.is_empty() {
        list = list.child(
            div()
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface_variant)
                .child("Searching for nearby devices…"),
        );
    }
    for peer in peers {
        let distance = peer.confirmed;
        list = list.child(
            theme
                .card()
                .p_3()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(theme.icon(icons::SEND, colors.primary, 24.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(text::BODY_LARGE)).text_color(colors.on_surface).child(peer.alias))
                        .child(
                            div()
                                .text_size(px(text::BODY_SMALL))
                                .text_color(colors.on_surface_variant)
                                .child(format!("{}:{}", peer.host, peer.port)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(text::LABEL_SMALL))
                        .text_color(if distance { colors.primary } else { colors.outline })
                        .child(if distance { "ready" } else { "unconfirmed" }),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_4()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme.icon(icons::INSERT_DRIVE_FILE, colors.on_surface, 24.))
                .child(
                    div()
                        .text_size(px(text::TITLE_LARGE))
                        .text_color(colors.on_surface)
                        .child("Select files"),
                )
                .child(widgets::text_button(&theme, "pick-files", "Files", |_, _, _| {}))
                .child(widgets::text_button(&theme, "pick-folder", "Folder", |_, _, _| {})),
        )
        .child(
            div()
                .text_size(px(text::TITLE_LARGE))
                .text_color(colors.on_surface)
                .child("Nearby devices"),
        )
        .child(list)
}

#[allow(dead_code)]
fn _keep(_: &AppState) {}