use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn track_menu_panel(&self, menu: &TrackMenuState, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let track = menu.track.clone();
        let item = |id: String,
                    icon: Icon,
                    label: String,
                    danger: bool,
                    action: Box<dyn Fn(&mut SpruceApp, &mut Context<SpruceApp>)>|
         -> AnyElement {
            let text_color = if danger { p.danger } else { p.text };
            div()
                .id(id)
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(p.radius_sm))
                .hover(move |style| {
                    style.bg(if danger {
                        p.danger.opacity(0.14)
                    } else {
                        p.surface_hover
                    })
                })
                .cursor_pointer()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(text_color)
                .child(icons::icon(
                    icon,
                    15.0,
                    if danger { p.danger } else { p.secondary },
                ))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.track_menu = None;
                    action(this, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let separator = || {
            div()
                .w_full()
                .h(px(1.))
                .my(px(4.))
                .bg(p.outline)
                .into_any_element()
        };

        let mut panel = div()
            .id("track-context-menu")
            .w(px(246.))
            .p(px(6.))
            .rounded(px(p.radius))
            .bg(p.bg_elevated)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .px(px(10.))
                    .pt(px(6.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(track.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .text_ellipsis()
                            .child(track.artist_line()),
                    ),
            )
            .child(separator());

        let play_track = track.clone();
        let play_context = menu.context_uri.clone();
        panel = panel.child(item(
            "menu-play-now".to_string(),
            Icon::Play,
            "Play now".to_string(),
            false,
            Box::new(move |this, cx| {
                this.play_track(play_track.clone(), play_context.clone(), cx);
            }),
        ));

        let queue_track = track.clone();
        panel = panel.child(item(
            "menu-add-queue".to_string(),
            Icon::Plus,
            "Add to queue".to_string(),
            false,
            Box::new(move |this, cx| {
                this.queue_track(queue_track.clone(), cx);
            }),
        ));

        if let Some(index) = menu.queue_index {
            let uri = track.uri.clone();
            let name = track.name.clone();
            panel = panel.child(item(
                format!("menu-remove-queue-{index}"),
                Icon::Close,
                "Remove from queue".to_string(),
                true,
                Box::new(move |this, cx| {
                    this.remove_from_queue(Some(index), &uri, &name, cx);
                }),
            ));
        }

        if menu.from_recent {
            let recent_track = track.clone();
            panel = panel.child(item(
                "menu-remove-recent".to_string(),
                Icon::Close,
                "Remove from Jump back in".to_string(),
                true,
                Box::new(move |this, cx| {
                    this.remove_recent_track(recent_track.clone(), cx);
                }),
            ));
        }

        let artist = track
            .artists
            .iter()
            .find(|artist| !artist.id.is_empty())
            .cloned();
        let album = track
            .album
            .as_ref()
            .filter(|album| !album.id.is_empty())
            .cloned();
        if artist.is_some() || album.is_some() || !track.id.is_empty() {
            panel = panel.child(separator());
        }
        if let Some(artist) = artist {
            let artist_id = artist.id.clone();
            panel = panel.child(item(
                "menu-go-artist".to_string(),
                Icon::Music,
                "Go to artist".to_string(),
                false,
                Box::new(move |this, cx| {
                    this.open_detail("artist", artist_id.clone(), cx);
                }),
            ));
        }
        if let Some(album) = album {
            let album_id = album.id.clone();
            panel = panel.child(item(
                "menu-go-album".to_string(),
                Icon::Disc,
                "Go to album".to_string(),
                false,
                Box::new(move |this, cx| {
                    this.open_detail("album", album_id.clone(), cx);
                }),
            ));
        }
        if !track.id.is_empty() {
            let link = format!("https://open.spotify.com/track/{}", track.id);
            panel = panel.child(item(
                "menu-copy-link".to_string(),
                Icon::ExternalLink,
                "Copy song link".to_string(),
                false,
                Box::new(move |this, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                    this.set_toast("Copied song link.", false);
                }),
            ));
        }

        panel.into_any_element()
    }

    pub(in crate::ui::app) fn device_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let devices = self.effective_devices();
        let active_id = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.id.clone());
        let preferred = self.preferred_device_id.clone();

        let rows: Vec<AnyElement> = devices
            .into_iter()
            .map(|device| {
                let is_active = active_id.as_deref() == Some(device.id.as_str());
                let is_preferred = preferred.as_deref() == Some(device.id.as_str());
                let is_local = device.id == self.local.device_id;
                let device_for_click = device.clone();
                div()
                    .id(format!("device-{}", device.id))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(p.radius_sm))
                    .bg(if is_preferred || is_active {
                        p.surface
                    } else {
                        p.panel
                    })
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_device(device_for_click.clone(), cx);
                    }))
                    .child(
                        div()
                            .size(px(32.))
                            .rounded(px(p.radius_sm))
                            .bg(if is_local {
                                p.accent.opacity(0.18)
                            } else {
                                p.surface_active
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(
                                if is_local { Icon::Music } else { Icon::Disc },
                                15.0,
                                if is_local { p.accent } else { p.secondary },
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_ellipsis()
                                    .child(device.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(p.dim)
                                    .child(if is_local {
                                        "This computer · local playback".to_string()
                                    } else if is_active {
                                        format!("{} · active", device.kind)
                                    } else {
                                        device.kind.clone()
                                    }),
                            ),
                    )
                    .when(is_active || is_preferred, |el| {
                        el.child(
                            div()
                                .text_size(px(10.))
                                .text_color(p.accent)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if is_active { "ACTIVE" } else { "SELECTED" }),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        div()
            .id("device-menu")
            .absolute()
            .right(px(20.))
            .bottom(px(96.))
            .w(px(310.))
            .p(px(10.))
            .rounded(px(p.radius))
            .bg(p.bg_elevated)
            .border_1()
            .border_color(p.outline)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.dim)
                            .child("PLAYBACK DEVICE"),
                    )
                    .child(
                        div()
                            .id("devices-refresh")
                            .px(px(7.))
                            .py(px(3.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(10.5))
                            .text_color(p.secondary)
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_devices(cx))),
                    ),
            )
            .children(rows)
            .when(devices_empty(&self.devices, &self.local), |el| {
                el.child(
                    div()
                        .p(px(10.))
                        .text_size(px(12.))
                        .text_color(p.dim)
                        .child("No devices found. Open Spotify somewhere, or start local playback from Themes."),
                )
            })
            .into_any_element()
    }
}
