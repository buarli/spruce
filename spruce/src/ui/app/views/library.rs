use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn library_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let liked_card = div()
            .id("liked-songs-card")
            .w_full()
            .p(px(18.))
            .rounded(px(p.radius))
            .bg(linear_gradient(
                120.,
                linear_color_stop(p.accent.opacity(0.35), 0.0),
                linear_color_stop(p.surface, 1.0),
            ))
            .border_1()
            .border_color(p.outline)
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(16.))
            .on_click(cx.listener(|this, _, _, cx| this.open_detail("liked", "", cx)))
            .child(
                div()
                    .size(px(64.))
                    .rounded(px(p.radius_sm))
                    .bg(p.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(Icon::HeartFilled, 28.0, p.on_accent)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .child("Liked Songs"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.secondary)
                            .child("Your saved collection from Spotify"),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_size(px(12.))
                    .text_color(p.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Open")
                    .child(icons::icon(Icon::ArrowRight, 13.0, p.accent)),
            );

        let body = if self.playlists.is_empty() {
            div()
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .text_size(px(13.))
                .text_color(p.secondary)
                .child("No playlists loaded yet. Refresh or sign in again.")
                .into_any_element()
        } else {
            self.playlist_grid(&self.playlists, cx)
        };

        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child("LIBRARY"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child("Your Library"),
                    ),
            )
            .child(liked_card)
            .child(section_header(p, "Playlists", "Your saved mixes and collections"))
            .child(body)
            .into_any_element()
    }
}
