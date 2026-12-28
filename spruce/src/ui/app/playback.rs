use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn preferred_and_active(&self) -> (Option<String>, Option<String>) {
        let active = self
            .playback
            .as_ref()
            .and_then(|pb| pb.device.as_ref())
            .map(|device| device.id.clone());
        (self.preferred_device_id.clone(), active)
    }

    pub(in crate::ui::app) fn optimistic_play(&mut self, track: Option<Track>, cx: &mut Context<Self>) {
        if let Some(track) = track {
            self.playback = Some(Playback {
                is_playing: true,
                progress_ms: 0,
                shuffle_state: self
                    .playback
                    .as_ref()
                    .map(|pb| pb.shuffle_state)
                    .unwrap_or(false),
                repeat_state: self
                    .playback
                    .as_ref()
                    .map(|pb| pb.repeat_state.clone())
                    .unwrap_or_else(|| "off".to_string()),
                device: self.playback.as_ref().and_then(|pb| pb.device.clone()),
                item: Some(track),
                context_uri: self.play_context_uri.clone(),
            });
        } else if let Some(playback) = self.playback.as_mut() {
            playback.is_playing = true;
        }
        self.clear_playback_restored();
        self.playback_settle = Some((true, Instant::now() + Duration::from_millis(1500)));
        self.last_playback_poll = Instant::now();
        self.save_cache(cx);
        self.sync_mpris();
        cx.notify();
    }

    pub(in crate::ui::app) fn play_body(
        &mut self,
        body: Value,
        optimistic_track: Option<Track>,
        context_hint: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (preferred, active) = self.preferred_and_active();
        let backend = self.backend.clone();
        let previous_playback = self.playback.clone();
        let previous_context = self.play_context_uri.clone();
        if let Some(track) = optimistic_track.as_ref() {
            // Replaying a dismissed song makes it eligible for Jump back in again.
            self.dismissed_recent.remove(&track.key());
        }
        self.play_context_uri = context_hint;
        self.removed_queue.clear();
        self.queue_epoch.advance();
        self.queue.queue.clear();
        self.queue.currently_playing = None;
        self.cancel_transport_sync();
        self.playback_epoch.advance();
        let action_epoch = self.playback_epoch.current();
        self.track_menu = None;
        self.optimistic_play(optimistic_track, cx);
        tasks::spawn(
            cx,
            move || backend.play(preferred.as_deref(), active.as_deref(), body),
            move |this, result, cx| {
                if !this.playback_epoch.is_current(action_epoch) {
                    return;
                }
                let succeeded = result.is_ok();
                if let Err(error) = result {
                    this.set_toast(error, true);
                    this.playback = previous_playback;
                    this.play_context_uri = previous_context;
                    this.playback_epoch.advance();
                    this.playback_settle = None;
                    this.save_cache(cx);
                    this.refresh_queue(cx);
                }
                this.sync_mpris();
                this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                this.request_playback(cx);
                if succeeded {
                    this.start_fast_playback_polls(cx);
                    this.refresh_queue_soon(Duration::from_millis(300), cx);
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn play_track(&mut self, track: Track, context_uri: Option<String>, cx: &mut Context<Self>) {
        if track.uri.is_empty() {
            self.set_toast("This track cannot be played.", true);
            cx.notify();
            return;
        }
        let context_hint = context_uri.clone();
        let body = if context_uri.as_deref() == Some(LIKED_CONTEXT) {
            let mut uris = vec![track.uri.clone()];
            if let Some(detail) = self
                .detail
                .as_ref()
                .filter(|detail| detail.kind == "liked")
            {
                if let Some(position) = detail
                    .tracks
                    .iter()
                    .position(|item| item.uri == track.uri)
                {
                    uris.extend(
                        detail
                            .tracks
                            .iter()
                            .skip(position + 1)
                            .filter(|item| !item.uri.is_empty())
                            .map(|item| item.uri.clone()),
                    );
                }
            }
            json!({ "uris": uris })
        } else if let Some(context) = context_uri {
            json!({ "context_uri": context, "offset": { "uri": track.uri } })
        } else {
            json!({ "uris": [track.uri] })
        };
        self.play_body(body, Some(track), context_hint, cx);
    }

    pub(in crate::ui::app) fn play_detail(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.detail.as_ref() else {
            return;
        };
        if detail.tracks.is_empty() {
            self.set_toast("Nothing to play here yet.", false);
            cx.notify();
            return;
        }
        let first = detail.tracks.first().cloned();
        let context_hint = if detail.kind == "liked" {
            Some(LIKED_CONTEXT.to_string())
        } else {
            detail.context_uri.clone()
        };
        let body = if (detail.kind == "playlist" || detail.kind == "album")
            && detail.context_uri.is_some()
        {
            json!({ "context_uri": detail.context_uri.clone() })
        } else {
            let uris: Vec<String> = detail
                .tracks
                .iter()
                .filter(|track| !track.uri.is_empty())
                .take(100)
                .map(|track| track.uri.clone())
                .collect();
            if uris.is_empty() {
                self.set_toast("Nothing to play here yet.", false);
                cx.notify();
                return;
            }
            json!({ "uris": uris })
        };
        self.play_body(body, first, context_hint, cx);
    }

    pub(in crate::ui::app) fn play_recent(&mut self, cx: &mut Context<Self>) {
        let uris: Vec<String> = self
            .recent
            .iter()
            .filter(|track| !track.uri.is_empty())
            .take(20)
            .map(|track| track.uri.clone())
            .collect();
        if uris.is_empty() {
            self.set_toast("Play a track somewhere in Spotify first.", false);
            cx.notify();
            return;
        }
        let first = self.recent.first().cloned();
        self.play_body(json!({ "uris": uris }), first, None, cx);
    }

    pub(in crate::ui::app) fn toggle_play_pause(&mut self, cx: &mut Context<Self>) {
        let Some(playback) = self.playback.as_ref() else {
            self.set_toast("Pick a track to start listening.", false);
            cx.notify();
            return;
        };
        if playback.item.is_none() {
            self.set_toast("Pick a track to start listening.", false);
            cx.notify();
            return;
        }
        let restored = self.playback_restored;
        let is_playing = playback.is_playing;
        let device_id = playback
            .device
            .as_ref()
            .map(|device| device.id.clone());
        let backend = self.backend.clone();
        if is_playing {
            self.cancel_transport_sync();
            self.playback_epoch.advance();
            let action_epoch = self.playback_epoch.current();
            self.playback_settle = Some((false, Instant::now() + Duration::from_millis(1500)));
            if let Some(pb) = self.playback.as_mut() {
                pb.is_playing = false;
            }
            self.save_cache(cx);
            self.sync_mpris();
            cx.notify();
            tasks::spawn(
                cx,
                move || backend.pause(device_id.as_deref()),
                move |this, result, cx| {
                    if !this.playback_epoch.is_current(action_epoch) {
                        return;
                    }
                    let succeeded = result.is_ok();
                    if let Err(error) = result {
                        this.set_toast(error, true);
                        this.playback_settle = None;
                        if let Some(playback) = this.playback.as_mut() {
                            playback.is_playing = true;
                        }
                        this.save_cache(cx);
                    }
                    this.sync_mpris();
                    this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                    this.request_playback(cx);
                    if succeeded {
                        this.start_fast_playback_polls(cx);
                    }
                    cx.notify();
                },
            );
        } else {
            let body = if restored {
                self.playback
                    .as_ref()
                    .and_then(|pb| pb.item.as_ref())
                    .map(|track| {
                        let position = self
                            .playback
                            .as_ref()
                            .map(|pb| pb.progress_ms)
                            .unwrap_or(0);
                        if let Some(album) =
                            track.album.as_ref().filter(|album| !album.uri.is_empty())
                        {
                            if !track.uri.is_empty() {
                                json!({
                                    "context_uri": album.uri,
                                    "offset": { "uri": track.uri },
                                    "position_ms": position
                                })
                            } else {
                                json!({ "context_uri": album.uri, "position_ms": position })
                            }
                        } else if !track.uri.is_empty() {
                            json!({ "uris": [track.uri], "position_ms": position })
                        } else {
                            json!({})
                        }
                    })
                    .unwrap_or_else(|| json!({}))
            } else {
                json!({})
            };
            self.clear_playback_restored();
            self.cancel_transport_sync();
            self.playback_epoch.advance();
            let action_epoch = self.playback_epoch.current();
            self.playback_settle = Some((true, Instant::now() + Duration::from_millis(1500)));
            if let Some(pb) = self.playback.as_mut() {
                pb.is_playing = true;
            }
            self.save_cache(cx);
            self.sync_mpris();
            cx.notify();
            let (preferred, active) = self.preferred_and_active();
            let volume = self.volume;
            tasks::spawn(
                cx,
                move || {
                    let result = backend.play(preferred.as_deref(), active.as_deref(), body);
                    if result.is_ok() && restored {
                        let _ = backend.set_volume(volume);
                    }
                    result
                },
                move |this, result, cx| {
                    if !this.playback_epoch.is_current(action_epoch) {
                        return;
                    }
                    let succeeded = result.is_ok();
                    if let Err(error) = result {
                        this.set_toast(error, true);
                        this.playback_settle = None;
                        if let Some(playback) = this.playback.as_mut() {
                            playback.is_playing = false;
                        }
                        this.save_cache(cx);
                    }
                    this.sync_mpris();
                    this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                    this.request_playback(cx);
                    if succeeded {
                        this.start_fast_playback_polls(cx);
                    }
                    cx.notify();
                },
            );
        }
    }

    pub(in crate::ui::app) fn playback_command<F>(&mut self, cx: &mut Context<Self>, command: F)
    where
        F: FnOnce(&Backend) -> BackendResult<()> + Send + 'static,
    {
        self.clear_playback_restored();
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || command(&backend),
            |this, result, cx| {
                if let Err(error) = result {
                    this.set_toast(error, true);
                }
                this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                this.request_playback(cx);
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn next_track(&mut self, cx: &mut Context<Self>) {
        let previous_playback = self.playback.clone();
        let previous_item = self
            .playback
            .as_ref()
            .and_then(|playback| playback.item.as_ref())
            .map(|track| (track.id.clone(), track.uri.clone()));
        let previous_progress = self
            .playback
            .as_ref()
            .map(|playback| playback.progress_ms)
            .unwrap_or(0);
        let current_item = self
            .playback
            .as_ref()
            .and_then(|playback| playback.item.as_ref())
            .cloned();
        let queue_matches_current =
            match (current_item.as_ref(), self.queue.currently_playing.as_ref()) {
                (Some(current), Some(queued)) => {
                    if !current.uri.is_empty() && !queued.uri.is_empty() {
                        current.uri == queued.uri
                    } else {
                        current.id == queued.id
                    }
                }
                _ => false,
            };
        let queue_has_next = queue_matches_current && !self.queue.queue.is_empty();
        if queue_has_next {
            if let Some(next) = self.queue.queue.first().cloned() {
                self.queue.queue.remove(0);
                self.queue.currently_playing = Some(next.clone());
                if let Some(playback) = self.playback.as_mut() {
                    playback.item = Some(next);
                    playback.progress_ms = 0;
                }
            }
        } else {
            // The upcoming list belongs to another track/context; don't pop a
            // stale entry optimistically.
            self.queue.queue.clear();
            self.queue.currently_playing = current_item;
        }
        self.queue_epoch.advance();
        self.clear_playback_restored();
        self.cancel_transport_sync();
        self.playback_epoch.advance();
        let action_epoch = self.playback_epoch.current();
        self.track_menu = None;
        self.sync_mpris();
        self.start_transport_sync(previous_item, previous_progress, cx);
        let context_hint = self.play_context_uri.clone().or_else(|| {
            self.playback
                .as_ref()
                .and_then(|playback| playback.context_uri.clone())
        });
        let force_context_next = !queue_has_next && context_hint.is_some();
        let current_uri_hint = self
            .playback
            .as_ref()
            .and_then(|playback| playback.item.as_ref())
            .map(|track| track.uri.clone());
        let repeat_context = self
            .playback
            .as_ref()
            .is_some_and(|playback| playback.repeat_state == "context");
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || {
                if force_context_next
                    && backend.next_in_context(
                        context_hint.as_deref(),
                        current_uri_hint.as_deref(),
                        repeat_context,
                    )?
                {
                    return Ok(());
                }
                backend.next(context_hint.as_deref())
            },
            move |this, result, cx| {
                if !this.playback_epoch.is_current(action_epoch) {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                        this.refresh_queue_soon(Duration::from_millis(450), cx);
                    }
                    Err(error) => {
                        if !error.is_restriction_violated() {
                            this.set_toast(error, true);
                        }
                        this.cancel_transport_sync();
                        this.playback_epoch.advance();
                        this.playback = previous_playback;
                        this.save_cache(cx);
                        this.sync_mpris();
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                        this.refresh_queue(cx);
                    }
                }
                cx.notify();
            },
        );
        self.save_cache(cx);
        cx.notify();
    }

    pub(in crate::ui::app) fn previous_track(&mut self, cx: &mut Context<Self>) {
        let previous_playback = self.playback.clone();
        let previous_item = self
            .playback
            .as_ref()
            .and_then(|playback| playback.item.as_ref())
            .map(|track| (track.id.clone(), track.uri.clone()));
        let previous_progress = self
            .playback
            .as_ref()
            .map(|playback| playback.progress_ms)
            .unwrap_or(0);
        self.clear_playback_restored();
        self.cancel_transport_sync();
        self.playback_epoch.advance();
        let action_epoch = self.playback_epoch.current();
        self.track_menu = None;
        // Spotify restarts the current track when previous is pressed after a
        // few seconds; mirror that instantly instead of waiting for a poll.
        if previous_progress >= 3000 {
            if let Some(playback) = self.playback.as_mut() {
                playback.progress_ms = 0;
            }
        }
        self.sync_mpris();
        self.start_transport_sync(previous_item, previous_progress, cx);
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.previous(),
            move |this, result, cx| {
                if !this.playback_epoch.is_current(action_epoch) {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                    Err(error) => {
                        this.set_toast(error, true);
                        this.cancel_transport_sync();
                        this.playback_epoch.advance();
                        this.playback = previous_playback;
                        this.save_cache(cx);
                        this.sync_mpris();
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    pub(in crate::ui::app) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        let current = self
            .playback
            .as_ref()
            .map(|pb| pb.shuffle_state)
            .unwrap_or(false);
        let next = !current;
        if let Some(pb) = self.playback.as_mut() {
            pb.shuffle_state = next;
        }
        self.sync_mpris();
        cx.notify();
        self.playback_command(cx, move |backend| backend.shuffle(next));
    }

    pub(in crate::ui::app) fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        let current = self
            .playback
            .as_ref()
            .map(|pb| pb.repeat_state.as_str())
            .unwrap_or("off");
        let next = match current {
            "off" => "context",
            "context" => "track",
            _ => "off",
        }
        .to_string();
        if let Some(pb) = self.playback.as_mut() {
            pb.repeat_state = next.clone();
        }
        self.sync_mpris();
        cx.notify();
        self.playback_command(cx, move |backend| backend.repeat(&next));
    }

    pub(in crate::ui::app) fn effective_devices(&self) -> Vec<Device> {
        let mut devices = self.devices.clone();
        if self.local.running || self.local.starting || self.local.pairing {
            if !devices.iter().any(|device| device.id == self.local.device_id) {
                devices.insert(
                    0,
                    Device {
                        id: self.local.device_id.clone(),
                        name: self.local.device_name.clone(),
                        kind: "Computer".to_string(),
                        is_active: self
                            .playback
                            .as_ref()
                            .and_then(|pb| pb.device.as_ref())
                            .map(|device| device.id == self.local.device_id)
                            .unwrap_or(false),
                        volume_percent: Some(self.volume),
                    },
                );
            }
        }
        devices
    }

    pub(in crate::ui::app) fn select_device(&mut self, device: Device, cx: &mut Context<Self>) {
        self.device_menu_open = false;
        self.track_menu = None;
        self.cancel_transport_sync();
        self.preferred_device_id = Some(device.id.clone());
        self.save_cache(cx);
        self.set_toast(format!("Switched to {}", device.name), false);
        cx.notify();
        let backend = self.backend.clone();
        let device_id = device.id.clone();
        tasks::spawn(
            cx,
            move || backend.transfer(&device_id),
            move |this, result, cx| {
                match result {
                    Ok(()) => {
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
        self.refresh_devices(cx);
    }
}
