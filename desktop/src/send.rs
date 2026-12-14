//! Send tab: pick files or folders, type a message, send to a nearby device.

use gpui::{App, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::app::State;
use crate::icons;
use crate::network::format_bytes;
use crate::theme::text;
use crate::widgets::{self, Theme};

pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let colors = theme.colors;
    let theme = &theme;
    let devices = snapshot.devices.clone();
    let selected = snapshot.selected.clone();
    let selected_bytes = snapshot.selected_bytes;
    let sending = snapshot.sending.clone();
    let scanning = snapshot.scanning;
    let text_field = snapshot.text_field.clone();
    let log = snapshot
        .log
        .iter()
        .rev()
        .take(6)
        .cloned()
        .collect::<Vec<_>>();

    let for_files = state.clone();
    let for_folder = state.clone();
    let for_clear = state.clone();
    let for_rescan = state.clone();
    let for_cancel = state.clone();

    let mut picked = div().flex().flex_col().gap(px(4.));
    for path in &selected {
        picked = picked.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme.icon(icons::file_icon(None), colors.on_surface_variant, 18.))
                .child(
                    div()
                        .text_size(px(text::BODY_MEDIUM))
                        .text_color(colors.on_surface)
                        .child(path.display().to_string()),
                ),
        );
    }

    let mut list = div().flex().flex_col().gap(px(8.)).w_full();
    if devices.is_empty() {
        list = list.child(
            div()
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface_variant)
                .child(if scanning {
                    "Searching for nearby devices…".to_string()
                } else {
                    "No devices found. Are they on the same Wi-Fi?".to_string()
                }),
        );
    }
    for device in devices {
        let state_for_device = state.clone();
        let send_device = device.clone();
        let text_device = device.clone();
        let mut row = theme
            .card()
            .id(gpui::ElementId::Name(device.fingerprint.clone().into()))
            .p_3()
            .flex()
            .items_center()
            .gap(px(12.))
            .cursor_pointer()
            .on_click({
                let state_handle = state_for_device.clone();
                move |_, _, cx| {
                    state_handle.update(cx, |this, cx| {
                        this.send_to(send_device.clone(), cx);
                    });
                }
            })
            .child(theme.icon(icons::SEND, colors.primary, 24.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(text::BODY_LARGE))
                            .text_color(colors.on_surface)
                            .child(device.alias.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(text::BODY_SMALL))
                            .text_color(colors.on_surface_variant)
                            .child(format!("{}:{}", device.address, device.port)),
                    ),
            )
            .child(widgets::text_button(
                theme,
                format!("text-{}", device.fingerprint),
                "Message",
                {
                    let state_handle = state_for_device.clone();
                    move |_, _, cx| {
                        state_handle.update(cx, |this, cx| {
                            this.send_text_to(text_device.clone(), cx);
                        });
                    }
                },
            ));
        row = row.child(
            div()
                .text_size(px(text::LABEL_SMALL))
                .text_color(if device.stateful.confirmed {
                    colors.primary
                } else {
                    colors.outline
                })
                .child(if device.stateful.confirmed {
                    "ready"
                } else {
                    "unconfirmed"
                }),
        );
        list = list.child(row);
    }

    let mut column = div()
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
                .child(widgets::filled_button(theme, "pick-files", "Files", {
                    move |_, _, cx| {
                        for_files.update(cx, |this, cx| {
                            this.pick_files(cx);
                        });
                    }
                }))
                .child(widgets::text_button(theme, "pick-folder", "Folder", {
                    move |_, _, cx| {
                        for_folder.update(cx, |this, cx| {
                            this.pick_folder(cx);
                        });
                    }
                })),
        )
        .child(picked);

    if !selected.is_empty() {
        column = column.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(text::BODY_MEDIUM))
                        .text_color(colors.on_surface_variant)
                        .child(format!(
                            "{} item(s) · {}",
                            selected.len(),
                            format_bytes(selected_bytes)
                        )),
                )
                .child(widgets::text_button(theme, "clear-selected", "Clear", {
                    move |_, _, cx| {
                        for_clear.update(cx, |this, cx| {
                            this.clear_selected(cx);
                        });
                    }
                })),
        );
    }

    column = column
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme.icon(icons::NOTES, colors.on_surface, 24.))
                .child(text_field.view(theme, cx)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(text::TITLE_LARGE))
                        .text_color(colors.on_surface)
                        .child("Nearby devices"),
                )
                .child(widgets::text_button(theme, "rescan", "Rescan", {
                    move |_, _, cx| {
                        for_rescan.update(cx, |this, cx| {
                            this.rescan(cx);
                        });
                    }
                })),
        )
        .child(list);

    if let Some(transfer) = sending {
        let fraction = if transfer.total > 0 {
            transfer.sent as f32 / transfer.total as f32
        } else {
            0.0
        };
        column = column.child(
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
                            "Sending to {} — {} of {}",
                            transfer.alias,
                            format_bytes(transfer.sent),
                            format_bytes(transfer.total)
                        )),
                )
                .child(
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
                        ),
                )
                .child(widgets::text_button(theme, "cancel-send", "Cancel", {
                    move |_, _, cx| {
                        for_cancel.update(cx, |this, cx| {
                            this.cancel_send(cx);
                        });
                    }
                })),
        );
    }

    for line in log {
        column = column.child(
            div()
                .text_size(px(text::BODY_SMALL))
                .text_color(colors.on_surface_variant)
                .child(line),
        );
    }

    column
}
