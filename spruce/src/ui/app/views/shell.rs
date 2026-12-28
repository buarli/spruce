use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn content_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = self.view.clone();
        let body = match view {
            View::Home => self.home_view(cx),
            View::Search => self.search_view(cx),
            View::Library => self.library_view(cx),
            View::Queue => self.queue_view(cx),
            View::Recommendations => self.recommendations_view(cx),
            View::Artists => self.artists_view(cx),
            View::Detail { .. } => self.detail_view(cx),
        };
        let p = self.palette;
        let padding = if p.compact { 18. } else { 28. };
        div()
            .id("content-scroll")
            .flex_1()
            .min_h(px(0.))
            .overflow_y_scroll()
            .child(
                div().p(px(padding)).w_full().child(
                    div().child(body).with_animation(
                        "content-transition",
                        Animation::new(Duration::from_millis(260))
                            .with_max_fps(60.0)
                            .with_easing(ease_out_quint()),
                        |el, delta| el.opacity(delta),
                    ),
                ),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn toast_view(&self) -> Option<AnyElement> {
        let toast = self.toast.as_ref()?;
        let p = self.palette;
        let color = if toast.error { p.danger } else { p.accent };
        Some(
            div()
                .id(format!("toast-{}", self.toast_seq))
                .absolute()
                .bottom(px(112.))
                .left(px(0.))
                .right(px(0.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .max_w(px(560.))
                        .px(px(16.))
                        .py(px(11.))
                        .rounded(px(p.radius_sm))
                        .bg(p.bg_elevated)
                        .border_1()
                        .border_color(color.opacity(0.6))
                        .shadow_lg()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(div().size(px(8.)).rounded_full().bg(color))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(if toast.error { p.danger } else { p.text })
                                .child(toast.message.clone()),
                        ),
                )
                .with_animation(
                    format!("toast-anim-{}", self.toast_seq),
                    Animation::new(Duration::from_millis(220))
                        .with_max_fps(60.0)
                        .with_easing(ease_out_quint()),
                    |el, delta| el.opacity(delta).mt(px((1.0 - delta) * 8.0)),
                )
                .into_any_element(),
        )
    }

    pub(in crate::ui::app) fn shell_view(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let sidebar = self.sidebar(cx);
        let topbar = self.topbar(cx);
        let content = self.content_view(cx);
        let footer = self.player_footer(cx);
        let drawer = if self.drawer_open {
            Some(self.drawer(cx))
        } else {
            None
        };
        let toast = self.toast_view();
        let track_menu = self.track_menu.clone();

        let mut shell = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| {
                    if window.focused(cx).is_some() {
                        window.blur(cx);
                    }
                }),
            )
            .bg(p.bg)
            .text_color(p.text)
            .font_family(p.font())
            .text_size(px(13.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(sidebar)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .flex()
                            .flex_col()
                            .child(topbar)
                            .child(content),
                    ),
            )
            .child(footer);

        if let Some(toast) = toast {
            shell = shell.child(toast);
        }
        if let Some(drawer) = drawer {
            shell = shell.child(drawer);
        }
        if let Some(menu) = track_menu {
            let panel = self.track_menu_panel(&menu, cx);
            shell = shell
                .child(
                    div()
                        .id("track-menu-backdrop")
                        .absolute()
                        .top(px(0.))
                        .left(px(0.))
                        .right(px(0.))
                        .bottom(px(0.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.track_menu = None;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.track_menu = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(
                    deferred(
                        anchored()
                            .position(menu.position)
                            .anchor(Anchor::TopLeft)
                            .snap_to_window_with_margin(px(8.))
                            .child(panel),
                    )
                    .with_priority(20),
                );
        }
        shell.into_any_element()
    }
}
