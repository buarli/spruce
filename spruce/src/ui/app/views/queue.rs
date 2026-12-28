use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn queue_row(
        &self,
        track: &Track,
        queue_index: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let current = queue_index.is_none()
            && self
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
        let track_for_click = track.clone();
        let menu_track_click = track.clone();
        let menu_track_secondary = track.clone();
        let remove_uri = track.uri.clone();
        let remove_name = track.name.clone();
        let row_id = format!("queue-track-{}-{}", track.id, track.uri);
        div()
            .id(row_id)
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(if p.compact { 5. } else { 9. }))
            .rounded(px(p.radius_sm))
            .bg(if current { p.surface } else { p.panel.opacity(0.0) })
            .when(!current, |el| {
                el.hover(|style| style.bg(p.surface_hover))
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.standard_click() && !current {
                    this.play_track(track_for_click.clone(), None, cx);
                }
            }))
            .on_aux_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.track_menu = Some(TrackMenuState {
                    track: menu_track_secondary.clone(),
                    context_uri: None,
                    queue_index,
                    from_recent: false,
                    position: event.position(),
                });
                cx.notify();
            }))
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
                    .w(px(150.))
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
                    .w(px(48.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_size(px(10.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if current { p.accent } else { p.dim })
                    .child(if current { "NOW" } else { "PLAY" }),
            )
            .when_some(queue_index, |el, index| {
                let remove_uri = remove_uri.clone();
                let remove_name = remove_name.clone();
                el.child(
                    div()
                        .id(format!("queue-remove-{}-{}", index, track.uri))
                        .size(px(26.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(p.radius_sm))
                        .hover(|style| style.bg(p.surface_hover))
                        .cursor_pointer()
                        .text_color(p.danger)
                        .child(icons::icon(Icon::Close, 14.0, p.danger))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_from_queue(
                                Some(index),
                                &remove_uri,
                                &remove_name,
                                cx,
                            );
                        })),
                )
            })
            .child(
                div()
                    .id(format!(
                        "queue-menu-{}-{}",
                        queue_index.unwrap_or(usize::MAX),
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
                            track: menu_track_click.clone(),
                            context_uri: None,
                            queue_index,
                            from_recent: false,
                            position: event.position(),
                        });
                        cx.notify();
                    }))
                    .child(menu_dots(p)),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn queue_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let currently = self.queue.currently_playing.clone();
        let upcoming = self.queue.queue.clone();
        let loading = self.queue_loading;
        let header = div()
            .flex()
            .items_center()
            .justify_between()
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
                            .child("QUEUE"),
                    )
                    .child(
                        div()
                            .text_size(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Up next"),
                    ),
            )
            .child(
                div()
                    .id("queue-refresh")
                    .h(px(34.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(p.radius_sm))
                    .bg(p.panel)
                    .border_1()
                    .border_color(p.outline)
                    .hover(|style| style.bg(p.surface_hover))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(p.secondary)
                    .gap(px(7.))
                    .child(icons::icon(
                        Icon::Refresh,
                        14.0,
                        if loading { p.accent } else { p.secondary },
                    ))
                    .child(if loading { "Refreshing…" } else { "Refresh" })
                    .on_click(cx.listener(|this, _, _, cx| this.refresh_queue(cx))),
            );
        let empty = |message: &str| {
            div()
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .text_size(px(12.5))
                .text_color(p.secondary)
                .child(message.to_string())
                .into_any_element()
        };
        let mut content = div().flex().flex_col().gap(px(22.)).child(header);
        if loading && currently.is_none() && upcoming.is_empty() {
            content = content.child(loading_block(p, "Loading queue…"));
        } else {
            let now_playing = match &currently {
                Some(track) => self.queue_row(track, None, cx),
                None => empty("Nothing is playing right now."),
            };
            let upcoming_rows: Vec<AnyElement> = upcoming
                .iter()
                .enumerate()
                .map(|(index, track)| self.queue_row(track, Some(index), cx))
                .collect();
            let up_next = if upcoming_rows.is_empty() {
                empty("Queue is empty. Use “+ Queue” on any song.")
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .children(upcoming_rows)
                    .into_any_element()
            };
            content = content
                .child(section_title(p, "Now playing"))
                .child(now_playing)
                .child(section_title(p, &format!("Up next · {}", upcoming.len())))
                .child(up_next);
        }
        content.into_any_element()
    }
}
