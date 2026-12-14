//! LocalSend desktop on GPUI (gpui-fast): the same core crate as the Flutter app.

mod icons;
mod logo;
mod storage;
mod text_field;
mod theme;
mod widgets;

use std::time::Duration;

use gpui::{
    Animation, AnimationExt, App, Bounds, Context, IntoElement, ParentElement, Render, SharedString, Styled,
    Transformation, Window, WindowBounds, WindowOptions, div, point, prelude::*, px, radians, size, svg,
};
use gpui_platform as platform;
use widgets::Theme;

struct Root {
    theme: Theme,
    page: Page,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Receive,
    Send,
    Settings,
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.theme.colors;
        let theme = &self.theme;
        let page = self.page;
        let entity = cx.entity().clone();

        let logo = svg()
            .data(logo::LOGO_BYTES)
            .size(px(200.))
            .with_animation(
                "logo-spin",
                Animation::new(Duration::from_secs(15)).repeat(),
                |el, delta| el.with_transformation(Transformation::rotate(radians(delta * std::f32::consts::TAU))),
            );

        let tab = |label: &'static str, target: Page, selected: bool| {
            let entity = entity.clone();
            let primary = c.primary;
            let on_surface = c.on_surface;
            div()
                .id(label)
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .py(px(12.))
                .cursor_pointer()
                .on_click(move |_, _window, cx| {
                    entity.update(cx, |this, cx| {
                        this.page = target;
                        cx.notify();
                    });
                })
                .child(theme.body(label, if selected { primary } else { on_surface }, 14.))
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(c.surface)
            .child(div().flex().flex_1().items_center().justify_center().child(logo))
            .child(
                div()
                    .flex()
                    .child(tab("Receive", Page::Receive, page == Page::Receive))
                    .child(tab("Send", Page::Send, page == Page::Send))
                    .child(tab("Settings", Page::Settings, page == Page::Settings)),
            )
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

            let bounds = WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(400.), px(500.))));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    ..Default::default()
                },
                |_window, cx| {
                    cx.new(|_| Root {
                        theme: Theme {
                            colors: theme::palette_light(),
                            font: SharedString::from("Noto Sans"),
                            icon_font: SharedString::from("Material Icons"),
                        },
                        page: Page::Receive,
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
