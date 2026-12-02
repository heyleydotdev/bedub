mod app;
mod project;
mod script;

use app::{BedubApp, NextField};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

fn main() {
    application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            init(cx);
            cx.bind_keys([KeyBinding::new("tab", NextField, Some("new-project"))]);

            let fonts = vec![include_bytes!("../assets/fonts/geist/Geist[wght].ttf")
                .as_slice()
                .into()];
            cx.text_system().add_fonts(fonts).expect("load Geist");
            Theme::change(ThemeMode::Dark, None, cx);
            Theme::update(cx, |theme| theme.font_family = "Geist".into());

            let bounds = WindowBounds::centered(None, size(px(1100.), px(720.)), cx);
            open_window(
                WindowOptions {
                    window_bounds: Some(bounds),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Bedub".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| BedubApp::new(window, cx)),
            )
            .expect("Failed to open window");
            cx.activate(true);
        });
}
