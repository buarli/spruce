use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn detail_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        if self.detail_loading {
            return loading_block(p, "Loading…").into_any_element();
        }
        if self.detail.is_none() {
            return div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .items_start()
                .child(section_title(p, "Could not load this view"))
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.secondary)
                        .child("Check your connection and try again."),
                )
                .child(
                    div()
                        .id("detail-retry")
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(p.radius_sm))
                        .bg(p.accent)
                        .text_color(p.on_accent)
                        .cursor_pointer()
                        .child("Retry")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let View::Detail { kind, id } = this.view.clone() {
                                this.backend
                                    .invalidate_detail(&kind, (!id.is_empty()).then_some(id.as_str()));
                                this.detail_key = None;
                                this.load_detail(kind, id, cx);
                            }
                        })),
                )
                .into_any_element();
        }
        let detail = self.detail.as_ref().expect("detail checked above");

        let context_uri = if detail.kind == "liked" {
            Some(LIKED_CONTEXT.to_string())
        } else {
            detail.context_uri.clone()
        };
        let cover_size = if p.compact { 144. } else { 176. };
        let header = div()
            .flex()
            .items_end()
            .gap(px(22.))
            .child(cover_image(detail.image.as_deref(), &detail.title, cover_size, p))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(detail.kind.to_uppercase()),
                    )
                    .child(
                        div()
                            .text_size(px(32.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_ellipsis()
                            .child(detail.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.secondary)
                            .child(detail.subtitle.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .pt(px(8.))
                            .child(
                                div()
                                    .id("detail-play")
                                    .h(px(40.))
                                    .px(px(22.))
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
                                    .child("Play")
                                    .on_click(cx.listener(|this, _, _, cx| this.play_detail(cx))),
                            )
                            .child(
                                div()
                                    .id("detail-refresh")
                                    .h(px(40.))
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
                                    .child("Reload")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let View::Detail { kind, id } = this.view.clone() {
                                            this.backend.invalidate_detail(
                                                &kind,
                                                (!id.is_empty()).then_some(id.as_str()),
                                            );
                                            this.detail_key = None;
                                            this.load_detail(kind, id, cx);
                                        }
                                    })),
                            ),
                    ),
            );

        let tracks: Vec<AnyElement> = detail
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| self.track_row(track, Some(index), context_uri.clone(), false, cx))
            .collect();

        let tracks_section = if tracks.is_empty() {
            div()
                .p(px(18.))
                .rounded(px(p.radius))
                .bg(p.panel)
                .border_1()
                .border_color(p.outline)
                .text_size(px(13.))
                .text_color(p.secondary)
                .child("No tracks to show here.")
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .children(tracks)
                .into_any_element()
        };

        div()
            .flex()
            .flex_col()
            .gap(px(22.))
            .child(header)
            .child(section_title(p, "Tracks"))
            .child(tracks_section)
            .into_any_element()
    }

}
