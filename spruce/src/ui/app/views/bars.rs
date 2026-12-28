use super::super::components::*;
use super::super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn progress_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let duration = self
            .playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .map(|track| track.duration_ms)
            .unwrap_or(0);
        let progress = self
            .playback
            .as_ref()
            .map(|pb| pb.progress_ms)
            .unwrap_or(0)
            .min(duration.max(1));
        let fraction = if duration > 0 {
            (progress as f32 / duration as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let entity = cx.entity();
        let dragging = self.progress_drag.is_some();
        div()
            .w_full()
            .h(px(16.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let track = Bounds::new(
                            point(bounds.left(), bounds.center().y - px(2.)),
                            size(bounds.size.width, px(4.)),
                        );
                        window.paint_quad(quad(
                            track,
                            px(2.),
                            p.surface_active,
                            px(0.),
                            transparent_black(),
                            Default::default(),
                        ));
                        if fraction > 0.0 {
                            let fill = Bounds::new(
                                track.origin,
                                size(bounds.size.width * fraction, track.size.height),
                            );
                            window.paint_quad(quad(
                                fill,
                                px(2.),
                                p.accent,
                                px(0.),
                                transparent_black(),
                                Default::default(),
                            ));
                        }
                        let thumb_x = bounds.left() + bounds.size.width * fraction;
                        window.paint_quad(quad(
                            Bounds::new(
                                point(thumb_x - px(5.), bounds.center().y - px(5.)),
                                size(px(10.), px(10.)),
                            ),
                            px(5.),
                            p.accent,
                            px(0.),
                            transparent_black(),
                            Default::default(),
                        ));
                        let down_entity = entity.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture
                                || event.button != MouseButton::Left
                                || !bounds.contains(&event.position)
                            {
                                return;
                            }
                            let fraction = fraction_from_x(
                                bounds.left(),
                                bounds.size.width,
                                event.position.x,
                            );
                            let _ = down_entity.update(cx, |this, cx| {
                                this.begin_progress_drag(
                                    fraction,
                                    bounds.left(),
                                    bounds.size.width,
                                    cx,
                                );
                            });
                        });
                        if dragging {
                            let move_entity = entity.clone();
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                                if phase != DispatchPhase::Capture {
                                    return;
                                }
                                let _ = move_entity.update(cx, |this, cx| {
                                    let Some(drag) = this.progress_drag else {
                                        return;
                                    };
                                    let fraction = fraction_from_x(
                                        drag.left,
                                        drag.width,
                                        event.position.x,
                                    );
                                    if event.dragging() {
                                        this.update_progress_drag(fraction, cx);
                                    } else {
                                        this.finish_progress_drag(Some(fraction), cx);
                                    }
                                });
                            });
                            let up_entity = entity.clone();
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                                if phase != DispatchPhase::Capture
                                    || event.button != MouseButton::Left
                                {
                                    return;
                                }
                                let _ = up_entity.update(cx, |this, cx| {
                                    let Some(drag) = this.progress_drag else {
                                        return;
                                    };
                                    let fraction = fraction_from_x(
                                        drag.left,
                                        drag.width,
                                        event.position.x,
                                    );
                                    this.finish_progress_drag(Some(fraction), cx);
                                });
                            });
                        }
                    },
                )
                .w_full()
                .h(px(16.)),
            )
            .into_any_element()
    }

    pub(in crate::ui::app) fn volume_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let fraction = (self.volume as f32 / 100.0).clamp(0.0, 1.0);
        let entity = cx.entity();
        let dragging = self.volume_drag.is_some();
        div()
            .w(px(80.))
            .min_w(px(54.))
            .h(px(16.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        let track = Bounds::new(
                            point(bounds.left(), bounds.center().y - px(2.)),
                            size(bounds.size.width, px(4.)),
                        );
                        window.paint_quad(quad(
                            track,
                            px(2.),
                            p.surface_active,
                            px(0.),
                            transparent_black(),
                            Default::default(),
                        ));
                        if fraction > 0.0 {
                            let fill = Bounds::new(
                                track.origin,
                                size(bounds.size.width * fraction, track.size.height),
                            );
                            window.paint_quad(quad(
                                fill,
                                px(2.),
                                p.accent,
                                px(0.),
                                transparent_black(),
                                Default::default(),
                            ));
                        }
                        let thumb_x = bounds.left() + bounds.size.width * fraction;
                        window.paint_quad(quad(
                            Bounds::new(
                                point(thumb_x - px(4.), bounds.center().y - px(4.)),
                                size(px(8.), px(8.)),
                            ),
                            px(4.),
                            p.accent,
                            px(0.),
                            transparent_black(),
                            Default::default(),
                        ));
                        let down_entity = entity.clone();
                        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture
                                || event.button != MouseButton::Left
                                || !bounds.contains(&event.position)
                            {
                                return;
                            }
                            let fraction = fraction_from_x(
                                bounds.left(),
                                bounds.size.width,
                                event.position.x,
                            );
                            let volume = volume_from_fraction(fraction);
                            let _ = down_entity.update(cx, |this, cx| {
                                this.begin_volume_drag(
                                    volume,
                                    bounds.left(),
                                    bounds.size.width,
                                    cx,
                                );
                            });
                        });
                        if dragging {
                            let move_entity = entity.clone();
                            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                                if phase != DispatchPhase::Capture {
                                    return;
                                }
                                let _ = move_entity.update(cx, |this, cx| {
                                    let Some(drag) = this.volume_drag else {
                                        return;
                                    };
                                    let fraction = fraction_from_x(
                                        drag.left,
                                        drag.width,
                                        event.position.x,
                                    );
                                    if event.dragging() {
                                        this.update_volume_drag(fraction, cx);
                                    } else {
                                        this.finish_volume_drag(Some(fraction), cx);
                                    }
                                });
                            });
                            let up_entity = entity.clone();
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                                if phase != DispatchPhase::Capture
                                    || event.button != MouseButton::Left
                                {
                                    return;
                                }
                                let _ = up_entity.update(cx, |this, cx| {
                                    let Some(drag) = this.volume_drag else {
                                        return;
                                    };
                                    let fraction = fraction_from_x(
                                        drag.left,
                                        drag.width,
                                        event.position.x,
                                    );
                                    this.finish_volume_drag(Some(fraction), cx);
                                });
                            });
                        }
                    },
                )
                .w_full()
                .h(px(16.)),
            )
            .into_any_element()
    }
}
