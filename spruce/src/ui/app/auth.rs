use super::tasks;
use super::*;

impl SpruceApp {
    pub(in crate::ui::app) fn start_login(&mut self, cx: &mut Context<Self>) {
        if self.auth_busy {
            return;
        }
        let client_id = self.client_id_input.read(cx).content().trim().to_string();
        if client_id.is_empty() {
            self.auth_error = Some("Enter your Spotify Client ID first.".to_string());
            cx.notify();
            return;
        }
        self.auth_error = None;
        self.auth_busy = true;
        cx.notify();
        let backend = self.backend.clone();
        let id_for_task = client_id;
        tasks::spawn(
            cx,
            move || {
                let res = backend
                    .set_client_id(&id_for_task)
                    .and_then(|_| backend.login());
                let auth = backend.auth_status();
                (res, auth)
            },
            move |this, (result, auth), cx| {
                this.auth_busy = false;
                match result {
                    Ok(()) => {
                        this.auth_status(auth.logged_in);
                        this.set_toast("Signed in to Spotify.", false);
                        this.view = View::Home;
                        this.history = vec![View::Home];
                        this.history_index = 0;
                        this.refresh_home(cx);
                        this.last_playback_poll = Instant::now() - Duration::from_secs(60);
                    }
                    Err(error) => {
                        this.auth_error = Some(error.to_string());
                        this.auth_status(auth.logged_in);
                        this.set_toast(error, true);
                    }
                }
                cx.notify();
            },
        );
    }

    pub(in crate::ui::app) fn sign_out(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        tasks::spawn(
            cx,
            move || {
                let res = backend.logout();
                (res, backend.auth_status())
            },
            |this, (result, auth), cx| {
                match result {
                    Ok(()) => this.set_toast("Signed out.", false),
                    Err(error) => this.set_toast(error, true),
                }
                this.auth_status(auth.logged_in);
                this.profile = None;
                this.playlists.clear();
                this.recent.clear();
                this.dismissed_recent.clear();
                this.recommended_playlists.clear();
                this.favourite_artists.clear();
                this.playback = None;
                this.play_context_uri = None;
                this.clear_playback_restored();
                this.queue = QueueData::default();
                this.queue_loading = false;
                this.removed_queue.clear();
                this.transport_sync = None;
                this.transport_sync_seq.advance();
                this.track_menu = None;
                this.devices.clear();
                this.search_results = SearchResults::default();
                this.search_query = String::new();
                this.detail = None;
                this.detail_key = None;
                this.view = View::Home;
                this.history = vec![View::Home];
                this.history_index = 0;
                this.preferred_device_id = None;
                this.drawer_open = false;
                this.device_menu_open = false;
                this.track_menu = None;
                this.local = this.backend.local_status();
                this.pairing_notice_shown = false;
                this.auth_error = None;
                this.sync_mpris();
                this.client_id_input.update(cx, |input, cx| input.clear(cx));
                cx.notify();
            },
        );
    }
}
