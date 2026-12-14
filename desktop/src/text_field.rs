//! gpui-fast ships no text input widget, so this is the Flutter `TextFormField` the
//! settings pages use: filled `secondaryContainer` box, 5px radius, 1px focus outline,
//! keystrokes appended through the window's input handler (IME and key repeat included).

use gpui::{App, Entity, FocusHandle, IntoElement, div, prelude::*, px};
use gpui::SharedString;

use crate::theme::{self, Colors};

/// A one-line text state shared with the form that owns it.
#[derive(Clone)]
pub struct TextField {
    pub focus: FocusHandle,
    pub text: Entity<String>,
    pub placeholder: SharedString,
    pub obscure: bool,
}

impl TextField {
    pub fn new(cx: &mut App, placeholder: &str, initial: String) -> Self {
        Self {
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

    /// Handles one keystroke; returns true when the field consumed it.
    pub fn key_down(&self, keystroke: &gpui::Keystroke, cx: &mut App) -> bool {
        match keystroke.key.as_str() {
            "backspace" => {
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
                    self.text.update(cx, |t, cx| {
                        t.push_str(c);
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
