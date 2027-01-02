mod app;
mod assets;
mod changelog;
mod downloads;
mod export;
mod line_dialog;
mod logging;
mod logs_page;
#[allow(dead_code)] // The config keeps training-time fields only the tests read.
mod model_config;
mod models;
mod onnx;
mod open_script;
mod player;
mod project;
mod romanizer;
mod script;
mod script_line_draft;
mod settings;
mod sinhala_field;
mod subtitle;
mod synthesis;
#[cfg(test)]
mod test_fixtures;
mod test_voice;
mod theme;
mod time_input;
mod transliterate;
mod update;
mod wav;

use app::{bind_keys, BedubApp, APP_NAME};
use gpui_kit::component::{theme::Theme, TitleBar};
use gpui_kit::*;

fn main() {
    let _log_guard = logging::init();
    logging::install_panic_hook();
    tracing::info!(
        source = "app",
        "Bedub {} started",
        env!("CARGO_PKG_VERSION")
    );

    application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            init(cx);
            bind_keys(cx);

            let fonts = vec![
                include_bytes!("../assets/fonts/geist/Geist[wght].ttf")
                    .as_slice()
                    .into(),
                include_bytes!("../assets/fonts/geist/GeistMono[wght].ttf")
                    .as_slice()
                    .into(),
                include_bytes!("../assets/fonts/noto-sans-sinhala/NotoSansSinhala[wdth,wght].ttf")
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
                |window, cx| {
                    let app = cx.new(|cx| BedubApp::new(window, cx));
                    app.update(cx, |app, cx| app.start(cx));
                    app
                },
            )
            .expect("Failed to open window");
            cx.activate(true);
        });
}
