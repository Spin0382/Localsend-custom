//! Settings tab: the same entries as the Flutter settings page, in the same order.

use gpui::{App, Context, IntoElement, ParentElement, Styled, Window, div, prelude::*, px};

use crate::app::{AppState, State};
use crate::storage::{QuickSaveMode, SendMode};
use crate::theme::{self, text};
use crate::widgets::{self, Theme};

fn section(theme: &Theme, title: &str, entries: Vec<gpui::AnyElement>) -> impl IntoElement {
    let colors = theme.colors;
    let theme = &theme;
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

fn row(label: &str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .p_2()
        .child(label.to_string())
        .child(value.to_string())
}

pub fn render(theme: Theme, state: &State, _window: &mut Window, cx: &mut App) -> impl IntoElement {
    let snapshot = state.read(cx);
    let settings = snapshot.storage.settings().clone();
    let colors = theme.colors;
    let alias = snapshot.alias();
    let state_handle = state.clone();

    let general = section(
        theme,
        "General",
        vec![
            row("Device name", &alias).into_any_element(),
            row("Theme", &format!("{:?}", settings.theme)).into_any_element(),
            row("Color", &format!("{:?}", settings.color_mode)).into_any_element(),
        ],
    );

    let receive = section(
        theme,
        "Receive",
        vec![
            row("Quick save", &format!("{:?}", settings.quick_save)).into_any_element(),
            row("Destination", &settings.destination.as_deref().map(|p| p.display().to_string()).unwrap_or_else(|| "Downloads".into()))
                .into_any_element(),
        ],
    );

    let transfer = section(
        theme,
        "Transfer",
        vec![
            row("Send mode", &format!("{:?}", settings.send_mode)).into_any_element(),
            row("Checksums", if settings.verify_checksums { "on" } else { "off" }).into_any_element(),
            row("Encryption", if settings.encryption { "on" } else { "off" }).into_any_element(),
        ],
    );

    let network = section(
        theme,
        "Network",
        vec![
            row("Port", &settings.port.to_string()).into_any_element(),
            row("Multicast group", settings.multicast_group.as_deref().unwrap_or("224.0.0.167")).into_any_element(),
        ],
    );

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_4()
        .gap(px(16.))
        .child(div().text_size(px(text::TITLE_LARGE)).text_color(colors.on_surface).child("Settings"))
        .child(general)
        .child(receive)
        .child(transfer)
        .child(network)
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(widgets::filled_button(&theme, "toggle-animations", "Toggle animations", move |_, _, cx| {
                    let _ = &state_handle;
                    let _ = cx;
                }))
                .child(widgets::text_button(&theme, "about", "About", |_, _, _| {})),
        )
}

#[allow(dead_code)]
fn _keep(_: &QuickSaveMode, _: &SendMode, _: &Context<AppState>) {}