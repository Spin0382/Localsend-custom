//! LocalSend desktop on GPUI (gpui-fast): the same core crate as the Flutter app.

#![allow(dead_code)]

mod app;
mod icons;
mod logo;
mod network;
mod pages;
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
use storage::{ColorMode, ThemeMode};
use widgets::Theme;

pub struct Root {
    pub state: app::State,
    tab: Tab,
    pub page: Option<pages::Page>,
    keys_focus: gpui::FocusHandle,
}

/// The theme from the settings: mode picks light/dark (System follows the
/// OS appearance) and OLED blacks out the surfaces.
fn theme_for(cx: &App, state: &app::State) -> Theme {
    let settings = state.read(cx).storage.settings().clone();
    let dark = match settings.theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::System => matches!(cx.window_appearance(), gpui::WindowAppearance::Dark),
    };
    let mut colors = theme::Colors::new(dark);
    if dark && settings.color_mode == ColorMode::Oled {
        let black = gpui::rgb(0x000000);
        colors.surface = black;
        colors.surface_container_low = black;
        colors.surface_container = black;
        colors.surface_container_high = black;
        colors.surface_container_highest = black;
    }
    Theme {
        colors,
        font: SharedString::from("Noto Sans"),
        icon_font: SharedString::from("Material Icons"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Receive,
    Send,
    Settings,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let current = theme_for(cx, &self.state);
        let animations = self.state.read(cx).storage.settings().animations;
        cx.set_reduce_motion(!animations);
        let c = current.colors;
        let theme = &current;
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
                        this.page = None;
                        cx.notify();
                    });
                })
                .child(theme.icon(glyph, if selected { primary } else { on_surface }, 24.))
                .child(theme.body(label, if selected { primary } else { on_surface }, 12.))
        };

        let entity_drop = entity.clone();
        let drop_state = self.state.clone();
        let content = match &self.page {
            Some(page) => pages::render(
                current.clone_for_render(),
                &self.state,
                &entity_drop,
                page,
                cx,
            )
            .into_any_element(),
            None => match tab {
                Tab::Receive => receive::render(
                    current.clone_for_render(),
                    &self.state,
                    &entity_drop,
                    window,
                    cx,
                )
                .into_any_element(),
                Tab::Send => send::render(
                    current.clone_for_render(),
                    &self.state,
                    &entity_drop,
                    window,
                    cx,
                )
                .into_any_element(),
                Tab::Settings => settings::render(
                    current.clone_for_render(),
                    &self.state,
                    &entity_drop,
                    window,
                    cx,
                )
                .into_any_element(),
            },
        };

        let entity_keys = entity.clone();
        div()
            .flex()
            .size_full()
            .bg(c.surface)
            .track_focus(&self.keys_focus)
            .on_key_down(
                move |event, _window, cx| match event.keystroke.key.as_str() {
                    "escape" => {
                        entity_keys.update(cx, |this, cx| {
                            if this.page.is_some() {
                                this.page = None;
                                cx.notify();
                            } else if this.tab == Tab::Receive {
                                let state_handle = this.state.clone();
                                state_handle.update(cx, |s, cx| {
                                    if s.editing_file.is_none() && s.pending.is_some() {
                                        s.answer(crate::network::Answer::Decline, cx);
                                    }
                                });
                            }
                        });
                    }
                    "enter" => {
                        entity_keys.update(cx, |this, cx| {
                            if this.tab == Tab::Receive && this.page.is_none() {
                                let state_handle = this.state.clone();
                                state_handle.update(cx, |s, cx| {
                                    if s.editing_file.is_none() && s.pending.is_some() {
                                        s.accept_selected(cx);
                                    }
                                });
                            }
                        });
                    }
                    _ => {}
                },
            )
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
                    .child(rail(
                        "Receive",
                        Tab::Receive,
                        icons::WIFI_FIND,
                        tab == Tab::Receive,
                    ))
                    .child(rail("Send", Tab::Send, icons::SEND, tab == Tab::Send))
                    .child(rail(
                        "Settings",
                        Tab::Settings,
                        icons::SETTINGS,
                        tab == Tab::Settings,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .on_drop::<gpui::ExternalPaths>(
                        move |paths: &gpui::ExternalPaths, _window, cx| {
                            drop_state.update(cx, |this, cx| {
                                this.add_paths(paths.paths().to_vec(), cx);
                            });
                        },
                    )
                    .child(content),
            )
    }
}

fn main() {
    platform::application()
        .with_assets(Assets)
        .run(|cx: &mut App| {
            cx.text_system()
                .add_fonts(vec![
                    include_bytes!("../assets/fonts/NotoSans.ttf")
                        .as_slice()
                        .into(),
                    include_bytes!("../assets/material-icons/MaterialIcons-Regular.otf")
                        .as_slice()
                        .into(),
                ])
                .expect("bundled fonts are valid");

            let bounds = WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(900.), px(600.)),
            ));
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    ..Default::default()
                },
                |window, cx| {
                    let state = app::start(cx);
                    let view = cx.new(|cx| Root {
                        state,
                        tab: Tab::Receive,
                        page: None,
                        keys_focus: cx.focus_handle(),
                    });
                    view.update(cx, |this, cx| this.keys_focus.focus(window, cx));
                    view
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
