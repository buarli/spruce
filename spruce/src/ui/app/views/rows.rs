use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn toggle_row(
        &self,
        id: &'static str,
        title: &str,
        description: &str,
        on: bool,
        cx: &mut Context<Self>,
        action: fn(&mut SpruceApp, &mut Context<SpruceApp>),
    ) -> AnyElement {
        let p = self.palette;
        div()
            .id(id)
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(10.))
            .py(px(9.))
            .rounded(px(p.radius_sm))
            .bg(p.surface)
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                action(this, cx);
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.text)
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.dim)
                            .child(description.to_string()),
                    ),
            )
            .child(
                div()
                    .w(px(34.))
                    .h(px(18.))
                    .p(px(2.))
                    .flex_none()
                    .rounded_full()
                    .bg(if on { p.accent } else { p.surface_active })
                    .flex()
                    .items_center()
                    .when(on, |el| el.justify_end())
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .bg(if on { p.on_accent } else { p.secondary }),
                    ),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn track_row(
        &self,
        track: &Track,
        index: Option<usize>,
        context_uri: Option<String>,
        removable_recent: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let current = self
            .playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .is_some_and(|item| {
                if !item.uri.is_empty() && !track.uri.is_empty() {
                    item.uri == track.uri
                } else {
                    item.id == track.id
                }
            });
        let is_playing = current
            && self
                .playback
                .as_ref()
                .map(|pb| pb.is_playing)
                .unwrap_or(false);
        let track_for_click = track.clone();
        let queued_track = track.clone();
        let menu_track = track.clone();
        let menu_context = context_uri.clone();
        let menu_track_secondary = track.clone();
        let menu_context_secondary = context_uri.clone();
        let id = format!(
            "track-{}-{}-{}",
            track.id,
            index.unwrap_or(0),
            track.uri
        );

        div()
            .id(id)
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(if p.compact { 5. } else { 9. }))
            .rounded(px(p.radius_sm))
            .bg(if current {
                p.surface
            } else {
                p.panel.opacity(0.0)
            })
            .hover(|style| style.bg(p.surface_hover))
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.standard_click() {
                    this.play_track(
                        track_for_click.clone(),
                        context_uri.clone(),
                        cx,
                    );
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.track_menu = Some(TrackMenuState {
                    track: menu_track_secondary.clone(),
                    context_uri: menu_context_secondary.clone(),
                    queue_index: None,
                    from_recent: removable_recent,
                    position: event.position(),
                });
                cx.notify();
            }))
            .when_some(index, |el, index| {
                el.child(
                    div()
                        .w(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(is_playing, |el| el.child(equalizer(p)))
                        .when(!is_playing, |el| {
                            el.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(if current { p.accent } else { p.dim })
                                    .child(format!("{}", index + 1)),
                            )
                        }),
                )
            })
            .child(track_cover(track, if p.compact { 32. } else { 40. }, p))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if current { p.accent } else { p.text })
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
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .text_size(px(11.5))
                    .text_color(p.dim)
                    .text_ellipsis()
                    .child(
                        track
                            .album
                            .as_ref()
                            .map(|album| album.name.clone())
                            .unwrap_or_default(),
                    ),
            )
            .child(
                div()
                    .w(px(42.))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(p.dim)
                    .child(format_duration(track.duration_ms)),
            )
            .child(
                div()
                    .id(format!(
                        "queue-btn-{}-{}-{}",
                        track.id,
                        index.unwrap_or(usize::MAX),
                        track.uri
                    ))
                    .h(px(26.))
                    .px(px(9.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover).border_color(p.accent.opacity(0.6)))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.secondary)
                    .child(icons::icon(Icon::Plus, 11.0, p.secondary))
                    .child("Queue")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_track(queued_track.clone(), cx);
                    })),
            )
            .when(removable_recent, |el| {
                let remove_track = track.clone();
                el.child(
                    div()
                        .id(format!("recent-remove-{}-{}", track.id, track.uri))
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(p.radius_sm))
                        .hover(move |style| style.bg(p.danger.opacity(0.14)))
                        .cursor_pointer()
                        .child(icons::icon(Icon::Close, 13.0, p.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_recent_track(remove_track.clone(), cx);
                        })),
                )
            })
            .child(
                div()
                    .id(format!(
                        "track-menu-{}-{}-{}",
                        track.id,
                        index.unwrap_or(usize::MAX),
                        track.uri
                    ))
                    .size(px(26.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.track_menu = Some(TrackMenuState {
                            track: menu_track.clone(),
                            context_uri: menu_context.clone(),
                            queue_index: None,
                            from_recent: removable_recent,
                            position: event.position(),
                        });
                        cx.notify();
                    }))
                    .child(menu_dots(p)),
            )
            .into_any_element()
    }
}
