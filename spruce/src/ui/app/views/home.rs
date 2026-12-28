use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn playlist_card(&self, playlist: &Playlist, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let id_for_click = playlist.id.clone();
        div()
            .id(format!("playlist-card-{}", playlist.id))
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_detail("playlist", id_for_click.clone(), cx);
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_square()
                    .rounded(px(p.radius_sm))
                    .overflow_hidden()
                    .bg(p.surface)
                    .child(cover_images_fill(&playlist.images, 1, &playlist.name, p))
                    .child(
                        div()
                            .absolute()
                            .right(px(8.))
                            .bottom(px(8.))
                            .size(px(30.))
                            .rounded_full()
                            .bg(p.accent)
                            .opacity(0.94)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(Icon::Play, 12.0, p.on_accent)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(2.))
                    .pb(px(2.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(playlist.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(format!("{} tracks · {}", playlist.total_tracks, playlist.owner)),
                    ),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn playlist_grid(&self, playlists: &[Playlist], cx: &mut Context<Self>) -> AnyElement {
        div()
            .grid()
            .grid_cols(4)
            .gap(px(14.))
            .w_full()
            .children(
                playlists
                    .iter()
                    .map(|playlist| self.playlist_card(playlist, cx)),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn artist_card(&self, artist: &Artist, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let id = artist.id.clone();
        let subtitle = if !artist.genres.is_empty() {
            artist
                .genres
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(" · ")
        } else if artist.followers > 0 {
            format!("{} followers", artist.followers)
        } else {
            "Artist".to_string()
        };
        div()
            .id(format!("artist-card-{}", artist.key()))
            .w_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(p.radius))
            .bg(p.panel)
            .border_1()
            .border_color(p.outline)
            .when(!id.is_empty(), |el| {
                el.hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_detail("artist", id.clone(), cx);
                    }))
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_square()
                    .rounded_full()
                    .overflow_hidden()
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .child(cover_images_fill(&artist.images, 1, &artist.name, p)),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_ellipsis()
                            .child(artist.name.clone()),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_center()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(subtitle),
                    ),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn artist_grid(&self, artists: &[Artist], cx: &mut Context<Self>) -> AnyElement {
        div()
            .grid()
            .grid_cols(4)
            .gap(px(14.))
            .w_full()
            .children(artists.iter().map(|artist| self.artist_card(artist, cx)))
            .into_any_element()
    }

    pub(in crate::ui::app) fn home_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "there".to_string());
        let recent_count = self.recent.len();
        let playlist_count = self.playlists.len();

        let recent_rows: Vec<AnyElement> = self
            .recent
            .iter()
            .enumerate()
            .map(|(index, track)| self.track_row(track, Some(index), None, true, cx))
            .collect();

        let first_playlists = &self.playlists[..self.playlists.len().min(4)];
        let playlist_section = if self.playlists.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .child(
                    div()
                        .size(px(40.))
                        .rounded_full()
                        .bg(p.surface)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::ListMusic, 18.0, p.dim)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("No playlists yet"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.secondary)
                                .child("Press Refresh, or add a playlist in Spotify first."),
                        ),
                )
                .into_any_element()
        } else {
            self.playlist_grid(first_playlists, cx)
        };

        let chip = |icon: Icon, label: String| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .py(px(4.))
                .rounded_full()
                .bg(p.panel.opacity(0.85))
                .border_1()
                .border_color(p.outline)
                .text_size(px(10.5))
                .text_color(p.secondary)
                .child(icons::icon(icon, 11.0, p.dim))
                .child(label)
        };

        let primary_action = if recent_count == 0 {
            div()
                .id("home-find-music")
                .h(px(40.))
                .px(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(p.radius_sm))
                .bg(p.accent)
                .hover(|style| style.bg(p.accent_hover))
                .cursor_pointer()
                .text_color(p.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .gap(px(8.))
                .child(icons::icon(Icon::Search, 13.0, p.on_accent))
                .child("Find music")
                .on_click(cx.listener(|this, _, _, cx| this.navigate(View::Search, cx)))
                .into_any_element()
        } else {
            div()
                .id("play-recent")
                .h(px(40.))
                .px(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(p.radius_sm))
                .bg(p.accent)
                .hover(|style| style.bg(p.accent_hover))
                .cursor_pointer()
                .text_color(p.on_accent)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(13.))
                .gap(px(8.))
                .child(icons::icon(Icon::Play, 13.0, p.on_accent))
                .child("Play recently played")
                .on_click(cx.listener(|this, _, _, cx| this.play_recent(cx)))
                .into_any_element()
        };

        let banner = div()
            .relative()
            .overflow_hidden()
            .w_full()
            .p(px(26.))
            .rounded(px(p.radius))
            .bg(linear_gradient(
                125.,
                linear_color_stop(p.surface, 0.0),
                linear_color_stop(mix(p.surface, p.accent, 0.2), 1.0),
            ))
            .border_1()
            .border_color(p.outline)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(20.))
            .child(
                div()
                    .absolute()
                    .right(px(-42.))
                    .top(px(-92.))
                    .size(px(260.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.08)),
            )
            .child(
                div()
                    .absolute()
                    .right(px(110.))
                    .bottom(px(-118.))
                    .size(px(210.))
                    .rounded_full()
                    .bg(p.accent.opacity(0.05)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .child(div().size(px(6.)).rounded_full().bg(p.accent))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.accent)
                                    .child("HOME"),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(29.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(format!("{}, {name}", time_greeting())),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.secondary)
                            .child("Your music, right where you left it."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .pt(px(4.))
                            .child(chip(Icon::Music, format!("{recent_count} recent")))
                            .child(chip(Icon::ListMusic, format!("{playlist_count} playlists"))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .flex_none()
                    .child(primary_action)
                    .child(
                        div()
                            .id("home-refresh")
                            .h(px(40.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(7.))
                            .rounded(px(p.radius_sm))
                            .bg(p.panel.opacity(0.9))
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(p.secondary)
                            .child(icons::icon(
                                Icon::Refresh,
                                13.0,
                                if self.home_loading { p.accent } else { p.secondary },
                            ))
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
                    ),
            );

        let recent_body = if recent_rows.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .child(
                    div()
                        .size(px(42.))
                        .rounded_full()
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(Icon::Music, 19.0, p.accent)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("No recent tracks"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.secondary)
                                .child("Play something in Spruce or Spotify and it will show up here."),
                        ),
                )
                .child(
                    div()
                        .id("home-empty-search")
                        .h(px(34.))
                        .px(px(12.))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .rounded(px(p.radius_sm))
                        .bg(p.surface)
                        .border_1()
                        .border_color(p.outline)
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.secondary)
                        .child(icons::icon(Icon::Search, 12.0, p.secondary))
                        .child("Search")
                        .on_click(cx.listener(|this, _, _, cx| this.navigate(View::Search, cx))),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p(px(6.))
                .rounded(px(p.radius))
                .bg(p.panel.opacity(0.6))
                .border_1()
                .border_color(p.outline)
                .children(recent_rows)
                .into_any_element()
        };

        let recent_subtitle = if recent_count == 0 {
            "Songs you've played recently will show up here".to_string()
        } else {
            format!("{} unique tracks you've played recently", recent_count)
        };

        let mut content = div()
            .flex()
            .flex_col()
            .gap(px(26.))
            .child(banner)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_header(p, "Jump back in", &recent_subtitle))
                            .when(!self.recent.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("clear-recent")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .bg(p.panel)
                                        .border_1()
                                        .border_color(p.outline)
                                        .hover(|style| {
                                            style
                                                .bg(p.danger.opacity(0.12))
                                                .border_color(p.danger.opacity(0.5))
                                        })
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child(icons::icon(Icon::Close, 11.0, p.secondary))
                                        .child("Clear all")
                                        .on_click(cx.listener(|this, _, _, cx| this.clear_recent(cx))),
                                )
                            }),
                    )
                    .child(recent_body),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_header(p, "Your playlists", "Pick up where you left off"))
                            .when(self.playlists.len() > 4, |el| {
                                el.child(
                                    div()
                                        .id("home-view-library")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Library, cx)
                                        })),
                                )
                            }),
                    )
                    .child(playlist_section),
            );

        if self.show_recommendations {
            let preview = &self.recommended_playlists
                [..self.recommended_playlists.len().min(4)];
            let body = if self.recommended_playlists.is_empty() {
                if self.home_loading {
                    empty_panel(p, 
                        Icon::Sparkles,
                        "Finding playlists for you…",
                        "Matching your favourite artists with public playlists.",
                    )
                } else {
                    empty_panel(p, 
                        Icon::Sparkles,
                        "No recommendations yet",
                        "Like or listen to a few artists, then press Refresh.",
                    )
                }
            } else {
                self.playlist_grid(preview, cx)
            };
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_header(p, 
                                "Recommended playlists",
                                "Picked for you from your favourite artists",
                            ))
                            .when(!self.recommended_playlists.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("home-view-recommendations")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Recommendations, cx)
                                        })),
                                )
                            }),
                    )
                    .child(body),
            );
        }

        if self.show_favourites {
            let preview = &self.favourite_artists[..self.favourite_artists.len().min(4)];
            let body = if self.favourite_artists.is_empty() {
                if self.home_loading {
                    empty_panel(p, 
                        Icon::Star,
                        "Finding your favourite artists…",
                        "Ranking artists from your library and listening.",
                    )
                } else {
                    empty_panel(p, 
                        Icon::Star,
                        "No favourite artists yet",
                        "Like songs or save albums, then press Refresh.",
                    )
                }
            } else {
                self.artist_grid(preview, cx)
            };
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .child(section_header(p, 
                                "Favourite artists",
                                "Artists you follow and listen to most",
                            ))
                            .when(!self.favourite_artists.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("home-view-artists")
                                        .h(px(28.))
                                        .px(px(11.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(5.))
                                        .rounded(px(p.radius_sm))
                                        .hover(|style| style.bg(p.surface_hover))
                                        .cursor_pointer()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.secondary)
                                        .child("View all")
                                        .child(icons::icon(Icon::ArrowRight, 12.0, p.secondary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.navigate(View::Artists, cx)
                                        })),
                                )
                            }),
                    )
                    .child(body),
            );
        }

        content.into_any_element()
    }

    pub(in crate::ui::app) fn recommendations_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let header = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child("FOR YOU"),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Recommended playlists"),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(p.secondary)
                    .child("Public playlists picked to match your favourite artists."),
            );
        let body = if self.recommended_playlists.is_empty() {
            if self.home_loading {
                loading_block(p, "Finding playlists for you…")
            } else {
                empty_panel(p, 
                    Icon::Sparkles,
                    "No recommendations yet",
                    "Like or listen to a few artists, then press Refresh.",
                )
            }
        } else {
            self.playlist_grid(&self.recommended_playlists, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(header)
            .child(body)
            .into_any_element()
    }

    pub(in crate::ui::app) fn artists_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let header = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child("FOR YOU"),
            )
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Favourite artists"),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(p.secondary)
                    .child("Artists from the music you follow, like, and listen to."),
            );
        let body = if self.favourite_artists.is_empty() {
            if self.home_loading {
                loading_block(p, "Finding your favourite artists…")
            } else {
                empty_panel(p, 
                    Icon::Star,
                    "No favourite artists yet",
                    "Like songs or save albums, then press Refresh.",
                )
            }
        } else {
            self.artist_grid(&self.favourite_artists, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(header)
            .child(body)
            .into_any_element()
    }
}
