use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn queue_track(&mut self, track: Track, cx: &mut Context<Self>) {
        if track.uri.is_empty() {
            self.set_toast("This track cannot be queued.", true);
            cx.notify();
            return;
        }
        let uri = track.uri.clone();
        let name = track.name.clone();
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.add_to_queue(&uri),
            move |this, result, cx| {
                match result {
                    Ok(()) => {
                        this.set_toast(format!("Queued “{name}”"), false);
                        if this.view == View::Queue {
                            this.refresh_queue(cx);
                        }
                    }
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn refresh_queue(&mut self, cx: &mut Context<Self>) {
        if !self.auth_logged_in {
            return;
        }
        if self.queue_loading {
            // Invalidate the in-flight request; it will re-request when done.
            self.queue_epoch.advance();
            return;
        }
        self.queue_loading = true;
        let epoch = self.queue_epoch.current();
        cx.notify();
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.queue(),
            move |this, result, cx| {
                this.queue_loading = false;
                if !this.queue_epoch.is_current(epoch) {
                    this.refresh_queue(cx);
                    return;
                }
                match result {
                    Ok(queue) => {
                        let upcoming = this.filter_removed_queue(queue.queue);
                        this.queue = QueueData {
                            currently_playing: queue.currently_playing,
                            queue: upcoming,
                        };
                    }
                    Err(error) => this.set_toast(error, true),
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn filter_removed_queue(&mut self, mut tracks: Vec<Track>) -> Vec<Track> {
        if self.removed_queue.is_empty() {
            return tracks;
        }
        let mut kept = Vec::new();
        for removed in self.removed_queue.drain(..) {
            if let Some(position) = tracks.iter().position(|track| track.uri == removed.uri) {
                tracks.remove(position);
                kept.push(removed);
            }
        }
        self.removed_queue = kept;
        tracks
    }

    pub(in crate::ui::app) fn remove_from_queue(
        &mut self,
        queue_index: Option<usize>,
        uri: &str,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        if uri.is_empty() {
            return;
        }
        let position = queue_index
            .filter(|index| {
                self.queue
                    .queue
                    .get(*index)
                    .is_some_and(|track| track.uri == uri)
            })
            .or_else(|| {
                self.queue
                    .queue
                    .iter()
                    .position(|track| track.uri == uri)
            });
        let Some(position) = position else {
            return;
        };
        self.queue.queue.remove(position);
        self.removed_queue
            .push(RemovedQueueItem { uri: uri.to_string() });
        self.set_toast(format!("Removed “{name}” from queue"), false);
        self.last_playback_poll = Instant::now() - Duration::from_secs(60);
        self.request_playback(cx);
        cx.notify();
    }

    pub(in crate::ui::app) fn skip_removed_track(&mut self, cx: &mut Context<Self>) {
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
        self.cancel_transport_sync();
        self.playback_epoch.advance();
        let action_epoch = self.playback_epoch.current();
        self.sync_mpris();
        self.start_transport_sync(previous_item, previous_progress, cx);
        let context_hint = self.play_context_uri.clone().or_else(|| {
            self.playback
                .as_ref()
                .and_then(|playback| playback.context_uri.clone())
        });
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || backend.next(context_hint.as_deref()),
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
                        if !error.is_restriction_violated() {
                            this.set_toast(error, true);
                        }
                        this.cancel_transport_sync();
                        this.playback_epoch.advance();
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                        this.request_playback(cx);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn refresh_queue_soon(&mut self, delay: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                this.queue_loading = false;
                this.refresh_queue(cx);
            });
        })
        .detach();
    }
}
