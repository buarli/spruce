use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let profile_name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "Spotify".to_string());
        let local = &self.local;
        let local_color = if local.running {
            p.accent
        } else if local.pairing {
            p.warning
        } else if local.error.is_some() {
            p.danger
        } else {
            p.dim
        };
        let local_text = if local.running {
            "Local playback ready".to_string()
        } else if local.pairing {
            "Pair Spruce in Spotify".to_string()
        } else if local.starting {
            "Starting local playback…".to_string()
        } else if let Some(error) = &local.error {
            error.clone()
        } else {
            "Local playback offline".to_string()
        };

        let nav_item = |id: &'static str,
                        label: &'static str,
                        icon: Icon,
                        active: bool,
                        this_cx: &mut Context<Self>,
                        action: fn(&mut SpruceApp, &mut Context<SpruceApp>)| {
            let bg = if active {
                p.surface
            } else {
                p.panel.opacity(0.0)
            };
            div()
                .id(id)
                .w_full()
                .flex()
                .items_center()
                .gap(px(11.))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(p.radius_sm))
                .bg(bg)
                .border_1()
                .border_color(if active { p.outline } else { rgba(0x00000000) })
                .when(!active, |el| el.hover(|style| style.bg(p.surface_hover)))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(if active { p.text } else { p.secondary })
                .on_click(this_cx.listener(move |this, _, _, cx| action(this, cx)))
                .child(
                    div()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(
                            icon,
                            16.0,
                            if active { p.accent } else { p.dim },
                        )),
                )
                .child(label)
        };

        let nav_home = nav_item("nav-home", "Home", Icon::Home, self.view == View::Home, cx, |this, cx| {
            this.navigate(View::Home, cx);
        });
        let nav_search = nav_item(
            "nav-search",
            "Search",
            Icon::Search,
            self.view == View::Search,
            cx,
            |this, cx| {
                this.navigate(View::Search, cx);
            },
        );
        let nav_library = nav_item(
            "nav-library",
            "Library",
            Icon::Library,
            self.view == View::Library,
            cx,
            |this, cx| {
                this.navigate(View::Library, cx);
            },
        );
        let liked_active = matches!(
            &self.view,
            View::Detail { kind, .. } if kind == "liked"
        );
        let nav_queue = nav_item(
            "nav-queue",
            "Queue",
            Icon::ListMusic,
            self.view == View::Queue,
            cx,
            |this, cx| {
                this.navigate(View::Queue, cx);
            },
        );
        let nav_liked = nav_item(
            "nav-liked",
            "Liked Songs",
            if liked_active {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            liked_active,
            cx,
            |this, cx| {
                this.open_detail("liked", "", cx);
            },
        );
        let nav_recommendations = self.show_recommendations.then(|| {
            nav_item(
                "nav-recommendations",
                "Recommended",
                Icon::Sparkles,
                self.view == View::Recommendations,
                cx,
                |this, cx| {
                    this.navigate(View::Recommendations, cx);
                },
            )
        });
        let nav_artists = self.show_favourites.then(|| {
            nav_item(
                "nav-artists",
                "Favourite artists",
                Icon::Star,
                self.view == View::Artists,
                cx,
                |this, cx| {
                    this.navigate(View::Artists, cx);
                },
            )
        });

        let playlists = &self.playlists;
        let current_detail = match &self.view {
            View::Detail { kind, id } if kind == "playlist" => Some(id.clone()),
            _ => None,
        };
        let playlist_rows: Vec<AnyElement> = playlists
            .iter()
            .map(|playlist| {
                let active = current_detail.as_deref() == Some(playlist.id.as_str());
                let id_for_click = playlist.id.clone();
                div()
                    .id(format!("side-playlist-{}", playlist.id))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(p.radius_sm))
                    .bg(if active { p.surface } else { p.panel })
                    .border_1()
                    .border_color(if active { p.outline } else { rgba(0x00000000) })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_detail("playlist", id_for_click.clone(), cx);
                    }))
                    .child(cover_images(&playlist.images, 1, &playlist.name, 30.0, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(if active {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if active { p.text } else { p.secondary })
                                    .text_ellipsis()
                                    .child(playlist.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.dim)
                                    .text_ellipsis()
                                    .child(format!("{} tracks", playlist.total_tracks)),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let mut list = div()
            .id("sidebar-playlists")
            .flex()
            .flex_col()
            .gap(px(2.))
            .flex_1()
            .overflow_y_scroll()
            .children(playlist_rows);
        if self.playlists.is_empty() {
            list = list.child(
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(p.dim)
                    .child("Your playlists will appear here."),
            );
        }

        div()
            .w(px(if self.palette.compact { 206. } else { 236. }))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(12.))
            .bg(p.panel)
            .border_r_1()
            .border_color(p.outline)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .pb(px(10.))
                    .pt(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .child(
                                div()
                                    .size(px(26.))
                                    .rounded(px(p.radius_sm))
                                    .bg(linear_gradient(
                                        135.,
                                        linear_color_stop(p.accent, 0.0),
                                        linear_color_stop(p.accent_hover, 1.0),
                                    ))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(p.on_accent)
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(15.))
                                    .child("S"),
                            )
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Spruce"),
                            ),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .text_size(px(9.))
                            .text_color(p.dim)
                            .child("GPUI"),
                    ),
            )
            .child(nav_home)
            .child(nav_search)
            .child(nav_library)
            .child(nav_queue)
            .child(nav_liked)
            .when_some(nav_recommendations, |el, item| el.child(item))
            .when_some(nav_artists, |el, item| el.child(item))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .pt(px(14.))
                    .pb(px(4.))
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("PLAYLISTS"),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(p.dim)
                            .child(format!("{}", self.playlists.len())),
                    ),
            )
            .child(list)
            .child(
                div()
                    .id("sidebar-local")
                    .w_full()
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.open_drawer(cx)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(local_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_size(px(11.))
                                    .text_color(if local.error.is_some() {
                                        p.danger
                                    } else {
                                        p.secondary
                                    })
                                    .text_ellipsis()
                                    .child(local_text),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("Settings"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .pt(px(2.))
                    .child(
                        div()
                            .size(px(24.))
                            .rounded_full()
                            .bg(p.accent.opacity(0.25))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.))
                            .text_color(p.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(
                                profile_name
                                    .chars()
                                    .next()
                                    .unwrap_or('S')
                                    .to_uppercase()
                                    .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.5))
                            .text_color(p.secondary)
                            .text_ellipsis()
                            .child(profile_name),
                    ),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn topbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let can_back = self.history_index > 0;
        let can_forward = self.history_index + 1 < self.history.len();
        let profile_name = self
            .profile
            .as_ref()
            .map(|profile| profile.name().to_string())
            .unwrap_or_else(|| "Spotify".to_string());
        let refreshing =
            self.home_loading || self.search_loading || self.detail_loading || self.queue_loading;

        div()
            .h(px(64.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(20.))
            .bg(p.bg_elevated)
            .border_b_1()
            .border_color(p.outline)
            .flex_none()
            .child(
                icon_button(p, "nav-back", 34., p.panel, true, can_back)
                    .opacity(if can_back { 1.0 } else { 0.35 })
                    .child(icons::icon(
                        Icon::ChevronLeft,
                        17.0,
                        if can_back { p.secondary } else { p.dim },
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
            )
            .child(
                icon_button(p, "nav-forward", 34., p.panel, true, can_forward)
                    .opacity(if can_forward { 1.0 } else { 0.35 })
                    .child(icons::icon(
                        Icon::ChevronRight,
                        17.0,
                        if can_forward { p.secondary } else { p.dim },
                    ))
                    .on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .max_w(px(560.))
                    .min_w(px(0.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child(self.search_input.clone()),
                    ),
            )
            .child(
                toolbar_button(p, "refresh-button")
                    .child(icons::icon(
                        Icon::Refresh,
                        14.0,
                        if refreshing { p.accent } else { p.secondary },
                    ))
                    .child("Refresh")
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_home(cx))),
            )
            .child(
                toolbar_button(p, "themes-button")
                    .child(icons::icon(Icon::Settings, 14.0, p.secondary))
                    .child("Settings")
                    .on_click(cx.listener(|this, _, _, cx| this.open_drawer(cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(6.))
                    .child(
                        div()
                            .size(px(30.))
                            .rounded_full()
                            .bg(p.accent.opacity(0.22))
                            .border_1()
                            .border_color(p.accent.opacity(0.5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(
                                profile_name
                                    .chars()
                                    .next()
                                    .unwrap_or('S')
                                    .to_uppercase()
                                    .to_string(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(profile_name),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(p.dim)
                                    .child("Spotify"),
                            ),
                    )
                    .child(
                        div()
                            .id("top-signout")
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(p.radius_sm))
                            .bg(p.panel)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .child("Sign out")
                            .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                    ),
            )
            .into_any_element()
    }
}
