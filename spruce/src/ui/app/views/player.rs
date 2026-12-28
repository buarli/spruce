use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn player_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let track = self
            .playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .cloned();
        let is_playing = self
            .playback
            .as_ref()
            .map(|pb| pb.is_playing)
            .unwrap_or(false);
        let shuffle = self
            .playback
            .as_ref()
            .map(|pb| pb.shuffle_state)
            .unwrap_or(false);
        let repeat = self
            .playback
            .as_ref()
            .map(|pb| pb.repeat_state.clone())
            .unwrap_or_else(|| "off".to_string());
        let progress = self
            .playback
            .as_ref()
            .map(|pb| pb.progress_ms)
            .unwrap_or(0);
        let duration = track
            .as_ref()
            .map(|track| track.duration_ms)
            .unwrap_or(0);

        let device_label = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.name.clone())
            .or_else(|| self.local.running.then(|| self.local.device_name.clone()))
            .unwrap_or_else(|| "No device".to_string());

        let track_info = if let Some(track) = &track {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .flex_1()
                .min_w(px(0.))
                .child(track_cover(track, 52.0, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_ellipsis()
                                .child(track.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.secondary)
                                .text_ellipsis()
                                .child(track.artist_line()),
                        ),
                )
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .flex_1()
                .min_w(px(0.))
                .child(cover("Spruce", 52.0, p))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .child("Nothing playing"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(p.dim)
                                .child("Pick a track to start listening"),
                        ),
                )
        };

        let control_button = |id: &'static str,
                              icon: Icon,
                              active: bool,
                              size_px: f32,
                              this_cx: &mut Context<Self>,
                              action: fn(&mut SpruceApp, &mut Context<SpruceApp>)| {
            div()
                .id(id)
                .size(px(size_px))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(if active { p.surface } else { p.panel.opacity(0.0) })
                .hover(|style| style.bg(p.surface_hover))
                .cursor_pointer()
                .on_click(this_cx.listener(move |this, _, _, cx| action(this, cx)))
                .child(icons::icon(
                    icon,
                    if size_px >= 40.0 { 18.0 } else { 15.0 },
                    if active { p.accent } else { p.secondary },
                ))
        };

        let shuffle_btn = control_button("btn-shuffle", Icon::Shuffle, shuffle, 32.0, cx, |this, cx| {
            this.toggle_shuffle(cx);
        });
        let previous_btn =
            control_button("btn-previous", Icon::SkipPrevious, false, 32.0, cx, |this, cx| {
                this.previous_track(cx);
            });
        let next_btn = control_button("btn-next", Icon::SkipNext, false, 32.0, cx, |this, cx| {
            this.next_track(cx);
        });
        let repeat_active = repeat != "off";
        let repeat_icon = if repeat == "track" {
            Icon::RepeatOne
        } else {
            Icon::Repeat
        };
        let repeat_btn = control_button(
            "btn-repeat",
            repeat_icon,
            repeat_active,
            32.0,
            cx,
            |this, cx| this.cycle_repeat(cx),
        );
        let play_btn = div()
            .id("btn-play")
            .size(px(42.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.accent)
            .hover(|style| style.bg(p.accent_hover))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play_pause(cx)))
            .child(icons::icon(
                if is_playing { Icon::Pause } else { Icon::Play },
                18.0,
                p.on_accent,
            ));

        let progress_bar = self.progress_bar(cx);
        let volume_bar = self.volume_bar(cx);

        let transport = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .flex_1()
            .max_w(px(520.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(shuffle_btn)
                    .child(previous_btn)
                    .child(play_btn)
                    .child(next_btn)
                    .child(repeat_btn),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(36.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .child(format_duration(progress)),
                    )
                    .child(div().flex_1().child(progress_bar))
                    .child(
                        div()
                            .w(px(36.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .flex()
                            .justify_end()
                            .child(format_duration(duration)),
                    ),
            );

        let menu_open = self.device_menu_open;
        let device_menu = if menu_open {
            Some(self.device_menu(cx))
        } else {
            None
        };

        let footer_inner = div()
            .relative()
            .h(px(92.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(16.))
            .px(px(20.))
            .py(px(12.))
            .bg(linear_gradient(
                180.,
                linear_color_stop(p.panel, 0.0),
                linear_color_stop(p.bg_elevated, 1.0),
            ))
            .border_t_1()
            .border_color(p.outline)
            .child(div().w(px(196.)).min_w(px(0.)).flex().items_center().child(track_info))
            .child(div().flex_1().min_w(px(0.)).flex().justify_center().child(transport))
            .child(
                div()
                    .w(px(286.))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("btn-mute")
                            .size(px(30.))
                            .rounded(px(p.radius_sm))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.surface)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .child(icons::icon(
                                if self.muted {
                                    Icon::VolumeMute
                                } else {
                                    Icon::VolumeHigh
                                },
                                16.0,
                                if self.muted { p.danger } else { p.secondary },
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx))),
                    )
                    .child(volume_bar)
                    .child(
                        div()
                            .w(px(30.))
                            .text_size(px(10.5))
                            .text_color(p.dim)
                            .child(format!("{}%", self.volume)),
                    )
                    .child(
                        div()
                            .id("device-button")
                            .h(px(34.))
                            .max_w(px(112.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .rounded(px(p.radius_sm))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.outline)
                            .hover(|style| style.bg(p.surface_hover))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(p.secondary)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.device_menu_open = !this.device_menu_open;
                                if this.device_menu_open {
                                    this.refresh_devices(cx);
                                }
                                cx.notify();
                            }))
                            .child(icons::icon(Icon::Disc, 14.0, p.secondary))
                            .child(
                                div()
                                    .text_ellipsis()
                                    .child(device_label),
                            ),
                    ),
            );

        let mut outer = div().relative().flex_none().child(footer_inner);
        if let Some(menu) = device_menu {
            outer = outer.child(menu);
        }
        outer.into_any_element()
    }
}
