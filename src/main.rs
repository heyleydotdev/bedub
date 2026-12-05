mod app;
mod models;
mod project;
mod script;
mod theme;

use app::{Back, BedubApp, CloseProject, Forward, NextField, APP_NAME};
use gpui_kit::component::{theme::Theme, TitleBar};
use gpui_kit::*;

fn main() {
    application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            init(cx);
            cx.bind_keys([
                KeyBinding::new("tab", NextField, Some("new-project")),
                KeyBinding::new("ctrl-w", CloseProject, None),
                KeyBinding::new("alt-left", Back, None),
                KeyBinding::new("alt-right", Forward, None),
            ]);

            let fonts = vec![
                include_bytes!("../assets/fonts/geist/Geist[wght].ttf")
                    .as_slice()
                    .into(),
                include_bytes!("../assets/fonts/geist/GeistMono[wght].ttf")
                    .as_slice()
                    .into(),
            ];
            cx.text_system()
                .add_fonts(fonts)
                .expect("load the Geist fonts");
            theme::init(cx);
            Theme::update(cx, |theme| theme.font_family = "Geist".into());

            let bounds = WindowBounds::centered(None, size(px(1100.), px(720.)), cx);
            open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    window_min_size: Some(size(px(1024.), px(600.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some(APP_NAME.into()),
                        ..TitleBar::title_bar_options()
                    }),
                    ..TitleBar::window_options()
                },
                cx,
                |window, cx| cx.new(|cx| BedubApp::new(window, cx)),
            )
            .expect("Failed to open window");
            cx.activate(true);
        });
}
