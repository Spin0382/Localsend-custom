//! Receive tab: the device identity, the local addresses, the pending
//! request (with file selection, renaming and destination) and the
//! progress of the running receive.

use gpui::{
    AnimationExt, App, ClipboardItem, Entity, IntoElement, ParentElement, Styled, Window, div,
    prelude::*, px,
};

use crate::Root;
use crate::app::{State, open_with_system};
use crate::icons;
use crate::logo;
use crate::network::{Answer, format_bytes};
use crate::pages::Page;
use crate::theme::text;
use crate::widgets::{self, Theme};

/// The logo of the Receive tab; it rotates only while the server runs.
pub fn logo_with_spin(theme: Theme, running: bool) -> impl IntoElement {
    let svg = gpui::svg().data(logo::LOGO_BYTES);
    let svg = if running {
        svg.with_animation(
            "logo-spin",
            gpui::Animation::new(std::time::Duration::from_secs(15)).repeat(),
            |el, delta| {
                el.with_transformation(gpui::Transformation::rotate(gpui::radians(
                    delta * std::f32::consts::TAU,
                )))
            },
        )
        .into_any_element()
    } else {
        svg.into_any_element()
    };
    div()
        .size(px(200.))
        .child(svg)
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
    let alias = snapshot.alias();
    let running = snapshot.running;
    let port = snapshot.port;
    let ips = snapshot.local_ips.join("  ");
    let visual_id = snapshot
        .local_ips
        .iter()
        .filter_map(|ip| ip.parse::<std::net::Ipv4Addr>().ok())
        .next()
        .map(|ip| format!("#{}", ip.octets()[3]));
    let pending = snapshot.pending.clone();
    let receive = snapshot.receive.clone();
    let error = snapshot.error.clone();
    let show_info = snapshot.show_info;
    let notice = snapshot.notice.clone();
    let last_message = snapshot.last_message.clone();
    let selection = snapshot.receive_selection.clone();
    let renames = snapshot.receive_renames.clone();
    let editing = snapshot.editing_file.clone();
    let rename_field = snapshot.rename_field.clone();
    let destination = snapshot
        .receive_destination
        .clone()
        .unwrap_or_else(|| snapshot.storage.destination());

    let state_info = state.clone();
    let state_accept = state.clone();
    let state_pair = state.clone();
    let state_notice = state.clone();
    let state_message = state.clone();
    let state_decline = state.clone();
    let state_cancel = state.clone();
    let state_dest = state.clone();
    let state_select_all = state.clone();
    let root_web = root.clone();
    let root_history = root.clone();

    div()
        .id("receive-scroll")
        .flex()
        .flex_col()
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .p_4()
                .child(
                    div()
                        .flex()
                        .w_full()
                        .justify_end()
                        .gap(px(4.))
                        .child(widgets::icon_button(theme, "receive-link", icons::LINK, move |_, _w, cx| {
                            root_web.update(cx, |this, cx| {
                                this.page = Some(Page::WebShare);
                                cx.notify();
                            });
                        }))
                        .child(widgets::icon_button(theme, "receive-history", icons::HISTORY, move |_, _w, cx| {
                            root_history.update(cx, |this, cx| {
                                this.page = Some(Page::History);
                                cx.notify();
                            });
                        }))
                        .child(widgets::icon_button(theme, "receive-info", icons::INFO_OUTLINE, move |_, _w, cx| {
                            state_info.update(cx, |this, cx| this.toggle_info(cx));
                        })),
                )
                .when(show_info, |el| {
                    el.child(
                        theme
                            .card()
                            .flex_col()
                            .gap(px(6.))
                            .p_4()
                            .child(theme.body(
                                "LocalSend lets you send files and messages securely to nearby devices \
                                 over your local network — no internet, no accounts, no tracking."
                                    .to_string(),
                                colors.on_surface,
                                text::BODY_MEDIUM,
                            ))
                            .child(theme.body(
                                "When “encryption” is on, the connection is protected with HTTPS and \
                                 devices are identified by their certificate fingerprint. \
                                 Tap ⓘ again to hide this box."
                                    .to_string(),
                                colors.on_surface_variant,
                                text::BODY_MEDIUM,
                            )),
                    )
                })
                .child(logo_with_spin(theme.clone(), running))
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
                .when_some(visual_id, |el, id| {
                    el.child(
                        div()
                            .text_size(px(text::BODY_SMALL))
                            .text_color(colors.on_surface_variant)
                            .child(format!("Manual address: {id}")),
                    )
                })
                .child(
                    div()
                        .text_size(px(text::BODY_SMALL))
                        .text_color(colors.on_surface_variant)
                        .child(subtitle(running, port)),
                )
                .when_some(notice, |el, msg| {
                    el.child(
                        theme
                            .card()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .p_4()
                            .child(
                                div()
                                    .flex_1()
                                    .child(theme.body(msg, colors.on_surface, text::BODY_MEDIUM)),
                            )
                            .child(widgets::icon_button(
                                theme,
                                "notice-close",
                                icons::CLOSE,
                                move |_, _, cx| {
                                    state_notice
                                        .update(cx, |this, cx| this.clear_notice(cx));
                                },
                            )),
                    )
                })
                .when_some(pending, |el, request| {
                    let mut card = theme.card().flex_col().p_4().gap(px(6.));
                    let mut heading = format!(
                        "{} wants to send {} file(s) ({})",
                        request.alias,
                        request.files.len(),
                        format_bytes(request.size)
                    );
                    if let Some(model) = &request.device_model
                        && !model.is_empty()
                    {
                        heading.push_str(&format!(" · {model}"));
                    }
                    card = card.child(
                        div()
                            .text_size(px(text::TITLE_MEDIUM))
                            .text_color(colors.on_surface)
                            .child(heading),
                    );
                    // Select all / none.
                    let all_selected = request
                        .files
                        .iter()
                        .all(|(id, _)| selection.as_ref().is_none_or(|s| s.contains(id)));
                    card = card.child(
                        div().flex().gap(px(4.)).child(widgets::text_button(
                            theme,
                            "receive-select-all",
                            if all_selected { "Deselect all" } else { "Select all" },
                            {
                                let state_handle = state_select_all.clone();
                                move |_, _, cx| {
                                    state_handle.update(cx, |this, cx| {
                                        this.set_all_receive(!all_selected, cx);
                                    });
                                }
                            },
                        )),
                    );
                    for (id, file) in request.files.iter() {
                        let checked = selection.as_ref().is_none_or(|s| s.contains(id));
                        let display_name = renames.get(id).cloned().unwrap_or_else(|| file.file_name.clone());
                        let state_toggle = state.clone();
                        let state_rename = state.clone();
                        let id_toggle = id.clone();
                        let id_rename = id.clone();
                        let name_for_rename = display_name.clone();
                        let mut row_el = div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(widgets::icon_button(
                                theme,
                                format!("receive-check-{id}"),
                                if checked { icons::CHECK_CIRCLE } else { icons::RADIO_BUTTON_UNCHECKED },
                                move |_, _, cx| {
                                    state_toggle.update(cx, |this, cx| {
                                        this.toggle_receive_file(&id_toggle, cx);
                                    });
                                },
                            ))
                            .child(theme.icon(
                                icons::file_icon(Some(&file.file_type)),
                                colors.on_surface_variant,
                                18.,
                            ));
                        if editing.as_deref() == Some(id.as_str()) {
                            let state_apply = state.clone();
                            let state_cancel_rename = state.clone();
                            row_el = row_el
                                .child(div().flex_1().child(rename_field.view(theme, cx)))
                                .child(widgets::text_button(theme, format!("receive-rename-save-{id}"), "Save", move |_, _, cx| {
                                    state_apply.update(cx, |this, cx| this.apply_rename(cx));
                                }))
                                .child(widgets::text_button(theme, format!("receive-rename-cancel-{id}"), "Cancel", move |_, _, cx| {
                                    state_cancel_rename.update(cx, |this, cx| this.cancel_rename(cx));
                                }));
                        } else {
                            let name_button = div()
                                .id(format!("receive-file-{id}"))
                                .flex_1()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    state_rename.update(cx, |this, cx| {
                                        this.start_rename(&id_rename, &name_for_rename, cx);
                                    });
                                })
                                .child(
                                    div()
                                        .text_size(px(text::BODY_SMALL))
                                        .text_color(colors.on_surface)
                                        .child(display_name),
                                );
                            row_el = row_el.child(name_button);
                        }
                        row_el = row_el.child(
                            div()
                                .text_size(px(text::BODY_SMALL))
                                .text_color(colors.on_surface_variant)
                                .child(format_bytes(file.size)),
                        );
                        card = card.child(row_el);
                    }
                    // Destination.
                    card = card.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pt(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(text::BODY_SMALL))
                                    .text_color(colors.on_surface_variant)
                                    .child(format!("Save to: {}", destination.display())),
                            )
                            .child(widgets::text_button(theme, "receive-destination", "Change…", move |_, _, cx| {
                                state_dest.update(cx, |this, cx| {
                                    this.pick_receive_destination(cx);
                                });
                            })),
                    );
                    let verified = request.verified;
                    let mut buttons = div()
                        .flex()
                        .gap(px(8.))
                        .pt(px(6.))
                        .child(widgets::filled_button(theme, "accept", "Accept", {
                            let state_handle = state_accept.clone();
                            move |_, _, cx| {
                                state_handle.update(cx, |this, cx| {
                                    this.accept_selected(cx);
                                });
                            }
                        }))
                        .child(widgets::text_button(theme, "decline", "Decline", {
                            let state_handle = state_decline.clone();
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
                                let state_handle = state_pair.clone();
                                move |_, _, cx| {
                                    state_handle.update(cx, |this, cx| {
                                        this.accept_selected_and_pair(cx);
                                    });
                                }
                            },
                        ));
                    }
                    card = card.child(buttons);
                    el.child(card)
                })
                .when_some(last_message, |el, (alias, message)| {
                    let is_link = message.trim_start().starts_with("http://")
                        || message.trim_start().starts_with("https://");
                    let copy_text = message.clone();
                    let open_text = message.clone();
                    el.child(
                        theme
                            .card()
                            .flex_col()
                            .gap(px(6.))
                            .p_4()
                            .child(theme.body(
                                format!("Message from {alias}"),
                                colors.on_surface,
                                text::TITLE_MEDIUM,
                            ))
                            .child(theme.body(message, colors.on_surface, text::BODY_MEDIUM))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(widgets::text_button(theme, "message-copy", "Copy", move |_, _w, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                                    }))
                                    .when(is_link, |r| {
                                        r.child(widgets::text_button(theme, "message-open", "Open", move |_, _w, _cx| {
                                            open_with_system(std::path::Path::new(open_text.trim()));
                                        }))
                                    })
                                    .child(div().flex_1())
                                    .child(widgets::icon_button(
                                        theme,
                                        "message-close",
                                        icons::CLOSE,
                                        move |_, _, cx| {
                                            state_message.update(cx, |this, cx| this.clear_message(cx));
                                        },
                                    )),
                            ),
                    )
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
                                    let state_handle = state_cancel.clone();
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
                }),
        )
}

fn subtitle(running: bool, port: u16) -> String {
    if running {
        format!("Running on port {port}")
    } else {
        "Starting the server…".to_string()
    }
}
