// SPDX-License-Identifier: GPL-3.0-only

use crate::theme::{self, BG_INPUT, BORDER, BORDER_FOCUS, TEXT_MUTED, TEXT_PRIMARY};
use gpui::{
    div, prelude::*, px, rgb, rgba, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, SharedString, Window,
};

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
}

#[derive(Debug, Clone, Default)]
struct TextBuffer {
    value: String,
    cursor: usize,
    selected_all: bool,
}

impl TextBuffer {
    fn new(initial: String) -> Self {
        let cursor = initial.len();
        Self {
            value: initial,
            cursor,
            selected_all: false,
        }
    }

    fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.value.len());
        while self.cursor > 0 && !self.value.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
    }

    fn set_value(&mut self, val: String) {
        self.value = val;
        self.cursor = self.value.len();
        self.selected_all = false;
    }

    fn clear(&mut self) -> bool {
        let had = !self.value.is_empty();
        self.value.clear();
        self.cursor = 0;
        self.selected_all = false;
        had
    }

    fn select_all(&mut self) {
        if !self.value.is_empty() {
            self.selected_all = true;
            self.cursor = self.value.len();
        }
    }

    fn move_left(&mut self) {
        if self.selected_all {
            self.cursor = 0;
            self.selected_all = false;
            return;
        }
        self.clamp_cursor();
        if let Some((idx, _)) = self.value[..self.cursor].char_indices().next_back() {
            self.cursor = idx;
        }
    }

    fn move_right(&mut self) {
        if self.selected_all {
            self.cursor = self.value.len();
            self.selected_all = false;
            return;
        }
        self.clamp_cursor();
        if let Some(ch) = self.value[self.cursor..].chars().next() {
            self.cursor += ch.len_utf8();
        }
    }

    fn move_home(&mut self) {
        self.cursor = 0;
        self.selected_all = false;
    }

    fn move_end(&mut self) {
        self.cursor = self.value.len();
        self.selected_all = false;
    }

    fn insert_str(&mut self, s: &str) -> bool {
        if s.is_empty() && !self.selected_all {
            return false;
        }
        if self.selected_all {
            self.value.clear();
            self.cursor = 0;
            self.selected_all = false;
        }
        self.clamp_cursor();
        self.value.insert_str(self.cursor, s);
        self.cursor += s.len();
        true
    }

    fn backspace(&mut self) -> bool {
        if self.selected_all {
            return self.clear();
        }
        self.clamp_cursor();
        if let Some((idx, _)) = self.value[..self.cursor].char_indices().next_back() {
            self.value.remove(idx);
            self.cursor = idx;
            true
        } else {
            false
        }
    }

    fn delete(&mut self) -> bool {
        if self.selected_all {
            return self.clear();
        }
        self.clamp_cursor();
        if self.cursor < self.value.len() {
            self.value.remove(self.cursor);
            true
        } else {
            false
        }
    }
}

pub struct TextInput {
    id: SharedString,
    focus_handle: FocusHandle,
    buf: TextBuffer,
    placeholder: String,
}

impl TextInput {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<String>,
        initial: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            buf: TextBuffer::new(initial.into()),
            placeholder: placeholder.into(),
        }
    }

    pub fn value(&self) -> &str {
        &self.buf.value
    }

    pub fn set_value(&mut self, val: impl Into<String>, cx: &mut Context<Self>) {
        self.buf.set_value(val.into());
        cx.notify();
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<String>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    fn handle_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        if key == "escape" {
            return;
        }
        cx.stop_propagation();
        let ctrl = ks.modifiers.control || ks.modifiers.platform;

        if ctrl && key == "v" {
            if let Some(item) = cx.read_from_clipboard() {
                if let Some(text) = item.text() {
                    let clean: String = text.chars().filter(|c| *c != '\r' && *c != '\n').collect();
                    if self.buf.insert_str(&clean) {
                        cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                        cx.notify();
                    }
                }
            }
            return;
        }
        if ctrl && key == "c" {
            if !self.buf.value.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(self.buf.value.clone()));
            }
            return;
        }
        if ctrl && key == "a" {
            self.buf.select_all();
            cx.notify();
            return;
        }
        if ctrl && key == "u" {
            if self.buf.clear() {
                cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                cx.notify();
            }
            return;
        }
        match key {
            "left" => {
                self.buf.move_left();
                cx.notify();
            }
            "right" => {
                self.buf.move_right();
                cx.notify();
            }
            "home" => {
                self.buf.move_home();
                cx.notify();
            }
            "end" => {
                self.buf.move_end();
                cx.notify();
            }
            "backspace" => {
                if self.buf.backspace() {
                    cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                    cx.notify();
                }
            }
            "delete" => {
                if self.buf.delete() {
                    cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                    cx.notify();
                }
            }
            "enter" => {
                cx.emit(TextInputEvent::Submit(self.buf.value.clone()));
            }
            "space" => {
                if self.buf.insert_str(" ") {
                    cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                    cx.notify();
                }
            }
            _ => {
                if !ctrl && !ks.modifiers.alt {
                    if let Some(ref ch) = ks.key_char {
                        if !ch.is_empty() && ch.chars().all(|c| !c.is_control()) {
                            self.buf.insert_str(ch);
                            cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                            cx.notify();
                        }
                    } else if key.len() == 1 {
                        let c = key.chars().next().unwrap_or(' ');
                        let out = if ks.modifiers.shift {
                            c.to_ascii_uppercase()
                        } else {
                            c
                        };
                        let mut tmp = [0u8; 4];
                        self.buf.insert_str(out.encode_utf8(&mut tmp));
                        cx.emit(TextInputEvent::Changed(self.buf.value.clone()));
                        cx.notify();
                    }
                }
            }
        }
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let is_empty = self.buf.value.is_empty();
        let border = if focused { BORDER_FOCUS } else { BORDER };
        let txt_color = if is_empty { TEXT_MUTED } else { TEXT_PRIMARY };
        let fh = self.focus_handle.clone();
        let clear_id: SharedString = format!("{}-clear", self.id).into();
        let selected_all = focused && self.buf.selected_all && !is_empty;
        self.buf.clamp_cursor();
        let before = self.buf.value[..self.buf.cursor].to_owned();
        let after = self.buf.value[self.buf.cursor..].to_owned();

        div()
            .id(self.id.clone())
            .track_focus(&self.focus_handle)
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .w_full()
            .min_w(px(140.0))
            .h(px(34.0))
            .px_3()
            .rounded_md()
            .bg(rgb(BG_INPUT))
            .border_1()
            .border_color(rgb(border))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&fh, cx);
                cx.stop_propagation();
            })
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .overflow_hidden()
                    .text_sm()
                    .text_color(rgb(txt_color))
                    .when(is_empty, |el| {
                        el.when(focused, |el| {
                            el.child(
                                div()
                                    .mr(px(2.0))
                                    .w(px(1.5))
                                    .h(px(14.0))
                                    .bg(rgb(theme::ACCENT_CYAN)),
                            )
                        })
                        .child(self.placeholder.clone())
                    })
                    .when(!is_empty, |el| {
                        if selected_all {
                            el.child(
                                div()
                                    .px(px(1.0))
                                    .rounded_sm()
                                    .bg(rgba((theme::ACCENT_CYAN << 8) | 0x44))
                                    .child(self.buf.value.clone()),
                            )
                        } else {
                            el.child(before)
                                .when(focused, |el| {
                                    el.child(
                                        div()
                                            .mx(px(0.5))
                                            .w(px(1.5))
                                            .h(px(14.0))
                                            .bg(rgb(theme::ACCENT_CYAN)),
                                    )
                                })
                                .child(after)
                        }
                    }),
            )
            .when(!is_empty, |el| {
                el.child(
                    div()
                        .id(clear_id)
                        .px_1()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .hover(|s| s.text_color(rgb(TEXT_PRIMARY)))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.buf.clear();
                            cx.emit(TextInputEvent::Changed(String::new()));
                            cx.notify();
                        }))
                        .child("x"),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::TextBuffer;

    #[test]
    fn text_buffer_handles_utf8_cursor_backspace_delete_and_select_all() {
        let mut b = TextBuffer::new("你好ab".to_owned());
        assert_eq!(b.cursor, b.value.len());

        b.move_left();
        b.move_left();
        assert_eq!(&b.value[..b.cursor], "你好");
        assert!(b.insert_str("!"));
        assert_eq!(b.value, "你好!ab");

        assert!(b.backspace());
        assert_eq!(b.value, "你好ab");

        assert!(b.delete());
        assert_eq!(b.value, "你好b");

        b.move_home();
        assert_eq!(b.cursor, 0);
        assert!(b.delete());
        assert_eq!(b.value, "好b");

        b.move_end();
        assert_eq!(b.cursor, b.value.len());

        b.select_all();
        assert!(b.selected_all);
        assert!(b.insert_str("new"));
        assert_eq!(b.value, "new");
        assert!(!b.selected_all);

        b.set_value("中文".to_owned());
        b.cursor = 1; // mid UTF-8 char
        b.clamp_cursor();
        assert_eq!(b.cursor, 0);
    }
}
