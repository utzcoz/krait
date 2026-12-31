// SPDX-License-Identifier: GPL-3.0-only

use gpui::{
    px, size, App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
};
use gpui_platform::application;
use krait_gui::app::KraitGuiApp;
use krait_gui::i18n::ResolvedLanguage;
use krait_gui::storage::{load_settings, GuiPaths};

fn main() {
    std::thread::spawn(|| {
        krait_gui::lifecycle::install_user_desktop_icon_best_effort();
    });
    let paths = GuiPaths::from_env();
    let settings = load_settings(&paths);
    let title = ResolvedLanguage::resolve(settings.language)
        .strings()
        .window_title;
    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some(krait_gui::lifecycle::APP_ID.to_owned()),
                icon: krait_gui::lifecycle::load_window_icon_rgba(),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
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
