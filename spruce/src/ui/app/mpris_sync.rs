use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn mpris_state(&self) -> MprisState {
        let mut state = MprisState {
            volume: (self.volume as f64 / 100.0).clamp(0.0, 1.0),
            ..Default::default()
        };
        let Some(playback) = self.playback.as_ref() else {
            state.can_go_next = false;
            state.can_go_previous = false;
            state.can_play = false;
            state.can_pause = false;
            state.can_seek = false;
            state.can_control = false;
            return state;
        };
        let has_track = playback.item.is_some();
        state.is_playing = playback.is_playing;
        state.shuffle = playback.shuffle_state;
        state.repeat = playback.repeat_state.clone();
        state.can_go_next = has_track;
        state.can_go_previous = has_track;
        state.can_play = has_track;
        state.can_pause = has_track;
        state.can_seek = has_track
            && playback
                .item
                .as_ref()
                .is_some_and(|track| track.duration_ms > 0);
        state.can_control = true;
        if let Some(track) = playback.item.as_ref() {
            state.track_id = track.id.clone();
            state.track_uri = track.uri.clone();
            state.title = track.name.clone();
            state.artists = track
                .artists
                .iter()
                .map(|artist| artist.name.clone())
                .collect();
            state.album = track
                .album
                .as_ref()
                .map(|album| album.name.clone())
                .unwrap_or_default();
            state.art_url = track
                .album
                .as_ref()
                .and_then(|album| pick_image(&album.images, 1))
                .unwrap_or_default();
            state.duration_ms = track.duration_ms;
            state.position_ms = playback.progress_ms;
        }
        state
    }

    pub(in crate::ui::app) fn sync_mpris(&self) {
        self.mpris.update(self.mpris_state());
    }

    pub(in crate::ui::app) fn start_mpris_pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let alive = this
                    .update(cx, |this, cx| this.process_mpris_commands(cx))
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    pub(in crate::ui::app) fn process_mpris_commands(&mut self, cx: &mut Context<Self>) {
        let commands = self.mpris.drain_commands();
        if commands.is_empty() {
            return;
        }
        for command in commands {
            match command {
                MprisCommand::Play => {
                    if self
                        .playback
                        .as_ref()
                        .is_some_and(|playback| !playback.is_playing && playback.item.is_some())
                    {
                        self.toggle_play_pause(cx);
                    }
                }
                MprisCommand::Pause | MprisCommand::Stop => {
                    if self
                        .playback
                        .as_ref()
                        .is_some_and(|playback| playback.is_playing)
                    {
                        self.toggle_play_pause(cx);
                    }
                }
                MprisCommand::PlayPause => {
                    if self
                        .playback
                        .as_ref()
                        .is_some_and(|playback| playback.item.is_some())
                    {
                        self.toggle_play_pause(cx);
                    }
                }
                MprisCommand::Next => self.next_track(cx),
                MprisCommand::Previous => self.previous_track(cx),
                MprisCommand::SeekOffset(offset_us) => {
                    let current = self
                        .playback
                        .as_ref()
                        .map(|playback| playback.progress_ms)
                        .unwrap_or(0);
                    let duration = self.playback_duration();
                    let target = (current as i64 + offset_us / 1000)
                        .clamp(0, duration.max(0) as i64)
                        as u64;
                    self.apply_progress_local(target, cx);
                    self.mpris.emit_seeked(target);
                    self.send_seek(target, cx);
                }
                MprisCommand::SetPosition(track_id, position_ms) => {
                    let current_id = self
                        .playback
                        .as_ref()
                        .and_then(|playback| playback.item.as_ref())
                        .map(|track| track.id.clone())
                        .unwrap_or_default();
                    if track_id.is_empty() || current_id == track_id {
                        let duration = self.playback_duration();
                        let target = position_ms.min(duration);
                        self.apply_progress_local(target, cx);
                        self.mpris.emit_seeked(target);
                        self.send_seek(target, cx);
                    }
                }
                MprisCommand::SetShuffle(shuffle) => {
                    let current = self
                        .playback
                        .as_ref()
                        .map(|playback| playback.shuffle_state)
                        .unwrap_or(false);
                    if current != shuffle {
                        if let Some(playback) = self.playback.as_mut() {
                            playback.shuffle_state = shuffle;
                        }
                        self.sync_mpris();
                        cx.notify();
                        self.playback_command(cx, move |backend| backend.shuffle(shuffle));
                    }
                }
                MprisCommand::SetRepeat(repeat) => {
                    let current = self
                        .playback
                        .as_ref()
                        .map(|playback| playback.repeat_state.clone())
                        .unwrap_or_else(|| "off".to_string());
                    if current != repeat {
                        if let Some(playback) = self.playback.as_mut() {
                            playback.repeat_state = repeat.clone();
                        }
                        self.sync_mpris();
                        cx.notify();
                        self.playback_command(cx, move |backend| backend.repeat(&repeat));
                    }
                }
                MprisCommand::SetVolume(volume) => {
                    let volume = (volume.clamp(0.0, 1.0) * 100.0).round() as u32;
                    self.set_volume(volume, cx);
                }
                MprisCommand::OpenUri(uri) => {
                    let matches = |track: &&Track| {
                        track.uri == uri || (!track.id.is_empty() && uri.ends_with(&track.id))
                    };
                    let track = self
                        .recent
                        .iter()
                        .find(matches)
                        .cloned()
                        .or_else(|| self.queue.queue.iter().find(matches).cloned())
                        .or_else(|| {
                            self.detail
                                .as_ref()
                                .and_then(|detail| detail.tracks.iter().find(matches).cloned())
                        });
                    if let Some(track) = track {
                        self.play_track(track, None, cx);
                    }
                }
                MprisCommand::Raise | MprisCommand::Quit => {}
            }
        }
    }
}
