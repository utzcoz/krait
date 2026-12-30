// SPDX-License-Identifier: GPL-3.0-only

use gpui::{
    px, size, App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
};
use gpui_platform::application;
use krait_gui::app::KraitGuiApp;

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Krait — Xbox Series X|S Dashboard".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(KraitGuiApp::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
