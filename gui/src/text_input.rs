// SPDX-License-Identifier: GPL-3.0-only

use crate::theme::{self, BG_INPUT, BORDER, BORDER_FOCUS, TEXT_MUTED, TEXT_PRIMARY};
use gpui::{
    div, prelude::*, px, rgb, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, SharedString, Window,
};

#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
}

pub struct TextInput {
    id: SharedString,
    focus_handle: FocusHandle,
    value: String,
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
            value: initial.into(),
            placeholder: placeholder.into(),
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_value(&mut self, val: impl Into<String>, cx: &mut Context<Self>) {
        self.value = val.into();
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
                    self.value.push_str(&clean);
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                    cx.notify();
                }
            }
            return;
        }
        if ctrl && (key == "u" || key == "a") {
            if key == "u" {
                self.value.clear();
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
            }
            return;
        }
        match key {
            "backspace" | "delete" => {
                if self.value.pop().is_some() {
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                    cx.notify();
                }
            }
            "enter" => {
                cx.emit(TextInputEvent::Submit(self.value.clone()));
            }
            "space" => {
                self.value.push(' ');
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
            }
            _ => {
                if !ctrl && !ks.modifiers.alt {
                    if let Some(ref ch) = ks.key_char {
                        if !ch.is_empty() && ch.chars().all(|c| !c.is_control()) {
                            self.value.push_str(ch);
                            cx.emit(TextInputEvent::Changed(self.value.clone()));
                            cx.notify();
                        }
                    } else if key.len() == 1 {
                        let c = key.chars().next().unwrap_or(' ');
                        let out = if ks.modifiers.shift {
                            c.to_ascii_uppercase()
                        } else {
                            c
                        };
                        self.value.push(out);
                        cx.emit(TextInputEvent::Changed(self.value.clone()));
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
        let is_empty = self.value.is_empty();
        let display = if is_empty {
            self.placeholder.clone()
        } else {
            self.value.clone()
        };
        let border = if focused { BORDER_FOCUS } else { BORDER };
        let txt_color = if is_empty { TEXT_MUTED } else { TEXT_PRIMARY };
        let fh = self.focus_handle.clone();
        let clear_id: SharedString = format!("{}-clear", self.id).into();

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
                    .child(display)
                    .when(focused, |el| {
                        el.child(
                            div()
                                .ml(px(2.0))
                                .w(px(1.5))
                                .h(px(14.0))
                                .bg(rgb(theme::ACCENT_CYAN)),
                        )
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
                            this.value.clear();
                            cx.emit(TextInputEvent::Changed(String::new()));
                            cx.notify();
                        }))
                        .child("x"),
                )
            })
    }
}
