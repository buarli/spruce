use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn refresh_home(&mut self, cx: &mut Context<Self>) {
        if self.home_loading {
            return;
        }
        self.home_loading = true;
        cx.notify();
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || {
                std::thread::scope(|scope| {
                    let home = scope.spawn(|| backend.fetch_home());
                    let devices = scope.spawn(|| backend.devices().unwrap_or_default());
                    (
                        home.join()
                            .unwrap_or_else(|_| Err(BackendError::other("Could not load your library."))),
                        devices.join().unwrap_or_default(),
                    )
                })
            },
            |this, (home_result, devices), cx| {
                this.home_loading = false;
                match home_result {
                    Ok(home) => {
                        if let Some(profile) = home.profile {
                            this.profile = Some(profile);
                        }
                        this.playlists = home.playlists;
                        this.recent = home.recently_played;
                        this.retain_visible_recent();
                        this.recommended_playlists = home.recommended_playlists;
                        this.favourite_artists = home.favourite_artists;
                        let live_playback = home.playback;
                        if this.playback_restored {
                            let local_resumed = live_playback.as_ref().is_some_and(|pb| {
                                pb.is_playing
                                    && pb
                                        .device
                                        .as_ref()
                                        .is_some_and(|device| device.id == this.local.device_id)
                            });
                            if local_resumed {
                                let backend = this.backend.clone();
                                let device_id = live_playback
                                    .as_ref()
                                    .and_then(|pb| pb.device.as_ref())
                                    .map(|device| device.id.clone());
                                tasks::spawn(
                                    cx,
                                    move || backend.pause(device_id.as_deref()),
                                    |_this, _result, _cx| {},
                                );
                            }
                        } else if let Some(live_playback) = live_playback {
                            this.playback = Some(live_playback);
                        }
                        if this.volume_drag.is_none() {
                            if let Some(device) = this
                                .playback
                                .as_ref()
                                .and_then(|playback| playback.device.as_ref())
                            {
                                if let Some(volume) = device.volume_percent {
                                    this.volume = volume;
                                    if volume > 0 {
                                        this.last_volume = volume;
                                        this.muted = false;
                                    }
                                }
                            }
                        }
                        this.devices = devices;
                        this.save_cache(cx);
                        this.refresh_queue(cx);
                    }
                    Err(error) => {
                        this.set_toast(error, true);
                    }
                }
                this.last_playback_poll = Instant::now();
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn retain_visible_recent(&mut self) {
        let dismissed = self.dismissed_recent.clone();
        self.recent = dedupe_tracks(
            self.recent
                .drain(..)
                .filter(|track| !dismissed.contains(&track.key())),
            Some(12),
        );
    }

    pub(in crate::ui::app) fn remove_recent_track(&mut self, track: Track, cx: &mut Context<Self>) {
        let key = track.key();
        let name = track.name.clone();
        self.dismissed_recent.insert(key.clone());
        self.recent.retain(|item| item.key() != key);
        self.save_cache(cx);
        self.set_toast(format!("Removed “{name}” from Jump back in"), false);
        cx.notify();
    }

    pub(in crate::ui::app) fn clear_recent(&mut self, cx: &mut Context<Self>) {
        if self.recent.is_empty() {
            return;
        }
        for track in &self.recent {
            self.dismissed_recent.insert(track.key());
        }
        self.recent.clear();
        self.save_cache(cx);
        self.set_toast("Cleared Jump back in.", false);
        cx.notify();
    }
}
