//! Settings tab: the same entries as the Flutter settings page, in the same
//! order. Every change persists and restarts the network with the new
//! snapshot, because port, PIN, encryption and the other server settings
//! are fixed at start.

use gpui::{App, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::app::State;
use crate::storage::{ColorMode, QuickSaveMode, SendMode, Settings, ThemeMode};
use crate::theme::text;
use crate::widgets::{self, Theme};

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

pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let settings = snapshot.storage.settings().clone();
    let colors = theme.colors;
    let theme = &theme;
    let alias = snapshot.alias();
    let state_handle = state.clone();
    let state_for_dest = state.clone();
    let state_for_clear = state.clone();

    let general = section(
        theme,
        "General",
        vec![
            row(theme, "Device name", &alias),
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
        ],
    );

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

    let network = section(
        theme,
        "Network",
        vec![
            row(theme, "Port", &settings.port.to_string()),
            row(
                theme,
                "Multicast group",
                settings.multicast_group.as_deref().unwrap_or("224.0.0.167"),
            ),
            toggle(
                theme,
                state,
                "Advanced settings",
                "advanced",
                settings.advanced_settings,
                |s, v| s.advanced_settings = v,
            ),
        ],
    );

    div()
        .flex()
        .flex_col()
        .size_full()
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
}
