use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn clear_playback_restored(&mut self) {
        self.playback_restored = false;
        self.restore_guard_cancel.cancel();
    }

    pub(in crate::ui::app) fn start_restore_guard(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let cancel = self.restore_guard_cancel.clone();
        tasks::spawn(
            cx,
            move || {
                let start_deadline = Instant::now() + Duration::from_secs(15);
                while !backend.local_status().running {
                    if cancel.is_cancelled() || Instant::now() >= start_deadline {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(150));
                }
                // Soloist can receive a delayed play command from Spotify after
                // reconnecting. Wait for that window, then keep the local
                // device paused if it auto-resumed the saved track.
                std::thread::sleep(Duration::from_millis(3000));
                let check_until = Instant::now() + Duration::from_secs(8);
                while Instant::now() < check_until {
                    if cancel.is_cancelled() {
                        return;
                    }
                    match backend.playback() {
                        Ok(Some(playback)) => {
                            let local_id = backend.local_status().device_id;
                            let is_local = playback
                                .device
                                .as_ref()
                                .is_some_and(|device| device.id == local_id);
                            if playback.is_playing {
                                if !is_local {
                                    return;
                                }
                                if cancel.is_cancelled() {
                                    return;
                                }
                                let device_id = playback
                                    .device
                                    .as_ref()
                                    .map(|device| device.id.clone());
                                match backend.pause(device_id.as_deref()) {
                                    Ok(()) => return,
                                    Err(error) if error.is_rate_limited() => return,
                                    Err(_) => {}
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) if error.is_rate_limited() => return,
                        Err(_) => {}
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            },
            |_this, _result, _cx| {},
        );
    }

    pub(in crate::ui::app) fn tick(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_millis() as u64;
        self.last_tick = now;
        let mut changed = false;

        let mut save_progress = false;
        if self.progress_drag.is_none() {
            if let Some(playback) = self.playback.as_mut() {
                if playback.is_playing {
                    let duration = playback
                        .item
                        .as_ref()
                        .map(|track| track.duration_ms)
                        .unwrap_or(0);
                    if duration > 0 {
                        playback.progress_ms = (playback.progress_ms + elapsed).min(duration);
                    } else {
                        playback.progress_ms += elapsed;
                    }
                    changed = true;
                    if now.duration_since(self.last_progress_save) >= Duration::from_secs(2) {
                        save_progress = true;
                    }
                }
            }
        }
        if save_progress {
            self.last_progress_save = now;
            self.save_cache(cx);
        }

        let local = self.backend.local_status();
        let local_changed = local.running != self.local.running
            || local.starting != self.local.starting
            || local.pairing != self.local.pairing
            || local.error != self.local.error;
        if local_changed {
            let was_running = self.local.running;
            let was_pairing = self.local.pairing;
            self.local = local;
            changed = true;
            if self.local.running && !was_running {
                self.set_toast("Local playback is ready on this computer.", false);
                if self.playback_restored {
                    let backend = self.backend.clone();
                    tasks::spawn(
                        cx,
                        move || backend.pause(None),
                        |_this, _result, _cx| {},
                    );
                }
            }
            if self.local.pairing && !was_pairing && !self.pairing_notice_shown {
                self.pairing_notice_shown = true;
                self.set_toast(
                    "Pair Spruce once in Spotify → Connect → Devices → Spruce.",
                    false,
                );
            }
            if let Some(error) = self.local.error.clone() {
                if !error.is_empty() {
                    self.set_toast(error, true);
                }
            }
        }

        if let Some(toast) = &self.toast {
            if now.duration_since(toast.at) > Duration::from_secs(4) {
                self.toast = None;
                changed = true;
            }
        }

        let near_track_end = self.playback.as_ref().is_some_and(|playback| {
            playback.is_playing
                && playback.item.as_ref().is_some_and(|track| {
                    track.duration_ms > 0 && playback.progress_ms + 4000 >= track.duration_ms
                })
        });
        let poll_interval = if !self.removed_queue.is_empty()
            && self.playback_poll_interval_secs <= PLAYBACK_POLL_SECS
            && near_track_end
        {
            Duration::from_millis(QUEUE_REMOVE_POLL_MS)
        } else {
            Duration::from_secs(self.playback_poll_interval_secs)
        };
        if self.auth_logged_in
            && !self.playback_restored
            && !self.playback_polling
            && now.duration_since(self.last_playback_poll) >= poll_interval
        {
            self.request_playback(cx);
        }

        self.sync_mpris();
        if changed {
            cx.notify();
        }
    }

    pub(in crate::ui::app) fn start_ticker(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(TICK_INTERVAL_MS))
                    .await;
                let alive = this
                    .update(cx, |this, cx| this.tick(cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::ui::app) fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.devices(),
            |this, result, _cx| match result {
                Ok(devices) => this.devices = devices,
                Err(error) => this.set_toast(error, true),
            },
        );
    }

    pub(in crate::ui::app) fn request_playback(&mut self, cx: &mut Context<Self>) {
        if self.playback_polling || !self.auth_logged_in {
            return;
        }
        self.playback_polling = true;
        self.last_playback_poll = Instant::now();
        let epoch = self.playback_epoch.current();
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.playback(),
            move |this, result, cx| {
                this.playback_polling = false;
                if !this.playback_epoch.is_current(epoch) {
                    // A local play/pause/skip action happened while this poll
                    // was in flight; its snapshot is stale.
                    return;
                }
                match result {
                    Ok(Some(playback)) => {
                        this.playback_poll_interval_secs = PLAYBACK_POLL_SECS;
                        this.apply_playback(playback, cx);
                    }
                    Ok(None) => {
                        this.playback_poll_interval_secs = PLAYBACK_POLL_SECS;
                    }
                    Err(error) if error.is_rate_limited() => {
                        this.playback_poll_interval_secs = RATE_LIMIT_POLL_SECS;
                    }
                    Err(_) => {
                        this.playback_poll_interval_secs = PLAYBACK_POLL_SECS;
                    }
                }
            },
        );
    }

    pub(in crate::ui::app) fn apply_playback(&mut self, mut playback: Playback, cx: &mut Context<Self>) {
        if self.playback_restored {
            return;
        }
        if let Some((expected, until)) = self.playback_settle {
            if Instant::now() >= until {
                self.playback_settle = None;
            } else if playback.is_playing != expected {
                // Connect devices take a moment to confirm a play/pause
                // transition. Ignore the stale snapshot until they do.
                return;
            } else {
                self.playback_settle = None;
            }
        }
        if let Some(sync) = self.transport_sync.clone() {
            let current_item = playback
                .item
                .as_ref()
                .map(|track| (track.id.clone(), track.uri.clone()));
            let same_track = current_item == sync.previous_item;
            let restarted = playback.progress_ms + 1000 < sync.previous_progress;
            if same_track && !restarted && Instant::now() < sync.deadline {
                // Spotify Connect devices can take a moment to apply a skip.
                // Ignore the stale snapshot and let the fast sync poll again.
                return;
            }
            self.transport_sync = None;
            self.transport_sync_seq.advance();
        }
        let previous = self.playback.as_ref();
        let item_key = |track: &Track| {
            if !track.uri.is_empty() {
                (track.id.clone(), track.uri.clone())
            } else {
                (track.id.clone(), String::new())
            }
        };
        let item_changed = playback.item.as_ref().map(&item_key)
            != previous
                .and_then(|pb| pb.item.as_ref())
                .map(&item_key);
        let track_started = item_changed
            || previous.is_some_and(|pb| {
                pb.progress_ms > 3000 && playback.progress_ms + 1500 < pb.progress_ms
            });
        let state_changed = match previous {
            Some(prev) => {
                prev.is_playing != playback.is_playing
                    || prev.shuffle_state != playback.shuffle_state
                    || prev.repeat_state != playback.repeat_state
            }
            None => true,
        };
        let device_changed = match (
            previous.and_then(|pb| pb.device.as_ref()),
            playback.device.as_ref(),
        ) {
            (Some(prev), Some(next)) => {
                prev.id != next.id
                    || prev.name != next.name
                    || prev.kind != next.kind
                    || prev.is_active != next.is_active
                    || prev.volume_percent != next.volume_percent
            }
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        };
        let mut volume_changed = false;
        if self.volume_drag.is_none() {
            if let Some(device) = playback.device.as_ref() {
                if let Some(volume) = device.volume_percent {
                    if self.volume != volume {
                        self.volume = volume;
                        volume_changed = true;
                        if volume > 0 {
                            self.last_volume = volume;
                            self.muted = false;
                        } else {
                            self.muted = true;
                        }
                    }
                }
            }
        }
        if self.progress_drag.is_some() {
            if let Some(progress) = previous.map(|pb| pb.progress_ms) {
                playback.progress_ms = progress;
            }
        }
        let progress_jumped = previous
            .map(|prev| prev.progress_ms.abs_diff(playback.progress_ms) > 1500)
            .unwrap_or(false);
        if item_changed {
            let new_item = playback.item.clone();
            if let Some(track) = new_item.as_ref() {
                // Playing a dismissed track again from anywhere makes it
                // eligible to appear in Jump back in after the next refresh.
                self.dismissed_recent.remove(&track.key());
            }
            let new_uri = new_item
                .as_ref()
                .map(|track| track.uri.clone())
                .unwrap_or_default();
            if !new_uri.is_empty()
                && self
                    .queue
                    .queue
                    .first()
                    .is_some_and(|track| track.uri == new_uri)
            {
                self.queue.queue.remove(0);
            } else {
                // The track changed outside our own queue (external device,
                // context switch). Drop stale upcoming entries so skip does
                // not optimistically pop a track from the old queue.
                self.queue.queue.clear();
            }
            self.queue.currently_playing = new_item;
            self.queue_epoch.advance();
        }
        if let Some(context) = playback
            .context_uri
            .clone()
            .filter(|uri| !uri.is_empty())
        {
            self.play_context_uri = Some(context);
        } else if let Some(hint) = self.play_context_uri.clone() {
            // Keep our local context hint in the cached snapshot so skip can
            // still advance within the playlist after Spotify omits it.
            playback.context_uri = Some(hint);
        }
        self.playback = Some(playback);
        if self.volume_drag.is_some() {
            if let Some(pb) = self.playback.as_mut() {
                if let Some(device) = pb.device.as_mut() {
                    device.volume_percent = Some(self.volume);
                }
            }
        }
        let mut skip_removed = false;
        if track_started {
            if let Some(uri) = self
                .playback
                .as_ref()
                .and_then(|pb| pb.item.as_ref())
                .map(|track| track.uri.clone())
            {
                if let Some(position) = self
                    .removed_queue
                    .iter()
                    .position(|removed| removed.uri == uri)
                {
                    self.removed_queue.remove(position);
                    skip_removed = true;
                }
            }
        }
        if item_changed || state_changed || device_changed || volume_changed || progress_jumped {
            cx.notify();
        }
        if item_changed
            || state_changed
            || progress_jumped
            || device_changed
            || volume_changed
            || skip_removed
        {
            self.save_cache(cx);
        }
        if skip_removed {
            self.skip_removed_track(cx);
        }
        if item_changed {
            // Keep the upcoming queue warm so the next skip can update the
            // playing row immediately instead of waiting for a poll.
            self.refresh_queue_soon(Duration::from_millis(350), cx);
        }
        self.sync_mpris();
    }

    pub(in crate::ui::app) fn cancel_transport_sync(&mut self) {
        self.transport_sync = None;
        self.transport_sync_seq.advance();
    }

    pub(in crate::ui::app) fn start_transport_sync(
        &mut self,
        previous_item: Option<(String, String)>,
        previous_progress: u64,
        cx: &mut Context<Self>,
    ) {
        self.transport_sync_seq.advance();
        let seq = self.transport_sync_seq.current();
        self.transport_sync = Some(TransportSync {
            previous_item,
            previous_progress,
            deadline: Instant::now() + TRANSPORT_SYNC_DEADLINE,
        });
        // The device may already have applied the skip when the HTTP call
        // returns, so try a poll right away instead of waiting for the timer.
        if !self.playback_polling {
            self.last_playback_poll = Instant::now() - Duration::from_secs(60);
            self.request_playback(cx);
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..TRANSPORT_SYNC_ATTEMPTS {
                cx.background_executor()
                    .timer(TRANSPORT_SYNC_INTERVAL)
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if !this.transport_sync_seq.is_current(seq) || this.transport_sync.is_none() {
                            return false;
                        }
                        let expired = this
                            .transport_sync
                            .as_ref()
                            .is_some_and(|sync| Instant::now() >= sync.deadline);
                        if expired {
                            this.transport_sync = None;
                            this.transport_sync_seq.advance();
                        }
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                        !expired
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.transport_sync_seq.is_current(seq) && this.transport_sync.is_some() {
                    this.transport_sync = None;
                    this.transport_sync_seq.advance();
                    this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                    this.request_playback(cx);
                }
            });
        })
        .detach();
    }

    pub(in crate::ui::app) fn start_fast_playback_polls(&mut self, cx: &mut Context<Self>) {
        self.transport_sync_seq.advance();
        let seq = self.transport_sync_seq.current();
        cx.spawn(async move |this, cx| {
            for _ in 0..TRANSPORT_SYNC_ATTEMPTS {
                cx.background_executor()
                    .timer(TRANSPORT_SYNC_INTERVAL)
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        if !this.transport_sync_seq.is_current(seq) {
                            return false;
                        }
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                        true
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }
}
