// SPDX-License-Identifier: GPL-3.0-only

use gpui::{div, prelude::*, px, rgb, rgba, Div, Rgba, Stateful};

pub const BG_BASE: u32 = 0x0c0d10;
pub const BG_SIDEBAR: u32 = 0x12141a;
pub const BG_GUIDE: u32 = 0x12141a;
pub const BG_SURFACE: u32 = 0x161920;
pub const BG_CARD: u32 = 0x1d212b;
pub const BG_CARD_HOVER: u32 = 0x272d3b;
pub const BG_INPUT: u32 = 0x101319;
pub const BORDER: u32 = 0x2e3442;
pub const BORDER_FOCUS: u32 = 0x22c55e;
pub const FOCUS_RING: u32 = 0xf3f6fa;

pub const TEXT_PRIMARY: u32 = 0xeef2f7;
pub const TEXT_SECONDARY: u32 = 0xb0bdd0;
pub const TEXT_MUTED: u32 = 0x7b889e;

pub const XBOX_GREEN: u32 = 0x107c10;
pub const XBOX_GREEN_BRIGHT: u32 = 0x16a34a;
pub const XBOX_GREEN_GLOW: u32 = 0x22c55e;

pub const ACCENT_EMERALD: u32 = 0x22c55e;
pub const ACCENT_EMERALD_HOVER: u32 = 0x16a34a;
pub const ACCENT_CYAN: u32 = 0x38bdf8;
pub const ACCENT_AMBER: u32 = 0xf59e0b;
pub const ACCENT_RED: u32 = 0xef4444;
pub const ACCENT_RED_HOVER: u32 = 0xdc2626;
pub const ACCENT_INDIGO: u32 = 0x818cf8;

pub fn bg_base() -> Rgba {
    rgb(BG_BASE)
}

pub fn bg_sidebar() -> Rgba {
    rgb(BG_SIDEBAR)
}

pub fn bg_surface() -> Rgba {
    rgb(BG_SURFACE)
}

pub fn bg_card() -> Rgba {
    rgb(BG_CARD)
}

pub fn bg_card_hover() -> Rgba {
    rgb(BG_CARD_HOVER)
}

pub fn border_color() -> Rgba {
    rgb(BORDER)
}

pub fn text_primary() -> Rgba {
    rgb(TEXT_PRIMARY)
}

pub fn text_secondary() -> Rgba {
    rgb(TEXT_SECONDARY)
}

pub fn text_muted() -> Rgba {
    rgb(TEXT_MUTED)
}

pub fn section_card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(bg_surface())
        .border_1()
        .border_color(border_color())
}

pub fn tile_surface(focused: bool) -> Div {
    let base = div()
        .rounded_xl()
        .bg(bg_card())
        .overflow_hidden()
        .border_2();
    if focused {
        base.border_color(rgb(FOCUS_RING))
    } else {
        base.border_color(rgba(0xffffff1a))
    }
}

pub fn console_button_hint(glyph: &str, glyph_color: u32, label: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .px(px(6.0))
                .py(px(2.0))
                .rounded_full()
                .bg(rgba((glyph_color << 8) | 0x30))
                .border_1()
                .border_color(rgb(glyph_color))
                .text_xs()
                .text_color(rgb(glyph_color))
                .child(glyph.to_owned()),
        )
        .child(
            div()
                .text_xs()
                .text_color(text_secondary())
                .child(label.to_owned()),
        )
}

pub fn badge_pill(text: impl Into<String>, color_hex: u32) -> Div {
    let fg = rgb(color_hex);
    let bg = rgba((color_hex << 8) | 0x28);
    let bd = rgba((color_hex << 8) | 0x66);
    div()
        .px_2()
        .py(px(2.0))
        .rounded_md()
        .bg(bg)
        .border_1()
        .border_color(bd)
        .text_xs()
        .text_color(fg)
        .child(text.into())
}

pub fn primary_button(id: impl Into<gpui::ElementId>, label: impl Into<String>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .py(px(7.0))
        .rounded_md()
        .bg(rgb(XBOX_GREEN))
        .hover(|s| s.bg(rgb(XBOX_GREEN_BRIGHT)))
        .text_sm()
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(label.into())
}

pub fn danger_button(id: impl Into<gpui::ElementId>, label: impl Into<String>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .py(px(7.0))
        .rounded_md()
        .bg(rgb(ACCENT_RED))
        .hover(|s| s.bg(rgb(ACCENT_RED_HOVER)))
        .text_sm()
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(label.into())
}

pub fn secondary_button(id: impl Into<gpui::ElementId>, label: impl Into<String>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .py(px(6.0))
        .rounded_md()
        .bg(bg_card())
        .hover(|s| s.bg(bg_card_hover()))
        .border_1()
        .border_color(border_color())
        .text_sm()
        .text_color(text_primary())
        .cursor_pointer()
        .child(label.into())
}

pub fn progress_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    percent: f32,
    color_hex: u32,
) -> Stateful<Div> {
    let pct = percent.clamp(0.0, 100.0);
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .px_3()
        .py(px(6.0))
        .rounded_md()
        .overflow_hidden()
        .bg(bg_card())
        .hover(|s| s.bg(bg_card_hover()))
        .border_1()
        .border_color(rgba((color_hex << 8) | 0xaa))
        .text_sm()
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .h_full()
                .w(gpui::relative(pct / 100.0))
                .bg(rgba((color_hex << 8) | 0x44)),
        )
        .child(div().relative().child(label.into()))
}

pub fn toggle_pill(
    id: impl Into<gpui::ElementId>,
    label: impl Into<String>,
    active: bool,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px_3()
        .py(px(5.0))
        .rounded_md()
        .text_xs()
        .cursor_pointer();
    if active {
        base.bg(rgba((XBOX_GREEN_GLOW << 8) | 0x2e))
            .border_1()
            .border_color(rgb(XBOX_GREEN_GLOW))
            .text_color(rgb(0xffffff))
            .child(label.into())
    } else {
        base.bg(bg_card())
            .hover(|s| s.bg(bg_card_hover()))
            .border_1()
            .border_color(border_color())
            .text_color(text_secondary())
            .child(label.into())
    }
}

pub fn progress_bar(percent: f32, color_hex: u32) -> Div {
    let pct = percent.clamp(0.0, 100.0);
    div()
        .w_full()
        .h(px(8.0))
        .rounded_full()
        .bg(rgb(0x0c1018))
        .border_1()
        .border_color(border_color())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(pct / 100.0))
                .bg(rgb(color_hex))
                .rounded_full(),
        )
}
