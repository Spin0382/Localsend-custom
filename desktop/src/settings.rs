//! Settings tab: the same entries as the Flutter settings page, in the same
//! order. Every change persists and restarts the network with the new
//! snapshot, because port, PIN, encryption and the other server settings
//! are fixed at start.

use gpui::{App, Entity, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::Root;
use crate::app::State;
use crate::pages::Page;
use crate::storage::{ColorMode, QuickSaveMode, SendMode, Settings, ThemeMode};
use crate::theme::text;
use crate::widgets::{self, Theme};

/// A label + text field + apply button row.
fn field_row(
    theme: &Theme,
    state: &State,
    label: &str,
    id_prefix: &'static str,
    field: crate::text_field::TextField,
    apply: fn(&mut crate::app::AppState, &mut gpui::Context<crate::app::AppState>),
    cx: &mut App,
) -> gpui::AnyElement {
    let colors = theme.colors;
    let state_handle = state.clone();
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .p_2()
        .child(
            div()
                .w(px(180.))
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface)
                .child(label.to_string()),
        )
        .child(div().flex().flex_1().child(field.view(theme, cx)))
        .child(widgets::text_button(
            theme,
            format!("{id_prefix}-apply"),
            "Apply",
            move |_, _, cx| {
                state_handle.update(cx, apply);
            },
        ))
        .into_any_element()
}

fn section(theme: &Theme, title: &str, entries: Vec<gpui::AnyElement>) -> impl IntoElement {
    let colors = theme.colors;
    let mut column = div().flex().flex_col().gap(px(4.));
    for entry in entries {
        column = column.child(entry);
    }
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(text::LABEL_LARGE))
                .text_color(colors.primary)
                .child(title.to_string()),
        )
        .child(column)
}

fn row(theme: &Theme, label: &str, value: &str) -> gpui::AnyElement {
    let colors = theme.colors;
    div()
        .flex()
        .items_center()
        .justify_between()
        .p_2()
        .child(
            div()
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(text::BODY_MEDIUM))
                .text_color(colors.on_surface_variant)
                .child(value.to_string()),
        )
        .into_any_element()
}

/// One option row: the label and a button per choice, the active one filled.
fn choices<T: Copy + PartialEq + 'static>(
    theme: &Theme,
    state: &State,
    label: &str,
    id_prefix: &'static str,
    options: &[(&'static str, T)],
    current: T,
    apply: fn(&mut Settings, T),
) -> gpui::AnyElement {
    let colors = theme.colors;
    let mut buttons = div().flex().gap(px(4.));
    for (name, value) in options {
        let selected = *value == current;
        let id = format!("{id_prefix}-{}", name.to_lowercase());
        let state_handle = state.clone();
        let value = *value;
        let button: gpui::AnyElement = if selected {
            widgets::filled_button(theme, id, *name, {
                move |_, _, cx| {
                    state_handle.update(cx, |this, cx| {
                        this.patch_settings(|s| apply(s, value), cx);
                    });
                }
            })
            .into_any_element()
        } else {
            widgets::text_button(theme, id, *name, {
                move |_, _, cx| {
                    state_handle.update(cx, |this, cx| {
                        this.patch_settings(|s| apply(s, value), cx);
                    });
                }
            })
            .into_any_element()
        };
        buttons = buttons.child(button);
    }
    div()
        .flex()
        .items_center()
        .justify_between()
        .p_2()
        .child(
            div()
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface)
                .child(label.to_string()),
        )
        .child(buttons)
        .into_any_element()
}

/// An on/off row: the label and one button showing the current state.
fn toggle(
    theme: &Theme,
    state: &State,
    label: &str,
    id: &'static str,
    on: bool,
    apply: fn(&mut Settings, bool),
) -> gpui::AnyElement {
    let colors = theme.colors;
    let state_handle = state.clone();
    let button: gpui::AnyElement = if on {
        widgets::filled_button(theme, id, "On", {
            move |_, _, cx| {
                state_handle.update(cx, |this, cx| {
                    this.patch_settings(|s| apply(s, false), cx);
                });
            }
        })
        .into_any_element()
    } else {
        widgets::text_button(theme, id, "Off", {
            move |_, _, cx| {
                state_handle.update(cx, |this, cx| {
                    this.patch_settings(|s| apply(s, true), cx);
                });
            }
        })
        .into_any_element()
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .p_2()
        .child(
            div()
                .text_size(px(text::BODY_LARGE))
                .text_color(colors.on_surface)
                .child(label.to_string()),
        )
        .child(button)
        .into_any_element()
}

pub fn render(
    theme: Theme,
    state: &State,
    root: &Entity<Root>,
    _window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let snapshot = state.read(cx);
    let settings = snapshot.storage.settings().clone();
    let colors = theme.colors;
    let theme = &theme;
    let running = snapshot.running;
    let advanced = settings.advanced_settings;
    let alias_field = snapshot.alias_field.clone();
    let port_field = snapshot.port_field.clone();
    let pin_field = snapshot.pin_field.clone();
    let multicast_field = snapshot.multicast_field.clone();
    let device_model_field = snapshot.device_model_field.clone();
    let timeout_field = snapshot.timeout_field.clone();
    let state_handle = state.clone();
    let state_for_dest = state.clone();
    let state_for_clear = state.clone();
    let state_stop = state.clone();
    let state_start = state.clone();
    let state_restart = state.clone();
    let state_random = state.clone();
    let state_system = state.clone();
    let root_interfaces = root.clone();
    let root_troubleshoot = root.clone();
    let root_about = root.clone();

    let general_entries: Vec<gpui::AnyElement> = vec![
        field_row(
            theme,
            state,
            "Device name",
            "alias",
            alias_field,
            crate::app::AppState::apply_alias,
            cx,
        ),
        div()
            .flex()
            .gap(px(4.))
            .px(px(8.))
            .child(widgets::text_button(
                theme,
                "alias-random",
                "Random name",
                move |_, _, cx| {
                    state_random.update(cx, |this, cx| this.randomize_alias(cx));
                },
            ))
            .child(widgets::text_button(
                theme,
                "alias-system",
                "System name",
                move |_, _, cx| {
                    state_system.update(cx, |this, cx| this.system_alias(cx));
                },
            ))
            .into_any_element(),
        choices(
            theme,
            state,
            "Theme",
            "theme",
            &[
                ("System", ThemeMode::System),
                ("Light", ThemeMode::Light),
                ("Dark", ThemeMode::Dark),
            ],
            settings.theme,
            |s, v| s.theme = v,
        ),
        choices(
            theme,
            state,
            "Color",
            "color",
            &[
                ("System", ColorMode::System),
                ("LocalSend", ColorMode::Localsend),
                ("OLED", ColorMode::Oled),
                ("Custom", ColorMode::Custom),
            ],
            settings.color_mode,
            |s, v| s.color_mode = v,
        ),
    ];
    let general = section(theme, "General", general_entries);

    let receive = section(
        theme,
        "Receive",
        vec![
            choices(
                theme,
                state,
                "Quick save",
                "quick-save",
                &[
                    ("Off", QuickSaveMode::Off),
                    ("Paired", QuickSaveMode::Paired),
                    ("On", QuickSaveMode::On),
                ],
                settings.quick_save,
                |s, v| s.quick_save = v,
            ),
            toggle(
                theme,
                state,
                "Auto finish",
                "auto-finish",
                settings.auto_finish,
                |s, v| s.auto_finish = v,
            ),
            toggle(
                theme,
                state,
                "Save to history",
                "save-history",
                settings.save_to_history,
                |s, v| s.save_to_history = v,
            ),
            div()
                .flex()
                .items_center()
                .justify_between()
                .p_2()
                .child(
                    div()
                        .text_size(px(text::BODY_LARGE))
                        .text_color(colors.on_surface)
                        .child("Destination"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(text::BODY_MEDIUM))
                                .text_color(colors.on_surface_variant)
                                .child(
                                    settings
                                        .destination
                                        .as_deref()
                                        .map(|p| p.display().to_string())
                                        .unwrap_or_else(|| "Downloads".into()),
                                ),
                        )
                        .child(widgets::text_button(theme, "pick-destination", "Choose", {
                            move |_, _, cx| {
                                state_for_dest.update(cx, |this, cx| {
                                    this.pick_destination(cx);
                                });
                            }
                        })),
                )
                .child(widgets::text_button(
                    theme,
                    "clear-destination",
                    "Default",
                    {
                        move |_, _, cx| {
                            state_for_clear.update(cx, |this, cx| {
                                this.clear_destination(cx);
                            });
                        }
                    },
                ))
                .into_any_element(),
        ],
    );

    let transfer = section(
        theme,
        "Transfer",
        vec![
            choices(
                theme,
                state,
                "Send mode",
                "send-mode",
                &[
                    ("Single", SendMode::Single),
                    ("Multiple", SendMode::Multiple),
                ],
                settings.send_mode,
                |s, v| s.send_mode = v,
            ),
            toggle(
                theme,
                state,
                "Create checksums",
                "create-checksums",
                settings.create_checksums,
                |s, v| s.create_checksums = v,
            ),
            toggle(
                theme,
                state,
                "Verify checksums",
                "verify-checksums",
                settings.verify_checksums,
                |s, v| s.verify_checksums = v,
            ),
            toggle(
                theme,
                state,
                "Encryption",
                "encryption",
                settings.encryption,
                |s, v| s.encryption = v,
            ),
        ],
    );

    let mut network_entries: Vec<gpui::AnyElement> = vec![toggle(
        theme,
        state,
        "Advanced settings",
        "advanced",
        settings.advanced_settings,
        |s, v| s.advanced_settings = v,
    )];
    if advanced {
        network_entries.push(field_row(
            theme,
            state,
            "Port",
            "port",
            port_field,
            crate::app::AppState::apply_port,
            cx,
        ));
        network_entries.push(field_row(
            theme,
            state,
            "PIN",
            "pin",
            pin_field,
            crate::app::AppState::apply_pin,
            cx,
        ));
        network_entries.push(field_row(
            theme,
            state,
            "Multicast group",
            "multicast",
            multicast_field,
            crate::app::AppState::apply_multicast,
            cx,
        ));
        network_entries.push(field_row(
            theme,
            state,
            "Device model",
            "device-model",
            device_model_field,
            crate::app::AppState::apply_device_model,
            cx,
        ));
        network_entries.push(field_row(
            theme,
            state,
            "Discovery timeout (ms)",
            "timeout",
            timeout_field,
            crate::app::AppState::apply_timeout,
            cx,
        ));
        let state_type = state.clone();
        let mut type_buttons = div().flex().gap(px(4.));
        for (name, value) in [
            ("Desktop", "Desktop"),
            ("Mobile", "Mobile"),
            ("Web", "Web"),
            ("Headless", "Headless"),
            ("Server", "Server"),
        ] {
            let selected = settings.device_type.as_deref().unwrap_or("Desktop") == name;
            let state_handle = state_type.clone();
            let button: gpui::AnyElement = if selected {
                widgets::filled_button(
                    theme,
                    format!("device-type-{name}"),
                    name,
                    move |_, _, cx| {
                        state_handle.update(cx, |this, cx| {
                            this.patch_settings(
                                move |s: &mut Settings| s.device_type = Some(value.to_string()),
                                cx,
                            );
                        });
                    },
                )
                .into_any_element()
            } else {
                widgets::text_button(
                    theme,
                    format!("device-type-{name}"),
                    name,
                    move |_, _, cx| {
                        state_handle.update(cx, |this, cx| {
                            this.patch_settings(
                                move |s: &mut Settings| s.device_type = Some(value.to_string()),
                                cx,
                            );
                        });
                    },
                )
                .into_any_element()
            };
            type_buttons = type_buttons.child(button);
        }
        network_entries.push(
            div()
                .flex()
                .items_center()
                .justify_between()
                .p_2()
                .child(
                    div()
                        .text_size(px(text::BODY_LARGE))
                        .text_color(colors.on_surface)
                        .child("Device type"),
                )
                .child(type_buttons)
                .into_any_element(),
        );
    } else {
        network_entries.push(row(theme, "Port", &settings.port.to_string()));
        network_entries.push(row(
            theme,
            "Multicast group",
            settings.multicast_group.as_deref().unwrap_or("224.0.0.167"),
        ));
    }
    network_entries.push(
        div()
            .flex()
            .items_center()
            .justify_between()
            .p_2()
            .child(
                div()
                    .text_size(px(text::BODY_LARGE))
                    .text_color(colors.on_surface)
                    .child("Network interfaces"),
            )
            .child(widgets::text_button(
                theme,
                "open-interfaces",
                "Open",
                move |_, _w, cx| {
                    root_interfaces.update(cx, |this, cx| {
                        this.page = Some(Page::NetworkInterfaces);
                        cx.notify();
                    });
                },
            ))
            .into_any_element(),
    );
    let network = section(theme, "Network", network_entries);

    div()
        .id("settings-scroll")
        .flex()
        .flex_col()
        .size_full()
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .flex_col()
                .p_4()
                .gap(px(16.))
                .child(
                    div()
                        .text_size(px(text::TITLE_LARGE))
                        .text_color(colors.on_surface)
                        .child("Settings"),
                )
                .child(general)
                .child(receive)
                .child(transfer)
                .child(network)
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(widgets::filled_button(
                            theme,
                            "toggle-animations",
                            "Toggle animations",
                            {
                                move |_, _window, cx| {
                                    state_handle.update(cx, |this, cx| {
                                        this.patch_settings(|s| s.animations = !s.animations, cx);
                                    });
                                }
                            },
                        ))
                        .child(
                            div()
                                .text_size(px(text::BODY_SMALL))
                                .text_color(colors.on_surface_variant)
                                .child(concat!(
                                    "LocalSend desktop (GPUI) ",
                                    env!("CARGO_PKG_VERSION")
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(text::BODY_LARGE))
                                .text_color(colors.on_surface_variant)
                                .child(if running {
                                    "Server running"
                                } else {
                                    "Server stopped"
                                }),
                        )
                        .when(running, |r| {
                            r.child(widgets::outlined_button(
                                theme,
                                "server-stop",
                                "Stop server",
                                move |_, _w, cx| {
                                    state_stop.update(cx, |this, cx| this.stop_server(cx));
                                },
                            ))
                            .child(widgets::outlined_button(
                                theme,
                                "server-restart",
                                "Restart",
                                move |_, _w, cx| {
                                    state_restart.update(cx, |this, cx| {
                                        this.stop_server(cx);
                                        this.start_server_cmd(cx);
                                    });
                                },
                            ))
                        })
                        .when(!running, |r| {
                            r.child(widgets::filled_button(
                                theme,
                                "server-start",
                                "Start server",
                                move |_, _w, cx| {
                                    state_start.update(cx, |this, cx| this.start_server_cmd(cx));
                                },
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(widgets::text_button(
                            theme,
                            "open-troubleshoot",
                            "Troubleshooting",
                            move |_, _w, cx| {
                                root_troubleshoot.update(cx, |this, cx| {
                                    this.page = Some(Page::Troubleshoot);
                                    cx.notify();
                                });
                            },
                        ))
                        .child(widgets::text_button(
                            theme,
                            "open-about",
                            "About",
                            move |_, _w, cx| {
                                root_about.update(cx, |this, cx| {
                                    this.page = Some(Page::About);
                                    cx.notify();
                                });
                            },
                        )),
                ),
        )
}
