// SPDX-License-Identifier: GPL-3.0-only

use gpui::{div, prelude::*, px, rgb, rgba, Div, Rgba, Stateful};

pub const BG_BASE: u32 = 0x0d1016;
pub const BG_SIDEBAR: u32 = 0x131722;
pub const BG_SURFACE: u32 = 0x171c28;
pub const BG_CARD: u32 = 0x1c2333;
pub const BG_CARD_HOVER: u32 = 0x242d42;
pub const BG_INPUT: u32 = 0x0f131c;
pub const BORDER: u32 = 0x2b344a;
pub const BORDER_FOCUS: u32 = 0x22d3ee;

pub const TEXT_PRIMARY: u32 = 0xeef2f7;
pub const TEXT_SECONDARY: u32 = 0xb0bdd0;
pub const TEXT_MUTED: u32 = 0x7b889e;

pub const ACCENT_EMERALD: u32 = 0x10b981;
pub const ACCENT_EMERALD_HOVER: u32 = 0x0ea371;
pub const ACCENT_CYAN: u32 = 0x22d3ee;
pub const ACCENT_AMBER: u32 = 0xf59e0b;
pub const ACCENT_RED: u32 = 0xef4444;
pub const ACCENT_RED_HOVER: u32 = 0xdc2626;
pub const ACCENT_INDIGO: u32 = 0x6366f1;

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
        .bg(rgb(ACCENT_EMERALD))
        .hover(|s| s.bg(rgb(ACCENT_EMERALD_HOVER)))
        .text_sm()
        .text_color(rgb(0x06130e))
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
        base.bg(rgba((ACCENT_CYAN << 8) | 0x2e))
            .border_1()
            .border_color(rgb(ACCENT_CYAN))
            .text_color(rgb(ACCENT_CYAN))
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
