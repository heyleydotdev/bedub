mod app;
mod project;
mod script;

use app::BedubApp;
use gpui::*;
use gpui_platform::application;

fn main() {
    application().run(|cx: &mut App| {
        let fonts = vec![
            include_bytes!("../assets/fonts/geist/Geist[wght].ttf")
                .as_slice()
                .into(),
        ];
        cx.text_system().add_fonts(fonts).expect("load Geist");

        let bounds = WindowBounds::centered(None, size(px(1100.), px(720.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(bounds),
                titlebar: Some(TitlebarOptions {
                    title: Some("Bedub".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| cx.new(|cx| BedubApp::new(window, cx)),
        )
        .unwrap();
        cx.activate(true);
    });
}
