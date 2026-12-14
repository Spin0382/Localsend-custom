//! The handful of Material widgets the UI is built from, recreated on top of GPUI.

use gpui::{App, ClickEvent, ElementId, IntoElement, Rgba, SharedString, Window, div, prelude::*, px};

use crate::theme::{self, Colors};

/// Window-wide settings the views read: theme colors, font family and the icon font.
#[derive(Clone)]
pub struct Theme {
    pub colors: Colors,
    pub font: SharedString,
    pub icon_font: SharedString,
}

impl Theme {
    /// The views receive an owned copy: GPUI's render takes \&self, so a clone
    /// per frame would be wasteful; this is one clone per view construction.
    pub fn clone_for_render(&self) -> Theme {
        self.clone()
    }

    pub fn body(&self, text: impl Into<SharedString>, color: Rgba, size: f32) -> gpui::Div {
        div()
            .font_family(self.font.clone())
            .text_size(px(size))
            .text_color(color)
            .child(text.into())
    }

    pub fn label(&self, text: impl Into<SharedString>, color: Rgba) -> gpui::Div {
        self.body(text, color, theme::text::BODY_LARGE)
    }

    pub fn icon(&self, glyph: char, color: Rgba, size: f32) -> gpui::Div {
        div()
            .font_family(self.icon_font.clone())
            .text_size(px(size))
            .text_color(color)
            .child(SharedString::from(glyph.to_string()))
    }

    /// A Material `Card`: `surfaceContainerLow` with an elevation tint.
    pub fn card(&self) -> gpui::Div {
        div()
            .rounded(px(12.))
            .bg(self.colors.surface_container_low)
            .text_color(self.colors.on_surface)
            .font_family(self.font.clone())
    }
}

/// `FilledButton`: primary filled, 16x8 padding, radius 20 (M3 default button shape).
pub fn filled_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let c = theme.colors;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .rounded(px(20.))
        .bg(c.primary)
        .hover(|s| s.bg(c.primary.opacity(0.9)))
        .cursor_pointer()
        .on_click(on_click)
        .child(theme.body(text, c.on_primary, theme::text::LABEL_LARGE))
}

/// `TextButton`: same metrics, no fill.
pub fn text_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let c = theme.colors;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .px(px(16.))
        .py(px(8.))
        .rounded(px(20.))
        .hover(|s| s.bg(c.primary.opacity(0.08)))
        .cursor_pointer()
        .on_click(on_click)
        .child(theme.body(text, c.primary, theme::text::LABEL_LARGE))
}

/// `OutlinedButton`: 1px outline in `outline`, primary label.
pub fn outlined_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let c = theme.colors;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .px(px(16.))
        .py(px(8.))
        .rounded(px(20.))
        .border_1()
        .border_color(c.outline)
        .hover(|s| s.bg(c.primary.opacity(0.08)))
        .cursor_pointer()
        .on_click(on_click)
        .child(theme.body(text, c.primary, theme::text::LABEL_LARGE))
}

/// `IconButton`: 40x40 tap target, 24px glyph.
pub fn icon_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    glyph: char,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let c = theme.colors;
    div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_center()
        .size(px(40.))
        .rounded(px(9999.))
        .hover(|s| s.bg(c.on_surface.opacity(0.08)))
        .cursor_pointer()
        .on_click(on_click)
        .child(theme.icon(glyph, c.on_surface_variant, 24.))
}
