use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn login_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let redirect = crate::backend::core::REDIRECT_URI;
        let busy = self.auth_busy;
        let error = self.auth_error.clone();

        let mut card = div()
            .w(px(520.))
            .p(px(32.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .size(px(44.))
                            .rounded(px(p.radius_sm))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.accent)
                            .text_color(p.on_accent)
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child("S"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Spruce"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.dim)
                                    .child("A native Spotify client in Rust + GPUI"),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Connect your Spotify account"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(p.secondary)
                    .line_height(px(20.))
                    .child(
                        "Sign in with your own Spotify Developer app using OAuth PKCE. \
                         Save the redirect URI below in your Spotify app settings first.",
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("SPOTIFY CLIENT ID"),
                    )
                    .child(self.client_id_input.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("REDIRECT URI"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_family("JetBrains Mono")
                                    .child(redirect.to_string()),
                            ),
                    )
                    .child(
                        div()
                            .id("copy-redirect")
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface_hover)
                            .hover(|style| style.bg(p.surface_active))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    crate::backend::core::REDIRECT_URI.to_string(),
                                ));
                                this.set_toast("Redirect URI copied.", false);
                                cx.notify();
                            }))
                            .child("Copy"),
                    ),
            );

        if let Some(error) = error {
            card = card.child(
                div()
                    .p(px(12.))
                    .rounded(px(p.radius_sm))
                    .bg(p.danger.opacity(0.12))
                    .border_1()
                    .border_color(p.danger.opacity(0.45))
                    .text_color(p.danger)
                    .text_size(px(12.))
                    .child(error),
            );
        }

        let button_label = if busy {
            "Waiting for Spotify in your browser…"
        } else {
            "Sign in with Spotify"
        };
        card = card.child(
            div()
                .id("login-button")
                .w_full()
                .h(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(p.radius_sm))
                .bg(if busy { p.surface_active } else { p.accent })
                .hover(|style| style.bg(p.accent_hover))
                .cursor_pointer()
                .text_color(p.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .when(busy, |el| {
                    el.child(
                        div()
                            .text_size(px(13.))
                            .with_animation(
                                "login-pulse",
                                Animation::new(Duration::from_millis(700))
                                    .repeat()
                                    .with_max_fps(30.0)
                                    .with_easing(ease_in_out),
                                |el, delta| el.opacity(0.55 + 0.45 * delta),
                            )
                            .child(button_label),
                    )
                })
                .when(!busy, |el| el.child(button_label))
                .on_click(cx.listener(|this, _, _, cx| this.start_login(cx))),
        );

        card = card.child(
            div()
                .text_size(px(11.5))
                .text_color(p.dim)
                .line_height(px(17.))
                .child(
                    "Soloist local playback starts automatically after sign-in. \
                     If you already signed in before, Spruce resumes from your saved session.",
                ),
        );

        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.bg)
            .child(
                div()
                    .absolute()
                    .top(px(120.))
                    .left(px(120.))
                    .size(px(360.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.07)),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(100.))
                    .right(px(140.))
                    .size(px(420.))
                    .rounded_full()
                    .bg(p.surface_hover.opacity(0.35)),
            )
            .child(
                card.with_animation(
                    "login-card-in",
                    Animation::new(Duration::from_millis(420))
                        .with_max_fps(60.0)
                        .with_easing(ease_out_quint()),
                    |el, delta| el.opacity(delta),
                ),
            )
            .into_any_element()
    }
}
