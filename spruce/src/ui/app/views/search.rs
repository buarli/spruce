use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn search_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        if self.search_query.trim().is_empty() {
            return div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .py(px(90.))
                .child(
                    div()
                        .size(px(58.))
                        .rounded_full()
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::Search, 24.0, p.accent)),
                )
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Search Spotify"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.secondary)
                        .child("Type a song, album, artist or playlist in the bar above and press Enter."),
                )
                .into_any_element();
        }
        if self.search_loading {
            return loading_block(p, "Searching Spotify…").into_any_element();
        }
        let results = &self.search_results;
        let is_empty = results.tracks.is_empty()
            && results.playlists.is_empty()
            && results.albums.is_empty()
            && results.artists.is_empty();

        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(22.))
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
                            .child("SEARCH"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(format!("Results for “{}”", self.search_query)),
                    ),
            );

        if is_empty {
            column = column.child(
                div()
                    .p(px(20.))
                    .rounded(px(p.radius))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .text_size(px(13.))
                    .text_color(p.secondary)
                    .child("No matches. Try a different search."),
            );
        }

        if !results.tracks.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(section_title(p, "Songs"))
                    .children(
                        results
                            .tracks
                            .iter()
                            .enumerate()
                            .map(|(index, track)| self.track_row(track, Some(index), None, false, cx)),
                    ),
            );
        }
        if !results.artists.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(section_title(p, "Artists"))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .children(results.artists.iter().map(|artist| {
                                let id_for_click = artist.id.clone();
                                div()
                                    .id(format!("artist-card-{}", artist.id))
                                    .w(px(176.))
                                    .p(px(12.))
                                    .rounded(px(p.radius))
                                    .bg(p.panel)
                                    .border_1()
                                    .border_color(p.outline)
                                    .hover(|style| style.bg(p.surface_hover))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(8.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_detail("artist", id_for_click.clone(), cx);
                                    }))
                                    .child(cover_images(&artist.images, 1, &artist.name, 120.0, p))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_ellipsis()
                                            .child(artist.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .child(if artist.followers > 0 {
                                                format!("{} followers", artist.followers)
                                            } else {
                                                "Artist".to_string()
                                            }),
                                    )
                                    .into_any_element()
                            })),
                    ),
            );
        }
        if !results.albums.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(section_title(p, "Albums"))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .children(results.albums.iter().map(|album| {
                                let id_for_click = album.id.clone();
                                div()
                                    .id(format!("album-card-{}", album.id))
                                    .w(px(176.))
                                    .p(px(10.))
                                    .rounded(px(p.radius))
                                    .bg(p.panel)
                                    .border_1()
                                    .border_color(p.outline)
                                    .hover(|style| style.bg(p.surface_hover))
                                    .cursor_pointer()
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.open_detail("album", id_for_click.clone(), cx);
                                    }))
                                    .child(cover_images(&album.images, 1, &album.name, 154.0, p))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_ellipsis()
                                            .child(album.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(p.dim)
                                            .text_ellipsis()
                                            .child(album.release_date.get(..4).unwrap_or("").to_string()),
                                    )
                                    .into_any_element()
                            })),
                    ),
            );
        }
        if !results.playlists.is_empty() {
            column = column.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(section_title(p, "Playlists"))
                    .child(self.playlist_grid(&results.playlists[..results.playlists.len().min(8)], cx)),
            );
        }
        column.into_any_element()
    }
}
