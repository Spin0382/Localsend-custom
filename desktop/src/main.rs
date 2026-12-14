//! LocalSend desktop on GPUI (gpui-fast): the same core crate as the Flutter app.

mod app;
mod icons;
mod logo;
mod receive;
mod send;
mod settings;
mod storage;
mod text_field;
mod theme;
mod widgets;

use gpui::{
    App, Bounds, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window,
    WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use gpui_platform as platform;
use widgets::Theme;

struct Root {
    theme: Theme,
    state: app::State,
    tab: Tab,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Receive,
    Send,
    Settings,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.theme.colors;
        let theme = &self.theme;
        let tab = self.tab;
        let entity = cx.entity().clone();

        let rail = |label: &'static str, target: Tab, glyph: char, selected: bool| {
            let entity = entity.clone();
            let primary = c.primary;
            let on_surface = c.on_surface_variant;
            let theme = theme.clone_for_render();
            div()
                .id(label)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .py(px(12.))
                .w(px(96.))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |this, cx| {
                        this.tab = target;
                        cx.notify();
                    });
                })
                .child(theme.icon(glyph, if selected { primary } else { on_surface }, 24.))
                .child(theme.body(label, if selected { primary } else { on_surface }, 12.))
        };

        let content = match tab {
            Tab::Receive => receive::render(self.theme.clone_for_render(), &self.state, window, cx).into_any_element(),
            Tab::Send => send::render(self.theme.clone_for_render(), &self.state, window, cx).into_any_element(),
            Tab::Settings => settings::render(self.theme.clone_for_render(), &self.state, window, cx).into_any_element(),
        };

        div()
            .flex()
            .size_full()
            .bg(c.surface)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(96.))
                    .h_full()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(16.))
                    .bg(c.surface_container_low)
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(c.primary)
                            .child("LocalSend"),
                    )
                    .child(rail("Receive", Tab::Receive, icons::WIFI_FIND, tab == Tab::Receive))
                    .child(rail("Send", Tab::Send, icons::SEND, tab == Tab::Send))
                    .child(rail("Settings", Tab::Settings, icons::SETTINGS, tab == Tab::Settings)),
            )
            .child(div().flex().flex_1().h_full().child(content))
    }
}

fn main() {
    platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            cx.text_system()
                .add_fonts(vec![
                    include_bytes!("../assets/fonts/NotoSans.ttf").as_slice().into(),
                    include_bytes!("../assets/material-icons/MaterialIcons-Regular.otf").as_slice().into(),
                ])
                .expect("bundled fonts are valid");

            let bounds = WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(900.), px(600.))));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    ..Default::default()
                },
                |_window, cx| {
                    let state = app::start(cx);
                    cx.new(|_| Root {
                        theme: Theme {
                            colors: theme::palette_light(),
                            font: SharedString::from("Noto Sans"),
                            icon_font: SharedString::from("Material Icons"),
                        },
                        state,
                        tab: Tab::Receive,
                    })
                },
            )
            .expect("the window opens");
        });
}

/// The bundled fonts, so GPUI can load them by name.
struct Assets;

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        let bytes: &'static [u8] = match path {
            "fonts/NotoSans.ttf" => include_bytes!("../assets/fonts/NotoSans.ttf"),
            _ => return Ok(None),
        };
        Ok(Some(bytes.into()))
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}