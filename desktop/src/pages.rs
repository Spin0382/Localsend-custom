//! Full-screen routes pushed over the tabs, as in Flutter: history, web
//! share, favorites, manual address, device details, verification, the
//! selected-files list, network interfaces, troubleshooting and about.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use gpui::{App, ClipboardItem, Entity, IntoElement, ParentElement, Styled, div, prelude::*, px};

use crate::Root;
use crate::app::{State, WebModeUi, open_with_system};
use crate::icons;
use crate::network::{Device, format_bytes};
use crate::storage::Settings;
use crate::text_field::TextField;
use crate::theme::text;
use crate::widgets::{self, Theme};

/// A pushed page; `None` shows the tab content.
#[derive(Clone)]
pub enum Page {
    History,
    WebShare,
    Favorites,
    ManualAddress,
    DeviceDetails(Box<Device>),
    Verify { alias: String, fingerprint: String },
    SelectedFiles,
    NetworkInterfaces,
    Troubleshoot,
    About,
}

pub fn render(
    theme: Theme,
    state: &State,
    root: &Entity<Root>,
    page: &Page,
    cx: &mut App,
) -> impl IntoElement {
    let (title, body): (String, gpui::AnyElement) = match page {
        Page::History => (
            "History".into(),
            history(&theme, state, cx).into_any_element(),
        ),
        Page::WebShare => (
            "Share via link".into(),
            web_share(&theme, state, cx).into_any_element(),
        ),
        Page::Favorites => (
            "Favorites".into(),
            favorites(&theme, state, root, cx).into_any_element(),
        ),
        Page::ManualAddress => (
            "Manual address".into(),
            manual_address(&theme, state, root, cx).into_any_element(),
        ),
        Page::DeviceDetails(device) => (
            device.alias.clone(),
            device_details(&theme, state, device, root, cx).into_any_element(),
        ),
        Page::Verify { alias, fingerprint } => (
            format!("Verify {alias}"),
            verify(&theme, state, alias, fingerprint, cx).into_any_element(),
        ),
        Page::SelectedFiles => (
            "Selected files".into(),
            selected_files(&theme, state, root, cx).into_any_element(),
        ),
        Page::NetworkInterfaces => (
            "Network interfaces".into(),
            network_interfaces(&theme, state, cx).into_any_element(),
        ),
        Page::Troubleshoot => (
            "Troubleshooting".into(),
            troubleshoot(&theme).into_any_element(),
        ),
        Page::About => ("About".into(), about(&theme, state, cx).into_any_element()),
    };

    let root_back = root.clone();
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(16.))
                .py(px(8.))
                .child(widgets::icon_button(
                    &theme,
                    "page-back",
                    icons::ARROW_BACK,
                    move |_, _w, cx| {
                        root_back.update(cx, |this, cx| {
                            this.page = None;
                            cx.notify();
                        });
                    },
                ))
                .child(theme.body(title, theme.colors.on_surface, text::TITLE_LARGE)),
        )
        .child(
            div()
                .id("page-scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(div().flex().flex_col().gap(px(12.)).p(px(16.)).child(body)),
        )
}

fn section(theme: &Theme, title: &str) -> impl IntoElement {
    theme.body(title, theme.colors.on_surface, text::TITLE_MEDIUM)
}

fn note(theme: &Theme, text: &str) -> impl IntoElement {
    theme.body(
        text.to_string(),
        theme.colors.on_surface_variant,
        text::BODY_MEDIUM,
    )
}

/// `YYYY-MM-DD HH:MM` from epoch seconds (civil-from-days, no chrono).
fn format_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let tod = secs % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100 + yoe / 400);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        tod / 3600,
        (tod % 3600) / 60
    )
}

fn history(theme: &Theme, state: &State, cx: &mut App) -> impl IntoElement {
    let app = state.read(cx);
    let entries = app.storage.settings().history.clone();
    let confirm = app.confirm_clear_history;
    let has_entries = !entries.is_empty();
    let state_open = state.clone();
    let state_clear = state.clone();
    let state_confirm = state.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(widgets::outlined_button(
                    theme,
                    "history-open",
                    "Open destination folder",
                    move |_, _w, cx| {
                        let dest = state_open.read(cx).storage.destination();
                        open_with_system(&dest);
                    },
                ))
                .when(has_entries, |r| {
                    r.child(if confirm {
                        widgets::filled_button(
                            theme,
                            "history-clear-confirm",
                            "Tap again to clear",
                            move |_, _w, cx| {
                                state_clear.update(cx, |this, cx| this.clear_history(cx));
                            },
                        )
                        .into_any_element()
                    } else {
                        widgets::outlined_button(
                            theme,
                            "history-clear",
                            "Clear history",
                            move |_, _w, cx| {
                                state_confirm.update(cx, |this, cx| {
                                    this.confirm_clear_history = true;
                                    cx.notify();
                                });
                            },
                        )
                        .into_any_element()
                    })
                }),
        )
        .child(if has_entries {
            let mut col = div().flex().flex_col();
            for (index, entry) in entries.iter().enumerate() {
                let state_delete = state.clone();
                let state_open_file = state.clone();
                let path = PathBuf::from(&entry.path);
                let sub = format!(
                    "{} · {} · {}",
                    format_timestamp(entry.timestamp),
                    format_bytes(entry.file_size),
                    entry.sender_alias
                );
                col = col.child(
                    theme
                        .card()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .child(theme.icon(
                            icons::file_icon(Some(&entry.file_type)),
                            theme.colors.on_surface_variant,
                            24.,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(
                                    theme.label(entry.file_name.clone(), theme.colors.on_surface),
                                )
                                .child(theme.body(
                                    sub,
                                    theme.colors.on_surface_variant,
                                    text::BODY_SMALL,
                                ))
                                .child(theme.body(
                                    entry.path.clone(),
                                    theme.colors.on_surface_variant,
                                    text::BODY_SMALL,
                                )),
                        )
                        .child(widgets::icon_button(
                            theme,
                            format!("history-open-{index}"),
                            icons::OPEN_IN_NEW,
                            move |_, _w, cx| {
                                state_open_file.update(cx, |this, _cx| this.open_path(&path));
                            },
                        ))
                        .child(widgets::icon_button(
                            theme,
                            format!("history-delete-{index}"),
                            icons::DELETE,
                            move |_, _w, cx| {
                                state_delete
                                    .update(cx, |this, cx| this.remove_history_entry(index, cx));
                            },
                        )),
                );
            }
            col.into_any_element()
        } else {
            note(theme, "Received files will show up here.").into_any_element()
        })
}

fn web_share(theme: &Theme, state: &State, cx: &mut App) -> impl IntoElement {
    let app = state.read(cx);
    let settings = app.storage.settings().clone();
    let mode = app.web_mode.clone();
    let ips = app.local_ips.clone();
    let pending = app.web_pending.clone();
    let port = app.port;
    let pin = app.current_web_pin();
    let c = theme.colors;

    let mut col = div().flex().flex_col().gap(px(12.));

    match &mode {
        WebModeUi::Disabled => {
            let state_up = state.clone();
            let state_down = state.clone();
            let has_selection = !app.selected.is_empty();
            col = col
                .child(note(
                    theme,
                    "Let other people download files from this device, or upload files to it, \
                     through the browser — no app needed.",
                ))
                .child(widgets::filled_button(
                    theme,
                    "web-upload-start",
                    "Receive files via link",
                    move |_, _w, cx| {
                        state_up.update(cx, |this, cx| this.start_web_upload(cx));
                    },
                ));
            if has_selection {
                col = col.child(widgets::outlined_button(
                    theme,
                    "web-download-start",
                    "Share selected files by link",
                    move |_, _w, cx| {
                        state_down.update(cx, |this, cx| this.start_web_download(cx));
                    },
                ));
            }
        }
        WebModeUi::Upload { .. } => {
            let scheme = if settings.encryption { "https" } else { "http" };
            for ip in &ips {
                let url = match &pin {
                    Some(pin) => format!("{scheme}://{ip}:{port}?pin={pin}"),
                    None => format!("{scheme}://{ip}:{port}"),
                };
                let url_copy = url.clone();
                col = col.child(
                    theme
                        .card()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .p(px(12.))
                        .child(theme.body(url.clone(), c.on_surface, text::BODY_MEDIUM))
                        .child(widgets::icon_button(
                            theme,
                            format!("web-copy-{ip}"),
                            icons::CONTENT_COPY,
                            move |_, _w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url_copy.clone()));
                            },
                        )),
                );
            }
            col = col.child(note(
                theme,
                "Anyone on the network with this link can upload files to this device.",
            ));
        }
        WebModeUi::Download { files } => {
            col = col.child(section(theme, "Shared files"));
            for (name, _path, size) in files {
                let _ = _path;
                col = col.child(
                    theme
                        .card()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .child(theme.icon(icons::INSERT_DRIVE_FILE, c.on_surface_variant, 24.))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .child(theme.label(name.clone(), c.on_surface))
                                .child(theme.body(
                                    format_bytes(*size),
                                    c.on_surface_variant,
                                    text::BODY_SMALL,
                                )),
                        ),
                );
            }
            for ip in &ips {
                let scheme = if settings.encryption { "https" } else { "http" };
                let url = match &pin {
                    Some(pin) => format!("{scheme}://{ip}:{port}?pin={pin}"),
                    None => format!("{scheme}://{ip}:{port}"),
                };
                let url_copy = url.clone();
                col = col.child(
                    theme
                        .card()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .p(px(12.))
                        .child(theme.body(url.clone(), c.on_surface, text::BODY_MEDIUM))
                        .child(widgets::icon_button(
                            theme,
                            format!("web-download-copy-{ip}"),
                            icons::CONTENT_COPY,
                            move |_, _w, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url_copy.clone()));
                            },
                        )),
                );
            }
        }
    }

    // Toggles (live while the web share runs).
    let has_encryption = settings.encryption;
    let state_enc = state.clone();
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(widgets::icon_button(
                theme,
                "web-encryption",
                if has_encryption {
                    icons::LOCK
                } else {
                    icons::LOCK_OPEN
                },
                move |_, _w, cx| {
                    state_enc.update(cx, |this, cx| {
                        let next = !this.storage.settings().encryption;
                        this.patch_settings(move |s: &mut Settings| s.encryption = next, cx);
                    });
                },
            ))
            .child(theme.label(
                if has_encryption {
                    "Encrypted (HTTPS)"
                } else {
                    "Not encrypted (HTTP)"
                },
                c.on_surface,
            )),
    );
    let auto_accept = settings.share_via_link_auto_accept;
    let state_auto = state.clone();
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(widgets::icon_button(
                theme,
                "web-auto-accept",
                if auto_accept {
                    icons::CHECK_CIRCLE
                } else {
                    icons::RADIO_BUTTON_UNCHECKED
                },
                move |_, _w, cx| {
                    state_auto.update(cx, |this, cx| {
                        let next = !this.storage.settings().share_via_link_auto_accept;
                        this.patch_settings(
                            move |s: &mut Settings| s.share_via_link_auto_accept = next,
                            cx,
                        );
                    });
                },
            ))
            .child(theme.label("Automatically accept requests", c.on_surface)),
    );
    let pin_on = pin.is_some();
    let state_pin = state.clone();
    col = col.child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(widgets::icon_button(
                theme,
                "web-require-pin",
                if pin_on {
                    icons::CHECK_CIRCLE
                } else {
                    icons::RADIO_BUTTON_UNCHECKED
                },
                move |_, _w, cx| {
                    state_pin.update(cx, |this, cx| {
                        if this.current_web_pin().is_some() {
                            this.set_web_pin(None, cx);
                        } else {
                            this.generate_web_pin(cx);
                        }
                    });
                },
            ))
            .child(theme.label("Require PIN", c.on_surface)),
    );
    if let Some(pin) = &pin {
        col = col.child(note(theme, &format!("PIN: {pin}")));
    }

    // Pending browser requests.
    for pending_req in &pending {
        let session = pending_req.session_id.clone();
        let state_accept = state.clone();
        let state_decline = state.clone();
        let status = match &pending_req.accepted {
            Some(true) => "Accepted",
            Some(false) => "Declined",
            None => "Waiting",
        };
        col = col.child(
            theme
                .card()
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(
                            theme.label(format!("{} ({})", pending_req.ip, status), c.on_surface),
                        )
                        .child(theme.body(
                            pending_req.user_agent.clone().unwrap_or_default(),
                            c.on_surface_variant,
                            text::BODY_SMALL,
                        )),
                )
                .when(pending_req.accepted.is_none(), |r| {
                    let s = session.clone();
                    let session_decline = session.clone();
                    let session_accept = session.clone();
                    r.child(widgets::text_button(
                        theme,
                        format!("web-decline-{s}"),
                        "Decline",
                        move |_, _w, cx| {
                            state_decline.update(cx, |this, cx| {
                                this.answer_web(session_decline.clone(), false, cx)
                            });
                        },
                    ))
                    .child(widgets::filled_button(
                        theme,
                        format!("web-accept-{s}"),
                        "Accept",
                        move |_, _w, cx| {
                            state_accept.update(cx, |this, cx| {
                                this.answer_web(session_accept.clone(), true, cx)
                            });
                        },
                    ))
                }),
        );
    }

    if !matches!(mode, WebModeUi::Disabled) {
        let state_stop = state.clone();
        col = col.child(widgets::outlined_button(
            theme,
            "web-stop",
            "Stop sharing",
            move |_, _w, cx| {
                state_stop.update(cx, |this, cx| this.clear_web(cx));
            },
        ));
    }
    col
}

fn favorites(theme: &Theme, state: &State, root: &Entity<Root>, cx: &mut App) -> impl IntoElement {
    let app = state.read(cx);
    let favorites = app.storage.settings().favorites.clone();
    let c = theme.colors;
    if favorites.is_empty() {
        return note(theme, "-starred devices you send to often will appear here. Tap the star on a device to add it.").into_any_element();
    }
    let mut col = div().flex().flex_col().gap(px(8.));
    for fav in &favorites {
        let state_del = state.clone();
        let state_probe = state.clone();
        let root_probe = root.clone();
        let fp = fav.fingerprint.clone();
        let host = fav.ip.clone().unwrap_or_default();
        let probe_port = fav.port;
        let probe_https = fav.https;
        let detail = fav
            .ip
            .as_ref()
            .map(|ip| format!("{ip}:{}", fav.port))
            .unwrap_or_else(|| "Address unknown — device not seen yet".into());
        let host_send = host.clone();
        col = col.child(
            theme
                .card()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(12.))
                .child(theme.icon(icons::STAR, c.primary, 24.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(theme.label(fav.alias.clone(), c.on_surface))
                        .child(theme.body(detail, c.on_surface_variant, text::BODY_SMALL)),
                )
                .child(widgets::text_button(
                    theme,
                    format!("fav-send-{fp}"),
                    "Send",
                    move |_, _w, cx| {
                        state_probe.update(cx, |this, cx| {
                            this.probe_host(host_send.clone(), probe_port, probe_https, cx);
                        });
                        root_probe.update(cx, |this, cx| {
                            this.page = Some(Page::ManualAddress);
                            cx.notify();
                        });
                    },
                ))
                .child(widgets::icon_button(
                    theme,
                    format!("fav-delete-{fp}"),
                    icons::DELETE,
                    move |_, _w, cx| {
                        state_del.update(cx, |this, cx| this.remove_favorite(&fp, cx));
                    },
                )),
        );
    }
    col.into_any_element()
}

fn manual_address(
    theme: &Theme,
    state: &State,
    root: &Entity<Root>,
    cx: &mut App,
) -> impl IntoElement {
    let app = state.read(cx);
    let manual_field: TextField = app.manual_field.clone();
    let port_field: TextField = app.manual_port_field.clone();
    let found = app.manual_device.clone();
    let has_selection = !app.selected.is_empty() || !app.text_field.value(cx).trim().is_empty();
    let state_go = state.clone();
    let state_send = state.clone();
    let c = theme.colors;
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(note(theme, "Type an IP address, or # followed by the last digits of its address, of the other device."))
        .child(manual_field.view(theme, cx))
        .child(port_field.view(theme, cx))
        .child(widgets::filled_button(theme, "manual-connect", "Connect", move |_, _w, cx| {
            state_go.update(cx, |this, cx| this.discover_manual(cx));
        }));
    if let Some(device) = found {
        let root_details = root.clone();
        let dev_details = device.clone();
        let label = device_label(&device);
        col = col.child(
            theme
                .card()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(theme.label(label, c.on_surface))
                        .child(theme.body(
                            format!("{}:{}", device.address, device.port),
                            c.on_surface_variant,
                            text::BODY_SMALL,
                        )),
                )
                .child(widgets::icon_button(
                    theme,
                    "manual-details",
                    icons::INFO_OUTLINE,
                    move |_, _w, cx| {
                        root_details.update(cx, |this, cx| {
                            this.page = Some(Page::DeviceDetails(Box::new(dev_details.clone())));
                            cx.notify();
                        });
                    },
                ))
                .when(has_selection, |r| {
                    let dev = device.clone();
                    r.child(widgets::filled_button(
                        theme,
                        "manual-send",
                        "Send",
                        move |_, _w, cx| {
                            state_send.update(cx, |this, cx| this.send_to(dev.clone(), cx));
                        },
                    ))
                }),
        );
    }
    col
}

pub fn device_label(device: &Device) -> String {
    match &device.device_model {
        Some(model) if !model.is_empty() => format!("{} ({})", device.alias, model),
        _ => device.alias.clone(),
    }
}

fn device_details(
    theme: &Theme,
    state: &State,
    device: &Device,
    root: &Entity<Root>,
    cx: &mut App,
) -> impl IntoElement {
    let app = state.read(cx);
    let is_favorite = app.storage.is_favorite(&device.fingerprint);
    let c = theme.colors;
    let state_fav = state.clone();
    let dev = device.clone();

    let dev_raw = device.clone();
    let root_verify = root.clone();
    let mut col = div().flex().flex_col().gap(px(12.));
    col = col.child(
        div()
            .flex()
            .gap(px(8.))
            .child(widgets::outlined_button(
                theme,
                "device-favorite",
                if is_favorite {
                    "Remove from favorites"
                } else {
                    "Add to favorites"
                },
                move |_, _w, cx| {
                    state_fav.update(cx, |this, cx| this.toggle_favorite(&dev, cx));
                },
            ))
            .child(widgets::outlined_button(
                theme,
                "device-verify",
                "Verify device",
                move |_, _w, cx| {
                    root_verify.update(cx, |this, cx| {
                        this.page = Some(Page::Verify {
                            alias: dev_raw.alias.clone(),
                            fingerprint: dev_raw.fingerprint.clone(),
                        });
                        cx.notify();
                    });
                },
            )),
    );

    let detail_row = |label: &str, value: &str| {
        div()
            .flex()
            .gap(px(16.))
            .child(div().w(px(160.)).child(theme.body(
                label.to_string(),
                c.on_surface_variant,
                text::BODY_MEDIUM,
            )))
            .child(theme.body(value.to_string(), c.on_surface, text::BODY_MEDIUM))
    };
    col = col.child(detail_row("Alias", &device.alias));
    if let Some(model) = &device.device_model {
        col = col.child(detail_row("Model", model));
    }
    if let Some(kind) = &device.device_type {
        col = col.child(detail_row("Type", &format!("{kind:?}")));
    }
    col = col.child(detail_row(
        "Fingerprint",
        &short_fingerprint(&device.fingerprint),
    ));
    col = col.child(detail_row(
        "Address",
        &format!("{}:{}", device.address, device.port),
    ));
    col = col.child(detail_row(
        "Secure connection (HTTPS)",
        if device.https { "Yes" } else { "No" },
    ));
    col = col.child(detail_row(
        "Confirmed",
        if device.stateful.confirmed {
            "Yes"
        } else {
            "No"
        },
    ));
    col = col.child(detail_row(
        "Verified",
        if device.stateful.verified {
            "Yes"
        } else {
            "No"
        },
    ));

    if !device.stateful.channels.is_empty() {
        col = col.child(section(theme, "Channels"));
        for (channel, state) in &device.stateful.channels {
            col = col.child(
                theme
                    .card()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .p(px(12.))
                    .child(theme.label(format!("{channel:?}"), c.on_surface))
                    .child(theme.body(
                        format!(
                            "outbound: {:?} · last seen: {:?}",
                            state.outbound, state.inbound
                        ),
                        c.on_surface_variant,
                        text::BODY_SMALL,
                    )),
            );
        }
    }

    if !device.stateful.logs.is_empty() {
        col = col.child(section(theme, "Logs"));
        for log in device.stateful.logs.iter().rev().take(50) {
            let secs = log
                .timestamp
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            col = col.child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(theme.body(
                        format_timestamp(secs),
                        c.on_surface_variant,
                        text::BODY_SMALL,
                    ))
                    .child(theme.body(format!("{:?}", log.event), c.on_surface, text::BODY_SMALL)),
            );
        }
    }
    col
}

fn short_fingerprint(fingerprint: &str) -> String {
    let chars: Vec<char> = fingerprint.chars().collect();
    if chars.len() > 16 {
        format!(
            "{}…{}",
            chars[..8].iter().collect::<String>(),
            chars[chars.len() - 8..].iter().collect::<String>()
        )
    } else {
        fingerprint.to_string()
    }
}

fn verify(
    theme: &Theme,
    state: &State,
    alias: &str,
    fingerprint: &str,
    cx: &mut App,
) -> impl IntoElement {
    let app = state.read(cx);
    let text_mode = app.verify_text_mode;
    let mut pair = [app.storage.fingerprint.clone(), fingerprint.to_string()];
    pair.sort();
    let combined = format!("{}{}", pair[0], pair[1]);
    let c = theme.colors;
    let state_toggle = state.clone();

    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .items_center()
        .child(theme.body(
            format!(
                "Compare the security code with {alias}. It must look the same on both devices."
            ),
            c.on_surface,
            text::BODY_MEDIUM,
        ));

    if text_mode {
        for chunk in combined.as_bytes().chunks(16) {
            col = col.child(theme.body(
                String::from_utf8_lossy(chunk).into_owned(),
                c.on_surface,
                18.,
            ));
        }
    } else {
        let digest = localsend::crypto::hash::sha256(combined.as_bytes());
        let mut value = u128::from_be_bytes(digest[..16].try_into().unwrap());
        let radix = icons::FINGERPRINT_ALPHABET.len() as u128;
        let mut digits = vec![0usize; 16];
        for slot in digits.iter_mut().rev() {
            *slot = (value % radix) as usize;
            value /= radix;
        }
        let mut grid = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .justify_center()
            .max_w(px(440.));
        for digit in digits {
            grid = grid.child(theme.icon(icons::FINGERPRINT_ALPHABET[digit], c.on_surface, 40.));
        }
        col = col.child(grid);
    }

    col.child(widgets::text_button(
        theme,
        "verify-toggle",
        if text_mode {
            "Show as icons"
        } else {
            "Show as text"
        },
        move |_, _w, cx| {
            state_toggle.update(cx, |this, cx| {
                this.verify_text_mode = !this.verify_text_mode;
                cx.notify();
            });
        },
    ))
}

fn selected_files(
    theme: &Theme,
    state: &State,
    _root: &Entity<Root>,
    cx: &mut App,
) -> impl IntoElement {
    let app = state.read(cx);
    let selected = app.selected.clone();
    let total = app.selected_bytes;
    let text = app.text_field.value(cx);
    let state_clear = state.clone();
    let c = theme.colors;

    let mut col = div().flex().flex_col().gap(px(8.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(theme.body(
                format!("{} files · {}", selected.len(), format_bytes(total)),
                c.on_surface,
                text::BODY_LARGE,
            ))
            .child(widgets::text_button(
                theme,
                "selected-clear",
                "Delete all",
                move |_, _w, cx| {
                    state_clear.update(cx, |this, cx| this.clear_selected(cx));
                },
            )),
    );

    if !text.trim().is_empty() {
        let state_text = state.clone();
        col = col.child(
            theme
                .card()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(12.))
                .child(theme.icon(icons::TEXT_SNIPPET, c.on_surface_variant, 24.))
                .child(
                    div()
                        .flex_1()
                        .child(theme.label(text.clone(), c.on_surface)),
                )
                .child(widgets::icon_button(
                    theme,
                    "selected-remove-text",
                    icons::DELETE,
                    move |_, _w, cx| {
                        state_text.update(cx, |this, cx| {
                            this.text_field.set("", cx);
                            cx.notify();
                        });
                    },
                )),
        );
    }

    for (index, path) in selected.iter().enumerate() {
        let state_remove = state.clone();
        let state_open = state.clone();
        let path_open = path.clone();
        let path_remove = path.clone();
        let (name, mime) = path_label(path);
        col = col.child(
            theme
                .card()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(12.))
                .child(theme.icon(icons::file_icon(Some(&mime)), c.on_surface_variant, 24.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .child(theme.label(name, c.on_surface))
                        .child(theme.body(
                            path.display().to_string(),
                            c.on_surface_variant,
                            text::BODY_SMALL,
                        )),
                )
                .child(widgets::icon_button(
                    theme,
                    format!("selected-open-{index}"),
                    icons::OPEN_IN_NEW,
                    move |_, _w, cx| {
                        state_open.update(cx, |this, _cx| this.open_path(&path_open));
                    },
                ))
                .child(widgets::icon_button(
                    theme,
                    format!("selected-remove-{index}"),
                    icons::DELETE,
                    move |_, _w, cx| {
                        state_remove.update(cx, |this, cx| this.remove_selected(&path_remove, cx));
                    },
                )),
        );
    }

    if selected.is_empty() && text.trim().is_empty() {
        col = col.child(note(theme, "No files selected."));
    }
    col
}

fn path_label(path: &std::path::Path) -> (String, String) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let mime = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match mime.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" => "image/".to_string(),
        "mp4" | "mkv" | "mov" | "webm" | "avi" => "video/".to_string(),
        "mp3" | "wav" | "flac" | "ogg" => "audio/".to_string(),
        "txt" | "md" | "log" => "text/".to_string(),
        _ => String::new(),
    };
    (name, mime)
}

fn network_interfaces(theme: &Theme, state: &State, cx: &mut App) -> impl IntoElement {
    let app = state.read(cx);
    let settings = app.storage.settings().clone();
    let pattern: TextField = app.pattern_field.clone();
    let c = theme.colors;
    let filter = crate::network::interface_filter(&settings);
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(note(
            theme,
            "LocalSend uses the addresses of the network interfaces below to discover and reach other devices. \
             Patterns are exact addresses or * wildcards like 192.168.1.* (a wildcard does not cross a dot); \
             an empty whitelist matches everything.",
        ))
        .child(section(theme, "Interfaces in use"));

    for ip in &app.local_ips {
        let addr: std::net::IpAddr = ip
            .parse()
            .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        let ignored = filter.is_ignored(&[addr]);
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme.icon(
                    if ignored { icons::BLOCK } else { icons::WIFI },
                    c.on_surface_variant,
                    20.,
                ))
                .child(theme.label(ip.clone(), c.on_surface))
                .child(theme.body(
                    if ignored { "(ignored)" } else { "" },
                    c.on_surface_variant,
                    text::BODY_SMALL,
                )),
        );
    }

    col = col
        .child(section(theme, "Whitelist"))
        .child(pattern_list(
            theme,
            state,
            true,
            &settings.network_whitelist.clone(),
            cx,
        ))
        .child(section(theme, "Blacklist"))
        .child(pattern_list(
            theme,
            state,
            false,
            &settings.network_blacklist.clone(),
            cx,
        ))
        .child(pattern.view(theme, cx));
    let state_wl = state.clone();
    let state_bl = state.clone();
    col.child(
        div()
            .flex()
            .gap(px(8.))
            .child(widgets::outlined_button(
                theme,
                "pattern-add-whitelist",
                "Add to whitelist",
                move |_, _w, cx| {
                    state_wl.update(cx, |this, cx| this.add_network_pattern(true, cx));
                },
            ))
            .child(widgets::outlined_button(
                theme,
                "pattern-add-blacklist",
                "Add to blacklist",
                move |_, _w, cx| {
                    state_bl.update(cx, |this, cx| this.add_network_pattern(false, cx));
                },
            )),
    )
}

fn pattern_list(
    theme: &Theme,
    state: &State,
    whitelist: bool,
    patterns: &[String],
    _cx: &mut App,
) -> impl IntoElement {
    if patterns.is_empty() {
        return note(theme, "No patterns.").into_any_element();
    }
    let mut col = div().flex().flex_col().gap(px(6.));
    for (index, pattern) in patterns.iter().enumerate() {
        let state_del = state.clone();
        let p = pattern.clone();
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(theme.body(p, theme.colors.on_surface, text::BODY_MEDIUM))
                .child(widgets::icon_button(
                    theme,
                    format!("pattern-del-{whitelist}-{index}"),
                    icons::DELETE,
                    move |_, _w, cx| {
                        state_del.update(cx, |this, cx| {
                            this.remove_network_pattern(whitelist, index, cx)
                        });
                    },
                )),
        );
    }
    col.into_any_element()
}

fn troubleshoot(theme: &Theme) -> impl IntoElement {
    let c = theme.colors;
    let block = |t: &Theme, title: &str, body: &str| {
        t.card()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(16.))
            .child(t.body(title.to_string(), c.on_surface, text::TITLE_MEDIUM))
            .child(t.body(body.to_string(), c.on_surface_variant, text::BODY_MEDIUM))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(block(theme, "Devices cannot find each other",
            "Both devices must be on the same network. Some routers isolate clients from each other \
             (AP isolation/client isolation) — disable that. VPN connections often block discovery; \
             try turning the VPN off. On Windows, allow LocalSend through the firewall when prompted. \
             If the network blocks multicast, add the other device manually under Send → Manual address."))
        .child(block(theme, "Connection fails or times out",
            "Make sure the other device is running and on the same network, and that no firewall \
             blocks port 53317. If one device uses HTTPS and the other plain HTTP, the transfer is \
             rejected: use the same encryption setting on both. Try the device's IP address under \
             Send → Manual address."))
        .child(block(theme, "Windows: allow inbound connections",
            "Run from an elevated prompt if the firewall blocks LocalSend:\n\
             netsh advfirewall firewall add rule name=\"LocalSend\" dir=in action=allow program=\"<path-to-localsend.exe>\" enable=yes"))
        .child(block(theme, "Still stuck?",
            "Check the logs on the device page of the other device (Send tab → device info). \
             A device that only announces itself but never confirms usually sits behind a firewall \
             or on an isolated network segment."))
}

fn about(theme: &Theme, _state: &State, _cx: &mut App) -> impl IntoElement {
    let version = crate::storage::APP_VERSION;
    let c = theme.colors;
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .items_center()
        .child(div().child(gpui::svg().data(crate::logo::LOGO_BYTES).size(px(96.)).text_color(c.primary)))
        .child(theme.body("LocalSend", c.on_surface, text::HEADLINE_SMALL))
        .child(theme.body(format!("Version {version}"), c.on_surface_variant, text::BODY_MEDIUM))
        .child(note(theme, "LocalSend is a free, open-source app that allows you to securely send files and messages locally, without internet connection and third-party servers."))
        .child(theme.body("© Tien Nam Do and LocalSend contributors", c.on_surface_variant, text::BODY_SMALL))
        .child(theme.body("localsend.org", c.primary, text::BODY_MEDIUM))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(widgets::outlined_button(theme, "about-homepage", "Homepage", |_, _w, _cx| {
                    open_with_system(std::path::Path::new("https://localsend.org"));
                }))
                .child(widgets::outlined_button(theme, "about-github", "GitHub", |_, _w, _cx| {
                    open_with_system(std::path::Path::new("https://github.com/localsend/localsend"));
                }))
                .child(widgets::outlined_button(theme, "about-codeberg", "Codeberg", |_, _w, _cx| {
                    open_with_system(std::path::Path::new("https://codeberg.org/localsend/localsend"));
                })),
        )
        .child(note(theme, "Licensed under the Apache License, Version 2.0. You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0"))
}
