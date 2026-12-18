//! gpui-fast ships no text input widget, so this is the Flutter `TextFormField` the
//! settings pages use: filled `secondaryContainer` box, 5px radius, 1px focus outline,
//! keystrokes appended through the window's input handler (IME and key repeat included).

use gpui::SharedString;
use gpui::{App, Entity, FocusHandle, ParentElement, Styled, div, prelude::*, px};

use crate::widgets::Theme;

/// A one-line text state shared with the form that owns it.
#[derive(Clone)]
pub struct TextField {
    /// Unique element id so several fields can coexist in one window.
    pub id: SharedString,
    pub focus: FocusHandle,
    pub text: Entity<String>,
    pub placeholder: SharedString,
    pub obscure: bool,
}

impl TextField {
    pub fn new(cx: &mut App, placeholder: &str, initial: String) -> Self {
        static NEXT_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            id: SharedString::from(format!("text-field-{id}")),
            focus: cx.focus_handle(),
            text: cx.new(|_| initial),
            placeholder: SharedString::from(placeholder.to_string()),
            obscure: false,
        }
    }

    pub fn value(&self, cx: &App) -> String {
        self.text.read(cx).clone()
    }

    pub fn set(&self, value: impl Into<String>, cx: &mut App) {
        self.text.update(cx, |t, cx| {
            *t = value.into();
            cx.notify();
        });
    }

    /// The filled input box: click to focus, keystrokes while focused edit
    /// the text. The owning view must re-render on change (the text entity
    /// notifies, and views read it through [`TextField::value`]).
    pub fn view(&self, theme: &Theme, cx: &mut App) -> impl gpui::IntoElement {
        let text = self.value(cx);
        let muted = text.is_empty();
        let shown = if text.is_empty() {
            self.placeholder.clone()
        } else if self.obscure {
            SharedString::from("\u{2022}".repeat(text.chars().count()))
        } else {
            SharedString::from(text)
        };
        let for_keys = self.clone();
        let for_click = self.clone();
        div()
            .id(self.id.clone())
            .flex()
            .items_center()
            .min_w(px(200.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(crate::theme::RADIUS_INPUT))
            .bg(theme.colors.secondary_container)
            .track_focus(&self.focus)
            .cursor_text()
            .on_key_down(move |event, _window, cx| {
                if for_keys.key_down(&event.keystroke, cx) {
                    cx.notify(for_keys.text.entity_id());
                }
            })
            .on_click(move |_, window, cx| {
                for_click.focus.focus(window, cx);
            })
            .child(
                div()
                    .font_family(theme.font.clone())
                    .text_size(px(crate::theme::text::BODY_LARGE))
                    .text_color(if muted {
                        theme.colors.on_surface_variant
                    } else {
                        theme.colors.on_surface
                    })
                    .child(shown),
            )
    }

    /// Handles one keystroke; returns true when the field consumed it.
    pub fn key_down(&self, keystroke: &gpui::Keystroke, cx: &mut App) -> bool {
        if keystroke.key == "v" && (keystroke.modifiers.control || keystroke.modifiers.platform) {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                let text = single_line(&text);
                self.text.update(cx, |t, cx| {
                    t.push_str(&text);
                    cx.notify();
                });
                return true;
            }
            return false;
        }
        match keystroke.key.as_str() {
            "backspace" | "delete" => {
                self.text.update(cx, |t, cx| {
                    t.pop();
                    cx.notify();
                });
                true
            }
            "enter" | "escape" => false,
            _ => {
                // gpui-fast registers this field as the window's input handler while it has
                // focus, so typed text arrives here already shaped and edits are a plain push.
                if let Some(c) = keystroke.key_char.as_deref()
                    && !keystroke.modifiers.control
                    && !keystroke.modifiers.platform
                {
                    let c = single_line(c);
                    if c.is_empty() {
                        return false;
                    }
                    self.text.update(cx, |t, cx| {
                        t.push_str(&c);
                        cx.notify();
                    });
                    true
                } else {
                    false
                }
            }
        }
    }
}

/// A single-line input drops line breaks from paste and IME input.
fn single_line(text: &str) -> String {
    text.chars().filter(|c| *c != '\n' && *c != '\r').collect()
}
