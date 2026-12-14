//! Send tab: pick files or folders, type a message, send to a nearby
//! device — in single mode (tap to send) or multiple mode (queue devices,
//! then send to all).

use gpui::{App, Entity, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::Root;
use crate::app::State;
use crate::icons;
use crate::network::format_bytes;
use crate::pages::{Page, device_label};
use crate::storage::{SendMode, Settings};
use crate::theme::text;
use crate::widgets::{self, Theme};

pub fn render(
    theme: Theme,
    state: &State,
    root: &Entity<Root>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let snapshot = state.read(cx);
    let colors = theme.colors;
    let theme = &theme;
    let devices = snapshot.devices.clone();
    let selected = snapshot.selected.clone();
    let selected_bytes = snapshot.selected_bytes;
    let sending = snapshot.sending.clone();
    let scanning = snapshot.scanning;
    let text_field = snapshot.text_field.clone();
    let message_text = text_field.value(cx);
    let queue = snapshot.send_queue.clone();
    let send_mode = snapshot.storage.settings().send_mode;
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
    let for_paste = state.clone();
    let root_manual = root.clone();
    let root_link = root.clone();
    let root_favorites = root.clone();
    let root_selected = root.clone();
    let state_start_queue = state.clone();

    let mut picked = div().flex().flex_col().gap(px(4.));
    for (index, path) in selected.iter().enumerate() {
        let state_open = state.clone();
        let path_open = path.clone();
        picked = picked.child(
            div()
                .id(format!("picked-{index}"))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    state_open.update(cx, |this, _cx| this.open_path(&path_open));
                })
                .child(theme.icon(icons::file_icon(None), colors.on_surface_variant, 18.))
                .child(
                    div()
                        .text_size(px(text::BODY_MEDIUM))
                        .text_color(colors.on_surface)
                        .flex_1()
                        .child(path.display().to_string()),
                ),
        );
    }

    let in_multiple = send_mode == SendMode::Multiple;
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
    for device in &devices {
        let is_favorite = snapshot.storage.is_favorite(&device.fingerprint);
        let queued = queue.iter().any(|d| d.fingerprint == device.fingerprint);
        let state_for_device = state.clone();
        let send_device = device.clone();
        let text_device = device.clone();
        let fav_device = device.clone();
        let root_info = root.clone();
        let info_device = device.clone();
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
                            .child(device_label(device)),
                    )
                    .child(
                        div()
                            .text_size(px(text::BODY_SMALL))
                            .text_color(colors.on_surface_variant)
                            .child(format!("{}:{}", device.address, device.port)),
                    ),
            )
            .child(widgets::icon_button(
                theme,
                format!("fav-{}", device.fingerprint),
                if is_favorite {
                    icons::STAR
                } else {
                    icons::FAVORITE
                },
                {
                    let state_handle = state_for_device.clone();
                    move |_, _, cx| {
                        cx.stop_propagation();
                        state_handle.update(cx, |this, cx| {
                            this.toggle_favorite(&fav_device, cx);
                        });
                    }
                },
            ))
            .child(widgets::icon_button(
                theme,
                format!("info-{}", device.fingerprint),
                icons::INFO_OUTLINE,
                move |_, _, cx| {
                    cx.stop_propagation();
                    root_info.update(cx, |this, cx| {
                        this.page = Some(Page::DeviceDetails(Box::new(info_device.clone())));
                        cx.notify();
                    });
                },
            ))
            .child(widgets::text_button(
                theme,
                format!("text-{}", device.fingerprint),
                "Message",
                {
                    let state_handle = state_for_device.clone();
                    move |_, _, cx| {
                        cx.stop_propagation();
                        state_handle.update(cx, |this, cx| {
                            this.send_text_to(text_device.clone(), cx);
                        });
                    }
                },
            ));
        if in_multiple {
            row = row.child(theme.icon(
                if queued {
                    icons::CHECK_CIRCLE
                } else {
                    icons::RADIO_BUTTON_UNCHECKED
                },
                if queued {
                    colors.primary
                } else {
                    colors.on_surface_variant
                },
                24.,
            ));
        }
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
        .id("send-scroll")
        .flex()
        .flex_col()
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p_4()
                .child(
                    div()
                        .flex()
                        .w_full()
                        .justify_end()
                        .gap(px(4.))
                        .child(widgets::icon_button(
                            theme,
                            "send-manual",
                            icons::ADD,
                            move |_, _w, cx| {
                                root_manual.update(cx, |this, cx| {
                                    this.page = Some(Page::ManualAddress);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(widgets::icon_button(
                            theme,
                            "send-favorites",
                            icons::STAR,
                            move |_, _w, cx| {
                                root_favorites.update(cx, |this, cx| {
                                    this.page = Some(Page::Favorites);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(widgets::icon_button(
                            theme,
                            "send-link",
                            icons::LINK,
                            move |_, _w, cx| {
                                root_link.update(cx, |this, cx| {
                                    this.page = Some(Page::WebShare);
                                    cx.notify();
                                });
                            },
                        )),
                )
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
                .child(picked),
        );

    if !selected.is_empty() || !message_text.trim().is_empty() {
        let total_items = selected.len() + usize::from(!message_text.trim().is_empty());
        column = column.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .child(
                    div()
                        .text_size(px(text::BODY_MEDIUM))
                        .text_color(colors.on_surface_variant)
                        .child(format!(
                            "{} item(s) · {}",
                            total_items,
                            format_bytes(selected_bytes)
                        )),
                )
                .child(widgets::text_button(
                    theme,
                    "view-selected",
                    "Details",
                    move |_, _w, cx| {
                        root_selected.update(cx, |this, cx| {
                            this.page = Some(Page::SelectedFiles);
                            cx.notify();
                        });
                    },
                ))
                .child(widgets::text_button(theme, "clear-selected", "Clear", {
                    move |_, _, cx| {
                        for_clear.update(cx, |this, cx| {
                            this.clear_selected(cx);
                        });
                    }
                })),
        );
    }

    // Mode switch: Single | Multiple | Link.
    let state_single = state.clone();
    let state_multiple = state.clone();
    let root_mode_link = root.clone();
    column = column.child(
        div()
            .flex()
            .gap(px(8.))
            .px(px(16.))
            .child(if in_multiple {
                widgets::outlined_button(theme, "mode-single", "Single", move |_, _w, cx| {
                    state_single.update(cx, |this, cx| {
                        this.patch_settings(|s: &mut Settings| s.send_mode = SendMode::Single, cx);
                    });
                })
                .into_any_element()
            } else {
                widgets::filled_button(theme, "mode-single", "Single", move |_, _w, cx| {
                    state_single.update(cx, |this, cx| {
                        this.patch_settings(|s: &mut Settings| s.send_mode = SendMode::Single, cx);
                    });
                })
                .into_any_element()
            })
            .child(if in_multiple {
                widgets::filled_button(theme, "mode-multiple", "Multiple", move |_, _w, cx| {
                    state_multiple.update(cx, |this, cx| {
                        this.patch_settings(
                            |s: &mut Settings| s.send_mode = SendMode::Multiple,
                            cx,
                        );
                    });
                })
                .into_any_element()
            } else {
                widgets::outlined_button(theme, "mode-multiple", "Multiple", move |_, _w, cx| {
                    state_multiple.update(cx, |this, cx| {
                        this.patch_settings(
                            |s: &mut Settings| s.send_mode = SendMode::Multiple,
                            cx,
                        );
                    });
                })
                .into_any_element()
            })
            .child(widgets::outlined_button(
                theme,
                "mode-link",
                "Link",
                move |_, _w, cx| {
                    root_mode_link.update(cx, |this, cx| {
                        this.page = Some(Page::WebShare);
                        cx.notify();
                    });
                },
            )),
    );

    column = column
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(16.))
                .child(theme.icon(icons::NOTES, colors.on_surface, 24.))
                .child(div().flex().flex_1().child(text_field.view(theme, cx)))
                .child(widgets::icon_button(
                    theme,
                    "paste-message",
                    icons::CONTENT_PASTE,
                    move |_, _w, cx| {
                        for_paste.update(cx, |this, cx| this.paste_into_message(cx));
                    },
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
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
        .child(div().px(px(16.)).child(list));

    if in_multiple && !queue.is_empty() {
        column = column.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .px(px(16.))
                .child(
                    div()
                        .text_size(px(text::BODY_MEDIUM))
                        .text_color(colors.on_surface)
                        .child(format!("{} device(s) queued", queue.len())),
                )
                .child(widgets::filled_button(
                    theme,
                    "send-to-queued",
                    "Send to queued devices",
                    move |_, _w, cx| {
                        state_start_queue.update(cx, |this, cx| this.start_queue_send(cx));
                    },
                )),
        );
    }

    if let Some(transfer) = sending {
        let fraction = if transfer.total > 0 {
            transfer.sent as f32 / transfer.total as f32
        } else {
            0.0
        };
        column = column.child(
            div().px(px(16.)).child(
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
            ),
        );
    }

    for line in log {
        column = column.child(
            div()
                .px(px(16.))
                .text_size(px(text::BODY_SMALL))
                .text_color(colors.on_surface_variant)
                .child(line),
        );
    }

    column
}
