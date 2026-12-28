mod backend;
mod ui;

use std::sync::Arc;

use gpui::{prelude::*, px, size, App, Bounds, WindowBounds, WindowOptions};
use gpui_platform::application;

use ui::app::SpruceApp;
use ui::http_client::ReqwestHttpClient;
use ui::input::key_bindings;

fn main() {
    env_logger::init();
    application()
        .with_http_client(Arc::new(ReqwestHttpClient::new()))
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(
        |cx: &mut App| {
            cx.bind_keys(key_bindings());
            let bounds = Bounds::centered(None, size(px(1320.), px(860.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Spruce".into()),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                app_id: Some("spruce".to_string()),
                window_min_size: Some(size(px(1040.), px(680.))),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                window.set_window_title("Spruce");
                cx.new(|cx| SpruceApp::new(cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        },
    );
}
