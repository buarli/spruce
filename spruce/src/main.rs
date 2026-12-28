mod backend;
mod ui;

use std::sync::Arc;

use gpui::{prelude::*, px, size, App, Bounds, KeyBinding, WindowBounds, WindowOptions};
use gpui_platform::application;

use ui::app::{SpruceApp, TogglePlayPause};
use ui::http_client::ReqwestHttpClient;
use ui::input::key_bindings;

fn all_key_bindings() -> Vec<KeyBinding> {
    // Register the app shortcut before input bindings so the TextInput
    // `NoAction` binding at the same context depth takes precedence.
    let mut bindings = vec![KeyBinding::new("space", TogglePlayPause, None)];
    bindings.extend(key_bindings());
    bindings
}

fn main() {
    env_logger::init();
    application()
        .with_http_client(Arc::new(ReqwestHttpClient::new()))
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(
        |cx: &mut App| {
            cx.bind_keys(all_key_bindings());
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Keystroke, KeyContext, Keymap};

    #[test]
    fn space_toggles_playback_outside_text_inputs() {
        let keymap = Keymap::new(all_key_bindings());
        let space = Keystroke::parse("space").unwrap();

        let (bindings, pending) = keymap.bindings_for_input(&[space.clone()], &[]);
        assert!(!pending);
        assert_eq!(bindings.len(), 1);
        assert!(bindings[0].action().partial_eq(&TogglePlayPause));

        let text_input = KeyContext::parse("TextInput").unwrap();
        let (bindings, pending) = keymap.bindings_for_input(&[space], &[text_input]);
        assert!(!pending);
        assert!(bindings.is_empty());
    }
}
