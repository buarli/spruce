use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn playback_duration(&self) -> u64 {
        self.playback
            .as_ref()
            .and_then(|pb| pb.item.as_ref())
            .map(|track| track.duration_ms)
            .unwrap_or(0)
    }

    pub(in crate::ui::app) fn position_from_fraction(&self, fraction: f32) -> Option<u64> {
        let duration = self.playback_duration();
        if duration == 0 {
            return None;
        }
        Some(((duration as f64) * (fraction.clamp(0.0, 1.0) as f64)) as u64)
    }

    pub(in crate::ui::app) fn apply_progress_local(&mut self, position: u64, cx: &mut Context<Self>) {
        let duration = self.playback_duration();
        let position = if duration > 0 {
            position.min(duration)
        } else {
            position
        };
        if let Some(pb) = self.playback.as_mut() {
            pb.progress_ms = position;
        }
        self.sync_mpris();
        cx.notify();
    }

    pub(in crate::ui::app) fn send_seek(&mut self, position: u64, cx: &mut Context<Self>) {
        if self.playback_restored {
            return;
        }
        self.mpris.emit_seeked(position);
        if let Some(in_flight) = self.seek_in_flight {
            self.seek_queued = if in_flight == position { None } else { Some(position) };
            return;
        }
        self.start_seek_request(position, cx);
    }

    pub(in crate::ui::app) fn start_seek_request(&mut self, position: u64, cx: &mut Context<Self>) {
        self.seek_in_flight = Some(position);
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.seek(position),
            |this, result, cx| {
                if let Err(error) = result {
                    this.set_toast(error, true);
                }
                this.seek_in_flight = None;
                if let Some(next) = this.seek_queued.take() {
                    this.start_seek_request(next, cx);
                }
            },
        );
    }

    pub(in crate::ui::app) fn begin_progress_drag(
        &mut self,
        fraction: f32,
        left: Pixels,
        width: Pixels,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self.position_from_fraction(fraction) else {
            return;
        };
        self.progress_drag = Some(ProgressDrag {
            left,
            width,
            last_request_at: Instant::now(),
            last_requested_position: position,
        });
        self.apply_progress_local(position, cx);
        self.send_seek(position, cx);
    }

    pub(in crate::ui::app) fn update_progress_drag(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let Some(position) = self.position_from_fraction(fraction) else {
            return;
        };
        let now = Instant::now();
        let changed = self.playback.as_ref().map(|pb| pb.progress_ms) != Some(position);
        let should_send = if let Some(drag) = self.progress_drag.as_mut() {
            if drag.last_requested_position != position
                && now.duration_since(drag.last_request_at) >= SEEK_SEND_INTERVAL
            {
                drag.last_request_at = now;
                drag.last_requested_position = position;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed || should_send {
            self.apply_progress_local(position, cx);
        }
        if should_send {
            self.send_seek(position, cx);
        }
    }

    pub(in crate::ui::app) fn finish_progress_drag(&mut self, fraction: Option<f32>, cx: &mut Context<Self>) {
        let Some(drag) = self.progress_drag.take() else {
            return;
        };
        let position = fraction
            .and_then(|fraction| self.position_from_fraction(fraction))
            .unwrap_or_else(|| {
                self.playback
                    .as_ref()
                    .map(|pb| pb.progress_ms)
                    .unwrap_or(0)
            });
        if self.playback.as_ref().map(|pb| pb.progress_ms) != Some(position) {
            self.apply_progress_local(position, cx);
        } else {
            cx.notify();
        }
        if drag.last_requested_position != position {
            self.send_seek(position, cx);
        }
        self.save_cache(cx);
    }

    pub(in crate::ui::app) fn apply_volume_local(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        self.volume = volume;
        if volume > 0 {
            self.last_volume = volume;
            self.muted = false;
        } else {
            self.muted = true;
        }
        if let Some(pb) = self.playback.as_mut() {
            if let Some(device) = pb.device.as_mut() {
                device.volume_percent = Some(volume);
            }
        }
        self.sync_mpris();
        cx.notify();
    }

    pub(in crate::ui::app) fn send_volume(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        if self.playback_restored {
            return;
        }
        if let Some(in_flight) = self.volume_in_flight {
            self.volume_queued = if in_flight == volume { None } else { Some(volume) };
            return;
        }
        self.start_volume_request(volume, cx);
    }

    pub(in crate::ui::app) fn start_volume_request(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        self.volume_in_flight = Some(volume);
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.set_volume(volume),
            |this, result, cx| {
                if let Err(error) = result {
                    this.set_toast(error, true);
                }
                this.volume_in_flight = None;
                if let Some(next) = this.volume_queued.take() {
                    this.start_volume_request(next, cx);
                }
            },
        );
    }

    pub(in crate::ui::app) fn set_volume(&mut self, volume: u32, cx: &mut Context<Self>) {
        let volume = volume.min(100);
        self.apply_volume_local(volume, cx);
        self.send_volume(volume, cx);
    }

    pub(in crate::ui::app) fn begin_volume_drag(
        &mut self,
        volume: u32,
        left: Pixels,
        width: Pixels,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        self.volume_drag = Some(VolumeDrag {
            left,
            width,
            last_request_at: now,
            last_requested_volume: volume,
        });
        self.apply_volume_local(volume, cx);
        self.send_volume(volume, cx);
    }

    pub(in crate::ui::app) fn update_volume_drag(&mut self, fraction: f32, cx: &mut Context<Self>) {
        let volume = volume_from_fraction(fraction);
        let now = Instant::now();
        let changed = self.volume != volume;
        let should_send = if let Some(drag) = self.volume_drag.as_mut() {
            if drag.last_requested_volume != volume
                && now.duration_since(drag.last_request_at) >= VOLUME_SEND_INTERVAL
            {
                drag.last_request_at = now;
                drag.last_requested_volume = volume;
                true
            } else {
                false
            }
        } else {
            false
        };
        if changed || should_send {
            self.apply_volume_local(volume, cx);
        }
        if should_send {
            self.send_volume(volume, cx);
        }
    }

    pub(in crate::ui::app) fn finish_volume_drag(&mut self, fraction: Option<f32>, cx: &mut Context<Self>) {
        let Some(drag) = self.volume_drag.take() else {
            return;
        };
        let volume = fraction
            .map(volume_from_fraction)
            .unwrap_or(self.volume)
            .min(100);
        if self.volume != volume || fraction.is_some() {
            self.apply_volume_local(volume, cx);
        }
        if drag.last_requested_volume != volume {
            self.send_volume(volume, cx);
        }
        self.save_cache(cx);
    }

    pub(in crate::ui::app) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.muted || self.volume == 0 {
            let restore = self.last_volume.max(1);
            self.set_volume(restore, cx);
        } else {
            self.set_volume(0, cx);
        }
    }
}
